//! 1-to-1 vanilla Minecraft 1.8.9 fluid flow, fire spread, and random-tick simulation.
//!
//! Matches decompiled vanilla 1.8.9 sources:
//! - `net.minecraft.block.BlockDynamicLiquid` (`updateTick`, `tryFlowInto`, `func_176374_a`,
//!   `getPossibleFlowDirections`, `isBlocked`, `checkAdjacentBlock`, `canFlowInto`)
//! - `net.minecraft.block.BlockLiquid` (`tickRate`, `checkForMixing`, `getEffectiveFlowDecay`)
//! - `net.minecraft.block.BlockStaticLiquid` (`onNeighborBlockChange`, `updateTick`)
//! - `net.minecraft.block.BlockFire` (`init`, `updateTick`, `catchOnFire`, `getNeighborEncouragement`)
//! - `net.minecraft.block.BlockGrass` & `BlockMycelium` (`updateTick`)
//! - `net.minecraft.block.BlockFarmland` (`updateTick`, `hasWater`, `hasCrops`)
//! - `net.minecraft.block.BlockCrops`, `BlockCarrot`, `BlockPotato`, `BlockStem` (`updateTick`, `getGrowthChance`)
//! - `net.minecraft.block.BlockReed`, `BlockCactus`, `BlockNetherWart` (`updateTick`)
//! - `net.minecraft.block.BlockLeaves`, `BlockOldLeaf`, `BlockNewLeaf` (`updateTick`, `breakBlock`)
//! - `net.minecraft.block.BlockIce` (`updateTick`)
//! - `net.minecraft.block.BlockSapling` (`updateTick`, `grow`)

use std::collections::{BTreeMap, HashMap, VecDeque};

// ============================================================================
// Block State Encoding & Vanilla 1.8.9 Numeric Block IDs
// ============================================================================

/// Extracts the 12-bit numeric block ID from a 1.8.9 16-bit block state `(id << 4) | meta`.
#[inline]
pub const fn block_id(state: u16) -> u16 {
    state >> 4
}

/// Extracts the 4-bit metadata (`0..=15`) from a 1.8.9 16-bit block state `(id << 4) | meta`.
#[inline]
pub const fn block_meta(state: u16) -> u8 {
    (state & 0x0F) as u8
}

/// Packs a numeric block ID and 4-bit metadata into a 1.8.9 16-bit block state.
#[inline]
pub const fn make_state(id: u16, meta: u8) -> u16 {
    (id << 4) | ((meta & 0x0F) as u16)
}

/// Vanilla Minecraft 1.8.9 numeric block IDs (`net.minecraft.block.Block::registerBlocks`).
pub mod ids {
    pub const AIR: u16 = 0;
    pub const STONE: u16 = 1;
    pub const GRASS: u16 = 2;
    pub const DIRT: u16 = 3;
    pub const COBBLESTONE: u16 = 4;
    pub const PLANKS: u16 = 5;
    pub const SAPLING: u16 = 6;
    pub const BEDROCK: u16 = 7;
    pub const FLOWING_WATER: u16 = 8;
    pub const WATER: u16 = 9;
    pub const FLOWING_LAVA: u16 = 10;
    pub const LAVA: u16 = 11;
    pub const SAND: u16 = 12;
    pub const LOG: u16 = 17;
    pub const LEAVES: u16 = 18;
    pub const GLASS: u16 = 20;
    pub const WEB: u16 = 30;
    pub const TALLGRASS: u16 = 31;
    pub const DEADBUSH: u16 = 32;
    pub const WOOL: u16 = 35;
    pub const YELLOW_FLOWER: u16 = 37;
    pub const RED_FLOWER: u16 = 38;
    pub const STONE_SLAB: u16 = 44;
    pub const TNT: u16 = 46;
    pub const BOOKSHELF: u16 = 47;
    pub const OBSIDIAN: u16 = 49;
    pub const TORCH: u16 = 50;
    pub const FIRE: u16 = 51;
    pub const OAK_STAIRS: u16 = 53;
    pub const WHEAT: u16 = 59;
    pub const FARMLAND: u16 = 60;
    pub const STANDING_SIGN: u16 = 63;
    pub const WOODEN_DOOR: u16 = 64;
    pub const LADDER: u16 = 65;
    pub const STONE_STAIRS: u16 = 67;
    pub const WALL_SIGN: u16 = 68;
    pub const IRON_DOOR: u16 = 71;
    pub const SNOW_LAYER: u16 = 78;
    pub const ICE: u16 = 79;
    pub const SNOW: u16 = 80;
    pub const CACTUS: u16 = 81;
    pub const REEDS: u16 = 83;
    pub const OAK_FENCE: u16 = 85;
    pub const PUMPKIN: u16 = 86;
    pub const NETHERRACK: u16 = 87;
    pub const SOUL_SAND: u16 = 88;
    pub const GLOWSTONE: u16 = 89;
    pub const PORTAL: u16 = 90;
    pub const MELON_BLOCK: u16 = 103;
    pub const PUMPKIN_STEM: u16 = 104;
    pub const MELON_STEM: u16 = 105;
    pub const VINE: u16 = 106;
    pub const OAK_FENCE_GATE: u16 = 107;
    pub const BRICK_STAIRS: u16 = 108;
    pub const STONE_BRICK_STAIRS: u16 = 109;
    pub const MYCELIUM: u16 = 110;
    pub const NETHER_BRICK_STAIRS: u16 = 114;
    pub const NETHER_WART: u16 = 115;
    pub const END_PORTAL: u16 = 119;
    pub const DOUBLE_WOODEN_SLAB: u16 = 125;
    pub const WOODEN_SLAB: u16 = 126;
    pub const SANDSTONE_STAIRS: u16 = 128;
    pub const SPRUCE_STAIRS: u16 = 134;
    pub const BIRCH_STAIRS: u16 = 135;
    pub const JUNGLE_STAIRS: u16 = 136;
    pub const CARROTS: u16 = 141;
    pub const POTATOES: u16 = 142;
    pub const HOPPER: u16 = 154;
    pub const QUARTZ_STAIRS: u16 = 156;
    pub const LEAVES2: u16 = 161;
    pub const LOG2: u16 = 162;
    pub const ACACIA_STAIRS: u16 = 163;
    pub const DARK_OAK_STAIRS: u16 = 164;
    pub const HAY_BLOCK: u16 = 170;
    pub const CARPET: u16 = 171;
    pub const COAL_BLOCK: u16 = 173;
    pub const PACKED_ICE: u16 = 174;
    pub const DOUBLE_PLANT: u16 = 175;
    pub const RED_SANDSTONE_STAIRS: u16 = 180;
    pub const STONE_SLAB2: u16 = 182;
    pub const SPRUCE_FENCE_GATE: u16 = 183;
    pub const BIRCH_FENCE_GATE: u16 = 184;
    pub const JUNGLE_FENCE_GATE: u16 = 185;
    pub const DARK_OAK_FENCE_GATE: u16 = 186;
    pub const ACACIA_FENCE_GATE: u16 = 187;
    pub const SPRUCE_FENCE: u16 = 188;
    pub const BIRCH_FENCE: u16 = 189;
    pub const JUNGLE_FENCE: u16 = 190;
    pub const DARK_OAK_FENCE: u16 = 191;
    pub const ACACIA_FENCE: u16 = 192;
    pub const SPRUCE_DOOR: u16 = 193;
    pub const BIRCH_DOOR: u16 = 194;
    pub const JUNGLE_DOOR: u16 = 195;
    pub const ACACIA_DOOR: u16 = 196;
    pub const DARK_OAK_DOOR: u16 = 197;
}

// ============================================================================
// Coordinates, Directions, Environment & Java-Compatible PRNG
// ============================================================================

/// Integer world block coordinate (`net.minecraft.util.BlockPos`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockCoord {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockCoord {
    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub const fn add(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            z: self.z + dz,
        }
    }

    #[inline]
    pub const fn up(self) -> Self {
        self.add(0, 1, 0)
    }

    #[inline]
    pub const fn down(self) -> Self {
        self.add(0, -1, 0)
    }

    #[inline]
    pub const fn north(self) -> Self {
        self.add(0, 0, -1)
    }

    #[inline]
    pub const fn south(self) -> Self {
        self.add(0, 0, 1)
    }

    #[inline]
    pub const fn west(self) -> Self {
        self.add(-1, 0, 0)
    }

    #[inline]
    pub const fn east(self) -> Self {
        self.add(1, 0, 0)
    }

    #[inline]
    pub const fn offset_horizontal(self, dir: HorizontalDir) -> Self {
        match dir {
            HorizontalDir::North => self.north(),
            HorizontalDir::East => self.east(),
            HorizontalDir::South => self.south(),
            HorizontalDir::West => self.west(),
        }
    }

    #[inline]
    pub const fn offset_cardinal(self, dir: CardinalDir) -> Self {
        match dir {
            CardinalDir::Down => self.down(),
            CardinalDir::Up => self.up(),
            CardinalDir::North => self.north(),
            CardinalDir::South => self.south(),
            CardinalDir::West => self.west(),
            CardinalDir::East => self.east(),
        }
    }
}

impl From<(i32, i32, i32)> for BlockCoord {
    #[inline]
    fn from((x, y, z): (i32, i32, i32)) -> Self {
        Self { x, y, z }
    }
}

/// Horizontal cardinal directions in exact `EnumFacing.Plane.HORIZONTAL` iteration order
/// (`NORTH`, `EAST`, `SOUTH`, `WEST`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HorizontalDir {
    North,
    East,
    South,
    West,
}

impl HorizontalDir {
    pub const ALL: [HorizontalDir; 4] = [
        HorizontalDir::North,
        HorizontalDir::East,
        HorizontalDir::South,
        HorizontalDir::West,
    ];

    #[inline]
    pub const fn opposite(self) -> Self {
        match self {
            HorizontalDir::North => HorizontalDir::South,
            HorizontalDir::East => HorizontalDir::West,
            HorizontalDir::South => HorizontalDir::North,
            HorizontalDir::West => HorizontalDir::East,
        }
    }
}

/// All 6 cardinal directions in exact `EnumFacing.values()` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardinalDir {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl CardinalDir {
    pub const ALL: [CardinalDir; 6] = [
        CardinalDir::Down,
        CardinalDir::Up,
        CardinalDir::North,
        CardinalDir::South,
        CardinalDir::West,
        CardinalDir::East,
    ];
}

/// Dimension provider flags matching `WorldProviderSurface`, `WorldProviderHell`, and `WorldProviderEnd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DimensionKind {
    Overworld,
    Nether,
    End,
}

impl DimensionKind {
    /// Matches `WorldProvider.doesWaterVaporize()` (`true` in Nether).
    #[inline]
    pub const fn does_water_vaporize(self) -> bool {
        matches!(self, DimensionKind::Nether)
    }

    /// Matches `WorldProvider.getHasNoSky()` (`true` in Nether and End).
    #[inline]
    pub const fn has_no_sky(self) -> bool {
        matches!(self, DimensionKind::Nether | DimensionKind::End)
    }
}

/// Global world rules and environment parameters consumed by block ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldEnv {
    pub dimension: DimensionKind,
    /// Vanilla `EnumDifficulty.getDifficultyId()`: `0` = Peaceful, `1` = Easy, `2` = Normal, `3` = Hard.
    pub difficulty: u8,
    /// `doFireTick` gamerule.
    pub do_fire_tick: bool,
    /// Global weather flag (`World.isRaining()`).
    pub is_raining: bool,
}

impl Default for WorldEnv {
    fn default() -> Self {
        Self {
            dimension: DimensionKind::Overworld,
            difficulty: 2, // Normal
            do_fire_tick: true,
            is_raining: false,
        }
    }
}

impl WorldEnv {
    pub const fn overworld() -> Self {
        Self {
            dimension: DimensionKind::Overworld,
            difficulty: 2,
            do_fire_tick: true,
            is_raining: false,
        }
    }

    pub const fn nether() -> Self {
        Self {
            dimension: DimensionKind::Nether,
            difficulty: 2,
            do_fire_tick: true,
            is_raining: false,
        }
    }

    pub const fn end() -> Self {
        Self {
            dimension: DimensionKind::End,
            difficulty: 2,
            do_fire_tick: true,
            is_raining: false,
        }
    }
}

/// Exact 48-bit `java.util.Random` LCG matching vanilla 1.8.9 `World.rand`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct JavaRng(valkyria_core::JavaLcg);

impl JavaRng {
    /// Constructs a PRNG with the same initial scrambling as `new java.util.Random(seed)`.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self(valkyria_core::JavaLcg::from_u64(seed))
    }

    /// Exact `java.util.Random.nextInt(int bound)` with rejection sampling.
    #[inline]
    pub fn next_int(&mut self, bound: i32) -> i32 {
        self.0.next_int(bound)
    }
}

// ============================================================================
// Vanilla 1.8.9 Block Material & Light Opacity Helpers
// ============================================================================

/// Returns vanilla 1.8.9 `Block.getLightOpacity()` (`0..=255`), delegated to [`crate::block_props`].
#[inline]
pub const fn block_light_opacity(state: u16) -> u8 {
    crate::block_props(state).light_opacity
}

/// Returns true if `id` is a vanilla 1.8.9 door (`BlockDoor`: all 6 wooden doors + iron door).
#[inline]
pub const fn is_door(id: u16) -> bool {
    crate::block_registry::is_door_id(id)
}

/// Returns true if `id` is a vanilla 1.8.9 stair block (`BlockStairs`).
#[inline]
pub const fn is_stairs(id: u16) -> bool {
    crate::block_registry::is_stairs_id(id)
}

/// Returns true if `id` is a vanilla 1.8.9 half slab (`BlockSlab` single).
#[inline]
pub const fn is_half_slab(id: u16) -> bool {
    matches!(id, 44 | 126 | 182)
}

/// Returns true if the block's `Material.blocksMovement()` is `true` in vanilla 1.8.9.
///
/// Materials with `blocksMovement() == false`:
/// `air`, `water`, `lava`, `plants`, `vine`, `fire`, `circuits`, `carpet`, `snow` (layer),
/// `portal`, `web`.
#[inline]
pub const fn material_blocks_movement(state: u16) -> bool {
    let id = block_id(state);
    !matches!(
        id,
        // Material.air
        0
        // Material.plants / vine
        | 6 | 31 | 32 | 37 | 38 | 39 | 40 | 59 | 83 | 104 | 105 | 106 | 111 | 115 | 127 | 141 | 142 | 175
        // Material.water / lava
        | 8 | 9 | 10 | 11
        // Material.circuits (rails, torches, redstone, buttons, levers, repeaters, comparators, tripwire, ladder? NO: ladder is Material.circuits!)
        | 27 | 28 | 50 | 55 | 65 | 66 | 69 | 75 | 76 | 77 | 93 | 94 | 131 | 132 | 140 | 143 | 149 | 150 | 157
        // Material.web
        | 30
        // Material.fire
        | 51
        // Material.snow (snow_layer)
        | 78
        // Material.portal
        | 90 | 119
        // Material.carpet
        | 171
    )
}

/// Returns true if the block's `Material.isSolid()` is `true` in vanilla 1.8.9.
///
/// Matches `Material.isSolid()`: `true` for all materials except `air`, `water`, `lava`,
/// `plants`, `vine`, `fire`, `circuits`, `carpet`, `snow` (layer), `portal`.
/// Note: `Material.web` has `isSolid() == true` and `blocksMovement() == false`.
#[inline]
pub const fn material_is_solid(state: u16) -> bool {
    let id = block_id(state);
    if id == ids::WEB {
        return true;
    }
    material_blocks_movement(state)
}

/// Returns true if the block's `Material.getCanBurn()` is `true` in vanilla 1.8.9
/// (`wood`, `leaves`, `vine`, `cloth`, `carpet`, `tnt`).
#[cfg(test)]
#[inline]
const fn material_can_burn(state: u16) -> bool {
    matches!(
        block_id(state),
        // Material.wood
        5 | 17 | 25 | 47 | 53 | 54 | 58 | 63 | 64 | 68 | 72 | 84 | 85 | 96 | 99 | 100
        | 107 | 125 | 126 | 134 | 135 | 136 | 146 | 151 | 162 | 163 | 164 | 176 | 177 | 178
        | 183..=197
        // Material.leaves
        | 18 | 161
        // Material.cloth
        | 35
        // Material.tnt
        | 46
        // Material.vine
        | 106
        // Material.carpet
        | 171
    )
}

/// Returns true if `state` has a solid top surface matching `World.doesBlockHaveSolidTopSurface`.
#[inline]
pub const fn has_solid_top_surface(state: u16) -> bool {
    let id = block_id(state);
    let meta = block_meta(state);

    if is_stairs(id) {
        // BlockStairs.HALF == TOP is bit 2 (0x4)
        return (meta & 4) != 0;
    }
    if is_half_slab(id) {
        // BlockSlab.HALF == TOP is bit 3 (0x8)
        return (meta & 8) != 0;
    }
    if id == ids::HOPPER {
        return true;
    }
    if id == ids::SNOW_LAYER {
        // BlockSnow.LAYERS == 7 -> metadata 6 (vanilla 1.8.9 quirk in World.java:1706)
        return (meta & 7) == 6;
    }

    // Material.isOpaque() && Block.isFullCube()
    // Excludes translucent materials (glass, ice, leaves, tnt, cactus, snow_layer)
    // and non-full cubes (fences, chests, walls, farmland, enchanting table, cake, etc.).
    // Note: Slime (165, Material.clay), Mob Spawner (52, Material.rock), Redstone Block (152),
    // and Barrier (166, Material.barrier) all have opaque materials and full cubes!
    let is_translucent_material = matches!(
        id,
        18 | 20 | 46 | 79 | 81 | 89 | 95 | 102 | 160 | 161 | 169
    );
    let is_non_full_cube = matches!(
        id,
        26 | 29 | 33 | 34 | 36 | 54 | 60 | 63 | 64 | 68 | 70 | 71 | 72 | 85 | 92 | 96
            | 101 | 107 | 113 | 116 | 117 | 118 | 120 | 122 | 130 | 138 | 139 | 144 | 145 | 146
            | 147 | 148 | 151 | 167 | 176 | 177 | 178 | 183..=197
    );

    material_blocks_movement(state) && !is_translucent_material && !is_non_full_cube
}

// ============================================================================
// World Access Traits & Reference In-Memory World
// ============================================================================

/// Read-only world view required by fluid, fire, and random-tick simulation.
pub trait TickWorldView {
    /// Returns the 16-bit 1.8.9 block state `(id << 4) | meta` at `pos` (air outside `0..256`).
    fn get_block(&self, pos: BlockCoord) -> u16;

    /// Returns combined light level (`0..=15`) at `pos` (`World.getLightFromNeighbors` / `World.getLight`).
    fn get_light(&self, _pos: BlockCoord) -> u8 {
        15
    }

    /// Returns block-emitted light level (`0..=15`) at `pos` (`World.getLightFor(EnumSkyBlock.BLOCK, pos)`).
    fn get_block_light(&self, _pos: BlockCoord) -> u8 {
        0
    }

    /// Returns whether `pos` can directly see the sky (`World.canSeeSky`).
    fn can_see_sky(&self, _pos: BlockCoord) -> bool {
        true
    }

    /// Returns whether rain is hitting `pos` (`World.isRainingAt`).
    fn is_raining_at(&self, _pos: BlockCoord) -> bool {
        false
    }

    /// Returns whether `pos` is in a high-humidity biome (`World.isBlockinHighHumidity`).
    fn is_high_humidity(&self, _pos: BlockCoord) -> bool {
        false
    }

    /// Returns whether the box `[min..=max]` is loaded (`World.isAreaLoaded`).
    fn is_area_loaded(&self, _min: BlockCoord, _max: BlockCoord) -> bool {
        true
    }
}

/// Mutable world extension for applying block updates directly.
pub trait TickWorld: TickWorldView {
    fn set_block(&mut self, pos: BlockCoord, state: u16);
}

/// Sparse in-memory world useful for headless simulation and unit testing.
#[derive(Debug, Clone)]
pub struct SparseTickWorld {
    pub blocks: HashMap<BlockCoord, u16>,
    pub default_light: u8,
    pub light_overrides: HashMap<BlockCoord, u8>,
    pub default_block_light: u8,
    pub block_light_overrides: HashMap<BlockCoord, u8>,
    pub default_can_see_sky: bool,
    pub sky_overrides: HashMap<BlockCoord, bool>,
    pub raining_positions: HashMap<BlockCoord, bool>,
    pub high_humidity: bool,
}

impl Default for SparseTickWorld {
    fn default() -> Self {
        Self {
            blocks: HashMap::new(),
            default_light: 15,
            light_overrides: HashMap::new(),
            default_block_light: 0,
            block_light_overrides: HashMap::new(),
            default_can_see_sky: true,
            sky_overrides: HashMap::new(),
            raining_positions: HashMap::new(),
            high_humidity: false,
        }
    }
}

impl SparseTickWorld {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fills an inclusive axis-aligned box `[min..=max]` with `state`.
    pub fn fill_box(&mut self, min: BlockCoord, max: BlockCoord, state: u16) {
        for y in min.y..=max.y {
            for z in min.z..=max.z {
                for x in min.x..=max.x {
                    self.set_block(BlockCoord::new(x, y, z), state);
                }
            }
        }
    }
}

impl TickWorldView for SparseTickWorld {
    fn get_block(&self, pos: BlockCoord) -> u16 {
        if !(0..256).contains(&pos.y) {
            return make_state(ids::AIR, 0);
        }
        self.blocks.get(&pos).copied().unwrap_or(0)
    }

    fn get_light(&self, pos: BlockCoord) -> u8 {
        self.light_overrides.get(&pos).copied().unwrap_or(self.default_light)
    }

    fn get_block_light(&self, pos: BlockCoord) -> u8 {
        self.block_light_overrides
            .get(&pos)
            .copied()
            .unwrap_or(self.default_block_light)
    }

    fn can_see_sky(&self, pos: BlockCoord) -> bool {
        self.sky_overrides.get(&pos).copied().unwrap_or(self.default_can_see_sky)
    }

    fn is_raining_at(&self, pos: BlockCoord) -> bool {
        self.raining_positions.get(&pos).copied().unwrap_or(false)
    }

    fn is_high_humidity(&self, _pos: BlockCoord) -> bool {
        self.high_humidity
    }
}

impl TickWorld for SparseTickWorld {
    fn set_block(&mut self, pos: BlockCoord, state: u16) {
        if !(0..256).contains(&pos.y) {
            return;
        }
        if state == 0 {
            self.blocks.remove(&pos);
        } else {
            self.blocks.insert(pos, state);
        }
    }
}

// ============================================================================
// 1. Exact Water & Lava Flow Simulation (BlockDynamicLiquid & BlockLiquid)
// ============================================================================

/// Fluid material type (`Material.water` vs `Material.lava`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiquidKind {
    Water,
    Lava,
}

impl LiquidKind {
    /// Returns the liquid kind for a block ID (`8`/`9` -> Water, `10`/`11` -> Lava).
    #[inline]
    pub const fn from_block_id(id: u16) -> Option<Self> {
        match id {
            ids::FLOWING_WATER | ids::WATER => Some(LiquidKind::Water),
            ids::FLOWING_LAVA | ids::LAVA => Some(LiquidKind::Lava),
            _ => None,
        }
    }

    #[inline]
    pub const fn flowing_id(self) -> u16 {
        match self {
            LiquidKind::Water => ids::FLOWING_WATER,
            LiquidKind::Lava => ids::FLOWING_LAVA,
        }
    }

    #[inline]
    pub const fn static_id(self) -> u16 {
        match self {
            LiquidKind::Water => ids::WATER,
            LiquidKind::Lava => ids::LAVA,
        }
    }

    /// Vanilla 1.8.9 `BlockLiquid.tickRate(World)`:
    /// - Water: `5`
    /// - Lava: `10` when `hasNoSky` (Nether/End), `30` in Overworld
    #[inline]
    pub const fn tick_rate(self, env: WorldEnv) -> u32 {
        match self {
            LiquidKind::Water => 5,
            LiquidKind::Lava => {
                if env.dimension.has_no_sky() {
                    10
                } else {
                    30
                }
            }
        }
    }

    /// Vanilla 1.8.9 horizontal flow decay per block (`BlockDynamicLiquid.updateTick`):
    /// - Water: `1` (spreads 7 blocks horizontally)
    /// - Lava in Overworld (`!doesWaterVaporize`): `2` (spreads 3 blocks horizontally)
    /// - Lava in Nether (`doesWaterVaporize`): `1` (spreads 7 blocks horizontally)
    #[inline]
    pub const fn flow_decay(self, env: WorldEnv) -> i32 {
        match self {
            LiquidKind::Water => 1,
            LiquidKind::Lava => {
                if env.dimension.does_water_vaporize() {
                    1
                } else {
                    2
                }
            }
        }
    }
}

/// A single block state mutation produced by a fluid or world tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockSetOp {
    pub pos: BlockCoord,
    pub state: u16,
    pub notify_neighbors: bool,
}

/// A scheduled future block tick (`World.scheduleUpdate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledTick {
    pub pos: BlockCoord,
    pub block_id: u16,
    pub delay_ticks: u32,
}

/// Side effects emitted during liquid flow/mixing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FluidEffect {
    /// Vanilla `BlockLiquid.triggerMixEffects` (`random.fizz` + 8 `SMOKE_LARGE` particles).
    MixFizz(BlockCoord),
    /// Water washed away a non-air replaceable block (`dropBlockAsItem`).
    DropBlock { pos: BlockCoord, prev_state: u16 },
}

/// Complete deterministic mutation plan produced by [`step_dynamic_liquid`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FluidTickPlan {
    pub block_changes: Vec<BlockSetOp>,
    pub scheduled_ticks: Vec<ScheduledTick>,
    pub notify_positions: Vec<BlockCoord>,
    pub effects: Vec<FluidEffect>,
}

impl FluidTickPlan {
    /// Applies all planned block changes to `world` in exact execution order.
    pub fn apply(&self, world: &mut impl TickWorld) {
        for op in &self.block_changes {
            world.set_block(op.pos, op.state);
        }
    }
}

/// Overlay view combining a base `TickWorldView` with mutations accumulated inside one tick.
struct PlanOverlay<'a, W: TickWorldView> {
    base: &'a W,
    overrides: HashMap<BlockCoord, u16>,
}

impl<'a, W: TickWorldView> PlanOverlay<'a, W> {
    fn new(base: &'a W) -> Self {
        Self {
            base,
            overrides: HashMap::new(),
        }
    }

    #[inline]
    fn get_block(&self, pos: BlockCoord) -> u16 {
        if !(0..256).contains(&pos.y) {
            return 0;
        }
        self.overrides
            .get(&pos)
            .copied()
            .unwrap_or_else(|| self.base.get_block(pos))
    }

    #[inline]
    fn set_block(&mut self, pos: BlockCoord, state: u16) {
        if (0..256).contains(&pos.y) {
            self.overrides.insert(pos, state);
        }
    }
}

/// Returns the liquid level (`0..=15`) at `pos` if it matches `kind`, else `-1` (`BlockLiquid.getLevel`).
#[inline]
pub fn liquid_level(state: u16, kind: LiquidKind) -> i32 {
    if LiquidKind::from_block_id(block_id(state)) == Some(kind) {
        block_meta(state) as i32
    } else {
        -1
    }
}

/// Exact vanilla `BlockDynamicLiquid.isBlocked(World, BlockPos, IBlockState)`.
#[inline]
pub const fn is_liquid_blocked(state: u16) -> bool {
    let id = block_id(state);
    if is_door(id) || id == ids::STANDING_SIGN || id == ids::LADDER || id == ids::REEDS {
        return true;
    }
    if id == ids::PORTAL || id == ids::END_PORTAL {
        return true;
    }
    material_blocks_movement(state)
}

/// Exact vanilla `BlockDynamicLiquid.canFlowInto(World, BlockPos, IBlockState)`.
#[inline]
pub const fn can_liquid_flow_into(kind: LiquidKind, state: u16) -> bool {
    let target_kind = LiquidKind::from_block_id(block_id(state));
    if matches!(target_kind, Some(k) if k as u8 == kind as u8) {
        return false;
    }
    if matches!(target_kind, Some(LiquidKind::Lava)) {
        return false;
    }
    !is_liquid_blocked(state)
}

/// Exact vanilla `BlockLiquid.checkForMixing(World, BlockPos, IBlockState)`.
///
/// If `pos` contains lava (`10` or `11`) and any cardinal neighbor EXCEPT `DOWN`
/// (`UP, NORTH, SOUTH, WEST, EAST`) contains water (`8` or `9`):
/// - `level == 0` -> **Obsidian (`49`)**
/// - `level <= 4` -> **Cobblestone (`4`)**
/// Returns the resulting solid block state if mixing occurred, or `None`.
pub fn check_for_mixing(world: &impl TickWorldView, pos: BlockCoord) -> Option<u16> {
    check_for_mixing_state(pos, |p| world.get_block(p))
}

fn check_for_mixing_state(pos: BlockCoord, get_block: impl Fn(BlockCoord) -> u16) -> Option<u16> {
    let state = get_block(pos);
    if LiquidKind::from_block_id(block_id(state)) != Some(LiquidKind::Lava) {
        return None;
    }
    let touches_water = [
        CardinalDir::Up,
        CardinalDir::North,
        CardinalDir::South,
        CardinalDir::West,
        CardinalDir::East,
    ]
    .iter()
    .any(|&dir| LiquidKind::from_block_id(block_id(get_block(pos.offset_cardinal(dir)))) == Some(LiquidKind::Water));

    if !touches_water {
        return None;
    }

    let level = block_meta(state);
    if level == 0 {
        Some(make_state(ids::OBSIDIAN, 0))
    } else if level <= 4 {
        Some(make_state(ids::COBBLESTONE, 0))
    } else {
        None
    }
}

/// Exact vanilla `BlockDynamicLiquid.func_176374_a` shortest-path downhill distance search (max depth `4`).
fn find_downhill_distance<W: TickWorldView>(
    world: &PlanOverlay<'_, W>,
    kind: LiquidKind,
    pos: BlockCoord,
    distance: i32,
    excluded_dir: HorizontalDir,
) -> i32 {
    let mut best = 1000;

    for dir in HorizontalDir::ALL {
        if dir == excluded_dir {
            continue;
        }
        let next = pos.offset_horizontal(dir);
        let next_state = world.get_block(next);
        if !is_liquid_blocked(next_state)
            && (LiquidKind::from_block_id(block_id(next_state)) != Some(kind) || block_meta(next_state) > 0)
        {
            if !is_liquid_blocked(world.get_block(next.down())) {
                return distance;
            }
            if distance < 4 {
                let sub = find_downhill_distance(world, kind, next, distance + 1, dir.opposite());
                if sub < best {
                    best = sub;
                }
            }
        }
    }

    best
}

/// Exact vanilla `BlockDynamicLiquid.getPossibleFlowDirections(World, BlockPos)`.
#[cfg(test)]
fn get_possible_flow_directions(
    world: &impl TickWorldView,
    kind: LiquidKind,
    pos: BlockCoord,
) -> Vec<HorizontalDir> {
    let overlay = PlanOverlay::new(world);
    get_possible_flow_directions_overlay(&overlay, kind, pos)
}

fn get_possible_flow_directions_overlay<W: TickWorldView>(
    world: &PlanOverlay<'_, W>,
    kind: LiquidKind,
    pos: BlockCoord,
) -> Vec<HorizontalDir> {
    let mut best = 1000;
    let mut dirs = Vec::with_capacity(4);

    for dir in HorizontalDir::ALL {
        let next = pos.offset_horizontal(dir);
        let next_state = world.get_block(next);
        if !is_liquid_blocked(next_state)
            && (LiquidKind::from_block_id(block_id(next_state)) != Some(kind) || block_meta(next_state) > 0)
        {
            let cost = if is_liquid_blocked(world.get_block(next.down())) {
                find_downhill_distance(world, kind, next, 1, dir.opposite())
            } else {
                0
            };

            if cost < best {
                dirs.clear();
            }
            if cost <= best {
                dirs.push(dir);
                best = cost;
            }
        }
    }

    dirs
}

/// Executes one exact vanilla 1.8.9 `BlockDynamicLiquid.updateTick` at `pos` and returns a [`FluidTickPlan`].
///
/// Covers:
/// - Water (`8`/`9`): tick rate `5`, decay `1`, max horizontal spread `7`, infinite source creation
///   when `>= 2` adjacent source blocks (`meta == 0`) lie above solid or water-source ground.
/// - Lava (`10`/`11`): tick rate `30` / decay `2` (spread `3`) in Overworld; tick rate `10` / decay `1`
///   (spread `7`) in Nether; random 4× deceleration when receding (`rand.nextInt(4) != 0`).
/// - Shortest-path downhill flow (`getPossibleFlowDirections`, depth `4`).
/// - Falling liquid (`meta | 0x8`).
/// - Water+lava mixing:
///   - Lava flowing down onto water -> **Stone (`1`)**
///   - Water touching lava source -> **Obsidian (`49`)**
///   - Water touching flowing lava (`meta <= 4`) -> **Cobblestone (`4`)**
pub fn step_dynamic_liquid(
    world: &impl TickWorldView,
    pos: BlockCoord,
    env: WorldEnv,
    rng: &mut JavaRng,
) -> FluidTickPlan {
    let mut plan = FluidTickPlan::default();
    let initial_state = world.get_block(pos);
    let Some(kind) = LiquidKind::from_block_id(block_id(initial_state)) else {
        return plan;
    };

    let mut overlay = PlanOverlay::new(world);

    // If lava at `pos` is already adjacent to water, mix immediately before flowing.
    if kind == LiquidKind::Lava {
        if let Some(mixed) = check_for_mixing_state(pos, |p| overlay.get_block(p)) {
            overlay.set_block(pos, mixed);
            plan.block_changes.push(BlockSetOp {
                pos,
                state: mixed,
                notify_neighbors: true,
            });
            plan.notify_positions.push(pos);
            plan.effects.push(FluidEffect::MixFizz(pos));
            return plan;
        }
    }

    let mut level = block_meta(initial_state) as i32;
    let decay = kind.flow_decay(env);
    let mut tick_delay = kind.tick_rate(env);

    if level > 0 {
        let mut min_neighbor = -100i32;
        let mut adjacent_sources = 0u32;

        for dir in HorizontalDir::ALL {
            let n_state = overlay.get_block(pos.offset_horizontal(dir));
            let mut n_level = liquid_level(n_state, kind);
            if n_level >= 0 {
                if n_level == 0 {
                    adjacent_sources += 1;
                }
                if n_level >= 8 {
                    n_level = 0;
                }
                if min_neighbor < 0 || n_level < min_neighbor {
                    min_neighbor = n_level;
                }
            }
        }

        let mut new_level = min_neighbor + decay;
        if new_level >= 8 || min_neighbor < 0 {
            new_level = -1;
        }

        let above_level = liquid_level(overlay.get_block(pos.up()), kind);
        if above_level >= 0 {
            new_level = if above_level >= 8 {
                above_level
            } else {
                above_level + 8
            };
        }

        // Infinite water source creation (`BlockDynamicLiquid.java:55-62`)
        if adjacent_sources >= 2 && kind == LiquidKind::Water {
            let below = overlay.get_block(pos.down());
            if material_is_solid(below) {
                new_level = 0;
            } else if LiquidKind::from_block_id(block_id(below)) == Some(LiquidKind::Water)
                && block_meta(below) == 0
            {
                new_level = 0;
            }
        }

        // Lava recedes slowly (`var7 *= 4` with 3/4 probability)
        if kind == LiquidKind::Lava
            && level < 8
            && new_level < 8
            && new_level > level
            && rng.next_int(4) != 0
        {
            tick_delay *= 4;
        }

        if new_level == level {
            let static_state = make_state(kind.static_id(), level as u8);
            overlay.set_block(pos, static_state);
            plan.block_changes.push(BlockSetOp {
                pos,
                state: static_state,
                notify_neighbors: false,
            });
        } else {
            level = new_level;
            if new_level < 0 {
                overlay.set_block(pos, 0);
                plan.block_changes.push(BlockSetOp {
                    pos,
                    state: 0,
                    notify_neighbors: true,
                });
                plan.notify_positions.push(pos);
            } else {
                let next_state = make_state(kind.flowing_id(), new_level as u8);
                overlay.set_block(pos, next_state);
                plan.block_changes.push(BlockSetOp {
                    pos,
                    state: next_state,
                    notify_neighbors: true,
                });
                plan.scheduled_ticks.push(ScheduledTick {
                    pos,
                    block_id: kind.flowing_id(),
                    delay_ticks: tick_delay,
                });
                plan.notify_positions.push(pos);
            }
        }
    } else {
        let static_state = make_state(kind.static_id(), 0);
        overlay.set_block(pos, static_state);
        plan.block_changes.push(BlockSetOp {
            pos,
            state: static_state,
            notify_neighbors: false,
        });
    }

    let down_pos = pos.down();
    let down_state = overlay.get_block(down_pos);

    if can_liquid_flow_into(kind, down_state) {
        // Lava flowing downward onto water -> Stone (`1`)
        if kind == LiquidKind::Lava
            && LiquidKind::from_block_id(block_id(down_state)) == Some(LiquidKind::Water)
        {
            let stone = make_state(ids::STONE, 0);
            overlay.set_block(down_pos, stone);
            plan.block_changes.push(BlockSetOp {
                pos: down_pos,
                state: stone,
                notify_neighbors: true,
            });
            plan.notify_positions.push(down_pos);
            plan.effects.push(FluidEffect::MixFizz(down_pos));
            return plan;
        }

        let fall_level = if level >= 8 { level } else { level + 8 } as u8;
        try_flow_into(&mut overlay, &mut plan, kind, down_pos, fall_level, env);
    } else if level >= 0 && (level == 0 || is_liquid_blocked(down_state)) {
        let dirs = get_possible_flow_directions_overlay(&overlay, kind, pos);
        let mut spread_level = level + decay;
        if level >= 8 {
            spread_level = 1;
        }
        if spread_level >= 8 {
            return plan;
        }
        for dir in dirs {
            let target = pos.offset_horizontal(dir);
            try_flow_into(&mut overlay, &mut plan, kind, target, spread_level as u8, env);
        }
    }

    plan
}

fn try_flow_into<W: TickWorldView>(
    overlay: &mut PlanOverlay<'_, W>,
    plan: &mut FluidTickPlan,
    kind: LiquidKind,
    target: BlockCoord,
    new_level: u8,
    env: WorldEnv,
) {
    let prev = overlay.get_block(target);
    if !can_liquid_flow_into(kind, prev) {
        return;
    }

    if block_id(prev) != ids::AIR {
        if kind == LiquidKind::Lava {
            plan.effects.push(FluidEffect::MixFizz(target));
        } else {
            plan.effects.push(FluidEffect::DropBlock {
                pos: target,
                prev_state: prev,
            });
        }
    }

    let flowing_state = make_state(kind.flowing_id(), new_level);
    overlay.set_block(target, flowing_state);

    // Emulate `BlockDynamicLiquid.onBlockAdded` -> `checkForMixing` before scheduling update.
    if kind == LiquidKind::Lava {
        if let Some(mixed) = check_for_mixing_state(target, |p| overlay.get_block(p)) {
            overlay.set_block(target, mixed);
            plan.block_changes.push(BlockSetOp {
                pos: target,
                state: mixed,
                notify_neighbors: true,
            });
            plan.notify_positions.push(target);
            plan.effects.push(FluidEffect::MixFizz(target));
            return;
        }
    }

    plan.block_changes.push(BlockSetOp {
        pos: target,
        state: flowing_state,
        notify_neighbors: true,
    });
    plan.scheduled_ticks.push(ScheduledTick {
        pos: target,
        block_id: kind.flowing_id(),
        delay_ticks: kind.tick_rate(env),
    });
    plan.notify_positions.push(target);

    // Emulate `notifyNeighborsOfStateChange(target)`: if newly placed water touches adjacent lava
    // (on any neighbor whose non-DOWN face touches `target`, i.e., N/S/E/W/DOWN of `target`),
    // immediately mix that lava into Obsidian (source) or Cobblestone (flowing level <= 4).
    if kind == LiquidKind::Water {
        for dir in [
            CardinalDir::Down,
            CardinalDir::North,
            CardinalDir::South,
            CardinalDir::West,
            CardinalDir::East,
        ] {
            let neighbor = target.offset_cardinal(dir);
            if let Some(mixed) = check_for_mixing_state(neighbor, |p| overlay.get_block(p)) {
                overlay.set_block(neighbor, mixed);
                plan.block_changes.push(BlockSetOp {
                    pos: neighbor,
                    state: mixed,
                    notify_neighbors: true,
                });
                plan.notify_positions.push(neighbor);
                plan.effects.push(FluidEffect::MixFizz(neighbor));
            }
        }
    }
}

/// Exact vanilla `BlockStaticLiquid.onNeighborBlockChange`:
/// mixes lava if touching water, otherwise wakes static water/lava back into dynamic liquid.
pub fn on_static_liquid_neighbor_change(
    world: &impl TickWorldView,
    pos: BlockCoord,
    env: WorldEnv,
) -> FluidTickPlan {
    let mut plan = FluidTickPlan::default();
    let state = world.get_block(pos);
    let id = block_id(state);
    let kind = match id {
        ids::WATER => LiquidKind::Water,
        ids::LAVA => LiquidKind::Lava,
        _ => return plan,
    };

    if let Some(mixed) = check_for_mixing(world, pos) {
        plan.block_changes.push(BlockSetOp {
            pos,
            state: mixed,
            notify_neighbors: true,
        });
        plan.notify_positions.push(pos);
        plan.effects.push(FluidEffect::MixFizz(pos));
        return plan;
    }

    let flowing = make_state(kind.flowing_id(), block_meta(state));
    plan.block_changes.push(BlockSetOp {
        pos,
        state: flowing,
        notify_neighbors: false,
    });
    plan.scheduled_ticks.push(ScheduledTick {
        pos,
        block_id: kind.flowing_id(),
        delay_ticks: kind.tick_rate(env),
    });
    plan
}

/// Lightweight deterministic tick-queue driver for stepping multi-tick fluid simulations.
#[derive(Debug, Default)]
pub struct FluidScheduler {
    pub current_tick: u64,
    queue: BTreeMap<u64, Vec<BlockCoord>>,
}

impl FluidScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Schedules a liquid tick at `current_tick + delay_ticks`, deduplicating across all pending
    /// ticks to match vanilla `WorldServer.pendingTickListEntriesHashSet`.
    pub fn schedule(&mut self, pos: BlockCoord, delay_ticks: u32) {
        if self.queue.values().any(|bucket| bucket.contains(&pos)) {
            return;
        }
        let target_tick = self.current_tick + delay_ticks as u64;
        self.queue.entry(target_tick).or_default().push(pos);
    }

    /// Places a liquid block (converting to its flowing variant) and schedules its initial tick.
    pub fn place_liquid(
        &mut self,
        world: &mut impl TickWorld,
        pos: BlockCoord,
        kind: LiquidKind,
        level: u8,
        env: WorldEnv,
    ) {
        let state = make_state(kind.flowing_id(), level);
        world.set_block(pos, state);
        if let Some(mixed) = check_for_mixing(world, pos) {
            world.set_block(pos, mixed);
            self.wake_adjacent_static_liquids(world, pos, env);
            return;
        }
        self.schedule(pos, kind.tick_rate(env));
        self.wake_adjacent_static_liquids(world, pos, env);
    }

    /// Sets a block at `pos` and notifies adjacent liquids (exact `World.setBlockState(..., 3)`
    /// neighbor notification for static/dynamic liquids — e.g. removing a water source to drain it).
    pub fn set_block_and_notify(
        &mut self,
        world: &mut impl TickWorld,
        pos: BlockCoord,
        state: u16,
        env: WorldEnv,
    ) {
        world.set_block(pos, state);
        self.wake_adjacent_static_liquids(world, pos, env);
    }

    fn wake_adjacent_static_liquids(
        &mut self,
        world: &mut impl TickWorld,
        center: BlockCoord,
        env: WorldEnv,
    ) {
        let mut notify_queue = VecDeque::new();
        notify_queue.push_back(center);
        while let Some(origin) = notify_queue.pop_front() {
            for dir in CardinalDir::ALL {
                let n = origin.offset_cardinal(dir);
                let nid = block_id(world.get_block(n));
                if nid == ids::WATER || nid == ids::LAVA {
                    let wake_plan = on_static_liquid_neighbor_change(world, n, env);
                    wake_plan.apply(world);
                    for st in wake_plan.scheduled_ticks {
                        self.schedule(st.pos, st.delay_ticks);
                    }
                    for np in wake_plan.notify_positions {
                        notify_queue.push_back(np);
                    }
                } else if nid == ids::FLOWING_LAVA {
                    // `BlockDynamicLiquid` inherits `BlockLiquid.onNeighborBlockChange` ->
                    // `checkForMixing` runs immediately when water appears next to flowing lava!
                    if let Some(mixed) = check_for_mixing(world, n) {
                        world.set_block(n, mixed);
                        notify_queue.push_back(n);
                    }
                }
            }
        }
    }

    /// Advances the simulation by `ticks` game ticks, returning all emitted [`FluidEffect`]s.
    pub fn advance(
        &mut self,
        world: &mut impl TickWorld,
        ticks: u64,
        env: WorldEnv,
        rng: &mut JavaRng,
    ) -> Vec<FluidEffect> {
        let mut all_effects = Vec::new();
        for _ in 0..ticks {
            self.current_tick += 1;
            let Some(positions) = self.queue.remove(&self.current_tick) else {
                continue;
            };
            for pos in positions {
                let id = block_id(world.get_block(pos));
                if id != ids::FLOWING_WATER && id != ids::FLOWING_LAVA {
                    continue;
                }
                let plan = step_dynamic_liquid(world, pos, env, rng);
                plan.apply(world);
                all_effects.extend(plan.effects);
                for st in plan.scheduled_ticks {
                    self.schedule(st.pos, st.delay_ticks);
                }
                for notify_pos in plan.notify_positions {
                    self.wake_adjacent_static_liquids(world, notify_pos, env);
                }
            }
        }
        all_effects
    }
}

// ============================================================================
// 2. Exact Fire Spread & Flammability (BlockFire.java)
// ============================================================================

/// Exact vanilla 1.8.9 `BlockFire.init()` encouragement (spread chance) table.
///
/// Higher values make air adjacent to the block more likely to ignite.
#[inline]
pub const fn fire_encouragement(id: u16) -> i32 {
    match id {
        // Planks, wooden slabs, wooden fences, fence gates, wooden stairs (oak/spruce/birch/jungle)
        ids::PLANKS
        | ids::DOUBLE_WOODEN_SLAB
        | ids::WOODEN_SLAB
        | ids::OAK_FENCE_GATE
        | ids::SPRUCE_FENCE_GATE
        | ids::BIRCH_FENCE_GATE
        | ids::JUNGLE_FENCE_GATE
        | ids::DARK_OAK_FENCE_GATE
        | ids::ACACIA_FENCE_GATE
        | ids::OAK_FENCE
        | ids::SPRUCE_FENCE
        | ids::BIRCH_FENCE
        | ids::JUNGLE_FENCE
        | ids::DARK_OAK_FENCE
        | ids::ACACIA_FENCE
        | ids::OAK_STAIRS
        | ids::SPRUCE_STAIRS
        | ids::BIRCH_STAIRS
        | ids::JUNGLE_STAIRS => 5,
        // Logs & coal block
        ids::LOG | ids::LOG2 | ids::COAL_BLOCK => 5,
        // TNT & vines
        ids::TNT | ids::VINE => 15,
        // Leaves, wool, bookshelf
        ids::LEAVES | ids::LEAVES2 | ids::WOOL | ids::BOOKSHELF => 30,
        // Tall grass, double plants, flowers, dead bush, hay block, carpet
        ids::TALLGRASS
        | ids::DOUBLE_PLANT
        | ids::YELLOW_FLOWER
        | ids::RED_FLOWER
        | ids::DEADBUSH
        | ids::HAY_BLOCK
        | ids::CARPET => 60,
        _ => 0,
    }
}

/// Exact vanilla 1.8.9 `BlockFire.init()` flammability (burn/destruction chance) table.
///
/// Higher values make the block burn away faster when adjacent to fire.
#[cfg(test)]
#[inline]
const fn fire_flammability(id: u16) -> i32 {
    match id {
        // Logs & coal block
        ids::LOG | ids::LOG2 | ids::COAL_BLOCK => 5,
        // Planks, wooden slabs, fences, fence gates, wooden stairs, bookshelf, hay block, carpet
        ids::PLANKS
        | ids::DOUBLE_WOODEN_SLAB
        | ids::WOODEN_SLAB
        | ids::OAK_FENCE_GATE
        | ids::SPRUCE_FENCE_GATE
        | ids::BIRCH_FENCE_GATE
        | ids::JUNGLE_FENCE_GATE
        | ids::DARK_OAK_FENCE_GATE
        | ids::ACACIA_FENCE_GATE
        | ids::OAK_FENCE
        | ids::SPRUCE_FENCE
        | ids::BIRCH_FENCE
        | ids::JUNGLE_FENCE
        | ids::DARK_OAK_FENCE
        | ids::ACACIA_FENCE
        | ids::OAK_STAIRS
        | ids::SPRUCE_STAIRS
        | ids::BIRCH_STAIRS
        | ids::JUNGLE_STAIRS
        | ids::BOOKSHELF
        | ids::HAY_BLOCK
        | ids::CARPET => 20,
        // Leaves & wool
        ids::LEAVES | ids::LEAVES2 | ids::WOOL => 60,
        // TNT, tall grass, double plants, flowers, dead bush, vines
        ids::TNT
        | ids::TALLGRASS
        | ids::DOUBLE_PLANT
        | ids::YELLOW_FLOWER
        | ids::RED_FLOWER
        | ids::DEADBUSH
        | ids::VINE => 100,
        _ => 0,
    }
}

/// Returns true if the block at `pos` can catch fire (`fire_encouragement > 0`).
#[inline]
pub fn can_catch_fire(world: &impl TickWorldView, pos: BlockCoord) -> bool {
    fire_encouragement(block_id(world.get_block(pos))) > 0
}

/// Returns true if any of the 6 cardinal neighbors of `pos` can catch fire.
#[cfg(test)]
fn can_neighbor_catch_fire(world: &impl TickWorldView, pos: BlockCoord) -> bool {
    CardinalDir::ALL
        .iter()
        .any(|&dir| can_catch_fire(world, pos.offset_cardinal(dir)))
}

/// Returns true if fire can legally exist at `pos` (`BlockFire.canPlaceBlockAt`).
#[cfg(test)]
#[inline]
fn can_place_fire_at(world: &impl TickWorldView, pos: BlockCoord) -> bool {
    has_solid_top_surface(world.get_block(pos.down())) || can_neighbor_catch_fire(world, pos)
}

/// Returns true if rain at `pos` or its 4 horizontal neighbors extinguishes fire (`BlockFire.canDie`).
#[cfg(test)]
#[inline]
fn can_fire_die_in_rain(world: &impl TickWorldView, pos: BlockCoord) -> bool {
    world.is_raining_at(pos)
        || world.is_raining_at(pos.west())
        || world.is_raining_at(pos.east())
        || world.is_raining_at(pos.north())
        || world.is_raining_at(pos.south())
}

/// Returns the maximum fire encouragement of the 6 cardinal neighbors of air block `pos`
/// (`BlockFire.getNeighborEncouragement`).
#[cfg(test)]
fn get_neighbor_encouragement(world: &impl TickWorldView, pos: BlockCoord) -> i32 {
    if block_id(world.get_block(pos)) != ids::AIR {
        return 0;
    }
    let mut best = 0;
    for dir in CardinalDir::ALL {
        let enc = fire_encouragement(block_id(world.get_block(pos.offset_cardinal(dir))));
        if enc > best {
            best = enc;
        }
    }
    best
}

/// Structured result of one [`tick_fire_block`] invocation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FireTickOutcome {
    /// True if the fire block at `pos` was extinguished during this tick.
    pub extinguished: bool,
    /// Scheduled re-tick delay (`30 + rng.next_int(10)`) if fire remained alive to tick again.
    pub reschedule_delay: Option<u32>,
    /// Adjacent flammable blocks burned away or turned into fire.
    pub burned_positions: Vec<BlockCoord>,
    /// Air blocks newly ignited by fire spread.
    pub spread_positions: Vec<BlockCoord>,
    /// TNT blocks ignited by fire (`BlockTNT.onBlockDestroyedByPlayer` with `EXPLODE = true`).
    pub ignited_tnt: Vec<BlockCoord>,
}

/// Executes one exact vanilla 1.8.9 `BlockFire.updateTick` at `pos`.
///
/// Covers:
/// - `doFireTick` gamerule check.
/// - Support check (`canPlaceBlockAt`).
/// - Infinite burn on Netherrack (`87`) or End Bedrock (`7` in `DimensionKind::End`).
/// - Rain extinguishing (`canDie`).
/// - Age `0..=15` progression (`age + rand.nextInt(3) / 2`) & rescheduling (`30 + rand.nextInt(10)`).
/// - Neighbor destruction (`catchOnFire`, base chances `300` horizontal / `250` vertical, `-50` in high humidity).
/// - Neighbor ignition across `[-1..=1, -1..=4, -1..=1]` with exact difficulty & height scaling.
#[cfg(test)]
fn tick_fire_block(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    env: WorldEnv,
    rng: &mut JavaRng,
) -> FireTickOutcome {
    let mut outcome = FireTickOutcome::default();
    if !env.do_fire_tick {
        return outcome;
    }

    let state = world.get_block(pos);
    if block_id(state) != ids::FIRE {
        return outcome;
    }

    if !can_place_fire_at(world, pos) {
        world.set_block(pos, 0);
        outcome.extinguished = true;
        return outcome;
    }

    let below_id = block_id(world.get_block(pos.down()));
    let infinite_burn =
        below_id == ids::NETHERRACK || (env.dimension == DimensionKind::End && below_id == ids::BEDROCK);

    if !infinite_burn && env.is_raining && can_fire_die_in_rain(world, pos) {
        world.set_block(pos, 0);
        outcome.extinguished = true;
        return outcome;
    }

    let age = block_meta(state) as i32;
    if age < 15 {
        let next_age = age + rng.next_int(3) / 2;
        world.set_block(pos, make_state(ids::FIRE, next_age as u8));
    }

    outcome.reschedule_delay = Some((30 + rng.next_int(10)) as u32);

    if !infinite_burn {
        if !can_neighbor_catch_fire(world, pos) {
            if !has_solid_top_surface(world.get_block(pos.down())) || age > 3 {
                world.set_block(pos, 0);
                outcome.extinguished = true;
            }
            return outcome;
        }

        if !can_catch_fire(world, pos.down()) && age == 15 && rng.next_int(4) == 0 {
            world.set_block(pos, 0);
            outcome.extinguished = true;
            return outcome;
        }
    }

    let high_humidity = world.is_high_humidity(pos);
    let humidity_adj = if high_humidity { -50 } else { 0 };

    // Exact vanilla 1.8.9 `catchOnFire` order (`BlockFire.java:188-193`)
    catch_on_fire(world, pos.east(), 300 + humidity_adj, rng, age, &mut outcome);
    catch_on_fire(world, pos.west(), 300 + humidity_adj, rng, age, &mut outcome);
    catch_on_fire(world, pos.down(), 250 + humidity_adj, rng, age, &mut outcome);
    catch_on_fire(world, pos.up(), 250 + humidity_adj, rng, age, &mut outcome);
    catch_on_fire(world, pos.north(), 300 + humidity_adj, rng, age, &mut outcome);
    catch_on_fire(world, pos.south(), 300 + humidity_adj, rng, age, &mut outcome);

    // Exact vanilla 1.8.9 neighbor ignition volume `x in -1..=1, z in -1..=1, y in -1..=4`
    for dx in -1..=1 {
        for dz in -1..=1 {
            for dy in -1..=4 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let mut bound = 100;
                if dy > 1 {
                    bound += (dy - 1) * 100;
                }
                let target = pos.add(dx, dy, dz);
                let enc = get_neighbor_encouragement(world, target);
                if enc > 0 {
                    let mut chance = (enc + 40 + (env.difficulty as i32) * 7) / (age + 30);
                    if high_humidity {
                        chance /= 2;
                    }
                    if chance > 0
                        && rng.next_int(bound) <= chance
                        && (!env.is_raining || !can_fire_die_in_rain(world, target))
                    {
                        let new_age = (age + rng.next_int(5) / 4).min(15) as u8;
                        world.set_block(target, make_state(ids::FIRE, new_age));
                        outcome.spread_positions.push(target);
                    }
                }
            }
        }
    }

    outcome
}

#[cfg(test)]
fn catch_on_fire(
    world: &mut impl TickWorld,
    target: BlockCoord,
    chance_bound: i32,
    rng: &mut JavaRng,
    fire_age: i32,
    outcome: &mut FireTickOutcome,
) {
    let prev = world.get_block(target);
    let flam = fire_flammability(block_id(prev));
    if rng.next_int(chance_bound) < flam {
        if rng.next_int(fire_age + 10) < 5 && !world.is_raining_at(target) {
            let new_age = (fire_age + rng.next_int(5) / 4).min(15) as u8;
            world.set_block(target, make_state(ids::FIRE, new_age));
        } else {
            world.set_block(target, 0);
        }
        outcome.burned_positions.push(target);
        if block_id(prev) == ids::TNT {
            outcome.ignited_tnt.push(target);
        }
    }
}

// ============================================================================
// 3. Exact Random Tick Mechanics (`tick_random_block`)
// ============================================================================

/// Outcome of a single random block tick (`tick_random_block`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RandomTickOutcome {
    /// Block did not change state during this random tick.
    NoChange,
    /// Grass or Mycelium died to Dirt (`3`).
    GrassDied { pos: BlockCoord },
    /// Grass or Mycelium spread onto one or more nearby Dirt blocks.
    GrassSpread { targets: Vec<BlockCoord> },
    /// Farmland hydrated (`moisture = 7`) or dried (`moisture -= 1` / reverted to Dirt).
    FarmlandUpdated { pos: BlockCoord, new_state: u16 },
    /// Crop, stem, sugar cane, cactus, or nether wart grew.
    PlantGrew { pos: BlockCoord, new_state: u16 },
    /// Crop, reed, cactus, sapling, or nether wart popped off due to invalid support/light.
    PlantDropped { pos: BlockCoord, prev_state: u16 },
    /// Leaf block verified a nearby log (`<= 4`) and cleared its `CHECK_DECAY` bit (`0x8`).
    LeafPreserved { pos: BlockCoord, new_state: u16 },
    /// Leaf block decayed to Air (`0`) because no log was reachable within distance `4`.
    LeafDecayed { pos: BlockCoord, prev_state: u16 },
    /// Ice block melted to Water (`9`) in Overworld/End or evaporated to Air (`0`) in Nether.
    IceMelted { pos: BlockCoord, new_state: u16 },
    /// Sapling advanced from stage `0` to stage `1`.
    SaplingStaged { pos: BlockCoord, new_state: u16 },
    /// Sapling at stage `1` succeeded its growth roll and is ready for tree generation.
    SaplingReadyToGrow { pos: BlockCoord, wood_type: u8 },
    /// Static lava ignited one or more air blocks above/near flammable material.
    LavaIgnited { positions: Vec<BlockCoord> },
}

/// Exact vanilla 1.8.9 `BlockCrops.getGrowthChance(Block, World, BlockPos)`.
///
/// Returns a value in `1.0..=10.0` (halved by row/diagonal crowding penalty when the same
/// crop ID occupies both axes or any diagonal neighbor).
#[cfg(test)]
fn crop_growth_chance(world: &impl TickWorldView, crop_id: u16, pos: BlockCoord) -> f32 {
    let mut chance = 1.0_f32;
    let below = pos.down();

    for dx in -1..=1 {
        for dz in -1..=1 {
            let soil = world.get_block(below.add(dx, 0, dz));
            let mut bonus = 0.0_f32;
            if block_id(soil) == ids::FARMLAND {
                bonus = 1.0;
                if (block_meta(soil) & 7) > 0 {
                    bonus = 3.0;
                }
            }
            if dx != 0 || dz != 0 {
                bonus /= 4.0;
            }
            chance += bonus;
        }
    }

    let north = pos.north();
    let south = pos.south();
    let west = pos.west();
    let east = pos.east();

    let same_ew =
        block_id(world.get_block(west)) == crop_id || block_id(world.get_block(east)) == crop_id;
    let same_ns =
        block_id(world.get_block(north)) == crop_id || block_id(world.get_block(south)) == crop_id;

    if same_ew && same_ns {
        chance /= 2.0;
    } else {
        let same_diag = block_id(world.get_block(west.north())) == crop_id
            || block_id(world.get_block(east.north())) == crop_id
            || block_id(world.get_block(east.south())) == crop_id
            || block_id(world.get_block(west.south())) == crop_id;
        if same_diag {
            chance /= 2.0;
        }
    }

    chance
}

/// Returns true if a vanilla farmland block at `pos` has water within `dx in -4..=4, dy in 0..=1, dz in -4..=4`.
#[cfg(test)]
fn farmland_has_water(world: &impl TickWorldView, pos: BlockCoord) -> bool {
    for dy in 0..=1 {
        for dz in -4..=4 {
            for dx in -4..=4 {
                let id = block_id(world.get_block(pos.add(dx, dy, dz)));
                if id == ids::FLOWING_WATER || id == ids::WATER {
                    return true;
                }
            }
        }
    }
    false
}

/// Returns true if the block above farmland at `pos` is a crop or stem (`BlockCrops | BlockStem`).
#[cfg(test)]
#[inline]
fn farmland_has_crops(world: &impl TickWorldView, pos: BlockCoord) -> bool {
    matches!(
        block_id(world.get_block(pos.up())),
        ids::WHEAT | ids::CARROTS | ids::POTATOES | ids::PUMPKIN_STEM | ids::MELON_STEM
    )
}

/// Computes the shortest 6-connected distance (`<= 4`) from a leaf at `pos` through leaves
/// (`18`/`161`) to any log (`17`/`162`) inside the vanilla `[-4..=4]^3` neighborhood.
///
/// Matches `BlockLeaves.updateTick` (`BlockLeaves.java:91-144`) 1-to-1.
#[cfg(test)]
fn leaf_distance_to_log(world: &impl TickWorldView, pos: BlockCoord) -> Option<u8> {
    let mut visited = [false; 9 * 9 * 9];
    let mut queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::new();

    let idx = |dx: i32, dy: i32, dz: i32| -> usize {
        ((dx + 4) * 81 + (dy + 4) * 9 + (dz + 4)) as usize
    };

    let start_id = block_id(world.get_block(pos));
    if start_id == ids::LOG || start_id == ids::LOG2 {
        return Some(0);
    }
    if start_id != ids::LEAVES && start_id != ids::LEAVES2 {
        return None;
    }

    visited[idx(0, 0, 0)] = true;
    queue.push_back((0, 0, 0, 0));

    while let Some((dx, dy, dz, dist)) = queue.pop_front() {
        if dist >= 4 {
            continue;
        }
        for (ox, oy, oz) in [
            (-1, 0, 0),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ] {
            let nx = dx + ox;
            let ny = dy + oy;
            let nz = dz + oz;
            if nx.abs() > 4 || ny.abs() > 4 || nz.abs() > 4 {
                continue;
            }
            let slot = idx(nx, ny, nz);
            if visited[slot] {
                continue;
            }
            visited[slot] = true;

            let nid = block_id(world.get_block(pos.add(nx, ny, nz)));
            if nid == ids::LOG || nid == ids::LOG2 {
                return Some(dist + 1);
            }
            if nid == ids::LEAVES || nid == ids::LEAVES2 {
                queue.push_back((nx, ny, nz, dist + 1));
            }
        }
    }

    None
}

/// Sets the `CHECK_DECAY` bit (`0x8`) on all leaves within `[-radius..=radius]^3` around `center`.
///
/// Use `radius = 4` when breaking a log (`BlockLog.breakBlock`) and `radius = 1` when breaking a leaf
/// (`BlockLeaves.breakBlock`).
#[cfg(test)]
fn mark_leaves_check_decay(world: &mut impl TickWorld, center: BlockCoord, radius: i32) {
    let check_r = radius + 1;
    if !world.is_area_loaded(
        center.add(-check_r, -check_r, -check_r),
        center.add(check_r, check_r, check_r),
    ) {
        return;
    }
    for dx in -radius..=radius {
        for dy in -radius..=radius {
            for dz in -radius..=radius {
                let block_pos = center.add(dx, dy, dz);
                let block_state = world.get_block(block_pos);
                let id = block_id(block_state);
                if (id == ids::LEAVES || id == ids::LEAVES2) && (block_meta(block_state) & 0x8) == 0 {
                    world.set_block(block_pos, make_state(id, block_meta(block_state) | 0x8));
                }
            }
        }
    }
}

/// Checks whether a reed (sugar cane) block at `pos` has valid support (`BlockReed.canPlaceBlockAt`).
#[cfg(test)]
fn can_reed_stay(world: &impl TickWorldView, pos: BlockCoord) -> bool {
    let below_id = block_id(world.get_block(pos.down()));
    if below_id == ids::REEDS {
        return true;
    }
    if below_id != ids::GRASS && below_id != ids::DIRT && below_id != ids::SAND {
        return false;
    }
    HorizontalDir::ALL.iter().any(|&dir| {
        let adj_id = block_id(world.get_block(pos.offset_horizontal(dir).down()));
        adj_id == ids::FLOWING_WATER || adj_id == ids::WATER
    })
}

/// Checks whether a cactus block at `pos` can stay (`BlockCactus.canBlockStay`).
#[cfg(test)]
fn can_cactus_stay(world: &impl TickWorldView, pos: BlockCoord) -> bool {
    for dir in HorizontalDir::ALL {
        if material_is_solid(world.get_block(pos.offset_horizontal(dir))) {
            return false;
        }
    }
    let below_id = block_id(world.get_block(pos.down()));
    below_id == ids::CACTUS || below_id == ids::SAND
}

/// Executes one exact vanilla 1.8.9 random block tick at `pos`.
///
/// Dispatches:
/// - **Grass (`2`) & Mycelium (`110`)**: death to Dirt (`3`) and 4-attempt spread to nearby Dirt.
/// - **Farmland (`60`)**: hydration (`meta = 7`) or dry decay (`meta -= 1` -> Dirt).
/// - **Crops (`59` Wheat, `141` Carrots, `142` Potatoes)** & **Stems (`104`, `105`)**:
///   `crop_growth_chance` growth (`meta 0..=7`) and support/light drop check.
/// - **Sugar Cane (`83`)** & **Cactus (`81`)**: age `0..=15` growth up to height `3`.
/// - **Nether Wart (`115`)**: `1/10` growth (`meta 0..=3`) on Soul Sand (`88`).
/// - **Leaves (`18`/`161`)**: player-placed bit `0x4` exempt, `CHECK_DECAY` bit `0x8`, BFS distance `<= 4` to any Log (`17`/`162`).
/// - **Ice (`79`)**: melts to Water (`9`) when `block_light > 11 - opacity` (`> 8`), or Air (`0`) in Nether.
/// - **Sapling (`6`)**: light `>= 9` and `1/7` chance to advance stage `0 -> 1` or trigger tree growth.
/// - **Static Lava (`11`)**: `doFireTick` nearby flammable ignition (`BlockStaticLiquid.updateTick`).
#[cfg(test)]
fn tick_random_block(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    env: WorldEnv,
    rng: &mut JavaRng,
) -> RandomTickOutcome {
    let state = world.get_block(pos);
    let id = block_id(state);
    let meta = block_meta(state);

    match id {
        ids::GRASS | ids::MYCELIUM => tick_grass_or_mycelium(world, pos, id, rng),
        ids::FARMLAND => tick_farmland(world, pos, meta),
        ids::WHEAT | ids::CARROTS | ids::POTATOES => tick_crop(world, pos, id, meta, rng),
        ids::PUMPKIN_STEM | ids::MELON_STEM => tick_stem(world, pos, id, meta, rng),
        ids::REEDS => tick_reed(world, pos, meta),
        ids::CACTUS => tick_cactus(world, pos, meta),
        ids::NETHER_WART => tick_nether_wart(world, pos, meta, rng),
        ids::LEAVES | ids::LEAVES2 => tick_leaves(world, pos, id, meta),
        ids::ICE => tick_ice(world, pos, state, env),
        ids::SAPLING => tick_sapling(world, pos, meta, rng),
        ids::LAVA => tick_static_lava(world, pos, env, rng),
        _ => RandomTickOutcome::NoChange,
    }
}

#[cfg(test)]
fn tick_grass_or_mycelium(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    self_id: u16,
    rng: &mut JavaRng,
) -> RandomTickOutcome {
    let above = pos.up();
    if world.get_light(above) < 4 && block_light_opacity(world.get_block(above)) > 2 {
        world.set_block(pos, make_state(ids::DIRT, 0));
        return RandomTickOutcome::GrassDied { pos };
    }

    if world.get_light(above) >= 9 {
        let mut spread_targets = Vec::new();
        for _ in 0..4 {
            let dx = rng.next_int(3) - 1;
            let dy = rng.next_int(5) - 3;
            let dz = rng.next_int(3) - 1;
            let target = pos.add(dx, dy, dz);
            let target_state = world.get_block(target);
            let target_above = world.get_block(target.up());
            // Only regular dirt (`id == 3 && meta == 0`), never coarse dirt (`meta == 1`) or podzol (`meta == 2`).
            if target_state == make_state(ids::DIRT, 0)
                && world.get_light(target.up()) >= 4
                && block_light_opacity(target_above) <= 2
            {
                world.set_block(target, make_state(self_id, 0));
                spread_targets.push(target);
            }
        }
        if !spread_targets.is_empty() {
            return RandomTickOutcome::GrassSpread {
                targets: spread_targets,
            };
        }
    }

    RandomTickOutcome::NoChange
}

#[cfg(test)]
fn tick_farmland(world: &mut impl TickWorld, pos: BlockCoord, meta: u8) -> RandomTickOutcome {
    let moisture = meta & 7;
    if !farmland_has_water(world, pos) && !world.is_raining_at(pos.up()) {
        if moisture > 0 {
            let next = make_state(ids::FARMLAND, moisture - 1);
            world.set_block(pos, next);
            return RandomTickOutcome::FarmlandUpdated {
                pos,
                new_state: next,
            };
        } else if !farmland_has_crops(world, pos) {
            let dirt = make_state(ids::DIRT, 0);
            world.set_block(pos, dirt);
            return RandomTickOutcome::FarmlandUpdated {
                pos,
                new_state: dirt,
            };
        }
    } else if moisture < 7 {
        let wet = make_state(ids::FARMLAND, 7);
        world.set_block(pos, wet);
        return RandomTickOutcome::FarmlandUpdated {
            pos,
            new_state: wet,
        };
    }

    RandomTickOutcome::NoChange
}

#[cfg(test)]
fn tick_crop(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    crop_id: u16,
    age: u8,
    rng: &mut JavaRng,
) -> RandomTickOutcome {
    let can_stay = (world.get_light(pos) >= 8 || world.can_see_sky(pos))
        && block_id(world.get_block(pos.down())) == ids::FARMLAND;
    if !can_stay {
        let prev = make_state(crop_id, age);
        world.set_block(pos, 0);
        return RandomTickOutcome::PlantDropped {
            pos,
            prev_state: prev,
        };
    }

    if world.get_light(pos.up()) >= 9 && age < 7 {
        let chance = crop_growth_chance(world, crop_id, pos);
        let bound = (25.0_f32 / chance) as i32 + 1;
        if rng.next_int(bound) == 0 {
            let next = make_state(crop_id, age + 1);
            world.set_block(pos, next);
            return RandomTickOutcome::PlantGrew {
                pos,
                new_state: next,
            };
        }
    }

    RandomTickOutcome::NoChange
}

#[cfg(test)]
fn tick_stem(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    stem_id: u16,
    age: u8,
    rng: &mut JavaRng,
) -> RandomTickOutcome {
    if block_id(world.get_block(pos.down())) != ids::FARMLAND {
        let prev = make_state(stem_id, age);
        world.set_block(pos, 0);
        return RandomTickOutcome::PlantDropped {
            pos,
            prev_state: prev,
        };
    }

    if world.get_light(pos.up()) >= 9 {
        let chance = crop_growth_chance(world, stem_id, pos);
        let bound = (25.0_f32 / chance) as i32 + 1;
        if rng.next_int(bound) == 0 {
            if age < 7 {
                let next = make_state(stem_id, age + 1);
                world.set_block(pos, next);
                return RandomTickOutcome::PlantGrew {
                    pos,
                    new_state: next,
                };
            } else {
                let fruit_id = if stem_id == ids::PUMPKIN_STEM {
                    ids::PUMPKIN
                } else {
                    ids::MELON_BLOCK
                };
                for dir in HorizontalDir::ALL {
                    if block_id(world.get_block(pos.offset_horizontal(dir))) == fruit_id {
                        return RandomTickOutcome::NoChange;
                    }
                }
                let dir = HorizontalDir::ALL[rng.next_int(4) as usize];
                let fruit_pos = pos.offset_horizontal(dir);
                let under = block_id(world.get_block(fruit_pos.down()));
                if block_id(world.get_block(fruit_pos)) == ids::AIR
                    && (under == ids::FARMLAND || under == ids::DIRT || under == ids::GRASS)
                {
                    let fruit = make_state(fruit_id, 0);
                    world.set_block(fruit_pos, fruit);
                    return RandomTickOutcome::PlantGrew {
                        pos: fruit_pos,
                        new_state: fruit,
                    };
                }
            }
        }
    }

    RandomTickOutcome::NoChange
}

#[cfg(test)]
fn tick_reed(world: &mut impl TickWorld, pos: BlockCoord, age: u8) -> RandomTickOutcome {
    if block_id(world.get_block(pos.down())) != ids::REEDS && !can_reed_stay(world, pos) {
        let prev = make_state(ids::REEDS, age);
        world.set_block(pos, 0);
        return RandomTickOutcome::PlantDropped {
            pos,
            prev_state: prev,
        };
    }

    if block_id(world.get_block(pos.up())) == ids::AIR {
        let mut height = 1;
        while block_id(world.get_block(pos.add(0, -height, 0))) == ids::REEDS {
            height += 1;
        }
        if height < 3 {
            if age == 15 {
                let fresh = make_state(ids::REEDS, 0);
                world.set_block(pos.up(), fresh);
                world.set_block(pos, fresh);
                return RandomTickOutcome::PlantGrew {
                    pos: pos.up(),
                    new_state: fresh,
                };
            } else {
                let next = make_state(ids::REEDS, age + 1);
                world.set_block(pos, next);
                return RandomTickOutcome::PlantGrew {
                    pos,
                    new_state: next,
                };
            }
        }
    }

    RandomTickOutcome::NoChange
}

#[cfg(test)]
fn tick_cactus(world: &mut impl TickWorld, pos: BlockCoord, age: u8) -> RandomTickOutcome {
    let up = pos.up();
    if block_id(world.get_block(up)) == ids::AIR {
        let mut height = 1;
        while block_id(world.get_block(pos.add(0, -height, 0))) == ids::CACTUS {
            height += 1;
        }
        if height < 3 {
            if age == 15 {
                let fresh = make_state(ids::CACTUS, 0);
                world.set_block(up, fresh);
                world.set_block(pos, fresh);
                if !can_cactus_stay(world, up) {
                    world.set_block(up, 0);
                    return RandomTickOutcome::PlantDropped {
                        pos: up,
                        prev_state: fresh,
                    };
                }
                return RandomTickOutcome::PlantGrew {
                    pos: up,
                    new_state: fresh,
                };
            } else {
                let next = make_state(ids::CACTUS, age + 1);
                world.set_block(pos, next);
                return RandomTickOutcome::PlantGrew {
                    pos,
                    new_state: next,
                };
            }
        }
    }

    RandomTickOutcome::NoChange
}

#[cfg(test)]
fn tick_nether_wart(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    age: u8,
    rng: &mut JavaRng,
) -> RandomTickOutcome {
    let mut cur_age = age;
    let mut grew = false;
    if cur_age < 3 && rng.next_int(10) == 0 {
        cur_age += 1;
        world.set_block(pos, make_state(ids::NETHER_WART, cur_age));
        grew = true;
    }

    // `super.updateTick` checks support (`BlockNetherWart.java:46`)
    if block_id(world.get_block(pos.down())) != ids::SOUL_SAND {
        let prev = make_state(ids::NETHER_WART, cur_age);
        world.set_block(pos, 0);
        return RandomTickOutcome::PlantDropped {
            pos,
            prev_state: prev,
        };
    }

    if grew {
        RandomTickOutcome::PlantGrew {
            pos,
            new_state: make_state(ids::NETHER_WART, cur_age),
        }
    } else {
        RandomTickOutcome::NoChange
    }
}

#[cfg(test)]
fn tick_leaves(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    leaf_id: u16,
    meta: u8,
) -> RandomTickOutcome {
    // Bit 0x4 = player-placed (DECAYABLE == false), Bit 0x8 = CHECK_DECAY.
    let decayable = (meta & 0x4) == 0;
    let check_decay = (meta & 0x8) != 0;
    if !decayable || !check_decay {
        return RandomTickOutcome::NoChange;
    }

    if !world.is_area_loaded(pos.add(-5, -5, -5), pos.add(5, 5, 5)) {
        return RandomTickOutcome::NoChange;
    }

    if leaf_distance_to_log(world, pos).is_some() {
        let cleared = make_state(leaf_id, meta & !0x8);
        world.set_block(pos, cleared);
        RandomTickOutcome::LeafPreserved {
            pos,
            new_state: cleared,
        }
    } else {
        let prev = make_state(leaf_id, meta);
        world.set_block(pos, 0);
        RandomTickOutcome::LeafDecayed {
            pos,
            prev_state: prev,
        }
    }
}

#[cfg(test)]
fn tick_ice(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    state: u16,
    env: WorldEnv,
) -> RandomTickOutcome {
    // Exact `BlockIce.updateTick`: `block_light > 11 - light_opacity` (`11 - 3 = 8`, so `>= 9`).
    let threshold = 11i32 - block_light_opacity(state) as i32;
    if (world.get_block_light(pos) as i32) > threshold {
        let new_state = if env.dimension.does_water_vaporize() {
            make_state(ids::AIR, 0)
        } else {
            make_state(ids::WATER, 0)
        };
        world.set_block(pos, new_state);
        return RandomTickOutcome::IceMelted { pos, new_state };
    }

    RandomTickOutcome::NoChange
}

#[cfg(test)]
fn tick_sapling(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    meta: u8,
    rng: &mut JavaRng,
) -> RandomTickOutcome {
    let below_id = block_id(world.get_block(pos.down()));
    if below_id != ids::GRASS && below_id != ids::DIRT && below_id != ids::FARMLAND {
        let prev = make_state(ids::SAPLING, meta);
        world.set_block(pos, 0);
        return RandomTickOutcome::PlantDropped {
            pos,
            prev_state: prev,
        };
    }

    if world.get_light(pos.up()) >= 9 && rng.next_int(7) == 0 {
        if (meta & 8) == 0 {
            let next = make_state(ids::SAPLING, meta | 8);
            world.set_block(pos, next);
            return RandomTickOutcome::SaplingStaged {
                pos,
                new_state: next,
            };
        } else {
            return RandomTickOutcome::SaplingReadyToGrow {
                pos,
                wood_type: meta & 7,
            };
        }
    }

    RandomTickOutcome::NoChange
}

#[cfg(test)]
fn tick_static_lava(
    world: &mut impl TickWorld,
    pos: BlockCoord,
    env: WorldEnv,
    rng: &mut JavaRng,
) -> RandomTickOutcome {
    if !env.do_fire_tick {
        return RandomTickOutcome::NoChange;
    }

    let mut ignited = Vec::new();
    let count = rng.next_int(3);
    if count > 0 {
        let mut cursor = pos;
        for _ in 0..count {
            cursor = cursor.add(rng.next_int(3) - 1, 1, rng.next_int(3) - 1);
            let cur_state = world.get_block(cursor);
            if block_id(cur_state) == ids::AIR {
                let any_flammable = CardinalDir::ALL
                    .iter()
                    .any(|&dir| material_can_burn(world.get_block(cursor.offset_cardinal(dir))));
                if any_flammable {
                    world.set_block(cursor, make_state(ids::FIRE, 0));
                    ignited.push(cursor);
                    break;
                }
            } else if material_blocks_movement(cur_state) {
                break;
            }
        }
    } else {
        for _ in 0..3 {
            let target = pos.add(rng.next_int(3) - 1, 0, rng.next_int(3) - 1);
            if block_id(world.get_block(target.up())) == ids::AIR
                && material_can_burn(world.get_block(target))
            {
                world.set_block(target.up(), make_state(ids::FIRE, 0));
                ignited.push(target.up());
            }
        }
    }

    if ignited.is_empty() {
        RandomTickOutcome::NoChange
    } else {
        RandomTickOutcome::LavaIgnited { positions: ignited }
    }
}

// ============================================================================
// Comprehensive 1-to-1 Vanilla 1.8.9 Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_stone_world(radius: i32, floor_y: i32) -> SparseTickWorld {
        let mut w = SparseTickWorld::new();
        w.fill_box(
            BlockCoord::new(-radius, floor_y, -radius),
            BlockCoord::new(radius, floor_y, radius),
            make_state(ids::STONE, 0),
        );
        w
    }

    #[test]
    fn water_spreads_exactly_7_blocks_horizontally() {
        let mut world = flat_stone_world(12, 63);
        let mut sched = FluidScheduler::new();
        let mut rng = JavaRng::new(12345);
        let env = WorldEnv::overworld();

        sched.place_liquid(&mut world, BlockCoord::new(0, 64, 0), LiquidKind::Water, 0, env);
        // 8 steps * 5 ticks = 40 ticks -> full 7-block diamond spread + static conversion
        sched.advance(&mut world, 60, env, &mut rng);

        // Source at origin is static water level 0
        assert_eq!(world.get_block(BlockCoord::new(0, 64, 0)), make_state(ids::WATER, 0));

        // Exact level 1..=7 at distance 1..=7 along all 4 axes
        for d in 1..=7 {
            for pos in [
                BlockCoord::new(d, 64, 0),
                BlockCoord::new(-d, 64, 0),
                BlockCoord::new(0, 64, d),
                BlockCoord::new(0, 64, -d),
            ] {
                assert_eq!(
                    world.get_block(pos),
                    make_state(ids::WATER, d as u8),
                    "expected static water level {d} at {pos:?}"
                );
            }
        }

        // Distance 8 must remain air
        for pos in [
            BlockCoord::new(8, 64, 0),
            BlockCoord::new(-8, 64, 0),
            BlockCoord::new(0, 64, 8),
            BlockCoord::new(0, 64, -8),
        ] {
            assert_eq!(world.get_block(pos), 0, "water must stop at 7 blocks, not reach {pos:?}");
        }
    }

    #[test]
    fn water_infinite_source_creation_from_two_adjacent_sources() {
        let mut world = flat_stone_world(6, 63);
        let mut rng = JavaRng::new(99);
        let env = WorldEnv::overworld();

        // Two water sources at (0, 64, 0) and (2, 64, 0) with flowing water in the middle
        world.set_block(BlockCoord::new(0, 64, 0), make_state(ids::WATER, 0));
        world.set_block(BlockCoord::new(2, 64, 0), make_state(ids::WATER, 0));
        world.set_block(BlockCoord::new(1, 64, 0), make_state(ids::FLOWING_WATER, 1));

        let plan = step_dynamic_liquid(&world, BlockCoord::new(1, 64, 0), env, &mut rng);
        plan.apply(&mut world);
        // Middle block becomes a source block (`level == 0`)!
        assert_eq!(block_meta(world.get_block(BlockCoord::new(1, 64, 0))), 0);
        assert_eq!(
            LiquidKind::from_block_id(block_id(world.get_block(BlockCoord::new(1, 64, 0)))),
            Some(LiquidKind::Water)
        );

        // Also works above another water source block (e.g. ocean surface)
        world.set_block(BlockCoord::new(1, 63, 0), make_state(ids::WATER, 0));
        world.set_block(BlockCoord::new(1, 64, 0), make_state(ids::FLOWING_WATER, 1));
        let plan2 = step_dynamic_liquid(&world, BlockCoord::new(1, 64, 0), env, &mut rng);
        plan2.apply(&mut world);
        assert_eq!(block_meta(world.get_block(BlockCoord::new(1, 64, 0))), 0);

        // Does NOT create a source when hovering above air!
        world.set_block(BlockCoord::new(1, 63, 0), 0);
        world.set_block(BlockCoord::new(1, 64, 0), make_state(ids::FLOWING_WATER, 1));
        let plan3 = step_dynamic_liquid(&world, BlockCoord::new(1, 64, 0), env, &mut rng);
        plan3.apply(&mut world);
        assert_ne!(block_meta(world.get_block(BlockCoord::new(1, 64, 0))), 0);
        // Falling water below should have falling bit 0x8 set
        assert_eq!(world.get_block(BlockCoord::new(1, 63, 0)), make_state(ids::FLOWING_WATER, 9));
    }

    #[test]
    fn water_shortest_path_downhill_finder_prefers_hole_within_4_blocks() {
        let mut world = flat_stone_world(8, 63);
        // Dig a hole 3 blocks East
        world.set_block(BlockCoord::new(3, 63, 0), 0);

        let dirs = get_possible_flow_directions(&world, LiquidKind::Water, BlockCoord::new(0, 64, 0));
        assert_eq!(dirs, vec![HorizontalDir::East]);

        // Move the hole to distance 6 (beyond depth 4) -> spreads equally in all 4 directions
        world.set_block(BlockCoord::new(3, 63, 0), make_state(ids::STONE, 0));
        world.set_block(BlockCoord::new(6, 63, 0), 0);
        let dirs_far = get_possible_flow_directions(&world, LiquidKind::Water, BlockCoord::new(0, 64, 0));
        assert_eq!(dirs_far.len(), 4);
    }

    #[test]
    fn lava_spread_overworld_3_blocks_vs_nether_7_blocks() {
        let mut rng = JavaRng::new(777);

        // Overworld: tick_rate = 30, decay = 2 -> levels 0, 2, 4, 6 (spreads 3 blocks)
        let mut ow = flat_stone_world(10, 63);
        let mut ow_sched = FluidScheduler::new();
        let ow_env = WorldEnv::overworld();
        assert_eq!(LiquidKind::Lava.tick_rate(ow_env), 30);
        assert_eq!(LiquidKind::Lava.flow_decay(ow_env), 2);

        ow_sched.place_liquid(&mut ow, BlockCoord::new(0, 64, 0), LiquidKind::Lava, 0, ow_env);
        ow_sched.advance(&mut ow, 200, ow_env, &mut rng);

        assert_eq!(ow.get_block(BlockCoord::new(0, 64, 0)), make_state(ids::LAVA, 0));
        assert_eq!(ow.get_block(BlockCoord::new(1, 64, 0)), make_state(ids::LAVA, 2));
        assert_eq!(ow.get_block(BlockCoord::new(2, 64, 0)), make_state(ids::LAVA, 4));
        assert_eq!(ow.get_block(BlockCoord::new(3, 64, 0)), make_state(ids::LAVA, 6));
        assert_eq!(ow.get_block(BlockCoord::new(4, 64, 0)), 0);

        // Nether: tick_rate = 10, decay = 1 -> levels 0..=7 (spreads 7 blocks)
        let mut nether = flat_stone_world(10, 63);
        let mut nether_sched = FluidScheduler::new();
        let nether_env = WorldEnv::nether();
        assert_eq!(LiquidKind::Lava.tick_rate(nether_env), 10);
        assert_eq!(LiquidKind::Lava.flow_decay(nether_env), 1);

        nether_sched.place_liquid(
            &mut nether,
            BlockCoord::new(0, 64, 0),
            LiquidKind::Lava,
            0,
            nether_env,
        );
        nether_sched.advance(&mut nether, 120, nether_env, &mut rng);

        for d in 0..=7 {
            assert_eq!(
                nether.get_block(BlockCoord::new(d, 64, 0)),
                make_state(ids::LAVA, d as u8)
            );
        }
        assert_eq!(nether.get_block(BlockCoord::new(8, 64, 0)), 0);
    }

    #[test]
    fn water_and_lava_mixing_produces_obsidian_cobblestone_and_stone() {
        let mut rng = JavaRng::new(42);
        let env = WorldEnv::overworld();

        // 1. Flowing water hitting lava source -> Obsidian (49)
        {
            let mut world = flat_stone_world(6, 63);
            world.set_block(BlockCoord::new(0, 64, 0), make_state(ids::FLOWING_WATER, 0));
            world.set_block(BlockCoord::new(2, 64, 0), make_state(ids::LAVA, 0));
            // Water flows East into (1, 64, 0), touching lava source at (2, 64, 0)
            let plan = step_dynamic_liquid(&world, BlockCoord::new(0, 64, 0), env, &mut rng);
            plan.apply(&mut world);
            assert_eq!(world.get_block(BlockCoord::new(2, 64, 0)), make_state(ids::OBSIDIAN, 0));
            assert!(plan.effects.contains(&FluidEffect::MixFizz(BlockCoord::new(2, 64, 0))));
        }

        // 2. Water hitting flowing lava (level 2 <= 4) -> Cobblestone (4)
        {
            let mut world = flat_stone_world(6, 63);
            world.set_block(BlockCoord::new(0, 64, 0), make_state(ids::FLOWING_WATER, 0));
            world.set_block(BlockCoord::new(2, 64, 0), make_state(ids::FLOWING_LAVA, 2));
            let plan = step_dynamic_liquid(&world, BlockCoord::new(0, 64, 0), env, &mut rng);
            plan.apply(&mut world);
            assert_eq!(
                world.get_block(BlockCoord::new(2, 64, 0)),
                make_state(ids::COBBLESTONE, 0)
            );
        }

        // 3. Lava flowing downward onto water -> Stone (1)
        {
            let mut world = flat_stone_world(6, 63);
            world.set_block(BlockCoord::new(0, 64, 0), make_state(ids::WATER, 0));
            world.set_block(BlockCoord::new(0, 65, 0), make_state(ids::FLOWING_LAVA, 0));
            let plan = step_dynamic_liquid(&world, BlockCoord::new(0, 65, 0), env, &mut rng);
            plan.apply(&mut world);
            assert_eq!(world.get_block(BlockCoord::new(0, 64, 0)), make_state(ids::STONE, 0));
            assert!(plan.effects.contains(&FluidEffect::MixFizz(BlockCoord::new(0, 64, 0))));
        }
    }

    #[test]
    fn fire_flammability_table_netherrack_rain_and_spread() {
        // Exact BlockFire.init() values
        assert_eq!((fire_encouragement(ids::PLANKS), fire_flammability(ids::PLANKS)), (5, 20));
        assert_eq!((fire_encouragement(ids::LOG), fire_flammability(ids::LOG)), (5, 5));
        assert_eq!((fire_encouragement(ids::LEAVES), fire_flammability(ids::LEAVES)), (30, 60));
        assert_eq!((fire_encouragement(ids::WOOL), fire_flammability(ids::WOOL)), (30, 60));
        assert_eq!((fire_encouragement(ids::TNT), fire_flammability(ids::TNT)), (15, 100));
        assert_eq!((fire_encouragement(ids::TALLGRASS), fire_flammability(ids::TALLGRASS)), (60, 100));
        assert_eq!((fire_encouragement(ids::BOOKSHELF), fire_flammability(ids::BOOKSHELF)), (30, 20));
        assert_eq!((fire_encouragement(ids::COAL_BLOCK), fire_flammability(ids::COAL_BLOCK)), (5, 5));
        assert_eq!((fire_encouragement(ids::HAY_BLOCK), fire_flammability(ids::HAY_BLOCK)), (60, 20));
        assert_eq!((fire_encouragement(ids::CARPET), fire_flammability(ids::CARPET)), (60, 20));
        assert_eq!((fire_encouragement(ids::OAK_FENCE), fire_flammability(ids::OAK_FENCE)), (5, 20));
        assert_eq!((fire_encouragement(ids::OAK_STAIRS), fire_flammability(ids::OAK_STAIRS)), (5, 20));
        assert_eq!((fire_encouragement(ids::STONE), fire_flammability(ids::STONE)), (0, 0));

        // 1. Netherrack burns forever even at age 15 and in rain
        let mut world = SparseTickWorld::new();
        let fire_pos = BlockCoord::new(0, 65, 0);
        world.set_block(fire_pos.down(), make_state(ids::NETHERRACK, 0));
        world.set_block(fire_pos, make_state(ids::FIRE, 15));
        world.raining_positions.insert(fire_pos, true);
        let rain_env = WorldEnv {
            is_raining: true,
            ..WorldEnv::overworld()
        };
        let mut rng = JavaRng::new(101);
        for _ in 0..50 {
            let res = tick_fire_block(&mut world, fire_pos, rain_env, &mut rng);
            assert!(!res.extinguished);
            assert_eq!(block_id(world.get_block(fire_pos)), ids::FIRE);
        }

        // 2. Fire on stone extinguishes in rain immediately
        world.set_block(fire_pos.down(), make_state(ids::STONE, 0));
        let res = tick_fire_block(&mut world, fire_pos, rain_env, &mut rng);
        assert!(res.extinguished);
        assert_eq!(world.get_block(fire_pos), 0);

        // 3. Fire spreads to nearby wool and eventually burns/ignites TNT
        let mut burn_world = SparseTickWorld::new();
        burn_world.set_block(BlockCoord::new(0, 64, 0), make_state(ids::NETHERRACK, 0));
        burn_world.set_block(BlockCoord::new(0, 65, 0), make_state(ids::FIRE, 0));
        burn_world.set_block(BlockCoord::new(1, 65, 0), make_state(ids::TNT, 0));
        burn_world.set_block(BlockCoord::new(0, 67, 0), make_state(ids::WOOL, 0));

        let env = WorldEnv::overworld();
        let mut saw_tnt_ignite = false;
        let mut saw_spread = false;
        for _ in 0..200 {
            let out = tick_fire_block(&mut burn_world, BlockCoord::new(0, 65, 0), env, &mut rng);
            if !out.ignited_tnt.is_empty() {
                saw_tnt_ignite = true;
            }
            if !out.spread_positions.is_empty() {
                saw_spread = true;
            }
            if saw_tnt_ignite && saw_spread {
                break;
            }
        }
        assert!(saw_tnt_ignite, "expected fire to ignite adjacent TNT");
        assert!(saw_spread, "expected fire to spread to air adjacent to wool");
    }

    #[test]
    fn grass_and_mycelium_death_and_spread() {
        let mut rng = JavaRng::new(2025);
        let env = WorldEnv::overworld();

        // 1. Grass dies to dirt when light above < 4 and block above opacity > 2
        let mut world = SparseTickWorld::new();
        let gpos = BlockCoord::new(0, 64, 0);
        world.set_block(gpos, make_state(ids::GRASS, 0));
        world.set_block(gpos.up(), make_state(ids::STONE, 0)); // opacity 255 > 2
        world.light_overrides.insert(gpos.up(), 3);
        let res = tick_random_block(&mut world, gpos, env, &mut rng);
        assert_eq!(res, RandomTickOutcome::GrassDied { pos: gpos });
        assert_eq!(world.get_block(gpos), make_state(ids::DIRT, 0));

        // 2. Grass does NOT die if block above is glass (opacity 0 <= 2) even at light 0
        world.set_block(gpos, make_state(ids::GRASS, 0));
        world.set_block(gpos.up(), make_state(ids::GLASS, 0));
        world.light_overrides.insert(gpos.up(), 0);
        let res2 = tick_random_block(&mut world, gpos, env, &mut rng);
        assert_eq!(res2, RandomTickOutcome::NoChange);
        assert_eq!(world.get_block(gpos), make_state(ids::GRASS, 0));

        // 3. Mycelium spreads to nearby regular dirt (not coarse dirt) when light >= 9
        let mut mworld = SparseTickWorld::new();
        let mpos = BlockCoord::new(0, 64, 0);
        mworld.set_block(mpos, make_state(ids::MYCELIUM, 0));
        mworld.fill_box(
            BlockCoord::new(-1, 61, -1),
            BlockCoord::new(1, 65, 1),
            make_state(ids::DIRT, 0),
        );
        mworld.set_block(mpos, make_state(ids::MYCELIUM, 0));
        mworld.set_block(mpos.up(), 0);
        // Put coarse dirt at (1, 64, 0) and clear above it — must NEVER become mycelium
        let coarse = BlockCoord::new(1, 64, 0);
        mworld.set_block(coarse, make_state(ids::DIRT, 1));
        mworld.set_block(coarse.up(), 0);
        // Clear above (-1, 64, 0) so regular dirt there can receive mycelium
        let valid_dirt = BlockCoord::new(-1, 64, 0);
        mworld.set_block(valid_dirt.up(), 0);

        for _ in 0..40 {
            tick_random_block(&mut mworld, mpos, env, &mut rng);
        }
        assert_eq!(mworld.get_block(valid_dirt), make_state(ids::MYCELIUM, 0));
        assert_eq!(mworld.get_block(coarse), make_state(ids::DIRT, 1));
    }

    #[test]
    fn farmland_hydration_and_dry_decay() {
        let mut rng = JavaRng::new(1);
        let env = WorldEnv::overworld();
        let fpos = BlockCoord::new(0, 64, 0);

        // 1. Hydrates to meta 7 when water is within ±4 X/Z and 0..=1 Y
        let mut world = SparseTickWorld::new();
        world.set_block(fpos, make_state(ids::FARMLAND, 0));
        world.set_block(BlockCoord::new(4, 65, -4), make_state(ids::WATER, 0));
        let out = tick_random_block(&mut world, fpos, env, &mut rng);
        assert_eq!(
            out,
            RandomTickOutcome::FarmlandUpdated {
                pos: fpos,
                new_state: make_state(ids::FARMLAND, 7),
            }
        );

        // 2. Remove water -> decays 7 -> 6 -> ... -> 0 -> Dirt (3) when no crop above
        world.set_block(BlockCoord::new(4, 65, -4), 0);
        for expected in (0..7).rev() {
            tick_random_block(&mut world, fpos, env, &mut rng);
            assert_eq!(world.get_block(fpos), make_state(ids::FARMLAND, expected));
        }
        // With wheat above, dry farmland at moisture 0 does NOT turn into dirt
        world.set_block(fpos.up(), make_state(ids::WHEAT, 0));
        assert_eq!(tick_random_block(&mut world, fpos, env, &mut rng), RandomTickOutcome::NoChange);
        assert_eq!(world.get_block(fpos), make_state(ids::FARMLAND, 0));

        // Without crop above, moisture 0 reverts to Dirt (3)
        world.set_block(fpos.up(), 0);
        tick_random_block(&mut world, fpos, env, &mut rng);
        assert_eq!(world.get_block(fpos), make_state(ids::DIRT, 0));
    }

    #[test]
    fn crop_growth_chance_wheat_carrots_potatoes_reeds_cactus_nether_wart() {
        let mut rng = JavaRng::new(314159);
        let env = WorldEnv::overworld();

        // 1. Verify exact BlockCrops.getGrowthChance bounds (1.0..=10.0) & row penalty
        let mut world = SparseTickWorld::new();
        let cpos = BlockCoord::new(0, 65, 0);
        world.fill_box(
            BlockCoord::new(-1, 64, -1),
            BlockCoord::new(1, 64, 1),
            make_state(ids::FARMLAND, 7),
        );
        world.set_block(cpos, make_state(ids::WHEAT, 0));
        // 1.0 + 3.0 (center) + 8 * 0.75 (neighbors) = 10.0
        assert!((crop_growth_chance(&world, ids::WHEAT, cpos) - 10.0).abs() < 1e-5);

        // Row along X only: NO penalty (still 10.0)
        world.set_block(cpos.east(), make_state(ids::WHEAT, 0));
        assert!((crop_growth_chance(&world, ids::WHEAT, cpos) - 10.0).abs() < 1e-5);

        // Diagonal same crop: halves to 5.0!
        world.set_block(cpos.north().west(), make_state(ids::WHEAT, 0));
        assert!((crop_growth_chance(&world, ids::WHEAT, cpos) - 5.0).abs() < 1e-5);

        // Grow wheat, carrots, and potatoes to maturity (age 7)
        for crop_id in [ids::WHEAT, ids::CARROTS, ids::POTATOES] {
            world.set_block(cpos, make_state(crop_id, 0));
            for _ in 0..200 {
                tick_random_block(&mut world, cpos, env, &mut rng);
            }
            assert_eq!(world.get_block(cpos), make_state(crop_id, 7));
        }

        // 2. Sugar cane grows up to height 3 (16 ticks per block)
        let mut rworld = SparseTickWorld::new();
        rworld.set_block(BlockCoord::new(0, 63, 0), make_state(ids::SAND, 0));
        rworld.set_block(BlockCoord::new(1, 63, 0), make_state(ids::WATER, 0));
        rworld.set_block(BlockCoord::new(0, 64, 0), make_state(ids::REEDS, 0));
        for _ in 0..16 {
            tick_random_block(&mut rworld, BlockCoord::new(0, 64, 0), env, &mut rng);
        }
        assert_eq!(rworld.get_block(BlockCoord::new(0, 65, 0)), make_state(ids::REEDS, 0));
        for _ in 0..16 {
            tick_random_block(&mut rworld, BlockCoord::new(0, 65, 0), env, &mut rng);
        }
        assert_eq!(rworld.get_block(BlockCoord::new(0, 66, 0)), make_state(ids::REEDS, 0));
        // Height 3 must NOT grow to height 4
        for _ in 0..20 {
            tick_random_block(&mut rworld, BlockCoord::new(0, 66, 0), env, &mut rng);
        }
        assert_eq!(rworld.get_block(BlockCoord::new(0, 67, 0)), 0);

        // 3. Cactus grows up to height 3
        let mut cworld = SparseTickWorld::new();
        cworld.set_block(BlockCoord::new(0, 63, 0), make_state(ids::SAND, 0));
        cworld.set_block(BlockCoord::new(0, 64, 0), make_state(ids::CACTUS, 15));
        tick_random_block(&mut cworld, BlockCoord::new(0, 64, 0), env, &mut rng);
        assert_eq!(cworld.get_block(BlockCoord::new(0, 65, 0)), make_state(ids::CACTUS, 0));

        // 4. Nether wart grows 0 -> 3 on soul sand
        let mut nworld = SparseTickWorld::new();
        nworld.set_block(BlockCoord::new(0, 63, 0), make_state(ids::SOUL_SAND, 0));
        nworld.set_block(BlockCoord::new(0, 64, 0), make_state(ids::NETHER_WART, 0));
        for _ in 0..200 {
            tick_random_block(&mut nworld, BlockCoord::new(0, 64, 0), env, &mut rng);
        }
        assert_eq!(nworld.get_block(BlockCoord::new(0, 64, 0)), make_state(ids::NETHER_WART, 3));
    }

    #[test]
    fn leaf_decay_respects_player_bit_and_bfs_distance_4() {
        let mut rng = JavaRng::new(55);
        let env = WorldEnv::overworld();
        let mut world = SparseTickWorld::new();

        // Log at (0, 64, 0) connected by a chain of 5 decayable leaves with CHECK_DECAY (0x8)
        world.set_block(BlockCoord::new(0, 64, 0), make_state(ids::LOG, 0));
        for x in 1..=5 {
            world.set_block(BlockCoord::new(x, 64, 0), make_state(ids::LEAVES, 0x8));
        }

        // Distance 4 leaf survives and clears CHECK_DECAY
        assert_eq!(leaf_distance_to_log(&world, BlockCoord::new(4, 64, 0)), Some(4));
        let res4 = tick_random_block(&mut world, BlockCoord::new(4, 64, 0), env, &mut rng);
        assert_eq!(
            res4,
            RandomTickOutcome::LeafPreserved {
                pos: BlockCoord::new(4, 64, 0),
                new_state: make_state(ids::LEAVES, 0),
            }
        );

        // Distance 5 leaf has no log within 4 -> decays to air!
        assert_eq!(leaf_distance_to_log(&world, BlockCoord::new(5, 64, 0)), None);
        let res5 = tick_random_block(&mut world, BlockCoord::new(5, 64, 0), env, &mut rng);
        assert_eq!(
            res5,
            RandomTickOutcome::LeafDecayed {
                pos: BlockCoord::new(5, 64, 0),
                prev_state: make_state(ids::LEAVES, 0x8),
            }
        );
        assert_eq!(world.get_block(BlockCoord::new(5, 64, 0)), 0);

        // Player-placed leaf (bit 0x4 set) even with 0x8 and no log -> exempt from decay!
        let player_leaf = BlockCoord::new(10, 64, 0);
        world.set_block(player_leaf, make_state(ids::LEAVES2, 0x4 | 0x8));
        assert_eq!(
            tick_random_block(&mut world, player_leaf, env, &mut rng),
            RandomTickOutcome::NoChange
        );
        assert_eq!(world.get_block(player_leaf), make_state(ids::LEAVES2, 0x4 | 0x8));

        // Breaking a log marks leaves within radius 4 for decay check
        mark_leaves_check_decay(&mut world, BlockCoord::new(0, 64, 0), 4);
        assert_eq!(block_meta(world.get_block(BlockCoord::new(4, 64, 0))) & 0x8, 0x8);
    }

    #[test]
    fn ice_melts_in_overworld_and_vaporizes_in_nether() {
        let mut rng = JavaRng::new(7);
        let pos = BlockCoord::new(0, 64, 0);

        // Block light == 8 (not > 11 - 3): does NOT melt
        let mut world = SparseTickWorld::new();
        world.set_block(pos, make_state(ids::ICE, 0));
        world.block_light_overrides.insert(pos, 8);
        assert_eq!(
            tick_random_block(&mut world, pos, WorldEnv::overworld(), &mut rng),
            RandomTickOutcome::NoChange
        );
        assert_eq!(world.get_block(pos), make_state(ids::ICE, 0));

        // Block light == 9 (> 8): melts to static Water (9) in Overworld
        world.block_light_overrides.insert(pos, 9);
        assert_eq!(
            tick_random_block(&mut world, pos, WorldEnv::overworld(), &mut rng),
            RandomTickOutcome::IceMelted {
                pos,
                new_state: make_state(ids::WATER, 0),
            }
        );
        assert_eq!(world.get_block(pos), make_state(ids::WATER, 0));

        // In Nether: evaporates to Air (0)
        world.set_block(pos, make_state(ids::ICE, 0));
        assert_eq!(
            tick_random_block(&mut world, pos, WorldEnv::nether(), &mut rng),
            RandomTickOutcome::IceMelted {
                pos,
                new_state: 0,
            }
        );
        assert_eq!(world.get_block(pos), 0);
    }

    #[test]
    fn falling_water_bit_0x8_spreads_on_landing_and_recedes_when_source_removed() {
        let mut world = flat_stone_world(10, 63);
        let mut sched = FluidScheduler::new();
        let mut rng = JavaRng::new(1337);
        let env = WorldEnv::overworld();

        // Enclose a 1x1 spout at y = 66 so water falls strictly as a single column onto y = 64
        for dir in HorizontalDir::ALL {
            world.set_block(
                BlockCoord::new(0, 66, 0).offset_horizontal(dir),
                make_state(ids::STONE, 0),
            );
        }

        sched.place_liquid(&mut world, BlockCoord::new(0, 66, 0), LiquidKind::Water, 0, env);
        sched.advance(&mut world, 80, env, &mut rng);

        // Falling column has bit 0x8 set (`level == 8`)
        assert_eq!(world.get_block(BlockCoord::new(0, 65, 0)), make_state(ids::WATER, 8));
        assert_eq!(world.get_block(BlockCoord::new(0, 64, 0)), make_state(ids::WATER, 8));
        // Landing waterfall spreads horizontally 7 blocks (levels 1..=7)
        for d in 1..=7 {
            assert_eq!(world.get_block(BlockCoord::new(d, 64, 0)), make_state(ids::WATER, d as u8));
        }
        assert_eq!(world.get_block(BlockCoord::new(8, 64, 0)), 0);

        // Remove source block and wake falling block below -> entire stream drains back to air
        world.set_block(BlockCoord::new(0, 66, 0), 0);
        let wake = on_static_liquid_neighbor_change(&world, BlockCoord::new(0, 65, 0), env);
        wake.apply(&mut world);
        for st in wake.scheduled_ticks {
            sched.schedule(st.pos, st.delay_ticks);
        }
        sched.advance(&mut world, 100, env, &mut rng);

        assert_eq!(world.get_block(BlockCoord::new(0, 65, 0)), 0);
        assert_eq!(world.get_block(BlockCoord::new(0, 64, 0)), 0);
        assert_eq!(world.get_block(BlockCoord::new(1, 64, 0)), 0);

        // Unenclosed floating source reproduces vanilla 1.8.9 umbrella cascade (level 1 -> falling 9)
        let mut umbrella = flat_stone_world(10, 63);
        let mut usched = FluidScheduler::new();
        usched.place_liquid(&mut umbrella, BlockCoord::new(0, 66, 0), LiquidKind::Water, 0, env);
        usched.advance(&mut umbrella, 40, env, &mut rng);
        assert_eq!(umbrella.get_block(BlockCoord::new(1, 66, 0)), make_state(ids::WATER, 1));
        assert_eq!(umbrella.get_block(BlockCoord::new(1, 65, 0)), make_state(ids::WATER, 9));
        assert_eq!(umbrella.get_block(BlockCoord::new(1, 64, 0)), make_state(ids::WATER, 9));
    }

    #[test]
    fn fire_end_bedrock_and_stone_age_extinguish_and_sapling_staging() {
        let mut rng = JavaRng::new(888);

        // Fire on End bedrock burns forever
        let mut end_world = SparseTickWorld::new();
        let pos = BlockCoord::new(0, 65, 0);
        end_world.set_block(pos.down(), make_state(ids::BEDROCK, 0));
        end_world.set_block(pos, make_state(ids::FIRE, 15));
        let end_res = tick_fire_block(&mut end_world, pos, WorldEnv::end(), &mut rng);
        assert!(!end_res.extinguished);
        assert_eq!(block_id(end_world.get_block(pos)), ids::FIRE);

        // Fire on stone with no adjacent flammables extinguishes when age > 3
        let mut stone_world = SparseTickWorld::new();
        stone_world.set_block(pos.down(), make_state(ids::STONE, 0));
        stone_world.set_block(pos, make_state(ids::FIRE, 4));
        let stone_res = tick_fire_block(&mut stone_world, pos, WorldEnv::overworld(), &mut rng);
        assert!(stone_res.extinguished);
        assert_eq!(stone_world.get_block(pos), 0);

        // Sapling (spruce = 1) advances stage 0 -> 1 (meta 9), then signals SaplingReadyToGrow
        let mut sworld = SparseTickWorld::new();
        sworld.set_block(BlockCoord::new(0, 63, 0), make_state(ids::GRASS, 0));
        sworld.set_block(BlockCoord::new(0, 64, 0), make_state(ids::SAPLING, 1));
        let mut staged = false;
        let mut ready = false;
        for _ in 0..100 {
            match tick_random_block(&mut sworld, BlockCoord::new(0, 64, 0), WorldEnv::overworld(), &mut rng) {
                RandomTickOutcome::SaplingStaged { new_state, .. } => {
                    assert_eq!(new_state, make_state(ids::SAPLING, 1 | 8));
                    staged = true;
                }
                RandomTickOutcome::SaplingReadyToGrow { wood_type, .. } => {
                    assert_eq!(wood_type, 1);
                    ready = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(staged && ready, "expected sapling to advance stage 0 -> 1 -> ready");
    }
}
