//! The reader and the writer must agree on which level metadata is usable.
//! Only a validated primary may replace level.dat_old.
use crate::RegionError;
use valkyria_core::storage::atomic_write;
use valkyria_nbt::{NbtCompound, read_gzip_nbt, write_gzip_nbt};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push("_old");
    name.into()
}

fn decode(bytes: &[u8]) -> Result<NbtCompound, RegionError> {
    let root = read_gzip_nbt(bytes)?;
    root.get_compound("Data").ok_or(RegionError::MissingTag("Data"))?;
    Ok(root)
}

pub(super) struct LevelDocument {
    pub root: NbtCompound,
    previous: Option<Vec<u8>>,
}

impl LevelDocument {
    pub fn new(root: NbtCompound) -> Self {
        Self { root, previous: None }
    }

    /// Only two absent files mean this is a new world. A read or parse error
    /// must never silently replace the player's metadata with initial values.
    pub fn load(path: &Path) -> Result<Option<Self>, RegionError> {
        let primary_error = match fs::read(path) {
            Ok(bytes) => match decode(&bytes) {
                Ok(root) => {
                    return Ok(Some(Self {
                        root,
                        previous: Some(bytes),
                    }));
                }
                Err(error) => Some(error),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        match fs::read(backup_path(path)) {
            Ok(bytes) => Ok(Some(Self::new(decode(&bytes)?))),
            Err(error) if error.kind() == ErrorKind::NotFound => match primary_error {
                None => Ok(None),
                Some(error) => Err(error),
            },
            Err(error) => Err(error.into()),
        }
    }

    pub fn read_world(dir: &Path) -> Result<NbtCompound, RegionError> {
        let doc = Self::load(&dir.join("level.dat"))?
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "missing level.dat and level.dat_old"))?;
        Ok(doc.root)
    }

    pub fn save(self, path: &Path) -> Result<(), RegionError> {
        let mut encoded = Vec::new();
        write_gzip_nbt(&mut encoded, &self.root)?;
        // Keep the primary in place even during rotation. A failed write of
        // either sibling can't leave the world without a readable copy.
        if let Some(previous) = self.previous {
            atomic_write(&backup_path(path), &previous)?;
        }
        atomic_write(path, &encoded)?;
        Ok(())
    }
}
