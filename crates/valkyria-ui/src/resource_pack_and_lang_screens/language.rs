//! Language Selection Screen (`GuiLanguage.java`)

use super::{
    BLACK, LANGUAGE_LIST_BOTTOM_MARGIN, LANGUAGE_LIST_TOP, LANGUAGE_LIST_WIDTH, LANGUAGE_SCROLLBAR_X_OFFSET,
    LANGUAGE_SLOT_HEIGHT, OPTION_BUTTON_WIDTH, SUBTEXT_GRAY_COLOR, TRANSPARENT_BLACK, WHITE,
    compute_scrollbar_thumb_rect, push_vanilla_scrollbar, sanitize_scroll,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_gradient_rect, push_scaled_rect};
use crate::components::background::{push_options_bg_tiled_region, push_scrolled_background};
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_text};
use crate::debug_and_widgets::{SLOT_SCROLLBAR_WIDTH, SLOT_SELECTION_BORDER_COLOR, SLOT_SELECTION_FILL_COLOR};
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_unicode_text, push_unicode_text_paged};
use crate::screens::{BUTTON_HEIGHT, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// A single vanilla 1.8.9 language entry (`net.minecraft.client.resources.Language`).
///
/// Uses [`Cow<'static, str>`] fields so static built-in catalogs (`VANILLA_189_LANGUAGES`) stay
/// zero-allocation while dynamic runtime catalogs (e.g. all 91 vanilla languages parsed from
/// `pack.mcmeta`) construct cleanly without leaking memory.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LanguageEntry {
    /// Vanilla 1.8.9 locale code (e.g. `"en_US"`, `"ru_RU"`, `"ja_JP"`).
    pub code: Cow<'static, str>,
    /// Localized language name (e.g. `"English"`, `"Русский"`, `"Deutsch"`).
    pub name: Cow<'static, str>,
    /// Localized region name (e.g. `"US"`, `"Россия"`, `"Deutschland"`).
    pub region: Cow<'static, str>,
    /// Whether this language is right-to-left / bidirectional (e.g. Arabic, Hebrew).
    pub bidirectional: bool,
}

impl LanguageEntry {
    /// Constructs a static zero-allocation [`LanguageEntry`] for compile-time catalogs.
    #[inline]
    pub const fn new_static(
        code: &'static str,
        name: &'static str,
        region: &'static str,
        bidirectional: bool,
    ) -> Self {
        Self {
            code: Cow::Borrowed(code),
            name: Cow::Borrowed(name),
            region: Cow::Borrowed(region),
            bidirectional,
        }
    }

    /// Constructs a [`LanguageEntry`] from either static `&'static str` or owned `String` values
    /// (such as all 91 vanilla 1.8.9 languages loaded dynamically from `pack.mcmeta`).
    #[inline]
    pub fn new(
        code: impl Into<Cow<'static, str>>,
        name: impl Into<Cow<'static, str>>,
        region: impl Into<Cow<'static, str>>,
        bidirectional: bool,
    ) -> Self {
        Self {
            code: code.into(),
            name: name.into(),
            region: region.into(),
            bidirectional,
        }
    }

    /// Exact vanilla 1.8.9 `Language.toString()` format: `"{name} ({region})"`.
    pub fn display_label(&self) -> String {
        format!("{} ({})", self.name, self.region)
    }
}

/// Built-in fallback catalog of vanilla Minecraft 1.8.9 languages aligned with
/// `valkyria_assets::i18n::SUPPORTED_LANGUAGES`, sorted alphabetically by language code
/// matching `LanguageManager.getLanguages()` (`TreeSet<Language>`).
///
/// For the full 91-language vanilla catalog parsed from `pack.mcmeta`, pass a dynamic
/// `&[LanguageEntry]` slice to [`LanguageScreenState::from_languages`] or
/// [`LanguageScreenState::set_languages`].
pub const VANILLA_189_LANGUAGES: &[LanguageEntry] = &[
    LanguageEntry::new_static("ar_SA", "العربية", "العالم العربي", true),
    LanguageEntry::new_static("bg_BG", "Български", "България", false),
    LanguageEntry::new_static("cs_CZ", "Čeština", "Česko", false),
    LanguageEntry::new_static("da_DK", "Dansk", "Danmark", false),
    LanguageEntry::new_static("de_DE", "Deutsch", "Deutschland", false),
    LanguageEntry::new_static("el_GR", "Ελληνικά", "Ελλάδα", false),
    LanguageEntry::new_static("en_AU", "English", "Australia", false),
    LanguageEntry::new_static("en_CA", "English", "Canada", false),
    LanguageEntry::new_static("en_GB", "English", "UK", false),
    LanguageEntry::new_static("en_PT", "Pirate Speak", "The Seven Seas", false),
    LanguageEntry::new_static("en_US", "English", "US", false),
    LanguageEntry::new_static("es_ES", "Español", "España", false),
    LanguageEntry::new_static("es_MX", "Español", "México", false),
    LanguageEntry::new_static("fi_FI", "Suomi", "Suomi", false),
    LanguageEntry::new_static("fr_CA", "Français", "Canada", false),
    LanguageEntry::new_static("fr_FR", "Français", "France", false),
    LanguageEntry::new_static("he_IL", "עברית", "ישראל", true),
    LanguageEntry::new_static("hu_HU", "Magyar", "Magyarország", false),
    LanguageEntry::new_static("it_IT", "Italiano", "Italia", false),
    LanguageEntry::new_static("ja_JP", "日本語", "日本", false),
    LanguageEntry::new_static("ko_KR", "한국어", "대한민국", false),
    LanguageEntry::new_static("lol_US", "LOLCAT", "Kingdom of Cats", false),
    LanguageEntry::new_static("nb_NO", "Norsk", "Norge", false),
    LanguageEntry::new_static("nl_NL", "Nederlands", "Nederland", false),
    LanguageEntry::new_static("no_NO", "Norsk", "Norge", false),
    LanguageEntry::new_static("pl_PL", "Polski", "Polska", false),
    LanguageEntry::new_static("pt_BR", "Português", "Brasil", false),
    LanguageEntry::new_static("pt_PT", "Português", "Portugal", false),
    LanguageEntry::new_static("ro_RO", "Română", "România", false),
    LanguageEntry::new_static("ru_RU", "Русский", "Россия", false),
    LanguageEntry::new_static("sk_SK", "Slovenčina", "Slovensko", false),
    LanguageEntry::new_static("sv_SE", "Svenska", "Sverige", false),
    LanguageEntry::new_static("th_TH", "ภาษาไทย", "ประเทศไทย", false),
    LanguageEntry::new_static("tr_TR", "Türkçe", "Türkiye", false),
    LanguageEntry::new_static("uk_UA", "Українська", "Україна", false),
    LanguageEntry::new_static("vi_VN", "Tiếng Việt", "Việt Nam", false),
    LanguageEntry::new_static("zh_CN", "简体中文", "中国", false),
    LanguageEntry::new_static("zh_TW", "繁體中文", "台灣", false),
];

/// Looks up a [`LanguageEntry`] in [`VANILLA_189_LANGUAGES`] by its locale code (e.g. `"en_US"`).
#[cfg(test)]
pub(super) fn find_vanilla_language(code: &str) -> Option<&'static LanguageEntry> {
    VANILLA_189_LANGUAGES
        .iter()
        .find(|l| l.code.eq_ignore_ascii_case(code))
}

/// Bottom footer buttons on `GuiLanguage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LanguageButton {
    /// `id = 100` — `"Force Unicode Font: OFF/ON"` `(sw/2 - 155, sh - 38, 150, 20)`.
    ForceUnicodeFont,
    /// `id = 6` — `"Done"` `(sw/2 + 5, sh - 38, 150, 20)`.
    Done,
}

const LANGUAGE_BUTTONS: [LanguageButton; 2] = [
    LanguageButton::ForceUnicodeFont,
    LanguageButton::Done,
];

impl LanguageButton {
    /// Exact vanilla 1.8.9 `GuiButton.id` (`GuiLanguage.java:31, 38`).
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::ForceUnicodeFont => 100,
            Self::Done => 6,
        }
    }
}

/// Interactive actions returned by [`language_click_at`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LanguageAction {
    /// Selected a language row in the list (carries the chosen language `code`, e.g. `"de_DE"`).
    SelectLanguage(String),
    /// Toggled `"Force Unicode Font"` (carries the updated boolean value).
    ToggleForceUnicode(bool),
    /// Clicked `"Done"` (`id = 6`).
    Done,
}

/// Interactive state for the vanilla 1.8.9 `GuiLanguage` screen.
#[derive(Clone, Debug, PartialEq)]
pub struct LanguageScreenState {
    /// Ordered list of selectable languages (defaults to [`VANILLA_189_LANGUAGES`]).
    pub languages: Vec<LanguageEntry>,
    /// Active locale code (vanilla default `"en_US"`).
    pub selected_code: String,
    /// `GameSettings.forceUnicodeFont` toggle (vanilla default `false`).
    pub force_unicode_font: bool,
    /// Vertical scroll offset in scaled GUI pixels.
    pub scroll_amount: f32,
    /// Whether the scrollbar thumb is currently being dragged.
    pub is_dragging_scrollbar: bool,
    drag_grab_offset_y: f32,
}

impl Default for LanguageScreenState {
    fn default() -> Self {
        Self::new("en_US", false)
    }
}

impl LanguageScreenState {
    /// Creates a new `GuiLanguage` state populated with [`VANILLA_189_LANGUAGES`].
    pub fn new(selected_code: impl Into<String>, force_unicode_font: bool) -> Self {
        Self::with_languages(VANILLA_189_LANGUAGES.to_vec(), selected_code, force_unicode_font)
    }

    /// Creates a `GuiLanguage` state populated from a dynamic slice of languages (e.g. all 91
    /// vanilla languages loaded from `pack.mcmeta`). Falls back to [`VANILLA_189_LANGUAGES`] if empty.
    pub fn from_languages(
        languages: &[LanguageEntry],
        selected_code: impl Into<String>,
        force_unicode_font: bool,
    ) -> Self {
        let entries = if languages.is_empty() {
            VANILLA_189_LANGUAGES.to_vec()
        } else {
            languages.to_vec()
        };
        Self::with_languages(entries, selected_code, force_unicode_font)
    }

    /// Creates a `GuiLanguage` state with a custom owned language list.
    pub fn with_languages(
        languages: Vec<LanguageEntry>,
        selected_code: impl Into<String>,
        force_unicode_font: bool,
    ) -> Self {
        Self {
            languages,
            selected_code: selected_code.into(),
            force_unicode_font,
            scroll_amount: 0.0,
            is_dragging_scrollbar: false,
            drag_grab_offset_y: 0.0,
        }
    }

    /// Replaces the displayed language list dynamically (e.g. after loading `pack.mcmeta`),
    /// preserving `selected_code` and `force_unicode_font`.
    pub fn set_languages(&mut self, languages: &[LanguageEntry]) {
        if !languages.is_empty() {
            self.languages = languages.to_vec();
            self.scroll_amount = 0.0;
        }
    }

    /// Returns the currently selected [`LanguageEntry`], if present in `languages`.
    pub fn selected_language(&self) -> Option<&LanguageEntry> {
        self.languages
            .iter()
            .find(|l| l.code.eq_ignore_ascii_case(&self.selected_code))
    }

    /// Returns the index of `selected_code` in `languages`, if present.
    pub fn selected_index(&self) -> Option<usize> {
        self.languages
            .iter()
            .position(|l| l.code.eq_ignore_ascii_case(&self.selected_code))
    }

    /// Exact vanilla button display string (`"Force Unicode Font: ON"` / `"Force Unicode Font: OFF"`).
    #[inline]
    pub const fn force_unicode_label(&self) -> &'static str {
        if self.force_unicode_font {
            "Force Unicode Font: ON"
        } else {
            "Force Unicode Font: OFF"
        }
    }

    /// Total scrollable content height in scaled GUI pixels (`languages.len() * 18`, `GuiLanguage.java:121`).
    #[inline]
    pub fn content_height(&self) -> i32 {
        (self.languages.len().min(i32::MAX as usize) as i32).saturating_mul(LANGUAGE_SLOT_HEIGHT)
    }

    /// Maximum valid vertical scroll offset (`GuiSlot.func_148135_f`).
    #[inline]
    pub fn max_scroll(&self, res: ScaledResolution) -> f32 {
        let (_, top, _, bottom) = language_list_bounds(res);
        let visible = (bottom - top - 4).max(0);
        (self.content_height() - visible).max(0) as f32
    }

    /// Clamps `scroll_amount` into `0.0..=max_scroll(res)`.
    #[inline]
    pub fn clamp_scroll(&mut self, res: ScaledResolution) {
        let max = self.max_scroll(res);
        self.scroll_amount = sanitize_scroll(self.scroll_amount, max);
    }

    #[inline]
    fn clamped_scroll_i32(&self, res: ScaledResolution) -> i32 {
        sanitize_scroll(self.scroll_amount, self.max_scroll(res)).round() as i32
    }

    /// Exact vanilla `GuiLanguage.List` scrollbar X coordinate (`sw / 2 + 124`, clamped within screen).
    #[inline]
    pub fn scrollbar_x(res: ScaledResolution) -> i32 {
        let gui_width = res.scaled_width as i32;
        let ideal = gui_width / 2 + LANGUAGE_SCROLLBAR_X_OFFSET;
        let max_x = (gui_width - SLOT_SCROLLBAR_WIDTH).max(0);
        ideal.clamp(0, max_x)
    }

    /// Returns `(x, y, width, height)` for the scrollbar thumb, or `None` when all rows fit.
    pub fn scrollbar_thumb_rect(&self, res: ScaledResolution) -> Option<(i32, i32, i32, i32)> {
        let (_, top, _, bottom) = language_list_bounds(res);
        let max_scroll = self.max_scroll(res);
        compute_scrollbar_thumb_rect(
            Self::scrollbar_x(res),
            top,
            bottom,
            self.content_height(),
            sanitize_scroll(self.scroll_amount, max_scroll),
            max_scroll,
        )
    }

    /// Scrolls the language list by `slot_height / 2 = 9px` per mouse wheel notch (`GuiSlot.java:300`).
    pub fn handle_mouse_wheel(&mut self, res: ScaledResolution, wheel_delta: f32) {
        if !wheel_delta.is_finite() || wheel_delta == 0.0 {
            return;
        }
        let step = (LANGUAGE_SLOT_HEIGHT as f32) * 0.5;
        let max = self.max_scroll(res);
        self.scroll_amount = sanitize_scroll(self.scroll_amount - wheel_delta * step, max);
    }

    /// Updates scroll position while dragging the scrollbar thumb.
    pub fn handle_mouse_drag(&mut self, res: ScaledResolution, mouse_y_px: f32) {
        if !self.is_dragging_scrollbar {
            return;
        }
        let Some((_, my)) = mouse_to_gui(res, 0.0, mouse_y_px) else {
            return;
        };
        if let Some((_, _, _, thumb_h)) = self.scrollbar_thumb_rect(res) {
            self.update_scroll_from_drag_y(res, my as f32, thumb_h);
        }
    }

    /// Releases scrollbar drag state.
    #[inline]
    pub fn handle_mouse_release(&mut self) {
        self.is_dragging_scrollbar = false;
    }

    fn update_scroll_from_drag_y(&mut self, res: ScaledResolution, my: f32, thumb_h: i32) {
        let (_, top, _, bottom) = language_list_bounds(res);
        let travel = (bottom - top - thumb_h).max(1) as f32;
        let thumb_top = my - self.drag_grab_offset_y;
        let frac = ((thumb_top - top as f32) / travel).clamp(0.0, 1.0);
        let max = self.max_scroll(res);
        self.scroll_amount = sanitize_scroll(frac * max, max);
    }

    /// Hit-tests which language row lies under physical pixel `(mouse_x_px, mouse_y_px)`.
    pub fn row_at(&self, res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<usize> {
        let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
        self.row_at_gui(res, mouse_gui_x, mouse_gui_y)
    }

    /// Hit-tests which language row lies under scaled GUI `(mx, my)`
    /// (`GuiSlot.getSlotIndexFromScreenCoords`, `GuiSlot.java:91-101`).
    pub fn row_at_gui(&self, res: ScaledResolution, mx: i32, my: i32) -> Option<usize> {
        let (list_left, top, list_w, bottom) = language_list_bounds(res);
        if mx < list_left
            || mx >= list_left + list_w
            || mx >= Self::scrollbar_x(res)
            || my < top
            || my >= bottom
        {
            return None;
        }
        let scroll = self.clamped_scroll_i32(res);
        let rel_y = my - top + scroll - 4;
        if rel_y < 0 {
            return None;
        }
        let idx = (rel_y / LANGUAGE_SLOT_HEIGHT) as usize;
        if idx < self.languages.len() {
            Some(idx)
        } else {
            None
        }
    }
}

/// Returns `(list_left, top, list_width, bottom)` in scaled GUI pixels for `GuiLanguage.List`.
///
/// Exact `GuiLanguage.java:87`: `top = 32`, `bottom = sh - 61`, centered `width = 220`.
#[inline]
pub fn language_list_bounds(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let list_w = LANGUAGE_LIST_WIDTH.min((gui_width - 12).max(0));
    let list_left = (gui_width - list_w) / 2;
    let top = LANGUAGE_LIST_TOP;
    let bottom = (gui_height - LANGUAGE_LIST_BOTTOM_MARGIN).max(top);
    (list_left, top, list_w, bottom)
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a `GuiLanguage` footer button.
///
/// Exact `GuiLanguage.java:30-38`:
/// - `ForceUnicodeFont` (`id = 100`): `(sw / 2 - 155, sh - 38, 150, 20)`
/// - `Done` (`id = 6`): `(sw / 2 + 5, sh - 38, 150, 20)`
#[inline]
pub const fn language_button_rect(
    res: ScaledResolution,
    button: LanguageButton,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let gui_height = res.scaled_height as i32;
    match button {
        LanguageButton::ForceUnicodeFont => {
            (gui_center_x - 155, gui_height - 38, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
        LanguageButton::Done => (gui_center_x - 155 + 160, gui_height - 38, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
    }
}

/// Hit-tests the two bottom buttons on `GuiLanguage`.
pub fn language_button_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<LanguageButton> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for button in LANGUAGE_BUTTONS {
        let (bx, by, bw, bh) = language_button_rect(res, button);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(button);
        }
    }
    None
}

/// Handles a left mouse click on `GuiLanguage` at physical pixel `(mouse_x_px, mouse_y_px)`.
pub fn language_click_at(
    res: ScaledResolution,
    state: &mut LanguageScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<LanguageAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

    // 1. Footer buttons first
    for button in LANGUAGE_BUTTONS {
        let (bx, by, bw, bh) = language_button_rect(res, button);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return match button {
                LanguageButton::ForceUnicodeFont => {
                    state.force_unicode_font = !state.force_unicode_font;
                    Some(LanguageAction::ToggleForceUnicode(state.force_unicode_font))
                }
                LanguageButton::Done => Some(LanguageAction::Done),
            };
        }
    }

    let (_, top, _, bottom) = language_list_bounds(res);
    if mouse_gui_y < top || mouse_gui_y >= bottom {
        return None;
    }

    // 2. Scrollbar hit-testing
    if let Some((sb_x, thumb_y, sb_w, thumb_h)) = state.scrollbar_thumb_rect(res)
        && mouse_gui_x >= sb_x
        && mouse_gui_x < sb_x + sb_w
    {
        state.is_dragging_scrollbar = true;
        if mouse_gui_y >= thumb_y && mouse_gui_y < thumb_y + thumb_h {
            state.drag_grab_offset_y = (mouse_gui_y - thumb_y) as f32;
        } else {
            state.drag_grab_offset_y = (thumb_h as f32) * 0.5;
            state.update_scroll_from_drag_y(res, mouse_gui_y as f32, thumb_h);
        }
        return None;
    }

    // 3. Language row click -> immediately selects language (`GuiLanguage.List.elementClicked`)
    if let Some(idx) = state.row_at_gui(res, mouse_gui_x, mouse_gui_y) {
        let code = state.languages[idx].code.to_string();
        state.selected_code = code.clone();
        return Some(LanguageAction::SelectLanguage(code));
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiLanguage` draw batches.
pub fn build_language_screen(
    res: ScaledResolution,
    state: &LanguageScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_language_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 `GuiLanguage` draw batches into `out`.
pub fn build_language_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &LanguageScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let (list_left, top, list_w, bottom) = language_list_bounds(res);
    let scroll = state.clamped_scroll_i32(res);
    let hovered_btn = language_button_at(res, mouse_x_px, mouse_y_px);

    // 1. Recessed scrolled `options_background.png` list viewport (`32/255` tint)
    if bottom > top {
        push_scrolled_background(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        top,
        gui_width,
        bottom - top,
        gui_scale,
        true,
        scroll,
    );
    }

    // 2. Visible language rows inside `[top, bottom)` (`GuiLanguage.java:130-136`)
    let mut row_solid = UiDrawList::new();
    let mut row_ascii = UiDrawList::new();
    let mut row_unicode_pages: BTreeMap<u8, UiDrawList> = BTreeMap::new();
    let base_y = top + 4 - scroll;
    let slot_inner_h = LANGUAGE_SLOT_HEIGHT - 4;

    for (idx, lang) in state.languages.iter().enumerate() {
        let slot_y = base_y + (idx as i32) * LANGUAGE_SLOT_HEIGHT;
        if slot_y > bottom || slot_y + slot_inner_h < top {
            continue;
        }

        let is_selected = lang.code.eq_ignore_ascii_case(&state.selected_code);

        if is_selected {
            push_scaled_rect(
                &mut row_solid,
                list_left,
                slot_y - 2,
                list_w,
                slot_inner_h + 4,
                SLOT_SELECTION_BORDER_COLOR,
                gui_scale,
            );
            push_scaled_rect(
                &mut row_solid,
                list_left + 1,
                slot_y - 1,
                (list_w - 2).max(0),
                slot_inner_h + 2,
                SLOT_SELECTION_FILL_COLOR,
                gui_scale,
            );
        }

        let label = lang.display_label();
        let w = measure_unicode_text(1.0, &label);
        push_unicode_text_paged(
            &mut row_ascii,
            &mut row_unicode_pages,
            Some(&mut row_solid),
            ((gui_width / 2) as f32 - w * 0.5) * gui_scale,
            ((slot_y + 1) as f32) * gui_scale,
            gui_scale,
            &label,
            WHITE,
            true,
        );
    }

    out.push(ScreenTexture::Solid, row_solid);
    out.push(ScreenTexture::FontAscii, row_ascii);
    for (page, list) in row_unicode_pages {
        out.push(ScreenTexture::for_unicode_page(page), list);
    }

    // 3. Top (`0..top`) and bottom (`bottom..sh`) `options_background.png` overlays (`64/255` tint)
    {
        let overlay = out.batch_mut(ScreenTexture::OptionsBackground);
        push_options_bg_tiled_region(overlay, 0, 0, gui_width, top, gui_scale, false);
        if gui_height > bottom {
            push_options_bg_tiled_region(overlay, 0, bottom, gui_width, gui_height - bottom, gui_scale, false);
        }
    }

    // 4. 4px black edge shadows + vanilla 6px scrollbar
    if bottom > top {
        let solid = out.batch_mut(ScreenTexture::Solid);
        push_scaled_gradient_rect(solid, 0, top, gui_width, 4, BLACK, TRANSPARENT_BLACK, gui_scale);
        push_scaled_gradient_rect(solid, 0, bottom - 4, gui_width, 4, TRANSPARENT_BLACK, BLACK, gui_scale);

        if let Some((sb_x, thumb_y, sb_w, thumb_h)) = state.scrollbar_thumb_rect(res) {
            push_vanilla_scrollbar(solid, sb_x, top, bottom, thumb_y, sb_w, thumb_h, gui_scale);
        }
    }

    // 5. Footer buttons (`widgets.png`)
    {
        let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
        for button in LANGUAGE_BUTTONS {
            let (bx, by, bw, bh) = language_button_rect(res, button);
            let hovered = hovered_btn == Some(button);
            push_vanilla_button_bg(widgets, bx, by, bw, bh, button_uv(true, hovered), gui_scale);
        }
    }

    // 6. Title, warning string, and button labels (`GuiLanguage.java:77-78`)
    {
        let title = tr("options.language", "Language...");
        let warning = tr(
            "options.languageWarning",
            "(Language translations may not be 100% accurate)",
        );
        push_centered_text(out, gui_width / 2, 16, &title, WHITE, gui_scale);
        push_centered_text(
            out,
            gui_width / 2,
            gui_height - 56,
            &warning,
            SUBTEXT_GRAY_COLOR,
            gui_scale,
        );

        let force_prefix = tr("options.forceUnicodeFont", "Force Unicode Font");
        let force_state = if state.force_unicode_font {
            tr("options.on", "ON")
        } else {
            tr("options.off", "OFF")
        };
        let force_label = format!("{force_prefix}: {force_state}");
        let done_label = tr("gui.done", "Done");
        for button in LANGUAGE_BUTTONS {
            let (bx, by, bw, bh) = language_button_rect(res, button);
            let hovered = hovered_btn == Some(button);
            let label = match button {
                LanguageButton::ForceUnicodeFont => force_label.as_str(),
                LanguageButton::Done => done_label.as_ref(),
            };
            push_centered_button_label(
                out,
                bx,
                by,
                bw,
                bh,
                label,
                button_text_color(true, hovered),
                gui_scale,
            );
        }
    }

    out.prune_empty();
}
