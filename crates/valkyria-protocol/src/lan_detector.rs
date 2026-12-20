//! Authentic Vanilla Minecraft 1.8.9 LAN World Auto-Discovery (`LanServerDetector`).
//!
//! Direct Rust port of vanilla 1.8.9:
//! - `net.minecraft.client.network.LanServerDetector`
//! - `net.minecraft.client.multiplayer.ThreadLanServerPing`
//!
//! Vanilla Minecraft LAN worlds broadcast UDP multicast datagrams every 1.5 seconds to
//! `224.0.2.60:4445` with payload:
//!
//! ```text
//! [MOTD]<motd>[/MOTD][AD]<port>[/AD]
//! ```
//!
//! [`LanServerDetector`] listens on `0.0.0.0:4445`, joins the IPv4 multicast group `224.0.2.60`,
//! parses incoming announcements with [`parse_lan_ping_packet`], and tracks active LAN servers in
//! a thread-safe [`LanServerList`] with automatic deduplication and stale-entry expiration.

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Vanilla 1.8.9 LAN broadcast IPv4 multicast group (`LanServerDetector.java:94`).
pub const LAN_MULTICAST_ADDR: &str = "224.0.2.60";

/// Vanilla 1.8.9 LAN broadcast UDP port (`LanServerDetector.java:93`).
pub const LAN_MULTICAST_PORT: u16 = 4445;

/// Seconds before an unrefreshed LAN server entry is evicted from the active list.
pub const LAN_ENTRY_TIMEOUT_SECS: u64 = 5;

/// Socket read timeout for the background listener so [`LanServerDetector::stop`] / [`Drop`]
/// shuts down promptly without hanging.
const LISTENER_READ_TIMEOUT: Duration = Duration::from_millis(250);

/// Maximum UDP datagram buffer size matching vanilla `LanServerDetector.java:101` (`new byte[1024]`).
const LAN_PACKET_BUF_SIZE: usize = 1024;

/// Monotonic thread counter matching vanilla `LanServerDetector.field_148551_a`.
static DETECTOR_THREAD_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Extract the MOTD from a vanilla 1.8.9 LAN ping payload
/// (`ThreadLanServerPing.getMotdFromPingResponse`).
///
/// Returns `"missing no"` when `[MOTD]` or a subsequent `[/MOTD]` tag is absent, matching vanilla
/// `ThreadLanServerPing.java:59-67`.
pub fn get_motd_from_ping_response(payload: &str) -> &str {
    const OPEN_MOTD: &str = "[MOTD]";
    const CLOSE_MOTD: &str = "[/MOTD]";

    let Some(start) = payload.find(OPEN_MOTD) else {
        return "missing no";
    };
    let after_open = start + OPEN_MOTD.len();
    let Some(rel_end) = payload[after_open..].find(CLOSE_MOTD) else {
        return "missing no";
    };
    &payload[after_open..after_open + rel_end]
}

/// Extract the raw address/port field from a vanilla 1.8.9 LAN ping payload
/// (`ThreadLanServerPing.getAdFromPingResponse`).
///
/// Mirrors vanilla `ThreadLanServerPing.java:69-87`, including rejecting payloads containing a
/// duplicate `[/MOTD]` tag to prevent MOTD tag-injection spoofing.
pub fn get_ad_from_ping_response(payload: &str) -> Option<&str> {
    const CLOSE_MOTD: &str = "[/MOTD]";
    const OPEN_AD: &str = "[AD]";
    const CLOSE_AD: &str = "[/AD]";

    let motd_end = payload.find(CLOSE_MOTD)?;
    let after_motd_end = motd_end + CLOSE_MOTD.len();

    // Vanilla rejects duplicate `[/MOTD]` tags after the first one.
    if payload[after_motd_end..].contains(CLOSE_MOTD) {
        return None;
    }

    let rel_ad_start = payload[after_motd_end..].find(OPEN_AD)?;
    let after_ad_open = after_motd_end + rel_ad_start + OPEN_AD.len();
    let rel_ad_end = payload[after_ad_open..].find(CLOSE_AD)?;
    Some(&payload[after_ad_open..after_ad_open + rel_ad_end])
}

/// Parse a vanilla 1.8.9 LAN broadcast ping packet (`[MOTD]<motd>[/MOTD][AD]<port_or_host:port>[/AD]`).
///
/// Uses exact vanilla `ThreadLanServerPing.getMotdFromPingResponse` and
/// `ThreadLanServerPing.getAdFromPingResponse` semantics, then parses the port from either a bare
/// port (`"51234"`) or a `host:port` / `[ipv6]:port` string.
pub fn parse_lan_ping_packet(payload: &str) -> Option<(String, u16)> {
    let ad = get_ad_from_ping_response(payload)?;
    let port = parse_ad_port(ad)?;
    let motd = get_motd_from_ping_response(payload).to_owned();
    Some((motd, port))
}

fn parse_ad_port(ad: &str) -> Option<u16> {
    let trimmed = ad.trim();
    if trimmed.is_empty() {
        return None;
    }

    let port_str = match trimmed.rsplit_once(':') {
        Some((_, port)) => {
            // Reject bare unbracketed IPv6 addresses like "fe80::1" that have no port suffix.
            if trimmed.matches(':').count() > 1 && !trimmed.starts_with('[') {
                return None;
            }
            port
        }
        None => trimmed,
    };

    let port = port_str.parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }
    Some(port)
}

/// Format a vanilla 1.8.9 LAN broadcast ping packet (`ThreadLanServerPing.getPingResponse`).
#[cfg(test)]
fn format_lan_ping_packet(motd: &str, port: u16) -> String {
    format!("[MOTD]{motd}[/MOTD][AD]{port}[/AD]")
}

/// A discovered LAN world entry (`LanServerDetector.LanServer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanServerEntry {
    pub motd: String,
    pub host: String,
    pub port: u16,
}

impl LanServerEntry {
    /// Returns the connectable `host:port` string for this LAN server.
    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[derive(Clone, Debug)]
struct TimedLanEntry {
    motd: String,
    last_seen: Instant,
}

/// Thread-safe registry of discovered LAN servers (`LanServerDetector.LanServerList`).
///
/// Deduplicates entries by `(host, port)`, updating the MOTD and last-seen timestamp on every
/// heartbeat, and evicts entries older than [`LAN_ENTRY_TIMEOUT_SECS`].
#[derive(Clone, Debug)]
pub struct LanServerList {
    entries: Arc<Mutex<HashMap<(String, u16), TimedLanEntry>>>,
    timeout: Duration,
}

impl Default for LanServerList {
    fn default() -> Self {
        Self::new()
    }
}

impl LanServerList {
    /// Create a new empty LAN server list using [`LAN_ENTRY_TIMEOUT_SECS`].
    pub fn new() -> Self {
        Self {
            entries: Arc::new(Mutex::new(HashMap::new())),
            timeout: Duration::from_secs(LAN_ENTRY_TIMEOUT_SECS),
        }
    }

    /// Insert a newly discovered LAN server or refresh an existing `(host, port)` entry's MOTD and
    /// timestamp.
    pub fn add_or_update(&self, motd: String, host: String, port: u16) {
        self.add_or_update_at(motd, host, port, Instant::now());
    }

    fn add_or_update_at(&self, motd: String, host: String, port: u16, now: Instant) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(
            (host, port),
            TimedLanEntry {
                motd,
                last_seen: now,
            },
        );
    }

    /// Prune entries older than [`LAN_ENTRY_TIMEOUT_SECS`] and return the active LAN servers
    /// sorted deterministically by `(host, port)`.
    pub fn snapshot(&self) -> Vec<LanServerEntry> {
        self.snapshot_at(Instant::now())
    }

    fn snapshot_at(&self, now: Instant) -> Vec<LanServerEntry> {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, record| now.saturating_duration_since(record.last_seen) <= self.timeout);

        let mut list: Vec<LanServerEntry> = guard
            .iter()
            .map(|((host, port), record)| LanServerEntry {
                motd: record.motd.clone(),
                host: host.clone(),
                port: *port,
            })
            .collect();
        list.sort_by(|a, b| a.host.cmp(&b.host).then_with(|| a.port.cmp(&b.port)));
        list
    }

    /// Remove all discovered LAN server entries.
    pub fn clear(&self) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.clear();
    }
}

/// Bind an IPv4 UDP socket with `SO_REUSEADDR` enabled prior to `bind()`, matching Java's
/// `new MulticastSocket(4445)` (`LanServerDetector.java:93`) so multiple LAN detectors on the
/// same host can coexist on port 4445.
fn bind_reusable_udp(addr: Ipv4Addr, port: u16) -> io::Result<UdpSocket> {
    #[cfg(windows)]
    {
        use std::os::windows::io::{FromRawSocket, RawSocket};

        const AF_INET: i32 = 2;
        const SOCK_DGRAM: i32 = 2;
        const IPPROTO_UDP: i32 = 17;
        const SOL_SOCKET: i32 = 0xFFFF;
        const SO_REUSEADDR: i32 = 0x0004;
        const INVALID_SOCKET: usize = !0usize;
        const SOCKET_ERROR: i32 = -1;

        #[repr(C)]
        struct SockAddrIn {
            sin_family: u16,
            sin_port: u16,
            sin_addr: u32,
            sin_zero: [u8; 8],
        }

        #[link(name = "ws2_32")]
        unsafe extern "system" {
            fn socket(af: i32, sock_type: i32, protocol: i32) -> usize;
            fn setsockopt(
                s: usize,
                level: i32,
                optname: i32,
                optval: *const u8,
                optlen: i32,
            ) -> i32;
            fn bind(s: usize, name: *const SockAddrIn, namelen: i32) -> i32;
            fn closesocket(s: usize) -> i32;
            fn WSAGetLastError() -> i32;
        }

        // Ensure Rust std's Winsock runtime (`WSAStartup`) is initialized before raw ws2_32 calls.
        let _ = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0));

        // SAFETY: Standard Winsock2 UDP socket creation, SO_REUSEADDR configuration, and bind.
        unsafe {
            let raw = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
            if raw == INVALID_SOCKET {
                return Err(io::Error::from_raw_os_error(WSAGetLastError()));
            }

            let reuse: i32 = 1;
            if setsockopt(
                raw,
                SOL_SOCKET,
                SO_REUSEADDR,
                (&reuse as *const i32).cast::<u8>(),
                std::mem::size_of::<i32>() as i32,
            ) == SOCKET_ERROR
            {
                let err = WSAGetLastError();
                closesocket(raw);
                return Err(io::Error::from_raw_os_error(err));
            }

            let sin = SockAddrIn {
                sin_family: AF_INET as u16,
                sin_port: port.to_be(),
                sin_addr: u32::from_ne_bytes(addr.octets()),
                sin_zero: [0u8; 8],
            };
            if bind(
                raw,
                &sin as *const SockAddrIn,
                std::mem::size_of::<SockAddrIn>() as i32,
            ) == SOCKET_ERROR
            {
                let err = WSAGetLastError();
                closesocket(raw);
                return Err(io::Error::from_raw_os_error(err));
            }

            Ok(UdpSocket::from_raw_socket(raw as RawSocket))
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::io::FromRawFd;

        const AF_INET: i32 = 2;
        const SOCK_DGRAM: i32 = 2;
        const IPPROTO_UDP: i32 = 17;

        #[cfg(target_os = "linux")]
        const SOL_SOCKET: i32 = 1;
        #[cfg(target_os = "linux")]
        const SO_REUSEADDR: i32 = 2;
        #[cfg(not(target_os = "linux"))]
        const SOL_SOCKET: i32 = 0xFFFF;
        #[cfg(not(target_os = "linux"))]
        const SO_REUSEADDR: i32 = 0x0004;

        #[cfg(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly"
        ))]
        #[repr(C)]
        struct SockAddrIn {
            sin_len: u8,
            sin_family: u8,
            sin_port: u16,
            sin_addr: u32,
            sin_zero: [u8; 8],
        }

        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly"
        )))]
        #[repr(C)]
        struct SockAddrIn {
            sin_family: u16,
            sin_port: u16,
            sin_addr: u32,
            sin_zero: [u8; 8],
        }

        unsafe extern "C" {
            fn socket(domain: i32, sock_type: i32, protocol: i32) -> i32;
            fn setsockopt(
                fd: i32,
                level: i32,
                optname: i32,
                optval: *const u8,
                optlen: u32,
            ) -> i32;
            fn bind(fd: i32, addr: *const SockAddrIn, addrlen: u32) -> i32;
            fn close(fd: i32) -> i32;
        }

        // SAFETY: Standard POSIX UDP socket creation, SO_REUSEADDR configuration, and bind.
        unsafe {
            let fd = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }

            let reuse: i32 = 1;
            if setsockopt(
                fd,
                SOL_SOCKET,
                SO_REUSEADDR,
                (&reuse as *const i32).cast::<u8>(),
                std::mem::size_of::<i32>() as u32,
            ) < 0
            {
                let err = io::Error::last_os_error();
                close(fd);
                return Err(err);
            }

            #[cfg(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "freebsd",
                target_os = "netbsd",
                target_os = "openbsd",
                target_os = "dragonfly"
            ))]
            let sin = SockAddrIn {
                sin_len: std::mem::size_of::<SockAddrIn>() as u8,
                sin_family: AF_INET as u8,
                sin_port: port.to_be(),
                sin_addr: u32::from_ne_bytes(addr.octets()),
                sin_zero: [0u8; 8],
            };
            #[cfg(not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "freebsd",
                target_os = "netbsd",
                target_os = "openbsd",
                target_os = "dragonfly"
            )))]
            let sin = SockAddrIn {
                sin_family: AF_INET as u16,
                sin_port: port.to_be(),
                sin_addr: u32::from_ne_bytes(addr.octets()),
                sin_zero: [0u8; 8],
            };

            if bind(
                fd,
                &sin as *const SockAddrIn,
                std::mem::size_of::<SockAddrIn>() as u32,
            ) < 0
            {
                let err = io::Error::last_os_error();
                close(fd);
                return Err(err);
            }

            Ok(UdpSocket::from_raw_fd(fd))
        }
    }

    #[cfg(not(any(windows, unix)))]
    {
        UdpSocket::bind((addr, port))
    }
}

/// Background UDP multicast listener for vanilla 1.8.9 LAN world discovery
/// (`LanServerDetector.ThreadLanServerFind`).
///
/// Binds `0.0.0.0:4445` and joins `224.0.2.60`. If binding or multicast join fails (for example,
/// port 4445 is already bound or unavailable in a restricted environment), the detector enters a
/// non-fatal dormant state instead of panicking.
pub struct LanServerDetector {
    list: LanServerList,
    stop_flag: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LanServerDetector {
    /// Start the background LAN discovery listener on `0.0.0.0:4445` joined to `224.0.2.60`.
    ///
    /// Falls back gracefully to dormant mode if the socket cannot be bound or configured.
    pub fn start() -> Self {
        let list = LanServerList::new();
        let stop_flag = Arc::new(AtomicBool::new(false));

        let Ok(multicast_addr) = LAN_MULTICAST_ADDR.parse::<Ipv4Addr>() else {
            return Self {
                list,
                stop_flag,
                thread: None,
            };
        };

        let Ok(socket) = bind_reusable_udp(Ipv4Addr::UNSPECIFIED, LAN_MULTICAST_PORT) else {
            return Self {
                list,
                stop_flag,
                thread: None,
            };
        };

        if socket
            .join_multicast_v4(&multicast_addr, &Ipv4Addr::UNSPECIFIED)
            .is_err()
        {
            return Self {
                list,
                stop_flag,
                thread: None,
            };
        }

        Self::spawn_with_socket(socket, Some(multicast_addr), list, stop_flag)
    }

    fn spawn_with_socket(
        socket: UdpSocket,
        multicast_addr: Option<Ipv4Addr>,
        list: LanServerList,
        stop_flag: Arc<AtomicBool>,
    ) -> Self {
        if socket.set_read_timeout(Some(LISTENER_READ_TIMEOUT)).is_err() {
            if let Some(group) = multicast_addr {
                let _ = socket.leave_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED);
            }
            return Self {
                list,
                stop_flag,
                thread: None,
            };
        }

        let thread_num = DETECTOR_THREAD_COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
        let thread_list = list.clone();
        let thread_stop = Arc::clone(&stop_flag);

        let handle = thread::Builder::new()
            .name(format!("LanServerDetector #{thread_num}"))
            .spawn(move || {
                let mut buf = [0u8; LAN_PACKET_BUF_SIZE];
                while !thread_stop.load(Ordering::Acquire) {
                    match socket.recv_from(&mut buf) {
                        Ok((len, src_addr)) => {
                            let payload = String::from_utf8_lossy(&buf[..len]);
                            if let Some((motd, port)) = parse_lan_ping_packet(&payload) {
                                thread_list.add_or_update(motd, src_addr.ip().to_string(), port);
                            }
                        }
                        Err(err)
                            if matches!(
                                err.kind(),
                                io::ErrorKind::WouldBlock
                                    | io::ErrorKind::TimedOut
                                    | io::ErrorKind::Interrupted
                                    | io::ErrorKind::ConnectionReset
                            ) =>
                        {
                            continue;
                        }
                        Err(_) => break,
                    }
                }

                if let Some(group) = multicast_addr {
                    let _ = socket.leave_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED);
                }
            })
            .ok();

        Self {
            list,
            stop_flag,
            thread: handle,
        }
    }

    /// Return a sorted snapshot of currently active discovered LAN servers.
    pub fn servers(&self) -> Vec<LanServerEntry> {
        self.list.snapshot()
    }

    /// Signal the background listener thread to exit and wait for it to finish cleanly.
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LanServerDetector {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_parse_roundtrip() {
        let motd = "Steve - Survival World";
        let port = 51234;
        let packet = format_lan_ping_packet(motd, port);
        assert_eq!(packet, "[MOTD]Steve - Survival World[/MOTD][AD]51234[/AD]");
        assert_eq!(
            parse_lan_ping_packet(&packet),
            Some((motd.to_string(), port))
        );
    }

    #[test]
    fn parse_valid_packets_including_empty_motd_and_formatting_codes() {
        assert_eq!(
            parse_lan_ping_packet("[MOTD][/MOTD][AD]25565[/AD]"),
            Some((String::new(), 25565))
        );
        assert_eq!(
            parse_lan_ping_packet("[MOTD]\u{00A7}aAlice's World[/MOTD][AD]49152[/AD]"),
            Some(("\u{00A7}aAlice's World".to_string(), 49152))
        );
        // Trailing garbage after [/AD] is ignored just like vanilla substring extraction.
        assert_eq!(
            parse_lan_ping_packet("prefix[MOTD]World[/MOTD][AD]25566[/AD]suffix"),
            Some(("World".to_string(), 25566))
        );
        // Missing [MOTD] opening tag yields vanilla "missing no" when [/MOTD][AD]...[/AD] is valid.
        assert_eq!(
            parse_lan_ping_packet("[/MOTD][AD]25565[/AD]"),
            Some(("missing no".to_string(), 25565))
        );
    }

    #[test]
    fn parse_host_and_port_ad_variants() {
        assert_eq!(
            parse_lan_ping_packet("[MOTD]LAN Box[/MOTD][AD]192.168.1.42:54321[/AD]"),
            Some(("LAN Box".to_string(), 54321))
        );
        assert_eq!(
            parse_lan_ping_packet("[MOTD]Localhost[/MOTD][AD]localhost:25565[/AD]"),
            Some(("Localhost".to_string(), 25565))
        );
        assert_eq!(
            parse_lan_ping_packet("[MOTD]IPv6[/MOTD][AD][::1]:60000[/AD]"),
            Some(("IPv6".to_string(), 60000))
        );
    }

    #[test]
    fn parse_malformed_packets_returns_none() {
        // Missing tags or wrong order
        assert_eq!(parse_lan_ping_packet(""), None);
        assert_eq!(parse_lan_ping_packet("[MOTD]Only MOTD[/MOTD]"), None);
        assert_eq!(parse_lan_ping_packet("[AD]25565[/AD]"), None);
        assert_eq!(parse_lan_ping_packet("[AD]25565[/AD][MOTD]Backwards[/MOTD]"), None);
        assert_eq!(parse_lan_ping_packet("[MOTD]Unclosed[/MOTD][AD]25565"), None);
        assert_eq!(parse_lan_ping_packet("[MOTD]Empty AD[/MOTD][AD][/AD]"), None);

        // Duplicate [/MOTD] tag must be rejected per vanilla ThreadLanServerPing.getAdFromPingResponse
        assert_eq!(
            parse_lan_ping_packet("[MOTD]Spoof[/MOTD][AD]1111[/AD][/MOTD][AD]25565[/AD]"),
            None
        );

        // Invalid ports
        assert_eq!(parse_lan_ping_packet("[MOTD]Bad Port[/MOTD][AD]notaport[/AD]"), None);
        assert_eq!(parse_lan_ping_packet("[MOTD]Overflow[/MOTD][AD]70000[/AD]"), None);
        assert_eq!(parse_lan_ping_packet("[MOTD]Zero[/MOTD][AD]0[/AD]"), None);
        assert_eq!(parse_lan_ping_packet("[MOTD]Host Bad Port[/MOTD][AD]10.0.0.1:abc[/AD]"), None);
        assert_eq!(parse_lan_ping_packet("[MOTD]Bare IPv6[/MOTD][AD]fe80::1[/AD]"), None);
    }

    #[test]
    fn lan_server_entry_address_formatting() {
        let entry = LanServerEntry {
            motd: "Creative".to_string(),
            host: "192.168.0.15".to_string(),
            port: 51234,
        };
        assert_eq!(entry.address(), "192.168.0.15:51234");
    }

    #[test]
    fn lan_server_list_deduplicates_sorts_and_clears() {
        let list = LanServerList::new();
        let t0 = Instant::now();

        list.add_or_update_at("World B".to_string(), "192.168.1.20".to_string(), 25566, t0);
        list.add_or_update_at("World A".to_string(), "192.168.1.10".to_string(), 25565, t0);
        list.add_or_update_at("World A2".to_string(), "192.168.1.10".to_string(), 25564, t0);

        // Update existing (host, port) with a new MOTD rather than duplicating.
        let t1 = t0 + Duration::from_secs(1);
        list.add_or_update_at(
            "World A Updated".to_string(),
            "192.168.1.10".to_string(),
            25565,
            t1,
        );

        let snap = list.snapshot_at(t1);
        assert_eq!(
            snap,
            vec![
                LanServerEntry {
                    motd: "World A2".to_string(),
                    host: "192.168.1.10".to_string(),
                    port: 25564,
                },
                LanServerEntry {
                    motd: "World A Updated".to_string(),
                    host: "192.168.1.10".to_string(),
                    port: 25565,
                },
                LanServerEntry {
                    motd: "World B".to_string(),
                    host: "192.168.1.20".to_string(),
                    port: 25566,
                },
            ]
        );

        list.clear();
        assert!(list.snapshot_at(t1).is_empty());
    }

    #[test]
    fn lan_server_list_evicts_stale_entries_after_timeout() {
        let list = LanServerList::new();
        let t0 = Instant::now();

        list.add_or_update_at("Old World".to_string(), "192.168.1.5".to_string(), 50001, t0);
        list.add_or_update_at(
            "Fresh World".to_string(),
            "192.168.1.6".to_string(),
            50002,
            t0 + Duration::from_secs(3),
        );

        // At t0 + 5s, both are still within the 5-second timeout window.
        let at_boundary = list.snapshot_at(t0 + Duration::from_secs(LAN_ENTRY_TIMEOUT_SECS));
        assert_eq!(at_boundary.len(), 2);

        // At t0 + 6s, Old World (age 6s > 5s) is evicted while Fresh World (age 3s) remains.
        let after_old_expiry =
            list.snapshot_at(t0 + Duration::from_secs(LAN_ENTRY_TIMEOUT_SECS + 1));
        assert_eq!(
            after_old_expiry,
            vec![LanServerEntry {
                motd: "Fresh World".to_string(),
                host: "192.168.1.6".to_string(),
                port: 50002,
            }]
        );

        // Refreshing Fresh World keeps it alive past t0 + 9s.
        list.add_or_update_at(
            "Fresh World".to_string(),
            "192.168.1.6".to_string(),
            50002,
            t0 + Duration::from_secs(7),
        );
        assert_eq!(
            list.snapshot_at(t0 + Duration::from_secs(10)).len(),
            1
        );

        // Once unrefreshed for more than 5 seconds, it is also evicted.
        assert!(list.snapshot_at(t0 + Duration::from_secs(13)).is_empty());
    }

    #[test]
    fn detector_receives_udp_announcement_and_stops_cleanly() {
        let recv_sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let recv_addr = recv_sock.local_addr().unwrap();

        let mut detector = LanServerDetector::spawn_with_socket(
            recv_sock,
            None,
            LanServerList::new(),
            Arc::new(AtomicBool::new(false)),
        );

        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let payload = format_lan_ping_packet("Loopback Test World", 54321);
        sender.send_to(payload.as_bytes(), recv_addr).unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut found = Vec::new();
        while Instant::now() < deadline {
            found = detector.servers();
            if !found.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }

        assert_eq!(
            found,
            vec![LanServerEntry {
                motd: "Loopback Test World".to_string(),
                host: "127.0.0.1".to_string(),
                port: 54321,
            }]
        );

        // Stop is idempotent and completes promptly without hanging.
        let stop_start = Instant::now();
        detector.stop();
        detector.stop();
        assert!(stop_start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn detector_start_and_drop_is_graceful() {
        let mut detector = LanServerDetector::start();
        let _ = detector.servers();
        let drop_start = Instant::now();
        detector.stop();
        drop(detector);
        assert!(drop_start.elapsed() < Duration::from_secs(2));

        // Second start + implicit Drop (also exercises dormant fallback if port 4445 is busy).
        let d1 = LanServerDetector::start();
        let d2 = LanServerDetector::start();
        let _ = d1.servers();
        let _ = d2.servers();
        let start = Instant::now();
        drop(d2);
        drop(d1);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn bind_reusable_udp_allows_multiple_listeners_on_same_port() {
        let first = bind_reusable_udp(Ipv4Addr::UNSPECIFIED, 0).expect("first reusable bind");
        let port = first.local_addr().expect("first local_addr").port();
        assert_ne!(port, 0);

        let second = bind_reusable_udp(Ipv4Addr::UNSPECIFIED, port)
            .expect("second reusable bind on same port should succeed with SO_REUSEADDR");
        assert_eq!(second.local_addr().expect("second local_addr").port(), port);
    }
}
