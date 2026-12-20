//! Complete Minecraft 1.8.9 client-side block interactions, placement metadata calculation,
//! and environmental block contact effects.
//!
//! - [lock_use]: Right-click block interaction classification, client prediction & End Portal completion
//! - [placement]: Exact 1.8.9 placement metadata, rail curve/slope solver & entity collision checks
//!
//! Matches vanilla 1.8.9 decompiled sources (PlayerControllerMP, ItemInWorldManager,
//! BlockDoor, BlockTrapDoor, BlockFenceGate, BlockLever, BlockButton, BlockRedstoneDiode,
//! BlockStairs, BlockSlab, BlockRailBase, BlockPistonBase, Entity.doBlockCollisions).

pub mod block_use;
pub mod placement;

#[cfg(test)]
mod tests;

pub use block_use::*;
pub use placement::*;

use valkyria_core::{BlockPos, ChunkPos, Face, jmath};
#[cfg(test)]
use valkyria_physics::Aabb;

use crate::{BlockShape, ClientWorld, block_props, blocks};

/// Vanilla 1.8.9 Soul Sand horizontal velocity multiplier (`BlockSoulSand.onEntityCollidedWithBlock`).
pub const SOUL_SAND_SPEED_MULTIPLIER: f64 = 0.4;

/// Vanilla 1.8.9 Cobweb horizontal velocity multiplier (`Entity.moveEntity` when `isInWeb`).
pub const COBWEB_HORIZONTAL_MULTIPLIER: f64 = 0.25;

/// Vanilla 1.8.9 Cobweb vertical velocity multiplier (`Entity.moveEntity` when `isInWeb`).
pub const COBWEB_VERTICAL_MULTIPLIER: f64 = 0.05;

/// Vanilla 1.8.9 Cactus contact damage (`BlockCactus.onEntityCollidedWithBlock`: `1.0F`).
pub const CACTUS_DAMAGE: f32 = 1.0;

/// Vanilla 1.8.9 Fire direct contact damage (`Entity.dealFireDamage(1)`).
pub const FIRE_DAMAGE: f32 = 1.0;

/// Vanilla 1.8.9 Lava direct contact damage (`Entity.setOnFireFromLava`: `4.0F`).
pub const LAVA_DAMAGE: f32 = 4.0;

/// Vanilla 1.8.9 Fire ignition duration in ticks (`setFire(8)` = 160 ticks).
pub const FIRE_IGNITION_TICKS: u16 = 160;

/// Vanilla 1.8.9 Lava ignition duration in ticks (`setFire(15)` = 300 ticks).
pub const LAVA_IGNITION_TICKS: u16 = 300;

// ============================================================================
// Direction & Block Classification Helpers
// ============================================================================

/// Returns true if `state` is a vanilla 1.8.9 `Block.isNormalCube()`
/// (`blockMaterial.isOpaque() && isFullCube() && !canProvidePower()`).
#[inline]
pub const fn is_normal_cube(state: u16) -> bool {
    let id = blocks::block_id(state);
    if matches!(id, 46 | 89 | 152 | 169) {
        // TNT (Material.tnt), Glowstone/SeaLantern (Material.glass), Redstone Block (canProvidePower)
        return false;
    }
    if matches!(id, 52 | 120 | 165 | 166) {
        // Mob Spawner (52), End Portal Frame (120), Slime (165), Barrier (166): `blockMaterial.isOpaque() && isFullCube() && !canProvidePower()`
        return true;
    }
    let props = block_props(state);
    props.opaque && matches!(props.shape, BlockShape::FullCube)
}

/// Exact vanilla 1.8.9 `World.doesBlockHaveSolidTopSurface(IBlockAccess, BlockPos)` (`World.java:1694-1708`).
#[inline]
pub const fn has_solid_top_surface(state: u16) -> bool {
    if is_normal_cube(state) {
        return true;
    }
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);
    match id {
        // Material.isOpaque() && isFullCube() blocks excluded from isNormalCube() or non-opaque renderers:
        // Mob Spawner (52), End Portal Frame (120), Redstone Block (152), Slime Block (165), Barrier (166).
        52 | 120 | 152 | 165 | 166 => true,
        // Hopper always has a solid top surface
        154 => true,
        // Snow layers: ONLY LAYERS == 7 (meta == 6), NOT 8 layers (meta == 7)! (World.java:1706)
        78 => (meta & 7) == 6,
        // Top single slabs
        _ if crate::block_registry::is_single_slab_id(id) => (meta & 8) != 0,
        // Upside-down stairs (top half)
        _ if crate::block_registry::is_stairs_id(id) => (meta & 4) != 0,
        _ => false,
    }
}

/// Vanilla 1.8.9 `Material.isSolid()` for a block state (used by `ItemSkull.onItemUse` etc.).
#[inline]
pub const fn is_material_solid(state: u16) -> bool {
    let id = blocks::block_id(state);
    if id == 0 || id >= crate::BLOCK_ID_COUNT as u16 {
        return false;
    }
    !matches!(
        id,
        0 | 6
            | 8..=11
            | 27
            | 28
            | 31
            | 32
            | 37..=40
            | 50
            | 51
            | 55
            | 59
            | 65
            | 66
            | 69
            | 75..=78
            | 83
            | 90
            | 93
            | 94
            | 104..=106
            | 111
            | 115
            | 119
            | 127
            | 131
            | 132
            | 140..=144
            | 149
            | 150
            | 157
            | 171
            | 175
    )
}

/// Vanilla 1.8.9 `Material.blocksMovement()` for a block state (used by `BlockVine.canPlaceOn`).
#[inline]
pub const fn is_material_blocks_movement(state: u16) -> bool {
    let id = blocks::block_id(state);
    id != 30 && is_material_solid(state)
}

/// Vanilla 1.8.9 `Material.circuits` block classification (`World.canBlockBePlaced`, `World.java:2043-2045`):
/// Rails (`27, 28, 66, 157`), Torches (`50, 75, 76`), Redstone Wire (`55`), Ladder (`65`), Lever (`69`),
/// Buttons (`77, 143`), Repeaters/Comparators (`93, 94, 149, 150`), Tripwire Hook/Wire (`131, 132`),
/// Flower Pot (`140`), and Skull (`144`). Anvils (`145`) may replace `Material.circuits` blocks on placement.
#[inline]
pub const fn is_material_circuits(state: u16) -> bool {
    matches!(
        blocks::block_id(state),
        27 | 28
            | 50
            | 55
            | 65
            | 66
            | 69
            | 75
            | 76
            | 77
            | 93
            | 94
            | 131
            | 132
            | 140
            | 143
            | 144
            | 149
            | 150
            | 157
    )
}

/// Vanilla 1.8.9 `BlockFlowerPot.canNotContain(Block, int)`: returns true if `(item_id, item_damage)`
/// can be placed in an empty flower pot (only Fern `31:2`, NOT deadbush/tallgrass `31:0`/`31:1`).
#[inline]
pub const fn is_pottable_item(item_id: i16, item_damage: i16) -> bool {
    matches!(item_id, 6 | 32 | 37 | 38 | 39 | 40 | 81) || (item_id == 31 && item_damage == 2)
}

/// Vanilla 1.8.9 `EntityPlayer.canEat(false)` for `BlockCake.eatCake`:
/// players can eat cake only when not in Creative (invulnerable) and hunger `< 20`.
#[cfg(test)]
#[inline]
const fn player_can_eat_cake(food_level: i32, is_creative: bool) -> bool {
    !is_creative && food_level < 20
}

/// Vanilla 1.8.9 `BlockTorch.canPlaceOn` (floor support for torches & redstone torches).
/// Vanilla 1.8.9 `BlockTorch.canPlaceOn`: solid top surface, glass, fence, or cobblestone wall.
#[inline]
pub const fn can_place_torch_on(state: u16) -> bool {
    if has_solid_top_surface(state) {
        return true;
    }
    let id = blocks::block_id(state);
    crate::block_registry::is_wood_fence_id(id) || matches!(id, 20 | 95 | 113 | 139)
}

/// Vanilla 1.8.9 `BlockButton.func_181088_a` / `BlockLever.func_181090_a`.
#[inline]
fn can_attach_button_or_lever(world: &ClientWorld, place_pos: BlockPos, support_dir: Face) -> bool {
    let support = offset_pos(place_pos, support_dir);
    let state = world.get_block(support.x, support.y, support.z);
    if support_dir == Face::Down {
        has_solid_top_surface(state)
    } else {
        is_normal_cube(state)
    }
}

/// Vanilla 1.8.9 `BlockTrapDoor.isValidSupportBlock`.
#[inline]
const fn is_valid_trapdoor_support(state: u16) -> bool {
    if is_normal_cube(state) {
        return true;
    }
    let id = blocks::block_id(state);
    // Exact `BlockTrapDoor.isValidSupportBlock`: also accepts Glowstone (89), Redstone Block (152), Slabs, Stairs!
    matches!(id, 43 | 44 | 89 | 125 | 126 | 152 | 181 | 182) || is_stairs(id)
}

/// Vanilla 1.8.9 `BlockVine.canPlaceOn` (`isFullCube() && blockMaterial.blocksMovement()`).
#[inline]
pub const fn can_place_vine_on(state: u16) -> bool {
    let id = blocks::block_id(state);
    if matches!(id, 20 | 29 | 33 | 78 | 95 | 138) {
        return false;
    }
    let props = block_props(state);
    matches!(props.shape, BlockShape::FullCube) && is_material_blocks_movement(state)
}

/// Vanilla 1.8.9 `BlockTorch.canPlaceAt(World, BlockPos, EnumFacing)`.
#[inline]
fn can_place_torch_at(world: &ClientWorld, place_pos: BlockPos, face: Face) -> bool {
    let support = offset_pos(place_pos, opposite_face(face));
    let state = world.get_block(support.x, support.y, support.z);
    match face {
        Face::Up => can_place_torch_on(state),
        Face::North | Face::South | Face::West | Face::East => is_normal_cube(state),
        Face::Down => false,
    }
}

/// Returns true if `state` can be replaced by a newly placed block in vanilla 1.8.9:
/// - Air (`0`)
/// - Liquids (`8..=11`: flowing/still water & lava)
/// - Fire (`51`)
/// - Replaceable plants & vines (`31` tallgrass, `32` dead bush, `106` vines)
/// - Snow layer with 1 layer (`78`, `meta & 7 == 0`)
/// - Lower half of Double Tallgrass (`175`, meta `2`) or Large Fern (`175`, meta `3`)
///
/// For position-aware checks (e.g., upper half of Double Tallgrass / Large Fern), see
/// [`is_replaceable_at`].
#[inline]
pub const fn is_replaceable(state: u16) -> bool {
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);
    match id {
        // Air
        0 => true,
        // Liquids (flowing/still water & lava)
        8 | 9 | 10 | 11 => true,
        // Fire
        51 => true,
        // Tallgrass, dead bush, vines
        31 | 32 | 106 => true,
        // 1-layer snow (LAYERS == 1 -> meta == 0)
        78 => (meta & 7) == 0,
        // Double plant lower half: 2 = Double Tallgrass, 3 = Large Fern
        175 => (meta & 8) == 0 && matches!(meta & 7, 2 | 3),
        _ => false,
    }
}

/// World-aware vanilla 1.8.9 `Block.isReplaceable(World, BlockPos)`.
///
/// Identical to [`is_replaceable`] except upper halves of Double Plants (`175` with `meta & 8 != 0`)
/// inspect the lower half at `(pos.x, pos.y - 1, pos.z)` for Double Tallgrass (`2`) or Large Fern (`3`),
/// matching `BlockDoublePlant.isReplaceable`.
#[inline]
pub fn is_replaceable_at(world: &ClientWorld, pos: BlockPos) -> bool {
    let state = world.get_block(pos.x, pos.y, pos.z);
    if blocks::block_id(state) == 175 && (blocks::meta(state) & 8) != 0 {
        let lower = world.get_block(pos.x, pos.y - 1, pos.z);
        return blocks::block_id(lower) == 175 && matches!(blocks::meta(lower) & 7, 2 | 3);
    }
    is_replaceable(state)
}

/// Returns true if `id` is one of the 6 vanilla 1.8.9 wooden doors (`64`, `193..=197`).
#[inline]
pub const fn is_wooden_door(id: u16) -> bool {
    crate::block_registry::is_wooden_door_id(id)
}

/// Returns true if `id` is any vanilla 1.8.9 door (all 6 wooden doors + iron door `71`).
#[inline]
pub const fn is_door(id: u16) -> bool {
    crate::block_registry::is_door_id(id)
}

/// Returns true if `id` is one of the 13 vanilla 1.8.9 stair blocks.
#[inline]
pub const fn is_stairs(id: u16) -> bool {
    crate::block_registry::is_stairs_id(id)
}

/// Opposite cardinal face (`EnumFacing.getOpposite()`).
#[inline]
pub const fn opposite_face(face: Face) -> Face {
    match face {
        Face::Down => Face::Up,
        Face::Up => Face::Down,
        Face::North => Face::South,
        Face::South => Face::North,
        Face::West => Face::East,
        Face::East => Face::West,
    }
}

/// Clockwise rotation around +Y (`EnumFacing.rotateY()`: N -> E -> S -> W -> N).
#[inline]
pub const fn rotate_y_cw(face: Face) -> Face {
    match face {
        Face::North => Face::East,
        Face::East => Face::South,
        Face::South => Face::West,
        Face::West => Face::North,
        other => other,
    }
}

/// Counter-clockwise rotation around +Y (`EnumFacing.rotateYCCW()`: N -> W -> S -> E -> N).
#[inline]
pub const fn rotate_y_ccw(face: Face) -> Face {
    match face {
        Face::North => Face::West,
        Face::West => Face::South,
        Face::South => Face::East,
        Face::East => Face::North,
        other => other,
    }
}

/// Vanilla 1.8.9 `EnumFacing.getHorizontalIndex()` (`South=0, West=1, North=2, East=3`).
#[inline]
pub const fn horizontal_index(face: Face) -> u8 {
    match face {
        Face::South => 0,
        Face::West => 1,
        Face::North => 2,
        Face::East => 3,
        _ => 0,
    }
}

/// Vanilla 1.8.9 `EnumFacing.getHorizontal(int)` (`0=South, 1=West, 2=North, 3=East`).
#[inline]
pub const fn face_from_horizontal_index(idx: u8) -> Face {
    match idx & 3 {
        0 => Face::South,
        1 => Face::West,
        2 => Face::North,
        _ => Face::East,
    }
}

/// Vanilla 1.8.9 `Entity.getHorizontalFacing()` from `rotationYaw` in degrees:
/// `MathHelper.floor_double((double)(yaw * 4.0F / 360.0F) + 0.5D) & 3`.
///
/// - `0°` -> `Face::South` (`+Z`)
/// - `90°` -> `Face::West` (`-X`)
/// - `180°` / `-180°` -> `Face::North` (`-Z`)
/// - `270°` / `-90°` -> `Face::East` (`+X`)
#[inline]
pub fn horizontal_facing_from_yaw(player_yaw_deg: f32) -> Face {
    let idx = (jmath::floor_double(((player_yaw_deg * 4.0f32 / 360.0f32) as f64) + 0.5) & 3) as u8;
    face_from_horizontal_index(idx)
}

/// Vanilla 1.8.9 16-direction standing sign/banner rotation from `rotationYaw`:
/// `MathHelper.floor_double((double)((yaw + 180.0F) * 16.0F / 360.0F) + 0.5D) & 15`.
#[inline]
pub fn sign_rotation_from_yaw(player_yaw_deg: f32) -> u8 {
    (jmath::floor_double((((player_yaw_deg + 180.0f32) * 16.0f32 / 360.0f32) as f64) + 0.5) & 15)
        as u8
}

/// Vanilla 1.8.9 floor skull 16-direction rotation from `rotationYaw` (`ItemSkull.java:55`):
/// `MathHelper.floor_double((double)(yaw * 16.0F / 360.0F) + 0.5D) & 15` (no `+180`).
#[cfg(test)]
#[inline]
fn compute_skull_rotation(player_yaw: f32) -> u8 {
    (jmath::floor_double(((player_yaw * 16.0f32 / 360.0f32) as f64) + 0.5) & 15) as u8
}

/// Offset a `BlockPos` by one block in direction `face`.
#[inline]
pub const fn offset_pos(pos: BlockPos, face: Face) -> BlockPos {
    let [dx, dy, dz] = face.normal();
    BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)
}

/// Offset a `BlockPos` by `n` blocks in direction `face` (`BlockPos.offset(EnumFacing, int)`).
#[inline]
pub const fn offset_pos_n(pos: BlockPos, face: Face, n: i32) -> BlockPos {
    let [dx, dy, dz] = face.normal();
    BlockPos::new(pos.x + dx * n, pos.y + dy * n, pos.z + dz * n)
}

/// Helper to mark a single world block's chunk section (and owning chunk) dirty even if its
/// raw `u16` state did not change (used to force remeshing of a door's upper half).
fn mark_block_dirty(world: &mut ClientWorld, pos: BlockPos) {
    if !(0..256).contains(&pos.y) {
        return;
    }
    let cp = ChunkPos::new(pos.x >> 4, pos.z >> 4);
    if let Some(col) = world.chunks.get_mut(&cp) {
        if let Some(sec) = &mut col.sections[(pos.y >> 4) as usize] {
            sec.dirty = true;
        }
        col.dirty = true;
        col.bump_version();
        world.dirty_chunks.insert(cp);
        world.bump_content_version();
    }
    let lx = pos.x & 15;
    let lz = pos.z & 15;
    if lx == 0 {
        let ncp = ChunkPos::new(cp.x - 1, cp.z);
        if let Some(col) = world.chunks.get_mut(&ncp) {
            col.dirty = true;
            world.dirty_chunks.insert(ncp);
        }
    } else if lx == 15 {
        let ncp = ChunkPos::new(cp.x + 1, cp.z);
        if let Some(col) = world.chunks.get_mut(&ncp) {
            col.dirty = true;
            world.dirty_chunks.insert(ncp);
        }
    }
    if lz == 0 {
        let ncp = ChunkPos::new(cp.x, cp.z - 1);
        if let Some(col) = world.chunks.get_mut(&ncp) {
            col.dirty = true;
            world.dirty_chunks.insert(ncp);
        }
    } else if lz == 15 {
        let ncp = ChunkPos::new(cp.x, cp.z + 1);
        if let Some(col) = world.chunks.get_mut(&ncp) {
            col.dirty = true;
            world.dirty_chunks.insert(ncp);
        }
    }
}

// ============================================================================
// 3. Environmental Block Effects (`block_contact_effect`)
// ============================================================================

/// Aggregated vanilla 1.8.9 environmental effects for all blocks contacting an entity AABB.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockContactEffect {
    /// Cactus contact damage (`1.0` when contacting block `81`, else `0.0`).
    pub cactus_damage: f32,
    /// True if overlapping fire (`51`).
    pub in_fire: bool,
    /// True if overlapping lava (`10`, `11`).
    pub in_lava: bool,
    /// Direct fire/lava damage (`4.0` in lava, `1.0` in fire, `0.0` otherwise).
    pub burn_damage: f32,
    /// Ignition timer in ticks (`300` for lava, `160` for fire, `0` otherwise).
    pub fire_ignition_ticks: u16,
    /// True if overlapping cobweb (`30`).
    pub in_cobweb: bool,
    /// True if overlapping soul sand (`88`) (`0.4x` horizontal slowdown).
    pub on_soul_sand: bool,
    /// Combined horizontal speed multiplier (`1.0` normal, `0.4` soul sand, `0.25` cobweb, `0.1` both).
    pub horizontal_speed_multiplier: f64,
    /// Vertical speed multiplier (`1.0` normal, `0.05` cobweb).
    pub vertical_speed_multiplier: f64,
    /// True if resting on or overlapping a slime block (`165`).
    pub on_slime: bool,
    /// Bounce vertical velocity (`Some(-motion_y)`) when landing on slime (`!sneaking && motion_y < 0.0`).
    pub slime_bounce_motion_y: Option<f64>,
    /// True if overlapping a Nether portal (`90`).
    pub in_nether_portal: bool,
    /// True if overlapping an End portal (`119`).
    pub in_end_portal: bool,
    /// All pressure plates (`70`, `72`, `147`, `148`) whose sensitive AABB intersects the entity.
    pub pressure_plates: Vec<BlockPos>,
    /// All tripwire blocks (`132`) whose detection box intersects the entity.
    pub tripwires: Vec<BlockPos>,
}

impl Default for BlockContactEffect {
    fn default() -> Self {
        Self {
            cactus_damage: 0.0,
            in_fire: false,
            in_lava: false,
            burn_damage: 0.0,
            fire_ignition_ticks: 0,
            in_cobweb: false,
            on_soul_sand: false,
            horizontal_speed_multiplier: 1.0,
            vertical_speed_multiplier: 1.0,
            on_slime: false,
            slime_bounce_motion_y: None,
            in_nether_portal: false,
            in_end_portal: false,
            pressure_plates: Vec::new(),
            tripwires: Vec::new(),
        }
    }
}

impl BlockContactEffect {
    #[inline]
    pub fn is_ignited(&self) -> bool {
        self.fire_ignition_ticks > 0
    }

    #[inline]
    pub fn triggers_pressure_plate(&self) -> bool {
        !self.pressure_plates.is_empty()
    }

    #[inline]
    pub fn triggers_tripwire(&self) -> bool {
        !self.tripwires.is_empty()
    }

    #[inline]
    pub fn has_any_effect(&self) -> bool {
        self.cactus_damage > 0.0
            || self.in_fire
            || self.in_lava
            || self.in_cobweb
            || self.on_soul_sand
            || self.on_slime
            || self.in_nether_portal
            || self.in_end_portal
            || !self.pressure_plates.is_empty()
            || !self.tripwires.is_empty()
    }
}

/// Evaluates all vanilla 1.8.9 environmental block contact effects for `entity_aabb`.
///
/// Mirrors `Entity.doBlockCollisions()` (scanning `[min + 0.001 .. max - 0.001]`):
/// - **Cactus (`81`)**: `cactus_damage = 1.0`
/// - **Fire (`51`)**: `in_fire = true`, `burn_damage >= 1.0`, `fire_ignition_ticks >= 160`
/// - **Lava (`10`, `11`)**: `in_lava = true`, `burn_damage = 4.0`, `fire_ignition_ticks = 300`
/// - **Cobweb (`30`)**: `in_cobweb = true` (`0.25x` horizontal, `0.05x` vertical)
/// - **Soul Sand (`88`)**: `on_soul_sand = true` (`0.4x` horizontal slowdown)
/// - **Slime Block (`165`)**: checks overlapping cells AND the supporting block directly under the
///   entity's feet (`floor(min_y - 0.001)`). Sets `on_slime = true` and `slime_bounce_motion_y = Some(-motion_y)`
///   when `!sneaking && motion_y < 0.0`.
/// - **Nether Portal (`90`)** / **End Portal (`119`)**: sets `in_nether_portal` / `in_end_portal`
/// - **Pressure Plates (`70`, `72`, `147`, `148`)**: intersects vanilla sensitive AABB
///   `[x + 0.125, y, z + 0.125] .. [x + 0.875, y + 0.25, z + 0.875]`
/// - **Tripwire (`132`)**: intersects tripwire detection AABB
///   `[x, y, z] .. [x + 1.0, y + 0.5, z + 1.0]`
#[cfg(test)]
fn block_contact_effect(
    world: &ClientWorld,
    entity_aabb: Aabb,
    motion_y: f64,
    sneaking: bool,
) -> BlockContactEffect {
    let mut eff = BlockContactEffect::default();

    let min_x = jmath::floor_double(entity_aabb.min_x + 0.001);
    let min_y = jmath::floor_double(entity_aabb.min_y + 0.001);
    let min_z = jmath::floor_double(entity_aabb.min_z + 0.001);
    let max_x = jmath::floor_double(entity_aabb.max_x - 0.001);
    let max_y = jmath::floor_double(entity_aabb.max_y - 0.001);
    let max_z = jmath::floor_double(entity_aabb.max_z - 0.001);

    if min_x <= max_x && min_y <= max_y && min_z <= max_z {
        for y in min_y..=max_y {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let state = world.get_block(x, y, z);
                    let id = blocks::block_id(state);
                    match id {
                        // Flowing / still lava
                        10 | 11 => {
                            eff.in_lava = true;
                            eff.burn_damage = eff.burn_damage.max(LAVA_DAMAGE);
                            eff.fire_ignition_ticks =
                                eff.fire_ignition_ticks.max(LAVA_IGNITION_TICKS);
                        }
                        // Cobweb
                        30 => {
                            eff.in_cobweb = true;
                        }
                        // Fire
                        51 => {
                            eff.in_fire = true;
                            eff.burn_damage = eff.burn_damage.max(FIRE_DAMAGE);
                            eff.fire_ignition_ticks =
                                eff.fire_ignition_ticks.max(FIRE_IGNITION_TICKS);
                        }
                        // Pressure plates (stone, wooden, light weighted, heavy weighted)
                        70 | 72 | 147 | 148 => {
                            let plate_bb = Aabb::from_raw(
                                x as f64 + 0.125,
                                y as f64,
                                z as f64 + 0.125,
                                x as f64 + 0.875,
                                y as f64 + 0.25,
                                z as f64 + 0.875,
                            );
                            if entity_aabb.intersects(&plate_bb) {
                                eff.pressure_plates.push(BlockPos::new(x, y, z));
                            }
                        }
                        // Cactus
                        81 => {
                            eff.cactus_damage = CACTUS_DAMAGE;
                        }
                        // Soul sand (collision top is y + 0.875, so standing feet overlap cell y)
                        88 => {
                            eff.on_soul_sand = true;
                        }
                        // Nether portal
                        90 => {
                            eff.in_nether_portal = true;
                        }
                        // End portal
                        119 => {
                            eff.in_end_portal = true;
                        }
                        // Tripwire (`BlockTripWire.setBlockBoundsBasedOnState`, BlockTripWire.java:98-109):
                        // bit 1 (0x02) = SUSPENDED, bit 2 (0x04) = ATTACHED.
                        132 => {
                            let meta = blocks::meta(state);
                            let suspended = (meta & 0x02) != 0;
                            let attached = (meta & 0x04) != 0;
                            let (min_y, max_y) = if !suspended {
                                (0.0, 0.09375)
                            } else if !attached {
                                (0.0, 0.5)
                            } else {
                                (0.0625, 0.15625)
                            };
                            let wire_bb = Aabb::from_raw(
                                x as f64,
                                y as f64 + min_y,
                                z as f64,
                                x as f64 + 1.0,
                                y as f64 + max_y,
                                z as f64 + 1.0,
                            );
                            if entity_aabb.intersects(&wire_bb) {
                                eff.tripwires.push(BlockPos::new(x, y, z));
                            }
                        }
                        // Slime block directly overlapped
                        165 => {
                            eff.on_slime = true;
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // Check supporting block directly beneath feet for Slime Block (full cube 0.0..1.0,
    // so landing on top has entity_aabb.min_y == y + 1.0).
    if !eff.on_slime && min_x <= max_x && min_z <= max_z {
        let feet_under_y = jmath::floor_double(entity_aabb.min_y - 0.001);
        let dist_above_top = entity_aabb.min_y - ((feet_under_y + 1) as f64);
        if dist_above_top.abs() <= 0.05 {
            'slime_scan: for z in min_z..=max_z {
                for x in min_x..=max_x {
                    if blocks::block_id(world.get_block(x, feet_under_y, z)) == 165 {
                        eff.on_slime = true;
                        break 'slime_scan;
                    }
                }
            }
        }
    }

    if eff.on_soul_sand {
        eff.horizontal_speed_multiplier *= SOUL_SAND_SPEED_MULTIPLIER;
    }
    if eff.in_cobweb {
        eff.horizontal_speed_multiplier *= COBWEB_HORIZONTAL_MULTIPLIER;
        eff.vertical_speed_multiplier *= COBWEB_VERTICAL_MULTIPLIER;
    }
    if eff.on_slime && !sneaking && motion_y < 0.0 {
        eff.slime_bounce_motion_y = Some(-motion_y);
    }

    eff
}
