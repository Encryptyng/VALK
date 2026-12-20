//! F3 blockstate property decoder, Mojangson/SNBT parser, chat hover tooltip formatters, and host CPU/RAM detection.





use valkyria_nbt::{ItemStack, NbtCompound, NbtTag, item_name};
use valkyria_nbt::combat_and_enchants::extract_applied_enchantments;
use valkyria_ui::measure_text;
use valkyria_ui::achievements_and_stats::achievement_by_key;
use valkyria_ui::book_and_tooltips::{format_enchantment_line, vanilla_item_display_name};
use valkyria_world::{ClientWorld, blocks};

pub fn decode_blockstate_properties_189(
    world: &ClientWorld,
    x: i32,
    y: i32,
    z: i32,
    block_id: u16,
    meta: u8,
) -> Vec<(String, String)> {
    #[inline]
    fn facing_front(idx: u8) -> &'static str {
        match idx % 6 {
            0 => "down",
            1 => "up",
            2 => "north",
            3 => "south",
            4 => "west",
            _ => "east",
        }
    }
    #[inline]
    fn facing_horizontal(idx: u8) -> &'static str {
        match idx & 3 {
            0 => "south",
            1 => "west",
            2 => "north",
            _ => "east",
        }
    }
    #[inline]
    fn facing_horiz_chest(idx: u8) -> &'static str {
        match idx {
            3 => "south",
            4 => "west",
            5 => "east",
            _ => "north",
        }
    }
    #[inline]
    fn dye_color(m: u8) -> &'static str {
        match m & 15 {
            0 => "white",
            1 => "orange",
            2 => "magenta",
            3 => "light_blue",
            4 => "yellow",
            5 => "lime",
            6 => "pink",
            7 => "gray",
            8 => "silver",
            9 => "cyan",
            10 => "purple",
            11 => "blue",
            12 => "brown",
            13 => "green",
            14 => "red",
            _ => "black",
        }
    }
    #[inline]
    fn planks_variant(v: u8) -> &'static str {
        match v {
            0 => "oak",
            1 => "spruce",
            2 => "birch",
            3 => "jungle",
            4 => "acacia",
            _ => "dark_oak",
        }
    }
    #[inline]
    fn rail_shape(v: u8) -> &'static str {
        match v {
            0 => "north_south",
            1 => "east_west",
            2 => "ascending_east",
            3 => "ascending_west",
            4 => "ascending_north",
            5 => "ascending_south",
            6 => "south_east",
            7 => "south_west",
            8 => "north_west",
            _ => "north_east",
        }
    }
    #[inline]
    fn log_axis(m: u8) -> &'static str {
        match m & 12 {
            0 => "y",
            4 => "x",
            8 => "z",
            _ => "none",
        }
    }
    #[inline]
    fn kv(k: &str, v: impl ToString) -> (String, String) {
        (k.to_owned(), v.to_string())
    }
    #[inline]
    fn is_snow_above(world: &ClientWorld, x: i32, y: i32, z: i32) -> bool {
        let above = blocks::block_id(world.get_block(x, y + 1, z));
        matches!(above, 78 | 80)
    }

    match block_id {
        // Stone variants (`BlockStone.java`)
        1 => {
            let v = match meta {
                1 => "granite",
                2 => "smooth_granite",
                3 => "diorite",
                4 => "smooth_diorite",
                5 => "andesite",
                6 => "smooth_andesite",
                _ => "stone",
            };
            vec![kv("variant", v)]
        }
        // Grass / Mycelium (`BlockGrass.java`, `BlockMycelium.java`)
        2 | 110 => vec![kv("snowy", is_snow_above(world, x, y, z))],
        // Dirt (`BlockDirt.java`)
        3 => {
            let v = match meta {
                1 => "coarse_dirt",
                2 => "podzol",
                _ => "dirt",
            };
            let snowy = meta == 2 && is_snow_above(world, x, y, z);
            vec![kv("snowy", snowy), kv("variant", v)]
        }
        // Planks (`BlockPlanks.java`)
        5 => vec![kv("variant", planks_variant(meta & 7))],
        // Sapling (`BlockSapling.java`)
        6 => vec![
            kv("stage", (meta >> 3) & 1),
            kv("type", planks_variant(meta & 7)),
        ],
        // Fluids (`BlockLiquid.java`)
        8 | 9 | 10 | 11 => vec![kv("level", meta & 15)],
        // Sand (`BlockSand.java`)
        12 => vec![kv("variant", if (meta & 1) != 0 { "red_sand" } else { "sand" })],
        // Old Log (`BlockOldLog.java`)
        17 => vec![
            kv("axis", log_axis(meta)),
            kv("variant", planks_variant(meta & 3)),
        ],
        // New Log (`BlockNewLog.java`)
        162 => vec![
            kv("axis", log_axis(meta)),
            kv("variant", planks_variant((meta & 3) + 4)),
        ],
        // Old Leaves (`BlockOldLeaf.java`)
        18 => vec![
            kv("check_decay", (meta & 8) != 0),
            kv("decayable", (meta & 4) == 0),
            kv("variant", planks_variant(meta & 3)),
        ],
        // New Leaves (`BlockNewLeaf.java`)
        161 => vec![
            kv("check_decay", (meta & 8) != 0),
            kv("decayable", (meta & 4) == 0),
            kv("variant", planks_variant((meta & 3) + 4)),
        ],
        // Sponge (`BlockSponge.java`)
        19 => vec![kv("wet", (meta & 1) != 0)],
        // Dispenser / Dropper (`BlockDispenser.java`)
        23 | 158 => vec![
            kv("facing", facing_front(meta & 7)),
            kv("triggered", (meta & 8) != 0),
        ],
        // Sandstone (`BlockSandStone.java`)
        24 => {
            let t = match meta & 3 {
                1 => "chiseled_sandstone",
                2 => "smooth_sandstone",
                _ => "sandstone",
            };
            vec![kv("type", t)]
        }
        // Red Sandstone (`BlockRedSandstone.java`)
        179 => {
            let t = match meta & 3 {
                1 => "chiseled_red_sandstone",
                2 => "smooth_red_sandstone",
                _ => "red_sandstone",
            };
            vec![kv("type", t)]
        }
        // Bed (`BlockBed.java`)
        26 => {
            let facing_idx = meta & 3;
            let is_head = (meta & 8) != 0;
            let occupied = if is_head {
                (meta & 4) != 0
            } else {
                let (dx, dz) = match facing_idx {
                    0 => (0, 1),
                    1 => (-1, 0),
                    2 => (0, -1),
                    _ => (1, 0),
                };
                let head_st = world.get_block(x + dx, y, z + dz);
                blocks::block_id(head_st) == 26 && (blocks::meta(head_st) & 4) != 0
            };
            vec![
                kv("facing", facing_horizontal(facing_idx)),
                kv("occupied", occupied),
                kv("part", if is_head { "head" } else { "foot" }),
            ]
        }
        // Powered / Detector / Activator Rails (`BlockRailPowered.java`, `BlockRailDetector.java`)
        27 | 28 | 157 => vec![
            kv("powered", (meta & 8) != 0),
            kv("shape", rail_shape(meta & 7)),
        ],
        // Normal Rail (`BlockRail.java`)
        66 => vec![kv("shape", rail_shape(meta & 15))],
        // Piston / Sticky Piston (`BlockPistonBase.java`)
        29 | 33 => vec![
            kv("extended", (meta & 8) != 0),
            kv("facing", facing_front(meta & 7)),
        ],
        // Piston Head (`BlockPistonExtension.java`)
        34 => vec![
            kv("facing", facing_front(meta & 7)),
            kv("short", false),
            kv("type", if (meta & 8) != 0 { "sticky" } else { "normal" }),
        ],
        // Tall Grass (`BlockTallGrass.java`)
        31 => {
            let t = match meta & 3 {
                0 => "dead_bush",
                2 => "fern",
                _ => "tall_grass",
            };
            vec![kv("type", t)]
        }
        // Dye-colored blocks (`BlockColored.java`, `BlockStainedGlass.java`, `BlockCarpet.java`)
        35 | 95 | 159 | 171 => vec![kv("color", dye_color(meta))],
        // Stained Glass Pane (`BlockStainedGlassPane.java` + `BlockPane.java`)
        160 => {
            let n = blocks::block_id(world.get_block(x, y, z - 1)) != 0;
            let e = blocks::block_id(world.get_block(x + 1, y, z)) != 0;
            let s = blocks::block_id(world.get_block(x, y, z + 1)) != 0;
            let w = blocks::block_id(world.get_block(x - 1, y, z)) != 0;
            vec![
                kv("color", dye_color(meta)),
                kv("east", e),
                kv("north", n),
                kv("south", s),
                kv("west", w),
            ]
        }
        // Yellow Flower (`BlockFlower.java`)
        37 => vec![kv("type", "dandelion")],
        // Red Flower (`BlockFlower.java`)
        38 => {
            let t = match meta & 15 {
                1 => "blue_orchid",
                2 => "allium",
                3 => "houstonia",
                4 => "red_tulip",
                5 => "orange_tulip",
                6 => "white_tulip",
                7 => "pink_tulip",
                8 => "oxeye_daisy",
                _ => "poppy",
            };
            vec![kv("type", t)]
        }
        // Double Stone Slab (`BlockStoneSlab.java`)
        43 => {
            let v = match meta & 7 {
                1 => "sandstone",
                2 => "wood_old",
                3 => "cobblestone",
                4 => "brick",
                5 => "stone_brick",
                6 => "nether_brick",
                7 => "quartz",
                _ => "stone",
            };
            vec![kv("seamless", (meta & 8) != 0), kv("variant", v)]
        }
        // Stone Slab (`BlockStoneSlab.java`)
        44 => {
            let v = match meta & 7 {
                1 => "sandstone",
                2 => "wood_old",
                3 => "cobblestone",
                4 => "brick",
                5 => "stone_brick",
                6 => "nether_brick",
                7 => "quartz",
                _ => "stone",
            };
            vec![
                kv("half", if (meta & 8) != 0 { "top" } else { "bottom" }),
                kv("variant", v),
            ]
        }
        // Red Sandstone Slabs (`BlockStoneSlabNew.java`)
        181 => vec![
            kv("seamless", (meta & 8) != 0),
            kv("variant", "red_sandstone"),
        ],
        182 => vec![
            kv("half", if (meta & 8) != 0 { "top" } else { "bottom" }),
            kv("variant", "red_sandstone"),
        ],
        // Wooden Slabs (`BlockWoodSlab.java`)
        125 => vec![kv("variant", planks_variant(meta & 7))],
        126 => vec![
            kv("half", if (meta & 8) != 0 { "top" } else { "bottom" }),
            kv("variant", planks_variant(meta & 7)),
        ],
        // TNT (`BlockTNT.java`)
        46 => vec![kv("explode", (meta & 1) != 0)],
        // Torches (`BlockTorch.java`)
        50 => {
            let f = match meta {
                1 => "east",
                2 => "west",
                3 => "south",
                4 => "north",
                _ => "up",
            };
            vec![kv("facing", f)]
        }
        // Redstone Torches (`BlockRedstoneTorch.java`: 75 unlit, 76 lit)
        75 | 76 => {
            let f = match meta {
                1 => "east",
                2 => "west",
                3 => "south",
                4 => "north",
                _ => "up",
            };
            vec![kv("facing", f), kv("lit", block_id == 76)]
        }
        // Fire (`BlockFire.java`)
        51 => vec![kv("age", meta & 15)],
        // All Stairs (`BlockStairs.java`: facing = getFront(5 - (meta & 3)), half = (meta & 4) != 0)
        53 | 67 | 108 | 109 | 114 | 128 | 134 | 135 | 136 | 156 | 163 | 164 | 180 => {
            let f = facing_front(5 - (meta & 3));
            let half = if (meta & 4) != 0 { "top" } else { "bottom" };
            vec![kv("facing", f), kv("half", half), kv("shape", "straight")]
        }
        // Chest, Trapped Chest, Ender Chest, Ladder, Wall Sign, Wall Banner (`facing` via getFront)
        54 | 65 | 68 | 130 | 146 | 177 => vec![kv("facing", facing_horiz_chest(meta))],
        // Furnace & Lit Furnace (`BlockFurnace.java`)
        61 | 62 => vec![kv("facing", facing_horiz_chest(meta)), kv("lit", block_id == 62)],
        // Redstone Ore & Redstone Lamp (unlit vs lit block IDs)
        73 | 74 | 123 | 124 => vec![kv("lit", matches!(block_id, 74 | 124))],
        // Redstone Wire (`BlockRedstoneWire.java`)
        55 => vec![kv("power", meta & 15)],
        // Crops: Wheat, Carrots, Potatoes (`BlockCrops.java`)
        59 | 141 | 142 => vec![kv("age", meta & 7)],
        // Farmland (`BlockFarmland.java`)
        60 => vec![kv("moisture", meta & 7)],
        // Standing Sign & Standing Banner (`BlockStandingSign.java`, `BlockBanner.java`)
        63 | 176 => vec![kv("rotation", meta & 15)],
        // All Doors (`BlockDoor.java`: combines upper & lower half states via `getActualState`)
        64 | 71 | 193..=197 => {
            let is_upper = (meta & 8) != 0;
            let (lower_meta, upper_meta) = if is_upper {
                let below = world.get_block(x, y - 1, z);
                let lm = if blocks::block_id(below) == block_id {
                    blocks::meta(below)
                } else {
                    0
                };
                (lm, meta)
            } else {
                let above = world.get_block(x, y + 1, z);
                let um = if blocks::block_id(above) == block_id {
                    blocks::meta(above)
                } else {
                    8
                };
                (meta, um)
            };
            // Exact `BlockDoor.java:332`: `EnumFacing.getHorizontal(lower_meta & 3).rotateYCCW()`
            // Horizontal: 0=south, 1=west, 2=north, 3=east -> rotateYCCW: 0=east, 1=south, 2=west, 3=north
            let facing = match lower_meta & 3 {
                0 => "east",
                1 => "south",
                2 => "west",
                _ => "north",
            };
            let open = (lower_meta & 4) != 0;
            let hinge = if (upper_meta & 1) != 0 {
                "right"
            } else {
                "left"
            };
            let powered = (upper_meta & 2) != 0;
            vec![
                kv("facing", facing),
                kv("half", if is_upper { "upper" } else { "lower" }),
                kv("hinge", hinge),
                kv("open", open),
                kv("powered", powered),
            ]
        }
        // Lever (`BlockLever.java`)
        69 => {
            let orient = match meta & 7 {
                0 => "down_x",
                1 => "east",
                2 => "west",
                3 => "south",
                4 => "north",
                5 => "up_z",
                6 => "up_x",
                _ => "down_z",
            };
            vec![kv("facing", orient), kv("powered", (meta & 8) != 0)]
        }
        // Pressure Plates (`BlockPressurePlate.java`)
        70 | 72 => vec![kv("powered", (meta & 1) != 0)],
        // Weighted Pressure Plates (`BlockPressurePlateWeighted.java`)
        147 | 148 => vec![kv("power", meta & 15)],
        // Buttons (`BlockButton.java`)
        77 | 143 => {
            let f = match meta & 7 {
                0 => "down",
                1 => "east",
                2 => "west",
                3 => "south",
                4 => "north",
                _ => "up",
            };
            vec![kv("facing", f), kv("powered", (meta & 8) != 0)]
        }
        // Snow Layer (`BlockSnow.java`: 1..=8)
        78 => vec![kv("layers", (meta & 7) + 1)],
        // Cactus / Sugar Cane (`BlockCactus.java`, `BlockReed.java`)
        81 | 83 => vec![kv("age", meta & 15)],
        // Jukebox (`BlockJukebox.java`)
        84 => vec![kv("has_record", (meta & 1) != 0)],
        // Fences / Iron Bars / Glass Pane (`BlockFence.java`, `BlockPane.java`)
        85 | 101 | 102 | 113 | 188..=192 => {
            let n = blocks::block_id(world.get_block(x, y, z - 1)) != 0;
            let e = blocks::block_id(world.get_block(x + 1, y, z)) != 0;
            let s = blocks::block_id(world.get_block(x, y, z + 1)) != 0;
            let w = blocks::block_id(world.get_block(x - 1, y, z)) != 0;
            vec![
                kv("east", e),
                kv("north", n),
                kv("south", s),
                kv("west", w),
            ]
        }
        // Pumpkin / Jack o'Lantern (`BlockPumpkin.java`)
        86 | 91 => vec![kv("facing", facing_horizontal(meta & 3))],
        // Nether Portal (`BlockPortal.java`)
        90 => vec![kv("axis", if (meta & 3) == 2 { "z" } else { "x" })],
        // Cake (`BlockCake.java`)
        92 => vec![kv("bites", (meta & 7).min(6))],
        // Redstone Repeater (`BlockRedstoneRepeater.java`)
        93 | 94 => vec![
            kv("delay", 1 + ((meta >> 2) & 3)),
            kv("facing", facing_horizontal(meta & 3)),
            kv("locked", false),
            kv("powered", block_id == 94),
        ],
        // Trapdoors (`BlockTrapDoor.java`)
        96 | 167 => {
            let f = match meta & 3 {
                0 => "north",
                1 => "south",
                2 => "west",
                _ => "east",
            };
            vec![
                kv("facing", f),
                kv("half", if (meta & 8) != 0 { "top" } else { "bottom" }),
                kv("open", (meta & 4) != 0),
            ]
        }
        // Monster Egg (`BlockSilverfish.java`)
        97 => {
            let v = match meta & 7 {
                1 => "cobblestone",
                2 => "stone_brick",
                3 => "mossy_brick",
                4 => "cracked_brick",
                5 => "chiseled_brick",
                _ => "stone",
            };
            vec![kv("variant", v)]
        }
        // Stone Brick (`BlockStoneBrick.java`)
        98 => {
            let v = match meta & 3 {
                1 => "mossy_stonebrick",
                2 => "cracked_stonebrick",
                3 => "chiseled_stonebrick",
                _ => "stonebrick",
            };
            vec![kv("variant", v)]
        }
        // Huge Mushroom Blocks (`BlockHugeMushroom.java`)
        99 | 100 => {
            let v = match meta & 15 {
                1 => "north_west",
                2 => "north",
                3 => "north_east",
                4 => "west",
                5 => "center",
                6 => "east",
                7 => "south_west",
                8 => "south",
                9 => "south_east",
                10 => "stem",
                14 => "all_outside",
                15 => "all_stem",
                _ => "all_inside",
            };
            vec![kv("variant", v)]
        }
        // Pumpkin & Melon Stems (`BlockStem.java`)
        104 | 105 => vec![kv("age", meta & 7), kv("facing", "up")],
        // Vines (`BlockVine.java`)
        106 => {
            let up = blocks::is_opaque(world.get_block(x, y + 1, z));
            vec![
                kv("east", (meta & 8) != 0),
                kv("north", (meta & 4) != 0),
                kv("south", (meta & 1) != 0),
                kv("up", up),
                kv("west", (meta & 2) != 0),
            ]
        }
        // Fence Gates (`BlockFenceGate.java`)
        107 | 183..=187 => vec![
            kv("facing", facing_horizontal(meta & 3)),
            kv("open", (meta & 4) != 0),
            kv("powered", (meta & 8) != 0),
        ],
        // Nether Wart (`BlockNetherWart.java`)
        115 => vec![kv("age", meta & 3)],
        // Brewing Stand (`BlockBrewingStand.java`)
        117 => vec![
            kv("has_bottle_0", (meta & 1) != 0),
            kv("has_bottle_1", (meta & 2) != 0),
            kv("has_bottle_2", (meta & 4) != 0),
        ],
        // Cauldron (`BlockCauldron.java`)
        118 => vec![kv("level", meta & 3)],
        // End Portal Frame (`BlockEndPortalFrame.java`)
        120 => vec![
            kv("eye", (meta & 4) != 0),
            kv("facing", facing_horizontal(meta & 3)),
        ],
        // Cocoa (`BlockCocoa.java`)
        127 => vec![
            kv("age", ((meta >> 2) & 3).min(2)),
            kv("facing", facing_horizontal(meta & 3)),
        ],
        // Tripwire Hook (`BlockTripWireHook.java`)
        131 => vec![
            kv("attached", (meta & 4) != 0),
            kv("facing", facing_horizontal(meta & 3)),
            kv("powered", (meta & 8) != 0),
        ],
        // Tripwire (`BlockTripWire.java`)
        132 => vec![
            kv("attached", (meta & 4) != 0),
            kv("disarmed", (meta & 8) != 0),
            kv("powered", (meta & 1) != 0),
            kv("suspended", (meta & 2) != 0),
        ],
        // Command Block (`BlockCommandBlock.java`)
        137 => vec![kv("triggered", (meta & 1) != 0)],
        // Cobblestone Wall (`BlockWall.java`)
        139 => vec![kv(
            "variant",
            if (meta & 1) != 0 {
                "mossy_cobblestone"
            } else {
                "cobblestone"
            },
        )],
        // Flower Pot (`BlockFlowerPot.java`)
        140 => vec![kv("legacy_data", meta & 15)],
        // Skull (`BlockSkull.java`)
        144 => vec![
            kv("facing", facing_front(meta & 7)),
            kv("nodrop", (meta & 8) != 0),
        ],
        // Anvil (`BlockAnvil.java`)
        145 => vec![
            kv("damage", ((meta >> 2) & 3).min(2)),
            kv("facing", facing_horizontal(meta & 3)),
        ],
        // Comparator (`BlockRedstoneComparator.java`)
        149 | 150 => vec![
            kv("facing", facing_horizontal(meta & 3)),
            kv("mode", if (meta & 4) != 0 { "subtract" } else { "compare" }),
            kv("powered", (meta & 8) != 0 || block_id == 150),
        ],
        // Daylight Detector (`BlockDaylightDetector.java`)
        151 | 178 => vec![kv("power", meta & 15)],
        // Hopper (`BlockHopper.java`)
        154 => vec![
            kv("enabled", (meta & 8) == 0),
            kv("facing", facing_front(meta & 7)),
        ],
        // Quartz Block (`BlockQuartz.java`)
        155 => {
            let v = match meta {
                1 => "chiseled",
                2 => "lines_y",
                3 => "lines_x",
                4 => "lines_z",
                _ => "default",
            };
            vec![kv("variant", v)]
        }
        // Prismarine (`BlockPrismarine.java`)
        168 => {
            let v = match meta & 3 {
                1 => "prismarine_bricks",
                2 => "dark_prismarine",
                _ => "prismarine",
            };
            vec![kv("variant", v)]
        }
        // Hay Bale (`BlockHay.java`)
        170 => {
            let axis = match meta & 12 {
                4 => "x",
                8 => "z",
                _ => "y",
            };
            vec![kv("axis", axis)]
        }
        // Double Plant (`BlockDoublePlant.java`: upper half inherits variant from lower half)
        175 => {
            let is_upper = (meta & 8) != 0;
            let lower_meta = if is_upper {
                let below = world.get_block(x, y - 1, z);
                if blocks::block_id(below) == 175 {
                    blocks::meta(below)
                } else {
                    0
                }
            } else {
                meta
            };
            let v = match lower_meta & 7 {
                1 => "syringa",
                2 => "double_grass",
                3 => "double_fern",
                4 => "double_rose",
                5 => "paeonia",
                _ => "sunflower",
            };
            vec![
                kv("half", if is_upper { "upper" } else { "lower" }),
                kv("variant", v),
            ]
        }
        // Stateless vanilla blocks (e.g. cobblestone, bedrock, obsidian, crafting_table, glass...)
        _ => Vec::new(),
    }
}

/// Parses a top-level SNBT / Mojangson compound (`{...}`) into an [`NbtCompound`]
/// using the canonical [`valkyria_nbt::snbt::parse_snbt_compound`] parser.
pub fn parse_snbt_compound(input: &str) -> Option<NbtCompound> {
    valkyria_nbt::snbt::parse_snbt_compound(input).ok()
}

/// Resolves a vanilla 1.8.9 item ID from either a numeric ID or namespaced/unnamespaced name
/// (e.g. `"minecraft:diamond_sword"` -> `276`, `"stone"` -> `1`).
pub(super) fn resolve_vanilla_item_id(tag: &NbtTag) -> Option<i16> {
    if let Some(num) = tag.as_i16_lossy()
        && num > 0
        && item_name(num) != "unknown"
    {
        return Some(num);
    }
    let NbtTag::String(raw) = tag else {
        return None;
    };
    let trimmed = raw.trim();
    if let Ok(num) = trimmed.parse::<i16>()
        && num > 0
        && item_name(num) != "unknown"
    {
        return Some(num);
    }
    let key = if let Some((ns, path)) = trimmed.split_once(':') {
        if ns.eq_ignore_ascii_case("minecraft") {
            path.to_ascii_lowercase()
        } else {
            return None;
        }
    } else {
        trimmed.to_ascii_lowercase()
    };
    (1i16..=431)
        .chain(2256i16..=2267)
        .find(|&id| item_name(id) == key)
}

/// Parses a chat `show_item` SNBT payload into a live 1.8.9 [`ItemStack`]
/// (`GuiScreen.java:193-196`, `ItemStack.loadItemStackFromNBT`).
pub fn parse_show_item_snbt(snbt: &str) -> Option<ItemStack> {
    let root = parse_snbt_compound(snbt)?;
    let id_tag = root.get("id")?;
    let item_id = resolve_vanilla_item_id(id_tag)?;
    let count = root
        .get("Count")
        .and_then(NbtTag::as_i16_lossy)
        .unwrap_or(1)
        .clamp(1, 127) as u8;
    let damage = root
        .get("Damage")
        .and_then(NbtTag::as_i16_lossy)
        .unwrap_or(0);
    let nbt = root.get_compound("tag").cloned();
    Some(ItemStack {
        item_id,
        count,
        damage,
        nbt,
    })
}

/// Formats a chat `show_item` SNBT string into rich vanilla 1.8.9 tooltip lines
/// (`GuiScreen.java:189-204`, `ItemStack.getTooltip`).
pub fn format_chat_show_item_tooltip(snbt: &str, advanced: bool) -> Vec<String> {
    let Some(stack) = parse_show_item_snbt(snbt) else {
        return vec!["§cInvalid Item!".to_owned()];
    };
    let mut lines = Vec::new();
    let hide_flags = stack
        .nbt
        .as_ref()
        .and_then(|n| n.get_int("HideFlags"))
        .unwrap_or(0);
    let applied_enchs = extract_applied_enchantments(&stack);
    let stored_enchs = valkyria_nbt::combat_and_enchants::extract_stored_enchantments(&stack);
    let has_ench = !applied_enchs.is_empty() || !stored_enchs.is_empty();

    // Title line with vanilla rarity color & custom display.Name italicization
    let rarity = match (stack.item_id, stack.damage, has_ench) {
        (322, 1, _) => "§d", // Enchanted Golden Apple (Epic)
        (138 | 399 | 122, _, _) => "§b", // Beacon / Nether Star / Dragon Egg (Rare)
        (322, 0, _) | (403, _, _) | (2256..=2267, _, _) => "§e", // Uncommon
        (_, _, true) => "§b", // Enchanted common item -> Rare (Aqua)
        _ => "§f",
    };
    let mut title = if let Some(custom) = stack.display_name() {
        format!("{rarity}§o{custom}")
    } else {
        let base = vanilla_item_display_name(stack.item_id as u16, stack.damage.max(0) as u16)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                item_name(stack.item_id)
                    .split('_')
                    .map(|w| {
                        let mut c = w.chars();
                        match c.next() {
                            Some(first) => format!("{}{}", first.to_ascii_uppercase(), c.as_str()),
                            None => String::new(),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            });
        format!("{rarity}{base}")
    };
    if advanced {
        let id = stack.item_id.max(0) as u16;
        if stack.damage != 0 {
            title.push_str(&format!("§r (#{id:04}/{})", stack.damage));
        } else {
            title.push_str(&format!("§r (#{id:04})"));
        }
    }
    lines.push(title);

    // Stored enchantments on Enchanted Book (`403`)
    if (hide_flags & 32) == 0 && stack.item_id == 403 {
        for e in &stored_enchs {
            if let Some(line) = format_enchantment_line(e.id.id() as u16, e.level) {
                lines.push(format!("§7{line}"));
            }
        }
    }

    // Applied enchantments (`ench`)
    if (hide_flags & 1) == 0 {
        for e in &applied_enchs {
            if let Some(line) = format_enchantment_line(e.id.id() as u16, e.level) {
                lines.push(format!("§7{line}"));
            }
        }
    }

    // Dyed leather armor (`298..=301`)
    if matches!(stack.item_id, 298..=301)
        && let Some(rgb) = stack
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("display"))
            .and_then(|d| d.get_int("color"))
    {
        if advanced {
            lines.push(format!("§7Color: #{:06X}", (rgb as u32) & 0xFF_FFFF));
        } else {
            lines.push("§7§oDyed".to_owned());
        }
    }

    // Written book (`387`) author & generation
    if (hide_flags & 32) == 0
        && stack.item_id == 387
        && let Some(nbt) = stack.nbt.as_ref()
    {
        if let Some(author) = nbt.get_string("author")
            && !author.is_empty()
        {
            lines.push(format!("§7by {author}"));
        }
        let gen_label = match nbt.get_int("generation").unwrap_or(0) {
            0 => "Original",
            1 => "Copy of original",
            2 => "Copy of a copy",
            _ => "Tattered",
        };
        lines.push(format!("§7{gen_label}"));
    }

    // Custom display.Lore lines
    for l in stack.lore() {
        lines.push(format!("§5§o{l}"));
    }

    // Unbreakable (`HideFlags & 4 == 0`)
    if (hide_flags & 4) == 0
        && stack
            .nbt
            .as_ref()
            .and_then(|n| n.get_bool("Unbreakable"))
            .unwrap_or(false)
    {
        lines.push("§9Unbreakable".to_owned());
    }

    if advanced {
        lines.push(format!("§8minecraft:{}", item_name(stack.item_id)));
        if let Some(nbt) = stack.nbt.as_ref()
            && !nbt.is_empty()
        {
            lines.push(format!("§8NBT: {} tag(s)", nbt.len()));
        }
    }

    lines
}

/// Maps a vanilla 1.8.9 `EntityList` string name to its numeric ID (`EntityList.getIDFromString`).
pub(super) fn entity_id_from_vanilla_name(name: &str) -> u16 {
    u16::from(valkyria_core::entities::entity_id(name).unwrap_or(0))
}

/// Formats a chat `show_entity` SNBT payload into vanilla 1.8.9 tooltip lines
/// (`GuiScreen.java:205-226`: `name`, optional `Type: <type> (<id>)`, and `id`).
pub fn format_chat_show_entity_tooltip(snbt: &str) -> Vec<String> {
    let Some(compound) = parse_snbt_compound(snbt) else {
        return vec!["§cInvalid Entity!".to_owned()];
    };
    let name = compound.get_string("name").map(str::to_owned);
    let ty = compound.get_string("type").map(str::to_owned);
    let id = compound.get_string("id").map(str::to_owned);
    if name.is_none() && ty.is_none() && id.is_none() {
        return vec!["§cInvalid Entity!".to_owned()];
    }
    let mut lines = Vec::with_capacity(3);
    lines.push(name.unwrap_or_default());
    if let Some(ty_name) = ty
        && !ty_name.is_empty()
    {
        let num_id = entity_id_from_vanilla_name(&ty_name);
        if num_id > 0 {
            lines.push(format!("Type: {ty_name} ({num_id})"));
        } else {
            lines.push(format!("Type: {ty_name}"));
        }
    }
    if let Some(id_str) = id
        && !id_str.is_empty()
    {
        lines.push(id_str);
    }
    lines
}

/// Word-wraps `text` to `max_width_px` GUI pixels using bitmap font widths (`GuiScreen.java:238`).
pub(super) fn wrap_tooltip_text_to_width(text: &str, max_width_px: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut current = String::new();
        for word in para.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
            } else {
                let candidate = format!("{current} {word}");
                if measure_text(1.0, &candidate) <= max_width_px {
                    current = candidate;
                } else {
                    out.push(std::mem::take(&mut current));
                    current.push_str(word);
                }
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    out
}

/// Formats a chat `show_achievement` payload into vanilla 1.8.9 tooltip lines
/// (`GuiScreen.java:229-245`, `Achievement.java:76-79`).
pub fn format_chat_show_achievement_tooltip(stat_id: &str) -> Vec<String> {
    let trimmed = stat_id.trim();
    if let Some(ach) = achievement_by_key(trimmed) {
        let title_col = if ach.is_special { "§5" } else { "§a" };
        let mut lines = vec![
            format!("{title_col}{}", ach.title),
            "§f§oAchievement".to_owned(),
        ];
        let desc = ach.formatted_description("E");
        lines.extend(wrap_tooltip_text_to_width(&desc, 150.0));
        return lines;
    }
    if let Some(rest) = trimmed.strip_prefix("stat.")
        && !rest.is_empty()
    {
        let pretty = rest
            .replace('.', " ")
            .split_whitespace()
            .map(|w| {
                let mut c = w.chars();
                match c.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), c.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        return vec![pretty, "§f§oStatistic".to_owned()];
    }
    vec!["§cInvalid statistic/achievement!".to_owned()]
}


/// Detect real host CPU brand string + thread count for authentic F3 debug output.
pub fn detect_cpu_brand_string() -> String {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    #[cfg(target_arch = "x86_64")]
    {
        let max_ext = std::arch::x86_64::__cpuid(0x8000_0000).eax;
        if max_ext >= 0x8000_0004 {
            let mut bytes = [0u8; 48];
            for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004]
                .into_iter()
                .enumerate()
            {
                let res = std::arch::x86_64::__cpuid(leaf);
                let base = i * 16;
                bytes[base..base + 4].copy_from_slice(&res.eax.to_le_bytes());
                bytes[base + 4..base + 8].copy_from_slice(&res.ebx.to_le_bytes());
                bytes[base + 8..base + 12].copy_from_slice(&res.ecx.to_le_bytes());
                bytes[base + 12..base + 16].copy_from_slice(&res.edx.to_le_bytes());
            }
            let nul_pos = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            let brand = String::from_utf8_lossy(&bytes[..nul_pos])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !brand.is_empty() {
                return format!("{cores}x {brand}");
            }
        }
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if let Ok(out) = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "machdep.cpu.brand_string"]).output()
        && out.status.success()
    {
        return format!("{cores}x {}", String::from_utf8_lossy(&out.stdout).trim());
    }
    format!("{cores}x {} CPU", std::env::consts::ARCH)
}

/// Detect real current process working-set RAM and total system RAM in MB for F3 debug overlay.
/// Cached at 4 Hz (`250 ms`) so open F3 debug overlay never hammers Win32 kernel syscalls at 3,000+ FPS.
pub fn detect_ram_usage_mb() -> (u64, u64) {
    static RAM_CACHE: std::sync::OnceLock<std::sync::Mutex<(std::time::Instant, u64, u64)>> =
        std::sync::OnceLock::new();
    let cache = RAM_CACHE.get_or_init(|| {
        std::sync::Mutex::new((
            std::time::Instant::now()
                .checked_sub(std::time::Duration::from_secs(1))
                .unwrap_or_else(std::time::Instant::now),
            64,
            1024,
        ))
    });
    if let Ok(guard) = cache.lock()
        && guard.0.elapsed() < std::time::Duration::from_millis(250)
    {
        return (guard.1, guard.2);
    }
    let fresh = detect_ram_usage_mb_uncached();
    if let Ok(mut guard) = cache.lock() {
        *guard = (std::time::Instant::now(), fresh.0, fresh.1);
    }
    fresh
}

pub(super) fn detect_ram_usage_mb_uncached() -> (u64, u64) {
    let total_mb = valkyria_render::hardware::detect_system_ram_mib().max(1);
    #[cfg(windows)]
    {
        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn K32GetProcessMemoryInfo(
                process: isize,
                ppsmem_counters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }
        let mut used_mb = 64u64;
        unsafe {
            let mut pmc = std::mem::zeroed::<ProcessMemoryCounters>();
            pmc.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
                used_mb = ((pmc.working_set_size as u64) / (1024 * 1024)).max(1);
            }
        }
        (used_mb, total_mb)
    }
    #[cfg(target_os = "linux")]
    {
        let mut used_mb = 128u64;
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    if let Some(kb) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        used_mb = (kb / 1024).max(1);
                        break;
                    }
                }
            }
        }
        (used_mb, total_mb)
    }
    #[cfg(target_os = "macos")]
    {
        let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::uninit();
        let size = std::mem::size_of::<libc::proc_taskinfo>() as i32;
        // SAFETY: proc_pidinfo gets an aligned buffer of the size for PROC_PIDTASKINFO.
        let bytes = unsafe {
            libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTASKINFO, 0,
                info.as_mut_ptr().cast(), size)
        };
        let resident = if bytes == size {
            // SAFETY: the OS returned the complete task info structure.
            unsafe { info.assume_init() }.pti_resident_size
        } else {
            0
        };
        (resident / (1024 * 1024), total_mb)
    }
}

