//! The old town seen over the quay. Each street fits in one chunk of depth.
use super::*;

const BEAM: u16 = state(5, 5);
const BRICK: u16 = state(45, 0);
const PLASTER: u16 = state(159, 0);
const OCHRE: u16 = state(159, 4);
const TILE: u16 = state(159, 14);

pub(super) fn build(site: &mut Site) {
    market(site);
    // Half-width, eaves, render. Broad houses turn their ridge along the street.
    street(
        site,
        43,
        -34,
        &[
            (5, 19, BRICK),
            (4, 22, PLASTER),
            (7, 17, OCHRE),
            (5, 24, BRICK),
            (6, 20, PLASTER),
            (6, 18, BRICK),
        ],
    );
    belfry(site);
    street(
        site,
        139,
        -34,
        &[
            (5, 21, PLASTER),
            (4, 16, BRICK),
            (7, 20, BRICK),
            (4, 24, OCHRE),
            (4, 22, PLASTER),
            (4, 19, BRICK),
        ],
    );
    street(
        site,
        111,
        -2,
        &[
            (5, 16, PLASTER),
            (4, 20, BRICK),
            (6, 15, BRICK),
            (5, 18, OCHRE),
            (7, 21, PLASTER),
            (4, 18, BRICK),
            (4, 14, PLASTER),
            (5, 17, BRICK),
            (6, 20, BRICK),
            (4, 16, OCHRE),
            (5, 18, PLASTER),
            (5, 20, BRICK),
        ],
    );
    street(
        site,
        111,
        30,
        &[
            (5, 13, BRICK),
            (5, 16, PLASTER),
            (4, 14, OCHRE),
            (7, 12, BRICK),
            (4, 15, PLASTER),
            (6, 13, BRICK),
            (4, 18, BRICK),
            (5, 16, OCHRE),
            (5, 12, PLASTER),
            (4, 15, BRICK),
        ],
    );
    street(
        site,
        -95,
        -2,
        &[
            (5, 17, BRICK),
            (4, 14, OCHRE),
            (7, 16, PLASTER),
            (5, 19, BRICK),
            (4, 16, PLASTER),
        ],
    );
}

// Canvas roofs, market lights and a stepped fountain along the lower quay.
fn market(site: &mut Site) {
    for (x, z, color) in [(-18, 19, 14), (-7, 23, 11), (5, 19, 1), (35, 18, 13), (47, 22, 14)] {
        for u in [-3, 3] {
            for v in [-2, 2] {
                site.fill([x + u, -5, z + v], [x + u, -1, z + v], state(85, 0));
            }
            site.put(x + u, -2, z + 2, AMBER);
        }
        for u in -4i32..=4 {
            for v in -3i32..=3 {
                let top = 2 - v.abs();
                site.put(x + u, top, z + v, state(35, if u % 2 == 0 { color } else { 0 }));
            }
        }
        site.fill([x - 3, -5, z + 1], [x + 3, -5, z + 1], BEAM);
        for u in -2..=2 {
            site.put(x + u, -4, z + 1, if u % 2 == 0 { state(103, 0) } else { state(86, 0) });
        }
    }
    for u in -7i32..=7 {
        for v in -7i32..=7 {
            let d = u * u + v * v;
            if d <= 50 {
                site.put(21 + u, -5, 21 + v, if d > 35 { EDGE } else { state(9, 0) });
            }
            if d <= 10 {
                site.put(21 + u, -1, 21 + v, if d > 6 { TRIM } else { state(9, 0) });
            }
            if d <= 2 {
                site.fill([21 + u, -5, 21 + v], [21 + u, 3, 21 + v], TRIM);
                site.put(21 + u, 4, 21 + v, GOLD);
            }
        }
    }
    for (x, z) in [(21, 17), (21, 25), (17, 21), (25, 21)] {
        site.fill([x, -4, z], [x, -1, z], state(9, 0));
    }
    site.fill([21, 5, 21], [21, 7, 21], GOLD);
    site.put(21, 8, 21, LIGHT);
    site.put(21, 9, 21, IRON);
    // Pollarded lindens along the steps. Leave a vista through to the west door.
    for x in [-28, -14, 14, 28, 42] {
        let top = 8 + (x / 14i32).abs();
        site.fill([x, -1, 9], [x, top, 9], state(17, 0));
        for u in -4i32..=4 {
            for v in -4i32..=4 {
                for h in -3i32..=3 {
                    let d = u * u + v * v + h * h;
                    if (7..=15).contains(&d) {
                        site.put(x + u, top + h, 9 + v, state(18, 4));
                    }
                }
            }
        }
        for side in [-1, 1] {
            site.put(x + 2 * side, top - 3, 9, AMBER);
        }
    }
}

fn street(site: &mut Site, mut left: i32, front: i32, lots: &[(i32, i32, u16)]) {
    for &(r, h, wall) in lots {
        let x = left + r;
        left += 2 * r + 2;
        let z = front - (x + h).rem_euclid(3);
        let timber = wall == PLASTER;
        let trim = if timber { BEAM } else { EDGE };
        let roof = if (x + z).rem_euclid(5) == 1 { TILE } else { SLATE };
        let wide = r >= 6;

        // Ground-floor shops and timber upper storeys. The outside party
        // wall and rear gable follow the same footprint under each roof.
        let side = if x < 75 { x + r } else { x - r };
        let opposite = 2 * x - side;
        site.fill([side, 0, z - 10], [side, h, z], wall);
        site.fill([opposite, 0, z - 10], [opposite, h, z], wall);
        site.fill([x - r, 0, z - 10], [x + r, h, z - 10], wall);
        site.fill([x - r, -1, z - 10], [x + r, -1, z], BEAM);
        site.fill([x - r, 0, z], [x + r, h, z], wall);
        site.fill([x - r, 0, z], [x + r, 1, z], STONE);
        site.fill([x - r, h, z], [x + r, h, z + 1], trim);
        for u in [-r, r] {
            site.fill([x + u, 2, z], [x + u, h, z], trim);
        }
        for floor in 0..(h / 4) {
            let y = h - 4 * floor - 3;
            if y > 3 {
                site.fill([x - r + 1, y - 1, z - 9], [x + r - 1, y - 1, z - 1], state(5, 1));
                site.put(x + r - 1, y - 1, z - 8, state(96, 0));
                site.fill([x - r + 1, y, z - 9], [x - r + 2, y + 1, z - 9], state(47, 0));
                site.put(x + 1, y, z - 7, state(54, 3));
            }
            if timber {
                site.fill([x - r, y - 1, z], [x + r, y - 1, z], BEAM);
                site.fill([side, y - 1, z - 10], [side, y - 1, z], BEAM);
            }
            for u in (-r + 2..=r - 2).step_by(3) {
                let pane = window(x + u, y, z);
                site.fill([x + u, y, z - 1], [x + u, y + 1, z - 1], pane);
                site.fill([x + u, y, z], [x + u, y + 1, z], state(102, 0));
                site.put(x + u, y - 1, z + 1, trim);
                if timber {
                    site.fill([x + u - 1, y, z], [x + u - 1, y + 2, z], BEAM);
                }
            }
            for v in [3, 7] {
                site.fill([side, y, z - v], [side, y + 1, z - v], window(side, y, z - v));
            }
        }
        site.fill([x - 1, 0, z], [x + 1, 3, z], BEAM);
        site.fill([x - 1, 3, z + 1], [x + 1, 3, z + 1], trim);
        site.fill([x, 0, z], [x, 2, z], 0);
        site.put(x, 3, z, AMBER);
        site.fill([x + r - 1, 0, z - 8], [x + r - 1, h - 4, z - 8], state(65, 4));
        site.fill(
            [x - r + 1, 0, z - 9],
            [x + 1, 2, z - 9],
            if timber { state(47, 0) } else { BRICK },
        );
        site.fill([x - r + 1, 0, z - 5], [x + 1, 0, z - 5], BEAM);
        site.put(x - 1, 1, z - 5, if timber { state(116, 0) } else { state(92, 0) });
        site.put(x + 1, 1, z - 5, TORCH);
        site.put(x + r - 1, 0, z - 5, state(58, 0));
        if front == 30 {
            site.fill([x - r, -6, z - 10], [x + r, -2, z - 10], STONE);
            site.fill([x - r, -6, z], [x + r, -2, z], STONE);
            for edge in [side, opposite] {
                site.fill([edge, -6, z - 10], [edge, -2, z], STONE);
            }
            for step in 0..5 {
                site.fill([x - 1, -2 - step, z + 1 + step], [x + 1, -2 - step, z + 1 + step], TRIM);
            }
        }

        if wide {
            // Eaves parallel to the street, with two slate-capped dormers.
            for v in -6i32..=6 {
                let top = h + 7 - v.abs();
                let depth = z - 5 + v;
                site.fill([side, h + 1, depth], [side, top, depth], wall);
                site.fill([opposite, h + 1, depth], [opposite, top, depth], wall);
                site.fill([x - r, top, depth], [x + r, top, depth], roof);
            }
            for u in [x - 3, x + 3] {
                site.fill([u - 1, h + 2, z - 2], [u + 1, h + 3, z], wall);
                site.put(u, h + 2, z, window(u, h, z));
                site.fill([u - 1, h + 4, z - 2], [u + 1, h + 4, z], SLATE);
                site.put(u, h + 5, z - 1, SLATE);
            }
        } else {
            // Stepped parapets on merchant houses, exposed beams on plaster.
            for u in -r..=r {
                let rise = (r - u.abs()) * 3 / 2;
                let top = h + 2 + rise;
                let cap = if wall == BRICK { top + 1 + rise % 2 } else { top };
                let face = if timber && u == 0 { BEAM } else { wall };
                site.fill([x + u, h + 1, z], [x + u, cap, z], face);
                site.fill([x + u, h + 1, z - 10], [x + u, top - 1, z - 10], face);
                site.fill([x + u, top - 1, z - 11], [x + u, top, z - 1], roof);
                site.put(x + u, cap, z, trim);
            }
            for u in [-1, 1] {
                site.fill([x + u, h + 2, z], [x + u, h + 3, z], window(x + u, h, z));
            }
            site.put(x, h + 5, z, DARK);
        }
        if front >= -2 {
            // Ironwork balconies under the top row of casements.
            for u in -r + 1..r {
                let y = h - 4;
                site.put(x + u, y, z + 1, trim);
                site.put(x + u, y, z + 2, trim);
                site.put(x + u, y + 1, z + 2, if u.abs() == r - 1 { TRIM } else { IRON });
                if u.abs() == r - 2 {
                    site.put(x + u, y + 1, z + 1, state(18, 4));
                    site.put(x + u, y + 2, z + 1, state(38, 0));
                }
            }
        }
        if (x + h).rem_euclid(4) != 0 {
            let flue = x + if h % 2 == 0 { r - 2 } else { 1 - r };
            let top = h + 7 + x.rem_euclid(4);
            site.fill([flue, h + 1, z - 7], [flue + 1, top, z - 6], BRICK);
            site.fill([flue, top, z - 7], [flue + 1, top, z - 6], DARK);
        }
    }
}

fn window(x: i32, y: i32, z: i32) -> u16 {
    match (x * 17 + z * 7 + y * (x + 3)).rem_euclid(13) {
        0 | 1 => LIGHT,
        2..=6 => AMBER,
        _ => DARK,
    }
}

fn belfry(site: &mut Site) {
    // Paired arches above a clock face on each visible side of the tower.
    let (x, z) = (130, -41);
    for y in 0..=39 {
        let ledge = matches!(y, 23 | 31 | 38 | 39);
        let r: i32 = if ledge { 6 } else { 5 };
        for u in -r..=r {
            let d = u * u + (y - 27) * (y - 27);
            let block = if ledge || u.abs() == r {
                EDGE
            } else if (32..=36).contains(&y) && (u.abs() == 2 || (u.abs() == 3 && y < 36)) {
                if y < 34 { AMBER } else { DARK }
            } else if d <= 10 {
                if d >= 7 || (u == 0 && y >= 27) || (y == 27 && u > 0) {
                    GOLD
                } else {
                    SLATE
                }
            } else {
                stone(x + u, y, z)
            };
            site.put(x + u, y, z + r, block);
            site.put(x - r, y, z + u, block);
        }
    }
    for y in 40..=55 {
        let r: i32 = match y {
            40 => 6,
            41..=43 => 45 - y,
            44..=46 => 2,
            47 => 3,
            _ => (56 - y) / 3,
        };
        for u in -r..=r {
            for v in -r..=r {
                if u.abs() + v.abs() > r + (r + 1) / 2 {
                    continue;
                }
                let lamp = (44..=46).contains(&y) && (u == 0 || v == 0);
                site.put(x + u, y, z + v, if lamp { AMBER } else { SLATE });
            }
        }
    }
    site.fill([x, 56, z], [x, 59, z], GOLD);
    site.fill([x - 1, 58, z], [x + 1, 58, z], GOLD);
}

// Riverside trading hall, beyond the merchant houses. A row of flues on the
// long copper roof anchors the smoke even while the title camera pans.
pub(super) const FLUES: [i32; 5] = [53, 65, 77, 89, 101];
pub(super) fn exchange(site: &mut Site) {
    for x in 44..=110 {
        let u = (x - 44) % 8;
        let pediment = (x - 77i32).abs();
        for y in 21..=35 {
            let beam = u == 0 || matches!(y, 22 | 31 | 34 | 35);
            let glass = (2..=6).contains(&u) && y > 23 && y <= 31 - (u - 4).abs();
            let b = if beam {
                TRIM
            } else if glass && u != 4 && y != 27 {
                AMBER
            } else {
                BRICK
            };
            site.put(x, y, -49, b);
            if beam {
                site.put(x, y, -48, EDGE);
            }
        }
        for d in 0..=8 {
            let roof = if u == 0 { DARK } else { state(159, 9) };
            site.put(x, 36 + d, -48 - d, roof);
            site.put(x, 36 + d, -64 + d, roof);
            if x == 44 || x == 110 {
                site.fill([x, 35, -48 - d], [x, 35 + d, -48 - d], BRICK);
                site.fill([x, 35, -64 + d], [x, 35 + d, -64 + d], BRICK);
            }
            if pediment <= 9 - d {
                site.put(x, 36 + d, -47, if pediment == 9 - d { EDGE } else { STONE });
            }
        }
        site.fill([x, 21, -64], [x, 35, -64], BRICK);
        site.fill([x, 20, -64], [x, 20, -49], BEAM);
        if u == 0 {
            site.fill([x, 35, -47], [x, 38, -47], TRIM);
            site.put(x, 39, -47, GOLD);
        }
    }
    for x in [49, 58, 68, 86, 96, 105] {
        for u in -2i32..=2 {
            let top = 43 - u.abs();
            site.fill([x + u, 37, -54], [x + u, top - 1, -49], BRICK);
            site.fill([x + u, top, -54], [x + u, top, -48], EDGE);
            if u.abs() == 1 {
                site.fill([x + u, 38, -49], [x + u, 40, -49], AMBER);
                site.put(x + u, 39, -48, IRON);
            }
        }
        site.put(x, 44, -49, GOLD);
    }
    lantern(site);
    for x in FLUES {
        site.fill([x, 40, -54], [x + 1, 47, -53], BRICK);
        site.fill([x, 48, -54], [x + 1, 48, -53], DARK);
    }
    for x in [44, 110] {
        for y in 24..=55 {
            let r: i32 = match y {
                24..=41 => 4,
                42 | 48 => 5,
                43..=47 => 3,
                _ => (56 - y) / 2,
            };
            for a in -r..=r {
                for b in -r..=r {
                    if a.abs().max(b.abs()) != r {
                        continue;
                    }
                    let block = if y > 48 {
                        state(159, 9)
                    } else if (43..48).contains(&y) && a.abs() % 2 == 1 {
                        AMBER
                    } else {
                        TRIM
                    };
                    site.put(x + a, y, -54 + b, block);
                }
            }
        }
        site.put(x, 56, -54, GOLD);
    }
}

// Verdigris cupola, open gallery and a clock overlooking the cloth market.
fn lantern(site: &mut Site) {
    for h in 39..=71 {
        let r: i32 = match h {
            39..=49 => 7,
            50 => 8,
            51..=54 => 57 - h,
            55..=59 => 3,
            60..=61 => 4,
            62..=66 => (68 - h) / 2,
            _ => 0,
        };
        for u in -r..=r {
            for v in -r..=r {
                let d = u.abs().max(v.abs()).max((7 * (u.abs() + v.abs()) + 5) / 10);
                if d != r {
                    continue;
                }
                let rib = u == 0 || v == 0 || u.abs() == v.abs();
                let b = match h {
                    41..=48 if !rib && (u + v) % 2 == 0 => AMBER,
                    39..=49 if rib => TRIM,
                    39..=49 => BRICK,
                    50 | 54 | 60 => EDGE,
                    55..=59 if !rib => LIGHT,
                    55..=59 => BEAM,
                    67.. => GOLD,
                    _ if rib => DARK,
                    _ => state(159, 9),
                };
                site.put(77 + u, h, -56 + v, b);
            }
        }
    }
    for u in -5i32..=5 {
        for v in -5i32..=5 {
            let d = u * u + v * v;
            if d <= 26 {
                let hands = u == 0 && v >= 0 || v == u && u <= 0;
                let b = if d >= 18 {
                    GOLD
                } else if hands {
                    DARK
                } else {
                    LIGHT
                };
                site.put(77 + u, 45 + v, -47, b);
                site.put(77 + u, 45 + v, -48, TRIM);
            }
        }
    }
    site.fill([74, 69, -56], [80, 69, -56], GOLD);
    site.put(75, 70, -56, GOLD);
    site.put(75, 68, -56, GOLD);
}
