//! The canonical saved server and the 1.8.9 uncompressed NBT codec.
use crate::game_profile::{DEFAULT_LOCAL_SERVER_IP, DEFAULT_LOCAL_SERVER_NAME, GameProfileError};
use valkyria_nbt::{NbtCompound, NbtTag, read_named_root_nbt, write_root_nbt};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Cursor, ErrorKind};
use std::path::Path;

/// A single server entry stored inside vanilla Minecraft 1.8.9 `servers.dat`.
///
/// Mirrors `net.minecraft.client.multiplayer.ServerData` NBT serialization:
/// - `name`: `TAG_String`
/// - `ip`: `TAG_String`
/// - `icon`: optional `TAG_String` (base64-encoded 64x64 PNG icon data)
/// - `acceptTextures`: optional `TAG_Byte` (`None` = Prompt, `Some(true)` = Enabled, `Some(false)` = Disabled)
/// - `hideAddress`: optional `TAG_Byte` (`0` = visible, `1` = hidden)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEntry {
    /// Display name shown in the Multiplayer server list (`"name"`).
    pub name: String,
    /// Hostname or `host:port` address (`"ip"`).
    pub ip: String,
    /// Optional base64-encoded 64x64 server favicon (`"icon"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Server resource pack policy (`"acceptTextures"`):
    /// - `None` = Prompt (tag omitted, vanilla default)
    /// - `Some(true)` = Enabled (`1b`)
    /// - `Some(false)` = Disabled (`0b`)
    pub accept_textures: Option<bool>,
    /// Optional address hiding flag (`"hideAddress"`):
    /// - `None` = tag omitted
    /// - `Some(true)` = hidden (`1b`)
    /// - `Some(false)` = shown (`0b`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_address: Option<bool>,
}

impl ServerEntry {
    /// Creates a new server entry with default Prompt resource pack policy and no icon.
    pub fn new(name: impl Into<String>, ip: impl Into<String>) -> Self {
        Self { name: name.into(), ip: ip.into(), icon: None, accept_textures: None, hide_address: None }
    }

    /// Sets the optional base64-encoded server icon (`"icon"`).
    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Sets the server resource pack policy (`"acceptTextures"`).
    pub fn with_accept_textures(mut self, accept: Option<bool>) -> Self {
        self.accept_textures = accept;
        self
    }

    /// Sets the optional `"hideAddress"` flag.
    pub fn with_hide_address(mut self, hide: Option<bool>) -> Self {
        self.hide_address = hide;
        self
    }

    /// Returns whether this entry hides its IP address in the UI (`false` if unset).
    pub const fn is_address_hidden(&self) -> bool {
        matches!(self.hide_address, Some(true))
    }

    /// Encodes this entry into a vanilla 1.8.9 `servers.dat` `TAG_Compound`.
    pub fn to_nbt(&self) -> NbtCompound {
        let mut compound = NbtCompound::new();
        compound.set_string("name", self.name.clone());
        compound.set_string("ip", self.ip.clone());
        if let Some(icon) = &self.icon {
            compound.set_string("icon", icon.clone());
        }
        if let Some(accept) = self.accept_textures {
            compound.set_bool("acceptTextures", accept);
        }
        if let Some(hide) = self.hide_address {
            compound.set_bool("hideAddress", hide);
        }
        compound
    }

    /// Decodes a [`ServerEntry`] from a `servers.dat` entry `TAG_Compound`.
    pub fn from_nbt(compound: &NbtCompound) -> Self {
        Self {
            name: compound.get_string("name").unwrap_or("").to_owned(),
            ip: compound.get_string("ip").unwrap_or("").to_owned(),
            icon: compound.get_string("icon").map(str::to_owned),
            accept_textures: compound.get_bool("acceptTextures"),
            hide_address: compound.get_bool("hideAddress"),
        }
    }
}

/// Vanilla Minecraft 1.8.9 `servers.dat` list backed by uncompressed binary NBT.
///
/// Mirrors `net.minecraft.client.multiplayer.ServerList`:
/// root unnamed `TAG_Compound` containing `"servers": TAG_List<TAG_Compound>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VanillaServerList {
    pub servers: Vec<ServerEntry>,
}

impl Default for VanillaServerList {
    /// Creates a fresh server list pre-populated with `"Local 1.8.9 Server" -> "127.0.0.1:25565"`.
    fn default() -> Self {
        Self { servers: vec![ServerEntry::new(DEFAULT_LOCAL_SERVER_NAME, DEFAULT_LOCAL_SERVER_IP)] }
    }
}

impl VanillaServerList {
    /// Creates a fresh server list containing the default local 1.8.9 entry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty server list with no entries.
    pub fn empty() -> Self {
        Self { servers: Vec::new() }
    }

    /// Returns a curated set of popular Minecraft 1.8.9 multiplayer servers.
    pub fn popular_189_defaults() -> Vec<ServerEntry> {
        vec![
            ServerEntry::new("Hypixel Network", "mc.hypixel.net"),
            ServerEntry::new("Minemen Club", "minemen.club"),
            ServerEntry::new("Lunar Network", "lunar.gg"),
            ServerEntry::new("GommeHD", "gommehd.net"),
        ]
    }

    /// Creates a server list seeded with the default local 1.8.9 server plus popular 1.8.9 servers.
    pub fn with_popular_189_defaults() -> Self {
        let mut list = Self::default();
        list.add_popular_189_defaults();
        list
    }

    /// Appends popular 1.8.9 servers that are not already present (case-insensitive by IP).
    pub fn add_popular_189_defaults(&mut self) {
        for entry in Self::popular_189_defaults() {
            let exists = self.servers.iter().any(|existing| existing.ip.eq_ignore_ascii_case(&entry.ip));
            if !exists {
                self.servers.push(entry);
            }
        }
    }

    /// Returns a slice of all server entries in display order.
    pub fn entries(&self) -> &[ServerEntry] {
        &self.servers
    }

    /// Returns the number of configured servers.
    pub fn len(&self) -> usize {
        self.servers.len()
    }

    /// Returns `true` if there are no configured servers.
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }

    /// Returns a shared reference to the server at `idx`, if in bounds.
    pub fn get(&self, idx: usize) -> Option<&ServerEntry> {
        self.servers.get(idx)
    }

    /// Returns a mutable reference to the server at `idx`, if in bounds.
    pub fn get_mut(&mut self, idx: usize) -> Option<&mut ServerEntry> {
        self.servers.get_mut(idx)
    }

    /// Appends a new server entry with `name` and `ip` and returns its index.
    pub fn add_server(&mut self, name: impl Into<String>, ip: impl Into<String>) -> usize {
        self.add_entry(ServerEntry::new(name, ip))
    }

    /// Appends a [`ServerEntry`] and returns its index.
    pub fn add_entry(&mut self, entry: ServerEntry) -> usize {
        let idx = self.servers.len();
        self.servers.push(entry);
        idx
    }

    /// Removes and returns the server at `idx`, or `None` if `idx` is out of bounds.
    pub fn remove_server(&mut self, idx: usize) -> Option<ServerEntry> {
        if idx < self.servers.len() { Some(self.servers.remove(idx)) } else { None }
    }

    /// Moves the server at `idx` up one slot (`idx -> idx - 1`).
    ///
    /// Returns `true` if the server was moved, or `false` if `idx == 0` or out of bounds.
    pub fn move_up(&mut self, idx: usize) -> bool {
        if idx > 0 && idx < self.servers.len() {
            self.servers.swap(idx, idx - 1);
            true
        } else {
            false
        }
    }

    /// Moves the server at `idx` down one slot (`idx -> idx + 1`).
    ///
    /// Returns `true` if the server was moved, or `false` if `idx` is the last element or out of bounds.
    pub fn move_down(&mut self, idx: usize) -> bool {
        if idx < self.servers.len().saturating_sub(1) {
            self.servers.swap(idx, idx + 1);
            true
        } else {
            false
        }
    }

    /// Converts this server list into the root `servers.dat` `NbtCompound`.
    pub fn to_nbt(&self) -> NbtCompound {
        let mut root = NbtCompound::new();
        let entries = self.servers.iter().map(|entry| NbtTag::Compound(entry.to_nbt())).collect();
        root.set_list("servers", entries);
        root
    }

    /// Decodes a [`VanillaServerList`] from a root `servers.dat` `NbtCompound`.
    pub fn from_nbt(root: &NbtCompound) -> Result<Self, GameProfileError> {
        let tag = root.get("servers").ok_or(GameProfileError::InvalidServersDat("missing servers list"))?;
        let NbtTag::List(items) = tag else {
            return Err(GameProfileError::InvalidServersDat("expected 'servers' to be a TAG_List"));
        };

        let mut servers = Vec::with_capacity(items.len());
        for item in items {
            let NbtTag::Compound(entry_compound) = item else {
                return Err(GameProfileError::InvalidServersDat("expected TAG_Compound entries inside 'servers' list"));
            };

            validate_entry(entry_compound)?;
            servers.push(ServerEntry::from_nbt(entry_compound));
        }

        Ok(Self { servers })
    }

    /// Encodes this server list into exact uncompressed vanilla 1.8.9 `servers.dat` NBT bytes.
    pub fn to_nbt_bytes(&self) -> Result<Vec<u8>, GameProfileError> {
        let mut buf = Vec::new();
        write_root_nbt(&mut buf, &self.to_nbt())?;
        Ok(buf)
    }

    /// Decodes a [`VanillaServerList`] from uncompressed vanilla 1.8.9 `servers.dat` NBT bytes.
    pub fn from_nbt_bytes(bytes: &[u8]) -> Result<Self, GameProfileError> {
        let (_, root) = decode_root(bytes)?;
        Self::from_nbt(&root)
    }

    /// Loads an uncompressed vanilla 1.8.9 `servers.dat` file from `path`.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, GameProfileError> {
        let path = path.as_ref();
        let bytes = fs::read(path).map_err(|source| GameProfileError::Io { path: path.to_path_buf(), source })?;
        Self::from_nbt_bytes(&bytes)
    }

    /// Loads `servers.dat` from `path`, returning [`VanillaServerList::default`] if the file does not exist.
    pub fn load_or_default(path: impl AsRef<Path>) -> Result<Self, GameProfileError> {
        match Self::load(path) {
            Ok(list) => Ok(list),
            Err(GameProfileError::Io { source, .. }) if source.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err),
        }
    }

    /// Replace the complete list. In-place client edits use ServerListFile to retain nonstandard NBT.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), GameProfileError> {
        let path = path.as_ref();
        let bytes = self.to_nbt_bytes()?;
        super::save_checked(path, &bytes, |data| Self::from_nbt_bytes(data).map(|_| ()), super::profile_io)
    }
}

fn validate_entry(c: &NbtCompound) -> Result<(), GameProfileError> {
    if c.get_string("name").is_none() || c.get_string("ip").is_none() {
        return Err(GameProfileError::InvalidServersDat("each entry must have a string name and ip"));
    }
    if c.get("icon").is_some() && c.get_string("icon").is_none() {
        return Err(GameProfileError::InvalidServersDat("expected a string icon"));
    }
    for key in ["acceptTextures", "hideAddress"] {
        if c.get(key).is_some() && c.get_byte(key).is_none() {
            return Err(GameProfileError::InvalidServersDat("expected a byte for server flags"));
        }
    }
    Ok(())
}

pub(super) fn decode_root(bytes: &[u8]) -> Result<(String, NbtCompound), GameProfileError> {
    let mut cursor = Cursor::new(bytes);
    let root = read_named_root_nbt(&mut cursor)?;
    if cursor.position() != bytes.len() as u64 {
        return Err(GameProfileError::InvalidServersDat("unexpected data after the servers list"));
    }
    Ok(root)
}
