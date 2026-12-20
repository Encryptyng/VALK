//! Apply and persist controls, graphics, sound, language and client settings.

use super::ValkyriaAppController;
use crate::app_menus::lwjgl_keycode_to_winit_code;
use crate::session::GameSession;
use crate::singleplayer_sim::save_options;
use valkyria_assets::i18n::LanguageInfo;
use valkyria_audio::live_engine::LiveSoundEngine;
use valkyria_core::SoundCategory;
use valkyria_protocol::ClientSettings;
use valkyria_render::LiveKeyBindings;
use valkyria_settings::{CloudMode, ModelPart, VanillaOptions};
use valkyria_ui::extra_menus::{ChatOptionsState, ChatVisibility, SkinCustomizationState};
use valkyria_ui::menus::OptionsSliderValues;
use valkyria_ui::resource_pack_and_lang_screens::LanguageEntry;
use valkyria_ui::settings_screens::{SoundSettingsValues, VideoSettingsValues};

/// Converts discovered asset-layer [`LanguageInfo`] entries into UI [`LanguageEntry`] rows
/// for `GuiLanguage` (`LanguageScreenState::from_languages` / `set_languages`).
pub(crate) fn language_infos_to_ui(infos: &[LanguageInfo]) -> Vec<LanguageEntry> {
    infos
        .iter()
        .map(|l| LanguageEntry::new(l.code.clone(), l.name.clone(), l.region.clone(), l.bidirectional))
        .collect()
}

/// Builds a real wire [`ClientSettings`] (`C15`) snapshot from persisted [`VanillaOptions`].
pub(crate) fn client_settings_from_vanilla_options(saved: &VanillaOptions) -> ClientSettings {
    ClientSettings {
        locale: saved.lang.clone(),
        view_distance: saved.render_distance.clamp(2, 32) as i8,
        chat_mode: saved.chat_visibility.min(2) as i8,
        chat_colors: saved.chat_colors,
        displayed_skin_parts: saved.model_parts_bitmask(),
    }
}

/// These are session-only limits. Never write the budget back to options.txt.
fn effective_effects(clouds: CloudMode, particles: u8, weak_gpu: bool) -> (CloudMode, u8) {
    let clouds = match (weak_gpu, clouds) {
        (true, CloudMode::Fancy) => CloudMode::Fast,
        _ => clouds,
    };
    (clouds, particles.clamp(u8::from(weak_gpu), 2))
}

/// Synchronizes live gameplay and video settings from `VanillaOptions` / `VideoSettingsValues`
/// onto an active [`GameSession`] (called on session init, Video Settings close, and each frame).
pub(crate) fn apply_video_settings_to_session(
    session: &mut GameSession,
    fov_deg: f32,
    video: &VideoSettingsValues,
    vanilla: &VanillaOptions,
) {
    session.camera_fx.bob_view = video.view_bobbing;
    session.base_fov_deg = fov_deg;
    session.gui_scale_setting = video.gui_scale;
    session.gamma_setting = video.gamma;
    let (clouds, particles) = effective_effects(
        vanilla.render_clouds,
        vanilla.particles,
        valkyria_render::hardware::weak_gpu_mode_env(),
    );
    match clouds {
        CloudMode::Off => {
            session.clouds_enabled = false;
            session.fancy_clouds = false;
        }
        CloudMode::Fast => {
            session.clouds_enabled = true;
            session.fancy_clouds = false;
        }
        CloudMode::Fancy => {
            session.clouds_enabled = true;
            session.fancy_clouds = true;
        }
    }
    session.particle_setting = particles;
}

/// Build the same C15 payload for a menu change, a render-distance shortcut or a new connection.
pub(super) fn live_settings_packet(
    vanilla: &VanillaOptions,
    video: &VideoSettingsValues,
    chat: &ChatOptionsState,
    skin: &SkinCustomizationState,
) -> ClientSettings {
    ClientSettings {
        locale: vanilla.lang.clone(),
        view_distance: video.render_distance as i8,
        chat_mode: match chat.visibility {
            ChatVisibility::Full => 0,
            ChatVisibility::System => 1,
            ChatVisibility::Hidden => 2,
        },
        chat_colors: chat.colors,
        displayed_skin_parts: skin.bitmask(),
    }
}

pub(super) fn load_sound_settings(saved: &VanillaOptions) -> SoundSettingsValues {
    let mut values = SoundSettingsValues::default();
    for category in SoundCategory::ALL {
        if let Some(&volume) = saved.sound_categories.get(&category) {
            values.set_volume(category, volume);
        }
    }
    values
}

fn store_sound_settings(saved: &mut VanillaOptions, values: &SoundSettingsValues) {
    for category in SoundCategory::ALL {
        saved.sound_categories.insert(category, values.volume(category));
    }
}

// F3 changes only this setting. Keep unrelated pending menu edits out of the save.
pub(super) fn adjust_render_distance(
    video: &mut VideoSettingsValues,
    saved: &mut VanillaOptions,
    delta: i8,
) -> Option<u8> {
    let distance = (i16::from(video.render_distance) + i16::from(delta)).clamp(2, 32) as u8;
    if distance == video.render_distance {
        return None;
    }
    video.render_distance = distance;
    saved.render_distance = distance;
    Some(distance)
}

fn store_skin_parts(saved: &mut VanillaOptions, skin: SkinCustomizationState) {
    for part in ModelPart::ALL {
        saved.set_model_part_enabled(part, skin.bitmask() & part.bitmask() != 0);
    }
}

impl ValkyriaAppController {
    /// Build the Options screen from the values actually used for input and rendering.
    pub(crate) fn options_snapshot(&self) -> OptionsSliderValues {
        let difficulty = match &self.mode {
            super::AppMode::Options {
                return_session: Some(session),
            } => session.difficulty,
            _ => self.vanilla_options.difficulty,
        };
        OptionsSliderValues {
            fov_deg: self.fov_deg,
            sensitivity: self.controls_state.sensitivity,
            render_distance: self.video_settings.render_distance,
            gui_scale: self.video_settings.gui_scale,
            vsync: self.video_settings.enable_vsync,
            bob_view: self.video_settings.view_bobbing,
            vertex_ao: self.video_settings.ambient_occlusion > 0,
            difficulty: difficulty.min(3),
            realms_notifications: self.vanilla_options.realms_notifications,
            snooper_enabled: self.vanilla_options.snooper_enabled,
        }
    }

    pub(crate) fn sync_live_keybinds_from_controls(&mut self) {
        let mut bindings = LiveKeyBindings::default();
        for entry in &self.controls_state.keybinds {
            let winit_code = lwjgl_keycode_to_winit_code(entry.key_code).to_owned();
            match entry.id {
                "key.forward" => bindings.forward = winit_code,
                "key.back" => bindings.back = winit_code,
                "key.left" => bindings.left = winit_code,
                "key.right" => bindings.right = winit_code,
                "key.jump" => bindings.jump = winit_code,
                "key.sneak" => bindings.sneak = winit_code,
                "key.sprint" => bindings.sprint = winit_code,
                "key.inventory" => bindings.inventory = winit_code,
                "key.chat" => bindings.chat = winit_code,
                "key.command" => bindings.command = winit_code,
                "key.drop" => bindings.drop = winit_code,
                "key.togglePerspective" => bindings.toggle_perspective = winit_code,
                "key.playerlist" => bindings.player_list = winit_code,
                _ => {}
            }
        }
        self.live_keybinds = bindings.clone();
        self.pending_keybinds = Some(bindings);
    }

    pub(crate) fn persist_options(&mut self) {
        self.vanilla_options.set_fov_degrees(self.fov_deg);
        self.vanilla_options.mouse_sensitivity = self.controls_state.sensitivity;
        self.vanilla_options.invert_y_mouse = self.controls_state.invert_mouse;
        self.vanilla_options.touchscreen = self.controls_state.touchscreen;

        // Persist ALL 16 Video Settings cleanly without clobbering ao == 1 (Minimum)
        self.vanilla_options.fancy_graphics = self.video_settings.fancy_graphics;
        self.vanilla_options.render_distance = self.video_settings.render_distance;
        self.vanilla_options.ao = self.video_settings.ambient_occlusion.min(2);
        self.vanilla_options.max_fps = self.video_settings.max_framerate as u32;
        self.vanilla_options.anaglyph_3d = self.video_settings.anaglyph;
        self.vanilla_options.bob_view = self.video_settings.view_bobbing;
        self.vanilla_options.gui_scale = self.video_settings.gui_scale;
        self.vanilla_options.gamma = self.video_settings.gamma;
        self.vanilla_options.render_clouds = match self.video_settings.clouds % 3 {
            0 => CloudMode::Off,
            1 => CloudMode::Fast,
            _ => CloudMode::Fancy,
        };
        self.vanilla_options.particles = self.video_settings.particles.min(2);
        self.vanilla_options.fullscreen = self.video_settings.fullscreen;
        self.vanilla_options.enable_vsync = self.video_settings.enable_vsync;
        self.vanilla_options.mipmap_levels = self.video_settings.mipmap_levels.min(4);
        self.vanilla_options.allow_block_alternatives = self.video_settings.block_alternatives;
        self.vanilla_options.use_vbo = self.video_settings.use_vbo;
        self.vanilla_options.entity_shadows = self.video_settings.entity_shadows;
        self.vanilla_options.anti_aliasing = self.video_settings.anti_aliasing;
        // Shader selection is committed only by the GPU acknowledgment handler.

        // Persist all 33 vanilla keybindings (`key_<name>:<lwjgl_code>`)
        for entry in &self.controls_state.keybinds {
            self.vanilla_options.set_key_code(entry.id, entry.key_code);
        }

        // Persist active resource packs in vanilla load order (lowest priority first)
        let mut packs_load_order = self.selected_resource_packs.clone();
        packs_load_order.reverse();
        self.vanilla_options.resource_packs = packs_load_order;

        // Persist skin customization & chat options
        store_skin_parts(&mut self.vanilla_options, self.skin_state);
        self.vanilla_options.chat_visibility = self.chat_options.visibility as u8;
        self.vanilla_options.chat_colors = self.chat_options.colors;
        self.vanilla_options.chat_links = self.chat_options.web_links;
        self.vanilla_options.chat_opacity = self.chat_options.opacity;
        self.vanilla_options.chat_links_prompt = self.chat_options.prompt_links;
        self.vanilla_options.chat_scale = self.chat_options.scale;
        self.vanilla_options.chat_height_focused = self.chat_options.focused_height;
        self.vanilla_options.chat_height_unfocused = self.chat_options.unfocused_height;
        self.vanilla_options.chat_width = self.chat_options.width;
        self.vanilla_options.reduced_debug_info = self.chat_options.reduced_debug_info;

        store_sound_settings(&mut self.vanilla_options, &self.sound_settings);
        save_options(&self.vanilla_options);
    }

    pub(crate) fn apply_sound_volumes(
        values: &SoundSettingsValues,
        menu_audio: &mut LiveSoundEngine,
        mut session: Option<&mut GameSession>,
    ) {
        for category in SoundCategory::ALL {
            let volume = values.volume(category);
            menu_audio.set_category_volume(category, volume);
            if let Some(session) = session.as_deref_mut() {
                session.audio.set_category_volume(category, volume);
            }
        }
    }

    pub(crate) fn sync_force_unicode_font(&self) {
        valkyria_ui::quad::set_force_unicode_font(
            self.vanilla_options.force_unicode_font || self.i18n.check_unicode(),
        );
    }

    pub(crate) fn current_client_settings(&self) -> ClientSettings {
        live_settings_packet(
            &self.vanilla_options,
            &self.video_settings,
            &self.chat_options,
            &self.skin_state,
        )
    }
    pub(crate) fn send_client_settings(&self, session: &mut GameSession) {
        let settings = self.current_client_settings();
        session.self_skin_parts = settings.displayed_skin_parts;
        session.advanced_tooltips = self.vanilla_options.advanced_item_tooltips;
        session.chat_links = self.chat_options.web_links;
        session.chat_links_prompt = self.chat_options.prompt_links;
        session.join_client_settings_configured = true;
        Self::publish_client_settings(session, settings);
    }

    /// Keep subsequent joins in sync with the C15 update sent to the active connection.
    pub(crate) fn publish_client_settings(session: &mut GameSession, settings: ClientSettings) {
        session.client.set_join_client_settings(Some(settings.clone()));
        let _ = session.client.send(settings.to_packet());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_gpu_effects_preserve_lower_user_settings() {
        use CloudMode::{Fancy, Fast, Off};
        for mode in [Off, Fast, Fancy] {
            for setting in [0, 1, 2, 255] {
                assert_eq!(effective_effects(mode, setting, false), (mode, setting.min(2)));
                let expected = if mode == Fancy { Fast } else { mode };
                assert_eq!(effective_effects(mode, setting, true), (expected, setting.clamp(1, 2)));
            }
        }
    }

    #[test]
    fn all_sound_categories_round_trip_independently() {
        let mut saved = VanillaOptions::default();
        let mut sounds = SoundSettingsValues::default();
        for category in SoundCategory::ALL {
            sounds.set_volume(category, category.index() as f32 / 8.0);
        }
        store_sound_settings(&mut saved, &sounds);
        let loaded = load_sound_settings(&saved);
        for category in SoundCategory::ALL {
            assert_eq!(saved.sound_categories[&category], sounds.volume(category));
            assert_eq!(loaded.volume(category), sounds.volume(category));
        }
    }

    #[test]
    fn each_skin_mask_survives_saving_and_reopening() {
        let mut saved = VanillaOptions::default();
        for mask in 0..=127 {
            store_skin_parts(&mut saved, SkinCustomizationState::from_bitmask(mask));
            assert_eq!(saved.model_parts_bitmask(), mask);
        }
    }

    #[test]
    fn distance_shortcut_updates_the_saved_and_advertised_value_once() {
        let mut saved = VanillaOptions::default();
        let mut video = VideoSettingsValues {
            render_distance: 31,
            ..Default::default()
        };
        for (delta, expected) in [(2, Some(32)), (1, None), (-40, Some(2)), (-1, None), (6, Some(8))] {
            assert_eq!(adjust_render_distance(&mut video, &mut saved, delta), expected);
            let packet = live_settings_packet(
                &saved,
                &video,
                &ChatOptionsState::default(),
                &SkinCustomizationState::default(),
            );
            assert_eq!(video.render_distance, saved.render_distance);
            assert_eq!(packet.view_distance, saved.render_distance as i8);
        }
    }
}
