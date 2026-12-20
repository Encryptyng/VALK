//! Vanilla Minecraft 1.8.9 `servers.dat` NBT persistence, saved singleplayer
//! world scanning (`level.dat`), and client startup screen flow state machine.
//!
//! Matches vanilla 1.8.9 client classes:
//! - `net.minecraft.client.multiplayer.ServerList` & `ServerData` (`servers.dat` uncompressed NBT)
//! - `net.minecraft.world.chunk.storage.AnvilSaveConverter` & `WorldInfo` (`saves/*/level.dat` GZip NBT)
//! - `net.minecraft.client.gui.{GuiMainMenu, GuiSelectWorld, GuiMultiplayer, GuiOptions, GuiConnecting, GuiDisconnected}`

use std::fs::{self, File};
use std::io::{BufReader, ErrorKind};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};

use valkyria_nbt::{NbtCompound, NbtError, read_gzip_nbt};
use valkyria_settings::{SettingsError, SoundCategory, VanillaOptions};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default local server display name seeded into a fresh [`VanillaServerList`].
pub const DEFAULT_LOCAL_SERVER_NAME: &str = "Local 1.8.9 Server";

/// Default local server address seeded into a fresh [`VanillaServerList`].
pub const DEFAULT_LOCAL_SERVER_IP: &str = "127.0.0.1:25565";

/// Default Minecraft 1.8.9 server port when omitted from an address string.
pub const DEFAULT_MINECRAFT_PORT: u16 = 25565;

/// Vanilla 1.8.9 minimum FOV in degrees (`GameSettings.Options.FOV`).
pub const FOV_MIN_DEGREES: f32 = 30.0;

/// Vanilla 1.8.9 maximum FOV in degrees (`GameSettings.Options.FOV`, Quake Pro).
pub const FOV_MAX_DEGREES: f32 = 110.0;

/// Vanilla 1.8.9 minimum render distance in chunks.
pub const RENDER_DISTANCE_MIN: u8 = 2;

/// Vanilla 1.8.9 maximum render distance in chunks.
pub const RENDER_DISTANCE_MAX: u8 = 32;

/// Gamma written to `options.txt` when Fullbright is enabled.
pub const FULLBRIGHT_GAMMA: f32 = 10.0;

/// Gamma threshold above which `options.txt` is treated as Fullbright enabled.
pub const FULLBRIGHT_GAMMA_THRESHOLD: f32 = 1.5;

#[cfg(test)]
static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Errors returned by `servers.dat` NBT persistence, saved world scanning, and
/// client startup screen transitions.
#[derive(Debug, Error)]
pub enum GameProfileError {
    /// Failed to read or write a file or directory on disk.
    #[error("I/O error at '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// Failed to decode or encode Minecraft 1.8.9 binary NBT.
    #[error("NBT error: {0}")]
    Nbt(#[from] NbtError),
    /// Failed to read or write vanilla `options.txt` settings.
    #[error("settings error: {0}")]
    Settings(#[from] SettingsError),
    /// Server address string could not be parsed into `(host, port)`.
    #[error("invalid server address: '{0}'")]
    InvalidServerAddress(String),
    /// `servers.dat` NBT structure did not match vanilla 1.8.9 schema.
    #[error("invalid servers.dat NBT: {0}")]
    InvalidServersDat(&'static str),
    /// `level.dat` NBT structure did not match vanilla 1.8.9 schema.
    #[error("invalid level.dat at '{path}': {reason}")]
    InvalidLevelDat { path: PathBuf, reason: &'static str },
    /// Attempted to connect to a selected server when no server is selected.
    #[error("no multiplayer server is selected")]
    NoServerSelected,
    #[error("servers.dat changed since loading. Refresh before editing")]
    ServerListChanged,
    #[error("servers.dat could not be loaded. Restore the file before editing")]
    ServerListReadOnly,
    #[error("saved server index {0} is no longer available")]
    InvalidServerIndex(usize),
}

// Keep established public paths while both disk formats share one server model.
pub use crate::servers_dat::{ServerEntry as VanillaServerEntry, VanillaServerList};

// ============================================================================
// 2. Saved Singleplayer World Scanner (`saves/` + `.local/test_server/`)
// ============================================================================

/// Summary metadata for a saved Minecraft 1.8.9 singleplayer world (`level.dat`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWorldSummary {
    /// Directory name of the world save folder (e.g. `"valkyria_world"`).
    pub folder_name: String,
    /// Display world name from `Data.LevelName` (falls back to `folder_name` when empty).
    pub world_name: String,
    /// Vanilla 1.8.9 game type (`0` = Survival, `1` = Creative, `2` = Adventure, `3` = Spectator).
    pub gamemode: u8,
    /// Unix epoch milliseconds from `Data.LastPlayed`.
    pub last_played: i64,
    /// World generator seed from `Data.RandomSeed`.
    pub seed: i64,
    /// Total on-disk size of the world directory in bytes.
    pub size_bytes: u64,
}

impl SavedWorldSummary {
    /// Returns the vanilla 1.8.9 display label for [`Self::gamemode`].
    pub const fn gamemode_name(&self) -> &'static str {
        match self.gamemode {
            0 => "Survival",
            1 => "Creative",
            2 => "Adventure",
            3 => "Spectator",
            _ => "Unknown",
        }
    }

    /// Formats [`Self::size_bytes`] as a compact human-readable string (e.g. `"6.1 MB"`).
    pub fn format_size(&self) -> String {
        const KB: f64 = 1024.0;
        const MB: f64 = 1024.0 * 1024.0;
        const GB: f64 = 1024.0 * 1024.0 * 1024.0;

        let b = self.size_bytes as f64;
        if b >= GB {
            format!("{:.2} GB", b / GB)
        } else if b >= MB {
            format!("{:.1} MB", b / MB)
        } else if b >= KB {
            format!("{:.1} KB", b / KB)
        } else {
            format!("{} B", self.size_bytes)
        }
    }
}

/// Parses a single world directory's `level.dat` (falling back to `level.dat_old`)
/// using [`valkyria_nbt::read_gzip_nbt`] and computes its recursive disk size.
fn read_saved_world_summary(
    world_dir: impl AsRef<Path>,
) -> Result<SavedWorldSummary, GameProfileError> {
    let world_dir = world_dir.as_ref();
    let folder_name = world_dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("world")
        .to_owned();

    let primary = world_dir.join("level.dat");
    let backup = world_dir.join("level.dat_old");

    let (level_dat_path, root) = match read_level_dat_file(&primary) {
        Ok(root) => (primary, root),
        Err(primary_err) => {
            if backup.is_file() {
                match read_level_dat_file(&backup) {
                    Ok(root) => (backup, root),
                    Err(_) => return Err(primary_err),
                }
            } else {
                return Err(primary_err);
            }
        }
    };

    let data = root
        .get_compound("Data")
        .ok_or(GameProfileError::InvalidLevelDat {
            path: level_dat_path,
            reason: "missing 'Data' compound",
        })?;

    let raw_world_name = data.get_string("LevelName").unwrap_or("");
    let world_name = if raw_world_name.is_empty() {
        folder_name.clone()
    } else {
        raw_world_name.to_owned()
    };

    let gamemode = data.get_int("GameType").unwrap_or(0).clamp(0, 3) as u8;
    let last_played = data.get_long("LastPlayed").unwrap_or(0);
    let seed = data.get_long("RandomSeed").unwrap_or(0);

    let disk_size = directory_size_bytes(world_dir);
    let size_bytes = if disk_size > 0 {
        disk_size
    } else {
        data.get_long("SizeOnDisk")
            .filter(|&v| v > 0)
            .map_or(0, |v| v as u64)
    };

    Ok(SavedWorldSummary {
        folder_name,
        world_name,
        gamemode,
        last_played,
        seed,
        size_bytes,
    })
}

/// Scans a `saves/` folder (or a directory such as `.local/test_server/` containing world
/// folders) for Minecraft 1.8.9 worlds with `level.dat`, returning summaries sorted by
/// `last_played` descending (breaking ties by `folder_name` ascending).
///
/// Missing directories return `Ok(Vec::new())`. Non-world files/directories (such as `logs/`
/// or `server.jar`) and corrupted world folders are skipped cleanly, matching vanilla
/// `AnvilSaveConverter.getSaveList()`.
fn scan_saves_directory(
    saves_dir: impl AsRef<Path>,
) -> Result<Vec<SavedWorldSummary>, GameProfileError> {
    let saves_dir = saves_dir.as_ref();
    let read_dir = match fs::read_dir(saves_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(GameProfileError::Io {
                path: saves_dir.to_path_buf(),
                source,
            });
        }
    };

    let mut worlds = Vec::new();
    for entry in read_dir {
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if !path.join("level.dat").is_file() && !path.join("level.dat_old").is_file() {
            continue;
        }
        if let Ok(summary) = read_saved_world_summary(&path) {
            worlds.push(summary);
        }
    }

    // If `saves_dir` itself is a single world folder (contains `level.dat` directly),
    // include it when no child world folders were found.
    if worlds.is_empty()
        && (saves_dir.join("level.dat").is_file() || saves_dir.join("level.dat_old").is_file())
        && let Ok(summary) = read_saved_world_summary(saves_dir)
    {
        worlds.push(summary);
    }

    sort_saved_worlds(&mut worlds);
    Ok(worlds)
}

/// Scans multiple save root directories (for example `saves/` and `.local/test_server/`),
/// returning all discovered worlds sorted by `last_played` descending.
fn scan_saves_directories<P: AsRef<Path>>(
    dirs: impl IntoIterator<Item = P>,
) -> Result<Vec<SavedWorldSummary>, GameProfileError> {
    let mut worlds = Vec::new();
    for dir in dirs {
        worlds.extend(scan_saves_directory(dir)?);
    }
    sort_saved_worlds(&mut worlds);
    Ok(worlds)
}

/// Convenience helper that scans both a game `saves/` directory and
/// `<workspace_root>/.local/test_server/`, returning all worlds sorted by `last_played` descending.
fn scan_saves_with_local_test_server(
    saves_dir: impl AsRef<Path>,
    workspace_root: impl AsRef<Path>,
) -> Result<Vec<SavedWorldSummary>, GameProfileError> {
    let test_server_dir = workspace_root.as_ref().join(".local").join("test_server");
    scan_saves_directories([saves_dir.as_ref(), test_server_dir.as_path()])
}

fn read_level_dat_file(path: &Path) -> Result<NbtCompound, GameProfileError> {
    let file = File::open(path).map_err(|source| GameProfileError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(read_gzip_nbt(BufReader::new(file))?)
}

fn directory_size_bytes(root: &Path) -> u64 {
    let mut total: u64 = 0;
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() {
                stack.push(path);
            }
        }
    }

    total
}

fn sort_saved_worlds(worlds: &mut [SavedWorldSummary]) {
    worlds.sort_by(|a, b| {
        b.last_played
            .cmp(&a.last_played)
            .then_with(|| a.folder_name.cmp(&b.folder_name))
    });
}

// ============================================================================
// 3. Complete Client Startup Screen State Machine (`AppScreenFlow`)
// ============================================================================

/// High-level button actions available from the Minecraft 1.8.9 Main Menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MainMenuAction {
    Singleplayer,
    Multiplayer,
    Options,
    Quit,
}

/// Parses a Minecraft 1.8.9 server address (`"host"`, `"host:port"`, `"[ipv6]"`, or
/// `"[ipv6]:port"`) into `(host, port)`, defaulting to port `25565`.
pub fn parse_server_address(address: &str) -> Result<(String, u16), GameProfileError> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err(GameProfileError::InvalidServerAddress(address.to_owned()));
    }

    if let Some(rest) = trimmed.strip_prefix('[') {
        let Some(end_bracket) = rest.find(']') else {
            return Err(GameProfileError::InvalidServerAddress(address.to_owned()));
        };
        let host = rest[..end_bracket].trim();
        if host.is_empty() {
            return Err(GameProfileError::InvalidServerAddress(address.to_owned()));
        }
        let tail = rest[end_bracket + 1..].trim();
        let port = if tail.is_empty() {
            DEFAULT_MINECRAFT_PORT
        } else if let Some(port_str) = tail.strip_prefix(':') {
            parse_port(port_str, address)?
        } else {
            return Err(GameProfileError::InvalidServerAddress(address.to_owned()));
        };
        return Ok((host.to_owned(), port));
    }

    if let Some((host_part, port_part)) = trimmed.rsplit_once(':') {
        // Reject unbracketed IPv6 literals containing multiple colons.
        if host_part.contains(':') {
            return Err(GameProfileError::InvalidServerAddress(address.to_owned()));
        }
        let host = host_part.trim();
        if host.is_empty() {
            return Err(GameProfileError::InvalidServerAddress(address.to_owned()));
        }
        let port = parse_port(port_part, address)?;
        return Ok((host.to_owned(), port));
    }

    Ok((trimmed.to_owned(), DEFAULT_MINECRAFT_PORT))
}

fn parse_port(port_str: &str, original: &str) -> Result<u16, GameProfileError> {
    let trimmed = port_str.trim();
    let port = trimmed
        .parse::<u16>()
        .map_err(|_| GameProfileError::InvalidServerAddress(original.to_owned()))?;
    if port == 0 {
        return Err(GameProfileError::InvalidServerAddress(original.to_owned()));
    }
    Ok(port)
}

/// Complete client startup navigation state machine mirroring Minecraft 1.8.9's
/// full screen lifecycle from Main Menu through World/Server selection, Options,
/// Connecting, Disconnected, and In-Game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AppScreenFlow {
    /// Vanilla 1.8.9 title screen (`GuiMainMenu`: Singleplayer, Multiplayer, Options, Quit).
    MainMenu,
    /// Vanilla 1.8.9 singleplayer world picker (`GuiSelectWorld`).
    Singleplayer {
        worlds: Vec<SavedWorldSummary>,
        selected: Option<usize>,
    },
    /// Vanilla 1.8.9 multiplayer server browser (`GuiMultiplayer`).
    Multiplayer {
        servers: VanillaServerList,
        selected: Option<usize>,
        direct_connect_ip: String,
        adding_server: bool,
    },
    /// Vanilla 1.8.9 options screen (`GuiOptions`) backed by `options.txt`.
    Options {
        /// Vertical field of view in degrees (`30.0..=110.0`, default `70.0`).
        fov: f32,
        /// Raw mouse sensitivity (`0.0..=1.0`, default `0.5` = 100%).
        sensitivity: f32,
        /// Render distance in chunks (`2..=32`, default `12`).
        render_distance: u8,
        /// Master sound volume (`0.0..=1.0`, default `1.0`).
        master_volume: f32,
        /// Vanilla GUI scale (`0` = Auto, `1` = Small, `2` = Normal, `3` = Large).
        gui_scale: u8,
        /// Camera view bobbing toggle (`bobView`).
        view_bobbing: bool,
        /// Smooth lighting / ambient occlusion (`ao > 0`).
        smooth_lighting: bool,
        /// Fullbright gamma boost (`gamma >= 10.0`).
        fullbright: bool,
    },
    /// Active server connection progress screen (`GuiConnecting`).
    Connecting {
        host: String,
        port: u16,
        username: String,
        status_text: String,
    },
    /// Disconnect notice screen (`GuiDisconnected`).
    Disconnected { reason: String },
    /// Active in-game world session.
    InGame,
}

impl Default for AppScreenFlow {
    fn default() -> Self {
        Self::MainMenu
    }
}

impl AppScreenFlow {
    /// Creates a new startup screen flow starting on [`AppScreenFlow::MainMenu`].
    pub const fn new() -> Self {
        Self::MainMenu
    }

    /// Returns the human-readable screen title matching vanilla 1.8.9.
    pub const fn screen_title(&self) -> &'static str {
        match self {
            Self::MainMenu => "Main Menu",
            Self::Singleplayer { .. } => "Select World",
            Self::Multiplayer { adding_server: true, .. } => "Edit Server Info",
            Self::Multiplayer { .. } => "Play Multiplayer",
            Self::Options { .. } => "Options",
            Self::Connecting { .. } => "Connecting to the server...",
            Self::Disconnected { .. } => "Connection Lost",
            Self::InGame => "In Game",
        }
    }

    /// Returns `true` when currently on [`AppScreenFlow::MainMenu`].
    pub const fn is_main_menu(&self) -> bool {
        matches!(self, Self::MainMenu)
    }

    /// Returns `true` when currently in [`AppScreenFlow::InGame`].
    pub const fn is_in_game(&self) -> bool {
        matches!(self, Self::InGame)
    }

    /// Returns `true` when currently in [`AppScreenFlow::Connecting`].
    pub const fn is_connecting(&self) -> bool {
        matches!(self, Self::Connecting { .. })
    }

    /// Returns `true` when currently in [`AppScreenFlow::Disconnected`].
    pub const fn is_disconnected(&self) -> bool {
        matches!(self, Self::Disconnected { .. })
    }

    /// Handles a [`MainMenuAction`] from the Main Menu, loading the corresponding
    /// backing files (`saves/`, `servers.dat`, or `options.txt`).
    ///
    /// Returns `Ok(true)` when [`MainMenuAction::Quit`] is selected, and `Ok(false)`
    /// for all other transitions.
    pub fn handle_main_menu_action(
        &mut self,
        action: MainMenuAction,
        saves_dir: impl AsRef<Path>,
        servers_dat: impl AsRef<Path>,
        options_txt: impl AsRef<Path>,
    ) -> Result<bool, GameProfileError> {
        match action {
            MainMenuAction::Singleplayer => {
                self.open_singleplayer_from_dir(saves_dir)?;
                Ok(false)
            }
            MainMenuAction::Multiplayer => {
                self.open_multiplayer_from_file(servers_dat)?;
                Ok(false)
            }
            MainMenuAction::Options => {
                self.open_options_from_file(options_txt)?;
                Ok(false)
            }
            MainMenuAction::Quit => Ok(true),
        }
    }

    // --- Singleplayer transitions ---

    /// Transitions to [`AppScreenFlow::Singleplayer`] with a pre-scanned list of worlds.
    pub fn open_singleplayer(&mut self, worlds: Vec<SavedWorldSummary>) {
        let selected = (!worlds.is_empty()).then_some(0);
        *self = Self::Singleplayer { worlds, selected };
    }

    /// Scans `saves_dir` and transitions to [`AppScreenFlow::Singleplayer`].
    pub fn open_singleplayer_from_dir(
        &mut self,
        saves_dir: impl AsRef<Path>,
    ) -> Result<(), GameProfileError> {
        let worlds = scan_saves_directory(saves_dir)?;
        self.open_singleplayer(worlds);
        Ok(())
    }

    /// Scans `saves_dir` plus `<workspace_root>/.local/test_server/` and transitions
    /// to [`AppScreenFlow::Singleplayer`].
    pub fn open_singleplayer_with_local_test_server(
        &mut self,
        saves_dir: impl AsRef<Path>,
        workspace_root: impl AsRef<Path>,
    ) -> Result<(), GameProfileError> {
        let worlds = scan_saves_with_local_test_server(saves_dir, workspace_root)?;
        self.open_singleplayer(worlds);
        Ok(())
    }

    /// Selects the world at `idx` when on [`AppScreenFlow::Singleplayer`].
    pub fn select_world(&mut self, idx: usize) -> bool {
        if let Self::Singleplayer { worlds, selected } = self
            && idx < worlds.len()
        {
            *selected = Some(idx);
            true
        } else {
            false
        }
    }

    /// Returns the currently selected [`SavedWorldSummary`] when on [`AppScreenFlow::Singleplayer`].
    pub fn selected_world(&self) -> Option<&SavedWorldSummary> {
        if let Self::Singleplayer { worlds, selected } = self {
            selected.and_then(|idx| worlds.get(idx))
        } else {
            None
        }
    }

    /// Enters [`AppScreenFlow::InGame`] with the currently selected singleplayer world,
    /// returning its summary if a world was selected.
    pub fn launch_selected_world(&mut self) -> Option<SavedWorldSummary> {
        let world = self.selected_world()?.clone();
        *self = Self::InGame;
        Some(world)
    }

    // --- Multiplayer transitions ---

    /// Transitions to [`AppScreenFlow::Multiplayer`] with the provided [`VanillaServerList`].
    pub fn open_multiplayer(&mut self, servers: VanillaServerList) {
        let selected = (!servers.is_empty()).then_some(0);
        *self = Self::Multiplayer {
            servers,
            selected,
            direct_connect_ip: String::new(),
            adding_server: false,
        };
    }

    /// Loads `servers.dat` (or seeds the default local 1.8.9 server if missing) and
    /// transitions to [`AppScreenFlow::Multiplayer`].
    pub fn open_multiplayer_from_file(
        &mut self,
        servers_dat: impl AsRef<Path>,
    ) -> Result<(), GameProfileError> {
        let servers = VanillaServerList::load_or_default(servers_dat)?;
        self.open_multiplayer(servers);
        Ok(())
    }

    /// Persists the current [`AppScreenFlow::Multiplayer`] server list to `servers_dat`.
    ///
    /// Returns `Ok(true)` if currently on the Multiplayer screen and saved, or `Ok(false)` otherwise.
    pub fn save_multiplayer_servers(
        &self,
        servers_dat: impl AsRef<Path>,
    ) -> Result<bool, GameProfileError> {
        if let Self::Multiplayer { servers, .. } = self {
            servers.save(servers_dat)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Selects the server at `idx` when on [`AppScreenFlow::Multiplayer`].
    pub fn select_server(&mut self, idx: usize) -> bool {
        if let Self::Multiplayer {
            servers, selected, ..
        } = self
            && idx < servers.len()
        {
            *selected = Some(idx);
            true
        } else {
            false
        }
    }

    /// Returns the currently selected [`VanillaServerEntry`] when on [`AppScreenFlow::Multiplayer`].
    pub fn selected_server(&self) -> Option<&VanillaServerEntry> {
        if let Self::Multiplayer {
            servers, selected, ..
        } = self
        {
            selected.and_then(|idx| servers.get(idx))
        } else {
            None
        }
    }

    /// Opens the inline "Add Server" dialog when on [`AppScreenFlow::Multiplayer`].
    pub fn begin_add_server(&mut self) -> bool {
        if let Self::Multiplayer { adding_server, .. } = self {
            *adding_server = true;
            true
        } else {
            false
        }
    }

    /// Cancels the inline "Add Server" dialog when on [`AppScreenFlow::Multiplayer`].
    pub fn cancel_add_server(&mut self) -> bool {
        if let Self::Multiplayer { adding_server, .. } = self {
            *adding_server = false;
            true
        } else {
            false
        }
    }

    /// Confirms adding a server on [`AppScreenFlow::Multiplayer`], selects the newly added
    /// entry, closes `adding_server`, and returns its index.
    pub fn confirm_add_server(
        &mut self,
        name: impl Into<String>,
        ip: impl Into<String>,
    ) -> Option<usize> {
        if let Self::Multiplayer {
            servers,
            selected,
            adding_server,
            ..
        } = self
        {
            let idx = servers.add_server(name, ip);
            *selected = Some(idx);
            *adding_server = false;
            Some(idx)
        } else {
            None
        }
    }

    /// Removes the currently selected server on [`AppScreenFlow::Multiplayer`] and adjusts
    /// selection cleanly.
    pub fn remove_selected_server(&mut self) -> Option<VanillaServerEntry> {
        if let Self::Multiplayer {
            servers, selected, ..
        } = self
        {
            let idx = (*selected)?;
            let removed = servers.remove_server(idx)?;
            if servers.is_empty() {
                *selected = None;
            } else {
                *selected = Some(idx.min(servers.len() - 1));
            }
            Some(removed)
        } else {
            None
        }
    }

    /// Moves the currently selected server up one slot and updates `selected` to follow it.
    pub fn move_selected_server_up(&mut self) -> bool {
        if let Self::Multiplayer {
            servers, selected, ..
        } = self
            && let Some(idx) = *selected
            && servers.move_up(idx)
        {
            *selected = Some(idx - 1);
            true
        } else {
            false
        }
    }

    /// Moves the currently selected server down one slot and updates `selected` to follow it.
    pub fn move_selected_server_down(&mut self) -> bool {
        if let Self::Multiplayer {
            servers, selected, ..
        } = self
            && let Some(idx) = *selected
            && servers.move_down(idx)
        {
            *selected = Some(idx + 1);
            true
        } else {
            false
        }
    }

    /// Updates the `direct_connect_ip` text field when on [`AppScreenFlow::Multiplayer`].
    pub fn set_direct_connect_ip(&mut self, ip: impl Into<String>) -> bool {
        if let Self::Multiplayer {
            direct_connect_ip, ..
        } = self
        {
            *direct_connect_ip = ip.into();
            true
        } else {
            false
        }
    }

    // --- Connecting / Disconnected / InGame / Back transitions ---

    /// Transitions from [`AppScreenFlow::Multiplayer`] to [`AppScreenFlow::Connecting`]
    /// using the currently selected server entry.
    pub fn connect_to_selected_server(
        &mut self,
        username: impl Into<String>,
    ) -> Result<(), GameProfileError> {
        let ip = self
            .selected_server()
            .map(|entry| entry.ip.clone())
            .ok_or(GameProfileError::NoServerSelected)?;
        self.connect_direct(&ip, username)
    }

    /// Transitions from [`AppScreenFlow::Multiplayer`] to [`AppScreenFlow::Connecting`]
    /// using its current `direct_connect_ip` field.
    pub fn connect_direct_current(
        &mut self,
        username: impl Into<String>,
    ) -> Result<(), GameProfileError> {
        let ip = match self {
            Self::Multiplayer {
                direct_connect_ip, ..
            } => direct_connect_ip.clone(),
            _ => return Err(GameProfileError::NoServerSelected),
        };
        self.connect_direct(&ip, username)
    }

    /// Parses `address` (`host` or `host:port`) and transitions to [`AppScreenFlow::Connecting`].
    pub fn connect_direct(
        &mut self,
        address: &str,
        username: impl Into<String>,
    ) -> Result<(), GameProfileError> {
        let (host, port) = parse_server_address(address)?;
        self.connect(host, port, username);
        Ok(())
    }

    /// Transitions directly to [`AppScreenFlow::Connecting`] for `(host, port, username)`.
    pub fn connect(
        &mut self,
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
    ) {
        let host = host.into();
        let status_text = format!("Connecting to {host}:{port}...");
        *self = Self::Connecting {
            host,
            port,
            username: username.into(),
            status_text,
        };
    }

    /// Updates the status text while on [`AppScreenFlow::Connecting`].
    pub fn update_connecting_status(&mut self, status_text: impl Into<String>) -> bool {
        if let Self::Connecting {
            status_text: current,
            ..
        } = self
        {
            *current = status_text.into();
            true
        } else {
            false
        }
    }

    /// Transitions to [`AppScreenFlow::InGame`] once login/world load completes.
    pub fn enter_game(&mut self) {
        *self = Self::InGame;
    }

    /// Transitions to [`AppScreenFlow::Disconnected`] with a human-readable `reason`.
    pub fn disconnect(&mut self, reason: impl Into<String>) {
        *self = Self::Disconnected {
            reason: reason.into(),
        };
    }

    /// Returns to [`AppScreenFlow::MainMenu`].
    pub fn back_to_main_menu(&mut self) {
        *self = Self::MainMenu;
    }

    // --- Options screen & `options.txt` persistence ---

    /// Builds an [`AppScreenFlow::Options`] variant from a [`VanillaOptions`] snapshot.
    pub fn options_from_vanilla(options: &VanillaOptions) -> Self {
        Self::Options {
            fov: options.fov_degrees().clamp(FOV_MIN_DEGREES, FOV_MAX_DEGREES),
            sensitivity: options.mouse_sensitivity.clamp(0.0, 1.0),
            render_distance: options
                .render_distance
                .clamp(RENDER_DISTANCE_MIN, RENDER_DISTANCE_MAX),
            master_volume: options.sound_level(SoundCategory::Master).clamp(0.0, 1.0),
            gui_scale: options.gui_scale.min(3),
            view_bobbing: options.bob_view,
            smooth_lighting: options.ao > 0,
            fullbright: options.gamma > FULLBRIGHT_GAMMA_THRESHOLD,
        }
    }

    /// Transitions to [`AppScreenFlow::Options`] initialized from `options`.
    pub fn open_options(&mut self, options: &VanillaOptions) {
        *self = Self::options_from_vanilla(options);
    }

    /// Loads vanilla `options.txt` from `options_txt` (or defaults if missing) and
    /// transitions to [`AppScreenFlow::Options`].
    pub fn open_options_from_file(
        &mut self,
        options_txt: impl AsRef<Path>,
    ) -> Result<(), GameProfileError> {
        let options = load_vanilla_options_or_default(options_txt)?;
        self.open_options(&options);
        Ok(())
    }

    /// Applies the current [`AppScreenFlow::Options`] fields onto a [`VanillaOptions`] struct,
    /// preserving all unrelated vanilla settings, keybinds, sound categories, and unknown entries.
    ///
    /// Returns `true` if `self` was [`AppScreenFlow::Options`], or `false` otherwise.
    pub fn apply_options_to(&self, options: &mut VanillaOptions) -> bool {
        let Self::Options {
            fov,
            sensitivity,
            render_distance,
            master_volume,
            gui_scale,
            view_bobbing,
            smooth_lighting,
            fullbright,
        } = *self
        else {
            return false;
        };

        options.set_fov_degrees(fov.clamp(FOV_MIN_DEGREES, FOV_MAX_DEGREES));
        options.mouse_sensitivity = sensitivity.clamp(0.0, 1.0);
        options.render_distance = render_distance.clamp(RENDER_DISTANCE_MIN, RENDER_DISTANCE_MAX);
        options.set_sound_level(SoundCategory::Master, master_volume.clamp(0.0, 1.0));
        options.gui_scale = gui_scale.min(3);
        options.bob_view = view_bobbing;
        options.ao = if smooth_lighting { 2 } else { 0 };
        if fullbright {
            options.gamma = FULLBRIGHT_GAMMA;
        } else if options.gamma > FULLBRIGHT_GAMMA_THRESHOLD {
            options.gamma = 0.0;
        }
        true
    }

    /// Persists the current [`AppScreenFlow::Options`] values into `options.txt`
    /// while preserving any existing keys in the file.
    ///
    /// Returns `Ok(true)` if `self` was [`AppScreenFlow::Options`] and saved, or `Ok(false)` otherwise.
    pub fn save_options_to_file(
        &self,
        options_txt: impl AsRef<Path>,
    ) -> Result<bool, GameProfileError> {
        if !matches!(self, Self::Options { .. }) {
            return Ok(false);
        }
        let path = options_txt.as_ref();
        let mut vanilla = load_vanilla_options_or_default(path)?;
        self.apply_options_to(&mut vanilla);
        vanilla.save_file(path)?;
        Ok(true)
    }

    /// Saves [`AppScreenFlow::Options`] to `options.txt` and transitions back to [`AppScreenFlow::MainMenu`].
    pub fn save_options_and_return_to_menu(
        &mut self,
        options_txt: impl AsRef<Path>,
    ) -> Result<bool, GameProfileError> {
        let saved = self.save_options_to_file(options_txt)?;
        if saved {
            self.back_to_main_menu();
        }
        Ok(saved)
    }

    /// Updates `fov` (clamped to `30.0..=110.0`) while on [`AppScreenFlow::Options`].
    pub fn set_fov(&mut self, fov_degrees: f32) -> bool {
        if let Self::Options { fov, .. } = self {
            *fov = fov_degrees.clamp(FOV_MIN_DEGREES, FOV_MAX_DEGREES);
            true
        } else {
            false
        }
    }

    /// Updates mouse `sensitivity` (clamped to `0.0..=1.0`) while on [`AppScreenFlow::Options`].
    pub fn set_sensitivity(&mut self, value: f32) -> bool {
        if let Self::Options { sensitivity, .. } = self {
            *sensitivity = value.clamp(0.0, 1.0);
            true
        } else {
            false
        }
    }

    /// Updates `render_distance` (clamped to `2..=32`) while on [`AppScreenFlow::Options`].
    pub fn set_render_distance(&mut self, chunks: u8) -> bool {
        if let Self::Options {
            render_distance, ..
        } = self
        {
            *render_distance = chunks.clamp(RENDER_DISTANCE_MIN, RENDER_DISTANCE_MAX);
            true
        } else {
            false
        }
    }

    /// Updates `master_volume` (clamped to `0.0..=1.0`) while on [`AppScreenFlow::Options`].
    pub fn set_master_volume(&mut self, volume: f32) -> bool {
        if let Self::Options { master_volume, .. } = self {
            *master_volume = volume.clamp(0.0, 1.0);
            true
        } else {
            false
        }
    }

    /// Cycles `gui_scale` through `0 (Auto) -> 1 (Small) -> 2 (Normal) -> 3 (Large) -> 0`.
    pub fn cycle_gui_scale(&mut self) -> Option<u8> {
        if let Self::Options { gui_scale, .. } = self {
            *gui_scale = (*gui_scale + 1) % 4;
            Some(*gui_scale)
        } else {
            None
        }
    }

    /// Toggles `view_bobbing` while on [`AppScreenFlow::Options`].
    pub fn toggle_view_bobbing(&mut self) -> Option<bool> {
        if let Self::Options { view_bobbing, .. } = self {
            *view_bobbing = !*view_bobbing;
            Some(*view_bobbing)
        } else {
            None
        }
    }

    /// Toggles `smooth_lighting` while on [`AppScreenFlow::Options`].
    pub fn toggle_smooth_lighting(&mut self) -> Option<bool> {
        if let Self::Options {
            smooth_lighting, ..
        } = self
        {
            *smooth_lighting = !*smooth_lighting;
            Some(*smooth_lighting)
        } else {
            None
        }
    }

    /// Toggles `fullbright` while on [`AppScreenFlow::Options`].
    pub fn toggle_fullbright(&mut self) -> Option<bool> {
        if let Self::Options { fullbright, .. } = self {
            *fullbright = !*fullbright;
            Some(*fullbright)
        } else {
            None
        }
    }
}

fn load_vanilla_options_or_default(
    path: impl AsRef<Path>,
) -> Result<VanillaOptions, GameProfileError> {
    match VanillaOptions::load_file(path) {
        Ok(opts) => Ok(opts),
        Err(SettingsError::ReadFile { source, .. }) if source.kind() == ErrorKind::NotFound => {
            Ok(VanillaOptions::default())
        }
        Err(err) => Err(GameProfileError::Settings(err)),
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use std::env;

    use valkyria_nbt::{TagType, write_gzip_nbt};

    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "valkyria_game_profile_{label}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn write_synthetic_world(
        saves_root: &Path,
        folder: &str,
        level_name: &str,
        gamemode: i32,
        last_played: i64,
        seed: i64,
        extra_payload_bytes: usize,
    ) {
        let world_dir = saves_root.join(folder);
        fs::create_dir_all(world_dir.join("region")).expect("create world dir");

        let mut data = NbtCompound::new();
        data.set_string("LevelName", level_name);
        data.set_int("GameType", gamemode);
        data.set_long("LastPlayed", last_played);
        data.set_long("RandomSeed", seed);
        data.set_long("SizeOnDisk", 0);

        let mut root = NbtCompound::new();
        root.set_compound("Data", data);

        let level_file = File::create(world_dir.join("level.dat")).expect("create level.dat");
        write_gzip_nbt(level_file, &root).expect("write gzip level.dat");

        if extra_payload_bytes > 0 {
            fs::write(
                world_dir.join("region").join("r.0.0.mca"),
                vec![0xAA; extra_payload_bytes],
            )
            .expect("write dummy region file");
        }
    }

    #[test]
    fn servers_dat_byte_exact_nbt_roundtrip_and_format() {
        let dir = unique_temp_dir("servers_dat_roundtrip");
        let path = dir.join("servers.dat");

        // Missing file loads default seeded local 1.8.9 entry.
        let mut list = VanillaServerList::load_or_default(&path).expect("load_or_default");
        assert_eq!(list.len(), 1);
        assert_eq!(list.entries()[0].name, DEFAULT_LOCAL_SERVER_NAME);
        assert_eq!(list.entries()[0].ip, DEFAULT_LOCAL_SERVER_IP);
        assert_eq!(list.entries()[0].icon, None);
        assert_eq!(list.entries()[0].accept_textures, None);
        assert_eq!(list.entries()[0].hide_address, None);

        // Add entries covering every optional vanilla 1.8.9 field.
        list.add_entry(
            VanillaServerEntry::new("Hypixel", "mc.hypixel.net")
                .with_icon("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")
                .with_accept_textures(Some(true))
                .with_hide_address(Some(false)),
        );
        list.add_entry(
            VanillaServerEntry::new("Private SMP", "smp.example.com:25566")
                .with_accept_textures(Some(false))
                .with_hide_address(Some(true)),
        );

        let bytes_first = list.to_nbt_bytes().expect("encode first");

        // Verify uncompressed vanilla 1.8.9 NBT header:
        // 0x0A (TAG_Compound), 0x00 0x00 (empty root name), 0x09 (TAG_List), 0x00 0x07, "servers", 0x0A (TAG_Compound)
        assert_eq!(bytes_first[0], TagType::Compound.id());
        assert_eq!(&bytes_first[1..3], &[0x00, 0x00]);
        assert_eq!(bytes_first[3], TagType::List.id());
        assert_eq!(&bytes_first[4..6], &[0x00, 0x07]);
        assert_eq!(&bytes_first[6..13], b"servers");
        assert_eq!(bytes_first[13], TagType::Compound.id());
        assert_eq!(&bytes_first[14..18], &3i32.to_be_bytes());
        // Must NOT be gzipped (0x1F 0x8B).
        assert_ne!(&bytes_first[0..2], &[0x1F, 0x8B]);

        // Save to disk, read raw file bytes, decode, and re-encode: must be byte-exact!
        list.save(&path).expect("save servers.dat");
        let bytes_on_disk = fs::read(&path).expect("read raw servers.dat");
        assert_eq!(bytes_on_disk, bytes_first);

        let reloaded = VanillaServerList::load(&path).expect("load servers.dat");
        assert_eq!(reloaded, list);
        assert!(reloaded.entries()[2].is_address_hidden());
        assert!(!reloaded.entries()[1].is_address_hidden());

        let bytes_second = reloaded.to_nbt_bytes().expect("encode second");
        assert_eq!(bytes_second, bytes_first, "NBT round-trip must be byte-exact");

        // Empty list must also round-trip cleanly and byte-exactly.
        let empty = VanillaServerList::empty();
        let empty_bytes_1 = empty.to_nbt_bytes().expect("encode empty");
        let empty_decoded = VanillaServerList::from_nbt_bytes(&empty_bytes_1).expect("decode empty");
        assert_eq!(empty_decoded, empty);
        let empty_bytes_2 = empty_decoded.to_nbt_bytes().expect("re-encode empty");
        assert_eq!(empty_bytes_1, empty_bytes_2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn servers_dat_crud_ordering_and_popular_defaults() {
        let mut list = VanillaServerList::with_popular_189_defaults();
        assert!(list.len() >= 5);
        assert_eq!(list.entries()[0].ip, DEFAULT_LOCAL_SERVER_IP);

        // Calling add_popular_189_defaults again must not duplicate existing entries.
        let before = list.len();
        list.add_popular_189_defaults();
        assert_eq!(list.len(), before);

        let mut custom = VanillaServerList::new();
        let idx_a = custom.add_server("Alpha", "alpha.example:25565");
        let idx_b = custom.add_server("Beta", "beta.example:25565");
        assert_eq!(idx_a, 1);
        assert_eq!(idx_b, 2);

        // Out-of-bounds moves return false cleanly.
        assert!(!custom.move_up(0));
        assert!(!custom.move_down(2));
        assert!(!custom.move_up(99));
        assert!(!custom.move_down(99));

        // Move Beta up to index 1, then Local down to index 1.
        assert!(custom.move_up(2));
        assert_eq!(custom.entries()[1].name, "Beta");
        assert_eq!(custom.entries()[2].name, "Alpha");

        assert!(custom.move_down(0));
        assert_eq!(custom.entries()[0].name, "Beta");
        assert_eq!(custom.entries()[1].name, DEFAULT_LOCAL_SERVER_NAME);

        // Remove middle entry.
        let removed = custom.remove_server(1).expect("remove idx 1");
        assert_eq!(removed.name, DEFAULT_LOCAL_SERVER_NAME);
        assert_eq!(custom.len(), 2);
        assert_eq!(custom.remove_server(99), None);
    }

    #[test]
    fn scan_saves_directory_sorts_by_last_played_desc_and_handles_synthetic_worlds() {
        let dir = unique_temp_dir("saves_scan");

        write_synthetic_world(&dir, "older_world", "Old Base", 0, 1_700_000_000_000, 42, 512);
        write_synthetic_world(&dir, "newest_world", "PvP Arena", 1, 1_760_000_000_000, 189, 4096);
        write_synthetic_world(&dir, "empty_name_world", "", 2, 1_730_000_000_000, -999, 0);

        // Non-world clutter should be ignored gracefully.
        fs::create_dir_all(dir.join("logs")).unwrap();
        fs::write(dir.join("logs").join("latest.log"), b"hello").unwrap();
        fs::write(dir.join("readme.txt"), b"not a world").unwrap();
        fs::create_dir_all(dir.join("corrupt_world")).unwrap();
        fs::write(dir.join("corrupt_world").join("level.dat"), b"not gzip").unwrap();

        let worlds = scan_saves_directory(&dir).expect("scan synthetic saves");
        assert_eq!(worlds.len(), 3);

        // Sorted descending by last_played.
        assert_eq!(worlds[0].folder_name, "newest_world");
        assert_eq!(worlds[0].world_name, "PvP Arena");
        assert_eq!(worlds[0].gamemode, 1);
        assert_eq!(worlds[0].gamemode_name(), "Creative");
        assert_eq!(worlds[0].last_played, 1_760_000_000_000);
        assert_eq!(worlds[0].seed, 189);
        assert!(worlds[0].size_bytes >= 4096);

        assert_eq!(worlds[1].folder_name, "empty_name_world");
        // Empty LevelName falls back to folder_name.
        assert_eq!(worlds[1].world_name, "empty_name_world");
        assert_eq!(worlds[1].gamemode, 2);
        assert_eq!(worlds[1].gamemode_name(), "Adventure");
        assert_eq!(worlds[1].seed, -999);

        assert_eq!(worlds[2].folder_name, "older_world");
        assert_eq!(worlds[2].world_name, "Old Base");
        assert_eq!(worlds[2].gamemode, 0);
        assert_eq!(worlds[2].gamemode_name(), "Survival");
        assert_eq!(worlds[2].seed, 42);
        assert!(worlds[2].size_bytes >= 512);

        // Non-existent saves dir returns empty Vec without error.
        let missing = scan_saves_directory(dir.join("does_not_exist")).expect("missing saves");
        assert!(missing.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_saves_directory_finds_real_local_test_server_world() {
        let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let test_server_dir = workspace_root.join(".local").join("test_server");

        if !test_server_dir.join("valkyria_world").join("level.dat").is_file() {
            eprintln!(
                "Skipping real .local/test_server scan test: {} not present",
                test_server_dir.display()
            );
            return;
        }

        let worlds = scan_saves_directory(&test_server_dir).expect("scan .local/test_server");
        assert!(
            !worlds.is_empty(),
            "expected at least one world in .local/test_server"
        );

        let valkyria = worlds
            .iter()
            .find(|w| w.folder_name == "valkyria_world")
            .expect("expected valkyria_world in .local/test_server");

        assert_eq!(valkyria.seed, 189);
        assert!(!valkyria.world_name.is_empty());
        assert!(valkyria.gamemode <= 3);
        assert!(valkyria.last_played > 0);
        assert!(valkyria.size_bytes > 1024);

        // Also test combined saves/ + .local/test_server/ scanner.
        let synthetic_saves = unique_temp_dir("combined_saves");
        write_synthetic_world(&synthetic_saves, "newer_save", "My Newer World", 1, i64::MAX - 10, 777, 128);

        let combined = scan_saves_with_local_test_server(&synthetic_saves, &workspace_root)
            .expect("combined scan");
        assert!(combined.len() >= 2);
        assert_eq!(combined[0].folder_name, "newer_save");
        assert!(combined.iter().any(|w| w.folder_name == "valkyria_world"));
        // Verify strictly non-increasing last_played order.
        for pair in combined.windows(2) {
            assert!(pair[0].last_played >= pair[1].last_played);
        }

        let _ = fs::remove_dir_all(&synthetic_saves);
    }

    #[test]
    fn app_screen_flow_full_lifecycle_and_options_persistence() {
        let dir = unique_temp_dir("screen_flow");
        let saves_dir = dir.join("saves");
        let servers_dat = dir.join("servers.dat");
        let options_txt = dir.join("options.txt");

        write_synthetic_world(&saves_dir, "survival_1", "Survival 1.8.9", 0, 2_000_000, 12345, 256);
        write_synthetic_world(&saves_dir, "creative_2", "Creative Lab", 1, 1_000_000, 67890, 256);

        // Seed options.txt with custom unknown key & keybind to verify lossless round-trip.
        fs::write(
            &options_txt,
            "fov:0.5\nmouseSensitivity:0.4\nrenderDistance:8\nguiScale:2\nbobView:false\nao:0\ngamma:0.5\nsoundCategory_master:0.75\nkey_key.forward:17\ncustomModFlag:enabled\n",
        )
        .expect("write initial options.txt");

        // 1. Start at MainMenu
        let mut flow = AppScreenFlow::new();
        assert!(flow.is_main_menu());
        assert_eq!(flow.screen_title(), "Main Menu");

        // 2. MainMenu -> Singleplayer -> select world -> InGame -> Back to MainMenu
        let quit = flow
            .handle_main_menu_action(
                MainMenuAction::Singleplayer,
                &saves_dir,
                &servers_dat,
                &options_txt,
            )
            .expect("open singleplayer");
        assert!(!quit);
        assert_eq!(flow.selected_world().unwrap().folder_name, "survival_1");
        assert!(flow.select_world(1));
        assert_eq!(flow.selected_world().unwrap().folder_name, "creative_2");
        assert!(!flow.select_world(99));

        let launched = flow.launch_selected_world().expect("launch selected world");
        assert_eq!(launched.folder_name, "creative_2");
        assert!(flow.is_in_game());

        flow.back_to_main_menu();
        assert!(flow.is_main_menu());

        // 3. MainMenu -> Multiplayer -> Add/Reorder/Remove -> Save -> Connect -> InGame -> Disconnect -> MainMenu
        flow.handle_main_menu_action(
            MainMenuAction::Multiplayer,
            &saves_dir,
            &servers_dat,
            &options_txt,
        )
        .expect("open multiplayer");
        assert_eq!(flow.selected_server().unwrap().ip, DEFAULT_LOCAL_SERVER_IP);

        assert!(flow.begin_add_server());
        assert_eq!(flow.screen_title(), "Edit Server Info");
        assert!(flow.cancel_add_server());
        assert_eq!(flow.screen_title(), "Play Multiplayer");

        assert!(flow.begin_add_server());
        let added_idx = flow
            .confirm_add_server("Hypixel", "mc.hypixel.net")
            .expect("confirm add server");
        assert_eq!(added_idx, 1);
        assert_eq!(flow.selected_server().unwrap().name, "Hypixel");

        assert!(flow.move_selected_server_up());
        assert_eq!(flow.selected_server().unwrap().name, "Hypixel");
        assert!(flow.move_selected_server_down());
        assert_eq!(flow.selected_server().unwrap().name, "Hypixel");

        assert!(
            flow.save_multiplayer_servers(&servers_dat)
                .expect("save multiplayer servers")
        );
        let persisted = VanillaServerList::load(&servers_dat).expect("reload servers.dat");
        assert_eq!(persisted.len(), 2);
        assert_eq!(persisted.entries()[1].ip, "mc.hypixel.net");

        // Test direct connect IP & connecting flow.
        assert!(flow.set_direct_connect_ip("127.0.0.1:25565"));
        flow.connect_direct_current("ValkyriaDev")
            .expect("direct connect");
        assert!(flow.is_connecting());
        assert!(flow.update_connecting_status("Logging in..."));
        match &flow {
            AppScreenFlow::Connecting {
                host,
                port,
                username,
                status_text,
            } => {
                assert_eq!(host, "127.0.0.1");
                assert_eq!(*port, 25565);
                assert_eq!(username, "ValkyriaDev");
                assert_eq!(status_text, "Logging in...");
            }
            other => panic!("expected Connecting, got {other:?}"),
        }

        flow.enter_game();
        assert!(flow.is_in_game());

        flow.disconnect("Timed out");
        assert!(flow.is_disconnected());
        assert_eq!(
            flow,
            AppScreenFlow::Disconnected {
                reason: "Timed out".to_owned()
            }
        );

        flow.back_to_main_menu();
        assert!(flow.is_main_menu());

        // 4. MainMenu -> Options -> Edit -> Persist to options.txt -> Reload & Verify
        flow.handle_main_menu_action(
            MainMenuAction::Options,
            &saves_dir,
            &servers_dat,
            &options_txt,
        )
        .expect("open options");

        match &flow {
            AppScreenFlow::Options {
                fov,
                sensitivity,
                render_distance,
                master_volume,
                gui_scale,
                view_bobbing,
                smooth_lighting,
                fullbright,
            } => {
                assert!((*fov - 90.0).abs() < 1e-4);
                assert!((*sensitivity - 0.4).abs() < 1e-4);
                assert_eq!(*render_distance, 8);
                assert!((*master_volume - 0.75).abs() < 1e-4);
                assert_eq!(*gui_scale, 2);
                assert!(!*view_bobbing);
                assert!(!*smooth_lighting);
                assert!(!*fullbright);
            }
            other => panic!("expected Options, got {other:?}"),
        }

        // Mutate all options (including clamping checks).
        assert!(flow.set_fov(150.0)); // clamped to 110.0
        assert!(flow.set_sensitivity(0.65));
        assert!(flow.set_render_distance(64)); // clamped to 32
        assert!(flow.set_master_volume(0.5));
        assert_eq!(flow.cycle_gui_scale(), Some(3));
        assert_eq!(flow.toggle_view_bobbing(), Some(true));
        assert_eq!(flow.toggle_smooth_lighting(), Some(true));
        assert_eq!(flow.toggle_fullbright(), Some(true));

        assert!(
            flow.save_options_and_return_to_menu(&options_txt)
                .expect("save options")
        );
        assert!(flow.is_main_menu());

        // Reload options.txt and verify persisted values + preserved custom entry.
        let saved_opts = VanillaOptions::load_file(&options_txt).expect("reload options.txt");
        assert!((saved_opts.fov_degrees() - 110.0).abs() < 1e-4);
        assert!((saved_opts.mouse_sensitivity - 0.65).abs() < 1e-4);
        assert_eq!(saved_opts.render_distance, 32);
        assert!((saved_opts.sound_level(SoundCategory::Master) - 0.5).abs() < 1e-4);
        assert_eq!(saved_opts.gui_scale, 3);
        assert!(saved_opts.bob_view);
        assert_eq!(saved_opts.ao, 2);
        assert!((saved_opts.gamma - FULLBRIGHT_GAMMA).abs() < 1e-4);
        assert!(
            saved_opts
                .unknown_entries
                .iter()
                .any(|(k, v)| k == "customModFlag" && v == "enabled"),
            "unknown options.txt keys must be preserved on save"
        );

        // Re-open Options and disable fullbright -> gamma resets to 0.0 on save.
        flow.open_options_from_file(&options_txt).expect("reopen options");
        assert_eq!(flow.toggle_fullbright(), Some(false));
        flow.save_options_to_file(&options_txt).expect("save options without fullbright");
        let after_disable = VanillaOptions::load_file(&options_txt).expect("reload options.txt");
        assert!((after_disable.gamma - 0.0).abs() < 1e-4);

        // 5. Quit action from MainMenu returns Ok(true).
        flow.back_to_main_menu();
        let should_quit = flow
            .handle_main_menu_action(
                MainMenuAction::Quit,
                &saves_dir,
                &servers_dat,
                &options_txt,
            )
            .expect("quit");
        assert!(should_quit);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_server_address_supports_default_port_ipv4_hostname_and_ipv6() {
        assert_eq!(
            parse_server_address("127.0.0.1:25565").unwrap(),
            ("127.0.0.1".to_owned(), 25565)
        );
        assert_eq!(
            parse_server_address("mc.hypixel.net").unwrap(),
            ("mc.hypixel.net".to_owned(), 25565)
        );
        assert_eq!(
            parse_server_address("play.example.org:19132").unwrap(),
            ("play.example.org".to_owned(), 19132)
        );
        assert_eq!(
            parse_server_address("[::1]:25566").unwrap(),
            ("::1".to_owned(), 25566)
        );
        assert_eq!(
            parse_server_address("[::1]").unwrap(),
            ("::1".to_owned(), 25565)
        );
        assert!(parse_server_address("").is_err());
        assert!(parse_server_address("   ").is_err());
        assert!(parse_server_address("host:0").is_err());
        assert!(parse_server_address("host:notaport").is_err());
        assert!(parse_server_address(":25565").is_err());
        assert!(parse_server_address("[::1").is_err());
    }
}
