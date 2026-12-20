//! Book & Quill / Written Book Screen (`GuiScreenBook`)

use super::{
    BOOK_ARROW_HEIGHT, BOOK_ARROW_OFFSET_Y, BOOK_ARROW_WIDTH, BOOK_BUTTON_Y, BOOK_CANCEL_BUTTON_LABEL,
    BOOK_CHANNEL_EDIT, BOOK_CHANNEL_SIGN, BOOK_DONE_BUTTON_LABEL, BOOK_EDIT_TITLE_LABEL, BOOK_FINALIZE_BUTTON_LABEL,
    BOOK_FINALIZE_WARNING, BOOK_IMAGE_HEIGHT, BOOK_IMAGE_WIDTH, BOOK_INK_BLACK, BOOK_INSERT_CHECK_WIDTH,
    BOOK_MAX_PAGES, BOOK_MAX_PAGE_CHARS, BOOK_MAX_PAGE_HEIGHT_PX, BOOK_NEXT_ARROW_OFFSET_X,
    BOOK_PREV_ARROW_OFFSET_X, BOOK_SIGN_BUTTON_LABEL, BOOK_TEXT_WRAP_WIDTH, BOOK_TITLE_MAX_LEN, BOOK_TOP_Y,
    FONT_LINE_HEIGHT, UV_BOOK_NEXT_HOVER, UV_BOOK_NEXT_NORMAL, UV_BOOK_PAGE, UV_BOOK_PREV_HOVER,
    UV_BOOK_PREV_NORMAL, WHITE, get_format_from_string, size_string_to_width,
};
use super::book_json::{
    format_show_achievement_tooltip, format_show_entity_tooltip, format_show_item_tooltip,
    parse_written_book_json_page,
};
use crate::components::push_scaled_textured_rect;
use crate::components::buttons::push_vanilla_button_bg;
use crate::quad::measure_unicode_text;
use crate::screens::{
    BUTTON_HEIGHT, BUTTON_TEXT_DISABLED, BUTTON_TEXT_HOVERED, BUTTON_TEXT_NORMAL, BUTTON_WIDTH, ScreenDrawBatches,
    ScreenTexture, UV_BUTTON_DISABLED, UV_BUTTON_HOVERED, UV_BUTTON_NORMAL, mouse_to_gui, push_screen_text,
    push_vanilla_tooltip,
};
use crate::vanilla_hud::ScaledResolution;

/// Keyboard input events handled by [`BookScreenState::handle_key`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookKey {
    /// Printable character input (`ChatAllowedCharacters.isAllowedCharacter`).
    Char(char),
    /// Backspace (`Keyboard.KEY_BACK` / 14).
    Backspace,
    /// Return / Numpad Enter (`Keyboard.KEY_RETURN` / 28, `KEY_NUMPADENTER` / 156).
    Enter,
    /// Clipboard paste (`Ctrl+V`, `GuiScreen.isKeyComboCtrlV`).
    Paste(String),
    /// Escape (`Keyboard.KEY_ESCAPE` / 1) — closes screen without saving.
    Escape,
}

/// Actions emitted by [`BookScreenState::handle_key`] and [`book_click_at`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookAction {
    /// Close the book GUI without sending a custom payload packet.
    Cancel,
    /// Save edited pages to the server via `"MC|BEdit"` (`C17PacketCustomPayload`).
    SaveEdit(Vec<String>),
    /// Permanently sign the book via `"MC|BSign"` (`C17PacketCustomPayload`).
    SignBook { title: String, pages: Vec<String> },
    /// The active 0-based page index changed via Next/Previous page arrows.
    PageChanged(usize),
}

impl BookAction {
    /// Returns the exact vanilla 1.8.9 `C17PacketCustomPayload` channel name for this action.
    #[inline]
    pub const fn custom_payload_channel(&self) -> Option<&'static str> {
        match self {
            Self::SaveEdit(_) => Some(BOOK_CHANNEL_EDIT),
            Self::SignBook { .. } => Some(BOOK_CHANNEL_SIGN),
            Self::Cancel | Self::PageChanged(_) => None,
        }
    }
}

/// Interactive button identifiers in vanilla 1.8.9 `GuiScreenBook` (`GuiScreenBook.java:87-99`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BookButton {
    /// `id = 0` — `"Done"` (`gui.done`).
    Done,
    /// `id = 1` — Next page arrow (`23×13`).
    NextPage,
    /// `id = 2` — Previous page arrow (`23×13`).
    PreviousPage,
    /// `id = 3` — `"Sign"` (`book.signButton`).
    Sign,
    /// `id = 4` — `"Cancel"` (`gui.cancel`, signing mode only).
    Cancel,
    /// `id = 5` — `"Sign and Close"` (`book.finalizeButton`, signing mode only).
    Finalize,
}

impl BookButton {
    /// Exact vanilla 1.8.9 `GuiButton.id` (`GuiScreenBook.java:87-99`).
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::Done => 0,
            Self::NextPage => 1,
            Self::PreviousPage => 2,
            Self::Sign => 3,
            Self::Cancel => 4,
            Self::Finalize => 5,
        }
    }
}

/// Interactive click action parsed from a Written Book JSON `clickEvent` (`GuiScreenBook.java:377-403`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookJsonClick {
    /// `"open_url"`: open an HTTP/HTTPS URL (vanilla displays `GuiConfirmOpenLink`).
    OpenUrl(String),
    /// `"run_command"`: dispatch a chat message/command and close the book screen (`GuiScreenBook.java:397-399`).
    RunCommand(String),
    /// `"change_page"`: jump directly to a **0-based** page index (`Integer.parseInt(value) - 1`,
    /// `GuiScreenBook.java:385`).
    ChangePage(usize),
}

/// Interactive hover payload parsed from a Written Book JSON `hoverEvent` (`GuiScreen.java:186-249`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookJsonHover {
    /// `"show_text"`: formatted tooltip lines split on `'\n'` (`GuiScreen.java:228`).
    ShowText(Vec<String>),
    /// `"show_item"`: raw SNBT item tag payload (`GuiScreen.java:189-204`).
    ShowItem(String),
    /// `"show_entity"`: raw SNBT entity payload (`GuiScreen.java:205-226`).
    ShowEntity(String),
    /// `"show_achievement"`: achievement or statistic identifier (`GuiScreen.java:229-245`).
    ShowAchievement(String),
}

/// A single styled, interactive span on a wrapped Written Book JSON page line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookJsonSpan {
    /// Legacy `§`-formatted text for this span (preserving inherited color & style flags).
    pub formatted_text: String,
    /// Optional `clickEvent` (`open_url`, `run_command`, `change_page`) inherited or declared on this span.
    pub click_event: Option<BookJsonClick>,
    /// Optional `hoverEvent` (`show_text`, `show_item`, `show_entity`, `show_achievement`) on this span.
    pub hover_event: Option<BookJsonHover>,
}

/// Interactive client state for vanilla 1.8.9 `GuiScreenBook` (Book & Quill or Written Book).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookScreenState {
    /// Page contents (1..=50 pages).
    pub pages: Vec<String>,
    /// Current 0-based page index.
    pub curr_page: usize,
    /// `true` for editable Book & Quill (`writable_book`), `false` for read-only Written Book.
    pub is_unsigned: bool,
    /// Tracks whether the player modified pages or title (`GuiScreenBook.bookIsModified`).
    pub is_modified: bool,
    /// `true` when the player clicked `"Sign"` and is entering the book title.
    pub getting_signed: bool,
    /// Draft title in signing mode (max 16 chars) or book title for written books.
    pub title: String,
    /// Author player name rendered as `"by <author>"` in signing mode.
    pub author: String,
    /// Client tick counter (`updateScreen()` increments once per tick; cursor blinks every 6 ticks).
    pub update_count: u32,
    /// Parsed & 116px-wrapped interactive JSON pages for read-only Written Books (`GuiScreenBook.java:328-358`).
    written_json_pages: Vec<Option<Vec<Vec<BookJsonSpan>>>>,
}

impl Default for BookScreenState {
    fn default() -> Self {
        Self::new_unsigned("Player", Vec::new())
    }
}

impl BookScreenState {
    /// Creates an editable Book & Quill screen state (`bookIsUnsigned = true`).
    pub fn new_unsigned(author: impl Into<String>, mut pages: Vec<String>) -> Self {
        pages.truncate(BOOK_MAX_PAGES);
        if pages.is_empty() {
            pages.push(String::new());
        }
        Self {
            pages,
            curr_page: 0,
            is_unsigned: true,
            is_modified: false,
            getting_signed: false,
            title: String::new(),
            author: author.into(),
            update_count: 0,
            written_json_pages: Vec::new(),
        }
    }

    /// Creates a read-only Written Book screen state (`bookIsUnsigned = false`).
    ///
    /// Automatically parses JSON chat-component pages (`{...}` or `[...]`) into interactive
    /// `clickEvent` / `hoverEvent` spans while keeping plain-text pages untouched.
    pub fn new_signed(
        title: impl Into<String>,
        author: impl Into<String>,
        mut pages: Vec<String>,
    ) -> Self {
        pages.truncate(BOOK_MAX_PAGES);
        if pages.is_empty() {
            pages.push(String::new());
        }
        let mut written_json_pages = Vec::with_capacity(pages.len());
        for page in &mut pages {
            let trimmed = page.trim();
            if (trimmed.starts_with('{') || trimmed.starts_with('['))
                && let Some((formatted, wrapped)) = parse_written_book_json_page(trimmed)
            {
                *page = formatted;
                written_json_pages.push(Some(wrapped));
            } else {
                written_json_pages.push(None);
            }
        }
        Self {
            pages,
            curr_page: 0,
            is_unsigned: false,
            is_modified: false,
            getting_signed: false,
            title: title.into(),
            author: author.into(),
            update_count: 0,
            written_json_pages,
        }
    }

    /// Creates a read-only Written Book screen state directly from raw vanilla 1.8.9 JSON
    /// `IChatComponent` page strings (`GuiScreenBook.java:328-333`), preserving all styling,
    /// `clickEvent` (`open_url`, `run_command`, `change_page`), and `hoverEvent`
    /// (`show_text`, `show_item`, `show_entity`, `show_achievement`) spans.
    pub fn open_written_json(
        title: impl Into<String>,
        author: impl Into<String>,
        raw_pages: &[String],
    ) -> Self {
        let mut state = Self {
            pages: Vec::new(),
            curr_page: 0,
            is_unsigned: false,
            is_modified: false,
            getting_signed: false,
            title: title.into(),
            author: author.into(),
            update_count: 0,
            written_json_pages: Vec::new(),
        };
        state.set_written_pages_json(raw_pages);
        state
    }

    /// Parses and installs raw vanilla 1.8.9 JSON chat-component pages on this Written Book,
    /// preserving `clickEvent` and `hoverEvent` spans wrapped to `116px` (`GuiScreenBook.java:328-340`).
    ///
    /// Invalid or plain-text pages fall back cleanly to literal text without panicking.
    pub fn set_written_pages_json(&mut self, raw_pages: &[String]) {
        self.is_unsigned = false;
        self.getting_signed = false;
        self.pages.clear();
        self.written_json_pages.clear();

        let count = raw_pages.len().min(BOOK_MAX_PAGES);
        if count == 0 {
            self.pages.push(String::new());
            self.written_json_pages.push(None);
            self.curr_page = 0;
            return;
        }

        for raw in &raw_pages[..count] {
            if let Some((formatted, wrapped)) = parse_written_book_json_page(raw) {
                self.pages.push(formatted);
                self.written_json_pages.push(Some(wrapped));
            } else {
                self.pages.push(raw.clone());
                self.written_json_pages.push(None);
            }
        }
        if self.curr_page >= self.pages.len() {
            self.curr_page = self.pages.len() - 1;
        }
    }

    /// Returns the parsed, `116px`-wrapped interactive JSON span lines for the active Written Book
    /// page (`GuiScreenBook.field_175386_A`), or `None` for unsigned/plain-text pages.
    #[inline]
    pub fn current_json_lines(&self) -> Option<&[Vec<BookJsonSpan>]> {
        if self.is_unsigned || self.getting_signed {
            return None;
        }
        self.written_json_pages
            .get(self.curr_page)
            .and_then(|opt| opt.as_deref())
    }

    /// Advances the vanilla `GuiScreenBook.updateScreen()` tick counter (`updateCount++`).
    #[inline]
    pub fn tick(&mut self) {
        self.update_count = self.update_count.wrapping_add(1);
    }

    /// Total number of pages (`>= 1`).
    #[inline]
    pub fn total_pages(&self) -> usize {
        self.pages.len().max(1)
    }

    /// Returns the text of the currently active page (`""` if out of bounds).
    #[inline]
    pub fn current_page_text(&self) -> &str {
        self.pages.get(self.curr_page).map_or("", String::as_str)
    }

    /// Exact vanilla `book.pageIndicator` string: `"Page X of Y"` (`GuiScreenBook.java:312`).
    pub fn page_indicator(&self) -> String {
        let cur = (self.curr_page + 1).to_string();
        let tot = self.total_pages().to_string();
        crate::i18n_bridge::tr_fmt("book.pageIndicator", "Page %1$s of %2$s", &[&cur, &tot])
    }

    /// Returns `true` when the blinking `_` cursor is black (`§0_`) vs gray (`§7_`)
    /// (`this.updateCount / 6 % 2 == 0`, `GuiScreenBook.java:294, 321`).
    #[inline]
    pub const fn is_cursor_black(&self) -> bool {
        (self.update_count / 6).is_multiple_of(2)
    }

    /// Returns whether the Next Page arrow button is visible (`GuiScreenBook.java:109`).
    #[inline]
    pub fn next_page_visible(&self) -> bool {
        !self.getting_signed && (self.curr_page + 1 < self.total_pages() || self.is_unsigned)
    }

    /// Returns whether the Previous Page arrow button is visible (`GuiScreenBook.java:110`).
    #[inline]
    pub fn prev_page_visible(&self) -> bool {
        !self.getting_signed && self.curr_page > 0
    }

    /// Returns whether the `"Sign and Close"` button is enabled (`GuiScreenBook.java:116`).
    #[inline]
    pub fn finalize_enabled(&self) -> bool {
        self.is_unsigned && self.getting_signed && !self.title.trim().is_empty()
    }

    /// Appends a new blank page if editable and below the 50-page limit (`GuiScreenBook.java:194-200`).
    pub fn add_new_page(&mut self) -> bool {
        if self.is_unsigned && self.pages.len() < BOOK_MAX_PAGES {
            self.pages.push(String::new());
            self.is_modified = true;
            true
        } else {
            false
        }
    }

    /// Advances to the next page, creating a new page if unsigned and under the 50-page limit
    /// (`GuiScreenBook.java:170-178`).
    pub fn next_page(&mut self) -> Option<BookAction> {
        if self.curr_page + 1 < self.total_pages() {
            self.curr_page += 1;
            Some(BookAction::PageChanged(self.curr_page))
        } else if self.is_unsigned {
            self.add_new_page();
            if self.curr_page + 1 < self.total_pages() {
                self.curr_page += 1;
                Some(BookAction::PageChanged(self.curr_page))
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Moves back to the previous page if `curr_page > 0` (`GuiScreenBook.java:179-182`).
    pub fn prev_page(&mut self) -> Option<BookAction> {
        if self.curr_page > 0 {
            self.curr_page -= 1;
            Some(BookAction::PageChanged(self.curr_page))
        } else {
            None
        }
    }

    /// Returns a copy of `pages` with trailing empty pages stripped while preserving at least
    /// 1 page (`GuiScreenBook.java:123-130`).
    pub fn trimmed_pages(&self) -> Vec<String> {
        let mut out = if self.pages.is_empty() {
            vec![String::new()]
        } else {
            self.pages.clone()
        };
        while out.len() > 1 && out.last().is_some_and(String::is_empty) {
            out.pop();
        }
        out
    }

    /// Inserts `text` into the current page if it satisfies vanilla's height (`<= 128px` at `118px`
    /// wrap width with `"§0_"` appended) and length (`< 256` chars) limits (`GuiScreenBook.java:275-282`).
    pub fn page_insert(&mut self, text: &str) -> bool {
        if !self.is_unsigned || text.is_empty() {
            return false;
        }
        if self.pages.is_empty() {
            self.pages.push(String::new());
            self.curr_page = 0;
        }
        if self.curr_page >= self.pages.len() {
            return false;
        }
        let candidate = format!("{}{}", self.pages[self.curr_page], text);
        if candidate.chars().count() >= BOOK_MAX_PAGE_CHARS {
            return false;
        }
        let probe = format!("{candidate}§0_");
        let height_px = split_string_height_px(&probe, BOOK_INSERT_CHECK_WIDTH);
        if height_px <= BOOK_MAX_PAGE_HEIGHT_PX {
            self.pages[self.curr_page] = candidate;
            self.is_modified = true;
            true
        } else {
            false
        }
    }

    /// Processes a keyboard event in `GuiScreenBook.keyTyped` (`GuiScreenBook.java:203-262`).
    pub fn handle_key(&mut self, key: BookKey) -> Option<BookAction> {
        if matches!(key, BookKey::Escape) {
            return Some(BookAction::Cancel);
        }
        if !self.is_unsigned {
            return None;
        }

        if self.getting_signed {
            self.handle_key_in_title(key)
        } else {
            self.handle_key_in_book(key);
            None
        }
    }

    fn handle_key_in_book(&mut self, key: BookKey) {
        match key {
            BookKey::Paste(clip) => {
                let filtered: String = clip
                    .chars()
                    .filter(|&c| c == '\n' || is_chat_allowed_char(c))
                    .collect();
                let _ = self.page_insert(&filtered);
            }
            BookKey::Backspace => {
                if let Some(page) = self.pages.get_mut(self.curr_page)
                    && page.pop().is_some()
                {
                    self.is_modified = true;
                }
            }
            BookKey::Enter => {
                let _ = self.page_insert("\n");
            }
            BookKey::Char(ch) => {
                if is_chat_allowed_char(ch) {
                    let mut buf = [0u8; 4];
                    let _ = self.page_insert(ch.encode_utf8(&mut buf));
                }
            }
            BookKey::Escape => {}
        }
    }

    fn handle_key_in_title(&mut self, key: BookKey) -> Option<BookAction> {
        match key {
            BookKey::Backspace => {
                self.title.pop();
                None
            }
            BookKey::Enter => {
                let trimmed = self.title.trim();
                if !trimmed.is_empty() {
                    Some(BookAction::SignBook {
                        title: trimmed.to_string(),
                        pages: self.trimmed_pages(),
                    })
                } else {
                    None
                }
            }
            BookKey::Char(ch) => {
                if self.title.chars().count() < BOOK_TITLE_MAX_LEN && is_chat_allowed_char(ch) {
                    self.title.push(ch);
                    self.is_modified = true;
                }
                None
            }
            BookKey::Paste(_) | BookKey::Escape => None,
        }
    }
}

/// Exact vanilla `ChatAllowedCharacters.isAllowedCharacter` (delegated to `valkyria-core`).
#[inline]
pub const fn is_chat_allowed_char(ch: char) -> bool {
    valkyria_core::is_chat_allowed_char(ch)
}

/// Returns the `(book_left, book_top)` origin of the centered `192×192` book sheet in scaled GUI
/// pixels (`((sw - 192) / 2, 2)`, `GuiScreenBook.java:96-97, 288-289`).
#[inline]
pub const fn book_origin(res: ScaledResolution) -> (i32, i32) {
    ((res.scaled_width as i32 - BOOK_IMAGE_WIDTH) / 2, BOOK_TOP_Y)
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a visible [`BookButton`], or `None`
/// if the button is currently hidden in `state` (`GuiScreenBook.java:86-118`).
pub fn book_button_rect(
    res: ScaledResolution,
    state: &BookScreenState,
    button: BookButton,
) -> Option<(i32, i32, i32, i32)> {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let (book_left, book_top) = book_origin(res);
    match button {
        BookButton::Done => {
            if !state.is_unsigned {
                Some((gui_center_x - 100, BOOK_BUTTON_Y, BUTTON_WIDTH, BUTTON_HEIGHT))
            } else if !state.getting_signed {
                Some((gui_center_x + 2, BOOK_BUTTON_Y, 98, BUTTON_HEIGHT))
            } else {
                None
            }
        }
        BookButton::Sign => {
            if state.is_unsigned && !state.getting_signed {
                Some((gui_center_x - 100, BOOK_BUTTON_Y, 98, BUTTON_HEIGHT))
            } else {
                None
            }
        }
        BookButton::Finalize => {
            if state.is_unsigned && state.getting_signed {
                Some((gui_center_x - 100, BOOK_BUTTON_Y, 98, BUTTON_HEIGHT))
            } else {
                None
            }
        }
        BookButton::Cancel => {
            if state.is_unsigned && state.getting_signed {
                Some((gui_center_x + 2, BOOK_BUTTON_Y, 98, BUTTON_HEIGHT))
            } else {
                None
            }
        }
        BookButton::NextPage => {
            if state.next_page_visible() {
                Some((
                    book_left + BOOK_NEXT_ARROW_OFFSET_X,
                    book_top + BOOK_ARROW_OFFSET_Y,
                    BOOK_ARROW_WIDTH,
                    BOOK_ARROW_HEIGHT,
                ))
            } else {
                None
            }
        }
        BookButton::PreviousPage => {
            if state.prev_page_visible() {
                Some((
                    book_left + BOOK_PREV_ARROW_OFFSET_X,
                    book_top + BOOK_ARROW_OFFSET_Y,
                    BOOK_ARROW_WIDTH,
                    BOOK_ARROW_HEIGHT,
                ))
            } else {
                None
            }
        }
    }
}

const ALL_BOOK_BUTTONS: [BookButton; 6] = [
    BookButton::Sign,
    BookButton::Done,
    BookButton::Finalize,
    BookButton::Cancel,
    BookButton::NextPage,
    BookButton::PreviousPage,
];

/// Hit-tests visible [`BookButton`] controls at physical display pixel `(mouse_x_px, mouse_y_px)`.
pub fn book_button_at(
    res: ScaledResolution,
    state: &BookScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<BookButton> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for button in ALL_BOOK_BUTTONS {
        if let Some((bx, by, bw, bh)) = book_button_rect(res, state, button)
            && mouse_gui_x >= bx
            && mouse_gui_y >= by
            && mouse_gui_x < bx + bw
            && mouse_gui_y < by + bh
        {
            return Some(button);
        }
    }
    None
}

/// Hit-tests the wrapped Written Book JSON spans at physical display pixel
/// `(mouse_x_px, mouse_y_px)`, matching exact vanilla `GuiScreenBook.func_175385_b`
/// (`GuiScreenBook.java:405-437`).
pub fn book_hover_span_at<'a>(
    res: ScaledResolution,
    state: &'a BookScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<&'a BookJsonSpan> {
    let lines = state.current_json_lines()?;
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (book_left, book_top) = book_origin(res);

    let rel_x = mouse_gui_x - (book_left + 36);
    let rel_y = mouse_gui_y - (book_top + 32);
    if rel_x < 0 || rel_y < 0 || rel_x > BOOK_TEXT_WRAP_WIDTH {
        return None;
    }

    let max_lines = ((BOOK_MAX_PAGE_HEIGHT_PX / FONT_LINE_HEIGHT) as usize).min(lines.len());
    if max_lines == 0 || rel_y >= (max_lines as i32) * FONT_LINE_HEIGHT {
        return None;
    }

    let line_idx = (rel_y / FONT_LINE_HEIGHT) as usize;
    let line = lines.get(line_idx)?;
    let target_x = rel_x as f32;
    let mut cursor_x = 0.0f32;
    for span in line {
        cursor_x += measure_unicode_text(1.0, &span.formatted_text);
        if cursor_x > target_x {
            return Some(span);
        }
    }
    None
}

/// Resolves tooltip lines for a [`BookJsonHover`] event matching vanilla 1.8.9
/// `GuiScreen.handleComponentHover` (`GuiScreen.java:186-249`).
pub fn book_hover_tooltip_lines(hover: &BookJsonHover) -> Vec<String> {
    match hover {
        BookJsonHover::ShowText(lines) => lines.clone(),
        BookJsonHover::ShowItem(raw) => format_show_item_tooltip(raw),
        BookJsonHover::ShowEntity(raw) => format_show_entity_tooltip(raw),
        BookJsonHover::ShowAchievement(stat_id) => format_show_achievement_tooltip(stat_id),
    }
}

/// Hit-tests the Written Book at physical display pixel `(mouse_x_px, mouse_y_px)` and returns
/// the rendered hover tooltip lines if the hovered span carries a `hoverEvent`.
pub fn book_hover_tooltip_lines_at(
    res: ScaledResolution,
    state: &BookScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<Vec<String>> {
    let span = book_hover_span_at(res, state, mouse_x_px, mouse_y_px)?;
    let hover = span.hover_event.as_ref()?;
    let lines = book_hover_tooltip_lines(hover);
    if lines.is_empty() { None } else { Some(lines) }
}

/// Processes a left-click on an interactive Written Book JSON `clickEvent` span at physical
/// display pixel `(mouse_x_px, mouse_y_px)` (`GuiScreenBook.java:365-403`).
///
/// - `BookJsonClick::ChangePage(target_page)` validates `target_page < state.total_pages()` and
///   `target_page != state.curr_page`, updates `state.curr_page = target_page`, and returns
///   `Some(BookJsonClick::ChangePage(target_page))`.
/// - `BookJsonClick::OpenUrl` and `BookJsonClick::RunCommand` are returned directly for the host
///   screen to open `GuiConfirmOpenLink` or dispatch the command & close the book.
pub fn book_click_action_at(
    res: ScaledResolution,
    state: &mut BookScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<BookJsonClick> {
    let click = book_hover_span_at(res, state, mouse_x_px, mouse_y_px)?
        .click_event
        .clone()?;
    match click {
        BookJsonClick::ChangePage(target) => {
            if target < state.total_pages() && target != state.curr_page {
                state.curr_page = target;
                Some(BookJsonClick::ChangePage(target))
            } else {
                None
            }
        }
        other => Some(other),
    }
}

/// Processes a left-click on `GuiScreenBook` at display pixel `(mouse_x_px, mouse_y_px)`,
/// updating `state` and returning any resulting [`BookAction`] (`GuiScreenBook.java:163-192, 365-403`).
pub fn book_click_at(
    res: ScaledResolution,
    state: &mut BookScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<BookAction> {
    if let Some(button) = book_button_at(res, state, mouse_x_px, mouse_y_px) {
        return match button {
            BookButton::Done => {
                if state.is_unsigned && state.is_modified {
                    Some(BookAction::SaveEdit(state.trimmed_pages()))
                } else {
                    Some(BookAction::Cancel)
                }
            }
            BookButton::Sign => {
                if state.is_unsigned {
                    state.getting_signed = true;
                }
                None
            }
            BookButton::Cancel => {
                if state.getting_signed {
                    state.getting_signed = false;
                }
                None
            }
            BookButton::Finalize => {
                if state.finalize_enabled() {
                    Some(BookAction::SignBook {
                        title: state.title.trim().to_string(),
                        pages: state.trimmed_pages(),
                    })
                } else {
                    None
                }
            }
            BookButton::NextPage => state.next_page(),
            BookButton::PreviousPage => state.prev_page(),
        };
    }

    if let Some(BookJsonClick::ChangePage(target)) =
        book_click_action_at(res, state, mouse_x_px, mouse_y_px)
    {
        return Some(BookAction::PageChanged(target));
    }
    None
}

/// Wraps formatted text to `max_width_px` using exact vanilla 1.8.9 `FontRenderer.wrapFormattedStringToWidth`
/// rules (`FontRenderer.java:561-647`), propagating active `§` color/style codes across wrapped lines.
pub fn wrap_book_text(text: &str, max_width_px: i32) -> Vec<String> {
    let max_w = max_width_px.max(1);
    let mut lines = Vec::new();
    let mut remaining = text.to_string();

    loop {
        let split_byte = size_string_to_width(&remaining, max_w);
        if split_byte >= remaining.len() {
            lines.push(remaining);
            break;
        }
        let head = remaining[..split_byte].to_string();
        let tail_full = &remaining[split_byte..];
        let mut tail_chars = tail_full.chars();
        let next_ch = tail_chars.next();
        let consume_sep = matches!(next_ch, Some(' ' | '\n'));
        let tail_rest = if consume_sep {
            tail_chars.as_str()
        } else {
            tail_full
        };
        let carried_fmt = get_format_from_string(&head);
        lines.push(head);
        remaining = format!("{carried_fmt}{tail_rest}");
    }

    lines
}

/// Exact vanilla `FontRenderer.splitStringWidth` (`FONT_HEIGHT * listFormattedStringToWidth.size()`,
/// `FontRenderer.java:545-547`).
#[inline]
pub fn split_string_height_px(text: &str, max_width_px: i32) -> i32 {
    (wrap_book_text(text, max_width_px).len() as i32) * FONT_LINE_HEIGHT
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiScreenBook` draw batches at `((sw - 192)/2, 2)`.
pub fn build_book_screen(
    res: ScaledResolution,
    state: &BookScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return out;
    }

    let gui_scale = res.scale_factor as f32;
    let (book_left, book_top) = book_origin(res);
    let hovered = book_button_at(res, state, mouse_x_px, mouse_y_px);

    // 1. Centered 192×192 vanilla `textures/gui/book.png` page at (book_left, 2)
    //    + Next / Previous page arrows (`23×13` at `(0/23, 192/205)` in `book.png`)
    {
        let book = out.batch_mut(ScreenTexture::Book);
        push_scaled_textured_rect(
            book,
            book_left,
            book_top,
            BOOK_IMAGE_WIDTH,
            BOOK_IMAGE_HEIGHT,
            UV_BOOK_PAGE,
            WHITE,
            gui_scale,
        );
        if let Some((ax, ay, aw, ah)) = book_button_rect(res, state, BookButton::NextPage) {
            let uv = if hovered == Some(BookButton::NextPage) {
                UV_BOOK_NEXT_HOVER
            } else {
                UV_BOOK_NEXT_NORMAL
            };
            push_scaled_textured_rect(book, ax, ay, aw, ah, uv, WHITE, gui_scale);
        }
        if let Some((ax, ay, aw, ah)) = book_button_rect(res, state, BookButton::PreviousPage) {
            let uv = if hovered == Some(BookButton::PreviousPage) {
                UV_BOOK_PREV_HOVER
            } else {
                UV_BOOK_PREV_NORMAL
            };
            push_scaled_textured_rect(book, ax, ay, aw, ah, uv, WHITE, gui_scale);
        }
    }

    // 3. Bottom vanilla `widgets.png` buttons (`Sign`/`Done`, `Sign and Close`/`Cancel`, or `Done`)
    let done_label = crate::i18n_bridge::tr("gui.done", BOOK_DONE_BUTTON_LABEL);
    let sign_label = crate::i18n_bridge::tr("book.signButton", BOOK_SIGN_BUTTON_LABEL);
    let finalize_label =
        crate::i18n_bridge::tr("book.finalizeButton", BOOK_FINALIZE_BUTTON_LABEL);
    let cancel_label = crate::i18n_bridge::tr("gui.cancel", BOOK_CANCEL_BUTTON_LABEL);
    let button_entries: Vec<(BookButton, &str)> = if !state.is_unsigned {
        vec![(BookButton::Done, done_label.as_ref())]
    } else if state.getting_signed {
        vec![
            (BookButton::Finalize, finalize_label.as_ref()),
            (BookButton::Cancel, cancel_label.as_ref()),
        ]
    } else {
        vec![
            (BookButton::Sign, sign_label.as_ref()),
            (BookButton::Done, done_label.as_ref()),
        ]
    };

    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for &(button, _) in &button_entries {
        if let Some((bx, by, bw, bh)) = book_button_rect(res, state, button) {
            let enabled = match button {
                BookButton::Finalize => state.finalize_enabled(),
                _ => true,
            };
            let uv = if !enabled {
                UV_BUTTON_DISABLED
            } else if hovered == Some(button) {
                UV_BUTTON_HOVERED
            } else {
                UV_BUTTON_NORMAL
            };
            push_vanilla_button_bg(widgets, bx, by, bw, bh, uv, gui_scale);
        }
    }

    // 4. Book sheet text (no drop shadow, exact GuiScreenBook.java:291-358) + button labels
    // Routed through `push_screen_text` so both ASCII and Cyrillic (`unicode_page_04.png`) render natively.
    if state.getting_signed {
        let cursor_fmt = if state.is_cursor_black() { "§0_" } else { "§7_" };
        let title_display = if state.is_unsigned {
            format!("{}{}", state.title, cursor_fmt)
        } else {
            state.title.clone()
        };

        // "Enter Book Title:" centered in 116px column at y = book_top + 32
        let edit_title = crate::i18n_bridge::tr("book.editTitle", BOOK_EDIT_TITLE_LABEL);
        let edit_w = measure_unicode_text(1.0, &edit_title);
        push_screen_text(
            &mut out,
            ((book_left + 36) as f32 + (BOOK_TEXT_WRAP_WIDTH as f32 - edit_w) * 0.5) * gui_scale,
            ((book_top + 32) as f32) * gui_scale,
            gui_scale,
            &edit_title,
            BOOK_INK_BLACK,
            false,
        );

        // Draft title + blinking cursor centered at y = book_top + 48
        let title_w = measure_unicode_text(1.0, &title_display);
        push_screen_text(
            &mut out,
            ((book_left + 36) as f32 + (BOOK_TEXT_WRAP_WIDTH as f32 - title_w) * 0.5) * gui_scale,
            ((book_top + 48) as f32) * gui_scale,
            gui_scale,
            &title_display,
            BOOK_INK_BLACK,
            false,
        );

        // "by <author>" in dark gray (§8) centered at y = book_top + 58
        let by_author = crate::i18n_bridge::tr_fmt("book.byAuthor", "by %1$s", &[&state.author]);
        let by_w = measure_unicode_text(1.0, &by_author);
        let by_colored = format!("§8{by_author}");
        push_screen_text(
            &mut out,
            ((book_left + 36) as f32 + (BOOK_TEXT_WRAP_WIDTH as f32 - by_w) * 0.5) * gui_scale,
            ((book_top + 58) as f32) * gui_scale,
            gui_scale,
            &by_colored,
            BOOK_INK_BLACK,
            false,
        );

        // Finalize warning wrapped at 116px starting at (book_left + 36, book_top + 80)
        let finalize_warn =
            crate::i18n_bridge::tr("book.finalizeWarning", BOOK_FINALIZE_WARNING);
        for (idx, line) in wrap_book_text(&finalize_warn, BOOK_TEXT_WRAP_WIDTH)
            .iter()
            .enumerate()
        {
            push_screen_text(
                &mut out,
                ((book_left + 36) as f32) * gui_scale,
                ((book_top + 80 + (idx as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale,
                gui_scale,
                line,
                BOOK_INK_BLACK,
                false,
            );
        }
    } else {
        // Right-aligned "Page X of Y" at (book_left - width + 192 - 44, book_top + 16)
        let indicator = state.page_indicator();
        let ind_w = measure_unicode_text(1.0, &indicator);
        push_screen_text(
            &mut out,
            ((book_left + BOOK_IMAGE_WIDTH - 44) as f32 - ind_w) * gui_scale,
            ((book_top + 16) as f32) * gui_scale,
            gui_scale,
            &indicator,
            BOOK_INK_BLACK,
            false,
        );

        // Page text: structured JSON spans (when parsed on a Written Book, `GuiScreenBook.java:346-358`)
        // or plain wrapped text + blinking cursor (`GuiScreenBook.java:318-345`).
        let max_lines = (BOOK_MAX_PAGE_HEIGHT_PX / FONT_LINE_HEIGHT) as usize;
        if let Some(json_lines) = state.current_json_lines() {
            for (idx, line) in json_lines.iter().take(max_lines).enumerate() {
                let mut cursor_x = ((book_left + 36) as f32) * gui_scale;
                let line_y = ((book_top + 32 + (idx as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale;
                for span in line {
                    let adv = push_screen_text(
                        &mut out,
                        cursor_x,
                        line_y,
                        gui_scale,
                        &span.formatted_text,
                        BOOK_INK_BLACK,
                        false,
                    );
                    cursor_x += adv;
                }
            }
        } else {
            let mut page_display = state.current_page_text().to_string();
            if state.is_unsigned {
                if state.is_cursor_black() {
                    page_display.push_str("§0_");
                } else {
                    page_display.push_str("§7_");
                }
            }
            let trimmed = page_display.trim_end_matches('\n');
            for (idx, line) in wrap_book_text(trimmed, BOOK_TEXT_WRAP_WIDTH)
                .iter()
                .take(max_lines)
                .enumerate()
            {
                push_screen_text(
                    &mut out,
                    ((book_left + 36) as f32) * gui_scale,
                    ((book_top + 32 + (idx as i32) * FONT_LINE_HEIGHT) as f32) * gui_scale,
                    gui_scale,
                    line,
                    BOOK_INK_BLACK,
                    false,
                );
            }
        }
    }

    // Centered shadowed button labels (`GuiButton.drawButton`)
    for &(button, label) in &button_entries {
        if let Some((bx, by, bw, bh)) = book_button_rect(res, state, button) {
            let enabled = match button {
                BookButton::Finalize => state.finalize_enabled(),
                _ => true,
            };
            let text_color = if !enabled {
                BUTTON_TEXT_DISABLED
            } else if hovered == Some(button) {
                BUTTON_TEXT_HOVERED
            } else {
                BUTTON_TEXT_NORMAL
            };
            let label_w = measure_unicode_text(1.0, label);
            let lx = ((bx as f32) + ((bw as f32) - label_w) * 0.5) * gui_scale;
            let ly = ((by + (bh - 8) / 2) as f32) * gui_scale;
            push_screen_text(&mut out, lx, ly, gui_scale, label, text_color, true);
        }
    }

    // Written Book JSON `hoverEvent` tooltip (`GuiScreenBook.java:354-357`, `GuiScreen.java:186-249`)
    if let Some(tooltip_lines) = book_hover_tooltip_lines_at(res, state, mouse_x_px, mouse_y_px)
        && let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px)
    {
        push_vanilla_tooltip(&mut out, res, &tooltip_lines, mouse_gui_x, mouse_gui_y);
    }

    out.prune_empty();
    out
}
