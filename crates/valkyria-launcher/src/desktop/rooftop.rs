//! Foreground in model units. Its top surface shares the character's hip anchor.
use super::*;

pub(super) fn glow(p: &Painter, c: Pos2, radius: Vec2, rgb: [u8; 3]) {
    let mut m = Mesh::default();
    let ink = |power: f32| {
        Color32::from_rgb_additive(
            (rgb[0] as f32 * power) as u8,
            (rgb[1] as f32 * power) as u8,
            (rgb[2] as f32 * power) as u8,
        )
    };
    let steps = 28;
    for (j, (r, k)) in [(0., 1.), (0.18, 0.78), (0.5, 0.29), (0.8, 0.055), (1., 0.)]
        .into_iter()
        .enumerate()
    {
        for i in 0..steps {
            let d = Vec2::angled(std::f32::consts::TAU * i as f32 / steps as f32);
            m.colored_vertex(c + d * radius * r, ink(k));
            if j > 0 {
                let v = (j as u32 - 1) * steps + i;
                let next = (j as u32 - 1) * steps + (i + 1) % steps;
                m.add_triangle(v, next, v + steps);
                m.add_triangle(next, next + steps, v + steps);
            }
        }
    }
    p.add(Shape::mesh(m));
}

struct Stone<'a> {
    p: &'a Painter,
    at: Pos2,
    s: f32,
}
impl Stone<'_> {
    fn pt(&self, x: f32, y: f32, z: f32) -> Pos2 {
        self.at + vec2(x * 0.81 - z * 0.586, (x * 0.586 + z * 0.81) * 0.154 - y) * self.s
    }
    fn block(&self, [x, y, z]: [f32; 3], [w, h, d]: [f32; 3], colors: [Color32; 3]) {
        let a = self.pt(x, y, z);
        let b = self.pt(x + w, y, z);
        let c = self.pt(x + w, y, z + d);
        let e = self.pt(x, y, z + d);
        let down = vec2(0., h * self.s);
        for (points, color) in [
            ([e, c, c + down, e + down], colors[0]),
            ([b, c, c + down, b + down], colors[1]),
            ([a, b, c, e], colors[2]),
        ] {
            self.p
                .add(Shape::convex_polygon(points.to_vec(), color, Stroke::NONE));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Perch {
    Porch,
    Stone,
    Castle,
    Lake,
    Sakura,
    Dunes,
    Harbor,
    Farm,
    Heartwood,
}

impl Perch {
    pub fn scene(name: &str) -> Self {
        match name {
            "Frost" => Self::Porch,
            "Castle" => Self::Castle,
            "Lake" => Self::Lake,
            "Sakura" => Self::Sakura,
            "Dunes" => Self::Dunes,
            "Harbor" => Self::Harbor,
            "Farm" => Self::Farm,
            "Heartwood" => Self::Heartwood,
            _ => Self::Stone,
        }
    }

    // Seat in viewport coordinates, relative scale, seated yaw and forward lean.
    pub fn pose(self) -> (f32, f32, f32, f32, f32) {
        match self {
            Self::Porch => (0.722, 0.70, 1., -0.63, 0.15),
            Self::Stone => (0.738, 0.72, 0.98, -0.52, 0.10),
            Self::Castle => (0.746, 0.694, 0.95, -0.78, 0.09),
            Self::Lake => (0.725, 0.676, 0.89, -0.92, 0.21),
            Self::Sakura => (0.714, 0.711, 0.94, -0.44, 0.13),
            Self::Dunes => (0.724, 0.74, 0.98, -0.74, 0.22),
            Self::Harbor => (0.706, 0.68, 0.92, -0.83, 0.17),
            Self::Farm => (0.74, 0.705, 0.94, -0.47, 0.08),
            Self::Heartwood => (0.716, 0.694, 0.93, -0.89, 0.2),
        }
    }

}

fn rgb24(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
impl Stone<'_> {
    fn cube(&self, at: [f32; 3], size: [f32; 3], c: u32) {
        let t = rgb24(c);
        self.block(
            at,
            size,
            [
                blend(t, Color32::BLACK, 0.29),
                blend(t, Color32::BLACK, 0.46),
                t,
            ],
        );
    }
    fn post(&self, x: f32, z: f32, h: f32, c: u32) {
        self.cube([x, h, z], [3.3, h + 12., 3.3], c);
        self.cube([x - 0.25, h + 0.58, z - 0.25], [3.8, 0.58, 3.8], 0x997552);
        self.cube([x + 0.36, h + 0.68, z + 0.36], [2.5, 0.11, 2.5], 0x604533);
        for y in [h - 0.48, h - 1.1] {
            self.cube([x - 0.12, y, z - 0.12], [3.56, 0.4, 3.56], 0xc19762);
        }
    }
    fn gift(&self, x: f32, z: f32, h: f32, c: u32) {
        self.cube([x, h, z], [h, h, h], c);
        self.cube(
            [x - 0.13, h + 0.35, z - 0.13],
            [h + 0.26, 0.66, h + 0.26],
            c,
        );
        self.cube(
            [x + h * 0.4, h + 0.4, z + h + 0.13],
            [h * 0.2, h + 0.4, 0.06],
            0xffca69,
        );
        self.cube(
            [x + h + 0.13, h + 0.42, z + h * 0.38],
            [0.06, h + 0.42, h * 0.23],
            0xffca69,
        );
        self.cube(
            [x + 0.4 * h, h + 0.42, z - 0.15],
            [h * 0.2, 0.06, h + 0.3],
            0xffca69,
        );
        self.cube(
            [x - 0.15, h + 0.42, z + 0.38 * h],
            [h + 0.3, 0.06, h * 0.23],
            0xffca69,
        );
        for i in [0.23, 0.52] {
            self.cube(
                [x + h * i, h + 0.92, z + h * 0.4],
                [h * 0.25, 0.5, h * 0.19],
                0xffde81,
            );
        }
    }
    fn boards(&self, kind: Perch) {
        let (top, front) = match kind {
            Perch::Sakura => (0xa94445, 0x651e30),
            Perch::Lake => (0x65504a, 0x33262d),
            Perch::Porch => (0x594453, 0x362329),
            Perch::Heartwood => (0x62453c, 0x2d1f24),
            _ => (0x905537, 0x502e24),
        };
        let pier = matches!(kind, Perch::Lake | Perch::Harbor);
        if !pier {
            self.cube([-9., -1., -15.], [64., 44., 18.7], front);
        }
        for i in 0..7 {
            let z = -14.4 + i as f32 * 2.6;
            self.cube(
                [-9.5, 0., z],
                [61., 1.45, 2.53],
                if i % 3 == 0 { top + 0x080604 } else { top },
            );
            for j in 0..15 {
                let x = (j * 31 + i * 11) % 38;
                let start = self.pt(x as f32 - 9., 0., z + 0.3 + (j * 7 % 13) as f32 * 0.135);
                self.p.line_segment(
                    [start, start + vec2(1.7, 0.19) * self.s],
                    Stroke::new(
                        self.s * 0.086,
                        if j % 3 == 0 {
                            glass(28)
                        } else {
                            rgba(17, 7, 10, 57)
                        },
                    ),
                );
            }
        }
        self.cube([-9., -1.45, 0.9], [56., 2.15, 2.78], front);
        if pier {
            for x in [-8., 8., 25.] {
                self.cube([x, -3.45, 0.4], [2.7, 35., 3.], front);
                for k in 0..7 {
                    self.cube(
                        [x + 2.55 + k as f32, -9.6 + k as f32, 1.6],
                        [1.2, 1.2, 1.4],
                        front,
                    );
                }
            }
        } else {
            for row in 0..7 {
                let y = -3.58 - row as f32 * 3.1;
                self.cube(
                    [-9., y, 3.69],
                    [58., 2.94, 0.21],
                    if row % 2 == 0 {
                        front + 0x120b07
                    } else {
                        front
                    },
                );
                for k in 0..12 {
                    let x = -8.7 + ((row * 11 + k * 29) % 34) as f32;
                    let a = self.pt(x, y - 0.4 - ((k * 3 + row) % 6) as f32 * 0.38, 3.92);
                    self.p.line_segment(
                        [a, a + vec2(2., 0.22) * self.s],
                        Stroke::new(self.s * 0.11, glass(16)),
                    );
                }
            }
        }
    }
    fn dress(&self, kind: Perch) {
        match kind {
            Perch::Porch => {
                self.cube([-9.4, 0.52, -14.55], [54., 0.52, 6.], 0xb8c3e3);
                for (x, w) in [(-9., 3.), (6., 3.2), (16., 12.)] {
                    self.cube([x, 0.37, -8.5], [w, 0.37, 12.3], 0xc9d9f3);
                    self.cube([x + 0.35, 0.57, -1.], [w * 0.56, 0.21, 4.9], 0xf1f6ff);
                }
                self.gift(15.7, -4., 5.2, 0xab2844);
                self.gift(18.9, 0.2, 3.5, 0x2a9386);
            }
            Perch::Lake => {
                self.post(16., -4., 4., 0x674331);
                self.post(-9., 1.6, 1.8, 0x644533);
            }
            Perch::Harbor => {
                self.post(-9., 1., 3.8, 0x674331);
                for i in 0..2 {
                    let x = 10. + i as f32 * 6.7;
                    self.cube([x, 6.5, -4.], [6.45, 6.5, 6.45], 0xb9773f);
                    for a in [0.15, 5.55] {
                        self.cube([x + a, 6.6, -4.1], [0.68, 0.12, 6.75], 0x624530);
                        self.cube([x + a, 6.6, 2.52], [0.68, 6.6, 0.16], 0x624530);
                    }
                    for y in [0.7, 6.5] {
                        self.cube([x, y, 2.5], [6.5, 0.68, 0.19], 0x624530);
                    }
                    for j in 0..5 {
                        self.cube(
                            [x + 0.8 + j as f32, 1.6 + j as f32, 2.47],
                            [1.2, 1.3, 0.2],
                            0xe9b86c,
                        );
                    }
                }
            }
            Perch::Sakura => {
                for y in [2., 6.] {
                    self.cube([-9., y, -9.], [54., 1.4, 1.7], 0xa92e37);
                }
                for x in [-8., 8., 20.] {
                    self.cube([x, 7.2, -9.5], [2.6, 7.3, 2.6], 0x991e31);
                    self.cube([x - 0.25, 7.8, -9.75], [3.1, 0.63, 3.1], 0x282938);
                    self.cube([x + 0.58, 8.8, -8.9], [1.36, 1., 1.36], 0xe9ac59);
                }
                for i in 0..29 {
                    let x = -9. + ((i * 137) % 281) as f32 * 0.1;
                    let z = 3. - ((i * 11) % 62) as f32 * 0.1;
                    self.cube(
                        [x, 0.08, z],
                        [0.44, 0.09, 0.36],
                        if i % 3 == 0 { 0xff91b7 } else { 0xffd5ec },
                    );
                }
            }
            Perch::Dunes => {
                self.cube([-9., -0.4, -12.], [50., 35., 15.7], 0xc88a50);
                for row in (0..5).rev() {
                    for i in 0..6 {
                        let x = -9. + i as f32 * 7.;
                        self.cube(
                            [x, -(row as f32) * 4., -10.],
                            [6.94, 3.94, 13.8],
                            if (row + i) % 3 == 0 {
                                0xffcf82
                            } else {
                                0xeeb26c
                            },
                        );
                    }
                }
                for y in [-1.6, -5.7] {
                    self.cube([-9., y, 3.85], [50., 0.56, 0.21], 0xffc247);
                }
                for i in 0..40 {
                    let y = -2.2 - ((i % 6 - 3i32).abs() as f32) * 0.84;
                    self.cube([-9. + i as f32, y, 3.83], [1., 0.86, 0.22], 0x187786);
                }
                self.cube([12., 4., -1.], [4.3, 4., 4.3], 0xca5c39);
                self.cube([11.6, 4.4, -1.4], [5.1, 1.1, 5.1], 0xe0794d);
                self.cube([13., 12., 0.], [2.4, 7.6, 2.4], 0x489c5c);
                self.cube([15.3, 9., 0.6], [2., 1.5, 1.5], 0x398453);
                self.cube([16., 10.4, 0.6], [1.4, 1.8, 1.5], 0x52a861);
                self.cube([13.6, 12.7, 0.55], [1.4, 0.76, 1.3], 0xff5773);
            }
            Perch::Farm => {
                for j in (0..3).rev() {
                    for i in 0..4 {
                        let x = -9. + i as f32 * 10.;
                        let y = -10. * j as f32;
                        self.cube([x, y, -6.], [9.95, 9.95, 9.95], 0xe3aa38);
                        for k in 0..15 {
                            self.cube(
                                [
                                    x + ((k * 23) % 75) as f32 * 0.1,
                                    y - ((k * 11) % 17) as f32 * 0.55,
                                    3.97,
                                ],
                                [1.93, 0.31, 0.1],
                                if k % 2 == 0 { 0xffdb55 } else { 0xc68214 },
                            );
                        }
                        for a in [1.4, 7.7] {
                            self.cube([x + a, y + 0.05, -6.], [0.73, 0.07, 10.15], 0xa24433);
                            self.cube([x + a, y + 0.05, 4.1], [0.73, 10., 0.07], 0xa24433);
                        }
                    }
                }
                for i in 0..7 {
                    self.cube(
                        [11. + i as f32, 6., -2.],
                        [1., 6., 7.],
                        if i % 2 == 0 { 0xde6817 } else { 0xff9519 },
                    );
                }
                self.cube([13.7, 7.4, 0.7], [1.55, 1.44, 1.5], 0x66873a);
            }
            Perch::Castle => {
                for x in [9., 20.] {
                    self.cube([x, 4., -4.], [5., 4., 6.], 0x555378);
                    self.cube([x - 0.3, 4.7, -4.3], [5.6, 0.7, 6.6], 0x887f9d);
                }
                self.cube([8., -1., 3.95], [6., 11., 0.21], 0x7d172c);
                for i in 0..3 {
                    self.cube(
                        [9. + i as f32, -4. - i as f32, 4.2],
                        [4. - i as f32, 1.2, 0.2],
                        0xfdb345,
                    );
                }
            }
            Perch::Heartwood => {
                for i in 0..13 {
                    let x = 7. + ((i * 7) % 12) as f32;
                    let h = ((i * 3) % 7) as f32;
                    self.cube(
                        [x, h, -6. + ((i * 7) % 5) as f32],
                        [2., h + 0.2, 2.4],
                        if i % 2 == 0 { 0x2f704a } else { 0x3c895f },
                    );
                }
                for x in [-8., 6., 12., 16.] {
                    for j in 0..4 {
                        self.cube([x, -(j as f32) * 1.6, 4.], [1.2, 1.5, 0.3], 0x426944);
                    }
                }
                for (x, h) in [(9., 2.), (13., 3.3), (16., 1.45)] {
                    self.cube([x, h, 2.], [0.6, h, 0.56], 0xe4c6a9);
                    self.cube([x - 0.92, h + 0.65, 1.1], [2.45, 0.8, 2.56], 0xf36272);
                    self.cube([x - 0.4, h + 1.23, 1.7], [1.42, 0.58, 1.42], 0xff9b98);
                }
            }
            Perch::Stone => {}
        }
    }
}

pub(super) fn draw(p: &Painter, seat: Pos2, s: f32, time: f32, kind: Perch) {
    let b = Stone { p, at: seat, s };
    let rgb = Color32::from_rgb;
    match kind {
        Perch::Lake | Perch::Porch | Perch::Sakura | Perch::Harbor | Perch::Heartwood => {
            b.boards(kind)
        }
        Perch::Dunes | Perch::Farm => {}
        Perch::Castle | Perch::Stone => {
            // Large masonry courses with narrow, beveled coping slabs.
            b.block(
                [-8.5, -1., -19.],
                [56., 40., 22.5],
                [rgb(22, 21, 37), rgb(25, 22, 37), rgb(39, 36, 55)],
            );
            for row in 0..4 {
                for j in 0..7 {
                    let shift = if row % 2 == 1 { 4.5 } else { 0. };
                    let x = j as f32 * 9. - 9.5 - if j == 0 { 0. } else { shift };
                    let len = if j == 0 { 8.93 - shift } else { 8.93 };
                    let l = ((row * 17 + j * 31) % 12) as u8;
                    let y = -1.35 - row as f32 * 5.2;
                    b.block(
                        [x, y, 3.54],
                        [len, 5.08, 0.18],
                        [
                            rgb(36 + l, 32 + l, 54 + l),
                            rgb(29, 25, 48),
                            rgb(68, 59, 80),
                        ],
                    );
                    for i in 0..14 {
                        let key = (j * 31 + row * 71 + i * 13) as f32;
                        let noise = |n: f32| ((key + n).sin() * 12971.34).fract().abs();
                        let u = (noise(11.) * (len - 1.)).floor();
                        let v = (noise(19.) * 5.).floor();
                        let pos = b.pt(x + u, y - v - 0.1, 3.75);
                        p.rect_filled(
                            Rect::from_min_size(pos, vec2(0.7, 0.64) * s),
                            0.,
                            if noise(2.) > 0.42 {
                                rgba(98, 86, 125, 35)
                            } else {
                                rgba(9, 8, 22, 47)
                            },
                        );
                    }
                    p.line_segment(
                        [b.pt(x, y, 3.73), b.pt(x + len, y, 3.73)],
                        Stroke::new(0.12 * s, rgb(29, 25, 44)),
                    );
                }
            }
            for j in 0..7 {
                let x = j as f32 * 9. - 9.6;
                b.block(
                    [x, 0., -13.8],
                    [8.98, 1.3, 17.65],
                    [rgb(62, 54, 78), rgb(37, 34, 57), rgb(76, 68, 95)],
                );
                let a = b.pt(x, 0., 3.85);
                let e = b.pt(x + 8.97, 0., 3.85);
                p.line_segment([a, e], Stroke::new(s * 0.1, rgb(141, 120, 158)));
                p.line_segment(
                    [a, b.pt(x, 0., -13.8)],
                    Stroke::new(s * 0.12, rgb(49, 43, 67)),
                );
                for i in 0..21 {
                    let seed = (i * 17 + j * 21) as f32;
                    let u = (seed.sin() * 3921.35).fract().abs() * 7.6;
                    let v = ((seed * 2.7).sin() * 3579.2).fract().abs() * 16.;
                    let t = b.pt(x + u, 0., v - 13.7);
                    p.line_segment(
                        [t, t + vec2(1., 0.11) * s],
                        Stroke::new(
                            s * 0.15,
                            if i % 2 == 0 {
                                rgba(202, 189, 238, 23)
                            } else {
                                rgba(6, 5, 21, 24)
                            },
                        ),
                    );
                }
            }
        }
    }
    b.dress(kind);
    // Warm lantern pool, behind the contact shadow.
    let b = Stone {
        p,
        at: seat + vec2(1.05, 0.12) * s,
        s,
    };
    let center = b.pt(12., 0., 0.);
    let flicker = 0.93 + 0.045 * (time * 3.1).sin() + 0.025 * (time * 7.9).sin();
    let lantern = matches!(
        kind,
        Perch::Porch | Perch::Stone | Perch::Sakura | Perch::Lake
    );
    if lantern {
        glow(p, center, vec2(10., 2.9) * s, [120, 55, 12]);
    }
    for n in 0..10 {
        let f = n as f32 * 0.1;
        p.add(epaint::EllipseShape::filled(
            seat,
            vec2(8. - 4. * f, 1.4 - f) * s,
            rgba(8, 5, 20, 34),
        ));
    }
    if !lantern {
        return;
    }
    let iron = [rgb(31, 16, 23), rgb(39, 19, 22), rgb(89, 50, 42)];
    let edge = [rgb(92, 54, 45), rgb(52, 37, 44), rgb(179, 113, 68)];
    let lit = [rgb(255, 176, 49), rgb(238, 124, 39), rgb(255, 213, 94)];
    b.block([9.45, 0.67, -2.55], [5.1, 0.67, 5.1], iron);
    b.block([9.75, 4.84, -2.25], [4.5, 4.14, 4.5], lit);
    for a in 0..4 {
        for row in 0..4 {
            let hue = match (a * 7 + row * 3) % 5 {
                0 => rgb(252, 140, 20),
                1 => rgb(255, 192, 50),
                _ => rgb(255, 232, 128),
            };
            b.block(
                [9.87 + a as f32 * 1.07, 4.8 - row as f32, -0.01 + 2.25],
                [1.08, 1.01, 0.04],
                [hue; 3],
            );
        }
    }
    for x in [9.56, 14.01] {
        for z in [-2.46, 2.0] {
            if x < 10. && z < 0. {
                continue;
            }
            b.block([x, 4.95, z], [0.44, 4.4, 0.44], edge);
        }
    }
    for i in 0..4 {
        for j in 0..4 {
            let shade = if (i * 3 + j) % 5 == 0 {
                rgb(255, 215, 86)
            } else if (j * 7 + i) % 3 == 0 {
                rgb(246, 149, 36)
            } else {
                rgb(243, 113, 13)
            };
            b.block(
                [14.25, 4.76 - i as f32, -2.16 + j as f32 * 1.04],
                [0.06, 1.01, 1.05],
                [shade; 3],
            );
        }
    }
    b.block([9.22, 5.34, -2.78], [5.56, 0.62, 5.56], iron);
    b.block([9.72, 5.83, -2.28], [4.56, 0.48, 4.56], edge);
    b.block([10.45, 6.42, -1.55], [3.1, 0.62, 3.1], iron);
    for x in [10.9, 12.76] {
        b.block([x, 7.99, -0.18], [0.34, 1.6, 0.36], iron);
    }
    b.block([10.9, 8.29, -0.18], [2.2, 0.35, 0.36], iron);
    glow(
        p,
        b.pt(12., 2.8, 0.),
        vec2(8.7, 9.3) * s * flicker,
        [118, 58, 14],
    );
    for i in 0..13 {
        let z = i as f32;
        let t = (time * (0.12 + 0.06 * (z * 0.67).fract()) + z * 0.719).fract();
        let k = (std::f32::consts::PI * t).sin();
        let pos = center
            + vec2(
                3.9 * (z * 2.7).sin() + 2.1 * (time + z).cos(),
                -3. - 12. * t,
            ) * s;
        p.rect_filled(
            Rect::from_center_size(pos, Vec2::splat(s * (0.07 + 0.1 * k))),
            0.,
            rgba(255, 211, 113, (209. * k) as u8),
        );
    }
}
