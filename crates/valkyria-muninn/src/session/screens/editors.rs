//! Command block, book and sign editors.

use crate::session::GameSession;
use valkyria_core::BlockPos;
use valkyria_protocol::{ClientPacket, c17_book_edit, c17_command_block};
use valkyria_ui::ScaledResolution;
use valkyria_ui::book_and_tooltips::{BookAction, BookJsonClick, BookKey, book_click_action_at, book_click_at};
use valkyria_ui::debug_and_widgets::TextFieldKey;
use valkyria_ui::extra_containers_ui::{CommandBlockAction, command_block_click_at};
use valkyria_ui::extra_menus::ConfirmLinkState;
use valkyria_ui::nametags_and_signs::{SignEditorAction, SignEditorKey};

impl GameSession {
    pub fn handle_command_block_input(
        &mut self,
        resolution: ScaledResolution,
        typed_chars: &[char],
        backspace: bool,
        enter: bool,
        left_click: bool,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) {
        let mut send_cmd: Option<(BlockPos, String, bool)> = None;
        let mut close = false;
        if let Some((pos, cb)) = &mut self.command_block_screen {
            for &ch in typed_chars {
                if !ch.is_control() {
                    cb.command_field.handle_char(ch);
                }
            }
            if backspace {
                cb.command_field.handle_key(TextFieldKey::Backspace, false, false);
            }
            let act = if enter && cb.is_done_enabled() {
                Some(CommandBlockAction::Done)
            } else if left_click {
                command_block_click_at(resolution, cb, mouse_x_px, mouse_y_px)
            } else {
                None
            };
            if let Some(a) = act {
                self.audio.play_ui_click();
                match a {
                    CommandBlockAction::Done => {
                        send_cmd = Some((*pos, cb.command_field.text().to_owned(), cb.track_output));
                        close = true;
                    }
                    CommandBlockAction::Cancel => {
                        close = true;
                    }
                    other => {
                        cb.apply(other);
                    }
                }
            }
        }
        if let Some((pos, cmd, track_output)) = send_cmd {
            let _ = self
                .client
                .send(c17_command_block(pos.x, pos.y, pos.z, &cmd, track_output));
        }
        if close {
            self.command_block_screen = None;
        }
    }

    pub fn handle_book_input(
        &mut self,
        resolution: ScaledResolution,
        typed_chars: &[char],
        backspace: bool,
        enter: bool,
        left_click: bool,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) {
        let mut action: Option<BookAction> = None;
        let mut json_click: Option<BookJsonClick> = None;
        if let Some(book) = &mut self.book_screen {
            for &ch in typed_chars {
                book.handle_key(BookKey::Char(ch));
            }
            if backspace {
                book.handle_key(BookKey::Backspace);
            }
            if enter {
                if let Some(act) = book.handle_key(BookKey::Enter) {
                    action = Some(act);
                }
            }
            if left_click && action.is_none() {
                // Exact vanilla `GuiScreenBook.mouseClicked` (`GuiScreenBook.java:365-374`):
                // JSON text component `clickEvent` (`change_page` / `open_url` / `run_command`)
                // takes priority over page/Done buttons.
                json_click = book_click_action_at(resolution, book, mouse_x_px, mouse_y_px);
                if json_click.is_none() {
                    action = book_click_at(resolution, book, mouse_x_px, mouse_y_px);
                }
            }
        }
        if let Some(click) = json_click {
            match click {
                BookJsonClick::ChangePage(_) => {
                    // `book_click_action_at` already jumped `book.curr_page` cleanly!
                }
                BookJsonClick::OpenUrl(url) => {
                    let lower = url.to_ascii_lowercase();
                    let safe_url = valkyria_chat::interactive_chat::validate_chat_url(&url).is_ok()
                        && (lower.starts_with("http://") || lower.starts_with("https://"))
                        && !url.chars().any(|c| {
                            c.is_control() || matches!(c, '"' | '\'' | '&' | '|' | ';' | '<' | '>' | '`' | '^')
                        });
                    if safe_url {
                        self.confirm_link_screen = Some(ConfirmLinkState::new(url));
                    } else {
                        log::warn!("Blocked unsafe written book URL: {}", url);
                    }
                }
                BookJsonClick::RunCommand(cmd) => {
                    // Exact vanilla `GuiScreenBook.java:397-399`: dispatch command/chat and close book!
                    let _ = self.client.send(ClientPacket::ChatMessage(cmd));
                    self.book_screen = None;
                }
            }
            return;
        }
        if let Some(act) = action {
            self.audio.play_ui_click();
            match act {
                BookAction::Cancel => {
                    self.book_screen = None;
                }
                BookAction::SaveEdit(pages) => {
                    let hb = 36 + (self.inventory.selected_hotbar.min(8) as usize);
                    if let Some(Some(st)) = self.inventory.slots.get_mut(hb) {
                        let mut root = st.nbt.clone().unwrap_or_default();
                        let list = pages.iter().map(|p| valkyria_nbt::NbtTag::String(p.clone())).collect();
                        root.insert("pages", valkyria_nbt::NbtTag::List(list));
                        st.nbt = Some(root);
                        let _ = self.client.send(c17_book_edit(st, false));
                    }
                    log::info!("Saved Book & Quill ({} pages)", pages.len());
                    self.book_screen = None;
                }
                BookAction::SignBook { title, pages } => {
                    let hb = 36 + (self.inventory.selected_hotbar.min(8) as usize);
                    if let Some(Some(st)) = self.inventory.slots.get_mut(hb) {
                        let mut root = st.nbt.clone().unwrap_or_default();
                        // Exact vanilla `GuiScreenBook.java:145-156`: JSON-wrap every page & switch item_id to 387 BEFORE sending MC|BSign!
                        let list = pages
                            .iter()
                            .map(|p| {
                                let mut escaped = String::with_capacity(p.len() + 16);
                                escaped.push_str("{\"text\":\"");
                                for ch in p.chars() {
                                    match ch {
                                        '\\' => escaped.push_str("\\\\"),
                                        '"' => escaped.push_str("\\\""),
                                        '\n' => escaped.push_str("\\n"),
                                        '\r' => escaped.push_str("\\r"),
                                        '\t' => escaped.push_str("\\t"),
                                        c if (c as u32) < 0x20 => {}
                                        c => escaped.push(c),
                                    }
                                }
                                escaped.push_str("\"}");
                                valkyria_nbt::NbtTag::String(escaped)
                            })
                            .collect();
                        root.insert("pages", valkyria_nbt::NbtTag::List(list));
                        root.insert("title", valkyria_nbt::NbtTag::String(title.clone()));
                        root.insert("author", valkyria_nbt::NbtTag::String(self.username.clone()));
                        st.nbt = Some(root);
                        st.item_id = 387;
                        let _ = self.client.send(c17_book_edit(st, true));
                    }
                    log::info!("Signed book '{}' ({} pages)", title, pages.len());
                    self.book_screen = None;
                }
                BookAction::PageChanged(_) => {}
            }
        }
    }

    pub fn send_sign_update(&mut self, block_pos: [i32; 3], lines: [String; 4]) {
        let lines_json =
            std::array::from_fn(|i| format!("\"{}\"", lines[i].replace('\\', "\\\\").replace('"', "\\\"")));
        let _ = self.client.send(ClientPacket::UpdateSign {
            pos: BlockPos::new(block_pos[0], block_pos[1], block_pos[2]),
            lines_json,
        });
    }

    pub fn handle_sign_editor_input(
        &mut self,
        resolution: ScaledResolution,
        typed_chars: &[char],
        backspace: bool,
        enter: bool,
        up: bool,
        down: bool,
        left_click: bool,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) {
        let mut finish_lines: Option<([i32; 3], [String; 4])> = None;
        if let Some(sign) = &mut self.sign_editor {
            for &ch in typed_chars {
                sign.handle_char(ch);
            }
            if backspace {
                let _ = sign.handle_key(SignEditorKey::Backspace);
            }
            if up {
                let _ = sign.handle_key(SignEditorKey::Up);
            }
            if down {
                let _ = sign.handle_key(SignEditorKey::Down);
            }
            if enter {
                let _ = sign.handle_key(SignEditorKey::Enter);
            }
            if left_click && let Some(SignEditorAction::Done(lines)) = sign.handle_click(resolution, mouse_x_px, mouse_y_px) {
                finish_lines = Some((sign.block_pos, lines));
            }
        }
        if let Some((pos, lines)) = finish_lines {
            self.audio.play_ui_click();
            self.sign_editor = None;
            self.send_sign_update(pos, lines);
        }
    }
}
