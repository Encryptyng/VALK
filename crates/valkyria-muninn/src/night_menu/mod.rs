//! In-memory title world using the normal terrain, sky and entity passes.
mod appearance;
mod atelier;
mod castle;
mod cathedral;
mod mist;
mod model;
mod seasons;
mod skin;
mod studio;
pub(crate) use studio::check_studio;
mod valley;
mod vanilla;
mod nightfall;
mod lighting;

use crate::app_controller::{ValkyriaAppController, effective_main_menu_splash};
use valkyria_assets::skins::SkinCache;
use valkyria_render::{FrameExtras, FrameInput, LightmapParams};
use valkyria_ui::menus::{MainMenuMotion, build_animated_main_menu};
use valkyria_ui::{ScaledResolution, ScreenTexture};
use valkyria_world::ClientWorld;

impl NightMenu {
    pub(crate) fn cinematic(&self) -> bool {
        self.scene == Scene::Studio && self.studio.stage.is_some()
    }
    // A seated player belongs to the background. Keep the saved title UI,
    // settings and hit tests on the same path as the other player scenes.
    pub(crate) fn uses_cinema_menu(&self) -> bool {
        self.cinematic() && self.studio.stage.as_ref().is_some_and(|s| !s.has_player())
    }
    pub(super) fn settings_hovered(&self, res: ScaledResolution, cursor: [f32; 2]) -> bool {
        if self.uses_cinema_menu() && !self.panel.open {
            valkyria_ui::menus::cinema_settings_at(res, cursor)
        } else {
            Scene::hovered(res, cursor)
        }
    }
    pub(crate) fn lightmap(&self) -> LightmapParams {
        if self.panel.settings.night && !self.cinematic() {
            return LightmapParams { sun_brightness: 0.27, gamma_setting: 0.32, ..Default::default() };
        }
        let (sun_brightness, gamma_setting) = match self.studio.sky.unwrap_or(self.scene) {
            Scene::Castle | Scene::Picture => (0.92, 0.22),
            Scene::Cathedral => (0.73, 0.30),
            Scene::Lake | Scene::Studio => (0.52, 0.48),
            Scene::Sakura => (0.93, 0.48),
            Scene::Frost => (0.31, 0.34),
            Scene::Dunes => (0.84, 0.42),
        };
        LightmapParams {
            sun_brightness,
            gamma_setting,
            ..Default::default()
        }
    }
}
/// Prepacked 768x432 scene stills, shared by title and live game overlays.
pub(crate) fn native_backdrop(index: usize) -> (u64, u32, u32, Vec<u8>) {
    const IMAGES: [&[u8; 768 * 432 * 4]; 4] = [
        include_bytes!("../../assets/native/0.rgba"),
        include_bytes!("../../assets/native/1.rgba"),
        include_bytes!("../../assets/native/2.rgba"),
        include_bytes!("../../assets/native/3.rgba"),
    ];
    (valkyria_ui::overlay_ui::NATIVE_SCENES[index], 768, 432, IMAGES[index].to_vec())
}
pub(crate) const PROFILE_ICON: u64 = u64::from_be_bytes(*b"valkHead");
const PLAYER: u64 = u64::from_be_bytes(*b"nightAV1");
type Uploads = Vec<(u64, Vec<u8>)>;

#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
enum Scene {
    #[default]
    Castle,
    Cathedral,
    Lake,
    Sakura,
    Frost,
    Dunes,
    Picture,
    Studio,
}
impl Scene {
    const FILE: &'static str = "menu_scene.txt";
    const ALL: [Self; 8] = [Self::Castle, Self::Cathedral, Self::Lake, Self::Sakura, Self::Frost, Self::Dunes, Self::Picture, Self::Studio];
    fn parse(name: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.label() == name.trim()).unwrap_or_default()
    }
    fn label(self) -> &'static str {
        match self {
            Self::Castle => "Castle",
            Self::Cathedral => "Cologne",
            Self::Lake => "Lake",
            Self::Sakura => "Sakura",
            Self::Frost => "Frost",
            Self::Dunes => "Dunes",
            Self::Picture => "PNG",
            Self::Studio => "Studio",
        }
    }
    fn build(self) -> (ClientWorld, Vec<glam::Vec3>) {
        match self {
            Self::Castle => castle::Castle::build(),
            Self::Cathedral => cathedral::build(),
            Self::Lake => seasons::lake::build(),
            Self::Sakura => seasons::sakura::build(),
            Self::Frost => seasons::frost::build(),
            Self::Dunes => seasons::dunes::build(),
            // Both file-backed scenes load asynchronously.
            Self::Picture | Self::Studio => (ClientWorld::new(), Vec::new()),
        }
    }
    fn load() -> (Self, Option<studio::Exhibit>) {
        let label = std::fs::read_to_string(crate::paths().valk.join(Self::FILE))
            .unwrap_or_else(|_| std::env::var("VALK_MENU_BACKGROUND").unwrap_or_else(|_|"Frost".into()));
        if matches!(label.trim(), "Nightfall" | "Atelier") {
            return (Self::Lake, None);
        }
        match studio::Exhibit::parse(&label) {
            Some(exhibit) => (Self::Studio, Some(exhibit)),
            None => (Self::parse(&label), None),
        }
    }
    fn save(self) {
        Self::save_label(self.label());
    }
    fn save_label(label: &str) {
        if let Err(err) = std::fs::create_dir_all(&crate::paths().valk).and_then(|_| std::fs::write(crate::paths().valk.join(Self::FILE), label)) {
            eprintln!("Could not save menu scene: {err}");
        }
    }
    fn hovered(res: ScaledResolution, cursor: [f32; 2]) -> bool {
        let [x, y] = cursor.map(|v| v / res.scale_factor.max(1) as f32);
        (7.0..81.).contains(&x) && (7.0..25.).contains(&y)
    }
}

#[derive(Default)]
pub(crate) struct NightMenu {
    since: Option<f64>,
    scene: Scene,
    lights: Vec<glam::Vec3>,
    previous: Option<ClientWorld>,
    skin: Option<SkinCache>,
    slim: bool,
    look: [f32; 2],
    last: f64,
    last_skin: Option<(Vec<u8>, bool)>,
    // The title can show a local override or guest while the account skin loads.
    active_skin: Option<Vec<u8>>,
    wave_started: f32,
    motion: MainMenuMotion,
    skip_glass_blur: bool,
    scene_hover: f32,
    reduce_motion: bool,
    panel: appearance::Panel,
    studio: studio::Watch,
    accent: [f32; 4],
}
impl NightMenu {
    pub fn remember_player(&mut self, uuid: &str, cache: &SkinCache) {
        let Some(id) = valkyria_auth::strip_uuid_dashes(uuid)
            .ok()
            .and_then(|s| u128::from_str_radix(&s, 16).ok())
        else {
            return;
        };
        if let Some(skin) = cache.get(id.to_be_bytes()).filter(|s| s.skin_rgba.len() == 64 * 64 * 4) {
            self.last_skin = Some((skin.skin_rgba.clone(), skin.is_slim_alex));
        }
    }
    fn swap_world(world: &mut ClientWorld, mut incoming: ClientWorld) -> ClientWorld {
        incoming.unloaded_chunks.append(&mut world.unloaded_chunks);
        incoming.unloaded_chunks.extend(world.chunks.keys().copied());
        incoming.dirty_chunks.extend(incoming.chunks.keys().copied());
        incoming.content_version = world.content_version;
        incoming.bump_content_version();
        std::mem::replace(world, incoming)
    }
    pub fn leave(&mut self, world: &mut ClientWorld) {
        self.since = None;
        self.active_skin = None;
        self.studio.stop();
        self.panel.open = false;
        self.motion = MainMenuMotion::default();
        self.scene_hover = 0.;
        if let Some(previous) = self.previous.take() {
            Self::swap_world(world, previous);
        }
    }
    /// The renderer clears the keyed skin cache before drawing the reload
    /// frame. Both the avatar and the procedural light mask use that cache.
    /// Keep a newer skin already queued by the asynchronous loader.
    pub(crate) fn prepare_pack_reload(&self, frame: &mut FrameExtras) {
        if frame.reload_resource_packs.is_none() || self.since.is_none() {
            return;
        }
        let uploads = &mut frame.keyed_skin_uploads;
        if !uploads.iter().any(|(key, _)| *key == valley::GLOW) {
            uploads.push((valley::GLOW, valley::glow_texture()));
        }
        if let Some(skin) = &self.active_skin
            && !uploads.iter().any(|(key, _)| *key == PLAYER)
        {
            uploads.push((PLAYER, skin.clone()));
        }
    }

    fn install_scene(&mut self, world: &mut ClientWorld, scene: Scene, now: f64) {
        if scene == Scene::Studio {
            self.studio.request(self.since.is_some());
            if self.since.is_some() {
                // A failed new selection must not evict the existing title world.
                return;
            }
        } else {
            self.studio.stop();
        }
        let (set, lights) = scene.build();
        self.apply_scene(world, scene, now, set, lights);
    }
    fn apply_scene(
        &mut self,
        world: &mut ClientWorld,
        scene: Scene,
        now: f64,
        set: ClientWorld,
        lights: Vec<glam::Vec3>,
    ) {
        let outgoing = Self::swap_world(world, set);
        // Keep only the pre-menu world across consecutive background switches.
        if self.previous.is_none() {
            self.previous = Some(outgoing);
        }
        self.lights = lights;
        self.scene = scene;
        self.since = Some(now);
        self.wave_started = 0.;
        self.last = now;
    }
    fn enter(&mut self, world: &mut ClientWorld, now: f64, uuid: &str, online: bool, uploads: &mut Uploads) {
        let (selected, exhibit) = Scene::load();
        if selected == Scene::Picture && self.panel.photo.is_none() {
            self.begin_photo(false);
        }
        if let Some(exhibit) = exhibit {
            self.panel.design = false;
            self.studio.exhibit(exhibit, false);
            self.apply_scene(world, Scene::Studio, now, ClientWorld::new(), Vec::new());
        } else {
            self.install_scene(world, selected, now);
        }
        let custom = std::fs::read(std::env::var_os("VALK_STUDIO_SKIN").map(std::path::PathBuf::from)
            .unwrap_or_else(|| crate::paths().valk.join("menu_skin.png")))
            .ok()
            .and_then(|bytes| skin::local(&bytes));
        self.skin = None;
        let (rgba, slim) = custom.or_else(|| self.last_skin.clone()).unwrap_or_else(|| {
            let mut cache = if online {
                SkinCache::new(crate::paths().valk.join("skins"))
            } else {
                SkinCache::new_offline(crate::paths().valk.join("skins"))
            };
            if let Some(id) = valkyria_auth::strip_uuid_dashes(uuid)
                .ok()
                .and_then(|s| u128::from_str_radix(&s, 16).ok())
            {
                cache.request_skin(id.to_be_bytes());
                if let Some((_, skin)) = cache.poll_ready().pop() {
                    return (skin.skin_rgba, skin.is_slim_alex);
                }
                if cache.in_flight_count() != 0 {
                    self.skin = Some(cache);
                }
            }
            skin::guest()
        });
        self.slim = slim;
        uploads.push((valley::GLOW, valley::glow_texture()));
        uploads.push((PLAYER, rgba));
    }
    fn compose(
        &mut self,
        res: ScaledResolution,
        now: f64,
        cursor: [f32; 2],
        parts: u8,
        splash: &str,
        minceraft: bool,
        uploads: &mut Uploads,
        show_controls: bool,
    ) -> FrameExtras {
        if let Some(cache) = &mut self.skin {
            if let Some((_, skin)) = cache.poll_ready().pop() {
                self.slim = skin.is_slim_alex;
                uploads.push((PLAYER, skin.skin_rgba));
            }
            if cache.in_flight_count() == 0 {
                self.skin = None;
            }
        }
        let delta_secs = (now - self.last).clamp(0., 0.1) as f32;
        let elapsed_secs = (now - self.since.unwrap_or(now)) as f32;
        self.last = now;
        for (i, p) in cursor.into_iter().enumerate() {
            let target = if p.is_finite() { p } else { 0. };
            if elapsed_secs == 0. {
                self.look[i] = target;
            }
            self.look[i] += (target - self.look[i]) * (1. - (-delta_secs * 7.).exp());
        }
        let pose = model::Pose::new(res, elapsed_secs - self.wave_started, self.look, self.scene)
            .with_pitch(self.studio.pitch)
            .with_title_layout(self.scene, self.launcher_layout(self.motion.menu_style));
        let view = if let Some(stage) = &self.studio.stage {
            stage.view(res, elapsed_secs, self.look, self.studio.pitch.unwrap_or(9.), show_controls)
        } else {
            pose.view(res, elapsed_secs)
        };
        // A custom inspection camera only affects the headless background shot.
        #[cfg(test)]
        let view = if !show_controls && self.panel.settings.hide_player {
            studio::preview_view(view)
        } else {
            view
        };
        let menu = if show_controls {
            self.motion.launcher_theme=self.launcher_layout(self.motion.menu_style).then(|| self.panel.theme());
            self.motion.button_style = self.button_style(self.accent);
            self.motion.reserved_left = self.reserved_width(res);
            if !self.uses_cinema_menu() {
                self.motion.update(res, if self.panel.open { [-1., -1.] } else { cursor }, delta_secs);
            }
            self.scene_hover = (self.scene_hover
                + if self.settings_hovered(res, cursor) {
                    delta_secs / 0.145
                } else {
                    -delta_secs / 0.185
                })
            .clamp(0., 1.);
            if self.reduce_motion {
                self.scene_hover = self.settings_hovered(res, cursor) as u8 as f32;
            }
            self.advance_panel(res, cursor, delta_secs);
            let mut menu = if self.uses_cinema_menu() {
                if self.panel.open { valkyria_ui::ScreenDrawBatches::new() }
                else { valkyria_ui::menus::cinema_menu(res, cursor,&mut self.motion, delta_secs) }
            } else {
                build_animated_main_menu(res, splash, now, minceraft, &self.motion)
            };
            // The live scene replaces the panorama and its opening tint gradients.
            if !self.uses_cinema_menu() && self.motion.launcher_theme.is_none() && menu
                .batches
                .first()
                .is_some_and(|(tex, q)| *tex == ScreenTexture::Solid && q.quad_count() == 2)
            {
                menu.batches.remove(0);
            }
            // Bring the wordmark and controls in together without moving click targets.
            if self.motion.menu_style == valkyria_ui::overlay_state::MenuStyle::Modern && elapsed_secs < 0.26 {
                let t = (elapsed_secs / 0.26).clamp(0., 1.);
                let alpha = 0.35 + 0.65 * t * (2. - t);
                for (_, list) in &mut menu.batches {
                    for v in &mut list.vertices {
                        v.color[3] *= alpha;
                    }
                }
            }
            // Cover the initial asynchronous mesh uploads.
            if elapsed_secs < 0.32 {
                let mut fade = valkyria_ui::UiDrawList::new();
                fade.push_rect(
                    0.,
                    0.,
                    res.display_width as f32,
                    res.display_height as f32,
                    [0.024, 0.023, 0.055, 1. - (elapsed_secs / 0.32).clamp(0., 1.)],
                );
                menu.batches.insert(0, (ScreenTexture::Solid, fade));
            }
            if !self.uses_cinema_menu() || self.panel.open {
                self.selector(&mut menu, res, cursor);
            }
            Some(menu)
        } else {
            None
        };
        let mut frame_extras = FrameExtras {
            render_camera_override: Some((view.eye.as_dvec3().to_array(), view.yaw, view.pitch)),
            fov_override_deg: Some(model::FOV),
            // Preserve the distant tracery, cables and rooflines at native resolution.
            menu_focus: false,
            screen_open: true,
            screen_batches: menu,
            keyed_skin_uploads: std::mem::take(uploads),
            ..Default::default()
        };
        // Upload the avatar only when the title skin changes.
        if let Some((_, skin)) = frame_extras.keyed_skin_uploads.iter().rev().find(|(key, _)| *key == PLAYER) {
            self.active_skin = Some(skin.clone());
            frame_extras.keyed_ui_icon_uploads.push((PROFILE_ICON, 64, 64, skin.clone()));
        }
        if show_controls && self.panel.open {
            self.panel.upload_thumbnails(&mut frame_extras);
        }
        if show_controls && !self.uses_cinema_menu() && !self.skip_glass_blur {
            frame_extras.hud_blurs = self.motion.glass_regions(res);
            if !frame_extras.hud_blurs.is_empty() {
                frame_extras.world_blur = valkyria_render::post_process::gui_blur(0, 0);
            }
        }
        if let Some(stage) = &self.studio.stage {
            stage.draw(&mut frame_extras, elapsed_secs, &view, self.slim, parts);
            return frame_extras;
        }
        let show_player = !self.panel.settings.hide_player;
        if self.scene == Scene::Picture {
            if let Some(photo) = &self.panel.photo {
                appearance::background(&mut frame_extras, photo, &view, res);
            }
        } else if self.scene == Scene::Cathedral {
            cathedral::draw(&mut frame_extras, view.eye, elapsed_secs, &self.lights, show_player);
        } else if self.scene == Scene::Studio {
            seasons::draw_studio(&mut frame_extras, self.studio.sky.unwrap_or(Scene::Lake), view.eye, elapsed_secs, &self.lights, show_player);
        } else if matches!(self.scene, Scene::Sakura | Scene::Frost | Scene::Dunes | Scene::Lake) {
            seasons::draw(&mut frame_extras, self.scene, view.eye, elapsed_secs, &self.lights, show_player);
        } else {
            valley::castle_sky(
                &mut frame_extras,
                view.eye,
                elapsed_secs,
                &self.lights,
                show_player,
            );
            mist::draw(&mut frame_extras, elapsed_secs, true);
        }
        if self.panel.settings.night {
            if self.scene == Scene::Picture {
                for vertex in &mut frame_extras.end_sky_verts {
                    vertex.color = [0.26, 0.30, 0.42, 1.];
                }
            } else {
                // Keep the moon clear of the largest landmarks and the title logo.
                let moon = match (self.scene, self.studio.active) {
                    (Scene::Lake, _) => [1., 46.],
                    (Scene::Frost, _) => [3., 40.],
                    (Scene::Cathedral, _) => [26., 52.],
                    (Scene::Castle, _) => [23., 42.],
                    (Scene::Sakura, _) => [18., 45.],
                    (Scene::Dunes, _) => [17., 42.],
                    (Scene::Studio, Some(studio::Exhibit::Harbor)) => [55., 45.],
                    (Scene::Studio, Some(studio::Exhibit::Heartwood)) => [-4., 49.],
                    _ => [19., 41.],
                };
                valley::night(&mut frame_extras, view.eye, elapsed_secs, delta_secs, moon);
            }
        }
        if !show_player {
            return frame_extras;
        }
        let player = pose.draw(&view, self.slim, parts);
        frame_extras.lit_entity_batches.push(player);
        frame_extras
    }
}
impl ValkyriaAppController {
    pub(crate) fn night_title(
        &mut self,
        world: &mut ClientWorld,
        res: ScaledResolution,
        input: &FrameInput,
    ) -> FrameExtras {
        self.night_frame(world, res, input, true)
    }

    pub(crate) fn night_frame(
        &mut self,
        world: &mut ClientWorld,
        res: ScaledResolution,
        input: &FrameInput,
        show_controls: bool,
    ) -> FrameExtras {
        let now = self.elapsed_secs;
        let mut uploads = Vec::new();
        if self.night_menu.since.is_none() {
            let uuid = self
                .online_session
                .as_ref()
                .map(|session| session.uuid.clone())
                .unwrap_or_else(|| valkyria_auth::offline_uuid(&self.username));
            self.night_menu
                .enter(world, now, &uuid, self.online_session.is_some(), &mut uploads);
        }
        self.night_menu.accent = self.session_input.overlay.store.accent_rgba(1.);
        // The title panel and Right Shift preferences edit one shared style.
        let prefs = &self.session_input.overlay.store.prefs;
        self.night_menu.reduce_motion = prefs.reduce_motion;
        self.night_menu.motion.renderer = valkyria_render::hardware::window_gpu().map(|(_, name)| name);
        self.night_menu.motion.menu_style = prefs.menu_style;
        self.night_menu.motion.minecraft_text = prefs.minecraft_text;
        self.night_menu.motion.font.clone_from(&self.session_input.modern_font);
        self.night_menu.poll_photo(world, now);
        self.night_menu.poll_studio(world, now, !self.video_settings.fancy_graphics);
        if show_controls && self.night_menu.handle_panel(world, res, input, now) {
            let state = &mut self.session_input;
            let prefs = &mut state.overlay.store.prefs;
            let motion = &self.night_menu.motion;
            if (prefs.menu_style, prefs.minecraft_text) != (motion.menu_style, motion.minecraft_text) {
                prefs.menu_style = motion.menu_style;
                prefs.minecraft_text = motion.minecraft_text;
                state.overlay.mark_changed(now);
                state.overlay.maybe_flush_save(&state.overlay_path, now, true);
            }
            self.menu_audio.play_ui_click();
        } else if show_controls && input.left_click_pressed && !self.night_menu.cinematic() && !self.night_menu.panel.settings.hide_player {
            let time = (now - self.night_menu.since.unwrap_or(now)) as f32;
            let phase = time - self.night_menu.wave_started;
            let pose = model::Pose::new(res, phase, self.night_menu.look, self.night_menu.scene);
            let above = pose.foot - input.mouse_y_px;
            if phase % 9. > 3.15
                && (input.mouse_x_px - pose.x).abs() < pose.scale * 8.
                && pose.hit_height(above)
            {
                self.night_menu.wave_started = time;
            }
        }
        if let Some(stage) = &mut self.night_menu.studio.stage {
            stage.prepare(!self.video_settings.fancy_graphics, self.night_menu.panel.settings.hide_player);
        }
        // A shader pack owns the final world pass. Fast keeps just the translucent tint.
        self.night_menu.skip_glass_blur = !self.video_settings.fancy_graphics || self.shaders.enabled();
        self.night_menu.compose(
            res,
            now,
            [input.mouse_x_px, input.mouse_y_px],
            self.skin_state.bitmask(),
            effective_main_menu_splash(&self.splash_text),
            self.minceraft_logo,
            &mut uploads,
            show_controls,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_pack_reload_only_requeues_active_textures_once() {
        let mut menu = NightMenu { since: Some(0.), scene: Scene::Frost, ..Default::default() };
        let res = ScaledResolution::new(960, 540, 2, false);
        let account = vec![3; 64 * 64 * 4];
        let current = vec![7; 64 * 64 * 4];
        let updated = vec![19; 64 * 64 * 4];
        menu.last_skin = Some((account, false));
        let mut uploads = vec![(PLAYER, current.clone()), (valley::GLOW, valley::glow_texture())];
        let mut entry = menu.compose(res, 1., [0.; 2], 127, "", false, &mut uploads, false);
        entry.reload_resource_packs = Some(Vec::new());
        menu.prepare_pack_reload(&mut entry);
        assert_eq!(entry.keyed_skin_uploads.len(), 2);

        // A regular title frame uses the resident GPU textures.
        let mut frame = menu.compose(res, 2., [0.; 2], 127, "", false, &mut uploads, false);
        menu.prepare_pack_reload(&mut frame);
        assert!(frame.keyed_skin_uploads.is_empty());
        frame.reload_resource_packs = Some(vec!["pack.zip".into()]);
        menu.prepare_pack_reload(&mut frame);
        menu.prepare_pack_reload(&mut frame);
        assert_eq!(frame.keyed_skin_uploads, vec![(valley::GLOW, valley::glow_texture()), (PLAYER, current)]);

        // An online skin may finish loading on the same frame as the switch.
        let mut updated_upload = vec![(PLAYER, updated.clone())];
        let mut frame = menu.compose(res, 3., [0.; 2], 127, "", false, &mut updated_upload, false);
        frame.reload_resource_packs = Some(Vec::new());
        menu.prepare_pack_reload(&mut frame);
        assert_eq!(frame.keyed_skin_uploads, vec![(PLAYER, updated.clone()), (valley::GLOW, valley::glow_texture())]);
        frame.keyed_skin_uploads.clear();
        menu.prepare_pack_reload(&mut frame);
        assert_eq!(frame.keyed_skin_uploads[1], (PLAYER, updated));

        menu.leave(&mut ClientWorld::new());
        assert!(menu.active_skin.is_none());
        frame.keyed_skin_uploads.clear();
        menu.prepare_pack_reload(&mut frame);
        assert!(frame.keyed_skin_uploads.is_empty());
    }

    #[test]
    #[ignore = "Offscreen title reload with local client.zip and optional VALKYRIA_NIGHT_PACK"]
    fn frost_pack_change_retains_dynamic_textures() {
        use valkyria_render::{HeadlessRenderer, RenderResources};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let packs: Vec<_> = std::env::var_os("VALKYRIA_NIGHT_PACK")
            .map(std::path::PathBuf::from).into_iter().collect();
        let resources = |overlays: &[std::path::PathBuf]| {
            let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
                &root.join("client.zip"), overlays, None, "en_US", 0,
            ).unwrap();
            RenderResources::from_reload_snapshot(&snapshot, None)
        };
        let (width, height) = (1280, 536);
        let mut gpu = HeadlessRenderer::new(width, height, resources(&[]));
        let vk = gpu.has_vk_fast() && std::env::var_os("VALKYRIA_NIGHT_WGPU").is_none();
        let (world, lights) = Scene::Frost.build();
        let mut scene = NightMenu {
            scene: Scene::Frost, since: Some(0.), lights, accent: [0.75, 0.72, 1., 1.],
            ..Default::default()
        };
        scene.panel.settings.night = true;
        scene.panel.settings.hide_player = false;
        let (skin, slim) = skin::guest();
        scene.slim = slim;
        let original = vec![(PLAYER, skin), (valley::GLOW, valley::glow_texture())];
        let res = ScaledResolution::new(width, height, 2, false);
        let mut uploads = original.clone();
        let mut frame = scene.compose(res, 5., [700., 213.], 127, "", false, &mut uploads, true);
        let (eye, yaw, pitch) = frame.render_camera_override.unwrap();
        let render = |gpu: &mut HeadlessRenderer, frame: &FrameExtras| {
            let light = Some(scene.lightmap());
            if vk {
                gpu.render_vk_fast_rgba(eye, yaw, pitch, model::FOV, frame, light, [1., 1.], &[])
            } else {
                gpu.render_rgba(eye, yaw, pitch, model::FOV, frame, light, [1., 1.], &[])
            }.unwrap().1
        };
        let save = |label: &str, rgba: &[u8]| {
            if let Some(dir) = std::env::var_os("VALKYRIA_NIGHT_SHOTS") {
                std::fs::write(std::path::PathBuf::from(dir).join(format!("{label}.png")),
                    valkyria_render::client_extras::encode_rgba_png(width, height, rgba).unwrap()).unwrap();
            }
        };
        eprintln!("Frost backend={} adapter={} overlays={}", if vk { "Vulkan" } else { "wgpu" }, gpu.adapter_name(), packs.len());
        gpu.mesh_and_upload_world(&world, Default::default());
        let initial = render(&mut gpu, &frame);
        save("initial", &initial);
        assert!(initial.chunks_exact(4).any(|p| p[0] > 170));
        let mut total = 0;
        for (label, selection) in [("pack", packs.as_slice()), ("default", &[][..]), ("again", packs.as_slice())] {
            frame.keyed_skin_uploads.clear();
            frame.keyed_ui_icon_uploads.clear();
            frame.reload_resource_packs = Some(selection.to_vec());
            scene.prepare_pack_reload(&mut frame);
            gpu.reload_all_resources(resources(selection));
            gpu.mesh_and_upload_world(&world, Default::default());
            let first = render(&mut gpu, &frame);
            save(label, &first);
            frame.reload_resource_packs = None;
            frame.keyed_skin_uploads.clear();
            let next = render(&mut gpu, &frame);
            frame.keyed_skin_uploads.clone_from(&original);
            let restored = render(&mut gpu, &frame);
            save(&format!("{label}-reference"), &restored);
            let diff = |a: &[u8], b: &[u8]| a.chunks_exact(4).zip(b.chunks_exact(4))
                .filter(|(x, y)| x != y).count();
            let first_diff = diff(&first, &restored);
            let next_diff = diff(&next, &restored);
            eprintln!("Frost {label} first_diff={first_diff} next_diff={next_diff}");
            total += first_diff + next_diff;
        }
        assert_eq!(total, 0, "title textures changed after hot reload");
    }

    #[test]
    fn night_is_global_and_reversible_without_changing_the_selected_world() {
        let mut menu = NightMenu::default();
        let mut world = ClientWorld::new();
        let res = ScaledResolution::new(1180, 740, 2, false);
        menu.panel.settings.night = true;
        for scene in [Scene::Castle, Scene::Cathedral, Scene::Lake, Scene::Sakura, Scene::Frost, Scene::Dunes] {
            menu.install_scene(&mut world, scene, 0.);
            let draw = |menu: &mut NightMenu| menu.compose(res, 4., [0.;2], 127, "", false, &mut vec![], false);
            let night = draw(&mut menu);
            assert!(night.sun_verts.is_empty());
            assert_eq!(night.moon_indices.len(), 6);
            assert!(night.sky.unwrap().sky_rgb.iter().all(|v| *v < 0.02));
            assert_eq!(night.shader_state.unwrap().world_time, 18_000);
            assert_eq!(menu.scene, scene);
            menu.panel.settings.night = false;
            let original = draw(&mut menu);
            assert!(original.shader_state.is_none());
            assert_eq!(menu.scene, scene);
            menu.panel.settings.night = true;
        }
    }

    #[test]
    fn scene_switch_preserves_world_and_player_support() {
        let mut world = ClientWorld::new();
        let mut menu = NightMenu::default();
        world.set_block(10, 64, 10, 16);
        for (i, expected) in Scene::ALL.into_iter().filter(|s| *s != Scene::Studio).chain([Scene::Castle]).enumerate() {
            menu.install_scene(&mut world, Scene::parse(expected.label()), i as f64);
            assert_eq!(menu.scene, expected);
            assert_eq!(menu.lights.is_empty(), expected == Scene::Picture);
            assert_eq!(
                world.get_block(10, 64, 10) >> 4,
                match expected {
                    Scene::Picture => 0,
                    Scene::Castle => 98,
                    Scene::Cathedral => 1, // Polished andesite coping.
                    Scene::Frost => 80,
                    Scene::Dunes => 24,
                    _ => 2,
                }
            );
            assert_eq!(world.get_block(10, 65, 10), 0);
            assert_eq!(world.dirty_chunks.len(), world.chunks.len());
            assert_eq!(menu.previous.as_ref().unwrap().get_block(10, 64, 10), 16);
            world.take_unloaded_chunks();
            world.take_dirty_chunks();
        }
        menu.leave(&mut world);
        assert_eq!(world.chunks.len(), 1);
        assert_eq!(world.get_block(10, 64, 10), 16);
    }
    #[test]
    fn cathedral_keeps_both_spires_above_the_controls() {
        let (world, _) = Scene::Cathedral.build();
        // Hollow towers and nave, with both gilded finials reaching the same height.
        for x in [-84, -44] {
            assert_eq!(world.get_block(x, 154, -122) >> 4, 41);
            assert_eq!(world.get_block(x, 64, -122), 0);
        }
        assert_eq!(world.get_block(-64, 54, -143), 0);
        for (width, height) in [(640, 480), (1280, 720), (2560, 1080), (3440, 1440)] {
            let res = ScaledResolution::new(width, height, 0, false);
            let pose = model::Pose::new(res, 0., [0.; 2], Scene::Cathedral);
            for t in [0., 6.28, 18.85] {
                let view = pose.view(res, t);
                let transform = glam::Mat3::from_rotation_x(view.pitch.to_radians())
                    * glam::Mat3::from_rotation_y((view.yaw - 180.).to_radians());
                for x in [-83.5, -43.5] {
                    let p = transform * (glam::vec3(x, 155., -121.5) - view.eye);
                    let focal = 0.5 / (model::FOV.to_radians() * 0.5).tan();
                    let left = 0.5 - p.x * focal * height as f32 / (width as f32 * p.z);
                    let top = 0.5 + p.y * focal / p.z;
                    assert!((0.0..0.45).contains(&left) && (0.02..0.26).contains(&top),
                        "spire outside skyline: {width}x{height}, {left} {top}");
                }
            }
        }
    }

    #[test]
    fn selector_tracks_gui_scale() {
        for (w, h) in [(640, 480), (1280, 720), (1920, 1080), (3440, 1440)] {
            for scale in [0, 1, 2, 3] {
                let res = ScaledResolution::new(w, h, scale, false);
                let s = res.scale_factor as f32;
                assert!(Scene::hovered(res, [45. * s, 16. * s]));
                assert!(!Scene::hovered(res, [45. * s, 27. * s]));
                assert!(!Scene::hovered(res, [w as f32 * 0.5, h as f32 * 0.5]));
            }
        }
    }
    #[test]
    fn menu_world_is_temporary() {
        let mut world = ClientWorld::new();
        world.set_block(10, 64, 10, 16);
        let before = world.content_version;
        let mut menu = NightMenu {
            previous: Some(NightMenu::swap_world(&mut world, Scene::Lake.build().0)),
            ..Default::default()
        };
        let [x, y, z] = model::FEET.floor().as_ivec3().to_array();
        assert_eq!(world.get_block(x, y - 1, z), 2 << 4);
        assert_eq!(world.get_block(x, y, z), 0);
        let count = world.chunks.len();
        assert_eq!(world.take_dirty_chunks().len(), count);
        world.take_unloaded_chunks();
        menu.leave(&mut world);
        assert_eq!(world.take_unloaded_chunks().len(), count);
        assert_eq!(world.chunks.len(), 1);
        assert_eq!(world.get_block(x, y - 1, z), 16);
        assert_eq!(world.take_dirty_chunks().len(), 1);
        assert!(world.content_version > before);
        menu.leave(&mut world);
        assert!(world.take_unloaded_chunks().is_empty());
    }
    #[test]
    fn accepts_local_and_legacy_skins() {
        let (rgba, guest_slim) = skin::guest();
        assert!(guest_slim, "the bundled guest uses the slim model");
        let original = valkyria_assets::reload_snapshot::decode_png_rgba(skin::GUEST_PNG).unwrap();
        for height in [32, 64] {
            let png = valkyria_render::client_extras::encode_rgba_png(64, height, &original.rgba[..64 * height as usize * 4])
                .unwrap();
            let (decoded, slim) = skin::local(&png).unwrap();
            assert_eq!(decoded.len(), 64 * 64 * 4);
            assert_eq!(slim, height == 64 && guest_slim);
            assert_eq!(decoded[64 * 10 * 4..64 * 11 * 4], rgba[64 * 10 * 4..64 * 11 * 4]);
        }
        assert!(skin::local(b"invalid").is_none());
    }
    #[test]
    fn wave_stays_in_right_gutter() {
        for (w, h) in [
            (640, 480),
            (1280, 720),
            (854, 480),
            (1920, 1080),
            (2560, 1440),
            (3440, 1440),
            (1024, 768),
        ] {
            for scale in [0, 1, 2, 3] {
                let res = ScaledResolution::new(w, h, scale, false);
                let right = ((res.scaled_width / 2 + 100) * res.scale_factor) as f32;
                for (scene, i) in Scene::ALL.into_iter().flat_map(|s| (0..96).map(move |i| (s, i))) {
                    let pose = model::Pose::new(res, i as f32 * 0.05, [0., 0.], scene);
                    let view = pose.view(res, i as f32);
                    let batch = pose.draw(&view, i % 2 == 1, 127);
                    assert!(!batch.verts.is_empty());
                    let camera = glam::Mat3::from_rotation_x(view.pitch.to_radians())
                        * glam::Mat3::from_rotation_y((view.yaw - 180.).to_radians());
                    for v in batch.verts {
                        let p = camera * (glam::Vec3::from_array(v.pos) - view.eye);
                        let focal = h as f32 * 0.5 / (model::FOV.to_radians() * 0.5).tan();
                        let x = w as f32 * 0.5 - p.x * focal / p.z;
                        let y = h as f32 * 0.5 + p.y * focal / p.z;
                        assert!(
                            x > right && x < w as f32 && y > 0. && y < h as f32,
                            "{scene:?} {w}x{h} {scale} {x} {y} ({right})"
                        );
                        assert!(v.uv.iter().all(|c| (0.0..=1.0).contains(c)));
                    }
                }
            }
        }
    }

    // Website-only daylight pass. Keep the Frost geometry, camera and tree position
    // identical to the night capture so changing theme never shifts the skyline.
    fn winter_daylight(frame: &mut FrameExtras) -> LightmapParams {
        use glam::{Vec3, vec3};
        use valkyria_render::LineVertex;
        let eye = Vec3::from_array(frame.render_camera_override.unwrap().0.map(|v| v as f32));
        let mut sky = valkyria_particles::sky::compute_sky_189(5500, 0.);
        let horizon = vec3(0.96, 0.96, 1.);
        let zenith = vec3(0.32, 0.66, 0.98);
        sky.sky_rgb = zenith.to_array();
        sky.fog_rgb = horizon.to_array();
        frame.sky = Some(sky);
        frame.fog_override = Some(([0.81, 0.90, 1.], 36., 178.));
        frame.sky_backdrop_verts.clear();
        frame.sky_backdrop_indices.clear();
        frame.moon_verts.clear();
        frame.moon_indices.clear();
        let sun = vec3(16., 45., -100.);
        valley::quad(
            &mut frame.sun_verts, &mut frame.sun_indices, eye + sun,
            Vec3::X * 21., -Vec3::Y * 21., [1., 1.], 1.,
        );
        // High, thin bands of cloud over the square.
        const COLS: u32 = 201;
        for row in 0..=72 {
            let y = row as f32 * 2. - 38.;
            for col in 0..COLS {
                let x = col as f32 * 2. - 200.;
                let mut color = horizon.lerp(zenith, (y / 65.).clamp(0., 1.).sqrt());
                let band = (y * 0.42 + 0.72 * (x * 0.065).sin()).cos()
                    + 0.53 * (x * 0.12 + y * 0.22).sin() + 0.38 * (x * 0.046 - y * 0.2).sin();
                color = color.lerp(Vec3::ONE, ((band - 0.94) * 0.6).clamp(0., 0.45));
                let halo = 1. / (1. + ((x - sun.x) / 18.).powi(2) + ((y - sun.y) / 15.).powi(2));
                color += vec3(0.55, 0.31, 0.09) * halo;
                frame.sky_backdrop_verts.push(LineVertex {
                    pos: (eye + vec3(x, y, -100.)).to_array(), color: color.extend(1.).to_array(),
                });
                if row > 0 && col > 0 {
                    let b = row * COLS + col;
                    let a = b - COLS;
                    frame.sky_backdrop_indices.extend([a-1, a, b-1, b-1, a, b]);
                }
            }
        }
        // Keep the colored bulbs but tone down their additive halos in the sunlight.
        for batch in frame.lit_entity_batches.iter_mut().filter(|b| b.additive) {
            for vertex in &mut batch.verts {
                for channel in &mut vertex.color[..3] {
                    *channel *= 0.43;
                }
            }
        }
        LightmapParams { sun_brightness: 1., gamma_setting: 0.44, ..Default::default() }
    }

    #[test]
    #[ignore = "Uses local game resources and GPU; set VALKYRIA_NIGHT_SHOTS to save frames"]
    fn render_night_menu() {
        use valkyria_render::{HeadlessRenderer, RenderResources};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        // A selected pack and optional raw frames let us review the same scene on the live renderer.
        let packs = std::env::var_os("VALKYRIA_NIGHT_PACK")
            .map(std::path::PathBuf::from)
            .into_iter()
            .collect::<Vec<_>>();
        let mut clip = std::env::var_os("VALKYRIA_NIGHT_CLIP").map(|p| std::fs::File::create_new(p).unwrap());
        let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
            &root.join("client.zip"),
            &packs,
            None,
            "en_US",
            0,
        )
        .unwrap();
        crate::app_controller::sync_font_metrics_from_snapshot(&snapshot);
        let mut gpu = HeadlessRenderer::new(1280, 720, RenderResources::from_reload_snapshot(&snapshot, None));
        eprintln!("Menu GPU: {} ({})", gpu.adapter_name(), gpu.backend_name());
        eprintln!("Menu preview backend: {}", if gpu.has_vk_fast() && std::env::var_os("VALKYRIA_NIGHT_WGPU").is_none() {"VkFast"} else {"wgpu"});
        if let Some(pack_name) = std::env::var_os("VALK_PREVIEW_SHADER") {
            use valkyria_render::{shaderpack, valk_shaders};
            let entry = if pack_name == "native" {
                valk_shaders::valk_native_shader_entry()
            } else {
                let path = std::path::PathBuf::from(pack_name);
                shaderpack::ShaderPackEntry {
                    name: path.file_name().unwrap().to_string_lossy().into_owned(),
                    is_zip: path.is_file(),
                    path,
                }
            };
            let pack = shaderpack::compile_shader_pack_with_overrides(&entry, 0, None, Default::default()).unwrap();
            gpu.set_shader_pack(Some(pack)).expect("mount preview shader");
            assert!(gpu.has_shader_pack());
        }
        let mut scene = NightMenu {
            accent: [0.75, 0.72, 1., 1.],
            since: Some(0.),
            ..Default::default()
        };
        if std::env::var_os("VALKYRIA_NIGHT_LAKE").is_some() {
            scene.scene = Scene::Lake;
        }
        scene.panel.settings.night = std::env::var_os("VALK_PREVIEW_NIGHT").is_some();
        let preview_scene = std::env::var("VALKYRIA_NIGHT_SCENE").ok();
        if let Some(name) = &preview_scene {
            scene.scene = Scene::parse(name);
        }
        if let Some(path) = std::env::var_os("VALKYRIA_NIGHT_PNG") {
            scene.panel.photo = appearance::load_png(std::path::Path::new(&path), false).unwrap();
            scene.scene = Scene::Picture;
        }
        let start = std::time::Instant::now();
        let (world, lights) = if scene.scene == Scene::Studio {
            let built = studio::preview();
            scene.studio.active = std::env::var("VALK_PREVIEW_EXHIBIT")
                .ok().as_deref().and_then(studio::Exhibit::parse);
            scene.studio.sky = Some(built.sky);
            scene.studio.pitch = Some(built.pitch);
            scene.studio.stage = built.stage;
            if let Some(stage) = &mut scene.studio.stage {
                stage.prepare(std::env::var_os("VALK_STUDIO_FAST").is_some(), false);
            }
            (built.world, built.lights)
        } else {
            scene.scene.build()
        };
        let count: usize = world.chunks.values().flat_map(|c| c.sections.iter().flatten()).map(|s| s.non_air_count as usize).sum();
        eprintln!("{:?}: {count} blocks, {} columns, {} halos, {:?} construction", scene.scene, world.chunks.len(), lights.len(), start.elapsed());
        scene.lights = lights;
        gpu.mesh_and_upload_world(&world, Default::default());
        let (preview_skin, preview_slim) = std::env::var_os("VALK_STUDIO_SKIN")
            .map(|path|skin::local(&std::fs::read(path).expect("Cannot read preview skin"))
                .expect("Expected a 64x64 or 64x32 skin PNG"))
            .unwrap_or_else(skin::guest);
        scene.slim = preview_slim;
        let mut uploads = vec![
            (PLAYER, preview_skin),
            (valley::GLOW, valley::glow_texture()),
        ];
        let mut previous = Vec::new();
        let menu_font = std::sync::Arc::new(valkyria_ui::modern_font::ModernFontAtlas::try_load_bundled().unwrap());
        scene.motion.renderer = Some(valkyria_render::hardware::renderer_label(gpu.backend_name()));
        scene.motion.font = Some(menu_font.clone());
        let mut uploaded_font = false;
        let glass_preview = std::env::var_os("VALK_STUDIO_GLASS").is_some();
        scene.skip_glass_blur = std::env::var_os("VALK_STUDIO_FAST").is_some();
        if scene.cinematic() && !scene.uses_cinema_menu() {
            scene.motion.minecraft_text = true;
            scene.panel.settings.use_pack = !glass_preview;
        }
        // Measure the animated menu with offscreen Vulkan, without screenshot readback.
        if std::env::var_os("VALK_STUDIO_BENCH").is_some() {
            assert!(gpu.has_vk_fast() && scene.cinematic());
            gpu.resize(1920, 1080);
            let res = ScaledResolution::new(1920, 1080, 2, false);
            let mut timings = Vec::new();
            for run in 0..8 {
                let start = std::time::Instant::now();
                for i in 0..120 {
                    let t = (run * 120 + i) as f64 / 120.;
                    let mut frame =
                        scene.compose(res, t, [1010., 524.], 127, "", false, &mut uploads, true);
                    if !uploaded_font {
                        let (w, h) = menu_font.dimensions();
                        frame.keyed_ui_icon_uploads.push((
                            valkyria_ui::modern_font::PINNED_MODERN_FONT_ATLAS_KEY,
                            w,
                            h,
                            menu_font.rgba().to_vec(),
                        ));
                        uploaded_font = true;
                    }
                    let (eye, yaw, pitch) = frame.render_camera_override.unwrap();
                    gpu.render_vk_fast_bench(
                        eye,
                        yaw,
                        pitch,
                        model::FOV,
                        &frame,
                        Some(scene.lightmap()),
                        [1., 1.],
                        &[],
                    );
                }
                gpu.wait_vk_idle();
                if run > 0 {
                    timings.push(start.elapsed().as_secs_f64() * 1000. / 120.);
                }
            }
            timings.sort_by(f64::total_cmp);
            eprintln!(
                "Nightfall bench 1080p: {} median {:.4} ms, 7 runs {:?}, last {:?}",
                gpu.adapter_name(),
                timings[3],
                timings,
                gpu.last_gpu_perf_us()
            );
            return;
        }
        let catalog_clip=clip.is_some() && std::env::var_os("VALK_CATALOG_CLIP").is_some();
        let polish_clip = clip.is_some() && std::env::var_os("VALK_POLISH_CLIP").is_some();
        let mut demo=valkyria_ui::overlay_state::OverlayRuntime::default();
        let mut demo_ui=valkyria_ui::overlay_ui::OverlayUiState::default();
        let frames = if catalog_clip || polish_clip { 210 } else if clip.is_some() { 144 } else { 0 };
        let sequence = (0..frames).map(|i| ("video", i as f64 / 30., 1280, 720, 2));
        // Optional website captures use the same shaders, assets and controls as the client.
        use valkyria_ui::overlay_state::ModId;
        let catalog: Vec<_> = ModId::ALL.into_iter().map(|id| (format!("mods_site_{id:?}"), id)).collect();
        let site = std::env::var_os("VALK_SITE_CATALOG").is_some();
        let catalog_frames = catalog.iter().filter(|_| site).map(|(key,_)| (key.as_str(),4.,1920,1080,2));
        for (name, t, w, h, scale) in sequence.chain(catalog_frames).chain([
            ("glass_center", 4., 1280, 720, 2),
            ("title_tint", 4., 1280, 720, 2),
            ("title_interface", 4., 1280, 720, 2),
            ("title_worlds", 4., 1280, 720, 2),
            ("title_custom", 4., 1280, 720, 2),
            ("title_light_ui", 4., 1280, 720, 2),
            ("title_tiny", 4., 640, 480, 2),
            ("title_wide", 4., 2560, 1385, 2),
            ("site_modern", 4., 1280, 720, 2),
            ("site_modern_black", 4., 1280, 720, 2),
            ("site_modern_light", 4., 1280, 720, 2),
            ("site_modern_small", 4., 854, 480, 2),
            ("site_modern_large", 4., 2560, 1385, 2),
            ("site_gallery", 4., 1280, 720, 2),
            ("site_native", 4., 768, 432, 2),
            ("site_catalog", 4., 480, 270, 2),
            ("site_launcher", 4., 1920, 1080, 2),
            ("site_winter", 4., 2560, 1440, 2),
            ("site_winter_day", 4., 2560, 1440, 2),
            ("site", 4., 1920, 1080, 2),
            ("site_grade", 4., 1920, 1080, 2),
            ("valk_wide", 14., 2560, 1080, 2),
            ("skyline", 4.5, 1920, 1080, 2),
            ("valk", 3.9, 2560, 1385, 2),
            ("valk_pixel", 4., 2560, 1385, 2),
            ("hello", 1.3, 1280, 720, 2),
            ("idle", 4., 1280, 720, 2),
            ("hover", 4.1, 1280, 720, 2),
            ("hover", 4.2, 1280, 720, 2),
            ("reset", 4.3, 1280, 720, 2),
            ("reset", 4.4, 1280, 720, 2),
            ("auto", 1.3, 1920, 1080, 0),
            ("small", 1., 640, 480, 0),
            ("compact", 1., 854, 480, 0),
            ("settings", 4., 1280, 720, 2),
            ("title_modern", 4., 1280, 720, 2),
            ("title_pixel", 4., 1280, 720, 2),
            ("title_classic", 4., 1280, 720, 2),
            ("title_compact", 4., 640, 480, 2),
            ("mods_pixel", 4., 1280, 720, 2),
            ("mods_list", 4., 1280, 720, 2),
            ("mods_new", 4., 1920, 1080, 2),
            ("mods_palette_preferences", 4., 1706, 804, 2),
            ("mods_matte_palette_preferences", 4., 1706, 804, 2),
            ("mods_native_palette_preferences", 4., 1706, 804, 2),
            ("mods_native_palette", 4., 1706, 804, 2),
            ("mods_palette_icons_preferences", 4., 1706, 804, 2),
            ("mods_native_palette_wide", 4., 1706, 804, 2),
            ("mods_native_palette_small_preferences", 4., 854, 480, 2),
            ("mods_native_palette_small", 4., 854, 480, 2),
            ("mods_matte_palette", 4., 1706, 804, 2),
            ("mods_palette", 4., 1706, 804, 2),
            ("mods_rail", 4., 1736, 841, 2),
            ("mods_v2_edit_hotbar", 4., 1706, 804, 2),
            ("mods_v2_preferences", 4., 1706, 804, 2),
            ("mods_v2_hotbar", 4., 1706, 804, 2),
            ("mods_v2_small_preferences", 4., 854, 480, 2),
            ("mods_v2_small_hotbar", 4., 854, 480, 2),
            ("mods_v2_85_preferences", 4., 2560, 1440, 2),
            ("mods_v2_85_hotbar", 4., 2560, 1440, 2),
            ("mods_native_v2_hotbar", 4., 1280, 720, 2),
            ("mods_glass_laptop_preferences", 4., 1366, 768, 2),
            ("mods_glass_glow_top", 4., 1366, 768, 2),
            ("mods_glass_glow_bottom", 4., 1366, 768, 2),
            ("mods_glass_laptop", 4., 1366, 768, 2),
            ("mods_glass_1080_preferences", 4., 1920, 1080, 2),
            ("mods_glass_ultra_preferences", 4., 3840, 2160, 2),
            ("mods_glass_70_preferences", 4., 1280, 720, 2),
            ("mods_glass_picker", 4., 1920, 1080, 2),
            ("mods_glass_picker_small", 4., 854, 480, 2),
            ("mods_glass_counter", 4., 1920, 1080, 2),
            ("mods_glass_counter_style", 4., 1920, 1080, 2),
            ("mods_glass_counter_small", 4., 854, 480, 2),
            ("mods_glass_fire", 4., 1440, 810, 2),
            ("mods_glass_coordinates", 4., 1920, 1080, 2),
            ("mods_glass_nametags", 4., 1920, 1080, 2),
            ("mods_glass_preferences", 4., 1693, 826, 2),
            ("mods_glass_small_preferences", 4., 854, 480, 2),
            ("mods_glass_scaled_preferences", 4., 2560, 1440, 2),
            ("mods_glass_qol", 4., 1280, 605, 2),
            ("mods_glass_small", 4., 854, 480, 2),
            ("mods_matte", 4., 1736, 841, 2),
            ("mods_matte_small", 4., 854, 480, 2),
            ("mods_matte_preferences", 4., 1280, 720, 2),
            ("mods_native_rail", 4., 1736, 841, 2),
            ("mods_native", 4., 1440, 900, 2),
            ("mods_native_particles", 4., 1179, 709, 2),
            ("mods_native_hidden", 4., 1179, 709, 2),
            ("mods_native_hd", 4., 1920, 1080, 2),
            ("mods_native_small", 4., 854, 480, 2),
            ("mods_native_aim", 4., 1280, 720, 2),
            ("mods_native_zoom", 4., 1280, 720, 2),
            ("mods_native_settings", 4., 1280, 720, 2),
            ("mods_native_profiles", 4., 1280, 720, 2),
            ("mods_native_keybinds", 4., 1280, 720, 2),
            ("mods_native_preferences", 4., 1280, 720, 2),
            ("mods_smooth", 4., 1280, 720, 2),
            ("mods", 4., 1280, 720, 2),
            ("mods_scroll", 4., 1280, 720, 2),
            ("mods_end", 4., 1280, 720, 2),
            ("mods_classic", 4., 1280, 720, 2),
            ("mods_preferences", 4., 1280, 720, 2),
            ("mods_motion", 4., 1280, 720, 2),
            ("mods_motion_pixel", 4., 1280, 720, 2),
            ("mods_particles", 4., 1280, 720, 2),
            ("mods_profiles", 4., 1280, 720, 2),
            ("mods_search", 4., 1280, 720, 2),
            ("mods_black", 4., 1280, 720, 2),
            ("mods_black_preferences", 4., 1280, 720, 2),
            ("mods_black_profiles", 4., 1280, 720, 2),
            ("mods_black_coordinates", 4., 1280, 720, 2),
            ("mods_keys", 4., 1280, 720, 2),
            ("mods_bind", 4., 1280, 720, 2),
            ("mods_bound", 4., 1280, 720, 2),
            ("mods_keybinds", 4., 1280, 720, 2),
            ("mods_keybinds_all", 4., 1280, 720, 2),
            ("mods_editor", 4., 1440, 810, 2),
            ("mods_editor_counter", 4., 1440, 810, 2),
            ("mods_editor_locked", 4., 1440, 810, 2),
            ("mods_editor_small", 4., 854, 480, 2),
            ("mods_editor_keys", 4., 1280, 720, 2),
            ("mods_small", 4., 960, 540, 2),
            ("mods_large", 4., 2560, 1385, 2),
            ("custom", 4.1, 1280, 720, 2),
            ("opt_servers", 4., 1280, 720, 2),
            ("opt_rename", 4., 1280, 720, 2),
            ("opt_custom_world", 4., 1280, 720, 2),
            ("opt_confirm", 4., 1280, 720, 2),
            ("opt_add", 4., 1280, 720, 2),
            ("opt_lan", 4., 1280, 720, 2),
            ("opt_direct", 4., 1280, 720, 2),
            ("opt_join", 4., 1280, 720, 2),
            ("opt_disconnect", 4., 1280, 720, 2),
            ("options", 4., 1280, 720, 2),
            ("options_large", 4., 2560, 1385, 2),
            ("opt_video", 4., 1280, 720, 2),
            ("opt_video_large", 4., 2560, 1385, 2),
            ("opt_video_small", 4., 640, 480, 2),
            ("opt_video_custom", 4., 1280, 720, 3),
            ("opt_controls", 4., 1280, 720, 2),
            ("pause", 4., 1280, 720, 2),
            ("opt_light", 4., 1280, 720, 2),
            ("opt_worlds", 4., 1280, 720, 2),
            ("opt_create", 4., 1280, 720, 2),
            ("opt_flat", 4., 1280, 720, 2),
            ("opt_sound", 4., 1280, 720, 2),
            ("opt_packs", 4., 1280, 720, 2),
            ("opt_language", 4., 1280, 720, 2),
            ("opt_skin", 4., 1280, 720, 2),
            ("opt_chat", 4., 1280, 720, 2),
            ("opt_shaders", 4., 1280, 720, 2),
            ("opt_shader_options", 4., 1280, 720, 2),
            ("opt_small", 4., 640, 480, 2),
        ]) {
            if site && name.starts_with("mods_site_") {
                // Capture every entry, even if the regular preview list is filtered.
            } else if let Ok(views) = std::env::var("VALK_MENU_VIEWS") {
                if !views.split(',').any(|v| v == name) { continue; }
            } else if name.starts_with("site") {
                continue;
            } else if preview_scene.is_some() && name != "skyline" && !name.starts_with("valk") && !name.starts_with("title_") && !matches!(name, "hello" | "idle" | "small" | "auto" | "settings") {
                continue;
            }
            // Preserve readable text when the website's image preview is expanded.
            let (w,h) = if scene.scene == Scene::Studio && name == "skyline" && std::env::var_os("VALK_STUDIO_4K").is_some() {
                (3840, 2160)
            } else if site && name.starts_with("mods") { (1920,1080) } else { (w,h) };
            if gpu.width() != w || gpu.height() != h {
                gpu.resize(w, h);
            }
            let res = ScaledResolution::new(w, h, scale, false);
            let cursor = match name {
                "video" if scene.uses_cinema_menu() => match (t * 1.5) as usize {
                    1 => [144., 315.], 2 => [144., 359.], 3 => [144., 418.],
                    4 => [144., 463.], 5 => [144., 315.], _ => [840., 388.],
                },
                "video" if (0.65..1.65).contains(&t) => [640., 296.],
                "video" if (1.65..2.6).contains(&t) => [640., 324.],
                "video" if (2.6..3.3).contains(&t) => [540., 464.],
                "video" if (3.5..4.2).contains(&t) => [60., 32.],
                "hover" => [640., 324.],
                _ => [w as f32 * 0.55, h as f32 * 0.36],
            };
            scene.motion.menu_style = if name == "title_classic" {
                valkyria_ui::overlay_state::MenuStyle::Minecraft
            } else {
                valkyria_ui::overlay_state::MenuStyle::Modern
            };
            scene.motion.minecraft_text = matches!(name, "title_pixel" | "valk_pixel");
            scene.panel.design = matches!(name, "custom" | "title_tint" | "title_interface" | "title_custom" | "title_controls" | "title_light_ui");
            scene.panel.open = matches!(name, "settings" | "custom" | "site_gallery") || name.starts_with("title_");
            scene.panel.settings.custom_buttons = name.starts_with("title_") || (preview_scene.is_some() && name != "settings" && !name.starts_with("valk")) || matches!(
                name,
                "custom" | "pause" | "opt_worlds" | "opt_flat" | "opt_light" | "opt_video_custom"
            );
            if (glass_preview || scene.cinematic()) && !scene.uses_cinema_menu()
                && !name.starts_with("title_") && name != "custom"
            {
                scene.motion.minecraft_text = true;
                scene.panel.settings.custom_buttons = false;
                scene.panel.settings.use_pack = !glass_preview;
            }
            let new_title = name=="glass_center" || name.starts_with("site_modern") || matches!(name,"title_tint"|"title_interface"|"title_worlds"|"title_tiny"|"title_wide"|"title_light_ui");
            scene.panel.settings.left_layout=name.starts_with("site_modern");
            scene.panel.launcher_theme=if std::env::var_os("VALK_PREVIEW_RESET_COLORS").is_some(){
                valkyria_ui::menus::TitleTheme::from_launcher(&std::env::var("VALK_MENU_THEME").unwrap_or_default())
            } else if name.contains("light") {valkyria_ui::menus::TitleTheme::Light}
                else if name.contains("black"){valkyria_ui::menus::TitleTheme::Black}
                else {valkyria_ui::menus::TitleTheme::Violet};
            if new_title {scene.motion.minecraft_text=false;scene.panel.settings.custom_buttons=false;scene.panel.settings.use_pack=false;}
            scene.panel.settings.theme = (name == "title_interface").then_some(scene.panel.launcher_theme);
            scene.panel.set_tint_preview(name == "title_tint");
            if name=="settings" && std::env::var_os("VALK_PREVIEW_RESET_COLORS").is_some(){
                scene.panel.settings.custom_buttons=true;
                scene.panel.use_black_example();
            }
            let winter = matches!(name, "site_winter" | "site_winter_day" | "site_launcher");
            let backdrop = winter || matches!(name, "site_native" | "site_catalog");
            scene.panel.settings.hide_player = backdrop || matches!(name, "custom" | "skyline");
            if let Some(stage) = &mut scene.studio.stage {
                stage.prepare(std::env::var_os("VALK_STUDIO_FAST").is_some(), name == "site_launcher");
            }
            // Exercise the real frame clock and controls without writing local preferences.
            let polish = name == "video" && polish_clip;
            let tick = (t * 30.).round() as u32;
            let cursor = if polish {
                scene.panel.open = tick >= 10 && tick < 96;
                scene.panel.design = tick >= 30;
                scene.panel.settings.theme = match tick {
                    46..=62 => Some(valkyria_ui::menus::TitleTheme::Violet),
                    63.. => Some(valkyria_ui::menus::TitleTheme::Black),
                    _ => None,
                };
                scene.panel.settings.custom_buttons = false;
                scene.panel.settings.use_pack = false;
                scene.motion.minecraft_text = (77..88).contains(&tick);
                match tick {
                    0..=17 => [90., 32.],
                    18..=34 => [264., 91.],
                    35..=52 => [172., 145.],
                    53..=68 => [248., 145.],
                    69..=82 => [292., 230.],
                    _ => [192., 230.],
                }
            } else { cursor };
            let demo_frame = name == "video" && (catalog_clip || polish && tick >= 96);
            let settings = demo_frame || name.starts_with("opt") || name.starts_with("mods");
            let mut extras = scene.compose(
                res,
                t,
                cursor,
                127,
                "Thousands of colors!",
                false,
                &mut uploads,
                !settings && !backdrop && !matches!(name, "pause" | "skyline" | "site" | "site_grade"),
            );
            if scene.scene == Scene::Frost && (winter || matches!(name, "site" | "site_grade")) {
                // Leave falling particles to the site's motion and snowfall controls.
                extras.lit_entity_batches.retain(|b| !b.translucent);
            }
            if name == "site_grade" {
                extras.world_blur = valkyria_render::post_process::color_grade(6, 4, 4);
            }
            if !uploaded_font {
                let (width, height) = menu_font.dimensions();
                extras.keyed_ui_icon_uploads.push((
                    valkyria_ui::modern_font::PINNED_MODERN_FONT_ATLAS_KEY,
                    width, height, menu_font.rgba().to_vec(),
                ));
                uploaded_font = true;
            }
            if name == "pause" {
                extras.screen_batches = Some(valkyria_ui::options_view::with_menu_style(true, Some(menu_font.clone()), || valkyria_ui::screens::build_styled_pause_screen(
                    res,
                    &Default::default(),
                    cursor[0],
                    cursor[1],
                    scene.button_style(scene.accent),
                )));
                extras.world_blur = (1 << 16) | 7;
            }
            if demo_frame {
                use valkyria_ui::overlay_state::OverlayTelemetry;
                use valkyria_ui::overlay_ui::{
                    OverlayInput, build_overlay_full_batches, handle_overlay_input,
                };
                let i = (t * 30.).round() as u32;
                if i == 0 || polish && i == 96 {
                    demo.open_menu();
                    if polish {
                        demo.reset_menu_colors(t);
                        demo.store.prefs.native_pin = false;
                        demo.store.prefs.native_preview = false;
                    }
                    demo.opened_at = Some(t);
                    demo.store.prefs.favorites.insert(ModId::Fps);
                    demo.store.prefs.overlay_pixel_text = glass_preview;
                }
                let (mx, my) = match i {
                    25..=46 => (378., 188.),
                    47..=68 => (544., 284.),
                    69..=96 => (1154., 95.),
                    97..=114 => (787., 380.),
                    _ => (0., 0.),
                };
                let (mx,my) = if polish {
                    use valkyria_ui::overlay_ui::HitAction;
                    let card = demo_ui.hits.iter().find(|r| matches!(r.action,
                        HitAction::OpenModSettings(ModId::Crosshair)));
                    if let Some(r) = card {
                        let j = ((i as f32 - 105.) / 52.).clamp(0., 1.);
                        if i >= 201 { (0.,0.) }
                        else if i >= 157 {
                            let action = demo_ui.hits.iter().find(|r| if i < 177 {
                                matches!(r.action, HitAction::ToggleFavorite(ModId::Crosshair))
                            } else {
                                matches!(r.action, HitAction::ToggleMod(ModId::Crosshair))
                            }).unwrap();
                            (action.x + 0.5 * action.w, action.y + 0.5 * action.h)
                        } else {
                            (r.x + r.w * (0.25 + 0.5 * j), r.y + r.h * (0.51 - 0.37 * (j * std::f32::consts::TAU).cos()))
                        }
                    } else { (0.,0.) }
                } else { (mx,my) };
                let input = if polish {
                    OverlayInput { mouse_x: mx, mouse_y: my, now_secs: t,
                        left_pressed: matches!(i, 165 | 186), ..Default::default() }
                } else { OverlayInput {
                    mouse_x: mx,
                    mouse_y: my,
                    left_pressed: matches!(i, 52 | 75),
                    scroll_delta: if i == 99 { -2 } else { 0 },
                    ctrl_down: i == 116,
                    last_pressed_key: match i {
                        116 => Some("KeyK"),
                        151 => Some("ArrowDown"),
                        164 => Some("Enter"),
                        _ => None,
                    },
                    typed_chars: match i {
                        122 => &['z'],
                        127 | 132 => &['o'],
                        137 => &['m'],
                        _ => &[],
                    },
                    enter_pressed: i == 164,
                    now_secs: t,
                    ..Default::default()
                }};
                handle_overlay_input(&mut demo, &demo_ui, &input, "");
                if i == 76 {
                    assert!(demo.store.prefs.catalog_list);
                }
                if !polish && i == 165 {
                    assert_eq!(demo.active_mod_settings, Some(ModId::Zoom));
                }
                let tel = OverlayTelemetry {
                    fps: 320.,
                    elapsed_secs: t,
                    pos_y: 64.,
                    username: "Player".into(),
                    profile_skin: Some(PROFILE_ICON),
                    ..Default::default()
                };
                extras.screen_batches = Some(build_overlay_full_batches(
                    &mut demo,
                    &mut demo_ui,
                    &tel,
                    res,
                    mx,
                    my,
                    Some(&menu_font),
                ));
                extras.world_blur = valkyria_render::post_process::gui_blur(
                    0,
                    demo.store.prefs.menu_style.backdrop_radius(h),
                );
            } else if name.starts_with("mods") {
                use valkyria_ui::overlay_state::{MenuStyle, ModId, OverlayPage, OverlayRuntime, OverlayTelemetry};
                use valkyria_ui::overlay_ui::build_overlay_full_batches;
                let mut rt = OverlayRuntime::default();
                #[cfg(windows)]
                {
                    let mut ram = valkyria_ui::overlay_ui::RamEditor::default();
                    ram.current = "4".into();
                    rt.ram = Some(ram);
                }
                rt.open_menu();
                if glass_preview {
                    rt.store.prefs.overlay_pixel_text = true;
                }
                if let Some((_, id)) = catalog.iter().find(|(key, _)| key == name) {
                    rt.active_mod_settings = Some(*id);
                    rt.store.profile_mut().get_mut(*id).enabled = true;
                } else if name.starts_with("mods_editor") {
                    rt.enter_editor();
                    if name != "mods_editor" {
                        let id = if name.ends_with("_keys") { ModId::Keystrokes } else { ModId::ItemCounter };
                        rt.editing_selected = Some(id);
                        let cfg = rt.store.profile_mut().get_mut(id);
                        cfg.enabled = true;
                        cfg.hud.counter_items = vec![388];
                        cfg.locked = name.ends_with("_locked");
                        if id == ModId::ItemCounter {
                            cfg.scale = 3.97;
                            cfg.x = if name.ends_with("_small") {0.54} else {0.63};
                            cfg.y = if name.ends_with("_small") {0.96} else {0.54};
                        } else {
                            cfg.x = 0.39;
                            cfg.y = 0.21;
                        }
                    }
                } else if name == "mods_classic" {
                    rt.store.prefs.menu_style = MenuStyle::Minecraft;
                } else if name == "mods_list" {
                    rt.store.prefs.catalog_list = true;
                } else if matches!(name, "mods_smooth" | "mods_new") {
                    rt.store.prefs.overlay_pixel_text = false;
                } else if name == "mods_pixel" {
                    rt.store.prefs.overlay_pixel_text = true;
                } else if name == "mods_scroll" {
                    rt.scroll_y = 108.;
                } else if name == "mods_end" {
                    rt.scroll_y = f32::MAX;
                } else if name.ends_with("_preferences") {
                    rt.page = OverlayPage::Preferences;
                } else if name.ends_with("_profiles") {
                    rt.page = OverlayPage::Profiles;
                } else if name == "mods_search" {
                    rt.search_focused = true;
                    rt.search_query = "camera".into();
                } else if name.starts_with("mods_motion") {
                    rt.store.prefs.overlay_pixel_text = name.ends_with("_pixel");
                    rt.active_mod_settings = Some(ModId::MotionBlur);
                    rt.store.profile_mut().get_mut(ModId::MotionBlur).enabled = true;
                } else if name == "mods_particles" {
                    rt.active_mod_settings = Some(ModId::Particles);
                } else if name == "mods_black_coordinates" {
                    rt.active_mod_settings = Some(ModId::Coordinates);
                } else if name.starts_with("mods_keybinds") {
                    use valkyria_ui::overlay_state::KeybindSlot;
                    rt.page = OverlayPage::Keybinds;
                    rt.set_keybind_value(KeybindSlot::ModToggle(ModId::WeatherChanger), "Space".to_owned(), t);
                    rt.show_unbound_mods = name == "mods_keybinds_all";
                } else if matches!(name, "mods_keys" | "mods_bind" | "mods_bound") {
                    use valkyria_ui::overlay_state::KeybindSlot;
                    rt.active_mod_settings = Some(ModId::Keystrokes);
                    let bind = KeybindSlot::ModToggle(ModId::Keystrokes);
                    if name == "mods_bind" {
                        rt.capturing_keybind = Some(bind);
                    } else if name == "mods_bound" {
                        rt.set_keybind_value(bind, "KeyV".to_owned(), t);
                    }
                }
                if name.starts_with("mods_black") {
                    rt.store.prefs.dim_backdrop = false;
                    rt.store.prefs.custom_accent = Some([0; 3]);
                    rt.store.prefs.menu_background = [0; 3];
                    rt.store.prefs.card_background = [15, 15, 16];
                }
                rt.store.prefs.favorites.insert(ModId::ItemPhysics);
                if name.contains("_v2_") {
                    rt.store.prefs.overlay_pixel_text=false;
                    rt.store.prefs.interface_scale=if name.contains("_85_") {85} else {100};
                    rt.store.prefs.menu_background=[0;3];
                    rt.store.prefs.card_background=[15,15,16];
                    rt.store.prefs.glass_opacity=92;
                    if name.ends_with("_hotbar") {
                        rt.active_mod_settings=Some(ModId::Hotbar);
                        rt.store.profile_mut().get_mut(ModId::Hotbar).enabled=true;
                    }
                }
                if name.starts_with("mods_glass_") || name=="mods_rail" {
                    if name.ends_with("_preferences") {
                        rt.store.prefs.glass_opacity=92;
                        rt.store.prefs.interface_scale = match name {
                            "mods_glass_scaled_preferences" | "mods_glass_laptop_preferences" => 85,
                            "mods_glass_70_preferences" => 70,
                            "mods_glass_ultra_preferences" => 130,
                            _ => 100,
                        };
                    }
                    rt.store.prefs.overlay_pixel_text=false;
                    rt.store.prefs.favorites.clear();
                    if matches!(name, "mods_glass_coordinates" | "mods_glass_nametags") {
                        rt.store.prefs.glass_opacity = 92;
                        rt.store.prefs.minecraft_text = true;
                        rt.active_mod_settings = Some(if name.ends_with("nametags") {
                            ModId::Nametags
                        } else {
                            ModId::Coordinates
                        });
                    }
                    if name.starts_with("mods_glass_counter") {
                        rt.active_mod_settings = Some(ModId::ItemCounter);
                        rt.store.prefs.glass_opacity = 92;
                        rt.store.profile_mut().get_mut(ModId::ItemCounter).hud.counter_items
                            .extend([368, 262, 322]);
                    } else if name.starts_with("mods_glass_picker") {
                        rt.active_mod_settings = Some(ModId::Nametags);
                        rt.store.prefs.glass_opacity = 92;
                    } else if name == "mods_glass_fire" {
                        rt.active_mod_settings = Some(ModId::LowFire);
                        rt.store.profile_mut().get_mut(ModId::LowFire).effects.strength = 100;
                    }
                    if name=="mods_glass_qol" {
                        rt.category=valkyria_ui::overlay_state::ModCategory::Qol;
                    }
                }
                if name.starts_with("mods_matte") || name.starts_with("mods_native_rail") {
                    rt.store.prefs.glass_menu=!name.starts_with("mods_matte");
                    rt.store.prefs.glass_opacity=92;
                    rt.store.prefs.overlay_pixel_text=false;
                    rt.store.prefs.custom_accent=Some([132,116,255]);
                    rt.store.prefs.favorites.insert(ModId::Crosshair);
                }
                if name.starts_with("mods_native") {
                    rt.store.prefs.native_menu=true;
                    match name {
                        "mods_native_aim"=>{rt.store.prefs.native_scene=2;rt.native_selected=ModId::Crosshair;}
                        "mods_native_particles"=>{rt.native_selected=ModId::Particles;}
                        "mods_native_hidden"=>rt.store.prefs.native_preview=false,
                        "mods_native_zoom"=>{rt.store.prefs.native_scene=1;rt.native_selected=ModId::Zoom;}
                        "mods_native_keybinds"=>rt.page=OverlayPage::Keybinds,
                        "mods_native_settings"=>rt.active_mod_settings=Some(ModId::Keystrokes),
                        _=>{}
                    }
                    rt.store.profile_mut().get_mut(ModId::Keystrokes).keystrokes.press_color=[123,228,193];
                    if matches!(rt.native_selected, ModId::Particles | ModId::Zoom) {
                        use valkyria_ui::overlay_ui::{handle_overlay_input, OverlayInput};
                        // Scroll the selected row into view using keyboard navigation.
                        for key in ["ArrowUp", "ArrowDown"] {
                            let input=OverlayInput {last_pressed_key:Some(key), ..Default::default()};
                            handle_overlay_input(&mut rt, &Default::default(), &input, "");
                        }
                    }
                    if let Some(scene) = valkyria_ui::overlay_ui::native_preview_scene(&rt) {
                        extras.keyed_ui_icon_uploads.push(native_backdrop(scene));
                    }
                }
                if name.contains("_palette") {
                    use valkyria_ui::overlay_state::SidebarLayout;
                    let p=&mut rt.store.prefs;
                    p.overlay_pixel_text=false;
                    p.glass_opacity=86;
                    p.custom_accent=Some([165,147,255]);
                    p.sidebar_background=[38,27,64];
                    p.card_background=[39,36,56];
                    p.menu_background=[18,16,30];
                    p.sidebar_layout=if name.contains("_icons") {SidebarLayout::Icons}
                        else if name.ends_with("_wide"){SidebarLayout::Wide}
                        else {SidebarLayout::Compact};
                }
                if std::env::var_os("VALK_PREVIEW_RESET_COLORS").is_some() {
                    rt.reset_menu_colors(t);
                }
                let tel = OverlayTelemetry { fps: 320., elapsed_secs: t, pos_y: 64.,
                    key_w:true,key_d:true,
                    username: "Player".into(), profile_skin: Some(PROFILE_ICON), ..Default::default() };
                let mut overlay_ui=Default::default();
                if name.contains("_v2_") {
                    use valkyria_ui::overlay_ui::{HitAction,OverlayInput,handle_overlay_input};
                    let mut click=|find:fn(&HitAction)->bool|{
                        build_overlay_full_batches(&mut rt,&mut overlay_ui,&tel,res,0.,0.,Some(&menu_font));
                        let hit=overlay_ui.hits.iter().find(|h|find(&h.action)).unwrap();
                        let input=OverlayInput {left_pressed:true,mouse_x:hit.x+hit.w*0.5,
                            mouse_y:hit.y+hit.h*0.5,..Default::default()};
                        handle_overlay_input(&mut rt,&overlay_ui,&input,"");
                    };
                    if name.ends_with("_hotbar") {
                        click(|a|matches!(a,HitAction::TrySlot(3)));
                    }
                    if name=="mods_v2_edit_hotbar" {
                        click(|a|matches!(a,HitAction::EditValue(valkyria_ui::overlay_state::SliderTarget::BgOpacity)));
                        handle_overlay_input(&mut rt,&overlay_ui,&OverlayInput{typed_chars:&['7','5'],..Default::default()},"");
                    }
                }
                let mut tel=tel;
                if name.contains("_v2_") { tel.elapsed_secs+=0.12; }
                rt.populate_counter_icons(&mut tel, |id| {
                    crate::item_icons::to_slot_item(&valkyria_nbt::ItemStack::new(id, 1, 0),
                        &snapshot.block_atlas, &snapshot.item_atlas, Some(&snapshot.block_icon_atlas))
                });
                if name == "mods_glass_counter_style" {
                    build_overlay_full_batches(&mut rt, &mut overlay_ui, &tel, res, 0., 0., Some(&menu_font));
                    rt.scroll_y = overlay_ui.max_scroll_y;
                }
                let mut pointer = [0., 0.];
                if name == "mods_editor_counter" {
                    build_overlay_full_batches(&mut rt, &mut overlay_ui, &tel, res, 0., 0., Some(&menu_font));
                    let lock = overlay_ui.hits.iter().find(|r| matches!(r.action,
                        valkyria_ui::overlay_ui::HitAction::EditorToolLock(_))).unwrap();
                    pointer = [lock.x + lock.w * 0.5, lock.y + lock.h * 0.5];
                    tel.elapsed_secs += 0.2;
                }
                if name.starts_with("mods_glass_glow_") {
                    use valkyria_ui::overlay_ui::HitAction;
                    rt.store.prefs.native_preview = false;
                    build_overlay_full_batches(&mut rt, &mut overlay_ui, &tel, res, 0., 0., Some(&menu_font));
                    let card = overlay_ui.hits.iter().find(|r| matches!(r.action,
                        HitAction::OpenModSettings(ModId::Crosshair))).unwrap();
                    let v = if name.ends_with("_top") { 0.20 } else { 0.82 };
                    pointer = [card.x + card.w * 0.59, card.y + v * card.h];
                    tel.elapsed_secs += 0.15;
                }
                if name.starts_with("mods_glass_picker") || name == "mods_glass_fire" {
                    use valkyria_ui::overlay_ui::{HitAction, OverlayInput, handle_overlay_input};
                    build_overlay_full_batches(&mut rt, &mut overlay_ui, &tel, res, 0., 0., Some(&menu_font));
                    if name == "mods_glass_fire" {
                        let slider = overlay_ui.hits.iter().find(|h| matches!(h.action, HitAction::DragSlider(..))).unwrap();
                        pointer = [slider.x + slider.w * 0.5, slider.y + slider.h * 0.5];
                    } else {
                        let hit = overlay_ui.hits.iter().find(|h| matches!(h.action, HitAction::OpenColor(_))).unwrap();
                        let input = OverlayInput { left_pressed: true, mouse_x: hit.x + hit.w * 0.5,
                            mouse_y: hit.y + hit.h * 0.5, ..Default::default() };
                        handle_overlay_input(&mut rt, &overlay_ui, &input, "");
                        handle_overlay_input(&mut rt, &overlay_ui, &OverlayInput {
                            paste_text: Some("#916BFB"), ..Default::default()
                        }, "");
                    }
                    tel.elapsed_secs += 0.2;
                }
                extras.screen_batches = Some(build_overlay_full_batches(
                    &mut rt, &mut overlay_ui, &tel, res, pointer[0], pointer[1], Some(&menu_font),
                ));
                if !name.starts_with("mods_editor") && rt.store.prefs.blur_menu_backdrop() {
                    extras.world_blur = valkyria_render::post_process::gui_blur(0, rt.store.prefs.menu_style.backdrop_radius(h));
                }
            } else if settings {
                use valkyria_ui::options_view::{Motion, Page, View};
                use valkyria_ui::{
                    extra_menus, menus, resource_pack_and_lang_screens as packs, settings_screens as screens,
                };
                let page = match name {
                    "opt_worlds" => Page::Worlds,
                    "opt_create" => Page::WorldForm,
                    "opt_flat" => Page::Flat(false),
                    "opt_shaders" => Page::Shaders,
                    "opt_shader_options" => Page::ShaderOptions,
                    "opt_servers" => Page::Servers,
                    "opt_rename" => Page::RenameWorld,
                    "opt_custom_world" => Page::CustomizeWorld,
                    "opt_confirm" => Page::Confirm,
                    "opt_add" => Page::AddServer,
                    "opt_lan" => Page::ShareToLan,
                    "opt_direct" => Page::ServerForm,
                    "opt_join" => Page::Connecting,
                    "opt_disconnect" => Page::Disconnected,
                    "opt_video" | "opt_video_large" | "opt_video_small" | "opt_video_custom" => Page::Video,
                    "opt_controls" => Page::Controls,
                    "opt_sound" => Page::Sounds,
                    "opt_packs" => Page::Packs,
                    "opt_language" => Page::Language,
                    "opt_skin" => Page::Skin,
                    "opt_chat" => Page::Chat,
                    _ => Page::Options,
                };
                let view = View::new(page, res, cursor);
                let [x, y] = view.mouse;
                let r = view.res;
                use valkyria_ui::shader_screens::*;
                use valkyria_ui::world_and_server_screens as servers;
                let mut batches = valkyria_ui::options_view::with_menu_style(true, Some(menu_font.clone()), || match page {
                    Page::Worlds => {
                        let mut worlds = servers::SelectWorldState::new(vec![servers::SavedWorldEntry {
                            world_name: "Highlands".into(),
                            folder_name: "Highlands".into(),
                            ..Default::default()
                        }]);
                        worlds.selected_index = Some(0);
                        servers::build_select_world_screen(r, &worlds, x, y)
                    }
                    Page::WorldForm => servers::build_create_world_screen(r, &Default::default(), x, y, t),
                    Page::Flat(_) => extra_menus::build_flat_world_screen(r, &Default::default(), x, y, t),
                    Page::Shaders => {
                        build_shaders_screen(r, &ShadersScreenState::new(vec![], None, String::new()), x, y)
                    }
                    Page::ShaderOptions => build_shader_options_screen(
                        r,
                        &ShaderOptionsScreenState {
                            pack_id: "preview".into(),
                            pack_display_name: "Preview".into(),
                            profiles: vec![],
                            active_profile_index: None,
                            options: vec![],
                            dirty: false,
                            scroll_offset: 0.,
                        },
                        x,
                        y,
                    ),
                    Page::Servers => menus::build_multiplayer_menu_with_lan_scan(
                        r,
                        &[menus::MultiplayerServerRow {
                            name: "Local Game".into(),
                            motd: "Welcome!".into(),
                            players_text: "2/8".into(),
                            ping_ms: 32,
                            ..Default::default()
                        }],
                        Some(0),
                        true,
                        0,
                        x,
                        y,
                        Some(300),
                    ),
                    Page::RenameWorld => extra_menus::build_rename_world_screen(
                        r,
                        &extra_menus::RenameWorldState::new("Test", "Test"),
                        x,
                        y,
                        t,
                    ),
                    Page::CustomizeWorld => extra_menus::build_customize_world_screen(r, &Default::default(), x, y),
                    Page::Confirm => {
                        packs::build_yes_no_screen(r, &packs::YesNoDialogState::delete_world("Test"), x, y)
                    }
                    Page::AddServer => servers::build_add_server_screen(r, &Default::default(), x, y, t),
                    Page::ShareToLan => menus::build_share_to_lan_screen(r, &Default::default(), x, y),
                    Page::ServerForm => servers::build_direct_connect_screen(
                        r,
                        &servers::DirectConnectState::new("localhost"),
                        x,
                        y,
                        t,
                    ),
                    Page::Connecting => servers::build_connecting_screen(r, &Default::default(), x, y),
                    Page::Disconnected => servers::build_disconnected_screen(
                        r,
                        &servers::DisconnectedState::connect_failed("Connection timed out"),
                        x,
                        y,
                    ),
                    Page::Video => screens::build_video_settings_screen(
                        r,
                        &screens::VideoSettingsValues {
                            gui_scale: scale as u8,
                            ..Default::default()
                        },
                        x,
                        y,
                    ),
                    Page::Controls => screens::build_controls_screen(r, &Default::default(), x, y),
                    Page::Sounds => screens::build_sounds_screen(r, &Default::default(), x, y),
                    Page::Packs => packs::build_resource_packs_screen(r, &Default::default(), x, y),
                    Page::Language => packs::build_language_screen(r, &Default::default(), x, y),
                    Page::Skin => extra_menus::build_skin_customization_screen(r, &Default::default(), x, y),
                    Page::Chat => extra_menus::build_chat_options_screen(r, &Default::default(), x, y),
                    Page::Options => menus::build_options_menu_ex(
                        r,
                        &Default::default(),
                        x,
                        y,
                        menus::OptionsDifficultyMode::Hidden,
                    ),
                });
                let mut motion = Motion::default();
                let accent = [0.75, 0.72, 1., 1.];
                motion.style = scene.button_style(accent);
                if name == "opt_light" {
                    motion.style.as_mut().unwrap().fill = [0.78, 0.75, 1., 1.];
                }
                motion.paint(view, 0., accent, &mut Default::default());
                extras.world_blur = (1 << 16) | motion.paint(view, 0.3, accent, &mut batches);
                extras.screen_batches = Some(batches);
            }
            let lightmap = if name == "site_winter_day" {
                winter_daylight(&mut extras)
            } else {
                scene.lightmap()
            };
            let (eye, yaw, pitch) = extras.render_camera_override.unwrap();
            let (_, rgba) = if gpu.has_vk_fast() && std::env::var_os("VALKYRIA_NIGHT_WGPU").is_none() {
                gpu.render_vk_fast_rgba(
                    eye,
                    yaw,
                    pitch,
                    model::FOV,
                    &extras,
                    Some(lightmap),
                    [1., 1.],
                    &[],
                )
            } else {
                gpu.render_rgba(
                    eye,
                    yaw,
                    pitch,
                    model::FOV,
                    &extras,
                    Some(lightmap),
                    [1., 1.],
                    &[],
                )
            }
            .unwrap();
            if name == "idle" && std::env::var_os("VALK_STUDIO_LIGHT_PROBE").is_some() {
                // Hold pose, particles, camera and brightness fixed. Only move the light.
                let mut sample = |sway: f32| {
                    extras.cinematic_lights = Some([1., sway, 1., 1.]);
                    gpu.render_vk_fast_rgba(
                        eye,
                        yaw,
                        pitch,
                        model::FOV,
                        &extras,
                        Some(scene.lightmap()),
                        [1., 1.],
                        &[],
                    )
                    .unwrap()
                    .1
                };
                let a = sample(-0.74);
                let b = sample(0.74);
                let affected = a
                    .chunks_exact(4)
                    .zip(b.chunks_exact(4))
                    .filter(|(p, q)| p[0].abs_diff(q[0]) > 4)
                    .count();
                eprintln!("Nightfall fixed camera: {affected} pixels respond to flame displacement");
                assert!(affected > 100 && affected < ((w * h) / 4) as usize);
            }
            if !name.starts_with("mods_site_") { assert_ne!(rgba, previous); }
            if name == "video" {
                use std::io::Write;
                clip.as_mut().unwrap().write_all(&rgba).unwrap();
            } else if let Some(path) = std::env::var_os("VALKYRIA_NIGHT_SHOTS") {
                if name == "site_native" {
                    std::fs::write(std::path::PathBuf::from(&path).join("site_native.rgba"), &rgba).unwrap();
                }
                std::fs::write(
                    std::path::PathBuf::from(path).join(format!("{name}.png")),
                    valkyria_render::client_extras::encode_rgba_png(w, h, &rgba).unwrap(),
                )
                .unwrap();
            }
            previous = rgba;
        }
    }
}
