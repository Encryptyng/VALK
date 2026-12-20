//! Real OptiFine / Iris `.zip` & directory shaderpack engine for native Vulkan (`VkFast`).
//!
//! Architecture:
//! - `Shaders: OFF` (default) never allocates or executes any shaderpack pass (**0.00 µs** overhead,
//!   100% 1:1 vanilla 1.8.9 rendering parity).
//! - When a shaderpack is active, [`loader`] reads `.zip` or unpacked `shaders/` directories
//!   (including `shaders.properties`, `block.properties`, `entity.properties`, `lang/en_US.lang`,
//!   and persisted `<pack>.txt` option overrides).
//! - [`preprocess`] expands recursive `#include`s, extracts/patches `#define` and `const` shader
//!   options & profiles, and parses OptiFine buffer directives (`DRAWBUFFERS`, `RENDERTARGETS`,
//!   `shadowMapResolution`, `shadowDistance`, `colortexNFormat`, `colortexNClear`, etc.).
//! - [`transpile`] converts OptiFine/Iris GLSL (`120`/`130`/`150`/`330`/`400`/`450`) to Vulkan
//!   GLSL `450`, compiles via `naga::front::glsl` -> `naga::back::spv`, and caches SPIR-V binaries
//!   on disk under `.local/shader_cache/`.
//! - [`reference_pack`] ships an authentic, editable OptiFine-format `.zip` pack
//!   (`ValkyriaOptiFine_Vibrant.zip`) with real shadows, waving plants, animated water, bloom,
//!   volumetric sunlight, and ACES tonemapping so users can test shaders out of the box or drop
//!   in any OptiFine/Iris `.zip` pack.

pub mod loader;
pub mod preprocess;
pub mod reference_pack;
pub mod transpile;
pub mod vk_pipeline;

use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Semantic block material classes packed into `GpuTerrainVertex.color_shade[3]` bits `3..8`
/// (`0..=31`) so OptiFine/Iris `mc_Entity.x` works directly from the 24-byte `GpuTerrainVertex`
/// mega-buffer with ZERO extra VRAM and ZERO chunk re-meshing when toggling shaders!
pub mod block_class {
    pub const DEFAULT: u8 = 0;
    pub const WATER: u8 = 1;
    pub const LAVA: u8 = 2;
    pub const LEAVES: u8 = 3;
    pub const TALL_GRASS: u8 = 4;
    pub const FLOWERS: u8 = 5;
    pub const CROPS: u8 = 6;
    pub const VINES: u8 = 7;
    pub const LILYPAD: u8 = 8;
    pub const TORCH: u8 = 9;
    pub const FIRE: u8 = 10;
    pub const GLOWSTONE: u8 = 11;
    pub const SEA_LANTERN: u8 = 12;
    pub const REDSTONE_LAMP_LIT: u8 = 13;
    pub const BEACON: u8 = 14;
    pub const PORTAL: u8 = 15;
    pub const ICE: u8 = 16;
    pub const GLASS: u8 = 17;
    pub const STAINED_GLASS: u8 = 18;
    pub const SLIME: u8 = 19;
    pub const SAND: u8 = 20;
    pub const SNOW: u8 = 21;
    pub const METAL_BLOCK: u8 = 22;
    pub const ORE: u8 = 23;
    pub const STONE: u8 = 24;
    pub const WOOD: u8 = 25;
    pub const GRASS_BLOCK: u8 = 26;
    pub const SAPLING: u8 = 27;
    pub const DOUBLE_PLANT: u8 = 28;
    pub const REDSTONE_TORCH: u8 = 29;
    pub const JACK_O_LANTERN: u8 = 30;
    pub const EMISSIVE_OTHER: u8 = 31;

    /// Maps a Minecraft 1.8.9 numeric block ID (`0..=255`) to its 5-bit shader material class.
    #[inline]
    pub const fn from_block_id(block_id: u16) -> u8 {
        match block_id {
            8 | 9 => WATER,
            10 | 11 => LAVA,
            18 | 161 => LEAVES,
            31 | 32 => TALL_GRASS,
            37 | 38 | 39 | 40 => FLOWERS,
            59 | 141 | 142 | 104 | 105 | 115 => CROPS,
            106 => VINES,
            111 => LILYPAD,
            50 => TORCH,
            51 => FIRE,
            89 => GLOWSTONE,
            169 => SEA_LANTERN,
            124 => REDSTONE_LAMP_LIT,
            138 => BEACON,
            90 | 119 => PORTAL,
            79 | 174 => ICE,
            20 | 102 => GLASS,
            95 | 160 => STAINED_GLASS,
            165 => SLIME,
            12 | 24 | 179 => SAND,
            78 | 80 => SNOW,
            41 | 42 | 57 | 133 | 152 => METAL_BLOCK,
            14 | 15 | 16 | 21 | 56 | 73 | 74 | 129 | 153 => ORE,
            1 | 4 | 48 | 98 => STONE,
            5 | 17 | 162 => WOOD,
            2 | 110 => GRASS_BLOCK,
            6 => SAPLING,
            175 => DOUBLE_PLANT,
            76 => REDSTONE_TORCH,
            91 => JACK_O_LANTERN,
            62 | 116 | 130 => EMISSIVE_OTHER,
            _ => DEFAULT,
        }
    }

    /// Vanilla 1.8.9 fallback numeric `mc_Entity.x` IDs for each semantic class (used when a
    /// shaderpack omits `block.properties`, matching OptiFine 1.8.9's legacy numeric block IDs).
    pub const VANILLA_DEFAULT_IDS: [i32; 32] = [
        0,   // DEFAULT
        8,   // WATER
        10,  // LAVA
        18,  // LEAVES
        31,  // TALL_GRASS
        37,  // FLOWERS
        59,  // CROPS
        106, // VINES
        111, // LILYPAD
        50,  // TORCH
        51,  // FIRE
        89,  // GLOWSTONE
        169, // SEA_LANTERN
        124, // REDSTONE_LAMP_LIT
        138, // BEACON
        90,  // PORTAL
        79,  // ICE
        20,  // GLASS
        95,  // STAINED_GLASS
        165, // SLIME
        12,  // SAND
        78,  // SNOW
        42,  // METAL_BLOCK
        56,  // ORE
        1,   // STONE
        5,   // WOOD
        2,   // GRASS_BLOCK
        6,   // SAPLING
        175, // DOUBLE_PLANT
        76,  // REDSTONE_TORCH
        91,  // JACK_O_LANTERN
        62,  // EMISSIVE_OTHER
    ];

    /// Canonical Minecraft block names associated with each semantic class for matching
    /// `block.properties` entries in modern OptiFine / Iris shaderpacks.
    pub const CLASS_NAMES: [&[&str]; 32] = [
        &[],
        &["water", "flowing_water", "8", "9"],
        &["lava", "flowing_lava", "10", "11"],
        &["leaves", "leaves2", "oak_leaves", "spruce_leaves", "birch_leaves", "jungle_leaves", "acacia_leaves", "dark_oak_leaves", "18", "161"],
        &["tallgrass", "grass", "short_grass", "fern", "deadbush", "31", "32"],
        &["yellow_flower", "red_flower", "dandelion", "poppy", "blue_orchid", "allium", "oxeye_daisy", "37", "38"],
        &["wheat", "carrots", "potatoes", "nether_wart", "59", "141", "142"],
        &["vine", "106"],
        &["waterlily", "lily_pad", "111"],
        &["torch", "wall_torch", "50"],
        &["fire", "51"],
        &["glowstone", "89"],
        &["sea_lantern", "169"],
        &["lit_redstone_lamp", "redstone_lamp", "124"],
        &["beacon", "138"],
        &["portal", "nether_portal", "end_portal", "90", "119"],
        &["ice", "packed_ice", "79", "174"],
        &["glass", "glass_pane", "20", "102"],
        &["stained_glass", "stained_glass_pane", "95", "160"],
        &["slime", "slime_block", "165"],
        &["sand", "sandstone", "12"],
        &["snow", "snow_layer", "78", "80"],
        &["iron_block", "gold_block", "diamond_block", "emerald_block", "41", "42", "57", "133"],
        &["diamond_ore", "gold_ore", "iron_ore", "emerald_ore", "lapis_ore", "redstone_ore", "14", "15", "56", "73", "129"],
        &["stone", "cobblestone", "stonebrick", "1", "4"],
        &["planks", "log", "log2", "5", "17"],
        &["grass_block", "mycelium", "2"],
        &["sapling", "oak_sapling", "6"],
        &["double_plant", "tall_grass", "sunflower", "175"],
        &["redstone_torch", "76"],
        &["lit_pumpkin", "jack_o_lantern", "91"],
        &["lit_furnace", "ender_chest", "enchanting_table", "62"],
    ];

    /// Packs a 3-bit face normal index (`0..=7`) and 5-bit block class (`0..=31`) into 1 byte.
    #[inline]
    pub const fn pack_meta(normal_idx: u8, class_id: u8) -> u8 {
        (normal_idx & 0x07) | ((class_id & 0x1F) << 3)
    }

    /// Maps a unit normal vector `[nx, ny, nz]` to a 3-bit index (`0=+Y, 1=-Y, 2=-Z, 3=+Z, 4=-X, 5=+X, 6=diag`).
    #[inline]
    pub fn normal_to_idx(n: [f32; 3]) -> u8 {
        let ax = n[0].abs();
        let ay = n[1].abs();
        let az = n[2].abs();
        if ay >= ax && ay >= az {
            if n[1] >= 0.0 { 0 } else { 1 }
        } else if az >= ax && az >= ay {
            if n[2] <= 0.0 { 2 } else { 3 }
        } else if n[0] <= 0.0 {
            4
        } else {
            5
        }
    }
}

/// Discovered shaderpack on disk (`.zip` archive or unpacked directory).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderPackEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_zip: bool,
}

/// Kind of tweakable shader option discovered from `#define` / `const` lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShaderOptionKind {
    BoolToggle,
    ValueList,
}

/// One user-configurable shader option discovered in a shaderpack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderPackOption {
    pub name: String,
    pub display_name: String,
    pub comment: String,
    pub kind: ShaderOptionKind,
    pub default_value: String,
    pub current_value: String,
    pub values: Vec<String>,
    pub is_const: bool,
}

/// Named preset profile from `shaders.properties` (e.g. `LOW`, `MEDIUM`, `HIGH`, `ULTRA`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderProfile {
    pub name: String,
    pub display_name: String,
    pub overrides: Vec<(String, String)>,
}

/// Maximum OptiFine / Iris color attachments supported (`colortex0..colortex15`).
pub const MAX_COLORTEX: usize = 16;

/// Parsed OptiFine / Iris color attachment format for `colortex0..15`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColortexFormat {
    Rgba8,
    Rgba8Snorm,
    R8,
    Rg8,
    Rgba16F,
    Rgb16F,
    R11G11B10F,
    Rgba32F,
    R32F,
    Rg16F,
    Rgb10A2,
}

impl ColortexFormat {
    pub fn from_optifine_name(name: &str) -> Self {
        match name.trim().to_ascii_uppercase().as_str() {
            "RGBA8_SNORM" | "RGB8_SNORM" | "RG8_SNORM" | "R8_SNORM" => Self::Rgba8Snorm,
            "R8" => Self::R8,
            "RG8" => Self::Rg8,
            "RGBA16F" | "RGBA16" | "RGBA16_SNORM" => Self::Rgba16F,
            "RGB16F" | "RGB16" | "RGB16_SNORM" => Self::Rgb16F,
            "R11F_G11F_B10F" => Self::R11G11B10F,
            "RGBA32F" | "RGB32F" => Self::Rgba32F,
            "R32F" => Self::R32F,
            "RG16F" | "RG16" | "RG32F" => Self::Rg16F,
            "RGB10_A2" | "RGB10_A2UI" => Self::Rgb10A2,
            _ => Self::Rgba8,
        }
    }

    pub fn to_vk_format(self) -> ash::vk::Format {
        use ash::vk::Format;
        match self {
            Self::Rgba8 => Format::R8G8B8A8_UNORM,
            Self::Rgba8Snorm => Format::R8G8B8A8_SNORM,
            Self::R8 => Format::R8_UNORM,
            Self::Rg8 => Format::R8G8_UNORM,
            Self::Rgba16F | Self::Rgb16F => Format::R16G16B16A16_SFLOAT,
            Self::R11G11B10F => Format::B10G11R11_UFLOAT_PACK32,
            Self::Rgba32F => Format::R32G32B32A32_SFLOAT,
            Self::R32F => Format::R32_SFLOAT,
            Self::Rg16F => Format::R16G16_SFLOAT,
            Self::Rgb10A2 => Format::A2B10G10R10_UNORM_PACK32,
        }
    }

    /// True if Vulkan mandates linear-filtered `vkCmdBlitImage` mipmap generation for this format.
    #[inline]
    pub(super) const fn supports_linear_blit_mips(self) -> bool {
        !matches!(self, Self::Rgba32F | Self::R32F)
    }
}

/// Standard OptiFine / Iris shader program stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderProgramId {
    Shadow,
    GbuffersBasic,
    GbuffersSkybasic,
    GbuffersSkytextured,
    GbuffersClouds,
    GbuffersTerrain,
    GbuffersTerrainSolid,
    GbuffersEntities,
    GbuffersBlock,
    GbuffersWater,
    GbuffersHand,
    GbuffersWeather,
    Deferred(u8),
    Composite(u8),
    Final,
}

impl ShaderProgramId {
    /// Total number of distinct `ShaderProgramId` variants for O(1) direct-indexed LUTs.
    pub const COUNT: usize = 45;

    /// Maps this stage to a unique dense index in `0..Self::COUNT` (zero hashing on hot paths!).
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::Shadow => 0,
            Self::GbuffersBasic => 1,
            Self::GbuffersSkybasic => 2,
            Self::GbuffersSkytextured => 3,
            Self::GbuffersClouds => 4,
            Self::GbuffersTerrain => 5,
            Self::GbuffersTerrainSolid => 6,
            Self::GbuffersEntities => 7,
            Self::GbuffersBlock => 8,
            Self::GbuffersWater => 9,
            Self::GbuffersHand => 10,
            Self::GbuffersWeather => 11,
            Self::Deferred(n) => 12 + (n as usize & 15),
            Self::Composite(n) => 28 + (n as usize & 15),
            Self::Final => 44,
        }
    }

    pub fn file_stem(self) -> String {
        match self {
            Self::Shadow => "shadow".to_string(),
            Self::GbuffersBasic => "gbuffers_basic".to_string(),
            Self::GbuffersSkybasic => "gbuffers_skybasic".to_string(),
            Self::GbuffersSkytextured => "gbuffers_skytextured".to_string(),
            Self::GbuffersClouds => "gbuffers_clouds".to_string(),
            Self::GbuffersTerrain => "gbuffers_terrain".to_string(),
            Self::GbuffersTerrainSolid => "gbuffers_terrain_solid".to_string(),
            Self::GbuffersEntities => "gbuffers_entities".to_string(),
            Self::GbuffersBlock => "gbuffers_block".to_string(),
            Self::GbuffersWater => "gbuffers_water".to_string(),
            Self::GbuffersHand => "gbuffers_hand".to_string(),
            Self::GbuffersWeather => "gbuffers_weather".to_string(),
            Self::Deferred(0) => "deferred".to_string(),
            Self::Deferred(n) => format!("deferred{n}"),
            Self::Composite(0) => "composite".to_string(),
            Self::Composite(n) => format!("composite{n}"),
            Self::Final => "final".to_string(),
        }
    }

    pub fn is_fullscreen(self) -> bool {
        matches!(self, Self::Deferred(_) | Self::Composite(_) | Self::Final)
    }

    pub fn is_shadow(self) -> bool {
        matches!(self, Self::Shadow)
    }

    pub fn is_terrain_vertex(self) -> bool {
        matches!(
            self,
            Self::Shadow
                | Self::GbuffersTerrain
                | Self::GbuffersTerrainSolid
                | Self::GbuffersWater
        )
    }

    pub fn is_entity_vertex(self) -> bool {
        matches!(
            self,
            Self::GbuffersEntities | Self::GbuffersBlock | Self::GbuffersHand
        )
    }

    /// OptiFine/Iris custom texture stage group (`texture.<stage>.<colortexN>=<path>`):
    /// `0 = shadow`, `1 = gbuffers`, `2 = deferred`, `3 = composite`, `4 = final`.
    #[inline]
    pub(super) const fn custom_texture_stage_group(self) -> u8 {
        match self {
            Self::Shadow => 0,
            Self::Deferred(_) => 2,
            Self::Composite(_) => 3,
            Self::Final => 4,
            _ => 1,
        }
    }

    /// Parses a shader program stem from `shaders.properties` (e.g. `composite4`, `gbuffers_water`).
    pub(super) fn from_stem(raw: &str) -> Option<Self> {
        let s = raw
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or(raw)
            .to_ascii_lowercase();
        match s.as_str() {
            "shadow" => Some(Self::Shadow),
            "gbuffers_basic" => Some(Self::GbuffersBasic),
            "gbuffers_skybasic" => Some(Self::GbuffersSkybasic),
            "gbuffers_skytextured" => Some(Self::GbuffersSkytextured),
            "gbuffers_clouds" => Some(Self::GbuffersClouds),
            "gbuffers_terrain" => Some(Self::GbuffersTerrain),
            "gbuffers_terrain_solid" => Some(Self::GbuffersTerrainSolid),
            "gbuffers_entities" | "gbuffers_entities_translucent" => Some(Self::GbuffersEntities),
            "gbuffers_block" => Some(Self::GbuffersBlock),
            "gbuffers_water" => Some(Self::GbuffersWater),
            "gbuffers_hand" => Some(Self::GbuffersHand),
            "gbuffers_weather" | "gbuffers_textured" => Some(Self::GbuffersWeather),
            "deferred" => Some(Self::Deferred(0)),
            "composite" => Some(Self::Composite(0)),
            "final" => Some(Self::Final),
            other => {
                if let Some(n) = other.strip_prefix("deferred").and_then(|x| x.parse::<u8>().ok())
                    && n <= 15
                {
                    Some(Self::Deferred(n))
                } else if let Some(n) = other
                    .strip_prefix("composite")
                    .and_then(|x| x.parse::<u8>().ok())
                    && n <= 15
                {
                    Some(Self::Composite(n))
                } else {
                    None
                }
            }
        }
    }

    /// Standard OptiFine fallback chain if a pack doesn't define a specific gbuffer program.
    pub fn fallback_stems(self) -> &'static [&'static str] {
        match self {
            Self::Shadow => &["shadow"],
            Self::GbuffersBasic => &["gbuffers_basic"],
            Self::GbuffersSkybasic => &["gbuffers_skybasic", "gbuffers_basic"],
            Self::GbuffersSkytextured => &["gbuffers_skytextured", "gbuffers_textured", "gbuffers_basic"],
            Self::GbuffersClouds => &["gbuffers_clouds", "gbuffers_textured", "gbuffers_basic"],
            Self::GbuffersTerrain => &[
                "gbuffers_terrain",
                "gbuffers_terrain_solid",
                "gbuffers_textured_lit",
                "gbuffers_textured",
                "gbuffers_basic",
            ],
            Self::GbuffersTerrainSolid => &["gbuffers_terrain_solid"],
            Self::GbuffersEntities => &[
                "gbuffers_entities",
                "gbuffers_textured_lit",
                "gbuffers_textured",
                "gbuffers_basic",
            ],
            Self::GbuffersBlock => &[
                "gbuffers_block",
                "gbuffers_terrain",
                "gbuffers_textured_lit",
                "gbuffers_basic",
            ],
            Self::GbuffersWater => &[
                "gbuffers_water",
                "gbuffers_terrain",
                "gbuffers_textured_lit",
                "gbuffers_basic",
            ],
            Self::GbuffersHand => &[
                "gbuffers_hand",
                "gbuffers_entities",
                "gbuffers_textured_lit",
                "gbuffers_basic",
            ],
            Self::GbuffersWeather => &[
                "gbuffers_weather",
                "gbuffers_textured_lit",
                "gbuffers_textured",
                "gbuffers_skytextured",
                "gbuffers_basic",
            ],
            Self::Deferred(_) | Self::Composite(_) | Self::Final => &[],
        }
    }
}

/// Global buffer & shadow directives extracted across all shaders in a pack.
#[derive(Clone, Debug)]
pub struct BufferConfig {
    pub shadow_enabled: bool,
    pub shadow_map_resolution: u32,
    pub shadow_distance: f32,
    pub shadow_interval_size: f32,
    pub sun_path_rotation: f32,
    pub noise_texture_resolution: u32,
    pub ambient_occlusion_level: f32,
    pub center_depth_halflife: f32,
    pub shadow_hw_filtering: bool,
    pub colortex_formats: [ColortexFormat; MAX_COLORTEX],
    pub colortex_scale: [(f32, f32); MAX_COLORTEX],
    pub colortex_clear: [bool; MAX_COLORTEX],
    pub colortex_clear_color: [[f32; 4]; MAX_COLORTEX],
    pub colortex_mipmap: [bool; MAX_COLORTEX],
    pub colortex_used_count: usize,
    /// Bitmask of `colortex0..15` actually written or sampled by any compiled pass (unused stay 1x1).
    pub colortex_active_mask: u16,
    /// Bitmask of `colortex0..15` written by G-buffer passes.
    pub gbuffers_colortex_mask: u16,
    /// Whether any shader in the pack samples `shadowtex1` / `watershadow`.
    pub uses_shadowtex1: bool,
    /// Whether any non-shadow shader in the pack samples `shadowcolor` / `shadowcolor0` / `shadowcolor1`.
    pub uses_shadowcolor: bool,
    /// Whether any shader in the pack samples `depthtex1`.
    pub uses_depthtex1: bool,
    /// Whether any shader in the pack samples `depthtex2`.
    pub uses_depthtex2: bool,
    /// Whether any vertex shader in the pack samples textures (`texture*`/`texelFetch`/`shadow2D`).
    /// When `false`, Vulkan subpass/barrier destinations narrow to `FRAGMENT_SHADER`, allowing
    /// downstream vertex shading to overlap with upstream fragment/depth drain!
    pub uses_vs_tex_sampling: bool,
    /// Per-stage-group (`0=shadow, 1=gbuffers, 2=deferred, 3=composite, 4=final`) VS texture
    /// sampling flags so passes without downstream VS texture reads keep pure `FRAGMENT_SHADER` barriers.
    pub stage_group_uses_vs_tex: [bool; 5],
    /// Whether any vertex shader samples shadow targets (`shadowtex*`/`shadowcolor*`/`watershadow`).
    pub vs_tex_uses_shadow: bool,
    /// Per-stage-group bitmask of `colortex0..15` bound to static custom textures
    /// (`texture.<stage>.<colortexN>=<path>`), which sample with LINEAR + REPEAT.
    pub stage_custom_colortex_mask: [u16; 5],
    /// Non-empty when opaque G-buffer stages share ONE remapped unified render pass (`<= 8` atts).
    pub unified_opaque_dbs: Vec<u8>,
    /// Non-empty when Pass 4 translucent stages share ONE remapped unified render pass (`<= 8` atts).
    pub unified_pass4_dbs: Vec<u8>,
    /// Per-program viewport scale (`scale.composite4 = 0.4`, etc.).
    pub program_scale: HashMap<ShaderProgramId, (f32, f32)>,
    /// Per-stage fixed-function OpenGL alpha-test thresholds (`alphaTest.<stage>=GREATER <val>`).
    pub stage_alpha_test: HashMap<ShaderProgramId, f32>,
    /// Per-stage bitmask of `colortex0..15` with alpha blending explicitly disabled (`blend.<stage>.<buf>=off`).
    pub stage_blend_off_mask: HashMap<ShaderProgramId, u16>,
    /// Statically scheduled per-pass bitmask of `colortex0..15` requiring hardware mipmap
    /// generation right BEFORE that stage executes (exact OptiFine/Iris per-program
    /// `colortexNMipmapEnabled` semantics — eliminates wasted mipmap chains on non-mip consumers!).
    pub generate_mips_before: HashMap<ShaderProgramId, u16>,
    /// Bitmask of `colortex0..15` that actually need mipmap chains allocated in VRAM.
    pub colortex_mip_alloc_mask: u16,
    pub render_clouds: bool,
    pub render_sun: bool,
    pub render_moon: bool,
    pub shadow_entities: bool,
    pub separate_ao: bool,
    pub old_lighting: bool,
}

impl Default for BufferConfig {
    fn default() -> Self {
        let mut formats = [ColortexFormat::Rgba8; MAX_COLORTEX];
        formats[0] = ColortexFormat::Rgba16F; // colortex0: HDR scene color
        formats[1] = ColortexFormat::Rgba16F; // colortex1: normals / aux
        formats[2] = ColortexFormat::Rgba16F; // colortex2: lightmap / material
        formats[3] = ColortexFormat::Rgba16F; // colortex3: bloom / composite
        Self {
            shadow_enabled: true,
            shadow_map_resolution: 1024,
            shadow_distance: 128.0,
            shadow_interval_size: 2.0,
            sun_path_rotation: 0.0,
            noise_texture_resolution: 64,
            ambient_occlusion_level: 1.0,
            center_depth_halflife: 1.0,
            shadow_hw_filtering: true,
            colortex_formats: formats,
            colortex_scale: [(1.0, 1.0); MAX_COLORTEX],
            colortex_clear: [true; MAX_COLORTEX],
            colortex_clear_color: [[0.0, 0.0, 0.0, 0.0]; MAX_COLORTEX],
            colortex_mipmap: [false; MAX_COLORTEX],
            colortex_used_count: 1,
            colortex_active_mask: 0x0001,
            gbuffers_colortex_mask: 0x0001,
            uses_shadowtex1: false,
            uses_shadowcolor: false,
            uses_depthtex1: false,
            uses_depthtex2: false,
            uses_vs_tex_sampling: false,
            stage_group_uses_vs_tex: [false; 5],
            vs_tex_uses_shadow: false,
            stage_custom_colortex_mask: [0; 5],
            unified_opaque_dbs: Vec::new(),
            unified_pass4_dbs: Vec::new(),
            program_scale: HashMap::new(),
            stage_alpha_test: HashMap::new(),
            stage_blend_off_mask: HashMap::new(),
            generate_mips_before: HashMap::new(),
            colortex_mip_alloc_mask: 0,
            render_clouds: true,
            render_sun: true,
            render_moon: true,
            shadow_entities: true,
            separate_ao: false,
            old_lighting: true,
        }
    }
}

impl BufferConfig {
    /// Returns the effective OpenGL fixed-function alpha-test threshold (`<= threshold` discards)
    /// for `stage`, honoring explicit `alphaTest.<stage>` from `shaders.properties` and standard
    /// OptiFine 1.8.9 defaults for entity/particle/cloud sprite cutouts.
    pub(super) fn effective_alpha_test(&self, stage: ShaderProgramId) -> f32 {
        if let Some(&v) = self.stage_alpha_test.get(&stage) {
            return v.max(0.0);
        }
        match stage {
            ShaderProgramId::GbuffersEntities
            | ShaderProgramId::GbuffersBlock
            | ShaderProgramId::GbuffersHand
            | ShaderProgramId::GbuffersWeather
            | ShaderProgramId::GbuffersClouds
            | ShaderProgramId::GbuffersSkytextured => 0.004,
            _ => 0.0,
        }
    }
}

/// Compiled SPIR-V bytecode and MRT attachment list for one OptiFine program.
#[derive(Clone, Debug)]
pub struct CompiledProgram {
    pub id: ShaderProgramId,
    pub source_stem: String,
    pub vert_spv: Vec<u32>,
    pub frag_spv: Vec<u32>,
    /// Optional `EntityVertex` (48-byte) vertex-shader variant for `ShaderProgramId::Shadow`
    /// so players, mobs, and tile-entities cast dynamic shadows into `shadowtex0`.
    pub extra_entity_vert_spv: Option<Vec<u32>>,
    /// Optional GPU-instanced `GpuEntityBoxInstance` (64-byte per-instance, zero vertex/index
    /// buffer) vertex-shader variant for `Shadow` and `GbuffersEntities`.
    pub extra_box_vert_spv: Option<Vec<u32>>,
    /// Optional GPU-instanced `GpuExtrudedItemInstance` vertex-shader variant for `Shadow` and
    /// `GbuffersEntities` (held swords, bows, tools, and dropped flat items).
    pub extra_extruded_vert_spv: Option<Vec<u32>>,
    /// Optional GPU-instanced `GpuDroppedBlockInstance` vertex-shader variant for `Shadow` and
    /// `GbuffersEntities` (1,500+ TNT crater dropped 3D blocks in 1 instanced draw call).
    pub extra_dropped_block_vert_spv: Option<Vec<u32>>,
    /// Optional zero-discard Early-Z solid-terrain fragment-shader variant for colored-shadow
    /// `Shadow` passes (`uses_shadowcolor == true`) where entity/alpha discards are provably dead.
    pub extra_shadow_solid_frag_spv: Option<Vec<u32>>,
    /// Optional GPU-instanced `GpuParticleInstance` (80-byte retained SSBO) vertex-shader variant
    /// for `GbuffersWeather` so 1,000+ particles render with zero per-frame CPU vertex builds!
    pub extra_particle_vert_spv: Option<Vec<u32>>,
    /// Indices into `colortex0..7` (or `shadowcolor0..1` for `Shadow`) written by `out location N`.
    pub draw_buffers: Vec<u8>,
    pub from_disk_cache: bool,
}

/// Diagnostic summary returned after loading/compiling a shaderpack.
#[derive(Clone, Debug, Default)]
pub struct ShaderCompileReport {
    pub pack_name: String,
    pub compiled_programs: usize,
    pub cache_hits: usize,
    pub compile_ms: f32,
    pub warnings: Vec<String>,
}

/// Result of a synchronous install request on the owning render thread.
#[derive(Debug, PartialEq, Eq)]
pub enum ShaderPackUpdate {
    Applied,
    /// Pipeline creation failed. The previous pack is still installed.
    Rejected(String),
    /// No renderer or lost render worker. No live pack can be assumed.
    Unavailable(String),
}

/// Fully compiled, GPU-ready OptiFine / Iris shaderpack.
#[derive(Clone, Debug)]
pub struct CompiledShaderPack {
    pub entry: ShaderPackEntry,
    pub dimension: i8,
    pub config: BufferConfig,
    pub block_id_table: [i32; 32],
    pub entity_id_map: HashMap<String, i32>,
    pub options: Vec<ShaderPackOption>,
    pub profiles: Vec<ShaderProfile>,
    pub overrides: HashMap<String, String>,
    pub programs: HashMap<ShaderProgramId, CompiledProgram>,
    /// Ordered deferred passes present (`0..=15`).
    pub deferred_passes: Vec<u8>,
    /// Ordered composite passes present (`0..=15`).
    pub composite_passes: Vec<u8>,
    /// Optional custom `noisetex` PNG decoded as RGBA8 (`(width, height, rgba)`).
    pub custom_noisetex: Option<(u32, u32, Vec<u8>)>,
    /// Stage-scoped custom textures (`(stage_group, colortex_idx, width, height, rgba8)`).
    pub stage_custom_textures: Vec<(u8, usize, u32, u32, Vec<u8>)>,
    /// Present when this pack uses the clean-room Native Valk Next-Gen Vulkan shader engine.
    pub native_valk: Option<crate::valk_shaders::ValkNativeConfig>,
    pub report: ShaderCompileReport,
}

/// Unified std140 UBO bound at `(set = 0, binding = 0)` containing ~120 standard OptiFine/Iris
/// uniforms updated once per frame with zero allocations.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct OptifineFrameUniforms {
    // 14 mat4x4 matrices (896 bytes)
    pub gbuffer_model_view: [[f32; 4]; 4],
    pub gbuffer_model_view_inverse: [[f32; 4]; 4],
    pub gbuffer_projection: [[f32; 4]; 4],
    pub gbuffer_projection_inverse: [[f32; 4]; 4],
    pub gbuffer_previous_model_view: [[f32; 4]; 4],
    pub gbuffer_previous_projection: [[f32; 4]; 4],
    pub shadow_model_view: [[f32; 4]; 4],
    pub shadow_model_view_inverse: [[f32; 4]; 4],
    pub shadow_projection: [[f32; 4]; 4],
    pub shadow_projection_inverse: [[f32; 4]; 4],
    pub gl_model_view_matrix: [[f32; 4]; 4],
    pub gl_projection_matrix: [[f32; 4]; 4],
    pub gl_model_view_projection_matrix: [[f32; 4]; 4],
    pub gl_normal_matrix: [[f32; 4]; 4], // upper-left 3x3 padded to mat4 (col-major)
    /// Precomputed `gbufferProjection * gbufferModelView` (eliminates per-vertex 64-FMA `mat4*mat4`!).
    pub gbuffer_view_proj: [[f32; 4]; 4],
    /// Precomputed `shadowProjection * shadowModelView` (eliminates per-vertex 64-FMA `mat4*mat4`!).
    pub shadow_view_proj: [[f32; 4]; 4],

    // Vectors & scalars (packed in vec4/ivec4 std140 slots)
    /// xyz = cameraPosition, w = eyeAltitude
    pub camera_position: [f32; 4],
    /// xyz = previousCameraPosition, w = centerDepthSmooth
    pub prev_camera_position: [f32; 4],
    /// xyz = sunPosition (view space), w = sunAngle
    pub sun_position: [f32; 4],
    /// xyz = moonPosition (view space), w = shadowAngle
    pub moon_position: [f32; 4],
    /// xyz = shadowLightPosition (view space), w = rainStrength
    pub shadow_light_position: [f32; 4],
    /// xyz = upPosition (view space), w = wetness
    pub up_position: [f32; 4],
    /// rgb = skyColor, w = screenBrightness
    pub sky_color: [f32; 4],
    /// rgb = fogColor, w = fogDensity
    pub fog_color: [f32; 4],
    /// x = fogStart, y = fogEnd, z = near, w = far
    pub fog_and_clip: [f32; 4],
    /// x = viewWidth, y = viewHeight, z = aspectRatio, w = frameTime
    pub viewport_and_dt: [f32; 4],
    /// x = frameTimeCounter, y = nightVision, z = blindness, w = alphaTestRef
    pub time_and_fx: [f32; 4],
    /// rgba = entityColor (hurt red flash / creeper flash / hit tint)
    pub entity_color: [f32; 4],
    /// xy = atlasSize, z = shadowMapResolution, w = shadowDistance
    pub atlas_and_shadow: [f32; 4],

    // Integer slots (ivec4)
    /// x = worldTime, y = worldDay, z = moonPhase, w = frameCounter
    pub time_ints: [i32; 4],
    /// x = eyeBrightness.x, y = eyeBrightness.y, z = eyeBrightnessSmooth.x, w = eyeBrightnessSmooth.y
    pub eye_brightness: [i32; 4],
    /// x = heldItemId, y = heldBlockLightValue, z = heldItemId2, w = heldBlockLightValue2
    pub held_items: [i32; 4],
    /// x = isEyeInWater, y = hideGUI, z = entityId, w = blockEntityId
    pub state_ints: [i32; 4],
    /// x = renderStage, y = fogMode, z = isTerrainPass (0/1), w = shadowHwFilter (0/1)
    pub stage_ints: [i32; 4],

    // 32-entry dynamic `block.properties` mc_Entity lookup table (8 ivec4 = 128 bytes)
    pub block_id_table: [[i32; 4]; 8],
    /// x = partial_ticks (for GPU-animated dropped items), yzw = reserved
    pub anim_params: [f32; 4],
}

/// The active game's shader packs, or workspace fixtures for standalone tools.
pub fn default_shaderpacks_dir() -> PathBuf {
    valkyria_core::game_paths::paths().shaders.clone()
}

/// SPIR-V disk cache for the active instance.
pub fn default_shader_cache_dir() -> PathBuf {
    valkyria_core::game_paths::paths().valk.join("shader_cache")
}

/// Scan only the selected shader roots. An empty list uses the active instance.
/// Never add unrelated installations to a custom game directory or test.
pub fn discover_shader_packs(roots: &[PathBuf]) -> Vec<ShaderPackEntry> {
    let default;
    let dirs = if roots.is_empty() {
        default = default_shaderpacks_dir();
        std::slice::from_ref(&default)
    } else {
        roots
    };

    let mut seen_names = std::collections::HashSet::new();
    let mut entries = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in rd.flatten() {
            let path = item.path();
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if fname.ends_with(".txt") || fname.starts_with('.') {
                continue;
            }
            let is_zip = path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
            let is_dir = path.is_dir() && path.join("shaders").is_dir();
            if (is_zip || is_dir) && seen_names.insert(fname.to_ascii_lowercase()) {
                entries.push(ShaderPackEntry {
                    name: fname.to_string(),
                    path,
                    is_zip,
                });
            }
        }
    }
    entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    entries
}

/// Loads, preprocesses, transpiles, and SPIR-V compiles a real OptiFine/Iris shaderpack.
pub fn load_and_compile_shader_pack(
    entry: &ShaderPackEntry,
    dimension: i8,
    cache_dir: Option<&Path>,
) -> Result<CompiledShaderPack, String> {
    compile_shader_pack_with_overrides(entry, dimension, cache_dir, loader::load_override_txt(&entry.path))
}

/// Compile edited settings in memory. Persist them only after the GPU accepts the pack.
pub fn compile_shader_pack_with_overrides(
    entry: &ShaderPackEntry,
    dimension: i8,
    cache_dir: Option<&Path>,
    overrides: HashMap<String, String>,
) -> Result<CompiledShaderPack, String> {
    if crate::valk_shaders::is_valk_native_pack_name(&entry.name) {
        return crate::valk_shaders::build_valk_native_compiled_pack(entry, dimension, overrides);
    }
    let t0 = std::time::Instant::now();
    let vfs = loader::VirtualShaderFs::open(&entry.path)?;
    let block_id_table = loader::parse_block_properties(&vfs);
    let entity_id_map = loader::parse_entity_properties(&vfs);
    let lang = loader::parse_lang_file(&vfs);
    let mut options = preprocess::discover_options(&vfs, &lang);
    for opt in &mut options {
        if let Some(val) = overrides.get(&opt.name) {
            opt.current_value = val.clone();
        }
    }

    let mut effective_defines: HashMap<String, String> = HashMap::new();
    let mut all_option_values: HashMap<String, String> = HashMap::new();
    for opt in &options {
        all_option_values.insert(opt.name.clone(), opt.current_value.clone());
        if opt.current_value != opt.default_value {
            effective_defines.insert(opt.name.clone(), opt.current_value.clone());
        }
    }
    for (k, v) in &overrides {
        all_option_values.insert(k.clone(), v.clone());
        effective_defines.insert(k.clone(), v.clone());
    }

    let props = loader::parse_shaders_properties_with_options(&vfs, &all_option_values);
    let profiles = loader::build_profiles(&props, &lang);

    let dim_prefix = match dimension {
        -1 => "world-1/",
        1 => "world1/",
        _ => "world0/",
    };
    let is_program_enabled = |stem: &str| -> bool {
        let stem_low = stem.to_ascii_lowercase();
        let dim_key = format!("{dim_prefix}{stem_low}");
        let Some(expr) = props
            .program_enabled
            .get(&dim_key)
            .or_else(|| props.program_enabled.get(&stem_low))
        else {
            return true;
        };
        let eval_atom = |atom: &str| -> bool {
            let a = atom.trim();
            if let Some(neg) = a.strip_prefix('!') {
                let k = neg.trim();
                let truthy = all_option_values
                    .get(k)
                    .is_some_and(|v| !v.eq_ignore_ascii_case("false") && v != "0");
                !truthy
            } else if a.eq_ignore_ascii_case("true") {
                true
            } else if a.eq_ignore_ascii_case("false") {
                false
            } else {
                all_option_values
                    .get(a)
                    .is_some_and(|v| !v.eq_ignore_ascii_case("false") && v != "0")
            }
        };
        // Standard OptiFine boolean expression: OR-of-ANDs (`A || B && !C`)
        expr.split("||")
            .any(|clause| clause.split("&&").all(eval_atom))
    };

    let mut config = BufferConfig::default();
    if let Some(se) = props.shadow_enabled {
        config.shadow_enabled = se;
    }
    if let Some(sent) = props.shadow_entities {
        config.shadow_entities = sent;
    }
    if let Some(rc) = props.render_clouds {
        config.render_clouds = rc;
    }
    if let Some(rs) = props.render_sun {
        config.render_sun = rs;
    }
    if let Some(rm) = props.render_moon {
        config.render_moon = rm;
    }
    if let Some(sr) = props.shadow_map_resolution {
        config.shadow_map_resolution = sr;
    }
    if let Some(sd) = props.shadow_distance {
        config.shadow_distance = sd;
    }
    if let Some(hw) = props.shadow_hw_filtering {
        config.shadow_hw_filtering = hw;
    }
    if let Some(ao) = props.ambient_occlusion_level {
        config.ambient_occlusion_level = ao;
    }
    if let Some(sao) = props.separate_ao {
        config.separate_ao = sao;
    }
    if let Some(ol) = props.old_lighting {
        config.old_lighting = ol;
    }
    if let Some(rot) = props.sun_path_rotation {
        config.sun_path_rotation = rot;
    }
    for i in 0..MAX_COLORTEX {
        if let Some(sc) = props.colortex_scale[i] {
            config.colortex_scale[i] = sc;
        }
        if let Some(fmt) = props.colortex_format[i] {
            config.colortex_formats[i] = fmt;
        }
        if let Some(clr) = props.colortex_clear[i] {
            config.colortex_clear[i] = clr;
        }
        if let Some(cc) = props.colortex_clear_color[i] {
            config.colortex_clear_color[i] = cc;
        }
    }
    for (stem, scale) in &props.program_scale {
        if let Some(pid) = ShaderProgramId::from_stem(stem) {
            config.program_scale.insert(pid, *scale);
        }
    }
    for (stem, thresh) in &props.program_alpha_test {
        if let Some(pid) = ShaderProgramId::from_stem(stem) {
            config.stage_alpha_test.insert(pid, *thresh);
        }
    }
    for (stem, mask) in &props.program_blend_off {
        if let Some(pid) = ShaderProgramId::from_stem(stem) {
            *config.stage_blend_off_mask.entry(pid).or_insert(0) |= *mask;
        }
    }
    let stage_custom_textures = loader::load_stage_custom_textures(&vfs, &props);
    for &(sg, ct_idx, _, _, _) in &stage_custom_textures {
        if (sg as usize) < 5 && ct_idx < MAX_COLORTEX {
            config.stage_custom_colortex_mask[sg as usize] |= 1u16 << ct_idx;
        }
    }

    let options_hash = preprocess::hash_overrides(&effective_defines);
    // Mix dimension (`0` Overworld, `-1` Nether, `1` End) into the pack hash so `world-1/` &
    // `world1/` dimension shader overrides NEVER collide with Overworld SPIR-V disk cache entries!
    let dim_pack_hash =
        vfs.content_hash() ^ ((dimension as u8 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let mut warnings = Vec::new();
    let mut programs: HashMap<ShaderProgramId, CompiledProgram> = HashMap::new();
    let mut deferred_passes = Vec::new();
    let mut composite_passes = Vec::new();
    let mut cache_hits = 0usize;

    let mut all_stages: Vec<ShaderProgramId> = vec![
        ShaderProgramId::Shadow,
        ShaderProgramId::GbuffersBasic,
        ShaderProgramId::GbuffersSkybasic,
        ShaderProgramId::GbuffersSkytextured,
        ShaderProgramId::GbuffersClouds,
        ShaderProgramId::GbuffersTerrain,
        ShaderProgramId::GbuffersTerrainSolid,
        ShaderProgramId::GbuffersEntities,
        ShaderProgramId::GbuffersBlock,
        ShaderProgramId::GbuffersWater,
        ShaderProgramId::GbuffersHand,
        ShaderProgramId::GbuffersWeather,
    ];
    for i in 0..=15u8 {
        all_stages.push(ShaderProgramId::Deferred(i));
    }
    for i in 0..=15u8 {
        all_stages.push(ShaderProgramId::Composite(i));
    }
    all_stages.push(ShaderProgramId::Final);

    // First pass: resolve, preprocess, and harvest global buffer/shadow directives from all active programs.
    let mut resolved_sources: Vec<(ShaderProgramId, String, String, String, Vec<u8>, u16)> =
        Vec::new();
    for stage in all_stages {
        if stage == ShaderProgramId::Shadow && !config.shadow_enabled {
            continue;
        }
        if !is_program_enabled(&stage.file_stem()) {
            continue;
        }
        let found = if stage.is_fullscreen() {
            let stem = stage.file_stem();
            vfs.read_program_pair(dimension, &stem).map(|(v, f)| (stem, v, f))
        } else {
            let mut hit = None;
            for &cand in stage.fallback_stems() {
                if let Some((v, f)) = vfs.read_program_pair(dimension, cand) {
                    hit = Some((cand.to_string(), v, f));
                    break;
                }
            }
            hit
        };

        let Some((stem, raw_vsh, raw_fsh)) = found else {
            continue;
        };

        let pp_vsh = preprocess::preprocess_source(
            &vfs,
            dimension,
            &format!("{stem}.vsh"),
            &raw_vsh,
            &effective_defines,
        );
        let pp_fsh = preprocess::preprocess_source(
            &vfs,
            dimension,
            &format!("{stem}.fsh"),
            &raw_fsh,
            &effective_defines,
        );
        let (draw_buffers, stage_mip_req) =
            preprocess::harvest_directives(&pp_vsh, &pp_fsh, stage, &mut config);
        // Track exact sampler & target usage across all stages so `VkShaderPackRuntime` allocates
        // full-res VRAM ONLY for active colortex slots, enables 2x-rate depth-only shadows, and
        // skips unused 1440p/2K depth copies!
        if !stage.is_shadow() {
            for &b in &draw_buffers {
                if (b as usize) < MAX_COLORTEX {
                    config.colortex_active_mask |= 1u16 << b;
                    if !stage.is_fullscreen() {
                        config.gbuffers_colortex_mask |= 1u16 << b;
                    }
                }
            }
        }
        for src in [&pp_vsh, &pp_fsh] {
            if src.contains("shadowtex1") || src.contains("watershadow") {
                config.uses_shadowtex1 = true;
            }
            if !stage.is_shadow() && src.contains("shadowcolor") {
                config.uses_shadowcolor = true;
            }
            if src.contains("depthtex1") {
                config.uses_depthtex1 = true;
            }
            if src.contains("depthtex2") {
                config.uses_depthtex2 = true;
            }
            for (ci, aliases) in [
                (0usize, &["colortex0", "gcolor"][..]),
                (1, &["colortex1", "gdepth"]),
                (2, &["colortex2", "gnormal"]),
                (3, &["colortex3", "composite"]),
                (4, &["colortex4", "gaux1"]),
                (5, &["colortex5", "gaux2"]),
                (6, &["colortex6", "gaux3"]),
                (7, &["colortex7", "gaux4"]),
                (8, &["colortex8"]),
                (9, &["colortex9"]),
                (10, &["colortex10"]),
                (11, &["colortex11"]),
                (12, &["colortex12"]),
                (13, &["colortex13"]),
                (14, &["colortex14"]),
                (15, &["colortex15"]),
            ] {
                if (config.colortex_active_mask & (1u16 << ci)) == 0
                    && aliases.iter().any(|a| src.contains(a))
                {
                    config.colortex_active_mask |= 1u16 << ci;
                    if ci + 1 > config.colortex_used_count {
                        config.colortex_used_count = ci + 1;
                    }
                }
            }
        }
        if transpile::vsh_samples_textures(&pp_vsh) {
            config.uses_vs_tex_sampling = true;
            let sg = (stage.custom_texture_stage_group() as usize).min(4);
            config.stage_group_uses_vs_tex[sg] = true;
            if pp_vsh.contains("shadowtex")
                || pp_vsh.contains("shadowcolor")
                || pp_vsh.contains("watershadow")
                || pp_vsh.contains("shadow2D")
            {
                config.vs_tex_uses_shadow = true;
            }
        }
        resolved_sources.push((stage, stem, pp_vsh, pp_fsh, draw_buffers, stage_mip_req));
    }

    // Auto-synthesize zero-discard Early-Z `GbuffersTerrainSolid` when a shaderpack omits an
    // explicit `gbuffers_terrain_solid` stage (e.g. Complementary, BSL, Sildur's, Chocapic)
    // and every active `discard` in `gbuffers_terrain.fsh` is provably unreachable on opaque
    // `RenderLayer::Solid` geometry!
    if !resolved_sources
        .iter()
        .any(|(st, ..)| *st == ShaderProgramId::GbuffersTerrainSolid)
        && let Some((_, stem, pp_vsh, pp_fsh, draw_buffers, _)) = resolved_sources
            .iter()
            .find(|(st, ..)| *st == ShaderProgramId::GbuffersTerrain)
            .cloned()
        && let Some(solid_fsh) =
            transpile::synthesize_solid_no_discard_fsh(&pp_fsh, &block_id_table, &config)
    {
        resolved_sources.push((
            ShaderProgramId::GbuffersTerrainSolid,
            format!("{stem}_solid_ez"),
            pp_vsh,
            solid_fsh,
            draw_buffers,
            0,
        ));
    }

    // Compute unified remapped MRT attachment lists for opaque G-buffer (PASS 2) & translucent
    // Pass 4 so packs with heterogeneous DRAWBUFFERS (`0`, `064`, `0364`, `03648`) merge into
    // ONE single Vulkan render pass with hardware LOAD_OP_CLEAR/LOAD_OP_LOAD per attachment!
    let opaque_stages = [
        ShaderProgramId::GbuffersSkybasic,
        ShaderProgramId::GbuffersSkytextured,
        ShaderProgramId::GbuffersTerrain,
        ShaderProgramId::GbuffersTerrainSolid,
        ShaderProgramId::GbuffersEntities,
    ];
    let pass4_stages = [
        ShaderProgramId::GbuffersClouds,
        ShaderProgramId::GbuffersWater,
        ShaderProgramId::GbuffersWeather,
        ShaderProgramId::GbuffersBasic,
    ];
    let compute_unified = |group: &[ShaderProgramId]| -> Vec<u8> {
        let mut mask = 0u16;
        let mut any_explicit = false;
        for (st, _, _, pf, dbs, _) in &resolved_sources {
            if group.contains(st) {
                if transpile::fsh_has_explicit_layout_out(pf) {
                    any_explicit = true;
                }
                for &b in dbs {
                    if (b as usize) < MAX_COLORTEX {
                        mask |= 1u16 << b;
                    }
                }
            }
        }
        let mut dbs: Vec<u8> = (0u8..MAX_COLORTEX as u8)
            .filter(|&c| ((mask >> c) & 1) != 0)
            .collect();
        if dbs.is_empty() || dbs.len() > 8 {
            return Vec::new();
        }
        if !dbs
            .iter()
            .all(|&c| config.colortex_scale[c as usize] == (1.0, 1.0))
        {
            return Vec::new();
        }
        if any_explicit {
            let prefix_ok = resolved_sources
                .iter()
                .filter(|(st, ..)| group.contains(st))
                .all(|(_, _, _, _, sdbs, _)| dbs.starts_with(sdbs));
            if !prefix_ok {
                return Vec::new();
            }
        }
        if !dbs.contains(&0) && group.contains(&ShaderProgramId::GbuffersTerrain) {
            dbs.insert(0, 0);
            if dbs.len() > 8 {
                return Vec::new();
            }
        }
        dbs
    };
    config.unified_opaque_dbs = compute_unified(&opaque_stages);
    config.unified_pass4_dbs = compute_unified(&pass4_stages);

    // Exact OptiFine/Iris per-program mipmap schedule (`generate_mips_before`):
    // `const bool colortexNMipmapEnabled = true;` in a fullscreen pass generates mipmaps ONLY right
    // BEFORE that requesting pass executes (and only if `colortexN` was written since last mipgen).
    // Legacy packs that declare `MipmapEnabled` only in a G-buffer shader fall back cleanly to
    // any consuming fullscreen pass that samples that `colortexN` while dirty.
    let mut ordered_passes: Vec<(ShaderProgramId, Vec<u8>, u16, u16)> = Vec::new();
    let sample_mip_mask = |src: &str| -> u16 {
        let mut mask = 0u16;
        for (ci, aliases) in [
            (0usize, &["colortex0", "gcolor"][..]),
            (1, &["colortex1", "gdepth"]),
            (2, &["colortex2", "gnormal"]),
            (3, &["colortex3", "composite"]),
            (4, &["colortex4", "gaux1"]),
            (5, &["colortex5", "gaux2"]),
            (6, &["colortex6", "gaux3"]),
            (7, &["colortex7", "gaux4"]),
            (8, &["colortex8"]),
            (9, &["colortex9"]),
            (10, &["colortex10"]),
            (11, &["colortex11"]),
            (12, &["colortex12"]),
            (13, &["colortex13"]),
            (14, &["colortex14"]),
            (15, &["colortex15"]),
        ] {
            if !config.colortex_mipmap[ci] {
                continue;
            }
            let sampled_with_mip = aliases.iter().any(|a| {
                src.contains(&format!("texture2D({a}"))
                    || src.contains(&format!("texture2DLod({a}"))
                    || src.contains(&format!("texture({a}"))
                    || src.contains(&format!("textureLod({a}"))
                    || src.contains(&format!("textureGrad({a}"))
            });
            if sampled_with_mip {
                mask |= 1u16 << ci;
            }
        }
        mask
    };
    let mut fullscreen_declared_mips: u16 = 0;
    for i in 0..=15u8 {
        if let Some((_, _, _, pf, dbs, mreq)) = resolved_sources
            .iter()
            .find(|(st, ..)| *st == ShaderProgramId::Deferred(i))
        {
            fullscreen_declared_mips |= *mreq;
            ordered_passes.push((
                ShaderProgramId::Deferred(i),
                dbs.clone(),
                sample_mip_mask(pf),
                *mreq,
            ));
        }
    }
    for &st in &pass4_stages {
        if let Some((_, _, _, pf, dbs, mreq)) = resolved_sources.iter().find(|(s, ..)| *s == st) {
            ordered_passes.push((st, dbs.clone(), sample_mip_mask(pf), *mreq));
        }
    }
    for i in 0..=15u8 {
        if let Some((_, _, _, pf, dbs, mreq)) = resolved_sources
            .iter()
            .find(|(st, ..)| *st == ShaderProgramId::Composite(i))
        {
            fullscreen_declared_mips |= *mreq;
            ordered_passes.push((
                ShaderProgramId::Composite(i),
                dbs.clone(),
                sample_mip_mask(pf),
                *mreq,
            ));
        }
    }
    if let Some((_, _, _, pf, dbs, mreq)) = resolved_sources
        .iter()
        .find(|(st, ..)| *st == ShaderProgramId::Final)
    {
        fullscreen_declared_mips |= *mreq;
        ordered_passes.push((
            ShaderProgramId::Final,
            dbs.clone(),
            sample_mip_mask(pf),
            *mreq,
        ));
    }
    let mut legacy_mip_mask: u16 = 0;
    for ci in 0..MAX_COLORTEX {
        if config.colortex_mipmap[ci] && ((fullscreen_declared_mips >> ci) & 1) == 0 {
            legacy_mip_mask |= 1u16 << ci;
        }
    }
    let mut mip_dirty_mask: u16 = config.colortex_active_mask;
    let mut alloc_mip_mask: u16 = 0;
    for (stage, dbs, sampled_mask, stage_mip_req) in &ordered_passes {
        if stage.is_fullscreen() {
            let req = *stage_mip_req | (legacy_mip_mask & *sampled_mask);
            let need = req & mip_dirty_mask;
            if need != 0 {
                config.generate_mips_before.insert(*stage, need);
                alloc_mip_mask |= need;
                mip_dirty_mask &= !need;
            }
        }
        for &c in dbs {
            if (c as usize) < MAX_COLORTEX {
                mip_dirty_mask |= 1u16 << c;
            }
        }
    }
    config.colortex_mip_alloc_mask = alloc_mip_mask;

    // Deduplicate identical fallback stems when vertex layout, output locations, and alphaTest match.
    let mut stem_compile_cache: HashMap<(String, u8, Vec<u32>, u32), (Vec<u32>, Vec<u32>, bool)> =
        HashMap::new();
    for (stage, stem, pp_vsh, pp_fsh, draw_buffers, _) in resolved_sources {
        let layout_tag: u8 = if stage.is_fullscreen() {
            2
        } else if stage.is_terrain_vertex() {
            0
        } else if stage.is_entity_vertex() {
            1
        } else {
            3
        };
        let frag_out_locs: Vec<u32> = if !config.unified_opaque_dbs.is_empty()
            && opaque_stages.contains(&stage)
            && !transpile::fsh_has_explicit_layout_out(&pp_fsh)
        {
            draw_buffers
                .iter()
                .map(|b| {
                    config
                        .unified_opaque_dbs
                        .iter()
                        .position(|x| x == b)
                        .unwrap_or(0) as u32
                })
                .collect()
        } else if !config.unified_pass4_dbs.is_empty()
            && pass4_stages.contains(&stage)
            && !transpile::fsh_has_explicit_layout_out(&pp_fsh)
        {
            draw_buffers
                .iter()
                .map(|b| {
                    config
                        .unified_pass4_dbs
                        .iter()
                        .position(|x| x == b)
                        .unwrap_or(0) as u32
                })
                .collect()
        } else {
            (0..draw_buffers.len() as u32).collect()
        };
        let alpha_bits = config.effective_alpha_test(stage).to_bits();
        let cache_tuple = (stem.clone(), layout_tag, frag_out_locs.clone(), alpha_bits);
        // Cache the shared vertex and fragment program. Extra passes depend on
        // the consuming stage, even when two stages use the same source stem.
        let (vert_spv, frag_spv, from_cache) = if let Some(program) = stem_compile_cache.get(&cache_tuple) {
            program.clone()
        } else {
            let compiled = transpile::compile_optifine_program(
                stage, &stem, &pp_vsh, &pp_fsh, &draw_buffers, &frag_out_locs, &config,
                dim_pack_hash, options_hash, cache_dir,
            );
            match compiled {
                Ok(program) => {
                    stem_compile_cache.insert(cache_tuple, program.clone());
                    program
                }
                Err(err) => {
                    warnings.push(format!("{stem} ({stage:?}): {err}"));
                    continue;
                }
            }
        };
        if from_cache {
            cache_hits += 1;
        }
        let extra_entity_vert_spv = if stage == ShaderProgramId::Shadow {
            transpile::compile_optifine_shadow_entity_vs(
                &stem,
                &pp_vsh,
                &pp_fsh,
                &draw_buffers,
                &config,
                dim_pack_hash,
                options_hash,
                cache_dir,
            )
            .ok()
            .map(|(spv, _)| spv)
        } else {
            None
        };
        let (extra_box_vert_spv, extra_extruded_vert_spv, extra_dropped_block_vert_spv) =
            if matches!(
                stage,
                ShaderProgramId::Shadow | ShaderProgramId::GbuffersEntities
            ) {
                (
                    transpile::compile_optifine_gpu_entity_box_vs(
                        stage,
                        &stem,
                        &pp_vsh,
                        &pp_fsh,
                        &draw_buffers,
                        &config,
                        dim_pack_hash,
                        options_hash,
                        cache_dir,
                    )
                    .ok()
                    .map(|(spv, _)| spv),
                    transpile::compile_optifine_gpu_extruded_item_vs(
                        stage,
                        &stem,
                        &pp_vsh,
                        &pp_fsh,
                        &draw_buffers,
                        &config,
                        dim_pack_hash,
                        options_hash,
                        cache_dir,
                    )
                    .ok()
                    .map(|(spv, _)| spv),
                    transpile::compile_optifine_gpu_dropped_block_vs(
                        stage,
                        &stem,
                        &pp_vsh,
                        &pp_fsh,
                        &draw_buffers,
                        &config,
                        dim_pack_hash,
                        options_hash,
                        cache_dir,
                    )
                    .ok()
                    .map(|(spv, _)| spv),
                )
            } else {
                (None, None, None)
            };
        let extra_shadow_solid_frag_spv = if stage == ShaderProgramId::Shadow
            && config.uses_shadowcolor
        {
            transpile::compile_optifine_shadow_solid_fs(
                &stem,
                &pp_vsh,
                &pp_fsh,
                &draw_buffers,
                &config,
                dim_pack_hash,
                options_hash,
                cache_dir,
            )
            .ok()
            .flatten()
        } else {
            None
        };
        let extra_particle_vert_spv = if stage == ShaderProgramId::GbuffersWeather {
            transpile::compile_optifine_gpu_particle_vs(
                &stem,
                &pp_vsh,
                &pp_fsh,
                &draw_buffers,
                &config,
                dim_pack_hash,
                options_hash,
                cache_dir,
            )
            .ok()
            .map(|(spv, _)| spv)
        } else {
            None
        };
        if let ShaderProgramId::Deferred(i) = stage {
            deferred_passes.push(i);
        } else if let ShaderProgramId::Composite(i) = stage {
            composite_passes.push(i);
        }
        programs.insert(
            stage,
            CompiledProgram {
                id: stage,
                source_stem: stem,
                vert_spv,
                frag_spv,
                extra_entity_vert_spv,
                extra_box_vert_spv,
                extra_extruded_vert_spv,
                extra_dropped_block_vert_spv,
                extra_shadow_solid_frag_spv,
                extra_particle_vert_spv,
                draw_buffers,
                from_disk_cache: from_cache,
            },
        );
    }

    if !programs.contains_key(&ShaderProgramId::Final) {
        // Synthesize a clean passthrough `final` shader if the pack omitted `final.vsh/fsh`
        // (valid in OptiFine — displays `colortex0` directly!).
        let fallback_vsh = "#version 120\nvarying vec2 texcoord;\nvoid main() {\n  gl_Position = ftransform();\n  texcoord = gl_MultiTexCoord0.xy;\n}\n";
        let fallback_fsh = "#version 120\nuniform sampler2D colortex0;\nvarying vec2 texcoord;\nvoid main() {\n  gl_FragColor = texture2D(colortex0, texcoord);\n}\n";
        if let Ok((vs, fs, hit)) = transpile::compile_optifine_program(
            ShaderProgramId::Final,
            "final_passthrough",
            fallback_vsh,
            fallback_fsh,
            &[0],
            &[0],
            &config,
            dim_pack_hash,
            options_hash,
            cache_dir,
        ) {
            programs.insert(
                ShaderProgramId::Final,
                CompiledProgram {
                    id: ShaderProgramId::Final,
                    source_stem: "final_passthrough".to_string(),
                    vert_spv: vs,
                    frag_spv: fs,
                    extra_entity_vert_spv: None,
                    extra_box_vert_spv: None,
                    extra_extruded_vert_spv: None,
                    extra_dropped_block_vert_spv: None,
                    extra_shadow_solid_frag_spv: None,
                    extra_particle_vert_spv: None,
                    draw_buffers: vec![0],
                    from_disk_cache: hit,
                },
            );
        }
    }

    if !programs.contains_key(&ShaderProgramId::GbuffersBasic) {
        // Synthesize a clean untextured `gbuffers_basic` so selection wireframes & debug hitboxes
        // still render cleanly even on minimalist 2-file packs (`gbuffers_terrain` + `final`).
        let basic_vsh = "#version 120\nvarying vec4 vcolor;\nvoid main() {\n  gl_Position = ftransform();\n  vcolor = gl_Color;\n}\n";
        let basic_fsh = "#version 120\nvarying vec4 vcolor;\nvoid main() {\n  /* DRAWBUFFERS:0 */\n  gl_FragData[0] = vcolor;\n}\n";
        let basic_loc = config
            .unified_pass4_dbs
            .iter()
            .position(|&x| x == 0)
            .unwrap_or(0) as u32;
        if let Ok((vs, fs, hit)) = transpile::compile_optifine_program(
            ShaderProgramId::GbuffersBasic,
            "gbuffers_basic_passthrough",
            basic_vsh,
            basic_fsh,
            &[0],
            &[basic_loc],
            &config,
            dim_pack_hash,
            options_hash,
            cache_dir,
        ) {
            if hit {
                cache_hits += 1;
            }
            programs.insert(
                ShaderProgramId::GbuffersBasic,
                CompiledProgram {
                    id: ShaderProgramId::GbuffersBasic,
                    source_stem: "gbuffers_basic_passthrough".to_string(),
                    vert_spv: vs,
                    frag_spv: fs,
                    extra_entity_vert_spv: None,
                    extra_box_vert_spv: None,
                    extra_extruded_vert_spv: None,
                    extra_dropped_block_vert_spv: None,
                    extra_shadow_solid_frag_spv: None,
                    extra_particle_vert_spv: None,
                    draw_buffers: vec![0],
                    from_disk_cache: hit,
                },
            );
        }
    }

    if !programs.contains_key(&ShaderProgramId::GbuffersTerrain) {
        return Err(format!(
            "Shaderpack '{}' failed to compile gbuffers_terrain ({})",
            entry.name,
            warnings.join(" | ")
        ));
    }

    deferred_passes.sort_unstable();
    composite_passes.sort_unstable();

    let custom_noisetex = loader::load_custom_noisetex(&vfs, &props);
    let report = ShaderCompileReport {
        pack_name: entry.name.clone(),
        compiled_programs: programs.len(),
        cache_hits,
        compile_ms: t0.elapsed().as_secs_f32() * 1000.0,
        warnings,
    };

    Ok(CompiledShaderPack {
        entry: entry.clone(),
        dimension,
        config,
        block_id_table,
        entity_id_map,
        options,
        profiles,
        overrides,
        programs,
        deferred_passes,
        composite_passes,
        custom_noisetex,
        stage_custom_textures,
        native_valk: None,
        report,
    })
}

/// Loads tweakable options, profiles, and saved overrides for a pack without compiling SPIR-V
/// (used by the `Shader Options...` UI screen for instant menu opening).
pub fn load_pack_options(
    entry: &ShaderPackEntry,
) -> Result<(Vec<ShaderPackOption>, Vec<ShaderProfile>, HashMap<String, String>), String> {
    if crate::valk_shaders::is_valk_native_pack_name(&entry.name) {
        let overrides = loader::load_override_txt(&entry.path);
        return Ok((
            crate::valk_shaders::build_valk_native_options(&overrides),
            crate::valk_shaders::build_valk_native_profiles(),
            overrides,
        ));
    }
    let vfs = loader::VirtualShaderFs::open(&entry.path)?;
    let props = loader::parse_shaders_properties(&vfs);
    let lang = loader::parse_lang_file(&vfs);
    let overrides = loader::load_override_txt(&entry.path);
    let mut options = preprocess::discover_options(&vfs, &lang);
    let profiles = loader::build_profiles(&props, &lang);
    for opt in &mut options {
        if let Some(val) = overrides.get(&opt.name) {
            opt.current_value = val.clone();
        }
    }
    Ok((options, profiles, overrides))
}

/// Persists user option overrides to `<pack_path>.txt` in exact OptiFine/Iris format.
pub fn save_pack_options(
    entry: &ShaderPackEntry,
    overrides: &HashMap<String, String>,
) -> Result<(), String> {
    loader::save_override_txt(&entry.path, overrides)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaderpack_reference_zip_compiles_all_passes_and_hits_disk_cache() {
        let base = std::env::temp_dir().join(format!(
            "valkyria_sp_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let packs_dir = base.join("shaderpacks");
        let cache_dir = base.join("shader_cache");

        let zip_path = reference_pack::ensure_builtin_reference_shaderpack(&packs_dir)
            .expect("write reference shaderpack zip");
        assert!(zip_path.is_file());

        let discovered = discover_shader_packs(std::slice::from_ref(&packs_dir));
        let entry = discovered
            .iter()
            .find(|e| e.name == reference_pack::REFERENCE_PACK_FILENAME)
            .expect("reference shaderpack discovered")
            .clone();
        assert!(entry.is_zip);

        // 1. Cold compile: all 12+ programs compile to valid Vulkan SPIR-V with zero warnings!
        let compiled = load_and_compile_shader_pack(&entry, 0, Some(&cache_dir))
            .expect("compile reference OptiFine shaderpack");
        assert!(
            compiled.report.warnings.is_empty(),
            "unexpected shader compile warnings: {:?}",
            compiled.report.warnings
        );
        assert!(compiled.programs.contains_key(&ShaderProgramId::Shadow));
        assert!(compiled.programs.contains_key(&ShaderProgramId::GbuffersTerrain));
        assert!(compiled.programs.contains_key(&ShaderProgramId::GbuffersTerrainSolid));
        assert!(compiled.programs.contains_key(&ShaderProgramId::GbuffersWater));
        assert!(compiled.programs.contains_key(&ShaderProgramId::GbuffersEntities));
        assert!(compiled.programs.contains_key(&ShaderProgramId::Deferred(0)));
        assert!(compiled.programs.contains_key(&ShaderProgramId::Composite(0)));
        assert!(compiled.programs.contains_key(&ShaderProgramId::Final));
        // Validate SPIR-V magic number `0x07230203` on every compiled module!
        for prog in compiled.programs.values() {
            assert_eq!(prog.vert_spv.first().copied(), Some(0x0723_0203));
            assert_eq!(prog.frag_spv.first().copied(), Some(0x0723_0203));
        }
        // Validate `block.properties` mapping!
        assert_eq!(compiled.block_id_table[block_class::WATER as usize], 10008);
        assert_eq!(compiled.block_id_table[block_class::LEAVES as usize], 10018);
        assert_eq!(compiled.block_id_table[block_class::TALL_GRASS as usize], 10031);
        assert_eq!(compiled.block_id_table[block_class::TORCH as usize], 10050);
        // Validate options & profiles discovered!
        assert_eq!(compiled.profiles.len(), 4);
        assert!(compiled.options.iter().any(|o| o.name == "SHADOW_RES"));
        assert!(compiled.options.iter().any(|o| o.name == "WAVING_PLANTS"));
        assert_eq!(compiled.config.shadow_map_resolution, 1024);
        assert!((compiled.config.shadow_distance - 96.0).abs() < 0.01);

        // 2. Warm compile: 100% disk SPIR-V cache hits!
        let warm = load_and_compile_shader_pack(&entry, 0, Some(&cache_dir))
            .expect("warm reload from disk SPIR-V cache");
        assert_eq!(warm.report.cache_hits, warm.report.compiled_programs);
        assert!(
            warm.report.compile_ms < 250.0,
            "warm SPIR-V cache reload should be fast, took {} ms",
            warm.report.compile_ms
        );

        // 3. Apply `HIGH` profile override (`SHADOW_RES=2048`), save `<pack>.txt`, verify recompile!
        let mut overrides = HashMap::new();
        overrides.insert("SHADOW_RES".to_string(), "2048".to_string());
        overrides.insert("BLOOM_ENABLED".to_string(), "false".to_string());
        let unsaved = compile_shader_pack_with_overrides(&entry, 0, Some(&cache_dir), overrides.clone())
            .expect("compile proposed options in memory");
        assert_eq!(unsaved.config.shadow_map_resolution, 2048);
        assert!(loader::load_override_txt(&entry.path).is_empty());
        save_pack_options(&entry, &overrides).expect("save pack options");
        let recompiled = load_and_compile_shader_pack(&entry, 0, Some(&cache_dir))
            .expect("recompile with HIGH overrides");
        assert_eq!(recompiled.config.shadow_map_resolution, 2048);
        assert!((recompiled.config.shadow_distance - 112.0).abs() < 0.01);
        assert_eq!(recompiled.report.warnings.len(), 0);

        // 4. Dimension-aware Nether (`world-1`) & End (`world1`) compile cleanly with 0 warnings!
        let nether = load_and_compile_shader_pack(&entry, -1, Some(&cache_dir))
            .expect("compile reference shaderpack for Nether");
        assert_eq!(nether.dimension, -1);
        assert!(nether.report.warnings.is_empty(), "Nether warnings: {:?}", nether.report.warnings);
        let the_end = load_and_compile_shader_pack(&entry, 1, Some(&cache_dir))
            .expect("compile reference shaderpack for End");
        assert_eq!(the_end.dimension, 1);
        assert!(the_end.report.warnings.is_empty(), "End warnings: {:?}", the_end.report.warnings);

        // Optional release pre-seed: writes `.local/shaderpacks/ValkyriaOptiFine_Vibrant.zip` and
        // pre-warms `.local/shader_cache/` for Overworld (0), Nether (-1), and End (1).
        if std::env::var_os("VALKYRIA_SEED_LOCAL_SHADERPACK").is_some()
            && let Some(ws_root) = Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(|p| p.parent())
        {
            let local_packs = ws_root.join(".local").join("shaderpacks");
            let local_cache = ws_root.join(".local").join("shader_cache");
            let local_zip = reference_pack::ensure_builtin_reference_shaderpack(&local_packs)
                .expect("pre-seed .local/shaderpacks/ValkyriaOptiFine_Vibrant.zip");
            let local_entry = ShaderPackEntry {
                name: reference_pack::REFERENCE_PACK_FILENAME.to_string(),
                path: local_zip,
                is_zip: true,
            };
            for dim in [0i8, -1, 1] {
                let c = load_and_compile_shader_pack(&local_entry, dim, Some(&local_cache))
                    .expect("pre-warm local shader SPIR-V cache");
                assert!(c.report.warnings.is_empty());
            }
            let warm_ow = load_and_compile_shader_pack(&local_entry, 0, Some(&local_cache))
                .expect("verify warm local shader cache hit");
            assert_eq!(warm_ow.report.cache_hits, warm_ow.report.compiled_programs);
            eprintln!(
                "PRE_SEEDED_LOCAL_SHADERPACK: zip={} warm_ow_hits={}/{} ({:.2} ms)",
                local_entry.path.display(),
                warm_ow.report.cache_hits,
                warm_ow.report.compiled_programs,
                warm_ow.report.compile_ms
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn shaderpack_transpiler_supports_legacy_glsl120_and_modern_glsl330_iris() {
        let cfg = BufferConfig::default();

        // Real-world legacy GLSL 120 shader (gl_TexCoord, gl_FrontColor, gl_FogFragCoord, gl_Fog, texture2D(texture, ...))
        let v120 = r#"#version 120
void main() {
    vec4 vp = gl_ModelViewMatrix * gl_Vertex;
    gl_FogFragCoord = length(vp.xyz);
    gl_Position = gl_ProjectionMatrix * vp;
    gl_TexCoord[0] = gl_MultiTexCoord0;
    gl_TexCoord[1] = gl_TextureMatrix[1] * gl_MultiTexCoord1;
    gl_FrontColor = gl_Color;
}
"#;
        let f120 = r#"#version 120
uniform sampler2D texture;
uniform sampler2D lightmap;
void main() {
    vec4 col = texture2D(texture, gl_TexCoord[0].st) * gl_Color;
    col.rgb *= texture2D(lightmap, gl_TexCoord[1].st).rgb;
    float fog = clamp((gl_FogFragCoord - gl_Fog.start) * gl_Fog.scale, 0.0, 1.0);
    col.rgb = mix(col.rgb, gl_Fog.color.rgb, fog);
    /* DRAWBUFFERS:0 */
    gl_FragData[0] = col;
}
"#;
        let (vs120, fs120, _) = transpile::compile_optifine_program(
            ShaderProgramId::GbuffersTerrain,
            "legacy120",
            v120,
            f120,
            &[0],
            &[0],
            &cfg,
            1,
            0,
            None,
        )
        .expect("GLSL 120 legacy OptiFine syntax should compile to SPIR-V");
        assert_eq!(vs120[0], 0x0723_0203);
        assert_eq!(fs120[0], 0x0723_0203);

        // Real-world modern GLSL 330 Iris shader (`in`/`out`, `RENDERTARGETS:0,1`, `texture(gtexture, ...)`,
        // `modelViewProjectionMatrix`, `dryness`, `thunderStrength`, `fogShape`, `gl_ModelViewMatrixInverseTranspose`)
        let v330 = r#"#version 330 compatibility
uniform mat4 modelViewProjectionMatrix;
out vec2 uv;
out vec4 col;
void main() {
    gl_Position = modelViewProjectionMatrix * gl_Vertex;
    uv = gl_MultiTexCoord0.xy;
    col = gl_Color + vec4(0.0 * gl_ModelViewMatrixInverseTranspose[0].x);
}
"#;
        let f330 = r#"#version 330 compatibility
uniform sampler2D gtexture;
uniform float dryness;
uniform float thunderStrength;
uniform int fogShape;
in vec2 uv;
in vec4 col;
layout(location = 0) out vec4 outColor;
layout(location = 1) out vec4 outNormal;
void main() {
    /* RENDERTARGETS:0,1 */
    float env = dryness * (1.0 - thunderStrength * 0.2) + float(fogShape) * 0.0;
    outColor = texture(gtexture, uv) * col * clamp(env, 0.5, 1.0);
    outNormal = vec4(0.5, 0.5, 1.0, 1.0);
}
"#;
        let (vs330, fs330, _) = transpile::compile_optifine_program(
            ShaderProgramId::GbuffersTerrain,
            "modern330",
            v330,
            f330,
            &[0, 1],
            &[0, 1],
            &cfg,
            2,
            0,
            None,
        )
        .expect("GLSL 330 Iris syntax should compile to SPIR-V");
        assert_eq!(vs330[0], 0x0723_0203);
        assert_eq!(fs330[0], 0x0723_0203);

        // Legacy 1.8.9 numeric `block.properties` (`8 9`, `18:0 161`, `31:1 175`) must map accurately!
        let num_dir = std::env::temp_dir().join(format!("valkyria_num_bp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&num_dir);
        std::fs::create_dir_all(num_dir.join("shaders")).unwrap();
        std::fs::write(
            num_dir.join("shaders/block.properties"),
            "block.20008=8 9\nblock.20018=18:0 161\nblock.20031=31:1 175\n",
        )
        .unwrap();
        let vfs = loader::VirtualShaderFs::open(&num_dir).unwrap();
        let bp_tbl = loader::parse_block_properties(&vfs);
        assert_eq!(bp_tbl[block_class::WATER as usize], 20008);
        assert_eq!(bp_tbl[block_class::LEAVES as usize], 20018);
        assert_eq!(bp_tbl[block_class::TALL_GRASS as usize], 20031);
        assert_eq!(bp_tbl[block_class::DOUBLE_PLANT as usize], 20031);
        let _ = std::fs::remove_dir_all(&num_dir);

        // Malformed GLSL must return Err cleanly (never panic!)
        let bad = transpile::compile_optifine_program(
            ShaderProgramId::Final,
            "broken",
            "void main() { syntax error $$$ }",
            "void main() { gl_FragColor = vec4(1.0); }",
            &[0],
            &[0],
            &cfg,
            3,
            0,
            None,
        );
        assert!(bad.is_err());

        // Iris 1.6+ `shaders.properties` directives (`colortexN.format/clear/clearColor`,
        // `scale.colortexN`, `shadowMapResolution`, `shadowDistance`, `gl_VertexID`,
        // `textureGrad` on `sampler2DShadow`, `texelFetch`, `textureSize`)!
        let iris_dir = std::env::temp_dir().join(format!("valkyria_iris_props_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&iris_dir);
        std::fs::create_dir_all(iris_dir.join("shaders")).unwrap();
        std::fs::write(
            iris_dir.join("shaders/shaders.properties"),
            "colortex0.format=RGBA16F\n\
             colortex4.format=R11F_G11F_B10F\n\
             colortex4.clear=false\n\
             colortex4.clearColor=0.1 0.2 0.3 1.0\n\
             scale.colortex3=0.5 0.5\n\
             shadowMapResolution=2048\n\
             shadowDistance=144.0\n\
             ambientOcclusionLevel=0.75\n\
             shadowHardwareFiltering1=true\n",
        )
        .unwrap();
        std::fs::write(
            iris_dir.join("shaders/gbuffers_terrain.vsh"),
            "#version 330 core\n\
             in vec3 vaPosition;\n\
             in vec2 vaUV0;\n\
             out vec2 uv;\n\
             void main() {\n\
                 float id_bias = float(gl_VertexID & 1) * 0.0;\n\
                 gl_Position = modelViewProjectionMatrix * vec4(vaPosition + vec3(id_bias), 1.0);\n\
                 uv = vaUV0;\n\
             }\n",
        )
        .unwrap();
        std::fs::write(
            iris_dir.join("shaders/gbuffers_terrain.fsh"),
            "#version 330 core\n\
             uniform sampler2D gtexture;\n\
             in vec2 uv;\n\
             /* RENDERTARGETS:0 */\n\
             out vec4 fragCol;\n\
             void main() {\n\
                 ivec2 sz = textureSize(gtexture, 0);\n\
                 fragCol = texture(gtexture, uv) + vec4(float(sz.x) * 0.0);\n\
             }\n",
        )
        .unwrap();
        std::fs::write(
            iris_dir.join("shaders/final.vsh"),
            "#version 330 core\n\
             out vec2 uv;\n\
             void main() {\n\
                 vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);\n\
                 uv = p;\n\
                 gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n\
             }\n",
        )
        .unwrap();
        std::fs::write(
            iris_dir.join("shaders/final.fsh"),
            "#version 330 core\n\
             uniform sampler2D colortex0;\n\
             uniform sampler2DShadow shadowtex0;\n\
             in vec2 uv;\n\
             out vec4 outCol;\n\
             struct PostRes { vec3 rgb; float lum; };\n\
             vec3 sampleWithParam(sampler2D tex, vec2 p) {\n\
                 return texture(tex, p).rgb;\n\
             }\n\
             PostRes evalPost(vec3 c, float near, float far, float shadow) {\n\
                 PostRes r;\n\
                 r.rgb = c * mix(0.5, 1.0, shadow) * clamp((far - near) * 0.01, 0.5, 1.0);\n\
                 r.lum = dot(r.rgb, vec3(0.299, 0.587, 0.114));\n\
                 return r;\n\
             }\n\
             void main() {\n\
                 vec4 base = texelFetch(colortex0, ivec2(gl_FragCoord.xy), 0);\n\
                 vec3 extra = sampleWithParam(colortex0, uv);\n\
                 float sh = textureGrad(shadowtex0, vec3(uv, 0.5), dFdx(uv), dFdy(uv));\n\
                 PostRes p = evalPost(mix(base.rgb, extra, 0.5), near, far, sh);\n\
                 outCol = vec4(p.rgb, 1.0);\n\
             }\n",
        )
        .unwrap();
        let entry = ShaderPackEntry {
            name: "IrisPropsTest".to_string(),
            path: iris_dir.clone(),
            is_zip: false,
        };
        let compiled = load_and_compile_shader_pack(&entry, 0, None)
            .expect("Iris shaders.properties + gl_VertexID + textureGrad + texelFetch pack should compile");
        assert!(
            compiled.report.warnings.is_empty(),
            "unexpected Iris warnings: {:?}",
            compiled.report.warnings
        );
        assert_eq!(compiled.config.colortex_formats[0], ColortexFormat::Rgba16F);
        assert_eq!(compiled.config.colortex_formats[4], ColortexFormat::R11G11B10F);
        assert!(!compiled.config.colortex_clear[4]);
        assert!((compiled.config.colortex_clear_color[4][1] - 0.2).abs() < 1e-5);
        assert!((compiled.config.colortex_scale[3].0 - 0.5).abs() < 1e-5);
        assert_eq!(compiled.config.shadow_map_resolution, 2048);
        assert!((compiled.config.shadow_distance - 144.0).abs() < 1e-3);
        assert!((compiled.config.ambient_occlusion_level - 0.75).abs() < 1e-5);
        assert!(compiled.config.shadow_hw_filtering);
        let _ = std::fs::remove_dir_all(&iris_dir);

        // GLSL 330/450 `in`/`out` Interface Blocks + mixed built-in/custom comma uniforms!
        let v_blk = r#"#version 330 core
in vec3 vaPosition;
in vec2 vaUV0;
in vec4 vaColor;
uniform float viewWidth, myCustomBoost;
out VertOut {
    vec2 uv;
    vec4 color;
} vout;
void main() {
    gl_Position = modelViewProjectionMatrix * vec4(vaPosition, 1.0);
    vout.uv = vaUV0;
    vout.color = vaColor * (1.0 + myCustomBoost + viewWidth * 0.0);
}
"#;
        let f_blk = r#"#version 330 core
uniform sampler2D gtexture;
uniform float near, customExposure;
in VertOut {
    vec2 uv;
    vec4 color;
} vin;
out vec4 fragColor;
void main() {
    fragColor = texture(gtexture, vin.uv) * vin.color * (1.0 + customExposure + near * 0.0);
}
"#;
        let (vb_spv, fb_spv, _) = transpile::compile_optifine_program(
            ShaderProgramId::GbuffersTerrain,
            "iface_block_test",
            v_blk,
            f_blk,
            &[0],
            &[0],
            &cfg,
            4,
            0,
            None,
        )
        .expect("GLSL 330/450 interface blocks + mixed built-in/custom comma uniforms must compile");
        assert_eq!(vb_spv[0], 0x0723_0203);
        assert_eq!(fb_spv[0], 0x0723_0203);
    }

    #[test]
    fn external_complementary_reimagined_if_present() {
        let zip_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join(".local")
            .join("shaderpacks")
            .join("ComplementaryReimagined_r5.10.1.zip");
        if !zip_path.is_file() {
            return;
        }
        let entry = ShaderPackEntry {
            name: "ComplementaryReimagined_r5.10.1.zip".to_string(),
            path: zip_path,
            is_zip: true,
        };
        for (dim, label) in [(0i8, "Overworld"), (-1i8, "Nether"), (1i8, "End")] {
            let compiled = load_and_compile_shader_pack(&entry, dim, None)
                .unwrap_or_else(|e| panic!("ComplementaryReimagined {label} should compile: {e}"));
            eprintln!(
                "ComplementaryReimagined {label}: {} programs in {:.1}ms, custom_tex={}, unified_opaque={:?}, unified_p4={:?}, ct1_scale={:?}, comp4_scale={:?}, warnings={:?}",
                compiled.report.compiled_programs,
                compiled.report.compile_ms,
                compiled.stage_custom_textures.len(),
                compiled.config.unified_opaque_dbs,
                compiled.config.unified_pass4_dbs,
                compiled.config.colortex_scale[1],
                compiled.config.program_scale.get(&ShaderProgramId::Composite(4)),
                compiled.report.warnings
            );
            assert!(
                compiled.programs.contains_key(&ShaderProgramId::GbuffersTerrain),
                "gbuffers_terrain must be compiled ({label})"
            );
            assert!(
                compiled.programs.contains_key(&ShaderProgramId::Final),
                "final must be compiled ({label})"
            );
            assert!(
                compiled.stage_custom_textures.len() >= 2,
                "cloud-water.png custom stage textures must be decoded ({label})"
            );
            assert_eq!(compiled.config.colortex_formats[1], ColortexFormat::Rgba8Snorm);
            assert_eq!(compiled.config.colortex_formats[4], ColortexFormat::Rgba8Snorm);
            assert!((compiled.config.colortex_scale[1].0 - 0.5).abs() < 1e-4);
            assert!((compiled.config.colortex_scale[7].0 - 0.5).abs() < 1e-4);
            assert_eq!(
                compiled.config.program_scale.get(&ShaderProgramId::Composite(4)),
                Some(&(0.4, 0.4))
            );
            assert!(!compiled.config.unified_opaque_dbs.is_empty());
            assert!(!compiled.config.unified_pass4_dbs.is_empty());
            assert!(compiled.config.colortex_mipmap[0]);
            assert!(compiled.config.colortex_mipmap[5]);
            assert!(
                compiled.report.warnings.is_empty(),
                "ComplementaryReimagined {label} must have 0 stage compile warnings! got {} warnings: {:?}",
                compiled.report.warnings.len(),
                compiled.report.warnings
            );
        }
    }
}
