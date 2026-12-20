//! Launcher-inspired title layout. All coordinates here are physical pixels.
use super::*;
use crate::modern_font::{PINNED_MODERN_FONT_ATLAS_KEY, Symbol, wordmark_uv};
use MainMenuAction::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleTheme {
    #[default]
    Violet,
    Black,
    Light,
}

pub const TITLE_WORLD_ATLAS: u64 = u64::from_be_bytes(*b"VlkWorld");

type Ink = [f32; 4];

#[derive(Clone, Copy)]
pub struct TitleColors {
    pub base: Ink,
    pub surface: Ink,
    pub selected: Ink,
    pub primary: Ink,
    pub on_primary: Ink,
    pub text: Ink,
    pub muted: Ink,
    pub border: Ink,
    pub accent: Ink,
}
fn rgb(value: u32, alpha: f32) -> Ink {
    [
        ((value >> 16) & 255) as f32 / 255.,
        ((value >> 8) & 255) as f32 / 255.,
        (value & 255) as f32 / 255.,
        alpha,
    ]
}

/// Shared 8-bit surface colors for the desktop launcher and the in-game mod browser.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LauncherColors {
    pub background: [u8; 3],
    pub card: [u8; 3],
    pub sidebar: [u8; 3],
    pub accent: [u8; 3],
}

impl TitleTheme {
    pub fn launcher_colors(self) -> LauncherColors {
        let [background, card, sidebar, accent] = match self {
            Self::Violet => [[10, 9, 16], [22, 20, 32], [13, 12, 22], [199, 180, 255]],
            Self::Black => [[6, 6, 7], [22, 22, 25], [11, 11, 13], [193, 175, 255]],
            Self::Light => [
                [242, 243, 248],
                [255, 255, 255],
                [246, 246, 251],
                [87, 54, 184],
            ],
        };
        LauncherColors {
            background,
            card,
            sidebar,
            accent,
        }
    }

    /// Both title layouts use the same material. Only the palette controls its tint.
    pub fn glass_style(self) -> crate::options_view::ButtonStyle {
        let c = self.colors();
        let (tint, opacity) = match self {
            Self::Violet => (c.selected, 0.63),
            Self::Black => (c.base, 0.68),
            Self::Light => (c.surface, 0.79),
        };
        let [r, g, b] = self.launcher_colors().accent.map(|v| v as f32 / 255.);
        crate::options_view::ButtonStyle {
            fill: [tint[0], tint[1], tint[2], opacity],
            ..crate::options_view::ButtonStyle::glass([r, g, b, 1.])
        }
    }

    pub fn from_launcher(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "black" | "" => Self::Black,
            _ => Self::Violet,
        }
    }
    pub fn colors(self) -> TitleColors {
        let [
            base,
            surface,
            selected,
            primary,
            on_primary,
            text,
            muted,
            border,
            accent,
        ] = match self {
            Self::Violet => [
                0x0d0b16, 0x211d30, 0x392966, 0x6f46e2, 0xffffff, 0xf6f5ff, 0xbdb7d2, 0x3c354f,
                0xc9b7ff,
            ],
            Self::Black => [
                0x080809, 0x1b1b20, 0x322c45, 0xd5c7ff, 0x150e22, 0xf7f7f9, 0xbbb9c6, 0x38383f,
                0xd5c7ff,
            ],
            Self::Light => [
                0xf4f3fa, 0xffffff, 0xe3dcfc, 0x291c4c, 0xffffff, 0x1b192a, 0x5d596e, 0xd8d6e5,
                0x593ac1,
            ],
        }
        .map(|v| rgb(v, 1.));
        TitleColors {
            base,
            surface,
            selected,
            primary,
            on_primary,
            text,
            muted,
            border,
            accent,
        }
    }
}

fn metrics(res: ScaledResolution, reserved: f32) -> (f32, f32, f32) {
    let w = res.display_width as f32;
    let h = res.display_height as f32;
    let s = (res.scale_factor.max(1) as f32)
        .max((h / 490.).min(w / 915.))
        .min(h / 273.)
        .min(w / 418.)
        .min((w * 0.81 - reserved) / 186.)
        .max(0.1);
    let x = if reserved > 0. {
        reserved + 9. * s
    } else {
        (w * 0.068).max(15. * s)
    };
    (x.round(), (h * 0.51 - 17. * s).round(), s)
}

pub fn launcher_buttons(res: ScaledResolution, reserved: f32) -> [(MainMenuAction, [f32; 4]); 6] {
    let (x, y, s) = metrics(res, reserved);
    let row = |dx: f32, dy: f32, w: f32| [x + dx * s, y + dy * s, w * s, 24. * s];
    [
        (Singleplayer, row(0., 0., 174.)),
        (Multiplayer, row(0., 29., 174.)),
        (Options, row(0., 91., 69.)),
        (Quit, row(105., 91., 69.)),
        (Language, row(74., 91., 26.)),
        (Mods, row(0., 58., 174.)),
    ]
}

pub fn launcher_action_at(res: ScaledResolution, x: f32, y: f32) -> Option<MainMenuAction> {
    launcher_buttons(res, 0.)
        .into_iter()
        .find_map(|(a, [l, t, w, h])| {
            ((l..l + w).contains(&x) && (t..t + h).contains(&y)).then_some(a)
        })
}

fn label(
    out: &mut ScreenDrawBatches,
    font: Option<&ModernFontAtlas>,
    value: &str,
    mid: [f32; 2],
    size: f32,
    room: f32,
    ink: Ink,
) {
    if let Some(f) = font.filter(|f| f.supports(value)) {
        let size = size * (room / f.measure_text(size, true, value).max(1.)).min(1.);
        let x = mid[0] - f.measure_text(size, true, value) * 0.5;
        let y = mid[1] - f.line_height_px(size) * 0.5;
        f.push_text(
            out.batch_mut(ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY)),
            x.round(),
            y.round(),
            size,
            true,
            value,
            ink,
            false,
        );
    } else {
        let px = size / 11.;
        let px = px * (room / measure_menu_text(px, value).max(1.)).min(1.);
        push_menu_text(
            out,
            (mid[0] - measure_menu_text(px, value) * 0.5).round(),
            (mid[1] - 4. * px).round(),
            px,
            value,
            ink,
            false,
        );
    }
}

pub(super) fn draw(
    res: ScaledResolution,
    motion: &MainMenuMotion,
    theme: TitleTheme,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    let c = theme.colors();
    let light = theme == TitleTheme::Light;
    let style = motion.button_style.unwrap_or_else(|| theme.glass_style());
    let w = res.display_width as f32;
    let h = res.display_height as f32;
    let left = motion.reserved_left;
    let (x, y, s) = metrics(res, left);
    let atlas = ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY);
    let bg = out.batch_mut(ScreenTexture::Solid);
    let fade_end = (x + 232. * s).max(w * 0.54);
    for (a, b, aa, ab) in [
        (0., x, 0.76, 0.68),
        (x, x + 110. * s, 0.68, 0.54),
        (x + 110. * s, fade_end, 0.54, 0.),
    ] {
        let start = bg.vertices.len();
        let mut color = c.base;
        color[3] = aa;
        bg.push_rect(a, 0., b - a, h, color);
        for v in &mut bg.vertices[start..] {
            if v.pos[0] > a + 0.1 {
                v.color[3] = ab;
            }
        }
    }
    let cx = x + 87. * s;
    if motion.font.is_some() {
        let mark = out.batch_mut(atlas);
        let y0 = y - 59. * s;
        let first = mark.vertices.len();
        mark.push_textured_rect(cx - 74. * s, y0, 148. * s, 29.6 * s, wordmark_uv(), WHITE);
        let (lo, hi) = if light {
            (0x34205e, 0x7249eb)
        } else {
            (0xf4edff, 0x986eff)
        };
        for v in &mut mark.vertices[first..] {
            let t = (((v.pos[0] - cx) / (148. * s) + 0.5) * 0.78
                + 0.22 * (v.pos[1] - y0) / (29.6 * s))
                .clamp(0., 1.);
            v.color = std::array::from_fn(|k| rgb(lo, 1.)[k] * (1. - t) + rgb(hi, 1.)[k] * t);
        }
    } else {
        label(
            &mut out,
            None,
            "VALK",
            [cx, y - 44. * s],
            30. * s,
            160. * s,
            c.text,
        );
    }
    let subtitle = motion.renderer.map(|name| format!("Muninn  /  1.8.9  /  {name}"));
    label(
        &mut out,
        motion.label_font(),
        subtitle.as_deref().unwrap_or("Muninn  /  1.8.9"),
        [cx, y - 18. * s],
        8.4 * s,
        170. * s,
        c.muted,
    );
    for (i, (action, [bx, by, bw, bh])) in launcher_buttons(res, left).into_iter().enumerate() {
        let t = motion.amount(i);
        let primary_row = matches!(action, Singleplayer | Multiplayer | Mods);
        let ink = if style.dark_text() { TitleTheme::Light.colors().text } else { WHITE };
        let bg = out.batch_mut(ScreenTexture::Solid);
        crate::options_view::custom_button(bg, [bx, by, bw, bh], s, style, t, false, None);
        let mid = [bx + bw * 0.5, by + bh * 0.5];
        if action == Language {
            super::modern::globe(bg, mid[0], mid[1], s, ink);
            continue;
        }
        let (value, symbol) = match action {
            Singleplayer => (
                tr("menu.singleplayer", "Singleplayer"),
                Some(Symbol::ItemPhysics),
            ),
            Multiplayer => (tr("menu.multiplayer", "Multiplayer"), Some(Symbol::Signal)),
            Mods => ("Mods".into(), Some(Symbol::Grid)),
            Options => (tr("menu.options", "Options..."), None),
            Quit => (tr("menu.quit", "Quit Game"), None),
            Language => unreachable!(),
        };
        if let Some(icon) = symbol.filter(|_| motion.font.is_some()) {
            let at = out.batch_mut(atlas);
            at.push_textured_rect(
                bx + 9. * s,
                mid[1] - 5.5 * s,
                11. * s,
                11. * s,
                icon.uv(),
                if light == style.dark_text() { style.accent } else { ink },
            );
            let dx = bx + bw - (12. - t * 1.6) * s;
            let arrow = out.batch_mut(ScreenTexture::Solid);
            for sign in [-1., 1.] {
                arrow.push_solid_line(
                    dx - 2.2 * s,
                    mid[1] + sign * 2.7 * s,
                    dx + 0.5 * s,
                    mid[1],
                    0.83 * s,
                    0.2,
                    if light == style.dark_text() { c.muted } else { ink },
                );
            }
        }
        label(
            &mut out,
            motion.label_font(),
            value.trim_end_matches("...").trim_end_matches('…'),
            mid,
            if primary_row { 10.5 * s } else { 9.5 * s },
            bw - if primary_row { 46. * s } else { 9. * s },
            ink,
        );
    }
    let footer_size = (s * 0.76).max(0.75);
    let rw = measure_menu_text(footer_size, MAIN_MENU_FOOTER_RIGHT);
    push_menu_text(
        &mut out,
        w - rw - 6. * s,
        h - 12. * s,
        footer_size,
        MAIN_MENU_FOOTER_RIGHT,
        [0.95, 0.95, 1., 0.72],
        true,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launcher_hit_regions_track_gui_scale() {
        for (w, h, scale) in [
            (640, 480, 0),
            (854, 480, 2),
            (1280, 720, 3),
            (2560, 1385, 2),
        ] {
            let res = ScaledResolution::new(w, h, scale, false);
            for (action, [x, y, bw, bh]) in launcher_buttons(res, 0.) {
                assert!(x >= 0. && y >= 0. && x + bw <= w as f32 && y + bh <= h as f32);
                assert_eq!(
                    launcher_action_at(res, x + bw * 0.5, y + bh * 0.5),
                    Some(action)
                );
            }
        }
    }
}
