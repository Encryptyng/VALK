//! Train shed beside the cathedral with a glazed barrel vault on iron ribs.
use super::*;

const BRICK: u16 = state(45, 0);
const GLASS: u16 = state(95, 3);
const FRAME: u16 = state(173, 0);
const CENTRE: i32 = 77;

pub(super) fn build(site: &mut Site) {
    for z in -27..=34 {
        let rib = (z + 27) % 10 == 0;
        for u in -20i32..=20 {
            let a = u.abs();
            let x = CENTRE + u;
            let top = 23 + ((400 - a * a) as f32).sqrt().round() as i32;
            let next = 23 + ((400 - (a + 1).min(20).pow(2)) as f32).sqrt().round() as i32;
            let roof = if rib || a % 5 == 0 {
                SLATE
            } else if a < 3 {
                COPPER
            } else {
                GLASS
            };
            site.fill([x, next, z], [x, top, z], roof);
            if rib {
                site.put(x, top + 1, z, if a % 5 == 0 { GOLD } else { FRAME });
                site.put(x, 21, z, FRAME);
                if a % 5 == 0 {
                    site.fill([x, 22, z], [x, next - 1, z], IRON);
                    site.put(x, 20, z, AMBER);
                }
            }
            if a == 20 {
                site.fill([x, -6, z], [x, 22, z], BRICK);
                if rib {
                    site.fill([x, 0, z], [x, 22, z], TRIM);
                } else if z % 3 != 0 {
                    site.fill([x, 8, z], [x, 18, z], GLASS);
                }
            }
            if z == 34 || z == -27 {
                let frame = u % 4 == 0 || a >= 18;
                for y in 0..=top {
                    let entrance = (a - 8).abs();
                    if y < 16 - entrance && entrance <= 5 && a < 17 {
                        continue;
                    }
                    let b = if y >= top - 2 || matches!(y, 17 | 22) {
                        SLATE
                    } else if y < 17 {
                        if y < 2 || entrance == 6 { TRIM } else { BRICK }
                    } else if frame || (y - 22) % 6 == 0 {
                        FRAME
                    } else if (x + y) % 7 == 0 {
                        AMBER
                    } else {
                        GLASS
                    };
                    site.put(x, y, z, b);
                    if z == 34 && (y == top || y == 17 || y == 22) {
                        site.put(x, y, z + 1, if a % 4 == 0 { GOLD } else { TRIM });
                    }
                }
            }
            // Two recessed rail beds between three platforms.
            if a < 20 {
                let track = (a - 8).abs();
                let floor = if track < 4 { -2 } else { -1 };
                let b = match track {
                    0..=3 if z % 2 == 0 => SPRUCE,
                    0..=3 => DARK,
                    4 => EDGE,
                    _ => STONE,
                };
                site.put(x, floor, z, b);
                if track < 4 {
                    site.put(x, -1, z, if track == 2 { state(66, 0) } else { 0 });
                }
            }
        }
        if rib {
            for x in [61, 93] {
                site.fill([x, 0, z], [x, 20, z], FRAME);
                site.fill([x - 1, 0, z], [x + 1, 2, z], TRIM);
                site.fill([x - 1, 17, z], [x + 1, 18, z], GOLD);
            }
        }
    }
    viaduct(site);
    clock(site);
    for side in [-1, 1] {
        pavilion(site, CENTRE + 22 * side);
        for z in [-17, -7, 3, 13, 23] {
            let x = CENTRE + side * 2;
            site.fill([x, 0, z], [x, 0, z + 4], state(53, if side < 0 { 0 } else { 1 }));
            site.put(x, 0, z + 6, state(54, 3));
        }
    }
    locomotive(site, CENTRE - 8);
}

// Rails leave the train shed on a brick viaduct. The side stairs rise
// from the lower square to the two ticket pavilions.
fn viaduct(site: &mut Site) {
    for z in 35..=72 {
        let span = ((z - 35) % 12i32 - 6).abs();
        for u in -15i32..=15 {
            let x = CENTRE + u;
            let a = u.abs();
            let sleeper = if z % 2 == 0 { SPRUCE } else { DARK };
            let b = if a == 15 || a <= 2 { TRIM } else { sleeper };
            site.put(x, -2, z, b);
            if a == 6 || a == 10 {
                site.put(x, -1, z, state(66, 0));
            } else if a == 15 {
                site.put(x, -1, z, TRIM);
                site.put(x, 0, z, IRON);
            }
            if a == 15 || a == 0 || span >= 5 {
                let bottom = if span >= 5 { -17 } else { -4 - span * span / 4 };
                site.fill([x, bottom, z], [x, -3, z], BRICK);
                site.put(x, bottom, z, TRIM);
            }
        }
        if span == 6 {
            for x in [CENTRE - 15, CENTRE + 15] {
                site.fill([x, 0, z], [x, 4, z], FRAME);
                site.put(x, 5, z, AMBER);
                site.put(x, 6, z, GOLD);
            }
        }
    }
    for side in [-1, 1] {
        let x = CENTRE + 22 * side;
        for i in 0..=5 {
            site.fill([x - 3, -6, 35 + i], [x + 3, -1 - i, 35 + i], TRIM);
        }
        site.fill([x - 8, -6, 35], [x + 8, -6, 44], STONE);
        // The waiting room doors lead from the ticket counter to the platform.
        let door = x - 5 * side;
        site.fill([door, 0, 29], [door, 4, 31], 0);
    }
}

fn clock(site: &mut Site) {
    for u in -10i32..=10 {
        for v in -10i32..=10 {
            let d = u * u + v * v;
            if d > 100 {
                continue;
            }
            let hand = u == 0 && v >= 0 || u == -v && u >= 0;
            let b = match d {
                82.. => SLATE,
                64.. => GOLD,
                42.. if u == 0 || v == 0 || u.abs() == v.abs() => FRAME,
                _ if hand => FRAME,
                _ => LIGHT,
            };
            site.fill(
                [CENTRE + u, 31 + v, 35],
                [CENTRE + u, 31 + v, 36],
                if d >= 64 { b } else { DARK },
            );
            if d < 64 {
                site.put(CENTRE + u, 31 + v, 36, b);
            }
        }
    }
    site.fill([CENTRE, 42, 34], [CENTRE, 47, 34], GOLD);
    site.fill([CENTRE - 2, 45, 34], [CENTRE + 2, 45, 34], GOLD);
}

fn pavilion(site: &mut Site, cx: i32) {
    for y in -6..=35 {
        let r: i32 = if y <= 24 { 5 } else { (35 - y) / 2 };
        for u in -r..=r {
            for v in -r..=r {
                if u.abs().max(v.abs()) != r {
                    continue;
                }
                let b = if y >= 25 {
                    if u.abs() == v.abs() { SLATE } else { COPPER }
                } else if y % 8 == 0 || u.abs() == 5 {
                    TRIM
                } else if u.abs() % 2 == 0 && y > 0 && y % 8 >= 3 {
                    AMBER
                } else {
                    BRICK
                };
                site.put(cx + u, y, 29 + v, b);
            }
        }
    }
    site.fill([cx, 35, 29], [cx, 39, 29], GOLD);
    // Remove the section of the train shed side wall inside the pavilion.
    let inner = cx + 2 * (CENTRE - cx).signum();
    site.fill([inner, 0, 25], [inner, 15, 33], 0);
    site.fill([cx - 4, -1, 25], [cx + 4, -1, 33], SPRUCE);
    site.fill([cx - 1, 0, 34], [cx + 1, 4, 34], 0);
    site.fill([cx - 3, 0, 28], [cx + 1, 1, 28], SPRUCE);
    site.put(cx, 2, 28, AMBER);
    site.fill([cx - 4, 0, 25], [cx + 4, 3, 25], state(47, 0));
}

fn locomotive(site: &mut Site, x: i32) {
    // A brass-banded boiler, red chassis, wheels and a hollow cab.
    for z in 8..=30 {
        site.fill([x - 2, 2, z], [x + 2, 2, z], state(35, 14));
        if z % 3 == 0 {
            for side in [-2, 2] {
                site.fill([x + side, 0, z - 1], [x + side, 1, z + 1], FRAME);
                site.put(x + side, 1, z, GOLD);
            }
        }
        if z <= 14 {
            for side in [-2, 2] {
                site.fill([x + side, 3, z], [x + side, 5, z], SLATE);
                site.put(x + side, 6, z, GLASS);
            }
            site.fill([x - 3, 7, z], [x + 3, 7, z], FRAME);
        } else {
            for u in -2i32..=2 {
                let edge = i32::from(u.abs() == 2);
                site.fill(
                    [x + u, 3 + edge, z],
                    [x + u, 7 - edge, z],
                    if z % 6 == 0 { GOLD } else { FRAME },
                );
            }
        }
    }
    site.fill([x, 8, 27], [x, 11, 27], FRAME);
    site.fill([x - 1, 12, 26], [x + 1, 12, 28], FRAME);
    site.put(x, 5, 31, LIGHT);
}
