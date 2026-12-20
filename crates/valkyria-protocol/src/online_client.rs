//! Minecraft 1.8.9 (Protocol 47) Online-Mode Login Handshake & Encrypted Play Transport.
//!
//! Implements the complete vanilla 1.8.9 online-mode authentication and encryption pipeline:
//! 1. Zero-dependency ASN.1 DER X.509 `SubjectPublicKeyInfo` RSA public key parser and
//!    RFC 8017 RSAES-PKCS1-v1_5 encryptor (pure-Rust multi-precision Montgomery modular
//!    exponentiation supporting 1024-bit Mojang keys and larger RSA keys).
//! 2. [`MaybeEncryptedStream`], [`MaybeEncryptedReader`], and [`MaybeEncryptedWriter`]
//!    wrapping `TcpStream` with dynamic mid-connection upgrade from plaintext to
//!    `AES/CFB8/NoPadding` immediately after sending `C01PacketEncryptionResponse`.
//! 3. [`connect_online_with_settings`] handshake state machine (`Handshake -> C00LoginStart ->
//!    S01EncryptionRequest -> Mojang session join callback -> C01EncryptionResponse ->
//!    AES-128-CFB8 upgrade -> S03SetCompression / S00LoginDisconnect / S02LoginSuccess`)
//!    and [`OnlineSessionHandle`] for threaded encrypted Play-state I/O.

use std::cmp::Ordering as CmpOrdering;
use std::io::{self, Cursor, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::Duration;

use valkyria_auth::{AesCfb8Decryptor, AesCfb8Encryptor, AesCfb8Stream, SHARED_SECRET_LEN};

use crate::client::{ClientSettings, LoginInfo, PLAY_READ_TIMEOUT, play::SocketHalf};
use crate::encrypted_stream::{
    C01_ENCRYPTION_RESPONSE_ID, C01EncryptionResponse, EncryptedReader, EncryptedWriter,
    S01_ENCRYPTION_REQUEST_ID, compute_login_server_hash, decode_s01_encryption_request,
    encode_c01_encryption_response,
};
use crate::packets::{ClientPacket, ServerPacket};
use crate::{
    PROTOCOL_VERSION_189, ProtoError, read_packet, read_string, read_varint,
    write_packet_compressed, write_string, write_varint,
};

/// Default timeout used during TCP connect and the Login handshake.
const DEFAULT_LOGIN_TIMEOUT: Duration = Duration::from_secs(15);

/// ASN.1 DER OID bytes for `rsaEncryption` (`1.2.840.113549.1.1.1`).
const RSA_ENCRYPTION_OID: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];

/// DER-encoded `AlgorithmIdentifier` for `rsaEncryption` with `NULL` parameters.
const RSA_ALGORITHM_IDENTIFIER_DER: &[u8] = &[
    0x30, 0x0D, 0x06, 0x09, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01, 0x05, 0x00,
];

/// Minimum RSA modulus size in bytes (PKCS#1 v1.5 requires at least 11 bytes of padding overhead).
const MIN_RSA_MODULUS_BYTES: usize = 12;

// ============================================================================
// OS Cryptographic Randomness (Zero External Dependencies)
// ============================================================================

/// Fills `buf` with cryptographically strong random bytes from the operating system CSPRNG.
fn fill_os_random(buf: &mut [u8]) -> io::Result<()> {
    #[cfg(windows)]
    {
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(
                h_algorithm: *mut std::ffi::c_void,
                pb_buffer: *mut u8,
                cb_buffer: u32,
                dw_flags: u32,
            ) -> i32;
        }

        for chunk in buf.chunks_mut(u32::MAX as usize) {
            let status = unsafe {
                BCryptGenRandom(
                    std::ptr::null_mut(),
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    BCRYPT_USE_SYSTEM_PREFERRED_RNG,
                )
            };
            if status != 0 {
                return Err(io::Error::other(format!(
                    "BCryptGenRandom failed with NTSTATUS 0x{:08x}",
                    status as u32
                )));
            }
        }
        Ok(())
    }

    #[cfg(unix)]
    {
        let mut f = std::fs::File::open("/dev/urandom")?;
        f.read_exact(buf)?;
        Ok(())
    }

    #[cfg(not(any(windows, unix)))]
    {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        use std::sync::atomic::{AtomicU64, Ordering};

        static COUNTER: AtomicU64 = AtomicU64::new(1);
        for chunk in buf.chunks_mut(8) {
            let state = RandomState::new();
            let mut hasher = state.build_hasher();
            hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
            let bytes = hasher.finish().to_ne_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        Ok(())
    }
}

/// Generates a fresh 16-byte cryptographically random AES-128 shared secret for Minecraft login.
pub fn generate_shared_secret() -> Result<[u8; SHARED_SECRET_LEN], ProtoError> {
    let mut secret = [0u8; SHARED_SECRET_LEN];
    fill_os_random(&mut secret)?;
    Ok(secret)
}

/// Fills `buf` with cryptographically random non-zero bytes (`1..=255`) for RSAES-PKCS1-v1_5 padding.
fn fill_nonzero_random(buf: &mut [u8]) -> io::Result<()> {
    let mut filled = 0usize;
    let mut scratch = [0u8; 64];
    while filled < buf.len() {
        fill_os_random(&mut scratch)?;
        for &b in &scratch {
            if b != 0 {
                buf[filled] = b;
                filled += 1;
                if filled == buf.len() {
                    break;
                }
            }
        }
    }
    Ok(())
}

// ============================================================================
// Pure-Rust Arbitrary-Precision BigUint & Montgomery Modular Exponentiation
// ============================================================================

/// Unsigned big integer stored in little-endian base-`2^64` limbs with no trailing zero limbs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BigUint {
    limbs: Vec<u64>,
}

impl BigUint {
    fn zero() -> Self {
        Self { limbs: Vec::new() }
    }

    fn from_u64(v: u64) -> Self {
        if v == 0 {
            Self::zero()
        } else {
            Self { limbs: vec![v] }
        }
    }

    fn from_be_bytes(bytes: &[u8]) -> Self {
        let first_nz = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len());
        let trimmed = &bytes[first_nz..];
        if trimmed.is_empty() {
            return Self::zero();
        }

        let limb_count = trimmed.len().div_ceil(8);
        let mut limbs = Vec::with_capacity(limb_count);
        let mut end = trimmed.len();
        while end > 0 {
            let start = end.saturating_sub(8);
            let mut word = 0u64;
            for &b in &trimmed[start..end] {
                word = (word << 8) | (b as u64);
            }
            limbs.push(word);
            end = start;
        }
        let mut out = Self { limbs };
        out.normalize();
        out
    }

    fn to_be_bytes_padded(&self, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        for (i, &limb) in self.limbs.iter().enumerate() {
            let be = limb.to_be_bytes();
            for j in 0..8 {
                let byte_idx_from_lsb = i * 8 + (7 - j);
                if byte_idx_from_lsb < len {
                    out[len - 1 - byte_idx_from_lsb] = be[j];
                }
            }
        }
        out
    }

    fn normalize(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    fn is_odd(&self) -> bool {
        self.limbs.first().is_some_and(|&w| (w & 1) == 1)
    }

    fn bit_len(&self) -> usize {
        match self.limbs.last() {
            None => 0,
            Some(&top) => (self.limbs.len() - 1) * 64 + (64 - top.leading_zeros() as usize),
        }
    }

    fn bit(&self, idx: usize) -> bool {
        let limb_idx = idx / 64;
        let bit_idx = idx % 64;
        self.limbs
            .get(limb_idx)
            .is_some_and(|&w| ((w >> bit_idx) & 1) == 1)
    }

    fn shl_bits(&self, shift: usize) -> Self {
        if self.is_zero() || shift == 0 {
            return self.clone();
        }
        let word_shift = shift / 64;
        let bit_shift = shift % 64;
        let mut limbs = vec![0u64; self.limbs.len() + word_shift + 1];
        if bit_shift == 0 {
            limbs[word_shift..word_shift + self.limbs.len()].copy_from_slice(&self.limbs);
        } else {
            let mut carry = 0u64;
            for (i, &w) in self.limbs.iter().enumerate() {
                limbs[i + word_shift] = (w << bit_shift) | carry;
                carry = w >> (64 - bit_shift);
            }
            limbs[self.limbs.len() + word_shift] = carry;
        }
        let mut out = Self { limbs };
        out.normalize();
        out
    }

    fn shr1_in_place(&mut self) {
        let mut carry = 0u64;
        for w in self.limbs.iter_mut().rev() {
            let next_carry = (*w & 1) << 63;
            *w = (*w >> 1) | carry;
            carry = next_carry;
        }
        self.normalize();
    }

    fn sub_assign(&mut self, rhs: &Self) {
        debug_assert!(*self >= *rhs);
        let mut borrow = 0u128;
        for i in 0..self.limbs.len() {
            let lhs_w = self.limbs[i] as u128;
            let rhs_w = rhs.limbs.get(i).copied().unwrap_or(0) as u128 + borrow;
            if lhs_w >= rhs_w {
                self.limbs[i] = (lhs_w - rhs_w) as u64;
                borrow = 0;
            } else {
                self.limbs[i] = (((1u128 << 64) + lhs_w) - rhs_w) as u64;
                borrow = 1;
            }
        }
        debug_assert_eq!(borrow, 0);
        self.normalize();
    }

    fn rem(&self, modulus: &Self) -> Self {
        debug_assert!(!modulus.is_zero());
        if self < modulus {
            return self.clone();
        }
        let mut r = self.clone();
        let shift = r.bit_len() - modulus.bit_len();
        let mut shifted_m = modulus.shl_bits(shift);
        for _ in 0..=shift {
            if r >= shifted_m {
                r.sub_assign(&shifted_m);
            }
            shifted_m.shr1_in_place();
        }
        r
    }

    /// Computes `self^exp mod modulus` using CIOS Montgomery multiplication.
    ///
    /// Requires `modulus` to be odd and `>= 3` (always true for every RSA modulus `n = p * q`).
    fn mod_pow_odd(&self, exp: &Self, modulus: &Self) -> Self {
        debug_assert!(modulus.is_odd() && modulus.bit_len() >= 2);
        if exp.is_zero() {
            return Self::from_u64(1);
        }

        let base_mod = self.rem(modulus);
        if base_mod.is_zero() {
            return Self::zero();
        }

        let k = modulus.limbs.len();
        let n = &modulus.limbs;
        let n0_inv = mont_inv_neg(n[0]);

        // Compute R mod n (one_mont) and R^2 mod n (r2) by repeated doubling mod n.
        let mut val = vec![0u64; k];
        val[0] = 1;
        for _ in 0..(64 * k) {
            double_mod_in_place(&mut val, n);
        }
        let one_mont = val.clone();
        for _ in 0..(64 * k) {
            double_mod_in_place(&mut val, n);
        }
        let r2 = val;

        let mut base_limbs = vec![0u64; k];
        base_limbs[..base_mod.limbs.len()].copy_from_slice(&base_mod.limbs);

        let base_mont = mont_mul(&base_limbs, &r2, n, n0_inv);
        let mut acc = one_mont;

        for bit_idx in (0..exp.bit_len()).rev() {
            acc = mont_mul(&acc, &acc, n, n0_inv);
            if exp.bit(bit_idx) {
                acc = mont_mul(&acc, &base_mont, n, n0_inv);
            }
        }

        let mut one = vec![0u64; k];
        one[0] = 1;
        let res_limbs = mont_mul(&acc, &one, n, n0_inv);
        let mut out = Self { limbs: res_limbs };
        out.normalize();
        out
    }
}

impl Ord for BigUint {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        match self.limbs.len().cmp(&other.limbs.len()) {
            CmpOrdering::Equal => cmp_limbs(&self.limbs, &other.limbs),
            ord => ord,
        }
    }
}

impl PartialOrd for BigUint {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

/// Compares two equal-length little-endian limb slices.
fn cmp_limbs(a: &[u64], b: &[u64]) -> CmpOrdering {
    debug_assert_eq!(a.len(), b.len());
    for (&aw, &bw) in a.iter().rev().zip(b.iter().rev()) {
        match aw.cmp(&bw) {
            CmpOrdering::Equal => continue,
            ord => return ord,
        }
    }
    CmpOrdering::Equal
}

/// Computes `(-n0)^(-1) mod 2^64` for odd `n0` using Newton's method.
fn mont_inv_neg(n0: u64) -> u64 {
    debug_assert!(n0 & 1 == 1);
    let mut x = 1u64;
    for _ in 0..6 {
        x = x.wrapping_mul(2u64.wrapping_sub(n0.wrapping_mul(x)));
    }
    x.wrapping_neg()
}

/// Computes `val = (val * 2) mod n` in place, assuming `val < n`.
fn double_mod_in_place(val: &mut [u64], n: &[u64]) {
    let mut carry = 0u64;
    for w in val.iter_mut() {
        let next_carry = *w >> 63;
        *w = (*w << 1) | carry;
        carry = next_carry;
    }
    if carry != 0 || cmp_limbs(val, n) != CmpOrdering::Less {
        let mut borrow = 0u128;
        for (vw, &nw) in val.iter_mut().zip(n.iter()) {
            let lhs = *vw as u128;
            let rhs = nw as u128 + borrow;
            if lhs >= rhs {
                *vw = (lhs - rhs) as u64;
                borrow = 0;
            } else {
                *vw = (((1u128 << 64) + lhs) - rhs) as u64;
                borrow = 1;
            }
        }
    }
}

/// CIOS Montgomery multiplication: computes `a * b * R^(-1) mod n` where `R = 2^(64*k)` and `a, b < n`.
fn mont_mul(a: &[u64], b: &[u64], n: &[u64], n0_inv: u64) -> Vec<u64> {
    let k = n.len();
    debug_assert_eq!(a.len(), k);
    debug_assert_eq!(b.len(), k);

    let mut t = vec![0u64; k + 2];

    for &ai_u64 in a {
        let ai = ai_u64 as u128;
        let mut carry = 0u128;
        for j in 0..k {
            let prod = ai * (b[j] as u128) + (t[j] as u128) + carry;
            t[j] = prod as u64;
            carry = prod >> 64;
        }
        let sum = (t[k] as u128) + carry;
        t[k] = sum as u64;
        t[k + 1] = (sum >> 64) as u64;

        let m = t[0].wrapping_mul(n0_inv) as u128;
        let prod0 = m * (n[0] as u128) + (t[0] as u128);
        debug_assert_eq!(prod0 as u64, 0);
        let mut carry = prod0 >> 64;
        for j in 1..k {
            let prod = m * (n[j] as u128) + (t[j] as u128) + carry;
            t[j - 1] = prod as u64;
            carry = prod >> 64;
        }
        let sum1 = (t[k] as u128) + carry;
        t[k - 1] = sum1 as u64;
        let sum2 = (t[k + 1] as u128) + (sum1 >> 64);
        t[k] = sum2 as u64;
        t[k + 1] = 0;
    }

    if t[k] != 0 || cmp_limbs(&t[..k], n) != CmpOrdering::Less {
        let mut borrow = 0u128;
        for j in 0..k {
            let lhs = t[j] as u128;
            let rhs = n[j] as u128 + borrow;
            if lhs >= rhs {
                t[j] = (lhs - rhs) as u64;
                borrow = 0;
            } else {
                t[j] = (((1u128 << 64) + lhs) - rhs) as u64;
                borrow = 1;
            }
        }
    }

    t.truncate(k);
    t
}

// ============================================================================
// ASN.1 DER X.509 SubjectPublicKeyInfo Parser & Encoder + RSA PKCS#1 v1.5
// ============================================================================

/// Minimal strict ASN.1 DER reader cursor.
struct DerReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> DerReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn is_empty(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn read_byte(&mut self) -> Result<u8, ProtoError> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| ProtoError::InvalidPacket("truncated ASN.1 DER input".into()))?;
        self.pos += 1;
        Ok(b)
    }

    fn read_tlv(&mut self, expected_tag: u8) -> Result<&'a [u8], ProtoError> {
        let tag = self.read_byte()?;
        if tag != expected_tag {
            return Err(ProtoError::InvalidPacket(format!(
                "ASN.1 DER tag mismatch: expected 0x{expected_tag:02x}, got 0x{tag:02x}"
            )));
        }

        let first_len = self.read_byte()?;
        let len: usize = if (first_len & 0x80) == 0 {
            first_len as usize
        } else {
            let num_octets = (first_len & 0x7F) as usize;
            if num_octets == 0 || num_octets > 4 {
                return Err(ProtoError::InvalidPacket(format!(
                    "invalid ASN.1 DER length octet count: {num_octets}"
                )));
            }
            let mut decoded = 0usize;
            for i in 0..num_octets {
                let b = self.read_byte()?;
                if i == 0 && b == 0 {
                    return Err(ProtoError::InvalidPacket(
                        "non-minimal ASN.1 DER length encoding".into(),
                    ));
                }
                decoded = (decoded << 8) | (b as usize);
            }
            if decoded < 128 {
                return Err(ProtoError::InvalidPacket(
                    "non-minimal ASN.1 DER long-form length".into(),
                ));
            }
            decoded
        };

        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| ProtoError::InvalidPacket("ASN.1 DER length overflow".into()))?;
        if end > self.data.len() {
            return Err(ProtoError::InvalidPacket(format!(
                "ASN.1 DER element truncated: expected {len} bytes, only {} remaining",
                self.data.len().saturating_sub(self.pos)
            )));
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_positive_integer(&mut self) -> Result<&'a [u8], ProtoError> {
        let raw = self.read_tlv(0x02)?;
        if raw.is_empty() {
            return Err(ProtoError::InvalidPacket(
                "empty ASN.1 DER INTEGER".into(),
            ));
        }
        if (raw[0] & 0x80) != 0 {
            return Err(ProtoError::InvalidPacket(
                "negative ASN.1 DER INTEGER in RSA key".into(),
            ));
        }
        let first_nz = raw.iter().position(|&b| b != 0).unwrap_or(raw.len());
        let trimmed = &raw[first_nz..];
        if trimmed.is_empty() {
            return Err(ProtoError::InvalidPacket(
                "zero ASN.1 DER INTEGER in RSA key".into(),
            ));
        }
        Ok(trimmed)
    }

    fn expect_eof(&self, context: &str) -> Result<(), ProtoError> {
        if !self.is_empty() {
            return Err(ProtoError::InvalidPacket(format!(
                "trailing {} byte(s) in ASN.1 DER {context}",
                self.data.len() - self.pos
            )));
        }
        Ok(())
    }
}

fn write_der_length(out: &mut Vec<u8>, len: usize) {
    if len < 128 {
        out.push(len as u8);
    } else {
        let bytes = (len as u64).to_be_bytes();
        let first_nz = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len() - 1);
        let sig = &bytes[first_nz..];
        out.push(0x80 | (sig.len() as u8));
        out.extend_from_slice(sig);
    }
}

fn write_der_tlv(out: &mut Vec<u8>, tag: u8, value: &[u8]) {
    out.push(tag);
    write_der_length(out, value.len());
    out.extend_from_slice(value);
}

fn write_der_positive_integer(out: &mut Vec<u8>, be_unsigned: &[u8]) {
    let first_nz = be_unsigned
        .iter()
        .position(|&b| b != 0)
        .unwrap_or(be_unsigned.len());
    let trimmed = &be_unsigned[first_nz..];
    if trimmed.is_empty() {
        write_der_tlv(out, 0x02, &[0x00]);
        return;
    }
    let needs_zero_prefix = (trimmed[0] & 0x80) != 0;
    let total_len = trimmed.len() + usize::from(needs_zero_prefix);
    out.push(0x02);
    write_der_length(out, total_len);
    if needs_zero_prefix {
        out.push(0x00);
    }
    out.extend_from_slice(trimmed);
}

/// Parsed RSA public key (`modulus n`, `publicExponent e`) supporting Java `X509EncodedKeySpec`
/// DER decoding and RFC 8017 RSAES-PKCS1-v1_5 encryption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsaPublicKey {
    modulus_be: Vec<u8>,
    exponent_be: Vec<u8>,
    n: BigUint,
    e: BigUint,
}

impl RsaPublicKey {
    /// Parses a Java `X509EncodedKeySpec` (`SubjectPublicKeyInfo`) DER-encoded RSA public key
    /// as emitted by vanilla 1.8.9 `CryptManager.generateKeyPair()`.
    ///
    /// Expects:
    /// ```text
    /// SubjectPublicKeyInfo ::= SEQUENCE {
    ///     algorithm         AlgorithmIdentifier (OID 1.2.840.113549.1.1.1, optional NULL),
    ///     subjectPublicKey  BIT STRING (0 unused bits, containing RSAPublicKey SEQUENCE)
    /// }
    /// RSAPublicKey ::= SEQUENCE {
    ///     modulus           INTEGER,
    ///     publicExponent    INTEGER
    /// }
    /// ```
    pub fn from_x509_der(der: &[u8]) -> Result<Self, ProtoError> {
        let mut outer = DerReader::new(der);
        let spki_bytes = outer.read_tlv(0x30)?;
        outer.expect_eof("SubjectPublicKeyInfo")?;

        let mut spki = DerReader::new(spki_bytes);

        // 1. AlgorithmIdentifier
        let alg_bytes = spki.read_tlv(0x30)?;
        let mut alg = DerReader::new(alg_bytes);
        let oid = alg.read_tlv(0x06)?;
        if oid != RSA_ENCRYPTION_OID {
            return Err(ProtoError::InvalidPacket(
                "unsupported X.509 public key algorithm OID (expected rsaEncryption)".into(),
            ));
        }
        if !alg.is_empty() {
            let params = alg.read_tlv(0x05)?;
            if !params.is_empty() {
                return Err(ProtoError::InvalidPacket(
                    "invalid non-empty NULL parameter in AlgorithmIdentifier".into(),
                ));
            }
            alg.expect_eof("AlgorithmIdentifier")?;
        }

        // 2. subjectPublicKey BIT STRING
        let bit_string = spki.read_tlv(0x03)?;
        spki.expect_eof("SubjectPublicKeyInfo body")?;
        if bit_string.is_empty() || bit_string[0] != 0x00 {
            return Err(ProtoError::InvalidPacket(
                "invalid RSA subjectPublicKey BIT STRING unused-bits prefix".into(),
            ));
        }

        // 3. Inner RSAPublicKey SEQUENCE { modulus, publicExponent }
        let mut inner_outer = DerReader::new(&bit_string[1..]);
        let rsa_seq_bytes = inner_outer.read_tlv(0x30)?;
        inner_outer.expect_eof("subjectPublicKey BIT STRING")?;

        let mut rsa_seq = DerReader::new(rsa_seq_bytes);
        let modulus_be = rsa_seq.read_positive_integer()?;
        let exponent_be = rsa_seq.read_positive_integer()?;
        rsa_seq.expect_eof("RSAPublicKey")?;

        Self::from_components(modulus_be, exponent_be)
    }

    /// Constructs an [`RsaPublicKey`] directly from big-endian unsigned modulus and exponent bytes.
    pub fn from_components(modulus_be: &[u8], exponent_be: &[u8]) -> Result<Self, ProtoError> {
        let n_start = modulus_be
            .iter()
            .position(|&b| b != 0)
            .unwrap_or(modulus_be.len());
        let e_start = exponent_be
            .iter()
            .position(|&b| b != 0)
            .unwrap_or(exponent_be.len());
        let modulus = &modulus_be[n_start..];
        let exponent = &exponent_be[e_start..];

        if modulus.len() < MIN_RSA_MODULUS_BYTES {
            return Err(ProtoError::InvalidPacket(format!(
                "RSA modulus too short: {} bytes (minimum {MIN_RSA_MODULUS_BYTES})",
                modulus.len()
            )));
        }

        let n = BigUint::from_be_bytes(modulus);
        let e = BigUint::from_be_bytes(exponent);

        if !n.is_odd() {
            return Err(ProtoError::InvalidPacket(
                "invalid RSA modulus: must be odd".into(),
            ));
        }
        if e.bit_len() < 2 || !e.is_odd() {
            return Err(ProtoError::InvalidPacket(
                "invalid RSA public exponent: must be odd and >= 3".into(),
            ));
        }

        Ok(Self {
            modulus_be: modulus.to_vec(),
            exponent_be: exponent.to_vec(),
            n,
            e,
        })
    }

    /// Serializes this RSA public key into standard Java `X509EncodedKeySpec` (`SubjectPublicKeyInfo`) DER.
    pub fn to_x509_der(&self) -> Vec<u8> {
        let mut rsa_fields = Vec::with_capacity(self.modulus_be.len() + self.exponent_be.len() + 12);
        write_der_positive_integer(&mut rsa_fields, &self.modulus_be);
        write_der_positive_integer(&mut rsa_fields, &self.exponent_be);

        let mut rsa_seq = Vec::with_capacity(rsa_fields.len() + 4);
        write_der_tlv(&mut rsa_seq, 0x30, &rsa_fields);

        let mut bit_string_val = Vec::with_capacity(1 + rsa_seq.len());
        bit_string_val.push(0x00); // 0 unused bits
        bit_string_val.extend_from_slice(&rsa_seq);

        let mut spki_body =
            Vec::with_capacity(RSA_ALGORITHM_IDENTIFIER_DER.len() + bit_string_val.len() + 4);
        spki_body.extend_from_slice(RSA_ALGORITHM_IDENTIFIER_DER);
        write_der_tlv(&mut spki_body, 0x03, &bit_string_val);

        let mut out = Vec::with_capacity(spki_body.len() + 4);
        write_der_tlv(&mut out, 0x30, &spki_body);
        out
    }

    /// Returns the octet length `k` of the RSA modulus (e.g., `128` for a 1024-bit Mojang key).
    pub fn modulus_len(&self) -> usize {
        self.modulus_be.len()
    }

    /// Returns the canonical big-endian unsigned modulus bytes (no leading zero byte).
    pub fn modulus_bytes(&self) -> &[u8] {
        &self.modulus_be
    }

    /// Returns the canonical big-endian unsigned public exponent bytes.
    pub fn exponent_bytes(&self) -> &[u8] {
        &self.exponent_be
    }

    /// Encrypts `message` using RFC 8017 RSAES-PKCS1-v1_5 with fresh OS-CSPRNG non-zero padding.
    ///
    /// Matches vanilla 1.8.9 `CryptManager.encryptData(publicKey, data)` (`"RSA/ECB/PKCS1Padding"`).
    pub fn encrypt_pkcs1_v15(&self, message: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let k = self.modulus_len();
        if message.len() > k.saturating_sub(11) {
            return Err(ProtoError::InvalidPacket(format!(
                "message length {} exceeds RSAES-PKCS1-v1_5 maximum {} for {}-byte modulus",
                message.len(),
                k.saturating_sub(11),
                k
            )));
        }
        let ps_len = k - message.len() - 3;
        let mut padding = vec![0u8; ps_len];
        fill_nonzero_random(&mut padding)?;
        self.encrypt_pkcs1_v15_with_padding(message, &padding)
    }

    /// Encrypts `message` using RFC 8017 RSAES-PKCS1-v1_5 with caller-supplied non-zero padding `ps`.
    ///
    /// Formats `EM = 0x00 || 0x02 || ps || 0x00 || message` and computes `I2OSP(OS2IP(EM)^e mod n, k)`.
    pub fn encrypt_pkcs1_v15_with_padding(
        &self,
        message: &[u8],
        padding: &[u8],
    ) -> Result<Vec<u8>, ProtoError> {
        let k = self.modulus_len();
        if message.len() > k.saturating_sub(11) {
            return Err(ProtoError::InvalidPacket(format!(
                "message length {} exceeds RSAES-PKCS1-v1_5 maximum {}",
                message.len(),
                k.saturating_sub(11)
            )));
        }
        let expected_ps_len = k - message.len() - 3;
        if padding.len() != expected_ps_len || padding.len() < 8 {
            return Err(ProtoError::InvalidPacket(format!(
                "invalid PKCS#1 v1.5 padding length: expected {expected_ps_len}, got {}",
                padding.len()
            )));
        }
        if padding.contains(&0x00) {
            return Err(ProtoError::InvalidPacket(
                "PKCS#1 v1.5 padding must not contain zero bytes".into(),
            ));
        }

        let mut em = Vec::with_capacity(k);
        em.push(0x00);
        em.push(0x02);
        em.extend_from_slice(padding);
        em.push(0x00);
        em.extend_from_slice(message);
        debug_assert_eq!(em.len(), k);

        let m = BigUint::from_be_bytes(&em);
        debug_assert!(m < self.n);
        let c = m.mod_pow_odd(&self.e, &self.n);
        Ok(c.to_be_bytes_padded(k))
    }
}

/// RSA private key (`modulus n`, `privateExponent d`) for RFC 8017 RSAES-PKCS1-v1_5 decryption
/// (useful for loopback mock servers and cryptographic verification tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsaPrivateKey {
    modulus_len: usize,
    n: BigUint,
    d: BigUint,
}

impl RsaPrivateKey {
    /// Constructs an [`RsaPrivateKey`] from big-endian unsigned modulus `n` and private exponent `d`.
    pub fn from_components(
        modulus_be: &[u8],
        private_exponent_be: &[u8],
    ) -> Result<Self, ProtoError> {
        let n_start = modulus_be
            .iter()
            .position(|&b| b != 0)
            .unwrap_or(modulus_be.len());
        let modulus = &modulus_be[n_start..];
        if modulus.len() < MIN_RSA_MODULUS_BYTES {
            return Err(ProtoError::InvalidPacket(
                "RSA private key modulus too short".into(),
            ));
        }
        let n = BigUint::from_be_bytes(modulus);
        let d = BigUint::from_be_bytes(private_exponent_be);
        if !n.is_odd() || d.is_zero() {
            return Err(ProtoError::InvalidPacket(
                "invalid RSA private key parameters".into(),
            ));
        }
        Ok(Self {
            modulus_len: modulus.len(),
            n,
            d,
        })
    }

    /// Returns the octet length `k` of the RSA modulus.
    pub fn modulus_len(&self) -> usize {
        self.modulus_len
    }

    /// Decrypts an RFC 8017 RSAES-PKCS1-v1_5 ciphertext block (`c^d mod n`) and strips padding.
    pub fn decrypt_pkcs1_v15(&self, ciphertext: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let k = self.modulus_len;
        if ciphertext.len() != k || k < 11 {
            return Err(ProtoError::InvalidPacket(format!(
                "invalid RSA ciphertext length: expected {k}, got {}",
                ciphertext.len()
            )));
        }
        let c = BigUint::from_be_bytes(ciphertext);
        if c >= self.n {
            return Err(ProtoError::InvalidPacket(
                "RSA ciphertext integer out of range".into(),
            ));
        }
        let m = c.mod_pow_odd(&self.d, &self.n);
        let em = m.to_be_bytes_padded(k);

        if em[0] != 0x00 || em[1] != 0x02 {
            return Err(ProtoError::InvalidPacket(
                "invalid PKCS#1 v1.5 block header".into(),
            ));
        }
        let sep_rel = em[2..].iter().position(|&b| b == 0x00).ok_or_else(|| {
            ProtoError::InvalidPacket("missing PKCS#1 v1.5 padding separator".into())
        })?;
        if sep_rel < 8 {
            return Err(ProtoError::InvalidPacket(
                "PKCS#1 v1.5 padding shorter than 8 bytes".into(),
            ));
        }
        Ok(em[2 + sep_rel + 1..].to_vec())
    }
}

// ============================================================================
// Dynamic Plaintext -> AES-128-CFB8 Encrypted Stream Transport
// ============================================================================

enum ReaderState<R: Read> {
    Plain(R),
    Encrypted(EncryptedReader<R>),
    Transitioning,
}

/// Reader adapter that starts in plaintext and can be upgraded in place to `AES/CFB8/NoPadding`.
pub struct MaybeEncryptedReader<R: Read = TcpStream> {
    state: ReaderState<R>,
}

impl<R: Read> MaybeEncryptedReader<R> {
    /// Creates a new plaintext reader wrapper.
    pub fn new_plain(inner: R) -> Self {
        Self {
            state: ReaderState::Plain(inner),
        }
    }

    /// Creates an already-encrypted reader wrapper.
    pub fn from_encrypted(inner: EncryptedReader<R>) -> Self {
        Self {
            state: ReaderState::Encrypted(inner),
        }
    }

    /// Returns `true` if `AES/CFB8/NoPadding` decryption is active.
    pub fn is_encrypted(&self) -> bool {
        matches!(self.state, ReaderState::Encrypted(_))
    }

    /// Upgrades this plaintext reader in place to `AES/CFB8/NoPadding` keyed with `shared_secret`.
    pub fn enable_encryption(
        &mut self,
        shared_secret: &[u8; SHARED_SECRET_LEN],
    ) -> Result<(), ProtoError> {
        self.enable_encryption_with(AesCfb8Decryptor::new(shared_secret))
    }

    /// Upgrades this plaintext reader in place using a pre-constructed [`AesCfb8Decryptor`].
    pub fn enable_encryption_with(
        &mut self,
        decryptor: AesCfb8Decryptor,
    ) -> Result<(), ProtoError> {
        if self.is_encrypted() {
            return Err(ProtoError::InvalidPacket(
                "reader encryption is already enabled".into(),
            ));
        }
        let prev = std::mem::replace(&mut self.state, ReaderState::Transitioning);
        match prev {
            ReaderState::Plain(inner) => {
                self.state =
                    ReaderState::Encrypted(EncryptedReader::from_decryptor(inner, decryptor));
                Ok(())
            }
            ReaderState::Encrypted(enc) => {
                self.state = ReaderState::Encrypted(enc);
                Err(ProtoError::InvalidPacket(
                    "reader encryption is already enabled".into(),
                ))
            }
            ReaderState::Transitioning => unreachable!("MaybeEncryptedReader in invalid state"),
        }
    }

    /// Returns a shared reference to the underlying reader `R`.
    pub fn get_ref(&self) -> &R {
        match &self.state {
            ReaderState::Plain(r) => r,
            ReaderState::Encrypted(r) => r.get_ref(),
            ReaderState::Transitioning => unreachable!("MaybeEncryptedReader in invalid state"),
        }
    }

    /// Returns a mutable reference to the underlying reader `R`.
    pub fn get_mut(&mut self) -> &mut R {
        match &mut self.state {
            ReaderState::Plain(r) => r,
            ReaderState::Encrypted(r) => r.get_mut(),
            ReaderState::Transitioning => unreachable!("MaybeEncryptedReader in invalid state"),
        }
    }

    /// Consumes this wrapper and returns the underlying reader `R`.
    pub fn into_inner(self) -> R {
        match self.state {
            ReaderState::Plain(r) => r,
            ReaderState::Encrypted(r) => r.into_inner(),
            ReaderState::Transitioning => unreachable!("MaybeEncryptedReader in invalid state"),
        }
    }
}

impl<R: Read> Read for MaybeEncryptedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.state {
            ReaderState::Plain(r) => r.read(buf),
            ReaderState::Encrypted(r) => r.read(buf),
            ReaderState::Transitioning => unreachable!("MaybeEncryptedReader in invalid state"),
        }
    }
}

enum WriterState<W: Write> {
    Plain(W),
    Encrypted(EncryptedWriter<W>),
    Transitioning,
}

/// Writer adapter that starts in plaintext and can be upgraded in place to `AES/CFB8/NoPadding`.
pub struct MaybeEncryptedWriter<W: Write = TcpStream> {
    state: WriterState<W>,
}

impl<W: Write> MaybeEncryptedWriter<W> {
    /// Creates a new plaintext writer wrapper.
    pub fn new_plain(inner: W) -> Self {
        Self {
            state: WriterState::Plain(inner),
        }
    }

    /// Creates an already-encrypted writer wrapper.
    pub fn from_encrypted(inner: EncryptedWriter<W>) -> Self {
        Self {
            state: WriterState::Encrypted(inner),
        }
    }

    /// Returns `true` if `AES/CFB8/NoPadding` encryption is active.
    pub fn is_encrypted(&self) -> bool {
        matches!(self.state, WriterState::Encrypted(_))
    }

    /// Flushes any pending plaintext bytes and upgrades this writer in place to
    /// `AES/CFB8/NoPadding` keyed with `shared_secret`.
    pub fn enable_encryption(
        &mut self,
        shared_secret: &[u8; SHARED_SECRET_LEN],
    ) -> Result<(), ProtoError> {
        self.enable_encryption_with(AesCfb8Encryptor::new(shared_secret))
    }

    /// Flushes any pending plaintext bytes and upgrades this writer in place using a
    /// pre-constructed [`AesCfb8Encryptor`].
    pub fn enable_encryption_with(
        &mut self,
        encryptor: AesCfb8Encryptor,
    ) -> Result<(), ProtoError> {
        if self.is_encrypted() {
            return Err(ProtoError::InvalidPacket(
                "writer encryption is already enabled".into(),
            ));
        }
        self.flush()?;
        let prev = std::mem::replace(&mut self.state, WriterState::Transitioning);
        match prev {
            WriterState::Plain(inner) => {
                self.state =
                    WriterState::Encrypted(EncryptedWriter::from_encryptor(inner, encryptor));
                Ok(())
            }
            WriterState::Encrypted(enc) => {
                self.state = WriterState::Encrypted(enc);
                Err(ProtoError::InvalidPacket(
                    "writer encryption is already enabled".into(),
                ))
            }
            WriterState::Transitioning => unreachable!("MaybeEncryptedWriter in invalid state"),
        }
    }

    /// Returns a shared reference to the underlying writer `W`.
    pub fn get_ref(&self) -> &W {
        match &self.state {
            WriterState::Plain(w) => w,
            WriterState::Encrypted(w) => w.get_ref(),
            WriterState::Transitioning => unreachable!("MaybeEncryptedWriter in invalid state"),
        }
    }

    /// Returns a mutable reference to the underlying writer `W`.
    pub fn get_mut(&mut self) -> &mut W {
        match &mut self.state {
            WriterState::Plain(w) => w,
            WriterState::Encrypted(w) => w.get_mut(),
            WriterState::Transitioning => unreachable!("MaybeEncryptedWriter in invalid state"),
        }
    }

    /// Consumes this wrapper and returns the underlying writer `W`.
    pub fn into_inner(self) -> W {
        match self.state {
            WriterState::Plain(w) => w,
            WriterState::Encrypted(w) => w.into_inner(),
            WriterState::Transitioning => unreachable!("MaybeEncryptedWriter in invalid state"),
        }
    }
}

impl<W: Write> Write for MaybeEncryptedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match &mut self.state {
            WriterState::Plain(w) => w.write(buf),
            WriterState::Encrypted(w) => w.write(buf),
            WriterState::Transitioning => unreachable!("MaybeEncryptedWriter in invalid state"),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.state {
            WriterState::Plain(w) => w.flush(),
            WriterState::Encrypted(w) => w.flush(),
            WriterState::Transitioning => unreachable!("MaybeEncryptedWriter in invalid state"),
        }
    }
}

/// Bidirectional `TcpStream` transport supporting dynamic mid-connection upgrade from
/// plaintext to `AES/CFB8/NoPadding` (matching vanilla 1.8.9 `NetworkManager.enableEncryption`).
///
/// The reader and writer halves are pre-split from the underlying `TcpStream` so that once
/// login completes, [`MaybeEncryptedStream::split`] moves the live `EncryptedReader<TcpStream>`
/// and `EncryptedWriter<TcpStream>` directly into background Play threads without losing their
/// CFB8 shift-register state.
pub struct MaybeEncryptedStream {
    reader: MaybeEncryptedReader<TcpStream>,
    writer: MaybeEncryptedWriter<TcpStream>,
}

impl MaybeEncryptedStream {
    /// Wraps a connected `TcpStream` in plaintext mode, cloning its handle for independent
    /// reader and writer halves.
    pub fn from_tcp_stream(stream: TcpStream) -> io::Result<Self> {
        let read_half = stream.try_clone()?;
        Ok(Self {
            reader: MaybeEncryptedReader::new_plain(read_half),
            writer: MaybeEncryptedWriter::new_plain(stream),
        })
    }

    /// Returns `true` if AES-128-CFB8 encryption is active on this stream.
    pub fn is_encrypted(&self) -> bool {
        self.reader.is_encrypted() && self.writer.is_encrypted()
    }

    /// Flushes any buffered plaintext output and upgrades both reader and writer halves
    /// to `AES/CFB8/NoPadding` keyed with `shared_secret` (used as both AES-128 key and IV).
    pub fn enable_encryption(
        &mut self,
        shared_secret: &[u8; SHARED_SECRET_LEN],
    ) -> Result<(), ProtoError> {
        if self.reader.is_encrypted() || self.writer.is_encrypted() {
            return Err(ProtoError::InvalidPacket(
                "stream encryption is already enabled".into(),
            ));
        }
        let (encryptor, decryptor) = AesCfb8Stream::new(shared_secret).split();
        self.writer.enable_encryption_with(encryptor)?;
        self.reader.enable_encryption_with(decryptor)?;
        Ok(())
    }

    /// Configures the read timeout on the underlying TCP socket.
    pub fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.reader.get_ref().set_read_timeout(dur)
    }

    /// Configures the write timeout on the underlying TCP socket.
    pub fn set_write_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        self.writer.get_ref().set_write_timeout(dur)
    }

    /// Shuts down the underlying TCP connection.
    pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        self.writer.get_ref().shutdown(how)
    }

    /// Splits this stream into independent reader and writer halves, preserving their active
    /// encryption state (if upgraded) for dedicated Play reader/writer threads.
    pub fn split(self) -> (MaybeEncryptedReader<TcpStream>, MaybeEncryptedWriter<TcpStream>) {
        (self.reader, self.writer)
    }
}

impl Read for MaybeEncryptedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf)
    }
}

impl Write for MaybeEncryptedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

// ============================================================================
// Online-Mode Handshake State Machine & Threaded Play Session Handle
// ============================================================================

impl SocketHalf for MaybeEncryptedReader<TcpStream> {
    fn socket(&self) -> &TcpStream { self.get_ref() }
}

impl SocketHalf for MaybeEncryptedWriter<TcpStream> {
    fn socket(&self) -> &TcpStream { self.get_ref() }
}

/// Active Protocol 47 Play-state TCP session established via [`connect_online_with_settings`],
/// backed by dedicated reader and writer threads over [`MaybeEncryptedReader`] /
/// [`MaybeEncryptedWriter`].
pub struct OnlineSessionHandle {
    client: crate::ProtocolClient,
    encrypted: bool,
    login_info: LoginInfo,
}

impl OnlineSessionHandle {
    /// Connects to a Minecraft 1.8.9 server using the online-mode Login handshake and
    /// encrypted Play transport with the default 15-second login timeout.
    ///
    /// See [`connect_online_with_settings`] for full handshake details.
    pub fn connect_online<F>(
        host: &str,
        port: u16,
        username: &str,
        join_server_fn: F,
    ) -> Result<(Self, LoginInfo), ProtoError>
    where
        F: FnMut(&str) -> Result<(), String>,
    {
        connect_online_with_timeout_and_settings(
            host,
            port,
            username,
            DEFAULT_LOGIN_TIMEOUT,
            None,
            join_server_fn,
        )
    }

    /// Connects to a Minecraft 1.8.9 server using the online-mode Login handshake with optional
    /// real [`ClientSettings`] transmitted immediately before `C17 MC|Brand` on every
    /// `S01PacketJoinGame` (`NetHandlerPlayClient.java:256-258`).
    pub fn connect_online_with_settings<F>(
        host: &str,
        port: u16,
        username: &str,
        initial_settings: Option<ClientSettings>,
        join_server_fn: F,
    ) -> Result<(Self, LoginInfo), ProtoError>
    where
        F: FnMut(&str) -> Result<(), String>,
    {
        connect_online_with_timeout_and_settings(
            host,
            port,
            username,
            DEFAULT_LOGIN_TIMEOUT,
            initial_settings,
            join_server_fn,
        )
    }

    /// Connects to a Minecraft 1.8.9 server using the online-mode Login handshake with an
    /// explicit I/O timeout for the Login phase.
    pub fn connect_online_with_timeout<F>(
        host: &str,
        port: u16,
        username: &str,
        timeout: Duration,
        join_server_fn: F,
    ) -> Result<(Self, LoginInfo), ProtoError>
    where
        F: FnMut(&str) -> Result<(), String>,
    {
        connect_online_with_timeout_and_settings(host, port, username, timeout, None, join_server_fn)
    }

    /// Connects to a Minecraft 1.8.9 server using the online-mode Login handshake with an
    /// explicit Login-phase timeout and optional real [`ClientSettings`].
    pub fn connect_online_with_timeout_and_settings<F>(
        host: &str,
        port: u16,
        username: &str,
        timeout: Duration,
        initial_settings: Option<ClientSettings>,
        join_server_fn: F,
    ) -> Result<(Self, LoginInfo), ProtoError>
    where
        F: FnMut(&str) -> Result<(), String>,
    {
        connect_online_with_timeout_and_settings(
            host,
            port,
            username,
            timeout,
            initial_settings,
            join_server_fn,
        )
    }

    /// Non-blocking poll for the next decoded `ServerPacket` from the background reader thread.
    pub fn try_recv(&self) -> Option<ServerPacket> {
        self.client.try_recv()
    }

    /// Blocks up to `timeout` waiting for the next decoded `ServerPacket`.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<ServerPacket> {
        self.client.recv_timeout(timeout)
    }

    /// Queues a `ClientPacket` for non-blocking transmission on the background writer thread.
    pub fn send(&self, packet: ClientPacket) -> Result<(), ProtoError> {
        self.client.send(packet)
    }

    /// Returns `true` while the background reader and writer threads are still connected.
    pub fn is_connected(&self) -> bool {
        self.client.is_connected()
    }

    /// Returns `true` if AES-128-CFB8 protocol encryption was negotiated during Login.
    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    /// Returns the authenticated player UUID and username from `S02PacketLoginSuccess`.
    pub fn login_info(&self) -> &LoginInfo {
        &self.login_info
    }

    /// Update (or clear) the [`ClientSettings`] automatically transmitted before `C17 MC|Brand`
    /// on future `S01PacketJoinGame` packets (e.g. BungeeCord/Velocity server switches).
    pub fn set_join_client_settings(&self, settings: Option<ClientSettings>) {
        self.client.set_join_client_settings(settings);
    }

    /// Convert this live online-mode session handle into a standard [`crate::ProtocolClient`].
    pub fn into_protocol_client(self) -> crate::ProtocolClient {
        self.client
    }
}

impl From<OnlineSessionHandle> for crate::ProtocolClient {
    fn from(handle: OnlineSessionHandle) -> Self {
        handle.into_protocol_client()
    }
}

/// Connects to a Minecraft 1.8.9 (Protocol 47) server, completes the full online-mode
/// Handshake + Login + RSA/AES-128-CFB8 encryption upgrade, and spawns the Play-state
/// reader and writer threads.
///
/// Protocol sequence:
/// 1. Sends `Handshake` (`protocol = 47`, `next_state = 2`) and `C00LoginStart`.
/// 2. If the server sends `S01EncryptionRequest { server_id, public_key_der, verify_token }`:
///    - Parses the server's X.509 DER RSA public key.
///    - Generates a 16-byte OS-random AES shared secret.
///    - Computes the exact Mojang signed two's-complement SHA-1 hex server hash.
///    - Invokes `join_server_fn(&server_hash)` (caller performs `POST /session/minecraft/join`).
///    - RSAES-PKCS1-v1_5 encrypts both `shared_secret` and `verify_token`.
///    - Sends `C01EncryptionResponse` and immediately upgrades both reader & writer to AES-128-CFB8.
/// 3. Processes `S03SetCompression`, `S00LoginDisconnect`, and `S02LoginSuccess` (over the
///    encrypted stream if encryption was enabled).
/// 4. Spawns background Play reader & writer threads preserving live CFB8 cipher state.
///    Upon receiving `S01JoinGame`, transmits `C17 MC|Brand ("vanilla")` only — never fabricating
///    a hardcoded dummy `C15PacketClientSettings` — so the session can send real user settings
///    (or use [`connect_online_with_settings`] to emit caller-supplied real `C15` immediately
///    before `MC|Brand`).
#[cfg(test)]
pub(crate) fn connect_online<F>(
    host: &str,
    port: u16,
    username: &str,
    join_server_fn: F,
) -> Result<(OnlineSessionHandle, LoginInfo), ProtoError>
where
    F: FnMut(&str) -> Result<(), String>,
{
    connect_online_with_timeout_and_settings(
        host,
        port,
        username,
        DEFAULT_LOGIN_TIMEOUT,
        None,
        join_server_fn,
    )
}

/// Connects to a Minecraft 1.8.9 (Protocol 47) server, completes the full online-mode
/// Handshake + Login + RSA/AES-128-CFB8 encryption upgrade, and spawns the Play-state
/// reader and writer threads, with optional real [`ClientSettings`] transmitted immediately
/// before `C17 MC|Brand` on every `S01PacketJoinGame` (`NetHandlerPlayClient.java:256-258`).
pub fn connect_online_with_settings<F>(
    host: &str,
    port: u16,
    username: &str,
    initial_settings: Option<ClientSettings>,
    join_server_fn: F,
) -> Result<(OnlineSessionHandle, LoginInfo), ProtoError>
where
    F: FnMut(&str) -> Result<(), String>,
{
    connect_online_with_timeout_and_settings(
        host,
        port,
        username,
        DEFAULT_LOGIN_TIMEOUT,
        initial_settings,
        join_server_fn,
    )
}

/// Same as [`connect_online_with_settings`], with an explicit Login-phase I/O timeout.
pub fn connect_online_with_timeout_and_settings<F>(
    host: &str,
    port: u16,
    username: &str,
    timeout: Duration,
    initial_settings: Option<ClientSettings>,
    mut join_server_fn: F,
) -> Result<(OnlineSessionHandle, LoginInfo), ProtoError>
where
    F: FnMut(&str) -> Result<(), String>,
{
    let (connect_host, connect_port) = crate::srv::resolve_minecraft_srv(host, port);
    let addr = format!("{connect_host}:{connect_port}");
    let connect_timeout = timeout.min(Duration::from_secs(5));
    let deadline = std::time::Instant::now() + timeout.min(Duration::from_secs(12));
    let mut last_err = None;
    let mut connected_tcp = None;
    for sock_addr in addr.to_socket_addrs()? {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&sock_addr, connect_timeout.min(remaining)) {
            Ok(s) => {
                connected_tcp = Some(s);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let tcp = match connected_tcp {
        Some(s) => s,
        None => {
            return Err(ProtoError::Io(
                last_err.unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::NotFound, "no resolved socket address")
                }),
            ));
        }
    };
    let _ = tcp.set_nodelay(true);
    tcp.set_read_timeout(Some(timeout))?;
    tcp.set_write_timeout(Some(timeout))?;

    let mut stream = MaybeEncryptedStream::from_tcp_stream(tcp)?;

    // 1. Handshake (0x00, next_state = 2 for Login)
    let mut hs = Vec::new();
    write_varint(&mut hs, PROTOCOL_VERSION_189)?;
    write_string(&mut hs, &connect_host)?;
    hs.extend_from_slice(&connect_port.to_be_bytes());
    write_varint(&mut hs, 2)?;
    write_packet_compressed(&mut stream, 0x00, &hs, None)?;

    // 2. C00LoginStart (0x00)
    let mut login_start = Vec::new();
    write_string(&mut login_start, username)?;
    write_packet_compressed(&mut stream, 0x00, &login_start, None)?;
    stream.flush()?;

    // 3. Login state packet loop (unbuffered reads so plaintext -> AES-CFB8 switch is byte-exact)
    let mut compression_threshold: Option<i32> = None;
    let login_info = loop {
        let (id, payload) = read_packet(&mut stream, compression_threshold)?;
        match id {
            0x00 => {
                // S00PacketDisconnect
                let mut cur = Cursor::new(payload);
                let reason = read_string(&mut cur)?;
                return Err(ProtoError::Disconnected(reason));
            }
            S01_ENCRYPTION_REQUEST_ID => {
                // S01PacketEncryptionRequest (online mode)
                if stream.is_encrypted() {
                    return Err(ProtoError::UnexpectedPacket(S01_ENCRYPTION_REQUEST_ID));
                }

                let req = decode_s01_encryption_request(&payload)?;
                let rsa_pub = RsaPublicKey::from_x509_der(&req.public_key_der)?;
                let shared_secret = generate_shared_secret()?;

                // Compute Mojang signed SHA-1 hex and authenticate with Mojang session server
                let server_hash = compute_login_server_hash(&req, &shared_secret);
                if let Err(err_msg) = join_server_fn(&server_hash) {
                    return Err(ProtoError::Disconnected(format!(
                        "Mojang session join failed: {err_msg}"
                    )));
                }

                // Encrypt shared secret and verify token using server's RSA public key
                let encrypted_shared_secret = rsa_pub.encrypt_pkcs1_v15(&shared_secret)?;
                let encrypted_verify_token = rsa_pub.encrypt_pkcs1_v15(&req.verify_token)?;

                let resp = C01EncryptionResponse {
                    encrypted_shared_secret,
                    encrypted_verify_token,
                };
                let resp_payload = encode_c01_encryption_response(&resp);

                // Send C01EncryptionResponse in plaintext, then immediately enable AES-128-CFB8
                write_packet_compressed(
                    &mut stream,
                    C01_ENCRYPTION_RESPONSE_ID,
                    &resp_payload,
                    compression_threshold,
                )?;
                stream.flush()?;
                stream.enable_encryption(&shared_secret)?;
            }
            0x02 => {
                // S02PacketLoginSuccess
                let mut cur = Cursor::new(payload);
                let uuid = read_string(&mut cur)?;
                let name = read_string(&mut cur)?;
                break LoginInfo {
                    uuid,
                    username: name,
                };
            }
            0x03 => {
                // S03PacketEnableCompression
                let mut cur = Cursor::new(payload);
                let threshold = read_varint(&mut cur)?;
                compression_threshold = if threshold >= 0 {
                    Some(threshold)
                } else {
                    None
                };
            }
            other => return Err(ProtoError::UnexpectedPacket(other)),
        }
    };

    // 4. Transition to Play-state I/O with 30s read timeout, preserving the live encrypted reader/writer halves.
    let encrypted = stream.is_encrypted();
    stream.set_read_timeout(Some(PLAY_READ_TIMEOUT))?;
    let (read_stream, write_stream) = stream.split();

    let client = crate::ProtocolClient::start_play(
        read_stream, write_stream, compression_threshold, initial_settings, "valkyria-online",
    )?;
    Ok((
        OnlineSessionHandle { client, encrypted, login_info: login_info.clone() },
        login_info,
    ))
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as StdMutex, mpsc};
    use std::thread;
    use std::net::TcpListener;

    use valkyria_auth::minecraft_sha1_hex;

    use super::*;
    use crate::encrypted_stream::{
        S01EncryptionRequest, decode_c01_encryption_response, encode_s01_encryption_request,
    };
    use crate::packets::BulkChunkData;

    /// Genuine 1024-bit RSA keypair X.509 SubjectPublicKeyInfo DER (162 bytes, e = 65537),
    /// matching Java `KeyPairGenerator.getInstance("RSA")` / `X509EncodedKeySpec` byte-for-byte.
    const TEST_RSA_SPKI_HEX: &str = "30819f300d06092a864886f70d010101050003818d0030818902818100\
a65ab663773487c3b5cd4e2763489a09aa37fe984ce5556823d00109e0ee67a7\
4d499b728b630901e289ae3dba06a663d2742333925cb702e9cae591eed01f32\
1cb62c90063e12e46d99626468e30f5a73168d11d8eb24eb29629fd1aca7ec59\
5edfa3e6afa666a755deae3a772f20ec7fa82e6a6f9289dd4ffd345b4aa3f1b5\
0203010001";

    /// 128-byte (1024-bit) modulus `n` corresponding to `TEST_RSA_SPKI_HEX`.
    const TEST_RSA_MODULUS_HEX: &str = "\
a65ab663773487c3b5cd4e2763489a09aa37fe984ce5556823d00109e0ee67a7\
4d499b728b630901e289ae3dba06a663d2742333925cb702e9cae591eed01f32\
1cb62c90063e12e46d99626468e30f5a73168d11d8eb24eb29629fd1aca7ec59\
5edfa3e6afa666a755deae3a772f20ec7fa82e6a6f9289dd4ffd345b4aa3f1b5";

    /// 128-byte private exponent `d = e^(-1) mod phi(n)` corresponding to `TEST_RSA_SPKI_HEX`.
    const TEST_RSA_PRIVATE_D_HEX: &str = "\
69394bd0d2a0099843b0df548eba67a4e16495c7e42bd3c011970a712333e9a0\
ab8479ad1479ca42c4f66d9e61c2bf10b917f9042ffa3150c86d2c950847e0d2\
9e2a6a854a2f04b8c540c0b54afa64f7f25a3774bda05a513370165d992d2d63\
f43e9cf05410fd4660a5fd725ff0dbe782fdc47d4b4465c68f8fcc45dee9dea9";

    /// Ground-truth PKCS#1 v1.5 ciphertext computed independently in Python for
    /// `msg = 2b7e151628aed2a6abf7158809cf4f3c` and deterministic padding `((i * 37 + 11) % 255) + 1`.
    const TEST_RSA_REFERENCE_CT_HEX: &str = "\
3e6e25782b269d46ee2ea546811d65667b2c041c6a26e981d0752f058dcaa286\
5f102478e58246ec13fff145de9f538bbfed3240faf27c2c7bf9e29ca6da3450\
14e02db1785157a7bf586daf18a9def2984f8a11d556e1fa4584e4dab028de75\
82554d3208c8ba2e95a61d1e9c493c359d6a547829f32766379b14662688e3e0";

    fn decode_hex(hex: &str) -> Vec<u8> {
        let bytes = hex.as_bytes();
        assert_eq!(bytes.len() % 2, 0);
        (0..bytes.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    fn test_keypair() -> (Vec<u8>, RsaPublicKey, RsaPrivateKey) {
        let spki = decode_hex(TEST_RSA_SPKI_HEX);
        let pub_key = RsaPublicKey::from_x509_der(&spki).unwrap();
        let priv_key = RsaPrivateKey::from_components(
            &decode_hex(TEST_RSA_MODULUS_HEX),
            &decode_hex(TEST_RSA_PRIVATE_D_HEX),
        )
        .unwrap();
        (spki, pub_key, priv_key)
    }

    #[test]
    fn x509_der_rsa_public_key_parse_and_reencode_roundtrip() {
        let spki = decode_hex(TEST_RSA_SPKI_HEX);
        assert_eq!(spki.len(), 162);

        let key = RsaPublicKey::from_x509_der(&spki).unwrap();
        assert_eq!(key.modulus_len(), 128);
        assert_eq!(key.modulus_bytes(), decode_hex(TEST_RSA_MODULUS_HEX));
        assert_eq!(key.exponent_bytes(), &[0x01, 0x00, 0x01]);

        // Re-encoding to X.509 SPKI DER reproduces Java's exact 162-byte encoding.
        assert_eq!(key.to_x509_der(), spki);

        // AlgorithmIdentifier with omitted optional NULL parameter is also valid DER.
        let mut spki_no_null = Vec::new();
        let mut alg_no_null = Vec::new();
        write_der_tlv(&mut alg_no_null, 0x06, RSA_ENCRYPTION_OID);
        let mut alg_seq = Vec::new();
        write_der_tlv(&mut alg_seq, 0x30, &alg_no_null);

        // Reuse BIT STRING from the standard SPKI (starts right after outer header + 15-byte alg_id).
        let bit_string_slice = &spki[3 + RSA_ALGORITHM_IDENTIFIER_DER.len()..];
        let mut body = Vec::new();
        body.extend_from_slice(&alg_seq);
        body.extend_from_slice(bit_string_slice);
        write_der_tlv(&mut spki_no_null, 0x30, &body);

        let parsed_no_null = RsaPublicKey::from_x509_der(&spki_no_null).unwrap();
        assert_eq!(parsed_no_null, key);
    }

    #[test]
    fn x509_der_rejects_malformed_keys() {
        let spki = decode_hex(TEST_RSA_SPKI_HEX);

        // 1. Truncated DER
        assert!(RsaPublicKey::from_x509_der(&spki[..spki.len() - 5]).is_err());

        // 2. Trailing garbage after outer SEQUENCE
        let mut trailing = spki.clone();
        trailing.push(0x00);
        assert!(RsaPublicKey::from_x509_der(&trailing).is_err());

        // 3. Wrong OID (mutate last byte of rsaEncryption OID)
        let mut bad_oid = spki.clone();
        bad_oid[15] = 0x02;
        assert!(RsaPublicKey::from_x509_der(&bad_oid).is_err());

        // 4. Non-zero BIT STRING unused-bits prefix
        let mut bad_unused = spki.clone();
        bad_unused[21] = 0x01;
        assert!(RsaPublicKey::from_x509_der(&bad_unused).is_err());

        // 5. Indefinite length encoding (0x80)
        assert!(RsaPublicKey::from_x509_der(&[0x30, 0x80, 0x00, 0x00]).is_err());

        // 6. Even modulus is invalid for RSA
        let mut even_mod = decode_hex(TEST_RSA_MODULUS_HEX);
        *even_mod.last_mut().unwrap() &= !1;
        assert!(RsaPublicKey::from_components(&even_mod, &[0x01, 0x00, 0x01]).is_err());
    }

    #[test]
    fn pkcs1_v15_matches_independent_python_reference_vector() {
        let (_spki, pub_key, priv_key) = test_keypair();
        let msg = decode_hex("2b7e151628aed2a6abf7158809cf4f3c");
        let ps: Vec<u8> = (0..(128 - 3 - msg.len()))
            .map(|i| (((i * 37 + 11) % 255) + 1) as u8)
            .collect();

        let ciphertext = pub_key.encrypt_pkcs1_v15_with_padding(&msg, &ps).unwrap();
        assert_eq!(ciphertext.len(), 128);
        assert_eq!(ciphertext, decode_hex(TEST_RSA_REFERENCE_CT_HEX));

        let recovered = priv_key.decrypt_pkcs1_v15(&ciphertext).unwrap();
        assert_eq!(recovered, msg);
    }

    #[test]
    fn pkcs1_v15_random_encrypt_and_decrypt_roundtrip_1024_bit() {
        let (_spki, pub_key, priv_key) = test_keypair();

        // Test 16-byte shared secret, 4-byte verify token, empty message, and max-length (117-byte) message
        let secret = generate_shared_secret().unwrap();
        let max_msg: Vec<u8> = (0..117u8).collect();
        let messages: &[&[u8]] = &[&secret, &[0xDE, 0xAD, 0xBE, 0xEF], b"", &max_msg];

        for &msg in messages {
            let ct1 = pub_key.encrypt_pkcs1_v15(msg).unwrap();
            let ct2 = pub_key.encrypt_pkcs1_v15(msg).unwrap();
            assert_eq!(ct1.len(), 128);
            assert_eq!(ct2.len(), 128);
            // Fresh random non-zero padding produces distinct ciphertexts for the same plaintext
            assert_ne!(ct1, ct2);

            assert_eq!(priv_key.decrypt_pkcs1_v15(&ct1).unwrap(), msg);
            assert_eq!(priv_key.decrypt_pkcs1_v15(&ct2).unwrap(), msg);
        }

        // Message exceeding k - 11 = 117 bytes must fail
        assert!(pub_key.encrypt_pkcs1_v15(&[0x42; 118]).is_err());

        // Corrupted ciphertext must fail PKCS#1 v1.5 verification
        let mut bad_ct = pub_key.encrypt_pkcs1_v15(&secret).unwrap();
        bad_ct[0] ^= 0xFF;
        assert!(priv_key.decrypt_pkcs1_v15(&bad_ct).is_err());
    }

    #[test]
    fn maybe_encrypted_stream_dynamic_upgrade_mid_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let secret: [u8; 16] = [
            0x10, 0x22, 0x34, 0x46, 0x58, 0x6A, 0x7C, 0x8E, 0x9F, 0xA1, 0xB3, 0xC5, 0xD7, 0xE9,
            0xFB, 0x0D,
        ];

        let server = thread::spawn(move || {
            let (sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut stream = MaybeEncryptedStream::from_tcp_stream(sock).unwrap();
            assert!(!stream.is_encrypted());

            // 1. Plaintext exchange before upgrade
            assert_eq!(
                read_packet(&mut stream, None).unwrap(),
                (0x00, b"hello plaintext".to_vec())
            );
            write_packet_compressed(&mut stream, 0x01, b"switch now", None).unwrap();
            stream.flush().unwrap();

            // 2. Upgrade mid-connection to AES-128-CFB8
            stream.enable_encryption(&secret).unwrap();
            assert!(stream.is_encrypted());
            // Double upgrade must be rejected
            assert!(stream.enable_encryption(&secret).is_err());

            // 3. Encrypted uncompressed & compressed exchange
            assert_eq!(
                read_packet(&mut stream, None).unwrap(),
                (0x02, b"encrypted frame 1".to_vec())
            );
            let big = vec![0x5Au8; 512];
            write_packet_compressed(&mut stream, 0x21, &big, Some(64)).unwrap();
            stream.flush().unwrap();
        });

        let sock = TcpStream::connect(addr).unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut client = MaybeEncryptedStream::from_tcp_stream(sock).unwrap();
        assert!(!client.is_encrypted());

        write_packet_compressed(&mut client, 0x00, b"hello plaintext", None).unwrap();
        client.flush().unwrap();
        assert_eq!(
            read_packet(&mut client, None).unwrap(),
            (0x01, b"switch now".to_vec())
        );

        client.enable_encryption(&secret).unwrap();
        assert!(client.is_encrypted());

        write_packet_compressed(&mut client, 0x02, b"encrypted frame 1", None).unwrap();
        client.flush().unwrap();
        assert_eq!(
            read_packet(&mut client, Some(64)).unwrap(),
            (0x21, vec![0x5Au8; 512])
        );

        server.join().unwrap();
    }

    #[test]
    fn online_login_encrypted_handshake_and_play_exchange() {
        let (spki_der, _pub_key, priv_key) = test_keypair();
        let verify_token = vec![0xDE, 0xAD, 0xBE, 0xEF];
        let captured_hash: Arc<StdMutex<Option<String>>> = Arc::new(StdMutex::new(None));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server_spki = spki_der.clone();
        let server_token = verify_token.clone();
        let server_hash_check = Arc::clone(&captured_hash);

        let server = thread::spawn(move || {
            let (sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut stream = MaybeEncryptedStream::from_tcp_stream(sock).unwrap();

            // 1. Expect Handshake (0x00, next_state = 2)
            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, 0x00);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_varint(&mut cur).unwrap(), PROTOCOL_VERSION_189);
            assert_eq!(read_string(&mut cur).unwrap(), "127.0.0.1");
            let mut port_bytes = [0u8; 2];
            Read::read_exact(&mut cur, &mut port_bytes).unwrap();
            assert_eq!(u16::from_be_bytes(port_bytes), port);
            assert_eq!(read_varint(&mut cur).unwrap(), 2);

            // 2. Expect C00LoginStart ("Notch")
            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, 0x00);
            assert_eq!(read_string(&mut Cursor::new(payload)).unwrap(), "Notch");

            // 3. Send S01EncryptionRequest (plaintext)
            let req = S01EncryptionRequest {
                server_id: String::new(),
                public_key_der: server_spki.clone(),
                verify_token: server_token.clone(),
            };
            let req_payload = encode_s01_encryption_request(&req);
            write_packet_compressed(&mut stream, S01_ENCRYPTION_REQUEST_ID, &req_payload, None)
                .unwrap();
            stream.flush().unwrap();

            // 4. Expect C01EncryptionResponse (plaintext)
            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, C01_ENCRYPTION_RESPONSE_ID);
            let resp = decode_c01_encryption_response(&payload).unwrap();
            assert_eq!(resp.encrypted_shared_secret.len(), 128);
            assert_eq!(resp.encrypted_verify_token.len(), 128);

            // 5. RSA-decrypt shared secret and verify token; verify Mojang server hash
            let decrypted_secret_vec = priv_key
                .decrypt_pkcs1_v15(&resp.encrypted_shared_secret)
                .unwrap();
            let decrypted_secret: [u8; 16] = decrypted_secret_vec.try_into().unwrap();
            let decrypted_token = priv_key
                .decrypt_pkcs1_v15(&resp.encrypted_verify_token)
                .unwrap();
            assert_eq!(decrypted_token, server_token);

            let expected_hash = minecraft_sha1_hex("", &decrypted_secret, &server_spki);
            assert_eq!(
                server_hash_check.lock().unwrap().as_deref(),
                Some(expected_hash.as_str())
            );

            // 6. Enable AES-128-CFB8 on the server socket! Everything after this is encrypted.
            stream.enable_encryption(&decrypted_secret).unwrap();

            // 7. Send encrypted S03EnableCompression(64)
            let mut comp = Vec::new();
            write_varint(&mut comp, 64).unwrap();
            write_packet_compressed(&mut stream, 0x03, &comp, None).unwrap();

            // 8. Send encrypted + compressed-framed S02LoginSuccess
            let mut succ = Vec::new();
            write_string(&mut succ, "069a79f4-44e9-4726-a5be-fca90e38aaf5").unwrap();
            write_string(&mut succ, "Notch").unwrap();
            write_packet_compressed(&mut stream, 0x02, &succ, Some(64)).unwrap();

            // 9. Send encrypted S01JoinGame (triggers client MC|Brand + ClientSettings)
            let mut join = Vec::new();
            join.extend_from_slice(&1337i32.to_be_bytes());
            join.push(0); // survival
            join.push(0); // overworld
            join.push(2); // normal
            join.push(20); // max players
            write_string(&mut join, "default").unwrap();
            join.push(0); // reduced debug info
            write_packet_compressed(&mut stream, 0x01, &join, Some(64)).unwrap();
            stream.flush().unwrap();

            // 10. Expect encrypted automatic MC|Brand (`C17`) ONLY after JoinGame when no initial
            //     ClientSettings were configured (never a hardcoded dummy `C15`!).
            let (id, payload) = read_packet(&mut stream, Some(64)).unwrap();
            assert_eq!(id, 0x17);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "MC|Brand");
            assert_eq!(read_string(&mut cur).unwrap(), "vanilla");

            // 11. Send encrypted S00KeepAlive(9999), compressed S26MapChunkBulk, and S46SetCompression(16)
            let mut ka = Vec::new();
            write_varint(&mut ka, 9999).unwrap();
            write_packet_compressed(&mut stream, 0x00, &ka, Some(64)).unwrap();

            let mut bulk = Vec::new();
            bulk.push(1);
            write_varint(&mut bulk, 1).unwrap();
            bulk.extend_from_slice(&(-2i32).to_be_bytes());
            bulk.extend_from_slice(&5i32.to_be_bytes());
            bulk.extend_from_slice(&0x0000u16.to_be_bytes());
            bulk.extend_from_slice(&[0x33u8; 256]);
            write_packet_compressed(&mut stream, 0x26, &bulk, Some(64)).unwrap();

            let mut s46 = Vec::new();
            write_varint(&mut s46, 16).unwrap();
            write_packet_compressed(&mut stream, 0x46, &s46, Some(64)).unwrap();
            stream.flush().unwrap();

            // 12. Expect encrypted client KeepAlive(9999) and ChatMessage at new threshold 16
            let (id, payload) = read_packet(&mut stream, Some(16)).unwrap();
            assert_eq!(id, 0x00);
            assert_eq!(read_varint(&mut Cursor::new(payload)).unwrap(), 9999);

            let (id, payload) = read_packet(&mut stream, Some(16)).unwrap();
            assert_eq!(id, 0x01);
            assert_eq!(
                read_string(&mut Cursor::new(payload)).unwrap(),
                "encrypted online play works!"
            );
        });

        let hash_sink = Arc::clone(&captured_hash);
        let (session, info) = connect_online("127.0.0.1", port, "Notch", move |server_hash| {
            *hash_sink.lock().unwrap() = Some(server_hash.to_owned());
            Ok(())
        })
        .unwrap();

        assert!(session.is_encrypted());
        assert!(session.is_connected());
        assert_eq!(info.username, "Notch");
        assert_eq!(info.uuid, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
        assert_eq!(session.login_info(), &info);

        assert!(matches!(
            session.recv_timeout(Duration::from_secs(3)),
            Some(ServerPacket::JoinGame {
                entity_id: 1337,
                ..
            })
        ));
        assert_eq!(
            session.recv_timeout(Duration::from_secs(3)),
            Some(ServerPacket::KeepAlive(9999))
        );
        assert_eq!(
            session.recv_timeout(Duration::from_secs(3)),
            Some(ServerPacket::MapChunkBulk {
                has_sky: true,
                chunks: vec![BulkChunkData {
                    chunk_x: -2,
                    chunk_z: 5,
                    bitmask: 0,
                    data: vec![0x33u8; 256],
                }],
            })
        );
        assert_eq!(
            session.recv_timeout(Duration::from_secs(3)),
            Some(ServerPacket::SetCompression(16))
        );

        session.send(ClientPacket::KeepAlive(9999)).unwrap();
        session
            .send(ClientPacket::ChatMessage(
                "encrypted online play works!".into(),
            ))
            .unwrap();

        drop(session);
        server.join().unwrap();
    }

    #[test]
    fn online_login_propagates_session_join_failure() {
        let (spki_der, _, _) = test_keypair();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = read_packet(&mut sock, None).unwrap(); // Handshake
            let _ = read_packet(&mut sock, None).unwrap(); // LoginStart

            let req = S01EncryptionRequest {
                server_id: String::new(),
                public_key_der: spki_der,
                verify_token: vec![1, 2, 3, 4],
            };
            write_packet_compressed(
                &mut sock,
                S01_ENCRYPTION_REQUEST_ID,
                &encode_s01_encryption_request(&req),
                None,
            )
            .unwrap();
            sock.flush().unwrap();

            // Client must NOT send C01EncryptionResponse after join_server_fn fails (expects EOF)
            let mut buf = [0u8; 1];
            assert_eq!(sock.read(&mut buf).unwrap(), 0);
        });

        let res = connect_online("127.0.0.1", port, "Steve", |_hash| {
            Err("HTTP 403 InvalidSessionException".to_string())
        });
        assert!(matches!(
            res,
            Err(ProtoError::Disconnected(ref msg)) if msg.contains("HTTP 403 InvalidSessionException")
        ));
        server.join().unwrap();
    }

    #[test]
    fn online_login_handles_encrypted_login_disconnect() {
        let (spki_der, _, priv_key) = test_keypair();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (sock, _) = listener.accept().unwrap();
            let mut stream = MaybeEncryptedStream::from_tcp_stream(sock).unwrap();
            let _ = read_packet(&mut stream, None).unwrap(); // Handshake
            let _ = read_packet(&mut stream, None).unwrap(); // LoginStart

            let req = S01EncryptionRequest {
                server_id: String::new(),
                public_key_der: spki_der,
                verify_token: vec![9, 8, 7, 6],
            };
            write_packet_compressed(
                &mut stream,
                S01_ENCRYPTION_REQUEST_ID,
                &encode_s01_encryption_request(&req),
                None,
            )
            .unwrap();
            stream.flush().unwrap();

            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, C01_ENCRYPTION_RESPONSE_ID);
            let resp = decode_c01_encryption_response(&payload).unwrap();
            let secret: [u8; 16] = priv_key
                .decrypt_pkcs1_v15(&resp.encrypted_shared_secret)
                .unwrap()
                .try_into()
                .unwrap();

            stream.enable_encryption(&secret).unwrap();

            let mut disc = Vec::new();
            write_string(&mut disc, r#"{"text":"Failed to verify username!"}"#).unwrap();
            write_packet_compressed(&mut stream, 0x00, &disc, None).unwrap();
            stream.flush().unwrap();
        });

        let res = connect_online("127.0.0.1", port, "BadSession", |_hash| Ok(()));
        assert!(matches!(
            res,
            Err(ProtoError::Disconnected(ref msg)) if msg == r#"{"text":"Failed to verify username!"}"#
        ));
        server.join().unwrap();
    }

    #[test]
    fn online_login_supports_offline_server_without_encryption() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = read_packet(&mut sock, None).unwrap(); // Handshake
            let _ = read_packet(&mut sock, None).unwrap(); // LoginStart

            let mut succ = Vec::new();
            write_string(&mut succ, "5627dd98-e6be-3c21-b8a8-e92344183641").unwrap();
            write_string(&mut succ, "Steve").unwrap();
            write_packet_compressed(&mut sock, 0x02, &succ, None).unwrap();

            let mut ka = Vec::new();
            write_varint(&mut ka, 42).unwrap();
            write_packet_compressed(&mut sock, 0x00, &ka, None).unwrap();
            sock.flush().unwrap();
        });

        let mut join_called = false;
        let (session, info) = connect_online("127.0.0.1", port, "Steve", |_| {
            join_called = true;
            Ok(())
        })
        .unwrap();

        assert!(!join_called);
        assert!(!session.is_encrypted());
        assert_eq!(info.username, "Steve");
        assert_eq!(
            session.recv_timeout(Duration::from_secs(3)),
            Some(ServerPacket::KeepAlive(42))
        );
        drop(session);
        server.join().unwrap();
    }

    #[test]
    fn online_login_with_configured_client_settings_sends_c15_then_brand() {
        let (spki_der, _, priv_key) = test_keypair();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (switch_tx, switch_rx) = mpsc::channel::<()>();

        let server = thread::spawn(move || {
            let (sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut stream = MaybeEncryptedStream::from_tcp_stream(sock).unwrap();
            let _ = read_packet(&mut stream, None).unwrap(); // Handshake
            let _ = read_packet(&mut stream, None).unwrap(); // LoginStart

            let req = S01EncryptionRequest {
                server_id: String::new(),
                public_key_der: spki_der,
                verify_token: vec![1, 3, 3, 7],
            };
            write_packet_compressed(
                &mut stream,
                S01_ENCRYPTION_REQUEST_ID,
                &encode_s01_encryption_request(&req),
                None,
            )
            .unwrap();
            stream.flush().unwrap();

            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, C01_ENCRYPTION_RESPONSE_ID);
            let resp = decode_c01_encryption_response(&payload).unwrap();
            let secret: [u8; 16] = priv_key
                .decrypt_pkcs1_v15(&resp.encrypted_shared_secret)
                .unwrap()
                .try_into()
                .unwrap();
            stream.enable_encryption(&secret).unwrap();

            let mut succ = Vec::new();
            write_string(&mut succ, "069a79f4-44e9-4726-a5be-fca90e38aaf5").unwrap();
            write_string(&mut succ, "Notch").unwrap();
            write_packet_compressed(&mut stream, 0x02, &succ, None).unwrap();

            let send_join = |s: &mut MaybeEncryptedStream, eid: i32| {
                let mut join = Vec::new();
                join.extend_from_slice(&eid.to_be_bytes());
                join.push(0);
                join.push(0);
                join.push(2);
                join.push(20);
                write_string(&mut join, "default").unwrap();
                join.push(0);
                write_packet_compressed(s, 0x01, &join, None).unwrap();
                s.flush().unwrap();
            };

            // 1. Initial JoinGame -> encrypted C15 (custom) THEN C17 MC|Brand
            send_join(&mut stream, 501);
            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, 0x15);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "ja_JP");
            let mut rest = [0u8; 4];
            Read::read_exact(&mut cur, &mut rest).unwrap();
            assert_eq!(rest, [8, 1, 0, 0x55]);

            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, 0x17);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "MC|Brand");
            assert_eq!(read_string(&mut cur).unwrap(), "vanilla");

            // 2. After into_protocol_client + set_join_client_settings, second JoinGame sends updated C15
            switch_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            send_join(&mut stream, 502);
            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, 0x15);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "es_ES");
            let mut rest = [0u8; 4];
            Read::read_exact(&mut cur, &mut rest).unwrap();
            assert_eq!(rest, [14, 0, 1, 0x7F]);

            let (id, payload) = read_packet(&mut stream, None).unwrap();
            assert_eq!(id, 0x17);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "MC|Brand");
            assert_eq!(read_string(&mut cur).unwrap(), "vanilla");
        });

        let initial = ClientSettings {
            locale: "ja_JP".to_string(),
            view_distance: 8,
            chat_mode: 1,
            chat_colors: false,
            displayed_skin_parts: 0x55,
        };
        let (session, _) =
            connect_online_with_settings("127.0.0.1", port, "Notch", Some(initial), |_| Ok(()))
                .unwrap();
        assert!(session.is_encrypted());
        assert!(matches!(
            session.recv_timeout(Duration::from_secs(3)),
            Some(ServerPacket::JoinGame { entity_id: 501, .. })
        ));

        let proto_client = session.into_protocol_client();
        proto_client.set_join_client_settings(Some(ClientSettings {
            locale: "es_ES".to_string(),
            view_distance: 14,
            chat_mode: 0,
            chat_colors: true,
            displayed_skin_parts: 0x7F,
        }));
        switch_tx.send(()).unwrap();

        let start = std::time::Instant::now();
        let mut got_second_join = false;
        while start.elapsed() < Duration::from_secs(3) {
            if let Some(ServerPacket::JoinGame { entity_id: 502, .. }) = proto_client.try_recv() {
                got_second_join = true;
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        assert!(got_second_join);

        drop(proto_client);
        server.join().unwrap();
    }
}
