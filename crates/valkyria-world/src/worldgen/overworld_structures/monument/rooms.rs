use super::*;

impl Builder<'_, '_> {
    pub(super) fn room(&mut self, room: Room, grid: &[Cell; 78]) {
        use Kind::*;
        let i = room.index;
        let cell = grid[i];
        match room.kind {
            Entry => return self.entry(cell),
            Core => return self.core(),
            Wing(high) => return self.wing(high),
            Penthouse => return self.penthouse(),
            _ => {}
        }
        let wide = matches!(room.kind, DoubleX | DoubleXY);
        let long = matches!(room.kind, DoubleZ | DoubleYZ);
        let tall = matches!(room.kind, DoubleY | DoubleXY | DoubleYZ);
        let (w, h, d) = (
            if wide { 15 } else { 7 },
            if tall { 8 } else { 4 },
            if long { 15 } else { 7 },
        );
        for x in (0..=w).step_by(8) {
            for z in (0..=d).step_by(8) {
                let j = i + (x / 8 + 5 * (z / 8)) as usize;
                if i >= 25 {
                    self.floor(x, z, grid[j].open[DOWN]);
                }
                if grid[j + if tall { 25 } else { 0 }].roof() {
                    self.ceiling(
                        x.max(1),
                        h,
                        z.max(1),
                        (x + 7).min(w - 1),
                        (z + 7).min(d - 1),
                    );
                }
            }
        }
        match room.kind {
            Simple(variant) => return self.simple(cell, variant),
            Sponge => return self.sponge(cell),
            DoubleY => return self.double_y(cell, grid[i + 25]),
            _ => {}
        }
        for y in 1..h {
            let state = if y == 2 || y == 6 { ROUGH } else { BRICK };
            self.perimeter(0, 0, w, d, y, state);
        }
        match room.kind {
            DoubleX => {
                for y in [1, 3] {
                    self.p.fill([5, y, 0, 10, y, 4], BRICK);
                }
                self.p.fill([6, 2, 0, 9, 2, 3], ROUGH);
                for x in [6, 9] {
                    self.p.set(x, 2, 3, LIGHT);
                }
            }
            DoubleXY => {
                self.p.fill([5, 7, 2, 10, 7, 5], BRICK);
                for (outer, inner, other) in [(2, 5, 6), (13, 10, 9)] {
                    self.p.fill([outer, 1, 3, outer, 7, 4], BRICK);
                    self.p.fill([inner, 1, 3, inner, 3, 4], BRICK);
                    self.p
                        .fill([inner.min(other), 4, 3, inner.max(other), 4, 4], BRICK);
                    for z in [2, 5] {
                        self.p.fill(
                            [outer.min(inner) + 1, 1, z, outer.max(inner) - 1, 7, z],
                            BRICK,
                        );
                        self.p.fill([inner, 5, z, inner, 7, z], BRICK);
                        self.p.set(other, 6, z, BRICK);
                        self.p.set(inner, 4, z, LIGHT);
                    }
                }
            }
            DoubleZ => {
                for x in [1, 6] {
                    for y in [1, 3] {
                        for z in [1, 13] {
                            self.p.fill([x, y, z, x, y, z + 1], BRICK);
                        }
                    }
                }
                for x in [2, 5] {
                    for z in [6, 9] {
                        self.p.fill([x, 1, z, x, 3, z], BRICK);
                    }
                    for z in [5, 10] {
                        self.p.set(x, 2, z, LIGHT);
                        self.p.set(x, 3, z, BRICK);
                    }
                    self.p.fill([x, 2, 7, x, 2, 8], BRICK);
                }
                for z in [6, 9] {
                    self.p.fill([3, 2, z, 4, 2, z], BRICK);
                }
            }
            DoubleYZ => {
                for y in 1..=7 {
                    self.p.fill(
                        [3, y, 7, 4, y, 8],
                        if y == 2 || y == 6 { LIGHT } else { DARK },
                    );
                }
                for (z, j) in [(0, i + 25), (8, i + 30)] {
                    for (side, x, u) in [(WEST, 1, 1), (EAST, 5, 6)] {
                        if grid[j].open[side] {
                            self.p.fill([x, 4, z + 2, x + 1, 4, z + 5], BRICK);
                            for t in [z + 2, z + 5] {
                                self.p.fill([u, 1, t, u, 3, t], BRICK);
                            }
                        }
                    }
                }
            }
            _ => unreachable!(),
        }
        for y in (1..h).step_by(4) {
            let j = i + if y > 1 { 25 } else { 0 };
            for x in (0..=w).step_by(8) {
                let k = j + (x / 8) as usize;
                if grid[k].open[SOUTH] {
                    self.flood([x + 3, y, 0, x + 4, y + 1, 0]);
                }
                if grid[k + if long { 5 } else { 0 }].open[NORTH] {
                    self.flood([x + 3, y, d, x + 4, y + 1, d]);
                }
            }
            for z in (0..=d).step_by(8) {
                let k = j + 5 * (z / 8) as usize;
                if grid[k].open[WEST] {
                    self.flood([0, y, z + 3, 0, y + 1, z + 4]);
                }
                if grid[k + usize::from(wide)].open[EAST] {
                    self.flood([w, y, z + 3, w, y + 1, z + 4]);
                }
            }
        }
    }

    fn entry(&mut self, c: Cell) {
        for y in 1..=3 {
            self.p.fill([0, y, 0, y - 1, y, 7], BRICK);
            self.p.fill([8 - y, y, 0, 7, y, 7], BRICK);
        }
        self.p.fill([0, 1, 7, 7, 3, 7], BRICK);
        for x in [1, 5] {
            self.p.fill([x, 1, 0, x + 1, 3, 0], BRICK);
        }
        if c.open[NORTH] {
            self.flood([3, 1, 7, 4, 2, 7]);
        }
        if c.open[WEST] {
            self.flood([0, 1, 3, 1, 2, 4]);
        }
        if c.open[EAST] {
            self.flood([6, 1, 3, 7, 2, 4]);
        }
    }

    fn double_y(&mut self, lower: Cell, upper: Cell) {
        self.perimeter(0, 0, 7, 7, 4, BRICK);
        for (x, dx) in [(2, -1), (5, 1)] {
            for (z, dz) in [(2, -1), (5, 1)] {
                self.p.set(x, 4, z, BRICK);
                self.p.set(x + dx, 4, z, BRICK);
                self.p.set(x, 4, z + dz, BRICK);
            }
        }
        for (cell, y) in [(lower, 1), (upper, 5)] {
            for side in [SOUTH, NORTH, WEST, EAST] {
                if cell.open[side] {
                    for t in [2, 5] {
                        self.wall(side, [t, y, t, y + 2], BRICK);
                    }
                    self.wall(side, [3, y + 2, 4, y + 2], BRICK);
                } else {
                    self.wall(side, [0, y, 7, y + 2], BRICK);
                    self.wall(side, [0, y + 1, 7, y + 1], ROUGH);
                }
            }
        }
    }

    fn wall(&mut self, side: usize, [t, y, u, v]: [i32; 4], state: u16) {
        let area = match side {
            SOUTH => [t, y, 0, u, v, 0],
            NORTH => [t, y, 7, u, v, 7],
            WEST => [0, y, t, 0, v, u],
            EAST => [7, y, t, 7, v, u],
            _ => unreachable!(),
        };
        self.p.fill(area, state);
    }

    fn simple(&mut self, c: Cell, variant: i32) {
        let pillar = variant != 0
            && self.p.rng.next_bool()
            && !c.open[DOWN]
            && !c.open[UP]
            && c.open.iter().filter(|&&open| open).count() > 1;
        if variant == 0 {
            for (x, edge_x) in [(0, 0), (5, 7)] {
                for (z, edge_z) in [(0, 0), (5, 7)] {
                    for y in [1, 3] {
                        self.p.fill([x, y, z, x + 2, y, z + 2], BRICK);
                    }
                    self.p.fill([edge_x, 2, z, edge_x, 2, z + 2], ROUGH);
                    self.p.fill([x, 2, edge_z, x + 2, 2, edge_z], ROUGH);
                    self.p.set(x + 1, 2, z + 1, LIGHT);
                }
            }
            for side in [SOUTH, NORTH, WEST, EAST] {
                if c.open[side] {
                    self.wall(side, [3, 3, 4, 3], BRICK);
                } else {
                    let (x, z) = match side {
                        SOUTH => (3, 0),
                        NORTH => (3, 6),
                        WEST => (0, 3),
                        _ => (6, 3),
                    };
                    for y in [1, 3] {
                        self.p.fill([x, y, z, x + 1, y, z + 1], BRICK);
                    }
                    self.wall(side, [3, 2, 4, 2], ROUGH);
                }
            }
        } else if variant == 1 {
            for x in [2, 5] {
                for z in [2, 5] {
                    self.p.fill([x, 1, z, x, 3, z], BRICK);
                    self.p.set(x, 2, z, LIGHT);
                }
            }
            for side in [SOUTH, NORTH, WEST, EAST] {
                for (a, b, t) in [(0, 1, 1), (6, 7, 6)] {
                    self.wall(side, [a, 1, b, 3], BRICK);
                    self.wall(side, [t, 2, t, 2], ROUGH);
                }
                if !c.open[side] {
                    self.wall(side, [1, 1, 6, 3], BRICK);
                    self.wall(side, [1, 2, 6, 2], ROUGH);
                }
            }
        } else {
            self.dark_room(c);
        }
        if pillar {
            for y in 1..=3 {
                self.p
                    .fill([3, y, 3, 4, y, 4], if y == 2 { ROUGH } else { BRICK });
            }
        }
    }

    fn dark_room(&mut self, cell: Cell) {
        for y in 1..=3 {
            self.perimeter(0, 0, 7, 7, y, if y == 2 { DARK } else { BRICK });
        }
        for side in [SOUTH, NORTH, WEST, EAST] {
            self.wall(side, [3, 1, 4, 2], DARK);
            if cell.open[side] {
                let area = match side {
                    SOUTH => [3, 1, 0, 4, 2, 0],
                    NORTH => [3, 1, 7, 4, 2, 7],
                    WEST => [0, 1, 3, 0, 2, 4],
                    _ => [7, 1, 3, 7, 2, 4],
                };
                self.flood(area);
            }
        }
    }

    fn sponge(&mut self, cell: Cell) {
        for x in 1..=6 {
            for z in 1..=6 {
                if self.p.rng.next_int(3) != 0 {
                    let y = if self.p.rng.next_int(4) == 0 { 2 } else { 3 };
                    self.p.fill([x, y, z, x, 3, z], WET_SPONGE);
                }
            }
        }
        self.dark_room(cell);
    }
}
