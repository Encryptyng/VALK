//! Minecraft 1.8.9 (Protocol Version 47) wire primitives, packet codecs, and TCP client.

pub mod client;
pub mod encrypted_stream;
pub mod lan_detector;
pub mod online_client;
pub mod packets;
pub mod server_pinger;
pub mod srv;

use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use thiserror::Error;

pub use client::{ClientSettings, LoginInfo, ProtocolClient};
pub use srv::{SrvRecord, resolve_minecraft_srv, should_query_srv};
pub use online_client::{
    OnlineSessionHandle, connect_online_with_settings, connect_online_with_timeout_and_settings,
};
pub use encrypted_stream::{
    C01_ENCRYPTION_RESPONSE_ID, C01EncryptionResponse, EncryptedReader, EncryptedWriter,
    S01_ENCRYPTION_REQUEST_ID, S01EncryptionRequest, compute_login_server_hash,
    decode_s01_encryption_request, encode_c01_encryption_response,
};
pub use valkyria_core::BlockPos;
pub use valkyria_nbt::{ItemStack, NbtCompound};
pub use lan_detector::{LanServerDetector, LanServerEntry, parse_lan_ping_packet};
pub use packets::{
    BlockChangeRecord, BulkChunkData, ClientPacket, CombatEvent, EntityAttributeModifier,
    EntityMetadataEntry, EntityMetadataValue, EntityProperty, MapDataTail, MapIconWire,
    MerchantOfferWire, PlayerListEntry, ServerPacket, WorldBorderEvent, c17_beacon, c17_book_edit,
    c17_command_block, c17_item_name, c17_trade_select, decode_s34_maps_tail, decode_s3f_trade_list,
    decode_s42_combat_event_tail, decode_world_border_tail, read_entity_metadata,
};

/// Minecraft 1.8.9 protocol version number.
pub const PROTOCOL_VERSION_189: i32 = 47;

/// Maximum framed packet byte length representable in a vanilla 1.8.9 3-byte (21-bit) VarInt
/// frame header (`(1 << 21) - 1 = 2_097_151`, `MessageDeserializer2.java` / `MessageSerializer2.java`).
pub const MAX_PACKET_LEN: i32 = (1 << 21) - 1;

/// Maximum decompressed packet byte length accepted by vanilla 1.8.9 `NettyCompressionDecoder`
/// (`2_097_152` bytes = 2 MiB, `NettyCompressionDecoder.java:31-33`).
pub const MAX_UNCOMPRESSED_PACKET_LEN: i32 = 2_097_152;

#[derive(Debug, Error)]
pub enum ProtoError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("varint exceeds 5 bytes")]
    VarIntTooLong,
    #[error("invalid UTF-8 string: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("packet length invalid: {0}")]
    InvalidLength(i32),
    #[error("unexpected packet id: 0x{0:02x}")]
    UnexpectedPacket(i32),
    #[error("Failed to login: Invalid session (server requires Microsoft/online-mode authentication)")]
    OnlineModeUnsupported,
    #[error("disconnected by server: {0}")]
    Disconnected(String),
    #[error("connection closed")]
    ChannelClosed,
    #[error("invalid packet data: {0}")]
    InvalidPacket(String),
    #[error("NBT error: {0}")]
    Nbt(#[from] valkyria_nbt::NbtError),
}

#[inline]
fn encode_varint_stack(value: i32) -> ([u8; 5], usize) {
    let mut u = value as u32;
    let mut buf = [0u8; 5];
    let mut n = 0usize;
    loop {
        let mut byte = (u & 0x7F) as u8;
        u >>= 7;
        if u != 0 {
            byte |= 0x80;
        }
        buf[n] = byte;
        n += 1;
        if u == 0 {
            break;
        }
    }
    (buf, n)
}

#[inline]
fn read_varint_slice(bytes: &[u8]) -> Result<(i32, usize), ProtoError> {
    let mut num_read = 0u32;
    let mut result = 0i32;
    for (idx, &read) in bytes.iter().enumerate() {
        let val = i32::from(read & 0x7F);
        result |= val << (7 * num_read);
        num_read += 1;
        if (read & 0x80) == 0 {
            return Ok((result, idx + 1));
        }
        if num_read >= 5 {
            return Err(ProtoError::VarIntTooLong);
        }
    }
    Err(ProtoError::Io(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "unexpected EOF while reading varint",
    )))
}

pub fn write_varint<W: Write>(w: &mut W, value: i32) -> io::Result<()> {
    let (buf, n) = encode_varint_stack(value);
    w.write_all(&buf[..n])
}

pub fn read_varint<R: Read>(r: &mut R) -> Result<i32, ProtoError> {
    let mut num_read = 0u32;
    let mut result = 0i32;
    loop {
        let mut buf = [0u8; 1];
        r.read_exact(&mut buf)?;
        let read = buf[0];
        let val = (read & 0x7F) as i32;
        result |= val << (7 * num_read);
        num_read += 1;
        if (read & 0x80) == 0 {
            break;
        }
        if num_read >= 5 {
            return Err(ProtoError::VarIntTooLong);
        }
    }
    Ok(result)
}

pub fn write_varlong<W: Write>(w: &mut W, value: i64) -> io::Result<()> {
    let mut u = value as u64;
    let mut buf = [0u8; 10];
    let mut n = 0usize;
    loop {
        let mut byte = (u & 0x7F) as u8;
        u >>= 7;
        if u != 0 {
            byte |= 0x80;
        }
        buf[n] = byte;
        n += 1;
        if u == 0 {
            break;
        }
    }
    w.write_all(&buf[..n])
}

pub fn read_varlong<R: Read>(r: &mut R) -> Result<i64, ProtoError> {
    let mut num_read = 0u32;
    let mut result = 0u64;
    loop {
        let mut buf = [0u8; 1];
        r.read_exact(&mut buf)?;
        let read = buf[0];
        let val = u64::from(read & 0x7F);
        result |= val << (7 * num_read);
        num_read += 1;
        if (read & 0x80) == 0 {
            break;
        }
        if num_read >= 10 {
            return Err(ProtoError::InvalidPacket("varlong exceeds 10 bytes".into()));
        }
    }
    Ok(result as i64)
}

pub fn write_string<W: Write>(w: &mut W, s: &str) -> io::Result<()> {
    // Vanilla 1.8.9 `PacketBuffer.writeString` (`PacketBuffer.java:207-215`):
    // rejects encoded UTF-8 byte lengths exceeding 32767 bytes.
    if s.len() > 32_767 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "String too big (was {} bytes encoded, max 32767)",
                s.len()
            ),
        ));
    }
    write_varint(w, s.len() as i32)?;
    w.write_all(s.as_bytes())
}

pub fn read_string<R: Read>(r: &mut R) -> Result<String, ProtoError> {
    let len = read_varint(r)?;
    if !(0..=1_048_576).contains(&len) {
        return Err(ProtoError::InvalidLength(len));
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    // Match vanilla PacketBuffer.java:198 (`new String(bytes, Charsets.UTF_8)`), which replaces
    // invalid UTF-8 sequences with U+FFFD instead of dropping the packet.
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Read a vanilla 1.8.9 3-byte (21-bit) VarInt frame length (`MessageDeserializer2.java:14-42`).
///
/// Rejects any length header whose VarInt exceeds 3 bytes (including non-canonical 4/5-byte
/// encodings) with `ProtoError::InvalidPacket("length wider than 21-bit")`.
pub fn read_frame_length<R: Read>(r: &mut R) -> Result<i32, ProtoError> {
    let mut result = 0i32;
    for byte_idx in 0..3u32 {
        let mut buf = [0u8; 1];
        r.read_exact(&mut buf)?;
        let read = buf[0];
        result |= i32::from(read & 0x7F) << (7 * byte_idx);
        if (read & 0x80) == 0 {
            return Ok(result);
        }
    }
    Err(ProtoError::InvalidPacket(
        "length wider than 21-bit".into(),
    ))
}

/// Write an uncompressed framed 1.8.9 packet (`VarInt len | VarInt id | payload`).
pub fn write_packet<W: Write>(w: &mut W, packet_id: i32, payload: &[u8]) -> io::Result<()> {
    write_packet_compressed(w, packet_id, payload, None)
}

struct PacketCodecScratch {
    tx_frame: Vec<u8>,
    compressor: Compress,
    rx_raw: Vec<u8>,
    rx_decomp: Vec<u8>,
    decompressor: Decompress,
}

impl PacketCodecScratch {
    fn new() -> Self {
        Self {
            tx_frame: Vec::with_capacity(4096),
            compressor: Compress::new(Compression::fast(), true),
            rx_raw: Vec::with_capacity(4096),
            rx_decomp: Vec::new(),
            decompressor: Decompress::new(true),
        }
    }
}

thread_local! {
    static PACKET_CODEC_SCRATCH: RefCell<PacketCodecScratch> =
        RefCell::new(PacketCodecScratch::new());
}

fn compress_zlib_two_slices(
    comp: &mut Compress,
    head: &[u8],
    body: &[u8],
    out: &mut Vec<u8>,
) -> io::Result<()> {
    comp.reset();
    let mut head_off = 0usize;
    while head_off < head.len() {
        if out.len() == out.capacity() {
            out.reserve(4096);
        }
        let before_in = comp.total_in();
        let status = comp
            .compress_vec(&head[head_off..], out, FlushCompress::None)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        head_off += (comp.total_in() - before_in) as usize;
        if status == Status::BufError {
            out.reserve(4096);
        }
    }
    let mut body_off = 0usize;
    loop {
        if out.len() == out.capacity() {
            out.reserve(body.len().saturating_sub(body_off).clamp(4096, 65_536));
        }
        let before_in = comp.total_in();
        let status = comp
            .compress_vec(&body[body_off..], out, FlushCompress::Finish)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        body_off += (comp.total_in() - before_in) as usize;
        match status {
            Status::StreamEnd => break,
            Status::Ok | Status::BufError => {
                if out.len() == out.capacity() {
                    out.reserve(4096);
                }
            }
        }
    }
    Ok(())
}

fn decompress_zlib_exact(
    decomp: &mut Decompress,
    input: &[u8],
    expected_len: usize,
    out: &mut Vec<u8>,
) -> Result<(), ProtoError> {
    decomp.reset(true);
    let limit = expected_len + 1;
    if out.len() < limit {
        out.resize(limit, 0);
    }
    let mut in_off = 0usize;
    let mut out_off = 0usize;
    loop {
        let before_in = decomp.total_in();
        let before_out = decomp.total_out();
        let status = decomp
            .decompress(
                &input[in_off..],
                &mut out[out_off..limit],
                FlushDecompress::None,
            )
            .map_err(|e| ProtoError::Io(io::Error::new(io::ErrorKind::InvalidData, e)))?;
        in_off += (decomp.total_in() - before_in) as usize;
        out_off += (decomp.total_out() - before_out) as usize;
        match status {
            Status::StreamEnd => break,
            Status::Ok => {
                if out_off >= limit {
                    return Err(ProtoError::InvalidPacket(format!(
                        "decompressed packet size mismatch: expected {expected_len}, got >= {out_off}"
                    )));
                }
                if in_off >= input.len()
                    && decomp.total_in() == before_in
                    && decomp.total_out() == before_out
                {
                    return Err(ProtoError::Io(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "truncated zlib stream",
                    )));
                }
            }
            Status::BufError => {
                if out_off >= limit {
                    return Err(ProtoError::InvalidPacket(format!(
                        "decompressed packet size mismatch: expected {expected_len}, got >= {out_off}"
                    )));
                }
                return Err(ProtoError::Io(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "incomplete zlib stream",
                )));
            }
        }
    }
    if out_off != expected_len {
        return Err(ProtoError::InvalidPacket(format!(
            "decompressed packet size mismatch: expected {expected_len}, got {out_off}"
        )));
    }
    Ok(())
}

/// Write a framed 1.8.9 packet with optional zlib compression.
///
/// When `compression_threshold` is `Some(t)` with `t >= 0`:
/// - If `uncompressed.len() >= t`: writes `VarInt(frame_len) | VarInt(uncompressed.len()) | zlib(uncompressed)`
///   (rejecting `uncompressed.len() > MAX_UNCOMPRESSED_PACKET_LEN`)
/// - Else: writes `VarInt(frame_len) | VarInt(0) | uncompressed`
///
/// Otherwise writes the standard uncompressed frame `VarInt(uncompressed.len()) | uncompressed`.
///
/// Matches vanilla 1.8.9 `MessageSerializer2.java:11-13` by rejecting any frame whose outer
/// byte length cannot fit in a 3-byte (21-bit) VarInt (`> MAX_PACKET_LEN = 2_097_151`).
pub fn write_packet_compressed<W: Write>(
    w: &mut W,
    packet_id: i32,
    payload: &[u8],
    compression_threshold: Option<i32>,
) -> io::Result<()> {
    if payload.len() >= MAX_UNCOMPRESSED_PACKET_LEN as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "packet payload size {} exceeds protocol maximum of {}",
                payload.len(),
                MAX_UNCOMPRESSED_PACKET_LEN
            ),
        ));
    }
    let (id_buf, id_len) = encode_varint_stack(packet_id);
    let uncompressed_len = id_len + payload.len();

    match compression_threshold {
        Some(threshold) if threshold >= 0 => {
            if uncompressed_len >= threshold as usize {
                if uncompressed_len > MAX_UNCOMPRESSED_PACKET_LEN as usize {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "uncompressed packet size {} exceeds protocol maximum of {}",
                            uncompressed_len,
                            MAX_UNCOMPRESSED_PACKET_LEN
                        ),
                    ));
                }
                PACKET_CODEC_SCRATCH.with(|cell| {
                    let mut scratch = cell.borrow_mut();
                    let PacketCodecScratch {
                        tx_frame,
                        compressor,
                        ..
                    } = &mut *scratch;
                    tx_frame.clear();
                    let (ulen_buf, ulen_n) = encode_varint_stack(uncompressed_len as i32);
                    tx_frame.extend_from_slice(&ulen_buf[..ulen_n]);
                    compress_zlib_two_slices(compressor, &id_buf[..id_len], payload, tx_frame)?;
                    if tx_frame.len() > MAX_PACKET_LEN as usize {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!(
                                "unable to fit {} into 3-byte varint frame length (max {})",
                                tx_frame.len(),
                                MAX_PACKET_LEN
                            ),
                        ));
                    }
                    let (flen_buf, flen_n) = encode_varint_stack(tx_frame.len() as i32);
                    w.write_all(&flen_buf[..flen_n])?;
                    w.write_all(tx_frame)
                })
            } else {
                let frame_len = 1 + uncompressed_len;
                if frame_len > MAX_PACKET_LEN as usize {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "unable to fit {} into 3-byte varint frame length (max {})",
                            frame_len,
                            MAX_PACKET_LEN
                        ),
                    ));
                }
                let (flen_buf, flen_n) = encode_varint_stack(frame_len as i32);
                if payload.len() <= 256 {
                    let mut small = [0u8; 267];
                    small[..flen_n].copy_from_slice(&flen_buf[..flen_n]);
                    small[flen_n] = 0;
                    small[flen_n + 1..flen_n + 1 + id_len].copy_from_slice(&id_buf[..id_len]);
                    let hdr = flen_n + 1 + id_len;
                    small[hdr..hdr + payload.len()].copy_from_slice(payload);
                    w.write_all(&small[..hdr + payload.len()])
                } else {
                    let mut hdr = [0u8; 11];
                    hdr[..flen_n].copy_from_slice(&flen_buf[..flen_n]);
                    hdr[flen_n] = 0;
                    hdr[flen_n + 1..flen_n + 1 + id_len].copy_from_slice(&id_buf[..id_len]);
                    w.write_all(&hdr[..flen_n + 1 + id_len])?;
                    w.write_all(payload)
                }
            }
        }
        _ => {
            if uncompressed_len > MAX_PACKET_LEN as usize {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "unable to fit {} into 3-byte varint frame length (max {})",
                        uncompressed_len,
                        MAX_PACKET_LEN
                    ),
                ));
            }
            let (flen_buf, flen_n) = encode_varint_stack(uncompressed_len as i32);
            if payload.len() <= 256 {
                let mut small = [0u8; 266];
                small[..flen_n].copy_from_slice(&flen_buf[..flen_n]);
                small[flen_n..flen_n + id_len].copy_from_slice(&id_buf[..id_len]);
                let hdr = flen_n + id_len;
                small[hdr..hdr + payload.len()].copy_from_slice(payload);
                w.write_all(&small[..hdr + payload.len()])
            } else {
                let mut hdr = [0u8; 10];
                hdr[..flen_n].copy_from_slice(&flen_buf[..flen_n]);
                hdr[flen_n..flen_n + id_len].copy_from_slice(&id_buf[..id_len]);
                w.write_all(&hdr[..flen_n + id_len])?;
                w.write_all(payload)
            }
        }
    }
}

/// Read a framed 1.8.9 packet (handles optional zlib compression when `compression_threshold` is `Some(t)` with `t >= 0`).
///
/// Enforces exact vanilla 1.8.9 limits:
/// - `MessageDeserializer2.java:14-42`: outer frame length must fit in a 3-byte (21-bit) VarInt
///   (`1..=MAX_PACKET_LEN`, max `2_097_151`).
/// - `NettyCompressionDecoder.java:27-33`: when compressed (`data_len != 0`), rejects
///   `data_len < compression_threshold` and `data_len > MAX_UNCOMPRESSED_PACKET_LEN` (`2_097_152`).
pub fn read_packet<R: Read>(
    r: &mut R,
    compression_threshold: Option<i32>,
) -> Result<(i32, Vec<u8>), ProtoError> {
    let packet_len = read_frame_length(r)?;
    if !(1..=MAX_PACKET_LEN).contains(&packet_len) {
        return Err(ProtoError::InvalidLength(packet_len));
    }
    let packet_len = packet_len as usize;

    PACKET_CODEC_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let PacketCodecScratch {
            rx_raw,
            rx_decomp,
            decompressor,
            ..
        } = &mut *scratch;
        if rx_raw.len() < packet_len {
            rx_raw.resize(packet_len, 0);
        }
        r.read_exact(&mut rx_raw[..packet_len])?;

        let raw = &rx_raw[..packet_len];
        if let Some(threshold) = compression_threshold.filter(|&t| t >= 0) {
            let (data_len, pos) = read_varint_slice(raw)?;
            if data_len == 0 {
                let body = &raw[pos..];
                let (packet_id, id_len) = read_varint_slice(body)?;
                Ok((packet_id, body[id_len..].to_vec()))
            } else {
                if data_len < threshold {
                    return Err(ProtoError::InvalidPacket(format!(
                        "Badly compressed packet - size of {data_len} is below server threshold of {threshold}"
                    )));
                }
                if data_len > MAX_UNCOMPRESSED_PACKET_LEN {
                    return Err(ProtoError::InvalidPacket(format!(
                        "Badly compressed packet - size of {data_len} is larger than protocol maximum of {MAX_UNCOMPRESSED_PACKET_LEN}"
                    )));
                }
                let expected = data_len as usize;
                decompress_zlib_exact(decompressor, &raw[pos..], expected, rx_decomp)?;
                let body = &rx_decomp[..expected];
                let (packet_id, id_len) = read_varint_slice(body)?;
                Ok((packet_id, body[id_len..].to_vec()))
            }
        } else {
            let (packet_id, id_len) = read_varint_slice(raw)?;
            Ok((packet_id, raw[id_len..].to_vec()))
        }
    })
}

/// Server List Ping result from a Minecraft 1.8.9 server (Protocol 47).
#[derive(Debug, Clone)]
pub struct StatusPing {
    pub json: String,
    pub latency_ms: u128,
}

/// Perform a real Protocol 47 Server List Ping (`Handshake -> Status Request -> Ping`).
pub fn ping_server(host: &str, port: u16, timeout: Duration) -> Result<StatusPing, ProtoError> {
    let addr = format!("{host}:{port}");
    let mut stream = TcpStream::connect(&addr)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    // 1. Handshake (packet 0x00, next_state = 1 for Status)
    let mut hs = Vec::new();
    write_varint(&mut hs, PROTOCOL_VERSION_189)?;
    write_string(&mut hs, host)?;
    hs.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut hs, 1)?;
    write_packet(&mut stream, 0x00, &hs)?;

    // 2. Status Request (packet 0x00, empty)
    write_packet(&mut stream, 0x00, &[])?;
    stream.flush()?;

    // 3. Status Response (packet 0x00)
    let (id, payload) = read_packet(&mut stream, None)?;
    if id != 0x00 {
        return Err(ProtoError::UnexpectedPacket(id));
    }
    let mut cur = io::Cursor::new(payload);
    let json = read_string(&mut cur)?;

    // 4. Ping / Pong latency check (packet 0x01)
    let t0 = Instant::now();
    let token: i64 = 0x48_49_4C_41_52_49_4F_55;
    write_packet(&mut stream, 0x01, &token.to_be_bytes())?;
    stream.flush()?;
    let (_pong_id, _pong_payload) = read_packet(&mut stream, None)?;
    let latency_ms = t0.elapsed().as_millis();

    Ok(StatusPing { json, latency_ms })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_roundtrip() {
        for &n in &[0, 1, 47, 127, 128, 25565, 2_097_151, -1, i32::MIN, i32::MAX] {
            let mut buf = Vec::new();
            write_varint(&mut buf, n).unwrap();
            let mut cur = io::Cursor::new(buf);
            assert_eq!(read_varint(&mut cur).unwrap(), n);
        }
    }

    #[test]
    fn varint_too_long_does_not_panic() {
        let bad = [0x80u8, 0x80, 0x80, 0x80, 0x80, 0x01];
        let mut cur = io::Cursor::new(&bad);
        assert!(matches!(read_varint(&mut cur), Err(ProtoError::VarIntTooLong)));
    }

    #[test]
    fn packet_framing_uncompressed_and_compressed() {
        let small_payload = b"hello world";
        let big_payload = vec![0x42u8; 512];

        // 1. Uncompressed (None)
        let mut wire = Vec::new();
        write_packet_compressed(&mut wire, 0x02, small_payload, None).unwrap();
        let mut cur = io::Cursor::new(&wire);
        assert_eq!(read_packet(&mut cur, None).unwrap(), (0x02, small_payload.to_vec()));

        // 2. Disabled compression (Some(-1))
        wire.clear();
        write_packet_compressed(&mut wire, 0x02, &big_payload, Some(-1)).unwrap();
        let mut cur = io::Cursor::new(&wire);
        assert_eq!(read_packet(&mut cur, Some(-1)).unwrap(), (0x02, big_payload.clone()));

        // 3. Enabled compression, below threshold -> data_len = 0
        wire.clear();
        write_packet_compressed(&mut wire, 0x02, small_payload, Some(256)).unwrap();
        {
            let mut check = io::Cursor::new(&wire);
            let frame_len = read_varint(&mut check).unwrap();
            let data_len = read_varint(&mut check).unwrap();
            assert_eq!(data_len, 0);
            assert_eq!(frame_len as usize, 1 + 1 + small_payload.len());
        }
        let mut cur = io::Cursor::new(&wire);
        assert_eq!(read_packet(&mut cur, Some(256)).unwrap(), (0x02, small_payload.to_vec()));

        // 4. Enabled compression, above threshold -> zlib compressed
        wire.clear();
        write_packet_compressed(&mut wire, 0x21, &big_payload, Some(256)).unwrap();
        {
            let mut check = io::Cursor::new(&wire);
            let frame_len = read_varint(&mut check).unwrap();
            let data_len = read_varint(&mut check).unwrap();
            assert_eq!(data_len as usize, 1 + big_payload.len());
            assert!((frame_len as usize) < big_payload.len());
        }
        let mut cur = io::Cursor::new(&wire);
        assert_eq!(read_packet(&mut cur, Some(256)).unwrap(), (0x21, big_payload));
    }

    #[test]
    fn varlong_roundtrip_and_overflow_guard() {
        for &n in &[
            0i64,
            1,
            127,
            128,
            60_000,
            2_147_483_647,
            i64::MAX,
            -1,
            i64::MIN,
        ] {
            let mut buf = Vec::new();
            write_varlong(&mut buf, n).unwrap();
            let mut cur = io::Cursor::new(buf);
            assert_eq!(read_varlong(&mut cur).unwrap(), n);
        }

        let bad = [0x80u8; 11];
        let mut cur = io::Cursor::new(&bad);
        assert!(matches!(
            read_varlong(&mut cur),
            Err(ProtoError::InvalidPacket(_))
        ));
    }

    #[test]
    fn read_string_replaces_invalid_utf8_lossily() {
        let raw = [b'h', b'i', 0xFF, 0xFE, b'!'];
        let mut wire = Vec::new();
        write_varint(&mut wire, raw.len() as i32).unwrap();
        wire.extend_from_slice(&raw);

        let mut cur = io::Cursor::new(&wire);
        let decoded = read_string(&mut cur).unwrap();
        assert_eq!(decoded, "hi\u{FFFD}\u{FFFD}!");
        assert_eq!(cur.position() as usize, wire.len());
    }

    #[test]
    fn frame_length_enforces_vanilla_21bit_3byte_varint_limit() {
        assert_eq!(MAX_PACKET_LEN, 2_097_151);
        assert_eq!(MAX_UNCOMPRESSED_PACKET_LEN, 2_097_152);

        // 1. Exact 3-byte (21-bit) max frame length: packet_id (1 byte) + payload (2_097_150 bytes) = 2_097_151.
        let max_payload = vec![0xABu8; (MAX_PACKET_LEN as usize) - 1];
        let mut wire = Vec::with_capacity((MAX_PACKET_LEN as usize) + 3);
        write_packet(&mut wire, 0x21, &max_payload).unwrap();
        assert_eq!(&wire[..3], &[0xFF, 0xFF, 0x7F]);
        let mut cur = io::Cursor::new(&wire);
        let (id, decoded) = read_packet(&mut cur, None).unwrap();
        assert_eq!(id, 0x21);
        assert_eq!(decoded.len(), max_payload.len());

        // 2. Frame length 2_097_152 (MAX_PACKET_LEN + 1) requires 4-byte VarInt -> rejected by writer.
        let over_max_payload = vec![0xCDu8; MAX_PACKET_LEN as usize];
        let mut out = Vec::new();
        let write_err = write_packet(&mut out, 0x21, &over_max_payload).unwrap_err();
        assert_eq!(write_err.kind(), io::ErrorKind::InvalidInput);
        assert!(out.is_empty());

        // 3. Reader rejects 4-byte VarInt header representing 2_097_152 (MessageDeserializer2.java:42).
        let mut four_byte_header = Vec::new();
        write_varint(&mut four_byte_header, MAX_PACKET_LEN + 1).unwrap();
        assert_eq!(four_byte_header.len(), 4);
        let mut cur = io::Cursor::new(&four_byte_header);
        match read_packet(&mut cur, None) {
            Err(ProtoError::InvalidPacket(msg)) => {
                assert!(msg.contains("21-bit"), "unexpected error: {msg}");
            }
            other => panic!("expected InvalidPacket(21-bit), got {other:?}"),
        }

        // 4. Reader rejects non-canonical 4-byte VarInt encoding of value 1 (`[0x81, 0x80, 0x80, 0x00]`).
        let non_canonical_4byte = [0x81u8, 0x80, 0x80, 0x00, 0x00];
        let mut cur = io::Cursor::new(&non_canonical_4byte);
        match read_packet(&mut cur, None) {
            Err(ProtoError::InvalidPacket(msg)) => {
                assert!(msg.contains("21-bit"), "unexpected error: {msg}");
            }
            other => panic!("expected InvalidPacket(21-bit) on 4-byte header, got {other:?}"),
        }

        // 5. Reader rejects 0-length frame.
        let mut cur = io::Cursor::new(&[0x00u8][..]);
        assert!(matches!(
            read_packet(&mut cur, None),
            Err(ProtoError::InvalidLength(0))
        ));
    }

    #[test]
    fn compressed_packet_enforces_vanilla_threshold_and_2mib_bounds() {
        let threshold = 256;

        // Helper to craft a raw compressed wire frame with an arbitrary declared `data_len`.
        let build_compressed_frame = |declared_data_len: i32, raw_body: &[u8]| -> Vec<u8> {
            let mut inner = Vec::new();
            write_varint(&mut inner, declared_data_len).unwrap();
            let mut enc = flate2::write::ZlibEncoder::new(&mut inner, Compression::fast());
            enc.write_all(raw_body).unwrap();
            enc.finish().unwrap();

            let mut wire = Vec::new();
            write_varint(&mut wire, inner.len() as i32).unwrap();
            wire.extend_from_slice(&inner);
            wire
        };

        // 1. Compressed packet with `0 < data_len < threshold` must be rejected (NettyCompressionDecoder.java:27-29).
        let mut body_below = vec![0x02u8]; // packet_id 0x02
        body_below.extend_from_slice(&[0x11u8; 99]); // total uncompressed = 100 < 256
        let bad_below = build_compressed_frame(100, &body_below);
        let mut cur = io::Cursor::new(&bad_below);
        match read_packet(&mut cur, Some(threshold)) {
            Err(ProtoError::InvalidPacket(msg)) => {
                assert!(
                    msg.contains("below server threshold"),
                    "unexpected error: {msg}"
                );
            }
            other => panic!("expected InvalidPacket(below threshold), got {other:?}"),
        }

        // 2. Negative declared `data_len` must also be rejected.
        let bad_neg = build_compressed_frame(-1, &[0x02u8; 16]);
        let mut cur = io::Cursor::new(&bad_neg);
        assert!(matches!(
            read_packet(&mut cur, Some(threshold)),
            Err(ProtoError::InvalidPacket(_))
        ));

        // 3. Exact `data_len == threshold` (256) must be accepted.
        let exact_threshold_payload = vec![0x22u8; (threshold as usize) - 1]; // + 1-byte id = 256
        let mut wire = Vec::new();
        write_packet_compressed(&mut wire, 0x02, &exact_threshold_payload, Some(threshold))
            .unwrap();
        let mut cur = io::Cursor::new(&wire);
        assert_eq!(
            read_packet(&mut cur, Some(threshold)).unwrap(),
            (0x02, exact_threshold_payload)
        );

        // 4. Exact `data_len == MAX_UNCOMPRESSED_PACKET_LEN` (2_097_152 = 2 MiB) must be accepted
        //    when compressed frame fits within 3-byte outer VarInt!
        let max_uncompressed_payload = vec![0x00u8; (MAX_UNCOMPRESSED_PACKET_LEN as usize) - 1];
        let mut wire_2mib = Vec::new();
        write_packet_compressed(&mut wire_2mib, 0x26, &max_uncompressed_payload, Some(threshold))
            .unwrap();
        let mut cur = io::Cursor::new(&wire_2mib);
        let (id, decoded) = read_packet(&mut cur, Some(threshold)).unwrap();
        assert_eq!(id, 0x26);
        assert_eq!(decoded.len(), max_uncompressed_payload.len());

        // 5. `data_len == MAX_UNCOMPRESSED_PACKET_LEN + 1` (2_097_153) must be rejected by reader
        //    (NettyCompressionDecoder.java:31-33) AND by writer.
        let bad_over_2mib = build_compressed_frame(MAX_UNCOMPRESSED_PACKET_LEN + 1, &[0u8; 32]);
        let mut cur = io::Cursor::new(&bad_over_2mib);
        match read_packet(&mut cur, Some(threshold)) {
            Err(ProtoError::InvalidPacket(msg)) => {
                assert!(
                    msg.contains("larger than protocol maximum of 2097152"),
                    "unexpected error: {msg}"
                );
            }
            other => panic!("expected InvalidPacket(larger than protocol maximum), got {other:?}"),
        }

        let over_2mib_payload = vec![0x00u8; MAX_UNCOMPRESSED_PACKET_LEN as usize]; // + 1-byte id = 2_097_153
        let mut out = Vec::new();
        let write_err =
            write_packet_compressed(&mut out, 0x26, &over_2mib_payload, Some(threshold))
                .unwrap_err();
        assert_eq!(write_err.kind(), io::ErrorKind::InvalidInput);
        assert!(out.is_empty());
    }

    #[test]
    fn pass22_write_string_enforces_vanilla_32767_byte_cap() {
        let exact = "a".repeat(32_767);
        let mut ok_buf = Vec::new();
        write_string(&mut ok_buf, &exact).expect("32767 bytes must succeed");
        let mut cur = io::Cursor::new(&ok_buf);
        assert_eq!(read_string(&mut cur).unwrap(), exact);

        let too_big = "a".repeat(32_768);
        let mut err_buf = Vec::new();
        let err = write_string(&mut err_buf, &too_big).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err_buf.is_empty());
    }
}
