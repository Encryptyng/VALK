//! Threaded Minecraft 1.8.9 (Protocol 47) offline-mode Play client.

pub(crate) mod play;

use std::io::{self, Cursor, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use crate::packets::{ClientPacket, ServerPacket};
use crate::{
    PROTOCOL_VERSION_189, ProtoError, read_packet, read_string, read_varint,
    write_packet_compressed, write_string, write_varint,
};

/// Default Play-state TCP read timeout matching vanilla 1.8.9 `NetworkManager` (`ReadTimeoutHandler(30)`).
pub(crate) const PLAY_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Identity returned by `S02PacketLoginSuccess` when transitioning from Login to Play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginInfo {
    pub uuid: String,
    pub username: String,
}

/// Caller-supplied `C15PacketClientSettings` (`0x15`) payload.
///
/// When configured via [`ProtocolClient::connect_offline_with_settings`],
/// [`crate::connect_online_with_settings`], or [`ProtocolClient::set_join_client_settings`],
/// the background Play reader transmits this real settings packet immediately before
/// `C17PacketCustomPayload("MC|Brand", "vanilla")` on every `S01PacketJoinGame`
/// (matching vanilla 1.8.9 `NetHandlerPlayClient.java:256-258`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSettings {
    pub locale: String,
    pub view_distance: i8,
    pub chat_mode: i8,
    pub chat_colors: bool,
    pub displayed_skin_parts: u8,
}

impl ClientSettings {
    /// Convert into a wire [`ClientPacket::ClientSettings`].
    pub fn to_packet(&self) -> ClientPacket {
        ClientPacket::ClientSettings {
            locale: self.locale.clone(),
            view_distance: self.view_distance,
            chat_mode: self.chat_mode,
            chat_colors: self.chat_colors,
            displayed_skin_parts: self.displayed_skin_parts,
        }
    }
}

/// Active Protocol 47 Play-state TCP connection with background reader and writer threads.
pub struct ProtocolClient {
    server_rx: Mutex<mpsc::Receiver<ServerPacket>>,
    client_tx: Mutex<mpsc::Sender<ClientPacket>>,
    connected: Arc<AtomicBool>,
    join_client_settings: Arc<Mutex<Option<ClientSettings>>>,
}

impl ProtocolClient {
    /// Create an in-memory [`ProtocolClient`] backed purely by `std::sync::mpsc` channels (zero TCP).
    ///
    /// Returns `(client, server_tx, client_rx, connected)` so headless replay harnesses and tests
    /// can inject [`ServerPacket`]s and capture outgoing [`ClientPacket`]s deterministically.
    pub fn in_memory_pair() -> (
        Self,
        mpsc::Sender<ServerPacket>,
        mpsc::Receiver<ClientPacket>,
        Arc<AtomicBool>,
    ) {
        let (server_tx, server_rx) = mpsc::channel();
        let (client_tx, client_rx) = mpsc::channel();
        let connected = Arc::new(AtomicBool::new(true));
        let client = Self {
            server_rx: Mutex::new(server_rx),
            client_tx: Mutex::new(client_tx),
            connected: Arc::clone(&connected),
            join_client_settings: Arc::new(Mutex::new(None)),
        };
        (client, server_tx, client_rx, connected)
    }

    /// Connect to a Minecraft 1.8.9 server in offline mode, complete Handshake + Login,
    /// and start background reader/writer threads.
    ///
    /// On `S01PacketJoinGame`, the background reader sends `C17 MC|Brand ("vanilla")` only and
    /// does **not** fabricate a hardcoded dummy `C15PacketClientSettings`, leaving real `C15`
    /// transmission to the caller/session (or use [`Self::connect_offline_with_settings`] to have
    /// the reader emit caller-supplied real `C15` immediately before `MC|Brand`).
    pub fn connect_offline(
        host: &str,
        port: u16,
        username: &str,
    ) -> Result<(Self, LoginInfo), ProtoError> {
        Self::connect_offline_internal(host, port, username, Some(PLAY_READ_TIMEOUT), None)
    }

    /// Connect to a Minecraft 1.8.9 server in offline mode with optional real [`ClientSettings`]
    /// sent immediately before `C17 MC|Brand` on every `S01PacketJoinGame`
    /// (`NetHandlerPlayClient.java:256-258`).
    pub fn connect_offline_with_settings(
        host: &str,
        port: u16,
        username: &str,
        initial_settings: Option<ClientSettings>,
    ) -> Result<(Self, LoginInfo), ProtoError> {
        Self::connect_offline_internal(
            host,
            port,
            username,
            Some(PLAY_READ_TIMEOUT),
            initial_settings,
        )
    }

    fn connect_offline_internal(
        host: &str,
        port: u16,
        username: &str,
        play_read_timeout: Option<Duration>,
        initial_settings: Option<ClientSettings>,
    ) -> Result<(Self, LoginInfo), ProtoError> {
        let (connect_host, connect_port) = crate::srv::resolve_minecraft_srv(host, port);
        let addr = format!("{connect_host}:{connect_port}");
        let connect_timeout = Duration::from_secs(5);
        let deadline = std::time::Instant::now() + Duration::from_secs(12);
        let mut last_err = None;
        let mut connected_stream = None;
        for sock_addr in addr.to_socket_addrs()? {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            match TcpStream::connect_timeout(&sock_addr, connect_timeout.min(remaining)) {
                Ok(s) => {
                    connected_stream = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let mut stream = match connected_stream {
            Some(s) => s,
            None => {
                return Err(ProtoError::Io(
                    last_err.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no resolved socket address")),
                ));
            }
        };
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(Duration::from_secs(15)))?;
        stream.set_write_timeout(Some(Duration::from_secs(15)))?;

        // 1. Handshake (0x00, next_state = 2 for Login)
        let mut hs = Vec::new();
        write_varint(&mut hs, PROTOCOL_VERSION_189)?;
        write_string(&mut hs, &connect_host)?;
        hs.extend_from_slice(&connect_port.to_be_bytes());
        write_varint(&mut hs, 2)?;
        write_packet_compressed(&mut stream, 0x00, &hs, None)?;

        // 2. Login Start (0x00)
        let mut login_start = Vec::new();
        write_string(&mut login_start, username)?;
        write_packet_compressed(&mut stream, 0x00, &login_start, None)?;
        stream.flush()?;

        // 3. Login state packet loop
        let mut compression_threshold: Option<i32> = None;
        let login_info = loop {
            let (id, payload) = read_packet(&mut stream, compression_threshold)?;
            let mut cur = Cursor::new(payload);
            match id {
                0x00 => {
                    // S00PacketDisconnect
                    let reason = read_string(&mut cur)?;
                    return Err(ProtoError::Disconnected(reason));
                }
                0x01 => {
                    // S01PacketEncryptionRequest (online mode)
                    return Err(ProtoError::OnlineModeUnsupported);
                }
                0x02 => {
                    // S02PacketLoginSuccess
                    let uuid = read_string(&mut cur)?;
                    let name = read_string(&mut cur)?;
                    break LoginInfo {
                        uuid,
                        username: name,
                    };
                }
                0x03 => {
                    // S03PacketEnableCompression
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

        // 4. Switch to Play-state I/O with read timeout and spawn reader + writer threads.
        // Note: Matching vanilla 1.8.9 `NetHandlerPlayClient.handleJoinGame`,
        // `MC|Brand` and `ClientSettings` are sent right after receiving `S01JoinGame`,
        // guaranteeing the server has finished switching the channel from LOGIN to PLAY.
        stream.set_read_timeout(play_read_timeout)?;
        let read_stream = stream.try_clone()?;
        let client = Self::start_play(
            read_stream, stream, compression_threshold, initial_settings, "valkyria-proto",
        )?;
        Ok((client, login_info))
    }

    /// Update (or clear) the [`ClientSettings`] automatically transmitted before `C17 MC|Brand`
    /// on future `S01PacketJoinGame` packets (e.g. BungeeCord/Velocity server switches).
    pub fn set_join_client_settings(&self, settings: Option<ClientSettings>) {
        if let Ok(mut guard) = self.join_client_settings.lock() {
            *guard = settings;
        }
    }

    /// Non-blocking poll for the next decoded `ServerPacket` from the background reader thread.
    pub fn try_recv(&self) -> Option<ServerPacket> {
        let rx = self.server_rx.lock().ok()?;
        rx.try_recv().ok()
    }

    /// Queue a `ClientPacket` for non-blocking transmission on the background writer thread.
    pub fn send(&self, packet: ClientPacket) -> Result<(), ProtoError> {
        if !self.is_connected() {
            return Err(ProtoError::ChannelClosed);
        }
        let tx = self
            .client_tx
            .lock()
            .map_err(|_| ProtoError::ChannelClosed)?;
        tx.send(packet).map_err(|_| ProtoError::ChannelClosed)
    }

    /// Returns `true` while the background reader and writer threads are still connected.
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use std::io::BufReader;
    use std::net::{Shutdown, TcpListener};
    use std::thread;

    use super::*;
    use crate::packets::BulkChunkData;

    fn recv_with_timeout(client: &ProtocolClient, timeout: Duration) -> ServerPacket {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            if let Some(pkt) = client.try_recv() {
                return pkt;
            }
            thread::sleep(Duration::from_millis(2));
        }
        panic!("timed out waiting for ServerPacket");
    }

    #[test]
    fn offline_login_and_play_with_compression() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

            // 1. Expect Handshake (0x00)
            let (id, payload) = read_packet(&mut sock, None).unwrap();
            assert_eq!(id, 0x00);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_varint(&mut cur).unwrap(), PROTOCOL_VERSION_189);
            assert_eq!(read_string(&mut cur).unwrap(), "127.0.0.1");
            let mut port_bytes = [0u8; 2];
            io::Read::read_exact(&mut cur, &mut port_bytes).unwrap();
            assert_eq!(u16::from_be_bytes(port_bytes), port);
            assert_eq!(read_varint(&mut cur).unwrap(), 2);

            // 2. Expect LoginStart (0x00)
            let (id, payload) = read_packet(&mut sock, None).unwrap();
            assert_eq!(id, 0x00);
            assert_eq!(read_string(&mut Cursor::new(payload)).unwrap(), "Steve");

            // 3. Send S03EnableCompression(64)
            let mut comp_payload = Vec::new();
            write_varint(&mut comp_payload, 64).unwrap();
            write_packet_compressed(&mut sock, 0x03, &comp_payload, None).unwrap();

            // 4. Send S02LoginSuccess (compressed framing enabled at threshold 64)
            let mut succ = Vec::new();
            write_string(&mut succ, "00000000-0000-3000-8000-000000000001").unwrap();
            write_string(&mut succ, "Steve").unwrap();
            write_packet_compressed(&mut sock, 0x02, &succ, Some(64)).unwrap();

            // 4b. Send S01JoinGame (switches server to Play, triggers client MC|Brand + ClientSettings)
            let mut join = Vec::new();
            join.extend_from_slice(&42i32.to_be_bytes());
            join.push(1); // creative
            join.push(0); // overworld
            join.push(0); // peaceful
            join.push(8); // max players
            write_string(&mut join, "default").unwrap();
            join.push(0); // reduced debug info
            write_packet_compressed(&mut sock, 0x01, &join, Some(64)).unwrap();
            sock.flush().unwrap();

            // 5. Expect automatic MC|Brand (`C17`) ONLY after JoinGame when no initial ClientSettings
            //    were configured (never a hardcoded dummy `C15`!).
            let (id, payload) = read_packet(&mut sock, Some(64)).unwrap();
            assert_eq!(id, 0x17);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "MC|Brand");
            assert_eq!(read_string(&mut cur).unwrap(), "vanilla");

            // 6. Send S00KeepAlive(777) and a compressed S26MapChunkBulk
            let mut ka = Vec::new();
            write_varint(&mut ka, 777).unwrap();
            write_packet_compressed(&mut sock, 0x00, &ka, Some(64)).unwrap();

            let mut bulk = Vec::new();
            bulk.push(1); // has_sky
            write_varint(&mut bulk, 1).unwrap();
            bulk.extend_from_slice(&0i32.to_be_bytes());
            bulk.extend_from_slice(&0i32.to_be_bytes());
            bulk.extend_from_slice(&0x0000u16.to_be_bytes());
            bulk.extend_from_slice(&[7u8; 256]);
            write_packet_compressed(&mut sock, 0x26, &bulk, Some(64)).unwrap();

            // 7. Send S46SetCompressionLevel(16) to change threshold mid-Play
            let mut s46 = Vec::new();
            write_varint(&mut s46, 16).unwrap();
            write_packet_compressed(&mut sock, 0x46, &s46, Some(64)).unwrap();
            sock.flush().unwrap();

            // 8. Expect client's KeepAlive(777) and ChatMessage("hello world from rust!") at threshold 16
            let (id, payload) = read_packet(&mut sock, Some(16)).unwrap();
            assert_eq!(id, 0x00);
            assert_eq!(read_varint(&mut Cursor::new(payload)).unwrap(), 777);

            let (id, payload) = read_packet(&mut sock, Some(16)).unwrap();
            assert_eq!(id, 0x01);
            assert_eq!(
                read_string(&mut Cursor::new(payload)).unwrap(),
                "hello world from rust!"
            );
        });

        let (client, info) = ProtocolClient::connect_offline("127.0.0.1", port, "Steve").unwrap();
        assert_eq!(info.username, "Steve");
        assert_eq!(info.uuid, "00000000-0000-3000-8000-000000000001");

        assert!(matches!(
            recv_with_timeout(&client, Duration::from_secs(3)),
            ServerPacket::JoinGame { entity_id: 42, .. }
        ));
        assert_eq!(
            recv_with_timeout(&client, Duration::from_secs(3)),
            ServerPacket::KeepAlive(777)
        );
        assert_eq!(
            recv_with_timeout(&client, Duration::from_secs(3)),
            ServerPacket::MapChunkBulk {
                has_sky: true,
                chunks: vec![BulkChunkData {
                    chunk_x: 0,
                    chunk_z: 0,
                    bitmask: 0,
                    data: vec![7u8; 256],
                }],
            }
        );
        assert_eq!(
            recv_with_timeout(&client, Duration::from_secs(3)),
            ServerPacket::SetCompression(16)
        );

        client.send(ClientPacket::KeepAlive(777)).unwrap();
        client
            .send(ClientPacket::ChatMessage("hello world from rust!".into()))
            .unwrap();

        drop(client);
        server.join().unwrap();
    }

    #[test]
    fn online_mode_encryption_request_returns_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = read_packet(&mut sock, None).unwrap(); // Handshake
            let _ = read_packet(&mut sock, None).unwrap(); // LoginStart

            let mut enc = Vec::new();
            write_string(&mut enc, "").unwrap();
            write_varint(&mut enc, 0).unwrap();
            write_varint(&mut enc, 4).unwrap();
            enc.extend_from_slice(&[1, 2, 3, 4]);
            write_packet_compressed(&mut sock, 0x01, &enc, None).unwrap();
            sock.flush().unwrap();
        });

        let res = ProtocolClient::connect_offline("127.0.0.1", port, "Steve");
        assert!(matches!(res, Err(ProtoError::OnlineModeUnsupported)));
        server.join().unwrap();
    }

    #[test]
    fn login_disconnect_returns_reason() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = read_packet(&mut sock, None).unwrap(); // Handshake
            let _ = read_packet(&mut sock, None).unwrap(); // LoginStart

            let mut disc = Vec::new();
            write_string(&mut disc, r#"{"text":"Outdated client!"}"#).unwrap();
            write_packet_compressed(&mut sock, 0x00, &disc, None).unwrap();
            sock.flush().unwrap();
        });

        let res = ProtocolClient::connect_offline("127.0.0.1", port, "Steve");
        assert!(matches!(
            res,
            Err(ProtoError::Disconnected(ref msg)) if msg == r#"{"text":"Outdated client!"}"#
        ));
        server.join().unwrap();
    }

    fn wait_until_disconnected(client: &ProtocolClient, timeout: Duration) -> bool {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            if !client.is_connected() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        !client.is_connected()
    }

    fn complete_test_login(sock: &mut TcpStream) {
        let _ = read_packet(sock, None).unwrap(); // Handshake
        let _ = read_packet(sock, None).unwrap(); // LoginStart
        let mut succ = Vec::new();
        write_string(&mut succ, "00000000-0000-3000-8000-000000000002").unwrap();
        write_string(&mut succ, "Steve").unwrap();
        write_packet_compressed(sock, 0x02, &succ, None).unwrap();
        sock.flush().unwrap();
    }

    #[test]
    fn is_connected_flips_false_immediately_on_clean_eof() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            complete_test_login(&mut sock);
            // Cleanly close TCP connection (EOF on client reader)
            let _ = sock.shutdown(Shutdown::Both);
            drop(sock);
        });

        let (client, _) = ProtocolClient::connect_offline("127.0.0.1", port, "Steve").unwrap();
        assert!(
            wait_until_disconnected(&client, Duration::from_secs(2)),
            "is_connected() must become false immediately on server EOF"
        );
        assert!(matches!(
            client.send(ClientPacket::KeepAlive(1)),
            Err(ProtoError::ChannelClosed)
        ));
        server.join().unwrap();
    }

    #[test]
    fn is_connected_flips_false_on_play_read_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (done_tx, done_rx) = mpsc::channel::<()>();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            complete_test_login(&mut sock);
            // Stay silent until test completes, forcing client read timeout.
            let _ = done_rx.recv_timeout(Duration::from_secs(5));
        });

        let (client, _) = ProtocolClient::connect_offline_internal(
            "127.0.0.1",
            port,
            "Steve",
            Some(Duration::from_millis(80)),
            None,
        )
        .unwrap();
        assert!(
            wait_until_disconnected(&client, Duration::from_secs(2)),
            "is_connected() must become false when play read timeout expires"
        );
        let _ = done_tx.send(());
        server.join().unwrap();
    }

    #[test]
    fn is_connected_flips_false_on_play_disconnect_packet() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (done_tx, done_rx) = mpsc::channel::<()>();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            complete_test_login(&mut sock);
            let mut disc = Vec::new();
            write_string(&mut disc, r#"{"text":"Kicked"}"#).unwrap();
            write_packet_compressed(&mut sock, 0x40, &disc, None).unwrap();
            sock.flush().unwrap();
            // Keep server socket open briefly to verify client disconnects immediately on S40.
            let _ = done_rx.recv_timeout(Duration::from_secs(5));
        });

        let (client, _) = ProtocolClient::connect_offline("127.0.0.1", port, "Steve").unwrap();
        assert_eq!(
            recv_with_timeout(&client, Duration::from_secs(2)),
            ServerPacket::Disconnect(r#"{"text":"Kicked"}"#.into())
        );
        assert!(
            wait_until_disconnected(&client, Duration::from_secs(2)),
            "is_connected() must become false immediately on S40 Disconnect"
        );
        let _ = done_tx.send(());
        server.join().unwrap();
    }

    #[test]
    fn writer_skips_malformed_packet_without_dropping_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (rx_ka_tx, rx_ka_rx) = mpsc::channel::<i32>();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            complete_test_login(&mut sock);
            sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut reader = BufReader::new(sock);
            let (id, payload) = read_packet(&mut reader, None).unwrap();
            if id == 0x00 {
                let mut cur = Cursor::new(payload.as_slice());
                if let Ok(ka) = read_varint(&mut cur) {
                    let _ = rx_ka_tx.send(ka);
                }
            }
        });

        let (client, _) = ProtocolClient::connect_offline("127.0.0.1", port, "Steve").unwrap();
        assert!(client.is_connected());
        // Oversized custom payload channel (>20 UTF-16 units) is skipped without tearing down TCP!
        client
            .send(ClientPacket::CustomPayload {
                channel: "OVERLONG_CHANNEL_NAME_EXCEEDS_20".into(),
                data: Vec::new(),
            })
            .unwrap();
        client.send(ClientPacket::KeepAlive(4242)).unwrap();
        assert_eq!(
            rx_ka_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            4242,
            "subsequent valid packet must still arrive after skipping a malformed encode"
        );
        assert!(client.is_connected());
        server.join().unwrap();
    }

    #[test]
    fn configured_client_settings_sent_before_brand_and_updates_on_proxy_switch() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (switch1_tx, switch1_rx) = mpsc::channel::<()>();
        let (switch2_tx, switch2_rx) = mpsc::channel::<()>();

        let send_join = |sock: &mut TcpStream, eid: i32| {
            let mut join = Vec::new();
            join.extend_from_slice(&eid.to_be_bytes());
            join.push(0); // survival
            join.push(0); // overworld
            join.push(2); // normal
            join.push(20); // max players
            write_string(&mut join, "default").unwrap();
            join.push(0); // reduced debug info
            write_packet_compressed(sock, 0x01, &join, None).unwrap();
            sock.flush().unwrap();
        };

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            complete_test_login(&mut sock);

            // 1. First JoinGame -> expect configured C15 ("de_DE", rd=6, chat_mode=1, colors=false, skin=0x3F) THEN C17 MC|Brand
            send_join(&mut sock, 100);
            let (id, payload) = read_packet(&mut sock, None).unwrap();
            assert_eq!(id, 0x15);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "de_DE");
            let mut rest = [0u8; 4];
            io::Read::read_exact(&mut cur, &mut rest).unwrap();
            assert_eq!(rest, [6, 1, 0, 0x3F]);

            let (id, payload) = read_packet(&mut sock, None).unwrap();
            assert_eq!(id, 0x17);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "MC|Brand");
            assert_eq!(read_string(&mut cur).unwrap(), "vanilla");

            // 2. Wait for client to update join settings, then send second JoinGame (proxy switch)
            switch1_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            send_join(&mut sock, 200);
            let (id, payload) = read_packet(&mut sock, None).unwrap();
            assert_eq!(id, 0x15);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "fr_FR");
            let mut rest = [0u8; 4];
            io::Read::read_exact(&mut cur, &mut rest).unwrap();
            assert_eq!(rest, [12, 2, 1, 0x15]);

            let (id, payload) = read_packet(&mut sock, None).unwrap();
            assert_eq!(id, 0x17);
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "MC|Brand");
            assert_eq!(read_string(&mut cur).unwrap(), "vanilla");

            // 3. Wait for client to clear join settings (`None`), then send third JoinGame -> ONLY C17 MC|Brand (no C15!)
            switch2_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            send_join(&mut sock, 300);
            let (id, payload) = read_packet(&mut sock, None).unwrap();
            assert_eq!(id, 0x17, "must not send dummy C15 when join settings are cleared");
            let mut cur = Cursor::new(payload);
            assert_eq!(read_string(&mut cur).unwrap(), "MC|Brand");
            assert_eq!(read_string(&mut cur).unwrap(), "vanilla");
        });

        let initial = ClientSettings {
            locale: "de_DE".to_string(),
            view_distance: 6,
            chat_mode: 1,
            chat_colors: false,
            displayed_skin_parts: 0x3F,
        };
        let (client, _) =
            ProtocolClient::connect_offline_with_settings("127.0.0.1", port, "Steve", Some(initial))
                .unwrap();

        assert!(matches!(
            recv_with_timeout(&client, Duration::from_secs(3)),
            ServerPacket::JoinGame { entity_id: 100, .. }
        ));

        client.set_join_client_settings(Some(ClientSettings {
            locale: "fr_FR".to_string(),
            view_distance: 12,
            chat_mode: 2,
            chat_colors: true,
            displayed_skin_parts: 0x15,
        }));
        switch1_tx.send(()).unwrap();
        assert!(matches!(
            recv_with_timeout(&client, Duration::from_secs(3)),
            ServerPacket::JoinGame { entity_id: 200, .. }
        ));

        client.set_join_client_settings(None);
        switch2_tx.send(()).unwrap();
        assert!(matches!(
            recv_with_timeout(&client, Duration::from_secs(3)),
            ServerPacket::JoinGame { entity_id: 300, .. }
        ));

        drop(client);
        server.join().unwrap();
    }
}
