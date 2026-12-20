//! Pure-Rust resource pack `.zip` and directory scanner for Minecraft 1.8.9 audio overlays
//! (`assets/<domain>/sounds.json` and `assets/<domain>/sounds/**/*.ogg`).
//!
//! Supports both uncompressed (`STORED`, method 0) and `DEFLATE` (RFC 1951, method 8) `.zip`
//! resource packs without adding external crate dependencies to `valkyria-audio`.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::index::AudioError;

/// Maximum decompressed size allowed for a single resource pack entry (64 MiB safety cap).
const MAX_DECOMPRESSED_ENTRY_BYTES: usize = 64 * 1024 * 1024;

/// Backing storage for an overridden `.ogg` audio asset provided by a resource pack.
#[derive(Debug, Clone)]
pub(crate) enum PackSoundSource {
    /// On-disk file inside an unzipped directory resource pack.
    DiskPath(PathBuf),
    /// In-memory `.ogg` bytes extracted from a `.zip` / `.jar` resource pack.
    MemoryBytes(Arc<[u8]>),
}

/// Audio assets discovered inside a single resource pack (`.zip` archive or directory).
#[derive(Debug, Default)]
pub(crate) struct LoadedPackAudio {
    /// `(domain, sounds_json_text)` pairs discovered at `assets/<domain>/sounds.json`.
    pub sounds_jsons: Vec<(String, String)>,
    /// `(logical_asset_key, source)` pairs discovered at `assets/<domain>/sounds/**/*.ogg`,
    /// where `logical_asset_key` has the form `"<domain>/sounds/<rel>.ogg"`.
    pub ogg_files: Vec<(String, PackSoundSource)>,
}

/// Scans a single resource pack path (directory or `.zip`/`.jar` archive) for
/// `assets/<domain>/sounds.json` and `assets/<domain>/sounds/**/*.ogg` entries.
pub(crate) fn scan_resource_pack_audio(pack_path: &Path) -> Result<LoadedPackAudio, AudioError> {
    if pack_path.is_dir() {
        scan_directory_pack(pack_path)
    } else if pack_path.is_file() {
        let bytes = std::fs::read(pack_path)?;
        scan_zip_bytes(&bytes)
    } else {
        Err(AudioError::Io(std::io::Error::new(
            ErrorKind::NotFound,
            format!("resource pack path not found: {}", pack_path.display()),
        )))
    }
}

/// Normalizes a pack-relative entry path: converts `\` to `/`, strips leading `./` or `/`.
fn normalize_entry_path(raw: &str) -> String {
    let mut s = raw.replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_owned();
    }
    while let Some(rest) = s.strip_prefix('/') {
        s = rest.to_owned();
    }
    s
}

/// Detects an optional single wrapper directory prefix in a ZIP archive (e.g. `"PackName/assets/..."`)
/// when no root-level `"assets/"` or `"pack.mcmeta"` exists.
fn detect_zip_wrapper_prefix(names: &[String]) -> Option<String> {
    let has_root_layout = names.iter().any(|n| {
        n == "pack.mcmeta" || n.starts_with("assets/") || n.eq_ignore_ascii_case("assets/")
    });
    if has_root_layout {
        return None;
    }

    let mut candidate_prefix: Option<&str> = None;
    for name in names {
        if name.is_empty() || name.starts_with("__MACOSX/") {
            continue;
        }
        let Some((first_seg, rest)) = name.split_once('/') else {
            continue;
        };
        if rest == "pack.mcmeta" || rest.starts_with("assets/") {
            match candidate_prefix {
                None => candidate_prefix = Some(first_seg),
                Some(prev) if prev == first_seg => {}
                Some(_) => return None,
            }
        }
    }
    candidate_prefix.map(|seg| format!("{seg}/"))
}

/// Classifies a normalized pack-relative path under `assets/<domain>/...`.
enum AssetEntryKind {
    SoundsJson { domain: String },
    OggSound { asset_key: String },
}

fn classify_asset_path(rel_path: &str) -> Option<AssetEntryKind> {
    if rel_path.starts_with("__MACOSX/") || rel_path.ends_with('/') {
        return None;
    }
    let after_assets = rel_path.strip_prefix("assets/")?;
    let (domain, inner) = after_assets.split_once('/')?;
    if domain.is_empty() || domain.contains("..") {
        return None;
    }
    if inner == "sounds.json" {
        return Some(AssetEntryKind::SoundsJson {
            domain: domain.to_ascii_lowercase(),
        });
    }
    if let Some(after_sounds) = inner.strip_prefix("sounds/")
        && after_sounds.len() > 4
        && after_sounds[after_sounds.len() - 4..].eq_ignore_ascii_case(".ogg")
    {
        let stem = &after_sounds[..after_sounds.len() - 4];
        let asset_key = format!("{}/sounds/{}.ogg", domain.to_ascii_lowercase(), stem);
        return Some(AssetEntryKind::OggSound { asset_key });
    }
    None
}

// ============================================================================
// Directory Pack Scanner
// ============================================================================

fn scan_directory_pack(root: &Path) -> Result<LoadedPackAudio, AudioError> {
    let effective_root = resolve_directory_pack_root(root);
    let assets_dir = effective_root.join("assets");
    let mut loaded = LoadedPackAudio::default();
    if !assets_dir.is_dir() {
        return Ok(loaded);
    }

    let mut domains: Vec<(String, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(&assets_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir()
            && let Some(name) = entry.file_name().to_str()
        {
            domains.push((name.to_ascii_lowercase(), path));
        }
    }
    domains.sort_by(|a, b| a.0.cmp(&b.0));

    for (domain, domain_dir) in domains {
        let sounds_json_path = domain_dir.join("sounds.json");
        if sounds_json_path.is_file()
            && let Ok(bytes) = std::fs::read(&sounds_json_path)
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
            loaded.sounds_jsons.push((domain.clone(), clean.to_owned()));
        }

        let sounds_dir = domain_dir.join("sounds");
        if sounds_dir.is_dir() {
            collect_ogg_files_recursive(&domain, &sounds_dir, &sounds_dir, &mut loaded.ogg_files)?;
        }
    }

    Ok(loaded)
}

fn resolve_directory_pack_root(root: &Path) -> PathBuf {
    if root.join("assets").is_dir() || root.join("pack.mcmeta").is_file() {
        return root.to_path_buf();
    }
    // Support unzipped packs wrapped in a single subdirectory (e.g. `Bombies 180k/Bombies 180k/assets`).
    if let Ok(read_dir) = std::fs::read_dir(root) {
        let subdirs: Vec<PathBuf> = read_dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n != "__MACOSX")
            })
            .collect();
        if subdirs.len() == 1
            && (subdirs[0].join("assets").is_dir() || subdirs[0].join("pack.mcmeta").is_file())
        {
            return subdirs[0].clone();
        }
    }
    root.to_path_buf()
}

fn collect_ogg_files_recursive(
    domain: &str,
    sounds_root: &Path,
    cur_dir: &Path,
    out: &mut Vec<(String, PackSoundSource)>,
) -> Result<(), AudioError> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(cur_dir)?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            collect_ogg_files_recursive(domain, sounds_root, &path, out)?;
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(sounds_root)
        {
            let rel_str = normalize_entry_path(&rel.to_string_lossy());
            if rel_str.len() > 4 && rel_str[rel_str.len() - 4..].eq_ignore_ascii_case(".ogg") {
                let stem = &rel_str[..rel_str.len() - 4];
                let asset_key = format!("{domain}/sounds/{stem}.ogg");
                out.push((asset_key, PackSoundSource::DiskPath(path)));
            }
        }
    }
    Ok(())
}

// ============================================================================
// Pure-Rust ZIP Archive Reader (STORED + RFC 1951 DEFLATE)
// ============================================================================

const EOCD_SIG: u32 = 0x0605_4b50;
const CD_HEADER_SIG: u32 = 0x0201_4b50;
const LOCAL_HEADER_SIG: u32 = 0x0403_4b50;

#[derive(Debug)]
struct ZipCentralEntry {
    name: String,
    method: u16,
    compressed_size: usize,
    uncompressed_size: usize,
    local_header_offset: usize,
}

#[inline]
fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    let slice = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let min_off = data.len().saturating_sub(22 + 65_535);
    let mut off = data.len() - 22;
    loop {
        if read_u32_le(data, off) == Some(EOCD_SIG) {
            let comment_len = read_u16_le(data, off + 20)? as usize;
            if off + 22 + comment_len == data.len() {
                return Some(off);
            }
        }
        if off == min_off {
            return None;
        }
        off -= 1;
    }
}

fn parse_central_directory(data: &[u8]) -> Result<Vec<ZipCentralEntry>, AudioError> {
    let eocd_off = find_eocd(data).ok_or_else(|| {
        AudioError::Io(std::io::Error::new(
            ErrorKind::InvalidData,
            "ZIP end-of-central-directory record not found",
        ))
    })?;

    let entry_count = read_u16_le(data, eocd_off + 10).unwrap_or(0) as usize;
    let cd_size = read_u32_le(data, eocd_off + 12).unwrap_or(0) as usize;
    let cd_offset = read_u32_le(data, eocd_off + 16).unwrap_or(0) as usize;
    let cd_end = cd_offset.saturating_add(cd_size).min(data.len());

    let mut entries = Vec::with_capacity(entry_count.min(4096));
    let mut pos = cd_offset;

    for _ in 0..entry_count {
        if pos + 46 > cd_end || read_u32_le(data, pos) != Some(CD_HEADER_SIG) {
            break;
        }
        let method = read_u16_le(data, pos + 10).unwrap_or(u16::MAX);
        let compressed_size = read_u32_le(data, pos + 20).unwrap_or(0) as usize;
        let uncompressed_size = read_u32_le(data, pos + 24).unwrap_or(0) as usize;
        let name_len = read_u16_le(data, pos + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(data, pos + 30).unwrap_or(0) as usize;
        let comment_len = read_u16_le(data, pos + 32).unwrap_or(0) as usize;
        let local_header_offset = read_u32_le(data, pos + 42).unwrap_or(0) as usize;

        let name_start = pos + 46;
        let name_end = name_start.saturating_add(name_len);
        if name_end > cd_end {
            break;
        }
        let name = String::from_utf8_lossy(&data[name_start..name_end]).into_owned();
        entries.push(ZipCentralEntry {
            name: normalize_entry_path(&name),
            method,
            compressed_size,
            uncompressed_size,
            local_header_offset,
        });

        pos = name_end
            .saturating_add(extra_len)
            .saturating_add(comment_len);
    }

    Ok(entries)
}

fn extract_zip_entry(data: &[u8], entry: &ZipCentralEntry) -> Result<Vec<u8>, AudioError> {
    let lh = entry.local_header_offset;
    if lh + 30 > data.len() || read_u32_le(data, lh) != Some(LOCAL_HEADER_SIG) {
        return Err(AudioError::Io(std::io::Error::new(
            ErrorKind::InvalidData,
            format!("invalid ZIP local file header for '{}'", entry.name),
        )));
    }
    let local_name_len = read_u16_le(data, lh + 26).unwrap_or(0) as usize;
    let local_extra_len = read_u16_le(data, lh + 28).unwrap_or(0) as usize;
    let payload_start = lh
        .saturating_add(30)
        .saturating_add(local_name_len)
        .saturating_add(local_extra_len);
    let payload_end = payload_start.saturating_add(entry.compressed_size);
    let payload = data.get(payload_start..payload_end).ok_or_else(|| {
        AudioError::Io(std::io::Error::new(
            ErrorKind::UnexpectedEof,
            format!("truncated ZIP entry '{}'", entry.name),
        ))
    })?;

    if entry.uncompressed_size > MAX_DECOMPRESSED_ENTRY_BYTES {
        return Err(AudioError::Io(std::io::Error::new(
            ErrorKind::InvalidData,
            format!("ZIP entry '{}' exceeds maximum allowed size", entry.name),
        )));
    }

    match entry.method {
        0 => Ok(payload.to_vec()),
        8 => inflate_raw(payload, entry.uncompressed_size),
        other => Err(AudioError::Io(std::io::Error::new(
            ErrorKind::Unsupported,
            format!("unsupported ZIP compression method {other} for '{}'", entry.name),
        ))),
    }
}

pub(crate) fn scan_zip_bytes(data: &[u8]) -> Result<LoadedPackAudio, AudioError> {
    let entries = parse_central_directory(data)?;
    let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    let wrapper_prefix = detect_zip_wrapper_prefix(&names);

    let mut loaded = LoadedPackAudio::default();
    for entry in &entries {
        let rel = match wrapper_prefix.as_deref() {
            Some(prefix) => match entry.name.strip_prefix(prefix) {
                Some(stripped) => stripped,
                None => continue,
            },
            None => entry.name.as_str(),
        };

        let Some(kind) = classify_asset_path(rel) else {
            continue;
        };

        let bytes = match extract_zip_entry(data, entry) {
            Ok(b) => b,
            Err(_) => continue,
        };

        match kind {
            AssetEntryKind::SoundsJson { domain } => {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
                    loaded.sounds_jsons.push((domain, clean.to_owned()));
                }
            }
            AssetEntryKind::OggSound { asset_key } => {
                loaded
                    .ogg_files
                    .push((asset_key, PackSoundSource::MemoryBytes(Arc::from(bytes))));
            }
        }
    }

    Ok(loaded)
}

// ============================================================================
// Pure-Rust RFC 1951 Raw DEFLATE Inflater
// ============================================================================

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    #[inline]
    fn ensure_bits(&mut self, n: u32) -> bool {
        while self.bit_count < n && self.byte_pos < self.data.len() {
            self.bit_buf |= u64::from(self.data[self.byte_pos]) << self.bit_count;
            self.byte_pos += 1;
            self.bit_count += 8;
        }
        self.bit_count >= n
    }

    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, AudioError> {
        if n == 0 {
            return Ok(0);
        }
        if !self.ensure_bits(n) {
            return Err(deflate_err("unexpected end of DEFLATE stream"));
        }
        let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bit_count -= n;
        Ok(val)
    }

    #[inline]
    fn align_to_byte(&mut self) {
        let discard = self.bit_count & 7;
        self.bit_buf >>= discard;
        self.bit_count -= discard;
    }

    fn read_aligned_u16(&mut self) -> Result<u16, AudioError> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }

    fn read_aligned_bytes(&mut self, len: usize, out: &mut Vec<u8>) -> Result<(), AudioError> {
        // Drain any buffered whole bytes first.
        let mut remaining = len;
        while remaining > 0 && self.bit_count >= 8 {
            out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf >>= 8;
            self.bit_count -= 8;
            remaining -= 1;
        }
        let end = self.byte_pos.saturating_add(remaining);
        let slice = self
            .data
            .get(self.byte_pos..end)
            .ok_or_else(|| deflate_err("truncated stored DEFLATE block"))?;
        out.extend_from_slice(slice);
        self.byte_pos = end;
        Ok(())
    }
}

const MAX_HUFF_BITS: usize = 15;

struct HuffmanTable {
    counts: [u16; MAX_HUFF_BITS + 1],
    symbols: Vec<u16>,
}

impl HuffmanTable {
    fn from_code_lengths(lengths: &[u8]) -> Result<Self, AudioError> {
        let mut counts = [0u16; MAX_HUFF_BITS + 1];
        for &len in lengths {
            if usize::from(len) > MAX_HUFF_BITS {
                return Err(deflate_err("Huffman code length exceeds 15 bits"));
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
            }
        }

        let mut offsets = [0usize; MAX_HUFF_BITS + 1];
        let mut total = 0usize;
        for bits in 1..=MAX_HUFF_BITS {
            offsets[bits] = total;
            total += usize::from(counts[bits]);
        }

        let mut symbols = vec![0u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let b = usize::from(len);
                symbols[offsets[b]] = sym as u16;
                offsets[b] += 1;
            }
        }

        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, AudioError> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;

        for bits in 1..=MAX_HUFF_BITS {
            code |= reader.read_bits(1)? as i32;
            let count = i32::from(self.counts[bits]);
            if code - count < first {
                let sym_idx = index + (code - first) as usize;
                return self
                    .symbols
                    .get(sym_idx)
                    .copied()
                    .ok_or_else(|| deflate_err("invalid Huffman symbol index"));
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(deflate_err("invalid Huffman code in DEFLATE stream"))
    }
}

fn fixed_litlen_table() -> HuffmanTable {
    let mut lengths = [0u8; 288];
    for l in &mut lengths[0..=143] {
        *l = 8;
    }
    for l in &mut lengths[144..=255] {
        *l = 9;
    }
    for l in &mut lengths[256..=279] {
        *l = 7;
    }
    for l in &mut lengths[280..=287] {
        *l = 8;
    }
    HuffmanTable::from_code_lengths(&lengths).expect("valid fixed litlen table")
}

fn fixed_dist_table() -> HuffmanTable {
    let lengths = [5u8; 32];
    HuffmanTable::from_code_lengths(&lengths).expect("valid fixed dist table")
}

const CODE_LEN_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn read_dynamic_tables(reader: &mut BitReader<'_>) -> Result<(HuffmanTable, HuffmanTable), AudioError> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;

    if hlit > 286 || hdist > 30 {
        return Err(deflate_err("invalid dynamic Huffman table header"));
    }

    let mut code_len_lengths = [0u8; 19];
    for &idx in &CODE_LEN_ORDER[..hclen] {
        code_len_lengths[idx] = reader.read_bits(3)? as u8;
    }
    let code_len_table = HuffmanTable::from_code_lengths(&code_len_lengths)?;

    let total_codes = hlit + hdist;
    let mut lengths = Vec::with_capacity(total_codes);
    while lengths.len() < total_codes {
        let sym = code_len_table.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths
                    .last()
                    .ok_or_else(|| deflate_err("repeat code 16 with no previous length"))?;
                let repeat = reader.read_bits(2)? as usize + 3;
                if lengths.len() + repeat > total_codes {
                    return Err(deflate_err("dynamic Huffman code lengths overflow"));
                }
                lengths.resize(lengths.len() + repeat, prev);
            }
            17 => {
                let repeat = reader.read_bits(3)? as usize + 3;
                if lengths.len() + repeat > total_codes {
                    return Err(deflate_err("dynamic Huffman code lengths overflow"));
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            18 => {
                let repeat = reader.read_bits(7)? as usize + 11;
                if lengths.len() + repeat > total_codes {
                    return Err(deflate_err("dynamic Huffman code lengths overflow"));
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            _ => return Err(deflate_err("invalid code-length symbol")),
        }
    }

    let litlen = HuffmanTable::from_code_lengths(&lengths[..hlit])?;
    let dist = HuffmanTable::from_code_lengths(&lengths[hlit..])?;
    Ok((litlen, dist))
}

fn inflate_huffman_block(
    reader: &mut BitReader<'_>,
    litlen: &HuffmanTable,
    dist: &HuffmanTable,
    out: &mut Vec<u8>,
) -> Result<(), AudioError> {
    loop {
        let sym = litlen.decode(reader)?;
        if sym < 256 {
            if out.len() >= MAX_DECOMPRESSED_ENTRY_BYTES {
                return Err(deflate_err("decompressed DEFLATE output exceeds size limit"));
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let len_idx = usize::from(sym - 257);
            if len_idx >= LEN_BASE.len() {
                return Err(deflate_err("invalid DEFLATE length symbol"));
            }
            let length =
                usize::from(LEN_BASE[len_idx]) + reader.read_bits(u32::from(LEN_EXTRA[len_idx]))? as usize;

            let dist_sym = dist.decode(reader)? as usize;
            if dist_sym >= DIST_BASE.len() {
                return Err(deflate_err("invalid DEFLATE distance symbol"));
            }
            let distance = usize::from(DIST_BASE[dist_sym])
                + reader.read_bits(u32::from(DIST_EXTRA[dist_sym]))? as usize;

            if distance == 0 || distance > out.len() {
                return Err(deflate_err("DEFLATE back-reference before start of output"));
            }
            if out.len().saturating_add(length) > MAX_DECOMPRESSED_ENTRY_BYTES {
                return Err(deflate_err("decompressed DEFLATE output exceeds size limit"));
            }

            for _ in 0..length {
                let b = out[out.len() - distance];
                out.push(b);
            }
        }
    }
}

pub(crate) fn inflate_raw(compressed: &[u8], expected_size: usize) -> Result<Vec<u8>, AudioError> {
    let mut reader = BitReader::new(compressed);
    let mut out = Vec::with_capacity(expected_size.min(1024 * 1024));

    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_to_byte();
                let len = reader.read_aligned_u16()?;
                let nlen = reader.read_aligned_u16()?;
                if len != !nlen {
                    return Err(deflate_err("stored DEFLATE block LEN/NLEN mismatch"));
                }
                if out.len().saturating_add(usize::from(len)) > MAX_DECOMPRESSED_ENTRY_BYTES {
                    return Err(deflate_err("stored DEFLATE block exceeds size limit"));
                }
                reader.read_aligned_bytes(usize::from(len), &mut out)?;
            }
            1 => {
                let litlen = fixed_litlen_table();
                let dist = fixed_dist_table();
                inflate_huffman_block(&mut reader, &litlen, &dist, &mut out)?;
            }
            2 => {
                let (litlen, dist) = read_dynamic_tables(&mut reader)?;
                inflate_huffman_block(&mut reader, &litlen, &dist, &mut out)?;
            }
            _ => return Err(deflate_err("reserved DEFLATE block type 3")),
        }

        if bfinal != 0 {
            break;
        }
    }

    Ok(out)
}

#[inline]
fn deflate_err(msg: &'static str) -> AudioError {
    AudioError::Io(std::io::Error::new(ErrorKind::InvalidData, msg))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Helper to construct a valid ZIP archive in memory with explicit `(name, method, payload, uncompressed_size)`.
    pub(crate) fn build_test_zip(entries: &[(&str, u16, &[u8], usize)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();

        for &(name, method, payload, uncomp_len) in entries {
            let local_off = out.len() as u32;
            let name_bytes = name.as_bytes();
            let comp_len = payload.len() as u32;
            let uncomp = uncomp_len as u32;

            // Local file header
            out.extend_from_slice(&LOCAL_HEADER_SIG.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (not checked)
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&uncomp.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(payload);

            // Central directory header
            central.extend_from_slice(&CD_HEADER_SIG.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes()); // version made by
            central.extend_from_slice(&20u16.to_le_bytes()); // version needed
            central.extend_from_slice(&0u16.to_le_bytes()); // flags
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
            central.extend_from_slice(&0u32.to_le_bytes()); // crc32
            central.extend_from_slice(&comp_len.to_le_bytes());
            central.extend_from_slice(&uncomp.to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // extra
            central.extend_from_slice(&0u16.to_le_bytes()); // comment
            central.extend_from_slice(&0u16.to_le_bytes()); // disk
            central.extend_from_slice(&0u16.to_le_bytes()); // internal attr
            central.extend_from_slice(&0u32.to_le_bytes()); // external attr
            central.extend_from_slice(&local_off.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        out.extend_from_slice(&central);

        // End of central directory
        out.extend_from_slice(&EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // disk
        out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len
        out
    }

    #[test]
    fn inflates_stored_fixed_huffman_and_rle_deflate_streams() {
        // 1. Raw DEFLATE stored block for "Hello!"
        let stored_block = [0x01u8, 0x06, 0x00, 0xF9, 0xFF, b'H', b'e', b'l', b'l', b'o', b'!'];
        assert_eq!(inflate_raw(&stored_block, 6).unwrap(), b"Hello!");

        // 2. Fixed Huffman DEFLATE stream for "Hello, Hello, Hello!" (with LZ77 back-reference)
        // Standard RFC 1951 fixed-Huffman compressed bytes for "Hello, Hello, Hello!":
        // Verified via Python zlib.compressobj(wbits=-15).compress(b"Hello, Hello, Hello!")
        // Let's test fixed Huffman for "AAAA" (BFINAL=1, BTYPE=01, 'A' = 0x41 -> 0x41+0x30=0x71 reversed 8b, len=3 dist=1, EOB=256):
        // Better: encode a fixed-Huffman stream explicitly in test helper and verify round-trip!
        let mut bits: Vec<u8> = Vec::new();
        let mut push_bits = |val: u32, count: u32| {
            for i in 0..count {
                bits.push(((val >> i) & 1) as u8);
            }
        };
        let push_huff = |bits: &mut Vec<u8>, code: u32, count: u32| {
            // Huffman codes are packed MSB-first in RFC 1951
            for i in (0..count).rev() {
                bits.push(((code >> i) & 1) as u8);
            }
        };
        // BFINAL = 1, BTYPE = 01 (fixed)
        push_bits(1, 1);
        push_bits(1, 2);
        // Literal 'A' (65): fixed code = 0b00110000 + 65 = 113 (8 bits)
        push_huff(&mut bits, 0x30 + u32::from(b'A'), 8);
        // Length 5 => symbol 259 => fixed code = 259 - 256 = 3 (7 bits), 0 extra bits
        push_huff(&mut bits, 3, 7);
        // Distance 1 => symbol 0 => fixed 5-bit code 0
        push_huff(&mut bits, 0, 5);
        // End of block (256) => 7-bit code 0
        push_huff(&mut bits, 0, 7);

        let mut bytes = vec![0u8; bits.len().div_ceil(8)];
        for (i, &b) in bits.iter().enumerate() {
            bytes[i / 8] |= b << (i % 8);
        }
        let decoded = inflate_raw(&bytes, 6).expect("fixed Huffman inflate");
        assert_eq!(decoded, b"AAAAAA");
    }

    #[test]
    fn scans_zip_pack_including_wrapped_root_and_real_compressed_archive() {
        let json = br#"{"dig.stone":{"category":"block","replace":true,"sounds":["dig/custom"]}}"#;
        let fake_ogg = b"OggS_custom_payload";

        let zip_bytes = build_test_zip(&[
            ("Bombies180k/pack.mcmeta", 0, b"{}", 2),
            ("Bombies180k/assets/minecraft/sounds.json", 0, json, json.len()),
            (
                "Bombies180k/assets/minecraft/sounds/dig/custom.ogg",
                0,
                fake_ogg,
                fake_ogg.len(),
            ),
            ("__MACOSX/Bombies180k/assets/minecraft/sounds/dig/custom.ogg", 0, b"junk", 4),
        ]);

        let loaded = scan_zip_bytes(&zip_bytes).expect("scan wrapped zip");
        assert_eq!(loaded.sounds_jsons.len(), 1);
        assert_eq!(loaded.sounds_jsons[0].0, "minecraft");
        assert!(loaded.sounds_jsons[0].1.contains("dig/custom"));
        assert_eq!(loaded.ogg_files.len(), 1);
        assert_eq!(loaded.ogg_files[0].0, "minecraft/sounds/dig/custom.ogg");
        match &loaded.ogg_files[0].1 {
            PackSoundSource::MemoryBytes(b) => assert_eq!(b.as_ref(), fake_ogg),
            PackSoundSource::DiskPath(_) => panic!("expected MemoryBytes from zip"),
        }

        // If a real DEFLATE-compressed zip exists in `.local/tools/mcp-1.8.9-srg.zip`,
        // verify our dynamic-Huffman RFC 1951 inflater decompresses a real-world ZIP entry cleanly!
        let real_zip = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join(".local")
            .join("tools")
            .join("mcp-1.8.9-srg.zip");
        if real_zip.is_file() {
            let raw = std::fs::read(&real_zip).expect("read real zip");
            let entries = parse_central_directory(&raw).expect("parse real central directory");
            let deflated = entries
                .iter()
                .find(|e| e.method == 8 && e.uncompressed_size > 100)
                .expect("expected a deflated entry in mcp-1.8.9-srg.zip");
            let extracted = extract_zip_entry(&raw, deflated).expect("inflate real dynamic-Huffman entry");
            assert_eq!(extracted.len(), deflated.uncompressed_size);
        }
    }
}
