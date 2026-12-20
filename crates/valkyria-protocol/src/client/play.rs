//! Shared Play state after a successful offline or online login. The handshake
//! owns authentication and encryption. These workers only see packet streams.
use super::{ClientPacket, ClientSettings, ProtocolClient, ServerPacket};
use crate::{ProtoError, read_packet, write_packet_compressed, write_string};
use std::io::{BufReader, BufWriter, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

pub(crate) trait SocketHalf: Send + 'static {
    fn socket(&self) -> &TcpStream;
}

impl SocketHalf for TcpStream {
    fn socket(&self) -> &TcpStream {
        self
    }
}

struct ConnectionGuard(Arc<AtomicBool>);

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl ProtocolClient {
    pub(crate) fn start_play(
        reader: impl Read + SocketHalf,
        writer: impl Write + SocketHalf,
        compression: Option<i32>,
        initial_settings: Option<ClientSettings>,
        thread_prefix: &str,
    ) -> Result<Self, ProtoError> {
        let threshold = Arc::new(AtomicI32::new(compression.unwrap_or(-1)));
        let connected = Arc::new(AtomicBool::new(true));
        let join_settings = Arc::new(Mutex::new(initial_settings));
        let (incoming, server_rx) = mpsc::channel();
        let (client_tx, outgoing) = mpsc::channel();
        let join_tx = client_tx.clone();
        let settings = Arc::clone(&join_settings);
        let rx_threshold = Arc::clone(&threshold);
        let rx_alive = Arc::clone(&connected);
        thread::Builder::new()
            .name(format!("{thread_prefix}-rx"))
            .spawn(move || {
                let mut stream = BufReader::with_capacity(64 * 1024, reader);
                let guard = ConnectionGuard(rx_alive);
                read_packets(&mut stream, &rx_threshold, incoming, &join_tx, &settings);
                drop(guard);
                let _ = stream.get_ref().socket().shutdown(Shutdown::Both);
            })?;

        let tx_alive = Arc::clone(&connected);
        thread::Builder::new()
            .name(format!("{thread_prefix}-tx"))
            .spawn(move || {
                let guard = ConnectionGuard(tx_alive);
                write_packets(writer, &threshold, outgoing, &guard.0);
            })?;

        Ok(Self {
            server_rx: Mutex::new(server_rx),
            client_tx: Mutex::new(client_tx),
            connected,
            join_client_settings: join_settings,
        })
    }

    pub(crate) fn recv_timeout(&self, timeout: std::time::Duration) -> Option<ServerPacket> {
        self.server_rx.lock().ok()?.recv_timeout(timeout).ok()
    }
}

fn current_threshold(threshold: &AtomicI32) -> Option<i32> {
    let value = threshold.load(Ordering::Acquire);
    (value >= 0).then_some(value)
}

// Every JoinGame, including proxy transfers, needs the latest C15 before MC|Brand.
// Queue both before exposing the join to the game thread.
fn send_join_packets(tx: &mpsc::Sender<ClientPacket>, settings: &Mutex<Option<ClientSettings>>) {
    let configured = settings
        .lock()
        .ok()
        .and_then(|s| s.as_ref().map(ClientSettings::to_packet));
    if let Some(packet) = configured {
        let _ = tx.send(packet);
    }
    let mut data = Vec::new();
    if write_string(&mut data, "vanilla").is_ok() {
        let _ = tx.send(ClientPacket::CustomPayload {
            channel: "MC|Brand".into(),
            data,
        });
    }
}

fn read_packets(
    reader: &mut impl Read,
    threshold: &AtomicI32,
    incoming: mpsc::Sender<ServerPacket>,
    join_tx: &mpsc::Sender<ClientPacket>,
    settings: &Mutex<Option<ClientSettings>>,
) {
    while let Ok((id, payload)) = read_packet(reader, current_threshold(threshold)) {
        let Ok(packet) = ServerPacket::decode(id, &payload) else {
            continue;
        };
        match &packet {
            ServerPacket::SetCompression(limit) => threshold.store((*limit).max(-1), Ordering::Release),
            ServerPacket::JoinGame { .. } => send_join_packets(join_tx, settings),
            _ => {}
        }
        let disconnect = matches!(packet, ServerPacket::Disconnect(_));
        if incoming.send(packet).is_err() || disconnect {
            break;
        }
    }
}

fn write_packets(
    stream: impl Write + SocketHalf,
    threshold: &AtomicI32,
    outgoing: mpsc::Receiver<ClientPacket>,
    connected: &AtomicBool,
) {
    let mut writer = BufWriter::with_capacity(16 * 1024, stream);
    while let Ok(packet) = outgoing.recv() {
        if !connected.load(Ordering::Acquire) {
            break;
        }
        let Ok((id, payload)) = packet.encode() else {
            continue;
        };
        if write_packet_compressed(&mut writer, id, &payload, current_threshold(threshold)).is_err()
            || writer.flush().is_err()
        {
            break;
        }
    }
    connected.store(false, Ordering::Release);
    match writer.into_inner() {
        Ok(stream) => {
            let _ = stream.socket().shutdown(Shutdown::Both);
        }
        Err(error) => {
            let _ = error.into_inner().get_ref().socket().shutdown(Shutdown::Both);
        }
    }
}
