//! A Gothic hill fortress seen from the opposite battlements.
//! Coordinates use the same feet datum and world units as the lake scene.
use super::valley::state;
use glam::{Vec3, vec3};
use valkyria_world::ClientWorld;

const ASHLAR: u16 = state(98, 0);
const TRIM: u16 = state(1, 6);
const SLATE: u16 = state(168, 2);
const ROOF: u16 = state(168, 1);
const DARK: u16 = state(35, 7);
const BANNER: u16 = state(35, 14);
const SILVER: u16 = state(42, 0);
const LIGHT: u16 = state(169, 0);
const OAK: u16 = state(5, 1);
const AMBER: u16 = state(124, 0);
const GOLD: u16 = state(41, 0);
const CHAIN: u16 = state(101, 0);
const IVY: u16 = state(18, 5);
const FINIAL: u16 = state(113, 0);

#[derive(Default)]
pub(super) struct Castle {
    world: ClientWorld,
    lights: Vec<Vec3>,
}
fn stone(x: i32, y: i32, z: i32) -> u16 {
    match (x * 29 + y * 17 + z * 13 + x * y * z).rem_euclid(23) {
        1 => state(98, 2),
        3 => state(4, 0),
        6 => state(1, 5),
        _ => ASHLAR,
    }
}
fn octagon(x: i32, z: i32) -> i32 {
    x.abs().max(z.abs()).max(((x.abs() + z.abs()) * 7 + 5) / 10)
}
impl Castle {
    fn put(&mut self, x: i32, y: i32, z: i32, b: u16) {
        self.world.set_block(x, y, z, b);
        if matches!(b, LIGHT | AMBER) {
            self.lights.push(vec3(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5));
        }
    }
    fn fill(&mut self, [x, y, z]: [i32; 3], [end_x, end_y, end_z]: [i32; 3], b: u16) {
        for u in x..=end_x {
            for v in z..=end_z {
                for h in y..=end_y {
                    self.put(u, h, v, b);
                }
            }
        }
    }

    fn pennant(&mut self, x: i32, y: i32, z: i32) {
        for i in 0..=4 {
            self.put(x, y + i, z, if i == 4 { SILVER } else { FINIAL });
        }
        for dx in 1..=6 {
            for j in 0..if dx < 5 { 2 } else { 1 } {
                self.put(
                    x + dx,
                    y + 3 - j - i32::from(dx > 2 && dx < 6),
                    z,
                    if dx == 2 { SILVER } else { BANNER },
                );
            }
        }
    }
    fn tower(&mut self, x: i32, z: i32, r: i32, base: i32, eaves: i32, spire: i32) {
        // Recessed slit windows, a projecting corbel table and a flared slate cap.
        for y in base..=eaves {
            let course = eaves - y;
            let ledge = matches!(course, 0 | 1 | 8) || y - base < 2;
            let radius = r + i32::from(ledge || course == 2);
            for u in -radius..=radius {
                for v in -radius..=radius {
                    let d = octagon(u, v);
                    if d != radius && !((ledge || course == 2) && d == r) {
                        continue;
                    }
                    let along = if u.abs() > v.abs() { v } else { u };
                    let slot = if r >= 4 {
                        along.abs() == 2 || along == 0
                    } else {
                        along == 0
                    };
                    let mat = if ledge {
                        if course == 1 { DARK } else { TRIM }
                    } else if course == 2 && along % 2 == 0 {
                        DARK
                    } else if slot && (3..=6).contains(&course) && (v > 0 || u > 0) {
                        if course == 6 && along != 0 { SLATE } else { LIGHT }
                    } else if course > 9 && (course - 10) % 7 < 3 && along == 0 {
                        if (x + y / 7 + z).rem_euclid(3) == 0 {
                            LIGHT
                        } else {
                            SLATE
                        }
                    } else {
                        stone(x + u, y, z + v)
                    };
                    if mat == LIGHT && r >= 3 && (u.abs() == r || v.abs() == r) {
                        let dx = if u.abs() == r { u.signum() } else { 0 };
                        let dz = if v.abs() == r { v.signum() } else { 0 };
                        self.put(x + u - dx, y, z + v - dz, mat);
                        self.put(x + u, y, z + v, state(95, 3));
                    } else {
                        self.put(x + u, y, z + v, mat);
                    }
                }
            }
        }
        // The upper watch platform has a trapdoor and a ladder down the back wall.
        if r >= 3 {
            for u in -r..=r {
                for v in -r..=r {
                    if octagon(u, v) < r {
                        self.put(x + u, eaves - 8, z + v, OAK);
                    }
                }
            }
            self.fill([x, base, z - r + 1], [x, eaves - 9, z - r + 1], state(65, 3));
            self.put(x, eaves - 8, z - r + 1, state(96, 0));
            self.put(x + 1, eaves - 7, z, state(58, 0));
            self.put(x - 1, eaves - 7, z, state(54, 3));
        }
        for i in 0..=spire {
            let k = 1. - i as f32 / spire as f32;
            let radius = if r < 4 {
                ((r + 1) as f32 * k).round() as i32
            } else {
                // A flared copper skirt, a slim glazed lantern and a second cap.
                let shoulder = spire / 2;
                if i < shoulder {
                    (r + 1) - (i * (r - 1) / shoulder)
                } else if i <= shoulder + 2 {
                    2
                } else {
                    ((spire - i) * 4 / (spire - shoulder - 3)).min(3)
                }
            };
            for u in -radius..=radius {
                for v in -radius..=radius {
                    let d = octagon(u, v);
                    if d > radius || d < radius - 1 {
                        continue;
                    }
                    self.put(
                        x + u,
                        eaves + 1 + i,
                        z + v,
                        if i == spire || i == 1 || r >= 4 && i == spire / 2 + 3 {
                            GOLD
                        } else if r >= 4 && (spire / 2..=spire / 2 + 2).contains(&i) && (u == 0 || v == 0) {
                            AMBER
                        } else if u == 0 || v == 0 || i == 0 {
                            SLATE
                        } else {
                            ROOF
                        },
                    );
                }
            }
        }
        if r >= 5 {
            self.pennant(x, eaves + spire + 2, z);
        } else {
            self.put(x, eaves + spire + 2, z, SLATE);
            if r == 2 {
                for a in -1..=1 {
                    self.put(x + a, eaves + spire + 2, z, SLATE);
                }
                self.put(x, eaves + spire + 3, z, SLATE);
            }
        }
    }
    fn hall(&mut self) {
        // West front of the great hall. Tracery surrounds the rose window.
        for u in -10i32..=10 {
            let x = -31 + u;
            let top = 83 - u.abs() * 6 / 5;
            for z in -74..=-54 {
                for y in top - 1..=top {
                    self.put(x, y, z, if z == -54 || u.abs() >= 9 { SLATE } else { ROOF });
                }
                if u.abs() == 9 {
                    for y in 52..top - 1 {
                        self.put(
                            x,
                            y,
                            z,
                            if (z + 53) % 4 == 0 && (62..=69).contains(&y) {
                                LIGHT
                            } else {
                                stone(x, y, z)
                            },
                        );
                    }
                }
            }
            for y in 52..top - 1 {
                let b = y - 70;
                let d = u * u + b * b;
                let portal = u.abs() <= 4 && y < 63 - u.abs();
                let material = if d <= 15 {
                    if b == 0 || u == 0 || u.abs() == b.abs() {
                        if d == 0 { LIGHT } else { DARK }
                    } else if d < 8 {
                        BANNER
                    } else {
                        LIGHT
                    }
                } else if d <= 24 {
                    SLATE
                } else if d <= 32 {
                    TRIM
                } else if u == 0 && (77..=79).contains(&y) {
                    LIGHT
                } else if portal {
                    if u.abs() < 4 { 0 } else { OAK }
                } else if y == 63 - u.abs() && u.abs() <= 5 {
                    DARK
                } else if y == 64 || y == 76 {
                    TRIM
                } else if u.abs() == 7 && (59..=68).contains(&y) {
                    LIGHT
                } else {
                    stone(x, y, -54)
                };
                self.put(x, y, -54, material);
                if (23..=31).contains(&d) {
                    self.put(x, y, -53, TRIM);
                }
                if u.abs() == 4 && y < 63 || u.abs() <= 4 && y == 63 - u.abs() {
                    self.put(x, y, -53, SLATE);
                }
                if u.abs() == 4 && y == 61 {
                    self.put(x, y, -52, LIGHT);
                }
                if u.abs() == 5 && y < 60 || u.abs() == 9 && y < 73 {
                    self.put(x, y, -53, TRIM);
                }
            }
        }
        self.court();
        self.tower(-40, -54, 2, 52, 77, 10);
        self.tower(-22, -54, 2, 52, 77, 10);
        self.tower(-31, -69, 2, 73, 86, 8);
    }
    fn court(&mut self) {
        // Blue carpet from the open portico to a raised throne under a cloth of estate.
        self.fill([-40, 51, -74], [-22, 51, -54], OAK);
        self.fill([-40, 50, -54], [-22, 50, -54], TRIM);
        self.fill([-37, 51, -53], [-25, 51, -53], TRIM);
        for x in -40i32..=-22 {
            let a = (x + 31).abs();
            let top = 81 - a * 6 / 5;
            self.fill([x, 52, -74], [x, top, -74], stone(x, top, -74));
            if a <= 3 {
                self.fill([x, 52, -69], [x, 52, -54], state(171, if a == 3 { 4 } else { 11 }));
                self.fill([x, 54, -73], [x, 64 - a, -73], if a == 3 { GOLD } else { BANNER });
            }
            for z in [-70, -64, -58] {
                // Hammer beams, diagonal braces and pendants above each bay.
                let y = 73 - a;
                self.fill([x, y, z], [x, y + 1, z], OAK);
                self.fill([x, 73, z], [x, 74, z], OAK);
                if a == 6 {
                    self.fill([x, 52, z], [x, 72, z], state(17, 1));
                    for h in [52, 53, 65, 69] {
                        self.fill([x - 1, h, z], [x + 1, h, z], TRIM);
                    }
                    self.put(x, 56, z + 1, LIGHT);
                    self.fill([x, 59, z + 1], [x, 64, z + 1], BANNER);
                }
            }
        }
        self.fill([-36, 52, -73], [-26, 52, -70], TRIM);
        self.fill([-35, 53, -73], [-27, 53, -71], SILVER);
        self.fill([-32, 54, -72], [-30, 58, -72], GOLD);
        self.fill([-32, 54, -71], [-30, 54, -71], BANNER);
        for x in [-32, -30] {
            self.put(x, 55, -71, GOLD);
            self.put(x, 59, -72, LIGHT);
        }
        for x in [-35i32, -27] {
            self.fill([x, 52, -67], [x, 52, -58], state(85, 0));
            self.fill([x, 53, -67], [x, 53, -58], state(126, 5));
            for z in [-66, -63, -60] {
                self.put(x, 54, z, state(92, 0));
                self.put(x + (x + 31).signum(), 52, z, state(53, if x < -31 { 1 } else { 0 }));
            }
        }
        for z in [-64, -58] {
            self.fill([-31, 62, z], [-31, 72, z], CHAIN);
            for u in -3i32..=3 {
                for v in -3i32..=3 {
                    let d = u.abs() + v.abs();
                    if d == 3 || u == 0 || v == 0 {
                        self.put(-31 + u, 62, z + v, if d == 3 { GOLD } else { CHAIN });
                    }
                    if d == 3 && (u == 0 || v == 0) {
                        self.put(-31 + u, 63, z + v, LIGHT);
                        self.put(-31 + u, 64, z + v, FINIAL);
                    }
                }
            }
        }
    }

    // The crag above the great hall carries the royal keep and high galleries.
    fn citadel(&mut self) {
        for x in -67..=-13 {
            let dx = (x + 43i32).abs();
            let peak = 97 - dx / 3;
            let wing = if dx > 18 { -85 } else { -80 };
            for y in 67..=peak {
                let bay = (x + 67) % 6;
                let recess = matches!(bay, 2 | 3) && ((y - 65) % 9 >= 4);
                let block = if y == peak || (y - 65) % 9 == 2 {
                    TRIM
                } else if recess {
                    LIGHT
                } else {
                    stone(x, y, wing)
                };
                self.put(x, y, wing, block);
                if bay == 0 || y == peak || (y - 65) % 9 == 2 {
                    self.put(x, y, wing + 1, if bay == 0 { ASHLAR } else { TRIM });
                }
            }
            // Return the roof over the rear gallery and close the stepped wing ends.
            for d in 0i32..=14 {
                let top = peak + d.min(14 - d);
                let z = wing - d;
                self.fill([x, top, z], [x, top + 1, z], if d == 0 { SLATE } else { ROOF });
                if d == 14 || x == -67 || x == -13 || dx == 18 {
                    self.fill([x, 67, z], [x, top - 1, z], stone(x, peak, z));
                }
                for floor in (67..peak).step_by(9) {
                    if (1..14).contains(&d) {
                        self.put(x, floor, z, OAK);
                        if d == 13 && x % 6 != 0 {
                            self.fill([x, floor + 1, z], [x, floor + 3, z], state(47, 0));
                        }
                    }
                }
            }
        }
        // Tall roof ridges, stepped corner turrets and a central lantern.
        for (x, z, r, base, eaves, spire) in [
            (-50, -93, 8, 83, 111, 14),
            (-66, -88, 5, 71, 99, 15),
            (-26, -89, 5, 71, 98, 15),
            (-37, -80, 4, 75, 100, 17),
            (-59, -79, 4, 78, 97, 13),
            (-17, -82, 3, 68, 92, 12),
            (-44, -87, 2, 91, 111, 9),
            (-56, -90, 2, 91, 111, 9),
        ] {
            self.tower(x, z, r, base, eaves, spire);
        }
        // A clock dial with brass hands on the moonlit keep.
        for x in -5i32..=5 {
            for y in -5i32..=5 {
                let d = x * x + y * y;
                if d > 27 {
                    continue;
                }
                let hand = (x == 0 && y >= 0) || (x >= 0 && x == -y);
                let b = if d >= 20 {
                    TRIM
                } else if hand {
                    SLATE
                } else if d >= 13 && (x == 0 || y == 0) {
                    DARK
                } else {
                    LIGHT
                };
                self.fill([-50 + x, 104 + y, -86], [-50 + x, 104 + y, -83], SLATE);
                self.put(-50 + x, 104 + y, -82, if d >= 20 { GOLD } else { b });
            }
        }
        // Long heraldic drapes break up the bare white masonry.
        for center in [-62, -33, -21] {
            self.fill([center, 92, -85], [center, 92, -78], OAK);
            self.fill([center - 3, 92, -78], [center + 3, 92, -78], GOLD);
            for dx in -2i32..=2 {
                for dy in 0..15 - dx.abs() {
                    let trim = dx.abs() == 2 || dy == 0 || dy == 14 - dx.abs();
                    let badge = (dx.abs() + (dy - 6).abs() == 2) || (dx == 0 && dy == 9);
                    self.put(
                        center + dx,
                        92 - dy,
                        -78,
                        if badge {
                            SILVER
                        } else if trim {
                            SLATE
                        } else {
                            BANNER
                        },
                    );
                }
            }
        }
        // Narrow east ward and hanging galleries across the ravine.
        for x in 20..=78 {
            let z = -72 - (x - 20) / 5;
            let base = 62 + (x - 20) / 6;
            for y in 53..=base + 7 {
                let b = if y == base + 6 {
                    TRIM
                } else if (base..base + 4).contains(&y) && x % 5 == 1 {
                    LIGHT
                } else if y == base + 7 && x % 2 == 0 {
                    continue;
                } else {
                    stone(x, y, z)
                };
                self.put(x, y, z, b);
                if x % 5 == 0 {
                    self.put(x, y, z - 1, b);
                }
            }
        }
        for (x, z, r, h, spire) in [
            (23, -73, 3, 80, 10),
            (34, -75, 4, 81, 12),
            (54, -78, 5, 85, 12),
            (66, -81, 6, 96, 16),
            (79, -84, 4, 84, 12),
            (84, -90, 3, 90, 11),
        ] {
            self.tower(x, z, r, 55, h, spire);
        }
    }

    fn east_palace(&mut self) {
        // The arcaded library rises behind the curtain wall. The two
        // stepped gables frame a tall octagonal observatory.
        for x in 38i32..=74 {
            let bay = (x - 38).rem_euclid(6);
            let offset = ((x - 38).rem_euclid(18) - 9).abs();
            let ridge = 102 - offset;
            for z in -102..=-87 {
                self.fill([x, ridge, z], [x, ridge + 1, z], if z == -87 { TRIM } else { ROOF });
                if z == -102 || x == 38 || x == 74 {
                    self.fill([x, 65, z], [x, ridge - 1, z], stone(x, 71, z));
                }
                for h in [65, 74, 83, 92] {
                    self.put(x, h, z, OAK);
                    if z == -101 && bay != 0 {
                        self.fill([x, h + 1, z], [x, h + 4, z], state(47, 0));
                    }
                }
            }
            for y in 65..ridge {
                let h = (y - 65) % 9;
                let lancet = (2..=4).contains(&bay) && h >= 2 && h < 8 - (bay - 3).abs();
                let b = if y >= 94 && offset <= 2 && y < 100 - offset && offset != 1 {
                    LIGHT
                } else if y >= 93 {
                    stone(x, y, -87)
                } else if h == 0 || h == 8 {
                    TRIM
                } else if lancet && bay != 3 {
                    LIGHT
                } else if lancet {
                    DARK
                } else {
                    stone(x, y, -87)
                };
                self.put(x, y, -87, b);
                if bay == 0 || h == 0 {
                    self.put(x, y, -86, TRIM);
                }
                if matches!(b, LIGHT | AMBER) {
                    self.put(x, y, -86, state(95, 3));
                }
            }
        }
        self.tower(59, -96, 7, 85, 111, 19);
        self.tower(53, -90, 3, 90, 103, 13);
        self.tower(65, -90, 3, 90, 104, 13);
        self.tower(73, -89, 4, 71, 96, 15);
        for x in [46, 60] {
            self.fill([x, 74, -86], [x, 90, -84], TRIM);
            for u in -1i32..=1 {
                self.fill([x + u, 76 + u.abs(), -83], [x + u, 89, -83], BANNER);
                self.put(x + u, 84 + u.abs(), -83, SILVER);
                self.put(x + u, 84 - u.abs(), -83, SILVER);
                self.put(x + u, 90, -83, GOLD);
            }
        }
    }

    fn ramparts(&mut self) {
        for x in -55..=-14 {
            let step = (x + 55) % 6;
            for y in 39..=59 {
                let z = if step == 0 || y == 57 { -39 } else { -40 };
                let mat = if y == 57 || y == 48 {
                    TRIM
                } else if (53..=55).contains(&y) && step == 3 {
                    LIGHT
                } else if y == 59 && x % 2 == 0 {
                    continue;
                } else {
                    stone(x, y, z)
                };
                self.put(x, y, z, mat);
                if z == -39 {
                    self.put(x, y, -40, mat);
                }
            }
            if x % 12 == -3 {
                for dx in -1i32..=1 {
                    for j in 0..8 - dx.abs() {
                        self.put(
                            x + dx,
                            56 - j,
                            -38,
                            if j == 1 || j == 4 && dx == 0 { SILVER } else { BANNER },
                        );
                    }
                }
            }
        }
        self.tower(-36, -41, 3, 43, 64, 10);
        self.tower(-11, -41, 3, 30, 64, 10);
    }
    fn bridge(&mut self) {
        // Stone viaduct. Each span narrows into a pointed arch.
        for x in -15..=45 {
            let distance = ((x + 15) % 12i32 - 6).abs();
            let underside = match distance {
                0 => 48,
                1 => 47,
                2 => 46,
                3 => 45,
                4 => 43,
                _ => 29,
            };
            for y in underside..=51 {
                if y == 51 && x % 2 != 0 {
                    continue;
                }
                let edge = if y == 50 || distance >= 5 && y < 49 { -32 } else { -33 };
                for z in -37..=edge {
                    if y == 51 && z != -33 && z != -37 {
                        continue;
                    }
                    let mat = if y == 50 || y == underside || y == 41 {
                        TRIM
                    } else {
                        stone(x, y, z)
                    };
                    self.put(x, y, z, mat);
                }
                if distance <= 4 && (y == underside || y == underside + 1) {
                    self.put(x, y, -32, TRIM);
                }
                if distance == 6 && y < 48 {
                    self.put(x, y, -31, ASHLAR);
                }
            }
            if distance == 6 {
                self.put(x, 51, -33, DARK);
                self.put(x, 52, -33, LIGHT);
                self.put(x, 53, -33, SLATE);
            }
        }
    }
    fn courtyard(&mut self) {
        // Turn off the bridge through a vaulted wicket in the curtain wall.
        // Leave the opening clear through the projecting courses and drapes.
        for x in -18i32..=-14 {
            let a = (x + 16).abs();
            let h = 57 - a;
            self.fill([x, 50, -43], [x, 50, -33], TRIM);
            self.fill([x, 51, -41], [x, h - 1, -38], 0);
            self.fill([x, h, -40], [x, h, -38], SLATE);
            self.put(x, h + 1, -38, TRIM);
            if a == 2 {
                self.fill([x, 40, -36], [x, 49, -33], ASHLAR);
                self.fill([x, 51, -39], [x, h, -38], TRIM);
                self.put(x, 54, -37, LIGHT);
            }
            if a < 2 {
                self.fill([x, 51, -37], [x, 52, -34], 0);
            }
        }
        for x in -34..=-14 {
            self.fill([x, 50, -48], [x, 50, -44], if x % 4 == 0 { TRIM } else { ASHLAR });
        }
        self.fill([-34, 50, -53], [-28, 50, -49], TRIM);
        self.fill([-34, 51, -52], [-28, 51, -52], state(109, 3));
        for x in [-35, -27, -21, -14] {
            self.fill([x, 51, -49], [x, 53, -49], FINIAL);
            self.put(x, 54, -49, LIGHT);
            self.put(x, 55, -49, SLATE);
        }
    }

    fn bridge_house(&mut self) {
        // A fortified toll house straddles the westernmost free pier. The
        // road runs east-west beneath the guardroom and its open gallery.
        for u in -5i32..=5 {
            let x = -3 + u;
            let a = u.abs();
            for v in -5i32..=5 {
                let z = -35 + v;
                let b = v.abs();
                let spring = 60 - b;
                if a <= 2 && b >= 3 {
                    self.fill([x, 30, z], [x, 49, z], stone(x, 45, z));
                }
                self.put(x, 50, z, TRIM);
                self.put(x, 61, z, OAK);
                self.put(x, 71, z, TRIM);
                if a.max(b) == 5 {
                    for y in 51..=70 {
                        let t = if b == 5 { a } else { b };
                        if b < 4 && y < spring {
                            continue;
                        }
                        if t < 4 && y >= 63 && y < 69 - t / 2 && t % 2 == 1 {
                            self.put(x - u / 5, y, z - v / 5, LIGHT);
                            self.put(x, y, z, state(95, 11));
                            continue;
                        }
                        let band = y == spring || matches!(y, 52 | 60 | 62 | 69);
                        self.put(x, y, z, if band { TRIM } else { stone(x, y, z) });
                        if band || t == 4 {
                            self.put(x + u / 5, y, z + v / 5, if band { SILVER } else { ASHLAR });
                        }
                    }
                }
                let roof = 72 + (5 - a.max(b));
                self.fill(
                    [x, roof, z],
                    [x, roof + 1, z],
                    if b == 0 || a == 5 { SLATE } else { ROOF },
                );
                if a == 5 {
                    self.fill([x, 72, z], [x, roof - 1, z], ASHLAR);
                }
            }
            if a <= 3 {
                self.fill([x, 53, -29], [x, 59 - a, -29], BANNER);
                self.put(x, 56 - a, -28, SILVER);
                self.put(x, 57 - a, -28, GOLD);
            }
        }
        for x in [-6, -2] {
            self.fill([x, 62, -38], [x + 2, 64, -38], state(47, 0));
        }
        self.fill([-4, 62, -35], [-2, 62, -35], OAK);
        self.put(-3, 63, -35, state(116, 0));
        self.fill([-3, 67, -35], [-3, 70, -35], CHAIN);
        self.put(-3, 66, -35, LIGHT);
        self.fill([-3, 51, -39], [-3, 60, -39], state(65, 3));
        self.put(-3, 61, -39, state(96, 0));
        self.tower(-3, -35, 5, 71, 81, 13);
        // Long, forked standards suspended from the gatehouse cornice.
        for x in [-8, 2] {
            self.fill([x, 51, -29], [x, 74, -29], state(17, 1));
            self.fill([x - 1, 70, -28], [x + 1, 70, -28], GOLD);
            for u in -1i32..=1 {
                self.fill([x + u, 58 - u.abs(), -28], [x + u, 69, -28], BANNER);
                self.put(x + u, 65 - u.abs(), -28, SILVER);
                self.put(x + u, 63 + u.abs(), -28, SILVER);
            }
            self.fill([x, 72, -29], [x, 75, -29], SLATE);
            self.put(x, 76, -29, AMBER);
            self.put(x, 77, -29, GOLD);
        }
    }

    fn royal_gallery(&mut self) {
        // An upper covered passage above the carriageway. The two end bays
        // open into the library and the eastern watch platform.
        self.tower(31, -35, 6, 50, 79, 14);
        self.fill([26, 50, -40], [36, 50, -30], TRIM);
        self.fill([25, 51, -36], [37, 55, -34], 0);
        self.fill([26, 61, -39], [36, 61, -31], OAK);
        self.fill([31, 51, -40], [31, 70, -40], state(65, 3));
        self.fill([31, 61, -40], [31, 61, -39], OAK);
        self.put(31, 61, -40, state(96, 0));
        self.fill([26, 62, -37], [26, 64, -33], 0);
        self.fill([33, 62, -38], [35, 65, -38], state(47, 0));
        self.fill([33, 62, -32], [35, 65, -32], state(47, 0));
        self.put(31, 62, -35, state(116, 0));
        for x in 3i32..=25 {
            let t = (x - 14).abs();
            let bay = (x - 4).rem_euclid(5);
            let soffit = 60 - (t * t / 14);
            for v in -3i32..=3 {
                let z = -35 + v;
                if v.abs() < 3 {
                    self.put(x, 61, z, OAK);
                }
                if v.abs() == 2 {
                    self.fill([x, soffit, z], [x, 60, z], stone(x, soffit, z));
                    self.put(x, soffit, z + v.signum(), TRIM);
                    self.put(x, 61, z + v.signum(), SLATE);
                    self.put(x, 62, z, CHAIN);
                    if bay == 0 {
                        self.fill([x, 62, z], [x, 67, z], state(17, 1));
                        self.put(x, 63, z, GOLD);
                    } else if bay == 1 || bay == 4 {
                        self.put(x, 66, z, OAK);
                    }
                }
                let y = 70 - v.abs();
                self.fill(
                    [x, y, z],
                    [x, y + 1, z],
                    if v == 0 {
                        GOLD
                    } else if bay == 0 {
                        SLATE
                    } else {
                        ROOF
                    },
                );
            }
            if bay == 0 {
                self.fill([x, 67, -38], [x, 67, -32], OAK);
                self.fill([x, 65, -32], [x, 66, -32], FINIAL);
                self.put(x, 64, -32, AMBER);
                self.put(x, 63, -32, GOLD);
                self.put(x, 72, -35, FINIAL);
            }
        }
        // Carve the portals through both skins of the octagonal east tower.
        self.fill([2, 62, -36], [3, 65, -34], 0);
        self.fill([25, 62, -36], [27, 65, -34], 0);
        self.fill([13, 61, -32], [15, 61, -31], GOLD);
        self.fill([14, 58, -31], [14, 60, -31], CHAIN);
        self.put(14, 57, -31, AMBER);
        self.put(14, 56, -31, GOLD);
        for x in [9, 19] {
            self.fill([x, 65, -35], [x, 66, -35], FINIAL);
            self.put(x, 64, -35, AMBER);
        }
    }

    fn fir(&mut self, x: i32, y: i32, z: i32, h: i32) {
        for j in 0..=h {
            let r = match h - j {
                0 | 1 => 0,
                2 | 3 => 1,
                n => {
                    if n % 2 == 0 {
                        2
                    } else {
                        1
                    }
                }
            };
            for a in -r..=r {
                for b in -r..=r {
                    if a * a + b * b <= r * r {
                        self.put(x + a, y + j, z + b, IVY);
                    }
                }
            }
        }
    }
    fn cliffs(&mut self) {
        // A broken basalt escarpment beneath the curtain wall.
        for x in -67i32..=-10 {
            for z in -73..=-30 {
                let edge = (x + 11).max(z + 38);
                let noise = ((x as f32 * 1.3).sin() * 1.7 + (z as f32 * 0.57).sin() * 2.) as i32;
                let top = if edge <= 0 { 50 } else { (50 - edge * 4 + noise).min(48) };
                for y in 29..=top {
                    if y < top && edge < 0 {
                        continue;
                    }
                    let b = if y == top && edge >= 1 {
                        state(2, 0)
                    } else if (x * z + 3 * y) % 7 == 0 {
                        state(4, 0)
                    } else {
                        state(1, 0)
                    };
                    self.put(x, y, z, b);
                }
            }
        }
        // Jagged far ridges across the gorge.
        for x in -135..=175 {
            let height = |a: i32, h: i32| h - (x - a).abs() * 3 / 4;
            let peak = height(-95, 91)
                .max(height(-8, 83))
                .max(height(21, 89))
                .max(height(39, 81))
                .max(height(86, 95))
                .max(height(132, 83))
                .max(height(-128, 77));
            let jitter = ((x as f32 * 1.8).cos() * 1.6 + (x as f32 * 0.63).sin() * 2.) as i32;
            for y in 30..=peak + jitter {
                let z = -117 + (peak + jitter - y) / 4;
                self.put(x, y, z, if y > 79 + jitter { state(80, 0) } else { state(1, 0) });
                self.put(x, y, z - 1, state(1, 0));
            }
        }
        // A forest along the near ridge, visible in the gaps below the bridge.
        for x in -15i32..=61 {
            let y = 53 + (x - 12).abs() / 4 + (2. * (x as f32 * 0.42).cos()) as i32;
            for h in 29..=y {
                self.put(x, h, -55, state(1, 0));
                self.put(x, h, -54, state(1, 0));
            }
            if x % 3 == 0 {
                self.fir(x, y - 2, -54, 7 + (x * x + 37 * x).rem_euclid(5));
            }
        }
        for (x, y, z, h) in [
            (-23, 37, -35, 7),
            (-19, 36, -35, 9),
            (-27, 34, -34, 6),
            (-16, 37, -36, 6),
            (-20, 31, -33, 6),
            (-9, 33, -37, 8),
            (-11, 30, -34, 6),
            (-13, 34, -35, 8),
        ] {
            self.fir(x, y, z, h);
        }
        // The camera never sees the lake past the mountain walls or
        // beneath the lookout. Avoid meshing those hidden columns.
        for x in -64..=63 {
            for z in -79..=-32 {
                self.put(x, 28, z, state(1, 0));
                self.put(x, 29, z, state(9, 0));
            }
        }
        self.tower(56, -39, 4, 30, 61, 13);
        self.tower(74, -54, 3, 36, 68, 15);
        for x in 35..=68 {
            for y in 30..=53 + (x - 35) / 3 {
                self.put(x, y, -36 + (x % 5) / 2, stone(x, y, -36));
            }
        }
    }
    fn lookout(&mut self) {
        for x in 9..=18 {
            for z in 7..=14 {
                if x + z < 19 {
                    continue;
                }
                let edge = x == 9 || z == 7 || x + z == 19;
                let top = if edge { TRIM } else { stone(x, 64, z) };
                self.put(x, 64, z, top);
                if edge {
                    for y in 43..64 {
                        self.put(x, y, z, stone(x, y, z));
                    }
                    if z == 7 && x >= 12 {
                        self.put(x, 65, z, DARK);
                    }
                }
            }
        }
        // A timber promenade with carved iron edging and a brazier.
        for z in 7..=13 {
            for x in 9..=17 {
                if x + z < 19 {
                    continue;
                }
                let edge = x + z == 19 || z == 7 || x == 9;
                self.put(
                    x,
                    64,
                    z,
                    if edge {
                        SLATE
                    } else if x % 4 == 1 {
                        state(17, 9)
                    } else {
                        OAK
                    },
                );
            }
        }
        self.put(10, 64, 10, state(98, 3));
        self.put(9, 64, 10, GOLD);
        self.put(11, 64, 8, GOLD);
        for x in 12..=17 {
            self.put(x, 65, 7, FINIAL);
            self.put(x, 64, 7, if x % 3 == 0 { GOLD } else { SLATE });
        }
        self.put(13, 65, 8, state(98, 3));
        self.put(13, 66, 8, state(50, 5));
        self.put(12, 65, 8, state(126, 1));
        self.put(12, 65, 9, state(47, 0));
        self.put(12, 66, 9, state(140, 0));
        self.put(11, 65, 8, IVY);
        self.put(11, 66, 8, state(38, 0));
    }
    pub(super) fn build() -> (ClientWorld, Vec<Vec3>) {
        let mut c = Castle::default();
        c.cliffs();
        c.east_palace();
        c.citadel();
        c.tower(-48, -75, 5, 49, 82, 12);
        c.tower(-57, -73, 2, 49, 81, 10);
        c.tower(-43, -72, 2, 49, 80, 10);
        c.tower(-52, -59, 4, 49, 73, 11);
        c.tower(-17, -71, 3, 48, 75, 12);
        c.hall();
        c.ramparts();
        c.bridge();
        c.bridge_house();
        c.royal_gallery();
        c.lookout();
        for (x, z) in [(-16, -36), (-28, -37), (-29, -37), (-17, -36), (-12, -37)] {
            for y in 40..=46 + (-x % 4) {
                c.put(x, y, z, IVY);
            }
        }
        c.courtyard();
        let world = &mut c.world;
        c.lights.retain(|p| {
            let [x, y, z] = p.floor().as_ivec3().to_array();
            matches!(world.get_block(x, y, z), LIGHT | AMBER)
        });
        // Limit the sky channel instead of turning down the sun tint, to keep
        // the stone neutral in moonlight. Both nibbles store light level eleven.
        for col in world.chunks.values_mut() {
            for section in col.sections.iter_mut().flatten() {
                section.sky_light.fill(0xbb);
            }
        }
        // Bake the falloff around the lancets once. The set has no tick loop.
        for center in &c.lights {
            let [x, y, z] = center.floor().as_ivec3().to_array();
            super::valley::bake_light(world, x, y, z, 3, 9, 2);
        }
        // Adjacent panes share their glow. Keep the whole dial lit by the baked light.
        c.lights
            .retain(|p| p.z > -60. || (p.x as i32 + p.y as i32 * 2).rem_euclid(4) == 0);
        world.dirty_chunks.extend(world.chunks.keys().copied());
        (c.world, c.lights)
    }
}

pub(super) fn lights(points: &[Vec3], elapsed_secs: f32, mut glow: impl FnMut(Vec3, f32, f32)) {
    let torch = vec3(13.5, 66.68, 8.57);
    for i in 0..11 {
        let phase = ((i as f32) * 0.43 + elapsed_secs * 0.48).fract();
        let x = 0.25 * (i as f32 * 1.41 + elapsed_secs * 2.).cos() * phase;
        glow(torch + vec3(x, phase * 1.35, 0.), 0.04, 2. * (1. - phase));
    }
    glow(torch, 1.4, 0.28);
    glow(torch, 0.28, 1.65);
    for p in points {
        let k = 1. + 0.08 * (elapsed_secs * 3. + p.x + p.y).sin();
        glow(*p + vec3(0.25, 0., 0.58), 2.3, k * 0.14);
        glow(*p + vec3(0.25, 0., 0.58), 0.92, k * 0.32);
    }
}

pub(super) fn midnight(frame_extras: &mut valkyria_render::FrameExtras, eye: Vec3, elapsed_secs: f32) {
    use valkyria_render::LineVertex;
    // A slowly drifting bank of moonlit clouds, behind the mountain meshes.
    // Precompute all time-invariant row/col terms + static index buffer once and evaluate
    // animated wave phases with 3 `sin_cos()` calls per frame via angle-addition identities.
    const ROWS: usize = 41;
    const COLUMNS: usize = 114;
    const VERT_COUNT: usize = ROWS * (COLUMNS + 1);
    struct MidnightCell {
        x: f32,
        y: f32,
        base_l: f32,
        cloud_scale: f32,
        s1: f32,
        c1: f32,
        s2: f32,
        c2: f32,
        s3: f32,
        c3: f32,
    }
    struct MidnightTable {
        cells: Vec<MidnightCell>,
        indices: Vec<u32>,
    }
    static TABLE: std::sync::LazyLock<MidnightTable> = std::sync::LazyLock::new(|| {
        let mut cells = Vec::with_capacity(VERT_COUNT);
        let mut indices = Vec::with_capacity((ROWS - 1) * COLUMNS * 6);
        for row in 0..ROWS {
            let y = row as f32 * 3. - 16.;
            let h = (y / 55.).clamp(0., 1.);
            let row_base_l = 0.058 + 0.295 * (1. - h.powf(1.28));
            let cloud_scale = 0.051 * (1. - (h - 0.58).abs() * 1.75).max(0.);
            let v = y * 0.82;
            let silver_y = ((y - 49.) / 12.).powi(2);
            for col in 0..=COLUMNS {
                let x = (col as f32 - COLUMNS as f32 * 0.5) * 4.;
                let u0 = x * 0.076;
                let (s1, c1) = (u0 + v).sin_cos();
                let (s2, c2) = (v * 1.73 - u0 * 0.39).sin_cos();
                let (s3, c3) = (v * 0.75 + u0 * 1.63).sin_cos();
                let silver = 1. / (1. + ((x - 33.) / 24.).powi(2) + silver_y);
                cells.push(MidnightCell {
                    x,
                    y,
                    base_l: row_base_l + 0.132 * silver,
                    cloud_scale,
                    s1,
                    c1,
                    s2,
                    c2,
                    s3,
                    c3,
                });
                if col > 0 && row > 0 {
                    let b = (row * (COLUMNS + 1) + col) as u32;
                    let a = b - COLUMNS as u32 - 1;
                    indices.extend_from_slice(&[a - 1, a, b - 1, b - 1, a, b]);
                }
            }
        }
        MidnightTable { cells, indices }
    });
    let table = &*TABLE;
    let du = elapsed_secs * 0.045;
    let (dt1_s, dt1_c) = du.sin_cos();
    let (dt2_s, dt2_c) = (du * 0.39).sin_cos();
    let (dt3_s, dt3_c) = (du * 1.63).sin_cos();
    let base_v = frame_extras.sky_backdrop_verts.len() as u32;
    frame_extras.sky_backdrop_verts.reserve(table.cells.len());
    for c in &table.cells {
        let term1 = (c.s1 * dt1_c + c.c1 * dt1_s) * 0.43;
        let term2 = (c.c2 * dt2_c + c.s2 * dt2_s) * 0.34;
        let term3 = (c.s3 * dt3_c + c.c3 * dt3_s) * 0.23;
        let l = (c.base_l + (term1 + term2 + term3) * c.cloud_scale).max(0.018);
        frame_extras.sky_backdrop_verts.push(LineVertex {
            pos: [eye.x + c.x, eye.y + c.y, eye.z - 110.],
            color: [l * 0.75, l * 0.93, l * 1.31 + 0.052, 1.],
        });
    }
    if base_v == 0 {
        frame_extras.sky_backdrop_indices.extend_from_slice(&table.indices);
    } else {
        frame_extras.sky_backdrop_indices.reserve(table.indices.len());
        frame_extras
            .sky_backdrop_indices
            .extend(table.indices.iter().map(|&idx| base_v + idx));
    }
}

// Small silhouettes follow separate banking orbits above the pass. Mesh space
// is in blocks so wings and bodies are occluded by towers on the far sweep.
pub(super) fn flight(frame_extras: &mut valkyria_render::FrameExtras, elapsed_secs: f32) {
    use valkyria_models::EntityVertex;
    use valkyria_render::{EntityBatchTexture, LitEntityBatch};
    let texture = EntityBatchTexture::CachedPlayerSkin(super::valley::GLOW);
    let mut flock = LitEntityBatch::opaque(texture, Vec::with_capacity(108), Vec::with_capacity(108), 15, 15);
    flock.unshaded = true;
    flock.fullbright = true;
    for i in 0..6 {
        let fi = i as f32;
        let a = 0.29 * elapsed_secs + fi * 0.36 - 0.8;
        let p = vec3(
            4. + (28. + fi) * a.cos(),
            79. + 1.8 * (a * 3. + fi).sin() + 0.64 * fi,
            -48. + 15. * a.sin(),
        );
        let forward = vec3(-28. * a.sin(), 0., 15. * a.cos()).normalize();
        let lateral = Vec3::Y.cross(forward);
        let mut triangle = |a: Vec3, b: Vec3, c: Vec3| {
            for offset in [a, b, c] {
                flock.indices.push(flock.verts.len() as u32);
                flock.verts.push(EntityVertex {
                    pos: (p + offset).to_array(),
                    uv: [0.5; 2],
                    normal: [0., 1., 0.],
                    color: [0.012, 0.014, 0.02, 1.],
                });
            }
        };
        let beat = (elapsed_secs * (7.8 + 0.38 * fi) + fi).sin();
        for sign in [-1., 1.] {
            let root = sign * lateral * 0.15;
            let elbow = sign * lateral * 0.64 + Vec3::Y * (0.25 + 0.27 * beat) + forward * 0.1;
            let tip = sign * lateral * 1.17 + Vec3::Y * (0.53 * beat + 0.13 * sign) - forward * 0.24;
            triangle(forward * 0.47, root - Vec3::Y * 0.14, -forward * 0.53);
            triangle(forward * 0.25, elbow, -forward * 0.34);
            triangle(elbow, tip, -forward * 0.34);
        }
    }
    frame_extras.lit_entity_batches.push(flock);
}
