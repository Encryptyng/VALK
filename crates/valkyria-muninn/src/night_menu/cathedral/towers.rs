//! West towers. Rotate the bays and spire ribs in quarter turns to keep
//! the octagonal lanterns symmetric.
use super::*;

pub(super) fn build(site: &mut Site) {
    for cx in [-20, 20] {
        for (dx, dz) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
            let face = Face { cx, dx, dz };
            if dz == 1 || dx == cx.signum() {
                face.facade(site, dz == 1);
            } else {
                // A passage under each tower joins the narthex to the aisles.
                for u in -10i32..=10 {
                    for y in 0..=49 {
                        if y < 14 - u.abs() && u.abs() < 5 {
                            continue;
                        }
                        let block = if matches!(y, 18 | 23 | 48) {
                            TRIM
                        } else {
                            stone(cx, y, u)
                        };
                        face.put(site, u, y, 10, block);
                    }
                }
            }
            if dz == 1 || dx == cx.signum() {
                face.canopies(site);
            }
            face.belfry(site);
            face.spire(site);
        }
        // Bronze bell on a timber yoke in the open lantern.
        site.fill([cx - 8, 66, -10], [cx + 8, 67, -10], state(17, 5));
        site.fill([cx, 54, -10], [cx, 65, -10], IRON);
        for y in 56..=64 {
            let r: i32 = match y {
                56 => 4,
                57..=60 => 3,
                61..=63 => 2,
                _ => 1,
            };
            for u in -r..=r {
                for v in -r..=r {
                    if u.abs().max(v.abs()) == r && u.abs() + v.abs() <= r * 3 / 2 {
                        site.put(
                            cx + u,
                            y,
                            -10 + v,
                            if y == 56 || y == 60 { GOLD } else { state(159, 1) },
                        );
                    }
                }
            }
        }
        site.put(cx, 53, -10, GOLD);
        for x in [-9, 9] {
            for z in [-9, 9] {
                pinnacle(site, cx + x, z - 10);
            }
        }
        // The large terminal fleuron and its gilded cross.
        site.fill([cx, 112, -10], [cx, 120, -10], TRIM);
        for y in [114, 118] {
            let material = if y == 114 { EDGE } else { GOLD };
            site.fill([cx - 1, y, -10], [cx + 1, y, -10], material);
            site.fill([cx, y, -11], [cx, y, -9], material);
        }
        site.put(cx, 117, -10, GOLD);
        site.put(cx, 119, -10, GOLD);
        site.put(cx, 120, -10, GOLD);
    }
}

struct Face {
    cx: i32,
    dx: i32,
    dz: i32,
}

impl Face {
    fn put(&self, site: &mut Site, u: i32, y: i32, depth: i32, block: u16) {
        let x = self.cx + self.dz * u + self.dx * depth;
        let z = -10 - self.dx * u + self.dz * depth;
        site.put(x, y, z, block);
    }

    fn facade(&self, site: &mut Site, west: bool) {
        for u in -10i32..=10 {
            let a = u.abs();
            let p = |site: &mut Site, y, d, b| self.put(site, u, y, d, b);
            for y in 0..=49 {
                let wall = stone(self.cx + u, y, self.dz * 10);
                if a >= 7 {
                    // Fluted piers step back in three stages. A narrow, dark
                    // niche separates the two projecting shafts on each pier.
                    let setback = match y {
                        0..=15 => 0,
                        16..=34 => 1,
                        _ => 2,
                    };
                    let cap = matches!(y, 1 | 15 | 34 | 48);
                    let depth = 14 - setback - i32::from(a == 8 && !cap);
                    for d in 10..=depth {
                        let b = if cap && d == depth {
                            EDGE
                        } else if d < depth {
                            wall
                        } else if a == 8 {
                            if matches!(y, 9 | 28 | 43) { LIGHT } else { DARK }
                        } else if a == 9 || matches!(y, 2 | 14 | 33 | 47) {
                            TRIM
                        } else {
                            wall
                        };
                        p(site, y, d, b);
                    }
                    continue;
                }

                if matches!(y, 19..=23 | 46..=49) {
                    let h = if y < 24 { y - 19 } else { y - 46 };
                    p(site, y, 10, DARK);
                    if h == 0 || matches!(y, 23 | 49) {
                        p(site, y, 11, TRIM);
                        p(site, y, 12, if h == 0 { STONE } else { EDGE });
                    } else if u % 2 == 0 {
                        p(site, y, 11, wall);
                    } else if h == 1 {
                        p(site, y, 11, IRON);
                    }
                    continue;
                }

                // Nested orders of the pointed arch. The inner panes sit two
                // blocks behind the hood mould, leaving a deep shadow reveal.
                let upper = y >= 24;
                let sill = if upper { 25 } else { 1 };
                let peak = if upper { 43 } else { 15 };
                let arch = peak - [0, 1, 2, 4, 6, 8, 10][a as usize];
                if a <= 4 && y >= sill && y <= arch {
                    let b = if west && !upper && y <= 7 {
                        // Oak doors and rows of iron strap hinges.
                        match (a, y) {
                            (0 | 4, _) | (_, 7) => TRIM,
                            (_, 2 | 6) => SLATE,
                            (1, 4) => GOLD,
                            _ => state(5, 5),
                        }
                    } else if y >= peak - 5 {
                        // Four foils around a bright centre above the paired lights.
                        match a + (y - (peak - 3)).abs() {
                            0 => LIGHT,
                            1 => TRIM,
                            2 if a != 1 => AMBER,
                            _ => SLATE,
                        }
                    } else if a == 0 || (a != 2 && y == peak - 6) {
                        TRIM
                    } else if (y - sill) % 5 == 4 {
                        DARK
                    } else if a == 2 || (a == 4 && y % 3 == 0) {
                        LIGHT
                    } else {
                        AMBER
                    };
                    p(site, y, 9, b);
                    if upper && matches!(b, LIGHT | AMBER) {
                        let hue = if a == 2 {
                            4
                        } else if (y - sill) % 5 == 2 {
                            14
                        } else {
                            3
                        };
                        p(site, y, 10, state(95, hue));
                    }
                    if a == 0 && y <= peak - 6 {
                        p(site, y, 10, STONE);
                    } else if a == 4 && y < arch {
                        p(site, y, 10, IRON);
                    }
                } else {
                    p(site, y, 10, wall);
                    if a == 5 || (arch + 1..=arch + 2).contains(&y) || y < sill {
                        p(site, y, 11, TRIM);
                    }
                    if a == 6 || (arch + 3..=arch + 4).contains(&y) {
                        p(site, y, 11, DARK);
                        p(site, y, 12, if y == arch + 4 { EDGE } else { STONE });
                    }
                }
            }
        }
        // Crocketed pinnacles rise clear of the setbacks.
        for u in [-9, 9] {
            for (base, d) in [(15, 14), (34, 13)] {
                for h in 1..=9 {
                    self.put(
                        site,
                        u,
                        base + h,
                        d,
                        match h {
                            1 | 5 => EDGE,
                            8 | 9 => IRON,
                            _ => TRIM,
                        },
                    );
                    if matches!(h, 1 | 4) {
                        for side in [-1, 1] {
                            self.put(site, u + side, base + h, d, STONE);
                        }
                    }
                }
            }
        }
    }

    // A projecting gallery of pointed baldachins and a taller pair of
    // crocketed shafts flank each front. Leave the two window bays clear.
    fn canopies(&self, site: &mut Site) {
        for side in [-1, 1] {
            for (base, depth, crown) in [(1, 15, 15), (23, 14, 34), (35, 13, 49)] {
                let x = 9 * side;
                for u in -2i32..=2 {
                    let top = crown - 2 * u.abs();
                    self.put(site, x + u, base, depth, EDGE);
                    self.put(site, x + u, base + 1, depth, STONE);
                    for y in top - 2..=top {
                        self.put(site, x + u, y, depth, if y == top { EDGE } else { TRIM });
                    }
                    if u.abs() == 2 {
                        for y in base + 2..top - 2 {
                            self.put(site, x + u, y, depth, TRIM);
                        }
                    }
                }
                for h in 2..=6 {
                    let b = match h {
                        2 => EDGE,
                        5 => LIGHT,
                        6 => GOLD,
                        _ => DARK,
                    };
                    self.put(site, x, base + h, depth, b);
                }
                self.put(site, x, crown + 1, depth, GOLD);
            }
            for y in 47..=68 {
                let r = if y <= 51 {
                    2
                } else if y <= 60 {
                    1
                } else {
                    0
                };
                let block = match y {
                    49 | 57 | 61 => EDGE,
                    66.. => IRON,
                    _ => TRIM,
                };
                for u in -r..=r {
                    self.put(site, side * 9 + u, y, 12, block);
                    self.put(site, side * 9, y, 12 + u, block);
                }
                if matches!(y, 55 | 59 | 64) {
                    self.put(site, side * 9, y, 13 + r, AMBER);
                }
            }
        }
        // A small gallery sits over the pointed door.
        for u in -6i32..=6 {
            self.put(site, u, 19, 13, TRIM);
            self.put(site, u, 20, 13, if u % 3 == 0 { EDGE } else { IRON });
            if u % 3 == 0 {
                self.put(site, u, 21, 13, GOLD);
            }
        }
    }

    fn belfry(&self, site: &mut Site) {
        // Eight sprung arches. The diagonal bays are narrower and open
        // straight through, with no central core behind their tracery.
        for u in -3i32..=9 {
            let d = 9.min(13 - u);
            let a = if u <= 4 { u.abs() } else { (2 * u - 13).abs() - 1 };
            for y in 49..=73 {
                let p = |site: &mut Site, r, b| self.put(site, u, y, r, b);
                if y <= 51 || y >= 71 {
                    p(site, d, STONE);
                    if y != 50 && y != 71 {
                        p(site, d + 1, if matches!(y, 49 | 73) { EDGE } else { TRIM });
                    }
                } else if a == 4 {
                    p(site, d, stone(self.cx + u, y, d));
                    p(site, d + 1, TRIM);
                    self.put(site, u + 1, y, d, TRIM);
                } else if y >= 70 - a * 2 {
                    p(site, d, if y == 70 - a * 2 { TRIM } else { STONE });
                } else if u == 0 && y <= 64 {
                    p(site, d, TRIM);
                } else if u <= 3 {
                    if y <= 63 {
                        p(
                            site,
                            d - 1,
                            match (a, y) {
                                (2, 54 | 59) => LIGHT,
                                (2, _) => AMBER,
                                _ => SLATE,
                            },
                        );
                    }
                    if a == 3 || y == 63 + i32::from(a == 2) {
                        p(site, d, STONE);
                    }
                }
            }
        }
        // The tall gables break through the cornice into the open spire.
        for u in -3i32..=3 {
            let apex = 77 - 2 * u.abs();
            for y in apex - 7..=apex {
                let b = match apex - y {
                    0 | 7 => EDGE,
                    1 | 6 => TRIM,
                    _ if u.abs() + (y - 73).abs() == 1 => DARK,
                    _ => stone(self.cx + u, y, 10),
                };
                self.put(site, u, y, 10, b);
            }
        }
        // Eight small spirelets carry the corner ribs above the parapet.
        for (u, d) in [(4, 10), (10, 4)] {
            for y in 71..=83 {
                self.put(
                    site,
                    u,
                    y,
                    d,
                    match y {
                        73 | 78 => EDGE,
                        81.. => IRON,
                        _ => TRIM,
                    },
                );
            }
        }
    }

    fn spire(&self, site: &mut Site) {
        // A copper broach roof transitions through an octagonal lantern
        // into a needle spire. The raised hips carry gold crockets.
        for y in 74i32..=113 {
            let r = match y {
                74..=75 => 11,
                76..=86 => 10 - (y - 76) / 2,
                87..=94 => 5,
                95 => 6,
                _ => 6 - (y - 96) / 3,
            };
            let corner = (r * 2 + 2) / 5;
            for t in 0..r + corner {
                let u = t.min(r);
                let d = r.min(r + corner - t);
                let hip = t == corner || t == r;
                let b = if matches!(y, 75 | 86 | 95 | 105 | 113) {
                    GOLD
                } else if hip {
                    EDGE
                } else if (88..=93).contains(&y) {
                    if u % 2 == 1 || d % 2 == 0 { AMBER } else { TRIM }
                } else if u == 0 || d == 0 {
                    SLATE
                } else {
                    COPPER
                };
                self.put(site, u, y, d, b);
                if hip && y % 3 == 0 && r > 2 {
                    self.put(site, u + i32::from(u == r), y, d + i32::from(d == r), GOLD);
                }
            }
        }
        // Four pinnacles climb beside the lantern, lifting the square
        // buttresses into the skyline on either side of the main needle.
        for h in 0..=23 {
            let radius = if h < 3 {
                2
            } else if h < 14 {
                1
            } else {
                0
            };
            let b = match h {
                0 | 10 | 19 | 23 => GOLD,
                15.. => SLATE,
                _ => TRIM,
            };
            for a in -radius..=radius {
                for v in -radius..=radius {
                    if a == 0 || v == 0 {
                        self.put(site, 8 + a, 68 + h, 8 + v, b);
                    }
                }
            }
        }
    }
}

fn pinnacle(site: &mut Site, x: i32, z: i32) {
    for y in 49..=69 {
        let radius: i32 = match y {
            49 | 50 | 58 => 2,
            51..=62 => 1,
            _ => 0,
        };
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let dist = dx.abs() + dz.abs();
                if dist > 2 || (y >= 60 && dist > 1) || (x + dx).abs() < 10 {
                    continue;
                }
                let b = match (dist, y) {
                    (_, 50 | 58 | 65) => EDGE,
                    (1, 53..=56) => AMBER,
                    (_, 68..) => IRON,
                    (2, _) => TRIM,
                    _ => stone(x + dx, y, z + dz),
                };
                site.put(x + dx, y, z + dz, b);
            }
        }
    }
}
