//! Client and renderer share the same resolved storage and resource paths.
//! The client installs these once before starting workers. Tools and tests
//! that don't configure them continue to use their workspace fixtures.
use std::path::PathBuf;
use std::sync::OnceLock;

pub fn minecraft_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) { "APPDATA" } else { "HOME" };
    let folder = if cfg!(target_os = "macos") {
        "Library/Application Support/minecraft"
    } else {
        ".minecraft"
    };
    std::env::var_os(base)
        .filter(|s| !s.is_empty())
        .map(|base| PathBuf::from(base).join(folder))
}

#[derive(Debug)]
pub struct GamePaths {
    pub root: PathBuf,
    pub jar: PathBuf,
    pub assets: PathBuf,
    pub packs: PathBuf,
    pub saves: PathBuf,
    pub screenshots: PathBuf,
    pub shaders: PathBuf,
    pub skyboxes: PathBuf,
    pub server_packs: PathBuf,
    pub servers: PathBuf,
    pub options: PathBuf,
    pub valk: PathBuf,
}

impl GamePaths {
    pub fn new(root: PathBuf) -> Self {
        Self {
            jar: root.join("versions/1.8.9/1.8.9.jar"),
            assets: root.join("assets"),
            packs: root.join("resourcepacks"),
            saves: root.join("saves"),
            screenshots: root.join("screenshots"),
            shaders: root.join("shaderpacks"),
            skyboxes: root.join("skyboxes"),
            server_packs: root.join("server-resource-packs"),
            servers: root.join("servers.dat"),
            options: root.join("options.txt"),
            valk: root.join("valk"),
            root,
        }
    }

    pub fn workspace(root: PathBuf) -> Self {
        let local = root.join(".local");
        Self {
            jar: root.join("client.zip"),
            assets: local.join("assets"),
            shaders: local.join("shaderpacks"),
            servers: local.join("servers.dat"),
            server_packs: local.join("server-resource-packs"),
            valk: local,
            ..Self::new(root)
        }
    }
}

static PATHS: OnceLock<GamePaths> = OnceLock::new();

pub fn install(paths: GamePaths) {
    PATHS
        .set(paths)
        .expect("game directories must be set once, before startup");
}

pub fn configured() -> Option<&'static GamePaths> {
    PATHS.get()
}

pub fn paths() -> &'static GamePaths {
    static WORKSPACE: OnceLock<GamePaths> = OnceLock::new();
    configured().unwrap_or_else(|| WORKSPACE.get_or_init(|| GamePaths::workspace(PathBuf::new())))
}
