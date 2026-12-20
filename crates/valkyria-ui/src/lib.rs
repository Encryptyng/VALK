//! Zero-bloat, GPU-ready 2D vanilla Minecraft 1.8.9 UI/HUD geometry builder
//! for Project Valkyria.
//!
//! Produces tightly packed [`UiVertex`] and `u32` index buffers suitable for a
//! single `wgpu` draw call using [`UI_SHADER_WGSL`].

pub mod achievements_and_stats;
pub mod book_and_tooltips;
mod components;
pub mod containers_ui;
pub mod debug_and_widgets;
pub mod extra_containers_ui;
pub mod extra_menus;
pub mod i18n_bridge;
pub mod menus;
pub mod modern_font;
pub mod nametags_and_signs;
pub mod details;
pub mod overlay_state;
pub mod customization;
pub mod overlay_ui;
pub mod options_view;
pub mod quad;
pub mod resource_pack_and_lang_screens;
pub mod screens;
pub mod settings_screens;
pub mod shader_screens;
pub mod tab_and_overlays;
pub mod vanilla_hud;
pub mod world_and_server_screens;

/// Embedded WGSL 2D UI shader (`ui.wgsl`) supporting both solid quads (`uv.x < 0.0`)
/// and bitmap font / atlas textured quads (`uv.x >= 0.0`) in a single draw call.
pub const UI_SHADER_WGSL: &str = include_str!("ui.wgsl");

pub use quad::{
    ASCII_GLYPH_ADVANCES, FONT_GRID_DIM, GLYPH_CELL_PX, SOLID_UV, UiDrawList, UiUniforms,
    UiVertex, glyph_advance, glyph_uv, measure_text, minecraft_color_code,
};
pub use screens::{
    ActiveScreen, BUTTON_HEIGHT, BUTTON_TEXT_DISABLED, BUTTON_TEXT_HOVERED, BUTTON_TEXT_NORMAL,
    BUTTON_WIDTH, CHAT_INPUT_BG_COLOR, CHAT_MAX_LEN, CONTAINER_LABEL_COLOR, CONTAINER_WIDTH,
    ChatInputState, DRAG_SPLIT_HIGHLIGHT_COLOR, INVENTORY_HEIGHT, INVENTORY_SLOT_COUNT,
    INVENTORY_SLOT_POSITIONS, ItemIconAtlas, OUTSIDE_CONTAINER_SLOT, PauseAction, PauseMenuState,
    SCREEN_BACKDROP_COLOR, SLOT_HOVER_COLOR, ScreenDrawBatches, ScreenRenderState, ScreenTexture,
    SlotItem, TOOLTIP_BG_COLOR, TOOLTIP_BORDER_BOTTOM_COLOR, TOOLTIP_BORDER_TOP_COLOR,
    UV_BUTTON_DISABLED, UV_BUTTON_HOVERED, UV_BUTTON_NORMAL, UV_GENERIC_54_BOTTOM, UV_INVENTORY_BG,
    build_active_screen, build_chat_screen, build_chest_screen, build_inventory_screen,
    build_inventory_screen_full, build_pause_screen, chest_layout, chest_slot_at, chest_slot_count,
    chest_slot_pos, clamp_chest_rows, inventory_origin, inventory_slot_at,
    mouse_to_gui, pause_button_at, pause_button_rect,
    push_empty_armor_icons, push_vanilla_tooltip,
};
pub use vanilla_hud::{
    ChatMessage, GUI_SHEET_SIZE, HotbarSlot, ScaledResolution, ScoreboardData, TexturedUiBatch,
    UV_ARMOR_EMPTY, UV_ARMOR_FULL, UV_ARMOR_HALF, UV_BUBBLE_FULL, UV_BUBBLE_POPPING, UV_CROSSHAIR,
    UV_FOOD_CONTAINER, UV_FOOD_FULL, UV_FOOD_HALF, UV_HEART_ABSORPTION_FULL,
    UV_HEART_ABSORPTION_HALF, UV_HEART_CONTAINER, UV_HEART_FULL, UV_HEART_HALF, UV_HOTBAR,
    UV_HOTBAR_SELECTOR, UV_XP_BAR_BG, UiTexture, VanillaHudBatches, VanillaHudState,
    XP_LEVEL_COLOR, build_vanilla_hud, build_vanilla_hud_into, calc_gui_scale, sprite_uv,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::inventory_slot_pos;

    fn assert_valid_draw_list(draw: &UiDrawList) {
        assert_eq!(draw.indices.len() % 6, 0, "indices must be multiples of 6");
        assert_eq!(draw.vertices.len() % 4, 0, "vertices must be multiples of 4");
        assert_eq!(
            draw.vertices.len(),
            draw.quad_count() * 4,
            "every quad must have 4 vertices and 6 indices"
        );

        let vert_count = draw.vertices.len() as u32;
        for &idx in &draw.indices {
            assert!(idx < vert_count, "index {idx} out of bounds ({vert_count})");
        }

        for (i, v) in draw.vertices.iter().enumerate() {
            assert!(v.pos[0].is_finite(), "vertex {i} pos.x is non-finite");
            assert!(v.pos[1].is_finite(), "vertex {i} pos.y is non-finite");
            assert!(v.uv[0].is_finite(), "vertex {i} uv.x is non-finite");
            assert!(v.uv[1].is_finite(), "vertex {i} uv.y is non-finite");
            for c in 0..4 {
                assert!(v.color[c].is_finite(), "vertex {i} color[{c}] is non-finite");
                assert!(
                    (0.0..=1.0).contains(&v.color[c]),
                    "vertex {i} color[{c}] out of [0, 1]: {}",
                    v.color[c]
                );
            }
        }
    }

    #[test]
    fn draw_list_quad_border_and_ascii_text() {
        let mut draw = UiDrawList::new();
        assert!(draw.is_empty());

        // Solid rect uses SOLID_UV sentinel (`uv.x < 0.0`).
        draw.push_rect(10.0, 20.0, 100.0, 50.0, [0.2, 0.4, 0.8, 1.0]);
        assert_eq!(draw.quad_count(), 1);
        assert_eq!(draw.vertices[0].uv, SOLID_UV);
        assert!(draw.vertices[0].uv[0] < 0.0);

        // Border emits 4 non-overlapping edge quads.
        draw.push_border(10.0, 20.0, 100.0, 50.0, 2.0, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(draw.quad_count(), 5);

        // Textured rect emits positive UVs.
        let uv = glyph_uv(b'A');
        assert_eq!(uv, [1.0 / 16.0, 4.0 / 16.0, 2.0 / 16.0, 5.0 / 16.0]);
        draw.push_textured_rect(0.0, 0.0, 16.0, 16.0, uv, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(draw.quad_count(), 6);
        assert!(draw.vertices[20].uv[0] >= 0.0);

        // Text with spaces & shadow: "Hi !" has 3 visible glyphs * 2 (shadow + fg) = 6 quads.
        let before = draw.quad_count();
        let w = draw.push_text(4.0, 8.0, 2.0, "§aHi !", [1.0, 1.0, 1.0, 1.0], true);
        assert_eq!(draw.quad_count() - before, 6);
        let expected_w = (glyph_advance(b'H')
            + glyph_advance(b'i')
            + glyph_advance(b' ')
            + glyph_advance(b'!'))
            * 2.0;
        assert!((w - expected_w).abs() < 1e-4);
        assert!((measure_text(2.0, "§aHi !") - expected_w).abs() < 1e-4);

        // Verify packed vertex byte size matches `UiVertex` (32 bytes).
        assert_eq!(std::mem::size_of::<UiVertex>(), 32);
        assert_eq!(std::mem::size_of::<UiUniforms>(), 16);
        assert_eq!(draw.vertex_bytes().len(), draw.vertices.len() * 32);
        assert_eq!(draw.index_bytes().len(), draw.indices.len() * 4);

        assert_valid_draw_list(&draw);
    }

    #[test]
    fn shader_source_contains_entry_points() {
        assert!(UI_SHADER_WGSL.contains("fn vs_main"));
        assert!(UI_SHADER_WGSL.contains("fn fs_main"));
        assert!(UI_SHADER_WGSL.contains("uv.x < 0.0"));
    }

    fn quad_uvs(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
        let base = quad_idx * 4;
        [
            list.vertices[base].uv[0],
            list.vertices[base].uv[1],
            list.vertices[base + 2].uv[0],
            list.vertices[base + 2].uv[1],
        ]
    }

    fn quad_rect(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
        let base = quad_idx * 4;
        let x0 = list.vertices[base].pos[0];
        let y0 = list.vertices[base].pos[1];
        let x1 = list.vertices[base + 2].pos[0];
        let y1 = list.vertices[base + 2].pos[1];
        [x0, y0, x1 - x0, y1 - y0]
    }

    #[test]
    fn scaled_resolution_matches_vanilla_189() {
        // 1280x720 Auto (0) -> scale 3 -> 427x240
        let r720 = calc_gui_scale(1280, 720, 0);
        assert_eq!(r720.scale_factor, 3);
        assert_eq!(r720.scaled_width, 427);
        assert_eq!(r720.scaled_height, 240);

        // 1920x1080 Auto (0) -> scale 4 -> 480x270
        let r1080 = calc_gui_scale(1920, 1080, 0);
        assert_eq!(r1080.scale_factor, 4);
        assert_eq!(r1080.scaled_width, 480);
        assert_eq!(r1080.scaled_height, 270);

        // 854x480 Auto (0) -> scale 2 -> 427x240
        let r480 = calc_gui_scale(854, 480, 0);
        assert_eq!(r480.scale_factor, 2);
        assert_eq!(r480.scaled_width, 427);
        assert_eq!(r480.scaled_height, 240);

        // Manual setting (Normal = 2) on 1920x1080 -> scale 2 -> 960x540
        let r_normal = calc_gui_scale(1920, 1080, 2);
        assert_eq!(r_normal.scale_factor, 2);
        assert_eq!(r_normal.scaled_width, 960);
        assert_eq!(r_normal.scaled_height, 540);

        // Manual setting capped by 320x240 floor on 854x480
        let r_capped = calc_gui_scale(854, 480, 3);
        assert_eq!(r_capped.scale_factor, 2);

        // Force unicode forces odd scale 3 -> even scale 2 on 1280x720
        let r_unicode = ScaledResolution::new(1280, 720, 0, true);
        assert_eq!(r_unicode.scale_factor, 2);
        assert_eq!(r_unicode.scaled_width, 640);
        assert_eq!(r_unicode.scaled_height, 360);
    }

    #[test]
    fn vanilla_hud_exact_uvs_and_positions() {
        let mut state = VanillaHudState::default();
        state.selected_slot = 3;
        state.health = 15.0; // 7 full hearts + 1 half heart + 2 empty
        state.max_health = 20.0;
        state.armor = 13; // 6 full + 1 half + 3 empty
        state.food_level = 17; // 8 full + 1 half + 1 empty
        state.xp_progress = 0.5; // (int)(0.5 * 183) = 91 px wide
        state.xp_level = 30;

        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_scale = res.scale_factor as f32;
        let gui_width = res.scaled_width as i32; // 427
        let gui_height = res.scaled_height as i32; // 240

        let batches = build_vanilla_hud(1280, 720, 0, &state);
        assert_valid_draw_list(&batches.widgets);
        assert_valid_draw_list(&batches.icons);
        assert_valid_draw_list(&batches.solid);
        assert_valid_draw_list(&batches.font);

        // 1. Hotbar (`widgets.png`): 2 quads (bar + active selector)
        assert_eq!(batches.widgets.quad_count(), 2);
        assert_eq!(quad_uvs(&batches.widgets, 0), [0.0, 0.0, 182.0 / 256.0, 22.0 / 256.0]);
        assert_eq!(
            quad_rect(&batches.widgets, 0),
            [
                ((gui_width / 2 - 91) as f32) * gui_scale,
                ((gui_height - 22) as f32) * gui_scale,
                182.0 * gui_scale,
                22.0 * gui_scale
            ]
        );
        assert_eq!(
            quad_uvs(&batches.widgets, 1),
            [0.0, 22.0 / 256.0, 24.0 / 256.0, 44.0 / 256.0]
        );
        assert_eq!(
            quad_rect(&batches.widgets, 1),
            [
                ((gui_width / 2 - 91 - 1 + 3 * 20) as f32) * gui_scale,
                ((gui_height - 22 - 1) as f32) * gui_scale,
                24.0 * gui_scale,
                22.0 * gui_scale
            ]
        );

        // 2. Crosshair (`icons.png`, dedicated inversion-blend batch) & Icons (`icons.png`):
        // - Crosshair: 1 quad at index 0 -> UV (0, 0, 16, 16) at (sw/2 - 7, sh/2 - 7)
        assert_eq!(quad_uvs(&batches.crosshair, 0), [0.0, 0.0, 16.0 / 256.0, 16.0 / 256.0]);
        assert_eq!(
            quad_rect(&batches.crosshair, 0),
            [
                ((gui_width / 2 - 7) as f32) * gui_scale,
                ((gui_height / 2 - 7) as f32) * gui_scale,
                16.0 * gui_scale,
                16.0 * gui_scale
            ]
        );

        // - Armor: 10 quads at indices 0..=9 at y = sh - 49
        //   slot 0..5 -> full (34, 9, 9, 9), slot 6 -> half (25, 9, 9, 9), slot 7..9 -> empty (16, 9, 9, 9)
        assert_eq!(quad_uvs(&batches.icons, 0), sprite_uv(34, 9, 9, 9));
        assert_eq!(
            quad_rect(&batches.icons, 0),
            [
                ((gui_width / 2 - 91) as f32) * gui_scale,
                ((gui_height - 49) as f32) * gui_scale,
                9.0 * gui_scale,
                9.0 * gui_scale
            ]
        );
        assert_eq!(quad_uvs(&batches.icons, 6), sprite_uv(25, 9, 9, 9));
        assert_eq!(quad_uvs(&batches.icons, 7), sprite_uv(16, 9, 9, 9));

        // - Hearts: drawn i = 9 down to 0 at y = sh - 39:
        //   10 containers + 7 full + 1 half = 18 quads (indices 11..29)
        let mut heart_containers = 0;
        let mut heart_full = 0;
        let mut heart_half = 0;
        let mut food_containers = 0;
        let mut food_full = 0;
        let mut food_half = 0;
        let mut saw_xp_bg = false;
        let mut saw_xp_fill = false;

        let expected_xp_fill_uv = sprite_uv(0, 69, 91, 5);
        for q in 0..batches.icons.quad_count() {
            let uv = quad_uvs(&batches.icons, q);
            let rect = quad_rect(&batches.icons, q);
            if uv == UV_HEART_CONTAINER {
                heart_containers += 1;
                assert_eq!(rect[1], ((gui_height - 39) as f32) * gui_scale);
            } else if uv == UV_HEART_FULL {
                heart_full += 1;
            } else if uv == UV_HEART_HALF {
                heart_half += 1;
            } else if uv == UV_FOOD_CONTAINER {
                food_containers += 1;
                assert_eq!(rect[1], ((gui_height - 39) as f32) * gui_scale);
            } else if uv == UV_FOOD_FULL {
                food_full += 1;
            } else if uv == UV_FOOD_HALF {
                food_half += 1;
            } else if uv == UV_XP_BAR_BG {
                saw_xp_bg = true;
                assert_eq!(
                    rect,
                    [
                        ((gui_width / 2 - 91) as f32) * gui_scale,
                        ((gui_height - 29) as f32) * gui_scale,
                        182.0 * gui_scale,
                        5.0 * gui_scale
                    ]
                );
            } else if uv == expected_xp_fill_uv {
                saw_xp_fill = true;
                assert_eq!(
                    rect,
                    [
                        ((gui_width / 2 - 91) as f32) * gui_scale,
                        ((gui_height - 29) as f32) * gui_scale,
                        91.0 * gui_scale,
                        5.0 * gui_scale
                    ]
                );
            }
        }
        assert_eq!(heart_containers, 10);
        assert_eq!(heart_full, 7);
        assert_eq!(heart_half, 1);
        assert_eq!(food_containers, 10);
        assert_eq!(food_full, 8);
        assert_eq!(food_half, 1);
        assert!(saw_xp_bg, "missing XP bar background quad");
        assert!(saw_xp_fill, "missing XP bar filled quad");

        // 3. XP Level "30": 2 glyphs * (4 black outlines + 1 green fg) = 10 quads in `font`
        assert_eq!(batches.font.quad_count(), 10);
        // Last 2 quads are green `#80FF20`
        let last_v = batches.font.vertices.last().unwrap();
        assert_eq!(last_v.color, XP_LEVEL_COLOR);

        // 4. Ordered TexturedUiBatch conversion preserves all 4 texture buckets
        let ordered = batches.into_batches();
        assert_eq!(ordered[0].texture, UiTexture::GuiWidgets);
        assert_eq!(ordered[1].texture, UiTexture::GuiIcons);
        assert_eq!(ordered[2].texture, UiTexture::Solid);
        assert_eq!(ordered[3].texture, UiTexture::FontAscii);
    }

    fn assert_valid_screen_batches(batches: &ScreenDrawBatches) {
        for (i, (_, list)) in batches.batches.iter().enumerate() {
            assert!(!list.is_empty(), "screen batch {i} should not be empty after prune");
            assert_valid_draw_list(list);
        }
    }

    #[test]
    fn inventory_45_slots_hit_test_and_outside_drop() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_scale = res.scale_factor as f32;
        let (gui_left, gui_top) = inventory_origin(res);
        assert_eq!(gui_left, (427 - 176) / 2); // 125
        assert_eq!(gui_top, (240 - 166) / 2); // 37

        // Verify key exact 1.8.9 slot coordinates from ContainerPlayer.java
        assert_eq!(inventory_slot_pos(0), Some((144, 36))); // craft output
        assert_eq!(inventory_slot_pos(1), Some((88, 26))); // 2x2 craft top-left
        assert_eq!(inventory_slot_pos(2), Some((106, 26))); // 2x2 craft top-right
        assert_eq!(inventory_slot_pos(3), Some((88, 44))); // 2x2 craft bottom-left
        assert_eq!(inventory_slot_pos(4), Some((106, 44))); // 2x2 craft bottom-right
        assert_eq!(inventory_slot_pos(5), Some((8, 8))); // helmet
        assert_eq!(inventory_slot_pos(8), Some((8, 62))); // boots
        assert_eq!(inventory_slot_pos(9), Some((8, 84))); // main inv (0,0)
        assert_eq!(inventory_slot_pos(35), Some((152, 120))); // main inv (2,8)
        assert_eq!(inventory_slot_pos(36), Some((8, 142))); // hotbar 0
        assert_eq!(inventory_slot_pos(44), Some((152, 142))); // hotbar 8
        assert_eq!(inventory_slot_pos(45), None);

        // Every single one of the 45 slots must hit-test cleanly at its center and corners
        for slot in 0..INVENTORY_SLOT_COUNT {
            let (sx, sy) = INVENTORY_SLOT_POSITIONS[slot];
            let center_x = ((gui_left + sx + 8) as f32) * gui_scale;
            let center_y = ((gui_top + sy + 8) as f32) * gui_scale;
            assert_eq!(
                inventory_slot_at(res, center_x, center_y),
                Some(slot as i16),
                "center hit-test failed for inventory slot {slot}"
            );

            // Top-left boundary (sx - 1, sy - 1) and bottom-right boundary (sx + 16, sy + 16)
            assert_eq!(
                inventory_slot_at(res, ((gui_left + sx - 1) as f32) * gui_scale, ((gui_top + sy - 1) as f32) * gui_scale),
                Some(slot as i16),
                "min-edge hit-test failed for inventory slot {slot}"
            );
            assert_eq!(
                inventory_slot_at(res, ((gui_left + sx + 16) as f32) * gui_scale, ((gui_top + sy + 16) as f32) * gui_scale),
                Some(slot as i16),
                "max-edge hit-test failed for inventory slot {slot}"
            );
        }

        // Inside 176x166 box padding (player model box at (50, 40) and gap between inv & hotbar y=139) -> None
        assert_eq!(
            inventory_slot_at(res, ((gui_left + 50) as f32) * gui_scale, ((gui_top + 40) as f32) * gui_scale),
            None
        );
        assert_eq!(
            inventory_slot_at(res, ((gui_left + 16) as f32) * gui_scale, ((gui_top + 139) as f32) * gui_scale),
            None
        );

        // Outside the 176x166 box on all 4 sides -> Some(-999)
        assert_eq!(
            inventory_slot_at(res, ((gui_left - 1) as f32) * gui_scale, ((gui_top + 50) as f32) * gui_scale),
            Some(-999)
        );
        assert_eq!(
            inventory_slot_at(res, ((gui_left + CONTAINER_WIDTH) as f32) * gui_scale, ((gui_top + 50) as f32) * gui_scale),
            Some(-999)
        );
        assert_eq!(
            inventory_slot_at(res, ((gui_left + 50) as f32) * gui_scale, ((gui_top - 1) as f32) * gui_scale),
            Some(-999)
        );
        assert_eq!(
            inventory_slot_at(res, ((gui_left + 50) as f32) * gui_scale, ((gui_top + INVENTORY_HEIGHT) as f32) * gui_scale),
            Some(-999)
        );
        assert_eq!(inventory_slot_at(res, 0.0, 0.0), Some(-999));

        // NaN mouse coordinates return None safely
        assert_eq!(inventory_slot_at(res, f32::NAN, 100.0), None);
    }

    #[test]
    fn chest_slot_hit_testing_single_and_double() {
        let res = calc_gui_scale(1920, 1080, 0); // scale 4, 480x270
        let gui_scale = res.scale_factor as f32;

        // Single chest (3 rows -> 27 + 36 = 63 slots) and double chest (6 rows -> 54 + 36 = 90 slots)
        for &rows in &[3u8, 6u8] {
            let (gui_left, gui_top, y_size) = chest_layout(res, rows);
            assert_eq!(y_size, 114 + (rows as i32) * 18);
            let total = chest_slot_count(rows);
            assert_eq!(total, (rows as usize) * 9 + 36);

            for slot in 0..total {
                let (sx, sy) = chest_slot_pos(rows, slot).unwrap();
                let mx = ((gui_left + sx + 8) as f32) * gui_scale;
                let my = ((gui_top + sy + 8) as f32) * gui_scale;
                assert_eq!(
                    chest_slot_at(res, rows, mx, my),
                    Some(slot as i16),
                    "chest (rows={rows}) slot {slot} hit-test failed"
                );
            }

            // Title bar padding (rel_x=10, rel_y=6) -> None
            assert_eq!(
                chest_slot_at(res, rows, ((gui_left + 10) as f32) * gui_scale, ((gui_top + 6) as f32) * gui_scale),
                None
            );

            // Outside container box -> Some(-999)
            assert_eq!(
                chest_slot_at(res, rows, ((gui_left - 2) as f32) * gui_scale, ((gui_top + 20) as f32) * gui_scale),
                Some(-999)
            );
            assert_eq!(
                chest_slot_at(res, rows, ((gui_left + 20) as f32) * gui_scale, ((gui_top + y_size) as f32) * gui_scale),
                Some(-999)
            );
        }

        // Row clamping protects against out-of-range inputs
        assert_eq!(clamp_chest_rows(0), 1);
        assert_eq!(clamp_chest_rows(9), 6);
    }

    #[test]
    fn chat_input_editing_submission_and_history() {
        let mut chat = ChatInputState::new();
        assert_eq!(chat.text, "");
        assert_eq!(chat.cursor, 0);
        assert_eq!(chat.submit(), None);

        // Typing, cursor movement, mid-string insertion, and backspace
        for ch in "hello world".chars() {
            chat.push_char(ch);
        }
        assert_eq!(chat.text, "hello world");
        assert_eq!(chat.cursor, 11);

        chat.backspace();
        assert_eq!(chat.text, "hello worl");
        chat.push_char('d');
        chat.move_left();
        chat.move_left();
        chat.push_char('!');
        assert_eq!(chat.text, "hello wor!ld");
        chat.backspace();
        assert_eq!(chat.text, "hello world");

        // Control chars are ignored
        chat.push_char('\n');
        chat.push_char('\0');
        assert_eq!(chat.text, "hello world");

        // Submit records history and clears input
        assert_eq!(chat.submit(), Some("hello world".to_string()));
        assert_eq!(chat.text, "");
        assert_eq!(chat.cursor, 0);
        assert_eq!(chat.history, vec!["hello world".to_string()]);

        // Consecutive duplicate is not duplicated in history
        chat.open_with("hello world");
        assert_eq!(chat.submit(), Some("hello world".to_string()));
        assert_eq!(chat.history.len(), 1);

        // Second unique message
        chat.open_with("/play duels_uhc_duel");
        assert_eq!(chat.submit(), Some("/play duels_uhc_duel".to_string()));
        assert_eq!(chat.history.len(), 2);

        // History navigation Up -> Up -> clamp -> Down -> Down (clears)
        chat.history_up();
        assert_eq!(chat.history_idx, Some(1));
        assert_eq!(chat.text, "/play duels_uhc_duel");
        assert_eq!(chat.cursor, chat.text.len());

        chat.history_up();
        assert_eq!(chat.history_idx, Some(0));
        assert_eq!(chat.text, "hello world");

        chat.history_up(); // clamped at oldest
        assert_eq!(chat.history_idx, Some(0));
        assert_eq!(chat.text, "hello world");

        chat.history_down();
        assert_eq!(chat.history_idx, Some(1));
        assert_eq!(chat.text, "/play duels_uhc_duel");

        chat.history_down();
        assert_eq!(chat.history_idx, None);
        assert_eq!(chat.text, "");
        assert_eq!(chat.cursor, 0);

        // Enforces vanilla 100-char limit
        for _ in 0..150 {
            chat.push_char('a');
        }
        assert_eq!(chat.text.len(), CHAT_MAX_LEN);
    }

    #[test]
    fn pause_menu_button_hit_testing_and_hover_uvs() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_scale = res.scale_factor as f32;

        for (action, expected_w) in [
            (PauseAction::BackToGame, 200),
            (PauseAction::Achievements, 98),
            (PauseAction::Statistics, 98),
            (PauseAction::Options, 98),
            (PauseAction::OpenToLan, 98),
            (PauseAction::Disconnect, 200),
        ] {
            let (bx, by, bw, bh) = pause_button_rect(res, action);
            assert_eq!(bw, expected_w);
            assert_eq!(bh, 20);
            assert_eq!(
                pause_button_at(res, ((bx + bw / 2) as f32) * gui_scale, ((by + bh / 2) as f32) * gui_scale),
                Some(action)
            );
        }

        // Far corner hits no button
        assert_eq!(pause_button_at(res, 0.0, 0.0), None);

        // Hovering BackToGame switches ONLY button #0 UV to (0, 86, 200, 20);
        // OpenToLan is disabled in multiplayer (`(0, 46)`).
        let (fx, fy, fw, fh) = pause_button_rect(res, PauseAction::BackToGame);
        let pause_state = PauseMenuState::default();
        let batches = build_pause_screen(
            res,
            &pause_state,
            ((fx + fw / 2) as f32) * gui_scale,
            ((fy + fh / 2) as f32) * gui_scale,
        );
        assert!(!batches.is_empty());
        assert_valid_screen_batches(&batches);

        let widgets = batches
            .batches
            .iter()
            .find(|(tex, _)| *tex == ScreenTexture::GuiWidgets)
            .map(|(_, list)| list)
            .expect("pause screen must include GuiWidgets batch");
        // 2 full-width buttons (1 quad each) + 4 half-width 98px buttons (2 quads each) = 10 quads
        assert_eq!(widgets.quad_count(), 10);
        assert_eq!(quad_uvs(widgets, 0), UV_BUTTON_HOVERED);
        assert_eq!(quad_uvs(widgets, 1)[1], UV_BUTTON_NORMAL[1]);
        assert_eq!(quad_uvs(widgets, 7)[1], UV_BUTTON_DISABLED[1]);
        assert_eq!(quad_uvs(widgets, 9), UV_BUTTON_NORMAL);
    }

    #[test]
    fn all_four_screens_produce_non_empty_finite_batches() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_scale = res.scale_factor as f32;

        // ActiveScreen::None produces empty batches
        let none_batches =
            build_active_screen(res, &ActiveScreen::None, &ScreenRenderState::default());
        assert!(none_batches.is_empty());

        // 1. GuiInventory with items, hover highlight, and vanilla purple tooltip
        let mut inv_slots = vec![SlotItem::default(); INVENTORY_SLOT_COUNT];
        let mut sword = SlotItem::textured(
            276,
            1,
            ItemIconAtlas::Items,
            [0.0, 0.0, 0.0625, 0.0625],
            "§bDiamond Sword",
        );
        sword.lore = vec!["Sharpness V".to_string(), "Unbreaking III".to_string()];
        inv_slots[36] = sword;
        inv_slots[9] = SlotItem::swatch(1, 64, [0.5, 0.5, 0.5, 1.0], "Stone");
        inv_slots[10] = SlotItem::textured(
            3,
            32,
            ItemIconAtlas::Blocks,
            [0.0625, 0.0, 0.125, 0.0625],
            "Dirt",
        );

        let (inventory_left, inventory_top) = inventory_origin(res);
        let (s36_x, s36_y) = INVENTORY_SLOT_POSITIONS[36];
        let hover_x = ((inventory_left + s36_x + 8) as f32) * gui_scale;
        let hover_y = ((inventory_top + s36_y + 8) as f32) * gui_scale;

        let inv_batches = build_active_screen(
            res,
            &ActiveScreen::Inventory,
            &ScreenRenderState {
                mouse_x_px: hover_x,
                mouse_y_px: hover_y,
                slots: &inv_slots,
                ..ScreenRenderState::default()
            },
        );
        assert!(!inv_batches.is_empty());
        assert_valid_screen_batches(&inv_batches);
        assert!(inv_batches.batches.iter().any(|(t, _)| *t == ScreenTexture::GuiInventory));
        assert!(inv_batches.batches.iter().any(|(t, _)| *t == ScreenTexture::ItemAtlas));
        assert!(inv_batches.batches.iter().any(|(t, _)| *t == ScreenTexture::BlockAtlas));
        // Hover highlight & purple tooltip colors must be present in Solid batches
        let has_hover_highlight = inv_batches.batches.iter().any(|(t, list)| {
            *t == ScreenTexture::Solid
                && list.vertices.iter().any(|v| v.color == SLOT_HOVER_COLOR)
        });
        let has_tooltip_bg = inv_batches.batches.iter().any(|(t, list)| {
            *t == ScreenTexture::Solid
                && list.vertices.iter().any(|v| v.color == TOOLTIP_BG_COLOR)
        });
        let has_tooltip_border = inv_batches.batches.iter().any(|(t, list)| {
            *t == ScreenTexture::Solid
                && list.vertices.iter().any(|v| v.color == TOOLTIP_BORDER_TOP_COLOR)
                && list.vertices.iter().any(|v| v.color == TOOLTIP_BORDER_BOTTOM_COLOR)
        });
        assert!(has_hover_highlight, "inventory must draw white hover highlight");
        assert!(has_tooltip_bg, "inventory must draw #100010F0 tooltip background");
        assert!(has_tooltip_border, "inventory must draw purple gradient tooltip border");

        // With a cursor-held item, tooltip is suppressed while cursor item renders
        let cursor_item = SlotItem::swatch(322, 16, [1.0, 0.85, 0.2, 1.0], "Golden Apple");
        let inv_held = build_inventory_screen(res, &inv_slots, Some(&cursor_item), hover_x, hover_y);
        assert_valid_screen_batches(&inv_held);
        let held_has_tooltip = inv_held.batches.iter().any(|(t, list)| {
            *t == ScreenTexture::Solid
                && list.vertices.iter().any(|v| v.color == TOOLTIP_BG_COLOR)
        });
        assert!(!held_has_tooltip, "tooltip must be suppressed while holding an item on cursor");

        // 2. GuiChest (3-row chest)
        let mut chest_slots = vec![SlotItem::default(); chest_slot_count(3)];
        chest_slots[0] = SlotItem::swatch(264, 12, [0.3, 0.9, 1.0, 1.0], "Diamond");
        let (cl, ct, _) = chest_layout(res, 3);
        let (c0x, c0y) = chest_slot_pos(3, 0).unwrap();
        let chest_batches = build_active_screen(
            res,
            &ActiveScreen::Chest {
                title: "Ender Chest".to_string(),
                rows: 3,
            },
            &ScreenRenderState {
                mouse_x_px: ((cl + c0x + 8) as f32) * gui_scale,
                mouse_y_px: ((ct + c0y + 8) as f32) * gui_scale,
                slots: &chest_slots,
                ..ScreenRenderState::default()
            },
        );
        assert!(!chest_batches.is_empty());
        assert_valid_screen_batches(&chest_batches);
        let generic54 = chest_batches
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::GuiGeneric54)
            .map(|(_, l)| l)
            .expect("chest screen must include GuiGeneric54 batch");
        assert_eq!(generic54.quad_count(), 2);
        assert_eq!(quad_uvs(generic54, 0), sprite_uv(0, 0, 176, 3 * 18 + 17));
        assert_eq!(quad_uvs(generic54, 1), UV_GENERIC_54_BOTTOM);

        // 3. GuiChat (cursor blink ON at t=0.0 vs OFF at t=0.35)
        let mut chat = ChatInputState::new();
        chat.open_with("/gg");
        let chat_on = build_chat_screen(res, &chat, 0.0);
        let chat_off = build_chat_screen(res, &chat, 0.35);
        assert!(!chat_on.is_empty());
        assert!(!chat_off.is_empty());
        assert_valid_screen_batches(&chat_on);
        assert_valid_screen_batches(&chat_off);
        assert!(
            chat_on.total_quad_count() > chat_off.total_quad_count(),
            "blinking '_' cursor should add quads during ON phase"
        );
        let chat_bar = chat_on
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::Solid)
            .map(|(_, l)| l)
            .expect("chat screen must draw translucent bar");
        assert_eq!(
            quad_rect(chat_bar, 0),
            [2.0 * gui_scale, ((240 - 14) as f32) * gui_scale, ((427 - 4) as f32) * gui_scale, 12.0 * gui_scale]
        );

        // 4. GuiIngameMenu (PauseMenu) + hostile NaN mouse test
        let pause_batches = build_active_screen(
            res,
            &ActiveScreen::PauseMenu,
            &ScreenRenderState {
                mouse_x_px: f32::NAN,
                mouse_y_px: f32::INFINITY,
                time_secs: f64::NAN,
                ..ScreenRenderState::default()
            },
        );
        assert!(!pause_batches.is_empty());
        assert_valid_screen_batches(&pause_batches);
    }
}
