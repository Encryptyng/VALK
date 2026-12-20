//! Public and crate-internal renderer types, batch descriptors, constants, and `LiveController`.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use valkyria_assets::{
    BlockAtlas, RgbaTexture, TextureMcmeta, VanillaGuiTextures, VanillaMobTextures,
    VanillaScreenTextures,
    extra_entity_textures::ExtraEntityAssetBundle,
    extra_textures::{
        BiomeColormaps, EnvironmentTextures, ExtendedMobTextures, MiscHudTextures,
        MobVariantTextures, UnicodeFontAssets,
    },
};
use valkyria_core::BlockPos;
use valkyria_mesher::BakedBlockCache;
use valkyria_models::{
    EntityVertex, GpuDroppedBlockInstance, GpuDroppedBlockUvSet, GpuEntityBoxInstance,
    GpuExtrudedItemInstance, GpuExtrudedSpriteMeshData, MobTextureKey,
    held_item_3d::HeldItemTextureKind,
};
use valkyria_particles::{GpuParticleInstance, ParticleVertex, SkyColors};
use valkyria_ui::{ScreenDrawBatches, ScreenTexture, VanillaHudState};
use valkyria_world::ClientWorld;
use winit::keyboard::KeyCode;

use crate::camera::LineVertex;
use crate::glint_and_fb_capture::LightmapParams;
use crate::perf_capture::LiveCpuPerfSample;
use crate::shaderpack;

/// Fixed `Texture2DArray` layer indices & skin-key tagging bitflags for the single-draw
/// GPU-instanced `ModelBox` entity renderer (`entity_box.wgsl`).
pub mod entity_box_layers {
    pub const STEVE: u32 = 0;
    pub const ALEX: u32 = 1;
    pub const CUSTOM_SELF_SKIN: u32 = 2;
    pub const ARMOR_STAND: u32 = 3;
    pub const ARMOR_LEATHER_1: u32 = 4;
    pub const ARMOR_LEATHER_2: u32 = 5;
    pub const ARMOR_LEATHER_1_OVERLAY: u32 = 6;
    pub const ARMOR_LEATHER_2_OVERLAY: u32 = 7;
    pub const ARMOR_CHAIN_1: u32 = 8;
    pub const ARMOR_CHAIN_2: u32 = 9;
    pub const ARMOR_IRON_1: u32 = 10;
    pub const ARMOR_IRON_2: u32 = 11;
    pub const ARMOR_GOLD_1: u32 = 12;
    pub const ARMOR_GOLD_2: u32 = 13;
    pub const ARMOR_DIAMOND_1: u32 = 14;
    pub const ARMOR_DIAMOND_2: u32 = 15;
    // Static 64×64 / 64×32 mob, skull, and single-chest layers (`16..42`):
    pub const ZOMBIE: u32 = 16;
    pub const PIG_ZOMBIE: u32 = 17;
    pub const SKELETON: u32 = 18;
    pub const WITHER_SKELETON: u32 = 19;
    pub const CREEPER: u32 = 20;
    pub const SPIDER: u32 = 21;
    pub const CAVE_SPIDER: u32 = 22;
    pub const PIG: u32 = 23;
    pub const COW: u32 = 24;
    pub const MOOSHROOM: u32 = 25;
    pub const SHEEP: u32 = 26;
    pub const SHEEP_FUR: u32 = 27;
    pub const CHICKEN: u32 = 28;
    pub const VILLAGER: u32 = 29;
    pub const VILLAGER_FARMER: u32 = 30;
    pub const VILLAGER_LIBRARIAN: u32 = 31;
    pub const VILLAGER_PRIEST: u32 = 32;
    pub const VILLAGER_SMITH: u32 = 33;
    pub const VILLAGER_BUTCHER: u32 = 34;
    pub const SLIME: u32 = 35;
    pub const CHEST_NORMAL: u32 = 36;
    pub const CHEST_TRAPPED: u32 = 37;
    pub const CHEST_ENDER: u32 = 38;
    pub const CHEST_XMAS: u32 = 39;
    pub const SIGN: u32 = 40;
    /// First dynamic LRU layer reserved for remote player `64×64` custom skins (`48..max_layers`).
    pub const DYNAMIC_SKIN_BASE: u32 = 48;
    /// High bit (bit 11 of 12-bit `tex_layer`) indicating that the lower 10 bits index
    /// `FrameExtras::gpu_entity_skin_keys` (`0..1024`) for O(1) resolution to a live array layer.
    pub const SKIN_KEY_FLAG: u32 = 0x800;
    /// Combined with [`SKIN_KEY_FLAG`]: falls back to [`ALEX`] instead of [`STEVE`] when missing.
    pub const SKIN_FALLBACK_ALEX_FLAG: u32 = 0x400;
    /// Mask extracting the `gpu_entity_skin_keys` table index (`0..1024`) from a tagged `tex_layer`.
    pub const SKIN_INDEX_MASK: u32 = 0x3FF;

    /// Encodes a remote player skin key table lookup into the 12-bit `tex_layer` field.
    /// Falls back cleanly to [`ALEX`] / [`STEVE`] if `key_table_idx >= 1024`.
    #[inline]
    #[must_use]
    pub const fn encode_remote_skin(key_table_idx: u32, fallback_alex: bool) -> u32 {
        if key_table_idx >= 1024 {
            return if fallback_alex { ALEX } else { STEVE };
        }
        SKIN_KEY_FLAG
            | if fallback_alex {
                SKIN_FALLBACK_ALEX_FLAG
            } else {
                0
            }
            | (key_table_idx & SKIN_INDEX_MASK)
    }
}

/// Maximum number of nearest translucent chunks re-sorted per camera movement (> 1.0 block).
pub(crate) const MAX_RESORT_TRANSLUCENT_CHUNKS: usize = 15;

/// Squared camera movement threshold (`1.0^2 = 1.0` block) before re-sorting translucent quads.
pub(crate) const TRANSLUCENT_RESORT_DIST_SQ: f32 = 1.0;

/// Sleep duration in milliseconds on static menus (`screen_open && no loaded chunks`) so the GPU
/// isn't pegged at 100% power draw on Title / Options / Multiplayer menus.
pub(crate) const STATIC_MENU_THROTTLE_MS: u64 = 4;

/// Maximum number of dirty chunks dispatched to the multi-threaded mesher pool per frame.
/// With O(1) revision-cached `Arc<ChunkColumn>` snapshots, dispatching 64 chunks takes < 0.2ms
/// on the main thread and keeps all worker cores saturated during 32-chunk streaming bursts.
pub(crate) const MAX_DIRTY_CHUNKS_PER_FRAME: usize = 64;

/// Maximum per-frame GPU chunk upload time budget (`<= 3.5ms`) when draining meshes completed
/// on the multi-threaded [`ChunkMeshWorker`] pool.
pub(crate) const CHUNK_UPLOAD_BUDGET: Duration = Duration::from_micros(3_500);

/// Backpressure cap on concurrent chunks queued/meshing across the multi-threaded worker pool so
/// `S26MapChunkBulk` bursts keep all CPU cores saturated without unbounded snapshot memory.
pub(crate) const MAX_IN_FLIGHT_MESH_JOBS: usize = 192;

/// Classic 1.8.9 selection box expansion (`0.002` blocks) and line color (`rgba(0, 0, 0, 0.4)`).
pub(crate) const SELECTION_BOX_EXPAND: f32 = 0.002;
pub(crate) const SELECTION_BOX_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.4];

/// Default midday sky and horizon fog colors used when [`FrameExtras::sky`] is `None`.
/// Note: `.w` stores `GL_EXP` fog density (`0.0` = linear fog).
pub(crate) const DEFAULT_SKY_RGB: [f32; 3] = [0.45, 0.68, 0.96];
pub(crate) const DEFAULT_FOG_COLOR: [f32; 4] = [0.53, 0.72, 0.96, 0.0];

/// Texture sheet selector for extra 3D world entities (armor layers, 3D dropped items,
/// 26 paintings, beacon beam, enchanting table book, ender chest, TNT, armor stand, arrow,
/// experience orb, end crystal, dynamic filled map, 3D sign text font, dynamic banner,
/// custom player skin/cape, mob overlay/variant textures, and TileEntity textures).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtraEntityTexture {
    BlockAtlas,
    ItemAtlas,
    Paintings,
    ArmorLeather1,
    ArmorLeather2,
    ArmorLeather1Overlay,
    ArmorLeather2Overlay,
    ArmorChain1,
    ArmorChain2,
    ArmorIron1,
    ArmorIron2,
    ArmorDiamond1,
    ArmorDiamond2,
    ArmorGold1,
    ArmorGold2,
    EnchantingBook,
    BeaconBeam,
    ChestEnder,
    Tnt,
    ArmorStand,
    Arrow,
    ExperienceOrb,
    EndCrystal,
    FilledMap,
    SignFont,
    DynamicBanner,
    CustomPlayerSkin,
    // Mob overlay layers & variants
    PigSaddle,
    SpiderEyes,
    EndermanEyes,
    EnderDragonEyes,
    WitherArmor,
    ZombieVillager,
    SheepFur,
    CreeperArmor,
    WolfCollar,
    PigZombie,
    CaveSpider,
    Mooshroom,
    MagmaCube,
    Endermite,
    Alex,
    // TileEntities, objects & separate player cape slot
    DoubleChest,
    TrappedChest,
    TrappedDoubleChest,
    EndPortal,
    /// `assets/minecraft/textures/environment/end_sky.png` (opaque End Portal layer 0 void backdrop).
    EndPortalSky,
    LeadKnot,
    MapBackground,
    MapIcons,
    CustomCape,
    /// `assets/minecraft/textures/particle/particles.png` (`RenderFish` bobber sprite).
    Particles,
    /// `assets/minecraft/textures/entity/wither/wither_invulnerable.png` (blue charged Wither skull).
    WitherInvulnerable,
    // Additional vanilla 1.8.9 mob variants, beams, and boss overlays
    WitherSkeleton,
    VillagerFarmer,
    VillagerLibrarian,
    VillagerPriest,
    VillagerSmith,
    VillagerButcher,
    CatBlack,
    CatRed,
    CatSiamese,
    RabbitWhite,
    RabbitBlack,
    RabbitGold,
    RabbitSalt,
    RabbitWhiteSplotched,
    RabbitToast,
    RabbitCaerbannog,
    WolfTame,
    WolfAngry,
    GhastShooting,
    GuardianElder,
    GuardianBeam,
    EndercrystalBeam,
    DragonExploding,
    // Vanilla 1.8.9 mob/player skull head textures (`TileEntitySkullRenderer.java`) for paper doll & worn heads
    SkullSkeleton,
    SkullWitherSkeleton,
    SkullZombie,
    SkullPlayer,
    SkullCreeper,
    // Vanilla 1.8.9 Horse, Donkey, Mule, Zombie/Skeleton Horse coats, markings overlays, and armor (`RenderHorse.java`)
    HorseWhite,
    HorseCreamy,
    HorseChestnut,
    HorseBrown,
    HorseBlack,
    HorseGray,
    HorseDarkBrown,
    HorseDonkey,
    HorseMule,
    HorseZombie,
    HorseSkeleton,
    HorseMarkingsWhite,
    HorseMarkingsWhitefield,
    HorseMarkingsWhitedots,
    HorseMarkingsBlackdots,
    HorseArmorIron,
    HorseArmorGold,
    HorseArmorDiamond,
    ChestNormal,
    ChestChristmas,
    ChestChristmasDouble,
}

impl ExtraEntityTexture {
    /// All 102 [`ExtraEntityTexture`] variants in canonical order.
    pub const ALL: [ExtraEntityTexture; 102] = [
        Self::BlockAtlas,
        Self::ItemAtlas,
        Self::Paintings,
        Self::ArmorLeather1,
        Self::ArmorLeather2,
        Self::ArmorLeather1Overlay,
        Self::ArmorLeather2Overlay,
        Self::ArmorChain1,
        Self::ArmorChain2,
        Self::ArmorIron1,
        Self::ArmorIron2,
        Self::ArmorDiamond1,
        Self::ArmorDiamond2,
        Self::ArmorGold1,
        Self::ArmorGold2,
        Self::EnchantingBook,
        Self::BeaconBeam,
        Self::ChestEnder,
        Self::Tnt,
        Self::ArmorStand,
        Self::Arrow,
        Self::ExperienceOrb,
        Self::EndCrystal,
        Self::FilledMap,
        Self::SignFont,
        Self::DynamicBanner,
        Self::CustomPlayerSkin,
        Self::PigSaddle,
        Self::SpiderEyes,
        Self::EndermanEyes,
        Self::EnderDragonEyes,
        Self::WitherArmor,
        Self::ZombieVillager,
        Self::SheepFur,
        Self::CreeperArmor,
        Self::WolfCollar,
        Self::PigZombie,
        Self::CaveSpider,
        Self::Mooshroom,
        Self::MagmaCube,
        Self::Endermite,
        Self::Alex,
        Self::DoubleChest,
        Self::TrappedChest,
        Self::TrappedDoubleChest,
        Self::EndPortal,
        Self::EndPortalSky,
        Self::LeadKnot,
        Self::MapBackground,
        Self::MapIcons,
        Self::CustomCape,
        Self::Particles,
        Self::WitherInvulnerable,
        Self::WitherSkeleton,
        Self::VillagerFarmer,
        Self::VillagerLibrarian,
        Self::VillagerPriest,
        Self::VillagerSmith,
        Self::VillagerButcher,
        Self::CatBlack,
        Self::CatRed,
        Self::CatSiamese,
        Self::RabbitWhite,
        Self::RabbitBlack,
        Self::RabbitGold,
        Self::RabbitSalt,
        Self::RabbitWhiteSplotched,
        Self::RabbitToast,
        Self::RabbitCaerbannog,
        Self::WolfTame,
        Self::WolfAngry,
        Self::GhastShooting,
        Self::GuardianElder,
        Self::GuardianBeam,
        Self::EndercrystalBeam,
        Self::DragonExploding,
        Self::SkullSkeleton,
        Self::SkullWitherSkeleton,
        Self::SkullZombie,
        Self::SkullPlayer,
        Self::SkullCreeper,
        Self::HorseWhite,
        Self::HorseCreamy,
        Self::HorseChestnut,
        Self::HorseBrown,
        Self::HorseBlack,
        Self::HorseGray,
        Self::HorseDarkBrown,
        Self::HorseDonkey,
        Self::HorseMule,
        Self::HorseZombie,
        Self::HorseSkeleton,
        Self::HorseMarkingsWhite,
        Self::HorseMarkingsWhitefield,
        Self::HorseMarkingsWhitedots,
        Self::HorseMarkingsBlackdots,
        Self::HorseArmorIron,
        Self::HorseArmorGold,
        Self::HorseArmorDiamond,
        Self::ChestNormal,
        Self::ChestChristmas,
        Self::ChestChristmasDouble,
    ];

    /// Returns `true` for scrolling/tiling entity textures requiring `AddressMode::Repeat`.
    #[inline]
    pub const fn uses_repeat_sampler(self) -> bool {
        matches!(
            self,
            Self::BeaconBeam
                | Self::WitherArmor
                | Self::CreeperArmor
                | Self::EndPortal
                | Self::EndPortalSky
                | Self::GuardianBeam
                | Self::EndercrystalBeam
        )
    }

    /// Returns `true` for translucent/additive overlay entity textures rendered with
    /// `depth_write_enabled: false` after opaque entities & terrain.
    #[inline]
    pub const fn is_translucent_layer(self) -> bool {
        matches!(
            self,
            Self::BeaconBeam
                | Self::WitherArmor
                | Self::CreeperArmor
                | Self::EndPortal
                | Self::SpiderEyes
                | Self::EndermanEyes
                | Self::EnderDragonEyes
                | Self::ExperienceOrb
                | Self::GuardianBeam
                | Self::EndercrystalBeam
                | Self::HorseMarkingsWhite
                | Self::HorseMarkingsWhitefield
                | Self::HorseMarkingsWhitedots
                | Self::HorseMarkingsBlackdots
        )
    }

    /// Returns `true` for additive (`GL_ONE, GL_ONE`) fullbright overlay layers matching vanilla 1.8.9
    /// (`TileEntityEndPortalRenderer`, `LayerEnderDragonEyes`, `LayerSpiderEyes`, `LayerEndermanEyes`,
    /// `LayerCreeperCharge`, `LayerWitherAura`).
    #[inline]
    pub const fn is_additive_layer(self) -> bool {
        matches!(
            self,
            Self::EndPortal
                | Self::EnderDragonEyes
                | Self::SpiderEyes
                | Self::EndermanEyes
                | Self::CreeperArmor
                | Self::WitherArmor
        )
    }

    /// Exact vanilla Minecraft 1.8.9 archive texture path for each [`ExtraEntityTexture`] variant.
    pub const fn vanilla_asset_path(self) -> &'static str {
        match self {
            Self::BlockAtlas => "assets/minecraft/textures/blocks/",
            Self::ItemAtlas => "assets/minecraft/textures/items/",
            Self::Paintings => {
                "assets/minecraft/textures/painting/paintings_kristoffer_zetterstrand.png"
            }
            Self::ArmorLeather1 => "assets/minecraft/textures/models/armor/leather_layer_1.png",
            Self::ArmorLeather2 => "assets/minecraft/textures/models/armor/leather_layer_2.png",
            Self::ArmorLeather1Overlay => {
                "assets/minecraft/textures/models/armor/leather_layer_1_overlay.png"
            }
            Self::ArmorLeather2Overlay => {
                "assets/minecraft/textures/models/armor/leather_layer_2_overlay.png"
            }
            Self::ArmorChain1 => "assets/minecraft/textures/models/armor/chainmail_layer_1.png",
            Self::ArmorChain2 => "assets/minecraft/textures/models/armor/chainmail_layer_2.png",
            Self::ArmorIron1 => "assets/minecraft/textures/models/armor/iron_layer_1.png",
            Self::ArmorIron2 => "assets/minecraft/textures/models/armor/iron_layer_2.png",
            Self::ArmorDiamond1 => "assets/minecraft/textures/models/armor/diamond_layer_1.png",
            Self::ArmorDiamond2 => "assets/minecraft/textures/models/armor/diamond_layer_2.png",
            Self::ArmorGold1 => "assets/minecraft/textures/models/armor/gold_layer_1.png",
            Self::ArmorGold2 => "assets/minecraft/textures/models/armor/gold_layer_2.png",
            Self::EnchantingBook => "assets/minecraft/textures/entity/enchanting_table_book.png",
            Self::BeaconBeam => "assets/minecraft/textures/entity/beacon_beam.png",
            Self::ChestEnder => "assets/minecraft/textures/entity/chest/ender.png",
            Self::Tnt => "assets/minecraft/textures/blocks/tnt_side.png",
            Self::ArmorStand => "assets/minecraft/textures/entity/armorstand/wood.png",
            Self::Arrow => "assets/minecraft/textures/entity/arrow.png",
            Self::ExperienceOrb => "assets/minecraft/textures/entity/experience_orb.png",
            Self::EndCrystal => "assets/minecraft/textures/entity/endercrystal/endercrystal.png",
            Self::FilledMap => "assets/minecraft/textures/map/map_background.png",
            Self::SignFont => "assets/minecraft/textures/font/ascii.png",
            Self::DynamicBanner => "assets/minecraft/textures/entity/banner_base.png",
            Self::CustomPlayerSkin => "dynamic://player_skin_64x64",
            Self::PigSaddle => "assets/minecraft/textures/entity/pig/pig_saddle.png",
            Self::SpiderEyes => "assets/minecraft/textures/entity/spider_eyes.png",
            Self::EndermanEyes => "assets/minecraft/textures/entity/enderman/enderman_eyes.png",
            Self::EnderDragonEyes => "assets/minecraft/textures/entity/enderdragon/dragon_eyes.png",
            Self::WitherArmor => "assets/minecraft/textures/entity/wither/wither_armor.png",
            Self::ZombieVillager => "assets/minecraft/textures/entity/zombie/zombie_villager.png",
            Self::SheepFur => "assets/minecraft/textures/entity/sheep/sheep_fur.png",
            Self::CreeperArmor => "assets/minecraft/textures/entity/creeper/creeper_armor.png",
            Self::WolfCollar => "assets/minecraft/textures/entity/wolf/wolf_collar.png",
            Self::PigZombie => "assets/minecraft/textures/entity/zombie_pigman.png",
            Self::CaveSpider => "assets/minecraft/textures/entity/spider/cave_spider.png",
            Self::Mooshroom => "assets/minecraft/textures/entity/cow/mooshroom.png",
            Self::MagmaCube => "assets/minecraft/textures/entity/slime/magmacube.png",
            Self::Endermite => "assets/minecraft/textures/entity/endermite.png",
            Self::Alex => "assets/minecraft/textures/entity/alex.png",
            Self::DoubleChest => "assets/minecraft/textures/entity/chest/normal_double.png",
            Self::TrappedChest => "assets/minecraft/textures/entity/chest/trapped.png",
            Self::TrappedDoubleChest => "assets/minecraft/textures/entity/chest/trapped_double.png",
            Self::EndPortal => "assets/minecraft/textures/entity/end_portal.png",
            Self::EndPortalSky => "assets/minecraft/textures/environment/end_sky.png",
            Self::LeadKnot => "assets/minecraft/textures/entity/lead_knot.png",
            Self::MapBackground => "assets/minecraft/textures/map/map_background.png",
            Self::MapIcons => "assets/minecraft/textures/map/map_icons.png",
            Self::CustomCape => "dynamic://player_cape_64x32",
            Self::Particles => "assets/minecraft/textures/particle/particles.png",
            Self::WitherInvulnerable => {
                "assets/minecraft/textures/entity/wither/wither_invulnerable.png"
            }
            Self::WitherSkeleton => {
                "assets/minecraft/textures/entity/skeleton/wither_skeleton.png"
            }
            Self::VillagerFarmer => "assets/minecraft/textures/entity/villager/farmer.png",
            Self::VillagerLibrarian => "assets/minecraft/textures/entity/villager/librarian.png",
            Self::VillagerPriest => "assets/minecraft/textures/entity/villager/priest.png",
            Self::VillagerSmith => "assets/minecraft/textures/entity/villager/smith.png",
            Self::VillagerButcher => "assets/minecraft/textures/entity/villager/butcher.png",
            Self::CatBlack => "assets/minecraft/textures/entity/cat/black.png",
            Self::CatRed => "assets/minecraft/textures/entity/cat/red.png",
            Self::CatSiamese => "assets/minecraft/textures/entity/cat/siamese.png",
            Self::RabbitWhite => "assets/minecraft/textures/entity/rabbit/white.png",
            Self::RabbitBlack => "assets/minecraft/textures/entity/rabbit/black.png",
            Self::RabbitGold => "assets/minecraft/textures/entity/rabbit/gold.png",
            Self::RabbitSalt => "assets/minecraft/textures/entity/rabbit/salt.png",
            Self::RabbitWhiteSplotched => {
                "assets/minecraft/textures/entity/rabbit/white_splotched.png"
            }
            Self::RabbitToast => "assets/minecraft/textures/entity/rabbit/toast.png",
            Self::RabbitCaerbannog => "assets/minecraft/textures/entity/rabbit/caerbannog.png",
            Self::WolfTame => "assets/minecraft/textures/entity/wolf/wolf_tame.png",
            Self::WolfAngry => "assets/minecraft/textures/entity/wolf/wolf_angry.png",
            Self::GhastShooting => "assets/minecraft/textures/entity/ghast/ghast_shooting.png",
            Self::GuardianElder => "assets/minecraft/textures/entity/guardian_elder.png",
            Self::GuardianBeam => "assets/minecraft/textures/entity/guardian_beam.png",
            Self::EndercrystalBeam => {
                "assets/minecraft/textures/entity/endercrystal/endercrystal_beam.png"
            }
            Self::DragonExploding => {
                "assets/minecraft/textures/entity/enderdragon/dragon_exploding.png"
            }
            Self::SkullSkeleton => "assets/minecraft/textures/entity/skeleton/skeleton.png",
            Self::SkullWitherSkeleton => {
                "assets/minecraft/textures/entity/skeleton/wither_skeleton.png"
            }
            Self::SkullZombie => "assets/minecraft/textures/entity/zombie/zombie.png",
            Self::SkullPlayer => "assets/minecraft/textures/entity/steve.png",
            Self::SkullCreeper => "assets/minecraft/textures/entity/creeper/creeper.png",
            Self::HorseWhite => "assets/minecraft/textures/entity/horse/horse_white.png",
            Self::HorseCreamy => "assets/minecraft/textures/entity/horse/horse_creamy.png",
            Self::HorseChestnut => "assets/minecraft/textures/entity/horse/horse_chestnut.png",
            Self::HorseBrown => "assets/minecraft/textures/entity/horse/horse_brown.png",
            Self::HorseBlack => "assets/minecraft/textures/entity/horse/horse_black.png",
            Self::HorseGray => "assets/minecraft/textures/entity/horse/horse_gray.png",
            Self::HorseDarkBrown => "assets/minecraft/textures/entity/horse/horse_darkbrown.png",
            Self::HorseDonkey => "assets/minecraft/textures/entity/horse/donkey.png",
            Self::HorseMule => "assets/minecraft/textures/entity/horse/mule.png",
            Self::HorseZombie => "assets/minecraft/textures/entity/horse/horse_zombie.png",
            Self::HorseSkeleton => "assets/minecraft/textures/entity/horse/horse_skeleton.png",
            Self::HorseMarkingsWhite => {
                "assets/minecraft/textures/entity/horse/horse_markings_white.png"
            }
            Self::HorseMarkingsWhitefield => {
                "assets/minecraft/textures/entity/horse/horse_markings_whitefield.png"
            }
            Self::HorseMarkingsWhitedots => {
                "assets/minecraft/textures/entity/horse/horse_markings_whitedots.png"
            }
            Self::HorseMarkingsBlackdots => {
                "assets/minecraft/textures/entity/horse/horse_markings_blackdots.png"
            }
            Self::HorseArmorIron => {
                "assets/minecraft/textures/entity/horse/armor/horse_armor_iron.png"
            }
            Self::HorseArmorGold => {
                "assets/minecraft/textures/entity/horse/armor/horse_armor_gold.png"
            }
            Self::HorseArmorDiamond => {
                "assets/minecraft/textures/entity/horse/armor/horse_armor_diamond.png"
            }
            Self::ChestNormal => "assets/minecraft/textures/entity/chest/normal.png",
            Self::ChestChristmas => "assets/minecraft/textures/entity/chest/christmas.png",
            Self::ChestChristmasDouble => {
                "assets/minecraft/textures/entity/chest/christmas_double.png"
            }
        }
    }
}

/// Pure calendar check for vanilla 1.8.9 Christmas chest dates (Dec 24–26 inclusive),
/// matching `TileEntityChestRenderer.<init>` (`TileEntityChestRenderer.java:23-28`).
#[inline]
pub(crate) const fn is_christmas_calendar_date(month: u32, day: u32) -> bool {
    month == 12 && day >= 24 && day <= 26
}

#[cfg(windows)]
pub(crate) fn local_calendar_month_day() -> (u32, u32) {
    #[repr(C)]
    #[derive(Default)]
    struct Win32SystemTime {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut Win32SystemTime);
    }
    let mut st = Win32SystemTime::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    (u32::from(st.w_month), u32::from(st.w_day))
}

#[cfg(not(windows))]
pub(crate) fn local_calendar_month_day() -> (u32, u32) {
    let utc_date = crate::client_extras::ScreenshotDateTime::now_utc();
    (u32::from(utc_date.month), u32::from(utc_date.day))
}

/// Returns `true` during local calendar dates December 24–26, matching vanilla 1.8.9
/// `TileEntityChestRenderer.<init>` (`TileEntityChestRenderer.java:23-28`, evaluated once at
/// startup so live frames never invoke Win32 `GetLocalTime`).
#[must_use]
pub fn is_christmas_season() -> bool {
    static IS_XMAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS_XMAS.get_or_init(|| {
        let (month, day) = local_calendar_month_day();
        is_christmas_calendar_date(month, day)
    })
}

/// Remaps normal and trapped single/double chest textures to Christmas present variants when
/// `christmas` is `true` (`TileEntityChestRenderer.java:105-128`). Ender chests are unaffected.
#[inline]
pub(crate) const fn resolve_seasonal_chest_texture(
    tex: ExtraEntityTexture,
    christmas: bool,
) -> ExtraEntityTexture {
    if !christmas {
        return tex;
    }
    match tex {
        ExtraEntityTexture::ChestNormal | ExtraEntityTexture::TrappedChest => {
            ExtraEntityTexture::ChestChristmas
        }
        ExtraEntityTexture::DoubleChest | ExtraEntityTexture::TrappedDoubleChest => {
            ExtraEntityTexture::ChestChristmasDouble
        }
        other => other,
    }
}

/// Default maximum number of cached dynamic GPU bind groups before LRU eviction.
pub const MAX_DYNAMIC_TEXTURE_CACHE_ENTRIES: usize = 512;
/// Maximum number of cached 128×128 filled map GPU textures before LRU eviction (1024 × 64 KiB = 64 MiB max).
pub const MAX_MAP_CACHE_ENTRIES: usize = 1024;
/// Maximum number of cached 64×64 player/NPC/skull skin GPU textures before LRU eviction.
pub const MAX_SKIN_CACHE_ENTRIES: usize = 512;
/// Maximum number of cached 64×32 player cape GPU textures before LRU eviction.
pub const MAX_CAPE_CACHE_ENTRIES: usize = 256;
/// Maximum number of cached 64×64 composite banner GPU textures before LRU eviction.
pub const MAX_BANNER_CACHE_ENTRIES: usize = 256;
/// Maximum number of cached 2D UI dynamic icons (Tab heads, server favicons, pack icons).
pub const MAX_UI_ICON_CACHE_ENTRIES: usize = 512;

/// Sentinel UI icon keys for default vanilla Steve & Alex Tab-list player heads.
/// Always pinned in `DynamicUiIconCache` so heavy lobby skin churn can NEVER evict them
/// and fall back to `unknown_pack.png`.
pub(crate) const PINNED_TAB_HEAD_STEVE_ICON_KEY: u64 = 0x5441_425F_5354_4556; // "TAB_STEV"
pub(crate) const PINNED_TAB_HEAD_ALEX_ICON_KEY: u64 = 0x5441_425F_414C_4558; // "TAB_ALEX"
pub(crate) const PINNED_MODERN_FONT_ATLAS_KEY: u64 = valkyria_ui::modern_font::PINNED_MODERN_FONT_ATLAS_KEY;

/// Selector for a per-player or per-banner cached dynamic GPU texture slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DynamicTextureSlot {
    /// Cached 64×64 custom player skin identified by a caller-chosen hash/key (e.g. UUID hash).
    PlayerSkin(u64),
    /// Cached 64×64 composite banner texture identified by a pattern hash/key.
    Banner(u64),
    /// Dedicated 64×32 custom player cape texture (never binds player skin!).
    Cape,
}

/// Texture source for a per-entity-lit 3D draw batch ([`LitEntityBatch`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntityBatchTexture {
    /// Packed vanilla tiles owned by the active cinematic, separate from gameplay assets.
    Cinematic,
    /// Angular reflection map for the Studio lake surface.
    CinematicLake,
    Mob(MobTextureKey),
    Extra(ExtraEntityTexture),
    Dynamic(DynamicTextureSlot),
    /// Cached 64×64 custom player skin identified by a caller-chosen hash/key (e.g. UUID hash).
    CachedPlayerSkin(u64),
    /// Cached 64×64 composite banner texture identified by a pattern hash/key.
    CachedBanner(u64),
    /// Cached 128×128 filled map texture keyed by vanilla map ID (`map_id: i32`), backed by
    /// `GpuState::map_cache` so multiple Item Frame maps and held maps never overwrite each other.
    CachedFilledMap(i32),
    /// Cached 64×32 custom player cape texture identified by a caller-chosen hash/key (e.g. UUID hash),
    /// backed by `GpuState::cape_cache` so remote players render their own capes independently.
    CachedPlayerCape(u64),
}

/// Returns `true` when `tex` is a worn player or horse armor texture so enchanted batches select
/// `GlintUniform::for_armor` (`LayerArmorBase.renderGlint`) instead of `GlintUniform::for_world_item`.
#[inline]
pub(crate) const fn is_armor_batch_texture(tex: EntityBatchTexture) -> bool {
    matches!(
        tex,
        EntityBatchTexture::Extra(
            ExtraEntityTexture::ArmorLeather1
                | ExtraEntityTexture::ArmorLeather2
                | ExtraEntityTexture::ArmorLeather1Overlay
                | ExtraEntityTexture::ArmorLeather2Overlay
                | ExtraEntityTexture::ArmorChain1
                | ExtraEntityTexture::ArmorChain2
                | ExtraEntityTexture::ArmorIron1
                | ExtraEntityTexture::ArmorIron2
                | ExtraEntityTexture::ArmorDiamond1
                | ExtraEntityTexture::ArmorDiamond2
                | ExtraEntityTexture::ArmorGold1
                | ExtraEntityTexture::ArmorGold2
                | ExtraEntityTexture::HorseArmorIron
                | ExtraEntityTexture::HorseArmorGold
                | ExtraEntityTexture::HorseArmorDiamond
        )
    )
}

/// Vanilla 1.8.9 TESR block-breaking crack texture scale `(su, sv)` matching
/// `TileEntityChestRenderer.java:56,72`, `TileEntityEnderChestRenderer.java:22`,
/// `TileEntitySignRenderer.java:53`, and `TileEntitySkullRenderer.java:44`.
#[inline]
pub const fn tesr_crack_uv_scale(tex: EntityBatchTexture) -> [f32; 2] {
    match tex {
        EntityBatchTexture::Extra(
            ExtraEntityTexture::DoubleChest
                | ExtraEntityTexture::TrappedDoubleChest
                | ExtraEntityTexture::ChestChristmasDouble,
        ) => [8.0, 4.0],
        EntityBatchTexture::Mob(
            MobTextureKey::Sign | MobTextureKey::Skeleton | MobTextureKey::Creeper,
        )
        | EntityBatchTexture::Extra(
            ExtraEntityTexture::WitherSkeleton
            | ExtraEntityTexture::SkullSkeleton
            | ExtraEntityTexture::SkullWitherSkeleton
            | ExtraEntityTexture::SkullCreeper,
        ) => [4.0, 2.0],
        _ => [4.0, 4.0],
    }
}

/// A 3D entity or TileEntity mesh batch carrying its own per-entity lightmap `(block_light, sky_light)`,
/// optional fullbright/unshaded flags, and opaque vs translucent (`depth_write_enabled: false`) routing.
#[derive(Debug, Clone)]
pub struct LitEntityBatch {
    pub texture: EntityBatchTexture,
    pub verts: Vec<EntityVertex>,
    pub indices: Vec<u32>,
    /// Block light level `0..=15` sampled at the entity's world position.
    pub block_light: u8,
    /// Sky light level `0..=15` sampled at the entity's world position.
    pub sky_light: u8,
    /// When `true`, bypasses lightmap darkening (`1.0, 1.0, 1.0`) — for glowing eyes, beacon beams,
    /// lightning, end portal, XP orbs, and wither/creeper armor.
    pub fullbright: bool,
    /// When `true`, bypasses directional normal shading (`shade = 1.0`).
    pub unshaded: bool,
    /// When `true`, skips distance/exponential fog in `entity.wgsl` (matching vanilla
    /// `TileEntityBeaconRenderer.java:22` `GlStateManager.disableFog()`).
    pub no_fog: bool,
    /// When `true`, renders in the translucent entity pass (`depth_write_enabled: false`).
    pub translucent: bool,
    /// Vanilla `GL_INTERPOLATE` overlay flash color `[r, g, b, weight]` (default `[0.0; 4]`;
    /// e.g. `[1.0, 0.0, 0.0, 0.3]` for hurt flash or `[1.0, 1.0, 1.0, a]` for Creeper fuse flash).
    pub overlay_color: [f32; 4],
    /// When `true`, renders using `entity_additive_pipeline` (`GL_ONE, GL_ONE`, `depth_write = false`,
    /// NO alpha discard) for glowing Spider/Enderman/Dragon eyes and charged Creeper/Wither armor.
    pub additive: bool,
    /// When `true`, renders a dual-pass vanilla 1.8.9 3D enchantment glint overlay
    /// (`LayerArmorBase.renderGlint` / `RenderItem.renderEffect`).
    pub enchanted: bool,
    /// When `true`, enables GPU backface culling (`wgpu::Face::Back`, matching vanilla OpenGL
    /// `GlStateManager.enableCull()` for entities like `RenderEnderCrystal` that never disable it).
    pub cull_backface: bool,
    /// Optional vanilla 1.8.9 block-breaking crack stage (`0..=9`) rendered directly onto this
    /// entity/TESR mesh right after Pass 3 opaque entities using `crack_entity_pipeline`
    /// (`DstColor/SrcColor`, `depth_compare: LessEqual`, `depth_write: false`, `DepthBias (-3, -3)`)
    /// so breaking Chests, Ender Chests, Trapped Chests, Signs, Skulls, and Banners display
    /// exact 1:1 molded cracks instead of getting overwritten by opaque Pass 3 TESRs.
    pub destroy_stage: Option<u8>,
}

impl LitEntityBatch {
    /// Convenience constructor for a standard world-lit opaque entity batch.
    #[inline]
    pub fn opaque(
        texture: EntityBatchTexture,
        verts: Vec<EntityVertex>,
        indices: Vec<u32>,
        block_light: u8,
        sky_light: u8,
    ) -> Self {
        Self {
            texture,
            verts,
            indices,
            block_light: block_light.min(15),
            sky_light: sky_light.min(15),
            fullbright: false,
            unshaded: false,
            no_fog: false,
            translucent: false,
            overlay_color: [0.0; 4],
            additive: false,
            enchanted: false,
            cull_backface: false,
            destroy_stage: None,
        }
    }

    /// Convenience constructor for a translucent entity batch (`depth_write_enabled: false`).
    #[inline]
    pub fn translucent(
        texture: EntityBatchTexture,
        verts: Vec<EntityVertex>,
        indices: Vec<u32>,
        block_light: u8,
        sky_light: u8,
        fullbright: bool,
    ) -> Self {
        Self {
            texture,
            verts,
            indices,
            block_light: block_light.min(15),
            sky_light: sky_light.min(15),
            fullbright,
            unshaded: fullbright,
            no_fog: false,
            translucent: true,
            overlay_color: [0.0; 4],
            additive: false,
            enchanted: false,
            cull_backface: false,
            destroy_stage: None,
        }
    }

    /// Sets the vanilla `GL_INTERPOLATE` overlay flash color (`[r, g, b, weight]`).
    #[inline]
    pub fn with_overlay_color(mut self, overlay_color: [f32; 4]) -> Self {
        self.overlay_color = overlay_color;
        self
    }

    /// Enables or disables additive (`GL_ONE, GL_ONE`) blending (automatically routes to translucent pass).
    #[inline]
    pub fn with_additive(mut self, additive: bool) -> Self {
        self.additive = additive;
        if additive {
            self.translucent = true;
        }
        self
    }

    /// Sets `fullbright` (bypasses lightmap darkening in `entity.wgsl`).
    #[inline]
    pub fn with_fullbright(mut self, fullbright: bool) -> Self {
        self.fullbright = fullbright;
        self
    }

    /// Sets `unshaded` (bypasses 2-light directional shading, e.g. for entity fire quads).
    #[inline]
    pub fn with_unshaded(mut self, unshaded: bool) -> Self {
        self.unshaded = unshaded;
        self
    }

    /// Disables fog blending in `entity.wgsl` (`TileEntityBeaconRenderer.java:22` `disableFog`).
    #[inline]
    pub fn with_no_fog(mut self, no_fog: bool) -> Self {
        self.no_fog = no_fog;
        self
    }

    /// Enables or disables the vanilla 1.8.9 3D enchantment glint overlay
    /// (`LayerArmorBase.renderGlint` / `RenderItem.renderEffect`).
    #[inline]
    pub fn with_enchanted(mut self, enchanted: bool) -> Self {
        self.enchanted = enchanted;
        self
    }

    /// Enables or disables GPU backface culling (`wgpu::Face::Back`) for opaque entity batches
    /// whose vanilla 1.8.9 renderer keeps `GL_CULL_FACE` enabled (e.g., `RenderEnderCrystal`).
    #[inline]
    pub fn with_backface_culling(mut self, cull_backface: bool) -> Self {
        self.cull_backface = cull_backface;
        self
    }

    /// Attaches a vanilla 1.8.9 block-breaking crack stage (`0..=9`) rendered directly onto this
    /// TESR/entity model right after Pass 3 opaque entities (`RenderGlobal.renderEntities`).
    #[inline]
    pub fn with_destroy_stage(mut self, stage: Option<u8>) -> Self {
        self.destroy_stage = stage.map(|s| s.min(9));
        self
    }
}

/// Vanilla 1.8.9 spectator mob-vision post-tint mode (`EntityRenderer.loadEntityShader`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpectatorVisionMode {
    #[default]
    None,
    CreeperGreen,
    EndermanInvert,
    SpiderMultiEye,
}

/// Complete bundle of vanilla 1.8.9 atlases, textures, and optional baked JSON block models
/// passed into [`run_viewer_live`].
pub struct RenderResources {
    pub block_atlas: BlockAtlas,
    pub item_atlas: BlockAtlas,
    pub block_icon_atlas: Option<RgbaTexture>,
    pub gui_textures: VanillaGuiTextures,
    pub mob_textures: VanillaMobTextures,
    pub extended_mobs: Option<ExtendedMobTextures>,
    pub screen_textures: VanillaScreenTextures,
    pub baked_models: Option<BakedBlockCache>,
    pub particles_texture: Option<RgbaTexture>,
    pub environment_textures: Option<EnvironmentTextures>,
    pub extra_entity_assets: Option<ExtraEntityAssetBundle>,
    pub misc_hud_textures: Option<MiscHudTextures>,
    pub mob_variants: Option<MobVariantTextures>,
    pub unicode_font: Option<UnicodeFontAssets>,
    pub biome_colormaps: Option<BiomeColormaps>,
    pub glint_mcmeta: Option<TextureMcmeta>,
    pub block_effective_mipmaps: u32,
    pub ascii_char_widths: Option<[f32; 256]>,
}

impl RenderResources {
    /// Construct [`RenderResources`] directly from a unified 12-domain
    /// [`valkyria_assets::reload_snapshot::ResourceReloadSnapshot`], ensuring startup and
    /// runtime resource-pack reloads share 100% identical stitched atlases, block icons,
    /// GUI screens, fonts, mob skins, armor layers, environment, particles, colormaps, and glint.
    pub fn from_reload_snapshot(
        snapshot: &valkyria_assets::reload_snapshot::ResourceReloadSnapshot,
        baked_models: Option<BakedBlockCache>,
    ) -> Self {
        Self {
            block_atlas: (*snapshot.block_atlas).clone(),
            item_atlas: (*snapshot.item_atlas).clone(),
            block_icon_atlas: Some(snapshot.block_icon_atlas.texture.clone()),
            gui_textures: snapshot.gui_textures.clone(),
            mob_textures: snapshot.mob_textures.clone(),
            extended_mobs: Some(snapshot.extended_mobs.clone()),
            screen_textures: snapshot.screen_textures.clone(),
            baked_models,
            particles_texture: snapshot.particles_texture.clone(),
            environment_textures: Some(snapshot.environment_textures.clone()),
            extra_entity_assets: Some(snapshot.extra_entity_assets.clone()),
            misc_hud_textures: Some(snapshot.misc_hud_textures.clone()),
            mob_variants: Some(snapshot.mob_variants.clone()),
            unicode_font: Some(snapshot.unicode_font.clone()),
            biome_colormaps: Some(snapshot.biome_colormaps.clone()),
            glint_mcmeta: Some(snapshot.glint_mcmeta.clone()),
            block_effective_mipmaps: snapshot.block_effective_mipmaps,
            ascii_char_widths: Some(snapshot.ascii_char_widths),
        }
    }
}

/// 3D Inventory Player Paper Doll render parameters (`GuiInventory.drawEntityOnScreen`).
#[derive(Debug, Clone, Default)]
pub struct PaperDollRender {
    /// Feet anchor X in physical display pixels.
    pub feet_x_px: f32,
    /// Feet anchor Y in physical display pixels.
    pub feet_y_px: f32,
    /// Model scale in physical display pixels per world block (`30 * scale` in Inventory, `20 * scale` in Creative).
    pub scale_px: f32,
    /// Scissor rectangle `[x, y, w, h]` in physical display pixels clipping Steve to the black viewport box.
    pub scissor_px: [u32; 4],
    /// Player body geometry in local model space (`feet = (0, 0, 0)`, facing `+Z`).
    pub verts: Vec<EntityVertex>,
    pub indices: Vec<u32>,
    /// Optional worn 3D armor layers rendered on top of Steve inside the paper doll box.
    pub armor_batches: Vec<(ExtraEntityTexture, Vec<EntityVertex>, Vec<u32>)>,
    /// Whole-body X-axis pitch tilt in degrees (`GuiInventory.java:80`: `-atan_y * 20.0`).
    pub body_pitch_deg: f32,
}

/// 3D Enchanting Table `ModelBook` render parameters (`GuiEnchantment.java:81-137`).
#[derive(Clone, Debug, Default)]
pub struct Gui3dBookRender {
    /// Screen-space center X in physical pixels (`(gui_left + 33) * scale`, exact `GuiEnchantment.java:90`).
    pub center_x_px: f32,
    /// Screen-space center Y in physical pixels (`(gui_top + 31) * scale`, exact `GuiEnchantment.java:90`).
    pub center_y_px: f32,
    /// GUI scale factor (`res.scale_factor as f32`).
    pub scale: f32,
    /// Scissor rectangle `[x, y, w, h]` in physical pixels.
    pub scissor_px: [u32; 4],
    /// World-local `ModelBook` vertices & indices (textured with `ExtraEntityTexture::EnchantingBook`).
    pub verts: Vec<EntityVertex>,
    pub indices: Vec<u32>,
}

/// Public snapshot of the renderer's camera passed to [`LiveController::update`].
#[derive(Debug, Clone, Copy)]
pub struct CameraState {
    pub pos: [f64; 3],
    pub yaw_rad: f32,
    pub pitch_rad: f32,
}

/// Convert Minecraft 1.8.9 `(yaw_deg, pitch_deg)` (`0° = +Z`, `90° = -X`, `+pitch = down`)
/// into renderer camera radians `(yaw_rad, pitch_rad)`.
#[inline]
pub fn mc_yaw_pitch_to_camera(yaw_deg: f32, pitch_deg: f32) -> (f32, f32) {
    let yaw_rad = yaw_deg.to_radians() + std::f32::consts::FRAC_PI_2;
    let pitch_rad = (-pitch_deg.to_radians()).clamp(-1.54, 1.54);
    (yaw_rad, pitch_rad)
}

/// Convert renderer camera radians `(yaw_rad, pitch_rad)` into Minecraft 1.8.9 `(yaw_deg, pitch_deg)`.
#[inline]
pub fn camera_to_mc_yaw_pitch(yaw_rad: f32, pitch_rad: f32) -> (f32, f32) {
    let yaw_deg = (yaw_rad - std::f32::consts::FRAC_PI_2).to_degrees();
    let pitch_deg = (-pitch_rad).to_degrees();
    (yaw_deg, pitch_deg)
}

/// Per-frame keyboard, mouse, and camera input snapshot delivered to [`LiveController::update`].
#[derive(Debug, Clone, Default)]
pub struct FrameInput {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
    pub left_click_pressed: bool,
    pub right_click_pressed: bool,
    /// Presses delivered since the previous frame. The flags above remain
    /// available to screens and to inputs created outside the window loop.
    pub left_click_count: u8,
    pub right_click_count: u8,
    pub left_click_released: bool,
    pub right_click_released: bool,
    pub left_mouse_down: bool,
    pub right_mouse_down: bool,
    pub middle_mouse_down: bool,
    pub middle_click_released: bool,
    pub toggle_fly_pressed: bool,
    pub scroll_delta: i32,
    pub hotbar_key: Option<u8>, // 0..=8 when keys 1..=9 pressed
    pub mouse_grabbed: bool,
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    /// Cursor position in physical display pixels for interactive screen hover/click hit-testing.
    pub mouse_x_px: f32,
    pub mouse_y_px: f32,
    /// Current surface dimensions in physical display pixels.
    pub display_width: u32,
    pub display_height: u32,
    /// Non-repeat `KeyE` press (open/close inventory).
    pub toggle_inventory_pressed: bool,
    /// Non-repeat `KeyT` press (open chat input).
    pub open_chat_pressed: bool,
    /// Non-repeat `Slash` press (open command chat input with `/`).
    pub open_command_pressed: bool,
    /// Non-repeat `Escape` press (close screen or toggle pause menu).
    pub escape_pressed: bool,
    /// Non-repeat `Enter` press (submit chat/command).
    pub enter_pressed: bool,
    /// `Backspace` press (delete previous chat character).
    pub backspace_pressed: bool,
    /// Non-repeat `ArrowUp` press (previous chat history entry).
    pub up_pressed: bool,
    /// Non-repeat `ArrowDown` press (next chat history entry).
    pub down_pressed: bool,
    /// `ArrowLeft` press (move chat / text-field cursor left; repeats while held).
    pub arrow_left_pressed: bool,
    /// `ArrowRight` press (move chat / text-field cursor right; repeats while held).
    pub arrow_right_pressed: bool,
    /// Non-repeat `Home` press (move chat / text-field cursor to start).
    pub home_pressed: bool,
    /// Non-repeat `End` press (move chat / text-field cursor to end).
    pub end_pressed: bool,
    /// `Delete` press (forward-delete at chat / text-field cursor; repeats while held).
    pub delete_pressed: bool,
    /// Most recent non-repeat winit physical key name pressed this frame (e.g. `"KeyW"`,
    /// `"KeyE"`, `"Space"`, `"Escape"`) so the `Controls` screen can capture any keybind.
    pub last_pressed_key_name: Option<String>,
    /// Physical winit key names currently held down (e.g. `"KeyW"`, `"ShiftLeft"`),
    /// allowing live custom keybinds to poll arbitrary rebound keys.
    pub held_key_names: Vec<String>,
    /// Printable characters received from `KeyEvent.text` while an interactive screen is open.
    pub typed_chars: Vec<char>,
    /// True while either Shift key is held (used for shift-click in inventory/chest).
    pub shift_down: bool,
    /// Right-handed camera basis vectors for building camera-facing particle billboards.
    pub camera_right: [f32; 3],
    pub camera_up: [f32; 3],
    /// True while `Tab` is held (displays the 1.8.9 player Tab list overlay).
    pub tab_down: bool,
    /// Non-repeat `F5` press (cycles 1st / 3rd-back / 3rd-front perspective).
    pub cycle_camera_pressed: bool,
    /// Non-repeat `KeyQ` press without Ctrl (drops 1 item from active hotbar slot).
    pub drop_item_pressed: bool,
    /// Non-repeat `Ctrl+KeyQ` press (drops entire active hotbar stack).
    pub drop_stack_pressed: bool,
    /// Non-repeat `F3` press (toggles the 1.8.9 debug overlay).
    pub f3_pressed: bool,
    /// Non-repeat `MouseButton::Middle` press (1.8.9 Pick-Block).
    pub middle_click_pressed: bool,
    /// Non-repeat `Tab` press (used for chat tab-complete `C14` -> `S3A`).
    pub tab_pressed: bool,
    /// Non-repeat `F1` press (hides HUD & 1st-person hand).
    pub f1_pressed: bool,
    /// Non-repeat `F2` press (saves vanilla PNG screenshot).
    pub f2_pressed: bool,
    /// Non-repeat `F3+B` chord press (toggles entity hitboxes).
    pub f3_b_pressed: bool,
    /// Non-repeat `F3+A` chord press (reloads all chunk meshes).
    pub f3_a_pressed: bool,
    /// Non-repeat `F3+D` chord press (clears chat log).
    pub f3_d_pressed: bool,
    /// Non-repeat `F3+H` chord press (toggles advanced item tooltips).
    pub f3_h_pressed: bool,
    /// Non-repeat `F11` press (toggles borderless fullscreen).
    pub f11_pressed: bool,
    /// True while either Control key is held.
    pub ctrl_down: bool,
    /// Non-repeat `Ctrl+C` chord press (copy selection to clipboard).
    pub copy_pressed: bool,
    /// Non-repeat `Ctrl+X` chord press (cut selection to clipboard).
    pub cut_pressed: bool,
    /// Non-repeat `Ctrl+A` chord press (select all text in active field).
    pub select_all_pressed: bool,
    /// Clipboard text read on `Ctrl+V` chord press.
    pub paste_text: Option<String>,
    /// True on the frame when the OS window lost focus (`WindowEvent::Focused(false)`),
    /// after held keys and mouse buttons have been cleared so the caller can auto-pause / release inputs.
    pub focus_lost: bool,
}

impl FrameInput {
    /// Returns `true` if the winit physical key named `key_name` (e.g. `"KeyW"`, `"Space"`)
    /// is currently held down this frame (case-insensitive).
    #[inline]
    pub fn is_key_held(&self, key_name: &str) -> bool {
        !key_name.is_empty()
            && self
                .held_key_names
                .iter()
                .any(|k| k.eq_ignore_ascii_case(key_name))
    }

    /// Returns `true` if `last_pressed_key_name` matches `key_name` (case-insensitive).
    #[inline]
    pub fn was_key_pressed(&self, key_name: &str) -> bool {
        !key_name.is_empty()
            && self
                .last_pressed_key_name
                .as_deref()
                .is_some_and(|k| k.eq_ignore_ascii_case(key_name))
    }
}

/// Lightweight live keybind mapping resolved against [`FrameInput::held_key_names`] and
/// [`FrameInput::last_pressed_key_name`] without requiring a `valkyria-settings` dependency.
///
/// Key strings match winit physical [`KeyCode`] Debug names (e.g. `"KeyW"`, `"Space"`, `"ShiftLeft"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveKeyBindings {
    pub forward: String,
    pub back: String,
    pub left: String,
    pub right: String,
    pub jump: String,
    pub sneak: String,
    pub sprint: String,
    pub inventory: String,
    pub chat: String,
    pub command: String,
    pub drop: String,
    pub toggle_perspective: String,
    pub player_list: String,
}

impl Default for LiveKeyBindings {
    fn default() -> Self {
        Self {
            forward: "KeyW".to_owned(),
            back: "KeyS".to_owned(),
            left: "KeyA".to_owned(),
            right: "KeyD".to_owned(),
            jump: "Space".to_owned(),
            sneak: "ShiftLeft".to_owned(),
            sprint: "ControlLeft".to_owned(),
            inventory: "KeyE".to_owned(),
            chat: "KeyT".to_owned(),
            command: "Slash".to_owned(),
            drop: "KeyQ".to_owned(),
            toggle_perspective: "F5".to_owned(),
            player_list: "Tab".to_owned(),
        }
    }
}

impl LiveKeyBindings {
    /// Returns `(forward, back, left, right, jump, sneak, sprint)` polled from `input`'s live
    /// held physical keys (falling back to `FrameInput`'s legacy movement flags when `held_key_names`
    /// is empty, e.g. in synthetic unit tests).
    pub fn movement_state(&self, input: &FrameInput) -> (bool, bool, bool, bool, bool, bool, bool) {
        if input.held_key_names.is_empty() {
            return (
                input.forward,
                input.back,
                input.left,
                input.right,
                input.jump,
                input.sneak,
                input.sprint,
            );
        }
        (
            input.is_key_held(&self.forward),
            input.is_key_held(&self.back),
            input.is_key_held(&self.left),
            input.is_key_held(&self.right),
            input.is_key_held(&self.jump),
            input.is_key_held(&self.sneak),
            input.is_key_held(&self.sprint),
        )
    }

    #[inline]
    pub fn is_inventory_pressed(&self, input: &FrameInput) -> bool {
        input.was_key_pressed(&self.inventory)
    }

    #[inline]
    pub fn is_chat_pressed(&self, input: &FrameInput) -> bool {
        input.was_key_pressed(&self.chat)
    }

    #[inline]
    pub fn is_command_pressed(&self, input: &FrameInput) -> bool {
        input.was_key_pressed(&self.command)
    }

    #[inline]
    pub fn is_drop_pressed(&self, input: &FrameInput) -> bool {
        input.was_key_pressed(&self.drop)
    }

    #[inline]
    pub fn is_toggle_perspective_pressed(&self, input: &FrameInput) -> bool {
        input.was_key_pressed(&self.toggle_perspective)
    }

    #[inline]
    pub fn is_player_list_held(&self, input: &FrameInput) -> bool {
        input.is_key_held(&self.player_list)
    }

    /// Returns `true` if `code` matches `binding` (case-insensitive physical key name).
    #[inline]
    pub fn matches_keycode(code: KeyCode, binding: &str) -> bool {
        !binding.is_empty() && keycode_name(code).eq_ignore_ascii_case(binding)
    }

    /// Returns `true` if `binding` is currently held in `keys` (matching both Left/Right Shift or
    /// Control when the default `"ShiftLeft"` / `"ControlLeft"` binding is active).
    #[inline]
    pub fn is_keycode_held(keys: &HashSet<KeyCode>, binding: &str) -> bool {
        if binding.is_empty() {
            return false;
        }
        if binding.eq_ignore_ascii_case("ShiftLeft")
            && (keys.contains(&KeyCode::ShiftLeft) || keys.contains(&KeyCode::ShiftRight))
        {
            return true;
        }
        if binding.eq_ignore_ascii_case("ControlLeft")
            && (keys.contains(&KeyCode::ControlLeft) || keys.contains(&KeyCode::ControlRight))
        {
            return true;
        }
        keys.iter()
            .any(|&k| keycode_name(k).eq_ignore_ascii_case(binding))
    }

    /// Polls `(forward, back, left, right, jump, sneak, sprint)` directly from the live held
    /// physical [`KeyCode`] set, gated by `allow_move`.
    #[inline]
    pub fn poll_movement_keys(
        &self,
        keys: &HashSet<KeyCode>,
        allow_move: bool,
    ) -> (bool, bool, bool, bool, bool, bool, bool) {
        if !allow_move {
            return (false, false, false, false, false, false, false);
        }
        (
            Self::is_keycode_held(keys, &self.forward),
            Self::is_keycode_held(keys, &self.back),
            Self::is_keycode_held(keys, &self.left),
            Self::is_keycode_held(keys, &self.right),
            Self::is_keycode_held(keys, &self.jump),
            Self::is_keycode_held(keys, &self.sneak),
            Self::is_keycode_held(keys, &self.sprint),
        )
    }

    /// Polls the live player-list (`Tab`) hold binding from `keys`, gated by `allow_move`.
    #[inline]
    pub fn poll_player_list_key(&self, keys: &HashSet<KeyCode>, allow_move: bool) -> bool {
        allow_move && Self::is_keycode_held(keys, &self.player_list)
    }

    /// Rebinds a named action (`"forward"`, `"back"`, `"left"`, `"right"`, `"jump"`, `"sneak"`,
    /// `"sprint"`, `"inventory"`, `"chat"`, `"command"`, `"drop"`, `"toggle_perspective"`,
    /// `"player_list"`) to `input.last_pressed_key_name` (clearing to `""` on `"Escape"`).
    /// Returns `true` if a key was captured and applied.
    pub fn capture_rebind(&mut self, action: &str, input: &FrameInput) -> bool {
        let Some(key) = input.last_pressed_key_name.as_deref() else {
            return false;
        };
        let slot = match action {
            "forward" => &mut self.forward,
            "back" => &mut self.back,
            "left" => &mut self.left,
            "right" => &mut self.right,
            "jump" => &mut self.jump,
            "sneak" => &mut self.sneak,
            "sprint" => &mut self.sprint,
            "inventory" => &mut self.inventory,
            "chat" => &mut self.chat,
            "command" => &mut self.command,
            "drop" => &mut self.drop,
            "toggle_perspective" => &mut self.toggle_perspective,
            "player_list" => &mut self.player_list,
            _ => return false,
        };
        if key.eq_ignore_ascii_case("Escape") {
            slot.clear();
        } else {
            *slot = key.to_owned();
        }
        true
    }
}

/// Formats a winit physical [`KeyCode`] into its canonical name (e.g. `"KeyW"`, `"KeyE"`, `"Space"`).
#[inline]
pub fn keycode_name(code: KeyCode) -> String {
    format!("{code:?}")
}

/// Optional per-frame camera override, 3D overlays, entity batches, first-person arm,
/// particles, dynamic sky, vanilla HUD, and interactive GUI screen state returned by
/// [`LiveController::update`].
/// Compact GPU vertex for retained world-space nametags (`nametag.wgsl`).
///
/// Stores unscaled local font pixels centered at `(0, 0)` plus `tag_index` into the per-frame
/// `[world_x, world_y, world_z, text_alpha]` anchor buffer so glyph geometry never rebuilds or
/// re-uploads on camera rotation or movement!
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GpuNametagVertex {
    pub local_px: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub tag_index: u32,
}

/// Single texture draw span inside a retained [`GpuNametagFrame`].
#[derive(Clone, Debug)]
pub struct GpuNametagCmd {
    pub texture: ScreenTexture,
    pub index_range: Range<u32>,
}

/// Per-frame GPU-projected nametag payload attached to [`FrameExtras::gpu_nametags`].
///
/// When `mesh_version` matches the previously uploaded version on the GPU, `verts`, `indices`,
/// and `cmds` may be empty and the renderer reuses its resident glyph buffers with zero CPU
/// vertex rebuilding or PCIe vertex uploads — streaming only `anchors` (`16 bytes` per tag!).
#[derive(Clone, Debug, Default)]
pub struct GpuNametagFrame {
    pub mesh_version: u64,
    pub verts: Vec<GpuNametagVertex>,
    pub indices: Vec<u32>,
    pub cmds: Vec<GpuNametagCmd>,
    /// Per-tag `[world_x, world_y, world_z, text_alpha]` (`text_alpha < 0.0` hides the tag).
    pub anchors: Vec<[f32; 4]>,
    /// Active vanilla GUI scale factor (`res.scale_factor as f32`).
    pub gui_scale: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct NametagGlobalsUniform {
    pub(crate) view_proj: [[f32; 4]; 4],
    pub(crate) screen_params: [f32; 4],
    pub(crate) scale_bounds: [f32; 4],
}

/// Immutable append-only registry snapshot of cached local-space extruded 2D item sprite meshes.
#[derive(Clone, Debug, Default)]
pub struct GpuExtrudedMeshSnapshot {
    pub epoch: u64,
    pub meshes: Vec<std::sync::Arc<GpuExtrudedSpriteMeshData>>,
}

/// One instanced draw group for `extruded_item.wgsl` / `extruded_item_glint.wgsl`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuExtrudedItemDraw {
    pub mesh_id: u32,
    pub is_block_atlas: bool,
    pub enchanted: bool,
    pub first_instance: u32,
    pub instance_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct ParticleGlobalsUniform {
    pub cam_right_t: [f32; 4],
    pub cam_up_pad: [f32; 4],
}

/// One draw range inside a versioned [`RetainedLitEntityPack`].
#[derive(Clone, Debug)]
pub struct RetainedLitDraw {
    pub texture: EntityBatchTexture,
    pub block_light: u8,
    pub sky_light: u8,
    pub translucent: bool,
    pub additive: bool,
    pub fullbright: bool,
    pub unshaded: bool,
    pub first_index: u32,
    pub index_count: u32,
    pub vertex_offset: i32,
}

/// Versioned, immutable GPU-retained static TileEntity lit meshes (Sign text,
/// 60Hz swaying Banners, Double Chests). Rebuilt only when the visible TE chunk
/// set, TE store version, or 60Hz banner sway step changes — steady-state frames
/// perform ONE `Arc::clone` on CPU and ZERO PCIe vertex/index uploads!
#[derive(Clone, Debug)]
pub struct RetainedLitEntityPack {
    pub version: u64,
    pub verts: Arc<Vec<EntityVertex>>,
    pub indices: Arc<Vec<u32>>,
    pub draws: Arc<Vec<RetainedLitDraw>>,
}

/// Versioned, immutable GPU-retained static TileEntity `GpuEntityBoxInstance`s
/// (Single/Ender Chests, Sign wood boards/posts, Vanilla & Custom Player Skulls).
/// Stays resident in a Vulkan SSBO ring slot across frames so Hypixel lobbies with
/// 700+ TileEntities perform ONE `Arc::clone` on CPU and ZERO PCIe uploads per frame!
#[derive(Clone, Debug)]
pub struct RetainedEntityBoxPack {
    pub version: u64,
    /// `[plain_opaque..., glint_armor...]` where the trailing `glint_count` entries also receive
    /// the Pass 3 enchantment glint overlay (`p_entity_box_glint`).
    pub boxes: Arc<Vec<GpuEntityBoxInstance>>,
    pub glint_count: u32,
    pub skin_keys: Arc<Vec<u64>>,
}

/// Versioned GPU-instanced particle payload attached to [`FrameExtras::gpu_particles`].
///
/// Built ONLY on 20 TPS particle/world updates; steady-state frames hit the GPU resident SSBO
/// with ZERO per-frame CPU particle iteration and ZERO per-frame vertex uploads!
#[derive(Clone, Debug)]
pub struct GpuParticleFrame {
    pub version: u64,
    pub instances: Arc<Vec<GpuParticleInstance>>,
    /// `[terrain, sheet, item, explosion, footstep]` => `(first_instance, count)`
    pub layer_ranges: [(u32, u32); 5],
    pub cam_right: [f32; 3],
    pub cam_up: [f32; 3],
    pub partial_ticks: f32,
}

#[derive(Default)]
pub struct FrameExtras {
    /// If `Some`, overrides the player/eye camera position and optionally yaw/pitch
    /// (in Minecraft 1.8.9 degrees: `(yaw_deg, pitch_deg)`).
    pub camera_override: Option<([f64; 3], Option<(f32, f32)>)>,
    /// Optional render-only camera pose `(pos, mc_yaw_deg, mc_pitch_deg)` used for F5
    /// third-person views without mutating the player's true mouse-look angles.
    pub render_camera_override: Option<([f64; 3], f32, f32)>,
    /// Optional dynamic vertical FOV in degrees (from `camera_fx` sprint/bow/water modifier).
    pub fov_override_deg: Option<f32>,
    /// Optional view-space FX matrix (`hurt_camera * view_bobbing * nausea_wobble`) left-multiplied onto world view.
    pub view_fx_matrix: Option<Mat4>,
    /// Optional first-person hand FX matrix (`hurt_camera * view_bobbing`, WITHOUT `nausea_wobble`,
    /// matching `EntityRenderer.renderHand` lines 651-662). Falls back to `view_fx_matrix` when `None`.
    pub hand_fx_matrix: Option<Mat4>,
    /// Optional fog override `(rgb, fog_start, fog_end)` for underwater / lava / blindness.
    pub fog_override: Option<([f32; 3], f32, f32)>,
    /// Highlighted block for the 1.8.9 wireframe selection box.
    pub selected_block: Option<BlockPos>,
    /// Exact world-space AABB `[min_x, min_y, min_z, max_x, max_y, max_z]` for the targeted block
    /// (used for slabs, chests, doors, torches, fences, stairs).
    pub selected_block_bounds: Option<[f32; 6]>,
    /// Unlit colored triangles rendered in the sky backdrop (stars; behind terrain).
    pub sky_backdrop_verts: Vec<LineVertex>,
    pub sky_backdrop_indices: Vec<u32>,
    /// Textured celestial Sun quad (`sun.png`, behind terrain, additive glow).
    pub sun_verts: Vec<ParticleVertex>,
    pub sun_indices: Vec<u32>,
    /// Textured celestial Moon quad (`moon_phases.png` 4×2 phase UV, behind terrain).
    pub moon_verts: Vec<ParticleVertex>,
    pub moon_indices: Vec<u32>,
    /// Textured 3D scrolling clouds (`clouds.png`, depth-tested).
    pub cloud_verts: Vec<ParticleVertex>,
    pub cloud_indices: Vec<u32>,
    /// Textured animated rain strips (`rain.png`, depth-tested).
    pub weather_verts: Vec<ParticleVertex>,
    pub weather_indices: Vec<u32>,
    /// Textured animated snow strips (`snow.png`, depth-tested, rendered with `snow_bg` in Pass 2b/2c).
    pub snow_verts: Vec<ParticleVertex>,
    pub snow_indices: Vec<u32>,
    /// Textured End dimension skybox cube (`end_sky.png`, tiled 16×16, rendered with `end_sky_bg` in Pass 0).
    pub end_sky_verts: Vec<ParticleVertex>,
    pub end_sky_indices: Vec<u32>,
    /// Optional live VSync toggle (`Some(true)` -> `PresentMode::Fifo`, `Some(false)` -> uncapped).
    pub vsync: Option<bool>,
    /// Optional GUI scale setting (`0` = Auto, `1..=3` = Small/Normal/Large) so HUD hotbar matches screens.
    pub gui_scale: Option<u8>,
    /// Unlit translucent world-space triangles (entity drop shadows, etc.; depth-tested).
    pub sky_world_verts: Vec<LineVertex>,
    pub sky_world_indices: Vec<u32>,
    /// 3D entity geometry batches grouped by vanilla 1.8.9 mob skin texture.
    pub entity_batches: Vec<(MobTextureKey, Vec<EntityVertex>, Vec<u32>)>,
    /// Extra 3D entity batches (armor layers, 3D dropped items, paintings, beacon beam, enchanting book).
    pub extra_entity_batches: Vec<(ExtraEntityTexture, Vec<EntityVertex>, Vec<u32>)>,
    /// View-space first-person right arm or 3D held block/item geometry rendered with cleared depth.
    pub first_person_verts: Vec<EntityVertex>,
    pub first_person_indices: Vec<u32>,
    /// Texture sheet to bind for Pass 5 (`None` defaults to `HeldItemTextureKind::SteveArm`).
    pub first_person_texture: Option<HeldItemTextureKind>,
    /// Alpha-blend the primary held block in Pass 5 without writing depth.
    pub first_person_translucent: bool,
    /// When `true`, renders the authentic dual-pass purple `#8040CC` enchantment glint over Pass 5.
    pub first_person_glint: bool,
    pub glint_style: Option<crate::glint_and_fb_capture::GlintStyle>,
    /// Active block-breaking crack overlays `(block_pos, stage 0..=9)`.
    pub block_cracks: Vec<(BlockPos, u8)>,
    /// Camera-facing 3D block-debris particle billboard geometry (block-atlas UVs).
    pub particle_verts: Vec<ParticleVertex>,
    pub particle_indices: Vec<u32>,
    /// Camera-facing 3D vanilla `S2A` particle billboard geometry (`particles.png` UVs).
    pub particle_sheet_verts: Vec<ParticleVertex>,
    pub particle_sheet_indices: Vec<u32>,
    /// Dynamic 1.8.9 Overworld day/night sky and horizon fog colors.
    pub sky: Option<SkyColors>,
    /// 1-to-1 vanilla 1.8.9 HUD state to draw this frame.
    pub hud: Option<VanillaHudState>,
    /// HUD overlays (Tab player list, Titles/ActionBar, BossBar, fire/water/hurt tints).
    pub overlay_batches: Option<ScreenDrawBatches>,
    /// When `true`, unlocks & shows the OS cursor and disables world movement/mouse-look.
    pub screen_open: bool,
    /// Interactive GUI screen draw batches rendered on top of the vanilla HUD.
    pub screen_batches: Option<ScreenDrawBatches>,
    /// Extra world-space debug lines (`F3+B` entity hitboxes, eye vectors, chunk borders).
    pub debug_line_verts: Vec<LineVertex>,
    /// Live GPU sub-rect updates `(x_px, y_px, tile_size, rgba)` for animated block flipbooks.
    pub atlas_tile_updates: Vec<(u32, u32, u32, Vec<u8>)>,
    /// Live GPU sub-rect updates `(x_px, y_px, tile_size, rgba)` for animated item flipbooks (compass/clock).
    pub item_atlas_tile_updates: Vec<(u32, u32, u32, Vec<u8>)>,
    /// Translucent 3D WorldBorder forcefield mesh (`S44`).
    pub world_border_verts: Vec<ParticleVertex>,
    pub world_border_indices: Vec<u32>,
    /// Optional vanilla 1.8.9 mouse sensitivity (`0.0..=1.0`, default `0.5` = 100%).
    pub mouse_sensitivity: Option<f32>,
    /// Optional 3D Inventory Player Paper Doll rendered inside the inventory preview box.
    pub paper_doll: Option<PaperDollRender>,
    /// Zero-copy shared Paper Doll payload `(render, skin_override, lit_batches)` from the
    /// client's exact-equality cache, avoiding per-frame deep Vec cloning on steady inventory frames.
    pub paper_doll_shared:
        Option<std::sync::Arc<(PaperDollRender, Option<EntityBatchTexture>, Vec<LitEntityBatch>)>>,
    /// Optional cinematic smooth camera toggle (`MouseFilter`).
    pub smooth_camera: bool,
    /// When `true`, negates vertical mouse delta BEFORE clamping camera pitch (`invertYMouse`).
    pub invert_y_mouse: bool,
    /// When `true`, captures the GPU framebuffer to `screenshots/YYYY-MM-DD_HH.MM.SS.png`.
    pub take_screenshot: bool,
    /// Optional explicit output PNG path when `take_screenshot` is `true` (used by `--capture-shots`).
    pub screenshot_path: Option<std::path::PathBuf>,
    /// A one-shot reply to the session that requested F2. Only sent after the PNG write.
    pub screenshot_reply: Option<std::sync::mpsc::Sender<Result<std::path::PathBuf, String>>>,
    /// When `true`, forces all loaded chunks to re-mesh (`F3+A`).
    pub reload_all_chunks: bool,
    /// New session or dimension. Discard old GPU and worker state before new mesh uploads.
    pub world_changed: bool,
    /// When `true`, toggles window borderless fullscreen (`F11`).
    pub toggle_fullscreen: bool,
    /// When `true`, cleanly exits the window event loop (e.g. clicking "Disconnect" in Pause menu).
    pub quit_requested: bool,
    /// Optional `128×128×4` RGBA pixel update for `ExtraEntityTexture::FilledMap`.
    pub filled_map_rgba: Option<Vec<u8>>,
    /// Optional `64×64×4` RGBA pixel update for `ExtraEntityTexture::DynamicBanner`.
    pub banner_rgba: Option<Vec<u8>>,
    /// Optional `64×64×4` RGBA pixel update for `ExtraEntityTexture::CustomPlayerSkin`.
    pub custom_skin_rgba: Option<Vec<u8>>,
    /// Active spectator mob-vision fullscreen post-tint filter rendered in Pass 6.
    pub spectator_vision: SpectatorVisionMode,
    /// Optional runtime resource pack stack paths (highest priority first) to hot-reload
    /// `BlockAtlas` + `ItemAtlas`, update GPU textures & `ChunkMeshWorker`, and re-mesh all chunks.
    pub reload_resource_packs: Option<Vec<std::path::PathBuf>>,
    /// Optional live keybind overrides applied immediately to the viewer event loop.
    pub keybind_overrides: Option<LiveKeyBindings>,
    /// Optional UTF-8 text to write to the OS clipboard (triggered by `Ctrl+C` in screens).
    pub set_clipboard: Option<String>,
    /// Additive starfield triangles rendered AFTER Sun & Moon with `GL_SRC_ALPHA, GL_ONE`
    /// matching vanilla `RenderGlobal.renderSky`.
    pub starfield_verts: Vec<LineVertex>,
    pub starfield_indices: Vec<u32>,
    /// Per-entity-lit 3D batches (with per-entity `(block_light, sky_light)`, fullbright/unshaded,
    /// translucent pass routing, and cached per-player skin / per-banner / cape textures).
    pub lit_entity_batches: Vec<LitEntityBatch>,
    /// Camera-facing 3D item-atlas particle billboard geometry (`ItemCrack`/`Snowball`/`Slime`/`Barrier`).
    pub particle_item_verts: Vec<ParticleVertex>,
    pub particle_item_indices: Vec<u32>,
    /// Optional explicit [`ExtraEntityTexture`] override for Pass 5 (e.g. `FilledMap`, `MapBackground`,
    /// or `Alex`), taking precedence over `first_person_texture` when `Some`.
    pub first_person_extra_texture: Option<ExtraEntityTexture>,
    /// Optional secondary Pass 5 view-space batches (e.g. dual arms + map canvas for `FilledMap`).
    pub first_person_extra_batches: Vec<(ExtraEntityTexture, Vec<EntityVertex>, Vec<u32>)>,
    /// Optional `64×32×4` RGBA pixel update for `ExtraEntityTexture::CustomCape` (separate from skin!).
    pub custom_cape_rgba: Option<Vec<u8>>,
    /// Per-player `64×64×4` RGBA skin uploads keyed by hash/ID (cached up to 64 GPU bind groups).
    pub keyed_skin_uploads: Vec<(u64, Vec<u8>)>,
    /// Per-banner `64×64×4` RGBA banner uploads keyed by pattern hash (cached up to 64 GPU bind groups).
    pub keyed_banner_uploads: Vec<(u64, Vec<u8>)>,
    pub head_tile_uploads: Vec<(u32, Vec<u8>)>,
    /// Per-map `128×128×4` RGBA filled map uploads keyed by vanilla map ID (cached up to 64 GPU bind groups).
    pub keyed_map_uploads: Vec<(i32, Vec<u8>)>,
    /// Per-player `64×32×4` RGBA cape uploads keyed by hash/ID (cached up to 64 GPU bind groups).
    pub keyed_cape_uploads: Vec<(u64, Vec<u8>)>,
    /// Per-icon `(key, width, height, rgba)` 2D UI icon uploads for `ScreenTexture::DynamicUiIcon(key)`
    /// (real `pack.png` thumbnails and Multiplayer 64×64 server favicons; cached up to 64 GPU bind groups).
    pub keyed_ui_icon_uploads: Vec<(u64, u32, u32, Vec<u8>)>,
    /// Optional vanilla map ID bound for Pass 5 first-person `ExtraEntityTexture::FilledMap` draws
    /// (resolved from `GpuState::map_cache` so held maps never clash with Item Frame maps).
    pub first_person_map_id: Option<i32>,
    /// Optional extra [`LitEntityBatch`] layers (e.g. enchanted worn armor or held items) rendered in
    /// Pass 6b inside the Inventory Paper Doll viewport, including 3D enchantment glint overlays.
    pub paper_doll_lit_batches: Vec<LitEntityBatch>,
    /// Optional pre-HUD screen batches (fullscreen fire/water/hurt/nausea tints + 3D nametags)
    /// rendered BEFORE `hud` in Pass 6.
    pub pre_hud_batches: Option<ScreenDrawBatches>,
    /// Optional post-paper-doll screen batches (cursor dragged item + hover tooltip)
    /// rendered AFTER Pass 6b (`inventory-paper-doll-pass`) so they always appear on top of the paper doll.
    pub post_doll_batches: Option<ScreenDrawBatches>,
    /// Optional graphics toggle for Fancy vs Fast leaves (`BlockLeavesBase.shouldSideBeRendered`).
    pub fancy_leaves: Option<bool>,
    /// Optional graphics toggle for Smooth Lighting / vertex Ambient Occlusion (`options.ao`).
    pub ao_enabled: Option<bool>,
    /// Optional `GL_EXP` exponential fog density (`0.0` = linear fog; `> 0.0` = `1 - exp(-density * dist)`
    /// for Water `0.1 / 0.01` and Lava `2.0`).
    pub fog_density: f32,
    /// Textured entity ground drop-shadow quads (`textures/misc/shadow.png`, rendered with
    /// `shadow_pipeline` using `SRC_ALPHA, ONE_MINUS_SRC_ALPHA`, `depth_write = false`, bias `(-3, -3)`).
    pub shadow_verts: Vec<ParticleVertex>,
    pub shadow_indices: Vec<u32>,
    /// Camera-facing 3D large explosion particle billboards (`textures/entity/explosion.png`, Pass 2b).
    pub particle_explosion_verts: Vec<ParticleVertex>,
    pub particle_explosion_indices: Vec<u32>,
    /// Ground-aligned footstep particle quads (`textures/particle/footprint.png`, Pass 2b).
    pub particle_footstep_verts: Vec<ParticleVertex>,
    pub particle_footstep_indices: Vec<u32>,
    /// Pass 5 `ItemRenderer.renderFireInFirstPerson`: renders 2 angled `fire_layer_1` quads at `z = -0.5`.
    pub first_person_fire: bool,
    pub exclusive_fullscreen: bool,
    pub world_blur: u32,
    /// Previous world contribution for temporal blur. Zero seeds a fresh history.
    pub motion_retention: Option<f32>,
    pub grade_extra: u32,
    /// Physical pixel rectangles (x, y, width, height, radius) for world-only blur.
    pub hud_blurs: Vec<[u32;5]>,
    pub panorama: Option<Arc<valkyria_assets::RgbaTexture>>,
    pub cinematic_atlas: Option<Arc<valkyria_assets::RgbaTexture>>,
    pub lake_map: Option<Arc<valkyria_assets::RgbaTexture>>,
    /// Nightfall lamp strength, flame displacement and two distant light intensities.
    pub cinematic_lights: Option<[f32;4]>,
    pub fire_height: Option<f32>,
    /// Pass 5 `ItemRenderer.renderWaterOverlayTexture`: renders scrolling `underwater.png` at `alpha = 0.5`.
    pub first_person_underwater: bool,
    /// Pass 5 `ItemRenderer.renderBlockInHand`: suffocating-in-block `[u0, v0, u1, v1]` block-atlas quad.
    pub first_person_suffocate_uv: Option<[f32; 4]>,
    /// Camera `(yaw_deg, pitch_deg)` used to scroll `first_person_underwater` UVs.
    pub first_person_cam_yaw_pitch: [f32; 2],
    /// Player light brightness (`0.0..=1.0`, `0.0` defaults to `1.0`) for `first_person_underwater`.
    pub first_person_brightness: f32,
    /// Optional first-person hand FOV override in degrees (`None` defaults to vanilla `70.0°`,
    /// or `60.0°` when `first_person_underwater` is `true`).
    pub first_person_fov_deg: Option<f32>,
    /// Optional 3D Enchanting Table `ModelBook` rendered in Pass 6b (`GuiEnchantment.java:81-137`),
    /// after the GUI background (`screen_batches`) and before dragged cursor items/tooltips (`post_doll_batches`).
    pub gui_3d_book: Option<Gui3dBookRender>,
    /// Optional vanilla 1.8.9 block atlas mipmap level setting (`0..=4`; `0` = OFF -> 1 level,
    /// `4` = max -> 5 levels = `1 + mipmap_levels.min(4)`). Rebuilds block atlas mipmaps live on change.
    pub mipmap_levels: Option<u32>,
    /// Optional framerate cap (`None` or `Some(0)` or `>= 260` = Unlimited; `1..260` paces frame end
    /// cleanly using `Instant` without stalling VSync).
    pub max_fps: Option<u32>,
    /// When `true`, skips rendering 3D clouds in Pass 2a & Pass 2c (`options.clouds == OFF`).
    pub clouds_off: bool,
    /// Optional graphics toggle for vanilla 1.8.9 `useBlockAlternatives` (`None` defaults to `true`).
    pub block_alternatives: Option<bool>,
    /// Active vanilla 1.8.9 locale code (e.g. `"en_US"`, `"it_IT"`) preserved across mid-game
    /// resource pack hot-reloads (`None` defaults to `"en_US"`).
    pub active_lang: Option<String>,
    /// When `Some(timer_ticks)`, renders the vanilla 1.8.9 `GuiMainMenu` rotating 3D skybox panorama
    /// (`panorama_0.png`..`panorama_5.png`) in Pass 0 behind the title screen UI.
    pub main_menu_panorama_timer: Option<f32>,
    /// Post-celestial lower void hemisphere (`RenderGlobal.java:1126-1180`, `glSkyList2` &
    /// sub-horizon black void curtain), drawn with `sky_backdrop_pipeline` AFTER Sun, Moon, and
    /// Starfield (and BEFORE terrain/entities) so celestials are cleanly clipped at `world.getHorizon()`.
    pub sky_void_verts: Vec<ParticleVertex>,
    pub sky_void_indices: Vec<u32>,
    /// Optional explicit skin texture override for `PaperDollRender::verts` in Pass 6b
    /// (`None` defaults to `EntityBatchTexture::Mob(MobTextureKey::Steve)`, allowing Alex or
    /// `CachedPlayerSkin` / `CustomPlayerSkin` without breaking `PaperDollRender` callers).
    pub paper_doll_skin: Option<EntityBatchTexture>,
    /// Non-zero version key for GPU-cached local-grid 3D Fancy Clouds (`0` = legacy per-frame upload).
    /// When unchanged from the previous frame, `cloud_verts`/`cloud_indices` may be empty and the
    /// GPU reuses its resident vertex/index buffers translated by `cloud_offset` & tinted by `cloud_tint_rgb`.
    pub cloud_mesh_version: u64,
    /// Smooth world-space translation applied in the cloud vertex shader when `cloud_mesh_version != 0`.
    pub cloud_offset: [f32; 3],
    /// Time-of-day / rain RGB tint multiplied in `fs_clouds_fogged` when `cloud_mesh_version != 0`.
    pub cloud_tint_rgb: [f32; 3],
    /// GPU-resident static vanilla 1.8.9 starfield parameters `(celestial_angle, star_brightness)`.
    /// When `Some` and `starfield_verts` is empty, renders all 1,500 stars from the static GPU VBO
    /// with zero per-frame CPU vertex generation or PCIe uploads.
    pub gpu_starfield: Option<(f32, f32)>,
    /// GPU-projected retained 3D world nametags & holograms (`nametag.wgsl`), rendered at the end
    /// of `world-3d-pass` (after entities/selection wireframe, before first-person arm & HUD) so
    /// 200+ lobby nametags stay resident on GPU and never force HUD repacking!
    pub gpu_nametags: Option<GpuNametagFrame>,
    /// Versioned GPU-instanced particles (`particle_inst.wgsl`) expanded in hardware from a
    /// 20 TPS retained SSBO (zero per-frame CPU billboard rebuilds or vertex uploads!).
    pub gpu_particles: Option<GpuParticleFrame>,
    /// Versioned GPU-retained static TileEntity lit meshes (Signs, Banners, Double Chests)
    /// staying resident on GPU across frames (zero per-frame CPU memcpy or PCIe upload!).
    pub retained_lit_entities: Option<RetainedLitEntityPack>,
    /// Versioned GPU-retained static TileEntity `GpuEntityBoxInstance`s (Chests, Sign boards,
    /// Skulls) staying resident on GPU across frames (zero per-frame CPU memcpy or PCIe upload!).
    pub retained_entity_boxes: Option<RetainedEntityBoxPack>,
    /// Opaque GPU-instanced `ModelBox` entity cuboids (remote/local Players, Armor Stands, and
    /// non-enchanted Worn Armor) rendered in ONE SINGLE `pass.draw(0..36, 0..N)` call in Pass 3!
    pub gpu_entity_boxes: Vec<GpuEntityBoxInstance>,
    /// Enchanted GPU-instanced `ModelBox` worn armor cuboids rendered in the SAME opaque Pass 3
    /// draw plus ONE SINGLE `entity_box_glint_pipeline` (`CompareFunction::Equal`) glint draw!
    pub gpu_entity_glint_boxes: Vec<GpuEntityBoxInstance>,
    /// Translucent GPU-instanced `ModelBox` entity cuboids (invisible teammates / Spectators at
    /// `0.15` alpha) rendered in ONE SINGLE `pass.draw(0..36, opaque..total)` call in Pass 3b!
    pub gpu_entity_translucent_boxes: Vec<GpuEntityBoxInstance>,
    /// Deduplicated per-frame table of remote player skin keys referenced by
    /// `entity_box_layers::encode_remote_skin(idx, fallback_alex)`.
    pub gpu_entity_skin_keys: Vec<u64>,
    /// Deduplicated per-frame block-state UV & bounds palette for GPU-instanced dropped blocks.
    pub gpu_dropped_block_uvs: Vec<GpuDroppedBlockUvSet>,
    /// Plain GPU-instanced dropped 3D block copies rendered in ONE draw call in Pass 3!
    pub gpu_dropped_blocks: Vec<GpuDroppedBlockInstance>,
    /// Enchanted GPU-instanced dropped 3D block copies rendered in the SAME Pass 3 draw + 1 glint draw!
    pub gpu_dropped_block_glint: Vec<GpuDroppedBlockInstance>,
    /// Shared immutable snapshot of persistent local-space extruded 2D item sprite meshes (atomic
    /// refcount bump per frame; renderer incrementally appends only newly encountered mesh IDs!).
    pub gpu_extruded_mesh_snapshot: Option<std::sync::Arc<GpuExtrudedMeshSnapshot>>,
    /// Per-sprite instanced draw calls referencing `gpu_extruded_instances` and `gpu_extruded_mesh_snapshot`.
    pub gpu_extruded_draws: Vec<GpuExtrudedItemDraw>,
    /// Contiguous 96-byte GPU instance buffer for all held & dropped flat extruded 2D items.
    pub gpu_extruded_instances: Vec<GpuExtrudedItemInstance>,
    /// Optional lightweight per-frame CPU breakdown for `.local/perf_capture.log`.
    pub perf_cpu: Option<LiveCpuPerfSample>,
    /// Optional version-cached `VanillaHudState` `(version, state)` (when `Some`, overrides `hud`
    /// and skips deep `VanillaHudState` equality/cloning in `GpuState` for O(1) cache hits!).
    pub hud_cached: Option<(u64, std::sync::Arc<VanillaHudState>)>,
    /// Optional version-cached `overlay_batches` `(version, batches)` (when `Some` and
    /// `screen_batches.is_none()`, skips `pack_ui_batches_full` and `ui_vbuf/ibuf` GPU upload!).
    pub overlay_cached: Option<(u64, std::sync::Arc<ScreenDrawBatches>)>,
    /// Optional version-cached `screen_batches` `(version, batches)` (e.g. open Inventory screen:
    /// skips `ScreenDrawBatches::clone()`, `pack_ui_batches_full`, and steady-state GPU uploads!).
    pub screen_batches_cached: Option<(u64, std::sync::Arc<ScreenDrawBatches>)>,
    /// Internal recycled `(Vec<EntityVertex>, Vec<u32>)` pool carried across frames by
    /// `FrameExtras::clear_for_reuse` so `LitEntityBatch` building avoids per-entity heap churn.
    #[doc(hidden)]
    pub recycled_entity_bufs: Vec<(Vec<EntityVertex>, Vec<u32>)>,
    /// Live OptiFine / Iris per-frame shader uniform state (populated ONLY when a shaderpack is
    /// active; `None` when `Shaders: OFF` for 0.00 µs vanilla hot-path overhead!).
    pub shader_state: Option<shaderpack::vk_pipeline::ShaderFrameState>,
    /// One-shot live OptiFine / Iris shaderpack load/switch/disable request from the client UI
    /// (`Some(Some(pack))` installs/hot-reloads a compiled pack; `Some(None)` disables shaders).
    pub set_shader_pack: Option<Option<std::sync::Arc<shaderpack::CompiledShaderPack>>>,
    /// World-only FXAA 3.11 anti-aliasing on 3D geometry before Pass 4b Nametags / Pass 5 Hand /
    /// Pass 6 HUD (`false` by default in `FrameExtras::default()` so existing pixel-exact tests
    /// stay untouched; enabled in live gameplay when Shaders are OFF!).
    pub anti_aliasing: bool,
    /// Depth-aware title scene resolve before drawing menu widgets.
    pub menu_focus: bool,
    /// Sub-tick interpolation fraction (`0.0..1.0`) for GPU-animated world dropped items.
    pub partial_ticks: f32,
}

impl FrameExtras {
    /// Reset every field to its `Default` state while preserving heap capacity on all `Vec`
    /// fields (and recycling drained `lit_entity_batches` buffers into `recycled_entity_bufs`).
    ///
    /// Uses exhaustive destructuring so adding a field to [`FrameExtras`] can never silently leak
    /// stale state across frames.
    pub fn clear_for_reuse(&mut self) {
        let Self {
            camera_override,
            render_camera_override,
            fov_override_deg,
            view_fx_matrix,
            hand_fx_matrix,
            fog_override,
            selected_block,
            selected_block_bounds,
            sky_backdrop_verts,
            sky_backdrop_indices,
            sun_verts,
            sun_indices,
            moon_verts,
            moon_indices,
            cloud_verts,
            cloud_indices,
            weather_verts,
            weather_indices,
            snow_verts,
            snow_indices,
            end_sky_verts,
            end_sky_indices,
            vsync,
            gui_scale,
            sky_world_verts,
            sky_world_indices,
            entity_batches,
            extra_entity_batches,
            first_person_verts,
            first_person_indices,
            first_person_texture,
            first_person_translucent,
            first_person_glint,
            glint_style,
            block_cracks,
            particle_verts,
            particle_indices,
            particle_sheet_verts,
            particle_sheet_indices,
            sky,
            hud,
            overlay_batches,
            screen_open,
            screen_batches,
            debug_line_verts,
            atlas_tile_updates,
            item_atlas_tile_updates,
            world_border_verts,
            world_border_indices,
            mouse_sensitivity,
            paper_doll,
            paper_doll_shared,
            smooth_camera,
            invert_y_mouse,
            take_screenshot,
            screenshot_path,
            screenshot_reply,
            reload_all_chunks,
            world_changed,
            toggle_fullscreen,
            quit_requested,
            filled_map_rgba,
            banner_rgba,
            custom_skin_rgba,
            spectator_vision,
            reload_resource_packs,
            keybind_overrides,
            set_clipboard,
            starfield_verts,
            starfield_indices,
            lit_entity_batches,
            particle_item_verts,
            particle_item_indices,
            first_person_extra_texture,
            first_person_extra_batches,
            custom_cape_rgba,
            keyed_skin_uploads,
            keyed_banner_uploads,
            head_tile_uploads,
            keyed_map_uploads,
            keyed_cape_uploads,
            keyed_ui_icon_uploads,
            first_person_map_id,
            paper_doll_lit_batches,
            pre_hud_batches,
            post_doll_batches,
            fancy_leaves,
            ao_enabled,
            fog_density,
            shadow_verts,
            shadow_indices,
            particle_explosion_verts,
            particle_explosion_indices,
            particle_footstep_verts,
            particle_footstep_indices,
            first_person_fire,
            exclusive_fullscreen,
            world_blur, motion_retention, grade_extra, hud_blurs,
            panorama,
            cinematic_atlas,
            lake_map,
            cinematic_lights,
            fire_height,
            first_person_underwater,
            first_person_suffocate_uv,
            first_person_cam_yaw_pitch,
            first_person_brightness,
            first_person_fov_deg,
            gui_3d_book,
            mipmap_levels,
            max_fps,
            clouds_off,
            block_alternatives,
            active_lang,
            main_menu_panorama_timer,
            sky_void_verts,
            sky_void_indices,
            paper_doll_skin,
            cloud_mesh_version,
            cloud_offset,
            cloud_tint_rgb,
            gpu_starfield,
            gpu_nametags,
            gpu_particles,
            retained_lit_entities,
            retained_entity_boxes,
            gpu_entity_boxes,
            gpu_entity_glint_boxes,
            gpu_entity_translucent_boxes,
            gpu_entity_skin_keys,
            gpu_dropped_block_uvs,
            gpu_dropped_blocks,
            gpu_dropped_block_glint,
            gpu_extruded_mesh_snapshot,
            gpu_extruded_draws,
            gpu_extruded_instances,
            perf_cpu,
            hud_cached,
            overlay_cached,
            screen_batches_cached,
            recycled_entity_bufs,
            shader_state,
            set_shader_pack,
            anti_aliasing,
            menu_focus,
            partial_ticks,
        } = self;

        *camera_override = None;
        *render_camera_override = None;
        *fov_override_deg = None;
        *view_fx_matrix = None;
        *hand_fx_matrix = None;
        *fog_override = None;
        *selected_block = None;
        *selected_block_bounds = None;
        sky_backdrop_verts.clear();
        sky_backdrop_indices.clear();
        sun_verts.clear();
        sun_indices.clear();
        moon_verts.clear();
        moon_indices.clear();
        cloud_verts.clear();
        cloud_indices.clear();
        weather_verts.clear();
        weather_indices.clear();
        snow_verts.clear();
        snow_indices.clear();
        end_sky_verts.clear();
        end_sky_indices.clear();
        *vsync = None;
        *gui_scale = None;
        sky_world_verts.clear();
        sky_world_indices.clear();
        entity_batches.clear();
        extra_entity_batches.clear();
        first_person_verts.clear();
        first_person_indices.clear();
        *first_person_texture = None;
        *first_person_translucent = false;
        *first_person_glint = false;
        *glint_style = None;
        block_cracks.clear();
        particle_verts.clear();
        particle_indices.clear();
        particle_sheet_verts.clear();
        particle_sheet_indices.clear();
        *sky = None;
        *hud = None;
        *overlay_batches = None;
        *screen_open = false;
        *screen_batches = None;
        debug_line_verts.clear();
        atlas_tile_updates.clear();
        item_atlas_tile_updates.clear();
        world_border_verts.clear();
        world_border_indices.clear();
        *mouse_sensitivity = None;
        *paper_doll = None;
        *paper_doll_shared = None;
        *smooth_camera = false;
        *invert_y_mouse = false;
        *take_screenshot = false;
        *screenshot_path = None;
        *screenshot_reply = None;
        *reload_all_chunks = false;
        *world_changed = false;
        *toggle_fullscreen = false;
        *quit_requested = false;
        *filled_map_rgba = None;
        *banner_rgba = None;
        *custom_skin_rgba = None;
        *spectator_vision = SpectatorVisionMode::None;
        *reload_resource_packs = None;
        *keybind_overrides = None;
        *set_clipboard = None;
        starfield_verts.clear();
        starfield_indices.clear();
        for mut batch in lit_entity_batches.drain(..) {
            if recycled_entity_bufs.len() < 128
                && (batch.verts.capacity() > 0 || batch.indices.capacity() > 0)
                && batch.verts.capacity() <= 8192
                && batch.indices.capacity() <= 16384
            {
                batch.verts.clear();
                batch.indices.clear();
                recycled_entity_bufs.push((batch.verts, batch.indices));
            }
        }
        particle_item_verts.clear();
        particle_item_indices.clear();
        *first_person_extra_texture = None;
        first_person_extra_batches.clear();
        *custom_cape_rgba = None;
        keyed_skin_uploads.clear();
        keyed_banner_uploads.clear();
        head_tile_uploads.clear();
        keyed_map_uploads.clear();
        keyed_cape_uploads.clear();
        keyed_ui_icon_uploads.clear();
        *first_person_map_id = None;
        paper_doll_lit_batches.clear();
        *pre_hud_batches = None;
        *post_doll_batches = None;
        *fancy_leaves = None;
        *ao_enabled = None;
        *fog_density = 0.0;
        shadow_verts.clear();
        shadow_indices.clear();
        particle_explosion_verts.clear();
        particle_explosion_indices.clear();
        particle_footstep_verts.clear();
        particle_footstep_indices.clear();
        *first_person_fire = false;
        *exclusive_fullscreen = false;
        *world_blur = 0;
        *motion_retention = None;
        *grade_extra=0;
        hud_blurs.clear();
        *panorama = None;
        *cinematic_atlas = None;
        *lake_map = None;
        *cinematic_lights = None;
        *fire_height = None;
        *first_person_underwater = false;
        *first_person_suffocate_uv = None;
        *first_person_cam_yaw_pitch = [0.0; 2];
        *first_person_brightness = 0.0;
        *first_person_fov_deg = None;
        *gui_3d_book = None;
        *mipmap_levels = None;
        *max_fps = None;
        *clouds_off = false;
        *block_alternatives = None;
        *active_lang = None;
        *main_menu_panorama_timer = None;
        sky_void_verts.clear();
        sky_void_indices.clear();
        *paper_doll_skin = None;
        *cloud_mesh_version = 0;
        *cloud_offset = [0.0; 3];
        *cloud_tint_rgb = [0.0; 3];
        *gpu_starfield = None;
        *gpu_nametags = None;
        *gpu_particles = None;
        *retained_lit_entities = None;
        *retained_entity_boxes = None;
        gpu_entity_boxes.clear();
        gpu_entity_glint_boxes.clear();
        gpu_entity_translucent_boxes.clear();
        gpu_entity_skin_keys.clear();
        gpu_dropped_block_uvs.clear();
        gpu_dropped_blocks.clear();
        gpu_dropped_block_glint.clear();
        *gpu_extruded_mesh_snapshot = None;
        gpu_extruded_draws.clear();
        gpu_extruded_instances.clear();
        *perf_cpu = None;
        *hud_cached = None;
        *overlay_cached = None;
        *screen_batches_cached = None;
        *shader_state = None;
        *set_shader_pack = None;
        *anti_aliasing = false;
        *menu_focus = false;
        *partial_ticks = 0.0;
    }

    #[inline]
    pub(crate) fn effective_paper_doll(
        &self,
    ) -> Option<(&PaperDollRender, Option<EntityBatchTexture>, &[LitEntityBatch])> {
        if let Some(ref shared) = self.paper_doll_shared {
            Some((&shared.0, shared.1, shared.2.as_slice()))
        } else {
            self.paper_doll
                .as_ref()
                .map(|pd| (pd, self.paper_doll_skin, self.paper_doll_lit_batches.as_slice()))
        }
    }

    #[inline]
    pub(crate) fn effective_paper_doll_lit_batches(&self) -> &[LitEntityBatch] {
        if let Some(ref shared) = self.paper_doll_shared {
            shared.2.as_slice()
        } else {
            self.paper_doll_lit_batches.as_slice()
        }
    }
}

#[inline]
pub(crate) fn str_has_obf_code(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i + 2 < bytes.len() {
        // UTF-8 for `§` (`U+00A7`) is `[0xC2, 0xA7]`.
        if bytes[i] == 0xC2 && bytes[i + 1] == 0xA7 {
            let next = bytes[i + 2];
            if next == b'k' || next == b'K' {
                return true;
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    false
}

#[inline]
pub(crate) fn hud_state_has_obfuscation(hud: &VanillaHudState) -> bool {
    if str_has_obf_code(&hud.scoreboard.title) {
        return true;
    }
    if hud.scoreboard.lines.iter().any(|l| str_has_obf_code(l)) {
        return true;
    }
    if hud.boss_name.as_deref().is_some_and(str_has_obf_code) {
        return true;
    }
    if hud.held_item_name.as_deref().is_some_and(str_has_obf_code) {
        return true;
    }
    hud.chat_lines.iter().any(|c| str_has_obf_code(&c.text))
}

#[inline]
pub(crate) fn hud_state_needs_update_counter(hud: &VanillaHudState) -> bool {
    if !hud.show_survival_bars {
        return false;
    }
    let health_int = if hud.health.is_finite() {
        hud.health.clamp(0.0, hud.max_health.max(1.0)).ceil() as i32
    } else {
        0
    };
    health_int <= 4
        || hud.is_regenerating
        || (!hud.riding_vehicle
            && hud.mount_health.is_none()
            && hud.food_saturation.is_finite()
            && hud.food_saturation <= 0.0)
}

/// Live-world gameplay/network controller driven by [`run_viewer_live`].
pub trait LiveController {
    /// Called each frame before chunk meshing/upload and GPU rendering.
    ///
    /// Pump network packets, step physics/gameplay, update `world`, and return [`FrameExtras`]
    /// with optional camera override, targeted block wireframe, 3D entity geometry, and HUD state.
    fn update(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
    ) -> FrameExtras;

    /// Zero-allocation in-place variant of [`Self::update`] reusing a recycled [`FrameExtras`]
    /// whose `Vec` capacities stay warm across frames. Defaults to delegating to [`Self::update`].
    fn update_into(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
        frame_extras: &mut FrameExtras,
    ) {
        *frame_extras = self.update(world, camera, input, delta_secs, fps);
    }

    /// Called once per shader request, after GPU setup and before the next update.
    fn on_shader_pack_result(&mut self, _result: shaderpack::ShaderPackUpdate) {}

    /// Nickname of the account selected at launch, independent of the current screen.
    fn account_name(&self) -> Option<&str> {
        None
    }

    /// Diagnostic details for opt-in performance logs only.
    fn perf_context(&self) -> String {
        String::new()
    }

    /// Optional per-frame vanilla 1.8.9 dynamic lightmap parameters (`EntityRenderer.updateLightmap`).
    /// Return `None` to derive automatically from `FrameExtras::sky` (`sun_brightness`) and 20 TPS
    /// torch flicker in the Overworld with default gamma (`0.5`).
    fn lightmap_params(&self) -> Option<LightmapParams> {
        None
    }

    /// Called immediately after a runtime resource-pack reload builds a unified
    /// [`valkyria_assets::reload_snapshot::ResourceReloadSnapshot`] and uploads all GPU textures.
    ///
    /// Controllers MUST swap their CPU-side `block_atlas`, `item_atlas`, `block_icon_atlas`,
    /// `FlipbookAnimator`, `I18n`, banner masks, and creative slot UV caches to the exact
    /// `Arc` handles inside `snapshot` so CPU UVs and GPU textures stay 100% synchronized.
    fn on_resources_reloaded(
        &mut self,
        _snapshot: &valkyria_assets::reload_snapshot::ResourceReloadSnapshot,
    ) {
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct RenderStats {
    pub visible_chunks: usize,
    pub total_chunks: usize,
    pub visible_tris: u64,
}
