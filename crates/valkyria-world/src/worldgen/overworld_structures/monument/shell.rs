//! Exterior terraces and entrance. Several server checks cover a smaller
//! rectangle than the blocks they place, so preserve the original clip gates.
use super::*;

impl Builder<'_, '_> {
    fn visible(&self, x: i32, z: i32, u: i32, w: i32) -> bool {
        intersects(
            self.p.clip,
            world_box(self.p.bounds, self.p.dir, [x, 0, z, u, 1, w]),
        )
    }

    pub(super) fn exterior(&mut self) {
        self.flood([0, 0, 0, 58, self.sea.max(64) - 39, 58]);
        self.wing_shell(0);
        self.wing_shell(33);
        self.entrance();
        self.roof();
        self.lower();
        self.middle();
        self.upper();
        for i in 0..7 {
            for j in 0..7 {
                if (i != 0 && i != 6 && j != 0 && j != 6) || (i == 3 && j == 0) {
                    continue;
                }
                let (x, z) = (9 * i, 9 * j);
                if self.visible(x, z, x + 3, z + 3) {
                    self.p.fill([x, 0, z, x + 3, 0, z + 3], BRICK);
                    for u in x..=x + 3 {
                        for w in z..=z + 3 {
                            self.p.down(u, -1, w, BRICK);
                        }
                    }
                }
            }
        }
        for i in 0..5 {
            for x in [-1 - i, 58 + i] {
                self.flood([x, 2 * i, -1 - i, x, 23, 58 + i]);
            }
            for z in [-1 - i, 58 + i] {
                self.flood([-i, 2 * i, z, 57 + i, 23, z]);
            }
        }
    }

    fn wing_shell(&mut self, x: i32) {
        if !self.visible(x, 0, x + 23, 20) {
            return;
        }
        self.p.fill([x, 0, 0, x + 24, 0, 20], ROUGH);
        self.flood([x, 1, 0, x + 24, 10, 20]);
        for i in 0..4 {
            for u in [x + i, x + 24 - i] {
                self.p.fill([u, i + 1, i, u, i + 1, 20], BRICK);
            }
            for u in [x + 7 + i, x + 17 - i] {
                self.p.fill([u, i + 5, i + 7, u, i + 5, 20], BRICK);
            }
            self.p
                .fill([x + i + 1, i + 1, i, x + 23 - i, i + 1, i], BRICK);
            self.p
                .fill([x + i + 8, i + 5, i + 7, x + 16 - i, i + 5, i + 7], BRICK);
        }
        for b in [
            [x + 4, 4, 4, x + 6, 4, 20],
            [x + 7, 4, 4, x + 17, 4, 6],
            [x + 18, 4, 4, x + 20, 4, 20],
            [x + 11, 8, 11, x + 13, 8, 20],
        ] {
            self.p.fill(b, ROUGH);
        }
        for z in [12, 15, 18] {
            self.p.set(x + 12, 9, z, BRICK);
        }
        let (outer, inner) = if x == 0 {
            (x + 5, x + 19)
        } else {
            (x + 19, x + 5)
        };
        for z in (5..=20).step_by(3) {
            self.p.set(outer, 5, z, BRICK);
        }
        for z in [5, 7, 10, 13, 16, 19] {
            self.p.set(inner, 5, z, BRICK);
        }
        for i in 0..4 {
            self.p
                .set(x + if x == 0 { 17 - 3 * i } else { 7 + 3 * i }, 5, 5, BRICK);
        }
        self.p.fill([x + 11, 1, 12, x + 13, 7, 12], ROUGH);
        self.p.fill([x + 12, 1, 11, x + 12, 7, 13], ROUGH);
    }

    fn entrance(&mut self) {
        if self.visible(22, 5, 35, 17) {
            self.flood([25, 0, 0, 32, 8, 20]);
            for z in [5, 9, 13, 17] {
                for (x, sign) in [(24, 1), (33, -1)] {
                    self.p.fill([x, 2, z, x, 4, z], BRICK);
                    self.p.fill(
                        [
                            (x - 2 * sign).min(x - sign),
                            4,
                            z,
                            (x - 2 * sign).max(x - sign),
                            4,
                            z,
                        ],
                        BRICK,
                    );
                    self.p.set(x + sign, 5, z, BRICK);
                    self.p.set(x + 2 * sign, 6, z, BRICK);
                    self.p.set(x + 2 * sign, 5, z, LIGHT);
                }
                self.p.fill([27, 6, z, 30, 6, z], ROUGH);
            }
        }
        if !self.visible(15, 20, 42, 21) {
            return;
        }
        self.p.fill([15, 0, 21, 42, 0, 21], ROUGH);
        self.flood([26, 1, 21, 31, 3, 21]);
        for (x, y) in [
            (21, 12),
            (17, 11),
            (16, 10),
            (15, 9),
            (15, 8),
            (15, 7),
            (16, 6),
            (17, 5),
            (21, 4),
        ] {
            self.p.fill([x, y, 21, 57 - x, y, 21], ROUGH);
        }
        for (x, y, width) in [(22, 3, 4), (31, 3, 4), (23, 2, 2), (32, 2, 2)] {
            self.p.fill([x, y, 21, x + width, y, 21], ROUGH);
        }
        self.p.fill([28, 4, 20, 29, 4, 21], BRICK);
        for i in 0..3 {
            self.p.set(27 - i, 3 - i, 21, BRICK);
            self.p.set(30 + i, 3 - i, 21, BRICK);
        }
        for y in [6, 9, 12] {
            for i in 0..=12 - y {
                self.p.set(28 - i, y + i, 21, DARK);
                self.p.set(29 + i, y + i, 21, DARK);
            }
        }
        for x in [18, 20, 22, 35, 37, 39] {
            self.p.fill([x, 8, 21, x, 9, 21], DARK);
        }
        self.flood([15, 13, 21, 42, 15, 21]);
        for (x, u, y) in [
            (15, 15, 6),
            (16, 16, 5),
            (17, 20, 4),
            (21, 21, 3),
            (22, 22, 2),
            (23, 24, 1),
        ] {
            self.flood([x, 1, 21, u, y, 21]);
            self.flood([57 - u, 1, 21, 57 - x, y, 21]);
        }
    }

    fn roof(&mut self) {
        if !self.visible(21, 21, 36, 36) {
            return;
        }
        self.p.fill([21, 0, 22, 36, 0, 36], ROUGH);
        self.flood([21, 1, 22, 36, 23, 36]);
        for i in 0..4 {
            self.perimeter(21 + i, 21 + i, 36 - i, 36 - i, 13 + i, BRICK);
        }
        self.p.fill([25, 16, 25, 32, 16, 32], ROUGH);
        for (x, dx) in [(25, 1), (32, -1)] {
            for (z, dz) in [(25, 1), (32, -1)] {
                self.p.fill([x, 17, z, x, 19, z], BRICK);
                self.p.set(x + dx, 20, z + dz, BRICK);
                self.p.set(x + 2 * dx, 21, z + 2 * dz, BRICK);
                self.p.set(x + 2 * dx, 20, z + 2 * dz, LIGHT);
            }
        }
        for t in [27, 30] {
            self.p.fill([28, 21, t, 29, 21, t], ROUGH);
            self.p.fill([t, 21, 28, t, 21, 29], ROUGH);
        }
    }

    fn lower(&mut self) {
        for (x, c, outer, sign) in [(0, 5, 0, 1), (51, 52, 57, -1)] {
            if !self.visible(x, 21, if x == 0 { 6 } else { 58 }, 58) {
                continue;
            }
            self.p.fill([x, 0, 21, x + 6, 0, 57], ROUGH);
            self.flood([x, 1, 21, x + 6, 7, 57]);
            self.p.fill([c - 1, 4, 21, c + 1, 4, 53], ROUGH);
            for i in 0..4 {
                let u = outer + sign * i;
                self.p.fill([u, i + 1, 21, u, i + 1, 57 - i], BRICK);
            }
            for z in (23..53).step_by(3) {
                self.p.set(c, 5, z, BRICK);
            }
            self.p.set(c, 5, 52, BRICK);
            self.p.fill([c - 1, 1, 52, c + 1, 3, 52], ROUGH);
            self.p.fill([c, 1, 51, c, 3, 53], ROUGH);
        }
        if self.visible(0, 51, 57, 57) {
            self.p.fill([7, 0, 51, 50, 0, 57], ROUGH);
            self.flood([7, 1, 51, 50, 10, 57]);
            for i in 0..4 {
                self.p
                    .fill([i + 1, i + 1, 57 - i, 56 - i, i + 1, 57 - i], BRICK);
            }
        }
    }

    fn middle(&mut self) {
        for (x, c, outer, sign, end) in [(7, 12, 7, 1, 50), (44, 45, 50, -1, 54)] {
            if !self.visible(x, 21, x + 6, end) {
                continue;
            }
            self.p.fill([x, 0, 21, x + 6, 0, 50], ROUGH);
            self.flood([x, 1, 21, x + 6, 10, 50]);
            self.p.fill([c - 1, 8, 21, c + 1, 8, 53], ROUGH);
            for i in 0..4 {
                let u = outer + sign * i;
                self.p.fill([u, i + 5, 21, u, i + 5, 54], BRICK);
            }
            for z in (21..=45).step_by(3) {
                self.p.set(c, 9, z, BRICK);
            }
        }
        if self.visible(8, 44, 49, 54) {
            self.p.fill([14, 0, 44, 43, 0, 50], ROUGH);
            self.flood([14, 1, 44, 43, 10, 50]);
            for x in (12..=45).step_by(3) {
                for z in [45, 52] {
                    self.p.set(x, 9, z, BRICK);
                }
                if matches!(x, 12 | 18 | 24 | 33 | 39 | 45) {
                    for (y, z) in [
                        (9, 47),
                        (9, 50),
                        (10, 45),
                        (10, 46),
                        (10, 51),
                        (10, 52),
                        (11, 47),
                        (11, 50),
                        (12, 48),
                        (12, 49),
                    ] {
                        self.p.set(x, y, z, BRICK);
                    }
                }
            }
            for i in 0..3 {
                self.p.fill([8 + i, 5 + i, 54, 49 - i, 5 + i, 54], ROUGH);
            }
            self.p.fill([11, 8, 54, 46, 8, 54], BRICK);
            self.p.fill([14, 8, 44, 43, 8, 53], ROUGH);
        }
    }

    fn upper(&mut self) {
        for (x, c, outer, sign) in [(14, 19, 14, 1), (37, 38, 43, -1)] {
            if !self.visible(x, 21, x + 6, 43) {
                continue;
            }
            self.p.fill([x, 0, 21, x + 6, 0, 43], ROUGH);
            self.flood([x, 1, 22, x + 6, 14, 43]);
            self.p.fill([c - 1, 12, 22, c + 1, 12, 39], ROUGH);
            self.p.fill([c - 1, 12, 21, c + 1, 12, 21], BRICK);
            for i in 0..4 {
                let u = outer + sign * i;
                self.p.fill([u, i + 9, 21, u, i + 9, 43 - i], BRICK);
            }
            for z in (23..=39).step_by(3) {
                self.p.set(c, 13, z, BRICK);
            }
        }
        if self.visible(15, 37, 42, 43) {
            self.p.fill([21, 0, 37, 36, 0, 43], ROUGH);
            self.flood([21, 1, 37, 36, 14, 43]);
            self.p.fill([21, 12, 37, 36, 12, 39], ROUGH);
            for i in 0..4 {
                self.p
                    .fill([15 + i, i + 9, 43 - i, 42 - i, i + 9, 43 - i], BRICK);
            }
            for x in (21..=36).step_by(3) {
                self.p.set(x, 13, 38, BRICK);
            }
        }
    }
}
