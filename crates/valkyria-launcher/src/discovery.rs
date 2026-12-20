//! Automatic discovery and SHA-1 verification of Minecraft 1.8.9 installations.
//!
//! Searches the local workspace (`./client.zip`), the official Minecraft launcher,
//! PrismLauncher, MultiMC, Feather Client, Lunar Client, and caller-supplied extra
//! directories. Every candidate jar is inspected with [`VanillaAssets::inspect`] to
//! verify the official Mojang 1.8.9 client SHA-1.

use std::collections::HashSet;
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(test)]
use valkyria_assets::JarSummary;
use valkyria_assets::VanillaAssets;
use valkyria_settings::VanillaOptions;
use serde::{Deserialize, Serialize};

use crate::LauncherError;

/// Origin launcher or cache where a Minecraft 1.8.9 client jar was located.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallSource {
    /// Local Project Valkyria workspace (`./client.zip` or `./1.8.9.jar`).
    LocalWorkspace,
    /// Official Mojang / Microsoft Minecraft Launcher (`.minecraft`).
    OfficialLauncher,
    /// PrismLauncher installation or library cache.
    PrismLauncher,
    /// MultiMC installation or library cache.
    MultiMc,
    /// Feather Client installation or version cache.
    FeatherClient,
    /// Lunar Client offline/version cache.
    LunarClient,
    /// User-supplied directory or jar path passed via `extra_dirs`.
    CustomDir,
}

impl InstallSource {
    /// Human-readable display label for launcher UIs.
    pub const fn label(self) -> &'static str {
        match self {
            Self::LocalWorkspace => "Local Workspace",
            Self::OfficialLauncher => "Official Minecraft Launcher",
            Self::PrismLauncher => "PrismLauncher",
            Self::MultiMc => "MultiMC",
            Self::FeatherClient => "Feather Client",
            Self::LunarClient => "Lunar Client",
            Self::CustomDir => "Custom Directory",
        }
    }

    const fn priority(self) -> u8 {
        match self {
            Self::LocalWorkspace => 0,
            Self::OfficialLauncher => 1,
            Self::PrismLauncher => 2,
            Self::MultiMc => 3,
            Self::LunarClient => 4,
            Self::FeatherClient => 5,
            Self::CustomDir => 6,
        }
    }
}

impl fmt::Display for InstallSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// A discovered Minecraft 1.8.9 client installation on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedInstall {
    /// Which launcher or location produced this installation.
    pub source: InstallSource,
    /// Path to the `1.8.9.jar` (or `client.zip`) archive.
    pub client_jar: PathBuf,
    /// Optional path to the accompanying `assets` directory (sounds, indexes, objects).
    pub assets_dir: Option<PathBuf>,
    /// Optional path to the accompanying vanilla `options.txt`.
    pub options_txt: Option<PathBuf>,
    /// `true` if the jar's SHA-1 matches [`valkyria_assets::VANILLA_189_CLIENT_SHA1`].
    pub sha1_verified: bool,
}

/// Inspects a single Minecraft 1.8.9 client jar via [`VanillaAssets::inspect`].
#[cfg(test)]
fn inspect_client_jar(path: impl AsRef<Path>) -> Result<JarSummary, LauncherError> {
    Ok(VanillaAssets::inspect(path)?)
}

/// Loads vanilla 1.8.9 `options.txt` from a [`DetectedInstall`], if one was found.
pub(crate) fn load_options_from_install(
    install: &DetectedInstall,
) -> Result<Option<VanillaOptions>, LauncherError> {
    match &install.options_txt {
        Some(path) if path.is_file() => Ok(Some(VanillaOptions::load_file(path)?)),
        _ => Ok(None),
    }
}

/// Discovers Minecraft 1.8.9 installations across the local workspace, official
/// Minecraft launcher, PrismLauncher, MultiMC, Feather Client, Lunar Client, and
/// any `extra_dirs` provided by the caller.
///
/// Results are deduplicated by canonical jar path and ordered with SHA-1-verified
/// vanilla 1.8.9 jars first, then by source priority.
pub fn discover_189_installs(extra_dirs: &[PathBuf]) -> Vec<DetectedInstall> {
    let mut candidates: Vec<Candidate> = Vec::new();

    collect_local_workspace_candidates(&mut candidates);
    collect_extra_dir_candidates(extra_dirs, &mut candidates);
    collect_official_launcher_candidates(&mut candidates);
    collect_prism_launcher_candidates(&mut candidates);
    collect_multimc_candidates(&mut candidates);
    collect_feather_candidates(&mut candidates);
    collect_lunar_candidates(&mut candidates);

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut installs: Vec<DetectedInstall> = Vec::new();

    for candidate in candidates {
        if !candidate.client_jar.is_file() {
            continue;
        }
        let dedup_key = fs::canonicalize(&candidate.client_jar)
            .unwrap_or_else(|_| candidate.client_jar.clone());
        if !seen.insert(dedup_key) {
            continue;
        }

        if let Some(detected) = verify_candidate(candidate) {
            installs.push(detected);
        }
    }

    installs.sort_by_key(|inst| (!inst.sha1_verified, inst.source.priority()));
    installs
}

struct Candidate {
    source: InstallSource,
    client_jar: PathBuf,
    assets_dir: Option<PathBuf>,
    options_txt: Option<PathBuf>,
}

fn verify_candidate(candidate: Candidate) -> Option<DetectedInstall> {
    let summary = VanillaAssets::inspect(&candidate.client_jar).ok()?;
    let looks_like_mc_jar = summary.matches_vanilla_189
        || summary.block_textures > 0
        || summary.blockstates > 0
        || summary.block_models > 0;
    if !looks_like_mc_jar {
        return None;
    }

    let assets_dir = candidate.assets_dir.filter(|p| p.is_dir());
    let options_txt = candidate.options_txt.filter(|p| p.is_file());

    Some(DetectedInstall {
        source: candidate.source,
        client_jar: candidate.client_jar,
        assets_dir,
        options_txt,
        sha1_verified: summary.matches_vanilla_189,
    })
}

fn collect_local_workspace_candidates(out: &mut Vec<Candidate>) {
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let local_assets = existing_dir(cwd.join("assets"));
    let local_options = existing_file(cwd.join("options.txt"));

    for rel in [
        "client.zip",
        "1.8.9.jar",
        "versions/1.8.9/1.8.9.jar",
        ".minecraft/versions/1.8.9/1.8.9.jar",
    ] {
        let jar = cwd.join(rel);
        let root_for_meta = infer_minecraft_root(&jar).unwrap_or(&cwd);
        let assets_dir =
            existing_dir(root_for_meta.join("assets")).or_else(|| local_assets.clone());
        let options_txt =
            existing_file(root_for_meta.join("options.txt")).or_else(|| local_options.clone());

        out.push(Candidate {
            source: InstallSource::LocalWorkspace,
            client_jar: jar,
            assets_dir,
            options_txt,
        });
    }
}

fn collect_extra_dir_candidates(extra_dirs: &[PathBuf], out: &mut Vec<Candidate>) {
    for path in extra_dirs {
        if path.is_file() {
            let parent = path.parent().unwrap_or_else(|| Path::new("."));
            let mc_root = infer_minecraft_root(path).unwrap_or(parent);
            out.push(Candidate {
                source: InstallSource::CustomDir,
                client_jar: path.clone(),
                assets_dir: existing_dir(mc_root.join("assets"))
                    .or_else(|| existing_dir(parent.join("assets"))),
                options_txt: existing_file(mc_root.join("options.txt"))
                    .or_else(|| existing_file(parent.join("options.txt"))),
            });
            continue;
        }

        if !path.is_dir() {
            continue;
        }

        let rel_candidates = [
            "client.zip",
            "1.8.9.jar",
            "minecraft-1.8.9-client.jar",
            "versions/1.8.9/1.8.9.jar",
            "libraries/com/mojang/minecraft/1.8.9/minecraft-1.8.9-client.jar",
            ".minecraft/versions/1.8.9/1.8.9.jar",
        ];

        for rel in rel_candidates {
            let jar = path.join(rel);
            let mc_root = infer_minecraft_root(&jar).unwrap_or(path.as_path());
            let assets_dir = existing_dir(mc_root.join("assets"))
                .or_else(|| existing_dir(path.join("assets")));
            let options_txt = existing_file(mc_root.join("options.txt"))
                .or_else(|| existing_file(path.join("options.txt")));

            out.push(Candidate {
                source: InstallSource::CustomDir,
                client_jar: jar,
                assets_dir,
                options_txt,
            });
        }
    }
}

fn collect_official_launcher_candidates(out: &mut Vec<Candidate>) {
    for root in official_minecraft_roots() {
        out.push(Candidate {
            source: InstallSource::OfficialLauncher,
            client_jar: root.join("versions").join("1.8.9").join("1.8.9.jar"),
            assets_dir: existing_dir(root.join("assets")),
            options_txt: existing_file(root.join("options.txt")),
        });
    }
}

fn collect_prism_launcher_candidates(out: &mut Vec<Candidate>) {
    let mut roots = Vec::new();
    if let Some(appdata) = env_path("APPDATA") {
        roots.push(appdata.join("PrismLauncher"));
    }
    if let Some(xdg_data) = env_path("XDG_DATA_HOME") {
        roots.push(xdg_data.join("PrismLauncher"));
    }
    if let Some(home) = home_dir() {
        roots.push(home.join(".local/share/PrismLauncher"));
        roots.push(home.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher"));
        roots.push(home.join("Library/Application Support/PrismLauncher"));
    }

    for root in roots {
        let assets = existing_dir(root.join("assets"));
        let options = find_instance_options(&root.join("instances"));

        for jar in [
            root.join("libraries/com/mojang/minecraft/1.8.9/minecraft-1.8.9-client.jar"),
            root.join("versions/1.8.9/1.8.9.jar"),
        ] {
            out.push(Candidate {
                source: InstallSource::PrismLauncher,
                client_jar: jar,
                assets_dir: assets.clone(),
                options_txt: options.clone(),
            });
        }
    }
}

fn collect_multimc_candidates(out: &mut Vec<Candidate>) {
    let mut roots = Vec::new();
    if let Some(appdata) = env_path("APPDATA") {
        roots.push(appdata.join("MultiMC"));
    }
    if let Some(local_appdata) = env_path("LOCALAPPDATA") {
        roots.push(local_appdata.join("MultiMC"));
    }
    if let Some(xdg_data) = env_path("XDG_DATA_HOME") {
        roots.push(xdg_data.join("MultiMC"));
    }
    if let Some(home) = home_dir() {
        roots.push(home.join(".local/share/MultiMC"));
        roots.push(home.join("Library/Application Support/MultiMC"));
    }

    for root in roots {
        let assets = existing_dir(root.join("assets"));
        let options = find_instance_options(&root.join("instances"));

        for jar in [
            root.join("libraries/com/mojang/minecraft/1.8.9/minecraft-1.8.9-client.jar"),
            root.join("versions/1.8.9/1.8.9.jar"),
        ] {
            out.push(Candidate {
                source: InstallSource::MultiMc,
                client_jar: jar,
                assets_dir: assets.clone(),
                options_txt: options.clone(),
            });
        }
    }
}

fn collect_feather_candidates(out: &mut Vec<Candidate>) {
    let mut roots = Vec::new();
    if let Some(appdata) = env_path("APPDATA") {
        roots.push(appdata.join(".feather"));
        roots.push(appdata.join("Feather"));
    }
    if let Some(local_appdata) = env_path("LOCALAPPDATA") {
        roots.push(local_appdata.join("Feather"));
    }
    if let Some(home) = home_dir() {
        roots.push(home.join(".feather"));
        roots.push(home.join("Library/Application Support/feather"));
    }

    let official_assets = official_minecraft_roots()
        .into_iter()
        .find_map(|r| existing_dir(r.join("assets")));

    for root in roots {
        let assets = existing_dir(root.join("assets")).or_else(|| official_assets.clone());
        let options = existing_file(root.join("options.txt"));

        for jar in [
            root.join("versions/1.8.9/1.8.9.jar"),
            root.join("client/1.8.9/1.8.9.jar"),
            root.join("client/1.8.9.jar"),
            root.join("libraries/com/mojang/minecraft/1.8.9/minecraft-1.8.9-client.jar"),
        ] {
            out.push(Candidate {
                source: InstallSource::FeatherClient,
                client_jar: jar,
                assets_dir: assets.clone(),
                options_txt: options.clone(),
            });
        }
    }
}

fn collect_lunar_candidates(out: &mut Vec<Candidate>) {
    let mut roots = Vec::new();
    if let Some(home) = home_dir() {
        roots.push(home.join(".lunarclient"));
    }
    if let Some(appdata) = env_path("APPDATA") {
        roots.push(appdata.join(".lunarclient"));
    }

    let official_assets = official_minecraft_roots()
        .into_iter()
        .find_map(|r| existing_dir(r.join("assets")));

    for root in roots {
        let assets = existing_dir(root.join("assets"))
            .or_else(|| existing_dir(root.join("textures")))
            .or_else(|| official_assets.clone());
        let options = existing_file(root.join("options.txt"));

        for jar in [
            root.join("offline/multiver/1.8.9.jar"),
            root.join("offline/1.8.9/1.8.9.jar"),
            root.join("versions/1.8.9/1.8.9.jar"),
            root.join("libraries/com/mojang/minecraft/1.8.9/minecraft-1.8.9-client.jar"),
        ] {
            out.push(Candidate {
                source: InstallSource::LunarClient,
                client_jar: jar,
                assets_dir: assets.clone(),
                options_txt: options.clone(),
            });
        }
    }
}

fn official_minecraft_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(appdata) = env_path("APPDATA") {
        roots.push(appdata.join(".minecraft"));
    }
    if let Some(home) = home_dir() {
        roots.push(home.join(".minecraft"));
        roots.push(home.join("Library/Application Support/minecraft"));
    }
    roots
}

fn find_instance_options(instances_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(instances_dir).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        for rel in [".minecraft/options.txt", "minecraft/options.txt", "options.txt"] {
            let candidate = dir.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn infer_minecraft_root(jar_path: &Path) -> Option<&Path> {
    let parent = jar_path.parent()?;
    if parent.file_name().is_some_and(|n| n == "1.8.9")
        && let Some(grandparent) = parent.parent()
    {
        if grandparent.file_name().is_some_and(|n| n == "versions") {
            return grandparent.parent();
        }
        if grandparent.file_name().is_some_and(|n| n == "minecraft") {
            // libraries/com/mojang/minecraft/1.8.9/<jar>
            return grandparent
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .and_then(Path::parent);
        }
    }
    Some(parent)
}

fn env_path(var: &str) -> Option<PathBuf> {
    env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn home_dir() -> Option<PathBuf> {
    env_path("HOME").or_else(|| env_path("USERPROFILE"))
}

fn existing_dir(path: PathBuf) -> Option<PathBuf> {
    path.is_dir().then_some(path)
}

fn existing_file(path: PathBuf) -> Option<PathBuf> {
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use valkyria_assets::VANILLA_189_CLIENT_SHA1;

    #[test]
    fn discovers_and_sha1_verifies_local_client_zip() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        let workspace_dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let client_zip = workspace_dir.join("client.zip");
        assert!(
            client_zip.is_file(),
            "expected official 1.8.9 client.zip at {}",
            client_zip.display()
        );

        let summary = inspect_client_jar(&client_zip).expect("inspect client.zip");
        assert_eq!(summary.sha1, VANILLA_189_CLIENT_SHA1);
        assert!(summary.matches_vanilla_189);

        let installs = discover_189_installs(std::slice::from_ref(&workspace_dir));
        let canonical_target = fs::canonicalize(&client_zip).unwrap();

        let matched = installs
            .iter()
            .find(|inst| {
                fs::canonicalize(&inst.client_jar)
                    .map(|p| p == canonical_target)
                    .unwrap_or(false)
            })
            .expect("client.zip should be discovered");

        assert!(
            matched.sha1_verified,
            "local client.zip must pass official 1.8.9 SHA-1 verification"
        );
    }

    #[test]
    fn discovers_direct_jar_path_and_deduplicates() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        let client_zip =
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        let installs = discover_189_installs(&[client_zip.clone(), client_zip.clone()]);
        let canonical_target = fs::canonicalize(&client_zip).unwrap();

        let match_count = installs
            .iter()
            .filter(|inst| {
                fs::canonicalize(&inst.client_jar)
                    .map(|p| p == canonical_target)
                    .unwrap_or(false)
            })
            .count();

        assert_eq!(match_count, 1, "duplicate jar paths must be deduplicated");
    }

    #[test]
    fn ignores_non_jar_files_in_extra_dirs() {
        let temp_dir = env::temp_dir().join(format!(
            "valkyria_launcher_discovery_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();
        let bogus = temp_dir.join("1.8.9.jar");
        fs::write(&bogus, b"not a zip archive").unwrap();

        let installs = discover_189_installs(std::slice::from_ref(&temp_dir));
        let canonical_bogus = fs::canonicalize(&bogus).unwrap();
        assert!(
            !installs.iter().any(|inst| {
                fs::canonicalize(&inst.client_jar)
                    .map(|p| p == canonical_bogus)
                    .unwrap_or(false)
            }),
            "invalid jar file must not be returned as a detected install"
        );

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
