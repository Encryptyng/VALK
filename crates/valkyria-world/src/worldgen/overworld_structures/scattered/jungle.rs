use super::*;

impl Placement<'_> {
    /// JunglePyramid.Stones consumes one float for *every* block, including
    /// the filled core and positions outside this population region.
    fn jungle_stones(&mut self, [x0, y0, z0, x1, y1, z1]: [i32; 6]) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let block = if self.rng.next_f32() < 0.4 {
                        COBBLESTONE
                    } else {
                        MOSSY_COBBLESTONE
                    };
                    self.set(x, y, z, block);
                }
            }
        }
    }

    fn dispenser(&mut self, x: i32, z: i32, meta: usize) {
        if self.contains(x, -2, z) && self.get(x, -2, z) >> 4 != 23 {
            self.set(x, -2, z, (23 << 4) | self.facing(meta));
            self.record_inventory(
                self.world(x, -2, z),
                LootTableKind::JungleTempleDispenser,
                2,
                0,
            );
        }
    }

    pub(super) fn jungle_pyramid(&mut self) {
        let stairs = [0, 1, 2, 3].map(|m| COBBLESTONE_STAIRS_EAST | self.stairs(m));
        for b in [
            [0, -4, 0, 11, 0, 14],
            [2, 1, 2, 9, 2, 2],
            [2, 1, 12, 9, 2, 12],
            [2, 1, 3, 2, 2, 11],
            [9, 1, 3, 9, 2, 11],
            [1, 3, 1, 10, 6, 1],
            [1, 3, 13, 10, 6, 13],
            [1, 3, 2, 1, 6, 12],
            [10, 3, 2, 10, 6, 12],
            [2, 3, 2, 9, 3, 12],
            [2, 6, 2, 9, 6, 12],
            [3, 7, 3, 8, 7, 11],
            [4, 8, 4, 7, 8, 10],
        ] {
            self.jungle_stones(b);
        }
        for b in [
            [3, 1, 3, 8, 2, 11],
            [4, 3, 6, 7, 3, 9],
            [2, 4, 2, 9, 5, 12],
            [4, 6, 5, 7, 6, 9],
            [5, 7, 6, 6, 7, 8],
            [5, 1, 2, 6, 2, 2],
            [5, 2, 12, 6, 2, 12],
            [5, 5, 1, 6, 5, 1],
            [5, 5, 13, 6, 5, 13],
        ] {
            self.fill(b, AIR);
        }
        for x in [1, 10] {
            for z in [5, 9] {
                self.set(x, 5, z, AIR);
            }
        }
        for z in [0, 14] {
            for x in [2, 4, 7, 9] {
                self.jungle_stones([x, 4, z, x, 5, z]);
            }
        }
        self.jungle_stones([5, 6, 0, 6, 6, 0]);
        for x in [0, 11] {
            for z in (2..=12).step_by(2) {
                self.jungle_stones([x, 4, z, x, 5, z]);
            }
            for z in [5, 9] {
                self.jungle_stones([x, 6, z, x, 6, z]);
            }
        }
        for z in [2, 12] {
            for x in [2, 9] {
                self.jungle_stones([x, 7, z, x, 9, z]);
            }
        }
        for z in [4, 10] {
            for x in [4, 7] {
                self.jungle_stones([x, 9, z, x, 9, z]);
            }
        }
        self.jungle_stones([5, 9, 7, 6, 9, 7]);
        self.fill([5, 9, 6, 6, 9, 6], stairs[3]);
        self.fill([5, 9, 8, 6, 9, 8], stairs[2]);
        self.fill([4, 0, 0, 7, 0, 0], stairs[3]);
        for x in [4, 7] {
            for y in 1..=3 {
                self.set(x, y, 7 + y, stairs[3]);
            }
            self.jungle_stones([x, 1, 9, x, 1, 9]);
        }
        self.jungle_stones([4, 1, 10, 7, 2, 10]);
        self.jungle_stones([5, 4, 5, 6, 4, 5]);
        self.set(4, 4, 5, stairs[0]);
        self.set(7, 4, 5, stairs[1]);
        for dy in 0..4 {
            self.fill([5, -dy, 6 + dy, 6, -dy, 6 + dy], stairs[2]);
            self.fill([5, -dy, 7 + dy, 6, -dy, 9 + dy], AIR);
        }
        for b in [
            [1, -3, 12, 10, -1, 13],
            [1, -3, 1, 3, -1, 13],
            [1, -3, 1, 9, -1, 5],
        ] {
            self.fill(b, AIR);
        }
        for z in (1..=13).step_by(2) {
            self.jungle_stones([1, -3, z, 1, -2, z]);
        }
        for z in (2..=12).step_by(2) {
            self.jungle_stones([1, -1, z, 3, -1, z]);
        }
        for b in [
            [2, -2, 1, 5, -2, 1],
            [7, -2, 1, 9, -2, 1],
            [6, -3, 1, 6, -3, 1],
            [6, -1, 1, 6, -1, 1],
        ] {
            self.jungle_stones(b);
        }

        // Both tripwires are attached. The second runs north-south for three blocks.
        let hooks = [0, 1, 2, 3].map(|m| TRIPWIRE_HOOK_SOUTH | 4 | self.horizontal(m));
        self.set(1, -3, 8, hooks[3]);
        self.set(4, -3, 8, hooks[1]);
        self.fill([2, -3, 8, 3, -3, 8], TRIPWIRE | 4);
        self.fill([5, -3, 1, 5, -3, 7], REDSTONE_WIRE);
        self.set(4, -3, 1, REDSTONE_WIRE);
        self.set(3, -3, 1, MOSSY_COBBLESTONE);
        self.dispenser(3, 1, 2);
        self.set(3, -2, 2, VINE_SOUTH | 15);
        self.set(7, -3, 1, hooks[2]);
        self.set(7, -3, 5, hooks[0]);
        self.fill([7, -3, 2, 7, -3, 4], TRIPWIRE | 4);
        self.fill([8, -3, 6, 9, -3, 6], REDSTONE_WIRE);
        self.set(9, -3, 5, REDSTONE_WIRE);
        self.set(9, -3, 4, MOSSY_COBBLESTONE);
        self.set(9, -2, 4, REDSTONE_WIRE);
        self.dispenser(9, 3, 4);
        self.fill([8, -2, 3, 8, -1, 3], VINE_SOUTH | 15);
        self.temple_chest(8, -3, 3, LootTableKind::JungleTemple);
        for (x, z) in [(9, 2), (8, 1), (4, 5), (6, 5), (8, 5)] {
            self.set(x, -3, z, MOSSY_COBBLESTONE);
        }
        for x in [5, 7] {
            self.fill([x, -2, 5, x, -1, 5], MOSSY_COBBLESTONE);
        }
        self.jungle_stones([9, -1, 1, 9, -1, 5]);

        self.fill([8, -3, 8, 10, -1, 10], AIR);
        self.fill([8, -2, 11, 10, -2, 11], CHISELED_STONEBRICK);
        let lever = [LEVER_NORTH, LEVER_EAST, LEVER_SOUTH, LEVER_WEST][self.dir as usize];
        self.fill([8, -2, 12, 10, -2, 12], lever);
        for x in [8, 10] {
            self.jungle_stones([x, -3, 8, x, -3, 10]);
        }
        self.set(10, -2, 9, MOSSY_COBBLESTONE);
        self.fill([8, -2, 9, 8, -2, 10], REDSTONE_WIRE);
        self.set(10, -1, 9, REDSTONE_WIRE);
        self.set(9, -2, 8, STICKY_PISTON_UP);
        self.fill([10, -2, 8, 10, -1, 8], (29 << 4) | self.facing(4));
        self.set(10, -2, 10, UNPOWERED_REPEATER_SOUTH | self.horizontal(2));
        self.temple_chest(9, -3, 10, LootTableKind::JungleTemple);
    }
}
