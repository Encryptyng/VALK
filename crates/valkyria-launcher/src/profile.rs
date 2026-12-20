//! Launch profiles, JSON persistence, and `valkyria-muninn` CLI argument building.

#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};

use valkyria_auth::AccountSession;
use valkyria_settings::{ValkyriaConfig, VanillaOptions};
use serde::{Deserialize, Serialize};

#[cfg(test)]
use crate::LauncherError;
use crate::discovery::{DetectedInstall, load_options_from_install};

/// A named launch configuration for starting `valkyria-muninn`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaunchProfile {
    /// Human-readable profile name shown in the launcher.
    pub name: String,
    /// Player username (`--user`).
    pub username: String,
    /// Optional server address (`host` or `host:port`) passed via `--connect`.
    pub server_address: Option<String>,
    /// Path to the Minecraft 1.8.9 client jar (`--client-jar`).
    pub client_jar: PathBuf,
    /// Game data directory for saves, screenshots, and `options.txt`.
    pub game_dir: PathBuf,
    /// Vanilla 1.8.9 GUI scale (`0` = Auto, `1` = Small, `2` = Normal, `3` = Large).
    pub gui_scale: i32,
    /// Vertical field of view in degrees (`70.0` = Normal, `110.0` = Quake Pro).
    pub fov: f32,
    /// Whether optional PvP HUD overlays are enabled (defaults to `false` for vanilla look).
    pub pvp_overlays: bool,
}

impl Default for LaunchProfile {
    fn default() -> Self {
        Self {
            name: "Muninn".to_owned(),
            username: "ValkyriaDev".to_owned(),
            server_address: None,
            client_jar: PathBuf::from("client.zip"),
            game_dir: PathBuf::from(".valkyria"),
            gui_scale: 0,
            fov: 70.0,
            pvp_overlays: false,
        }
    }
}

impl LaunchProfile {
    /// Creates a profile seeded from a [`DetectedInstall`], automatically importing
    /// `gui_scale` and `fov` from the installation's `options.txt` if present.
    pub fn from_install(
        name: impl Into<String>,
        username: impl Into<String>,
        install: &DetectedInstall,
    ) -> Self {
        let mut profile = Self {
            name: name.into(),
            username: username.into(),
            client_jar: install.client_jar.clone(),
            game_dir: install
                .options_txt
                .as_ref()
                .and_then(|p| p.parent())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from(".valkyria")),
            ..Self::default()
        };

        if let Ok(Some(opts)) = load_options_from_install(install) {
            profile.gui_scale = i32::from(opts.gui_scale);
            profile.fov = opts.fov_degrees();
        }

        profile
    }

    /// Produces the exact CLI argument list accepted by `valkyria-muninn`:
    /// `--client-jar <path> --user <username>` and, if `server_address` is set
    /// and non-empty, `--connect <host:port>`.
    pub fn to_client_args(&self) -> Vec<String> {
        let mut args = vec![
            "--client-jar".to_owned(),
            self.client_jar.to_string_lossy().into_owned(),
            "--user".to_owned(),
            self.username.clone(),
        ];

        if let Some(addr) = self
            .server_address
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push("--connect".to_owned());
            args.push(addr.to_owned());
        }

        args
    }

    /// Builds an offline [`AccountSession`] matching vanilla 1.8.9 UUID v3 rules.
    pub fn offline_session(&self) -> AccountSession {
        AccountSession::offline(&self.username)
    }

    /// Builds a [`ValkyriaConfig`] reflecting this profile's overlay preferences.
    pub fn to_valkyria_config(&self) -> ValkyriaConfig {
        let mut cfg = ValkyriaConfig::default();
        cfg.graphics.pvp_overlays_enabled = self.pvp_overlays;
        cfg
    }

    /// Applies this profile's `gui_scale` and `fov` onto a [`VanillaOptions`] instance.
    pub fn apply_to_vanilla_options(&self, options: &mut VanillaOptions) {
        options.gui_scale = self.gui_scale.clamp(0, 3) as u8;
        options.set_fov_degrees(self.fov);
    }
}

/// Loads a list of [`LaunchProfile`] entries from a JSON file on disk.
#[cfg(test)]
fn load_profiles(path: impl AsRef<Path>) -> Result<Vec<LaunchProfile>, LauncherError> {
    let path = path.as_ref();
    let content = fs::read_to_string(path).map_err(|source| LauncherError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let profiles = serde_json::from_str(&content)?;
    Ok(profiles)
}

/// Saves a slice of [`LaunchProfile`] entries to a pretty-printed JSON file on disk,
/// creating parent directories if needed.
#[cfg(test)]
fn save_profiles(
    path: impl AsRef<Path>,
    profiles: &[LaunchProfile],
) -> Result<(), LauncherError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| LauncherError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    }

    let json = serde_json::to_string_pretty(profiles)?;
    fs::write(path, json).map_err(|source| LauncherError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    #[test]
    fn to_client_args_with_and_without_server() {
        let mut profile = LaunchProfile {
            name: "Local PvP".to_owned(),
            username: "Steve".to_owned(),
            server_address: Some("127.0.0.1:25565".to_owned()),
            client_jar: PathBuf::from("C:/mc/1.8.9.jar"),
            game_dir: PathBuf::from("C:/mc"),
            gui_scale: 2,
            fov: 90.0,
            pvp_overlays: true,
        };

        assert_eq!(
            profile.to_client_args(),
            vec![
                "--client-jar",
                "C:/mc/1.8.9.jar",
                "--user",
                "Steve",
                "--connect",
                "127.0.0.1:25565",
            ]
        );

        profile.server_address = None;
        assert_eq!(
            profile.to_client_args(),
            vec!["--client-jar", "C:/mc/1.8.9.jar", "--user", "Steve"]
        );

        // Whitespace-only server address should not emit `--connect`.
        profile.server_address = Some("   ".to_owned());
        assert_eq!(
            profile.to_client_args(),
            vec!["--client-jar", "C:/mc/1.8.9.jar", "--user", "Steve"]
        );
    }

    #[test]
    fn save_and_load_profiles_roundtrip() {
        let temp_path = env::temp_dir()
            .join(format!("valkyria_launcher_profiles_{}", std::process::id()))
            .join("profiles.json");
        let _ = fs::remove_dir_all(temp_path.parent().unwrap());

        let profiles = vec![
            LaunchProfile::default(),
            LaunchProfile {
                name: "Hypixel 1.8.9".to_owned(),
                username: "Notch".to_owned(),
                server_address: Some("mc.hypixel.net:25565".to_owned()),
                client_jar: PathBuf::from("client.zip"),
                game_dir: PathBuf::from(".valkyria/hypixel"),
                gui_scale: 3,
                fov: 95.0,
                pvp_overlays: true,
            },
        ];

        save_profiles(&temp_path, &profiles).expect("save profiles");
        let loaded = load_profiles(&temp_path).expect("load profiles");
        assert_eq!(loaded, profiles);

        // Verify auth & settings integration helpers
        let session = loaded[1].offline_session();
        assert_eq!(session.username, "Notch");
        assert_eq!(session.uuid, "b50ad385-829d-3141-a216-7e7d7539ba7f");

        let mut opts = VanillaOptions::default();
        loaded[1].apply_to_vanilla_options(&mut opts);
        assert_eq!(opts.gui_scale, 3);
        assert!((opts.fov_degrees() - 95.0).abs() < 1e-4);

        let cfg = loaded[1].to_valkyria_config();
        assert!(cfg.graphics.pvp_overlays_enabled);

        let _ = fs::remove_dir_all(temp_path.parent().unwrap());
    }

    #[test]
    fn from_install_imports_vanilla_options_txt() {
        let temp_dir = env::temp_dir().join(format!(
            "valkyria_launcher_profile_opts_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        let options_path = temp_dir.join("options.txt");
        fs::write(&options_path, "fov:0.5\nguiScale:2\n").unwrap();

        let install = DetectedInstall {
            source: crate::discovery::InstallSource::OfficialLauncher,
            client_jar: PathBuf::from("C:/mc/versions/1.8.9/1.8.9.jar"),
            assets_dir: None,
            options_txt: Some(options_path),
            sha1_verified: true,
        };

        let profile = LaunchProfile::from_install("Imported", "Alex", &install);
        assert_eq!(profile.name, "Imported");
        assert_eq!(profile.username, "Alex");
        assert_eq!(profile.client_jar, install.client_jar);
        assert_eq!(profile.game_dir, temp_dir);
        assert_eq!(profile.gui_scale, 2);
        assert!((profile.fov - 90.0).abs() < 1e-4);
        assert!(!profile.pvp_overlays);

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
