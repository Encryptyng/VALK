//! Manrope and Lucide share one pinned, linearly sampled overlay texture.
//! Overlay labels use pixel-sized masks. The last four rows contain the icon pyramid.

mod symbol;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, VariableFont};
use std::collections::HashMap;
pub(crate) use symbol::Symbol;

use crate::quad::UiDrawList;

/// Pinned `ScreenTexture::DynamicUiIcon` sentinel key (`"HIL_FONT"`) sampled with
/// `LinearClamp` in both `wgpu` and `VkFast` so scaled UI text stays razor-smooth.
pub const PINNED_MODERN_FONT_ATLAS_KEY: u64 = 0x4849_4C5F_464F_4E54;

const ATLAS_DIM: u32 = 2048;
const RASTER_PX: f32 = 32.0;
const TILE: u32 = 64;
const SYMBOL_Y: u32 = ATLAS_DIM - 2 * TILE;
const TEXT_BOTTOM: u32 = SYMBOL_Y - 2 * TILE;
const ICON_SIZES: [u32; 7] = [12, 14, 16, 18, 20, 22, 24];
const MASKS: &[u8] = include_bytes!("../assets/lucide.a8");
const MARK_WIDTH: u32 = TILE * 5;
const MARK: &[u8; (MARK_WIDTH * TILE) as usize] = include_bytes!("../assets/valk-wordmark.a8");
pub(crate) fn wordmark_uv() -> [f32; 4] {
    [ATLAS_DIM - MARK_WIDTH, ATLAS_DIM - TILE, ATLAS_DIM, ATLAS_DIM].map(|v| v as f32 / ATLAS_DIM as f32)
}
const _: () = assert!(MASKS.len() + MARK.len() <= ((ATLAS_DIM - SYMBOL_Y) * ATLAS_DIM) as usize);

fn tile_origin(n: u32) -> (u32, u32) {
    let columns = ATLAS_DIM / TILE;
    (n % columns * TILE, SYMBOL_Y + n / columns * TILE)
}

impl Symbol {
    pub(crate) fn mask(self) -> &'static [u8] {
        let start = self as usize * (TILE * TILE) as usize;
        &MASKS[start..start + (TILE * TILE) as usize]
    }

    pub(crate) fn at_size(self, size: f32) -> [f32; 4] {
        let mut y = TEXT_BOTTOM;
        for side in ICON_SIZES {
            if size <= side as f32 + 1. {
                let x = self as u32 * side;
                return [x, y, x + side, y + side].map(|n| n as f32 / ATLAS_DIM as f32);
            }
            y += side;
        }
        self.uv()
    }

    pub(crate) fn uv(self) -> [f32; 4] {
        let (x, y) = tile_origin(self as u32);
        [x, y, x + TILE, y + TILE].map(|v| v as f32 / ATLAS_DIM as f32)
    }
}

fn install_symbols(rgba: &mut [u8]) {
    let mut blit = |x: u32, y: u32, width: u32, mask: &[u8]| {
        for (row, line) in mask.chunks_exact(width as usize).enumerate() {
            let start = 4 * ((y as usize + row) * ATLAS_DIM as usize + x as usize);
            for (pixel, &alpha) in rgba[start..].chunks_exact_mut(4).zip(line) {
                pixel.copy_from_slice(&[255, 255, 255, alpha]);
            }
        }
    };
    for (n, mask) in MASKS.chunks_exact((TILE * TILE) as usize).enumerate() {
        let (x, y) = tile_origin(n as u32);
        blit(x, y, TILE, mask);
    }
    blit(ATLAS_DIM - MARK_WIDTH, ATLAS_DIM - TILE, MARK_WIDTH, MARK);
    // Area-filter thin strokes once. Sampling the 64 px source directly can
    // skip a stroke entirely when a toolbar icon is only 12 pixels wide.
    let mut y = TEXT_BOTTOM;
    for side in ICON_SIZES {
        let mut small = vec![0; (side * side) as usize];
        for (n, mask) in MASKS.chunks_exact((TILE * TILE) as usize).enumerate() {
            for (p, dest) in small.iter_mut().enumerate() {
                let ox = (p as u32 % side) * TILE;
                let oy = (p as u32 / side) * TILE;
                let mut sum = 0u32;
                for sy in oy / side..(oy + TILE).div_ceil(side) {
                    let wy = ((sy + 1) * side).min(oy + TILE) - (sy * side).max(oy);
                    for sx in ox / side..(ox + TILE).div_ceil(side) {
                        let wx = ((sx + 1) * side).min(ox + TILE) - (sx * side).max(ox);
                        sum += mask[(sy * TILE + sx) as usize] as u32 * wx * wy;
                    }
                }
                *dest = (sum as f32 / (TILE * TILE) as f32 * 1.12).round() as u8;
            }
            blit(n as u32 * side, y, side, &small);
        }
        y += side;
    }
}

const GLYPH_PAD: u32 = 1;
// Manrope's cap height and full line height in font units.
const CAP_RATIO: f32 = 1440. / 2732.;
const SIZES: &[u32] = &[
    10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 32, 34, 36, 38, 40, 44, 48, 54,
];

/// Extra Unicode symbols included alongside printable ASCII `32..=126`.
const EXTRA_SYMBOLS: &[char] = &['×', '·', '…', '—', '•', '°'];

#[derive(Clone, Copy, Debug)]
struct GlyphInfo {
    uv: [f32; 4],
    offset_x: f32,
    offset_y: f32,
    width: f32,
    height: f32,
    advance: f32,
}

/// Printable ASCII is packed first, in code point order. Keep the remaining
/// glyphs keyed by character so new scripts do not need a sparse Unicode table.
#[derive(Clone, Debug)]
struct GlyphFace {
    ascii: Box<[GlyphInfo]>,
    extra: HashMap<char, GlyphInfo>,
}

impl GlyphFace {
    #[inline]
    fn get(&self, ch: char) -> Option<&GlyphInfo> {
        if ch.is_ascii() {
            self.ascii.get((ch as usize).wrapping_sub(32))
        } else {
            self.extra.get(&ch)
        }
    }

    #[inline]
    fn glyph(&self, ch: char) -> &GlyphInfo {
        self.get(ch).unwrap_or_else(|| &self.ascii[b'?' as usize - 32])
    }
}

#[derive(Clone, Debug)]
struct LabelSize {
    px: f32,
    cap: f32,
    faces: [GlyphFace; 2],
    half_pixel: Option<[GlyphFace; 2]>,
}

/// Pre-rasterized smooth sans-serif font atlas holding both Regular and Bold/Semibold faces.
#[derive(Clone, Debug)]
pub struct ModernFontAtlas {
    width: u32,
    height: u32,
    rgba: std::sync::Arc<[u8]>,
    labels: std::sync::Arc<[LabelSize]>,
    regular: GlyphFace,
    bold: GlyphFace,
    ascent: f32,
    line_height: f32,
}

impl ModernFontAtlas {
    /// Use the same weights on every platform, including machines without desktop fonts.
    pub fn try_load_bundled() -> Option<Self> {
        let face = |weight| {
            let mut font = FontRef::try_from_slice(include_bytes!("../assets/Manrope.ttf")).ok()?;
            font.set_variation(b"wght", weight).then_some(font)
        };
        static CACHE: std::sync::OnceLock<Option<ModernFontAtlas>> = std::sync::OnceLock::new();
        CACHE.get_or_init(|| Some(Self::from_fonts(&face(530.)?, &face(710.)?))).clone()
    }

    fn from_fonts(reg_font: &FontRef<'_>, bold_font: &FontRef<'_>) -> Self {
        let scale = PxScale::from(RASTER_PX);
        let scaled_reg = reg_font.as_scaled(scale);
        let ascent = scaled_reg.ascent();
        let line_height = (scaled_reg.height()).max(RASTER_PX);

        let mut rgba = vec![0u8; (ATLAS_DIM * ATLAS_DIM * 4) as usize];
        let mut cursor_x = GLYPH_PAD;
        let mut cursor_y = GLYPH_PAD;
        let mut row_h = 0u32;

        let mut chars: Vec<char> = (32u8..=126u8).map(char::from).collect();
        chars.extend_from_slice(EXTRA_SYMBOLS);
        chars.extend('А'..='я');
        chars.extend(['Ё', 'ё']);

        let mut pack_face = |font: &FontRef, scale: PxScale, phase: f32, baseline: f32| -> GlyphFace {
            let mut map = HashMap::with_capacity(chars.len());
            let scaled = font.as_scaled(scale);
            for &ch in &chars {
                let gid = font.glyph_id(ch);
                let advance = scaled.h_advance(gid);
                let glyph = gid.with_scale_and_position(scale, ab_glyph::point(phase, baseline));
                if let Some(outlined) = font.outline_glyph(glyph) {
                    let bounds = outlined.px_bounds();
                    let gw = (bounds.width().ceil() as u32).max(1);
                    let gh = (bounds.height().ceil() as u32).max(1);
                    if cursor_x + gw + GLYPH_PAD > ATLAS_DIM {
                        cursor_x = GLYPH_PAD;
                        cursor_y += row_h + GLYPH_PAD;
                        row_h = 0;
                    }
                    assert!(cursor_y + gh + GLYPH_PAD <= TEXT_BOTTOM, "Manrope atlas overflow at {scale:?}");
                    let dst_x = cursor_x;
                    let dst_y = cursor_y;
                    outlined.draw(|gx, gy, cov| {
                        let px = dst_x + gx;
                        let py = dst_y + gy;
                        if px < ATLAS_DIM && py < ATLAS_DIM {
                            let idx = ((py * ATLAS_DIM + px) * 4) as usize;
                            // Slight gamma lift keeps crisp white-on-dark readability.
                            let a = (cov.clamp(0.0, 1.0).powf(0.88) * 255.0).round() as u8;
                            rgba[idx] = 255;
                            rgba[idx + 1] = 255;
                            rgba[idx + 2] = 255;
                            rgba[idx + 3] = a;
                        }
                    });
                    let inv = 1.0 / (ATLAS_DIM as f32);
                    let uv = [
                        (dst_x as f32) * inv,
                        (dst_y as f32) * inv,
                        ((dst_x + gw) as f32) * inv,
                        ((dst_y + gh) as f32) * inv,
                    ];
                    map.insert(
                        ch,
                        GlyphInfo {
                            uv,
                            offset_x: bounds.min.x,
                            offset_y: bounds.min.y,
                            width: gw as f32,
                            height: gh as f32,
                            advance,
                        },
                    );
                    cursor_x += gw + GLYPH_PAD;
                    row_h = row_h.max(gh);
                } else {
                    map.insert(
                        ch,
                        GlyphInfo { uv: [0.0; 4], offset_x: 0.0, offset_y: 0.0, width: 0.0, height: 0.0, advance },
                    );
                }
            }
            let ascii = (32u8..=126).map(|c| map.remove(&char::from(c)).unwrap()).collect();
            GlyphFace { ascii, extra: map }
        };

        let regular = pack_face(reg_font, scale, 0., ascent);
        let bold = pack_face(bold_font, scale, 0., ascent);
        let labels = SIZES
            .iter()
            .map(|&px| {
                let px = px as f32;
                let cap = (px * CAP_RATIO).round();
                // Fit the cap line and baseline independently of the horizontal advance.
                let scale = PxScale { x: px, y: cap / CAP_RATIO };
                let mut pair = |phase| [pack_face(reg_font, scale, phase, 0.), pack_face(bold_font, scale, phase, 0.)];
                LabelSize { px, cap, faces: pair(0.), half_pixel: (px <= 20.).then(|| pair(0.5)) }
            })
            .collect::<Vec<_>>();
        install_symbols(&mut rgba);

        Self {
            width: ATLAS_DIM,
            height: ATLAS_DIM,
            rgba: rgba.into(),
            labels: labels.into(),
            regular,
            bold,
            ascent,
            line_height,
        }
    }

    #[inline]
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn supports(&self, text: &str) -> bool {
        text.chars().all(|ch| self.regular.get(ch).is_some())
    }

    #[inline]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    #[inline]
    pub fn ascent_px(&self, px_size: f32) -> f32 {
        self.ascent * (px_size / RASTER_PX)
    }

    #[inline]
    pub fn line_height_px(&self, px_size: f32) -> f32 {
        self.line_height * (px_size / RASTER_PX)
    }

    /// Measures horizontal advance width of `text` at `px_size` pixels.
    pub fn measure_text(&self, px_size: f32, bold: bool, text: &str) -> f32 {
        let map = if bold { &self.bold } else { &self.regular };
        let s = px_size / RASTER_PX;
        let mut w = 0.0f32;
        for ch in text.chars() {
            w += map.glyph(ch).advance * s;
        }
        w
    }

    /// Keep a fractional pen for spacing but sample each mask on whole device pixels.
    /// The baseline is shared by capitals, numbers and lowercase text in the same row.
    #[allow(clippy::too_many_arguments)]
    pub fn push_label(
        &self,
        draw: &mut UiDrawList,
        x: f32,
        center: f32,
        px: f32,
        bold: bool,
        text: &str,
        color: [f32; 4],
    ) -> f32 {
        if !px.is_finite() || px <= 0. {
            return 0.;
        }
        let i = self.labels.partition_point(|tier| tier.px < px).min(self.labels.len() - 1);
        let prev = i.saturating_sub(1);
        let tier = &self.labels[if px - self.labels[prev].px < self.labels[i].px - px { prev } else { i }];
        let unit = px / tier.px;
        // Outside the native range, scale the closest available face.
        let scale = if (9.5..=57.).contains(&px) { 1. } else { unit };
        let baseline = (center + tier.cap * scale * 0.5).round();
        let mut advance = 0.;
        for ch in text.chars() {
            let pen = x + advance;
            let half = tier.half_pixel.is_some() && (0.25..0.75).contains(&pen.rem_euclid(1.));
            let (face, origin) = match &tier.half_pixel {
                Some(alt) if half => (&alt[bold as usize], pen.floor()),
                _ => (&tier.faces[bold as usize], pen.round()),
            };
            let g = face.glyph(ch);
            if g.width > 0. {
                draw.push_textured_rect(
                    (origin + g.offset_x * scale).round(),
                    (baseline + g.offset_y * scale).round(),
                    (g.width * scale).round().max(1.),
                    (g.height * scale).round().max(1.),
                    g.uv,
                    color,
                );
            }
            advance += g.advance * unit;
        }
        advance
    }

    /// Emits smooth anti-aliased sans-serif glyph quads into `draw` (bound to
    /// `ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY)`).
    ///
    /// `y` is the top of the line box. Returns total horizontal advance width in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn push_text(
        &self,
        draw: &mut UiDrawList,
        x: f32,
        y: f32,
        px_size: f32,
        bold: bool,
        text: &str,
        color: [f32; 4],
        shadow: bool,
    ) -> f32 {
        let map = if bold { &self.bold } else { &self.regular };
        let s = px_size / RASTER_PX;
        let mut pen_x = x;
        let shadow_col = [0.0, 0.0, 0.0, (color[3] * 0.65).clamp(0.0, 1.0)];
        let sh_off = (px_size * 0.075).clamp(1.0, 2.0);
        for ch in text.chars() {
            let info = map.glyph(ch);
            if info.width > 0.0 && info.height > 0.0 {
                let gx = pen_x + info.offset_x * s;
                let gy = y + info.offset_y * s;
                let gw = info.width * s;
                let gh = info.height * s;
                if shadow {
                    draw.push_textured_rect(gx + sh_off, gy + sh_off, gw, gh, info.uv, shadow_col);
                }
                draw.push_textured_rect(gx, gy, gw, gh, info.uv, color);
            }
            pen_x += info.advance * s;
        }
        pen_x - x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_faces_and_icon_masks_share_the_atlas_without_overlap() {
        let atlas = ModernFontAtlas::try_load_bundled().unwrap();
        for face in [&atlas.regular, &atlas.bold] {
            for ch in ('!'..='~').chain('А'..='я').chain(['Ё', 'ё']) {
                let info = face.get(ch).unwrap();
                assert!(info.advance > 0. && info.height > 0., "Missing {ch}");
                assert!(info.uv[3] * ATLAS_DIM as f32 <= SYMBOL_Y as f32);
            }
        }
        let tile_size = (TILE * TILE) as usize;
        assert_eq!(MASKS.len(), (Symbol::Enabled as usize + 1) * tile_size);
        for (i, tile) in MASKS.chunks_exact(tile_size).enumerate() {
            assert!(tile.iter().any(|&a| a > 0));
            let (x, y) = tile_origin(i as u32);
            for (row, line) in tile.chunks_exact(TILE as usize).enumerate() {
                let start = ((y as usize + row) * ATLAS_DIM as usize + x as usize) * 4;
                let pixels = &atlas.rgba()[start..start + TILE as usize * 4];
                assert!(pixels.chunks_exact(4).zip(line).all(|(p, &a)| p[3] == a));
            }
        }
    }

    #[test]
    fn label_masks_fit_the_atlas_and_match_advances_at_fractional_positions() {
        let atlas = ModernFontAtlas::try_load_bundled().unwrap();
        for tier in atlas.labels.iter() {
            for pair in std::iter::once(&tier.faces).chain(tier.half_pixel.iter()) {
                for face in pair {
                    for ch in (' '..='~').chain(face.extra.keys().copied()) {
                        let g = face.get(ch).unwrap();
                        if ch == ' ' {
                            continue;
                        }
                        assert!(g.width > 0. && g.height > 0., "Missing {ch} at {}", tier.px);
                        assert!(g.uv[3] * ATLAS_DIM as f32 <= TEXT_BOTTOM as f32);
                    }
                }
            }
        }
        let text = "Controls 85% ? ????? 123";
        for px in [9.25, 12., 13.4, 17.85, 24.7, 31.6, 43., 54., 69.] {
            for bold in [false, true] {
                let mut draw = UiDrawList::new();
                let advance = atlas.push_label(&mut draw, 17.31, 51.62, px, bold, text, [1.; 4]);
                assert!((advance - atlas.measure_text(px, bold, text)).abs() < 0.01);
                for q in draw.vertices.chunks_exact(4) {
                    assert!(q.iter().all(|v| v.pos.iter().all(|p| p.fract() == 0.)));
                    if (10.0..=54.0).contains(&px) {
                        for i in 0..2 {
                            let texels = (q[2].uv[i] - q[0].uv[i]) * ATLAS_DIM as f32;
                            assert_eq!(q[2].pos[i] - q[0].pos[i], texels, "resampling at {px}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn small_icon_masks_and_wordmark_have_separate_storage() {
        let total: u32 = ICON_SIZES.iter().sum();
        assert!(TEXT_BOTTOM + total <= SYMBOL_Y);
        let count = Symbol::Enabled as u32 + 1;
        assert!(count * ICON_SIZES.last().unwrap() <= ATLAS_DIM);
        let (x, y) = tile_origin(count - 1);
        assert!(y < ATLAS_DIM - TILE || x + TILE <= ATLAS_DIM - MARK_WIDTH);
    }
}
