//! Options hub, skin layers and chat preferences.

use crate::app_controller::{ActiveDragControl, AppMode, ValkyriaAppController, apply_video_settings_to_session};
use valkyria_protocol::ClientSettings;
use valkyria_render::FrameInput;
use valkyria_ui::extra_menus::{
    ChatOptionControl, ChatOptionsAction, SkinCustomizationAction, build_chat_options_screen,
    build_skin_customization_screen, chat_option_rect, chat_options_click_at, skin_customization_click_at,
};
use valkyria_ui::menus::{
    OptionsAction, OptionsControl, OptionsDifficultyMode, build_options_menu_ex, options_click_at_ex,
    options_control_rect, ratio_to_fov, slider_ratio_at,
};
use valkyria_ui::resource_pack_and_lang_screens::LanguageScreenState;
use valkyria_ui::{ScaledResolution, ScreenDrawBatches};

impl ValkyriaAppController {
    pub(super) fn update_skin_customization(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::SkinCustomization { state, .. } = &mut self.mode else {
            unreachable!("expected SkinCustomization")
        };
        let mut done = input.escape_pressed;
        let mut skin_changed = false;
        if input.left_click_pressed
            && let Some(action) = skin_customization_click_at(res, state, input.mouse_x_px, input.mouse_y_px)
        {
            self.menu_audio.play_ui_click();
            if action == SkinCustomizationAction::Done {
                done = true;
            } else {
                state.apply(action);
                self.skin_state = *state;
                skin_changed = true;
            }
        }
        let mask = state.bitmask();
        let batches = build_skin_customization_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        if skin_changed {
            self.persist_options();
            // Exact vanilla `GuiCustomizeSkin.java:67`: send `C15` immediately on every toggle!
            let settings = ClientSettings {
                displayed_skin_parts: mask,
                ..self.current_client_settings()
            };
            if let AppMode::SkinCustomization {
                return_session: Some(ref mut session),
                ..
            } = self.mode
            {
                session.self_skin_parts = mask;
                Self::publish_client_settings(session, settings);
            }
        }
        if done {
            let mut return_session = self.mode.take_settings_session();
            if let Some(session) = return_session.as_deref_mut() {
                let settings = ClientSettings {
                    displayed_skin_parts: mask,
                    ..self.current_client_settings()
                };
                session.self_skin_parts = mask;
                Self::publish_client_settings(session, settings);
            }
            self.mode = AppMode::Options { return_session };
        }
        batches
    }

    pub(super) fn update_chat_options(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::ChatOptions { state, .. } = &mut self.mode else {
            unreachable!("expected ChatOptions")
        };
        let mut done = input.escape_pressed;
        let mut chat_changed = false;
        if input.left_click_pressed {
            if let Some(action) = chat_options_click_at(res, state, input.mouse_x_px, input.mouse_y_px) {
                self.menu_audio.play_ui_click();
                match action {
                    ChatOptionsAction::Done => done = true,
                    ChatOptionsAction::SetOpacity(_) => {
                        self.active_drag = Some(ActiveDragControl::ChatSlider(ChatOptionControl::Opacity));
                        state.apply(action);
                        chat_changed = true;
                    }
                    ChatOptionsAction::SetScale(_) => {
                        self.active_drag = Some(ActiveDragControl::ChatSlider(ChatOptionControl::Scale));
                        state.apply(action);
                        chat_changed = true;
                    }
                    ChatOptionsAction::SetFocusedHeight(_) => {
                        self.active_drag = Some(ActiveDragControl::ChatSlider(ChatOptionControl::FocusedHeight));
                        state.apply(action);
                        chat_changed = true;
                    }
                    ChatOptionsAction::SetUnfocusedHeight(_) => {
                        self.active_drag = Some(ActiveDragControl::ChatSlider(ChatOptionControl::UnfocusedHeight));
                        state.apply(action);
                        chat_changed = true;
                    }
                    ChatOptionsAction::SetWidth(_) => {
                        self.active_drag = Some(ActiveDragControl::ChatSlider(ChatOptionControl::Width));
                        state.apply(action);
                        chat_changed = true;
                    }
                    other => {
                        state.apply(other);
                        chat_changed = true;
                    }
                }
            }
        } else if input.left_mouse_down
            && let Some(ActiveDragControl::ChatSlider(control)) = self.active_drag
        {
            let (slider_left, _, slider_width, _) = chat_option_rect(res, control);
            let mouse_gui_x = input.mouse_x_px / (res.scale_factor.max(1) as f32);
            let ratio = slider_ratio_at(mouse_gui_x, slider_left, slider_width);
            let action = match control {
                ChatOptionControl::Opacity => Some(ChatOptionsAction::SetOpacity(ratio)),
                ChatOptionControl::Scale => Some(ChatOptionsAction::SetScale(ratio)),
                ChatOptionControl::FocusedHeight => Some(ChatOptionsAction::SetFocusedHeight(ratio)),
                ChatOptionControl::UnfocusedHeight => Some(ChatOptionsAction::SetUnfocusedHeight(ratio)),
                ChatOptionControl::Width => Some(ChatOptionsAction::SetWidth(ratio)),
                _ => None,
            };
            if let Some(slider_action) = action {
                state.apply(slider_action);
                chat_changed = true;
            }
        }
        if chat_changed {
            self.chat_options = *state;
        }
        let batches = build_chat_options_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        if chat_changed {
            self.persist_options();
        }
        if done {
            self.active_drag = None;
            let mut return_session = self.mode.take_settings_session();
            if let Some(session) = return_session.as_deref_mut() {
                self.send_client_settings(session);
            }
            self.mode = AppMode::Options { return_session };
        }
        batches
    }

    fn change_difficulty(&mut self, requested: u8) -> bool {
        let AppMode::Options {
            return_session: Some(session),
        } = &mut self.mode
        else {
            return false;
        };
        if !session.is_singleplayer {
            return false;
        }
        let difficulty = if session.is_hardcore { 3 } else { requested.min(3) };
        session.difficulty = difficulty;
        self.vanilla_options.difficulty = difficulty;
        if session.is_hardcore {
            return false;
        }
        if let Some(server) = &self.integrated_server {
            server.set_difficulty(difficulty);
        }
        true
    }

    pub(super) fn update_options(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let mut done = false;
        let mut changed = false;
        let mut target_page = None;
        // Exact `GuiOptions.java:52-79`:
        // - Main Menu (`return_session == None`): NO Difficulty button (shows Realms Notifications)
        // - In-Game Singleplayer (non-Hardcore): Difficulty + Lock button
        // - In-Game Multiplayer or Hardcore: disabled Difficulty (no lock icon)
        let difficulty_mode = match &self.mode {
            AppMode::Options {
                return_session: Some(session),
            } => {
                if session.is_singleplayer && !session.is_hardcore {
                    OptionsDifficultyMode::SingleplayerUnlocked
                } else {
                    OptionsDifficultyMode::DisabledNoLock
                }
            }
            _ => OptionsDifficultyMode::Hidden,
        };
        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            done = true;
        } else if input.left_click_pressed {
            if let Some(action) = options_click_at_ex(
                res,
                &self.options_snapshot(),
                input.mouse_x_px,
                input.mouse_y_px,
                difficulty_mode,
            ) {
                self.menu_audio.play_ui_click();
                match action {
                    OptionsAction::SetFov(fov_deg) => {
                        self.active_drag = Some(ActiveDragControl::OptionsSlider(OptionsControl::FovSlider));
                        self.fov_deg = fov_deg;
                        changed = true;
                    }
                    OptionsAction::ToggleRealmsNotifications(enabled) => {
                        self.vanilla_options.realms_notifications = enabled;
                        changed = true;
                    }
                    OptionsAction::ToggleSnooper(enabled) => {
                        self.vanilla_options.snooper_enabled = enabled;
                        changed = true;
                    }
                    OptionsAction::SuperSecretSettings | OptionsAction::LockDifficulty => {}
                    OptionsAction::CycleDifficulty(requested) => {
                        changed = self.change_difficulty(requested);
                    }
                    OptionsAction::OpenSounds => target_page = Some('m'),
                    OptionsAction::OpenVideoSettings => target_page = Some('v'),
                    OptionsAction::OpenControls => target_page = Some('k'),
                    OptionsAction::OpenLanguage => target_page = Some('l'),
                    OptionsAction::OpenResourcePacks => target_page = Some('r'),
                    OptionsAction::OpenSkinCustomization => target_page = Some('s'),
                    OptionsAction::OpenChatSettings => target_page = Some('c'),
                    OptionsAction::Done => done = true,
                }
            }
        } else if input.left_mouse_down
            && let Some(ActiveDragControl::OptionsSlider(control)) = self.active_drag
        {
            let (slider_left, _, slider_width, _) = options_control_rect(res, control);
            let mouse_gui_x = input.mouse_x_px / (res.scale_factor.max(1) as f32);
            let ratio = slider_ratio_at(mouse_gui_x, slider_left, slider_width);
            if control == OptionsControl::FovSlider {
                self.fov_deg = ratio_to_fov(ratio);
                changed = true;
            }
        }
        // Keyboard shortcuts on Options screen for jumping directly to sub-screens (V=Video, K=Controls, M=Music&Sounds, R=ResourcePacks, L=Language, S=Skin, C=Chat)
        for &ch in &input.typed_chars {
            let shortcut = ch.to_ascii_lowercase();
            if matches!(shortcut, 'v' | 'k' | 'm' | 'r' | 'l' | 's' | 'c') {
                target_page = Some(shortcut);
            }
        }
        if changed {
            self.persist_options();
        }
        let batches = build_options_menu_ex(
            res,
            &self.options_snapshot(),
            input.mouse_x_px,
            input.mouse_y_px,
            difficulty_mode,
        );
        if done {
            self.active_drag = None;
            let prev = std::mem::replace(&mut self.mode, AppMode::MainMenu);
            if let AppMode::Options {
                return_session: Some(mut session),
            } = prev
            {
                apply_video_settings_to_session(
                    &mut session,
                    self.fov_deg,
                    &self.video_settings,
                    &self.vanilla_options,
                );
                self.send_client_settings(&mut session);
                self.mode = AppMode::InGame(session);
            }
        } else if let Some(key) = target_page {
            self.active_drag = None;
            let return_session = self.mode.take_settings_session();
            self.mode = match key {
                'v' => AppMode::VideoSettings { return_session },
                'k' => {
                    self.controls_state.listening_index = None;
                    AppMode::Controls { return_session }
                }
                'm' => AppMode::Sounds { return_session },
                's' => AppMode::SkinCustomization {
                    state: self.skin_state,
                    return_session,
                },
                'c' => AppMode::ChatOptions {
                    state: self.chat_options,
                    return_session,
                },
                'r' => AppMode::ResourcePacks {
                    state: self.build_resource_packs_state(),
                    return_session,
                },
                _ => AppMode::Language {
                    state: LanguageScreenState::from_languages(
                        &self.available_languages,
                        &self.vanilla_options.lang,
                        self.vanilla_options.force_unicode_font,
                    ),
                    return_session,
                    return_to_main_menu: false,
                },
            };
        }
        batches
    }
}
