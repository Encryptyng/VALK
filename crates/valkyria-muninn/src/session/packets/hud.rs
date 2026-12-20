//! Chat, player list, titles, statistics and scoreboard events.

use crate::session::SessionScreen;
use crate::session::GameSession;
use crate::session::render_items::tab_head_ui_icon_key;
use valkyria_chat::interactive_chat::{ChatInputState as TabChatInput, S3APacketTabComplete, TabCompleteResponse};
use valkyria_chat::{NameTagVisibility, RenderType, TeamInfo, spans_to_legacy_formatted, spans_to_plain_text};
use valkyria_entities::EntityKind;
use valkyria_ui::tab_and_overlays::TabPlayerEntry;

impl GameSession {
    pub(super) fn handle_player_list_update_packet(
        &mut self,
        action: i32,
        entries: Vec<valkyria_protocol::PlayerListEntry>,
    ) {
        for e in entries {
            match action {
                0 => {
                    let name = e.name.clone().unwrap_or_default();
                    if !name.is_empty() {
                        if self.player_names.len() >= 4096 && !self.player_names.contains_key(&e.uuid) {
                            self.player_names.clear();
                        }
                        self.player_names.insert(e.uuid, name.clone());
                    }
                    let display_name = e
                        .display_name
                        .as_deref()
                        .map(|j| spans_to_legacy_formatted(&self.parse_chat_json_localized(j)));
                    // Vanilla `GameType.getByID`: any unknown ID outside 0..=3 maps to SURVIVAL (0),
                    // NEVER clamped to SPECTATOR (3) which would make plugin NPCs/players unhittable!
                    let gm = match e.gamemode.unwrap_or(0) {
                        0..=3 => e.gamemode.unwrap_or(0) as u8,
                        _ => 0,
                    };
                    self.tab_players.insert(
                        e.uuid,
                        TabPlayerEntry {
                            name,
                            display_name,
                            ping_ms: e.ping.unwrap_or(0),
                            gamemode: gm,
                            score: None,
                            team_name: String::new(),
                        },
                    );
                    for (_, ent) in self.entities.iter_mut() {
                        if matches!(ent.kind, EntityKind::Player { uuid, .. } if uuid == e.uuid) {
                            ent.is_spectator = gm == 3;
                        }
                    }
                    // Decode S38 GameProfile "textures" base64 property for custom skins/capes/NPCs
                    let mut requested_explicit_url = false;
                    for (prop_name, prop_val, _) in &e.properties {
                        if prop_name == "textures"
                            && let Some((skin_url, is_slim, cape_url)) =
                                valkyria_assets::skins::parse_textures_property_base64(prop_val)
                            && let Some(url) = skin_url
                        {
                            requested_explicit_url = true;
                            self.skin_cache
                                .request_from_url_with_model(e.uuid, url, cape_url, is_slim);
                        }
                    }
                    if !requested_explicit_url {
                        self.skin_cache.request_skin(e.uuid);
                    }
                    // If this Tab player's skin is already cached in memory, immediately
                    // ensure their 64×64 head sheet is queued for the UI icon cache!
                    if let Some(resolved) = self.skin_cache.get(e.uuid)
                        && resolved.skin_rgba.len() == 64 * 64 * 4
                    {
                        let ui_key = tab_head_ui_icon_key(e.uuid);
                        if self.uploaded_ui_icon_keys.insert(ui_key) {
                            self.pending_keyed_ui_icon_uploads
                                .push((ui_key, 64, 64, resolved.skin_rgba.clone()));
                        }
                    }
                }
                1 => {
                    if let Some(tp) = self.tab_players.get_mut(&e.uuid)
                        && let Some(gm) = e.gamemode
                    {
                        let gm_u8 = match gm {
                            0..=3 => gm as u8,
                            _ => 0,
                        };
                        tp.gamemode = gm_u8;
                        for (_, ent) in self.entities.iter_mut() {
                            if matches!(ent.kind, EntityKind::Player { uuid, .. } if uuid == e.uuid) {
                                ent.is_spectator = gm_u8 == 3;
                            }
                        }
                    }
                }
                2 => {
                    if let Some(tp) = self.tab_players.get_mut(&e.uuid)
                        && let Some(ping) = e.ping
                    {
                        tp.ping_ms = ping;
                    }
                }
                3 => {
                    let parsed_dn = e
                        .display_name
                        .as_deref()
                        .map(|j| spans_to_legacy_formatted(&self.parse_chat_json_localized(j)));
                    if let Some(tp) = self.tab_players.get_mut(&e.uuid) {
                        tp.display_name = parsed_dn;
                    }
                }
                4 => {
                    // Remove from live Tab list, but keep `player_names` cached so
                    // NPC plugins (Citizens/BlocksMC) that remove NPCs from Tab right
                    // before/after `S0C SpawnPlayer` still resolve real NPC names.
                    self.tab_players.remove(&e.uuid);
                }
                _ => {}
            }
        }
    }

    pub(super) fn handle_chat_packet(&mut self, json: String, position: i8) {
        let spans = self.parse_chat_json_localized(&json);
        let plain = spans_to_plain_text(&spans);
        let formatted = spans_to_legacy_formatted(&spans);
        if position == 2 {
            // Exact vanilla `GuiIngame.setRecordPlaying` (`GuiIngame.java:868-872`):
            // an empty actionbar packet immediately clears any active actionbar overlay.
            self.record_is_playing = false;
            if plain.is_empty() {
                self.titles.show_action_bar(String::new());
            } else {
                self.titles.show_action_bar(formatted);
            }
        } else if !plain.is_empty() {
            // Respect vanilla Chat Visibility (`1` = Commands Only suppresses player chat pos 0,
            // `2` = Hidden suppresses chat box messages while keeping actionbar pos 2).
            let allow_chat = match self.chat_visibility {
                0 => true,
                1 => position != 0,
                _ => false,
            };
            if allow_chat {
                log::info!("[CHAT] {}", plain);
                self.push_chat_json_vanilla(&json);
            }
        }
    }

    pub(super) fn handle_statistics_packet(&mut self, entries: Vec<(String, i32)>) {
        // Exact vanilla `NetHandlerPlayClient.handleStatistics` (`NetHandlerPlayClient.java:1110-1142`):
        // track `stats_initialized` (`field_147308_k`) independently of whether the initial
        // `S37` snapshot was empty, so the very first achievement unlock still fires a toast!
        if !self.stats_initialized {
            self.stats_store.apply_initial_statistics(&entries);
            self.stats_initialized = true;
        } else {
            self.stats_store
                .apply_statistics_with_toast(&entries, &mut self.achievement_toast, self.elapsed_secs);
        }
        if let Some(ach) = &mut self.achievements_screen {
            ach.done_loading();
        }
        if let Some(st) = &mut self.stats_screen {
            st.sync_from_store(&self.stats_store);
        }
    }

    pub(super) fn handle_tab_complete_packet(&mut self, matches: Vec<String>) {
        if matches!(self.screen, SessionScreen::ChatInput) || self.sleeping {
            let mut tmp = TabChatInput::with_text(&self.chat_input.text);
            tmp.set_cursor(self.chat_input.cursor);
            let resp = self
                .tab_complete
                .on_autocomplete_response(&S3APacketTabComplete(matches), &mut tmp);
            match resp {
                TabCompleteResponse::ExpandedCommonPrefix { .. } => {
                    self.chat_input.text = tmp.text().to_owned();
                    self.chat_input.cursor = tmp.cursor();
                }
                TabCompleteResponse::Applied {
                    suggestion_chat_line, ..
                } => {
                    self.chat_input.text = tmp.text().to_owned();
                    self.chat_input.cursor = tmp.cursor();
                    if let Some(line) = suggestion_chat_line {
                        self.push_tab_complete_suggestion_line(&line);
                    }
                }
                TabCompleteResponse::Ignored | TabCompleteResponse::NoMatches => {}
            }
        }
    }

    pub(super) fn handle_title_packet(
        &mut self,
        action: i32,
        text_json: Option<String>,
        fade_in: i32,
        stay: i32,
        fade_out: i32,
    ) {
        match action {
            0 => {
                let txt = text_json
                    .as_deref()
                    .map(|j| spans_to_legacy_formatted(&self.parse_chat_json_localized(j)))
                    .unwrap_or_default();
                let sub = self.titles.subtitle.clone();
                self.titles.show_title(txt, sub);
            }
            1 => {
                let txt = text_json
                    .as_deref()
                    .map(|j| spans_to_legacy_formatted(&self.parse_chat_json_localized(j)))
                    .unwrap_or_default();
                self.titles.subtitle = txt;
            }
            2 => {
                // Vanilla `GuiIngame.java:885-899`: negative `-1` sentinels preserve existing timings
                if fade_in >= 0 {
                    self.titles.fade_in = fade_in;
                }
                if stay >= 0 {
                    self.titles.stay = stay;
                }
                if fade_out >= 0 {
                    self.titles.fade_out = fade_out;
                }
                if self.titles.title_ticks_left > 0 {
                    self.titles.title_ticks_left = self
                        .titles
                        .fade_in
                        .max(0)
                        .saturating_add(self.titles.stay.max(0))
                        .saturating_add(self.titles.fade_out.max(0));
                }
            }
            3 => {
                self.titles.title.clear();
                self.titles.subtitle.clear();
                self.titles.title_ticks_left = 0;
            }
            4 => {
                self.titles.title.clear();
                self.titles.subtitle.clear();
                self.titles.title_ticks_left = 0;
                self.titles.reset_title_times();
            }
            _ => {}
        }
    }

    pub(super) fn handle_player_list_header_footer_packet(&mut self, header_json: String, footer_json: String) {
        let h = spans_to_legacy_formatted(&self.parse_chat_json_localized(&header_json));
        let f = spans_to_legacy_formatted(&self.parse_chat_json_localized(&footer_json));
        self.tab_header = if h.is_empty() { None } else { Some(h) };
        self.tab_footer = if f.is_empty() { None } else { Some(f) };
    }

    pub(super) fn handle_scoreboard_objective_packet(
        &mut self,
        name: String,
        mode: i8,
        value: Option<String>,
        render_type: Option<String>,
    ) {
        let rt = render_type.as_deref().map(RenderType::from_wire);
        self.scoreboard
            .handle_s3b_objective(&name, mode as u8, value.as_deref(), rt);
    }

    pub(super) fn handle_update_score_packet(
        &mut self,
        item_name: String,
        action: i8,
        objective_name: String,
        value: i32,
    ) {
        self.scoreboard
            .handle_s3c_update_score(&item_name, action as u8, &objective_name, value);
    }

    pub(super) fn handle_display_scoreboard_packet(&mut self, position: i8, score_name: String) {
        self.scoreboard.set_display_slot(position as u8, &score_name);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_teams_packet(
        &mut self,
        name: String,
        mode: i8,
        display_name: Option<String>,
        prefix: Option<String>,
        suffix: Option<String>,
        friendly_flags: u8,
        name_tag_visibility: Option<String>,
        color: i8,
        players: Vec<String>,
    ) {
        let info = if mode == 0 || mode == 2 {
            Some(TeamInfo {
                display_name: display_name.unwrap_or_default(),
                prefix: prefix.unwrap_or_default(),
                suffix: suffix.unwrap_or_default(),
                friendly_flags,
                name_tag_visibility: name_tag_visibility
                    .as_deref()
                    .map(NameTagVisibility::from_wire)
                    .unwrap_or_default(),
                color: if color >= 0 {
                    valkyria_chat::ChatColor::from_index(color as u8)
                } else {
                    None
                },
            })
        } else {
            None
        };
        self.scoreboard.handle_s3e_team(&name, mode as u8, info, &players);
    }
}
