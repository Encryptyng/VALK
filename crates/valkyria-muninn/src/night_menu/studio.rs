//! Hot-reloadable, external block scenes. Build a fresh world off the frame thread;
//! only the main-menu code swaps it in after the entire file has been validated.
use super::{NightMenu, Scene, atelier::Stage, valley};
use glam::{Vec3, vec3};
use valkyria_world::ClientWorld;
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc,
    time::SystemTime,
};

const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Deserialize)]
struct Document {
    version: u32,
    blocks: Vec<(i32, i32, i32, u16)>,
    #[serde(default)]
    lights: Vec<[i32; 3]>,
    #[serde(default)]
    sky: Option<String>,
    #[serde(default)]
    pitch: Option<f32>,
    #[serde(default)]
    stage: Option<Stage>,
}

pub(super) struct Built {
    pub world: ClientWorld,
    pub lights: Vec<Vec3>,
    pub sky: Scene,
    pub pitch: f32,
    pub stage: Option<Stage>,
}

/// Immutable gallery entries are independent of Studio's live, file-backed selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Exhibit {
    Harbor,
    Farm,
    Heartwood,
}

impl Exhibit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Harbor => "Harbor",
            Self::Farm => "Farm",
            Self::Heartwood => "Heartwood",
        }
    }

    pub fn parse(label: &str) -> Option<Self> {
        [Self::Harbor, Self::Farm, Self::Heartwood]
            .into_iter().find(|e| e.label() == label.trim())
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Harbor => include_bytes!("../../assets/studio/harbor.json"),
            Self::Farm => include_bytes!("../../assets/studio/farm.json"),
            Self::Heartwood => include_bytes!("../../assets/studio/heartwood.json"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Gallery(Exhibit),
    File(PathBuf),
}

impl Source {
    fn choose(explicit: Option<PathBuf>, profile: &Path, workspace: Option<&Path>) -> Self {
        if let Some(file) = explicit {
            return Self::File(file);
        }
        let local = profile.join("menu_studio.json");
        if local.try_exists().unwrap_or(true) {
            return Self::File(local);
        }
        if let Some(root) = workspace {
            let active = root.join(".local/scene-studio/active.json");
            if active.try_exists().unwrap_or(true) {
                return Self::File(active);
            }
        }
        Self::Gallery(Exhibit::Heartwood)
    }

    fn resolve() -> Self {
        let explicit = std::env::var_os("VALK_STUDIO_FILE")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        let exe = std::env::current_exe().ok();
        // Follow the project only for a binary in its own target/{release,debug} tree.
        let workspace = exe
            .as_deref()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .filter(|dir| dir.ends_with("target"))
            .and_then(Path::parent)
            .filter(|root| root.join("Cargo.toml").is_file());
        Self::choose(explicit, &crate::paths().valk, workspace)
    }

    fn load(&self) -> Result<Built, String> {
        match self {
            Self::File(file) => load(file),
            Self::Gallery(exhibit) => decode(exhibit.bytes()),
        }
    }

    fn stamp(&self) -> Stamp {
        match self {
            Self::File(file) => stamp(file),
            Self::Gallery(exhibit) => Some((exhibit.bytes().len() as u64, None)),
        }
    }

    fn label(&self) -> String {
        match self {
            Self::File(file) => file.display().to_string(),
            Self::Gallery(exhibit) => exhibit.label().to_owned(),
        }
    }
}

pub(crate) fn check_studio() -> Result<(), String> {
    let source = Source::resolve();
    let scene = source
        .load()
        .map_err(|why| format!("{}: {why}", source.label()))?;
    println!(
        "Studio OK | {} | sky {} | {} columns | cinematic {}",
        source.label(),
        scene.sky.label(),
        scene.world.chunks.len(),
        scene.stage.is_some()
    );
    Ok(())
}

fn position(x: i32, y: i32, z: i32) -> Result<(), String> {
    if !(-512..=512).contains(&x) || !(-512..=512).contains(&z) || !(0..=255).contains(&y) {
        return Err(format!("Out-of-bounds position ({x}, {y}, {z})"));
    }
    Ok(())
}

fn decode(bytes: &[u8]) -> Result<Built, String> {
    let mut doc: Document = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if doc.version != 1 {
        return Err(format!("Unsupported version {}", doc.version));
    }
    if !(1..=1_000_000).contains(&doc.blocks.len()) || doc.lights.len() > 4096 {
        return Err("Expected 1..1000000 blocks and at most 4096 lights".into());
    }
    let sky = match doc.sky.as_deref().unwrap_or("Lake") {
        "Lake" => Scene::Lake,
        "Frost" => Scene::Frost,
        "Sakura" => Scene::Sakura,
        "Dunes" => Scene::Dunes,
        other => return Err(format!("Unknown sky {other:?}")),
    };
    let pitch = doc.pitch.unwrap_or(-3.);
    if !(-35.0..=35.0).contains(&pitch) {
        return Err("Expected pitch in -35..35 degrees".into());
    }
    if let Some(stage) = &doc.stage {
        stage.validate()?;
    }
    let mut world = ClientWorld::new();
    let mut sections = HashSet::new();
    for &(x, y, z, state) in &doc.blocks {
        position(x, y, z)?;
        if !(1..=197).contains(&(state >> 4)) {
            return Err(format!("Invalid block state {state} at ({x}, {y}, {z})"));
        }
        if world.get_block(x, y, z) != 0 {
            return Err(format!("Duplicate block at ({x}, {y}, {z})"));
        }
        world.set_block(x, y, z, state);
        sections.insert((x >> 4, y >> 4, z >> 4));
        if world.chunks.len() > 512 || sections.len() > 2048 {
            return Err("Scene exceeds 512 columns or 2048 sections".into());
        }
    }
    let mut lights = Vec::with_capacity(doc.lights.len());
    for [x, y, z] in doc.lights {
        position(x, y, z)?;
        valley::bake_light(&mut world, x, y, z, 4, 15, 3);
        lights.push(vec3(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 1.08));
    }
    if let Some(stage) = &mut doc.stage {
        // Cinematic scenery is a self-contained mesh. Do not feed any part of
        // it to the resource-pack-driven terrain renderer.
        #[cfg(not(test))]
        let jar = crate::paths().jar.clone();
        #[cfg(test)]
        let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
        stage.load_base(&jar, &doc.blocks, &world)?;
        world = ClientWorld::new();
    }
    world.dirty_chunks.extend(world.chunks.keys().copied());
    Ok(Built {
        world,
        lights,
        sky,
        pitch,
        stage: doc.stage,
    })
}

fn load(file: &Path) -> Result<Built, String> {
    let input = File::open(file).map_err(|e| e.to_string())?;
    if !input.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Expected a regular file".into());
    }
    let mut bytes = Vec::new();
    input
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("File exceeds 64 MiB".into());
    }
    decode(&bytes)
}

type Stamp = Option<(u64, Option<SystemTime>)>;

fn stamp(file: &Path) -> Stamp {
    fs::metadata(file)
        .ok()
        .map(|m| (m.len(), m.modified().ok()))
}

#[derive(Default)]
pub(super) struct Watch {
    source: Option<Source>,
    pub active: Option<Exhibit>,
    follow_sources: bool,
    seen: Option<Stamp>,
    next_poll: f64,
    save_selection: bool,
    pending: Option<mpsc::Receiver<Result<Built, String>>>,
    pub sky: Option<Scene>,
    pub pitch: Option<f32>,
    pub stage: Option<Stage>,
    pub status: &'static str,
}

impl Watch {
    pub fn request(&mut self, save_selection: bool) {
        self.start(Source::resolve(), save_selection, true);
    }

    #[cfg(test)]
    pub fn requested(&self, exhibit: Exhibit) -> bool {
        self.source == Some(Source::Gallery(exhibit)) && !self.follow_sources
    }

    pub fn exhibit(&mut self, exhibit: Exhibit, save_selection: bool) {
        self.start(Source::Gallery(exhibit), save_selection, false);
    }

    fn start(&mut self, source: Source, save_selection: bool, follow: bool) {
        self.save_selection = save_selection;
        self.source = Some(source);
        self.follow_sources = follow;
        self.pending = None;
        self.seen = None;
        self.next_poll = 0.;
    }

    pub fn cancel_selection(&mut self, current: Scene) {
        if current != Scene::Studio {
            self.stop();
        }
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    fn poll(
        &mut self,
        now: f64,
        reduced: bool,
        hide_player: bool,
    ) -> Option<Result<Built, String>> {
        self.source.as_ref()?;
        if self.follow_sources && (self.pending.is_some() || now >= self.next_poll) {
            let next = Source::resolve();
            if self.source.as_ref() != Some(&next) {
                self.source = Some(next);
                self.seen = None;
                self.pending = None;
                self.next_poll = now;
            }
        }
        let source = self.source.as_ref()?;
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => Err("Background loader interrupted".into()),
            };
            self.pending = None;
            if self.seen == Some(source.stamp()) {
                return Some(result);
            }
            // Another atomic save arrived during loading. Discard the stale result.
            self.next_poll = now;
        }
        if now < self.next_poll {
            return None;
        }
        self.next_poll = now + 0.5;
        let current = source.stamp();
        if self.seen == Some(current) {
            return None;
        }
        self.seen = Some(current);
        if current.is_none() {
            return Some(Err("Scene file not found or inaccessible".into()));
        }
        let source = source.clone();
        let (tx, rx) = mpsc::channel();
        if let Err(e) = std::thread::Builder::new()
            .name("valk-studio".into())
            .spawn(move || {
                let _ = tx.send(source.load().map(|mut scene| {
                    if let Some(stage) = &mut scene.stage {
                        stage.prepare(reduced, hide_player);
                    }
                    scene
                }));
            })
        {
            return Some(Err(e.to_string()));
        }
        self.pending = Some(rx);
        self.status = "Loading Studio...";
        None
    }
}

impl NightMenu {
    pub(super) fn poll_studio(&mut self, world: &mut ClientWorld, now: f64, reduced: bool) {
        let Some(result) = self
            .studio
            .poll(now, reduced, self.panel.settings.hide_player)
        else {
            return;
        };
        match result {
            Ok(built) => {
                if let Some(source) = &self.studio.source {
                    log::info!("Studio loaded: {}", source.label());
                }
                self.studio.active = match &self.studio.source {
                    Some(Source::Gallery(which)) => Some(*which),
                    _ => None,
                };
                self.studio.status = "";
                self.studio.sky = Some(built.sky);
                self.studio.pitch = Some(built.pitch);
                self.studio.stage = built.stage;
                self.apply_scene(world, Scene::Studio, now, built.world, built.lights);
                if std::mem::take(&mut self.studio.save_selection) {
                    if let Some(exhibit) = self.studio.active {
                        Scene::save_label(exhibit.label());
                    } else {
                        self.scene.save();
                    }
                }
            }
            Err(reason) => {
                self.studio.status = if self.studio.seen == Some(None) {
                    "No Studio file"
                } else {
                    "Invalid Studio file"
                };
                if self.scene == Scene::Studio && self.studio.sky.is_none() {
                    // A persisted Studio selection has no prior title scene at startup.
                    // Keep watching so creating/fixing the file recovers automatically.
                    let (set, lights) = Scene::Castle.build();
                    self.apply_scene(world, Scene::Castle, now, set, lights);
                }
                if let Some(source) = &self.studio.source {
                    eprintln!("Studio {}: {reason}", source.label());
                }
            }
        }
    }
}

#[cfg(test)]
pub(super) fn preview() -> Built {
    let source = Source::resolve();
    source
        .load()
        .unwrap_or_else(|e| panic!("Studio {}: {e}", source.label()))
}

#[cfg(test)]
pub(super) fn preview_view(default: super::model::View) -> super::model::View {
    let Ok(input) = std::env::var("VALK_STUDIO_CAMERA") else {
        return default;
    };
    let [x, y, z, yaw, pitch]: [f32; 5] =
        serde_json::from_str(&input).expect("Expected [x, y, z, yaw, pitch]");
    assert!([x, y, z, yaw, pitch].iter().all(|v| v.is_finite()));
    assert!((-89.0..=89.0).contains(&pitch));
    super::model::View {
        eye: vec3(x, y, z),
        yaw,
        pitch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn gallery_entries_decode_and_do_not_watch_profile_files() {
        let mut watch=Watch::default();
        for entry in [Exhibit::Farm, Exhibit::Heartwood, Exhibit::Harbor] {
            watch.exhibit(entry, false);
            let scene=watch.source.as_ref().unwrap().load().unwrap();
            assert!(scene.stage.is_some() || !scene.world.chunks.is_empty());
            assert!(!watch.follow_sources);
        }
    }

    const VALID: &[u8] = br#"{"version":1,"sky":"Dunes","pitch":-8.5,"blocks":[[10,64,10,32],[-1,0,1,16],[2,255,1,3167]],"lights":[[-1,0,1],[2,255,1]]}"#;

    #[test]
    fn studio_respects_explicit_profile_project_and_embedded_priority() {
        let temp = std::env::temp_dir().join(format!(
            "valk-studio-sources-{}-{}",
            std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let profile=temp.join("profile/valk");
        let project_file=temp.join(".local/scene-studio/active.json");
        let personal=profile.join("menu_studio.json");
        let select=||Source::choose(None,&profile,Some(&temp));
        assert_eq!(select(),Source::Gallery(Exhibit::Heartwood));
        let built=select().load().unwrap();
        assert_eq!(built.sky,Scene::Frost);
        assert!(!built.world.chunks.is_empty());
        fs::create_dir_all(project_file.parent().unwrap()).unwrap();
        fs::write(&project_file,VALID).unwrap();
        assert_eq!(select(),Source::File(project_file.clone()));
        assert_eq!(select().load().unwrap().sky,Scene::Dunes);
        assert_eq!(Source::choose(None,&profile,None),Source::Gallery(Exhibit::Heartwood));
        fs::create_dir_all(&profile).unwrap();
        fs::write(&personal,b"invalid").unwrap();
        assert_eq!(select(),Source::File(personal.clone()));
        assert!(select().load().is_err());
        let explicit=temp.join("separate.json");
        let chosen=Source::choose(Some(explicit.clone()),&profile,Some(&temp));
        assert_eq!(chosen,Source::File(explicit));
        assert!(chosen.load().is_err());
        fs::remove_dir_all(&temp).unwrap();
    }

    #[test]
    fn studio_bootstraps_without_an_external_file() {
        let mut menu=NightMenu::default();
        let mut world=ClientWorld::new();
        menu.studio.source=Some(Source::Gallery(Exhibit::Heartwood));
        let start=Instant::now();
        loop {
            menu.poll_studio(&mut world,0.5,true);
            if menu.studio.pending.is_none(){break;}
            assert!(start.elapsed()<Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(menu.scene,Scene::Studio);
        assert_eq!(menu.studio.active,Some(Exhibit::Heartwood));
        assert_eq!(menu.studio.status,"");
        menu.leave(&mut world);
        assert!(menu.studio.source.is_none());
    }

    #[test]
    fn studio_loads_season_and_lights_near_height_limits() {
        let data = decode(VALID).unwrap();
        assert_eq!(Scene::parse("Studio"), Scene::Studio);
        assert_eq!(data.sky, Scene::Dunes);
        assert_eq!(data.pitch, -8.5);
        assert_eq!(data.world.get_block(10, 64, 10), 32);
        assert_eq!(data.world.get_block(2, 255, 1), 3167);
        assert_eq!(data.lights.len(), 2);
        assert_eq!(data.world.chunks.len(), data.world.dirty_chunks.len());
        let default = decode(br#"{"version":1,"blocks":[[10,64,10,32]]}"#).unwrap();
        assert_eq!(default.sky, Scene::Lake);
        assert_eq!(default.pitch, -3.);
    }

    #[test]
    fn studio_rejects_bad_coordinates_states_and_duplicate_blocks() {
        for source in [
            r#"{"version":1,"blocks":[]}"#,
            r#"{"version":2,"blocks":[[1,2,3,16]]}"#,
            r#"{"version":1,"blocks":[[1,2,3,16]],"pitch":120}"#,
            r#"{"version":1,"blocks":[[1,2,3,16]],"sky":"Castle"}"#,
            r#"{"version":1,"blocks":[[1,2,3,16],[1,2,3,32]]}"#,
            r#"{"version":1,"blocks":[[1,2,3,0]]}"#,
            r#"{"version":1,"blocks":[[1,2,3,3168]]}"#,
            r#"{"version":1,"blocks":[[-513,0,0,16]]}"#,
            r#"{"version":1,"blocks":[[0,256,0,16]]}"#,
            r#"{"version":1,"blocks":[[1,2,3,16]],"lights":[[1,-1,0]]}"#,
        ] {
            assert!(decode(source.as_bytes()).is_err(), "{source}");
        }
    }

    #[test]
    fn studio_missing_on_entry_uses_castle_and_stop_cancels_pending_reload() {
        let mut menu = NightMenu::default();
        let mut world = ClientWorld::new();
        menu.apply_scene(
            &mut world,
            Scene::Studio,
            0.,
            ClientWorld::new(),
            Vec::new(),
        );
        menu.studio.source = Some(Source::File(
            std::env::temp_dir().join(format!("valk-studio-missing-{}.json", std::process::id())),
        ));
        menu.poll_studio(&mut world, 1., false);
        assert_eq!(menu.scene, Scene::Castle);
        assert_eq!(world.get_block(10, 64, 10) >> 4, 98);
        assert!(menu.studio.source.is_some());
        // A worker finishing after the user chose another scene must have no effect.
        let (tx, rx) = mpsc::channel();
        menu.studio.pending = Some(rx);
        menu.install_scene(&mut world, Scene::Picture, 2.);
        assert!(tx.send(decode(VALID)).is_err());
        menu.poll_studio(&mut world, 3., false);
        assert_eq!(menu.scene, Scene::Picture);
        assert!(world.chunks.is_empty());
    }

    #[test]
    fn studio_hot_reload_preserves_good_frame_and_restores_game() {
        let file = std::env::temp_dir().join(format!(
            "valk-studio-{}-{}.json",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut menu = NightMenu::default();
        let mut world = ClientWorld::new();
        world.set_block(0, 64, 0, 64);
        menu.apply_scene(
            &mut world,
            Scene::Studio,
            0.,
            ClientWorld::new(),
            Vec::new(),
        );
        menu.studio.source = Some(Source::File(file.clone()));

        fn reload(menu: &mut NightMenu, world: &mut ClientWorld, now: f64) {
            menu.poll_studio(world, now, false);
            let start = Instant::now();
            while menu.studio.pending.is_some() {
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(2));
                menu.poll_studio(world, now, false);
            }
        }

        fs::write(&file, VALID).unwrap();
        reload(&mut menu, &mut world, 1.);
        assert_eq!(world.get_block(10, 64, 10), 32);
        assert_eq!(menu.studio.pitch, Some(-8.5));
        assert_eq!(menu.studio.sky, Some(Scene::Dunes));
        let revision = world.content_version;
        reload(&mut menu, &mut world, 2.);
        assert_eq!(world.content_version, revision);
        fs::write(&file, b"{").unwrap();
        reload(&mut menu, &mut world, 3.);
        assert_eq!(world.content_version, revision);
        assert_eq!(menu.scene, Scene::Studio);
        assert_eq!(menu.lights.len(), 2);
        assert_eq!(menu.studio.status, "Invalid Studio file");
        fs::remove_file(&file).unwrap();
        reload(&mut menu, &mut world, 4.);
        assert_eq!(world.content_version, revision);
        assert_eq!(menu.studio.status, "No Studio file");
        fs::write(&file, br#"{"version":1,"blocks":[[10,64,10,48]]}"#).unwrap();
        reload(&mut menu, &mut world, 5.);
        assert_eq!(world.get_block(10, 64, 10), 48);
        assert_eq!(menu.studio.status, "");
        assert!(menu.lights.is_empty());
        menu.leave(&mut world);
        assert!(menu.studio.source.is_none());
        assert_eq!(world.get_block(0, 64, 0), 64);
        assert_eq!(world.get_block(10, 64, 10), 0);
        fs::remove_file(file).unwrap();
    }
}
