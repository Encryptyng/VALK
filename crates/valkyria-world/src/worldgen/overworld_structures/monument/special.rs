use super::*;

impl Builder<'_, '_> {
    pub(super) fn core(&mut self) {
        self.ceiling(1, 8, 0, 14, 14);
        self.perimeter(0, 0, 15, 15, 7, BRICK);
        for y in 1..=6 {
            let state = if y == 2 || y == 6 { ROUGH } else { BRICK };
            for x in [0, 15] {
                for (a, b) in [(0, 1), (6, 9), (14, 15)] {
                    self.p.fill([x, y, a, x, y, b], state);
                }
            }
            for (a, b) in [(1, 1), (6, 9), (14, 14)] {
                self.p.fill([a, y, 0, b, y, 0], state);
            }
            self.p.fill([1, y, 15, 14, y, 15], state);
        }
        self.p.fill([6, 3, 6, 9, 6, 9], DARK);
        self.p.fill([7, 4, 7, 8, 5, 8], GOLD_BLOCK);
        for x in [6, 9] {
            for z in [6, 9] {
                for y in [3, 6] {
                    self.p.set(x, y, z, LIGHT);
                }
            }
            for z in [5, 10] {
                self.p.fill([x, 1, z, x, 2, z], BRICK);
                self.p.fill([z, 1, x, z, 2, x], BRICK);
            }
        }
        for x in [5, 10] {
            for z in [5, 10] {
                self.p.fill([x, 2, z, x, 6, z], BRICK);
            }
            for a in [1, 9] {
                self.p.fill([x, 7, a, x, 7, a + 5], BRICK);
                self.p.fill([a, 7, x, a + 5, 7, x], BRICK);
            }
        }
        for (x, dx) in [(2, 1), (13, -1)] {
            for (z, dz) in [(2, 1), (13, -1)] {
                self.p.set(x, 1, z, BRICK);
                self.p.set(x + dx, 1, z, BRICK);
                self.p.set(x, 1, z + dz, BRICK);
            }
        }
    }

    pub(super) fn penthouse(&mut self) {
        self.p.fill([2, -1, 2, 11, -1, 11], BRICK);
        for b in [
            [0, -1, 0, 1, -1, 11],
            [12, -1, 0, 13, -1, 11],
            [2, -1, 0, 11, -1, 1],
            [2, -1, 12, 11, -1, 13],
        ] {
            self.p.fill(b, ROUGH);
        }
        self.perimeter(0, 0, 13, 13, 0, BRICK);
        for i in [2, 5, 8, 11] {
            self.p.set(0, 0, i, LIGHT);
            self.p.set(13, 0, i, LIGHT);
            self.p.set(i, 0, 0, LIGHT);
        }
        for x in [2, 9] {
            self.p.fill([x, 0, 3, x + 2, 0, 9], BRICK);
        }
        self.p.fill([4, 0, 9, 9, 0, 11], BRICK);
        for (x, z) in [(5, 8), (8, 8), (10, 10), (3, 10)] {
            self.p.set(x, 0, z, BRICK);
        }
        for x in [3, 10] {
            self.p.fill([x, 0, 3, x, 0, 7], DARK);
            for z in [2, 5, 8] {
                self.p.fill([x, 0, z, x, 2, z], BRICK);
            }
        }
        self.p.fill([6, 0, 10, 7, 0, 10], DARK);
        for x in [5, 8] {
            self.p.fill([x, 0, 10, x, 2, 10], BRICK);
        }
        self.p.fill([6, -1, 7, 7, -1, 8], DARK);
        self.flood([6, -1, 3, 7, -1, 4]);
    }

    pub(super) fn wing(&mut self, high: bool) {
        if high {
            self.p.fill([9, 3, 18, 13, 3, 20], BRICK);
            for x in [9, 13] {
                self.p.fill([x, 0, 18, x, 2, 18], BRICK);
                self.p.fill([x, 4, 20, x, 6, 20], BRICK);
                self.p.set(x, 5, 20, LIGHT);
            }
            self.p.fill([7, 3, 7, 15, 3, 14], BRICK);
            for x in [10, 12] {
                for z in [10, 12] {
                    self.p.fill([x, 0, z, x, 6, z], BRICK);
                    for y in [0, 4] {
                        self.p.set(x, y, z, LIGHT);
                    }
                }
            }
            for x in [8, 14] {
                for z in [7, 14] {
                    self.p.fill([x, 0, z, x, 2, z], BRICK);
                }
                self.p.fill([x, 3, 8, x, 3, 13], DARK);
            }
            return;
        }
        for i in 0..4 {
            self.p
                .fill([10 - i, 3 - i, 20 - i, 12 + i, 3 - i, 20], BRICK);
        }
        self.p.fill([7, 0, 6, 15, 0, 16], BRICK);
        for x in [6, 16] {
            self.p.fill([x, 0, 6, x, 3, 20], BRICK);
            for z in [9, 12, 15, 18] {
                self.p.set(x, 3, z, LIGHT);
            }
        }
        for x in [7, 15] {
            self.p.fill([x, 1, 7, x, 1, 20], BRICK);
        }
        for x in [7, 13] {
            self.p.fill([x, 1, 6, x + 2, 3, 6], BRICK);
        }
        for x in [8, 13] {
            self.p.fill([x, 1, 7, x + 1, 1, 7], BRICK);
        }
        self.p.fill([9, 0, 5, 13, 0, 5], BRICK);
        self.p.fill([10, 0, 7, 12, 0, 7], DARK);
        for x in [8, 14] {
            self.p.fill([x, 0, 10, x, 0, 12], DARK);
            self.p.set(x, 3, 6, LIGHT);
        }
        for x in [10, 12] {
            for z in [10, 12] {
                self.p.set(x, 0, z, LIGHT);
            }
        }
        for x in [4, 18] {
            for z in [4, 18] {
                self.p.fill([x, 0, z, x, 2, z], BRICK);
                self.p.set(x, 1, z, LIGHT);
            }
        }
        for x in [9, 13] {
            self.p.set(x, 7, 20, BRICK);
        }
        for x in [6, 15] {
            self.p.fill([x, 0, 21, x + 1, 4, 21], BRICK);
        }
    }
}
