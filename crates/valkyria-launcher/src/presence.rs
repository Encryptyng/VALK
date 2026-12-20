//! Local Discord desktop IPC. Only predefined activity labels can leave the game.
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Value, json};

const APP_ID: &str = "1584182157343985716";
const RETRY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Activity {
    Launcher,
    Menu,
    Connecting,
    Singleplayer,
    Multiplayer,
    Hypixel(Option<Mode>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    BedWars,
    SkyWars,
    SkyBlock,
    Duels,
    BuildBattle,
    MurderMystery,
    ThePit,
    Arcade,
}

impl Activity {
    pub fn multiplayer(host: &str, title: &str) -> Self {
        let domain = host
            .trim()
            .split(':')
            .next()
            .unwrap_or("")
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if domain != "hypixel.net" && !domain.ends_with(".hypixel.net") {
            return Self::Multiplayer;
        }
        let mode = match title.trim().to_ascii_uppercase().as_str() {
            "BED WARS" | "BEDWARS" => Mode::BedWars,
            "SKYWARS" | "SKY WARS" => Mode::SkyWars,
            "SKYBLOCK" | "SKY BLOCK" => Mode::SkyBlock,
            "DUELS" => Mode::Duels,
            "BUILD BATTLE" => Mode::BuildBattle,
            "MURDER MYSTERY" => Mode::MurderMystery,
            "THE PIT" => Mode::ThePit,
            "ARCADE GAMES" => Mode::Arcade,
            _ => return Self::Hypixel(None),
        };
        Self::Hypixel(Some(mode))
    }

    fn payload(self, start: u64) -> Value {
        let game = "Muninn • 1.8.9";
        let (details, state) = match self {
            Self::Launcher => ("Active in Launcher", None),
            Self::Menu => (game, Some("In Main Menu")),
            Self::Connecting => (game, Some("Connecting")),
            Self::Singleplayer => (game, Some("Singleplayer")),
            Self::Multiplayer => (game, Some("Multiplayer")),
            Self::Hypixel(None) => (game, Some("Hypixel")),
            Self::Hypixel(Some(mode)) => (
                match mode {
                    Mode::BedWars => "Playing Bed Wars",
                    Mode::SkyWars => "Playing SkyWars",
                    Mode::SkyBlock => "Playing SkyBlock",
                    Mode::Duels => "Playing Duels",
                    Mode::BuildBattle => "Playing Build Battle",
                    Mode::MurderMystery => "Playing Murder Mystery",
                    Mode::ThePit => "Playing The Pit",
                    Mode::Arcade => "Playing Arcade Games",
                },
                Some("Hypixel • 1.8.9"),
            ),
        };
        let mut value = json!({
            "type":0, "details":details, "timestamps":{"start":start},
            "assets":{"large_image":"https://valkclient.com/assets/current/va.png","large_text":"VALK"},
            "buttons":[{"label":"Download VALK","url":"https://valkclient.com/"}]
        });
        if let Some(state) = state {
            value["state"] = state.into();
        }
        value
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Privacy {
    discord_rpc: bool,
    discord_hypixel: bool,
}

impl Privacy {
    fn visible(&self, activity: Activity) -> Option<Activity> {
        self.discord_rpc.then_some(match activity {
            Activity::Hypixel(_) if !self.discord_hypixel => Activity::Multiplayer,
            _ => activity,
        })
    }
}

/// Dropping this handle wakes the worker to clear its own process's activity.
pub struct Presence {
    tx: mpsc::Sender<Activity>,
    last: Activity,
    next_sample: f64,
}

impl Presence {
    pub fn launcher() -> Self {
        Self::start(Activity::Launcher, None)
    }

    pub fn game() -> Option<Self> {
        let config = std::env::var_os("VALK_DISCORD_CONFIG")?;
        Some(Self::start(Activity::Menu, Some(PathBuf::from(config))))
    }

    fn start(initial: Activity, config: Option<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("discord-ipc".into())
            .spawn(move || worker(rx, initial, config));
        Self {
            tx,
            last: initial,
            next_sample: 0.0,
        }
    }

    pub fn sample(&mut self, elapsed: f64, current: impl FnOnce() -> Activity) {
        if elapsed < self.next_sample {
            return;
        }
        self.next_sample = elapsed + 1.0;
        let activity = current();
        if self.last != activity {
            self.last = activity;
            let _ = self.tx.send(activity);
        }
    }
}

fn worker(rx: mpsc::Receiver<Activity>, mut activity: Activity, config: Option<PathBuf>) {
    let start = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut privacy = Privacy {
        discord_rpc: config.is_none(),
        ..Privacy::default()
    };
    let mut modified = None;
    let mut next_read = Instant::now();
    let mut retry = next_read;
    let mut client = None;
    loop {
        let now = Instant::now();
        if let Some(path) = &config
            && now >= next_read
        {
            // Launcher replaces the config atomically. Re-read only on change.
            let stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            if stamp.is_none() {
                privacy = Privacy::default();
                modified = None;
            } else if stamp != modified {
                let saved = std::fs::read(path)
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok());
                modified = saved.as_ref().and(stamp);
                privacy = saved.unwrap_or_default();
            }
            next_read = now + Duration::from_secs(2);
        }
        if let Some(visible) = privacy.visible(activity) {
            if client.is_none() && now >= retry {
                client = connect().and_then(Ipc::handshake).ok();
                retry = now + RETRY;
            }
            if let Some(ipc) = &mut client
                && ipc.update(visible, start).is_err()
            {
                client = None;
                retry = now + RETRY;
            }
        } else if let Some(mut ipc) = client.take() {
            ipc.clear();
            retry = now;
        }
        let wait = if client.is_some() {
            Duration::from_millis(250)
        } else {
            Duration::from_secs(2)
        };
        match rx.recv_timeout(wait) {
            Ok(next) => activity = next,
            Err(RecvTimeoutError::Timeout) => (),
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(mut ipc) = client {
                    ipc.clear();
                }
                break;
            }
        }
    }
}

#[cfg(windows)]
struct Pipe(std::fs::File);

#[cfg(windows)]
fn connect() -> io::Result<Pipe> {
    use std::os::windows::fs::OpenOptionsExt;
    for i in 0..10 {
        if let Ok(file) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(0) // SECURITY_ANONYMOUS
            .open(format!(r"\\.\pipe\discord-ipc-{i}"))
        {
            return Ok(Pipe(file));
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

#[cfg(windows)]
impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        use std::{os::windows::io::AsRawHandle, ptr::null_mut};
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        let mut available = 0;
        // SAFETY: this worker owns the live File and the byte count is writable.
        if unsafe {
            PeekNamedPipe(
                self.0.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if available == 0 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.0.read(buf)
    }
}

#[cfg(windows)]
impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(unix)]
fn connect() -> io::Result<std::os::unix::net::UnixStream> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    for i in 0..10 {
        if let Ok(socket) =
            std::os::unix::net::UnixStream::connect(dir.join(format!("discord-ipc-{i}")))
        {
            socket.set_nonblocking(true)?;
            return Ok(socket);
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

struct Ipc<T> {
    stream: T,
    buffer: Vec<u8>,
    ready: bool,
    deadline: Instant,
    sent: Option<Activity>,
    nonce: u64,
}

impl<T: Read + Write> Ipc<T> {
    fn handshake(stream: T) -> io::Result<Self> {
        let mut ipc = Self {
            stream,
            buffer: Vec::new(),
            ready: false,
            deadline: Instant::now() + Duration::from_secs(5),
            sent: None,
            nonce: 0,
        };
        ipc.write(0, &json!({"v":1, "client_id":APP_ID}))?;
        Ok(ipc)
    }

    fn write(&mut self, opcode: u32, data: &Value) -> io::Result<()> {
        let body = serde_json::to_vec(data)?;
        let mut frame = Vec::with_capacity(body.len() + 8);
        frame.extend(opcode.to_le_bytes());
        frame.extend((body.len() as u32).to_le_bytes());
        frame.extend(body);
        self.stream.write_all(&frame)
    }

    fn set(&mut self, value: Value) -> io::Result<()> {
        self.nonce += 1;
        self.write(
            1,
            &json!({
                "cmd":"SET_ACTIVITY", "args":{"pid":std::process::id(), "activity":value},
                "nonce":self.nonce.to_string()
            }),
        )
    }

    fn clear(&mut self) {
        if self.sent.take().is_some() {
            let _ = self.set(Value::Null);
        }
    }

    fn receive(&mut self) -> io::Result<()> {
        let mut buf = [0; 4096];
        match self.stream.read(&mut buf) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => self.buffer.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
            Err(e) => return Err(e),
        }
        while self.buffer.len() >= 8 {
            let code = u32::from_le_bytes(self.buffer[..4].try_into().unwrap());
            let len = u32::from_le_bytes(self.buffer[4..8].try_into().unwrap()) as usize;
            if len > 65536 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if self.buffer.len() < 8 + len {
                break;
            }
            let data: Value = serde_json::from_slice(&self.buffer[8..8 + len])?;
            self.buffer.drain(..8 + len);
            match code {
                1 if data["evt"] == "READY" => self.ready = true,
                1 if data["evt"] == "ERROR" => return Err(io::ErrorKind::InvalidData.into()),
                2 => return Err(io::ErrorKind::ConnectionAborted.into()),
                3 => self.write(4, &data)?,
                _ => (),
            }
        }
        if !self.ready && Instant::now() >= self.deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }

    fn update(&mut self, activity: Activity, start: u64) -> io::Result<()> {
        self.receive()?;
        if self.ready && self.sent != Some(activity) {
            self.set(activity.payload(start))?;
            self.sent = Some(activity);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_hypixel_modes_can_be_shared() {
        let bed = Activity::multiplayer("MC.Hypixel.net.:25565", "Bed Wars");
        assert_eq!(bed, Activity::Hypixel(Some(Mode::BedWars)));
        for host in ["192.168.0.1", "nothypixel.net", "hypixel.net.invalid"] {
            assert_eq!(
                Activity::multiplayer(host, "Bed Wars"),
                Activity::Multiplayer
            );
        }
        let unknown = Activity::multiplayer("hypixel.net", "Secret username");
        assert_eq!(unknown, Activity::Hypixel(None));
        let mut flags: Privacy = serde_json::from_str("{}").unwrap();
        assert_eq!(flags.visible(bed), None);
        flags.discord_rpc = true;
        assert_eq!(flags.visible(bed), Some(Activity::Multiplayer));
        flags.discord_hypixel = true;
        let payload = flags.visible(bed).unwrap().payload(100);
        assert_eq!(payload["details"], "Playing Bed Wars");
        assert_eq!(payload["state"], "Hypixel • 1.8.9");
        flags.discord_rpc = false;
        assert_eq!(flags.visible(bed), None);
    }

    #[derive(Default)]
    struct Mock {
        input: Vec<u8>,
        output: Vec<u8>,
    }
    impl Read for Mock {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.input.is_empty() {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let n = self.input.as_slice().read(buf)?;
            self.input.drain(..n);
            Ok(n)
        }
    }
    impl Write for Mock {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.output.write(b)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Mock {
        fn take_frame(&mut self, opcode: u32) -> Value {
            let frame = std::mem::take(&mut self.output);
            assert_eq!(frame[..4], opcode.to_le_bytes());
            assert_eq!(frame[4..8], ((frame.len() - 8) as u32).to_le_bytes());
            serde_json::from_slice(&frame[8..]).unwrap()
        }
    }

    #[test]
    fn ipc_waits_for_ready_and_only_sends_changes() {
        let mut ipc = Ipc::handshake(Mock::default()).unwrap();
        assert_eq!(ipc.stream.take_frame(0), json!({"v":1, "client_id":APP_ID}));
        ipc.write(1, &json!({"cmd":"DISPATCH","evt":"READY"}))
            .unwrap();
        ipc.stream.input = ipc.stream.output.drain(..6).collect();
        ipc.update(Activity::Launcher, 123).unwrap();
        ipc.stream.input = std::mem::take(&mut ipc.stream.output);
        ipc.update(Activity::Launcher, 123).unwrap();
        let launch = ipc.stream.take_frame(1);
        assert_eq!(launch["cmd"], "SET_ACTIVITY");
        assert_eq!(launch["args"]["pid"], std::process::id());
        assert_eq!(launch["args"]["activity"]["details"], "Active in Launcher");
        ipc.update(Activity::Launcher, 123).unwrap();
        assert!(ipc.stream.output.is_empty());
        for activity in [
            Activity::Menu,
            Activity::Singleplayer,
            Activity::Multiplayer,
        ] {
            ipc.update(activity, 123).unwrap();
            assert_eq!(
                ipc.stream.take_frame(1)["args"]["activity"],
                activity.payload(123)
            );
        }
        ipc.write(3, &json!({"ping":2})).unwrap();
        ipc.stream.input = std::mem::take(&mut ipc.stream.output);
        ipc.update(Activity::Multiplayer, 123).unwrap();
        assert_eq!(ipc.stream.take_frame(4), json!({"ping":2}));
        ipc.clear();
        assert_eq!(ipc.stream.take_frame(1)["args"]["activity"], Value::Null);
        ipc.stream.input = vec![1, 0, 0, 0, 255, 255, 255, 255];
        assert_eq!(
            ipc.receive().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    #[ignore = "requires Discord desktop running, handshake only"]
    fn desktop_handshake() {
        let mut ipc = Ipc::handshake(connect().unwrap()).unwrap();
        while !ipc.ready {
            std::thread::sleep(Duration::from_millis(50));
            ipc.receive().unwrap();
        }
        assert_eq!(ipc.nonce, 0);
    }
}
