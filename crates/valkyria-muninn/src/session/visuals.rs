//! Client-side visual options. Never change attack, item use or movement state.
use valkyria_render::{FrameExtras, LineVertex, glint_and_fb_capture::GlintStyle};
use valkyria_ui::overlay_state::{ModConfig, ModId, OverlayProfile};

#[derive(Default)]
pub(super) struct Visuals {
    pub damage: Option<[f32; 4]>,
    pub glint: Option<GlintStyle>,
    highlight: Option<Highlight>,
    pub classic: Classic,
}

#[derive(Default)]
pub(super) struct Classic {
    pub block: bool,
    pub eat: bool,
    pub bow: bool,
    pub rod: bool,
    swing_start: Option<u64>,
}

impl Classic {
    // When using an item the server-side swing can be suppressed. Provide just
    // the local animation, without sending an extra swing or changing swing_ticks.
    pub fn swing(&self, tick: u64, partial: f32, duration: f32, actual: f32) -> f32 {
        if actual > 0. {
            return actual;
        }
        let Some(start) = self.swing_start else {
            return 0.;
        };
        let progress = (tick.saturating_sub(start) as f32 + partial) / duration.max(1.);
        if progress < 1. { progress } else { 0. }
    }
}

impl Visuals {
    pub fn sync(&mut self, profile: &OverlayProfile, elapsed: f64, tick: u64, click: bool) {
        let active = |id| {
            let cfg = profile.get(id);
            cfg.enabled.then_some(cfg)
        };
        self.damage = active(ModId::DamageTint).map(|cfg| cfg.effect_rgba(elapsed));
        self.glint = active(ModId::GlintCustomizer).map(|cfg| GlintStyle {
            rgba: cfg.effect_rgba(elapsed),
            speed: cfg.effects.glint_speed.min(200) as f32 * 0.01,
        });
        self.highlight = active(ModId::BlockHighlight).map(|cfg| Highlight::new(cfg, elapsed));
        if let Some(cfg) = active(ModId::OldAnimations) {
            self.classic.block = cfg.animations.classic_block;
            self.classic.bow = cfg.animations.classic_bow;
            self.classic.eat = cfg.animations.classic_eat;
            self.classic.rod = cfg.animations.classic_rod;
            if click && self.classic.swing_start.is_none_or(|t| tick.saturating_sub(t) >= 3) {
                self.classic.swing_start = Some(tick);
            }
        } else {
            self.classic = Classic::default();
        }
    }

    pub fn draw_selection(&self, frame_extras: &mut FrameExtras) {
        let (Some(highlight), Some(pos)) = (&self.highlight, frame_extras.selected_block) else {
            return;
        };
        let [x, y, z] = [pos.x as f32, pos.y as f32, pos.z as f32];
        let bounds = frame_extras
            .selected_block_bounds
            .take()
            .unwrap_or([x, y, z, x + 1., y + 1., z + 1.]);
        frame_extras.selected_block = None;
        highlight.draw(bounds, frame_extras);
    }
}

struct Highlight {
    line: [f32; 4],
    fill: [f32; 4],
    width: f32,
}

impl Highlight {
    fn new(cfg: &ModConfig, elapsed: f64) -> Self {
        let line = cfg.effect_rgba(elapsed);
        let mut fill = line;
        fill[3] = cfg.effects.fill_opacity.min(100) as f32 * 0.01;
        Self {
            line,
            fill,
            width: cfg.effects.outline_width.clamp(1, 8) as f32 / 128.,
        }
    }

    // Use the existing depth-tested translucent pass. The four edge strips do
    // not overlap each other or the center, even on thin slabs and snow layers.
    fn draw(&self, bounds: [f32; 6], frame_extras: &mut FrameExtras) {
        let lo = [bounds[0] - 0.002, bounds[1] - 0.002, bounds[2] - 0.002];
        let hi = [bounds[3] + 0.002, bounds[4] + 0.002, bounds[5] + 0.002];
        for axis in 0..3 {
            let u = (axis + 1) % 3;
            let v = (axis + 2) % 3;
            let (x0, x1, y0, y1) = (lo[u], hi[u], lo[v], hi[v]);
            let t = self.width.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5);
            for plane in [lo[axis], hi[axis]] {
                let mut rect = |left, right, bottom, top, color: [f32; 4]| {
                    if color[3] <= 0. || left >= right || bottom >= top {
                        return;
                    }
                    let base = frame_extras.sky_world_verts.len() as u32;
                    for (x, y) in [(left, bottom), (right, bottom), (right, top), (left, top)] {
                        let mut pos = [0.; 3];
                        pos[axis] = plane;
                        pos[u] = x;
                        pos[v] = y;
                        frame_extras.sky_world_verts.push(LineVertex { pos, color });
                    }
                    frame_extras.sky_world_indices
                        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                };
                if self.line[3] <= 0. {
                    rect(x0, x1, y0, y1, self.fill);
                    continue;
                }
                rect(x0, x1, y0, y0 + t, self.line);
                rect(x0, x1, y1 - t, y1, self.line);
                rect(x0, x0 + t, y0 + t, y1 - t, self.line);
                rect(x1 - t, x1, y0 + t, y1 - t, self.line);
                rect(x0 + t, x1 - t, y0 + t, y1 - t, self.fill);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thin_face_and_fill_only_highlight() {
        let mut cfg = ModConfig::default_for(ModId::BlockHighlight);
        cfg.effects.outline_width = 8;
        let mut frame = FrameExtras::default();
        let bounds = [1., 2., 3., 2., 2.0625, 4.];
        Highlight::new(&cfg, 0.).draw(bounds, &mut frame);
        assert!(
            frame
                .sky_world_verts
                .iter()
                .all(|v| v.pos[1] >= 1.997 && v.pos[1] <= 2.065)
        );
        assert!(
            frame
                .sky_world_indices
                .iter()
                .all(|&i| (i as usize) < frame.sky_world_verts.len())
        );
        frame.clear_for_reuse();
        cfg.effects.strength = 0;
        Highlight::new(&cfg, 0.).draw(bounds, &mut frame);
        assert_eq!(frame.sky_world_indices.len(), 36);
    }
}
