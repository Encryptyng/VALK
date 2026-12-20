//! The west portal, nave, projecting south transept and crossing lantern.
use super::*;

const CROSSING: i32 = -55;
const OAK: u16 = state(5, 5);

// Two circular arcs, each struck from the opposite springing point.
fn arch(x: i32, rise: i32, radius: i32) -> bool {
    (x.abs() + radius).pow(2) + rise.max(0).pow(2) <= 4 * radius * radius
}

fn tracery(x: i32, y: i32) -> u16 {
    // Radial tracery in alternating amber and lapis glass.
    let v = y - 32;
    let d = x * x + v * v;
    if d <= 2 {
        LIGHT
    } else if d <= 5 || (27..=35).contains(&d) {
        GOLD
    } else if d <= 26 {
        if x == 0 || v == 0 || x.abs() == v.abs() {
            DARK
        } else if x.abs() > v.abs() {
            AMBER
        } else {
            state(22, 0)
        }
    } else if y < 26 && x % 2 != 0 || y > 38 && x == 0 {
        AMBER
    } else {
        TRIM
    }
}

fn portal(x: i32, y: i32) -> u16 {
    let a = x.abs();
    if y <= 7 {
        return match (a, y) {
            (1..=3, 0..=6) => 0,
            (0, 0 | 7) => EDGE,
            (0, _) => TRIM,
            (_, 1 | 5 | 7) | (4, _) => SLATE,
            _ => OAK,
        };
    }
    if y == 8 || a == 0 {
        TRIM
    } else if arch(a - 2, y - 9, 1) || (a, y) == (1, 12) {
        AMBER
    } else {
        DARK
    }
}

// Both fronts use the same local coordinates. Depth increases toward the plaza.
fn front(site: &mut Site, transept: bool) {
    let mut put = |u, y, depth, block| {
        if transept {
            site.put(31 + depth, y, CROSSING + u, block);
        } else {
            site.put(u, y, depth, block);
        }
    };
    for x in -9i32..=9 {
        let a = x.abs();
        let top = 52 - (a * 3 / 2);
        for y in 0..=top {
            let wall = stone(x, y, 0);
            let (depth, face) = if y <= 21 {
                // Recesses between successive orders of the portal moulding.
                match (4..=8).find(|&r| arch(x, y - 7, r)) {
                    Some(4) => (0, portal(x, y)),
                    Some(5) => (1, DARK),
                    Some(6) => (2, TRIM),
                    Some(7) => (3, wall),
                    Some(_) => (4, EDGE),
                    None if y <= 1 => (5, TRIM),
                    None => (2, wall),
                }
            } else if y == 22 || y == 23 {
                (if y == 22 { 3 } else { 2 }, TRIM)
            } else if arch(x, y - 31, 6) {
                (0, tracery(x, y))
            } else if arch(x, y - 31, 7) {
                (1, DARK)
            } else if arch(x, y - 31, 8) {
                (2, TRIM)
            } else if top - y <= 1 {
                (3, EDGE)
            } else if top - y == 2 {
                (2, DARK)
            } else if y >= 44 && a <= 2 && arch(x, y - 46, 2) {
                (0, if x == 0 { TRIM } else { AMBER })
            } else {
                (1, wall)
            };
            for d in 0..depth {
                put(x, y, d, wall);
            }
            put(x, y, depth, face);
            if depth == 0 && x == 0 && (24..=33).contains(&y) {
                put(x, y, 1, TRIM);
            } else if y == 28 && a <= 6 {
                put(x, y, 1, IRON);
            }
        }
        if a != 0 && a % 2 == 0 {
            put(x, top + 1, 2, TRIM);
        }
        if a == 9 {
            for y in 0..=38 {
                let cap = matches!(y, 2 | 9 | 15 | 22 | 30 | 38);
                for d in 2..=if cap { 5 } else { 4 } {
                    put(x, y, d, if cap { EDGE } else { TRIM });
                }
            }
        }
        if a == 7 {
            for y in 3..=9 {
                put(x, y, 4, if y == 8 { GOLD } else { DARK });
                put(x, y, 5, if y == 8 { LIGHT } else { TRIM });
            }
        }
    }
    // Chamfered gable, paired finials and a gilded cross.
    for u in -8i32..=8 {
        let h = 52 - (u.abs() * 3 / 2);
        put(u, h, 4, EDGE);
        if u.abs() % 2 == 0 {
            put(u, h + 1, 4, TRIM);
            put(u, h + 2, 4, GOLD);
        }
    }
    for y in 53..=59 {
        put(0, y, 4, if y < 55 { TRIM } else { GOLD });
    }
    for u in -2..=2 {
        put(u, 57, 4, GOLD);
    }
    for u in -7i32..=7 {
        let peak = 27 - u.abs();
        put(u, peak, 5, GOLD);
        put(u, peak - 1, 5, SLATE);
        put(u, peak - 2, 5, COPPER);
    }
    for y in 0..=8 {
        put(0, y, 1, if matches!(y, 0 | 7) { EDGE } else { TRIM });
    }
    for y in 19..=22 {
        put(0, y, 4, if y == 21 { GOLD } else { TRIM });
    }
}

fn pinnacle(site: &mut Site, x: i32, y: i32, z: i32) {
    for h in 0..=7 {
        let block = match h {
            0 | 4 => EDGE,
            1..=3 => TRIM,
            _ => DARK,
        };
        let r = i32::from(h <= 4);
        for i in -r..=r {
            for j in -r..=r {
                if h == 0 || h == 4 || i == 0 || j == 0 {
                    site.put(x + i, y + h, z + j, block);
                }
            }
        }
    }
    site.put(x, y + 8, z, IRON);
}

fn buttress(site: &mut Site, z: i32) {
    // Battered pier carrying the two open flyers across the aisle roof.
    for y in 0..=25 {
        let band = matches!(y, 2 | 12 | 18 | 24);
        let x = 26 + i32::from(y < 18) + i32::from(y < 12);
        site.fill([23, y, z - 1], [x, y, z + 1], if band { TRIM } else { STONE });
        site.put(x + 1, y, z, if band { EDGE } else { TRIM });
        if band {
            site.fill([23, y, z - 2], [x, y, z + 2], TRIM);
        }
    }
    pinnacle(site, 25, 26, z);
    for x in 10i32..=24 {
        let t = x - 10;
        let y = 35 - t * 2 / 3;
        let haunch = (t - 9).max(0).pow(2) / 8;
        for top in [y, y - 6] {
            site.fill([x, top - 1 - haunch, z], [x, top, z], STONE);
            site.put(x, top + 1, z, TRIM);
        }
        if t % 4 == 2 {
            site.fill([x, y - 4, z], [x, y - 2, z], DARK);
        }
    }
    site.fill([10, 23, z - 1], [11, 36, z + 1], TRIM);
    pinnacle(site, 11, 37, z);
}

fn bay(site: &mut Site, z: i32, u: i32) {
    for (x, base, sill, spring, eaves) in [(23, 0, 4, 11, 17), (9, 24, 25, 30, 36)] {
        for y in base..=eaves {
            let (depth, block) = if y == sill - 1 || y == eaves || y == 1 {
                (2, TRIM)
            } else if y >= sill && arch(u, y - spring, 2) {
                let pane = if u == 0 && y <= spring || y == sill + 4 {
                    DARK
                } else if (y + z).rem_euclid(6) == 0 {
                    LIGHT
                } else {
                    AMBER
                };
                (0, pane)
            } else if y >= sill && arch(u, y - spring, 3) {
                (1, TRIM)
            } else {
                (1, stone(x, y, z))
            };
            site.fill([x, y, z], [x + depth, y, z], block);
        }
    }
    for x in 10..=23 {
        let y = 24 - (x - 10) / 2;
        site.fill([x, y - 1, z], [x, y, z], SLATE);
    }
}

fn roofs(site: &mut Site) {
    // At the crossing each slope stops where the perpendicular roof overtakes it.
    for z in -86..=-1 {
        let v = (z - CROSSING).abs();
        for x in 0i32..=if v <= 9 { 30 } else { 9 } {
            let slope = x.min(v);
            let y = 52 - (slope * 3 + 1) / 2;
            let block = if slope == 0 || slope == 9 || x == v {
                TRIM
            } else if (x > v && x % 8 == 0) || (x <= v && (z + 22) % 8 == 0) {
                DARK
            } else {
                SLATE
            };
            site.fill([x, y - 1, z], [x, y, z], block);
        }
    }

    site.reflect_aisle = false;
    // Slate fleche over an octagonal lantern.
    for y in 46..=70 {
        let radius: i32 = match y {
            46..=52 | 57 => 4,
            53..=56 => 3,
            _ => (70 - y) / 4,
        };
        for x in -radius..=radius {
            for z in -radius..=radius {
                let d = x.abs().max(z.abs()).max((7 * (x.abs() + z.abs()) + 5) / 10);
                // Overlap one course where the octagonal shell steps inward.
                let shoulder = matches!(y, 52 | 57 | 58 | 62 | 66);
                if d > radius || d < radius - i32::from(shoulder) {
                    continue;
                }
                let block = match y {
                    52 | 57 => EDGE,
                    53..=56 if x == 0 || z == 0 => AMBER,
                    46..=56 => TRIM,
                    _ if x == 0 || z == 0 => DARK,
                    _ => SLATE,
                };
                site.put(x, y, CROSSING + z, block);
            }
        }
    }
    site.put(0, 71, CROSSING, GOLD);
    site.put(0, 72, CROSSING, IRON);
}

pub(super) fn build(site: &mut Site) {
    front(site, false);
    site.reflect_aisle = true;
    for z in -86..=-21 {
        if (z - CROSSING).abs() <= 9 {
            continue;
        }
        let offset = if z > CROSSING { z + 46 } else { z + 64 };
        bay(site, z, offset.rem_euclid(8) - 4);
    }
    for z in [-22, -30, -38, -72, -80] {
        buttress(site, z);
    }
    // Close both returns below the transept roof.
    for x in 10..=30 {
        let u = (x - 10) % 8 - 4;
        for y in (if x < 24 { 17 } else { 0 })..=37 {
            let block = if y >= 24 && arch(u, y - 30, 2) {
                if u == 0 { DARK } else { AMBER }
            } else if y == 23 || y == 36 || u == -4 {
                TRIM
            } else {
                stone(x, y, CROSSING + 9)
            };
            site.put(x, y, CROSSING + 9, block);
            site.put(x, y, CROSSING - 9, block);
            if u == -4 || matches!(y, 23 | 36) {
                site.put(x, y, CROSSING + 10, TRIM);
            }
        }
    }
    front(site, true);
    for z in [CROSSING - 10, CROSSING + 10] {
        for y in 0..=39 {
            let band = matches!(y, 1 | 10 | 18 | 23 | 31 | 38);
            let edge = if band { 35 } else { 34 };
            site.fill([30, y, z - 1], [edge, y, z + 1], if band { EDGE } else { TRIM });
            site.put(edge + 1, y, z, if band { TRIM } else { STONE });
        }
        pinnacle(site, 32, 40, z);
    }
    roofs(site);
}
