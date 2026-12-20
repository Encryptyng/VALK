//! The UI supplies the actual button bounds every frame. Snow is paint-only.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Ledge {
    id: Id,
    rect: Rect,
    depth: f32,
    shake: bool,
}

fn targets() -> Id {
    Id::new("winter-ledges")
}

pub(super) fn begin(ctx: &Context, enabled: bool) {
    ctx.data_mut(|d| d.insert_temp(targets(), enabled));
}

pub(super) fn button(ui: &Ui, response: &Response, rect: Rect, depth: f32) {
    ledge(ui, response.id, rect, depth, response.clicked());
}

pub(super) fn ledge(ui: &Ui, id: Id, rect: Rect, depth: f32, shake: bool) {
    if !ui
        .ctx()
        .data(|d| d.get_temp::<bool>(targets()).unwrap_or_default())
        || ui.layer_id().order != Order::Background
    {
        return;
    }
    let clip = ui.clip_rect();
    if rect.top() - depth < clip.top() || rect.top() + 4. > clip.bottom() {
        return;
    }
    ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Ledge>>(targets())
            .push(Ledge {
                id,
                rect,
                depth,
                shake,
            })
    });
}

// A shallow height field in button-local coordinates survives moves and window resizing.
struct Drift {
    snow: Vec<f32>,
    peak: Vec<f32>,
}
impl Drift {
    fn new(surface: Ledge) -> Self {
        let n = (surface.rect.width() / 3.).ceil().clamp(16., 560.) as usize;
        let phase = (surface.id.value() % 1000) as f32 * 0.00628;
        let peak: Vec<_> = (0..=n)
            .map(|i| {
                let x = i as f32 * 3.;
                let edge = (i.min(n - i) as f32 / 3.).min(1.).sqrt();
                edge * (0.68
                    + 0.18 * (phase + x * 0.076).sin()
                    + 0.11 * (phase * 1.6 + x * 0.167).sin()
                    + 0.03 * (x * 0.43).cos())
            })
            .collect();
        Self {
            snow: peak.iter().map(|h| h * 0.22).collect(),
            peak,
        }
    }

    fn land(&mut self, u: f32, size: f32) {
        let center = u * (self.snow.len() - 1) as f32;
        let radius = 4. + size * 2.;
        let first = (center - radius).max(0.) as usize;
        let end = ((center + radius).ceil() as usize).min(self.snow.len());
        for i in first..end {
            let d = (i as f32 - center) / radius;
            let falloff = (1. - d * d).max(0.);
            self.snow[i] =
                (self.snow[i] + falloff * falloff * (0.075 + 0.07 * size)).min(self.peak[i]);
        }
    }

    fn paint(&self, mesh: &mut Mesh, ledge: Ledge, still: bool) {
        let snow = if still { &self.peak } else { &self.snow };
        let r = ledge.rect;
        for (i, &sample) in snow.iter().enumerate() {
            let u = i as f32 / (snow.len() - 1) as f32;
            let x = r.left() + 3. + u * (r.width() - 6.);
            let height = sample * ledge.depth;
            let lip = (height * 0.59).min(2.6) * (1.0 + 0.34 * (u * r.width() * 0.27).sin());
            let top = r.top() - height;
            let bottom = r.top() + lip;
            let alpha = (height * 1.4).min(1.);
            let idx = mesh.vertices.len() as u32;
            for (y, color) in [
                (top - 0.8, Color32::TRANSPARENT),
                (top, Color32::WHITE),
                (top + height * 0.52, Color32::from_rgb(231, 249, 255)),
                (bottom, Color32::from_rgb(151, 207, 242)),
                (bottom + 0.8, rgba(28, 78, 129, 117)),
                (bottom + 2.5, Color32::TRANSPARENT),
            ] {
                mesh.colored_vertex(pos2(x, y), color.gamma_multiply(alpha));
            }
            if i > 0 {
                for j in idx..idx + 5 {
                    mesh.add_triangle(j - 6, j - 5, j);
                    mesh.add_triangle(j - 5, j, j + 1);
                }
            }
        }
    }
}

struct Flake {
    pos: Pos2,
    speed: f32,
    phase: f32,
    radius: f32,
}
struct Powder {
    pos: Pos2,
    velocity: Vec2,
    life: f32,
}

#[derive(Default)]
pub(super) struct Snow {
    drifts: HashMap<Id, Drift>,
    flakes: Vec<Flake>,
    powder: Vec<Powder>,
    time: f32,
    seed: u32,
    size: Vec2,
}

fn random(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    (*seed >> 8) as f32 / 16777216.
}

impl Snow {
    fn shake(&mut self, ledge: Ledge) {
        let Some(drift) = self.drifts.get_mut(&ledge.id) else {
            return;
        };
        let spacing = (ledge.rect.width() - 6.) / (drift.snow.len() - 1) as f32;
        for (i, h) in drift.snow.iter_mut().enumerate() {
            if *h > 0.04 && self.powder.len() < 180 {
                self.powder.push(Powder {
                    pos: pos2(
                        ledge.rect.left() + 3. + i as f32 * spacing,
                        ledge.rect.top() - *h * ledge.depth,
                    ),
                    velocity: vec2(
                        (random(&mut self.seed) - 0.5) * 148.,
                        -35. - random(&mut self.seed) * 83.,
                    ),
                    life: 0.33 + random(&mut self.seed) * 0.36,
                });
            }
            *h = 0.;
        }
    }

    fn step(&mut self, size: Vec2, ledges: &[Ledge], dt: f32) {
        if self.size != size {
            self.size = size;
            self.flakes.clear();
            self.powder.clear();
            let count = (size.x * size.y / 4100.).clamp(92., 480.) as usize;
            for _ in 0..count {
                let depth = random(&mut self.seed);
                self.flakes.push(Flake {
                    pos: pos2(
                        random(&mut self.seed) * size.x,
                        random(&mut self.seed) * size.y,
                    ),
                    speed: 42. + depth * 106.,
                    radius: 0.68 + depth.powi(3) * 2.1,
                    phase: random(&mut self.seed) * std::f32::consts::TAU,
                });
            }
        }
        for &s in ledges {
            self.drifts.entry(s.id).or_insert_with(|| Drift::new(s));
            if s.shake && dt > 0. {
                self.shake(s);
            }
        }
        if dt <= 0. {
            // A launch or focus loss may suspend the simulation immediately after a click.
            self.powder.clear();
            return;
        }
        self.time += dt;
        let wind = 9. + 16. * (self.time * 0.52).sin();
        for f in &mut self.flakes {
            let prev = f.pos.y;
            f.pos.y += dt * f.speed;
            f.pos.x = (f.pos.x + dt * (wind + 23. * (self.time * 1.5 + f.phase).sin()))
                .rem_euclid(size.x);
            let mut landed = false;
            for s in ledges {
                if prev > s.rect.top()
                    || f.pos.y + f.radius < s.rect.top() - s.depth
                    || f.pos.x < s.rect.left() + 3.
                    || f.pos.x > s.rect.right() - 3.
                {
                    continue;
                }
                let drift = self.drifts.get_mut(&s.id).unwrap();
                let u = (f.pos.x - s.rect.left() - 3.) / (s.rect.width() - 6.);
                let i = (u * (drift.snow.len() - 1) as f32).round() as usize;
                let top = s.rect.top() - drift.snow[i] * s.depth;
                // Once the cap is full, let incoming flakes drift past in front.
                if drift.snow[i] < drift.peak[i]
                    && prev + f.radius <= top
                    && f.pos.y + f.radius >= top
                {
                    drift.land(u, f.radius);
                    landed = true;
                    break;
                }
            }
            if landed || f.pos.y > size.y + 4. {
                f.pos = pos2(
                    random(&mut self.seed) * size.x,
                    -4. - random(&mut self.seed) * 28.,
                );
            }
        }
        self.powder.retain_mut(|f| {
            f.velocity.y += 440. * dt;
            f.pos += f.velocity * dt;
            f.life -= dt;
            f.life > 0.
        });
    }

    pub(super) fn paint(&mut self, ui: &Ui, dt: f32, still: bool, home: bool, centered: bool) {
        let mut ledges = ui
            .ctx()
            .data_mut(|d| d.remove_temp::<Vec<Ledge>>(targets()))
            .unwrap_or_default();
        ledges.sort_unstable_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
        self.step(ui.max_rect().size(), &ledges, dt);
        let bounds = ui.max_rect();
        let painter = ui.painter();
        let mut mesh = Mesh::default();
        for &s in &ledges {
            self.drifts[&s.id].paint(&mut mesh, s, still);
        }
        painter.add(Shape::mesh(mesh));
        let bottom = if centered { 78. } else { super::home::cards_inset(self.size.x, self.size.y) + 4. };
        for f in &self.flakes {
            if f.pos.y < 73. || f.pos.y > self.size.y - bottom || ledges.iter().any(|s| s.rect.expand(3.).contains(f.pos)) {
                continue;
            }
            let radius = f.radius;
            let mut alpha = (50. + radius * 72.).min(235.);
            let size = self.size;
            let title = if centered {
                (f.pos.x - bounds.center().x).abs() < 175. && f.pos.y > size.y * 0.59
            } else {
                f.pos.x < size.x * 0.48 && (f.pos.y - size.y * 0.48).abs() < size.y * 0.18
            };
            if !home || title {
                alpha *= if home { 0.12 } else { 0.16 };
            }
            // Fade into the protected titlebar and shortcut margins.
            alpha *= ((f.pos.y - 73.).min(size.y - 78. - f.pos.y) / 40.).clamp(0., 1.);
            if home && radius > 2.58 && f.pos.y > 70. && !title {
                // A few close crystals tumble in the foreground.
                let angle = f.phase + self.time * 0.55;
                for i in 0..3 {
                    let ray = Vec2::angled(angle + i as f32 * std::f32::consts::FRAC_PI_3)
                        * radius
                        * 1.72;
                    painter.line_segment(
                        [f.pos - ray, f.pos + ray],
                        Stroke::new(1.05_f32, rgba(218, 244, 255, (alpha * 0.84) as u8)),
                    );
                }
                painter.circle_filled(f.pos, 1.35, rgba(255,255,255,alpha as u8));
            } else {
                painter.circle_filled(f.pos, radius, rgba(237, 249, 255, alpha as u8));
            }
        }
        if still {
            return;
        }
        for f in &self.powder {
            painter.circle_filled(
                f.pos,
                1.65,
                rgba(230, 247, 255, (f.life * 520.).min(255.) as u8),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ledge_at(id: u64, x: f32) -> Ledge {
        Ledge {
            id: Id::new(id),
            rect: box_at(x, 100., 120., 40.),
            depth: 12.,
            shake: false,
        }
    }

    #[test]
    fn impacts_are_local_capped_and_stay_on_the_button() {
        let size = vec2(850., 540.);
        let mut scene = Snow::default();
        let a = ledge_at(1, 0.);
        let b = ledge_at(2, 180.);
        scene.step(size, &[a, b], 0.);
        let before = scene.drifts[&a.id].snow.clone();
        let other = scene.drifts[&b.id].snow.clone();
        scene.flakes = vec![Flake {
            pos: pos2(60., 94.),
            radius: 1.,
            phase: 0.,
            speed: 130.,
        }];
        scene.step(size, &[a, b], 0.05);
        assert!(scene.drifts[&a.id].snow[20] > before[20]);
        assert_eq!(scene.drifts[&a.id].snow[5], before[5]);
        assert_eq!(scene.drifts[&b.id].snow, other);
        let d = scene.drifts.get_mut(&a.id).unwrap();
        for _ in 0..100 {
            d.land(0.5, 2.);
        }
        assert_eq!(d.snow[20], d.peak[20]);
        assert!(d.snow.iter().zip(&d.peak).all(|(v, max)| v <= max));
        let stored = d.snow.clone();
        scene.step(size, &[], 0.05);
        scene.step(vec2(1180., 740.), &[ledge_at(1, 250.)], 0.);
        assert_eq!(scene.drifts[&a.id].snow, stored);
    }

    #[test]
    fn paused_snow_stays_still_and_click_scattering_is_bounded() {
        let mut scene = Snow::default();
        let size = vec2(3840., 2160.);
        let mut button = ledge_at(1, 100.);
        scene.step(size, &[button], 0.);
        assert!(scene.flakes.len() <= 670);
        let before = scene.flakes[0].pos;
        let stored = scene.drifts[&button.id].snow.clone();
        button.shake = true;
        scene.step(size, &[button], 0.);
        assert_eq!(scene.flakes[0].pos, before);
        assert_eq!(scene.drifts[&button.id].snow, stored);
        scene.flakes.clear();
        scene.step(size, &[button], 0.01);
        assert!(scene.drifts[&button.id].snow.iter().all(|v| *v == 0.));
        assert!(!scene.powder.is_empty());
        scene.step(size, &[], 0.);
        assert!(scene.powder.is_empty());
        scene.powder.push(Powder {
            pos: Pos2::ZERO,
            velocity: Vec2::ZERO,
            life: 0.6,
        });
        for _ in 0..30 {
            scene.step(size, &[], 0.04);
        }
        assert!(scene.powder.is_empty());
    }
}
