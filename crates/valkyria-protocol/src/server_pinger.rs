//! 1-to-1 Vanilla Minecraft 1.8.9 (Protocol 47) Multiplayer Server List Pinger.
//!
//! Direct Rust port of vanilla 1.8.9:
//! - `net.minecraft.client.network.OldServerPinger`
//! - `net.minecraft.network.ServerStatusResponse`
//! - `net.minecraft.client.gui.ServerListEntryNormal`
//! - `net.minecraft.client.multiplayer.ServerAddress`
//!
//! Features:
//! - [`ServerStatusParsed`]: Zero-dependency parser for Protocol 47 Status JSON responses
//!   (`version`, `players`, `sample`, string/object/array JSON MOTDs with `extra` and legacy
//!   `§` formatting codes, and `"data:image/png;base64,"` 64×64 server favicon PNG bytes).
//! - [`AsyncServerPinger`]: Bounded concurrent background worker pool (vanilla default 5 threads
//!   named `"Server Pinger #N"`) that pings server list entries in parallel without blocking the
//!   60+ FPS UI loop, updating a thread-safe [`ServerPingState`] map with generation-based stale
//!   result rejection on refresh/cancel.
//! - Exact vanilla 1.8.9 `icons.png` ping bar selection (including the 100ms ping-ponging
//!   `"Pinging..."` animation staggered by `row_index * 2`) and fallback strings.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{self, Cursor, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Minecraft 1.8.9 protocol version number (`OldServerPinger.java:159`).
pub const PROTOCOL_VERSION_189: i32 = 47;

/// Default Minecraft server port (`ServerAddress.java:49`).
pub const DEFAULT_SERVER_PORT: u16 = 25565;

/// Default concurrent pinger worker count (`ServerListEntryNormal.java:27`).
pub const DEFAULT_MAX_PINGER_WORKERS: usize = 5;

/// Default socket connect/read/write timeout for server list pings.
pub const DEFAULT_PING_TIMEOUT: Duration = Duration::from_secs(5);

/// Exact favicon Data URI prefix validated by `OldServerPinger.java:123`.
pub const FAVICON_DATA_URI_PREFIX: &str = "data:image/png;base64,";

/// Vanilla 1.8.9 server icon required width & height (`ServerListEntryNormal.java:201-202`).
pub const SERVER_ICON_SIZE: u32 = 64;

/// Minecraft legacy formatting code prefix (`§`, U+00A7).
pub const SECTION_SIGN: char = '\u{00A7}';

/// Pending MOTD and ping tooltip (`OldServerPinger.java:55`, `ServerListEntryNormal.java:120`).
pub const MOTD_PINGING: &str = "Pinging...";

/// Fallback MOTD when a server cannot be reached (`OldServerPinger.java:150`, `ServerListEntryNormal.java:65`).
pub const MOTD_CANT_CONNECT: &str = "Can't connect to server";

/// Fallback MOTD when hostname DNS resolution fails (`ServerListEntryNormal.java:62`).
pub const MOTD_CANT_RESOLVE_HOSTNAME: &str = "Can't resolve hostname";

/// Ping icon tooltip when unreachable (`ServerListEntryNormal.java:108`).
pub const TOOLTIP_NO_CONNECTION: &str = "(no connection)";

/// Outdated server flag when `protocol_version < 47`.
pub const TOOLTIP_OUTDATED_SERVER: &str = "Outdated server!";

/// Outdated client flag when `protocol_version > 47`.
pub const TOOLTIP_OUTDATED_CLIENT: &str = "Outdated client!";

/// Vanilla `ServerListEntryNormal.java:90` hover tooltip when `protocol_version < 47`.
pub const VANILLA_TOOLTIP_SERVER_OUT_OF_DATE: &str = "Server out of date!";

/// Vanilla `ServerListEntryNormal.java:90` hover tooltip when `protocol_version > 47`.
pub const VANILLA_TOOLTIP_CLIENT_OUT_OF_DATE: &str = "Client out of date!";

/// Vanilla `icons.png` atlas dimensions and ping sprite geometry (`ServerListEntryNormal.java:125`).
pub const ICONS_ATLAS_SIZE: f32 = 256.0;
pub const PING_ICON_WIDTH: u32 = 10;
pub const PING_ICON_HEIGHT: u32 = 8;
pub const PING_ICON_V_BASE: u32 = 176;

/// Maximum accepted Status packet length (`MessageDeserializer2.java`: 3-byte 21-bit VarInt max).
const MAX_STATUS_PACKET_LEN: i32 = crate::MAX_PACKET_LEN;

/// Maximum JSON nesting depth to guard against malformed/malicious server responses.
const MAX_JSON_DEPTH: usize = 64;

// ============================================================================
// Error Types
// ============================================================================

/// Error returned while pinging a server or parsing a Status JSON payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PingError {
    /// DNS hostname resolution failed (`UnknownHostException` in vanilla).
    UnknownHost(String),
    /// TCP connection, read, or write failed (including timeouts).
    Io(String),
    /// Wire framing or Protocol 47 packet error.
    Protocol(String),
    /// Malformed or unexpected Status JSON response.
    InvalidJson(String),
}

impl PingError {
    /// Maps this error to the vanilla 1.8.9 server list fallback message.
    pub fn fallback_message(&self) -> &'static str {
        match self {
            PingError::UnknownHost(_) => MOTD_CANT_RESOLVE_HOSTNAME,
            PingError::Io(_) | PingError::Protocol(_) | PingError::InvalidJson(_) => {
                MOTD_CANT_CONNECT
            }
        }
    }
}

impl fmt::Display for PingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PingError::UnknownHost(msg) => write!(f, "unknown host: {msg}"),
            PingError::Io(msg) => write!(f, "I/O error: {msg}"),
            PingError::Protocol(msg) => write!(f, "protocol error: {msg}"),
            PingError::InvalidJson(msg) => write!(f, "invalid status JSON: {msg}"),
        }
    }
}

impl std::error::Error for PingError {}

impl From<io::Error> for PingError {
    fn from(err: io::Error) -> Self {
        PingError::Io(err.to_string())
    }
}

// ============================================================================
// 1. ServerStatusParsed
// ============================================================================

/// Parsed Minecraft 1.8.9 (Protocol 47) Server List Ping status response.
///
/// Mirrors `net.minecraft.network.ServerStatusResponse` and the fields populated
/// onto `ServerData` by `OldServerPinger.handleServerInfo` / `handlePong`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerStatusParsed {
    /// Server-advertised version string (e.g. `"1.8.9"`, `"Spigot 1.8.8"`, or `"Old"` if absent).
    pub version_name: String,
    /// Server-advertised protocol version number (47 for Minecraft 1.8.9, 0 if absent).
    pub protocol_version: i32,
    /// `true` iff `protocol_version == 47` (`PROTOCOL_VERSION_189`).
    pub is_protocol_47: bool,
    /// Currently online player count (`players.online`, 0 if omitted).
    pub players_online: i32,
    /// Maximum player slots (`players.max`, 0 if omitted).
    pub players_max: i32,
    /// Sample player names for the player-count hover tooltip (`players.sample[*].name`).
    pub player_sample: Vec<String>,
    /// Raw JSON representation of the `"description"` field (empty string if omitted).
    pub motd_json: String,
    /// Plain-text MOTD with all legacy `§` formatting codes stripped.
    pub motd_plain: String,
    /// Vanilla 1.8.9 `§`-formatted MOTD matching `IChatComponent.getFormattedText()`.
    pub motd_formatted: String,
    /// Decoded PNG bytes from `"favicon"` after stripping `"data:image/png;base64,"`.
    pub favicon_png_bytes: Option<Vec<u8>>,
    /// Measured ping/pong round-trip latency in milliseconds (`-1` if pong did not complete).
    pub ping_ms: i32,
}

impl ServerStatusParsed {
    /// Parses a raw Protocol 47 Status Response JSON string (such as `StatusPing.json` returned
    /// by `valkyria_protocol::ping_server`) together with the measured `ping_ms`.
    pub fn from_status_json(raw_json: &str, ping_ms: i32) -> Result<Self, PingError> {
        let root = parse_json(raw_json)?;
        let entries = match &root.value {
            JsonValue::Object(entries) => entries,
            _ => {
                return Err(PingError::InvalidJson(
                    "status response root must be a JSON object".to_string(),
                ));
            }
        };

        // 1. Version (`OldServerPinger.java:77-83`)
        let (version_name, protocol_version) = match find_field(entries, "version") {
            Some(node) => match &node.value {
                JsonValue::Object(ver_obj) => {
                    let name = find_field(ver_obj, "name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("Old")
                        .to_string();
                    let protocol = find_field(ver_obj, "protocol")
                        .and_then(|n| n.as_i32())
                        .unwrap_or(0);
                    (name, protocol)
                }
                _ => ("Old".to_string(), 0),
            },
            None => ("Old".to_string(), 0),
        };
        let is_protocol_47 = protocol_version == PROTOCOL_VERSION_189;

        // 2. Players (`OldServerPinger.java:85-119`, `ServerStatusResponse.java:115-137`)
        let (players_online, players_max, player_sample) = match find_field(entries, "players") {
            Some(node) => match &node.value {
                JsonValue::Object(pl_obj) => {
                    let online = find_field(pl_obj, "online")
                        .and_then(|n| n.as_i32())
                        .unwrap_or(0);
                    let max = find_field(pl_obj, "max")
                        .and_then(|n| n.as_i32())
                        .unwrap_or(0);
                    let mut sample = Vec::new();
                    if let Some(sample_node) = find_field(pl_obj, "sample")
                        && let JsonValue::Array(items) = &sample_node.value
                    {
                        for item in items {
                            if let JsonValue::Object(entry_obj) = &item.value
                                && let Some(name) =
                                    find_field(entry_obj, "name").and_then(|n| n.as_str())
                            {
                                sample.push(name.to_string());
                            }
                        }
                    }
                    (online, max, sample)
                }
                _ => (0, 0, Vec::new()),
            },
            None => (0, 0, Vec::new()),
        };

        // 3. Description / MOTD (`OldServerPinger.java:71-75`)
        let (motd_json, motd_formatted, motd_plain) = match find_field(entries, "description") {
            Some(desc_node) => {
                let raw_slice = raw_json
                    .get(desc_node.start..desc_node.end)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let mut formatted = String::new();
                extract_chat_formatted(desc_node, &mut formatted);
                let plain = strip_formatting_codes(&formatted);
                (raw_slice, formatted, plain)
            }
            None => (String::new(), String::new(), String::new()),
        };

        // 4. Favicon (`OldServerPinger.java:121-130`)
        let favicon_png_bytes = find_field(entries, "favicon")
            .and_then(|n| n.as_str())
            .and_then(decode_favicon_data_uri);

        Ok(Self {
            version_name,
            protocol_version,
            is_protocol_47,
            players_online,
            players_max,
            player_sample,
            motd_json,
            motd_plain,
            motd_formatted,
            favicon_png_bytes,
            ping_ms,
        })
    }

    /// Returns `true` when the server's protocol is older than 1.8.9 (`< 47`).
    #[inline]
    pub const fn is_outdated_server(&self) -> bool {
        self.protocol_version < PROTOCOL_VERSION_189
    }

    /// Returns `true` when the server's protocol is newer than 1.8.9 (`> 47`).
    #[inline]
    pub const fn is_outdated_client(&self) -> bool {
        self.protocol_version > PROTOCOL_VERSION_189
    }

    /// Returns `"Outdated server!"` if `protocol_version < 47`, `"Outdated client!"` if
    /// `protocol_version > 47`, or `None` when `is_protocol_47` is `true`.
    #[inline]
    pub const fn protocol_mismatch_message(&self) -> Option<&'static str> {
        if self.protocol_version < PROTOCOL_VERSION_189 {
            Some(TOOLTIP_OUTDATED_SERVER)
        } else if self.protocol_version > PROTOCOL_VERSION_189 {
            Some(TOOLTIP_OUTDATED_CLIENT)
        } else {
            None
        }
    }

    /// Returns vanilla `ServerListEntryNormal.java:90`'s exact hover tooltip string:
    /// `"Server out of date!"` (`< 47`), `"Client out of date!"` (`> 47`), or `None` (`== 47`).
    #[inline]
    pub const fn vanilla_version_tooltip(&self) -> Option<&'static str> {
        if self.protocol_version < PROTOCOL_VERSION_189 {
            Some(VANILLA_TOOLTIP_SERVER_OUT_OF_DATE)
        } else if self.protocol_version > PROTOCOL_VERSION_189 {
            Some(VANILLA_TOOLTIP_CLIENT_OUT_OF_DATE)
        } else {
            None
        }
    }

    /// Formats the hover tooltip player list matching `OldServerPinger.java:94-116`.
    ///
    /// Returns `None` when `player_sample` is empty. When `player_sample.len() < players_online`,
    /// appends `"... and N more ..."` on a final line.
    pub fn player_sample_tooltip(&self) -> Option<String> {
        if self.player_sample.is_empty() {
            return None;
        }
        let mut out = String::new();
        for (i, name) in self.player_sample.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(name);
        }
        let sample_len = self.player_sample.len() as i64;
        let online = self.players_online as i64;
        if sample_len < online {
            out.push_str("\n... and ");
            out.push_str(&(online - sample_len).to_string());
            out.push_str(" more ...");
        }
        Some(out)
    }

    /// Returns the formatted top-right population / version string matching
    /// `OldServerPinger.java:86-93` and `ServerListEntryNormal.java:81`:
    /// - Protocol mismatch: `§4<version_name>`
    /// - Protocol 47: `§7<online>§8/§7<max>`
    pub fn population_display(&self) -> String {
        if !self.is_protocol_47 {
            format!("{SECTION_SIGN}4{}", self.version_name)
        } else {
            format!(
                "{SECTION_SIGN}7{}{SECTION_SIGN}8/{SECTION_SIGN}7{}",
                self.players_online, self.players_max
            )
        }
    }

    /// Returns the plain (unformatted) top-right population / version string.
    pub fn population_plain(&self) -> String {
        if !self.is_protocol_47 {
            self.version_name.clone()
        } else {
            format!("{}/{}", self.players_online, self.players_max)
        }
    }

    /// Returns `true` if `favicon_png_bytes` contains a valid PNG header with exact 64×64
    /// dimensions (matching `ServerListEntryNormal.java:201-202`).
    pub fn is_valid_64x64_png_favicon(&self) -> bool {
        self.favicon_png_bytes
            .as_deref()
            .is_some_and(is_png_64x64)
    }
}

// ============================================================================
// 2. Ping Icon Bar Selection (`ServerListEntryNormal.java:84-125`)
// ============================================================================

/// Current ping state for a single entry in the multiplayer server list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerPingState {
    /// Background ping is currently in progress (`"Pinging..."`, animated ping bars).
    Pending,
    /// Server responded with a parsed Protocol 47 Status payload.
    Online(ServerStatusParsed),
    /// Server could not be reached or resolved (stores fallback error string).
    Unreachable(String),
}

impl ServerPingState {
    /// Plain MOTD line matching vanilla 1.8.9 fallback behavior (`"Pinging..."` /
    /// `"Can't connect to server"` / server MOTD).
    pub fn motd_display(&self) -> String {
        match self {
            ServerPingState::Pending => MOTD_PINGING.to_string(),
            ServerPingState::Online(status) => status.motd_plain.clone(),
            ServerPingState::Unreachable(reason) => {
                if reason.is_empty() {
                    MOTD_CANT_CONNECT.to_string()
                } else {
                    reason.clone()
                }
            }
        }
    }

    /// Legacy `§`-formatted MOTD matching `OldServerPinger.java` and `ServerListEntryNormal.java`.
    pub fn motd_formatted_display(&self) -> String {
        match self {
            ServerPingState::Pending => MOTD_PINGING.to_string(),
            ServerPingState::Online(status) => status.motd_formatted.clone(),
            ServerPingState::Unreachable(reason) => {
                let text = if reason.is_empty() {
                    MOTD_CANT_CONNECT
                } else {
                    reason.as_str()
                };
                format!("{SECTION_SIGN}4{text}")
            }
        }
    }

    /// Top-right player count or outdated version string (`ServerListEntryNormal.java:81`).
    pub fn players_display(&self) -> String {
        match self {
            ServerPingState::Pending | ServerPingState::Unreachable(_) => String::new(),
            ServerPingState::Online(status) => status.population_display(),
        }
    }

    /// Plain top-right player count or outdated version string.
    pub fn players_plain_display(&self) -> String {
        match self {
            ServerPingState::Pending | ServerPingState::Unreachable(_) => String::new(),
            ServerPingState::Online(status) => status.population_plain(),
        }
    }

    /// Latency in milliseconds matching vanilla `ServerData.pingToServer` conventions:
    /// - `-2` when `Pending` (`ServerListEntryNormal.java:52`)
    /// - `-1` when `Unreachable` or protocol mismatch (`ServerListEntryNormal.java:61, 64, 89`)
    /// - `>= 0` when online and protocol 47
    pub const fn ping_ms(&self) -> i32 {
        match self {
            ServerPingState::Pending => -2,
            ServerPingState::Unreachable(_) => -1,
            ServerPingState::Online(status) => {
                if !status.is_protocol_47 {
                    -1
                } else {
                    status.ping_ms
                }
            }
        }
    }

    /// Hover tooltip for the player count region (`ServerListEntryNormal.java:91, 111, 143`).
    pub fn player_list_tooltip(&self) -> Option<String> {
        match self {
            ServerPingState::Online(status) => status.player_sample_tooltip(),
            ServerPingState::Pending | ServerPingState::Unreachable(_) => None,
        }
    }
}

/// Exact vanilla 1.8.9 `icons.png` ping bar sprite selection and hover tooltip
/// (`ServerListEntryNormal.java:84-125`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PingIconDisplay {
    /// Pixel X coordinate in `icons.png` (`0` = static bars/X, `10` = animated pinging).
    pub u: u32,
    /// Pixel Y coordinate in `icons.png` (`176 + row_index * 8`).
    pub v: u32,
    /// Sprite pixel width (`10`).
    pub width: u32,
    /// Sprite pixel height (`8`).
    pub height: u32,
    /// Sprite row index (`0..=5`, where `5` is the red X when `u == 0`).
    pub row_index: u8,
    /// Visible green signal bar count (`1..=5` when online, `0` when red X or animated).
    pub bars: u8,
    /// `true` when displaying the animated `"Pinging..."` sprite column (`u == 10`).
    pub is_pinging: bool,
    /// Hover tooltip shown when the cursor is over the ping icon.
    pub tooltip: String,
}

impl PingIconDisplay {
    /// Returns normalized `[u0, v0, u1, v1]` UVs in the 256×256 `icons.png` texture atlas.
    #[inline]
    pub fn uv_normalized(&self) -> [f32; 4] {
        [
            self.u as f32 / ICONS_ATLAS_SIZE,
            self.v as f32 / ICONS_ATLAS_SIZE,
            (self.u + self.width) as f32 / ICONS_ATLAS_SIZE,
            (self.v + self.height) as f32 / ICONS_ATLAS_SIZE,
        ]
    }
}

/// Maps latency in milliseconds to the exact vanilla 1.8.9 `icons.png` row index (`0..=5`)
/// (`ServerListEntryNormal.java:93-105`):
/// - `< 0` -> `5` (Red X / no connection)
/// - `< 150` -> `0` (5 bars)
/// - `< 300` -> `1` (4 bars)
/// - `< 600` -> `2` (3 bars)
/// - `< 1000` -> `3` (2 bars)
/// - `>= 1000` -> `4` (1 bar)
#[cfg(test)]
#[inline]
const fn ping_bar_row_for_ms(ping_ms: i32) -> u8 {
    if ping_ms < 0 {
        5
    } else if ping_ms < 150 {
        0
    } else if ping_ms < 300 {
        1
    } else if ping_ms < 600 {
        2
    } else if ping_ms < 1000 {
        3
    } else {
        4
    }
}

/// Maps latency in milliseconds to signal bar count (`5` best down to `1`, or `0` for no connection).
#[cfg(test)]
#[inline]
const fn ping_bar_count_for_ms(ping_ms: i32) -> u8 {
    let row = ping_bar_row_for_ms(ping_ms);
    if row >= 5 { 0 } else { 5 - row }
}

/// Computes the exact vanilla 1.8.9 animated pinging frame (`0..=4`) for a server row at
/// `system_time_ms` (`ServerListEntryNormal.java:115-118`):
/// `frame = (system_time_ms / 100 + row_index * 2) & 7; if frame > 4 { frame = 8 - frame; }`
#[cfg(test)]
#[inline]
const fn pinging_animation_frame(system_time_ms: u64, row_index: usize) -> u8 {
    let raw = ((system_time_ms / 100)
        .wrapping_add((row_index as u64).wrapping_mul(2))
        & 7) as u8;
    if raw > 4 { 8 - raw } else { raw }
}

/// Selects the exact vanilla 1.8.9 `icons.png` ping icon sprite and hover tooltip for a
/// [`ServerPingState`] (`ServerListEntryNormal.java:84-125`).
#[cfg(test)]
fn select_ping_icon(
    state: &ServerPingState,
    system_time_ms: u64,
    row_index: usize,
) -> PingIconDisplay {
    match state {
        ServerPingState::Pending => {
            let frame = pinging_animation_frame(system_time_ms, row_index);
            PingIconDisplay {
                u: PING_ICON_WIDTH,
                v: PING_ICON_V_BASE + (frame as u32) * PING_ICON_HEIGHT,
                width: PING_ICON_WIDTH,
                height: PING_ICON_HEIGHT,
                row_index: frame,
                bars: 0,
                is_pinging: true,
                tooltip: MOTD_PINGING.to_string(),
            }
        }
        ServerPingState::Unreachable(_) => PingIconDisplay {
            u: 0,
            v: PING_ICON_V_BASE + 5 * PING_ICON_HEIGHT,
            width: PING_ICON_WIDTH,
            height: PING_ICON_HEIGHT,
            row_index: 5,
            bars: 0,
            is_pinging: false,
            tooltip: TOOLTIP_NO_CONNECTION.to_string(),
        },
        ServerPingState::Online(status) => {
            if let Some(mismatch) = status.vanilla_version_tooltip() {
                PingIconDisplay {
                    u: 0,
                    v: PING_ICON_V_BASE + 5 * PING_ICON_HEIGHT,
                    width: PING_ICON_WIDTH,
                    height: PING_ICON_HEIGHT,
                    row_index: 5,
                    bars: 0,
                    is_pinging: false,
                    tooltip: mismatch.to_string(),
                }
            } else if status.ping_ms < 0 {
                PingIconDisplay {
                    u: 0,
                    v: PING_ICON_V_BASE + 5 * PING_ICON_HEIGHT,
                    width: PING_ICON_WIDTH,
                    height: PING_ICON_HEIGHT,
                    row_index: 5,
                    bars: 0,
                    is_pinging: false,
                    tooltip: TOOLTIP_NO_CONNECTION.to_string(),
                }
            } else {
                let row = ping_bar_row_for_ms(status.ping_ms);
                let bars = ping_bar_count_for_ms(status.ping_ms);
                PingIconDisplay {
                    u: 0,
                    v: PING_ICON_V_BASE + (row as u32) * PING_ICON_HEIGHT,
                    width: PING_ICON_WIDTH,
                    height: PING_ICON_HEIGHT,
                    row_index: row,
                    bars,
                    is_pinging: false,
                    tooltip: format!("{}ms", status.ping_ms),
                }
            }
        }
    }
}

// ============================================================================
// 3. Server Address Parsing (`ServerAddress.java`)
// ============================================================================

/// Parses a Minecraft server address string (e.g. `"play.hypixel.net"`, `"127.0.0.1:25565"`,
/// `"[::1]:25566"`, `"[::1]"`) into `(host, port)`, defaulting to port `25565`.
pub fn parse_server_address(addr: &str) -> (String, u16) {
    let trimmed = addr.trim();
    if let Some(rest) = trimmed.strip_prefix('[')
        && let Some(end_bracket) = rest.find(']')
    {
        let host = rest[..end_bracket].trim().to_string();
        let after = rest[end_bracket + 1..].trim();
        let port = after
            .strip_prefix(':')
            .and_then(|p| p.trim().parse::<u16>().ok())
            .filter(|&p| p != 0)
            .unwrap_or(DEFAULT_SERVER_PORT);
        return (host, port);
    }

    let mut parts = trimmed.split(':');
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    let third = parts.next();

    if third.is_some() {
        // Bare IPv6 address without brackets: treat whole string as host on default port.
        return (trimmed.to_string(), DEFAULT_SERVER_PORT);
    }

    let port = second
        .and_then(|p| p.trim().parse::<u16>().ok())
        .filter(|&p| p != 0)
        .unwrap_or(DEFAULT_SERVER_PORT);
    (first.trim().to_string(), port)
}

// ============================================================================
// 4. Protocol 47 TCP Status Ping (`OldServerPinger.java:51-164`)
// ============================================================================

/// Performs a single synchronous Minecraft 1.8.9 (Protocol 47) Server List Ping
/// (`C00Handshake(47, host, port, STATUS)` -> `C00PacketServerQuery` -> `S00PacketServerInfo`
/// -> `C01PacketPing` -> `S01PacketPong`) and parses the JSON response into [`ServerStatusParsed`].
pub fn ping_server_status(
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<ServerStatusParsed, PingError> {
    if host.trim().is_empty() {
        return Err(PingError::UnknownHost("empty hostname".to_string()));
    }

    let (connect_host, connect_port) = crate::srv::resolve_minecraft_srv(host, port);
    let addrs: Vec<_> = (connect_host.as_str(), connect_port)
        .to_socket_addrs()
        .map_err(|e| PingError::UnknownHost(e.to_string()))?
        .collect();
    if addrs.is_empty() {
        return Err(PingError::UnknownHost(format!(
            "no addresses resolved for {connect_host}"
        )));
    }

    let deadline = Instant::now() + timeout.max(Duration::from_secs(1));
    let mut last_err = None;
    let mut stream_opt = None;
    for addr in addrs {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&addr, timeout.min(remaining)) {
            Ok(s) => {
                stream_opt = Some(s);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let mut stream = match stream_opt {
        Some(s) => s,
        None => {
            return Err(PingError::Io(
                last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "connection failed".to_string()),
            ));
        }
    };

    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    // 1. C00Handshake (packet 0x00, protocol = 47, next_state = 1 STATUS)
    let mut handshake = Vec::with_capacity(16 + connect_host.len());
    write_varint(&mut handshake, PROTOCOL_VERSION_189)?;
    write_mc_string(&mut handshake, &connect_host)?;
    handshake.extend_from_slice(&connect_port.to_be_bytes());
    write_varint(&mut handshake, 1)?;
    write_uncompressed_packet(&mut stream, 0x00, &handshake)?;

    // 2. C00PacketServerQuery (packet 0x00, empty payload)
    write_uncompressed_packet(&mut stream, 0x00, &[])?;
    stream.flush()?;

    // 3. S00PacketServerInfo (packet 0x00, VarInt-prefixed JSON string)
    let (status_id, status_payload) = read_uncompressed_packet(&mut stream)?;
    if status_id != 0x00 {
        return Err(PingError::Protocol(format!(
            "expected status response packet 0x00, got 0x{status_id:02x}"
        )));
    }
    let mut cur = Cursor::new(status_payload);
    let raw_json = read_mc_string(&mut cur)?;

    // 4. C01PacketPing -> S01PacketPong (`OldServerPinger.java:132-144`)
    // Match vanilla: if S00 succeeded but the server closes before answering C01,
    // keep the parsed status with ping_ms = -1 rather than discarding the MOTD.
    let ping_token = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0x48_49_4C_41_52_49_4F_55);
    let t0 = Instant::now();
    let ping_ms = match write_uncompressed_packet(&mut stream, 0x01, &ping_token.to_be_bytes())
        .and_then(|()| stream.flush())
    {
        Ok(()) => match read_uncompressed_packet(&mut stream) {
            Ok((0x01, _pong_payload)) => t0.elapsed().as_millis().min(i32::MAX as u128) as i32,
            _ => -1,
        },
        Err(_) => -1,
    };

    ServerStatusParsed::from_status_json(&raw_json, ping_ms)
}

// ============================================================================
// 5. AsyncServerPinger (Non-blocking Concurrent Worker Pool)
// ============================================================================

#[derive(Debug, Clone)]
struct PingJob {
    generation: u64,
    index: usize,
    host: String,
    port: u16,
}

struct WorkerPoolState {
    queue: VecDeque<PingJob>,
    active_jobs: usize,
    active_workers: usize,
}

struct PingerShared {
    states: Mutex<HashMap<usize, ServerPingState>>,
    pool: Mutex<WorkerPoolState>,
    idle_cv: Condvar,
    generation: AtomicU64,
    next_worker_id: AtomicUsize,
    timeout: Duration,
    max_workers: usize,
}

/// RAII guard ensuring `active_workers` is decremented even if a worker exits abnormally.
struct WorkerGuard {
    shared: Arc<PingerShared>,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        let mut pool = lock_unpoisoned(&self.shared.pool);
        pool.active_workers = pool.active_workers.saturating_sub(1);
        if pool.queue.is_empty() && pool.active_jobs == 0 {
            self.shared.idle_cv.notify_all();
        }
    }
}

/// RAII guard ensuring `active_jobs` is decremented and `idle_cv` notified when a job ends.
struct ActiveJobGuard {
    shared: Arc<PingerShared>,
}

impl Drop for ActiveJobGuard {
    fn drop(&mut self) {
        let mut pool = lock_unpoisoned(&self.shared.pool);
        pool.active_jobs = pool.active_jobs.saturating_sub(1);
        if pool.queue.is_empty() && pool.active_jobs == 0 {
            self.shared.idle_cv.notify_all();
        }
    }
}

/// Manages concurrent background worker threads pinging multiplayer server list entries
/// in parallel without ever blocking the UI render loop.
///
/// Mirrors vanilla 1.8.9's 5-thread `"Server Pinger #N"` executor (`ServerListEntryNormal.java:27`)
/// combined with `OldServerPinger`'s lifecycle and cancellation semantics.
#[derive(Clone)]
pub struct AsyncServerPinger {
    shared: Arc<PingerShared>,
}

impl Default for AsyncServerPinger {
    fn default() -> Self {
        Self::new()
    }
}

impl AsyncServerPinger {
    /// Creates a new pinger with vanilla 1.8.9 defaults (5 worker threads, 5s timeout).
    pub fn new() -> Self {
        Self::with_config(DEFAULT_PING_TIMEOUT, DEFAULT_MAX_PINGER_WORKERS)
    }

    /// Creates a new pinger with a custom per-server socket `timeout` and `max_workers`
    /// thread pool bound (clamped to at least 1).
    pub fn with_config(timeout: Duration, max_workers: usize) -> Self {
        Self {
            shared: Arc::new(PingerShared {
                states: Mutex::new(HashMap::new()),
                pool: Mutex::new(WorkerPoolState {
                    queue: VecDeque::new(),
                    active_jobs: 0,
                    active_workers: 0,
                }),
                idle_cv: Condvar::new(),
                generation: AtomicU64::new(0),
                next_worker_id: AtomicUsize::new(1),
                timeout,
                max_workers: max_workers.max(1),
            }),
        }
    }

    /// Starts a fresh parallel ping pass over `entries` (`(index, host, port)`).
    ///
    /// - Immediately returns without blocking the UI thread.
    /// - Cancels any stale queued pings from previous passes via a generation bump.
    /// - Sets every listed `index` to [`ServerPingState::Pending`] immediately.
    /// - Spawns up to `max_workers` background `"Server Pinger #N"` threads to ping all
    ///   entries concurrently.
    pub fn ping_entries<I>(&self, entries: I)
    where
        I: IntoIterator<Item = (usize, String, u16)>,
    {
        let collected: Vec<(usize, String, u16)> = entries.into_iter().collect();
        let generation = self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1;

        {
            let mut states = lock_unpoisoned(&self.shared.states);
            states.clear();
            for &(index, _, _) in &collected {
                states.insert(index, ServerPingState::Pending);
            }
        }

        let to_spawn = {
            let mut pool = lock_unpoisoned(&self.shared.pool);
            pool.queue.clear();
            for (index, host, port) in collected {
                pool.queue.push_back(PingJob {
                    generation,
                    index,
                    host,
                    port,
                });
            }
            let desired = pool.queue.len().min(self.shared.max_workers);
            let spawn_count = desired.saturating_sub(pool.active_workers);
            pool.active_workers += spawn_count;
            spawn_count
        };

        self.spawn_workers(to_spawn);
    }

    /// Enqueues a single `(index, host, port)` entry for background pinging under the current
    /// generation without clearing other entries' states.
    pub fn ping_entry(&self, index: usize, host: impl Into<String>, port: u16) {
        let generation = self.shared.generation.load(Ordering::SeqCst);
        {
            let mut states = lock_unpoisoned(&self.shared.states);
            states.insert(index, ServerPingState::Pending);
        }

        let to_spawn = {
            let mut pool = lock_unpoisoned(&self.shared.pool);
            pool.queue.push_back(PingJob {
                generation,
                index,
                host: host.into(),
                port,
            });
            let desired = pool.queue.len().min(self.shared.max_workers);
            let spawn_count = desired.saturating_sub(pool.active_workers);
            pool.active_workers += spawn_count;
            spawn_count
        };

        self.spawn_workers(to_spawn);
    }

    /// Returns the current [`ServerPingState`] for `index`, or `None` if not tracked.
    pub fn state(&self, index: usize) -> Option<ServerPingState> {
        lock_unpoisoned(&self.shared.states).get(&index).cloned()
    }

    /// Returns a cloned snapshot of the entire thread-safe status map for UI rendering.
    pub fn snapshot(&self) -> HashMap<usize, ServerPingState> {
        lock_unpoisoned(&self.shared.states).clone()
    }

    /// Returns `true` if any tracked entry is still [`ServerPingState::Pending`].
    pub fn is_any_pending(&self) -> bool {
        lock_unpoisoned(&self.shared.states)
            .values()
            .any(|s| matches!(s, ServerPingState::Pending))
    }

    /// Returns the number of tracked entries currently in [`ServerPingState::Pending`].
    pub fn pending_count(&self) -> usize {
        lock_unpoisoned(&self.shared.states)
            .values()
            .filter(|s| matches!(s, ServerPingState::Pending))
            .count()
    }

    /// Cancels all pending/in-flight pings (analogous to `OldServerPinger.clearPendingNetworks`).
    ///
    /// Stale responses from already-running sockets are silently discarded once they finish.
    pub fn cancel_all(&self) {
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        {
            let mut pool = lock_unpoisoned(&self.shared.pool);
            pool.queue.clear();
            if pool.active_jobs == 0 {
                self.shared.idle_cv.notify_all();
            }
        }
        lock_unpoisoned(&self.shared.states).clear();
    }

    /// Blocks the caller until all queued and active pings complete or `max_wait` elapses.
    ///
    /// Intended for tests and clean shutdown (never call on the 60+ FPS UI thread).
    /// Returns `true` if all pings finished before the deadline.
    pub fn wait_all(&self, max_wait: Duration) -> bool {
        let deadline = Instant::now() + max_wait;
        let mut pool = lock_unpoisoned(&self.shared.pool);
        while !pool.queue.is_empty() || pool.active_jobs > 0 {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let (guard, timeout_res) = match self.shared.idle_cv.wait_timeout(pool, remaining) {
                Ok(pair) => pair,
                Err(poisoned) => poisoned.into_inner(),
            };
            pool = guard;
            if timeout_res.timed_out() && (!pool.queue.is_empty() || pool.active_jobs > 0) {
                return false;
            }
        }
        true
    }

    fn spawn_workers(&self, count: usize) {
        for _ in 0..count {
            let shared = Arc::clone(&self.shared);
            let worker_num = shared.next_worker_id.fetch_add(1, Ordering::Relaxed);
            let spawn_res = thread::Builder::new()
                .name(format!("Server Pinger #{worker_num}"))
                .spawn(move || worker_loop(shared));
            if spawn_res.is_err() {
                let mut pool = lock_unpoisoned(&self.shared.pool);
                pool.active_workers = pool.active_workers.saturating_sub(1);
                if pool.queue.is_empty() && pool.active_jobs == 0 {
                    self.shared.idle_cv.notify_all();
                }
            }
        }
    }
}

impl Drop for AsyncServerPinger {
    fn drop(&mut self) {
        // Only invalidate generation when the last handle to the pinger is dropped.
        if Arc::strong_count(&self.shared) == 1 {
            self.shared.generation.fetch_add(1, Ordering::SeqCst);
            lock_unpoisoned(&self.shared.pool).queue.clear();
        }
    }
}

fn worker_loop(shared: Arc<PingerShared>) {
    let _worker_guard = WorkerGuard {
        shared: Arc::clone(&shared),
    };

    loop {
        let job = {
            let mut pool = lock_unpoisoned(&shared.pool);
            match pool.queue.pop_front() {
                Some(job) => {
                    if job.generation != shared.generation.load(Ordering::SeqCst) {
                        continue;
                    }
                    pool.active_jobs += 1;
                    job
                }
                None => break,
            }
        };

        let _job_guard = ActiveJobGuard {
            shared: Arc::clone(&shared),
        };

        let next_state = match ping_server_status(&job.host, job.port, shared.timeout) {
            Ok(parsed) => ServerPingState::Online(parsed),
            Err(err) => ServerPingState::Unreachable(err.fallback_message().to_string()),
        };

        // Write back ONLY if this ping still belongs to the active generation.
        if job.generation == shared.generation.load(Ordering::SeqCst) {
            let mut states = lock_unpoisoned(&shared.states);
            if job.generation == shared.generation.load(Ordering::SeqCst) {
                states.insert(job.index, next_state);
            }
        }
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

// ============================================================================
// 6. Zero-Dependency Base64 & PNG Dimension Validation
// ============================================================================

/// Strips `"data:image/png;base64,"` (`OldServerPinger.java:123`) and Base64-decodes the
/// server icon PNG bytes with zero external dependencies.
///
/// Tolerates ASCII whitespace (`\r`, `\n`, `' '`, `\t`) inside the Base64 body because
/// vanilla 1.8.9 `MinecraftServer` emits MIME-wrapped Base64 with line breaks every 76 chars.
pub fn decode_favicon_data_uri(uri: &str) -> Option<Vec<u8>> {
    let encoded = uri.strip_prefix(FAVICON_DATA_URI_PREFIX)?;
    let decoded = decode_base64(encoded)?;
    if decoded.is_empty() {
        return None;
    }
    Some(decoded)
}

/// Pure-Rust RFC 4648 / RFC 2045 Base64 decoder (ignores ASCII whitespace).
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() / 4) * 3);
    let mut quartet = [0u8; 4];
    let mut q_len = 0usize;
    let mut pad_count = 0usize;
    let mut finished = false;

    for &b in input.as_bytes() {
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            continue;
        }
        if finished {
            return None;
        }

        if b == b'=' {
            if q_len < 2 {
                return None;
            }
            quartet[q_len] = 0;
            q_len += 1;
            pad_count += 1;
            if q_len == 4 {
                emit_base64_quartet(&quartet, pad_count, &mut out)?;
                q_len = 0;
                pad_count = 0;
                finished = true;
            }
            continue;
        }

        if pad_count > 0 {
            return None;
        }

        let val = decode_base64_char(b)?;
        quartet[q_len] = val;
        q_len += 1;
        if q_len == 4 {
            emit_base64_quartet(&quartet, 0, &mut out)?;
            q_len = 0;
        }
    }

    match q_len {
        0 => Some(out),
        1 => None,
        2 => {
            if pad_count > 0 {
                return None;
            }
            out.push((quartet[0] << 2) | (quartet[1] >> 4));
            Some(out)
        }
        3 => {
            if pad_count > 0 {
                return None;
            }
            out.push((quartet[0] << 2) | (quartet[1] >> 4));
            out.push((quartet[1] << 4) | (quartet[2] >> 2));
            Some(out)
        }
        _ => None,
    }
}

#[inline]
fn decode_base64_char(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[inline]
fn emit_base64_quartet(q: &[u8; 4], pad_count: usize, out: &mut Vec<u8>) -> Option<()> {
    match pad_count {
        0 => {
            out.push((q[0] << 2) | (q[1] >> 4));
            out.push((q[1] << 4) | (q[2] >> 2));
            out.push((q[2] << 6) | q[3]);
            Some(())
        }
        1 => {
            out.push((q[0] << 2) | (q[1] >> 4));
            out.push((q[1] << 4) | (q[2] >> 2));
            Some(())
        }
        2 => {
            out.push((q[0] << 2) | (q[1] >> 4));
            Some(())
        }
        _ => None,
    }
}

/// Reads `(width, height)` from a PNG byte slice's signature + `IHDR` chunk, or `None` if
/// `bytes` does not start with a valid PNG `IHDR` header.
fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[0..8] != PNG_SIG {
        return None;
    }
    let ihdr_len = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if ihdr_len < 13 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((width, height))
}

/// Returns `true` iff `bytes` has a valid PNG `IHDR` header with exact 64×64 dimensions
/// (`ServerListEntryNormal.java:201-202`).
fn is_png_64x64(bytes: &[u8]) -> bool {
    png_dimensions(bytes) == Some((SERVER_ICON_SIZE, SERVER_ICON_SIZE))
}

// ============================================================================
// 7. Vanilla 1.8.9 Chat Component / MOTD Formatting & Stripping
// ============================================================================

/// Strips all valid Minecraft 1.8.9 legacy formatting codes (`§[0-9a-fA-Fk-oK-OrR]`) from `input`
/// (`EnumChatFormatting.getTextWithoutFormattingCodes`).
pub fn strip_formatting_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == SECTION_SIGN
            && let Some(&next) = chars.peek()
            && is_legacy_format_code(next)
        {
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

#[inline]
fn is_legacy_format_code(c: char) -> bool {
    matches!(
        c,
        '0'..='9' | 'a'..='f' | 'A'..='F' | 'k'..='o' | 'K'..='O' | 'r' | 'R'
    )
}

fn color_name_to_code(name: &str) -> Option<char> {
    match name.to_ascii_lowercase().as_str() {
        "black" => Some('0'),
        "dark_blue" => Some('1'),
        "dark_green" => Some('2'),
        "dark_aqua" => Some('3'),
        "dark_red" => Some('4'),
        "dark_purple" => Some('5'),
        "gold" => Some('6'),
        "gray" => Some('7'),
        "dark_gray" => Some('8'),
        "blue" => Some('9'),
        "green" => Some('a'),
        "aqua" => Some('b'),
        "red" => Some('c'),
        "light_purple" => Some('d'),
        "yellow" => Some('e'),
        "white" => Some('f'),
        "reset" => Some('r'),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct InheritedChatStyle {
    color: Option<char>,
    bold: Option<bool>,
    italic: Option<bool>,
    underlined: Option<bool>,
    obfuscated: Option<bool>,
    strikethrough: Option<bool>,
}

impl InheritedChatStyle {
    fn merge(self, entries: &[(String, JsonNode)]) -> Self {
        let color = find_field(entries, "color")
            .and_then(|n| n.as_str())
            .and_then(color_name_to_code)
            .or(self.color);
        let bold = find_field(entries, "bold")
            .and_then(|n| n.as_bool())
            .or(self.bold);
        let italic = find_field(entries, "italic")
            .and_then(|n| n.as_bool())
            .or(self.italic);
        let underlined = find_field(entries, "underlined")
            .and_then(|n| n.as_bool())
            .or(self.underlined);
        let obfuscated = find_field(entries, "obfuscated")
            .and_then(|n| n.as_bool())
            .or(self.obfuscated);
        let strikethrough = find_field(entries, "strikethrough")
            .and_then(|n| n.as_bool())
            .or(self.strikethrough);
        Self {
            color,
            bold,
            italic,
            underlined,
            obfuscated,
            strikethrough,
        }
    }

    fn formatting_prefix(self) -> String {
        let mut prefix = String::new();
        if let Some(code) = self.color {
            prefix.push(SECTION_SIGN);
            prefix.push(code);
        }
        if self.bold == Some(true) {
            prefix.push(SECTION_SIGN);
            prefix.push('l');
        }
        if self.italic == Some(true) {
            prefix.push(SECTION_SIGN);
            prefix.push('o');
        }
        if self.underlined == Some(true) {
            prefix.push(SECTION_SIGN);
            prefix.push('n');
        }
        if self.obfuscated == Some(true) {
            prefix.push(SECTION_SIGN);
            prefix.push('k');
        }
        if self.strikethrough == Some(true) {
            prefix.push(SECTION_SIGN);
            prefix.push('m');
        }
        prefix
    }
}

fn push_styled_text(text: &str, style: InheritedChatStyle, out: &mut String) {
    if text.is_empty() {
        return;
    }
    let prefix = style.formatting_prefix();
    out.push_str(&prefix);
    out.push_str(text);
    if !prefix.is_empty() {
        out.push(SECTION_SIGN);
        out.push('r');
    }
}

/// Extracts vanilla 1.8.9 `§`-formatted text from a JSON chat component node
/// (matching `ChatComponentStyle.getFormattedText()` + `ChatStyle.getFormattingCode()`),
/// threading inherited parent color and formatting flags into `extra` children and JSON arrays.
fn extract_chat_formatted(node: &JsonNode, out: &mut String) {
    extract_chat_formatted_with_style(node, InheritedChatStyle::default(), out);
}

fn extract_chat_formatted_with_style(
    node: &JsonNode,
    inherited: InheritedChatStyle,
    out: &mut String,
) {
    match &node.value {
        JsonValue::String(s) => push_styled_text(s, inherited, out),
        JsonValue::Number(n) => push_styled_text(n, inherited, out),
        JsonValue::Bool(b) => push_styled_text(if *b { "true" } else { "false" }, inherited, out),
        JsonValue::Null => {}
        JsonValue::Array(items) => {
            // Vanilla IChatComponent.Serializer.deserialize appends items[1..] as siblings
            // of items[0], so subsequent elements inherit the first element's merged style.
            if let Some((first, rest)) = items.split_first() {
                extract_chat_formatted_with_style(first, inherited, out);
                let sibling_style = match &first.value {
                    JsonValue::Object(entries) => inherited.merge(entries),
                    _ => inherited,
                };
                for item in rest {
                    extract_chat_formatted_with_style(item, sibling_style, out);
                }
            }
        }
        JsonValue::Object(entries) => {
            let style = inherited.merge(entries);

            let own_text = if let Some(text) = find_field(entries, "text").and_then(|n| n.as_str())
            {
                Some(text.to_string())
            } else if let Some(key) = find_field(entries, "translate").and_then(|n| n.as_str()) {
                let with_args: Vec<String> = match find_field(entries, "with") {
                    Some(with_node) => match &with_node.value {
                        JsonValue::Array(arr) => arr
                            .iter()
                            .map(|arg| {
                                let mut s = String::new();
                                extract_chat_formatted_with_style(arg, style, &mut s);
                                s
                            })
                            .collect(),
                        _ => Vec::new(),
                    },
                    None => Vec::new(),
                };
                Some(format_translate(key, &with_args))
            } else {
                None
            };

            if let Some(text) = own_text {
                push_styled_text(&text, style, out);
            }

            if let Some(extra_node) = find_field(entries, "extra")
                && let JsonValue::Array(children) = &extra_node.value
            {
                for child in children {
                    extract_chat_formatted_with_style(child, style, out);
                }
            }
        }
    }
}

fn format_translate(template: &str, args: &[String]) -> String {
    if args.is_empty() {
        return template.to_string();
    }
    let bytes = template.as_bytes();
    let mut out = String::with_capacity(template.len());
    let mut i = 0usize;
    let mut next_arg = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'%' {
                out.push('%');
                i += 2;
                continue;
            }
            if bytes[i + 1] == b's' {
                if let Some(arg) = args.get(next_arg) {
                    out.push_str(arg);
                }
                next_arg += 1;
                i += 2;
                continue;
            }
            // Positional `%1$s`, `%2$s`, ...
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j + 1 < bytes.len() && bytes[j] == b'$' && bytes[j + 1] == b's' {
                if let Ok(pos) = template[i + 1..j].parse::<usize>()
                    && pos >= 1
                    && let Some(arg) = args.get(pos - 1)
                {
                    out.push_str(arg);
                }
                i = j + 2;
                continue;
            }
        }
        if let Some(ch) = template[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

// ============================================================================
// 8. Zero-Dependency Protocol 47 Wire Framing Helpers
// ============================================================================

use crate::write_varint;

fn read_varint<R: Read>(reader: &mut R) -> Result<i32, PingError> {
    crate::read_varint(reader).map_err(|error| match error {
        crate::ProtoError::Io(error) => PingError::from(error),
        crate::ProtoError::VarIntTooLong => PingError::Protocol("varint exceeds 5 bytes".to_owned()),
        other => PingError::Protocol(other.to_string()),
    })
}

fn write_mc_string<W: Write>(w: &mut W, s: &str) -> io::Result<()> {
    write_varint(w, s.len() as i32)?;
    w.write_all(s.as_bytes())
}

fn read_mc_string<R: Read>(r: &mut R) -> Result<String, PingError> {
    let len = read_varint(r)?;
    if !(0..=MAX_STATUS_PACKET_LEN).contains(&len) {
        return Err(PingError::Protocol(format!("invalid string length: {len}")));
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn write_uncompressed_packet<W: Write>(w: &mut W, packet_id: i32, payload: &[u8]) -> io::Result<()> {
    let mut body = Vec::with_capacity(5 + payload.len());
    write_varint(&mut body, packet_id)?;
    body.extend_from_slice(payload);
    if body.len() > MAX_STATUS_PACKET_LEN as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "unable to fit {} into 3-byte varint frame length (max {})",
                body.len(),
                MAX_STATUS_PACKET_LEN
            ),
        ));
    }
    write_varint(w, body.len() as i32)?;
    w.write_all(&body)
}

fn read_uncompressed_packet<R: Read>(r: &mut R) -> Result<(i32, Vec<u8>), PingError> {
    let packet_len = crate::read_frame_length(r).map_err(|e| match e {
        crate::ProtoError::Io(io_err) => PingError::Io(io_err.to_string()),
        other => PingError::Protocol(other.to_string()),
    })?;
    if !(1..=MAX_STATUS_PACKET_LEN).contains(&packet_len) {
        return Err(PingError::Protocol(format!(
            "invalid packet length: {packet_len}"
        )));
    }
    let mut raw = vec![0u8; packet_len as usize];
    r.read_exact(&mut raw)?;
    let mut cur = Cursor::new(&raw);
    let packet_id = read_varint(&mut cur)?;
    let pos = cur.position() as usize;
    Ok((packet_id, raw[pos..].to_vec()))
}

// ============================================================================
// 9. Zero-Dependency RFC 8259 JSON Parser (with Source Spans)
// ============================================================================

#[derive(Debug, Clone)]
struct JsonNode {
    value: JsonValue,
    start: usize,
    end: usize,
}

#[derive(Debug, Clone)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<JsonNode>),
    Object(Vec<(String, JsonNode)>),
}

impl JsonNode {
    fn as_str(&self) -> Option<&str> {
        match &self.value {
            JsonValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self.value {
            JsonValue::Bool(b) => Some(b),
            _ => None,
        }
    }

    fn as_i32(&self) -> Option<i32> {
        match &self.value {
            JsonValue::Number(raw) => raw
                .parse::<i64>()
                .ok()
                .and_then(|v| i32::try_from(v).ok())
                .or_else(|| raw.parse::<f64>().ok().map(|f| f as i32)),
            _ => None,
        }
    }
}

fn find_field<'a>(entries: &'a [(String, JsonNode)], key: &str) -> Option<&'a JsonNode> {
    entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn parse_json(input: &str) -> Result<JsonNode, PingError> {
    let mut parser = JsonParser {
        src: input,
        bytes: input.as_bytes(),
        pos: 0,
    };
    let node = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(PingError::InvalidJson(format!(
            "unexpected trailing characters at byte {}",
            parser.pos
        )));
    }
    Ok(node)
}

struct JsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonNode, PingError> {
        if depth > MAX_JSON_DEPTH {
            return Err(PingError::InvalidJson(
                "JSON nesting depth limit exceeded".to_string(),
            ));
        }
        self.skip_ws();
        let start = self.pos;
        let b = self
            .peek()
            .ok_or_else(|| PingError::InvalidJson("unexpected end of JSON".to_string()))?;

        let value = match b {
            b'{' => self.parse_object(depth + 1)?,
            b'[' => self.parse_array(depth + 1)?,
            b'"' => JsonValue::String(self.parse_string()?),
            b't' => {
                self.expect_literal(b"true")?;
                JsonValue::Bool(true)
            }
            b'f' => {
                self.expect_literal(b"false")?;
                JsonValue::Bool(false)
            }
            b'n' => {
                self.expect_literal(b"null")?;
                JsonValue::Null
            }
            b'-' | b'0'..=b'9' => JsonValue::Number(self.parse_number()?),
            other => {
                return Err(PingError::InvalidJson(format!(
                    "unexpected byte 0x{other:02x} at position {}",
                    self.pos
                )));
            }
        };
        let end = self.pos;
        Ok(JsonNode { value, start, end })
    }

    fn expect_literal(&mut self, lit: &[u8]) -> Result<(), PingError> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(PingError::InvalidJson(format!(
                "expected '{}' at byte {}",
                String::from_utf8_lossy(lit),
                self.pos
            )))
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, PingError> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(PingError::InvalidJson(format!(
                    "expected object key string at byte {}",
                    self.pos
                )));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(PingError::InvalidJson(format!(
                    "expected ':' after key at byte {}",
                    self.pos
                )));
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => {
                    return Err(PingError::InvalidJson(format!(
                        "expected ',' or '}}' in object at byte {}",
                        self.pos
                    )));
                }
            }
        }
        Ok(JsonValue::Object(entries))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, PingError> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            let item = self.parse_value(depth)?;
            items.push(item);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => {
                    return Err(PingError::InvalidJson(format!(
                        "expected ',' or ']' in array at byte {}",
                        self.pos
                    )));
                }
            }
        }
        Ok(JsonValue::Array(items))
    }

    fn parse_string(&mut self) -> Result<String, PingError> {
        self.pos += 1; // opening '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            match b {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    let esc = self.peek().ok_or_else(|| {
                        PingError::InvalidJson("unterminated escape sequence".to_string())
                    })?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code_unit = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code_unit) {
                                // High surrogate — check for matching `\uXXXX` low surrogate.
                                if self.pos + 6 <= self.bytes.len()
                                    && self.bytes[self.pos] == b'\\'
                                    && self.bytes[self.pos + 1] == b'u'
                                {
                                    let saved = self.pos;
                                    self.pos += 2;
                                    if let Ok(low) = self.parse_hex4()
                                        && (0xDC00..=0xDFFF).contains(&low)
                                    {
                                        let combined = 0x10000
                                            + (((code_unit as u32 - 0xD800) << 10)
                                                | (low as u32 - 0xDC00));
                                        out.push(
                                            char::from_u32(combined)
                                                .unwrap_or(char::REPLACEMENT_CHARACTER),
                                        );
                                        continue;
                                    }
                                    self.pos = saved;
                                }
                                out.push(char::REPLACEMENT_CHARACTER);
                            } else if (0xDC00..=0xDFFF).contains(&code_unit) {
                                out.push(char::REPLACEMENT_CHARACTER);
                            } else {
                                out.push(
                                    char::from_u32(code_unit as u32)
                                        .unwrap_or(char::REPLACEMENT_CHARACTER),
                                );
                            }
                        }
                        other => {
                            return Err(PingError::InvalidJson(format!(
                                "invalid escape character 0x{other:02x}"
                            )));
                        }
                    }
                }
                0x00..=0x1F => {
                    return Err(PingError::InvalidJson(format!(
                        "unescaped control character 0x{b:02x} in string"
                    )));
                }
                _ => {
                    let ch = self.src[self.pos..].chars().next().ok_or_else(|| {
                        PingError::InvalidJson("unexpected end of UTF-8 string".to_string())
                    })?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
        Err(PingError::InvalidJson(
            "unterminated JSON string".to_string(),
        ))
    }

    fn parse_hex4(&mut self) -> Result<u16, PingError> {
        if self.pos + 4 > self.bytes.len() {
            return Err(PingError::InvalidJson(
                "incomplete \\uXXXX escape".to_string(),
            ));
        }
        let hex_bytes = &self.bytes[self.pos..self.pos + 4];
        self.pos += 4;
        let hex_str = std::str::from_utf8(hex_bytes)
            .map_err(|_| PingError::InvalidJson("non-ASCII hex escape".to_string()))?;
        u16::from_str_radix(hex_str, 16)
            .map_err(|_| PingError::InvalidJson(format!("invalid hex escape: {hex_str}")))
    }

    fn parse_number(&mut self) -> Result<String, PingError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            _ => {
                return Err(PingError::InvalidJson(format!(
                    "invalid JSON number at byte {start}"
                )));
            }
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !self.peek().is_some_and(|c| c.is_ascii_digit()) {
                return Err(PingError::InvalidJson(format!(
                    "invalid fractional JSON number at byte {start}"
                )));
            }
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.peek().is_some_and(|c| c.is_ascii_digit()) {
                return Err(PingError::InvalidJson(format!(
                    "invalid exponent in JSON number at byte {start}"
                )));
            }
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        Ok(self.src[start..self.pos].to_string())
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Builds a minimal valid PNG byte header (`\x89PNG\r\n\x1a\n` + 13-byte `IHDR` chunk)
    /// with the given `(width, height)` dimensions for favicon verification tests.
    fn make_synthetic_png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(33);
        bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes.extend_from_slice(&13u32.to_be_bytes()); // IHDR length
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        bytes.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]); // placeholder CRC
        bytes
    }

    fn encode_base64(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
            let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(n & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    /// Spawns a real loopback TCP mock Minecraft 1.8.9 Status-Ping server that validates:
    /// 1. `C00Handshake` (protocol 47, next_state == 1)
    /// 2. `C00PacketServerQuery` (0x00, empty)
    /// 3. Replies with `S00PacketServerInfo` containing `response_json`
    /// 4. Receives `C01PacketPing` (0x01, 8-byte token) and echoes it back as `S01PacketPong`
    fn spawn_mock_status_server(
        response_json: String,
        pong_delay: Duration,
    ) -> (u16, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept client");
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .expect("set read timeout");
            stream
                .set_write_timeout(Some(Duration::from_secs(3)))
                .expect("set write timeout");

            // 1. Handshake packet (0x00)
            let (hs_id, hs_payload) = read_uncompressed_packet(&mut stream).expect("read hs");
            assert_eq!(hs_id, 0x00);
            let mut cur = Cursor::new(hs_payload);
            let proto = read_varint(&mut cur).expect("proto");
            let _host = read_mc_string(&mut cur).expect("host");
            let mut port_bytes = [0u8; 2];
            cur.read_exact(&mut port_bytes).expect("port");
            let next_state = read_varint(&mut cur).expect("next_state");
            assert_eq!(proto, PROTOCOL_VERSION_189);
            assert_eq!(next_state, 1);

            // 2. Status Request packet (0x00, empty)
            let (req_id, req_payload) = read_uncompressed_packet(&mut stream).expect("read req");
            assert_eq!(req_id, 0x00);
            assert!(req_payload.is_empty());

            // 3. Status Response packet (0x00, JSON string)
            let mut resp_payload = Vec::new();
            write_mc_string(&mut resp_payload, &response_json).expect("encode json");
            write_uncompressed_packet(&mut stream, 0x00, &resp_payload).expect("send S00");
            stream.flush().expect("flush S00");

            // 4. Ping -> Pong (0x01, echo 8-byte token)
            let (ping_id, ping_payload) =
                read_uncompressed_packet(&mut stream).expect("read C01 ping");
            assert_eq!(ping_id, 0x01);
            assert_eq!(ping_payload.len(), 8);
            if !pong_delay.is_zero() {
                thread::sleep(pong_delay);
            }
            write_uncompressed_packet(&mut stream, 0x01, &ping_payload).expect("send S01 pong");
            stream.flush().expect("flush S01");
        });
        (port, handle)
    }

    #[test]
    fn parse_string_motd_with_legacy_codes_and_sample_players() {
        let json = r#"{
            "version": { "name": "1.8.9", "protocol": 47 },
            "players": {
                "max": 200000,
                "online": 42150,
                "sample": [
                    { "name": "Technoblade", "id": "b876ec32-e396-476b-a115-8438d83c67d4" },
                    { "name": "Steve", "id": "8667ba71-b85a-4004-af54-457a9734eed7" }
                ]
            },
            "description": "\u00a7aHypixel Network \u00a7c[1.8-1.20]\n\u00a7e\u00a7lSKYBLOCK UPDATE"
        }"#;

        let parsed = ServerStatusParsed::from_status_json(json, 34).expect("parse status");
        assert_eq!(parsed.version_name, "1.8.9");
        assert_eq!(parsed.protocol_version, 47);
        assert!(parsed.is_protocol_47);
        assert_eq!(parsed.protocol_mismatch_message(), None);
        assert_eq!(parsed.vanilla_version_tooltip(), None);
        assert_eq!(parsed.players_online, 42150);
        assert_eq!(parsed.players_max, 200000);
        assert_eq!(parsed.player_sample, vec!["Technoblade", "Steve"]);
        assert_eq!(
            parsed.player_sample_tooltip().as_deref(),
            Some("Technoblade\nSteve\n... and 42148 more ...")
        );
        assert_eq!(parsed.motd_plain, "Hypixel Network [1.8-1.20]\nSKYBLOCK UPDATE");
        assert_eq!(
            parsed.motd_formatted,
            "\u{00A7}aHypixel Network \u{00A7}c[1.8-1.20]\n\u{00A7}e\u{00A7}lSKYBLOCK UPDATE"
        );
        assert!(parsed.motd_json.starts_with('"'));
        assert!(parsed.motd_json.ends_with('"'));
        assert_eq!(parsed.population_display(), "\u{00A7}742150\u{00A7}8/\u{00A7}7200000");
        assert_eq!(parsed.ping_ms, 34);
        assert_eq!(parsed.favicon_png_bytes, None);
    }

    #[test]
    fn parse_object_motd_with_nested_extra_and_surrogate_pairs() {
        let json = r#"{
            "version": { "name": "Paper 1.8.9", "protocol": 47 },
            "players": { "max": 100, "online": 3 },
            "description": {
                "text": "Welcome ",
                "color": "gold",
                "bold": true,
                "extra": [
                    { "text": "to ", "color": "gray" },
                    "Project ",
                    {
                        "text": "Valkyria ",
                        "color": "aqua",
                        "extra": [
                            { "text": "\uD83D\uDE00", "color": "yellow" }
                        ]
                    }
                ]
            }
        }"#;

        let parsed = ServerStatusParsed::from_status_json(json, 19).expect("parse object motd");
        assert!(parsed.is_protocol_47);
        assert_eq!(parsed.motd_plain, "Welcome to Project Valkyria \u{1F600}");
        assert!(parsed.motd_formatted.contains("\u{00A7}6\u{00A7}lWelcome "));
        assert!(parsed.motd_formatted.contains("\u{00A7}6\u{00A7}lProject "));
        assert!(parsed.motd_formatted.contains("\u{00A7}b\u{00A7}lValkyria "));
        assert!(parsed.motd_json.starts_with('{'));
        assert!(parsed.motd_json.ends_with('}'));
        assert_eq!(parsed.player_sample_tooltip(), None);
    }

    #[test]
    fn protocol_mismatch_flags_outdated_server_and_outdated_client() {
        let old_server = r#"{
            "version": { "name": "1.7.10", "protocol": 5 },
            "players": { "max": 20, "online": 1 },
            "description": "Old Server"
        }"#;
        let parsed_old = ServerStatusParsed::from_status_json(old_server, 45).expect("old");
        assert!(!parsed_old.is_protocol_47);
        assert!(parsed_old.is_outdated_server());
        assert!(!parsed_old.is_outdated_client());
        assert_eq!(
            parsed_old.protocol_mismatch_message(),
            Some("Outdated server!")
        );
        assert_eq!(
            parsed_old.vanilla_version_tooltip(),
            Some("Server out of date!")
        );
        assert_eq!(parsed_old.population_display(), "\u{00A7}41.7.10");

        let icon_old = select_ping_icon(&ServerPingState::Online(parsed_old), 0, 0);
        assert_eq!(icon_old.u, 0);
        assert_eq!(icon_old.row_index, 5); // Red X
        assert_eq!(icon_old.bars, 0);
        assert_eq!(icon_old.tooltip, "Server out of date!");

        let new_server = r#"{
            "version": { "name": "1.21.4", "protocol": 769 },
            "players": { "max": 500, "online": 120 },
            "description": "Modern Server"
        }"#;
        let parsed_new = ServerStatusParsed::from_status_json(new_server, 22).expect("new");
        assert!(!parsed_new.is_protocol_47);
        assert!(!parsed_new.is_outdated_server());
        assert!(parsed_new.is_outdated_client());
        assert_eq!(
            parsed_new.protocol_mismatch_message(),
            Some("Outdated client!")
        );
        assert_eq!(
            parsed_new.vanilla_version_tooltip(),
            Some("Client out of date!")
        );
        assert_eq!(parsed_new.population_display(), "\u{00A7}41.21.4");

        let icon_new = select_ping_icon(&ServerPingState::Online(parsed_new), 0, 0);
        assert_eq!(icon_new.u, 0);
        assert_eq!(icon_new.row_index, 5); // Red X
        assert_eq!(icon_new.tooltip, "Client out of date!");
    }

    #[test]
    fn base64_favicon_decoding_handles_mime_linebreaks_and_64x64_png_check() {
        let png64 = make_synthetic_png_header(64, 64);
        let b64 = encode_base64(&png64);
        // Inject MIME linebreaks (like vanilla 1.8.9 Netty Base64.encode)
        let wrapped = format!("{}\r\n{}\n{}", &b64[..12], &b64[12..24], &b64[24..]);
        let favicon_uri = format!("{FAVICON_DATA_URI_PREFIX}{wrapped}");

        let json = format!(
            r#"{{
                "version": {{ "name": "1.8.9", "protocol": 47 }},
                "players": {{ "max": 20, "online": 5 }},
                "description": "Icon Server",
                "favicon": "{}"
            }}"#,
            favicon_uri.replace('\r', "\\r").replace('\n', "\\n")
        );

        let parsed = ServerStatusParsed::from_status_json(&json, 12).expect("parse favicon");
        assert_eq!(parsed.favicon_png_bytes.as_deref(), Some(png64.as_slice()));
        assert!(parsed.is_valid_64x64_png_favicon());
        assert_eq!(png_dimensions(&png64), Some((64, 64)));

        // Non-64x64 PNG is detected by `is_png_64x64`
        let png32 = make_synthetic_png_header(32, 32);
        assert!(!is_png_64x64(&png32));
        assert_eq!(png_dimensions(&png32), Some((32, 32)));

        // Wrong prefix or invalid Base64 yields None (matches OldServerPinger.java:123-127)
        assert_eq!(
            decode_favicon_data_uri("data:image/jpeg;base64,AAAA"),
            None
        );
        assert_eq!(
            decode_favicon_data_uri("data:image/png;base64,!!!invalid!!!"),
            None
        );
        assert_eq!(decode_favicon_data_uri("data:image/png;base64,"), None);
    }

    #[test]
    fn vanilla_189_ping_icon_bars_animation_and_fallbacks() {
        // Exact vanilla thresholds (`ServerListEntryNormal.java:93-105`)
        assert_eq!((ping_bar_row_for_ms(-1), ping_bar_count_for_ms(-1)), (5, 0));
        assert_eq!((ping_bar_row_for_ms(0), ping_bar_count_for_ms(0)), (0, 5));
        assert_eq!(
            (ping_bar_row_for_ms(149), ping_bar_count_for_ms(149)),
            (0, 5)
        );
        assert_eq!(
            (ping_bar_row_for_ms(150), ping_bar_count_for_ms(150)),
            (1, 4)
        );
        assert_eq!(
            (ping_bar_row_for_ms(299), ping_bar_count_for_ms(299)),
            (1, 4)
        );
        assert_eq!(
            (ping_bar_row_for_ms(300), ping_bar_count_for_ms(300)),
            (2, 3)
        );
        assert_eq!(
            (ping_bar_row_for_ms(599), ping_bar_count_for_ms(599)),
            (2, 3)
        );
        assert_eq!(
            (ping_bar_row_for_ms(600), ping_bar_count_for_ms(600)),
            (3, 2)
        );
        assert_eq!(
            (ping_bar_row_for_ms(999), ping_bar_count_for_ms(999)),
            (3, 2)
        );
        assert_eq!(
            (ping_bar_row_for_ms(1000), ping_bar_count_for_ms(1000)),
            (4, 1)
        );

        // Ping-ponging animation sequence (`ServerListEntryNormal.java:115-118`)
        let frames: Vec<u8> = (0..8).map(|step| pinging_animation_frame(step * 100, 0)).collect();
        assert_eq!(frames, vec![0, 1, 2, 3, 4, 3, 2, 1]);
        assert_eq!(pinging_animation_frame(0, 1), 2); // staggered by row_index * 2

        // Pending state
        let pending = ServerPingState::Pending;
        assert_eq!(pending.motd_display(), "Pinging...");
        assert_eq!(pending.ping_ms(), -2);
        let p_icon = select_ping_icon(&pending, 300, 0);
        assert!(p_icon.is_pinging);
        assert_eq!(p_icon.u, 10);
        assert_eq!(p_icon.v, 176 + 3 * 8);
        assert_eq!(p_icon.tooltip, "Pinging...");

        // Unreachable state
        let unreach = ServerPingState::Unreachable(MOTD_CANT_CONNECT.to_string());
        assert_eq!(unreach.motd_display(), "Can't connect to server");
        assert_eq!(
            unreach.motd_formatted_display(),
            "\u{00A7}4Can't connect to server"
        );
        assert_eq!(unreach.ping_ms(), -1);
        let u_icon = select_ping_icon(&unreach, 0, 0);
        assert!(!u_icon.is_pinging);
        assert_eq!(u_icon.u, 0);
        assert_eq!(u_icon.v, 176 + 5 * 8);
        assert_eq!(u_icon.tooltip, "(no connection)");
    }

    #[test]
    fn parse_server_address_variants() {
        assert_eq!(
            parse_server_address("play.hypixel.net"),
            ("play.hypixel.net".to_string(), 25565)
        );
        assert_eq!(
            parse_server_address("127.0.0.1:25566"),
            ("127.0.0.1".to_string(), 25566)
        );
        assert_eq!(
            parse_server_address("[::1]:25570"),
            ("::1".to_string(), 25570)
        );
        assert_eq!(parse_server_address("[::1]"), ("::1".to_string(), 25565));
    }

    #[test]
    fn live_loopback_tcp_mock_status_ping_roundtrip_and_async_pinger() {
        let png64 = make_synthetic_png_header(64, 64);
        let favicon = format!("{FAVICON_DATA_URI_PREFIX}{}", encode_base64(&png64));

        let json_online = format!(
            r#"{{
                "version": {{ "name": "Valkyria 1.8.9", "protocol": 47 }},
                "players": {{
                    "max": 64,
                    "online": 12,
                    "sample": [
                        {{ "name": "Alice", "id": "00000000-0000-0000-0000-000000000001" }},
                        {{ "name": "Bob", "id": "00000000-0000-0000-0000-000000000002" }}
                    ]
                }},
                "description": {{
                    "text": "",
                    "extra": [
                        {{ "text": "Project ", "color": "green", "bold": true }},
                        {{ "text": "Valkyria Live", "color": "yellow" }}
                    ]
                }},
                "favicon": "{favicon}"
            }}"#
        );

        let json_outdated = r#"{
            "version": { "name": "1.20.4", "protocol": 765 },
            "players": { "max": 100, "online": 40 },
            "description": "\u00a7cModern Only"
        }"#
        .to_string();

        let (port_online, h1) =
            spawn_mock_status_server(json_online, Duration::from_millis(10));
        let (port_outdated, h2) =
            spawn_mock_status_server(json_outdated, Duration::from_millis(0));

        // Find a guaranteed-closed loopback port by binding and immediately dropping a listener.
        let closed_port = {
            let l = TcpListener::bind("127.0.0.1:0").expect("bind temp");
            l.local_addr().expect("addr").port()
        };

        let pinger = AsyncServerPinger::with_config(Duration::from_millis(1500), 4);
        pinger.ping_entries(vec![
            (0, "127.0.0.1".to_string(), port_online),
            (1, "127.0.0.1".to_string(), port_outdated),
            (2, "127.0.0.1".to_string(), closed_port),
        ]);

        // Wait for all concurrent background workers to complete.
        assert!(
            pinger.wait_all(Duration::from_secs(5)),
            "background pinger workers timed out"
        );
        assert!(!pinger.is_any_pending());
        assert_eq!(pinger.pending_count(), 0);

        h1.join().expect("mock server 1 joined");
        h2.join().expect("mock server 2 joined");

        let snap = pinger.snapshot();
        assert_eq!(snap.len(), 3);

        // Entry 0: Online Protocol 47 server with favicon + sample players + measured RTT
        match snap.get(&0).expect("entry 0") {
            ServerPingState::Online(status) => {
                assert_eq!(status.version_name, "Valkyria 1.8.9");
                assert_eq!(status.protocol_version, 47);
                assert!(status.is_protocol_47);
                assert_eq!(status.players_online, 12);
                assert_eq!(status.players_max, 64);
                assert_eq!(status.player_sample, vec!["Alice", "Bob"]);
                assert_eq!(
                    status.player_sample_tooltip().as_deref(),
                    Some("Alice\nBob\n... and 10 more ...")
                );
                assert_eq!(status.motd_plain, "Project Valkyria Live");
                assert_eq!(status.favicon_png_bytes.as_deref(), Some(png64.as_slice()));
                assert!(status.is_valid_64x64_png_favicon());
                assert!(status.ping_ms >= 0);

                let icon = select_ping_icon(&ServerPingState::Online(status.clone()), 0, 0);
                assert_eq!(icon.u, 0);
                assert_eq!(icon.bars, 5);
                assert_eq!(icon.tooltip, format!("{}ms", status.ping_ms));
            }
            other => panic!("expected entry 0 Online, got {other:?}"),
        }

        // Entry 1: Online but Protocol 765 -> flagged "Outdated client!"
        match snap.get(&1).expect("entry 1") {
            ServerPingState::Online(status) => {
                assert_eq!(status.version_name, "1.20.4");
                assert_eq!(status.protocol_version, 765);
                assert!(!status.is_protocol_47);
                assert_eq!(
                    status.protocol_mismatch_message(),
                    Some("Outdated client!")
                );
                assert_eq!(status.motd_plain, "Modern Only");
            }
            other => panic!("expected entry 1 Online, got {other:?}"),
        }

        // Entry 2: Closed port -> Unreachable("Can't connect to server")
        match snap.get(&2).expect("entry 2") {
            ServerPingState::Unreachable(msg) => {
                assert_eq!(msg, MOTD_CANT_CONNECT);
            }
            other => panic!("expected entry 2 Unreachable, got {other:?}"),
        }

        // Verify cancel_all clears state cleanly
        pinger.cancel_all();
        assert!(pinger.snapshot().is_empty());
    }

    #[test]
    fn parse_minimal_json_array_motd_and_translate_with() {
        // Missing optional fields match OldServerPinger.java:74-83 fallbacks
        let empty_obj = ServerStatusParsed::from_status_json("{}", -1).expect("parse empty");
        assert_eq!(empty_obj.version_name, "Old");
        assert_eq!(empty_obj.protocol_version, 0);
        assert!(!empty_obj.is_protocol_47);
        assert_eq!(
            empty_obj.protocol_mismatch_message(),
            Some("Outdated server!")
        );
        assert_eq!(empty_obj.motd_plain, "");
        assert_eq!(empty_obj.motd_json, "");
        assert_eq!(empty_obj.players_online, 0);
        assert_eq!(empty_obj.players_max, 0);

        // JSON array root MOTD + translate/with substitution
        let complex = r#"{
            "version": { "name": "1.8.9", "protocol": 47 },
            "players": { "max": 10, "online": 2 },
            "description": [
                { "translate": "Hello %s from %2$s (100%%)!", "with": ["Player", "1.8.9"] },
                { "text": " Ready", "color": "green" }
            ]
        }"#;
        let parsed = ServerStatusParsed::from_status_json(complex, 50).expect("parse complex");
        assert_eq!(parsed.motd_plain, "Hello Player from 1.8.9 (100%)! Ready");
        assert!(parsed.motd_json.starts_with('['));

        // Malformed JSON returns PingError::InvalidJson
        assert!(matches!(
            ServerStatusParsed::from_status_json("{not valid", 0),
            Err(PingError::InvalidJson(_))
        ));
    }

    #[test]
    fn async_pinger_discards_stale_generation_results_on_refresh() {
        let slow_json = r#"{
            "version": { "name": "1.8.9", "protocol": 47 },
            "players": { "max": 10, "online": 1 },
            "description": "Stale Pass 1"
        }"#
        .to_string();
        let fast_json = r#"{
            "version": { "name": "1.8.9", "protocol": 47 },
            "players": { "max": 10, "online": 9 },
            "description": "Fresh Pass 2"
        }"#
        .to_string();

        let (slow_port, h_slow) = spawn_mock_status_server(slow_json, Duration::from_millis(200));
        let (fast_port, h_fast) = spawn_mock_status_server(fast_json, Duration::from_millis(0));

        let pinger = AsyncServerPinger::with_config(Duration::from_secs(2), 4);
        // Pass 1 starts pinging the slow server on index 0
        pinger.ping_entries(vec![(0, "127.0.0.1".to_string(), slow_port)]);
        thread::sleep(Duration::from_millis(30));

        // Pass 2 refreshes index 0 to the fast server BEFORE pass 1's pong returns
        pinger.ping_entries(vec![(0, "127.0.0.1".to_string(), fast_port)]);

        assert!(pinger.wait_all(Duration::from_secs(5)));
        h_slow.join().expect("slow server joined");
        h_fast.join().expect("fast server joined");

        match pinger.state(0).expect("state 0") {
            ServerPingState::Online(status) => {
                assert_eq!(status.motd_plain, "Fresh Pass 2");
                assert_eq!(status.players_online, 9);
            }
            other => panic!("expected Fresh Pass 2 Online, got {other:?}"),
        }
    }
}
