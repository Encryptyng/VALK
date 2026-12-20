//! Exact vanilla Minecraft 1.8.9 interactive chat, tab-completion, hit-testing,
//! and click/hover event resolution.
//!
//! Directly mirrors the decompiled vanilla 1.8.9 client classes:
//! - `net.minecraft.client.gui.GuiChat` (`autocompletePlayerNames`, `sendAutocompleteRequest`,
//!   `onAutocompleteResponse`, `keyTyped`)
//! - `net.minecraft.client.gui.GuiTextField` (`func_146197_a`, `deleteFromCursor`, `writeText`)
//! - `net.minecraft.client.gui.GuiNewChat` (`getChatComponent`, `setChatLine`, `scroll`)
//! - `net.minecraft.client.gui.GuiUtilRenderComponents` (`splitText`)
//! - `net.minecraft.client.gui.GuiScreen` (`handleComponentClick`, `handleComponentHover`,
//!   `drawHoveringText`)
//! - `net.minecraft.util.ChatStyle`, `net.minecraft.event.ClickEvent`,
//!   `net.minecraft.event.HoverEvent`, and `net.minecraft.util.IChatComponent.Serializer`

use std::collections::{BTreeMap, VecDeque};

// =============================================================================
// Constants (Exact Vanilla 1.8.9 Values)
// =============================================================================

/// Chat line ID used by `GuiChat.autocompletePlayerNames` when printing multi-match
/// tab-completion lists (`printChatMessageWithOptionalDeletion(..., 1)`), so repeated
/// Tab presses replace the previous suggestion line instead of spamming chat.
pub const AUTOCOMPLETE_CHAT_LINE_ID: i32 = 1;

/// Maximum chat input length in characters (`GuiChat.initGui`: `inputField.setMaxStringLength(100)`).
pub const CHAT_INPUT_MAX_LEN: usize = 100;

/// Vanilla 1.8.9 `FontRenderer.FONT_HEIGHT` in GUI pixels.
pub const INTERACTIVE_FONT_HEIGHT: i32 = 9;

/// Horizontal pixel offset in `GuiNewChat.getChatComponent` (`mouseX / scaleFactor - 3`).
pub const CHAT_HIT_X_OFFSET_GUI: i32 = 3;

/// Vertical bottom-up pixel offset in `GuiNewChat.getChatComponent` (`mouseY / scaleFactor - 27`).
pub const CHAT_HIT_Y_OFFSET_GUI: i32 = 27;

/// Maximum pixel wrap width for achievement descriptions in `GuiScreen.handleComponentHover`
/// (`fontRendererObj.listFormattedStringToWidth(desc, 150)`).
pub const ACHIEVEMENT_TOOLTIP_WRAP_WIDTH: u32 = 150;

/// Legacy Minecraft formatting prefix (`§`, U+00A7).
pub const LEGACY_SECTION_SIGN: char = '\u{00A7}';

/// Exact vanilla 1.8.9 `FontRenderer.getCharWidth(char)` widths for printable ASCII `0x20..=0x7E`,
/// derived from `assets/minecraft/textures/font/ascii.png`.
const VANILLA_ASCII_WIDTHS: [u8; 95] = [
    4, 2, 5, 6, 6, 6, 6, 3, 5, 5, 5, 6, 2, 6, 2, 6, // ' ' .. '/'
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 2, 2, 5, 6, 5, 6, // '0' .. '?'
    7, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6, // '@' .. 'O'
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 4, 6, 6, // 'P' .. '_'
    3, 6, 6, 6, 6, 6, 5, 6, 6, 2, 6, 5, 3, 6, 6, 6, // '`' .. 'o'
    6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6, 5, 2, 5, 7, // 'p' .. '~'
];

/// Returns the exact vanilla 1.8.9 `ascii.png` advance width of `c` in GUI pixels,
/// adding `+1` px when `bold` is `true` and `base > 0` (matching `FontRenderer.getStringWidth`).
pub fn ascii_char_width(c: char, bold: bool) -> u32 {
    let base = match c {
        LEGACY_SECTION_SIGN | '\n' | '\r' => 0,
        ' '..='~' => VANILLA_ASCII_WIDTHS[(c as usize) - 0x20] as u32,
        _ => 6,
    };
    if bold && base > 0 { base + 1 } else { base }
}

/// Measures the pixel width of `text` rendered with constant `bold` flag using vanilla `ascii.png` widths.
pub fn measure_str_width(text: &str, bold: bool) -> u32 {
    text.chars().map(|c| ascii_char_width(c, bold)).sum()
}

/// Measures the pixel width of a [`ChatSpan`] using vanilla `ascii.png` character widths.
pub fn measure_span_width(span: &ChatSpan) -> u32 {
    measure_str_width(&span.text, span.style.bold)
}

/// Returns `true` if `c` is allowed in vanilla 1.8.9 chat input (`ChatAllowedCharacters.isAllowedCharacter`).
pub const fn is_allowed_chat_char(c: char) -> bool {
    c != LEGACY_SECTION_SIGN && c >= ' ' && c != '\x7F'
}

/// Filters out disallowed characters from `input` (`ChatAllowedCharacters.filterAllowedCharacters`).
pub fn filter_allowed_chat_chars(input: &str) -> String {
    input.chars().filter(|&c| is_allowed_chat_char(c)).collect()
}

// =============================================================================
// 1. Tab-Complete Controller (GuiChat.java 1-to-1)
// =============================================================================

pub use valkyria_core::BlockPos;

/// Clientbound tab-complete request matching `net.minecraft.network.play.client.C14PacketTabComplete` (`0x14`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct C14PacketTabComplete {
    /// Text prefix from index `0` up to the chat input cursor position.
    pub text: String,
    /// Block position currently under the player's crosshair, if `MovingObjectType.BLOCK`.
    pub target_block: Option<BlockPos>,
}

/// Serverbound tab-complete response matching `net.minecraft.network.play.server.S3APacketTabComplete` (`0x3A`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3APacketTabComplete(pub Vec<String>);

/// Suggestion list line emitted to `GuiNewChat` when multiple tab-complete candidates exist.
///
/// Mirrors `GuiNewChat.printChatMessageWithOptionalDeletion(new ChatComponentText(joined), 1)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionChatLine {
    /// Comma-separated candidate names (`"Alice, Bob, Charlie"`).
    pub text: String,
    /// Vanilla deletion/replacement ID (`1`, [`AUTOCOMPLETE_CHAT_LINE_ID`]).
    pub line_id: i32,
}

/// Result of pressing `Tab` in [`TabCompleteController::autocomplete_player_names`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabCompleteAction {
    /// Nothing to request (e.g., cursor is at index 0 / prefix is empty).
    None,
    /// Send this `C14PacketTabComplete` to the server and wait for `S3APacketTabComplete`.
    SendPacket(C14PacketTabComplete),
    /// Cycled locally to the next cached candidate without sending a new packet.
    Cycled {
        inserted: String,
        suggestion_chat_line: Option<SuggestionChatLine>,
    },
}

/// Result of handling an incoming `S3APacketTabComplete` in
/// [`TabCompleteController::on_autocomplete_response`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabCompleteResponse {
    /// Ignored because `waiting_on_autocomplete` was `false` (e.g., user typed since pressing Tab).
    Ignored,
    /// Server returned no non-empty candidates.
    NoMatches,
    /// Server candidates shared a longer common prefix than the current partial word;
    /// expanded the word to that common prefix (exact `GuiChat.onAutocompleteResponse` behavior).
    ExpandedCommonPrefix { inserted: String },
    /// Applied the first match and entered cycling mode; includes comma-separated suggestion line
    /// when `matches.len() > 1`.
    Applied {
        inserted: String,
        suggestion_chat_line: Option<SuggestionChatLine>,
    },
}

/// UTF-8-safe chat text input buffer mirroring `GuiTextField` inside `GuiChat` (`max_length = 100`).
///
/// Cursor positions are stored as Unicode scalar (`char`) indices, matching Java `String` offsets
/// for BMP text while remaining panic-free on arbitrary UTF-8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatInputState {
    text: String,
    cursor: usize,
    max_length: usize,
}

impl Default for ChatInputState {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatInputState {
    /// Creates an empty chat input buffer with vanilla 1.8.9 `max_length = 100`.
    pub fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            max_length: CHAT_INPUT_MAX_LEN,
        }
    }

    /// Creates a chat input buffer initialized with `initial` text and cursor at the end.
    pub fn with_text(initial: &str) -> Self {
        let mut state = Self::new();
        state.set_text(initial);
        state
    }

    /// Current text content.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Current cursor position as a `char` index (`0..=self.char_len()`).
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Number of Unicode characters currently in the input field.
    pub fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    /// Maximum allowed character length (default `100`).
    pub fn max_length(&self) -> usize {
        self.max_length
    }

    /// Sets the maximum allowed character length, truncating existing text if needed.
    pub fn set_max_length(&mut self, max_length: usize) {
        self.max_length = max_length;
        if self.char_len() > max_length {
            let cut = char_to_byte_index(&self.text, max_length);
            self.text.truncate(cut);
            self.cursor = self.cursor.min(max_length);
        }
    }

    /// Replaces the entire input text and moves the cursor to the end (`GuiTextField.setText`).
    pub fn set_text(&mut self, value: &str) {
        let truncated: String = value.chars().take(self.max_length).collect();
        self.cursor = truncated.chars().count();
        self.text = truncated;
    }

    /// Sets cursor position clamped to `0..=self.char_len()`.
    pub fn set_cursor(&mut self, pos: usize) {
        self.cursor = pos.min(self.char_len());
    }

    /// Returns the text slice from index `0` up to the cursor (`text.substring(0, cursorPosition)`).
    pub fn prefix_before_cursor(&self) -> &str {
        let byte_end = char_to_byte_index(&self.text, self.cursor);
        &self.text[..byte_end]
    }

    /// Exact mirror of `GuiTextField.func_146197_a(-1, cursorPosition, false)`.
    ///
    /// Walks backward from `cursor` while the preceding character is not `' '`.
    /// Note that because `skip_spaces = false`, if the cursor sits immediately after a space
    /// (e.g. `"/tp |"`), this returns `cursor` itself so the trailing space is preserved.
    pub fn word_start_before_cursor(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut pos = self.cursor.min(chars.len());
        while pos > 0 && chars[pos - 1] != ' ' {
            pos -= 1;
        }
        pos
    }

    /// Returns the substring from `word_start_before_cursor()` to the end of the text,
    /// mirroring `GuiChat.onAutocompleteResponse`:
    /// `inputField.getText().substring(inputField.func_146197_a(-1, cursorPos, false))`.
    pub fn suffix_from_word_start(&self) -> &str {
        let start = char_to_byte_index(&self.text, self.word_start_before_cursor());
        &self.text[start..]
    }

    /// Deletes the characters in `[word_start_before_cursor()..cursor]` and places the cursor
    /// at `word_start`, matching `inputField.deleteFromCursor(wordStart - cursorPosition)`.
    pub fn delete_word_before_cursor(&mut self) {
        let word_start = self.word_start_before_cursor();
        if word_start < self.cursor {
            let start_b = char_to_byte_index(&self.text, word_start);
            let end_b = char_to_byte_index(&self.text, self.cursor);
            self.text.replace_range(start_b..end_b, "");
            self.cursor = word_start;
        }
    }

    /// Inserts `value` at the cursor after filtering through `ChatAllowedCharacters` and enforcing
    /// `max_length`, advancing the cursor by the number of characters written (`GuiTextField.writeText`).
    /// Returns the actual substring inserted.
    pub fn write_text(&mut self, value: &str) -> String {
        let filtered = filter_allowed_chat_chars(value);
        let remaining = self.max_length.saturating_sub(self.char_len());
        let to_insert: String = filtered.chars().take(remaining).collect();
        let inserted_chars = to_insert.chars().count();
        let cursor_b = char_to_byte_index(&self.text, self.cursor);
        self.text.insert_str(cursor_b, &to_insert);
        self.cursor += inserted_chars;
        to_insert
    }

    /// Types a single allowed character at the cursor. Returns `true` if inserted.
    pub fn type_char(&mut self, c: char) -> bool {
        if !is_allowed_chat_char(c) || self.char_len() >= self.max_length {
            return false;
        }
        let cursor_b = char_to_byte_index(&self.text, self.cursor);
        self.text.insert(cursor_b, c);
        self.cursor += 1;
        true
    }

    /// Deletes one character immediately before the cursor (Backspace). Returns `true` if deleted.
    pub fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let start_b = char_to_byte_index(&self.text, self.cursor - 1);
        let end_b = char_to_byte_index(&self.text, self.cursor);
        self.text.replace_range(start_b..end_b, "");
        self.cursor -= 1;
        true
    }
}

fn char_to_byte_index(s: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    s.char_indices()
        .nth(char_idx)
        .map(|(byte_idx, _)| byte_idx)
        .unwrap_or(s.len())
}

/// Computes the longest common prefix across `items`, matching Apache Commons Lang 3
/// `StringUtils.getCommonPrefix(String[])` used by `GuiChat.onAutocompleteResponse`.
pub fn longest_common_prefix(items: &[String]) -> String {
    let Some((first, rest)) = items.split_first() else {
        return String::new();
    };
    if rest.is_empty() {
        return first.clone();
    }

    let first_chars: Vec<char> = first.chars().collect();
    let mut prefix_len = first_chars.len();

    for item in rest {
        let mut matched = 0usize;
        for (a, b) in first_chars.iter().take(prefix_len).zip(item.chars()) {
            if *a == b {
                matched += 1;
            } else {
                break;
            }
        }
        prefix_len = matched;
        if prefix_len == 0 {
            return String::new();
        }
    }

    first_chars.into_iter().take(prefix_len).collect()
}

/// Exact 1-to-1 vanilla 1.8.9 `GuiChat` tab-completion state machine.
///
/// Mirrors:
/// - `GuiChat.keyTyped` (clearing `waitingOnAutocomplete` on every keypress, clearing
///   `playerNamesFound` on non-Tab keypresses)
/// - `GuiChat.autocompletePlayerNames` (requesting `C14PacketTabComplete`, cycling candidates,
///   emitting comma-separated suggestion line with `line_id = 1`)
/// - `GuiChat.sendAutocompleteRequest` (sending `C14PacketTabComplete { text, target_block }`
///   only when prefix length >= 1)
/// - `GuiChat.onAutocompleteResponse` (common-prefix expansion vs. immediate cycle entry)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabCompleteController {
    player_names_found: bool,
    waiting_on_autocomplete: bool,
    autocomplete_index: usize,
    found_player_names: Vec<String>,
}

impl TabCompleteController {
    /// Creates a fresh idle `TabCompleteController`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` if a `C14PacketTabComplete` is currently in flight waiting for `S3A`.
    pub fn is_waiting(&self) -> bool {
        self.waiting_on_autocomplete
    }

    /// Returns `true` if the controller currently has active cached candidates to cycle on Tab.
    pub fn has_matches(&self) -> bool {
        self.player_names_found
    }

    /// Currently cached tab-completion candidates.
    pub fn matches(&self) -> &[String] {
        &self.found_player_names
    }

    /// Index of the next candidate that will be inserted on the next Tab press.
    pub fn autocomplete_index(&self) -> usize {
        self.autocomplete_index
    }

    /// Resets tab-complete state cleanly when the user types any non-Tab character or key.
    ///
    /// Mirrors `GuiChat.keyTyped` when `keyCode != 15`:
    /// `this.waitingOnAutocomplete = false; this.playerNamesFound = false;`
    pub fn on_non_tab_key(&mut self) {
        self.waiting_on_autocomplete = false;
        self.player_names_found = false;
        self.autocomplete_index = 0;
        self.found_player_names.clear();
    }

    /// Alias for [`Self::on_non_tab_key`] for clarity when resetting on screen close or edit.
    pub fn reset(&mut self) {
        self.on_non_tab_key();
    }

    /// Convenience helper mirroring `GuiChat.keyTyped` for a normal typed character:
    /// resets tab-complete state and inserts the character into `input`.
    pub fn handle_typed_char(&mut self, input: &mut ChatInputState, c: char) -> bool {
        self.on_non_tab_key();
        input.type_char(c)
    }

    /// Convenience helper for Backspace in chat: resets tab-complete state and deletes one char.
    pub fn handle_backspace(&mut self, input: &mut ChatInputState) -> bool {
        self.on_non_tab_key();
        input.backspace()
    }

    /// Handles a `Tab` press (`keyCode == 15`), mirroring `GuiChat.keyTyped` +
    /// `GuiChat.autocompletePlayerNames`.
    ///
    /// - If cached matches are already active (`player_names_found == true`), deletes the
    ///   previous word before the cursor, wraps `autocomplete_index` back to `0` if needed,
    ///   builds the comma-separated chat suggestion line (when `matches.len() > 1`), and writes
    ///   the next match.
    /// - Otherwise, clears cached matches, resets `autocomplete_index = 0`, extracts the prefix
    ///   up to the cursor (`text[..cursor]`), and builds `C14PacketTabComplete { text, target_block }`.
    pub fn autocomplete_player_names(
        &mut self,
        input: &mut ChatInputState,
        target_block: Option<BlockPos>,
    ) -> TabCompleteAction {
        // `GuiChat.keyTyped` always clears `waitingOnAutocomplete` before invoking `autocompletePlayerNames`.
        self.waiting_on_autocomplete = false;

        if self.player_names_found {
            if self.found_player_names.is_empty() {
                self.player_names_found = false;
                return TabCompleteAction::None;
            }
            let (inserted, suggestion_chat_line) = self.apply_next_cycle(input);
            return TabCompleteAction::Cycled {
                inserted,
                suggestion_chat_line,
            };
        }

        self.found_player_names.clear();
        self.autocomplete_index = 0;

        let prefix = input.prefix_before_cursor().to_owned();
        match self.send_autocomplete_request(&prefix, target_block) {
            Some(packet) => TabCompleteAction::SendPacket(packet),
            None => TabCompleteAction::None,
        }
    }

    /// Exact mirror of `GuiChat.sendAutocompleteRequest(String prefix, String word)`.
    ///
    /// Only emits a [`C14PacketTabComplete`] when `prefix.len() >= 1`, marking
    /// `waiting_on_autocomplete = true`.
    pub fn send_autocomplete_request(
        &mut self,
        prefix: &str,
        target_block: Option<BlockPos>,
    ) -> Option<C14PacketTabComplete> {
        if prefix.is_empty() {
            return None;
        }
        self.waiting_on_autocomplete = true;
        Some(C14PacketTabComplete {
            text: prefix.to_owned(),
            target_block,
        })
    }

    /// Exact mirror of `GuiChat.onAutocompleteResponse(String[] matches)`.
    ///
    /// - If `waiting_on_autocomplete` is `false`, ignores the stale packet.
    /// - Filters out empty strings into `found_player_names`.
    /// - Computes `common = StringUtils.getCommonPrefix(matches)` and compares it
    ///   case-insensitively against the current partial word (`input.suffix_from_word_start()`):
    ///   - If `common` is non-empty and differs (case-insensitively) from the current partial word,
    ///     replaces the word before cursor with `common` without entering cycle mode yet.
    ///   - Otherwise, if `found_player_names` is non-empty, enters cycle mode
    ///     (`player_names_found = true`) and immediately applies candidate `0` (emitting the
    ///     comma-separated suggestion line when `found_player_names.len() > 1`).
    pub fn on_autocomplete_response(
        &mut self,
        packet: &S3APacketTabComplete,
        input: &mut ChatInputState,
    ) -> TabCompleteResponse {
        if !self.waiting_on_autocomplete {
            return TabCompleteResponse::Ignored;
        }

        self.waiting_on_autocomplete = false;
        self.player_names_found = false;
        self.autocomplete_index = 0;
        self.found_player_names.clear();

        for candidate in &packet.0 {
            if !candidate.is_empty() {
                self.found_player_names.push(candidate.clone());
            }
        }

        let current_word = input.suffix_from_word_start().to_owned();
        let common_prefix = longest_common_prefix(&packet.0);

        if !common_prefix.is_empty() && !current_word.eq_ignore_ascii_case(&common_prefix) {
            input.delete_word_before_cursor();
            let inserted = input.write_text(&common_prefix);
            return TabCompleteResponse::ExpandedCommonPrefix { inserted };
        }

        if !self.found_player_names.is_empty() {
            self.player_names_found = true;
            let (inserted, suggestion_chat_line) = self.apply_next_cycle(input);
            return TabCompleteResponse::Applied {
                inserted,
                suggestion_chat_line,
            };
        }

        TabCompleteResponse::NoMatches
    }

    fn apply_next_cycle(&mut self, input: &mut ChatInputState) -> (String, Option<SuggestionChatLine>) {
        input.delete_word_before_cursor();

        if self.autocomplete_index >= self.found_player_names.len() {
            self.autocomplete_index = 0;
        }

        let suggestion_chat_line = if self.found_player_names.len() > 1 {
            Some(SuggestionChatLine {
                text: self.found_player_names.join(", "),
                line_id: AUTOCOMPLETE_CHAT_LINE_ID,
            })
        } else {
            None
        };

        let candidate = self.found_player_names[self.autocomplete_index].clone();
        self.autocomplete_index += 1;
        let inserted = input.write_text(&candidate);
        (inserted, suggestion_chat_line)
    }
}

// =============================================================================
// 2. Interactive Chat Spans, ClickEvent, HoverEvent & JSON Parser
// =============================================================================

/// Interactive spans use the same palette as formatted messages.
pub use crate::formatting::ChatColor as SpanColor;

/// Visual formatting state for a [`ChatSpan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpanStyle {
    pub color: SpanColor,
    pub bold: bool,
    pub italic: bool,
    pub underlined: bool,
    pub strikethrough: bool,
    pub obfuscated: bool,
}

impl Default for SpanStyle {
    fn default() -> Self {
        Self::plain()
    }
}

impl SpanStyle {
    /// Default plain white unformatted style.
    pub const fn plain() -> Self {
        Self {
            color: SpanColor::White,
            bold: false,
            italic: false,
            underlined: false,
            strikethrough: false,
            obfuscated: false,
        }
    }

    /// Plain style with an explicit color.
    pub const fn with_color(color: SpanColor) -> Self {
        Self {
            color,
            bold: false,
            italic: false,
            underlined: false,
            strikethrough: false,
            obfuscated: false,
        }
    }

    /// Applies a single legacy `§` formatting code matching vanilla 1.8.9 `FontRenderer`.
    pub fn apply_legacy_code(&mut self, code: char) -> bool {
        if let Some(color) = SpanColor::from_code(code) {
            self.color = color;
            self.bold = false;
            self.italic = false;
            self.underlined = false;
            self.strikethrough = false;
            self.obfuscated = false;
            return true;
        }
        match code.to_ascii_lowercase() {
            'k' => {
                self.obfuscated = true;
                true
            }
            'l' => {
                self.bold = true;
                true
            }
            'm' => {
                self.strikethrough = true;
                true
            }
            'n' => {
                self.underlined = true;
                true
            }
            'o' => {
                self.italic = true;
                true
            }
            'r' => {
                *self = Self::plain();
                true
            }
            _ => false,
        }
    }

    /// Converts this [`SpanStyle`] into its identical [`crate::formatting::TextStyle`].
    pub const fn to_text_style(self) -> crate::formatting::TextStyle {
        crate::formatting::TextStyle {
            color: self.color,
            bold: self.bold,
            italic: self.italic,
            underlined: self.underlined,
            strikethrough: self.strikethrough,
            obfuscated: self.obfuscated,
        }
    }

    /// Serializes this style to its legacy `§` formatting prefix (matching `ChatStyle.getFormattingCode`).
    pub fn to_legacy_prefix(&self) -> String {
        let mut out = String::new();
        if self.color != SpanColor::White {
            out.push(LEGACY_SECTION_SIGN);
            out.push(self.color.code());
        }
        if self.bold {
            out.push(LEGACY_SECTION_SIGN);
            out.push('l');
        }
        if self.italic {
            out.push(LEGACY_SECTION_SIGN);
            out.push('o');
        }
        if self.underlined {
            out.push(LEGACY_SECTION_SIGN);
            out.push('n');
        }
        if self.obfuscated {
            out.push(LEGACY_SECTION_SIGN);
            out.push('k');
        }
        if self.strikethrough {
            out.push(LEGACY_SECTION_SIGN);
            out.push('m');
        }
        out
    }
}

const fn is_valid_legacy_code(c: char) -> bool {
    matches!(
        c,
        '0'..='9' | 'a'..='f' | 'A'..='F' | 'k'..='o' | 'K'..='O' | 'r' | 'R'
    )
}

/// Vanilla 1.8.9 `ClickEvent` actions (`net.minecraft.event.ClickEvent`).
///
/// Per `ChatStyle.Serializer.deserialize`, only actions where `shouldAllowInChat() == true`
/// (`open_url`, `run_command`, `suggest_command`, `change_page`) are accepted from untrusted JSON;
/// `open_file` (`OpenFile`) may ONLY be constructed in-memory by trusted local client code
/// (such as `ScreenShotHelper.saveScreenshot`), and `twitch_user_info` is rejected from JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickEvent {
    /// `open_url`: opens an `http`/`https` link (with optional confirmation prompt).
    OpenUrl(String),
    /// `open_file`: trusted client-local file path (e.g. F2 screenshot link); never parsed from JSON.
    OpenFile(String),
    /// `run_command`: sends a command or chat message directly to the server.
    RunCommand(String),
    /// `suggest_command`: replaces the chat input field with the suggested text.
    SuggestCommand(String),
    /// `change_page`: jumps to the specified book page number string.
    ChangePage(String),
}

impl ClickEvent {
    /// Parses a chat-allowed click event from its canonical vanilla 1.8.9 action name and value.
    pub fn from_canonical(action: &str, value: String) -> Option<Self> {
        match action {
            "open_url" => Some(Self::OpenUrl(value)),
            "run_command" => Some(Self::RunCommand(value)),
            "suggest_command" => Some(Self::SuggestCommand(value)),
            "change_page" => Some(Self::ChangePage(value)),
            // `open_file` and `twitch_user_info` have `allowedInChat == false` in 1.8.9.
            _ => None,
        }
    }
}

/// Vanilla 1.8.9 `HoverEvent` actions (`net.minecraft.event.HoverEvent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoverEvent {
    /// `show_text`: nested chat component rendered as a multi-line tooltip (split on `'\n'`).
    ShowText(Vec<ChatSpan>),
    /// `show_item`: SNBT compound describing an `ItemStack`.
    ShowItem(String),
    /// `show_achievement`: vanilla achievement or statistic ID (e.g. `"achievement.openInventory"`).
    ShowAchievement(String),
    /// `show_entity`: SNBT compound describing an entity (shown when `advancedItemTooltips` is enabled).
    ShowEntity(String),
}

/// A single rendered run of text with resolved formatting, click event, hover event,
/// and shift-click insertion text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSpan {
    pub text: String,
    pub style: SpanStyle,
    pub click_event: Option<ClickEvent>,
    pub hover_event: Option<HoverEvent>,
    pub insertion: Option<String>,
}

impl ChatSpan {
    /// Creates a plain white `ChatSpan` with no interactive events.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: SpanStyle::plain(),
            click_event: None,
            hover_event: None,
            insertion: None,
        }
    }

    /// Creates a styled `ChatSpan` with no interactive events.
    pub fn styled(text: impl Into<String>, style: SpanStyle) -> Self {
        Self {
            text: text.into(),
            style,
            click_event: None,
            hover_event: None,
            insertion: None,
        }
    }

    /// Attaches a [`ClickEvent`] to this span.
    pub fn with_click(mut self, click: ClickEvent) -> Self {
        self.click_event = Some(click);
        self
    }

    /// Attaches a [`HoverEvent`] to this span.
    pub fn with_hover(mut self, hover: HoverEvent) -> Self {
        self.hover_event = Some(hover);
        self
    }

    /// Attaches shift-click `insertion` text to this span.
    pub fn with_insertion(mut self, insertion: impl Into<String>) -> Self {
        self.insertion = Some(insertion.into());
        self
    }

    fn shares_attributes(&self, other: &InheritedStyle) -> bool {
        self.style == other.style
            && self.click_event == other.click_event
            && self.hover_event == other.hover_event
            && self.insertion == other.insertion
    }
}

/// Concatenates the unformatted plain text of a slice of [`ChatSpan`]s.
fn chat_spans_to_plain_text(spans: &[ChatSpan]) -> String {
    let total: usize = spans.iter().map(|s| s.text.len()).sum();
    let mut out = String::with_capacity(total);
    for span in spans {
        out.push_str(&span.text);
    }
    out
}

/// Serializes a slice of [`ChatSpan`]s into a legacy `§`-formatted string (matching `IChatComponent.getFormattedText`).
fn chat_spans_to_formatted_text(spans: &[ChatSpan]) -> String {
    let mut out = String::new();
    for span in spans {
        let prefix = span.style.to_legacy_prefix();
        if !prefix.is_empty() {
            out.push_str(&prefix);
        }
        out.push_str(&span.text);
        if !prefix.is_empty() {
            out.push(LEGACY_SECTION_SIGN);
            out.push('r');
        }
    }
    out
}

#[derive(Debug, Clone, Default)]
struct InheritedStyle {
    style: SpanStyle,
    click_event: Option<ClickEvent>,
    hover_event: Option<HoverEvent>,
    insertion: Option<String>,
}

/// Parses a vanilla 1.8.9 JSON chat component into interactive [`ChatSpan`]s, preserving
/// formatting, `clickEvent`, `hoverEvent`, `insertion`, `extra` inheritance, `translate`/`with`,
/// `score`, `selector`, and inline legacy `§` codes.
///
/// Falls back to legacy `§` parsing if `input` is not valid JSON.
#[cfg(test)]
pub(crate) fn parse_interactive_chat_json(input: &str) -> Vec<ChatSpan> {
    parse_interactive_chat_json_with_lookup(input, None)
}

/// Parses a 1.8.9 JSON chat component with an optional trait-object translation lookup.
#[cfg(test)]
fn parse_interactive_chat_json_with_lookup<'a>(
    input: &str,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
) -> Vec<ChatSpan> {
    parse_interactive_chat_json_with_context(input, lookup, None)
}

/// Parses a 1.8.9 JSON chat component with an optional translation lookup and an optional
/// [`crate::scoreboard::Scoreboard`] for resolving `"score"` components whose `"value"` is absent
/// or empty (matching `ChatComponentScore.getUnformattedTextForChat`), while preserving full
/// `ClickEvent`, `HoverEvent`, and `insertion` metadata.
pub fn parse_interactive_chat_json_with_context<'a>(
    input: &str,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
    scoreboard: Option<&crate::scoreboard::Scoreboard>,
) -> Vec<ChatSpan> {
    let Ok(value) = JsonParser::parse(input) else {
        return parse_legacy_interactive(input, &InheritedStyle::default());
    };
    let mut out = Vec::new();
    flatten_json_component(
        &value,
        &InheritedStyle::default(),
        lookup,
        scoreboard,
        &mut out,
    );
    out
}

fn push_interactive_span(out: &mut Vec<ChatSpan>, text: &str, inherited: &InheritedStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.shares_attributes(inherited) {
            last.text.push_str(text);
            return;
        }
    }
    out.push(ChatSpan {
        text: text.to_owned(),
        style: inherited.style,
        click_event: inherited.click_event.clone(),
        hover_event: inherited.hover_event.clone(),
        insertion: inherited.insertion.clone(),
    });
}

fn append_legacy_interactive(input: &str, base: &InheritedStyle, out: &mut Vec<ChatSpan>) {
    let mut current = base.clone();
    let mut buf = String::new();
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if c == LEGACY_SECTION_SIGN {
            if let Some(&next) = chars.peek() {
                if is_valid_legacy_code(next) {
                    chars.next();
                    if !buf.is_empty() {
                        push_interactive_span(out, &buf, &current);
                        buf.clear();
                    }
                    current.style.apply_legacy_code(next);
                    continue;
                }
            }
        }
        buf.push(c);
    }

    if !buf.is_empty() {
        push_interactive_span(out, &buf, &current);
    }
}

fn parse_legacy_interactive(input: &str, base: &InheritedStyle) -> Vec<ChatSpan> {
    let mut out = Vec::new();
    append_legacy_interactive(input, base, &mut out);
    out
}

fn resolve_object_inherited<'a>(
    obj: &BTreeMap<String, JsonValue>,
    parent: &InheritedStyle,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
    scoreboard: Option<&crate::scoreboard::Scoreboard>,
) -> InheritedStyle {
    let mut next = parent.clone();

    if let Some(color_str) = obj.get("color").and_then(JsonValue::as_str) {
        let norm: String = color_str
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if norm == "reset" {
            next.style.color = SpanColor::White;
        } else if let Some(color) = SpanColor::from_name(color_str) {
            next.style.color = color;
        }
    }

    if let Some(b) = obj.get("bold").and_then(JsonValue::as_bool_loose) {
        next.style.bold = b;
    }
    if let Some(b) = obj.get("italic").and_then(JsonValue::as_bool_loose) {
        next.style.italic = b;
    }
    if let Some(b) = obj.get("underlined").and_then(JsonValue::as_bool_loose) {
        next.style.underlined = b;
    }
    if let Some(b) = obj.get("strikethrough").and_then(JsonValue::as_bool_loose) {
        next.style.strikethrough = b;
    }
    if let Some(b) = obj.get("obfuscated").and_then(JsonValue::as_bool_loose) {
        next.style.obfuscated = b;
    }

    if let Some(ins) = obj.get("insertion").and_then(JsonValue::as_string_loose) {
        next.insertion = Some(ins);
    }

    if let Some(click_obj) = obj.get("clickEvent").and_then(JsonValue::as_object) {
        let action = click_obj.get("action").and_then(JsonValue::as_str);
        let value = click_obj.get("value").and_then(JsonValue::as_string_loose);
        if let (Some(action), Some(value)) = (action, value) {
            if let Some(ev) = ClickEvent::from_canonical(action, value) {
                next.click_event = Some(ev);
            }
        }
    }

    if let Some(hover_obj) = obj.get("hoverEvent").and_then(JsonValue::as_object) {
        if let (Some(action), Some(val_node)) = (
            hover_obj.get("action").and_then(JsonValue::as_str),
            hover_obj.get("value"),
        ) {
            let mut hover_spans = Vec::new();
            flatten_json_component(
                val_node,
                &InheritedStyle::default(),
                lookup,
                scoreboard,
                &mut hover_spans,
            );
            let hover_ev = match action {
                "show_text" => Some(HoverEvent::ShowText(hover_spans)),
                "show_item" => Some(HoverEvent::ShowItem(chat_spans_to_plain_text(&hover_spans))),
                "show_achievement" => Some(HoverEvent::ShowAchievement(chat_spans_to_plain_text(
                    &hover_spans,
                ))),
                "show_entity" => Some(HoverEvent::ShowEntity(chat_spans_to_plain_text(
                    &hover_spans,
                ))),
                _ => None,
            };
            if let Some(ev) = hover_ev {
                next.hover_event = Some(ev);
            }
        }
    }

    next
}

fn resolve_root_inherited<'a>(
    value: &JsonValue,
    parent: &InheritedStyle,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
    scoreboard: Option<&crate::scoreboard::Scoreboard>,
) -> InheritedStyle {
    match value {
        JsonValue::Object(obj) => resolve_object_inherited(obj, parent, lookup, scoreboard),
        JsonValue::Array(items) => match items.first() {
            Some(first) => resolve_root_inherited(first, parent, lookup, scoreboard),
            None => parent.clone(),
        },
        _ => parent.clone(),
    }
}

fn flatten_json_component<'a>(
    value: &JsonValue,
    parent: &InheritedStyle,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
    scoreboard: Option<&crate::scoreboard::Scoreboard>,
    out: &mut Vec<ChatSpan>,
) {
    match value {
        JsonValue::String(s) => append_legacy_interactive(s, parent, out),
        JsonValue::Number(n) => append_legacy_interactive(n, parent, out),
        JsonValue::Bool(b) => append_legacy_interactive(if *b { "true" } else { "false" }, parent, out),
        JsonValue::Null => {}
        JsonValue::Array(items) => {
            let Some((first, rest)) = items.split_first() else {
                return;
            };
            let sibling_parent = resolve_root_inherited(first, parent, lookup, scoreboard);
            flatten_json_component(first, parent, lookup, scoreboard, out);
            for item in rest {
                flatten_json_component(item, &sibling_parent, lookup, scoreboard, out);
            }
        }
        JsonValue::Object(obj) => {
            let resolved = resolve_object_inherited(obj, parent, lookup, scoreboard);

            if let Some(text) = obj.get("text").and_then(JsonValue::as_string_loose) {
                append_legacy_interactive(&text, &resolved, out);
            } else if let Some(key) = obj.get("translate").and_then(JsonValue::as_str) {
                let fmt = lookup
                    .and_then(|f| f(key))
                    .or_else(|| builtin_translation(key))
                    .unwrap_or(key);
                let args: &[JsonValue] = obj
                    .get("with")
                    .and_then(JsonValue::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                flatten_interactive_translation(fmt, args, &resolved, lookup, scoreboard, out);
            } else if let Some(score_obj) = obj.get("score").and_then(JsonValue::as_object) {
                if let Some(val) = score_obj
                    .get("value")
                    .and_then(JsonValue::as_string_loose)
                    .filter(|s| !s.is_empty())
                {
                    append_legacy_interactive(&val, &resolved, out);
                } else if let (Some(sb), Some(name), Some(objective)) = (
                    scoreboard,
                    score_obj.get("name").and_then(JsonValue::as_str),
                    score_obj.get("objective").and_then(JsonValue::as_str),
                ) {
                    if let Some(points) = sb.get_score(name, objective) {
                        append_legacy_interactive(&points.to_string(), &resolved, out);
                    }
                }
            } else if let Some(selector) = obj.get("selector").and_then(JsonValue::as_str) {
                append_legacy_interactive(selector, &resolved, out);
            }

            if let Some(extra) = obj.get("extra").and_then(JsonValue::as_array) {
                for child in extra {
                    flatten_json_component(child, &resolved, lookup, scoreboard, out);
                }
            }
        }
    }
}

fn flatten_interactive_translation<'a>(
    format_str: &str,
    args: &[JsonValue],
    inherited: &InheritedStyle,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
    scoreboard: Option<&crate::scoreboard::Scoreboard>,
    out: &mut Vec<ChatSpan>,
) {
    let bytes = format_str.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut literal_start = 0usize;
    let mut next_seq_arg = 0usize;

    while i < len {
        if bytes[i] != b'%' {
            i += 1;
            continue;
        }
        if i + 1 < len && bytes[i + 1] == b'%' {
            if i > literal_start {
                append_legacy_interactive(&format_str[literal_start..i], inherited, out);
            }
            push_interactive_span(out, "%", inherited);
            i += 2;
            literal_start = i;
            continue;
        }

        let mut cursor = i + 1;
        let digits_start = cursor;
        while cursor < len && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
        let has_positional = cursor > digits_start && cursor < len && bytes[cursor] == b'$';
        let spec_pos = if has_positional { cursor + 1 } else { i + 1 };

        if spec_pos < len && bytes[spec_pos] == b's' {
            if i > literal_start {
                append_legacy_interactive(&format_str[literal_start..i], inherited, out);
            }
            let arg_idx = if has_positional {
                format_str[digits_start..cursor]
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
            } else {
                let idx = next_seq_arg;
                next_seq_arg += 1;
                Some(idx)
            };
            if let Some(idx) = arg_idx {
                if let Some(arg_val) = args.get(idx) {
                    flatten_json_component(arg_val, inherited, lookup, scoreboard, out);
                }
            }
            i = spec_pos + 1;
            literal_start = i;
        } else {
            i += 1;
        }
    }

    if literal_start < len {
        append_legacy_interactive(&format_str[literal_start..], inherited, out);
    }
}

fn builtin_translation(key: &str) -> Option<&'static str> {
    crate::component::default_translation(key)
}

// =============================================================================
// 3. Interactive Line Wrapping & Chat Hit-Testing (GuiNewChat.getChatComponent)
// =============================================================================

/// A single rendered chat line stored in `GuiNewChat.drawnChatLines` (index `0` = bottom/newest).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveChatLine {
    pub spans: Vec<ChatSpan>,
    pub line_id: i32,
}

impl InteractiveChatLine {
    /// Creates a rendered line from `spans` with `line_id = 0`.
    pub fn new(spans: Vec<ChatSpan>) -> Self {
        Self { spans, line_id: 0 }
    }

    /// Creates a rendered line with an explicit vanilla `line_id`.
    pub fn with_id(spans: Vec<ChatSpan>, line_id: i32) -> Self {
        Self { spans, line_id }
    }

    /// Returns the total vanilla pixel width of this line.
    pub fn width_px(&self) -> u32 {
        self.spans.iter().map(measure_span_width).sum()
    }
}

/// Exact vanilla 1.8.9 `GuiNewChat` max retained history lines (`100`).
pub const INTERACTIVE_CHAT_MAX_LINES: usize = 100;

/// Unwrapped original chat message stored in `GuiNewChat.chatLines` for `refreshChat()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveChatEntry {
    pub spans: Vec<ChatSpan>,
    pub updated_counter: i32,
    pub line_id: i32,
}

/// Wrapped chat line stored in `GuiNewChat.drawnChatLines` alongside its tick counter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveDrawnLine {
    pub line: InteractiveChatLine,
    pub updated_counter: i32,
}

/// Visible line returned by [`InteractiveChatLog::visible_drawn_lines`] with exact `GuiNewChat.drawChat` alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibleInteractiveLine<'a> {
    pub drawn: &'a InteractiveDrawnLine,
    /// Exact vanilla 1.8.9 alpha byte (`4..=255`, already scaled by `chatOpacity * 0.9 + 0.1`).
    pub alpha_u8: u8,
}

/// Exact 1-to-1 stateful port of `net.minecraft.client.gui.GuiNewChat` preserving `ClickEvent`,
/// `HoverEvent`, and `insertion` across line wrapping (`setChatLine`), chat box resizes
/// (`refreshChat`), scrolling (`scroll` / `isScrolled`), `line_id` replacement (`deleteChatLine`),
/// 200-tick fade-out (`drawChat`), and pixel-accurate hit-testing (`getChatComponent`).
#[derive(Debug, Clone, Default)]
pub struct InteractiveChatLog {
    chat_lines: Vec<InteractiveChatEntry>,
    drawn_chat_lines: Vec<InteractiveDrawnLine>,
    scroll_pos: usize,
    is_scrolled: bool,
}

impl InteractiveChatLog {
    /// Creates an empty `InteractiveChatLog`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Current scroll offset in wrapped lines (`0` = bottom / newest).
    pub fn scroll_pos(&self) -> usize {
        self.scroll_pos
    }

    /// Mirrors `GuiNewChat.isScrolled` (becomes `true` when messages arrive while scrolled up).
    pub fn is_scrolled(&self) -> bool {
        self.is_scrolled
    }

    /// Unwrapped original messages (index `0` = newest, capped at 100).
    pub fn chat_lines(&self) -> &[InteractiveChatEntry] {
        &self.chat_lines
    }

    /// Wrapped display lines (index `0` = bottom-most / newest, capped at 100).
    pub fn drawn_chat_lines(&self) -> &[InteractiveDrawnLine] {
        &self.drawn_chat_lines
    }

    /// Clears all chat history and resets scroll state (`GuiNewChat.clearChatMessages`).
    pub fn clear(&mut self) {
        self.drawn_chat_lines.clear();
        self.chat_lines.clear();
        self.reset_scroll();
    }

    /// Resets scroll back to the bottom (`GuiNewChat.resetScroll`).
    pub fn reset_scroll(&mut self) {
        self.scroll_pos = 0;
        self.is_scrolled = false;
    }

    /// Mirrors `GuiNewChat.printChatMessage(IChatComponent)`.
    pub fn print_chat_message(
        &mut self,
        spans: Vec<ChatSpan>,
        update_counter: i32,
        layout: &ChatHitTestLayout,
    ) {
        self.print_chat_message_with_optional_deletion(spans, 0, update_counter, layout);
    }

    /// Mirrors `GuiNewChat.printChatMessageWithOptionalDeletion(IChatComponent, int)`.
    pub fn print_chat_message_with_optional_deletion(
        &mut self,
        spans: Vec<ChatSpan>,
        line_id: i32,
        update_counter: i32,
        layout: &ChatHitTestLayout,
    ) {
        self.set_chat_line(spans, line_id, update_counter, false, layout);
    }

    /// Exact port of `GuiNewChat.setChatLine(IChatComponent, int, int, boolean)`.
    pub fn set_chat_line(
        &mut self,
        spans: Vec<ChatSpan>,
        line_id: i32,
        update_counter: i32,
        display_only: bool,
        layout: &ChatHitTestLayout,
    ) {
        if line_id != 0 {
            if display_only {
                self.drawn_chat_lines.retain(|l| l.line.line_id != line_id);
            } else {
                self.delete_chat_line(line_id);
            }
        }

        let wrap_width = layout.effective_width().max(1) as u32;
        let wrapped = wrap_interactive_spans(&spans, wrap_width);

        for mut line in wrapped {
            if layout.chat_open && self.scroll_pos > 0 {
                self.is_scrolled = true;
                self.scroll(1, layout);
            }
            line.line_id = line_id;
            self.drawn_chat_lines.insert(
                0,
                InteractiveDrawnLine {
                    line,
                    updated_counter: update_counter,
                },
            );
        }

        while self.drawn_chat_lines.len() > INTERACTIVE_CHAT_MAX_LINES {
            self.drawn_chat_lines.pop();
        }

        if !display_only {
            self.chat_lines.insert(
                0,
                InteractiveChatEntry {
                    spans,
                    updated_counter: update_counter,
                    line_id,
                },
            );
            while self.chat_lines.len() > INTERACTIVE_CHAT_MAX_LINES {
                self.chat_lines.pop();
            }
        }
    }

    /// Exact port of `GuiNewChat.deleteChatLine(int)` (`GuiNewChat.java:226-245`).
    pub fn delete_chat_line(&mut self, line_id: i32) {
        self.drawn_chat_lines.retain(|l| l.line.line_id != line_id);
        if let Some(pos) = self.chat_lines.iter().position(|e| e.line_id == line_id) {
            self.chat_lines.remove(pos);
        }
    }

    /// Exact port of `GuiNewChat.refreshChat()` (`GuiNewChat.java:143-151`): re-wraps all
    /// retained `chatLines` for the current `layout` width while preserving `ClickEvent`/`HoverEvent`.
    pub fn refresh_chat(&mut self, layout: &ChatHitTestLayout) {
        self.drawn_chat_lines.clear();
        self.reset_scroll();
        let snapshot = self.chat_lines.clone();
        for entry in snapshot.into_iter().rev() {
            self.set_chat_line(
                entry.spans,
                entry.line_id,
                entry.updated_counter,
                true,
                layout,
            );
        }
    }

    /// Exact port of `GuiNewChat.scroll(int)` (`GuiNewChat.java:168-179`).
    pub fn scroll(&mut self, amount: isize, layout: &ChatHitTestLayout) {
        let line_count = layout.line_count() as isize;
        let total = self.drawn_chat_lines.len() as isize;
        let mut next = (self.scroll_pos as isize) + amount;
        if next > total - line_count {
            next = total - line_count;
        }
        if next <= 0 {
            self.scroll_pos = 0;
            self.is_scrolled = false;
        } else {
            self.scroll_pos = next as usize;
        }
    }

    /// Exact port of `GuiNewChat.getChatComponent(int mouseX, int mouseY)` (`GuiNewChat.java:181-220`).
    pub fn get_chat_component(
        &self,
        mouse_x_px: i32,
        mouse_y_px: i32,
        layout: &ChatHitTestLayout,
    ) -> Option<ChatComponentHitResult> {
        let mut effective_layout = *layout;
        effective_layout.scroll_pos = self.scroll_pos;
        let lines: Vec<InteractiveChatLine> = self
            .drawn_chat_lines
            .iter()
            .map(|d| d.line.clone())
            .collect();
        hit_test_chat_component(&lines, mouse_x_px, mouse_y_px, &effective_layout)
    }

    /// Returns visible wrapped lines (bottom-to-top, newest first) with exact `GuiNewChat.drawChat`
    /// 200-tick -> 20-tick quadratic fade alpha scaled by `chat_opacity * 0.9 + 0.1` (`> 3` cutoff).
    pub fn visible_drawn_lines(
        &self,
        current_tick: i32,
        chat_open: bool,
        chat_opacity: f32,
        line_count: usize,
    ) -> Vec<VisibleInteractiveLine<'_>> {
        let opacity_scale = if chat_opacity.is_finite() {
            chat_opacity.clamp(0.0, 1.0) * 0.9 + 0.1
        } else {
            1.0
        };
        let mut out = Vec::new();
        let mut idx = 0usize;
        while idx + self.scroll_pos < self.drawn_chat_lines.len() && idx < line_count {
            let drawn = &self.drawn_chat_lines[idx + self.scroll_pos];
            let age = current_tick.wrapping_sub(drawn.updated_counter);
            if age < 200 || chat_open {
                let base_alpha = if chat_open {
                    255i32
                } else if age < 0 {
                    255i32
                } else {
                    let t = ((1.0 - (age as f64) / 200.0) * 10.0).clamp(0.0, 1.0);
                    (255.0 * t * t) as i32
                };
                let alpha_u8 = ((base_alpha as f32) * opacity_scale) as i32;
                if alpha_u8 > 3 {
                    out.push(VisibleInteractiveLine {
                        drawn,
                        alpha_u8: alpha_u8.clamp(0, 255) as u8,
                    });
                }
            }
            idx += 1;
        }
        out
    }
}

/// Wraps a sequence of [`ChatSpan`]s to `max_width` GUI pixels using vanilla 1.8.9 `ascii.png`
/// widths while preserving `style`, `click_event`, `hover_event`, and `insertion` across line
/// breaks (matching `GuiUtilRenderComponents.splitText`).
///
/// Returned lines are ordered top-to-bottom; when pushing into `drawnChatLines` (newest-first
/// at index `0`), push each returned line onto the front in iteration order, matching
/// `GuiNewChat.setChatLine`.
pub(crate) fn wrap_interactive_spans(spans: &[ChatSpan], max_width: u32) -> Vec<InteractiveChatLine> {
    if max_width == 0 {
        return vec![InteractiveChatLine::new(spans.to_vec())];
    }

    let trim_to_width = |text: &str, limit: u32, bold: bool| -> usize {
        let mut width = 0u32;
        let mut end = 0usize;
        for (idx, ch) in text.char_indices() {
            let cw = ascii_char_width(ch, bold);
            if width + cw > limit {
                break;
            }
            width += cw;
            end = idx + ch.len_utf8();
        }
        end
    };

    let mut current_line_width = 0u32;
    let mut current_line: Vec<ChatSpan> = Vec::new();
    let mut lines: Vec<InteractiveChatLine> = Vec::new();
    let mut queue: VecDeque<ChatSpan> = spans.iter().cloned().collect();

    while let Some(span) = queue.pop_front() {
        let mut text = span.text;
        let inherited = InheritedStyle {
            style: span.style,
            click_event: span.click_event,
            hover_event: span.hover_event,
            insertion: span.insertion,
        };
        let mut had_newline = false;
        let mut finish_line = false;

        if let Some(nl_idx) = text.find('\n') {
            let after = text[nl_idx + 1..].to_owned();
            text.truncate(nl_idx);
            if !after.is_empty() {
                queue.push_front(ChatSpan {
                    text: after,
                    style: inherited.style,
                    click_event: inherited.click_event.clone(),
                    hover_event: inherited.hover_event.clone(),
                    insertion: inherited.insertion.clone(),
                });
            }
            had_newline = true;
            finish_line = true;
        }

        let mut span_width = measure_str_width(&text, inherited.style.bold);
        let mut piece = text.as_str();

        if current_line_width + span_width > max_width {
            let avail = max_width.saturating_sub(current_line_width);
            let mut split_at = trim_to_width(&text, avail, inherited.style.bold);

            if split_at < text.len() {
                let head = &text[..split_at];
                let mut rem_start = split_at;

                if let Some(space_idx) = head.rfind(' ') {
                    if measure_str_width(&text[..space_idx], inherited.style.bold) > 0 {
                        split_at = space_idx;
                        rem_start = space_idx;
                    } else if current_line_width > 0 && !text.contains(' ') {
                        split_at = 0;
                        rem_start = 0;
                    }
                } else if current_line_width > 0 && !text.contains(' ') {
                    split_at = 0;
                    rem_start = 0;
                }

                if split_at == 0 && current_line_width == 0 {
                    if let Some(first_ch) = text.chars().next() {
                        split_at = first_ch.len_utf8();
                        rem_start = split_at;
                    }
                }

                let rem_slice = &text[rem_start..];
                if !rem_slice.is_empty() || had_newline {
                    let mut rem = rem_slice.to_owned();
                    if had_newline {
                        rem.push('\n');
                    }
                    queue.push_front(ChatSpan {
                        text: rem,
                        style: inherited.style,
                        click_event: inherited.click_event.clone(),
                        hover_event: inherited.hover_event.clone(),
                        insertion: inherited.insertion.clone(),
                    });
                }
            }

            piece = &text[..split_at];
            span_width = measure_str_width(piece, inherited.style.bold);
            finish_line = true;
        }

        if current_line_width + span_width <= max_width || current_line.is_empty() {
            current_line_width += span_width;
            push_interactive_span(&mut current_line, piece, &inherited);
        } else {
            finish_line = true;
        }

        if finish_line {
            lines.push(InteractiveChatLine::new(current_line));
            current_line = Vec::new();
            current_line_width = 0;
        }
    }

    lines.push(InteractiveChatLine::new(current_line));
    lines
}

/// Viewport and chat-box parameters matching `GuiNewChat.getChatComponent`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChatHitTestLayout {
    /// Whether the chat GUI (`GuiChat`) is currently open. Hit-testing always returns `None` when closed.
    pub chat_open: bool,
    /// GUI scale factor (`ScaledResolution.getScaleFactor()`, clamped to `>= 1`).
    pub scale_factor: i32,
    /// Chat scale multiplier (`gameSettings.chatScale`, typically `0.0..=1.0`, clamped to `>= 0.01`).
    pub chat_scale: f32,
    /// Chat box width in scaled GUI pixels (`GuiNewChat.getChatWidth()`, default `320`).
    pub chat_width: u32,
    /// Chat box height in scaled GUI pixels (`GuiNewChat.getChatHeight()`, default `180`).
    pub chat_height: u32,
    /// Current scroll offset in lines (`0` = anchored at bottom/newest line).
    pub scroll_pos: usize,
}

impl Default for ChatHitTestLayout {
    fn default() -> Self {
        Self {
            chat_open: true,
            scale_factor: 1,
            chat_scale: 1.0,
            chat_width: 320,
            chat_height: 180,
            scroll_pos: 0,
        }
    }
}

impl ChatHitTestLayout {
    /// Number of visible lines (`GuiNewChat.getLineCount() = chat_height / 9`).
    pub fn line_count(&self) -> usize {
        (self.chat_height as i32 / INTERACTIVE_FONT_HEIGHT).max(0) as usize
    }

    /// Effective chat width in unscaled font pixels (`floor(chat_width / chat_scale)`).
    pub fn effective_width(&self) -> i32 {
        let scale = self.chat_scale.max(0.01);
        (self.chat_width as f32 / scale).floor() as i32
    }
}

/// Result of a successful chat hit-test over a rendered [`InteractiveChatLine`] using LWJGL
/// framebuffer coordinates (`hit_test_chat_component`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatComponentHitResult {
    /// Index into `drawn_lines` (`0` = bottom-most / newest line; includes `scroll_pos`).
    pub line_index: usize,
    /// 0-based visible row from the bottom of the chat box (`0..line_count`).
    pub visible_row: usize,
    /// Index of the hovered [`ChatSpan`] inside `drawn_lines[line_index].spans`.
    pub span_index: usize,
    /// Cloned hovered [`ChatSpan`] containing its text, style, `click_event`, `hover_event`, and `insertion`.
    pub span: ChatSpan,
    /// Start X coordinate of the matched span in chat-local font pixels (inclusive).
    pub span_x_start: i32,
    /// End X coordinate of the matched span in chat-local font pixels (exclusive).
    pub span_x_end: i32,
    /// Mouse X coordinate transformed into chat-local font pixels.
    pub local_x: i32,
    /// Mouse Y coordinate transformed into chat-local font pixels (bottom-up).
    pub local_y: i32,
}

/// Exact 1-to-1 mirror of `GuiNewChat.getChatComponent(int mouseX, int mouseY)`.
///
/// `mouse_x_px` and `mouse_y_px` use LWJGL/OpenGL framebuffer coordinates (`x` left-to-right,
/// `y` bottom-to-top, matching `Mouse.getX()` and `Mouse.getY()` passed into `GuiNewChat`).
/// `drawn_lines` is ordered newest-first (`drawn_lines[0]` is the bottom-most line).
fn hit_test_chat_component(
    drawn_lines: &[InteractiveChatLine],
    mouse_x_px: i32,
    mouse_y_px: i32,
    layout: &ChatHitTestLayout,
) -> Option<ChatComponentHitResult> {
    if !layout.chat_open {
        return None;
    }

    let scale_factor = layout.scale_factor.max(1);
    let chat_scale = layout.chat_scale.max(0.01);

    // Exact GuiNewChat.getChatComponent lines 188-191:
    //   int var6 = var1 / var4 - 3;
    //   int var7 = var2 / var4 - 27;
    //   var6 = MathHelper.floor_float(var6 / var5);
    //   var7 = MathHelper.floor_float(var7 / var5);
    let gui_x = mouse_x_px.div_euclid(scale_factor) - CHAT_HIT_X_OFFSET_GUI;
    let gui_y = mouse_y_px.div_euclid(scale_factor) - CHAT_HIT_Y_OFFSET_GUI;
    let local_x = (gui_x as f32 / chat_scale).floor() as i32;
    let local_y = (gui_y as f32 / chat_scale).floor() as i32;

    hit_test_chat_local(drawn_lines, local_x, local_y, layout)
}

/// Convenience wrapper for top-left window/GUI frameworks (e.g. `winit`): converts top-left
/// framebuffer `mouse_y_top_px` (`0` at top of window) to bottom-up LWJGL `mouse_y_px`
/// (`display_height_px - 1 - mouse_y_top_px`) before calling [`hit_test_chat_component`].
#[cfg(test)]
fn hit_test_chat_component_top_left(
    drawn_lines: &[InteractiveChatLine],
    mouse_x_px: i32,
    mouse_y_top_px: i32,
    display_height_px: i32,
    layout: &ChatHitTestLayout,
) -> Option<ChatComponentHitResult> {
    let mouse_y_bottom_px = display_height_px - 1 - mouse_y_top_px;
    hit_test_chat_component(drawn_lines, mouse_x_px, mouse_y_bottom_px, layout)
}

/// Hit-tests already-transformed chat-local font pixel coordinates (`local_x >= 0`, `local_y >= 0`
/// measured upward from the bottom of line `0`) against `drawn_lines`.
fn hit_test_chat_local(
    drawn_lines: &[InteractiveChatLine],
    local_x: i32,
    local_y: i32,
    layout: &ChatHitTestLayout,
) -> Option<ChatComponentHitResult> {
    if !layout.chat_open || local_x < 0 || local_y < 0 {
        return None;
    }

    let visible_count = layout.line_count().min(drawn_lines.len());
    if visible_count == 0 {
        return None;
    }

    if local_x > layout.effective_width() {
        return None;
    }

    let visible_row = (local_y / INTERACTIVE_FONT_HEIGHT) as usize;
    if visible_row >= visible_count {
        return None;
    }

    let line_index = visible_row.checked_add(layout.scroll_pos)?;
    let line = drawn_lines.get(line_index)?;

    let mut x_cursor = 0i32;
    for (span_index, span) in line.spans.iter().enumerate() {
        let span_width = measure_span_width(span) as i32;
        let next_x = x_cursor + span_width;
        // Exact GuiNewChat.getChatComponent line 205: `if (var11 > var6) return var13;`
        if next_x > local_x {
            return Some(ChatComponentHitResult {
                line_index,
                visible_row,
                span_index,
                span: span.clone(),
                span_x_start: x_cursor,
                span_x_end: next_x,
                local_x,
                local_y,
            });
        }
        x_cursor = next_x;
    }

    None
}

/// Resolved vanilla 1.8.9 click action returned by [`hit_test_visible_chat`] and
/// [`hit_test_visible_interactive_chat`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedChatClick {
    /// Open a validated `http://` or `https://` URL.
    OpenUrl(String),
    /// Open a trusted client-local file path (e.g. saved F2 screenshot; never parsed from JSON).
    OpenFile(String),
    /// Execute a command or send a chat message to the server.
    RunCommand(String),
    /// Replace the chat input box text with the suggested command/text.
    SuggestCommand(String),
    /// Jump to a 1-based written-book page number.
    ChangePage(i32),
}

/// Resolved vanilla 1.8.9 hover tooltip payload returned by [`hit_test_visible_chat`] and
/// [`hit_test_visible_interactive_chat`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedChatHover {
    /// Multi-line plain tooltip lines (split on `'\n'`).
    ShowText(Vec<String>),
    /// Raw SNBT compound describing an `ItemStack`.
    ShowItem(String),
    /// Achievement or statistic ID (e.g. `"achievement.mineWood"`).
    ShowAchievement(String),
    /// Raw SNBT compound describing an entity.
    ShowEntity(String),
}

/// Result of GUI-space bottom-up visible chat hit-testing (`GuiNewChat.getChatComponent`
/// adapted to top-left GUI coordinates).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatHitResult {
    /// 0-based index into the visible `messages` / `lines` slice (`0` = bottom-most line).
    pub message_index: usize,
    /// 0-based index of the hit span inside that line.
    pub span_index: usize,
    /// Exact text of the hit span.
    pub text: String,
    /// Resolved click action, if any.
    pub click: Option<ResolvedChatClick>,
    /// Resolved hover payload, if any.
    pub hover: Option<ResolvedChatHover>,
    /// Shift-click insertion text, if any (`GuiScreen.handleComponentClick` shift-click).
    pub insertion: Option<String>,
}

/// Converts a parsed [`ClickEvent`] into a [`ResolvedChatClick`], validating `open_url` schemes
/// (`http`/`https` only) and parsing `change_page` integers cleanly.
fn resolve_click_event(click: &ClickEvent) -> Option<ResolvedChatClick> {
    match click {
        ClickEvent::OpenUrl(url) => validate_chat_url(url)
            .ok()
            .map(|u| ResolvedChatClick::OpenUrl(u.to_owned())),
        ClickEvent::OpenFile(path) if !path.is_empty() => {
            Some(ResolvedChatClick::OpenFile(path.clone()))
        }
        ClickEvent::OpenFile(_) => None,
        ClickEvent::RunCommand(cmd) => Some(ResolvedChatClick::RunCommand(cmd.clone())),
        ClickEvent::SuggestCommand(cmd) => Some(ResolvedChatClick::SuggestCommand(cmd.clone())),
        ClickEvent::ChangePage(page) => page
            .trim()
            .parse::<i32>()
            .ok()
            .map(ResolvedChatClick::ChangePage),
    }
}

/// Converts a parsed [`HoverEvent`] into a [`ResolvedChatHover`].
fn resolve_hover_event(hover: &HoverEvent) -> ResolvedChatHover {
    match hover {
        HoverEvent::ShowText(spans) => {
            let lines = split_spans_by_newline(spans)
                .into_iter()
                .map(|line| chat_spans_to_plain_text(&line))
                .collect();
            ResolvedChatHover::ShowText(lines)
        }
        HoverEvent::ShowItem(snbt) => ResolvedChatHover::ShowItem(snbt.clone()),
        HoverEvent::ShowAchievement(id) => ResolvedChatHover::ShowAchievement(id.clone()),
        HoverEvent::ShowEntity(snbt) => ResolvedChatHover::ShowEntity(snbt.clone()),
    }
}

fn locate_visible_chat_row(
    line_count: usize,
    chat_left_gui: f32,
    chat_bottom_gui: f32,
    line_height_gui: f32,
    chat_width_gui: f32,
    mouse_x_gui: f32,
    mouse_y_gui: f32,
) -> Option<(usize, f32)> {
    if line_count == 0
        || !chat_left_gui.is_finite()
        || !chat_bottom_gui.is_finite()
        || !line_height_gui.is_finite()
        || !chat_width_gui.is_finite()
        || !mouse_x_gui.is_finite()
        || !mouse_y_gui.is_finite()
        || line_height_gui <= 0.0
        || chat_width_gui <= 0.0
    {
        return None;
    }

    let rel_x = mouse_x_gui - chat_left_gui;
    if rel_x < 0.0 || rel_x >= chat_width_gui {
        return None;
    }

    for row in 0..line_count {
        let row_bottom = chat_bottom_gui - (row as f32) * line_height_gui;
        let row_top = row_bottom - line_height_gui;
        if mouse_y_gui >= row_top && mouse_y_gui < row_bottom {
            return Some((row, rel_x));
        }
    }

    None
}

fn detect_url_click_at_x(text: &str, bold: bool, span_local_x: f32) -> Option<ResolvedChatClick> {
    if !text.contains("://") || span_local_x < 0.0 {
        return None;
    }

    let mut x = 0.0f32;
    let mut chars = text.char_indices().peekable();
    while let Some(&(start_byte, ch)) = chars.peek() {
        if ch.is_whitespace() {
            x += ascii_char_width(ch, bold) as f32;
            chars.next();
            continue;
        }

        let token_start_x = x;
        let mut end_byte = start_byte;
        while let Some(&(idx, c)) = chars.peek() {
            if c.is_whitespace() {
                break;
            }
            x += ascii_char_width(c, bold) as f32;
            end_byte = idx + c.len_utf8();
            chars.next();
        }

        let raw_token = &text[start_byte..end_byte];
        let trimmed_start = raw_token.trim_start_matches(['(', '[', '{', '<', '"', '\'']);
        let leading_trimmed = &raw_token[..raw_token.len() - trimmed_start.len()];
        let candidate = trimmed_start.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '"', '\'']);

        let url_start_x = token_start_x + measure_str_width(leading_trimmed, bold) as f32;
        let url_end_x = url_start_x + measure_str_width(candidate, bold) as f32;

        if span_local_x >= url_start_x
            && span_local_x < url_end_x
            && validate_chat_url(candidate).is_ok()
        {
            return Some(ResolvedChatClick::OpenUrl(candidate.to_owned()));
        }
    }

    None
}

/// Hit-tests visible [`crate::ChatMessage`] lines laid out bottom-up from `chat_bottom_gui`
/// (index `0` at `[chat_bottom_gui - line_height_gui, chat_bottom_gui)`), using exact vanilla
/// 1.8.9 [`ascii_char_width`] glyph metrics to identify the message row and horizontal span
/// under `(mouse_x_gui, mouse_y_gui)`, and detecting clickable `http`/`https` URLs within the hit span.
pub fn hit_test_visible_chat(
    messages: &[&crate::ChatMessage],
    chat_left_gui: f32,
    chat_bottom_gui: f32,
    line_height_gui: f32,
    chat_width_gui: f32,
    mouse_x_gui: f32,
    mouse_y_gui: f32,
) -> Option<ChatHitResult> {
    let (message_index, rel_x) = locate_visible_chat_row(
        messages.len(),
        chat_left_gui,
        chat_bottom_gui,
        line_height_gui,
        chat_width_gui,
        mouse_x_gui,
        mouse_y_gui,
    )?;

    let message = messages[message_index];
    let mut x_cursor = 0.0f32;
    if !message.interactive_spans.is_empty() {
        for (span_index, span) in message.interactive_spans.iter().enumerate() {
            let span_w = measure_span_width(span) as f32;
            let next_x = x_cursor + span_w;
            if span_w > 0.0 && rel_x < next_x {
                let click = span
                    .click_event
                    .as_ref()
                    .and_then(resolve_click_event)
                    .or_else(|| detect_url_click_at_x(&span.text, span.style.bold, rel_x - x_cursor));
                let hover = span.hover_event.as_ref().map(resolve_hover_event);
                return Some(ChatHitResult {
                    message_index,
                    span_index,
                    text: span.text.clone(),
                    click,
                    hover,
                    insertion: span.insertion.clone(),
                });
            }
            x_cursor = next_x;
        }
        return None;
    }
    for (span_index, span) in message.spans.iter().enumerate() {
        let span_w = measure_str_width(&span.text, span.style.bold) as f32;
        let next_x = x_cursor + span_w;
        if span_w > 0.0 && rel_x < next_x {
            let click = detect_url_click_at_x(&span.text, span.style.bold, rel_x - x_cursor);
            return Some(ChatHitResult {
                message_index,
                span_index,
                text: span.text.clone(),
                click,
                hover: None,
                insertion: None,
            });
        }
        x_cursor = next_x;
    }

    None
}

/// Hit-tests visible [`InteractiveChatLine`]s (carrying full JSON `clickEvent` and `hoverEvent`
/// metadata on each [`ChatSpan`]) laid out bottom-up from `chat_bottom_gui`, using exact vanilla
/// 1.8.9 [`ascii_char_width`] glyph metrics.
#[cfg(test)]
fn hit_test_visible_interactive_chat(
    lines: &[&InteractiveChatLine],
    chat_left_gui: f32,
    chat_bottom_gui: f32,
    line_height_gui: f32,
    chat_width_gui: f32,
    mouse_x_gui: f32,
    mouse_y_gui: f32,
) -> Option<ChatHitResult> {
    let (message_index, rel_x) = locate_visible_chat_row(
        lines.len(),
        chat_left_gui,
        chat_bottom_gui,
        line_height_gui,
        chat_width_gui,
        mouse_x_gui,
        mouse_y_gui,
    )?;

    let line = lines[message_index];
    let mut x_cursor = 0.0f32;
    for (span_index, span) in line.spans.iter().enumerate() {
        let span_w = measure_span_width(span) as f32;
        let next_x = x_cursor + span_w;
        if span_w > 0.0 && rel_x < next_x {
            let click = span
                .click_event
                .as_ref()
                .and_then(resolve_click_event)
                .or_else(|| detect_url_click_at_x(&span.text, span.style.bold, rel_x - x_cursor));
            let hover = span.hover_event.as_ref().map(resolve_hover_event);
            return Some(ChatHitResult {
                message_index,
                span_index,
                text: span.text.clone(),
                click,
                hover,
                insertion: span.insertion.clone(),
            });
        }
        x_cursor = next_x;
    }

    None
}

// =============================================================================
// 4. Click & Hover Action Resolver (GuiScreen.java 1-to-1)
// =============================================================================

/// Reason a `ClickEvent::OpenUrl` target was rejected by the vanilla 1.8.9 URL security check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlRejectReason {
    /// URI has no protocol scheme (e.g. `"example.com"` or `"/etc/passwd"`).
    MissingProtocol,
    /// Protocol scheme is not `"http"` or `"https"` (e.g. `"file"`, `"javascript"`, `"ftp"`).
    UnsupportedProtocol(String),
    /// Malformed URI syntax (whitespace, control characters, empty authority/host).
    InvalidSyntax,
}

/// Validates a URL exactly like `GuiScreen.handleComponentClick`:
/// - Must contain no whitespace or control characters.
/// - Must specify a valid RFC 3986 scheme.
/// - Scheme (case-insensitive) MUST be `"http"` or `"https"` (`GuiScreen.PROTOCOLS`).
/// - Must include `"://"` followed by a non-empty host/authority.
pub fn validate_chat_url(url: &str) -> Result<&str, UrlRejectReason> {
    if url.is_empty()
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
    {
        return Err(UrlRejectReason::InvalidSyntax);
    }

    let Some(colon_idx) = url.find(':') else {
        return Err(UrlRejectReason::MissingProtocol);
    };

    let scheme = &url[..colon_idx];
    if scheme.is_empty() {
        return Err(UrlRejectReason::MissingProtocol);
    }

    let mut scheme_chars = scheme.chars();
    let Some(first) = scheme_chars.next() else {
        return Err(UrlRejectReason::MissingProtocol);
    };
    if !first.is_ascii_alphabetic()
        || !scheme_chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return Err(UrlRejectReason::InvalidSyntax);
    }

    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return Err(UrlRejectReason::UnsupportedProtocol(scheme_lower));
    }

    let after_colon = &url[colon_idx + 1..];
    let Some(after_slashes) = after_colon.strip_prefix("//") else {
        return Err(UrlRejectReason::InvalidSyntax);
    };

    // Authority ends at first '/', '?', or '#'; host must be non-empty.
    let authority_end = after_slashes
        .find(['/', '?', '#'])
        .unwrap_or(after_slashes.len());
    let authority = &after_slashes[..authority_end];
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        // IPv6 literal `[::1]` or `[::1]:8080`
        match host_port.find(']') {
            Some(end) if end > 1 => &host_port[1..end],
            _ => return Err(UrlRejectReason::InvalidSyntax),
        }
    } else {
        host_port.split(':').next().unwrap_or("")
    };

    if host.is_empty() {
        return Err(UrlRejectReason::InvalidSyntax);
    }

    Ok(url)
}

/// Settings and modifier state controlling [`resolve_chat_click`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatClickOptions {
    /// Mirrors `gameSettings.chatLinks` (default: `true`).
    pub chat_links_enabled: bool,
    /// Mirrors `gameSettings.chatLinksPrompt` (default: `true`).
    pub chat_links_prompt: bool,
    /// Mirrors `GuiScreen.isShiftKeyDown()` (default: `false`).
    pub shift_held: bool,
}

impl Default for ChatClickOptions {
    fn default() -> Self {
        Self {
            chat_links_enabled: true,
            chat_links_prompt: true,
            shift_held: false,
        }
    }
}

/// Action outcome produced by [`resolve_chat_click`] (`GuiScreen.handleComponentClick`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatClickOutcome {
    /// No click action triggered (or `chat_links_enabled == false` on an `OpenUrl`).
    None,
    /// `run_command`: send this command/message to the server without adding to sent history.
    SendChat(String),
    /// `suggest_command`: replace the chat input text (`setText(text, true)`).
    FillChatInput(String),
    /// Shift-click with `insertion`: insert at cursor without replacing (`setText(text, false)`).
    InsertChatInput(String),
    /// `open_url` (validated `http`/`https`) with `chat_links_prompt == true`: show confirmation UI.
    PromptOpenUrl(String),
    /// `open_url` (validated `http`/`https`) with `chat_links_prompt == false`: open browser directly.
    OpenUrlDirect(String),
    /// `open_file`: trusted client-local file path (e.g. saved F2 screenshot).
    OpenFile(String),
    /// `change_page`: jump to the 1-based book page number.
    ChangePage(i32),
    /// `open_url` rejected by the vanilla `http`/`https`-only security check.
    RejectedUrl {
        url: String,
        reason: UrlRejectReason,
    },
}

/// Resolves a left-click on `span`, matching `GuiScreen.handleComponentClick(IChatComponent)` 1-to-1.
#[cfg(test)]
fn resolve_chat_click(span: &ChatSpan, options: ChatClickOptions) -> ChatClickOutcome {
    // Exact vanilla priority (`GuiScreen.java` lines 259-263):
    // When Shift is held, ONLY `insertion` is processed; clickEvent is skipped.
    if options.shift_held {
        return match &span.insertion {
            Some(text) => ChatClickOutcome::InsertChatInput(text.clone()),
            None => ChatClickOutcome::None,
        };
    }

    let Some(click) = &span.click_event else {
        return ChatClickOutcome::None;
    };

    match click {
        ClickEvent::OpenUrl(url) => {
            if !options.chat_links_enabled {
                return ChatClickOutcome::None;
            }
            match validate_chat_url(url) {
                Ok(_) if options.chat_links_prompt => ChatClickOutcome::PromptOpenUrl(url.clone()),
                Ok(_) => ChatClickOutcome::OpenUrlDirect(url.clone()),
                Err(reason) => ChatClickOutcome::RejectedUrl {
                    url: url.clone(),
                    reason,
                },
            }
        }
        ClickEvent::OpenFile(path) => ChatClickOutcome::OpenFile(path.clone()),
        ClickEvent::RunCommand(cmd) => ChatClickOutcome::SendChat(cmd.clone()),
        ClickEvent::SuggestCommand(text) => ChatClickOutcome::FillChatInput(text.clone()),
        ClickEvent::ChangePage(page_str) => match page_str.trim().parse::<i32>() {
            Ok(page) => ChatClickOutcome::ChangePage(page),
            Err(_) => ChatClickOutcome::None,
        },
    }
}

/// Options controlling hover tooltip generation (`GuiScreen.handleComponentHover`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChatHoverOptions {
    /// Mirrors `gameSettings.advancedItemTooltips` (`F3+H`).
    /// Required for `HoverEvent::ShowEntity` and adds item ID footer to `HoverEvent::ShowItem`.
    pub advanced_item_tooltips: bool,
}

/// Resolved tooltip ready for `GuiScreen.drawHoveringText`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatHoverTooltip {
    /// Styled spans per tooltip line.
    pub lines: Vec<Vec<ChatSpan>>,
    /// Legacy `§`-formatted string per tooltip line.
    pub formatted_lines: Vec<String>,
    /// Unformatted plain text per tooltip line.
    pub plain_lines: Vec<String>,
    /// Maximum line pixel width using vanilla `ascii.png` widths.
    pub max_width_px: u32,
    /// Total interior tooltip height in GUI pixels (`8`, or `8 + 2 + (n - 1) * 10` for `n > 1`).
    pub height_px: u32,
}

impl ChatHoverTooltip {
    /// Builds a [`ChatHoverTooltip`] from styled lines, computing exact vanilla box metrics.
    pub fn from_styled_lines(lines: Vec<Vec<ChatSpan>>) -> Self {
        let formatted_lines: Vec<String> = lines
            .iter()
            .map(|l| chat_spans_to_formatted_text(l))
            .collect();
        let plain_lines: Vec<String> = lines.iter().map(|l| chat_spans_to_plain_text(l)).collect();
        let max_width_px = lines
            .iter()
            .map(|l| l.iter().map(measure_span_width).sum::<u32>())
            .max()
            .unwrap_or(0);
        let height_px = if lines.len() > 1 {
            8 + 2 + ((lines.len() - 1) as u32) * 10
        } else if lines.len() == 1 {
            8
        } else {
            0
        };
        Self {
            lines,
            formatted_lines,
            plain_lines,
            max_width_px,
            height_px,
        }
    }

    /// Computes clamped `(x, y)` tooltip origin in top-left GUI pixels, matching
    /// `GuiScreen.drawHoveringText` lines 137–150.
    pub fn position_on_screen(
        &self,
        mouse_x: i32,
        mouse_y: i32,
        screen_width: i32,
        screen_height: i32,
    ) -> (i32, i32) {
        let mut x = mouse_x + 12;
        let mut y = mouse_y - 12;
        let w = self.max_width_px as i32;
        let h = self.height_px as i32;
        if x + w > screen_width {
            x -= 28 + w;
        }
        if y + h + 6 > screen_height {
            y = screen_height - h - 6;
        }
        (x, y)
    }
}

/// Metadata for a vanilla 1.8.9 achievement or statistic used by `HoverEvent::ShowAchievement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AchievementStatInfo {
    pub name: String,
    pub description: Option<String>,
    pub is_achievement: bool,
    pub is_special: bool,
}

/// Looks up a built-in vanilla 1.8.9 achievement or statistic by ID (`StatList.getOneShotStat`).
#[cfg(test)]
fn lookup_vanilla_stat(stat_id: &str) -> Option<AchievementStatInfo> {
    let (name, desc, is_achievement, is_special) = match stat_id {
        "achievement.openInventory" => ("Taking Inventory", Some("Press 'E' to open your inventory."), true, false),
        "achievement.mineWood" => ("Getting Wood", Some("Attack a tree until a block of wood pops out"), true, false),
        "achievement.buildWorkBench" => ("Benchmarking", Some("Craft a workbench with four blocks of planks"), true, false),
        "achievement.buildPickaxe" => ("Time to Mine!", Some("Use planks and sticks to make a pickaxe"), true, false),
        "achievement.buildFurnace" => ("Hot Topic", Some("Construct a furnace out of eight stone blocks"), true, false),
        "achievement.acquireIron" => ("Acquire Hardware", Some("Smelt an iron ingot"), true, false),
        "achievement.buildHoe" => ("Time to Farm!", Some("Use planks and sticks to make a hoe"), true, false),
        "achievement.makeBread" => ("Bake Bread", Some("Turn wheat into bread"), true, false),
        "achievement.bakeCake" => ("The Lie", Some("Wheat, sugar, milk and eggs!"), true, false),
        "achievement.buildBetterPickaxe" => ("Getting an Upgrade", Some("Construct a better pickaxe"), true, false),
        "achievement.cookFish" => ("Delicious Fish", Some("Catch and cook fish!"), true, false),
        "achievement.onARail" => ("On A Rail", Some("Travel by minecart at least 1 km from where you started"), true, true),
        "achievement.buildSword" => ("Time to Strike!", Some("Use planks and sticks to make a sword"), true, false),
        "achievement.killEnemy" => ("Monster Hunter", Some("Attack and destroy a monster"), true, false),
        "achievement.killCow" => ("Cow Tipper", Some("Harvest some leather"), true, false),
        "achievement.flyPig" => ("When Pigs Fly", Some("Fly a pig off a cliff"), true, true),
        "achievement.snipeSkeleton" => ("Sniper Duel", Some("Kill a skeleton with an arrow from more than 50 meters"), true, true),
        "achievement.diamonds" => ("DIAMONDS!", Some("Acquire diamonds with your iron tools"), true, false),
        "achievement.diamondsToYou" => ("Diamonds to you!", Some("Throw diamonds at another player."), true, false),
        "achievement.portal" => ("We Need to Go Deeper", Some("Build a portal to the Nether"), true, false),
        "achievement.ghast" => ("Return to Sender", Some("Destroy a Ghast with a fireball"), true, true),
        "achievement.blazeRod" => ("Into Fire", Some("Relieve a Blaze of its rod"), true, false),
        "achievement.potion" => ("Local Brewery", Some("Brew a potion"), true, false),
        "achievement.theEnd" => ("The End?", Some("Locate the End"), true, true),
        "achievement.theEnd2" => ("The End.", Some("Defeat the Ender Dragon"), true, true),
        "achievement.enchantments" => ("Enchanter", Some("Use a book, obsidian and diamonds to construct an enchantment table"), true, false),
        "achievement.overkill" => ("Overkill", Some("Deal nine hearts of damage in a single hit"), true, true),
        "achievement.bookcase" => ("Librarian", Some("Build some bookshelves to improve your enchantment table"), true, false),
        "achievement.breedCow" => ("Repopulation", Some("Breed two cows with wheat"), true, false),
        "achievement.spawnWither" => ("The Beginning?", Some("Spawn the Wither"), true, false),
        "achievement.killWither" => ("The Beginning.", Some("Kill the Wither"), true, false),
        "achievement.fullBeacon" => ("Beaconator", Some("Create a full beacon"), true, true),
        "achievement.exploreAllBiomes" => ("Adventuring Time", Some("Discover all biomes"), true, true),
        "achievement.overpowered" => ("Overpowered", Some("Build a Notch apple"), true, true),
        "stat.playOneMinute" => ("Minutes Played", None, false, false),
        "stat.walkOneCm" => ("Distance Walked", None, false, false),
        "stat.jump" => ("Jumps", None, false, false),
        "stat.deaths" => ("Number of Deaths", None, false, false),
        "stat.mobKills" => ("Mob Kills", None, false, false),
        "stat.playerKills" => ("Player Kills", None, false, false),
        _ => return None,
    };

    Some(AchievementStatInfo {
        name: name.to_owned(),
        description: desc.map(str::to_owned),
        is_achievement,
        is_special,
    })
}

/// Resolves the hover tooltip lines for a hovered [`ChatSpan`], matching
/// `GuiScreen.handleComponentHover` using built-in vanilla 1.8.9 achievement/stat definitions.
#[cfg(test)]
fn resolve_chat_hover(span: &ChatSpan, options: ChatHoverOptions) -> Option<ChatHoverTooltip> {
    resolve_chat_hover_with_lookup(span, options, lookup_vanilla_stat)
}

/// Like [`resolve_chat_hover`], accepting a custom achievement/statistic lookup closure.
#[cfg(test)]
fn resolve_chat_hover_with_lookup<F>(
    span: &ChatSpan,
    options: ChatHoverOptions,
    stat_lookup: F,
) -> Option<ChatHoverTooltip>
where
    F: Fn(&str) -> Option<AchievementStatInfo>,
{
    let hover = span.hover_event.as_ref()?;

    match hover {
        HoverEvent::ShowText(spans) => {
            let lines = split_spans_by_newline(spans);
            if lines.is_empty() {
                None
            } else {
                Some(ChatHoverTooltip::from_styled_lines(lines))
            }
        }
        HoverEvent::ShowItem(snbt) => {
            let lines = build_show_item_tooltip(snbt, options.advanced_item_tooltips);
            Some(ChatHoverTooltip::from_styled_lines(lines))
        }
        HoverEvent::ShowAchievement(stat_id) => {
            let lines = build_show_achievement_tooltip(stat_id, &stat_lookup);
            Some(ChatHoverTooltip::from_styled_lines(lines))
        }
        HoverEvent::ShowEntity(snbt) => {
            if !options.advanced_item_tooltips {
                return None;
            }
            let lines = build_show_entity_tooltip(snbt);
            Some(ChatHoverTooltip::from_styled_lines(lines))
        }
    }
}

/// Splits a sequence of [`ChatSpan`]s on literal `'\n'` characters into tooltip lines,
/// matching Guava `Splitter.on('\n').splitToList(...)` in `GuiScreen.handleComponentHover`.
fn split_spans_by_newline(spans: &[ChatSpan]) -> Vec<Vec<ChatSpan>> {
    if spans.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<Vec<ChatSpan>> = vec![Vec::new()];
    for span in spans {
        let mut parts = span.text.split('\n');
        if let Some(first) = parts.next() {
            if !first.is_empty() {
                let mut s = span.clone();
                s.text = first.to_owned();
                lines.last_mut().unwrap().push(s);
            }
        }
        for part in parts {
            lines.push(Vec::new());
            if !part.is_empty() {
                let mut s = span.clone();
                s.text = part.to_owned();
                lines.last_mut().unwrap().push(s);
            }
        }
    }
    lines
}

#[cfg(test)]
fn parse_snbt_i64(val: &valkyria_nbt::NbtTag) -> Option<i64> {
    if let Some(v) = val.as_i64_lossy() {
        return Some(v);
    }
    let valkyria_nbt::NbtTag::String(raw) = val else {
        return None;
    };
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_suffix(['b', 'B', 's', 'S', 'l', 'L'])
        .unwrap_or(trimmed);
    stripped.parse::<i64>().ok()
}

#[cfg(test)]
fn parse_snbt_f64(val: &valkyria_nbt::NbtTag) -> Option<f64> {
    if let Some(v) = valkyria_nbt::snbt::nbt_tag_as_f64(val) {
        return Some(v);
    }
    let valkyria_nbt::NbtTag::String(raw) = val else {
        return None;
    };
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_suffix(['f', 'F', 'd', 'D', 'b', 'B', 's', 'S', 'l', 'L'])
        .unwrap_or(trimmed);
    stripped.parse::<f64>().ok()
}

#[cfg(test)]
fn parse_snbt_bool(val: &valkyria_nbt::NbtTag) -> bool {
    if let Some(v) = val.as_i64_lossy() {
        return v != 0;
    }
    let valkyria_nbt::NbtTag::String(raw) = val else {
        return false;
    };
    let t = raw.trim();
    if t.eq_ignore_ascii_case("true") {
        return true;
    }
    if t.eq_ignore_ascii_case("false") {
        return false;
    }
    parse_snbt_i64(val).unwrap_or(0) != 0
}

#[cfg(test)]
fn format_roman_level(lvl: i64) -> String {
    match lvl {
        1 => "I".to_owned(),
        2 => "II".to_owned(),
        3 => "III".to_owned(),
        4 => "IV".to_owned(),
        5 => "V".to_owned(),
        6 => "VI".to_owned(),
        7 => "VII".to_owned(),
        8 => "VIII".to_owned(),
        9 => "IX".to_owned(),
        10 => "X".to_owned(),
        other => format!("enchantment.level.{other}"),
    }
}

#[cfg(test)]
fn lookup_189_enchantment(id: i64) -> Option<(&'static str, i64)> {
    Some(match id {
        0 => ("Protection", 4),
        1 => ("Fire Protection", 4),
        2 => ("Feather Falling", 4),
        3 => ("Blast Protection", 4),
        4 => ("Projectile Protection", 4),
        5 => ("Respiration", 3),
        6 => ("Aqua Affinity", 1),
        7 => ("Thorns", 3),
        8 => ("Depth Strider", 3),
        16 => ("Sharpness", 5),
        17 => ("Smite", 5),
        18 => ("Bane of Arthropods", 5),
        19 => ("Knockback", 2),
        20 => ("Fire Aspect", 2),
        21 => ("Looting", 3),
        32 => ("Efficiency", 5),
        33 => ("Silk Touch", 1),
        34 => ("Unbreaking", 3),
        35 => ("Fortune", 3),
        48 => ("Power", 5),
        49 => ("Punch", 2),
        50 => ("Flame", 1),
        51 => ("Infinity", 1),
        61 => ("Luck of the Sea", 3),
        62 => ("Lure", 3),
        _ => return None,
    })
}

#[cfg(test)]
fn item_rarity_color(item_id: &str, damage: i64, is_enchanted: bool) -> SpanColor {
    let bare = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    // Base rarity tier: 0 = Common (White), 1 = Uncommon (Yellow), 2 = Rare (Aqua), 3 = Epic (LightPurple)
    let base_tier: u8 = match bare {
        "golden_apple" if damage >= 1 => 3,
        "golden_apple" => 2,
        "beacon" => 2,
        "nether_star" | "experience_bottle" | "enchanted_book" | "skull" => 1,
        name if name.starts_with("record_") => 2,
        _ => 0,
    };
    // Vanilla Item.getRarity(ItemStack): enchanted items upgrade Common/Uncommon -> Rare (2), Rare -> Epic (3).
    let effective = if is_enchanted {
        match base_tier {
            0 | 1 => 2,
            2 => 3,
            other => other,
        }
    } else {
        base_tier
    };
    match effective {
        1 => SpanColor::Yellow,
        2 => SpanColor::Aqua,
        3 => SpanColor::LightPurple,
        _ => SpanColor::White,
    }
}

#[cfg(test)]
fn attribute_display_name(attr: &str) -> &str {
    match attr {
        "generic.attackDamage" => "Attack Damage",
        "generic.maxHealth" => "Max Health",
        "generic.followRange" => "Follow Range",
        "generic.knockbackResistance" => "Knockback Resistance",
        "generic.movementSpeed" => "Speed",
        other => other,
    }
}

#[cfg(test)]
fn format_attr_number(val: f64) -> String {
    let rounded = (val * 100.0).round() / 100.0;
    if (rounded - rounded.trunc()).abs() < 1e-9 {
        format!("{}", rounded as i64)
    } else {
        let s = format!("{rounded:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

#[cfg(test)]
fn append_enchantment_lines(list: &[valkyria_nbt::NbtTag], lines: &mut Vec<Vec<ChatSpan>>) {
    for entry in list {
        let valkyria_nbt::NbtTag::Compound(comp) = entry else {
            continue;
        };
        let Some(id) = comp.get("id").and_then(parse_snbt_i64) else {
            continue;
        };
        let lvl = comp.get("lvl").and_then(parse_snbt_i64).unwrap_or(1);
        let Some((name, max_lvl)) = lookup_189_enchantment(id) else {
            continue;
        };
        let text = if max_lvl == 1 && lvl == 1 {
            name.to_owned()
        } else {
            format!("{name} {}", format_roman_level(lvl))
        };
        lines.push(vec![ChatSpan::styled(
            text,
            SpanStyle::with_color(SpanColor::Gray),
        )]);
    }
}

#[cfg(test)]
fn build_show_item_tooltip(snbt: &str, advanced: bool) -> Vec<Vec<ChatSpan>> {
    let Ok(root) = valkyria_nbt::snbt::parse_snbt_compound(snbt) else {
        return vec![vec![ChatSpan::styled(
            "Invalid Item!",
            SpanStyle::with_color(SpanColor::Red),
        )]];
    };

    let Some(item_id) = root.get_string("id") else {
        return vec![vec![ChatSpan::styled(
            "Invalid Item!",
            SpanStyle::with_color(SpanColor::Red),
        )]];
    };

    let damage = root.get("Damage").and_then(parse_snbt_i64).unwrap_or(0);
    let tag = root.get_compound("tag");
    let hide_flags = tag
        .and_then(|t| t.get("HideFlags"))
        .and_then(parse_snbt_i64)
        .unwrap_or(0);

    let ench_list = tag.and_then(|t| t.get_list("ench"));
    let stored_ench_list = tag.and_then(|t| t.get_list("StoredEnchantments"));
    let is_enchanted = ench_list.is_some_and(|l| !l.is_empty());
    let rarity_color = item_rarity_color(item_id, damage, is_enchanted);

    let mut lines: Vec<Vec<ChatSpan>> = Vec::new();

    let display = tag.and_then(|t| t.get_compound("display"));

    let custom_name = display.and_then(|d| d.get_string("Name"));

    if let Some(name) = custom_name {
        // Custom display names render italicized with rarity color in vanilla ItemStack.getTooltip unless reset.
        let mut base = InheritedStyle::default();
        base.style.color = rarity_color;
        base.style.italic = true;
        lines.push(parse_legacy_interactive(name, &base));
    } else {
        lines.push(vec![ChatSpan::styled(
            format_item_id_fallback(item_id),
            SpanStyle::with_color(rarity_color),
        )]);
    }

    // StoredEnchantments (ItemEnchantedBook.addInformation, hidden by HideFlags & 32)
    if (hide_flags & 32) == 0
        && let Some(stored) = stored_ench_list
    {
        append_enchantment_lines(stored, &mut lines);
    }

    // Applied enchantments (`tag.ench`, hidden by HideFlags & 1)
    if (hide_flags & 1) == 0
        && let Some(ench) = ench_list
    {
        append_enchantment_lines(ench, &mut lines);
    }

    if let Some(lore) = display.and_then(|d| d.get_list("Lore")) {
        for entry in lore {
            if let valkyria_nbt::NbtTag::String(text) = entry {
                // Vanilla ItemStack.getTooltip prefixes lore with DarkPurple + Italic.
                let mut base = InheritedStyle::default();
                base.style.color = SpanColor::DarkPurple;
                base.style.italic = true;
                lines.push(parse_legacy_interactive(text, &base));
            }
        }
    }

    // Custom AttributeModifiers (`tag.AttributeModifiers`, hidden by HideFlags & 2)
    if (hide_flags & 2) == 0
        && let Some(attr_list) = tag.and_then(|t| t.get_list("AttributeModifiers"))
    {
        let mut attr_lines: Vec<Vec<ChatSpan>> = Vec::new();
        for entry in attr_list {
            let valkyria_nbt::NbtTag::Compound(comp) = entry else {
                continue;
            };
            let Some(attr_name) = comp.get_string("AttributeName") else {
                continue;
            };
            let Some(amount) = comp.get("Amount").and_then(parse_snbt_f64) else {
                continue;
            };
            let op = comp.get("Operation").and_then(parse_snbt_i64).unwrap_or(0);
            let display_val = if op == 1 || op == 2 {
                amount * 100.0
            } else {
                amount
            };
            let suffix = if op == 1 || op == 2 { "%" } else { "" };
            let label = attribute_display_name(attr_name);
            if amount > 0.0 {
                attr_lines.push(vec![ChatSpan::styled(
                    format!("+{}{suffix} {label}", format_attr_number(display_val)),
                    SpanStyle::with_color(SpanColor::Blue),
                )]);
            } else if amount < 0.0 {
                attr_lines.push(vec![ChatSpan::styled(
                    format!("-{}{suffix} {label}", format_attr_number(-display_val)),
                    SpanStyle::with_color(SpanColor::Red),
                )]);
            }
        }
        if !attr_lines.is_empty() {
            lines.push(Vec::new());
            lines.extend(attr_lines);
        }
    }

    // Unbreakable (`tag.Unbreakable`, hidden by HideFlags & 4)
    if (hide_flags & 4) == 0
        && tag
            .and_then(|t| t.get("Unbreakable"))
            .is_some_and(parse_snbt_bool)
    {
        lines.push(vec![ChatSpan::styled(
            "Unbreakable",
            SpanStyle::with_color(SpanColor::Blue),
        )]);
    }

    if advanced {
        lines.push(vec![ChatSpan::styled(
            item_id,
            SpanStyle::with_color(SpanColor::DarkGray),
        )]);
    }

    lines
}

#[cfg(test)]
fn format_item_id_fallback(item_id: &str) -> String {
    let bare = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    bare.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut word = first.to_uppercase().to_string();
                    word.push_str(chars.as_str());
                    word
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
fn build_show_achievement_tooltip<F>(stat_id: &str, lookup: &F) -> Vec<Vec<ChatSpan>>
where
    F: Fn(&str) -> Option<AchievementStatInfo>,
{
    let Some(info) = lookup(stat_id) else {
        return vec![vec![ChatSpan::styled(
            "Invalid statistic/achievement!",
            SpanStyle::with_color(SpanColor::Red),
        )]];
    };

    let name_color = if !info.is_achievement {
        SpanColor::White
    } else if info.is_special {
        SpanColor::DarkPurple
    } else {
        SpanColor::Green
    };

    let mut type_style = SpanStyle::plain();
    type_style.italic = true;

    let mut lines = vec![
        vec![ChatSpan::styled(info.name, SpanStyle::with_color(name_color))],
        vec![ChatSpan::styled(
            if info.is_achievement {
                "Achievement"
            } else {
                "Statistic"
            },
            type_style,
        )],
    ];

    if let Some(desc) = info.description {
        let base = InheritedStyle {
            style: SpanStyle::with_color(SpanColor::Gray),
            ..Default::default()
        };
        let desc_spans = parse_legacy_interactive(&desc, &base);
        for wrapped_line in wrap_interactive_spans(&desc_spans, ACHIEVEMENT_TOOLTIP_WRAP_WIDTH) {
            lines.push(wrapped_line.spans);
        }
    }

    lines
}

#[cfg(test)]
fn build_show_entity_tooltip(snbt: &str) -> Vec<Vec<ChatSpan>> {
    let Ok(root) = valkyria_nbt::snbt::parse_snbt_compound(snbt) else {
        return vec![vec![ChatSpan::styled(
            "Invalid Entity!",
            SpanStyle::with_color(SpanColor::Red),
        )]];
    };

    let mut lines = Vec::new();
    let name = root.get_string("name").unwrap_or("");
    lines.push(parse_legacy_interactive(name, &InheritedStyle::default()));

    if let Some(entity_type) = root.get_string("type") {
        lines.push(vec![ChatSpan::plain(format!("Type: {entity_type}"))]);
    }

    let id = root.get_string("id").unwrap_or("");
    lines.push(vec![ChatSpan::plain(id)]);
    lines
}

// =============================================================================
// Internal Zero-Dependency RFC 8259 JSON Parser (Bounded Depth)
// =============================================================================

const MAX_PARSE_DEPTH: usize = 64;

#[derive(Debug, Clone)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_string_loose(&self) -> Option<String> {
        match self {
            Self::String(s) => Some(s.clone()),
            Self::Number(n) => Some(n.clone()),
            Self::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
            _ => None,
        }
    }

    fn as_bool_loose(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
            Self::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&Vec<JsonValue>> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }

    fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Object(o) => Some(o),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn parse(input: &'a str) -> Result<JsonValue, ()> {
        let mut p = Self {
            src: input,
            bytes: input.as_bytes(),
            pos: 0,
        };
        p.skip_ws();
        let val = p.parse_value(0)?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(());
        }
        Ok(val)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, ()> {
        if depth > MAX_PARSE_DEPTH {
            return Err(());
        }
        self.skip_ws();
        match self.peek().ok_or(())? {
            b'"' => self.parse_string().map(JsonValue::String),
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b't' => self.consume_literal(b"true", JsonValue::Bool(true)),
            b'f' => self.consume_literal(b"false", JsonValue::Bool(false)),
            b'n' => self.consume_literal(b"null", JsonValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(()),
        }
    }

    fn consume_literal(&mut self, lit: &[u8], val: JsonValue) -> Result<JsonValue, ()> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(())
        }
    }

    fn parse_number(&mut self) -> Result<JsonValue, ()> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(()),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        Ok(JsonValue::Number(self.src[start..self.pos].to_owned()))
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        if self.peek() != Some(b'"') {
            return Err(());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.peek().ok_or(())?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes[self.pos..].starts_with(b"\\u") {
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if (0xDC00..=0xDFFF).contains(&low) {
                                    let combined = 0x10000
                                        + (((code as u32 - 0xD800) << 10)
                                            | (low as u32 - 0xDC00));
                                    out.push(char::from_u32(combined).ok_or(())?);
                                } else {
                                    return Err(());
                                }
                            } else {
                                return Err(());
                            }
                        } else {
                            out.push(char::from_u32(code as u32).ok_or(())?);
                        }
                    }
                    _ => return Err(()),
                }
            } else if b < 0x20 {
                return Err(());
            } else {
                let ch = self.src[self.pos..].chars().next().ok_or(())?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(())
    }

    fn parse_hex4(&mut self) -> Result<u16, ()> {
        if self.pos + 4 > self.bytes.len() {
            return Err(());
        }
        let hex = &self.src[self.pos..self.pos + 4];
        self.pos += 4;
        u16::from_str_radix(hex, 16).map_err(|_| ())
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, ()> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => return Err(()),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, ()> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(());
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(map));
                }
                _ => return Err(()),
            }
        }
    }
}

// =============================================================================
// Unit Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    // -------------------------------------------------------------------------
    // 1. Tab-Complete Controller (`GuiChat.java` 1-to-1)
    // -------------------------------------------------------------------------

    #[test]
    fn tab_complete_empty_prefix_sends_nothing() {
        let mut ctrl = TabCompleteController::new();
        let mut input = ChatInputState::new();
        assert_eq!(
            ctrl.autocomplete_player_names(&mut input, Some(BlockPos::new(10, 64, -5))),
            TabCompleteAction::None
        );
        assert!(!ctrl.is_waiting());
        assert!(!ctrl.has_matches());
    }

    #[test]
    fn tab_complete_extracts_prefix_up_to_cursor_with_target_block() {
        let mut ctrl = TabCompleteController::new();
        let mut input = ChatInputState::with_text("/setblock ~ ~ ~ sto extra_after_cursor");
        input.set_cursor(19); // right after "sto"

        let target = Some(BlockPos::new(100, 70, -42));
        let action = ctrl.autocomplete_player_names(&mut input, target);
        assert_eq!(
            action,
            TabCompleteAction::SendPacket(C14PacketTabComplete {
                text: "/setblock ~ ~ ~ sto".to_owned(),
                target_block: target,
            })
        );
        assert!(ctrl.is_waiting());

        // Single match expands via common prefix without printing a suggestion list
        let resp = ctrl.on_autocomplete_response(
            &S3APacketTabComplete(vec!["minecraft:stone".to_owned()]),
            &mut input,
        );
        assert_eq!(
            resp,
            TabCompleteResponse::ExpandedCommonPrefix {
                inserted: "minecraft:stone".to_owned()
            }
        );
        assert_eq!(input.text(), "/setblock ~ ~ ~ minecraft:stone extra_after_cursor");
        assert_eq!(input.cursor(), 31);
        assert!(!ctrl.is_waiting());
    }

    #[test]
    fn tab_complete_common_prefix_then_cycle_and_print_suggestions() {
        let mut ctrl = TabCompleteController::new();
        let mut input = ChatInputState::with_text("/tp S");

        // 1st Tab: sends C14("/tp S")
        assert_eq!(
            ctrl.autocomplete_player_names(&mut input, None),
            TabCompleteAction::SendPacket(C14PacketTabComplete {
                text: "/tp S".to_owned(),
                target_block: None,
            })
        );

        // Server replies ["Steve", "Stewart"] -> common prefix "Ste" > "S" -> expands to "/tp Ste"
        assert_eq!(
            ctrl.on_autocomplete_response(
                &S3APacketTabComplete(vec!["Steve".to_owned(), "Stewart".to_owned()]),
                &mut input,
            ),
            TabCompleteResponse::ExpandedCommonPrefix {
                inserted: "Ste".to_owned(),
            }
        );
        assert_eq!(input.text(), "/tp Ste");
        assert!(!ctrl.has_matches());

        // 2nd Tab: sends C14("/tp Ste")
        assert_eq!(
            ctrl.autocomplete_player_names(&mut input, None),
            TabCompleteAction::SendPacket(C14PacketTabComplete {
                text: "/tp Ste".to_owned(),
                target_block: None,
            })
        );

        // Server replies ["Steve", "Stewart"] -> common prefix "Ste" == current word -> cycles!
        assert_eq!(
            ctrl.on_autocomplete_response(
                &S3APacketTabComplete(vec!["Steve".to_owned(), "Stewart".to_owned()]),
                &mut input,
            ),
            TabCompleteResponse::Applied {
                inserted: "Steve".to_owned(),
                suggestion_chat_line: Some(SuggestionChatLine {
                    text: "Steve, Stewart".to_owned(),
                    line_id: AUTOCOMPLETE_CHAT_LINE_ID,
                }),
            }
        );
        assert_eq!(input.text(), "/tp Steve");
        assert!(ctrl.has_matches());

        // 3rd Tab: cycles locally to "Stewart" without sending C14
        assert_eq!(
            ctrl.autocomplete_player_names(&mut input, None),
            TabCompleteAction::Cycled {
                inserted: "Stewart".to_owned(),
                suggestion_chat_line: Some(SuggestionChatLine {
                    text: "Steve, Stewart".to_owned(),
                    line_id: AUTOCOMPLETE_CHAT_LINE_ID,
                }),
            }
        );
        assert_eq!(input.text(), "/tp Stewart");

        // 4th Tab: wraps back to "Steve"
        assert_eq!(
            ctrl.autocomplete_player_names(&mut input, None),
            TabCompleteAction::Cycled {
                inserted: "Steve".to_owned(),
                suggestion_chat_line: Some(SuggestionChatLine {
                    text: "Steve, Stewart".to_owned(),
                    line_id: AUTOCOMPLETE_CHAT_LINE_ID,
                }),
            }
        );
        assert_eq!(input.text(), "/tp Steve");
    }

    #[test]
    fn tab_complete_after_trailing_space_preserves_space_and_resets_on_typing() {
        let mut ctrl = TabCompleteController::new();
        let mut input = ChatInputState::with_text("/msg ");

        // Trailing space: word_start == cursor (5), so "/msg " stays intact
        assert_eq!(input.word_start_before_cursor(), 5);
        assert_eq!(
            ctrl.autocomplete_player_names(&mut input, None),
            TabCompleteAction::SendPacket(C14PacketTabComplete {
                text: "/msg ".to_owned(),
                target_block: None,
            })
        );

        let resp = ctrl.on_autocomplete_response(
            &S3APacketTabComplete(vec!["Alex".to_owned(), "Bob".to_owned()]),
            &mut input,
        );
        assert_eq!(
            resp,
            TabCompleteResponse::Applied {
                inserted: "Alex".to_owned(),
                suggestion_chat_line: Some(SuggestionChatLine {
                    text: "Alex, Bob".to_owned(),
                    line_id: 1,
                }),
            }
        );
        assert_eq!(input.text(), "/msg Alex");

        // User types a space -> resets cycling cleanly
        assert!(ctrl.handle_typed_char(&mut input, ' '));
        assert_eq!(input.text(), "/msg Alex ");
        assert!(!ctrl.has_matches());
        assert!(!ctrl.is_waiting());

        // Next Tab sends a fresh C14 request for "/msg Alex "
        assert_eq!(
            ctrl.autocomplete_player_names(&mut input, None),
            TabCompleteAction::SendPacket(C14PacketTabComplete {
                text: "/msg Alex ".to_owned(),
                target_block: None,
            })
        );

        // User types 'h' BEFORE S3A arrives -> stale S3A is ignored!
        assert!(ctrl.handle_typed_char(&mut input, 'h'));
        assert!(!ctrl.is_waiting());
        assert_eq!(
            ctrl.on_autocomplete_response(
                &S3APacketTabComplete(vec!["stale".to_owned()]),
                &mut input,
            ),
            TabCompleteResponse::Ignored
        );
        assert_eq!(input.text(), "/msg Alex h");
    }

    #[test]
    fn tab_complete_respects_100_char_cap_and_filters_disallowed_chars() {
        let mut input = ChatInputState::with_text(&"a".repeat(95));
        let inserted = input.write_text("§c1234567890\n");
        // '§' and '\n' filtered out, only 5 chars fit (`c1234`)
        assert_eq!(inserted, "c1234");
        assert_eq!(input.char_len(), CHAT_INPUT_MAX_LEN);
    }

    // -------------------------------------------------------------------------
    // 2. Interactive JSON Chat Parser (`ClickEvent`, `HoverEvent`, inheritance)
    // -------------------------------------------------------------------------

    #[test]
    fn parse_interactive_json_extracts_all_click_and_hover_events_with_inheritance() {
        let json = r#"{
            "text": "[INFO] ",
            "color": "gold",
            "insertion": "@admin",
            "extra": [
                {
                    "text": "Visit Site",
                    "color": "aqua",
                    "underlined": true,
                    "clickEvent": { "action": "open_url", "value": "https://hypixel.net" },
                    "hoverEvent": {
                        "action": "show_text",
                        "value": {
                            "text": "Line 1\n",
                            "color": "yellow",
                            "extra": [{ "text": "Line 2", "color": "gray" }]
                        }
                    },
                    "extra": [{ "text": " (now)" }]
                },
                {
                    "text": " [Play]",
                    "color": "green",
                    "clickEvent": { "action": "run_command", "value": "/play bedwars" }
                },
                {
                    "text": " [Msg]",
                    "color": "yellow",
                    "clickEvent": { "action": "suggest_command", "value": "/msg Notch " }
                },
                {
                    "text": " [P2]",
                    "clickEvent": { "action": "change_page", "value": "2" }
                },
                {
                    "text": " [BlockedFile]",
                    "clickEvent": { "action": "open_file", "value": "/etc/passwd" }
                }
            ]
        }"#;

        let spans = parse_interactive_chat_json(json);
        assert_eq!(
            chat_spans_to_plain_text(&spans),
            "[INFO] Visit Site (now) [Play] [Msg] [P2] [BlockedFile]"
        );

        // Span 0: "[INFO] "
        assert_eq!(spans[0].text, "[INFO] ");
        assert_eq!(spans[0].style.color, SpanColor::Gold);
        assert_eq!(spans[0].insertion.as_deref(), Some("@admin"));
        assert!(spans[0].click_event.is_none());

        // Span 1: "Visit Site (now)" (child inherited Aqua + Underlined + click + hover + insertion -> merged!)
        assert_eq!(spans[1].text, "Visit Site (now)");
        assert_eq!(spans[1].style.color, SpanColor::Aqua);
        assert!(spans[1].style.underlined);
        assert_eq!(
            spans[1].click_event,
            Some(ClickEvent::OpenUrl("https://hypixel.net".to_owned()))
        );
        assert_eq!(spans[1].insertion.as_deref(), Some("@admin"));
        match &spans[1].hover_event {
            Some(HoverEvent::ShowText(hover_spans)) => {
                assert_eq!(chat_spans_to_plain_text(hover_spans), "Line 1\nLine 2");
                assert_eq!(hover_spans[0].style.color, SpanColor::Yellow);
                assert_eq!(hover_spans[1].style.color, SpanColor::Gray);
            }
            other => panic!("expected ShowText, got {other:?}"),
        }

        // Span 2: " [Play]"
        assert_eq!(
            spans[2].click_event,
            Some(ClickEvent::RunCommand("/play bedwars".to_owned()))
        );

        // Span 3: " [Msg]"
        assert_eq!(
            spans[3].click_event,
            Some(ClickEvent::SuggestCommand("/msg Notch ".to_owned()))
        );

        // Span 4: " [P2]"
        assert_eq!(
            spans[4].click_event,
            Some(ClickEvent::ChangePage("2".to_owned()))
        );

        // Span 5: " [BlockedFile]" -> open_file is NOT allowed in chat JSON!
        assert_eq!(spans[5].text, " [BlockedFile]");
        assert_eq!(spans[5].click_event, None);
    }

    #[test]
    fn parse_interactive_json_item_and_achievement_translate_components() {
        let json = r#"{
            "translate": "chat.type.achievement",
            "with": [
                "Steve",
                {
                    "translate": "chat.square_brackets",
                    "color": "green",
                    "hoverEvent": {
                        "action": "show_achievement",
                        "value": "achievement.mineWood"
                    },
                    "with": ["Getting Wood"]
                }
            ]
        }"#;

        let spans = parse_interactive_chat_json(json);
        assert_eq!(
            chat_spans_to_plain_text(&spans),
            "Steve has just earned the achievement [Getting Wood]"
        );
        assert!(spans[0].hover_event.is_none());
        assert_eq!(spans[1].text, "[Getting Wood]");
        assert_eq!(
            spans[1].hover_event,
            Some(HoverEvent::ShowAchievement("achievement.mineWood".to_owned()))
        );

        let item_json = r#"{
            "text": "[Excalibur]",
            "color": "aqua",
            "hoverEvent": {
                "action": "show_item",
                "value": "{id:\"minecraft:diamond_sword\",Count:1b,tag:{display:{Name:\"§bExcalibur\",Lore:[0:\"§7Sharpness V\",1:\"§6Mythic\"]}}}"
            }
        }"#;
        let item_spans = parse_interactive_chat_json(item_json);
        assert_eq!(item_spans.len(), 1);
        assert!(matches!(item_spans[0].hover_event, Some(HoverEvent::ShowItem(_))));
    }

    // -------------------------------------------------------------------------
    // 3. Chat Hit-Testing (`GuiNewChat.getChatComponent` 1-to-1)
    // -------------------------------------------------------------------------

    #[test]
    fn hit_test_exact_vanilla_ascii_widths_and_span_boundaries() {
        // Build line 0: "ii" (2+2=4px), " " (4px), "@W" (7+6=13px, bold => 8+7=15px)
        let spans = vec![
            ChatSpan::plain("ii").with_click(ClickEvent::RunCommand("/one".to_owned())),
            ChatSpan::plain(" "),
            ChatSpan::styled(
                "@W",
                SpanStyle {
                    bold: true,
                    ..SpanStyle::plain()
                },
            )
            .with_click(ClickEvent::OpenUrl("https://example.com".to_owned())),
        ];
        assert_eq!(measure_span_width(&spans[0]), 4);
        assert_eq!(measure_span_width(&spans[1]), 4);
        assert_eq!(measure_span_width(&spans[2]), 15);

        let lines = vec![InteractiveChatLine::new(spans)];
        let layout = ChatHitTestLayout {
            chat_open: true,
            scale_factor: 1,
            chat_scale: 1.0,
            chat_width: 320,
            chat_height: 180,
            scroll_pos: 0,
        };

        // Origin in LWJGL bottom-up pixels at scale_factor=1 is (3, 27).
        // local_x = 0..=3 -> span 0 ("ii")
        let hit0 = hit_test_chat_component(&lines, 3 + 0, 27 + 0, &layout).unwrap();
        assert_eq!(hit0.span_index, 0);
        assert_eq!(hit0.span.text, "ii");
        assert_eq!((hit0.span_x_start, hit0.span_x_end), (0, 4));

        let hit0_last = hit_test_chat_component(&lines, 3 + 3, 27 + 8, &layout).unwrap();
        assert_eq!(hit0_last.span_index, 0);

        // local_x = 4..=7 -> span 1 (" ")
        let hit1 = hit_test_chat_component(&lines, 3 + 4, 27 + 4, &layout).unwrap();
        assert_eq!(hit1.span_index, 1);
        assert_eq!(hit1.span.text, " ");

        // local_x = 8..=22 -> span 2 ("@W" bold, width 15)
        let hit2_first = hit_test_chat_component(&lines, 3 + 8, 27 + 4, &layout).unwrap();
        assert_eq!(hit2_first.span_index, 2);
        assert_eq!(hit2_first.span.text, "@W");
        assert_eq!((hit2_first.span_x_start, hit2_first.span_x_end), (8, 23));

        let hit2_last = hit_test_chat_component(&lines, 3 + 22, 27 + 4, &layout).unwrap();
        assert_eq!(hit2_last.span_index, 2);

        // local_x = 23 -> past end of text -> None
        assert!(hit_test_chat_component(&lines, 3 + 23, 27 + 4, &layout).is_none());

        // Below chat box (mouse_y = 26 -> local_y = -1) -> None
        assert!(hit_test_chat_component(&lines, 3 + 0, 26, &layout).is_none());

        // Left of chat box (mouse_x = 2 -> local_x = -1) -> None
        assert!(hit_test_chat_component(&lines, 2, 27, &layout).is_none());

        // Above line 0 when only 1 line exists (mouse_y = 27 + 9 -> row 1 >= 1) -> None
        assert!(hit_test_chat_component(&lines, 3 + 0, 27 + 9, &layout).is_none());

        // Closed chat always returns None
        let closed = ChatHitTestLayout {
            chat_open: false,
            ..layout
        };
        assert!(hit_test_chat_component(&lines, 3 + 0, 27 + 0, &closed).is_none());
    }

    #[test]
    fn hit_test_scroll_offset_scale_factor_chat_scale_and_top_left_conversion() {
        // 5 lines newest-first: line 0 is newest ("L0"), line 4 is oldest ("L4")
        let lines: Vec<InteractiveChatLine> = (0..5)
            .map(|i| {
                InteractiveChatLine::new(vec![
                    ChatSpan::plain(format!("Line{i}"))
                        .with_click(ClickEvent::RunCommand(format!("/cmd{i}"))),
                ])
            })
            .collect();

        // scale_factor = 2, chat_scale = 0.5, scroll_pos = 2
        // Visible rows: row 0 -> line_index 2 ("Line2"), row 1 -> line_index 3 ("Line3")
        let layout = ChatHitTestLayout {
            chat_open: true,
            scale_factor: 2,
            chat_scale: 0.5,
            chat_width: 320,
            chat_height: 27, // 3 visible rows (27 / 9 = 3)
            scroll_pos: 2,
        };

        // Want local_x = 6, local_y = 10 (row 1 -> line_index 1 + 2 = 3 = "Line3"):
        // gui_x = 3 + 6*0.5 = 6 -> fb_x = 6 * 2 = 12
        // gui_y = 27 + 10*0.5 = 32 -> fb_y_bottom = 32 * 2 = 64
        let hit = hit_test_chat_component(&lines, 12, 64, &layout).unwrap();
        assert_eq!(hit.visible_row, 1);
        assert_eq!(hit.line_index, 3);
        assert_eq!(hit.span.text, "Line3");
        assert_eq!(
            hit.span.click_event,
            Some(ClickEvent::RunCommand("/cmd3".to_owned()))
        );

        // Equivalent top-left coordinate on a 720px tall display:
        // y_top = 720 - 1 - 64 = 655
        let hit_top = hit_test_chat_component_top_left(&lines, 12, 655, 720, &layout).unwrap();
        assert_eq!(hit_top, hit);
    }

    #[test]
    fn wrap_interactive_spans_preserves_events_for_hit_testing() {
        let json = r#"{
            "text": "Prefix ",
            "extra": [{
                "text": "Click this very long link text",
                "color": "aqua",
                "clickEvent": { "action": "open_url", "value": "https://example.org" },
                "hoverEvent": { "action": "show_text", "value": "Go!" }
            }]
        }"#;
        let spans = parse_interactive_chat_json(json);
        let wrapped = wrap_interactive_spans(&spans, 80);
        assert!(wrapped.len() >= 2);

        // Push newest-first into drawn_lines like GuiNewChat.setChatLine
        let mut drawn_lines = Vec::new();
        for line in wrapped {
            drawn_lines.insert(0, line);
        }

        let layout = ChatHitTestLayout {
            chat_width: 80,
            ..Default::default()
        };
        // Bottom-most wrapped line (row 0) still carries the ClickEvent & HoverEvent
        let hit = hit_test_chat_local(&drawn_lines, 5, 2, &layout).unwrap();
        assert_eq!(
            hit.span.click_event,
            Some(ClickEvent::OpenUrl("https://example.org".to_owned()))
        );
        assert!(matches!(hit.span.hover_event, Some(HoverEvent::ShowText(_))));
    }

    // -------------------------------------------------------------------------
    // 4. Click & Hover Action Resolver (`GuiScreen.java` 1-to-1)
    // -------------------------------------------------------------------------

    #[test]
    fn click_resolver_handles_commands_urls_security_and_shift_insertion() {
        let opts = ChatClickOptions::default();

        // RunCommand -> SendChat
        let run = ChatSpan::plain("Play").with_click(ClickEvent::RunCommand("/play".to_owned()));
        assert_eq!(
            resolve_chat_click(&run, opts),
            ChatClickOutcome::SendChat("/play".to_owned())
        );

        // SuggestCommand -> FillChatInput
        let suggest =
            ChatSpan::plain("Msg").with_click(ClickEvent::SuggestCommand("/msg Steve ".to_owned()));
        assert_eq!(
            resolve_chat_click(&suggest, opts),
            ChatClickOutcome::FillChatInput("/msg Steve ".to_owned())
        );

        // ChangePage -> ChangePage(3)
        let page = ChatSpan::plain("Next").with_click(ClickEvent::ChangePage("3".to_owned()));
        assert_eq!(resolve_chat_click(&page, opts), ChatClickOutcome::ChangePage(3));

        // Shift-click insertion takes priority over ClickEvent
        let shift_span = ChatSpan::plain("Steve")
            .with_click(ClickEvent::RunCommand("/profile Steve".to_owned()))
            .with_insertion("Steve");
        assert_eq!(
            resolve_chat_click(
                &shift_span,
                ChatClickOptions {
                    shift_held: true,
                    ..opts
                }
            ),
            ChatClickOutcome::InsertChatInput("Steve".to_owned())
        );

        // Valid HTTP & HTTPS (case-insensitive scheme)
        let https = ChatSpan::plain("Link")
            .with_click(ClickEvent::OpenUrl("HTTPS://Hypixel.net/play?a=1#top".to_owned()));
        assert_eq!(
            resolve_chat_click(&https, opts),
            ChatClickOutcome::PromptOpenUrl("HTTPS://Hypixel.net/play?a=1#top".to_owned())
        );
        assert_eq!(
            resolve_chat_click(
                &https,
                ChatClickOptions {
                    chat_links_prompt: false,
                    ..opts
                }
            ),
            ChatClickOutcome::OpenUrlDirect("HTTPS://Hypixel.net/play?a=1#top".to_owned())
        );
        assert_eq!(
            resolve_chat_click(
                &https,
                ChatClickOptions {
                    chat_links_enabled: false,
                    ..opts
                }
            ),
            ChatClickOutcome::None
        );

        // Security check rejects non-http/https schemes and malformed URLs
        let unsafe_cases = [
            ("file:///C:/Windows/System32/calc.exe", UrlRejectReason::UnsupportedProtocol("file".to_owned())),
            ("javascript:alert(1)", UrlRejectReason::UnsupportedProtocol("javascript".to_owned())),
            ("ftp://files.example.com/a", UrlRejectReason::UnsupportedProtocol("ftp".to_owned())),
            ("example.com/no-scheme", UrlRejectReason::MissingProtocol),
            ("http://", UrlRejectReason::InvalidSyntax),
            ("https://example.com/has space", UrlRejectReason::InvalidSyntax),
        ];
        for (bad_url, expected_reason) in unsafe_cases {
            let span = ChatSpan::plain("Bad").with_click(ClickEvent::OpenUrl(bad_url.to_owned()));
            assert_eq!(
                resolve_chat_click(&span, opts),
                ChatClickOutcome::RejectedUrl {
                    url: bad_url.to_owned(),
                    reason: expected_reason,
                }
            );
        }
    }

    #[test]
    fn hover_resolver_show_text_show_item_show_achievement_and_show_entity() {
        let opts = ChatHoverOptions::default();

        // 1. ShowText with newlines & formatting + vanilla tooltip geometry
        let text_span = ChatSpan::plain("Hover").with_hover(HoverEvent::ShowText(
            parse_interactive_chat_json(r#"{"text":"§6Title\n§7Detail\n\n§aFooter"}"#),
        ));
        let tip = resolve_chat_hover(&text_span, opts).unwrap();
        assert_eq!(tip.plain_lines, vec!["Title", "Detail", "", "Footer"]);
        assert_eq!(tip.lines[0][0].style.color, SpanColor::Gold);
        assert_eq!(tip.lines[1][0].style.color, SpanColor::Gray);
        assert!(tip.lines[2].is_empty());
        assert_eq!(tip.lines[3][0].style.color, SpanColor::Green);
        // Height for 4 lines: 8 + 2 + 3 * 10 = 40
        assert_eq!(tip.height_px, 40);
        // Near right edge clamps left by (28 + width)
        let (x, y) = tip.position_on_screen(310, 170, 320, 180);
        assert!(x < 310);
        assert!(y + tip.height_px as i32 + 6 <= 180);

        // 2. ShowItem with custom Name, indexed 1.8.9 Lore, and advanced tooltip footer
        let item_span = ChatSpan::plain("[Sword]").with_hover(HoverEvent::ShowItem(
            r#"{id:"minecraft:diamond_sword",Count:1b,tag:{display:{Name:"§bExcalibur",Lore:[0:"§7Sharpness V",1:"§6Mythic"]}}}"#.to_owned(),
        ));
        let item_tip = resolve_chat_hover(
            &item_span,
            ChatHoverOptions {
                advanced_item_tooltips: true,
            },
        )
        .unwrap();
        assert_eq!(
            item_tip.plain_lines,
            vec!["Excalibur", "Sharpness V", "Mythic", "minecraft:diamond_sword"]
        );

        // Invalid ShowItem SNBT -> exact vanilla red error line
        let bad_item = ChatSpan::plain("[Broken]").with_hover(HoverEvent::ShowItem("{not valid".to_owned()));
        let bad_item_tip = resolve_chat_hover(&bad_item, opts).unwrap();
        assert_eq!(bad_item_tip.plain_lines, vec!["Invalid Item!"]);
        assert_eq!(bad_item_tip.lines[0][0].style.color, SpanColor::Red);

        // 3. ShowAchievement (special purple achievement + 150px wrapped description)
        let ach_span = ChatSpan::plain("[Sniper Duel]").with_hover(HoverEvent::ShowAchievement(
            "achievement.snipeSkeleton".to_owned(),
        ));
        let ach_tip = resolve_chat_hover(&ach_span, opts).unwrap();
        assert_eq!(ach_tip.plain_lines[0], "Sniper Duel");
        assert_eq!(ach_tip.lines[0][0].style.color, SpanColor::DarkPurple);
        assert_eq!(ach_tip.plain_lines[1], "Achievement");
        assert!(ach_tip.lines[1][0].style.italic);
        // Description is wrapped to <= 150px per line
        assert!(ach_tip.lines.len() >= 3);
        for desc_line in &ach_tip.lines[2..] {
            let line_w: u32 = desc_line.iter().map(measure_span_width).sum();
            assert!(line_w <= ACHIEVEMENT_TOOLTIP_WRAP_WIDTH);
        }

        // Unknown achievement -> exact vanilla red error line
        let bad_ach = ChatSpan::plain("[?]").with_hover(HoverEvent::ShowAchievement("achievement.nope".to_owned()));
        let bad_ach_tip = resolve_chat_hover(&bad_ach, opts).unwrap();
        assert_eq!(bad_ach_tip.plain_lines, vec!["Invalid statistic/achievement!"]);
        assert_eq!(bad_ach_tip.lines[0][0].style.color, SpanColor::Red);

        // 4. ShowEntity (hidden without advanced tooltips, shown with advanced tooltips)
        let ent_span = ChatSpan::plain("Zombie").with_hover(HoverEvent::ShowEntity(
            r#"{name:"Bob",type:"Zombie",id:"550e8400-e29b-41d4-a716-446655440000"}"#.to_owned(),
        ));
        assert!(resolve_chat_hover(&ent_span, opts).is_none());
        let ent_tip = resolve_chat_hover(
            &ent_span,
            ChatHoverOptions {
                advanced_item_tooltips: true,
            },
        )
        .unwrap();
        assert_eq!(
            ent_tip.plain_lines,
            vec!["Bob", "Type: Zombie", "550e8400-e29b-41d4-a716-446655440000"]
        );
    }

    #[test]
    fn hit_test_visible_chat_bottom_up_ascii_widths_and_urls() {
        // Row 0 (bottom): "ii" (4px) + " " (4px) + bold "@W" (15px)
        // Row 1 (above):  "Visit " (26px) + "https://hypixel.net/play" + "!"
        let msg0 = crate::ChatMessage::new(
            vec![
                crate::StyledSpan::plain("ii"),
                crate::StyledSpan::plain(" "),
                crate::StyledSpan::new(
                    "@W",
                    crate::TextStyle {
                        bold: true,
                        ..crate::TextStyle::plain()
                    },
                ),
            ],
            100,
        );
        let msg1 = crate::ChatMessage::new(
            vec![
                crate::StyledSpan::plain("Visit "),
                crate::StyledSpan::new(
                    "https://hypixel.net/play",
                    crate::TextStyle::with_color(crate::ChatColor::Aqua),
                ),
                crate::StyledSpan::plain("!"),
            ],
            90,
        );
        let visible = [&msg0, &msg1];

        let left = 2.0;
        let bottom = 200.0;
        let line_h = 9.0;
        let width = 320.0;

        // Row 0 spans: [0..4) "ii", [4..8) " ", [8..23) "@W"
        // Row 0 vertically: [191.0, 200.0)
        let hit_r0_s0 = hit_test_visible_chat(&visible, left, bottom, line_h, width, left + 3.5, 195.0)
            .expect("hit row 0 span 0");
        assert_eq!(
            hit_r0_s0,
            ChatHitResult {
                message_index: 0,
                span_index: 0,
                text: "ii".to_owned(),
                click: None,
                hover: None,
                insertion: None,
            }
        );

        let hit_r0_s2 = hit_test_visible_chat(&visible, left, bottom, line_h, width, left + 22.5, 191.0)
            .expect("hit row 0 bold span 2");
        assert_eq!(hit_r0_s2.message_index, 0);
        assert_eq!(hit_r0_s2.span_index, 2);
        assert_eq!(hit_r0_s2.text, "@W");

        // Past end of row 0 text (x = 23.0) -> None
        assert!(hit_test_visible_chat(&visible, left, bottom, line_h, width, left + 23.0, 195.0).is_none());

        // Row 1 vertically: [182.0, 191.0); "Visit " width = 6+2+6+2+4+4 = 24px
        let visit_w = measure_str_width("Visit ", false) as f32;
        assert_eq!(visit_w, 24.0);
        let hit_url = hit_test_visible_chat(
            &visible,
            left,
            bottom,
            line_h,
            width,
            left + visit_w + 5.0,
            186.0,
        )
        .expect("hit URL span in row 1");
        assert_eq!(
            hit_url,
            ChatHitResult {
                message_index: 1,
                span_index: 1,
                text: "https://hypixel.net/play".to_owned(),
                click: Some(ResolvedChatClick::OpenUrl("https://hypixel.net/play".to_owned())),
                hover: None,
                insertion: None,
            }
        );

        // Out-of-bounds checks: below bottom, above top line, left of box, past chat_width
        assert!(hit_test_visible_chat(&visible, left, bottom, line_h, width, left + 1.0, 200.0).is_none());
        assert!(hit_test_visible_chat(&visible, left, bottom, line_h, width, left + 1.0, 181.9).is_none());
        assert!(hit_test_visible_chat(&visible, left, bottom, line_h, width, left - 0.1, 195.0).is_none());
        assert!(hit_test_visible_chat(&visible, left, bottom, line_h, width, left + width, 195.0).is_none());
    }

    #[test]
    fn hit_test_visible_interactive_chat_resolves_all_click_and_hover_variants() {
        let json0 = r#"{
            "text": "Go ",
            "extra": [
                {
                    "text": "[Web]",
                    "color": "aqua",
                    "clickEvent": { "action": "open_url", "value": "https://example.org" },
                    "hoverEvent": { "action": "show_text", "value": "§eLine 1\n§7Line 2" }
                },
                {
                    "text": "[Run]",
                    "clickEvent": { "action": "run_command", "value": "/hub" },
                    "hoverEvent": { "action": "show_item", "value": "{id:\"minecraft:stone\"}" }
                },
                {
                    "text": "[Msg]",
                    "clickEvent": { "action": "suggest_command", "value": "/msg Alex " },
                    "hoverEvent": { "action": "show_achievement", "value": "achievement.mineWood" }
                },
                {
                    "text": "[P4]",
                    "clickEvent": { "action": "change_page", "value": "4" },
                    "hoverEvent": { "action": "show_entity", "value": "{name:\"Bob\",type:\"Zombie\",id:\"1\"}" }
                }
            ]
        }"#;

        let line0 = InteractiveChatLine::new(parse_interactive_chat_json(json0));
        let lines = [&line0];

        let left = 2.0;
        let bottom = 180.0;
        let line_h = 9.0;
        let width = 320.0;

        let w0 = measure_span_width(&line0.spans[0]) as f32;
        let w1 = measure_span_width(&line0.spans[1]) as f32;
        let w2 = measure_span_width(&line0.spans[2]) as f32;
        let w3 = measure_span_width(&line0.spans[3]) as f32;

        // Span 1: OpenUrl + ShowText
        let h1 = hit_test_visible_interactive_chat(&lines, left, bottom, line_h, width, left + w0 + 1.0, 175.0)
            .expect("hit [Web]");
        assert_eq!(h1.message_index, 0);
        assert_eq!(h1.span_index, 1);
        assert_eq!(h1.text, "[Web]");
        assert_eq!(h1.click, Some(ResolvedChatClick::OpenUrl("https://example.org".to_owned())));
        assert_eq!(
            h1.hover,
            Some(ResolvedChatHover::ShowText(vec!["Line 1".to_owned(), "Line 2".to_owned()]))
        );

        // Span 2: RunCommand + ShowItem
        let h2 = hit_test_visible_interactive_chat(&lines, left, bottom, line_h, width, left + w0 + w1 + 1.0, 175.0)
            .expect("hit [Run]");
        assert_eq!(h2.click, Some(ResolvedChatClick::RunCommand("/hub".to_owned())));
        assert_eq!(
            h2.hover,
            Some(ResolvedChatHover::ShowItem("{id:\"minecraft:stone\"}".to_owned()))
        );

        // Span 3: SuggestCommand + ShowAchievement
        let h3 = hit_test_visible_interactive_chat(&lines, left, bottom, line_h, width, left + w0 + w1 + w2 + 1.0, 175.0)
            .expect("hit [Msg]");
        assert_eq!(h3.click, Some(ResolvedChatClick::SuggestCommand("/msg Alex ".to_owned())));
        assert_eq!(
            h3.hover,
            Some(ResolvedChatHover::ShowAchievement("achievement.mineWood".to_owned()))
        );

        // Span 4: ChangePage + ShowEntity
        let h4 = hit_test_visible_interactive_chat(&lines, left, bottom, line_h, width, left + w0 + w1 + w2 + w3 + 1.0, 175.0)
            .expect("hit [P4]");
        assert_eq!(h4.click, Some(ResolvedChatClick::ChangePage(4)));
        assert_eq!(
            h4.hover,
            Some(ResolvedChatHover::ShowEntity("{name:\"Bob\",type:\"Zombie\",id:\"1\"}".to_owned()))
        );

        // Unsafe open_url scheme is rejected cleanly by resolve_click_event
        assert_eq!(
            resolve_click_event(&ClickEvent::OpenUrl("file:///etc/passwd".to_owned())),
            None
        );
    }

    #[test]
    fn wave1b_show_item_tooltip_enchants_rarity_unbreakable_attributes_and_hide_flags() {
        let snbt = r#"{id:"minecraft:diamond_sword",Count:1b,tag:{Unbreakable:1b,ench:[{id:16s,lvl:5s},{id:33s,lvl:1s}],AttributeModifiers:[{AttributeName:"generic.attackDamage",Name:"dmg",Amount:7d,Operation:0}]}}"#;
        let span = ChatSpan::plain("[Sword]").with_hover(HoverEvent::ShowItem(snbt.to_owned()));
        let tip = resolve_chat_hover(&span, ChatHoverOptions::default()).unwrap();
        assert_eq!(tip.lines[0][0].style.color, SpanColor::Aqua, "enchanted item upgrades to Rare (Aqua)");
        assert!(tip.plain_lines.contains(&"Sharpness V".to_owned()));
        assert!(tip.plain_lines.contains(&"Silk Touch".to_owned()));
        assert!(tip.plain_lines.contains(&"+7 Attack Damage".to_owned()));
        assert!(tip.plain_lines.contains(&"Unbreakable".to_owned()));

        // HideFlags = 1 | 2 | 4 = 7 hides enchants, AttributeModifiers, and Unbreakable.
        let hidden_snbt = r#"{id:"minecraft:diamond_sword",Count:1b,tag:{HideFlags:7,Unbreakable:1b,ench:[{id:16s,lvl:5s}],AttributeModifiers:[{AttributeName:"generic.attackDamage",Name:"dmg",Amount:7d,Operation:0}]}}"#;
        let hidden_span = ChatSpan::plain("[Hidden]").with_hover(HoverEvent::ShowItem(hidden_snbt.to_owned()));
        let hidden_tip = resolve_chat_hover(&hidden_span, ChatHoverOptions::default()).unwrap();
        assert_eq!(hidden_tip.plain_lines, vec!["Diamond Sword"]);

        // Enchanted book StoredEnchantments + Uncommon (Yellow) rarity.
        let book_snbt = r#"{id:"minecraft:enchanted_book",Count:1b,tag:{StoredEnchantments:[{id:48s,lvl:5s}]}}"#;
        let book_span = ChatSpan::plain("[Book]").with_hover(HoverEvent::ShowItem(book_snbt.to_owned()));
        let book_tip = resolve_chat_hover(&book_span, ChatHoverOptions::default()).unwrap();
        assert_eq!(book_tip.lines[0][0].style.color, SpanColor::Yellow);
        assert_eq!(book_tip.plain_lines, vec!["Enchanted Book", "Power V"]);
    }

    #[test]
    fn pass37_interactive_chat_history_click_hover_insertion_and_trusted_open_file() {
        // 1. Untrusted JSON strictly rejects `open_file` and `twitch_user_info` (`ClickEvent.java:52`).
        assert_eq!(
            ClickEvent::from_canonical("open_file", "/tmp/x.png".to_owned()),
            None
        );
        assert_eq!(
            ClickEvent::from_canonical("twitch_user_info", "user".to_owned()),
            None
        );
        let untrusted_spans = parse_interactive_chat_json(
            r#"{"text":"fake","clickEvent":{"action":"open_file","value":"C:\\evil.exe"}}"#,
        );
        assert_eq!(untrusted_spans.len(), 1);
        assert_eq!(untrusted_spans[0].click_event, None);

        // 2. Scoreboard-backed `score` + `clickEvent` + `hoverEvent` + `insertion` survive `ChatHistory`
        // wrapping and resolve via `hit_test_visible_chat`.
        let mut sb = crate::scoreboard::Scoreboard::new();
        sb.handle_s3b_objective("pts", 0, Some("Points"), None);
        sb.handle_s3c_update_score("Steve", 0, "pts", 99);
        let json = r#"{
            "text": "Score ",
            "extra": [
                {
                    "score": { "name": "Steve", "objective": "pts" },
                    "color": "gold",
                    "insertion": "Steve",
                    "clickEvent": { "action": "run_command", "value": "/say hi" },
                    "hoverEvent": { "action": "show_text", "value": "Click to greet" }
                }
            ]
        }"#;
        let spans = parse_interactive_chat_json_with_context(json, None, Some(&sb));
        let mut hist = crate::ChatHistory::new();
        hist.push_wrapped_interactive_spans(&spans, 10, 320, 0, true, 10);
        let vis = hist.visible_messages(10, true, 10);
        let refs: Vec<&crate::ChatMessage> = vis.iter().map(|v| v.message).collect();
        assert_eq!(refs[0].plain_text, "Score 99");
        let w_prefix = measure_str_width("Score ", false) as f32;
        let hit = hit_test_visible_chat(&refs, 2.0, 200.0, 9.0, 320.0, 2.0 + w_prefix + 2.0, 195.0)
            .expect("must hit interactive score span");
        assert_eq!(hit.text, "99");
        assert_eq!(hit.click, Some(ResolvedChatClick::RunCommand("/say hi".to_owned())));
        assert_eq!(
            hit.hover,
            Some(ResolvedChatHover::ShowText(vec!["Click to greet".to_owned()]))
        );
        assert_eq!(hit.insertion, Some("Steve".to_owned()));

        // 3. Trusted in-memory `ClickEvent::OpenFile` (F2 screenshot link) resolves cleanly.
        let mut link_style = SpanStyle::plain();
        link_style.underlined = true;
        let shot_spans = vec![
            ChatSpan::plain("Saved screenshot as "),
            ChatSpan::styled("2026-12-09.png", link_style)
                .with_click(ClickEvent::OpenFile("C:/shots/2026-12-09.png".to_owned())),
        ];
        hist.push_wrapped_interactive_spans(&shot_spans, 11, 320, 0, true, 10);
        let vis2 = hist.visible_messages(11, true, 10);
        let refs2: Vec<&crate::ChatMessage> = vis2.iter().map(|v| v.message).collect();
        let w_shot_prefix = measure_str_width("Saved screenshot as ", false) as f32;
        let shot_hit = hit_test_visible_chat(
            &refs2,
            2.0,
            200.0,
            9.0,
            320.0,
            2.0 + w_shot_prefix + 4.0,
            195.0,
        )
        .expect("must hit screenshot filename");
        assert_eq!(
            shot_hit.click,
            Some(ResolvedChatClick::OpenFile("C:/shots/2026-12-09.png".to_owned()))
        );
    }
}
