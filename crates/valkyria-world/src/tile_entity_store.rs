//! Client-side Minecraft 1.8.9 `TileEntity` world store and 20 TPS animation engine.
//!
//! Tracks all client-rendered tile entities keyed by [`BlockPos`], maintains a per-chunk
//! spatial index for `O(k)` chunk sync/unload, integrates `S24PacketBlockAction`,
//! `S33PacketUpdateSign`, and `S35PacketUpdateTileEntity`, and advances vanilla-accurate
//! 20 TPS animations for chests, ender chests, enchanting table books, and mob spawners.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::{NbtCompound, NbtTag};

use crate::{ClientWorld, FastHashMap, FastHashSet, SECTIONS_PER_CHUNK, blocks};

/// Numeric Minecraft 1.8.9 block IDs that own client-rendered `TileEntity` state.
pub mod tile_entity_blocks {
    pub const MOB_SPAWNER: u16 = 52;
    pub const CHEST: u16 = 54;
    pub const STANDING_SIGN: u16 = 63;
    pub const WALL_SIGN: u16 = 68;
    pub const STAINED_GLASS: u16 = 95;
    pub const ENCHANTING_TABLE: u16 = 116;
    pub const ENDER_CHEST: u16 = 130;
    pub const COMMAND_BLOCK: u16 = 137;
    pub const BEACON: u16 = 138;
    pub const FLOWER_POT: u16 = 140;
    pub const SKULL: u16 = 144;
    pub const TRAPPED_CHEST: u16 = 146;
    pub const STAINED_GLASS_PANE: u16 = 160;
    pub const STANDING_BANNER: u16 = 176;
    pub const WALL_BANNER: u16 = 177;
}

/// `S35PacketUpdateTileEntity` action IDs in Minecraft 1.8.9 (`NetHandlerPlayClient.java`).
pub mod update_actions {
    pub const MOB_SPAWNER: u8 = 1;
    pub const COMMAND_BLOCK: u8 = 2;
    pub const BEACON: u8 = 3;
    pub const SKULL: u8 = 4;
    pub const FLOWER_POT: u8 = 5;
    pub const BANNER: u8 = 6;
    /// Sign NBT update (`Text1`..`Text4`), emitted by servers using S35 sign updates.
    pub const SIGN: u8 = 9;
}

/// Exact vanilla 1.8.9 `EntitySheep.DYE_TO_RGB` table indexed by block metadata (`0..=15`).
pub const STAINED_GLASS_RGB: [[f32; 3]; 16] = [
    [1.0, 1.0, 1.0],   // 0: White
    [0.85, 0.5, 0.2],  // 1: Orange
    [0.7, 0.3, 0.85],  // 2: Magenta
    [0.4, 0.6, 0.85],  // 3: Light Blue
    [0.9, 0.9, 0.2],   // 4: Yellow
    [0.5, 0.8, 0.1],   // 5: Lime
    [0.95, 0.5, 0.65], // 6: Pink
    [0.3, 0.3, 0.3],   // 7: Gray
    [0.6, 0.6, 0.6],   // 8: Silver
    [0.3, 0.5, 0.6],   // 9: Cyan
    [0.5, 0.25, 0.7],  // 10: Purple
    [0.2, 0.3, 0.7],   // 11: Blue
    [0.4, 0.3, 0.2],   // 12: Brown
    [0.4, 0.5, 0.2],   // 13: Green
    [0.6, 0.2, 0.2],   // 14: Red
    [0.1, 0.1, 0.1],   // 15: Black
];

/// Stored state of a Minecraft 1.8.9 command block (`TileEntityCommandBlock` / `CommandBlockLogic`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandBlockData {
    pub command: String,
    pub last_output: String,
    pub track_output: bool,
}

/// Client-rendered Minecraft 1.8.9 `TileEntity` state variants.
#[derive(Debug, Clone, PartialEq)]
pub enum TileEntityData {
    /// Normal (`54`) or trapped (`146`) chest (`TileEntityChest`).
    Chest {
        is_trapped: bool,
        num_players_using: i32,
        lid_angle: f32,
        prev_lid_angle: f32,
    },
    /// Ender chest (`130`) (`TileEntityEnderChest`).
    EnderChest {
        num_players_using: i32,
        lid_angle: f32,
        prev_lid_angle: f32,
    },
    /// Standing (`63`) or wall (`68`) sign (`TileEntitySign`).
    Sign { lines: [String; 4] },
    /// Mob / player skull (`144`) (`TileEntitySkull`).
    Skull {
        skull_type: u8,
        rotation: u8,
        owner_name: Option<String>,
        owner_id: Option<String>,
        owner_textures_b64: Option<String>,
    },
    /// Standing (`176`) or wall (`177`) banner (`TileEntityBanner`).
    Banner {
        base_color: u8,
        patterns: Vec<(String, u8)>,
    },
    /// Beacon (`138`) (`TileEntityBeacon`).
    Beacon {
        active: bool,
        levels: i32,
        primary_effect: i32,
        secondary_effect: i32,
        beam_color: [f32; 3],
    },
    /// Enchanting table (`116`) floating book (`TileEntityEnchantmentTable`).
    EnchantingTable {
        book_spread: f32,
        prev_book_spread: f32,
        book_rotation: f32,
        prev_book_rotation: f32,
        page_flip: f32,
        prev_page_flip: f32,
    },
    /// Monster spawner (`52`) spinning preview entity (`TileEntityMobSpawner`).
    MobSpawner {
        entity_id: String,
        spin: f64,
        prev_spin: f64,
    },
    /// Flower pot (`140`) (`TileEntityFlowerPot`).
    FlowerPot { item_id: i16, meta: u8 },
    /// Command block (`137`) (`TileEntityCommandBlock` / `CommandBlockLogic`).
    CommandBlock(CommandBlockData),
}

impl TileEntityData {
    /// Create default client `TileEntityData` for a Minecraft 1.8.9 numeric block ID.
    pub fn from_block_id(block_id: u16) -> Option<Self> {
        match block_id {
            tile_entity_blocks::CHEST => Some(Self::Chest {
                is_trapped: false,
                num_players_using: 0,
                lid_angle: 0.0,
                prev_lid_angle: 0.0,
            }),
            tile_entity_blocks::TRAPPED_CHEST => Some(Self::Chest {
                is_trapped: true,
                num_players_using: 0,
                lid_angle: 0.0,
                prev_lid_angle: 0.0,
            }),
            tile_entity_blocks::ENDER_CHEST => Some(Self::EnderChest {
                num_players_using: 0,
                lid_angle: 0.0,
                prev_lid_angle: 0.0,
            }),
            tile_entity_blocks::STANDING_SIGN | tile_entity_blocks::WALL_SIGN => Some(Self::Sign {
                lines: [String::new(), String::new(), String::new(), String::new()],
            }),
            tile_entity_blocks::SKULL => Some(Self::Skull {
                skull_type: 0,
                rotation: 0,
                owner_name: None,
                owner_id: None,
                owner_textures_b64: None,
            }),
            tile_entity_blocks::STANDING_BANNER | tile_entity_blocks::WALL_BANNER => {
                Some(Self::Banner {
                    base_color: 0,
                    patterns: Vec::new(),
                })
            }
            tile_entity_blocks::BEACON => Some(Self::Beacon {
                active: false,
                levels: 0,
                primary_effect: 0,
                secondary_effect: 0,
                beam_color: [1.0, 1.0, 1.0],
            }),
            tile_entity_blocks::ENCHANTING_TABLE => Some(Self::EnchantingTable {
                book_spread: 0.0,
                prev_book_spread: 0.0,
                book_rotation: 0.0,
                prev_book_rotation: 0.0,
                page_flip: 0.0,
                prev_page_flip: 0.0,
            }),
            tile_entity_blocks::MOB_SPAWNER => Some(Self::MobSpawner {
                entity_id: "Pig".to_string(),
                spin: 0.0,
                prev_spin: 0.0,
            }),
            tile_entity_blocks::FLOWER_POT => Some(Self::FlowerPot {
                item_id: 0,
                meta: 0,
            }),
            tile_entity_blocks::COMMAND_BLOCK => Some(Self::CommandBlock(CommandBlockData {
                command: String::new(),
                last_output: String::new(),
                track_output: true,
            })),
            _ => None,
        }
    }

    /// Returns `true` if this tile entity variant is compatible with `block_id`.
    pub fn matches_block_id(&self, block_id: u16) -> bool {
        match (self, block_id) {
            (Self::Chest { is_trapped: false, .. }, tile_entity_blocks::CHEST) => true,
            (Self::Chest { is_trapped: true, .. }, tile_entity_blocks::TRAPPED_CHEST) => true,
            (Self::EnderChest { .. }, tile_entity_blocks::ENDER_CHEST) => true,
            (
                Self::Sign { .. },
                tile_entity_blocks::STANDING_SIGN | tile_entity_blocks::WALL_SIGN,
            ) => true,
            (Self::Skull { .. }, tile_entity_blocks::SKULL) => true,
            (
                Self::Banner { .. },
                tile_entity_blocks::STANDING_BANNER | tile_entity_blocks::WALL_BANNER,
            ) => true,
            (Self::Beacon { .. }, tile_entity_blocks::BEACON) => true,
            (Self::EnchantingTable { .. }, tile_entity_blocks::ENCHANTING_TABLE) => true,
            (Self::MobSpawner { .. }, tile_entity_blocks::MOB_SPAWNER) => true,
            (Self::FlowerPot { .. }, tile_entity_blocks::FLOWER_POT) => true,
            (Self::CommandBlock(_), tile_entity_blocks::COMMAND_BLOCK) => true,
            _ => false,
        }
    }

    /// Linearly interpolated chest/ender-chest lid progress in `0.0..=1.0`.
    pub fn interpolated_lid_angle(&self, partial_ticks: f32) -> Option<f32> {
        let pt = partial_ticks.clamp(0.0, 1.0);
        match *self {
            Self::Chest {
                lid_angle,
                prev_lid_angle,
                ..
            }
            | Self::EnderChest {
                lid_angle,
                prev_lid_angle,
                ..
            } => Some((prev_lid_angle + (lid_angle - prev_lid_angle) * pt).clamp(0.0, 1.0)),
            _ => None,
        }
    }

    /// Exact vanilla 1.8.9 cubic-eased chest/ender-chest lid angle in radians (`0.0..=PI/2`),
    /// matching `TileEntityChestRenderer.java`: `f = 1 - lerp; angle = (1 - f^3) * (PI / 2)`.
    pub fn interpolated_lid_angle_rad(&self, partial_ticks: f32) -> Option<f32> {
        self.interpolated_lid_angle(partial_ticks).map(|lerped| {
            let inv = 1.0 - lerped;
            let eased = 1.0 - inv * inv * inv;
            eased * FRAC_PI_2
        })
    }

    /// Interpolated `(book_spread, book_rotation_rad, page_flip)` for an enchanting table,
    /// using shortest-arc wraparound interpolation for `book_rotation`.
    pub fn interpolated_book_state(&self, partial_ticks: f32) -> Option<(f32, f32, f32)> {
        let pt = partial_ticks.clamp(0.0, 1.0);
        match *self {
            Self::EnchantingTable {
                book_spread,
                prev_book_spread,
                book_rotation,
                prev_book_rotation,
                page_flip,
                prev_page_flip,
            } => {
                let spread = (prev_book_spread + (book_spread - prev_book_spread) * pt).clamp(0.0, 1.0);
                let mut rot_diff = book_rotation - prev_book_rotation;
                while rot_diff >= PI {
                    rot_diff -= TAU;
                }
                while rot_diff < -PI {
                    rot_diff += TAU;
                }
                let rotation = prev_book_rotation + rot_diff * pt;
                let flip = prev_page_flip + (page_flip - prev_page_flip) * pt;
                Some((spread, rotation, flip))
            }
            _ => None,
        }
    }

    /// Wrap-aware interpolated mob spawner spin angle in degrees (`0.0..360.0`).
    pub fn interpolated_spawner_spin(&self, partial_ticks: f32) -> Option<f64> {
        let pt = f64::from(partial_ticks.clamp(0.0, 1.0));
        match *self {
            Self::MobSpawner {
                spin, prev_spin, ..
            } => {
                let mut diff = spin - prev_spin;
                if diff < -180.0 {
                    diff += 360.0;
                } else if diff > 180.0 {
                    diff -= 360.0;
                }
                Some((prev_spin + diff * pt).rem_euclid(360.0))
            }
            _ => None,
        }
    }
}

/// Internal vanilla 1.8.9 `TileEntityEnchantmentTable` animation accumulators.
#[derive(Debug, Clone, PartialEq)]
struct EnchantingAnimState {
    /// Target yaw (`tRot` in `TileEntityEnchantmentTable.java`).
    target_rotation: f32,
    /// Target page-flip position (`field_145932_k` / `flipT`).
    page_flip_target: f32,
    /// Page-flip spring velocity (`field_145929_l` / `flipA`).
    page_flip_velocity: f32,
    /// Tick counter (`tickCount`).
    tick_count: u32,
    /// Deterministic PRNG state seeded from block coordinates.
    rng_state: u64,
}

impl EnchantingAnimState {
    fn for_pos(pos: BlockPos) -> Self {
        // SplitMix64 seed derived from BlockPos so each table flips independently & deterministically.
        let mut s = ((pos.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            ^ ((pos.y as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
            ^ ((pos.z as u64).wrapping_mul(0x94D0_49BB_1331_11EB))
            ^ 0x243F_6A88_85A3_08D3;
        if s == 0 {
            s = 0x517C_C1B7_2722_0A95;
        }
        Self {
            target_rotation: 0.0,
            page_flip_target: 0.0,
            page_flip_velocity: 0.0,
            tick_count: 0,
            rng_state: s,
        }
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        // Xorshift64* step.
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    #[inline]
    fn next_int(&mut self, bound: u32) -> u32 {
        debug_assert!(bound > 0);
        self.next_u32() % bound
    }
}

/// Internal vanilla 1.8.9 `MobSpawnerBaseLogic` client-side spin parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SpawnerAnimState {
    spawn_delay: i16,
    min_spawn_delay: i16,
    required_player_range: f64,
}

impl Default for SpawnerAnimState {
    fn default() -> Self {
        Self {
            spawn_delay: 20,
            min_spawn_delay: 200,
            required_player_range: 16.0,
        }
    }
}

/// One colored vertical segment of a Minecraft 1.8.9 `TileEntityBeacon.BeamSegment`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeaconBeamSegment {
    /// Starting world Y coordinate of this beam segment.
    pub start_y: i32,
    /// Segment RGB tint in `0.0..=1.0`.
    pub color: [f32; 3],
    /// Vertical height in blocks (`>= 1`).
    pub height: i32,
}

/// Client-side manager for all loaded Minecraft 1.8.9 `TileEntity` instances.
#[derive(Debug, Clone, Default)]
pub struct TileEntityStore {
    entities: FastHashMap<BlockPos, TileEntityData>,
    by_chunk: FastHashMap<ChunkPos, FastHashSet<BlockPos>>,
    enchanting_anim: FastHashMap<BlockPos, EnchantingAnimState>,
    spawner_anim: FastHashMap<BlockPos, SpawnerAnimState>,
    beacon_segments: FastHashMap<BlockPos, Vec<BeaconBeamSegment>>,
    revisions: FastHashMap<BlockPos, u64>,
    next_rev: u64,
}

impl TileEntityStore {
    /// Create an empty `TileEntityStore`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of tracked tile entities across all loaded chunks.
    #[inline]
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Returns `true` if no tile entities are tracked.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Remove all tracked tile entities and animation states.
    pub fn clear(&mut self) {
        if !self.entities.is_empty() {
            self.next_rev = self.next_rev.wrapping_add(1).max(1);
        }
        self.entities.clear();
        self.by_chunk.clear();
        self.enchanting_anim.clear();
        self.spawner_anim.clear();
        self.beacon_segments.clear();
        self.revisions.clear();
    }

    /// Monotonic store-wide revision bumped on every TE insert, update, removal, chunk unload,
    /// beacon status refresh, or chest lid state transition (used to cache static chunk TE batches).
    #[inline]
    pub fn store_version(&self) -> u64 {
        self.next_rev
    }

    /// Iterate over all non-empty `(ChunkPos, &FastHashSet<BlockPos>)` tile-entity chunk buckets.
    #[inline]
    pub fn chunks_iter(&self) -> impl Iterator<Item = (&ChunkPos, &FastHashSet<BlockPos>)> {
        self.by_chunk.iter()
    }

    /// Returns the monotonic revision number for the tile entity at `pos` (`0` if absent).
    /// Bumped on every `insert`, `get_mut`, `remove`, or `remove_chunk` so callers can cache
    /// derived meshes (e.g. Sign text) in O(1) without hashing sign text lines every frame.
    #[inline]
    pub fn revision(&self, pos: BlockPos) -> u64 {
        self.revisions.get(&pos).copied().unwrap_or(0)
    }

    #[inline]
    fn bump_revision(&mut self, pos: BlockPos) {
        self.next_rev = self.next_rev.wrapping_add(1).max(1);
        self.revisions.insert(pos, self.next_rev);
    }

    /// Look up a tile entity by world block position.
    #[inline]
    pub fn get(&self, pos: BlockPos) -> Option<&TileEntityData> {
        self.entities.get(&pos)
    }

    /// Mutably look up a tile entity by world block position.
    #[inline]
    pub fn get_mut(&mut self, pos: BlockPos) -> Option<&mut TileEntityData> {
        if self.entities.contains_key(&pos) {
            self.bump_revision(pos);
        }
        self.entities.get_mut(&pos)
    }

    /// Look up stored command block state (`Command`, `LastOutput`, `TrackOutput`) at `pos`.
    #[inline]
    pub fn get_command_block(&self, pos: BlockPos) -> Option<&CommandBlockData> {
        match self.entities.get(&pos) {
            Some(TileEntityData::CommandBlock(data)) => Some(data),
            _ => None,
        }
    }

    /// Insert or replace a tile entity at `pos`, keeping chunk and animation indices synchronized.
    pub fn insert(&mut self, pos: BlockPos, data: TileEntityData) -> Option<TileEntityData> {
        let chunk_pos = pos.chunk_pos();
        self.by_chunk.entry(chunk_pos).or_default().insert(pos);
        match &data {
            TileEntityData::EnchantingTable { .. } => {
                self.enchanting_anim
                    .entry(pos)
                    .or_insert_with(|| EnchantingAnimState::for_pos(pos));
                self.spawner_anim.remove(&pos);
            }
            TileEntityData::MobSpawner { .. } => {
                self.spawner_anim.entry(pos).or_default();
                self.enchanting_anim.remove(&pos);
            }
            _ => {
                self.enchanting_anim.remove(&pos);
                self.spawner_anim.remove(&pos);
            }
        }
        self.bump_revision(pos);
        self.entities.insert(pos, data)
    }

    /// Remove the tile entity at `pos`, if any.
    pub fn remove(&mut self, pos: BlockPos) -> Option<TileEntityData> {
        let removed = self.entities.remove(&pos);
        if removed.is_some() {
            self.next_rev = self.next_rev.wrapping_add(1).max(1);
            self.revisions.remove(&pos);
            let chunk_pos = pos.chunk_pos();
            if let Some(set) = self.by_chunk.get_mut(&chunk_pos) {
                set.remove(&pos);
                if set.is_empty() {
                    self.by_chunk.remove(&chunk_pos);
                }
            }
            self.enchanting_anim.remove(&pos);
            self.spawner_anim.remove(&pos);
            self.beacon_segments.remove(&pos);
        }
        removed
    }

    /// Returns the cached `TileEntityBeacon.BeamSegment` list for a beacon at `pos`.
    pub fn beacon_beam_segments(&self, pos: BlockPos) -> &[BeaconBeamSegment] {
        self.beacon_segments.get(&pos).map_or(&[], Vec::as_slice)
    }

    /// Iterate over all `(BlockPos, &TileEntityData)` entries.
    pub fn iter(&self) -> impl Iterator<Item = (&BlockPos, &TileEntityData)> {
        self.entities.iter()
    }

    /// Iterate over all tile entities currently located in `chunk_pos`.
    pub fn iter_in_chunk(
        &self,
        chunk_pos: ChunkPos,
    ) -> impl Iterator<Item = (BlockPos, &TileEntityData)> {
        self.by_chunk
            .get(&chunk_pos)
            .into_iter()
            .flat_map(move |positions| {
                positions
                    .iter()
                    .filter_map(move |&pos| self.entities.get(&pos).map(|te| (pos, te)))
            })
    }

    /// Returns the vanilla `tickCount` for an enchanting table at `pos` (`0` if absent).
    pub fn enchanting_tick_count(&self, pos: BlockPos) -> u32 {
        self.enchanting_anim.get(&pos).map_or(0, |a| a.tick_count)
    }

    /// Apply a Minecraft 1.8.9 `S24PacketBlockAction` (`receiveClientEvent`).
    ///
    /// - Chest (`54`), Trapped Chest (`146`), and Ender Chest (`130`):
    ///   `param1 == 1` sets `num_players_using = param2 as i32`.
    /// - Mob Spawner (`52`):
    ///   `param1 == 1` resets client spin `spawn_delay` to `min_spawn_delay`.
    pub fn apply_block_action(&mut self, pos: BlockPos, block_id: u16, param1: u8, param2: u8) {
        match block_id {
            tile_entity_blocks::CHEST | tile_entity_blocks::TRAPPED_CHEST => {
                if param1 == 1 {
                    let is_trapped = block_id == tile_entity_blocks::TRAPPED_CHEST;
                    let count = i32::from(param2);
                    match self.entities.get_mut(&pos) {
                        Some(TileEntityData::Chest {
                            is_trapped: trapped,
                            num_players_using,
                            ..
                        }) => {
                            *trapped = is_trapped;
                            *num_players_using = count;
                            self.next_rev = self.next_rev.wrapping_add(1).max(1);
                        }
                        _ => {
                            self.insert(
                                pos,
                                TileEntityData::Chest {
                                    is_trapped,
                                    num_players_using: count,
                                    lid_angle: 0.0,
                                    prev_lid_angle: 0.0,
                                },
                            );
                        }
                    }
                }
            }
            tile_entity_blocks::ENDER_CHEST => {
                if param1 == 1 {
                    let count = i32::from(param2);
                    match self.entities.get_mut(&pos) {
                        Some(TileEntityData::EnderChest {
                            num_players_using, ..
                        }) => {
                            *num_players_using = count;
                            self.next_rev = self.next_rev.wrapping_add(1).max(1);
                        }
                        _ => {
                            self.insert(
                                pos,
                                TileEntityData::EnderChest {
                                    num_players_using: count,
                                    lid_angle: 0.0,
                                    prev_lid_angle: 0.0,
                                },
                            );
                        }
                    }
                }
            }
            tile_entity_blocks::MOB_SPAWNER => {
                if param1 == 1 {
                    if !matches!(self.entities.get(&pos), Some(TileEntityData::MobSpawner { .. })) {
                        self.insert(
                            pos,
                            TileEntityData::MobSpawner {
                                entity_id: "Pig".to_string(),
                                spin: 0.0,
                                prev_spin: 0.0,
                            },
                        );
                    }
                    let state = self.spawner_anim.entry(pos).or_default();
                    state.spawn_delay = state.min_spawn_delay;
                }
            }
            tile_entity_blocks::BEACON => {
                if param1 == 1
                    && !matches!(self.entities.get(&pos), Some(TileEntityData::Beacon { .. }))
                    && let Some(default_te) = TileEntityData::from_block_id(tile_entity_blocks::BEACON)
                {
                    self.insert(pos, default_te);
                }
            }
            _ => {}
        }
    }

    /// Apply a Minecraft 1.8.9 `S24PacketBlockAction` with access to `ClientWorld` so
    /// `TileEntityBeacon.receiveClientEvent(1, _)` immediately recomputes beam segments and pyramid levels.
    pub fn apply_block_action_in_world(
        &mut self,
        world: &ClientWorld,
        pos: BlockPos,
        block_id: u16,
        param1: u8,
        param2: u8,
    ) {
        self.apply_block_action(pos, block_id, param1, param2);
        if block_id == tile_entity_blocks::BEACON && param1 == 1 {
            self.refresh_beacon(world, pos);
        }
    }

    /// Apply a Minecraft 1.8.9 `S33PacketUpdateSign`.
    pub fn apply_update_sign(&mut self, pos: BlockPos, lines: [String; 4]) {
        self.insert(pos, TileEntityData::Sign { lines });
    }

    /// Apply a Minecraft 1.8.9 `S35PacketUpdateTileEntity` carrying an [`NbtTag`].
    ///
    /// Expects `nbt` to be `NbtTag::Compound`; non-compound tags (e.g. `NbtTag::End`) are ignored.
    pub fn apply_update_tile_entity(&mut self, pos: BlockPos, action: u8, nbt: &NbtTag) {
        if let NbtTag::Compound(compound) = nbt {
            self.apply_update_tile_entity_compound(pos, action, compound);
        }
    }

    /// Apply a Minecraft 1.8.9 `S35PacketUpdateTileEntity` directly from an [`NbtCompound`].
    ///
    /// Supports vanilla 1.8.9 actions:
    /// - `1`: Mob Spawner (`EntityId`, `Delay`, `MinSpawnDelay`, `RequiredPlayerRange`)
    /// - `3`: Beacon (`Levels`, `Primary`, `Secondary`, optional `Active`)
    /// - `4`: Skull (`SkullType`, `Rot`, `Owner.Name` / `ExtraType`)
    /// - `5`: Flower Pot (`Item` numeric or resource name, `Data`)
    /// - `6`: Banner (`Base`, `Patterns[{ Pattern, Color }]`)
    /// - `9`: Sign (`Text1`..`Text4`)
    ///
    /// If `action` is unknown but the compound carries `Text1`..`Text4`, sign text is still applied.
    pub fn apply_update_tile_entity_compound(
        &mut self,
        pos: BlockPos,
        action: u8,
        compound: &NbtCompound,
    ) {
        match action {
            update_actions::MOB_SPAWNER => {
                let entity_id = compound
                    .get_string("EntityId")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Pig")
                    .to_string();

                let (spin, prev_spin) = match self.entities.get(&pos) {
                    Some(TileEntityData::MobSpawner {
                        spin, prev_spin, ..
                    }) => (*spin, *prev_spin),
                    _ => (0.0, 0.0),
                };

                self.insert(
                    pos,
                    TileEntityData::MobSpawner {
                        entity_id,
                        spin,
                        prev_spin,
                    },
                );

                let anim = self.spawner_anim.entry(pos).or_default();
                if let Some(delay) = get_i16_lossy(compound, "Delay") {
                    anim.spawn_delay = delay.max(0);
                }
                if let Some(min_delay) = get_i16_lossy(compound, "MinSpawnDelay") {
                    anim.min_spawn_delay = min_delay.max(0);
                }
                if let Some(range) = get_i32_lossy(compound, "RequiredPlayerRange") {
                    anim.required_player_range = f64::from(range.max(0));
                }
            }
            update_actions::COMMAND_BLOCK => {
                let command = compound.get_string("Command").unwrap_or("").to_string();
                let track_output = compound.get_bool("TrackOutput").unwrap_or(true);
                let last_output = if track_output {
                    compound.get_string("LastOutput").unwrap_or("").to_string()
                } else {
                    String::new()
                };
                self.insert(
                    pos,
                    TileEntityData::CommandBlock(CommandBlockData {
                        command,
                        last_output,
                        track_output,
                    }),
                );
            }
            update_actions::BEACON => {
                let levels = get_i32_lossy(compound, "Levels").unwrap_or(0);
                let primary_effect = get_i32_lossy(compound, "Primary").unwrap_or(0);
                let secondary_effect = get_i32_lossy(compound, "Secondary").unwrap_or(0);
                let active = compound.get_bool("Active").unwrap_or(levels > 0);
                let beam_color = match self.entities.get(&pos) {
                    Some(TileEntityData::Beacon { beam_color, .. }) => *beam_color,
                    _ => [1.0, 1.0, 1.0],
                };
                self.insert(
                    pos,
                    TileEntityData::Beacon {
                        active,
                        levels,
                        primary_effect,
                        secondary_effect,
                        beam_color,
                    },
                );
            }
            update_actions::SKULL => {
                let skull_type = get_i32_lossy(compound, "SkullType").unwrap_or(0).clamp(0, 255) as u8;
                let rotation = get_i32_lossy(compound, "Rot").unwrap_or(0).rem_euclid(16) as u8;
                let (owner_name, owner_id, owner_textures_b64) =
                    extract_skull_owner_profile(compound);
                self.insert(
                    pos,
                    TileEntityData::Skull {
                        skull_type,
                        rotation,
                        owner_name,
                        owner_id,
                        owner_textures_b64,
                    },
                );
            }
            update_actions::FLOWER_POT => {
                let item_id = extract_flower_pot_item_id(compound);
                let meta = get_i32_lossy(compound, "Data").unwrap_or(0).clamp(0, 255) as u8;
                self.insert(pos, TileEntityData::FlowerPot { item_id, meta });
            }
            update_actions::BANNER => {
                let base_color = get_i32_lossy(compound, "Base").unwrap_or(0).clamp(0, 15) as u8;
                let mut patterns = Vec::new();
                if let Some(list) = compound.get_list("Patterns") {
                    for entry in list {
                        if let NbtTag::Compound(pat) = entry
                            && let Some(code) = pat.get_string("Pattern")
                        {
                            let color = get_i32_lossy(pat, "Color").unwrap_or(0).clamp(0, 15) as u8;
                            patterns.push((code.to_string(), color));
                        }
                    }
                }
                self.insert(
                    pos,
                    TileEntityData::Banner {
                        base_color,
                        patterns,
                    },
                );
            }
            update_actions::SIGN => {
                let lines = extract_sign_lines(compound);
                self.insert(pos, TileEntityData::Sign { lines });
            }
            _ => {
                // Graceful fallback if a server sends sign Text1..Text4 under a non-standard action.
                if compound.contains_key("Text1")
                    || compound.contains_key("Text2")
                    || compound.contains_key("Text3")
                    || compound.contains_key("Text4")
                {
                    let lines = extract_sign_lines(compound);
                    self.insert(pos, TileEntityData::Sign { lines });
                }
            }
        }
    }

    /// Synchronize tile entities for a loaded chunk column by scanning its non-empty sections.
    ///
    /// - Auto-registers any `Chest`, `TrappedChest`, `EnderChest`, `Sign`, `EnchantingTable`,
    ///   `Beacon`, `Banner`, `Skull`, `MobSpawner`, or `FlowerPot` blocks found in the chunk.
    /// - Preserves existing `TileEntityData` (e.g. sign lines, beacon levels, lid animation,
    ///   skull owner, banner patterns) when the block type at a position still matches.
    /// - Updates beacon `beam_color` from any stained glass / stained glass panes above it.
    /// - Removes stale tile entities in `chunk_pos` whose blocks are no longer matching tile entities.
    pub fn sync_chunk_blocks(&mut self, world: &ClientWorld, chunk_pos: ChunkPos) {
        let Some(chunk) = world.chunks.get(&chunk_pos) else {
            self.remove_chunk(chunk_pos);
            return;
        };

        let mut seen: FastHashSet<BlockPos> = FastHashSet::default();
        let mut beacons_to_recolor: Vec<BlockPos> = Vec::new();
        let base_wx = chunk_pos.x * 16;
        let base_wz = chunk_pos.z * 16;

        for sec_idx in 0..SECTIONS_PER_CHUNK {
            let Some(sec) = &chunk.sections[sec_idx] else {
                continue;
            };
            if sec.non_air_count == 0 {
                continue;
            }
            let base_wy = (sec_idx * 16) as i32;

            for (idx, &state) in sec.states.iter().enumerate() {
                if state == blocks::AIR {
                    continue;
                }
                let block_id = blocks::block_id(state);
                if !is_tile_entity_block(block_id) {
                    continue;
                }

                let lx = (idx & 0xF) as i32;
                let lz = ((idx >> 4) & 0xF) as i32;
                let ly = (idx >> 8) as i32;
                let pos = BlockPos::new(base_wx + lx, base_wy + ly, base_wz + lz);
                seen.insert(pos);

                let needs_insert = match self.entities.get(&pos) {
                    Some(existing) => !existing.matches_block_id(block_id),
                    None => true,
                };
                if needs_insert && let Some(default_te) = TileEntityData::from_block_id(block_id) {
                    self.insert(pos, default_te);
                }

                if block_id == tile_entity_blocks::BEACON {
                    beacons_to_recolor.push(pos);
                }
            }
        }

        // Remove stale entries in this chunk that are no longer present in the chunk blocks.
        if let Some(existing_positions) = self.by_chunk.get(&chunk_pos) {
            let stale: Vec<BlockPos> = existing_positions
                .iter()
                .copied()
                .filter(|pos| !seen.contains(pos))
                .collect();
            for pos in stale {
                self.remove(pos);
            }
        }

        // Refresh beacon beam segments, sky visibility, and tint from blocks above/below each beacon.
        for beacon_pos in beacons_to_recolor {
            self.refresh_beacon(world, beacon_pos);
        }
    }

    /// Update tile entity registration for a single block change (`S23PacketBlockChange` / `S22`).
    pub fn on_block_change(&mut self, pos: BlockPos, block_state: u16) {
        let block_id = blocks::block_id(block_state);
        if is_tile_entity_block(block_id) {
            let needs_insert = match self.entities.get(&pos) {
                Some(existing) => !existing.matches_block_id(block_id),
                None => true,
            };
            if needs_insert && let Some(default_te) = TileEntityData::from_block_id(block_id) {
                self.insert(pos, default_te);
            }
        } else {
            self.remove(pos);
        }
    }

    /// Recompute vanilla 1.8.9 `TileEntityBeacon.updateSegmentColors()` beam segments, sky check,
    /// and pyramid level check for a single beacon at `pos`.
    pub fn refresh_beacon(&mut self, world: &ClientWorld, pos: BlockPos) {
        let (sky_clear, segments) = Self::compute_beacon_segments(world, pos);
        let pyramid_levels = if sky_clear {
            Self::compute_beacon_pyramid_levels(world, pos)
        } else {
            0
        };
        let top_color = segments
            .last()
            .map_or([1.0, 1.0, 1.0], |seg| seg.color);
        let is_complete = sky_clear && pyramid_levels > 0;
        if let Some(TileEntityData::Beacon {
            active,
            levels,
            beam_color,
            ..
        }) = self.entities.get_mut(&pos)
        {
            *levels = pyramid_levels;
            *active = is_complete;
            *beam_color = top_color;
            self.next_rev = self.next_rev.wrapping_add(1).max(1);
        }
        if is_complete && !segments.is_empty() {
            self.beacon_segments.insert(pos, segments);
        } else {
            self.beacon_segments.remove(&pos);
        }
    }

    /// Recompute beacons in the same `(x, z)` column (or within pyramid radius `4`) after a block change.
    pub fn refresh_beacons_near(&mut self, world: &ClientWorld, changed: BlockPos) {
        let targets: Vec<BlockPos> = self
            .entities
            .iter()
            .filter_map(|(&pos, te)| {
                if !matches!(te, TileEntityData::Beacon { .. }) {
                    return None;
                }
                let same_col_above =
                    pos.x == changed.x && pos.z == changed.z && changed.y >= pos.y;
                let in_pyramid = (changed.x - pos.x).abs() <= 4
                    && (changed.z - pos.z).abs() <= 4
                    && changed.y < pos.y
                    && changed.y >= pos.y - 4;
                if same_col_above || in_pyramid {
                    Some(pos)
                } else {
                    None
                }
            })
            .collect();
        for pos in targets {
            self.refresh_beacon(world, pos);
        }
    }

    /// Recompute all loaded beacons (vanilla `TileEntityBeacon.update()` every 80 ticks).
    pub fn refresh_all_beacons(&mut self, world: &ClientWorld) {
        let targets: Vec<BlockPos> = self
            .entities
            .iter()
            .filter_map(|(&pos, te)| matches!(te, TileEntityData::Beacon { .. }).then_some(pos))
            .collect();
        for pos in targets {
            self.refresh_beacon(world, pos);
        }
    }

    /// Exact vanilla 1.8.9 `TileEntityBeacon.updateSegmentColors()` beam segment scanner
    /// over any block-lookup closure.
    ///
    /// Returns `(sky_clear, segments)`:
    /// - Starts with a white `[1.0, 1.0, 1.0]` segment at `pos.y` of initial height `1`.
    /// - Stained glass (`95`) and stained glass panes (`160`) split/average the beam color.
    /// - Any opaque block (`light_opacity >= 15`) other than bedrock (`7`) blocks the beam completely
    ///   (`sky_clear = false`, empty `segments`).
    pub fn compute_beacon_segments_with<FBlock>(
        pos: BlockPos,
        mut get_block: FBlock,
    ) -> (bool, Vec<BeaconBeamSegment>)
    where
        FBlock: FnMut(BlockPos) -> u16,
    {
        if pos.y >= 256 {
            return (false, Vec::new());
        }
        let mut segments = vec![BeaconBeamSegment {
            start_y: pos.y,
            color: STAINED_GLASS_RGB[0],
            height: 1,
        }];
        let mut first_glass = true;

        for y in (pos.y + 1).max(0)..256 {
            let state = get_block(BlockPos::new(pos.x, y, pos.z));
            let block_id = blocks::block_id(state);
            let glass_rgb = if block_id == tile_entity_blocks::STAINED_GLASS
                || block_id == tile_entity_blocks::STAINED_GLASS_PANE
            {
                STAINED_GLASS_RGB[(blocks::meta(state) & 0x0F) as usize]
            } else {
                // Vanilla TileEntityBeacon.java:104:
                // getLightOpacity() >= 15 && block != Blocks.bedrock
                const BEDROCK_ID: u16 = 7;
                if crate::lighting::block_light_opacity(state) >= 15 && block_id != BEDROCK_ID {
                    return (false, Vec::new());
                }
                if let Some(last) = segments.last_mut() {
                    last.height += 1;
                }
                continue;
            };

            let prev_color = segments.last().map_or(STAINED_GLASS_RGB[0], |s| s.color);
            let next_color = if first_glass {
                glass_rgb
            } else {
                [
                    (prev_color[0] + glass_rgb[0]) * 0.5,
                    (prev_color[1] + glass_rgb[1]) * 0.5,
                    (prev_color[2] + glass_rgb[2]) * 0.5,
                ]
            };

            if let Some(last) = segments.last_mut()
                && last.color == next_color
            {
                last.height += 1;
            } else {
                segments.push(BeaconBeamSegment {
                    start_y: y,
                    color: next_color,
                    height: 1,
                });
            }
            first_glass = false;
        }

        (true, segments)
    }

    /// Exact vanilla 1.8.9 `TileEntityBeacon.updateSegmentColors()` beam segment scanner.
    pub fn compute_beacon_segments(
        world: &ClientWorld,
        pos: BlockPos,
    ) -> (bool, Vec<BeaconBeamSegment>) {
        Self::compute_beacon_segments_with(pos, |p| world.get_block(p.x, p.y, p.z))
    }

    /// Exact vanilla 1.8.9 `TileEntityBeacon.updateSegmentColors()` pyramid check (levels `0..=4`).
    pub fn compute_beacon_pyramid_levels(world: &ClientWorld, pos: BlockPos) -> i32 {
        let mut levels = 0i32;
        for layer in 1..=4i32 {
            let y = pos.y - layer;
            if y < 0 {
                break;
            }
            let mut valid = true;
            'layer: for x in (pos.x - layer)..=(pos.x + layer) {
                for z in (pos.z - layer)..=(pos.z + layer) {
                    let id = blocks::block_id(world.get_block(x, y, z));
                    // Gold (41), Iron (42), Diamond (57), Emerald (133)
                    if !matches!(id, 41 | 42 | 57 | 133) {
                        valid = false;
                        break 'layer;
                    }
                }
            }
            if !valid {
                break;
            }
            levels = layer;
        }
        levels
    }

    /// Compute the vanilla 1.8.9 beacon beam RGB color by scanning stained glass (`95`) and
    /// stained glass panes (`160`) directly above `pos`, matching `TileEntityBeacon.updateSegmentColors()`.
    pub fn compute_beacon_beam_color(world: &ClientWorld, pos: BlockPos) -> [f32; 3] {
        let (_, segments) = Self::compute_beacon_segments(world, pos);
        segments.last().map_or([1.0, 1.0, 1.0], |s| s.color)
    }

    /// Remove all tile entities belonging to an unloaded chunk.
    pub fn remove_chunk(&mut self, chunk_pos: ChunkPos) {
        if let Some(positions) = self.by_chunk.remove(&chunk_pos) {
            self.next_rev = self.next_rev.wrapping_add(1).max(1);
            for pos in positions {
                self.entities.remove(&pos);
                self.revisions.remove(&pos);
                self.enchanting_anim.remove(&pos);
                self.spawner_anim.remove(&pos);
                self.beacon_segments.remove(&pos);
            }
        }
    }

    /// Advance all tile entity animations by one Minecraft 1.8.9 tick (20 TPS).
    ///
    /// - `Chest` / `EnderChest`: exact `TileEntityChest.update()` / `TileEntityEnderChest.update()`
    ///   `±0.1` lid progression clamped to `0.0..=1.0`.
    /// - `EnchantingTable`: exact `TileEntityEnchantmentTable.update()` tracking `player_pos`
    ///   within `3.0` blocks (`dist_sq < 9.0`), opening/closing book spread `±0.1`, smoothly
    ///   rotating toward the player (or idling `+0.02` rad/tick), and advancing spring-damped `page_flip`.
    /// - `MobSpawner`: exact `MobSpawnerBaseLogic.updateSpawner()` client-side spin acceleration
    ///   when `player_pos` is within `required_player_range` (default `16.0` blocks).
    pub fn tick_all(&mut self, player_pos: [f64; 3]) {
        for (&pos, te) in &mut self.entities {
            match te {
                TileEntityData::Chest {
                    num_players_using,
                    lid_angle,
                    prev_lid_angle,
                    ..
                }
                | TileEntityData::EnderChest {
                    num_players_using,
                    lid_angle,
                    prev_lid_angle,
                } => {
                    let was_static = *lid_angle == 0.0 && *prev_lid_angle == 0.0;
                    tick_chest_lid(*num_players_using, lid_angle, prev_lid_angle);
                    let now_static = *lid_angle == 0.0 && *prev_lid_angle == 0.0;
                    if was_static != now_static {
                        self.next_rev = self.next_rev.wrapping_add(1).max(1);
                    }
                }
                TileEntityData::EnchantingTable {
                    book_spread,
                    prev_book_spread,
                    book_rotation,
                    prev_book_rotation,
                    page_flip,
                    prev_page_flip,
                } => {
                    let anim = self
                        .enchanting_anim
                        .entry(pos)
                        .or_insert_with(|| EnchantingAnimState::for_pos(pos));
                    tick_enchanting_table(
                        pos,
                        player_pos,
                        book_spread,
                        prev_book_spread,
                        book_rotation,
                        prev_book_rotation,
                        page_flip,
                        prev_page_flip,
                        anim,
                    );
                }
                TileEntityData::MobSpawner {
                    spin, prev_spin, ..
                } => {
                    let anim = self.spawner_anim.entry(pos).or_default();
                    tick_mob_spawner(pos, player_pos, spin, prev_spin, anim);
                }
                TileEntityData::Sign { .. }
                | TileEntityData::Skull { .. }
                | TileEntityData::Banner { .. }
                | TileEntityData::Beacon { .. }
                | TileEntityData::FlowerPot { .. }
                | TileEntityData::CommandBlock(_) => {}
            }
        }
    }
}

/// Returns `true` if `block_id` corresponds to a client-rendered 1.8.9 `TileEntity`.
#[inline]
pub const fn is_tile_entity_block(block_id: u16) -> bool {
    matches!(
        block_id,
        tile_entity_blocks::MOB_SPAWNER
            | tile_entity_blocks::CHEST
            | tile_entity_blocks::STANDING_SIGN
            | tile_entity_blocks::WALL_SIGN
            | tile_entity_blocks::ENCHANTING_TABLE
            | tile_entity_blocks::ENDER_CHEST
            | tile_entity_blocks::COMMAND_BLOCK
            | tile_entity_blocks::BEACON
            | tile_entity_blocks::FLOWER_POT
            | tile_entity_blocks::SKULL
            | tile_entity_blocks::TRAPPED_CHEST
            | tile_entity_blocks::STANDING_BANNER
            | tile_entity_blocks::WALL_BANNER
    )
}

/// Exact 1.8.9 `TileEntityChest.update()` / `TileEntityEnderChest.update()` lid step.
#[inline]
fn tick_chest_lid(num_players_using: i32, lid_angle: &mut f32, prev_lid_angle: &mut f32) {
    *prev_lid_angle = *lid_angle;
    const STEP: f32 = 0.1;

    if (num_players_using == 0 && *lid_angle > 0.0) || (num_players_using > 0 && *lid_angle < 1.0) {
        if num_players_using > 0 {
            *lid_angle += STEP;
        } else {
            *lid_angle -= STEP;
        }

        if *lid_angle > 1.0 {
            *lid_angle = 1.0;
        }
        if *lid_angle < 0.0 {
            *lid_angle = 0.0;
        }
    }
}

/// Exact 1.8.9 `TileEntityEnchantmentTable.update()` tick step.
#[allow(clippy::too_many_arguments)]
fn tick_enchanting_table(
    pos: BlockPos,
    player_pos: [f64; 3],
    book_spread: &mut f32,
    prev_book_spread: &mut f32,
    book_rotation: &mut f32,
    prev_book_rotation: &mut f32,
    page_flip: &mut f32,
    prev_page_flip: &mut f32,
    anim: &mut EnchantingAnimState,
) {
    *prev_book_spread = *book_spread;
    *prev_book_rotation = *book_rotation;

    let tx = f64::from(pos.x) + 0.5;
    let ty = f64::from(pos.y) + 0.5;
    let tz = f64::from(pos.z) + 0.5;
    let dx = player_pos[0] - tx;
    let dy = player_pos[1] - ty;
    let dz = player_pos[2] - tz;
    let dist_sq = dx * dx + dy * dy + dz * dz;

    // Vanilla 1.8.9: World.getClosestPlayer(x + 0.5, y + 0.5, z + 0.5, 3.0D) checks distSq < 9.0.
    if dist_sq < 9.0 {
        anim.target_rotation = dz.atan2(dx) as f32;
        *book_spread += 0.1;

        if *book_spread < 0.5 || anim.next_int(40) == 0 {
            let prev_target = anim.page_flip_target;
            loop {
                let delta = anim.next_int(4) as i32 - anim.next_int(4) as i32;
                anim.page_flip_target += delta as f32;
                if anim.page_flip_target != prev_target {
                    break;
                }
            }
        }
    } else {
        anim.target_rotation += 0.02;
        *book_spread -= 0.1;
    }

    while *book_rotation >= PI {
        *book_rotation -= TAU;
    }
    while *book_rotation < -PI {
        *book_rotation += TAU;
    }
    while anim.target_rotation >= PI {
        anim.target_rotation -= TAU;
    }
    while anim.target_rotation < -PI {
        anim.target_rotation += TAU;
    }

    let mut diff = anim.target_rotation - *book_rotation;
    while diff >= PI {
        diff -= TAU;
    }
    while diff < -PI {
        diff += TAU;
    }

    *book_rotation += diff * 0.4;
    *book_spread = book_spread.clamp(0.0, 1.0);
    anim.tick_count = anim.tick_count.wrapping_add(1);

    *prev_page_flip = *page_flip;
    let f = ((anim.page_flip_target - *page_flip) * 0.4).clamp(-0.2, 0.2);
    anim.page_flip_velocity += (f - anim.page_flip_velocity) * 0.9;
    *page_flip += anim.page_flip_velocity;
}

/// Exact 1.8.9 `MobSpawnerBaseLogic.updateSpawner()` client-side spin step.
fn tick_mob_spawner(
    pos: BlockPos,
    player_pos: [f64; 3],
    spin: &mut f64,
    prev_spin: &mut f64,
    anim: &mut SpawnerAnimState,
) {
    let tx = f64::from(pos.x) + 0.5;
    let ty = f64::from(pos.y) + 0.5;
    let tz = f64::from(pos.z) + 0.5;
    let dx = player_pos[0] - tx;
    let dy = player_pos[1] - ty;
    let dz = player_pos[2] - tz;
    let dist_sq = dx * dx + dy * dy + dz * dz;
    let range_sq = anim.required_player_range * anim.required_player_range;

    *prev_spin = *spin;
    if dist_sq < range_sq {
        if anim.spawn_delay > 0 {
            anim.spawn_delay -= 1;
        }
        let step = 1000.0_f64 / (f64::from(anim.spawn_delay) + 200.0_f64);
        *spin = (*spin + step) % 360.0;
    }
}

// --- NBT Extraction Helpers ---

#[inline]
fn get_i16_lossy(compound: &NbtCompound, key: &str) -> Option<i16> {
    compound.get(key).and_then(NbtTag::as_i16_lossy)
}

#[inline]
fn get_i32_lossy(compound: &NbtCompound, key: &str) -> Option<i32> {
    compound.get(key).and_then(NbtTag::as_i32_lossy)
}

fn extract_sign_lines(compound: &NbtCompound) -> [String; 4] {
    [
        compound.get_string("Text1").unwrap_or("").to_string(),
        compound.get_string("Text2").unwrap_or("").to_string(),
        compound.get_string("Text3").unwrap_or("").to_string(),
        compound.get_string("Text4").unwrap_or("").to_string(),
    ]
}

fn extract_profile_textures_b64(profile: &NbtCompound) -> Option<String> {
    let props = profile.get_compound("Properties")?;
    let textures = props.get_list("textures")?;
    for entry in textures {
        if let NbtTag::Compound(tex) = entry
            && let Some(val) = tex.get_string("Value")
            && !val.is_empty()
        {
            return Some(val.to_string());
        }
    }
    None
}

fn extract_skull_owner_profile(
    compound: &NbtCompound,
) -> (Option<String>, Option<String>, Option<String>) {
    // Vanilla `TileEntitySkull.java` stores GameProfile under `"Owner"` in TileEntity/S35 NBT,
    // while ItemStacks/custom plugins use `"SkullOwner"`. Support both uniformly.
    let owner_c = compound.get_compound("Owner");
    let skull_owner_c = compound.get_compound("SkullOwner");

    let owner_name = owner_c
        .and_then(|c| c.get_string("Name"))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            skull_owner_c
                .and_then(|c| c.get_string("Name"))
                .filter(|s| !s.is_empty())
        })
        // Legacy 1.7 / command-block string tag: ExtraType: "..."
        .or_else(|| compound.get_string("ExtraType").filter(|s| !s.is_empty()))
        // Plain string SkullOwner fallback
        .or_else(|| compound.get_string("SkullOwner").filter(|s| !s.is_empty()))
        .map(str::to_string);

    let owner_id = owner_c
        .and_then(|c| c.get_string("Id"))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            skull_owner_c
                .and_then(|c| c.get_string("Id"))
                .filter(|s| !s.is_empty())
        })
        .map(str::to_string);

    let owner_textures_b64 = owner_c
        .and_then(extract_profile_textures_b64)
        .or_else(|| skull_owner_c.and_then(extract_profile_textures_b64));

    (owner_name, owner_id, owner_textures_b64)
}

fn extract_flower_pot_item_id(compound: &NbtCompound) -> i16 {
    if let Some(id) = get_i16_lossy(compound, "Item") {
        return id;
    }
    if let Some(name) = compound.get_string("Item") {
        let stripped = name.strip_prefix("minecraft:").unwrap_or(name);
        return match stripped {
            "sapling" => 6,
            "tallgrass" => 31,
            "deadbush" => 32,
            "yellow_flower" => 37,
            "red_flower" => 38,
            "brown_mushroom" => 39,
            "red_mushroom" => 40,
            "cactus" => 81,
            _ => 0,
        };
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chest_lid_opens_and_closes_exact_189_step() {
        let mut store = TileEntityStore::new();
        let pos = BlockPos::new(10, 64, -5);

        // S24PacketBlockAction: normal chest (54), param1=1, param2=1 viewer
        store.apply_block_action(pos, tile_entity_blocks::CHEST, 1, 1);

        // Open for 5 ticks -> lid_angle should reach 0.5, prev_lid_angle 0.4
        for _ in 0..5 {
            store.tick_all([0.0, 64.0, 0.0]);
        }
        match store.get(pos).unwrap() {
            TileEntityData::Chest {
                is_trapped,
                num_players_using,
                lid_angle,
                prev_lid_angle,
            } => {
                assert!(!*is_trapped);
                assert_eq!(*num_players_using, 1);
                assert!((*lid_angle - 0.5).abs() < 1e-5, "got {lid_angle}");
                assert!((*prev_lid_angle - 0.4).abs() < 1e-5, "got {prev_lid_angle}");
            }
            other => panic!("expected Chest, got {other:?}"),
        }

        // Open 10 more ticks -> clamps cleanly at 1.0
        for _ in 0..10 {
            store.tick_all([0.0, 64.0, 0.0]);
        }
        let te = store.get(pos).unwrap();
        assert_eq!(te.interpolated_lid_angle(0.5), Some(1.0));
        assert!((te.interpolated_lid_angle_rad(1.0).unwrap() - FRAC_PI_2).abs() < 1e-5);

        // Close via S24 param2=0 -> 10 ticks returns to 0.0
        store.apply_block_action(pos, tile_entity_blocks::CHEST, 1, 0);
        for _ in 0..10 {
            store.tick_all([0.0, 64.0, 0.0]);
        }
        match store.get(pos).unwrap() {
            TileEntityData::Chest {
                num_players_using,
                lid_angle,
                ..
            } => {
                assert_eq!(*num_players_using, 0);
                assert!(*lid_angle <= 1e-5, "expected closed lid, got {lid_angle}");
            }
            other => panic!("expected Chest, got {other:?}"),
        }

        // One more idle tick settles prev_lid_angle to 0.0 too
        store.tick_all([0.0, 64.0, 0.0]);
        assert_eq!(store.get(pos).unwrap().interpolated_lid_angle_rad(0.5), Some(0.0));
    }

    #[test]
    fn trapped_chest_and_ender_chest_block_actions() {
        let mut store = TileEntityStore::new();
        let trapped_pos = BlockPos::new(1, 64, 1);
        let ender_pos = BlockPos::new(2, 64, 1);

        store.apply_block_action(trapped_pos, tile_entity_blocks::TRAPPED_CHEST, 1, 2);
        store.apply_block_action(ender_pos, tile_entity_blocks::ENDER_CHEST, 1, 1);
        // Non-lid action (param1 != 1) is ignored
        store.apply_block_action(ender_pos, tile_entity_blocks::ENDER_CHEST, 2, 0);

        store.tick_all([0.0, 64.0, 0.0]);
        store.tick_all([0.0, 64.0, 0.0]);

        match store.get(trapped_pos).unwrap() {
            TileEntityData::Chest {
                is_trapped,
                num_players_using,
                lid_angle,
                ..
            } => {
                assert!(*is_trapped);
                assert_eq!(*num_players_using, 2);
                assert!((*lid_angle - 0.2).abs() < 1e-5);
            }
            other => panic!("expected trapped Chest, got {other:?}"),
        }

        match store.get(ender_pos).unwrap() {
            TileEntityData::EnderChest {
                num_players_using,
                lid_angle,
                prev_lid_angle,
            } => {
                assert_eq!(*num_players_using, 1);
                assert!((*lid_angle - 0.2).abs() < 1e-5);
                assert!((*prev_lid_angle - 0.1).abs() < 1e-5);
            }
            other => panic!("expected EnderChest, got {other:?}"),
        }
    }

    #[test]
    fn sign_updates_via_s33_and_s35_action_9() {
        let mut store = TileEntityStore::new();
        let pos = BlockPos::new(-4, 70, 8);

        store.apply_update_sign(
            pos,
            [
                "Line 1".to_string(),
                "Line 2".to_string(),
                "Line 3".to_string(),
                "Line 4".to_string(),
            ],
        );
        assert_eq!(
            store.get(pos),
            Some(&TileEntityData::Sign {
                lines: [
                    "Line 1".to_string(),
                    "Line 2".to_string(),
                    "Line 3".to_string(),
                    "Line 4".to_string(),
                ]
            })
        );

        let mut nbt = NbtCompound::new();
        nbt.set_string("Text1", "Shop");
        nbt.set_string("Text2", "Diamond");
        nbt.set_string("Text3", "64");
        nbt.set_string("Text4", "B 100");
        store.apply_update_tile_entity(pos, update_actions::SIGN, &NbtTag::Compound(nbt));

        assert_eq!(
            store.get(pos),
            Some(&TileEntityData::Sign {
                lines: [
                    "Shop".to_string(),
                    "Diamond".to_string(),
                    "64".to_string(),
                    "B 100".to_string(),
                ]
            })
        );
    }

    #[test]
    fn s35_updates_skull_banner_beacon_spawner_and_flower_pot() {
        let mut store = TileEntityStore::new();

        // Action 4: Skull with Owner compound
        let skull_pos = BlockPos::new(0, 65, 0);
        let mut owner = NbtCompound::new();
        owner.set_string("Name", "Technoblade");
        let mut skull_nbt = NbtCompound::new();
        skull_nbt.set_byte("SkullType", 3);
        skull_nbt.set_byte("Rot", 12);
        skull_nbt.set_compound("Owner", owner);
        store.apply_update_tile_entity(
            skull_pos,
            update_actions::SKULL,
            &NbtTag::Compound(skull_nbt),
        );
        assert_eq!(
            store.get(skull_pos),
            Some(&TileEntityData::Skull {
                skull_type: 3,
                rotation: 12,
                owner_name: Some("Technoblade".to_string()),
                owner_id: None,
                owner_textures_b64: None,
            })
        );

        // Action 4 fallback: legacy ExtraType
        let legacy_skull = BlockPos::new(1, 65, 0);
        let mut legacy_nbt = NbtCompound::new();
        legacy_nbt.set_byte("SkullType", 3);
        legacy_nbt.set_byte("Rot", 4);
        legacy_nbt.set_string("ExtraType", "Notch");
        store.apply_update_tile_entity(
            legacy_skull,
            update_actions::SKULL,
            &NbtTag::Compound(legacy_nbt),
        );
        assert_eq!(
            store.get(legacy_skull),
            Some(&TileEntityData::Skull {
                skull_type: 3,
                rotation: 4,
                owner_name: Some("Notch".to_string()),
                owner_id: None,
                owner_textures_b64: None,
            })
        );

        // Action 6: Banner
        let banner_pos = BlockPos::new(2, 65, 0);
        let mut pat1 = NbtCompound::new();
        pat1.set_string("Pattern", "cbo");
        pat1.set_int("Color", 14);
        let mut pat2 = NbtCompound::new();
        pat2.set_string("Pattern", "sku");
        pat2.set_int("Color", 15);
        let mut banner_nbt = NbtCompound::new();
        banner_nbt.set_int("Base", 1);
        banner_nbt.set_list("Patterns", vec![NbtTag::Compound(pat1), NbtTag::Compound(pat2)]);
        store.apply_update_tile_entity(
            banner_pos,
            update_actions::BANNER,
            &NbtTag::Compound(banner_nbt),
        );
        assert_eq!(
            store.get(banner_pos),
            Some(&TileEntityData::Banner {
                base_color: 1,
                patterns: vec![("cbo".to_string(), 14), ("sku".to_string(), 15)],
            })
        );

        // Action 3: Beacon
        let beacon_pos = BlockPos::new(3, 65, 0);
        let mut beacon_nbt = NbtCompound::new();
        beacon_nbt.set_int("Levels", 4);
        beacon_nbt.set_int("Primary", 1);   // Speed
        beacon_nbt.set_int("Secondary", 10); // Regeneration
        store.apply_update_tile_entity(
            beacon_pos,
            update_actions::BEACON,
            &NbtTag::Compound(beacon_nbt),
        );
        assert_eq!(
            store.get(beacon_pos),
            Some(&TileEntityData::Beacon {
                active: true,
                levels: 4,
                primary_effect: 1,
                secondary_effect: 10,
                beam_color: [1.0, 1.0, 1.0],
            })
        );

        // Action 1: MobSpawner
        let spawner_pos = BlockPos::new(4, 65, 0);
        let mut spawner_nbt = NbtCompound::new();
        spawner_nbt.set_string("EntityId", "Blaze");
        spawner_nbt.set_short("Delay", 20);
        spawner_nbt.set_short("RequiredPlayerRange", 16);
        store.apply_update_tile_entity(
            spawner_pos,
            update_actions::MOB_SPAWNER,
            &NbtTag::Compound(spawner_nbt),
        );
        assert_eq!(
            store.get(spawner_pos),
            Some(&TileEntityData::MobSpawner {
                entity_id: "Blaze".to_string(),
                spin: 0.0,
                prev_spin: 0.0,
            })
        );

        // Action 5: FlowerPot (string resource ID + numeric ID)
        let pot_pos = BlockPos::new(5, 65, 0);
        let mut pot_nbt = NbtCompound::new();
        pot_nbt.set_string("Item", "minecraft:red_flower");
        pot_nbt.set_int("Data", 4); // Red Tulip
        store.apply_update_tile_entity(
            pot_pos,
            update_actions::FLOWER_POT,
            &NbtTag::Compound(pot_nbt),
        );
        assert_eq!(
            store.get(pot_pos),
            Some(&TileEntityData::FlowerPot {
                item_id: 38,
                meta: 4,
            })
        );

        let mut pot_num_nbt = NbtCompound::new();
        pot_num_nbt.set_int("Item", 81); // Cactus
        pot_num_nbt.set_int("Data", 0);
        store.apply_update_tile_entity(
            pot_pos,
            update_actions::FLOWER_POT,
            &NbtTag::Compound(pot_num_nbt),
        );
        assert_eq!(
            store.get(pot_pos),
            Some(&TileEntityData::FlowerPot {
                item_id: 81,
                meta: 0,
            })
        );

        // Action 2: CommandBlock (`Command`, `LastOutput`, `TrackOutput`)
        let cmd_pos = BlockPos::new(6, 65, 0);
        let mut cmd_nbt = NbtCompound::new();
        cmd_nbt.set_string("Command", "/say hello 1.8.9");
        cmd_nbt.set_string("LastOutput", "{\"text\":\"[@] hello 1.8.9\"}");
        cmd_nbt.set_byte("TrackOutput", 1);
        store.apply_update_tile_entity(
            cmd_pos,
            update_actions::COMMAND_BLOCK,
            &NbtTag::Compound(cmd_nbt),
        );
        assert_eq!(
            store.get_command_block(cmd_pos),
            Some(&CommandBlockData {
                command: "/say hello 1.8.9".to_string(),
                last_output: "{\"text\":\"[@] hello 1.8.9\"}".to_string(),
                track_output: true,
            })
        );
        // TrackOutput = false clears LastOutput per `CommandBlockLogic.readDataFromNBT`.
        let mut cmd_nbt_off = NbtCompound::new();
        cmd_nbt_off.set_string("Command", "/time set day");
        cmd_nbt_off.set_string("LastOutput", "ignored");
        cmd_nbt_off.set_byte("TrackOutput", 0);
        store.apply_update_tile_entity(
            cmd_pos,
            update_actions::COMMAND_BLOCK,
            &NbtTag::Compound(cmd_nbt_off),
        );
        assert_eq!(
            store.get_command_block(cmd_pos),
            Some(&CommandBlockData {
                command: "/time set day".to_string(),
                last_output: String::new(),
                track_output: false,
            })
        );
    }

    #[test]
    fn enchanting_table_tracks_player_within_3_blocks_and_closes_when_far() {
        let mut store = TileEntityStore::new();
        let pos = BlockPos::new(0, 64, 0);
        store.insert(
            pos,
            TileEntityData::from_block_id(tile_entity_blocks::ENCHANTING_TABLE).unwrap(),
        );

        // Player at (+2.5, 64.5, +0.5) -> distance = 2.0 (< 3.0), target angle = atan2(0.0, 2.0) = 0.0
        // Move player to (0.5, 64.5, 2.5) -> distance = 2.0 (< 3.0), target angle = atan2(2.0, 0.0) = +PI/2
        let near_player = [0.5, 64.5, 2.5];
        for _ in 0..12 {
            store.tick_all(near_player);
        }

        match store.get(pos).unwrap() {
            TileEntityData::EnchantingTable {
                book_spread,
                book_rotation,
                page_flip,
                ..
            } => {
                assert_eq!(*book_spread, 1.0, "book should fully open within 10 ticks");
                assert!(
                    (*book_rotation - FRAC_PI_2).abs() < 0.01,
                    "book should converge smoothly toward +PI/2, got {book_rotation}"
                );
                assert!(page_flip.abs() > 0.0, "page flip should animate while open");
            }
            other => panic!("expected EnchantingTable, got {other:?}"),
        }
        assert_eq!(store.enchanting_tick_count(pos), 12);

        // Move player outside 3.0-block radius (distance = 5.0) -> book closes at -0.1/tick
        let far_player = [5.5, 64.5, 0.5];
        for _ in 0..10 {
            store.tick_all(far_player);
        }
        match store.get(pos).unwrap() {
            TileEntityData::EnchantingTable {
                book_spread,
                prev_book_spread,
                ..
            } => {
                assert_eq!(*book_spread, 0.0, "book should fully close after 10 ticks");
                assert!((*prev_book_spread - 0.1).abs() < 1e-5);
            }
            other => panic!("expected EnchantingTable, got {other:?}"),
        }
    }

    #[test]
    fn enchanting_table_rotates_shortest_arc_across_pi_boundary() {
        let mut store = TileEntityStore::new();
        let pos = BlockPos::new(0, 64, 0);
        store.insert(
            pos,
            TileEntityData::EnchantingTable {
                book_spread: 1.0,
                prev_book_spread: 1.0,
                book_rotation: 3.0,
                prev_book_rotation: 3.0,
                page_flip: 0.0,
                prev_page_flip: 0.0,
            },
        );

        // Place player at angle slightly below -PI (dx = -2.0, dz = -0.2 => atan2 ~ -3.0419 rad)
        let player = [-1.5, 64.5, 0.3];
        store.tick_all(player);

        match store.get(pos).unwrap() {
            TileEntityData::EnchantingTable {
                book_rotation,
                prev_book_rotation,
                ..
            } => {
                // Shortest path from +3.0 to -3.04 goes POSITIVE across +PI, not negative through 0!
                assert!((*prev_book_rotation - 3.0).abs() < 1e-5);
                assert!(
                    *book_rotation > 3.0,
                    "expected positive wrap step past 3.0, got {book_rotation}"
                );
            }
            other => panic!("expected EnchantingTable, got {other:?}"),
        }
    }

    #[test]
    fn mob_spawner_spins_when_player_in_range_and_pauses_outside() {
        let mut store = TileEntityStore::new();
        let pos = BlockPos::new(8, 64, 8);
        store.insert(
            pos,
            TileEntityData::MobSpawner {
                entity_id: "Skeleton".to_string(),
                spin: 0.0,
                prev_spin: 0.0,
            },
        );

        // Player within 16 blocks -> spawner spins and accelerates as delay counts down
        store.tick_all([8.5, 64.5, 10.5]);
        let first_spin = match store.get(pos).unwrap() {
            TileEntityData::MobSpawner { spin, prev_spin, .. } => {
                assert_eq!(*prev_spin, 0.0);
                // Delay 20 -> 19, step = 1000 / 219 ≈ 4.5662 deg
                assert!((*spin - (1000.0 / 219.0)).abs() < 1e-6);
                *spin
            }
            other => panic!("expected MobSpawner, got {other:?}"),
        };

        // Player far away (50 blocks) -> spin pauses and prev_spin catches up
        store.tick_all([58.5, 64.5, 8.5]);
        match store.get(pos).unwrap() {
            TileEntityData::MobSpawner { spin, prev_spin, .. } => {
                assert_eq!(*spin, first_spin);
                assert_eq!(*prev_spin, first_spin);
            }
            other => panic!("expected MobSpawner, got {other:?}"),
        }

        // S24 action resets delay to min_spawn_delay (200), slowing spin to 1000 / (199 + 200)
        store.apply_block_action(pos, tile_entity_blocks::MOB_SPAWNER, 1, 0);
        store.tick_all([8.5, 64.5, 10.5]);
        match store.get(pos).unwrap() {
            TileEntityData::MobSpawner { spin, prev_spin, .. } => {
                let expected = (first_spin + 1000.0 / 399.0) % 360.0;
                assert_eq!(*prev_spin, first_spin);
                assert!((*spin - expected).abs() < 1e-6);
            }
            other => panic!("expected MobSpawner, got {other:?}"),
        }
    }

    #[test]
    fn sync_chunk_blocks_auto_registers_preserves_and_removes_stale() {
        let mut world = ClientWorld::new();
        let cp = ChunkPos::new(1, -1); // world x in 16..32, z in -16..0

        let chest_pos = BlockPos::new(16, 64, -16);
        let ender_pos = BlockPos::new(17, 64, -16);
        let sign_pos = BlockPos::new(18, 64, -16);
        let table_pos = BlockPos::new(19, 64, -16);
        let beacon_pos = BlockPos::new(20, 64, -16);
        let banner_pos = BlockPos::new(21, 64, -16);
        let skull_pos = BlockPos::new(22, 64, -16);
        let spawner_pos = BlockPos::new(23, 64, -16);
        let pot_pos = BlockPos::new(24, 64, -16);

        world.set_block(chest_pos.x, chest_pos.y, chest_pos.z, tile_entity_blocks::CHEST << 4);
        world.set_block(ender_pos.x, ender_pos.y, ender_pos.z, tile_entity_blocks::ENDER_CHEST << 4);
        world.set_block(sign_pos.x, sign_pos.y, sign_pos.z, tile_entity_blocks::STANDING_SIGN << 4);
        world.set_block(table_pos.x, table_pos.y, table_pos.z, tile_entity_blocks::ENCHANTING_TABLE << 4);
        world.set_block(beacon_pos.x, beacon_pos.y, beacon_pos.z, tile_entity_blocks::BEACON << 4);
        // Red stained glass (meta 14) above beacon -> beam color [0.6, 0.2, 0.2]
        world.set_block(
            beacon_pos.x,
            beacon_pos.y + 3,
            beacon_pos.z,
            (tile_entity_blocks::STAINED_GLASS << 4) | 14,
        );
        world.set_block(banner_pos.x, banner_pos.y, banner_pos.z, tile_entity_blocks::WALL_BANNER << 4);
        world.set_block(skull_pos.x, skull_pos.y, skull_pos.z, tile_entity_blocks::SKULL << 4);
        world.set_block(spawner_pos.x, spawner_pos.y, spawner_pos.z, tile_entity_blocks::MOB_SPAWNER << 4);
        world.set_block(pot_pos.x, pot_pos.y, pot_pos.z, tile_entity_blocks::FLOWER_POT << 4);

        let mut store = TileEntityStore::new();
        // Pre-populate sign text before sync -> sync must preserve it!
        store.apply_update_sign(
            sign_pos,
            ["Hello".into(), "1.8.9".into(), "".into(), "".into()],
        );

        store.sync_chunk_blocks(&world, cp);
        assert_eq!(store.len(), 9);
        assert!(matches!(store.get(chest_pos), Some(TileEntityData::Chest { is_trapped: false, .. })));
        assert!(matches!(store.get(ender_pos), Some(TileEntityData::EnderChest { .. })));
        assert!(matches!(store.get(table_pos), Some(TileEntityData::EnchantingTable { .. })));
        assert!(matches!(store.get(banner_pos), Some(TileEntityData::Banner { .. })));
        assert!(matches!(store.get(skull_pos), Some(TileEntityData::Skull { .. })));
        assert!(matches!(store.get(spawner_pos), Some(TileEntityData::MobSpawner { .. })));
        assert!(matches!(store.get(pot_pos), Some(TileEntityData::FlowerPot { .. })));

        // Preserved sign lines
        assert_eq!(
            store.get(sign_pos),
            Some(&TileEntityData::Sign {
                lines: ["Hello".into(), "1.8.9".into(), "".into(), "".into()]
            })
        );

        // Beacon beam color picked up red stained glass
        match store.get(beacon_pos).unwrap() {
            TileEntityData::Beacon { beam_color, .. } => {
                assert_eq!(*beam_color, STAINED_GLASS_RGB[14]);
            }
            other => panic!("expected Beacon, got {other:?}"),
        }

        // Break the chest in the chunk -> re-sync removes the stale chest entry
        world.set_block(chest_pos.x, chest_pos.y, chest_pos.z, blocks::AIR);
        store.sync_chunk_blocks(&world, cp);
        assert!(store.get(chest_pos).is_none());
        assert_eq!(store.len(), 8);

        // Unload chunk -> all entries in `cp` are cleaned up, other chunks untouched
        let other_pos = BlockPos::new(0, 64, 0);
        store.apply_update_sign(other_pos, ["Keep".into(), "".into(), "".into(), "".into()]);
        store.remove_chunk(cp);
        assert_eq!(store.len(), 1);
        assert!(store.get(other_pos).is_some());
        assert_eq!(store.iter_in_chunk(cp).count(), 0);
    }

    #[test]
    fn beacon_beam_averages_multiple_stained_glass_layers() {
        let mut world = ClientWorld::new();
        let pos = BlockPos::new(0, 60, 0);
        world.set_block(0, 60, 0, tile_entity_blocks::BEACON << 4);
        // White (0) then Red (14) -> average of [1,1,1] and [0.6,0.2,0.2] = [0.8, 0.6, 0.6]
        world.set_block(0, 62, 0, tile_entity_blocks::STAINED_GLASS << 4);
        world.set_block(0, 65, 0, (tile_entity_blocks::STAINED_GLASS_PANE << 4) | 14);

        let color = TileEntityStore::compute_beacon_beam_color(&world, pos);
        assert!((color[0] - 0.8).abs() < 1e-6);
        assert!((color[1] - 0.6).abs() < 1e-6);
        assert!((color[2] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn enchanting_table_distance_boundary_and_long_idle_wrap() {
        let mut store = TileEntityStore::new();
        let pos = BlockPos::new(0, 64, 0);
        store.insert(
            pos,
            TileEntityData::from_block_id(tile_entity_blocks::ENCHANTING_TABLE).unwrap(),
        );

        // Exactly 3.0 blocks away from center (0.5, 64.5, 0.5) -> dist_sq == 9.0 -> outside (< 9.0)
        store.tick_all([3.5, 64.5, 0.5]);
        match store.get(pos).unwrap() {
            TileEntityData::EnchantingTable { book_spread, .. } => {
                assert_eq!(*book_spread, 0.0);
            }
            other => panic!("expected EnchantingTable, got {other:?}"),
        }

        // 2.99 blocks away -> inside -> book begins opening (+0.1)
        store.tick_all([3.49, 64.5, 0.5]);
        match store.get(pos).unwrap() {
            TileEntityData::EnchantingTable { book_spread, .. } => {
                assert!((*book_spread - 0.1).abs() < 1e-5);
            }
            other => panic!("expected EnchantingTable, got {other:?}"),
        }

        // 500 idle ticks should smoothly wrap book_rotation within [-PI, PI] without NaN
        for _ in 0..500 {
            store.tick_all([100.0, 64.5, 100.0]);
        }
        let te = store.get(pos).unwrap();
        let (spread, rot, flip) = te.interpolated_book_state(0.5).unwrap();
        assert_eq!(spread, 0.0);
        assert!(rot.is_finite() && (-PI..=PI).contains(&rot));
        assert!(flip.is_finite());
    }

    #[test]
    fn on_block_change_and_s35_edge_cases() {
        let mut store = TileEntityStore::new();
        let pos = BlockPos::new(-10, 70, 20);

        // Non-compound NBT tag is safely ignored
        store.apply_update_tile_entity(pos, update_actions::BEACON, &NbtTag::End);
        assert!(store.is_empty());

        // Single block placement & replacement
        store.on_block_change(pos, tile_entity_blocks::CHEST << 4);
        assert!(matches!(
            store.get(pos),
            Some(TileEntityData::Chest {
                is_trapped: false,
                ..
            })
        ));
        // Replacing normal chest with trapped chest swaps variant
        store.on_block_change(pos, tile_entity_blocks::TRAPPED_CHEST << 4);
        assert!(matches!(
            store.get(pos),
            Some(TileEntityData::Chest {
                is_trapped: true,
                ..
            })
        ));
        // Replacing with stone removes tile entity
        store.on_block_change(pos, blocks::STONE);
        assert!(store.get(pos).is_none());
        assert!(store.is_empty());

        // S35 Beacon with Levels=0 sets active=false and preserves existing beam_color
        let bpos = BlockPos::new(5, 64, 5);
        store.insert(
            bpos,
            TileEntityData::Beacon {
                active: true,
                levels: 2,
                primary_effect: 1,
                secondary_effect: 0,
                beam_color: [0.2, 0.3, 0.7],
            },
        );
        let mut deactivate = NbtCompound::new();
        deactivate.set_int("Levels", 0);
        store.apply_update_tile_entity(
            bpos,
            update_actions::BEACON,
            &NbtTag::Compound(deactivate),
        );
        assert_eq!(
            store.get(bpos),
            Some(&TileEntityData::Beacon {
                active: false,
                levels: 0,
                primary_effect: 0,
                secondary_effect: 0,
                beam_color: [0.2, 0.3, 0.7],
            })
        );

        // Wrap-aware spawner spin interpolation across 360->0 boundary
        let spawner = TileEntityData::MobSpawner {
            entity_id: "Zombie".to_string(),
            spin: 2.0,
            prev_spin: 358.0,
        };
        let mid = spawner.interpolated_spawner_spin(0.5).unwrap();
        assert!(mid.abs() < 1e-6 || (mid - 360.0).abs() < 1e-6, "got {mid}");

        // Syncing an unloaded chunk removes stale entries in that chunk
        let world = ClientWorld::new();
        store.sync_chunk_blocks(&world, bpos.chunk_pos());
        assert!(store.is_empty());
    }

    #[test]
    fn skull_extracts_full_game_profile_from_owner_and_skull_owner_compounds() {
        let mut store = TileEntityStore::new();

        // 1. Standard vanilla S35 TileEntitySkull `"Owner"` compound with Name, Id, and Properties.textures[0].Value.
        let owner_b64 = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWJjIn19fQ==";
        let mut tex_entry = NbtCompound::new();
        tex_entry.set_string("Value", owner_b64);
        let mut props = NbtCompound::new();
        props.set_list("textures", vec![NbtTag::Compound(tex_entry)]);
        let mut owner = NbtCompound::new();
        owner.set_string("Name", "Technoblade");
        owner.set_string("Id", "b876ec32-e396-476b-a115-8438d83c67d4");
        owner.set_compound("Properties", props);

        let mut owner_nbt = NbtCompound::new();
        owner_nbt.set_byte("SkullType", 3);
        owner_nbt.set_byte("Rot", 8);
        owner_nbt.set_compound("Owner", owner);

        let pos_owner = BlockPos::new(10, 64, 10);
        store.apply_update_tile_entity(
            pos_owner,
            update_actions::SKULL,
            &NbtTag::Compound(owner_nbt),
        );
        assert_eq!(
            store.get(pos_owner),
            Some(&TileEntityData::Skull {
                skull_type: 3,
                rotation: 8,
                owner_name: Some("Technoblade".to_string()),
                owner_id: Some("b876ec32-e396-476b-a115-8438d83c67d4".to_string()),
                owner_textures_b64: Some(owner_b64.to_string()),
            })
        );

        // 2. ItemStack / plugin-style `"SkullOwner"` compound with Name, Id, and Properties.textures[0].Value.
        let skull_owner_b64 = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvZGVmIn19fQ==";
        let mut tex_entry_2 = NbtCompound::new();
        tex_entry_2.set_string("Value", skull_owner_b64);
        let mut props_2 = NbtCompound::new();
        props_2.set_list("textures", vec![NbtTag::Compound(tex_entry_2)]);
        let mut skull_owner = NbtCompound::new();
        skull_owner.set_string("Name", "Notch");
        skull_owner.set_string("Id", "069a79f4-44e9-4726-a5be-fca90e38aaf5");
        skull_owner.set_compound("Properties", props_2);

        let mut skull_owner_nbt = NbtCompound::new();
        skull_owner_nbt.set_byte("SkullType", 3);
        skull_owner_nbt.set_byte("Rot", 3);
        skull_owner_nbt.set_compound("SkullOwner", skull_owner);

        let pos_skull_owner = BlockPos::new(11, 64, 10);
        store.apply_update_tile_entity(
            pos_skull_owner,
            update_actions::SKULL,
            &NbtTag::Compound(skull_owner_nbt),
        );
        assert_eq!(
            store.get(pos_skull_owner),
            Some(&TileEntityData::Skull {
                skull_type: 3,
                rotation: 3,
                owner_name: Some("Notch".to_string()),
                owner_id: Some("069a79f4-44e9-4726-a5be-fca90e38aaf5".to_string()),
                owner_textures_b64: Some(skull_owner_b64.to_string()),
            })
        );

        // 3. Nameless custom server head (only Id + Properties.textures[0].Value, no Name).
        let custom_b64 = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvOTk5In19fQ==";
        let mut tex_entry_3 = NbtCompound::new();
        tex_entry_3.set_string("Value", custom_b64);
        let mut props_3 = NbtCompound::new();
        props_3.set_list("textures", vec![NbtTag::Compound(tex_entry_3)]);
        let mut custom_owner = NbtCompound::new();
        custom_owner.set_string("Id", "11111111-2222-3333-4444-555555555555");
        custom_owner.set_compound("Properties", props_3);

        let mut custom_nbt = NbtCompound::new();
        custom_nbt.set_byte("SkullType", 3);
        custom_nbt.set_byte("Rot", 15);
        custom_nbt.set_compound("Owner", custom_owner);

        let pos_custom = BlockPos::new(12, 64, 10);
        store.apply_update_tile_entity(
            pos_custom,
            update_actions::SKULL,
            &NbtTag::Compound(custom_nbt),
        );
        assert_eq!(
            store.get(pos_custom),
            Some(&TileEntityData::Skull {
                skull_type: 3,
                rotation: 15,
                owner_name: None,
                owner_id: Some("11111111-2222-3333-4444-555555555555".to_string()),
                owner_textures_b64: Some(custom_b64.to_string()),
            })
        );
    }

    #[test]
    fn wave6b1_beacon_sky_access_uses_light_opacity_and_exempts_bedrock() {
        // Exact vanilla 1.8.9 `TileEntityBeacon.java:104`:
        // occludes beam iff `getLightOpacity() >= 15 && block != Blocks.bedrock`.
        let pos = BlockPos::new(4, 60, 4);

        // 1. Clear sky + transparent / low-opacity blocks (< 15) + Bedrock (id=7, exempt) MUST pass!
        let mut clear_world = ClientWorld::new();
        clear_world.set_block(4, 60, 4, tile_entity_blocks::BEACON << 4);
        clear_world.set_block(4, 62, 4, 7 << 4);   // Bedrock (opacity 255, explicitly exempt!)
        clear_world.set_block(4, 64, 4, 20 << 4);  // Glass (opacity 0)
        clear_world.set_block(4, 66, 4, 9 << 4);   // Water (opacity 3)
        clear_world.set_block(4, 68, 4, 79 << 4);  // Ice (opacity 3)
        clear_world.set_block(4, 70, 4, 18 << 4);  // Leaves (opacity 1)
        clear_world.set_block(4, 72, 4, 30 << 4);  // Cobweb (opacity 1)
        clear_world.set_block(4, 74, 4, 54 << 4);  // Chest (opacity 0)
        clear_world.set_block(4, 76, 4, (78 << 4) | 7); // 8-layer Snow (opacity 0 in 1.8.9)
        clear_world.set_block(4, 78, 4, 33 << 4);  // Piston (opacity 0)
        clear_world.set_block(4, 80, 4, 166 << 4); // Barrier (opacity 0)
        clear_world.set_block(4, 82, 4, (tile_entity_blocks::STAINED_GLASS << 4) | 11); // Blue stained glass
        let (sky_clear, segments) = TileEntityStore::compute_beacon_segments(&clear_world, pos);
        assert!(sky_clear, "bedrock and opacity<15 blocks must NOT block beacon sky beam");
        assert!(!segments.is_empty());
        assert_eq!(segments.last().unwrap().color, STAINED_GLASS_RGB[11]);

        // 2. Full opaque blocks (stone=1) AND non-opaque blocks with vanilla `setLightOpacity(255)`
        //    (stone_slab=44, wooden_slab=126, oak_stairs=53, farmland=60) MUST block the beam!
        for (name, blocking_state) in [
            ("stone", 1u16 << 4),
            ("stone_slab", 44u16 << 4),
            ("wooden_slab", 126u16 << 4),
            ("oak_stairs", 53u16 << 4),
            ("farmland", 60u16 << 4),
        ] {
            let mut w = ClientWorld::new();
            w.set_block(4, 60, 4, tile_entity_blocks::BEACON << 4);
            w.set_block(4, 65, 4, blocking_state);
            let (clear, segs) = TileEntityStore::compute_beacon_segments(&w, pos);
            assert!(
                !clear && segs.is_empty(),
                "{name} has light_opacity >= 15 in vanilla 1.8.9 and MUST block beacon beam"
            );
        }
    }

    #[test]
    fn wave10_client_beacon_deactivates_cleanly_when_pyramid_broken() {
        let mut world = ClientWorld::new();
        let mut store = TileEntityStore::new();
        let bpos = BlockPos::new(8, 65, 8);
        world.set_block(8, 65, 8, tile_entity_blocks::BEACON << 4);
        // Build a complete 3x3 Iron Block (42) level-1 pyramid underneath at y = 64.
        for dx in -1..=1 {
            for dz in -1..=1 {
                world.set_block(8 + dx, 64, 8 + dz, 42 << 4);
            }
        }
        store.on_block_change(bpos, tile_entity_blocks::BEACON << 4);
        store.refresh_beacon(&world, bpos);

        match store.get(bpos) {
            Some(TileEntityData::Beacon { active, levels, .. }) => {
                assert!(*active, "beacon over 3x3 iron pyramid must be active");
                assert_eq!(*levels, 1);
            }
            other => panic!("expected Beacon TE, got {other:?}"),
        }
        assert!(!store.beacon_beam_segments(bpos).is_empty());

        // Break one pyramid block -> pyramid_levels drops to 0 -> beacon MUST deactivate & clear beam!
        world.set_block(7, 64, 7, blocks::AIR);
        store.refresh_beacons_near(&world, BlockPos::new(7, 64, 7));

        match store.get(bpos) {
            Some(TileEntityData::Beacon { active, levels, .. }) => {
                assert!(!*active, "beacon MUST deactivate when pyramid is broken");
                assert_eq!(*levels, 0, "beacon levels MUST drop to 0 when pyramid is broken");
            }
            other => panic!("expected Beacon TE, got {other:?}"),
        }
        assert!(
            store.beacon_beam_segments(bpos).is_empty(),
            "deactivated beacon must clear cached beam segments"
        );
    }
}
