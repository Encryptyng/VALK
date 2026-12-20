//! The on-disk envelope is separate from HIL1 share codes. Version zero is
//! the original unversioned JSON. Reading never changes any files.
use super::OverlayStore;
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: u64 = 1;

#[derive(Serialize)]
struct Document<'a> {
    schema_version: u64,
    #[serde(flatten)]
    store: &'a OverlayStore,
}

enum Source {
    Missing,
    Valid(OverlayStore, Vec<u8>),
    Damaged(Vec<u8>, String),
}

// Unsupported versions and I/O errors must never be treated like a missing
// file. In particular, do not roll a newer format back to a legacy backup.
fn read_source(path: &Path) -> Result<Source, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Source::Missing),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(e) => return Ok(Source::Damaged(bytes, e.to_string())),
    };
    let version = match value.get("schema_version") {
        None => 0,
        Some(v) => v.as_u64().ok_or("invalid profile schema version")?,
    };
    if version > SCHEMA_VERSION {
        return Err(format!("unsupported profile schema {version}"));
    }
    let has_profiles = value
        .get("profiles")
        .and_then(|v| v.as_object())
        .is_some_and(|p| !p.is_empty());
    let legacy_preferences = version == 0
        && value.get("profiles").is_none()
        && (value.get("prefs").is_some() || value.get("keybinds").is_some());
    if !has_profiles && !legacy_preferences {
        return Ok(Source::Damaged(bytes, "missing profile data".into()));
    }
    match serde_json::from_value::<OverlayStore>(value) {
        Ok(mut store) => {
            // Includes the legacy Inventory HUD -> Item Counter migration.
            store.sanitize();
            Ok(Source::Valid(store, bytes))
        }
        Err(e) => Ok(Source::Damaged(bytes, e.to_string())),
    }
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    if result.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    result
}

fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    valkyria_core::storage::atomic_write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

impl OverlayStore {
    /// Returns the active store and whether it came from the last known good backup.
    pub(crate) fn load_checked(path: &Path) -> Result<(Self, bool), String> {
        let failure = match read_source(path)? {
            Source::Valid(store, _) => return Ok((store, false)),
            Source::Missing => None,
            Source::Damaged(_, error) => Some(error),
        };
        match read_source(&sibling(path, ".bak"))? {
            Source::Valid(store, _) => Ok((store, true)),
            Source::Missing if failure.is_none() => Ok((Self::default(), false)),
            _ => Err(failure.unwrap_or_else(|| "profile backup is unreadable".into())),
        }
    }

    pub fn load_or_default(path: &Path) -> Self {
        match Self::load_checked(path) {
            Ok((store, _)) => store,
            Err(error) => {
                eprintln!("Cannot load {}: {error}", path.display());
                Self::default()
            }
        }
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        if self.profiles.is_empty() {
            return Err("cannot save an empty profile store".into());
        }
        let bytes = serde_json::to_vec_pretty(&Document {
            schema_version: SCHEMA_VERSION,
            store: self,
        })
        .map_err(|e| format!("serialize profiles: {e}"))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let backup = sibling(path, ".bak");
        match read_source(path)? {
            Source::Valid(_, previous) => {
                if previous == bytes {
                    return Ok(());
                }
                replace(&backup, &previous)?;
            }
            Source::Missing => {}
            Source::Damaged(previous, error) => {
                if !matches!(read_source(&backup)?, Source::Valid(..)) {
                    return Err(format!("preserving damaged profiles: {error}"));
                }
                // Restore on the next explicit edit, keeping both the backup and
                // the damaged bytes for manual recovery.
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let archive = sibling(path, &format!(".damaged-{stamp}"));
                write_new(&archive, &previous).map_err(|e| format!("{}: {e}", archive.display()))?;
            }
        }
        replace(path, &bytes)
    }
}

#[cfg(test)]
mod tests;
