use super::*;
use crate::screens::{
    TOOLTIP_BG_COLOR, TOOLTIP_BORDER_BOTTOM_COLOR, TOOLTIP_BORDER_TOP_COLOR,
};
use crate::vanilla_hud::calc_gui_scale;

fn assert_valid_draw_batches(batches: &ScreenDrawBatches) {
    assert!(!batches.is_empty(), "expected non-empty draw batches");
    for (_, list) in &batches.batches {
        assert!(!list.is_empty());
        assert_eq!(list.vertices.len() % 4, 0);
        assert_eq!(list.indices.len() % 6, 0);
        let vc = list.vertices.len() as u32;
        for &idx in &list.indices {
            assert!(idx < vc);
        }
        for v in &list.vertices {
            assert!(v.pos[0].is_finite() && v.pos[1].is_finite());
            assert!(v.uv[0].is_finite() && v.uv[1].is_finite());
            for c in v.color {
                assert!(c.is_finite() && (0.0..=1.0).contains(&c));
            }
        }
    }
}

#[test]
fn book_geometry_hitboxes_and_cursor_blink_match_189() {
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_width = res.scaled_width as i32; // 427
    let gui_scale = res.scale_factor as f32;

    // Exact ((sw - 192)/2, 2) origin
    let (book_left, book_top) = book_origin(res);
    assert_eq!(book_left, (gui_width - 192) / 2);
    assert_eq!(book_top, 2);

    // Editable unsigned book: Sign + Done + Next arrow visible; Previous hidden on page 0
    let mut state = BookScreenState::new_unsigned("Steve", vec!["Page 1".to_string()]);
    assert_eq!(state.page_indicator(), "Page 1 of 1");
    assert_eq!(
        book_button_rect(res, &state, BookButton::Sign),
        Some((gui_width / 2 - 100, 196, 98, 20))
    );
    assert_eq!(
        book_button_rect(res, &state, BookButton::Done),
        Some((gui_width / 2 + 2, 196, 98, 20))
    );
    assert_eq!(
        book_button_rect(res, &state, BookButton::NextPage),
        Some((book_left + 120, 156, 23, 13))
    );
    assert_eq!(book_button_rect(res, &state, BookButton::PreviousPage), None);
    assert_eq!(book_button_rect(res, &state, BookButton::Finalize), None);
    assert_eq!(book_button_rect(res, &state, BookButton::Cancel), None);

    // Cursor blink toggles every 6 ticks (`updateCount / 6 % 2 == 0`)
    assert!(state.is_cursor_black());
    for _ in 0..6 {
        state.tick();
    }
    assert!(!state.is_cursor_black());
    for _ in 0..6 {
        state.tick();
    }
    assert!(state.is_cursor_black());

    // Signed read-only book: full-width Done (200x20), no Sign button, no Next on single page
    let signed = BookScreenState::new_signed("Chronicle", "Steve", vec!["Hello".to_string()]);
    assert_eq!(
        book_button_rect(res, &signed, BookButton::Done),
        Some((gui_width / 2 - 100, 196, 200, 20))
    );
    assert_eq!(book_button_rect(res, &signed, BookButton::Sign), None);
    assert_eq!(book_button_rect(res, &signed, BookButton::NextPage), None);

    // Render unsigned, signing, and signed screens cleanly
    let edit_batches = build_book_screen(res, &state, ((book_left + 125) as f32) * gui_scale, 160.0 * gui_scale);
    assert_valid_draw_batches(&edit_batches);

    state.getting_signed = true;
    let sign_batches = build_book_screen(res, &state, 0.0, 0.0);
    assert_valid_draw_batches(&sign_batches);

    let read_batches = build_book_screen(res, &signed, 0.0, 0.0);
    assert_valid_draw_batches(&read_batches);
}

#[test]
fn book_editing_wrapping_256_char_and_50_page_limits() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let mut state = BookScreenState::new_unsigned("Alex", Vec::new());

    // Typing, section-sign rejection, Enter newline, Backspace
    for ch in "Hello".chars() {
        assert_eq!(state.handle_key(BookKey::Char(ch)), None);
    }
    assert_eq!(state.handle_key(BookKey::Char('§')), None); // Disallowed in vanilla
    assert_eq!(state.handle_key(BookKey::Enter), None);
    for ch in "World!".chars() {
        assert_eq!(state.handle_key(BookKey::Char(ch)), None);
    }
    assert_eq!(state.handle_key(BookKey::Backspace), None);
    assert_eq!(state.current_page_text(), "Hello\nWorld");
    assert!(state.is_modified);

    // 116px word wrap splits cleanly at spaces and hard-breaks overlong words
    let wrapped = wrap_book_text(
        "Note! When you sign the book, it will no longer be editable.",
        BOOK_TEXT_WRAP_WIDTH,
    );
    assert!(wrapped.len() >= 3);
    for line in &wrapped {
        assert!(
            measure_unicode_text(1.0, line) <= BOOK_TEXT_WRAP_WIDTH as f32,
            "wrapped line `{line}` exceeded 116px: {}",
            measure_unicode_text(1.0, line)
        );
    }

    // 256-char page bound (`len < 256`, max 255 chars using narrow 'i' = 2px so height stays <= 128px)
    let mut narrow = BookScreenState::new_unsigned("Alex", Vec::new());
    for _ in 0..300 {
        narrow.handle_key(BookKey::Char('i'));
    }
    assert_eq!(narrow.current_page_text().chars().count(), BOOK_MAX_PAGE_CHARS - 1);

    // 128px height limit (max 14 lines at 9px/line -> 13 newlines + cursor on line 14 = 126px <= 128px)
    let mut tall = BookScreenState::new_unsigned("Alex", Vec::new());
    for _ in 0..20 {
        tall.handle_key(BookKey::Enter);
    }
    assert_eq!(tall.current_page_text().matches('\n').count(), 13);

    // 50-page limit via clicking Next Page arrow
    let (book_left, book_top) = book_origin(res);
    let next_x = ((book_left + BOOK_NEXT_ARROW_OFFSET_X + 10) as f32) * gui_scale;
    let next_y = ((book_top + BOOK_ARROW_OFFSET_Y + 6) as f32) * gui_scale;
    let prev_x = ((book_left + BOOK_PREV_ARROW_OFFSET_X + 10) as f32) * gui_scale;

    for expected_page in 1..BOOK_MAX_PAGES {
        assert_eq!(
            book_click_at(res, &mut state, next_x, next_y),
            Some(BookAction::PageChanged(expected_page))
        );
    }
    assert_eq!(state.total_pages(), BOOK_MAX_PAGES);
    assert_eq!(state.page_indicator(), "Page 50 of 50");
    // Clicking Next on page 50 cannot exceed 50 pages
    assert_eq!(book_click_at(res, &mut state, next_x, next_y), None);
    assert_eq!(state.total_pages(), BOOK_MAX_PAGES);
    assert_eq!(state.curr_page, 49);

    // Previous page steps back to page 49 (0-based 48)
    assert_eq!(
        book_click_at(res, &mut state, prev_x, next_y),
        Some(BookAction::PageChanged(48))
    );

    // Clicking Done trims all trailing empty pages and emits SaveEdit with MC|BEdit channel
    let (dx, dy, dw, dh) = book_button_rect(res, &state, BookButton::Done).unwrap();
    let save_action = book_click_at(
        res,
        &mut state,
        ((dx + dw / 2) as f32) * gui_scale,
        ((dy + dh / 2) as f32) * gui_scale,
    );
    assert_eq!(
        save_action,
        Some(BookAction::SaveEdit(vec!["Hello\nWorld".to_string()]))
    );
    assert_eq!(
        save_action.as_ref().and_then(BookAction::custom_payload_channel),
        Some("MC|BEdit")
    );
}

#[test]
fn book_signing_mode_16_char_title_cancel_and_mc_bsign() {
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let mut state = BookScreenState::new_unsigned("Notch", vec!["Chapter 1".to_string()]);

    // Click Sign -> enters signing mode
    let (sx, sy, sw_b, sh_b) = book_button_rect(res, &state, BookButton::Sign).unwrap();
    assert_eq!(
        book_click_at(
            res,
            &mut state,
            ((sx + sw_b / 2) as f32) * gui_scale,
            ((sy + sh_b / 2) as f32) * gui_scale,
        ),
        None
    );
    assert!(state.getting_signed);
    assert!(!state.finalize_enabled());

    // Clicking disabled "Sign and Close" with empty title does nothing
    let (fx, fy, fw, fh) = book_button_rect(res, &state, BookButton::Finalize).unwrap();
    assert_eq!(
        book_click_at(
            res,
            &mut state,
            ((fx + fw / 2) as f32) * gui_scale,
            ((fy + fh / 2) as f32) * gui_scale,
        ),
        None
    );

    // Cancel returns to edit mode
    let (cx, cy, cw, ch) = book_button_rect(res, &state, BookButton::Cancel).unwrap();
    assert_eq!(
        book_click_at(
            res,
            &mut state,
            ((cx + cw / 2) as f32) * gui_scale,
            ((cy + ch / 2) as f32) * gui_scale,
        ),
        None
    );
    assert!(!state.getting_signed);

    // Re-enter Sign mode, type 20 chars -> capped at exact 16 chars
    state.getting_signed = true;
    for ch in "0123456789ABCDEFGHIJ".chars() {
        assert_eq!(state.handle_key(BookKey::Char(ch)), None);
    }
    assert_eq!(state.title, "0123456789ABCDEF");
    assert_eq!(state.title.len(), BOOK_TITLE_MAX_LEN);
    assert!(state.finalize_enabled());

    // Click "Sign and Close" -> SignBook with MC|BSign channel
    let sign_action = book_click_at(
        res,
        &mut state,
        ((fx + fw / 2) as f32) * gui_scale,
        ((fy + fh / 2) as f32) * gui_scale,
    );
    assert_eq!(
        sign_action,
        Some(BookAction::SignBook {
            title: "0123456789ABCDEF".to_string(),
            pages: vec!["Chapter 1".to_string()],
        })
    );
    assert_eq!(
        sign_action.as_ref().and_then(BookAction::custom_payload_channel),
        Some("MC|BSign")
    );

    // Escape cancels without saving
    assert_eq!(state.handle_key(BookKey::Escape), Some(BookAction::Cancel));
}

#[test]
fn roman_numerals_and_all_vanilla_189_enchantments() {
    let expected_romans = [
        (1, "I"),
        (2, "II"),
        (3, "III"),
        (4, "IV"),
        (5, "V"),
        (6, "VI"),
        (7, "VII"),
        (8, "VIII"),
        (9, "IX"),
        (10, "X"),
    ];
    for (lvl, roman) in expected_romans {
        assert_eq!(format_roman_numeral(lvl), roman);
    }
    assert_eq!(format_roman_numeral(11), "11");

    let all_enchantments: &[(u16, &str)] = &[
        (0, "Protection"),
        (1, "Fire Protection"),
        (2, "Feather Falling"),
        (3, "Blast Protection"),
        (4, "Projectile Protection"),
        (5, "Respiration"),
        (6, "Aqua Affinity"),
        (7, "Thorns"),
        (8, "Depth Strider"),
        (16, "Sharpness"),
        (17, "Smite"),
        (18, "Bane of Arthropods"),
        (19, "Knockback"),
        (20, "Fire Aspect"),
        (21, "Looting"),
        (32, "Efficiency"),
        (33, "Silk Touch"),
        (34, "Unbreaking"),
        (35, "Fortune"),
        (48, "Power"),
        (49, "Punch"),
        (50, "Flame"),
        (51, "Infinity"),
        (61, "Luck of the Sea"),
        (62, "Lure"),
    ];
    assert_eq!(all_enchantments.len(), 25);
    for &(id, name) in all_enchantments {
        assert_eq!(enchantment_display_name(id), Some(name));
        assert_eq!(format_enchantment_line(id, 1), Some(format!("{name} I")));
    }
    assert_eq!(enchantment_display_name(99), None);
}

#[test]
fn f3_h_tooltip_enchanted_diamond_sword_durability_and_sharpness() {
    let sword = TooltipItemInput {
        item_id: 276,
        damage: 100,
        max_damage: 1561,
        display_name: "Excalibur".to_string(),
        has_custom_name: true,
        lore: vec!["Forged in 1.8.9".to_string()],
        enchantments: vec![(16, 5), (34, 3), (20, 2)],
        attack_damage: Some(7.0),
        nbt_tag_count: 3,
        registry_name: Some("minecraft:diamond_sword".to_string()),
        ..TooltipItemInput::default()
    };

    // Normal tooltips (F3+H off)
    let normal = build_item_tooltip_lines(&sword, false);
    assert_eq!(
        normal,
        vec![
            "§b§oExcalibur§r",
            "Sharpness V",
            "Unbreaking III",
            "Fire Aspect II",
            "§5§oForged in 1.8.9",
            "",
            "§9+13.25 Attack Damage",
        ]
    );

    // Advanced tooltips (F3+H on)
    let advanced = build_item_tooltip_lines(&sword, true);
    assert_eq!(
        advanced,
        vec![
            "§b§oExcalibur§r (#0276/100)",
            "Sharpness V",
            "Unbreaking III",
            "Fire Aspect II",
            "§5§oForged in 1.8.9",
            "",
            "§9+13.25 Attack Damage",
            "Durability: 1461 / 1561",
            "§8minecraft:diamond_sword",
            "§8NBT: 3 tag(s)",
        ]
    );

    // Undamaged sword omits Durability line and formats (#0276/0)
    let mut fresh = sword.clone();
    fresh.damage = 0;
    let fresh_adv = build_item_tooltip_lines(&fresh, true);
    assert_eq!(fresh_adv[0], "§b§oExcalibur§r (#0276/0)");
    assert!(!fresh_adv.iter().any(|l| l.starts_with("Durability:")));
}

#[test]
fn f3_h_tooltip_dyed_leather_armor_and_hide_flags() {
    let tunic = TooltipItemInput {
        item_id: 299,
        damage: 12,
        max_damage: 80,
        display_name: "Leather Tunic".to_string(),
        enchantments: vec![(0, 4)],
        leather_color: Some(0x00AAFF),
        unbreakable: true,
        attack_damage: Some(2.0),
        nbt_tag_count: 4,
        registry_name: Some("minecraft:leather_chestplate".to_string()),
        ..TooltipItemInput::default()
    };

    // Normal: "§oDyed" + Protection IV + Attack Damage + Unbreakable
    let normal = build_item_tooltip_lines(&tunic, false);
    assert_eq!(
        normal,
        vec![
            "§bLeather Tunic§r",
            "Protection IV",
            "§oDyed",
            "",
            "§9+2 Attack Damage",
            "§9Unbreakable",
        ]
    );

    // Advanced: "Color: #00AAFF", Unbreakable suppresses Durability even when damage > 0
    let adv = build_item_tooltip_lines(&tunic, true);
    assert_eq!(
        adv,
        vec![
            "§bLeather Tunic§r (#0299/12)",
            "Protection IV",
            "Color: #00AAFF",
            "",
            "§9+2 Attack Damage",
            "§9Unbreakable",
            "§8minecraft:leather_chestplate",
            "§8NBT: 4 tag(s)",
        ]
    );

    // HideFlags: 0x01 (enchants) | 0x02 (modifiers) | 0x04 (unbreakable)
    let mut hidden = tunic.clone();
    hidden.hide_flags = HIDE_ENCHANTMENTS | HIDE_ATTRIBUTES | HIDE_UNBREAKABLE;
    let hidden_lines = build_item_tooltip_lines(&hidden, true);
    assert_eq!(
        hidden_lines,
        vec![
            "§bLeather Tunic§r (#0299/12)",
            "Color: #00AAFF",
            "§8minecraft:leather_chestplate",
            "§8NBT: 4 tag(s)",
        ]
    );
}

#[test]
fn f3_h_tooltip_potions_rarity_and_render_batches() {
    // Strength II (1:30) + Poison I (0:45) + Instant Health II (no duration)
    let potion = TooltipItemInput {
        item_id: 373,
        damage: 8233,
        display_name: "Potion of Strength".to_string(),
        potion_effects: vec![
            PotionEffectTooltip::new(5, 1, 1800), // Strength II (1:30) -> +260% Attack Damage
            PotionEffectTooltip::new(19, 0, 900), // Poison (0:45) -> red
            PotionEffectTooltip::new(6, 1, 1),    // Instant Health II (no duration)
        ],
        registry_name: Some("minecraft:potion".to_string()),
        ..TooltipItemInput::default()
    };

    let lines = build_item_tooltip_lines(&potion, true);
    assert_eq!(
        lines,
        vec![
            "§fPotion of Strength§r (#0373/8233)",
            "§7Strength II (1:30)",
            "§cPoison (0:45)",
            "§7Instant Health II",
            "",
            "§5When Applied:",
            "§9+260% Attack Damage",
            "§8minecraft:potion",
        ]
    );

    // HideFlags 0x20 hides all potion effects and "When Applied:"
    let mut hidden_pot = potion.clone();
    hidden_pot.hide_flags = HIDE_POTION_EFFECTS;
    assert_eq!(
        build_item_tooltip_lines(&hidden_pot, false),
        vec!["§fPotion of Strength§r"]
    );

    // Rarity colors: Common (§f), Uncommon (§e), Rare (§b), Epic (§d)
    let notch_apple = TooltipItemInput {
        item_id: 322,
        damage: 1,
        display_name: "Golden Apple".to_string(),
        ..TooltipItemInput::default()
    };
    assert!(build_item_tooltip_lines(&notch_apple, false)[0].starts_with("§d"));

    let ench_book = TooltipItemInput {
        item_id: 403,
        display_name: "Enchanted Book".to_string(),
        enchantments: vec![(16, 1)],
        ..TooltipItemInput::default()
    };
    assert!(build_item_tooltip_lines(&ench_book, false)[0].starts_with("§e"));

    // Render tooltip produces valid vanilla purple-bordered hover geometry
    let res = calc_gui_scale(1280, 720, 0);
    let batches = render_item_tooltip(res, &lines, 300.0, 200.0);
    assert_valid_draw_batches(&batches);
    assert!(batches.batches.iter().any(|(t, list)| {
        *t == ScreenTexture::Solid
            && list.vertices.iter().any(|v| v.color == TOOLTIP_BG_COLOR)
            && list.vertices.iter().any(|v| v.color == TOOLTIP_BORDER_TOP_COLOR)
            && list.vertices.iter().any(|v| v.color == TOOLTIP_BORDER_BOTTOM_COLOR)
    }));
    assert!(
        batches
            .batches
            .iter()
            .any(|(t, _)| *t == ScreenTexture::FontAscii)
    );
}

#[test]
fn book_paste_enter_sign_and_wrap_color_carry_edge_cases() {
    let mut state = BookScreenState::new_unsigned("Steve", Vec::new());

    // Paste inserts filtered text (strips §, keeps newlines)
    assert_eq!(
        state.handle_key(BookKey::Paste("Line 1\n§cLine 2".to_string())),
        None
    );
    assert_eq!(state.current_page_text(), "Line 1\ncLine 2");

    // Enter in signing mode signs only when trimmed title is non-empty
    state.getting_signed = true;
    assert_eq!(state.handle_key(BookKey::Char(' ')), None);
    assert_eq!(state.handle_key(BookKey::Enter), None);
    assert_eq!(state.handle_key(BookKey::Char('M')), None);
    assert_eq!(state.handle_key(BookKey::Char('y')), None);
    let signed_via_enter = state.handle_key(BookKey::Enter);
    assert_eq!(
        signed_via_enter,
        Some(BookAction::SignBook {
            title: "My".to_string(),
            pages: vec!["Line 1\ncLine 2".to_string()],
        })
    );

    // Unmodified unsigned book & read-only signed book Done -> Cancel (no packet)
    let res = calc_gui_scale(1280, 720, 0);
    let gui_scale = res.scale_factor as f32;
    let mut clean = BookScreenState::new_unsigned("Steve", vec!["Unchanged".to_string()]);
    let (dx, dy, dw, dh) = book_button_rect(res, &clean, BookButton::Done).unwrap();
    assert_eq!(
        book_click_at(
            res,
            &mut clean,
            ((dx + dw / 2) as f32) * gui_scale,
            ((dy + dh / 2) as f32) * gui_scale,
        ),
        Some(BookAction::Cancel)
    );

    // Wrapping carries § color codes across line breaks and never hangs on tiny widths
    let colored_wrap = wrap_book_text("§aHello world", 36);
    assert_eq!(colored_wrap, vec!["§aHello", "§aworld"]);
    let tiny_wrap = wrap_book_text("§aWW", 3);
    assert_eq!(tiny_wrap, vec!["§aW", "§aW"]);
}

#[test]
fn f3_h_tooltip_speed_slowness_weakness_empty_potion_and_can_break_place() {
    let debuff_pot = TooltipItemInput {
        item_id: 373,
        damage: 8202,
        display_name: "Potion of Slowness".to_string(),
        potion_effects: vec![
            PotionEffectTooltip::new(1, 0, 3600), // Speed (3:00) -> +20% Speed
            PotionEffectTooltip::new(2, 0, 1800), // Slowness (1:30) -> -15% Speed
            PotionEffectTooltip::new(18, 0, 1800), // Weakness (1:30) -> -0.5 Attack Damage
        ],
        ..TooltipItemInput::default()
    };
    assert_eq!(
        build_item_tooltip_lines(&debuff_pot, false),
        vec![
            "§fPotion of Slowness§r",
            "§7Speed (3:00)",
            "§cSlowness (1:30)",
            "§cWeakness (1:30)",
            "",
            "§5When Applied:",
            "§9+20% Speed",
            "§c-15% Speed",
            "§c-0.5 Attack Damage",
        ]
    );

    let awkward = TooltipItemInput {
        item_id: 373,
        damage: 16,
        display_name: "Awkward Potion".to_string(),
        ..TooltipItemInput::default()
    };
    assert_eq!(
        build_item_tooltip_lines(&awkward, false),
        vec!["§fAwkward Potion§r", "§7No Effects"]
    );

    let adv_tool = TooltipItemInput {
        item_id: 278,
        damage: 0,
        max_damage: 1561,
        display_name: "Diamond Pickaxe".to_string(),
        has_subtypes: Some(false),
        can_destroy: vec!["Stone".to_string()],
        can_place_on: vec!["Dirt".to_string()],
        ..TooltipItemInput::default()
    };
    assert_eq!(
        build_item_tooltip_lines(&adv_tool, true),
        vec![
            "§fDiamond Pickaxe§r (#0278)",
            "",
            "§7Can break:",
            "§8Stone",
            "",
            "§7Can be placed on:",
            "§8Dirt",
        ]
    );
}

#[test]
fn vanilla_189_item_max_durability_glint_and_catalog_names() {
    // Exact vanilla 1.8.9 durabilities
    assert_eq!(item_max_durability(276), Some(1561)); // Diamond Sword
    assert_eq!(item_max_durability(257), Some(250)); // Iron Pickaxe
    assert_eq!(item_max_durability(270), Some(59)); // Wooden Pickaxe
    assert_eq!(item_max_durability(274), Some(131)); // Stone Pickaxe
    assert_eq!(item_max_durability(285), Some(32)); // Golden Pickaxe
    assert_eq!(item_max_durability(261), Some(384)); // Bow
    assert_eq!(item_max_durability(359), Some(238)); // Shears
    assert_eq!(item_max_durability(259), Some(64)); // Flint and Steel
    assert_eq!(item_max_durability(346), Some(64)); // Fishing Rod
    assert_eq!(item_max_durability(398), Some(25)); // Carrot on a Stick
    assert_eq!(item_max_durability(298), Some(55)); // Leather Cap
    assert_eq!(item_max_durability(311), Some(528)); // Diamond Chestplate
    assert_eq!(item_max_durability(317), Some(91)); // Golden Boots

    // Non-damageable items MUST return None (not 1561!)
    assert_eq!(item_max_durability(260), None); // Apple
    assert_eq!(item_max_durability(262), None); // Arrow
    assert_eq!(item_max_durability(264), None); // Diamond
    assert_eq!(item_max_durability(1), None); // Stone
    assert_eq!(item_max_durability(373), None); // Potion

    // Durability fraction
    assert_eq!(item_durability_frac(276, 0), None);
    assert_eq!(item_durability_frac(260, 5), None);
    let half = item_durability_frac(259, 32).unwrap();
    assert!((half - 0.5).abs() < 1e-4);

    // Glint rules
    assert!(item_has_glint(384, 0, false)); // XP Bottle
    assert!(item_has_glint(387, 0, false)); // Written Book
    assert!(item_has_glint(322, 1, false)); // Enchanted Golden Apple
    assert!(!item_has_glint(322, 0, false)); // Normal Golden Apple
    assert!(item_has_glint(399, 0, false)); // Nether Star
    assert!(item_has_glint(403, 0, false)); // Enchanted Book
    assert!(item_has_glint(373, 8193, false)); // Non-water Potion
    assert!(!item_has_glint(373, 0, false)); // Water Bottle
    assert!(item_has_glint(276, 0, true)); // Any enchanted item

    // Accurate catalog names for dyes, wool, glass, clay, carpets, skulls, discs, slabs, stairs, banners, potions
    assert_eq!(vanilla_item_display_name(351, 1), Some("Rose Red"));
    assert_eq!(vanilla_item_display_name(351, 11), Some("Dandelion Yellow"));
    assert_eq!(vanilla_item_display_name(35, 6), Some("Pink Wool"));
    assert_eq!(vanilla_item_display_name(95, 10), Some("Purple Stained Glass"));
    assert_eq!(vanilla_item_display_name(159, 9), Some("Cyan Stained Clay"));
    assert_eq!(vanilla_item_display_name(171, 14), Some("Red Carpet"));
    assert_eq!(vanilla_item_display_name(397, 4), Some("Creeper Head"));
    assert_eq!(vanilla_item_display_name(2257, 0), Some("Music Disc - cat"));
    assert_eq!(vanilla_item_display_name(126, 4), Some("Acacia Wood Slab"));
    assert_eq!(vanilla_item_display_name(180, 0), Some("Red Sandstone Stairs"));
    assert_eq!(vanilla_item_display_name(425, 0), Some("Black Banner"));
    assert_eq!(vanilla_item_display_name(373, 16450), Some("Splash Potion of Swiftness (Extended)"));
    assert_eq!(vanilla_item_display_name(403, 0), Some("Enchanted Book"));

    // apply_tooltip_to_slot_item populates display_name + lore cleanly without duplicating tooltips
    let mut slot = SlotItem::swatch(351, 1, [1.0, 0.2, 0.2, 1.0], "");
    let input = TooltipItemInput {
        item_id: 351,
        damage: 1,
        ..TooltipItemInput::default()
    };
    apply_tooltip_to_slot_item(&mut slot, &input, true);
    assert_eq!(slot.display_name, "§fRose Red§r (#0351/1)");
}

#[test]
fn fireworks_filled_map_and_written_book_tooltips_match_189() {
    // 1. Firework Rocket (`ItemFirework.java:32-57` + `ItemFireworkCharge.java:65-140`)
    let rocket = TooltipItemInput {
        item_id: 401,
        display_name: "Firework Rocket".to_string(),
        firework_flight: Some(2),
        firework_explosions: vec![FireworkExplosionTooltip {
            explosion_type: 2, // Star-shaped
            colors: vec![11_743_532, 0x123456], // Red, Custom
            fade_colors: vec![14_602_026],      // Yellow
            trail: true,
            flicker: true,
        }],
        ..TooltipItemInput::default()
    };
    assert_eq!(
        build_item_tooltip_lines(&rocket, false),
        vec![
            "§fFirework Rocket§r",
            "Flight Duration: 2",
            "Star-shaped",
            "  Red, Custom",
            "  Fade to Yellow",
            "  Trail",
            "  Twinkle",
        ]
    );

    // 2. Firework Star (`402`) does NOT indent explosion detail lines
    let star = TooltipItemInput {
        item_id: 402,
        display_name: "Firework Star".to_string(),
        firework_explosions: vec![FireworkExplosionTooltip {
            explosion_type: 3, // Creeper-shaped
            colors: vec![4_312_372], // Lime
            fade_colors: Vec::new(),
            trail: false,
            flicker: true,
        }],
        ..TooltipItemInput::default()
    };
    assert_eq!(
        build_item_tooltip_lines(&star, false),
        vec!["§fFirework Star§r", "Creeper-shaped", "Lime", "Twinkle"]
    );

    // 3. Filled Map (`358`): `#id` when F3+H off, scaling lines when F3+H on
    let map = TooltipItemInput {
        item_id: 358,
        damage: 7,
        display_name: "Map".to_string(),
        map_scale: Some(2),
        ..TooltipItemInput::default()
    };
    assert_eq!(build_item_tooltip_lines(&map, false), vec!["§fMap§r #7"]);
    assert_eq!(
        build_item_tooltip_lines(&map, true),
        vec!["§fMap§r (#0358/7)", "Scaling at 1:4", "(Level 2/4)"]
    );

    // 4. Written Book (`387`): author + generation
    let book = TooltipItemInput {
        item_id: 387,
        display_name: "Chronicle".to_string(),
        book_author: Some("Steve".to_string()),
        book_generation: Some(1),
        ..TooltipItemInput::default()
    };
    assert_eq!(
        build_item_tooltip_lines(&book, false),
        vec!["§fChronicle§r", "§7by Steve", "§7Copy of original"]
    );
}

#[test]
fn written_book_json_click_and_hover_events_hit_test_and_render_tooltip() {
    let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
    let gui_scale = res.scale_factor as f32;
    let (book_left, book_top) = book_origin(res);

    let page0 = r#"{
        "text": "Go ",
        "extra": [
            {
                "text": "Page2",
                "color": "blue",
                "underlined": true,
                "clickEvent": { "action": "change_page", "value": "2" },
                "hoverEvent": { "action": "show_text", "value": { "text": "Jump to page 2", "color": "green" } }
            },
            { "text": "\n" },
            {
                "text": "Wiki",
                "color": "dark_green",
                "clickEvent": { "action": "open_url", "value": "https://minecraft.net" },
                "hoverEvent": { "action": "show_item", "value": "{id:\"minecraft:diamond_sword\",tag:{display:{Name:\"Excalibur\",Lore:[\"Sharp\"]}}}" }
            },
            { "text": "\n" },
            {
                "text": "Spawn",
                "color": "gold",
                "clickEvent": { "action": "run_command", "value": "/spawn" },
                "hoverEvent": { "action": "show_entity", "value": "{name:\"Steve\",type:\"Player\",id:\"0000-0001\"}" }
            },
            { "text": "\n" },
            {
                "text": "Ach",
                "hoverEvent": { "action": "show_achievement", "value": "achievement.diamonds" }
            }
        ]
    }"#
    .to_string();
    let page1 = r#"{"text":"Welcome to page 2!","color":"dark_purple"}"#.to_string();

    let mut state = BookScreenState::open_written_json("Server Guide", "Admin", &[page0, page1]);
    assert!(!state.is_unsigned);
    assert_eq!(state.total_pages(), 2);
    assert!(state.current_json_lines().is_some());

    // Line 0: "Go " (measure width) followed by "Page2" (`change_page` -> 0-based index 1)
    let go_w = measure_unicode_text(1.0, "Go ");
    let page2_x = ((book_left + 36) as f32 + go_w + 4.0) * gui_scale;
    let line0_y = ((book_top + 32 + 4) as f32) * gui_scale;

    let hovered0 = book_hover_span_at(res, &state, page2_x, line0_y).expect("hover Page2 span");
    assert_eq!(hovered0.click_event, Some(BookJsonClick::ChangePage(1)));
    assert_eq!(
        book_hover_tooltip_lines_at(res, &state, page2_x, line0_y),
        Some(vec!["§aJump to page 2".to_string()])
    );

    // Rendering while hovering `Page2` must draw the vanilla purple-bordered hover tooltip!
    let batches_hover = build_book_screen(res, &state, page2_x, line0_y);
    assert_valid_draw_batches(&batches_hover);
    let has_tooltip_bg = batches_hover.batches.iter().any(|(tex, list)| {
        *tex == ScreenTexture::Solid
            && list.vertices.iter().any(|v| v.color == TOOLTIP_BG_COLOR)
    });
    assert!(has_tooltip_bg, "hovering a JSON hoverEvent span must draw vanilla tooltip");

    // Line 1: "Wiki" (`open_url` + `show_item`)
    let line1_x = ((book_left + 36 + 4) as f32) * gui_scale;
    let line1_y = ((book_top + 32 + FONT_LINE_HEIGHT + 4) as f32) * gui_scale;
    assert_eq!(
        book_click_action_at(res, &mut state, line1_x, line1_y),
        Some(BookJsonClick::OpenUrl("https://minecraft.net".to_string()))
    );
    let item_lines = book_hover_tooltip_lines_at(res, &state, line1_x, line1_y).unwrap();
    assert_eq!(item_lines[0], "§f§oExcalibur§r");
    assert_eq!(item_lines[1], "§5§oSharp");

    // Line 2: "Spawn" (`run_command` + `show_entity`)
    let line2_y = ((book_top + 32 + 2 * FONT_LINE_HEIGHT + 4) as f32) * gui_scale;
    assert_eq!(
        book_click_action_at(res, &mut state, line1_x, line2_y),
        Some(BookJsonClick::RunCommand("/spawn".to_string()))
    );
    assert_eq!(
        book_hover_tooltip_lines_at(res, &state, line1_x, line2_y),
        Some(vec![
            "Steve".to_string(),
            "Type: Player".to_string(),
            "0000-0001".to_string(),
        ])
    );

    // Line 3: "Ach" (`show_achievement`)
    let line3_y = ((book_top + 32 + 3 * FONT_LINE_HEIGHT + 4) as f32) * gui_scale;
    let ach_lines = book_hover_tooltip_lines_at(res, &state, line1_x, line3_y).unwrap();
    assert_eq!(ach_lines[0], "DIAMONDS!");
    assert_eq!(ach_lines[1], "§oAchievement");
    assert!(ach_lines.len() >= 3);

    // Clicking "Page2" executes `change_page` and flips `curr_page` from 0 -> 1!
    assert_eq!(state.curr_page, 0);
    assert_eq!(
        book_click_action_at(res, &mut state, page2_x, line0_y),
        Some(BookJsonClick::ChangePage(1))
    );
    assert_eq!(state.curr_page, 1);

    // Clicking outside book text returns None safely
    assert_eq!(book_hover_span_at(res, &state, 0.0, 0.0), None);
    assert_eq!(book_click_action_at(res, &mut state, 0.0, 0.0), None);

    // Malformed show_item / show_entity produce exact vanilla red error tooltips
    assert_eq!(
        book_hover_tooltip_lines(&BookJsonHover::ShowItem("not_nbt".into())),
        vec!["§cInvalid Item!".to_string()]
    );
    assert_eq!(
        book_hover_tooltip_lines(&BookJsonHover::ShowEntity("bad".into())),
        vec!["§cInvalid Entity!".to_string()]
    );
}
