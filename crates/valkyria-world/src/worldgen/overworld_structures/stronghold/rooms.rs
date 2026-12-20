//! Local coordinates of the 1.8.9 stronghold templates. Population traverses
//! the original insertion order, including short corridors touching old walls.
use super::super::StructureInventory;
use super::super::geometry::{intersects, world_box};
use super::super::{
    ChunkColumn, OverworldGenerator,
    gen_blocks::*,
    placement::{Placement, roll_book},
};
use super::{Box3, Door, StrongholdLayout, StrongholdPiece, StrongholdPieceKind::*};
use crate::loot_tables::LootTableKind;

impl OverworldGenerator {
    #[cfg(test)]
    pub(in crate::worldgen) fn generate_strongholds(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
    ) -> bool {
        let mut rngs = super::MapSeed::new(self.seed).windows(cx, cz);
        self.generate_strongholds_with_rng(cx, cz, chunk, &mut rngs, &mut Vec::new())
    }

    pub(in crate::worldgen) fn draw_stronghold_window(
        &self,
        px: i32,
        pz: i32,
        columns: &mut [ChunkColumn; 4],
        rng: &mut super::WorldGenRng,
        inventories: &mut Vec<StructureInventory>,
        first: Option<(i32, i32)>,
    ) {
        let area = Box3::new(px * 16 + 8, 1, pz * 16 + 8, px * 16 + 23, 255, pz * 16 + 23);
        for (index, &(x, z)) in self.strongholds.iter().enumerate() {
            if ((x >> 4) - px).abs() > 9 || ((z >> 4) - pz).abs() > 9 {
                continue;
            }
            let layout = self.build_stronghold_layout(index);
            if intersects(layout.bounds, area) {
                inventories.extend(Placement::render_window(
                    px,
                    pz,
                    columns,
                    rng,
                    first,
                    &mut |x, z| self.before_population(x, z).copy_without_light(),
                    |p| layout.draw(p),
                ));
            }
        }
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn generate_strongholds_with_rng(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
        rngs: &mut [super::WorldGenRng; 4],
        containers: &mut Vec<StructureInventory>,
    ) -> bool {
        let mut generated = false;
        // A room in the far half of the same population window consumes
        // draws even when it does not touch the stored column itself.
        let area = Box3::new(cx * 16 - 8, 1, cz * 16 - 8, cx * 16 + 23, 255, cz * 16 + 23);
        for (index, &(x, z)) in self.strongholds.iter().enumerate() {
            if ((x >> 4) - cx).abs() > 9 || ((z >> 4) - cz).abs() > 9 {
                continue;
            }
            let layout = self.build_stronghold_layout(index);
            if !intersects(layout.bounds, area) {
                continue;
            }
            generated |= layout.bounds.overlaps_chunk(cx, cz);
            containers.extend(Placement::render(
                rngs,
                chunk,
                layout.bounds,
                &mut |nx, nz| self.generate_raw_chunk(nx, nz),
                |p| {
                    layout.draw(p);
                },
            ));
        }
        generated
    }
}

const PORTAL_LAVA: [[i32; 6]; 3] = [[1, 1, 1, 1, 1, 3], [9, 1, 1, 9, 1, 3], [4, 1, 9, 6, 1, 11]];

impl StrongholdLayout {
    pub(in crate::worldgen::overworld_structures) fn draw(&self, p: &mut Placement<'_>) {
        // A fallback corridor can pierce the portal wall. Its liquid check
        // must see the pools even in an earlier, separately rendered region.
        let mut pools = None;
        for &piece in &self.pieces {
            if p.begin(piece.bounds, piece.dir) {
                let prior = if piece.kind == ShortCorridor {
                    pools.as_ref().map_or(&[][..], |a: &[Box3; 3]| &a[..])
                } else {
                    &[]
                };
                p.stronghold_room(piece, prior);
            }
            if piece.kind == EndPortalRoom {
                pools = Some(PORTAL_LAVA.map(|b| world_box(piece.bounds, piece.dir, b)));
            }
        }
    }
}

impl Placement<'_> {
    fn masonry(&mut self, [x0, y0, z0, x1, y1, z1]: [i32; 6], skip_air: bool) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if skip_air && self.get(x, y, z) == AIR {
                        continue;
                    }
                    let state = if y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1 {
                        AIR
                    } else {
                        OverworldGenerator::stronghold_brick(&mut self.rng)
                    };
                    self.set(x, y, z, state);
                }
            }
        }
    }

    fn stronghold_door(&mut self, door: Door, x: i32, y: i32) {
        let frame = match door {
            Door::Opening => AIR,
            Door::Grates => IRON_BARS,
            _ => STONEBRICK,
        };
        self.fill([x, y, 0, x + 2, y + 2, 0], frame);
        let (bottom, top) = match door {
            Door::Opening | Door::Grates => (AIR, AIR),
            Door::Wood => (OAK_DOOR_LOWER_NORTH, OAK_DOOR_UPPER),
            Door::Iron => {
                let (front, back) = [(4, 3), (1, 2), (3, 4), (2, 1)][self.dir as usize];
                self.set(x + 2, y + 1, 1, (77 << 4) | front);
                self.set(x + 2, y + 1, -1, (77 << 4) | back);
                (IRON_DOOR_LOWER_NORTH, IRON_DOOR_UPPER)
            }
        };
        self.set(x + 1, y, 0, bottom);
        self.set(x + 1, y + 1, 0, top);
    }

    fn stronghold_chest(&mut self, x: i32, y: i32, z: i32, kind: LootTableKind) {
        if kind == LootTableKind::StrongholdCorridor && !self.contains(x, y, z) {
            return;
        }
        let book_seed = (self.rng.raw_state() ^ 0x5deece66d) as i64;
        roll_book(&mut self.rng);
        let rolls = if kind == LootTableKind::StrongholdCorridor {
            2 + self.rng.next_int(2)
        } else {
            1 + self.rng.next_int(4)
        };
        if self.chest(x, y, z) {
            self.record_inventory(self.world(x, y, z), kind, rolls, book_seed);
        }
    }

    fn stronghold_room(&mut self, piece: StrongholdPiece, prior_fluids: &[Box3]) {
        let b = piece.bounds;
        let (width, len) = if self.dir & 1 == 0 {
            (b.x1 - b.x0, b.z1 - b.z0)
        } else {
            (b.z1 - b.z0, b.x1 - b.x0)
        };
        if piece.kind == EndPortalRoom {
            self.portal_room();
            return;
        }
        if self.liquid_with_prior(prior_fluids) {
            return;
        }
        if piece.kind == ShortCorridor {
            self.fill([0, 0, 0, 4, 4, len], STONEBRICK);
            self.fill([1, 1, 0, 3, 3, len], AIR);
            return;
        }
        self.masonry([0, 0, 0, width, b.y1 - b.y0, len], true);
        let (door_x, door_y) = match piece.kind {
            Start | SpiralStairs | StairsDown => (1, 7),
            Crossing => (4, 3),
            Library | RoomCrossing => (4, 1),
            _ => (1, 1),
        };
        self.stronghold_door(piece.door, door_x, door_y);
        match piece.kind {
            Start | SpiralStairs => {
                self.fill([1, 1, 4, 3, 3, 4], AIR);
                for (x, y, z) in [
                    (2, 6, 1),
                    (1, 5, 1),
                    (1, 5, 2),
                    (1, 4, 3),
                    (2, 4, 3),
                    (3, 3, 3),
                    (3, 3, 2),
                    (3, 2, 1),
                    (2, 2, 1),
                    (1, 1, 1),
                    (1, 1, 2),
                ] {
                    self.set(x, y, z, STONEBRICK);
                }
                for (x, y, z) in [
                    (1, 6, 1),
                    (1, 5, 3),
                    (3, 4, 3),
                    (3, 3, 1),
                    (1, 2, 1),
                    (1, 1, 3),
                ] {
                    self.set(x, y, z, STONE_SLAB);
                }
            }
            StairsDown => {
                self.fill([1, 1, 7, 3, 3, 7], AIR);
                let stair = COBBLESTONE_STAIRS_EAST | self.stairs(2);
                for i in 0..6 {
                    self.fill([1, 6 - i, 1 + i, 3, 6 - i, 1 + i], stair);
                    if i < 5 {
                        self.fill([1, 5 - i, 1 + i, 3, 5 - i, 1 + i], STONEBRICK);
                    }
                }
            }
            LeftTurn => {
                let x = if self.dir >= 2 { 4 } else { 0 };
                self.fill([x, 1, 1, x, 3, 3], AIR);
            }
            StraightCorridor => {
                self.fill([1, 1, 6, 3, 3, 6], AIR);
                for (x, z) in [(1, 1), (3, 1), (1, 5), (3, 5)] {
                    if self.rng.next_f32() < 0.1 {
                        self.set(x, 2, z, TORCH_UP);
                    }
                }
                if piece.variant & 1 != 0 {
                    self.fill([0, 1, 2, 0, 3, 4], AIR);
                }
                if piece.variant & 2 != 0 {
                    self.fill([4, 1, 2, 4, 3, 4], AIR);
                }
            }
            ChestCorridor => {
                self.fill([1, 1, 6, 3, 3, 6], AIR);
                self.fill([3, 1, 2, 3, 1, 4], STONEBRICK);
                for (y, z) in [(1, 1), (1, 5), (2, 2), (2, 4)] {
                    self.set(3, y, z, STONE_BRICK_SLAB);
                }
                self.fill([2, 1, 2, 2, 1, 4], STONE_BRICK_SLAB);
                self.stronghold_chest(3, 2, 3, LootTableKind::StrongholdCorridor);
            }
            Prison => {
                self.fill([1, 1, 10, 3, 3, 10], AIR);
                for z in [1, 3, 7, 9] {
                    self.masonry([4, 1, z, 4, 3, z], false);
                }
                self.fill([4, 1, 4, 4, 3, 6], IRON_BARS);
                self.fill([5, 1, 5, 7, 3, 5], IRON_BARS);
                let door = [3, 2, 3, 0][self.dir as usize];
                for z in [2, 8] {
                    self.set(4, 3, z, IRON_BARS);
                    self.set(4, 1, z, IRON_DOOR_LOWER_EAST | door);
                    self.set(4, 2, z, IRON_DOOR_UPPER | door);
                }
            }
            Crossing => self.five_way(piece.variant),
            RoomCrossing => self.square_room(piece.variant),
            Library => self.library(piece.tall()),
            EndPortalRoom | ShortCorridor => unreachable!(),
        }
    }

    fn five_way(&mut self, variant: u8) {
        for (mask, x, y, z) in [(1, 0, 3, 1), (4, 9, 3, 1), (2, 0, 5, 7), (8, 9, 5, 7)] {
            if variant & mask != 0 {
                self.fill([x, y, z, x, y + 2, z + 2], AIR);
            }
        }
        self.fill([5, 1, 10, 7, 3, 10], AIR);
        for b in [
            [1, 2, 1, 8, 2, 6],
            [4, 1, 5, 4, 4, 9],
            [8, 1, 5, 8, 4, 9],
            [1, 4, 7, 3, 4, 9],
            [1, 3, 5, 3, 3, 6],
            [5, 1, 7, 7, 1, 8],
        ] {
            self.masonry(b, false);
        }
        for b in [
            [1, 3, 4, 3, 3, 4],
            [1, 4, 6, 3, 4, 6],
            [5, 1, 9, 7, 1, 9],
            [5, 2, 7, 7, 2, 7],
            [4, 5, 7, 4, 5, 9],
            [8, 5, 7, 8, 5, 9],
        ] {
            self.fill(b, STONE_SLAB);
        }
        self.fill([5, 5, 7, 7, 5, 9], DOUBLE_STONE_SLAB);
        self.set(6, 5, 6, TORCH_UP);
    }

    fn square_room(&mut self, variant: u8) {
        self.fill([4, 1, 10, 6, 3, 10], AIR);
        for x in [0, 10] {
            self.fill([x, 1, 4, x, 3, 6], AIR);
        }
        let around = [(4, 5), (6, 5), (5, 4), (5, 6)];
        match variant {
            0 => {
                self.fill([4, 1, 4, 6, 1, 6], STONE_SLAB);
                self.fill([5, 1, 5, 5, 3, 5], STONEBRICK);
                for (x, z) in around {
                    self.set(x, 3, z, TORCH_UP);
                }
            }
            1 => {
                for i in [3, 7] {
                    self.fill([i, 1, 3, i, 1, 7], STONEBRICK);
                    self.fill([3, 1, i, 7, 1, i], STONEBRICK);
                }
                self.fill([5, 1, 5, 5, 3, 5], STONEBRICK);
                self.set(5, 4, 5, FLOWING_WATER);
            }
            2 => {
                self.fill([1, 3, 1, 9, 3, 9], COBBLESTONE);
                self.fill([2, 3, 2, 8, 3, 8], OAK_PLANKS);
                self.fill([4, 3, 4, 6, 3, 6], COBBLESTONE);
                for (x, z) in around {
                    self.set(x, 1, z, COBBLESTONE);
                }
                for x in [4, 6] {
                    for z in [4, 6] {
                        self.fill([x, 1, z, x, 3, z], COBBLESTONE);
                    }
                }
                self.set(5, 3, 5, TORCH_UP);
                self.fill([9, 1, 3, 9, 3, 3], (65 << 4) | self.facing(4));
                self.stronghold_chest(3, 4, 8, LootTableKind::StrongholdCrossing);
            }
            _ => {}
        }
    }

    fn library(&mut self, tall: bool) {
        self.chance_fill([2, 1, 1, 11, 4, 13], 0.07, COBWEB);
        for z in 1..=13 {
            let post = (z - 1) % 4 == 0;
            let block = if post { OAK_PLANKS } else { BOOKSHELF };
            for x in [1, 12] {
                self.fill([x, 1, z, x, 4, z], block);
                if tall {
                    self.fill([x, 6, z, x, 9, z], block);
                }
            }
            if post {
                self.set(2, 3, z, TORCH_UP);
                self.set(11, 3, z, TORCH_UP);
            }
        }
        for z in (3..12).step_by(2) {
            for x in [3, 6, 9] {
                self.fill([x, 1, z, x + 1, 3, z], BOOKSHELF);
            }
        }
        if tall {
            for b in [
                [1, 5, 1, 3, 5, 13],
                [10, 5, 1, 12, 5, 13],
                [4, 5, 1, 9, 5, 2],
                [4, 5, 12, 9, 5, 13],
            ] {
                self.fill(b, OAK_PLANKS);
            }
            for b in [
                [3, 6, 2, 3, 6, 12],
                [10, 6, 2, 10, 6, 10],
                [4, 6, 2, 9, 6, 2],
                [4, 6, 12, 8, 6, 12],
            ] {
                self.fill(b, OAK_FENCE);
            }
            for (x, z) in [(9, 11), (8, 11), (9, 10)] {
                self.set(x, 5, z, OAK_PLANKS);
                self.set(x, 6, z, OAK_FENCE);
            }
            self.fill([10, 1, 13, 10, 7, 13], (65 << 4) | self.facing(3));
            self.fill([6, 7, 7, 7, 9, 7], OAK_FENCE);
            for (x, z) in [(5, 7), (8, 7), (6, 6), (6, 8), (7, 6), (7, 8)] {
                self.set(x, 7, z, OAK_FENCE);
                self.set(x, 8, z, TORCH_UP);
            }
        }
        self.stronghold_chest(3, 3, 5, LootTableKind::StrongholdLibrary);
        if tall {
            self.set(12, 9, 1, AIR);
            self.stronghold_chest(12, 8, 1, LootTableKind::StrongholdLibrary);
        }
    }

    fn portal_room(&mut self) {
        // Unlike the other rooms, this one ignores both liquids and air.
        self.masonry([0, 0, 0, 10, 7, 15], false);
        self.stronghold_door(Door::Grates, 4, 1);
        for b in [
            [1, 6, 1, 1, 6, 14],
            [9, 6, 1, 9, 6, 14],
            [2, 6, 1, 8, 6, 2],
            [2, 6, 14, 8, 6, 14],
            [1, 1, 1, 2, 1, 4],
            [8, 1, 1, 9, 1, 4],
            [3, 1, 8, 7, 1, 12],
        ] {
            self.masonry(b, false);
        }
        for pool in PORTAL_LAVA {
            self.fill(pool, FLOWING_LAVA);
        }
        for z in (3..14).step_by(2) {
            for x in [0, 10] {
                self.fill([x, 3, z, x, 4, z], IRON_BARS);
            }
        }
        for x in (2..9).step_by(2) {
            self.fill([x, 3, 15, x, 4, 15], IRON_BARS);
        }
        for y in 1..=3 {
            self.masonry([4, y, y + 4, 6, y, 7], false);
            self.fill(
                [4, y, y + 3, 6, y, y + 3],
                STONE_BRICK_STAIRS_EAST | self.stairs(3),
            );
        }
        let forward = [2, 3, 0, 1][self.dir as usize];
        let right = if self.dir & 1 == 0 { 3 } else { 0 };
        for (x, z, dx, dz, meta) in [
            (4, 8, 1, 0, forward),
            (4, 12, 1, 0, forward ^ 2),
            (3, 9, 0, 1, right),
            (7, 9, 0, 1, right ^ 2),
        ] {
            for i in 0..3 {
                let eye = if self.rng.next_f32() > 0.9 { 4 } else { 0 };
                self.set(x + dx * i, 3, z + dz * i, END_PORTAL_FRAME | meta | eye);
            }
        }
        self.set(5, 3, 6, MOB_SPAWNER);
    }
}
