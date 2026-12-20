//! Video options, shader packs and shader options.

use super::open_folder_in_os;
use crate::app_controller::{ActiveDragControl, AppMode, ValkyriaAppController, apply_video_settings_to_session};
use valkyria_render::FrameInput;
use valkyria_ui::settings_screens::{
    VideoOption, VideoSettingsAction, build_video_settings_screen, video_settings_click_at, video_slider_drag_value,
};
use valkyria_ui::shader_screens::{
    ShaderOptionsAction, ShadersScreenAction, build_shader_options_screen, build_shaders_screen,
    shader_options_click_at, shaders_screen_click_at,
};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches};

impl ValkyriaAppController {
    pub(super) fn update_video_settings(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let mut back = input.escape_pressed;
        let mut video_action: Option<VideoSettingsAction> = None;
        if input.left_click_pressed {
            if let Some(action) = video_settings_click_at(res, &self.video_settings, input.mouse_x_px, input.mouse_y_px)
            {
                self.menu_audio.play_ui_click();
                match action {
                    VideoSettingsAction::SetRenderDistance(_) => {
                        self.active_drag = Some(ActiveDragControl::VideoSlider(VideoOption::RenderDistance));
                    }
                    VideoSettingsAction::SetMaxFramerate(_) => {
                        self.active_drag = Some(ActiveDragControl::VideoSlider(VideoOption::FramerateLimit));
                    }
                    VideoSettingsAction::SetGamma(_) => {
                        self.active_drag = Some(ActiveDragControl::VideoSlider(VideoOption::Gamma));
                    }
                    VideoSettingsAction::SetMipmapLevels(_) => {
                        self.active_drag = Some(ActiveDragControl::VideoSlider(VideoOption::MipmapLevels));
                    }
                    _ => {}
                }
                video_action = Some(action);
            }
        } else if input.left_mouse_down
            && let Some(ActiveDragControl::VideoSlider(option)) = self.active_drag
        {
            video_action = video_slider_drag_value(res, option, input.mouse_x_px);
        }

        let mut open_shaders = false;
        if let Some(action) = video_action {
            if action == VideoSettingsAction::Done {
                back = true;
            } else if action == VideoSettingsAction::OpenShaders {
                open_shaders = true;
            } else {
                let reload_chunks_needed = matches!(action, VideoSettingsAction::ToggleBlockAlternatives(_));
                self.video_settings.apply(action);
                if reload_chunks_needed {
                    self.pending_reload_all_chunks = true;
                }
                self.persist_options();
            }
        }
        let batches = build_video_settings_screen(res, &self.video_settings, input.mouse_x_px, input.mouse_y_px);
        if open_shaders {
            self.active_drag = None;
            let return_session = self.mode.take_settings_session();
            let sh_state = self.build_shaders_screen_state();
            self.mode = AppMode::Shaders {
                state: sh_state,
                return_session,
            };
        } else if back {
            self.active_drag = None;
            let mut return_session = self.mode.take_settings_session();
            if let Some(session) = return_session.as_deref_mut() {
                apply_video_settings_to_session(session, self.fov_deg, &self.video_settings, &self.vanilla_options);
                self.send_client_settings(session);
            }
            self.mode = AppMode::Options { return_session };
        }
        batches
    }

    pub(super) fn update_shaders(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::Shaders { state, .. } = &mut self.mode else {
            unreachable!("expected Shaders")
        };
        let mut back = input.escape_pressed;
        let mut open_opts = false;
        let mut select_action: Option<Option<String>> = None;
        let mut do_reload = false;
        if !back {
            if input.scroll_delta != 0 {
                state.scroll_by((-input.scroll_delta * 20) as f32, res);
            }
            if input.left_click_pressed
                && let Some(action) = shaders_screen_click_at(res, state, input.mouse_x_px, input.mouse_y_px)
            {
                self.menu_audio.play_ui_click();
                match action {
                    ShadersScreenAction::SelectOff => {
                        select_action = Some(None);
                    }
                    ShadersScreenAction::SelectPack(idx) => {
                        if let Some(item) = state.packs.get(idx) {
                            select_action = Some(Some(item.id.clone()));
                        }
                    }
                    ShadersScreenAction::OpenFolder => {
                        open_folder_in_os(&self.shaders.directory);
                    }
                    ShadersScreenAction::OpenShaderOptions => {
                        open_opts = true;
                    }
                    ShadersScreenAction::Reload => {
                        do_reload = true;
                    }
                    ShadersScreenAction::Done => {
                        back = true;
                    }
                }
            }
        }
        let batches = build_shaders_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        let cur_dim = match &self.mode {
            AppMode::Shaders {
                return_session: Some(s),
                ..
            } => s.dimension as i8,
            _ => 0,
        };
        if let Some(selection) = select_action {
            self.select_shader_pack(selection.as_deref(), cur_dim);
            let refreshed = self.build_shaders_screen_state();
            if let AppMode::Shaders { state, .. } = &mut self.mode {
                let prev_scroll = state.scroll_offset;
                *state = refreshed;
                state.scroll_offset = prev_scroll;
            }
        } else if do_reload {
            self.reload_shader_pack(cur_dim);
            let refreshed = self.build_shaders_screen_state();
            if let AppMode::Shaders { state, .. } = &mut self.mode {
                *state = refreshed;
            }
        }
        if open_opts && let Some(opts_state) = self.build_shader_options_screen_state() {
            let return_session = self.mode.take_settings_session();
            self.mode = AppMode::ShaderOptions {
                state: opts_state,
                return_session,
            };
        } else if back {
            let mut return_session = self.mode.take_settings_session();
            if let Some(session) = return_session.as_deref_mut() {
                session.shaders_active = self.shaders.enabled();
            }
            self.mode = AppMode::VideoSettings { return_session };
        }
        batches
    }

    pub(super) fn update_shader_options(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::ShaderOptions { state, .. } = &mut self.mode else {
            unreachable!("expected ShaderOptions")
        };
        let mut back = input.escape_pressed;
        if !back {
            if input.scroll_delta != 0 {
                state.scroll_by((-input.scroll_delta * 20) as f32, res);
            }
            if input.left_click_pressed
                && let Some(action) = shader_options_click_at(res, state, input.mouse_x_px, input.mouse_y_px)
            {
                self.menu_audio.play_ui_click();
                match action {
                    ShaderOptionsAction::CycleProfile => {
                        state.cycle_profile();
                    }
                    ShaderOptionsAction::ResetDefaults => {
                        state.reset_defaults();
                    }
                    ShaderOptionsAction::CycleOption(idx) => {
                        if let Some(option) = state.options.get_mut(idx) {
                            option.cycle_next();
                            state.active_profile_index = None;
                            state.dirty = true;
                        }
                    }
                    ShaderOptionsAction::Done => {
                        back = true;
                    }
                }
            }
        }
        let batches = build_shader_options_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        if back {
            let prev = std::mem::replace(&mut self.mode, AppMode::MainMenu);
            let (finished_state, return_session) = match prev {
                AppMode::ShaderOptions { state, return_session } => (Some(state), return_session),
                _ => (None, None),
            };
            if let Some(shader_settings) = finished_state
                && shader_settings.dirty
            {
                let dimension = return_session.as_deref().map_or(0, |s| s.dimension as i8);
                self.apply_shader_options(&shader_settings, dimension);
            }
            let sh_state = self.build_shaders_screen_state();
            self.mode = AppMode::Shaders {
                state: sh_state,
                return_session,
            };
        }
        batches
    }
}
