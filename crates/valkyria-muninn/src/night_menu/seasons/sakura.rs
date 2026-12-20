//! The approach to a temple across a cherry-lined pond.
use super::*;

const VERMILION: u16 = state(35, 14);
const TILE: u16 = state(159, 9);
const RIDGE: u16 = state(173, 0);
const HALF_TILE: u16 = state(44, 5);
const LACQUER: u16 = state(113, 0);
const STONE_BASE: u16 = state(1, 0);
const WATER: u16 = state(9, 0);
const POND: i32 = 61;

fn elevation(x: i32, z: i32) -> i32 {
    if z >= 7 && x >= 7 && x + z >= 17 {
        return 64;
    }
    let dx = x - 8;
    let ripple = (x as f32 * 0.21 + z as f32 * 0.14).sin() * 2.3
        + (z as f32 * 0.29 - x as f32 * 0.12).cos() * 1.7;
    let shore_width = if dx < 0 { 22 } else { 13 };
    let shore = (-z - 36).max(dx.abs() - shore_width + z.min(0) / 2) + ripple.round() as i32;
    let island = |a: i32, b: i32| 65 - ((x - a).abs() + (z - b).abs()) * 2 / 5;
    let bank = (61 + shore.div_euclid(4))
        .max(island(-23, -26))
        .max(island(19, -26));
    if z > -53 {
        return bank.max(60);
    }
    // Break the skyline into overlapping crags, with the highest snowy saddle
    // to the right of the pagoda's finial.
    let peak = |a: i32, b: i32, top: i32| {
        let u = (x - a).abs();
        let v = (z - b).abs();
        top - (u * 3 + v * 5 + u.max(v) * 2) / 6
    };
    let crest = peak(-98, -106, 119)
        .max(peak(-70, -118, 101))
        .max(peak(-13, -110, 99))
        .max(peak(28, -109, 122))
        .max(peak(49, -112, 107))
        .max(peak(98, -101, 114))
        + ripple as i32
        + noise(x, z) % 3;
    let terrace = |a: i32, b: i32, radius: i32, y: i32| {
        let distance = (x - a).abs().max((z - b).abs());
        y + (distance - radius).max(0)
    };
    bank.max(crest)
        .min(terrace(-44, -86, 19, 71))
        .min(terrace(52, -78, 13, 72))
        .min(terrace(4, -60, 12, 68))
}

fn landscape(world: &mut ClientWorld) {
    // Fill each exposed cliff down to the lower of its camera-facing neighbours.
    for z in -123..=15 {
        let span = (14 - z) * 11 / 10 + 7;
        for x in 8 - span..=8 + span {
            let y = elevation(x, z);
            let n = noise(x, z);
            if y < POND {
                world.set_block(
                    x,
                    y,
                    z,
                    if n % 6 == 0 {
                        state(13, 0)
                    } else {
                        state(82, 0)
                    },
                );
                world.set_block(x, POND, z, WATER);
                continue;
            }
            let floor = elevation(x, z + 1).min(elevation(x + (8 - x).signum(), z));
            let rock = if n % 7 == 0 { state(1, 5) } else { STONE_BASE };
            for h in floor + 1..y {
                world.set_block(
                    x,
                    h,
                    z,
                    if h == y - 1 && y < 78 {
                        state(3, 0)
                    } else {
                        rock
                    },
                );
            }
            let top = if y > 98 + (x * 3 + z).rem_euclid(7) + n % 4 {
                SNOW
            } else if y > 80 + n % 6 {
                rock
            } else if y == POND {
                if n % 5 == 0 {
                    state(13, 0)
                } else {
                    state(12, 0)
                }
            } else {
                GRASS
            };
            world.set_block(x, y, z, top);
            if top == GRASS && z < -8 && z > -52 {
                match n % 21 {
                    0..=2 => world.set_block(x, y + 1, z, state(31, 1)),
                    3 => world.set_block(x, y + 1, z, state(38, 7)),
                    4 => world.set_block(x, y + 1, z, state(171, 6)),
                    _ => {}
                }
            }
        }
    }
}

struct Temple {
    x: i32,
    z: i32,
    base: i32,
    tiers: i32,
    radius: i32,
}

impl Temple {
    fn build(&self, world: &mut ClientWorld, lamps: &mut Vec<(i32, i32, i32)>) {
        let Self {
            x,
            z,
            base,
            tiers,
            radius,
        } = *self;
        let plinth = radius - 2;
        for a in -plinth..=plinth {
            for b in -plinth..=plinth {
                if a.abs().max(b.abs()) == plinth {
                    for y in elevation(x + a, z + b) + 1..base {
                        world.set_block(x + a, y, z + b, STONE);
                    }
                }
                world.set_block(x + a, base, z + b, STONE);
            }
        }
        for level in 0..tiers {
            let y = base + level * 8;
            let r = radius - level;
            let wall = r - 6;
            // Timber framing, inset paper screens and a wraparound gallery.
            for (u, v) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                let at = |a: i32, b: i32| (x + a * u - b * v, z + a * v + b * u);
                for a in -wall..wall {
                    let (px, pz) = at(a, wall);
                    let post = a == -wall || a.abs() == wall - 1 || a.abs() % 4 == 2;
                    let door = a.abs() <= 1 && v == 0 && (u == 1 || level == 0);
                    if post && !door {
                        let (bx, bz) = at(a, wall + 1);
                        for j in 1..=5 {
                            world.set_block(bx, y + j, bz, if j == 1 { STONE } else { VERMILION });
                        }
                    }
                    for j in 1..=7 {
                        if door && j < 5 {
                            continue;
                        }
                        let material = match j {
                            1 | 6 => RED,
                            7 => DARK,
                            5 => VERMILION,
                            _ if post => VERMILION,
                            2 | 4 if a % 2 == 0 => state(95, 0),
                            3 => state(95, 0),
                            _ => state(95, 4),
                        };
                        let plaster = if x < 0 && (1..=5).contains(&j) && !post && j != 3 {
                            state(155, 0)
                        } else {
                            material
                        };
                        world.set_block(px, y + j, pz, plaster);
                    }
                    if post {
                        for k in 1..=2 {
                            let (bx, bz) = at(a, wall + k);
                            world.set_block(bx, y + 4 + k, bz, if k == 1 { GOLD } else { RED });
                        }
                    }
                }
                for a in -wall - 2..wall + 2 {
                    let (px, pz) = at(a, wall + 2);
                    if level != 0 {
                        world.set_block(px, y, pz, RED);
                    }
                    if level > 0 || a.abs() > 2 || v != 0 || u != 1 {
                        world.set_block(
                            px,
                            y + 1,
                            pz,
                            if a % 4 == 0 { VERMILION } else { LACQUER },
                        );
                    }
                }
            }
            let last = level + 1 == tiers;
            // Each floor is a separate tatami room with an open central
            // aisle. Leave the stairwell through the next tier's floor.
            for a in -wall - 1..=wall + 1 {
                for b in -wall - 1..=wall + 1 {
                    let mat = if a.abs().max(b.abs()) >= wall {
                        DARK
                    } else if a.abs() <= 1 {
                        if a == 0 { RED } else { VERMILION }
                    } else if a % 3 == 0 || b % 5 == 0 {
                        state(5, 1)
                    } else {
                        state(5, 2)
                    };
                    world.set_block(x + a, y, z + b, mat);
                }
            }
            if level > 0 {
                for h in 0..8 {
                    world.set_block(x - wall + 1, y - h, z + 1, state(65, 3));
                    world.set_block(x - wall + 1, y - h, z, DARK);
                }
            }
            for side in [-1, 1] {
                let px = x + side * (wall - 1);
                for h in 1..=4 {
                    for a in 1..wall {
                        let mat = if h == 4 || a % 3 == 0 {
                            DARK
                        } else if level == 0 {
                            RED
                        } else {
                            state(47, 0)
                        };
                        world.set_block(x + side * a, y + h, z - wall + 1, mat);
                    }
                }
                for b in 0..wall - 1 {
                    if b % 3 == 0 {
                        // Meditation cushions and low tea tables.
                        world.set_block(x + side * 2, y + 1, z + b, state(171, 14));
                        world.set_block(x + side * 3, y + 1, z + b, state(126, 13));
                        world.set_block(x + side * 3, y + 2, z + b, state(140, 2));
                    }
                }
                for h in 4..=6 {
                    world.set_block(px, y + h, z + wall - 2, LACQUER);
                }
                lamps.push((px, y + 3, z + wall - 2));
                lamps.push((x + side * 2, y + 2, z - wall + 2));
            }
            // Bronze temple bell suspended in a lacquered frame.
            for side in [-1, 1] {
                for h in 1..=6 {
                    world.set_block(x + side * 3, y + h, z - wall + 2, DARK);
                }
                for h in 1..=4 {
                    let px = x + side * (wall - 2);
                    world.set_block(
                        px,
                        y + h,
                        z - wall + 2,
                        if h == 4 {
                            LACQUER
                        } else if h == 3 {
                            GOLD
                        } else {
                            VERMILION
                        },
                    );
                }
                lamps.push((x + side * (wall - 2), y + 3, z - wall + 3));
            }
            for a in -3i32..=3 {
                world.set_block(x + a, y + 6, z - wall + 2, if a == 0 { GOLD } else { DARK });
            }
            for a in -2i32..=2 {
                world.set_block(
                    x + a,
                    y + 1,
                    z - wall + 2,
                    if a.abs() == 2 { RIDGE } else { DARK },
                );
                for h in 2..=6 {
                    if a * a + (h - 4) * (h - 4) <= 4 {
                        world.set_block(x + a, y + h, z - wall + 1, GOLD);
                    }
                    if (a == 0 && h <= 5) || (a.abs() == 1 && (2..=4).contains(&h)) {
                        world.set_block(
                            x + a,
                            y + h,
                            z - wall + 2,
                            if h == 2 {
                                GOLD
                            } else if h == 3 && a == 0 {
                                state(168, 1)
                            } else {
                                state(168, 2)
                            },
                        );
                    }
                }
            }
            for a in -r..=r {
                for b in -r..=r {
                    let ring = a.abs().max(b.abs());
                    let inset = r - ring;
                    let corner = (a.abs().min(b.abs()) - r + 5).max(0);
                    let lift = corner * corner / 8;
                    let slope = if last { inset / 2 } else { (inset / 2).min(2) };
                    let h = y + 6 + slope + lift;
                    let px = x + a;
                    let pz = z + b;
                    if ring == r {
                        world.set_block(
                            px,
                            h - 1,
                            pz,
                            if corner > 0 || a.abs().min(b.abs()) % 3 == 0 {
                                GOLD
                            } else {
                                RED
                            },
                        );
                    }
                    let hip = a.abs() == b.abs();
                    world.set_block(px, h, pz, if hip || ring == r { RIDGE } else { TILE });
                    if hip {
                        world.set_block(px, h + 1, pz, if ring == r { GOLD } else { HALF_TILE });
                    }
                }
            }
            for side in [-1, 1] {
                let px = x + side * (r - 1);
                for h in 6..=7 {
                    world.set_block(px, y + h, z + r, LACQUER);
                }
                lamps.push((px, y + 5, z + r));
                world.set_block(px, y + 4, z + r, state(126, 13));
                lamps.push((x + side * (wall - 1), y + 3, z + wall + 2));
            }
        }
        let crown = base + 8 * (tiers - 1) + 6 + (radius - tiers + 1) / 2;
        for h in 1..=if tiers == 1 { 3 } else { 6 } {
            world.set_block(x, crown + h, z, if h % 2 == 0 { GOLD } else { LACQUER });
            if h == 1 || h == 3 && tiers > 1 {
                for (u, v) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    world.set_block(
                        x + u,
                        crown + h,
                        z + v,
                        if h == 1 { RIDGE } else { HALF_TILE },
                    );
                }
            }
        }
    }
}

// A circular opening through the garden wall frames the distant keep.
fn moon_gate(w: &mut ClientWorld, lamps: &mut Vec<(i32, i32, i32)>) {
    let (cx, z) = (-8, -33);
    let plaster = state(155, 0);
    for a in -25i32..=25 {
        let d = a.abs();
        let x = cx + a;
        let roof = if d <= 14 {
            82 + ((d - 10).max(0) / 2)
        } else {
            73 + (d - 21).max(0) / 2
        };
        for y in 62..roof {
            let r = a * a + (y - 72) * (y - 72);
            if r < 73 {
                continue;
            }
            let edge = d == 12 || d == 14 || d == 24 || d == 18;
            let block = match r {
                73..=88 => GOLD,
                89..=105 => VERMILION,
                _ if y <= 64 => STONE,
                _ if edge => RED,
                _ if d > 14 && (67..=70).contains(&y) => state(95, 4),
                _ if y == roof - 1 => DARK,
                _ => plaster,
            };
            for b in -1..=1 {
                if r <= 105 || b != 0 || edge {
                    w.set_block(x, y, z + b, block);
                }
            }
            if edge || (73..=88).contains(&r) {
                w.set_block(x, y, z + 2, if edge { VERMILION } else { RED });
            }
        }
        for b in -4i32..=4 {
            let y = roof + 2 - b.abs() / 2;
            w.set_block(
                x,
                y,
                z + b,
                if b == 0 || b.abs() == 4 { RIDGE } else { TILE },
            );
            if b.abs() == 4 {
                w.set_block(x, y - 1, z + b, if a % 3 == 0 { GOLD } else { RED });
            }
            if b == 0 {
                w.set_block(
                    x,
                    y + 1,
                    z,
                    if d == 14 || d == 25 { GOLD } else { HALF_TILE },
                );
            }
        }
        if matches!(d, 11 | 18 | 24) {
            for y in roof - 4..roof {
                w.set_block(x, y, z + 4, LACQUER);
            }
            lamps.push((x, roof - 5, z + 4));
            w.set_block(x, roof - 6, z + 4, HALF_TILE);
        }
    }
    // A diagonal boardwalk connects the opening to the temple gallery.
    for i in 0..=17 {
        let z = -32 - i;
        let x = cx + (i * 12 + 8) / 17;
        let y = 64 + i / 4;
        for a in -3i32..=3 {
            w.set_block(x + a, y, z, if a.abs() == 3 { RED } else { state(5, 2) });
            if a.abs() == 3 && i % 4 == 0 {
                for h in elevation(x + a, z)..=y + 1 {
                    w.set_block(x + a, h, z, VERMILION);
                }
                lamps.push((x + a, y + 2, z));
            }
        }
    }
}

fn crossing(w: &mut ClientWorld, lamps: &mut Vec<(i32, i32, i32)>) {
    // Layered ribs trace the underside of a steep humpback bridge.
    for i in -19i32..=19 {
        let x = i - 2;
        let d = i.abs();
        let y = 73 - (d * d + 15) / 36;
        let base = if d >= 13 { POND } else { 70 - (d * d + 5) / 20 };
        for z in -24..=-20 {
            let rim = z == -24 || z == -20;
            w.set_block(x, y, z, if rim { RED } else { state(5, 2) });
            if rim {
                for h in base..y {
                    let block = if h == base || h == y - 1 {
                        VERMILION
                    } else if i % 4 == 0 {
                        DARK
                    } else {
                        LACQUER
                    };
                    w.set_block(x, h, z, block);
                }
                w.set_block(x, y + 1, z, LACQUER);
                w.set_block(x, y + 2, z, state(126, 4));
                if i % 4 == 0 {
                    for h in y..=y + 2 {
                        w.set_block(x, h, z, VERMILION);
                    }
                    w.set_block(x, y + 3, z, GOLD);
                    if z == -20 {
                        w.set_block(x, y, z + 1, DARK);
                        w.set_block(x, y - 1, z + 1, LACQUER);
                        lamps.push((x, y - 2, z + 1));
                        w.set_block(x, y - 3, z + 1, HALF_TILE);
                    }
                }
            }
        }
    }
    for (x, z) in [
        (-6, -5),
        (1, -8),
        (5, -1),
        (9, -11),
        (17, -8),
        (-12, -13),
        (0, -16),
        (13, -5),
    ] {
        for a in -1..=1 {
            w.set_block(x + a, 62, z, state(126, 5));
        }
        lamps.push((x, 63, z));
        w.set_block(x, 64, z, state(126, 4));
    }
}

// Approach lights and iris beds grow out of the pond on small mossy rocks.
fn pond_lanterns(w: &mut ClientWorld, lamps: &mut Vec<(i32, i32, i32)>) {
    for (x, z) in [(2, 1), (16, -11)] {
        for a in -2i32..=2 {
            for b in -2i32..=2 {
                let d = a * a + b * b;
                if d > 4 {
                    continue;
                }
                let n = noise(x + a, z + b);
                w.set_block(
                    x + a,
                    POND,
                    z + b,
                    if n % 3 == 0 { state(48, 0) } else { STONE },
                );
                if d < 2 || n % 3 == 0 {
                    w.set_block(x + a, POND + 1, z + b, if d == 0 { STONE } else { GRASS });
                    if d > 0 {
                        w.set_block(
                            x + a,
                            POND + 2,
                            z + b,
                            if n % 3 == 0 {
                                state(38, 1)
                            } else {
                                state(31, 1)
                            },
                        );
                    }
                }
                if d <= 1 {
                    w.set_block(x + a, 66, z + b, if d == 0 { RIDGE } else { HALF_TILE });
                }
            }
        }
        w.set_block(x, 63, z, state(139, 0));
        w.set_block(x, 64, z, STONE);
        lamps.push((x, 65, z));
        w.set_block(x, 67, z, HALF_TILE);
    }
}

fn cherry(world: &mut ClientWorld, x: i32, z: i32, r: i32) {
    let ground = elevation(x, z);
    let crown = ground + r + 4;
    let lean = if noise(x, z) % 2 == 0 { 1 } else { -1 };
    for h in ground + 1..=crown {
        world.set_block(x, h, z, LOG);
        if r >= 5 && h < crown - 2 {
            world.set_block(x + lean, h, z, LOG);
        }
    }
    for (dx, dz, offset) in [(lean, 0, 0), (-lean, 1, -2), (0, -1, -1)] {
        for k in 1..=r {
            let h = crown + offset - (r - k) / 2;
            let branch = if dx == 0 { state(17, 9) } else { state(17, 5) };
            world.set_block(x + k * dx, h, z + k * dz, branch);
        }
        blossom(world, x + r * dx, crown + offset, z + r * dz, r - 1);
    }
    blossom(world, x, crown + 1, z, r);
    blossom(world, x + lean * 2, crown, z + r / 2 + 1, r - 1);
}

fn garden(world: &mut ClientWorld) {
    // Keep the near bank low under the pagoda's silhouette.
    for (x, z, r) in [
        (-77, -78, 6),
        (-64, -67, 5),
        (-51, -56, 4),
        (-38, -57, 3),
        (-26, -59, 5),
        (-12, -63, 5),
        (22, -64, 5),
        (34, -60, 5),
        (58, -57, 6),
        (73, -67, 5),
        (-40, -41, 5),
        (-30, -42, 3),
        (-24, -42, 3),
        (-18, -49, 3),
        (12, -43, 4),
        (24, -55, 4),
        (29, -36, 3),
        (40, -44, 4),
        (51, -41, 5),
        (-27, -26, 4),
        (22, -27, 4),
        (38, -23, 5),
        (27, -10, 4),
    ] {
        cherry(world, x, z, r);
    }
    // The branch above the sitter crosses the top-right corner of the view.
    for y in 65..=72 {
        world.set_block(14, y, 7, LOG);
        if y <= 68 {
            world.set_block(14, y, 8, LOG);
        }
    }
    for i in 0..=5 {
        world.set_block(14 - i, 69 + i / 2, 7, state(17, 5));
        world.set_block(14 + i / 2, 69 + i / 2, 7 - i, state(17, 9));
    }
    for (x, y, z, r) in [
        (14, 73, 7, 4),
        (10, 72, 7, 3),
        (16, 72, 3, 3),
        (18, 71, 5, 3),
        (10, 73, 5, 2),
    ] {
        blossom(world, x, y, z, r);
    }
    for (x, z) in [(10, 8), (11, 9), (12, 10), (13, 9)] {
        world.set_block(x, 65, z, state(171, 6));
    }
    for (x, z) in [(11, 8), (13, 10)] {
        world.set_block(x, 65, z, state(38, 7));
    }
    for (x, z) in [
        (-2, 1),
        (-1, 0),
        (1, -1),
        (-4, -5),
        (8, -2),
        (9, -3),
        (13, 0),
        (3, -7),
        (0, -10),
        (-11, -11),
    ] {
        world.set_block(x, POND + 1, z, state(111, 0));
    }
}

pub(in super::super) fn build() -> Set {
    let mut world = ClientWorld::new();
    let mut lamps = Vec::new();
    landscape(&mut world);
    garden(&mut world);
    for temple in [
        Temple {
            x: -44,
            z: -86,
            base: 71,
            tiers: 3,
            radius: 20,
        },
        Temple {
            x: 52,
            z: -78,
            base: 72,
            tiers: 4,
            radius: 15,
        },
        Temple {
            x: 4,
            z: -60,
            base: 68,
            tiers: 1,
            radius: 13,
        },
    ] {
        temple.build(&mut world, &mut lamps);
    }
    moon_gate(&mut world, &mut lamps);
    crossing(&mut world, &mut lamps);
    pond_lanterns(&mut world, &mut lamps);
    finish(world, &lamps)
}
