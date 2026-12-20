//! Minecraft 1.8.9 chat formatting, JSON component parsing, scoreboard state, and chat history.

pub mod chat_log;
pub mod component;
pub mod formatting;
pub mod interactive_chat;
pub mod scoreboard;

pub use chat_log::{
    CHAT_FADE_DURATION_TICKS, CHAT_FADE_START_TICKS, CHAT_FADE_TICKS, CHAT_LINE_HEIGHT,
    ChatHistory, ChatMessage, DEFAULT_CHAT_WIDTH, DEFAULT_MAX_HISTORY, MAX_CHAT_HEIGHT,
    MIN_CHAT_HEIGHT, MIN_CHAT_WIDTH, MIN_VISIBLE_ALPHA_U8, VisibleChatMessage,
    calculate_chatbox_height, calculate_chatbox_width, calculate_fade_alpha, vanilla_char_width,
    wrap_spans, wrap_spans_with_measurer,
};
pub use component::{
    SECTION_SIGN, default_translation, parse_chat_json, parse_chat_json_with_context,
    parse_legacy_codes, spans_to_legacy_formatted, spans_to_plain_text, strip_formatting,
};
pub use formatting::{ChatColor, StyledSpan, TextStyle};
pub use interactive_chat::{
    INTERACTIVE_CHAT_MAX_LINES, InteractiveChatEntry, InteractiveChatLog, InteractiveDrawnLine,
    VisibleInteractiveLine,
};
pub use scoreboard::{
    DisplaySlot, MAX_SIDEBAR_ENTRIES, NameTagVisibility, RenderType, ScoreObjective, ScoreTeam,
    Scoreboard, SidebarEntry, SidebarView, TeamInfo,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_log::{
        calculate_fade_alpha_u8_with_opacity, calculate_line_count, effective_chat_width,
        vanilla_spans_width,
    };
    use crate::component::{
        parse_chat_json_with_lookup, parse_chat_json_with_map, parse_chat_json_with_translations,
        parse_lang_file,
    };

    // =========================================================================
    // 1. Formatting & FontRenderer 1.8.9 Colors
    // =========================================================================

    #[test]
    fn chat_color_exact_font_renderer_rgba_table() {
        // Verify every single color 0..15 against the exact FontRenderer.java formula
        let expected: [(ChatColor, char, [u8; 4], [u8; 4]); 16] = [
            (ChatColor::Black, '0', [0x00, 0x00, 0x00, 0xFF], [0x00, 0x00, 0x00, 0xFF]),
            (ChatColor::DarkBlue, '1', [0x00, 0x00, 0xAA, 0xFF], [0x00, 0x00, 0x2A, 0xFF]),
            (ChatColor::DarkGreen, '2', [0x00, 0xAA, 0x00, 0xFF], [0x00, 0x2A, 0x00, 0xFF]),
            (ChatColor::DarkAqua, '3', [0x00, 0xAA, 0xAA, 0xFF], [0x00, 0x2A, 0x2A, 0xFF]),
            (ChatColor::DarkRed, '4', [0xAA, 0x00, 0x00, 0xFF], [0x2A, 0x00, 0x00, 0xFF]),
            (ChatColor::DarkPurple, '5', [0xAA, 0x00, 0xAA, 0xFF], [0x2A, 0x00, 0x2A, 0xFF]),
            // Gold shadow in vanilla 1.8.9 FontRenderer is #2A2A00 (42, 42, 0)
            (ChatColor::Gold, '6', [0xFF, 0xAA, 0x00, 0xFF], [0x2A, 0x2A, 0x00, 0xFF]),
            (ChatColor::Gray, '7', [0xAA, 0xAA, 0xAA, 0xFF], [0x2A, 0x2A, 0x2A, 0xFF]),
            (ChatColor::DarkGray, '8', [0x55, 0x55, 0x55, 0xFF], [0x15, 0x15, 0x15, 0xFF]),
            (ChatColor::Blue, '9', [0x55, 0x55, 0xFF, 0xFF], [0x15, 0x15, 0x3F, 0xFF]),
            (ChatColor::Green, 'a', [0x55, 0xFF, 0x55, 0xFF], [0x15, 0x3F, 0x15, 0xFF]),
            (ChatColor::Aqua, 'b', [0x55, 0xFF, 0xFF, 0xFF], [0x15, 0x3F, 0x3F, 0xFF]),
            (ChatColor::Red, 'c', [0xFF, 0x55, 0x55, 0xFF], [0x3F, 0x15, 0x15, 0xFF]),
            (ChatColor::LightPurple, 'd', [0xFF, 0x55, 0xFF, 0xFF], [0x3F, 0x15, 0x3F, 0xFF]),
            (ChatColor::Yellow, 'e', [0xFF, 0xFF, 0x55, 0xFF], [0x3F, 0x3F, 0x15, 0xFF]),
            (ChatColor::White, 'f', [0xFF, 0xFF, 0xFF, 0xFF], [0x3F, 0x3F, 0x3F, 0xFF]),
        ];

        for (i, (color, code, rgba, shadow)) in expected.into_iter().enumerate() {
            assert_eq!(color.index(), i as u8);
            assert_eq!(ChatColor::from_index(i as u8), Some(color));
            assert_eq!(color.code(), code);
            assert_eq!(ChatColor::from_code(code), Some(color));
            assert_eq!(ChatColor::from_code(code.to_ascii_uppercase()), Some(color));
            assert_eq!(ChatColor::from_name(color.name()), Some(color));
            assert_eq!(color.rgba(), rgba);
            assert_eq!(color.shadow_rgba(), shadow);
        }
    }

    // =========================================================================
    // 2. Legacy `§` Codes & Strip Formatting
    // =========================================================================

    #[test]
    fn legacy_codes_color_resets_formatting_flags() {
        // In 1.8.9 FontRenderer, a color code clears bold/italic/etc.
        let spans = parse_legacy_codes("§a§l§nBoldGreen§cPlainRed§oItalicRed§rReset");
        assert_eq!(spans.len(), 4);

        assert_eq!(spans[0].text, "BoldGreen");
        assert_eq!(spans[0].style.color, ChatColor::Green);
        assert!(spans[0].style.bold);
        assert!(spans[0].style.underlined);
        assert!(!spans[0].style.italic);

        assert_eq!(spans[1].text, "PlainRed");
        assert_eq!(spans[1].style.color, ChatColor::Red);
        assert!(!spans[1].style.bold);
        assert!(!spans[1].style.underlined);

        assert_eq!(spans[2].text, "ItalicRed");
        assert_eq!(spans[2].style.color, ChatColor::Red);
        assert!(spans[2].style.italic);

        assert_eq!(spans[3].text, "Reset");
        assert_eq!(spans[3].style, TextStyle::plain());
    }

    #[test]
    fn legacy_codes_uppercase_and_all_fancy_flags() {
        let spans = parse_legacy_codes("§6§K§L§M§N§OGoldAll");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text, "GoldAll");
        assert_eq!(
            spans[0].style,
            TextStyle {
                color: ChatColor::Gold,
                bold: true,
                italic: true,
                underlined: true,
                strikethrough: true,
                obfuscated: true,
            }
        );
    }

    #[test]
    fn strip_formatting_removes_valid_codes_only() {
        assert_eq!(
            strip_formatting("§c[ADMIN] §6Hypixel§r: §aHello §lWorld!"),
            "[ADMIN] Hypixel: Hello World!"
        );
        // Standalone or invalid § sequences stay literal
        assert_eq!(strip_formatting("Section § 5 and trailing §"), "Section § 5 and trailing §");
    }

    // =========================================================================
    // 3. JSON Chat Component Parser
    // =========================================================================

    #[test]
    fn parse_json_plain_string_and_inline_legacy() {
        let spans = parse_chat_json(r#""§eHello §bSteve!""#);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0], StyledSpan::new("Hello ", TextStyle::with_color(ChatColor::Yellow)));
        assert_eq!(spans[1], StyledSpan::new("Steve!", TextStyle::with_color(ChatColor::Aqua)));
    }

    #[test]
    fn parse_json_nested_extra_with_style_inheritance_and_overrides() {
        let json = r#"{
            "text": "Root ",
            "color": "gold",
            "bold": true,
            "extra": [
                { "text": "Inherited " },
                { "text": "NotBold ", "bold": false, "italic": true },
                {
                    "text": "GreenParent ",
                    "color": "green",
                    "extra": [
                        { "text": "DeepChild", "underlined": true }
                    ]
                },
                { "text": "ResetColor", "color": "reset", "bold": false }
            ]
        }"#;

        let spans = parse_chat_json(json);
        assert_eq!(spans.len(), 5);

        // "Root " + "Inherited " have identical (Gold, bold=true) -> merged into one span
        assert_eq!(spans[0].text, "Root Inherited ");
        assert_eq!(spans[0].style.color, ChatColor::Gold);
        assert!(spans[0].style.bold);
        assert!(!spans[0].style.italic);

        assert_eq!(spans[1].text, "NotBold ");
        assert_eq!(spans[1].style.color, ChatColor::Gold);
        assert!(!spans[1].style.bold);
        assert!(spans[1].style.italic);

        assert_eq!(spans[2].text, "GreenParent ");
        assert_eq!(spans[2].style.color, ChatColor::Green);
        assert!(spans[2].style.bold);

        assert_eq!(spans[3].text, "DeepChild");
        assert_eq!(spans[3].style.color, ChatColor::Green);
        assert!(spans[3].style.bold);
        assert!(spans[3].style.underlined);

        assert_eq!(spans[4].text, "ResetColor");
        assert_eq!(spans[4].style, TextStyle::plain());
    }

    #[test]
    fn parse_json_inline_legacy_does_not_leak_to_extra_siblings() {
        let json = r#"{
            "color": "red",
            "text": "Start §aInlineGreen",
            "extra": [
                { "text": " SiblingRed" }
            ]
        }"#;
        let spans = parse_chat_json(json);
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0], StyledSpan::new("Start ", TextStyle::with_color(ChatColor::Red)));
        assert_eq!(
            spans[1],
            StyledSpan::new("InlineGreen", TextStyle::with_color(ChatColor::Green))
        );
        assert_eq!(
            spans[2],
            StyledSpan::new(" SiblingRed", TextStyle::with_color(ChatColor::Red))
        );
    }

    #[test]
    fn parse_json_translate_sequential_and_positional_and_percent() {
        let json = r#"{
            "translate": "chat.type.text",
            "color": "gray",
            "with": [
                { "text": "Notch", "color": "gold", "bold": true },
                "Hello 100%% world!"
            ]
        }"#;
        let spans = parse_chat_json(json);
        assert_eq!(spans_to_plain_text(&spans), "<Notch> Hello 100%% world!");
        assert_eq!(spans[0], StyledSpan::new("<", TextStyle::with_color(ChatColor::Gray)));
        assert_eq!(spans[1].text, "Notch");
        assert_eq!(spans[1].style.color, ChatColor::Gold);
        assert!(spans[1].style.bold);
        assert_eq!(
            spans[2],
            StyledSpan::new("> Hello 100%% world!", TextStyle::with_color(ChatColor::Gray))
        );

        // Positional %2$s / %1$s and literal %% in the format string itself
        let custom = r#"{
            "translate": "%2$s scored 100%% against %1$s!",
            "color": "yellow",
            "with": [
                { "text": "Alex", "color": "aqua" },
                { "text": "Steve", "color": "green" }
            ]
        }"#;
        let spans = parse_chat_json(custom);
        assert_eq!(spans_to_plain_text(&spans), "Steve scored 100% against Alex!");
        assert_eq!(spans[0], StyledSpan::new("Steve", TextStyle::with_color(ChatColor::Green)));
        assert_eq!(
            spans[1],
            StyledSpan::new(" scored 100% against ", TextStyle::with_color(ChatColor::Yellow))
        );
        assert_eq!(spans[2], StyledSpan::new("Alex", TextStyle::with_color(ChatColor::Aqua)));
        assert_eq!(spans[3], StyledSpan::new("!", TextStyle::with_color(ChatColor::Yellow)));
    }

    #[test]
    fn parse_json_array_root_style_inheritance() {
        let json = r#"[
            { "text": "A", "color": "red" },
            { "text": "B" },
            { "text": "C", "color": "blue" }
        ]"#;
        let spans = parse_chat_json(json);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0], StyledSpan::new("AB", TextStyle::with_color(ChatColor::Red)));
        assert_eq!(spans[1], StyledSpan::new("C", TextStyle::with_color(ChatColor::Blue)));
    }

    #[test]
    fn parse_json_malformed_falls_back_to_legacy() {
        let spans = parse_chat_json("§cServer restarting soon");
        assert_eq!(spans.len(), 1);
        assert_eq!(
            spans[0],
            StyledSpan::new("Server restarting soon", TextStyle::with_color(ChatColor::Red))
        );
    }

    // =========================================================================
    // 4. Scoreboard & Hypixel-Style Team-Prefixed Sidebar Rendering
    // =========================================================================

    #[test]
    fn scoreboard_hypixel_bedwars_sidebar_rendering() {
        let mut sb = Scoreboard::new();

        // S3B: Create objective "BWP" with bold yellow title
        sb.handle_s3b_objective("BWP", 0, Some("§e§lBED WARS"), Some(RenderType::Integer));
        // S3D: Bind to Sidebar (slot 1)
        sb.set_display_slot(1, "BWP");

        // Hypixel uses fake invisible color-code entries + team prefix/suffix (16 chars each)
        // Line 12: Date
        sb.create_team(
            "team_12",
            TeamInfo {
                prefix: "§712/06/26 ".into(),
                suffix: "§8m42A".into(),
                ..Default::default()
            },
            ["§0§r"],
        );
        sb.handle_s3c_update_score("§0§r", 0, "BWP", 12);

        // Line 10: Next Event
        sb.create_team(
            "team_10",
            TeamInfo {
                prefix: "§fDiamond II in ".into(),
                suffix: "§a4:32".into(),
                ..Default::default()
            },
            ["§1§r"],
        );
        sb.handle_s3c_update_score("§1§r", 0, "BWP", 10);

        // Line 8: Red team bed alive — color code in player_name carries into suffix!
        sb.create_team(
            "team_8",
            TeamInfo {
                prefix: "§cR §fRed: ".into(),
                suffix: "✓".into(),
                ..Default::default()
            },
            ["§a"],
        );
        sb.handle_s3c_update_score("§a", 0, "BWP", 8);

        // Line 7: Blue team bed broken
        sb.create_team(
            "team_7",
            TeamInfo {
                prefix: "§9B §fBlue: ".into(),
                suffix: "§c✗".into(),
                ..Default::default()
            },
            ["§2§r"],
        );
        sb.handle_s3c_update_score("§2§r", 0, "BWP", 7);

        // Line 1: Footer
        sb.create_team(
            "team_1",
            TeamInfo {
                prefix: "§ewww.hypixel".into(),
                suffix: ".net".into(),
                ..Default::default()
            },
            ["§3§r"],
        );
        sb.handle_s3c_update_score("§3§r", 0, "BWP", 1);

        // Hidden entry starting with '#' must NOT appear in sidebar
        sb.update_score("#hidden_internal", "BWP", 999);

        let view = sb.render_sidebar().expect("sidebar should be active");
        assert_eq!(view.objective_name, "BWP");
        assert_eq!(view.plain_title, "BED WARS");
        assert_eq!(view.title_spans.len(), 1);
        assert_eq!(view.title_spans[0].style.color, ChatColor::Yellow);
        assert!(view.title_spans[0].style.bold);

        assert_eq!(view.entries.len(), 5);
        // Sorted descending by score: 12, 10, 8, 7, 1
        assert_eq!(view.entries[0].score, 12);
        assert_eq!(view.entries[0].plain_text, "12/06/26 m42A");

        assert_eq!(view.entries[1].score, 10);
        assert_eq!(view.entries[1].plain_text, "Diamond II in 4:32");

        // Verify color code in entry name ("§a") styled the suffix ("✓") green!
        assert_eq!(view.entries[2].score, 8);
        assert_eq!(view.entries[2].plain_text, "R Red: ✓");
        assert_eq!(
            view.entries[2].spans.last().unwrap(),
            &StyledSpan::new("✓", TextStyle::with_color(ChatColor::Green))
        );

        assert_eq!(view.entries[3].score, 7);
        assert_eq!(view.entries[3].plain_text, "B Blue: ✗");

        assert_eq!(view.entries[4].score, 1);
        assert_eq!(view.entries[4].plain_text, "www.hypixel.net");
        // Yellow from prefix carries through "§3§r"? Wait: "§3§r" resets to White!
        // Let's verify exact 1.8.9 behavior: "§ewww.hypixel" + "§3§r" + ".net"
        assert_eq!(
            view.entries[4].spans[0],
            StyledSpan::new("www.hypixel", TextStyle::with_color(ChatColor::Yellow))
        );
        assert_eq!(
            view.entries[4].spans[1],
            StyledSpan::new(".net", TextStyle::with_color(ChatColor::White))
        );

        // S3E mode 2: Update team_10 suffix dynamically (timer ticks down)
        sb.update_team(
            "team_10",
            TeamInfo {
                prefix: "§fDiamond II in ".into(),
                suffix: "§a4:31".into(),
                ..Default::default()
            },
        );
        let updated = sb.render_sidebar().unwrap();
        assert_eq!(updated.entries[1].plain_text, "Diamond II in 4:31");
    }

    #[test]
    fn scoreboard_top_15_limit_tie_breaking_and_mutations() {
        let mut sb = Scoreboard::new();
        sb.create_objective("top", "§bTop Players", RenderType::Integer);
        sb.set_display_slot(1, "top");

        for i in 1..=20 {
            sb.update_score(format!("Player{i:02}"), "top", i);
        }
        // Add a tie at score 20 to verify case-insensitive alphabetical tie-breaking
        sb.update_score("alpha", "top", 20);

        let view = sb.render_sidebar().unwrap();
        assert_eq!(view.entries.len(), MAX_SIDEBAR_ENTRIES);
        assert_eq!(view.entries[0].player_name, "alpha");
        assert_eq!(view.entries[0].score, 20);
        assert_eq!(view.entries[1].player_name, "Player20");
        assert_eq!(view.entries[1].score, 20);
        assert_eq!(view.entries[14].score, 7);

        // Remove score for "alpha" from all objectives (S3C action 1 with empty objective)
        sb.handle_s3c_update_score("alpha", 1, "", 0);
        let view2 = sb.render_sidebar().unwrap();
        assert_eq!(view2.entries[0].player_name, "Player20");

        // Update objective title (S3B mode 2)
        sb.handle_s3b_objective("top", 2, Some("§aUpdated"), Some(RenderType::Hearts));
        assert_eq!(sb.objective_in_slot(DisplaySlot::Sidebar).unwrap().render_type, RenderType::Hearts);
        assert_eq!(sb.render_sidebar().unwrap().plain_title, "Updated");

        // Remove objective (S3B mode 1) clears display slot and scores
        sb.handle_s3b_objective("top", 1, None, None);
        assert!(sb.render_sidebar().is_none());
        assert!(sb.display_slots[1].is_none());
    }

    #[test]
    fn scoreboard_team_membership_transfer_and_removal() {
        let mut sb = Scoreboard::new();
        sb.create_team(
            "red",
            TeamInfo {
                prefix: "§c[RED] ".into(),
                color: Some(ChatColor::Red),
                friendly_flags: 0b11,
                ..Default::default()
            },
            ["Steve"],
        );
        sb.create_team(
            "blue",
            TeamInfo {
                prefix: "§9[BLUE] ".into(),
                color: Some(ChatColor::Blue),
                ..Default::default()
            },
            Vec::<String>::new(),
        );

        assert_eq!(sb.format_player_name("Steve"), "§c[RED] Steve");
        assert!(sb.get_player_team("Steve").unwrap().allow_friendly_fire());
        assert!(sb.get_player_team("Steve").unwrap().can_see_friendly_invisibles());

        // S3E mode 3: Move Steve to blue team
        sb.add_players_to_team("blue", ["Steve"]);
        assert_eq!(sb.format_player_name("Steve"), "§9[BLUE] Steve");
        assert!(!sb.teams["red"].members.contains("Steve"));
        assert!(sb.teams["blue"].members.contains("Steve"));

        // S3E mode 4: Remove Steve from blue team
        sb.remove_players_from_team("blue", ["Steve"]);
        assert_eq!(sb.format_player_name("Steve"), "Steve");
        assert!(sb.get_player_team("Steve").is_none());

        // S3E mode 1: Remove red team
        sb.add_players_to_team("red", ["Alex"]);
        sb.remove_team("red");
        assert!(sb.get_player_team("Alex").is_none());
    }

    // =========================================================================
    // 5. ChatHistory Ring Buffer, Vanilla Fade Alpha & Scroll
    // =========================================================================

    #[test]
    fn chat_history_fade_alpha_exact_vanilla_curve() {
        // First 180 ticks (9 seconds): full opacity 1.0
        assert_eq!(calculate_fade_alpha(0, false), 1.0);
        assert_eq!(calculate_fade_alpha(100, false), 1.0);
        assert_eq!(calculate_fade_alpha(180, false), 1.0);

        // Mid-fade at tick 190 (9.5s): ((1 - 190/200) * 10)^2 = 0.5^2 = 0.25
        let alpha_190 = calculate_fade_alpha(190, false);
        assert!((alpha_190 - 0.25).abs() < 1e-6);

        // Completely faded at 200+ ticks (10s)
        assert_eq!(calculate_fade_alpha(200, false), 0.0);
        assert_eq!(calculate_fade_alpha(500, false), 0.0);

        // Always 1.0 when chat GUI is open
        assert_eq!(calculate_fade_alpha(500, true), 1.0);
    }

    #[test]
    fn chat_history_ring_buffer_visibility_and_scroll() {
        let mut history = ChatHistory::with_capacity(5);
        for tick in 0..8u64 {
            history.push_json(&format!(r#"{{"text":"msg {tick}","color":"white"}}"#), tick * 50);
        }

        // Capacity capped at 5; newest first: msg 7, 6, 5, 4, 3
        assert_eq!(history.len(), 5);
        assert_eq!(history.messages()[0].plain_text, "msg 7");
        assert_eq!(history.messages()[4].plain_text, "msg 3");

        // At tick 380:
        // msg 7 (t=350, age=30) -> visible (alpha=1.0)
        // msg 6 (t=300, age=80) -> visible (alpha=1.0)
        // msg 5 (t=250, age=130) -> visible (alpha=1.0)
        // msg 4 (t=200, age=180) -> visible (alpha=1.0)
        // msg 3 (t=150, age=230) -> faded out when closed!
        let closed = history.visible_messages(380, false, 10);
        assert_eq!(closed.len(), 4);
        assert_eq!(closed[0].message.plain_text, "msg 7");
        assert_eq!(closed[3].message.plain_text, "msg 4");

        // When chat is open, all 5 are visible with alpha 1.0 and scroll works
        let open_all = history.visible_messages(380, true, 10);
        assert_eq!(open_all.len(), 5);
        assert_eq!(open_all[4].alpha, 1.0);

        // Scroll with viewport of 2 lines (max_scroll = 5 - 2 = 3)
        history.scroll(2, 2);
        assert_eq!(history.scroll_pos(), 2);
        let scrolled = history.visible_messages(380, true, 2);
        assert_eq!(scrolled.len(), 2);
        assert_eq!(scrolled[0].message.plain_text, "msg 5");
        assert_eq!(scrolled[1].message.plain_text, "msg 4");

        // Clamp upper & lower scroll bounds
        history.scroll(100, 2);
        assert_eq!(history.scroll_pos(), 3);
        history.scroll(-100, 2);
        assert_eq!(history.scroll_pos(), 0);
        assert!(!history.is_scrolled());
    }

    #[test]
    fn chat_history_line_id_replacement_and_sent_messages() {
        let mut history = ChatHistory::new();
        history.push_message(ChatMessage::with_metadata(
            parse_legacy_codes("§7Loading..."),
            10,
            500,
            42,
        ));
        history.push_legacy("§aOther line", 15);
        history.push_message(ChatMessage::with_metadata(
            parse_legacy_codes("§aLoaded!"),
            20,
            1000,
            42,
        ));

        assert_eq!(history.len(), 2);
        assert_eq!(history.messages()[0].plain_text, "Loaded!");
        assert_eq!(history.messages()[0].timestamp_ms, 1000);
        assert_eq!(history.messages()[1].plain_text, "Other line");

        history.delete_by_id(42);
        assert_eq!(history.len(), 1);
        assert_eq!(history.messages()[0].plain_text, "Other line");

        history.push_sent("/play bedwars_four_four");
        history.push_sent("/play bedwars_four_four");
        history.push_sent("gg");
        assert_eq!(history.sent_messages(), &["/play bedwars_four_four", "gg"]);
    }

    #[test]
    fn scoreboard_team_specific_sidebar_slot() {
        let mut sb = Scoreboard::new();
        sb.create_objective("global", "§fGlobal", RenderType::Integer);
        sb.create_objective("red_hud", "§cRed Team HUD", RenderType::Integer);
        sb.set_display_slot(1, "global");
        // Slot 3 + ChatColor::Red.index() (12) = 15 (`sidebar.team.red`)
        sb.set_display_slot(3 + ChatColor::Red.index(), "red_hud");
        sb.create_team(
            "red",
            TeamInfo {
                color: Some(ChatColor::Red),
                ..Default::default()
            },
            ["RedPlayer"],
        );

        assert_eq!(
            sb.render_sidebar_for_player("RedPlayer").unwrap().plain_title,
            "Red Team HUD"
        );
        assert_eq!(
            sb.render_sidebar_for_player("NeutralPlayer").unwrap().plain_title,
            "Global"
        );
    }

    #[test]
    fn scoreboard_can_viewer_see_nametag_matches_vanilla_189_when_viewer_has_no_team() {
        let mut sb = Scoreboard::new();
        sb.create_team(
            "npc_hide_other",
            TeamInfo {
                name_tag_visibility: NameTagVisibility::HideForOtherTeams,
                ..Default::default()
            },
            ["LobbyNpc", "NpcMate"],
        );
        sb.create_team(
            "npc_hide_own",
            TeamInfo {
                name_tag_visibility: NameTagVisibility::HideForOwnTeam,
                ..Default::default()
            },
            ["OwnTarget", "OwnMate"],
        );
        sb.create_team("other_team", TeamInfo::default(), ["OtherTeamViewer"]);
        sb.create_team(
            "hidden_never",
            TeamInfo {
                name_tag_visibility: NameTagVisibility::Never,
                ..Default::default()
            },
            ["NeverTarget"],
        );

        // Exact vanilla `RendererLivingEntity.java:446, 448`: viewer with NO team (`None`)
        // CAN see nametags for both `HideForOtherTeams` and `HideForOwnTeam`, but NOT `Never`!
        assert!(sb.can_viewer_see_nametag("NoTeamPlayer", "LobbyNpc"));
        assert!(sb.can_viewer_see_nametag("NoTeamPlayer", "OwnTarget"));
        assert!(!sb.can_viewer_see_nametag("NoTeamPlayer", "NeverTarget"));

        // Viewers ON a team follow exact same-team vs other-team visibility rules.
        assert!(sb.can_viewer_see_nametag("NpcMate", "LobbyNpc"));
        assert!(!sb.can_viewer_see_nametag("OtherTeamViewer", "LobbyNpc"));
        assert!(!sb.can_viewer_see_nametag("OwnMate", "OwnTarget"));
        assert!(sb.can_viewer_see_nametag("OtherTeamViewer", "OwnTarget"));
    }

    #[test]
    fn parse_json_custom_translation_lookup() {
        let json = r#"{"translate":"custom.bed.destroyed","color":"white","with":[{"text":"RED","color":"red","bold":true}]}"#;
        let spans = parse_chat_json_with_translations(json, |key| match key {
            "custom.bed.destroyed" => Some("§lBED DESTRUCTION > %s Bed was destroyed!"),
            _ => None,
        });
        assert_eq!(spans_to_plain_text(&spans), "BED DESTRUCTION > RED Bed was destroyed!");
        assert!(spans[0].style.bold);
        assert_eq!(spans[1].text, "RED");
        assert_eq!(spans[1].style.color, ChatColor::Red);
        assert!(spans[1].style.bold);
    }

    // =========================================================================
    // 6. Complete Vanilla 1.8.9 Audit Tests (Translate, Style, Score, GuiNewChat)
    // =========================================================================

    #[test]
    fn parse_json_multiplayer_player_joined_exact_vanilla() {
        let json = r#"{"translate":"multiplayer.player.joined","color":"yellow","with":["ValkyriaRust"]}"#;
        let spans = parse_chat_json(json);
        assert_eq!(spans_to_plain_text(&spans), "ValkyriaRust joined the game");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].style, TextStyle::with_color(ChatColor::Yellow));
    }

    #[test]
    fn parse_lang_file_and_hashmap_lookup_and_fallback() {
        let lang_data = "\
# Vanilla 1.8.9 en_US.lang sample\r\n\
multiplayer.player.joined=%s joined the game\r\n\
commands.generic.num.tooSmall=The number you have entered (%d) is too small, it must be at least %d\r\n\
commands.generic.double.tooSmall=Value (%1$.2f) must be >= %2$.2f (100%% check)\r\n\
custom.eq=a=b=c %1$s\r\n\
";
        let map = parse_lang_file(lang_data);
        assert_eq!(map.get("multiplayer.player.joined").map(String::as_str), Some("%s joined the game"));
        assert_eq!(
            map.get("commands.generic.num.tooSmall").map(String::as_str),
            Some("The number you have entered (%s) is too small, it must be at least %s")
        );
        assert_eq!(
            map.get("commands.generic.double.tooSmall").map(String::as_str),
            Some("Value (%1$s) must be >= %2$s (100%% check)")
        );
        assert_eq!(map.get("custom.eq").map(String::as_str), Some("a=b=c %1$s"));

        let num_json = r#"{"translate":"commands.generic.double.tooSmall","with":["1.25","5.00"]}"#;
        let spans = parse_chat_json_with_map(num_json, &map);
        assert_eq!(spans_to_plain_text(&spans), "Value (1.25) must be >= 5.00 (100% check)");

        // Trait-object lookup closure (`Option<&dyn Fn(&str) -> Option<&str>>`) + fallback to raw key
        let closure = |k: &str| map.get(k).map(String::as_str);
        let spans_known = parse_chat_json_with_lookup(
            r#"{"translate":"custom.eq","with":["OK"]}"#,
            Some(&closure),
        );
        assert_eq!(spans_to_plain_text(&spans_known), "a=b=c OK");

        let spans_unknown = parse_chat_json_with_lookup(
            r#"{"translate":"untranslated.missing.key","with":["ignored"]}"#,
            None,
        );
        assert_eq!(spans_to_plain_text(&spans_unknown), "untranslated.missing.key");
    }

    #[test]
    fn parse_json_recursive_translate_with_child_style_inheritance() {
        let json = r#"{
            "translate": "chat.type.achievement",
            "color": "yellow",
            "italic": true,
            "with": [
                { "text": "ValkyriaRust", "color": "aqua", "bold": true },
                {
                    "translate": "chat.square_brackets",
                    "color": "green",
                    "italic": false,
                    "with": [
                        {
                            "translate": "custom.inner",
                            "underlined": true,
                            "with": ["Wood", "Stone"]
                        }
                    ]
                }
            ]
        }"#;
        let spans = parse_chat_json_with_translations(json, |k| match k {
            "custom.inner" => Some("%2$s > %1$s 100%%"),
            _ => None,
        });
        assert_eq!(
            spans_to_plain_text(&spans),
            "ValkyriaRust has just earned the achievement [Stone > Wood 100%]"
        );

        // Arg 0 inherits italic=true from root, overrides color=Aqua & bold=true
        assert_eq!(spans[0].text, "ValkyriaRust");
        assert_eq!(spans[0].style.color, ChatColor::Aqua);
        assert!(spans[0].style.bold);
        assert!(spans[0].style.italic);

        // Literal middle inherits Yellow + italic=true
        assert_eq!(spans[1].text, " has just earned the achievement ");
        assert_eq!(spans[1].style.color, ChatColor::Yellow);
        assert!(spans[1].style.italic);
        assert!(!spans[1].style.bold);

        // "[" inherits Green + italic=false
        assert_eq!(spans[2].text, "[");
        assert_eq!(spans[2].style.color, ChatColor::Green);
        assert!(!spans[2].style.italic);
        assert!(!spans[2].style.underlined);

        // Inner translate inherits Green + italic=false, adds underlined=true
        assert_eq!(spans[3].text, "Stone > Wood 100%");
        assert_eq!(spans[3].style.color, ChatColor::Green);
        assert!(!spans[3].style.italic);
        assert!(spans[3].style.underlined);

        // "]" returns to Green + italic=false, underlined=false
        assert_eq!(spans[4].text, "]");
        assert_eq!(spans[4].style.color, ChatColor::Green);
        assert!(!spans[4].style.underlined);
    }

    #[test]
    fn parse_json_chat_style_reset_preserves_inherited_flags_and_nested_arrays() {
        // Vanilla ChatStyle.getFormattingCode(): color=RESET emits §r, then inherited bold emits §l
        let json = r#"{
            "text": "A",
            "color": "gold",
            "bold": true,
            "strikethrough": true,
            "obfuscated": true,
            "extra": [
                { "text": "B", "color": "reset" },
                { "text": "C", "color": "reset", "bold": false, "strikethrough": false, "obfuscated": false }
            ]
        }"#;
        let spans = parse_chat_json(json);
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[1].text, "B");
        assert_eq!(spans[1].style.color, ChatColor::White);
        assert!(spans[1].style.bold);
        assert!(spans[1].style.strikethrough);
        assert!(spans[1].style.obfuscated);
        assert_eq!(spans[2], StyledSpan::plain("C"));

        // Nested array root style inheritance (IChatComponent.Serializer)
        let nested_arr = r#"[[{"text":"X","color":"aqua","italic":true},{"text":"Y"}],{"text":"Z"}]"#;
        let arr_spans = parse_chat_json(nested_arr);
        assert_eq!(arr_spans.len(), 1);
        assert_eq!(arr_spans[0].text, "XYZ");
        assert_eq!(arr_spans[0].style.color, ChatColor::Aqua);
        assert!(arr_spans[0].style.italic);
    }

    #[test]
    fn parse_json_score_component_explicit_and_scoreboard_lookup() {
        let mut sb = Scoreboard::new();
        sb.create_objective("kills", "Kills", RenderType::Integer);
        sb.update_score("ValkyriaRust", "kills", 42);
        assert!(sb.entity_has_objective("ValkyriaRust", "kills"));
        assert_eq!(sb.get_score("ValkyriaRust", "kills"), Some(42));
        assert_eq!(Scoreboard::display_slot_name(1).as_deref(), Some("sidebar"));
        assert_eq!(Scoreboard::display_slot_from_name("sidebar.team.red"), Some(15));
        assert_eq!(Scoreboard::display_slot_name(15).as_deref(), Some("sidebar.team.red"));

        // Explicit "value" takes precedence
        let explicit = r#"{"score":{"name":"ValkyriaRust","objective":"kills","value":"99"},"color":"gold","extra":[{"text":" pts"}]}"#;
        let spans = parse_chat_json_with_context(explicit, None, Some(&sb));
        assert_eq!(spans_to_plain_text(&spans), "99 pts");
        assert_eq!(spans[0].style.color, ChatColor::Gold);

        // Missing/empty "value" resolves live from Scoreboard (ChatComponentScore.getUnformattedTextForChat)
        let live = r#"{"score":{"name":"ValkyriaRust","objective":"kills"},"color":"green","bold":true}"#;
        let spans_live = parse_chat_json_with_context(live, None, Some(&sb));
        assert_eq!(spans_to_plain_text(&spans_live), "42");
        assert_eq!(spans_live[0].style.color, ChatColor::Green);
        assert!(spans_live[0].style.bold);

        // Missing entity/objective resolves to empty string
        let absent = r#"{"score":{"name":"Nobody","objective":"kills"}}"#;
        let spans_absent = parse_chat_json_with_context(absent, None, Some(&sb));
        assert!(spans_absent.is_empty());
    }

    #[test]
    fn gui_new_chat_dimensions_widths_wrapping_and_100_line_cap() {
        // Exact GuiNewChat box calculations
        assert_eq!(calculate_chatbox_width(1.0), DEFAULT_CHAT_WIDTH);
        assert_eq!(calculate_chatbox_width(0.0), MIN_CHAT_WIDTH);
        assert_eq!(calculate_chatbox_height(1.0), MAX_CHAT_HEIGHT);
        assert_eq!(calculate_chatbox_height(0.0), MIN_CHAT_HEIGHT);
        assert_eq!(calculate_line_count(1.0), 20);
        assert_eq!(calculate_line_count(0.44366196), 10);
        assert_eq!(effective_chat_width(1.0, 1.0), 320);

        // Exact vanilla ascii.png char widths + bold (+1px)
        assert_eq!(vanilla_char_width(' ', false), 4);
        assert_eq!(vanilla_char_width('i', false), 2);
        assert_eq!(vanilla_char_width('l', false), 3);
        assert_eq!(vanilla_char_width('t', false), 4);
        assert_eq!(vanilla_char_width('f', false), 5);
        assert_eq!(vanilla_char_width('a', false), 6);
        assert_eq!(vanilla_char_width('@', false), 7);
        assert_eq!(vanilla_char_width('a', true), 7);

        // Word wrap at 320px default width preserves styles and keeps all lines <= 320px
        let long_msg = parse_chat_json(
            r#"{"color":"green","text":"Welcome to the server! ","extra":[{"color":"yellow","bold":true,"text":"This is a deliberately long chat message designed to exceed the vanilla 320 pixel GuiNewChat box width so it wraps cleanly onto multiple lines."}]}"#,
        );
        let wrapped = wrap_spans(&long_msg, DEFAULT_CHAT_WIDTH);
        assert!(wrapped.len() >= 3);
        for line in &wrapped {
            assert!(
                vanilla_spans_width(line) <= DEFAULT_CHAT_WIDTH,
                "wrapped line exceeded 320px: width={}",
                vanilla_spans_width(line)
            );
        }
        assert_eq!(
            wrapped
                .iter()
                .map(|l| spans_to_plain_text(l))
                .collect::<String>(),
            spans_to_plain_text(&long_msg)
        );
        // Wrapped continuation preserves bold yellow style
        assert_eq!(wrapped[1][0].style.color, ChatColor::Yellow);
        assert!(wrapped[1][0].style.bold);

        // Explicit newline combined with overflow
        let nl_spans = vec![StyledSpan::new(
            "AAAA BBBB\nCCCC",
            TextStyle::with_color(ChatColor::Aqua),
        )];
        // "AAAA" = 24px, "AAAA BBBB" = 52px -> wraps at 30px
        let nl_wrapped = wrap_spans(&nl_spans, 30);
        let nl_plain: Vec<String> = nl_wrapped.iter().map(|l| spans_to_plain_text(l)).collect();
        assert_eq!(nl_plain, vec!["AAAA", " BBBB", "CCCC"]);

        // ChatHistory::push_wrapped_spans enforces GuiNewChat 100-line cap & bottom-up ordering
        let mut history = ChatHistory::new();
        history.push_wrapped_spans(&nl_spans, 10, 30, 0, false, 10);
        // Index 0 is bottom-most line ("CCCC"), index 2 is top-most ("AAAA")
        assert_eq!(history.len(), 3);
        assert_eq!(history.messages()[0].plain_text, "CCCC");
        assert_eq!(history.messages()[1].plain_text, " BBBB");
        assert_eq!(history.messages()[2].plain_text, "AAAA");

        for i in 0..120u64 {
            history.push_wrapped_json(
                &format!(r#"{{"text":"line {i}"}}"#),
                100 + i,
                DEFAULT_CHAT_WIDTH,
            );
        }
        assert_eq!(history.len(), DEFAULT_MAX_HISTORY);

        // Vanilla opacity multiplier (chatOpacity * 0.9 + 0.1) & IEEE-754 double fade curve
        assert_eq!(calculate_fade_alpha_u8_with_opacity(0, false, 1.0), 255);
        assert_eq!(calculate_fade_alpha_u8_with_opacity(179, false, 1.0), 255);
        // Exact vanilla Java GuiNewChat.java IEEE-754 double: (int)(255.0 * ((1.0 - 180.0/200.0) * 10.0)^2) == 254
        assert_eq!(calculate_fade_alpha_u8_with_opacity(180, false, 1.0), 254);
        assert_eq!(calculate_fade_alpha_u8_with_opacity(190, false, 1.0), 63);
        assert_eq!(calculate_fade_alpha_u8_with_opacity(200, false, 1.0), 0);
        assert_eq!(calculate_fade_alpha_u8_with_opacity(250, true, 1.0), 255);
        assert_eq!(calculate_fade_alpha_u8_with_opacity(0, false, 0.0), 25);
    }

    #[test]
    fn interactive_chat_log_gui_new_chat_lifecycle_refresh_scroll_fade_and_hit_test() {
        use crate::interactive_chat::{
            ChatHitTestLayout, ClickEvent, parse_interactive_chat_json,
        };

        let mut log = InteractiveChatLog::new();
        let narrow = ChatHitTestLayout {
            chat_open: true,
            scale_factor: 1,
            chat_scale: 1.0,
            chat_width: 90,
            chat_height: 27, // 3 visible rows (27 / 9 = 3)
            scroll_pos: 0,
        };

        // 1. Print interactive message with optional deletion ID 1 (e.g., tab-complete line)
        let msg_json = r#"{
            "text": "Click ",
            "extra": [{
                "text": "this long clickable link",
                "color": "aqua",
                "clickEvent": { "action": "run_command", "value": "/join" }
            }]
        }"#;
        log.print_chat_message_with_optional_deletion(
            parse_interactive_chat_json(msg_json),
            1,
            100,
            &narrow,
        );
        assert_eq!(log.chat_lines().len(), 1);
        assert!(log.drawn_chat_lines().len() >= 2);

        // Replacing line_id = 1 deletes all previous wrapped lines of ID 1 first
        log.print_chat_message_with_optional_deletion(
            parse_interactive_chat_json(r#"{"text":"Replaced","color":"green"}"#),
            1,
            110,
            &narrow,
        );
        assert_eq!(log.chat_lines().len(), 1);
        assert_eq!(log.drawn_chat_lines().len(), 1);

        // Push 5 more messages so we can scroll & test `isScrolled` on incoming message while scrolled
        for i in 0..5i32 {
            let j = format!(
                r#"{{"text":"Line{i}","clickEvent":{{"action":"run_command","value":"/c{i}"}}}}"#
            );
            log.print_chat_message(parse_interactive_chat_json(&j), 120 + i, &narrow);
        }
        assert_eq!(log.drawn_chat_lines().len(), 6);

        // Scroll up by 2 lines (max scroll = 6 - 3 = 3)
        log.scroll(2, &narrow);
        assert_eq!(log.scroll_pos(), 2);
        assert!(!log.is_scrolled());

        // Incoming message while chat_open && scroll_pos > 0 increments scroll and sets `is_scrolled = true`
        log.print_chat_message(
            parse_interactive_chat_json(msg_json),
            130,
            &narrow,
        );
        assert!(log.is_scrolled());
        assert!(log.scroll_pos() >= 3);

        // Refresh chat at wider 320px width re-wraps `msg_json` into 1 single line & resets scroll
        let wide = ChatHitTestLayout {
            chat_width: 320,
            chat_height: 180,
            ..narrow
        };
        log.refresh_chat(&wide);
        assert_eq!(log.scroll_pos(), 0);
        assert!(!log.is_scrolled());
        assert_eq!(log.drawn_chat_lines().len(), log.chat_lines().len());

        // Hit-test the re-wrapped bottom-most line ("Click " = 26px, followed by aqua clickable link)
        // LWJGL origin at scale_factor=1 is (3, 27); x = 3 + 30 hits the clickable link!
        let hit = log
            .get_chat_component(3 + 30, 27 + 2, &wide)
            .expect("must hit clickable link after refresh_chat");
        assert_eq!(
            hit.span.click_event,
            Some(ClickEvent::RunCommand("/join".to_owned()))
        );

        // Verify exact 200-tick -> 20-tick fade curve in `visible_drawn_lines`
        // Newest line was added at tick 130:
        // - tick 309 (age 179): alpha = 255
        // - tick 310 (age 180): IEEE-754 double -> 254
        // - tick 320 (age 190): 63
        // - tick 330 (age 200): faded out when closed, alpha=255 when open
        let vis_179 = log.visible_drawn_lines(309, false, 1.0, 10);
        assert_eq!(vis_179[0].alpha_u8, 255);
        let vis_180 = log.visible_drawn_lines(310, false, 1.0, 10);
        assert_eq!(vis_180[0].alpha_u8, 254);
        let vis_190 = log.visible_drawn_lines(320, false, 1.0, 10);
        assert_eq!(vis_190[0].alpha_u8, 63);
        let vis_200_closed = log.visible_drawn_lines(330, false, 1.0, 10);
        assert!(vis_200_closed.is_empty());
        let vis_200_open = log.visible_drawn_lines(330, true, 1.0, 10);
        assert_eq!(vis_200_open.len(), log.drawn_chat_lines().len());
        assert_eq!(vis_200_open[0].alpha_u8, 255);
    }
}
