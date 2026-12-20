//! Blue hour on an alpine tarn. The view looks north from the grassy point.
use super::*;

const WATER: u16 = state(9, 0);
const SPRUCE: u16 = state(5, 1);
const BEAM: u16 = state(17, 5);
const SLAB: u16 = state(126, 5);
const ROCK: u16 = state(1, 0);
const COBBLE: u16 = state(4, 0);
const ICE: u16 = state(174, 0);
const FALL_X: i32 = 32;
const CREST: i32 = -51;
type Lamps = Vec<(i32, i32, i32)>;

// Interpolate a coarse lattice so the same folds run down a whole rock face.
fn fold(x: i32, z: i32, scale: i32) -> i32 {
    let (a, b) = (x.div_euclid(scale), z.div_euclid(scale));
    let (u, v) = (x.rem_euclid(scale), z.rem_euclid(scale));
    let row = |j| (scale - u) * noise(a, j) + u * noise(a + 1, j);
    ((scale - v) * row(b) + v * row(b + 1)) / (scale * scale) - 128
}

fn elevation(x: i32, z: i32) -> i32 {
    let rough = fold(x, z, 5);
    // The grass under the avatar trails off into a rocky spit.
    if z >= 5 && x >= 6 {
        return if x >= 8 && z >= 8 && x + z >= 18 {
            64
        } else if x + z >= 16 {
            63
        } else {
            61
        };
    }
    let mut y = 61;
    if z < -54 {
        let u = x + fold(x + z / 3, z, 10) / 24;
        let v = z + rough / 30;
        // A chain of asymmetric spurs, with a much lower saddle behind the menu.
        for (a, b, peak, slope) in [
            (-121, -95, 112, 9),
            (-89, -103, 125, 11),
            (-65, -95, 109, 8),
            (-42, -104, 116, 10),
            (-27, -99, 100, 12),
            (-5, -105, 88, 7),
            (21, -98, 97, 9),
            (40, -105, 112, 12),
            (65, -100, 123, 10),
            (74, -97, 116, 12),
            (94, -96, 108, 8),
            (119, -105, 122, 10),
            (157, -105, 110, 9),
            (184, -105, 114, 7),
        ] {
            let ridge = (u - a + (v - b) / 3).abs() * slope / 10;
            let shoulder = (v - b).abs() * 6 / 5;
            y = y.max(peak - ridge.max(shoulder) - ridge.min(shoulder) / 2);
        }
        y += rough / 32 + noise(x, z) % 2;
    }
    // A lower, forested moraine between the water and the snow line.
    let shore = -61 + fold(x, 13, 12) / 12;
    let rise = (shore - z).max(0);
    y = y.max(61 + (rise * 2 / 3 + rough / 21).clamp(0, 20).min(rise));
    if z < -19 {
        let width = if x > 0 { 53 } else { 38 };
        let side = ((x - 6).abs() - width + rough / 12).max(0);
        y = y.max(61 + (side * 3 / 5).min((-z - 19) / 2));
    }

    // The falls cut a notch through two projecting ribs of granite.
    let d = (x - FALL_X).abs();
    if d < 30 && z < -30 {
        let cliff = CREST + rough / 16 + (12 - d).min(0) + 2;
        let crest = 90 + d.min(10) / 2 + rough / 16 - (d - 11).max(0) * 2;
        let ledge = crest - (z - cliff).max(0) * 5;
        let apron = 76 + rough / 12 - (z - cliff - 5).max(0) * 2 - (d - 14).max(0);
        y = y.max(ledge.min(93)).max(apron);
        // The channel opens diagonally toward the point, exposing the pool.
        if x < FALL_X - 6 && z >= CREST - 2 {
            y = y.min(61 + (CREST + 3 - z + d - 6).max(0) * 3);
        }
        if d <= 6 && z >= CREST - 4 {
            y = match z - CREST {
                ..=-1 => 91,
                0..=4 => 75,
                _ => 61,
            };
        }
    }

    // Stone terrace for the three gables, sloping east into the trees.
    if (-53..=-5).contains(&x) && (-73..=-39).contains(&z) {
        let grade = (z + 46).max(0) + ((x + 29).abs() - 20).max(0);
        if z >= -69 && grade == 0 {
            return 65;
        }
        y = y.max(65 - grade + rough / 80);
    }
    let point = (x + 17).abs() + (z + 8).abs();
    if point < 10 {
        y = y.max(68 - point * 2 / 3 + rough / 57);
    }
    y.max(61)
}

fn rock(x: i32, y: i32, z: i32) -> u16 {
    match fold(x + y / 4, z + y / 3, 5) + noise(x, y + z) % 33 {
        ..=-56 => state(159, 9),
        -55..=-19 => COBBLE,
        -18..=52 => ROCK,
        53..=92 => state(1, 5),
        _ => state(1, 3),
    }
}

fn terrain(world: &mut ClientWorld) {
    for z in -108..=14 {
        let span = (14 - z) * 6 / 5 + 5;
        // The ultrawide orbit exposes the right bank as well as the far ridge.
        let right = span * 4 / 3;
        for x in 8 - span..=8 + right {
            let top = elevation(x, z);
            let n = noise(x, z);
            if top == 61 {
                // Dark blue-green bed under animated water; paler in the shallows.
                let bottom = if z >= 1 && x + z > 9 {
                    state(13, 0)
                } else if fold(x, z, 7) > 24 {
                    state(168, 2)
                } else {
                    state(159, 9)
                };
                world.set_block(x, 61, z, bottom);
                world.set_block(x, 62, z, WATER);
                continue;
            }
            // Only fill faces exposed towards the eye, including vertical tears
            // in the height field along the cliffs.
            let toward = elevation(x + (8 - x).signum(), z);
            let front = elevation(x, z + 1);
            let base = top.min(toward.min(front) + 1);
            let frost = 95 + fold(x, z, 8) / 14 + n % 4;
            let cliff = (x - FALL_X).abs() <= 22 && z > -65 && z < -30;
            let grass =
                top < 87 && (top - base < 2 || top < 66) && (!cliff || top < 72 || n % 4 == 0);
            for y in base..=top {
                let surface = if y >= frost && (y == top || y >= frost + 5 || n % 3 == 0) {
                    if n % 11 == 0 && y < top { ICE } else { SNOW }
                } else if y == top && grass && top > 62 {
                    GRASS
                } else if y == 62 && top == 62 {
                    state(13, 0)
                } else if y >= top - 2 && grass {
                    state(3, 0)
                } else {
                    rock(x, y, z)
                };
                world.set_block(x, y, z, surface);
            }
            if grass && z < -18 && n % 7 == 0 && !(-51..=-8).contains(&x) {
                world.set_block(x, top + 1, z, state(31, 2));
            }
        }
    }
}

fn falls(world: &mut ClientWorld) {
    // Split around a rock tooth, then reunite in a wider lower curtain.
    // Pale stone behind flowing water picks out separate strands at dusk.
    for dx in -6i32..=6 {
        let x = FALL_X + dx;
        let split = matches!(dx, -6 | -5 | 2 | 3 | 6);
        // The channel is visible just above the break in the cliff.
        if !split {
            for z in CREST - 4..CREST {
                world.set_block(x, 92, z, WATER);
            }
        }
        for y in 76..=92 {
            let b = if split {
                rock(x, y, CREST)
            } else if (dx + 5) % 4 == 0 || y < 78 {
                state(1, 3)
            } else {
                ICE
            };
            world.set_block(x, y, CREST - 1, b);
            if split {
                if y < 81 + noise(x, 0) % 9 {
                    world.set_block(x, y, CREST, rock(x, y, CREST));
                }
            } else {
                world.set_block(x, y, CREST, state(8, 8));
            }
        }
        for step in 0..5 {
            let b = if split && step < 3 { COBBLE } else { WATER };
            world.set_block(x, 76, CREST + step, b);
        }
        let edge = CREST + 5;
        for y in 63..=76 {
            world.set_block(x, y, edge - 1, if dx % 4 == 0 { state(1, 3) } else { ICE });
            let boulder = match dx {
                -6 | 6 => 68,
                -5 | 1 | 2 => 65,
                3 | 5 => 64,
                _ => 62,
            };
            if y <= boulder {
                world.set_block(x, y, edge + 1, rock(x, y, edge));
            }
            world.set_block(x, y, edge, state(8, 8));
            if dx == -4 || dx == 0 || dx == 5 {
                world.set_block(x, y, edge + 1, state(8, 8));
            }
        }
        for i in 1..=5 {
            let n = noise(x, i);
            if n % 6 >= i && world.get_block(x, 63, edge + i) == 0 {
                world.set_block(x, 62, edge + i, if n % 3 == 0 { ICE } else { state(1, 3) });
                world.set_block(
                    x,
                    63,
                    edge + i,
                    if i == 1 && n % 2 == 0 {
                        WATER
                    } else {
                        state(78, 0)
                    },
                );
            }
        }
    }
}

// The old mule road crosses just above the lower curtain of water.
// Abutments step into the cliffs, leaving the plunge pool open underneath.
fn cliff_bridge(w: &mut ClientWorld, lamps: &mut Lamps) {
    for a in -13i32..=13 {
        let x = FALL_X + a;
        let d = a.abs();
        let base = match d {
            0..=3 => 79,
            4..=5 => 78,
            6 => 77,
            7 => 75,
            8 => 72,
            _ => 63,
        };
        for z in -45..=-43 {
            for y in base..=80 {
                let b = if y == 80 || y == base || d == 8 {
                    STONE
                } else if noise(x + y, z) % 4 == 0 {
                    state(98, 1)
                } else {
                    COBBLE
                };
                w.set_block(x, y, z, b);
            }
            for y in 81..=84 {
                w.set_block(x, y, z, 0);
            }
            if z != -44 {
                w.set_block(x, 81, z, if a % 5 == 0 { STONE } else { state(139, 0) });
                if a % 5 == 0 && z == -43 {
                    w.set_block(x, 82, z, RAIL);
                    lamps.push((x, 83, z));
                    w.set_block(x, 84, z, state(44, 5));
                }
            }
        }
        if d >= 8 {
            for k in 0..=1 {
                let z = -42 + k;
                let top = if d == 10 {
                    78 - k * 3
                } else {
                    65 + noise(x, z) % 6
                };
                for y in 62..=top {
                    w.set_block(x, y, z, if y == top { GRASS } else { rock(x, y, z) });
                }
                if noise(x, z) % 2 == 0 {
                    w.set_block(x, top + 1, z, PINE);
                }
            }
        }
    }
    for (a, z, h) in [(-10, -54, 8), (-7, -57, 6), (8, -56, 10), (11, -54, 7)] {
        pine(w, FALL_X + a, z, h);
    }
}

fn pine(world: &mut ClientWorld, x: i32, z: i32, h: i32) {
    let ground = elevation(x, z);
    for dy in 1..h {
        world.set_block(x, ground + dy, z, LOG);
    }
    for i in 0..h - 2 {
        let r = if i < 2 {
            0
        } else {
            (1 + i * 3 / h).min(3) - i % 2
        };
        for a in -r..=r {
            for b in -r..=r {
                let n = noise(x + a + 3 * i, z + b);
                if a * a + b * b > r * r + n % 3 || (a == 0 && b == 0 && i > 1) {
                    continue;
                }
                let y = ground + h + 1 - i;
                if world.get_block(x + a, y, z + b) == 0 {
                    world.set_block(x + a, y, z + b, PINE);
                }
            }
        }
    }
}

fn forest(world: &mut ClientWorld) {
    for row in 0..17 {
        for col in -18..=18 {
            let n = noise(col, row);
            let x = col * 5 + n % 4;
            let z = -93 + row * 4 + (n / 4) % 4;
            let ground = elevation(x, z);
            if !(64..=86).contains(&ground)
                || (x - 8).abs() > 19 - z
                || ((-54..=-5).contains(&x) && z >= -70)
                || ((FALL_X - 21..FALL_X + 10).contains(&x) && z >= -58)
                || (elevation(x, z + 1) - ground).abs() > 2
                || n % 5 == 0
            {
                continue;
            }
            pine(world, x, z, 8 + n % 10);
        }
    }
    for (x, z, h) in [
        (-53, -53, 18),
        (-51, -47, 13),
        (-48, -45, 10),
        (-7, -51, 15),
        (-7, -47, 10),
        (-16, -7, 17),
        (-15, -12, 10),
        (-13, -6, 8),
        (-20, -14, 13),
    ] {
        pine(world, x, z, h);
    }
}

// The ridge beams run all the way to the rear wall. Each wing shares a
// party wall with the hall, with a passage on each shared floor.
fn chalet(w: &mut ClientWorld, lamps: &mut Lamps, cx: i32, front: i32, radius: i32, peak: i32) {
    let hall = radius == 8;
    let back = -67;
    let oak = state(5, 2);
    let glass = state(95, 4);
    let books = state(47, 0);
    let floors = if hall { 3 } else { 2 };
    for dx in -radius - 2..=radius + 2 {
        let x = cx + dx;
        let d = dx.abs();
        let top = peak - d;
        for z in back - 1..=front + 4 {
            let trim = z >= front + 3 || z == back - 1;
            w.set_block(x, top - 1, z, if trim { BEAM } else { DARK });
            w.set_block(
                x,
                top,
                z,
                if d == 0 {
                    state(17, 9)
                } else {
                    state(if trim { 134 } else { 164 }, if dx < 0 { 0 } else { 1 })
                },
            );
            if d == 0 || d == radius + 2 {
                w.set_block(x, top + 1, z, SLAB);
            }
            if z == front + 3 && d <= radius {
                w.set_block(x, top - 2, z, if d % 3 == 0 { LOG } else { BEAM });
            }
        }
        if d > radius {
            continue;
        }
        let post = d == radius || (d + 1) % 4 == 0;
        for y in 66..top - 1 {
            let level = (y - 67).div_euclid(6);
            let j = (y - 67).rem_euclid(6);
            let portal = d <= 1 && j > 0 && j < 5 && level < floors;
            let block = match j {
                _ if y == 66 => STONE,
                0 if level <= floors => BEAM,
                _ if post => LOG,
                2..=4 if level < floors => glass,
                _ if level >= floors => oak,
                _ => SPRUCE,
            };
            w.set_block(x, y, back, if block == glass { oak } else { block });
            if !portal {
                w.set_block(x, y, front, block);
            }
            if post || block == BEAM {
                w.set_block(x, y, front + 1, if post { LOG } else { BEAM });
            }
            if d == radius {
                for z in back + 1..front {
                    if (-59..=-57).contains(&z)
                        && (1..=4).contains(&j)
                        && (0..2).contains(&level)
                        && (hall || dx.signum() != (cx + 29).signum())
                    {
                        continue;
                    }
                    let side = match (front - z) % 4 {
                        0 => LOG,
                        _ if j == 0 => state(17, 9),
                        _ if (2..=4).contains(&j) && level < floors => glass,
                        _ => SPRUCE,
                    };
                    w.set_block(x, y, z, side);
                }
            }
        }
        for f in 0..floors {
            let y = 67 + 6 * f;
            for z in back..=front + 4 {
                if f > 0 && dx == radius - 1 && (-65..=-61).contains(&z) {
                    continue;
                }
                let mat = if post {
                    state(17, 9)
                } else if z >= front {
                    SPRUCE
                } else {
                    oak
                };
                w.set_block(x, y, z, mat);
                if f == 0 && (z == front + 4 || d == radius) {
                    w.set_block(x, y - 1, z, STONE);
                }
            }
            if d > 2 || f > 0 || !hall {
                w.set_block(x, y + 1, front + 4, if post { LOG } else { RAIL });
                if f > 0 && d % 4 == 1 {
                    w.set_block(x, y + 2, front + 4, state(140, 2));
                }
            }
            if post {
                // Short posts leave the upper gallery open.
                let lintel = if f + 1 == floors && !(hall && d == 3) {
                    top - 3
                } else {
                    y + 5
                };
                for h in y + 1..=lintel {
                    w.set_block(x, h, front + 3, LOG);
                }
                for side in [-1, 1] {
                    w.set_block(
                        x + side,
                        y + 5,
                        front + 3,
                        state(134, if side == 1 { 5 } else { 4 }),
                    );
                }
            }
            if d == 2 && (f == 0 || hall) {
                w.set_block(x, y + 5, front + 2, BEAM);
                w.set_block(x, y + 4, front + 2, RAIL);
                lamps.push((x, y + 3, front + 2));
                w.set_block(x, y + 2, front + 2, SLAB);
            }
            if d % 4 == 1 {
                lamps.push((x, y + 3, front - 2));
                w.set_block(x, y + 4, front - 2, RAIL);
                w.set_block(x, y + 5, front - 2, BEAM);
            }
        }
    }
    for f in 0..floors {
        let y = 67 + f * 6;
        for side in [-1, 1] {
            let x = cx + side * (radius - 2);
            for z in back + 1..front {
                if (front - z) % 4 == 2 && (side == -1 || z > -60) {
                    lamps.push((cx + side * (radius - 1), y + 3, z));
                    for h in 4..=5 {
                        w.set_block(cx + side * (radius - 1), y + h, z, RAIL);
                    }
                }
                if (front - z) % 4 == 2 && side == 1 {
                    for dx in -radius + 1..radius {
                        if f + 1 == floors || dx != radius - 1 {
                            w.set_block(cx + dx, y + 5, z, BEAM);
                        }
                    }
                }
            }
            for dx in 2..radius - 1 {
                for h in 1..=4 {
                    w.set_block(
                        cx + side * dx,
                        y + h,
                        back + 1,
                        if h == 4 { BEAM } else { books },
                    );
                }
            }
            if hall {
                // A pair of long trestle tables beside the runner.
                for z in -60..=-54 {
                    w.set_block(x - side * 2, y + 1, z, state(126, 9));
                    for dir in [-1, 1] {
                        if z % 2 != 0 {
                            continue;
                        }
                        w.set_block(
                            x - side * 2 + dir,
                            y + 1,
                            z,
                            state(134, if dir < 0 { 1 } else { 0 }),
                        );
                    }
                    if z % 3 == 0 {
                        w.set_block(
                            x - side * 2,
                            y + 2,
                            z,
                            if z == -57 {
                                state(92, 0)
                            } else {
                                state(140, 1)
                            },
                        );
                    }
                }
            } else {
                for dz in [4, 5] {
                    w.set_block(
                        x,
                        y + 1,
                        front - dz,
                        if dz == 5 { state(35, 0) } else { state(35, 14) },
                    );
                }
                w.set_block(x, y + 1, front - 6, state(58, 0));
                w.set_block(x, y + 2, front - 6, state(140, 2));
            }
        }
        for dx in -1i32..=1 {
            for z in back + 4..front - 1 {
                w.set_block(cx + dx, y + 1, z, state(171, if dx == 0 { 14 } else { 1 }));
            }
        }
        // Masonry fireplace and mantel opposite the door.
        for dx in -2i32..=2 {
            for h in 1..=4 {
                let b = if h == 4 {
                    BEAM
                } else if dx.abs() == 2 || h == 3 {
                    COBBLE
                } else {
                    state(45, 0)
                };
                w.set_block(cx + dx, y + h, back + 2, b);
            }
        }
        lamps.push((cx, y + 1, back + 2));
        for dx in -2i32..=2 {
            w.set_block(cx + dx, y + 4, back + 3, state(126, 13));
            if dx.abs() == 2 {
                for h in 1..=3 {
                    w.set_block(cx + dx, y + h, back + 3, STONE);
                }
            } else {
                w.set_block(
                    cx + dx,
                    y + 1,
                    back + 3,
                    if dx == 0 { state(101, 0) } else { state(17, 5) },
                );
            }
        }
        // Lanterns carried by a beam over the dining room.
        if hall {
            for dx in [-2, 2] {
                w.set_block(cx + dx, y + 5, -58, BEAM);
                w.set_block(cx + dx, y + 4, -58, RAIL);
                lamps.push((cx + dx, y + 3, -58));
                w.set_block(cx + dx, y + 2, -58, SLAB);
            }
        }
        if f + 1 < floors {
            for step in 0..6 {
                w.set_block(cx + radius - 1, y + 1 + step, -60 - step, state(134, 3));
            }
        }
    }
    // Wide striped canvas over the riverside dining terrace.
    for a in -radius..=radius {
        for j in 0..=4 {
            w.set_block(
                cx + a,
                73 - j / 3,
                front + j,
                if a % 3 == 0 {
                    state(35, 0)
                } else {
                    state(35, 14)
                },
            );
        }
    }
}

// The inn's copper observatory sits on a tapered stone drum. Inside the
// lantern, a brass telescope faces the high pass over the lake.
fn observatory(w: &mut ClientWorld, lamps: &mut Lamps) {
    let (cx, cz) = (-13, -42);
    let copper = state(168, 2);
    for a in -8i32..=8 {
        for b in -8i32..=8 {
            let d = a.abs().max(b.abs()).max((a.abs() + b.abs() + 2) * 2 / 3);
            let x = cx + a;
            let z = cz + b;
            if d <= 7 {
                for y in 62..=88 {
                    let r = if y < 67 || y == 79 || y == 88 { 7 } else { 6 };
                    if d > r {
                        continue;
                    }
                    if y == 66 || y == 79 || y == 88 {
                        w.set_block(x, y, z, if d == 7 { STONE } else { SPRUCE });
                    } else if d == r {
                        let post = a.abs().min(b.abs()) >= 3 || a * b == 0;
                        if b > 0 && a.abs() <= 1 && (67..=71).contains(&y) {
                            continue;
                        }
                        let mat = match y {
                            80..=87 if !post => state(95, 3),
                            80..=87 => BEAM,
                            72..=76 if !post => state(95, 4),
                            67 | 78 => STONE,
                            _ if noise(x + y, z) % 4 == 0 => COBBLE,
                            _ => state(1, 6),
                        };
                        w.set_block(x, y, z, mat);
                    }
                }
            }
            // Stack staggered courses of oxidised copper with golden ribs.
            if d <= 8 {
                let top = match d {
                    8 => 89,
                    7 => 90,
                    6 => 92,
                    5 => 93,
                    4 => 94,
                    3 => 95,
                    _ => 96,
                };
                let bottom = match d {
                    7 => 89,
                    6 => 90,
                    5 => 92,
                    4 => 93,
                    3 => 94,
                    _ => top,
                };
                for y in bottom..=top {
                    w.set_block(
                        x,
                        y,
                        z,
                        if a * b == 0 || d <= 1 {
                            GOLD
                        } else if d == 8 {
                            DARK
                        } else {
                            copper
                        },
                    );
                }
            }
        }
    }
    for y in 97..=100 {
        w.set_block(cx, y, cz, if y == 100 { GOLD } else { RAIL });
    }
    for side in [-1, 1] {
        for b in -3..=3 {
            for y in 67..=70 {
                w.set_block(
                    cx + side * 4,
                    y,
                    cz + b,
                    if y == 70 { BEAM } else { state(47, 0) },
                );
            }
            if b % 3 == 0 {
                lamps.push((cx + side * 4, 84, cz + b));
                lamps.push((cx + side * 3, 73, cz + b));
            }
        }
    }
    for y in 67..=80 {
        w.set_block(cx - 1, y, cz - 4, LOG);
        w.set_block(cx - 1, y, cz - 3, state(65, 3));
    }
    for y in 80..=82 {
        w.set_block(cx, y, cz, RAIL);
    }
    for a in -2..=4 {
        w.set_block(
            cx + a,
            83 + (a + 2) / 3,
            cz,
            if a % 3 == 0 { GOLD } else { DARK },
        );
    }
    for a in -2..=2 {
        for j in 0..=3 {
            w.set_block(cx + a, 66 - j, cz + 7 + j, state(134, 3));
        }
    }
}

fn lodge(w: &mut ClientWorld, lamps: &mut Lamps) {
    chalet(w, lamps, -42, -54, 5, 87);
    chalet(w, lamps, -16, -54, 5, 84);
    chalet(w, lamps, -29, -49, 8, 93);
    for x in [-42, -29, -16] {
        let cap = if x == -29 { 95 } else { 87 };
        for y in 68..=cap {
            for dx in -1..=1 {
                w.set_block(
                    x + dx,
                    y,
                    -66,
                    if y == cap || y == cap - 2 {
                        STONE
                    } else {
                        state(45, 0)
                    },
                );
            }
        }
    }
    for dx in -3i32..=3 {
        for i in 0..=4 {
            let y = 67 - i;
            let x = -29 + dx;
            let z = -45 + i;
            if dx.abs() == 3 {
                w.set_block(x, y, z, STONE);
                w.set_block(x, y + 1, z, RAIL);
                if i == 0 {
                    lamps.push((x, y + 2, z));
                }
            } else {
                w.set_block(x, y, z, state(134, 3));
            }
        }
    }
    observatory(w, lamps);
}

fn jetty(world: &mut ClientWorld, lamps: &mut Lamps) {
    for z in -40..=-31 {
        let end = z >= -34;
        let right = if end { -16 } else { -27 };
        for x in -31..=right {
            world.set_block(
                x,
                63,
                z,
                if (x - z) % 7 == 0 {
                    state(5, 0)
                } else {
                    SPRUCE
                },
            );
        }
    }
    for (x, z) in [
        (-32, -41),
        (-26, -41),
        (-32, -36),
        (-26, -36),
        (-32, -31),
        (-26, -31),
        (-21, -31),
        (-16, -31),
        (-16, -35),
        (-21, -35),
    ] {
        for y in 61..=64 {
            world.set_block(x, y, z, LOG);
        }
        if z == -31 || z == -41 {
            world.set_block(x, 65, z, RAIL);
            lamps.push((x, 66, z));
            world.set_block(x, 67, z, SLAB);
        } else {
            world.set_block(x, 65, z, SLAB);
        }
    }
    for x in -25..=-23 {
        world.set_block(
            x,
            64,
            -33,
            if x == -23 {
                state(170, 0)
            } else {
                state(17, 9)
            },
        );
    }
    for (cx, z) in [(-20, -28), (-2, -19)] {
        // Shallow clinker hulls, with a sheer at bow and stern and oak thwarts.
        for dx in -4i32..=4 {
            let x = cx + dx;
            let d = dx.abs();
            world.set_block(
                x,
                63,
                z,
                if d == 4 {
                    DARK
                } else if d == 1 {
                    state(126, 0)
                } else {
                    SPRUCE
                },
            );
            for side in [-1, 1] {
                if d < 4 {
                    world.set_block(x, 63, z + side, if d == 3 { DARK } else { SLAB });
                }
            }
            if d == 4 {
                world.set_block(x, 64, z, SLAB);
            }
        }
    }
    // Continue the jetty to the rotating dome.
    for x in -16..=-11 {
        for z in -32..=-30 {
            world.set_block(x, 63, z, SPRUCE);
        }
    }
    // A small paddle steamer, with a glazed passenger cabin, a red funnel
    // and twin paddle boxes, rides low in the right-hand reach.
    for a in -10i32..=10 {
        let x = 20 + a;
        let width = (10 - a.abs()).min(3);
        for b in -width..=width {
            let z = -22 + b;
            world.set_block(x, 63, z, DARK);
            world.set_block(x, 64, z, if b.abs() == width { RED } else { SPRUCE });
            if a.abs() <= 6 && b.abs() <= 2 {
                for y in 65..=68 {
                    if b.abs() == 2 || a.abs() == 6 || y == 68 {
                        let block = if y == 68 {
                            DARK
                        } else if a % 3 == 0 || y == 65 {
                            state(35, 0)
                        } else {
                            state(95, 4)
                        };
                        world.set_block(x, y, z, block);
                    }
                }
                if a % 3 == 1 && b == 1 {
                    lamps.push((x, 66, z));
                }
            }
        }
    }
    for a in [18, 23] {
        for y in 69..=73 {
            world.set_block(a, y, -22, if y == 73 || y == 69 { DARK } else { RED });
        }
    }
    for a in -2i32..=2 {
        for b in -2i32..=2 {
            if a * a + b * b <= 6 {
                world.set_block(20 + a, 64 + b, -18, if a * b == 0 { BEAM } else { DARK });
            }
        }
    }
}

fn point(world: &mut ClientWorld) {
    // Reeds and low islands break the otherwise straight edge of the water.
    for (x, z) in [(0, 4), (4, 5), (16, 2), (-5, -7)] {
        for a in -2i32..=2 {
            for b in -1i32..=1 {
                if a.abs() + b.abs() > 2 {
                    continue;
                }
                let n = noise(x + a, z + b);
                let top = if a.abs() + b.abs() <= 1 { 63 } else { 62 };
                world.set_block(
                    x + a,
                    top,
                    z + b,
                    if n % 4 == 0 {
                        state(48, 0)
                    } else {
                        rock(x + a, top, z + b)
                    },
                );
                if top == 63 && n % 2 == 0 {
                    world.set_block(x + a, 64, z + b, state(83, 0));
                    if n % 3 == 0 {
                        world.set_block(x + a, 65, z + b, state(83, 0));
                    }
                }
            }
        }
    }
    for (x, z, block) in [
        (9, 9, state(38, 3)),
        (11, 8, state(31, 2)),
        (12, 9, state(38, 8)),
        (13, 8, PINE),
        (13, 9, PINE),
        (14, 7, PINE),
        (12, 7, state(31, 2)),
        (8, 9, state(31, 1)),
    ] {
        world.set_block(x, elevation(x, z) + 1, z, block);
    }
    for (x, z) in [
        (2, 1),
        (4, 2),
        (0, -3),
        (1, -4),
        (6, 3),
        (12, -4),
        (15, -2),
        (14, -1),
    ] {
        world.set_block(x, 63, z, state(111, 0));
    }
}

pub(in super::super) fn build() -> Set {
    let mut world = ClientWorld::new();
    let mut lamps = Vec::new();
    terrain(&mut world);
    falls(&mut world);
    cliff_bridge(&mut world, &mut lamps);
    forest(&mut world);
    lodge(&mut world, &mut lamps);
    jetty(&mut world, &mut lamps);
    point(&mut world);
    // A fisher's landing, with a pile of cut timber and a bait lantern.
    for x in 0..=7 {
        for z in 3..=6 {
            world.set_block(x, 63, z, if x % 3 == 0 { BEAM } else { SPRUCE });
        }
    }
    for x in [0, 6] {
        for y in 61..=64 {
            world.set_block(x, y, 3, LOG);
        }
    }
    lamps.push((0, 65, 3));
    world.set_block(0, 66, 3, SLAB);
    for x in 1..=3 {
        for z in 4..=6 {
            world.set_block(x, 64, z, state(17, 9));
        }
    }
    finish(world, &lamps)
}

pub(super) fn spray(batch: &mut LitEntityBatch, time: f32) {
    // Foam accelerates off both ledges and expands in the impact pools.
    for i in 0..132 {
        let n = i as f32;
        let seed = noise(i, 13) as f32 / 256.;
        let u = (seed + time * (0.50 + 0.19 * (n * 0.42).fract())).fract();
        let lower = i % 2 == 0;
        let lane = [-4, -3, -2, -1, 0, 1, 4, 5][i as usize % 8];
        let x = FALL_X as f32 + lane as f32 + 0.5 + (n * 2.39).sin() * 0.32;
        let z = if lower {
            (CREST + 7) as f32
        } else {
            (CREST + 1) as f32
        };
        let (top, drop) = if lower { (77., 14.) } else { (93., 16.) };
        let mist = i % 3 == 0;
        let (y, r, h, a) = if mist {
            (
                top - drop + u * 1.6,
                0.28 + u * 0.74,
                0.25 + u * 0.56,
                (1. - u) * 0.43,
            )
        } else {
            (
                top - drop * u * u,
                0.079,
                0.16 + u * 0.56,
                0.54 * u * (1. - u) * 2.,
            )
        };
        sprite(
            batch,
            vec3(x, y, z + 0.18 + u * 0.5),
            Vec3::X * r,
            -Vec3::Y * h,
            [0.81, 0.95, 1., a],
            false,
        );
    }
}
