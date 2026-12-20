use super::{DARK_INK, HitAction, HitRegion, OverlayInput, OverlayUiState, WHITE, infer_anchor, resolve_hud_pos};
use super::canvas::Canvas;
use crate::overlay_state::{ModConfig, ModId, OverlayMode, OverlayRuntime};

pub(super) const MIN_SCALE: f32 = 0.4;
pub(super) const MAX_SCALE: f32 = 4.;
const MIN_STRETCH: f32 = 0.25;
const MAX_STRETCH: f32 = 5.;

#[derive(Clone, Debug)]
pub struct HudResize {
    id: ModId,
    start: [f32; 2],
    dir: [f32; 2],
    rect: [f32; 4],
    original: ModConfig,
}

// A widget may share its first batch with the previous widget. Transform only
// the new vertices, including text, and keep the hit rectangle in lockstep.
pub(super) fn fit_widget(
    canvas: &mut Canvas<'_>,
    batch: usize,
    vertex: usize,
    rect: &mut (ModId, f32, f32, f32, f32),
    cfg: &ModConfig,
    w: f32,
    h: f32,
) {
    let (_, x, y, ww, hh) = *rect;
    if cfg.stretch == [1., 1.] && ww <= w && hh <= h {
        return;
    }
    let [sx, sy] = cfg.stretch.map(|v| v.clamp(MIN_STRETCH, MAX_STRETCH));
    let fit = (w / (ww * sx)).min(h / (hh * sy)).min(1.);
    let (sx, sy) = (sx * fit, sy * fit);
    let (nw, nh) = (ww * sx, hh * sy);
    let (nx, ny) = resolve_hud_pos(cfg, nw, nh, w, h);
    for (i, (_, list)) in canvas.batches.batches[batch..].iter_mut().enumerate() {
        let start = if i == 0 { vertex } else { 0 };
        for v in &mut list.vertices[start..] {
            v.pos = [nx + (v.pos[0] - x) * sx, ny + (v.pos[1] - y) * sy];
        }
    }
    *rect = (rect.0, nx, ny, nw, nh);
}

/// Button and wheel increments keep the independent horizontal/vertical stretch.
pub(super) fn nudge(rt: &mut OverlayRuntime, id: ModId, direction: i8, now: f64) {
    let cfg = rt.store.profile_mut().get_mut(id);
    if cfg.locked { return; }
    let next = ((cfg.scale * 20.).round() + direction.signum() as f32) / 20.;
    cfg.scale = next.clamp(MIN_SCALE, MAX_SCALE);
    rt.editing_selected = Some(id);
    rt.mark_changed(now);
}

pub(super) fn handles(
    c: &mut Canvas<'_>,
    ui: &mut OverlayUiState,
    id: ModId,
    [x, y, w, h]: [f32; 4],
    [screen_width_px, screen_height_px]: [f32; 2],
    [mx, my]: [f32; 2],
    pad: f32,
    dp: f32,
    tint: [f32; 4],
) {
    let size = (9. * dp).round().max(6.);
    let directions = [(-1,0),(1,0),(0,-1),(0,1),(-1,-1),(1,-1),(-1,1),(1,1)];
    for (index, (a, b)) in directions.into_iter().enumerate() {
        let cx = (x + w * 0.5 + (w * 0.5 + pad) * a as f32)
            .round()
            .clamp(size * 0.5, (screen_width_px - size * 0.5).max(size * 0.5));
        let cy = (y + h * 0.5 + (h * 0.5 + pad) * b as f32)
            .round()
            .clamp(size * 0.5, (screen_height_px - size * 0.5).max(size * 0.5));
        let hit = (10. * dp).max(6.);
        let hit_x = hit.min((w + 2. * pad) * 0.23);
        let hit_y = hit.min((h + 2. * pad) * 0.23);
        let left = (cx - hit_x).max(0.);
        let top = (cy - hit_y).max(0.);
        let r = HitRegion {
            x: left,
            y: top,
            w: (cx + hit_x).min(screen_width_px) - left,
            h: (cy + hit_y).min(screen_height_px) - top,
            action: HitAction::ResizeHud(id, a, b),
        };
        let over = ui.motion.editor_hover(9 + index, r.contains(mx, my));
        let corner = a != 0 && b != 0;
        let radius = size * (if corner { 0.53 } else { 0.42 }) + 1.5 * dp * over;
        c.push_solid(|d| {
            if over > 0.005 {
                d.push_circle(cx,cy,radius + 4.*dp,super::motion::alpha(tint,0.22*over));
            }
            d.push_circle(cx,cy,radius + 1.,DARK_INK);
            d.push_circle(cx,cy,radius,super::motion::mix(tint,WHITE,over));
            if !corner {
                d.push_circle(cx,cy,radius*0.49,DARK_INK);
            }
        });
        ui.hits.push(r);
    }
}

pub(super) fn start(rt: &mut OverlayRuntime, inp: &OverlayInput<'_>, id: ModId, dx: i8, dy: i8) {
    let cfg = rt.store.profile().get(id);
    if cfg.locked || rt.mode != OverlayMode::HudEditor {
        return;
    }
    if let Some(&(_, x, y, w, h)) = rt.hud_rects.iter().find(|r| r.0 == id) {
        rt.resizing_hud = Some(HudResize {
            id,
            dir: [dx as f32, dy as f32],
            start: [inp.mouse_x, inp.mouse_y],
            rect: [x, y, w, h],
            original: cfg.clone(),
        });
        rt.dragging_hud = None;
        rt.active_guides.clear();
        rt.invalidate();
    }
}

pub(super) fn update(rt: &mut OverlayRuntime, inp: &OverlayInput<'_>) {
    let drag = rt.resizing_hud.as_ref().unwrap();
    let cfg = rt.store.profile_mut().get_mut(drag.id);
    if inp.escape_pressed {
        *cfg = drag.original.clone();
        rt.resizing_hud = None;
        rt.mark_changed(inp.now_secs);
        return;
    }
    if (!inp.left_down && !inp.left_released) || cfg.locked || inp.display_width == 0 || inp.display_height == 0 {
        rt.resizing_hud = None;
        rt.invalidate();
        return;
    }
    let [x, y, w, h] = drag.rect;
    let [dx, dy] = drag.dir;
    let (screen_width_px, screen_height_px) = (inp.display_width as f32, inp.display_height as f32);
    let dw = dx * (inp.mouse_x - drag.start[0]);
    let dh = dy * (inp.mouse_y - drag.start[1]);
    let max_w = if dx < 0. { x + w } else { screen_width_px - x };
    let max_h = if dy < 0. { y + h } else { screen_height_px - y };
    let base = &drag.original;
    let scale = base.scale.clamp(MIN_SCALE, MAX_SCALE);
    let stretch = base.stretch.map(|s| s.clamp(MIN_STRETCH, MAX_STRETCH));
    let mut next = stretch;
    let mut factor = 1.;
    if dx != 0. && dy != 0. {
        // Project motion onto the diagonal, with the opposite corner fixed.
        let f = 1. + (dw * w + dh * h) / (w * w + h * h);
        factor = f.min(max_w / w).min(max_h / h).clamp(MIN_SCALE / scale, MAX_SCALE / scale);
    } else if dx != 0. {
        next[0] = (stretch[0] * (w + dw).min(max_w) / w).clamp(MIN_STRETCH, MAX_STRETCH);
    } else {
        next[1] = (stretch[1] * (h + dh).min(max_h) / h).clamp(MIN_STRETCH, MAX_STRETCH);
    }
    let nw = w * factor * next[0] / stretch[0];
    let nh = h * factor * next[1] / stretch[1];
    let nx = if dx < 0. { x + w - nw } else { x };
    let ny = if dy < 0. { y + h - nh } else { y };
    let new_scale = scale * factor;
    let changed = cfg.scale != new_scale || cfg.stretch != next;
    if changed {
        cfg.stretch = next;
        cfg.scale = new_scale;
        cfg.x = (nx / screen_width_px).clamp(0., 1.);
        cfg.y = (ny / screen_height_px).clamp(0., 1.);
        cfg.anchor = infer_anchor(nx, ny, nw, nh, screen_width_px, screen_height_px);
        rt.mark_changed(inp.now_secs);
    }
    if inp.left_released {
        rt.resizing_hud = None;
        rt.invalidate();
    }
}
