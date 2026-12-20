//! Block placement for the nine non-road pieces in 1.8.9 StructureVillagePieces.
//! Local X is the width of the facade. Local Z increases into the building.

use super::{VillageBuilding, VillageBuildingKind as Kind};
use crate::ChunkColumn;
use crate::worldgen::{gen_blocks::*, noise::WorldGenRng, torch_for_dir};

#[cfg(test)]
mod tests;

/// Church leaves (2,4,6) untouched. In two orientations both side torches
/// depend on terrain at that position. Cache it only if a torch and its
/// support are separated by a storage chunk boundary.
fn church_support_at(b: &VillageBuilding, terrain: impl FnOnce([i32; 3]) -> u16) -> bool {
    if b.kind != Kind::Church || b.door_dir < 2 {
        return false;
    }
    let pos = b.local_to_world(2, 4, 6);
    let across = if b.door_dir == 2 { pos[0] } else { pos[2] };
    matches!(across & 15, 0 | 15) && crate::block_props(terrain(pos)).opaque
}

pub(super) fn church_support(b: &VillageBuilding, g: &crate::worldgen::OverworldGenerator) -> bool {
    church_support_at(b, |[x, y, z]| {
        g.generate_raw_chunk(x >> 4, z >> 4).get_block(
            (x & 15) as usize,
            y as usize,
            (z & 15) as usize,
        )
    })
}

/// A storage chunk intersects four possible Java population boxes. Run each
/// intersecting part in population order so block callbacks can see earlier
/// walls. A step or eave outside the piece may only be built if the piece
/// itself intersects that population box.
pub(super) fn render(
    chunk: &mut ChunkColumn,
    chunk_x: i32,
    chunk_z: i32,
    b: &VillageBuilding,
    desert: bool,
) {
    let cx = chunk_x * 16;
    let cz = chunk_z * 16;
    let first_x = (b.x0 - 8) >> 4;
    let first_z = (b.z0 - 8) >> 4;
    for pz in first_z..=((b.z1 - 8) >> 4) {
        for px in first_x..=((b.x1 - 8) >> 4) {
            let ax = px * 16 + 8;
            let az = pz * 16 + 8;
            let x0 = cx.max(ax);
            let z0 = cz.max(az);
            let x1 = (cx + 15).min(ax + 15);
            let z1 = (cz + 15).min(az + 15);
            if x0 > x1 || z0 > z1 {
                continue;
            }

            let mut plot = Plot {
                chunk,
                b,
                desert,
                x0,
                z0,
                x1,
                z1,
            };
            match b.kind {
                Kind::WoodHut => plot.wood_hut(),
                Kind::SmallHouse => plot.house4_garden(),
                Kind::LargeHouse => plot.hall(),
                Kind::LHouse => plot.house3(),
                Kind::Library => plot.house1(),
                Kind::Church => plot.church(),
                Kind::Blacksmith => plot.house2(),
                Kind::Field1 | Kind::Field2 => {
                    let index = (px - first_x) + 2 * (pz - first_z);
                    plot.field(b.age_seed[index as usize]);
                }
            }
        }
    }
}

struct Plot<'a> {
    chunk: &'a mut ChunkColumn,
    b: &'a VillageBuilding,
    desert: bool,
    x0: i32,
    z0: i32,
    x1: i32,
    z1: i32,
}

impl Plot<'_> {
    #[inline]
    fn material(&self, block: u16) -> u16 {
        if self.desert {
            match block {
                COBBLESTONE | OAK_LOG => SANDSTONE,
                OAK_PLANKS => SMOOTH_SANDSTONE,
                OAK_STAIRS_EAST..=OAK_STAIRS_NORTH
                | COBBLESTONE_STAIRS_EAST..=COBBLESTONE_STAIRS_NORTH => {
                    SANDSTONE_STAIRS_EAST | (block & 3)
                }
                _ => block,
            }
        } else {
            block
        }
    }

    /// StructureComponent.getMetadataWithOffset mirrors one axis for two
    /// of the four orientations. The rows are indexed by the outward door
    /// direction and the columns by the original stair metadata.
    fn stair_meta(&self, original: usize) -> u16 {
        const META: [[u16; 4]; 4] = [[0, 1, 2, 3], [2, 3, 1, 0], [0, 1, 3, 2], [2, 3, 0, 1]];
        META[self.b.door_dir as usize][original]
    }

    fn stairs(&self, original: usize) -> u16 {
        OAK_STAIRS_EAST | self.stair_meta(original)
    }

    fn stone_stairs(&self, original: usize) -> u16 {
        COBBLESTONE_STAIRS_EAST | self.stair_meta(original)
    }

    #[inline]
    fn column(&self, x: i32, z: i32) -> Option<(usize, usize)> {
        let [wx, _, wz] = self.b.local_to_world(x, 0, z);
        (self.x0 <= wx && wx <= self.x1 && self.z0 <= wz && wz <= self.z1)
            .then_some(((wx & 15) as usize, (wz & 15) as usize))
    }

    #[inline]
    fn put(&mut self, x: i32, y: i32, z: i32, block: u16) {
        if let Some((i, j)) = self.column(x, z) {
            self.chunk
                .set_block(i, (self.b.floor_y + y) as usize, j, self.material(block));
        }
    }

    fn fill(&mut self, [x0, y0, z0]: [i32; 3], [x1, y1, z1]: [i32; 3], block: u16) {
        let block = self.material(block);
        for z in z0..=z1 {
            for x in x0..=x1 {
                if let Some((i, j)) = self.column(x, z) {
                    for y in (self.b.floor_y + y0)..=(self.b.floor_y + y1) {
                        self.chunk.set_block(i, y as usize, j, block);
                    }
                }
            }
        }
    }

    /// The two searches stop at the first air block above the roof and
    /// the first non-liquid, non-air block below the floor, respectively.
    fn ground(&mut self, [x0, z0]: [i32; 2], [x1, z1]: [i32; 2], height: i32, base: u16) {
        let base = self.material(base);
        for z in z0..=z1 {
            for x in x0..=x1 {
                let Some((i, j)) = self.column(x, z) else {
                    continue;
                };
                for y in (self.b.floor_y + height)..255 {
                    if self.chunk.get_block(i, y as usize, j) == AIR {
                        break;
                    }
                    self.chunk.set_block(i, y as usize, j, AIR);
                }
                for y in (2..self.b.floor_y).rev() {
                    if !matches!(self.chunk.get_block(i, y as usize, j) >> 4, 0 | 8..=11) {
                        break;
                    }
                    self.chunk.set_block(i, y as usize, j, base);
                }
            }
        }
    }

    fn step(&mut self, x: i32) {
        if let Some((i, j)) = self.column(x, -1) {
            let y = self.b.floor_y as usize;
            if self.chunk.get_block(i, y, j) == AIR && self.chunk.get_block(i, y - 1, j) != AIR {
                let step = self.stone_stairs(3);
                self.chunk.set_block(i, y, j, self.material(step));
            }
        }
    }

    /// A storage chunk boundary bisects a population box. The far side of
    /// such a boundary always has its known structure state at this point.
    /// A population boundary is inside our chunk, so read the actual terrain
    /// there if the next part of the building hasn't been placed yet.
    fn solid(&self, [x, y, z]: [i32; 3], expected: bool) -> bool {
        if x >> 4 != self.x0 >> 4 || z >> 4 != self.z0 >> 4 {
            return expected;
        }
        let block = self
            .chunk
            .get_block((x & 15) as usize, y as usize, (z & 15) as usize);
        crate::block_props(block).opaque
    }

    fn door(&mut self, x: i32, z: i32) {
        if self.column(x, z).is_none() {
            return;
        }
        // ItemDoor.placeDoor compares both columns beside the door. The
        // horizontal metadata for a north-facing piece is also 1 in 1.8.
        let dir = self.b.door_dir;
        let lower = [
            OAK_DOOR_LOWER_SOUTH,
            OAK_DOOR_LOWER_EAST,
            OAK_DOOR_LOWER_SOUTH,
            OAK_DOOR_LOWER_WEST,
        ][dir as usize];
        let right = if dir == 1 { 1 } else { -1 };
        let count = |dx| {
            (1..=2)
                .filter(|&y| self.solid(self.b.local_to_world(x + dx, y, z), true))
                .count()
        };
        let hinge = u16::from(count(right) > count(-right));
        self.put(x, 1, z, lower);
        self.put(x, 2, z, OAK_DOOR_UPPER | hinge);
    }

    fn torch(&mut self, x: i32, y: i32, z: i32, turns: u8) {
        if self.column(x, z).is_none() {
            return;
        }
        let dir = self.b.door_dir;
        let facing = (dir + turns) & 3;
        let (dx, dz) = [(0, 1), (-1, 0), (0, -1), (1, 0)][facing as usize];
        let [wx, wy, wz] = self.b.local_to_world(x, y, z);
        // House coordinates reflect, torch facings rotate. Two side torches
        // of the church can face away from their supports and drop at once.
        let wall = turns & 1 == 0 || dir < 2 || self.b.church_support;
        let supported = self.solid([wx + dx, wy, wz + dz], wall);
        self.put(
            x,
            y,
            z,
            if supported {
                torch_for_dir(facing)
            } else {
                AIR
            },
        );
    }

    fn table(&mut self, x: i32, z: i32) {
        self.put(x, 1, z, OAK_FENCE);
        self.put(x, 2, z, WOODEN_PRESSURE_PLATE);
    }

    fn wood_hut(&mut self) {
        self.fill([1, 1, 1], [3, 5, 4], AIR);
        self.fill([0, 0, 0], [3, 0, 4], COBBLESTONE);
        self.fill([1, 0, 1], [2, 0, 3], DIRT);
        let roof = if self.b.tall { 4 } else { 5 };
        self.fill([1, roof, 1], [2, roof, 3], OAK_LOG);
        for x in [0, 3] {
            for z in [0, 4] {
                self.fill([x, 1, z], [x, 3, z], OAK_LOG);
            }
            self.fill([x, 1, 1], [x, 3, 3], OAK_PLANKS);
            self.fill([x, 4, 1], [x, 4, 3], OAK_LOG);
            self.put(x, 2, 2, GLASS_PANE);
        }
        for z in [0, 4] {
            self.fill([1, 1, z], [2, 3, z], OAK_PLANKS);
            self.fill([1, 4, z], [2, 4, z], OAK_LOG);
        }
        if self.b.table != 0 {
            self.table(i32::from(self.b.table), 3);
        }
        self.door(1, 0);
        self.step(1);
        self.ground([0, 0], [3, 4], 6, COBBLESTONE);
    }

    fn house4_garden(&mut self) {
        self.fill([0, 0, 0], [4, 0, 4], COBBLESTONE);
        self.fill([0, 4, 0], [4, 4, 4], OAK_LOG);
        self.fill([1, 4, 1], [3, 4, 3], OAK_PLANKS);
        for x in [0, 4] {
            for z in [0, 4] {
                self.fill([x, 1, z], [x, 3, z], COBBLESTONE);
            }
            self.fill([x, 1, 1], [x, 3, 3], OAK_PLANKS);
            self.put(x, 2, 2, GLASS_PANE);
        }
        self.fill([1, 1, 4], [3, 3, 4], OAK_PLANKS);
        self.put(2, 2, 4, GLASS_PANE);
        // This entrance has no door. The two cells under the lintel are untouched.
        self.fill([1, 1, 0], [1, 3, 0], OAK_PLANKS);
        self.fill([3, 1, 0], [3, 3, 0], OAK_PLANKS);
        self.put(2, 3, 0, OAK_PLANKS);
        self.step(2);
        self.fill([1, 1, 1], [3, 3, 3], AIR);
        if self.b.has_terrace {
            for side in [0, 4] {
                self.fill([0, 5, side], [4, 5, side], OAK_FENCE);
                self.fill([side, 5, 1], [side, 5, 3], OAK_FENCE);
            }
            let ladder =
                [LADDER_SOUTH, LADDER_WEST, LADDER_NORTH, LADDER_EAST][self.b.door_dir as usize];
            self.fill([3, 1, 3], [3, 4, 3], ladder);
        }
        self.torch(2, 3, 1, 0);
        self.ground([0, 0], [4, 4], 6, COBBLESTONE);
    }

    fn field(&mut self, seed: i64) {
        let pairs = if self.b.kind == Kind::Field1 { 4 } else { 2 };
        let end = pairs * 3;
        self.fill([0, 1, 0], [end, 4, 8], AIR);
        for z in [0, 8] {
            self.fill([0, 0, z], [end, 0, z], OAK_LOG);
        }
        for x in 0..=end {
            let soil = match x % 6 {
                0 => OAK_LOG,
                3 => WATER,
                _ => 60 << 4, // BlockFarmland.getDefaultState() starts with moisture 0.
            };
            self.fill([x, 0, 1], [x, 0, 7], soil);
        }
        let mut rng = WorldGenRng::new(seed);
        for z in 1..=7 {
            for pair in 0..pairs {
                let crop = self.b.crops[pair as usize] << 4;
                for x in [pair * 3 + 1, pair * 3 + 2] {
                    // Draw even when put() clips this crop out of the box.
                    let age = 2 + rng.next_int(6) as u16;
                    self.put(x, 1, z, crop | age);
                }
            }
        }
        self.ground([0, 0], [end, 8], 4, DIRT);
    }

    fn church(&mut self) {
        self.fill([1, 1, 1], [3, 3, 7], AIR);
        self.fill([1, 5, 1], [3, 9, 3], AIR);
        self.fill([1, 0, 0], [3, 0, 8], COBBLESTONE);
        self.fill([1, 1, 0], [3, 10, 0], COBBLESTONE);
        for x in [0, 4] {
            self.fill([x, 1, 1], [x, 10, 3], COBBLESTONE);
            self.fill([x, 0, 4], [x, 4, 7], COBBLESTONE);
            self.put(x, 11, 2, COBBLESTONE);
            self.put(2, 11, x, COBBLESTONE);
            self.fill([x, 2, 2], [x, 3, 2], GLASS_PANE);
            self.fill([x, 6, 2], [x, 7, 2], GLASS_PANE);
            self.put(x, 3, 6, GLASS_PANE);
        }
        self.fill([1, 1, 8], [3, 4, 8], COBBLESTONE);
        self.fill([1, 5, 4], [3, 10, 4], COBBLESTONE);
        self.fill([1, 5, 5], [3, 5, 7], COBBLESTONE);
        for y in [4, 9] {
            self.fill([0, y, 0], [4, y, 4], COBBLESTONE);
        }
        for z in [0, 4] {
            self.fill([2, 6, z], [2, 7, z], GLASS_PANE);
        }
        self.put(2, 3, 8, GLASS_PANE);
        let center = self.stone_stairs(3);
        self.fill([1, 1, 7], [3, 1, 7], COBBLESTONE);
        for x in [1, 3] {
            self.put(x, 1, 6, COBBLESTONE);
            self.put(x, 1, 5, center);
        }
        self.put(2, 1, 6, center);
        self.put(1, 2, 7, self.stone_stairs(1));
        self.put(3, 2, 7, self.stone_stairs(0));
        self.torch(2, 4, 7, 2);
        self.torch(1, 4, 6, 1);
        self.torch(3, 4, 6, 3);
        self.torch(2, 4, 5, 0);
        let ladder = if self.b.door_dir & 1 == 0 {
            LADDER_WEST
        } else {
            LADDER_NORTH
        };
        self.fill([3, 1, 3], [3, 9, 3], ladder);
        self.door(2, 0);
        self.step(2);
        self.ground([0, 0], [4, 8], 12, COBBLESTONE);
    }

    /// The hall, library and L-shaped house share a pitched roof. House3
    /// leaves an opening where the second gable joins the rear slope.
    fn gable(&mut self, height: i32) {
        let front = self.stairs(3);
        let back = self.stairs(2);
        for slope in -1..=2 {
            let y = height + slope;
            self.fill([0, y, slope], [8, y, slope], front);
            for x in 0..=8 {
                if self.b.kind != Kind::LHouse
                    || ((slope > -1 || x <= 1) && (slope > 0 || x <= 3) && (slope > 1 || x != 5))
                {
                    self.put(x, y, 5 - slope, back);
                }
            }
        }
    }

    fn house1(&mut self) {
        self.fill([1, 1, 1], [7, 5, 4], AIR);
        self.fill([0, 0, 0], [8, 0, 5], COBBLESTONE);
        for i in 0..=2 {
            self.fill([0, 5 + i, i], [8, 5 + i, 5 - i], COBBLESTONE);
        }
        self.gable(6);
        for x in [0, 8] {
            self.fill([x, 1, 0], [x, 1, 5], COBBLESTONE);
            for z in [0, 5] {
                self.fill([x, 2, z], [x, 4, z], COBBLESTONE);
            }
            self.fill([x, 2, 1], [x, 4, 4], OAK_PLANKS);
            self.fill([x, 2, 2], [x, 3, 3], GLASS_PANE);
        }
        for z in [0, 5] {
            self.fill([1, 1, z], [7, 1, z], COBBLESTONE);
            self.fill([1, 2, z], [7, 4, z], OAK_PLANKS);
        }
        self.fill([4, 2, 0], [6, 3, 0], GLASS_PANE);
        for x in [2, 5] {
            self.fill([x, 2, 5], [x + 1, 2, 5], GLASS_PANE);
        }
        for z in [1, 4] {
            self.fill([1, 4, z], [7, 4, z], OAK_PLANKS);
        }
        self.fill([1, 3, 4], [7, 3, 4], BOOKSHELF);
        self.put(7, 1, 4, OAK_PLANKS);
        self.put(7, 1, 3, self.stairs(0));
        self.fill([3, 1, 4], [6, 1, 4], self.stairs(3));
        self.table(6, 3);
        self.table(4, 3);
        self.put(7, 1, 1, CRAFTING_TABLE);
        self.door(1, 0);
        self.step(1);
        self.ground([0, 0], [8, 5], 9, COBBLESTONE);
    }

    /// Common front room and gable of Hall and House3.
    fn front_room(&mut self) {
        let l_house = self.b.kind == Kind::LHouse;
        self.fill([1, 1, 1], [7, 4, 4], AIR);
        self.fill([2, 1, 6], [8, 4, 10], AIR);
        if l_house {
            self.fill([2, 0, 5], [8, 0, 10], OAK_PLANKS);
            self.fill([2, 0, 6], [2, 3, 10], COBBLESTONE);
            self.fill([3, 0, 10], [7, 3, 10], COBBLESTONE);
        } else {
            self.fill([2, 0, 6], [8, 0, 10], DIRT);
            self.put(6, 0, 6, COBBLESTONE);
            for x in [2, 8] {
                self.fill([x, 1, 6], [x, 1, 10], OAK_FENCE);
            }
            self.fill([3, 1, 10], [7, 1, 10], OAK_FENCE);
        }
        self.fill([1, 0, 1], [7, 0, 4], OAK_PLANKS);
        self.fill([0, 0, 0], [0, 3, 5], COBBLESTONE);
        self.fill([8, 0, 0], [8, 3, if l_house { 10 } else { 5 }], COBBLESTONE);
        for z in [0, 5] {
            let end = if l_house && z == 5 { 2 } else { 7 };
            self.fill([1, 0, z], [end, 1, z], COBBLESTONE);
            self.fill([1, 2, z], [end, 3, z], OAK_PLANKS);
        }
        self.fill([0, 4, 1], [8, 4, 1], OAK_PLANKS);
        self.fill([0, 4, 4], [if l_house { 3 } else { 8 }, 4, 4], OAK_PLANKS);
        self.fill([0, 5, 2], [8, 5, 3], OAK_PLANKS);
        for x in [0, 8] {
            self.fill([x, 4, 2], [x, 4, 3], OAK_PLANKS);
            self.put(x, 2, 1, OAK_LOG);
            self.put(x, 2, 4, OAK_LOG);
            self.fill([x, 2, 2], [x, 2, 3], GLASS_PANE);
        }
        self.put(8, 4, 4, OAK_PLANKS);
        self.put(5, 2, 0, GLASS_PANE);
        self.gable(4);
    }

    fn corner_seat(&mut self, z: i32) {
        self.table(2, z);
        self.put(1, 1, z + 1, OAK_PLANKS);
        self.put(2, 1, z + 1, self.stairs(3));
        self.put(1, 1, z, self.stairs(1));
    }

    fn hall(&mut self) {
        self.front_room();
        self.fill([2, 2, 5], [3, 2, 5], GLASS_PANE);
        self.corner_seat(3);
        self.fill([5, 0, 1], [7, 0, 3], DOUBLE_STONE_SLAB);
        self.fill([6, 1, 1], [6, 1, 2], DOUBLE_STONE_SLAB);
        self.torch(2, 3, 1, 0);
        self.door(2, 0);
        self.step(2);
        self.torch(6, 3, 4, 2);
        self.door(6, 5);
        // The yard and the rear wall have no foundation.
        self.ground([0, 0], [8, 4], 7, COBBLESTONE);
    }

    fn house3(&mut self) {
        self.front_room();
        self.fill([3, 4, 5], [3, 4, 10], OAK_PLANKS);
        self.fill([7, 4, 2], [7, 4, 10], OAK_PLANKS);
        for x in [4, 6] {
            self.fill([x, 5, 4], [x, 5, 10], OAK_PLANKS);
        }
        self.fill([5, 6, 3], [5, 6, 10], OAK_PLANKS);
        for x in 1..=4 {
            self.put(x, 2 + x, 7 - x, OAK_PLANKS);
            self.fill([x, 2 + x, 8 - x], [x, 2 + x, 10], self.stairs(0));
        }
        self.put(6, 6, 3, OAK_PLANKS);
        self.put(7, 5, 4, OAK_PLANKS);
        self.put(6, 6, 4, self.stairs(1));
        for x in 6..=8 {
            self.fill([x, 12 - x, 5], [x, 12 - x, 10], self.stairs(1));
        }
        self.put(8, 2, 5, OAK_PLANKS);
        for x in [2, 8] {
            self.put(x, 2, 6, OAK_LOG);
            self.fill([x, 2, 7], [x, 2, 8], GLASS_PANE);
            self.put(x, 2, 9, OAK_LOG);
        }
        for x in [4, 6] {
            self.put(x, 2, 0, OAK_LOG);
            self.put(x, 4, 10, OAK_LOG);
        }
        self.put(5, 4, 10, GLASS_PANE);
        self.put(5, 5, 10, OAK_PLANKS);
        self.torch(2, 3, 1, 0);
        self.door(2, 0);
        self.fill([1, 0, -1], [3, 2, -1], AIR);
        self.step(2);
        self.ground([0, 0], [8, 4], 7, COBBLESTONE);
        self.ground([2, 5], [8, 10], 7, COBBLESTONE);
    }

    fn house2(&mut self) {
        self.fill([0, 1, 0], [9, 4, 6], AIR);
        self.fill([0, 0, 0], [9, 0, 6], COBBLESTONE);
        self.fill([0, 4, 0], [9, 4, 6], COBBLESTONE);
        self.fill([0, 5, 0], [9, 5, 6], STONE_SLAB);
        self.fill([1, 5, 1], [8, 5, 5], AIR);
        self.fill([1, 1, 0], [2, 3, 0], OAK_PLANKS);
        for (x, z) in [(0, 0), (3, 0), (0, 6)] {
            self.fill([x, 1, z], [x, 4, z], OAK_LOG);
        }
        self.put(3, 3, 1, OAK_PLANKS);
        self.fill([3, 1, 2], [3, 3, 2], OAK_PLANKS);
        self.fill([4, 1, 3], [5, 3, 3], OAK_PLANKS);
        self.fill([0, 1, 1], [0, 3, 5], OAK_PLANKS);
        self.fill([1, 1, 6], [5, 3, 6], OAK_PLANKS);
        for x in [5, 9] {
            self.fill([x, 1, 0], [x, 3, 0], OAK_FENCE);
        }
        self.fill([6, 1, 4], [9, 4, 6], COBBLESTONE);
        self.fill([7, 1, 5], [8, 1, 5], FLOWING_LAVA);
        self.fill([9, 2, 4], [9, 2, 5], IRON_BARS);
        self.fill([7, 2, 4], [8, 2, 5], AIR);
        self.put(6, 1, 3, COBBLESTONE);
        // BlockFurnace starts facing north, and onBlockAdded turns it
        // south only when a wall blocks the front and leaves the back open.
        let dir = self.b.door_dir;
        if self.column(6, 3).is_some() {
            for y in [2, 3] {
                let [wx, wy, wz] = self.b.local_to_world(6, y, 3);
                let flip = self.solid([wx, wy, wz - 1], dir != 2)
                    && !self.solid([wx, wy, wz + 1], dir == 2);
                self.put(6, y, 3, if flip { FURNACE_SOUTH } else { FURNACE_NORTH });
            }
        }
        self.put(8, 1, 1, DOUBLE_STONE_SLAB);
        for i in [2, 4] {
            self.put(0, 2, i, GLASS_PANE);
            self.put(i, 2, 6, GLASS_PANE);
        }
        self.corner_seat(4);
        if self.column(5, 5).is_some() {
            // BlockChest.correctFacing first checks for a single adjacent
            // wall, then starts with north and tries its other facings.
            let [x, y, z] = self.b.local_to_world(5, 1, 5);
            let walls = [
                self.solid([x, y, z - 1], dir == 0),
                self.solid([x, y, z + 1], dir != 0),
                self.solid([x - 1, y, z], dir == 3),
                self.solid([x + 1, y, z], dir != 3),
            ];
            let state = match walls {
                [true, false, false, false] => CHEST_SOUTH,
                [false, true, false, false] => CHEST_NORTH,
                [false, false, true, false] => CHEST_EAST,
                [false, false, false, true] => CHEST_WEST,
                [false, ..] => CHEST_NORTH,
                [_, false, ..] => CHEST_SOUTH,
                [_, _, false, _] => CHEST_WEST,
                _ => CHEST_EAST,
            };
            self.put(5, 1, 5, state);
        }
        for x in 6..=8 {
            self.step(x);
        }
        self.ground([0, 0], [9, 6], 6, COBBLESTONE);
    }
}
