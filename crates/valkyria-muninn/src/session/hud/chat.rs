//! Interactive chat, tab completion, links and hover tooltips.

use crate::session::SessionScreen;
use crate::item_icons::to_slot_item_with_advanced;
use crate::session::GameSession;
use crate::session::f3_snbt::{
    format_chat_show_achievement_tooltip, format_chat_show_entity_tooltip, format_chat_show_item_tooltip,
    parse_show_item_snbt,
};
use valkyria_chat::interactive_chat::{
    BlockPos as ChatBlockPos, ChatInputState as TabChatInput, ResolvedChatClick, TabCompleteAction,
    hit_test_visible_chat,
};
use valkyria_chat::parse_chat_json_with_context;
use valkyria_core::BlockPos;
use valkyria_protocol::ClientPacket;
use valkyria_ui::extra_menus::{ConfirmLinkAction, ConfirmLinkState, confirm_link_click_at};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches, mouse_to_gui};
use valkyria_world::BlockHit;

impl GameSession {
    pub fn handle_confirm_link_click(&mut self, resolution: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) {
        let Some(act) = confirm_link_click_at(resolution, mouse_x_px, mouse_y_px) else {
            return;
        };
        self.audio.play_ui_click();
        if let Some(st) = self.confirm_link_screen.take() {
            match act {
                ConfirmLinkAction::Open => {
                    // Strict URL scheme & control-char sanitization (prevents OS command injection via cmd.exe!)
                    let safe_url = (st.url.starts_with("http://") || st.url.starts_with("https://"))
                        && !st.url.chars().any(|c| {
                            c.is_control() || matches!(c, '"' | '\'' | '&' | '|' | ';' | '<' | '>' | '`' | '^')
                        });
                    if safe_url {
                        log::info!("User confirmed opening chat link: {}", st.url);
                        #[cfg(windows)]
                        {
                            let _ = std::process::Command::new("explorer.exe").arg(&st.url).spawn();
                        }
                    } else {
                        log::warn!("Blocked unsafe chat URL: {}", st.url);
                    }
                }
                ConfirmLinkAction::Copy => {
                    self.pending_set_clipboard = Some(st.url);
                }
                ConfirmLinkAction::Cancel => {}
            }
        }
    }

    pub fn handle_chat_click(&mut self, resolution: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32, shift_held: bool) {
        let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(resolution, mouse_x_px, mouse_y_px) else {
            return;
        };
        let chat_h_px = valkyria_ui::vanilla_hud::calculate_chatbox_height(self.chat_height_focused);
        let max_chat_lines = (chat_h_px / (9 + self.tuning.chat_gap as i32)).max(1) as usize;
        let visible = self.chat.visible_messages(self.tick_count, true, max_chat_lines);
        let msg_refs: Vec<&valkyria_chat::ChatMessage> = visible.iter().map(|v| v.message).collect();
        // Exact vanilla `GuiIngame.java:262` (`sh - 48`) + `GuiNewChat.java:43` (`+ 20`) = `sh - 28`,
        // using live `chat_scale` & `chat_width` (`GuiNewChat.getChatComponent`)!
        let chat_bottom = (resolution.scaled_height as f32) - 28.0;
        let scale = self.chat_scale.clamp(0.05, 1.0);
        let raw_w = valkyria_ui::vanilla_hud::calculate_chatbox_width(self.chat_width) as f32;
        let scaled_mx = 2.0 + ((mouse_gui_x as f32) - 2.0) / scale;
        let scaled_my = chat_bottom - (chat_bottom - (mouse_gui_y as f32)) / scale;
        if let Some(hit) = hit_test_visible_chat(
            &msg_refs,
            2.0,
            chat_bottom,
            9.0 + self.tuning.chat_gap as f32,
            raw_w / scale,
            scaled_mx,
            scaled_my,
        ) {
            // Exact vanilla `GuiScreen.handleComponentClick` (`GuiScreen.java:259-263`):
            // Shift-click inserts `insertion` text at cursor without executing clickEvent.
            if shift_held {
                if let Some(ins) = hit.insertion {
                    self.chat_input.insert_str(&ins);
                }
                return;
            }
            if let Some(click) = hit.click {
                match click {
                    ResolvedChatClick::OpenUrl(url) => {
                        if self.chat_links {
                            let lower = url.to_ascii_lowercase();
                            let safe_url = valkyria_chat::interactive_chat::validate_chat_url(&url).is_ok()
                                && (lower.starts_with("http://") || lower.starts_with("https://"))
                                && !url.chars().any(|c| {
                                    c.is_control() || matches!(c, '"' | '\'' | '&' | '|' | ';' | '<' | '>' | '`' | '^')
                                });
                            if !safe_url {
                                log::warn!("Blocked unsafe chat URL: {}", url);
                            } else if self.chat_links_prompt {
                                self.confirm_link_screen = Some(ConfirmLinkState::new(url));
                            } else {
                                log::info!("Opening chat link: {}", url);
                                #[cfg(windows)]
                                {
                                    let _ = std::process::Command::new("explorer.exe").arg(&url).spawn();
                                }
                            }
                        }
                    }
                    ResolvedChatClick::OpenFile(path) => {
                        // Exact vanilla `GuiScreen.handleComponentClick` (`GuiScreen.java:402-406`):
                        // `ClickEvent::OpenFile` is NEVER constructed from network JSON (only trusted
                        // local code such as F2 screenshot saving); verify the file exists before opening.
                        let p = std::path::Path::new(&path);
                        if p.is_file() {
                            log::info!("Opening local file from chat: {}", path);
                            #[cfg(windows)]
                            {
                                let _ = std::process::Command::new("explorer.exe").arg(p).spawn();
                            }
                        } else {
                            log::warn!("Ignored missing local chat file target: {}", path);
                        }
                    }
                    ResolvedChatClick::RunCommand(cmd) => {
                        let _ = self.client.send(ClientPacket::ChatMessage(cmd));
                    }
                    ResolvedChatClick::SuggestCommand(cmd) => {
                        self.chat_input.open_with(&cmd);
                    }
                    ResolvedChatClick::ChangePage(_) => {}
                }
            }
        }
    }

    /// Parses a 1.8.9 JSON chat component using the active `.lang` translation table
    /// (`StringTranslate`) and the client's live synced [`Scoreboard`] (`ChatComponentScore`).
    pub(crate) fn parse_chat_json_localized(&self, json: &str) -> Vec<valkyria_chat::StyledSpan> {
        valkyria_ui::i18n_bridge::with_ui_translations(|map| {
            let lookup = |key: &str| map.get(key).map(String::as_str);
            parse_chat_json_with_context(json, Some(&lookup), Some(&self.scoreboard))
        })
    }
    /// Pushes a JSON chat component into `self.chat` with exact vanilla 1.8.9 `GuiNewChat.setChatLine`
    /// wrap width (`floor(chatWidth / chatScale)`, `GuiNewChat.java:117`) and open-chat scroll pinning
    /// (`GuiNewChat.java:122-125`).
    pub(crate) fn push_chat_json_vanilla(&mut self, json: &str) {
        let raw_w = valkyria_ui::vanilla_hud::calculate_chatbox_width(self.chat_width) as f32;
        let wrap_w = (raw_w / self.chat_scale.clamp(0.05, 1.0)).floor() as u32;
        let chat_open = matches!(self.screen, SessionScreen::ChatInput) || self.sleeping;
        let chat_h = valkyria_ui::vanilla_hud::calculate_chatbox_height(if chat_open {
            self.chat_height_focused
        } else {
            self.chat_height_unfocused
        });
        let visible_lines = (chat_h / (9 + self.tuning.chat_gap as i32)).max(1) as usize;
        let mut spans = valkyria_ui::i18n_bridge::with_ui_translations(|map| {
            let lookup = |key: &str| map.get(key).map(String::as_str);
            valkyria_chat::interactive_chat::parse_interactive_chat_json_with_context(
                json,
                Some(&lookup),
                Some(&self.scoreboard),
            )
        });
        let id = self.extras.decorate(json, &mut spans);
        self.chat
            .push_wrapped_interactive_spans(&spans, self.tick_count, wrap_w.max(40), id, chat_open, visible_lines);
    }

    /// Exact vanilla 1.8.9 `ScreenShotHelper.saveScreenshot` (`ScreenShotHelper.java:81-84`):
    /// constructs the clickable underlined filename with a trusted in-memory `ClickEvent::OpenFile`
    /// directly without serializing through untrusted network JSON (which strictly forbids `"open_file"`).
    pub(crate) fn push_screenshot_success_chat(&mut self, file_name: &str, abs_path: &str) {
        let raw_w = valkyria_ui::vanilla_hud::calculate_chatbox_width(self.chat_width) as f32;
        let wrap_w = (raw_w / self.chat_scale.clamp(0.05, 1.0)).floor() as u32;
        let chat_open = matches!(self.screen, SessionScreen::ChatInput) || self.sleeping;
        let chat_h = valkyria_ui::vanilla_hud::calculate_chatbox_height(if chat_open {
            self.chat_height_focused
        } else {
            self.chat_height_unfocused
        });
        let visible_lines = (chat_h / (9 + self.tuning.chat_gap as i32)).max(1) as usize;
        let fmt = valkyria_ui::i18n_bridge::with_ui_translations(|map| {
            map.get("screenshot.success")
                .cloned()
                .unwrap_or_else(|| "Saved screenshot as %s".to_owned())
        });
        let mut link_style = valkyria_chat::interactive_chat::SpanStyle::plain();
        link_style.underlined = true;
        let link_span = valkyria_chat::interactive_chat::ChatSpan::styled(file_name, link_style).with_click(
            valkyria_chat::interactive_chat::ClickEvent::OpenFile(abs_path.to_owned()),
        );
        let mut spans = Vec::new();
        if let Some((prefix, suffix)) = fmt.split_once("%1$s").or_else(|| fmt.split_once("%s")) {
            if !prefix.is_empty() {
                spans.push(valkyria_chat::interactive_chat::ChatSpan::plain(prefix));
            }
            spans.push(link_span);
            if !suffix.is_empty() {
                spans.push(valkyria_chat::interactive_chat::ChatSpan::plain(suffix));
            }
        } else {
            spans.push(valkyria_chat::interactive_chat::ChatSpan::plain(format!("{fmt} ")));
            spans.push(link_span);
        }
        self.chat
            .push_wrapped_interactive_spans(&spans, self.tick_count, wrap_w.max(40), 0, chat_open, visible_lines);
    }

    pub(in crate::session) fn push_tab_complete_suggestion_line(
        &mut self,
        line: &valkyria_chat::interactive_chat::SuggestionChatLine,
    ) {
        // Exact vanilla `GuiChat.java:164`: `printChatMessageWithOptionalDeletion(..., 1)`
        // deletes any previous tab-complete suggestion line (ID `1`) before inserting the new one.
        let raw_w = valkyria_ui::vanilla_hud::calculate_chatbox_width(self.chat_width) as f32;
        let wrap_w = (raw_w / self.chat_scale.clamp(0.05, 1.0)).floor() as u32;
        let chat_h = valkyria_ui::vanilla_hud::calculate_chatbox_height(self.chat_height_focused);
        let max_lines = (chat_h / (9 + self.tuning.chat_gap as i32)).max(1) as usize;
        let line_id = if line.line_id != 0 { line.line_id } else { 1 };
        let spans = vec![valkyria_chat::StyledSpan::plain(line.text.clone())];
        self.chat
            .push_wrapped_spans(&spans, self.tick_count, wrap_w.max(40), line_id, true, max_lines);
    }

    pub fn handle_chat_tab_complete(&mut self, block_hit: Option<&BlockHit>) {
        let mut tmp = TabChatInput::with_text(&self.chat_input.text);
        tmp.set_cursor(self.chat_input.cursor);
        let target = block_hit.map(|h| ChatBlockPos::new(h.pos.x, h.pos.y, h.pos.z));
        match self.tab_complete.autocomplete_player_names(&mut tmp, target) {
            TabCompleteAction::SendPacket(pkt) => {
                let _ = self.client.send(ClientPacket::TabComplete {
                    text: pkt.text,
                    looked_at_block: pkt.target_block.map(|b| BlockPos::new(b.x, b.y, b.z)),
                });
            }
            TabCompleteAction::Cycled {
                suggestion_chat_line, ..
            } => {
                self.chat_input.text = tmp.text().to_owned();
                self.chat_input.cursor = tmp.cursor();
                if let Some(line) = suggestion_chat_line {
                    self.push_tab_complete_suggestion_line(&line);
                }
            }
            TabCompleteAction::None => {}
        }
    }

    pub(in crate::session) fn push_chat_hover_tooltip(
        &self,
        batches: &mut ScreenDrawBatches,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) {
        if let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(resolution, mouse_x_px, mouse_y_px) {
            let chat_h_px = valkyria_ui::vanilla_hud::calculate_chatbox_height(self.chat_height_focused);
            let max_chat_lines = (chat_h_px / (9 + self.tuning.chat_gap as i32)).max(1) as usize;
            let visible = self.chat.visible_messages(self.tick_count, true, max_chat_lines);
            let msg_refs: Vec<&valkyria_chat::ChatMessage> = visible.iter().map(|v| v.message).collect();
            let chat_bottom = (resolution.scaled_height as f32) - 28.0;
            let scale = self.chat_scale.clamp(0.05, 1.0);
            let raw_w = valkyria_ui::vanilla_hud::calculate_chatbox_width(self.chat_width) as f32;
            let scaled_mx = 2.0 + ((mouse_gui_x as f32) - 2.0) / scale;
            let scaled_my = chat_bottom - (chat_bottom - (mouse_gui_y as f32)) / scale;
            if let Some(hit) = hit_test_visible_chat(
                &msg_refs,
                2.0,
                chat_bottom,
                9.0 + self.tuning.chat_gap as f32,
                raw_w / scale,
                scaled_mx,
                scaled_my,
            ) && let Some(hover) = hit.hover
            {
                let lines: Vec<String> = match hover {
                    valkyria_chat::interactive_chat::ResolvedChatHover::ShowText(l) => l,
                    valkyria_chat::interactive_chat::ResolvedChatHover::ShowItem(snbt) => {
                        if let Some(stack) = parse_show_item_snbt(&snbt) {
                            let slot = to_slot_item_with_advanced(
                                &stack,
                                &self.block_atlas,
                                &self.item_atlas,
                                Some(&self.block_icon_atlas),
                                self.advanced_tooltips,
                            );
                            if slot.display_name.is_empty() {
                                format_chat_show_item_tooltip(&snbt, self.advanced_tooltips)
                            } else {
                                let mut out = Vec::with_capacity(1 + slot.lore.len());
                                out.push(slot.display_name);
                                out.extend(slot.lore);
                                out
                            }
                        } else {
                            vec!["§cInvalid Item!".to_owned()]
                        }
                    }
                    valkyria_chat::interactive_chat::ResolvedChatHover::ShowAchievement(id) => {
                        format_chat_show_achievement_tooltip(&id)
                    }
                    valkyria_chat::interactive_chat::ResolvedChatHover::ShowEntity(snbt) => {
                        format_chat_show_entity_tooltip(&snbt)
                    }
                };
                if !lines.is_empty() {
                    valkyria_ui::screens::push_vanilla_tooltip(batches, resolution, &lines, mouse_gui_x, mouse_gui_y);
                }
            }
        }
    }
}
