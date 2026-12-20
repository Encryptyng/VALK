//! Keep the real scene alive behind the vanilla settings stack. Only the
//! settings UI and its hit tests use the smaller, centered viewport.
use super::{AppMode, ValkyriaAppController};
use crate::session::GameSession;
use valkyria_render::{CameraState, FrameExtras, FrameInput};
use valkyria_ui::ScaledResolution;
use valkyria_ui::options_view::{Motion, Page, View};
use valkyria_world::ClientWorld;

#[derive(Default)]
pub(super) struct Settings {
    pub(super) motion: Motion,
    camera: Option<([f64; 3], f32, f32)>,
    fog: Option<([f32; 3], f32, f32)>,
    density: f32,
    grade: u32,
    extra: u32,
    shader: Option<valkyria_render::shaderpack::vk_pipeline::ShaderFrameState>,
}

impl Settings {
    pub(super) fn capture(&mut self, frame_extras: &FrameExtras) {
        self.camera = frame_extras.render_camera_override;
        self.fog = frame_extras.fog_override;
        self.density = frame_extras.fog_density;
        self.grade = valkyria_render::post_process::grade_only(frame_extras.world_blur);
        self.extra = frame_extras.grade_extra;
        self.shader = frame_extras.shader_state;
    }
}

impl AppMode {
    pub(super) fn settings(&self) -> Option<(Page, Option<&GameSession>)> {
        let (page, session) = match self {
            Self::Multiplayer => return Some((Page::Servers, None)),
            Self::AddServer { .. } => return Some((Page::AddServer, None)),
            Self::DirectConnect(_) => return Some((Page::ServerForm, None)),
            Self::ConfirmDeleteServer { .. } | Self::ConfirmDeleteWorld { .. } => return Some((Page::Confirm, None)),
            Self::SelectWorld(_) => return Some((Page::Worlds, None)),
            Self::CreateFlatWorld { state, .. } => return Some((Page::Flat(state.showing_presets), None)),
            Self::CreateWorld(_) => return Some((Page::WorldForm, None)),
            Self::RenameWorld { .. } => return Some((Page::RenameWorld, None)),
            Self::CustomizeWorld { .. } => return Some((Page::CustomizeWorld, None)),
            Self::ShareToLan { return_session, .. } => {
                return Some((Page::ShareToLan, Some(return_session.as_ref())));
            }
            Self::Connecting { .. } => return Some((Page::Connecting, None)),
            Self::Disconnected { .. } => return Some((Page::Disconnected, None)),
            Self::Options { return_session } => (Page::Options, return_session),
            Self::VideoSettings { return_session } => (Page::Video, return_session),
            Self::Controls { return_session } => (Page::Controls, return_session),
            Self::SkinCustomization { return_session, .. } => (Page::Skin, return_session),
            Self::ChatOptions { return_session, .. } => (Page::Chat, return_session),
            Self::Sounds { return_session } => (Page::Sounds, return_session),
            Self::Language { return_session, .. } => (Page::Language, return_session),
            Self::ResourcePacks { return_session, .. } => (Page::Packs, return_session),
            Self::Shaders { return_session, .. } => (Page::Shaders, return_session),
            Self::ShaderOptions { return_session, .. } => (Page::ShaderOptions, return_session),
            _ => return None,
        };
        Some((page, session.as_deref()))
    }
}

impl ValkyriaAppController {
    pub(super) fn settings_frame(
        &mut self,
        world: &mut ClientWorld,
        input: &FrameInput,
        res: ScaledResolution,
        camera: &CameraState,
        page: Page,
        pending_clipboard: &mut Option<String>,
    ) -> FrameExtras {
        // Draw before dispatching actions: Done can move the session out of this mode.
        let mut frame_extras = if let Some((_, Some(session))) = self.mode.settings() {
            let (yaw, pitch) = valkyria_render::camera_to_mc_yaw_pitch(camera.yaw_rad, camera.pitch_rad);
            let (camera_position, view_yaw, view_pitch) = self.settings_view.camera.unwrap_or((camera.pos, yaw, pitch));
            let render_distance = self.video_settings.render_distance;
            let sky = session.current_sky_for_view(world, camera_position, view_yaw, view_pitch, render_distance, 1.);
            let mut frame_extras = FrameExtras {
                render_camera_override: Some((camera_position, view_yaw, view_pitch)),
                fov_override_deg: Some(self.fov_deg),
                fog_override: self.settings_view.fog,
                fog_density: self.settings_view.density,
                world_blur: self.settings_view.grade,
                grade_extra: self.settings_view.extra,
                shader_state: self.settings_view.shader,
                ..Default::default()
            };
            let frustum = crate::session::EntityCullFrustum::from_mc_camera(
                camera_position,
                view_yaw,
                view_pitch,
                self.fov_deg,
                res.display_width as f32 / res.display_height.max(1) as f32,
            );
            let third_person = session.camera_fx.third_person_mode != 0;
            session.build_textured_sky_and_shadows_into(
                world,
                camera_position.map(|p| p as f32),
                &sky,
                1.,
                third_person,
                self.video_settings.entity_shadows,
                render_distance,
                Some(&frustum),
                &mut frame_extras,
            );
            frame_extras.sky = Some(sky);
            frame_extras.lit_entity_batches = session.build_lit_entity_batches_culled(
                world,
                1.,
                third_person,
                yaw,
                pitch,
                input.camera_right,
                input.camera_up,
                Some(&frustum),
            );
            frame_extras
        } else {
            self.night_frame(world, res, input, false)
        };
        self.paint_settings(world, input, res, page, pending_clipboard, &mut frame_extras);
        frame_extras
    }

    pub(super) fn paint_settings(
        &mut self,
        world: &mut ClientWorld,
        input: &FrameInput,
        res: ScaledResolution,
        page: Page,
        pending_clipboard: &mut Option<String>,
        frame_extras: &mut FrameExtras,
    ) {
        let view = View::new(page, res, [input.mouse_x_px, input.mouse_y_px]);
        let mut local = input.clone();
        [local.mouse_x_px, local.mouse_y_px] = view.mouse;
        local.display_width = view.res.display_width;
        local.display_height = view.res.display_height;
        let modern = self.session_input.overlay.store.prefs.menu_style == valkyria_ui::overlay_state::MenuStyle::Modern;
        let mut overlay = valkyria_ui::options_view::with_menu_style(modern, self.session_input.menu_font(), || {
            self.update_menu_mode_into(world, &local, view.res, pending_clipboard)
        });
        let mut batches = overlay.screen_batches.take().unwrap_or_default();
        let accent = self.session_input.overlay.store.accent_rgba(1.);
        self.settings_view.motion.style = self.night_menu.style_for(self.session_input.overlay.store.prefs.menu_style, accent);
        let radius = self
            .settings_view
            .motion
            .paint(view, self.elapsed_secs, accent, &mut batches);
        frame_extras.screen_batches = Some(batches);
        frame_extras.screen_open = true;
        // Third-party shader packs own their final pass. Keep the UI dimmer
        // there too, without scheduling the incompatible world resolve.
        if !self.shaders.enabled() {
            frame_extras.world_blur = valkyria_render::post_process::gui_blur(frame_extras.world_blur, radius);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::session::SessionScreen;
    use super::*;
    use valkyria_protocol::{LoginInfo, ProtocolClient};
    use valkyria_render::LiveController;

    #[test]
    #[ignore = "requires the local client.zip and menu assets"]
    fn settings_keep_the_correct_scene_and_click_targets() {
        let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
        let assets =
            valkyria_assets::reload_snapshot::build_resource_reload_snapshot(&jar, &[], None, "en_US", 0).unwrap();
        let mut app = ValkyriaAppController::new(
            None,
            jar,
            "MenuTest".into(),
            None,
            assets.block_atlas.clone(),
            assets.item_atlas.clone(),
            assets.block_icon_atlas.clone(),
            None,
            String::new(),
        );
        app.night_menu.use_first_run_layout();
        app.video_settings.gui_scale = 2;
        app.controls_state.sensitivity = 0.37;
        let snapshot = app.options_snapshot();
        assert_eq!(snapshot.sensitivity, app.controls_state.sensitivity);
        assert_eq!(snapshot.gui_scale, app.video_settings.gui_scale);
        assert_eq!(snapshot.render_distance, app.video_settings.render_distance);
        app.shaders = crate::app_controller::shaders::ShaderPacks::new();
        let mut world = ClientWorld::new();
        let camera = CameraState {
            pos: [3., 66., 15.],
            yaw_rad: 1.,
            pitch_rad: 0.3,
        };
        let input = FrameInput {
            display_width: 1280,
            display_height: 720,
            camera_up: [0., 1., 0.],
            camera_right: [1., 0., 0.],
            ..Default::default()
        };
        let escape = FrameInput {
            escape_pressed: true,
            ..input.clone()
        };
        let mut step =
            |app: &mut ValkyriaAppController, input: &FrameInput| app.update(&mut world, &camera, input, 0.2, 5.);
        app.mode = AppMode::Options { return_session: None };
        let menu = step(&mut app, &input);
        assert!(menu.screen_open && !menu.menu_focus && !menu.lit_entity_batches.is_empty());
        assert_ne!(menu.render_camera_override.unwrap().0, camera.pos);
        let menu = step(&mut app, &escape);
        assert_eq!(menu.world_blur & 255, 7);
        assert!(matches!(app.mode, AppMode::MainMenu));

        let click = |x, y| FrameInput {
            mouse_x_px: x,
            mouse_y_px: y,
            left_click_pressed: true,
            ..input.clone()
        };
        step(&mut app, &click(48., 30.));
        assert!(app.night_menu.panel_open());
        // Outside click on the visible menu must only dismiss the popover.
        step(&mut app, &click(640., 324.));
        assert!(!app.night_menu.panel_open());
        assert!(matches!(app.mode, AppMode::MainMenu));

        app.session_input.overlay.store.prefs.menu_style = valkyria_ui::overlay_state::MenuStyle::Modern;
        // Centers of the Modern Mods and Options buttons at 1280×720, GUI scale 2.
        let mods = step(&mut app, &click(640., 428.));
        assert!(app.session_input.overlay.is_open());
        assert!(mods.screen_open && !mods.menu_focus && mods.screen_batches.is_some());
        let title = step(&mut app, &escape);
        assert!(!app.session_input.overlay.is_open());
        assert!(title.screen_open && matches!(app.mode, AppMode::MainMenu));
        step(&mut app,&click(525., 486.));
        assert!(matches!(app.mode, AppMode::Options { .. }));
        step(&mut app, &escape);
        assert!(matches!(app.mode, AppMode::MainMenu));

        app.mode = AppMode::SelectWorld(Default::default());
        step(&mut app, &input);
        let worlds = step(&mut app, &click(780., 604.));
        assert!(matches!(app.mode, AppMode::CreateWorld(_)));
        let create = step(&mut app, &escape);
        assert!(matches!(app.mode, AppMode::SelectWorld(_)));
        step(&mut app, &escape);
        assert!(matches!(app.mode, AppMode::MainMenu));

        app.mode = AppMode::Multiplayer;
        step(&mut app, &input);
        let list = step(&mut app, &click(640., 604.));
        assert!(matches!(app.mode, AppMode::DirectConnect(_)));
        assert_eq!(list.world_blur & 255, 7);
        let (tx, rx) = std::sync::mpsc::channel();
        app.mode = AppMode::Connecting {
            state: Default::default(),
            host: "localhost".into(),
            port: 25565,
            is_singleplayer: false,
            server_resource_pack_mode: Default::default(),
            server_list_index: None,
            rx,
        };
        tx.send(Err("Test disconnect".into())).unwrap();
        let join = step(&mut app, &input);
        assert!(matches!(app.mode, AppMode::Disconnected { .. }));
        let disconnected = step(&mut app, &input);
        for frame in [worlds, create, list, join, disconnected] {
            assert!(frame.screen_open && !frame.menu_focus);
            assert_eq!(frame.world_blur & 255, 7);
            assert!(
                frame
                    .screen_batches
                    .unwrap()
                    .batches
                    .iter()
                    .all(|(t, _)| *t != valkyria_ui::ScreenTexture::OptionsBackground)
            );
        }
        let (client, send, recv, _connected) = ProtocolClient::in_memory_pair();
        let info = LoginInfo {
            uuid: "00000000-0000-3000-8000-000000000001".into(),
            username: "MenuTest".into(),
        };
        let mut session = GameSession::connect_with_client(
            "127.0.0.1",
            25565,
            client,
            info,
            assets.block_atlas.clone(),
            assets.item_atlas.clone(),
            assets.block_icon_atlas.clone(),
        )
        .unwrap();
        step(&mut app, &input);
        session.set_screen(SessionScreen::PauseMenu);
        session.is_singleplayer = true;
        app.mode = AppMode::Options {
            return_session: Some(Box::new(session)),
        };
        let paused = step(&mut app, &input);
        assert_eq!(paused.render_camera_override.unwrap().0, camera.pos);
        let AppMode::Options {
            return_session: Some(session),
        } = &mut app.mode
        else {
            unreachable!()
        };
        assert_eq!(session.tick_count, 0);
        session.lan_open = true;
        step(&mut app, &input);
        let AppMode::Options {
            return_session: Some(session),
        } = &mut app.mode
        else {
            unreachable!()
        };
        assert_eq!(session.tick_count, 4);
        session.lan_open = false;
        session.is_singleplayer = false;
        send.send(valkyria_protocol::ServerPacket::PlayerPosLook {
            x: 7.,
            y: 64.,
            z: 12.,
            yaw: 80.,
            pitch: 10.,
            flags: 0,
        })
        .unwrap();
        let click = FrameInput {
            forward: true,
            jump: true,
            left_mouse_down: true,
            mouse_x_px: 480.,
            mouse_y_px: 388.,
            left_click_pressed: true,
            ..input.clone()
        };
        let options = step(&mut app, &click);
        assert!(options.sky.is_some() && options.screen_open);
        let (eye, rotation) = options.camera_override.unwrap();
        assert_eq!((eye[0], eye[2]), (7., 12.));
        assert_eq!(rotation, Some((80., 10.)));
        assert!(options.hud_cached.is_none() && options.screen_batches_cached.is_none());
        assert!(options.first_person_verts.is_empty() && options.screen_batches.is_some());
        let session = app.mode.settings().unwrap().1.unwrap();
        assert_eq!(session.tick_count, 8);
        use valkyria_protocol::ClientPacket;
        assert!(!recv.try_iter().any(|packet| matches!(
            packet,
            ClientPacket::Animation | ClientPacket::UseEntity { .. } | ClientPacket::PlayerDigging { .. }
        )));
        assert_eq!((session.physics.pos_x, session.physics.pos_z), (7., 12.));
        assert!(matches!(
            app.mode,
            AppMode::VideoSettings {
                return_session: Some(_)
            }
        ));
        let video = step(&mut app, &escape);
        assert_eq!(video.world_blur & 255, 7);
        assert_eq!(app.mode.settings().unwrap().1.unwrap().tick_count, 12);
        assert!(matches!(
            app.mode,
            AppMode::Options {
                return_session: Some(_)
            }
        ));
        step(&mut app, &escape);
        assert!(matches!(app.mode, AppMode::InGame(_)));
        let AppMode::InGame(session) = &mut app.mode else {
            unreachable!()
        };
        session.set_screen(SessionScreen::None);
        let ticks = session.tick_count;
        let paused_online = step(&mut app, &escape);
        assert!(paused_online.screen_open);
        step(&mut app, &input);
        let AppMode::InGame(session) = &mut app.mode else {
            unreachable!()
        };
        assert!(session.is_pause_menu_open());
        assert_eq!(session.tick_count, ticks + 8);
        session.pause_style = None;
        let res = ScaledResolution::new(1280, 720, 2, false);
        let pause = |session: &GameSession| {
            session
                .build_screen_batches_cached_with_post_doll(res, 0., 0.)
                .1
                .unwrap()
        };
        let pack = pause(session).0;
        let style = valkyria_ui::options_view::ButtonStyle {
            modern: true,
            glass: false,
            accent: [1.; 4],
            fill: [0.2, 0.3, 0.4, 1.],
        };
        session.pause_style = Some(style);
        let (custom, batches) = pause(session);
        assert_ne!(custom, pack);
        assert_eq!(custom, pause(session).0);
        assert!(
            batches
                .batches
                .iter()
                .any(|(_, draw)| draw.vertices.iter().any(|v| v.color == style.fill))
        );
        session.pause_style.as_mut().unwrap().fill[3] = 0.5;
        assert_ne!(custom, pause(session).0);
    }
}
