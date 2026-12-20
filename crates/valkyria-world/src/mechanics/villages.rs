//! Vanilla Minecraft 1.8.9 village doors, villager breeding, Iron Golem caps, and Zombie Sieges
//! (VillageCollection, Village, VillageSiege).

use valkyria_core::BlockPos;

#[cfg(test)]
use super::{SplitMix64, horizontal_offset};
#[cfg(test)]
use crate::blocks;

// ============================================================================
// 2. VillageCollection & VillageSiege
// ============================================================================

/// A validated wooden village door (`net.minecraft.village.VillageDoorInfo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VillageDoor {
    /// World coordinates of the door block.
    pub pos: BlockPos,
    /// Horizontal `[dx, dz]` unit vector pointing toward the roofed ("inside") side of the door.
    pub inside_dir: [i32; 2],
}

/// Snapshot of a vanilla 1.8.9 village (`net.minecraft.village.Village`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VillageState {
    pub center: BlockPos,
    pub radius: i32,
    pub doors: Vec<VillageDoor>,
    pub villager_count: usize,
    pub iron_golem_count: usize,
}

impl VillageState {
    /// Returns `true` if the village population is below the vanilla 1.8.9 breeding cap
    /// (`villager_count < (doors.len() as f32 * 0.35) as usize`, matching `EntityAIVillagerMate`).
    #[inline]
    pub fn can_breed_villager(&self) -> bool {
        self.villager_count < (self.doors.len() as f32 * 0.35) as usize
    }

    /// Returns `true` if the village can spawn an additional Iron Golem (`Village.tick`):
    /// requires at least 10 villagers, at least 21 valid doors, and fewer than `villager_count / 10`
    /// existing golems.
    #[inline]
    pub fn can_spawn_iron_golem(&self) -> bool {
        self.villager_count >= 10
            && self.doors.len() >= 21
            && self.iron_golem_count < self.villager_count / 10
    }

    /// Recomputes `center` (average door position) and `radius` (`max(32, sqrt(max_dist_sq) + 1)`)
    /// matching `Village.updateVillageRadiusAndCenter`.
    pub fn recompute_center_and_radius(&mut self) {
        let count = self.doors.len() as i64;
        if count == 0 {
            self.center = BlockPos::new(0, 0, 0);
            self.radius = 0;
            return;
        }
        let mut sx = 0i64;
        let mut sy = 0i64;
        let mut sz = 0i64;
        for d in &self.doors {
            sx += d.pos.x as i64;
            sy += d.pos.y as i64;
            sz += d.pos.z as i64;
        }
        self.center = BlockPos::new((sx / count) as i32, (sy / count) as i32, (sz / count) as i32);

        let mut max_dist_sq = 0i64;
        for d in &self.doors {
            let dx = (d.pos.x - self.center.x) as i64;
            let dy = (d.pos.y - self.center.y) as i64;
            let dz = (d.pos.z - self.center.z) as i64;
            let dist_sq = dx * dx + dy * dy + dz * dz;
            if dist_sq > max_dist_sq {
                max_dist_sq = dist_sq;
            }
        }
        let r = (max_dist_sq as f64).sqrt() as i32 + 1;
        self.radius = r.max(32);
    }
}

/// Returns `true` if `block_id` is a vanilla 1.8.9 wooden door (`64`, `193..=197`).
#[cfg(test)]
#[inline]
const fn is_wooden_door_id(block_id: u16) -> bool {
    block_id == 64 || (block_id >= 193 && block_id <= 197)
}

/// Exact vanilla 1.8.9 `VillageCollection.addToNewDoorsList` check.
///
/// Verifies that `pos` holds a wooden door (`64`, `193..=197`), extracts its facing from the
/// lower-half metadata (`BlockDoor.getFacing`), and counts sky-visible blocks up to 5 blocks out
/// along both sides of the doorway. If the two sides differ, returns `Some(VillageDoor)` with
/// `inside_dir` pointing toward the side with fewer sky-visible blocks (the roofed interior).
#[cfg(test)]
pub(super) fn is_valid_village_door<FBlock, FSky>(
    pos: BlockPos,
    mut get_block: FBlock,
    mut can_see_sky: FSky,
) -> Option<VillageDoor>
where
    FBlock: FnMut(BlockPos) -> u16,
    FSky: FnMut(BlockPos) -> bool,
{
    let state = get_block(pos);
    let id = blocks::block_id(state);
    if !is_wooden_door_id(id) {
        return None;
    }

    let meta = blocks::meta(state);
    // BlockDoor.combineMetadata: if upper half (bit 3 set), read facing from lower half at y - 1.
    let lower_meta = if (meta & 8) != 0 {
        let lower_state = get_block(BlockPos::new(pos.x, pos.y - 1, pos.z));
        if is_wooden_door_id(blocks::block_id(lower_state)) {
            blocks::meta(lower_state)
        } else {
            meta
        }
    } else {
        meta
    };

    // BlockDoor.getFacing(meta) = EnumFacing.getHorizontal(meta & 3).rotateYCCW().
    // Horizontal indices: 0=S -> E(+1,0), 1=W -> S(0,+1), 2=N -> W(-1,0), 3=E -> N(0,-1).
    let dir_a = horizontal_offset((lower_meta.wrapping_add(3)) & 3);
    let dir_b = [-dir_a[0], -dir_a[1]];

    let mut sky_a = 0u32;
    let mut sky_b = 0u32;
    for dist in 1..=5 {
        if can_see_sky(BlockPos::new(pos.x + dir_a[0] * dist, pos.y, pos.z + dir_a[1] * dist)) {
            sky_a += 1;
        }
        if can_see_sky(BlockPos::new(pos.x + dir_b[0] * dist, pos.y, pos.z + dir_b[1] * dist)) {
            sky_b += 1;
        }
    }

    if sky_a == sky_b {
        return None;
    }

    let inside_dir = if sky_a < sky_b { dir_a } else { dir_b };
    Some(VillageDoor { pos, inside_dir })
}

/// Vanilla 1.8.9 `VillageSiege` trigger check.
///
/// Returns `true` only during the midnight window (`18000..=18200` modulo `24000`), when the
/// village has at least `10` doors and at least `20` villagers, and the nightly `10%` roll
/// succeeds.
#[cfg(test)]
#[inline]
pub(super) fn should_trigger_village_siege(
    time_of_day: i64,
    village: &VillageState,
    rng_seed: u64,
) -> bool {
    let day_tick = time_of_day.rem_euclid(24_000);
    if !(18_000..=18_200).contains(&day_tick) {
        return false;
    }
    if village.doors.len() < 10 || village.villager_count < 20 {
        return false;
    }
    let mut rng = SplitMix64::new(rng_seed);
    (rng.next_u64() % 10) == 0
}
