//! Right-click block interaction classification, client-side state prediction,
//! and End Portal frame completion (PlayerControllerMP.onPlayerRightClick).

use valkyria_core::{BlockPos, Face};

use super::{
    face_from_horizontal_index, horizontal_facing_from_yaw, horizontal_index, is_normal_cube,
    is_pottable_item, mark_block_dirty, offset_pos, offset_pos_n, opposite_face, rotate_y_cw,
};
use crate::{ClientWorld, blocks};

// ============================================================================
// 1. Right-Click Block Interaction Classification & Client Prediction
// ============================================================================

/// Container GUI opened by right-clicking a container block in vanilla 1.8.9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContainerKind {
    Chest,
    TrappedChest,
    EnderChest,
    Workbench,
    Furnace,
    Anvil,
    EnchantingTable,
    BrewingStand,
    Dispenser,
    Dropper,
    Hopper,
    Beacon,
}

/// Exact vanilla 1.8.9 right-click block interaction classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockInteraction {
    /// Opens a server-backed container GUI (`S2DPacketOpenWindow`).
    OpenContainer(ContainerKind),
    /// Toggles one of the 6 wooden doors (`64`, `193..=197`), flipping bit `0x04` on the lower
    /// half and marking both halves dirty.
    ToggleDoor,
    /// Toggles a wooden trapdoor (`96`), flipping bit `0x04`.
    ToggleTrapdoor,
    /// Toggles one of the 6 fence gates (`107`, `183..=187`), flipping bit `0x04` and orienting
    /// away from the player when opening.
    ToggleFenceGate,
    /// Toggles a lever (`69`), flipping bit `0x08`.
    ToggleLever,
    /// Presses a stone (`77`) or wooden (`143`) button, setting bit `0x08`.
    PressButton,
    /// Cycles a redstone repeater (`93`, `94`) delay (`1 -> 2 -> 3 -> 4 -> 1` ticks).
    CycleRepeater,
    /// Toggles a redstone comparator (`149`, `150`) between compare and subtract mode (bit `0x04`).
    ToggleComparator,
    /// Tunes a note block (`25`) up by one semitone.
    TuneNoteBlock,
    /// Eats one slice of cake (`92`), incrementing bites `0..=6` or removing the cake on the 7th bite.
    EatCakeSlice,
    /// Attempts to sleep in a bed (`26`).
    SleepInBed,
    /// Toggles a daylight detector (`151` <-> `178`).
    ToggleDaylightDetector,
    /// Interacts with a jukebox (`84`): ejects record if playing (`meta != 0`), or inserts a held disc.
    UseJukebox,
    /// Interacts with a cauldron (`118`) (fill/empty water, wash leather/banner).
    UseCauldron,
    /// Teleports a dragon egg (`122`).
    TeleportDragonEgg,
    /// Opens the command block editor screen (`137`).
    OpenCommandBlock,
    /// Places a held pottable plant into a flower pot (`140`).
    UseFlowerPot,
    /// Ignites TNT (`46`) with flint & steel (`259`) or fire charge (`385`).
    IgniteTnt,
    /// Interacts with a fence (`85`, `113`, `188..=192`) for lead attachment (`BlockFence.onBlockActivated`).
    UseFence,
    /// Inserts an Eye of Ender (`381`) into an empty End Portal Frame (`120`, `(meta & 4) == 0`),
    /// matching vanilla 1.8.9 `ItemEnderEye.onItemUse` (runs even while sneaking!).
    InsertEnderEye,
    /// Interaction is blocked by vanilla rules (iron door `71`, iron trapdoor `167`, chest/ender
    /// chest with a solid normal cube directly above either half, or clicking a filled End Portal
    /// Frame `120` with an Eye of Ender `381` so the eye is not thrown into the air).
    Blocked,
    /// No block interaction occurs (sneaking with a held item, or non-interactive block): proceed
    /// to place block / use held item.
    PlaceBlock,
}

/// Vanilla 1.8.9 `BlockChest.isBelowSolidBlock` / `BlockChest.isBlocked`:
/// returns true if an opaque normal cube sits directly above `pos`, or (for normal/trapped chests)
/// directly above an adjacent double-chest partner of the same block ID.
pub fn is_chest_blocked(world: &ClientWorld, pos: BlockPos, block_id: u16) -> bool {
    if is_normal_cube(world.get_block(pos.x, pos.y + 1, pos.z)) {
        return true;
    }
    if block_id == 54 || block_id == 146 {
        for face in [Face::North, Face::South, Face::West, Face::East] {
            let neighbor_pos = offset_pos(pos, face);
            if blocks::block_id(world.get_block(neighbor_pos.x, neighbor_pos.y, neighbor_pos.z)) == block_id
                && is_normal_cube(world.get_block(neighbor_pos.x, neighbor_pos.y + 1, neighbor_pos.z))
            {
                return true;
            }
        }
    }
    false
}

/// Classifies a right-click on the block at `pos` with 1.8.9 `state = (id << 4) | meta`.
///
/// Matches vanilla 1.8.9 `PlayerControllerMP.onPlayerRightClick`:
/// - If `sneaking && held_item_id > 0`: bypasses block activation and returns
///   [`BlockInteraction::PlaceBlock`].
/// - If `sneaking && held_item_id <= 0` (empty hand): vanilla still activates interactive blocks.
/// - Chests (`54`), Trapped Chests (`146`), and Ender Chests (`130`) return
///   [`BlockInteraction::Blocked`] if obstructed by a solid normal cube above (including a double
///   chest's partner half).
/// - Iron Door (`71`) and Iron Trapdoor (`167`) return [`BlockInteraction::Blocked`].
#[cfg(test)]
pub(super) fn classify_block_interaction(
    world: &ClientWorld,
    pos: BlockPos,
    state: u16,
    sneaking: bool,
    held_item_id: i16,
) -> BlockInteraction {
    classify_block_interaction_with_damage(world, pos, state, sneaking, held_item_id, 0)
}

/// Exact vanilla 1.8.9 right-click block interaction classification with held item damage/metadata
/// (distinguishing Fern `31:2` from non-pottable tallgrass `31:0`/`31:1` for Flower Pots `140`).
pub fn classify_block_interaction_with_damage(
    world: &ClientWorld,
    pos: BlockPos,
    state: u16,
    sneaking: bool,
    held_item_id: i16,
    held_item_damage: i16,
) -> BlockInteraction {
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);

    // Exact vanilla 1.8.9 `PlayerControllerMP.onPlayerRightClick` + `ItemEnderEye.onItemUse` / `onItemRightClick`:
    // `BlockEndPortalFrame` (120) does NOT override `onBlockActivated` (`false`), so `ItemEnderEye.onItemUse`
    // runs EVEN WHEN SNEAKING!
    // - When `(meta & 4) == 0`: inserts the eye (`InsertEnderEye`) and sends C08 on the frame.
    // - When `(meta & 4) != 0`: `ItemEnderEye.onItemUse` returns `false`, and `ItemEnderEye.onItemRightClick`
    //   explicitly checks `getBlockState(mop.pos).getBlock() == Blocks.end_portal_frame` and returns early
    //   without throwing the eye (`Blocked`).
    if id == 120 && held_item_id == 381 {
        return if (meta & 4) == 0 {
            BlockInteraction::InsertEnderEye
        } else {
            BlockInteraction::Blocked
        };
    }

    // Exact vanilla 1.8.9 `ItemRecord.onItemUse`: inserting a music disc (`2256..=2267`) into an empty
    // Jukebox (`84`, `meta == 0`) runs via `Item.onItemUse` even while sneaking!
    if id == 84 && meta == 0 && (2256..=2267).contains(&held_item_id) {
        return BlockInteraction::UseJukebox;
    }

    if sneaking && held_item_id > 0 {
        return BlockInteraction::PlaceBlock;
    }

    match id {
        // Containers (with chest ceiling obstruction check)
        54 => {
            if is_chest_blocked(world, pos, 54) {
                BlockInteraction::Blocked
            } else {
                BlockInteraction::OpenContainer(ContainerKind::Chest)
            }
        }
        146 => {
            if is_chest_blocked(world, pos, 146) {
                BlockInteraction::Blocked
            } else {
                BlockInteraction::OpenContainer(ContainerKind::TrappedChest)
            }
        }
        130 => {
            if is_chest_blocked(world, pos, 130) {
                BlockInteraction::Blocked
            } else {
                BlockInteraction::OpenContainer(ContainerKind::EnderChest)
            }
        }
        58 => BlockInteraction::OpenContainer(ContainerKind::Workbench),
        61 | 62 => BlockInteraction::OpenContainer(ContainerKind::Furnace),
        145 => BlockInteraction::OpenContainer(ContainerKind::Anvil),
        116 => BlockInteraction::OpenContainer(ContainerKind::EnchantingTable),
        117 => BlockInteraction::OpenContainer(ContainerKind::BrewingStand),
        23 => BlockInteraction::OpenContainer(ContainerKind::Dispenser),
        158 => BlockInteraction::OpenContainer(ContainerKind::Dropper),
        154 => BlockInteraction::OpenContainer(ContainerKind::Hopper),
        138 => BlockInteraction::OpenContainer(ContainerKind::Beacon),

        // Doors: all 6 wooden doors toggle; iron door (`71`) returns `true` in 1.8.9 `BlockDoor.onBlockActivated`
        // (`BlockDoor.java:120, 127`) without toggling, consuming the right-click just like iron trapdoor (`167`).
        64 | 193..=197 => BlockInteraction::ToggleDoor,
        71 => BlockInteraction::Blocked,

        // Trapdoors: wooden trapdoor toggles, iron trapdoor is blocked (`BlockTrapDoor.onBlockActivated` returns `true`)
        96 => BlockInteraction::ToggleTrapdoor,
        167 => BlockInteraction::Blocked,

        // All 6 fence gates
        107 | 183..=187 => BlockInteraction::ToggleFenceGate,

        // Redstone controls
        69 => BlockInteraction::ToggleLever,
        77 | 143 => BlockInteraction::PressButton,
        93 | 94 => BlockInteraction::CycleRepeater,
        149 | 150 => BlockInteraction::ToggleComparator,
        151 | 178 => BlockInteraction::ToggleDaylightDetector,

        // Utility / special interactive blocks
        25 => BlockInteraction::TuneNoteBlock,
        92 => BlockInteraction::EatCakeSlice,
        26 => BlockInteraction::SleepInBed,
        84 => {
            if blocks::meta(state) != 0 || (2256..=2267).contains(&held_item_id) {
                BlockInteraction::UseJukebox
            } else {
                BlockInteraction::PlaceBlock
            }
        }
        118 => BlockInteraction::UseCauldron,
        122 => BlockInteraction::TeleportDragonEgg,
        137 => BlockInteraction::OpenCommandBlock,
        140 => {
            if is_pottable_item(held_item_id, held_item_damage) {
                BlockInteraction::UseFlowerPot
            } else {
                BlockInteraction::PlaceBlock
            }
        }
        46 => {
            if matches!(held_item_id, 259 | 385) {
                BlockInteraction::IgniteTnt
            } else {
                BlockInteraction::PlaceBlock
            }
        }
        85 | 113 | 188..=192 => BlockInteraction::UseFence,

        // Everything else falls through to item use / block placement
        _ => BlockInteraction::PlaceBlock,
    }
}

/// Classifies a right-click at `pos` and applies exact vanilla 1.8.9 client-side predicted world
/// state mutations (door/trapdoor/fence-gate/lever/button/repeater/comparator/cake/daylight
/// detector) directly to `world`.
///
/// For cake hunger/Creative gating (`BlockCake.eatCake` -> `player.canEat(false)`) and flower pot
/// fern metadata validation, prefer [`apply_block_interaction_with_player_state`].
///
/// Returns the classified [`BlockInteraction`].
#[cfg(test)]
pub(super) fn apply_block_interaction(
    world: &mut ClientWorld,
    pos: BlockPos,
    sneaking: bool,
    held_item_id: i16,
    player_yaw_deg: f32,
) -> BlockInteraction {
    apply_block_interaction_with_player_state(
        world,
        pos,
        sneaking,
        held_item_id,
        0,
        player_yaw_deg,
        true,
    )
}

/// Exact vanilla 1.8.9 right-click interaction classification and client-side prediction with
/// `held_item_damage` and `can_eat` (matching `EntityPlayer.canEat(false)`: `!is_creative && food_level < 20`).
pub fn apply_block_interaction_with_player_state(
    world: &mut ClientWorld,
    pos: BlockPos,
    sneaking: bool,
    held_item_id: i16,
    held_item_damage: i16,
    player_yaw_deg: f32,
    can_eat: bool,
) -> BlockInteraction {
    let state = world.get_block(pos.x, pos.y, pos.z);
    let action = classify_block_interaction_with_damage(
        world,
        pos,
        state,
        sneaking,
        held_item_id,
        held_item_damage,
    );
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);

    match action {
        BlockInteraction::ToggleDoor => {
            // Vanilla BlockDoor.onBlockActivated:
            // Upper half has bit 0x08; always flip bit 0x04 on the lower half and mark both halves dirty!
            let is_upper = (meta & 0x08) != 0;
            let lower_pos = if is_upper {
                BlockPos::new(pos.x, pos.y - 1, pos.z)
            } else {
                pos
            };
            let upper_pos = BlockPos::new(lower_pos.x, lower_pos.y + 1, lower_pos.z);

            let lower_state = world.get_block(lower_pos.x, lower_pos.y, lower_pos.z);
            if blocks::block_id(lower_state) == id {
                let lower_meta = blocks::meta(lower_state);
                let new_lower = (id << 4) | ((lower_meta ^ 0x04) as u16);
                world.apply_block_change(lower_pos.x, lower_pos.y, lower_pos.z, new_lower);
                mark_block_dirty(world, lower_pos);
                mark_block_dirty(world, upper_pos);
            }
        }
        BlockInteraction::ToggleTrapdoor => {
            let new_state = (id << 4) | ((meta ^ 0x04) as u16);
            world.apply_block_change(pos.x, pos.y, pos.z, new_state);
        }
        BlockInteraction::ToggleFenceGate => {
            // Vanilla BlockFenceGate.onBlockActivated:
            // - If open (bit 0x04 set): close it (clear bit 0x04), keeping facing.
            // - If closed: open it (set bit 0x04), and if current facing is opposite to player's
            //   horizontal facing, flip facing to player's horizontal facing so it opens away!
            let new_meta = if (meta & 0x04) != 0 {
                meta & !0x04
            } else {
                let player_facing = horizontal_facing_from_yaw(player_yaw_deg);
                let player_idx = horizontal_index(player_facing);
                let cur_idx = meta & 0x03;
                let facing_idx = if (cur_idx ^ 2) == player_idx {
                    player_idx
                } else {
                    cur_idx
                };
                (meta & 0x08) | 0x04 | facing_idx
            };
            let new_state = (id << 4) | (new_meta as u16);
            world.apply_block_change(pos.x, pos.y, pos.z, new_state);
        }
        BlockInteraction::ToggleLever => {
            let new_state = (id << 4) | ((meta ^ 0x08) as u16);
            world.apply_block_change(pos.x, pos.y, pos.z, new_state);
        }
        BlockInteraction::PressButton => {
            if (meta & 0x08) == 0 {
                let new_state = (id << 4) | ((meta | 0x08) as u16);
                world.apply_block_change(pos.x, pos.y, pos.z, new_state);
            }
        }
        BlockInteraction::CycleRepeater => {
            let next_delay = (((meta >> 2) + 1) & 0x03) << 2;
            let new_meta = (meta & 0x03) | next_delay;
            let new_state = (id << 4) | (new_meta as u16);
            world.apply_block_change(pos.x, pos.y, pos.z, new_state);
        }
        BlockInteraction::ToggleComparator => {
            let new_state = (id << 4) | ((meta ^ 0x04) as u16);
            world.apply_block_change(pos.x, pos.y, pos.z, new_state);
        }
        BlockInteraction::EatCakeSlice => {
            // Exact 1.8.9 BlockCake.eatCake: only eat if `player.canEat(false)` (not Creative and hunger < 20).
            if can_eat {
                if meta < 6 {
                    let new_state = (92u16 << 4) | ((meta + 1) as u16);
                    world.apply_block_change(pos.x, pos.y, pos.z, new_state);
                } else {
                    world.apply_block_change(pos.x, pos.y, pos.z, blocks::AIR);
                }
            }
        }
        BlockInteraction::ToggleDaylightDetector => {
            let toggled_id = if id == 151 { 178u16 } else { 151u16 };
            let new_state = (toggled_id << 4) | (meta as u16);
            world.apply_block_change(pos.x, pos.y, pos.z, new_state);
        }
        BlockInteraction::UseJukebox => {
            if meta != 0 {
                world.apply_block_change(pos.x, pos.y, pos.z, 84u16 << 4);
            }
        }
        BlockInteraction::IgniteTnt => {
            world.apply_block_change(pos.x, pos.y, pos.z, blocks::AIR);
        }
        BlockInteraction::InsertEnderEye => {
            // Exact vanilla 1.8.9 `ItemEnderEye.onItemUse`:
            // 1. Set `BlockEndPortalFrame.EYE = true` (`meta |= 4`)
            // 2. Check the 3x3 End Portal ring and fill all 9 interior blocks with `119` (`end_portal`)
            let new_state = (120u16 << 4) | ((meta | 0x04) as u16);
            world.apply_block_change(pos.x, pos.y, pos.z, new_state);
            try_complete_end_portal(world, pos);
        }
        BlockInteraction::OpenContainer(_)
        | BlockInteraction::TuneNoteBlock
        | BlockInteraction::SleepInBed
        | BlockInteraction::UseCauldron
        | BlockInteraction::TeleportDragonEgg
        | BlockInteraction::OpenCommandBlock
        | BlockInteraction::UseFlowerPot
        | BlockInteraction::UseFence
        | BlockInteraction::Blocked
        | BlockInteraction::PlaceBlock => {}
    }

    action
}

/// Exact vanilla 1.8.9 `ItemEnderEye.onItemUse` (lines 43–102) 3×3 End Portal ring validation and
/// activation.
///
/// Given a filled End Portal Frame (`120` with `(meta & 4) != 0`) at `frame_pos`, scans along
/// `facing.rotateY()` (`-2..=2`) to find the 3-block frame edge (`max_i == min_i + 2`), checks
/// that the opposite edge (`offset(facing, 4)`) and both perpendicular edges (`min_i - 1` and
/// `max_i + 1`, `d in 1..=3`) are all `end_portal_frame` (`120`) with `EYE == true` (`(meta & 4) != 0`),
/// and if complete fills all 9 interior blocks (`k in min_i..=max_i`, `d in 1..=3`) with
/// `Blocks.end_portal` (`119 << 4`).
///
/// Returns `true` if the 3×3 End Portal was completed and filled with `119` blocks.
pub fn try_complete_end_portal(world: &mut ClientWorld, frame_pos: BlockPos) -> bool {
    let state = world.get_block(frame_pos.x, frame_pos.y, frame_pos.z);
    if blocks::block_id(state) != 120 || (blocks::meta(state) & 0x04) == 0 {
        return false;
    }

    let clicked_facing_idx = blocks::meta(state) & 0x03;
    let facing = face_from_horizontal_index(clicked_facing_idx);
    let right = rotate_y_cw(facing);

    let mut min_i = 0i32;
    let mut max_i = 0i32;
    let mut found_first = false;
    let mut complete = true;

    for i in -2..=2 {
        let block_pos = offset_pos_n(frame_pos, right, i);
        let block_state = world.get_block(block_pos.x, block_pos.y, block_pos.z);
        if blocks::block_id(block_state) == 120 {
            if (blocks::meta(block_state) & 0x04) == 0 {
                complete = false;
                break;
            }
            max_i = i;
            if !found_first {
                min_i = i;
                found_first = true;
            }
        }
    }

    if !complete || max_i != min_i + 2 {
        return false;
    }

    // Ensure all 3 frames on the clicked edge (`min_i..=max_i`) are present with eyes and face `facing`.
    for k in min_i..=max_i {
        let block_pos = offset_pos_n(frame_pos, right, k);
        let block_state = world.get_block(block_pos.x, block_pos.y, block_pos.z);
        if blocks::block_id(block_state) != 120
            || (blocks::meta(block_state) & 0x04) == 0
            || (blocks::meta(block_state) & 0x03) != clicked_facing_idx
        {
            return false;
        }
    }

    // Opposite 3-frame edge: `frame_pos.offset(facing, 4).offset(right, k)` must face `opposite(facing)`.
    let opp_facing_idx = horizontal_index(opposite_face(facing));
    let opp_base = offset_pos_n(frame_pos, facing, 4);
    for k in min_i..=max_i {
        let block_pos = offset_pos_n(opp_base, right, k);
        let block_state = world.get_block(block_pos.x, block_pos.y, block_pos.z);
        if blocks::block_id(block_state) != 120
            || (blocks::meta(block_state) & 0x04) == 0
            || (blocks::meta(block_state) & 0x03) != opp_facing_idx
        {
            complete = false;
            break;
        }
    }

    if !complete {
        return false;
    }

    // Left (`k = min_i - 1`, faces `right`) and right (`k = max_i + 1`, faces `opposite(right)`) edges.
    let left_edge_facing = horizontal_index(right);
    let right_edge_facing = horizontal_index(opposite_face(right));
    let mut k = min_i - 1;
    while k <= max_i + 1 {
        let expected_facing = if k == min_i - 1 {
            left_edge_facing
        } else {
            right_edge_facing
        };
        let side_base = offset_pos_n(frame_pos, right, k);
        for d in 1..=3 {
            let block_pos = offset_pos_n(side_base, facing, d);
            let block_state = world.get_block(block_pos.x, block_pos.y, block_pos.z);
            if blocks::block_id(block_state) != 120
                || (blocks::meta(block_state) & 0x04) == 0
                || (blocks::meta(block_state) & 0x03) != expected_facing
            {
                complete = false;
                break;
            }
        }
        k += 4;
    }

    if !complete {
        return false;
    }

    // Fill the 3x3 interior with End Portal blocks (`119 << 4`).
    for k in min_i..=max_i {
        let row_base = offset_pos_n(frame_pos, right, k);
        for d in 1..=3 {
            let block_pos = offset_pos_n(row_base, facing, d);
            world.apply_block_change(block_pos.x, block_pos.y, block_pos.z, 119u16 << 4);
        }
    }

    true
}
