use super::*;

impl Placement<'_> {
    pub(super) fn desert_pyramid(&mut self) {
        self.fill([0, -4, 0, 20, 0, 20], SANDSTONE);
        for y in 1..=9 {
            self.fill([y, y, y, 20 - y, y, 20 - y], SANDSTONE);
            self.fill([y + 1, y, y + 1, 19 - y, y, 19 - y], AIR);
        }
        for x in 0..=20 {
            for z in 0..=20 {
                self.down(x, -5, z, SANDSTONE);
            }
        }
        let stairs = [0, 1, 2, 3].map(|m| SANDSTONE_STAIRS_EAST | self.stairs(m));
        for x in [0, 16] {
            self.fill([x, 0, 0, x + 4, 9, 4], SANDSTONE);
            self.fill([x + 1, 1, 1, x + 3, 8, 3], AIR);
            self.fill([x + 1, 10, 1, x + 3, 10, 3], SANDSTONE);
            self.set(x + 2, 10, 0, stairs[3]);
            self.set(x + 2, 10, 4, stairs[2]);
            self.set(x, 10, 2, stairs[0]);
            self.set(x + 4, 10, 2, stairs[1]);
        }
        self.fill([8, 0, 0, 12, 4, 4], SANDSTONE);
        self.fill([9, 1, 0, 11, 3, 4], AIR);
        self.fill([9, 1, 1, 11, 3, 1], SMOOTH_SANDSTONE);
        self.fill([10, 1, 1, 10, 2, 1], AIR);
        for x in [4, 12] {
            self.fill([x, 1, 1, x + 4, 3, 3], SANDSTONE);
            self.fill([x, 1, 2, x + 4, 2, 2], AIR);
        }
        self.fill([5, 4, 5, 15, 4, 15], SANDSTONE);
        self.fill([9, 4, 9, 11, 4, 11], AIR);
        for x in [8, 12] {
            for z in [8, 12] {
                self.fill([x, 1, z, x, 3, z], SMOOTH_SANDSTONE);
            }
        }
        for x in [1, 16] {
            self.fill([x, 1, 5, x + 3, 4, 11], SANDSTONE);
        }
        for (x, inner) in [(5, 6), (15, 14)] {
            self.fill([inner, 7, 9, inner, 7, 11], SANDSTONE);
            self.fill([x, 5, 9, x, 7, 11], SMOOTH_SANDSTONE);
            self.fill([x, 5, 10, x, 6, 10], AIR);
            self.set(inner, 6, 10, AIR);
        }
        for x in [2, 18] {
            self.fill([x, 4, 4, x, 6, 4], AIR);
            self.set(x, 4, 5, stairs[3]);
            self.set(x, 3, 4, stairs[3]);
        }
        for x in [1, 18] {
            self.fill([x, 1, 3, x + 1, 2, 3], SANDSTONE);
        }
        for x in [1, 19] {
            self.set(x, 1, 2, SANDSTONE_STAIRS_NORTH);
            self.set(x, 2, 2, SANDSTONE_SLAB);
        }
        self.set(2, 1, 2, stairs[1]);
        self.set(18, 1, 2, stairs[0]);
        for (x, inner, end) in [(4, 3, 18), (16, 15, 17)] {
            self.fill([x, 3, 5, x, 3, end], SANDSTONE);
            self.fill([inner, 1, 5, x, 2, 16], AIR);
            for z in (5..=17).step_by(2) {
                self.set(x, 1, z, SMOOTH_SANDSTONE);
                self.set(x, 2, z, CHISELED_SANDSTONE);
            }
        }
        for (x, z) in [
            (10, 7),
            (10, 8),
            (9, 9),
            (11, 9),
            (8, 10),
            (12, 10),
            (7, 10),
            (13, 10),
            (9, 11),
            (11, 11),
            (10, 12),
            (10, 13),
        ] {
            self.set(x, 0, z, STAINED_CLAY_ORANGE);
        }
        self.set(10, 0, 10, STAINED_CLAY_BLUE);
        // The same relief is repeated on the front and exposed sides of both towers.
        for (side, front) in [(0, 2), (20, 18)] {
            for y in 2..=8 {
                for off in -1..=1 {
                    let state = match (y, off) {
                        (4 | 6, 0) => CHISELED_SANDSTONE,
                        (4 | 6 | 7, _) | (2 | 3 | 5, 0) => STAINED_CLAY_ORANGE,
                        _ => SMOOTH_SANDSTONE,
                    };
                    self.set(side, y, 2 + off, state);
                    self.set(front + off, y, 0, state);
                }
            }
        }
        self.fill([8, 4, 0, 12, 6, 0], SMOOTH_SANDSTONE);
        for x in [8, 12] {
            self.set(x, 6, 0, AIR);
        }
        self.set(9, 5, 0, STAINED_CLAY_ORANGE);
        self.set(10, 5, 0, CHISELED_SANDSTONE);
        self.set(11, 5, 0, STAINED_CLAY_ORANGE);

        self.fill([8, -14, 8, 12, -11, 12], SMOOTH_SANDSTONE);
        self.fill([8, -10, 8, 12, -10, 12], CHISELED_SANDSTONE);
        self.fill([8, -9, 8, 12, -9, 12], SMOOTH_SANDSTONE);
        self.fill([8, -8, 8, 12, -1, 12], SANDSTONE);
        self.fill([9, -11, 9, 11, -1, 11], AIR);
        self.set(10, -11, 10, STONE_PRESSURE_PLATE);
        self.fill([9, -13, 9, 11, -13, 11], TNT);
        for (dx, dz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
            let (x, z) = (10 + 2 * dx, 10 + 2 * dz);
            self.fill([x, -11, z, x, -10, z], AIR);
            self.set(x + dx, -10, z + dz, CHISELED_SANDSTONE);
            self.set(x + dx, -11, z + dz, SMOOTH_SANDSTONE);
            self.temple_chest(x, -11, z, LootTableKind::DesertTemple);
        }
    }
}
