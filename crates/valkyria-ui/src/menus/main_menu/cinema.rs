//! An opt-in title layout for authored Studio still lifes. Coordinates are physical pixels.
use super::{
    MainMenuAction, MainMenuMotion, ScaledResolution, ScreenDrawBatches, ScreenTexture, tr,
};
use crate::modern_font::{PINNED_MODERN_FONT_ATLAS_KEY, wordmark_uv};
use MainMenuAction::*;

const ROWS: [(MainMenuAction, &str, &str); 6] = [
    (Singleplayer, "menu.singleplayer", "Singleplayer"),
    (Multiplayer, "menu.multiplayer", "Multiplayer"),
    (Mods, "menu.mods", "Mods"),
    (Options, "menu.options", "Options..."),
    (Language, "options.language", "Language..."),
    (Quit, "menu.quit", "Quit Game"),
];
#[derive(Clone, Copy)]
struct Layout {
    x: f32,
    y: f32,
    line: f32,
    w: f32,
    size: f32,
}
impl Layout {
    fn new(res: ScaledResolution) -> Self {
        let (w, h) = (res.display_width as f32, res.display_height as f32);
        let unit = h.min(w * 0.81);
        Self {
            x: w * 0.081,
            y: h * 0.374,
            line: unit * 0.0625,
            w: w * 0.298,
            size: unit * 0.0295,
        }
    }
    fn mid(self, i: usize) -> f32 {
        self.y
            + (i as f32 + if i >= 3 { 0.32 } else { 0. } + if i == 5 { 0.32 } else { 0. })
                * self.line
    }
    fn selected(self, [x, y]: [f32; 2]) -> Option<usize> {
        if self.line <= 0. || x < self.x - self.line * 0.55 || x > self.x + self.w {
            return None;
        }
        (0..ROWS.len()).find(|&i| (self.mid(i) - y).abs() < self.line * 0.49)
    }
}
pub fn cinema_action_at(res: ScaledResolution, x: f32, y: f32) -> Option<MainMenuAction> {
    Layout::new(res).selected([x, y]).map(|i| ROWS[i].0)
}
pub fn cinema_settings_at(res: ScaledResolution, [mx, my]: [f32; 2]) -> bool {
    let l = Layout::new(res);
    mx >= l.x - l.line * 0.5
        && mx <= l.x + l.line * 3.95
        && (my - res.display_height as f32 * 0.91).abs() < l.line * 0.48
}
pub fn cinema_menu(
    res: ScaledResolution,
    cursor: [f32; 2],
    motion: &mut MainMenuMotion,
    dt: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::default();
    let w = res.display_width as f32;
    let h = res.display_height as f32;
    if w < 1. || h < 1. {
        return out;
    }
    let l = Layout::new(res);
    let muted = [0.81, 0.827, 0.774, 0.91];
    let ivory = [1., 0.98, 0.872, 1.];
    let amber = [0.962, 0.752, 0.39, 1.];
    let atlas = ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY);
    let selected = l.selected(cursor);
    let hovered = selected.unwrap_or(0);
    let bg = out.batch_mut(ScreenTexture::Solid);
    // Keep contrast independent of resource pack brightness.
    let alpha = |t: f32| 0.77 * (1. - t).powi(2);
    for j in 0..14 {
        let from = j as f32 / 14.;
        let to = (j + 1) as f32 / 14.;
        let first = bg.vertices.len();
        bg.push_rect(
            from * w * 0.58,
            0.,
            w * 0.58 / 14.,
            h,
            [0.007, 0.014, 0.014, alpha(from)],
        );
        for v in &mut bg.vertices[first..] {
            if v.pos[0] > from * w * 0.58 + w * 0.01 {
                v.color[3] = alpha(to);
            }
        }
    }
    bg.push_gradient_rect(
        0.,
        h * 0.76,
        w,
        h * 0.24,
        [0.003, 0.009, 0.009, 0.],
        [0.003, 0.009, 0.009, 0.52],
    );
    let logo_w = (l.line * 5.36).min(w * 0.254);
    let top = h * 0.181;
    if motion.font.is_some() {
        out.batch_mut(atlas).push_textured_rect(
            l.x,
            top,
            logo_w,
            logo_w / 5.,
            wordmark_uv(),
            ivory,
        );
    } else {
        out.batch_mut(ScreenTexture::FontAscii).push_text(
            l.x,
            top,
            logo_w / 29.,
            "VALK",
            ivory,
            true,
        );
    }
    let text = |out: &mut ScreenDrawBatches,
                label: &str,
                x: f32,
                y: f32,
                px: f32,
                color: [f32; 4],
                bold: bool| {
        if let Some(font) = motion.font.as_ref().filter(|f| f.supports(label)) {
            let px = px * (l.w / font.measure_text(px, bold, label).max(1.)).min(1.);
            font.push_text(
                out.batch_mut(atlas),
                x.round(),
                (y - font.line_height_px(px) * 0.5).round(),
                px,
                bold,
                label,
                color,
                false,
            );
        } else {
            let f = (px / 10.).min(l.w / crate::quad::measure_text(1., label).max(1.));
            out.batch_mut(ScreenTexture::FontAscii).push_text(
                x.round(),
                (y - f * 4.).round(),
                f,
                label,
                color,
                true,
            );
        }
    };
    for (i, &(_, key, default)) in ROWS.iter().enumerate() {
        let label = tr(key, default);
        let label = label
            .trim_end_matches("...")
            .trim_end_matches('…')
            .to_uppercase();
        let phase = &mut motion.phase[i];
        let target = if i == hovered { 1. } else { 0. };
        *phase += (target - *phase) * (1. - (-dt * 17.).exp());
        let v = if i == hovered {
            0.43 + 0.57 * *phase
        } else {
            0.5 * *phase
        };
        let col = std::array::from_fn(|k| muted[k] + (ivory[k] - muted[k]) * v);
        let mid = l.mid(i);
        text(
            &mut out,
            &label,
            l.x + l.line * 0.16 * v,
            mid,
            l.size,
            col,
            i == hovered,
        );
    }
    let y = l.mid(hovered);
    let dx = l.x - l.line * 0.22;
    let r = l.line * 0.097;
    let deco = out.batch_mut(ScreenTexture::Solid);
    deco.push_solid_line(
        dx - r * 0.5,
        y + r * 0.5,
        dx + r * 0.5,
        y - r * 0.5,
        r * 1.41,
        0.,
        amber,
    );
    let opt = if cinema_settings_at(res, cursor) {
        ivory
    } else {
        [0.73, 0.761, 0.689, 0.84]
    };
    let y = h * 0.91;
    for (i, k) in [0.25, 0.72, 0.41].into_iter().enumerate() {
        let t = y + (i as f32 - 1.) * l.size * 0.26;
        deco.push_rect(l.x, t, l.size * 0.814, 1.2, opt);
        deco.push_rect(
            l.x + l.size * 0.745 * k,
            t - l.size * 0.081,
            l.size * 0.096,
            l.size * 0.195,
            opt,
        );
    }
    text(
        &mut out,
        "APPEARANCE",
        l.x + l.size * 1.278,
        y,
        l.size * 0.758,
        opt,
        false,
    );
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cinematic_rows_and_actions_agree() {
        for (w, h, gui) in [(640, 480, 0), (1280, 720, 2), (2560, 1080, 3)] {
            let res = ScaledResolution::new(w, h, gui, false);
            let l = Layout::new(res);
            for (i, row) in ROWS.iter().enumerate() {
                assert_eq!(cinema_action_at(res, l.x + 2., l.mid(i)), Some(row.0));
            }
            assert!(cinema_settings_at(res, [l.x, h as f32 * 0.91]));
            assert!(cinema_action_at(res, w as f32 * 0.5, h as f32 * 0.5).is_none());
        }
    }
}
