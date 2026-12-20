//! Live HUD widgets. The editor uses the same layout when positioning or previewing a widget.

use super::{
    BAD, ColorPicker, DARK_INK, GOOD, HudLibrary, INK_2, LINE, WARN, WHITE, draw_toast_if_active, library,
    overlay_ui_scale, resize, resolve_hud_pos, studio,
};
use super::canvas::Canvas;
use super::motion::{alpha, mix};
use crate::details::Field;
use crate::modern_font::ModernFontAtlas;
use crate::overlay_state::{
    ModConfig, ModId, OverlayMode, OverlayRuntime, OverlayTelemetry, chroma_rgba, mc_yaw_facing_label,
    pretty_key_name, rgb_u8,
};
use crate::screens::{ScreenDrawBatches, ScreenTexture};
use crate::vanilla_hud::ScaledResolution;

fn widget_text_color(cfg: &ModConfig, elapsed_secs: f64) -> [f32; 4] {
    if cfg.style.chroma { chroma_rgba(elapsed_secs, 1.0) } else { rgb_u8(cfg.style.text_color, 1.0) }
}

/// Builds the live in-game PvP HUD widgets + Custom Crosshair (and optional Right-Shift hint pill).
///
/// Updates `runtime.hud_rects` with exact screen-pixel bounding boxes for HUD Editor dragging/snapping.
pub fn build_overlay_hud_batches(
    runtime: &mut OverlayRuntime,
    tel: &OverlayTelemetry,
    res: ScaledResolution,
    modern_font: Option<&ModernFontAtlas>,
) -> ScreenDrawBatches {
    let screen_width_px = res.display_width.max(1) as f32;
    let screen_height_px = res.display_height.max(1) as f32;
    let dp = overlay_ui_scale(res.display_width, res.display_height);
    let editing = runtime.mode == OverlayMode::HudEditor;
    let (l_cps, r_cps) = runtime.prune_clicks(tel.elapsed_secs);

    let mut canvas = Canvas::new(modern_font);
    runtime.hud_rects.clear();

    // Custom Crosshair (hidden during menu/editor/F3 debug axis crosshair)
    if !runtime.is_open() && !tel.f3_debug_crosshair_active {
        let ch = runtime.store.profile().get(ModId::Crosshair);
        if ch.enabled {
            let col = if ch.style.chroma { chroma_rgba(tel.elapsed_secs, 1.0) } else { rgb_u8(ch.reticle.color, 1.0) };
            studio::reticle(&mut canvas, screen_width_px * 0.5, screen_height_px * 0.5, ch, dp, col);
        }
    }

    // All enabled HUD widgets
    let mut profile_snapshot = std::borrow::Cow::Borrowed(runtime.store.profile());
    if editing && let Some(p) = &runtime.color_picker {
        p.preview(profile_snapshot.to_mut());
    }
    if let Some((id, x, y)) = runtime.hud_library.as_ref().and_then(HudLibrary::placement) {
        let cfg = profile_snapshot.to_mut().get_mut(id);
        cfg.enabled = true;
        if id == ModId::ToggleSprint {
            cfg.hud.show_status_text = true;
        }
        cfg.x = x;
        cfg.y = y;
    }
    for id in ModId::ALL {
        let meta = id.meta();
        if !profile_snapshot.library.includes(id) || !meta.is_hud {
            continue;
        }
        let cfg = profile_snapshot.get(id);
        // Measure hidden widgets with the same text, stretch and fitting as the live HUD.
        let measuring = !library::visible(id, cfg);
        if (measuring && runtime.hud_library.is_none()) || runtime.blocked_reason(id, &tel.server_host).is_some() {
            continue;
        }
        let mut scratch;
        let canvas = if measuring {
            scratch = Canvas::new(modern_font);
            &mut scratch
        } else {
            &mut canvas
        };
        let scale = cfg.scale.clamp(resize::MIN_SCALE, resize::MAX_SCALE) * dp;
        let batch_start = canvas.batches.batches.len().saturating_sub(1);
        let vertex_start = canvas.batches.batches.last().map_or(0, |(_, d)| d.vertices.len());
        let tc = widget_text_color(cfg, tel.elapsed_secs);
        let bg_a = if cfg.style.show_bg { (cfg.style.bg_opacity as f32 / 100.0).clamp(0.0, 0.95) } else { 0.0 };
        let bg_col = rgb_u8(cfg.style.bg_color, bg_a);
        let modern = cfg.style.modern_font && modern_font.is_some();

        let widget = Widget {
            cfg,
            id,
            tel,
            canvas,
            hud_rects: &mut runtime.hud_rects,
            screen_width_px,
            screen_height_px,
            scale,
            tc,
            bg_col,
            modern,
            editing,
        };
        match id {
            ModId::Keystrokes => widget.keystrokes(
                &runtime.key_motion,
                runtime.color_picker.as_ref().is_some_and(ColorPicker::preview_key),
                l_cps,
                r_cps,
            ),
            ModId::Cps => widget.cps(l_cps, r_cps),
            ModId::Fps => widget.fps(),
            ModId::Coordinates => widget.coordinates(),
            ModId::Ping => widget.ping(),
            ModId::Clock => widget.clock(),
            ModId::ToggleSprint => widget.sprint(runtime.sprint_toggled),
            ModId::ItemCounter => widget.counter(),
            ModId::InventoryHud | ModId::PlayerPreview => widget.inventory(),
            ModId::ArmorStatus => widget.armor(),
            ModId::PotionEffects => widget.effects(),
            ModId::ReachCombo => widget.reach_combo(),
            ModId::Crosshair
            | ModId::Zoom
            | ModId::Fullbright
            | ModId::Freelook
            | ModId::ScoreboardTweaks
            | ModId::ItemPhysics
            | ModId::OldAnimations
            | ModId::BlockHighlight
            | ModId::DamageTint
            | ModId::HurtCam
            | ModId::GlintCustomizer
            | ModId::LowFire
            | ModId::FovChanger
            | ModId::Particles
            | ModId::TimeChanger
            | ModId::WeatherChanger
            | ModId::ChatTweaks
            | ModId::ConfirmDisconnect
            | ModId::ScrollableTooltips
            | ModId::Exclusive
            | ModId::SkinLayers | ModId::WavyCapes
            | ModId::GuiBlur
            | ModId::MotionBlur
            | ModId::Skybox
            | ModId::Viewmodel
            | ModId::ColorCorrection
            | ModId::Hotbar
            | ModId::CameraTweaks
            | ModId::Nametags => {}
        }
        if let Some(rect) = runtime.hud_rects.last_mut().filter(|r| r.0 == id) {
            resize::fit_widget(canvas, batch_start, vertex_start, rect, cfg, screen_width_px, screen_height_px);
            if let Some(lib) = runtime.hud_library.as_mut() {
                lib.sizes[id as usize] = [rect.3, rect.4];
            }
            if measuring {
                runtime.hud_rects.pop();
            }
        }
    }

    // Subtle bottom-right hint pill when playing (until closed or disabled in preferences)
    if !runtime.is_open() && runtime.store.prefs.show_hint_pill && !runtime.has_opened_once {
        let key_lbl = pretty_key_name(&runtime.store.keybinds.open_menu);
        let hint_txt = format!("Press {key_lbl} for Valk Mods");
        let px = 12.5 * dp;
        let modern = modern_font.is_some();
        let tw = canvas.measure(px, false, modern, &hint_txt);
        let pw = tw + 22.0 * dp;
        let ph = 28.0 * dp;
        let hx = screen_width_px - pw - 14.0 * dp;
        let mut hy = screen_height_px - ph - 14.0 * dp;
        if let Some(&(_, _, y, _, _)) = runtime.hud_rects.iter().find(|&&(id, x, y, w, h)| {
            id == ModId::ItemCounter && x < hx + pw && x + w > hx && y < hy + ph && y + h > hy
        }) {
            hy = (y - ph - 6. * dp).max(0.);
        }
        canvas.push_solid(|d| {
            d.push_rounded_rect(hx, hy, pw, ph, ph * 0.5, [0.039, 0.051, 0.078, 0.70]);
            d.push_rounded_border(hx, hy, pw, ph, ph * 0.5, false, LINE);
        });
        canvas.text_centered_in(hx, hy, pw, ph, px, false, modern, &hint_txt, INK_2, false);
    }

    // Toast banner while playing (e.g. "Freelook is blocked on hypixel.net")
    if !runtime.is_open() {
        draw_toast_if_active(&mut canvas, runtime, tel.elapsed_secs, screen_width_px, screen_height_px, dp);
    }

    canvas.finish()
}

/// Inputs for one widget. Drawing and library measurement use this same path.
struct Widget<'a, 'font> {
    cfg: &'a ModConfig,
    tel: &'a OverlayTelemetry,
    id: ModId,
    canvas: &'a mut Canvas<'font>,
    hud_rects: &'a mut Vec<(ModId, f32, f32, f32, f32)>,
    screen_width_px: f32,
    screen_height_px: f32,
    scale: f32,
    tc: [f32; 4],
    bg_col: [f32; 4],
    modern: bool,
    editing: bool,
}

impl Widget<'_, '_> {
    /// Standard one- or two-line text widgets share their measurement and styling.
    fn pill(self, line1: &str, line2: Option<&str>, tc: [f32; 4]) {
        let Self { canvas, hud_rects, id, cfg, scale, modern, bg_col, screen_width_px, screen_height_px, .. } = self;
        let px = (if modern { 14.0 } else { 15.0 }) * scale * cfg.text_scale();
        let pad_y = cfg.val(Field::Padding) as f32 * scale;
        let pad_x = 1.5 * pad_y;
        let w1 = canvas.measure(px, true, modern, line1);
        let w2 = line2.map(|s| canvas.measure(px * 0.9, false, modern, s)).unwrap_or(0.0);
        let lh1 = if modern && let Some(mf) = canvas.modern_font { mf.line_height_px(px) } else { px };
        let lh2 = if line2.is_some() { lh1 * 0.92 + 4.0 * scale } else { 0.0 };
        let w = pad_x * 2.0 + w1.max(w2);
        let h = pad_y * 2.0 + lh1 + lh2;
        let (x, y) = resolve_hud_pos(cfg, w, h, screen_width_px, screen_height_px);
        hud_rects.push((id, x, y, w, h));
        studio::backdrop(canvas, cfg, [x, y, w, h], scale, bg_col);
        let align = cfg.val(Field::Align) as f32 * 0.5;
        canvas.text(x + pad_x + align * (w2 - w1).max(0.), y + pad_y, px, true, modern, line1, tc, cfg.style.text_shadow);
        if let Some(l2) = line2 {
            let dim = [tc[0], tc[1], tc[2], tc[3] * 0.65];
            canvas.text(
                x + pad_x + align * (w1 - w2).max(0.),
                y + pad_y + lh1 + 4.0 * scale,
                px * 0.9,
                false,
                modern,
                l2,
                dim,
                cfg.style.text_shadow,
            );
        }
    }

    fn keystrokes(self, key_motion: &[f32; 13], preview_key: bool, l_cps: usize, r_cps: usize) {
        let Self {
            canvas,
            hud_rects,
            id,
            cfg,
            tel,
            scale,
            modern,
            tc,
            bg_col,
            screen_width_px,
            screen_height_px,
            editing,
            ..
        } = self;
        let cell = cfg.val(Field::KeySize) as f32 * scale;
        let gap = cfg.val(Field::Gap) as f32 * scale;
        let extra = cfg.keystrokes.keys.len().min(6);
        let total_w = cell * 3.0 + gap * 2.0;
        let mouse_h = if cfg.keystrokes.show_mouse { 34.0 * scale } else { 0.0 };
        let space_h = if cfg.keystrokes.show_space { 16.0 * scale } else { 0.0 };
        let mut total_h = cell * 2.0 + gap + extra.div_ceil(3) as f32 * (cell + gap);
        if cfg.keystrokes.show_mouse {
            total_h += gap + mouse_h;
        }
        if cfg.keystrokes.show_space {
            total_h += gap + space_h;
        }
        let (x, y) = resolve_hud_pos(cfg, total_w, total_h, screen_width_px, screen_height_px);
        hud_rects.push((id, x, y, total_w, total_h));
        let press_col = rgb_u8(cfg.keystrokes.press_color, 0.92);
        let font_px = 15.0 * scale * cfg.text_scale();

        let draw_key = |c: &mut Canvas<'_>,
                        kx: f32,
                        ky: f32,
                        kw: f32,
                        kh: f32,
                        label: &str,
                        sub: Option<&str>,
                        down: bool,
                        motion: Option<usize>| {
            let i = match label {
                "W" => 0,
                "A" => 1,
                "S" => 2,
                "D" => 3,
                "LMB" => 4,
                "RMB" => 5,
                _ => 6,
            };
            let t = key_motion[motion.unwrap_or(i)];
            let press = if down { 0.72 + 0.28 * t } else { 0.44 * t };
            let inset = t * 1.35 * scale;
            let (kx, ky, kw, kh) = (kx + inset, ky + inset, kw - inset * 2.0, kh - inset * 2.0);
            let fill = mix(bg_col, press_col, press);
            let fg = if press > 0.49 && press_col[0] * 0.3 + press_col[1] * 0.6 + press_col[2] * 0.1 > 0.54 {
                DARK_INK
            } else {
                tc
            };
            let draw_shadow = !down && cfg.style.text_shadow;
            studio::backdrop(c, cfg, [kx, ky, kw, kh], scale, fill);
            if let Some(sub_txt) = sub {
                c.text_centered_in(
                    kx,
                    ky + 3.0 * scale,
                    kw,
                    kh * 0.52,
                    12.5 * scale * cfg.text_scale(),
                    true,
                    modern,
                    label,
                    fg,
                    draw_shadow,
                );
                let dim_fg = [fg[0], fg[1], fg[2], fg[3] * 0.78];
                c.text_centered_in(
                    kx,
                    ky + kh * 0.50,
                    kw,
                    kh * 0.44,
                    9.5 * scale,
                    false,
                    modern,
                    sub_txt,
                    dim_fg,
                    draw_shadow,
                );
            } else if !label.is_empty() {
                let fit = font_px * ((kw - 4. * scale) / c.measure(font_px, true, modern, label).max(1.)).min(1.);
                c.text_centered_in(kx, ky, kw, kh, fit, true, modern, label, fg, draw_shadow);
            } else {
                // Spacebar indicator bar
                let bar_w = kw * 0.44;
                let bar_h = (2.2 * scale).max(1.5);
                let bar_col = [fg[0], fg[1], fg[2], fg[3] * 0.85];
                c.push_solid(|d| {
                    d.push_rounded_rect(
                        kx + (kw - bar_w) * 0.5,
                        ky + (kh - bar_h) * 0.5,
                        bar_w,
                        bar_h,
                        bar_h * 0.5,
                        bar_col,
                    );
                });
            }
        };

        let preview_key = editing && preview_key;
        draw_key(canvas, x + cell + gap, y, cell, cell, "W", None, tel.key_w || preview_key, None);
        let row2 = y + cell + gap;
        draw_key(canvas, x, row2, cell, cell, "A", None, tel.key_a, None);
        draw_key(canvas, x + cell + gap, row2, cell, cell, "S", None, tel.key_s, None);
        draw_key(canvas, x + (cell + gap) * 2.0, row2, cell, cell, "D", None, tel.key_d, None);

        let mut cur_y = row2 + cell;
        if cfg.keystrokes.show_mouse {
            cur_y += gap;
            let mw = (total_w - gap) * 0.5;
            let l_sub = cfg.keystrokes.show_cps.then(|| format!("{l_cps} CPS"));
            let r_sub = cfg.keystrokes.show_cps.then(|| format!("{r_cps} CPS"));
            draw_key(canvas, x, cur_y, mw, mouse_h, "LMB", l_sub.as_deref(), tel.key_lmb, None);
            draw_key(canvas, x + mw + gap, cur_y, mw, mouse_h, "RMB", r_sub.as_deref(), tel.key_rmb, None);
            cur_y += mouse_h;
        }
        if cfg.keystrokes.show_space {
            cur_y += gap;
            draw_key(canvas, x, cur_y, total_w, space_h, "", None, tel.key_space, None);
        }
        for (i, key) in cfg.keystrokes.keys.iter().take(6).enumerate() {
            let label = crate::overlay_state::pretty_key_name(key);
            let row_size = (extra - (i / 3) * 3).min(3);
            let step = (total_w + gap) / row_size as f32;
            draw_key(
                canvas,
                x + step * (i % 3) as f32,
                y + total_h - cell - (extra.div_ceil(3) - 1 - i / 3) as f32 * (cell + gap),
                step - gap,
                cell,
                &label,
                None,
                tel.extra_keys[i],
                Some(i + 7),
            );
        }
    }

    fn cps(self, l_cps: usize, r_cps: usize) {
        let Self { cfg, tc, .. } = self;
        let prefix = if cfg.hud.show_label {
            format!("{} ", if cfg.hud.caption.is_empty() { "CPS" } else { cfg.hud.caption.as_str() })
        } else {
            String::new()
        };
        let stacked = cfg.hud.cps_both_buttons && cfg.val(Field::Vertical) != 0;
        let text = if stacked {
            format!("{prefix}L {l_cps}")
        } else if cfg.hud.cps_both_buttons {
            format!("{prefix}{l_cps} | {r_cps}")
        } else {
            format!("{prefix}{l_cps}")
        };
        let second = stacked.then(|| format!("{prefix}R {r_cps}"));
        self.pill(&text, second.as_deref(), tc);
    }

    fn fps(self) {
        let Self { cfg, tel, tc, .. } = self;
        let fps_i = tel.fps.round().max(0.0) as u32;
        let tc = if fps_i < cfg.val(Field::LowFps) as u32 { BAD } else { tc };
        let text = if cfg.hud.show_label { format!("FPS {fps_i}") } else { format!("{fps_i}") };
        self.pill(&text, None, tc);
    }

    fn coordinates(self) {
        let Self { cfg, tel, tc, .. } = self;
        let line1 = if cfg.hud.decimals == 0 {
            format!("XYZ {} / {} / {}", tel.pos_x.floor() as i32, tel.pos_y.floor() as i32, tel.pos_z.floor() as i32)
        } else {
            format!("XYZ {:.1} / {:.1} / {:.1}", tel.pos_x, tel.pos_y, tel.pos_z)
        };
        let line2 = cfg.hud.show_facing.then(|| format!("Facing {}", mc_yaw_facing_label(tel.yaw_deg)));
        self.pill(&line1, line2.as_deref(), tc);
    }

    fn ping(self) {
        let Self { cfg, tel, tc, .. } = self;
        let ping = tel.ping_ms.max(0);
        let tc = if cfg.val(Field::HighPing) > 0 && ping as i32 > cfg.val(Field::HighPing) as i32 { BAD } else { tc };
        let text = if cfg.hud.show_label { format!("Ping {ping} ms") } else { format!("{ping} ms") };
        self.pill(&text, None, tc);
    }

    fn clock(self) {
        let Self { cfg, tel, tc, .. } = self;
        let (h_str, suffix) = if cfg.hud.clock_24h {
            (format!("{:02}", tel.local_hour), "")
        } else {
            let suf = if tel.local_hour >= 12 { " PM" } else { " AM" };
            let h12 = match tel.local_hour % 12 {
                0 => 12,
                v => v,
            };
            (format!("{h12}"), suf)
        };
        let text = if cfg.hud.clock_seconds {
            format!("{h_str}:{:02}:{:02}{suffix}", tel.local_min, tel.local_sec)
        } else {
            format!("{h_str}:{:02}{suffix}", tel.local_min)
        };
        self.pill(&text, None, tc);
    }

    fn sprint(self, sprint_toggled: bool) {
        let Self { cfg, tel, tc, editing, .. } = self;
        let live_txt = if sprint_toggled {
            Some("[Sprinting (Toggled)]")
        } else if tel.sprinting_vanilla {
            Some("[Sprinting (Vanilla)]")
        } else {
            None
        };
        if cfg.hud.show_status_text || editing {
            if let Some(txt) = live_txt {
                self.pill(txt, None, tc);
            } else if editing {
                let ghost_tc = [tc[0], tc[1], tc[2], 0.45];
                self.pill("[Sprinting (Toggled)]", None, ghost_tc);
            }
        }
    }

    fn counter(self) {
        let Self {
            canvas,
            hud_rects,
            id,
            cfg,
            tel,
            scale,
            modern,
            tc,
            bg_col,
            screen_width_px,
            screen_height_px,
            editing,
            ..
        } = self;
        let vertical = cfg.mode == 1;
        let filter = |&(_, count): &(usize, &u16)| editing || cfg.val(Field::HideZero) == 0 || *count > 0;
        let items = tel.resource_counts.iter().enumerate().take(cfg.hud.counter_items.len()).filter(filter);
        let n = items.clone().count() as f32;
        if n == 0. {
            return;
        }
        let pad = cfg.val(Field::Padding) as f32 * scale * 0.5;
        let step = 46. + (cfg.text_scale() - 1.).max(0.) * 24.;
        let w = 2. * pad + step * if vertical { 1. } else { n } * scale;
        let h = 2. * pad + 20. * if vertical { n } else { 1. } * scale;
        let (x, y) = resolve_hud_pos(cfg, w, h, screen_width_px, screen_height_px);
        hud_rects.push((id, x, y, w, h));
        studio::backdrop(canvas, cfg, [x, y, w, h], scale, bg_col);
        for (j, (i, &count)) in items.enumerate() {
            let sx = x + pad + if vertical { 0. } else { j as f32 * step * scale };
            let sy = y + pad + 2. * scale + if vertical { j as f32 * 20. * scale } else { 0. };
            // Center each icon and value as a unit without moving the widget when the
            // count gains a digit. Keep enough room for five-digit resource totals.
            let value = count.to_string();
            let size = 8. * scale * cfg.text_scale();
            let icon = tel.counter_icons.get(i).filter(|item| !item.is_empty());
            let prefix = if icon.is_some() { 19. * scale } else { 0. };
            let size = size * ((step * scale - prefix - 2. * scale)
                / canvas.measure(size, false, modern, &value).max(1.)).min(1.);
            let group_w = prefix + canvas.measure(size, false, modern, &value);
            let start = sx + (step * scale - group_w) * 0.5;
            if let Some(item) = icon {
                crate::screens::draw_single_item_with_glint(
                    &mut canvas.batches,
                    (start / scale).round() as i32,
                    (sy / scale).round() as i32,
                    item,
                    scale,
                );
            }
            let color = if cfg.val(Field::LowCount) > 0 && count <= cfg.val(Field::LowCount) as u16 {
                BAD
            } else if count > 0 {
                tc
            } else {
                alpha(tc, if editing { 0.86 } else { 0.55 })
            };
            canvas.text(
                start + prefix,
                sy + 8. * scale - size / 2.,
                size,
                false,
                modern,
                &value,
                color,
                cfg.style.text_shadow,
            );
        }
    }

    fn inventory(self) {
        let Self { canvas, hud_rects, id, cfg, tel, scale, bg_col, screen_width_px, screen_height_px, .. } = self;
        let inv = id == ModId::InventoryHud;
        let pad = cfg.val(Field::Padding) as f32;
        let (w, h) = if inv {
            ((180. + 2. * pad) * scale, (60. + 2. * pad) * scale)
        } else {
            ((52. + 2. * pad) * scale, (88. + 2. * pad) * scale)
        };
        let (x, y) = resolve_hud_pos(cfg, w, h, screen_width_px, screen_height_px);
        hud_rects.push((id, x, y, w, h));
        studio::backdrop(canvas, cfg, [x, y, w, h], scale, bg_col);
        let (x, y) = (x + (pad - 3.) * scale, y + (pad - 3.) * scale);
        if inv {
            for i in 0..27 {
                let sx = x + (4 + 20 * (i % 9)) as f32 * scale;
                let sy = y + (4 + 20 * (i / 9)) as f32 * scale;
                canvas.push_solid(|d| d.push_rect(sx, sy, 18. * scale, 18. * scale, alpha(WHITE, 0.09)));
                if let Some(item) = tel.inventory.get(i) {
                    crate::screens::draw_single_item_with_glint(
                        &mut canvas.batches,
                        (sx / scale).round() as i32 + 1,
                        (sy / scale).round() as i32 + 1,
                        item,
                        scale,
                    );
                }
            }
        }
    }

    fn armor(self) {
        let Self {
            canvas,
            hud_rects,
            id,
            cfg,
            tel,
            scale,
            modern,
            tc,
            bg_col,
            screen_width_px,
            screen_height_px,
            editing,
            ..
        } = self;
        let icons = cfg.val(Field::Icons) != 0;
        let horizontal = cfg.val(Field::Vertical) != 0;
        let bars = cfg.val(Field::Bars) != 0;
        let mut rows = Vec::with_capacity(5);
        for (i, piece) in tel.armor.iter().enumerate() {
            let Some(piece) = piece else { continue };
            let icon = if icons { tel.armor_icons[i].as_ref() } else { None };
            let mut label = if icon.is_some() { String::new() } else { format!("{} ", piece.short_name) };
            label.push_str(&if cfg.hud.armor_show_percent {
                format!("{}%", (piece.durability_frac * 100.).round() as i32)
            } else {
                format!("{}/{}", piece.remaining, piece.max_durability)
            });
            rows.push((label, piece.durability_frac, icon));
        }
        if rows.is_empty() && editing {
            for (s, n) in [("HELM", 100), ("CHEST", 78), ("LEGS", 42), ("BOOTS", 18)] {
                rows.push((format!("{s} {n}%"), n as f32 / 100., None));
            }
        }
        if cfg.val(Field::Held) != 0
            && let Some(icon) = &tel.held_icon
        {
            rows.push(("Hand".to_owned(), 1., Some(icon)));
        }
        if !rows.is_empty() {
            let px = 13. * scale * cfg.text_scale();
            let pad = cfg.val(Field::Padding) as f32 * scale;
            let step = (px + 4. * scale).max(if icons || cfg.val(Field::Held) != 0 { 20. * scale } else { 18. * scale });
            let bar = if bars { 42. * scale } else { 0. };
            let col = rows
                .iter()
                .map(|(label, _, icon)| {
                    canvas.measure(px, true, modern, label) + if icon.is_some() { 20. * scale } else { 0. }
                })
                .fold(0., f32::max)
                + bar;
            let n = rows.len() as f32;
            let w = 2. * pad + if horizontal { n * col + (n - 1.) * 7. * scale } else { col };
            let h = 2. * pad + if horizontal { step } else { step * n };
            let (x, y) = resolve_hud_pos(cfg, w, h, screen_width_px, screen_height_px);
            hud_rects.push((id, x, y, w, h));
            studio::backdrop(canvas, cfg, [x, y, w, h], scale, bg_col);
            for (i, (label, frac, icon)) in rows.into_iter().enumerate() {
                let sx = x + pad + if horizontal { i as f32 * (col + 7. * scale) } else { 0. };
                let sy = y + pad + if horizontal { 0. } else { i as f32 * step };
                let low = cfg.val(Field::Warning) > 0 && frac * 100. <= cfg.val(Field::Warning) as f32;
                let color = if low {
                    BAD
                } else if frac <= 0.45 {
                    WARN
                } else {
                    GOOD
                };
                if let Some(item) = icon {
                    crate::screens::draw_single_item_with_glint(
                        &mut canvas.batches,
                        (sx / scale).round() as i32,
                        ((sy + step / 2.) / scale - 8.).round() as i32,
                        item,
                        scale,
                    );
                }
                let tx = sx + if icon.is_some() { 20. * scale } else { 0. };
                canvas.text(
                    tx,
                    sy + (step - px) * 0.5,
                    px,
                    true,
                    modern,
                    &label,
                    if low { BAD } else { tc },
                    cfg.style.text_shadow,
                );
                if bars && label != "Hand" {
                    let (bx, by) = (sx + col - 34. * scale, sy + step / 2. - 2. * scale);
                    canvas.push_solid(|d| {
                        d.push_rect(bx, by, 34. * scale, 4. * scale, alpha(WHITE, 0.15));
                        d.push_rect(bx, by, 34. * scale * frac.clamp(0., 1.), 4. * scale, color);
                    });
                }
            }
        }
    }

    fn effects(self) {
        let Self {
            canvas,
            hud_rects,
            id,
            cfg,
            tel,
            scale,
            modern,
            tc,
            bg_col,
            screen_width_px,
            screen_height_px,
            editing,
            ..
        } = self;
        let mut rows: Vec<(String, String, [f32; 4], bool)> = Vec::new();
        let mut effects: Vec<_> = tel.potions.iter().collect();
        if cfg.val(Field::Sort) != 0 {
            effects.sort_by_key(|p| p.duration_ticks);
        }
        if cfg.val(Field::Reverse) != 0 {
            effects.reverse();
        }
        let icons = cfg.val(Field::Icons) != 0;
        let indent = if icons { 21. } else { 14. } * scale;
        for pot in &effects {
            let secs = (pot.duration_ticks.max(0) / 20) as u32;
            let time_s = format!("{}:{:02}", secs / 60, secs % 60);
            let lvl = match pot.amplifier {
                0 => "",
                1 => " II",
                2 => " III",
                3 => " IV",
                _ => " V+",
            };
            let low = cfg.val(Field::Countdown) > 0 && secs <= cfg.val(Field::Countdown) as u32;
            rows.push((format!("{}{lvl}", pot.name), time_s, rgb_u8(pot.color_rgb, 1.0), low));
        }
        if rows.is_empty() && editing {
            rows.push(("Speed II".to_owned(), "2:45".to_owned(), [0.49, 0.69, 0.78, 1.0], false));
            rows.push(("Regeneration".to_owned(), "0:08".to_owned(), [0.80, 0.36, 0.67, 1.0], true));
        }
        if !rows.is_empty() {
            let px = 13.0 * scale * cfg.text_scale();
            let pad_y = cfg.val(Field::Padding) as f32 * scale;
            let pad_x = 1.5 * pad_y;
            let row_h = (19.0 * scale).max(px + 4. * scale);
            let mut max_w = 88.0 * scale;
            for (name, ts, _, _) in &rows {
                let rw = indent
                    + canvas.measure(px, true, modern, name)
                    + 12.0 * scale
                    + canvas.measure(px, false, modern, ts);
                max_w = max_w.max(rw);
            }
            let w = pad_x * 2.0 + max_w;
            let h = pad_y * 2.0 + (rows.len() as f32) * row_h;
            let (x, y) = resolve_hud_pos(cfg, w, h, screen_width_px, screen_height_px);
            hud_rects.push((id, x, y, w, h));
            studio::backdrop(canvas, cfg, [x, y, w, h], scale, bg_col);
            let pulse = 0.82 + 0.18 * ((tel.elapsed_secs * 6.0).sin() as f32);
            for (i, (name, ts, dot_c, low)) in rows.iter().enumerate() {
                let ry = y + pad_y + (i as f32) * row_h;
                let effect_id = effects.get(i).map_or(if i == 0 { 1 } else { 10 }, |p| p.id);
                if icons && let Some(idx) = crate::screens::potion_id_to_icon_index(effect_id) {
                    canvas.batches.batch_mut(ScreenTexture::GuiInventory).push_textured_rect(
                        x + pad_x,
                        ry,
                        17. * scale,
                        17. * scale,
                        crate::screens::potion_effect_icon_uv(idx),
                        WHITE,
                    );
                } else {
                    canvas
                        .push_solid(|d| d.push_circle(x + pad_x + 4.0 * scale, ry + row_h * 0.48, 3.8 * scale, *dot_c));
                }
                canvas.text(x + pad_x + indent, ry + 1.0 * scale, px, true, modern, name, tc, cfg.style.text_shadow);
                let tw = canvas.measure(px, false, modern, ts);
                let t_col = if *low { [1.0, 0.48, 0.52, pulse] } else { [tc[0], tc[1], tc[2], 0.78] };
                canvas.text(x + w - pad_x - tw, ry + 1.0 * scale, px, false, modern, ts, t_col, cfg.style.text_shadow);
            }
        }
    }

    fn reach_combo(self) {
        let Self { cfg, tel, tc, .. } = self;
        let reach_txt = if tel.last_reach_age_secs < 4.0 && tel.last_reach_blocks > 0.0 {
            format!("{:.2} blocks", tel.last_reach_blocks)
        } else {
            "0.00 blocks".to_owned()
        };
        let combo_txt = if tel.combo_count > 0 { format!("{} combo", tel.combo_count) } else { "0 combo".to_owned() };
        let (l1, l2) = match (cfg.hud.show_reach, cfg.hud.show_combo) {
            (true, true) => (reach_txt, Some(combo_txt)),
            (true, false) => (reach_txt, None),
            (false, true) => (combo_txt, None),
            (false, false) => ("Reach".to_owned(), None),
        };
        self.pill(&l1, l2.as_deref(), tc);
    }
}
