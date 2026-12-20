//! 1-to-1 vanilla Minecraft 1.8.9 world events (`S28PacketEffect` / `RenderGlobal.playAuxSFX` /
//! `RenderGlobal.broadcastSound`) decoder.
//!
//! Decodes every vanilla 1.8.9 world event ID (`1000..=1022` and `2000..=2005`) into structured
//! [`WorldEventOutput`] containing [`WorldSoundCue`] and [`WorldParticleCue`] entries ready to be
//! forwarded to the audio and particle subsystems.
//!
//! Reference decompiled vanilla 1.8.9 sources:
//! - `net.minecraft.network.play.server.S28PacketEffect`
//! - `net.minecraft.client.network.NetHandlerPlayClient.handleEffect`
//! - `net.minecraft.client.renderer.RenderGlobal.broadcastSound` (lines 1889-1914)
//! - `net.minecraft.client.renderer.RenderGlobal.playAuxSFX` (lines 1917-2118)
//! - `net.minecraft.client.renderer.RenderGlobal.playRecord` (lines 1798-1815)
//! - `net.minecraft.client.particle.EffectRenderer.addBlockDestroyEffects` (lines 304-323)
//! - `net.minecraft.block.Block` (`SoundType`, `getStateId`, `registerBlocks`)
//! - `net.minecraft.item.ItemDye.spawnBonemealParticles` (lines 99-123)
//! - `net.minecraft.item.ItemPotion` / `net.minecraft.potion.PotionHelper` / `net.minecraft.potion.Potion`
//! - `net.minecraft.item.ItemRecord` / `net.minecraft.item.Item` (records `2256..=2267`)

use std::f64::consts::{PI, TAU};

/// Vanilla 1.8.9 `S28PacketEffect` (`playAuxSFX` / `broadcastSound`) world event IDs.
pub mod event_ids {
    /// Dispenser dispenses item (`random.click`, volume `1.0`, pitch `1.0`).
    pub const DISPENSER_DISPENSE: i32 = 1000;
    /// Dispenser fails to dispense (`random.click`, volume `1.0`, pitch `1.2`).
    pub const DISPENSER_FAIL: i32 = 1001;
    /// Dispenser shoots projectile (`random.bow`, volume `1.0`, pitch `1.2`).
    pub const DISPENSER_SHOOT: i32 = 1002;
    /// Door / trapdoor / fence gate open (`random.door_open`, volume `1.0`, pitch `0.9..1.0`).
    pub const DOOR_OPEN: i32 = 1003;
    /// Fire / lava hiss extinguish (`random.fizz`, volume `0.5`, pitch `2.6 + (r1 - r2) * 0.8`).
    pub const FIRE_EXTINGUISH: i32 = 1004;
    /// Jukebox play/stop music disc (`data` in `2256..=2267` plays `records.*`; anything else stops).
    pub const PLAY_RECORD: i32 = 1005;
    /// Door / trapdoor / fence gate close (`random.door_close`, volume `1.0`, pitch `0.9..1.0`).
    pub const DOOR_CLOSE: i32 = 1006;
    /// Ghast charge warning (`mob.ghast.charge`, volume `10.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const GHAST_WARN: i32 = 1007;
    /// Ghast fireball shoot (`mob.ghast.fireball`, volume `10.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const GHAST_SHOOT: i32 = 1008;
    /// Blaze / quiet fireball shoot (`mob.ghast.fireball`, volume `2.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const BLAZE_SHOOT: i32 = 1009;
    /// Zombie bangs on wooden door (`mob.zombie.wood`, volume `2.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const ZOMBIE_ATTACK_WOOD_DOOR: i32 = 1010;
    /// Zombie bangs on iron door (`mob.zombie.metal`, volume `2.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const ZOMBIE_ATTACK_IRON_DOOR: i32 = 1011;
    /// Zombie breaks wooden door (`mob.zombie.woodbreak`, volume `2.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const ZOMBIE_BREAK_WOOD_DOOR: i32 = 1012;
    /// Wither spawn server-wide directional sound (`mob.wither.spawn`, volume `1.0`, pitch `1.0`).
    pub const WITHER_SPAWN: i32 = 1013;
    /// Wither skull shoot (`mob.wither.shoot`, volume `2.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const WITHER_SHOOT: i32 = 1014;
    /// Bat takeoff (`mob.bat.takeoff`, volume `0.05`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const BAT_TAKEOFF: i32 = 1015;
    /// Zombie infects villager (`mob.zombie.infect`, volume `2.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const ZOMBIE_INFECT: i32 = 1016;
    /// Zombie villager cured (`mob.zombie.unfect`, volume `2.0`, pitch `1.0 + (r1 - r2) * 0.2`).
    pub const ZOMBIE_CURE: i32 = 1017;
    /// Ender dragon death server-wide directional sound (`mob.enderdragon.end`, volume `5.0`, pitch `1.0`).
    pub const ENDER_DRAGON_DEATH: i32 = 1018;
    /// Anvil destroyed (`random.anvil_break`, volume `1.0`, pitch `0.9..1.0`).
    pub const ANVIL_DESTROY: i32 = 1020;
    /// Anvil used (`random.anvil_use`, volume `1.0`, pitch `0.9..1.0`).
    pub const ANVIL_USE: i32 = 1021;
    /// Anvil lands (`random.anvil_land`, volume `0.3`, pitch `0.9..1.0`).
    pub const ANVIL_LAND: i32 = 1022;

    /// Dispenser directional smoke burst (10 `SmokeNormal` particles along facing `data` in `0..=8`).
    pub const DISPENSER_SMOKE: i32 = 2000;
    /// Block break sound + 4x4x4 (64) `BlockCrack` debris particles (`data = block_id | (meta << 12)`).
    pub const BLOCK_BREAK: i32 = 2001;
    /// Splash potion shatter (`game.potion.smash` + 8 `ItemCrack` + 100 colored `Spell`/`SpellInstant`).
    pub const SPLASH_POTION: i32 = 2002;
    /// Eye of Ender shatter (8 `ItemCrack` + dual-speed `Portal` particle ring).
    pub const EYE_OF_ENDER_SHATTER: i32 = 2003;
    /// Mob spawner puff (20 `SmokeNormal` + 20 `Flame` particles).
    pub const MOB_SPAWNER_FLAMES: i32 = 2004;
    /// Bonemeal growth sparkles (`VillagerHappy`; count = `data` if `data != 0` else `15`).
    pub const BONEMEAL_PARTICLES: i32 = 2005;
}

/// Vanilla 1.8.9 numeric item ID for `Items.potionitem` (`Item.java:660`).
pub const ITEM_ID_POTION: i32 = 373;

/// Vanilla 1.8.9 numeric item ID for `Items.ender_eye` (`Item.java:685`).
pub const ITEM_ID_ENDER_EYE: i32 = 381;

/// First vanilla 1.8.9 music disc item ID (`record_13`).
pub const RECORD_ITEM_ID_MIN: i32 = 2256;

/// Last vanilla 1.8.9 music disc item ID (`record_wait`).
pub const RECORD_ITEM_ID_MAX: i32 = 2267;

/// Highest registered vanilla 1.8.9 block ID (`197` = `dark_oak_door`).
pub const MAX_VANILLA_BLOCK_ID: u16 = 197;

/// Vanilla fallback potion liquid color when no potion effects apply (`PotionHelper.java:81`).
pub const DEFAULT_POTION_COLOR: u32 = 3_694_022; // 0x385DC6

/// Safety upper bound on bonemeal particle count from untrusted server packets.
const MAX_BONEMEAL_PARTICLES: usize = 1024;

// ============================================================================
// Java-Compatible Deterministic PRNG (`java.util.Random`)
// ============================================================================

/// Exact `java.util.Random` 48-bit LCG + Polar Marsaglia `nextGaussian()` backed by
/// [`valkyria_core::JavaRandom`], matching vanilla 1.8.9 `World.rand` / `Item.itemRand`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldEventRng(valkyria_core::JavaRandom);

impl WorldEventRng {
    /// Creates a new PRNG initialized with the exact `java.util.Random(long seed)` scramble.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self(valkyria_core::JavaRandom::from_u64(seed))
    }

    /// Exact `java.util.Random.nextFloat()` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_float(&mut self) -> f32 {
        self.0.next_float()
    }

    /// Exact `java.util.Random.nextDouble()` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_double(&mut self) -> f64 {
        self.0.next_double()
    }

    /// Exact `java.util.Random.nextGaussian()` (Polar Marsaglia, mean `0.0`, std dev `1.0`).
    #[inline]
    pub fn next_gaussian(&mut self) -> f64 {
        self.0.next_gaussian()
    }
}

impl Default for WorldEventRng {
    fn default() -> Self {
        Self::new(0x189_CAFE_BABEu64)
    }
}

// ============================================================================
// Output Types
// ============================================================================

/// Combined decoded output of a vanilla 1.8.9 `S28PacketEffect` (`playAuxSFX` / `broadcastSound`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldEventOutput {
    pub sounds: Vec<WorldSoundCue>,
    pub particles: Vec<WorldParticleCue>,
}

/// Semantic kind of a decoded [`WorldSoundCue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCueKind {
    /// Standard 3D positioned world sound (`WorldClient.playSoundAtPos` / `PositionedSoundRecord`).
    Positioned,
    /// Server-wide directional broadcast sound (`RenderGlobal.broadcastSound`: `1013`, `1018`).
    Broadcast,
    /// Start playing a jukebox music disc (`1005` with `data` in `2256..=2267`).
    /// Callers should stop any active record at `block_pos` first and show `desc_key` on the HUD.
    PlayRecord {
        block_pos: [i32; 3],
        record_item_id: i32,
        desc_key: &'static str,
    },
    /// Stop any jukebox music disc currently playing at `block_pos` (`1005` with non-record `data`).
    StopRecord { block_pos: [i32; 3] },
}

/// A structured sound cue decoded from `S28PacketEffect`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldSoundCue {
    /// Vanilla 1.8.9 sound resource name (e.g. `"random.click"`, `"records.cat"`, `"dig.stone"`).
    /// Empty (`""`) for [`SoundCueKind::StopRecord`].
    pub sound: &'static str,
    /// World coordinates `(x, y, z)` where the sound originates.
    pub pos: [f64; 3],
    /// Vanilla volume parameter.
    pub volume: f32,
    /// Vanilla pitch / frequency parameter.
    pub pitch: f32,
    /// Distance-delay flag (`WorldClient.playSound(..., distanceDelay)`; always `false` in S28).
    pub distance_delay: bool,
    /// Semantic sound cue action.
    pub kind: SoundCueKind,
}

/// Vanilla 1.8.9 `EnumParticleTypes` variants emitted by `RenderGlobal.playAuxSFX`.
///
/// Discriminant values match `EnumParticleTypes.getParticleID()` (`0..=41`) 1-to-1.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorldParticleType {
    /// `EnumParticleTypes.SMOKE_NORMAL` (`11`, `"smoke"`).
    SmokeNormal = 11,
    /// `EnumParticleTypes.SPELL` (`13`, `"spell"`).
    Spell = 13,
    /// `EnumParticleTypes.SPELL_INSTANT` (`14`, `"instantSpell"`).
    SpellInstant = 14,
    /// `EnumParticleTypes.VILLAGER_HAPPY` (`21`, `"happyVillager"`).
    VillagerHappy = 21,
    /// `EnumParticleTypes.PORTAL` (`24`, `"portal"`).
    Portal = 24,
    /// `EnumParticleTypes.FLAME` (`26`, `"flame"`).
    Flame = 26,
    /// `EnumParticleTypes.ITEM_CRACK` (`36`, `"iconcrack_"`).
    ItemCrack = 36,
    /// `EnumParticleTypes.BLOCK_CRACK` (`37`, `"blockcrack_"`).
    BlockCrack = 37,
}

impl WorldParticleType {
    /// Vanilla 1.8.9 `EnumParticleTypes.getParticleID()`.
    #[inline]
    pub const fn wire_id(self) -> u8 {
        self as u8
    }

    /// Vanilla 1.8.9 `EnumParticleTypes.getParticleName()`.
    #[inline]
    pub const fn vanilla_name(self) -> &'static str {
        match self {
            Self::SmokeNormal => "smoke",
            Self::Spell => "spell",
            Self::SpellInstant => "instantSpell",
            Self::VillagerHappy => "happyVillager",
            Self::Portal => "portal",
            Self::Flame => "flame",
            Self::ItemCrack => "iconcrack_",
            Self::BlockCrack => "blockcrack_",
        }
    }

    /// Vanilla 1.8.9 `EnumParticleTypes.getShouldIgnoreRange()` (false for all `playAuxSFX` types).
    #[inline]
    pub const fn ignore_range(self) -> bool {
        false
    }
}

/// A structured particle cue decoded from `RenderGlobal.playAuxSFX`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldParticleCue {
    /// Exact vanilla 1.8.9 particle type.
    pub kind: WorldParticleType,
    /// Spawn position `(x, y, z)` in world space.
    pub pos: [f64; 3],
    /// Initial velocity `(vx, vy, vz)` passed to `spawnParticle` / `EntityDiggingFX`.
    pub velocity: [f64; 3],
    /// Optional explicit RGB tint (`[0.0..=1.0]`), set for `2002` splash potion spell particles
    /// (`EntityFX.setRBGColorF(r * shade, g * shade, b * shade)`).
    pub color_rgb: Option<[f32; 3]>,
    /// Post-spawn velocity multiplier (`1.0` normally; `(float)radius` for `2002` spell particles
    /// matching `EntityFX.multiplyVelocity((float)var45)`).
    pub velocity_multiplier: f32,
    /// Extra integer particle arguments matching `EnumParticleTypes`:
    /// - `BlockCrack`: `[block_state_id, 0]` where `block_state_id = block_id | (meta << 12)`
    /// - `ItemCrack`: `[item_id, item_meta]`
    /// - Others: `[0, 0]`
    pub data: [i32; 2],
    /// Vanilla `shouldIgnoreRange` flag (`EnumParticleTypes.getShouldIgnoreRange()`).
    pub ignore_range: bool,
}

impl WorldParticleCue {
    #[inline]
    fn simple(kind: WorldParticleType, pos: [f64; 3], velocity: [f64; 3]) -> Self {
        Self {
            kind,
            pos,
            velocity,
            color_rgb: None,
            velocity_multiplier: 1.0,
            data: [0, 0],
            ignore_range: kind.ignore_range(),
        }
    }
}

/// Optional world/camera context passed into [`handle_s28_effect`] / [`play_aux_sfx`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldEventContext {
    /// Current render-view entity position `(x, y, z)`, used by `broadcastSound` (`1013`, `1018`)
    /// to place the sound `2.0` blocks from the viewer in the direction of the event block.
    /// If `None`, the event's block center `(x + 0.5, y + 0.5, z + 0.5)` is used.
    pub viewer_pos: Option<[f64; 3]>,
    /// Whether the target block at `pos` has `Material.air` (used by `2005` bonemeal;
    /// if `true`, vanilla emits no particles).
    pub target_block_is_air: bool,
    /// `Block.getBlockBoundsMaxY()` for the target block at `pos` (used by `2005` bonemeal;
    /// defaults to `1.0`).
    pub target_block_max_y: f64,
}

impl Default for WorldEventContext {
    fn default() -> Self {
        Self {
            viewer_pos: None,
            target_block_is_air: false,
            target_block_max_y: 1.0,
        }
    }
}

// ============================================================================
// Music Disc Records (`1005`, `Item.java:752-763`, `ItemRecord.java`)
// ============================================================================

/// Metadata for a vanilla 1.8.9 music disc (`ItemRecord`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordInfo {
    /// Vanilla numeric item ID (`2256..=2267`).
    pub item_id: i32,
    /// Record suffix (`ItemRecord.recordName`, e.g. `"cat"`).
    pub record_name: &'static str,
    /// Vanilla sound event name (`"records." + recordName`, e.g. `"records.cat"`).
    pub sound: &'static str,
    /// Vanilla localization key (`"item.record." + recordName + ".desc"`).
    pub desc_key: &'static str,
}

/// All 12 vanilla 1.8.9 music discs registered in `Item.java:752-763`.
pub const VANILLA_RECORDS: [RecordInfo; 12] = [
    RecordInfo { item_id: 2256, record_name: "13", sound: "records.13", desc_key: "item.record.13.desc" },
    RecordInfo { item_id: 2257, record_name: "cat", sound: "records.cat", desc_key: "item.record.cat.desc" },
    RecordInfo { item_id: 2258, record_name: "blocks", sound: "records.blocks", desc_key: "item.record.blocks.desc" },
    RecordInfo { item_id: 2259, record_name: "chirp", sound: "records.chirp", desc_key: "item.record.chirp.desc" },
    RecordInfo { item_id: 2260, record_name: "far", sound: "records.far", desc_key: "item.record.far.desc" },
    RecordInfo { item_id: 2261, record_name: "mall", sound: "records.mall", desc_key: "item.record.mall.desc" },
    RecordInfo { item_id: 2262, record_name: "mellohi", sound: "records.mellohi", desc_key: "item.record.mellohi.desc" },
    RecordInfo { item_id: 2263, record_name: "stal", sound: "records.stal", desc_key: "item.record.stal.desc" },
    RecordInfo { item_id: 2264, record_name: "strad", sound: "records.strad", desc_key: "item.record.strad.desc" },
    RecordInfo { item_id: 2265, record_name: "ward", sound: "records.ward", desc_key: "item.record.ward.desc" },
    RecordInfo { item_id: 2266, record_name: "11", sound: "records.11", desc_key: "item.record.11.desc" },
    RecordInfo { item_id: 2267, record_name: "wait", sound: "records.wait", desc_key: "item.record.wait.desc" },
];

/// Looks up the vanilla 1.8.9 music disc for an item ID (`2256..=2267`).
#[inline]
pub const fn record_for_item_id(item_id: i32) -> Option<RecordInfo> {
    if item_id >= RECORD_ITEM_ID_MIN && item_id <= RECORD_ITEM_ID_MAX {
        Some(VANILLA_RECORDS[(item_id - RECORD_ITEM_ID_MIN) as usize])
    } else {
        None
    }
}

// ============================================================================
// Block Sound Types & Block State Decoding (`2001`, `Block.java`)
// ============================================================================

/// Vanilla 1.8.9 `Block.SoundType` variants (`Block.java:40-92`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockSoundType {
    Stone,
    Wood,
    Gravel,
    Grass,
    Piston,
    Metal,
    Glass,
    Cloth,
    Sand,
    Snow,
    Ladder,
    Anvil,
    Slime,
}

impl BlockSoundType {
    /// Vanilla `Block.SoundType.getBreakSound()`.
    #[inline]
    pub const fn break_sound(self) -> &'static str {
        match self {
            Self::Stone | Self::Piston | Self::Metal | Self::Anvil => "dig.stone",
            Self::Wood | Self::Ladder => "dig.wood",
            Self::Gravel => "dig.gravel",
            Self::Grass => "dig.grass",
            Self::Glass => "dig.glass",
            Self::Cloth => "dig.cloth",
            Self::Sand => "dig.sand",
            Self::Snow => "dig.snow",
            Self::Slime => "mob.slime.big",
        }
    }

    /// Vanilla `Block.SoundType.getStepSound()` (`Block.java:45-91`).
    #[inline]
    pub const fn step_sound(self) -> &'static str {
        match self {
            Self::Stone | Self::Piston | Self::Metal | Self::Glass | Self::Anvil => "step.stone",
            Self::Wood => "step.wood",
            Self::Ladder => "step.ladder",
            Self::Gravel => "step.gravel",
            Self::Grass => "step.grass",
            Self::Cloth => "step.cloth",
            Self::Sand => "step.sand",
            Self::Snow => "step.snow",
            Self::Slime => "mob.slime.small",
        }
    }

    /// Vanilla `Block.SoundType.getVolume()`.
    #[inline]
    pub const fn volume(self) -> f32 {
        match self {
            Self::Anvil => 0.3,
            _ => 1.0,
        }
    }

    /// Vanilla `Block.SoundType.getFrequency()`.
    #[inline]
    pub const fn frequency(self) -> f32 {
        match self {
            Self::Metal => 1.5,
            _ => 1.0,
        }
    }

    /// Exact volume played by `RenderGlobal.playAuxSFX` case `2001`: `(volume + 1.0) / 2.0`.
    #[inline]
    pub const fn break_event_volume(self) -> f32 {
        (self.volume() + 1.0) / 2.0
    }

    /// Exact pitch played by `RenderGlobal.playAuxSFX` case `2001`: `frequency * 0.8`.
    #[inline]
    pub const fn break_event_pitch(self) -> f32 {
        self.frequency() * 0.8
    }
}

/// Decodes a vanilla 1.8.9 `Block.getStateId()` integer (`S28` event `2001` `data`) into
/// `(block_id, metadata)`.
///
/// Exact vanilla layout (`Block.java:122-135`, `RenderGlobal.java:2003, 2019`):
/// - `block_id = data & 4095` (lower 12 bits)
/// - `metadata = (data >> 12) & 15` (upper 4 bits)
#[inline]
pub const fn decode_block_state_id(data: i32) -> (u16, u8) {
    let block_id = (data & 4095) as u16;
    let meta = ((data >> 12) & 0x0F) as u8;
    (block_id, meta)
}

/// Encodes `(block_id, metadata)` into the vanilla 1.8.9 `Block.getStateId()` layout
/// (`block_id | (meta << 12)`) used by `S28` event `2001` and `BlockCrack` particles.
#[inline]
pub const fn encode_block_state_id(block_id: u16, meta: u8) -> i32 {
    ((block_id as i32) & 4095) | (((meta & 0x0F) as i32) << 12)
}

/// Converts a `S28` event `2001` `data` integer (`block_id | (meta << 12)`) into the
/// `ExtendedBlockStorage` chunk block-state encoding (`(block_id << 4) | meta`).
#[cfg(test)]
#[inline]
const fn chunk_block_state_from_event_data(data: i32) -> u16 {
    let (block_id, meta) = decode_block_state_id(data);
    (block_id << 4) | (meta as u16)
}

/// Returns the exact vanilla 1.8.9 `Block.stepSound` for a numeric block ID (`0..=197`),
/// or `None` for Air (`0`) and unregistered block IDs (`> 197`, which vanilla maps to `Blocks.air`).
///
/// Verified 1-to-1 against `Block.registerBlocks()` (`Block.java:826-1448`) and all subclass
/// constructors (`BlockLog`, `BlockLeaves`, `BlockCrops`, `BlockDoublePlant`,
/// `BlockDaylightDetector`, `BlockPistonBase`, `BlockPistonExtension`, `BlockStairs`, `BlockWall`).
pub const fn block_sound_type(block_id: u16) -> Option<BlockSoundType> {
    if block_id == 0 || block_id > MAX_VANILLA_BLOCK_ID {
        return None;
    }
    let sound = match block_id {
        // Grass
        2 | 6 | 18 | 19 | 31 | 32 | 37..=40 | 46 | 59 | 83 | 106 | 110 | 111 | 141 | 142 | 161
        | 170 | 175 => BlockSoundType::Grass,

        // Gravel (includes dirt, gravel, farmland, clay)
        3 | 13 | 60 | 82 => BlockSoundType::Gravel,

        // Sand (includes sand, soul sand)
        12 | 88 => BlockSoundType::Sand,

        // Wood (includes planks, logs, beds, chests, signs, wooden doors/fences/gates/stairs/slabs,
        // torches, repeaters/comparators, weighted pressure plates, banners, daylight detectors)
        5 | 17 | 26 | 47 | 50 | 53 | 54 | 58 | 63 | 64 | 68 | 69 | 72 | 75 | 76 | 85 | 86 | 91
        | 93 | 94 | 96 | 99 | 100 | 103..=105 | 107 | 125..=127 | 134..=136 | 143 | 146..=151
        | 162..=164 | 176..=178 | 183..=197 => BlockSoundType::Wood,

        // Ladder (break sound is "dig.wood", step sound is "step.ladder")
        65 => BlockSoundType::Ladder,

        // Glass (glass, ice, glowstone, portal, stained glass, panes, end portal frame,
        // redstone lamps, sea lantern, packed ice)
        20 | 79 | 89 | 90 | 95 | 102 | 120 | 123 | 124 | 160 | 169 | 174 => BlockSoundType::Glass,

        // Metal (rails, gold/iron/diamond/emerald/redstone blocks, spawner, iron door/bars/trapdoor, hopper)
        27 | 28 | 41 | 42 | 52 | 57 | 66 | 71 | 101 | 133 | 152 | 154 | 157 | 167 => {
            BlockSoundType::Metal
        }

        // Cloth (wool, fire, cactus, cake, carpet)
        35 | 51 | 81 | 92 | 171 => BlockSoundType::Cloth,

        // Snow
        78 | 80 => BlockSoundType::Snow,

        // Anvil
        145 => BlockSoundType::Anvil,

        // Slime
        165 => BlockSoundType::Slime,

        // Stone / Piston (all remaining vanilla 1.8.9 blocks share "dig.stone", vol 1.0, freq 1.0)
        _ => BlockSoundType::Stone,
    };
    Some(sound)
}

// ============================================================================
// Splash Potion Visual Decoder (`2002`, `ItemPotion.java` + `PotionHelper.java`)
// ============================================================================

/// Decoded splash potion visual metadata from a 1.8.9 potion damage value (`data`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PotionVisualInfo {
    /// 24-bit RGB integer (`0xRRGGBB`) matching `PotionHelper.getLiquidColor(data, false)`.
    pub liquid_color: u32,
    /// Normalized RGB floats (`[0.0..=1.0]`) passed to `EntityFX.setRBGColorF` before shading.
    pub rgb: [f32; 3],
    /// `true` if the potion has an instant effect (`heal` or `harm`), selecting `SpellInstant`.
    pub is_instant: bool,
    /// Matched vanilla `Potion` effect ID (`1..=23`), or `None` for mundane/water/awkward potions.
    pub effect_id: Option<u8>,
    /// Matched effect amplifier (`0` = level I, `1` = level II when bit 5 is set and allowed).
    pub amplifier: u8,
}

/// Decodes a vanilla 1.8.9 potion damage value (`S28` event `2002` `data`) into its exact liquid
/// color and instant-effect flag, matching `ItemPotion.getColorFromDamage`,
/// `ItemPotion.isEffectInstant`, and `PotionHelper.getPotionEffects` / `calcPotionLiquidColor`.
pub fn decode_potion_damage(data: i32) -> PotionVisualInfo {
    // In vanilla 1.8.9 `PotionHelper.potionRequirements` (lines 447-468), all 13 brewable potions
    // are mutually exclusively keyed by bits 0..4 (`data & 0xF`). Every non-instant potion's
    // duration clause (`0+6`, `1+6`, `2+6`, or `3+6`) is always >= 1 whenever its required bit
    // in `0..4` is set.
    let base_bits = data & 0x0F;
    let bit5_set = (data & (1 << 5)) != 0;

    // Tuple: (potion_id, liquid_color, is_instant, supports_bit5_amplifier)
    let matched: Option<(u8, u32, bool, bool)> = match base_bits {
        1 => Some((10, 13_458_603, false, true)),  // regeneration (0xCD5CAB)
        2 => Some((1, 8_171_462, false, true)),    // moveSpeed / swiftness (0x7CAFC6)
        3 => Some((12, 14_981_690, false, false)), // fireResistance (0xE49A3A)
        4 => Some((19, 5_149_489, false, true)),   // poison (0x4E9331)
        5 => Some((6, 16_262_179, true, true)),    // heal / instant health (0xF82423)
        6 => Some((16, 2_039_713, false, false)),  // nightVision (0x1F1FA1)
        8 => Some((18, 4_738_376, false, false)),  // weakness (0x484D48)
        9 => Some((5, 9_643_043, false, true)),    // damageBoost / strength (0x932423)
        10 => Some((2, 5_926_017, false, false)),  // moveSlowdown / slowness (0x5A6C81)
        11 => Some((8, 2_293_580, false, true)),   // jump / leaping (0x22FF4C)
        12 => Some((7, 4_393_481, true, true)),    // harm / instant damage (0x430A09)
        13 => Some((13, 3_035_801, false, false)), // waterBreathing (0x2E5299)
        14 => Some((14, 8_356_754, false, false)), // invisibility (0x7F8392)
        _ => None,                                 // 0, 7, 15 -> water / mundane / awkward
    };

    let (liquid_color, is_instant, effect_id, amplifier) = match matched {
        Some((id, raw_color, instant, has_amp)) => {
            let amp: u8 = if has_amp && bit5_set { 1 } else { 0 };
            // Replicate `PotionHelper.calcPotionLiquidColor` f32 averaging loop bit-for-bit.
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut count = 0.0f32;
            for _ in 0..=amp {
                sum_r += ((raw_color >> 16) & 0xFF) as f32 / 255.0;
                sum_g += ((raw_color >> 8) & 0xFF) as f32 / 255.0;
                sum_b += (raw_color & 0xFF) as f32 / 255.0;
                count += 1.0;
            }
            let r = (sum_r / count * 255.0) as u32;
            let g = (sum_g / count * 255.0) as u32;
            let b = (sum_b / count * 255.0) as u32;
            let calc_color = (r << 16) | (g << 8) | b;
            (calc_color, instant, Some(id), amp)
        }
        None => (DEFAULT_POTION_COLOR, false, None, 0),
    };

    let rgb = [
        ((liquid_color >> 16) & 0xFF) as f32 / 255.0,
        ((liquid_color >> 8) & 0xFF) as f32 / 255.0,
        (liquid_color & 0xFF) as f32 / 255.0,
    ];

    PotionVisualInfo {
        liquid_color,
        rgb,
        is_instant,
        effect_id,
        amplifier,
    }
}

// ============================================================================
// Dispenser Smoke Direction (`2000`, `RenderGlobal.java:1985-1986`)
// ============================================================================

/// Decodes the horizontal smoke direction `(dx, dz)` from `S28` event `2000` `data` (`0..=8`).
///
/// Matches `RenderGlobal.java:1985-1986`:
/// - `dx = data % 3 - 1`
/// - `dz = (data / 3) % 3 - 1`
#[inline]
pub const fn dispenser_smoke_direction(data: i32) -> (i32, i32) {
    let dx = data % 3 - 1;
    let dz = (data / 3) % 3 - 1;
    (dx, dz)
}

// ============================================================================
// S28PacketEffect / broadcastSound / playAuxSFX Handlers
// ============================================================================

#[inline]
fn block_center(pos: [i32; 3]) -> [f64; 3] {
    [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5]
}

#[inline]
fn push_sound_at_pos(
    out: &mut WorldEventOutput,
    pos: [i32; 3],
    sound: &'static str,
    volume: f32,
    pitch: f32,
) {
    out.sounds.push(WorldSoundCue {
        sound,
        pos: block_center(pos),
        volume,
        pitch,
        distance_delay: false,
        kind: SoundCueKind::Positioned,
    });
}

#[inline]
fn pitch_09_to_10(rng: &mut WorldEventRng) -> f32 {
    rng.next_float() * 0.1 + 0.9
}

#[inline]
fn pitch_mob_jitter(rng: &mut WorldEventRng) -> f32 {
    (rng.next_float() - rng.next_float()) * 0.2 + 1.0
}

/// Top-level vanilla 1.8.9 `NetHandlerPlayClient.handleEffect(S28PacketEffect)` dispatcher.
///
/// - When `server_wide` is `true`, delegates to [`broadcast_sound`] (`1013`, `1018`).
/// - When `server_wide` is `false`, delegates to [`play_aux_sfx`].
pub fn handle_s28_effect(
    event_id: i32,
    pos: [i32; 3],
    data: i32,
    server_wide: bool,
    ctx: &WorldEventContext,
    rng: &mut WorldEventRng,
) -> WorldEventOutput {
    if server_wide {
        broadcast_sound(event_id, pos, data, ctx.viewer_pos)
    } else {
        play_aux_sfx(event_id, pos, data, ctx, rng)
    }
}

/// Exact vanilla 1.8.9 `RenderGlobal.broadcastSound(int soundId, BlockPos pos, int data)`
/// (`RenderGlobal.java:1889-1914`).
///
/// Handles:
/// - `1013` (`WITHER_SPAWN`): `"mob.wither.spawn"`, volume `1.0`, pitch `1.0`
/// - `1018` (`ENDER_DRAGON_DEATH`): `"mob.enderdragon.end"`, volume `5.0`, pitch `1.0`
///
/// When `viewer_pos` is `Some([vx, vy, vz])`, places the sound `2.0` blocks away from the viewer
/// along the unit vector pointing toward `(pos.x, pos.y, pos.z)` (exact vanilla formula).
pub fn broadcast_sound(
    event_id: i32,
    pos: [i32; 3],
    _data: i32,
    viewer_pos: Option<[f64; 3]>,
) -> WorldEventOutput {
    let mut out = WorldEventOutput::default();
    let (sound, volume) = match event_id {
        event_ids::WITHER_SPAWN => ("mob.wither.spawn", 1.0f32),
        event_ids::ENDER_DRAGON_DEATH => ("mob.enderdragon.end", 5.0f32),
        _ => return out,
    };

    let sound_pos = match viewer_pos {
        Some([vx, vy, vz]) => {
            let dx = pos[0] as f64 - vx;
            let dy = pos[1] as f64 - vy;
            let dz = pos[2] as f64 - vz;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > 0.0 {
                [
                    vx + (dx / dist) * 2.0,
                    vy + (dy / dist) * 2.0,
                    vz + (dz / dist) * 2.0,
                ]
            } else {
                [vx, vy, vz]
            }
        }
        None => block_center(pos),
    };

    out.sounds.push(WorldSoundCue {
        sound,
        pos: sound_pos,
        volume,
        pitch: 1.0,
        distance_delay: false,
        kind: SoundCueKind::Broadcast,
    });
    out
}

/// Exact vanilla 1.8.9 `RenderGlobal.playAuxSFX` handler (`RenderGlobal.java:1917-2118`),
/// also routing `1013` and `1018` through [`broadcast_sound`] so every vanilla world event ID in
/// `1000..=1022` and `2000..=2005` decodes cleanly through a single entry point.
pub fn play_aux_sfx(
    event_id: i32,
    pos: [i32; 3],
    data: i32,
    ctx: &WorldEventContext,
    rng: &mut WorldEventRng,
) -> WorldEventOutput {
    let mut out = WorldEventOutput::default();

    match event_id {
        // --------------------------------------------------------------------
        // Sound Events (1000..=1022)
        // --------------------------------------------------------------------
        event_ids::DISPENSER_DISPENSE => {
            push_sound_at_pos(&mut out, pos, "random.click", 1.0, 1.0);
        }
        event_ids::DISPENSER_FAIL => {
            push_sound_at_pos(&mut out, pos, "random.click", 1.0, 1.2);
        }
        event_ids::DISPENSER_SHOOT => {
            push_sound_at_pos(&mut out, pos, "random.bow", 1.0, 1.2);
        }
        event_ids::DOOR_OPEN => {
            let pitch = pitch_09_to_10(rng);
            push_sound_at_pos(&mut out, pos, "random.door_open", 1.0, pitch);
        }
        event_ids::FIRE_EXTINGUISH => {
            let pitch = 2.6 + (rng.next_float() - rng.next_float()) * 0.8;
            push_sound_at_pos(&mut out, pos, "random.fizz", 0.5, pitch);
        }
        event_ids::PLAY_RECORD => {
            if let Some(rec) = record_for_item_id(data) {
                // `RenderGlobal.playRecord` creates `PositionedSoundRecord.create(rl, x, y, z)`
                // with volume `4.0`, pitch `1.0`, at integer block coordinates `(x, y, z)`.
                out.sounds.push(WorldSoundCue {
                    sound: rec.sound,
                    pos: [pos[0] as f64, pos[1] as f64, pos[2] as f64],
                    volume: 4.0,
                    pitch: 1.0,
                    distance_delay: false,
                    kind: SoundCueKind::PlayRecord {
                        block_pos: pos,
                        record_item_id: rec.item_id,
                        desc_key: rec.desc_key,
                    },
                });
            } else {
                out.sounds.push(WorldSoundCue {
                    sound: "",
                    pos: [pos[0] as f64, pos[1] as f64, pos[2] as f64],
                    volume: 0.0,
                    pitch: 1.0,
                    distance_delay: false,
                    kind: SoundCueKind::StopRecord { block_pos: pos },
                });
            }
        }
        event_ids::DOOR_CLOSE => {
            let pitch = pitch_09_to_10(rng);
            push_sound_at_pos(&mut out, pos, "random.door_close", 1.0, pitch);
        }
        event_ids::GHAST_WARN => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.ghast.charge", 10.0, pitch);
        }
        event_ids::GHAST_SHOOT => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.ghast.fireball", 10.0, pitch);
        }
        event_ids::BLAZE_SHOOT => {
            // Exact vanilla 1.8.9 (`RenderGlobal.java:1952`): `"mob.ghast.fireball"` at volume `2.0`.
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.ghast.fireball", 2.0, pitch);
        }
        event_ids::ZOMBIE_ATTACK_WOOD_DOOR => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.zombie.wood", 2.0, pitch);
        }
        event_ids::ZOMBIE_ATTACK_IRON_DOOR => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.zombie.metal", 2.0, pitch);
        }
        event_ids::ZOMBIE_BREAK_WOOD_DOOR => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.zombie.woodbreak", 2.0, pitch);
        }
        event_ids::WITHER_SPAWN | event_ids::ENDER_DRAGON_DEATH => {
            return broadcast_sound(event_id, pos, data, ctx.viewer_pos);
        }
        event_ids::WITHER_SHOOT => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.wither.shoot", 2.0, pitch);
        }
        event_ids::BAT_TAKEOFF => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.bat.takeoff", 0.05, pitch);
        }
        event_ids::ZOMBIE_INFECT => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.zombie.infect", 2.0, pitch);
        }
        event_ids::ZOMBIE_CURE => {
            let pitch = pitch_mob_jitter(rng);
            push_sound_at_pos(&mut out, pos, "mob.zombie.unfect", 2.0, pitch);
        }
        event_ids::ANVIL_DESTROY => {
            let pitch = pitch_09_to_10(rng);
            push_sound_at_pos(&mut out, pos, "random.anvil_break", 1.0, pitch);
        }
        event_ids::ANVIL_USE => {
            let pitch = pitch_09_to_10(rng);
            push_sound_at_pos(&mut out, pos, "random.anvil_use", 1.0, pitch);
        }
        event_ids::ANVIL_LAND => {
            let pitch = pitch_09_to_10(rng);
            push_sound_at_pos(&mut out, pos, "random.anvil_land", 0.3, pitch);
        }

        // --------------------------------------------------------------------
        // Visual + Sound Events (2000..=2005)
        // --------------------------------------------------------------------
        event_ids::DISPENSER_SMOKE => {
            // `RenderGlobal.java:1984-2001`: 10 SmokeNormal particles oriented along facing 0..=8.
            let (dx_i, dz_i) = dispenser_smoke_direction(data);
            let dx = dx_i as f64;
            let dz = dz_i as f64;
            let base_x = pos[0] as f64 + dx * 0.6 + 0.5;
            let base_y = pos[1] as f64 + 0.5;
            let base_z = pos[2] as f64 + dz * 0.6 + 0.5;

            out.particles.reserve(10);
            for _ in 0..10 {
                let speed = rng.next_double() * 0.2 + 0.01;
                let px = base_x + dx * 0.01 + (rng.next_double() - 0.5) * dz * 0.5;
                let py = base_y + (rng.next_double() - 0.5) * 0.5;
                let pz = base_z + dz * 0.01 + (rng.next_double() - 0.5) * dx * 0.5;
                let vx = dx * speed + rng.next_gaussian() * 0.01;
                let vy = -0.03 + rng.next_gaussian() * 0.01;
                let vz = dz * speed + rng.next_gaussian() * 0.01;
                out.particles.push(WorldParticleCue::simple(
                    WorldParticleType::SmokeNormal,
                    [px, py, pz],
                    [vx, vy, vz],
                ));
            }
        }

        event_ids::BLOCK_BREAK => {
            // `RenderGlobal.java:2002-2020` + `EffectRenderer.addBlockDestroyEffects` (lines 304-323).
            let (block_id, meta) = decode_block_state_id(data);
            if let Some(step_sound) = block_sound_type(block_id) {
                push_sound_at_pos(
                    &mut out,
                    pos,
                    step_sound.break_sound(),
                    step_sound.break_event_volume(),
                    step_sound.break_event_pitch(),
                );

                let state_id = encode_block_state_id(block_id, meta);
                let bx = pos[0] as f64;
                let by = pos[1] as f64;
                let bz = pos[2] as f64;

                out.particles.reserve(64);
                for ix in 0..4 {
                    for iy in 0..4 {
                        for iz in 0..4 {
                            let px = bx + (ix as f64 + 0.5) / 4.0;
                            let py = by + (iy as f64 + 0.5) / 4.0;
                            let pz = bz + (iz as f64 + 0.5) / 4.0;
                            out.particles.push(WorldParticleCue {
                                kind: WorldParticleType::BlockCrack,
                                pos: [px, py, pz],
                                velocity: [px - bx - 0.5, py - by - 0.5, pz - bz - 0.5],
                                color_rgb: None,
                                velocity_multiplier: 1.0,
                                data: [state_id, 0],
                                ignore_range: false,
                            });
                        }
                    }
                }
            }
        }

        event_ids::SPLASH_POTION => {
            // `RenderGlobal.java:2021-2066`.
            let bx = pos[0] as f64;
            let by = pos[1] as f64;
            let bz = pos[2] as f64;

            out.particles.reserve(108);

            // 8 glass/potion bottle crack shards (`ItemCrack` of `Items.potionitem` = 373, meta = data).
            for _ in 0..8 {
                let vx = rng.next_gaussian() * 0.15;
                let vy = rng.next_double() * 0.2;
                let vz = rng.next_gaussian() * 0.15;
                out.particles.push(WorldParticleCue {
                    kind: WorldParticleType::ItemCrack,
                    pos: [bx, by, bz],
                    velocity: [vx, vy, vz],
                    color_rgb: None,
                    velocity_multiplier: 1.0,
                    data: [ITEM_ID_POTION, data],
                    ignore_range: false,
                });
            }

            // 100 colored `Spell` or `SpellInstant` particles decoded from potion damage `data`.
            let potion = decode_potion_damage(data);
            let spell_kind = if potion.is_instant {
                WorldParticleType::SpellInstant
            } else {
                WorldParticleType::Spell
            };

            for _ in 0..100 {
                let radius = rng.next_double() * 4.0;
                let angle = rng.next_double() * TAU;
                let vx = angle.cos() * radius;
                let vy = 0.01 + rng.next_double() * 0.5;
                let vz = angle.sin() * radius;
                let shade = 0.75 + rng.next_float() * 0.25;
                out.particles.push(WorldParticleCue {
                    kind: spell_kind,
                    pos: [bx + vx * 0.1, by + 0.3, bz + vz * 0.1],
                    velocity: [vx, vy, vz],
                    color_rgb: Some([
                        potion.rgb[0] * shade,
                        potion.rgb[1] * shade,
                        potion.rgb[2] * shade,
                    ]),
                    velocity_multiplier: radius as f32,
                    data: [0, 0],
                    ignore_range: false,
                });
            }

            let pitch = pitch_09_to_10(rng);
            push_sound_at_pos(&mut out, pos, "game.potion.smash", 1.0, pitch);
        }

        event_ids::EYE_OF_ENDER_SHATTER => {
            // `RenderGlobal.java:2067-2105`.
            // Note: In vanilla 1.8.9, case 2003 emits 8 `ItemCrack` (`ender_eye` = 381) + dual-speed
            // `Portal` ring (no `SmokeNormal` — smoke was only added in later versions).
            let cx = pos[0] as f64 + 0.5;
            let cy = pos[1] as f64;
            let cz = pos[2] as f64 + 0.5;

            out.particles.reserve(90);

            for _ in 0..8 {
                let vx = rng.next_gaussian() * 0.15;
                let vy = rng.next_double() * 0.2;
                let vz = rng.next_gaussian() * 0.15;
                out.particles.push(WorldParticleCue {
                    kind: WorldParticleType::ItemCrack,
                    pos: [cx, cy, cz],
                    velocity: [vx, vy, vz],
                    color_rgb: None,
                    velocity_multiplier: 1.0,
                    data: [ITEM_ID_ENDER_EYE, 0],
                    ignore_range: false,
                });
            }

            let step = PI / 20.0; // 0.15707963267948966
            let mut angle = 0.0f64;
            while angle < TAU {
                let cos_a = angle.cos();
                let sin_a = angle.sin();
                let px = cx + cos_a * 5.0;
                let py = cy - 0.4;
                let pz = cz + sin_a * 5.0;

                out.particles.push(WorldParticleCue::simple(
                    WorldParticleType::Portal,
                    [px, py, pz],
                    [cos_a * -5.0, 0.0, sin_a * -5.0],
                ));
                out.particles.push(WorldParticleCue::simple(
                    WorldParticleType::Portal,
                    [px, py, pz],
                    [cos_a * -7.0, 0.0, sin_a * -7.0],
                ));

                angle += step;
            }
        }

        event_ids::MOB_SPAWNER_FLAMES => {
            // `RenderGlobal.java:2106-2114`: 20 SmokeNormal + 20 Flame pairs.
            let bx = pos[0] as f64;
            let by = pos[1] as f64;
            let bz = pos[2] as f64;

            out.particles.reserve(40);
            for _ in 0..20 {
                let px = bx + 0.5 + (rng.next_float() as f64 - 0.5) * 2.0;
                let py = by + 0.5 + (rng.next_float() as f64 - 0.5) * 2.0;
                let pz = bz + 0.5 + (rng.next_float() as f64 - 0.5) * 2.0;
                out.particles.push(WorldParticleCue::simple(
                    WorldParticleType::SmokeNormal,
                    [px, py, pz],
                    [0.0, 0.0, 0.0],
                ));
                out.particles.push(WorldParticleCue::simple(
                    WorldParticleType::Flame,
                    [px, py, pz],
                    [0.0, 0.0, 0.0],
                ));
            }
        }

        event_ids::BONEMEAL_PARTICLES => {
            // `RenderGlobal.java:2115-2116` -> `ItemDye.spawnBonemealParticles` (lines 99-123).
            if ctx.target_block_is_air {
                return out;
            }
            let count = if data == 0 {
                15usize
            } else if data > 0 {
                (data as usize).min(MAX_BONEMEAL_PARTICLES)
            } else {
                0usize
            };

            let bx = pos[0] as f64;
            let by = pos[1] as f64;
            let bz = pos[2] as f64;
            let max_y = ctx.target_block_max_y;

            out.particles.reserve(count);
            for _ in 0..count {
                let vx = rng.next_gaussian() * 0.02;
                let vy = rng.next_gaussian() * 0.02;
                let vz = rng.next_gaussian() * 0.02;
                let px = bx + rng.next_float() as f64;
                let py = by + rng.next_float() as f64 * max_y;
                let pz = bz + rng.next_float() as f64;
                out.particles.push(WorldParticleCue::simple(
                    WorldParticleType::VillagerHappy,
                    [px, py, pz],
                    [vx, vy, vz],
                ));
            }
        }

        // Unknown / unused event IDs (e.g. 1019 in vanilla 1.8.9) produce no effects.
        _ => {}
    }

    out
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const POS: [i32; 3] = [10, 64, -20];
    const CENTER: [f64; 3] = [10.5, 64.5, -19.5];

    fn run_event(id: i32, data: i32) -> WorldEventOutput {
        let mut rng = WorldEventRng::new(42);
        let ctx = WorldEventContext::default();
        play_aux_sfx(id, POS, data, &ctx, &mut rng)
    }

    fn assert_close(a: f64, b: f64, eps: f64) {
        assert!(
            (a - b).abs() <= eps,
            "expected {a} to be within {eps} of {b} (diff = {})",
            (a - b).abs()
        );
    }

    #[test]
    fn test_1000_1001_1002_dispenser_sounds() {
        let e1000 = run_event(1000, 0);
        assert_eq!(e1000.sounds.len(), 1);
        assert!(e1000.particles.is_empty());
        assert_eq!(e1000.sounds[0].sound, "random.click");
        assert_eq!(e1000.sounds[0].pos, CENTER);
        assert_eq!(e1000.sounds[0].volume, 1.0);
        assert_eq!(e1000.sounds[0].pitch, 1.0);
        assert_eq!(e1000.sounds[0].kind, SoundCueKind::Positioned);

        let e1001 = run_event(1001, 0);
        assert_eq!(e1001.sounds.len(), 1);
        assert_eq!(e1001.sounds[0].sound, "random.click");
        assert_eq!(e1001.sounds[0].volume, 1.0);
        assert_eq!(e1001.sounds[0].pitch, 1.2);

        let e1002 = run_event(1002, 0);
        assert_eq!(e1002.sounds.len(), 1);
        assert_eq!(e1002.sounds[0].sound, "random.bow");
        assert_eq!(e1002.sounds[0].volume, 1.0);
        assert_eq!(e1002.sounds[0].pitch, 1.2);
    }

    #[test]
    fn test_1003_1006_door_open_and_close() {
        let open = run_event(1003, 0);
        assert_eq!(open.sounds.len(), 1);
        assert!(open.particles.is_empty());
        assert_eq!(open.sounds[0].sound, "random.door_open");
        assert_eq!(open.sounds[0].pos, CENTER);
        assert_eq!(open.sounds[0].volume, 1.0);
        assert!((0.9..1.0).contains(&open.sounds[0].pitch));

        let close = run_event(1006, 0);
        assert_eq!(close.sounds.len(), 1);
        assert!(close.particles.is_empty());
        assert_eq!(close.sounds[0].sound, "random.door_close");
        assert_eq!(close.sounds[0].pos, CENTER);
        assert_eq!(close.sounds[0].volume, 1.0);
        assert!((0.9..1.0).contains(&close.sounds[0].pitch));
    }

    #[test]
    fn test_1004_fire_extinguish() {
        let mut rng = WorldEventRng::new(99);
        let ctx = WorldEventContext::default();
        for _ in 0..32 {
            let out = play_aux_sfx(1004, POS, 0, &ctx, &mut rng);
            assert_eq!(out.sounds.len(), 1);
            assert!(out.particles.is_empty());
            assert_eq!(out.sounds[0].sound, "random.fizz");
            assert_eq!(out.sounds[0].volume, 0.5);
            assert!(
                out.sounds[0].pitch > 1.8 && out.sounds[0].pitch < 3.4,
                "pitch out of range: {}",
                out.sounds[0].pitch
            );
        }
    }

    #[test]
    fn test_1005_all_twelve_music_discs_and_stop() {
        let expected = [
            (2256, "records.13", "item.record.13.desc"),
            (2257, "records.cat", "item.record.cat.desc"),
            (2258, "records.blocks", "item.record.blocks.desc"),
            (2259, "records.chirp", "item.record.chirp.desc"),
            (2260, "records.far", "item.record.far.desc"),
            (2261, "records.mall", "item.record.mall.desc"),
            (2262, "records.mellohi", "item.record.mellohi.desc"),
            (2263, "records.stal", "item.record.stal.desc"),
            (2264, "records.strad", "item.record.strad.desc"),
            (2265, "records.ward", "item.record.ward.desc"),
            (2266, "records.11", "item.record.11.desc"),
            (2267, "records.wait", "item.record.wait.desc"),
        ];

        for &(item_id, sound, desc_key) in &expected {
            let out = run_event(1005, item_id);
            assert_eq!(out.sounds.len(), 1);
            assert!(out.particles.is_empty());
            let cue = &out.sounds[0];
            assert_eq!(cue.sound, sound);
            assert_eq!(cue.pos, [10.0, 64.0, -20.0]);
            assert_eq!(cue.volume, 4.0);
            assert_eq!(cue.pitch, 1.0);
            assert_eq!(
                cue.kind,
                SoundCueKind::PlayRecord {
                    block_pos: POS,
                    record_item_id: item_id,
                    desc_key,
                }
            );
        }

        // Non-record data (0, 2255, 2268) stops the record at `pos`.
        for invalid in [0, 2255, 2268, -1] {
            let out = run_event(1005, invalid);
            assert_eq!(out.sounds.len(), 1);
            assert_eq!(out.sounds[0].sound, "");
            assert_eq!(out.sounds[0].volume, 0.0);
            assert_eq!(out.sounds[0].kind, SoundCueKind::StopRecord { block_pos: POS });
        }
    }

    #[test]
    fn test_1007_through_1017_mob_sounds() {
        let cases: &[(i32, &str, f32)] = &[
            (1007, "mob.ghast.charge", 10.0),
            (1008, "mob.ghast.fireball", 10.0),
            (1009, "mob.ghast.fireball", 2.0),
            (1010, "mob.zombie.wood", 2.0),
            (1011, "mob.zombie.metal", 2.0),
            (1012, "mob.zombie.woodbreak", 2.0),
            (1014, "mob.wither.shoot", 2.0),
            (1015, "mob.bat.takeoff", 0.05),
            (1016, "mob.zombie.infect", 2.0),
            (1017, "mob.zombie.unfect", 2.0),
        ];

        for &(id, expected_sound, expected_vol) in cases {
            let out = run_event(id, 0);
            assert_eq!(out.sounds.len(), 1, "event {id}");
            assert!(out.particles.is_empty(), "event {id}");
            let s = &out.sounds[0];
            assert_eq!(s.sound, expected_sound, "event {id}");
            assert_eq!(s.volume, expected_vol, "event {id}");
            assert_eq!(s.pos, CENTER, "event {id}");
            assert!(
                s.pitch > 0.8 && s.pitch < 1.2,
                "event {id} pitch {} out of (0.8, 1.2)",
                s.pitch
            );
            assert_eq!(s.kind, SoundCueKind::Positioned, "event {id}");
        }
    }

    #[test]
    fn test_1013_wither_spawn_and_1018_ender_dragon_death_broadcast() {
        let mut rng = WorldEventRng::new(7);
        // Viewer at (0, 64, 0), event at (30, 64, 40) -> delta = (30, 0, 40), dist = 50
        // Offset by 2.0 along unit vector => (1.2, 64.0, 1.6)
        let ctx = WorldEventContext {
            viewer_pos: Some([0.0, 64.0, 0.0]),
            ..Default::default()
        };
        let target = [30, 64, 40];

        let wither = handle_s28_effect(1013, target, 0, true, &ctx, &mut rng);
        assert_eq!(wither.sounds.len(), 1);
        assert!(wither.particles.is_empty());
        assert_eq!(wither.sounds[0].sound, "mob.wither.spawn");
        assert_eq!(wither.sounds[0].volume, 1.0);
        assert_eq!(wither.sounds[0].pitch, 1.0);
        assert_eq!(wither.sounds[0].kind, SoundCueKind::Broadcast);
        assert_close(wither.sounds[0].pos[0], 1.2, 1e-12);
        assert_close(wither.sounds[0].pos[1], 64.0, 1e-12);
        assert_close(wither.sounds[0].pos[2], 1.6, 1e-12);

        let dragon = handle_s28_effect(1018, target, 0, true, &ctx, &mut rng);
        assert_eq!(dragon.sounds.len(), 1);
        assert!(dragon.particles.is_empty());
        assert_eq!(dragon.sounds[0].sound, "mob.enderdragon.end");
        assert_eq!(dragon.sounds[0].volume, 5.0);
        assert_eq!(dragon.sounds[0].pitch, 1.0);
        assert_eq!(dragon.sounds[0].kind, SoundCueKind::Broadcast);
        assert_close(dragon.sounds[0].pos[0], 1.2, 1e-12);
        assert_close(dragon.sounds[0].pos[1], 64.0, 1e-12);
        assert_close(dragon.sounds[0].pos[2], 1.6, 1e-12);

        // Zero-distance edge case (viewer exactly at target block coords) must not produce NaN.
        let zero_ctx = WorldEventContext {
            viewer_pos: Some([30.0, 64.0, 40.0]),
            ..Default::default()
        };
        let zero_dist = broadcast_sound(1013, target, 0, zero_ctx.viewer_pos);
        assert_eq!(zero_dist.sounds[0].pos, [30.0, 64.0, 40.0]);

        // Direct play_aux_sfx without viewer_pos falls back to block center.
        let fallback = run_event(1018, 0);
        assert_eq!(fallback.sounds[0].sound, "mob.enderdragon.end");
        assert_eq!(fallback.sounds[0].pos, CENTER);

        // Vanilla `broadcastSound` ignores non-broadcast IDs when `server_wide == true`.
        let ignored = handle_s28_effect(1000, target, 0, true, &ctx, &mut rng);
        assert!(ignored.sounds.is_empty());
        assert!(ignored.particles.is_empty());
    }

    #[test]
    fn test_1019_unused_in_vanilla_189() {
        let out = run_event(1019, 0);
        assert!(out.sounds.is_empty());
        assert!(out.particles.is_empty());
    }

    #[test]
    fn test_1020_1021_1022_anvil_sounds() {
        let cases: &[(i32, &str, f32)] = &[
            (1020, "random.anvil_break", 1.0),
            (1021, "random.anvil_use", 1.0),
            (1022, "random.anvil_land", 0.3),
        ];
        for &(id, expected_sound, expected_vol) in cases {
            let out = run_event(id, 0);
            assert_eq!(out.sounds.len(), 1);
            assert!(out.particles.is_empty());
            assert_eq!(out.sounds[0].sound, expected_sound);
            assert_eq!(out.sounds[0].volume, expected_vol);
            assert_eq!(out.sounds[0].pos, CENTER);
            assert!((0.9..1.0).contains(&out.sounds[0].pitch));
        }
    }

    #[test]
    fn test_2000_dispenser_smoke_all_nine_facings() {
        let expected_dirs: [(i32, (i32, i32)); 9] = [
            (0, (-1, -1)),
            (1, (0, -1)),
            (2, (1, -1)),
            (3, (-1, 0)),
            (4, (0, 0)),
            (5, (1, 0)),
            (6, (-1, 1)),
            (7, (0, 1)),
            (8, (1, 1)),
        ];

        for &(facing, (edx, edz)) in &expected_dirs {
            assert_eq!(dispenser_smoke_direction(facing), (edx, edz));
            let out = run_event(2000, facing);
            assert!(out.sounds.is_empty());
            assert_eq!(out.particles.len(), 10);

            let mut sum_vx = 0.0;
            let mut sum_vz = 0.0;
            for p in &out.particles {
                assert_eq!(p.kind, WorldParticleType::SmokeNormal);
                assert_eq!(p.kind.wire_id(), 11);
                sum_vx += p.velocity[0];
                sum_vz += p.velocity[2];
                // Base offset is `pos + dir * 0.6 + 0.5` with perpendicular spread <= 0.25.
                assert!((p.pos[0] - (POS[0] as f64 + edx as f64 * 0.6 + 0.5)).abs() <= 0.27);
                assert!((p.pos[1] - (POS[1] as f64 + 0.5)).abs() <= 0.25);
                assert!((p.pos[2] - (POS[2] as f64 + edz as f64 * 0.6 + 0.5)).abs() <= 0.27);
            }

            if edx > 0 {
                assert!(sum_vx > 0.0, "facing {facing} should push +X");
            } else if edx < 0 {
                assert!(sum_vx < 0.0, "facing {facing} should push -X");
            }
            if edz > 0 {
                assert!(sum_vz > 0.0, "facing {facing} should push +Z");
            } else if edz < 0 {
                assert!(sum_vz < 0.0, "facing {facing} should push -Z");
            }
        }
    }

    #[test]
    fn test_2001_block_break_sound_and_64_grid_particles() {
        // Red wool: block_id = 35, meta = 14 -> Block.getStateId() = 35 | (14 << 12) = 57379
        let red_wool_state = encode_block_state_id(35, 14);
        assert_eq!(red_wool_state, 35 | (14 << 12));
        assert_eq!(decode_block_state_id(red_wool_state), (35, 14));
        assert_eq!(chunk_block_state_from_event_data(red_wool_state), (35 << 4) | 14);

        let out = run_event(2001, red_wool_state);
        assert_eq!(out.sounds.len(), 1);
        assert_eq!(out.sounds[0].sound, "dig.cloth");
        assert_eq!(out.sounds[0].volume, 1.0); // (1.0 + 1.0) / 2.0
        assert_eq!(out.sounds[0].pitch, 0.8);  // 1.0 * 0.8
        assert_eq!(out.sounds[0].pos, CENTER);

        // Exact 4x4x4 = 64 BlockCrack particles
        assert_eq!(out.particles.len(), 64);
        for (idx, p) in out.particles.iter().enumerate() {
            let ix = idx / 16;
            let iy = (idx / 4) % 4;
            let iz = idx % 4;
            let ex = POS[0] as f64 + (ix as f64 + 0.5) / 4.0;
            let ey = POS[1] as f64 + (iy as f64 + 0.5) / 4.0;
            let ez = POS[2] as f64 + (iz as f64 + 0.5) / 4.0;
            assert_eq!(p.kind, WorldParticleType::BlockCrack);
            assert_eq!(p.kind.wire_id(), 37);
            assert_eq!(p.data, [red_wool_state, 0]);
            assert_close(p.pos[0], ex, 1e-12);
            assert_close(p.pos[1], ey, 1e-12);
            assert_close(p.pos[2], ez, 1e-12);
            assert_close(p.velocity[0], ex - POS[0] as f64 - 0.5, 1e-12);
            assert_close(p.velocity[1], ey - POS[1] as f64 - 0.5, 1e-12);
            assert_close(p.velocity[2], ez - POS[2] as f64 - 0.5, 1e-12);
        }

        // Verify distinct vanilla SoundType break sounds, volumes, and pitches:
        let block_sound_checks: &[(u16, &str, f32, f32)] = &[
            (1, "dig.stone", 1.0, 0.8),      // stone
            (2, "dig.grass", 1.0, 0.8),      // grass
            (3, "dig.gravel", 1.0, 0.8),     // dirt
            (5, "dig.wood", 1.0, 0.8),       // planks
            (12, "dig.sand", 1.0, 0.8),      // sand
            (17, "dig.wood", 1.0, 0.8),      // log (BlockLog constructor)
            (18, "dig.grass", 1.0, 0.8),     // leaves (BlockLeaves constructor)
            (20, "dig.glass", 1.0, 0.8),     // glass
            (42, "dig.stone", 1.0, 1.2),     // iron_block (Metal freq 1.5 * 0.8 = 1.2)
            (65, "dig.wood", 1.0, 0.8),      // ladder (overrides break sound to dig.wood)
            (80, "dig.snow", 1.0, 0.8),      // snow block
            (145, "dig.stone", 0.65, 0.8),   // anvil (vol (0.3 + 1.0) / 2.0 = 0.65)
            (165, "mob.slime.big", 1.0, 0.8),// slime block
        ];
        for &(block_id, sound, vol, pitch) in block_sound_checks {
            let b_out = run_event(2001, encode_block_state_id(block_id, 0));
            assert_eq!(b_out.sounds.len(), 1, "block {block_id}");
            assert_eq!(b_out.particles.len(), 64, "block {block_id}");
            assert_eq!(b_out.sounds[0].sound, sound, "block {block_id}");
            assert_close(b_out.sounds[0].volume as f64, vol as f64, 1e-6);
            assert_close(b_out.sounds[0].pitch as f64, pitch as f64, 1e-6);
        }

        // Air (0) and out-of-range block IDs emit no sound and no particles.
        let air = run_event(2001, 0);
        assert!(air.sounds.is_empty());
        assert!(air.particles.is_empty());

        let unknown = run_event(2001, 999);
        assert!(unknown.sounds.is_empty());
        assert!(unknown.particles.is_empty());
    }

    #[test]
    fn test_2002_splash_potion_instant_and_duration_colors() {
        // 1) Splash Potion of Instant Health II (damage = 16421 = 0x4025 -> heal, instant = true)
        let heal_info = decode_potion_damage(16421);
        assert!(heal_info.is_instant);
        assert_eq!(heal_info.effect_id, Some(6));
        assert_eq!(heal_info.amplifier, 1);
        assert_eq!(heal_info.liquid_color, 16_262_179); // 0xF82423

        let out_heal = run_event(2002, 16421);
        assert_eq!(out_heal.sounds.len(), 1);
        assert_eq!(out_heal.sounds[0].sound, "game.potion.smash");
        assert_eq!(out_heal.sounds[0].volume, 1.0);
        assert!((0.9..1.0).contains(&out_heal.sounds[0].pitch));
        assert_eq!(out_heal.sounds[0].pos, CENTER);

        // 8 ItemCrack shards + 100 SpellInstant particles = 108 total
        assert_eq!(out_heal.particles.len(), 108);
        for shard in &out_heal.particles[..8] {
            assert_eq!(shard.kind, WorldParticleType::ItemCrack);
            assert_eq!(shard.kind.wire_id(), 36);
            assert_eq!(shard.pos, [10.0, 64.0, -20.0]);
            assert_eq!(shard.data, [ITEM_ID_POTION, 16421]);
            assert!(shard.color_rgb.is_none());
        }
        for spell in &out_heal.particles[8..] {
            assert_eq!(spell.kind, WorldParticleType::SpellInstant);
            assert_eq!(spell.kind.wire_id(), 14);
            assert_close(spell.pos[1], 64.3, 1e-12);
            let rgb = spell.color_rgb.expect("spell particle must carry RGB tint");
            // Red channel of 0xF82423 is ~0.9725 * [0.75..1.0] => clearly red-dominant!
            assert!(rgb[0] > rgb[1] && rgb[0] > rgb[2]);
            assert!(spell.velocity_multiplier >= 0.0 && spell.velocity_multiplier < 4.0);
        }

        // 2) Splash Potion of Swiftness (16386 = 0x4002 -> moveSpeed, instant = false -> Spell)
        let speed_info = decode_potion_damage(16386);
        assert!(!speed_info.is_instant);
        assert_eq!(speed_info.effect_id, Some(1));
        assert_eq!(speed_info.liquid_color, 8_171_462); // 0x7CAFC6

        let out_speed = run_event(2002, 16386);
        assert_eq!(out_speed.particles.len(), 108);
        assert!(out_speed.particles[8..]
            .iter()
            .all(|p| p.kind == WorldParticleType::Spell));

        // 3) Splash Potion of Harming (16396 = 0x400C -> harm, instant = true -> SpellInstant)
        let harm_info = decode_potion_damage(16396);
        assert!(harm_info.is_instant);
        assert_eq!(harm_info.effect_id, Some(7));
        assert_eq!(harm_info.liquid_color, 4_393_481);

        // 4) Splash Water Bottle (16384 = 0x4000 -> fallback water color 3694022, Spell)
        let water_info = decode_potion_damage(16384);
        assert!(!water_info.is_instant);
        assert_eq!(water_info.effect_id, None);
        assert_eq!(water_info.liquid_color, DEFAULT_POTION_COLOR);
    }

    #[test]
    fn test_2003_eye_of_ender_shatter() {
        let out = run_event(2003, 0);
        assert!(out.sounds.is_empty());

        let item_cracks: Vec<_> = out
            .particles
            .iter()
            .filter(|p| p.kind == WorldParticleType::ItemCrack)
            .collect();
        let portals: Vec<_> = out
            .particles
            .iter()
            .filter(|p| p.kind == WorldParticleType::Portal)
            .collect();

        assert_eq!(item_cracks.len(), 8);
        for p in &item_cracks {
            assert_eq!(p.pos, [10.5, 64.0, -19.5]);
            assert_eq!(p.data, [ITEM_ID_ENDER_EYE, 0]);
        }

        // Exact vanilla loop: `for (a = 0.0; a < 2*PI; a += PI/20)` spawns 2 Portal particles/step.
        assert!(portals.len() == 80 || portals.len() == 82);
        assert_eq!(out.particles.len(), item_cracks.len() + portals.len());

        for pair in portals.chunks_exact(2) {
            let p_slow = pair[0];
            let p_fast = pair[1];
            assert_eq!(p_slow.pos, p_fast.pos);
            assert_close(p_slow.pos[1], 63.6, 1e-12); // y - 0.4
            let dx = p_slow.pos[0] - 10.5;
            let dz = p_slow.pos[2] - (-19.5);
            let r = (dx * dx + dz * dz).sqrt();
            assert_close(r, 5.0, 1e-12);

            let speed_slow = (p_slow.velocity[0].hypot(p_slow.velocity[2])).abs();
            let speed_fast = (p_fast.velocity[0].hypot(p_fast.velocity[2])).abs();
            assert_close(speed_slow, 5.0, 1e-12);
            assert_close(speed_fast, 7.0, 1e-12);
            assert_eq!(p_slow.velocity[1], 0.0);
            assert_eq!(p_fast.velocity[1], 0.0);
        }
    }

    #[test]
    fn test_2004_mob_spawner_flames() {
        let out = run_event(2004, 0);
        assert!(out.sounds.is_empty());
        assert_eq!(out.particles.len(), 40);

        for pair in out.particles.chunks_exact(2) {
            assert_eq!(pair[0].kind, WorldParticleType::SmokeNormal);
            assert_eq!(pair[1].kind, WorldParticleType::Flame);
            assert_eq!(pair[0].pos, pair[1].pos);
            assert_eq!(pair[0].velocity, [0.0, 0.0, 0.0]);
            assert_eq!(pair[1].velocity, [0.0, 0.0, 0.0]);
            assert!(pair[0].pos[0] >= 9.5 && pair[0].pos[0] < 11.5);
            assert!(pair[0].pos[1] >= 63.5 && pair[0].pos[1] < 65.5);
            assert!(pair[0].pos[2] >= -20.5 && pair[0].pos[2] < -18.5);
        }
    }

    #[test]
    fn test_2005_bonemeal_growth_particles() {
        // Default `data == 0` spawns 15 `VillagerHappy` particles.
        let out_default = run_event(2005, 0);
        assert!(out_default.sounds.is_empty());
        assert_eq!(out_default.particles.len(), 15);
        for p in &out_default.particles {
            assert_eq!(p.kind, WorldParticleType::VillagerHappy);
            assert_eq!(p.kind.wire_id(), 21);
            assert!(p.pos[0] >= 10.0 && p.pos[0] < 11.0);
            assert!(p.pos[1] >= 64.0 && p.pos[1] < 65.0);
            assert!(p.pos[2] >= -20.0 && p.pos[2] < -19.0);
        }

        // Custom count & custom block max Y (e.g. young wheat crop with max_y = 0.25)
        let mut rng = WorldEventRng::new(123);
        let crop_ctx = WorldEventContext {
            viewer_pos: None,
            target_block_is_air: false,
            target_block_max_y: 0.25,
        };
        let out_custom = play_aux_sfx(2005, POS, 7, &crop_ctx, &mut rng);
        assert_eq!(out_custom.particles.len(), 7);
        for p in &out_custom.particles {
            assert!(p.pos[1] >= 64.0 && p.pos[1] < 64.25);
        }

        // Air block emits 0 particles (matching `ItemDye.spawnBonemealParticles` Material.air check).
        let air_ctx = WorldEventContext {
            target_block_is_air: true,
            ..Default::default()
        };
        let out_air = play_aux_sfx(2005, POS, 0, &air_ctx, &mut rng);
        assert!(out_air.particles.is_empty());
    }

    #[test]
    fn test_every_single_vanilla_id_in_range() {
        // Exhaustively exercises 1000..=1022 and 2000..=2005 in one sweep.
        for id in 1000..=1022 {
            let data = if id == 1005 { 2257 } else { 0 };
            let out = run_event(id, data);
            if id == 1019 {
                assert!(out.sounds.is_empty(), "1019 is unused in 1.8.9");
            } else {
                assert_eq!(out.sounds.len(), 1, "sound event {id} must emit 1 sound");
                assert!(!out.sounds[0].sound.is_empty(), "event {id} sound non-empty");
            }
            assert!(out.particles.is_empty(), "sound event {id} emits 0 particles");
        }

        for id in 2000..=2005 {
            let data = match id {
                2000 => 5,
                2001 => encode_block_state_id(1, 0),
                2002 => 16421,
                _ => 0,
            };
            let out = run_event(id, data);
            assert!(!out.particles.is_empty(), "visual event {id} must emit particles");
            if id == 2001 || id == 2002 {
                assert_eq!(out.sounds.len(), 1, "event {id} must also emit 1 sound");
            } else {
                assert!(out.sounds.is_empty(), "event {id} emits 0 sounds");
            }
        }
    }

    #[test]
    fn test_world_particle_type_metadata() {
        assert_eq!(WorldParticleType::SmokeNormal.vanilla_name(), "smoke");
        assert_eq!(WorldParticleType::Spell.vanilla_name(), "spell");
        assert_eq!(WorldParticleType::SpellInstant.vanilla_name(), "instantSpell");
        assert_eq!(WorldParticleType::VillagerHappy.vanilla_name(), "happyVillager");
        assert_eq!(WorldParticleType::Portal.vanilla_name(), "portal");
        assert_eq!(WorldParticleType::Flame.vanilla_name(), "flame");
        assert_eq!(WorldParticleType::ItemCrack.vanilla_name(), "iconcrack_");
        assert_eq!(WorldParticleType::BlockCrack.vanilla_name(), "blockcrack_");
    }
}
