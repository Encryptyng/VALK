//! Screen dispatch for the title menu, world selection, server browser and settings.
//! Each handler owns its input, transitions and drawing. The title alone renders a world.

mod connection;
mod controls;
mod input;
mod keycodes;
mod options;
mod resources;
mod servers;
mod video;
mod world_options;
mod worlds;

pub(crate) use input::apply_gui_text_field_input;
#[cfg(test)]
pub(crate) use input::{compute_slot_scrollbar_thumb, scrollbar_drag_scroll_offset};
pub(crate) use keycodes::lwjgl_keycode_to_winit_code;
#[cfg(test)]
pub(crate) use keycodes::{lwjgl_name_to_winit_code, winit_code_to_lwjgl_name};
#[cfg(test)]
pub(crate) use servers::multiplayer_row_icon_play_hit;
pub(crate) use worlds::{existing_save_folder_names, serialize_customize_world_json, serialize_flat_world_preset};

use crate::app_controller::{AppMode, ValkyriaAppController};
use valkyria_render::{FrameExtras, FrameInput};
use valkyria_ui::ScaledResolution;
use valkyria_ui::menus::{MainMenuAction, title_action_at};
use valkyria_ui::resource_pack_and_lang_screens::LanguageScreenState;
use valkyria_world::ClientWorld;
use std::path::Path;

/// Opens a directory in the OS file manager (creating it first if missing).
fn open_folder_in_os(dir: &Path) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        log::warn!("Failed to create folder {:?}: {}", dir, e);
        return;
    }
    let abs = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    #[cfg(target_os = "windows")]
    {
        // Strip extended-length `\\?\` prefix so Windows Explorer accepts the path cleanly.
        let s = abs.to_string_lossy();
        let cleaned = s.strip_prefix(r"\\?\").unwrap_or(&s);
        let _ = std::process::Command::new("explorer").arg(cleaned).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(&abs).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(&abs).spawn();
    }
}

impl ValkyriaAppController {
    pub(crate) fn update_menu_mode_into(
        &mut self,
        world: &mut ClientWorld,
        input: &FrameInput,
        res: ScaledResolution,
        pending_clipboard: &mut Option<String>,
    ) -> FrameExtras {
        let batches = match self.mode {
            AppMode::InGame(_) => unreachable!("in-game input is handled by the active session"),
            AppMode::MainMenu => return self.update_main_menu(world, input, res, pending_clipboard),
            AppMode::SelectWorld(..) => self.update_select_world(world, input, res),
            AppMode::ConfirmDeleteWorld { .. } => self.update_confirm_delete_world(input, res),
            AppMode::CreateWorld(..) => self.update_create_world(world, input, res, pending_clipboard),
            AppMode::RenameWorld { .. } => self.update_rename_world(input, res, pending_clipboard),
            AppMode::CreateFlatWorld { .. } => self.update_create_flat_world(input, res, pending_clipboard),
            AppMode::CustomizeWorld { .. } => self.update_customize_world(input, res),
            AppMode::DirectConnect(..) => self.update_direct_connect(world, input, res, pending_clipboard),
            AppMode::Connecting { .. } => self.update_connecting(input, res),
            AppMode::Disconnected { .. } => self.update_disconnected(input, res),
            AppMode::Multiplayer => self.update_multiplayer(world, input, res),
            AppMode::ConfirmDeleteServer { .. } => self.update_confirm_delete_server(input, res),
            AppMode::AddServer { .. } => self.update_add_server(input, res, pending_clipboard),
            AppMode::ShareToLan { .. } => self.update_share_to_lan(input, res),
            AppMode::SkinCustomization { .. } => self.update_skin_customization(input, res),
            AppMode::ChatOptions { .. } => self.update_chat_options(input, res),
            AppMode::Options { .. } => self.update_options(input, res),
            AppMode::VideoSettings { .. } => self.update_video_settings(input, res),
            AppMode::Shaders { .. } => self.update_shaders(input, res),
            AppMode::ShaderOptions { .. } => self.update_shader_options(input, res),
            AppMode::Controls { .. } => self.update_controls(input, res),
            AppMode::Sounds { .. } => self.update_sounds(input, res),
            AppMode::ResourcePacks { .. } => self.update_resource_packs(input, res),
            AppMode::Language { .. } => self.update_language(input, res),
        };
        FrameExtras {
            screen_open: true,
            screen_batches: Some(batches),
            ..FrameExtras::default()
        }
    }

    fn title_mods(&mut self, world: &mut ClientWorld, input: &FrameInput, res: ScaledResolution) -> FrameExtras {
        use valkyria_ui::overlay_state::{OverlayMode, OverlayTelemetry};
        let mut frame = self.night_frame(world, res, input, false);
        let state = &mut self.session_input;
        let prefs = &state.overlay.store.prefs;
        if prefs.blur_menu_backdrop() && state.overlay.mode == OverlayMode::Menu && !self.shaders.enabled() {
            frame.world_blur = valkyria_render::post_process::gui_blur(0, prefs.menu_style.backdrop_radius(res.display_height));
        }
        let prefs_key = state.overlay.store.keybinds.zoom.clone();
        let mut telemetry = OverlayTelemetry {
            elapsed_secs: self.elapsed_secs,
            username: self.username.clone(),
            key_w: input.forward, key_a: input.left, key_s: input.back, key_d: input.right,
            key_space: input.jump, key_lmb: input.left_mouse_down, key_rmb: input.right_mouse_down,
            zoom_held: input.held_key_names.contains(&prefs_key),
            profile_skin: Some(crate::night_menu::PROFILE_ICON),
            ..Default::default()
        };
        state.overlay.populate_counter_icons(&mut telemetry, |id| {
            crate::item_icons::to_slot_item(&valkyria_nbt::ItemStack::new(id, 1, 0),
                &self.block_atlas, &self.item_atlas, Some(&self.block_icon_atlas))
        });
        let font = state.modern_font.as_deref();
        if let Some(cached) = valkyria_ui::overlay_ui::build_retained_catalog(
            &mut state.overlay, &mut state.overlay_ui, &telemetry, res,
            [input.mouse_x_px, input.mouse_y_px], font,
        ) {
            frame.screen_batches = None;
            frame.screen_batches_cached = Some(cached);
        } else {
            frame.screen_batches = Some(valkyria_ui::overlay_ui::build_overlay_full_batches(
                &mut state.overlay, &mut state.overlay_ui, &telemetry, res,
                input.mouse_x_px, input.mouse_y_px, font,
            ));
        }
        frame
    }

    fn update_main_menu(
        &mut self,
        world: &mut ClientWorld,
        input: &FrameInput,
        res: ScaledResolution,
        pending_clipboard: &mut Option<String>,
    ) -> FrameExtras {
        let state = &mut self.session_input;
        if state.overlay.is_open() {
            if state.overlay.capturing_keybind.is_none() && input.was_key_pressed(&state.overlay.store.keybinds.open_menu) {
                state.overlay.close();
            } else if let Some(text) = state.menu_input(input, &input.typed_chars, self.elapsed_secs, "") {
                *pending_clipboard = Some(text);
            }
            let open = state.overlay.is_open();
            state.overlay.maybe_flush_save(&state.overlay_path, self.elapsed_secs, !open);
            if open {
                return self.title_mods(world, input, res);
            }
            // Consume the closing click before it reaches the scene or the title buttons.
            let mut released = input.clone();
            released.left_click_pressed = false;
            return self.night_title(world, res, &released);
        }
        if self.night_menu.panel_open() {
            return self.night_title(world, res, input);
        }
        let mut quit = false;
        if input.left_click_pressed
            && let Some(action) = (if self.night_menu.uses_cinema_menu() {
                valkyria_ui::menus::cinema_action_at(res, input.mouse_x_px, input.mouse_y_px)
            } else if self.night_menu.launcher_layout(state.overlay.store.prefs.menu_style) {
                valkyria_ui::menus::launcher_action_at(res,input.mouse_x_px,input.mouse_y_px)
            } else {
                title_action_at(state.overlay.store.prefs.menu_style, res, input.mouse_x_px, input.mouse_y_px)
            })
        {
            self.menu_audio.play_ui_click();
            match action {
                MainMenuAction::Mods => {
                    state.overlay.opened_at = Some(self.elapsed_secs);
                    state.overlay.active_mod_settings = None;
                    state.overlay.page = valkyria_ui::overlay_state::OverlayPage::Mods;
                    state.overlay.open_menu();
                    return self.title_mods(world, input, res);
                }
                MainMenuAction::Singleplayer => {
                    self.open_select_world();
                }
                MainMenuAction::Multiplayer => {
                    self.multiplayer_scroll = 0;
                    self.mp_last_click_row = None;
                    self.mode = AppMode::Multiplayer;
                    self.refresh_server_pings();
                }
                MainMenuAction::Options => {
                    self.mode = AppMode::Options { return_session: None };
                }
                MainMenuAction::Language => {
                    self.mode = AppMode::Language {
                        state: LanguageScreenState::from_languages(
                            &self.available_languages,
                            &self.vanilla_options.lang,
                            self.vanilla_options.force_unicode_font,
                        ),
                        return_session: None,
                        return_to_main_menu: true,
                    };
                }
                MainMenuAction::Quit => {
                    self.shutdown_integrated_server();
                    quit = true;
                }
            }
        }
        let mut frame = self.night_title(world, res, input);
        frame.quit_requested = quit;
        frame
    }
}
