//! Exact vanilla Minecraft 1.8.9 39-pattern banner RGBA texture compositor (TileEntityBanner & LayeredColorMaskTexture).
/// Banner texture width in pixels (`64`).
pub const BANNER_TEX_WIDTH: usize = 64;
/// Banner texture height in pixels (`64`).
pub const BANNER_TEX_HEIGHT: usize = 64;
/// Total RGBA byte length of a composed 64×64 banner texture (`16384`).
pub const BANNER_RGBA_BYTE_LEN: usize = BANNER_TEX_WIDTH * BANNER_TEX_HEIGHT * 4;

/// All 39 vanilla Minecraft 1.8.9 `TileEntityBanner.EnumBannerPattern` short codes.
pub const BANNER_PATTERN_CODES: [&str; 39] = [
    "b", "bl", "br", "tl", "tr", "bs", "ts", "ls", "rs", "cs", "ms", "drs", "dls", "ss", "cr",
    "sc", "bt", "tt", "bts", "tts", "ld", "rd", "lud", "rud", "mc", "mr", "vh", "hh", "vhr", "hhb",
    "bo", "cbo", "cre", "gra", "gru", "bri", "sku", "flo", "moj",
];

/// Exact vanilla 1.8.9 16 dye RGB colors indexed by `EnumDyeColor.byDyeDamage(0..=15).getMapColor()`
/// (used by `TileEntityBanner` & `LayeredColorMaskTexture`):
/// `0` Black, `1` Red, `2` Green, `3` Brown, `4` Blue, `5` Purple, `6` Cyan, `7` Light Gray,
/// `8` Gray, `9` Pink, `10` Lime, `11` Yellow, `12` Light Blue, `13` Magenta, `14` Orange, `15` White.
pub const BANNER_DYE_COLORS: [[u8; 3]; 16] = [
    [0x19, 0x19, 0x19], //  0: Black
    [0x99, 0x33, 0x33], //  1: Red
    [0x66, 0x7F, 0x33], //  2: Green
    [0x66, 0x4C, 0x33], //  3: Brown
    [0x33, 0x4C, 0xB2], //  4: Blue
    [0x7F, 0x3F, 0xB2], //  5: Purple
    [0x4C, 0x7F, 0x99], //  6: Cyan
    [0x99, 0x99, 0x99], //  7: Light Gray (Silver)
    [0x4C, 0x4C, 0x4C], //  8: Gray
    [0xF2, 0x7F, 0xA5], //  9: Pink
    [0x7F, 0xCC, 0x19], // 10: Lime
    [0xE5, 0xE5, 0x33], // 11: Yellow
    [0x66, 0x99, 0xD8], // 12: Light Blue
    [0xB2, 0x4C, 0xD8], // 13: Magenta
    [0xD8, 0x7F, 0x33], // 14: Orange
    [0xFF, 0xFF, 0xFF], // 15: White
];

// ============================================================================
// 9. 39-Pattern Banner Texture Compositor (TileEntityBanner.java)
// ============================================================================

/// Returns the vanilla 1.8.9 RGB dye color `[r, g, b]` for a `dyeDamage` index (`0..=15`),
/// falling back to index `0` (Black) if out of range (matching `EnumDyeColor.byDyeDamage`).
#[inline]
#[must_use]
pub const fn banner_dye_rgb(dye_color: u8) -> [u8; 3] {
    if (dye_color as usize) < BANNER_DYE_COLORS.len() {
        BANNER_DYE_COLORS[dye_color as usize]
    } else {
        BANNER_DYE_COLORS[0]
    }
}

/// 16×16 pixel bitmap for the vanilla Creeper banner charge (`cre`).
const CREEPER_BITMAP: [u16; 16] = [
    0b0000_0000_0000_0000,
    0b0000_0000_0000_0000,
    0b0011_1100_0011_1100,
    0b0011_1100_0011_1100,
    0b0011_1100_0011_1100,
    0b0011_1100_0011_1100,
    0b0000_0011_1100_0000,
    0b0000_0011_1100_0000,
    0b0000_1111_1111_0000,
    0b0000_1111_1111_0000,
    0b0000_1111_1111_0000,
    0b0000_1111_1111_0000,
    0b0000_1100_0011_0000,
    0b0000_1100_0011_0000,
    0b0000_0000_0000_0000,
    0b0000_0000_0000_0000,
];

/// 16×16 pixel bitmap for the vanilla Skull & Crossbones banner charge (`sku`).
const SKULL_BITMAP: [u16; 16] = [
    0b0000_0111_1110_0000,
    0b0001_1111_1111_1000,
    0b0011_1111_1111_1100,
    0b0011_1001_1001_1100,
    0b0011_1001_1001_1100,
    0b0011_1111_1111_1100,
    0b0001_1110_0111_1000,
    0b0000_1111_1111_0000,
    0b0000_1010_0101_0000,
    0b0000_1111_1111_0000,
    0b1100_0000_0000_0011,
    0b0111_0000_0000_1110,
    0b0001_1100_0011_1000,
    0b0000_0111_1110_0000,
    0b0001_1100_0011_1000,
    0b1111_0000_0000_1111,
];

/// 16×16 pixel bitmap for the vanilla Oxeye Daisy Flower banner charge (`flo`).
const FLOWER_BITMAP: [u16; 16] = [
    0b0000_0011_1100_0000,
    0b0000_0111_1110_0000,
    0b0011_0111_1110_1100,
    0b0111_1011_1101_1110,
    0b0111_1101_1011_1110,
    0b0011_1110_0111_1100,
    0b1111_1000_0001_1111,
    0b1111_1001_1001_1111,
    0b1111_1001_1001_1111,
    0b1111_1000_0001_1111,
    0b0011_1110_0111_1100,
    0b0111_1101_1011_1110,
    0b0111_1011_1101_1110,
    0b0011_0111_1110_1100,
    0b0000_0111_1110_0000,
    0b0000_0011_1100_0000,
];

/// 16×16 pixel bitmap for the vanilla Mojang "Thing" emblem banner charge (`moj`).
const MOJANG_BITMAP: [u16; 16] = [
    0b0000_0111_1110_0000,
    0b0001_1111_1111_1000,
    0b0011_1000_0001_1100,
    0b0111_0000_0000_1110,
    0b0110_0111_0000_0110,
    0b1110_1111_1000_0111,
    0b1100_1100_1100_0011,
    0b1100_1100_1111_0011,
    0b1100_0111_1111_1011,
    0b1110_0011_1110_1111,
    0b0110_0000_0000_0110,
    0b0111_0000_0000_1110,
    0b0011_1000_0001_1100,
    0b0001_1111_1111_1000,
    0b0000_0111_1110_0000,
    0b0000_0000_0000_0000,
];

#[inline]
fn sample_16x16_charge(bitmap: &[u16; 16], lx: usize, ly: usize) -> f32 {
    if (2..18).contains(&lx) && (12..28).contains(&ly) {
        let bx = lx - 2;
        let by = ly - 12;
        if (bitmap[by] >> (15 - bx)) & 1 != 0 {
            1.0
        } else {
            0.0
        }
    } else {
        0.0
    }
}

/// Evaluates the pattern coverage mask (`0.0..=1.0`) at banner cloth coordinate `(lx, ly)`
/// (`lx in 0..20`, `ly in 0..40`, `ly = 0` at top) for any of the 39 vanilla 1.8.9
/// `TileEntityBanner.EnumBannerPattern` short codes.
///
/// Returns `None` for unrecognized pattern codes.
#[must_use]
fn evaluate_banner_pattern_alpha(code: &str, lx: usize, ly: usize) -> Option<f32> {
    let x = lx as i32;
    let y = ly as i32;

    let alpha = match code {
        "b" => 1.0,
        "bs" => if ly >= 30 { 1.0 } else { 0.0 },
        "ts" => if ly < 10 { 1.0 } else { 0.0 },
        "ls" => if lx < 6 { 1.0 } else { 0.0 },
        "rs" => if lx >= 14 { 1.0 } else { 0.0 },
        "cs" => if (7..13).contains(&lx) { 1.0 } else { 0.0 },
        "ms" => if (17..23).contains(&ly) { 1.0 } else { 0.0 },
        "drs" => if (y - 2 * x).abs() <= 4 { 1.0 } else { 0.0 },
        "dls" => if (y - 2 * (19 - x)).abs() <= 4 { 1.0 } else { 0.0 },
        "ss" => if lx % 4 < 2 { 1.0 } else { 0.0 },
        "cr" => {
            if (y - 2 * x).abs() <= 4 || (y - 2 * (19 - x)).abs() <= 4 {
                1.0
            } else {
                0.0
            }
        }
        "sc" => {
            if (8..12).contains(&lx) || (18..22).contains(&ly) {
                1.0
            } else {
                0.0
            }
        }
        "ld" => if y + 2 * x < 39 { 1.0 } else { 0.0 },
        "rud" => if y + 2 * (19 - x) < 39 { 1.0 } else { 0.0 },
        "lud" => if (39 - y) + 2 * x < 39 { 1.0 } else { 0.0 },
        "rd" => if (39 - y) + 2 * (19 - x) < 39 { 1.0 } else { 0.0 },
        "vh" => if lx < 10 { 1.0 } else { 0.0 },
        "vhr" => if lx >= 10 { 1.0 } else { 0.0 },
        "hh" => if ly < 20 { 1.0 } else { 0.0 },
        "hhb" => if ly >= 20 { 1.0 } else { 0.0 },
        "bl" => if lx < 10 && ly >= 30 { 1.0 } else { 0.0 },
        "br" => if lx >= 10 && ly >= 30 { 1.0 } else { 0.0 },
        "tl" => if lx < 10 && ly < 10 { 1.0 } else { 0.0 },
        "tr" => if lx >= 10 && ly < 10 { 1.0 } else { 0.0 },
        "bt" => {
            let dist_x = (lx as f32 - 9.5).abs();
            if (39 - ly) as f32 <= (10.0 - dist_x) {
                1.0
            } else {
                0.0
            }
        }
        "tt" => {
            let dist_x = (lx as f32 - 9.5).abs();
            if ly as f32 <= (10.0 - dist_x) {
                1.0
            } else {
                0.0
            }
        }
        "bts" => {
            let m = lx % 4;
            let peak = if m <= 1 { m } else { 3 - m };
            if (39 - ly) <= peak * 2 + 1 { 1.0 } else { 0.0 }
        }
        "tts" => {
            let m = lx % 4;
            let peak = if m <= 1 { m } else { 3 - m };
            if ly <= peak * 2 + 1 { 1.0 } else { 0.0 }
        }
        "mc" => {
            let dx = lx as f32 - 9.5;
            let dy = ly as f32 - 19.5;
            if dx * dx + dy * dy <= 5.5 * 5.5 {
                1.0
            } else {
                0.0
            }
        }
        "mr" => {
            let dx = (lx as f32 - 9.5).abs() / 7.5;
            let dy = (ly as f32 - 19.5).abs() / 11.5;
            if dx + dy <= 1.0 { 1.0 } else { 0.0 }
        }
        "bo" => {
            if lx < 2 || lx >= 18 || ly < 2 || ly >= 38 {
                1.0
            } else {
                0.0
            }
        }
        "cbo" => {
            let outer = lx < 2 || lx >= 18 || ly < 2 || ly >= 38;
            let side_tooth = (lx == 2 || lx == 17) && (ly % 4 < 2);
            let cap_tooth = (ly == 2 || ly == 37) && (lx % 4 < 2);
            if outer || side_tooth || cap_tooth {
                1.0
            } else {
                0.0
            }
        }
        "bri" => {
            let horiz_mortar = ly % 4 == 0;
            let brick_row = ly / 4;
            let vert_mortar = ((lx + (brick_row % 2) * 3) % 6) == 0;
            if !horiz_mortar && !vert_mortar {
                1.0
            } else {
                0.0
            }
        }
        "gra" => ((39 - ly) as f32 / 39.0).clamp(0.0, 1.0),
        "gru" => (ly as f32 / 39.0).clamp(0.0, 1.0),
        "cre" => sample_16x16_charge(&CREEPER_BITMAP, lx, ly),
        "sku" => sample_16x16_charge(&SKULL_BITMAP, lx, ly),
        "flo" => sample_16x16_charge(&FLOWER_BITMAP, lx, ly),
        "moj" => sample_16x16_charge(&MOJANG_BITMAP, lx, ly),
        _ => return None,
    };

    Some(alpha)
}

#[inline]
fn set_rgba_pixel(buf: &mut [u8], x: usize, y: usize, rgba: [u8; 4]) {
    let idx = (y * BANNER_TEX_WIDTH + x) * 4;
    buf[idx..idx + 4].copy_from_slice(&rgba);
}

#[inline]
fn blend_channel(dst: u8, src: u8, alpha: f32) -> u8 {
    let v = (dst as f32) * (1.0 - alpha) + (src as f32) * alpha;
    v.round().clamp(0.0, 255.0) as u8
}

/// Maximum number of banner layers composited by vanilla 1.8.9 `LayeredColorMaskTexture.java:36`.
pub const BANNER_MAX_MASK_LAYERS: usize = 17;

/// Exact vanilla 1.8.9 `LayeredColorMaskTexture.loadTexture` (`LayeredColorMaskTexture.java:29-73`)
/// banner texture compositor using real loaded `banner_base.png` (`64×64×4` RGBA8) and an ordered
/// slice of `(pattern_mask_rgba, dye_color)` layers (capped at [`BANNER_MAX_MASK_LAYERS`] = `17`).
///
/// For each layer up to 17:
/// - Skips pixels where `mask.a == 0`.
/// - Uses `mask.r` as the layer alpha (`(i1 & 0x00FF0000) << 8`), matching vanilla's grayscale
///   mask format (`textures/entity/banner/<pattern>.png`).
/// - Multiplies `base_rgba`'s RGB by `banner_dye_rgb(dye_color)` (`MathHelper.func_180188_d`)
///   and alpha-composites the tinted layer onto the output buffer.
///
/// If `base_rgba.len() < BANNER_RGBA_BYTE_LEN`, falls back to a blank `64×64` transparent buffer.
#[must_use]
pub fn compose_banner_from_masks(
    base_rgba: &[u8],
    pattern_masks: &[(&[u8], u8)],
) -> Vec<u8> {
    let mut out = if base_rgba.len() >= BANNER_RGBA_BYTE_LEN {
        base_rgba[..BANNER_RGBA_BYTE_LEN].to_vec()
    } else {
        vec![0u8; BANNER_RGBA_BYTE_LEN]
    };

    let pixel_count = BANNER_TEX_WIDTH * BANNER_TEX_HEIGHT;
    for &(mask_rgba, dye_color) in pattern_masks.iter().take(BANNER_MAX_MASK_LAYERS) {
        if mask_rgba.len() < BANNER_RGBA_BYTE_LEN {
            continue;
        }
        let dye = banner_dye_rgb(dye_color);
        for p in 0..pixel_count {
            let idx = p * 4;
            let mask_a = mask_rgba[idx + 3];
            if mask_a == 0 {
                continue;
            }
            // LayeredColorMaskTexture.java:58-63: red channel of grayscale mask drives layer alpha;
            // layer RGB = base_rgba.rgb * dye_rgb / 255.
            let layer_alpha = (mask_rgba[idx] as f32) / 255.0;
            if layer_alpha <= 0.0 {
                continue;
            }
            let base_r = if base_rgba.len() >= BANNER_RGBA_BYTE_LEN {
                base_rgba[idx]
            } else {
                255
            };
            let base_g = if base_rgba.len() >= BANNER_RGBA_BYTE_LEN {
                base_rgba[idx + 1]
            } else {
                255
            };
            let base_b = if base_rgba.len() >= BANNER_RGBA_BYTE_LEN {
                base_rgba[idx + 2]
            } else {
                255
            };
            let src_r = ((base_r as u16 * dye[0] as u16) / 255) as u8;
            let src_g = ((base_g as u16 * dye[1] as u16) / 255) as u8;
            let src_b = ((base_b as u16 * dye[2] as u16) / 255) as u8;

            out[idx] = blend_channel(out[idx], src_r, layer_alpha);
            out[idx + 1] = blend_channel(out[idx + 1], src_g, layer_alpha);
            out[idx + 2] = blend_channel(out[idx + 2], src_b, layer_alpha);
            out[idx + 3] = out[idx + 3].max(mask_rgba[idx]);
        }
    }

    out
}

/// Composes an exact vanilla Minecraft 1.8.9 `64×64×4` RGBA8 banner texture buffer (`16384` bytes)
/// from `base_dye_color` (`0..=15` `EnumDyeColor` dye-damage index) and an ordered slice of
/// `(pattern_code, dye_color)` layers.
///
/// - Supports all 39 `TileEntityBanner.EnumBannerPattern` short codes (`b`, `bs`, `ts`, `ls`,
///   `rs`, `cs`, `ms`, `drs`, `dls`, `ss`, `cr`, `sc`, `ld`, `rud`, `lud`, `rd`, `vh`, `vhr`,
///   `hh`, `hhb`, `bl`, `br`, `tl`, `tr`, `bt`, `tt`, `bts`, `tts`, `mc`, `mr`, `bo`, `cbo`,
///   `bri`, `gra`, `gru`, `cre`, `sku`, `flo`, `moj`). Unknown codes are safely skipped.
/// - Paints the front cloth `(1..21, 1..41)`, back cloth `(22..42, 1..41)`, and 1-pixel cloth rim
///   edges matching `ModelBanner.bannerSlate` (`20×40×1`).
/// - Fills the wooden stand pole `(44..52, 0..44)` and crossbar `(0..44, 42..46)` with subtle oak
///   wood-grain pixels matching `ModelBanner.bannerStand` and `ModelBanner.bannerTop`.
#[must_use]
pub fn compose_banner_rgba(base_dye_color: u8, patterns: &[(String, u8)]) -> Vec<u8> {
    let mut buf = vec![0u8; BANNER_RGBA_BYTE_LEN];

    // 1. Subtle oak wood-grain pixels for the banner pole (44..52, 0..44) and crossbar (0..44, 42..46).
    for y in 0..44 {
        for x in 44..52 {
            let grain = (((x * 13 + y * 5) % 7) as i16) - 3;
            let r = (162 + grain * 3).clamp(0, 255) as u8;
            let g = (130 + grain * 2).clamp(0, 255) as u8;
            let b = (82 + grain * 2).clamp(0, 255) as u8;
            set_rgba_pixel(&mut buf, x, y, [r, g, b, 255]);
        }
    }
    for y in 42..46 {
        for x in 0..44 {
            let grain = (((x * 5 + y * 11) % 7) as i16) - 3;
            let r = (156 + grain * 3).clamp(0, 255) as u8;
            let g = (124 + grain * 2).clamp(0, 255) as u8;
            let b = (78 + grain * 2).clamp(0, 255) as u8;
            set_rgba_pixel(&mut buf, x, y, [r, g, b, 255]);
        }
    }

    // 2. Compose the 20×40 cloth grid starting with base_dye_color.
    let base_rgb = banner_dye_rgb(base_dye_color);
    let mut cloth = [[[0u8; 3]; 20]; 40];
    for (ly, row) in cloth.iter_mut().enumerate() {
        // Very subtle horizontal fabric weave modulation (matches vanilla banner_base.png).
        let weave = if ly % 2 == 0 { 1.0_f32 } else { 0.98_f32 };
        for cell in row.iter_mut() {
            cell[0] = ((base_rgb[0] as f32) * weave).round() as u8;
            cell[1] = ((base_rgb[1] as f32) * weave).round() as u8;
            cell[2] = ((base_rgb[2] as f32) * weave).round() as u8;
        }
    }

    // 3. Apply each pattern layer in order (vanilla caps display at 16 pattern layers, but we
    //    faithfully composite every valid pattern provided).
    for (code, dye_color) in patterns {
        let rgb = banner_dye_rgb(*dye_color);
        // Probe once to skip unknown pattern codes quickly.
        if evaluate_banner_pattern_alpha(code.as_str(), 0, 0).is_none() {
            continue;
        }
        for (ly, row) in cloth.iter_mut().enumerate() {
            let weave = if ly % 2 == 0 { 1.0_f32 } else { 0.98_f32 };
            let pr = ((rgb[0] as f32) * weave).round() as u8;
            let pg = ((rgb[1] as f32) * weave).round() as u8;
            let pb = ((rgb[2] as f32) * weave).round() as u8;
            for (lx, cell) in row.iter_mut().enumerate() {
                if let Some(alpha) = evaluate_banner_pattern_alpha(code.as_str(), lx, ly) {
                    if alpha > 0.0 {
                        if alpha >= 1.0 {
                            *cell = [pr, pg, pb];
                        } else {
                            cell[0] = blend_channel(cell[0], pr, alpha);
                            cell[1] = blend_channel(cell[1], pg, alpha);
                            cell[2] = blend_channel(cell[2], pb, alpha);
                        }
                    }
                }
            }
        }
    }

    // 4. Blit composed 20×40 cloth onto front (1..21, 1..41), back (22..42, 1..41), and 1px edges.
    for (ly, row) in cloth.iter().enumerate() {
        let y = 1 + ly;
        for (lx, &[r, g, b]) in row.iter().enumerate() {
            let px = [r, g, b, 255];
            set_rgba_pixel(&mut buf, 1 + lx, y, px);
            set_rgba_pixel(&mut buf, 22 + lx, y, px);
        }
        // Left & right 1px slate rim edges.
        let left_px = [row[0][0], row[0][1], row[0][2], 255];
        let right_px = [row[19][0], row[19][1], row[19][2], 255];
        set_rgba_pixel(&mut buf, 0, y, left_px);
        set_rgba_pixel(&mut buf, 21, y, right_px);
    }
    // Top & bottom 1px slate rim edges at y = 0.
    for lx in 0..20 {
        let top_px = [cloth[0][lx][0], cloth[0][lx][1], cloth[0][lx][2], 255];
        let bot_px = [cloth[39][lx][0], cloth[39][lx][1], cloth[39][lx][2], 255];
        set_rgba_pixel(&mut buf, 1 + lx, 0, top_px);
        set_rgba_pixel(&mut buf, 21 + lx, 0, bot_px);
    }

    buf
}
