//! Minecraft 1.8.9 protocol cryptography (`CryptManager` parity).
//!
//! Implements:
//! - [`minecraft_sha1_hex`]: Exact equivalent of Java's
//!   `new BigInteger(CryptManager.getServerIdHash(serverId, publicKey, secretKey)).toString(16)`.
//! - [`AesCfb8Stream`]: Exact equivalent of `CryptManager.createNetCipherInstance`
//!   using `AES/CFB8/NoPadding` with the 16-byte shared secret as both key and IV.

use aes::Aes128;
use cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, consts::U1, inout::InOutBuf};
use sha1::{Digest, Sha1};

use crate::error::AuthError;

/// Exact length in bytes of the AES-128 shared secret negotiated during login.
pub const SHARED_SECRET_LEN: usize = 16;

/// Computes the raw 20-byte SHA-1 digest used by vanilla 1.8.9's
/// `CryptManager.getServerIdHash(serverId, publicKey, secretKey)`.
///
/// The inputs are hashed in the exact order:
/// 1. `server_id` encoded as ISO-8859-1 (matching `serverId.getBytes("ISO_8859_1")`)
/// 2. `shared_secret` raw bytes (`secretKey.getEncoded()`)
/// 3. `public_key_der` X.509/SubjectPublicKeyInfo DER bytes (`publicKey.getEncoded()`)
pub fn minecraft_sha1_digest(
    server_id: &str,
    shared_secret: &[u8],
    public_key_der: &[u8],
) -> [u8; 20] {
    let mut hasher = Sha1::new();

    // Match Java's `String.getBytes("ISO_8859_1")`:
    // code points U+0000..=U+00FF map directly to their byte value;
    // any higher Unicode scalar value is replaced with '?'.
    if server_id.is_ascii() {
        hasher.update(server_id.as_bytes());
    } else {
        let iso_bytes: Vec<u8> = server_id
            .chars()
            .map(|ch| {
                let cp = ch as u32;
                if cp <= 0xFF { cp as u8 } else { b'?' }
            })
            .collect();
        hasher.update(&iso_bytes);
    }

    hasher.update(shared_secret);
    hasher.update(public_key_der);

    hasher.finalize().into()
}

/// Formats a 20-byte SHA-1 digest exactly as Java's `new BigInteger(digest).toString(16)`.
///
/// Java interprets the 20-byte big-endian digest as a signed two's-complement integer:
/// - If the most-significant bit (`digest[0] & 0x80`) is set, the value is negative:
///   two's-complement negation is applied and a leading `'-'` is prepended.
/// - Leading `'0'` hex characters are stripped (with an all-zero digest formatted as `"0"`).
/// - Hex digits are lowercase.
pub fn format_minecraft_sha1(mut digest: [u8; 20]) -> String {
    let is_negative = (digest[0] & 0x80) != 0;

    if is_negative {
        // Two's complement negation on the 20-byte big-endian signed integer:
        // invert all bits and add 1 with carry propagation from LSB to MSB.
        let mut carry = 1u16;
        for byte in digest.iter_mut().rev() {
            let sum = (!*byte) as u16 + carry;
            *byte = (sum & 0xFF) as u8;
            carry = sum >> 8;
        }
    }

    const HEX_CHARS: &[u8; 16] = b"0123456789abcdef";
    let mut hex_buf = [0u8; 40];
    for (i, &b) in digest.iter().enumerate() {
        hex_buf[i * 2] = HEX_CHARS[(b >> 4) as usize];
        hex_buf[i * 2 + 1] = HEX_CHARS[(b & 0x0F) as usize];
    }

    let hex_str = std::str::from_utf8(&hex_buf).expect("ASCII hex digits are valid UTF-8");
    let trimmed = hex_str.trim_start_matches('0');
    if trimmed.is_empty() {
        return "0".to_owned();
    }

    if is_negative {
        let mut out = String::with_capacity(trimmed.len() + 1);
        out.push('-');
        out.push_str(trimmed);
        out
    } else {
        trimmed.to_owned()
    }
}

/// Computes the Minecraft 1.8.9 server hash string sent to Mojang's session server.
///
/// Exact equivalent of:
/// ```java
/// new BigInteger(CryptManager.getServerIdHash(serverId, publicKey, secretKey)).toString(16)
/// ```
pub fn minecraft_sha1_hex(
    server_id: &str,
    shared_secret: &[u8],
    public_key_der: &[u8],
) -> String {
    format_minecraft_sha1(minecraft_sha1_digest(
        server_id,
        shared_secret,
        public_key_der,
    ))
}

/// Outbound (encrypting) half of Minecraft 1.8.9's `AES/CFB8/NoPadding` stream cipher.
pub struct AesCfb8Encryptor {
    inner: cfb8::Encryptor<Aes128>,
}

impl AesCfb8Encryptor {
    /// Creates a new `AES/CFB8/NoPadding` encryptor using the 16-byte shared secret
    /// as both key and initialization vector, matching `CryptManager.createNetCipherInstance(1, key)`.
    pub fn new(shared_secret: &[u8; SHARED_SECRET_LEN]) -> Self {
        let inner = cfb8::Encryptor::<Aes128>::new(shared_secret.into(), shared_secret.into());
        Self { inner }
    }

    /// Creates a new encryptor from a byte slice, validating that its length is 16 bytes.
    pub fn from_slice(shared_secret: &[u8]) -> Result<Self, AuthError> {
        let key: &[u8; SHARED_SECRET_LEN] =
            shared_secret
                .try_into()
                .map_err(|_| AuthError::InvalidKeyLength {
                    expected: SHARED_SECRET_LEN,
                    actual: shared_secret.len(),
                })?;
        Ok(Self::new(key))
    }

    /// Encrypts `buf` in place, advancing the CFB8 shift register byte-by-byte.
    pub fn encrypt_in_place(&mut self, buf: &mut [u8]) {
        let (blocks, tail) = InOutBuf::from(buf).into_chunks::<U1>();
        debug_assert!(tail.is_empty());
        self.inner.encrypt_blocks_inout_mut(blocks);
    }

    /// Encrypts `plaintext` into a newly allocated buffer.
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let mut out = plaintext.to_vec();
        self.encrypt_in_place(&mut out);
        out
    }
}

/// Inbound (decrypting) half of Minecraft 1.8.9's `AES/CFB8/NoPadding` stream cipher.
pub struct AesCfb8Decryptor {
    inner: cfb8::Decryptor<Aes128>,
}

impl AesCfb8Decryptor {
    /// Creates a new `AES/CFB8/NoPadding` decryptor using the 16-byte shared secret
    /// as both key and initialization vector, matching `CryptManager.createNetCipherInstance(2, key)`.
    pub fn new(shared_secret: &[u8; SHARED_SECRET_LEN]) -> Self {
        let inner = cfb8::Decryptor::<Aes128>::new(shared_secret.into(), shared_secret.into());
        Self { inner }
    }

    /// Creates a new decryptor from a byte slice, validating that its length is 16 bytes.
    pub fn from_slice(shared_secret: &[u8]) -> Result<Self, AuthError> {
        let key: &[u8; SHARED_SECRET_LEN] =
            shared_secret
                .try_into()
                .map_err(|_| AuthError::InvalidKeyLength {
                    expected: SHARED_SECRET_LEN,
                    actual: shared_secret.len(),
                })?;
        Ok(Self::new(key))
    }

    /// Decrypts `buf` in place, advancing the CFB8 shift register byte-by-byte.
    pub fn decrypt_in_place(&mut self, buf: &mut [u8]) {
        let (blocks, tail) = InOutBuf::from(buf).into_chunks::<U1>();
        debug_assert!(tail.is_empty());
        self.inner.decrypt_blocks_inout_mut(blocks);
    }

    /// Decrypts `ciphertext` into a newly allocated buffer.
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Vec<u8> {
        let mut out = ciphertext.to_vec();
        self.decrypt_in_place(&mut out);
        out
    }
}

/// Bidirectional `AES/CFB8/NoPadding` stream encryption wrapper matching Minecraft 1.8.9's
/// `NetworkManager.enableEncryption` / `CryptManager.createNetCipherInstance`.
///
/// Maintains independent encryptor and decryptor shift-register states initialized with the
/// same 16-byte shared secret as both AES-128 key and IV.
pub struct AesCfb8Stream {
    encryptor: AesCfb8Encryptor,
    decryptor: AesCfb8Decryptor,
}

impl AesCfb8Stream {
    /// Creates a bidirectional `AES/CFB8` stream cipher using `shared_secret` as both
    /// the 128-bit AES key and the 16-byte IV.
    pub fn new(shared_secret: &[u8; SHARED_SECRET_LEN]) -> Self {
        Self {
            encryptor: AesCfb8Encryptor::new(shared_secret),
            decryptor: AesCfb8Decryptor::new(shared_secret),
        }
    }

    /// Creates a bidirectional `AES/CFB8` stream cipher from a byte slice, returning
    /// [`AuthError::InvalidKeyLength`] if `shared_secret.len() != 16`.
    pub fn from_slice(shared_secret: &[u8]) -> Result<Self, AuthError> {
        let key: &[u8; SHARED_SECRET_LEN] =
            shared_secret
                .try_into()
                .map_err(|_| AuthError::InvalidKeyLength {
                    expected: SHARED_SECRET_LEN,
                    actual: shared_secret.len(),
                })?;
        Ok(Self::new(key))
    }

    /// Encrypts `buf` in place using the outbound CFB8 stream.
    pub fn encrypt_in_place(&mut self, buf: &mut [u8]) {
        self.encryptor.encrypt_in_place(buf);
    }

    /// Decrypts `buf` in place using the inbound CFB8 stream.
    pub fn decrypt_in_place(&mut self, buf: &mut [u8]) {
        self.decryptor.decrypt_in_place(buf);
    }

    /// Encrypts `plaintext` into a newly allocated buffer using the outbound CFB8 stream.
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Vec<u8> {
        self.encryptor.encrypt(plaintext)
    }

    /// Decrypts `ciphertext` into a newly allocated buffer using the inbound CFB8 stream.
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Vec<u8> {
        self.decryptor.decrypt(ciphertext)
    }

    /// Splits this bidirectional stream into independent outbound encryptor and inbound decryptor halves.
    pub fn split(self) -> (AesCfb8Encryptor, AesCfb8Decryptor) {
        (self.encryptor, self.decryptor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiki_vg_minecraft_sha1_test_vectors() {
        // Official wiki.vg Protocol Encryption test vectors:
        // Passing empty shared_secret and public_key_der hashes the server_id bytes directly.
        assert_eq!(
            minecraft_sha1_hex("Notch", &[], &[]),
            "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48"
        );
        assert_eq!(
            minecraft_sha1_hex("jeb_", &[], &[]),
            "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"
        );
        // Leading zero nibble stripped (39 hex characters):
        assert_eq!(
            minecraft_sha1_hex("simon", &[], &[]),
            "88e16a1019277b15d58faf0541e11910eb756f6"
        );
    }

    #[test]
    fn minecraft_sha1_edge_cases() {
        assert_eq!(format_minecraft_sha1([0x00; 20]), "0");

        let mut one = [0x00; 20];
        one[19] = 0x01;
        assert_eq!(format_minecraft_sha1(one), "1");

        // All 0xFF is -1 in two's complement
        assert_eq!(format_minecraft_sha1([0xFF; 20]), "-1");

        // Most negative 160-bit signed integer (-2^159)
        let mut min_neg = [0x00; 20];
        min_neg[0] = 0x80;
        assert_eq!(
            format_minecraft_sha1(min_neg),
            "-8000000000000000000000000000000000000000"
        );
    }

    #[test]
    fn minecraft_sha1_concatenation_order_matches_crypt_manager() {
        // Verify server_id + shared_secret + public_key_der concatenation produces
        // the exact same hash as hashing the concatenated parts directly.
        let server_id = "srv";
        let secret = b"0123456789abcdef";
        let pubkey = b"DER_PUBLIC_KEY";

        let combined = minecraft_sha1_hex(server_id, secret, pubkey);
        let direct = minecraft_sha1_hex("srv0123456789abcdefDER_PUBLIC_KEY", &[], &[]);
        assert_eq!(combined, direct);
    }

    #[test]
    fn aes_cfb8_roundtrip_across_arbitrary_chunk_boundaries() {
        let secret: [u8; 16] = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf,
            0x4f, 0x3c,
        ];

        // Deterministic payload covering > 2 KiB across non-power-of-two boundaries
        let plaintext: Vec<u8> = (0..2500usize)
            .map(|i| ((i.wrapping_mul(131) ^ (i >> 3)) & 0xFF) as u8)
            .collect();

        // Reference single-shot encryption
        let mut ref_stream = AesCfb8Stream::new(&secret);
        let mut expected_ciphertext = plaintext.clone();
        ref_stream.encrypt_in_place(&mut expected_ciphertext);
        assert_ne!(expected_ciphertext, plaintext);

        // Encrypt & decrypt across various chunk sizes: 1-byte, 7-byte, 1024-byte, and mixed slices
        for &(enc_chunk, dec_chunk) in &[
            (1usize, 1usize),
            (7, 7),
            (1024, 1024),
            (1, 7),
            (7, 1024),
            (1024, 1),
            (13, 29),
        ] {
            let mut enc_stream = AesCfb8Stream::new(&secret);
            let mut ciphertext = plaintext.clone();
            for chunk in ciphertext.chunks_mut(enc_chunk) {
                enc_stream.encrypt_in_place(chunk);
            }

            // Stream cipher output must be completely invariant to chunk boundaries
            assert_eq!(
                ciphertext, expected_ciphertext,
                "ciphertext differed for enc_chunk={enc_chunk}"
            );

            let mut dec_stream = AesCfb8Stream::new(&secret);
            let mut recovered = ciphertext.clone();
            for chunk in recovered.chunks_mut(dec_chunk) {
                dec_stream.decrypt_in_place(chunk);
            }

            assert_eq!(
                recovered, plaintext,
                "roundtrip failed for enc_chunk={enc_chunk}, dec_chunk={dec_chunk}"
            );
        }

        // Also test a single bidirectional stream encrypting and decrypting independently
        let mut bidir = AesCfb8Stream::new(&secret);
        let mut c1 = plaintext[..17].to_vec();
        let mut c2 = expected_ciphertext[..17].to_vec();
        bidir.encrypt_in_place(&mut c1);
        bidir.decrypt_in_place(&mut c2);
        assert_eq!(c1, expected_ciphertext[..17]);
        assert_eq!(c2, plaintext[..17]);
    }

    #[test]
    fn aes_cfb8_nist_sp800_38a_vector() {
        // NIST SP 800-38A Appendix F.3.13 (CFB8-AES128.Encrypt)
        let key: [u8; 16] = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf,
            0x4f, 0x3c,
        ];
        let iv: [u8; 16] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f,
        ];
        let plaintext: [u8; 18] = [
            0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93,
            0x17, 0x2a, 0xae, 0x2d,
        ];
        let expected_ct: [u8; 18] = [
            0x3b, 0x79, 0x42, 0x4c, 0x9c, 0x0d, 0xd4, 0x36, 0xba, 0xce, 0x9e, 0x0e, 0xd4, 0x58,
            0x6a, 0x4f, 0x32, 0xb9,
        ];

        let mut enc = cfb8::Encryptor::<Aes128>::new((&key).into(), (&iv).into());
        let mut buf = plaintext;
        let (enc_blocks, _) = InOutBuf::from(&mut buf[..]).into_chunks::<U1>();
        enc.encrypt_blocks_inout_mut(enc_blocks);
        assert_eq!(buf, expected_ct);

        let mut dec = cfb8::Decryptor::<Aes128>::new((&key).into(), (&iv).into());
        let (dec_blocks, _) = InOutBuf::from(&mut buf[..]).into_chunks::<U1>();
        dec.decrypt_blocks_inout_mut(dec_blocks);
        assert_eq!(buf, plaintext);
    }

    #[test]
    fn aes_cfb8_rejects_invalid_key_length() {
        let err = AesCfb8Stream::from_slice(&[0u8; 15]).err().unwrap();
        assert!(matches!(
            err,
            AuthError::InvalidKeyLength {
                expected: 16,
                actual: 15
            }
        ));
    }
}
