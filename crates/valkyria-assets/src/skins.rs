//! Vanilla Minecraft 1.8.9 `SkinManager`, Mojang sessionserver texture profile parser,
//! legacy `64×32` -> `64×64` skin converter (`ImageBufferDownload`), Steve/Alex slim-arm
//! detection (`DefaultPlayerSkin`), and non-blocking local disk cache.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder};

#[cfg(test)]
use crate::{AssetError, RgbaTexture, VanillaAssets};

/// Maximum number of concurrent background skin fetch workers (prevents thread explosion).
pub const MAX_CONCURRENT_SKIN_FETCHES: usize = 8;

/// Default cooldown before retrying a previously failed skin fetch (60 seconds).
pub const DEFAULT_FAILURE_RETRY_TTL: Duration = Duration::from_secs(60);

/// Path to the default slim Alex player skin inside Minecraft 1.8.9 `client.zip` / `1.8.9.jar`.
pub const DEFAULT_ALEX_SKIN_PATH: &str = "assets/minecraft/textures/entity/alex.png";

/// Return `true` if `uuid` is a Minecraft offline-mode UUID v3 (`(uuid[6] >> 4) == 3`),
/// generated from MD5(`"OfflinePlayer:<name>"`), which has no Mojang sessionserver profile.
#[inline]
pub const fn is_offline_uuid(uuid: [u8; 16]) -> bool {
    (uuid[6] >> 4) == 3
}

/// Load the vanilla 1.8.9 default slim Alex skin (`assets/minecraft/textures/entity/alex.png`)
/// directly from `client.zip` / `1.8.9.jar`.
#[cfg(test)]
fn load_default_alex(client_zip: impl AsRef<Path>) -> Result<RgbaTexture, AssetError> {
    let mut assets = VanillaAssets::open(client_zip.as_ref())?;
    assets.load_rgba_texture(DEFAULT_ALEX_SKIN_PATH)
}

/// Exact vanilla 1.8.9 `DefaultPlayerSkin.isSlimSkin(UUID)`.
///
/// Computes Java's `UUID.hashCode()` parity:
/// `((msb ^ (msb >>> 32)) ^ (lsb ^ (lsb >>> 32))) & 1 == 1`.
///
/// Returns `true` for the slim Alex model (3px arms) and `false` for the classic
/// Steve model (4px arms).
pub fn is_slim_default_skin(uuid: [u8; 16]) -> bool {
    let msb = u64::from_be_bytes([
        uuid[0], uuid[1], uuid[2], uuid[3], uuid[4], uuid[5], uuid[6], uuid[7],
    ]);
    let lsb = u64::from_be_bytes([
        uuid[8], uuid[9], uuid[10], uuid[11], uuid[12], uuid[13], uuid[14], uuid[15],
    ]);
    let hash = ((msb ^ (msb >> 32)) ^ (lsb ^ (lsb >> 32))) as u32;
    (hash & 1) == 1
}

/// Format a 16-byte big-endian UUID as a lowercase 32-character hex string (without dashes),
/// matching Mojang sessionserver profile URLs and disk cache filenames.
pub fn uuid_to_hex(uuid: [u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(32);
    for b in uuid {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Parse a hyphenated (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`) or undashed 32-char hex UUID.
#[cfg(test)]
fn parse_uuid_hex(input: &str) -> Option<[u8; 16]> {
    let clean: String = input.chars().filter(|&c| c != '-').collect();
    if clean.len() != 32 {
        return None;
    }
    let bytes = clean.as_bytes();
    let mut out = [0u8; 16];
    for i in 0..16 {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

#[cfg(test)]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Exact vanilla 1.8.9 `ImageBufferDownload.parseUserSkin` legacy skin converter and
/// 64×64 alpha sanitizer.
///
/// - If `(width, height) == (64, 32)`, allocates a `64×64` RGBA buffer, copies the top half,
///   mirrors the right leg `(0..16, 16..32)` into the left leg `(16..32, 48..64)` and the right
///   arm `(40..56, 16..32)` into the left arm `(32..48, 48..64)` using exact vanilla sub-rect
///   coordinates, then applies all 9 vanilla `setAreaOpaque` / `setAreaTransparent` sanitization
///   passes.
/// - If `(width, height) == (64, 64)`, copies into a validated `64×64×4` buffer and applies all
///   9 vanilla `ImageBufferDownload` alpha sanitization passes (forcing base head, body, and limb
///   layers opaque while preserving genuine overlay transparency and clearing solid opaque overlay
///   fills).
/// - For any non-standard input dimensions, safely copies/clamps into a validated `64×64×4` buffer
///   without panicking.
pub fn convert_legacy_64x32_to_64x64(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    const OUT_W: usize = 64;
    const OUT_H: usize = 64;
    const OUT_LEN: usize = OUT_W * OUT_H * 4;

    if width == 64 && height == 64 {
        let mut out = vec![0u8; OUT_LEN];
        let copy_len = rgba.len().min(OUT_LEN);
        out[..copy_len].copy_from_slice(&rgba[..copy_len]);
        sanitize_skin_alpha_64x64(&mut out);
        return out;
    }

    let mut out = vec![0u8; OUT_LEN];

    if width == 64 && height == 32 {
        // Copy top 64x32 half verbatim.
        let top_len = (64usize * 32 * 4).min(rgba.len());
        out[..top_len].copy_from_slice(&rgba[..top_len]);

        // Mirror Right Leg (0..16, 16..32) -> Left Leg (16..32, 48..64)
        // Exact vanilla 1.8.9 ImageBufferDownload.parseUserSkin drawImage coordinates:
        copy_flipped_x(&mut out, 4, 16, 4, 4, 20, 48); // Top face
        copy_flipped_x(&mut out, 8, 16, 4, 4, 24, 48); // Bottom face
        copy_flipped_x(&mut out, 8, 20, 4, 12, 16, 52); // Outer face
        copy_flipped_x(&mut out, 4, 20, 4, 12, 20, 52); // Front face
        copy_flipped_x(&mut out, 0, 20, 4, 12, 24, 52); // Inner face
        copy_flipped_x(&mut out, 12, 20, 4, 12, 28, 52); // Back face

        // Mirror Right Arm (40..56, 16..32) -> Left Arm (32..48, 48..64)
        copy_flipped_x(&mut out, 44, 16, 4, 4, 36, 48); // Top face
        copy_flipped_x(&mut out, 48, 16, 4, 4, 40, 48); // Bottom face
        copy_flipped_x(&mut out, 48, 20, 4, 12, 32, 52); // Outer face
        copy_flipped_x(&mut out, 44, 20, 4, 12, 36, 52); // Front face
        copy_flipped_x(&mut out, 40, 20, 4, 12, 40, 52); // Inner face
        copy_flipped_x(&mut out, 52, 20, 4, 12, 44, 52); // Back face

        sanitize_skin_alpha_64x64(&mut out);

        return out;
    }

    // Fallback for unexpected dimensions: safely blit top-left min(w,64) x min(h,64).
    let w = width as usize;
    let h = height as usize;
    if w > 0 && h > 0 {
        let copy_w = w.min(OUT_W);
        let copy_h = h.min(OUT_H);
        for y in 0..copy_h {
            for x in 0..copy_w {
                let src = (y * w + x) * 4;
                if src + 4 <= rgba.len() {
                    let dst = (y * OUT_W + x) * 4;
                    out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
                }
            }
        }
    }

    out
}

/// Copy a `w × h` rectangle from `(sx, sy)` to `(dx, dy)` inside a `64×64` RGBA buffer,
/// flipping horizontally (`src x = sx + i` -> `dst x = dx + w - 1 - i`), matching Java's
/// `Graphics.drawImage(img, dx+w, dy, dx, dy+h, sx, sy, sx+w, sy+h, null)`.
fn copy_flipped_x(buf: &mut [u8], sx: usize, sy: usize, w: usize, h: usize, dx: usize, dy: usize) {
    const STRIDE: usize = 64;
    for row in 0..h {
        let src_y = sy + row;
        let dst_y = dy + row;
        for col in 0..w {
            let src_x = sx + col;
            let dst_x = dx + (w - 1 - col);
            let src_idx = (src_y * STRIDE + src_x) * 4;
            let dst_idx = (dst_y * STRIDE + dst_x) * 4;
            let px = [
                buf[src_idx],
                buf[src_idx + 1],
                buf[src_idx + 2],
                buf[src_idx + 3],
            ];
            buf[dst_idx..dst_idx + 4].copy_from_slice(&px);
        }
    }
}

/// Apply all 9 vanilla 1.8.9 `ImageBufferDownload.parseUserSkin` alpha sanitization passes
/// (`setAreaOpaque` for base head/body/limbs, `setAreaTransparent` for hat/jacket/pants/sleeves).
fn sanitize_skin_alpha_64x64(buf: &mut [u8]) {
    set_area_opaque(buf, 0, 0, 32, 16);
    set_area_transparent(buf, 32, 0, 64, 32);
    set_area_opaque(buf, 0, 16, 64, 32);
    set_area_transparent(buf, 0, 32, 16, 48);
    set_area_transparent(buf, 16, 32, 40, 48);
    set_area_transparent(buf, 40, 32, 56, 48);
    set_area_transparent(buf, 0, 48, 16, 64);
    set_area_opaque(buf, 16, 48, 48, 64);
    set_area_transparent(buf, 48, 48, 64, 64);
}

/// Vanilla `ImageBufferDownload.setAreaOpaque(x1, y1, x2, y2)`.
fn set_area_opaque(buf: &mut [u8], x1: usize, y1: usize, x2: usize, y2: usize) {
    const STRIDE: usize = 64;
    for y in y1..y2 {
        for x in x1..x2 {
            let idx = (y * STRIDE + x) * 4;
            buf[idx + 3] = 255;
        }
    }
}

/// Vanilla `ImageBufferDownload.setAreaTransparent(x1, y1, x2, y2)`:
/// preserves alpha if ANY pixel in the region already has `alpha < 128`;
/// otherwise clears alpha to `0` across the region.
fn set_area_transparent(buf: &mut [u8], x1: usize, y1: usize, x2: usize, y2: usize) {
    const STRIDE: usize = 64;
    if has_transparency(buf, x1, y1, x2, y2) {
        return;
    }
    for y in y1..y2 {
        for x in x1..x2 {
            let idx = (y * STRIDE + x) * 4;
            buf[idx + 3] = 0;
        }
    }
}

fn has_transparency(buf: &[u8], x1: usize, y1: usize, x2: usize, y2: usize) -> bool {
    const STRIDE: usize = 64;
    for y in y1..y2 {
        for x in x1..x2 {
            let idx = (y * STRIDE + x) * 4;
            if buf[idx + 3] < 128 {
                return true;
            }
        }
    }
    false
}

/// Decoded player skin and optional cape ready for GPU texture upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPlayerSkin {
    pub skin_rgba: Vec<u8>,
    pub skin_width: u32,
    pub skin_height: u32,
    pub is_slim_alex: bool,
    pub cape_rgba: Option<(Vec<u8>, u32, u32)>,
}

/// Clean RFC 4648 standard Base64 decoder (zero external crate dependencies).
///
/// Ignores ASCII whitespace (newlines/spaces) and accepts both standard `=` padding
/// and unpadded input. Returns `None` on invalid alphabet characters or malformed length.
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    let mut saw_pad = false;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            saw_pad = true;
            continue;
        }
        if saw_pad {
            return None;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }

    // A single dangling 6-bit quantum cannot form a valid byte.
    if bits == 6 {
        return None;
    }
    Some(out)
}

/// Decode a Base64-encoded GameProfile `"textures"` property value (from `S38PacketPlayerListItem`
/// or Mojang sessionserver `properties[].value`) into `(skin_url, is_slim, cape_url)`.
pub fn parse_textures_property_base64(
    encoded_value: &str,
) -> Option<(Option<String>, bool, Option<String>)> {
    let decoded_bytes = decode_base64(encoded_value)?;
    let decoded_str = std::str::from_utf8(&decoded_bytes).ok()?;
    let payload: serde_json::Value = serde_json::from_str(decoded_str).ok()?;
    let textures = payload.get("textures").and_then(serde_json::Value::as_object);

    let (skin_url, is_slim, cape_url) = match textures {
        Some(tex_obj) => {
            let skin_obj = tex_obj.get("SKIN").and_then(serde_json::Value::as_object);
            let skin_url = skin_obj
                .and_then(|s| s.get("url"))
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let is_slim = skin_obj
                .and_then(|s| s.get("metadata"))
                .and_then(serde_json::Value::as_object)
                .and_then(|m| m.get("model"))
                .and_then(serde_json::Value::as_str)
                .is_some_and(|model| model.eq_ignore_ascii_case("slim"));
            let cape_url = tex_obj
                .get("CAPE")
                .and_then(serde_json::Value::as_object)
                .and_then(|c| c.get("url"))
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            (skin_url, is_slim, cape_url)
        }
        None => (None, false, None),
    };

    Some((skin_url, is_slim, cape_url))
}

/// Parse a Mojang sessionserver profile JSON payload:
/// `https://sessionserver.mojang.com/session/minecraft/profile/<uuid_hex>`.
///
/// Finds the `"textures"` entry inside `properties[]`, Base64-decodes its `"value"` field,
/// and extracts:
/// - `skin_url`: `textures.SKIN.url`
/// - `is_slim`: `textures.SKIN.metadata.model == "slim"`
/// - `cape_url`: `textures.CAPE.url`
///
/// Returns `Some((skin_url, is_slim, cape_url))` if a valid `"textures"` property is present
/// and decodes to valid JSON, or `None` otherwise.
pub fn parse_mojang_textures_json(
    profile_json: &str,
) -> Option<(Option<String>, bool, Option<String>)> {
    let root: serde_json::Value = serde_json::from_str(profile_json).ok()?;
    let properties = root.get("properties")?.as_array()?;

    let encoded_value = properties.iter().find_map(|prop| {
        let name = prop.get("name")?.as_str()?;
        if name == "textures" {
            prop.get("value")?.as_str()
        } else {
            None
        }
    })?;

    parse_textures_property_base64(encoded_value)
}

enum SkinFetchJob {
    ByUuid([u8; 16]),
    ByUrl {
        uuid: [u8; 16],
        skin_url: String,
        cape_url: Option<String>,
        is_slim: bool,
    },
}

struct WorkerQueueState {
    jobs: VecDeque<SkinFetchJob>,
    shutdown: bool,
}

struct SkinWorkerPool {
    queue: Mutex<WorkerQueueState>,
    cvar: Condvar,
    active_fetches: AtomicUsize,
}

impl SkinWorkerPool {
    fn start(
        max_workers: usize,
        cache_dir: PathBuf,
        tx: Sender<([u8; 16], Option<String>, Option<ResolvedPlayerSkin>)>,
    ) -> Arc<Self> {
        let pool = Arc::new(Self {
            queue: Mutex::new(WorkerQueueState {
                jobs: VecDeque::new(),
                shutdown: false,
            }),
            cvar: Condvar::new(),
            active_fetches: AtomicUsize::new(0),
        });

        let worker_count = max_workers.max(1);
        for worker_idx in 0..worker_count {
            let pool_ref = Arc::clone(&pool);
            let dir = cache_dir.clone();
            let sender = tx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("skin-worker-{worker_idx}"))
                .spawn(move || loop {
                    let job = {
                        let mut state = match pool_ref.queue.lock() {
                            Ok(guard) => guard,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        loop {
                            if let Some(job) = state.jobs.pop_front() {
                                break job;
                            }
                            if state.shutdown {
                                return;
                            }
                            state = match pool_ref.cvar.wait(state) {
                                Ok(guard) => guard,
                                Err(poisoned) => poisoned.into_inner(),
                            };
                        }
                    };

                    pool_ref.active_fetches.fetch_add(1, Ordering::Relaxed);
                    let (uuid, url_tag, fetched) = match job {
                        SkinFetchJob::ByUuid(uuid) => (uuid, None, fetch_mojang_skin(uuid, &dir)),
                        SkinFetchJob::ByUrl {
                            uuid,
                            skin_url,
                            cape_url,
                            is_slim,
                        } => {
                            let res = fetch_skin_from_url(
                                uuid,
                                &skin_url,
                                cape_url.as_deref(),
                                is_slim,
                                &dir,
                            );
                            (uuid, Some(skin_url), res)
                        }
                    };
                    pool_ref.active_fetches.fetch_sub(1, Ordering::Relaxed);

                    if sender.send((uuid, url_tag, fetched)).is_err() {
                        return;
                    }
                });
        }

        pool
    }

    fn enqueue(&self, job: SkinFetchJob) {
        let mut state = match self.queue.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if !state.shutdown {
            // Prioritize explicit server-supplied `ByUrl` skin jobs (S38 NPCs & SkinsRestorer)
            // ahead of slower `ByUuid` Mojang sessionserver lookups.
            match job {
                SkinFetchJob::ByUrl { .. } => state.jobs.push_front(job),
                SkinFetchJob::ByUuid(_) => state.jobs.push_back(job),
            }
            self.cvar.notify_one();
        }
    }

    fn shutdown(&self) {
        let mut state = match self.queue.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.shutdown = true;
        state.jobs.clear();
        self.cvar.notify_all();
    }
}

/// Non-blocking player skin & cape manager backed by an on-disk PNG/meta cache
/// (`.local/skins/<uuid_hex>.png`, `<uuid_hex>_cape.png`, `<uuid_hex>.meta`),
/// bounded worker-pool background fetching (max 4 concurrent fetches), and TTL-based
/// retry cooldowns for failed network requests.
#[derive(Default)]
struct UuidFastHasher {
    state: u64,
}

impl Hasher for UuidFastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.state
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        if bytes.len() == 16 {
            let lo = u64::from_ne_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
            let hi = u64::from_ne_bytes([
                bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14],
                bytes[15],
            ]);
            self.state = (lo ^ hi.rotate_left(17)).wrapping_mul(0x517c_c1b7_2722_0a95);
        } else {
            let mut h = self.state;
            for &b in bytes {
                h = h
                    .rotate_left(5)
                    .wrapping_add(u64::from(b))
                    .wrapping_mul(0x517c_c1b7_2722_0a95);
            }
            self.state = h;
        }
    }
}

type UuidFastMap<V> = HashMap<[u8; 16], V, BuildHasherDefault<UuidFastHasher>>;

pub struct SkinCache {
    cache_dir: PathBuf,
    memory: UuidFastMap<ResolvedPlayerSkin>,
    requested_urls: HashMap<[u8; 16], String>,
    in_flight: HashSet<[u8; 16]>,
    failed: HashMap<[u8; 16], Instant>,
    failed_urls: HashMap<([u8; 16], String), Instant>,
    failure_retry_ttl: Duration,
    max_concurrent_fetches: usize,
    worker_pool: Option<Arc<SkinWorkerPool>>,
    ready_queue: VecDeque<([u8; 16], ResolvedPlayerSkin)>,
    tx: Sender<([u8; 16], Option<String>, Option<ResolvedPlayerSkin>)>,
    rx: Receiver<([u8; 16], Option<String>, Option<ResolvedPlayerSkin>)>,
    network_enabled: bool,
}

impl Drop for SkinCache {
    fn drop(&mut self) {
        if let Some(ref pool) = self.worker_pool {
            pool.shutdown();
        }
    }
}

impl SkinCache {
    /// Create a new skin cache rooted at `cache_dir` (e.g. `.local/skins`) with
    /// background Mojang fetching enabled (bounded to [`MAX_CONCURRENT_SKIN_FETCHES`] workers
    /// and [`DEFAULT_FAILURE_RETRY_TTL`] retry cooldown).
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            cache_dir: cache_dir.into(),
            memory: UuidFastMap::default(),
            requested_urls: HashMap::new(),
            in_flight: HashSet::new(),
            failed: HashMap::new(),
            failed_urls: HashMap::new(),
            failure_retry_ttl: DEFAULT_FAILURE_RETRY_TTL,
            max_concurrent_fetches: MAX_CONCURRENT_SKIN_FETCHES,
            worker_pool: None,
            ready_queue: VecDeque::new(),
            tx,
            rx,
            network_enabled: true,
        }
    }

    /// Create a disk-only skin cache that never spawns network requests (ideal for offline
    /// mode or deterministic unit tests).
    pub fn new_offline(cache_dir: impl Into<PathBuf>) -> Self {
        let mut cache = Self::new(cache_dir);
        cache.network_enabled = false;
        cache
    }

    /// Enable or disable background Mojang HTTP fetching for uncached UUIDs.
    pub fn set_network_enabled(&mut self, enabled: bool) {
        self.network_enabled = enabled;
    }

    /// Override the cooldown TTL before a previously failed fetch is retried.
    pub fn set_failure_retry_ttl(&mut self, ttl: Duration) {
        self.failure_retry_ttl = ttl;
    }

    /// Configured maximum number of concurrent background skin fetch workers.
    pub fn max_concurrent_fetches(&self) -> usize {
        self.max_concurrent_fetches
    }

    /// Number of currently active/queued network skin fetches.
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }

    /// Cache directory path on disk.
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    fn is_recently_failed(&mut self, uuid: [u8; 16]) -> bool {
        if let Some(&failed_at) = self.failed.get(&uuid) {
            if failed_at.elapsed() < self.failure_retry_ttl {
                return true;
            }
            self.failed.remove(&uuid);
        }
        false
    }

    fn is_url_recently_failed(&mut self, uuid: [u8; 16], url: &str) -> bool {
        let key = (uuid, url.to_owned());
        if let Some(&failed_at) = self.failed_urls.get(&key) {
            if failed_at.elapsed() < self.failure_retry_ttl {
                return true;
            }
            self.failed_urls.remove(&key);
        }
        false
    }

    fn load_cached_meta_url(&self, uuid: [u8; 16]) -> Option<String> {
        let hex = uuid_to_hex(uuid);
        let meta_path = self.cache_dir.join(format!("{hex}.meta"));
        std::fs::read_to_string(&meta_path)
            .ok()
            .and_then(|text| parse_meta_url(&text))
    }

    fn ensure_worker_pool(&mut self) -> Arc<SkinWorkerPool> {
        Arc::clone(self.worker_pool.get_or_insert_with(|| {
            SkinWorkerPool::start(
                self.max_concurrent_fetches,
                self.cache_dir.clone(),
                self.tx.clone(),
            )
        }))
    }

    /// Synchronously load a cached skin (and optional cape/meta) for `uuid` from disk.
    ///
    /// Automatically upgrades any legacy `64×32` cached PNG via [`convert_legacy_64x32_to_64x64`].
    pub fn load_cached(&self, uuid: [u8; 16]) -> Option<ResolvedPlayerSkin> {
        let hex = uuid_to_hex(uuid);
        let skin_path = self.cache_dir.join(format!("{hex}.png"));
        let skin_bytes = std::fs::read(&skin_path).ok()?;
        let skin_img = image::load_from_memory(&skin_bytes).ok()?.to_rgba8();
        let raw_w = skin_img.width();
        let raw_h = skin_img.height();
        let (skin_rgba, skin_width, skin_height) = if raw_w == 64 && raw_h == 64 {
            (skin_img.into_raw(), 64, 64)
        } else {
            normalize_skin_to_64x64(skin_img)
        };

        let meta_path = self.cache_dir.join(format!("{hex}.meta"));
        let is_slim_alex = std::fs::read_to_string(&meta_path)
            .ok()
            .and_then(|text| parse_meta_slim(&text))
            .unwrap_or_else(|| is_slim_default_skin(uuid));

        let cape_path = self.cache_dir.join(format!("{hex}_cape.png"));
        let cape_rgba = std::fs::read(&cape_path)
            .ok()
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|img| {
                let rgba = img.to_rgba8();
                let w = rgba.width();
                let h = rgba.height();
                (rgba.into_raw(), w, h)
            });

        Some(ResolvedPlayerSkin {
            skin_rgba,
            skin_width,
            skin_height,
            is_slim_alex,
            cape_rgba,
        })
    }

    /// Persist a resolved skin (and optional cape + `.meta` slim flag) into `cache_dir`.
    pub fn save_to_cache(
        &self,
        uuid: [u8; 16],
        skin: &ResolvedPlayerSkin,
    ) -> std::io::Result<()> {
        save_skin_files(&self.cache_dir, uuid, skin)
    }

    /// Request a skin for `uuid` without blocking gameplay.
    ///
    /// - Deduplicated: repeated calls for an already-cached, in-flight, or recently failed
    ///   UUID (within [`Self::set_failure_retry_ttl`], default 60s) are no-ops.
    /// - Checks in-memory cache first, then local disk cache.
    /// - Skips Mojang sessionserver network fetches for offline-mode UUID v3 (`(uuid[6] >> 4) == 3`).
    /// - If uncached on disk and network fetching is enabled, enqueues a job onto the bounded
    ///   background worker pool (max 4 concurrent fetches) and delivers results via [`Self::poll_ready`].
    pub fn request_skin(&mut self, uuid: [u8; 16]) {
        if self.memory.contains_key(&uuid)
            || self.in_flight.contains(&uuid)
            || self.is_recently_failed(uuid)
        {
            return;
        }

        if let Some(cached) = self.load_cached(uuid) {
            self.memory.insert(uuid, cached.clone());
            self.ready_queue.push_back((uuid, cached));
            return;
        }

        // Offline-mode UUID v3 has no Mojang sessionserver profile; skip network lookup.
        if is_offline_uuid(uuid) {
            return;
        }

        if !self.network_enabled {
            self.failed.insert(uuid, Instant::now());
            return;
        }

        self.in_flight.insert(uuid);
        let pool = self.ensure_worker_pool();
        pool.enqueue(SkinFetchJob::ByUuid(uuid));
    }

    /// Request a skin directly from `skin_url` (and optional `cape_url`), such as URLs extracted
    /// from an `S38PacketPlayerListItem` GameProfile `"textures"` Base64 property payload.
    ///
    /// Works for both online UUID v4 and offline UUID v3 players (since the server explicitly
    /// supplied the texture URLs), uses the same bounded worker pool and disk cache, and delivers
    /// results via [`Self::poll_ready`].
    pub fn request_from_url(
        &mut self,
        uuid: [u8; 16],
        skin_url: String,
        cape_url: Option<String>,
    ) {
        self.request_from_url_with_model(uuid, skin_url, cape_url, is_slim_default_skin(uuid));
    }

    /// Like [`Self::request_from_url`], with an explicit `is_slim` Alex/Steve model flag decoded
    /// from the `"textures"` metadata (`SKIN.metadata.model == "slim"`).
    ///
    /// Explicit server-supplied URLs bypass any prior `ByUuid` Mojang lookup cooldown and refresh
    /// cached entries if the server updates a player/NPC to a new skin URL.
    pub fn request_from_url_with_model(
        &mut self,
        uuid: [u8; 16],
        skin_url: String,
        cape_url: Option<String>,
        is_slim: bool,
    ) {
        if self.in_flight.contains(&uuid) || self.is_url_recently_failed(uuid, &skin_url) {
            return;
        }
        if self.memory.contains_key(&uuid) {
            let same_url = self
                .requested_urls
                .get(&uuid)
                .is_some_and(|prev| prev == &skin_url);
            if same_url || !self.network_enabled {
                return;
            }
            // Server supplied a new skin URL for an existing UUID (e.g. Citizens/SkinsRestorer).
            self.memory.remove(&uuid);
        }

        if let Some(cached) = self.load_cached(uuid) {
            let disk_url = self.load_cached_meta_url(uuid);
            let disk_matches = disk_url.is_none() || disk_url.as_deref() == Some(skin_url.as_str());
            if disk_matches || !self.network_enabled {
                self.requested_urls.insert(uuid, skin_url);
                self.memory.insert(uuid, cached.clone());
                self.ready_queue.push_back((uuid, cached));
                return;
            }
        }

        if !self.network_enabled || !is_safe_http_url(&skin_url) {
            self.failed_urls
                .insert((uuid, skin_url), Instant::now());
            return;
        }

        self.failed.remove(&uuid);
        self.requested_urls.insert(uuid, skin_url.clone());
        self.in_flight.insert(uuid);
        let pool = self.ensure_worker_pool();
        pool.enqueue(SkinFetchJob::ByUrl {
            uuid,
            skin_url,
            cape_url,
            is_slim,
        });
    }

    /// Drain all newly resolved skins (from disk cache hits or completed background fetches),
    /// storing them in memory so subsequent [`Self::get`] calls return them immediately.
    pub fn poll_ready(&mut self) -> Vec<([u8; 16], ResolvedPlayerSkin)> {
        let mut out = Vec::new();

        while let Some(item) = self.ready_queue.pop_front() {
            out.push(item);
        }

        while let Ok((uuid, url_tag, maybe_skin)) = self.rx.try_recv() {
            self.in_flight.remove(&uuid);
            match maybe_skin {
                Some(skin) => {
                    self.failed.remove(&uuid);
                    if let Some(ref u) = url_tag {
                        self.failed_urls.remove(&(uuid, u.clone()));
                    }
                    self.memory.insert(uuid, skin.clone());
                    out.push((uuid, skin));
                }
                None => {
                    if let Some(u) = url_tag {
                        self.failed_urls.insert((uuid, u), Instant::now());
                    } else {
                        self.failed.insert(uuid, Instant::now());
                    }
                }
            }
        }

        out
    }

    /// Borrow an already-resolved skin from the in-memory cache.
    #[inline]
    pub fn get(&self, uuid: [u8; 16]) -> Option<&ResolvedPlayerSkin> {
        if self.memory.is_empty() {
            return None;
        }
        self.memory.get(&uuid)
    }

    /// Iterate over all already-resolved skins currently held in memory (used to re-upload
    /// active skins/capes after a GPU resource-pack hot-reload clears `skin_cache`).
    pub fn iter_memory(&self) -> impl Iterator<Item = (&[u8; 16], &ResolvedPlayerSkin)> {
        self.memory.iter()
    }
}

fn parse_meta_slim(text: &str) -> Option<bool> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("slim=") {
            return match val.trim() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            };
        }
    }
    None
}

fn parse_meta_url(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("url=") {
            let url = val.trim();
            if !url.is_empty() {
                return Some(url.to_owned());
            }
        }
    }
    None
}

/// Normalize any decoded skin image (`64×64`, legacy `64×32`, or HD `128×128`/`128×64`) into
/// an exact `64×64` RGBA8 buffer with vanilla `ImageBufferDownload` base/overlay alpha rules.
fn normalize_skin_to_64x64(img: image::RgbaImage) -> (Vec<u8>, u32, u32) {
    let raw_w = img.width();
    let raw_h = img.height();
    if (raw_w == 64 && raw_h == 32) || (raw_w == 64 && raw_h == 64) {
        return (
            convert_legacy_64x32_to_64x64(img.as_raw(), raw_w, raw_h),
            64,
            64,
        );
    }
    if raw_w > 0 && raw_h > 0 {
        if raw_w == raw_h.saturating_mul(2) {
            let resized =
                image::imageops::resize(&img, 64, 32, image::imageops::FilterType::Nearest);
            return (convert_legacy_64x32_to_64x64(resized.as_raw(), 64, 32), 64, 64);
        }
        let resized =
            image::imageops::resize(&img, 64, 64, image::imageops::FilterType::Nearest);
        return (convert_legacy_64x32_to_64x64(resized.as_raw(), 64, 64), 64, 64);
    }
    (img.into_raw(), raw_w, raw_h)
}

fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> std::io::Result<Vec<u8>> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "image too large"))?;
    if rgba.len() != expected {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "RGBA length mismatch: expected {expected} bytes for {width}x{height}, got {}",
                rgba.len()
            ),
        ));
    }

    let mut out = Vec::new();
    {
        let encoder = PngEncoder::new(Cursor::new(&mut out));
        encoder
            .write_image(rgba, width, height, ColorType::Rgba8.into())
            .map_err(std::io::Error::other)?;
    }
    Ok(out)
}

fn save_skin_files(
    cache_dir: &Path,
    uuid: [u8; 16],
    skin: &ResolvedPlayerSkin,
) -> std::io::Result<()> {
    save_skin_files_with_url(cache_dir, uuid, skin, None)
}

fn save_skin_files_with_url(
    cache_dir: &Path,
    uuid: [u8; 16],
    skin: &ResolvedPlayerSkin,
    skin_url: Option<&str>,
) -> std::io::Result<()> {
    std::fs::create_dir_all(cache_dir)?;
    let hex = uuid_to_hex(uuid);

    let skin_png = encode_rgba_png(&skin.skin_rgba, skin.skin_width, skin.skin_height)?;
    std::fs::write(cache_dir.join(format!("{hex}.png")), skin_png)?;

    let cape_path = cache_dir.join(format!("{hex}_cape.png"));
    if let Some((ref cape_bytes, cw, ch)) = skin.cape_rgba {
        let cape_png = encode_rgba_png(cape_bytes, cw, ch)?;
        std::fs::write(&cape_path, cape_png)?;
    } else if cape_path.exists() {
        let _ = std::fs::remove_file(&cape_path);
    }

    let mut meta_body = if skin.is_slim_alex {
        String::from("slim=true\n")
    } else {
        String::from("slim=false\n")
    };
    if let Some(url) = skin_url {
        meta_body.push_str("url=");
        meta_body.push_str(url);
        meta_body.push('\n');
    }
    std::fs::write(cache_dir.join(format!("{hex}.meta")), meta_body)?;
    Ok(())
}

/// Validate that a URL uses http(s) before invoking `curl` (prevents option/scheme injection).
fn is_safe_http_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.bytes().any(|b| b.is_ascii_control() || b == b' ')
}

fn http_get_bytes(url: &str) -> Option<Vec<u8>> {
    if !is_safe_http_url(url) {
        return None;
    }
    let output = Command::new("curl")
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--max-time",
            "8",
            "--",
            url,
        ])
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    Some(output.stdout)
}

fn fetch_mojang_skin(uuid: [u8; 16], cache_dir: &Path) -> Option<ResolvedPlayerSkin> {
    if is_offline_uuid(uuid) {
        return None;
    }
    let hex = uuid_to_hex(uuid);
    let profile_url = format!(
        "https://sessionserver.mojang.com/session/minecraft/profile/{hex}"
    );
    let profile_bytes = http_get_bytes(&profile_url)?;
    let profile_json = std::str::from_utf8(&profile_bytes).ok()?;
    let (skin_url_opt, is_slim, cape_url_opt) = parse_mojang_textures_json(profile_json)?;
    let skin_url = skin_url_opt?;

    fetch_skin_from_url(uuid, &skin_url, cape_url_opt.as_deref(), is_slim, cache_dir)
}

fn fetch_skin_from_url(
    uuid: [u8; 16],
    skin_url: &str,
    cape_url_opt: Option<&str>,
    is_slim: bool,
    cache_dir: &Path,
) -> Option<ResolvedPlayerSkin> {
    let skin_png = http_get_bytes(skin_url)?;
    let decoded_skin = image::load_from_memory(&skin_png).ok()?.to_rgba8();
    let (skin_rgba, skin_width, skin_height) = normalize_skin_to_64x64(decoded_skin);

    let cape_rgba = cape_url_opt
        .and_then(http_get_bytes)
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .map(|img| {
            let rgba = img.to_rgba8();
            let w = rgba.width();
            let h = rgba.height();
            (rgba.into_raw(), w, h)
        });

    let resolved = ResolvedPlayerSkin {
        skin_rgba,
        skin_width,
        skin_height,
        is_slim_alex: is_slim,
        cape_rgba,
    };
    let _ = save_skin_files_with_url(cache_dir, uuid, &resolved, Some(skin_url));
    Some(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cache_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "valkyria_skin_cache_test_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn encode_base64_for_test(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in input.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = if chunk.len() > 1 {
                u32::from(chunk[1])
            } else {
                0
            };
            let b2 = if chunk.len() > 2 {
                u32::from(chunk[2])
            } else {
                0
            };
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(triple & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    #[test]
    fn slim_default_skin_matches_java_uuid_hashcode_parity() {
        // 00000000-0000-0000-0000-000000000000 -> hashCode == 0 -> Steve (false)
        assert!(!is_slim_default_skin([0u8; 16]));

        // 00000000-0000-0000-0000-000000000001 -> lsb bit 0 = 1 -> Alex (true)
        let mut u = [0u8; 16];
        u[15] = 1;
        assert!(is_slim_default_skin(u));

        // 00000001-0000-0000-0000-000000000000 -> msb bit 32 = 1 -> Alex (true)
        let u_msb_hi = parse_uuid_hex("00000001-0000-0000-0000-000000000000").unwrap();
        assert!(is_slim_default_skin(u_msb_hi));

        // 00000001-0000-0000-0000-000000000001 -> msb bit 32 ^ lsb bit 0 == 0 -> Steve (false)
        let u_both = parse_uuid_hex("00000001-0000-0000-0000-000000000001").unwrap();
        assert!(!is_slim_default_skin(u_both));

        // Notch UUID: 069a79f4-44e9-4726-a5be-fca90e38aaf5 -> Steve (false)
        let notch = parse_uuid_hex("069a79f4-44e9-4726-a5be-fca90e38aaf5").unwrap();
        assert!(!is_slim_default_skin(notch));

        // Jeb_ UUID: 853c80ef-3c37-49fd-aa49-938b674adae6
        // msb = 0x853c80ef3c3749fd (bit32=1, bit0=1 -> 0)
        // lsb = 0xaa49938b674adae6 (bit32=1, bit0=0 -> 1) -> total 1 -> Alex (true)
        let jeb = parse_uuid_hex("853c80ef-3c37-49fd-aa49-938b674adae6").unwrap();
        assert!(is_slim_default_skin(jeb));
    }

    #[test]
    fn legacy_64x32_converter_mirrors_limbs_and_sanitizes_alpha() {
        let mut legacy = vec![0u8; 64 * 32 * 4];
        let set_px = |buf: &mut [u8], x: usize, y: usize, rgba: [u8; 4]| {
            let idx = (y * 64 + x) * 4;
            buf[idx..idx + 4].copy_from_slice(&rgba);
        };

        // Mark a unique pixel on right leg front (x=4, y=20) with semi-transparent alpha.
        // Vanilla mirrors (sx=4..8, sy=20..32) horizontally to left leg front (dx=20..24, dy=52..64),
        // so sx=4 maps to dx=23, dy=52!
        set_px(&mut legacy, 4, 20, [10, 20, 30, 100]);

        // Mark a unique pixel on right arm front (x=44, y=21).
        // Vanilla mirrors (sx=44..48, sy=20..32) horizontally to left arm front (dx=36..40, dy=52..64),
        // so sx=44 maps to dx=39, dy=53!
        set_px(&mut legacy, 44, 21, [40, 50, 60, 80]);

        // Mark a pixel on base head (x=8, y=8) with alpha=0 -> setAreaOpaque must force alpha=255.
        set_px(&mut legacy, 8, 8, [200, 150, 100, 0]);

        // Mark a headwear pixel (x=40, y=8) with alpha=180 (while rest of headwear has alpha=0 < 128).
        // setAreaTransparent sees transparency and must preserve headwear alpha=180 and alpha=0!
        set_px(&mut legacy, 40, 8, [255, 0, 255, 180]);

        let out = convert_legacy_64x32_to_64x64(&legacy, 64, 32);
        assert_eq!(out.len(), 64 * 64 * 4);

        let get_px = |x: usize, y: usize| -> [u8; 4] {
            let idx = (y * 64 + x) * 4;
            [out[idx], out[idx + 1], out[idx + 2], out[idx + 3]]
        };

        // Right leg front copied & forced opaque
        assert_eq!(get_px(4, 20), [10, 20, 30, 255]);
        // Mirrored into left leg front (dx=23, dy=52) & forced opaque
        assert_eq!(get_px(23, 52), [10, 20, 30, 255]);

        // Right arm front copied & forced opaque
        assert_eq!(get_px(44, 21), [40, 50, 60, 255]);
        // Mirrored into left arm front (dx=39, dy=53) & forced opaque
        assert_eq!(get_px(39, 53), [40, 50, 60, 255]);

        // Base head forced opaque
        assert_eq!(get_px(8, 8), [200, 150, 100, 255]);

        // Headwear alpha preserved!
        assert_eq!(get_px(40, 8), [255, 0, 255, 180]);
        assert_eq!(get_px(41, 8), [0, 0, 0, 0]);
    }

    #[test]
    fn legacy_64x32_converter_clears_solid_opaque_headwear_background() {
        // Legacy MS Paint skin with alpha=255 everywhere (including headwear 32..64, 0..32).
        let legacy = vec![255u8; 64 * 32 * 4];
        let out = convert_legacy_64x32_to_64x64(&legacy, 64, 32);
        // Base head stays opaque
        assert_eq!(out[((8 * 64 + 8) * 4) + 3], 255);
        // Solid headwear background gets cleared to alpha=0
        assert_eq!(out[((8 * 64 + 40) * 4) + 3], 0);
    }

    #[test]
    fn modern_64x64_skin_passes_through_validated() {
        let mut modern = vec![0u8; 64 * 64 * 4];
        // Put semi-transparent jacket overlay pixel at (20, 36)
        let idx = (36 * 64 + 20) * 4;
        modern[idx..idx + 4].copy_from_slice(&[12, 34, 56, 128]);
        let out = convert_legacy_64x32_to_64x64(&modern, 64, 64);
        assert_eq!(out.len(), 64 * 64 * 4);
        assert_eq!(&out[idx..idx + 4], &[12, 34, 56, 128]);
    }

    #[test]
    fn base64_decoder_handles_rfc4648_vectors() {
        assert_eq!(decode_base64("").unwrap(), b"");
        assert_eq!(decode_base64("Zg==").unwrap(), b"f");
        assert_eq!(decode_base64("Zm8=").unwrap(), b"fo");
        assert_eq!(decode_base64("Zm9v").unwrap(), b"foo");
        assert_eq!(decode_base64("Zm9vYg==").unwrap(), b"foob");
        assert_eq!(decode_base64("Zm9vYmE=").unwrap(), b"fooba");
        assert_eq!(decode_base64("Zm9vYmFy").unwrap(), b"foobar");
        // Whitespace and unpadded tolerance
        assert_eq!(decode_base64("Zm9v\nYmFy").unwrap(), b"foobar");
        assert_eq!(decode_base64("Zm9vYg").unwrap(), b"foob");
        // Invalid alphabet rejected
        assert!(decode_base64("Zm9v!===").is_none());
    }

    #[test]
    fn parses_mojang_sessionserver_profile_json_slim_and_cape() {
        let inner = r#"{
            "timestamp": 1700000000000,
            "profileId": "853c80ef3c3749fdaa49938b674adae6",
            "profileName": "jeb_",
            "textures": {
                "SKIN": {
                    "url": "http://textures.minecraft.net/texture/abcdef123456",
                    "metadata": { "model": "slim" }
                },
                "CAPE": {
                    "url": "http://textures.minecraft.net/texture/cape999"
                }
            }
        }"#;
        let encoded = encode_base64_for_test(inner.as_bytes());
        let profile = format!(
            r#"{{
                "id": "853c80ef3c3749fdaa49938b674adae6",
                "name": "jeb_",
                "properties": [
                    {{ "name": "textures", "value": "{encoded}" }}
                ]
            }}"#
        );

        let (skin_url, is_slim, cape_url) =
            parse_mojang_textures_json(&profile).expect("valid mojang profile");
        assert_eq!(
            skin_url.as_deref(),
            Some("http://textures.minecraft.net/texture/abcdef123456")
        );
        assert!(is_slim);
        assert_eq!(
            cape_url.as_deref(),
            Some("http://textures.minecraft.net/texture/cape999")
        );
    }

    #[test]
    fn parses_mojang_sessionserver_profile_json_classic_no_cape() {
        let inner = r#"{
            "textures": {
                "SKIN": { "url": "http://textures.minecraft.net/texture/classic123" }
            }
        }"#;
        let encoded = encode_base64_for_test(inner.as_bytes());
        let profile = format!(
            r#"{{"id":"069a79f444e94726a5befca90e38aaf5","name":"Notch","properties":[{{"name":"textures","value":"{encoded}"}}]}}"#
        );

        let (skin_url, is_slim, cape_url) =
            parse_mojang_textures_json(&profile).expect("valid mojang profile");
        assert_eq!(
            skin_url.as_deref(),
            Some("http://textures.minecraft.net/texture/classic123")
        );
        assert!(!is_slim);
        assert!(cape_url.is_none());

        // Malformed / missing textures returns None
        assert!(parse_mojang_textures_json("not json").is_none());
        assert!(parse_mojang_textures_json(r#"{"properties":[]}"#).is_none());
    }

    #[test]
    fn skin_cache_roundtrip_disk_and_nonblocking_request_poll() {
        let dir = temp_cache_dir("roundtrip");
        let uuid = parse_uuid_hex("853c80ef-3c37-49fd-aa49-938b674adae6").unwrap();

        let mut skin_rgba = vec![0u8; 64 * 64 * 4];
        skin_rgba[0..4].copy_from_slice(&[12, 34, 56, 255]);
        let mut cape_rgba = vec![0u8; 64 * 32 * 4];
        cape_rgba[0..4].copy_from_slice(&[200, 10, 20, 255]);

        let expected = ResolvedPlayerSkin {
            skin_rgba,
            skin_width: 64,
            skin_height: 64,
            is_slim_alex: true,
            cape_rgba: Some((cape_rgba, 64, 32)),
        };

        let mut cache = SkinCache::new_offline(&dir);
        cache.save_to_cache(uuid, &expected).expect("save to disk");

        // Direct disk load matches saved skin, slim flag, and cape.
        let loaded = cache.load_cached(uuid).expect("load cached");
        assert_eq!(loaded, expected);

        // Non-blocking request_skin -> poll_ready -> get, deduplicated on second request.
        assert!(cache.get(uuid).is_none());
        cache.request_skin(uuid);
        cache.request_skin(uuid); // deduplicated no-op
        let ready = cache.poll_ready();
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].0, uuid);
        assert_eq!(ready[0].1, expected);
        assert_eq!(cache.get(uuid), Some(&expected));
        assert!(cache.poll_ready().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skin_cache_upgrades_legacy_64x32_png_on_disk_automatically() {
        let dir = temp_cache_dir("legacy_upgrade");
        let uuid = parse_uuid_hex("069a79f4-44e9-4726-a5befca90e38aaf5").unwrap();
        let mut legacy = vec![0u8; 64 * 32 * 4];
        // Right leg front pixel (4, 20)
        let idx = (20 * 64 + 4) * 4;
        legacy[idx..idx + 4].copy_from_slice(&[77, 88, 99, 255]);

        let raw_legacy_skin = ResolvedPlayerSkin {
            skin_rgba: legacy,
            skin_width: 64,
            skin_height: 32,
            is_slim_alex: false,
            cape_rgba: None,
        };

        let cache = SkinCache::new_offline(&dir);
        cache
            .save_to_cache(uuid, &raw_legacy_skin)
            .expect("save 64x32 png");

        let loaded = cache.load_cached(uuid).expect("load upgraded 64x64");
        assert_eq!((loaded.skin_width, loaded.skin_height), (64, 64));
        assert!(!loaded.is_slim_alex);
        assert!(loaded.cape_rgba.is_none());
        // Mirrored pixel on left leg front (23, 52)
        let mirrored_idx = (52 * 64 + 23) * 4;
        assert_eq!(&loaded.skin_rgba[mirrored_idx..mirrored_idx + 4], &[77, 88, 99, 255]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modern_64x64_skin_sanitizes_base_and_overlay_alpha_like_vanilla() {
        // 1. Transparent pixels on base regions (head 0..32,0..16; torso/right limbs 0..64,16..32;
        //    left limbs 16..48,48..64) must be forced opaque (alpha=255), while semi-transparent
        //    overlay pixels (hat, jacket, sleeves, pants) are preserved when region has alpha<128.
        let mut skin = vec![0u8; 64 * 64 * 4];
        let set_px = |buf: &mut [u8], x: usize, y: usize, rgba: [u8; 4]| {
            let i = (y * 64 + x) * 4;
            buf[i..i + 4].copy_from_slice(&rgba);
        };
        set_px(&mut skin, 8, 8, [100, 110, 120, 0]); // base head
        set_px(&mut skin, 20, 20, [130, 140, 150, 50]); // base torso
        set_px(&mut skin, 20, 52, [160, 170, 180, 10]); // base left leg
        set_px(&mut skin, 20, 36, [12, 34, 56, 128]); // jacket overlay
        set_px(&mut skin, 50, 52, [90, 80, 70, 200]); // left sleeve overlay

        let out = convert_legacy_64x32_to_64x64(&skin, 64, 64);
        let alpha_at = |x: usize, y: usize| out[(y * 64 + x) * 4 + 3];
        assert_eq!(alpha_at(8, 8), 255, "base head must be forced opaque");
        assert_eq!(alpha_at(20, 20), 255, "base torso must be forced opaque");
        assert_eq!(alpha_at(20, 52), 255, "base left leg must be forced opaque");
        assert_eq!(alpha_at(20, 36), 128, "jacket overlay alpha preserved");
        assert_eq!(alpha_at(50, 52), 200, "left sleeve overlay alpha preserved");

        // 2. Fully opaque 64x64 MS Paint skin clears solid overlay layers to alpha=0 while
        //    keeping base layers opaque (ImageBufferDownload.java lines 39-47).
        let solid = vec![255u8; 64 * 64 * 4];
        let out_solid = convert_legacy_64x32_to_64x64(&solid, 64, 64);
        let alpha_solid = |x: usize, y: usize| out_solid[(y * 64 + x) * 4 + 3];
        assert_eq!(alpha_solid(8, 8), 255); // base head
        assert_eq!(alpha_solid(20, 20), 255); // base body
        assert_eq!(alpha_solid(20, 52), 255); // base left leg
        assert_eq!(alpha_solid(40, 8), 0); // hat overlay cleared
        assert_eq!(alpha_solid(4, 36), 0); // right pants overlay cleared
        assert_eq!(alpha_solid(20, 36), 0); // jacket overlay cleared
        assert_eq!(alpha_solid(44, 36), 0); // right sleeve overlay cleared
        assert_eq!(alpha_solid(4, 52), 0); // left pants overlay cleared
        assert_eq!(alpha_solid(52, 52), 0); // left sleeve overlay cleared
    }

    #[test]
    fn offline_uuid_v3_skips_mojang_network_fetch_and_retry_ttl_allows_retry() {
        let dir = temp_cache_dir("offline_v3_and_ttl");
        // Offline UUID v3: version nibble (byte 6 >> 4) == 3.
        let offline_v3 = parse_uuid_hex("01234567-89ab-3cde-8f01-23456789abcd").unwrap();
        assert!(is_offline_uuid(offline_v3));

        // Online UUID v4: version nibble == 4.
        let online_v4 = parse_uuid_hex("853c80ef-3c37-49fd-aa49-938b674adae6").unwrap();
        assert!(!is_offline_uuid(online_v4));

        // Even with network_enabled=true, offline UUID v3 must NOT enqueue a Mojang fetch!
        let mut cache = SkinCache::new(&dir);
        assert_eq!(cache.max_concurrent_fetches(), MAX_CONCURRENT_SKIN_FETCHES);
        cache.request_skin(offline_v3);
        assert_eq!(cache.in_flight_count(), 0);
        assert!(cache.worker_pool.is_none());

        // Failure TTL expires cleanly: failed offline request retries after TTL elapses.
        let mut offline_cache = SkinCache::new_offline(&dir);
        offline_cache.set_failure_retry_ttl(Duration::from_millis(10));
        offline_cache.request_skin(online_v4);
        assert!(offline_cache.failed.contains_key(&online_v4));
        // Still within TTL -> recently failed
        assert!(offline_cache.is_recently_failed(online_v4));
        std::thread::sleep(Duration::from_millis(20));
        // Past TTL -> cleared so caller can retry!
        assert!(!offline_cache.is_recently_failed(online_v4));

        // request_from_url loads from disk cache even for offline UUID v3.
        let mut skin_rgba = vec![255u8; 64 * 64 * 4];
        skin_rgba[0..4].copy_from_slice(&[9, 8, 7, 255]);
        let cached_skin = ResolvedPlayerSkin {
            skin_rgba,
            skin_width: 64,
            skin_height: 64,
            is_slim_alex: false,
            cape_rgba: None,
        };
        offline_cache.save_to_cache(offline_v3, &cached_skin).unwrap();
        offline_cache.request_from_url(
            offline_v3,
            "https://textures.minecraft.net/texture/test".to_owned(),
            None,
        );
        let ready = offline_cache.poll_ready();
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].0, offline_v3);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_default_alex_skin_from_client_zip() {
        let jar_path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if !jar_path.exists() {
            return;
        }
        let alex = load_default_alex(jar_path).expect("load default alex.png");
        assert_eq!((alex.width, alex.height), (64, 64));
        assert_eq!(alex.rgba.len(), 64 * 64 * 4);
    }

    #[test]
    fn request_from_url_bypasses_prior_uuid_failure_handles_urlsafe_base64_and_resizes_hd_skins() {
        // 1. URL-safe Base64 ('-' and '_') decodes identically to standard Base64 ('+' and '/').
        let raw = vec![0xFB, 0xFF, 0xFE, 0x3E, 0x3F];
        let std_b64 = encode_base64_for_test(&raw);
        let url_b64 = std_b64.replace('+', "-").replace('/', "_");
        assert_eq!(decode_base64(&url_b64).as_deref(), Some(raw.as_slice()));

        // 2. Prior `ByUuid` failure in `self.failed` must NOT block an explicit `ByUrl` skin request.
        let dir = temp_cache_dir("url_bypass_and_hd");
        let uuid = parse_uuid_hex("853c80ef-3c37-49fd-aa49-938b674adae6").unwrap();
        let mut cache = SkinCache::new_offline(&dir);
        cache.request_skin(uuid);
        assert!(cache.failed.contains_key(&uuid));

        // Now save an HD 128×128 skin PNG on disk; `request_from_url_with_model` must bypass
        // the `ByUuid` failure, load the HD PNG, and resize it down cleanly to 64×64 RGBA!
        let mut hd_rgba = vec![0u8; 128 * 128 * 4];
        for py in 16..32 {
            for px in 16..32 {
                let idx = (py * 128 + px) * 4;
                hd_rgba[idx..idx + 4].copy_from_slice(&[20, 180, 220, 255]);
            }
        }
        let hd_skin = ResolvedPlayerSkin {
            skin_rgba: hd_rgba,
            skin_width: 128,
            skin_height: 128,
            is_slim_alex: true,
            cape_rgba: None,
        };
        cache.save_to_cache(uuid, &hd_skin).expect("save 128x128 HD skin");
        cache.request_from_url_with_model(
            uuid,
            "https://textures.minecraft.net/texture/hd_npc_skin".to_owned(),
            None,
            true,
        );
        let ready = cache.poll_ready();
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].0, uuid);
        assert_eq!((ready[0].1.skin_width, ready[0].1.skin_height), (64, 64));
        assert_eq!(ready[0].1.skin_rgba.len(), 64 * 64 * 4);
        let px_idx = (8 * 64 + 8) * 4;
        assert_eq!(&ready[0].1.skin_rgba[px_idx..px_idx + 4], &[20, 180, 220, 255]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
