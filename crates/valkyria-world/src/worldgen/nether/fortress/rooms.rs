//! Local Nether bridge and interior templates.
use super::*;
use crate::loot_tables::LootTableKind;
use crate::worldgen::gen_blocks::{
    AIR, FLOWING_LAVA, MOB_SPAWNER, NETHER_BRICK as BRICK, NETHER_BRICK_FENCE as FENCE,
    NETHER_BRICK_STAIRS_EAST as STAIR, NETHER_WART, SOUL_SAND,
};

impl NetherPiece {
    pub(super) fn draw(self, p: &mut Placement<'_>) {
        match self.kind {
            Start | Crossing3 => bridge(p, true),
            Straight => bridge(p, false),
            Crossing => crossing(p),
            Stairs => stairs(p),
            Throne => throne(p),
            Entrance | NetherStalkRoom => hall(p, self.kind == NetherStalkRoom),
            Corridor | Corridor2 | Corridor5 | Crossing2 => corridor(p, self),
            Corridor3 => descending(p),
            Corridor4 => balcony(p),
            End => broken_end(p, self.fill_seed),
        }
    }
}

fn support(p: &mut Placement<'_>, x1: i32, z1: i32) {
    for x in 0..=x1 {
        for z in 0..=z1 {
            p.down(x, -1, z, BRICK);
        }
    }
}

fn bridge(p: &mut Placement<'_>, cross: bool) {
    let x = if cross { 7 } else { 0 };
    p.fill([x, 3, 0, x + 4, 4, 18], BRICK);
    p.fill([x + 1, 5, 0, x + 3, 7, 18], AIR);
    if cross {
        p.fill([0, 3, 7, 18, 4, 11], BRICK);
        p.fill([0, 5, 8, 18, 7, 10], AIR);
        for u in [7, 11] {
            for a in [0, 11] {
                p.fill([u, 5, a, u, 5, a + 7], BRICK);
                p.fill([a, 5, u, a + 7, 5, u], BRICK);
            }
        }
    } else {
        for u in [0, 4] {
            p.fill([u, 5, 0, u, 5, 18], BRICK);
        }
    }
    for a in [0, 13] {
        p.fill([x, 2, a, x + 4, 2, a + 5], BRICK);
        if cross {
            p.fill([a, 2, 7, a + 5, 2, 11], BRICK);
        }
    }
    for a in [0, 15] {
        p.fill([x, 0, a, x + 4, 1, a + 3], BRICK);
        if cross {
            p.fill([a, 0, 7, a + 3, 1, 11], BRICK);
        }
    }
    for u in x..=x + 4 {
        for z in [0, 1, 2, 16, 17, 18] {
            p.down(u, -1, z, BRICK);
            if cross {
                p.down(z, -1, u, BRICK);
            }
        }
    }
    if !cross {
        for x in [0, 4] {
            for (z, y) in [(1, 1), (4, 3), (14, 3), (17, 1)] {
                p.fill([x, y, z, x, 4, z], FENCE);
            }
        }
    }
}

fn broken_end(p: &mut Placement<'_>, seed: i32) {
    let mut rng = WorldGenRng::new(i64::from(seed));
    for x in 0..=4 {
        for y in 3..=4 {
            p.fill([x, y, 0, x, y, rng.next_int(8)], BRICK);
        }
    }
    for x in [0, 4] {
        p.fill([x, 5, 0, x, 5, rng.next_int(8)], BRICK);
    }
    for x in 0..=4 {
        p.fill([x, 2, 0, x, 2, rng.next_int(5)], BRICK);
    }
    for x in 0..=4 {
        for y in 0..=1 {
            p.fill([x, y, 0, x, y, rng.next_int(3)], BRICK);
        }
    }
}

fn crossing(p: &mut Placement<'_>) {
    p.fill([0, 0, 0, 6, 1, 6], BRICK);
    p.fill([0, 2, 0, 6, 7, 6], AIR);
    for edge in [0, 6] {
        for corner in [0, 5] {
            p.fill([corner, 2, edge, corner + 1, 6, edge], BRICK);
            p.fill([edge, 2, corner, edge, 6, corner + 1], BRICK);
        }
        for (y, state) in [(6, BRICK), (5, FENCE)] {
            p.fill([2, y, edge, 4, y, edge], state);
            p.fill([edge, y, 2, edge, y, 4], state);
        }
    }
    support(p, 6, 6);
}

fn stairs(p: &mut Placement<'_>) {
    p.fill([0, 0, 0, 6, 1, 6], BRICK);
    p.fill([0, 2, 0, 6, 10, 6], AIR);
    for x in [0, 5] {
        p.fill([x, 2, 0, x + 1, 8, 0], BRICK);
    }
    for x in [0, 6] {
        p.fill([x, 2, 1, x, 8, 6], BRICK);
    }
    p.fill([1, 2, 6, 5, 8, 6], BRICK);
    p.fill([0, 3, 2, 0, 5, 4], FENCE);
    for z in [2, 4] {
        p.fill([6, 3, z, 6, 5, z], FENCE);
    }
    for x in 1..=5 {
        p.fill([x, 2, 5, x, 7 - x, 5], BRICK);
    }
    p.fill([1, 7, 1, 5, 7, 4], BRICK);
    p.fill([6, 8, 2, 6, 8, 4], AIR);
    p.fill([2, 6, 0, 4, 8, 0], BRICK);
    p.fill([2, 5, 0, 4, 5, 0], FENCE);
    support(p, 6, 6);
}

fn throne(p: &mut Placement<'_>) {
    p.fill([0, 2, 0, 6, 7, 7], AIR);
    p.fill([1, 0, 0, 5, 1, 7], BRICK);
    for y in 2..=4 {
        p.fill([1, y, y - 1, 5, y, 7], BRICK);
    }
    for x in [1, 5] {
        p.fill([x, 2, 0, x, 4, 2], BRICK);
        p.fill([x, 5, 2, x, 5, 3], BRICK);
        p.set(x, 6, 3, FENCE);
    }
    for x in [0, 6] {
        p.fill([x, 5, 3, x, 5, 8], BRICK);
        p.fill([x, 6, 3, x, 6, 8], FENCE);
    }
    p.fill([1, 5, 8, 5, 5, 8], BRICK);
    p.fill([1, 6, 8, 5, 7, 8], FENCE);
    p.fill([2, 8, 8, 4, 8, 8], FENCE);
    p.set(3, 5, 5, MOB_SPAWNER);
    support(p, 6, 6);
}

fn corridor(p: &mut Placement<'_>, piece: NetherPiece) {
    p.fill([0, 0, 0, 4, 1, 4], BRICK);
    p.fill([0, 2, 0, 4, 5, 4], AIR);
    for x in [0, 4] {
        if piece.kind == Corridor5
            || (piece.kind == Corridor && x == 4)
            || (piece.kind == Corridor2 && x == 0)
        {
            p.fill([x, 2, 0, x, 5, 4], BRICK);
            for z in [1, 3] {
                p.fill([x, 3, z, x, 4, z], FENCE);
            }
        } else {
            for z in [0, 4] {
                p.fill([x, 2, z, x, 5, z], BRICK);
            }
        }
    }
    if matches!(piece.kind, Corridor | Corridor2) {
        p.fill([1, 2, 4, 3, 5, 4], BRICK);
        for x in [1, 3] {
            p.fill([x, 3, 4, x, 4, 4], FENCE);
        }
        let x = if piece.kind == Corridor { 3 } else { 1 };
        if piece.chest && p.contains(x, 2, 3) {
            let rolls = 2 + p.rng.next_int(4);
            if p.chest(x, 2, 3) {
                p.record_inventory(p.world(x, 2, 3), LootTableKind::NetherFortress, rolls, 0);
            }
        }
    }
    p.fill([0, 6, 0, 4, 6, 4], BRICK);
    support(p, 4, 4);
}

fn descending(p: &mut Placement<'_>) {
    for z in 0..=9 {
        let y = (7 - z).max(1);
        let roof = (y + 5).max(14 - z).min(13);
        p.fill([0, 0, z, 4, y, z], BRICK);
        p.fill([1, y + 1, z, 3, roof - 1, z], AIR);
        if z <= 6 {
            p.fill([1, y + 1, z, 3, y + 1, z], STAIR | p.stairs(2));
        }
        p.fill([0, roof, z, 4, roof, z], BRICK);
        for x in [0, 4] {
            p.fill([x, y + 1, z, x, roof - 1, z], BRICK);
            if z & 1 == 0 {
                p.fill([x, y + 2, z, x, y + 3, z], FENCE);
            }
        }
    }
    support(p, 4, 9);
}

fn balcony(p: &mut Placement<'_>) {
    p.fill([0, 0, 0, 8, 1, 8], BRICK);
    p.fill([0, 2, 0, 8, 5, 8], AIR);
    p.fill([0, 6, 0, 8, 6, 5], BRICK);
    p.fill([0, 2, 4, 8, 2, 8], BRICK);
    p.fill([0, 3, 8, 8, 3, 8], FENCE);
    for (x, a, edge) in [(0, 1, 0), (6, 6, 8)] {
        p.fill([x, 2, 0, x + 2, 5, 0], BRICK);
        p.fill([x + 1, 3, 0, x + 1, 4, 0], FENCE);
        p.fill([a, 1, 4, a + 1, 2, 4], AIR);
        p.fill([edge, 3, 6, edge, 3, 7], FENCE);
        p.fill([edge, 3, 4, edge, 5, 5], BRICK);
        p.fill([a, 3, 5, a + 1, 5, 5], BRICK);
        p.fill([x + 1, 4, 5, x + 1, 5, 5], FENCE);
    }
    support(p, 8, 5);
}

fn hall(p: &mut Placement<'_>, garden: bool) {
    p.fill([0, 3, 0, 12, 4, 12], BRICK);
    p.fill([0, 5, 0, 12, 13, 12], AIR);
    for outer in [0, 11] {
        p.fill([outer, 5, 0, outer + 1, 12, 12], BRICK);
        for x in [2, 8] {
            p.fill([x, 5, outer, x + 2, 12, outer + 1], BRICK);
        }
        p.fill([5, 9, outer, 7, 12, outer + 1], BRICK);
    }
    p.fill([2, 11, 2, 10, 12, 10], BRICK);
    if !garden {
        p.fill([5, 8, 0, 7, 8, 0], FENCE);
    }
    for outer in [0, 12] {
        for t in (1..=11).step_by(2) {
            p.fill([t, 10, outer, t, 11, outer], FENCE);
            p.fill([outer, 10, t, outer, 11, t], FENCE);
        }
        for t in 0..=12 {
            let state = if t & 1 == 1 { BRICK } else { FENCE };
            p.set(t, 13, outer, state);
            p.set(outer, 13, t, state);
        }
    }
    for x in [1, 11] {
        for z in [3, 5, 7, 9] {
            p.fill([x, 7, z, x, 8, z], FENCE);
        }
    }
    p.fill([4, 2, 0, 8, 2, 12], BRICK);
    p.fill([0, 2, 4, 12, 2, 8], BRICK);
    for a in [0, 9] {
        p.fill([4, 0, a, 8, 1, a + 3], BRICK);
        p.fill([a, 0, 4, a + 3, 1, 8], BRICK);
    }
    for x in 4..=8 {
        for z in [0, 1, 2, 10, 11, 12] {
            p.down(x, -1, z, BRICK);
            p.down(z, -1, x, BRICK);
        }
    }
    if !garden {
        p.fill([5, 5, 5, 7, 5, 7], BRICK);
        p.fill([6, 1, 6, 6, 4, 6], AIR);
        p.set(6, 0, 6, BRICK);
        p.set(6, 5, 6, FLOWING_LAVA);
        return;
    }
    let stair = STAIR | p.stairs(3);
    for i in 0..=6 {
        let z = i + 4;
        p.fill([5, 5 + i, z, 7, 5 + i, z], stair);
        if i >= 1 {
            p.fill([5, if z < 9 { 5 } else { 8 }, z, 7, i + 4, z], BRICK);
            p.fill([5, 6 + i, z, 7, 9 + i, z], AIR);
        }
    }
    p.fill([5, 12, 11, 7, 12, 11], stair);
    for x in [5, 7] {
        p.fill([x, 6, 7, x, 7, 7], FENCE);
    }
    p.fill([5, 13, 12, 7, 13, 12], AIR);
    for (a, edge, x, meta) in [(2, 2, 4, 1), (9, 10, 8, 0)] {
        for z in [2, 9] {
            p.fill([a, 5, z, a + 1, 5, z + 1], BRICK);
            p.fill([x, 5, z, x, 5, z + 1], STAIR | p.stairs(meta));
        }
        p.fill([edge, 5, 4, edge, 5, 8], BRICK);
    }
    for x in [3, 8] {
        p.fill([x, 4, 4, x + 1, 4, 8], SOUL_SAND);
        p.fill([x, 5, 4, x + 1, 5, 8], NETHER_WART);
    }
}
