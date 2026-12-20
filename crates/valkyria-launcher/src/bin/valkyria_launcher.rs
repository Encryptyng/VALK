//! Native desktop launcher. Only the optional Microsoft redirect uses a temporary loopback socket.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use valkyria_auth::live_oauth::{
    AccountStore, CurlHttpTransport, DeviceTokenPollOutcome, LiveAuthClient, MinecraftAccount,
    PkceChallenge, default_machine_cache_key,
};
use valkyria_core::game_paths::{GamePaths, minecraft_dir};
use valkyria_launcher::discover_189_installs;
use serde::{Deserialize, Serialize};

#[path = "../desktop/history.rs"]
mod history;
#[path = "../desktop/counters.rs"]
mod counters;
#[path = "../desktop/install.rs"]
mod install;
#[path = "../desktop/login.rs"]
mod login;
#[path = "../desktop/view.rs"]
mod view;

type Outcome<T> = Result<T, String>;
const LAUNCHER_CONFIG_REL: &str = ".local/launcher_config.json";
const AUTH_CACHE_REL: &str = ".local/auth_cache.json";
const MAX_LOG_LINES: usize = 2000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedServer {
    name: String,
    address: String,
}

// The old "graphics_backend" preference was retired. Only the new picker
// changes game launches, so an old software or GL override cannot resurface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum GameRenderer {
    #[cfg(not(target_os = "linux"))]
    Auto,
    #[cfg(not(target_os = "macos"))]
    Vulkan,
    #[cfg(windows)]
    Dx12,
    #[cfg(windows)]
    #[default]
    #[serde(other)]
    VulkanFast,
    #[cfg(target_os = "macos")]
    #[default]
    #[serde(other)]
    Metal,
    #[cfg(target_os = "linux")]
    #[default]
    #[serde(other)]
    Auto,
}

impl GameRenderer {
    const CHOICES: &'static [Self] = &[
        #[cfg(windows)]
        Self::VulkanFast,
        #[cfg(target_os = "macos")]
        Self::Metal,
        #[cfg(not(target_os = "macos"))]
        Self::Vulkan,
        #[cfg(windows)]
        Self::Dx12,
        Self::Auto,
    ];

    fn label(self) -> &'static str {
        match self {
            #[cfg(windows)]
            Self::VulkanFast => "Vulkan Fast",
            #[cfg(target_os = "macos")]
            Self::Metal => "Metal",
            #[cfg(not(target_os = "macos"))]
            Self::Vulkan => "Vulkan (wgpu)",
            #[cfg(windows)]
            Self::Dx12 => "DirectX 12 (wgpu)",
            Self::Auto => "Auto (wgpu)",
        }
    }

    fn description(self) -> &'static str {
        match self {
            #[cfg(windows)]
            Self::VulkanFast => "Optimized Vulkan path. Default.",
            #[cfg(target_os = "macos")]
            Self::Metal => "Native graphics on macOS.",
            #[cfg(not(target_os = "macos"))]
            Self::Vulkan => "Standard Vulkan rendering.",
            #[cfg(windows)]
            Self::Dx12 => "Use DirectX 12 on Windows.",
            Self::Auto => "Let wgpu choose the graphics API.",
        }
    }

    fn uses_vulkan_device(self) -> bool {
        self.backend().0 == "vulkan"
    }

    fn backend(self) -> (&'static str, &'static str) {
        match self {
            #[cfg(windows)]
            Self::VulkanFast => ("vulkan", "1"),
            #[cfg(not(target_os = "macos"))]
            Self::Vulkan => ("vulkan", "0"),
            #[cfg(windows)]
            Self::Dx12 => ("dx12", "0"),
            #[cfg(target_os = "macos")]
            Self::Metal => ("metal", "0"),
            Self::Auto => ("auto", "0"),
        }
    }

    fn apply(self, cmd: &mut Command, vulkan_gpu: &str) {
        let (backend, fast) = self.backend();
        cmd.env("VALKYRIA_BACKEND", backend)
            .env("VALKYRIA_VK_FAST", fast);
        if self.uses_vulkan_device() && !vulkan_gpu.is_empty() {
            cmd.env(valkyria_core::gpu::DEVICE_ENV, vulkan_gpu);
        } else {
            cmd.env_remove(valkyria_core::gpu::DEVICE_ENV);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct LauncherConfig {
    active_account_id: Option<String>,
    signed_out: bool,
    agreement_revision: String,
    agreement_accepted_at: u64,
    theme: view::Theme,
    snowfall: bool,
    holiday_background: bool,
    match_game_scene: bool,
    night_background: bool,
    /// Retained for old profiles. The launcher never connects to these addresses.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    servers: Vec<SavedServer>,
    /// Path to Minecraft 1.8.9 client jar (relative to root or absolute).
    client_jar: String,
    /// Optional custom Mojang-approved Azure App Client ID for localhost PKCE redirect OAuth2.
    azure_client_id: String,
    /// Low-Memory / Older PC mode (`VALKYRIA_LOW_MEM=1`): uses 4x smaller VRAM slabs & arenas.
    low_memory_mode: bool,
    /// Lighter rendering, independent of adapter selection and memory allocation.
    weak_gpu_mode: bool,
    game_renderer: GameRenderer,
    /// Empty keeps Vulkan's automatic high-performance selection.
    #[serde(skip_serializing_if = "String::is_empty")]
    vulkan_gpu: String,
    animate_background: bool,
    minimal_background: bool,
    start_maximized: bool,
    open_logs_on_launch: bool,
    minimize_on_launch: bool,
    share_launch_counts: bool,
    share_online: bool,
    discord_rpc: bool,
    discord_hypixel: bool,
    show_character: bool,
    use_player_skin: bool,
    // Retain retired launcher preferences on disk when saving unrelated account settings.
    #[serde(flatten)]
    legacy: std::collections::BTreeMap<String, serde_json::Value>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            active_account_id: None,
            signed_out: false,
            agreement_revision: String::new(),
            agreement_accepted_at: 0,
            theme: view::Theme::Black,
            snowfall: true,
            holiday_background: true,
            match_game_scene: true,
            night_background: false,
            servers: Vec::new(),
            client_jar: String::new(),
            azure_client_id: String::new(),
            low_memory_mode: false,
            weak_gpu_mode: false,
            game_renderer: GameRenderer::default(),
            vulkan_gpu: String::new(),
            animate_background: true,
            minimal_background: false,
            start_maximized: false,
            open_logs_on_launch: false,
            minimize_on_launch: false,
            share_launch_counts: true,
            share_online: true,
            discord_rpc: false,
            discord_hypixel: false,
            show_character: true,
            use_player_skin: true,
            legacy: Default::default(),
        }
    }
}

const CLIENT_BIN_NAME: &str = if cfg!(windows) {
    "valkyria-muninn.exe"
} else {
    "valkyria-muninn"
};

// AppImage mounts and signed .app bundles are read-only. Keep login and
// preferences under a private per-user directory across upgrades.
#[cfg(unix)]
fn data_root(home: &Path, xdg: Option<PathBuf>) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/VALK")
    } else {
        xdg.filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"))
            .join("valk")
    }
}

#[cfg(unix)]
fn detect_root_dir() -> PathBuf {
    use std::os::unix::fs::DirBuilderExt;
    let home = std::env::var_os("HOME").map(PathBuf::from)
        .filter(|p| p.is_absolute()).expect("A home directory is required");
    let root = data_root(&home, std::env::var_os("XDG_DATA_HOME").map(PathBuf::from));
    fs::DirBuilder::new().recursive(true).mode(0o700)
        .create(root.join(".local")).expect("Cannot create VALK user directory");
    root
}

#[cfg(windows)]
fn detect_root_dir() -> PathBuf {
    // Desktop shortcuts may start in an arbitrary working directory.
    let exe = std::env::current_exe().expect("launcher path");
    let bin = exe.parent().expect("launcher directory");
    if let Some(repo) = bin.parent().and_then(Path::parent)
        && bin.parent().is_some_and(|p| p.ends_with("target"))
        && repo.join("Cargo.toml").is_file()
    {
        return repo.to_owned();
    }
    bin.to_owned()
}

#[cfg(unix)]
fn find_client_binary(_: &Path) -> Option<(PathBuf, &'static str)> {
    // Never start a client from writable game data or the working directory.
    let sibling = std::env::current_exe().ok()?.with_file_name(CLIENT_BIN_NAME);
    sibling.is_file().then_some((sibling, "Bundled"))
}

#[cfg(windows)]
fn find_client_binary(root_dir: &Path) -> Option<(PathBuf, &'static str)> {
    let installed = root_dir.join(CLIENT_BIN_NAME);
    if installed.is_file() {
        return Some((installed, "Release"));
    }
    let release = root_dir
        .join("target")
        .join("release")
        .join(CLIENT_BIN_NAME);
    if release.exists() {
        return Some((release, "Release Fat-LTO"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(CLIENT_BIN_NAME);
        if sibling.exists() {
            return Some((sibling, "Release"));
        }
    }
    let fast = root_dir.join("target").join("fast").join(CLIENT_BIN_NAME);
    if fast.exists() {
        return Some((fast, "Fast"));
    }
    let debug = root_dir.join("target").join("debug").join(CLIENT_BIN_NAME);
    if debug.exists() {
        return Some((debug, "Debug"));
    }
    None
}

fn count_shaderpacks(game: &Path) -> usize {
    fs::read_dir(game.join("shaderpacks"))
        .ok()
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| {
                    let p = e.path();
                    p.is_dir()
                        || p.extension()
                            .and_then(|x| x.to_str())
                            .is_some_and(|x| x.eq_ignore_ascii_case("zip"))
                })
                .count()
        })
        .unwrap_or(0)
}

fn open_folder_in_explorer(path: &Path) {
    let _ = fs::create_dir_all(path);
    #[cfg(windows)]
    {
        let _ = Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    let _ = Command::new("/usr/bin/open").arg(path).spawn();
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("xdg-open").arg(path).spawn();
    }
}

fn save_account_store(root_dir: &Path, store: &AccountStore) -> Outcome<()> {
    store
        .save_encrypted(&root_dir.join(AUTH_CACHE_REL), &default_machine_cache_key())
        .map_err(|e| e.to_string())
}

#[derive(Clone)]
struct Profile {
    id: String,
    name: String,
    expired: bool,
}

impl LauncherConfig {
    fn load(root: &Path) -> Outcome<Self> {
        match fs::read_to_string(root.join(LAUNCHER_CONFIG_REL)) {
            Ok(raw) => {
                let parsed = serde_json::from_str::<serde_json::Value>(&raw).and_then(|mut data| {
                    // The old stock cabin predates the World/Alpine and character controls.
                    // Once saved, both keys are present and manual choices always win.
                    if let Some(fields) = data.as_object()
                        && !fields.contains_key("minimal_background")
                        && !fields.contains_key("show_character")
                        && data["theme"] == "black"
                        && data["holiday_background"] == true
                        && data["match_game_scene"] == false
                        && data["night_background"] == false
                    {
                        data["match_game_scene"] = true.into();
                    }
                    serde_json::from_value::<Self>(data)
                });
                let mut cfg = parsed.map_err(|e| format!("Invalid launcher settings: {e}"))?;
                cfg.active_account_id = cfg.active_account_id.filter(|id| id.starts_with("ms:"));
                if cfg.client_jar == "client.zip" {
                    cfg.client_jar.clear();
                }
                Ok(cfg)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn save(&self, root: &Path) -> Outcome<()> {
        let path = root.join(LAUNCHER_CONFIG_REL);
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(
            &temp,
            serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        fs::rename(temp, path).map_err(|e| format!("Could not save preferences: {e}"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Level {
    Info,
    Warn,
    Error,
}
impl Level {
    fn detect(msg: &str) -> Self {
        for token in msg
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .take(14)
        {
            match token {
                "ERROR" | "FATAL" | "PANIC" | "panicked" => return Self::Error,
                "WARNING" | "WARN" => return Self::Warn,
                "INFO" | "DEBUG" | "TRACE" => return Self::Info,
                _ => {}
            }
        }
        Self::Info
    }
}
struct Entry {
    elapsed: Duration,
    level: Level,
    msg: String,
}
#[derive(Default)]
struct Tail {
    partial: Vec<u8>,
}
impl Tail {
    // Limit both the per-frame read and the longest displayed line. Keep split UTF-8 bytes together.
    fn read(
        &mut self,
        reader: &mut impl BufRead,
        finished: bool,
    ) -> std::io::Result<(Vec<String>, bool)> {
        let mut batch = Vec::new();
        let mut budget = 128 * 1024;
        while budget > 0 && batch.len() < 512 {
            let buf = reader.fill_buf()?;
            if buf.is_empty() {
                if finished && !self.partial.is_empty() {
                    batch.push(self.flush());
                }
                return Ok((batch, true));
            }
            let buf = &buf[..buf.len().min(budget).min(16384 - self.partial.len())];
            let end = buf.iter().position(|&b| b == b'\n');
            let n = end.map_or(buf.len(), |i| i + 1);
            self.partial.extend_from_slice(&buf[..n]);
            reader.consume(n);
            budget -= n;
            if end.is_some() || self.partial.len() == 16384 {
                batch.push(self.flush());
            }
        }
        Ok((batch, false))
    }
    fn flush(&mut self) -> String {
        let msg = String::from_utf8_lossy(&self.partial)
            .trim_end_matches(['\r', '\n'])
            .to_owned();
        self.partial.clear();
        msg
    }
}
struct Game {
    child: Child,
    output: BufReader<File>,
    tail: Tail,
}
fn game_command(
    exe: &Path,
    root: &Path,
    config: &LauncherConfig,
    paths: &GamePaths,
) -> Outcome<Command> {
    let uuid = config
        .active_account_id
        .as_deref()
        .and_then(|id| id.strip_prefix("ms:"))
        .filter(|id| !id.is_empty())
        .ok_or("Sign in with Microsoft first.")?;
    if !paths.jar.is_file() {
        return Err("Minecraft 1.8.9 archive missing. Retry setup.".into());
    }
    let mut cmd = Command::new(exe);
    cmd.current_dir(root)
        .env("VALK_DISCORD_CONFIG", LAUNCHER_CONFIG_REL)
        .arg("--client-jar")
        .arg(&paths.jar)
        .arg("--gameDir")
        .arg(&paths.root)
        .arg("--assetsDir")
        .arg(&paths.assets)
        .args(["--online", "--account", uuid, "--menu"]);
    config.game_renderer.apply(&mut cmd, &config.vulkan_gpu);
    cmd.env(
        "VALK_MENU_THEME",
        match config.theme {
            view::Theme::Light => "light",
            view::Theme::Black => "black",
            _ => "violet",
        },
    )
    .env(
        "VALK_MENU_BACKGROUND",
        if config.match_game_scene || config.holiday_background {
            "Frost"
        } else {
            "Cologne"
        },
    );
    // The launcher and the game have independent Night controls. A new
    // Frost menu uses its own evening preset even with the launcher in daylight.
    if config.night_background {
        cmd.env("VALK_MENU_NIGHT", "1");
    }
    if config.weak_gpu_mode {
        cmd.env("VALK_WEAK_GPU", "1");
    } else {
        cmd.env_remove("VALK_WEAK_GPU");
    }
    if config.low_memory_mode {
        cmd.env("VALKYRIA_LOW_MEM", "1");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    Ok(cmd)
}

impl Game {
    fn start(root: &Path, config: &LauncherConfig, paths: &GamePaths) -> Outcome<Self> {
        let (exe, _) = find_client_binary(root).ok_or("Client executable missing.")?;
        Self::spawn(root, game_command(&exe, root, config, paths)?)
    }
    fn spawn(root: &Path, mut cmd: Command) -> Outcome<Self> {
        // A file keeps the game's stdout valid even after the launcher closes.
        let path = root.join(".local/game-output.log");
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let file = File::create(&path).map_err(|e| e.to_string())?;
        let output = BufReader::new(File::open(&path).map_err(|e| e.to_string())?);
        cmd.stdin(Stdio::null())
            .stderr(file.try_clone().map_err(|e| e.to_string())?)
            .stdout(file);
        let child = cmd.spawn().map_err(|e| format!("Launch failed: {e}"))?;
        Ok(Self {
            child,
            output,
            tail: Tail::default(),
        })
    }
}

struct Session {
    root: PathBuf,
    cfg: LauncherConfig,
    accounts: Option<AccountStore>,
    profiles: Vec<Profile>,
    game: Option<Game>,
    online: Option<counters::Online>,
    presence: Option<valkyria_launcher::presence::Presence>,
    history: history::History,
    logs: VecDeque<Entry>,
    started: Instant,
    login: Option<login::Login>,
    launch_pending: bool,
    game_root: PathBuf,
    setup: Option<install::Job>,
    setup_error: Option<String>,
    play_after_setup: bool,
    ready: bool,
    notice: Option<(String, bool, Instant)>,
    can_save: bool,
    last_exit: Option<i32>,
}

impl Session {
    fn new(root: PathBuf, preview: bool) -> Self {
        let settings = if preview {
            Ok(LauncherConfig::default())
        } else {
            LauncherConfig::load(&root)
        };
        let cache = if preview {
            Ok(AccountStore::new())
        } else {
            AccountStore::load_encrypted_or_default(
                &root.join(AUTH_CACHE_REL),
                &default_machine_cache_key(),
            )
        };
        let error = settings.as_ref().err().cloned().or_else(|| {
            cache
                .as_ref()
                .err()
                .map(|_| "Could not open the Microsoft account store.".into())
        });
        let (history, skipped) = history::History::new(&root, preview);
        let game_root = minecraft_dir().unwrap_or_else(|| root.join(".minecraft"));
        let can_save = settings.is_ok() && !preview;
        let cfg = settings.unwrap_or_default();
        let mut session = Self {
            history,
            root,
            can_save,
            cfg,
            accounts: cache.ok(),
            profiles: vec![],
            game: None,
            online: None,
            presence: None,
            logs: VecDeque::new(),
            started: Instant::now(),
            login: None,
            launch_pending: false,
            game_root,
            setup: None,
            setup_error: None,
            play_after_setup: false,
            ready: false,
            notice: None,
            last_exit: None,
        };
        session.sync_profiles();
        if let Some(e) = error {
            session.error(e);
        }
        if skipped > 0 {
            session.log(format!(
                "WARN  Could not read {skipped} play history entries"
            ));
        }
        session.log("Launcher ready".into());
        session.log(format!(
            "Muninn  /  Minecraft 1.8.9  /  {}  /  weak GPU = {}  /  low memory = {}",
            session.cfg.game_renderer.label(), session.cfg.weak_gpu_mode, session.cfg.low_memory_mode
        ));
        if find_client_binary(&session.root).is_none() {
            session.log("WARN  Game executable missing".into());
        } else {
            session.log("Game executable found".into());
        }
        session
    }
    fn sync_profiles(&mut self) {
        self.profiles.clear();
        if let Some(store) = &self.accounts {
            for a in store.accounts() {
                self.profiles.push(Profile {
                    id: format!("ms:{}", a.uuid),
                    name: a.username.clone(),
                    expired: a.is_expired(),
                });
            }
        }
        if self.cfg.signed_out {
            self.cfg.active_account_id = None;
        } else if self.active().is_none() {
            self.cfg.active_account_id = self
                .accounts
                .as_ref()
                .and_then(|s| s.active_account())
                .map(|a| format!("ms:{}", a.uuid))
                .or_else(|| self.profiles.first().map(|p| p.id.clone()));
        }
    }
    fn active(&self) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| Some(&p.id) == self.cfg.active_account_id.as_ref())
    }
    fn log(&mut self, msg: String) {
        self.record(Level::detect(&msg), msg);
    }
    fn record(&mut self, level: Level, msg: String) {
        if self.logs.len() >= MAX_LOG_LINES {
            self.logs.pop_front();
        }
        self.logs.push_back(Entry {
            elapsed: self.started.elapsed(),
            level,
            msg,
        });
    }
    fn error(&mut self, e: String) {
        self.record(Level::Error, e.clone());
        self.notice = Some((e, true, Instant::now()));
    }
    fn notify(&mut self, msg: &str) {
        self.log(msg.into());
        self.notice = Some((msg.into(), false, Instant::now()));
    }
    fn save(&mut self) -> Outcome<()> {
        if !self.can_save {
            return Err("Cannot write launcher settings.".into());
        }
        self.cfg.save(&self.root)
    }
    fn update_store(
        &mut self,
        change: impl FnOnce(&mut AccountStore) -> Outcome<()>,
    ) -> Outcome<()> {
        let mut store = self
            .accounts
            .clone()
            .ok_or("Account cache is unavailable.")?;
        change(&mut store)?;
        save_account_store(&self.root, &store)?;
        self.accounts = Some(store);
        Ok(())
    }
    fn select(&mut self, id: String) -> Outcome<()> {
        let uuid = id
            .strip_prefix("ms:")
            .ok_or("Microsoft account required.")?;
        self.update_store(|s| {
            s.switch_account(uuid)
                .map(|_| ())
                .map_err(|e| e.to_string())
        })?;
        self.cfg.signed_out = false;
        self.cfg.active_account_id = Some(id);
        self.save()
    }
    fn remove(&mut self, id: &str) -> Outcome<()> {
        let uuid = id
            .strip_prefix("ms:")
            .ok_or("Microsoft account required.")?;
        self.update_store(|s| {
            s.remove_account(uuid)
                .map(|_| ())
                .map_err(|e| e.to_string())
        })?;
        if self.cfg.active_account_id.as_deref() == Some(id) {
            self.cfg.signed_out = true;
        }
        self.sync_profiles();
        self.save()
    }
    fn refresh(&mut self, id: &str) -> Outcome<()> {
        let acct = self
            .accounts
            .as_ref()
            .and_then(|s| s.account_by_uuid(id.trim_start_matches("ms:")))
            .ok_or("Sign in again.")?;
        self.login = Some(login::Login::refresh(acct.clone()));
        Ok(())
    }
    fn sign_in(&mut self) {
        let id = self.cfg.azure_client_id.trim();
        self.login = Some(login::Login::sign_in(
            (!id.is_empty()).then(|| id.to_owned()),
        ));
    }
    fn launch(&mut self) -> Outcome<()> {
        if self.game.is_some() || self.login.is_some() || self.setup.is_some() {
            return Err("Finish the current session first.".into());
        }
        let id = self.active().ok_or("Sign in with Microsoft.")?.id.clone();
        let uuid = id
            .strip_prefix("ms:")
            .ok_or("Microsoft account required.")?;
        let acct = self
            .accounts
            .as_ref()
            .and_then(|s| s.account_by_uuid(uuid))
            .ok_or("Sign in again.")?;
        if acct.is_expired() {
            self.refresh(&id)?;
            self.launch_pending = true;
            return Ok(());
        }
        acct.to_account_session().map_err(|_| "Sign in again.")?;
        if find_client_binary(&self.root).is_none() {
            return Err("Client missing. Run VALK Setup again.".into());
        }
        self.prepare(true);
        Ok(())
    }
    fn prepare(&mut self, play: bool) {
        if self.active().is_none() || self.setup.is_some() || self.game.is_some() {
            return;
        }
        self.last_exit = None;
        self.setup_error = None;
        self.play_after_setup = play;
        self.setup = Some(install::Job::start(
            self.root.clone(),
            self.game_root.clone(),
            self.cfg.client_jar.clone(),
        ));
        self.log("Checking Minecraft 1.8.9 files".into());
    }
    fn start_game(&mut self, paths: &GamePaths, ctx: &egui::Context) -> Outcome<()> {
        let account = self
            .active()
            .and_then(|p| p.id.strip_prefix("ms:"))
            .and_then(|uuid| self.accounts.as_ref()?.account_by_uuid(uuid))
            .ok_or("Sign in again.")?;
        if account.is_expired() {
            return self.launch();
        }
        let mut launch_cfg = self.cfg.clone();
        launch_cfg.theme = self.cfg.theme.resolve(ctx.system_theme());
        let game = Game::start(&self.root, &launch_cfg, paths)?;
        self.history.start(&self.root, game.child.id());
        self.presence = None;
        self.game = Some(game);
        counters::outcome(self.cfg.share_launch_counts, true);
        if self.cfg.minimize_on_launch {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        self.log(format!("Starting VALK Muninn 1.8.9 · {}", launch_cfg.game_renderer.label()));
        Ok(())
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(job) = &mut self.setup
            && let Some(result) = job.poll()
        {
            let play = self.play_after_setup;
            self.setup = None;
            let result = result.and_then(|paths| {
                self.ready = true;
                self.log("Minecraft 1.8.9 files verified".into());
                if play {
                    self.start_game(&paths, ctx)?;
                } else {
                    self.notify("Game files ready");
                }
                Ok(())
            });
            if let Err(e) = result {
                self.ready = false;
                if play { counters::outcome(self.cfg.share_launch_counts, false); }
                self.setup_error = Some(e.clone());
                self.record(Level::Error, e);
            }
        }
        if let Some(login) = &mut self.login
            && let Some(result) = login.poll(ctx)
        {
            let refresh = login.refreshing;
            self.login = None;
            let pending = std::mem::take(&mut self.launch_pending);
            let result = result.and_then(|acct| {
                let id = format!("ms:{}", acct.uuid);
                self.update_store(|s| {
                    if refresh {
                        s.upsert_account(acct)
                    } else {
                        s.upsert_and_select(acct)
                    }
                    .map_err(|e| e.to_string())
                })?;
                if !refresh {
                    self.cfg.signed_out = false;
                    self.cfg.active_account_id = Some(id);
                    self.save()?;
                }
                self.sync_profiles();
                if !refresh {
                    self.setup_error = None;
                }
                self.notify(if refresh {
                    "Account refreshed"
                } else {
                    "Signed in"
                });
                if pending {
                    self.launch()?;
                }
                Ok(())
            });
            if let Err(e) = result {
                self.error(e);
            }
        }
        if let Some(g) = &mut self.game {
            let exit = g.child.try_wait();
            let done = matches!(exit, Ok(Some(_)));
            let saved = self.history.tick(done || exit.is_err());
            match g.tail.read(&mut g.output, done) {
                Ok((lines, drained)) => {
                    for line in lines {
                        self.log(line);
                    }
                    if !drained {
                        ctx.request_repaint();
                        if done {
                            return;
                        }
                    }
                }
                Err(e) => {
                    if self
                        .logs
                        .back()
                        .is_none_or(|last| !last.msg.starts_with("Log read failed"))
                    {
                        self.record(Level::Error, format!("Log read failed: {e}"));
                    }
                }
            }
            if let Err(e) = saved {
                self.error(format!("Could not save playtime: {e}"));
            }
            match exit {
                Ok(Some(status)) => {
                    self.game = None;
                    let code = status.code().unwrap_or(-1);
                    self.last_exit = Some(code);
                    self.log(format!("Game exited ({code})"));
                    if !status.success() {
                        self.error("Game stopped unexpectedly. Open Logs for details.".into());
                    }
                }
                Err(e) => {
                    self.game = None;
                    self.error(e.to_string());
                }
                Ok(None) => {}
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--check-bundle") {
        let exe = find_client_binary(&detect_root_dir()).expect("Missing Muninn binary").0;
        let output = Command::new(exe).arg("--version").output().expect("Cannot start Muninn");
        assert!(output.status.success());
        let version = String::from_utf8(output.stdout).expect("Invalid client version");
        assert_eq!(version.trim(), concat!("VALK Muninn ", env!("CARGO_PKG_VERSION")));
        println!("{} / {}", version.trim(), GameRenderer::default().label());
        return Ok(());
    }
    view::run()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_out_does_not_silently_switch_to_another_account() {
        let root = std::env::temp_dir().join(format!("valk-logout-{}", std::process::id()));
        fs::create_dir_all(root.join(".local")).unwrap();
        let mut session = Session::new(root.clone(), true);
        session.can_save = true;
        let mut store = AccountStore::new();
        for n in 1..=2 {
            store
                .upsert_and_select(MinecraftAccount {
                    username: format!("Player{n}"),
                    uuid: format!("00000000-0000-0000-0000-{n:012}"),
                    access_token: "test-only".to_owned(),
                    refresh_token: None,
                    expires_at_unix: 1,
                    skin_url: None,
                    skin_variant: None,
                    provider: Default::default(),
                })
                .unwrap();
        }
        session.accounts = Some(store);
        session.sync_profiles();
        let active = session.active().unwrap().id.clone();
        session.remove(&active).unwrap();
        assert!(session.active().is_none());
        assert_eq!(session.profiles.len(), 1);
        let mut reopened = Session::new(root.clone(), false);
        assert!(reopened.active().is_none());
        assert!(reopened.cfg.signed_out);
        let next = reopened.profiles[0].id.clone();
        reopened.select(next.clone()).unwrap();
        assert!(!reopened.cfg.signed_out);
        assert_eq!(reopened.active().unwrap().id, next);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn legacy_accounts_cannot_launch_and_paths_are_explicit() {
        let root = std::env::temp_dir().join(format!("valk-args-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let paths = GamePaths::new(root.clone());
        fs::create_dir_all(paths.jar.parent().unwrap()).unwrap();
        File::create(&paths.jar).unwrap();
        let mut cfg = LauncherConfig::default();
        let exe = Path::new("client.exe");
        assert!(game_command(exe, &root, &cfg, &paths).is_err());
        cfg.active_account_id = Some("off:Alex".into());
        cfg.client_jar = "client.zip".to_owned();
        cfg.save(&root).unwrap();
        let mut cfg = LauncherConfig::load(&root).unwrap();
        assert!(cfg.active_account_id.is_none());
        assert!(cfg.client_jar.is_empty());
        cfg.active_account_id = Some("ms:example".into());
        assert!(cfg.vulkan_gpu.is_empty());
        let auto = game_command(exe, &root, &cfg, &paths).unwrap();
        assert!(auto.get_envs().any(|(k, v)| k == valkyria_core::gpu::DEVICE_ENV && v.is_none()));
        assert!(
            auto.get_envs()
                .any(|(k, v)| k == "VALK_WEAK_GPU" && v.is_none())
        );
        cfg.weak_gpu_mode = true;
        let weak = game_command(exe, &root, &cfg, &paths).unwrap();
        assert!(
            weak.get_envs()
                .any(|(k, v)| k == "VALK_WEAK_GPU" && v == Some("1".as_ref()))
        );
        assert!(
            !weak.get_envs()
                .any(|(k, v)| k == "VALKYRIA_LOW_MEM" && v.is_some())
        );
        cfg.weak_gpu_mode = false;
        cfg.vulkan_gpu = "1002:13c0:test-device".into();
        cfg.save(&root).unwrap();
        let mut cfg = LauncherConfig::load(&root).unwrap();
        assert_eq!(cfg.vulkan_gpu, "1002:13c0:test-device");
        cfg.low_memory_mode = true;
        let low_mem = game_command(exe, &root, &cfg, &paths).unwrap();
        assert!(
            low_mem
                .get_envs()
                .any(|(k, v)| k == "VALK_WEAK_GPU" && v.is_none())
        );
        cfg.weak_gpu_mode = true;
        cfg.legacy
            .insert("graphics_backend".into(), serde_json::json!("gl"));
        let cmd = game_command(exe, &root, &cfg, &paths).unwrap();
        let env_value = |key: &str| cmd.get_envs()
            .find_map(|(name, value)| (name == key).then_some(value).flatten())
            .and_then(|v| v.to_str());
        assert_eq!(env_value(valkyria_core::gpu::DEVICE_ENV), cfg.game_renderer.uses_vulkan_device().then_some(cfg.vulkan_gpu.as_str()));
        assert_eq!(env_value("VALK_WEAK_GPU"), Some("1"));
        assert_eq!(env_value("VALK_DISCORD_CONFIG"), Some(LAUNCHER_CONFIG_REL));
        assert_eq!(env_value("VALK_MENU_THEME"), Some("black"));
        assert_eq!(env_value("VALK_MENU_BACKGROUND"), Some("Frost"));
        assert_eq!(env_value("VALK_MENU_NIGHT"), None);
        let args = cmd.get_args().collect::<Vec<_>>();
        assert_eq!(args[1], paths.jar);
        assert_eq!(args[3], paths.root);
        assert_eq!(args[5], paths.assets);
        assert_eq!(&args[6..], ["--online", "--account", "example", "--menu"]);
        assert!(
            cmd.get_envs()
                .any(|(k, v)| k == "VALKYRIA_LOW_MEM" && v.unwrap() == "1")
        );
        assert!(
            cmd.get_envs()
                .any(|(k, v)| k == "VALKYRIA_BACKEND" && v.unwrap() == cfg.game_renderer.backend().0)
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tail_preserves_partial_utf8_and_final_lines() {
        let mut t = Tail::default();
        assert_eq!(
            t.read(&mut &b"first\r\n\xe2"[..], false).unwrap().0,
            ["first"]
        );
        assert_eq!(
            t.read(&mut &b"\x98\x83\nlast"[..], true).unwrap().0,
            ["☃", "last"]
        );
        let input = "line\n".repeat(900);
        let mut reader = input.as_bytes();
        let (batch, done) = t.read(&mut reader, true).unwrap();
        assert!(!done);
        assert_eq!(
            batch.len() + t.read(&mut reader, true).unwrap().0.len(),
            900
        );
        assert_eq!(
            Level::detect("[2026-12-01T11:04:13Z WARN client] msg"),
            Level::Warn
        );
        assert_eq!(Level::detect("thread 'main' panicked at"), Level::Error);
    }

    #[test]
    fn missing_appearance_fields_follow_first_run_defaults_without_resetting_user_choices() {
        let root = std::env::temp_dir().join(format!("valk-appearance-{}", std::process::id()));
        let path = root.join(LAUNCHER_CONFIG_REL);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let fresh = LauncherConfig::load(&root).unwrap();
        fs::write(&path, "{}").unwrap();
        let empty = LauncherConfig::load(&root).unwrap();
        assert_eq!(serde_json::to_value(empty).unwrap(), serde_json::to_value(fresh).unwrap());

        fs::write(&path, r#"{"theme":"black","holiday_background":true,"snowfall":true,
            "match_game_scene":false,"night_background":false,"use_player_skin":true,
            "weak_gpu_mode":true,"extra":42}"#).unwrap();
        let mut cfg = LauncherConfig::load(&root).unwrap();
        assert!(cfg.match_game_scene && !cfg.minimal_background && cfg.show_character);
        assert!(cfg.use_player_skin && cfg.weak_gpu_mode && cfg.snowfall);
        cfg.match_game_scene = false;
        cfg.show_character = false;
        cfg.minimal_background = true;
        cfg.save(&root).unwrap();
        let saved = LauncherConfig::load(&root).unwrap();
        assert!(!saved.match_game_scene && !saved.show_character && saved.minimal_background);
        assert_eq!(saved.legacy["extra"], 42);

        fs::write(&path, r#"{"theme":"black","holiday_background":false,
            "match_game_scene":false,"night_background":false}"#).unwrap();
        let city = LauncherConfig::load(&root).unwrap();
        assert!(!city.match_game_scene && !city.holiday_background);
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn desktop_data_is_independent_of_bundle_location() {
        let home = Path::new("/home/test user");
        let default_path = data_root(home, Some(PathBuf::from("relative")));
        let custom = data_root(home, Some(PathBuf::from("/tmp/test-data")));
        #[cfg(target_os = "macos")]
        {
            assert_eq!(default_path, home.join("Library/Application Support/VALK"));
            assert_eq!(custom, default_path);
            assert_eq!(GameRenderer::default().backend(), ("metal", "0"));
        }
        #[cfg(target_os = "linux")]
        {
            assert_eq!(default_path, home.join(".local/share/valk"));
            assert_eq!(custom, Path::new("/tmp/test-data/valk"));
            assert_eq!(GameRenderer::default().backend(), ("auto", "0"));
        }
    }

    #[test]
    fn renderer_controls_backend_fast_path_and_device_override_together() {
        for (renderer, backend, fast, gpu) in [
            #[cfg(target_os = "macos")]
            (GameRenderer::Metal, "metal", "0", None),
            #[cfg(windows)]
            (GameRenderer::VulkanFast, "vulkan", "1", Some("card")),
            #[cfg(not(target_os = "macos"))]
            (GameRenderer::Vulkan, "vulkan", "0", Some("card")),
            #[cfg(windows)]
            (GameRenderer::Dx12, "dx12", "0", None),
            (GameRenderer::Auto, "auto", "0", None),
        ] {
            let mut cmd = Command::new("client");
            renderer.apply(&mut cmd, "card");
            let env = |key: &str| cmd.get_envs()
                .find(|(name, _)| *name == key).unwrap().1.and_then(|s| s.to_str());
            assert_eq!(env("VALKYRIA_BACKEND"), Some(backend));
            assert_eq!(env("VALKYRIA_VK_FAST"), Some(fast));
            assert_eq!(env(valkyria_core::gpu::DEVICE_ENV), gpu);
        }
        let unknown: LauncherConfig = serde_json::from_str(r#"{"game_renderer":"unknown"}"#).unwrap();
        assert_eq!(unknown.game_renderer, GameRenderer::default());
    }

    #[test]
    fn retired_choices_survive_config_saves_without_driving_the_launcher() {
        let json = r#"{"presets":[{"name":"Classic"}],"graphics_backend":"dx12","launcher_scene":"summit","low_memory_mode":true}"#;
        let cfg: LauncherConfig = serde_json::from_str(json).unwrap();
        assert!(cfg.low_memory_mode && cfg.animate_background);
        assert!(!cfg.weak_gpu_mode);
        let saved = serde_json::to_value(cfg).unwrap();
        assert_eq!(saved["presets"][0]["name"], "Classic");
        assert_eq!(saved["launcher_scene"], "summit");
        let empty: LauncherConfig = serde_json::from_str("{}").unwrap();
        assert!(empty.legacy.is_empty());
    }

    #[test]
    fn live_output_before_and_after_process_exit() {
        // Use the test binary as a deterministic child, without starting a second game.
        const PROBE: &str = "VALKYRIA_LOG_PROBE";
        if let Some(dir) = std::env::var_os(PROBE) {
            let ready = PathBuf::from(dir).join("continue");
            eprintln!("WARN  before exit");
            let start = Instant::now();
            while !ready.exists() && start.elapsed() < Duration::from_secs(8) {
                thread::sleep(Duration::from_millis(10));
            }
            assert!(ready.exists());
            for n in 0..800 {
                println!("line {n}");
            }
            eprintln!("ERROR  last message");
            return;
        }
        let root = std::env::temp_dir().join(format!("launcher-logtest-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "tests::live_output_before_and_after_process_exit",
            "--nocapture",
        ])
        .env(PROBE, &root);
        let mut s = Session::new(root.clone(), true);
        s.game = Some(Game::spawn(&root, cmd).unwrap());
        let ctx = egui::Context::default();
        let start = Instant::now();
        let mut observed = false;
        while s.game.is_some() && start.elapsed() < Duration::from_secs(12) {
            s.poll(&ctx);
            if !observed
                && s.game.is_some()
                && s.logs
                    .iter()
                    .any(|e| e.level == Level::Warn && e.msg.contains("before exit"))
            {
                observed = true;
                File::create(root.join("continue")).unwrap();
                s.game.as_mut().unwrap().child.wait().unwrap();
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(observed);
        assert_eq!(s.last_exit, Some(0));
        assert!(
            s.logs
                .iter()
                .any(|e| e.level == Level::Error && e.msg.contains("last message"))
        );
        fs::remove_file(root.join("continue")).unwrap();
        fs::remove_file(root.join(".local/game-output.log")).unwrap();
        fs::remove_dir(root.join(".local")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
