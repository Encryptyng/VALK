//! Seating, the vaulted processional aisle and the polygonal choir.
use super::*;

const OAK: u16 = state(5, 5);
const MARBLE: u16 = state(155, 0);
const RUBY: u16 = state(35, 14);
const BLUE: u16 = state(22, 0);

pub(super) fn build(site: &mut Site) {
    for z in -86i32..=0 {
        let v = (z + 55).abs();
        let width: i32 = if z >= -20 {
            30
        } else if v <= 9 {
            31
        } else {
            23
        };
        for x in -width..=width {
            let a = x.abs();
            let tile = match a {
                0..=2 => RUBY,
                3 => GOLD,
                4 | 9 | 17 => DARK,
                _ if (a / 2 + z.div_euclid(2)) % 2 == 0 => MARBLE,
                _ => TRIM,
            };
            site.put(x, -1, z, tile);
        }

        // Suspended vault webs stop at the crossing. The ribs spring from
        // clustered columns, leaving sightlines across the side aisles.
        if v > 9 {
            for x in -9i32..=9 {
                let a = x.abs();
                let t = (z + 22).rem_euclid(8);
                let d = t.min(8 - t);
                let rib = d == 0 || (a - 9 + d * 2).abs() <= 1 || a == 0;
                let top = 38 - (a * a + 8) / 10 + d / 2;
                site.put(x, top, z, if rib { EDGE } else { STONE });
                if rib {
                    site.put(x, top - 1, z, if a + d == 0 { GOLD } else { TRIM });
                }
            }
        }
        // Nave benches face the choir with a break at each cross aisle.
        if (-43..=-6).contains(&z) && z.rem_euclid(8) != 0 && z % 2 == 0 {
            for side in [-1, 1] {
                for u in 4..=7 {
                    site.put(u * side, 0, z, state(53, 2));
                }
                site.put(4 * side, 1, z, state(85, 0));
            }
        }
    }

    for z in [-6, -14, -22, -30, -38, -46, -64, -72, -80] {
        for side in [-1, 1] {
            let x = 9 * side;
            for h in 0..=30 {
                let band = matches!(h, 0 | 1 | 16 | 21 | 28 | 29);
                for i in -1i32..=1 {
                    for j in -1i32..=1 {
                        if band || i * j == 0 {
                            site.put(x + i, h, z + j, if band { EDGE } else { TRIM });
                        }
                    }
                }
            }
            site.fill([x - side * 2, 5, z], [x - side * 2, 7, z], IRON);
            site.put(x - side * 2, 8, z, LIGHT);
            site.fill([x - side * 2, 11, z], [x - side * 2, 17, z], BLUE);
            site.put(x - side * 2, 14, z, GOLD);
        }
    }
    for z in [-14, -38, -55, -72] {
        chandelier(site, z);
    }
    choir(site);
    // Vaulted porches under the twin towers, with an organ loft above.
    for cx in [-20, 20] {
        for y in [18, 48] {
            site.fill([cx - 9, y, -19], [cx + 9, y, -1], OAK);
        }
        for u in -6i32..=6 {
            let top = 8 + (u.abs() - 3).abs() * 2;
            site.fill(
                [cx + u, 0, -18],
                [cx + u, top, -18],
                if u % 2 == 0 { EDGE } else { OAK },
            );
            site.put(cx + u, top + 1, -18, GOLD);
        }
    }
}

fn chandelier(site: &mut Site, z: i32) {
    let y = if z == -55 { 21 } else { 15 };
    site.fill([0, y, z], [0, if z == -55 { 51 } else { 37 }, z], IRON);
    for a in -4i32..=4 {
        for b in -4i32..=4 {
            let d = a * a + b * b;
            if (12..=20).contains(&d) {
                site.put(a, y, z + b, GOLD);
                if (a + b) % 2 == 0 {
                    site.put(a, y + 1, z + b, LIGHT);
                    site.put(a, y + 2, z + b, TORCH);
                }
            } else if a == 0 || b == 0 {
                site.put(a, y, z + b, IRON);
            }
        }
    }
}

fn choir(site: &mut Site) {
    // Fold the end of the nave around the high altar, with a fan of lancets.
    for x in -23i32..=23 {
        let a = x.abs();
        let end = -100 + (a - 9).max(0);
        let roof = 52 - (a * 3 / 2);
        for z in end..=-87 {
            site.put(x, -1, z, TRIM);
            site.fill([x, roof - 1, z], [x, roof, z], if a % 5 == 0 { DARK } else { SLATE });
        }
        for y in 0..roof {
            let t = (x + 2).rem_euclid(5) - 2;
            let block = if t.abs() == 2 || matches!(y, 4 | 17 | 22 | 34) {
                TRIM
            } else if (5..=15).contains(&y) || (a <= 9 && (23..=32).contains(&y)) {
                if y % 5 == 0 {
                    BLUE
                } else if t == 0 {
                    LIGHT
                } else {
                    AMBER
                }
            } else {
                stone(x, y, end)
            };
            site.put(x, y, end, block);
        }
    }
    // Raised sanctuary and reredos with paired candle stands.
    for h in 0..=2 {
        site.fill([-8 + h, h, -91], [8 - h, h, -68 - h], MARBLE);
    }
    site.fill([-4, 3, -75], [4, 4, -74], GOLD);
    site.fill([-5, 5, -76], [5, 5, -73], MARBLE);
    site.fill([-6, 3, -88], [6, 16, -88], BLUE);
    site.fill([0, 3, -87], [0, 18, -87], GOLD);
    site.fill([-4, 13, -87], [4, 13, -87], GOLD);
    for x in [-5, -3, 3, 5] {
        site.fill([x, 6, -75], [x, 7, -75], GOLD);
        site.put(x, 8, -75, TORCH);
    }
}
