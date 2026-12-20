//! AES/CFB8 encrypted protocol streams and Login-state encryption packet codecs
//! for Minecraft 1.8.9 (Protocol 47).
//!
//! Matches vanilla 1.8.9 `NettyEncryptingDecoder`, `NettyEncryptingEncoder`,
//! `S01PacketEncryptionRequest`, and `C01PacketEncryptionResponse` byte-for-byte.

use std::io::{self, Cursor, Read, Write};

#[cfg(test)]
use valkyria_auth::AesCfb8Stream;
use valkyria_auth::{
    AesCfb8Decryptor, AesCfb8Encryptor, SHARED_SECRET_LEN, minecraft_sha1_hex,
};

#[cfg(test)]
use crate::write_string;
use crate::{ProtoError, read_varint, write_varint};

/// Login-state clientbound packet ID for `S01PacketEncryptionRequest`.
pub const S01_ENCRYPTION_REQUEST_ID: i32 = 0x01;

/// Login-state serverbound packet ID for `C01PacketEncryptionResponse`.
pub const C01_ENCRYPTION_RESPONSE_ID: i32 = 0x01;

/// Maximum UTF-16 code unit length accepted for `server_id` in vanilla 1.8.9
/// (`PacketBuffer.readStringFromBuffer(20)`).
const MAX_SERVER_ID_CHARS: usize = 20;

/// Maximum byte array length accepted by Login encryption packets (64 KiB).
const MAX_LOGIN_BYTE_ARRAY_LEN: i32 = 64 * 1024;

/// Maximum plaintext chunk size encrypted per `Write::write` call to keep scratch memory bounded.
const MAX_WRITE_CHUNK: usize = 16 * 1024;

/// Streaming `std::io::Read` adapter that transparently decrypts an incoming
/// `AES/CFB8/NoPadding` byte stream (matching vanilla's `NettyEncryptingDecoder`).
///
/// Works directly with [`crate::read_packet`], `BufReader`, and `TcpStream`.
pub struct EncryptedReader<R: Read> {
    inner: R,
    decryptor: AesCfb8Decryptor,
}

impl<R: Read> EncryptedReader<R> {
    /// Wraps `inner` with an `AES/CFB8/NoPadding` decryptor keyed with `shared_secret`
    /// (used as both AES-128 key and IV).
    pub fn new(inner: R, shared_secret: &[u8; SHARED_SECRET_LEN]) -> Self {
        Self {
            inner,
            decryptor: AesCfb8Decryptor::new(shared_secret),
        }
    }

    /// Wraps `inner` using an existing [`AesCfb8Decryptor`].
    pub fn from_decryptor(inner: R, decryptor: AesCfb8Decryptor) -> Self {
        Self { inner, decryptor }
    }

    /// Returns a shared reference to the underlying reader.
    pub fn get_ref(&self) -> &R {
        &self.inner
    }

    /// Returns a mutable reference to the underlying reader.
    pub fn get_mut(&mut self) -> &mut R {
        &mut self.inner
    }

    /// Unwraps this `EncryptedReader`, returning the underlying reader.
    pub fn into_inner(self) -> R {
        self.inner
    }
}

impl<R: Read> Read for EncryptedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.decryptor.decrypt_in_place(&mut buf[..n]);
        }
        Ok(n)
    }
}

/// Streaming `std::io::Write` adapter that transparently encrypts an outgoing
/// `AES/CFB8/NoPadding` byte stream (matching vanilla's `NettyEncryptingEncoder`).
///
/// Works directly with [`crate::write_packet`], [`crate::write_packet_compressed`],
/// `BufWriter`, and `TcpStream`. Handles short writes and `Interrupted`/`WouldBlock`
/// without ever desynchronizing the CFB8 shift register.
pub struct EncryptedWriter<W: Write> {
    inner: W,
    encryptor: AesCfb8Encryptor,
    pending: Vec<u8>,
    pending_pos: usize,
}

impl<W: Write> EncryptedWriter<W> {
    /// Wraps `inner` with an `AES/CFB8/NoPadding` encryptor keyed with `shared_secret`
    /// (used as both AES-128 key and IV).
    pub fn new(inner: W, shared_secret: &[u8; SHARED_SECRET_LEN]) -> Self {
        Self::from_encryptor(inner, AesCfb8Encryptor::new(shared_secret))
    }

    /// Wraps `inner` using an existing [`AesCfb8Encryptor`].
    pub fn from_encryptor(inner: W, encryptor: AesCfb8Encryptor) -> Self {
        Self {
            inner,
            encryptor,
            pending: Vec::new(),
            pending_pos: 0,
        }
    }

    /// Returns a shared reference to the underlying writer.
    pub fn get_ref(&self) -> &W {
        &self.inner
    }

    /// Returns a mutable reference to the underlying writer.
    pub fn get_mut(&mut self) -> &mut W {
        &mut self.inner
    }

    /// Unwraps this `EncryptedWriter`, returning the underlying writer.
    ///
    /// Callers using non-blocking writers should call [`Write::flush`] first to ensure
    /// any buffered ciphertext has been written out.
    pub fn into_inner(self) -> W {
        self.inner
    }

    fn drain_pending(&mut self) -> io::Result<()> {
        while self.pending_pos < self.pending.len() {
            match self.inner.write(&self.pending[self.pending_pos..]) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "failed to write encrypted bytes to underlying writer",
                    ));
                }
                Ok(n) => {
                    self.pending_pos += n;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        self.pending.clear();
        self.pending_pos = 0;
        Ok(())
    }
}

impl<W: Write> Write for EncryptedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.pending.is_empty() {
            self.drain_pending()?;
        }
        if buf.is_empty() {
            return Ok(0);
        }

        let n = buf.len().min(MAX_WRITE_CHUNK);
        self.pending.clear();
        self.pending_pos = 0;
        self.pending.extend_from_slice(&buf[..n]);
        self.encryptor.encrypt_in_place(&mut self.pending);

        match self.drain_pending() {
            Ok(()) => Ok(n),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(n),
            Err(e) => Err(e),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.drain_pending()?;
        self.inner.flush()
    }
}

/// Constructs a paired [`EncryptedReader`] and [`EncryptedWriter`] from an
/// [`AesCfb8Stream`] initialized with `shared_secret`.
#[cfg(test)]
fn encrypted_stream_pair<R: Read, W: Write>(
    reader: R,
    writer: W,
    shared_secret: &[u8; SHARED_SECRET_LEN],
) -> (EncryptedReader<R>, EncryptedWriter<W>) {
    let (encryptor, decryptor) = AesCfb8Stream::new(shared_secret).split();
    (
        EncryptedReader::from_decryptor(reader, decryptor),
        EncryptedWriter::from_encryptor(writer, encryptor),
    )
}

/// Decoded Login-state `S01PacketEncryptionRequest` (packet ID `0x01`).
///
/// Wire format (vanilla 1.8.9):
/// - `server_id`: `String` (max 20 UTF-16 chars, `PacketBuffer.readStringFromBuffer(20)`)
/// - `public_key_der`: `ByteArray` (`VarInt` len + X.509/SubjectPublicKeyInfo DER bytes)
/// - `verify_token`: `ByteArray` (`VarInt` len + raw token bytes)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S01EncryptionRequest {
    pub server_id: String,
    pub public_key_der: Vec<u8>,
    pub verify_token: Vec<u8>,
}

/// Login-state `C01PacketEncryptionResponse` (packet ID `0x01`).
///
/// Wire format (vanilla 1.8.9):
/// - `encrypted_shared_secret`: `ByteArray` (`VarInt` len + RSA PKCS#1 v1.5 encrypted secret)
/// - `encrypted_verify_token`: `ByteArray` (`VarInt` len + RSA PKCS#1 v1.5 encrypted token)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct C01EncryptionResponse {
    pub encrypted_shared_secret: Vec<u8>,
    pub encrypted_verify_token: Vec<u8>,
}

fn read_byte_array(cur: &mut Cursor<&[u8]>) -> Result<Vec<u8>, ProtoError> {
    let len = read_varint(cur)?;
    if !(0..=MAX_LOGIN_BYTE_ARRAY_LEN).contains(&len) {
        return Err(ProtoError::InvalidLength(len));
    }
    let len_usize = len as usize;
    let remaining = cur.get_ref().len().saturating_sub(cur.position() as usize);
    if len_usize > remaining {
        return Err(ProtoError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            format!("byte array truncated: expected {len_usize} bytes, only {remaining} remaining"),
        )));
    }
    let mut buf = vec![0u8; len_usize];
    cur.read_exact(&mut buf)?;
    Ok(buf)
}

fn write_byte_array(out: &mut Vec<u8>, bytes: &[u8]) {
    write_varint(out, bytes.len() as i32).expect("writing VarInt to Vec<u8> is infallible");
    out.extend_from_slice(bytes);
}

/// Decodes the payload of a Login-state `S01PacketEncryptionRequest` (`0x01`) byte-for-byte
/// matching vanilla 1.8.9 `S01PacketEncryptionRequest.readPacketData`.
pub fn decode_s01_encryption_request(payload: &[u8]) -> Result<S01EncryptionRequest, ProtoError> {
    let mut cur = Cursor::new(payload);

    // Vanilla uses `PacketBuffer.readStringFromBuffer(20)`:
    // max encoded UTF-8 byte length is 20 * 4 = 80, and max UTF-16 length is 20.
    let str_byte_len = read_varint(&mut cur)?;
    if !(0..=(MAX_SERVER_ID_CHARS as i32 * 4)).contains(&str_byte_len) {
        return Err(ProtoError::InvalidLength(str_byte_len));
    }
    let str_len_usize = str_byte_len as usize;
    let remaining = payload.len().saturating_sub(cur.position() as usize);
    if str_len_usize > remaining {
        return Err(ProtoError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            format!(
                "server_id string truncated: expected {str_len_usize} bytes, only {remaining} remaining"
            ),
        )));
    }
    let mut str_bytes = vec![0u8; str_len_usize];
    cur.read_exact(&mut str_bytes)?;
    let server_id = String::from_utf8(str_bytes)?;
    if server_id.encode_utf16().count() > MAX_SERVER_ID_CHARS {
        return Err(ProtoError::InvalidPacket(format!(
            "S01EncryptionRequest server_id exceeds {MAX_SERVER_ID_CHARS} characters"
        )));
    }

    let public_key_der = read_byte_array(&mut cur)?;
    let verify_token = read_byte_array(&mut cur)?;

    Ok(S01EncryptionRequest {
        server_id,
        public_key_der,
        verify_token,
    })
}

/// Encodes a Login-state `S01PacketEncryptionRequest` (`0x01`) payload matching vanilla 1.8.9
/// `S01PacketEncryptionRequest.writePacketData`.
#[cfg(test)]
pub(crate) fn encode_s01_encryption_request(req: &S01EncryptionRequest) -> Vec<u8> {
    let mut buf = Vec::with_capacity(
        5 + req.server_id.len() + 5 + req.public_key_der.len() + 5 + req.verify_token.len(),
    );
    write_string(&mut buf, &req.server_id).expect("writing string to Vec<u8> is infallible");
    write_byte_array(&mut buf, &req.public_key_der);
    write_byte_array(&mut buf, &req.verify_token);
    buf
}

/// Encodes a Login-state `C01PacketEncryptionResponse` (`0x01`) payload byte-for-byte
/// matching vanilla 1.8.9 `C01PacketEncryptionResponse.writePacketData`.
pub fn encode_c01_encryption_response(resp: &C01EncryptionResponse) -> Vec<u8> {
    let mut buf = Vec::with_capacity(
        5 + resp.encrypted_shared_secret.len() + 5 + resp.encrypted_verify_token.len(),
    );
    write_byte_array(&mut buf, &resp.encrypted_shared_secret);
    write_byte_array(&mut buf, &resp.encrypted_verify_token);
    buf
}

/// Decodes the payload of a Login-state `C01PacketEncryptionResponse` (`0x01`) matching
/// vanilla 1.8.9 `C01PacketEncryptionResponse.readPacketData`.
#[cfg(test)]
pub(crate) fn decode_c01_encryption_response(payload: &[u8]) -> Result<C01EncryptionResponse, ProtoError> {
    let mut cur = Cursor::new(payload);
    let encrypted_shared_secret = read_byte_array(&mut cur)?;
    let encrypted_verify_token = read_byte_array(&mut cur)?;
    Ok(C01EncryptionResponse {
        encrypted_shared_secret,
        encrypted_verify_token,
    })
}

/// Computes the Minecraft 1.8.9 login server hash string sent to Mojang's session server.
///
/// Delegates to [`valkyria_auth::minecraft_sha1_hex`], matching:
/// ```java
/// new BigInteger(CryptManager.getServerIdHash(serverId, publicKey, secretKey)).toString(16)
/// ```
pub fn compute_login_server_hash(
    req: &S01EncryptionRequest,
    shared_secret: &[u8; 16],
) -> String {
    minecraft_sha1_hex(&req.server_id, shared_secret, &req.public_key_der)
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, BufWriter};

    use super::*;
    use crate::packets::{BulkChunkData, ServerPacket};
    use crate::{read_packet, write_packet, write_packet_compressed};

    const TEST_SECRET: [u8; 16] = [
        0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f,
        0x3c,
    ];

    /// Helper writer that only accepts at most `max_per_write` bytes per `write()` call,
    /// verifying `EncryptedWriter` never desynchronizes on short writes.
    struct ShortWriter {
        out: Vec<u8>,
        max_per_write: usize,
    }

    impl Write for ShortWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let n = buf.len().min(self.max_per_write);
            self.out.extend_from_slice(&buf[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Helper reader that yields at most `max_per_read` bytes per `read()` call,
    /// verifying `EncryptedReader` handles arbitrary TCP fragmentation cleanly.
    struct FragmentedReader<'a> {
        data: &'a [u8],
        pos: usize,
        max_per_read: usize,
    }

    impl Read for FragmentedReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let remaining = self.data.len() - self.pos;
            if remaining == 0 {
                return Ok(0);
            }
            let n = buf.len().min(remaining).min(self.max_per_read);
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    fn build_s26_map_chunk_bulk_payload() -> (Vec<u8>, ServerPacket) {
        // Two chunk columns with realistic section + biome data (compresses heavily with zlib).
        let chunk_a_data: Vec<u8> = (0..(12_288 + 256))
            .map(|i| ((i / 17) ^ (i % 5)) as u8)
            .collect();
        let chunk_b_data: Vec<u8> = vec![0x11u8; 256];

        let mut payload = Vec::new();
        payload.push(1); // has_sky = true
        write_varint(&mut payload, 2).unwrap(); // 2 chunks

        // Column A metadata (1 section -> bitmask 0x0001 -> 8192 blocks + 2048 blocklight + 2048 skylight + 256 biomes = 12544 bytes)
        payload.extend_from_slice(&(-3i32).to_be_bytes());
        payload.extend_from_slice(&7i32.to_be_bytes());
        payload.extend_from_slice(&0x0001u16.to_be_bytes());

        // Column B metadata (0 sections -> bitmask 0x0000 -> 256 biomes)
        payload.extend_from_slice(&4i32.to_be_bytes());
        payload.extend_from_slice(&(-9i32).to_be_bytes());
        payload.extend_from_slice(&0x0000u16.to_be_bytes());

        // Raw chunk column bytes
        payload.extend_from_slice(&chunk_a_data);
        payload.extend_from_slice(&chunk_b_data);

        let expected = ServerPacket::MapChunkBulk {
            has_sky: true,
            chunks: vec![
                BulkChunkData {
                    chunk_x: -3,
                    chunk_z: 7,
                    bitmask: 0x0001,
                    data: chunk_a_data,
                },
                BulkChunkData {
                    chunk_x: 4,
                    chunk_z: -9,
                    bitmask: 0x0000,
                    data: chunk_b_data,
                },
            ],
        };
        (payload, expected)
    }

    #[test]
    fn encrypted_and_compressed_packet_roundtrip_multiple_sizes_and_s26_bulk() {
        let threshold = Some(256);

        // 1. Small uncompressed-below-threshold KeepAlive (0x00)
        let mut keep_alive = Vec::new();
        write_varint(&mut keep_alive, 123_456).unwrap();

        // 2. Medium Chat packet (0x02) near threshold
        let mut chat = Vec::new();
        let chat_json = format!(
            r#"{{"text":"{}"}}"#,
            "Encrypted Minecraft 1.8.9 protocol stream! ".repeat(8)
        );
        write_string(&mut chat, &chat_json).unwrap();
        chat.push(0);

        // 3. Large compressed S26MapChunkBulk (0x26)
        let (bulk_payload, expected_bulk_pkt) = build_s26_map_chunk_bulk_payload();
        assert!(bulk_payload.len() > 12_000);

        // 4. Tiny empty-ish payload right after large packet to confirm cipher stays synced
        let mut held = Vec::new();
        held.push(5); // S09PacketHeldItemChange(5)

        // 5. Large incompressible-ish payload > MAX_WRITE_CHUNK (16 KiB) to exercise multi-chunk write path
        let huge_payload: Vec<u8> = (0..24_000usize)
            .map(|i| ((i.wrapping_mul(73) ^ (i >> 5)) & 0xFF) as u8)
            .collect();

        // Write all 5 packets through EncryptedWriter wrapping a ShortWriter (writes 7 bytes at a time)
        let mut enc_writer = EncryptedWriter::new(
            ShortWriter {
                out: Vec::new(),
                max_per_write: 7,
            },
            &TEST_SECRET,
        );
        write_packet_compressed(&mut enc_writer, 0x00, &keep_alive, threshold).unwrap();
        write_packet_compressed(&mut enc_writer, 0x02, &chat, threshold).unwrap();
        write_packet_compressed(&mut enc_writer, 0x26, &bulk_payload, threshold).unwrap();
        write_packet_compressed(&mut enc_writer, 0x09, &held, threshold).unwrap();
        write_packet_compressed(&mut enc_writer, 0x3F, &huge_payload, threshold).unwrap();
        enc_writer.flush().unwrap();

        let wire_ciphertext = enc_writer.into_inner().out;

        // Verify the ciphertext on the wire differs completely from plaintext framing
        let mut plaintext_wire = Vec::new();
        write_packet_compressed(&mut plaintext_wire, 0x00, &keep_alive, threshold).unwrap();
        write_packet_compressed(&mut plaintext_wire, 0x02, &chat, threshold).unwrap();
        write_packet_compressed(&mut plaintext_wire, 0x26, &bulk_payload, threshold).unwrap();
        write_packet_compressed(&mut plaintext_wire, 0x09, &held, threshold).unwrap();
        write_packet_compressed(&mut plaintext_wire, 0x3F, &huge_payload, threshold).unwrap();
        assert_eq!(wire_ciphertext.len(), plaintext_wire.len());
        assert_ne!(wire_ciphertext, plaintext_wire);

        // Read all 5 packets back through EncryptedReader over a FragmentedReader (3 bytes per read)
        let mut enc_reader = EncryptedReader::new(
            FragmentedReader {
                data: &wire_ciphertext,
                pos: 0,
                max_per_read: 3,
            },
            &TEST_SECRET,
        );

        let (id0, p0) = read_packet(&mut enc_reader, threshold).unwrap();
        assert_eq!(id0, 0x00);
        assert_eq!(
            ServerPacket::decode(id0, &p0).unwrap(),
            ServerPacket::KeepAlive(123_456)
        );

        let (id1, p1) = read_packet(&mut enc_reader, threshold).unwrap();
        assert_eq!(id1, 0x02);
        assert_eq!(
            ServerPacket::decode(id1, &p1).unwrap(),
            ServerPacket::Chat {
                json: chat_json,
                position: 0,
            }
        );

        let (id2, p2) = read_packet(&mut enc_reader, threshold).unwrap();
        assert_eq!(id2, 0x26);
        assert_eq!(ServerPacket::decode(id2, &p2).unwrap(), expected_bulk_pkt);

        let (id3, p3) = read_packet(&mut enc_reader, threshold).unwrap();
        assert_eq!(id3, 0x09);
        assert_eq!(
            ServerPacket::decode(id3, &p3).unwrap(),
            ServerPacket::HeldItemChange(5)
        );

        let (id4, p4) = read_packet(&mut enc_reader, threshold).unwrap();
        assert_eq!(id4, 0x3F);
        assert_eq!(p4, huge_payload);
    }

    #[test]
    fn encrypted_stream_pair_works_with_buf_reader_and_buf_writer() {
        let mut wire = Vec::new();
        {
            let (_unused_r, enc_w) = encrypted_stream_pair(io::empty(), &mut wire, &TEST_SECRET);
            let mut bw = BufWriter::new(enc_w);
            write_packet(&mut bw, 0x00, b"first").unwrap();
            write_packet_compressed(&mut bw, 0x01, &[0xAB; 1024], Some(64)).unwrap();
            bw.flush().unwrap();
        }

        let (enc_r, _unused_w) = encrypted_stream_pair(Cursor::new(&wire), io::sink(), &TEST_SECRET);
        let mut br = BufReader::new(enc_r);
        assert_eq!(read_packet(&mut br, None).unwrap(), (0x00, b"first".to_vec()));
        assert_eq!(
            read_packet(&mut br, Some(64)).unwrap(),
            (0x01, vec![0xAB; 1024])
        );
    }

    #[test]
    fn encrypted_writer_handles_would_block_without_cipher_desync() {
        /// Writer that returns `WouldBlock` every second call, writing 5 bytes on success.
        struct FlakyNonBlockingWriter {
            out: Vec<u8>,
            call_count: usize,
        }

        impl Write for FlakyNonBlockingWriter {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.call_count += 1;
                if self.call_count % 2 == 1 {
                    return Err(io::Error::from(io::ErrorKind::WouldBlock));
                }
                let n = buf.len().min(5);
                self.out.extend_from_slice(&buf[..n]);
                Ok(n)
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let plaintext = b"The quick brown fox jumps over the lazy dog 0123456789!";
        let mut writer = EncryptedWriter::new(
            FlakyNonBlockingWriter {
                out: Vec::new(),
                call_count: 0,
            },
            &TEST_SECRET,
        );

        let mut offset = 0;
        while offset < plaintext.len() {
            match writer.write(&plaintext[offset..]) {
                Ok(n) => offset += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => panic!("unexpected error: {e}"),
            }
        }
        loop {
            match writer.flush() {
                Ok(()) => break,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => panic!("unexpected flush error: {e}"),
            }
        }

        let ciphertext = writer.into_inner().out;
        let mut reader = EncryptedReader::new(Cursor::new(ciphertext), &TEST_SECRET);
        let mut recovered = Vec::new();
        reader.read_to_end(&mut recovered).unwrap();
        assert_eq!(recovered, plaintext);
    }

    #[test]
    fn s01_encryption_request_decode_and_encode_roundtrip() {
        let req = S01EncryptionRequest {
            server_id: String::new(), // Vanilla 1.7+/1.8.9 online servers send empty server_id
            public_key_der: vec![0x30, 0x81, 0x9F, 0x30, 0x0D, 0x06, 0x09, 0x2A, 0x86, 0x48],
            verify_token: vec![0xDE, 0xAD, 0xBE, 0xEF],
        };

        let encoded = encode_s01_encryption_request(&req);

        // Verify exact vanilla wire byte layout:
        // server_id = "" -> [0x00]
        // public_key_der len = 10 -> [0x0A, 10 bytes...]
        // verify_token len = 4 -> [0x04, 0xDE, 0xAD, 0xBE, 0xEF]
        let mut expected_bytes = Vec::new();
        expected_bytes.push(0x00);
        expected_bytes.push(10);
        expected_bytes.extend_from_slice(&req.public_key_der);
        expected_bytes.push(4);
        expected_bytes.extend_from_slice(&req.verify_token);
        assert_eq!(encoded, expected_bytes);

        let decoded = decode_s01_encryption_request(&encoded).unwrap();
        assert_eq!(decoded, req);

        // Also test non-empty server_id up to 20 chars
        let req_non_empty = S01EncryptionRequest {
            server_id: "12345678901234567890".to_string(),
            public_key_der: vec![0xAA; 162], // typical 1024-bit RSA X.509 SPKI DER size
            verify_token: vec![1, 2, 3, 4],
        };
        let encoded2 = encode_s01_encryption_request(&req_non_empty);
        assert_eq!(decode_s01_encryption_request(&encoded2).unwrap(), req_non_empty);
    }

    #[test]
    fn s01_encryption_request_rejects_oversized_server_id_and_truncated_data() {
        // 21-char server_id violates vanilla `readStringFromBuffer(20)`
        let bad_req = S01EncryptionRequest {
            server_id: "123456789012345678901".to_string(),
            public_key_der: vec![1, 2, 3],
            verify_token: vec![4, 5, 6, 7],
        };
        let encoded = encode_s01_encryption_request(&bad_req);
        assert!(matches!(
            decode_s01_encryption_request(&encoded),
            Err(ProtoError::InvalidPacket(_))
        ));

        // Truncated verify_token returns UnexpectedEof (without OOM)
        let mut truncated = Vec::new();
        write_string(&mut truncated, "").unwrap();
        write_varint(&mut truncated, 4).unwrap();
        truncated.extend_from_slice(&[1, 2, 3, 4]);
        write_varint(&mut truncated, 128).unwrap();
        truncated.extend_from_slice(&[0xFF; 2]);
        assert!(matches!(
            decode_s01_encryption_request(&truncated),
            Err(ProtoError::Io(ref e)) if e.kind() == io::ErrorKind::UnexpectedEof
        ));
    }

    #[test]
    fn c01_encryption_response_encode_and_decode_roundtrip() {
        let resp = C01EncryptionResponse {
            encrypted_shared_secret: vec![0x42; 128], // 1024-bit RSA ciphertext block
            encrypted_verify_token: vec![0x99; 128],
        };

        let encoded = encode_c01_encryption_response(&resp);

        // Verify exact vanilla wire byte layout:
        // VarInt(128) = [0x80, 0x01] followed by 128 bytes, repeated for verify_token.
        let mut expected = Vec::new();
        expected.extend_from_slice(&[0x80, 0x01]);
        expected.extend_from_slice(&[0x42; 128]);
        expected.extend_from_slice(&[0x80, 0x01]);
        expected.extend_from_slice(&[0x99; 128]);
        assert_eq!(encoded, expected);

        let decoded = decode_c01_encryption_response(&encoded).unwrap();
        assert_eq!(decoded, resp);

        // Framed roundtrip over packet 0x01
        let mut wire = Vec::new();
        write_packet(&mut wire, C01_ENCRYPTION_RESPONSE_ID, &encoded).unwrap();
        let (pkt_id, payload) = read_packet(&mut Cursor::new(&wire), None).unwrap();
        assert_eq!(pkt_id, C01_ENCRYPTION_RESPONSE_ID);
        assert_eq!(decode_c01_encryption_response(&payload).unwrap(), resp);
    }

    #[test]
    fn compute_login_server_hash_matches_minecraft_sha1_hex() {
        let req = S01EncryptionRequest {
            server_id: "mc.hypixel.net".to_string(),
            public_key_der: vec![0x30, 0x81, 0x9F, 0x01, 0x02, 0x03],
            verify_token: vec![0x0A, 0x0B, 0x0C, 0x0D],
        };

        let hash = compute_login_server_hash(&req, &TEST_SECRET);
        let expected = minecraft_sha1_hex(&req.server_id, &TEST_SECRET, &req.public_key_der);
        assert_eq!(hash, expected);

        // Official wiki.vg vector parity when server_id + secret + pubkey concatenate to "jeb_"
        // (empty server_id, 16-byte secret, non-empty pubkey)
        let req_empty = S01EncryptionRequest {
            server_id: String::new(),
            public_key_der: b"pubkey_der".to_vec(),
            verify_token: vec![1, 2, 3, 4],
        };
        assert_eq!(
            compute_login_server_hash(&req_empty, &TEST_SECRET),
            minecraft_sha1_hex("", &TEST_SECRET, b"pubkey_der")
        );
    }
}
