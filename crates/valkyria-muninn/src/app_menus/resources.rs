//! Resource pack selection and language changes.

use super::open_folder_in_os;
use crate::app_controller::{AppMode, ValkyriaAppController};
use valkyria_assets::i18n::I18n;
use valkyria_render::FrameInput;
use valkyria_ui::resource_pack_and_lang_screens::{
    LanguageAction, ResourcePacksAction, build_language_screen, build_resource_packs_screen, language_click_at,
    resource_packs_click_at,
};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches};

impl ValkyriaAppController {
    pub(super) fn update_resource_packs(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::ResourcePacks { state, .. } = &mut self.mode else {
            unreachable!("expected ResourcePacks")
        };
        let mut back = input.escape_pressed;
        let mut done_selected: Option<Vec<String>> = None;
        if !back {
            if input.scroll_delta != 0 {
                state.handle_mouse_wheel(res, input.mouse_x_px, input.mouse_y_px, input.scroll_delta as f32);
            }
            if input.left_click_pressed {
                if let Some(action) = resource_packs_click_at(res, state, input.mouse_x_px, input.mouse_y_px) {
                    self.menu_audio.play_ui_click();
                    match action {
                        ResourcePacksAction::OpenFolder => {
                            open_folder_in_os(&crate::paths().packs);
                        }
                        ResourcePacksAction::Done(selected_names) => {
                            done_selected = Some(selected_names);
                            back = true;
                        }
                        ResourcePacksAction::Changed => {}
                    }
                }
            } else if input.left_mouse_down {
                state.handle_mouse_drag(res, input.mouse_y_px);
            } else {
                state.handle_mouse_release();
            }
        }
        let packs_changed = state.changed;
        let batches = build_resource_packs_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        if let Some(selected_names) = done_selected {
            self.selected_resource_packs = selected_names;
            self.persist_options();
            if packs_changed {
                self.pending_reload_packs = Some(self.build_active_pack_stack_paths());
                self.pending_reload_all_chunks = true;
            }
        }
        if back {
            let return_session = self.mode.take_settings_session();
            self.mode = AppMode::Options { return_session };
        }
        batches
    }

    pub(super) fn update_language(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::Language { state, .. } = &mut self.mode else {
            unreachable!("expected Language")
        };
        let mut back = input.escape_pressed;
        let mut selected_lang: Option<String> = None;
        let mut unicode_toggle: Option<bool> = None;
        if !back {
            if input.scroll_delta != 0 {
                state.handle_mouse_wheel(res, input.scroll_delta as f32);
            }
            if input.left_click_pressed {
                if let Some(action) = language_click_at(res, state, input.mouse_x_px, input.mouse_y_px) {
                    self.menu_audio.play_ui_click();
                    match action {
                        LanguageAction::SelectLanguage(code) => selected_lang = Some(code),
                        LanguageAction::ToggleForceUnicode(v) => unicode_toggle = Some(v),
                        LanguageAction::Done => back = true,
                    }
                }
            } else if input.left_mouse_down {
                state.handle_mouse_drag(res, input.mouse_y_px);
            } else {
                state.handle_mouse_release();
            }
        }
        let batches = build_language_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        if let Some(code) = selected_lang {
            self.vanilla_options.lang = code.clone();
            let pack_stack = self.build_active_pack_stack();
            self.i18n = I18n::load_language(
                &self.client_jar_path,
                Some(crate::paths().assets.as_path()),
                pack_stack.as_ref(),
                &code,
            );
            valkyria_ui::i18n_bridge::set_ui_translations(self.i18n.entries().clone());
            self.sync_force_unicode_font();
            log::info!(
                "Loaded I18n language '{}' ({} keys, active_packs={})",
                self.i18n.active_lang(),
                self.i18n.len(),
                pack_stack.as_ref().map(|s| s.overlays().len()).unwrap_or(0),
            );
            self.persist_options();
            // Send `C15 ClientSettings` immediately with updated locale when in-game!
            let settings = self.current_client_settings();
            if let AppMode::Language {
                return_session: Some(ref mut session),
                ..
            } = self.mode
            {
                Self::publish_client_settings(session, settings);
            }
        }
        if let Some(force_unicode) = unicode_toggle {
            self.vanilla_options.force_unicode_font = force_unicode;
            self.sync_force_unicode_font();
            self.persist_options();
        }
        if back {
            let prev = std::mem::replace(&mut self.mode, AppMode::MainMenu);
            let (return_session, to_main) = match prev {
                AppMode::Language {
                    return_session,
                    return_to_main_menu,
                    ..
                } => (return_session, return_to_main_menu),
                _ => (None, false),
            };
            if to_main && return_session.is_none() {
                self.mode = AppMode::MainMenu;
            } else {
                self.mode = AppMode::Options { return_session };
            }
        }
        batches
    }
}
