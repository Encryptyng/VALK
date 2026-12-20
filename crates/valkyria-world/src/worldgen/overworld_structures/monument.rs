//! StructureOceanMonument.StartMonument and the modular monument rooms.
use super::geometry::{MapSeed, intersects, world_box, world_pos};
use super::placement::Placement;
use super::{Box3, ChunkColumn, OverworldGenerator, WorldGenRng, gen_blocks::*};
pub(super) use plan::Monument;
use plan::*;

mod plan;
mod rooms;
mod shell;
mod special;

const ROUGH: u16 = PRISMARINE;
const BRICK: u16 = PRISMARINE_BRICKS;
const DARK: u16 = DARK_PRISMARINE;
const LIGHT: u16 = SEA_LANTERN;

struct Builder<'p, 'c> {
    p: &'p mut Placement<'c>,
    sea: i32,
}

impl Monument {
    pub(super) fn draw(&self, p: &mut Placement<'_>, sea: i32) {
        if !p.begin(self.bounds, self.dir) {
            return;
        }
        let mut builder = Builder { p, sea };
        builder.exterior();
        for &room in &self.rooms {
            if builder.p.begin(room.bounds, self.dir) {
                builder.room(room, &self.grid);
            }
        }
    }
}

impl Builder<'_, '_> {
    fn flood(&mut self, [x, y, z, u, v, w]: [i32; 6]) {
        let waterline = self.sea - self.p.bounds.y0;
        if y < waterline {
            self.p.fill([x, y, z, u, v.min(waterline - 1), w], WATER);
        }
        if v >= waterline {
            self.p.fill([x, y.max(waterline), z, u, v, w], AIR);
        }
    }

    fn ceiling(&mut self, x: i32, y: i32, z: i32, u: i32, w: i32) {
        for a in x..=u {
            for b in z..=w {
                if self.p.get(a, y, b) == WATER {
                    self.p.set(a, y, b, ROUGH);
                }
            }
        }
    }

    fn perimeter(&mut self, x: i32, z: i32, u: i32, w: i32, y: i32, state: u16) {
        for a in [x, u] {
            self.p.fill([a, y, z, a, y, w], state);
        }
        for b in [z, w] {
            self.p.fill([x + 1, y, b, u - 1, y, b], state);
        }
    }

    fn floor(&mut self, x: i32, z: i32, hole: bool) {
        if !hole {
            self.p.fill([x, 0, z, x + 7, 0, z + 7], ROUGH);
            return;
        }
        for u in 0..8 {
            for w in 0..8 {
                let (a, b) = ((2 * u - 7i32).abs(), (2 * w - 7i32).abs());
                if (a, b) == (1, 1) {
                    continue;
                }
                let state = if (a, b) == (1, 3) || (a, b) == (3, 1) {
                    BRICK
                } else {
                    ROUGH
                };
                self.p.set(x + u, 0, z + w, state);
            }
        }
    }
}

impl OverworldGenerator {
    fn monument_near(&self, cx: i32, cz: i32, pad: i32) -> Option<[i32; 3]> {
        super::find_in_grid_3x3(
            cx,
            cz,
            Self::MONUMENT_GRID_SPACING,
            |gx, gz, x0, x1, z0, z1| {
                let (x, z) = self.ocean_monument_candidate_xz(gx, gz);
                if x - 29 <= x1 + pad
                    && x + 28 >= x0 - pad
                    && z - 29 <= z1 + pad
                    && z + 28 >= z0 - pad
                {
                    self.ocean_monument_in_cell(gx, gz)
                } else {
                    None
                }
            },
        )
    }

    pub fn ocean_monument_origin(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        self.monument_near(cx, cz, 0)
    }

    pub fn ocean_monument_elder_guardian_positions(&self, cx: i32, cz: i32) -> Vec<[i32; 3]> {
        let Some([x, _, z]) = self.ocean_monument_origin(cx, cz) else {
            return Vec::new();
        };
        let building = Monument::new(self.seed, x >> 4, z >> 4);
        building
            .elders()
            .filter(|&[u, _, w]| u >> 4 == cx && w >> 4 == cz)
            .collect()
    }

    pub(in crate::worldgen) fn draw_monument_window(
        &self,
        px: i32,
        pz: i32,
        columns: &mut [ChunkColumn; 4],
        rng: &mut WorldGenRng,
        first: Option<(i32, i32)>,
    ) {
        let Some([x, _, z]) = self.monument_near(px, pz, 8) else {
            return;
        };
        let building = Monument::new(self.seed, x >> 4, z >> 4);
        let area = Box3::new(px * 16 + 8, 1, pz * 16 + 8, px * 16 + 23, 255, pz * 16 + 23);
        if intersects(building.bounds, area) {
            Placement::render_window(
                px,
                pz,
                columns,
                rng,
                first,
                &mut |i, j| self.generate_raw_chunk(i, j),
                |p| building.draw(p, self.settings.sea_level as i32),
            );
        }
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn generate_ocean_monuments_with_rng(
        &self,
        cx: i32,
        cz: i32,
        col: &mut ChunkColumn,
        rngs: &mut [WorldGenRng; 4],
    ) -> bool {
        let Some([x, _, z]) = self.monument_near(cx, cz, 8) else {
            return false;
        };
        let building = Monument::new(self.seed, x >> 4, z >> 4);
        Placement::render(
            rngs,
            col,
            building.bounds,
            &mut |x, z| self.generate_raw_chunk(x, z),
            |p| {
                building.draw(p, self.settings.sea_level as i32);
            },
        );
        building.bounds.overlaps_chunk(cx, cz)
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn generate_ocean_monuments(
        &self,
        cx: i32,
        cz: i32,
        col: &mut ChunkColumn,
    ) -> bool {
        self.generate_ocean_monuments_with_rng(
            cx,
            cz,
            col,
            &mut MapSeed::new(self.seed).windows(cx, cz),
        )
    }
}
