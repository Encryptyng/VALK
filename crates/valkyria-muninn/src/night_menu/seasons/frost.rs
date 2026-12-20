//! Frost: a single inhabited timber lodge above a frozen inlet.
use super::*;

const FLOOR: i32 = 64;
const X: i32 = -10;
const FRONT: i32 = -31;
const OAK: u16 = state(5, 0);
const SPRUCE: u16 = state(5, 1);
const SLAB: u16 = state(126, 1);
const ROCK: u16 = state(4, 0);
const TILES: u16 = state(159, 9);
const BRICK: u16 = state(45, 0);
const GLASS: u16 = state(95, 4);
const BOOKS: u16 = state(47, 0);
const CHAIN: u16 = state(101, 0);
const BARK: u16 = state(17, 5);
const ICE: u16 = state(174, 0);
const LAYER: u16 = state(78, 0);
pub(super) const POSTS: &[(i32, i32, i32)] = &[
    (-5, 63, -18),
    (7, 63, -15),
    (12, 63, -5),
    (-1, 64, 1),
    (14, 65, 5),
    (-16, 63, -23),
];
const HEARTH: u16 = state(124, 0);

struct Lodge {
    world: ClientWorld,
    sources: Vec<(i32, i32, i32, i32)>,
    glows: Vec<Vec3>,
}

impl Lodge {
    fn put(&mut self, x: i32, y: i32, z: i32, block: u16) {
        self.world.set_block(x, y, z, block);
    }
    fn fill(&mut self, lo: [i32; 3], hi: [i32; 3], block: u16) {
        for x in lo[0]..=hi[0] {
            for z in lo[2]..=hi[2] {
                for y in lo[1]..=hi[1] {
                    self.put(x, y, z, block);
                }
            }
        }
    }
    fn lantern(&mut self, x: i32, y: i32, z: i32) {
        self.put(x, y, z, HEARTH);
        self.sources.push((x, y, z, 6));
        self.glows
            .push(vec3(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 1.12));
    }
    fn roof(&mut self, cx: i32, front: i32, back: i32, r: i32, peak: i32) {
        for u in -r..=r {
            let x = cx + u;
            let y = peak - u.abs();
            // The dark underside and oversailing fascia follow the stepped rafters.
            for z in back..=front {
                let edge = z == front || z == back || u.abs() == r;
                self.put(x, y - 1, z, if edge { DARK } else { SPRUCE });
                self.put(x, y, z, if edge { BARK } else { TILES });
                self.put(x, y + 1, z, SNOW);
                if noise(x, z) % 5 == 0 && u.abs() > 0 {
                    self.put(x, y + 2, z, state(78, 1));
                }
            }
            if u.abs() < r {
                self.put(x, y - 2, front, if u.abs() % 4 == 0 { LOG } else { PINE });
            }
            if u.abs() == r - 1 {
                self.fill([x, y - 3, front - 2], [x, y - 2, front - 2], LOG);
            }
        }
    }

    fn shell(&mut self, cx: i32, front: i32, back: i32, r: i32, peak: i32) {
        for x in cx - r..=cx + r {
            let eave = peak - r - 1;
            let end = peak - (x - cx).abs() - 1;
            for z in back..=front {
                self.fill(
                    [x, 61, z],
                    [x, FLOOR - 1, z],
                    if noise(x, z) % 3 == 0 { ROCK } else { STONE },
                );
                self.put(x, FLOOR, z, if (x + z) % 4 == 0 { SPRUCE } else { OAK });
                if z == front || z == back || x == cx - r || x == cx + r {
                    for y in FLOOR + 1..end {
                        let corner = (x - cx).abs() == r && (z == front || z == back);
                        let b = if corner || (x - cx).abs() == r && (z - front) % 5 == 0 {
                            LOG
                        } else if y == eave - 1 || y == FLOOR + 1 {
                            DARK
                        } else if y % 3 == 0 {
                            SPRUCE
                        } else if z == front || z == back {
                            BARK
                        } else {
                            state(17, 9)
                        };
                        self.put(x, y, z, b);
                    }
                }
            }
        }
        self.roof(cx, front + 2, back - 1, r + 2, peak);
    }

    fn window(&mut self, cx: i32, y: i32, z: i32, r: i32, h: i32) {
        for i in -r..=r {
            let x = cx + i;
            self.put(x, y - 1, z + 1, state(126, 9));
            self.put(x, y + h, z + 1, DARK);
            for j in 0..h {
                let b = if i == 0 && r >= 2 {
                    DARK
                } else if j == h - 2 && h >= 5 {
                    state(95, 1)
                } else {
                    GLASS
                };
                self.put(x, y + j, z, b);
            }
            if i.abs() == r {
                let post = x + i.signum();
                self.fill([post, y - 1, z + 1], [post, y + h, z + 1], LOG);
                self.put(post, y + h + 1, z + 1, state(78, 0));
            }
        }
        for i in [-1, 1] {
            self.sources.push((cx + i, y + 1, z - 1, 7));
            self.glows.push(vec3(
                (cx + i) as f32 + 0.5,
                y as f32 + h as f32 * 0.49,
                z as f32 + 1.13,
            ));
        }
    }

    fn house(&mut self) {
        self.shell(X, FRONT, -45, 8, 82);
        self.shell(3, -28, -40, 5, 77);
        // Link the vestibule and the hearth room. The rear stair has a full-height stairwell.
        self.fill([-2, 65, -37], [-2, 68, -34], 0);
        self.fill([-17, 71, -44], [-3, 71, -32], SPRUCE);
        self.fill([-12, 71, -44], [-6, 71, -43], 0);
        for i in 0..7 {
            for z in -44..=-43 {
                self.put(-13 + i, 65 + i, z, state(134, 0));
            }
        }
        for x in -12..=-6 {
            self.put(x, 72, -42, RAIL);
        }
        self.window(-14, 66, FRONT, 2, 4);
        self.window(-6, 66, FRONT, 2, 4);
        self.window(X, 73, FRONT, 2, 4);
        self.window(3, 72, -28, 1, 2);
        // Central ridge, cross braces and a planted flower box under the loft.
        self.fill([X, 65, FRONT + 1], [X, 71, FRONT + 1], LOG);
        self.fill([X - 8, 71, FRONT + 1], [X + 8, 71, FRONT + 1], DARK);
        for s in [-1, 1] {
            for i in 0..=4 {
                self.put(X + s * (7 - i), 72 + i, FRONT + 1, SPRUCE);
            }
            for i in 1..=7 {
                let x = X + s * i;
                self.put(x, 72, FRONT + 1, if i <= 2 { PINE } else { state(78, 0) });
            }
            self.fill([X + s * 7, 65, FRONT + 1], [X + s * 7, 71, FRONT + 1], LOG);
        }
        self.put(X, 78, FRONT + 1, HEARTH);
        self.glows
            .push(vec3(X as f32 + 0.5, 78.5, FRONT as f32 + 2.1));
        // A projecting covered porch with a sheltered door, sidelight and low steps.
        self.fill([2, 65, -28], [3, 68, -28], 0);
        self.fill([2, 65, -30], [3, 67, -30], DARK);
        for x in [2, 3] {
            self.put(x, 67, -30, GLASS);
        }
        self.window(6, 66, -28, 1, 3);
        self.fill([-1, 63, -27], [8, 64, -24], SPRUCE);
        for x in 0..=7 {
            for z in -27..=-24 {
                self.put(x, 64, z, OAK);
            }
            if !(1..=4).contains(&x) {
                self.put(x, 65, -24, RAIL);
            }
        }
        for x in [0, 5, 8] {
            self.fill([x, 65, -24], [x, 69, -24], LOG);
            self.put(x, 65, -24, STONE);
        }
        for z in -27..=-23 {
            let y = 69 + (-23 - z) / 2;
            self.fill([-1, y, z], [9, y, z], DARK);
            self.fill([-1, y + 1, z], [9, y + 1, z], SNOW);
        }
        for x in 1..=4 {
            self.put(x, 64, -23, state(134, 3));
            self.put(x, 63, -22, state(134, 3));
        }
        for x in [1, 4, 7] {
            self.put(x, 68, -24, CHAIN);
            self.lantern(x, 67, -24);
        }
        for (x, y, z) in [
            (-16, 71, -29),
            (-10, 71, -29),
            (-4, 71, -29),
            (0, 69, -23),
            (5, 69, -23),
            (8, 69, -23),
        ] {
            self.sources.push((x, y, z, 6));
        }
        self.interior();
    }

    fn interior(&mut self) {
        // Fireplace, flue, mantel, iron spark screen and an open hearth.
        self.fill([-17, 65, -41], [-15, 70, -37], BRICK);
        self.fill([-15, 65, -40], [-15, 67, -38], 0);
        self.fill([-16, 65, -40], [-16, 66, -38], state(173, 0));
        self.fill([-14, 65, -40], [-14, 65, -38], CHAIN);
        self.fill([-15, 68, -41], [-14, 68, -37], DARK);
        self.put(-14, 69, -38, state(140, 0));
        self.fill([-15, 65, -40], [-15, 65, -38], state(51, 0));
        self.glows.push(vec3(-14.35, 65.8, -38.5));
        self.sources.push((-15, 66, -39, 8));
        for y in 71..=86 {
            self.fill(
                [-17, y, -40],
                [-16, y, -39],
                if y == 83 || y == 78 { STONE } else { BRICK },
            );
        }
        self.fill([-17, 87, -40], [-16, 87, -39], STONE);
        for x in -13..=-7 {
            for z in -40..=-35 {
                self.put(
                    x,
                    65,
                    z,
                    state(
                        171,
                        if x == -13 || x == -7 || z == -40 || z == -35 {
                            1
                        } else {
                            14
                        },
                    ),
                );
            }
        }
        for x in -12..=-9 {
            self.put(x, 65, -39, state(134, 2));
            self.put(x, 65, -35, state(134, 3));
            self.put(x, 66, -37, state(126, 8));
        }
        for x in [-12, -9] {
            self.put(x, 65, -37, RAIL);
        }
        self.put(-11, 67, -37, state(92, 0));
        self.fill([-3, 65, -42], [-3, 69, -38], BOOKS);
        self.fill([-4, 65, -42], [-4, 65, -38], SPRUCE);
        self.put(-4, 66, -40, state(140, 0));
        for x in [-15, -5] {
            self.fill([x, 65, -34], [x, 66, -34], BOOKS);
            self.put(x, 67, -34, HEARTH);
            self.put(x, 68, -34, state(126, 1));
            self.sources.push((x, 67, -34, 6));
        }
        for x in [-14, -6, -10, 3, 6] {
            let (z, y) = if x == 3 || x == 6 {
                (-32, 68)
            } else if x == -10 {
                (-34, 75)
            } else {
                (-35, 69)
            };
            self.put(x, y + 1, z, CHAIN);
            self.put(x, y, z, HEARTH);
            self.sources.push((x, y, z, 6));
        }
        for x in [-12, -11] {
            self.put(x, 72, -39, state(26, 2));
            self.put(x, 72, -40, state(26, 10));
        }
        self.fill([-5, 72, -37], [-5, 73, -34], BOOKS);
        self.fill([-12, 72, -37], [-8, 72, -35], state(171, 14));
        self.put(-13, 72, -39, OAK);
        self.put(-13, 73, -39, HEARTH);
        self.put(-13, 74, -39, state(126, 5));
        self.sources.push((-13, 73, -39, 5));
        self.put(-8, 72, -38, state(54, 3));
        self.fill([-13, 72, -41], [-10, 73, -41], DARK);
        self.fill([-12, 74, -41], [-11, 74, -41], SLAB);
        self.fill([-11, 73, -45], [-9, 75, -45], GLASS);
        for x in [-12, -8] {
            self.fill([x, 72, -45], [x, 76, -45], LOG);
            self.put(x, 76, -43, CHAIN);
            self.put(x, 75, -43, HEARTH);
            self.sources.push((x, 75, -43, 6));
        }
        self.fill([-15, 72, -37], [-15, 74, -33], BOOKS);
        self.fill([-14, 72, -37], [-14, 72, -33], SPRUCE);
        self.put(-14, 73, -34, state(140, 0));
        self.put(-14, 73, -36, state(116, 0));
        self.put(-13, 72, -35, state(134, 0));
        self.fill([-8, 72, -40], [-6, 72, -40], OAK);
        self.put(-7, 73, -40, state(47, 0));
        self.put(-8, 73, -40, state(140, 0));
        self.put(-10, 76, -36, CHAIN);
        self.put(-10, 75, -36, HEARTH);
        self.sources.push((-10, 75, -36, 5));
        self.fill([-17, 69, -44], [-17, 70, -42], SPRUCE);
        self.fill([0, 65, -39], [6, 65, -39], OAK);
        self.put(1, 66, -39, state(54, 3));
        self.put(3, 66, -39, state(58, 0));
        self.put(5, 66, -39, state(62, 3));
    }
    fn pine(&mut self, x: i32, y: i32, z: i32, h: i32) {
        self.fill([x, y, z], [x, y + h - 1, z], LOG);
        for j in 3..h {
            let from_top = h - j;
            let r = ((from_top + 2) / 4 + if from_top % 4 <= 1 { 0 } else { 1 }).max(1);
            for u in -r..=r {
                for v in -r..=r {
                    let dist = u * u + v * v;
                    if dist == 0 || dist > r * r + noise(u + x, v + z).rem_euclid(r + 1) {
                        continue;
                    }
                    self.put(x + u, y + j, z + v, PINE);
                    if noise(x + u + j, z + v) % 6 != 0 {
                        self.put(x + u, y + j + 1, z + v, state(78, 0));
                    }
                }
            }
        }
        self.put(x, y + h, z, PINE);
        self.put(x, y + h + 1, z, LAYER);
    }

    fn forest(&mut self) {
        for x in -135i32..=135 {
            let mut last = 62;
            for k in 0..4 {
                let peak = [
                    (-89, 108),
                    (-39, 91),
                    (1, 88),
                    (32, 103),
                    (77, 113),
                    (108, 99),
                ]
                .into_iter()
                .map(|(u, y)| y - (x - u - 5 * k).abs() * 3 / 4)
                .max()
                .unwrap()
                .max(80);
                let top = peak - 15 + k * 5 + noise(x.div_euclid(3), k) % 4;
                let z = -80 - k * 7 + noise(x / 4, k) % 4;
                for y in (last - 4).max(61)..=top {
                    let b = if y >= top - 2 - noise(x, y / 5) % 6 {
                        SNOW
                    } else if noise(x / 3, k) % 2 == 0 {
                        state(1, 5)
                    } else {
                        STONE
                    };
                    self.put(x, y, z, b);
                }
                for v in 1..=7 {
                    self.put(x, top, z - v, SNOW);
                }
                last = top;
            }
        }
        for band in 0..3 {
            for i in -12..=13 {
                let x = i * 8 + (noise(i, band) % 5);
                let z = -72 + band * 10 + noise(i, band + 13) % 6;
                self.pine(x, 63, z, 11 + noise(i, band + 71) % 16);
            }
        }
        for (x, z, h) in [
            (-45, -23, 27),
            (-33, -39, 23),
            (-28, -28, 20),
            (-27, -44, 27),
            (-24, -21, 16),
            (-19, -19, 11),
            (-20, -9, 12),
            (-20, -8, 17),
            (-22, 4, 21),
            (10, -43, 18),
            (15, -34, 19),
            (24, -31, 17),
            (31, -36, 25),
            (41, -29, 26),
            (32, -17, 18),
            (28, -7, 14),
            (24, -2, 18),
            (24, 5, 21),
        ] {
            self.pine(x, 63, z, h);
        }
        // Near trunks on either side leave a gap in the canopy for the moon.
        for (x, z, h) in [(-16, 5, 17), (23, 6, 18)] {
            self.pine(x, 65, z, h);
        }
    }

    fn clearing(&mut self) {
        for z in -85i32..=18 {
            let span = ((-z + 25) * 6 / 5).max(29);
            for x in -span..=span {
                let d = (x - 22).pow(2) + (z + 13).pow(2);
                let bank = if z > 3 {
                    64
                } else if z >= -1 {
                    63
                } else {
                    62
                };
                let y = if d < 120 { 62 } else { bank };
                let ice = d < 108 + noise(x / 3, z / 3) % 18;
                let b = if ice { ICE } else { SNOW };
                self.put(x, y, z, b);
                if z == 4 || z == -1 {
                    self.put(x, y - 1, z, SNOW);
                }
                if !ice && z < 2 && noise(x / 3, z / 3) % 7 == 0 {
                    self.put(x, y + 1, z, state(78, (noise(x, z) % 3) as u16));
                }
            }
        }
        // Two worn wheel ruts curve around the snowbanks to the porch.
        for z in -22i32..=13 {
            let f = (z + 22) as f32 / 35.;
            let cx = (2.7 + 2.8 * f - 3.1 * (f * 6.28).sin()).round() as i32;
            let y = if z > 3 {
                64
            } else if z >= -1 {
                63
            } else {
                62
            };
            for dx in -3i32..=3 {
                let x = cx + dx;
                let n = noise(x, z);
                let bed = if dx.abs() == 1 {
                    if n % 4 == 0 {
                        state(13, 0)
                    } else {
                        state(3, 1)
                    }
                } else {
                    if n % 2 == 0 { state(3, 2) } else { ROCK }
                };
                if dx.abs() <= 2 {
                    self.put(x, y, z, bed);
                    self.put(
                        x,
                        y + 1,
                        z,
                        if dx.abs() == 2 || (dx == 0 && n % 2 == 1) {
                            LAYER
                        } else {
                            0
                        },
                    );
                } else {
                    self.put(x, y + 1, z, state(78, (n % 3) as u16));
                }
            }
        }
        for x in -17..=-3 {
            for z in -30..=-25 {
                self.put(x, 63, z, SNOW);
                self.put(x, 64, z, if noise(x, z) % 3 == 0 { LAYER } else { 0 });
            }
        }
        for &(x, y, z) in POSTS {
            self.fill([x, y, z], [x, y + 1, z], LOG);
            self.sources.push((x, y + 2, z, 7));
            self.glows
                .push(vec3(x as f32 + 0.5, y as f32 + 2.55, z as f32 + 0.94));
        }
        for (x0, x1, z) in [(-17, -8, -21), (6, 11, -20), (-9, -5, -9)] {
            for x in x0..=x1 {
                self.put(x, 63, z, if (x - x0) % 3 == 0 { LOG } else { RAIL });
                self.put(x, 64, z, RAIL);
                if (x - x0) % 3 == 0 {
                    self.put(x, 65, z, LAYER);
                }
            }
        }
        // Snow-dusted edging connected to the porch, with firewood below each bay.
        for x in [-17, -11, -9, -3] {
            self.put(x, 64, -27, LOG);
            self.put(x, 65, -27, LOG);
            self.put(x, 66, -27, LAYER);
        }
        for x in -8..=-4 {
            self.put(x, 64, -27, state(17, 9));
            self.put(x, 65, -27, LAYER);
        }
        // Stacked firewood, sawhorse and a short runner sled.
        for x in -16..=-12 {
            for y in 64..=65 {
                self.put(x, y, -27, state(17, 9));
            }
            self.put(x, 66, -27, LAYER);
        }
        for z in -15..=-11 {
            for x in -7..=-5 {
                if x != -6 {
                    self.put(x, 63, z, state(44, 8));
                }
                self.put(x, 64, z, if z == -15 { RED } else { SLAB });
            }
        }
        self.put(-6, 64, -14, RED);
        self.put(-6, 65, -14, state(54, 3));
        // Blue spruce seedlings half buried in the banks at the sides of the trail.
        for (cx, cz, r) in [
            (-6, -3, 2),
            (-3, 4, 2),
            (14, 3, 1),
            (16, 7, 2),
            (-10, -20, 1),
            (-22, -16, 3),
            (-2, -24, 1),
            (13, -19, 2),
            (1, -9, 1),
        ] {
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx * dx + dz * dz > r * r + 1 {
                        continue;
                    }
                    let (x, z) = (cx + dx, cz + dz);
                    let ground = if z > 3 {
                        65
                    } else if z >= -1 {
                        64
                    } else {
                        63
                    };
                    let top = ground + if dx == 0 && dz == 0 { 1 } else { 0 };
                    self.fill([x, ground, z], [x, top, z], PINE);
                    self.put(x, top + 1, z, LAYER);
                }
            }
        }
        // Flat contact patch reserved for the player's shadow.
        for x in 9..=11 {
            for z in 9..=12 {
                self.put(x, 64, z, SNOW);
                self.put(x, 65, z, 0);
            }
        }
    }
}

pub(in super::super) fn build() -> Set {
    let mut scene = Lodge {
        world: ClientWorld::new(),
        sources: Vec::new(),
        glows: Vec::new(),
    };
    scene.clearing();
    scene.forest();
    scene.house();
    fir::plant(&mut scene.world);
    for &(x, y, z, r) in &scene.sources {
        valley::bake_light(&mut scene.world, x, y, z, r, 15, 2);
    }
    scene
        .world
        .dirty_chunks
        .extend(scene.world.chunks.keys().copied());
    (scene.world, scene.glows)
}

// Amber pools are projected across the snow and the plane of the window glass.
// Keep the nearest edge slightly above the snow cap to avoid depth flicker.
pub(super) fn light_pools(batch: &mut LitEntityBatch, t: f32) {
    let pulse = 0.93 + 0.07 * (t * 2.7).sin();
    for (x, y, z, r) in [
        (-4.5, 63.14, -17.5, 4.),
        (7.5, 63.14, -14.5, 5.),
        (12.5, 63.14, -4.5, 4.),
        (-0.5, 64.14, 1.5, 3.),
        (14.5, 65.04, 5.5, 5.5),
        (13.7, 65.04, 7.3, 4.),
        (1.0, 65.04, 5.1, 4.5),
        (-15.5, 64.15, -23., 4.),
        (-6., 64.15, -27., 6.),
        (3., 63.14, -21., 4.),
    ] {
        sprite(
            batch,
            vec3(x, y, z),
            Vec3::X * r,
            Vec3::Z * r,
            [0.84 * pulse, 0.36, 0.065, 1.],
            true,
        );
    }
    for (x, y, z) in [
        (-13.5, 68., -29.85),
        (-5.5, 68., -29.85),
        (-9.5, 75., -29.85),
        (6.5, 67.5, -26.85),
    ] {
        sprite(
            batch,
            vec3(x, y, z),
            Vec3::X * 6.,
            -Vec3::Y * 5.,
            [0.31 * pulse, 0.12, 0.018, 1.],
            true,
        );
    }
}

pub(super) fn chimneys(batch: &mut LitEntityBatch, time: f32) {
    chimney(batch, vec3(-16., 88.15, -39.), time);
    chimney(batch, vec3(-15.65, 88.05, -39.6), time + 0.29);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn porch_stair_and_chimney_are_connected() {
        let (w, lights) = build();
        assert_eq!(w.get_block(10, 64, 10), SNOW);
        assert_eq!(w.get_block(10, 65, 10), 0);
        for z in -37..=-34 {
            assert_eq!(w.get_block(-2, 66, z), 0);
        }
        for x in -12..=-7 {
            let y = 65 + x + 13;
            assert_eq!(w.get_block(x, y, -44), state(134, 0));
            assert_eq!(w.get_block(x, y + 2, -44), 0);
        }
        assert_eq!(w.get_block(-16, 83, -39), STONE);
        assert_eq!(w.get_block(-15, 65, -39), state(51, 0));
        assert!(!lights.is_empty());
    }
}
