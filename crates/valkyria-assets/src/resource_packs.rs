//! 1-to-1 Minecraft 1.8.9 Resource Pack loader, discovery, and priority overlay stack.
//!
//! Mirrors the vanilla 1.8.9 client resource system:
//! - [`ResourcePackSource`]: `FileResourcePack` (`.zip` / `.jar`, on-disk or in-memory) and
//!   `FolderResourcePack` (unzipped directory).
//! - [`ResourcePackStack`]: `FallbackResourceManager` / `SimpleReloadableResourceManager`
//!   priority overlay stacking user packs (highest priority first) over the base vanilla
//!   `client.zip` (`1.8.9.jar`), including `.mcmeta` pairing, `en_US.lang` key overlay
//!   merging (`Locale`), and `sounds.json` replace/additive merging (`SoundHandler`).
//! - [`discover_resource_packs`]: `ResourcePackRepository` directory scanning for `.zip`
//!   and folder resource packs with valid `pack.mcmeta`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use thiserror::Error;
use zip::ZipArchive;

/// Vanilla Minecraft 1.8.9 `pack.pack_format` version (`ResourcePackRepository.Entry.func_183027_f() == 1`).
pub const VANILLA_189_PACK_FORMAT: i32 = 1;

/// Relative path of the resource pack metadata manifest at a pack's root.
pub const PACK_MCMETA_PATH: &str = "pack.mcmeta";

/// Relative path of the optional resource pack icon PNG at a pack's root.
pub const PACK_ICON_PATH: &str = "pack.png";

/// Vanilla 1.8.9 US English localization asset path.
pub const EN_US_LANG_ASSET_PATH: &str = "assets/minecraft/lang/en_US.lang";

/// Vanilla 1.8.9 sound registry manifest asset path.
pub const SOUNDS_JSON_ASSET_PATH: &str = "assets/minecraft/sounds.json";

/// Errors produced while opening, validating, or reading resource packs.
#[derive(Debug, Error)]
pub enum ResourcePackError {
    #[error("resource pack I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("resource pack zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("resource pack JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("resource pack icon decode error: {0}")]
    Image(#[from] image::ImageError),
    #[error("missing pack.mcmeta in resource pack '{0}'")]
    MissingPackMcmeta(String),
    #[error("invalid pack.mcmeta: {0}")]
    InvalidPackMcmeta(String),
    #[error("invalid sounds.json definition: {0}")]
    InvalidSoundDefinition(String),
    #[error("unsupported resource pack path (expected directory or .zip/.jar): {0}")]
    UnsupportedPackPath(PathBuf),
}

/// Compatibility classification against Minecraft 1.8.9 (`pack_format == 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackCompatibility {
    /// `pack_format == 1` (native Minecraft 1.8.x format).
    Compatible,
    /// `pack_format < 1` (made for an older version of Minecraft).
    TooOld,
    /// `pack_format > 1` (made for a newer version of Minecraft).
    TooNew,
}

impl PackCompatibility {
    /// Classify a `pack_format` integer relative to Minecraft 1.8.9 (`1`).
    pub fn from_format(pack_format: i32) -> Self {
        match pack_format.cmp(&VANILLA_189_PACK_FORMAT) {
            std::cmp::Ordering::Equal => Self::Compatible,
            std::cmp::Ordering::Less => Self::TooOld,
            std::cmp::Ordering::Greater => Self::TooNew,
        }
    }

    /// Returns `true` if the pack natively targets Minecraft 1.8.9 (`pack_format == 1`).
    pub fn is_compatible(self) -> bool {
        self == Self::Compatible
    }
}

/// A single language entry declared in a resource pack's `pack.mcmeta` `"language"` section
/// (`LanguageMetadataSectionSerializer.java:15-39`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackLanguageEntry {
    /// Native language name (`language.<code >.name`).
    pub name: String,
    /// Region or country (`language.<code>.region`).
    pub region: String,
    /// Whether the language is right-to-left / bidirectional (`default: false`).
    pub bidirectional: bool,
}

/// Parsed `"pack"` and optional `"language"` metadata sections from `pack.mcmeta`
/// (`PackMetadataSection` + `LanguageMetadataSection`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackMcmeta {
    /// Format version (`1` for Minecraft 1.8.9).
    pub pack_format: i32,
    /// Plain or formatted description string extracted from `pack.description`.
    pub description: String,
    /// Optional `"language"` map (`code -> { name, region, bidirectional }`) declared in `pack.mcmeta`.
    pub languages: BTreeMap<String, PackLanguageEntry>,
}

/// Parse the optional `"language"` section from raw `pack.mcmeta` JSON bytes
/// (`LanguageMetadataSectionSerializer.java:15-45`).
///
/// Tolerantly returns an empty map when `"language"` is absent or malformed so invalid language
/// sections never block loading the pack itself (matching `LanguageManager.java:43-47`).
pub fn parse_pack_languages_json(bytes: &[u8]) -> BTreeMap<String, PackLanguageEntry> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return BTreeMap::new();
    };
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let Ok(root) = serde_json::from_str::<serde_json::Value>(clean) else {
        return BTreeMap::new();
    };
    let Some(root_obj) = root.as_object() else {
        return BTreeMap::new();
    };
    parse_languages_from_root(root_obj)
}

fn parse_languages_from_root(
    root_obj: &serde_json::Map<String, serde_json::Value>,
) -> BTreeMap<String, PackLanguageEntry> {
    let mut out = BTreeMap::new();
    let Some(lang_obj) = root_obj
        .get("language")
        .and_then(serde_json::Value::as_object)
    else {
        return out;
    };
    for (code, val) in lang_obj {
        if code.is_empty() {
            continue;
        }
        let Some(entry_obj) = val.as_object() else {
            continue;
        };
        let Some(name) = entry_obj.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(region) = entry_obj.get("region").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if name.is_empty() || region.is_empty() {
            continue;
        }
        let bidirectional = match entry_obj.get("bidirectional") {
            None => false,
            Some(v) => match v.as_bool() {
                Some(b) => b,
                None => continue,
            },
        };
        out.insert(
            code.clone(),
            PackLanguageEntry {
                name: name.to_owned(),
                region: region.to_owned(),
                bidirectional,
            },
        );
    }
    out
}

impl PackMcmeta {
    /// Parse `pack.mcmeta` from raw UTF-8 bytes (stripping an optional UTF-8 BOM).
    pub fn parse_bytes(bytes: &[u8]) -> Result<Self, ResourcePackError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| ResourcePackError::InvalidPackMcmeta(format!("invalid UTF-8: {e}")))?;
        Self::parse_str(text)
    }

    /// Parse `pack.mcmeta` from a JSON string, matching vanilla `PackMetadataSectionSerializer`.
    ///
    /// Supports `pack.description` as either a plain string, a Minecraft JSON chat component
    /// object (`{"text": "...", "extra": [...]}`), or an array of chat components.
    pub fn parse_str(input: &str) -> Result<Self, ResourcePackError> {
        let clean = input.strip_prefix('\u{FEFF}').unwrap_or(input);
        let root: serde_json::Value = serde_json::from_str(clean)?;
        let root_obj = root.as_object().ok_or_else(|| {
            ResourcePackError::InvalidPackMcmeta("root element must be a JSON object".to_owned())
        })?;

        let pack_obj = root_obj
            .get("pack")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| {
                ResourcePackError::InvalidPackMcmeta("missing 'pack' object section".to_owned())
            })?;

        let format_val = pack_obj.get("pack_format").ok_or_else(|| {
            ResourcePackError::InvalidPackMcmeta("missing 'pack.pack_format'".to_owned())
        })?;
        let pack_format_i64 = format_val.as_i64().ok_or_else(|| {
            ResourcePackError::InvalidPackMcmeta("'pack.pack_format' must be an integer".to_owned())
        })?;
        let pack_format = i32::try_from(pack_format_i64).map_err(|_| {
            ResourcePackError::InvalidPackMcmeta(
                "'pack.pack_format' integer out of 32-bit range".to_owned(),
            )
        })?;

        let desc_val = pack_obj.get("description").ok_or_else(|| {
            ResourcePackError::InvalidPackMcmeta("missing 'pack.description'".to_owned())
        })?;
        let description = extract_chat_component_text(desc_val)?;
        let languages = parse_languages_from_root(root_obj);

        Ok(Self {
            pack_format,
            description,
            languages,
        })
    }

    /// Compatibility status against Minecraft 1.8.9 (`pack_format == 1`).
    pub fn compatibility(&self) -> PackCompatibility {
        PackCompatibility::from_format(self.pack_format)
    }

    /// Returns `true` when `pack_format == 1`.
    pub fn is_compatible_189(&self) -> bool {
        self.pack_format == VANILLA_189_PACK_FORMAT
    }
}

/// Decoded RGBA8 `pack.png` icon image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl PackIcon {
    /// Decode PNG bytes (such as `pack.png`) into tightly packed RGBA8 pixels.
    pub fn decode_png(bytes: &[u8]) -> Result<Self, ResourcePackError> {
        let img = image::load_from_memory(bytes)?.to_rgba8();
        Ok(Self {
            width: img.width(),
            height: img.height(),
            rgba: img.into_raw(),
        })
    }
}

/// Storage backing kind of a [`ResourcePackSource`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourcePackKind {
    /// On-disk `.zip` / `.jar` archive (`FileResourcePack`).
    Zip,
    /// Unzipped directory on disk (`FolderResourcePack`).
    Folder,
    /// In-memory `.zip` byte buffer.
    MemoryZip,
}

/// Discovered resource pack metadata (`ResourcePackRepository.Entry`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePackMetadata {
    /// File or directory name (`AbstractResourcePack.getPackName()`).
    pub name: String,
    /// Path to the `.zip` file or directory on disk (empty for in-memory packs).
    pub path: PathBuf,
    /// Backing pack storage format.
    pub kind: ResourcePackKind,
    /// `pack.pack_format` integer (`1` for Minecraft 1.8.9).
    pub pack_format: i32,
    /// Plain or formatted `pack.description` text.
    pub description: String,
    /// Compatibility classification against 1.8.9 (`pack_format == 1`).
    pub compatibility: PackCompatibility,
    /// Optional raw `pack.png` bytes if present in the pack root.
    pub icon_png: Option<Vec<u8>>,
}

impl ResourcePackMetadata {
    /// Returns `true` when `pack_format == 1` (native Minecraft 1.8.9).
    pub fn is_compatible_189(&self) -> bool {
        self.compatibility.is_compatible()
    }

    /// Decode `icon_png` into an RGBA8 [`PackIcon`], if a `pack.png` was present.
    pub fn decode_icon(&self) -> Result<Option<PackIcon>, ResourcePackError> {
        match self.icon_png.as_deref() {
            Some(bytes) => Ok(Some(PackIcon::decode_png(bytes)?)),
            None => Ok(None),
        }
    }
}

enum ZipReader {
    File(File),
    Memory(Cursor<Vec<u8>>),
}

impl Read for ZipReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File(f) => f.read(buf),
            Self::Memory(c) => c.read(buf),
        }
    }
}

impl Seek for ZipReader {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::File(f) => f.seek(pos),
            Self::Memory(c) => c.seek(pos),
        }
    }
}

enum PackBackend {
    Zip {
        archive: Mutex<ZipArchive<ZipReader>>,
        /// Normalized forward-slash path -> original archive entry name.
        entry_index: HashMap<String, String>,
        /// Sorted normalized file entry paths (excluding directory entries).
        sorted_entries: Vec<String>,
        /// Lowercase resource domains discovered under `assets/<domain>/`.
        domains: BTreeSet<String>,
    },
    Folder {
        root: PathBuf,
    },
}

/// A single resource pack source backed by either a `.zip`/`.jar` archive (`FileResourcePack`),
/// an in-memory `.zip` buffer, or an unzipped directory (`FolderResourcePack`).
pub struct ResourcePackSource {
    name: String,
    path: Option<PathBuf>,
    kind: ResourcePackKind,
    pack_mcmeta: Option<PackMcmeta>,
    icon_png: Option<Vec<u8>>,
    backend: PackBackend,
}

impl ResourcePackSource {
    /// Open either a directory (`FolderResourcePack`) or a `.zip`/`.jar` archive (`FileResourcePack`).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ResourcePackError> {
        let path = path.as_ref();
        if path.is_dir() {
            Self::open_folder(path)
        } else if path.is_file() {
            Self::open_zip(path)
        } else {
            Err(ResourcePackError::UnsupportedPackPath(path.to_path_buf()))
        }
    }

    /// Open an on-disk `.zip` or `.jar` resource pack (`FileResourcePack`).
    ///
    /// If `pack.mcmeta` is present, it is parsed and validated immediately; if absent (such as in
    /// the base vanilla `1.8.9.jar` / `client.zip`), [`Self::pack_mcmeta`] is `None`.
    pub fn open_zip(path: impl AsRef<Path>) -> Result<Self, ResourcePackError> {
        let path = path.as_ref();
        let file = File::open(path)?;
        let archive = ZipArchive::new(ZipReader::File(file))?;
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        Self::from_zip_archive(name, Some(path.to_path_buf()), ResourcePackKind::Zip, archive)
    }

    /// Open an in-memory `.zip` resource pack from raw zip bytes.
    pub fn from_zip_bytes(
        name: impl Into<String>,
        bytes: Vec<u8>,
    ) -> Result<Self, ResourcePackError> {
        let archive = ZipArchive::new(ZipReader::Memory(Cursor::new(bytes)))?;
        Self::from_zip_archive(name.into(), None, ResourcePackKind::MemoryZip, archive)
    }

    /// Open an unzipped folder resource pack (`FolderResourcePack`).
    ///
    /// If `pack.mcmeta` is present, it is parsed and validated immediately; if absent,
    /// [`Self::pack_mcmeta`] is `None`.
    pub fn open_folder(path: impl AsRef<Path>) -> Result<Self, ResourcePackError> {
        let path = path.as_ref();
        if !path.is_dir() {
            return Err(ResourcePackError::UnsupportedPackPath(path.to_path_buf()));
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());

        let mut source = Self {
            name,
            path: Some(path.to_path_buf()),
            kind: ResourcePackKind::Folder,
            pack_mcmeta: None,
            icon_png: None,
            backend: PackBackend::Folder {
                root: path.to_path_buf(),
            },
        };
        source.load_root_metadata()?;
        Ok(source)
    }

    fn from_zip_archive(
        name: String,
        path: Option<PathBuf>,
        kind: ResourcePackKind,
        archive: ZipArchive<ZipReader>,
    ) -> Result<Self, ResourcePackError> {
        let mut entry_index = HashMap::with_capacity(archive.len());
        let mut sorted_entries = Vec::with_capacity(archive.len());
        let mut domains = BTreeSet::new();

        for idx in 0..archive.len() {
            let Some(raw_name) = archive.name_for_index(idx).transpose()? else {
                continue;
            };
            let normalized = normalize_archive_entry(&raw_name);
            if normalized.is_empty() || raw_name.ends_with('/') || raw_name.ends_with('\\') {
                // Still inspect directory entries under `assets/<domain>/` for domain discovery.
                if let Some(domain) = extract_valid_domain(&normalized) {
                    domains.insert(domain.to_owned());
                }
                continue;
            }

            if let Some(domain) = extract_valid_domain(&normalized) {
                domains.insert(domain.to_owned());
            }

            if !entry_index.contains_key(&normalized) {
                sorted_entries.push(normalized.clone());
                entry_index.insert(normalized, raw_name.into_owned());
            }
        }
        sorted_entries.sort();

        let mut source = Self {
            name,
            path,
            kind,
            pack_mcmeta: None,
            icon_png: None,
            backend: PackBackend::Zip {
                archive: Mutex::new(archive),
                entry_index,
                sorted_entries,
                domains,
            },
        };
        source.load_root_metadata()?;
        Ok(source)
    }

    fn load_root_metadata(&mut self) -> Result<(), ResourcePackError> {
        if let Some(mcmeta_bytes) = self.read_entry(PACK_MCMETA_PATH) {
            self.pack_mcmeta = Some(PackMcmeta::parse_bytes(&mcmeta_bytes)?);
        }
        self.icon_png = self.read_entry(PACK_ICON_PATH);
        Ok(())
    }

    /// File or directory name of this resource pack (`AbstractResourcePack.getPackName()`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Filesystem path for disk-backed packs, or `None` for in-memory zip packs.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Storage kind (`Zip`, `Folder`, or `MemoryZip`).
    pub fn kind(&self) -> ResourcePackKind {
        self.kind
    }

    /// Parsed `pack.mcmeta` if present in the pack root.
    pub fn pack_mcmeta(&self) -> Option<&PackMcmeta> {
        self.pack_mcmeta.as_ref()
    }

    /// Require a valid `pack.mcmeta` section, returning [`ResourcePackError::MissingPackMcmeta`]
    /// if the pack has no `pack.mcmeta`.
    pub fn require_pack_mcmeta(&self) -> Result<&PackMcmeta, ResourcePackError> {
        self.pack_mcmeta
            .as_ref()
            .ok_or_else(|| ResourcePackError::MissingPackMcmeta(self.name.clone()))
    }

    /// Raw `pack.png` icon bytes if present in the pack root.
    pub fn pack_icon_png(&self) -> Option<&[u8]> {
        self.icon_png.as_deref()
    }

    /// Decode `pack.png` into an RGBA8 [`PackIcon`], if present.
    pub fn decode_pack_icon(&self) -> Result<Option<PackIcon>, ResourcePackError> {
        match self.icon_png.as_deref() {
            Some(bytes) => Ok(Some(PackIcon::decode_png(bytes)?)),
            None => Ok(None),
        }
    }

    /// Build [`ResourcePackMetadata`] for this pack (requiring a valid `pack.mcmeta`).
    pub fn metadata(&self) -> Result<ResourcePackMetadata, ResourcePackError> {
        let mcmeta = self.require_pack_mcmeta()?;
        Ok(ResourcePackMetadata {
            name: self.name.clone(),
            path: self.path.clone().unwrap_or_default(),
            kind: self.kind,
            pack_format: mcmeta.pack_format,
            description: mcmeta.description.clone(),
            compatibility: mcmeta.compatibility(),
            icon_png: self.icon_png.clone(),
        })
    }

    /// Return all lowercase resource domains under `assets/<domain>/` (`IResourcePack.getResourceDomains()`).
    ///
    /// Matches vanilla `FileResourcePack` and `FolderResourcePack`, which ignore non-lowercase
    /// namespaces.
    pub fn resource_domains(&self) -> BTreeSet<String> {
        match &self.backend {
            PackBackend::Zip { domains, .. } => domains.clone(),
            PackBackend::Folder { root } => {
                let mut domains = BTreeSet::new();
                let assets_dir = root.join("assets");
                if let Ok(read_dir) = std::fs::read_dir(assets_dir) {
                    for entry in read_dir.flatten() {
                        let entry_path = entry.path();
                        if entry_path.is_dir()
                            && let Some(name) = entry_path.file_name().and_then(|n| n.to_str())
                            && !name.is_empty()
                            && name == name.to_ascii_lowercase()
                        {
                            domains.insert(name.to_owned());
                        }
                    }
                }
                domains
            }
        }
    }

    /// Check whether `asset_path` exists as a file entry inside this pack (`hasResourceName`).
    pub fn has_entry(&self, asset_path: &str) -> bool {
        let Some(norm) = normalize_lookup_path(asset_path) else {
            return false;
        };
        match &self.backend {
            PackBackend::Zip { entry_index, .. } => entry_index.contains_key(&norm),
            PackBackend::Folder { root } => resolve_safe_folder_path(root, &norm)
                .map(|p| p.is_file())
                .unwrap_or(false),
        }
    }

    /// Read the raw bytes of `asset_path` (e.g. `"assets/minecraft/textures/blocks/stone.png"`),
    /// returning `None` if this pack does not contain the entry.
    pub fn read_entry(&self, asset_path: &str) -> Option<Vec<u8>> {
        let norm = normalize_lookup_path(asset_path)?;
        match &self.backend {
            PackBackend::Zip {
                archive,
                entry_index,
                ..
            } => {
                let raw_name = entry_index.get(&norm)?;
                let mut guard = archive.lock().ok()?;
                let mut entry = guard.by_name(raw_name).ok()?;
                let mut buf = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut buf).ok()?;
                Some(buf)
            }
            PackBackend::Folder { root } => {
                let full_path = resolve_safe_folder_path(root, &norm)?;
                if !full_path.is_file() {
                    return None;
                }
                std::fs::read(full_path).ok()
            }
        }
    }

    /// List all normalized file entry paths starting with `prefix` (sorted lexicographically).
    pub fn list_entries(&self, prefix: &str) -> Vec<String> {
        let norm_prefix = normalize_prefix(prefix);
        match &self.backend {
            PackBackend::Zip { sorted_entries, .. } => sorted_entries
                .iter()
                .filter(|entry| entry.starts_with(&norm_prefix))
                .cloned()
                .collect(),
            PackBackend::Folder { root } => {
                let mut results = Vec::new();
                collect_folder_entries(root, root, &norm_prefix, &mut results);
                results.sort();
                results
            }
        }
    }
}

/// Resource resolved from a [`ResourcePackStack`] along with its paired `.mcmeta` metadata
/// following vanilla `FallbackResourceManager.getResource(ResourceLocation)` semantics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedResource {
    /// Name of the pack that provided `data`.
    pub pack_name: String,
    /// Normalized asset path (e.g. `"assets/minecraft/textures/blocks/water_still.png"`).
    pub asset_path: String,
    /// Primary asset payload bytes.
    pub data: Vec<u8>,
    /// Optional paired `<asset_path>.mcmeta` bytes resolved from the highest-priority pack
    /// at or above the pack that supplied `data`.
    pub mcmeta: Option<Vec<u8>>,
}

/// Entry kind inside a `sounds.json` sound list (`SoundList.SoundEntry.Type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundEntryType {
    /// `"file"`: points to `assets/<domain>/sounds/<name>.ogg` (default).
    File,
    /// `"event"`: references another sound event in the sound registry.
    Event,
}

/// Single sound entry inside a `sounds.json` event (`SoundList.SoundEntry`).
#[derive(Debug, Clone, PartialEq)]
pub struct SoundEntry {
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
    pub entry_type: SoundEntryType,
    pub stream: bool,
}

impl SoundEntry {
    /// Construct a default file sound entry (matching a bare string entry in `sounds.json`).
    pub fn file(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            volume: 1.0,
            pitch: 1.0,
            weight: 1,
            entry_type: SoundEntryType::File,
            stream: false,
        }
    }
}

/// Single event definition parsed from one layer's `sounds.json` (`SoundList`).
#[derive(Debug, Clone, PartialEq)]
pub struct SoundEventDefinition {
    pub category: String,
    pub replace: bool,
    pub sounds: Vec<SoundEntry>,
}

/// Merged sound event after applying all resource pack `sounds.json` layers in vanilla order.
#[derive(Debug, Clone, PartialEq)]
pub struct MergedSoundEvent {
    pub category: String,
    pub sounds: Vec<SoundEntry>,
}

/// Vanilla 1.8.9 priority resource pack stack (`FallbackResourceManager` /
/// `SimpleReloadableResourceManager`).
///
/// User-selected resource packs are stacked **highest priority first** (`overlays[0]` wins over
/// `overlays[1]`, etc.) on top of the lowest-priority vanilla `base` archive (`client.zip` /
/// `1.8.9.jar`).
pub struct ResourcePackStack {
    /// User/server resource packs ordered highest priority first.
    overlays: Vec<ResourcePackSource>,
    /// Base vanilla `1.8.9.jar` / `client.zip` fallback (lowest priority).
    base: ResourcePackSource,
}

impl ResourcePackStack {
    /// Create a stack containing only the base vanilla archive (`client.zip` / `1.8.9.jar`).
    pub fn new(base: ResourcePackSource) -> Self {
        Self {
            overlays: Vec::new(),
            base,
        }
    }

    /// Open a base vanilla `client.zip` (`1.8.9.jar`) or folder and create a stack with no overlays.
    pub fn open_base(base_path: impl AsRef<Path>) -> Result<Self, ResourcePackError> {
        Ok(Self::new(ResourcePackSource::open(base_path)?))
    }

    /// Create a stack with `overlays_highest_first` layered over `base`.
    ///
    /// Index `0` in `overlays_highest_first` has the highest priority; `base` always has the
    /// lowest priority.
    pub fn with_overlays(
        base: ResourcePackSource,
        overlays_highest_first: Vec<ResourcePackSource>,
    ) -> Self {
        Self {
            overlays: overlays_highest_first,
            base,
        }
    }

    /// Push a resource pack onto the top of the stack (highest priority).
    pub fn push_highest_priority(&mut self, pack: ResourcePackSource) {
        self.overlays.insert(0, pack);
    }

    /// Append a resource pack below existing user overlays (still higher priority than `base`).
    pub fn push_lowest_overlay(&mut self, pack: ResourcePackSource) {
        self.overlays.push(pack);
    }

    /// Replace all user overlays (`overlays_highest_first[0]` is highest priority).
    pub fn set_overlays(&mut self, overlays_highest_first: Vec<ResourcePackSource>) {
        self.overlays = overlays_highest_first;
    }

    /// Remove all user overlays, leaving only the vanilla base pack.
    pub fn clear_overlays(&mut self) {
        self.overlays.clear();
    }

    /// User-selected overlay packs, ordered highest priority first.
    pub fn overlays(&self) -> &[ResourcePackSource] {
        &self.overlays
    }

    /// Base vanilla `client.zip` (`1.8.9.jar`) pack.
    pub fn base(&self) -> &ResourcePackSource {
        &self.base
    }

    /// Iterate all packs in resolution order: highest-priority overlay first, vanilla `base` last.
    pub fn iter_highest_to_lowest(&self) -> impl Iterator<Item = &ResourcePackSource> {
        self.overlays.iter().chain(std::iter::once(&self.base))
    }

    /// Iterate all packs in merge order (`FallbackResourceManager.getAllResources`): vanilla
    /// `base` first, lowest-priority overlay next, ..., highest-priority overlay last.
    pub fn iter_lowest_to_highest(&self) -> impl Iterator<Item = &ResourcePackSource> {
        std::iter::once(&self.base).chain(self.overlays.iter().rev())
    }

    /// Union of all lowercase resource domains across every pack in the stack.
    pub fn resource_domains(&self) -> BTreeSet<String> {
        let mut domains = BTreeSet::new();
        for pack in self.iter_lowest_to_highest() {
            domains.extend(pack.resource_domains());
        }
        domains
    }

    /// Check whether ANY pack in the stack contains `asset_path`.
    pub fn has_entry(&self, asset_path: &str) -> bool {
        self.iter_highest_to_lowest()
            .any(|pack| pack.has_entry(asset_path))
    }

    /// Resolve `asset_path` from the highest-priority pack containing it, falling back cleanly
    /// to lower-priority overlays and finally the vanilla `base` pack.
    pub fn read_entry(&self, asset_path: &str) -> Option<Vec<u8>> {
        for pack in self.iter_highest_to_lowest() {
            if let Some(bytes) = pack.read_entry(asset_path) {
                return Some(bytes);
            }
        }
        None
    }

    /// Resolve `assets/<domain>/<path>` (`AbstractResourcePack.locationToName`) from the
    /// highest-priority pack containing it.
    pub fn read_resource_location(&self, domain: &str, path: &str) -> Option<Vec<u8>> {
        let asset_path = format!("assets/{}/{}", domain, path.trim_start_matches('/'));
        self.read_entry(&asset_path)
    }

    /// Resolve `asset_path` together with its paired `<asset_path>.mcmeta`, matching vanilla
    /// `FallbackResourceManager.getResource(ResourceLocation)` 1-to-1:
    ///
    /// Scans from highest priority to lowest. The first pack containing `<asset_path>.mcmeta`
    /// supplies the metadata once the first pack containing `asset_path` is found.
    pub fn resolve_entry(&self, asset_path: &str) -> Option<ResolvedResource> {
        let norm = normalize_lookup_path(asset_path)?;
        let mcmeta_path = format!("{norm}.mcmeta");
        let mut mcmeta_pack: Option<&ResourcePackSource> = None;

        for pack in self.iter_highest_to_lowest() {
            if mcmeta_pack.is_none() && pack.has_entry(&mcmeta_path) {
                mcmeta_pack = Some(pack);
            }

            if let Some(data) = pack.read_entry(&norm) {
                let mcmeta = mcmeta_pack.and_then(|mp| mp.read_entry(&mcmeta_path));
                return Some(ResolvedResource {
                    pack_name: pack.name().to_owned(),
                    asset_path: norm,
                    data,
                    mcmeta,
                });
            }
        }

        None
    }

    /// Collect every occurrence of `asset_path` across the stack in **lowest-to-highest** priority
    /// order (`FallbackResourceManager.getAllResources`), returning `(pack_name, bytes)` pairs.
    pub fn read_all_entries(&self, asset_path: &str) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for pack in self.iter_lowest_to_highest() {
            if let Some(bytes) = pack.read_entry(asset_path) {
                out.push((pack.name().to_owned(), bytes));
            }
        }
        out
    }

    /// Deduplicated, sorted union of all file entries starting with `prefix` across the stack.
    pub fn list_entries(&self, prefix: &str) -> Vec<String> {
        let mut unique = BTreeSet::new();
        for pack in self.iter_lowest_to_highest() {
            for entry in pack.list_entries(prefix) {
                unique.insert(entry);
            }
        }
        unique.into_iter().collect()
    }

    /// Load and merge `assets/<domain>/lang/<lang_code>.lang` across all resource domains in
    /// vanilla priority order (`Locale.loadLocaleDataFiles`).
    ///
    /// Vanilla base keys are loaded first and overlaid by each higher-priority pack so pack keys
    /// override base keys while untouched vanilla keys are preserved.
    pub fn load_merged_lang(&self, lang_code: &str) -> HashMap<String, String> {
        let mut merged = HashMap::new();
        let mut domains = self.resource_domains();
        domains.insert("minecraft".to_owned());

        for domain in domains {
            let path = format!("assets/{domain}/lang/{lang_code}.lang");
            for (_pack_name, bytes) in self.read_all_entries(&path) {
                let text = String::from_utf8_lossy(&bytes);
                parse_lang_into(&text, &mut merged);
            }
        }
        merged
    }

    /// Load and merge `assets/minecraft/lang/en_US.lang` (plus any custom domains' `en_US.lang`)
    /// across the stack.
    pub fn load_merged_en_us(&self) -> HashMap<String, String> {
        self.load_merged_lang("en_US")
    }

    /// Load and merge `assets/minecraft/sounds.json` across the stack using vanilla 1.8.9
    /// `SoundHandler` semantics (`"replace": true` replaces the event; `"replace": false` or
    /// omitted merges sounds additively onto the existing event).
    pub fn load_merged_sounds_json(
        &self,
    ) -> Result<HashMap<String, MergedSoundEvent>, ResourcePackError> {
        self.load_merged_sounds_json_for_domain("minecraft")
    }

    /// Load and merge `assets/<domain>/sounds.json` across the stack in lowest-to-highest order.
    pub fn load_merged_sounds_json_for_domain(
        &self,
        domain: &str,
    ) -> Result<HashMap<String, MergedSoundEvent>, ResourcePackError> {
        let path = format!("assets/{domain}/sounds.json");
        let mut merged = HashMap::new();
        for (_pack_name, bytes) in self.read_all_entries(&path) {
            let text = std::str::from_utf8(&bytes).map_err(|e| {
                ResourcePackError::InvalidSoundDefinition(format!("invalid UTF-8: {e}"))
            })?;
            let layer = parse_sounds_json(text)?;
            merge_sounds_json_layer(&mut merged, layer);
        }
        Ok(merged)
    }
}

/// Scan a `resourcepacks/` directory for `.zip` archives and subdirectories containing a valid
/// `pack.mcmeta`, matching vanilla `ResourcePackRepository.updateRepositoryEntriesAll()`.
///
/// - Accepts `.zip` files and directories that contain a `pack.mcmeta` file.
/// - Skips unreadable archives or packs with missing/malformed `pack.mcmeta`.
/// - Preserves packs with non-1 `pack_format` while recording [`PackCompatibility`] so callers
///   and UIs can flag incompatible packs just like vanilla 1.8.9.
/// - Returns results sorted deterministically by pack name.
pub fn discover_resource_packs(dir: &Path) -> Vec<ResourcePackMetadata> {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut discovered = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        let is_zip = path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
        let is_folder = path.is_dir() && path.join(PACK_MCMETA_PATH).is_file();

        if !is_zip && !is_folder {
            continue;
        }

        let Ok(source) = ResourcePackSource::open(&path) else {
            continue;
        };
        if let Ok(meta) = source.metadata() {
            discovered.push(meta);
        }
    }

    discovered.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    discovered
}

/// Parse a Minecraft 1.8.9 `.lang` file (`key=value` lines) and merge entries into `target`.
///
/// Later calls overwrite existing keys while preserving untouched keys (`Locale.loadLocaleData`).
fn parse_lang_into(source: &str, target: &mut HashMap<String, String>) {
    let clean = source.strip_prefix('\u{FEFF}').unwrap_or(source);
    for raw_line in clean.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            if !key.is_empty() {
                target.insert(key.to_owned(), value.to_owned());
            }
        }
    }
}

/// Parse a single `sounds.json` document following vanilla 1.8.9 `SoundListSerializer`.
pub fn parse_sounds_json(
    source: &str,
) -> Result<HashMap<String, SoundEventDefinition>, ResourcePackError> {
    let clean = source.strip_prefix('\u{FEFF}').unwrap_or(source);
    let root: serde_json::Value = serde_json::from_str(clean)?;
    let root_obj = root.as_object().ok_or_else(|| {
        ResourcePackError::InvalidSoundDefinition("sounds.json root must be an object".to_owned())
    })?;

    let mut events = HashMap::with_capacity(root_obj.len());
    for (event_name, event_val) in root_obj {
        let obj = event_val.as_object().ok_or_else(|| {
            ResourcePackError::InvalidSoundDefinition(format!(
                "sound event '{event_name}' must be an object"
            ))
        })?;

        let replace = match obj.get("replace") {
            Some(v) => v.as_bool().ok_or_else(|| {
                ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'replace' must be a boolean"
                ))
            })?,
            None => false,
        };

        let category = match obj.get("category") {
            Some(v) => v
                .as_str()
                .ok_or_else(|| {
                    ResourcePackError::InvalidSoundDefinition(format!(
                        "sound event '{event_name}': 'category' must be a string"
                    ))
                })?
                .to_owned(),
            None => "master".to_owned(),
        };

        let mut sounds = Vec::new();
        if let Some(sounds_val) = obj.get("sounds") {
            let arr = sounds_val.as_array().ok_or_else(|| {
                ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'sounds' must be an array"
                ))
            })?;
            for item in arr {
                sounds.push(parse_sound_entry(event_name, item)?);
            }
        }

        events.insert(
            event_name.clone(),
            SoundEventDefinition {
                category,
                replace,
                sounds,
            },
        );
    }

    Ok(events)
}

/// Apply one `sounds.json` layer on top of `target` using vanilla 1.8.9 `SoundHandler` rules:
///
/// - If `def.replace == true` OR the event does not exist yet: replaces the event with `def`'s
///   category and sounds.
/// - If `def.replace == false` AND the event already exists: preserves the existing event's
///   category and appends `def.sounds` to its sound list.
pub fn merge_sounds_json_layer(
    target: &mut HashMap<String, MergedSoundEvent>,
    layer: HashMap<String, SoundEventDefinition>,
) {
    for (event_name, def) in layer {
        let replace_or_new = def.replace || !target.contains_key(&event_name);
        if replace_or_new {
            target.insert(
                event_name,
                MergedSoundEvent {
                    category: def.category,
                    sounds: def.sounds,
                },
            );
        } else if let Some(existing) = target.get_mut(&event_name) {
            existing.sounds.extend(def.sounds);
        }
    }
}

fn parse_sound_entry(
    event_name: &str,
    value: &serde_json::Value,
) -> Result<SoundEntry, ResourcePackError> {
    if let Some(name) = value.as_str() {
        return Ok(SoundEntry::file(name));
    }

    let obj = value.as_object().ok_or_else(|| {
        ResourcePackError::InvalidSoundDefinition(format!(
            "sound event '{event_name}': sound entry must be a string or object"
        ))
    })?;

    let name = obj
        .get("name")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            ResourcePackError::InvalidSoundDefinition(format!(
                "sound event '{event_name}': sound entry missing string 'name'"
            ))
        })?
        .to_owned();

    let entry_type = match obj.get("type") {
        None => SoundEntryType::File,
        Some(v) => match v.as_str() {
            Some("file") => SoundEntryType::File,
            Some("event") => SoundEntryType::Event,
            _ => {
                return Err(ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': invalid sound entry 'type'"
                )));
            }
        },
    };

    let volume = match obj.get("volume") {
        None => 1.0,
        Some(v) => {
            let f = v.as_f64().ok_or_else(|| {
                ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'volume' must be a number"
                ))
            })? as f32;
            if !(f > 0.0) {
                return Err(ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'volume' must be > 0"
                )));
            }
            f
        }
    };

    let pitch = match obj.get("pitch") {
        None => 1.0,
        Some(v) => {
            let f = v.as_f64().ok_or_else(|| {
                ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'pitch' must be a number"
                ))
            })? as f32;
            if !(f > 0.0) {
                return Err(ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'pitch' must be > 0"
                )));
            }
            f
        }
    };

    let weight = match obj.get("weight") {
        None => 1,
        Some(v) => {
            let w = v.as_i64().ok_or_else(|| {
                ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'weight' must be an integer"
                ))
            })?;
            if w <= 0 {
                return Err(ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'weight' must be > 0"
                )));
            }
            u32::try_from(w).map_err(|_| {
                ResourcePackError::InvalidSoundDefinition(format!(
                    "sound event '{event_name}': 'weight' out of u32 range"
                ))
            })?
        }
    };

    let stream = match obj.get("stream") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| {
            ResourcePackError::InvalidSoundDefinition(format!(
                "sound event '{event_name}': 'stream' must be a boolean"
            ))
        })?,
    };

    Ok(SoundEntry {
        name,
        volume,
        pitch,
        weight,
        entry_type,
        stream,
    })
}

/// Extract text from a vanilla Minecraft JSON chat component (`IChatComponent`), supporting
/// plain strings, JSON objects (`text`/`translate` + recursive `extra`), and JSON arrays.
fn extract_chat_component_text(value: &serde_json::Value) -> Result<String, ResourcePackError> {
    match value {
        serde_json::Value::String(s) => Ok(s.clone()),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        serde_json::Value::Bool(b) => Ok(b.to_string()),
        serde_json::Value::Array(items) => {
            if items.is_empty() {
                return Err(ResourcePackError::InvalidPackMcmeta(
                    "'pack.description' array cannot be empty".to_owned(),
                ));
            }
            let mut out = String::new();
            for item in items {
                out.push_str(&extract_chat_component_text(item)?);
            }
            Ok(out)
        }
        serde_json::Value::Object(map) => {
            let mut out = String::new();
            let mut recognized = false;
            if let Some(text) = map.get("text").and_then(serde_json::Value::as_str) {
                out.push_str(text);
                recognized = true;
            } else if let Some(translate) = map.get("translate").and_then(serde_json::Value::as_str)
            {
                out.push_str(translate);
                recognized = true;
            }
            if let Some(extra) = map.get("extra") {
                let arr = extra.as_array().ok_or_else(|| {
                    ResourcePackError::InvalidPackMcmeta(
                        "'pack.description.extra' must be an array".to_owned(),
                    )
                })?;
                recognized = true;
                for child in arr {
                    out.push_str(&extract_chat_component_text(child)?);
                }
            }
            if !recognized {
                return Err(ResourcePackError::InvalidPackMcmeta(
                    "'pack.description' object missing 'text', 'translate', or 'extra'".to_owned(),
                ));
            }
            Ok(out)
        }
        serde_json::Value::Null => Err(ResourcePackError::InvalidPackMcmeta(
            "'pack.description' cannot be null".to_owned(),
        )),
    }
}

fn normalize_archive_entry(raw: &str) -> String {
    let mut s = raw.replace('\\', "/");
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped.to_owned();
    }
    while let Some(stripped) = s.strip_prefix('/') {
        s = stripped.to_owned();
    }
    s
}

fn normalize_lookup_path(raw: &str) -> Option<String> {
    let normalized = normalize_archive_entry(raw);
    if normalized.is_empty() || normalized.ends_with('/') {
        return None;
    }
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return None;
        }
    }
    Some(normalized)
}

fn normalize_prefix(raw: &str) -> String {
    normalize_archive_entry(raw)
}

fn extract_valid_domain(normalized_path: &str) -> Option<&str> {
    let rest = normalized_path.strip_prefix("assets/")?;
    let domain = rest.split('/').next()?;
    if !domain.is_empty() && domain == domain.to_ascii_lowercase() {
        Some(domain)
    } else {
        None
    }
}

fn resolve_safe_folder_path(root: &Path, normalized_rel: &str) -> Option<PathBuf> {
    let rel = Path::new(normalized_rel);
    let mut out = root.to_path_buf();
    for component in rel.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

fn collect_folder_entries(root: &Path, dir: &Path, norm_prefix: &str, out: &mut Vec<String>) {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_folder_entries(root, &path, norm_prefix, out);
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            let normalized = rel
                .components()
                .filter_map(|c| match c {
                    Component::Normal(p) => Some(p.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/");
            if normalized.starts_with(norm_prefix) {
                out.push(normalized);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    use image::{Rgba, RgbaImage};
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;

    use super::*;

    const REAL_CLIENT_ZIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip");

    fn build_zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for &(path, data) in entries {
                writer.start_file(path, options).expect("start zip entry");
                writer.write_all(data).expect("write zip entry");
            }
            writer.finish().expect("finish zip");
        }
        cursor.into_inner()
    }

    fn make_tiny_png(color: [u8; 4]) -> Vec<u8> {
        let mut img = RgbaImage::new(2, 2);
        for y in 0..2 {
            for x in 0..2 {
                img.put_pixel(x, y, Rgba(color));
            }
        }
        let mut png_bytes = Cursor::new(Vec::new());
        img.write_to(&mut png_bytes, image::ImageFormat::Png)
            .expect("encode png");
        png_bytes.into_inner()
    }

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "valkyria_rp_test_{tag}_{}_{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self { path: dir }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn pack_mcmeta_validates_format_and_parses_plain_or_json_description() {
        // Plain string description + format 1 (1.8.9 compatible).
        let plain = PackMcmeta::parse_str(
            r#"{"pack":{"pack_format":1,"description":"Faithful 32x for 1.8.9"}}"#,
        )
        .expect("parse plain mcmeta");
        assert_eq!(plain.pack_format, 1);
        assert_eq!(plain.description, "Faithful 32x for 1.8.9");
        assert!(plain.is_compatible_189());
        assert_eq!(plain.compatibility(), PackCompatibility::Compatible);

        // JSON chat component object description + format 2 (too new for 1.8.9).
        let json_obj = PackMcmeta::parse_str(
            r#"{"pack":{"pack_format":2,"description":{"text":"§6Golden ","extra":[{"text":"Pack"}]}}}"#,
        )
        .expect("parse object description mcmeta");
        assert_eq!(json_obj.pack_format, 2);
        assert_eq!(json_obj.description, "§6Golden Pack");
        assert!(!json_obj.is_compatible_189());
        assert_eq!(json_obj.compatibility(), PackCompatibility::TooNew);

        // JSON chat component array description + format 0 (too old).
        let json_arr = PackMcmeta::parse_str(
            "\u{FEFF}{\"pack\":{\"pack_format\":0,\"description\":[\"Legacy \",{\"text\":\"Pack\"}]}}",
        )
        .expect("parse array description mcmeta");
        assert_eq!(json_arr.pack_format, 0);
        assert_eq!(json_arr.description, "Legacy Pack");
        assert_eq!(json_arr.compatibility(), PackCompatibility::TooOld);

        // Rejects missing pack section, non-integer pack_format, null/missing description.
        assert!(PackMcmeta::parse_str(r#"{"other":{}}"#).is_err());
        assert!(
            PackMcmeta::parse_str(r#"{"pack":{"pack_format":"1","description":"bad"}}"#).is_err()
        );
        assert!(PackMcmeta::parse_str(r#"{"pack":{"pack_format":1,"description":null}}"#).is_err());
        assert!(PackMcmeta::parse_str(r#"{"pack":{"pack_format":1}}"#).is_err());
    }

    #[test]
    fn in_memory_zip_source_reads_mcmeta_icon_entries_and_domains() {
        let icon = make_tiny_png([255, 0, 128, 255]);
        let zip_bytes = build_zip_bytes(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"In-Memory Pack"}}"#,
            ),
            ("pack.png", &icon),
            (
                "assets/minecraft/textures/blocks/stone.png",
                b"CUSTOM_STONE_PNG",
            ),
            (
                "assets/minecraft/textures/blocks/dirt.png",
                b"CUSTOM_DIRT_PNG",
            ),
            (
                "assets/custommod/models/block/test.json",
                br#"{"parent":"block/cube_all"}"#,
            ),
            // Non-lowercase namespace must be ignored by resource_domains() (vanilla behavior).
            ("assets/UpperCase/textures/a.png", b"IGNORED_DOMAIN"),
        ]);

        let source =
            ResourcePackSource::from_zip_bytes("memory_pack.zip", zip_bytes).expect("open mem zip");

        assert_eq!(source.name(), "memory_pack.zip");
        assert_eq!(source.kind(), ResourcePackKind::MemoryZip);
        let mcmeta = source.require_pack_mcmeta().expect("mcmeta present");
        assert_eq!(mcmeta.pack_format, 1);
        assert_eq!(mcmeta.description, "In-Memory Pack");

        let decoded_icon = source
            .decode_pack_icon()
            .expect("decode pack.png")
            .expect("icon exists");
        assert_eq!((decoded_icon.width, decoded_icon.height), (2, 2));
        assert_eq!(&decoded_icon.rgba[0..4], &[255, 0, 128, 255]);

        assert_eq!(
            source.read_entry("assets/minecraft/textures/blocks/stone.png"),
            Some(b"CUSTOM_STONE_PNG".to_vec())
        );
        assert_eq!(
            source.read_entry("/assets\\minecraft\\textures\\blocks\\dirt.png"),
            Some(b"CUSTOM_DIRT_PNG".to_vec())
        );
        assert!(source.read_entry("assets/minecraft/textures/blocks/missing.png").is_none());

        let block_textures = source.list_entries("assets/minecraft/textures/blocks/");
        assert_eq!(
            block_textures,
            vec![
                "assets/minecraft/textures/blocks/dirt.png".to_owned(),
                "assets/minecraft/textures/blocks/stone.png".to_owned(),
            ]
        );

        let domains = source.resource_domains();
        assert!(domains.contains("minecraft"));
        assert!(domains.contains("custommod"));
        assert!(!domains.contains("UpperCase"));
    }

    #[test]
    fn discover_resource_packs_finds_valid_zip_and_folder_packs_and_skips_invalid() {
        let tmp = TempDirGuard::new("discover");
        let dir = tmp.path();

        // 1. Valid .zip pack with pack.png (format 1).
        let icon = make_tiny_png([0, 200, 255, 255]);
        let valid_zip = build_zip_bytes(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"Beta Zip Pack"}}"#,
            ),
            ("pack.png", &icon),
            ("assets/minecraft/textures/blocks/stone.png", b"ZIP_STONE"),
        ]);
        std::fs::write(dir.join("beta_pack.zip"), &valid_zip).expect("write beta_pack.zip");

        // 2. Valid unzipped folder pack without pack.png (format 1).
        let folder_pack = dir.join("AlphaFolder");
        std::fs::create_dir_all(folder_pack.join("assets/minecraft/textures/blocks"))
            .expect("mkdir folder pack");
        std::fs::write(
            folder_pack.join("pack.mcmeta"),
            r#"{"pack":{"pack_format":1,"description":{"text":"Alpha Folder"}}}"#,
        )
        .expect("write folder mcmeta");
        std::fs::write(
            folder_pack.join("assets/minecraft/textures/blocks/dirt.png"),
            b"FOLDER_DIRT",
        )
        .expect("write folder dirt");

        // 3. Valid .zip pack with incompatible format (format 3 -> TooNew, still discovered like vanilla).
        let newer_zip = build_zip_bytes(&[(
            "pack.mcmeta",
            br#"{"pack":{"pack_format":3,"description":"Future Pack"}}"#,
        )]);
        std::fs::write(dir.join("gamma_future.zip"), &newer_zip).expect("write gamma_future.zip");

        // 4. Invalid .zip missing pack.mcmeta -> must be skipped.
        let no_meta_zip = build_zip_bytes(&[("assets/minecraft/textures/blocks/sand.png", b"X")]);
        std::fs::write(dir.join("broken_no_meta.zip"), &no_meta_zip).expect("write broken zip");

        // 5. Corrupt .zip file -> must be skipped.
        std::fs::write(dir.join("corrupt.zip"), b"not a zip file").expect("write corrupt.zip");

        // 6. Folder without pack.mcmeta -> must be skipped.
        std::fs::create_dir_all(dir.join("NotAPackFolder")).expect("mkdir not a pack");

        // 7. Folder with malformed pack.mcmeta -> must be skipped.
        let bad_folder = dir.join("BadMetaFolder");
        std::fs::create_dir_all(&bad_folder).expect("mkdir bad folder");
        std::fs::write(bad_folder.join("pack.mcmeta"), "{not valid json")
            .expect("write bad mcmeta");

        // 8. Random non-zip file -> must be skipped.
        std::fs::write(dir.join("readme.txt"), "hello").expect("write readme");

        let found = discover_resource_packs(dir);
        let names: Vec<&str> = found.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, vec!["AlphaFolder", "beta_pack.zip", "gamma_future.zip"]);

        assert_eq!(found[0].kind, ResourcePackKind::Folder);
        assert_eq!(found[0].description, "Alpha Folder");
        assert!(found[0].is_compatible_189());
        assert!(found[0].icon_png.is_none());

        assert_eq!(found[1].kind, ResourcePackKind::Zip);
        assert_eq!(found[1].description, "Beta Zip Pack");
        assert!(found[1].is_compatible_189());
        let decoded = found[1]
            .decode_icon()
            .expect("decode beta icon")
            .expect("beta has icon");
        assert_eq!((decoded.width, decoded.height), (2, 2));

        assert_eq!(found[2].kind, ResourcePackKind::Zip);
        assert_eq!(found[2].pack_format, 3);
        assert_eq!(found[2].compatibility, PackCompatibility::TooNew);
        assert!(!found[2].is_compatible_189());

        // Verify folder pack reads entries and rejects path traversal.
        let folder_src = ResourcePackSource::open(&found[0].path).expect("open folder source");
        assert_eq!(
            folder_src.read_entry("assets/minecraft/textures/blocks/dirt.png"),
            Some(b"FOLDER_DIRT".to_vec())
        );
        assert!(folder_src.read_entry("../readme.txt").is_none());
        assert_eq!(
            folder_src.list_entries("assets/minecraft/textures/"),
            vec!["assets/minecraft/textures/blocks/dirt.png".to_owned()]
        );
    }

    #[test]
    fn stack_priority_override_and_en_us_lang_merge_over_real_client_zip() {
        let client_path = Path::new(REAL_CLIENT_ZIP);
        if !client_path.exists() {
            eprintln!("skipping real client.zip overlay test: client.zip not found");
            return;
        }

        let base = ResourcePackSource::open_zip(client_path).expect("open real client.zip");
        // Sanity check: vanilla client.zip has no pack.mcmeta, has pack.png, stone, models, blockstates, en_US.lang.
        assert!(base.pack_mcmeta().is_none());
        assert!(base.pack_icon_png().is_some());

        let vanilla_stone = base
            .read_entry("assets/minecraft/textures/blocks/stone.png")
            .expect("vanilla stone.png");
        let vanilla_dirt = base
            .read_entry("assets/minecraft/textures/blocks/dirt.png")
            .expect("vanilla dirt.png");
        let vanilla_grass_state = base
            .read_entry("assets/minecraft/blockstates/grass.json")
            .expect("vanilla grass blockstate");

        // Lower-priority overlay (folder pack): overrides stone.png, dirt.png, stone.json model, and 2 lang keys.
        let tmp = TempDirGuard::new("overlay_folder");
        let low_dir = tmp.path().join("LowPriorityFolder");
        std::fs::create_dir_all(low_dir.join("assets/minecraft/textures/blocks")).unwrap();
        std::fs::create_dir_all(low_dir.join("assets/minecraft/models/block")).unwrap();
        std::fs::create_dir_all(low_dir.join("assets/minecraft/lang")).unwrap();
        std::fs::write(
            low_dir.join("pack.mcmeta"),
            r#"{"pack":{"pack_format":1,"description":"Low Folder"}}"#,
        )
        .unwrap();
        std::fs::write(
            low_dir.join("assets/minecraft/textures/blocks/stone.png"),
            b"LOW_STONE",
        )
        .unwrap();
        std::fs::write(
            low_dir.join("assets/minecraft/textures/blocks/dirt.png"),
            b"LOW_DIRT",
        )
        .unwrap();
        std::fs::write(
            low_dir.join("assets/minecraft/models/block/stone.json"),
            br#"{"custom":"low_stone_model"}"#,
        )
        .unwrap();
        std::fs::write(
            low_dir.join("assets/minecraft/lang/en_US.lang"),
            "# Low pack overrides\ntile.stone.stone.name=Low Pack Rock\ntile.dirt.default.name=Low Pack Soil\ncustom.low.key=Only Low\n",
        )
        .unwrap();
        let low_pack = ResourcePackSource::open_folder(&low_dir).expect("open low folder pack");

        // Higher-priority overlay (in-memory zip): overrides stone.png, adds water_still.png.mcmeta without replacing png,
        // and overrides tile.stone.stone.name in en_US.lang.
        let high_zip = build_zip_bytes(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"High Zip"}}"#,
            ),
            ("assets/minecraft/textures/blocks/stone.png", b"HIGH_STONE"),
            (
                "assets/minecraft/textures/blocks/water_still.png.mcmeta",
                br#"{"animation":{"frametime":4}}"#,
            ),
            (
                "assets/minecraft/lang/en_US.lang",
                b"tile.stone.stone.name=High Pack Granite\ncustom.high.key=Only High\n",
            ),
        ]);
        let high_pack =
            ResourcePackSource::from_zip_bytes("HighZip.zip", high_zip).expect("open high zip");

        // Stack: [high_pack, low_pack] over vanilla client.zip (highest priority first).
        let stack = ResourcePackStack::with_overlays(base, vec![high_pack, low_pack]);

        // 1. stone.png -> resolved from highest-priority pack.
        assert_eq!(
            stack.read_entry("assets/minecraft/textures/blocks/stone.png"),
            Some(b"HIGH_STONE".to_vec())
        );
        assert_ne!(
            stack
                .read_entry("assets/minecraft/textures/blocks/stone.png")
                .unwrap(),
            vanilla_stone
        );

        // 2. dirt.png -> absent in high_pack, resolved from low_pack (not vanilla).
        assert_eq!(
            stack.read_entry("assets/minecraft/textures/blocks/dirt.png"),
            Some(b"LOW_DIRT".to_vec())
        );
        assert_ne!(
            stack
                .read_entry("assets/minecraft/textures/blocks/dirt.png")
                .unwrap(),
            vanilla_dirt
        );

        // 3. Untouched textures / blockstates / models -> fall back cleanly to vanilla client.zip!
        assert_eq!(
            stack.read_entry("assets/minecraft/blockstates/grass.json"),
            Some(vanilla_grass_state)
        );
        assert!(stack
            .read_entry("assets/minecraft/textures/blocks/cobblestone.png")
            .is_some());
        assert_eq!(
            stack.read_entry("assets/minecraft/models/block/stone.json"),
            Some(br#"{"custom":"low_stone_model"}"#.to_vec())
        );

        // 4. FallbackResourceManager .mcmeta pairing: high_pack's water_still.png.mcmeta pairs
        // with vanilla client.zip's water_still.png!
        let water = stack
            .resolve_entry("assets/minecraft/textures/blocks/water_still.png")
            .expect("resolve water_still.png");
        assert_eq!(water.pack_name, "client.zip");
        assert_eq!(
            water.mcmeta.as_deref(),
            Some(&br#"{"animation":{"frametime":4}}"#[..])
        );

        // 5. en_US.lang overlay merging: high beats low beats vanilla, untouched vanilla keys preserved!
        let lang = stack.load_merged_en_us();
        assert_eq!(
            lang.get("tile.stone.stone.name").map(String::as_str),
            Some("High Pack Granite")
        );
        assert_eq!(
            lang.get("tile.dirt.default.name").map(String::as_str),
            Some("Low Pack Soil")
        );
        assert_eq!(
            lang.get("custom.low.key").map(String::as_str),
            Some("Only Low")
        );
        assert_eq!(
            lang.get("custom.high.key").map(String::as_str),
            Some("Only High")
        );
        // Untouched vanilla 1.8.9 keys from client.zip must remain intact!
        assert_eq!(
            lang.get("tile.grass.name").map(String::as_str),
            Some("Grass Block")
        );
        assert_eq!(
            lang.get("item.swordDiamond.name").map(String::as_str),
            Some("Diamond Sword")
        );
        assert!(
            lang.len() > 2000,
            "expected full vanilla en_US.lang + overrides, got {} entries",
            lang.len()
        );
    }

    #[test]
    fn sounds_json_merges_additive_and_replace_true_layers_1_to_1() {
        let base_zip = build_zip_bytes(&[(
            "assets/minecraft/sounds.json",
            br#"{
                "dig.stone": {
                    "category": "block",
                    "sounds": ["dig/stone1", "dig/stone2"]
                },
                "mob.pig.say": {
                    "category": "neutral",
                    "sounds": ["mob/pig/say1"]
                },
                "ambient.cave.cave": {
                    "category": "ambient",
                    "sounds": ["ambient/cave/cave1"]
                }
            }"#,
        )]);

        // Low overlay: additively appends to dig.stone (replace omitted -> false) and replaces mob.pig.say.
        let low_zip = build_zip_bytes(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"Low Sounds"}}"#,
            ),
            (
                "assets/minecraft/sounds.json",
                br#"{
                    "dig.stone": {
                        "category": "player",
                        "sounds": [
                            {"name": "dig/stone_extra", "volume": 0.75, "pitch": 1.1, "weight": 3}
                        ]
                    },
                    "mob.pig.say": {
                        "category": "hostile",
                        "replace": true,
                        "sounds": ["mob/pig/custom_oink"]
                    }
                }"#,
            ),
        ]);

        // High overlay: additively appends another sound to mob.pig.say (after low replaced it)
        // and adds a brand-new custom event.
        let high_zip = build_zip_bytes(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"High Sounds"}}"#,
            ),
            (
                "assets/minecraft/sounds.json",
                br#"{
                    "mob.pig.say": {
                        "replace": false,
                        "sounds": [{"name": "mob/pig/high_oink", "stream": true}]
                    },
                    "custom.laser": {
                        "category": "player",
                        "sounds": [{"name": "dig.stone", "type": "event"}]
                    }
                }"#,
            ),
        ]);

        let stack = ResourcePackStack::with_overlays(
            ResourcePackSource::from_zip_bytes("base.zip", base_zip).unwrap(),
            vec![
                ResourcePackSource::from_zip_bytes("high.zip", high_zip).unwrap(),
                ResourcePackSource::from_zip_bytes("low.zip", low_zip).unwrap(),
            ],
        );

        let merged = stack
            .load_merged_sounds_json()
            .expect("merge sounds.json layers");

        // dig.stone: additive merge preserves base category ("block") and appends low's entry.
        let dig_stone = merged.get("dig.stone").expect("dig.stone");
        assert_eq!(dig_stone.category, "block");
        assert_eq!(dig_stone.sounds.len(), 3);
        assert_eq!(dig_stone.sounds[0].name, "dig/stone1");
        assert_eq!(dig_stone.sounds[1].name, "dig/stone2");
        assert_eq!(dig_stone.sounds[2].name, "dig/stone_extra");
        assert!((dig_stone.sounds[2].volume - 0.75).abs() < 1e-6);
        assert!((dig_stone.sounds[2].pitch - 1.1).abs() < 1e-6);
        assert_eq!(dig_stone.sounds[2].weight, 3);

        // mob.pig.say: low replaced vanilla ("hostile", ["mob/pig/custom_oink"]), then high
        // additively appended "mob/pig/high_oink" (keeping low's "hostile" category!).
        let pig_say = merged.get("mob.pig.say").expect("mob.pig.say");
        assert_eq!(pig_say.category, "hostile");
        assert_eq!(pig_say.sounds.len(), 2);
        assert_eq!(pig_say.sounds[0].name, "mob/pig/custom_oink");
        assert_eq!(pig_say.sounds[1].name, "mob/pig/high_oink");
        assert!(pig_say.sounds[1].stream);

        // ambient.cave.cave: untouched vanilla event preserved.
        let cave = merged.get("ambient.cave.cave").expect("ambient.cave.cave");
        assert_eq!(cave.category, "ambient");
        assert_eq!(cave.sounds.len(), 1);
        assert_eq!(cave.sounds[0].name, "ambient/cave/cave1");

        // custom.laser: new event with SoundEntryType::Event.
        let laser = merged.get("custom.laser").expect("custom.laser");
        assert_eq!(laser.category, "player");
        assert_eq!(laser.sounds.len(), 1);
        assert_eq!(laser.sounds[0].entry_type, SoundEntryType::Event);

        // Invalid sound definitions (non-positive volume/pitch/weight or unknown type) fail cleanly.
        assert!(parse_sounds_json(r#"{"a":{"sounds":[{"name":"x","volume":0.0}]}}"#).is_err());
        assert!(parse_sounds_json(r#"{"a":{"sounds":[{"name":"x","pitch":-1.0}]}}"#).is_err());
        assert!(parse_sounds_json(r#"{"a":{"sounds":[{"name":"x","weight":0}]}}"#).is_err());
        assert!(parse_sounds_json(r#"{"a":{"sounds":[{"name":"x","type":"invalid"}]}}"#).is_err());
    }

    #[test]
    fn stack_mutations_list_union_and_mcmeta_non_inheritance_match_vanilla() {
        let base_zip = build_zip_bytes(&[
            ("assets/minecraft/textures/blocks/water_still.png", b"VANILLA_WATER"),
            (
                "assets/minecraft/textures/blocks/water_still.png.mcmeta",
                br#"{"animation":{"frametime":2}}"#,
            ),
            ("assets/minecraft/textures/blocks/stone.png", b"VANILLA_STONE"),
        ]);
        let static_water_zip = build_zip_bytes(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"Static Water"}}"#,
            ),
            ("assets/minecraft/textures/blocks/water_still.png", b"STATIC_WATER"),
            ("assets/minecraft/textures/blocks/custom_new.png", b"NEW_TEX"),
        ]);
        let top_stone_zip = build_zip_bytes(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"Top Stone"}}"#,
            ),
            ("assets/minecraft/textures/blocks/stone.png", b"TOP_STONE"),
        ]);

        let mut stack =
            ResourcePackStack::new(ResourcePackSource::from_zip_bytes("base.zip", base_zip).unwrap());
        stack.push_lowest_overlay(
            ResourcePackSource::from_zip_bytes("static_water.zip", static_water_zip).unwrap(),
        );
        stack.push_highest_priority(
            ResourcePackSource::from_zip_bytes("top_stone.zip", top_stone_zip).unwrap(),
        );

        assert_eq!(stack.overlays().len(), 2);
        assert_eq!(stack.overlays()[0].name(), "top_stone.zip");
        assert_eq!(stack.overlays()[1].name(), "static_water.zip");

        // Higher pack replaces water_still.png without .mcmeta -> MUST NOT inherit vanilla's .mcmeta!
        let resolved_water = stack
            .resolve_entry("assets/minecraft/textures/blocks/water_still.png")
            .expect("resolve water_still.png");
        assert_eq!(resolved_water.pack_name, "static_water.zip");
        assert_eq!(resolved_water.data, b"STATIC_WATER");
        assert!(resolved_water.mcmeta.is_none());

        // read_resource_location resolves domain + path identically.
        assert_eq!(
            stack.read_resource_location("minecraft", "textures/blocks/stone.png"),
            Some(b"TOP_STONE".to_vec())
        );

        // list_entries produces deduplicated sorted union across base + overlays.
        let entries = stack.list_entries("assets/minecraft/textures/blocks/");
        assert_eq!(
            entries,
            vec![
                "assets/minecraft/textures/blocks/custom_new.png".to_owned(),
                "assets/minecraft/textures/blocks/stone.png".to_owned(),
                "assets/minecraft/textures/blocks/water_still.png".to_owned(),
                "assets/minecraft/textures/blocks/water_still.png.mcmeta".to_owned(),
            ]
        );

        // Clearing overlays restores vanilla base resolution and vanilla .mcmeta.
        stack.clear_overlays();
        assert!(stack.overlays().is_empty());
        let vanilla_water = stack
            .resolve_entry("assets/minecraft/textures/blocks/water_still.png")
            .expect("resolve vanilla water");
        assert_eq!(vanilla_water.pack_name, "base.zip");
        assert!(vanilla_water.mcmeta.is_some());

        // Non-existent resourcepacks directory returns empty Vec cleanly.
        assert!(discover_resource_packs(Path::new(r"Z:\nonexistent_valkyria_rp_dir_12345")).is_empty());
    }

    #[test]
    fn pack_mcmeta_parses_optional_language_section_1_to_1() {
        let mcmeta = PackMcmeta::parse_str(
            r#"{
                "pack": { "pack_format": 1, "description": "Polyglot Pack" },
                "language": {
                    "en_US": { "name": "English", "region": "US" },
                    "ar_SA": { "name": "العربية", "region": "العالم العربي", "bidirectional": true },
                    "xx_EMPTY": { "name": "", "region": "Nowhere" },
                    "xx_BAD": { "name": "Bad", "region": "Bad", "bidirectional": "nope" }
                }
            }"#,
        )
        .expect("parse pack.mcmeta with language section");

        assert_eq!(mcmeta.languages.len(), 2);
        let en = mcmeta.languages.get("en_US").expect("en_US");
        assert_eq!(en.name, "English");
        assert_eq!(en.region, "US");
        assert!(!en.bidirectional);

        let ar = mcmeta.languages.get("ar_SA").expect("ar_SA");
        assert_eq!(ar.name, "العربية");
        assert_eq!(ar.region, "العالم العربي");
        assert!(ar.bidirectional);

        // Plain pack.mcmeta without "language" produces empty map cleanly.
        let plain =
            PackMcmeta::parse_str(r#"{"pack":{"pack_format":1,"description":"No Lang"}}"#).unwrap();
        assert!(plain.languages.is_empty());
    }
}
