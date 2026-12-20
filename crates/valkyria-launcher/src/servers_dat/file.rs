//! Transactional client edits. Retain the original bytes until an edit succeeds so
//! unknown NBT tags survive edits, even when two rows have identical addresses.

use super::{ServerEntry, VanillaServerList, backup_path, commit, nbt::decode_root, profile_io, read_existing};
use crate::game_profile::GameProfileError;
use valkyria_nbt::{NbtTag, write_named_root_nbt};
use std::path::{Path, PathBuf};

pub enum ServerEdit {
    Save { index: Option<usize>, name: String, ip: String, accept_textures: Option<bool> },
    Remove(usize),
    Move { from: usize, to: usize },
    PackPolicy { index: usize, accept_textures: Option<bool> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerListWarning {
    Unreadable,
    UsingBackup,
    Changed,
    SaveFailed,
}

#[derive(Debug)]
enum Source {
    Missing,
    Loaded(Vec<u8>),
    Protected,
}

#[derive(Debug)]
pub struct ServerListFile {
    path: PathBuf,
    list: VanillaServerList,
    source: Source,
    warning: Option<ServerListWarning>,
}

impl ServerListFile {
    /// An absent file starts fresh. A broken file can only be read via its backup.
    /// No files are modified on startup, including during recovery.
    pub fn open(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_owned();
        match load(&path) {
            Ok((list, source)) => Self { path, list, source, warning: None },
            Err(error) => {
                eprintln!("Failed to load {}: {error}", path.display());
                let (list, warning) = match VanillaServerList::load(backup_path(&path)) {
                    Ok(list) => (list, ServerListWarning::UsingBackup),
                    Err(backup_error) => {
                        eprintln!("No usable server list backup: {backup_error}");
                        (VanillaServerList::empty(), ServerListWarning::Unreadable)
                    }
                };
                Self { path, list, source: Source::Protected, warning: Some(warning) }
            }
        }
    }

    pub fn reload(&mut self) {
        *self = Self::open(&self.path);
    }

    pub fn entries(&self) -> &[ServerEntry] {
        self.list.entries()
    }

    pub fn warning(&self) -> Option<ServerListWarning> {
        self.warning
    }

    pub fn can_edit(&self) -> bool {
        !matches!(self.source, Source::Protected)
    }

    /// The returned row is the new selection. Failed edits leave both the old rows
    /// and the selection in place. Never retry by silently using a fresh list.
    pub fn apply(&mut self, edit: ServerEdit) -> Result<Option<usize>, GameProfileError> {
        if !self.can_edit() {
            return Err(GameProfileError::ServerListReadOnly);
        }
        let result = self.try_apply(edit);
        self.warning = match &result {
            Ok(_) => None,
            Err(GameProfileError::ServerListChanged) => {
                self.source = Source::Protected;
                Some(ServerListWarning::Changed)
            }
            Err(_) => Some(ServerListWarning::SaveFailed),
        };
        result
    }

    fn try_apply(&mut self, edit: ServerEdit) -> Result<Option<usize>, GameProfileError> {
        let (root_name, mut root, original) = match &self.source {
            Source::Missing => (String::new(), self.list.to_nbt(), None),
            Source::Loaded(bytes) => {
                let (name, root) = decode_root(bytes)?;
                (name, root, Some(bytes.as_slice()))
            }
            Source::Protected => return Err(GameProfileError::ServerListReadOnly),
        };
        let Some(NbtTag::List(rows)) = root.entries_mut().get_mut("servers") else {
            return Err(GameProfileError::InvalidServersDat("expected a servers list"));
        };
        let selected = edit.apply_to(rows)?;
        let updated = VanillaServerList::from_nbt(&root)?;
        let mut bytes = Vec::new();
        write_named_root_nbt(&mut bytes, &root_name, &root)?;

        // Refresh instead of applying an index-based change to a different file.
        let current = read_existing(&self.path).map_err(|e| profile_io(&self.path, e))?;
        if current.as_deref() != original {
            return Err(GameProfileError::ServerListChanged);
        }
        commit(&self.path, &bytes, original, profile_io)?;
        self.list = updated;
        self.source = Source::Loaded(bytes);
        Ok(selected)
    }
}

fn load(path: &Path) -> Result<(VanillaServerList, Source), GameProfileError> {
    match read_existing(path).map_err(|e| profile_io(path, e))? {
        Some(bytes) => Ok((VanillaServerList::from_nbt_bytes(&bytes)?, Source::Loaded(bytes))),
        None => Ok((VanillaServerList::default(), Source::Missing)),
    }
}

fn row_at(rows: &mut [NbtTag], index: usize) -> Result<&mut valkyria_nbt::NbtCompound, GameProfileError> {
    match rows.get_mut(index) {
        Some(NbtTag::Compound(row)) => Ok(row),
        _ => Err(GameProfileError::InvalidServerIndex(index)),
    }
}

fn set_pack_policy(row: &mut valkyria_nbt::NbtCompound, accept: Option<bool>) {
    if let Some(value) = accept {
        row.set_bool("acceptTextures", value);
    } else {
        row.remove("acceptTextures");
    }
}

impl ServerEdit {
    fn apply_to(self, rows: &mut Vec<NbtTag>) -> Result<Option<usize>, GameProfileError> {
        let selected = match self {
            Self::Save { index: None, name, ip, accept_textures } => {
                let entry = ServerEntry::new(name, ip).with_accept_textures(accept_textures);
                rows.push(NbtTag::Compound(entry.to_nbt()));
                rows.len() - 1
            }
            Self::Save { index: Some(index), name, ip, accept_textures } => {
                let row = row_at(rows, index)?;
                row.set_string("name", name);
                row.set_string("ip", ip);
                set_pack_policy(row, accept_textures);
                index
            }
            Self::PackPolicy { index, accept_textures } => {
                set_pack_policy(row_at(rows, index)?, accept_textures);
                index
            }
            Self::Remove(index) => {
                row_at(rows, index)?;
                rows.remove(index);
                return Ok(rows.len().checked_sub(1).map(|last| last.min(index)));
            }
            Self::Move { from, to } => {
                row_at(rows, from)?;
                row_at(rows, to)?;
                rows.swap(from, to);
                to
            }
        };
        Ok(Some(selected))
    }
}
