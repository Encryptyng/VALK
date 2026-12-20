//! Minecraft 1.8.9 block hardness, tool dig efficiency, and client block-breaking state machine.
//!
//! Matches vanilla 1.8.9:
//! - `net.minecraft.block.Block` (`registerBlocks`, `getPlayerRelativeBlockHardness`)
//! - `net.minecraft.entity.player.EntityPlayer` (`getToolDigEfficiency`, `canHarvestBlock`)
//! - `net.minecraft.item.ItemPickaxe`, `ItemAxe`, `ItemSpade`, `ItemShears`, `ItemSword`
//! - `net.minecraft.client.multiplayer.PlayerControllerMP` (`clickBlock`, `onPlayerDamageBlock`,
//!   `resetBlockRemoving`, `blockHitDelay = 5`)

use valkyria_core::{BlockPos, Face};

use crate::{BLOCK_ID_COUNT, ClientWorld, blocks};

/// Exact vanilla 1.8.9 `PlayerControllerMP.blockHitDelay` (ticks between consecutive breaks).
pub const BLOCK_HIT_DELAY_TICKS: u8 = 5;

/// Exact vanilla 1.8.9 `PlayerControllerMP.getBlockReachDistance()` (`5.0F` Creative, `4.5F` Survival/Adventure).
#[cfg(test)]
#[inline]
const fn block_reach_distance(is_creative: bool) -> f32 {
    if is_creative { 5.0 } else { 4.5 }
}

/// Tool category used for block harvesting and dig-speed lookup in vanilla 1.8.9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolKind {
    None,
    Pickaxe,
    Axe,
    Shovel,
    Shears,
    Sword,
}

/// Static 1.8.9 mining properties of a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MiningProps {
    /// Block hardness (`-1.0` = unbreakable in survival, `0.0` = instant break).
    pub hardness: f32,
    /// Preferred tool for dig speed (and harvesting when `requires_tool` is true).
    pub preferred_tool: ToolKind,
    /// Whether the block's `Material` has `setRequiresTool()` (`!material.isToolNotRequired()`).
    pub requires_tool: bool,
    /// Minimum tool harvest level (`0` = wood/gold, `1` = stone, `2` = iron, `3` = diamond).
    pub min_harvest_level: u8,
}

const fn mp(
    hardness: f32,
    preferred_tool: ToolKind,
    requires_tool: bool,
    min_harvest_level: u8,
) -> MiningProps {
    MiningProps {
        hardness,
        preferred_tool,
        requires_tool,
        min_harvest_level,
    }
}

const fn none(hardness: f32) -> MiningProps {
    mp(hardness, ToolKind::None, false, 0)
}

const fn instant() -> MiningProps {
    mp(0.0, ToolKind::None, false, 0)
}

const fn unbreakable(requires_tool: bool) -> MiningProps {
    mp(-1.0, ToolKind::None, requires_tool, 0)
}

const fn pick(hardness: f32, min_harvest_level: u8) -> MiningProps {
    mp(hardness, ToolKind::Pickaxe, true, min_harvest_level)
}

const fn pick_no_req(hardness: f32) -> MiningProps {
    mp(hardness, ToolKind::Pickaxe, false, 0)
}

const fn axe(hardness: f32) -> MiningProps {
    mp(hardness, ToolKind::Axe, false, 0)
}

const fn shovel(hardness: f32, requires_tool: bool) -> MiningProps {
    mp(hardness, ToolKind::Shovel, requires_tool, 0)
}

const fn shears(hardness: f32) -> MiningProps {
    mp(hardness, ToolKind::Shears, false, 0)
}

/// Complete table of vanilla 1.8.9 mining properties for all 198 block IDs (`0..=197`),
/// matching `Block.registerBlocks()`, `Material.java`, and `Item{Pickaxe,Axe,Spade,Shears,Sword}.java`.
const MINING_TABLE: [MiningProps; BLOCK_ID_COUNT] = [
    instant(),              // 0: air
    pick(1.5, 0),           // 1: stone
    shovel(0.6, false),     // 2: grass
    shovel(0.5, false),     // 3: dirt
    pick(2.0, 0),           // 4: cobblestone
    axe(2.0),               // 5: planks
    axe(0.0),               // 6: sapling (Material.plants -> ItemAxe effective)
    pick(-1.0, 0),          // 7: bedrock (Material.rock -> ItemPickaxe effective & canHarvest)
    none(100.0),            // 8: flowing_water
    none(100.0),            // 9: water
    none(100.0),            // 10: flowing_lava
    none(100.0),            // 11: lava
    shovel(0.5, false),     // 12: sand
    shovel(0.6, false),     // 13: gravel
    pick(3.0, 2),           // 14: gold_ore
    pick(3.0, 1),           // 15: iron_ore
    pick(3.0, 0),           // 16: coal_ore
    axe(2.0),               // 17: log
    shears(0.2),            // 18: leaves
    none(0.6),              // 19: sponge
    none(0.3),              // 20: glass
    pick(3.0, 1),           // 21: lapis_ore
    pick(3.0, 1),           // 22: lapis_block
    pick(3.5, 0),           // 23: dispenser
    pick(0.8, 0),           // 24: sandstone
    axe(0.8),               // 25: noteblock
    none(0.2),              // 26: bed
    pick_no_req(0.7),       // 27: golden_rail
    pick_no_req(0.7),       // 28: detector_rail
    none(0.5),              // 29: sticky_piston (Material.piston)
    mp(4.0, ToolKind::Sword, true, 0), // 30: web (Sword or Shears both harvest @ 15.0)
    axe(0.0),               // 31: tallgrass (Material.vine -> ItemAxe effective)
    axe(0.0),               // 32: deadbush (Material.vine -> ItemAxe effective)
    none(0.5),              // 33: piston (Material.piston)
    none(0.5),              // 34: piston_head (Material.piston)
    shears(0.8),            // 35: wool
    unbreakable(false),     // 36: piston_extension (BlockPistonMoving)
    axe(0.0),               // 37: yellow_flower (Material.plants -> ItemAxe effective)
    axe(0.0),               // 38: red_flower (Material.plants -> ItemAxe effective)
    axe(0.0),               // 39: brown_mushroom (Material.plants -> ItemAxe effective)
    axe(0.0),               // 40: red_mushroom (Material.plants -> ItemAxe effective)
    pick(3.0, 2),           // 41: gold_block
    pick(5.0, 1),           // 42: iron_block
    pick(2.0, 0),           // 43: double_stone_slab
    pick(2.0, 0),           // 44: stone_slab
    pick(2.0, 0),           // 45: brick_block
    instant(),              // 46: tnt
    axe(1.5),               // 47: bookshelf
    pick(2.0, 0),           // 48: mossy_cobblestone
    pick(50.0, 3),          // 49: obsidian
    instant(),              // 50: torch
    instant(),              // 51: fire
    pick(5.0, 0),           // 52: mob_spawner
    axe(2.0),               // 53: oak_stairs
    axe(2.5),               // 54: chest
    instant(),              // 55: redstone_wire
    pick(3.0, 2),           // 56: diamond_ore
    pick(5.0, 2),           // 57: diamond_block
    axe(2.5),               // 58: crafting_table
    axe(0.0),               // 59: wheat (Material.plants -> ItemAxe effective)
    shovel(0.6, false),     // 60: farmland
    pick(3.5, 0),           // 61: furnace
    pick(3.5, 0),           // 62: lit_furnace
    axe(1.0),               // 63: standing_sign
    axe(3.0),               // 64: wooden_door
    axe(0.4),               // 65: ladder
    pick_no_req(0.7),       // 66: rail
    pick(2.0, 0),           // 67: stone_stairs (cobblestone stairs)
    axe(1.0),               // 68: wall_sign
    none(0.5),              // 69: lever
    pick(0.5, 0),           // 70: stone_pressure_plate
    pick(5.0, 0),           // 71: iron_door
    axe(0.5),               // 72: wooden_pressure_plate
    pick(3.0, 2),           // 73: redstone_ore
    pick(3.0, 2),           // 74: lit_redstone_ore
    instant(),              // 75: unlit_redstone_torch
    instant(),              // 76: redstone_torch
    none(0.5),              // 77: stone_button
    shovel(0.1, true),      // 78: snow_layer (Material.snow requires shovel)
    pick_no_req(0.5),       // 79: ice
    shovel(0.2, true),      // 80: snow (Material.craftedSnow requires shovel)
    none(0.4),              // 81: cactus
    shovel(0.6, false),     // 82: clay
    axe(0.0),               // 83: reeds (Material.plants -> ItemAxe effective)
    axe(2.0),               // 84: jukebox
    axe(2.0),               // 85: fence
    axe(1.0),               // 86: pumpkin
    pick(0.4, 0),           // 87: netherrack
    shovel(0.5, false),     // 88: soul_sand
    none(0.3),              // 89: glowstone
    unbreakable(false),     // 90: portal
    axe(1.0),               // 91: lit_pumpkin
    none(0.5),              // 92: cake
    instant(),              // 93: unpowered_repeater
    instant(),              // 94: powered_repeater
    none(0.3),              // 95: stained_glass
    axe(3.0),               // 96: trapdoor
    none(0.75),             // 97: monster_egg
    pick(1.5, 0),           // 98: stonebrick
    axe(0.2),               // 99: brown_mushroom_block
    axe(0.2),               // 100: red_mushroom_block
    pick(5.0, 0),           // 101: iron_bars
    none(0.3),              // 102: glass_pane
    axe(1.0),               // 103: melon_block
    axe(0.0),               // 104: pumpkin_stem (Material.plants -> ItemAxe effective)
    axe(0.0),               // 105: melon_stem (Material.plants -> ItemAxe effective)
    axe(0.2),               // 106: vine (Material.vine -> ItemAxe effective)
    axe(2.0),               // 107: fence_gate
    pick(2.0, 0),           // 108: brick_stairs
    pick(1.5, 0),           // 109: stone_brick_stairs
    shovel(0.6, false),     // 110: mycelium
    axe(0.0),               // 111: waterlily (Material.plants -> ItemAxe effective)
    pick(2.0, 0),           // 112: nether_brick
    pick(2.0, 0),           // 113: nether_brick_fence
    pick(2.0, 0),           // 114: nether_brick_stairs
    axe(0.0),               // 115: nether_wart (Material.plants -> ItemAxe effective)
    pick(5.0, 0),           // 116: enchanting_table
    pick(0.5, 0),           // 117: brewing_stand
    pick(2.0, 0),           // 118: cauldron
    unbreakable(false),     // 119: end_portal
    pick(-1.0, 0),          // 120: end_portal_frame (Material.rock -> ItemPickaxe effective & canHarvest)
    pick(3.0, 0),           // 121: end_stone
    none(3.0),              // 122: dragon_egg
    none(0.3),              // 123: redstone_lamp
    none(0.3),              // 124: lit_redstone_lamp
    axe(2.0),               // 125: double_wooden_slab
    axe(2.0),               // 126: wooden_slab
    axe(0.2),               // 127: cocoa (Material.plants -> ItemAxe effective)
    pick(0.8, 0),           // 128: sandstone_stairs
    pick(3.0, 2),           // 129: emerald_ore
    pick(22.5, 0),          // 130: ender_chest
    instant(),              // 131: tripwire_hook
    instant(),              // 132: tripwire
    pick(5.0, 2),           // 133: emerald_block
    axe(2.0),               // 134: spruce_stairs
    axe(2.0),               // 135: birch_stairs
    axe(2.0),               // 136: jungle_stairs
    pick(-1.0, 0),          // 137: command_block (Material.iron -> ItemPickaxe effective & canHarvest)
    none(3.0),              // 138: beacon
    pick(2.0, 0),           // 139: cobblestone_wall
    instant(),              // 140: flower_pot
    axe(0.0),               // 141: carrots (Material.plants -> ItemAxe effective)
    axe(0.0),               // 142: potatoes (Material.plants -> ItemAxe effective)
    none(0.5),              // 143: wooden_button
    none(1.0),              // 144: skull
    pick(5.0, 0),           // 145: anvil
    axe(2.5),               // 146: trapped_chest
    pick(0.5, 0),           // 147: light_weighted_pressure_plate
    pick(0.5, 0),           // 148: heavy_weighted_pressure_plate
    instant(),              // 149: unpowered_comparator
    instant(),              // 150: powered_comparator
    axe(0.2),               // 151: daylight_detector
    pick(5.0, 0),           // 152: redstone_block
    pick(3.0, 0),           // 153: quartz_ore
    pick(3.0, 0),           // 154: hopper
    pick(0.8, 0),           // 155: quartz_block
    pick(0.8, 0),           // 156: quartz_stairs
    pick_no_req(0.7),       // 157: activator_rail
    pick(3.5, 0),           // 158: dropper
    pick(1.25, 0),          // 159: stained_hardened_clay
    none(0.3),              // 160: stained_glass_pane
    shears(0.2),            // 161: leaves2
    axe(2.0),               // 162: log2
    axe(2.0),               // 163: acacia_stairs
    axe(2.0),               // 164: dark_oak_stairs
    instant(),              // 165: slime
    unbreakable(true),      // 166: barrier
    pick(5.0, 0),           // 167: iron_trapdoor
    pick(1.5, 0),           // 168: prismarine
    none(0.3),              // 169: sea_lantern
    none(0.5),              // 170: hay_block
    none(0.1),              // 171: carpet
    pick(1.25, 0),          // 172: hardened_clay
    pick(5.0, 0),           // 173: coal_block
    pick_no_req(0.5),       // 174: packed_ice
    axe(0.0),               // 175: double_plant (Material.vine -> ItemAxe effective)
    axe(1.0),               // 176: standing_banner
    axe(1.0),               // 177: wall_banner
    axe(0.2),               // 178: daylight_detector_inverted
    pick(0.8, 0),           // 179: red_sandstone
    pick(0.8, 0),           // 180: red_sandstone_stairs
    pick(2.0, 0),           // 181: double_stone_slab2
    pick(2.0, 0),           // 182: stone_slab2
    axe(2.0),               // 183: spruce_fence_gate
    axe(2.0),               // 184: birch_fence_gate
    axe(2.0),               // 185: jungle_fence_gate
    axe(2.0),               // 186: dark_oak_fence_gate
    axe(2.0),               // 187: acacia_fence_gate
    axe(2.0),               // 188: spruce_fence
    axe(2.0),               // 189: birch_fence
    axe(2.0),               // 190: jungle_fence
    axe(2.0),               // 191: dark_oak_fence
    axe(2.0),               // 192: acacia_fence
    axe(3.0),               // 193: spruce_door
    axe(3.0),               // 194: birch_door
    axe(3.0),               // 195: jungle_door
    axe(3.0),               // 196: acacia_door
    axe(3.0),               // 197: dark_oak_door
];

/// Returns exact 1.8.9 mining properties (hardness, preferred tool, tool requirement,
/// and minimum harvest level) for any 16-bit block state `(id << 4) | meta`.
#[inline]
pub fn mining_props(block_state: u16) -> MiningProps {
    let id = blocks::block_id(block_state) as usize;
    if id < BLOCK_ID_COUNT {
        MINING_TABLE[id]
    } else {
        instant()
    }
}

/// Returns `(tool_kind, base_speed, harvest_level)` for a 1.8.9 numeric item ID.
///
/// Exact vanilla 1.8.9 `Item.ToolMaterial` efficiencies & harvest levels:
/// - Wood: `2.0`, level `0`
/// - Stone: `4.0`, level `1`
/// - Iron: `6.0`, level `2`
/// - Diamond (`EMERALD`): `8.0`, level `3`
/// - Gold: `12.0`, level `0`
/// - Shears (`359`): `15.0` (on leaves/web; `5.0` on wool in `block_break_damage_per_tick`), level `0`
/// - Swords (`267, 268, 272, 276, 283`): `15.0` (on cobweb; `1.5` on plants/leaves/gourds), level `0`
#[inline]
pub const fn tool_speed_for_item(item_id: i16) -> (ToolKind, f32, u8) {
    match item_id {
        // Shovels
        269 => (ToolKind::Shovel, 2.0, 0),  // wooden_shovel
        273 => (ToolKind::Shovel, 4.0, 1),  // stone_shovel
        256 => (ToolKind::Shovel, 6.0, 2),  // iron_shovel
        277 => (ToolKind::Shovel, 8.0, 3),  // diamond_shovel
        284 => (ToolKind::Shovel, 12.0, 0), // golden_shovel

        // Pickaxes
        270 => (ToolKind::Pickaxe, 2.0, 0),  // wooden_pickaxe
        274 => (ToolKind::Pickaxe, 4.0, 1),  // stone_pickaxe
        257 => (ToolKind::Pickaxe, 6.0, 2),  // iron_pickaxe
        278 => (ToolKind::Pickaxe, 8.0, 3),  // diamond_pickaxe
        285 => (ToolKind::Pickaxe, 12.0, 0), // golden_pickaxe

        // Axes
        271 => (ToolKind::Axe, 2.0, 0),  // wooden_axe
        275 => (ToolKind::Axe, 4.0, 1),  // stone_axe
        258 => (ToolKind::Axe, 6.0, 2),  // iron_axe
        279 => (ToolKind::Axe, 8.0, 3),  // diamond_axe
        286 => (ToolKind::Axe, 12.0, 0), // golden_axe

        // Shears
        359 => (ToolKind::Shears, 15.0, 0),

        // Swords
        268 | 272 | 267 | 276 | 283 => (ToolKind::Sword, 15.0, 0),

        // Hand or non-digging item
        _ => (ToolKind::None, 1.0, 0),
    }
}

/// Returns whether a sword gets the vanilla 1.8.9 `1.5F` bonus against this block
/// (`Material.plants | vine | coral | leaves | gourd` in `ItemSword.getStrVsBlock`).
#[inline]
const fn is_sword_1_5x_block(block_id: u16) -> bool {
    matches!(
        block_id,
        6 | 18
            | 31
            | 32
            | 37..=40
            | 59
            | 83
            | 86
            | 91
            | 103..=106
            | 111
            | 115
            | 127
            | 141
            | 142
            | 161
            | 175
    )
}

/// Exact vanilla 1.8.9 `Item.getStrVsBlock(ItemStack, Block)` dig speed multiplier for
/// `held_item_id` against `block_state` (before Efficiency / Haste / Fatigue / Water / Air).
#[inline]
pub fn tool_dig_speed(held_item_id: i16, block_state: u16) -> f32 {
    let block_id = blocks::block_id(block_state);
    let props = mining_props(block_state);
    let (tool_kind, tool_speed, _) = tool_speed_for_item(held_item_id);
    match tool_kind {
        ToolKind::Shears => {
            if block_id == 30 || block_id == 18 || block_id == 161 {
                15.0
            } else if block_id == 35 {
                5.0
            } else {
                1.0
            }
        }
        ToolKind::Sword => {
            if block_id == 30 {
                15.0
            } else if is_sword_1_5x_block(block_id) {
                1.5
            } else {
                1.0
            }
        }
        ToolKind::Pickaxe | ToolKind::Axe | ToolKind::Shovel => {
            if tool_kind == props.preferred_tool {
                tool_speed
            } else {
                1.0
            }
        }
        ToolKind::None => 1.0,
    }
}

/// Exact vanilla 1.8.9 `Item.canHarvestBlock(Block)` for `held_item_id` against `block_state`.
///
/// - `ItemPickaxe`: `obsidian` (`49`) requires `harvest_level == 3`; ores/blocks require their
///   `min_harvest_level`; any `Material.rock | Material.iron | Material.anvil` block returns `true`
///   (including `bedrock`, `end_portal_frame`, `command_block`, excluding `rail`/`ice`/`barrier`).
/// - `ItemSpade` (Shovel): `snow_layer` (`78`) and `snow` (`80`).
/// - `ItemShears`: `web` (`30`), `redstone_wire` (`55`), `tripwire` (`132`).
/// - `ItemSword`: `web` (`30`).
/// - `ItemAxe`, `ItemHoe`, and all other items: `false`.
#[inline]
pub fn tool_can_harvest_block(held_item_id: i16, block_state: u16) -> bool {
    let block_id = blocks::block_id(block_state);
    let props = mining_props(block_state);
    let (tool_kind, _, harvest_level) = tool_speed_for_item(held_item_id);
    match tool_kind {
        ToolKind::Pickaxe => {
            if block_id == 49 {
                harvest_level == 3
            } else {
                props.requires_tool
                    && props.preferred_tool == ToolKind::Pickaxe
                    && harvest_level >= props.min_harvest_level
            }
        }
        ToolKind::Shovel => matches!(block_id, 78 | 80),
        ToolKind::Shears => matches!(block_id, 30 | 55 | 132),
        ToolKind::Sword => block_id == 30,
        ToolKind::Axe | ToolKind::None => false,
    }
}

/// Exact vanilla 1.8.9 `InventoryPlayer.canHeldItemHarvest(Block)`: returns `true` if either
/// `block.getMaterial().isToolNotRequired()` or [`tool_can_harvest_block`] is `true`.
#[inline]
pub fn player_can_harvest_block(held_item_id: i16, block_state: u16) -> bool {
    let props = mining_props(block_state);
    !props.requires_tool || tool_can_harvest_block(held_item_id, block_state)
}

/// Enchantment and status-effect modifiers used by vanilla 1.8.9
/// `EntityPlayer.getToolDigEfficiency`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct MiningModifiers {
    /// Efficiency enchantment level (`0` = none, `1..=5` -> `+(lvl^2 + 1)` when tool speed `> 1.0`).
    pub efficiency_level: u8,
    /// Haste potion level (`0` = none, `1` = Haste I / amplifier 0 -> `* 1.2`, `2` = Haste II -> `* 1.4`).
    pub haste_level: u8,
    /// Mining Fatigue potion level (`0` = none, `1` = I -> `* 0.3`, `2` = II -> `* 0.09`,
    /// `3` = III -> `* 0.0027`, `4+` = IV+ -> `* 0.00081`).
    pub mining_fatigue_level: u8,
    /// Aqua Affinity helmet enchantment (negates the underwater `/ 5.0` penalty).
    pub aqua_affinity: bool,
}

/// Computes exact 1.8.9 per-tick block break progress matching
/// `Block.getPlayerRelativeBlockHardness` and `EntityPlayer.getToolDigEfficiency`
/// with full enchantment & status-effect modifiers (Efficiency, Haste, Mining Fatigue, Aqua Affinity).
///
/// - Returns `0.0` for air or unbreakable blocks (`hardness < 0.0`).
/// - Returns `1.0` (instant break) for non-air zero-hardness blocks (`hardness == 0.0`).
/// - Otherwise returns `speed / hardness / (if can_harvest { 30.0 } else { 100.0 })`, applying:
///   1. Efficiency `+(lvl^2 + 1)` when `speed > 1.0 && efficiency_level > 0`
///   2. Haste `*(1.0 + 0.2 * haste_level)`
///   3. Mining Fatigue `* 0.3 / 0.09 / 0.0027 / 0.00081` (exact 1.8.9 switch table)
///   4. Water `/ 5.0` unless `aqua_affinity`
///   5. Airborne `/ 5.0` when `!on_ground`
pub fn block_break_damage_per_tick_with_modifiers(
    block_state: u16,
    held_item_id: i16,
    on_ground: bool,
    in_water: bool,
    modifiers: MiningModifiers,
) -> f32 {
    let block_id = blocks::block_id(block_state);
    if block_id == 0 {
        return 0.0;
    }

    let props = mining_props(block_state);
    if props.hardness < 0.0 {
        return 0.0;
    }
    if props.hardness == 0.0 {
        return 1.0;
    }

    let can_harvest = player_can_harvest_block(held_item_id, block_state);
    let mut speed = tool_dig_speed(held_item_id, block_state);

    // Exact `EntityPlayer.getToolDigEfficiency` order:
    // 1) Efficiency enchantment (`var2 > 1.0F && var3 > 0 && heldItem != null`)
    if speed > 1.0 && modifiers.efficiency_level > 0 {
        let eff = modifiers.efficiency_level as f32;
        speed += eff * eff + 1.0;
    }

    // 2) Haste (`Potion.digSpeed`): `1.0F + (amplifier + 1) * 0.2F`
    if modifiers.haste_level > 0 {
        speed *= 1.0 + (modifiers.haste_level as f32) * 0.2;
    }

    // 3) Mining Fatigue (`Potion.digSlowdown`): exact 1.8.9 switch table
    //    (amplifier 0 -> 0.3F, 1 -> 0.09F, 2 -> 0.0027F, 3+ -> 8.1E-4F)
    if modifiers.mining_fatigue_level > 0 {
        let fatigue_mul = match modifiers.mining_fatigue_level {
            1 => 0.3_f32,
            2 => 0.09_f32,
            3 => 0.0027_f32,
            _ => 8.1e-4_f32,
        };
        speed *= fatigue_mul;
    }

    // 4) Underwater without Aqua Affinity: `/ 5.0F`
    if in_water && !modifiers.aqua_affinity {
        speed /= 5.0;
    }

    // 5) Off-ground: `/ 5.0F`
    if !on_ground {
        speed /= 5.0;
    }

    let divisor = if can_harvest { 30.0 } else { 100.0 };
    speed / props.hardness / divisor
}

/// Computes exact 1.8.9 per-tick block break progress matching
/// `Block.getPlayerRelativeBlockHardness` and `EntityPlayer.getToolDigEfficiency`.
///
/// Convenience wrapper around [`block_break_damage_per_tick_with_modifiers`] for Haste-only queries.
#[cfg(test)]
#[inline]
fn block_break_damage_per_tick(
    block_state: u16,
    held_item_id: i16,
    on_ground: bool,
    in_water: bool,
    haste_level: u8,
) -> f32 {
    block_break_damage_per_tick_with_modifiers(
        block_state,
        held_item_id,
        on_ground,
        in_water,
        MiningModifiers {
            haste_level,
            ..Default::default()
        },
    )
}

/// Digging protocol / gameplay events emitted by [`BlockBreakTracker::tick_mining`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MiningEvent {
    StartDig(BlockPos, Face),
    AbortDig(BlockPos, Face),
    FinishDig(BlockPos, Face),
}

/// Client-side 1.8.9 block breaking state machine mirroring `PlayerControllerMP`.
#[derive(Debug, Clone, Default)]
pub struct BlockBreakTracker {
    current_block: Option<(BlockPos, Face)>,
    current_item_id: i16,
    current_item_identity: u64,
    held_item_signature_override: Option<u64>,
    cur_damage: f32,
    block_hit_delay: u8,
    step_sound_tick_counter: u32,
    last_tick_step_sound: bool,
    modifiers: MiningModifiers,
    last_instant_break: bool,
}

impl BlockBreakTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the active Haste potion level (`0` = none, `1` = Haste I, `2` = Haste II, ...).
    #[inline]
    pub fn set_haste_level(&mut self, haste_level: u8) {
        self.modifiers.haste_level = haste_level;
    }

    /// Sets the held tool's Efficiency enchantment level (`0` = none, `1..=5`).
    #[inline]
    pub fn set_efficiency_level(&mut self, efficiency_level: u8) {
        self.modifiers.efficiency_level = efficiency_level;
    }

    /// Sets the active Mining Fatigue potion level (`0` = none, `1` = I, `2` = II, `3` = III, `4+` = IV+).
    #[inline]
    pub fn set_mining_fatigue_level(&mut self, mining_fatigue_level: u8) {
        self.modifiers.mining_fatigue_level = mining_fatigue_level;
    }

    /// Sets whether the player has the Aqua Affinity helmet enchantment.
    #[inline]
    pub fn set_aqua_affinity(&mut self, aqua_affinity: bool) {
        self.modifiers.aqua_affinity = aqua_affinity;
    }

    /// Replaces all enchantment / status-effect mining modifiers at once.
    #[inline]
    pub fn set_modifiers(&mut self, modifiers: MiningModifiers) {
        self.modifiers = modifiers;
    }

    /// Returns the active mining modifiers.
    #[inline]
    pub fn modifiers(&self) -> MiningModifiers {
        self.modifiers
    }

    /// Returns the remaining `blockHitDelay` cooldown in ticks (`0..=5`).
    #[inline]
    pub fn block_hit_delay(&self) -> u8 {
        self.block_hit_delay
    }

    /// Returns current normalized break progress in `[0.0, 1.0)`.
    #[inline]
    pub fn progress(&self) -> f32 {
        self.cur_damage
    }

    /// Returns `true` if the player is actively hitting a block (`PlayerControllerMP.getIsHittingBlock()`),
    /// even when `cur_damage < 0.1` or on unbreakable blocks like bedrock.
    #[inline]
    pub fn is_hitting_block(&self) -> bool {
        self.current_block.is_some()
    }

    /// Returns the currently targeted mining block & face (even before `cur_damage >= 0.1`).
    #[inline]
    pub fn current_block(&self) -> Option<(BlockPos, Face)> {
        self.current_block
    }

    /// Sets the exact held-item identity signature matching `PlayerControllerMP.isHittingPosition`
    /// (`item_id`, full NBT equality, and metadata when `!is_damageable`).
    #[inline]
    pub fn set_held_item_signature(&mut self, signature: Option<u64>) {
        self.held_item_signature_override = signature;
    }

    /// Returns `true` if the most recent mining tick hit `stepSoundTickCounter % 4 == 0`
    /// (`PlayerControllerMP.java:207-222`).
    #[inline]
    pub fn should_play_step_sound(&self) -> bool {
        self.last_tick_step_sound
    }

    /// Returns `true` if the most recent `tick_mining` call broke the target block instantaneously
    /// (Creative break or Survival `dmg >= 1.0`), so the caller should execute local break effects
    /// on `MiningEvent::StartDig` without sending `C07(2)`.
    #[inline]
    pub fn was_instant_break(&self) -> bool {
        self.last_instant_break
    }

    /// Returns the currently cracked block and its `destroy_stage` (`0..=8`) for rendering
    /// `destroy_stage_N.png`, or `None` when not actively damaging a breakable block or when
    /// `(cur_damage * 10.0).floor() as i32 - 1 < 0` (`cur_damage < 0.1`), matching vanilla 1.8.9
    /// `PlayerControllerMP.java:172, 232`.
    #[inline]
    pub fn active_crack(&self) -> Option<(BlockPos, u8)> {
        let (pos, _) = self.current_block?;
        let stage = (self.cur_damage * 10.0).floor() as i32 - 1;
        if stage < 0 {
            return None;
        }
        Some((pos, stage.min(8) as u8))
    }

    /// Advances block mining by one 20 Hz client tick and returns all digging events to dispatch.
    ///
    /// Delegates to [`Self::tick_mining_with_click`] with `fresh_click = false` (continuous hold).
    #[allow(clippy::too_many_arguments)]
    pub fn tick_mining(
        &mut self,
        world: &ClientWorld,
        target: Option<(BlockPos, Face)>,
        holding_lmb: bool,
        held_item_id: i16,
        is_creative: bool,
        on_ground: bool,
        in_water: bool,
    ) -> Vec<MiningEvent> {
        self.tick_mining_with_click(
            world,
            target,
            holding_lmb,
            held_item_id,
            is_creative,
            on_ground,
            in_water,
            false,
        )
    }

    /// Advances block mining by one 20 Hz client tick, distinguishing a fresh LMB click
    /// (`PlayerControllerMP.clickBlock`) from continuous LMB holding (`onPlayerDamageBlock`).
    ///
    /// Exact vanilla 1.8.9 `PlayerControllerMP.java:126-238`:
    /// - A fresh click (`fresh_click == true && holding_lmb == true`) bypasses any leftover
    ///   5-tick `blockHitDelay` cooldown so rapid single-clicking breaks blocks with 0-tick delay.
    /// - Continuous holding (`fresh_click == false`) respects the 5-tick `blockHitDelay` throttle
    ///   (4 blocks/sec in Creative and between consecutive Survival breaks).
    #[allow(clippy::too_many_arguments)]
    pub fn tick_mining_with_click(
        &mut self,
        world: &ClientWorld,
        target: Option<(BlockPos, Face)>,
        holding_lmb: bool,
        held_item_id: i16,
        is_creative: bool,
        on_ground: bool,
        in_water: bool,
        fresh_click: bool,
    ) -> Vec<MiningEvent> {
        let mut events = Vec::new();
        self.last_instant_break = false;
        self.last_tick_step_sound = false;

        // Releasing LMB aborts any active dig (`PlayerControllerMP.resetBlockRemoving` sends `Face::Down`
        // and does NOT clear `blockHitDelay`, `PlayerControllerMP.java:180-188`).
        if !holding_lmb {
            if let Some((prev_pos, _prev_face)) = self.current_block.take() {
                events.push(MiningEvent::AbortDig(prev_pos, Face::Down));
            }
            self.cur_damage = 0.0;
            self.step_sound_tick_counter = 0;
            return events;
        }

        // No targeted block -> abort active dig (vanilla `resetBlockRemoving` leaves `blockHitDelay` unchanged!).
        let Some((pos, face)) = target else {
            if let Some((prev_pos, _)) = self.current_block.take() {
                // Exact vanilla `PlayerControllerMP.resetBlockRemoving`: always sends `Face::Down` (0).
                events.push(MiningEvent::AbortDig(prev_pos, Face::Down));
            }
            self.cur_damage = 0.0;
            self.step_sound_tick_counter = 0;
            return events;
        };

        let state = world.get_block(pos.x, pos.y, pos.z);
        if blocks::block_id(state) == 0 {
            if let Some((prev_pos, _)) = self.current_block.take() {
                if prev_pos != pos {
                    events.push(MiningEvent::AbortDig(prev_pos, Face::Down));
                }
            }
            self.cur_damage = 0.0;
            self.step_sound_tick_counter = 0;
            return events;
        }

        // Exact vanilla `PlayerControllerMP.clickBlock`: a fresh LMB click starts digging immediately
        // (even if `blockHitDelay > 0`), without clearing `blockHitDelay` so the same-tick
        // `onPlayerDamageBlock` decrements `blockHitDelay` instead of applying tick-0 damage.
        if self.block_hit_delay > 0 && !fresh_click {
            self.block_hit_delay -= 1;
            return events;
        }

        // Creative mode: instant break (even unbreakable blocks like bedrock), then 5-tick delay.
        // Exact `PlayerControllerMP.clickBlock` + `onPlayerDestroyBlock`: holding a sword in Creative
        // still sends `C07(0)` and sets `blockHitDelay = 5`, but skips local block destruction!
        if is_creative {
            if let Some((prev_pos, _)) = self.current_block.take() {
                events.push(MiningEvent::AbortDig(prev_pos, Face::Down));
            }
            self.cur_damage = 0.0;
            let is_sword = matches!(tool_speed_for_item(held_item_id).0, ToolKind::Sword);
            self.block_hit_delay = BLOCK_HIT_DELAY_TICKS;
            self.last_instant_break = !is_sword;
            // Exact vanilla 1.8.9 `PlayerControllerMP.clickBlock` / `onPlayerDamageBlock`:
            // Creative breaks send ONLY `START_DESTROY_BLOCK` (C07 action 0), NEVER `STOP_DESTROY_BLOCK` (action 2).
            events.push(MiningEvent::StartDig(pos, face));
            return events;
        }

        // Survival mode: check whether continuing the exact same block & held item (`isHittingPosition`,
        // `PlayerControllerMP.java:253-262` compares item, NBT tags, and metadata when not damageable).
        let item_identity = self.held_item_signature_override.unwrap_or_else(|| {
            ((held_item_id as u16) as u64) | ((self.modifiers.efficiency_level as u64) << 16)
        });
        let same_dig = matches!(self.current_block, Some((cur_pos, _)) if cur_pos == pos)
            && self.current_item_id == held_item_id
            && self.current_item_identity == item_identity;

        if !same_dig {
            if let Some((prev_pos, _)) = self.current_block.take() {
                // Exact vanilla `PlayerControllerMP.clickBlock` (`PlayerControllerMP.java:154`):
                // mid-dig target switch sends `ABORT_DESTROY_BLOCK` with the new target's `face`.
                events.push(MiningEvent::AbortDig(prev_pos, face));
            }
            self.cur_damage = 0.0;
            self.step_sound_tick_counter = 0;
            self.current_item_id = held_item_id;
            self.current_item_identity = item_identity;
            events.push(MiningEvent::StartDig(pos, face));

            let damage = block_break_damage_per_tick_with_modifiers(
                state,
                held_item_id,
                on_ground,
                in_water,
                self.modifiers,
            );
            if damage >= 1.0 {
                // Exact vanilla 1.8.9 `PlayerControllerMP.clickBlock`:
                // Survival instant-break (`dmg >= 1.0F`) sends ONLY `START_DESTROY_BLOCK` (C07 action 0),
                // NEVER `STOP_DESTROY_BLOCK` (action 2), and has no 5-tick delay.
                self.last_instant_break = true;
                return events;
            }

            self.current_block = Some((pos, face));
            // Exact vanilla 1.8.9 `PlayerControllerMP.clickBlock` (`:170-171`) + `onPlayerDamageBlock` (`:192-222`):
            // - Holding LMB onto a consecutive block (`!fresh_click`) enters `clickBlock()` with `cur_damage = 0.0` (0 tick-0 damage — prevents 1-tick FastBreak!).
            // - On a fresh click while `block_hit_delay > 0`, `onPlayerDamageBlock` decrements `block_hit_delay` with 0 tick-0 damage.
            // - On a fresh click with `block_hit_delay == 0`, same-tick `sendClickBlockToController` applies tick-0 damage (`dmg`) and fires tick-0 step sound (`step_sound_tick_counter == 0`).
            if fresh_click {
                if self.block_hit_delay > 0 {
                    self.block_hit_delay -= 1;
                    self.cur_damage = 0.0;
                } else {
                    self.cur_damage = damage;
                    self.last_tick_step_sound = self.step_sound_tick_counter.is_multiple_of(4);
                    self.step_sound_tick_counter = self.step_sound_tick_counter.saturating_add(1);
                }
            } else {
                self.cur_damage = 0.0;
            }
            return events;
        }

        // Continuing dig on the same block (`PlayerControllerMP.onPlayerDamageBlock:206-230`).
        self.current_block = Some((pos, face));
        let damage = block_break_damage_per_tick_with_modifiers(
            state,
            held_item_id,
            on_ground,
            in_water,
            self.modifiers,
        );
        self.cur_damage += damage;
        self.last_tick_step_sound = self.step_sound_tick_counter.is_multiple_of(4);
        self.step_sound_tick_counter = self.step_sound_tick_counter.saturating_add(1);
        if self.cur_damage >= 1.0 {
            self.current_block = None;
            self.cur_damage = 0.0;
            self.step_sound_tick_counter = 0;
            self.block_hit_delay = BLOCK_HIT_DELAY_TICKS;
            events.push(MiningEvent::FinishDig(pos, face));
        }

        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAND: i16 = 0;
    const WOOD_PICK: i16 = 270;
    const STONE_PICK: i16 = 274;
    const IRON_PICK: i16 = 257;
    const DIAMOND_PICK: i16 = 278;
    const GOLD_PICK: i16 = 285;
    const IRON_SHOVEL: i16 = 256;
    const DIAMOND_AXE: i16 = 279;
    const SHEARS: i16 = 359;
    const DIAMOND_SWORD: i16 = 276;

    #[test]
    fn mining_props_all_198_blocks_and_key_values() {
        // Every vanilla ID 0..=197 must have finite hardness (>= -1.0) and valid harvest level <= 3.
        for id in 0..BLOCK_ID_COUNT as u16 {
            let p = mining_props(id << 4);
            assert!(p.hardness.is_finite(), "block id {id} hardness not finite");
            assert!(p.hardness >= -1.0, "block id {id} hardness < -1.0");
            assert!(p.min_harvest_level <= 3, "block id {id} invalid harvest level");
        }

        // Unbreakable blocks
        for id in [7u16, 36, 90, 119, 120, 137, 166] {
            assert_eq!(mining_props(id << 4).hardness, -1.0, "block id {id} must be unbreakable");
        }

        // Instant break blocks
        for id in [6u16, 31, 32, 37, 38, 39, 40, 46, 50, 51, 55, 59, 75, 76, 83, 93, 94, 111, 140, 165, 175] {
            assert_eq!(mining_props(id << 4).hardness, 0.0, "block id {id} must be instant break");
        }

        // Key vanilla hardness & tool checks
        assert_eq!(mining_props(blocks::STONE), pick(1.5, 0));
        assert_eq!(mining_props(blocks::COBBLESTONE), pick(2.0, 0));
        assert_eq!(mining_props(blocks::DIRT), shovel(0.5, false));
        assert_eq!(mining_props(blocks::GRASS), shovel(0.6, false));
        assert_eq!(mining_props(blocks::SAND), shovel(0.5, false));
        assert_eq!(mining_props(13 << 4), shovel(0.6, false)); // gravel
        assert_eq!(mining_props(blocks::OAK_LOG), axe(2.0));
        assert_eq!(mining_props(blocks::OAK_PLANKS), axe(2.0));
        assert_eq!(mining_props(54 << 4), axe(2.5)); // chest
        assert_eq!(mining_props(58 << 4), axe(2.5)); // crafting_table
        assert_eq!(mining_props(14 << 4), pick(3.0, 2)); // gold_ore
        assert_eq!(mining_props(15 << 4), pick(3.0, 1)); // iron_ore
        assert_eq!(mining_props(16 << 4), pick(3.0, 0)); // coal_ore
        assert_eq!(mining_props(56 << 4), pick(3.0, 2)); // diamond_ore
        assert_eq!(mining_props(41 << 4), pick(3.0, 2)); // gold_block
        assert_eq!(mining_props(42 << 4), pick(5.0, 1)); // iron_block
        assert_eq!(mining_props(57 << 4), pick(5.0, 2)); // diamond_block
        assert_eq!(mining_props(49 << 4), pick(50.0, 3)); // obsidian
        assert_eq!(mining_props(blocks::GLASS), none(0.3));
        assert_eq!(mining_props(blocks::OAK_LEAVES), shears(0.2));
        assert_eq!(mining_props(35 << 4), shears(0.8)); // wool
        assert_eq!(mining_props(30 << 4), mp(4.0, ToolKind::Sword, true, 0)); // web
    }

    #[test]
    fn tool_speeds_and_harvest_levels_match_189() {
        assert_eq!(tool_speed_for_item(HAND), (ToolKind::None, 1.0, 0));
        assert_eq!(tool_speed_for_item(-1), (ToolKind::None, 1.0, 0));
        assert_eq!(tool_speed_for_item(WOOD_PICK), (ToolKind::Pickaxe, 2.0, 0));
        assert_eq!(tool_speed_for_item(STONE_PICK), (ToolKind::Pickaxe, 4.0, 1));
        assert_eq!(tool_speed_for_item(IRON_PICK), (ToolKind::Pickaxe, 6.0, 2));
        assert_eq!(tool_speed_for_item(DIAMOND_PICK), (ToolKind::Pickaxe, 8.0, 3));
        assert_eq!(tool_speed_for_item(GOLD_PICK), (ToolKind::Pickaxe, 12.0, 0));
        assert_eq!(tool_speed_for_item(IRON_SHOVEL), (ToolKind::Shovel, 6.0, 2));
        assert_eq!(tool_speed_for_item(DIAMOND_AXE), (ToolKind::Axe, 8.0, 3));
        assert_eq!(tool_speed_for_item(SHEARS), (ToolKind::Shears, 15.0, 0));
        assert_eq!(tool_speed_for_item(DIAMOND_SWORD), (ToolKind::Sword, 15.0, 0));
    }

    fn ticks_to_break(
        block_state: u16,
        held_item_id: i16,
        on_ground: bool,
        in_water: bool,
    ) -> usize {
        let mut world = ClientWorld::new();
        let pos = BlockPos::new(0, 64, 0);
        world.set_block(pos.x, pos.y, pos.z, block_state);
        let mut tracker = BlockBreakTracker::new();

        for tick in 1..=2000 {
            let events = tracker.tick_mining_with_click(
                &world,
                Some((pos, Face::Up)),
                true,
                held_item_id,
                false,
                on_ground,
                in_water,
                tick == 1,
            );
            if events.contains(&MiningEvent::FinishDig(pos, Face::Up))
                || (events.contains(&MiningEvent::StartDig(pos, Face::Up))
                    && tracker.current_block.is_none())
            {
                return tick;
            }
        }
        panic!("block did not break within 2000 ticks");
    }

    #[test]
    fn stone_break_time_hand_vs_iron_vs_diamond_pickaxe() {
        // Exact 1.8.9 stone (hardness 1.5) break times:
        // - Hand: dmg = 1.0 / 1.5 / 100.0 = 0.006666667; in exact IEEE-754 f32 (matching Java
        //   `PlayerControllerMP.curBlockDamageMP += dmg`), 150 additions accumulate to
        //   0.99999994 < 1.0 so the block breaks on tick 151 (7.55s; analytic 1/dmg = 150.0).
        // - Iron pickaxe: 6.0 / 1.5 / 30.0 = 0.13333334 => 8 ticks (0.40s)
        // - Diamond pickaxe: 8.0 / 1.5 / 30.0 = 0.17777778 => 6 ticks (0.30s)
        let hand_dmg = block_break_damage_per_tick(blocks::STONE, HAND, true, false, 0);
        assert!(((1.0 / hand_dmg) - 150.0).abs() < 1e-4);

        let hand_ticks = ticks_to_break(blocks::STONE, HAND, true, false);
        let iron_ticks = ticks_to_break(blocks::STONE, IRON_PICK, true, false);
        let diamond_ticks = ticks_to_break(blocks::STONE, DIAMOND_PICK, true, false);

        assert_eq!(hand_ticks, 151);
        assert_eq!(iron_ticks, 8);
        assert_eq!(diamond_ticks, 6);
        assert!(hand_ticks > iron_ticks && iron_ticks > diamond_ticks);

        // Obsidian: diamond pickaxe = 188 ticks (9.4s), iron pickaxe cannot harvest (/100) = 834 ticks.
        assert_eq!(ticks_to_break(49 << 4, DIAMOND_PICK, true, false), 188);
        assert_eq!(ticks_to_break(49 << 4, IRON_PICK, true, false), 834);

        // Cobweb: sword and shears both 15.0 / 4.0 / 30.0 = 0.125 -> 8 ticks.
        assert_eq!(ticks_to_break(30 << 4, DIAMOND_SWORD, true, false), 8);
        assert_eq!(ticks_to_break(30 << 4, SHEARS, true, false), 8);

        // Leaves with shears: 15.0 / 0.2 / 30.0 = 2.5 >= 1.0 -> instant (1 tick).
        assert_eq!(ticks_to_break(blocks::OAK_LEAVES, SHEARS, true, false), 1);

        // Wool with shears: 5.0 / 0.8 / 30.0 -> 5 ticks.
        assert_eq!(ticks_to_break(35 << 4, SHEARS, true, false), 5);
    }

    #[test]
    fn bedrock_is_unbreakable_in_survival() {
        assert_eq!(
            block_break_damage_per_tick(blocks::BEDROCK, DIAMOND_PICK, true, false, 2),
            0.0
        );
        assert_eq!(
            block_break_damage_per_tick(166 << 4, DIAMOND_PICK, true, false, 2), // barrier
            0.0
        );

        let mut world = ClientWorld::new();
        let pos = BlockPos::new(0, 0, 0);
        world.set_block(pos.x, pos.y, pos.z, blocks::BEDROCK);
        let mut tracker = BlockBreakTracker::new();

        for tick in 0..200 {
            let events = tracker.tick_mining(
                &world,
                Some((pos, Face::Up)),
                true,
                DIAMOND_PICK,
                false,
                true,
                false,
            );
            if tick == 0 {
                assert_eq!(events, vec![MiningEvent::StartDig(pos, Face::Up)]);
            } else {
                assert!(events.is_empty(), "bedrock must never finish breaking");
            }
            assert_eq!(tracker.active_crack(), None, "unbreakable block must not crack");
        }
    }

    #[test]
    fn creative_instant_break_and_5_tick_hit_delay() {
        let mut world = ClientWorld::new();
        let pos_a = BlockPos::new(1, 64, 0);
        let pos_b = BlockPos::new(2, 64, 0);
        // Even bedrock breaks instantly in creative!
        world.set_block(pos_a.x, pos_a.y, pos_a.z, blocks::BEDROCK);
        world.set_block(pos_b.x, pos_b.y, pos_b.z, blocks::STONE);

        let mut tracker = BlockBreakTracker::new();

        // Tick 1: instant break of bedrock in creative -> StartDig ONLY (no FinishDig), hit delay = 5.
        let ev1 = tracker.tick_mining(&world, Some((pos_a, Face::North)), true, HAND, true, true, false);
        assert_eq!(ev1, vec![MiningEvent::StartDig(pos_a, Face::North)]);
        assert_eq!(tracker.block_hit_delay(), BLOCK_HIT_DELAY_TICKS);
        assert_eq!(tracker.active_crack(), None);

        // Next 5 ticks while holding LMB on pos_b: blocked by `blockHitDelay = 5`.
        for _ in 0..5 {
            let ev = tracker.tick_mining(&world, Some((pos_b, Face::North)), true, HAND, true, true, false);
            assert!(ev.is_empty(), "expected 5-tick blockHitDelay cooldown");
        }

        // Tick 7 (after 5 delay ticks): pos_b breaks immediately with StartDig ONLY!
        let ev7 = tracker.tick_mining(&world, Some((pos_b, Face::North)), true, HAND, true, true, false);
        assert_eq!(ev7, vec![MiningEvent::StartDig(pos_b, Face::North)]);
    }

    #[test]
    fn air_water_penalties_and_haste_bonus() {
        let base = block_break_damage_per_tick(blocks::STONE, IRON_PICK, true, false, 0);
        let air = block_break_damage_per_tick(blocks::STONE, IRON_PICK, false, false, 0);
        let water = block_break_damage_per_tick(blocks::STONE, IRON_PICK, true, true, 0);
        let both = block_break_damage_per_tick(blocks::STONE, IRON_PICK, false, true, 0);
        let haste1 = block_break_damage_per_tick(blocks::STONE, IRON_PICK, true, false, 1);
        let haste2 = block_break_damage_per_tick(blocks::STONE, IRON_PICK, true, false, 2);

        assert!((air - base * 0.2).abs() < 1e-6, "air={air}, base*0.2={}", base * 0.2);
        assert!((water - base * 0.2).abs() < 1e-6, "water={water}, base*0.2={}", base * 0.2);
        assert!((both - base * 0.04).abs() < 1e-6, "both={both}, base*0.04={}", base * 0.04);
        assert!((haste1 - base * 1.2).abs() < 1e-6);
        assert!((haste2 - base * 1.4).abs() < 1e-6);
    }

    #[test]
    fn destroy_stage_progression_covers_0_through_8_and_none_below_0_1() {
        let mut world = ClientWorld::new();
        let pos = BlockPos::new(5, 64, -3);
        world.set_block(pos.x, pos.y, pos.z, blocks::STONE);
        let mut tracker = BlockBreakTracker::new();

        let mut seen_stages = Vec::new();
        let mut saw_none_below_tenth = false;
        let mut finished = false;
        for _ in 0..200 {
            let events = tracker.tick_mining(&world, Some((pos, Face::West)), true, HAND, false, true, false);
            if events.contains(&MiningEvent::FinishDig(pos, Face::West)) {
                finished = true;
                assert_eq!(tracker.active_crack(), None);
                break;
            }
            if tracker.progress() < 0.1 {
                assert_eq!(tracker.active_crack(), None);
                saw_none_below_tenth = true;
            } else {
                let (crack_pos, stage) = tracker.active_crack().expect("expected active crack");
                assert_eq!(crack_pos, pos);
                assert!(stage <= 8);
                if seen_stages.last().copied() != Some(stage) {
                    seen_stages.push(stage);
                }
            }
        }

        assert!(finished);
        assert!(saw_none_below_tenth);
        assert_eq!(seen_stages, vec![0, 1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn abort_on_target_switch_and_lmb_release_and_item_switch() {
        let mut world = ClientWorld::new();
        let pos_a = BlockPos::new(0, 64, 0);
        let pos_b = BlockPos::new(1, 64, 0);
        world.set_block(pos_a.x, pos_a.y, pos_a.z, blocks::STONE);
        world.set_block(pos_b.x, pos_b.y, pos_b.z, blocks::STONE);

        let mut tracker = BlockBreakTracker::new();

        // Start digging pos_a with iron pickaxe for 3 ticks.
        let ev1 = tracker.tick_mining(&world, Some((pos_a, Face::Up)), true, IRON_PICK, false, true, false);
        assert_eq!(ev1, vec![MiningEvent::StartDig(pos_a, Face::Up)]);
        assert!(tracker.tick_mining(&world, Some((pos_a, Face::Up)), true, IRON_PICK, false, true, false).is_empty());
        assert!(tracker.tick_mining(&world, Some((pos_a, Face::Up)), true, IRON_PICK, false, true, false).is_empty());
        assert!(tracker.active_crack().is_some());

        // Switch target to pos_b -> AbortDig(pos_a, Face::East) + StartDig(pos_b, Face::East), progress resets to 0.0 (no FastBreak tick-0 damage).
        let ev_switch = tracker.tick_mining(&world, Some((pos_b, Face::East)), true, IRON_PICK, false, true, false);
        assert_eq!(
            ev_switch,
            vec![
                MiningEvent::AbortDig(pos_a, Face::East),
                MiningEvent::StartDig(pos_b, Face::East),
            ]
        );
        assert_eq!(tracker.current_block().map(|(p, _)| p), Some(pos_b));
        assert!((tracker.progress() - 0.0).abs() < 1e-6);

        // Switch held item mid-dig on pos_b -> AbortDig(pos_b, Face::East) + StartDig(pos_b, Face::East) fresh.
        let ev_item = tracker.tick_mining(&world, Some((pos_b, Face::East)), true, DIAMOND_PICK, false, true, false);
        assert_eq!(
            ev_item,
            vec![
                MiningEvent::AbortDig(pos_b, Face::East),
                MiningEvent::StartDig(pos_b, Face::East),
            ]
        );

        // Release LMB -> AbortDig(pos_b, Face::Down) per vanilla `PlayerControllerMP.resetBlockRemoving`, active_crack becomes None.
        let ev_rel = tracker.tick_mining(&world, Some((pos_b, Face::East)), false, DIAMOND_PICK, false, true, false);
        assert_eq!(ev_rel, vec![MiningEvent::AbortDig(pos_b, Face::Down)]);
        assert_eq!(tracker.active_crack(), None);
    }

    #[test]
    fn survival_5_tick_delay_between_consecutive_breaks() {
        let mut world = ClientWorld::new();
        let pos_a = BlockPos::new(0, 64, 0);
        let pos_b = BlockPos::new(1, 64, 0);
        world.set_block(pos_a.x, pos_a.y, pos_a.z, blocks::STONE);
        world.set_block(pos_b.x, pos_b.y, pos_b.z, blocks::STONE);

        let mut tracker = BlockBreakTracker::new();

        // Diamond pickaxe breaks stone in 6 ticks on a fresh click.
        for tick in 1..=6 {
            let ev = tracker.tick_mining_with_click(
                &world,
                Some((pos_a, Face::Up)),
                true,
                DIAMOND_PICK,
                false,
                true,
                false,
                tick == 1,
            );
            if tick == 1 {
                assert_eq!(ev, vec![MiningEvent::StartDig(pos_a, Face::Up)]);
            } else if tick == 6 {
                assert_eq!(ev, vec![MiningEvent::FinishDig(pos_a, Face::Up)]);
            } else {
                assert!(ev.is_empty());
            }
        }
        assert_eq!(tracker.block_hit_delay(), 5);

        // Next 5 ticks while holding LMB on pos_b must wait out block_hit_delay.
        for _ in 0..5 {
            let ev = tracker.tick_mining(&world, Some((pos_b, Face::Up)), true, DIAMOND_PICK, false, true, false);
            assert!(ev.is_empty());
        }

        // Next tick starts digging pos_b!
        let ev_start_b = tracker.tick_mining(&world, Some((pos_b, Face::Up)), true, DIAMOND_PICK, false, true, false);
        assert_eq!(ev_start_b, vec![MiningEvent::StartDig(pos_b, Face::Up)]);
    }

    #[test]
    fn survival_instant_break_torch_emits_only_start_dig() {
        let mut world = ClientWorld::new();
        let pos = BlockPos::new(0, 64, 0);
        world.set_block(pos.x, pos.y, pos.z, 50 << 4); // torch (hardness 0.0)
        let mut tracker = BlockBreakTracker::new();

        let ev = tracker.tick_mining(&world, Some((pos, Face::South)), true, HAND, false, true, false);
        assert_eq!(ev, vec![MiningEvent::StartDig(pos, Face::South)]);
        assert_eq!(tracker.active_crack(), None);
    }

    #[test]
    fn efficiency_mining_fatigue_and_aqua_affinity_exact_189() {
        // Efficiency adds `lvl^2 + 1` ONLY when base tool speed > 1.0.
        // Diamond pickaxe on stone (base speed 8.0, hardness 1.5, harvestable / 30.0):
        for (lvl, bonus) in [(1u8, 2.0f32), (2, 5.0), (3, 10.0), (4, 17.0), (5, 26.0)] {
            let dmg = block_break_damage_per_tick_with_modifiers(
                blocks::STONE,
                DIAMOND_PICK,
                true,
                false,
                MiningModifiers {
                    efficiency_level: lvl,
                    ..Default::default()
                },
            );
            let expected = (8.0 + bonus) / 1.5 / 30.0;
            assert!((dmg - expected).abs() < 1e-6, "eff {lvl}: got {dmg}, expected {expected}");
        }

        // Efficiency does NOT apply on ineffective blocks (diamond pickaxe on dirt -> speed 1.0).
        let eff5_on_dirt = block_break_damage_per_tick_with_modifiers(
            blocks::DIRT,
            DIAMOND_PICK,
            true,
            false,
            MiningModifiers {
                efficiency_level: 5,
                ..Default::default()
            },
        );
        let base_on_dirt = block_break_damage_per_tick(blocks::DIRT, DIAMOND_PICK, true, false, 0);
        assert_eq!(eff5_on_dirt, base_on_dirt);

        // Efficiency V Diamond Pickaxe + Haste II instant-mines stone:
        // (8 + 26) * 1.4 / 1.5 / 30 = 1.0577778 >= 1.0!
        let mut world = ClientWorld::new();
        let pos = BlockPos::new(0, 64, 0);
        world.set_block(pos.x, pos.y, pos.z, blocks::STONE);
        let mut tracker = BlockBreakTracker::new();
        tracker.set_efficiency_level(5);
        tracker.set_haste_level(2);
        let ev = tracker.tick_mining(&world, Some((pos, Face::Up)), true, DIAMOND_PICK, false, true, false);
        assert_eq!(ev, vec![MiningEvent::StartDig(pos, Face::Up)]);
        assert_eq!(tracker.block_hit_delay(), 0, "survival instamine has no 5-tick delay");

        // Exact vanilla 1.8.9 Mining Fatigue multipliers: 0.3, 0.09, 0.0027, 0.00081.
        let base = block_break_damage_per_tick(blocks::STONE, DIAMOND_PICK, true, false, 0);
        for (lvl, mul) in [
            (1u8, 0.3_f32),
            (2, 0.09_f32),
            (3, 0.0027_f32),
            (4, 8.1e-4_f32),
            (5, 8.1e-4_f32),
        ] {
            let dmg = block_break_damage_per_tick_with_modifiers(
                blocks::STONE,
                DIAMOND_PICK,
                true,
                false,
                MiningModifiers {
                    mining_fatigue_level: lvl,
                    ..Default::default()
                },
            );
            assert!(
                (dmg - base * mul).abs() < 1e-7,
                "fatigue {lvl}: got {dmg}, expected {}",
                base * mul
            );
        }

        // Aqua Affinity negates underwater `/ 5.0` penalty while preserving airborne `/ 5.0` penalty.
        let water_aqua = block_break_damage_per_tick_with_modifiers(
            blocks::STONE,
            DIAMOND_PICK,
            true,
            true,
            MiningModifiers {
                aqua_affinity: true,
                ..Default::default()
            },
        );
        assert!((water_aqua - base).abs() < 1e-6);

        let water_air_aqua = block_break_damage_per_tick_with_modifiers(
            blocks::STONE,
            DIAMOND_PICK,
            false,
            true,
            MiningModifiers {
                aqua_affinity: true,
                ..Default::default()
            },
        );
        assert!((water_air_aqua - base * 0.2).abs() < 1e-6);
    }

    #[test]
    fn creative_sword_cannot_break_blocks() {
        let mut world = ClientWorld::new();
        let pos = BlockPos::new(0, 64, 0);
        world.set_block(pos.x, pos.y, pos.z, blocks::STONE);
        let mut tracker = BlockBreakTracker::new();

        // Exact vanilla PlayerControllerMP.clickBlock (lines 148-151): Creative sword still sends
        // C07(0) START_DESTROY_BLOCK and sets block_hit_delay = 5, while onPlayerDestroyBlock returns
        // false (was_instant_break == false) so the block is NOT broken!
        let ev = tracker.tick_mining(&world, Some((pos, Face::Up)), true, DIAMOND_SWORD, true, true, false);
        assert_eq!(ev, vec![MiningEvent::StartDig(pos, Face::Up)]);
        assert!(!tracker.was_instant_break(), "swords must not break blocks in creative mode");
        assert_eq!(tracker.block_hit_delay(), 5);
    }

    #[test]
    fn block_reach_distance_matches_player_controller_mp() {
        assert_eq!(block_reach_distance(false), 4.5);
        assert_eq!(block_reach_distance(true), 5.0);
    }

    #[test]
    fn ore_mining_tick_counts_and_harvest_levels_exact_189() {
        const GOLD_ORE: u16 = 14 << 4;
        const IRON_ORE: u16 = 15 << 4;
        const COAL_ORE: u16 = 16 << 4;
        const LAPIS_ORE: u16 = 21 << 4;
        const OBSIDIAN: u16 = 49 << 4;
        const DIAMOND_ORE: u16 = 56 << 4;
        const REDSTONE_ORE: u16 = 73 << 4;
        const LIT_REDSTONE_ORE: u16 = 74 << 4;
        const EMERALD_ORE: u16 = 129 << 4;
        const QUARTZ_ORE: u16 = 153 << 4;

        // Verify exact 1.8.9 Block.java hardness (3.0F) and ItemPickaxe.java harvest levels for all ores.
        for &(ore, min_lvl) in &[
            (COAL_ORE, 0u8),
            (QUARTZ_ORE, 0),
            (IRON_ORE, 1),
            (LAPIS_ORE, 1),
            (GOLD_ORE, 2),
            (DIAMOND_ORE, 2),
            (REDSTONE_ORE, 2),
            (LIT_REDSTONE_ORE, 2),
            (EMERALD_ORE, 2),
        ] {
            assert_eq!(mining_props(ore), pick(3.0, min_lvl));
        }

        // Exact vanilla 1.8.9 Iron Ore (hardness 3.0, harvest level 1) break times:
        // - Diamond Pickaxe (speed 8.0, can harvest): 8 / 3 / 30 = 0.08888889 -> 12 ticks (0.60s)
        // - Iron Pickaxe (speed 6.0, can harvest):    6 / 3 / 30 = 0.06666667 -> 15 ticks (0.75s)
        // - Stone Pickaxe (speed 4.0, can harvest):   4 / 3 / 30 = 0.04444445 -> 23 ticks (1.15s)
        // - Wood Pickaxe (speed 2.0, CANNOT harvest): 2 / 3 / 100 = 0.006666667 -> 151 ticks (analytic 150.0 = 7.5s)
        // - Gold Pickaxe (speed 12.0, CANNOT harvest): 12 / 3 / 100 = 0.04 -> 25 ticks (1.25s)
        assert!(
            (block_break_damage_per_tick(IRON_ORE, DIAMOND_PICK, true, false, 0)
                - (8.0 / 3.0 / 30.0))
                .abs()
                < 1e-6
        );
        assert_eq!(ticks_to_break(IRON_ORE, DIAMOND_PICK, true, false), 12);
        assert_eq!(ticks_to_break(IRON_ORE, IRON_PICK, true, false), 15);
        assert_eq!(ticks_to_break(IRON_ORE, STONE_PICK, true, false), 23);
        assert_eq!(ticks_to_break(IRON_ORE, WOOD_PICK, true, false), 151);
        assert_eq!(ticks_to_break(IRON_ORE, GOLD_PICK, true, false), 25);

        // Exact vanilla 1.8.9 Diamond Ore (hardness 3.0, harvest level 2) break times:
        // - Diamond Pickaxe: 12 ticks (0.60s)
        // - Iron Pickaxe:    15 ticks (0.75s)
        // - Stone Pickaxe (CANNOT harvest -> /100): 4 / 3 / 100 = 0.013333333f32; in exact
        //   IEEE-754 f32 accumulation (matching Java `curBlockDamageMP += dmg`), 75 additions
        //   sum to 0.99999994 < 1.0 -> breaks on tick 76 (analytic 1/dmg = 75.0 = 3.75s).
        // - Wood Pickaxe (CANNOT harvest -> /100):  151 ticks (7.55s)
        assert_eq!(ticks_to_break(DIAMOND_ORE, DIAMOND_PICK, true, false), 12);
        assert_eq!(ticks_to_break(DIAMOND_ORE, IRON_PICK, true, false), 15);
        let stone_on_diamond_dmg =
            block_break_damage_per_tick(DIAMOND_ORE, STONE_PICK, true, false, 0);
        assert!(((1.0 / stone_on_diamond_dmg) - 75.0).abs() < 1e-4);
        assert_eq!(ticks_to_break(DIAMOND_ORE, STONE_PICK, true, false), 76);
        assert_eq!(ticks_to_break(DIAMOND_ORE, WOOD_PICK, true, false), 151);

        // Exact vanilla 1.8.9 Coal Ore (harvest level 0): Wood Pickaxe CAN harvest -> 2 / 3 / 30 -> 45 ticks (2.25s).
        assert_eq!(ticks_to_break(COAL_ORE, WOOD_PICK, true, false), 45);

        // Exact vanilla 1.8.9 Obsidian (hardness 50.0, harvest level 3):
        // - Diamond Pickaxe (can harvest): 8 / 50 / 30 -> 188 ticks (9.40s)
        // - Iron Pickaxe (cannot harvest): 6 / 50 / 100 -> 834 ticks (41.70s)
        // - Stone Pickaxe (cannot harvest): 4 / 50 / 100 -> 1250 ticks (62.50s)
        assert_eq!(ticks_to_break(OBSIDIAN, DIAMOND_PICK, true, false), 188);
        assert_eq!(ticks_to_break(OBSIDIAN, IRON_PICK, true, false), 834);
        assert_eq!(ticks_to_break(OBSIDIAN, STONE_PICK, true, false), 1250);

        // Airborne and underwater `/ 5.0` penalties on Iron Ore with Diamond Pickaxe:
        // (8 / 5) / 3 / 30 = 0.01777778 -> 57 ticks; both (/ 25) -> 282 ticks.
        assert_eq!(ticks_to_break(IRON_ORE, DIAMOND_PICK, false, false), 57);
        assert_eq!(ticks_to_break(IRON_ORE, DIAMOND_PICK, true, true), 57);
        assert_eq!(ticks_to_break(IRON_ORE, DIAMOND_PICK, false, true), 282);
    }

    #[test]
    fn wave1b_lmb_release_preserves_hit_delay_and_aqua_affinity_keeps_same_dig() {
        let mut world = ClientWorld::new();
        let pos_a = BlockPos::new(2, 64, 2);
        let pos_b = BlockPos::new(3, 64, 2);
        world.set_block(pos_a.x, pos_a.y, pos_a.z, blocks::STONE);
        world.set_block(pos_b.x, pos_b.y, pos_b.z, blocks::STONE);

        let mut tracker = BlockBreakTracker::new();
        // Break pos_a in Creative to arm 5-tick block_hit_delay.
        let ev = tracker.tick_mining(&world, Some((pos_a, Face::Up)), true, DIAMOND_PICK, true, true, false);
        assert_eq!(ev, vec![MiningEvent::StartDig(pos_a, Face::Up)]);
        assert_eq!(tracker.block_hit_delay(), 5);

        // Releasing LMB must NOT zero block_hit_delay (PlayerControllerMP.java:180-188)!
        tracker.tick_mining(&world, Some((pos_b, Face::Up)), false, DIAMOND_PICK, false, true, false);
        assert_eq!(tracker.block_hit_delay(), 5);

        // Toggling helmet aqua_affinity mid-dig must NOT abort/restart same_dig!
        let mut survival = BlockBreakTracker::new();
        let ev1 = survival.tick_mining_with_click(&world, Some((pos_b, Face::Up)), true, DIAMOND_PICK, false, true, true, true);
        assert_eq!(ev1, vec![MiningEvent::StartDig(pos_b, Face::Up)]);
        let dmg1 = survival.cur_damage;
        assert!(dmg1 > 0.0);

        survival.set_modifiers(MiningModifiers {
            aqua_affinity: true,
            ..Default::default()
        });
        let ev2 = survival.tick_mining(&world, Some((pos_b, Face::Up)), true, DIAMOND_PICK, false, true, true);
        assert!(ev2.is_empty(), "aqua_affinity change must not abort/restart active dig");
        assert!(survival.cur_damage > dmg1);
    }

    #[test]
    fn creative_rapid_single_clicks_have_zero_delay_while_continuous_hold_waits_5_ticks() {
        let mut world = ClientWorld::new();
        let pos_a = BlockPos::new(10, 64, 10);
        let pos_b = BlockPos::new(11, 64, 10);
        let pos_c = BlockPos::new(12, 64, 10);
        world.set_block(pos_a.x, pos_a.y, pos_a.z, blocks::STONE);
        world.set_block(pos_b.x, pos_b.y, pos_b.z, blocks::STONE);
        world.set_block(pos_c.x, pos_c.y, pos_c.z, blocks::STONE);

        let mut tracker = BlockBreakTracker::new();

        // Click 1 on pos_a -> instant break, arms 5-tick delay.
        let ev1 = tracker.tick_mining_with_click(
            &world,
            Some((pos_a, Face::Up)),
            true,
            HAND,
            true,
            true,
            false,
            true,
        );
        assert_eq!(ev1, vec![MiningEvent::StartDig(pos_a, Face::Up)]);
        assert!(tracker.was_instant_break());
        assert_eq!(tracker.block_hit_delay(), BLOCK_HIT_DELAY_TICKS);

        // Release LMB for 1 tick (delay remains 5 per resetBlockRemoving).
        let ev_rel = tracker.tick_mining_with_click(
            &world,
            Some((pos_b, Face::Up)),
            false,
            HAND,
            true,
            true,
            false,
            false,
        );
        assert!(ev_rel.is_empty());
        assert_eq!(tracker.block_hit_delay(), BLOCK_HIT_DELAY_TICKS);

        // Fresh click on pos_b immediately on the next tick -> 0-tick delay (clickBlock)!
        let ev2 = tracker.tick_mining_with_click(
            &world,
            Some((pos_b, Face::Up)),
            true,
            HAND,
            true,
            true,
            false,
            true,
        );
        assert_eq!(ev2, vec![MiningEvent::StartDig(pos_b, Face::Up)]);
        assert!(tracker.was_instant_break());
        assert_eq!(tracker.block_hit_delay(), BLOCK_HIT_DELAY_TICKS);

        // Holding LMB continuously on pos_c (fresh_click = false) must wait 5 ticks!
        for _ in 0..5 {
            let ev_hold = tracker.tick_mining_with_click(
                &world,
                Some((pos_c, Face::Up)),
                true,
                HAND,
                true,
                true,
                false,
                false,
            );
            assert!(ev_hold.is_empty(), "continuous hold must throttle via 5-tick blockHitDelay");
        }
        let ev3 = tracker.tick_mining_with_click(
            &world,
            Some((pos_c, Face::Up)),
            true,
            HAND,
            true,
            true,
            false,
            false,
        );
        assert_eq!(ev3, vec![MiningEvent::StartDig(pos_c, Face::Up)]);
    }

    #[test]
    fn vanilla_189_tool_dig_speed_and_can_harvest_block_parity() {
        // Pickaxes vs Bedrock (Material.rock): getStrVsBlock = efficiency, canHarvest = true,
        // while survival break damage stays 0.0 (hardness = -1.0).
        for (pick_id, expected_speed) in [
            (WOOD_PICK, 2.0),
            (STONE_PICK, 4.0),
            (IRON_PICK, 6.0),
            (DIAMOND_PICK, 8.0),
            (GOLD_PICK, 12.0),
        ] {
            assert_eq!(tool_dig_speed(pick_id, blocks::BEDROCK), expected_speed);
            assert!(tool_can_harvest_block(pick_id, blocks::BEDROCK));
            assert_eq!(block_break_damage_per_tick(blocks::BEDROCK, pick_id, true, false, 0), 0.0);
        }
        // Barrier (166, Material.barrier): NOT rock/iron/anvil -> speed 1.0, canHarvest = false.
        assert_eq!(tool_dig_speed(DIAMOND_PICK, 166 << 4), 1.0);
        assert!(!tool_can_harvest_block(DIAMOND_PICK, 166 << 4));

        // Pickaxe vs Rail (66) & Ice (79): speed = efficiency (EFFECTIVE_ON), Item.canHarvestBlock = false,
        // player_can_harvest_block = true (isToolNotRequired).
        assert_eq!(tool_dig_speed(DIAMOND_PICK, 66 << 4), 8.0);
        assert!(!tool_can_harvest_block(DIAMOND_PICK, 66 << 4));
        assert!(player_can_harvest_block(DIAMOND_PICK, 66 << 4));
        assert_eq!(tool_dig_speed(DIAMOND_PICK, 79 << 4), 8.0);
        assert!(!tool_can_harvest_block(DIAMOND_PICK, 79 << 4));

        // Shears: 15.0 on leaves/web, 5.0 on wool; canHarvest on web (30), redstone_wire (55), tripwire (132).
        assert_eq!(tool_dig_speed(SHEARS, 35 << 4), 5.0);
        assert_eq!(tool_dig_speed(SHEARS, 30 << 4), 15.0);
        assert_eq!(tool_dig_speed(SHEARS, blocks::OAK_LEAVES), 15.0);
        assert!(tool_can_harvest_block(SHEARS, 30 << 4));
        assert!(tool_can_harvest_block(SHEARS, 55 << 4));
        assert!(tool_can_harvest_block(SHEARS, 132 << 4));
        assert!(!tool_can_harvest_block(SHEARS, 35 << 4));

        // Sword: 15.0 + canHarvest on web (30); 1.5 on leaves/plants/vine/gourds (incl. tallgrass/flowers/sapling).
        assert_eq!(tool_dig_speed(DIAMOND_SWORD, 30 << 4), 15.0);
        assert!(tool_can_harvest_block(DIAMOND_SWORD, 30 << 4));
        for bid in [6u16, 18, 31, 32, 37, 38, 59, 83, 106, 111, 161, 175] {
            assert_eq!(tool_dig_speed(DIAMOND_SWORD, bid << 4), 1.5, "sword speed on block {bid}");
            assert!(!tool_can_harvest_block(DIAMOND_SWORD, bid << 4));
        }

        // Axe: full efficiency on planks, chest, and Material.plants/vine; ItemAxe.canHarvestBlock is always false.
        assert_eq!(tool_dig_speed(DIAMOND_AXE, blocks::OAK_PLANKS), 8.0);
        assert_eq!(tool_dig_speed(DIAMOND_AXE, 54 << 4), 8.0);
        assert_eq!(tool_dig_speed(DIAMOND_AXE, 6 << 4), 8.0);
        assert_eq!(tool_dig_speed(DIAMOND_AXE, 31 << 4), 8.0);
        assert!(!tool_can_harvest_block(DIAMOND_AXE, blocks::OAK_PLANKS));

        // Shovel: snow_layer (78) & snow (80) canHarvest = true; dirt/sand canHarvest = false (not required).
        assert_eq!(tool_dig_speed(IRON_SHOVEL, 78 << 4), 6.0);
        assert!(tool_can_harvest_block(IRON_SHOVEL, 78 << 4));
        assert!(tool_can_harvest_block(IRON_SHOVEL, 80 << 4));
        assert!(!tool_can_harvest_block(IRON_SHOVEL, blocks::DIRT));

        // Hoe (293 = diamond_hoe): speed 1.0, canHarvest = false everywhere.
        assert_eq!(tool_dig_speed(293, blocks::DIRT), 1.0);
        assert!(!tool_can_harvest_block(293, blocks::DIRT));
    }

    #[test]
    fn pass1_is_hitting_position_signature_reset_and_step_sound_cadence() {
        let mut world = ClientWorld::new();
        let pos = BlockPos::new(1, 64, 1);
        world.set_block(pos.x, pos.y, pos.z, blocks::STONE);
        let mut tracker = BlockBreakTracker::new();

        // Fresh dig on stone with pickaxe signature 0xAA: tick 0 fires step sound (counter 0 % 4 == 0)
        tracker.set_held_item_signature(Some(0xAA));
        let ev0 = tracker.tick_mining_with_click(
            &world,
            Some((pos, Face::Up)),
            true,
            DIAMOND_PICK,
            false,
            true,
            false,
            true,
        );
        assert_eq!(ev0, vec![MiningEvent::StartDig(pos, Face::Up)]);
        assert!(tracker.should_play_step_sound());

        // Ticks 1, 2, 3: no step sound; tick 4: step sound fires again!
        for t in 1..=4 {
            let ev = tracker.tick_mining_with_click(
                &world,
                Some((pos, Face::Up)),
                true,
                DIAMOND_PICK,
                false,
                true,
                false,
                false,
            );
            assert!(ev.is_empty());
            assert_eq!(tracker.should_play_step_sound(), t == 4, "tick {t}");
        }

        // Changing NBT signature (same item_id 278!) resets dig progress and sends AbortDig + StartDig
        tracker.set_held_item_signature(Some(0xBB));
        let ev_reset = tracker.tick_mining_with_click(
            &world,
            Some((pos, Face::Up)),
            true,
            DIAMOND_PICK,
            false,
            true,
            false,
            false,
        );
        assert_eq!(
            ev_reset,
            vec![MiningEvent::AbortDig(pos, Face::Up), MiningEvent::StartDig(pos, Face::Up)]
        );
    }
}
