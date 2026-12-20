//! Vanilla Minecraft 1.8.9 natural mob spawning, despawning, biome spawn tables,
//! moon phases, and slime chunks (SpawnerAnimals, EnumCreatureType).

use valkyria_core::BlockPos;

use super::SplitMix64;
use super::structures::{
    is_in_nether_fortress_for_seed, is_in_witch_hut, ocean_monument_origin_for_seed,
};
use crate::interactions::has_solid_top_surface;
use crate::worldgen::{WorldGenRng, biomes as wg_biomes};
use crate::{block_props, blocks};

// ============================================================================
// 1. SpawnerAnimals (`NaturalMobSpawner`)
// ============================================================================

/// Vanilla Minecraft 1.8.9 creature categories (`net.minecraft.entity.EnumCreatureType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MobCategory {
    /// Hostile monsters (`IMob`, cap 70).
    Hostile,
    /// Peaceful land animals (`EntityAnimal`, cap 10).
    Passive,
    /// Aquatic creatures (`EntityWaterMob`, cap 5).
    Water,
    /// Ambient creatures such as Bats (`EntityAmbientCreature`, cap 15).
    Ambient,
}

impl MobCategory {
    /// All four vanilla 1.8.9 creature categories in `existing_counts` index order.
    pub const ALL: [MobCategory; 4] = [
        MobCategory::Hostile,
        MobCategory::Passive,
        MobCategory::Water,
        MobCategory::Ambient,
    ];

    /// Exact vanilla 1.8.9 per-category mob cap (`EnumCreatureType.getMaxNumberOfCreature`).
    #[inline]
    pub const fn max_count(self) -> usize {
        match self {
            MobCategory::Hostile => 70,
            MobCategory::Passive => 10,
            MobCategory::Water => 5,
            MobCategory::Ambient => 15,
        }
    }

    /// Index into `[usize; 4]` category count arrays (`[Hostile, Passive, Water, Ambient]`).
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            MobCategory::Hostile => 0,
            MobCategory::Passive => 1,
            MobCategory::Water => 2,
            MobCategory::Ambient => 3,
        }
    }
}

/// Maps every Minecraft 1.8.9 numeric mob ID (`net.minecraft.entity.EntityList`) to its
/// vanilla [`MobCategory`].
#[inline]
pub fn mob_category(mob_type: u8) -> MobCategory {
    match mob_type {
        // EntityAmbientCreature
        65 => MobCategory::Ambient, // Bat
        // EntityWaterMob
        94 => MobCategory::Water, // Squid
        // EntityAnimal & peaceful village / utility mobs
        90  // Pig
        | 91  // Sheep
        | 92  // Cow
        | 93  // Chicken
        | 95  // Wolf
        | 96  // Mooshroom
        | 97  // SnowGolem
        | 98  // Ocelot
        | 99  // IronGolem
        | 100 // Horse
        | 101 // Rabbit
        | 120 // Villager
            => MobCategory::Passive,
        // IMob / hostile monsters
        48  // Generic Mob
        | 49 // Generic Monster
        | 50 // Creeper
        | 51 // Skeleton
        | 52 // Spider
        | 53 // Giant
        | 54 // Zombie
        | 55 // Slime
        | 56 // Ghast
        | 57 // ZombiePigman
        | 58 // Enderman
        | 59 // CaveSpider
        | 60 // Silverfish
        | 61 // Blaze
        | 62 // MagmaCube
        | 63 // EnderDragon
        | 64 // WitherBoss
        | 66 // Witch
        | 67 // Endermite
        | 68 // Guardian
            => MobCategory::Hostile,
        _ => MobCategory::Hostile,
    }
}

/// Exact vanilla 1.8.9 `EntityLiving.despawnEntity` despawn rule.
///
/// - Persistent mobs (named, leashed, bred, tamed, etc.) never despawn.
/// - Instant despawn when `dist_sq > 128.0 * 128.0` (`16384.0`).
/// - Random `1/800` chance per tick when `dist_sq > 32.0 * 32.0` (`1024.0`) and `idle_ticks > 600`.
#[inline]
pub fn should_despawn(dist_sq: f64, persistent: bool, idle_ticks: u32, rng_u32: u32) -> bool {
    if persistent {
        return false;
    }
    if dist_sq > 128.0 * 128.0 {
        return true;
    }
    dist_sq > 32.0 * 32.0 && idle_ticks > 600 && (rng_u32 % 800) == 0
}

/// One candidate natural mob spawn location returned by [`pick_natural_spawns`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NaturalSpawnCandidate {
    /// Vanilla 1.8.9 numeric entity ID (e.g. `54` = Zombie, `90` = Pig, `94` = Squid).
    pub mob_type: u8,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Vanilla 1.8.9 `SpawnerAnimals` chunk divisor (`(int) Math.pow(17.0, 2.0) == 289`).
pub const SPAWN_MOB_COUNT_DIV: usize = 289;

/// Scales a vanilla 1.8.9 category mob cap by `cap * eligible_chunks / 289`
/// (`SpawnerAnimals.java:58`), using saturating multiplication so huge chunk counts never overflow.
#[inline]
pub const fn scaled_mob_cap(category: MobCategory, eligible_chunks: usize) -> usize {
    category.max_count().saturating_mul(eligible_chunks) / SPAWN_MOB_COUNT_DIV
}

/// Full vanilla 1.8.9 `SpawnerAnimals` context for [`pick_natural_spawns_detailed`].
#[derive(Debug, Clone, Copy)]
pub struct NaturalSpawnContext<'a> {
    /// World seed for Slime Chunks (`Chunk.getRandomWithSeed`), Ocean Monuments, and Nether Fortresses.
    pub world_seed: Option<i64>,
    /// Dimension ID (`0` = Overworld, `-1` = Nether, `1` = End).
    pub dimension: i32,
    /// Current world time in ticks (`WorldInfo.getWorldTime`).
    pub world_time: i64,
    /// Focus player position around which the `24..=128` spawn ring is sampled.
    pub player_pos: [f64; 3],
    /// All non-spectator players in this dimension; candidates `< 24.0` blocks from ANY player are rejected
    /// (`SpawnerAnimals.java:85`).
    pub all_players: &'a [[f64; 3]],
    /// Optional world spawn point; candidates with `dist_sq < 576.0` (`< 24.0` blocks) of world spawn
    /// are rejected (`SpawnerAnimals.java:85`).
    pub world_spawn: Option<[f64; 3]>,
    /// Existing mob counts indexed by `[Hostile, Passive, Water, Ambient]`.
    pub existing_counts: [usize; 4],
    /// Count of unique eligible chunks across all players (`SpawnerAnimals.java:42`), used to scale
    /// category caps by `cap * eligible_chunks / 289` (`289` for a single player's 17x17 window).
    pub eligible_chunks: usize,
    /// Current moon phase brightness factor (`0.0..=1.0`, `WorldProvider.getCurrentMoonPhaseFactor`)
    /// used for Swamp Slime spawning (`EntitySlime.java:249`).
    pub moon_phase_factor: f32,
    /// Whether to run the `MobCategory::Passive` (`EnumCreatureType.CREATURE`) spawn pass on this tick.
    /// Vanilla `WorldServer.tick` sets this to `world_total_time % 400 == 0`.
    pub spawn_animals: bool,
    /// Deterministic PRNG seed for this spawn pass.
    pub rng_seed: u64,
}

/// Stateless namespace facade over vanilla 1.8.9 `SpawnerAnimals` functions.
#[derive(Debug, Clone, Copy, Default)]
pub struct NaturalMobSpawner;

impl NaturalMobSpawner {
    #[inline]
    pub fn mob_category(mob_type: u8) -> MobCategory {
        mob_category(mob_type)
    }

    #[inline]
    pub fn should_despawn(dist_sq: f64, persistent: bool, idle_ticks: u32, rng_u32: u32) -> bool {
        should_despawn(dist_sq, persistent, idle_ticks, rng_u32)
    }

    pub fn pick_natural_spawns<FBlock, FLight>(
        dimension: i32,
        time_of_day: i64,
        player_pos: [f64; 3],
        existing_counts: [usize; 4],
        rng_seed: u64,
        get_block: FBlock,
        get_light: FLight,
    ) -> Vec<NaturalSpawnCandidate>
    where
        FBlock: FnMut(BlockPos) -> u16,
        FLight: FnMut(BlockPos) -> u8,
    {
        pick_natural_spawns(
            dimension,
            time_of_day,
            player_pos,
            existing_counts,
            rng_seed,
            get_block,
            get_light,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pick_natural_spawns_with_context<FBlock, FLight, FBiome>(
        world_seed: i64,
        dimension: i32,
        world_time: i64,
        player_pos: [f64; 3],
        existing_counts: [usize; 4],
        rng_seed: u64,
        get_block: FBlock,
        get_light: FLight,
        get_biome: FBiome,
    ) -> Vec<NaturalSpawnCandidate>
    where
        FBlock: FnMut(BlockPos) -> u16,
        FLight: FnMut(BlockPos) -> u8,
        FBiome: FnMut(i32, i32) -> u8,
    {
        pick_natural_spawns_with_context(
            world_seed,
            dimension,
            world_time,
            player_pos,
            existing_counts,
            rng_seed,
            get_block,
            get_light,
            get_biome,
        )
    }

    pub fn pick_natural_spawns_full<FBlock, FLight, FBiome>(
        ctx: &NaturalSpawnContext<'_>,
        get_block: FBlock,
        get_light: FLight,
        get_biome: FBiome,
    ) -> Vec<NaturalSpawnCandidate>
    where
        FBlock: FnMut(BlockPos) -> u16,
        FLight: FnMut(BlockPos) -> u8,
        FBiome: FnMut(i32, i32) -> u8,
    {
        pick_natural_spawns_full(ctx, get_block, get_light, get_biome)
    }
}

/// Picks a weighted mob type from `(mob_id, weight)` entries.
fn pick_weighted(rng: &mut SplitMix64, table: &[(u8, u32)]) -> u8 {
    let total: u32 = table.iter().map(|&(_, w)| w).sum();
    if total == 0 {
        return table[0].0;
    }
    let mut roll = (rng.next_u64() % (total as u64)) as u32;
    for &(mob_id, weight) in table {
        if roll < weight {
            return mob_id;
        }
        roll -= weight;
    }
    table[table.len() - 1].0
}

#[inline]
fn within_spawn_ring(player_pos: [f64; 3], bx: i32, by: i32, bz: i32) -> bool {
    let dx = (bx as f64 + 0.5) - player_pos[0];
    let dy = (by as f64) - player_pos[1];
    let dz = (bz as f64 + 0.5) - player_pos[2];
    let dist_sq = dx * dx + dy * dy + dz * dz;
    (24.0 * 24.0..=128.0 * 128.0).contains(&dist_sq)
}

/// Vanilla 1.8.9 `SpawnerAnimals.java:85` spawn distance & exclusion check:
/// - Within `24.0..=128.0` blocks of the sampling `player_pos`
/// - Not within `< 24.0` blocks (`dist_sq < 576.0`) of ANY player in `all_players`
/// - Not within `< 24.0` blocks (`dist_sq < 576.0`) of `world_spawn` (when provided)
#[inline]
fn is_valid_spawn_pos(
    player_pos: [f64; 3],
    all_players: &[[f64; 3]],
    world_spawn: Option<[f64; 3]>,
    bx: i32,
    by: i32,
    bz: i32,
) -> bool {
    if !within_spawn_ring(player_pos, bx, by, bz) {
        return false;
    }
    let sx = bx as f64 + 0.5;
    let sy = by as f64;
    let sz = bz as f64 + 0.5;
    for p in all_players {
        let dx = sx - p[0];
        let dy = sy - p[1];
        let dz = sz - p[2];
        if dx * dx + dy * dy + dz * dz < 576.0 {
            return false;
        }
    }
    if let Some(ws) = world_spawn {
        let dx = sx - ws[0];
        let dy = sy - ws[1];
        let dz = sz - ws[2];
        if dx * dx + dy * dy + dz * dz < 576.0 {
            return false;
        }
    }
    true
}

/// Vanilla 1.8.9 `BiomeGenBase.spawnableMonsterList` for Overworld biomes.
///
/// Matches decompiled 1.8.9 `BiomeGenBase`, `BiomeGenMushroomIsland`, `BiomeGenSwamp`, and
/// `BiomeGenJungle`:
/// - Mushroom Island (`14`, `15`): empty (no hostiles)
/// - Swampland (`6`, `134`): adds `EntitySlime(1, 1, 1)` on top of base `EntitySlime(100, 4, 4)`
/// - Jungle (`21`, `22`, `149`): adds `EntityOcelot(2, 1, 1)` (Jungle Edge `23`/`151` omits Ocelots)
pub fn biome_hostile_spawns(biome_id: u8) -> &'static [(u8, u32)] {
    const BASE: &[(u8, u32)] = &[
        (52, 100), // Spider
        (54, 100), // Zombie
        (51, 100), // Skeleton
        (50, 100), // Creeper
        (55, 100), // Slime (gated by Slime Chunk y<40 or Swamp moon-phase)
        (58, 10),  // Enderman
        (66, 5),   // Witch
    ];
    const SWAMP: &[(u8, u32)] = &[
        (52, 100), // Spider
        (54, 100), // Zombie
        (51, 100), // Skeleton
        (50, 100), // Creeper
        (55, 101), // Slime (100 base + 1 `BiomeGenSwamp`)
        (58, 10),  // Enderman
        (66, 5),   // Witch
    ];
    const JUNGLE: &[(u8, u32)] = &[
        (52, 100), // Spider
        (54, 100), // Zombie
        (51, 100), // Skeleton
        (50, 100), // Creeper
        (55, 100), // Slime
        (58, 10),  // Enderman
        (66, 5),   // Witch
        (98, 2),   // Ocelot (`BiomeGenJungle`: !isEdge)
    ];
    match biome_id {
        wg_biomes::MUSHROOM_ISLAND | wg_biomes::MUSHROOM_ISLAND_SHORE => &[],
        wg_biomes::SWAMPLAND | 134 => SWAMP,
        wg_biomes::JUNGLE | wg_biomes::JUNGLE_HILLS | 149 => JUNGLE,
        _ => BASE,
    }
}

/// Vanilla 1.8.9 `BiomeGenBase.spawnableCreatureList` for Overworld biomes.
///
/// Matches decompiled 1.8.9 `BiomeGenBase`, `BiomeGenMushroomIsland`, `BiomeGenPlains`,
/// `BiomeGenSavanna`, `BiomeGenForest`, `BiomeGenTaiga`, `BiomeGenJungle`, `BiomeGenOcean`,
/// `BiomeGenRiver`, `BiomeGenBeach`, `BiomeGenStoneBeach`, `BiomeGenDesert`, `BiomeGenSnow`,
/// and `BiomeGenMesa`:
/// - Mushroom Island (`14`, `15`): Mooshroom (`96`, weight `8`, spawns on Mycelium `110`) only
/// - Ocean/River/Beach/Desert/Ice/Mesa biomes: empty
/// - Plains (`1`, `129`): base + Horse (`100`, weight `5`)
/// - Savanna (`35`, `36`, `163`, `164`): base + Horse (`100`, weight `1`)
/// - Forest (`4`, `18`): base + Wolf (`95`, weight `5`)
/// - Taiga & Mega Taiga (`5`, `19`, `30`, `31`, `32`, `33`, `133`, `158`, `160`, `161`): base + Wolf (`95`, weight `8`)
/// - Jungle (`21`, `22`, `23`, `149`, `151`): base + extra Chicken (`93`, total weight `20`)
pub fn biome_passive_spawns(biome_id: u8) -> &'static [(u8, u32)] {
    const BASE: &[(u8, u32)] = &[
        (91, 12), // Sheep
        (101, 10), // Rabbit
        (90, 10), // Pig
        (93, 10), // Chicken
        (92, 8),  // Cow
    ];
    const PLAINS: &[(u8, u32)] = &[
        (91, 12), // Sheep
        (101, 10), // Rabbit
        (90, 10), // Pig
        (93, 10), // Chicken
        (92, 8),  // Cow
        (100, 5), // Horse (`BiomeGenPlains`)
    ];
    const SAVANNA: &[(u8, u32)] = &[
        (91, 12), // Sheep
        (101, 10), // Rabbit
        (90, 10), // Pig
        (93, 10), // Chicken
        (92, 8),  // Cow
        (100, 1), // Horse (`BiomeGenSavanna`)
    ];
    const FOREST: &[(u8, u32)] = &[
        (91, 12), // Sheep
        (101, 10), // Rabbit
        (90, 10), // Pig
        (93, 10), // Chicken
        (92, 8),  // Cow
        (95, 5),  // Wolf (`BiomeGenForest`, variant 0)
    ];
    const TAIGA: &[(u8, u32)] = &[
        (91, 12), // Sheep
        (101, 10), // Rabbit
        (90, 10), // Pig
        (93, 10), // Chicken
        (92, 8),  // Cow
        (95, 8),  // Wolf (`BiomeGenTaiga`)
    ];
    const JUNGLE: &[(u8, u32)] = &[
        (91, 12), // Sheep
        (101, 10), // Rabbit
        (90, 10), // Pig
        (93, 20), // Chicken (10 base + 10 `BiomeGenJungle`)
        (92, 8),  // Cow
    ];
    const MUSHROOM: &[(u8, u32)] = &[
        (96, 8), // Mooshroom (`BiomeGenMushroomIsland`)
    ];

    match biome_id {
        wg_biomes::MUSHROOM_ISLAND | wg_biomes::MUSHROOM_ISLAND_SHORE => MUSHROOM,
        wg_biomes::OCEAN
        | wg_biomes::DESERT
        | wg_biomes::RIVER
        | wg_biomes::FROZEN_OCEAN
        | wg_biomes::FROZEN_RIVER
        | wg_biomes::ICE_PLAINS
        | wg_biomes::ICE_MOUNTAINS
        | wg_biomes::BEACH
        | wg_biomes::DESERT_HILLS
        | wg_biomes::DEEP_OCEAN
        | wg_biomes::STONE_BEACH
        | wg_biomes::COLD_BEACH
        | wg_biomes::MESA
        | wg_biomes::MESA_PLATEAU_F
        | wg_biomes::MESA_PLATEAU
        | 130 // Desert M
        | wg_biomes::ICE_PLAINS_SPIKES
        | 165 // Mesa (Bryce)
        | 166 // Mesa Plateau F M
        | 167 // Mesa Plateau M
        => &[],
        wg_biomes::PLAINS | 129 => PLAINS,
        wg_biomes::SAVANNA | wg_biomes::SAVANNA_PLATEAU | 163 | 164 => SAVANNA,
        wg_biomes::FOREST | wg_biomes::FOREST_HILLS => FOREST,
        wg_biomes::TAIGA
        | wg_biomes::TAIGA_HILLS
        | wg_biomes::COLD_TAIGA
        | wg_biomes::COLD_TAIGA_HILLS
        | wg_biomes::MEGA_TAIGA
        | wg_biomes::MEGA_TAIGA_HILLS
        | 133 // Taiga M
        | 158 // Cold Taiga M
        | 160 // Mega Spruce Taiga
        | 161 // Redwood Taiga Hills M
        => TAIGA,
        wg_biomes::JUNGLE
        | wg_biomes::JUNGLE_HILLS
        | wg_biomes::JUNGLE_EDGE
        | 149 // Jungle M
        | 151 // JungleEdge M
        => JUNGLE,
        _ => BASE,
    }
}

/// Vanilla 1.8.9 `World.canBlockSeeSky(BlockPos)` (`World.java:389-407`):
/// ignores liquid blocks (water/lava) below sea level so open ocean water sees sky (`true`)
/// while water under an Ocean Monument prismarine roof does not (`false`).
#[inline]
pub fn can_block_see_sky<FBlock>(pos: BlockPos, get_block: &mut FBlock) -> bool
where
    FBlock: FnMut(BlockPos) -> u16,
{
    for y in (pos.y + 1)..=255 {
        let block_state = get_block(BlockPos::new(pos.x, y, pos.z));
        if block_state == 0 {
            continue;
        }
        let props = block_props(block_state);
        if props.light_opacity > 0 && !(y < 63 && is_liquid_block(block_state)) {
            return false;
        }
    }
    true
}

/// Highest non-air block Y in the `(bx, bz)` column (`Chunk.getHeight` approximation for
/// `SpawnerAnimals.getRandomChunkPosition` `roundUp(height + 1, 16)`).
#[inline]
fn column_top_y<FBlock>(bx: i32, bz: i32, get_block: &mut FBlock) -> i32
where
    FBlock: FnMut(BlockPos) -> u16,
{
    for y in (0..=255).rev() {
        if get_block(BlockPos::new(bx, y, bz)) != 0 {
            return y;
        }
    }
    0
}

/// Vanilla Minecraft 1.8.9 moon phase brightness factors (`WorldProvider.moonPhaseFactors`).
/// Phase 0 = full moon (`1.0`), phase 4 = new moon (`0.0`).
pub const MOON_PHASE_FACTORS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];

/// Returns the vanilla 1.8.9 moon phase index (`0..8`) for `world_time` (`WorldProvider.getMoonPhase`).
#[inline]
pub fn moon_phase(world_time: i64) -> usize {
    (world_time.div_euclid(24_000).rem_euclid(8)) as usize
}

/// Returns the vanilla 1.8.9 moon phase fullness factor (`0.0..=1.0`) used for Swamp Slime spawning.
#[inline]
pub fn moon_phase_factor(world_time: i64) -> f32 {
    MOON_PHASE_FACTORS[moon_phase(world_time)]
}

/// Exact vanilla 1.8.9 Slime Chunk check matching `Chunk.getRandomWithSeed(987234911L).nextInt(10) == 0`.
#[inline]
pub fn is_slime_chunk(world_seed: i64, chunk_x: i32, chunk_z: i32) -> bool {
    let slime_seed = world_seed
        .wrapping_add(chunk_x.wrapping_mul(chunk_x).wrapping_mul(4_987_142) as i64)
        .wrapping_add(chunk_x.wrapping_mul(5_947_611) as i64)
        .wrapping_add((chunk_z as i64).wrapping_mul(chunk_z as i64).wrapping_mul(4_392_871))
        .wrapping_add(chunk_z.wrapping_mul(389_711) as i64)
        ^ 987_234_911i64;
    WorldGenRng::new(slime_seed).next_int(10) == 0
}

/// Exact vanilla 1.8.9 `EntitySlime.getCanSpawnHere` check for Slime Chunks (`y < 40`, any light)
/// and Swampland (`biome == 6`, `50 < y < 70`, `light <= 7`, modulated by moon phase).
#[cfg(test)]
pub(super) fn can_slime_spawn_at(
    world_seed: i64,
    world_time: i64,
    biome_id: u8,
    pos: BlockPos,
    light: u8,
    rng_seed: u64,
) -> bool {
    let mut rng = SplitMix64::new(rng_seed);
    if matches!(biome_id, wg_biomes::SWAMPLAND | 134) && pos.y > 50 && pos.y < 70 {
        let phase = moon_phase_factor(world_time) as f64;
        if phase > 0.0
            && rng.next_f64() < 0.5
            && rng.next_f64() < phase
            && light <= (rng.next_usize(8) as u8)
        {
            return true;
        }
    }
    pos.y < 40 && is_slime_chunk(world_seed, pos.x.div_euclid(16), pos.z.div_euclid(16))
}

#[inline]
fn is_water_block(state: u16) -> bool {
    let id = blocks::block_id(state);
    id == 8 || id == 9
}

#[inline]
fn is_liquid_block(state: u16) -> bool {
    let id = blocks::block_id(state);
    matches!(id, 8..=11)
}

#[inline]
fn is_spawn_air_clear(state: u16) -> bool {
    let props = block_props(state);
    !props.solid_collision && !props.opaque && !is_liquid_block(state)
}

/// Exact vanilla 1.8.9 `SpawnerAnimals.canCreatureTypeSpawnAtLocation(ON_GROUND)` check.
///
/// Rejects Bedrock (`7`), Barrier (`166`), Glass (`20`, `95`), bottom half-slabs (`44`/`126`/`182`
/// with `meta & 8 == 0`), right-side-up stairs, leaves, ice, glowstone, and any non-solid-top block.
#[inline]
pub fn is_valid_spawn_ground_block(below: u16) -> bool {
    let below_id = blocks::block_id(below);
    if matches!(below_id, 7 | 20 | 95 | 166) {
        return false;
    }
    // Explicitly reject bottom half-slabs (`44`, `126`, `182` with bit 3 clear).
    if matches!(below_id, 44 | 126 | 182) && (blocks::meta(below) & 8) == 0 {
        return false;
    }
    has_solid_top_surface(below)
}

#[inline]
fn is_valid_ground_spot<FBlock>(
    pos: BlockPos,
    required_below_id: Option<u16>,
    get_block: &mut FBlock,
) -> bool
where
    FBlock: FnMut(BlockPos) -> u16,
{
    if !(1..=253).contains(&pos.y) {
        return false;
    }
    let below = get_block(BlockPos::new(pos.x, pos.y - 1, pos.z));
    if !is_valid_spawn_ground_block(below) {
        return false;
    }
    if let Some(req_id) = required_below_id {
        if blocks::block_id(below) != req_id {
            return false;
        }
    }
    let at = get_block(pos);
    let above = get_block(BlockPos::new(pos.x, pos.y + 1, pos.z));
    is_spawn_air_clear(at) && is_spawn_air_clear(above)
}

#[inline]
fn is_valid_ocelot_spot<FBlock>(pos: BlockPos, get_block: &mut FBlock) -> bool
where
    FBlock: FnMut(BlockPos) -> u16,
{
    if !(63..=253).contains(&pos.y) {
        return false;
    }
    let below_id = blocks::block_id(get_block(BlockPos::new(pos.x, pos.y - 1, pos.z)));
    if !matches!(below_id, 2 | 18 | 161) {
        return false;
    }
    let at = get_block(pos);
    let above = get_block(BlockPos::new(pos.x, pos.y + 1, pos.z));
    is_spawn_air_clear(at) && is_spawn_air_clear(above)
}

#[inline]
fn has_mob_vertical_clearance<FBlock>(
    pos: BlockPos,
    dimension: i32,
    mob_type: u8,
    get_block: &mut FBlock,
) -> bool
where
    FBlock: FnMut(BlockPos) -> u16,
{
    // Vanilla `EntityGhast` (`4.0 x 4.0 x 4.0` AABB centered at `x+0.5, z+0.5`):
    // check full 4x4x4+ clearance so Ghasts never suffocate in 3-tall tunnels (`SpawnerAnimals.java:104`).
    if mob_type == 56 {
        if pos.y + 3 >= 255 {
            return false;
        }
        for dy in 0..=3 {
            for dx in -2..=2 {
                for dz in -2..=2 {
                    let block_state = get_block(BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz));
                    if !is_spawn_air_clear(block_state) {
                        return false;
                    }
                }
            }
        }
        return true;
    }
    // Spider (`1.4 x 0.9` AABB): check horizontal 3x1x3 clearance (`isNotColliding`).
    if mob_type == 52 {
        for dx in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                let block_state = get_block(BlockPos::new(pos.x + dx, pos.y, pos.z + dz));
                if !is_spawn_air_clear(block_state) {
                    return false;
                }
            }
        }
    }
    // Endermen (58) and Nether Wither Skeletons (51 in dim -1) need 3-block vertical clearance.
    if mob_type == 58 || (dimension == -1 && mob_type == 51) {
        if pos.y + 2 >= 255 {
            return false;
        }
        let above2 = get_block(BlockPos::new(pos.x, pos.y + 2, pos.z));
        if !is_spawn_air_clear(above2) {
            return false;
        }
    }
    true
}

#[inline]
fn is_valid_in_water_spot<FBlock>(pos: BlockPos, get_block: &mut FBlock) -> bool
where
    FBlock: FnMut(BlockPos) -> u16,
{
    if !(1..=253).contains(&pos.y) {
        return false;
    }
    let at = get_block(pos);
    let below = get_block(BlockPos::new(pos.x, pos.y - 1, pos.z));
    let above = get_block(BlockPos::new(pos.x, pos.y + 1, pos.z));
    is_water_block(at) && is_water_block(below) && !block_props(above).opaque
}

#[inline]
fn is_valid_water_spot<FBlock>(pos: BlockPos, get_block: &mut FBlock) -> bool
where
    FBlock: FnMut(BlockPos) -> u16,
{
    (45..=62).contains(&pos.y) && is_valid_in_water_spot(pos, get_block)
}

/// Scans vertically near `center_y` (within `±max_delta` clamped to `1..=253`) to find a valid
/// spawnable ground Y at `(bx, bz)`.
#[allow(clippy::too_many_arguments)]
fn find_ground_y<FBlock, FLight, FLCheck>(
    bx: i32,
    center_y: i32,
    bz: i32,
    max_delta: i32,
    required_below_id: Option<u16>,
    mut light_check: FLCheck,
    player_pos: [f64; 3],
    all_players: &[[f64; 3]],
    world_spawn: Option<[f64; 3]>,
    get_block: &mut FBlock,
    get_light: &mut FLight,
) -> Option<i32>
where
    FBlock: FnMut(BlockPos) -> u16,
    FLight: FnMut(BlockPos) -> u8,
    FLCheck: FnMut(i32, u8) -> bool,
{
    let base = center_y.clamp(1, 253);
    for d in 0..=max_delta {
        let candidates = if d == 0 { [base, base] } else { [base - d, base + d] };
        let count = if d == 0 { 1 } else { 2 };
        for &y in &candidates[..count] {
            if !(1..=253).contains(&y) {
                continue;
            }
            if !is_valid_spawn_pos(player_pos, all_players, world_spawn, bx, y, bz) {
                continue;
            }
            let pos = BlockPos::new(bx, y, bz);
            if is_valid_ground_spot(pos, required_below_id, get_block)
                && light_check(y, get_light(pos))
            {
                return Some(y);
            }
        }
    }
    None
}

/// Scans vertically near `center_y` for a Jungle canopy Ocelot spawn spot (`y >= 63`, standing on
/// Grass `2` or Leaves `18`/`161`).
#[allow(clippy::too_many_arguments)]
fn find_ocelot_canopy_y<FBlock>(
    bx: i32,
    center_y: i32,
    bz: i32,
    max_delta: i32,
    player_pos: [f64; 3],
    all_players: &[[f64; 3]],
    world_spawn: Option<[f64; 3]>,
    get_block: &mut FBlock,
) -> Option<i32>
where
    FBlock: FnMut(BlockPos) -> u16,
{
    let base = center_y.clamp(63, 253);
    for d in 0..=max_delta {
        let candidates = if d == 0 { [base, base] } else { [base - d, base + d] };
        let count = if d == 0 { 1 } else { 2 };
        for &y in &candidates[..count] {
            if !(63..=253).contains(&y) {
                continue;
            }
            if !is_valid_spawn_pos(player_pos, all_players, world_spawn, bx, y, bz) {
                continue;
            }
            let pos = BlockPos::new(bx, y, bz);
            if is_valid_ocelot_spot(pos, get_block) {
                return Some(y);
            }
        }
    }
    None
}

/// Samples a horizontal `(x, z)` offset inside the `24..=128` block ring around `player_pos`.
fn sample_ring_xz(rng: &mut SplitMix64, player_pos: [f64; 3]) -> (i32, i32) {
    let angle = rng.next_f64() * std::f64::consts::TAU;
    // Uniform area distribution in annulus [25, 122] so pack offsets stay well within [24, 128].
    let r_min_sq = 25.0 * 25.0;
    let r_max_sq = 122.0 * 122.0;
    let r = (r_min_sq + rng.next_f64() * (r_max_sq - r_min_sq)).sqrt();
    let bx = (player_pos[0] + r * angle.cos()).floor() as i32;
    let bz = (player_pos[2] + r * angle.sin()).floor() as i32;
    (bx, bz)
}

/// Vanilla 1.8.9 `SpawnerAnimals` natural mob spawning pass.
///
/// Generates authentic packs of `1..=4` mobs within the `24..=128` block distance ring around
/// `player_pos` while strictly obeying per-category mob caps (`existing_counts` indexed by
/// `[Hostile, Passive, Water, Ambient]`), dimension & fortress spawn tables, light level rules,
/// Slime chunk / Swamp moon-phase rules, and solid-top ground + air clearance checks:
/// - **Overworld (`dimension == 0`)**:
///   - Hostiles (`light <= 7`): Zombie (54), Skeleton (51), Creeper (50), Spider (52),
///     Enderman (58), Witch (66), plus Slime (55) in Slime Chunks (`y < 40`, any light) or
///     Swamp (`y = 51..=69`, `light <= 7`, moon phase > 0).
///   - Passives (`light >= 9`, on Grass `2`): Pig (90), Sheep (91), Cow (92), Chicken (93),
///     Horse (100), Rabbit (101).
///   - Water (`8 | 9`, `y = 45..=62`): Squid (94).
///   - Ambient (`y < 63`, `light <= 4`, cave air): Bat (65).
/// - **Nether (`dimension == -1`)**:
///   - Open Nether (`BiomeGenHell`): ZombiePigman (57), Ghast (56), MagmaCube (62).
///   - Nether Fortress (on Nether Brick `112` or inside fortress bounds): Blaze (61),
///     WitherSkeleton (`51`, `light <= 7`), ZombiePigman (57), MagmaCube (62).
/// - **End (`dimension == 1`)**: Enderman (58) (`light <= 7`, 3-block clearance).
pub(super) fn pick_natural_spawns<FBlock, FLight>(
    dimension: i32,
    time_of_day: i64,
    player_pos: [f64; 3],
    existing_counts: [usize; 4],
    rng_seed: u64,
    get_block: FBlock,
    get_light: FLight,
) -> Vec<NaturalSpawnCandidate>
where
    FBlock: FnMut(BlockPos) -> u16,
    FLight: FnMut(BlockPos) -> u8,
{
    let players = [player_pos];
    let ctx = NaturalSpawnContext {
        world_seed: None,
        dimension,
        world_time: time_of_day,
        player_pos,
        all_players: &players,
        world_spawn: None,
        existing_counts,
        eligible_chunks: SPAWN_MOB_COUNT_DIV,
        moon_phase_factor: moon_phase_factor(time_of_day),
        spawn_animals: true,
        rng_seed,
    };
    pick_natural_spawns_full(&ctx, get_block, get_light, |_, _| wg_biomes::PLAINS)
}

/// Full vanilla 1.8.9 `SpawnerAnimals` natural mob spawning pass with world seed & biome lookup
/// for exact biome spawn tables (Mushroom Island, Swamp Slimes, Forest/Taiga Wolves, Jungle
/// Ocelots, Deep Ocean Monument Guardians), Slime Chunks (`Chunk.getRandomWithSeed`), and Nether
/// Fortress bounding-box checks (`is_in_nether_fortress_for_seed`).
#[allow(clippy::too_many_arguments)]
pub(super) fn pick_natural_spawns_with_context<FBlock, FLight, FBiome>(
    world_seed: i64,
    dimension: i32,
    world_time: i64,
    player_pos: [f64; 3],
    existing_counts: [usize; 4],
    rng_seed: u64,
    get_block: FBlock,
    get_light: FLight,
    get_biome: FBiome,
) -> Vec<NaturalSpawnCandidate>
where
    FBlock: FnMut(BlockPos) -> u16,
    FLight: FnMut(BlockPos) -> u8,
    FBiome: FnMut(i32, i32) -> u8,
{
    let players = [player_pos];
    let ctx = NaturalSpawnContext {
        world_seed: Some(world_seed),
        dimension,
        world_time,
        player_pos,
        all_players: &players,
        world_spawn: None,
        existing_counts,
        eligible_chunks: SPAWN_MOB_COUNT_DIV,
        moon_phase_factor: moon_phase_factor(world_time),
        spawn_animals: true,
        rng_seed,
    };
    pick_natural_spawns_full(&ctx, get_block, get_light, get_biome)
}

/// Complete vanilla 1.8.9 `SpawnerAnimals` natural mob spawning pass supporting multi-player
/// 24-block exclusion (`all_players`), world-spawn 24-block exclusion (`world_spawn`),
/// chunk-scaled caps (`cap * eligible_chunks / 289`), explicit moon phase factor, 400-tick
/// `spawn_animals` gating, and exact per-biome + structure spawn tables.
pub(crate) fn pick_natural_spawns_full<FBlock, FLight, FBiome>(
    ctx: &NaturalSpawnContext<'_>,
    mut get_block: FBlock,
    mut get_light: FLight,
    get_biome: FBiome,
) -> Vec<NaturalSpawnCandidate>
where
    FBlock: FnMut(BlockPos) -> u16,
    FLight: FnMut(BlockPos) -> u8,
    FBiome: FnMut(i32, i32) -> u8,
{
    let dimension = ctx.dimension;
    // Estimate raw sky light as 15 when open-sky in Overworld (0 underground / Nether / End).
    pick_natural_spawns_detailed(
        ctx,
        &mut get_block,
        &mut get_light,
        |pos, gb, gl| {
            let eff = gl(pos);
            let raw_sky = if dimension == 0 && can_block_see_sky(pos, gb) {
                15
            } else {
                0
            };
            (raw_sky, eff)
        },
        get_biome,
    )
}

/// Exact vanilla 1.8.9 `SpawnerAnimals` pass with explicit `(raw_sky_light, hostile_eff_light)`
/// callback (enabling exact `EntityMob.isValidLightLevel()` sky-light `nextInt(32)` penalty,
/// `nextInt(8)` gradient, and daytime thunderstorm `skylightSubtracted = 10` override).
pub fn pick_natural_spawns_detailed<FBlock, FLight, FHostileLight, FBiome>(
    ctx: &NaturalSpawnContext<'_>,
    mut get_block: FBlock,
    mut get_light: FLight,
    mut get_hostile_light: FHostileLight,
    mut get_biome: FBiome,
) -> Vec<NaturalSpawnCandidate>
where
    FBlock: FnMut(BlockPos) -> u16,
    FLight: FnMut(BlockPos) -> u8,
    FHostileLight: FnMut(BlockPos, &mut FBlock, &mut FLight) -> (u8, u8),
    FBiome: FnMut(i32, i32) -> u8,
{
    let mut rng = SplitMix64::new(ctx.rng_seed);
    let mut counts = ctx.existing_counts;
    let mut spawned = Vec::new();
    let mut occupied: Vec<BlockPos> = Vec::new();

    let dimension = ctx.dimension;
    let player_pos = ctx.player_pos;
    let all_players = ctx.all_players;
    let world_spawn = ctx.world_spawn;
    let player_y = player_pos[1].floor() as i32;

    let hostile_cap = scaled_mob_cap(MobCategory::Hostile, ctx.eligible_chunks);
    let passive_cap = scaled_mob_cap(MobCategory::Passive, ctx.eligible_chunks);
    let water_cap = scaled_mob_cap(MobCategory::Water, ctx.eligible_chunks);
    let ambient_cap = scaled_mob_cap(MobCategory::Ambient, ctx.eligible_chunks);

    // --- 1. Hostile spawns (Overworld biome lists / Witch Huts / Slimes / Ocelots / Guardians, Nether, End) ---
    // Exact vanilla `SpawnerAnimals.java:59`: `count <= cap`!
    if counts[MobCategory::Hostile.index()] <= hostile_cap {
        const NETHER_OPEN: &[(u8, u32)] = &[
            (57, 100), // ZombiePigman
            (56, 50),  // Ghast
            (62, 1),   // MagmaCube (`BiomeGenHell` exact weight = 1)
        ];
        const NETHER_FORTRESS: &[(u8, u32)] = &[
            (61, 10), // Blaze
            (51, 10), // WitherSkeleton (`EntitySkeleton` type=1 in Nether)
            (57, 5),  // ZombiePigman
            (62, 3),  // MagmaCube
        ];
        const END_HOSTILES: &[(u8, u32)] = &[(58, 100)]; // Enderman

        if matches!(dimension, -1 | 0 | 1) {
            for _attempt in 0..48 {
                let (ax, az) = sample_ring_xz(&mut rng, player_pos);

                // Overworld biome-level prechecks (Mushroom Island exclusion & Ocean Monument Guardians).
                let biome_id = if dimension == 0 {
                    let b = get_biome(ax, az);
                    if biome_hostile_spawns(b).is_empty() {
                        continue;
                    }
                    // Ocean Monument (`StructureOceanMonument.java:69-76`, `ChunkProviderGenerate.java:445`):
                    // check in all 5 water biomes so outer monument edges in Ocean/River also spawn Guardians!
                    if matches!(
                        b,
                        wg_biomes::OCEAN
                            | wg_biomes::DEEP_OCEAN
                            | wg_biomes::RIVER
                            | wg_biomes::FROZEN_OCEAN
                            | wg_biomes::FROZEN_RIVER
                    ) {
                        if let Some(seed) = ctx.world_seed {
                            if let Some([ox, oy, oz]) = ocean_monument_origin_for_seed(
                                seed,
                                ax.div_euclid(16),
                                az.div_euclid(16),
                                &mut get_biome,
                            ) {
                                if (ox - 20..=ox + 20).contains(&ax)
                                    && (oz - 20..=oz + 20).contains(&az)
                                {
                                    let start_y = oy + rng.next_i32(23); // 39..=61
                                    let mut found_y = None;
                                    for offset in 0..23 {
                                        let y = oy + ((start_y - oy + offset) % 23);
                                        if is_valid_spawn_pos(
                                            player_pos,
                                            all_players,
                                            world_spawn,
                                            ax,
                                            y,
                                            az,
                                        ) && is_valid_in_water_spot(
                                            BlockPos::new(ax, y, az),
                                            &mut get_block,
                                        ) {
                                            found_y = Some(y);
                                            break;
                                        }
                                    }
                                    if let Some(ay) = found_y {
                                        let pack_size = 2 + rng.next_usize(3); // 2..=4 (`StructureOceanMonument`)
                                        let mut mx = ax;
                                        let mut mz = az;
                                        let mut pack_spawned = 0usize;
                                        for step in 0..(pack_size * 2) {
                                            if pack_spawned >= pack_size
                                                || counts[MobCategory::Hostile.index()]
                                                    > hostile_cap
                                            {
                                                break;
                                            }
                                            if step > 0 {
                                                mx += rng.next_i32(6) - rng.next_i32(6);
                                                mz += rng.next_i32(6) - rng.next_i32(6);
                                            }
                                            if !(ox - 20..=ox + 20).contains(&mx)
                                                || !(oz - 20..=oz + 20).contains(&mz)
                                            {
                                                continue;
                                            }
                                            let pos = BlockPos::new(mx, ay, mz);
                                            if occupied.contains(&pos)
                                                || !is_valid_spawn_pos(
                                                    player_pos,
                                                    all_players,
                                                    world_spawn,
                                                    mx,
                                                    ay,
                                                    mz,
                                                )
                                            {
                                                continue;
                                            }
                                            // Exact vanilla `EntityGuardian.getCanSpawnHere` (`EntityGuardian.java:405`):
                                            // `(rand.nextInt(20) == 0 || !worldObj.canBlockSeeSky(pos))`!
                                            if is_valid_in_water_spot(pos, &mut get_block)
                                                && (rng.next_usize(20) == 0
                                                    || !can_block_see_sky(pos, &mut get_block))
                                            {
                                                occupied.push(pos);
                                                counts[MobCategory::Hostile.index()] += 1;
                                                pack_spawned += 1;
                                                spawned.push(NaturalSpawnCandidate {
                                                    mob_type: 68, // Guardian
                                                    x: mx as f64 + 0.5,
                                                    y: ay as f64,
                                                    z: mz as f64 + 0.5,
                                                });
                                            }
                                        }
                                        if pack_spawned > 0 {
                                            break;
                                        }
                                    }
                                    // Inside a monument, only Guardians may spawn.
                                    continue;
                                }
                            }
                        }
                    }
                    b
                } else {
                    wg_biomes::PLAINS
                };

                let is_jungle_ocelot_biome =
                    dimension == 0 && matches!(biome_id, wg_biomes::JUNGLE | wg_biomes::JUNGLE_HILLS | 149);
                let chunk_is_slime = dimension == 0
                    && is_slime_chunk(
                        ctx.world_seed.unwrap_or(0),
                        ax.div_euclid(16),
                        az.div_euclid(16),
                    );

                // Exact vanilla `SpawnerAnimals.getRandomChunkPosition` (`SpawnerAnimals.java:131-138`):
                // sample Y uniformly across `0..roundUp(height + 1, 16)` so deep caves (e.g. Y=11)
                // under surface players (Y=70) spawn mobs normally!
                let col_top = column_top_y(ax, az, &mut get_block);
                let max_search_y = if dimension == -1 {
                    127
                } else {
                    (((col_top + 1) + 15) & !15).clamp(16, 253)
                };
                let random_y = 1 + rng.next_i32(max_search_y.max(1));

                let found_ground = {
                    let mut best_y = None;
                    let base = random_y.clamp(1, 253);
                    for d in 0..=max_search_y {
                        let candidates = if d == 0 { [base, base] } else { [base - d, base + d] };
                        let count = if d == 0 { 1 } else { 2 };
                        for &y in &candidates[..count] {
                            if !(1..=253).contains(&y) {
                                continue;
                            }
                            if !is_valid_spawn_pos(player_pos, all_players, world_spawn, ax, y, az) {
                                continue;
                            }
                            let pos = BlockPos::new(ax, y, az);
                            if !is_valid_ground_spot(pos, None, &mut get_block) {
                                continue;
                            }
                            let (_, hlight) = get_hostile_light(pos, &mut get_block, &mut get_light);
                            let light_ok = match dimension {
                                -1 => true,
                                0 => {
                                    hlight <= 7
                                        || (y < 40 && chunk_is_slime)
                                        || (is_jungle_ocelot_biome && y >= 63)
                                }
                                _ => hlight <= 7,
                            };
                            if light_ok {
                                best_y = Some(y);
                                break;
                            }
                        }
                        if best_y.is_some() {
                            break;
                        }
                    }
                    best_y
                };

                // Jungle canopy fallback: Ocelots (98) can spawn on Grass (2) or Leaves (18/161) at y >= 63.
                let Some(ay) = found_ground else {
                    if is_jungle_ocelot_biome {
                        if let Some(oy) = find_ocelot_canopy_y(
                            ax,
                            player_y,
                            az,
                            48,
                            player_pos,
                            all_players,
                            world_spawn,
                            &mut get_block,
                        ) {
                            let table = biome_hostile_spawns(biome_id);
                            if pick_weighted(&mut rng, table) == 98 && rng.next_usize(3) != 0 {
                                let pos = BlockPos::new(ax, oy, az);
                                if !occupied.contains(&pos)
                                    && counts[MobCategory::Hostile.index()] <= hostile_cap
                                {
                                    occupied.push(pos);
                                    counts[MobCategory::Hostile.index()] += 1;
                                    spawned.push(NaturalSpawnCandidate {
                                        mob_type: 98, // Ocelot
                                        x: ax as f64 + 0.5,
                                        y: oy as f64,
                                        z: az as f64 + 0.5,
                                    });
                                    break;
                                }
                            }
                        }
                    }
                    continue;
                };

                let anchor = BlockPos::new(ax, ay, az);
                let (anchor_sky, anchor_hostile_light) =
                    get_hostile_light(anchor, &mut get_block, &mut get_light);
                let anchor_below_id = blocks::block_id(get_block(BlockPos::new(ax, ay - 1, az)));

                let in_witch_hut_anchor = dimension == 0
                    && ctx
                        .world_seed
                        .is_some_and(|seed| is_in_witch_hut(seed, anchor, &mut get_biome));
                let in_fortress_anchor = dimension == -1
                    && ctx
                        .world_seed
                        .is_some_and(|seed| is_in_nether_fortress_for_seed(seed, anchor));

                let (mob_type, max_pack_cap, is_slime_chunk_pack) = match dimension {
                    -1 => {
                        // Exact vanilla `ChunkProviderHell.java:376-389`:
                        // ONLY spawn Nether Fortress mobs inside the deterministic fortress bounding box!
                        let table = if in_fortress_anchor {
                            NETHER_FORTRESS
                        } else {
                            NETHER_OPEN
                        };
                        let picked = pick_weighted(&mut rng, table);
                        // Wither Skeletons (51) in Nether Fortresses require `EntityMob.isValidLightLevel()`.
                        if picked == 51 && anchor_hostile_light > (rng.next_usize(8) as u8) {
                            continue;
                        }
                        // Exact vanilla `EntityGhast.getCanSpawnHere()` (`EntityGhast.java:123`): `rand.nextInt(20) == 0`!
                        if picked == 56 && rng.next_usize(20) != 0 {
                            continue;
                        }
                        let cap = if picked == 56 { 1 } else { 4 }; // Ghast maxSpawnedInChunk = 1
                        (picked, cap, false)
                    }
                    1 => {
                        if anchor_hostile_light > (rng.next_usize(8) as u8) {
                            continue;
                        }
                        (pick_weighted(&mut rng, END_HOSTILES), 4, false)
                    }
                    _ => {
                        // Exact vanilla `ChunkProviderGenerate.java:441-443` + `MapGenScatteredFeature.java:24, 84-96`:
                        // inside a Witch Hut (`SwampHut`) bounding box, spawn ONLY Witches (`66`, pack 1..=1)!
                        if in_witch_hut_anchor {
                            if anchor_sky > (rng.next_usize(32) as u8)
                                || anchor_hostile_light > (rng.next_usize(8) as u8)
                            {
                                continue;
                            }
                            (66, 1, false)
                        } else {
                            let table = biome_hostile_spawns(biome_id);
                            if table.is_empty() {
                                continue;
                            }
                            let picked = pick_weighted(&mut rng, table);
                            match picked {
                                55 => {
                                    // Vanilla `EntitySlime.getCanSpawnHere`:
                                    // 1. Swamp (6/134): 50 < y < 70, rand.nextFloat() < 0.5,
                                    //    rand.nextFloat() < moonPhaseFactor, light <= rand.nextInt(8).
                                    let swamp_ok = matches!(biome_id, wg_biomes::SWAMPLAND | 134)
                                        && ay > 50
                                        && ay < 70
                                        && ctx.moon_phase_factor > 0.0
                                        && rng.next_f64() < 0.5
                                        && rng.next_f64() < (ctx.moon_phase_factor as f64)
                                        && anchor_hostile_light <= (rng.next_usize(8) as u8);
                                    // 2. Slime chunk: y < 40, is_slime_chunk, rand.nextInt(10) == 0, ANY light!
                                    let chunk_ok = ay < 40
                                        && chunk_is_slime
                                        && rng.next_usize(10) == 0;
                                    if chunk_ok {
                                        (55, 4, true)
                                    } else if swamp_ok {
                                        (55, 4, false)
                                    } else {
                                        continue;
                                    }
                                }
                                98 => {
                                    // Vanilla `EntityOcelot.getCanSpawnHere` + `isNotColliding`:
                                    // y >= 63, grass/leaves below, `rand.nextInt(3) != 0`, any light, pack size 1.
                                    if ay >= 63
                                        && matches!(anchor_below_id, 2 | 18 | 161)
                                        && rng.next_usize(3) != 0
                                    {
                                        (98, 1, false)
                                    } else {
                                        continue;
                                    }
                                }
                                _ => {
                                    // Exact vanilla `EntityMob.isValidLightLevel()` (`EntityMob.java:112-127`):
                                    // `sky_light <= rand.nextInt(32)` AND `hostile_light <= rand.nextInt(8)`!
                                    if anchor_sky > (rng.next_usize(32) as u8)
                                        || anchor_hostile_light > (rng.next_usize(8) as u8)
                                    {
                                        continue;
                                    }
                                    (picked, 4, false)
                                }
                            }
                        }
                    }
                };

                let pack_size = (1 + rng.next_usize(4)).min(max_pack_cap);
                let mut mx = ax;
                let mut my = ay;
                let mut mz = az;
                let mut pack_spawned = 0usize;

                for step in 0..(pack_size * 2) {
                    if pack_spawned >= pack_size
                        || counts[MobCategory::Hostile.index()] > hostile_cap
                    {
                        break;
                    }
                    if step > 0 {
                        mx += rng.next_i32(6) - rng.next_i32(6);
                        mz += rng.next_i32(6) - rng.next_i32(6);
                        let mut ny_found = None;
                        for d in 0..=3 {
                            let cands = if d == 0 { [my, my] } else { [my - d, my + d] };
                            let cnt = if d == 0 { 1 } else { 2 };
                            for &y in &cands[..cnt] {
                                if !(1..=253).contains(&y)
                                    || !is_valid_spawn_pos(player_pos, all_players, world_spawn, mx, y, mz)
                                {
                                    continue;
                                }
                                let block_pos = BlockPos::new(mx, y, mz);
                                if !is_valid_ground_spot(block_pos, None, &mut get_block) {
                                    continue;
                                }
                                let (_, hl) = get_hostile_light(block_pos, &mut get_block, &mut get_light);
                                let ok = match (dimension, mob_type) {
                                    (-1, 51) => hl <= 7,
                                    (-1, _) => true,
                                    (0, 55) if is_slime_chunk_pack => true,
                                    (0, 98) => true,
                                    _ => hl <= 7,
                                };
                                if ok {
                                    ny_found = Some(y);
                                    break;
                                }
                            }
                            if ny_found.is_some() {
                                break;
                            }
                        }
                        if let Some(ny) = ny_found {
                            my = ny;
                        } else {
                            continue;
                        }
                    }
                    let pos = BlockPos::new(mx, my, mz);
                    if occupied.contains(&pos)
                        || !is_valid_spawn_pos(player_pos, all_players, world_spawn, mx, my, mz)
                    {
                        continue;
                    }
                    if dimension == -1 && in_fortress_anchor {
                        if !ctx
                            .world_seed
                            .is_some_and(|seed| is_in_nether_fortress_for_seed(seed, pos))
                        {
                            continue;
                        }
                    }
                    if dimension == 0 {
                        let member_biome = get_biome(mx, mz);
                        if biome_hostile_spawns(member_biome).is_empty() {
                            continue;
                        }
                        if in_witch_hut_anchor
                            && !ctx
                                .world_seed
                                .is_some_and(|seed| is_in_witch_hut(seed, pos, &mut get_biome))
                        {
                            continue;
                        }
                        if mob_type == 55 {
                            let seed = ctx.world_seed.unwrap_or(0);
                            if is_slime_chunk_pack {
                                if my >= 40
                                    || !is_slime_chunk(
                                        seed,
                                        mx.div_euclid(16),
                                        mz.div_euclid(16),
                                    )
                                {
                                    continue;
                                }
                            } else if !matches!(member_biome, wg_biomes::SWAMPLAND | 134)
                                || !(51..=69).contains(&my)
                                || ctx.moon_phase_factor <= 0.0
                            {
                                continue;
                            }
                        } else if mob_type == 98 {
                            if !is_valid_ocelot_spot(pos, &mut get_block) {
                                continue;
                            }
                        }
                    }
                    let spot_ok = if dimension == 0 && mob_type == 98 {
                        is_valid_ocelot_spot(pos, &mut get_block)
                    } else {
                        is_valid_ground_spot(pos, None, &mut get_block)
                    };
                    let (pos_sky, pos_hlight) =
                        get_hostile_light(pos, &mut get_block, &mut get_light);
                    let member_light_ok = match (dimension, mob_type) {
                        (-1, 51) => step == 0 || pos_hlight <= (rng.next_usize(8) as u8),
                        (-1, _) => true,
                        (0, 55) if is_slime_chunk_pack => true,
                        (0, 98) => true,
                        (1, _) => step == 0 || pos_hlight <= (rng.next_usize(8) as u8),
                        _ => {
                            step == 0
                                || (pos_sky <= (rng.next_usize(32) as u8)
                                    && pos_hlight <= (rng.next_usize(8) as u8))
                        }
                    };
                    if spot_ok
                        && has_mob_vertical_clearance(pos, dimension, mob_type, &mut get_block)
                        && member_light_ok
                    {
                        occupied.push(pos);
                        counts[MobCategory::Hostile.index()] += 1;
                        pack_spawned += 1;
                        spawned.push(NaturalSpawnCandidate {
                            mob_type,
                            x: mx as f64 + 0.5,
                            y: my as f64,
                            z: mz as f64 + 0.5,
                        });
                    }
                }
                if pack_spawned > 0 {
                    break;
                }
            }
        }
    }

    // --- 2. Overworld passive spawns (Grass / Mycelium, light >= 9, 400-tick `spawn_animals`) ---
    if dimension == 0 && ctx.spawn_animals && counts[MobCategory::Passive.index()] <= passive_cap {
        for _attempt in 0..16 {
            let (ax, az) = sample_ring_xz(&mut rng, player_pos);
            let biome_id = get_biome(ax, az);
            let table = biome_passive_spawns(biome_id);
            if table.is_empty() {
                continue;
            }
            let is_mushroom = matches!(
                biome_id,
                wg_biomes::MUSHROOM_ISLAND | wg_biomes::MUSHROOM_ISLAND_SHORE
            );
            let req_ground = if is_mushroom { Some(110u16) } else { Some(2u16) };

            let Some(ay) = find_ground_y(
                ax,
                player_y,
                az,
                48,
                req_ground,
                |_, l| l >= 9,
                player_pos,
                all_players,
                world_spawn,
                &mut get_block,
                &mut get_light,
            ) else {
                continue;
            };

            let mob_type = pick_weighted(&mut rng, table);
            let pack_size = if mob_type == 96 {
                4 + rng.next_usize(5) // Mooshroom: 4..=8 (`BiomeGenMushroomIsland`)
            } else {
                1 + rng.next_usize(4) // 1..=4
            };
            let mut mx = ax;
            let mut my = ay;
            let mut mz = az;
            let mut pack_spawned = 0usize;

            for step in 0..(pack_size * 2) {
                if pack_spawned >= pack_size
                    || counts[MobCategory::Passive.index()] > passive_cap
                {
                    break;
                }
                if step > 0 {
                    mx += rng.next_i32(6) - rng.next_i32(6);
                    mz += rng.next_i32(6) - rng.next_i32(6);
                    if let Some(ny) = find_ground_y(
                        mx,
                        my,
                        mz,
                        3,
                        req_ground,
                        |_, l| l >= 9,
                        player_pos,
                        all_players,
                        world_spawn,
                        &mut get_block,
                        &mut get_light,
                    ) {
                        my = ny;
                    } else {
                        continue;
                    }
                }
                let pos = BlockPos::new(mx, my, mz);
                if occupied.contains(&pos)
                    || !is_valid_spawn_pos(player_pos, all_players, world_spawn, mx, my, mz)
                {
                    continue;
                }
                let member_biome = get_biome(mx, mz);
                if !biome_passive_spawns(member_biome)
                    .iter()
                    .any(|&(id, _)| id == mob_type)
                {
                    continue;
                }
                if is_valid_ground_spot(pos, req_ground, &mut get_block) && get_light(pos) >= 9 {
                    occupied.push(pos);
                    counts[MobCategory::Passive.index()] += 1;
                    pack_spawned += 1;
                    spawned.push(NaturalSpawnCandidate {
                        mob_type,
                        x: mx as f64 + 0.5,
                        y: my as f64,
                        z: mz as f64 + 0.5,
                    });
                }
            }
            if pack_spawned > 0 {
                break;
            }
        }
    }

    // --- 3. Overworld water spawns (Squid 94, y = 45..=62; empty in Mushroom Island) ---
    if dimension == 0 && counts[MobCategory::Water.index()] <= water_cap {
        for _attempt in 0..16 {
            let (ax, az) = sample_ring_xz(&mut rng, player_pos);
            if matches!(
                get_biome(ax, az),
                wg_biomes::MUSHROOM_ISLAND | wg_biomes::MUSHROOM_ISLAND_SHORE
            ) {
                continue;
            }
            let start_y = 45 + rng.next_i32(18); // 45..=62
            let mut found_y = None;
            let mut surface_fallback_y = None;
            for offset in 0..18 {
                let y = 45 + ((start_y - 45 + offset) % 18);
                let cand_pos = BlockPos::new(ax, y, az);
                if is_valid_spawn_pos(player_pos, all_players, world_spawn, ax, y, az)
                    && is_valid_water_spot(cand_pos, &mut get_block)
                {
                    // Prefer submerged water blocks (with water directly above) so squids never spawn
                    // poking halfway out of the water surface when deeper water is available!
                    if is_water_block(get_block(BlockPos::new(ax, y + 1, az))) {
                        found_y = Some(y);
                        break;
                    }
                    if surface_fallback_y.is_none() {
                        surface_fallback_y = Some(y);
                    }
                }
            }
            let Some(ay) = found_y.or(surface_fallback_y) else {
                continue;
            };

            let pack_size = 1 + rng.next_usize(4); // 1..=4
            let mut mx = ax;
            let mut mz = az;
            let mut pack_spawned = 0usize;

            for step in 0..(pack_size * 2) {
                if pack_spawned >= pack_size || counts[MobCategory::Water.index()] > water_cap {
                    break;
                }
                if step > 0 {
                    mx += rng.next_i32(6) - rng.next_i32(6);
                    mz += rng.next_i32(6) - rng.next_i32(6);
                }
                if matches!(
                    get_biome(mx, mz),
                    wg_biomes::MUSHROOM_ISLAND | wg_biomes::MUSHROOM_ISLAND_SHORE
                ) {
                    continue;
                }
                let pos = BlockPos::new(mx, ay, mz);
                if occupied.contains(&pos)
                    || !is_valid_spawn_pos(player_pos, all_players, world_spawn, mx, ay, mz)
                {
                    continue;
                }
                if is_valid_water_spot(pos, &mut get_block) {
                    occupied.push(pos);
                    counts[MobCategory::Water.index()] += 1;
                    pack_spawned += 1;
                    spawned.push(NaturalSpawnCandidate {
                        mob_type: 94, // Squid
                        x: mx as f64 + 0.5,
                        y: ay as f64,
                        z: mz as f64 + 0.5,
                    });
                }
            }
            if pack_spawned > 0 {
                break;
            }
        }
    }

    // --- 4. Overworld underground ambient spawns (Bat 65, y < 63, light <= 4) ---
    // Note: `BiomeGenMushroomIsland` does NOT clear `spawnableCaveCreatureList`, so Bats still spawn!
    if dimension == 0 && counts[MobCategory::Ambient.index()] <= ambient_cap {
        for _attempt in 0..8 {
            let (ax, az) = sample_ring_xz(&mut rng, player_pos);
            let ay = 8 + rng.next_i32(55); // 8..=62
            if !is_valid_spawn_pos(player_pos, all_players, world_spawn, ax, ay, az) {
                continue;
            }
            let pos = BlockPos::new(ax, ay, az);
            if occupied.contains(&pos) {
                continue;
            }
            if is_spawn_air_clear(get_block(pos)) && get_light(pos) <= 4 {
                occupied.push(pos);
                spawned.push(NaturalSpawnCandidate {
                    mob_type: 65, // Bat
                    x: ax as f64 + 0.5,
                    y: ay as f64,
                    z: az as f64 + 0.5,
                });
                break;
            }
        }
    }

    spawned
}
