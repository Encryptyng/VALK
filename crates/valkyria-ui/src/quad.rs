use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use bytemuck::{Pod, Zeroable};

/// Global animated tick salt for vanilla `§k` obfuscated text (`FontRenderer.java:403-411`).
static OBFUSCATION_SALT: AtomicU32 = AtomicU32::new(0);

/// Sets the animated tick/frame salt used to scramble `§k` obfuscated glyphs.
#[inline]
pub fn set_obfuscation_tick(tick: u32) {
    OBFUSCATION_SALT.store(tick, Ordering::Relaxed);
}

/// Returns the current animated tick/frame salt used to scramble `§k` obfuscated glyphs.
#[inline]
pub fn obfuscation_tick() -> u32 {
    OBFUSCATION_SALT.load(Ordering::Relaxed)
}

/// Advances the animated `§k` obfuscation salt by 1 and returns the new value.
#[inline]
pub fn advance_obfuscation_tick() -> u32 {
    OBFUSCATION_SALT.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

/// Sentinel UV coordinate indicating a solid-colored quad in `ui.wgsl` (`uv.x < 0.0`).
pub const SOLID_UV: [f32; 2] = [-1.0, -1.0];

/// Exact alpha-masked enchantment glint sentinel color coordinated with `ui.wgsl` (`color.a < 0.0`).
///
/// Emitted into the item's own texture atlas batch (`ItemAtlas` / `BlockAtlas` / `BlockIconAtlas`)
/// with the item's exact `[u0, v0, u1, v1]` UV rect so `ui.wgsl` discards transparent pixels
/// (`item_tex.a < 0.1`) and composites scrolling vanilla `enchanted_item_glint.png` ONLY on the
/// item silhouette.
pub const ITEM_GLINT_MASKED_COLOR: [f32; 4] = [0.502, 0.251, 0.800, -1.0];

/// Base pixel height/width of a single glyph cell in Minecraft's `ascii.png`.
pub const GLYPH_CELL_PX: f32 = 8.0;

/// Number of columns and rows in vanilla Minecraft's `ascii.png` 16x16 bitmap grid.
pub const FONT_GRID_DIM: f32 = 16.0;

/// Uniform buffer layout matching `UiUniforms` in `ui.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UiUniforms {
    pub screen_size: [f32; 2],
    pub _pad: [f32; 2],
}

impl UiUniforms {
    #[inline]
    pub const fn new(screen_width: f32, screen_height: f32) -> Self {
        Self {
            screen_size: [screen_width, screen_height],
            _pad: [0.0, 0.0],
        }
    }
}

/// GPU-ready 2D UI vertex (`32` bytes tightly packed, `wgpu` compatible).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UiVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Embedded 8x8 ASCII glyph advance widths (in pixels at `scale = 1.0`),
/// matching vanilla Minecraft 1.8.9 `ascii.png` character spacing.
pub const ASCII_GLYPH_ADVANCES: [u8; 128] = [
    // 0x00..0x0F (control chars -> default 6)
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6,
    // 0x10..0x1F (control chars -> default 6)
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6,
    // 0x20..0x2F: ' ' '!' '"' '#' '$' '%' '&' ''' '(' ')' '*' '+' ',' '-' '.' '/'
    4, 2, 5, 6, 6, 6, 6, 3, 5, 5, 5, 6, 2, 6, 2, 6,
    // 0x30..0x3F: '0'..'9' ':' ';' '<' '=' '>' '?'
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 2, 2, 5, 6, 5, 6,
    // 0x40..0x4F: '@' 'A'..'O' ('I' = 4)
    7, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6,
    // 0x50..0x5F: 'P'..'Z' '[' '\' ']' '^' '_'
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 4, 6, 6,
    // 0x60..0x6F: '`' 'a'..'o' ('f' = 5, 'i' = 2, 'k' = 5, 'l' = 3)
    3, 6, 6, 6, 6, 6, 5, 6, 6, 2, 6, 5, 3, 6, 6, 6,
    // 0x70..0x7F: 'p'..'z' '{' '|' '}' '~' DEL ('t' = 4)
    6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6, 5, 2, 5, 7, 6,
];

/// Exact vanilla Minecraft 1.8.9 256-character `ascii.png` CP437 mapping (`FontRenderer.java:303`).
///
/// Indices `0..=24` hold accented Latin letters, `32..=126` hold standard printable ASCII,
/// and `128..=254` hold IBM Code Page 437 box-drawing, accented, and math symbols.
pub const CP437_ASCII_TABLE: [char; 256] = [
    // 0x00..0x0F
    'À', 'Á', 'Â', 'È', 'Ê', 'Ë', 'Í', 'Ó', 'Ô', 'Õ', 'Ú', 'ß', 'ã', 'õ', 'ğ', 'İ',
    // 0x10..0x1F
    'ı', 'Œ', 'œ', 'Ş', 'ş', 'Ŵ', 'ŵ', 'ž', 'ȇ', '\0', '\0', '\0', '\0', '\0', '\0', '\0',
    // 0x20..0x2F
    ' ', '!', '"', '#', '$', '%', '&', '\'', '(', ')', '*', '+', ',', '-', '.', '/',
    // 0x30..0x3F
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', ':', ';', '<', '=', '>', '?',
    // 0x40..0x4F
    '@', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O',
    // 0x50..0x5F
    'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z', '[', '\\', ']', '^', '_',
    // 0x60..0x6F
    '`', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o',
    // 0x70..0x7F
    'p', 'q', 'r', 's', 't', 'u', 'v', 'w', 'x', 'y', 'z', '{', '|', '}', '~', '\0',
    // 0x80..0x8F
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å',
    // 0x90..0x9F
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£', 'Ø', '×', 'ƒ',
    // 0xA0..0xAF
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '®', '¬', '½', '¼', '¡', '«', '»',
    // 0xB0..0xBF
    '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
    // 0xC0..0xCF
    '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧',
    // 0xD0..0xDF
    '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
    // 0xE0..0xEF
    'α', 'β', 'Γ', 'π', 'Σ', 'σ', 'μ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', '∅', '∈', '∩',
    // 0xF0..0xFF
    '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\0',
];

struct FontMetricsStore {
    ascii_loaded: AtomicBool,
    ascii_tenths: [AtomicU8; 256],
    sga_loaded: AtomicBool,
    sga_tenths: [AtomicU8; 256],
    glyph_sizes_loaded: AtomicBool,
    glyph_sizes: [AtomicU8; 65_536],
    force_unicode_font: AtomicBool,
}

impl FontMetricsStore {
    const fn new() -> Self {
        const ZERO: AtomicU8 = AtomicU8::new(0);
        Self {
            ascii_loaded: AtomicBool::new(false),
            ascii_tenths: [ZERO; 256],
            sga_loaded: AtomicBool::new(false),
            sga_tenths: [ZERO; 256],
            glyph_sizes_loaded: AtomicBool::new(false),
            glyph_sizes: [ZERO; 65_536],
            force_unicode_font: AtomicBool::new(false),
        }
    }

    fn set_ascii(&self, widths: &[f32; 256]) {
        for (dst, &w) in self.ascii_tenths.iter().zip(widths.iter()) {
            let encoded = (w.clamp(0.0, 25.5) * 10.0).round() as u8;
            dst.store(encoded, Ordering::Relaxed);
        }
        self.ascii_loaded.store(true, Ordering::Release);
    }

    fn clear_ascii(&self) {
        self.ascii_loaded.store(false, Ordering::Release);
    }

    #[inline]
    fn get_ascii(&self, byte: u8) -> Option<f32> {
        if self.ascii_loaded.load(Ordering::Acquire) {
            let tenths = self.ascii_tenths[byte as usize].load(Ordering::Relaxed);
            if tenths > 0 {
                return Some((tenths as f32) * 0.1);
            }
        }
        None
    }

    fn set_sga(&self, widths: &[f32; 256]) {
        for (dst, &w) in self.sga_tenths.iter().zip(widths.iter()) {
            let encoded = (w.clamp(0.0, 25.5) * 10.0).round() as u8;
            dst.store(encoded, Ordering::Relaxed);
        }
        self.sga_loaded.store(true, Ordering::Release);
    }

    #[cfg(test)]
    fn clear_sga(&self) {
        self.sga_loaded.store(false, Ordering::Release);
    }

    #[inline]
    fn get_sga(&self, byte: u8) -> Option<f32> {
        if self.sga_loaded.load(Ordering::Acquire) {
            let tenths = self.sga_tenths[byte as usize].load(Ordering::Relaxed);
            if tenths > 0 {
                return Some((tenths as f32) * 0.1);
            }
        }
        None
    }

    fn set_glyph_sizes(&self, table: &[u8]) {
        let len = table.len().min(self.glyph_sizes.len());
        for (dst, &src) in self.glyph_sizes[..len].iter().zip(table[..len].iter()) {
            dst.store(src, Ordering::Relaxed);
        }
        self.glyph_sizes_loaded
            .store(len >= 65_536, Ordering::Release);
    }

    #[cfg(test)]
    fn clear_glyph_sizes(&self) {
        self.glyph_sizes_loaded.store(false, Ordering::Release);
    }

    #[inline]
    fn get_glyph_size(&self, code: usize) -> Option<u8> {
        if self.glyph_sizes_loaded.load(Ordering::Acquire) && code < self.glyph_sizes.len() {
            Some(self.glyph_sizes[code].load(Ordering::Relaxed))
        } else {
            None
        }
    }

    #[inline]
    fn set_force_unicode(&self, force: bool) {
        self.force_unicode_font.store(force, Ordering::Release);
    }

    #[inline]
    fn force_unicode(&self) -> bool {
        self.force_unicode_font.load(Ordering::Acquire)
    }
}

#[cfg(not(test))]
static GLOBAL_FONT_STORE: FontMetricsStore = FontMetricsStore::new();

#[cfg(test)]
thread_local! {
    static TEST_FONT_STORE: Box<FontMetricsStore> = Box::new(FontMetricsStore::new());
}

#[inline]
fn with_font_store<R>(f: impl FnOnce(&FontMetricsStore) -> R) -> R {
    #[cfg(not(test))]
    {
        f(&GLOBAL_FONT_STORE)
    }
    #[cfg(test)]
    {
        TEST_FONT_STORE.with(|store| f(store))
    }
}

/// Installs live per-character advance widths computed from the active `textures/font/ascii.png`
/// (`FontRenderer.java:109-128`), supporting custom resource-pack fonts cleanly at runtime.
pub fn set_ascii_glyph_advances(widths: &[f32; 256]) {
    with_font_store(|store| store.set_ascii(widths));
}

/// Resets `ascii.png` advance widths back to built-in vanilla 1.8.9 defaults.
pub fn clear_ascii_glyph_advances() {
    with_font_store(FontMetricsStore::clear_ascii);
}

/// Installs live per-character advance widths computed from the active `textures/font/ascii_sga.png`
/// (`FontRenderer.java:109-128`), supporting custom resource-pack Standard Galactic Alphabet fonts.
pub fn set_sga_glyph_advances(widths: &[f32; 256]) {
    with_font_store(|store| store.set_sga(widths));
}

/// Resets `ascii_sga.png` advance widths back to built-in vanilla 1.8.9 defaults.
#[cfg(test)]
pub(crate) fn clear_sga_glyph_advances() {
    with_font_store(FontMetricsStore::clear_sga);
}

/// Enables or disables vanilla `GameSettings.forceUnicodeFont` (`FontRenderer.setUnicodeFlag`).
///
/// When enabled, all non-space BMP characters route through `unicode_page_{page:02x}.png`
/// using `font/glyph_sizes.bin` metrics (`FontRenderer.java:150-218`).
pub fn set_force_unicode_font(force: bool) {
    with_font_store(|store| store.set_force_unicode(force));
}

/// Returns whether vanilla `GameSettings.forceUnicodeFont` (`FontRenderer.getUnicodeFlag`) is active.
#[inline]
pub fn force_unicode_font() -> bool {
    with_font_store(FontMetricsStore::force_unicode)
}

/// Returns the horizontal advance (in unscaled pixels) for any `ascii.png` CP437 byte (`0..=255`).
#[inline]
pub fn glyph_advance(byte: u8) -> f32 {
    if byte == b' ' {
        return 4.0;
    }
    if let Some(custom) = with_font_store(|store| store.get_ascii(byte)) {
        return custom;
    }
    if (byte as usize) < ASCII_GLYPH_ADVANCES.len() {
        ASCII_GLYPH_ADVANCES[byte as usize] as f32
    } else {
        // Exact vanilla CP437 narrow/wide glyphs in `ascii.png` (e.g. 'í'/'ì'/'î'/'ï' = 4, '¡'/'·' = 2, box chars = 8)
        match byte {
            0x8B | 0x8C | 0x8D | 0xA1 => 4.0, // ï î ì í
            0xAD | 0xFA => 2.0,               // ¡ ·
            0xF8 | 0xF9 => 4.0,               // ° ∙
            0xB0..=0xDF => 8.0,               // CP437 shade & box-drawing full-cell glyphs
            _ => 6.0,
        }
    }
}

/// Computes the `[u0, v0, u1, v1]` UV rectangle in vanilla Minecraft's 16x16 `ascii.png` grid.
#[inline]
pub fn glyph_uv(byte: u8) -> [f32; 4] {
    let col = (byte % 16) as f32;
    let row = (byte / 16) as f32;
    let inv = 1.0 / FONT_GRID_DIM;
    [col * inv, row * inv, (col + 1.0) * inv, (row + 1.0) * inv]
}

/// Installs vanilla Minecraft 1.8.9 `font/glyph_sizes.bin` (65,536 packed `(start<<4)|end` bytes)
/// for exact `FontRenderer.renderUnicodeChar` UV cropping and character advance widths across
/// all BMP codepoints (`U+0000..=U+FFFF`).
pub fn set_unicode_glyph_sizes(table: &[u8]) {
    with_font_store(|store| store.set_glyph_sizes(table));
}

/// Installs the exact 65,536-byte vanilla `font/glyph_sizes.bin` table for all BMP codepoints
/// (`U+0000..=U+FFFF`).
#[inline]
pub fn set_glyph_sizes(table: &[u8; 65_536]) {
    set_unicode_glyph_sizes(table.as_slice());
}

/// Resets live `font/glyph_sizes.bin` state back to built-in headless defaults.
#[cfg(test)]
pub(crate) fn clear_unicode_glyph_sizes() {
    with_font_store(FontMetricsStore::clear_glyph_sizes);
}

/// Exact vanilla 1.8.9 `FontRenderer.renderUnicodeChar` (`FontRenderer.java:192-218`)
/// glyph metrics for any Unicode BMP character (`U+0000..=U+FFFF`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnicodeGlyphMetrics {
    /// Unicode page index `0x00..=0xFF` (`textures/font/unicode_page_{page:02x}.png`).
    pub page: u8,
    /// Cropped `[u0, v0, u1, v1]` UV rectangle in the 256×256 `unicode_page_{page:02x}.png` sheet.
    pub uv: [f32; 4],
    /// Rendered quad width in unscaled GUI pixels (`(end_plus_1 - start - 0.02) * 0.5`).
    pub draw_width_px: f32,
    /// Horizontal advance in unscaled GUI pixels (`((end_plus_1 - start) * 0.5 + 1.0).floor()`).
    pub advance_px: f32,
}

/// Exact vanilla 1.8.9 `FontRenderer.renderUnicodeChar` metrics for any BMP Unicode character
/// (`U+0000..=U+FFFF`).
///
/// Uses `font/glyph_sizes.bin` when installed via [`set_glyph_sizes`] / [`set_unicode_glyph_sizes`],
/// and falls back cleanly to 16×16 cell UVs when running headless without Minecraft assets.
#[inline]
pub fn unicode_bmp_metrics(ch: char) -> Option<UnicodeGlyphMetrics> {
    let code = ch as u32;
    if code > 0xFFFF {
        return None;
    }
    let page = (code >> 8) as u8;
    if let Some(byte) = with_font_store(|store| store.get_glyph_size(code as usize)) {
        if byte == 0 {
            return Some(UnicodeGlyphMetrics {
                page,
                uv: [0.0, 0.0, 0.0, 0.0],
                draw_width_px: 0.0,
                advance_px: 0.0,
            });
        }
        let start = f32::from(byte >> 4);
        let end_plus_1 = f32::from((byte & 0x0F) + 1);
        let u_px = ((code & 0xF) * 16) as f32 + start;
        let v_px = (((code >> 4) & 0xF) * 16) as f32;
        let raw_span = (end_plus_1 - start).max(0.0);
        let span = (raw_span - 0.02).max(0.0);
        let uv = [
            u_px / 256.0,
            v_px / 256.0,
            (u_px + span) / 256.0,
            (v_px + 15.98) / 256.0,
        ];
        let draw_width_px = span * 0.5;
        let advance_px = (raw_span * 0.5 + 1.0).floor();
        return Some(UnicodeGlyphMetrics {
            page,
            uv,
            draw_width_px,
            advance_px,
        });
    }

    if ch.is_control() || matches!(code, 0x200B..=0x200F | 0xFE00..=0xFE0F | 0xFEFF) {
        return Some(UnicodeGlyphMetrics {
            page,
            uv: [0.0, 0.0, 0.0, 0.0],
            draw_width_px: 0.0,
            advance_px: 0.0,
        });
    }
    let col = (code & 0xF) as f32;
    let row = ((code >> 4) & 0xF) as f32;
    let inv = 1.0 / FONT_GRID_DIM;
    let uv = [col * inv, row * inv, (col + 1.0) * inv, (row + 1.0) * inv];
    let advance_px = if page == 0x04 {
        unicode_cyrillic_advance(ch)
    } else if let Some(cp437) = char_to_cp437_index(ch) {
        glyph_advance(cp437)
    } else {
        6.0
    };
    Some(UnicodeGlyphMetrics {
        page,
        uv,
        draw_width_px: GLYPH_CELL_PX,
        advance_px,
    })
}

/// Computes `(page, u0, v0, u1, v1, advance_px)` for any BMP Unicode character (`U+0000..=U+FFFF`)
/// per vanilla 1.8.9 `FontRenderer.renderUnicodeChar` (`FontRenderer.java:150-218`).
#[cfg(test)]
#[inline]
pub(crate) fn unicode_glyph_page_uv_advance(ch: char) -> Option<(u8, f32, f32, f32, f32, f32)> {
    let m = unicode_bmp_metrics(ch)?;
    Some((m.page, m.uv[0], m.uv[1], m.uv[2], m.uv[3], m.advance_px))
}

/// Exact vanilla 1.8.9 `FontRenderer.renderUnicodeChar` metrics for a Cyrillic (`U+0400..=U+04FF`)
/// glyph: returns `(uv, draw_width_px, advance_px)`.
///
/// Uses `font/glyph_sizes.bin` when loaded via [`set_unicode_glyph_sizes`] / [`set_glyph_sizes`],
/// falling back to the built-in Cyrillic cell metrics when running headless without Minecraft assets.
#[inline]
pub fn unicode_cyrillic_metrics(ch: char) -> Option<([f32; 4], f32, f32)> {
    let code = ch as u32;
    if !(0x0400..=0x04FF).contains(&code) {
        return None;
    }
    let m = unicode_bmp_metrics(ch)?;
    Some((m.uv, m.draw_width_px, m.advance_px))
}

/// Maps a Cyrillic Unicode scalar (`U+0400..=U+04FF`) to its exact 16x16 grid
/// `[u0, v0, u1, v1]` UV rectangle in vanilla Minecraft's `font/unicode_page_04.png`.
#[cfg(test)]
#[inline]
fn unicode_cyrillic_uv(ch: char) -> Option<[f32; 4]> {
    let code = ch as u32;
    if !(0x0400..=0x04FF).contains(&code) {
        return None;
    }
    let col = (code & 0xF) as f32;
    let row = ((code >> 4) & 0xF) as f32;
    let inv = 1.0 / FONT_GRID_DIM;
    Some([col * inv, row * inv, (col + 1.0) * inv, (row + 1.0) * inv])
}

/// Alias for [`unicode_cyrillic_uv`] matching vanilla `font/unicode_page_04.png`.
#[cfg(test)]
#[inline]
fn unicode_page04_uv(ch: char) -> Option<[f32; 4]> {
    unicode_cyrillic_uv(ch)
}

/// Returns the unscaled horizontal advance width (at `scale = 1.0`) for a Cyrillic
/// glyph in vanilla Minecraft's `font/unicode_page_04.png`.
#[inline]
pub fn unicode_cyrillic_advance(ch: char) -> f32 {
    match ch {
        'І' | 'і' | 'Ї' | 'ї' | 'Ӏ' | 'ӏ' => 3.0,
        'Г' | 'г' | 'Т' | 'т' | 'Ь' | 'ь' | 'С' | 'с' | 'Е' | 'е' | 'Ё' | 'ё' => 5.0,
        'Ж' | 'ж' | 'Ш' | 'ш' | 'Щ' | 'щ' | 'Ю' | 'ю' | 'Ф' | 'ф' | 'Ы' | 'ы' | 'Ъ' | 'ъ' | 'М'
        | 'м' => 7.0,
        _ => 6.0,
    }
}

/// Transliterates common Cyrillic characters (`U+0400..=U+04FF`) into readable ASCII
/// when rendering into an ASCII-only `ascii.png` draw list without a `unicode_page_04.png` batch.
#[inline]
pub fn transliterate_cyrillic(ch: char) -> Option<&'static str> {
    Some(match ch {
        'А' => "A",
        'Б' => "B",
        'В' => "V",
        'Г' => "G",
        'Д' => "D",
        'Е' => "E",
        'Ё' => "Yo",
        'Ж' => "Zh",
        'З' => "Z",
        'И' => "I",
        'Й' => "Y",
        'К' => "K",
        'Л' => "L",
        'М' => "M",
        'Н' => "N",
        'О' => "O",
        'П' => "P",
        'Р' => "R",
        'С' => "S",
        'Т' => "T",
        'У' => "U",
        'Ф' => "F",
        'Х' => "Kh",
        'Ц' => "Ts",
        'Ч' => "Ch",
        'Ш' => "Sh",
        'Щ' => "Shch",
        'Ъ' => "",
        'Ы' => "Y",
        'Ь' => "'",
        'Э' => "E",
        'Ю' => "Yu",
        'Я' => "Ya",
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' => "e",
        'ё' => "yo",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ъ' => "",
        'ы' => "y",
        'ь' => "'",
        'э' => "e",
        'ю' => "yu",
        'я' => "ya",
        // Ukrainian / Belarusian extras
        'Є' => "Ye",
        'є' => "ye",
        'І' => "I",
        'і' => "i",
        'Ї' => "Yi",
        'ї' => "yi",
        'Ґ' => "G",
        'ґ' => "g",
        'Ў' => "U",
        'ў' => "u",
        _ => return None,
    })
}

/// Maps a standard Minecraft `§` color code (`0`-`9`, `a`-`f`) to linear-friendly RGB in `0.0..=1.0`.
#[inline]
pub fn minecraft_color_code(code: char) -> Option<[f32; 3]> {
    let hex: u32 = match code.to_ascii_lowercase() {
        '0' => 0x000000, // Black
        '1' => 0x0000AA, // Dark Blue
        '2' => 0x00AA00, // Dark Green
        '3' => 0x00AAAA, // Dark Aqua
        '4' => 0xAA0000, // Dark Red
        '5' => 0xAA00AA, // Dark Purple
        '6' => 0xFFAA00, // Gold
        '7' => 0xAAAAAA, // Gray
        '8' => 0x555555, // Dark Gray
        '9' => 0x5555FF, // Blue
        'a' => 0x55FF55, // Green
        'b' => 0x55FFFF, // Aqua
        'c' => 0xFF5555, // Red
        'd' => 0xFF55FF, // Light Purple
        'e' => 0xFFFF55, // Yellow
        'f' => 0xFFFFFF, // White
        _ => return None,
    };
    Some([
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
    ])
}

/// Active vanilla Minecraft `§` formatting state tracked across glyphs.
#[derive(Clone, Copy, Debug)]
struct TextStyle {
    color: [f32; 4],
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    obfuscated: bool,
}

impl TextStyle {
    #[inline]
    fn new(base_color: [f32; 4]) -> Self {
        Self {
            color: base_color,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            obfuscated: false,
        }
    }

    /// Applies a single vanilla `§` formatting code (`0..=f`, `k`, `l`, `m`, `n`, `o`, `r`).
    ///
    /// Matches vanilla 1.8.9 `FontRenderer.java:361-395`: color codes (`0..=f`) and `r` reset all
    /// style flags (`bold`, `italic`, `underline`, `strikethrough`, `obfuscated`).
    #[inline]
    fn apply_code(&mut self, code: char, base_color: [f32; 4]) {
        let lower = code.to_ascii_lowercase();
        if let Some(rgb) = minecraft_color_code(lower) {
            self.color = [rgb[0], rgb[1], rgb[2], base_color[3]];
            self.bold = false;
            self.italic = false;
            self.underline = false;
            self.strikethrough = false;
            self.obfuscated = false;
        } else {
            match lower {
                'k' => self.obfuscated = true,
                'l' => self.bold = true,
                'm' => self.strikethrough = true,
                'n' => self.underline = true,
                'o' => self.italic = true,
                'r' => {
                    self.color = base_color;
                    self.bold = false;
                    self.italic = false;
                    self.underline = false;
                    self.strikethrough = false;
                    self.obfuscated = false;
                }
                _ => {
                    // Exact vanilla `FontRenderer.renderStringAtPos` (`FontRenderer.java:264-281`):
                    // `"0123456789abcdefklmnor".indexOf(ch)` returns `-1 < 16`, resetting all style
                    // flags and clamping color index to `15` (White `0xFFFFFF`)!
                    self.color = [1.0, 1.0, 1.0, base_color[3]];
                    self.bold = false;
                    self.italic = false;
                    self.underline = false;
                    self.strikethrough = false;
                    self.obfuscated = false;
                }
            }
        }
    }
}

/// Maps a Rust `char` to its exact vanilla 1.8.9 `ascii.png` 256-char CP437 grid index
/// (`FontRenderer.java:154-155, 303`), returning `None` if the character is not in CP437.
#[inline]
pub fn char_to_cp437_index(ch: char) -> Option<u8> {
    let code = ch as u32;
    if (32..=126).contains(&code) {
        return Some(code as u8);
    }
    if ch == '\0' {
        return None;
    }
    // Check 0x00..=0x18 (25 accented Latin glyphs) and 0x80..=0xFE (CP437 extended glyphs).
    for (idx, &mapped) in CP437_ASCII_TABLE.iter().enumerate() {
        if mapped == ch {
            return Some(idx as u8);
        }
    }
    None
}

/// Maps a Rust `char` to its exact vanilla 1.8.9 `ascii.png` 256-char CP437 grid index
/// (`FontRenderer.java:303`), falling back to `'?'` (`0x3F`) if unmapped.
#[inline]
pub fn char_to_ascii_byte(ch: char) -> u8 {
    char_to_cp437_index(ch).unwrap_or(b'?')
}

/// Deterministically scrambles an ASCII/CP437 printable glyph (`§k` obfuscated style) while
/// preserving its exact live pixel advance width (`FontRenderer.java:305-319`).
fn obfuscate_ascii_byte(byte: u8, salt: u32) -> u8 {
    if byte == b' ' {
        return b' ';
    }
    let target_tenths = (glyph_advance(byte) * 10.0).round() as u32;
    let mut matching = [0u8; 94];
    let mut count = 0usize;
    for candidate in 33u8..=126u8 {
        if (glyph_advance(candidate) * 10.0).round() as u32 == target_tenths {
            matching[count] = candidate;
            count += 1;
        }
    }
    if count == 0 {
        return byte;
    }
    let hash = salt
        .wrapping_mul(2_654_435_761)
        .wrapping_add((byte as u32).wrapping_mul(2_246_822_519));
    matching[(hash as usize) % count]
}

/// Returns `true` for Unicode scalars that are invisible / zero-width in vanilla 1.8.9
/// `FontRenderer` (non-BMP scalars `> U+FFFF` encoded as UTF-16 surrogates with `glyphWidth == 0`,
/// C0/C1 control characters, zero-width spaces/joiners, BOM, and emoji variation selectors).
#[inline]
fn is_invisible_font_char(ch: char) -> bool {
    let code = ch as u32;
    code > 0xFFFF
        || ch.is_control()
        || matches!(code, 0x200B..=0x200F | 0xFE00..=0xFE0F | 0xFEFF)
}

/// Exact vanilla 1.8.9 `FontRenderer.getCharWidth` single-character unscaled advance width
/// (`FontRenderer.java:150-218, 425-454`).
///
/// Non-BMP Unicode scalars (`> U+FFFF`, encoded in Java UTF-16 as surrogate pairs in
/// `0xD800..=0xDFFF` where `glyph_sizes.bin` is `0`) and zero-width / unmapped BMP glyphs
/// return `0.0` (invisible, matching vanilla 1.8.9 — never falling back to `'?'`).
#[inline]
pub fn unicode_char_advance(ch: char, force_unicode: bool) -> f32 {
    if ch == ' ' {
        4.0
    } else if !force_unicode
        && let Some(cp437) = char_to_cp437_index(ch)
    {
        glyph_advance(cp437)
    } else if let Some(metrics) = unicode_bmp_metrics(ch) {
        metrics.advance_px
    } else {
        0.0
    }
}

/// Measures the rendered pixel width of `text` at `scale`, respecting vanilla Minecraft `§`
/// formatting codes (skipping `§X` pairs and adding `+1px` per `§l` bold character) as well
/// as ASCII-fallback Cyrillic transliteration.
pub fn measure_text(scale: f32, text: &str) -> f32 {
    if !scale.is_finite() || scale <= 0.0 || text.is_empty() {
        return 0.0;
    }

    let mut width = 0.0_f32;
    let mut style = TextStyle::new([1.0, 1.0, 1.0, 1.0]);
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            if let Some(code) = chars.next() {
                style.apply_code(code, [1.0, 1.0, 1.0, 1.0]);
            }
            continue;
        }
        if is_invisible_font_char(ch) {
            continue;
        }
        let bold_extra = if style.bold { 1.0 } else { 0.0 };
        if let Some(trans) = transliterate_cyrillic(ch) {
            for b in trans.bytes() {
                width += (glyph_advance(b) + bold_extra) * scale;
            }
        } else {
            let byte = char_to_ascii_byte(ch);
            width += (glyph_advance(byte) + bold_extra) * scale;
        }
    }
    width
}

/// Measures the rendered pixel width of mixed ASCII + Unicode BMP (`unicode_page_XX.png`) `text`
/// at `scale`, respecting vanilla `§` formatting codes, `+1px` per `§l` bold character, live
/// `font/glyph_sizes.bin` metrics, and `force_unicode_font()` (`FontRenderer.java:150-218`).
pub fn measure_unicode_text(scale: f32, text: &str) -> f32 {
    if !scale.is_finite() || scale <= 0.0 || text.is_empty() {
        return 0.0;
    }

    walk_unicode_text(scale, text, |_| {})
}

/// Cumulative caret positions in unscaled GUI pixels. Formatting has zero width.
pub fn chat_carets(text: &str) -> Vec<f32> {
    let mut positions = vec![0.0];
    walk_unicode_text(1.0, text, |x| positions.push(x));
    positions
}

fn walk_unicode_text(scale: f32, text: &str, mut advance: impl FnMut(f32)) -> f32 {
    let force_unicode = force_unicode_font();
    let mut width = 0.0_f32;
    let mut style = TextStyle::new([1.0, 1.0, 1.0, 1.0]);
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            if let Some(code) = chars.next() {
                style.apply_code(code, [1.0, 1.0, 1.0, 1.0]);
            }
            continue;
        }
        let base_adv = unicode_char_advance(ch, force_unicode);
        let bold_extra = if style.bold && base_adv > 0.0 { 1.0 } else { 0.0 };
        width += (base_adv + bold_extra) * scale;
        advance(width);
    }
    width
}

/// Packed indexed 2D quad buffer designed to be uploaded and drawn in a single `wgpu` draw call.
#[derive(Clone, Debug, Default)]
pub struct UiDrawList {
    pub vertices: Vec<UiVertex>,
    pub indices: Vec<u32>,
}

impl UiDrawList {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pre-allocates vertex and index storage for `quad_capacity` quads.
    #[inline]
    pub fn with_capacity(quad_capacity: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(quad_capacity.saturating_mul(4)),
            indices: Vec::with_capacity(quad_capacity.saturating_mul(6)),
        }
    }

    /// Resets the draw list while retaining allocated capacity for zero-allocation frame reuse.
    #[inline]
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    /// Appends all vertices and rebased indices from `other` into `self`.
    #[inline]
    pub fn append(&mut self, other: &Self) {
        if other.indices.is_empty() {
            return;
        }
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|&idx| base + idx));
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    #[inline]
    pub fn quad_count(&self) -> usize {
        self.indices.len() / 6
    }

    #[inline]
    pub fn vertex_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.vertices)
    }

    #[inline]
    pub fn index_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.indices)
    }

    #[inline]
    fn sanitize_color(color: [f32; 4]) -> [f32; 4] {
        [
            if color[0].is_finite() { color[0].clamp(0.0, 1.0) } else { 0.0 },
            if color[1].is_finite() { color[1].clamp(0.0, 1.0) } else { 0.0 },
            if color[2].is_finite() { color[2].clamp(0.0, 1.0) } else { 0.0 },
            if color[3].is_finite() { color[3].clamp(0.0, 1.0) } else { 0.0 },
        ]
    }

    /// Sanitizes color for textured quads while preserving the negative alpha sentinel (`-1.0`)
    /// used by `ui.wgsl` to render alpha-masked enchantment glint on item silhouettes.
    #[inline]
    fn sanitize_textured_color(color: [f32; 4]) -> [f32; 4] {
        [
            if color[0].is_finite() { color[0].clamp(0.0, 1.0) } else { 0.0 },
            if color[1].is_finite() { color[1].clamp(0.0, 1.0) } else { 0.0 },
            if color[2].is_finite() { color[2].clamp(0.0, 1.0) } else { 0.0 },
            if color[3].is_finite() { color[3].clamp(-1.0, 1.0) } else { 0.0 },
        ]
    }

    /// Appends a solid-colored 2D axis-aligned rectangle (`uv = SOLID_UV`).
    pub fn push_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        self.push_gradient_rect(x, y, w, h, color, color);
    }

    /// Appends a vertically interpolated solid 2D rectangle (`uv = SOLID_UV`),
    /// matching vanilla `Gui.drawGradientRect`.
    pub fn push_gradient_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top_color: [f32; 4],
        bottom_color: [f32; 4],
    ) {
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let top = Self::sanitize_color(top_color);
        let bottom = Self::sanitize_color(bottom_color);
        let base = self.vertices.len() as u32;
        let x1 = x + w;
        let y1 = y + h;

        self.vertices.extend_from_slice(&[
            UiVertex { pos: [x, y], uv: SOLID_UV, color: top },
            UiVertex { pos: [x1, y], uv: SOLID_UV, color: top },
            UiVertex { pos: [x1, y1], uv: SOLID_UV, color: bottom },
            UiVertex { pos: [x, y1], uv: SOLID_UV, color: bottom },
        ]);
        self.indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
        ]);
    }

    /// Appends a solid-colored rotated 2D line segment from `(x0, y0)` to `(x1, y1)` with
    /// perpendicular `thickness` and optional endpoint `cap_extend` (`uv = SOLID_UV`).
    #[allow(clippy::too_many_arguments)]
    pub fn push_solid_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        thickness: f32,
        cap_extend: f32,
        color: [f32; 4],
    ) {
        if !(x0.is_finite()
            && y0.is_finite()
            && x1.is_finite()
            && y1.is_finite()
            && thickness.is_finite()
            && cap_extend.is_finite())
            || thickness <= 0.0
        {
            return;
        }
        let c = Self::sanitize_color(color);
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = dx.hypot(dy);
        let half_w = thickness * 0.5;
        if len < 1e-3 {
            let dot_half = half_w + cap_extend.max(0.0);
            self.push_rect(x0 - dot_half, y0 - dot_half, dot_half * 2.0, dot_half * 2.0, c);
            return;
        }
        let ux = dx / len;
        let uy = dy / len;
        let ex0 = x0 - ux * cap_extend;
        let ey0 = y0 - uy * cap_extend;
        let ex1 = x1 + ux * cap_extend;
        let ey1 = y1 + uy * cap_extend;
        // Screen-space (+x right, +y down) left normal for clockwise winding.
        let nx = uy * half_w;
        let ny = -ux * half_w;
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&[
            UiVertex { pos: [ex0 + nx, ey0 + ny], uv: SOLID_UV, color: c },
            UiVertex { pos: [ex1 + nx, ey1 + ny], uv: SOLID_UV, color: c },
            UiVertex { pos: [ex1 - nx, ey1 - ny], uv: SOLID_UV, color: c },
            UiVertex { pos: [ex0 - nx, ey0 - ny], uv: SOLID_UV, color: c },
        ]);
        self.indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
        ]);
    }

    /// Appends a quad using an explicit SDF coordinate band centered at `(band_center, band_center)`.
    ///
    /// - `-10.0`: anti-aliased filled circle / rounded corner
    /// - `-20.0`: 1.25px anti-aliased circle ring / rounded border corner
    /// - `-30.0`: 2.0px anti-aliased circle ring / selection border corner
    /// - `-40.0`: cubic radial soft drop-shadow corner
    #[allow(clippy::too_many_arguments)]
    fn push_sdf_quad(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        band_center: f32,
        color: [f32; 4],
    ) {
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite())
            || w <= 0.0
            || h <= 0.0
        {
            return;
        }
        let c = Self::sanitize_color(color);
        if c[3] <= 0.0 {
            return;
        }
        let base = self.vertices.len() as u32;
        let x1 = x + w;
        let y1 = y + h;
        let su0 = band_center + u0;
        let sv0 = band_center + v0;
        let su1 = band_center + u1;
        let sv1 = band_center + v1;
        self.vertices.extend_from_slice(&[
            UiVertex { pos: [x, y], uv: [su0, sv0], color: c },
            UiVertex { pos: [x1, y], uv: [su1, sv0], color: c },
            UiVertex { pos: [x1, y1], uv: [su1, sv1], color: c },
            UiVertex { pos: [x, y1], uv: [su0, sv1], color: c },
        ]);
        self.indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
        ]);
    }

    /// Appends a solid quad with independent per-corner RGBA colors `(tl, tr, br, bl)`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_quad_colors(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tl: [f32; 4],
        tr: [f32; 4],
        br: [f32; 4],
        bl: [f32; 4],
    ) {
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite())
            || w <= 0.0
            || h <= 0.0
        {
            return;
        }
        let base = self.vertices.len() as u32;
        let x1 = x + w;
        let y1 = y + h;
        self.vertices.extend_from_slice(&[
            UiVertex { pos: [x, y], uv: SOLID_UV, color: Self::sanitize_color(tl) },
            UiVertex { pos: [x1, y], uv: SOLID_UV, color: Self::sanitize_color(tr) },
            UiVertex { pos: [x1, y1], uv: SOLID_UV, color: Self::sanitize_color(br) },
            UiVertex { pos: [x, y1], uv: SOLID_UV, color: Self::sanitize_color(bl) },
        ]);
        self.indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
        ]);
    }

    /// Appends an anti-aliased filled circle centered at `(cx, cy)` with pixel radius `r`.
    pub fn push_circle(&mut self, cx: f32, cy: f32, r: f32, color: [f32; 4]) {
        if !r.is_finite() || r <= 0.0 {
            return;
        }
        self.push_sdf_quad(
            cx - r,
            cy - r,
            r * 2.0,
            r * 2.0,
            -1.0,
            -1.0,
            1.0,
            1.0,
            -10.0,
            color,
        );
    }

    /// Appends an anti-aliased hollow circle ring (`thick = false` -> 1.25px, `thick = true` -> 2.0px).
    pub fn push_circle_ring(&mut self, cx: f32, cy: f32, r: f32, thick: bool, color: [f32; 4]) {
        if !r.is_finite() || r <= 0.0 {
            return;
        }
        let band = if thick { -30.0 } else { -20.0 };
        self.push_sdf_quad(
            cx - r,
            cy - r,
            r * 2.0,
            r * 2.0,
            -1.0,
            -1.0,
            1.0,
            1.0,
            band,
            color,
        );
    }

    /// Appends a seamless anti-aliased rounded rectangle with independent corner flags
    /// `(round_tl, round_tr, round_br, round_bl)` and zero internal alpha double-blending.
    #[allow(clippy::too_many_arguments)]
    pub fn push_rounded_rect_corners(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        round_tl: bool,
        round_tr: bool,
        round_br: bool,
        round_bl: bool,
        color: [f32; 4],
    ) {
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite() && radius.is_finite())
            || w <= 0.0
            || h <= 0.0
        {
            return;
        }
        let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
        if r < 0.75 || !(round_tl || round_tr || round_br || round_bl) {
            self.push_rect(x, y, w, h, color);
            return;
        }
        let c = Self::sanitize_color(color);
        if c[3] <= 0.0 {
            return;
        }
        let mid_w = (w - 2.0 * r).max(0.0);
        let mid_h = (h - 2.0 * r).max(0.0);
        if mid_h > 0.0 {
            self.push_rect(x, y + r, w, mid_h, c);
        }
        if mid_w > 0.0 {
            self.push_rect(x + r, y, mid_w, r, c);
            self.push_rect(x + r, y + h - r, mid_w, r, c);
        }
        if round_tl {
            self.push_sdf_quad(x, y, r, r, -1.0, -1.0, 0.0, 0.0, -10.0, c);
        } else {
            self.push_rect(x, y, r, r, c);
        }
        if round_tr {
            self.push_sdf_quad(x + w - r, y, r, r, 0.0, -1.0, 1.0, 0.0, -10.0, c);
        } else {
            self.push_rect(x + w - r, y, r, r, c);
        }
        if round_br {
            self.push_sdf_quad(x + w - r, y + h - r, r, r, 0.0, 0.0, 1.0, 1.0, -10.0, c);
        } else {
            self.push_rect(x + w - r, y + h - r, r, r, c);
        }
        if round_bl {
            self.push_sdf_quad(x, y + h - r, r, r, -1.0, 0.0, 0.0, 1.0, -10.0, c);
        } else {
            self.push_rect(x, y + h - r, r, r, c);
        }
    }

    /// Appends a seamless anti-aliased rounded rectangle with all 4 corners rounded by `radius`.
    #[inline]
    pub fn push_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: [f32; 4]) {
        self.push_rounded_rect_corners(x, y, w, h, radius, true, true, true, true, color);
    }

    /// Appends a crisp anti-aliased rounded border (`thick = false` -> 1.25px, `thick = true` -> 2.0px).
    #[allow(clippy::too_many_arguments)]
    pub fn push_rounded_border(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        thick: bool,
        color: [f32; 4],
    ) {
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite() && radius.is_finite())
            || w <= 0.0
            || h <= 0.0
        {
            return;
        }
        let t = if thick { 2.0 } else { 1.25 };
        let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
        if r < 1.5 {
            self.push_border(x, y, w, h, t, color);
            return;
        }
        let c = Self::sanitize_color(color);
        if c[3] <= 0.0 {
            return;
        }
        let band = if thick { -30.0 } else { -20.0 };
        let mid_w = (w - 2.0 * r).max(0.0);
        let mid_h = (h - 2.0 * r).max(0.0);
        if mid_w > 0.0 {
            self.push_rect(x + r, y, mid_w, t, c);
            self.push_rect(x + r, y + h - t, mid_w, t, c);
        }
        if mid_h > 0.0 {
            self.push_rect(x, y + r, t, mid_h, c);
            self.push_rect(x + w - t, y + r, t, mid_h, c);
        }
        self.push_sdf_quad(x, y, r, r, -1.0, -1.0, 0.0, 0.0, band, c);
        self.push_sdf_quad(x + w - r, y, r, r, 0.0, -1.0, 1.0, 0.0, band, c);
        self.push_sdf_quad(x + w - r, y + h - r, r, r, 0.0, 0.0, 1.0, 1.0, band, c);
        self.push_sdf_quad(x, y + h - r, r, r, -1.0, 0.0, 0.0, 1.0, band, c);
    }

    /// Shade the existing antialiased geometry. The top lip catches more
    /// light than the lower edge, without stacking extra translucent quads.
    pub(crate) fn push_glass(&mut self, [x, y, w, h]: [f32; 4], radius: f32, fill: [f32; 4], edge: [f32; 4]) {
        let start = self.vertices.len();
        self.push_rounded_rect(x, y, w, h, radius, fill);
        let rim = self.vertices.len();
        self.push_rounded_border(x, y, w, h, radius, false, edge);
        for (i, v) in self.vertices[start..].iter_mut().enumerate() {
            let t = ((v.pos[1] - y) / h.max(1.)).clamp(0., 1.);
            if i < rim - start {
                for channel in &mut v.color[..3] {
                    *channel += (1. - *channel) * (1. - t) * 0.105;
                }
            } else {
                v.color[3] *= 1. - 0.61 * t;
            }
        }
    }

    /// Shade a rectangle's centre, with coverage falling to zero at the edges.
    pub(crate) fn push_radial_fade(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        self.push_sdf_quad(x, y, w, h, -1., -1., 1., 1., -40., color);
    }

    /// Clip a radial highlight without moving its center. Inset the bounding box
    /// just enough that its four corners are inside the rounded card.
    pub(crate) fn push_clipped_glow(
        &mut self, [cx, cy]: [f32; 2], radius: f32, [x, y, w, h]: [f32; 4],
        corner: f32, color: [f32; 4],
    ) {
        if radius <= 0. { return; }
        let pad = (1. - std::f32::consts::FRAC_1_SQRT_2) * corner + 0.5;
        let left = (cx - radius).max(x + pad);
        let top = (cy - radius).max(y + pad);
        let right = (cx + radius).min(x + w - pad);
        let bottom = (cy + radius).min(y + h - pad);
        self.push_sdf_quad(left, top, right - left, bottom - top,
            (left - cx) / radius, (top - cy) / radius,
            (right - cx) / radius, (bottom - cy) / radius, -40., color);
    }

    /// One cubic-falloff quad using the same distance field as soft shadow corners.
    pub(crate) fn push_glow(&mut self, x: f32, y: f32, radius: f32, color: [f32; 4]) {
        self.push_radial_fade(x - radius, y - radius, radius * 2., radius * 2., color);
    }

    /// Appends a smooth analytical soft drop shadow around rectangle `(x, y, w, h)` with spread `spread`.
    pub fn push_soft_shadow(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        spread: f32,
        color: [f32; 4],
    ) {
        if !spread.is_finite() || spread <= 1.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        let c = Self::sanitize_color(color);
        if c[3] <= 0.0 {
            return;
        }
        let zero = [c[0], c[1], c[2], 0.0];
        let mid = [c[0], c[1], c[2], c[3] * 0.28];
        let s_in = spread * 0.42;
        let s_out = spread - s_in;
        self.push_sdf_quad(x - spread, y - spread, spread, spread, -1.0, -1.0, 0.0, 0.0, -40.0, c);
        self.push_sdf_quad(x + w, y - spread, spread, spread, 0.0, -1.0, 1.0, 0.0, -40.0, c);
        self.push_sdf_quad(x + w, y + h, spread, spread, 0.0, 0.0, 1.0, 1.0, -40.0, c);
        self.push_sdf_quad(x - spread, y + h, spread, spread, -1.0, 0.0, 0.0, 1.0, -40.0, c);
        self.push_quad_colors(x, y - spread, w, s_out, zero, zero, mid, mid);
        self.push_quad_colors(x, y - s_in, w, s_in, mid, mid, c, c);
        self.push_quad_colors(x, y + h, w, s_in, c, c, mid, mid);
        self.push_quad_colors(x, y + h + s_in, w, s_out, mid, mid, zero, zero);
        self.push_quad_colors(x - spread, y, s_out, h, zero, mid, mid, zero);
        self.push_quad_colors(x - s_in, y, s_in, h, mid, c, c, mid);
        self.push_quad_colors(x + w, y, s_in, h, c, mid, mid, c);
        self.push_quad_colors(x + w + s_in, y, s_out, h, mid, zero, zero, mid);
    }

    /// Appends a dashed outline rectangle (used for vanilla HUD ghost bounding boxes in the HUD editor).
    #[allow(clippy::too_many_arguments)]
    pub fn push_dashed_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        dash: f32,
        gap: f32,
        thickness: f32,
        color: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 || dash <= 0.0 || thickness <= 0.0 {
            return;
        }
        let step = (dash + gap.max(0.0)).max(1.0);
        let mut cx = x;
        while cx < x + w {
            let seg = dash.min(x + w - cx);
            self.push_rect(cx, y, seg, thickness, color);
            self.push_rect(cx, y + h - thickness, seg, thickness, color);
            cx += step;
        }
        let mut cy = y + thickness;
        let y_end = y + h - thickness;
        while cy < y_end {
            let seg = dash.min(y_end - cy);
            self.push_rect(x, cy, thickness, seg, color);
            self.push_rect(x + w - thickness, cy, thickness, seg, color);
            cy += step;
        }
    }

    /// Appends a textured 2D quad with UV rectangle `[u0, v0, u1, v1]` and multiplicative `color`.
    pub fn push_textured_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv: [f32; 4],
        color: [f32; 4],
    ) {
        if !(x.is_finite()
            && y.is_finite()
            && w.is_finite()
            && h.is_finite()
            && uv[0].is_finite()
            && uv[1].is_finite()
            && uv[2].is_finite()
            && uv[3].is_finite())
            || w <= 0.0
            || h <= 0.0
        {
            return;
        }
        let color = Self::sanitize_textured_color(color);
        let base = self.vertices.len() as u32;
        let x1 = x + w;
        let y1 = y + h;
        let [u0, v0, u1, v1] = uv;

        self.vertices.extend_from_slice(&[
            UiVertex { pos: [x, y], uv: [u0, v0], color },
            UiVertex { pos: [x1, y], uv: [u1, v0], color },
            UiVertex { pos: [x1, y1], uv: [u1, v1], color },
            UiVertex { pos: [x, y1], uv: [u0, v1], color },
        ]);
        self.indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
        ]);
    }

    /// Appends an alpha-masked enchantment glint quad (`color = ITEM_GLINT_MASKED_COLOR`,
    /// negative alpha `-1.0`) sharing the exact item sprite `uv` in the item's texture atlas batch.
    #[inline]
    pub fn push_glint_rect(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4]) {
        self.push_textured_rect(x, y, w, h, uv, ITEM_GLINT_MASKED_COLOR);
    }

    /// Appends a textured 2D quad with top vertices horizontally skewed by `top_skew_x`
    /// (used for vanilla Minecraft `§o` italic glyphs, `+1.5 * scale`).
    #[allow(clippy::too_many_arguments)]
    pub fn push_textured_quad_skewed(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top_skew_x: f32,
        uv: [f32; 4],
        color: [f32; 4],
    ) {
        if !(x.is_finite()
            && y.is_finite()
            && w.is_finite()
            && h.is_finite()
            && top_skew_x.is_finite()
            && uv[0].is_finite()
            && uv[1].is_finite()
            && uv[2].is_finite()
            && uv[3].is_finite())
            || w <= 0.0
            || h <= 0.0
        {
            return;
        }
        let color = Self::sanitize_color(color);
        let base = self.vertices.len() as u32;
        let x1 = x + w;
        let y1 = y + h;
        let [u0, v0, u1, v1] = uv;

        // Vanilla 1.8.9 FontRenderer.java:169-175 & 208-214:
        // italic shifts top vertices by +skew and bottom vertices by -skew.
        self.vertices.extend_from_slice(&[
            UiVertex { pos: [x + top_skew_x, y], uv: [u0, v0], color },
            UiVertex { pos: [x1 + top_skew_x, y], uv: [u1, v0], color },
            UiVertex { pos: [x1 - top_skew_x, y1], uv: [u1, v1], color },
            UiVertex { pos: [x - top_skew_x, y1], uv: [u0, v1], color },
        ]);
        self.indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
        ]);
    }

    /// Appends a crisp 4-edge rectangular border inside `(x, y, w, h)` with edge width `thickness`.
    pub fn push_border(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        thickness: f32,
        color: [f32; 4],
    ) {
        if !(x.is_finite()
            && y.is_finite()
            && w.is_finite()
            && h.is_finite()
            && thickness.is_finite())
            || w <= 0.0
            || h <= 0.0
            || thickness <= 0.0
        {
            return;
        }

        let t = thickness.min(w * 0.5).min(h * 0.5);
        // Top & bottom full-width strips.
        self.push_rect(x, y, w, t, color);
        self.push_rect(x, y + h - t, w, t, color);

        // Left & right interior strips (non-overlapping with top/bottom).
        let inner_h = h - 2.0 * t;
        if inner_h > 0.0 {
            self.push_rect(x, y + t, t, inner_h, color);
            self.push_rect(x + w - t, y + t, t, inner_h, color);
        }
    }

    /// Appends bitmap ASCII text using vanilla Minecraft `ascii.png` 16x16 grid UVs.
    ///
    /// Supports full vanilla Minecraft `§` formatting codes:
    /// - `§0`–`§f`: exact 16 vanilla RGB colors (also resets active style flags)
    /// - `§l`: bold (`+scale` horizontal double-draw and `+scale` advance)
    /// - `§o`: italic (top vertices skewed `+1.5 * scale`)
    /// - `§n`: underline (1px solid `SOLID_UV` bar beneath baseline)
    /// - `§m`: strikethrough (1px solid `SOLID_UV` bar across midline)
    /// - `§k`: obfuscated (same-width scrambled glyph)
    /// - `§r`: reset color and all style flags
    ///
    /// Cyrillic characters (`U+0400..=U+04FF`) are cleanly transliterated in ASCII-only mode;
    /// use [`push_unicode_text`] when a `font/unicode_page_04.png` draw list is also bound.
    /// Returns the total horizontal advance width in pixels.
    pub fn push_text(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        text: &str,
        color: [f32; 4],
        shadow: bool,
    ) -> f32 {
        push_ascii_formatted_impl(self, None, x, y, scale, text, color, shadow)
    }

    /// Alias for [`Self::push_text`] with full vanilla `§` color and style formatting.
    #[inline]
    pub fn push_formatted_text(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        text: &str,
        color: [f32; 4],
        shadow: bool,
    ) -> f32 {
        self.push_text(x, y, scale, text, color, shadow)
    }

    /// Appends vanilla 1.8.9 Standard Galactic Alphabet (SGA) runic text directly using textured
    /// `assets/minecraft/textures/font/ascii_sga.png` 16×16 glyph grid UVs and live
    /// [`sga_glyph_advance`] character widths (`FontRenderer.renderDefaultChar`, `FontRenderer.java:160-178`).
    ///
    /// Target draw list MUST be bound to `ScreenTexture::FontSga` (`textures/font/ascii_sga.png`).
    /// Matches `mc.standardGalacticFontRenderer` (`GuiEnchantment.java:156-175`) 1-to-1 and returns
    /// the total horizontal advance width in pixels (matching [`measure_sga_text`]).
    pub fn push_sga_text(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        text: &str,
        color: [f32; 4],
    ) -> f32 {
        if !(x.is_finite() && y.is_finite() && scale.is_finite()) || scale <= 0.0 || text.is_empty()
        {
            return 0.0;
        }

        let fg = Self::sanitize_color(color);
        let mut cursor_x = x;
        let mut chars = text.chars();
        while let Some(ch) = chars.next() {
            if ch == '§' {
                let _ = chars.next();
                continue;
            }
            if ch == ' ' {
                cursor_x += 4.0 * scale;
                continue;
            }
            let lower = ch.to_ascii_lowercase();
            let byte = char_to_ascii_byte(lower);
            let adv = sga_glyph_advance(lower);
            // Exact vanilla `FontRenderer.renderDefaultChar` (`FontRenderer.java:161-177`):
            // quad width = charWidth - 1.01, height = 7.99, cropped UV inside the 128×128 cell grid.
            let draw_w_unscaled = (adv - 1.01).clamp(0.0, 7.99);
            if draw_w_unscaled > 0.0 {
                let u_px = ((byte % 16) as f32) * 8.0;
                let v_px = ((byte / 16) as f32) * 8.0;
                let uv = [
                    u_px / 128.0,
                    v_px / 128.0,
                    (u_px + draw_w_unscaled) / 128.0,
                    (v_px + 7.99) / 128.0,
                ];
                self.push_textured_rect(
                    cursor_x,
                    y,
                    draw_w_unscaled * scale,
                    7.99 * scale,
                    uv,
                    fg,
                );
            }
            cursor_x += adv * scale;
        }
        cursor_x - x
    }
}

/// Exact vanilla 1.8.9 `FontRenderer.readFontTexture()` advance widths (in unscaled pixels)
/// computed from `assets/minecraft/textures/font/ascii_sga.png` for `'a'..='z'`.
pub const SGA_GLYPH_ADVANCES: [u8; 26] = [
    6, 6, 3, 6, 6, 6, 4, 6, 2, 2, 6, 4, 6, // a..m
    5, 5, 4, 6, 5, 3, 6, 6, 6, 6, 6, 4, 6, // n..z
];

/// Returns the unscaled horizontal advance width (at `scale = 1.0`) for a Standard Galactic
/// Alphabet glyph matching vanilla 1.8.9 `mc.standardGalacticFontRenderer` (`ascii_sga.png`),
/// reading live pack widths installed via [`set_sga_glyph_advances`] when present.
#[inline]
pub fn sga_glyph_advance(ch: char) -> f32 {
    if ch == ' ' {
        return 4.0;
    }
    let lower = ch.to_ascii_lowercase();
    let byte = char_to_ascii_byte(lower);
    if let Some(custom) = with_font_store(|store| store.get_sga(byte)) {
        return custom;
    }
    if lower.is_ascii_lowercase() {
        SGA_GLYPH_ADVANCES[(lower as u8 - b'a') as usize] as f32
    } else {
        glyph_advance(byte)
    }
}

/// Measures the rendered pixel width of Standard Galactic Alphabet `text` at `scale`,
/// using exact vanilla 1.8.9 `ascii_sga.png` character widths.
pub fn measure_sga_text(scale: f32, text: &str) -> f32 {
    if !scale.is_finite() || scale <= 0.0 || text.is_empty() {
        return 0.0;
    }
    let mut width = 0.0_f32;
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            let _ = chars.next();
            continue;
        }
        width += sga_glyph_advance(ch) * scale;
    }
    width
}

/// Emits one styled glyph for a single pass (`shadow_pass = true` emits only the drop-shadow
/// offset pass; `shadow_pass = false` emits only the foreground pass), matching vanilla
/// `FontRenderer.renderString` two-pass shadow-before-foreground painter's order.
#[allow(clippy::too_many_arguments)]
fn emit_styled_glyph_pass(
    glyph_list: &mut UiDrawList,
    cursor_x: f32,
    y: f32,
    scale: f32,
    uv: [f32; 4],
    style: TextStyle,
    shadow_pass: bool,
) {
    emit_styled_glyph_pass_sized(
        glyph_list,
        cursor_x,
        y,
        GLYPH_CELL_PX * scale,
        GLYPH_CELL_PX * scale,
        scale,
        scale,
        uv,
        style,
        shadow_pass,
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_styled_glyph_pass_sized(
    glyph_list: &mut UiDrawList,
    cursor_x: f32,
    y: f32,
    glyph_w: f32,
    glyph_h: f32,
    scale: f32,
    offset_step: f32,
    uv: [f32; 4],
    style: TextStyle,
    shadow_pass: bool,
) {
    if glyph_w <= 0.0 || glyph_h <= 0.0 {
        return;
    }
    // Vanilla 1.8.9 FontRenderer.java:163, 205: italic skew is ±1.0 px (top +1, bottom -1).
    let italic_skew = if style.italic { scale } else { 0.0 };
    let active_color = style.color;

    if shadow_pass {
        let shadow_color = [
            active_color[0] * 0.25,
            active_color[1] * 0.25,
            active_color[2] * 0.25,
            active_color[3],
        ];
        glyph_list.push_textured_quad_skewed(
            cursor_x + offset_step,
            y + offset_step,
            glyph_w,
            glyph_h,
            italic_skew,
            uv,
            shadow_color,
        );
        if style.bold {
            glyph_list.push_textured_quad_skewed(
                cursor_x + 2.0 * offset_step,
                y + offset_step,
                glyph_w,
                glyph_h,
                italic_skew,
                uv,
                shadow_color,
            );
        }
    } else {
        glyph_list.push_textured_quad_skewed(
            cursor_x,
            y,
            glyph_w,
            glyph_h,
            italic_skew,
            uv,
            active_color,
        );
        if style.bold {
            glyph_list.push_textured_quad_skewed(
                cursor_x + offset_step,
                y,
                glyph_w,
                glyph_h,
                italic_skew,
                uv,
                active_color,
            );
        }
    }
}

/// Emits underline (`§n`) and strikethrough (`§m`) solid bars for one character advance span
/// during a single pass (`shadow_pass = true` for shadow pass, `false` for foreground pass).
#[allow(clippy::too_many_arguments)]
fn emit_style_bars_pass(
    solid_list: &mut UiDrawList,
    cursor_x: f32,
    y: f32,
    scale: f32,
    advance: f32,
    style: TextStyle,
    shadow_pass: bool,
) {
    if !style.underline && !style.strikethrough {
        return;
    }
    let active_color = style.color;
    let draw_color = if shadow_pass {
        [
            active_color[0] * 0.25,
            active_color[1] * 0.25,
            active_color[2] * 0.25,
            active_color[3],
        ]
    } else {
        active_color
    };
    let bar_h = scale;
    let off = if shadow_pass { scale } else { 0.0 };

    if style.strikethrough {
        // Exact vanilla `FontRenderer.java:357-360`: `FONT_HEIGHT = 9`, `FONT_HEIGHT / 2 = 4`,
        // quad spans `[posY + 4 - 1, posY + 4]` -> top edge at `y + 3.0 * scale`, height `1.0 * scale`.
        let strike_y = y + 3.0 * scale;
        solid_list.push_rect(cursor_x + off, strike_y + off, advance, bar_h, draw_color);
    }

    if style.underline {
        // Vanilla 1.8.9 FontRenderer.java:370-374: starts at posX - 1 to join seamlessly across glyphs.
        let under_y = y + 8.0 * scale;
        solid_list.push_rect(
            cursor_x - scale + off,
            under_y + off,
            advance + scale,
            bar_h,
            draw_color,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_ascii_formatted_pass(
    font_list: &mut UiDrawList,
    solid_list: &mut Option<&mut UiDrawList>,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    base_color: [f32; 4],
    obf_salt: u32,
    shadow_pass: bool,
) -> f32 {
    let mut style = TextStyle::new(base_color);
    let mut cursor_x = x;
    let mut char_index = 0u32;

    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            if let Some(code) = chars.next() {
                style.apply_code(code, base_color);
            }
            continue;
        }
        if is_invisible_font_char(ch) {
            continue;
        }

        if let Some(trans) = transliterate_cyrillic(ch) {
            for raw_byte in trans.bytes() {
                let byte = if style.obfuscated {
                    obfuscate_ascii_byte(raw_byte, char_index.wrapping_add(obf_salt))
                } else {
                    raw_byte
                };
                let advance = (glyph_advance(raw_byte) + if style.bold { 1.0 } else { 0.0 }) * scale;
                if byte != b' ' {
                    emit_styled_glyph_pass(
                        font_list,
                        cursor_x,
                        y,
                        scale,
                        glyph_uv(byte),
                        style,
                        shadow_pass,
                    );
                }
                if let Some(solid) = solid_list.as_deref_mut() {
                    emit_style_bars_pass(solid, cursor_x, y, scale, advance, style, shadow_pass);
                } else {
                    emit_style_bars_pass(font_list, cursor_x, y, scale, advance, style, shadow_pass);
                }
                cursor_x += advance;
                char_index = char_index.wrapping_add(1);
            }
            continue;
        }

        let raw_byte = char_to_ascii_byte(ch);
        let byte = if style.obfuscated {
            obfuscate_ascii_byte(raw_byte, char_index.wrapping_add(obf_salt))
        } else {
            raw_byte
        };
        let advance = (glyph_advance(raw_byte) + if style.bold { 1.0 } else { 0.0 }) * scale;

        if byte != b' ' {
            emit_styled_glyph_pass(
                font_list,
                cursor_x,
                y,
                scale,
                glyph_uv(byte),
                style,
                shadow_pass,
            );
        }
        if let Some(solid) = solid_list.as_deref_mut() {
            emit_style_bars_pass(solid, cursor_x, y, scale, advance, style, shadow_pass);
        } else {
            emit_style_bars_pass(font_list, cursor_x, y, scale, advance, style, shadow_pass);
        }

        cursor_x += advance;
        char_index = char_index.wrapping_add(1);
    }

    cursor_x - x
}

#[allow(clippy::too_many_arguments)]
fn push_ascii_formatted_impl(
    font_list: &mut UiDrawList,
    mut solid_list: Option<&mut UiDrawList>,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    default_color: [f32; 4],
    shadow: bool,
) -> f32 {
    if !(x.is_finite() && y.is_finite() && scale.is_finite()) || scale <= 0.0 || text.is_empty() {
        return 0.0;
    }

    let base_color = UiDrawList::sanitize_color(default_color);
    let obf_salt = obfuscation_tick();

    // Vanilla `FontRenderer.renderString`: draw entire drop-shadow pass first, then foreground pass.
    if shadow {
        push_ascii_formatted_pass(
            font_list,
            &mut solid_list,
            x,
            y,
            scale,
            text,
            base_color,
            obf_salt,
            true,
        );
    }
    push_ascii_formatted_pass(
        font_list,
        &mut solid_list,
        x,
        y,
        scale,
        text,
        base_color,
        obf_salt,
        false,
    )
}

/// Renders vanilla `§`-formatted text routing ASCII glyphs to `font_list` and underline (`§n`) /
/// strikethrough (`§m`) bars to `solid_list`.
///
/// Returns the total horizontal advance width in pixels.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn push_text_formatted_with_solid(
    font_list: &mut UiDrawList,
    solid_list: &mut UiDrawList,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    default_color: [f32; 4],
    shadow: bool,
) -> f32 {
    push_ascii_formatted_impl(
        font_list,
        Some(solid_list),
        x,
        y,
        scale,
        text,
        default_color,
        shadow,
    )
}

#[allow(clippy::too_many_arguments)]
fn push_unicode_text_pass(
    ascii_list: &mut UiDrawList,
    unicode04_list: &mut UiDrawList,
    solid_list: &mut Option<&mut UiDrawList>,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    base_color: [f32; 4],
    obf_salt: u32,
    shadow_pass: bool,
) -> f32 {
    let mut style = TextStyle::new(base_color);
    let mut cursor_x = x;
    let mut char_index = 0u32;

    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            if let Some(code) = chars.next() {
                style.apply_code(code, base_color);
            }
            continue;
        }
        if is_invisible_font_char(ch) {
            continue;
        }

        let bold_extra = if style.bold { 1.0 } else { 0.0 };

        if let Some((cyr_uv, cyr_w, cyr_adv)) = unicode_cyrillic_metrics(ch) {
            let bold_add = if style.bold && cyr_adv > 0.0 { 1.0 } else { 0.0 };
            let advance = (cyr_adv + bold_add) * scale;
            let (uv, draw_w) = if style.obfuscated {
                let scrambled_code =
                    0x0410 + ((char_index.wrapping_add(obf_salt).wrapping_mul(37) + (ch as u32)) % 64);
                let scrambled_ch = char::from_u32(scrambled_code).unwrap_or(ch);
                unicode_cyrillic_metrics(scrambled_ch)
                    .map_or((cyr_uv, cyr_w), |(u, w, _)| (u, w))
            } else {
                (cyr_uv, cyr_w)
            };
            // Vanilla FontRenderer.java:322-350: Unicode glyphs use 0.5*scale shadow & bold offset.
            emit_styled_glyph_pass_sized(
                unicode04_list,
                cursor_x,
                y,
                draw_w * scale,
                GLYPH_CELL_PX * scale,
                scale,
                0.5 * scale,
                uv,
                style,
                shadow_pass,
            );
            if advance > 0.0 {
                if let Some(solid) = solid_list.as_deref_mut() {
                    emit_style_bars_pass(solid, cursor_x, y, scale, advance, style, shadow_pass);
                } else {
                    emit_style_bars_pass(ascii_list, cursor_x, y, scale, advance, style, shadow_pass);
                }
            }
            cursor_x += advance;
            char_index = char_index.wrapping_add(1);
            continue;
        }

        let raw_byte = char_to_ascii_byte(ch);
        let byte = if style.obfuscated {
            obfuscate_ascii_byte(raw_byte, char_index.wrapping_add(obf_salt))
        } else {
            raw_byte
        };
        let advance = (glyph_advance(raw_byte) + bold_extra) * scale;

        if byte != b' ' {
            emit_styled_glyph_pass(
                ascii_list,
                cursor_x,
                y,
                scale,
                glyph_uv(byte),
                style,
                shadow_pass,
            );
        }
        if let Some(solid) = solid_list.as_deref_mut() {
            emit_style_bars_pass(solid, cursor_x, y, scale, advance, style, shadow_pass);
        } else {
            emit_style_bars_pass(ascii_list, cursor_x, y, scale, advance, style, shadow_pass);
        }

        cursor_x += advance;
        char_index = char_index.wrapping_add(1);
    }

    cursor_x - x
}

/// Renders mixed ASCII + Cyrillic (`U+0400..=U+04FF`) text with full vanilla `§` formatting:
/// - Printable ASCII & CP437 (`ascii.png` 256-char table) -> `ascii_list` (`font/ascii.png`)
/// - Cyrillic (`U+0400..=U+04FF`) -> `unicode04_list` (`font/unicode_page_04.png`)
/// - Underline (`§n`) & strikethrough (`§m`) bars -> `solid_list` (or `ascii_list` if `None`)
///
/// Uses vanilla 1.8.9 two-pass shadow-before-foreground ordering so later shadows never overlap
/// earlier foreground glyphs. Returns the total horizontal advance width in pixels.
#[allow(clippy::too_many_arguments)]
pub fn push_unicode_text(
    ascii_list: &mut UiDrawList,
    unicode04_list: &mut UiDrawList,
    mut solid_list: Option<&mut UiDrawList>,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    default_color: [f32; 4],
    shadow: bool,
) -> f32 {
    if !(x.is_finite() && y.is_finite() && scale.is_finite()) || scale <= 0.0 || text.is_empty() {
        return 0.0;
    }

    let base_color = UiDrawList::sanitize_color(default_color);
    let obf_salt = obfuscation_tick();

    if shadow {
        push_unicode_text_pass(
            ascii_list,
            unicode04_list,
            &mut solid_list,
            x,
            y,
            scale,
            text,
            base_color,
            obf_salt,
            true,
        );
    }
    push_unicode_text_pass(
        ascii_list,
        unicode04_list,
        &mut solid_list,
        x,
        y,
        scale,
        text,
        base_color,
        obf_salt,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn push_unicode_text_paged_pass(
    ascii_list: &mut UiDrawList,
    unicode_pages: &mut BTreeMap<u8, UiDrawList>,
    solid_list: &mut Option<&mut UiDrawList>,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    base_color: [f32; 4],
    obf_salt: u32,
    force_unicode: bool,
    shadow_pass: bool,
) -> f32 {
    let mut style = TextStyle::new(base_color);
    let mut cursor_x = x;
    let mut char_index = 0u32;

    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            if let Some(code) = chars.next() {
                style.apply_code(code, base_color);
            }
            continue;
        }

        if ch == ' ' {
            let advance = (4.0 + if style.bold { 1.0 } else { 0.0 }) * scale;
            if let Some(solid) = solid_list.as_deref_mut() {
                emit_style_bars_pass(solid, cursor_x, y, scale, advance, style, shadow_pass);
            } else {
                emit_style_bars_pass(ascii_list, cursor_x, y, scale, advance, style, shadow_pass);
            }
            cursor_x += advance;
            char_index = char_index.wrapping_add(1);
            continue;
        }

        if !force_unicode
            && let Some(raw_byte) = char_to_cp437_index(ch)
        {
            let byte = if style.obfuscated {
                obfuscate_ascii_byte(raw_byte, char_index.wrapping_add(obf_salt))
            } else {
                raw_byte
            };
            let base_adv = glyph_advance(raw_byte);
            let advance = (base_adv + if style.bold && base_adv > 0.0 { 1.0 } else { 0.0 }) * scale;

            emit_styled_glyph_pass(
                ascii_list,
                cursor_x,
                y,
                scale,
                glyph_uv(byte),
                style,
                shadow_pass,
            );
            if advance > 0.0 {
                if let Some(solid) = solid_list.as_deref_mut() {
                    emit_style_bars_pass(solid, cursor_x, y, scale, advance, style, shadow_pass);
                } else {
                    emit_style_bars_pass(ascii_list, cursor_x, y, scale, advance, style, shadow_pass);
                }
            }
            cursor_x += advance;
            char_index = char_index.wrapping_add(1);
            continue;
        }

        if let Some(metrics) = unicode_bmp_metrics(ch) {
            let bold_add = if style.bold && metrics.advance_px > 0.0 {
                1.0
            } else {
                0.0
            };
            let advance = (metrics.advance_px + bold_add) * scale;
            if metrics.draw_width_px > 0.0 {
                let (page, uv, draw_w) = if style.obfuscated {
                    if metrics.page == 0x04 {
                        let scrambled_code = 0x0410
                            + ((char_index.wrapping_add(obf_salt).wrapping_mul(37) + (ch as u32)) % 64);
                        let scrambled_ch = char::from_u32(scrambled_code).unwrap_or(ch);
                        unicode_bmp_metrics(scrambled_ch).map_or(
                            (metrics.page, metrics.uv, metrics.draw_width_px),
                            |m| (m.page, m.uv, m.draw_width_px),
                        )
                    } else if let Some(cp437) = char_to_cp437_index(ch) {
                        let obf_b = obfuscate_ascii_byte(cp437, char_index.wrapping_add(obf_salt));
                        let obf_ch = CP437_ASCII_TABLE[obf_b as usize];
                        unicode_bmp_metrics(obf_ch).map_or(
                            (metrics.page, metrics.uv, metrics.draw_width_px),
                            |m| (m.page, m.uv, m.draw_width_px),
                        )
                    } else {
                        (metrics.page, metrics.uv, metrics.draw_width_px)
                    }
                } else {
                    (metrics.page, metrics.uv, metrics.draw_width_px)
                };
                // Vanilla FontRenderer.java:322-350: Unicode glyphs use 0.5*scale shadow & bold offset.
                let page_list = unicode_pages.entry(page).or_default();
                emit_styled_glyph_pass_sized(
                    page_list,
                    cursor_x,
                    y,
                    draw_w * scale,
                    GLYPH_CELL_PX * scale,
                    scale,
                    0.5 * scale,
                    uv,
                    style,
                    shadow_pass,
                );
            }
            if advance > 0.0 {
                if let Some(solid) = solid_list.as_deref_mut() {
                    emit_style_bars_pass(solid, cursor_x, y, scale, advance, style, shadow_pass);
                } else {
                    emit_style_bars_pass(ascii_list, cursor_x, y, scale, advance, style, shadow_pass);
                }
            }
            cursor_x += advance;
            char_index = char_index.wrapping_add(1);
            continue;
        }

        // Exact vanilla 1.8.9 `FontRenderer.java:192-195`: non-BMP Unicode scalars (> U+FFFF,
        // encoded in Java UTF-16 as surrogate pairs in `0xD800..=0xDFFF` where `glyph_sizes.bin`
        // is `0`) have 0px advance and emit zero quads (never falling back to '?'!).
    }

    cursor_x - x
}

/// Renders mixed ASCII + full multi-page Unicode BMP (`U+0000..=U+FFFF`, `unicode_page_XX.png`)
/// text with full vanilla `§` formatting and `force_unicode_font()` support (`FontRenderer.java:150-218`):
/// - CP437 glyphs (when `!force_unicode_font()`) -> `ascii_list` (`textures/font/ascii.png`)
/// - Unicode BMP glyphs (or all non-space BMP chars when `force_unicode_font()`) -> `unicode_pages[page]`
/// - Underline (`§n`) & strikethrough (`§m`) bars -> `solid_list` (or `ascii_list` if `None`)
///
/// Uses vanilla 1.8.9 two-pass shadow-before-foreground ordering and returns the exact total
/// horizontal advance width in pixels (matching [`measure_unicode_text`] 1-to-1).
#[allow(clippy::too_many_arguments)]
pub fn push_unicode_text_paged(
    ascii_list: &mut UiDrawList,
    unicode_pages: &mut BTreeMap<u8, UiDrawList>,
    mut solid_list: Option<&mut UiDrawList>,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    default_color: [f32; 4],
    shadow: bool,
) -> f32 {
    if !(x.is_finite() && y.is_finite() && scale.is_finite()) || scale <= 0.0 || text.is_empty() {
        return 0.0;
    }

    let base_color = UiDrawList::sanitize_color(default_color);
    let obf_salt = obfuscation_tick();
    let force_unicode = force_unicode_font();

    if shadow {
        push_unicode_text_paged_pass(
            ascii_list,
            unicode_pages,
            &mut solid_list,
            x,
            y,
            scale,
            text,
            base_color,
            obf_salt,
            force_unicode,
            true,
        );
    }
    push_unicode_text_paged_pass(
        ascii_list,
        unicode_pages,
        &mut solid_list,
        x,
        y,
        scale,
        text,
        base_color,
        obf_salt,
        force_unicode,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_formatting_codes_bold_italic_underline_strike_obfuscated_and_reset() {
        let mut draw = UiDrawList::new();
        let scale = 2.0;

        // Bold adds +1px per char and double-draws each glyph
        let normal_w = measure_text(scale, "AB");
        let bold_w = measure_text(scale, "§lAB");
        assert!((bold_w - (normal_w + 2.0 * scale)).abs() < 1e-4);

        let emitted_w = draw.push_text(0.0, 0.0, scale, "§a§lAB§rC", [1.0, 1.0, 1.0, 1.0], false);
        assert!((emitted_w - measure_text(scale, "§a§lAB§rC")).abs() < 1e-4);
        // 'A' bold (2 quads) + 'B' bold (2 quads) + 'C' normal (1 quad) = 5 quads
        assert_eq!(draw.quad_count(), 5);
        // First quad is green (§a = 0x55FF55), last quad is reset white (§r)
        assert_eq!(draw.vertices[0].color, [85.0 / 255.0, 1.0, 85.0 / 255.0, 1.0]);
        assert_eq!(draw.vertices[4 * 4].color, [1.0, 1.0, 1.0, 1.0]);
        // Bold second pass of 'A' is offset by +scale horizontally
        assert!((draw.vertices[4].pos[0] - (draw.vertices[0].pos[0] + scale)).abs() < 1e-4);

        // Color code resets active style flags (vanilla FontRenderer behavior)
        assert!((measure_text(1.0, "§lA§cB") - (glyph_advance(b'A') + 1.0 + glyph_advance(b'B'))).abs() < 1e-4);

        // Italic skews top two vertices by +1.0 * scale and bottom two by -1.0 * scale
        // (exact vanilla FontRenderer.java:169-175).
        let mut italic_draw = UiDrawList::new();
        italic_draw.push_text(10.0, 20.0, scale, "§oX", [1.0, 1.0, 1.0, 1.0], false);
        assert_eq!(italic_draw.quad_count(), 1);
        assert!((italic_draw.vertices[0].pos[0] - (10.0 + scale)).abs() < 1e-4);
        assert!((italic_draw.vertices[1].pos[0] - (10.0 + GLYPH_CELL_PX * scale + scale)).abs() < 1e-4);
        assert!((italic_draw.vertices[2].pos[0] - (10.0 + GLYPH_CELL_PX * scale - scale)).abs() < 1e-4);
        assert!((italic_draw.vertices[3].pos[0] - (10.0 - scale)).abs() < 1e-4);

        // Underline + strikethrough routed cleanly via push_text_formatted_with_solid
        let mut font_list = UiDrawList::new();
        let mut solid_list = UiDrawList::new();
        let w = push_text_formatted_with_solid(
            &mut font_list,
            &mut solid_list,
            0.0,
            0.0,
            scale,
            "§n§mHi",
            [1.0, 1.0, 1.0, 1.0],
            true,
        );
        assert!((w - measure_text(scale, "§n§mHi")).abs() < 1e-4);
        // 2 glyphs * 2 (shadow + fg) = 4 quads in font_list
        assert_eq!(font_list.quad_count(), 4);
        // 2 chars * (underline shadow+fg + strike shadow+fg) = 8 solid quads in solid_list
        assert_eq!(solid_list.quad_count(), 8);
        assert!(solid_list.vertices.iter().all(|v| v.uv == SOLID_UV));

        // Obfuscated (§k) preserves exact advance width
        let mut obf_draw = UiDrawList::new();
        let obf_w = obf_draw.push_text(0.0, 0.0, 1.0, "§kHello!", [1.0, 1.0, 1.0, 1.0], false);
        assert!((obf_w - measure_text(1.0, "Hello!")).abs() < 1e-4);
        assert_eq!(obf_draw.quad_count(), 6);
    }

    #[test]
    fn cyrillic_unicode_page04_uvs_and_routing() {
        // 'А' is U+0410 -> col = 0, row = 1
        assert_eq!(
            unicode_cyrillic_uv('А'),
            Some([0.0, 1.0 / 16.0, 1.0 / 16.0, 2.0 / 16.0])
        );
        assert_eq!(unicode_page04_uv('А'), unicode_cyrillic_uv('А'));
        // 'я' is U+044F -> col = 15, row = 4
        assert_eq!(
            unicode_cyrillic_uv('я'),
            Some([15.0 / 16.0, 4.0 / 16.0, 1.0, 5.0 / 16.0])
        );
        // Non-Cyrillic returns None
        assert_eq!(unicode_cyrillic_uv('A'), None);

        // Mixed ASCII + Cyrillic text routes glyphs to separate batches cleanly
        let mut ascii = UiDrawList::new();
        let mut uni04 = UiDrawList::new();
        let mut solid = UiDrawList::new();
        let w = push_unicode_text(
            &mut ascii,
            &mut uni04,
            Some(&mut solid),
            0.0,
            0.0,
            2.0,
            "§bHi §e§nПривет",
            [1.0, 1.0, 1.0, 1.0],
            false,
        );
        assert!((w - measure_unicode_text(2.0, "§bHi §e§nПривет")).abs() < 1e-4);
        // "Hi" -> 2 ASCII quads (space skipped)
        assert_eq!(ascii.quad_count(), 2);
        // "Привет" -> 6 Cyrillic quads in unicode_page_04
        assert_eq!(uni04.quad_count(), 6);
        // 6 underlined Cyrillic chars -> 6 solid underline quads
        assert_eq!(solid.quad_count(), 6);

        // ASCII-only fallback transliterates Russian instead of rendering "??????"
        let mut ascii_fallback = UiDrawList::new();
        let fb_w = ascii_fallback.push_text(0.0, 0.0, 1.0, "Привет", [1.0, 1.0, 1.0, 1.0], false);
        assert!((fb_w - measure_text(1.0, "Privet")).abs() < 1e-4);
        assert_eq!(ascii_fallback.quad_count(), 6);
    }

    #[test]
    fn alpha_masked_glint_preserves_negative_alpha_sentinel_on_textured_quads_only() {
        let mut list = UiDrawList::new();
        let uv = [0.125, 0.25, 0.1875, 0.3125];
        list.push_glint_rect(10.0, 20.0, 16.0, 16.0, uv);
        assert_eq!(list.quad_count(), 1);
        for v in &list.vertices {
            assert_eq!(v.color, ITEM_GLINT_MASKED_COLOR);
            assert_eq!(v.color[3], -1.0);
        }
        assert_eq!(list.vertices[0].uv, [0.125, 0.25]);
        assert_eq!(list.vertices[2].uv, [0.1875, 0.3125]);

        // Direct push_textured_rect preserves negative alpha clamped to [-1.0, 1.0]
        list.push_textured_rect(0.0, 0.0, 16.0, 16.0, uv, [0.502, 0.251, 0.800, -5.0]);
        assert_eq!(list.vertices[4].color[3], -1.0);

        // Solid rects still clamp negative alpha to 0.0 so SOLID_UV never emits negative alpha
        list.push_rect(0.0, 0.0, 16.0, 16.0, [0.502, 0.251, 0.800, -1.0]);
        assert_eq!(list.vertices[8].color[3], 0.0);
    }

    struct FontStoreTestGuard;

    impl FontStoreTestGuard {
        fn new() -> Self {
            clear_ascii_glyph_advances();
            clear_sga_glyph_advances();
            clear_unicode_glyph_sizes();
            set_force_unicode_font(false);
            Self
        }
    }

    impl Drop for FontStoreTestGuard {
        fn drop(&mut self) {
            clear_ascii_glyph_advances();
            clear_sga_glyph_advances();
            clear_unicode_glyph_sizes();
            set_force_unicode_font(false);
        }
    }

    #[test]
    fn sga_runic_glyphs_emit_textured_ascii_sga_uvs_and_respect_live_advances() {
        let _guard = FontStoreTestGuard::new();
        let alphabet = "abcdefghijklmnopqrstuvwxyz";
        let mut lower_draw = UiDrawList::new();
        let mut upper_draw = UiDrawList::new();
        let color = [104.0 / 255.0, 94.0 / 255.0, 74.0 / 255.0, 1.0];

        let w_lower = lower_draw.push_sga_text(0.0, 0.0, 2.0, alphabet, color);
        let w_upper = upper_draw.push_sga_text(0.0, 0.0, 2.0, "ABCDEFGHIJKLMNOPQRSTUVWXYZ", color);
        assert!((w_lower - measure_sga_text(2.0, alphabet)).abs() < 1e-4);
        assert_eq!(w_lower, w_upper);
        assert_eq!(lower_draw.quad_count(), 26);
        assert_eq!(upper_draw.quad_count(), 26);
        assert!(
            lower_draw
                .vertices
                .iter()
                .all(|v| v.uv != SOLID_UV && (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1])),
            "SGA glyphs must emit real textured ascii_sga.png UVs, never procedural SOLID_UV rectangles"
        );

        // Exact vanilla widths for key SGA letters ('i' = 2, 'c' = 3, 'g' = 4, 'o' = 5, 'a' = 6, ' ' = 4)
        assert_eq!(sga_glyph_advance('i'), 2.0);
        assert_eq!(sga_glyph_advance('c'), 3.0);
        assert_eq!(sga_glyph_advance('g'), 4.0);
        assert_eq!(sga_glyph_advance('o'), 5.0);
        assert_eq!(sga_glyph_advance('a'), 6.0);
        assert_eq!(sga_glyph_advance(' '), 4.0);

        // Verify glyph quads stay strictly within [0, advance - 1.0) horizontally and [0, 7.99] vertically
        for (i, ch) in alphabet.chars().enumerate() {
            let mut single = UiDrawList::new();
            let adv = single.push_sga_text(0.0, 0.0, 1.0, &ch.to_string(), color);
            assert_eq!(adv, SGA_GLYPH_ADVANCES[i] as f32);
            assert_eq!(single.quad_count(), 1, "SGA glyph '{ch}' must emit exactly one textured quad");
            for v in &single.vertices {
                assert!(v.pos[0] >= 0.0 && v.pos[0] <= adv - 1.0, "glyph '{ch}' x={} exceeds {}", v.pos[0], adv - 1.0);
                assert!(v.pos[1] >= 0.0 && v.pos[1] <= 8.0, "glyph '{ch}' y={} exceeds 8.0", v.pos[1]);
            }
        }

        // Live custom resource pack `ascii_sga.png` advances override defaults cleanly.
        let mut custom_sga = [6.0_f32; 256];
        custom_sga[b'a' as usize] = 3.5;
        custom_sga[b'i' as usize] = 7.0;
        set_sga_glyph_advances(&custom_sga);
        assert!((sga_glyph_advance('a') - 3.5).abs() < 1e-4);
        assert!((sga_glyph_advance('A') - 3.5).abs() < 1e-4);
        assert!((sga_glyph_advance('i') - 7.0).abs() < 1e-4);
        assert_eq!(sga_glyph_advance(' '), 4.0);
        assert!((measure_sga_text(2.0, "ai") - (3.5 + 7.0) * 2.0).abs() < 1e-4);

        // Non-finite / zero scale safety
        assert_eq!(lower_draw.push_sga_text(f32::NAN, 0.0, 1.0, "elder", color), 0.0);
        assert_eq!(measure_sga_text(f32::NAN, "elder"), 0.0);
    }

    #[test]
    fn obfuscate_ascii_byte_respects_live_custom_pack_advances() {
        let _guard = FontStoreTestGuard::new();

        // Simulate a 256x256 custom PvP pack font (e.g. Bombies 180k) where 'A', 'B', '!' share
        // a unique 4.5px width that differs completely from vanilla `ASCII_GLYPH_ADVANCES`.
        let mut custom_widths = [6.0_f32; 256];
        custom_widths[b'A' as usize] = 4.5;
        custom_widths[b'B' as usize] = 4.5;
        custom_widths[b'!' as usize] = 4.5;
        custom_widths[b'Q' as usize] = 7.5; // unique width -> must stay 'Q'
        set_ascii_glyph_advances(&custom_widths);

        for salt in 0..64u32 {
            let obf_a = obfuscate_ascii_byte(b'A', salt);
            assert!(
                matches!(obf_a, b'A' | b'B' | b'!'),
                "obfuscated 'A' ({obf_a}) must match live 4.5px width, got {}",
                glyph_advance(obf_a)
            );
            assert!((glyph_advance(obf_a) - 4.5).abs() < 1e-4);

            // Unique custom width picks only itself (zero jitter!)
            assert_eq!(obfuscate_ascii_byte(b'Q', salt), b'Q');
        }
        assert_eq!(obfuscate_ascii_byte(b' ', 123), b' ');
    }

    #[test]
    fn measure_unicode_text_matches_push_unicode_text_with_glyph_sizes_bin() {
        let _guard = FontStoreTestGuard::new();

        // Install custom `glyph_sizes.bin` entries for Cyrillic "Привет" with widths that
        // intentionally disagree with hardcoded `unicode_cyrillic_advance`.
        let mut sizes = [0u8; 65_536];
        // start=1, end=10 -> span=10 -> advance = floor(10*0.5 + 1.0) = 6.0 (vs hardcoded 6)
        sizes['П' as usize] = (1 << 4) | 10;
        // start=2, end=7  -> span=6  -> advance = floor(6*0.5 + 1.0)  = 4.0 (vs hardcoded 6!)
        sizes['р' as usize] = (2 << 4) | 7;
        // start=3, end=4  -> span=2  -> advance = floor(2*0.5 + 1.0)  = 2.0 (vs hardcoded 6!)
        sizes['и' as usize] = (3 << 4) | 4;
        // start=0, end=13 -> span=14 -> advance = floor(14*0.5 + 1.0) = 8.0 (vs hardcoded 6!)
        sizes['в' as usize] = 13;
        // start=1, end=6  -> span=6  -> advance = 4.0 (vs hardcoded 5!)
        sizes['е' as usize] = (1 << 4) | 6;
        // start=2, end=5  -> span=4  -> advance = 3.0 (vs hardcoded 5!)
        sizes['т' as usize] = (2 << 4) | 5;
        set_glyph_sizes(&sizes);

        let text = "§eHi §lПривет";
        let scale = 3.0;
        let measured = measure_unicode_text(scale, text);

        let mut ascii = UiDrawList::new();
        let mut uni04 = UiDrawList::new();
        let mut solid = UiDrawList::new();
        let pushed_w = push_unicode_text(
            &mut ascii,
            &mut uni04,
            Some(&mut solid),
            10.0,
            20.0,
            scale,
            text,
            [1.0, 1.0, 1.0, 1.0],
            true,
        );
        assert!(
            (measured - pushed_w).abs() < 1e-4,
            "measure_unicode_text ({measured}) must match push_unicode_text ({pushed_w}) 1:1 with glyph_sizes.bin"
        );

        let mut ascii2 = UiDrawList::new();
        let mut pages = BTreeMap::new();
        let mut solid2 = UiDrawList::new();
        let paged_w = push_unicode_text_paged(
            &mut ascii2,
            &mut pages,
            Some(&mut solid2),
            10.0,
            20.0,
            scale,
            text,
            [1.0, 1.0, 1.0, 1.0],
            true,
        );
        assert!(
            (measured - paged_w).abs() < 1e-4,
            "measure_unicode_text ({measured}) must match push_unicode_text_paged ({paged_w}) 1:1"
        );
        // Expected unscaled width: 'H'(6) + 'i'(2) + ' '(4) + bold('П'(7)+'р'(5)+'и'(3)+'в'(9)+'е'(5)+'т'(4)) = 12 + 33 = 45px
        assert!((measured - 45.0 * scale).abs() < 1e-4);
    }

    #[test]
    fn unicode_bmp_metrics_and_force_unicode_font_match_font_renderer_189() {
        let _guard = FontStoreTestGuard::new();

        let mut sizes = [0u8; 65_536];
        // ASCII 'A' (U+0041, page 0x00, col 1, row 4): start=2, end=11 -> span=10 -> advance=6.0
        sizes['A' as usize] = (2 << 4) | 11;
        // Greek 'Ω' (U+03A9, page 0x03, col 9, row 10): start=1, end=12 -> span=12 -> advance=7.0
        sizes['Ω' as usize] = (1 << 4) | 12;
        // Japanese '日' (U+65E5, page 0x65, col 5, row 14): start=0, end=15 -> span=16 -> advance=9.0
        sizes['日' as usize] = 0x0F;
        // Undefined glyph (byte == 0) -> zero width / zero advance (`FontRenderer.java:193-195`)
        sizes[0x0500] = 0;
        set_glyph_sizes(&sizes);

        // Exact `FontRenderer.java:196-216` math check for '日' (U+65E5)
        let (page, u0, v0, u1, v1, adv) = unicode_glyph_page_uv_advance('日').unwrap();
        assert_eq!(page, 0x65);
        assert!((u0 - (5.0 * 16.0) / 256.0).abs() < 1e-6);
        assert!((v0 - (14.0 * 16.0) / 256.0).abs() < 1e-6);
        assert!((u1 - (5.0 * 16.0 + 15.98) / 256.0).abs() < 1e-6);
        assert!((v1 - (14.0 * 16.0 + 15.98) / 256.0).abs() < 1e-6);
        assert_eq!(adv, 9.0);

        // Exact `FontRenderer.java:193-195`: glyphWidth == 0 returns 0 advance
        let zero_m = unicode_bmp_metrics(char::from_u32(0x0500).unwrap()).unwrap();
        assert_eq!(zero_m.page, 0x05);
        assert_eq!(zero_m.advance_px, 0.0);
        assert_eq!(zero_m.draw_width_px, 0.0);

        // With force_unicode_font = false: 'A' -> FontAscii, 'Ω' -> FontAscii (CP437 0xEA!), '日' -> page 0x65
        let mut ascii = UiDrawList::new();
        let mut pages = BTreeMap::new();
        let w_default = push_unicode_text_paged(
            &mut ascii,
            &mut pages,
            None,
            0.0,
            0.0,
            1.0,
            "AΩ日",
            [1.0, 1.0, 1.0, 1.0],
            false,
        );
        assert_eq!(ascii.quad_count(), 2, "'A' and CP437 'Ω' go to ascii.png when forceUnicodeFont=false");
        assert_eq!(pages.len(), 1);
        assert_eq!(pages.get(&0x65).map(UiDrawList::quad_count), Some(1));
        assert!((w_default - measure_unicode_text(1.0, "AΩ日")).abs() < 1e-4);

        // With force_unicode_font = true: ALL non-space BMP chars route to their Unicode pages (`FontRenderer.java:156`)
        set_force_unicode_font(true);
        assert!(force_unicode_font());
        let mut ascii_u = UiDrawList::new();
        let mut pages_u = BTreeMap::new();
        let w_forced = push_unicode_text_paged(
            &mut ascii_u,
            &mut pages_u,
            None,
            0.0,
            0.0,
            2.0,
            "A Ω日",
            [1.0, 1.0, 1.0, 1.0],
            true,
        );
        assert_eq!(ascii_u.quad_count(), 0, "forceUnicodeFont=true must route zero glyphs to ascii.png");
        assert_eq!(pages_u.get(&0x00).map(UiDrawList::quad_count), Some(2)); // shadow + fg
        assert_eq!(pages_u.get(&0x03).map(UiDrawList::quad_count), Some(2)); // shadow + fg
        assert_eq!(pages_u.get(&0x65).map(UiDrawList::quad_count), Some(2)); // shadow + fg
        // Expected unscaled width: 'A'(6) + ' '(4) + 'Ω'(7) + '日'(9) = 26px * scale 2.0 = 52.0px
        assert!((w_forced - 52.0).abs() < 1e-4);
        assert!((w_forced - measure_unicode_text(2.0, "A Ω日")).abs() < 1e-4);
        // Verify 0.5*scale shadow offset (`FontRenderer.java:322-327`): shadow at (1.0, 1.0), fg at (0.0, 0.0)
        let page00 = pages_u.get(&0x00).unwrap();
        assert!((page00.vertices[0].pos[0] - 1.0).abs() < 1e-4);
        assert!((page00.vertices[0].pos[1] - 1.0).abs() < 1e-4);
        assert!((page00.vertices[4].pos[0] - 0.0).abs() < 1e-4);
        assert!((page00.vertices[4].pos[1] - 0.0).abs() < 1e-4);
    }

    #[test]
    fn pass21_font_renderer_unknown_code_and_strikethrough_y_1to1() {
        // 1. Unknown `§` code (`FontRenderer.java:264-281`): resets bold/italic/underline/strike/obf & sets White!
        let mut font = UiDrawList::new();
        let mut solid = UiDrawList::new();
        let scale = 2.0;
        let _ = push_text_formatted_with_solid(
            &mut font,
            &mut solid,
            10.0,
            20.0,
            scale,
            "§c§l§mA§zB",
            [0.2, 0.4, 0.6, 1.0],
            false,
        );
        // 'A' draws 2 bold quads (indices 0..8) in red, 'B' draws 1 non-bold quad (indices 8..12) in white!
        assert_eq!(font.quad_count(), 3, "unknown §z must reset bold so 'B' draws 1 quad");
        assert!(
            (font.vertices[8].color[0] - 1.0).abs() < 1e-5
                && (font.vertices[8].color[1] - 1.0).abs() < 1e-5
                && (font.vertices[8].color[2] - 1.0).abs() < 1e-5,
            "unknown §z must switch color to White (colorCode[15])"
        );
        // 2. Strikethrough bar only drawn for 'A' (reset by §z) at exact `y + 3.0 * scale` (`FontRenderer.java:357-360`)!
        assert_eq!(solid.quad_count(), 1, "unknown §z must clear strikethrough");
        assert!(
            (solid.vertices[0].pos[1] - (20.0 + 3.0 * scale)).abs() < 1e-5,
            "strikethrough top must be y + 3*scale, got {}",
            solid.vertices[0].pos[1]
        );
        assert!(
            (solid.vertices[2].pos[1] - (20.0 + 4.0 * scale)).abs() < 1e-5,
            "strikethrough bottom must be y + 4*scale, got {}",
            solid.vertices[2].pos[1]
        );
    }

    #[test]
    fn hypixel_non_bmp_emoji_scoreboard_keys_render_invisible_zero_width() {
        let _guard = FontStoreTestGuard::new();

        // Exact Hypixel 1.8.9 scoreboard trick: non-BMP emojis (> U+FFFF) inserted between
        // team prefix & suffix as unique invisible entry keys (`www.hypixel.ne` + 👾 + `t`).
        let cases = [
            ("§ewww.hypixel.ne\u{1F47E}t", "§ewww.hypixel.net"),
            ("§712/10/26  §8L5\u{1F382}H", "§712/10/26  §8L5H"),
            ("§fTotal Wins: §a0\u{1F4B0}", "§fTotal Wins: §a0"),
            ("§fCoins: §6335\u{1F389}\u{FE0F}", "§fCoins: §6335"),
            ("§l\u{1F3C6}\u{200B}", "§l"),
            ("§nA\u{1F4A3}B", "§nAB"),
        ];

        let qmark_uv = glyph_uv(b'?');
        for (with_emoji, expected_clean) in cases {
            let w_emoji = measure_unicode_text(2.0, with_emoji);
            let w_clean = measure_unicode_text(2.0, expected_clean);
            assert!(
                (w_emoji - w_clean).abs() < 1e-4,
                "measure_unicode_text mismatch for {with_emoji:?}: got {w_emoji}, expected {w_clean}"
            );

            let mut ascii_e = UiDrawList::new();
            let mut pages_e = BTreeMap::new();
            let mut solid_e = UiDrawList::new();
            let pushed_e = push_unicode_text_paged(
                &mut ascii_e,
                &mut pages_e,
                Some(&mut solid_e),
                0.0,
                0.0,
                2.0,
                with_emoji,
                [1.0; 4],
                true,
            );

            let mut ascii_c = UiDrawList::new();
            let mut pages_c = BTreeMap::new();
            let mut solid_c = UiDrawList::new();
            let pushed_c = push_unicode_text_paged(
                &mut ascii_c,
                &mut pages_c,
                Some(&mut solid_c),
                0.0,
                0.0,
                2.0,
                expected_clean,
                [1.0; 4],
                true,
            );

            assert!((pushed_e - pushed_c).abs() < 1e-4);
            assert_eq!(
                ascii_e.quad_count(),
                ascii_c.quad_count(),
                "non-BMP emoji in {with_emoji:?} must not emit any '?' glyph quads"
            );
            assert_eq!(solid_e.quad_count(), solid_c.quad_count());
            for q in 0..ascii_e.quad_count() {
                let v0 = ascii_e.vertices[q * 4].uv;
                let v2 = ascii_e.vertices[q * 4 + 2].uv;
                assert_ne!(
                    [v0[0], v0[1], v2[0], v2[1]],
                    qmark_uv,
                    "must never emit '?' UV for non-BMP scalar in {with_emoji:?}"
                );
            }

            // ASCII-only fallback (`measure_text` + `push_text`) and `push_unicode_text` also skip non-BMP cleanly.
            assert!((measure_text(1.0, with_emoji) - measure_text(1.0, expected_clean)).abs() < 1e-4);
            let mut asc_only = UiDrawList::new();
            let mut asc_clean = UiDrawList::new();
            let _ = asc_only.push_text(0.0, 0.0, 1.0, with_emoji, [1.0; 4], false);
            let _ = asc_clean.push_text(0.0, 0.0, 1.0, expected_clean, [1.0; 4], false);
            assert_eq!(asc_only.quad_count(), asc_clean.quad_count());

            let mut u_asc = UiDrawList::new();
            let mut u_04 = UiDrawList::new();
            let mut uc_asc = UiDrawList::new();
            let mut uc_04 = UiDrawList::new();
            let _ = push_unicode_text(&mut u_asc, &mut u_04, None, 0.0, 0.0, 1.0, with_emoji, [1.0; 4], false);
            let _ = push_unicode_text(&mut uc_asc, &mut uc_04, None, 0.0, 0.0, 1.0, expected_clean, [1.0; 4], false);
            assert_eq!(u_asc.quad_count(), uc_asc.quad_count());
        }
    }
}
