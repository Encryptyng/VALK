//! Exact Minecraft 1.8.9 redstone signal propagation, scheduled tick queue, and piston solver.
//!
//! 1-to-1 Rust rewrite matching decompiled Minecraft 1.8.9 sources:
//! - `net.minecraft.world.NextTickListEntry` & `WorldServer` scheduled tick queue
//! - `net.minecraft.world.World` (`getStrongPower`, `getRedstonePower`, `isSidePowered`,
//!   `isBlockIndirectlyGettingPowered`)
//! - `net.minecraft.block.BlockRedstoneWire` (15-block attenuation, vertical step-up/step-down,
//!   opaque top-block cut, glowstone one-way diode, directional power output)
//! - `net.minecraft.block.BlockRedstoneTorch` (inversion, 2-tick delay, 8-toggle/60-tick burnout
//!   with 160-tick cooldown)
//! - `net.minecraft.block.BlockRedstoneDiode`, `BlockRedstoneRepeater` (1-4 redstone tick delay,
//!   side-locking), `BlockRedstoneComparator` (compare & subtract modes, container read-through)
//! - `net.minecraft.block.BlockPistonBase` & `net.minecraft.block.state.BlockPistonStructureHelper`
//!   (12-block push limit, immovable/destroyable classification, slime-block recursion)

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use valkyria_core::{BlockPos, Face};

use crate::{BlockShape, ClientWorld, block_props, blocks};

// ============================================================================
// Constants & Vanilla 1.8.9 Block IDs
// ============================================================================

/// Maximum number of blocks a piston can push or pull at once (`BlockPistonStructureHelper.java`).
pub const MAX_PISTON_PUSH: usize = 12;

/// Vanilla 1.8.9 `WorldServer.tickUpdates` cap per game tick.
pub const MAX_SCHEDULED_TICKS_PER_TICK: usize = 1000;

/// Redstone torch update delay in game ticks (`BlockRedstoneTorch.tickRate = 2`).
pub const TORCH_DELAY_TICKS: u64 = 2;

/// Sliding window in game ticks for redstone torch burnout (`BlockRedstoneTorch.updateTick`).
pub const TORCH_BURNOUT_WINDOW_TICKS: u64 = 60;

/// Toggle count threshold within `TORCH_BURNOUT_WINDOW_TICKS` that triggers burnout (`>= 8`).
pub const TORCH_BURNOUT_THRESHOLD: usize = 8;

/// Cooldown tick scheduled when a redstone torch burns out (`BlockRedstoneTorch.updateTick`).
pub const TORCH_BURNOUT_COOLDOWN_TICKS: u64 = 160;

/// Comparator update delay in game ticks (`BlockRedstoneComparator.getDelay = 2`).
pub const COMPARATOR_DELAY_TICKS: u64 = 2;

/// Numeric Minecraft 1.8.9 block IDs relevant to redstone and pistons.
pub mod redstone_blocks {
    pub const AIR: u16 = 0;
    pub const BEDROCK: u16 = 7;
    pub const FLOWING_WATER: u16 = 8;
    pub const WATER: u16 = 9;
    pub const FLOWING_LAVA: u16 = 10;
    pub const LAVA: u16 = 11;
    pub const DISPENSER: u16 = 23;
    pub const NOTEBLOCK: u16 = 25;
    pub const BED: u16 = 26;
    pub const GOLDEN_RAIL: u16 = 27;
    pub const DETECTOR_RAIL: u16 = 28;
    pub const STICKY_PISTON: u16 = 29;
    pub const PISTON: u16 = 33;
    pub const PISTON_HEAD: u16 = 34;
    pub const PISTON_EXTENSION: u16 = 36;
    pub const OBSIDIAN: u16 = 49;
    pub const TORCH: u16 = 50;
    pub const FIRE: u16 = 51;
    pub const MOB_SPAWNER: u16 = 52;
    pub const CHEST: u16 = 54;
    pub const REDSTONE_WIRE: u16 = 55;
    pub const FURNACE: u16 = 61;
    pub const LIT_FURNACE: u16 = 62;
    pub const STANDING_SIGN: u16 = 63;
    pub const WALL_SIGN: u16 = 68;
    pub const LEVER: u16 = 69;
    pub const STONE_PRESSURE_PLATE: u16 = 70;
    pub const WOODEN_PRESSURE_PLATE: u16 = 72;
    pub const UNLIT_REDSTONE_TORCH: u16 = 75;
    pub const REDSTONE_TORCH: u16 = 76;
    pub const STONE_BUTTON: u16 = 77;
    pub const JUKEBOX: u16 = 84;
    pub const GLOWSTONE: u16 = 89;
    pub const PORTAL: u16 = 90;
    pub const UNPOWERED_REPEATER: u16 = 93;
    pub const POWERED_REPEATER: u16 = 94;
    pub const ENCHANTING_TABLE: u16 = 116;
    pub const BREWING_STAND: u16 = 117;
    pub const END_PORTAL: u16 = 119;
    pub const END_PORTAL_FRAME: u16 = 120;
    pub const REDSTONE_LAMP: u16 = 123;
    pub const LIT_REDSTONE_LAMP: u16 = 124;
    pub const ENDER_CHEST: u16 = 130;
    pub const TRIPWIRE_HOOK: u16 = 131;
    pub const TRIPWIRE: u16 = 132;
    pub const COMMAND_BLOCK: u16 = 137;
    pub const BEACON: u16 = 138;
    pub const FLOWER_POT: u16 = 140;
    pub const WOODEN_BUTTON: u16 = 143;
    pub const SKULL: u16 = 144;
    pub const ANVIL: u16 = 145;
    pub const TRAPPED_CHEST: u16 = 146;
    pub const LIGHT_WEIGHTED_PRESSURE_PLATE: u16 = 147;
    pub const HEAVY_WEIGHTED_PRESSURE_PLATE: u16 = 148;
    pub const UNPOWERED_COMPARATOR: u16 = 149;
    pub const POWERED_COMPARATOR: u16 = 150;
    pub const DAYLIGHT_DETECTOR: u16 = 151;
    pub const REDSTONE_BLOCK: u16 = 152;
    pub const HOPPER: u16 = 154;
    pub const ACTIVATOR_RAIL: u16 = 157;
    pub const DROPPER: u16 = 158;
    pub const SLIME_BLOCK: u16 = 165;
    pub const BARRIER: u16 = 166;
    pub const STANDING_BANNER: u16 = 176;
    pub const WALL_BANNER: u16 = 177;
    pub const DAYLIGHT_DETECTOR_INVERTED: u16 = 178;
}

/// Horizontal cardinal directions matching `EnumFacing.Plane.HORIZONTAL`.
pub const HORIZONTAL_FACES: [Face; 4] = [Face::North, Face::East, Face::South, Face::West];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Axis {
    X,
    Y,
    Z,
}

#[inline]
const fn face_axis(face: Face) -> Axis {
    match face {
        Face::Down | Face::Up => Axis::Y,
        Face::North | Face::South => Axis::Z,
        Face::West | Face::East => Axis::X,
    }
}

#[inline]
const fn is_horizontal(face: Face) -> bool {
    !matches!(face, Face::Down | Face::Up)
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

/// Offset a `BlockPos` by 1 block along `face`.
#[inline]
pub const fn offset_pos(pos: BlockPos, face: Face) -> BlockPos {
    let [dx, dy, dz] = face.normal();
    BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)
}

/// Offset a `BlockPos` by `steps` blocks along `face`.
#[inline]
pub const fn offset_pos_n(pos: BlockPos, face: Face, steps: i32) -> BlockPos {
    let [dx, dy, dz] = face.normal();
    BlockPos::new(pos.x + dx * steps, pos.y + dy * steps, pos.z + dz * steps)
}

/// Pack a `(block_id, meta)` pair into a 1.8.9 16-bit block state.
#[inline]
pub const fn make_state(block_id: u16, meta: u8) -> u16 {
    (block_id << 4) | ((meta & 0x0F) as u16)
}

/// Horizontal facing from 2-bit diode/hook metadata (`EnumFacing.getHorizontal(meta & 3)`:
/// `0=South, 1=West, 2=North, 3=East`).
///
/// Note: For repeaters and comparators (`BlockRedstoneDiode`), this points toward the **input**
/// (rear) side; output exits toward `opposite_face(facing)`.
#[inline]
pub const fn horizontal_from_meta(meta: u8) -> Face {
    match meta & 3 {
        0 => Face::South,
        1 => Face::West,
        2 => Face::North,
        _ => Face::East,
    }
}

/// Torch facing from metadata (`BlockTorch.getStateFromMeta`: `1=E, 2=W, 3=S, 4=N, 5|_=Up`).
#[inline]
pub const fn torch_facing(meta: u8) -> Face {
    match meta & 7 {
        1 => Face::East,
        2 => Face::West,
        3 => Face::South,
        4 => Face::North,
        _ => Face::Up,
    }
}

/// Lever facing from metadata (`BlockLever.EnumOrientation.byMetadata(meta & 7).getFacing()`).
#[inline]
pub const fn lever_facing(meta: u8) -> Face {
    match meta & 7 {
        0 | 7 => Face::Down,
        1 => Face::East,
        2 => Face::West,
        3 => Face::South,
        4 => Face::North,
        _ => Face::Up,
    }
}

/// Button facing from metadata (`BlockButton.getStateFromMeta(meta & 7)`).
#[inline]
pub const fn button_facing(meta: u8) -> Face {
    match meta & 7 {
        0 => Face::Down,
        1 => Face::East,
        2 => Face::West,
        3 => Face::South,
        4 => Face::North,
        _ => Face::Up,
    }
}

/// Piston facing from metadata (`BlockPistonBase.getFacing(meta)`).
#[inline]
pub const fn piston_facing(meta: u8) -> Option<Face> {
    match meta & 7 {
        0 => Some(Face::Down),
        1 => Some(Face::Up),
        2 => Some(Face::North),
        3 => Some(Face::South),
        4 => Some(Face::West),
        5 => Some(Face::East),
        _ => None,
    }
}

/// Repeater delay setting (`1..=4` redstone ticks) from metadata (`(meta >> 2) + 1`).
#[inline]
const fn repeater_delay_setting(meta: u8) -> u8 {
    ((meta >> 2) & 3) + 1
}

/// Repeater delay in game ticks (`2, 4, 6, or 8` ticks, matching `BlockRedstoneRepeater.getDelay`).
#[inline]
const fn repeater_delay_ticks(meta: u8) -> u64 {
    (repeater_delay_setting(meta) as u64) * 2
}

/// Returns `true` if `block_id` is a repeater (`93` or `94`).
#[inline]
pub const fn is_repeater(block_id: u16) -> bool {
    matches!(
        block_id,
        redstone_blocks::UNPOWERED_REPEATER | redstone_blocks::POWERED_REPEATER
    )
}

/// Returns `true` if `block_id` is a comparator (`149` or `150`).
#[inline]
pub const fn is_comparator(block_id: u16) -> bool {
    matches!(
        block_id,
        redstone_blocks::UNPOWERED_COMPARATOR | redstone_blocks::POWERED_COMPARATOR
    )
}

/// Returns `true` if `block_id` is a redstone diode (repeater or comparator), matching
/// `BlockRedstoneDiode.isRedstoneRepeaterBlockID`.
#[inline]
pub const fn is_diode(block_id: u16) -> bool {
    is_repeater(block_id) || is_comparator(block_id)
}

/// Returns `true` if `block_id` overrides `Block.canProvidePower()` to `true` in vanilla 1.8.9.
#[inline]
pub const fn can_provide_power(block_id: u16) -> bool {
    matches!(
        block_id,
        redstone_blocks::DETECTOR_RAIL
            | redstone_blocks::REDSTONE_WIRE
            | redstone_blocks::LEVER
            | redstone_blocks::STONE_PRESSURE_PLATE
            | redstone_blocks::WOODEN_PRESSURE_PLATE
            | redstone_blocks::UNLIT_REDSTONE_TORCH
            | redstone_blocks::REDSTONE_TORCH
            | redstone_blocks::STONE_BUTTON
            | redstone_blocks::UNPOWERED_REPEATER
            | redstone_blocks::POWERED_REPEATER
            | redstone_blocks::TRIPWIRE_HOOK
            | redstone_blocks::WOODEN_BUTTON
            | redstone_blocks::TRAPPED_CHEST
            | redstone_blocks::LIGHT_WEIGHTED_PRESSURE_PLATE
            | redstone_blocks::HEAVY_WEIGHTED_PRESSURE_PLATE
            | redstone_blocks::UNPOWERED_COMPARATOR
            | redstone_blocks::POWERED_COMPARATOR
            | redstone_blocks::DAYLIGHT_DETECTOR
            | redstone_blocks::REDSTONE_BLOCK
            | redstone_blocks::DAYLIGHT_DETECTOR_INVERTED
    )
}

/// Exact vanilla 1.8.9 `Block.isNormalCube()`:
/// `material.isOpaque() && isFullCube() && !canProvidePower()`.
///
/// Key 1.8.9 redstone nuances preserved:
/// - `REDSTONE_BLOCK (152)` returns `false` because `canProvidePower() == true`.
/// - `GLOWSTONE (89)`, `SEA_LANTERN (169)`, `TNT (46)` return `false` (translucent material).
/// - `SLIME_BLOCK (165)` returns `true` (`Material.clay` is opaque and full cube).
/// - `PISTON (33)` / `STICKY_PISTON (29)` return `false` (`isFullCube() == false`).
/// - `SNOW_LAYER (78)` returns `false` (`isFullCube() == false`).
#[inline]
pub const fn is_normal_cube(state: u16) -> bool {
    let id = blocks::block_id(state);
    match id {
        redstone_blocks::SLIME_BLOCK => true,
        redstone_blocks::STICKY_PISTON
        | redstone_blocks::PISTON
        | 46 // tnt
        | 78 // snow_layer
        | redstone_blocks::GLOWSTONE
        | redstone_blocks::REDSTONE_BLOCK
        | 169 => false, // sea_lantern
        _ => {
            if can_provide_power(id) {
                return false;
            }
            let props = block_props(state);
            props.opaque && matches!(props.shape, BlockShape::FullCube)
        }
    }
}

/// Returns `true` if `a` and `b` represent the same or associated block pair (`Block.isEqualTo` /
/// `Block.isAssociatedBlock`, e.g., lit/unlit redstone torch, powered/unpowered repeater or
/// comparator).
#[inline]
pub const fn is_associated_block(a: u16, b: u16) -> bool {
    if a == b {
        return true;
    }
    matches!(
        (a, b),
        (redstone_blocks::UNLIT_REDSTONE_TORCH, redstone_blocks::REDSTONE_TORCH)
            | (redstone_blocks::REDSTONE_TORCH, redstone_blocks::UNLIT_REDSTONE_TORCH)
            | (redstone_blocks::UNPOWERED_REPEATER, redstone_blocks::POWERED_REPEATER)
            | (redstone_blocks::POWERED_REPEATER, redstone_blocks::UNPOWERED_REPEATER)
            | (redstone_blocks::UNPOWERED_COMPARATOR, redstone_blocks::POWERED_COMPARATOR)
            | (redstone_blocks::POWERED_COMPARATOR, redstone_blocks::UNPOWERED_COMPARATOR)
            | (redstone_blocks::REDSTONE_LAMP, redstone_blocks::LIT_REDSTONE_LAMP)
            | (redstone_blocks::LIT_REDSTONE_LAMP, redstone_blocks::REDSTONE_LAMP)
            | (redstone_blocks::FURNACE, redstone_blocks::LIT_FURNACE)
            | (redstone_blocks::LIT_FURNACE, redstone_blocks::FURNACE)
    )
}

// ============================================================================
// 1. Scheduled Tick Queue (`NextTickListEntry` / `WorldServer`)
// ============================================================================

/// A scheduled block update entry matching `net.minecraft.world.NextTickListEntry`.
///
/// Ordered strictly by `(scheduled_tick, priority, tick_entry_id)` ascending, where lower
/// `priority` runs first (e.g., `-3` > `-2` > `-1` > `0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledTickEntry {
    pub pos: BlockPos,
    pub block_id: u16,
    pub scheduled_tick: u64,
    pub priority: i32,
    pub tick_entry_id: u64,
}

impl Ord for ScheduledTickEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.scheduled_tick
            .cmp(&other.scheduled_tick)
            .then_with(|| self.priority.cmp(&other.priority))
            .then_with(|| self.tick_entry_id.cmp(&other.tick_entry_id))
            .then_with(|| self.pos.x.cmp(&other.pos.x))
            .then_with(|| self.pos.y.cmp(&other.pos.y))
            .then_with(|| self.pos.z.cmp(&other.pos.z))
            .then_with(|| self.block_id.cmp(&other.block_id))
    }
}

impl PartialOrd for ScheduledTickEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Deterministic scheduled-tick priority queue matching Minecraft 1.8.9 `WorldServer`:
/// - `BTreeSet<ScheduledTickEntry>` maintains exact `(scheduled_tick, priority, tick_entry_id)` order.
/// - `HashSet<(BlockPos, u16)>` deduplicates pending `(pos, block_id)` entries.
#[derive(Debug, Clone, Default)]
pub struct ScheduledTickQueue {
    ordered: BTreeSet<ScheduledTickEntry>,
    pending_keys: HashSet<(BlockPos, u16)>,
    next_tick_entry_id: u64,
}

impl ScheduledTickQueue {
    /// Creates an empty scheduled tick queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of currently queued entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.ordered.len()
    }

    /// Returns `true` if no ticks are scheduled.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.ordered.is_empty()
    }

    /// Removes all scheduled entries (keeping the monotonic `next_tick_entry_id` counter).
    pub fn clear(&mut self) {
        self.ordered.clear();
        self.pending_keys.clear();
    }

    /// Returns `true` if `(pos, block_id)` is currently pending in the queue.
    #[inline]
    pub fn is_pending(&self, pos: BlockPos, block_id: u16) -> bool {
        self.pending_keys.contains(&(pos, block_id))
    }

    /// Peeks at the earliest scheduled entry without removing it.
    #[inline]
    pub fn peek(&self) -> Option<&ScheduledTickEntry> {
        self.ordered.first()
    }

    /// Schedules a tick for `(pos, block_id)` at `current_world_tick + delay_ticks` with `priority`.
    ///
    /// Deduplicates by `(pos, block_id)`: returns `false` without inserting if an entry with the
    /// same `(pos, block_id)` is already pending (exact `WorldServer.scheduleBlockUpdate`).
    pub fn schedule(
        &mut self,
        pos: BlockPos,
        block_id: u16,
        delay_ticks: u64,
        priority: i32,
        current_world_tick: u64,
    ) -> bool {
        self.schedule_at(
            pos,
            block_id,
            current_world_tick.saturating_add(delay_ticks),
            priority,
        )
    }

    /// Schedules a tick at an explicit absolute `scheduled_tick`.
    ///
    /// Returns `false` if `(pos, block_id)` is already pending.
    pub fn schedule_at(
        &mut self,
        pos: BlockPos,
        block_id: u16,
        scheduled_tick: u64,
        priority: i32,
    ) -> bool {
        let key = (pos, block_id);
        if !self.pending_keys.insert(key) {
            return false;
        }
        let id = self.next_tick_entry_id;
        self.next_tick_entry_id = self.next_tick_entry_id.wrapping_add(1);
        self.ordered.insert(ScheduledTickEntry {
            pos,
            block_id,
            scheduled_tick,
            priority,
            tick_entry_id: id,
        });
        true
    }

    /// Cancels a pending `(pos, block_id)` entry if present. Returns `true` if removed.
    pub fn cancel(&mut self, pos: BlockPos, block_id: u16) -> bool {
        if !self.pending_keys.remove(&(pos, block_id)) {
            return false;
        }
        self.ordered
            .retain(|entry| !(entry.pos == pos && entry.block_id == block_id));
        true
    }

    /// Drains all entries whose `scheduled_tick <= current_world_tick` in exact
    /// `(scheduled_tick, priority, tick_entry_id)` order.
    pub fn drain_due(&mut self, current_world_tick: u64) -> Vec<ScheduledTickEntry> {
        self.drain_due_capped(current_world_tick, usize::MAX)
    }

    /// Drains up to `max_entries` due ticks (`scheduled_tick <= current_world_tick`), matching
    /// `WorldServer.tickUpdates` (`max_entries = MAX_SCHEDULED_TICKS_PER_TICK` = 1000).
    pub fn drain_due_capped(
        &mut self,
        current_world_tick: u64,
        max_entries: usize,
    ) -> Vec<ScheduledTickEntry> {
        let mut due = Vec::new();
        while due.len() < max_entries {
            let Some(&first) = self.ordered.first() else {
                break;
            };
            if first.scheduled_tick > current_world_tick {
                break;
            }
            self.ordered.pop_first();
            self.pending_keys.remove(&(first.pos, first.block_id));
            due.push(first);
        }
        due
    }
}

// ============================================================================
// 2. Redstone World Trait & Signal Evaluator
// ============================================================================

/// World access abstraction for Minecraft 1.8.9 redstone evaluation and piston movement.
pub trait RedstoneWorld {
    /// Returns the 16-bit 1.8.9 block state `(block_id << 4) | meta` at `pos` (`0` = Air).
    fn get_block_state(&self, pos: BlockPos) -> u16;

    /// Writes the 16-bit 1.8.9 block state at `pos`.
    fn set_block_state(&mut self, pos: BlockPos, state: u16);

    /// Number of players currently viewing a trapped chest (`146`) at `pos`
    /// (`TileEntityChest.numPlayersUsing`, clamped to `0..=15` by the evaluator).
    fn trapped_chest_players(&self, _pos: BlockPos) -> u8 {
        0
    }

    /// Optional stored comparator output signal (`TileEntityComparator.outputSignal`, `0..=15`).
    ///
    /// When `None`, the evaluator computes the comparator's live output signal directly from its
    /// rear and side inputs.
    fn comparator_output_signal(&self, _pos: BlockPos) -> Option<u8> {
        None
    }

    /// Optional comparator input override (`0..=15`) for containers/blocks at `pos` (chests,
    /// furnaces, hoppers, cauldrons, cake, jukeboxes, etc.).
    fn comparator_input_override(&self, _pos: BlockPos) -> Option<u8> {
        None
    }
}

impl RedstoneWorld for ClientWorld {
    #[inline]
    fn get_block_state(&self, pos: BlockPos) -> u16 {
        self.get_block(pos.x, pos.y, pos.z)
    }

    #[inline]
    fn set_block_state(&mut self, pos: BlockPos, state: u16) {
        self.apply_block_change(pos.x, pos.y, pos.z, state);
    }
}

/// Optional stateful redstone world wrapper pairing a [`ClientWorld`] with tile-entity redstone
/// state (trapped chest open counts, comparator stored outputs, and container comparator overrides).
#[derive(Default)]
pub struct RedstoneSimWorld {
    pub world: ClientWorld,
    pub trapped_chest_users: HashMap<BlockPos, u8>,
    pub comparator_signals: HashMap<BlockPos, u8>,
    pub container_overrides: HashMap<BlockPos, u8>,
}

impl RedstoneSimWorld {
    pub fn new() -> Self {
        Self::default()
    }
}

impl RedstoneWorld for RedstoneSimWorld {
    #[inline]
    fn get_block_state(&self, pos: BlockPos) -> u16 {
        self.world.get_block(pos.x, pos.y, pos.z)
    }

    #[inline]
    fn set_block_state(&mut self, pos: BlockPos, state: u16) {
        self.world.apply_block_change(pos.x, pos.y, pos.z, state);
    }

    #[inline]
    fn trapped_chest_players(&self, pos: BlockPos) -> u8 {
        self.trapped_chest_users.get(&pos).copied().unwrap_or(0)
    }

    #[inline]
    fn comparator_output_signal(&self, pos: BlockPos) -> Option<u8> {
        self.comparator_signals.get(&pos).copied()
    }

    #[inline]
    fn comparator_input_override(&self, pos: BlockPos) -> Option<u8> {
        self.container_overrides.get(&pos).copied()
    }
}

const MAX_SIGNAL_EVAL_DEPTH: u8 = 16;

/// Returns whether a redstone wire at `pos` connects to horizontal direction `dir` for power output
/// (`BlockRedstoneWire.func_176339_d`).
fn wire_connects_to_side<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos, dir: Face) -> bool {
    let adj_pos = offset_pos(pos, dir);
    let adj_state = world.get_block_state(adj_pos);
    let adj_id = blocks::block_id(adj_state);
    let adj_normal = is_normal_cube(adj_state);
    let up_normal = is_normal_cube(world.get_block_state(offset_pos(pos, Face::Up)));

    if !up_normal
        && adj_normal
        && can_wire_connect_upwards_to(world.get_block_state(offset_pos(adj_pos, Face::Up)))
    {
        return true;
    }
    if can_wire_connect_to(adj_state, Some(dir)) {
        return true;
    }
    if adj_id == redstone_blocks::POWERED_REPEATER
        && horizontal_from_meta(blocks::meta(adj_state)) == dir
    {
        return true;
    }
    !adj_normal && can_wire_connect_upwards_to(world.get_block_state(offset_pos(adj_pos, Face::Down)))
}

#[inline]
fn can_wire_connect_upwards_to(state: u16) -> bool {
    can_wire_connect_to(state, None)
}

#[inline]
fn can_wire_connect_to(state: u16, dir: Option<Face>) -> bool {
    let id = blocks::block_id(state);
    if id == redstone_blocks::REDSTONE_WIRE {
        return true;
    }
    if is_repeater(id) {
        let Some(d) = dir else {
            return false;
        };
        let facing = horizontal_from_meta(blocks::meta(state));
        return facing == d || opposite_face(facing) == d;
    }
    can_provide_power(id) && dir.is_some()
}

/// Evaluates Minecraft 1.8.9 `Block.getWeakPower(world, pos, state, side)` (`0..=15`).
///
/// `side` follows the exact 1.8.9 `World` convention: when a target block `T` queries its neighbor
/// at `pos = offset_pos(T, side)`, `side` is the direction from `T` toward `pos`.
#[cfg(test)]
fn weak_power<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos, side: Face) -> u8 {
    weak_power_internal(world, pos, side, true, 0)
}

/// Evaluates Minecraft 1.8.9 `Block.getStrongPower(world, pos, state, side)` (`0..=15`).
///
/// `side` follows the exact 1.8.9 `World` convention: when a target block `T` queries its neighbor
/// at `pos = offset_pos(T, side)`, `side` is the direction from `T` toward `pos`.
#[cfg(test)]
fn strong_power<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos, side: Face) -> u8 {
    strong_power_internal(world, pos, side, true, 0)
}

fn weak_power_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    side: Face,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    if depth >= MAX_SIGNAL_EVAL_DEPTH {
        return 0;
    }
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);

    match id {
        // Redstone Block (152): weak 15 on all sides, strong 0.
        redstone_blocks::REDSTONE_BLOCK => 15,

        // Lit Redstone Torch (76): weak 15 on all sides except its attached block.
        redstone_blocks::REDSTONE_TORCH => {
            if torch_facing(meta) != side {
                15
            } else {
                0
            }
        }
        redstone_blocks::UNLIT_REDSTONE_TORCH => 0,

        // Lever (69): powered bit 0x8 -> weak 15 on all sides.
        redstone_blocks::LEVER => {
            if (meta & 0x08) != 0 {
                15
            } else {
                0
            }
        }

        // Stone Button (77) & Wooden Button (143): powered bit 0x8 -> weak 15 on all sides.
        redstone_blocks::STONE_BUTTON | redstone_blocks::WOODEN_BUTTON => {
            if (meta & 0x08) != 0 {
                15
            } else {
                0
            }
        }

        // Stone (70) & Wooden (72) Pressure Plates: meta == 1 -> 15, else 0.
        redstone_blocks::STONE_PRESSURE_PLATE | redstone_blocks::WOODEN_PRESSURE_PLATE => {
            if meta == 1 {
                15
            } else {
                0
            }
        }

        // Light (147) & Heavy (148) Weighted Pressure Plates: meta is power 0..=15.
        redstone_blocks::LIGHT_WEIGHTED_PRESSURE_PLATE
        | redstone_blocks::HEAVY_WEIGHTED_PRESSURE_PLATE => meta & 0x0F,

        // Redstone Wire (55): exact directional power rules from BlockRedstoneWire.getWeakPower.
        redstone_blocks::REDSTONE_WIRE => {
            if !wires_provide_power {
                return 0;
            }
            let power = meta & 0x0F;
            if power == 0 {
                return 0;
            }
            if side == Face::Up {
                return power;
            }
            if !is_horizontal(side) {
                return 0;
            }
            let mut connected = [false; 4]; // [N, E, S, W] matching HORIZONTAL_FACES
            let mut any_connected = false;
            for (idx, &dir) in HORIZONTAL_FACES.iter().enumerate() {
                if wire_connects_to_side(world, pos, dir) {
                    connected[idx] = true;
                    any_connected = true;
                }
            }
            if !any_connected {
                return power;
            }
            let has_dir = |f: Face| -> bool {
                match f {
                    Face::North => connected[0],
                    Face::East => connected[1],
                    Face::South => connected[2],
                    Face::West => connected[3],
                    _ => false,
                }
            };
            if has_dir(side) && !has_dir(rotate_y_ccw(side)) && !has_dir(rotate_y_cw(side)) {
                power
            } else {
                0
            }
        }

        // Repeater (93 unpowered, 94 powered): outputs 15 when powered in FACING direction check.
        redstone_blocks::POWERED_REPEATER => {
            if horizontal_from_meta(meta) == side {
                15
            } else {
                0
            }
        }
        redstone_blocks::UNPOWERED_REPEATER => 0,

        // Comparator (149 unpowered, 150 powered; meta bit 0x8 also indicates powered).
        redstone_blocks::UNPOWERED_COMPARATOR | redstone_blocks::POWERED_COMPARATOR => {
            let is_powered = id == redstone_blocks::POWERED_COMPARATOR || (meta & 0x08) != 0;
            if !is_powered || horizontal_from_meta(meta) != side {
                return 0;
            }
            if let Some(stored) = world.comparator_output_signal(pos) {
                stored.min(15)
            } else {
                calculate_comparator_output_internal(world, pos, state, wires_provide_power, depth + 1)
            }
        }

        // Daylight Detectors (151 normal, 178 inverted): meta is power 0..=15.
        redstone_blocks::DAYLIGHT_DETECTOR | redstone_blocks::DAYLIGHT_DETECTOR_INVERTED => {
            meta & 0x0F
        }

        // Trapped Chest (146): weak power = numPlayersUsing clamped to 0..=15.
        redstone_blocks::TRAPPED_CHEST => world.trapped_chest_players(pos).min(15),

        // Detector Rail (28): powered bit 0x8 -> weak 15.
        redstone_blocks::DETECTOR_RAIL => {
            if (meta & 0x08) != 0 {
                15
            } else {
                0
            }
        }

        // Tripwire Hook (131): powered bit 0x8 -> weak 15.
        redstone_blocks::TRIPWIRE_HOOK => {
            if (meta & 0x08) != 0 {
                15
            } else {
                0
            }
        }

        _ => 0,
    }
}

fn strong_power_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    side: Face,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    if depth >= MAX_SIGNAL_EVAL_DEPTH {
        return 0;
    }
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    let meta = blocks::meta(state);

    match id {
        // Redstone Torch (76): strongly powers only the block directly above it (side == Down).
        redstone_blocks::REDSTONE_TORCH => {
            if side == Face::Down {
                weak_power_internal(world, pos, side, wires_provide_power, depth)
            } else {
                0
            }
        }

        // Lever (69): strongly powers only the block it is attached to (facing == side).
        redstone_blocks::LEVER => {
            if (meta & 0x08) != 0 && lever_facing(meta) == side {
                15
            } else {
                0
            }
        }

        // Stone/Wood Buttons (77/143): strongly power only their attached block (facing == side).
        redstone_blocks::STONE_BUTTON | redstone_blocks::WOODEN_BUTTON => {
            if (meta & 0x08) != 0 && button_facing(meta) == side {
                15
            } else {
                0
            }
        }

        // Pressure Plates (70/72/147/148): strongly power the block below them (side == Up).
        redstone_blocks::STONE_PRESSURE_PLATE
        | redstone_blocks::WOODEN_PRESSURE_PLATE
        | redstone_blocks::LIGHT_WEIGHTED_PRESSURE_PLATE
        | redstone_blocks::HEAVY_WEIGHTED_PRESSURE_PLATE => {
            if side == Face::Up {
                weak_power_internal(world, pos, side, wires_provide_power, depth)
            } else {
                0
            }
        }

        // Redstone Wire (55): strong power equals weak power (when wires provide power).
        redstone_blocks::REDSTONE_WIRE => {
            if wires_provide_power {
                weak_power_internal(world, pos, side, true, depth)
            } else {
                0
            }
        }

        // Repeaters & Comparators: strong power equals weak power (BlockRedstoneDiode.getStrongPower).
        redstone_blocks::POWERED_REPEATER
        | redstone_blocks::UNPOWERED_COMPARATOR
        | redstone_blocks::POWERED_COMPARATOR => {
            weak_power_internal(world, pos, side, wires_provide_power, depth)
        }

        // Trapped Chest (146): strongly powers the block directly below it (side == Up).
        redstone_blocks::TRAPPED_CHEST => {
            if side == Face::Up {
                world.trapped_chest_players(pos).min(15)
            } else {
                0
            }
        }

        // Detector Rail (28): strongly powers the block directly below it (side == Up).
        redstone_blocks::DETECTOR_RAIL => {
            if (meta & 0x08) != 0 && side == Face::Up {
                15
            } else {
                0
            }
        }

        // Tripwire Hook (131): strongly powers its attached wall block (facing == side).
        redstone_blocks::TRIPWIRE_HOOK => {
            if (meta & 0x08) != 0 && horizontal_from_meta(meta) == side {
                15
            } else {
                0
            }
        }

        // Redstone Block (152), Daylight Detectors (151/178), and all other blocks: strong power 0.
        _ => 0,
    }
}

fn strong_power_into_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    let mut best = 0u8;
    for dir in Face::ALL {
        let p = strong_power_internal(world, offset_pos(pos, dir), dir, wires_provide_power, depth);
        if p >= 15 {
            return 15;
        }
        if p > best {
            best = p;
        }
    }
    best
}

/// Exact vanilla 1.8.9 `World.getRedstonePower(BlockPos pos, EnumFacing side)`.
///
/// If `pos` is a normal cube (`is_normal_cube`), returns the strong power entering `pos`
/// (`strong_power_into`); otherwise returns `weak_power(world, pos, side)`.
fn redstone_power<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos, side: Face) -> u8 {
    redstone_power_internal(world, pos, side, true, 0)
}

fn redstone_power_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    side: Face,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    let state = world.get_block_state(pos);
    if is_normal_cube(state) {
        strong_power_into_internal(world, pos, wires_provide_power, depth)
    } else {
        weak_power_internal(world, pos, side, wires_provide_power, depth)
    }
}

/// Exact vanilla 1.8.9 `World.isSidePowered(BlockPos pos, EnumFacing side)`.
#[inline]
fn is_side_powered<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos, side: Face) -> bool {
    redstone_power(world, pos, side) > 0
}

/// Exact vanilla 1.8.9 `World.isBlockIndirectlyGettingPowered(BlockPos pos)` (`0..=15`).
#[cfg(test)]
fn indirect_power<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos) -> u8 {
    indirect_power_internal(world, pos, true, 0)
}

fn indirect_power_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    let mut best = 0u8;
    for dir in Face::ALL {
        let p = redstone_power_internal(
            world,
            offset_pos(pos, dir),
            dir,
            wires_provide_power,
            depth,
        );
        if p >= 15 {
            return 15;
        }
        if p > best {
            best = p;
        }
    }
    best
}

// ============================================================================
// 2a. Repeater & Comparator Logic (`BlockRedstoneRepeater`, `BlockRedstoneComparator`)
// ============================================================================

/// Computes the rear input strength (`0..=15`) entering a diode at `pos` (`BlockRedstoneDiode.calculateInputStrength`).
fn diode_rear_input_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    facing: Face,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    let rear_pos = offset_pos(pos, facing);
    let mut power = redstone_power_internal(world, rear_pos, facing, wires_provide_power, depth);
    if power >= 15 {
        return 15;
    }
    let rear_state = world.get_block_state(rear_pos);
    if blocks::block_id(rear_state) == redstone_blocks::REDSTONE_WIRE {
        power = power.max(blocks::meta(rear_state) & 0x0F);
    }
    power
}

/// Computes the maximum side power (`0..=15`) entering a diode at `pos`.
///
/// - When `only_diodes == true` (repeaters), only perpendicular repeaters/comparators count.
/// - When `only_diodes == false` (comparators), redstone wire and any `can_provide_power` block's
///   strong power count (`BlockRedstoneDiode.getPowerOnSide`).
fn diode_side_power_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    facing: Face,
    only_diodes: bool,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    let mut best = 0u8;
    for side_dir in [rotate_y_cw(facing), rotate_y_ccw(facing)] {
        let side_pos = offset_pos(pos, side_dir);
        let side_state = world.get_block_state(side_pos);
        let side_id = blocks::block_id(side_state);
        let allowed = if only_diodes {
            is_diode(side_id)
        } else {
            can_provide_power(side_id)
        };
        if !allowed {
            continue;
        }
        let p = if side_id == redstone_blocks::REDSTONE_WIRE {
            blocks::meta(side_state) & 0x0F
        } else {
            strong_power_internal(world, side_pos, side_dir, wires_provide_power, depth)
        };
        if p > best {
            best = p;
        }
    }
    best
}

/// Returns `true` if the repeater at `pos` is currently side-locked by a powered perpendicular
/// repeater or comparator (`BlockRedstoneRepeater.isLocked`).
pub fn is_repeater_locked<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos) -> bool {
    let state = world.get_block_state(pos);
    if !is_repeater(blocks::block_id(state)) {
        return false;
    }
    let facing = horizontal_from_meta(blocks::meta(state));
    diode_side_power_internal(world, pos, facing, true, true, 0) > 0
}

/// Returns `true` if the diode at `pos` is pointing directly into another diode (repeater or
/// comparator) not facing away (`BlockRedstoneDiode.isFacingTowardsRepeater`).
fn is_facing_towards_diode<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos) -> bool {
    let state = world.get_block_state(pos);
    if !is_diode(blocks::block_id(state)) {
        return false;
    }
    let out_dir = opposite_face(horizontal_from_meta(blocks::meta(state)));
    let front_state = world.get_block_state(offset_pos(pos, out_dir));
    is_diode(blocks::block_id(front_state))
        && horizontal_from_meta(blocks::meta(front_state)) != out_dir
}

/// Evaluates whether a repeater at `pos` should schedule an update and pushes it into `queue`
/// with exact 1.8.9 priority (`-3` facing diode, `-2` turning off, `-1` turning on) and delay
/// (`((meta >> 2) + 1) * 2` game ticks).
pub fn schedule_repeater_update<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    current_world_tick: u64,
    queue: &mut ScheduledTickQueue,
) -> bool {
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    if !is_repeater(id) || is_repeater_locked(world, pos) {
        return false;
    }
    let meta = blocks::meta(state);
    let is_powered = id == redstone_blocks::POWERED_REPEATER;
    let should_power = diode_rear_input_internal(world, pos, horizontal_from_meta(meta), true, 0) > 0;
    if is_powered == should_power || queue.is_pending(pos, id) {
        return false;
    }
    let priority = if is_facing_towards_diode(world, pos) {
        -3
    } else if is_powered {
        -2
    } else {
        -1
    };
    queue.schedule(pos, id, repeater_delay_ticks(meta), priority, current_world_tick)
}

/// Executes a scheduled tick for a repeater at `pos` (`BlockRedstoneDiode.updateTick`).
///
/// Returns `true` if the repeater's block state changed.
pub fn tick_repeater<W: RedstoneWorld + ?Sized>(
    world: &mut W,
    pos: BlockPos,
    current_world_tick: u64,
    queue: &mut ScheduledTickQueue,
) -> bool {
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    if !is_repeater(id) || is_repeater_locked(world, pos) {
        return false;
    }
    let meta = blocks::meta(state);
    let is_powered = id == redstone_blocks::POWERED_REPEATER;
    let should_power = diode_rear_input_internal(world, pos, horizontal_from_meta(meta), true, 0) > 0;

    if is_powered && !should_power {
        world.set_block_state(pos, make_state(redstone_blocks::UNPOWERED_REPEATER, meta));
        true
    } else if !is_powered {
        world.set_block_state(pos, make_state(redstone_blocks::POWERED_REPEATER, meta));
        if !should_power {
            // Short 1-tick pulse extension: schedule turn-off after full repeater delay at priority -1.
            queue.schedule(
                pos,
                redstone_blocks::POWERED_REPEATER,
                repeater_delay_ticks(meta),
                -1,
                current_world_tick,
            );
        }
        true
    } else {
        false
    }
}

/// Computes the rear input strength for a comparator at `pos`, including vanilla 1.8.9 container
/// comparator overrides directly behind the comparator or behind an intervening normal cube
/// (`BlockRedstoneComparator.calculateInputStrength`).
#[cfg(test)]
fn comparator_input_strength<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos) -> u8 {
    let state = world.get_block_state(pos);
    if !is_comparator(blocks::block_id(state)) {
        return 0;
    }
    comparator_input_strength_internal(world, pos, horizontal_from_meta(blocks::meta(state)), true, 0)
}

fn comparator_input_strength_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    facing: Face,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    let mut strength = diode_rear_input_internal(world, pos, facing, wires_provide_power, depth);
    let rear_pos = offset_pos(pos, facing);
    let rear_state = world.get_block_state(rear_pos);
    if let Some(override_val) = world.comparator_input_override(rear_pos) {
        strength = override_val.min(15);
    } else if strength < 15 && is_normal_cube(rear_state) {
        let behind_pos = offset_pos(rear_pos, facing);
        if let Some(override_val) = world.comparator_input_override(behind_pos) {
            strength = override_val.min(15);
        }
    }
    strength
}

/// Computes the exact 1.8.9 output signal (`0..=15`) of a comparator at `pos` in either
/// Compare (`meta & 0x4 == 0`) or Subtract (`meta & 0x4 != 0`) mode.
fn calculate_comparator_output<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos) -> u8 {
    let state = world.get_block_state(pos);
    if !is_comparator(blocks::block_id(state)) {
        return 0;
    }
    calculate_comparator_output_internal(world, pos, state, true, 0)
}

fn calculate_comparator_output_internal<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    state: u16,
    wires_provide_power: bool,
    depth: u8,
) -> u8 {
    let meta = blocks::meta(state);
    let facing = horizontal_from_meta(meta);
    let rear = comparator_input_strength_internal(world, pos, facing, wires_provide_power, depth);
    let side = diode_side_power_internal(world, pos, facing, false, wires_provide_power, depth);
    let subtract_mode = (meta & 0x04) != 0;

    if subtract_mode {
        rear.saturating_sub(side)
    } else if rear >= side {
        rear
    } else {
        0
    }
}

/// Evaluates whether a comparator at `pos` should be powered (`BlockRedstoneComparator.shouldBePowered`).
fn comparator_should_be_powered<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos) -> bool {
    let state = world.get_block_state(pos);
    if !is_comparator(blocks::block_id(state)) {
        return false;
    }
    let facing = horizontal_from_meta(blocks::meta(state));
    let rear = comparator_input_strength_internal(world, pos, facing, true, 0);
    if rear >= 15 {
        return true;
    }
    if rear == 0 {
        return false;
    }
    let side = diode_side_power_internal(world, pos, facing, false, true, 0);
    side == 0 || rear >= side
}

/// Schedules a 2-tick comparator update into `queue` if its computed output or powered state differs
/// from its current state (`BlockRedstoneComparator.updateState`).
pub fn schedule_comparator_update<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    current_world_tick: u64,
    queue: &mut ScheduledTickQueue,
) -> bool {
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    if !is_comparator(id) || queue.is_pending(pos, id) {
        return false;
    }
    let meta = blocks::meta(state);
    let is_powered = id == redstone_blocks::POWERED_COMPARATOR || (meta & 0x08) != 0;
    let should_power = comparator_should_be_powered(world, pos);
    let next_out = calculate_comparator_output(world, pos);
    let prev_out = world.comparator_output_signal(pos).unwrap_or(0);

    if next_out != prev_out || is_powered != should_power {
        let priority = if is_facing_towards_diode(world, pos) {
            -1
        } else {
            0
        };
        return queue.schedule(pos, id, COMPARATOR_DELAY_TICKS, priority, current_world_tick);
    }
    false
}

/// Executes a scheduled tick for a comparator at `pos`, matching `BlockRedstoneComparator.updateTick`
/// & `onStateChange` (`BlockRedstoneComparator.java:178-208`):
/// - Always uses block ID `149` (`UNPOWERED_COMPARATOR`), migrating any legacy `150`
///   (`POWERED_COMPARATOR`) to `149` and encoding active state strictly via metadata bit `0x08`.
/// - Returns the newly computed output signal (`0..=15`).
pub fn tick_comparator<W: RedstoneWorld + ?Sized>(world: &mut W, pos: BlockPos) -> Option<u8> {
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    if !is_comparator(id) {
        return None;
    }
    let meta = blocks::meta(state);
    let output = calculate_comparator_output(world, pos);
    let should_power = comparator_should_be_powered(world, pos);
    let new_meta = if should_power {
        meta | 0x08
    } else {
        meta & !0x08
    };
    let new_state = make_state(redstone_blocks::UNPOWERED_COMPARATOR, new_meta);
    if new_state != state {
        world.set_block_state(pos, new_state);
    }
    Some(output)
}

// ============================================================================
// 2b. Redstone Wire Network Propagation (`BlockRedstoneWire`)
// ============================================================================

/// Returns `true` if a redstone wire at `receiver` can read wire power from a redstone wire at
/// `sender` according to exact 1.8.9 `BlockRedstoneWire.calculateCurrentChanges` rules:
///
/// - Same Y (`dy == 0`, horizontally adjacent): always connected.
/// - Step up (`dy == +1`): `adj = (sender.x, receiver.y, sender.z)` must be a normal cube AND
///   `receiver.up()` must NOT be a normal cube (opaque top-block cut).
/// - Step down (`dy == -1`): `adj = (sender.x, receiver.y, sender.z)` must NOT be a normal cube
///   (so glowstone/glass/slabs allow signal UP while blocking signal DOWN).
fn can_wire_read_from<W: RedstoneWorld + ?Sized>(
    world: &W,
    receiver: BlockPos,
    sender: BlockPos,
) -> bool {
    let dx = (sender.x - receiver.x).abs();
    let dz = (sender.z - receiver.z).abs();
    if dx + dz != 1 {
        return false;
    }
    let dy = sender.y - receiver.y;
    let adj = BlockPos::new(sender.x, receiver.y, sender.z);
    match dy {
        0 => true,
        1 => {
            is_normal_cube(world.get_block_state(adj))
                && !is_normal_cube(world.get_block_state(offset_pos(receiver, Face::Up)))
        }
        -1 => !is_normal_cube(world.get_block_state(adj)),
        _ => false,
    }
}

/// Collects all wire neighbors that either send to or receive from `pos`.
fn push_adjacent_wires<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    out: &mut Vec<BlockPos>,
) {
    let up_normal = is_normal_cube(world.get_block_state(offset_pos(pos, Face::Up)));
    for dir in HORIZONTAL_FACES {
        let adj = offset_pos(pos, dir);
        let adj_state = world.get_block_state(adj);
        if blocks::block_id(adj_state) == redstone_blocks::REDSTONE_WIRE {
            out.push(adj);
        }
        let adj_normal = is_normal_cube(adj_state);
        // Step up candidate: pos -> adj.up() (requires !up_normal; note glowstone lets adj.up() read pos even when !adj_normal!)
        let up_adj = offset_pos(adj, Face::Up);
        if blocks::block_id(world.get_block_state(up_adj)) == redstone_blocks::REDSTONE_WIRE
            && !up_normal
        {
            out.push(up_adj);
        }
        // Step down candidate: pos -> adj.down() (requires !adj_normal)
        let down_adj = offset_pos(adj, Face::Down);
        if blocks::block_id(world.get_block_state(down_adj)) == redstone_blocks::REDSTONE_WIRE
            && !adj_normal
        {
            out.push(down_adj);
        }
    }
}

/// Propagates exact Minecraft 1.8.9 redstone wire power (`0..=15`) across the entire connected
/// dust network touching `origin`.
///
/// - Handles 15-block linear attenuation (`15 -> 14 -> ... -> 1 -> 0`).
/// - Handles turning OFF (including closed wire loops decaying cleanly to `0`).
/// - Handles 1-block vertical step-up and step-down, opaque top-block cuts, and glowstone/glass
///   one-way upward diodes.
/// - Works whether `origin` is a redstone wire block or a power source / block adjacent to wires.
///
/// Returns a list of `(pos, new_power)` for every redstone wire whose metadata power changed.
pub fn update_redstone_wire_network<W: RedstoneWorld + ?Sized>(
    world: &mut W,
    origin: BlockPos,
) -> Vec<(BlockPos, u8)> {
    // 1. Seed BFS with origin (if wire) and all nearby wires (handles source/block updates at origin).
    let mut seeds = Vec::new();
    if blocks::block_id(world.get_block_state(origin)) == redstone_blocks::REDSTONE_WIRE {
        seeds.push(origin);
    } else {
        for dir in Face::ALL {
            let block_pos = offset_pos(origin, dir);
            if blocks::block_id(world.get_block_state(block_pos)) == redstone_blocks::REDSTONE_WIRE {
                seeds.push(block_pos);
            }
        }
        // Also catch wires diagonally stepped around a newly placed/removed solid block at origin.
        for dir in HORIZONTAL_FACES {
            let adj = offset_pos(origin, dir);
            for v in [Face::Up, Face::Down] {
                let block_pos = offset_pos(adj, v);
                if blocks::block_id(world.get_block_state(block_pos)) == redstone_blocks::REDSTONE_WIRE {
                    seeds.push(block_pos);
                }
            }
        }
    }

    if seeds.is_empty() {
        return Vec::new();
    }

    // 2. Discover the full connected wire component.
    let mut component: Vec<BlockPos> = Vec::new();
    let mut index_of: HashMap<BlockPos, usize> = HashMap::new();
    let mut bfs = VecDeque::new();

    for seed in seeds {
        if let std::collections::hash_map::Entry::Vacant(e) = index_of.entry(seed) {
            e.insert(component.len());
            component.push(seed);
            bfs.push_back(seed);
        }
    }

    let mut scratch_neighbors = Vec::with_capacity(12);
    while let Some(pos) = bfs.pop_front() {
        scratch_neighbors.clear();
        push_adjacent_wires(world, pos, &mut scratch_neighbors);
        for &nb in &scratch_neighbors {
            // Include undirected reachability across any directed wire link so power-off propagates everywhere.
            if (can_wire_read_from(world, pos, nb) || can_wire_read_from(world, nb, pos))
                && !index_of.contains_key(&nb)
            {
                index_of.insert(nb, component.len());
                component.push(nb);
                bfs.push_back(nb);
            }
        }
    }

    // 3. Evaluate external (non-wire) power at every wire in the component (canProvidePower = false).
    let mut power = vec![0u8; component.len()];
    let mut buckets: [Vec<usize>; 16] = std::array::from_fn(|_| Vec::new());

    for (idx, &pos) in component.iter().enumerate() {
        let ext = indirect_power_internal(world, pos, false, 0);
        power[idx] = ext;
        if ext > 0 {
            buckets[ext as usize].push(idx);
        }
    }

    // 4. Exact 15-down-to-1 bucketed relaxation along directed 1.8.9 wire edges.
    for level in (1usize..=15).rev() {
        let next_level = (level - 1) as u8;
        let mut cursor = 0;
        while cursor < buckets[level].len() {
            let u_idx = buckets[level][cursor];
            cursor += 1;
            if power[u_idx] as usize != level {
                continue;
            }
            let u_pos = component[u_idx];
            scratch_neighbors.clear();
            push_adjacent_wires(world, u_pos, &mut scratch_neighbors);
            for &v_pos in &scratch_neighbors {
                if !can_wire_read_from(world, v_pos, u_pos) {
                    continue;
                }
                if let Some(&v_idx) = index_of.get(&v_pos)
                    && next_level > power[v_idx]
                {
                    power[v_idx] = next_level;
                    if next_level > 0 {
                        buckets[next_level as usize].push(v_idx);
                    }
                }
            }
        }
    }

    // 5. Commit changed wire states back to the world.
    let mut changed = Vec::new();
    for (idx, &pos) in component.iter().enumerate() {
        let new_p = power[idx];
        let old_state = world.get_block_state(pos);
        let new_state = make_state(redstone_blocks::REDSTONE_WIRE, new_p);
        if old_state != new_state {
            world.set_block_state(pos, new_state);
            changed.push((pos, new_p));
        }
    }

    changed
}

// ============================================================================
// 2c. Redstone Torch Burnout Tracker (`BlockRedstoneTorch`)
// ============================================================================

/// Outcome of executing a scheduled redstone torch tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorchTickResult {
    Unchanged,
    TurnedOff,
    TurnedOn,
    BurnedOut,
    StayedBurnedOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TorchToggle {
    pos: BlockPos,
    tick: u64,
}

/// Exact vanilla 1.8.9 redstone torch burnout tracker (`BlockRedstoneTorch.toggles`).
///
/// Tracks torch off-transitions in a sliding 60-tick window (`current_tick - toggle.tick <= 60`).
/// A torch burns out once it records `>= 8` toggles within 60 ticks and schedules a 160-tick
/// cooldown re-check.
#[derive(Debug, Clone, Default)]
pub struct RedstoneTorchBurnoutTracker {
    toggles: VecDeque<TorchToggle>,
}

impl RedstoneTorchBurnoutTracker {
    /// Creates an empty burnout tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all recorded toggles.
    pub fn clear(&mut self) {
        self.toggles.clear();
    }

    /// Prunes entries strictly older than 60 ticks (`current_world_tick - toggle.tick > 60`),
    /// matching `BlockRedstoneTorch.updateTick`.
    pub fn prune(&mut self, current_world_tick: u64) {
        while let Some(front) = self.toggles.front() {
            if current_world_tick.saturating_sub(front.tick) > TORCH_BURNOUT_WINDOW_TICKS {
                self.toggles.pop_front();
            } else {
                break;
            }
        }
    }

    /// Records a torch toggle at `pos` at `current_world_tick`, prunes expired entries, and
    /// returns `true` if `pos` has now reached burnout (`>= 8` toggles within 60 ticks).
    pub fn record_toggle(&mut self, pos: BlockPos, current_world_tick: u64) -> bool {
        self.prune(current_world_tick);
        self.toggles.push_back(TorchToggle {
            pos,
            tick: current_world_tick,
        });
        self.count_at(pos) >= TORCH_BURNOUT_THRESHOLD
    }

    /// Returns `true` if `pos` is currently burned out (`>= 8` toggles within the last 60 ticks),
    /// without recording a new toggle.
    pub fn is_burned_out(&mut self, pos: BlockPos, current_world_tick: u64) -> bool {
        self.prune(current_world_tick);
        self.count_at(pos) >= TORCH_BURNOUT_THRESHOLD
    }

    /// Returns how many toggles at `pos` are currently within the 60-tick window.
    pub fn recent_toggle_count(&self, pos: BlockPos, current_world_tick: u64) -> usize {
        self.toggles
            .iter()
            .filter(|t| {
                t.pos == pos
                    && current_world_tick.saturating_sub(t.tick) <= TORCH_BURNOUT_WINDOW_TICKS
            })
            .count()
    }

    #[inline]
    fn count_at(&self, pos: BlockPos) -> usize {
        self.toggles.iter().filter(|t| t.pos == pos).count()
    }
}

/// Returns `true` if the redstone torch at `pos` receives power through its support block
/// (`BlockRedstoneTorch.shouldBeOff`).
fn torch_should_be_off<W: RedstoneWorld + ?Sized>(world: &W, pos: BlockPos) -> bool {
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    if id != redstone_blocks::REDSTONE_TORCH && id != redstone_blocks::UNLIT_REDSTONE_TORCH {
        return false;
    }
    let attach_dir = opposite_face(torch_facing(blocks::meta(state)));
    is_side_powered(world, offset_pos(pos, attach_dir), attach_dir)
}

/// Evaluates whether a redstone torch at `pos` needs a scheduled update (2 ticks) on neighbor
/// change (`BlockRedstoneTorch.onNeighborBlockChange`).
pub fn schedule_torch_update<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    current_world_tick: u64,
    queue: &mut ScheduledTickQueue,
) -> bool {
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    let is_on = match id {
        redstone_blocks::REDSTONE_TORCH => true,
        redstone_blocks::UNLIT_REDSTONE_TORCH => false,
        _ => return false,
    };
    if is_on == torch_should_be_off(world, pos) {
        queue.schedule(pos, id, TORCH_DELAY_TICKS, 0, current_world_tick)
    } else {
        false
    }
}

/// Executes a scheduled tick for a redstone torch (`75`/`76`) at `pos`, matching
/// `BlockRedstoneTorch.updateTick` including exact 8-toggle/60-tick burnout and 160-tick cooldown.
pub fn tick_redstone_torch<W: RedstoneWorld + ?Sized>(
    world: &mut W,
    pos: BlockPos,
    current_world_tick: u64,
    burnout: &mut RedstoneTorchBurnoutTracker,
    queue: &mut ScheduledTickQueue,
) -> TorchTickResult {
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);
    let is_on = match id {
        redstone_blocks::REDSTONE_TORCH => true,
        redstone_blocks::UNLIT_REDSTONE_TORCH => false,
        _ => return TorchTickResult::Unchanged,
    };
    let meta = blocks::meta(state);
    let should_off = torch_should_be_off(world, pos);
    burnout.prune(current_world_tick);

    if is_on {
        if should_off {
            world.set_block_state(pos, make_state(redstone_blocks::UNLIT_REDSTONE_TORCH, meta));
            if burnout.record_toggle(pos, current_world_tick) {
                queue.schedule(
                    pos,
                    redstone_blocks::UNLIT_REDSTONE_TORCH,
                    TORCH_BURNOUT_COOLDOWN_TICKS,
                    0,
                    current_world_tick,
                );
                TorchTickResult::BurnedOut
            } else {
                TorchTickResult::TurnedOff
            }
        } else {
            TorchTickResult::Unchanged
        }
    } else if !should_off {
        if !burnout.is_burned_out(pos, current_world_tick) {
            world.set_block_state(pos, make_state(redstone_blocks::REDSTONE_TORCH, meta));
            TorchTickResult::TurnedOn
        } else {
            TorchTickResult::StayedBurnedOut
        }
    } else {
        TorchTickResult::Unchanged
    }
}

// ============================================================================
// 3. Piston Push/Pull Solver (`BlockPistonBase` & `BlockPistonStructureHelper`)
// ============================================================================

/// Exact Minecraft 1.8.9 `Block.getMobilityFlag()` / `Material.getMaterialMobility()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PistonMobility {
    /// Flag `0`: pushed and pulled normally.
    Normal = 0,
    /// Flag `1`: destroyed when pushed into; never pulled or stuck to slime blocks.
    Destroy = 1,
    /// Flag `2`: completely immovable; blocks piston movement.
    Block = 2,
}

/// Returns `true` if `block_id` implements `ITileEntityProvider` in vanilla 1.8.9.
#[inline]
pub const fn is_tile_entity_provider(block_id: u16) -> bool {
    matches!(
        block_id,
        redstone_blocks::DISPENSER
            | redstone_blocks::NOTEBLOCK
            | redstone_blocks::PISTON_EXTENSION
            | redstone_blocks::MOB_SPAWNER
            | redstone_blocks::CHEST
            | redstone_blocks::FURNACE
            | redstone_blocks::LIT_FURNACE
            | redstone_blocks::STANDING_SIGN
            | redstone_blocks::WALL_SIGN
            | redstone_blocks::JUKEBOX
            | redstone_blocks::ENCHANTING_TABLE
            | redstone_blocks::BREWING_STAND
            | redstone_blocks::END_PORTAL
            | redstone_blocks::ENDER_CHEST
            | redstone_blocks::COMMAND_BLOCK
            | redstone_blocks::BEACON
            | redstone_blocks::FLOWER_POT
            | redstone_blocks::SKULL
            | redstone_blocks::TRAPPED_CHEST
            | redstone_blocks::UNPOWERED_COMPARATOR
            | redstone_blocks::POWERED_COMPARATOR
            | redstone_blocks::DAYLIGHT_DETECTOR
            | redstone_blocks::HOPPER
            | redstone_blocks::DROPPER
            | redstone_blocks::STANDING_BANNER
            | redstone_blocks::WALL_BANNER
            | redstone_blocks::DAYLIGHT_DETECTOR_INVERTED
    )
}

/// Returns `true` if `block_id` has unbreakable hardness (`-1.0F`) in vanilla 1.8.9.
#[inline]
pub const fn is_unbreakable(block_id: u16) -> bool {
    matches!(
        block_id,
        redstone_blocks::BEDROCK
            | redstone_blocks::PISTON_EXTENSION
            | redstone_blocks::PORTAL
            | redstone_blocks::END_PORTAL
            | redstone_blocks::END_PORTAL_FRAME
            | redstone_blocks::COMMAND_BLOCK
            | redstone_blocks::BARRIER
    )
}

/// Exact vanilla 1.8.9 `Block.getMobilityFlag()` for any 16-bit block state.
#[inline]
pub const fn piston_mobility(state: u16) -> PistonMobility {
    match blocks::block_id(state) {
        // Mobility flag 2 (immovable materials: anvil, portal, piston, barrier)
        redstone_blocks::STICKY_PISTON
        | redstone_blocks::PISTON
        | redstone_blocks::PISTON_HEAD
        | redstone_blocks::PISTON_EXTENSION
        | redstone_blocks::PORTAL
        | redstone_blocks::END_PORTAL
        | redstone_blocks::ANVIL
        | redstone_blocks::BARRIER => PistonMobility::Block,

        // Mobility flag 1 (destroyed when pushed: liquids, plants/crops, flowers, leaves, torches,
        // redstone circuits except rails, pressure plates, doors, beds, pumpkins/melons, cake, etc.)
        6 // sapling
        | redstone_blocks::FLOWING_WATER
        | redstone_blocks::WATER
        | redstone_blocks::FLOWING_LAVA
        | redstone_blocks::LAVA
        | 18 // leaves
        | redstone_blocks::BED
        | 30 // cobweb
        | 31 // tallgrass
        | 32 // deadbush
        | 37 // yellow_flower
        | 38 // red_flower
        | 39 // brown_mushroom
        | 40 // red_mushroom
        | redstone_blocks::TORCH
        | redstone_blocks::FIRE
        | redstone_blocks::REDSTONE_WIRE
        | 59 // wheat
        | 64 // wooden_door
        | 65 // ladder
        | redstone_blocks::LEVER
        | redstone_blocks::STONE_PRESSURE_PLATE
        | 71 // iron_door
        | redstone_blocks::WOODEN_PRESSURE_PLATE
        | redstone_blocks::UNLIT_REDSTONE_TORCH
        | redstone_blocks::REDSTONE_TORCH
        | redstone_blocks::STONE_BUTTON
        | 78 // snow_layer
        | 81 // cactus
        | 83 // reeds
        | 86 // pumpkin
        | 91 // lit_pumpkin
        | 92 // cake
        | redstone_blocks::UNPOWERED_REPEATER
        | redstone_blocks::POWERED_REPEATER
        | 103 // melon_block
        | 104 // pumpkin_stem
        | 105 // melon_stem
        | 106 // vine
        | 111 // waterlily
        | 115 // nether_wart
        | 122 // dragon_egg
        | 127 // cocoa
        | redstone_blocks::TRIPWIRE_HOOK
        | redstone_blocks::TRIPWIRE
        | redstone_blocks::FLOWER_POT
        | 141 // carrots
        | 142 // potatoes
        | redstone_blocks::WOODEN_BUTTON
        | redstone_blocks::SKULL
        | redstone_blocks::LIGHT_WEIGHTED_PRESSURE_PLATE
        | redstone_blocks::HEAVY_WEIGHTED_PRESSURE_PLATE
        | redstone_blocks::UNPOWERED_COMPARATOR
        | redstone_blocks::POWERED_COMPARATOR
        | 161 // leaves2
        | 175 // double_plant
        | 193..=197 => PistonMobility::Destroy, // spruce/birch/jungle/acacia/dark_oak doors

        // Mobility flag 0 (movable — including rails 27/28/66/157, ice 79, carpet 171, slime 165)
        _ => PistonMobility::Normal,
    }
}

/// Exact vanilla 1.8.9 `BlockPistonBase.canPush(block, world, pos, moveDir, allowDestroy)`.
pub fn can_push_block<W: RedstoneWorld + ?Sized>(
    world: &W,
    pos: BlockPos,
    move_dir: Face,
    allow_destroy: bool,
) -> bool {
    let state = world.get_block_state(pos);
    let id = blocks::block_id(state);

    if id == redstone_blocks::OBSIDIAN {
        return false;
    }
    if pos.y < 0 || (move_dir == Face::Down && pos.y == 0) {
        return false;
    }
    if pos.y > 255 || (move_dir == Face::Up && pos.y == 255) {
        return false;
    }

    if id == redstone_blocks::PISTON || id == redstone_blocks::STICKY_PISTON {
        // Extended pistons cannot be pushed; retracted pistons can.
        if (blocks::meta(state) & 0x08) != 0 {
            return false;
        }
    } else {
        if is_unbreakable(id) {
            return false;
        }
        match piston_mobility(state) {
            PistonMobility::Block => return false,
            PistonMobility::Destroy => return allow_destroy,
            PistonMobility::Normal => {}
        }
    }

    !is_tile_entity_provider(id)
}

/// Exact vanilla 1.8.9 `BlockPistonBase.shouldBeExtended`, including quasi-connectivity (BUD).
pub fn should_piston_extend<W: RedstoneWorld + ?Sized>(
    world: &W,
    piston_pos: BlockPos,
    facing: Face,
) -> bool {
    for dir in Face::ALL {
        if dir != facing && is_side_powered(world, offset_pos(piston_pos, dir), dir) {
            return true;
        }
    }
    if is_side_powered(world, piston_pos, Face::Down) {
        return true;
    }
    let above = offset_pos(piston_pos, Face::Up);
    for dir in Face::ALL {
        if dir != Face::Down && is_side_powered(world, offset_pos(above, dir), dir) {
            return true;
        }
    }
    false
}

/// Resolved piston move plan listing exact blocks to move and blocks to destroy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PistonMovePlan {
    pub piston_pos: BlockPos,
    pub facing: Face,
    pub move_direction: Face,
    pub is_sticky: bool,
    pub extending: bool,
    /// Ordered blocks to shift by 1 along `move_direction` (applied in reverse order).
    pub to_move: Vec<BlockPos>,
    /// Blocks crushed/popped into air by the movement.
    pub to_destroy: Vec<BlockPos>,
}

/// Exact 1-to-1 Rust port of `net.minecraft.block.state.BlockPistonStructureHelper`.
#[derive(Debug, Clone)]
pub struct PistonStructureSolver {
    piston_pos: BlockPos,
    facing: Face,
    extending: bool,
    block_to_move: BlockPos,
    move_direction: Face,
    to_move: Vec<BlockPos>,
    to_destroy: Vec<BlockPos>,
}

impl PistonStructureSolver {
    /// Creates a structure solver for a piston at `piston_pos` facing `facing`.
    ///
    /// - `extending == true`: pushes starting at `piston_pos + facing` along `facing`.
    /// - `extending == false`: pulls starting at `piston_pos + 2*facing` along `opposite_face(facing)`.
    pub fn new(piston_pos: BlockPos, facing: Face, extending: bool) -> Self {
        let (move_direction, block_to_move) = if extending {
            (facing, offset_pos(piston_pos, facing))
        } else {
            (opposite_face(facing), offset_pos_n(piston_pos, facing, 2))
        };
        Self {
            piston_pos,
            facing,
            extending,
            block_to_move,
            move_direction,
            to_move: Vec::new(),
            to_destroy: Vec::new(),
        }
    }

    /// Solves whether the piston can move its target structure (`BlockPistonStructureHelper.canMove`).
    pub fn solve<W: RedstoneWorld + ?Sized>(&mut self, world: &W) -> bool {
        self.to_move.clear();
        self.to_destroy.clear();

        let state = world.get_block_state(self.block_to_move);
        if !can_push_block(world, self.block_to_move, self.move_direction, false) {
            if piston_mobility(state) != PistonMobility::Destroy {
                return false;
            }
            self.to_destroy.push(self.block_to_move);
            return true;
        }

        if !self.add_block_line(world, self.block_to_move) {
            return false;
        }

        let mut i = 0;
        while i < self.to_move.len() {
            let pos = self.to_move[i];
            if blocks::block_id(world.get_block_state(pos)) == redstone_blocks::SLIME_BLOCK
                && !self.add_branching_blocks(world, pos)
            {
                return false;
            }
            i += 1;
        }

        true
    }

    /// Consumes the solver and produces a [`PistonMovePlan`] (call after `solve` returns `true`).
    pub fn into_plan(self, is_sticky: bool) -> PistonMovePlan {
        PistonMovePlan {
            piston_pos: self.piston_pos,
            facing: self.facing,
            move_direction: self.move_direction,
            is_sticky,
            extending: self.extending,
            to_move: self.to_move,
            to_destroy: self.to_destroy,
        }
    }

    /// Blocks scheduled to move (valid after `solve`).
    #[inline]
    pub fn blocks_to_move(&self) -> &[BlockPos] {
        &self.to_move
    }

    /// Blocks scheduled to be destroyed (valid after `solve`).
    #[inline]
    pub fn blocks_to_destroy(&self) -> &[BlockPos] {
        &self.to_destroy
    }

    /// Treats the retracting piston's own head space (`piston_pos + facing`) as air when solving
    /// a retraction before the caller has cleared the piston head.
    #[inline]
    fn effective_block_state<W: RedstoneWorld + ?Sized>(&self, world: &W, pos: BlockPos) -> u16 {
        let state = world.get_block_state(pos);
        if !self.extending
            && pos == offset_pos(self.piston_pos, self.facing)
            && blocks::block_id(state) == redstone_blocks::PISTON_HEAD
        {
            return redstone_blocks::AIR;
        }
        state
    }

    /// Exact port of `BlockPistonStructureHelper.func_177251_a` (addBlockLine).
    fn add_block_line<W: RedstoneWorld + ?Sized>(&mut self, world: &W, origin: BlockPos) -> bool {
        let mut state = self.effective_block_state(world, origin);
        if blocks::block_id(state) == redstone_blocks::AIR {
            return true;
        }
        if !can_push_block(world, origin, self.move_direction, false) {
            return true;
        }
        if origin == self.piston_pos {
            return true;
        }
        if self.to_move.contains(&origin) {
            return true;
        }

        let mut count_behind: usize = 1;
        if count_behind + self.to_move.len() > MAX_PISTON_PUSH {
            return false;
        }

        let opp_dir = opposite_face(self.move_direction);
        while blocks::block_id(state) == redstone_blocks::SLIME_BLOCK {
            let back_pos = offset_pos_n(origin, opp_dir, count_behind as i32);
            state = self.effective_block_state(world, back_pos);
            if blocks::block_id(state) == redstone_blocks::AIR
                || !can_push_block(world, back_pos, self.move_direction, false)
                || back_pos == self.piston_pos
            {
                break;
            }
            count_behind += 1;
            if count_behind + self.to_move.len() > MAX_PISTON_PUSH {
                return false;
            }
        }

        let mut added_count: usize = 0;
        for step in (0..count_behind).rev() {
            self.to_move.push(offset_pos_n(origin, opp_dir, step as i32));
            added_count += 1;
        }

        let mut step_fwd: i32 = 1;
        loop {
            let fwd_pos = offset_pos_n(origin, self.move_direction, step_fwd);
            if let Some(existing_idx) = self.to_move.iter().position(|&p| p == fwd_pos) {
                self.reorder_list_at_collision(added_count, existing_idx);
                let end_idx = (existing_idx + added_count).min(self.to_move.len().saturating_sub(1));
                for idx in 0..=end_idx {
                    let check_pos = self.to_move[idx];
                    if blocks::block_id(world.get_block_state(check_pos))
                        == redstone_blocks::SLIME_BLOCK
                        && !self.add_branching_blocks(world, check_pos)
                    {
                        return false;
                    }
                }
                return true;
            }

            let fwd_state = self.effective_block_state(world, fwd_pos);
            if blocks::block_id(fwd_state) == redstone_blocks::AIR {
                return true;
            }
            if !can_push_block(world, fwd_pos, self.move_direction, true)
                || fwd_pos == self.piston_pos
            {
                return false;
            }
            if piston_mobility(fwd_state) == PistonMobility::Destroy {
                self.to_destroy.push(fwd_pos);
                return true;
            }
            if self.to_move.len() >= MAX_PISTON_PUSH {
                return false;
            }

            self.to_move.push(fwd_pos);
            added_count += 1;
            step_fwd += 1;
        }
    }

    /// Exact port of `BlockPistonStructureHelper.func_177255_a` (reorderListAtCollision).
    fn reorder_list_at_collision(&mut self, added_count: usize, existing_idx: usize) {
        let split = self.to_move.len() - added_count;
        let head = self.to_move[..existing_idx].to_vec();
        let tail = self.to_move[split..].to_vec();
        let middle = self.to_move[existing_idx..split].to_vec();
        self.to_move.clear();
        self.to_move.extend_from_slice(&head);
        self.to_move.extend_from_slice(&tail);
        self.to_move.extend_from_slice(&middle);
    }

    /// Exact port of `BlockPistonStructureHelper.func_177250_b` (addBranchingBlocks).
    fn add_branching_blocks<W: RedstoneWorld + ?Sized>(
        &mut self,
        world: &W,
        slime_pos: BlockPos,
    ) -> bool {
        let move_axis = face_axis(self.move_direction);
        for dir in Face::ALL {
            if face_axis(dir) != move_axis && !self.add_block_line(world, offset_pos(slime_pos, dir))
            {
                return false;
            }
        }
        true
    }
}

/// Executes a piston extend or retract operation on `world`, matching `BlockPistonBase.doMove`
/// and `onBlockEventReceived`.
///
/// - When `extend == true`: solves with [`PistonStructureSolver`]; returns `None` without mutating
///   `world` if blocked (immovable block or `> 12` blocks). Otherwise destroys `to_destroy`, shifts
///   `to_move` by 1 block along `facing`, places `PISTON_HEAD (34)`, and marks the piston base
///   extended (bit `0x8`).
/// - When `extend == false`: retracts the piston head and clears bit `0x8` on the piston base.
///   For sticky pistons (`is_sticky == true`), if the block at `piston_pos + 2*facing` is pullable
///   (`can_push_block(..., allow_destroy = false)` and normal mobility or piston), solves and pulls
///   the attached structure (including slime-linked blocks up to 12); if the pull structure is
///   blocked or non-pullable, the sticky piston still retracts its head cleanly leaving the blocks
///   behind (matching vanilla 1.8.9).
pub fn execute_piston_move<W: RedstoneWorld + ?Sized>(
    world: &mut W,
    piston_pos: BlockPos,
    facing: Face,
    is_sticky: bool,
    extend: bool,
) -> Option<PistonMovePlan> {
    let base_id = if is_sticky {
        redstone_blocks::STICKY_PISTON
    } else {
        redstone_blocks::PISTON
    };
    let head_pos = offset_pos(piston_pos, facing);

    if extend {
        let mut solver = PistonStructureSolver::new(piston_pos, facing, true);
        if !solver.solve(world) {
            return None;
        }
        let plan = solver.into_plan(is_sticky);

        for &pos in plan.to_destroy.iter().rev() {
            world.set_block_state(pos, redstone_blocks::AIR);
        }
        for &pos in plan.to_move.iter().rev() {
            let moved_state = world.get_block_state(pos);
            world.set_block_state(pos, redstone_blocks::AIR);
            world.set_block_state(offset_pos(pos, plan.move_direction), moved_state);
        }

        let head_meta = (facing as u8) | if is_sticky { 0x08 } else { 0 };
        world.set_block_state(head_pos, make_state(redstone_blocks::PISTON_HEAD, head_meta));
        world.set_block_state(piston_pos, make_state(base_id, (facing as u8) | 0x08));

        Some(plan)
    } else {
        // Clear head first (matches BlockPistonBase.doMove line 285) and retract base.
        if blocks::block_id(world.get_block_state(head_pos)) == redstone_blocks::PISTON_HEAD {
            world.set_block_state(head_pos, redstone_blocks::AIR);
        }
        world.set_block_state(piston_pos, make_state(base_id, facing as u8));

        let pull_dir = opposite_face(facing);
        if !is_sticky {
            return Some(PistonMovePlan {
                piston_pos,
                facing,
                move_direction: pull_dir,
                is_sticky: false,
                extending: false,
                to_move: Vec::new(),
                to_destroy: Vec::new(),
            });
        }

        let pull_pos = offset_pos_n(piston_pos, facing, 2);
        let pull_state = world.get_block_state(pull_pos);
        let pull_id = blocks::block_id(pull_state);
        let can_start_pull = pull_id != redstone_blocks::AIR
            && can_push_block(world, pull_pos, pull_dir, false)
            && (piston_mobility(pull_state) == PistonMobility::Normal
                || pull_id == redstone_blocks::PISTON
                || pull_id == redstone_blocks::STICKY_PISTON);

        if can_start_pull {
            let mut solver = PistonStructureSolver::new(piston_pos, facing, false);
            if solver.solve(world) {
                let plan = solver.into_plan(true);
                for &pos in plan.to_destroy.iter().rev() {
                    world.set_block_state(pos, redstone_blocks::AIR);
                }
                for &pos in plan.to_move.iter().rev() {
                    let moved_state = world.get_block_state(pos);
                    world.set_block_state(pos, redstone_blocks::AIR);
                    world.set_block_state(offset_pos(pos, plan.move_direction), moved_state);
                }
                return Some(plan);
            }
        }

        Some(PistonMovePlan {
            piston_pos,
            facing,
            move_direction: pull_dir,
            is_sticky: true,
            extending: false,
            to_move: Vec::new(),
            to_destroy: Vec::new(),
        })
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn floor_world() -> ClientWorld {
        let mut world = ClientWorld::new();
        for z in -16..=32 {
            for x in -16..=32 {
                world.set_block(x, 63, z, blocks::STONE);
            }
        }
        world
    }

    // ------------------------------------------------------------------------
    // 1. Scheduled Tick Queue Tests
    // ------------------------------------------------------------------------

    #[test]
    fn scheduled_tick_queue_ordering_and_deduplication() {
        let mut q = ScheduledTickQueue::new();
        let a = BlockPos::new(1, 64, 0);
        let b = BlockPos::new(2, 64, 0);
        let c = BlockPos::new(3, 64, 0);
        let d = BlockPos::new(4, 64, 0);

        // Schedule out of order with different times, priorities, and insertion IDs.
        assert!(q.schedule(a, redstone_blocks::REDSTONE_TORCH, 2, 0, 10)); // tick 12, prio 0, id 0
        assert!(q.schedule(b, redstone_blocks::UNPOWERED_REPEATER, 2, -3, 10)); // tick 12, prio -3, id 1
        assert!(q.schedule(c, redstone_blocks::UNPOWERED_REPEATER, 2, -1, 10)); // tick 12, prio -1, id 2
        assert!(q.schedule(d, redstone_blocks::REDSTONE_TORCH, 2, 0, 10)); // tick 12, prio 0, id 3
        assert!(q.schedule(a, redstone_blocks::POWERED_REPEATER, 4, -2, 10)); // tick 14, different block_id!

        // Duplicate (pos, block_id) must be deduplicated!
        assert!(!q.schedule(a, redstone_blocks::REDSTONE_TORCH, 1, -5, 10));
        assert!(q.is_pending(a, redstone_blocks::REDSTONE_TORCH));
        assert_eq!(q.len(), 5);

        // Nothing due at tick 11.
        assert!(q.drain_due(11).is_empty());
        assert_eq!(q.len(), 5);

        // At tick 12: exact order by (scheduled_tick, priority, tick_entry_id): b (-3), c (-1), a (0, id 0), d (0, id 3).
        let due12 = q.drain_due(12);
        assert_eq!(due12.len(), 4);
        assert_eq!(due12[0].pos, b);
        assert_eq!(due12[0].priority, -3);
        assert_eq!(due12[1].pos, c);
        assert_eq!(due12[1].priority, -1);
        assert_eq!(due12[2].pos, a);
        assert_eq!(due12[2].tick_entry_id, 0);
        assert_eq!(due12[3].pos, d);
        assert_eq!(due12[3].tick_entry_id, 3);

        // Once drained, (a, REDSTONE_TORCH) can be scheduled again.
        assert!(!q.is_pending(a, redstone_blocks::REDSTONE_TORCH));
        assert!(q.schedule(a, redstone_blocks::REDSTONE_TORCH, 2, 0, 12)); // tick 14

        // At tick 14: (a, POWERED_REPEATER, prio -2) runs before (a, REDSTONE_TORCH, prio 0).
        let due14 = q.drain_due(14);
        assert_eq!(due14.len(), 2);
        assert_eq!(due14[0].block_id, redstone_blocks::POWERED_REPEATER);
        assert_eq!(due14[1].block_id, redstone_blocks::REDSTONE_TORCH);
        assert!(q.is_empty());
    }

    #[test]
    fn scheduled_tick_queue_capped_drain_and_cancel() {
        let mut q = ScheduledTickQueue::new();
        for x in 0..10 {
            assert!(q.schedule(BlockPos::new(x, 64, 0), redstone_blocks::REDSTONE_TORCH, 1, 0, 0));
        }
        assert!(q.cancel(BlockPos::new(5, 64, 0), redstone_blocks::REDSTONE_TORCH));
        assert!(!q.is_pending(BlockPos::new(5, 64, 0), redstone_blocks::REDSTONE_TORCH));
        assert_eq!(q.len(), 9);

        let batch1 = q.drain_due_capped(1, 4);
        assert_eq!(batch1.len(), 4);
        assert_eq!(q.len(), 5);
        let batch2 = q.drain_due(1);
        assert_eq!(batch2.len(), 5);
        assert!(q.is_empty());
    }

    // ------------------------------------------------------------------------
    // 2. Redstone Power Sources & 15-Block Dust Decay Tests
    // ------------------------------------------------------------------------

    #[test]
    fn redstone_sources_weak_and_strong_power_parity() {
        let mut sim = RedstoneSimWorld::new();
        for x in 0..20 {
            sim.set_block_state(BlockPos::new(x, 63, 0), blocks::STONE);
        }

        // Redstone block (152): weak 15 all sides, strong 0.
        let rb = BlockPos::new(0, 64, 0);
        sim.set_block_state(rb, make_state(redstone_blocks::REDSTONE_BLOCK, 0));
        for side in Face::ALL {
            assert_eq!(weak_power(&sim, rb, side), 15);
            assert_eq!(strong_power(&sim, rb, side), 0);
        }

        // Lever (69) on floor (meta 5 = UP_Z, bit 0x8 = powered -> meta 13):
        // weak 15 all sides, strong 15 ONLY on side == Up (into floor block below).
        let lev = BlockPos::new(2, 64, 0);
        sim.set_block_state(lev, make_state(redstone_blocks::LEVER, 5 | 0x08));
        for side in Face::ALL {
            assert_eq!(weak_power(&sim, lev, side), 15);
            let expected_strong = if side == Face::Up { 15 } else { 0 };
            assert_eq!(strong_power(&sim, lev, side), expected_strong);
        }
        // Unpowered lever gives 0.
        sim.set_block_state(lev, make_state(redstone_blocks::LEVER, 5));
        assert_eq!(weak_power(&sim, lev, Face::Up), 0);
        assert_eq!(strong_power(&sim, lev, Face::Up), 0);

        // Stone Button (77) attached to East face of wall (facing=East=1, powered=0x8 -> meta 9).
        let btn = BlockPos::new(4, 64, 0);
        sim.set_block_state(btn, make_state(redstone_blocks::STONE_BUTTON, 1 | 0x08));
        assert_eq!(weak_power(&sim, btn, Face::North), 15);
        assert_eq!(strong_power(&sim, btn, Face::East), 15);
        assert_eq!(strong_power(&sim, btn, Face::West), 0);

        // Wooden Button (143) on floor (facing=Up=5, powered=0x8 -> meta 13).
        let wbtn = BlockPos::new(6, 64, 0);
        sim.set_block_state(wbtn, make_state(redstone_blocks::WOODEN_BUTTON, 5 | 0x08));
        assert_eq!(strong_power(&sim, wbtn, Face::Up), 15);
        assert_eq!(strong_power(&sim, wbtn, Face::Down), 0);

        // Stone Pressure Plate (70) & Heavy Weighted Pressure Plate (148).
        let spp = BlockPos::new(8, 64, 0);
        sim.set_block_state(spp, make_state(redstone_blocks::STONE_PRESSURE_PLATE, 1));
        assert_eq!(weak_power(&sim, spp, Face::North), 15);
        assert_eq!(strong_power(&sim, spp, Face::Up), 15);
        assert_eq!(strong_power(&sim, spp, Face::North), 0);

        let wpp = BlockPos::new(10, 64, 0);
        sim.set_block_state(wpp, make_state(redstone_blocks::HEAVY_WEIGHTED_PRESSURE_PLATE, 7));
        assert_eq!(weak_power(&sim, wpp, Face::East), 7);
        assert_eq!(strong_power(&sim, wpp, Face::Up), 7);
        assert_eq!(strong_power(&sim, wpp, Face::Down), 0);

        // Daylight Detector (151) & Inverted (178): weak = meta, strong = 0.
        let dd = BlockPos::new(12, 64, 0);
        sim.set_block_state(dd, make_state(redstone_blocks::DAYLIGHT_DETECTOR, 11));
        assert_eq!(weak_power(&sim, dd, Face::East), 11);
        assert_eq!(strong_power(&sim, dd, Face::Up), 0);
        let ddi = BlockPos::new(13, 64, 0);
        sim.set_block_state(ddi, make_state(redstone_blocks::DAYLIGHT_DETECTOR_INVERTED, 4));
        assert_eq!(weak_power(&sim, ddi, Face::East), 4);
        assert_eq!(strong_power(&sim, ddi, Face::Up), 0);

        // Trapped Chest (146): weak = players clamped to 15, strong = weak on side == Up.
        let tc = BlockPos::new(15, 64, 0);
        sim.set_block_state(tc, make_state(redstone_blocks::TRAPPED_CHEST, 2));
        sim.trapped_chest_users.insert(tc, 3);
        assert_eq!(weak_power(&sim, tc, Face::East), 3);
        assert_eq!(strong_power(&sim, tc, Face::Up), 3);
        assert_eq!(strong_power(&sim, tc, Face::East), 0);
        sim.trapped_chest_users.insert(tc, 42);
        assert_eq!(weak_power(&sim, tc, Face::East), 15);
    }

    #[test]
    fn redstone_wire_15_block_decay_and_turnoff() {
        let mut world = floor_world();
        // Redstone block at x = 0, dust line at x = 1..=16.
        let source = BlockPos::new(0, 64, 0);
        world.set_block_state(source, make_state(redstone_blocks::REDSTONE_BLOCK, 0));
        for x in 1..=16 {
            world.set_block_state(
                BlockPos::new(x, 64, 0),
                make_state(redstone_blocks::REDSTONE_WIRE, 0),
            );
        }

        let changed = update_redstone_wire_network(&mut world, BlockPos::new(1, 64, 0));
        assert_eq!(changed.len(), 15);

        for x in 1..=16 {
            let state = world.get_block_state(BlockPos::new(x, 64, 0));
            let expected = (16i32 - x).max(0) as u8;
            assert_eq!(blocks::meta(state), expected, "dust power mismatch at x={x}");
        }

        // Remove power source -> entire line decays cleanly back to 0.
        world.set_block_state(source, redstone_blocks::AIR);
        update_redstone_wire_network(&mut world, source);
        for x in 1..=16 {
            let state = world.get_block_state(BlockPos::new(x, 64, 0));
            assert_eq!(blocks::meta(state), 0, "dust failed to turn off at x={x}");
        }
    }

    #[test]
    fn redstone_wire_vertical_step_opaque_cut_and_glowstone_diode() {
        let mut world = floor_world();
        // Source at (0, 64, 0), dust at (1, 64, 0), stone ledge at (2, 64, 0) with dust on top (2, 65, 0) & (3, 65, 0).
        world.set_block_state(
            BlockPos::new(0, 64, 0),
            make_state(redstone_blocks::REDSTONE_BLOCK, 0),
        );
        world.set_block_state(
            BlockPos::new(1, 64, 0),
            make_state(redstone_blocks::REDSTONE_WIRE, 0),
        );
        world.set_block_state(BlockPos::new(2, 64, 0), blocks::STONE);
        world.set_block_state(BlockPos::new(3, 64, 0), blocks::STONE);
        world.set_block_state(
            BlockPos::new(2, 65, 0),
            make_state(redstone_blocks::REDSTONE_WIRE, 0),
        );
        world.set_block_state(
            BlockPos::new(3, 65, 0),
            make_state(redstone_blocks::REDSTONE_WIRE, 0),
        );

        update_redstone_wire_network(&mut world, BlockPos::new(1, 64, 0));
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(1, 64, 0))), 15);
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(2, 65, 0))), 14);
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(3, 65, 0))), 13);

        // Place an opaque stone block at (1, 65, 0) directly above the lower dust -> cuts the step!
        world.set_block_state(BlockPos::new(1, 65, 0), blocks::STONE);
        update_redstone_wire_network(&mut world, BlockPos::new(2, 65, 0));
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(1, 64, 0))), 15);
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(2, 65, 0))), 0);
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(3, 65, 0))), 0);

        // Glowstone one-way upward diode test:
        // Replace ledge at (2, 64, 0) with glowstone (89) and remove cutting stone at (1, 65, 0).
        world.set_block_state(BlockPos::new(1, 65, 0), redstone_blocks::AIR);
        world.set_block_state(BlockPos::new(2, 64, 0), blocks::GLOWSTONE);

        // Signal from bottom (1, 64, 0) travels UP onto glowstone (2, 65, 0)!
        update_redstone_wire_network(&mut world, BlockPos::new(1, 64, 0));
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(2, 65, 0))), 14);

        // Now move source to top (3, 65, 0) and remove bottom source -> signal CANNOT go DOWN off glowstone!
        world.set_block_state(BlockPos::new(0, 64, 0), redstone_blocks::AIR);
        world.set_block_state(
            BlockPos::new(3, 65, 0),
            make_state(redstone_blocks::REDSTONE_BLOCK, 0),
        );
        update_redstone_wire_network(&mut world, BlockPos::new(2, 65, 0));
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(2, 65, 0))), 15);
        assert_eq!(blocks::meta(world.get_block_state(BlockPos::new(1, 64, 0))), 0);
    }

    // ------------------------------------------------------------------------
    // 3. Redstone Torch Inversion & 8-Toggle Burnout Tests
    // ------------------------------------------------------------------------

    #[test]
    fn redstone_torch_inversion_and_8_toggle_burnout() {
        let mut world = floor_world();
        let mut queue = ScheduledTickQueue::new();
        let mut burnout = RedstoneTorchBurnoutTracker::new();

        // Stone block at (0, 64, 0), lever at (-1, 64, 0) attached to West face (facing=West=2, meta 2),
        // wall redstone torch attached to East face of stone at (1, 64, 0) (facing=East=1).
        let block = BlockPos::new(0, 64, 0);
        let lever = BlockPos::new(-1, 64, 0);
        let torch = BlockPos::new(1, 64, 0);

        world.set_block_state(block, blocks::STONE);
        world.set_block_state(lever, make_state(redstone_blocks::LEVER, 2)); // unpowered, attached to East (block)
        world.set_block_state(torch, make_state(redstone_blocks::REDSTONE_TORCH, 1)); // lit, facing East

        // Torch outputs weak 15 to East/North/South/Up/Down, 0 to West (its support block), strong 15 upward only.
        assert_eq!(weak_power(&world, torch, Face::West), 15); // target at East queries side=West
        assert_eq!(weak_power(&world, torch, Face::East), 0); // support block at West queries side=East
        assert_eq!(strong_power(&world, torch, Face::Down), 15); // block above torch queries side=Down
        assert_eq!(strong_power(&world, torch, Face::West), 0);
        assert!(!torch_should_be_off(&world, torch));

        // Flip lever ON -> stone block is strongly powered -> torch schedules off in 2 ticks.
        world.set_block_state(lever, make_state(redstone_blocks::LEVER, 2 | 0x08));
        assert!(torch_should_be_off(&world, torch));
        assert!(schedule_torch_update(&world, torch, 10, &mut queue));
        assert!(queue.drain_due(11).is_empty());
        let due = queue.drain_due(12);
        assert_eq!(due.len(), 1);
        assert_eq!(
            tick_redstone_torch(&mut world, torch, 12, &mut burnout, &mut queue),
            TorchTickResult::TurnedOff
        );
        assert_eq!(
            blocks::block_id(world.get_block_state(torch)),
            redstone_blocks::UNLIT_REDSTONE_TORCH
        );

        // Rapidly toggle the torch 7 more times (total 8 toggles within 60 ticks) -> must burn out!
        let mut tick = 14u64;
        let mut burned_out = false;
        for cycle in 2..=8 {
            // Turn lever OFF -> torch turns back ON
            world.set_block_state(lever, make_state(redstone_blocks::LEVER, 2));
            let res_on = tick_redstone_torch(&mut world, torch, tick, &mut burnout, &mut queue);
            assert_eq!(res_on, TorchTickResult::TurnedOn, "cycle {cycle} turn-on");
            tick += 2;

            // Turn lever ON -> torch turns OFF (8th toggle triggers burnout!)
            world.set_block_state(lever, make_state(redstone_blocks::LEVER, 2 | 0x08));
            let res_off = tick_redstone_torch(&mut world, torch, tick, &mut burnout, &mut queue);
            if cycle < 8 {
                assert_eq!(res_off, TorchTickResult::TurnedOff);
            } else {
                assert_eq!(res_off, TorchTickResult::BurnedOut);
                burned_out = true;
            }
            tick += 2;
        }
        assert!(burned_out);
        assert!(queue.is_pending(torch, redstone_blocks::UNLIT_REDSTONE_TORCH));

        // While still within 60 ticks of all 8 toggles, turning lever OFF must NOT relight the torch!
        world.set_block_state(lever, make_state(redstone_blocks::LEVER, 2));
        assert_eq!(
            tick_redstone_torch(&mut world, torch, tick, &mut burnout, &mut queue),
            TorchTickResult::StayedBurnedOut
        );
        assert_eq!(
            blocks::block_id(world.get_block_state(torch)),
            redstone_blocks::UNLIT_REDSTONE_TORCH
        );

        // After the 160-tick cooldown fires, the old toggles have expired (> 60 ticks) and torch relights!
        let cooldown_tick = tick - 2 + TORCH_BURNOUT_COOLDOWN_TICKS;
        let due_cooldown = queue.drain_due(cooldown_tick);
        assert_eq!(due_cooldown.len(), 1);
        assert_eq!(
            tick_redstone_torch(&mut world, torch, cooldown_tick, &mut burnout, &mut queue),
            TorchTickResult::TurnedOn
        );
        assert_eq!(
            blocks::block_id(world.get_block_state(torch)),
            redstone_blocks::REDSTONE_TORCH
        );
    }

    // ------------------------------------------------------------------------
    // 4. Repeater Delay & Side-Locking Tests
    // ------------------------------------------------------------------------

    #[test]
    fn repeater_delay_settings_and_side_locking() {
        let mut world = floor_world();
        let mut queue = ScheduledTickQueue::new();

        // Verify exact 1.8.9 repeater delay encoding (1..=4 redstone ticks -> 2, 4, 6, 8 game ticks).
        assert_eq!(repeater_delay_setting(0b00_00), 1);
        assert_eq!(repeater_delay_ticks(0b00_00), 2);
        assert_eq!(repeater_delay_setting(0b01_00), 2);
        assert_eq!(repeater_delay_ticks(0b01_00), 4);
        assert_eq!(repeater_delay_setting(0b10_00), 3);
        assert_eq!(repeater_delay_ticks(0b10_00), 6);
        assert_eq!(repeater_delay_setting(0b11_00), 4);
        assert_eq!(repeater_delay_ticks(0b11_00), 8);

        // Repeater at (0, 64, 0) with FACING = West (meta bits 0..2 = 1), so input is West (-1, 64, 0)
        // and output is East (+1, 64, 0). Set delay = 3 redstone ticks (meta = (2 << 2) | 1 = 9 -> 6 game ticks).
        let rep = BlockPos::new(0, 64, 0);
        let input_wire = BlockPos::new(-1, 64, 0);
        let output_pos = BlockPos::new(1, 64, 0);
        let side_lock_pos = BlockPos::new(0, 64, 1); // South of rep

        world.set_block_state(rep, make_state(redstone_blocks::UNPOWERED_REPEATER, (2 << 2) | 1));
        world.set_block_state(input_wire, make_state(redstone_blocks::REDSTONE_WIRE, 1)); // weak dust signal 1

        // Wire beside repeater does NOT lock it!
        world.set_block_state(side_lock_pos, make_state(redstone_blocks::REDSTONE_WIRE, 15));
        assert!(!is_repeater_locked(&world, rep));

        // Schedule repeater update at tick 100 -> must fire at tick 106 (6 ticks delay).
        assert!(schedule_repeater_update(&world, rep, 100, &mut queue));
        assert!(queue.drain_due(105).is_empty());
        let due = queue.drain_due(106);
        assert_eq!(due.len(), 1);
        assert!(tick_repeater(&mut world, rep, 106, &mut queue));
        assert_eq!(
            blocks::block_id(world.get_block_state(rep)),
            redstone_blocks::POWERED_REPEATER
        );

        // Powered repeater amplifies weak dust 1 to full strong+weak power 15 toward East (output_pos queries side=West).
        assert_eq!(weak_power(&world, rep, Face::West), 15);
        assert_eq!(strong_power(&world, rep, Face::West), 15);
        assert_eq!(redstone_power(&world, rep, Face::West), 15);
        assert_eq!(indirect_power(&world, output_pos), 15);
        assert_eq!(weak_power(&world, rep, Face::East), 0);

        // Place a powered repeater at side_lock_pos (0, 64, 1) with FACING = South (0),
        // so its output points North directly into rep's South side -> LOCKS rep!
        world.set_block_state(
            side_lock_pos,
            make_state(redstone_blocks::POWERED_REPEATER, 0),
        );
        assert!(is_repeater_locked(&world, rep));

        // Turn input OFF while locked -> repeater MUST remain powered and refuse to schedule or tick off!
        world.set_block_state(input_wire, make_state(redstone_blocks::REDSTONE_WIRE, 0));
        assert!(!schedule_repeater_update(&world, rep, 110, &mut queue));
        assert!(!tick_repeater(&mut world, rep, 110, &mut queue));
        assert_eq!(
            blocks::block_id(world.get_block_state(rep)),
            redstone_blocks::POWERED_REPEATER
        );

        // Unlock side repeater -> now rep schedules turning off at priority -2 and turns off after 6 ticks!
        world.set_block_state(
            side_lock_pos,
            make_state(redstone_blocks::UNPOWERED_REPEATER, 0),
        );
        assert!(!is_repeater_locked(&world, rep));
        assert!(schedule_repeater_update(&world, rep, 120, &mut queue));
        let due_off = queue.drain_due(126);
        assert_eq!(due_off.len(), 1);
        assert_eq!(due_off[0].priority, -2);
        assert!(tick_repeater(&mut world, rep, 126, &mut queue));
        assert_eq!(
            blocks::block_id(world.get_block_state(rep)),
            redstone_blocks::UNPOWERED_REPEATER
        );
    }

    // ------------------------------------------------------------------------
    // 5. Comparator Compare & Subtract Mode Tests
    // ------------------------------------------------------------------------

    #[test]
    fn comparator_compare_subtract_and_container_read_through() {
        let mut sim = RedstoneSimWorld::new();
        for z in -4..=4 {
            for x in -4..=4 {
                sim.set_block_state(BlockPos::new(x, 63, z), blocks::STONE);
            }
        }

        // Comparator at (0, 64, 0) with FACING = West (1): rear = (-1, 64, 0), output = (1, 64, 0),
        // sides = (0, 64, -1) and (0, 64, 1).
        let comp = BlockPos::new(0, 64, 0);
        let rear = BlockPos::new(-1, 64, 0);
        let side_n = BlockPos::new(0, 64, -1);
        let side_s = BlockPos::new(0, 64, 1);

        // --- COMPARE mode (bit 0x4 = 0): meta = 1 ---
        sim.set_block_state(comp, make_state(redstone_blocks::UNPOWERED_COMPARATOR, 1));
        sim.set_block_state(rear, make_state(redstone_blocks::REDSTONE_WIRE, 10));
        sim.set_block_state(side_n, make_state(redstone_blocks::REDSTONE_WIRE, 6));
        sim.set_block_state(side_s, make_state(redstone_blocks::REDSTONE_WIRE, 0));

        assert_eq!(calculate_comparator_output(&sim, comp), 10);
        assert_eq!(tick_comparator(&mut sim, comp), Some(10));
        assert_eq!(weak_power(&sim, comp, Face::West), 10);
        assert_eq!(strong_power(&sim, comp, Face::West), 10);

        // Side stronger than rear (12 > 10) -> Compare outputs 0!
        sim.set_block_state(side_n, make_state(redstone_blocks::REDSTONE_WIRE, 12));
        assert_eq!(calculate_comparator_output(&sim, comp), 0);
        assert_eq!(tick_comparator(&mut sim, comp), Some(0));
        assert_eq!(weak_power(&sim, comp, Face::West), 0);

        // --- SUBTRACT mode (bit 0x4 = 1): meta = 1 | 4 = 5 ---
        sim.set_block_state(comp, make_state(redstone_blocks::UNPOWERED_COMPARATOR, 1 | 0x04));
        sim.set_block_state(rear, make_state(redstone_blocks::REDSTONE_WIRE, 13));
        sim.set_block_state(side_n, make_state(redstone_blocks::REDSTONE_WIRE, 4));
        sim.set_block_state(side_s, make_state(redstone_blocks::REDSTONE_WIRE, 8)); // max side = 8

        assert_eq!(calculate_comparator_output(&sim, comp), 5); // 13 - 8 = 5
        assert_eq!(tick_comparator(&mut sim, comp), Some(5));
        assert_eq!(weak_power(&sim, comp, Face::West), 5);
        assert_eq!(strong_power(&sim, comp, Face::West), 5);

        // Subtract saturates at 0 when side >= rear (13 - 15 -> 0).
        sim.set_block_state(side_s, make_state(redstone_blocks::REDSTONE_WIRE, 15));
        assert_eq!(calculate_comparator_output(&sim, comp), 0);

        // Container read-through a solid stone block at rear = (-1, 64, 0), chest at (-2, 64, 0)!
        let chest = BlockPos::new(-2, 64, 0);
        sim.set_block_state(rear, blocks::STONE);
        sim.set_block_state(chest, make_state(redstone_blocks::CHEST, 5));
        sim.container_overrides.insert(chest, 11);
        sim.set_block_state(side_n, make_state(redstone_blocks::REDSTONE_WIRE, 3));
        sim.set_block_state(side_s, redstone_blocks::AIR);
        assert_eq!(comparator_input_strength(&sim, comp), 11);
        assert_eq!(calculate_comparator_output(&sim, comp), 8); // 11 - 3 = 8
    }

    // ------------------------------------------------------------------------
    // 6. Piston 12-Block Limit, Immovable Blocks, Destroyables & Slime Tests
    // ------------------------------------------------------------------------

    #[test]
    fn piston_12_block_push_limit_and_retract() {
        let mut world = floor_world();
        let piston = BlockPos::new(0, 64, 0);
        world.set_block_state(piston, make_state(redstone_blocks::PISTON, Face::East as u8));

        // Place 12 stone blocks at x = 1..=12 -> MUST succeed!
        for x in 1..=12 {
            world.set_block_state(BlockPos::new(x, 64, 0), blocks::STONE);
        }
        let plan = execute_piston_move(&mut world, piston, Face::East, false, true)
            .expect("12-block push must succeed");
        assert_eq!(plan.to_move.len(), 12);
        assert!(plan.to_destroy.is_empty());
        assert_eq!(
            world.get_block_state(piston),
            make_state(redstone_blocks::PISTON, (Face::East as u8) | 0x08)
        );
        assert_eq!(
            world.get_block_state(BlockPos::new(1, 64, 0)),
            make_state(redstone_blocks::PISTON_HEAD, Face::East as u8)
        );
        for x in 2..=13 {
            assert_eq!(world.get_block_state(BlockPos::new(x, 64, 0)), blocks::STONE);
        }

        // Retract normal piston -> head removed, stone blocks remain at x = 2..=13.
        let ret = execute_piston_move(&mut world, piston, Face::East, false, false)
            .expect("normal retract must succeed");
        assert!(ret.to_move.is_empty());
        assert_eq!(world.get_block_state(BlockPos::new(1, 64, 0)), redstone_blocks::AIR);
        assert_eq!(world.get_block_state(BlockPos::new(2, 64, 0)), blocks::STONE);

        // Place a 13th stone block at x = 1 (now x = 1..=13 = 13 blocks) -> MUST FAIL!
        world.set_block_state(BlockPos::new(1, 64, 0), blocks::STONE);
        assert!(execute_piston_move(&mut world, piston, Face::East, false, true).is_none());
        // World remains unmutated on failed extend.
        assert_eq!(
            world.get_block_state(piston),
            make_state(redstone_blocks::PISTON, Face::East as u8)
        );
    }

    #[test]
    fn piston_immovable_and_destroyable_blocks() {
        let mut world = floor_world();
        let piston = BlockPos::new(0, 64, 0);

        // All immovable blocks must block extension: Obsidian, Bedrock, Barrier, Chest, Furnace,
        // Sign, Spawner, Command Block, Extended Piston.
        let immovables = [
            make_state(redstone_blocks::OBSIDIAN, 0),
            make_state(redstone_blocks::BEDROCK, 0),
            make_state(redstone_blocks::BARRIER, 0),
            make_state(redstone_blocks::CHEST, 2),
            make_state(redstone_blocks::FURNACE, 2),
            make_state(redstone_blocks::STANDING_SIGN, 0),
            make_state(redstone_blocks::MOB_SPAWNER, 0),
            make_state(redstone_blocks::COMMAND_BLOCK, 0),
            make_state(redstone_blocks::PISTON, (Face::Up as u8) | 0x08),
        ];

        for &blocker in &immovables {
            world.set_block_state(piston, make_state(redstone_blocks::PISTON, Face::East as u8));
            world.set_block_state(BlockPos::new(1, 64, 0), blocks::STONE);
            world.set_block_state(BlockPos::new(2, 64, 0), blocker);
            assert!(
                execute_piston_move(&mut world, piston, Face::East, false, true).is_none(),
                "block state {blocker:#x} must block piston push"
            );
        }

        // Unextended piston CAN be pushed!
        world.set_block_state(piston, make_state(redstone_blocks::PISTON, Face::East as u8));
        world.set_block_state(BlockPos::new(1, 64, 0), make_state(redstone_blocks::PISTON, Face::Up as u8));
        world.set_block_state(BlockPos::new(2, 64, 0), redstone_blocks::AIR);
        let moved_piston = execute_piston_move(&mut world, piston, Face::East, false, true)
            .expect("unextended piston must be pushable");
        assert_eq!(moved_piston.to_move, vec![BlockPos::new(1, 64, 0)]);
        assert_eq!(
            world.get_block_state(BlockPos::new(2, 64, 0)),
            make_state(redstone_blocks::PISTON, Face::Up as u8)
        );

        // Destroyables (torch, flower, redstone wire, wheat, water) are classified in to_destroy!
        let destroyables = [
            make_state(redstone_blocks::TORCH, 5),
            make_state(38, 0), // red_flower
            make_state(redstone_blocks::REDSTONE_WIRE, 0),
            make_state(59, 0), // wheat
            make_state(redstone_blocks::WATER, 0),
        ];
        for &fragile in &destroyables {
            world.set_block_state(piston, make_state(redstone_blocks::PISTON, Face::East as u8));
            world.set_block_state(BlockPos::new(1, 64, 0), blocks::STONE);
            world.set_block_state(BlockPos::new(2, 64, 0), fragile);
            world.set_block_state(BlockPos::new(3, 64, 0), redstone_blocks::AIR);
            let plan = execute_piston_move(&mut world, piston, Face::East, false, true)
                .expect("push into destroyable block must succeed");
            assert_eq!(plan.to_move, vec![BlockPos::new(1, 64, 0)]);
            assert_eq!(plan.to_destroy, vec![BlockPos::new(2, 64, 0)]);
            assert_eq!(world.get_block_state(BlockPos::new(2, 64, 0)), blocks::STONE);
        }
    }

    #[test]
    fn piston_slime_block_push_pull_and_limit() {
        let mut world = floor_world();
        let piston = BlockPos::new(0, 65, 0);
        world.set_block_state(
            piston,
            make_state(redstone_blocks::STICKY_PISTON, Face::East as u8),
        );

        // Build an L-shaped slime assembly:
        // (1, 65, 0) = Slime, (1, 66, 0) = Gold Block (41), (1, 65, 1) = Slime, (2, 65, 1) = Iron Block (42).
        // Put Obsidian at (1, 64, 0) underneath Slime — slime MUST NOT stick to obsidian and still moves!
        world.set_block_state(BlockPos::new(1, 64, 0), make_state(redstone_blocks::OBSIDIAN, 0));
        world.set_block_state(BlockPos::new(1, 65, 0), make_state(redstone_blocks::SLIME_BLOCK, 0));
        world.set_block_state(BlockPos::new(1, 66, 0), make_state(41, 0)); // gold_block
        world.set_block_state(BlockPos::new(1, 65, 1), make_state(redstone_blocks::SLIME_BLOCK, 0));
        world.set_block_state(BlockPos::new(2, 65, 1), make_state(42, 0)); // iron_block
        // Put a torch at (3, 65, 1) in front of the iron block -> must be destroyed!
        world.set_block_state(BlockPos::new(3, 65, 1), make_state(redstone_blocks::TORCH, 5));

        // Extend sticky piston East: moves all 4 blocks + destroys torch, leaves obsidian intact!
        let ext = execute_piston_move(&mut world, piston, Face::East, true, true)
            .expect("slime L-structure extend must succeed");
        assert_eq!(ext.to_move.len(), 4);
        assert_eq!(ext.to_destroy, vec![BlockPos::new(3, 65, 1)]);
        assert_eq!(
            world.get_block_state(BlockPos::new(1, 64, 0)),
            make_state(redstone_blocks::OBSIDIAN, 0)
        );
        assert_eq!(
            world.get_block_state(BlockPos::new(2, 65, 0)),
            make_state(redstone_blocks::SLIME_BLOCK, 0)
        );
        assert_eq!(world.get_block_state(BlockPos::new(2, 66, 0)), make_state(41, 0));
        assert_eq!(
            world.get_block_state(BlockPos::new(2, 65, 1)),
            make_state(redstone_blocks::SLIME_BLOCK, 0)
        );
        assert_eq!(world.get_block_state(BlockPos::new(3, 65, 1)), make_state(42, 0));

        // Retract sticky piston: pulls ALL 4 blocks (including the iron block stuck behind slime) back West!
        let ret = execute_piston_move(&mut world, piston, Face::East, true, false)
            .expect("slime L-structure retract must succeed");
        assert_eq!(ret.to_move.len(), 4);
        assert_eq!(
            world.get_block_state(BlockPos::new(1, 65, 0)),
            make_state(redstone_blocks::SLIME_BLOCK, 0)
        );
        assert_eq!(world.get_block_state(BlockPos::new(1, 66, 0)), make_state(41, 0));
        assert_eq!(
            world.get_block_state(BlockPos::new(1, 65, 1)),
            make_state(redstone_blocks::SLIME_BLOCK, 0)
        );
        assert_eq!(world.get_block_state(BlockPos::new(2, 65, 1)), make_state(42, 0));
        assert_eq!(world.get_block_state(BlockPos::new(3, 65, 1)), redstone_blocks::AIR);

        // Slime structure exceeding 12 blocks (e.g., 13 connected slime blocks) must fail!
        let p2 = BlockPos::new(10, 65, 10);
        world.set_block_state(p2, make_state(redstone_blocks::PISTON, Face::East as u8));
        for dz in 0..13 {
            world.set_block_state(
                BlockPos::new(11, 65, 10 + dz),
                make_state(redstone_blocks::SLIME_BLOCK, 0),
            );
        }
        assert!(execute_piston_move(&mut world, p2, Face::East, false, true).is_none());

        // Removing the 13th slime block leaves 12 -> succeeds!
        world.set_block_state(BlockPos::new(11, 65, 22), redstone_blocks::AIR);
        let ok12 = execute_piston_move(&mut world, p2, Face::East, false, true)
            .expect("12-block slime wall must succeed");
        assert_eq!(ok12.to_move.len(), 12);
    }

    #[test]
    fn redstone_wire_directionality_solid_block_isolation_and_loop_turnoff() {
        let mut world = floor_world();

        // 1. Isolated dust dot powers all 4 horizontal sides and the block below (side == Up),
        //    but never the block above (side == Down).
        let dot = BlockPos::new(0, 64, 0);
        world.set_block_state(dot, make_state(redstone_blocks::REDSTONE_WIRE, 12));
        assert_eq!(weak_power(&world, dot, Face::Up), 12);
        assert_eq!(strong_power(&world, dot, Face::Up), 12);
        assert_eq!(weak_power(&world, dot, Face::Down), 0);
        for side in HORIZONTAL_FACES {
            assert_eq!(weak_power(&world, dot, side), 12);
        }

        // 2. Straight E-W wire at (5, 64, 0) connected to (6, 64, 0) points into West (4, 64, 0)
        //    and does NOT power North/South sides!
        let w1 = BlockPos::new(5, 64, 0);
        let w2 = BlockPos::new(6, 64, 0);
        world.set_block_state(w1, make_state(redstone_blocks::REDSTONE_WIRE, 10));
        world.set_block_state(w2, make_state(redstone_blocks::REDSTONE_WIRE, 11));
        assert_eq!(weak_power(&world, w1, Face::East), 10); // target at West queries side=East
        assert_eq!(weak_power(&world, w1, Face::North), 0); // target at South queries side=North
        assert_eq!(weak_power(&world, w1, Face::South), 0); // target at North queries side=South

        // 3. L-bend: add wire North of w1 at (5, 64, -1) -> now w1 no longer powers West target!
        world.set_block_state(
            BlockPos::new(5, 64, -1),
            make_state(redstone_blocks::REDSTONE_WIRE, 9),
        );
        assert_eq!(weak_power(&world, w1, Face::East), 0);

        // 4. Wire cannot power another wire through a solid block, even though the solid block
        //    receives strong power from the incoming wire!
        let src = BlockPos::new(0, 64, 10);
        let in_wire = BlockPos::new(1, 64, 10);
        let stone = BlockPos::new(2, 64, 10);
        let out_wire = BlockPos::new(3, 64, 10);
        world.set_block_state(src, make_state(redstone_blocks::REDSTONE_BLOCK, 0));
        world.set_block_state(in_wire, make_state(redstone_blocks::REDSTONE_WIRE, 0));
        world.set_block_state(stone, blocks::STONE);
        world.set_block_state(out_wire, make_state(redstone_blocks::REDSTONE_WIRE, 0));

        update_redstone_wire_network(&mut world, in_wire);
        assert_eq!(blocks::meta(world.get_block_state(in_wire)), 15);
        // Stone IS strongly powered by in_wire (so torches/repeaters/pistons see power 15):
        assert_eq!(redstone_power(&world, stone, Face::West), 15);
        // But out_wire on the far side of stone must stay at 0!
        update_redstone_wire_network(&mut world, out_wire);
        assert_eq!(blocks::meta(world.get_block_state(out_wire)), 0);

        // 5. Closed 2x2 wire loop decays completely to 0 when source is removed.
        let loop_src = BlockPos::new(10, 64, 10);
        let ring = [
            BlockPos::new(11, 64, 10),
            BlockPos::new(12, 64, 10),
            BlockPos::new(12, 64, 11),
            BlockPos::new(11, 64, 11),
        ];
        world.set_block_state(loop_src, make_state(redstone_blocks::REDSTONE_BLOCK, 0));
        for &p in &ring {
            world.set_block_state(p, make_state(redstone_blocks::REDSTONE_WIRE, 0));
        }
        update_redstone_wire_network(&mut world, ring[0]);
        assert_eq!(blocks::meta(world.get_block_state(ring[0])), 15);
        assert_eq!(blocks::meta(world.get_block_state(ring[2])), 13);

        world.set_block_state(loop_src, redstone_blocks::AIR);
        update_redstone_wire_network(&mut world, loop_src);
        for &p in &ring {
            assert_eq!(blocks::meta(world.get_block_state(p)), 0);
        }
    }

    #[test]
    fn piston_slime_u_hook_reorders_collision_without_overwriting() {
        let mut world = floor_world();
        let piston = BlockPos::new(0, 65, 0);
        world.set_block_state(piston, make_state(redstone_blocks::PISTON, Face::East as u8));

        // U-hook topology that triggers reorder_list_at_collision:
        // (1,0)=Stone, (2,0)=Slime, (3,0)=Slime,
        // (1,1)=Wool(red), (2,1)=Wool(blue), (3,1)=Slime,
        // (1,2)=Slime, (2,2)=Slime, (3,2)=Slime.
        let wool_red = make_state(35, 14);
        let wool_blue = make_state(35, 11);
        let slime = make_state(redstone_blocks::SLIME_BLOCK, 0);

        world.set_block_state(BlockPos::new(1, 65, 0), blocks::STONE);
        world.set_block_state(BlockPos::new(2, 65, 0), slime);
        world.set_block_state(BlockPos::new(3, 65, 0), slime);
        world.set_block_state(BlockPos::new(1, 65, 1), wool_red);
        world.set_block_state(BlockPos::new(2, 65, 1), wool_blue);
        world.set_block_state(BlockPos::new(3, 65, 1), slime);
        world.set_block_state(BlockPos::new(1, 65, 2), slime);
        world.set_block_state(BlockPos::new(2, 65, 2), slime);
        world.set_block_state(BlockPos::new(3, 65, 2), slime);

        let plan = execute_piston_move(&mut world, piston, Face::East, false, true)
            .expect("9-block slime U-hook must succeed");
        assert_eq!(plan.to_move.len(), 9);
        // Both wool_red and wool_blue must shift +1 East cleanly with zero overwrite!
        assert_eq!(world.get_block_state(BlockPos::new(1, 65, 1)), redstone_blocks::AIR);
        assert_eq!(world.get_block_state(BlockPos::new(2, 65, 1)), wool_red);
        assert_eq!(world.get_block_state(BlockPos::new(3, 65, 1)), wool_blue);
        assert_eq!(world.get_block_state(BlockPos::new(4, 65, 1)), slime);
    }

    #[test]
    fn piston_quasi_connectivity_bud_check() {
        let mut world = floor_world();
        let piston = BlockPos::new(0, 64, 0);
        world.set_block_state(piston, make_state(redstone_blocks::PISTON, Face::East as u8));
        assert!(!should_piston_extend(&world, piston, Face::East));

        // Powering diagonal block at (1, 65, 0) (above + East) triggers 1.8.9 quasi-connectivity!
        world.set_block_state(
            BlockPos::new(1, 65, 0),
            make_state(redstone_blocks::REDSTONE_BLOCK, 0),
        );
        assert!(should_piston_extend(&world, piston, Face::East));
    }
}
