//! WorldGenDungeons.generate, operating on the complete population window.
use super::super::overworld_structures::placement::roll_book;
use super::*;
use crate::interactions::is_material_solid;
use crate::loot_tables::roll_structure_inventory;
use gen_blocks::{
    AIR, CHEST_EAST, CHEST_NORTH, CHEST_SOUTH, CHEST_WEST, COBBLESTONE, MOB_SPAWNER,
    MOSSY_COBBLESTONE,
};

#[cfg(test)]
mod parity;

const HORIZONTAL: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
const FACING: [u16; 4] = [CHEST_NORTH, CHEST_EAST, CHEST_SOUTH, CHEST_WEST];

impl Patch<'_> {
    pub(super) fn dungeon(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32) -> bool {
        // ChunkProviderGenerate already drew the center. Even an invalid
        // height consumes exactly the two size draws before checking terrain.
        let rx = rng.next_int(2) + 2;
        let rz = rng.next_int(2) + 2;
        let (x0, x1) = (x - rx - 1, x + rx + 1);
        let (z0, z1) = (z - rz - 1, z + rz + 1);
        let edge = |i, j| i == x0 || i == x1 || j == z0 || j == z1;

        let mut openings = 0;
        for i in x0..=x1 {
            for j in z0..=z1 {
                if !is_material_solid(self.get(i, y - 1, j))
                    || !is_material_solid(self.get(i, y + 4, j))
                {
                    return false;
                }
                if edge(i, j) && self.get(i, y, j) == AIR && self.get(i, y + 1, j) == AIR {
                    openings += 1;
                }
            }
        }
        if !(1..=5).contains(&openings) {
            return false;
        }

        // Descending Y keeps the support test on the unmodified block below.
        // X then Z is significant for both the moss pattern and the next RNG call.
        for i in x0..=x1 {
            for h in (y - 1..=y + 3).rev() {
                for j in z0..=z1 {
                    let old = self.get(i, h, j);
                    let chest = blocks::block_id(old) == 54;
                    let interior = h != y - 1 && !edge(i, j);
                    if interior {
                        if !chest && old != AIR {
                            self.clear_dungeon_block(i, h, j, old);
                        }
                    } else if h >= 0 && !is_material_solid(self.get(i, h - 1, j)) {
                        if old != AIR {
                            self.clear_dungeon_block(i, h, j, old);
                        }
                    } else if !chest && is_material_solid(old) {
                        let block = if h == y - 1 && rng.next_int(4) != 0 {
                            MOSSY_COBBLESTONE
                        } else {
                            COBBLESTONE
                        };
                        self.replace_dungeon_block([i, h, j], old, block);
                    }
                }
            }
        }

        for _ in 0..2 {
            for _ in 0..3 {
                let i = x + rng.next_int(2 * rx + 1) - rx;
                let j = z + rng.next_int(2 * rz + 1) - rz;
                if self.get(i, y, j) != AIR {
                    continue;
                }
                let neighbors = HORIZONTAL.map(|(dx, dz)| self.get(i + dx, y, j + dz));
                if neighbors.iter().filter(|&&s| is_material_solid(s)).count() != 1 {
                    continue;
                }
                // BlockChest.correctFacing uses full blocks. An existing
                // chest counts as solid for the placement test but isn't full.
                let state = neighbors
                    .iter()
                    .position(|&s| full_block(s))
                    .map_or(CHEST_NORTH, |wall| FACING[wall ^ 2]);
                self.set(i, y, j, state);
                if let Some(side) = neighbors.iter().position(|&s| blocks::block_id(s) == 54) {
                    self.align_chest(i, y, j);
                    let (dx, dz) = HORIZONTAL[side];
                    self.align_chest(i + dx, y, j + dz);
                }

                // One enchanted-book entry is prepared for this chest, even
                // if none of its eight picks will eventually select the book.
                let seed = (rng.raw_state() ^ 0x5deece66d) as i64;
                roll_book(rng);
                let mut slots: [Option<LootItem>; 27] = std::array::from_fn(|_| None);
                roll_structure_inventory(LootTableKind::Dungeon, rng, 8, |item| {
                    let slot = usize::from(item.slot);
                    slots[slot] = Some(item);
                });
                self.chests
                    .push(([i, y, j], slots.into_iter().flatten().collect(), seed));
                break;
            }
        }

        self.replace_dungeon_block([x, y, z], self.get(x, y, z), MOB_SPAWNER);
        let mob = ["Skeleton", "Zombie", "Zombie", "Spider"][rng.next_int(4) as usize];
        self.spawners.push(([x, y, z], mob));
        true
    }

    /// Keep tile records in sync even for overlapping rooms and a chest
    /// overwritten by the spawner at the center.
    fn replace_dungeon_block(&mut self, pos: [i32; 3], old: u16, state: u16) {
        match blocks::block_id(old) {
            54 => self.chests.retain(|(p, _, _)| *p != pos),
            52 => self.spawners.retain(|(p, _)| *p != pos),
            _ => {}
        }
        self.set(pos[0], pos[1], pos[2], state);
    }

    fn clear_dungeon_block(&mut self, x: i32, y: i32, z: i32, old: u16) {
        self.replace_dungeon_block([x, y, z], old, AIR);
        // World.setBlockToAir notifies neighbors. An exposed static fluid
        // becomes its flowing equivalent immediately, preserving the level.
        const NEIGHBORS: [(i32, i32, i32); 6] = [
            (-1, 0, 0),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ];
        let mut pending = Vec::new();
        let mut origin = [x, y, z];
        loop {
            for (dx, dy, dz) in NEIGHBORS {
                let (i, h, j) = (origin[0] + dx, origin[1] + dy, origin[2] + dz);
                let state = self.get(i, h, j);
                let id = blocks::block_id(state);
                if matches!(id, 10 | 11)
                    && blocks::meta(state) <= 4
                    && NEIGHBORS.iter().any(|&(u, v, w)| {
                        v >= 0 && matches!(blocks::block_id(self.get(i + u, h + v, j + w)), 8 | 9)
                    })
                {
                    // BlockLiquid.checkForMixing ignores water below lava.
                    let cooled = if blocks::meta(state) == 0 {
                        gen_blocks::OBSIDIAN
                    } else {
                        COBBLESTONE
                    };
                    self.set(i, h, j, cooled);
                    pending.push([i, h, j]);
                } else if matches!(id, 9 | 11) {
                    self.set(i, h, j, state - 16);
                }
            }
            let Some(next) = pending.pop() else { break };
            origin = next;
        }
    }

    /// BlockChest.onBlockAdded realigns both halves of a double chest.
    fn align_chest(&mut self, x: i32, y: i32, z: i32) {
        let Some(side) = [0, 2, 3, 1].into_iter().find(|&side| {
            let (dx, dz) = HORIZONTAL[side];
            blocks::block_id(self.get(x + dx, y, z + dz)) == 54
        }) else {
            return;
        };
        let (dx, dz) = HORIZONTAL[side];
        let other = self.get(x + dx, y, z + dz);
        let (a, b) = if dx == 0 { (3, 1) } else { (0, 2) };
        let blocked = |side: usize| {
            let (u, v) = HORIZONTAL[side];
            full_block(self.get(x + u, y, z + v)) || full_block(self.get(x + u + dx, y, z + v + dz))
        };
        let (front, back) = (blocked(a), blocked(b));
        let facing = if front != back {
            if front { b } else { a }
        } else if other == FACING[a] {
            a
        } else {
            b
        };
        self.set(x, y, z, FACING[facing]);
    }
}
