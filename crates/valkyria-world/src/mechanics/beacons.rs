//! Canonical beacon beam segment re-export (TileEntityBeacon.updateSegmentColors).

pub use crate::tile_entity_store::BeaconBeamSegment;

/// Test helper exercising the canonical [crate::tile_entity_store::TileEntityStore::compute_beacon_segments_with]
/// scanner over an arbitrary block closure.
#[cfg(test)]
pub(super) fn compute_beacon_beam_segments<FBlock>(
    beacon_pos: valkyria_core::BlockPos,
    get_block: FBlock,
) -> Vec<BeaconBeamSegment>
where
    FBlock: FnMut(valkyria_core::BlockPos) -> u16,
{
    crate::tile_entity_store::TileEntityStore::compute_beacon_segments_with(beacon_pos, get_block).1
}