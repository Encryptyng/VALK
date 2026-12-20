//! Minecraft 1.8.9 chat history ring buffer, vanilla line wrapping, fade-out alpha, and scroll state.
//!
//! Mirrors `net.minecraft.client.gui.GuiNewChat` and `net.minecraft.client.gui.GuiUtilRenderComponents`
//! (`320px` default width, `100`-line history buffer, `200`-tick / 10s fade-out curve starting at
//! tick `180`, and scroll clamping).

use std::collections::VecDeque;

use crate::component::{
    parse_chat_json, parse_legacy_codes, spans_to_legacy_formatted, spans_to_plain_text,
};
use crate::formatting::{StyledSpan, TextStyle};

/// Default maximum chat lines retained (matches vanilla 1.8.9 `GuiNewChat`).
pub const DEFAULT_MAX_HISTORY: usize = 100;

/// Default maximum chat box width in scaled GUI pixels (`GuiNewChat.calculateChatboxWidth(1.0)`).
pub const DEFAULT_CHAT_WIDTH: u32 = 320;

/// Minimum chat box width in scaled GUI pixels (`GuiNewChat.calculateChatboxWidth(0.0)`).
pub const MIN_CHAT_WIDTH: u32 = 40;

/// Maximum chat box height in scaled GUI pixels (`GuiNewChat.calculateChatboxHeight(1.0)`).
pub const MAX_CHAT_HEIGHT: u32 = 180;

/// Minimum chat box height in scaled GUI pixels (`GuiNewChat.calculateChatboxHeight(0.0)`).
pub const MIN_CHAT_HEIGHT: u32 = 20;

/// Vanilla 1.8.9 `FontRenderer.FONT_HEIGHT` in GUI pixels.
pub const CHAT_LINE_HEIGHT: u32 = 9;

/// Tick age at which a closed-chat message begins fading out (9 seconds at 20 TPS).
pub const CHAT_FADE_START_TICKS: u64 = 180;

/// Fade-out window duration in ticks (`180..200`, 1 second at 20 TPS).
pub const CHAT_FADE_DURATION_TICKS: u64 = 20;

/// Duration in game ticks (20 TPS) before a chat message fades out completely (10 seconds).
pub const CHAT_FADE_TICKS: u64 = 200;

/// Minimum alpha byte (`0..=255`) rendered by vanilla 1.8.9 (`if (alpha > 3)`).
pub const MIN_VISIBLE_ALPHA_U8: u8 = 4;

/// Computes the vanilla 1.8.9 chat box width in GUI pixels (`40..=320`),
/// matching `GuiNewChat.calculateChatboxWidth(float)`.
pub fn calculate_chatbox_width(width_setting: f32) -> u32 {
    let w = width_setting.clamp(0.0, 1.0);
    (w * (DEFAULT_CHAT_WIDTH - MIN_CHAT_WIDTH) as f32 + MIN_CHAT_WIDTH as f32).floor() as u32
}

/// Computes the vanilla 1.8.9 chat box height in GUI pixels (`20..=180`),
/// matching `GuiNewChat.calculateChatboxHeight(float)`.
pub fn calculate_chatbox_height(height_setting: f32) -> u32 {
    let h = height_setting.clamp(0.0, 1.0);
    (h * (MAX_CHAT_HEIGHT - MIN_CHAT_HEIGHT) as f32 + MIN_CHAT_HEIGHT as f32).floor() as u32
}

/// Computes the number of visible chat lines (`GuiNewChat.getLineCount() = getChatHeight() / 9`).
#[cfg(test)]
pub(crate) fn calculate_line_count(height_setting: f32) -> usize {
    (calculate_chatbox_height(height_setting) / CHAT_LINE_HEIGHT) as usize
}

/// Computes the effective wrap width in unscaled font pixels (`floor(chatWidth / chatScale)`),
/// matching `GuiNewChat.setChatLine`.
#[cfg(test)]
pub(crate) fn effective_chat_width(width_setting: f32, chat_scale: f32) -> u32 {
    let scale = chat_scale.max(0.01);
    (calculate_chatbox_width(width_setting) as f32 / scale).floor().max(1.0) as u32
}

/// Exact vanilla 1.8.9 `FontRenderer.getCharWidth(char)` widths for printable ASCII `0x20..=0x7E`,
/// derived from `assets/minecraft/textures/font/ascii.png` via `FontRenderer.readFontTexture()`.
const VANILLA_ASCII_WIDTHS: [u8; 95] = [
    4, 2, 5, 6, 6, 6, 6, 3, 5, 5, 5, 6, 2, 6, 2, 6, // ' ' .. '/'
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 2, 2, 5, 6, 5, 6, // '0' .. '?'
    7, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6, // '@' .. 'O'
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 4, 6, 6, // 'P' .. '_'
    3, 6, 6, 6, 6, 6, 5, 6, 6, 2, 6, 5, 3, 6, 6, 6, // '`' .. 'o'
    6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6, 5, 2, 5, 7,    // 'p' .. '~'
];

/// Returns the vanilla 1.8.9 pixel advance width of `c`, matching `FontRenderer.getCharWidth`
/// plus the `+1` px bold advance from `FontRenderer.getStringWidth`.
pub fn vanilla_char_width(c: char, bold: bool) -> u32 {
    let base = match c {
        '\u{00A7}' | '\n' | '\r' => 0,
        ' '..='~' => VANILLA_ASCII_WIDTHS[(c as usize) - 0x20] as u32,
        _ => 6,
    };
    if bold && base > 0 { base + 1 } else { base }
}

/// Measures the total pixel width of a slice of [`StyledSpan`]s using vanilla 1.8.9 font metrics.
#[cfg(test)]
pub(crate) fn vanilla_spans_width(spans: &[StyledSpan]) -> u32 {
    spans
        .iter()
        .map(|s| {
            s.text
                .chars()
                .map(|c| vanilla_char_width(c, s.style.bold))
                .sum::<u32>()
        })
        .sum()
}

/// Wraps a sequence of [`StyledSpan`]s to `max_width` GUI pixels using vanilla 1.8.9 font widths
/// and `GuiNewChat` rules (`force_space = false`, default `320px` width).
///
/// Mirrors `GuiUtilRenderComponents.splitText(component, maxWidth, fontRenderer, false, false)`.
pub fn wrap_spans(spans: &[StyledSpan], max_width: u32) -> Vec<Vec<StyledSpan>> {
    wrap_spans_with_measurer(spans, max_width, false, vanilla_char_width)
}

/// Word-wraps a legacy `§`-formatted chat line to `max_width_px` GUI pixels, carrying active
/// `§` color and style codes across every wrapped line break.
///
/// Matches vanilla 1.8.9 `GuiUtilRenderComponents.func_178908_a` (`splitText`) using exact
/// `ascii.png` character widths (including `+1` px bold advance).
#[cfg(test)]
fn wrap_chat_line(formatted: &str, max_width_px: f32) -> Vec<String> {
    if formatted.is_empty() {
        return vec![String::new()];
    }
    if !max_width_px.is_finite() || max_width_px <= 0.0 {
        return vec![formatted.to_owned()];
    }
    let max_width = max_width_px.floor().max(1.0) as u32;
    let spans = parse_legacy_codes(formatted);
    if spans.is_empty() {
        return vec![String::new()];
    }
    wrap_spans(&spans, max_width)
        .iter()
        .map(|line| spans_to_legacy_formatted(line))
        .collect()
}

/// Wraps a sequence of [`StyledSpan`]s to `max_width` pixels with a custom character width
/// function, mirroring `GuiUtilRenderComponents.splitText`.
///
/// - Splits explicitly on `'\n'`.
/// - Wraps at the last `' '` that fits when possible (`force_space = false` preserves the leading
///   space on the next line, matching `GuiNewChat.setChatLine`; `force_space = true` consumes it).
/// - Moves an unbreakable span (no spaces) to the next line when the current line already has text.
/// - Hard-splits overly long single words at character boundaries while preserving [`TextStyle`].
pub fn wrap_spans_with_measurer<F>(
    spans: &[StyledSpan],
    max_width: u32,
    force_space: bool,
    char_width: F,
) -> Vec<Vec<StyledSpan>>
where
    F: Fn(char, bool) -> u32,
{
    if max_width == 0 {
        return vec![spans.to_vec()];
    }

    let measure_str = |text: &str, bold: bool| -> u32 {
        text.chars().map(|c| char_width(c, bold)).sum()
    };

    let trim_to_width = |text: &str, limit: u32, bold: bool| -> usize {
        let mut width = 0u32;
        let mut end = 0usize;
        for (idx, ch) in text.char_indices() {
            let cw = char_width(ch, bold);
            if width + cw > limit {
                break;
            }
            width += cw;
            end = idx + ch.len_utf8();
        }
        end
    };

    let mut current_line_width = 0u32;
    let mut current_line: Vec<StyledSpan> = Vec::new();
    let mut lines: Vec<Vec<StyledSpan>> = Vec::new();
    let mut queue: VecDeque<StyledSpan> = spans.iter().cloned().collect();

    while let Some(span) = queue.pop_front() {
        let mut text = span.text;
        let style = span.style;
        let mut had_newline = false;
        let mut finish_line = false;

        if let Some(nl_idx) = text.find('\n') {
            let after = text[nl_idx + 1..].to_owned();
            text.truncate(nl_idx);
            if !after.is_empty() {
                queue.push_front(StyledSpan::new(after, style));
            }
            had_newline = true;
            finish_line = true;
        }

        let mut span_width = measure_str(&text, style.bold);
        let mut piece = text.as_str();

        if current_line_width + span_width > max_width {
            let avail = max_width.saturating_sub(current_line_width);
            let mut split_at = trim_to_width(&text, avail, style.bold);

            if split_at < text.len() {
                let head = &text[..split_at];
                let mut rem_start = split_at;

                if let Some(space_idx) = head.rfind(' ') {
                    if measure_str(&text[..space_idx], style.bold) > 0 {
                        split_at = space_idx;
                        rem_start = if force_space {
                            space_idx + 1
                        } else {
                            space_idx
                        };
                    } else if current_line_width > 0 && !text.contains(' ') {
                        split_at = 0;
                        rem_start = 0;
                    }
                } else if current_line_width > 0 && !text.contains(' ') {
                    split_at = 0;
                    rem_start = 0;
                }

                // Guarantee forward progress if `max_width` is narrower than a single glyph.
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
                    queue.push_front(StyledSpan::new(rem, style));
                }
            }

            piece = &text[..split_at];
            span_width = measure_str(piece, style.bold);
            finish_line = true;
        }

        if current_line_width + span_width <= max_width || current_line.is_empty() {
            current_line_width += span_width;
            push_merged_span(&mut current_line, piece, style);
        } else {
            finish_line = true;
        }

        if finish_line {
            lines.push(current_line);
            current_line = Vec::new();
            current_line_width = 0;
        }
    }

    lines.push(current_line);
    lines
}

fn push_merged_span(line: &mut Vec<StyledSpan>, text: &str, style: TextStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = line.last_mut() {
        if last.style == style {
            last.text.push_str(text);
            return;
        }
    }
    line.push(StyledSpan::new(text, style));
}

/// Computes the exact vanilla 1.8.9 chat fade alpha (`0.0..=1.0`) from `GuiNewChat.drawChat`.
///
/// - When `chat_open` is `true`, always returns `1.0`.
/// - When `age_ticks >= 200` (10 seconds at 20 TPS), returns `0.0`.
/// - For `0..=180` ticks (first 9 seconds), returns `1.0`.
/// - For `180..200` ticks (final 20 ticks / 1 second), ramps `t = clamp((1 - age / 200) * 10, 0, 1)`
///   linearly from `1.0` to `0.0` and squares it (`t * t`) per `GuiNewChat.java` lines 51–55.
pub fn calculate_fade_alpha(age_ticks: u64, chat_open: bool) -> f32 {
    if chat_open {
        return 1.0;
    }
    if age_ticks >= CHAT_FADE_TICKS {
        return 0.0;
    }
    let progress = (1.0 - (age_ticks as f64) / (CHAT_FADE_TICKS as f64)) * 10.0;
    let clamped = progress.clamp(0.0, 1.0);
    (clamped * clamped) as f32
}

/// Computes the exact vanilla 1.8.9 alpha byte (`0..=255`) scaled by `gameSettings.chatOpacity`,
/// matching `GuiNewChat.drawChat`:
/// `opacity_scale = chat_opacity * 0.9 + 0.1`, `alpha = ((255.0 * fade) as i32 as f32 * opacity_scale) as u8`.
#[cfg(test)]
pub(crate) fn calculate_fade_alpha_u8_with_opacity(
    age_ticks: u64,
    chat_open: bool,
    chat_opacity: f32,
) -> u8 {
    let base_u8 = if chat_open {
        255
    } else if age_ticks >= CHAT_FADE_TICKS {
        0
    } else {
        let progress = (1.0 - (age_ticks as f64) / (CHAT_FADE_TICKS as f64)) * 10.0;
        let clamped = progress.clamp(0.0, 1.0);
        (255.0 * clamped * clamped) as u8
    };
    let opacity_scale = chat_opacity.clamp(0.0, 1.0) * 0.9 + 0.1;
    (base_u8 as f32 * opacity_scale) as u8
}

/// A single entry stored in [`ChatHistory`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    /// Styled spans ready for rendering.
    pub spans: Vec<StyledSpan>,
    /// Interactive spans carrying `ClickEvent`, `HoverEvent`, and `insertion` metadata
    /// when pushed via [`ChatHistory::push_wrapped_interactive_spans`].
    pub interactive_spans: Vec<crate::interactive_chat::ChatSpan>,
    /// Unformatted plain text of the message.
    pub plain_text: String,
    /// Vanilla `§`-formatted text preserving all server colors and styles.
    pub formatted: String,
    /// Client tick counter (`updateCounter`) when the message was received.
    pub received_tick: u64,
    /// Timestamp in milliseconds (defaults to `received_tick * 50` if not explicitly set).
    pub timestamp_ms: u64,
    /// Optional vanilla chat line ID (`0` = normal, non-zero replaces existing messages with same ID).
    pub line_id: i32,
}

impl ChatMessage {
    /// Creates a new `ChatMessage` from pre-parsed spans and a tick timestamp.
    pub fn new(spans: Vec<StyledSpan>, received_tick: u64) -> Self {
        let plain_text = spans_to_plain_text(&spans);
        let formatted = spans_to_legacy_formatted(&spans);
        Self {
            spans,
            interactive_spans: Vec::new(),
            plain_text,
            formatted,
            received_tick,
            timestamp_ms: received_tick.saturating_mul(50),
            line_id: 0,
        }
    }

    /// Creates a `ChatMessage` with explicit tick, millisecond timestamp, and optional `line_id`.
    pub fn with_metadata(
        spans: Vec<StyledSpan>,
        received_tick: u64,
        timestamp_ms: u64,
        line_id: i32,
    ) -> Self {
        let plain_text = spans_to_plain_text(&spans);
        let formatted = spans_to_legacy_formatted(&spans);
        Self {
            spans,
            interactive_spans: Vec::new(),
            plain_text,
            formatted,
            received_tick,
            timestamp_ms,
            line_id,
        }
    }

    /// Creates a `ChatMessage` from interactive [`crate::interactive_chat::ChatSpan`]s,
    /// keeping exact `ClickEvent`, `HoverEvent`, and `insertion` metadata alongside renderable spans.
    pub fn with_interactive_metadata(
        interactive_spans: Vec<crate::interactive_chat::ChatSpan>,
        received_tick: u64,
        timestamp_ms: u64,
        line_id: i32,
    ) -> Self {
        let spans: Vec<StyledSpan> = interactive_spans
            .iter()
            .map(|s| StyledSpan::new(s.text.clone(), s.style.to_text_style()))
            .collect();
        let plain_text = spans_to_plain_text(&spans);
        let formatted = spans_to_legacy_formatted(&spans);
        Self {
            spans,
            interactive_spans,
            plain_text,
            formatted,
            received_tick,
            timestamp_ms,
            line_id,
        }
    }

    /// Returns this message's `§`-formatted text preserving all colors and styles.
    #[inline]
    pub fn formatted_text(&self) -> &str {
        &self.formatted
    }

    /// Returns this message's fade-out alpha (`0.0..=1.0`) at `current_tick`.
    pub fn fade_alpha(&self, current_tick: u64, chat_open: bool) -> f32 {
        let age = current_tick.saturating_sub(self.received_tick);
        calculate_fade_alpha(age, chat_open)
    }

    /// Returns this message's fade-out alpha byte (`0..=255`) at `current_tick`.
    pub fn fade_alpha_u8(&self, current_tick: u64, chat_open: bool) -> u8 {
        (self.fade_alpha(current_tick, chat_open) * 255.0) as u8
    }

    /// Returns `true` if the message should be rendered at `current_tick`.
    pub fn is_visible(&self, current_tick: u64, chat_open: bool) -> bool {
        chat_open || self.fade_alpha_u8(current_tick, false) >= MIN_VISIBLE_ALPHA_U8
    }
}

/// A borrowed visible chat entry paired with its computed fade alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisibleChatMessage<'a> {
    pub message: &'a ChatMessage,
    /// Opacity in `0.0..=1.0`.
    pub alpha: f32,
    /// Opacity in `0..=255`.
    pub alpha_u8: u8,
}

/// Ring-buffered chat log with vanilla 1.8.9 fade-out and scroll state.
///
/// Messages are indexed newest-first (`index 0` is the most recently received message),
/// matching `GuiNewChat.drawnChatLines`.
#[derive(Debug, Clone)]
pub struct ChatHistory {
    messages: VecDeque<ChatMessage>,
    sent_messages: Vec<String>,
    max_messages: usize,
    /// Current scroll offset in lines (`0` = bottom / newest message).
    pub scroll_lines: usize,
    /// Exact vanilla `GuiNewChat.isScrolled` (`GuiNewChat.java:22, 123, 165, 177`):
    /// set `true` when new messages arrive while chat is open and scrolled up (turns scrollbar red).
    has_unread_while_scrolled: bool,
    /// Monotonic mutation counter for O(1) HUD chat cache invalidation.
    version: u64,
}

impl Default for ChatHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatHistory {
    /// Creates a `ChatHistory` with the vanilla 1.8.9 capacity of 100 messages.
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_MAX_HISTORY)
    }

    /// Creates a `ChatHistory` retaining at most `max_messages` entries (clamped to >= 1).
    pub fn with_capacity(max_messages: usize) -> Self {
        let max_messages = max_messages.max(1);
        Self {
            messages: VecDeque::with_capacity(max_messages),
            sent_messages: Vec::new(),
            max_messages,
            scroll_lines: 0,
            has_unread_while_scrolled: false,
            version: 0,
        }
    }

    /// Monotonic mutation counter incremented whenever messages or scroll state change.
    #[inline]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Zero-allocation visual cache key `(version, visible_or_scroll, fade_tick)` that stays
    /// constant across all 9 solid seconds of each message and updates tick-by-tick during fadeout.
    pub fn visual_cache_key(&self, current_tick: u64, chat_open: bool, max_lines: usize) -> (u64, usize, u64) {
        if chat_open {
            return (self.version, self.scroll_lines, u64::from(self.has_unread_while_scrolled));
        }
        let mut visible = 0usize;
        let mut fading = false;
        for i in 0..max_lines {
            let Some(message) = self.messages.get(i) else {
                break;
            };
            let age = current_tick.saturating_sub(message.received_tick);
            if age < CHAT_FADE_TICKS {
                let alpha = calculate_fade_alpha(age, false);
                if ((alpha * 255.0) as u8) >= MIN_VISIBLE_ALPHA_U8 {
                    visible += 1;
                    if age >= CHAT_FADE_START_TICKS {
                        fading = true;
                    }
                }
            }
        }
        (self.version, visible, if fading { current_tick } else { 0 })
    }

    /// Maximum number of messages retained in the ring buffer.
    pub fn capacity(&self) -> usize {
        self.max_messages
    }

    /// Current number of stored messages.
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    /// Returns `true` if no messages are stored.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Current scroll offset (`0` = bottom / newest message).
    pub fn scroll_pos(&self) -> usize {
        self.scroll_lines
    }

    /// Returns `true` if scrolled up away from the newest messages.
    pub fn is_scrolled(&self) -> bool {
        self.scroll_lines > 0
    }

    /// Returns `true` when new messages arrived while scrolled up (exact vanilla `GuiNewChat.isScrolled`,
    /// switching the open-chat scrollbar from blue `0x3333AA` to red `0xCC3333`).
    pub fn has_unread_while_scrolled(&self) -> bool {
        self.has_unread_while_scrolled
    }

    /// Returns all stored messages ordered newest-first.
    pub fn messages(&self) -> &VecDeque<ChatMessage> {
        &self.messages
    }

    /// Pushes a pre-built [`ChatMessage`] onto the front of the ring buffer.
    ///
    /// If `message.line_id != 0`, any existing message with the same `line_id` is removed first
    /// (matching `GuiNewChat.printChatMessageWithOptionalDeletion`).
    pub fn push_message(&mut self, message: ChatMessage) {
        if message.line_id != 0 {
            self.delete_by_id(message.line_id);
        }

        self.messages.push_front(message);
        while self.messages.len() > self.max_messages {
            self.messages.pop_back();
        }
        if self.scroll_lines >= self.messages.len() {
            self.scroll_lines = self.messages.len().saturating_sub(1);
        }
        self.version = self.version.wrapping_add(1);
    }

    /// Pushes a message while the chat GUI is open, preserving the user's scroll position
    /// on older messages (matching `GuiNewChat.setChatLine`).
    pub fn push_message_while_open(&mut self, message: ChatMessage, visible_lines: usize) {
        let was_scrolled = self.scroll_lines > 0;
        self.push_message(message);
        if was_scrolled {
            self.has_unread_while_scrolled = true;
            self.scroll(1, visible_lines);
        }
    }

    /// Parses a 1.8.9 JSON chat component and pushes it at `current_tick`.
    pub fn push_json(&mut self, json: &str, current_tick: u64) {
        let spans = parse_chat_json(json);
        self.push_message(ChatMessage::new(spans, current_tick));
    }

    /// Parses a legacy `§`-formatted string and pushes it at `current_tick`.
    pub fn push_legacy(&mut self, text: &str, current_tick: u64) {
        let spans = parse_legacy_codes(text);
        self.push_message(ChatMessage::new(spans, current_tick));
    }

    /// Pushes pre-parsed spans at `current_tick`.
    pub fn push_spans(&mut self, spans: Vec<StyledSpan>, current_tick: u64) {
        self.push_message(ChatMessage::new(spans, current_tick));
    }

    /// Wraps `spans` to `max_width` GUI pixels (vanilla default [`DEFAULT_CHAT_WIDTH`] = `320`)
    /// and pushes each wrapped line in exact `GuiNewChat.setChatLine` order (newest / bottom-most
    /// wrapped sub-line at index `0`, capped at `self.capacity()` = `100` lines).
    pub fn push_wrapped_spans(
        &mut self,
        spans: &[StyledSpan],
        current_tick: u64,
        max_width: u32,
        line_id: i32,
        chat_open: bool,
        visible_lines: usize,
    ) {
        if line_id != 0 {
            self.delete_by_id(line_id);
        }

        let wrapped = wrap_spans(spans, max_width);
        let timestamp_ms = current_tick.saturating_mul(50);

        for line_spans in wrapped {
            let was_scrolled = chat_open && self.scroll_lines > 0;
            self.messages.push_front(ChatMessage::with_metadata(
                line_spans,
                current_tick,
                timestamp_ms,
                line_id,
            ));
            while self.messages.len() > self.max_messages {
                self.messages.pop_back();
            }
            if was_scrolled {
                self.has_unread_while_scrolled = true;
                self.scroll(1, visible_lines);
            }
        }

        if self.scroll_lines >= self.messages.len() {
            self.scroll_lines = self.messages.len().saturating_sub(1);
        }
        self.version = self.version.wrapping_add(1);
    }

    /// Wraps interactive [`crate::interactive_chat::ChatSpan`]s to `max_width` GUI pixels while
    /// preserving `ClickEvent`, `HoverEvent`, and `insertion` across wrapped line breaks, pushing
    /// each line in exact `GuiNewChat.setChatLine` order.
    pub fn push_wrapped_interactive_spans(
        &mut self,
        spans: &[crate::interactive_chat::ChatSpan],
        current_tick: u64,
        max_width: u32,
        line_id: i32,
        chat_open: bool,
        visible_lines: usize,
    ) {
        if line_id != 0 {
            self.delete_by_id(line_id);
        }

        let wrapped = crate::interactive_chat::wrap_interactive_spans(spans, max_width);
        let timestamp_ms = current_tick.saturating_mul(50);

        for line in wrapped {
            let was_scrolled = chat_open && self.scroll_lines > 0;
            self.messages.push_front(ChatMessage::with_interactive_metadata(
                line.spans,
                current_tick,
                timestamp_ms,
                line_id,
            ));
            while self.messages.len() > self.max_messages {
                self.messages.pop_back();
            }
            if was_scrolled {
                self.has_unread_while_scrolled = true;
                self.scroll(1, visible_lines);
            }
        }

        if self.scroll_lines >= self.messages.len() {
            self.scroll_lines = self.messages.len().saturating_sub(1);
        }
        self.version = self.version.wrapping_add(1);
    }

    /// Parses a 1.8.9 JSON chat component, wraps it to `max_width` GUI pixels
    /// (typically [`DEFAULT_CHAT_WIDTH`] = `320`), and pushes all wrapped lines at `current_tick`.
    pub fn push_wrapped_json(&mut self, json: &str, current_tick: u64, max_width: u32) {
        let spans = parse_chat_json(json);
        self.push_wrapped_spans(&spans, current_tick, max_width, 0, false, 10);
    }

    /// Removes all messages matching a non-zero `line_id`.
    pub fn delete_by_id(&mut self, line_id: i32) {
        if line_id == 0 {
            return;
        }
        self.messages.retain(|m| m.line_id != line_id);
        self.version = self.version.wrapping_add(1);
    }

    /// Clears all received and sent chat messages and resets scroll position.
    pub fn clear(&mut self) {
        self.messages.clear();
        self.sent_messages.clear();
        self.scroll_lines = 0;
        self.has_unread_while_scrolled = false;
        self.version = self.version.wrapping_add(1);
    }

    /// Scrolls chat up toward older messages by `lines`, clamped to the available history length.
    pub fn scroll_up(&mut self, lines: usize) {
        let max_scroll = self.messages.len().saturating_sub(1);
        self.scroll_lines = self.scroll_lines.saturating_add(lines).min(max_scroll);
        self.version = self.version.wrapping_add(1);
    }

    /// Scrolls chat down toward newer messages by `lines`, clamping at `0` (bottom).
    pub fn scroll_down(&mut self, lines: usize) {
        self.scroll_lines = self.scroll_lines.saturating_sub(lines);
        if self.scroll_lines == 0 {
            self.has_unread_while_scrolled = false;
        }
        self.version = self.version.wrapping_add(1);
    }

    /// Scrolls chat by `delta` lines (positive scrolls up toward older messages,
    /// negative scrolls down toward newer messages), clamped to valid bounds like
    /// `GuiNewChat.scroll`.
    pub fn scroll(&mut self, delta: isize, visible_lines: usize) {
        let max_scroll = self.messages.len().saturating_sub(visible_lines);
        let next = if delta >= 0 {
            self.scroll_lines.saturating_add(delta as usize)
        } else {
            self.scroll_lines.saturating_sub(delta.unsigned_abs())
        };
        self.scroll_lines = next.min(max_scroll);
        if self.scroll_lines == 0 {
            self.has_unread_while_scrolled = false;
        }
        self.version = self.version.wrapping_add(1);
    }

    /// Resets scroll position back to the bottom (newest messages).
    pub fn reset_scroll(&mut self) {
        self.scroll_lines = 0;
        self.has_unread_while_scrolled = false;
        self.version = self.version.wrapping_add(1);
    }

    /// Returns the currently visible slice of messages (bottom-to-top, i.e., newest visible
    /// first) along with their vanilla 1.8.9 fade alpha.
    ///
    /// - When `chat_open` is `true`, up to `max_lines` entries starting at `scroll_lines` are
    ///   returned with `alpha = 1.0`.
    /// - When `chat_open` is `false`, `scroll_lines` is ignored (always anchored at newest) and
    ///   messages whose alpha byte is `<= 3` (faded out past 200 ticks) are omitted.
    pub fn visible_messages(
        &self,
        current_tick: u64,
        chat_open: bool,
        max_lines: usize,
    ) -> Vec<VisibleChatMessage<'_>> {
        let start = if chat_open { self.scroll_lines } else { 0 };
        let mut out = Vec::new();

        for i in 0..max_lines {
            let Some(message) = self.messages.get(start + i) else {
                break;
            };
            let alpha = message.fade_alpha(current_tick, chat_open);
            let alpha_u8 = (alpha * 255.0) as u8;
            if chat_open || alpha_u8 >= MIN_VISIBLE_ALPHA_U8 {
                out.push(VisibleChatMessage {
                    message,
                    alpha,
                    alpha_u8,
                });
            }
        }

        out
    }

    /// Records a message sent by the local player (deduplicating consecutive identical entries,
    /// matching `GuiNewChat.addToSentMessages`).
    pub fn push_sent(&mut self, message: impl Into<String>) {
        let message = message.into();
        if self.sent_messages.last() != Some(&message) {
            self.sent_messages.push(message);
        }
    }

    /// History of messages sent by the local player (oldest to newest).
    pub fn sent_messages(&self) -> &[String] {
        &self.sent_messages
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formatting::ChatColor;

    #[test]
    fn chat_message_stores_formatted_alongside_plain_text() {
        let mut history = ChatHistory::new();
        history.push_json(
            r#"{"text":"Hi ","color":"gold","bold":true,"extra":[{"text":"World","color":"aqua","bold":false}]}"#,
            10,
        );
        let entry = &history.messages()[0];
        assert_eq!(entry.plain_text, "Hi World");
        assert_eq!(entry.formatted, "§6§lHi §r§bWorld");
        assert_eq!(entry.formatted_text(), "§6§lHi §r§bWorld");

        history.push_legacy("§c[ADMIN] §6Hypixel§r: §aWelcome!", 20);
        let entry2 = &history.messages()[0];
        assert_eq!(entry2.plain_text, "[ADMIN] Hypixel: Welcome!");
        assert_eq!(entry2.formatted_text(), "§c[ADMIN] §r§6Hypixel§r: §aWelcome!");
    }

    #[test]
    fn chat_history_scroll_up_down_and_reset_scroll() {
        let mut history = ChatHistory::with_capacity(10);
        for i in 0..6u64 {
            history.push_legacy(&format!("§eLine {i}"), i * 10);
        }

        assert_eq!(history.scroll_lines, 0);
        assert!(!history.is_scrolled());

        history.scroll_up(2);
        assert_eq!(history.scroll_lines, 2);
        assert_eq!(history.scroll_pos(), 2);
        assert!(history.is_scrolled());

        let vis = history.visible_messages(60, true, 2);
        assert_eq!(vis.len(), 2);
        assert_eq!(vis[0].message.formatted_text(), "§eLine 3");
        assert_eq!(vis[1].message.formatted_text(), "§eLine 2");

        // Clamps at len - 1
        history.scroll_up(100);
        assert_eq!(history.scroll_lines, 5);

        history.scroll_down(3);
        assert_eq!(history.scroll_lines, 2);

        // Clamps at 0
        history.scroll_down(50);
        assert_eq!(history.scroll_lines, 0);
        assert!(!history.is_scrolled());

        history.scroll_up(4);
        assert_eq!(history.scroll_lines, 4);
        history.reset_scroll();
        assert_eq!(history.scroll_lines, 0);
    }

    #[test]
    fn wrap_chat_line_carries_active_color_and_style_across_breaks() {
        let line = "§6§lHello world from Project Valkyria";
        let wrapped = wrap_chat_line(line, 60.0);
        assert!(wrapped.len() >= 3, "expected >=3 wrapped lines, got {wrapped:?}");

        for segment in &wrapped {
            assert!(
                segment.starts_with("§6§l"),
                "wrapped continuation must carry §6§l prefix, got {segment:?}"
            );
            let spans = parse_legacy_codes(segment);
            assert!(
                vanilla_spans_width(&spans) <= 60,
                "wrapped line exceeded 60px: width={} ({segment:?})",
                vanilla_spans_width(&spans)
            );
            assert_eq!(spans[0].style.color, ChatColor::Gold);
            assert!(spans[0].style.bold);
        }

        // Plain content concatenated across wrapped lines equals original plain text
        let joined_plain: String = wrapped
            .iter()
            .map(|s| spans_to_plain_text(&parse_legacy_codes(s)))
            .collect();
        assert_eq!(joined_plain, "Hello world from Project Valkyria");

        // Mixed style transition + explicit newline carry active codes cleanly
        let multi = "§aPrefix §c§oLine1\nLine2";
        let wrapped_multi = wrap_chat_line(multi, 320.0);
        assert_eq!(wrapped_multi, vec!["§aPrefix §r§c§oLine1", "§c§oLine2"]);

        // Edge cases
        assert_eq!(wrap_chat_line("", 320.0), vec![""]);
        assert_eq!(wrap_chat_line("§bKeep", 0.0), vec!["§bKeep"]);
        assert_eq!(wrap_chat_line("§bKeep", -10.0), vec!["§bKeep"]);
    }
}
