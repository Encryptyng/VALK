//! Shared control rows for mod-specific settings.

use super::{
    BoolField, ColorField, ColorTarget, HitAction, HitRegion, INK, INK_2, LINE, LINE_2, OverlayUiState,
    RAISE_2, RAISE_3, SegField, WHITE, color,
};
use super::canvas::Canvas;
use super::motion::{alpha, mix};
use super::widgets::draw_switch_visual;
use crate::overlay_state::{COLOR_SWATCHES, ModConfig, ModId, SliderTarget, rgb_u8};

pub(super) struct SettingsRowCtx<'a, 'b> {
    pub(super) canvas: &'a mut Canvas<'b>,
    pub(super) ui: &'a mut OverlayUiState,
    pub(super) x: f32,
    pub(super) w: f32,
    pub(super) y_top: f32,
    pub(super) y_bottom: f32,
    pub(super) mouse_x: f32,
    pub(super) mouse_y: f32,
    pub(super) dp: f32,
    pub(super) accent: [f32; 4],
    pub(super) grouped: bool,
    pub(super) first_section: bool,
    pub(super) row_index: usize,
    pub(super) spacious: bool,
    pub(super) hover: f32,
}

impl<'a, 'b> SettingsRowCtx<'a, 'b> {
    pub(super) fn section(&mut self, y: f32, title: &str) -> f32 {
        let modern = self.canvas.modern_menu;
        if self.grouped && self.first_section {
            self.first_section = false;
            return y;
        }
        let sy = y + 9.0 * self.dp;
        if sy + 20.0 * self.dp >= self.y_top && sy <= self.y_bottom {
            let dp = self.dp;
            if modern {
                let col = if self.canvas.light { self.accent } else { mix(self.accent, WHITE, 0.19) };
                self.canvas.push_solid(|d| d.push_rounded_rect(self.x, sy, 3. * dp, 14. * dp, 1.5 * dp, col));
                self.canvas.text(self.x + 11. * dp, sy, 13. * dp, true, true, title, col, false);
            } else {
                self.canvas.text(self.x, sy, 12. * dp, true, false, title, mix(self.accent, WHITE, 0.58), false);
            }
        }
        sy + 20.0 * self.dp
    }

    pub(super) fn row_bg_and_label(&mut self, y: f32, label: &str, changed: bool) -> f32 {
        self.row(y, label, changed, "")
    }

    fn row(&mut self, y: f32, label: &str, changed: bool, hint: &str) -> f32 {
        let detail = self.grouped && !hint.is_empty();
        let index = self.row_index;
        self.row_index += 1;
        let large = self.spacious;
        let rh = (if detail { 62. } else if self.grouped || large { 49. } else { 38. }) * self.dp;
        if y + rh >= self.y_top && y <= self.y_bottom {
            let modern = self.canvas.modern_menu;
            let line = if self.canvas.light { super::DARK_INK } else { WHITE };
            self.canvas.push_solid(|d| {
                if self.grouped {
                    d.push_rect(self.x, y, self.w, self.dp.max(1.), alpha(line, 0.083));
                } else if modern {
                    d.push_rect(self.x + 10. * self.dp, y + rh - self.dp, self.w - 10. * self.dp, self.dp.max(1.), alpha(line, 0.065));
                } else {
                    d.push_rect(self.x, y, self.w, rh - self.dp, alpha(WHITE, 0.025));
                }
            });
            let in_clip = self.mouse_y >= self.y_top && self.mouse_y <= self.y_bottom;
            let hov = in_clip
                && self.mouse_x >= self.x - 8.0 * self.dp
                && self.mouse_x <= self.x + self.w + 8.0 * self.dp
                && self.mouse_y >= y
                && self.mouse_y <= y + rh;
            let hover = self.ui.motion.settings_hover(index, hov);
            self.hover = hover;
            if hover > 0.005 {
                let dp = self.dp;
                self.canvas.push_solid(|d| {
                    d.push_rounded_rect(self.x - 7. * dp, y + 3. * dp, self.w + 14. * dp, rh - 6. * dp,
                        if modern { 8. * dp } else { 0. }, alpha(self.accent, 0.09 * hover));
                });
            }
            if changed {
                self.canvas.push_solid(|d| {
                    d.push_circle(self.x + (if self.grouped { 0. } else { 3. }) * self.dp, y + rh * 0.5, 3.0 * self.dp, super::widgets::detail_ink(self.accent));
                });
            }
            let left = self.x + if self.grouped { 12. * self.dp } else { 14. * self.dp };
            let size = (if self.grouped || large { 16. } else { 15. }) * self.dp;
            let top = if detail { 11. * self.dp } else { (rh - size) * 0.5 };
            self.canvas.text(left, y + top, size, self.grouped || large, modern, label, INK, false);
            if detail {
                let px = 13. * self.dp;
                let width = self.canvas.measure(px, false, modern, hint);
                let px = px * (self.w * 0.54 / width.max(1.)).min(1.);
                self.canvas.text(left, y + 34. * self.dp, px, false, modern, hint, INK_2, false);
            }
        }
        rh
    }

    pub(super) fn switch_row(
        &mut self,
        y: f32,
        label: &str,
        val: bool,
        changed: bool,
        id: ModId,
        field: BoolField,
    ) -> f32 {
        let hint = match field {
            BoolField::Timestamps => "Show when each message was sent.",
            BoolField::GroupRepeats => "Combine consecutive copies of the same message.",
            BoolField::TintParticles => "Apply the chosen color to particles.",
            BoolField::BowFov => "Keep the zoom while drawing a bow.",
            BoolField::HideClouds => "Hide clouds in front of the custom sky.",
            _ => "",
        };
        let rh = self.row(y, label, changed, hint);
        if y + rh >= self.y_top && y <= self.y_bottom {
            let sw_w = 36.0 * self.dp;
            let sw_h = 20.0 * self.dp;
            let sw_x = self.x + self.w - sw_w;
            let sw_y = y + (rh - sw_h) * 0.5;
            let level = self.ui.motion.setting_switch(field, val);
            if self.canvas.modern_menu {
                super::widgets::switch(self.canvas, [sw_x + sw_w * 0.5, y + rh * 0.5],
                    sw_h, level, self.accent, self.hover);
            } else {
                draw_switch_visual(self.canvas, sw_x, sw_y, sw_w, sw_h, level, self.accent);
            }
            let cy0 = y.max(self.y_top);
            let cy1 = (y + rh).min(self.y_bottom);
            if cy1 > cy0 {
                self.ui.hits.push(HitRegion {
                    x: self.x,
                    y: cy0,
                    w: self.w + 6. * self.dp,
                    h: cy1 - cy0,
                    action: HitAction::ToggleField(id, field),
                });
            }
        }
        y + rh
    }

    pub(super) fn seg_row(
        &mut self,
        y: f32,
        label: &str,
        opts: &[&str],
        active: usize,
        changed: bool,
        id: ModId,
        field: SegField,
    ) -> f32 {
        let rh = self.row_bg_and_label(y, label, changed);
        if y + rh >= self.y_top && y <= self.y_bottom {
            let modern = self.canvas.modern_menu;
            let pad = 3.0 * self.dp;
            let bh = 26.0 * self.dp;
            let widths: Vec<f32> =
                opts.iter().map(|o| self.canvas.measure(12.0 * self.dp, true, modern, o) + 22.0 * self.dp).collect();
            let total_w: f32 =
                widths.iter().sum::<f32>() + pad * 2.0 + 2.0 * self.dp * (opts.len().saturating_sub(1) as f32);
            let sx = self.x + self.w - total_w;
            let sy = y + (rh - (bh + pad * 2.0)) * 0.5;
            let radius = if modern { 7. * self.dp } else { 0. };
            let track = if self.canvas.light { alpha(self.accent, 0.12) } else { RAISE_2 };
            let selected = if self.canvas.light { alpha(self.accent, 0.19) } else { self.accent };
            let ink = if self.canvas.light { self.accent } else { super::menu::bar_ink(self.accent, WHITE) };
            self.canvas.push_solid(|d| {
                d.push_rounded_rect(sx, sy, total_w, bh + pad * 2.0, radius, track);
                d.push_rounded_border(sx, sy, total_w, bh + pad * 2.0, radius, false, LINE);
            });
            let mut bx = sx + pad;
            let by = sy + pad;
            for (i, (&opt, &bw)) in opts.iter().zip(widths.iter()).enumerate() {
                let is_on = i == active;
                if is_on {
                    self.canvas.push_solid(|d| d.push_rounded_rect(bx, by, bw, bh, radius * 0.7, selected));
                }
                self.canvas.text_centered_in(
                    bx,
                    by,
                    bw,
                    bh,
                    12.0 * self.dp,
                    true,
                    modern,
                    opt,
                    if is_on { ink } else { INK_2 },
                    false,
                );
                let cy0 = by.max(self.y_top);
                let cy1 = (by + bh).min(self.y_bottom);
                if cy1 > cy0 {
                    self.ui.hits.push(HitRegion {
                        x: bx,
                        y: cy0,
                        w: bw,
                        h: cy1 - cy0,
                        action: HitAction::SetSegment(id, field, i as u8),
                    });
                }
                bx += bw + 2.0 * self.dp;
            }
        }
        y + rh
    }

    pub(super) fn adjust(
        &mut self,
        y: f32,
        label: &str,
        id: ModId,
        param: crate::customization::Adjustment,
        cfg: &ModConfig,
        default: &ModConfig,
    ) -> f32 {
        let (min, max) = param.range();
        let raw = (*param.value(&mut cfg.custom.clone())).clamp(min, max);
        let changed = raw != *param.value(&mut default.custom.clone());
        let frac = (raw - min) as f32 / (max - min) as f32;
        self.slider_row(y, label, frac, &param.label(raw), changed, id, SliderTarget::Adjust(param))
    }

    pub(super) fn slider_row(
        &mut self,
        y: f32,
        label: &str,
        frac: f32,
        readout: &str,
        changed: bool,
        id: ModId,
        target: SliderTarget,
    ) -> f32 {
        let hint = match (id, target) {
            (ModId::SkinLayers, SliderTarget::EffectStrength) => "Nearby players use 3D layers within 14 blocks.",
            (ModId::WavyCapes, SliderTarget::EffectStrength) => "Adjust how far the fabric ripples behind you.",
            (ModId::MotionBlur, SliderTarget::EffectStrength) => "Higher values keep movement visible for longer.",
            (ModId::GuiBlur, SliderTarget::EffectStrength) => "Adjust how much the world softens behind menus.",
            (ModId::LowFire, SliderTarget::EffectStrength) => "Set how far flames rise on screen.",
            (ModId::FovChanger, SliderTarget::EffectStrength) => "Control how much movement changes your field of view.",
            (ModId::Particles, SliderTarget::EffectStrength) => "Choose how many particles remain visible.",
            (ModId::HurtCam, SliderTarget::EffectStrength) => "Change the camera tilt when you take damage.",
            (_, SliderTarget::ParticleScale) => "Scale individual particles without changing their count.",
            (_, SliderTarget::ZoomFactor) => "Choose the magnification while holding zoom.",
            (_, SliderTarget::ItemSpinSpeed) => "Set how fast dropped items spin in the air.",
            (_, SliderTarget::OutlineWidth) => "Adjust the thickness of the block outline.",
            (_, SliderTarget::FillOpacity) => "Adjust how much of the block shows through.",
            _ => "",
        };
        let rh = self.row(y, label, changed, hint);
        if y + rh >= self.y_top && y <= self.y_bottom {
            let modern = self.canvas.modern_menu;
            let val_w = (if self.grouped { 78. } else { 64. }) * self.dp;
            let track_w = if self.grouped { self.w * 0.29 } else { (200.0 * self.dp).min(self.w * 0.42) };
            let gap = (if self.grouped { 18. } else { 10. }) * self.dp;
            let track_x = self.x + self.w - val_w - gap - track_w;
            let mid_y = y + rh * 0.5;
            let f = frac.clamp(0.0, 1.0);
            let fill_w = (track_w * f).max(0.0);
            let knob_x = track_x + fill_w;
            let track = if self.canvas.light { alpha(self.accent, 0.18) } else { RAISE_3 };
            let hover = self.hover;
            self.canvas.push_solid(|d| {
                d.push_rounded_rect(track_x, mid_y - 2.5 * self.dp, track_w, 5.0 * self.dp, 2.5 * self.dp, track);
                if fill_w > 1.0 {
                    d.push_rounded_rect(
                        track_x,
                        mid_y - 2.5 * self.dp,
                        fill_w,
                        5.0 * self.dp,
                        2.5 * self.dp,
                        super::widgets::detail_ink(self.accent),
                    );
                }
                if modern {
                    if hover > 0.005 {
                        d.push_circle(knob_x, mid_y, 13. * self.dp, alpha(self.accent, 0.18 * hover));
                    }
                    d.push_circle(knob_x, mid_y, (7.5 + hover) * self.dp, self.accent);
                    d.push_circle(knob_x, mid_y, (5. + hover) * self.dp, WHITE);
                } else {
                    d.push_rect(knob_x - 5.0 * self.dp, mid_y - 9.0 * self.dp, 10.0 * self.dp, 18.0 * self.dp, WHITE);
                }
            });
            if modern {
                let box_x = self.x + self.w - val_w;
                let box_h = (rh - 10. * self.dp).min(32. * self.dp);
                let box_y = mid_y - box_h * 0.5;
                let fill = if self.canvas.light { alpha(self.accent, 0.08) } else { RAISE_2 };
                self.canvas.panel([box_x, box_y, val_w, box_h], 7. * self.dp, self.dp, fill, LINE);
                let px = 13. * self.dp;
                let px = px * ((val_w - 8. * self.dp) / self.canvas.measure(px, true, modern, readout).max(1.)).min(1.);
                self.canvas.text_centered_in(box_x, box_y, val_w, box_h, px, true, modern, readout, INK, false);
            } else {
                let rw = self.canvas.measure(12. * self.dp, false, modern, readout);
                self.canvas.text(self.x + self.w - rw - 10. * self.dp, mid_y - 6.5 * self.dp, 12. * self.dp, false, modern, readout, INK_2, false);
            }
            let cy0 = y.max(self.y_top);
            let cy1 = (y + rh).min(self.y_bottom);
            if cy1 > cy0 {
                self.ui.hits.push(HitRegion {
                    x: track_x - 8.0 * self.dp,
                    y: cy0,
                    w: track_w + 16.0 * self.dp,
                    h: cy1 - cy0,
                    action: HitAction::DragSlider(id, target, track_x, track_x + track_w),
                });
            }
        }
        y + rh
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn color_row(
        &mut self,
        y: f32,
        label: &str,
        cur: [u8; 3],
        chroma_on: bool,
        changed: bool,
        id: ModId,
        field: ColorField,
        allow_chroma: bool,
    ) -> f32 {
        let rh = self.row_bg_and_label(y, label, changed);
        if y + rh >= self.y_top && y <= self.y_bottom {
            let sw_sz = 21.0 * self.dp;
            let gap = 6.0 * self.dp;
            let chroma_w = if allow_chroma { 56.0 * self.dp } else { 0.0 };
            let total_w =
                (COLOR_SWATCHES.len() as f32) * (sw_sz + gap) - gap + if allow_chroma { gap + chroma_w } else { 0.0 };
            let mut sx = self.x + self.w - total_w;
            let sy = y + (rh - sw_sz) * 0.5;
            let cy0 = sy.max(self.y_top);
            let cy1 = (sy + sw_sz).min(self.y_bottom);
            color::custom_button(self.canvas, self.ui, sx, y + rh * 0.5, self.dp, cur,
                ColorTarget::Widget(id, field), [self.y_top, self.y_bottom], [self.mouse_x, self.mouse_y]);
            for col in COLOR_SWATCHES {
                let selected = !chroma_on && cur == col;
                let radius = if self.canvas.modern_menu { sw_sz * 0.5 } else { 0. };
                let edge = if self.canvas.light { super::DARK_INK } else { WHITE };
                let hot = (sx..sx + sw_sz).contains(&self.mouse_x) && (cy0..cy1).contains(&self.mouse_y);
                self.canvas.push_solid(|d| {
                    d.push_rounded_rect(sx, sy, sw_sz, sw_sz, radius, rgb_u8(col, 1.0));
                    d.push_rounded_border(
                        sx,
                        sy,
                        sw_sz,
                        sw_sz,
                        radius,
                        selected,
                        alpha(edge, if hot { 0.91 } else { 0.22 }),
                    );
                    if selected {
                        let mark = super::menu::bar_ink(rgb_u8(col, 1.), WHITE);
                        d.push_circle(sx + sw_sz * 0.5, sy + sw_sz * 0.5, sw_sz * 0.18, mark);
                    }
                });
                if cy1 > cy0 {
                    self.ui.hits.push(HitRegion {
                        x: sx,
                        y: cy0,
                        w: sw_sz,
                        h: cy1 - cy0,
                        action: HitAction::PickColor(id, field, col),
                    });
                }
                sx += sw_sz + gap;
            }
            if allow_chroma {
                let modern = self.canvas.modern_menu;
                let bg = if self.canvas.light {
                    alpha(self.accent, if chroma_on { 0.20 } else { 0.07 })
                } else if chroma_on { self.accent } else { RAISE_2 };
                let radius = if modern { 6. * self.dp } else { 0. };
                self.canvas.push_solid(|d| {
                    d.push_rounded_rect(sx, sy, chroma_w, sw_sz, radius, bg);
                    d.push_rounded_border(
                        sx,
                        sy,
                        chroma_w,
                        sw_sz,
                        radius,
                        chroma_on,
                        if chroma_on { WHITE } else { LINE_2 },
                    );
                });
                self.canvas.text_centered_in(
                    sx,
                    sy,
                    chroma_w,
                    sw_sz,
                    11.0 * self.dp,
                    true,
                    modern,
                    "RGB",
                    if chroma_on && self.canvas.light { self.accent }
                    else if chroma_on { super::menu::bar_ink(self.accent, WHITE) } else { INK_2 },
                    false,
                );
                if cy1 > cy0 {
                    self.ui.hits.push(HitRegion {
                        x: sx,
                        y: cy0,
                        w: chroma_w,
                        h: cy1 - cy0,
                        action: HitAction::ToggleChroma(id),
                    });
                }
            }
        }
        y + rh
    }
}
