//! Cologne-inspired skyline viewed from a high terrace at blue hour.
//! The west door is the local origin. +Z points towards the viewer.
mod nave;
mod sanctuary;
mod station;
mod towers;
mod town;
mod twilight;

use super::valley::state;
use glam::{Vec3, vec3};
use valkyria_world::ClientWorld;
pub(super) use twilight::draw;

const STONE: u16 = state(98, 0);
const TRIM: u16 = state(1, 6);
const DARK: u16 = state(159, 7);
const SLATE: u16 = state(168, 2);
const COPPER: u16 = state(168, 1);
const SPRUCE: u16 = state(5, 1);
const EDGE: u16 = state(1, 4);
const GOLD: u16 = state(41, 0);
const LIGHT: u16 = state(89, 0);
const AMBER: u16 = state(124, 0);
const IRON: u16 = state(101, 0);
const TORCH: u16 = state(50, 5);

fn stone(x: i32, y: i32, z: i32) -> u16 {
    match (x * 53 + y * 97 + z * 31 + x * y - y * z).rem_euclid(19) {
        0 => state(98, 2),
        1..=4 => state(1, 5),
        5 => state(4, 0),
        _ => STONE,
    }
}

#[derive(Default)]
struct Site {
    world: ClientWorld,
    lamps: Vec<[i32; 3]>,
    reflect_aisle: bool,
}

impl Site {
    fn put(&mut self, x: i32, y: i32, z: i32, block: u16) {
        if self.reflect_aisle && x > 0 {
            self.place(-x, y, z, block);
        }
        self.place(x, y, z, block);
    }

    fn place(&mut self, x: i32, y: i32, z: i32, block: u16) {
        let (x, y, z) = (x - 64, y + 34, z - 112);
        if matches!(block, AMBER | LIGHT | TORCH) {
            self.lamps.push([x, y, z]);
        }
        self.world.set_block(x, y, z, block);
    }

    fn fill(&mut self, [x0, y0, z0]: [i32; 3], [x1, y1, z1]: [i32; 3], block: u16) {
        for z in z0..=z1 {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    self.put(x, y, z, block);
                }
            }
        }
    }

    fn plaza(&mut self) {
        // The narrow alley next to the nave is visible between the flying buttresses.
        self.fill([23, -1, -86], [54, -1, -9], STONE);
        self.fill([42, -1, -47], [208, -1, -9], STONE);
        self.fill([-96, -1, -14], [-31, -1, -9], STONE);
        // Shallow roof silhouettes at the ends of the sight lines down the streets.
        for x in (-136i32..=-37).chain(38..=248) {
            let ridge = 15 + (x.div_euclid(21) * 29).rem_euclid(11);
            let edge = (x.rem_euclid(21) - 10).abs();
            let top = ridge - edge / 2;
            self.fill([x, 6, -48], [x, top, -48], SLATE);
            if x.rem_euclid(21) == 6 {
                self.fill([x, top, -48], [x, top + 3, -48], SLATE);
            }
        }
        for z in -8..=34 {
            let width = 122i32 - z;
            let y = if z < 9 { -1 } else { -2 - (z - 9).min(4) };
            for x in (74 - width * 5 / 4)..=(74 + width * 5 / 4) {
                if z < 1 && (-30..=21).contains(&x) {
                    continue;
                }
                let trim = z < 14 || x.rem_euclid(14) == 0 || z % 10 == 0;
                self.put(x, y, z, if trim { TRIM } else { stone(x, y, z) });
            }
        }
        for x in (-34..=50).step_by(14) {
            self.fill([x, -5, 28], [x, 0, 28], state(113, 0));
            self.put(x, 1, 28, LIGHT);
            self.put(x, 2, 28, SLATE);
        }
    }

    fn terrace(&mut self) {
        // At the player's feet. Keep the left side open all the way to the cathedral steps.
        for z in 120..=127 {
            for x in 74..=81 {
                let b = if z == 120 || x == 74 { TRIM } else { STONE };
                self.put(x, 30, z, b);
                self.put(x, 29, z, DARK);
            }
        }
        for x in 74..=81 {
            for z in 120..=127 {
                let b = if x == 74 || z == 120 {
                    TRIM
                } else if (z + x) % 4 == 0 {
                    SLATE
                } else {
                    SPRUCE
                };
                self.put(x, 30, z, b);
            }
        }
        // Copper edging with gold studs on the hotel balcony.
        for x in 75..=81 {
            self.put(x, 30, 119, if x % 2 == 1 { GOLD } else { COPPER });
            self.put(x, 31, 119, if x % 2 == 1 { state(139, 0) } else { IRON });
        }
        self.put(77, 31, 120, state(17, 1));
        self.put(77, 32, 120, state(98, 3));
        self.put(77, 33, 120, TORCH);
        self.put(76, 31, 120, state(18, 5));
        self.put(76, 32, 120, state(38, 1));
        self.put(75, 31, 120, state(126, 1));
        self.put(74, 30, 120, GOLD);
        self.put(74, 30, 122, TRIM);
    }

    fn finish(mut self) -> (ClientWorld, Vec<Vec3>) {
        // Bake warm light around windows once. Many windows are adjacent, so
        // use max light and only keep a sparse set of halos for the live pass.
        let world = &mut self.world;
        for col in world.chunks.values_mut() {
            for section in col.sections.iter_mut().flatten() {
                section.sky_light.fill(0xcc);
            }
        }
        self.lamps.sort_unstable();
        self.lamps.dedup();
        let mut halos = Vec::new();
        for [x, y, z] in self.lamps {
            let block = world.get_block(x, y, z);
            if !matches!(block, LIGHT | AMBER | TORCH) {
                continue;
            }
            let cathedral = (-96..=-28).contains(&x) && z < -100;
            let spacing = if cathedral { 3 } else { 14 };
            if block == TORCH || z == -84 || (x * 7 + y * 5 + z).rem_euclid(spacing) == 0 {
                halos.push(vec3(
                    x as f32 + 0.5,
                    y as f32 + if block == TORCH { 0.7 } else { 0.5 },
                    z as f32 + 0.5,
                ));
            }
            super::valley::bake_light(world, x, y, z, 2, 15, 3);
        }
        world.dirty_chunks.extend(world.chunks.keys().copied());
        (self.world, halos)
    }
}

pub(super) fn build() -> (ClientWorld, Vec<Vec3>) {
    let mut site = Site::default();
    site.plaza();
    town::build(&mut site);
    town::exchange(&mut site);
    station::build(&mut site);
    nave::build(&mut site);
    towers::build(&mut site);
    sanctuary::build(&mut site);
    site.terrace();
    site.finish()
}
