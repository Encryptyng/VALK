//! Vanilla Minecraft 1.8.9 simulation mechanics:
//!
//! - [spawning]: Natural mob spawning & despawning (SpawnerAnimals, EnumCreatureType, EntityLiving::despawnEntity)
//! - [structures]: Deterministic structure bounds (Ocean Monument, Witch Hut, Nether Fortress)
//! - [illages]: Village doors, breeding caps, Iron Golem caps & Zombie Sieges (VillageCollection, Village, VillageSiege)
//! - [eacons]: Canonical beacon beam segment re-export (TileEntityBeacon.BeamSegment)
//! - [lock_mechanics]: Dragon Egg teleport, Fire table, Farmland hydration, Weighted plates,
//!   Tripwire circuits, Anvil damage, Flower Pots, Cake, Repeater locking & Name Tag Easter eggs.
//!
//! All world-querying helpers take generic block / light / sky closures so they plug directly
//! into either IntegratedServer or ClientWorld with zero coupling.

pub mod beacons;
pub mod block_mechanics;
pub mod spawning;
pub mod structures;
pub mod villages;

#[cfg(test)]
mod tests;

pub use beacons::*;
pub use block_mechanics::*;
pub use spawning::*;
pub use structures::*;
pub use villages::*;
// ============================================================================
// Internal Deterministic SplitMix64 PRNG
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    #[inline]
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    #[inline]
    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            0
        } else {
            (self.next_u64() % (bound as u64)) as usize
        }
    }

    #[inline]
    fn next_i32(&mut self, bound: i32) -> i32 {
        if bound <= 1 {
            0
        } else {
            (self.next_u64() % (bound as u64)) as i32
        }
    }

    #[inline]
    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }
}

/// Horizontal facing offsets matching vanilla 1.8.9 `EnumFacing.HORIZONTALS` (`meta & 3`):
/// - `0` = South (`+Z`)
/// - `1` = West  (`-X`)
/// - `2` = North (`-Z`)
/// - `3` = East  (`+X`)
#[inline]
const fn horizontal_offset(horizontal_idx: u8) -> [i32; 2] {
    match horizontal_idx & 3 {
        0 => [0, 1],  // South
        1 => [-1, 0], // West
        2 => [0, -1], // North
        _ => [1, 0],  // East
    }
}
