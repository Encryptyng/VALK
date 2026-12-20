//! Exact vanilla Minecraft 1.8.9 3D world sign text mesh builder (TileEntitySignRenderer & FontRenderer).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use glam::{Mat4, Vec3};

use crate::box_mesh::EntityVertex;

use crate::geometry::append_quad;
/// Vanilla resource path for the 16×16 ASCII bitmap font (`FontRenderer`).
pub const ASCII_FONT_TEXTURE: &str = "textures/font/ascii.png";

/// Sign render scale (`2.0 / 3.0 = 0.6666667` in `TileEntitySignRenderer`).
pub const SIGN_RENDER_SCALE: f32 = 2.0 / 3.0;

/// Sign 3D text pixel-to-block scale (`0.015625 * (2.0 / 3.0) = 0.010416667` in `TileEntitySignRenderer`).
pub const SIGN_TEXT_SCALE: f32 = 0.015_625 * SIGN_RENDER_SCALE;

/// Sign text vertical line spacing in font pixels (`10` px in `TileEntitySignRenderer`).
pub const SIGN_TEXT_LINE_SPACING_PX: f32 = 10.0;

/// Maximum horizontal text width in font pixels before clipping on a sign (`90` px in `TileEntitySignRenderer`).
pub const SIGN_TEXT_MAX_WIDTH_PX: f32 = 90.0;

/// Default dark charcoal text color on vanilla signs (`[0.0, 0.0, 0.0, 1.0]`).
pub const SIGN_TEXT_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

// ============================================================================
// 8. 3D World Sign Text (TileEntitySignRenderer.java & FontRenderer.java)
// ============================================================================

/// Exact vanilla Minecraft 1.8.9 256-character `ascii.png` CP437 mapping (`FontRenderer.java:303`).
///
/// Indices `0..=24` hold accented Latin letters, `32..=126` hold standard printable ASCII,
/// and `128..=254` hold IBM Code Page 437 box-drawing, accented, and math symbols.
pub const SIGN_CP437_TABLE: [char; 256] = [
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

/// Exact vanilla Minecraft 1.8.9 `FontRenderer.readFontTexture()` (`FontRenderer.java:100-135`)
/// horizontal advance widths in font pixels for all 256 `ascii.png` CP437 glyphs.
pub const VANILLA_SIGN_ASCII_ADVANCES: [u8; 256] = [
    // 0x00..0x0F
    6, 6, 6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6, 6, 6, 4,
    // 0x10..0x1F
    4, 6, 7, 6, 6, 6, 6, 6, 6, 1, 1, 1, 1, 1, 1, 1,
    // 0x20..0x2F (' ' = 4, '!' = 2, '"' = 5, ''' = 3, '(' ')' '*' = 5, ',' '.' = 2)
    4, 2, 5, 6, 6, 6, 6, 3, 5, 5, 5, 6, 2, 6, 2, 6,
    // 0x30..0x3F (':' ';' = 2, '<' '>' = 5)
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 2, 2, 5, 6, 5, 6,
    // 0x40..0x4F ('@' = 7, 'I' = 4)
    7, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6,
    // 0x50..0x5F ('[' ']' = 4)
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 4, 6, 6,
    // 0x60..0x6F ('`' = 3, 'f' 'k' = 5, 'i' = 2, 'l' = 3)
    3, 6, 6, 6, 6, 6, 5, 6, 6, 2, 6, 5, 3, 6, 6, 6,
    // 0x70..0x7F ('t' = 4, '{' '}' = 5, '|' = 2, '~' = 7)
    6, 6, 6, 6, 4, 6, 6, 6, 6, 6, 6, 5, 2, 5, 7, 6,
    // 0x80..0x8F ('ï' = 4, 'ì' = 3)
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6, 3, 6, 6,
    // 0x90..0x9F ('×' = 4)
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 4, 6,
    // 0xA0..0xAF ('í' = 3, '®' = 7, '¡' = 2)
    6, 3, 6, 6, 6, 6, 6, 6, 6, 7, 6, 6, 6, 2, 6, 6,
    // 0xB0..0xBF
    8, 9, 9, 6, 6, 6, 8, 8, 6, 8, 8, 8, 8, 8, 6, 6,
    // 0xC0..0xCF
    9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9,
    // 0xD0..0xDF
    9, 9, 9, 9, 9, 9, 9, 9, 9, 6, 9, 9, 9, 5, 9, 9,
    // 0xE0..0xEF
    8, 7, 7, 8, 7, 8, 8, 8, 7, 8, 8, 7, 9, 9, 6, 7,
    // 0xF0..0xFF
    7, 7, 7, 7, 9, 6, 7, 8, 7, 6, 6, 9, 7, 6, 7, 1,
];

/// Solid opaque white texel UV inside the CP437 full-block glyph (`0xDB` `'█'`, col=11, row=13)
/// used to draw `§n` underline and `§m` strikethrough quads inside the single `ascii.png` sign
/// text batch. Samples row 0 (128×128 vanilla) / row 1 (256×256 resource packs such as Bombies
/// 180k), both pure opaque `(255, 255, 255, 255)`.
pub(super) const SIGN_SOLID_BAR_UV: [f32; 2] = [11.5 / 16.0, 13.093_75 / 16.0];

struct SignFontMetricsStore {
    ascii_loaded: AtomicBool,
    ascii_bits: [AtomicU32; 256],
    obfuscation_tick: AtomicU32,
}

impl SignFontMetricsStore {
    const fn new() -> Self {
        const ZERO: AtomicU32 = AtomicU32::new(0);
        Self {
            ascii_loaded: AtomicBool::new(false),
            ascii_bits: [ZERO; 256],
            obfuscation_tick: AtomicU32::new(0),
        }
    }

    fn set_ascii(&self, widths: &[f32; 256]) {
        for (dst, &w) in self.ascii_bits.iter().zip(widths.iter()) {
            let sanitized = if w.is_finite() && w > 0.0 { w } else { 0.0 };
            dst.store(sanitized.to_bits(), Ordering::Relaxed);
        }
        self.ascii_loaded.store(true, Ordering::Release);
    }

    #[cfg(test)]
    fn clear_ascii(&self) {
        self.ascii_loaded.store(false, Ordering::Release);
    }

    #[inline]
    fn get_ascii(&self, byte: u8) -> Option<f32> {
        if self.ascii_loaded.load(Ordering::Acquire) {
            let w = f32::from_bits(self.ascii_bits[byte as usize].load(Ordering::Relaxed));
            if w.is_finite() && w > 0.0 {
                return Some(w);
            }
        }
        None
    }

    #[inline]
    fn set_obfuscation_tick(&self, tick: u32) {
        self.obfuscation_tick.store(tick, Ordering::Relaxed);
    }

    #[inline]
    fn obfuscation_tick(&self) -> u32 {
        self.obfuscation_tick.load(Ordering::Relaxed)
    }
}

#[cfg(not(test))]
static GLOBAL_SIGN_FONT_STORE: SignFontMetricsStore = SignFontMetricsStore::new();

#[cfg(test)]
thread_local! {
    static TEST_SIGN_FONT_STORE: Box<SignFontMetricsStore> = Box::new(SignFontMetricsStore::new());
}

#[inline]
fn with_sign_font_store<R>(f: impl FnOnce(&SignFontMetricsStore) -> R) -> R {
    #[cfg(not(test))]
    {
        f(&GLOBAL_SIGN_FONT_STORE)
    }
    #[cfg(test)]
    {
        TEST_SIGN_FONT_STORE.with(|store| f(store))
    }
}

/// Installs live per-character advance widths scanned from the active `textures/font/ascii.png`
/// (`FontRenderer.readFontTexture`, `FontRenderer.java:88-135`), enabling 3D world signs to
/// automatically match custom resource-pack fonts (such as `256×256` `Bombies 180k`) with zero
/// caller signature changes.
pub fn set_sign_ascii_glyph_advances(widths: &[f32; 256]) {
    with_sign_font_store(|store| store.set_ascii(widths));
}

/// Resets live 3D sign `ascii.png` advance widths back to built-in vanilla 1.8.9 defaults.
#[cfg(test)]
pub(crate) fn clear_sign_ascii_glyph_advances() {
    with_sign_font_store(SignFontMetricsStore::clear_ascii);
}

/// Sets the animated tick/frame salt used to scramble `§k` obfuscated text on 3D world signs.
#[inline]
pub fn set_sign_obfuscation_tick(tick: u32) {
    with_sign_font_store(|store| store.set_obfuscation_tick(tick));
}

/// Returns the current animated tick/frame salt used to scramble `§k` obfuscated text on 3D signs.
#[inline]
pub fn sign_obfuscation_tick() -> u32 {
    with_sign_font_store(SignFontMetricsStore::obfuscation_tick)
}

/// Maps a Rust `char` to its exact vanilla 1.8.9 `ascii.png` 256-entry CP437 grid index
/// (`FontRenderer.java:303`), returning `None` if the character is not in CP437.
#[inline]
pub fn cp437_char_to_index(ch: char) -> Option<u8> {
    let code = ch as u32;
    if (0x20..=0x7E).contains(&code) {
        return Some(code as u8);
    }
    if ch == '\0' {
        return None;
    }
    for (idx, &mapped) in SIGN_CP437_TABLE[..=0x18].iter().enumerate() {
        if mapped == ch {
            return Some(idx as u8);
        }
    }
    for (offset, &mapped) in SIGN_CP437_TABLE[0x80..=0xFE].iter().enumerate() {
        if mapped == ch {
            return Some((0x80 + offset) as u8);
        }
    }
    None
}

/// Returns the vanilla Minecraft 1.8.9 `FontRenderer` default horizontal advance width in pixels
/// for any `ascii.png` CP437 byte (`0..=255`).
#[inline]
fn ascii_char_advance_px(ch: u8) -> f32 {
    if ch == b' ' {
        return 4.0;
    }
    VANILLA_SIGN_ASCII_ADVANCES[ch as usize] as f32
}

/// Returns the active horizontal advance width (in font pixels) for any `ascii.png` CP437 byte
/// (`0..=255`), reading live widths installed via [`set_sign_ascii_glyph_advances`] when present
/// and falling back to vanilla 1.8.9 [`VANILLA_SIGN_ASCII_ADVANCES`].
#[cfg(test)]
#[inline]
pub(crate) fn sign_ascii_glyph_advance(byte: u8) -> f32 {
    resolve_sign_glyph_advance(byte, None)
}

#[inline]
fn resolve_sign_glyph_advance(byte: u8, explicit_advances: Option<&[f32; 256]>) -> f32 {
    if byte == b' ' {
        return 4.0;
    }
    if let Some(table) = explicit_advances {
        let w = table[byte as usize];
        if w.is_finite() && w > 0.0 {
            return w;
        }
    } else if let Some(live) = with_sign_font_store(|store| store.get_ascii(byte)) {
        return live;
    }
    ascii_char_advance_px(byte)
}

/// Deterministically scrambles a CP437 glyph for `§k` obfuscated text while preserving its exact
/// live pixel advance width (`FontRenderer.java:305-319`).
fn obfuscate_sign_byte(
    byte: u8,
    line_idx: u32,
    char_idx: u32,
    salt: u32,
    explicit_advances: Option<&[f32; 256]>,
) -> u8 {
    if byte == b' ' {
        return b' ';
    }
    let target_tenths = (resolve_sign_glyph_advance(byte, explicit_advances) * 10.0).round() as u32;
    let mut matching = [0u8; 256];
    let mut count = 0usize;

    for candidate in 33u8..=126u8 {
        if (resolve_sign_glyph_advance(candidate, explicit_advances) * 10.0).round() as u32
            == target_tenths
        {
            matching[count] = candidate;
            count += 1;
        }
    }
    if count == 0 {
        for candidate in (0u8..=24u8).chain(128u8..=254u8) {
            if (resolve_sign_glyph_advance(candidate, explicit_advances) * 10.0).round() as u32
                == target_tenths
            {
                matching[count] = candidate;
                count += 1;
            }
        }
    }
    if count == 0 {
        return byte;
    }

    let mut hash = salt
        .wrapping_mul(2_654_435_761)
        .wrapping_add(line_idx.wrapping_mul(1_597_334_677))
        .wrapping_add(char_idx.wrapping_mul(2_246_822_519))
        .wrapping_add((byte as u32).wrapping_mul(326_648_991));
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7FEB_352D);
    hash ^= hash >> 15;
    matching[(hash as usize) % count]
}

/// Vanilla Minecraft 1.8.9 `§0..§f` formatting code RGB palette.
#[inline]
fn mc_format_color_rgb(code: u8) -> Option<[f32; 3]> {
    let hex: u32 = match code.to_ascii_lowercase() {
        b'0' => 0x000000,
        b'1' => 0x0000AA,
        b'2' => 0x00AA00,
        b'3' => 0x00AAAA,
        b'4' => 0xAA0000,
        b'5' => 0xAA00AA,
        b'6' => 0xFFAA00,
        b'7' => 0xAAAAAA,
        b'8' => 0x555555,
        b'9' => 0x5555FF,
        b'a' => 0x55FF55,
        b'b' => 0x55FFFF,
        b'c' => 0xFF5555,
        b'd' => 0xFF55FF,
        b'e' => 0xFFFF55,
        b'f' => 0xFFFFFF,
        _ => return None,
    };
    Some([
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
    ])
}

/// Active vanilla 1.8.9 `FontRenderer.java:260-382` formatting state for 3D sign text.
#[derive(Clone, Copy, Debug)]
struct SignTextStyle {
    color: [f32; 4],
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    obfuscated: bool,
}

impl Default for SignTextStyle {
    #[inline]
    fn default() -> Self {
        Self {
            color: SIGN_TEXT_COLOR,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            obfuscated: false,
        }
    }
}

impl SignTextStyle {
    /// Applies a single vanilla `§` formatting code (`0..=f`, `k`, `l`, `m`, `n`, `o`, `r`).
    ///
    /// Matches vanilla 1.8.9 `FontRenderer.java:267-300`: color codes (`§0..§f`) and `§r` reset all
    /// style flags (`bold`, `italic`, `underline`, `strikethrough`, `obfuscated`).
    #[inline]
    fn apply_code(&mut self, code_ch: char) {
        if !code_ch.is_ascii() {
            return;
        }
        let lower = (code_ch as u8).to_ascii_lowercase();
        if let Some(rgb) = mc_format_color_rgb(lower) {
            self.color = [rgb[0], rgb[1], rgb[2], 1.0];
            self.bold = false;
            self.italic = false;
            self.underline = false;
            self.strikethrough = false;
            self.obfuscated = false;
        } else {
            match lower {
                b'k' => self.obfuscated = true,
                b'l' => self.bold = true,
                b'm' => self.strikethrough = true,
                b'n' => self.underline = true,
                b'o' => self.italic = true,
                b'r' => *self = Self::default(),
                _ => {}
            }
        }
    }
}

#[derive(Clone, Copy)]
struct SignGlyph {
    byte: u8,
    total_adv: f32,
    style: SignTextStyle,
}

/// Builds and appends 3D world sign text quads on the front face of a standing or wall sign
/// (`net.minecraft.client.renderer.tileentity.TileEntitySignRenderer` & `FontRenderer`),
/// using an optional explicit 256-entry `ascii.png` character advance table.
///
/// When `advances` is `None`, reads live scanned widths installed via
/// [`set_sign_ascii_glyph_advances`] (supporting custom resource packs such as `256×256`
/// `Bombies 180k`), falling back to built-in vanilla 1.8.9 [`VANILLA_SIGN_ASCII_ADVANCES`].
///
/// - Uses the exact `TileEntitySignRenderer` transform matching `tile_entities::build_sign_mesh`:
///   - Base: `T(block_pos + [0.5, 0.75 * 2/3, 0.5]) * Ry(-yaw_deg)`
///   - Wall sign (`!is_standing`): `* T(0.0, -0.3125, -0.4375)`
///   - Text plane: `* T(0.0, 0.5 * 2/3, 0.07 * 2/3) * S(0.010416667, -0.010416667, 0.010416667)`,
///     placing the text `+0.005` blocks strictly in front of the signboard's front face (`z = 1/24`)
///     for zero Z-fighting.
/// - Centers each of the 4 lines horizontally (`y = line * 10 - 20`, 10 px line spacing, clipped at
///   90 px width) using full 256-entry CP437 [`SIGN_CP437_TABLE`] `ascii.png` 16×16 glyph UVs.
/// - Defaults to dark charcoal [`SIGN_TEXT_COLOR`] (`[0.0, 0.0, 0.0, 1.0]`) and honors full vanilla
///   1.8.9 `§` formatting codes (`§0..§f` colors, `§l` bold `+1px` duplicate & `+1px` advance,
///   `§o` italic `±1px` top/bottom skew, `§n` underline, `§m` strikethrough, `§k` same-width
///   obfuscated, `§r` reset).
pub fn build_sign_text_mesh_with_widths(
    block_pos: [f32; 3],
    is_standing: bool,
    yaw_deg: f32,
    lines: &[String; 4],
    advances: Option<&[f32; 256]>,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut base = Mat4::from_translation(Vec3::new(
        block_pos[0] + 0.5,
        block_pos[1] + 0.75 * SIGN_RENDER_SCALE,
        block_pos[2] + 0.5,
    )) * crate::box_mesh::fast_rot_y((-yaw_deg).to_radians());

    if !is_standing {
        base *= Mat4::from_translation(Vec3::new(0.0, -0.3125, -0.4375));
    }

    // TileEntitySignRenderer.java lines 66-68:
    // z = 0.07 * (2/3) = 0.0466667 sits cleanly +0.005 blocks in front of the signboard front face (0.0416667).
    let text_mat = base
        * Mat4::from_translation(Vec3::new(
            0.0,
            0.5 * SIGN_RENDER_SCALE,
            0.07 * SIGN_RENDER_SCALE,
        ))
        * Mat4::from_scale(Vec3::new(SIGN_TEXT_SCALE, -SIGN_TEXT_SCALE, SIGN_TEXT_SCALE));

    let obf_tick = sign_obfuscation_tick();

    for (line_idx, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }

        // First pass: parse visible CP437 glyphs and § formatting codes, clipping at 90 px width.
        let mut glyphs: Vec<SignGlyph> = Vec::with_capacity(line.len());
        let mut total_width = 0.0_f32;
        let mut style = SignTextStyle::default();
        let mut chars = line.chars().peekable();
        let mut char_idx = 0u32;

        while let Some(ch) = chars.next() {
            if ch == '\u{00A7}' {
                if let Some(code_ch) = chars.next() {
                    style.apply_code(code_ch);
                }
                continue;
            }

            let raw_byte = if let Some(cp437) = cp437_char_to_index(ch) {
                cp437
            } else if (ch as u32) > 0xFFFF
                || ch.is_control()
                || matches!(ch as u32, 0x200B..=0x200F | 0xFE00..=0xFE0F | 0xFEFF)
            {
                continue;
            } else {
                b'?'
            };

            let base_adv = resolve_sign_glyph_advance(raw_byte, advances);
            let total_adv = base_adv + if style.bold { 1.0 } else { 0.0 };
            if total_width + total_adv > SIGN_TEXT_MAX_WIDTH_PX {
                break;
            }

            let display_byte = if style.obfuscated && raw_byte != b' ' {
                obfuscate_sign_byte(raw_byte, line_idx as u32, char_idx, obf_tick, advances)
            } else {
                raw_byte
            };

            glyphs.push(SignGlyph {
                byte: display_byte,
                total_adv,
                style,
            });
            total_width += total_adv;
            char_idx = char_idx.wrapping_add(1);
        }

        if glyphs.is_empty() {
            continue;
        }

        // Exact TileEntitySignRenderer line centering: x0 = -width/2, y0 = line*10 - 20.
        let mut cursor_x = -total_width * 0.5;
        let line_y = (line_idx as f32) * SIGN_TEXT_LINE_SPACING_PX - 20.0;

        for glyph in glyphs {
            if glyph.byte != b' ' {
                let col = (glyph.byte % 16) as f32;
                let row = (glyph.byte / 16) as f32;
                let u0 = col / 16.0;
                let v0 = row / 16.0;
                let u1 = (col + 1.0) / 16.0;
                let v1 = (row + 1.0) / 16.0;

                // Vanilla FontRenderer.java:163-175: italic shifts top vertices +1px, bottom -1px.
                let skew = if glyph.style.italic { 1.0_f32 } else { 0.0_f32 };
                let y0 = line_y;
                let y1 = line_y + 8.0;

                let passes = if glyph.style.bold { 2 } else { 1 };
                for pass in 0..passes {
                    let x_off = pass as f32;
                    let x0 = cursor_x + x_off;
                    let x1 = x0 + 8.0;

                    // TL -> BL -> BR -> TR gives outward +Z normal after text_mat's -Y flip.
                    append_quad(
                        text_mat,
                        Vec3::new(x0 + skew, y0, 0.0),
                        Vec3::new(x0 - skew, y1, 0.0),
                        Vec3::new(x1 - skew, y1, 0.0),
                        Vec3::new(x1 + skew, y0, 0.0),
                        [u0, v0],
                        [u0, v1],
                        [u1, v1],
                        [u1, v0],
                        glyph.style.color,
                        vertices,
                        indices,
                    );
                }
            }

            // Vanilla FontRenderer.java:360-367: strikethrough bar at [posY + 3, posY + 4].
            if glyph.style.strikethrough && glyph.total_adv > 0.0 {
                let sx0 = cursor_x;
                let sx1 = cursor_x + glyph.total_adv;
                let sy0 = line_y + 3.0;
                let sy1 = line_y + 4.0;
                append_quad(
                    text_mat,
                    Vec3::new(sx0, sy0, 0.0),
                    Vec3::new(sx0, sy1, 0.0),
                    Vec3::new(sx1, sy1, 0.0),
                    Vec3::new(sx1, sy0, 0.0),
                    SIGN_SOLID_BAR_UV,
                    SIGN_SOLID_BAR_UV,
                    SIGN_SOLID_BAR_UV,
                    SIGN_SOLID_BAR_UV,
                    glyph.style.color,
                    vertices,
                    indices,
                );
            }

            // Vanilla FontRenderer.java:369-377: underline bar at [posY + 8, posY + 9],
            // starting at posX - 1 to join seamlessly across consecutive characters.
            if glyph.style.underline && glyph.total_adv > 0.0 {
                let ux0 = cursor_x - 1.0;
                let ux1 = cursor_x + glyph.total_adv;
                let uy0 = line_y + 8.0;
                let uy1 = line_y + 9.0;
                append_quad(
                    text_mat,
                    Vec3::new(ux0, uy0, 0.0),
                    Vec3::new(ux0, uy1, 0.0),
                    Vec3::new(ux1, uy1, 0.0),
                    Vec3::new(ux1, uy0, 0.0),
                    SIGN_SOLID_BAR_UV,
                    SIGN_SOLID_BAR_UV,
                    SIGN_SOLID_BAR_UV,
                    SIGN_SOLID_BAR_UV,
                    glyph.style.color,
                    vertices,
                    indices,
                );
            }

            cursor_x += glyph.total_adv;
        }
    }
}

/// Builds and appends 3D world sign text quads on the front face of a standing or wall sign
/// (`net.minecraft.client.renderer.tileentity.TileEntitySignRenderer`).
///
/// Automatically reads live scanned `ascii.png` widths installed via
/// [`set_sign_ascii_glyph_advances`] (defaulting to vanilla 1.8.9 [`VANILLA_SIGN_ASCII_ADVANCES`]).
/// See [`build_sign_text_mesh_with_widths`] for full transform, CP437, and `§` formatting details.
pub fn build_sign_text_mesh(
    block_pos: [f32; 3],
    is_standing: bool,
    yaw_deg: f32,
    lines: &[String; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_sign_text_mesh_with_widths(block_pos, is_standing, yaw_deg, lines, None, vertices, indices);
}
