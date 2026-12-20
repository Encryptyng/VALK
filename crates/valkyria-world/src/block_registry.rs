//! Complete Minecraft 1.8.9 block registry (IDs `0..=197` matching `net.minecraft.block.Block`).
//!
//! Provides fast `O(1)` property lookup (`block_props`) and exact `1.8.9.jar`
//! `assets/minecraft/textures/blocks/*.png` basename + biome tint lookup (`face_texture_and_tint`).

use valkyria_core::Face;

/// Total number of numeric block IDs registered in vanilla Minecraft 1.8.9 (`0..=197`).
pub const BLOCK_ID_COUNT: usize = 198;

/// World render pass matching 1.8.9 `EnumWorldBlockLayer` (with `CutoutMipped` folded into `Cutout`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderLayer {
    Solid,
    Cutout,
    Translucent,
}

/// Simplified geometric shape for chunk meshing and collision queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockShape {
    Empty,
    FullCube,
    Cross,
    SlabBottom,
    Liquid,
    Torch,
    FlatLayer,
}

/// Biome/block tint category applied to a block face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TintKind {
    None,
    Grass,
    Foliage,
    Water,
}

/// Static + metadata-adjusted properties of a Minecraft 1.8.9 block state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockProps {
    pub id: u16,
    pub name: &'static str,
    pub opaque: bool,
    pub solid_collision: bool,
    pub layer: RenderLayer,
    pub shape: BlockShape,
    pub slipperiness: f32,
    pub light_emission: u8,
    /// Exact vanilla 1.8.9 `Block.lightOpacity` (`0..=255`: `255` opaque/slabs/stairs/farmland,
    /// `3` water/ice, `1` leaves/web, `0` air/glass/torches/other transparent blocks).
    pub light_opacity: u8,
}

#[allow(clippy::too_many_arguments)]
const fn define_block(
    id: u16,
    name: &'static str,
    opaque: bool,
    solid_collision: bool,
    layer: RenderLayer,
    shape: BlockShape,
    slipperiness: f32,
    light_emission: u8,
) -> BlockProps {
    BlockProps {
        id,
        name,
        opaque,
        solid_collision,
        layer,
        shape,
        slipperiness,
        light_emission,
        light_opacity: if opaque { 255 } else { 0 },
    }
}

#[allow(clippy::too_many_arguments)]
const fn block_with_opacity(
    id: u16,
    name: &'static str,
    opaque: bool,
    solid_collision: bool,
    layer: RenderLayer,
    shape: BlockShape,
    slipperiness: f32,
    light_emission: u8,
    light_opacity: u8,
) -> BlockProps {
    BlockProps {
        id,
        name,
        opaque,
        solid_collision,
        layer,
        shape,
        slipperiness,
        light_emission,
        light_opacity,
    }
}

/// Standard opaque full solid cube with default slipperiness `0.6`, `0` light emission,
/// and `255` light opacity.
const fn solid(id: u16, name: &'static str) -> BlockProps {
    define_block(id, name, true, true, RenderLayer::Solid, BlockShape::FullCube, 0.6, 0)
}

/// Standard opaque full solid cube with light emission and `255` light opacity.
const fn solid_lit(id: u16, name: &'static str, light: u8) -> BlockProps {
    define_block(id, name, true, true, RenderLayer::Solid, BlockShape::FullCube, 0.6, light)
}

/// Non-opaque solid-collision block rendered on `Solid` layer (e.g. fences, chests) with `0` light opacity.
const fn partial_solid(id: u16, name: &'static str, shape: BlockShape, light: u8) -> BlockProps {
    define_block(id, name, false, true, RenderLayer::Solid, shape, 0.6, light)
}

/// Non-opaque solid-collision block rendered on `Solid` layer with vanilla `setLightOpacity(255)`
/// (half slabs, stairs, and farmland).
const fn partial_solid_op255(id: u16, name: &'static str, shape: BlockShape, light: u8) -> BlockProps {
    block_with_opacity(id, name, false, true, RenderLayer::Solid, shape, 0.6, light, 255)
}

/// Cross-shaped plant/billboard block (cutout, non-opaque, no collision, `0` light opacity).
const fn cross(id: u16, name: &'static str, light: u8) -> BlockProps {
    define_block(id, name, false, false, RenderLayer::Cutout, BlockShape::Cross, 0.6, light)
}

/// Exact table of all 198 numeric block IDs (`0..=197`) registered in 1.8.9 `Block.java`.
const BLOCK_TABLE: [BlockProps; BLOCK_ID_COUNT] = [
    // 0: air
    define_block(0, "air", false, false, RenderLayer::Solid, BlockShape::Empty, 0.6, 0),
    // 1..=5
    solid(1, "stone"),
    solid(2, "grass"),
    solid(3, "dirt"),
    solid(4, "cobblestone"),
    solid(5, "planks"),
    // 6: sapling
    cross(6, "sapling", 0),
    // 7: bedrock
    solid(7, "bedrock"),
    // 8..=11: liquids (water lightOpacity=3; lava lightOpacity=0, lightValue=15)
    block_with_opacity(8, "flowing_water", false, false, RenderLayer::Translucent, BlockShape::Liquid, 0.6, 0, 3),
    block_with_opacity(9, "water", false, false, RenderLayer::Translucent, BlockShape::Liquid, 0.6, 0, 3),
    block_with_opacity(10, "flowing_lava", false, false, RenderLayer::Solid, BlockShape::Liquid, 0.6, 15, 0),
    block_with_opacity(11, "lava", false, false, RenderLayer::Solid, BlockShape::Liquid, 0.6, 15, 0),
    // 12..=17
    solid(12, "sand"),
    solid(13, "gravel"),
    solid(14, "gold_ore"),
    solid(15, "iron_ore"),
    solid(16, "coal_ore"),
    solid(17, "log"),
    // 18: leaves (BlockLeaves sets lightOpacity=1)
    block_with_opacity(18, "leaves", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0, 1),
    // 19: sponge
    solid(19, "sponge"),
    // 20: glass
    define_block(20, "glass", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    // 21..=25
    solid(21, "lapis_ore"),
    solid(22, "lapis_block"),
    solid(23, "dispenser"),
    solid(24, "sandstone"),
    solid(25, "noteblock"),
    // 26: bed
    define_block(26, "bed", false, true, RenderLayer::Cutout, BlockShape::SlabBottom, 0.6, 0),
    // 27..=28: rails
    define_block(27, "golden_rail", false, false, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    define_block(28, "detector_rail", false, false, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    // 29: sticky_piston (BlockPistonBase.isOpaqueCube()==false -> lightOpacity=0)
    block_with_opacity(29, "sticky_piston", false, true, RenderLayer::Solid, BlockShape::FullCube, 0.6, 0, 0),
    // 30..=32: web (lightOpacity=1), tallgrass, deadbush
    block_with_opacity(30, "web", false, false, RenderLayer::Cutout, BlockShape::Cross, 0.6, 0, 1),
    cross(31, "tallgrass", 0),
    cross(32, "deadbush", 0),
    // 33..=36: pistons & wool (BlockPistonBase.isOpaqueCube()==false -> lightOpacity=0; BlockPistonMoving has null collision without TE)
    block_with_opacity(33, "piston", false, true, RenderLayer::Solid, BlockShape::FullCube, 0.6, 0, 0),
    partial_solid(34, "piston_head", BlockShape::FullCube, 0),
    solid(35, "wool"),
    define_block(36, "piston_extension", false, false, RenderLayer::Solid, BlockShape::Empty, 0.6, 0),
    // 37..=40: flowers & mushrooms
    cross(37, "yellow_flower", 0),
    cross(38, "red_flower", 0),
    cross(39, "brown_mushroom", 1),
    cross(40, "red_mushroom", 0),
    // 41..=49
    solid(41, "gold_block"),
    solid(42, "iron_block"),
    solid(43, "double_stone_slab"),
    partial_solid_op255(44, "stone_slab", BlockShape::SlabBottom, 0),
    solid(45, "brick_block"),
    // 46: tnt (`BlockTNT` does NOT override `isOpaqueCube()` -> `opaque: true, light_opacity: 255`)
    block_with_opacity(46, "tnt", true, true, RenderLayer::Solid, BlockShape::FullCube, 0.6, 0, 255),
    solid(47, "bookshelf"),
    solid(48, "mossy_cobblestone"),
    solid(49, "obsidian"),
    // 50..=55
    define_block(50, "torch", false, false, RenderLayer::Cutout, BlockShape::Torch, 0.6, 14),
    define_block(51, "fire", false, false, RenderLayer::Cutout, BlockShape::Cross, 0.6, 15),
    define_block(52, "mob_spawner", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    partial_solid_op255(53, "oak_stairs", BlockShape::FullCube, 0),
    partial_solid(54, "chest", BlockShape::FullCube, 0),
    define_block(55, "redstone_wire", false, false, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    // 56..=62
    solid(56, "diamond_ore"),
    solid(57, "diamond_block"),
    solid(58, "crafting_table"),
    cross(59, "wheat", 0),
    partial_solid_op255(60, "farmland", BlockShape::FullCube, 0),
    solid(61, "furnace"),
    solid_lit(62, "lit_furnace", 13),
    // 63..=72
    define_block(63, "standing_sign", false, false, RenderLayer::Solid, BlockShape::Torch, 0.6, 0),
    define_block(64, "wooden_door", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    define_block(65, "ladder", false, true, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    define_block(66, "rail", false, false, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    partial_solid_op255(67, "stone_stairs", BlockShape::FullCube, 0),
    define_block(68, "wall_sign", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    define_block(69, "lever", false, false, RenderLayer::Solid, BlockShape::Torch, 0.6, 0),
    define_block(70, "stone_pressure_plate", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    define_block(71, "iron_door", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    define_block(72, "wooden_pressure_plate", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    // 73..=82
    solid(73, "redstone_ore"),
    solid_lit(74, "lit_redstone_ore", 9),
    define_block(75, "unlit_redstone_torch", false, false, RenderLayer::Cutout, BlockShape::Torch, 0.6, 0),
    define_block(76, "redstone_torch", false, false, RenderLayer::Cutout, BlockShape::Torch, 0.6, 7),
    define_block(77, "stone_button", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    define_block(78, "snow_layer", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    block_with_opacity(79, "ice", false, true, RenderLayer::Translucent, BlockShape::FullCube, 0.98, 0, 3),
    solid(80, "snow"),
    define_block(81, "cactus", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    solid(82, "clay"),
    // 83..=91
    cross(83, "reeds", 0),
    solid(84, "jukebox"),
    partial_solid(85, "fence", BlockShape::FullCube, 0),
    solid(86, "pumpkin"),
    solid(87, "netherrack"),
    solid(88, "soul_sand"),
    // 89: glowstone (`BlockGlowstone` does NOT override `isOpaqueCube()` -> `opaque: true, light_opacity: 255, light_emission: 15`)
    block_with_opacity(89, "glowstone", true, true, RenderLayer::Solid, BlockShape::FullCube, 0.6, 15, 255),
    define_block(90, "portal", false, false, RenderLayer::Translucent, BlockShape::FullCube, 0.6, 11),
    solid_lit(91, "lit_pumpkin", 15),
    // 92..=100
    define_block(92, "cake", false, true, RenderLayer::Cutout, BlockShape::SlabBottom, 0.6, 0),
    define_block(93, "unpowered_repeater", false, true, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    define_block(94, "powered_repeater", false, true, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    define_block(95, "stained_glass", false, true, RenderLayer::Translucent, BlockShape::FullCube, 0.6, 0),
    define_block(96, "trapdoor", false, true, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    solid(97, "monster_egg"),
    solid(98, "stonebrick"),
    solid(99, "brown_mushroom_block"),
    solid(100, "red_mushroom_block"),
    // 101..=111
    define_block(101, "iron_bars", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    define_block(102, "glass_pane", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    solid(103, "melon_block"),
    cross(104, "pumpkin_stem", 0),
    cross(105, "melon_stem", 0),
    define_block(106, "vine", false, false, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    partial_solid(107, "fence_gate", BlockShape::FullCube, 0),
    partial_solid_op255(108, "brick_stairs", BlockShape::FullCube, 0),
    partial_solid_op255(109, "stone_brick_stairs", BlockShape::FullCube, 0),
    solid(110, "mycelium"),
    define_block(111, "waterlily", false, true, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    // 112..=124
    solid(112, "nether_brick"),
    partial_solid(113, "nether_brick_fence", BlockShape::FullCube, 0),
    partial_solid_op255(114, "nether_brick_stairs", BlockShape::FullCube, 0),
    cross(115, "nether_wart", 0),
    partial_solid(116, "enchanting_table", BlockShape::SlabBottom, 0),
    define_block(117, "brewing_stand", false, true, RenderLayer::Cutout, BlockShape::Cross, 0.6, 1),
    partial_solid(118, "cauldron", BlockShape::FullCube, 0),
    // 119: end_portal (rendered by TileEntityEndPortalRenderer; `Empty` avoids emitting an obsidian slab)
    define_block(119, "end_portal", false, false, RenderLayer::Solid, BlockShape::Empty, 0.6, 15),
    partial_solid(120, "end_portal_frame", BlockShape::FullCube, 1),
    solid(121, "end_stone"),
    partial_solid(122, "dragon_egg", BlockShape::FullCube, 1),
    solid(123, "redstone_lamp"),
    solid_lit(124, "lit_redstone_lamp", 15),
    // 125..=136
    solid(125, "double_wooden_slab"),
    partial_solid_op255(126, "wooden_slab", BlockShape::SlabBottom, 0),
    define_block(127, "cocoa", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    partial_solid_op255(128, "sandstone_stairs", BlockShape::FullCube, 0),
    solid(129, "emerald_ore"),
    partial_solid(130, "ender_chest", BlockShape::FullCube, 7),
    define_block(131, "tripwire_hook", false, false, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    define_block(132, "tripwire", false, false, RenderLayer::Translucent, BlockShape::FlatLayer, 0.6, 0),
    solid(133, "emerald_block"),
    partial_solid_op255(134, "spruce_stairs", BlockShape::FullCube, 0),
    partial_solid_op255(135, "birch_stairs", BlockShape::FullCube, 0),
    partial_solid_op255(136, "jungle_stairs", BlockShape::FullCube, 0),
    // 137..=151
    solid(137, "command_block"),
    define_block(138, "beacon", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 15),
    partial_solid(139, "cobblestone_wall", BlockShape::FullCube, 0),
    define_block(140, "flower_pot", false, true, RenderLayer::Cutout, BlockShape::Cross, 0.6, 0),
    cross(141, "carrots", 0),
    cross(142, "potatoes", 0),
    define_block(143, "wooden_button", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    partial_solid(144, "skull", BlockShape::FullCube, 0),
    partial_solid(145, "anvil", BlockShape::FullCube, 0),
    partial_solid(146, "trapped_chest", BlockShape::FullCube, 0),
    define_block(147, "light_weighted_pressure_plate", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    define_block(148, "heavy_weighted_pressure_plate", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    define_block(149, "unpowered_comparator", false, true, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    define_block(150, "powered_comparator", false, true, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 9),
    partial_solid(151, "daylight_detector", BlockShape::SlabBottom, 0),
    // 152..=164
    solid(152, "redstone_block"),
    solid(153, "quartz_ore"),
    define_block(154, "hopper", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    solid(155, "quartz_block"),
    partial_solid_op255(156, "quartz_stairs", BlockShape::FullCube, 0),
    define_block(157, "activator_rail", false, false, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    solid(158, "dropper"),
    solid(159, "stained_hardened_clay"),
    define_block(160, "stained_glass_pane", false, true, RenderLayer::Translucent, BlockShape::FullCube, 0.6, 0),
    block_with_opacity(161, "leaves2", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0, 1),
    solid(162, "log2"),
    partial_solid_op255(163, "acacia_stairs", BlockShape::FullCube, 0),
    partial_solid_op255(164, "dark_oak_stairs", BlockShape::FullCube, 0),
    // 165..=178
    define_block(165, "slime", false, true, RenderLayer::Translucent, BlockShape::FullCube, 0.8, 0),
    define_block(166, "barrier", false, true, RenderLayer::Solid, BlockShape::Empty, 0.6, 0),
    define_block(167, "iron_trapdoor", false, true, RenderLayer::Cutout, BlockShape::FlatLayer, 0.6, 0),
    solid(168, "prismarine"),
    // 169: sea_lantern (`BlockSeaLantern` does NOT override `isOpaqueCube()` -> `opaque: true, light_opacity: 255, light_emission: 15`)
    block_with_opacity(169, "sea_lantern", true, true, RenderLayer::Solid, BlockShape::FullCube, 0.6, 15, 255),
    solid(170, "hay_block"),
    partial_solid(171, "carpet", BlockShape::FlatLayer, 0),
    solid(172, "hardened_clay"),
    solid(173, "coal_block"),
    define_block(174, "packed_ice", true, true, RenderLayer::Solid, BlockShape::FullCube, 0.98, 0),
    cross(175, "double_plant", 0),
    define_block(176, "standing_banner", false, false, RenderLayer::Solid, BlockShape::Torch, 0.6, 0),
    define_block(177, "wall_banner", false, false, RenderLayer::Solid, BlockShape::FlatLayer, 0.6, 0),
    partial_solid(178, "daylight_detector_inverted", BlockShape::SlabBottom, 0),
    // 179..=197
    solid(179, "red_sandstone"),
    partial_solid_op255(180, "red_sandstone_stairs", BlockShape::FullCube, 0),
    solid(181, "double_stone_slab2"),
    partial_solid_op255(182, "stone_slab2", BlockShape::SlabBottom, 0),
    partial_solid(183, "spruce_fence_gate", BlockShape::FullCube, 0),
    partial_solid(184, "birch_fence_gate", BlockShape::FullCube, 0),
    partial_solid(185, "jungle_fence_gate", BlockShape::FullCube, 0),
    partial_solid(186, "dark_oak_fence_gate", BlockShape::FullCube, 0),
    partial_solid(187, "acacia_fence_gate", BlockShape::FullCube, 0),
    partial_solid(188, "spruce_fence", BlockShape::FullCube, 0),
    partial_solid(189, "birch_fence", BlockShape::FullCube, 0),
    partial_solid(190, "jungle_fence", BlockShape::FullCube, 0),
    partial_solid(191, "dark_oak_fence", BlockShape::FullCube, 0),
    partial_solid(192, "acacia_fence", BlockShape::FullCube, 0),
    define_block(193, "spruce_door", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    define_block(194, "birch_door", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    define_block(195, "jungle_door", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    define_block(196, "acacia_door", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
    define_block(197, "dark_oak_door", false, true, RenderLayer::Cutout, BlockShape::FullCube, 0.6, 0),
];

/// Fast `O(1)` lookup of block properties for any 1.8.9 16-bit block state (`(id << 4) | meta`).
///
/// Unknown block IDs (`>= 198`) safely fall back to `air`.
#[inline]
pub const fn block_props(state: u16) -> BlockProps {
    let block_id = (state >> 4) as usize;
    let meta = (state & 0xF) as u8;
    if block_id >= BLOCK_ID_COUNT {
        return BLOCK_TABLE[0];
    }
    let mut props = BLOCK_TABLE[block_id];
    match block_id {
        // Snow layers: meta 0 is passable, meta 1..=7 collides, meta 7 is full height,
        // but vanilla BlockSnow keeps opaque = false and light_opacity = 0 (BlockSnow.java:49-56).
        78 => {
            let layers = meta & 7;
            if layers >= 7 {
                props.solid_collision = true;
                props.shape = BlockShape::FullCube;
            } else if layers >= 1 {
                props.solid_collision = true;
            }
        }
        // Open fence gates (bit 2 set) have no collision box.
        107 | 183..=187 if (meta & 4) != 0 => {
            props.solid_collision = false;
        }
        _ => {}
    }
    props
}

/// Returns `true` if `id` is one of the 13 vanilla 1.8.9 stair blocks (`BlockStairs`).
#[inline]
pub const fn is_stairs_id(id: u16) -> bool {
    matches!(
        id,
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180
    )
}

/// Returns `true` if `id` is one of the 3 vanilla 1.8.9 single slab blocks (`44`, `126`, `182`).
#[inline]
pub const fn is_single_slab_id(id: u16) -> bool {
    matches!(id, 44 | 126 | 182)
}

/// Returns `true` if `id` is one of the 6 vanilla 1.8.9 wooden doors (`64`, `193..=197`).
#[inline]
pub const fn is_wooden_door_id(id: u16) -> bool {
    matches!(id, 64 | 193..=197)
}

/// Returns `true` if `id` is any vanilla 1.8.9 door (6 wooden doors + iron door `71`).
#[inline]
pub const fn is_door_id(id: u16) -> bool {
    is_wooden_door_id(id) || id == 71
}

/// Returns `true` if `id` is one of the 6 vanilla 1.8.9 wooden fences (`85`, `188..=192`).
#[inline]
pub const fn is_wood_fence_id(id: u16) -> bool {
    matches!(id, 85 | 188..=192)
}

/// Returns `true` if `id` is one of the 6 vanilla 1.8.9 fence gates (`107`, `183..=187`).
#[inline]
pub const fn is_fence_gate_id(id: u16) -> bool {
    matches!(id, 107 | 183..=187)
}

/// Returns `true` if `id` is one of the 4 vanilla 1.8.9 rail blocks
/// (`27` powered, `28` detector, `66` normal, `157` activator).
#[inline]
pub const fn is_rail_block_id(id: u16) -> bool {
    matches!(id, 27 | 28 | 66 | 157)
}

/// Returns `true` if `id` is a fragile obstacle shattered on boat impact
/// (`78` snow layer, `111` waterlily; `EntityBoat.onUpdate`).
#[inline]
pub const fn is_fragile_boat_obstacle_id(id: u16) -> bool {
    matches!(id, 78 | 111)
}

/// Exact vanilla 1.8.9 `BlockLilyPad.colorMultiplier` RGB hex (`0x208030` = `2129968`).
pub const LILY_PAD_WORLD_COLOR_HEX: u32 = 0x20_80_30;

/// Exact vanilla 1.8.9 `BlockLilyPad.getBlockColor` / `getRenderColor` item RGB hex (`0x71C35C` = `7455580`).
pub const LILY_PAD_ITEM_COLOR_HEX: u32 = 0x71_C3_5C;

/// Exact vanilla 1.8.9 lily pad world-space RGB tint (`0x208030`).
#[inline]
pub const fn lily_pad_color() -> [f32; 3] {
    [
        ((LILY_PAD_WORLD_COLOR_HEX >> 16) & 0xFF) as f32 / 255.0,
        ((LILY_PAD_WORLD_COLOR_HEX >> 8) & 0xFF) as f32 / 255.0,
        (LILY_PAD_WORLD_COLOR_HEX & 0xFF) as f32 / 255.0,
    ]
}

/// Exact vanilla 1.8.9 `BlockStem.getRenderColor` packed RGB hex for pumpkin/melon stem `age` (`0..=7`):
/// `r = age * 32`, `g = 255 - age * 8`, `b = age * 4`.
#[inline]
pub const fn stem_color_hex(age: u8) -> u32 {
    let a = (age & 7) as u32;
    let r = a * 32;
    let g = 255 - a * 8;
    let b = a * 4;
    (r << 16) | (g << 8) | b
}

/// Exact vanilla 1.8.9 `BlockStem.getRenderColor` normalized `[r, g, b]` tint for `age` (`0..=7`).
#[inline]
pub const fn stem_color(age: u8) -> [f32; 3] {
    let hex = stem_color_hex(age);
    [
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
    ]
}

/// Returns a block's fixed (non-biome) world RGB tint if it uses one in vanilla 1.8.9
/// (Lily Pad `111` -> `0x208030`, Pumpkin/Melon Stems `104, 105` -> age-based gradient).
#[inline]
pub const fn fixed_block_tint_rgb(state: u16) -> Option<[f32; 3]> {
    let block_id = state >> 4;
    let meta = (state & 0xF) as u8;
    match block_id {
        111 => Some(lily_pad_color()),
        104 | 105 => Some(stem_color(meta)),
        _ => None,
    }
}

/// Exact vanilla 1.8.9 `BlockHugeMushroom` per-face texture selection for metadata `0..=15`.
#[inline]
const fn huge_mushroom_tex(meta: u8, face: Face, cap_tex: &'static str) -> &'static str {
    match meta {
        // 0 (all_inside) and invalid 11..=13 (fallback to META_LOOKUP[0] = all_inside)
        0 | 11..=13 => "mushroom_block_inside",
        // 1..=9: 3x3 cap grid (Up is always cap, Down is always inside, outer horizontal faces are cap)
        1 => match face {
            Face::Up | Face::North | Face::West => cap_tex,
            _ => "mushroom_block_inside",
        },
        2 => match face {
            Face::Up | Face::North => cap_tex,
            _ => "mushroom_block_inside",
        },
        3 => match face {
            Face::Up | Face::North | Face::East => cap_tex,
            _ => "mushroom_block_inside",
        },
        4 => match face {
            Face::Up | Face::West => cap_tex,
            _ => "mushroom_block_inside",
        },
        5 => match face {
            Face::Up => cap_tex,
            _ => "mushroom_block_inside",
        },
        6 => match face {
            Face::Up | Face::East => cap_tex,
            _ => "mushroom_block_inside",
        },
        7 => match face {
            Face::Up | Face::South | Face::West => cap_tex,
            _ => "mushroom_block_inside",
        },
        8 => match face {
            Face::Up | Face::South => cap_tex,
            _ => "mushroom_block_inside",
        },
        9 => match face {
            Face::Up | Face::South | Face::East => cap_tex,
            _ => "mushroom_block_inside",
        },
        // 10 (stem): horizontal sides are stem bark, Up/Down are pores (`cube_column`)
        10 => match face {
            Face::Up | Face::Down => "mushroom_block_inside",
            _ => "mushroom_block_skin_stem",
        },
        // 14 (all_outside): cap on all 6 faces
        14 => cap_tex,
        // 15 (all_stem): stem bark on all 6 faces
        _ => "mushroom_block_skin_stem",
    }
}

/// Maps 1.8.9 `EnumDyeColor` metadata (`0..=15`) to wool PNG basename.
#[inline]
const fn wool_tex(meta: u8) -> &'static str {
    const TABLE: [&str; 16] = [
        "wool_colored_white",
        "wool_colored_orange",
        "wool_colored_magenta",
        "wool_colored_light_blue",
        "wool_colored_yellow",
        "wool_colored_lime",
        "wool_colored_pink",
        "wool_colored_gray",
        "wool_colored_silver",
        "wool_colored_cyan",
        "wool_colored_purple",
        "wool_colored_blue",
        "wool_colored_brown",
        "wool_colored_green",
        "wool_colored_red",
        "wool_colored_black",
    ];
    TABLE[(meta & 0xF) as usize]
}

/// Maps 1.8.9 `EnumDyeColor` metadata (`0..=15`) to stained hardened clay PNG basename.
#[inline]
const fn stained_clay_tex(meta: u8) -> &'static str {
    const TABLE: [&str; 16] = [
        "hardened_clay_stained_white",
        "hardened_clay_stained_orange",
        "hardened_clay_stained_magenta",
        "hardened_clay_stained_light_blue",
        "hardened_clay_stained_yellow",
        "hardened_clay_stained_lime",
        "hardened_clay_stained_pink",
        "hardened_clay_stained_gray",
        "hardened_clay_stained_silver",
        "hardened_clay_stained_cyan",
        "hardened_clay_stained_purple",
        "hardened_clay_stained_blue",
        "hardened_clay_stained_brown",
        "hardened_clay_stained_green",
        "hardened_clay_stained_red",
        "hardened_clay_stained_black",
    ];
    TABLE[(meta & 0xF) as usize]
}

/// Maps 1.8.9 `EnumDyeColor` metadata (`0..=15`) to stained glass PNG basename.
#[inline]
const fn stained_glass_tex(meta: u8) -> &'static str {
    const TABLE: [&str; 16] = [
        "glass_white",
        "glass_orange",
        "glass_magenta",
        "glass_light_blue",
        "glass_yellow",
        "glass_lime",
        "glass_pink",
        "glass_gray",
        "glass_silver",
        "glass_cyan",
        "glass_purple",
        "glass_blue",
        "glass_brown",
        "glass_green",
        "glass_red",
        "glass_black",
    ];
    TABLE[(meta & 0xF) as usize]
}

/// Maps 1.8.9 `EnumDyeColor` metadata (`0..=15`) to stained glass pane top PNG basename.
#[inline]
const fn stained_glass_pane_top_tex(meta: u8) -> &'static str {
    const TABLE: [&str; 16] = [
        "glass_pane_top_white",
        "glass_pane_top_orange",
        "glass_pane_top_magenta",
        "glass_pane_top_light_blue",
        "glass_pane_top_yellow",
        "glass_pane_top_lime",
        "glass_pane_top_pink",
        "glass_pane_top_gray",
        "glass_pane_top_silver",
        "glass_pane_top_cyan",
        "glass_pane_top_purple",
        "glass_pane_top_blue",
        "glass_pane_top_brown",
        "glass_pane_top_green",
        "glass_pane_top_red",
        "glass_pane_top_black",
    ];
    TABLE[(meta & 0xF) as usize]
}

/// Maps 1.8.9 `BlockPlanks.EnumType` metadata (`0..=5`) to plank PNG basename.
#[inline]
const fn planks_tex(variant: u8) -> &'static str {
    match variant {
        1 => "planks_spruce",
        2 => "planks_birch",
        3 => "planks_jungle",
        4 => "planks_acacia",
        5 => "planks_big_oak",
        _ => "planks_oak",
    }
}

/// Helper for 6-direction `EnumFacing` metadata (`0=Down, 1=Up, 2=North, 3=South, 4=West, 5=East`).
#[inline]
const fn facing_from_meta6(meta: u8) -> Face {
    match meta & 7 {
        0 => Face::Down,
        1 => Face::Up,
        2 => Face::North,
        3 => Face::South,
        4 => Face::West,
        5 => Face::East,
        _ => Face::North,
    }
}

/// Helper for opposite face.
#[inline]
const fn opposite_face(face: Face) -> Face {
    match face {
        Face::Down => Face::Up,
        Face::Up => Face::Down,
        Face::North => Face::South,
        Face::South => Face::North,
        Face::West => Face::East,
        Face::East => Face::West,
    }
}

/// Helper for horizontal facing used by `BlockDirectional` (pumpkins: `0=S, 1=W, 2=N, 3=E`).
#[inline]
const fn horizontal_facing_2bit(meta: u8) -> Face {
    match meta & 3 {
        0 => Face::South,
        1 => Face::West,
        2 => Face::North,
        _ => Face::East,
    }
}

/// Helper for horizontal facing used by furnaces/ladders (`2=N, 3=S, 4=W, 5=E`).
#[inline]
const fn furnace_facing(meta: u8) -> Face {
    match meta & 7 {
        3 => Face::South,
        4 => Face::West,
        5 => Face::East,
        _ => Face::North,
    }
}

/// Helper for log/hay axis orientation (`meta & 12`: `0=Y, 4=X, 8=Z, 12=bark-all`).
#[inline]
const fn axis_is_end(axis_bits: u8, face: Face) -> bool {
    match axis_bits {
        0 => matches!(face, Face::Up | Face::Down),
        4 => matches!(face, Face::East | Face::West),
        8 => matches!(face, Face::North | Face::South),
        _ => false,
    }
}

/// Maps any Minecraft 1.8.9 block state and face to an exact PNG basename from
/// `1.8.9.jar`'s `assets/minecraft/textures/blocks/*.png` (without `.png`) plus its `TintKind`.
pub const fn face_texture_and_tint(state: u16, face: Face) -> (&'static str, TintKind) {
    let block_id = state >> 4;
    let meta = (state & 0xF) as u8;

    let tex: &'static str = match block_id {
        // 0: air (fallback texture if queried)
        0 => "stone",

        // 1: stone & polished variants
        1 => match meta {
            1 => "stone_granite",
            2 => "stone_granite_smooth",
            3 => "stone_diorite",
            4 => "stone_diorite_smooth",
            5 => "stone_andesite",
            6 => "stone_andesite_smooth",
            _ => "stone",
        },

        // 2: grass
        2 => {
            return match face {
                Face::Up => ("grass_top", TintKind::Grass),
                Face::Down => ("dirt", TintKind::None),
                _ => ("grass_side", TintKind::None),
            };
        }

        // 3: dirt / coarse_dirt / podzol
        3 => match meta {
            1 => "coarse_dirt",
            2 => match face {
                Face::Up => "dirt_podzol_top",
                Face::Down => "dirt",
                _ => "dirt_podzol_side",
            },
            _ => "dirt",
        },

        // 4: cobblestone
        4 => "cobblestone",

        // 5: planks (all 6 wood types)
        5 => planks_tex(meta & 7),

        // 6: saplings (all 6 wood types)
        6 => match meta & 7 {
            1 => "sapling_spruce",
            2 => "sapling_birch",
            3 => "sapling_jungle",
            4 => "sapling_acacia",
            5 => "sapling_roofed_oak",
            _ => "sapling_oak",
        },

        // 7: bedrock
        7 => "bedrock",

        // 8..=9: water
        8 => return ("water_flow", TintKind::Water),
        9 => return ("water_still", TintKind::Water),

        // 10..=11: lava
        10 => "lava_flow",
        11 => "lava_still",

        // 12: sand / red_sand
        12 => match meta & 1 {
            1 => "red_sand",
            _ => "sand",
        },

        // 13..=16: gravel & basic ores
        13 => "gravel",
        14 => "gold_ore",
        15 => "iron_ore",
        16 => "coal_ore",

        // 17: old logs (oak, spruce, birch, jungle)
        17 => {
            let is_end = axis_is_end(meta & 12, face);
            match (meta & 3, is_end) {
                (0, true) => "log_oak_top",
                (0, false) => "log_oak",
                (1, true) => "log_spruce_top",
                (1, false) => "log_spruce",
                (2, true) => "log_birch_top",
                (2, false) => "log_birch",
                (_, true) => "log_jungle_top",
                (_, false) => "log_jungle",
            }
        }

        // 18: old leaves (oak, spruce, birch, jungle)
        18 => {
            let name = match meta & 3 {
                1 => "leaves_spruce",
                2 => "leaves_birch",
                3 => "leaves_jungle",
                _ => "leaves_oak",
            };
            return (name, TintKind::Foliage);
        }

        // 19: sponge / wet sponge
        19 => match meta & 1 {
            1 => "sponge_wet",
            _ => "sponge",
        },

        // 20: glass
        20 => "glass",

        // 21..=22: lapis
        21 => "lapis_ore",
        22 => "lapis_block",

        // 23: dispenser (vertical facing uses `furnace_top` on all non-front faces per `dispenser_vertical.json`)
        23 => {
            let facing = facing_from_meta6(meta);
            let vertical = matches!(facing, Face::Up | Face::Down);
            if face as u8 == facing as u8 {
                if vertical {
                    "dispenser_front_vertical"
                } else {
                    "dispenser_front_horizontal"
                }
            } else if vertical || matches!(face, Face::Up | Face::Down) {
                "furnace_top"
            } else {
                "furnace_side"
            }
        }

        // 24: sandstone (chiseled 1 & smooth 2 use `sandstone_top` on both Up and Down per `cube_column`)
        24 => {
            let variant = meta & 3;
            match face {
                Face::Up => "sandstone_top",
                Face::Down => {
                    if variant == 1 || variant == 2 {
                        "sandstone_top"
                    } else {
                        "sandstone_bottom"
                    }
                }
                _ => match variant {
                    1 => "sandstone_carved",
                    2 => "sandstone_smooth",
                    _ => "sandstone_normal",
                },
            }
        }

        // 25: noteblock
        25 => "noteblock",

        // 26: bed
        26 => {
            let is_head = (meta & 8) != 0;
            match face {
                Face::Up => {
                    if is_head {
                        "bed_head_top"
                    } else {
                        "bed_feet_top"
                    }
                }
                Face::Down => "planks_oak",
                _ => {
                    if is_head {
                        "bed_head_side"
                    } else {
                        "bed_feet_side"
                    }
                }
            }
        }

        // 27..=28: powered & detector rails
        27 => {
            if (meta & 8) != 0 {
                "rail_golden_powered"
            } else {
                "rail_golden"
            }
        }
        28 => {
            if (meta & 8) != 0 {
                "rail_detector_powered"
            } else {
                "rail_detector"
            }
        }

        // 29 & 33: sticky & normal pistons
        29 | 33 => {
            let facing = facing_from_meta6(meta);
            if face as u8 == facing as u8 {
                if (meta & 8) != 0 {
                    "piston_inner"
                } else if block_id == 29 {
                    "piston_top_sticky"
                } else {
                    "piston_top_normal"
                }
            } else if face as u8 == opposite_face(facing) as u8 {
                "piston_bottom"
            } else {
                "piston_side"
            }
        }

        // 30: cobweb
        30 => "web",

        // 31: tallgrass (0=deadbush, 1=tallgrass, 2=fern)
        31 => {
            return match meta & 3 {
                0 => ("deadbush", TintKind::None),
                2 => ("fern", TintKind::Grass),
                _ => ("tallgrass", TintKind::Grass),
            };
        }

        // 32: deadbush
        32 => "deadbush",

        // 34: piston_head
        34 => {
            if (meta & 8) != 0 {
                "piston_top_sticky"
            } else {
                "piston_top_normal"
            }
        }

        // 35: wool (all 16 colors)
        35 => wool_tex(meta),

        // 36: piston_extension (moving)
        36 => "piston_side",

        // 37: yellow_flower
        37 => "flower_dandelion",

        // 38: red_flower (9 variants)
        38 => match meta {
            1 => "flower_blue_orchid",
            2 => "flower_allium",
            3 => "flower_houstonia",
            4 => "flower_tulip_red",
            5 => "flower_tulip_orange",
            6 => "flower_tulip_white",
            7 => "flower_tulip_pink",
            8 => "flower_oxeye_daisy",
            _ => "flower_rose",
        },

        // 39..=40: mushrooms
        39 => "mushroom_brown",
        40 => "mushroom_red",

        // 41..=42: gold & iron blocks
        41 => "gold_block",
        42 => "iron_block",

        // 43..=44: double & single stone slabs (seamless double slabs 43:8, 43:9, 43:15 use top texture on all 6 faces)
        43 | 44 => {
            let seamless = block_id == 43 && (meta & 8) != 0;
            match meta & 7 {
                0 => {
                    if seamless || matches!(face, Face::Up | Face::Down) {
                        "stone_slab_top"
                    } else {
                        "stone_slab_side"
                    }
                }
                1 => {
                    if seamless {
                        "sandstone_top"
                    } else {
                        match face {
                            Face::Up => "sandstone_top",
                            Face::Down => "sandstone_bottom",
                            _ => "sandstone_normal",
                        }
                    }
                }
                2 => "planks_oak",
                3 => "cobblestone",
                4 => "brick",
                5 => "stonebrick",
                6 => "nether_brick",
                _ => {
                    if seamless {
                        "quartz_block_top"
                    } else {
                        match face {
                            Face::Up => "quartz_block_top",
                            Face::Down => "quartz_block_bottom",
                            _ => "quartz_block_side",
                        }
                    }
                }
            }
        }

        // 45: brick
        45 => "brick",

        // 46: tnt
        46 => match face {
            Face::Up => "tnt_top",
            Face::Down => "tnt_bottom",
            _ => "tnt_side",
        },

        // 47: bookshelf
        47 => match face {
            Face::Up | Face::Down => "planks_oak",
            _ => "bookshelf",
        },

        // 48..=54
        48 => "cobblestone_mossy",
        49 => "obsidian",
        50 => "torch_on",
        51 => "fire_layer_0",
        52 => "mob_spawner",
        53 => "planks_oak",
        54 => "planks_oak", // chest entity texture not in textures/blocks

        // 55: redstone_wire
        55 => "redstone_dust_cross",

        // 56..=57: diamond
        56 => "diamond_ore",
        57 => "diamond_block",

        // 58: crafting_table (exact `models/block/crafting_table.json`: North|West -> front, South|East -> side)
        58 => match face {
            Face::Up => "crafting_table_top",
            Face::Down => "planks_oak",
            Face::North | Face::West => "crafting_table_front",
            Face::South | Face::East => "crafting_table_side",
        },

        // 59: wheat (stages 0..=7)
        59 => match meta & 7 {
            0 => "wheat_stage_0",
            1 => "wheat_stage_1",
            2 => "wheat_stage_2",
            3 => "wheat_stage_3",
            4 => "wheat_stage_4",
            5 => "wheat_stage_5",
            6 => "wheat_stage_6",
            _ => "wheat_stage_7",
        },

        // 60: farmland
        60 => match face {
            Face::Up => {
                if meta == 0 {
                    "farmland_dry"
                } else {
                    "farmland_wet"
                }
            }
            _ => "dirt",
        },

        // 61..=62: furnace & lit_furnace
        61 | 62 => match face {
            Face::Up | Face::Down => "furnace_top",
            _ if face as u8 == furnace_facing(meta) as u8 => {
                if block_id == 62 {
                    "furnace_front_on"
                } else {
                    "furnace_front_off"
                }
            }
            _ => "furnace_side",
        },

        // 63: standing_sign
        63 => "planks_oak",

        // 64: wooden_door (oak)
        64 => {
            if (meta & 8) != 0 {
                "door_wood_upper"
            } else {
                "door_wood_lower"
            }
        }

        // 65: ladder
        65 => "ladder",

        // 66: rail
        66 => {
            if meta >= 6 {
                "rail_normal_turned"
            } else {
                "rail_normal"
            }
        }

        // 67..=70
        67 => "cobblestone",
        68 => "planks_oak",
        69 => "lever",
        70 => "stone",

        // 71: iron_door
        71 => {
            if (meta & 8) != 0 {
                "door_iron_upper"
            } else {
                "door_iron_lower"
            }
        }

        // 72..=80
        72 => "planks_oak",
        73 | 74 => "redstone_ore",
        75 => "redstone_torch_off",
        76 => "redstone_torch_on",
        77 => "stone",
        78 => "snow",
        79 => "ice",
        80 => "snow",

        // 81: cactus
        81 => match face {
            Face::Up => "cactus_top",
            Face::Down => "cactus_bottom",
            _ => "cactus_side",
        },

        // 82: clay
        82 => "clay",

        // 83: reeds (sugar cane)
        83 => return ("reeds", TintKind::Grass),

        // 84: jukebox
        84 => match face {
            Face::Up => "jukebox_top",
            _ => "jukebox_side",
        },

        // 85: oak fence
        85 => "planks_oak",

        // 86 & 91: pumpkin & jack-o'-lantern
        86 | 91 => match face {
            Face::Up | Face::Down => "pumpkin_top",
            _ if face as u8 == horizontal_facing_2bit(meta) as u8 => {
                if block_id == 91 {
                    "pumpkin_face_on"
                } else {
                    "pumpkin_face_off"
                }
            }
            _ => "pumpkin_side",
        },

        // 87..=90
        87 => "netherrack",
        88 => "soul_sand",
        89 => "glowstone",
        90 => "portal",

        // 92: cake
        92 => match face {
            Face::Up => "cake_top",
            Face::Down => "cake_bottom",
            _ => "cake_side",
        },

        // 93..=96
        93 => "repeater_off",
        94 => "repeater_on",
        95 => stained_glass_tex(meta),
        96 => "trapdoor",

        // 97: monster_egg (silverfish)
        97 => match meta {
            1 => "cobblestone",
            2 => "stonebrick",
            3 => "stonebrick_mossy",
            4 => "stonebrick_cracked",
            5 => "stonebrick_carved",
            _ => "stone",
        },

        // 98: stonebrick
        98 => match meta & 3 {
            1 => "stonebrick_mossy",
            2 => "stonebrick_cracked",
            3 => "stonebrick_carved",
            _ => "stonebrick",
        },

        // 99..=100: huge mushroom blocks (exact vanilla `BlockHugeMushroom` per-face mapping for meta 0..=15)
        99 => huge_mushroom_tex(meta, face, "mushroom_block_skin_brown"),
        100 => huge_mushroom_tex(meta, face, "mushroom_block_skin_red"),

        // 101..=102: iron_bars & glass_pane
        101 => "iron_bars",
        102 => match face {
            Face::Up | Face::Down => "glass_pane_top",
            _ => "glass",
        },

        // 103: melon_block
        103 => match face {
            Face::Up | Face::Down => "melon_top",
            _ => "melon_side",
        },

        // 104..=105: pumpkin & melon stems
        104 => return ("pumpkin_stem_disconnected", TintKind::Foliage),
        105 => return ("melon_stem_disconnected", TintKind::Foliage),

        // 106: vine
        106 => return ("vine", TintKind::Foliage),

        // 107..=109
        107 => "planks_oak",
        108 => "brick",
        109 => "stonebrick",

        // 110: mycelium
        110 => match face {
            Face::Up => "mycelium_top",
            Face::Down => "dirt",
            _ => "mycelium_side",
        },

        // 111: waterlily
        111 => return ("waterlily", TintKind::Foliage),

        // 112..=114: nether brick
        112..=114 => "nether_brick",

        // 115: nether_wart
        115 => match meta & 3 {
            0 => "nether_wart_stage_0",
            3 => "nether_wart_stage_2",
            _ => "nether_wart_stage_1",
        },

        // 116: enchanting_table
        116 => match face {
            Face::Up => "enchanting_table_top",
            Face::Down => "enchanting_table_bottom",
            _ => "enchanting_table_side",
        },

        // 117: brewing_stand
        117 => match face {
            Face::Down => "brewing_stand_base",
            _ => "brewing_stand",
        },

        // 118: cauldron
        118 => match face {
            Face::Up => "cauldron_top",
            Face::Down => "cauldron_bottom",
            _ => "cauldron_side",
        },

        // 119: end_portal
        119 => "obsidian",

        // 120: end_portal_frame
        120 => match face {
            Face::Up => "endframe_top",
            Face::Down => "end_stone",
            _ => "endframe_side",
        },

        // 121..=124
        121 => "end_stone",
        122 => "dragon_egg",
        123 => "redstone_lamp_off",
        124 => "redstone_lamp_on",

        // 125..=126: double & single wooden slabs
        125 | 126 => planks_tex(meta & 7),

        // 127: cocoa
        127 => match (meta >> 2) & 3 {
            0 => "cocoa_stage_0",
            1 => "cocoa_stage_1",
            _ => "cocoa_stage_2",
        },

        // 128: sandstone_stairs
        128 => match face {
            Face::Up => "sandstone_top",
            Face::Down => "sandstone_bottom",
            _ => "sandstone_normal",
        },

        // 129..=138
        129 => "emerald_ore",
        130 => "obsidian", // ender_chest entity texture
        131 => "trip_wire_source",
        132 => "trip_wire",
        133 => "emerald_block",
        134 => "planks_spruce",
        135 => "planks_birch",
        136 => "planks_jungle",
        137 => "command_block",
        138 => "beacon",

        // 139: cobblestone_wall
        139 => match meta & 1 {
            1 => "cobblestone_mossy",
            _ => "cobblestone",
        },

        // 140: flower_pot
        140 => "flower_pot",

        // 141: carrots
        141 => match meta & 7 {
            0 | 1 => "carrots_stage_0",
            2 | 3 => "carrots_stage_1",
            4..=6 => "carrots_stage_2",
            _ => "carrots_stage_3",
        },

        // 142: potatoes
        142 => match meta & 7 {
            0 | 1 => "potatoes_stage_0",
            2 | 3 => "potatoes_stage_1",
            4..=6 => "potatoes_stage_2",
            _ => "potatoes_stage_3",
        },

        // 143..=144
        143 => "planks_oak",
        144 => "soul_sand",

        // 145: anvil
        145 => match face {
            Face::Up => match (meta >> 2) & 3 {
                1 => "anvil_top_damaged_1",
                2 => "anvil_top_damaged_2",
                _ => "anvil_top_damaged_0",
            },
            _ => "anvil_base",
        },

        // 146..=151
        146 => "planks_oak", // trapped_chest
        147 => "gold_block",
        148 => "iron_block",
        149 => "comparator_off",
        150 => "comparator_on",
        151 => match face {
            Face::Up => "daylight_detector_top",
            _ => "daylight_detector_side",
        },

        // 152..=153
        152 => "redstone_block",
        153 => "quartz_ore",

        // 154: hopper
        154 => match face {
            Face::Up => "hopper_top",
            _ => "hopper_outside",
        },

        // 155: quartz_block
        155 => match meta {
            1 => match face {
                Face::Up | Face::Down => "quartz_block_chiseled_top",
                _ => "quartz_block_chiseled",
            },
            2 => match face {
                Face::Up | Face::Down => "quartz_block_lines_top",
                _ => "quartz_block_lines",
            },
            3 => match face {
                Face::East | Face::West => "quartz_block_lines_top",
                _ => "quartz_block_lines",
            },
            4 => match face {
                Face::North | Face::South => "quartz_block_lines_top",
                _ => "quartz_block_lines",
            },
            _ => match face {
                Face::Up => "quartz_block_top",
                Face::Down => "quartz_block_bottom",
                _ => "quartz_block_side",
            },
        },

        // 156: quartz_stairs
        156 => match face {
            Face::Up => "quartz_block_top",
            Face::Down => "quartz_block_bottom",
            _ => "quartz_block_side",
        },

        // 157: activator_rail
        157 => {
            if (meta & 8) != 0 {
                "rail_activator_powered"
            } else {
                "rail_activator"
            }
        }

        // 158: dropper (vertical facing uses `furnace_top` on all non-front faces per `dropper_vertical.json`)
        158 => {
            let facing = facing_from_meta6(meta);
            let vertical = matches!(facing, Face::Up | Face::Down);
            if face as u8 == facing as u8 {
                if vertical {
                    "dropper_front_vertical"
                } else {
                    "dropper_front_horizontal"
                }
            } else if vertical || matches!(face, Face::Up | Face::Down) {
                "furnace_top"
            } else {
                "furnace_side"
            }
        }

        // 159: stained_hardened_clay (all 16 colors)
        159 => stained_clay_tex(meta),

        // 160: stained_glass_pane (all 16 colors)
        160 => match face {
            Face::Up | Face::Down => stained_glass_pane_top_tex(meta),
            _ => stained_glass_tex(meta),
        },

        // 161: leaves2 (acacia, dark oak)
        161 => {
            let name = match meta & 1 {
                1 => "leaves_big_oak",
                _ => "leaves_acacia",
            };
            return (name, TintKind::Foliage);
        }

        // 162: log2 (acacia, dark oak)
        162 => {
            let is_end = axis_is_end(meta & 12, face);
            match (meta & 1, is_end) {
                (0, true) => "log_acacia_top",
                (0, false) => "log_acacia",
                (_, true) => "log_big_oak_top",
                (_, false) => "log_big_oak",
            }
        }

        // 163..=167
        163 => "planks_acacia",
        164 => "planks_big_oak",
        165 => "slime",
        166 => "glass", // barrier (Empty shape)
        167 => "iron_trapdoor",

        // 168: prismarine
        168 => match meta & 3 {
            1 => "prismarine_bricks",
            2 => "prismarine_dark",
            _ => "prismarine_rough",
        },

        // 169: sea_lantern
        169 => "sea_lantern",

        // 170: hay_block
        170 => {
            if axis_is_end(meta & 12, face) {
                "hay_block_top"
            } else {
                "hay_block_side"
            }
        }

        // 171: carpet (all 16 colors)
        171 => wool_tex(meta),

        // 172..=174
        172 => "hardened_clay",
        173 => "coal_block",
        174 => "ice_packed",

        // 175: double_plant
        175 => {
            let upper = (meta & 8) != 0;
            return match (meta & 7, upper) {
                (0, false) => ("double_plant_sunflower_bottom", TintKind::None),
                (0, true) => ("double_plant_sunflower_top", TintKind::None),
                (1, false) => ("double_plant_syringa_bottom", TintKind::None),
                (1, true) => ("double_plant_syringa_top", TintKind::None),
                (2, false) => ("double_plant_grass_bottom", TintKind::Grass),
                (2, true) => ("double_plant_grass_top", TintKind::Grass),
                (3, false) => ("double_plant_fern_bottom", TintKind::Grass),
                (3, true) => ("double_plant_fern_top", TintKind::Grass),
                (4, false) => ("double_plant_rose_bottom", TintKind::None),
                (4, true) => ("double_plant_rose_top", TintKind::None),
                (5, false) => ("double_plant_paeonia_bottom", TintKind::None),
                (5, true) => ("double_plant_paeonia_top", TintKind::None),
                (_, true) => ("double_plant_grass_top", TintKind::Grass),
                (_, false) => ("double_plant_grass_bottom", TintKind::Grass),
            };
        }

        // 176..=177: banners
        176 | 177 => "wool_colored_white",

        // 178: daylight_detector_inverted
        178 => match face {
            Face::Up => "daylight_detector_inverted_top",
            _ => "daylight_detector_side",
        },

        // 179: red_sandstone (chiseled 1 & smooth 2 use `red_sandstone_top` on both Up and Down)
        179 => {
            let variant = meta & 3;
            match face {
                Face::Up => "red_sandstone_top",
                Face::Down => {
                    if variant == 1 || variant == 2 {
                        "red_sandstone_top"
                    } else {
                        "red_sandstone_bottom"
                    }
                }
                _ => match variant {
                    1 => "red_sandstone_carved",
                    2 => "red_sandstone_smooth",
                    _ => "red_sandstone_normal",
                },
            }
        }

        // 180..=182: red sandstone stairs & slabs (seamless 181:8 uses `red_sandstone_top` on all 6 faces)
        180..=182 => {
            if block_id == 181 && (meta & 8) != 0 {
                "red_sandstone_top"
            } else {
                match face {
                    Face::Up => "red_sandstone_top",
                    Face::Down => "red_sandstone_bottom",
                    _ => "red_sandstone_normal",
                }
            }
        }

        // 183..=192: wood fence gates & fences
        183 | 188 => "planks_spruce",
        184 | 189 => "planks_birch",
        185 | 190 => "planks_jungle",
        186 | 191 => "planks_big_oak",
        187 | 192 => "planks_acacia",

        // 193..=197: wood doors
        193 => {
            if (meta & 8) != 0 {
                "door_spruce_upper"
            } else {
                "door_spruce_lower"
            }
        }
        194 => {
            if (meta & 8) != 0 {
                "door_birch_upper"
            } else {
                "door_birch_lower"
            }
        }
        195 => {
            if (meta & 8) != 0 {
                "door_jungle_upper"
            } else {
                "door_jungle_lower"
            }
        }
        196 => {
            if (meta & 8) != 0 {
                "door_acacia_upper"
            } else {
                "door_acacia_lower"
            }
        }
        197 => {
            if (meta & 8) != 0 {
                "door_dark_oak_upper"
            } else {
                "door_dark_oak_lower"
            }
        }

        _ => "stone",
    };

    (tex, TintKind::None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_189_light_values_all_198_blocks() {
        for id in 0u16..(BLOCK_ID_COUNT as u16) {
            let expected: u8 = match id {
                10 | 11 | 51 | 89 | 91 | 119 | 124 | 138 | 169 => 15,
                50 => 14,
                62 => 13,
                90 => 11,
                74 | 150 => 9,
                76 | 130 => 7,
                39 | 117 | 120 | 122 => 1,
                _ => 0,
            };
            assert_eq!(
                block_props(id << 4).light_emission,
                expected,
                "light_emission mismatch for block id {id} ({})",
                block_props(id << 4).name
            );
        }
    }

    #[test]
    fn vanilla_189_light_opacity_and_slipperiness_all_198_blocks() {
        for id in 0u16..(BLOCK_ID_COUNT as u16) {
            let props = block_props(id << 4);
            let expected_slip = match id {
                79 | 174 => 0.98,
                165 => 0.8,
                _ => 0.6,
            };
            assert_eq!(
                props.slipperiness, expected_slip,
                "slipperiness mismatch for block id {id} ({})",
                props.name
            );

            let expected_op = match id {
                8 | 9 | 79 => 3,
                18 | 30 | 161 => 1,
                29 | 33 => 0,
                44 | 46 | 53 | 60 | 67 | 89 | 108 | 109 | 114 | 126 | 128 | 134 | 135 | 136 | 156
                | 163 | 164 | 169 | 180 | 182 => 255,
                _ if props.opaque => 255,
                _ => 0,
            };
            assert_eq!(
                props.light_opacity, expected_op,
                "light_opacity mismatch for block id {id} ({})",
                props.name
            );
        }
    }

    #[test]
    fn wave7_block_registry_fixes_opacity_textures_tints_and_end_portal() {
        // Glowstone (89), Sea Lantern (169), TNT (46): vanilla `isOpaqueCube() == true`, `lightOpacity == 255`.
        for (id, op, em) in [(89u16, 255u8, 15u8), (169, 255, 15), (46, 255, 0)] {
            let p = block_props(id << 4);
            assert!(p.opaque, "id {id} must be opaque=true");
            assert!(p.solid_collision, "id {id} must be solid_collision=true");
            assert_eq!(p.light_opacity, op);
            assert_eq!(p.light_emission, em);
        }

        // Snow layer meta 7 keeps opaque = false and light_opacity = 0 (BlockSnow.java:49-56).
        assert_eq!(block_props((78 << 4) | 7).light_opacity, 0);
        assert!(!block_props((78 << 4) | 7).opaque);
        assert!(block_props((78 << 4) | 7).solid_collision);
        assert_eq!(block_props(78 << 4).light_opacity, 0);

        // End portal (119) has BlockShape::Empty so mesher skips it.
        assert_eq!(block_props(119 << 4).shape, BlockShape::Empty);

        // Lily Pad fixed tint 0x208030 & Stem age gradient tint.
        assert_eq!(fixed_block_tint_rgb(111 << 4), Some(lily_pad_color()));
        assert_eq!(stem_color_hex(0), 0x00_FF_00);
        assert_eq!(stem_color_hex(7), (224 << 16) | (199 << 8) | 28);
        assert_eq!(fixed_block_tint_rgb((104 << 4) | 3), Some(stem_color(3)));
        assert_eq!(fixed_block_tint_rgb((105 << 4) | 5), Some(stem_color(5)));

        // Crafting table (58): North|West -> front, South|East -> side.
        assert_eq!(face_texture_and_tint(58 << 4, Face::North).0, "crafting_table_front");
        assert_eq!(face_texture_and_tint(58 << 4, Face::West).0, "crafting_table_front");
        assert_eq!(face_texture_and_tint(58 << 4, Face::South).0, "crafting_table_side");
        assert_eq!(face_texture_and_tint(58 << 4, Face::East).0, "crafting_table_side");

        // Vertical dispensers (23) & droppers (158): horizontal sides use `furnace_top`.
        for (id, vert_front) in [(23u16, "dispenser_front_vertical"), (158, "dropper_front_vertical")] {
            for meta in [0u16, 1] {
                let state = (id << 4) | meta;
                assert_eq!(face_texture_and_tint(state, Face::North).0, "furnace_top");
                assert_eq!(face_texture_and_tint(state, Face::East).0, "furnace_top");
                let front_face = if meta == 0 { Face::Down } else { Face::Up };
                assert_eq!(face_texture_and_tint(state, front_face).0, vert_front);
            }
        }

        // Seamless double slabs: 43:9 -> sandstone_top, 43:15 -> quartz_block_top, 181:8 -> red_sandstone_top.
        for face in Face::ALL {
            assert_eq!(face_texture_and_tint((43 << 4) | 9, face).0, "sandstone_top");
            assert_eq!(face_texture_and_tint((43 << 4) | 15, face).0, "quartz_block_top");
            assert_eq!(face_texture_and_tint((181 << 4) | 8, face).0, "red_sandstone_top");
        }

        // Chiseled & smooth sandstone (24:1,2 & 179:1,2) bottom face -> *_top.
        assert_eq!(face_texture_and_tint((24 << 4) | 0, Face::Down).0, "sandstone_bottom");
        assert_eq!(face_texture_and_tint((24 << 4) | 1, Face::Down).0, "sandstone_top");
        assert_eq!(face_texture_and_tint((24 << 4) | 2, Face::Down).0, "sandstone_top");
        assert_eq!(face_texture_and_tint((179 << 4) | 0, Face::Down).0, "red_sandstone_bottom");
        assert_eq!(face_texture_and_tint((179 << 4) | 1, Face::Down).0, "red_sandstone_top");
        assert_eq!(face_texture_and_tint((179 << 4) | 2, Face::Down).0, "red_sandstone_top");

        // Huge mushrooms (99, 100): exact per-face mapping for NW(1), Center(5), Stem(10), AllOutside(14), AllStem(15), invalid(12).
        assert_eq!(face_texture_and_tint((99 << 4) | 1, Face::Up).0, "mushroom_block_skin_brown");
        assert_eq!(face_texture_and_tint((99 << 4) | 1, Face::North).0, "mushroom_block_skin_brown");
        assert_eq!(face_texture_and_tint((99 << 4) | 1, Face::West).0, "mushroom_block_skin_brown");
        assert_eq!(face_texture_and_tint((99 << 4) | 1, Face::South).0, "mushroom_block_inside");
        assert_eq!(face_texture_and_tint((99 << 4) | 1, Face::Down).0, "mushroom_block_inside");
        assert_eq!(face_texture_and_tint((100 << 4) | 5, Face::Up).0, "mushroom_block_skin_red");
        assert_eq!(face_texture_and_tint((100 << 4) | 5, Face::North).0, "mushroom_block_inside");
        assert_eq!(face_texture_and_tint((100 << 4) | 10, Face::Up).0, "mushroom_block_inside");
        assert_eq!(face_texture_and_tint((100 << 4) | 10, Face::East).0, "mushroom_block_skin_stem");
        assert_eq!(face_texture_and_tint((100 << 4) | 12, Face::Up).0, "mushroom_block_inside");
        assert_eq!(face_texture_and_tint((100 << 4) | 14, Face::Down).0, "mushroom_block_skin_red");
        assert_eq!(face_texture_and_tint((100 << 4) | 15, Face::Up).0, "mushroom_block_skin_stem");
    }

    #[test]
    fn pistons_are_non_opaque_when_retracted_and_extended() {
        for id in [29u16, 33] {
            for meta in [0u8, 1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13] {
                let props = block_props((id << 4) | (meta as u16));
                assert!(
                    !props.opaque,
                    "piston id={id} meta={meta} must be non-opaque (BlockPistonBase.isOpaqueCube()==false)"
                );
                assert_eq!(props.light_opacity, 0);
                assert!(props.solid_collision);
            }
        }
    }
}
