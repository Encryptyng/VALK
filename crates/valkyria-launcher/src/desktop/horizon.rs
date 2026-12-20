//! A small native landscape for the launcher. Geometry stays in screen space
//! so peaks keep their framing and the disk stays circular on ultrawide monitors.
use super::*;

fn noise(x: f32, seed: u32) -> f32 {
    let at = |i: i32| {
        let v = (i as u32).wrapping_add(seed).wrapping_mul(0x9e3779b9);
        let v = (v ^ (v >> 16)).wrapping_mul(0x85ebca6b);
        ((v ^ (v >> 13)) & 65535) as f32 / 65535. - 0.5
    };
    let i = x.floor() as i32;
    lerp(at(i)..=at(i + 1), x - i as f32)
}

fn ridge(x: f32, points: &[(f32, f32)], seed: u32) -> f32 {
    let i = points
        .partition_point(|p| p.0 < x)
        .clamp(1, points.len() - 1);
    let (a, lo) = points[i - 1];
    let (b, hi) = points[i];
    let t = (x - a) / (b - a);
    let mut y = lerp(lo..=hi, t);
    let mut frequency = 29.;
    let mut amplitude = 0.043;
    for octave in 0..6 {
        y += noise(x * frequency, seed + 23 * octave) * amplitude;
        frequency *= 2.;
        amplitude *= 0.565;
    }
    y
}

fn band(mesh: &mut Mesh, i: u32, x: f32, top: f32, bottom: f32, a: Color32, b: Color32) {
    mesh.colored_vertex(pos2(x, top), a);
    mesh.colored_vertex(pos2(x, bottom), b);
    if i != 0 {
        let v = mesh.vertices.len() as u32 - 4;
        mesh.add_triangle(v, v + 1, v + 2);
        mesh.add_triangle(v + 1, v + 2, v + 3);
    }
}

pub(super) fn draw(p: &Painter, r: Rect, time: f32, shift: Vec2, mix: f32, light: bool) {
    let (w, h) = (r.width(), r.height());
    let small = w < 360.;
    let origin = r.min.to_vec2();
    let c = Color32::from_rgb;
    let tone = |a, b| blend(a, b, mix);
    let night = if light {
        c(229, 230, 252)
    } else {
        c(12, 12, 30)
    };
    let peak = tone(c(158, 135, 255), c(255, 154, 161));
    let horizon = tone(c(220, 178, 255), c(255, 205, 158));
    let dusk = tone(c(70, 62, 155), c(150, 66, 119));
    let deep = if light {
        c(181, 182, 222)
    } else {
        tone(c(18, 19, 51), c(45, 19, 51))
    };
    let moon = pos2(w * 0.733, h * 0.329) - shift * 3.;
    let radius = (h * 0.108).min(w * 0.086);
    let mut sky = Mesh::default();
    let rows = if small { 10 } else { 32 };
    let cols = rows * 2;
    for row in 0..=rows {
        let y = row as f32 / rows as f32;
        for col in 0..=cols {
            let x = col as f32 / cols as f32;
            let pos = pos2(w * x, h * y);
            let d = (pos - moon) / vec2(0.43 * w, 0.42 * h);
            let glow = (-d.length_sq() * 1.7).exp();
            let below = ((-((y - 0.487) * 8.).powi(2)).exp() * glow * 1.35).min(1.);
            let mut ink = blend(night, dusk, glow);
            ink = blend(ink, peak, glow.powi(3) * 0.84);
            ink = blend(ink, horizon, below);
            if light {
                ink = blend(ink, c(249, 242, 255), 0.38);
            }
            sky.colored_vertex(pos, ink);
            if row != 0 && col != 0 {
                let v = row * (cols + 1) + col;
                sky.add_triangle(v - cols - 2, v - cols - 1, v);
                sky.add_triangle(v - cols - 2, v, v - 1);
            }
        }
    }
    sky.translate(origin);
    p.add(Shape::mesh(sky));
    for i in 0..if small { 0 } else { 100 } {
        let x = (i as f32 * 0.618034 + 0.07).fract();
        let y = (noise(i as f32, 63) + 0.5) * 0.45;
        let at = pos2(x * w, y * h) - shift * 4.;
        if at.y < 72. || (at.x < w * 0.43 && at.y > h * 0.23) || at.distance(moon) < radius {
            continue;
        }
        let power =
            (0.62 + 0.32 * (time * 0.92 + i as f32 * 1.3).sin()) * if light { 0.35 } else { 1. };
        let ink = rgba(228, 225, 255, (power * 170.) as u8);
        p.circle_filled(at, if i % 7 == 0 { 1.25 } else { 0.73 }, ink);
        if i % 17 == 0 {
            p.line_segment(
                [at - vec2(3., 0.), at + vec2(3., 0.)],
                Stroke::new(0.7_f32, ink),
            );
            p.line_segment(
                [at - vec2(0., 4.), at + vec2(0., 4.)],
                Stroke::new(0.7_f32, ink),
            );
        }
    }
    let warm = tone(c(243, 236, 255), c(255, 240, 201));
    let moon = moon + origin;
    if !small {
        // Concentric fade with no rectangular shadow seams around the moon.
        let mut halo = Mesh::default();
        for ring in 0..=8 {
            let size = radius * (1. + 0.12 * ring as f32);
            let ink = warm.gamma_multiply(0.42 * (1. - ring as f32 / 8.).powi(3));
            for step in 0..=72 {
                let v = halo.vertices.len() as u32;
                halo.colored_vertex(
                    moon + Vec2::angled(step as f32 * std::f32::consts::TAU / 72.) * size,
                    ink,
                );
                if ring > 0 && step > 0 {
                    halo.add_triangle(v - 74, v - 73, v);
                    halo.add_triangle(v - 74, v, v - 1);
                }
            }
        }
        p.add(Shape::mesh(halo));
    }
    p.circle_filled(moon, radius, warm);
    let layers: [&[(f32, f32)]; 4] = [
        &[
            (-0.2, 0.48),
            (0.31, 0.44),
            (0.41, 0.36),
            (0.46, 0.42),
            (0.58, 0.28),
            (0.64, 0.406),
            (0.7, 0.39),
            (0.79, 0.45),
            (0.89, 0.31),
            (1.2, 0.42),
        ],
        &[
            (-0.2, 0.5),
            (0.36, 0.47),
            (0.49, 0.32),
            (0.56, 0.43),
            (0.61, 0.38),
            (0.73, 0.51),
            (0.84, 0.35),
            (0.932, 0.23),
            (1.2, 0.46),
        ],
        &[
            (-0.2, 0.52),
            (0.34, 0.37),
            (0.52, 0.5),
            (0.57, 0.45),
            (0.68, 0.53),
            (0.77, 0.57),
            (0.96, 0.33),
            (1.2, 0.4),
        ],
        &[
            (-0.2, 0.38),
            (0.25, 0.43),
            (0.43, 0.54),
            (0.51, 0.5),
            (0.6, 0.56),
            (0.76, 0.65),
            (0.93, 0.48),
            (1.2, 0.32),
        ],
    ];
    let mut mountains = Mesh::default();
    for (layer, points) in layers.into_iter().enumerate() {
        let slope = [0.35, 0.62, 0.78, 0.96][layer];
        let base = blend(dusk, deep, slope);
        let depth = (layer + 1) as f32;
        let count = (w as u32).clamp(96, 1920);
        for i in 0..=count {
            let x = i as f32 / count as f32;
            let u = x + shift.x * depth * 0.004;
            let y = ridge(u, points, 512 * layer as u32) + shift.y * depth * 0.003;
            let mist = (-((x - 0.74) * 4.5).powi(2)).exp();
            let rock = blend(base, peak, mist * (1. - slope));
            let ink = blend(rock, deep, (0.68 - x).clamp(0., 0.6));
            let fog = blend(ink, horizon, mist * (1. - slope) * 0.87);
            let v = mountains.vertices.len() as u32;
            for (height, color) in [(y, ink), (y + 0.16, fog), (1., night)] {
                mountains.colored_vertex(pos2(x * w, height * h), color);
            }
            if i > 0 {
                for a in [v, v + 1] {
                    mountains.add_triangle(a - 3, a - 2, a);
                    mountains.add_triangle(a - 2, a + 1, a);
                }
            }
        }
    }
    mountains.translate(origin);
    p.add(Shape::mesh(mountains));
    let mut veil = Mesh::default();
    for (i, (x, a)) in [
        (0., 1.),
        (0.23, 0.95),
        (0.38, 0.75),
        (0.54, 0.19),
        (0.72, 0.),
        (1., 0.14),
    ]
    .into_iter()
    .enumerate()
    {
        let ink = night.gamma_multiply(a);
        band(&mut veil, i as u32, x * w, 0., h, ink, ink);
    }
    veil.translate(origin);
    p.add(Shape::mesh(veil));
    let mut base = Mesh::default();
    for (i, x) in [0., w].into_iter().enumerate() {
        band(
            &mut base,
            i as u32,
            x,
            h * 0.55,
            h,
            Color32::TRANSPARENT,
            night,
        );
    }
    base.translate(origin);
    p.add(Shape::mesh(base));
}
