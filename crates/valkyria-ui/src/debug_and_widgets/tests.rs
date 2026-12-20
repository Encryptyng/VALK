use super::*;
use crate::vanilla_hud::calc_gui_scale;

fn assert_valid_draw_list(draw: &UiDrawList) {
    assert_eq!(draw.indices.len() % 6, 0, "indices must be multiples of 6");
    assert_eq!(draw.vertices.len() % 4, 0, "vertices must be multiples of 4");
    assert_eq!(draw.vertices.len(), draw.quad_count() * 4);
    let vert_count = draw.vertices.len() as u32;
    for &idx in &draw.indices {
        assert!(idx < vert_count, "index {idx} out of bounds ({vert_count})");
    }
    for (i, v) in draw.vertices.iter().enumerate() {
        assert!(v.pos[0].is_finite(), "vertex {i} pos.x non-finite");
        assert!(v.pos[1].is_finite(), "vertex {i} pos.y non-finite");
        assert!(v.uv[0].is_finite(), "vertex {i} uv.x non-finite");
        assert!(v.uv[1].is_finite(), "vertex {i} uv.y non-finite");
        for c in 0..4 {
            assert!(v.color[c].is_finite(), "vertex {i} color[{c}] non-finite");
            assert!(
                (0.0..=1.0).contains(&v.color[c]),
                "vertex {i} color[{c}] out of [0, 1]: {}",
                v.color[c]
            );
        }
    }
}

fn assert_valid_batches(batches: &ScreenDrawBatches) {
    for (_, list) in &batches.batches {
        assert_valid_draw_list(list);
    }
}

fn quad_rect(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
    let base = quad_idx * 4;
    let x0 = list.vertices[base].pos[0];
    let y0 = list.vertices[base].pos[1];
    let x1 = list.vertices[base + 2].pos[0];
    let y1 = list.vertices[base + 2].pos[1];
    [x0, y0, x1 - x0, y1 - y0]
}

fn sample_debug_state() -> DebugOverlayState {
    let mut s = DebugOverlayState {
        version: "Minecraft 1.8.9 (1.8.9/Muninn)".to_string(),
        fps: 240,
        chunk_updates: 12,
        fps_limit_label: "inf".to_string(),
        visible_chunks: 142,
        total_chunks: 4624,
        render_distance: 12,
        rendered_entities: 18,
        total_entities: 64,
        yaw: 179.6,
        pitch: -12.5,
        biome: "Forest".to_string(),
        light_total: 15,
        light_sky: 15,
        light_block: 7,
        local_difficulty: 2.25,
        day_count: 14,
        targeted_block: Some(TargetedBlockInfo::new(
            [-12, 64, 33],
            "minecraft:grass",
            vec![("snowy".to_string(), "false".to_string())],
        )),
        os_info: "Windows 11 64bit".to_string(),
        cpu_info: "16x AMD Ryzen 7 7800X3D".to_string(),
        ram_used_mb: 512,
        ram_total_mb: 2048,
        gpu_adapter: "NVIDIA GeForce RTX 4080".to_string(),
        gpu_backend: "Vulkan".to_string(),
        display_width: 1920,
        display_height: 1080,
        ..DebugOverlayState::default()
    };
    s.set_player_position(-12.345, 64.0, 33.789);
    s
}

// ------------------------------------------------------------------------
// 1. F3 Debug Overlay (`GuiOverlayDebug`) Tests
// ------------------------------------------------------------------------

#[test]
fn f3_debug_cardinal_facing_and_position_derivation() {
    // Exact vanilla 1.8.9 yaw cardinal mapping
    assert_eq!(debug_facing_from_yaw(0.0), ("south", "Towards positive Z", 0.0));
    assert_eq!(debug_facing_from_yaw(90.0), ("west", "Towards negative X", 90.0));
    assert_eq!(debug_facing_from_yaw(180.0), ("north", "Towards negative Z", -180.0));
    assert_eq!(debug_facing_from_yaw(-180.0), ("north", "Towards negative Z", -180.0));
    assert_eq!(debug_facing_from_yaw(-90.0), ("east", "Towards positive X", -90.0));
    assert_eq!(debug_facing_from_yaw(270.0), ("east", "Towards positive X", -90.0));
    assert_eq!(debug_facing_from_yaw(f32::NAN), ("south", "Towards positive Z", 0.0));

    // Negative coordinate floor + chunk/local bit-math
    let mut st = DebugOverlayState::default();
    st.set_player_position(-0.25, 64.5, -16.1);
    assert_eq!(st.block_pos, [-1, 64, -17]);
    assert_eq!(st.chunk_pos, [-1, 4, -2]);
    assert_eq!(st.chunk_local_pos, [15, 0, 15]);
}

#[test]
fn f3_debug_lines_and_geometry_match_vanilla_189() {
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let gui_width = res.scaled_width as i32;
    let state = sample_debug_state();

    let left_lines = format_debug_left_lines(&state);
    let right_lines = format_debug_right_lines(&state, res);

    // Verify all required telemetry fields appear with vanilla formatting
    assert!(left_lines[0].contains("1.8.9"));
    assert!(left_lines[1].contains("240 fps (12 chunk updates)"));
    assert!(left_lines[2].contains("C: 142/4624"));
    assert!(left_lines[3].contains("E: 18/64"));
    assert!(left_lines[4].is_empty(), "vanilla spacer line between perf and spatial");
    assert_eq!(left_lines[5], "XYZ: -12.345 / 64.00000 / 33.789");
    assert_eq!(left_lines[6], "Block: -13 64 33");
    assert_eq!(left_lines[7], "Chunk: 3 0 1 in -1 4 2");
    assert_eq!(
        left_lines[8],
        "Facing: north (Towards negative Z) (179.6 / -12.5)"
    );
    assert_eq!(left_lines[9], "Biome: Forest");
    assert_eq!(left_lines[10], "Light: 15 (15 sky, 7 block)");
    assert_eq!(left_lines[11], "Local Difficulty: 2.25 (Day 14)");
    assert_eq!(left_lines[12], "Looking at: -12 64 33");

    assert!(right_lines.iter().any(|l| l == "OS: Windows 11 64bit"));
    assert!(right_lines.iter().any(|l| l == "Mem: 25% 512/2048MB"));
    assert!(right_lines.iter().any(|l| l == "CPU: 16x AMD Ryzen 7 7800X3D"));
    assert!(right_lines.iter().any(|l| l == "Display: 1920x1080 (Vulkan)"));
    assert!(right_lines.iter().any(|l| l == "NVIDIA GeForce RTX 4080"));
    assert!(right_lines.iter().any(|l| l == "minecraft:grass"));
    assert!(right_lines.iter().any(|l| l == "snowy: §cfalse"));

    // Build batches: must emit exactly 2 batches (Solid bars + FontAscii text)
    let batches = build_f3_debug_overlay(res, &state);
    assert_valid_batches(&batches);
    assert_eq!(batches.batches.len(), 2);
    assert_eq!(batches.batches[0].0, ScreenTexture::Solid);
    assert_eq!(batches.batches[1].0, ScreenTexture::FontAscii);

    let solid = &batches.batches[0].1;
    let font = &batches.batches[1].1;

    let non_empty_left = left_lines.iter().filter(|l| !l.is_empty()).count();
    let non_empty_right = right_lines.iter().filter(|l| !l.is_empty()).count();
    assert_eq!(solid.quad_count(), non_empty_left + non_empty_right);

    // Verify exact 0x90505050 backdrop color and #E0E0E0 crisp text (no shadow)
    assert_eq!(solid.vertices[0].color, F3_LINE_BG_COLOR);
    assert_eq!(font.vertices[0].color, F3_TEXT_COLOR);

    // Line 0 (left column): x = 1, y = 1, w = text_w + 2, h = 9
    let line0_w = measure_text(1.0, &left_lines[0]).ceil() as i32;
    assert_eq!(
        quad_rect(solid, 0),
        [1.0 * gui_scale, 1.0 * gui_scale, ((line0_w + 2) as f32) * gui_scale, 9.0 * gui_scale]
    );

    // Line 5 (left column, index 4 in non-empty quads because index 4 is blank spacer):
    // y = 2 + 9 * 5 - 1 = 46
    let xyz_w = measure_text(1.0, &left_lines[5]).ceil() as i32;
    assert_eq!(
        quad_rect(solid, 4),
        [1.0 * gui_scale, 46.0 * gui_scale, ((xyz_w + 2) as f32) * gui_scale, 9.0 * gui_scale]
    );

    // Right column line 0: right-aligned at sw - 2 -> backdrop x = sw - 3 - w, right edge = sw - 1
    let r0_w = measure_text(1.0, &right_lines[0]).ceil() as i32;
    let r0_rect = quad_rect(solid, non_empty_left);
    assert_eq!(
        r0_rect,
        [
            ((gui_width - 3 - r0_w) as f32) * gui_scale,
            1.0 * gui_scale,
            ((r0_w + 2) as f32) * gui_scale,
            9.0 * gui_scale
        ]
    );
    assert!(((r0_rect[0] + r0_rect[2]) - ((gui_width - 1) as f32) * gui_scale).abs() < 1e-3);
}

#[test]
fn f3_debug_handles_hostile_nan_and_zero_ram() {
    let res = calc_gui_scale(1280, 720, 0);
    let state = DebugOverlayState {
        player_pos: [f64::NAN, f64::INFINITY, f64::NEG_INFINITY],
        yaw: f32::NAN,
        pitch: f32::INFINITY,
        local_difficulty: f32::NAN,
        ram_total_mb: 0,
        ram_used_mb: 512,
        display_width: 0,
        display_height: 0,
        ..DebugOverlayState::default()
    };
    let batches = build_f3_debug_overlay(res, &state);
    assert!(!batches.is_empty());
    assert_valid_batches(&batches);
}

// ------------------------------------------------------------------------
// 2. `GuiTextField` Tests
// ------------------------------------------------------------------------

#[test]
fn text_field_editing_selection_and_shortcuts() {
    let mut tf = GuiTextField::new(1, 10, 20, 120, 20);
    tf.set_focused(true);

    // Text insertion & max_string_length enforcement
    tf.write_text("hypixel.net");
    assert_eq!(tf.text(), "hypixel.net");
    assert_eq!(tf.cursor, 11);
    assert_eq!(tf.selection_end, 11);
    assert!(!tf.has_selection());

    // Move Home, Shift+Right 7 chars -> selects "hypixel"
    assert!(tf.handle_key(TextFieldKey::Home, false, false));
    assert_eq!(tf.cursor, 0);
    for _ in 0..7 {
        assert!(tf.handle_key(TextFieldKey::Right, true, false));
    }
    assert_eq!(tf.selected_text(), "hypixel");
    assert!(tf.has_selection());

    // Typing replaces selection
    tf.write_text("mc.valkyria");
    assert_eq!(tf.text(), "mc.valkyria.net");
    assert_eq!(tf.cursor, "mc.valkyria".len());
    assert!(!tf.has_selection());

    // Delete forward removes '.'
    assert!(tf.handle_key(TextFieldKey::Delete, false, false));
    assert_eq!(tf.text(), "mc.valkyrianet");
    // Re-insert '.'
    assert!(tf.handle_char('.'));
    assert_eq!(tf.text(), "mc.valkyria.net");

    // Ctrl+A selects all, Backspace clears all
    assert!(tf.handle_key(TextFieldKey::SelectAll, false, true));
    assert_eq!(tf.selected_text(), "mc.valkyria.net");
    assert!(tf.handle_key(TextFieldKey::Backspace, false, false));
    assert_eq!(tf.text(), "");
    assert_eq!(tf.cursor, 0);

    // End & Backspace
    tf.write_text("abcd");
    tf.handle_key(TextFieldKey::Home, false, false);
    tf.handle_key(TextFieldKey::End, false, false);
    assert_eq!(tf.cursor, 4);
    tf.handle_key(TextFieldKey::Backspace, false, false);
    assert_eq!(tf.text(), "abc");

    // Max length limit
    tf.set_max_string_length(5);
    tf.write_text("123456789");
    assert_eq!(tf.text(), "abc12");
    assert_eq!(tf.char_len(), 5);

    // Disabled field ignores typing/backspace/delete but still supports Ctrl+A & movement
    tf.enabled = false;
    assert!(!tf.handle_char('z'));
    tf.handle_key(TextFieldKey::Backspace, false, false);
    assert_eq!(tf.text(), "abc12");
    tf.handle_key(TextFieldKey::SelectAll, false, true);
    assert_eq!(tf.selected_text(), "abc12");
}

#[test]
fn text_field_horizontal_scroll_and_mouse_click_placement() {
    // Narrow 56px box -> inner_width = 48px (~8 chars of width 6)
    let mut tf = GuiTextField::new(2, 100, 50, 56, 20);
    tf.set_focused(true);
    tf.write_text("0123456789ABCDEF");
    assert!(
        tf.line_scroll_offset > 0,
        "typing past inner_width must advance line_scroll_offset"
    );
    assert!(
        measure_text(1.0, tf.visible_text_slice()) <= tf.inner_width() as f32,
        "visible slice must never overflow inner_width"
    );

    // Home pulls scroll offset back to 0
    tf.move_home(false);
    assert_eq!(tf.line_scroll_offset, 0);
    assert_eq!(tf.cursor, 0);

    // Mouse click inside box places cursor accurately
    // text_x = 104; each digit '0'..'9' has advance 6px -> 104 + 18 = after 3 digits ('0','1','2')
    assert!(tf.mouse_clicked_gui(104 + 18, 60, 0));
    assert!(tf.is_focused);
    assert_eq!(tf.cursor, 3);
    assert_eq!(tf.selection_end, 3);

    // Clicking outside clears focus when can_lose_focus == true
    assert!(!tf.mouse_clicked_gui(0, 0, 0));
    assert!(!tf.is_focused);

    // When can_lose_focus == false, clicking outside keeps focus
    tf.set_focused(true);
    tf.can_lose_focus = false;
    assert!(!tf.mouse_clicked_gui(0, 0, 0));
    assert!(tf.is_focused);
}

#[test]
fn text_field_renders_border_selection_and_blinking_cursors() {
    let res = calc_gui_scale(1280, 720, 0);
    let mut tf = GuiTextField::new(3, 50, 60, 120, 20);
    tf.set_focused(true);
    tf.write_text("Steve");

    // End of line, blink ON (t = 0.0) -> border + bg + text + '_' cursor
    let mut batches_end_on = ScreenDrawBatches::new();
    tf.render_into(&mut batches_end_on, res, 0.0);
    assert_valid_batches(&batches_end_on);

    let has_border = batches_end_on.batches.iter().any(|(t, list)| {
        *t == ScreenTexture::Solid
            && list.vertices.iter().any(|v| v.color == TEXT_FIELD_BORDER_COLOR)
    });
    let has_bg = batches_end_on.batches.iter().any(|(t, list)| {
        *t == ScreenTexture::Solid
            && list.vertices.iter().any(|v| v.color == TEXT_FIELD_BG_COLOR)
    });
    assert!(has_border, "must draw #A0A0A0 border");
    assert!(has_bg, "must draw #000000 box fill");

    // Blink OFF (t = 0.35) -> fewer font quads (no '_' cursor)
    let mut batches_end_off = ScreenDrawBatches::new();
    tf.render_into(&mut batches_end_off, res, 0.35);
    assert_valid_batches(&batches_end_off);
    assert!(batches_end_on.total_quad_count() > batches_end_off.total_quad_count());

    // Mid-line cursor with selection -> draws selection highlight + vertical `|` bar
    tf.move_left(true);
    tf.move_left(true);
    let mut batches_sel = ScreenDrawBatches::new();
    tf.render_into(&mut batches_sel, res, 0.0);
    assert_valid_batches(&batches_sel);

    let has_sel_quad = batches_sel.batches.iter().any(|(t, list)| {
        *t == ScreenTexture::Solid
            && list
                .vertices
                .iter()
                .any(|v| v.color == TEXT_FIELD_SELECTION_COLOR)
    });
    let has_bar_cursor = batches_sel.batches.iter().any(|(t, list)| {
        *t == ScreenTexture::Solid
            && list.vertices.iter().any(|v| v.color == TEXT_FIELD_CURSOR_COLOR)
    });
    assert!(has_sel_quad, "must draw selection highlight quad");
    assert!(has_bar_cursor, "must draw vertical '|' bar cursor mid-line");
}

// ------------------------------------------------------------------------
// 3. `GuiSlot` Scrollable List Tests
// ------------------------------------------------------------------------

#[test]
fn gui_slot_wheel_scroll_clamping_and_scrollbar_drag() {
    let mut slot = GuiSlot::new(427, 240, 32, 176, 20, 20);
    // viewport_height = 144, content_height = 400, max_scroll = 400 - 140 = 260
    assert_eq!(slot.viewport_height(), 144);
    assert_eq!(slot.content_height(), 400);
    assert_eq!(slot.max_scroll(), 260.0);
    assert_eq!(slot.scrollbar_x(), 427 / 2 + 124);

    let (sb_x, thumb_y0, sb_w, thumb_h) = slot
        .scrollbar_thumb_rect()
        .expect("scrollable list must have a thumb");
    assert_eq!(sb_w, SLOT_SCROLLBAR_WIDTH);
    assert_eq!(thumb_y0, 32);
    assert!(thumb_h >= SLOT_SCROLLBAR_MIN_THUMB_HEIGHT);

    // Mouse wheel down (negative delta) increases scroll_amount by slot_height / 2 = 10
    slot.handle_mouse_wheel(-1.0);
    assert_eq!(slot.scroll_amount, 10.0);
    slot.handle_mouse_wheel(-100.0);
    assert_eq!(slot.scroll_amount, 260.0);
    slot.handle_mouse_wheel(100.0);
    assert_eq!(slot.scroll_amount, 0.0);

    // Dragging scrollbar thumb from top to bottom scrolls cleanly to max_scroll
    let outcome = slot.mouse_clicked_gui(sb_x + 2, thumb_y0 + 4, 0, 1.0);
    assert_eq!(outcome, SlotClickOutcome::ScrollbarPressed);
    assert!(slot.is_dragging_scrollbar);

    slot.mouse_dragged_gui(slot.bottom as f32);
    assert!((slot.scroll_amount - slot.max_scroll()).abs() < 1e-2);
    slot.mouse_released();
    assert!(!slot.is_dragging_scrollbar);

    // Short list that fits inside viewport has no scrollbar
    let short = GuiSlot::new(427, 240, 32, 176, 20, 3);
    assert_eq!(short.max_scroll(), 0.0);
    assert_eq!(short.scrollbar_thumb_rect(), None);
}

#[test]
fn gui_slot_row_selection_and_double_click_detection() {
    let mut slot = GuiSlot::new(427, 240, 32, 176, 20, 10);
    let row_x = slot.list_left() + 10;
    // Row 0 occupies y = 32 + 4 .. 32 + 4 + 20 = 36..56; Row 2 is 76..96
    let row2_y = 32 + 4 + 2 * 20 + 10;

    // First click selects row 2
    assert_eq!(
        slot.mouse_clicked_gui(row_x, row2_y, 0, 10.00),
        SlotClickOutcome::Selected(2)
    );
    assert_eq!(slot.selected_index, Some(2));

    // Second click within 250ms triggers DoubleClicked(2)
    assert_eq!(
        slot.mouse_clicked_gui(row_x, row2_y, 0, 10.18),
        SlotClickOutcome::DoubleClicked(2)
    );

    // Click after >250ms is a regular single selection
    assert_eq!(
        slot.mouse_clicked_gui(row_x, row2_y, 0, 10.60),
        SlotClickOutcome::Selected(2)
    );

    // Clicking a different row immediately after (<250ms) is Selected, NOT DoubleClicked
    let row0_y = 32 + 4 + 10;
    assert_eq!(
        slot.mouse_clicked_gui(row_x, row0_y, 0, 10.70),
        SlotClickOutcome::Selected(0)
    );
    assert_eq!(slot.selected_index, Some(0));

    // Clicking outside viewport (in top cap) does nothing
    assert_eq!(slot.mouse_clicked_gui(row_x, 10, 0, 10.75), SlotClickOutcome::None);
}

#[test]
fn gui_slot_renders_dirt_viewport_selection_and_beveled_scrollbar() {
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let mut slot = GuiSlot::new(res.scaled_width as i32, res.scaled_height as i32, 32, 176, 20, 15);
    slot.selected_index = Some(1);
    slot.scroll_by(14.0);

    let labels: Vec<String> = (0..15).map(|i| format!("World #{i}")).collect();
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();

    let mut batches = ScreenDrawBatches::new();
    slot.render_labels_into(&mut batches, res, 640.0, 300.0, &label_refs);
    assert!(!batches.is_empty());
    assert_valid_batches(&batches);

    let solid_has_color = |target: [f32; 4]| {
        batches.batches.iter().any(|(t, list)| {
            *t == ScreenTexture::Solid && list.vertices.iter().any(|v| v.color == target)
        })
    };

    let bg_has_color = |target: [f32; 4]| {
        batches.batches.iter().any(|(t, list)| {
            *t == ScreenTexture::OptionsBackground
                && list.vertices.iter().any(|v| v.color == target)
        })
    };

    assert!(
        bg_has_color(SLOT_DIRT_VIEWPORT_TINT),
        "must draw recessed options_background.png viewport (32/255 tint)"
    );
    assert!(
        bg_has_color(SLOT_DIRT_CAP_TINT),
        "must draw top/bottom options_background.png caps (64/255 tint)"
    );
    assert!(
        solid_has_color(SLOT_SELECTION_BORDER_COLOR),
        "must draw selected row #808080 frame"
    );
    assert!(
        solid_has_color(SCROLLBAR_TRACK_COLOR),
        "must draw #000000 scrollbar track"
    );
    assert!(
        solid_has_color(SCROLLBAR_THUMB_BASE_COLOR),
        "must draw #808080 scrollbar thumb base"
    );
    assert!(
        solid_has_color(SCROLLBAR_THUMB_HIGHLIGHT_COLOR),
        "must draw #C0C0C0 scrollbar thumb highlight"
    );
    assert!(
        batches.batches.iter().any(|(t, _)| *t == ScreenTexture::FontAscii),
        "must render visible row labels"
    );
}

#[test]
fn text_field_multi_word_delete_from_cursor_and_allowed_chars_match_java_189() {
    assert_eq!(filter_allowed_characters("a§b\x00c\x7Fd !"), "abcd !");
    assert!(!is_allowed_character('§'));
    assert!(!is_allowed_character('\x7F'));
    assert!(!is_allowed_character('\n'));
    assert!(is_allowed_character(' '));

    let mut tf = GuiTextField::new(10, 0, 0, 200, 20);
    tf.set_focused(true);
    tf.write_text("one two three four");
    assert_eq!(tf.get_nth_word_from_pos(-2, tf.char_len()), 8);
    assert_eq!(tf.get_nth_word_from_pos(2, 0), 8);

    tf.set_cursor_position(8, false);
    tf.delete_from_cursor(6); // removes "three "
    assert_eq!(tf.text(), "one two four");
    assert_eq!(tf.cursor, 8);

    tf.delete_from_cursor(-4); // removes "two "
    assert_eq!(tf.text(), "one four");
    assert_eq!(tf.cursor, 4);
}

#[test]
fn f3_reduced_debug_omits_coords_and_block_state() {
    let res = calc_gui_scale(1280, 720, 0);
    let state = sample_debug_state();
    let left = format_debug_left_lines_reduced(&state);
    let right = format_debug_right_lines_reduced(&state, res);

    assert_eq!(left.last().map(String::as_str), Some("Chunk-relative: 3 0 1"));
    assert!(!left.iter().any(|l| l.starts_with("XYZ:")));
    assert!(!left.iter().any(|l| l.starts_with("Looking at:")));
    assert!(!right.iter().any(|l| l == "minecraft:grass"));
}

#[test]
fn gui_slot_selection_frame_and_scrollbar_x_guard_match_java_189() {
    // Narrow viewport where scrollbar_x overlaps list_right if not guarded
    let mut slot = GuiSlot::new(200, 200, 32, 160, 20, 12);
    slot.list_width = 200; // list_left=0, list_right=200, scrollbar_x=min(224,194)=194
    assert_eq!(slot.scrollbar_x(), 194);
    assert_eq!(slot.slot_index_at_gui(195, 40), None, "clicks on scrollbar must not hit row");
    assert_eq!(slot.slot_index_at_gui(100, 40), Some(0));
}

#[test]
fn pass14_gui_text_field_renders_cyrillic_unicode_glyphs() {
    let res = calc_gui_scale(1280, 720, 0);
    let mut tf = GuiTextField::new(1, 10, 10, 180, 20);
    tf.set_focused(true);
    tf.write_text("Привет мир");
    let mut out = ScreenDrawBatches::new();
    tf.render_into(&mut out, res, 0.0);
    let unicode_quads: usize = out
        .batches
        .iter()
        .filter(|(t, _)| *t == ScreenTexture::FontUnicode04)
        .map(|(_, l)| l.quad_count())
        .sum();
    assert!(
        unicode_quads >= 9,
        "GuiTextField must route Cyrillic text into FontUnicode04, got {} quads",
        unicode_quads
    );
}

#[test]
fn f3_percent_uses_active_budget_and_auto_uses_system_ram() {
    let res = calc_gui_scale(1280,720,2);
    let mut state = sample_debug_state();
    state.ram_total_mb = 32768;
    state.ram_limit_mb = Some(2048);
    let lines = format_debug_right_lines(&state, res);
    assert_eq!(lines[1], "Mem: 25% 512/2048MB");
    assert_eq!(lines[2], "RAM limit: 2 GB");
    state.ram_limit_mb = Some(6656);
    let lines = format_debug_right_lines(&state, res);
    assert_eq!(lines[1], "Mem:  7% 512/6656MB");
    assert_eq!(lines[2], "RAM limit: 6.5 GB");
    state.ram_limit_mb = None;
    let lines = format_debug_right_lines(&state, res);
    assert_eq!(lines[1], "Mem:  1% 512/32768MB");
    assert_eq!(lines[2], "RAM limit: Auto");
}
