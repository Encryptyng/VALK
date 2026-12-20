//! Installation choices belong to the game directory, never to a shared HUD profile.
use super::ModId;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, io, path::Path};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModLibrary {
    #[serde(deserialize_with = "super::registry::read_mod_set")]
    removed: BTreeSet<ModId>,
}
impl ModLibrary {
    pub const FILE: &'static str = "mod_library.json";

    pub fn load(directory: &Path) -> Result<Self, String> {
        match fs::read(directory.join(Self::FILE)) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).map_err(|e| format!("Invalid mod library: {e}"))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("Cannot read mod library: {e}")),
        }
    }

    /// Re-read before committing so edits from another launcher are retained.
    pub fn update(&mut self, dir: &Path, mods: &[ModId], remove: bool) -> Result<(), String> {
        let mut next = Self::load(dir)?;
        for id in mods {
            if remove {
                next.removed.insert(*id);
            } else {
                next.removed.remove(id);
            }
        }
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        valkyria_core::storage::atomic_write(&dir.join(Self::FILE), &bytes)
            .map_err(|e| format!("Cannot save mod library: {e}"))?;
        *self = next;
        Ok(())
    }

    #[inline]
    pub fn includes(&self, id: ModId) -> bool {
        self.removed.is_empty() || !self.removed.contains(&id)
    }
    pub fn included_count(&self) -> usize {
        ModId::ALL.len() - self.removed.len()
    }
}
