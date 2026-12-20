//! Vanilla 1.8.9 DNS SRV lookup (`_minecraft._tcp.<host>`, `ServerAddress.java:getServerAddress`).
//!
//! Resolves Minecraft SRV records (e.g. `hypixel.net` -> `mc.hypixel.net:25565`) when the user
//! connects on the default port `25565` using a hostname (not an IP literal or `localhost`).
//!
//! - On Windows: calls native `dnsapi.dll` (`DnsQuery_A` with `DNS_TYPE_SRV = 33`), respecting the
//!   OS DNS resolver, cache, and VPN configuration with zero external crates or subprocesses.
//! - On Unix: sends an RFC 1035 UDP SRV query to the configured nameservers in `/etc/resolv.conf`.

use std::net::IpAddr;

/// Default Minecraft Java Edition TCP port (`25565`).
pub const DEFAULT_MINECRAFT_PORT: u16 = 25565;

/// DNS SRV record type (`RFC 2782`).
const DNS_TYPE_SRV: u16 = 33;

/// Parsed DNS SRV record (`priority`, `weight`, `port`, `target`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SrvRecord {
    pub priority: u16,
    pub weight: u16,
    pub port: u16,
    pub target: String,
}

/// Returns `true` if `host` is eligible for `_minecraft._tcp.<host>` SRV lookup
/// (matches vanilla `ServerAddress.java`: only hostnames on default port `25565`, never IP literals
/// or `localhost`).
#[inline]
pub fn should_query_srv(host: &str, port: u16) -> bool {
    if port != DEFAULT_MINECRAFT_PORT {
        return false;
    }
    let h = host.trim().trim_end_matches('.');
    if h.is_empty() || h.eq_ignore_ascii_case("localhost") || !h.contains('.') {
        return false;
    }
    if h.parse::<IpAddr>().is_ok() {
        return false;
    }
    if h.starts_with('[') && h.ends_with(']') {
        return false;
    }
    h.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_')
}

/// Selects the highest-priority (lowest `priority`, then highest `weight`) valid SRV target.
pub fn select_best_srv(records: &[SrvRecord]) -> Option<(String, u16)> {
    records
        .iter()
        .filter(|r| !r.target.is_empty() && r.target != "." && r.port > 0)
        .min_by(|a, b| a.priority.cmp(&b.priority).then_with(|| b.weight.cmp(&a.weight)))
        .map(|r| (r.target.trim_end_matches('.').to_owned(), r.port))
}

/// Resolves `_minecraft._tcp.<host>` when connecting to a hostname on default port `25565`,
/// returning `(target_host, target_port)` if an SRV record exists or `(host, port)` otherwise.
pub fn resolve_minecraft_srv(host: &str, port: u16) -> (String, u16) {
    let trimmed = host.trim();
    if !should_query_srv(trimmed, port) {
        return (trimmed.to_owned(), port);
    }
    let qname = format!("_minecraft._tcp.{}", trimmed.trim_end_matches('.'));
    if let Some(records) = query_srv_records(&qname)
        && let Some(best) = select_best_srv(&records)
    {
        return best;
    }
    (trimmed.to_owned(), port)
}

/// Encodes an RFC 1035 DNS query packet for `qname` with type `SRV` (`33`), class `IN` (`1`).
pub fn encode_dns_srv_query(tx_id: u16, qname: &str) -> Option<Vec<u8>> {
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // Standard query, Recursion Desired (RD=1)
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT = 0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT = 0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT = 0

    for label in qname.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            return None;
        }
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0); // Root label
    pkt.extend_from_slice(&DNS_TYPE_SRV.to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    Some(pkt)
}

/// Decodes a DNS domain name (supporting RFC 1035 message compression pointers) starting at `offset`,
/// returning `(decoded_name, next_offset)`.
fn decode_dns_name(buf: &[u8], mut offset: usize) -> Option<(String, usize)> {
    let mut labels: Vec<String> = Vec::new();
    let mut jumped = false;
    let mut end_offset = offset;
    let mut jumps = 0u32;

    loop {
        if offset >= buf.len() {
            return None;
        }
        let len = buf[offset];
        if len == 0 {
            if !jumped {
                end_offset = offset + 1;
            }
            break;
        }
        if (len & 0xC0) == 0xC0 {
            if offset + 1 >= buf.len() {
                return None;
            }
            let ptr = (usize::from(len & 0x3F) << 8) | usize::from(buf[offset + 1]);
            if ptr >= buf.len() {
                return None;
            }
            if !jumped {
                end_offset = offset + 2;
                jumped = true;
            }
            offset = ptr;
            jumps += 1;
            if jumps > 32 {
                return None;
            }
        } else if (len & 0xC0) == 0 {
            let l = usize::from(len);
            offset += 1;
            if offset + l > buf.len() {
                return None;
            }
            let label = std::str::from_utf8(&buf[offset..offset + l]).ok()?;
            labels.push(label.to_owned());
            offset += l;
            if !jumped {
                end_offset = offset;
            }
        } else {
            return None;
        }
    }

    Some((labels.join("."), end_offset))
}

/// Parses an RFC 1035 DNS response packet and extracts all `SRV` (`type == 33`) answer records.
pub fn parse_dns_srv_response(buf: &[u8], expected_tx_id: u16) -> Option<Vec<SrvRecord>> {
    if buf.len() < 12 {
        return None;
    }
    let tx_id = u16::from_be_bytes([buf[0], buf[1]]);
    if tx_id != expected_tx_id {
        return None;
    }
    let flags = u16::from_be_bytes([buf[2], buf[3]]);
    let is_response = (flags & 0x8000) != 0;
    let rcode = flags & 0x000F;
    if !is_response || rcode != 0 {
        return None;
    }
    let qdcount = u16::from_be_bytes([buf[4], buf[5]]) as usize;
    let ancount = u16::from_be_bytes([buf[6], buf[7]]) as usize;

    let mut pos = 12usize;
    for _ in 0..qdcount {
        let (_, next) = decode_dns_name(buf, pos)?;
        if next + 4 > buf.len() {
            return None;
        }
        pos = next + 4;
    }

    let mut records = Vec::new();
    for _ in 0..ancount {
        let (_, next) = decode_dns_name(buf, pos)?;
        if next + 10 > buf.len() {
            return None;
        }
        let rtype = u16::from_be_bytes([buf[next], buf[next + 1]]);
        let rclass = u16::from_be_bytes([buf[next + 2], buf[next + 3]]);
        let rdlength = u16::from_be_bytes([buf[next + 8], buf[next + 9]]) as usize;
        let rdata_start = next + 10;
        let rdata_end = rdata_start.checked_add(rdlength)?;
        if rdata_end > buf.len() {
            return None;
        }
        if rtype == DNS_TYPE_SRV && rclass == 1 && rdlength >= 6 {
            let priority = u16::from_be_bytes([buf[rdata_start], buf[rdata_start + 1]]);
            let weight = u16::from_be_bytes([buf[rdata_start + 2], buf[rdata_start + 3]]);
            let port = u16::from_be_bytes([buf[rdata_start + 4], buf[rdata_start + 5]]);
            if let Some((target, _)) = decode_dns_name(buf, rdata_start + 6)
                && !target.is_empty()
            {
                records.push(SrvRecord {
                    priority,
                    weight,
                    port,
                    target,
                });
            }
        }
        pos = rdata_end;
    }

    Some(records)
}

#[cfg(windows)]
fn query_srv_records(qname: &str) -> Option<Vec<SrvRecord>> {
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_void};
    use std::ptr;
    use std::sync::OnceLock;

    #[repr(C)]
    struct DnsSrvDataA {
        p_name_target: *const c_char,
        w_priority: u16,
        w_weight: u16,
        w_port: u16,
        pad: u16,
    }

    #[repr(C)]
    struct DnsRecordA {
        p_next: *mut DnsRecordA,
        p_name: *const c_char,
        w_type: u16,
        w_data_length: u16,
        flags: u32,
        dw_ttl: u32,
        dw_reserved: u32,
        data: DnsSrvDataA,
    }

    type DnsQueryAFn = unsafe extern "system" fn(
        psz_name: *const c_char,
        w_type: u16,
        options: u32,
        p_extra: *mut c_void,
        pp_query_results: *mut *mut DnsRecordA,
        p_reserved: *mut c_void,
    ) -> i32;
    type DnsRecordListFreeFn = unsafe extern "system" fn(p_record_list: *mut c_void, free_type: u32);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const c_char) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
    }

    struct DnsApiFns {
        query_a: DnsQueryAFn,
        free_list: DnsRecordListFreeFn,
    }

    static DNSAPI: OnceLock<Option<DnsApiFns>> = OnceLock::new();
    let fns = DNSAPI
        .get_or_init(|| unsafe {
            let dll = LoadLibraryA(c"dnsapi.dll".as_ptr());
            if dll.is_null() {
                return None;
            }
            let p_query = GetProcAddress(dll, c"DnsQuery_A".as_ptr());
            let p_free = GetProcAddress(dll, c"DnsRecordListFree".as_ptr());
            if p_query.is_null() || p_free.is_null() {
                return None;
            }
            Some(DnsApiFns {
                query_a: std::mem::transmute::<*mut c_void, DnsQueryAFn>(p_query),
                free_list: std::mem::transmute::<*mut c_void, DnsRecordListFreeFn>(p_free),
            })
        })
        .as_ref()?;

    let c_qname = CString::new(qname).ok()?;
    let mut results: *mut DnsRecordA = ptr::null_mut();
    // DNS_QUERY_STANDARD = 0, DNS_FREE_RECORD_LIST = 1
    let status = unsafe {
        (fns.query_a)(
            c_qname.as_ptr(),
            DNS_TYPE_SRV,
            0,
            ptr::null_mut(),
            &mut results,
            ptr::null_mut(),
        )
    };
    if status != 0 || results.is_null() {
        return None;
    }

    let mut out = Vec::new();
    let mut cur = results;
    while !cur.is_null() {
        let rec = unsafe { &*cur };
        if rec.w_type == DNS_TYPE_SRV && !rec.data.p_name_target.is_null() {
            if let Ok(target_str) = unsafe { CStr::from_ptr(rec.data.p_name_target) }.to_str() {
                let target = target_str.trim().trim_end_matches('.').to_owned();
                if !target.is_empty() && rec.data.w_port > 0 {
                    out.push(SrvRecord {
                        priority: rec.data.w_priority,
                        weight: rec.data.w_weight,
                        port: rec.data.w_port,
                        target,
                    });
                }
            }
        }
        cur = rec.p_next;
    }
    unsafe {
        (fns.free_list)(results.cast::<c_void>(), 1);
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(not(windows))]
fn query_srv_records(qname: &str) -> Option<Vec<SrvRecord>> {
    use std::net::{SocketAddr, UdpSocket};
    use std::time::Duration;

    let mut nameservers: Vec<SocketAddr> = Vec::new();
    if let Ok(contents) = std::fs::read_to_string("/etc/resolv.conf") {
        for line in contents.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("nameserver") {
                if let Some(ip_str) = rest.split_whitespace().next() {
                    if let Ok(ip) = ip_str.parse::<IpAddr>() {
                        nameservers.push(SocketAddr::new(ip, 53));
                    }
                }
            }
        }
    }
    if nameservers.is_empty() {
        return None;
    }
    let tx_id = 0x4D43u16; // "MC"
    let query = encode_dns_srv_query(tx_id, qname)?;
    for ns in nameservers {
        let bind_addr = if ns.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
        let Ok(sock) = UdpSocket::bind(bind_addr) else {
            continue;
        };
        let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = sock.set_write_timeout(Some(Duration::from_secs(2)));
        if sock.send_to(&query, ns).is_err() {
            continue;
        }
        let mut resp = [0u8; 1024];
        if let Ok((n, _)) = sock.recv_from(&mut resp)
            && let Some(recs) = parse_dns_srv_response(&resp[..n], tx_id)
            && !recs.is_empty()
        {
            return Some(recs);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_query_srv_matches_vanilla_server_address_rules() {
        assert!(should_query_srv("hypixel.net", 25565));
        assert!(should_query_srv("play.example.com", 25565));
        assert!(!should_query_srv("hypixel.net", 25566));
        assert!(!should_query_srv("localhost", 25565));
        assert!(!should_query_srv("127.0.0.1", 25565));
        assert!(!should_query_srv("172.65.128.35", 25565));
        assert!(!should_query_srv("::1", 25565));
        assert!(!should_query_srv("", 25565));
        assert!(!should_query_srv("singlelabel", 25565));
    }

    #[test]
    fn select_best_srv_picks_lowest_priority_then_highest_weight() {
        let recs = vec![
            SrvRecord {
                priority: 10,
                weight: 100,
                port: 25565,
                target: "backup.example.net.".to_owned(),
            },
            SrvRecord {
                priority: 1,
                weight: 5,
                port: 25566,
                target: "node-a.example.net.".to_owned(),
            },
            SrvRecord {
                priority: 1,
                weight: 50,
                port: 25565,
                target: "mc.hypixel.net.".to_owned(),
            },
        ];
        assert_eq!(
            select_best_srv(&recs),
            Some(("mc.hypixel.net".to_owned(), 25565))
        );
    }

    #[test]
    fn encode_and_parse_rfc1035_srv_response_with_compression() {
        let q = encode_dns_srv_query(0x1234, "_minecraft._tcp.hypixel.net").unwrap();
        assert_eq!(&q[0..2], &[0x12, 0x34]);

        // Synthetic RFC 1035 response mirroring `_minecraft._tcp.hypixel.net -> mc.hypixel.net:25565`
        let mut resp = Vec::new();
        resp.extend_from_slice(&0x1234u16.to_be_bytes()); // TX ID
        resp.extend_from_slice(&0x8180u16.to_be_bytes()); // Standard response, NOERROR
        resp.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
        resp.extend_from_slice(&1u16.to_be_bytes()); // ANCOUNT = 1
        resp.extend_from_slice(&0u16.to_be_bytes());
        resp.extend_from_slice(&0u16.to_be_bytes());
        // Question: _minecraft._tcp.hypixel.net (offset 12; hypixel.net starts at offset 28)
        let q_part = &q[12..];
        resp.extend_from_slice(q_part);
        // Answer name: pointer to offset 12 (0xC00C)
        resp.extend_from_slice(&[0xC0, 0x0C]);
        resp.extend_from_slice(&DNS_TYPE_SRV.to_be_bytes());
        resp.extend_from_slice(&1u16.to_be_bytes()); // IN
        resp.extend_from_slice(&300u32.to_be_bytes()); // TTL
        // RDATA: prio=1, weight=1, port=25565, target = "mc." + pointer to "hypixel.net" (offset 28 = 12 + 11 + 5 = 28)
        let mut rdata = Vec::new();
        rdata.extend_from_slice(&1u16.to_be_bytes());
        rdata.extend_from_slice(&1u16.to_be_bytes());
        rdata.extend_from_slice(&25565u16.to_be_bytes());
        rdata.push(2);
        rdata.extend_from_slice(b"mc");
        rdata.extend_from_slice(&[0xC0, 28]);
        resp.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        resp.extend_from_slice(&rdata);

        let parsed = parse_dns_srv_response(&resp, 0x1234).expect("valid SRV response");
        assert_eq!(
            parsed,
            vec![SrvRecord {
                priority: 1,
                weight: 1,
                port: 25565,
                target: "mc.hypixel.net".to_owned(),
            }]
        );
        assert_eq!(resolve_minecraft_srv("127.0.0.1", 25565), ("127.0.0.1".to_owned(), 25565));
    }

    #[test]
    #[ignore = "live DNS & TCP check against hypixel.net"]
    fn live_hypixel_srv_resolution_and_ping_and_online_mode_handshake() {
        let (target_host, target_port) = resolve_minecraft_srv("hypixel.net", 25565);
        assert_eq!(target_host, "mc.hypixel.net");
        assert_eq!(target_port, 25565);
        let status = crate::server_pinger::ping_server_status(
            "hypixel.net",
            25565,
            std::time::Duration::from_secs(5),
        )
        .expect("hypixel.net SRV status ping must succeed");
        assert!(status.players_max > 0);
        let err = crate::ProtocolClient::connect_offline("hypixel.net", 25565, "ValkyriaTest")
            .err()
            .expect("offline connect to online-mode hypixel must fail with OnlineModeUnsupported");
        assert!(
            matches!(err, crate::ProtoError::OnlineModeUnsupported),
            "expected OnlineModeUnsupported from mc.hypixel.net, got {err:?}"
        );
    }
}
