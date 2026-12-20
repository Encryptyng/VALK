//! `LiveController` implementation and per-frame app-state update loop for `GameSession`.


use crate::session::{SessionScreen, WindowKind};
use crate::app_controller::SessionInputState;
use crate::app_menus::apply_gui_text_field_input;
use crate::session::{GameSession, TickActions, camera_to_mc_yaw_pitch};
use valkyria_entities::EntityKind;
use valkyria_nbt::ItemStack;
use valkyria_physics::PlayerInput;
use valkyria_protocol::ClientPacket;
use valkyria_render::{CameraState, FrameExtras, FrameInput, LiveController, LiveKeyBindings};
use valkyria_render::camera_fx::orient_camera_third_person_world;
use valkyria_ui::{ScaledResolution, ScreenDrawBatches};
use valkyria_ui::book_and_tooltips::BookKey;
use valkyria_ui::containers_ui::creative_origin;
use valkyria_ui::extra_menus::build_download_terrain_screen;
use valkyria_ui::overlay_state::{
    ArmorPieceTelemetry, ModId, OverlayRuntime, OverlayTelemetry, PotionTelemetry,
};
use valkyria_ui::overlay_ui::{
    build_overlay_full_batches, build_overlay_hud_batches,
};
use valkyria_world::ClientWorld;
use std::sync::Arc;
use std::time::Instant;

/// Inventory forms of the four translucent blocks. Ordinary glass, webs
/// and foliage are alpha-tested cutouts. A stained pane is an extruded sprite.
fn translucent_hand_item(rendered: Option<&ItemStack>) -> bool {
    rendered.is_some_and(|stack| matches!(stack.item_id, 79 | 95 | 160 | 165))
}

#[test]
fn first_person_translucent_items_exclude_cutouts_and_ordinary_glass() {
    assert!(!translucent_hand_item(None));
    for id in [79, 95, 160, 165] {
        assert!(translucent_hand_item(Some(&ItemStack::new(id, 1, 0))));
    }
    for id in [2, 18, 20, 30, 78, 102, 138, 174, 298, 373, 383, 397, 425] {
        assert!(!translucent_hand_item(Some(&ItemStack::new(id, 1, 0))));
    }
}

pub(crate) fn merge_batches(dst: &mut ScreenDrawBatches, src: ScreenDrawBatches) {
    for (tex, list) in src.batches {
        let target = dst.batch_mut(tex);
        let base = target.vertices.len() as u32;
        target.vertices.extend_from_slice(&list.vertices);
        target.indices.extend(list.indices.into_iter().map(|i| i + base));
    }
}


/// Returns current local wall-clock `(hour, minute, second)` for the `Clock` HUD widget.
pub(crate) fn local_wall_clock_hms() -> (u8, u8, u8) {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTimeWin {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        unsafe extern "system" {
            fn GetLocalTime(st: *mut SystemTimeWin);
        }
        let mut st = SystemTimeWin {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        // SAFETY: `st` is a valid stack-allocated `SYSTEMTIME` struct.
        unsafe { GetLocalTime(&mut st) };
        (
            (st.hour % 24) as u8,
            (st.minute % 60) as u8,
            (st.second % 60) as u8,
        )
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        (
            ((secs / 3600) % 24) as u8,
            ((secs / 60) % 60) as u8,
            (secs % 60) as u8,
        )
    }
}

pub(crate) fn potion_overlay_meta(id: u8) -> (&'static str, [u8; 3]) {
    match id {
        1 => ("Speed", [0x7c, 0xaf, 0xc6]),
        2 => ("Slowness", [0x5a, 0x6c, 0x81]),
        3 => ("Haste", [0xd9, 0xc0, 0x43]),
        4 => ("Mining Fatigue", [0x4a, 0x42, 0x17]),
        5 => ("Strength", [0x93, 0x24, 0x23]),
        6 => ("Instant Health", [0xf8, 0x24, 0x23]),
        7 => ("Instant Damage", [0x43, 0x0a, 0x09]),
        8 => ("Jump Boost", [0x22, 0xff, 0x4c]),
        9 => ("Nausea", [0x55, 0x1d, 0x4a]),
        10 => ("Regeneration", [0xcd, 0x5c, 0xab]),
        11 => ("Resistance", [0x99, 0x45, 0x3a]),
        12 => ("Fire Resistance", [0xe4, 0x9a, 0x3a]),
        13 => ("Water Breathing", [0x2e, 0x52, 0x99]),
        14 => ("Invisibility", [0x7f, 0x83, 0x92]),
        15 => ("Blindness", [0x1f, 0x1f, 0x23]),
        16 => ("Night Vision", [0x1f, 0x1f, 0xa1]),
        17 => ("Hunger", [0x58, 0x76, 0x53]),
        18 => ("Weakness", [0x48, 0x4d, 0x48]),
        19 => ("Poison", [0x4e, 0x93, 0x31]),
        20 => ("Wither", [0x35, 0x2a, 0x27]),
        21 => ("Health Boost", [0xf8, 0x7d, 0x23]),
        22 => ("Absorption", [0x25, 0x52, 0xa5]),
        23 => ("Saturation", [0xf8, 0x24, 0x23]),
        _ => ("Effect", [0x9b, 0xa5, 0xbb]),
    }
}

pub(crate) fn compute_overlay_hud_cache_key(
    runtime: &OverlayRuntime,
    tel: &OverlayTelemetry,
    resolution: ScaledResolution,
    l_cps: usize,
    r_cps: usize,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(runtime.state_version);
    mix(u64::from(resolution.display_width));
    mix(u64::from(resolution.display_height));
    mix(u64::from(resolution.scale_factor));
    mix(u64::from(tel.f3_debug_crosshair_active));
    mix(u64::from(runtime.has_opened_once));
    mix(u64::from(runtime.toast.is_some()));

    let p = runtime.store.profile();
    // World-only tint animation does not invalidate the HUD mesh.
    let any_chroma = ModId::ALL.iter().any(|&id| {
        if id != ModId::Crosshair && !id.meta().is_hud { return false; }
        let c = p.get(id);
        c.enabled && c.style.chroma
    });
    if any_chroma {
        mix((tel.elapsed_secs * 60.0) as u64);
    }
    if runtime.toast.is_some() {
        mix((tel.elapsed_secs * 30.0) as u64);
    }
    if p.get(ModId::Keystrokes).enabled {
        let mask = (u64::from(tel.key_w))
            | (u64::from(tel.key_a) << 1)
            | (u64::from(tel.key_s) << 2)
            | (u64::from(tel.key_d) << 3)
            | (u64::from(tel.key_space) << 4)
            | (u64::from(tel.key_lmb) << 5)
            | (u64::from(tel.key_rmb) << 6);
        mix(mask);
        mix(l_cps as u64);
        mix(r_cps as u64);
    }
    if p.get(ModId::Cps).enabled {
        mix(l_cps as u64);
        mix(r_cps as u64);
    }
    if p.get(ModId::Fps).enabled {
        mix(tel.fps.round().max(0.0) as u64);
    }
    if p.get(ModId::Coordinates).enabled {
        let blocks=p.get(ModId::Coordinates).hud.decimals==0;
        for pos in [tel.pos_x,tel.pos_y,tel.pos_z] {
            let shown=if blocks {pos.floor()} else {(pos*10.).round()};
            mix(shown as i64 as u64);
        }
        mix((((tel.yaw_deg.rem_euclid(360.0) + 22.5) / 45.0).floor() as u64) % 8);
    }
    if p.get(ModId::Ping).enabled {
        mix(tel.ping_ms as u64);
    }
    if p.get(ModId::Clock).enabled {
        mix(u64::from(tel.local_hour));
        mix(u64::from(tel.local_min));
        if p.get(ModId::Clock).hud.clock_seconds {
            mix(u64::from(tel.local_sec));
        }
    }
    if p.get(ModId::ToggleSprint).enabled {
        mix(u64::from(runtime.sprint_toggled) | (u64::from(tel.sprinting_vanilla) << 1));
    }
    if p.get(ModId::ArmorStatus).enabled {
        mix(tel.held_id as u64);
        for piece in &tel.armor {
            if let Some(a) = piece {
                mix(a.remaining as u64);
                mix(a.max_durability as u64);
            } else {
                mix(0xFFFF_FFFF);
            }
        }
    }
    if p.get(ModId::PotionEffects).enabled {
        mix(tel.potions.len() as u64);
        let mut any_low = false;
        for pot in &tel.potions {
            mix(pot.id as u64);
            mix(pot.amplifier as u64);
            let secs = (pot.duration_ticks.max(0) / 20) as u64;
            mix(secs);
            if secs <= p.get(ModId::PotionEffects).val(valkyria_ui::details::Field::Countdown) as u64 {
                any_low = true;
            }
        }
        if any_low {
            mix((tel.elapsed_secs * 15.0) as u64);
        }
    }
    if p.get(ModId::ReachCombo).enabled {
        let active = tel.last_reach_age_secs < 4.0 && tel.last_reach_blocks > 0.0;
        mix(u64::from(active));
        if active {
            mix((tel.last_reach_blocks * 100.0).round() as u64);
        }
        mix(tel.combo_count as u64);
    }
    h
}


/// Exact vanilla `GuiTextField.getNthWordFromCursor(-1)` (`GuiTextField.java:163-191`):
/// skips spaces immediately before `cursor`, then skips the preceding word.
pub(crate) fn chat_input_word_jump_left(text: &str, cursor: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut pos = cursor.min(chars.len());
    while pos > 0 && chars[pos - 1] == ' ' {
        pos -= 1;
    }
    while pos > 0 && chars[pos - 1] != ' ' {
        pos -= 1;
    }
    pos
}

/// Exact vanilla `GuiTextField.getNthWordFromCursor(1)` (`GuiTextField.java:163-191`):
/// advances past the current word and any immediately following spaces.
pub(crate) fn chat_input_word_jump_right(text: &str, cursor: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut pos = cursor.min(len);
    while pos < len && chars[pos] != ' ' {
        pos += 1;
    }
    while pos < len && chars[pos] == ' ' {
        pos += 1;
    }
    pos
}


impl GameSession {
    /// Vanilla 1.8.9 middle-click pick-entity (`Minecraft.middleClickMouse`, `Minecraft.java:1889-1954`).
    pub(crate) fn handle_middle_click_pick_entity(&mut self, entity_id: i32) {
        // Exact `Minecraft.java:1889`: entity pick-block only works in Creative mode (`isCreativeMode`).
        if self.gamemode != 1 {
            return;
        }
        let Some(ent) = self.entities.get(entity_id) else {
            return;
        };
        let picked: Option<(i16, i16)> = match ent.kind {
            EntityKind::Mob(mob_id) => {
                // Exact vanilla 1.8.9 `EntityList.entityEggs` mob entity IDs (excludes Giant 53, Dragon 63, Wither 64, Snowman 97, IronGolem 99)
                if matches!(
                    mob_id,
                    50..=52 | 54..=62 | 65..=68 | 90..=96 | 98 | 100 | 101 | 120
                ) {
                    Some((383, mob_id as i16))
                } else {
                    None
                }
            }
            EntityKind::Painting { .. } => Some((321, 0)), // Items.painting
            EntityKind::Object(1) => Some((333, 0)),       // Items.boat
            EntityKind::Object(10) => {
                // Exact `Minecraft.java:1908-1927` minecart subtype dispatch via S0E `object_data`
                let item_id = match ent.object_data {
                    1 => 342, // Items.chest_minecart
                    2 => 343, // Items.furnace_minecart
                    3 => 407, // Items.tnt_minecart
                    5 => 408, // Items.hopper_minecart
                    6 => 422, // Items.command_block_minecart
                    _ => 328, // Items.minecart
                };
                Some((item_id, 0))
            }
            EntityKind::Object(71) => {
                // Exact `Minecraft.java:1897-1906`: pick the displayed item if present, else Items.item_frame (389).
                if let Some(displayed) = self
                    .extended_entities
                    .item_frame_item(entity_id)
                    .filter(|s| s.item_id > 0)
                {
                    Some((displayed.item_id, displayed.damage))
                } else {
                    Some((389, 0))
                }
            }
            EntityKind::Object(77) => Some((420, 0)), // Items.lead
            EntityKind::Object(78) => Some((416, 0)), // Items.armor_stand
            _ => None,
        };
        let Some((item_id, damage)) = picked else {
            return;
        };
        // Check hotbar first (`InventoryPlayer.setCurrentItem`)
        for slot in 0..9usize {
            if let Some(Some(st)) = self.inventory.slots.get(36 + slot)
                && st.item_id == item_id
                && st.damage == damage
            {
                self.select_hotbar(slot as u8);
                return;
            }
        }
        // Swap an existing matching stack from main inventory (`9..36`) into the target hotbar
        // slot before synthesizing a fresh stack (`InventoryPlayer.java:85-109`).
        let target_slot = (0..9usize)
            .find(|&s| self.inventory.slots.get(36 + s).is_none_or(Option::is_none))
            .unwrap_or(self.inventory.selected_hotbar.min(8) as usize);
        let hb_idx = 36 + target_slot;
        if let Some(src_idx) = (9..36usize).find(|&i| {
            self.inventory.slots[i]
                .as_ref()
                .is_some_and(|st| st.item_id == item_id && st.damage == damage)
        }) {
            self.inventory.slots.swap(src_idx, hb_idx);
            let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                slot: src_idx as i16,
                item: self.inventory.slots[src_idx].clone(),
            });
            let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                slot: hb_idx as i16,
                item: self.inventory.slots[hb_idx].clone(),
            });
        } else {
            let stack = ItemStack {
                item_id,
                count: 1,
                damage,
                nbt: None,
            };
            if let Some(dst) = self.inventory.slots.get_mut(hb_idx) {
                *dst = Some(stack.clone());
            }
            let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                slot: hb_idx as i16,
                item: Some(stack),
            });
        }
        self.select_hotbar(target_slot as u8);
    }

    /// Shared vanilla 1.8.9 `GuiChat` / `GuiSleepMP` keyboard, scroll, tab-complete, history,
    /// clipboard, and Enter submission routing (`GuiChat.java`, `GuiSleepMP.java:14-29`).
    /// When `close_on_enter` is `false` (sleeping), Enter sends the message while keeping the
    /// sleep screen open (`GuiSleepMP.java:20-28`).
    fn handle_chat_input_keys(
        &mut self,
        world: &ClientWorld,
        resolution: ScaledResolution,
        input: &FrameInput,
        typed_chars_filtered: &[char],
        close_on_enter: bool,
    ) {
        if !typed_chars_filtered.is_empty() {
            self.tab_complete.on_non_tab_key();
            for &ch in typed_chars_filtered {
                if !ch.is_control() {
                    self.chat_input.push_char(ch);
                }
            }
        }
        if let Some(ref pasted) = input.paste_text {
            self.tab_complete.on_non_tab_key();
            let cleaned = valkyria_ui::debug_and_widgets::filter_allowed_characters(pasted);
            self.chat_input.insert_str(&cleaned);
        }
        if input.cut_pressed && !self.chat_input.text.is_empty() {
            self.pending_set_clipboard = Some(self.chat_input.text.clone());
            self.tab_complete.on_non_tab_key();
            self.chat_input.open_with("");
        }
        if input.select_all_pressed {
            self.chat_input.move_end();
        }
        // Vanilla `GuiChat.handleMouseInput` / `keyTyped` (PageUp / PageDown / mouse wheel scroll)
        let chat_h_px =
            valkyria_ui::vanilla_hud::calculate_chatbox_height(self.chat_height_focused);
        let max_chat_lines = (chat_h_px / (9+self.tuning.chat_gap as i32)).max(1) as usize;
        if input.scroll_delta != 0 {
            let step = if input.shift_down {
                input.scroll_delta as isize
            } else {
                (input.scroll_delta as isize) * 7
            };
            self.chat.scroll(step, max_chat_lines);
        }
        if input.was_key_pressed("PageUp") {
            self.chat
                .scroll((max_chat_lines.saturating_sub(1)).max(1) as isize, max_chat_lines);
        }
        if input.was_key_pressed("PageDown") {
            self.chat
                .scroll(-((max_chat_lines.saturating_sub(1)).max(1) as isize), max_chat_lines);
        }
        self.select_chat(resolution, input, max_chat_lines, !typed_chars_filtered.is_empty());
        if input.backspace_pressed {
            self.tab_complete.on_non_tab_key();
            if input.ctrl_down {
                let target = chat_input_word_jump_left(&self.chat_input.text, self.chat_input.cursor);
                while self.chat_input.cursor > target {
                    self.chat_input.backspace();
                }
            } else {
                self.chat_input.backspace();
            }
        }
        if input.delete_pressed {
            self.tab_complete.on_non_tab_key();
            if input.ctrl_down {
                let target =
                    chat_input_word_jump_right(&self.chat_input.text, self.chat_input.cursor);
                let count = target.saturating_sub(self.chat_input.cursor);
                for _ in 0..count {
                    self.chat_input.delete_forward();
                }
            } else {
                self.chat_input.delete_forward();
            }
        }
        if input.arrow_left_pressed {
            self.tab_complete.on_non_tab_key();
            if input.ctrl_down {
                self.chat_input.cursor =
                    chat_input_word_jump_left(&self.chat_input.text, self.chat_input.cursor);
            } else {
                self.chat_input.move_left();
            }
        }
        if input.arrow_right_pressed {
            self.tab_complete.on_non_tab_key();
            if input.ctrl_down {
                self.chat_input.cursor =
                    chat_input_word_jump_right(&self.chat_input.text, self.chat_input.cursor);
            } else {
                self.chat_input.move_right();
            }
        }
        if input.home_pressed {
            self.tab_complete.on_non_tab_key();
            self.chat_input.move_home();
        }
        if input.end_pressed {
            self.tab_complete.on_non_tab_key();
            self.chat_input.move_end();
        }
        if input.tab_pressed {
            let (yaw_d, pitch_d) = camera_to_mc_yaw_pitch(input.yaw_rad, input.pitch_rad);
            let eye = [self.physics.pos_x, self.physics.pos_y + 1.62, self.physics.pos_z];
            let (bhit, _) = self.raycast_target(world, eye, yaw_d, pitch_d);
            self.handle_chat_tab_complete(bhit.as_ref());
        }
        if input.up_pressed {
            self.tab_complete.on_non_tab_key();
            self.chat_input.history_up();
        }
        if input.down_pressed {
            self.tab_complete.on_non_tab_key();
            self.chat_input.history_down();
        }
        if input.enter_pressed {
            self.tab_complete.reset();
            self.extras.selection = Default::default();
            self.chat.reset_scroll();
            if let Some(msg) = self.chat_input.submit() {
                let _ = self.client.send(ClientPacket::ChatMessage(msg));
            }
            if close_on_enter {
                self.set_screen(SessionScreen::None);
            }
        }
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update_with_app_state(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
        state: &mut SessionInputState,
        live_keybinds: &LiveKeyBindings,
        invert_y_mouse: bool,
        force_unicode_font: bool,
        reduced_debug_info: bool,
        render_distance: u8,
        entity_shadows: bool,
    ) -> FrameExtras {
        let mut frame_extras = FrameExtras::default();
        self.update_with_app_state_into(
            world,
            camera,
            input,
            delta_secs,
            fps,
            state,
            live_keybinds,
            invert_y_mouse,
            force_unicode_font,
            reduced_debug_info,
            render_distance,
            entity_shadows,
            &mut frame_extras,
        );
        frame_extras
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update_with_app_state_into(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
        state: &mut SessionInputState,
        live_keybinds: &LiveKeyBindings,
        invert_y_mouse: bool,
        force_unicode_font: bool,
        reduced_debug_info: bool,
        render_distance: u8,
        entity_shadows: bool,
        frame_extras: &mut FrameExtras,
    ) {
        self.update_frame_into(
            world, camera, input, delta_secs, fps, state, live_keybinds, invert_y_mouse, force_unicode_font,
            reduced_debug_info, render_distance, entity_shadows, false, frame_extras,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update_frame_into(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
        state: &mut SessionInputState,
        live_keybinds: &LiveKeyBindings,
        invert_y_mouse: bool,
        force_unicode_font: bool,
        reduced_debug_info: bool,
        render_distance: u8,
        entity_shadows: bool,
        behind_settings: bool,
        frame_extras: &mut FrameExtras,
    ) {
        // A server keeps simulating under Options. Only the settings UI may consume input.
        let neutral;
        let input = if behind_settings {
            neutral = FrameInput {
                display_width: input.display_width,
                display_height: input.display_height,
                camera_right: input.camera_right,
                camera_up: input.camera_up,
                yaw_rad: camera.yaw_rad,
                pitch_rad: camera.pitch_rad,
                ..Default::default()
            };
            &neutral
        } else {
            input
        };
        frame_extras.clear_for_reuse();
        self.elapsed_secs += delta_secs as f64;

        // Only the renderer knows when readback, encoding and the write have completed.
        while let Some(result) = state.poll_screenshot() {
            match result {
                Ok(saved_path) => {
                    let name = saved_path.file_name().and_then(|s| s.to_str()).unwrap_or("screenshot.png");
                    let abs_path = std::fs::canonicalize(&saved_path).unwrap_or_else(|_| saved_path.clone());
                    self.push_screenshot_success_chat(name, &abs_path.to_string_lossy());
                }
                Err(error) => {
                    let json = serde_json::json!({
                        "translate": "screenshot.failure",
                        "with": [error],
                    });
                    self.push_chat_json_vanilla(&json.to_string());
                }
            }
        }

        let t_pump = Instant::now();
        let teleport = self.pump_packets(world);
        let perf_pump_ns = t_pump.elapsed().as_nanos().min(u32::MAX as u128) as u32;
        let t_phys = Instant::now();
        let screen_open_before = !self.spawned || self.any_screen_open();

        if input.f1_pressed && !screen_open_before {
            self.ui_toggles.toggle_hide_gui();
        }

        // Exact vanilla 1.8.9 F3 chord handling (`Minecraft.java:1458-1505`):
        // - Chords (F3+A/B/D/F/H/P/S/T) fire immediately, mark `f3_chord_used`, and consume the chord key.
        // - Pressing and releasing F3 WITHOUT any chord toggles the F3 debug overlay on key-up.
        let f3_held = input.is_key_held("F3");
        state
            .f3_consumed_keys
            .retain(|k| input.is_key_held(k));
        let mut chord_fired_this_frame = false;
        if input.f3_b_pressed {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyB") {
                state.f3_consumed_keys.push("KeyB");
            }
            self.ui_toggles.toggle_entity_hitboxes();
        }
        if input.f3_a_pressed {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyA") {
                state.f3_consumed_keys.push("KeyA");
            }
        }
        if input.f3_d_pressed {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyD") {
                state.f3_consumed_keys.push("KeyD");
            }
            self.chat.clear();
        }
        if input.f3_h_pressed {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyH") {
                state.f3_consumed_keys.push("KeyH");
            }
            self.advanced_tooltips = !self.advanced_tooltips;
        }
        if f3_held && input.was_key_pressed("KeyF") {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyF") {
                state.f3_consumed_keys.push("KeyF");
            }
            state.f3_render_distance_delta = if input.shift_down { -1 } else { 1 };
        }
        if f3_held && input.was_key_pressed("KeyP") {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyP") {
                state.f3_consumed_keys.push("KeyP");
            }
            state.f3_toggle_pause_on_lost_focus = true;
        }
        if f3_held && input.was_key_pressed("KeyS") {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyS") {
                state.f3_consumed_keys.push("KeyS");
            }
            state.f3_reload_sounds = true;
        }
        if f3_held && input.was_key_pressed("KeyT") {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyT") {
                state.f3_consumed_keys.push("KeyT");
            }
            state.f3_reload_resources = true;
        }
        if f3_held && input.was_key_pressed("KeyR") {
            state.f3_chord_used = true;
            chord_fired_this_frame = true;
            if !state.f3_consumed_keys.contains(&"KeyR") {
                state.f3_consumed_keys.push("KeyR");
            }
            state.f3_reload_shaders = true;
        }
        if input.f3_pressed {
            if f3_held {
                state.f3_was_held = true;
                state.f3_chord_used = chord_fired_this_frame;
            } else if !chord_fired_this_frame {
                // Single-frame synthetic press where held_key_names does not include F3
                self.f3_debug_open = !self.f3_debug_open;
                self.ui_toggles.debug_screen = self.f3_debug_open;
            }
        }
        if state.f3_was_held && !f3_held {
            if !state.f3_chord_used {
                self.f3_debug_open = !self.f3_debug_open;
                self.ui_toggles.debug_screen = self.f3_debug_open;
            }
            state.f3_was_held = false;
            state.f3_chord_used = false;
        }

        // Consume chord characters so F3+A/B/D/F/H/P/S/T never leak into text fields or chat
        let typed_chars_filtered: Vec<char> = if f3_held || chord_fired_this_frame {
            input
                .typed_chars
                .iter()
                .copied()
                .filter(|ch| {
                    !matches!(
                        ch.to_ascii_lowercase(),
                        'a' | 'b' | 'd' | 'f' | 'h' | 'p' | 'r' | 's' | 't'
                    )
                })
                .collect()
        } else {
            input.typed_chars.clone()
        };

        let resolution = ScaledResolution::new(
            input.display_width.max(1),
            input.display_height.max(1),
            self.gui_scale_setting.into(),
            force_unicode_font,
        );

        // Defer GUI container packets (C0E ClickWindow, C0D CloseWindow, C10, C11, C0B inv)
        // until the top of the next 20Hz tick BEFORE C03..C06, matching `Minecraft.runTick()`
        // and preventing GrimAC `Post (click window v1.8)` flags on intermediate render frames!
        self.defer_gui_packets = true;

        // --- Native PvP Overlay toggle (`Right Shift` by default) & live settings sync ---
        if state.overlay_enabled_for_app && self.spawned && !self.dead_screen {
            let typing_in_vanilla = matches!(self.screen, SessionScreen::ChatInput)
                || self.sleeping
                || self.sign_editor.is_some()
                || self.book_screen.is_some()
                || self.command_block_screen.is_some()
                || (self.screen.is_creative() && self.creative_state.search_focused)
                || (self.window_kind() == Some(WindowKind::Anvil)
                    && self.anvil_state.name_field.is_focused
                    && self.anvil_state.name_field.enabled);
            let capturing_kb = state.overlay.capturing_keybind.is_some();
            if !typing_in_vanilla
                && !capturing_kb
                && input.was_key_pressed(&state.overlay.store.keybinds.open_menu)
            {
                if state.overlay.is_open() {
                    state.overlay.close();
                } else if !self.any_screen_open() {
                    state.overlay.opened_at = Some(self.elapsed_secs);
                    if state.overlay.store.prefs.start_in_editor {
                        state.overlay.enter_editor();
                    } else {
                        state.overlay.open_menu();
                    }
                }
            } else if let Some(key) = input.last_pressed_key_name.as_deref()
                && !typing_in_vanilla && !capturing_kb && !self.any_screen_open()
            {
                state.overlay.handle_mod_shortcut(key, &self.connected_server_host, self.elapsed_secs);
            }
            self.overlay_open = state.overlay.is_open();
            let profile = state.overlay.store.profile();
            self.item_physics.configure(profile.get(ModId::ItemPhysics));
            let hit = input.left_click_pressed && !self.any_screen_open()
                && self.usable_items.active_action() != valkyria_physics::projectiles_and_items::ItemUseAction::None;
            self.visuals.sync(profile, self.elapsed_secs, self.tick_count, hit);
            self.tuning.held_id=self.inventory.slots[36+self.inventory.selected_hotbar.min(8) as usize].as_ref().map_or(0,|v| v.item_id);
            state.overlay.studio.held_item=self.tuning.held_id;
            self.tuning.sync(profile);
            let particles=profile.get(ModId::Particles);
            let density=if particles.enabled {
                use valkyria_ui::details::Field as F;
                [F::Crit,F::Magic,F::Potions,F::Debris].map(|f|particles.val(f) as u8)
            } else {[100;4]};
            self.particles.spawn_percent=density;
            self.vanilla_particles.spawn_percent=density;
            let previous_layers = (self.extras.skin_depth, self.extras.local_layers_only);
            if self.extras.sync(profile, self.tick_count, self.dimension) {
                self.caches.gpu_particles.get_mut().last_key = Default::default();
            }
            if previous_layers != (self.extras.skin_depth, self.extras.local_layers_only) {
                self.caches.first_person_mesh.get_mut().base_key = None;
                self.caches.paper_doll.get_mut().key = None;
                self.caches.steady_entities.get_mut().key = None;
            }
            if self.extras.cape_fallback && !self.self_has_cape && !self.extras.fallback_uploaded {
                self.pending_custom_cape_rgba = Some(valkyria_models::cosmetics::valk_cape());
                self.extras.fallback_uploaded = true;
            }
            let hurt = profile.get(ModId::HurtCam);
            self.camera_fx.hurt_roll_scale = if hurt.enabled { hurt.effects.strength.min(100) as f32 * 0.01 } else { 1. };
            self.overlay_fullbright =
                state.overlay.is_mod_active(ModId::Fullbright, &self.connected_server_host);
            self.overlay_hide_vanilla_crosshair =
                state.overlay.is_mod_active(ModId::Crosshair, &self.connected_server_host);
            let sb_active = state
                .overlay
                .is_mod_active(ModId::ScoreboardTweaks, &self.connected_server_host);
            let sb_cfg = state.overlay.store.profile().get(ModId::ScoreboardTweaks);
            self.overlay_hide_scoreboard_numbers = sb_active && sb_cfg.scoreboard.hide_numbers;
            self.overlay_hide_scoreboard = sb_active && sb_cfg.scoreboard.hidden;
            state.overlay.maybe_flush_save(&state.overlay_path, self.elapsed_secs, false);
        } else {
            self.overlay_open = false;
            self.item_physics = Default::default();
            self.visuals = Default::default();
            self.extras = Default::default();
            self.tuning = Default::default();
            self.particles.spawn_percent=[100;4];
            self.vanilla_particles.spawn_percent=[100;4];
            self.camera_fx.hurt_roll_scale = 1.;
        }

        // --- DownloadTerrain / Death / Overlay / Sign / Achievements / Stats / Creative / Container / Pause / Chat routing ---
        if !self.spawned {
            // Downloading terrain screen is open: allow Escape to cancel/disconnect cleanly!
            if input.escape_pressed {
                self.quit_requested = true;
            }
        } else if self.dead_screen {
            if input.left_click_pressed {
                self.handle_death_click(resolution, input.mouse_x_px, input.mouse_y_px);
            }
        } else if self.overlay_open {
            if let Some(clip) = state.menu_input(input, &typed_chars_filtered, self.elapsed_secs, &self.connected_server_host) {
                self.pending_set_clipboard = Some(clip);
            }
            self.overlay_open = state.overlay.is_open();
        } else if input.escape_pressed {
            if self.any_screen_open() {
                self.close_active_screen();
            } else {
                self.set_screen(SessionScreen::PauseMenu);
            }
        } else if self.pending_resource_pack_prompt.is_some() {
            if input.left_click_pressed {
                self.handle_resource_pack_prompt_click(resolution, input.mouse_x_px, input.mouse_y_px);
            }
        } else if self.confirm_link_screen.is_some() {
            if input.left_click_pressed {
                self.handle_confirm_link_click(resolution, input.mouse_x_px, input.mouse_y_px);
            }
        } else if let Some(credits) = &mut self.win_game_screen {
            // Read Space/jump directly from held_key_names because screen_open zeroes `input.jump`!
            credits.fast_forward = input.jump
                || input.is_key_held("Space")
                || input.is_key_held(&live_keybinds.jump);
        } else if self.command_block_screen.is_some() {
            // Wire full GuiTextField editing (Left/Right/Home/End/Delete/Ctrl+A/Ctrl+C/Ctrl+X/Paste + click focus)
            if let Some((_, cb)) = &mut self.command_block_screen {
                let gui_width = resolution.scaled_width as i32;
                cb.command_field.x = gui_width / 2 - 150;
                cb.command_field.y = 50;
                cb.command_field.width = 300;
                cb.command_field.height = 20;
                if input.left_click_pressed {
                    cb.command_field
                        .mouse_clicked(resolution, input.mouse_x_px, input.mouse_y_px, 0);
                }
                let mut filtered_input = input.clone();
                filtered_input.typed_chars = typed_chars_filtered.clone();
                let (_, copy_out) =
                    apply_gui_text_field_input(&mut cb.command_field, &filtered_input);
                if let Some(c) = copy_out {
                    self.pending_set_clipboard = Some(c);
                }
            }
            self.handle_command_block_input(
                resolution,
                &[],
                false,
                input.enter_pressed,
                input.left_click_pressed,
                input.mouse_x_px,
                input.mouse_y_px,
            );
        } else if self.sleeping {
            // Exact vanilla `GuiSleepMP extends GuiChat` (`GuiSleepMP.java:7-44`):
            // - Click `"Leave Bed"` wakes player (`STOP_SLEEPING`, C0B(2)); other clicks hit-test chat links.
            // - Keyboard/text/backspace/Up/Down/Tab/Enter edit & send chat WITHOUT closing the sleep screen!
            let woke = if input.left_click_pressed {
                self.handle_sleep_click(resolution, input.mouse_x_px, input.mouse_y_px)
            } else {
                false
            };
            if !woke {
                self.handle_chat_input_keys(world, resolution, input, &typed_chars_filtered, false);
            }
        } else if self.book_screen.is_some() {
            if let Some(ref pasted) = input.paste_text
                && let Some(book) = &mut self.book_screen
            {
                book.handle_key(BookKey::Paste(pasted.clone()));
            }
            self.handle_book_input(
                resolution,
                &typed_chars_filtered,
                input.backspace_pressed,
                input.enter_pressed,
                input.left_click_pressed,
                input.mouse_x_px,
                input.mouse_y_px,
            );
        } else if self.sign_editor.is_some() {
            self.handle_sign_editor_input(
                resolution,
                &typed_chars_filtered,
                input.backspace_pressed,
                input.enter_pressed,
                input.up_pressed,
                input.down_pressed,
                input.left_click_pressed,
                input.mouse_x_px,
                input.mouse_y_px,
            );
        } else if self.achievements_screen.is_some() {
            self.handle_achievements_input(
                resolution,
                input.left_click_pressed,
                input.left_mouse_down,
                input.scroll_delta,
                input.mouse_x_px,
                input.mouse_y_px,
            );
        } else if self.stats_screen.is_some() {
            self.handle_stats_input(
                resolution,
                input.left_click_pressed,
                input.left_mouse_down,
                input.scroll_delta,
                input.mouse_x_px,
                input.mouse_y_px,
            );
        } else if matches!(self.screen, SessionScreen::ChatInput) {
            self.handle_chat_input_keys(world, resolution, input, &typed_chars_filtered, true);
        } else if self.screen.is_creative() {
            if input.toggle_inventory_pressed && !self.creative_state.search_focused {
                self.close_active_screen();
            } else if input.open_chat_pressed && !self.creative_state.search_focused {
                // Vanilla GuiContainerCreative.java:221-223: T jumps directly to Search Items tab
                self.creative_state
                    .select_tab(valkyria_ui::containers_ui::CreativeTab::Search);
            } else {
                // Exact vanilla GuiContainerCreative.java:233 / GuiContainer.java:517-527:
                // On the Search tab, `checkHotbarKeys` runs BEFORE `searchField.textboxKeyTyped`
                // whenever cursor is empty and hovering a Creative slot, so pressing 1..9 copies
                // the hovered item into hotbar 1..9 instead of typing the digit into Search.
                let creative_search_hotbar_swap = self.creative_state.search_focused
                    && input.hotbar_key.is_some()
                    && self.inventory.cursor.is_none()
                    && {
                        let (gui_left, gui_top) = creative_origin(resolution);
                        matches!(
                            valkyria_ui::containers_ui::creative_click_at_with_origin(
                                resolution,
                                gui_left,
                                gui_top,
                                &self.creative_state,
                                input.mouse_x_px,
                                input.mouse_y_px,
                            ),
                            Some(
                                valkyria_ui::containers_ui::CreativeClickAction::PickCatalogItem { .. }
                                    | valkyria_ui::containers_ui::CreativeClickAction::ClickHotbarSlot(_)
                                    | valkyria_ui::containers_ui::CreativeClickAction::ClickSurvivalSlot(_)
                            )
                        )
                    };
                let suppress_hotbar_char = if creative_search_hotbar_swap {
                    input.hotbar_key.map(|hb| char::from(b'1' + hb.min(8)))
                } else {
                    None
                };
                if self.creative_state.search_focused {
                    for &ch in &typed_chars_filtered {
                        if !ch.is_control()
                            && !(creative_search_hotbar_swap
                                && (suppress_hotbar_char == Some(ch)
                                    || typed_chars_filtered.len() == 1))
                        {
                            self.creative_state.push_search_char(ch);
                        }
                    }
                    if let Some(ref pasted) = input.paste_text {
                        for ch in pasted.chars() {
                            if !ch.is_control() {
                                self.creative_state.push_search_char(ch);
                            }
                        }
                    }
                    if input.backspace_pressed {
                        self.creative_state.backspace_search();
                    }
                }
                if input.scroll_delta != 0 {
                    if !self.extras.scroll || !self.extras.tooltip.active {
                        self.creative_state.scroll_by_rows(-input.scroll_delta);
                    }
                }
                if input.left_click_pressed {
                    self.handle_creative_click(
                        resolution,
                        input.mouse_x_px,
                        input.mouse_y_px,
                        false,
                        input.shift_down,
                    );
                }
                if input.left_mouse_down {
                    self.update_creative_scrollbar_drag(resolution, input.mouse_y_px);
                } else {
                    self.creative_scrolling = false;
                }
                if input.right_click_pressed {
                    self.handle_creative_click(
                        resolution,
                        input.mouse_x_px,
                        input.mouse_y_px,
                        true,
                        input.shift_down,
                    );
                }
                if creative_search_hotbar_swap {
                    self.handle_container_hotkey(
                        resolution,
                        input.mouse_x_px,
                        input.mouse_y_px,
                        input.hotbar_key,
                        false,
                        false,
                        false,
                    );
                } else if (!self.creative_state.search_focused
                    && (input.hotbar_key.is_some()
                        || input.drop_item_pressed
                        || input.drop_stack_pressed))
                    || input.middle_click_pressed
                {
                    let non_search = !self.creative_state.search_focused;
                    self.handle_container_hotkey(
                        resolution,
                        input.mouse_x_px,
                        input.mouse_y_px,
                        if non_search { input.hotbar_key } else { None },
                        non_search && input.drop_item_pressed,
                        non_search && input.drop_stack_pressed,
                        input.middle_click_pressed,
                    );
                }
            }
        } else if self.screen.is_workstation() {
            // Exact vanilla `GuiRepair.java:85-92`: only intercept E / hotbar / drop keys while
            // Anvil rename field is BOTH focused AND enabled (i.e. slot 0 has an item!).
            let anvil_typing = self.window_kind() == Some(WindowKind::Anvil)
                && self.anvil_state.name_field.is_focused
                && self.anvil_state.name_field.enabled;
            if input.toggle_inventory_pressed && !anvil_typing {
                self.close_active_screen();
            } else {
                if anvil_typing {
                    let mut filtered_input = input.clone();
                    filtered_input.typed_chars = typed_chars_filtered.clone();
                    let (text_changed, copy_out) =
                        apply_gui_text_field_input(&mut self.anvil_state.name_field, &filtered_input);
                    if let Some(c) = copy_out {
                        self.pending_set_clipboard = Some(c);
                    }
                    if text_changed {
                        self.send_anvil_rename();
                    }
                }
                if input.left_click_pressed {
                    self.handle_extra_container_click(
                        resolution,
                        input.mouse_x_px,
                        input.mouse_y_px,
                        false,
                        input.shift_down,
                    );
                }
                if input.right_click_pressed {
                    self.handle_extra_container_click(
                        resolution,
                        input.mouse_x_px,
                        input.mouse_y_px,
                        true,
                        input.shift_down,
                    );
                }
                if (!anvil_typing
                    && (input.hotbar_key.is_some()
                        || input.drop_item_pressed
                        || input.drop_stack_pressed))
                    || input.middle_click_pressed
                {
                    self.handle_container_hotkey(
                        resolution,
                        input.mouse_x_px,
                        input.mouse_y_px,
                        if anvil_typing { None } else { input.hotbar_key },
                        !anvil_typing && input.drop_item_pressed,
                        !anvil_typing && input.drop_stack_pressed,
                        input.middle_click_pressed,
                    );
                }
            }
        } else if input.toggle_inventory_pressed {
            if self.screen.is_inventory_or_chest() {
                self.close_active_screen();
            } else if !self.screen.is_open() {
                self.open_player_inventory();
            }
        } else if !self.screen.is_open()
            && input.open_chat_pressed
            && !f3_held
            && !chord_fired_this_frame
        {
            self.chat_input.open_with("");
            self.extras.selection = Default::default();
            self.set_screen(SessionScreen::ChatInput);
        } else if !self.screen.is_open() && input.open_command_pressed {
            self.chat_input.open_with("/");
            self.extras.selection = Default::default();
            self.set_screen(SessionScreen::ChatInput);
        } else if self.screen.is_open() {
            if input.left_click_pressed {
                self.handle_screen_click(
                    resolution,
                    input.mouse_x_px,
                    input.mouse_y_px,
                    false,
                    input.shift_down,
                );
            }
            if input.right_click_pressed {
                self.handle_screen_click(
                    resolution,
                    input.mouse_x_px,
                    input.mouse_y_px,
                    true,
                    input.shift_down,
                );
            }
            if self.screen.is_inventory_or_chest() && (input.hotbar_key.is_some()
                || input.drop_item_pressed
                || input.drop_stack_pressed
                || input.middle_click_pressed)
            {
                self.handle_container_hotkey(
                    resolution,
                    input.mouse_x_px,
                    input.mouse_y_px,
                    input.hotbar_key,
                    input.drop_item_pressed,
                    input.drop_stack_pressed,
                    input.middle_click_pressed,
                );
            }
        }
        if self.spawned {
            self.update_container_drag(
                resolution,
                input.mouse_x_px,
                input.mouse_y_px,
                input.left_mouse_down,
                input.right_mouse_down,
                input.middle_mouse_down,
            );
        }
        self.defer_gui_packets = false;

        // Treat `!self.spawned` (DownloadTerrain) as an open screen so mouse isn't grabbed and
        // camera/hotkeys don't fire before terrain spawns!
        let screen_open = behind_settings || !self.spawned || self.any_screen_open();
        if !self.is_pause_menu_open() || !self.extras.confirm {
            self.extras.confirm_until = 0.;
        }
        if state.overlay_enabled_for_app {
            if let Some(texture) = self.tuning.reticle.sync(&mut state.overlay,self.elapsed_secs) {
                self.pending_keyed_ui_icon_uploads.push((valkyria_ui::details::RETICLE_KEY,32,32,texture));
            }
            self.tuning.sky.sync(&mut state.overlay, self.elapsed_secs);
            if let Some(upload) = self.tuning.sky.thumbnail.take() {
                self.pending_keyed_ui_icon_uploads.push(upload);
            }
        }

        // Click-through suppression: closing any UI screen back into gameplay ignores mouse clicks
        // and holds until all mouse buttons are released!
        if state.prev_screen_open && !screen_open {
            state.suppress_mouse_until_release = true;
        }
        let mouse_suppressed = state.suppress_mouse_until_release;
        if state.suppress_mouse_until_release
            && !input.left_mouse_down
            && !input.right_mouse_down
            && !input.middle_mouse_down
            && !input.left_click_pressed
            && !input.right_click_pressed
            && !input.middle_click_pressed
        {
            state.suppress_mouse_until_release = false;
        }
        state.prev_screen_open = screen_open;

        let eff_lmb_down = input.left_mouse_down && !mouse_suppressed;
        let eff_lmb_pressed = input.left_click_pressed && !mouse_suppressed;
        let eff_rmb_down = input.right_mouse_down && !mouse_suppressed;
        let eff_rmb_pressed = input.right_click_pressed && !mouse_suppressed;
        let eff_mmb_pressed = input.middle_click_pressed && !mouse_suppressed;

        if matches!(self.screen, SessionScreen::Inventory) {
            self.refresh_2x2_crafting_preview();
        }

        if !screen_open {
            if input.cycle_camera_pressed {
                self.camera_fx.cycle_third_person();
            }
            if self.gamemode != 3 {
                if input.drop_stack_pressed {
                    state.drop_stack_latch = true;
                } else if input.drop_item_pressed {
                    state.drop_item_latch = true;
                }
            }
            if self.gamemode == 3 {
                self.tick_spectator_hud_fade();
                if eff_mmb_pressed {
                    if self.spectator.hud.open {
                        // Exact vanilla `GuiSpectator.func_175261_b` (`GuiSpectator.java:146-156`):
                        // middle-click while open executes the currently highlighted slot.
                        let sel = self.spectator.hud.selected_slot;
                        self.activate_spectator_slot(sel);
                    } else {
                        self.open_spectator_root();
                    }
                }
                if let Some(slot) = input.hotbar_key {
                    if !self.spectator.hud.open {
                        self.open_spectator_root();
                    }
                    self.activate_spectator_slot(slot);
                }
                if input.scroll_delta != 0 {
                    if self.spectator.hud.open {
                        self.spectator.interact(self.elapsed_secs);
                        self.spectator.hud.scroll_slot(-input.scroll_delta);
                    } else {
                        // Exact vanilla `Minecraft.java:1401-1404`: mouse wheel adjusts spectator fly speed
                        // in `±0.005F` increments clamped to `[0.0, 0.2]`.
                        let step = if input.scroll_delta < 0 { -0.005_f32 } else { 0.005_f32 };
                        self.capabilities.fly_speed =
                            (self.capabilities.fly_speed + step).clamp(0.0, 0.2);
                        self.physics.fly_speed = self.capabilities.fly_speed;
                    }
                }
            } else {
                if let Some(slot) = input.hotbar_key {
                    self.select_hotbar(slot);
                }
                if input.scroll_delta != 0 {
                    let zoom=state.overlay.store.profile().get(ModId::Zoom);
                    if state.overlay_enabled_for_app && zoom.enabled && zoom.val(valkyria_ui::details::Field::Wheel)!=0 && input.is_key_held(&state.overlay.store.keybinds.zoom) {
                        let amount=zoom.zoom.factor+state.overlay.studio.zoom_delta+0.5*input.scroll_delta as f32;
                        state.overlay.studio.zoom_delta=amount.clamp(2.,8.)-zoom.zoom.factor;
                    } else { self.scroll_hotbar(input.scroll_delta); }
                }
            }
        }

        self.is_blocking_sword = !screen_open && self.usable_items.is_blocking();
        self.last_render_distance = render_distance;

        // Apply authoritative S08 teleport yaw/pitch BEFORE `tick_20tps` so stale pre-teleport
        // angles never overwrite teleport rotation! (`invert_y_mouse` is applied directly in
        // `valkyria-render` BEFORE pitch clamping via `FrameExtras::invert_y_mouse`.)
        let (raw_yaw_deg, raw_pitch_deg) = if let Some((_, _, _, tyaw, tpitch)) = teleport {
            (tyaw, tpitch)
        } else {
            camera_to_mc_yaw_pitch(input.yaw_rad, input.pitch_rad)
        };

        // Native PvP Overlay gameplay mechanics: CPS, Toggle Sprint, Smooth Zoom, & Freelook
        let mut freelook_release_restore: Option<(f32, f32)> = None;
        let (yaw_deg, pitch_deg) = if state.overlay_enabled_for_app && !screen_open {
            if eff_lmb_pressed {
                state.overlay.record_click(false, self.elapsed_secs);
            }
            if eff_rmb_pressed {
                state.overlay.record_click(true, self.elapsed_secs);
            }
            if state
                .overlay
                .is_mod_active(ModId::ToggleSprint, &self.connected_server_host)
                && input.was_key_pressed(&state.overlay.store.keybinds.toggle_sprint)
            {
                state.overlay.sprint_toggled = !state.overlay.sprint_toggled;
            }
            let zoom_held = input.is_key_held(&state.overlay.store.keybinds.zoom);
            let _ = state.overlay.update_zoom(zoom_held, delta_secs);

            let fl_held = input.is_key_held(&state.overlay.store.keybinds.freelook);
            let fl_enabled = state.overlay.store.profile().get(ModId::Freelook).enabled;
            let fl_blocked = state
                .overlay
                .blocked_reason(ModId::Freelook, &self.connected_server_host);
            if fl_held && fl_enabled && fl_blocked.is_none() && teleport.is_none() {
                if !state.overlay.freelook_active {
                    state.overlay.freelook_active = true;
                    state.freelook_anchor_yaw = raw_yaw_deg;
                    state.freelook_anchor_pitch = raw_pitch_deg;
                    state.overlay.freelook_yaw_deg = raw_yaw_deg;
                    state.overlay.freelook_pitch_deg = raw_pitch_deg;
                    state.freelook_prev_yaw = raw_yaw_deg;
                    state.freelook_prev_pitch = raw_pitch_deg;
                } else {
                    let mut dy = raw_yaw_deg - state.freelook_prev_yaw;
                    while dy > 180.0 {
                        dy -= 360.0;
                    }
                    while dy < -180.0 {
                        dy += 360.0;
                    }
                    let dp = raw_pitch_deg - state.freelook_prev_pitch;
                    state.overlay.freelook_yaw_deg += dy;
                    state.overlay.freelook_pitch_deg =
                        (state.overlay.freelook_pitch_deg + dp).clamp(-89.9, 89.9);
                    state.freelook_prev_yaw = raw_yaw_deg;
                    state.freelook_prev_pitch = raw_pitch_deg;
                }
                (state.freelook_anchor_yaw, state.freelook_anchor_pitch)
            } else {
                if fl_held && fl_enabled && let Some(host) = fl_blocked {
                    if !state.freelook_blocked_toast_sent {
                        state.freelook_blocked_toast_sent = true;
                        state
                            .overlay
                            .push_toast(format!("Freelook is blocked on {host}"), self.elapsed_secs);
                    }
                } else if !fl_held {
                    state.freelook_blocked_toast_sent = false;
                }
                if state.overlay.freelook_active {
                    state.overlay.freelook_active = false;
                    freelook_release_restore =
                        Some((state.freelook_anchor_yaw, state.freelook_anchor_pitch));
                }
                (raw_yaw_deg, raw_pitch_deg)
            }
        } else {
            if state.overlay_enabled_for_app {
                let _ = state.overlay.update_zoom(false, delta_secs);
                if state.overlay.freelook_active {
                    state.overlay.freelook_active = false;
                    freelook_release_restore =
                        Some((state.freelook_anchor_yaw, state.freelook_anchor_pitch));
                }
            }
            (raw_yaw_deg, raw_pitch_deg)
        };

        let cur_eye = if let Some((tx, ty, tz, _, _)) = teleport {
            [tx, ty, tz]
        } else if self.spawned {
            let eye_h = if self.physics.sneaking { 1.54 } else { 1.62 };
            [
                self.physics.pos_x,
                self.physics.pos_y + eye_h,
                self.physics.pos_z,
            ]
        } else {
            camera.pos
        };
        // Update 3D audio listener pose BEFORE ticks only when a tick will actually run!
        let will_run_tick = self.tick_accum + delta_secs >= 0.05;
        if will_run_tick {
            self.audio.update_listener(cur_eye, yaw_deg, pitch_deg);
        }

        // MovementInputFromOptions samples held keys at the tick. Mouse actions queue clicks.
        let suppress_back_move = state.f3_consumed_keys.contains(&"KeyS")
            || (f3_held && input.is_key_held("KeyS"));
        let suppress_left_move = state.f3_consumed_keys.contains(&"KeyA")
            || (f3_held && input.is_key_held("KeyA"));
        let suppress_right_move = state.f3_consumed_keys.contains(&"KeyD")
            || (f3_held && input.is_key_held("KeyD"));

        if !screen_open {
            if eff_lmb_pressed && input.mouse_grabbed {
                state.lmb_click_count = state.lmb_click_count.saturating_add(input.left_click_count.max(1)).min(16);
            }
            if eff_rmb_pressed && input.mouse_grabbed {
                state.rmb_click_count = state.rmb_click_count.saturating_add(input.right_click_count.max(1)).min(16);
            }
            if eff_mmb_pressed && input.mouse_grabbed {
                state.mmb_pressed_latch = true;
            }
        } else {
            // Exact vanilla `Minecraft.java:1443` (`displayGuiScreen`): `leftClickCounter = 10000` while screen open
            self.left_click_counter = 10_000;
            state.lmb_click_count = 0;
            state.rmb_click_count = 0;
            state.mmb_pressed_latch = false;
            state.drop_item_latch = false;
            state.drop_stack_latch = false;
        }

        // Fixed 20 TPS simulation tick
        self.tick_accum += delta_secs;
        let mut ticks_run = 0;
        while self.tick_accum >= 0.05 && ticks_run < 5 {
            self.tick_accum -= 0.05;
            ticks_run += 1;

            // Minecraft.runTick selects the target with partialTicks=1. The
            // interpolated camera is used for rendering only.
            let tick_eye = if self.spawned {
                let eye_h = f64::from(self.physics.eye_height());
                [self.physics.pos_x, self.physics.pos_y + eye_h, self.physics.pos_z]
            } else {
                camera.pos
            };
            let (tick_block_hit, tick_entity_hit) =
                self.raycast_target_ex(world, tick_eye, yaw_deg, pitch_deg);
            let tick_mining_target = if tick_entity_hit.is_none() {
                tick_block_hit.as_ref().map(|b| (b.pos, b.face))
            } else {
                None
            };

            // Refresh `using_item` per tick and consume click/drop latches on the first tick
            let tick_phys_input = if screen_open {
                PlayerInput::default()
            } else {
                PlayerInput {
                    forward: input.forward,
                    backward: input.back && !suppress_back_move,
                    left: input.left && !suppress_left_move,
                    right: input.right && !suppress_right_move,
                    jump: input.jump,
                    sneak: input.sneak,
                    sprint: input.sprint
                        || (state.overlay_enabled_for_app
                            && state
                                .overlay
                                .is_mod_active(ModId::ToggleSprint, &self.connected_server_host)
                            && state.overlay.sprint_toggled),
                    // Vanilla EntityPlayerSP: slowdown only when ACTUALLY using an item
                    using_item: self.usable_items.is_using_item(),
                }
            };
            let tick_fresh_lmb_click =
                !screen_open && input.mouse_grabbed && state.lmb_click_count > 0;
            let tick_holding_lmb = !screen_open && input.mouse_grabbed && eff_lmb_down;
            let tick_actions = if !screen_open {
                let lmb_n = if input.mouse_grabbed { state.lmb_click_count } else { 0 };
                let rmb_n = if input.mouse_grabbed { state.rmb_click_count } else { 0 };
                TickActions {
                    lmb_pressed: lmb_n > 0,
                    rmb_pressed: rmb_n > 0,
                    mmb_pressed: input.mouse_grabbed && state.mmb_pressed_latch,
                    drop_item: state.drop_item_latch,
                    drop_stack: state.drop_stack_latch,
                    extra_lmb_clicks: lmb_n.saturating_sub(1),
                    extra_rmb_clicks: rmb_n.saturating_sub(1),
                }
            } else {
                TickActions::default()
            };
            state.lmb_click_count = 0;
            state.rmb_click_count = 0;
            state.mmb_pressed_latch = false;
            state.drop_item_latch = false;
            state.drop_stack_latch = false;
            let tick_holding_rmb = !screen_open && input.mouse_grabbed && eff_rmb_down;

            self.tick_20tps_with_actions(
                world,
                tick_phys_input,
                yaw_deg,
                pitch_deg,
                tick_mining_target,
                tick_holding_lmb,
                tick_holding_rmb,
                tick_fresh_lmb_click,
                tick_actions,
                tick_block_hit.as_ref(),
                tick_entity_hit.as_ref(),
            );
        }

        let partial_ticks = (self.tick_accum / 0.05).clamp(0.0, 1.0);

        let (active_eye, camera_override) = if let Some((tx, ty, tz, tyaw, tpitch)) = teleport {
            ([tx, ty, tz], Some(([tx, ty, tz], Some((tyaw, tpitch)))))
        } else if self.spawned {
            let eye_h = f64::from(self.physics.eye_height());
            let sp = self.self_interpolated_render_pos(partial_ticks);
            let eye = [sp[0], sp[1] + eye_h, sp[2]];
            (eye, Some((eye, freelook_release_restore)))
        } else {
            (camera.pos, None)
        };

        let (block_hit, entity_hit) = self.raycast_target(world, active_eye, yaw_deg, pitch_deg);

        if !will_run_tick || active_eye != cur_eye {
            self.audio.update_listener(active_eye, yaw_deg, pitch_deg);
        }
        self.vanilla_particles.set_viewer_pos(Some([
            active_eye[0] as f32,
            active_eye[1] as f32,
            active_eye[2] as f32,
        ]));

        // Attach camera to `S43` `camera_entity_id` when spectating another entity!
        let (cam_base_eye, cam_base_yaw, cam_base_pitch, attached_other_entity) =
            if let Some(cam_eid) = self.camera_entity_id
                && cam_eid != self.self_entity_id
                && let Some(ent) = self.entities.get(cam_eid)
            {
                let ep = ent.interpolated_pos(partial_ticks);
                let ent_eye = [ep[0], ep[1] + f64::from(ent.eye_height()), ep[2]];
                (
                    ent_eye,
                    ent.interpolated_head_yaw(partial_ticks),
                    ent.interpolated_pitch(partial_ticks),
                    true,
                )
            } else {
                (active_eye, yaw_deg, pitch_deg, false)
            };

        // Exact vanilla `Minecraft.java:854-856`: suffocating inside an opaque block forces 1st-person view!
        let active_eye_suffocate_uv = if self.spawned {
            self.first_person_suffocate_uv(world, active_eye)
        } else {
            None
        };
        if active_eye_suffocate_uv.is_some() {
            self.camera_fx.third_person_mode = 0;
        }
        let freelook_cam = state.overlay_enabled_for_app && state.overlay.freelook_active;
        let is_third_person = self.camera_fx.third_person_mode != 0 || freelook_cam;
        if !is_third_person || freelook_cam { self.tuning.last_distance = None; }
        let render_camera_override = if !attached_other_entity && self.sleeping && self.spawned {
            let sp = self.self_interpolated_render_pos(partial_ticks);
            Some(self.sleeping_camera_pose(world, sp))
        } else if freelook_cam {
            let (cam_p, cam_yaw, cam_pitch) = orient_camera_third_person_world(
                world,
                cam_base_eye,
                state.overlay.freelook_yaw_deg,
                state.overlay.freelook_pitch_deg,
                1,
            );
            Some((cam_p, cam_yaw, cam_pitch))
        } else if is_third_person {
            let (cam_p, cam_yaw, cam_pitch) = self.tuning.third_person(
                world, cam_base_eye, cam_base_yaw, cam_base_pitch, self.camera_fx.third_person_mode, delta_secs,
            );
            Some((cam_p, cam_yaw, cam_pitch))
        } else if attached_other_entity {
            Some((cam_base_eye, cam_base_yaw, cam_base_pitch))
        } else {
            None
        };

        let render_cam_pos = render_camera_override
            .map(|(p, _, _)| p)
            .unwrap_or(cam_base_eye);
        // Clamp horizon fog far-plane to the actual streamed server view distance so setting
        // `renderDistance:32` on an RD-16 singleplayer or RD-10/12 full-world server still fades
        // distant chunks smoothly into sky mist instead of cutting sharply against the sky!
        let fog_distance_chunks: u8 = {
            let mut distance_chunks = render_distance.max(2);
            if self.is_singleplayer {
                distance_chunks = distance_chunks.min(valkyria_server::MAX_SERVER_VIEW_DISTANCE as u8);
            } else {
                let loaded_chunks = world.chunks.len();
                if loaded_chunks >= 225 {
                    let camera_chunk_x = (render_cam_pos[0].floor() as i32) >> 4;
                    let camera_chunk_z = (render_cam_pos[2].floor() as i32) >> 4;
                    if self.fog_radius_cache.0 != camera_chunk_x
                        || self.fog_radius_cache.1 != camera_chunk_z
                        || self.fog_radius_cache.2 != loaded_chunks
                    {
                        let mut max_chunk_radius = 0i32;
                        for chunk_pos in world.chunks.keys() {
                            let radius = (chunk_pos.x - camera_chunk_x).abs().max((chunk_pos.z - camera_chunk_z).abs());
                            if radius > max_chunk_radius {
                                max_chunk_radius = radius;
                            }
                        }
                        self.fog_radius_cache =
                            (camera_chunk_x, camera_chunk_z, loaded_chunks, max_chunk_radius.clamp(8, 32) as u8);
                    }
                    distance_chunks = distance_chunks.min(self.fog_radius_cache.3);
                }
            }
            distance_chunks.max(2)
        };
        let (in_water, in_lava) = self.eye_fluid_state(world, render_cam_pos);
        let sky = self.current_sky_for_view(
            world,
            render_cam_pos,
            cam_base_yaw,
            cam_base_pitch,
            fog_distance_chunks,
            partial_ticks,
        );
        // Apply exact vanilla `EntityRenderer.updateFogColor` (`EntityRenderer.java:1495-1591`):
        // underground/cave `fogColor2..fogColor1` multiplier applies to ALL media & dimensions
        // BEFORE Void-Y darkening, Blindness fade, Boss darkening, and Night Vision brightening!
        let cave_fog_mult = self.interpolated_cave_fog_multiplier(partial_ticks);
        let blindness_ticks = self
            .potions
            .get(15)
            .map(|e| e.duration_ticks)
            .unwrap_or(0);
        let nv_ticks = self
            .potions
            .get(16)
            .map(|e| e.duration_ticks)
            .unwrap_or(0);
        let nv_bright =
            valkyria_render::glint_and_fb_capture::night_vision_brightness(nv_ticks, partial_ticks);
        let boss_darken_sky = self.interpolated_boss_darken_sky(partial_ticks);
        let fog = valkyria_render::camera_fx::compute_fog_189_vanilla_full(
            in_water,
            in_lava,
            blindness_ticks,
            self.dimension as i8,
            self.respiration_level(),
            self.potions.has_effect(13),
            nv_bright,
            boss_darken_sky,
            cave_fog_mult,
            render_cam_pos[1],
            sky.fog_rgb,
            (fog_distance_chunks as f32) * 16.0,
            self.level_type.eq_ignore_ascii_case("flat"),
        );
        let fog_override = Some((fog.color, fog.start, fog.end));
        let fog_density = fog.density;
        let mut fx = self.camera_fx;
        if let Some((amount, keep_bow)) = self.extras.fov {
            let bow = if keep_bow && self.usable_items.active_action()
                == valkyria_physics::projectiles_and_items::ItemUseAction::Bow {
                (self.usable_items.ticks_used() as f32 / 20.).clamp(0., 1.)
            } else { 0. };
            let fixed = 1. - bow * bow * 0.15;
            for v in [&mut fx.fov_modifier_hand, &mut fx.fov_modifier_hand_prev] {
                *v = fixed + (*v - fixed) * amount;
            }
        }
        let base_eff_fov = fx.effective_fov(self.base_fov_deg, in_water, partial_ticks);
        let zoom_div = if state.overlay_enabled_for_app {
            state.overlay.zoom_current.max(1.0)
        } else {
            1.0
        };
        let fov_override_deg = Some((base_eff_fov / zoom_div).clamp(10.0, 140.0));
        // Enable `view_fx_matrix` (view bobbing + hurt roll + nausea wobble) for world rendering,
        // and `hand_fx_matrix` (hurt roll + view bobbing ONLY, no nausea wobble: `EntityRenderer.java:651-662`)
        // for the Pass 5a first-person hand/item!
        let view_fx_matrix = Some(self.camera_fx.view_fx_matrix(partial_ticks));
        let hand = self.camera_fx.hand_fx_matrix(partial_ticks);
        let hand_fx_matrix = Some(self.tuning.hand.map_or(hand, |model| hand * model));

        let include_self_entity = is_third_person || self.sleeping || attached_other_entity;
        let (cull_yaw, cull_pitch) = render_camera_override
            .map(|(_, cy, cp)| (cy, cp))
            .unwrap_or((cam_base_yaw, cam_base_pitch));
        let cull_aspect =
            (input.display_width.max(1) as f32) / (input.display_height.max(1) as f32);
        let entity_frustum = crate::session::EntityCullFrustum::from_mc_camera(
            render_cam_pos,
            cull_yaw,
            cull_pitch,
            fov_override_deg.unwrap_or(self.base_fov_deg),
            cull_aspect,
        );
        let perf_phys_ns = t_phys.elapsed().as_nanos().min(u32::MAX as u128) as u32;
        let t_ents = Instant::now();
        frame_extras.partial_ticks = partial_ticks;
        frame_extras.gpu_entity_boxes.clear();
        frame_extras.gpu_entity_glint_boxes.clear();
        frame_extras.gpu_entity_translucent_boxes.clear();
        frame_extras.gpu_entity_skin_keys.clear();
        frame_extras.gpu_dropped_block_uvs.clear();
        frame_extras.gpu_dropped_blocks.clear();
        frame_extras.gpu_dropped_block_glint.clear();
        frame_extras.gpu_extruded_mesh_snapshot = None;
        frame_extras.gpu_extruded_draws.clear();
        frame_extras.gpu_extruded_instances.clear();
        let mut gpu_box_out = crate::session::GpuEntityBoxOut {
            opaque: &mut frame_extras.gpu_entity_boxes,
            glint_armor: &mut frame_extras.gpu_entity_glint_boxes,
            translucent: &mut frame_extras.gpu_entity_translucent_boxes,
            skin_keys: &mut frame_extras.gpu_entity_skin_keys,
            dropped_block_uvs: &mut frame_extras.gpu_dropped_block_uvs,
            dropped_blocks: &mut frame_extras.gpu_dropped_blocks,
            dropped_block_glint: &mut frame_extras.gpu_dropped_block_glint,
            extruded_mesh_snapshot: &mut frame_extras.gpu_extruded_mesh_snapshot,
            extruded_draws: &mut frame_extras.gpu_extruded_draws,
            extruded_instances: &mut frame_extras.gpu_extruded_instances,
            retained_lit_entities: Some(&mut frame_extras.retained_lit_entities),
            retained_entity_boxes: Some(&mut frame_extras.retained_entity_boxes),
        };
        // Route Players, Armor, Mobs, ArmorStands, Chests, Signs, Skulls, and 2D Held/Dropped Items
        // through the 30× faster GPU-instanced path on BOTH `Shaders: OFF` (vanilla) AND `Shaders: ON`
        // (`VkShaderPackRuntime` draws `GpuEntityBox` + `GpuExtrudedItem` natively through the pack's
        // unmodified `shadow` & `gbuffers_entities` stages!).
        let gpu_box_arg = Some(&mut gpu_box_out);
        self.build_lit_entity_batches_into(
            world,
            partial_ticks,
            include_self_entity,
            yaw_deg,
            pitch_deg,
            input.camera_right,
            input.camera_up,
            Some(&entity_frustum),
            gpu_box_arg,
            &mut frame_extras.lit_entity_batches,
            Some(&mut frame_extras.recycled_entity_bufs),
        );
        let perf_ents_ns = t_ents.elapsed().as_nanos().min(u32::MAX as u128) as u32;
        let t_fp_part = Instant::now();
        let hide_gui = behind_settings || self.ui_toggles.hide_gui;
        let hide_fp_hand = is_third_person || hide_gui || self.gamemode == 3 || self.sleeping;
        let first_person_glint = !hide_fp_hand && self.held_item_has_glint();
        let (first_person_texture, first_person_extra_texture) = if hide_fp_hand {
            frame_extras.first_person_verts.clear();
            frame_extras.first_person_indices.clear();
            frame_extras.first_person_extra_batches.clear();
            (None, None)
        } else {
            self.build_first_person_pass_into(
                partial_ticks,
                yaw_deg,
                pitch_deg,
                &mut frame_extras.first_person_verts,
                &mut frame_extras.first_person_indices,
                &mut frame_extras.first_person_extra_batches,
            )
        };
        // Exact vanilla `EntityRenderer.java:665-668`: Pass 5 3D First-Person Overlays (fire,
        // underwater, suffocation) render in 1st-person when awake & non-spectator — NOT hidden by F1!
        let show_fp_overlays = !behind_settings && !is_third_person && !self.sleeping && self.gamemode != 3;
        let first_person_fire = show_fp_overlays && self.is_local_burning();
        let first_person_underwater = show_fp_overlays && in_water;
        let first_person_suffocate_uv = if show_fp_overlays {
            if self.spawned && render_cam_pos == active_eye {
                active_eye_suffocate_uv
            } else {
                self.first_person_suffocate_uv(world, render_cam_pos)
            }
        } else {
            None
        };
        let first_person_cam_yaw_pitch = [cam_base_yaw, cam_base_pitch];
        let first_person_brightness = self.player_eye_light_brightness(world, render_cam_pos);
        let first_person_fov_deg = Some(self.camera_fx.hand_fov(in_water, partial_ticks));

        frame_extras.gpu_particles = self.build_gpu_particles_cached(
            world,
            input.camera_right,
            input.camera_up,
            partial_ticks,
        );
        let perf_fp_part_ns = t_fp_part.elapsed().as_nanos().min(u32::MAX as u128) as u32;
        let t_sky_sh = Instant::now();
        self.build_textured_sky_and_shadows_into(
            world,
            [
                render_cam_pos[0] as f32,
                render_cam_pos[1] as f32,
                render_cam_pos[2] as f32,
            ],
            &sky,
            partial_ticks,
            is_third_person,
            entity_shadows,
            render_distance,
            Some(&entity_frustum),
            frame_extras,
        );
        let perf_sky_sh_ns = t_sky_sh.elapsed().as_nanos().min(u32::MAX as u128) as u32;
        let t_hud_ov = Instant::now();
        let selected_block = if screen_open {
            None
        } else {
            block_hit
                .as_ref()
                .map(|b| b.pos)
                .filter(|&p| self.should_draw_block_outline(world, p))
        };
        let selected_block_bounds =
            selected_block.and_then(|p| self.selection_bounds(world, p));
        let mut pre_hud_batches = if hide_gui {
            None
        } else {
            self.build_pre_hud_batches_with_eye_brightness(
                resolution,
                first_person_brightness,
                partial_ticks,
            )
        };
        let effective_reduced_debug = self.server_reduced_debug || reduced_debug_info;
        if !hide_gui && self.spawned && !screen_open && self.f3_debug_open && !effective_reduced_debug {
            let batches = pre_hud_batches.get_or_insert_with(ScreenDrawBatches::new);
            let mut axis_solid = valkyria_ui::quad::UiDrawList::with_capacity(6);
            valkyria_ui::vanilla_hud::push_f3_debug_crosshair(
                &mut axis_solid,
                resolution,
                cam_base_yaw,
                cam_base_pitch,
            );
            batches.push(valkyria_ui::screens::ScreenTexture::Solid, axis_solid);
        }
        let (overlay_batches, mut overlay_cached) = if hide_gui {
            (None, None)
        } else if self.f3_debug_open {
            let ob_cached = self.build_overlay_batches_cached(
                resolution,
                !screen_open && input.tab_down,
                in_water,
                partial_ticks,
            );
            let (f3_ver, f3_arc) = self.build_f3_overlay_cached(
                world,
                resolution,
                fps,
                yaw_deg,
                pitch_deg,
                block_hit.as_ref(),
                reduced_debug_info,
            );
            if let Some((ob_ver, existing_arc)) = ob_cached {
                let m_key = (ob_ver, f3_ver);
                let mut cache = self.caches.f3_overlay.borrow_mut();
                if cache.merged_key != Some(m_key) || cache.merged_version == 0 {
                    let mut merged = (*existing_arc).clone();
                    merge_batches(&mut merged, (*f3_arc).clone());
                    cache.merged_key = Some(m_key);
                    cache.merged_version = cache.merged_version.wrapping_add(1).max(1);
                    cache.merged_batches = Arc::new(merged);
                }
                (
                    None,
                    Some((
                        cache.merged_version | (0b11u64 << 62),
                        Arc::clone(&cache.merged_batches),
                    )),
                )
            } else if f3_ver != 0 {
                // Namespace F3 cached version in bit 63 so GPU Layer 3 retains F3 on VRAM with
                // ZERO per-frame cloning, repacking, or PCIe uploads between 20 Hz F3 refreshes!
                (None, Some((f3_ver | (1u64 << 63), f3_arc)))
            } else {
                (None, None)
            }
        } else {
            (
                None,
                self.build_overlay_batches_cached(
                    resolution,
                    !screen_open && input.tab_down,
                    in_water,
                    partial_ticks,
                ),
            )
        };
        let t_tags = Instant::now();
        let reuse_tag_anchors = frame_extras
            .gpu_nametags
            .take()
            .map(|g| g.anchors)
            .unwrap_or_default();
        let gpu_nametags = if !hide_gui {
            self.build_gpu_nametag_frame_with_reuse(
                world,
                resolution,
                render_cam_pos,
                entity_hit,
                partial_ticks,
                reuse_tag_anchors,
            )
        } else {
            None
        };
        let perf_tags_ns = t_tags.elapsed().as_nanos().min(u32::MAX as u128) as u32;
        let (screen_batches, mut screen_batches_cached, mut post_doll_batches) = if behind_settings {
            self.extras.last_tooltip_screen_ver = None;
            (None, None, None)
        } else if !self.spawned {
            self.extras.last_tooltip_screen_ver = None;
            (Some(build_download_terrain_screen(resolution)), None, None)
        } else if self.is_pause_menu_open() {
            self.extras.tooltip = Default::default();
            self.extras.last_tooltip_screen_ver = None;
            let modern = state.overlay.store.prefs.menu_style == valkyria_ui::overlay_state::MenuStyle::Modern;
            valkyria_ui::options_view::with_menu_style(modern, state.menu_font(), || {
                self.build_screen_batches_cached_with_post_doll(resolution, input.mouse_x_px, input.mouse_y_px)
            })
        } else if self.extras.scroll && screen_open {
            if input.scroll_delta != 0 && self.extras.tooltip.active {
                self.extras.tooltip_scroll_rev = self.extras.tooltip_scroll_rev.wrapping_add(1);
            }
            let (batches, scroll) = valkyria_ui::screens::with_tooltip_scroll(
                self.extras.tooltip,
                input.scroll_delta,
                || self.build_screen_batches_cached_with_post_doll(resolution, input.mouse_x_px, input.mouse_y_px),
            );
            let cached_ver = batches.1.as_ref().map(|(v, _)| *v);
            if cached_ver.is_none() || cached_ver != self.extras.last_tooltip_screen_ver {
                self.extras.tooltip = scroll;
                self.extras.last_tooltip_screen_ver = cached_ver;
            }
            batches
        } else {
            self.extras.tooltip = Default::default();
            self.extras.last_tooltip_screen_ver = None;
            self.build_screen_batches_cached_with_post_doll(resolution, input.mouse_x_px, input.mouse_y_px)
        };
        if !behind_settings && self.extras.confirm_until > self.elapsed_secs {
            let scale = resolution.scale_factor as f32;
            let text = if self.is_singleplayer { "Click again to save and quit" } else { "Click again to disconnect" };
            let width = valkyria_ui::quad::measure_unicode_text(scale, text);
            valkyria_ui::screens::push_screen_text(post_doll_batches.get_or_insert_with(Default::default),
                (resolution.display_width as f32 - width) * 0.5, resolution.display_height as f32 - 18. * scale,
                scale, text, [1., 0.74, 0.35, 1.], true);
        }

        // --- Native PvP Overlay HUD (15k-FPS cached!) & Interactive Glass Menu / HUD Editor ---
        if !behind_settings && state.overlay_enabled_for_app && self.spawned && (!hide_gui || self.overlay_open) {
            if state.cached_wall_clock_secs == 0.0
                || (self.elapsed_secs - state.cached_wall_clock_secs).abs() >= 0.25
            {
                state.cached_wall_clock_hms = local_wall_clock_hms();
                state.cached_wall_clock_secs = self.elapsed_secs.max(1e-6);
            }
            let (local_hour, local_min, local_sec) = state.cached_wall_clock_hms;
            let profile = state.overlay.store.profile();
            let armor = profile.get(ModId::ArmorStatus);
            let armor_names = ["HELM", "CHEST", "LEGS", "BOOTS"];
            let mut armor_tel: [Option<ArmorPieceTelemetry>; 4] = [None, None, None, None];
            for i in 0..4 {
                if (armor.enabled || self.overlay_open)
                    && let Some(st) = &self.inventory.slots[5 + i]
                    && let Some(max_u) =
                        valkyria_nbt::combat_and_enchants::item_max_durability(st.item_id)
                    && max_u > 0
                {
                    let max_d = max_u as i32;
                    let rem = (max_d - i32::from(st.damage)).clamp(0, max_d);
                    armor_tel[i] = Some(ArmorPieceTelemetry {
                        short_name: armor_names[i],
                        durability_frac: (rem as f32 / max_d as f32).clamp(0.0, 1.0),
                        remaining: rem,
                        max_durability: max_d,
                    });
                }
            }
            let f3_axis_active =
                !screen_open && self.f3_debug_open && !effective_reduced_debug;
            let tel = &mut state.overlay_tel_scratch;
            use valkyria_ui::details::Field as Detail;
            for (i,id) in [ModId::Fps,ModId::Ping].into_iter().enumerate() {
                let ms=profile.get(id).val(Detail::Refresh);
                if ms==0 || tel.sample_secs[i].is_none_or(|t| self.elapsed_secs<t || (self.elapsed_secs-t)*1000.>=ms as f64) {
                    if i==0 {tel.fps=fps;} else {tel.ping_ms=self.local_ping_ms();}
                    tel.sample_secs[i]=Some(self.elapsed_secs);
                }
            }
            tel.extra_keys=[false;6];
            let keystrokes = profile.get(ModId::Keystrokes);
            if !screen_open && keystrokes.enabled {
                for (held,key) in tel.extra_keys.iter_mut().zip(&keystrokes.keystrokes.keys) {
                    *held=input.is_key_held(key);
                }
            }
            tel.held_id=self.tuning.held_id;
            if (armor.enabled || self.overlay_open) && (armor.val(Detail::Icons)!=0 || armor.val(Detail::Held)!=0) {
                if tel.equipment_tick!=Some(self.tick_count as u64) || tel.held_icon.as_ref().map_or(0, |i|i.item_id as i16)!=tel.held_id {
                    tel.armor_icons=std::array::from_fn(|i|self.inventory.slots[5+i].as_ref().map(|st|self.inventory_icon(st,false)));
                    tel.held_icon=self.inventory.slots[36+self.inventory.selected_hotbar.min(8) as usize].as_ref().map(|st| self.inventory_icon(st,false));
                    tel.equipment_tick=Some(self.tick_count as u64);
                }
            } else { tel.equipment_tick=None; }
            tel.pos_x = self.physics.pos_x;
            tel.pos_y = self.physics.pos_y;
            tel.pos_z = self.physics.pos_z;
            tel.yaw_deg = yaw_deg;

            if tel.server_host != self.connected_server_host {
                tel.server_host.clear();
                tel.server_host.push_str(&self.connected_server_host);
            }
            if tel.username != self.username {
                tel.username.clear();
                tel.username.push_str(&self.username);
            }
            tel.key_w = !screen_open && input.forward;
            tel.key_a = !screen_open && input.left;
            tel.key_s = !screen_open && input.back;
            tel.key_d = !screen_open && input.right;
            tel.key_space = !screen_open && input.jump;
            tel.key_lmb = !screen_open && eff_lmb_down;
            tel.key_rmb = !screen_open && eff_rmb_down;
            tel.sprinting_vanilla = self.physics.sprinting && !state.overlay.sprint_toggled;
            tel.armor = armor_tel;
            let profile = state.overlay.store.profile();
            let inventory = profile.get(ModId::InventoryHud).enabled || (self.overlay_open && state.overlay.active_mod_settings==Some(ModId::InventoryHud));
            let counter = profile.get(ModId::ItemCounter);
            let selecting = self.overlay_open && state.overlay.active_mod_settings == Some(ModId::ItemCounter);
            let icon = |id| self.inventory_icon(&ItemStack::new(id, 1, 0), false);
            let invalidated = self.extras.inventory_tick.is_none();
            if selecting && (tel.counter_catalog_icons.is_empty() || invalidated) {
                tel.counter_catalog_icons = valkyria_ui::overlay_state::counter_catalog()
                    .iter().map(|&(id, _)| (id, icon(id))).collect();
            } else if !selecting && !tel.counter_catalog_icons.is_empty() {
                tel.counter_catalog_icons.clear();
            }
            let tracking = counter.enabled || selecting;
            let changed = tracking && tel.counter_ids != counter.hud.counter_items;
            if !inventory && !tracking {
                self.extras.inventory_tick = None;
            } else if self.extras.inventory_tick != Some(self.tick_count) || changed {
                if tracking {
                    if invalidated || changed {
                        tel.counter_ids.clone_from(&counter.hud.counter_items);
                        tel.counter_icons = tel.counter_ids.iter().copied().map(icon).collect();
                    }
                    let counts = resource_counts(&self.inventory.slots, &tel.counter_ids);
                    if invalidated || changed || counts != tel.resource_counts {
                        tel.resource_counts = counts;
                        tel.inventory_revision = tel.inventory_revision.wrapping_add(1);
                    }
                }
                if inventory {
                    let slots = self.inventory.slots.iter().skip(9).take(27);
                    let mut changed = tel.inventory.len() != slots.len();
                    tel.inventory.resize_with(slots.len(), Default::default);
                    for (dst, slot) in tel.inventory.iter_mut().zip(slots) {
                        let icon = slot.as_ref().map(|st| self.inventory_icon(st, false)).unwrap_or_default();
                        if *dst != icon {
                            *dst = icon;
                            changed = true;
                        }
                    }
                    if changed {
                        tel.inventory_revision = tel.inventory_revision.wrapping_add(1);
                    }
                }
                self.extras.inventory_tick = Some(self.tick_count);
            }
            // Reuse strings across frames. Potion timers change at tick rate
            // and names only change when an effect is added, removed or moved.
            let mut effect_count = 0;
            if self.overlay_open || profile.get(ModId::PotionEffects).enabled {
                for effect in self.potions.iter() {
                    if effect_count == tel.potions.len() {
                        tel.potions.push(PotionTelemetry::default());
                    }
                    let row = &mut tel.potions[effect_count];
                    if row.id != effect.id as u8 || row.name.is_empty() {
                        let (name, rgb) = potion_overlay_meta(effect.id);
                        row.id = effect.id as u8;
                        row.name.clear();
                        row.name.push_str(name);
                        row.color_rgb = rgb;
                    }
                    row.amplifier = effect.amplifier;
                    row.duration_ticks = effect.duration_ticks;
                    effect_count += 1;
                }
            }
            tel.potions.truncate(effect_count);
            tel.last_reach_blocks = self.overlay_last_reach_blocks;
            tel.last_reach_age_secs = (self.elapsed_secs - self.overlay_last_reach_secs) as f32;
            tel.combo_count = if self.elapsed_secs - self.overlay_last_reach_secs <= 3.5 {
                self.overlay_combo_count
            } else {
                0
            };
            tel.elapsed_secs = self.elapsed_secs;
            tel.local_hour = local_hour;
            tel.local_min = local_min;
            tel.local_sec = local_sec;
            tel.f3_debug_crosshair_active = f3_axis_active;

            let motion_key = if state.overlay.store.profile().get(ModId::Keystrokes).enabled {
                state.overlay.update_key_motion(tel)
            } else { 0 };
            let mf_ref = state.modern_font.as_deref();
            if self.overlay_open {
                use crate::session::render_items::{parse_uuid_str, tab_head_ui_icon_key};
                if state.overlay.store.prefs.native_menu && state.overlay.mode==valkyria_ui::overlay_state::OverlayMode::Menu {
                    tel.key_w=input.forward;
                    tel.key_a=input.left;
                    tel.key_s=input.back;
                    tel.key_d=input.right;
                    tel.key_space=input.jump;
                    tel.key_lmb=input.left_mouse_down;
                    tel.key_rmb=input.right_mouse_down;
                    tel.zoom_held=input.held_key_names.contains(&state.overlay.store.keybinds.zoom);
                }
                tel.profile_skin = parse_uuid_str(&self.self_uuid)
                    .map(tab_head_ui_icon_key)
                    .filter(|key| self.uploaded_ui_icon_keys.contains(key));
                // Only use the retained screen layer when it has the same draw
                // order as the overlay. Inventory dolls and popups stay on top.
                if screen_batches.is_none() && screen_batches_cached.is_none()
                    && post_doll_batches.is_none() && !self.screen.is_open() && !self.has_modal_screen()
                    && let Some(cached) = valkyria_ui::overlay_ui::build_retained_catalog(
                        &mut state.overlay, &mut state.overlay_ui, tel, resolution,
                        [input.mouse_x_px, input.mouse_y_px], mf_ref,
                    )
                {
                    screen_batches_cached = Some(cached);
                } else {
                    let combined = build_overlay_full_batches(
                        &mut state.overlay, &mut state.overlay_ui, tel, resolution,
                        input.mouse_x_px, input.mouse_y_px, mf_ref,
                    );
                    if let Some(existing_post) = post_doll_batches.as_mut() {
                        merge_batches(existing_post, combined);
                    } else {
                        post_doll_batches = Some(combined);
                    }
                }
            } else {
                let (l_cps, r_cps) = state.overlay.prune_clicks(self.elapsed_secs);
                let hud_key = compute_overlay_hud_cache_key(&state.overlay, tel, resolution, l_cps, r_cps)
                    ^ motion_key
                    ^ tel.inventory_revision.rotate_left(21);
                if state.overlay_hud_cache_key != hud_key || state.overlay_hud_cached.is_none() {
                    let built =
                        build_overlay_hud_batches(&mut state.overlay, tel, resolution, mf_ref);
                    state.overlay_hud_cache_key = hud_key;
                    state.overlay_hud_cache_ver =
                        state.overlay_hud_cache_ver.wrapping_add(1).max(1);
                    state.overlay_hud_cached = Some(Arc::new(built));
                }
                if let Some(ref hud_arc) = state.overlay_hud_cached {
                    let hud_ver = state.overlay_hud_cache_ver;
                    if let Some((base_ver, base_arc)) = overlay_cached.take() {
                        let m_key = (base_ver, hud_ver);
                        if state.overlay_merged_key != Some(m_key)
                            || state.overlay_merged_batches.is_none()
                        {
                            let mut merged = (*base_arc).clone();
                            merge_batches(&mut merged, (**hud_arc).clone());
                            state.overlay_merged_key = Some(m_key);
                            state.overlay_merged_ver =
                                state.overlay_merged_ver.wrapping_add(1).max(1);
                            state.overlay_merged_batches = Some(Arc::new(merged));
                        }
                        if let Some(ref m_arc) = state.overlay_merged_batches {
                            overlay_cached = Some((
                                (state.overlay_merged_ver & 0x1FFF_FFFF_FFFF_FFFF)
                                    | (0b101u64 << 61),
                                Arc::clone(m_arc),
                            ));
                        }
                    } else {
                        overlay_cached = Some((
                            (hud_ver & 0x1FFF_FFFF_FFFF_FFFF) | (0b100u64 << 61),
                            Arc::clone(hud_arc),
                        ));
                    }
                }
            }
        }
        let debug_line_verts = self.build_debug_hitbox_lines(
            partial_ticks,
            include_self_entity,
            yaw_deg,
            pitch_deg,
        );
        let (world_border_verts, world_border_indices) =
            self.build_world_border_geometry(render_cam_pos, render_distance);

        let preview = if state.overlay_enabled_for_app && (!screen_open ||
            state.overlay.mode == valkyria_ui::overlay_state::OverlayMode::HudEditor)
            && state.overlay.store.profile().get(ModId::PlayerPreview).enabled {
            state.overlay.hud_rects.iter().find(|r| r.0 == ModId::PlayerPreview)
                .map(|&(_, x, y, w, h)| [x, y, w, h])
        } else { None };
        let paper_doll_shared = if hide_gui || !self.spawned {
            None
        } else if preview.is_some() {
            self.build_player_preview(resolution, 0., 0., preview)
        } else {
            self.build_paper_doll(resolution, input.mouse_x_px, input.mouse_y_px)
        };

        frame_extras.camera_override = camera_override;
        frame_extras.render_camera_override = render_camera_override;
        frame_extras.fov_override_deg = fov_override_deg;
        frame_extras.view_fx_matrix = view_fx_matrix;
        frame_extras.hand_fx_matrix = hand_fx_matrix;
        frame_extras.fog_override = fog_override;
        frame_extras.fog_density = fog_density;
        frame_extras.selected_block = if hide_gui { None } else { selected_block };
        frame_extras.selected_block_bounds = if hide_gui { None } else { selected_block_bounds };
        self.visuals.draw_selection(frame_extras);
        frame_extras.glint_style = self.visuals.glint;
        frame_extras.fire_height = self.extras.fire;
        let blur_view = [cull_yaw, cull_pitch];
        let blur_fov = fov_override_deg.unwrap_or(self.base_fov_deg);
        let blur_paused = screen_open || self.overlay_open || self.shaders_active || !self.spawned;
        frame_extras.motion_retention = self.extras.history(
            blur_paused, render_cam_pos, self.camera_fx.third_person_mode as i32, delta_secs,
        );
        frame_extras.world_blur = if self.shaders_active { 0 } else {
            self.extras.blur(screen_open || self.overlay_open, blur_view, delta_secs,
                resolution.display_height, blur_fov)
        };
        // Keep a light blur with the menu dimmer. Respect GUI Blur's own strength when enabled.
        if self.overlay_open && !self.shaders_active && frame_extras.world_blur == 0
            && state.overlay.mode == valkyria_ui::overlay_state::OverlayMode::Menu
            && state.overlay.store.prefs.blur_menu_backdrop()
            && !state.overlay.store.profile().get(ModId::GuiBlur).enabled
        {
            let radius = state.overlay.store.prefs.menu_style.backdrop_radius(resolution.display_height);
            frame_extras.world_blur = valkyria_render::post_process::gui_blur(0, radius);
        }
        frame_extras.hud_blurs.clear();
        frame_extras.grade_extra=0;
        if !self.shaders_active {
            frame_extras.world_blur |= self.tuning.grade;
            frame_extras.grade_extra=self.tuning.grade_extra;
            if state.overlay_enabled_for_app && !hide_gui && !screen_open && !self.overlay_open {
                let profile=state.overlay.store.profile();
                for &(id,x,y,w,h) in &state.overlay.hud_rects {
                    let radius=profile.get(id).val(valkyria_ui::details::Field::Blur);
                    if radius>0 {
                        frame_extras.hud_blurs.push([x as u32,y as u32,w.ceil() as u32,h.ceil() as u32,radius as u32]);
                    }
                }
            }
        }
        frame_extras.gpu_nametags = gpu_nametags;
        frame_extras.vsync = None;
        frame_extras.gui_scale = Some(self.gui_scale_setting);
        frame_extras.first_person_texture = first_person_texture;
        // The lowering item can differ from the selected slot for several frames.
        frame_extras.first_person_translucent = first_person_texture.is_some()
            && translucent_hand_item(self.first_person_rendered_item());
        frame_extras.first_person_extra_texture = first_person_extra_texture;
        frame_extras.first_person_glint = first_person_glint;
        frame_extras.first_person_fire = first_person_fire;
        frame_extras.first_person_underwater = first_person_underwater;
        frame_extras.first_person_suffocate_uv = first_person_suffocate_uv;
        frame_extras.first_person_cam_yaw_pitch = first_person_cam_yaw_pitch;
        frame_extras.first_person_brightness = first_person_brightness;
        frame_extras.first_person_fov_deg = first_person_fov_deg;
        frame_extras.block_cracks = self.active_block_cracks();
        frame_extras.sky = Some(sky);
        frame_extras.shader_state = if self.shaders_active {
            let rain_now = self.visual_rain(partial_ticks);
            let wet_rate = if rain_now > self.shader_wetness {
                delta_secs * 0.05
            } else {
                delta_secs * 0.015
            };
            self.shader_wetness += (rain_now - self.shader_wetness) * wet_rate.clamp(0.0, 1.0);
            let (cam_yaw_rad, cam_pitch_rad) =
                valkyria_render::mc_yaw_pitch_to_camera(cull_yaw, cull_pitch);
            let eff_fov = fov_override_deg.unwrap_or(self.base_fov_deg);
            let far_plane = (fog.end * 1.5).max(512.0);
            let world_time = self.visual_time().rem_euclid(24_000) as i32;
            let world_day = (self.time_of_day.max(0) / 24_000) as i32;
            let moon_phase = world_day.rem_euclid(8);
            // OptiFine `sunAngle`: 0.0 = sunrise, 0.25 = noon, 0.5 = sunset, 0.75 = midnight
            // Vanilla `celestial_angle`: 0.0 = noon, 0.25 = sunset, 0.5 = midnight, 0.75 = sunrise
            let sun_angle = (sky.celestial_angle + 0.25).rem_euclid(1.0);
            let block_x = render_cam_pos[0].floor() as i32;
            let block_y = (render_cam_pos[1].floor() as i32).clamp(0, 255);
            let block_z = render_cam_pos[2].floor() as i32;
            let (bl_raw, sl_raw) = world.get_light_from_neighbors(block_x, block_y, block_z);
            let eye_block = i32::from(bl_raw) * 16;
            let eye_sky = i32::from(sl_raw) * 16;
            let (held_item_id, held_block_light) = self.held_item_shader_info();
            let is_eye_in_water = if in_water {
                1
            } else if in_lava {
                2
            } else {
                0
            };
            Some(valkyria_render::shaderpack::vk_pipeline::ShaderFrameState {
                menu_moon: None,
                camera_pos: [
                    render_cam_pos[0] as f32,
                    render_cam_pos[1] as f32,
                    render_cam_pos[2] as f32,
                ],
                camera_yaw_rad: cam_yaw_rad,
                camera_pitch_rad: cam_pitch_rad,
                view_fx: view_fx_matrix.unwrap_or(glam::Mat4::IDENTITY),
                fov_deg: eff_fov,
                near: 0.05,
                far: far_plane,
                world_time,
                world_day,
                moon_phase,
                frame_time: delta_secs.clamp(1.0 / 2000.0, 0.25),
                frame_time_counter: self.shader_time_counter,
                sun_angle,
                rain_strength: rain_now,
                wetness: self.shader_wetness,
                sky_color: sky.sky_rgb,
                fog_color: fog.color,
                fog_start: fog.start,
                fog_end: fog.end,
                fog_density,
                eye_brightness: [eye_block, eye_sky],
                held_item_id,
                held_block_light,
                is_eye_in_water,
                night_vision: nv_bright,
                blindness: if blindness_ticks > 0 { 1.0 } else { 0.0 },
                screen_brightness: self.gamma_setting,
                hide_gui: i32::from(hide_gui),
                atlas_size: [
                    self.block_atlas.width as f32,
                    self.block_atlas.height as f32,
                ],
                partial_ticks,
            })
        } else {
            None
        };
        frame_extras.pre_hud_batches = pre_hud_batches;
        frame_extras.hud = None;
        if state.overlay_enabled_for_app {
            self.tuning.update_slot(state.overlay.store.profile().get(ModId::Hotbar),
                self.inventory.selected_hotbar, self.elapsed_secs, delta_secs);
        }
        frame_extras.hud_cached = if hide_gui || !self.spawned {
            None
        } else {
            Some(self.build_vanilla_hud_state_cached(
                Some(world),
                partial_ticks,
                self.f3_debug_open,
                reduced_debug_info,
                entity_hit,
                block_hit.as_ref().map(|b| b.pos),
            ))
        };
        frame_extras.perf_cpu = Some(valkyria_render::LiveCpuPerfSample {
            pump_ns: perf_pump_ns,
            phys_ns: perf_phys_ns,
            ents_ns: perf_ents_ns,
            fp_part_ns: perf_fp_part_ns,
            sky_sh_ns: perf_sky_sh_ns,
            tags_ns: perf_tags_ns,
            hud_ov_ns: t_hud_ov
                .elapsed()
                .as_nanos()
                .saturating_sub(perf_tags_ns as u128)
                .min(u32::MAX as u128) as u32,
            total_ents: self.entities.len() as u32,
            total_tes: self.tile_entities.len() as u32,
        });
        frame_extras.overlay_batches = overlay_batches;
        frame_extras.overlay_cached = overlay_cached;
        frame_extras.screen_open = screen_open;
        frame_extras.screen_batches = screen_batches;
        frame_extras.screen_batches_cached = screen_batches_cached;
        frame_extras.post_doll_batches = post_doll_batches;
        if !debug_line_verts.is_empty() {
            frame_extras.debug_line_verts = debug_line_verts;
        }
        if !self.pending_block_atlas_updates.is_empty() {
            frame_extras.atlas_tile_updates
                .extend(self.pending_block_atlas_updates.drain(..));
        }
        if !self.pending_item_atlas_updates.is_empty() {
            frame_extras.item_atlas_tile_updates
                .extend(self.pending_item_atlas_updates.drain(..));
        }
        if !world_border_verts.is_empty() {
            frame_extras.world_border_verts = world_border_verts;
            frame_extras.world_border_indices = world_border_indices;
        }
        frame_extras.mouse_sensitivity = None;
        frame_extras.invert_y_mouse = invert_y_mouse;
        frame_extras.paper_doll = None;
        frame_extras.paper_doll_skin = None;
        frame_extras.paper_doll_shared = paper_doll_shared;
        frame_extras.gui_3d_book = if hide_gui || !self.spawned {
            None
        } else {
            self.build_gui_enchanting_book(resolution, partial_ticks)
        };
        frame_extras.smooth_camera = false;
        if input.f2_pressed {
            state.request_screenshot(frame_extras);
        }
        frame_extras.filled_map_rgba = self.pending_filled_map_rgba.take();
        frame_extras.banner_rgba = self.pending_banner_rgba.take();
        frame_extras.custom_skin_rgba = self.pending_custom_skin_rgba.take();
        frame_extras.custom_cape_rgba = self.pending_custom_cape_rgba.take();
        if !self.pending_keyed_skin_uploads.is_empty() {
            frame_extras.keyed_skin_uploads
                .extend(self.pending_keyed_skin_uploads.drain(..));
        }
        if !self.pending_keyed_cape_uploads.is_empty() {
            frame_extras.keyed_cape_uploads
                .extend(self.pending_keyed_cape_uploads.drain(..));
        }
        if !self.pending_keyed_banner_uploads.is_empty() {
            frame_extras.keyed_banner_uploads
                .extend(self.pending_keyed_banner_uploads.drain(..));
        }
        if !self.pending_keyed_map_uploads.is_empty() {
            frame_extras.keyed_map_uploads
                .extend(self.pending_keyed_map_uploads.drain(..));
        }
        frame_extras.head_tile_uploads.append(&mut self.extras.heads.pending);
        if !self.pending_keyed_ui_icon_uploads.is_empty() {
            frame_extras.keyed_ui_icon_uploads
                .extend(self.pending_keyed_ui_icon_uploads.drain(..));
        }
        frame_extras.first_person_map_id = self
            .first_person_rendered_item()
            .filter(|st| st.item_id == 358)
            .map(|st| i32::from(st.damage));
        frame_extras.spectator_vision = self.spectator_vision_mode();
        frame_extras.set_clipboard = self.pending_set_clipboard.take();
        frame_extras.reload_resource_packs = None;
        frame_extras.keybind_overrides = None;
        frame_extras.world_changed = std::mem::take(&mut self.extras.world_changed);
        frame_extras.reload_all_chunks = input.f3_a_pressed;
        frame_extras.toggle_fullscreen = input.f11_pressed;
        frame_extras.quit_requested = self.quit_requested;
    }
}

impl LiveController for GameSession {
    fn update(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
    ) -> FrameExtras {
        let mut frame_extras = FrameExtras::default();
        self.update_into(world, camera, input, delta_secs, fps, &mut frame_extras);
        frame_extras
    }

    fn update_into(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
        frame_extras: &mut FrameExtras,
    ) {
        let mut temp_state = SessionInputState::default();
        let default_kb = LiveKeyBindings::default();
        self.update_with_app_state_into(
            world,
            camera,
            input,
            delta_secs,
            fps,
            &mut temp_state,
            &default_kb,
            false,
            false,
            false,
            8,
            true,
            frame_extras,
        );
    }

    fn account_name(&self) -> Option<&str> {
        Some(&self.username)
    }

    fn perf_context(&self) -> String {
        let mode = if self.capabilities.is_flying {
            "CREATIVE-FLY"
        } else {
            "WALK 1.8.9"
        };
        let cam_tag = match self.camera_fx.third_person_mode {
            1 => "F5:3rd-Back",
            2 => "F5:3rd-Front",
            _ => "F5:1st",
        };
        format!(
            "{}:{} ({}) | {} | {} | E=Inv T=Chat Tab=List Q=Drop | chunks:{} ents:{}",
            self.host,
            self.port,
            self.username,
            mode,
            cam_tag,
            self.chunks_received,
            self.entities.len()
        )
    }
}


// Player inventory and hotbar only. Wool metadata is the team color, not a distinct resource.
fn resource_counts(slots: &[Option<ItemStack>], items: &[i16]) -> [u16; valkyria_ui::overlay_state::COUNTER_LIMIT] {
    let mut counts = [0; valkyria_ui::overlay_state::COUNTER_LIMIT];
    for stack in slots.iter().skip(9).take(36).flatten() {
        if let Some(i) = items.iter().take(counts.len()).position(|&id| id == stack.item_id) {
            counts[i] += u16::from(stack.count);
        }
    }
    counts
}

#[test]
fn item_counter_combines_colors_and_hotbar_only() {
    let mut slots = vec![None; 46];
    for (i,id,n,meta) in [(0,35,64,0),(9,35,64,4),(25,35,64,1),(36,35,64,11),(44,35,64,14),
        (11,265,3,0),(12,266,4,0),(13,264,5,0),(14,388,6,0),(45,388,9,0)] {
        slots[i] = Some(ItemStack::new(id,n,meta));
    }
    assert_eq!(resource_counts(&slots, valkyria_ui::overlay_state::BEDWARS_ITEMS), [256,3,4,5,6,0,0,0]);
    slots[42] = Some(ItemStack::new(368, 8, 0));
    slots[12] = Some(ItemStack::new(262, 32, 0));
    slots[18] = Some(ItemStack::new(322, 1, 1));
    assert_eq!(resource_counts(&slots, &[262, 35, 368, 332, 322]), [32,256,8,0,1,0,0,0]);
}
