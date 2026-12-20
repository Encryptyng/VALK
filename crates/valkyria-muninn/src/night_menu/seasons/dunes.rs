//! The cliff of the falcon and the hanging gardens at sunset.
use super::*;

const LIMESTONE: u16 = state(24, 0);
const CARVED: u16 = state(24, 1);
const OCHRE: u16 = state(159, 4);
const TURQUOISE: u16 = state(35, 9);
const IVORY: u16 = state(155, 0);
const INK: u16 = state(159, 15);
const DUST: u16 = state(12, 0);
const RIVER: i32 = 60;
const GATE: i32 = -18;

type Lamps = Vec<(i32, i32, i32)>;

pub(in super::super) fn build() -> Set {
    let mut world = ClientWorld::new();
    let w = &mut world;
    let mut lamps = Vec::new();

    banks(w);
    pyramid(w, -54, -115, 127);
    pyramid(w, 68, -112, 119);
    temple(w, &mut lamps);
    sanctuary(w, &mut lamps);
    colonnade(w, &mut lamps);
    barge(w, &mut lamps);
    // Reflecting pools mark the approach to the cliff.
    for x in -18i32..=2 {
        for z in -16i32..=-6 {
            let a = (x + 8).abs();
            let b = (z + 11).abs();
            let d = a.max(2 * b);
            w.set_block(
                x,
                58,
                z,
                if d == 10 {
                    CARVED
                } else if d == 8 {
                    BLUE
                } else {
                    SAND
                },
            );
            if d < 8 {
                w.set_block(x, 58, z, TURQUOISE);
                w.set_block(x, 59, z, state(9, 0));
            } else {
                w.set_block(x, 59, z, if d == 10 { CARVED } else { GOLD });
            }
        }
    }
    for (x, z, h, lean) in [
        (-19, -5, 14, 1),
        (-21, -14, 8, -1),
        (-13, -9, 6, 1),
        (1, -10, 8, 1),
        (11, -42, 7, 1),
        (16, -49, 9, 1),
        (20, -47, 5, -1),
        (28, -32, 8, 1),
        (32, -28, 6, -1),
        (36, -10, 10, 1),
        (30, -7, 8, 1),
    ] {
        palm(w, x, z, h, lean);
    }
    balcony(w, &mut lamps);
    finish(world, &lamps)
}

fn banks(w: &mut ClientWorld) {
    // Cut a bend through the dunes. The dry sand flattens out into a plaza
    // under the gate, with a damp fringe and clumps of reeds at the water.
    for z in -116i32..=15 {
        let d = 14 - z;
        let width = d * 4 / 3 + 8;
        let bend = (z as f32 * 0.125).sin();
        for x in 8 - width..=8 + width {
            let shore = ((x as f32 - 17. + bend * 3.) / 13.).powi(2)
                + ((z as f32 + 22.) / 24.).powi(2)
                + 0.055 * (x as f32 * 0.7 + z as f32 * 0.43).cos();
            let n = noise(x, z);
            if shore < 1. {
                w.set_block(x, RIVER - 1, z, if shore < 0.75 { TURQUOISE } else { DUST });
                w.set_block(x, RIVER, z, state(9, 0));
                if shore > 0.85 && n % 17 == 0 {
                    w.set_block(x, RIVER + 1, z, state(111, 0));
                }
                continue;
            }
            let a = x as f32;
            let b = z as f32;
            let dunes =
                11. + 6. * (a * 0.074 + b * 0.047).sin() + 3. * (b * 0.16 - a * 0.052).cos();
            let ridge = (x.abs() - 43).max(-z - 45).max(0);
            let mut y = 57
                + (dunes as i32)
                    .min(ridge / 2)
                    .max((4. - (shore - 1.) * 5.).ceil() as i32);
            if (-39..=3).contains(&x) && (-60..=-37).contains(&z) {
                y = y.min(59);
            }
            if (29..=69).contains(&x) && (-60..=-36).contains(&z) {
                y = y.min(60);
            }
            w.set_block(
                x,
                y,
                z,
                if shore < 1.13 && n % 3 != 0 {
                    GRASS
                } else {
                    DUST
                },
            );
            if shore < 1.95 {
                w.set_block(x, y - 1, z, DUST);
            }
            if shore < 1.15 && n % 4 == 0 {
                for j in 1..=1 + n % 3 {
                    w.set_block(x, y + j, z, state(83, 0));
                }
            } else if shore >= 1.15 && n == 7 && z > -48 {
                w.set_block(x, y + 1, z, state(32, 0));
            }
        }
    }
}

fn pyramid(w: &mut ClientWorld, x: i32, z: i32, top: i32) {
    // The courses meet at their edges. Only one flank and the front slope
    // are visible, with a pale casing still intact below the pyramidion.
    let side = (8 - x).signum();
    for y in 57..=top {
        let r = (top - y) * 4 / 5;
        let stone = |u: i32, v: i32| match r {
            0..=4 => GOLD,
            5 => OCHRE,
            6..=8 => IVORY,
            9..=14 if noise(u, v) % 7 > r - 9 => IVORY,
            _ if r % 9 == 0 || noise(u, v) % 8 == 0 => LIMESTONE,
            _ => SAND,
        };
        for u in -r..=r {
            w.set_block(x + u, y, z + r, stone(u, y));
        }
        for v in -r..r {
            w.set_block(x + side * r, y, z + v, stone(v, y));
        }
    }
}

// A closed perimeter provides a hollow shell between the floor slabs.
fn course(w: &mut ClientWorld, x: i32, y: i32, z: i32, r: i32, depth: i32, mat: u16) {
    for dx in -r..=r {
        w.set_block(x + dx, y, z, mat);
        if depth > 1 {
            w.set_block(x + dx, y, z - depth + 1, mat);
        }
        if dx.abs() == r {
            for j in 1..depth - 1 {
                w.set_block(x + dx, y, z - j, mat);
            }
        }
    }
}

fn slab(w: &mut ClientWorld, x: i32, y: i32, z: i32, r: i32, depth: i32, mat: u16) {
    for dx in -r..=r {
        for j in 0..depth {
            w.set_block(x + dx, y, z - j, mat);
        }
    }
}

fn temple(w: &mut ClientWorld, lamps: &mut Lamps) {
    for y in 57..60 {
        course(w, GATE, y, -24, 24, 20, LIMESTONE);
    }
    slab(w, GATE, 60, -24, 24, 20, SAND);
    for j in 1..=3 {
        slab(w, GATE, 60 - j, -24 + 2 * j, 6 + j, 2, SAND);
    }
    for side in [-1, 1] {
        let x = GATE + 13 * side;
        // Battered pylon with a projecting cavetto and a painted reed frieze.
        for y in 61..=81 {
            let inset = (y - 61) / 7;
            let r = 8 - inset;
            let z = -37 - inset;
            course(
                w,
                x,
                y,
                z,
                r,
                9 - inset,
                if y % 6 == 0 { LIMESTONE } else { SAND },
            );
            for dx in -r..=r {
                let trim = match y {
                    61 | 78 => OCHRE,
                    62 | 79 => BLUE,
                    80 if dx % 3 == 0 => RED,
                    80 => TURQUOISE,
                    81 => GOLD,
                    _ if dx.abs() == r => CARVED,
                    _ => continue,
                };
                w.set_block(x + dx, y, z, trim);
            }
        }
        slab(w, x, 82, -38, 7, 9, CARVED);
        slab(w, x, 83, -37, 8, 11, SAND);
    }
    falcon_gate(w, lamps);
}

// The cliffs fold round an enormous carved falcon. The central threshold
// runs under its projecting beak and remains open to the funerary chapel.
fn falcon_gate(w: &mut ClientWorld, lamps: &mut Lamps) {
    for a in -45i32..=34 {
        let d = a.abs();
        let x = GATE + a;
        if d < 14 {
            continue;
        }
        let spur = noise(a.div_euclid(5), 41) % 8;
        let roof = if a < 0 { 89 } else { 85 } + spur - (d - 20).max(0) + noise(a, 12) % 3;
        for y in 57..=roof {
            let z = -35 - (y - 57) / 6 + spur / 2 + noise(a.div_euclid(3), y / 5) % 3;
            let block = match (y + noise(a / 3, y / 7) % 2).rem_euclid(12) {
                0 | 1 => state(179, 0),
                2 => state(159, 1),
                3..=6 => OCHRE,
                7 | 11 => LIMESTONE,
                _ => state(172, 0),
            };
            for j in 0..=4 {
                if z - j >= -37 || y >= 83 || d > 21 {
                    w.set_block(x, y, z - j, block);
                }
            }
            if y == roof {
                for b in -53..z {
                    w.set_block(x, y, b, DUST);
                }
            }
        }
    }
    for a in -16i32..=16 {
        let d = a.abs();
        let x = GATE + a;
        for h in 1i32..=31 {
            let y = 60 + h;
            let width = match h {
                1..=11 => 15,
                12..=21 => 16,
                22..=25 => 14,
                26..=28 => 12,
                29..=30 => 9,
                _ => 6,
            };
            if d > width || (d <= 3 && h <= 10) {
                continue;
            }
            let brow = h == 22 + (d - 3).max(0) / 3 && d <= 9;
            let stripe = (h + d / 4).rem_euclid(4);
            let block = match (d, h) {
                (4, 1..=11) => GOLD,
                (5, 1..=11) => INK,
                (0..=3, 11) => GOLD,
                (_, 1..=10) if stripe == 0 => TURQUOISE,
                (_, 1..=10) => BLUE,
                (_, _) if brow => INK,
                (3..=7, 19..=20) => INK,
                (2..=8, 18..=21) => GOLD,
                (0..=8, 14..=24) => state(168, 2),
                (_, 25 | 26) => GOLD,
                (_, _) if stripe == 0 || d == width => GOLD,
                _ => BLUE,
            };
            let front = -31 - (d - 8).max(0) / 2 - (h - 25).max(0) / 3;
            w.set_block(x, y, front, block);
            if d == width || (d == 4 && h <= 11) || h == 31 || h == 11 {
                for z in -40..front {
                    w.set_block(x, y, z, if d == 4 { CARVED } else { block });
                }
            }
            if (3..=8).contains(&d) && h == 17 {
                w.set_block(x, y, -30, GOLD);
            }
            if d == 5 && h == 19 {
                lamps.push((x, y, -30));
            }
            if (11..=21).contains(&h) && d <= (h - 10) / 3 {
                let beak = -26 - (h - 15).abs() / 2;
                for z in -30..=beak {
                    w.set_block(
                        x,
                        y,
                        z,
                        if h <= 12 {
                            INK
                        } else if d == 0 {
                            GOLD
                        } else {
                            OCHRE
                        },
                    );
                }
            }
        }
    }
    for side in [-1, 1] {
        let x = GATE + side * 12;
        for y in 61..=70 {
            course(
                w,
                x,
                y,
                -25,
                2,
                7,
                if y == 61 || y == 68 { GOLD } else { CARVED },
            );
        }
        slab(w, x, 71, -24, 3, 7, INK);
        for a in -2..=2 {
            lamps.push((x + a, 72, -26));
            if a % 2 == 0 {
                w.set_block(x + a, 73, -26, state(51, 0));
            }
        }
        obelisk(w, lamps, GATE + side * 23, -34);
        for z in [-24, -18] {
            for y in 57..=64 {
                course(
                    w,
                    GATE + side * 6,
                    y,
                    z,
                    1,
                    3,
                    if y % 3 == 0 { BLUE } else { CARVED },
                );
            }
            lamps.push((GATE + side * 6, 65, z - 1));
        }
    }
}

// Inlaid processional way through the pylons and into a two-aisle
// hypostyle hall. The side chapels share a wall with the main chamber.
fn sanctuary(w: &mut ClientWorld, lamps: &mut Lamps) {
    for z in -59..=-24 {
        for a in -19i32..=19 {
            let d = a.abs();
            let x = GATE + a;
            if z <= -44 || d < 4 {
                let stone = match d {
                    0..=1 if z % 6 == 0 => TURQUOISE,
                    0..=1 => BLUE,
                    2 => GOLD,
                    3 => INK,
                    _ if (z + a).rem_euclid(5) == 0 => CARVED,
                    _ => SAND,
                };
                w.set_block(x, 60, z, stone);
            }
            if z > -46 {
                continue;
            }
            for y in 61..=75 {
                let band = match y {
                    61 | 73 => BLUE,
                    62 | 74 => GOLD,
                    75 => TURQUOISE,
                    _ if a % 4 == 0 => CARVED,
                    _ => LIMESTONE,
                };
                if z == -59
                    || d == 19
                    || (z == -46 && !(d < 4 && y < 72) && !((11..=13).contains(&d) && y < 67))
                {
                    w.set_block(x, y, z, band);
                }
            }
            let star = (a + z).rem_euclid(5) == 0 && z % 3 == 0;
            w.set_block(x, 76, z, if star { GOLD } else { BLUE });
            if d == 19 || z == -59 {
                w.set_block(x, 77, z, CARVED);
            }
        }
    }
    for side in [-1, 1] {
        let tower = GATE + side * 13;
        for y in 61..=81 {
            let z = -37 - (y - 61) / 7;
            for a in -1..=1 {
                if y <= 66 {
                    w.set_block(tower + side * a, y, -45, 0);
                }
            }
            // Tall glazed lancets with a projecting stone surround.
            for a in [-4, 0, 4] {
                let x = tower + a;
                if (69..=75).contains(&y) {
                    w.set_block(
                        x,
                        y,
                        z,
                        if y == 69 || y == 75 {
                            GOLD
                        } else {
                            state(95, 4)
                        },
                    );
                    for j in [-1, 1] {
                        w.set_block(x + j, y, z + 1, CARVED);
                    }
                    if y == 72 {
                        lamps.push((x, y, z - 1));
                    }
                }
            }
        }
        slab(w, tower, 68, -39, 6, 6, CARVED);
        for y in 61..=69 {
            w.set_block(tower, y, -42, state(65, 3));
            w.set_block(tower, y, -43, CARVED);
        }
        for a in [6, 14] {
            for z in [-49, -55] {
                lotus(w, lamps, GATE + side * a, 60, z);
            }
        }
        // Offering benches, jars and votive lights in the outer aisles.
        for z in -57..=-48 {
            let x = GATE + side * 17;
            w.set_block(x, 61, z, CARVED);
            w.set_block(x, 62, z, INK);
            if z % 3 == 0 {
                w.set_block(x, 63, z, OCHRE);
                w.set_block(x, 64, z, state(140, 0));
            } else if z % 3 == -1 {
                lamps.push((x, 63, z));
            }
        }
        for z in [-42, -52, -57] {
            let x = GATE + side * 3;
            w.set_block(x, 61, z, INK);
            w.set_block(x, 62, z, GOLD);
            lamps.push((x, 63, z));
        }
    }
    // A lapis and gold funerary mask in a stepped niche.
    for h in 0..=10 {
        let r = match h {
            0 | 1 => 4,
            2..=4 => 2,
            5..=8 => 3,
            9 => 2,
            _ => 1,
        };
        for a in -r..=r {
            let mat = match (h, i32::abs(a)) {
                (0, _) => CARVED,
                (1, _) => INK,
                (2, 0) => BLUE,
                (6, 1) => INK,
                (9, 0) => RED,
                (_, 2..=3) if h % 2 == 0 => BLUE,
                _ => GOLD,
            };
            w.set_block(GATE + a, 61 + h, -57, mat);
            w.set_block(GATE + a, 61 + h, -58, BLUE);
        }
    }
    for h in 2..=5 {
        w.set_block(GATE, 61 + h, -56, if h % 2 == 0 { BLUE } else { GOLD });
    }
    for a in [-4, 4] {
        lamps.push((GATE + a, 68, -58));
    }
}

fn lotus(w: &mut ClientWorld, lamps: &mut Lamps, x: i32, base: i32, z: i32) {
    for h in 1..=15 {
        let (r, mat) = match h {
            1 | 12 => (2, CARVED),
            2 | 11 => (1, GOLD),
            13 => (2, TURQUOISE),
            14 => (2, BLUE),
            15 => (2, OCHRE),
            _ => (1, SAND),
        };
        course(w, x, base + h, z + r, r, 2 * r + 1, mat);
        if (4..=9).contains(&h) {
            w.set_block(
                x,
                base + h,
                z + 1,
                if h % 3 == 0 { TURQUOISE } else { CARVED },
            );
        }
    }
    lamps.push((x, base + 13, z + 2));
}

fn obelisk(w: &mut ClientWorld, lamps: &mut Lamps, x: i32, z: i32) {
    for y in 60..=84 {
        let (r, mat) = match y {
            60 | 62 => (2, CARVED),
            61 => (2, BLUE),
            63 | 81 => (1, OCHRE),
            82 => (1, GOLD),
            83..=84 => (0, GOLD),
            _ => (1, SAND),
        };
        course(w, x, y, z + r, r, 2 * r + 1, mat);
        if (64..=80).contains(&y) {
            w.set_block(
                x,
                y,
                z + 1,
                match y % 5 {
                    0 => BLUE,
                    1 => CARVED,
                    2 => RED,
                    _ => OCHRE,
                },
            );
        }
    }
    lamps.push((x, 62, z + 2));
}

fn colonnade(w: &mut ClientWorld, lamps: &mut Lamps) {
    for y in 57..=60 {
        course(w, 49, y, -36, 18, 24, LIMESTONE);
    }
    slab(w, 49, 61, -36, 18, 24, SAND);
    for x in (34..=64).step_by(6) {
        for z in [-40, -48, -56] {
            lotus(w, lamps, x, 61, z);
        }
    }
    for y in 62..=76 {
        for x in 31..=67 {
            let mat = match y {
                62 | 74 => GOLD,
                63 | 75 => BLUE,
                _ if x % 3 == 0 => CARVED,
                _ => LIMESTONE,
            };
            w.set_block(x, y, -59, mat);
        }
        for x in [31, 67] {
            for z in -58..=-43 {
                let b = if z % 4 == 0 {
                    CARVED
                } else if (66..=72).contains(&y) {
                    state(95, 3)
                } else {
                    SAND
                };
                w.set_block(x, y, z, b);
            }
        }
    }
    for (y, mat) in [(77, LIMESTONE), (78, RED), (79, CARVED)] {
        course(w, 49, y, -37, 19, 24, mat);
    }
    // Skylight over the long central pool.
    for x in 31..=67 {
        for z in -59..=-38 {
            let d = i32::abs(x - 49);
            if d >= 3 || z >= -42 || z <= -56 {
                w.set_block(x, 77, z, if d == 3 { GOLD } else { BLUE });
            }
            if d <= 3 && (-56..=-42).contains(&z) {
                w.set_block(
                    x,
                    61,
                    z,
                    if d == 3 || z == -56 || z == -42 {
                        TURQUOISE
                    } else {
                        state(9, 0)
                    },
                );
                w.set_block(x, 60, z, INK);
            }
        }
    }
    // A stepped landing and a row of painted mooring posts.
    for step in 1..=4 {
        slab(
            w,
            47,
            61 - step,
            -36 + step * 2,
            8 + step,
            2,
            if step % 2 == 0 { CARVED } else { SAND },
        );
    }
    for x in [34, 40, 52, 58] {
        for y in 57..=64 {
            w.set_block(x, y, -34, if y == 63 { GOLD } else { BLUE });
        }
        lamps.push((x, 65, -34));
        w.set_block(x, 66, -34, state(44, 1));
    }
    for x in [46, 52] {
        for z in [-56, -49, -42] {
            lamps.push((x, 62, z));
        }
    }
    // Three hanging gardens step back from the skylight of the baths.
    for tier in 0i32..3 {
        let base = 79 + tier * 5;
        let r = 16 - tier * 4;
        let z = -39 - tier * 2;
        let depth = 20 - tier * 4;
        for a in -r..=r {
            let x = 49 + a;
            for b in 0..depth {
                let edge = a.abs() == r || b == 0 || b == depth - 1;
                if a.abs() >= 3 || b == 0 || b == depth - 1 {
                    w.set_block(x, base, z - b, if edge { CARVED } else { GRASS });
                }
                if edge {
                    let n = noise(x, z - b);
                    if n % 4 != 0 {
                        w.set_block(x, base + 1, z - b, state(18, 4));
                    }
                    if b == 0 && n % 2 == 0 {
                        for i in 0..=n % 4 {
                            w.set_block(x, base - i, z + 1, state(18, 7));
                        }
                    }
                }
            }
            if a % 4 == 0 {
                for h in 1..=4 {
                    w.set_block(x, base + h, z - 2, if h == 4 { GOLD } else { IVORY });
                    w.set_block(x, base + h, z - depth + 2, IVORY);
                }
                lamps.push((x, base + 3, z - 1));
            }
            for b in 1..=3 {
                w.set_block(
                    x,
                    base + 5,
                    z - b,
                    if b == 1 { TURQUOISE } else { LIMESTONE },
                );
            }
        }
    }
    for x in [36, 62] {
        for y in 62..=80 {
            w.set_block(x, y, -36, state(8, 8));
            for a in [-1, 1] {
                w.set_block(x + a, y, -36, if y % 5 == 0 { GOLD } else { CARVED });
            }
        }
        for z in -39..=-36 {
            w.set_block(x, 80, z, state(9, 0));
        }
    }
    for x in [42, 56] {
        for y in 89..=96 {
            w.set_block(x, y, -48, state(17, 3));
        }
        for a in -4i32..=4 {
            for b in -4i32..=4 {
                if a.abs() == b.abs() || a * b == 0 {
                    w.set_block(x + a, 97 - a.abs().max(b.abs()) / 2, -48 + b, state(18, 7));
                }
            }
        }
    }
}

fn palm(w: &mut ClientWorld, x: i32, z: i32, h: i32, lean: i32) {
    let curve = |j: i32| lean * j.max(0).pow(2) * 3 / (h * h);
    for j in -3..=h {
        let y = RIVER + j;
        w.set_block(x + curve(j), y, z, state(17, 3));
        if j > 0 && curve(j) != curve(j - 1) {
            w.set_block(x + curve(j - 1), y, z, state(17, 7));
        }
    }
    let cx = x + curve(h);
    let cy = RIVER + h;
    for (a, b) in [
        (-1i32, 0),
        (1, 0),
        (0, 1),
        (0, -1),
        (-1, -1),
        (-1, 1),
        (1, -1),
        (1, 1),
    ] {
        let len = (if a * b != 0 { 3 } else { 4 }) + h / 13;
        for i in 0..=len {
            let u = cx + a * i;
            let v = z + b * i;
            let y = cy + 2 - (i - 2) * (i - 2) / 4 - (a * b).abs();
            let leaf = if i == len || i == 1 {
                state(18, 7)
            } else {
                state(18, 4)
            };
            w.set_block(u, y, v, leaf);
            if i >= 2 && i < len {
                w.set_block(u + b, y, v, leaf);
                w.set_block(u, y - 1, v, leaf);
            }
            if i == len {
                w.set_block(u, y - 1, v, leaf);
            }
        }
    }
    w.set_block(cx, cy + 2, z, state(18, 7));
    w.set_block(cx, cy + 3, z, state(18, 7));
    for dx in [-1, 1] {
        w.set_block(cx + dx, cy, z, state(127, 10));
    }
}

// A double-ended ceremonial barge with a painted cabin, feather standards
// and paddles. The deck is open at bow and stern.
fn barge(w: &mut ClientWorld, lamps: &mut Lamps) {
    for a in -10i32..=10 {
        let x = 15 + a;
        let width = (10 - a.abs()).min(3);
        let y = 61 + (a.abs() - 7).max(0);
        for b in -width..=width {
            w.set_block(x, y, -24 + b, if b.abs() == width { GOLD } else { DARK });
            if y > 61 {
                w.set_block(x, y - 1, -24 + b, DARK);
            }
        }
        if width == 3 {
            w.set_block(x, 62, -21, if a % 2 == 0 { BLUE } else { TURQUOISE });
            if a % 2 == 0 {
                w.set_block(x, 62, -20, RAIL);
                w.set_block(x, 61, -19, state(126, 5));
            }
        }
        if a.abs() <= 5 {
            for b in -3i32..=3 {
                let h = 66 + (3 - b.abs()) / 2;
                w.set_block(x, h, -24 + b, if a % 3 == 0 { GOLD } else { RED });
                if b.abs() == 2 && a % 2 != 0 {
                    for j in 62..h {
                        w.set_block(x, j, -24 + b, if j == 65 { GOLD } else { DARK });
                    }
                }
            }
        }
        if a.abs() == 8 {
            for h in 63..=70 {
                w.set_block(x, h, -24, if h == 70 { GOLD } else { DARK });
            }
            lamps.push((x, 65, -23));
            for i in 1..=3 {
                w.set_block(x + i, 69, -24, TURQUOISE);
                w.set_block(x + i, 68, -24, GOLD);
            }
        }
    }
    for x in [11, 15, 19] {
        lamps.push((x, 65, -22));
    }
}

fn balcony(w: &mut ClientWorld, lamps: &mut Lamps) {
    // Diagonal coping leads past the player and down to the pools.
    for x in 2..=17 {
        for z in 6..=15 {
            let edge = (x + z - 18).min(z - 8).min(x - 2);
            if edge < 0 {
                continue;
            }
            let mat = match edge {
                0 => CARVED,
                1 if x % 3 == 0 => IVORY,
                2 if x % 3 == 0 => TURQUOISE,
                1 => RED,
                _ => SAND,
            };
            w.set_block(x, 64, z, mat);
            if edge == 0 {
                for y in 57..64 {
                    w.set_block(x, y, z, LIMESTONE);
                }
            }
        }
    }
    for j in 1..=6 {
        for x in 0..=7 {
            let z = 18 - j - x;
            if z <= 15 {
                w.set_block(x, 64 - j, z, if j % 3 == 0 { CARVED } else { SAND });
                w.set_block(x, 63 - j, z, LIMESTONE);
            }
        }
    }
    // Lotus beds set below the marble rim of the lookout.
    for (x, z) in [(2, 5), (16, 4)] {
        for y in 57..=61 {
            course(w, x, y, z + 2, 2, 5, LIMESTONE);
        }
        slab(w, x, 62, z + 2, 2, 5, CARVED);
        slab(w, x, 63, z + 1, 1, 3, GRASS);
        for a in -1..=1 {
            w.set_block(
                x + a,
                64,
                z,
                if a == 0 { state(38, 1) } else { state(31, 2) },
            );
            w.set_block(x + a, 64, z - 1, state(38, 0));
        }
    }
    for (x, z) in [(-2, 1), (17, 3)] {
        for y in 57..=62 {
            w.set_block(x, y, z, if y == 62 { BLUE } else { SAND });
        }
        w.set_block(x, 63, z, CARVED);
        lamps.push((x, 64, z));
        w.set_block(x, 65, z, state(44, 1));
    }
}
