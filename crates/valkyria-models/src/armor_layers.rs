//! Exact Minecraft 1.8.9 entity wearables and render layers:
//! - Inflated `ModelBiped` armor layers (`LayerBipedArmor` / `LayerArmorBase`)
//! - Physics-driven player cape (`LayerCape` + `EntityPlayer` chasing spring + `ModelPlayer.bipedCape`)
//! - Deterministic stuck arrows (`LayerArrow` + `RenderArrow` + `java.util.Random`)
//!
//! All dimensions, inflations, UV layouts, transforms, and PRNG sequences follow the decompiled
//! vanilla Minecraft 1.8.9 client directly:
//! - `net.minecraft.client.renderer.entity.layers.LayerBipedArmor`
//! - `net.minecraft.client.renderer.entity.layers.LayerArmorBase`
//! - `net.minecraft.client.renderer.entity.layers.LayerCape`
//! - `net.minecraft.client.renderer.entity.layers.LayerArrow`
//! - `net.minecraft.client.renderer.entity.RenderArrow`
//! - `net.minecraft.client.model.ModelBiped` & `net.minecraft.client.model.ModelPlayer`
//! - `net.minecraft.entity.player.EntityPlayer` (`chasingPosX/Y/Z`, `cameraYaw`)
//! - `net.minecraft.item.ItemArmor`

use crate::geometry::append_quad;
use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use glam::{Mat4, Vec3};

use crate::biped::{
    DEFAULT_COLOR, LIVING_ENTITY_Y_OFFSET, ModelBiped, PLAYER_RENDER_SCALE, PlayerAnimState,
    wrap_degrees,
};
use crate::box_mesh::{
    BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, GpuEntityBoxInstance, MODEL_SCALE,
    ModelBoxPart, pack_rgba8_unorm, upside_down_world_matrix,
};

// ============================================================================
// Constants
// ============================================================================

/// Armor texture sheet width in pixels (`textures/models/armor/*_layer_{1,2}.png`).
pub const ARMOR_TEX_WIDTH: f32 = 64.0;

/// Armor texture sheet height in pixels (`textures/models/armor/*_layer_{1,2}.png`).
pub const ARMOR_TEX_HEIGHT: f32 = 32.0;

/// Layer 1 armor model inflation in model pixels (`LayerBipedArmor`: `new ModelBiped(1.0F)`),
/// used for helmets, chestplates, and boots.
pub const ARMOR_LAYER_1_INFLATE: f32 = 1.0;

/// Layer 2 armor model inflation in model pixels (`LayerBipedArmor`: `new ModelBiped(0.5F)`),
/// used for leggings so they sit cleanly underneath chestplates and boots.
pub const ARMOR_LAYER_2_INFLATE: f32 = 0.5;

/// Default undyed leather armor RGB color (`#A06540` = `10511680` in `ItemArmor.getColor`).
pub const DEFAULT_LEATHER_COLOR: u32 = 0x00A0_6540;

/// Resource path for the enchanted armor glint texture (`LayerArmorBase.ENCHANTED_ITEM_GLINT_RES`).
pub const ARMOR_GLINT_TEXTURE: &str = "textures/misc/enchanted_item_glint.png";

/// Exact vanilla 1.8.9 enchantment glint tint (`0.76 * [0.5, 0.25, 0.8]` in `LayerArmorBase.renderGlint`).
pub const ARMOR_GLINT_COLOR: [f32; 4] = [0.5 * 0.76, 0.25 * 0.76, 0.8 * 0.76, 1.0];

/// Vertices emitted for a helmet (`bipedHead + bipedHeadwear = 2 * 24 = 48`).
pub const HELMET_VERTEX_COUNT: usize = 2 * BOX_VERTEX_COUNT;
/// Indices emitted for a helmet (`2 * 36 = 72`).
pub const HELMET_INDEX_COUNT: usize = 2 * BOX_INDEX_COUNT;

/// Vertices emitted for a chestplate (`bipedBody + bipedRightArm + bipedLeftArm = 3 * 24 = 72`).
pub const CHESTPLATE_VERTEX_COUNT: usize = 3 * BOX_VERTEX_COUNT;
/// Indices emitted for a chestplate (`3 * 36 = 108`).
pub const CHESTPLATE_INDEX_COUNT: usize = 3 * BOX_INDEX_COUNT;

/// Vertices emitted for leggings (`bipedBody + bipedRightLeg + bipedLeftLeg = 3 * 24 = 72`).
pub const LEGGINGS_VERTEX_COUNT: usize = 3 * BOX_VERTEX_COUNT;
/// Indices emitted for leggings (`3 * 36 = 108`).
pub const LEGGINGS_INDEX_COUNT: usize = 3 * BOX_INDEX_COUNT;

/// Vertices emitted for boots (`bipedRightLeg + bipedLeftLeg = 2 * 24 = 48`).
pub const BOOTS_VERTEX_COUNT: usize = 2 * BOX_VERTEX_COUNT;
/// Indices emitted for boots (`2 * 36 = 72`).
pub const BOOTS_INDEX_COUNT: usize = 2 * BOX_INDEX_COUNT;

/// Cape texture sheet width in pixels (`ModelPlayer.bipedCape.setTextureSize(64, 32)`).
pub const CAPE_TEX_WIDTH: f32 = 64.0;

/// Cape texture sheet height in pixels (`ModelPlayer.bipedCape.setTextureSize(64, 32)`).
pub const CAPE_TEX_HEIGHT: f32 = 32.0;

/// Vertices emitted for a player cape (`1 cuboid * 24 = 24`).
pub const CAPE_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;

/// Indices emitted for a player cape (`1 cuboid * 36 = 36`).
pub const CAPE_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Maximum forward-velocity cape lift angle term (`f1`) before halving (`clamp(f1, 0, 150)`).
pub const CAPE_MAX_FORWARD_LIFT: f32 = 150.0;

/// Teleport snap threshold for `EntityPlayer` chasing position (`10.0` blocks).
const CAPE_CHASE_TELEPORT_LIMIT: f64 = 10.0;

/// Per-tick chasing spring convergence factor (`EntityPlayer.onUpdate`: `0.25`).
const CAPE_CHASE_SPRING_FACTOR: f64 = 0.25;

/// Arrow texture sheet width in pixels (`textures/entity/arrow.png`, `32x32`).
pub const ARROW_TEX_WIDTH: f32 = 32.0;

/// Arrow texture sheet height in pixels (`textures/entity/arrow.png`, `32x32`).
pub const ARROW_TEX_HEIGHT: f32 = 32.0;

/// Resource path for the arrow texture (`RenderArrow.arrowTextures`).
pub const ARROW_TEXTURE: &str = "textures/entity/arrow.png";

/// Render scale factor from `RenderArrow.doRender` (`0.05625`).
const ARROW_RENDER_SCALE: f32 = 0.05625;

/// Vertices emitted per stuck arrow (`2 fletching quads + 4 shaft vane quads = 6 * 4 = 24`).
pub const STUCK_ARROW_VERTEX_COUNT: usize = 24;

/// Indices emitted per stuck arrow (`6 quads * 6 = 36`).
pub const STUCK_ARROW_INDEX_COUNT: usize = 36;

// ============================================================================
// 1. Armor Layers (LayerBipedArmor / LayerArmorBase / ModelBiped)
// ============================================================================

/// Vanilla Minecraft 1.8.9 armor material tier (`ItemArmor.ArmorMaterial`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ArmorTier {
    /// Leather armor (`textures/models/armor/leather_layer_{1,2}.png`, dyeable).
    Leather,
    /// Chainmail armor (`textures/models/armor/chainmail_layer_{1,2}.png`).
    Chainmail,
    /// Iron armor (`textures/models/armor/iron_layer_{1,2}.png`).
    Iron,
    /// Gold armor (`textures/models/armor/gold_layer_{1,2}.png`).
    Gold,
    /// Diamond armor (`textures/models/armor/diamond_layer_{1,2}.png`).
    Diamond,
}

impl ArmorTier {
    /// All 5 vanilla 1.8.9 armor tiers in `ItemArmor.ArmorMaterial` declaration order.
    pub const ALL: [ArmorTier; 5] = [
        Self::Leather,
        Self::Chainmail,
        Self::Iron,
        Self::Gold,
        Self::Diamond,
    ];

    /// Vanilla texture material prefix (`ItemArmor.ArmorMaterial.getName()`).
    #[must_use]
    pub const fn material_name(self) -> &'static str {
        match self {
            Self::Leather => "leather",
            Self::Chainmail => "chainmail",
            Self::Iron => "iron",
            Self::Gold => "gold",
            Self::Diamond => "diamond",
        }
    }

    /// Returns `true` if this tier supports NBT `display.color` RGB tinting (`Leather` only).
    #[must_use]
    pub const fn is_dyeable(self) -> bool {
        matches!(self, Self::Leather)
    }

    /// Exact vanilla 1.8.9 armor texture resource path from `LayerArmorBase.getArmorResource`:
    /// `textures/models/armor/{leather,chainmail,iron,diamond,gold}_layer_{1,2}.png`.
    #[must_use]
    pub const fn texture_path(self, slot: ArmorLayerSlot) -> &'static str {
        match (self, slot.is_layer_2()) {
            (Self::Leather, false) => "textures/models/armor/leather_layer_1.png",
            (Self::Leather, true) => "textures/models/armor/leather_layer_2.png",
            (Self::Chainmail, false) => "textures/models/armor/chainmail_layer_1.png",
            (Self::Chainmail, true) => "textures/models/armor/chainmail_layer_2.png",
            (Self::Iron, false) => "textures/models/armor/iron_layer_1.png",
            (Self::Iron, true) => "textures/models/armor/iron_layer_2.png",
            (Self::Gold, false) => "textures/models/armor/gold_layer_1.png",
            (Self::Gold, true) => "textures/models/armor/gold_layer_2.png",
            (Self::Diamond, false) => "textures/models/armor/diamond_layer_1.png",
            (Self::Diamond, true) => "textures/models/armor/diamond_layer_2.png",
        }
    }

    /// Optional un-dyed overlay texture path rendered on top of dyed leather armor
    /// (`LayerArmorBase.java` line 61: `getArmorResource(armor, isLeggings, "overlay")`).
    #[must_use]
    pub const fn overlay_texture_path(self, slot: ArmorLayerSlot) -> Option<&'static str> {
        match (self, slot.is_layer_2()) {
            (Self::Leather, false) => Some("textures/models/armor/leather_layer_1_overlay.png"),
            (Self::Leather, true) => Some("textures/models/armor/leather_layer_2_overlay.png"),
            _ => None,
        }
    }

    /// Maps a vanilla 1.8.9 numeric item ID (`298..=317`) to its `(ArmorTier, ArmorLayerSlot)`.
    #[must_use]
    pub const fn from_item_id(item_id: u16) -> Option<(Self, ArmorLayerSlot)> {
        match item_id {
            298 => Some((Self::Leather, ArmorLayerSlot::Helmet)),
            299 => Some((Self::Leather, ArmorLayerSlot::Chestplate)),
            300 => Some((Self::Leather, ArmorLayerSlot::Leggings)),
            301 => Some((Self::Leather, ArmorLayerSlot::Boots)),
            302 => Some((Self::Chainmail, ArmorLayerSlot::Helmet)),
            303 => Some((Self::Chainmail, ArmorLayerSlot::Chestplate)),
            304 => Some((Self::Chainmail, ArmorLayerSlot::Leggings)),
            305 => Some((Self::Chainmail, ArmorLayerSlot::Boots)),
            306 => Some((Self::Iron, ArmorLayerSlot::Helmet)),
            307 => Some((Self::Iron, ArmorLayerSlot::Chestplate)),
            308 => Some((Self::Iron, ArmorLayerSlot::Leggings)),
            309 => Some((Self::Iron, ArmorLayerSlot::Boots)),
            310 => Some((Self::Diamond, ArmorLayerSlot::Helmet)),
            311 => Some((Self::Diamond, ArmorLayerSlot::Chestplate)),
            312 => Some((Self::Diamond, ArmorLayerSlot::Leggings)),
            313 => Some((Self::Diamond, ArmorLayerSlot::Boots)),
            314 => Some((Self::Gold, ArmorLayerSlot::Helmet)),
            315 => Some((Self::Gold, ArmorLayerSlot::Chestplate)),
            316 => Some((Self::Gold, ArmorLayerSlot::Leggings)),
            317 => Some((Self::Gold, ArmorLayerSlot::Boots)),
            _ => None,
        }
    }
}

/// Vanilla 1.8.9 armor equipment slot (`LayerBipedArmor.setModelPartVisible`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ArmorLayerSlot {
    /// Head slot (vanilla slot `4`, Layer 1, inflation `1.0`, renders `head + headwear`).
    Helmet,
    /// Chest slot (vanilla slot `3`, Layer 1, inflation `1.0`, renders `body + right_arm + left_arm`).
    Chestplate,
    /// Legs slot (vanilla slot `2`, Layer 2, inflation `0.5`, renders `body + right_leg + left_leg`).
    Leggings,
    /// Feet slot (vanilla slot `1`, Layer 1, inflation `1.0`, renders `right_leg + left_leg`).
    Boots,
}

impl ArmorLayerSlot {
    /// All 4 armor slots in `LayerArmorBase.doRenderLayer` render order (`4, 3, 2, 1`).
    pub const ALL: [ArmorLayerSlot; 4] = [
        Self::Helmet,
        Self::Chestplate,
        Self::Leggings,
        Self::Boots,
    ];

    /// Returns the vanilla 1.8.9 `LayerArmorBase` / `S04PacketEntityEquipment` slot ID (`1..=4`).
    #[must_use]
    pub const fn vanilla_slot_id(self) -> u8 {
        match self {
            Self::Boots => 1,
            Self::Leggings => 2,
            Self::Chestplate => 3,
            Self::Helmet => 4,
        }
    }

    /// Converts a vanilla 1.8.9 armor slot ID (`1..=4`) into an [`ArmorLayerSlot`].
    #[must_use]
    pub const fn from_vanilla_slot_id(slot_id: u8) -> Option<Self> {
        match slot_id {
            1 => Some(Self::Boots),
            2 => Some(Self::Leggings),
            3 => Some(Self::Chestplate),
            4 => Some(Self::Helmet),
            _ => None,
        }
    }

    /// Returns `true` for leggings (`LayerArmorBase.isSlotForLeggings`), which use Layer 2 (`0.5` inflation).
    #[must_use]
    pub const fn is_layer_2(self) -> bool {
        matches!(self, Self::Leggings)
    }

    /// Texture layer index: `2` for leggings, `1` for helmet/chestplate/boots.
    #[must_use]
    pub const fn layer_index(self) -> u8 {
        if self.is_layer_2() { 2 } else { 1 }
    }

    /// Vanilla `ModelBiped` inflation radius in model pixels (`0.5` for leggings, `1.0` for Layer 1).
    #[must_use]
    pub const fn inflation(self) -> f32 {
        if self.is_layer_2() {
            ARMOR_LAYER_2_INFLATE
        } else {
            ARMOR_LAYER_1_INFLATE
        }
    }

    /// Number of cuboid `ModelBoxPart`s rendered for this slot.
    #[must_use]
    pub const fn part_count(self) -> usize {
        match self {
            Self::Helmet | Self::Boots => 2,
            Self::Chestplate | Self::Leggings => 3,
        }
    }

    /// Exact vertex count emitted by [`build_armor_layer_mesh_for_wearer_ex`] for this slot.
    #[must_use]
    pub const fn vertex_count(self) -> usize {
        self.part_count() * BOX_VERTEX_COUNT
    }

    /// Exact triangle index count emitted by [`build_armor_layer_mesh_for_wearer_ex`] for this slot.
    #[must_use]
    pub const fn index_count(self) -> usize {
        self.part_count() * BOX_INDEX_COUNT
    }
}

/// Specification of a single equipped armor piece to render on a biped entity.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ArmorPieceSpec {
    /// Material tier (`Leather`, `Chainmail`, `Iron`, `Gold`, `Diamond`).
    pub tier: ArmorTier,
    /// Equipment slot (`Helmet`, `Chestplate`, `Leggings`, `Boots`).
    pub slot: ArmorLayerSlot,
    /// Optional 24-bit RGB dye color from NBT `display.color` (used only when `tier == Leather`;
    /// defaults to [`DEFAULT_LEATHER_COLOR`] `#A06540` when `None`).
    pub leather_dye_rgb: Option<u32>,
    /// Whether this armor piece has an enchantment glint (`ItemStack.isItemEnchanted()`).
    pub has_glint: bool,
}

impl ArmorPieceSpec {
    /// Creates an unenchanted armor piece with default leather tint (if leather).
    #[must_use]
    pub const fn new(tier: ArmorTier, slot: ArmorLayerSlot) -> Self {
        Self {
            tier,
            slot,
            leather_dye_rgb: None,
            has_glint: false,
        }
    }

    /// Sets the 24-bit RGB dye color (`0xRRGGBB`, e.g. from NBT `display.color`).
    #[must_use]
    pub const fn with_dye_rgb(mut self, rgb: u32) -> Self {
        self.leather_dye_rgb = Some(rgb & 0x00FF_FFFF);
        self
    }

    /// Sets whether this piece renders with an enchantment glint pass.
    #[must_use]
    pub const fn with_glint(mut self, has_glint: bool) -> Self {
        self.has_glint = has_glint;
        self
    }

    /// Constructs an [`ArmorPieceSpec`] from a vanilla 1.8.9 numeric item ID (`298..=317`).
    #[must_use]
    pub const fn from_item_id(
        item_id: u16,
        leather_dye_rgb: Option<u32>,
        has_glint: bool,
    ) -> Option<Self> {
        let Some((tier, slot)) = ArmorTier::from_item_id(item_id) else {
            return None;
        };
        Some(Self {
            tier,
            slot,
            leather_dye_rgb,
            has_glint,
        })
    }

    /// Resolves the vertex RGBA tint color matching `LayerArmorBase.renderLayer` (lines 53-67).
    ///
    /// Non-leather tiers always return neutral white `[1.0, 1.0, 1.0, 1.0]`.
    /// Leather returns the normalized RGB of `leather_dye_rgb.unwrap_or(DEFAULT_LEATHER_COLOR)`.
    #[must_use]
    pub const fn resolve_color(&self) -> [f32; 4] {
        match self.tier {
            ArmorTier::Leather => {
                let rgb = match self.leather_dye_rgb {
                    Some(c) => c,
                    None => DEFAULT_LEATHER_COLOR,
                };
                leather_color_to_rgba(rgb)
            }
            ArmorTier::Chainmail | ArmorTier::Iron | ArmorTier::Gold | ArmorTier::Diamond => {
                DEFAULT_COLOR
            }
        }
    }
}

/// Draw metadata returned by [`build_armor_layer_mesh_for_wearer_ex`] and [`build_leather_overlay_mesh`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ArmorLayerMeshInfo {
    /// Exact vanilla texture path (`textures/models/armor/{tier}_layer_{1,2}[_overlay].png`).
    pub texture_path: &'static str,
    /// Optional un-dyed overlay texture path (populated for leather base passes).
    pub overlay_texture_path: Option<&'static str>,
    /// Texture sheet layer (`1` for helmet/chestplate/boots, `2` for leggings).
    pub layer_index: u8,
    /// Whether the renderer should draw the two-pass additive enchantment glint over this mesh.
    pub has_glint: bool,
    /// Resolved RGBA vertex color written into every emitted vertex.
    pub tint_color: [f32; 4],
    /// Number of vertices appended by this call.
    pub vertex_count: usize,
    /// Number of triangle indices appended by this call.
    pub index_count: usize,
}

/// Converts a 24-bit Minecraft RGB color integer (`0xRRGGBB`) into linear `[r, g, b, 1.0]` floats
/// matching `LayerArmorBase.java` lines 55-58.
#[inline]
#[must_use]
pub const fn leather_color_to_rgba(rgb: u32) -> [f32; 4] {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    [r, g, b, 1.0]
}

/// Constructs an exact vanilla 1.8.9 `ModelBiped(inflation, 0.0F, 64, 32)` for armor layers.
///
/// Unlike `ModelPlayer` (`64x64` with dedicated left limb regions), armor `ModelBiped` uses the
/// classic `64x32` UV sheet where `left_arm` mirrors `(40, 16)` and `left_leg` mirrors `(0, 16)`,
/// and `headwear` is inflated by `inflation + 0.5`.
#[must_use]
pub const fn new_armor_biped(inflation: f32) -> ModelBiped {
    ModelBiped {
        // ModelBiped.java lines 31-53 (`textureWidth = 64, textureHeight = 32`).
        head: ModelBoxPart::new(
            0,
            0,
            [-4.0, -8.0, -4.0],
            [8, 8, 8],
            inflation,
            [0.0, 0.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT),
        headwear: ModelBoxPart::new(
            32,
            0,
            [-4.0, -8.0, -4.0],
            [8, 8, 8],
            inflation + 0.5,
            [0.0, 0.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT),
        body: ModelBoxPart::new(
            16,
            16,
            [-4.0, 0.0, -2.0],
            [8, 12, 4],
            inflation,
            [0.0, 0.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT),
        right_arm: ModelBoxPart::new(
            40,
            16,
            [-3.0, -2.0, -2.0],
            [4, 12, 4],
            inflation,
            [-5.0, 2.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT),
        left_arm: ModelBoxPart::new(
            40,
            16,
            [-1.0, -2.0, -2.0],
            [4, 12, 4],
            inflation,
            [5.0, 2.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT)
        .with_mirror(true),
        right_leg: ModelBoxPart::new(
            0,
            16,
            [-2.0, 0.0, -2.0],
            [4, 12, 4],
            inflation,
            [-1.9, 12.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT),
        left_leg: ModelBoxPart::new(
            0,
            16,
            [-2.0, 0.0, -2.0],
            [4, 12, 4],
            inflation,
            [1.9, 12.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT)
        .with_mirror(true),
    }
}

/// Computes the exact vanilla 1.8.9 `LayerArmorBase.renderGlint` UV matrix for glint pass `pass`
/// (`0` or `1`) at `age_in_ticks` (`ticksExisted + partialTicks`).
///
/// Mirrors lines 102-108 of `LayerArmorBase.java`:
/// `S(1/3) * R_z(30° - pass * 60°) * T(0, age * (0.001 + pass * 0.003) * 20, 0)`.
#[cfg(test)]
#[must_use]
fn armor_glint_uv_transform(age_in_ticks: f32, pass: usize) -> Mat4 {
    let pass_f = (pass & 1) as f32;
    let scale = 1.0_f32 / 3.0_f32;
    let rot_z_rad = (30.0 - pass_f * 60.0).to_radians();
    let scroll_y = age_in_ticks * (0.001 + pass_f * 0.003) * 20.0;
    Mat4::from_scale(Vec3::splat(scale))
        * Mat4::from_rotation_z(rot_z_rad)
        * Mat4::from_translation(Vec3::new(0.0, scroll_y, 0.0))
}

/// Identifies the mob/player entity wearing a biped armor layer so [`build_armor_layer_mesh_for_wearer_ex`]
/// applies exact vanilla 1.8.9 render scale (`0.9375` player vs `1.0` mobs), Zombie/PigZombie/Skeleton
/// outstretched `-π/2` + swing-bob arm pose on chestplate sleeves, and baby head/body scaling.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ArmorWearerKind {
    /// Player (`RenderPlayer`, `0.9375` render scale, standard `ModelBiped` arms).
    #[default]
    Player,
    /// Adult Zombie (`RenderZombie`, `1.0` render scale, raised `-π/2` + swing-bob arms).
    Zombie,
    /// Adult Zombie Pigman (`RenderPigZombie`, `1.0` render scale, raised `-π/2` + swing-bob arms).
    PigZombie,
    /// Skeleton (`RenderSkeleton`, `1.0` render scale, raised arms unless `anim.aimed_bow`).
    Skeleton,
    /// Wither Skeleton (`RenderSkeleton.preRenderCallback`, `1.2` render scale, raised arms).
    WitherSkeleton,
    /// Baby Zombie (`0.75×` head + `0.5×` body/limbs + raised `-π/2` + swing-bob arms).
    BabyZombie,
    /// Baby Zombie Pigman (`0.75×` head + `0.5×` body/limbs + raised `-π/2` + swing-bob arms).
    BabyPigZombie,
    /// Adult Zombie Villager (`10px` tall head `[-4, -10, -4]` + raised arms, `LayerVillagerArmor.java`).
    ZombieVillager,
    /// Baby Zombie Villager (`0.75×` `10px` head + `0.5×` body/limbs + raised arms).
    BabyZombieVillager,
}

impl ArmorWearerKind {
    /// Resolves an [`ArmorWearerKind`] from a vanilla 1.8.9 mob type ID (`51` Skeleton, `54` Zombie,
    /// `57` PigZombie) and baby flag, defaulting to [`Self::Player`] for unknown IDs.
    #[inline]
    #[must_use]
    pub const fn from_mob_type(mob_type: u8, is_baby: bool) -> Self {
        match (mob_type, is_baby) {
            (51, _) => Self::Skeleton,
            (54, false) => Self::Zombie,
            (54, true) => Self::BabyZombie,
            (57, false) => Self::PigZombie,
            (57, true) => Self::BabyPigZombie,
            _ => Self::Player,
        }
    }

    /// World-space render scale (`0.9375` for players, `1.0` for undead biped mobs).
    #[inline]
    #[must_use]
    pub const fn render_scale(self) -> f32 {
        match self {
            Self::Player => PLAYER_RENDER_SCALE,
            Self::WitherSkeleton => 1.2,
            Self::Zombie
            | Self::PigZombie
            | Self::Skeleton
            | Self::BabyZombie
            | Self::BabyPigZombie
            | Self::ZombieVillager
            | Self::BabyZombieVillager => 1.0,
        }
    }

    /// Returns `true` when this wearer uses `ModelZombie` outstretched `-π/2` arms (for Skeleton,
    /// only when not aiming a bow).
    #[inline]
    #[must_use]
    pub const fn uses_zombie_arms(self, aimed_bow: bool) -> bool {
        match self {
            Self::Player => false,
            Self::Zombie
            | Self::PigZombie
            | Self::BabyZombie
            | Self::BabyPigZombie
            | Self::ZombieVillager
            | Self::BabyZombieVillager => true,
            Self::Skeleton | Self::WitherSkeleton => !aimed_bow,
        }
    }

    /// Returns `true` when this wearer uses vanilla `ModelBiped.render` baby proportions
    /// (`0.75×` head translated down `16 px`, `0.5×` body/limbs translated down `24 px`).
    #[inline]
    #[must_use]
    pub const fn is_baby(self) -> bool {
        matches!(
            self,
            Self::BabyZombie | Self::BabyPigZombie | Self::BabyZombieVillager
        )
    }
}

/// Applies exact vanilla 1.8.9 `ModelZombie.setRotationAngles` outstretched `-π/2` + swing-bob
/// arm angles so Zombie, PigZombie, and non-bow Skeleton chestplate sleeves track their arms.
fn apply_zombie_armor_arm_angles(model: &mut ModelBiped, anim: &PlayerAnimState) {
    let swing = anim.swing_progress.clamp(0.0, 1.0);
    let f = if swing == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_sin_f32(swing * PI)
    };
    let f1 = if swing == 0.0 {
        0.0
    } else {
        crate::box_mesh::fast_sin_f32((1.0 - (1.0 - swing) * (1.0 - swing)) * PI)
    };
    let sway_z = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.09) * 0.05 + 0.05;
    let sway_x = crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.067) * 0.05;

    model.right_arm.rotate_z = sway_z;
    model.left_arm.rotate_z = -sway_z;
    model.right_arm.rotate_y = -(0.1 - f * 0.6);
    model.left_arm.rotate_y = 0.1 - f * 0.6;
    model.right_arm.rotate_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4) + sway_x;
    model.left_arm.rotate_x = -FRAC_PI_2 - (f * 1.2 - f1 * 0.4) - sway_x;
}

/// Computes the exact world transform for an armor wearer (`Player` at `0.9375`, undead mobs at `1.0`),
/// applying `+death_deg` Z-rotation BEFORE `scale(-1, -1, 1)` around feet `(0, 0, 0)` matching
/// `RendererLivingEntity.rotateCorpse` (`RendererLivingEntity.java:111, 293`).
#[inline]
fn armor_wearer_world_transform_with_death(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    wearer: ArmorWearerKind,
    is_riding: bool,
    death_time: f32,
) -> Mat4 {
    let death_deg = crate::mobs::player::death_tip_angle_deg(death_time);
    let sc = wearer.render_scale();
    if death_deg <= 0.0 {
        let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
        let y_off = LIVING_ENTITY_Y_OFFSET
            + if wearer == ArmorWearerKind::Player && anim.is_sneaking && !is_riding {
                0.2
            } else {
                0.0
            };
        return Mat4::from_cols(
            glam::Vec4::new(-sc * c, 0.0, sc * s, 0.0),
            glam::Vec4::new(0.0, -sc, 0.0, 0.0),
            glam::Vec4::new(sc * s, 0.0, sc * c, 0.0),
            glam::Vec4::new(world_pos[0], world_pos[1] - sc * y_off, world_pos[2], 1.0),
        );
    }

    let mut m = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians())
        * crate::box_mesh::fast_rot_z(death_deg.to_radians())
        * Mat4::from_scale(Vec3::new(-sc, -sc, sc))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));

    if wearer == ArmorWearerKind::Player && anim.is_sneaking && !is_riding {
        m *= Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
    }

    m
}

/// Applies exact `ModelZombieVillager.java:15` (`8×8×8` head at `[-4, -10, -4]`) and riding pose
/// (`ModelBiped.java:104-111`) to an armor `ModelBiped`.
fn configure_armor_biped(
    model: &mut ModelBiped,
    slot: ArmorLayerSlot,
    anim: &PlayerAnimState,
    wearer: ArmorWearerKind,
    is_riding: bool,
) {
    if matches!(
        wearer,
        ArmorWearerKind::ZombieVillager | ArmorWearerKind::BabyZombieVillager
    ) {
        let inf = slot.inflation();
        // Exact `ModelZombieVillager.java:15`: `addBox(-4.0F, -10.0F, -4.0F, 8, 8, 8, modelSize)`.
        model.head = crate::box_mesh::ModelBoxPart::new(
            0,
            0,
            [-4.0, -10.0, -4.0],
            [8, 8, 8],
            inf,
            [0.0, 0.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT);
        model.headwear = crate::box_mesh::ModelBoxPart::new(
            32,
            0,
            [-4.0, -10.0, -4.0],
            [8, 8, 8],
            inf + 0.5,
            [0.0, 0.0, 0.0],
        )
        .with_texture_size(ARMOR_TEX_WIDTH, ARMOR_TEX_HEIGHT);
    }
    model.set_rotation_angles_with_riding(anim, is_riding);
    if wearer.uses_zombie_arms(anim.aimed_bow) {
        apply_zombie_armor_arm_angles(model, anim);
    }
}

/// Appends the visible cuboid parts for `slot` from an already-posed armor `ModelBiped`,
/// applying exact vanilla `ModelBiped.render` baby head (`0.75×`) and body/limb (`0.5×`) scaling
/// when `is_baby` is `true`.
fn append_armor_slot_parts(
    model: &ModelBiped,
    slot: ArmorLayerSlot,
    base_transform: Mat4,
    is_baby: bool,
    color: [f32; 4],
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    vertices.reserve(slot.vertex_count());
    indices.reserve(slot.index_count());

    let head_xform = if is_baby {
        // ModelBiped.java:70-75: scale 0.75, translate(0, 16 * MODEL_SCALE, 0).
        base_transform
            * Mat4::from_scale(Vec3::splat(0.75))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0))
    } else {
        base_transform
    };
    let body_xform = if is_baby {
        // ModelBiped.java:79-85: scale 0.5, translate(0, 24 * MODEL_SCALE, 0).
        base_transform
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0))
    } else {
        base_transform
    };

    // Exact part visibility and draw order from LayerBipedArmor.setModelPartVisible + ModelBiped.render.
    match slot {
        ArmorLayerSlot::Helmet => {
            model
                .head
                .append_mesh(head_xform, MODEL_SCALE, color, vertices, indices);
            model
                .headwear
                .append_mesh(head_xform, MODEL_SCALE, color, vertices, indices);
        }
        ArmorLayerSlot::Chestplate => {
            model
                .body
                .append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
            model
                .right_arm
                .append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
            model
                .left_arm
                .append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
        }
        ArmorLayerSlot::Leggings => {
            model
                .body
                .append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
            model
                .right_leg
                .append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
            model
                .left_leg
                .append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
        }
        ArmorLayerSlot::Boots => {
            model
                .right_leg
                .append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
            model
                .left_leg
                .append_mesh(body_xform, MODEL_SCALE, color, vertices, indices);
        }
    }
}

/// Appends the visible cuboid parts for `slot` from an already-posed armor `ModelBiped` as compact
/// 80-byte [`GpuEntityBoxInstance`] entries. Pass `tex_h_override = 64` when the `64×32` armor
/// sheet is uploaded into rows `0..32` of a `64×64` `Texture2DArray` layer.
#[allow(clippy::too_many_arguments)]
fn append_armor_slot_box_instances(
    model: &ModelBiped,
    slot: ArmorLayerSlot,
    base_transform: Mat4,
    is_baby: bool,
    color: [f32; 4],
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    tex_h_override: u16,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    out.reserve(slot.part_count());
    let head_xform = if is_baby {
        base_transform
            * Mat4::from_scale(Vec3::splat(0.75))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0))
    } else {
        base_transform
    };
    let body_xform = if is_baby {
        base_transform
            * Mat4::from_scale(Vec3::splat(0.5))
            * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0))
    } else {
        base_transform
    };
    let color_u32 = pack_rgba8_unorm(color);
    let overlay_u32 = pack_rgba8_unorm(overlay);

    match slot {
        ArmorLayerSlot::Helmet => {
            let head_mat = model.head.world_matrix(head_xform, MODEL_SCALE);
            out.push(model.head.to_gpu_instance_from_world_mat(
                head_mat,
                MODEL_SCALE,
                64,
                tex_h_override,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
            out.push(model.headwear.to_gpu_instance_from_world_mat(
                head_mat,
                MODEL_SCALE,
                64,
                tex_h_override,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        ArmorLayerSlot::Chestplate => {
            for part in [&model.body, &model.right_arm, &model.left_arm] {
                out.push(part.to_gpu_instance(
                    body_xform,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    color_u32,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    tex_layer,
                ));
            }
        }
        ArmorLayerSlot::Leggings => {
            for part in [&model.body, &model.right_leg, &model.left_leg] {
                out.push(part.to_gpu_instance(
                    body_xform,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    color_u32,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    tex_layer,
                ));
            }
        }
        ArmorLayerSlot::Boots => {
            for part in [&model.right_leg, &model.left_leg] {
                out.push(part.to_gpu_instance(
                    body_xform,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    color_u32,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    tex_layer,
                ));
            }
        }
    }
}

/// Static Layer 1 (`inflate = 1.0`) and Layer 2 (`inflate = 0.5`) armor `ModelBiped` templates
/// so fast-path player armor emission avoids reconstructing `ModelBiped` structs per piece.
const ARMOR_BIPED_LAYER_1: ModelBiped = new_armor_biped(ARMOR_LAYER_1_INFLATE);
const ARMOR_BIPED_LAYER_2: ModelBiped = new_armor_biped(ARMOR_LAYER_2_INFLATE);

/// Ultra-fast worn player armor box emitter reusing already-computed [`PlayerLimbMatrices`] from
/// [`crate::mobs::player::append_player_box_instances`] — ZERO redundant trig, ZERO `world_transform`,
/// and ZERO `ModelBiped` construction per armor piece!
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn append_player_armor_box_instances_from_limbs(
    limbs: &crate::mobs::player::PlayerLimbMatrices,
    piece: &ArmorPieceSpec,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    leather_overlay_tex_layer: Option<u32>,
    tex_h_override: u16,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let model = if piece.slot.is_layer_2() {
        &ARMOR_BIPED_LAYER_2
    } else {
        &ARMOR_BIPED_LAYER_1
    };
    let color_u32 = pack_rgba8_unorm(piece.resolve_color());
    let overlay_u32 = pack_rgba8_unorm(overlay);
    let emit_pass = |layer: u32, col: u32, dst: &mut Vec<GpuEntityBoxInstance>| {
        dst.reserve(piece.slot.part_count());
        match piece.slot {
            ArmorLayerSlot::Helmet => {
                dst.push(model.head.to_gpu_instance_from_world_mat(
                    limbs.head,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
                dst.push(model.headwear.to_gpu_instance_from_world_mat(
                    limbs.head,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
            }
            ArmorLayerSlot::Chestplate => {
                dst.push(model.body.to_gpu_instance_from_world_mat(
                    limbs.body,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
                dst.push(model.right_arm.to_gpu_instance_from_world_mat(
                    limbs.armor_right_arm,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
                dst.push(model.left_arm.to_gpu_instance_from_world_mat(
                    limbs.armor_left_arm,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
            }
            ArmorLayerSlot::Leggings => {
                dst.push(model.body.to_gpu_instance_from_world_mat(
                    limbs.body,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
                dst.push(model.right_leg.to_gpu_instance_from_world_mat(
                    limbs.right_leg,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
                dst.push(model.left_leg.to_gpu_instance_from_world_mat(
                    limbs.left_leg,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
            }
            ArmorLayerSlot::Boots => {
                dst.push(model.right_leg.to_gpu_instance_from_world_mat(
                    limbs.right_leg,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
                dst.push(model.left_leg.to_gpu_instance_from_world_mat(
                    limbs.left_leg,
                    MODEL_SCALE,
                    64,
                    tex_h_override,
                    col,
                    overlay_u32,
                    bl,
                    sl,
                    0,
                    layer,
                ));
            }
        }
    };
    emit_pass(tex_layer, color_u32, out);
    if piece.tier == ArmorTier::Leather
        && let Some(ov_layer) = leather_overlay_tex_layer
    {
        emit_pass(ov_layer, pack_rgba8_unorm(DEFAULT_COLOR), out);
    }
}

/// Appends ONLY the `age_in_ticks`-invariant boxes of a worn player armor piece (`Helmet` 2 boxes,
/// `Chestplate` torso 1 box, `Leggings` 3 boxes, `Boots` 2 boxes) from `[head, body, rleg, lleg]`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn append_player_armor_static_from_mats(
    static_mats: [Mat4; 4], // [head, body, right_leg, left_leg]
    piece: &ArmorPieceSpec,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    leather_overlay_tex_layer: Option<u32>,
    tex_h_override: u16,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let [head, body, right_leg, left_leg] = static_mats;
    let model = if piece.slot.is_layer_2() {
        &ARMOR_BIPED_LAYER_2
    } else {
        &ARMOR_BIPED_LAYER_1
    };
    let color_u32 = pack_rgba8_unorm(piece.resolve_color());
    let overlay_u32 = pack_rgba8_unorm(overlay);
    let emit_pass = |layer: u32, col: u32, dst: &mut Vec<GpuEntityBoxInstance>| match piece.slot {
        ArmorLayerSlot::Helmet => {
            dst.push(model.head.to_gpu_instance_from_world_mat(
                head, MODEL_SCALE, 64, tex_h_override, col, overlay_u32, bl, sl, 0, layer,
            ));
            dst.push(model.headwear.to_gpu_instance_from_world_mat(
                head, MODEL_SCALE, 64, tex_h_override, col, overlay_u32, bl, sl, 0, layer,
            ));
        }
        ArmorLayerSlot::Chestplate => {
            dst.push(model.body.to_gpu_instance_from_world_mat(
                body, MODEL_SCALE, 64, tex_h_override, col, overlay_u32, bl, sl, 0, layer,
            ));
        }
        ArmorLayerSlot::Leggings => {
            dst.push(model.body.to_gpu_instance_from_world_mat(
                body, MODEL_SCALE, 64, tex_h_override, col, overlay_u32, bl, sl, 0, layer,
            ));
            dst.push(model.right_leg.to_gpu_instance_from_world_mat(
                right_leg, MODEL_SCALE, 64, tex_h_override, col, overlay_u32, bl, sl, 0, layer,
            ));
            dst.push(model.left_leg.to_gpu_instance_from_world_mat(
                left_leg, MODEL_SCALE, 64, tex_h_override, col, overlay_u32, bl, sl, 0, layer,
            ));
        }
        ArmorLayerSlot::Boots => {
            dst.push(model.right_leg.to_gpu_instance_from_world_mat(
                right_leg, MODEL_SCALE, 64, tex_h_override, col, overlay_u32, bl, sl, 0, layer,
            ));
            dst.push(model.left_leg.to_gpu_instance_from_world_mat(
                left_leg, MODEL_SCALE, 64, tex_h_override, col, overlay_u32, bl, sl, 0, layer,
            ));
        }
    };
    emit_pass(tex_layer, color_u32, out);
    if piece.tier == ArmorTier::Leather
        && let Some(ov_layer) = leather_overlay_tex_layer
    {
        emit_pass(ov_layer, pack_rgba8_unorm(DEFAULT_COLOR), out);
    }
}

/// Appends ONLY the 2 age-dependent chestplate arm sleeves from `(armor_right_arm, armor_left_arm)`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn append_player_chestplate_arms_from_mats(
    armor_right_arm: Mat4,
    armor_left_arm: Mat4,
    color_u32: u32,
    overlay_u32: u32,
    bl: u8,
    sl: u8,
    tex_layer: u32,
    leather_overlay_tex_layer: Option<u32>,
    tex_h_override: u16,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let model = &ARMOR_BIPED_LAYER_1;
    out.push(model.right_arm.to_gpu_instance_from_world_mat(
        armor_right_arm, MODEL_SCALE, 64, tex_h_override, color_u32, overlay_u32, bl, sl, 0, tex_layer,
    ));
    out.push(model.left_arm.to_gpu_instance_from_world_mat(
        armor_left_arm, MODEL_SCALE, 64, tex_h_override, color_u32, overlay_u32, bl, sl, 0, tex_layer,
    ));
    if let Some(ov_layer) = leather_overlay_tex_layer {
        let white = pack_rgba8_unorm(DEFAULT_COLOR);
        out.push(model.right_arm.to_gpu_instance_from_world_mat(
            armor_right_arm, MODEL_SCALE, 64, tex_h_override, white, overlay_u32, bl, sl, 0, ov_layer,
        ));
        out.push(model.left_arm.to_gpu_instance_from_world_mat(
            armor_left_arm, MODEL_SCALE, 64, tex_h_override, white, overlay_u32, bl, sl, 0, ov_layer,
        ));
    }
}

/// Appends a non-enchanted biped armor piece (plus its untinted leather overlay pass when
/// `overlay_tex_layer` is `Some(...)`) directly as compact [`GpuEntityBoxInstance`] entries.
#[allow(clippy::too_many_arguments)]
pub fn append_armor_layer_box_instances(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    piece: &ArmorPieceSpec,
    wearer: ArmorWearerKind,
    is_riding: bool,
    death_time: f32,
    upside_down_height: Option<f32>,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    leather_overlay_tex_layer: Option<u32>,
    tex_h_override: u16,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let mut model = new_armor_biped(piece.slot.inflation());
    configure_armor_biped(&mut model, piece.slot, anim, wearer, is_riding);
    let mut base_transform =
        armor_wearer_world_transform_with_death(world_pos, anim, wearer, is_riding, death_time);
    if let Some(h) = upside_down_height {
        base_transform = upside_down_world_matrix(world_pos, h, anim.body_yaw_deg) * base_transform;
    }
    let color = piece.resolve_color();
    append_armor_slot_box_instances(
        &model,
        piece.slot,
        base_transform,
        wearer.is_baby(),
        color,
        overlay,
        bl,
        sl,
        tex_layer,
        tex_h_override,
        out,
    );
    if piece.tier == ArmorTier::Leather
        && let Some(ov_layer) = leather_overlay_tex_layer
    {
        append_armor_slot_box_instances(
            &model,
            piece.slot,
            base_transform,
            wearer.is_baby(),
            DEFAULT_COLOR,
            overlay,
            bl,
            sl,
            ov_layer,
            tex_h_override,
            out,
        );
    }
}

/// Extended armor builder with exact `is_riding` (`ModelBiped.java:104-111`), `death_time` 90° tip,
/// and `LayerVillagerArmor` 10px head height for Zombie Villagers.
#[allow(clippy::too_many_arguments)]
pub fn build_armor_layer_mesh_for_wearer_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    piece: &ArmorPieceSpec,
    wearer: ArmorWearerKind,
    is_riding: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ArmorLayerMeshInfo {
    let mut model = new_armor_biped(piece.slot.inflation());
    configure_armor_biped(&mut model, piece.slot, anim, wearer, is_riding);
    let base_transform =
        armor_wearer_world_transform_with_death(world_pos, anim, wearer, is_riding, death_time);
    let color = piece.resolve_color();

    append_armor_slot_parts(
        &model,
        piece.slot,
        base_transform,
        wearer.is_baby(),
        color,
        vertices,
        indices,
    );

    ArmorLayerMeshInfo {
        texture_path: piece.tier.texture_path(piece.slot),
        overlay_texture_path: piece.tier.overlay_texture_path(piece.slot),
        layer_index: piece.slot.layer_index(),
        has_glint: piece.has_glint,
        tint_color: color,
        vertex_count: piece.slot.vertex_count(),
        index_count: piece.slot.index_count(),
    }
}

/// Builds and appends the secondary un-tinted leather overlay pass (`leather_layer_{1,2}_overlay.png`)
/// for a specific [`ArmorWearerKind`] matching `LayerArmorBase.java` lines 61-67.
#[cfg(test)]
fn build_leather_overlay_mesh_for_wearer(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    slot: ArmorLayerSlot,
    has_glint: bool,
    wearer: ArmorWearerKind,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ArmorLayerMeshInfo {
    build_leather_overlay_mesh_for_wearer_ex(
        world_pos, anim, slot, has_glint, wearer, false, 0.0, vertices, indices,
    )
}

/// Extended leather overlay builder forwarding `is_riding`, `death_time`, and ZombieVillager
/// `[8, 8, 8]` head offset identically to [`build_armor_layer_mesh_for_wearer_ex`].
#[allow(clippy::too_many_arguments)]
pub fn build_leather_overlay_mesh_for_wearer_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    slot: ArmorLayerSlot,
    has_glint: bool,
    wearer: ArmorWearerKind,
    is_riding: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ArmorLayerMeshInfo {
    let mut model = new_armor_biped(slot.inflation());
    configure_armor_biped(&mut model, slot, anim, wearer, is_riding);
    let base_transform =
        armor_wearer_world_transform_with_death(world_pos, anim, wearer, is_riding, death_time);
    let overlay_path = ArmorTier::Leather
        .overlay_texture_path(slot)
        .unwrap_or("textures/models/armor/leather_layer_1_overlay.png");

    append_armor_slot_parts(
        &model,
        slot,
        base_transform,
        wearer.is_baby(),
        DEFAULT_COLOR,
        vertices,
        indices,
    );

    ArmorLayerMeshInfo {
        texture_path: overlay_path,
        overlay_texture_path: None,
        layer_index: slot.layer_index(),
        has_glint,
        tint_color: DEFAULT_COLOR,
        vertex_count: slot.vertex_count(),
        index_count: slot.index_count(),
    }
}

/// Builds and appends the secondary un-tinted leather overlay pass (`leather_layer_{1,2}_overlay.png`)
/// matching `LayerArmorBase.java` lines 61-67 (buckles/kneepads that remain un-dyed).
#[cfg(test)]
fn build_leather_overlay_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    slot: ArmorLayerSlot,
    has_glint: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> ArmorLayerMeshInfo {
    build_leather_overlay_mesh_for_wearer(
        world_pos,
        anim,
        slot,
        has_glint,
        ArmorWearerKind::Player,
        vertices,
        indices,
    )
}

// ============================================================================
// 1b. ArmorStand Wearables (`ModelArmorStandArmor`, `LayerCustomHead`, `LayerHeldItem`)
// ============================================================================

/// Configures an exact vanilla 1.8.9 `ModelArmorStandArmor` (`ModelArmorStandArmor.java:20-45`)
/// with 3-axis Euler rotations and exact ArmorStand pivots (`head` at `[0, 1, 0]`, `left_leg` at
/// `[1.9, 11, 0]`, `right_leg` at `[-1.9, 11, 0]`, and `headwear` copied from `head`).
fn configure_armor_stand_armor_biped(
    inflation: f32,
    pose: &crate::map_and_banner::ArmorStandPose,
) -> ModelBiped {
    let mut model = new_armor_biped(inflation);
    let apply_deg = |part: &mut ModelBoxPart, deg: [f32; 3]| {
        part.rotate_x = deg[0].to_radians();
        part.rotate_y = deg[1].to_radians();
        part.rotate_z = deg[2].to_radians();
    };

    // Exact `ModelArmorStandArmor.java:23-44`.
    apply_deg(&mut model.head, pose.head);
    model.head.pivot = [0.0, 1.0, 0.0];
    apply_deg(&mut model.body, pose.body);
    apply_deg(&mut model.left_arm, pose.left_arm);
    apply_deg(&mut model.right_arm, pose.right_arm);
    apply_deg(&mut model.left_leg, pose.left_leg);
    model.left_leg.pivot = [1.9, 11.0, 0.0];
    apply_deg(&mut model.right_leg, pose.right_leg);
    model.right_leg.pivot = [-1.9, 11.0, 0.0];
    model.headwear.copy_angles_from(&model.head);
    model
}

/// Computes `ModelArmorStand.world_transform` composed with optional `pose.is_small` head scaling
/// (`1.4 / 2.0 = 0.70`, `16 * MODEL_SCALE` per `LayerCustomHead.java:41-46`) and
/// `bipedHead.postRender(0.0625F)` (`pivot = [0, 1, 0]`, 3-axis `pose.head` Euler angles `[rx, ry, rz]`).
#[inline]
fn armor_stand_head_post_render(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
) -> Mat4 {
    let root = crate::map_and_banner::ModelArmorStand::world_transform(world_pos, pose.yaw_deg);
    let head_base = if pose.is_small {
        const SMALL_CUSTOM_HEAD_SCALE: f32 = 1.4 / 2.0; // Exact `LayerCustomHead.java:42-44`
        root * Mat4::from_scale(Vec3::splat(SMALL_CUSTOM_HEAD_SCALE))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0))
    } else {
        root
    };
    let mut head = ModelBoxPart::new(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 1.0, 0.0]);
    head.rotate_x = pose.head[0].to_radians();
    head.rotate_y = pose.head[1].to_radians();
    head.rotate_z = pose.head[2].to_radians();
    head_base * head.local_transform(MODEL_SCALE)
}

/// Emits a worn vanilla 1.8.9 `ModelSkeletonHead` (`0`, `1`, `4`: `64×32`, 1 box) or
/// `ModelHumanoidHead` (`2` Zombie, `3` Player: `64×64`, inner `(0, 0)` box + outer `(32, 0)` hat
/// box with `inflate = 0.25`) transformed by `skull_xform`.
fn append_worn_skull_at_transform(
    skull_xform: Mat4,
    skull_type: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let is_humanoid = skull_type == 2 || skull_type == 3;
    let tex_h = if is_humanoid { 64.0 } else { 32.0 };
    vertices.reserve(if is_humanoid {
        2 * BOX_VERTEX_COUNT
    } else {
        BOX_VERTEX_COUNT
    });
    indices.reserve(if is_humanoid {
        2 * BOX_INDEX_COUNT
    } else {
        BOX_INDEX_COUNT
    });

    let skull_inner = ModelBoxPart::new(
        0,
        0,
        [-4.0, -8.0, -4.0],
        [8, 8, 8],
        0.0,
        [0.0, 0.0, 0.0],
    )
    .with_texture_size(64.0, tex_h);
    skull_inner.append_mesh(skull_xform, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);

    if is_humanoid {
        let skull_hat = ModelBoxPart::new(
            32,
            0,
            [-4.0, -8.0, -4.0],
            [8, 8, 8],
            0.25,
            [0.0, 0.0, 0.0],
        )
        .with_texture_size(64.0, 64.0);
        skull_hat.append_mesh(skull_xform, MODEL_SCALE, DEFAULT_COLOR, vertices, indices);
    }
}

#[allow(clippy::too_many_arguments)]
fn append_worn_skull_box_instances_at_transform(
    skull_xform: Mat4,
    skull_type: u8,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let is_humanoid = skull_type == 2 || skull_type == 3;
    let color_u32 = pack_rgba8_unorm(DEFAULT_COLOR);
    let overlay_u32 = pack_rgba8_unorm(overlay);
    let skull_inner = ModelBoxPart::new(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0; 3]);
    out.push(skull_inner.to_gpu_instance(
        skull_xform,
        MODEL_SCALE,
        64,
        64,
        color_u32,
        overlay_u32,
        bl,
        sl,
        0,
        tex_layer,
    ));
    if is_humanoid {
        let skull_hat = ModelBoxPart::new(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.25, [0.0; 3]);
        out.push(skull_hat.to_gpu_instance(
            skull_xform,
            MODEL_SCALE,
            64,
            64,
            color_u32,
            overlay_u32,
            bl,
            sl,
            0,
            tex_layer,
        ));
    }
}

/// GPU-instanced ArmorStand worn skull (`397:0..=4`) matching [`build_armor_stand_worn_skull_mesh`] 1:1.
/// When `precomputed_normal_head_mat` is `Some(m)` (from [`crate::map_and_banner::append_armor_stand_box_instances`]
/// on a non-small ArmorStand), skips recomputing `world_transform` and head Euler rotations!
#[allow(clippy::too_many_arguments)]
pub fn append_armor_stand_worn_skull_box_instances(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    precomputed_normal_head_mat: Option<Mat4>,
    skull_type: u8,
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let head_mat = if !pose.is_small
        && let Some(hm) = precomputed_normal_head_mat
    {
        hm
    } else {
        armor_stand_head_post_render(world_pos, pose)
    };
    let skull_xform = head_mat * Mat4::from_scale(Vec3::splat(1.1875));
    append_worn_skull_box_instances_at_transform(
        skull_xform,
        skull_type,
        [0.0; 4],
        bl,
        sl,
        tex_layer,
        out,
    );
}

/// GPU-instanced humanoid worn skull (`397:0..=4`) matching [`build_worn_skull_mesh_ex`] 1:1.
#[allow(clippy::too_many_arguments)]
pub fn append_worn_skull_box_instances_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    skull_type: u8,
    render_scale: f32,
    is_villager: bool,
    is_baby: bool,
    death_time: f32,
    bl: u8,
    sl: u8,
    overlay: [f32; 4],
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let mut base = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
    let death_deg = crate::mobs::player::death_tip_angle_deg(death_time);
    if death_deg > 0.0 {
        base *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
    }
    base = base
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(Vec3::splat(render_scale))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));
    if anim.is_sneaking {
        base *= Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
    }
    if !is_villager && is_baby {
        base *= Mat4::from_scale(Vec3::splat(0.7))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0));
    }
    let head_pivot_y = if anim.is_sneaking { 1.0 } else { 0.0 };
    let mut head = ModelBoxPart::new(
        0,
        0,
        [-4.0, -8.0, -4.0],
        [8, 8, 8],
        0.0,
        [0.0, head_pivot_y, 0.0],
    );
    head.rotate_x = anim.head_pitch_deg.to_radians();
    head.rotate_y = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg).to_radians();

    let mut skull_xform =
        base * head.local_transform(MODEL_SCALE) * Mat4::from_scale(Vec3::splat(1.1875));
    if is_villager {
        skull_xform *= Mat4::from_translation(Vec3::new(0.0, -0.0625, 0.0));
    }
    append_worn_skull_box_instances_at_transform(
        skull_xform,
        skull_type,
        overlay,
        bl,
        sl,
        tex_layer,
        out,
    );
}

/// Builds and appends an exact vanilla 1.8.9 `ModelArmorStandArmor` layer mesh (`ArmorStandRenderer`
/// + `LayerBipedArmor` + `ModelArmorStandArmor.setRotationAngles`) posed with all 6 ArmorStand
/// 3-axis Euler rotations, exact `1.0` render scale (no `0.9375` player scale), and exact
/// `pose.is_small` child scaling (`0.75×` head + `0.5×` body/limbs).
pub fn build_armor_stand_armor_layer_mesh(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    spec: &ArmorPieceSpec,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let model = configure_armor_stand_armor_biped(spec.slot.inflation(), pose);
    let base_transform =
        crate::map_and_banner::ModelArmorStand::world_transform(world_pos, pose.yaw_deg);
    let color = spec.resolve_color();
    append_armor_slot_parts(
        &model,
        spec.slot,
        base_transform,
        pose.is_small,
        color,
        vertices,
        indices,
    );
}

/// Builds and appends the un-tinted white leather overlay pass (`leather_layer_{1,2}_overlay.png`)
/// for a posed ArmorStand matching `LayerArmorBase.java:61-67` and `ModelArmorStandArmor`.
///
/// Emits nothing when `spec.tier != ArmorTier::Leather`.
pub fn build_armor_stand_leather_overlay_mesh(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    spec: &ArmorPieceSpec,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    if spec.tier != ArmorTier::Leather {
        return;
    }
    let model = configure_armor_stand_armor_biped(spec.slot.inflation(), pose);
    let base_transform =
        crate::map_and_banner::ModelArmorStand::world_transform(world_pos, pose.yaw_deg);
    append_armor_slot_parts(
        &model,
        spec.slot,
        base_transform,
        pose.is_small,
        DEFAULT_COLOR,
        vertices,
        indices,
    );
}

/// Appends a posed ArmorStand armor layer (plus optional untinted leather overlay layer) directly
/// as compact [`GpuEntityBoxInstance`] entries matching [`build_armor_stand_armor_layer_mesh`].
///
/// When `precomputed_root` is `Some(m)` (returned by [`crate::map_and_banner::append_armor_stand_box_instances`]),
/// skips recomputing `ModelArmorStand::world_transform` and only poses the 1–3 cuboids needed for `spec.slot`.
#[allow(clippy::too_many_arguments)]
pub fn append_armor_stand_armor_layer_box_instances(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    precomputed_root: Option<Mat4>,
    spec: &ArmorPieceSpec,
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    leather_overlay_tex_layer: Option<u32>,
    tex_h_override: u16,
    out: &mut Vec<GpuEntityBoxInstance>,
) {
    let base_transform = precomputed_root.unwrap_or_else(|| {
        crate::map_and_banner::ModelArmorStand::world_transform(world_pos, pose.yaw_deg)
    });
    let inf = spec.slot.inflation();
    let color_u32 = pack_rgba8_unorm(spec.resolve_color());
    let overlay_u32 = pack_rgba8_unorm(overlay);
    let make_part = |u: u32, v: u32, org: [f32; 3], sz: [u32; 3], d: f32, piv: [f32; 3], deg: [f32; 3], mirror: bool| {
        let mut p = ModelBoxPart::new(u, v, org, sz, d, piv);
        p.mirror = mirror;
        p.rotate_x = deg[0].to_radians();
        p.rotate_y = deg[1].to_radians();
        p.rotate_z = deg[2].to_radians();
        p
    };
    let (xform, p0, p1, p2_opt) = match spec.slot {
        ArmorLayerSlot::Helmet => {
            let xf = if pose.is_small {
                base_transform
                    * Mat4::from_scale(Vec3::splat(0.75))
                    * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0))
            } else {
                base_transform
            };
            let head = make_part(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], inf, [0.0, 1.0, 0.0], pose.head, false);
            let hw = make_part(32, 0, [-4.0, -8.0, -4.0], [8, 8, 8], inf + 0.5, [0.0, 1.0, 0.0], pose.head, false);
            (xf, head, hw, None)
        }
        ArmorLayerSlot::Chestplate => {
            let xf = if pose.is_small {
                base_transform
                    * Mat4::from_scale(Vec3::splat(0.5))
                    * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0))
            } else {
                base_transform
            };
            let body = make_part(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], inf, [0.0, 0.0, 0.0], pose.body, false);
            let ra = make_part(40, 16, [-3.0, -2.0, -2.0], [4, 12, 4], inf, [-5.0, 2.0, 0.0], pose.right_arm, false);
            let la = make_part(40, 16, [-1.0, -2.0, -2.0], [4, 12, 4], inf, [5.0, 2.0, 0.0], pose.left_arm, true);
            (xf, body, ra, Some(la))
        }
        ArmorLayerSlot::Leggings => {
            let xf = if pose.is_small {
                base_transform
                    * Mat4::from_scale(Vec3::splat(0.5))
                    * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0))
            } else {
                base_transform
            };
            let body = make_part(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], inf, [0.0, 0.0, 0.0], pose.body, false);
            let rl = make_part(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], inf, [-1.9, 11.0, 0.0], pose.right_leg, false);
            let ll = make_part(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], inf, [1.9, 11.0, 0.0], pose.left_leg, true);
            (xf, body, rl, Some(ll))
        }
        ArmorLayerSlot::Boots => {
            let xf = if pose.is_small {
                base_transform
                    * Mat4::from_scale(Vec3::splat(0.5))
                    * Mat4::from_translation(Vec3::new(0.0, 24.0 * MODEL_SCALE, 0.0))
            } else {
                base_transform
            };
            let rl = make_part(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], inf, [-1.9, 11.0, 0.0], pose.right_leg, false);
            let ll = make_part(0, 16, [-2.0, 0.0, -2.0], [4, 12, 4], inf, [1.9, 11.0, 0.0], pose.left_leg, true);
            (xf, rl, ll, None)
        }
    };
    let m0 = p0.world_matrix(xform, MODEL_SCALE);
    let m1 = if spec.slot == ArmorLayerSlot::Helmet {
        m0
    } else {
        p1.world_matrix(xform, MODEL_SCALE)
    };
    let m2_opt = p2_opt.map(|p2| (p2, p2.world_matrix(xform, MODEL_SCALE)));
    let mut emit_layer = |layer: u32, col_u32: u32| {
        out.push(p0.to_gpu_instance_from_world_mat(m0, MODEL_SCALE, 64, tex_h_override, col_u32, overlay_u32, bl, sl, 0, layer));
        out.push(p1.to_gpu_instance_from_world_mat(m1, MODEL_SCALE, 64, tex_h_override, col_u32, overlay_u32, bl, sl, 0, layer));
        if let Some((p2, m2)) = m2_opt {
            out.push(p2.to_gpu_instance_from_world_mat(m2, MODEL_SCALE, 64, tex_h_override, col_u32, overlay_u32, bl, sl, 0, layer));
        }
    };
    emit_layer(tex_layer, color_u32);
    if spec.tier == ArmorTier::Leather
        && let Some(ov_layer) = leather_overlay_tex_layer
    {
        emit_layer(ov_layer, pack_rgba8_unorm(DEFAULT_COLOR));
    }
}

/// Builds and appends a worn mob/player skull (`397:0..=4`) on an ArmorStand head using exact
/// `ModelArmorStand::world_transform`, `pose.is_small` head scaling (`0.75`, `16 * MODEL_SCALE`),
/// head pivot `[0.0, 1.0, 0.0]`, 3-axis `pose.head` Euler `[rx, ry, rz]`, `scale(1.1875)`
/// (`LayerCustomHead.java:61-82`), and BOTH inner `(0, 0)` and outer `ModelHumanoidHead` `(32, 0)`
/// (`inflate = 0.25`) hat boxes for Zombie (`2`) and Player (`3`) skulls.
pub fn build_armor_stand_worn_skull_mesh(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    skull_type: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // Exact `LayerCustomHead.java:61-82` + `TileEntitySkullRenderer.java:102-109`:
    // `S(1.1875, -1.1875, -1.1875) * S(-1, -1, 1) * Ry(180°) == S(1.1875, 1.1875, 1.1875)`.
    let skull_xform =
        armor_stand_head_post_render(world_pos, pose) * Mat4::from_scale(Vec3::splat(1.1875));
    append_worn_skull_at_transform(skull_xform, skull_type, vertices, indices);
}

/// Builds and appends a worn mob/player skull (`397:0..=4`) on any humanoid head matching
/// `LayerCustomHead.java:35-85` + `ModelHumanoidHead`, supporting exact wearer `render_scale`
/// (`0.9375` player/villager, `1.0` zombie/skeleton/pigzombie, `1.2` wither skeleton),
/// `is_villager` (`+0.0625` skull lift), `!is_villager && is_baby` (`scale(0.7) * T(0, 1, 0)`),
/// and `death_time` 90° sideways tip-over.
#[allow(clippy::too_many_arguments)]
pub fn build_worn_skull_mesh_ex(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    skull_type: u8,
    render_scale: f32,
    is_villager: bool,
    is_baby: bool,
    death_time: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut base = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
    let death_deg = crate::mobs::player::death_tip_angle_deg(death_time);
    if death_deg > 0.0 {
        base *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
    }
    base = base
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(Vec3::splat(render_scale))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));
    if anim.is_sneaking {
        base *= Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
    }
    if !is_villager && is_baby {
        base *= Mat4::from_scale(Vec3::splat(0.7))
            * Mat4::from_translation(Vec3::new(0.0, 16.0 * MODEL_SCALE, 0.0));
    }
    let head_pivot_y = if anim.is_sneaking { 1.0 } else { 0.0 };
    let mut head = ModelBoxPart::new(
        0,
        0,
        [-4.0, -8.0, -4.0],
        [8, 8, 8],
        0.0,
        [0.0, head_pivot_y, 0.0],
    );
    head.rotate_x = anim.head_pitch_deg.to_radians();
    head.rotate_y = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg).to_radians();

    // LayerCustomHead.java lines 61-65: scale(1.1875, -1.1875, -1.1875), then if villager
    // translate(0, +0.0625, 0) in Y-up skull space -> translate(0, -0.0625, 0) in Y-down model space!
    let mut skull_xform =
        base * head.local_transform(MODEL_SCALE) * Mat4::from_scale(Vec3::splat(1.1875));
    if is_villager {
        skull_xform *= Mat4::from_translation(Vec3::new(0.0, -0.0625, 0.0));
    }
    append_worn_skull_at_transform(skull_xform, skull_type, vertices, indices);
}

/// Builds and appends a worn mob/player skull (`397:0..=4`) on a Player head (`PLAYER_RENDER_SCALE`).
#[cfg(test)]
fn build_worn_skull_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    skull_type: u8,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_worn_skull_mesh_ex(
        world_pos,
        anim,
        skull_type,
        PLAYER_RENDER_SCALE,
        false,
        false,
        0.0,
        vertices,
        indices,
    );
}

/// Builds and appends a worn custom head block (`1..=255`, e.g. carved pumpkin `86`) on an
/// ArmorStand head matching `LayerCustomHead.java:50-59` with exact `pose.head` `[rx, ry, rz]`
/// Euler angles, pivot `[0.0, 1.0, 0.0]`, and `pose.is_small` head scaling (`0.75`, `16 * MODEL_SCALE`).
///
/// When `precomputed_normal_head_mat` is `Some(m)` (from [`crate::map_and_banner::append_armor_stand_box_instances`]
/// on a non-small ArmorStand), reuses `m` directly without recomputing `world_transform` and head rotations.
/// Computes the exact world-space matrix for a worn custom head block (`1..=255`, e.g. carved
/// pumpkin `86`) on an ArmorStand head (`LayerCustomHead.java:50-59`) with ZERO `Mat4 * Mat4`
/// multiplies when `precomputed_normal_head_mat` is provided.
#[inline]
#[must_use]
pub fn armor_stand_worn_block_world_matrix(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    precomputed_normal_head_mat: Option<Mat4>,
) -> Mat4 {
    const HEAD_BLOCK_SCALE: f32 = 0.625;
    let head_mat = if !pose.is_small
        && let Some(hm) = precomputed_normal_head_mat
    {
        hm
    } else {
        armor_stand_head_post_render(world_pos, pose)
    };
    Mat4::from_cols(
        head_mat.x_axis * (-HEAD_BLOCK_SCALE),
        head_mat.y_axis * (-HEAD_BLOCK_SCALE),
        head_mat.z_axis * HEAD_BLOCK_SCALE,
        head_mat.w_axis + head_mat.y_axis * (-0.25),
    )
}

pub fn build_armor_stand_worn_block_mesh_ex(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    precomputed_normal_head_mat: Option<Mat4>,
    face_uvs: &crate::held_item_3d::HeldBlockFaceUvs,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let block_mat =
        armor_stand_worn_block_world_matrix(world_pos, pose, precomputed_normal_head_mat);
    crate::wave5_layers::append_centered_shaded_cube(
        block_mat,
        face_uvs,
        DEFAULT_COLOR,
        vertices,
        indices,
    );
}

#[cfg(test)]
fn build_armor_stand_worn_block_mesh(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    face_uvs: &crate::held_item_3d::HeldBlockFaceUvs,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_armor_stand_worn_block_mesh_ex(world_pos, pose, None, face_uvs, vertices, indices);
}

/// Computes the exact world-space `LayerHeldItem` + `ModelArmorStand.postRenderArm` matrix for
/// an ArmorStand's right hand (`pose.right_arm` Euler `[rx, ry, rz]`, pivot `[-5.0, 2.0, 0.0]`,
/// and `pose.is_small` child transform `T(0, 0.625, 0) * Rx(+20°) * S(0.5)`).
///
/// When `precomputed_root` is `Some(m)` (from [`crate::map_and_banner::append_armor_stand_box_instances`]),
/// skips recomputing `ModelArmorStand::world_transform`.
#[must_use]
pub fn armor_stand_held_item_layer_matrix(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    precomputed_root: Option<Mat4>,
) -> Mat4 {
    let mut base = precomputed_root.unwrap_or_else(|| {
        crate::map_and_banner::ModelArmorStand::world_transform(world_pos, pose.yaw_deg)
    });
    if pose.is_small {
        // Exact `LayerHeldItem.java:28-33`:
        // `translate(0, 0.625, 0); rotate(-20, -1, 0, 0); scale(0.5, 0.5, 0.5);`
        base *= Mat4::from_translation(Vec3::new(0.0, 0.625, 0.0))
            * crate::box_mesh::fast_rot_x(20.0_f32.to_radians())
            * Mat4::from_scale(Vec3::splat(0.5));
    }

    let arm_mat = ModelBoxPart::world_matrix_from_pose(
        base,
        MODEL_SCALE,
        [-5.0, 2.0, 0.0],
        pose.right_arm[0].to_radians(),
        pose.right_arm[1].to_radians(),
        pose.right_arm[2].to_radians(),
    );
    Mat4::from_cols(
        arm_mat.x_axis,
        arm_mat.y_axis,
        arm_mat.z_axis,
        arm_mat.w_axis
            + arm_mat.x_axis * (-0.0625)
            + arm_mat.y_axis * 0.4375
            + arm_mat.z_axis * 0.0625,
    )
}

/// Builds and appends a third-person held block or item in an ArmorStand's right hand matching
/// `LayerHeldItem.java:28-36` + `ModelArmorStand.postRenderArm`.
#[cfg(test)]
fn build_armor_stand_held_item_mesh(
    world_pos: [f32; 3],
    pose: &crate::map_and_banner::ArmorStandPose,
    item: &crate::held_item_3d::ThirdPersonHeldItem,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> Option<crate::held_item_3d::HeldItemTextureKind> {
    if item.item_id <= 0 {
        return None;
    }
    let layer_held_mat = armor_stand_held_item_layer_matrix(world_pos, pose, None);
    crate::held_item_3d::append_third_person_held_item_at_matrix(
        layer_held_mat,
        item,
        vertices,
        indices,
    )
}

// ============================================================================
// 2. Physics-Driven Player Cape (LayerCape + EntityPlayer chasing spring)
// ============================================================================

/// Exact Minecraft 1.8.9 player cape chasing-spring and walk-bobbing physics state.
///
/// Mirrors `EntityPlayer`'s `chasingPosX/Y/Z`, `cameraYaw`, and `distanceWalkedModified` fields
/// updated at 20 TPS and interpolated with `partial_ticks` inside `LayerCape.doRenderLayer`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CapePhysicsState {
    /// Player world position on the previous tick (`prevPosX/Y/Z`).
    pub prev_pos: [f64; 3],
    /// Player world position on the current tick (`posX/Y/Z`).
    pub pos: [f64; 3],
    /// Trailing spring anchor on the previous tick (`prevChasingPosX/Y/Z`).
    pub prev_chasing_pos: [f64; 3],
    /// Trailing spring anchor on the current tick (`chasingPosX/Y/Z`).
    pub chasing_pos: [f64; 3],
    /// Previous tick body yaw in degrees (`prevRenderYawOffset`).
    pub prev_render_yaw_offset: f32,
    /// Current tick body yaw in degrees (`renderYawOffset`).
    pub render_yaw_offset: f32,
    /// Previous tick horizontal walk-bob amplitude (`prevCameraYaw`, in `0.0..=0.1`).
    pub prev_camera_yaw: f32,
    /// Current tick horizontal walk-bob amplitude (`cameraYaw`, in `0.0..=0.1`).
    pub camera_yaw: f32,
    /// Previous tick cumulative walk distance (`prevDistanceWalkedModified`).
    pub prev_distance_walked_modified: f32,
    /// Current tick cumulative walk distance (`distanceWalkedModified`).
    pub distance_walked_modified: f32,
}

impl Default for CapePhysicsState {
    fn default() -> Self {
        Self::at_position([0.0, 0.0, 0.0], 0.0)
    }
}

/// Computed `LayerCape.doRenderLayer` rotation terms (in degrees).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CapeAngles {
    /// Vertical lift + walk bob + sneak offset (`f` / `var20` in `LayerCape`).
    pub vertical_lift_deg: f32,
    /// Forward speed lift (`f1` / `var21`, clamped to `0.0..=150.0`).
    pub forward_lift_deg: f32,
    /// Sideways sway (`f2` / `var22`).
    pub sideways_sway_deg: f32,
    /// Total X rotation applied to the cape (`6.0 + forward_lift_deg / 2.0 + vertical_lift_deg`).
    pub x_rot_deg: f32,
    /// Z roll rotation applied to the cape (`sideways_sway_deg / 2.0`).
    pub z_rot_deg: f32,
    /// Y twist rotation applied to the cape (`-sideways_sway_deg / 2.0`).
    pub y_rot_deg: f32,
}

impl CapePhysicsState {
    /// Initializes cape physics at rest at `pos` with facing yaw `body_yaw_deg`.
    #[must_use]
    pub const fn at_position(pos: [f64; 3], body_yaw_deg: f32) -> Self {
        Self {
            prev_pos: pos,
            pos,
            prev_chasing_pos: pos,
            chasing_pos: pos,
            prev_render_yaw_offset: body_yaw_deg,
            render_yaw_offset: body_yaw_deg,
            prev_camera_yaw: 0.0,
            camera_yaw: 0.0,
            prev_distance_walked_modified: 0.0,
            distance_walked_modified: 0.0,
        }
    }

    /// Advances the cape physics by one 20 TPS game tick to `new_pos` and `new_body_yaw_deg`.
    ///
    /// Follows `EntityPlayer.onUpdate` lines 237-270 (chasing spring with `0.25` convergence and
    /// `10.0`-block teleport snap) and `EntityPlayer.onLivingUpdate` lines 469-483 (`cameraYaw`
    /// horizontal walk bob smoothing).
    pub fn tick(&mut self, new_pos: [f64; 3], new_body_yaw_deg: f32, on_ground: bool) {
        let move_dx = new_pos[0] - self.pos[0];
        let move_dz = new_pos[2] - self.pos[2];
        let horiz_speed = (move_dx * move_dx + move_dz * move_dz).sqrt() as f32;

        self.prev_pos = self.pos;
        self.pos = new_pos;

        self.prev_render_yaw_offset = self.render_yaw_offset;
        self.render_yaw_offset = new_body_yaw_deg;

        self.prev_chasing_pos = self.chasing_pos;
        for axis in 0..3 {
            let delta = self.pos[axis] - self.chasing_pos[axis];
            if delta.abs() > CAPE_CHASE_TELEPORT_LIMIT {
                self.prev_chasing_pos[axis] = self.pos[axis];
                self.chasing_pos[axis] = self.pos[axis];
            } else {
                self.chasing_pos[axis] += delta * CAPE_CHASE_SPRING_FACTOR;
            }
        }

        // Entity.moveEntity: distanceWalkedModified += sqrt(dx^2 + dz^2) * 0.6.
        self.prev_distance_walked_modified = self.distance_walked_modified;
        if horiz_speed <= CAPE_CHASE_TELEPORT_LIMIT as f32 {
            self.distance_walked_modified += horiz_speed * 0.6;
        }

        // EntityPlayer.onLivingUpdate lines 469-483: cameraYaw smoothing.
        self.prev_camera_yaw = self.camera_yaw;
        let target_camera_yaw = if on_ground {
            horiz_speed.min(0.1)
        } else {
            0.0
        };
        self.camera_yaw += (target_camera_yaw - self.camera_yaw) * 0.4;
    }

    /// Evaluates exact `LayerCape.doRenderLayer` cape rotation angles at `partial_ticks` (`0.0..=1.0`).
    #[must_use]
    pub fn compute_angles(&self, partial_ticks: f32, is_sneaking: bool) -> CapeAngles {
        let pt = partial_ticks.clamp(0.0, 1.0);
        let pt64 = f64::from(pt);

        // LayerCape.java lines 22-24: interpolated (chasingPos - pos).
        let d0 = lerp_f64(self.prev_chasing_pos[0], self.chasing_pos[0], pt64)
            - lerp_f64(self.prev_pos[0], self.pos[0], pt64);
        let d1 = lerp_f64(self.prev_chasing_pos[1], self.chasing_pos[1], pt64)
            - lerp_f64(self.prev_pos[1], self.pos[1], pt64);
        let d2 = lerp_f64(self.prev_chasing_pos[2], self.chasing_pos[2], pt64)
            - lerp_f64(self.prev_pos[2], self.pos[2], pt64);

        // LayerCape.java lines 25-27: shortest-arc yaw interpolation wrapped to `[-180, 180)`.
        let yaw_delta = wrap_degrees(self.render_yaw_offset - self.prev_render_yaw_offset);
        let yaw_deg = self.prev_render_yaw_offset + yaw_delta * pt;
        let yaw_rad = yaw_deg * PI / 180.0;
        let (sy, cy) = crate::box_mesh::fast_sin_cos_f32(yaw_rad);
        let d3 = f64::from(sy);
        let d4 = f64::from(-cy);

        // LayerCape.java lines 28-34: vertical lift, forward speed lift (`>= 0.0`, no 150° cap), sideways sway.
        let mut f = ((d1 as f32) * 10.0).clamp(-6.0, 32.0);
        let f1 = (((d0 * d3 + d2 * d4) as f32) * 100.0).max(0.0);
        let f2 = ((d0 * d4 - d2 * d3) as f32) * 100.0;

        // LayerCape.java lines 36-42: walk bobbing + sneaking +25° lift.
        let camera_yaw = self.prev_camera_yaw + (self.camera_yaw - self.prev_camera_yaw) * pt;
        let walk_dist = self.prev_distance_walked_modified
            + (self.distance_walked_modified - self.prev_distance_walked_modified) * pt;
        f += crate::box_mesh::fast_sin_f32(walk_dist * 6.0) * 32.0 * camera_yaw;
        if is_sneaking {
            f += 25.0;
        }

        CapeAngles {
            vertical_lift_deg: f,
            forward_lift_deg: f1,
            sideways_sway_deg: f2,
            x_rot_deg: 6.0 + f1 / 2.0 + f,
            z_rot_deg: f2 / 2.0,
            y_rot_deg: -f2 / 2.0,
        }
    }
}

/// Computes the `RendererLivingEntity` base matrix before `ModelBiped.render`'s sneak push/pop.
///
/// Used by `LayerCape`, which runs inside `renderLayers` after `ModelBiped.render` has popped its
/// `translate(0, 0.2, 0)` and instead shifts `bipedCape.rotationPointY = 2.0` when sneaking.
#[inline]
#[must_use]
fn player_layer_base_transform(world_pos: [f32; 3], body_yaw_deg: f32) -> Mat4 {
    let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - body_yaw_deg).to_radians());
    let sc = PLAYER_RENDER_SCALE;
    Mat4::from_cols(
        glam::Vec4::new(-sc * c, 0.0, sc * s, 0.0),
        glam::Vec4::new(0.0, -sc, 0.0, 0.0),
        glam::Vec4::new(sc * s, 0.0, sc * c, 0.0),
        glam::Vec4::new(
            world_pos[0],
            world_pos[1] - sc * LIVING_ENTITY_Y_OFFSET,
            world_pos[2],
            1.0,
        ),
    )
}

pub fn build_wavy_cape_mesh(
    world_pos: [f32;3], anim: &PlayerAnimState, cape: &CapePhysicsState,
    partial_ticks: f32, strength: f32, vertices: &mut Vec<EntityVertex>, indices: &mut Vec<u32>,
) {
    if strength <= 0. {
        let _ = build_cape_mesh(world_pos,anim,cape,partial_ticks,vertices,indices);
        return;
    }
    let angles=cape.compute_angles(partial_ticks,anim.is_sneaking);
    let pitch=angles.x_rot_deg.clamp(9., 83.);
    let side=angles.z_rot_deg.clamp(-28.,28.);
    let transform=player_layer_base_transform(world_pos,anim.body_yaw_deg)
        * Mat4::from_translation(Vec3::new(0.,0.,0.135))
        * crate::box_mesh::fast_rot_x(pitch.to_radians())
        * crate::box_mesh::fast_rot_z(side.to_radians())
        * crate::box_mesh::fast_rot_y((180.-side).to_radians());
    crate::cosmetics::cloth(transform,anim.is_sneaking,anim.age_in_ticks/20.,strength,
        (angles.forward_lift_deg/85.).max(anim.limb_swing_amount),vertices,indices);
}

/// Constructs the exact vanilla 1.8.9 `ModelPlayer.bipedCape` cuboid (`10x16x1` on `64x32`).
#[must_use]
pub const fn new_cape_box(is_sneaking: bool) -> ModelBoxPart {
    // ModelPlayer.java lines 21-23 & 110-114.
    let pivot_y = if is_sneaking { 2.0 } else { 0.0 };
    ModelBoxPart::new(
        0,
        0,
        [-5.0, 0.0, -1.0],
        [10, 16, 1],
        0.0,
        [0.0, pivot_y, 0.0],
    )
    .with_texture_size(CAPE_TEX_WIDTH, CAPE_TEX_HEIGHT)
}

/// Builds and appends the physics-driven 1.8.9 player cape mesh (`10x16x1` on `64x32` sheet).
///
/// Follows `LayerCape.doRenderLayer` lines 20-49:
/// - Translates `(0.0, 0.0, 0.125)` behind the torso back face.
/// - Applies `R_x(6° + f1/2 + f) * R_z(f2/2) * R_y(-f2/2) * R_y(180°)`.
/// - Renders `ModelPlayer.bipedCape` (`pivot_y = 2.0` px when sneaking).
///
/// Emits 24 vertices and 36 indices, and returns the computed [`CapeAngles`].
pub fn build_cape_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    cape: &CapePhysicsState,
    partial_ticks: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> CapeAngles {
    let angles = cape.compute_angles(partial_ticks, anim.is_sneaking);
    let base = player_layer_base_transform(world_pos, anim.body_yaw_deg);

    // LayerCape.java lines 21 & 44-48.
    let cape_transform = base
        * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.125))
        * crate::box_mesh::fast_rot_x(angles.x_rot_deg.to_radians())
        * crate::box_mesh::fast_rot_z(angles.z_rot_deg.to_radians())
        * crate::box_mesh::fast_rot_y((angles.y_rot_deg + 180.0).to_radians());

    let cape_box = new_cape_box(anim.is_sneaking);
    cape_box.append_mesh(
        cape_transform,
        MODEL_SCALE,
        DEFAULT_COLOR,
        vertices,
        indices,
    );

    angles
}

// ============================================================================
// 3. Stuck Arrows (LayerArrow + RenderArrow + JavaRandom)
// ============================================================================

pub use valkyria_core::JavaRandom;

/// Deterministic placement of one arrow embedded inside a model box (`LayerArrow.doRenderLayer`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct StuckArrowPlacement {
    /// Index into the model's `parts` (`boxList`) slice.
    pub part_index: usize,
    /// Local embedding offset `[tx, ty, tz]` in blocks inside the chosen box.
    pub local_offset_blocks: [f32; 3],
    /// Arrow yaw in degrees (`atan2(-nx, -nz)` in `LayerArrow.java` line 47).
    pub yaw_deg: f32,
    /// Arrow pitch in degrees (`atan2(-ny, hypot(-nx, -nz))` in `LayerArrow.java` line 48).
    pub pitch_deg: f32,
}

/// Computes deterministic vanilla 1.8.9 `LayerArrow.doRenderLayer` placements for `arrow_count`
/// stuck arrows across `parts` using `JavaRandom::new(i64::from(entity_id))`.
#[must_use]
pub fn compute_stuck_arrow_placements(
    parts: &[ModelBoxPart],
    entity_id: i32,
    arrow_count: u32,
) -> Vec<StuckArrowPlacement> {
    if arrow_count == 0 || parts.is_empty() {
        return Vec::new();
    }

    let part_count = parts.len() as i32;
    let mut rng = JavaRandom::new(i64::from(entity_id));
    let mut out = Vec::with_capacity(arrow_count as usize);

    for _ in 0..arrow_count {
        // LayerArrow.java lines 30-31: random ModelRenderer from boxList, then random ModelBox.
        let part_index = rng.next_int(part_count) as usize;
        let _cube_index = rng.next_int(1);
        let part = &parts[part_index];

        // LayerArrow.java lines 33-38: uniform point inside un-inflated box [pos1..pos2] / 16.
        let rx = rng.next_float();
        let ry = rng.next_float();
        let rz = rng.next_float();

        let tx = (part.origin[0] + (part.size[0] as f32) * rx) * MODEL_SCALE;
        let ty = (part.origin[1] + (part.size[1] as f32) * ry) * MODEL_SCALE;
        let tz = (part.origin[2] + (part.size[2] as f32) * rz) * MODEL_SCALE;

        // LayerArrow.java lines 40-48: inward-pointing orientation vector and yaw/pitch.
        let vx = -(rx * 2.0 - 1.0);
        let vy = -(ry * 2.0 - 1.0);
        let vz = -(rz * 2.0 - 1.0);
        let horiz = (vx * vx + vz * vz).sqrt();
        let yaw_deg = (f64::from(vx).atan2(f64::from(vz)) * 180.0 / 3.141_592_741_012_573_2) as f32;
        let pitch_deg =
            (f64::from(vy).atan2(f64::from(horiz)) * 180.0 / 3.141_592_741_012_573_2) as f32;

        out.push(StuckArrowPlacement {
            part_index,
            local_offset_blocks: [tx, ty, tz],
            yaw_deg,
            pitch_deg,
        });
    }

    out
}

/// Appends one vanilla `RenderArrow.doRender` crossed-vane arrow mesh transformed by `parent_mat`.
fn append_single_arrow_mesh(
    parent_mat: Mat4,
    yaw_deg: f32,
    pitch_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    // RenderArrow.java lines 24-47.
    let base = parent_mat
        * crate::box_mesh::fast_rot_y((yaw_deg - 90.0).to_radians())
        * crate::box_mesh::fast_rot_z(pitch_deg.to_radians())
        * crate::box_mesh::fast_rot_x(FRAC_PI_4)
        * Mat4::from_scale(Vec3::splat(ARROW_RENDER_SCALE))
        * Mat4::from_translation(Vec3::new(-4.0, 0.0, 0.0));

    // Exact RenderArrow UV coordinates on textures/entity/arrow.png (32x32).
    let (u0, u1) = (0.0_f32, 0.5_f32);
    let (v0, v1) = (0.0_f32, 5.0 / ARROW_TEX_HEIGHT);
    let (fu0, fu1) = (0.0_f32, 5.0 / ARROW_TEX_WIDTH);
    let (fv0, fv1) = (5.0 / ARROW_TEX_HEIGHT, 10.0 / ARROW_TEX_HEIGHT);

    vertices.reserve(STUCK_ARROW_VERTEX_COUNT);
    indices.reserve(STUCK_ARROW_INDEX_COUNT);

    // Back fletching cross-cap (front and back faces, RenderArrow.java lines 49-61).
    append_quad(
        base,
        Vec3::new(-7.0, -2.0, -2.0),
        Vec3::new(-7.0, -2.0, 2.0),
        Vec3::new(-7.0, 2.0, 2.0),
        Vec3::new(-7.0, 2.0, -2.0),
        [fu0, fv0],
        [fu1, fv0],
        [fu1, fv1],
        [fu0, fv1],
        DEFAULT_COLOR,
        vertices,
        indices,
    );
    append_quad(
        base,
        Vec3::new(-7.0, 2.0, -2.0),
        Vec3::new(-7.0, 2.0, 2.0),
        Vec3::new(-7.0, -2.0, 2.0),
        Vec3::new(-7.0, -2.0, -2.0),
        [fu0, fv0],
        [fu1, fv0],
        [fu1, fv1],
        [fu0, fv1],
        DEFAULT_COLOR,
        vertices,
        indices,
    );

    // Four 90-degree rotated shaft/vane quads (RenderArrow.java lines 63-72).
    for i in 0..4 {
        let vane_mat = base * crate::box_mesh::fast_rot_x(((i + 1) as f32) * FRAC_PI_2);
        append_quad(
            vane_mat,
            Vec3::new(-8.0, -2.0, 0.0),
            Vec3::new(8.0, -2.0, 0.0),
            Vec3::new(8.0, 2.0, 0.0),
            Vec3::new(-8.0, 2.0, 0.0),
            [u0, v0],
            [u1, v0],
            [u1, v1],
            [u0, v1],
            DEFAULT_COLOR,
            vertices,
            indices,
        );
    }
}

/// Builds and appends `arrow_count` stuck arrows embedded deterministically into any entity's
/// posed body boxes `parts` (matching `LayerArrow.doRenderLayer`).
///
/// Works for players and any mob model whose posed `ModelBoxPart`s are supplied along with the
/// entity's `entity_base_transform`. Returns the number of arrows emitted.
pub fn build_stuck_arrows_on_parts(
    entity_base_transform: Mat4,
    parts: &[ModelBoxPart],
    entity_id: i32,
    arrow_count: u32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> usize {
    let placements = compute_stuck_arrow_placements(parts, entity_id, arrow_count);
    if placements.is_empty() {
        return 0;
    }

    vertices.reserve(placements.len() * STUCK_ARROW_VERTEX_COUNT);
    indices.reserve(placements.len() * STUCK_ARROW_INDEX_COUNT);

    for p in &placements {
        let part = &parts[p.part_index];
        // LayerArrow.java lines 32 & 39: part.postRender(0.0625F), then translate(tx, ty, tz).
        let arrow_origin_mat = entity_base_transform
            * part.local_transform(MODEL_SCALE)
            * Mat4::from_translation(Vec3::from(p.local_offset_blocks));
        append_single_arrow_mesh(arrow_origin_mat, p.yaw_deg, p.pitch_deg, vertices, indices);
    }

    placements.len()
}

/// Builds and appends `arrow_count` stuck arrows embedded deterministically into a posed
/// Minecraft 1.8.9 player / biped model at `world_pos` (matching `LayerArrow.doRenderLayer`).
///
/// Uses `ModelBiped`'s exact `boxList` construction order
/// (`[head, headwear, body, right_arm, left_arm, right_leg, left_leg]`) and `JavaRandom(entity_id)`
/// so arrows stay fixed to their exact body parts as the entity walks, sneaks, swings, or aims.
///
/// Returns the number of arrows emitted (`arrow_count as usize`).
pub fn build_stuck_arrows_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    entity_id: i32,
    arrow_count: u32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) -> usize {
    if arrow_count == 0 {
        return 0;
    }

    let mut model = ModelBiped::new_player();
    model.set_rotation_angles(anim);
    let base_transform = ModelBiped::world_transform(world_pos, anim);

    // Exact ModelBiped constructor boxList order (ModelBiped.java lines 31-53).
    let parts = [
        model.head,
        model.headwear,
        model.body,
        model.right_arm,
        model.left_arm,
        model.right_leg,
        model.left_leg,
    ];

    build_stuck_arrows_on_parts(
        base_transform,
        &parts,
        entity_id,
        arrow_count,
        vertices,
        indices,
    )
}

// ============================================================================
// Internal helpers
// ============================================================================

#[inline]
fn lerp_f64(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biped::build_player_mesh;

    fn assert_mesh_integrity(label: &str, vertices: &[EntityVertex], indices: &[u32], check_cuboids: bool) {
        assert!(!vertices.is_empty(), "{label}: empty vertices");
        assert!(!indices.is_empty(), "{label}: empty indices");
        assert_eq!(indices.len() % 3, 0, "{label}: indices not multiple of 3");
        for &idx in indices {
            assert!(
                (idx as usize) < vertices.len(),
                "{label}: out-of-bounds index {idx} >= {}",
                vertices.len()
            );
        }
        for (i, v) in vertices.iter().enumerate() {
            assert!(v.pos.iter().all(|c| c.is_finite()), "{label}: non-finite pos at {i}");
            assert!(v.uv.iter().all(|c| c.is_finite()), "{label}: non-finite uv at {i}");
            assert!(v.normal.iter().all(|c| c.is_finite()), "{label}: non-finite normal at {i}");
            assert!(v.color.iter().all(|c| c.is_finite()), "{label}: non-finite color at {i}");
            assert!(
                (0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]),
                "{label}: UV out of [0, 1] at {i}: {:?}",
                v.uv
            );
            let n_len = Vec3::from(v.normal).length();
            assert!(
                (n_len - 1.0).abs() < 1e-4,
                "{label}: non-unit normal at {i}: {n_len}"
            );
        }
        if check_cuboids {
            assert_eq!(vertices.len() % BOX_VERTEX_COUNT, 0);
            assert_eq!(indices.len() % BOX_INDEX_COUNT, 0);
            for box_verts in vertices.chunks_exact(BOX_VERTEX_COUNT) {
                let center = box_verts.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>()
                    / (BOX_VERTEX_COUNT as f32);
                for face in 0..6 {
                    let q = &box_verts[face * 4..(face + 1) * 4];
                    let fc = (Vec3::from(q[0].pos)
                        + Vec3::from(q[1].pos)
                        + Vec3::from(q[2].pos)
                        + Vec3::from(q[3].pos))
                        * 0.25;
                    assert!(
                        Vec3::from(q[0].normal).dot(fc - center) > 0.0,
                        "{label}: face {face} normal points inward"
                    );
                }
            }
        }
    }

    fn bounds(verts: &[EntityVertex]) -> (Vec3, Vec3) {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for v in verts {
            let p = Vec3::from(v.pos);
            min = min.min(p);
            max = max.max(p);
        }
        (min, max)
    }

    #[test]
    fn armor_tiers_slots_item_ids_and_texture_paths_match_1_8_9() {
        assert_eq!(ArmorTier::ALL.len(), 5);
        assert_eq!(ArmorLayerSlot::ALL.len(), 4);

        let expected_names = ["leather", "chainmail", "iron", "gold", "diamond"];
        for (tier, name) in ArmorTier::ALL.iter().zip(expected_names.iter()) {
            assert_eq!(tier.material_name(), *name);
            assert_eq!(
                tier.texture_path(ArmorLayerSlot::Helmet),
                format!("textures/models/armor/{name}_layer_1.png")
            );
            assert_eq!(
                tier.texture_path(ArmorLayerSlot::Chestplate),
                format!("textures/models/armor/{name}_layer_1.png")
            );
            assert_eq!(
                tier.texture_path(ArmorLayerSlot::Leggings),
                format!("textures/models/armor/{name}_layer_2.png")
            );
            assert_eq!(
                tier.texture_path(ArmorLayerSlot::Boots),
                format!("textures/models/armor/{name}_layer_1.png")
            );
        }

        // Leather has overlay texture paths; metal/diamond tiers do not.
        assert_eq!(
            ArmorTier::Leather.overlay_texture_path(ArmorLayerSlot::Helmet),
            Some("textures/models/armor/leather_layer_1_overlay.png")
        );
        assert_eq!(
            ArmorTier::Leather.overlay_texture_path(ArmorLayerSlot::Leggings),
            Some("textures/models/armor/leather_layer_2_overlay.png")
        );
        assert_eq!(ArmorTier::Diamond.overlay_texture_path(ArmorLayerSlot::Helmet), None);

        // Slot inflation & vanilla slot ID roundtrip.
        assert_eq!(ArmorLayerSlot::Helmet.inflation(), 1.0);
        assert_eq!(ArmorLayerSlot::Chestplate.inflation(), 1.0);
        assert_eq!(ArmorLayerSlot::Leggings.inflation(), 0.5);
        assert_eq!(ArmorLayerSlot::Boots.inflation(), 1.0);
        for slot in ArmorLayerSlot::ALL {
            assert_eq!(ArmorLayerSlot::from_vanilla_slot_id(slot.vanilla_slot_id()), Some(slot));
        }
        assert_eq!(ArmorLayerSlot::from_vanilla_slot_id(0), None);
        assert_eq!(ArmorLayerSlot::from_vanilla_slot_id(5), None);

        // Exact 1.8.9 item IDs 298..=317.
        assert_eq!(ArmorTier::from_item_id(298), Some((ArmorTier::Leather, ArmorLayerSlot::Helmet)));
        assert_eq!(ArmorTier::from_item_id(304), Some((ArmorTier::Chainmail, ArmorLayerSlot::Leggings)));
        assert_eq!(ArmorTier::from_item_id(307), Some((ArmorTier::Iron, ArmorLayerSlot::Chestplate)));
        assert_eq!(ArmorTier::from_item_id(313), Some((ArmorTier::Diamond, ArmorLayerSlot::Boots)));
        assert_eq!(ArmorTier::from_item_id(314), Some((ArmorTier::Gold, ArmorLayerSlot::Helmet)));
        assert_eq!(ArmorTier::from_item_id(297), None);
        assert_eq!(ArmorTier::from_item_id(318), None);
    }

    #[test]
    fn armor_64x32_uvs_counts_and_layer_inflation_nesting() {
        let pos = [4.0, 64.0, -2.0];
        let anim = PlayerAnimState::default();

        // Build player mesh for nesting comparison.
        let mut player_v = Vec::new();
        let mut player_i = Vec::new();
        build_player_mesh(pos, &anim, &mut player_v, &mut player_i);
        // Player body is part index 1 (head=0, body=1, right_arm=2, left_arm=3, right_leg=4, left_leg=5, headwear=6).
        let (p_body_min, p_body_max) = bounds(&player_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT]);
        let (p_leg_min, p_leg_max) = bounds(&player_v[4 * BOX_VERTEX_COUNT..5 * BOX_VERTEX_COUNT]);

        // Build all 4 armor slots.
        let mut helm_v = Vec::new();
        let mut helm_i = Vec::new();
        let helm_info = build_armor_layer_mesh_for_wearer_ex(
            pos,
            &anim,
            &ArmorPieceSpec::new(ArmorTier::Diamond, ArmorLayerSlot::Helmet).with_glint(true),
            ArmorWearerKind::Player,
            false,
            0.0,
            &mut helm_v,
            &mut helm_i,
        );
        assert_eq!(helm_v.len(), HELMET_VERTEX_COUNT);
        assert_eq!(helm_i.len(), HELMET_INDEX_COUNT);
        assert!(helm_info.has_glint);
        assert_eq!(helm_info.layer_index, 1);
        assert_mesh_integrity("DiamondHelmet", &helm_v, &helm_i, true);

        // Verify helmet front face UV on 64x32 sheet: head front is pixels [8..16, 8..16] / (64, 32).
        let front_quad = &helm_v[4 * 4..5 * 4];
        let u_min = front_quad.iter().map(|v| v.uv[0]).fold(f32::INFINITY, f32::min);
        let u_max = front_quad.iter().map(|v| v.uv[0]).fold(f32::NEG_INFINITY, f32::max);
        let v_min = front_quad.iter().map(|v| v.uv[1]).fold(f32::INFINITY, f32::min);
        let v_max = front_quad.iter().map(|v| v.uv[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((u_min - 8.0 / 64.0).abs() < 1e-6);
        assert!((u_max - 16.0 / 64.0).abs() < 1e-6);
        assert!((v_min - 8.0 / 32.0).abs() < 1e-6);
        assert!((v_max - 16.0 / 32.0).abs() < 1e-6);

        let mut chest_v = Vec::new();
        let mut chest_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(
            pos,
            &anim,
            &ArmorPieceSpec::new(ArmorTier::Iron, ArmorLayerSlot::Chestplate),
            ArmorWearerKind::Player,
            false,
            0.0,
            &mut chest_v,
            &mut chest_i,
        );
        assert_eq!(chest_v.len(), CHESTPLATE_VERTEX_COUNT);
        assert_eq!(chest_i.len(), CHESTPLATE_INDEX_COUNT);
        assert_mesh_integrity("IronChestplate", &chest_v, &chest_i, true);

        let mut legs_v = Vec::new();
        let mut legs_i = Vec::new();
        let legs_info = build_armor_layer_mesh_for_wearer_ex(
            pos,
            &anim,
            &ArmorPieceSpec::new(ArmorTier::Gold, ArmorLayerSlot::Leggings),
            ArmorWearerKind::Player,
            false,
            0.0,
            &mut legs_v,
            &mut legs_i,
        );
        assert_eq!(legs_v.len(), LEGGINGS_VERTEX_COUNT);
        assert_eq!(legs_i.len(), LEGGINGS_INDEX_COUNT);
        assert_eq!(legs_info.layer_index, 2);
        assert_mesh_integrity("GoldLeggings", &legs_v, &legs_i, true);

        let mut boots_v = Vec::new();
        let mut boots_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(
            pos,
            &anim,
            &ArmorPieceSpec::new(ArmorTier::Chainmail, ArmorLayerSlot::Boots),
            ArmorWearerKind::Player,
            false,
            0.0,
            &mut boots_v,
            &mut boots_i,
        );
        assert_eq!(boots_v.len(), BOOTS_VERTEX_COUNT);
        assert_eq!(boots_i.len(), BOOTS_INDEX_COUNT);
        assert_mesh_integrity("ChainmailBoots", &boots_v, &boots_i, true);

        // Verify strict non-clipping inflation hierarchy:
        // Player body (0.0) < Leggings body (0.5) < Chestplate body (1.0).
        let (l_body_min, l_body_max) = bounds(&legs_v[..BOX_VERTEX_COUNT]);
        let (c_body_min, c_body_max) = bounds(&chest_v[..BOX_VERTEX_COUNT]);
        assert!(l_body_min.x < p_body_min.x && l_body_max.x > p_body_max.x);
        assert!(l_body_min.z < p_body_min.z && l_body_max.z > p_body_max.z);
        assert!(c_body_min.x < l_body_min.x && c_body_max.x > l_body_max.x);
        assert!(c_body_min.z < l_body_min.z && c_body_max.z > l_body_max.z);

        // Player right leg (0.0) < Leggings right leg (0.5) < Boots right leg (1.0).
        let (l_leg_min, l_leg_max) = bounds(&legs_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT]);
        let (b_leg_min, b_leg_max) = bounds(&boots_v[..BOX_VERTEX_COUNT]);
        assert!(l_leg_min.x < p_leg_min.x && l_leg_max.x > p_leg_max.x);
        assert!(b_leg_min.x < l_leg_min.x && b_leg_max.x > l_leg_max.x);
    }

    #[test]
    fn leather_default_and_custom_nbt_dye_tint_and_overlay_and_glint() {
        let anim = PlayerAnimState::default();

        // Default undyed leather (#A06540).
        let mut v_def = Vec::new();
        let mut i_def = Vec::new();
        let info_def = build_armor_layer_mesh_for_wearer_ex(
            [0.0; 3],
            &anim,
            &ArmorPieceSpec::new(ArmorTier::Leather, ArmorLayerSlot::Chestplate),
            ArmorWearerKind::Player,
            false,
            0.0,
            &mut v_def,
            &mut i_def,
        );
        let expected_default = leather_color_to_rgba(0xA06540);
        assert!((expected_default[0] - 0xA0 as f32 / 255.0).abs() < 1e-6);
        assert!((expected_default[1] - 0x65 as f32 / 255.0).abs() < 1e-6);
        assert!((expected_default[2] - 0x40 as f32 / 255.0).abs() < 1e-6);
        assert_eq!(info_def.tint_color, expected_default);
        assert!(v_def.iter().all(|v| v.color == expected_default));

        // Custom NBT display.color dye (#3399FF) + enchantment glint.
        let mut v_dyed = Vec::new();
        let mut i_dyed = Vec::new();
        let spec_dyed = ArmorPieceSpec::from_item_id(299, Some(0x3399FF), true).unwrap();
        let info_dyed = build_armor_layer_mesh_for_wearer_ex(
            [0.0; 3],
            &anim,
            &spec_dyed,
            ArmorWearerKind::Player,
            false,
            0.0,
            &mut v_dyed,
            &mut i_dyed,
        );
        let expected_dyed = [0x33 as f32 / 255.0, 0x99 as f32 / 255.0, 1.0, 1.0];
        assert_eq!(info_dyed.tint_color, expected_dyed);
        assert!(info_dyed.has_glint);
        assert_eq!(
            info_dyed.overlay_texture_path,
            Some("textures/models/armor/leather_layer_1_overlay.png")
        );
        assert!(v_dyed.iter().all(|v| v.color == expected_dyed));

        // Leather overlay pass stays neutral white.
        let mut v_ov = Vec::new();
        let mut i_ov = Vec::new();
        let info_ov = build_leather_overlay_mesh(
            [0.0; 3],
            &anim,
            ArmorLayerSlot::Chestplate,
            true,
            &mut v_ov,
            &mut i_ov,
        );
        assert_eq!(info_ov.texture_path, "textures/models/armor/leather_layer_1_overlay.png");
        assert!(v_ov.iter().all(|v| v.color == DEFAULT_COLOR));

        // Non-leather ignores any dye color and remains white.
        let non_leather = ArmorPieceSpec::new(ArmorTier::Diamond, ArmorLayerSlot::Helmet)
            .with_dye_rgb(0xFF0000);
        assert_eq!(non_leather.resolve_color(), DEFAULT_COLOR);

        // Enchantment glint UV matrices scroll with age_in_ticks and differ between passes 0 and 1.
        let g0_t0 = armor_glint_uv_transform(0.0, 0);
        let g0_t20 = armor_glint_uv_transform(20.0, 0);
        let g1_t20 = armor_glint_uv_transform(20.0, 1);
        assert_ne!(g0_t0, g0_t20);
        assert_ne!(g0_t20, g1_t20);
    }

    #[test]
    fn armor_tracks_player_animations_identically_without_lag() {
        let poses = [
            PlayerAnimState {
                head_yaw_deg: 45.0,
                head_pitch_deg: -30.0,
                body_yaw_deg: 15.0,
                ..Default::default()
            },
            PlayerAnimState {
                limb_swing: 9.5,
                limb_swing_amount: 0.9,
                age_in_ticks: 55.0,
                is_sneaking: true,
                ..Default::default()
            },
            PlayerAnimState {
                swing_progress: 0.45,
                held_item_right: 3, // sword block-hit
                ..Default::default()
            },
            PlayerAnimState {
                head_yaw_deg: -35.0,
                head_pitch_deg: 20.0,
                aimed_bow: true,
                ..Default::default()
            },
        ];

        for (idx, anim) in poses.iter().enumerate() {
            let mut player_model = ModelBiped::new_player();
            player_model.set_rotation_angles(anim);

            let mut armor_l1 = new_armor_biped(ARMOR_LAYER_1_INFLATE);
            armor_l1.set_rotation_angles(anim);

            let mut armor_l2 = new_armor_biped(ARMOR_LAYER_2_INFLATE);
            armor_l2.set_rotation_angles(anim);

            let check_match = |p: &ModelBoxPart, a: &ModelBoxPart, name: &str| {
                assert_eq!(p.pivot, a.pivot, "pose {idx} {name} pivot mismatch");
                assert!((p.rotate_x - a.rotate_x).abs() < 1e-6, "pose {idx} {name} rx mismatch");
                assert!((p.rotate_y - a.rotate_y).abs() < 1e-6, "pose {idx} {name} ry mismatch");
                assert!((p.rotate_z - a.rotate_z).abs() < 1e-6, "pose {idx} {name} rz mismatch");
            };

            for armor in [&armor_l1, &armor_l2] {
                check_match(&player_model.head, &armor.head, "head");
                check_match(&player_model.headwear, &armor.headwear, "headwear");
                check_match(&player_model.body, &armor.body, "body");
                check_match(&player_model.right_arm, &armor.right_arm, "right_arm");
                check_match(&player_model.left_arm, &armor.left_arm, "left_arm");
                check_match(&player_model.right_leg, &armor.right_leg, "right_leg");
                check_match(&player_model.left_leg, &armor.left_leg, "left_leg");
            }
        }
    }

    #[test]
    fn cape_physics_spring_forward_lift_sway_sneak_bob_and_uvs() {
        let mut cape = CapePhysicsState::at_position([0.0, 64.0, 0.0], 0.0);
        let anim_idle = PlayerAnimState::default();

        // At rest: f = 0, f1 = 0, f2 = 0 -> x_rot = 6.0 deg.
        let mut v_idle = Vec::new();
        let mut i_idle = Vec::new();
        let a_idle = build_cape_mesh([0.0, 64.0, 0.0], &anim_idle, &cape, 1.0, &mut v_idle, &mut i_idle);
        assert_eq!(v_idle.len(), CAPE_VERTEX_COUNT);
        assert_eq!(i_idle.len(), CAPE_INDEX_COUNT);
        assert_mesh_integrity("CapeIdle", &v_idle, &i_idle, true);
        assert!((a_idle.x_rot_deg - 6.0).abs() < 1e-5);
        assert!(a_idle.forward_lift_deg.abs() < 1e-5);
        assert!(a_idle.sideways_sway_deg.abs() < 1e-5);

        // Verify exact 10x16x1 on 64x32 outer cape UV region ([1..11]/64, [1..17]/32) on front quad (index 4).
        let outer_quad = &v_idle[4 * 4..5 * 4];
        let u_min = outer_quad.iter().map(|v| v.uv[0]).fold(f32::INFINITY, f32::min);
        let u_max = outer_quad.iter().map(|v| v.uv[0]).fold(f32::NEG_INFINITY, f32::max);
        let v_min = outer_quad.iter().map(|v| v.uv[1]).fold(f32::INFINITY, f32::min);
        let v_max = outer_quad.iter().map(|v| v.uv[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((u_min - 1.0 / 64.0).abs() < 1e-6);
        assert!((u_max - 11.0 / 64.0).abs() < 1e-6);
        assert!((v_min - 1.0 / 32.0).abs() < 1e-6);
        assert!((v_max - 17.0 / 32.0).abs() < 1e-6);

        // Outer cape face normal at yaw=0 (player facing South +Z) points North (-Z, away from back).
        let outer_normal = Vec3::from(outer_quad[0].normal);
        assert!(outer_normal.z < -0.9, "cape outer normal should face backward (-Z): {outer_normal}");

        // Sneaking adds exact +25 deg to x_rot and lowers cape pivot by 2px.
        let a_sneak = cape.compute_angles(1.0, true);
        assert!((a_sneak.x_rot_deg - 31.0).abs() < 1e-5);
        let mut v_sneak = Vec::new();
        let mut i_sneak = Vec::new();
        build_cape_mesh(
            [0.0, 64.0, 0.0],
            &PlayerAnimState {
                is_sneaking: true,
                ..Default::default()
            },
            &cape,
            1.0,
            &mut v_sneak,
            &mut i_sneak,
        );
        assert_mesh_integrity("CapeSneak", &v_sneak, &i_sneak, true);
        let (_, max_idle) = bounds(&v_idle);
        let (_, max_sneak) = bounds(&v_sneak);
        assert!(
            max_sneak.y < max_idle.y - 0.05,
            "sneaking should lower cape top: idle={}, sneak={}",
            max_idle.y,
            max_sneak.y
        );

        // Vertical fall/climb delta clamps to [-6.0, 32.0].
        let mut vert_cape = CapePhysicsState::at_position([0.0, 64.0, 0.0], 0.0);
        vert_cape.chasing_pos[1] = 69.0; // falling fast -> d1 = +5 -> 50 clamped to 32
        vert_cape.prev_chasing_pos[1] = 69.0;
        assert!((vert_cape.compute_angles(1.0, false).vertical_lift_deg - 32.0).abs() < 1e-5);
        vert_cape.chasing_pos[1] = 62.0; // rising fast -> d1 = -2 -> -20 clamped to -6
        vert_cape.prev_chasing_pos[1] = 62.0;
        assert!((vert_cape.compute_angles(1.0, false).vertical_lift_deg - (-6.0)).abs() < 1e-5);

        // Sprint forward along South (+Z at yaw=0): chasing spring trails behind, producing positive lift.
        for step in 1..=8 {
            cape.tick([0.0, 64.0, step as f64 * 0.28], 0.0, true);
        }
        let a_run = cape.compute_angles(1.0, false);
        assert!(
            a_run.forward_lift_deg > 30.0 && a_run.forward_lift_deg <= CAPE_MAX_FORWARD_LIFT,
            "sprinting should lift cape forward: {:?}",
            a_run
        );
        assert!(a_run.x_rot_deg > a_idle.x_rot_deg + 15.0);

        // Walk bobbing varies with partial_ticks / distance_walked_modified.
        let mut bob_cape = CapePhysicsState::at_position([0.0, 64.0, 0.0], 0.0);
        bob_cape.camera_yaw = 0.1;
        bob_cape.prev_camera_yaw = 0.1;
        bob_cape.distance_walked_modified = PI / 12.0; // sin(6 * PI/12) = sin(PI/2) = +1 -> +3.2 deg
        bob_cape.prev_distance_walked_modified = PI / 12.0;
        let a_bob_hi = bob_cape.compute_angles(1.0, false);
        assert!((a_bob_hi.vertical_lift_deg - 3.2).abs() < 1e-4);

        // Exact LayerCape.java:34: forward lift `f1` is clamped to `>= 0.0` with no 150° upper cap,
        // and yaw interpolation wraps across the ±180° boundary.
        let mut fast_cape = CapePhysicsState::at_position([0.0, 64.0, 0.0], 0.0);
        fast_cape.pos = [0.0, 64.0, 5.0];
        fast_cape.prev_pos = [0.0, 64.0, 5.0];
        fast_cape.chasing_pos = [0.0, 64.0, 0.0];
        fast_cape.prev_chasing_pos = [0.0, 64.0, 0.0];
        let a_fast = fast_cape.compute_angles(1.0, false);
        assert!((a_fast.forward_lift_deg - 500.0).abs() < 1e-4, "got {}", a_fast.forward_lift_deg);

        // Yaw wrap across +179° -> -179° interpolates smoothly through 180° instead of flipping to 0°.
        let mut wrap_cape = CapePhysicsState::at_position([0.0, 64.0, 0.0], 179.0);
        wrap_cape.prev_render_yaw_offset = 179.0;
        wrap_cape.render_yaw_offset = -179.0;
        wrap_cape.pos = [0.0, 64.0, -1.0];
        wrap_cape.prev_pos = [0.0, 64.0, -1.0];
        wrap_cape.chasing_pos = [0.0, 64.0, 0.0];
        wrap_cape.prev_chasing_pos = [0.0, 64.0, 0.0];
        let a_wrap = wrap_cape.compute_angles(0.5, false);
        assert!(a_wrap.forward_lift_deg > 90.0, "expected smooth wrap at 180°, got {:?}", a_wrap);

        // Sideways strafing (moving East +X while facing South yaw=0) induces non-zero sideways sway f2.
        let mut strafe_cape = CapePhysicsState::at_position([0.0, 64.0, 0.0], 0.0);
        strafe_cape.tick([0.25, 64.0, 0.0], 0.0, true);
        let a_strafe = strafe_cape.compute_angles(1.0, false);
        assert!(a_strafe.sideways_sway_deg.abs() > 10.0);
        assert!((a_strafe.z_rot_deg - (-a_strafe.y_rot_deg)).abs() < 1e-5);

        // Teleport (>10 blocks) snaps chasing_pos to new pos immediately without bogus spike.
        let mut tp_cape = CapePhysicsState::at_position([0.0, 64.0, 0.0], 0.0);
        tp_cape.tick([100.0, 64.0, -50.0], 0.0, true);
        assert_eq!(tp_cape.chasing_pos, [100.0, 64.0, -50.0]);
        assert_eq!(tp_cape.prev_chasing_pos, [100.0, 64.0, -50.0]);
    }

    #[test]
    fn stuck_arrows_java_random_determinism_and_valid_geometry() {
        // Verify exact OpenJDK java.util.Random(42) sequence.
        let mut rng = JavaRandom::new(42);
        assert_eq!(rng.next_int(7), 1);
        assert_eq!(rng.next_int(1), 0);
        let f = rng.next_float();
        assert!((f - 0.683_223_4).abs() < 1e-6, "unexpected next_float: {f}");

        // Empty parts slice emits zero arrows safely.
        let mut empty_v = Vec::new();
        let mut empty_i = Vec::new();
        assert_eq!(
            build_stuck_arrows_on_parts(Mat4::IDENTITY, &[], 42, 4, &mut empty_v, &mut empty_i),
            0
        );
        assert!(empty_v.is_empty() && empty_i.is_empty());

        // Arbitrary mob boxes work via build_stuck_arrows_on_parts.
        let mob_parts = [
            ModelBoxPart::new(0, 0, [-4.0, -4.0, -4.0], [8, 8, 8], 0.0, [0.0, 6.0, 0.0]),
            ModelBoxPart::new(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 6.0, 0.0]),
        ];
        let mut mob_v = Vec::new();
        let mut mob_i = Vec::new();
        assert_eq!(
            build_stuck_arrows_on_parts(
                Mat4::from_translation(Vec3::new(0.0, 64.0, 0.0)),
                &mob_parts,
                777,
                3,
                &mut mob_v,
                &mut mob_i,
            ),
            3
        );
        assert_eq!(mob_v.len(), 3 * STUCK_ARROW_VERTEX_COUNT);
        assert_eq!(mob_i.len(), 3 * STUCK_ARROW_INDEX_COUNT);
        assert_mesh_integrity("MobStuckArrows", &mob_v, &mob_i, false);

        let pos = [10.0, 64.0, -5.0];
        let anim = PlayerAnimState {
            limb_swing: 6.0,
            limb_swing_amount: 0.7,
            body_yaw_deg: 35.0,
            head_yaw_deg: 50.0,
            head_pitch_deg: -10.0,
            ..Default::default()
        };

        // Zero arrows emits nothing.
        let mut v0 = Vec::new();
        let mut i0 = Vec::new();
        assert_eq!(build_stuck_arrows_mesh(pos, &anim, 1337, 0, &mut v0, &mut i0), 0);
        assert!(v0.is_empty() && i0.is_empty());

        // Same entity_id produces bit-identical arrow meshes every time.
        let mut v_a = Vec::new();
        let mut i_a = Vec::new();
        let count_a = build_stuck_arrows_mesh(pos, &anim, 1337, 5, &mut v_a, &mut i_a);
        assert_eq!(count_a, 5);
        assert_eq!(v_a.len(), 5 * STUCK_ARROW_VERTEX_COUNT);
        assert_eq!(i_a.len(), 5 * STUCK_ARROW_INDEX_COUNT);
        assert_mesh_integrity("StuckArrowsA", &v_a, &i_a, false);

        let mut v_b = Vec::new();
        let mut i_b = Vec::new();
        let count_b = build_stuck_arrows_mesh(pos, &anim, 1337, 5, &mut v_b, &mut i_b);
        assert_eq!(count_b, 5);
        assert_eq!(v_a, v_b);
        assert_eq!(i_a, i_b);

        // Different entity_id produces different placements.
        let mut v_c = Vec::new();
        let mut i_c = Vec::new();
        build_stuck_arrows_mesh(pos, &anim, 9001, 5, &mut v_c, &mut i_c);
        assert_ne!(v_a, v_c);

        // Verify all stuck arrow vertices lie within a reasonable radius of the player's body.
        for v in &v_a {
            let p = Vec3::from(v.pos);
            let center = Vec3::new(pos[0], pos[1] + 1.0, pos[2]);
            assert!(
                (p - center).length() < 2.2,
                "stuck arrow vertex too far from player: {p:?}"
            );
        }

        // Batch appending offsets indices cleanly across armor + cape + stuck arrows.
        let mut batch_v = Vec::new();
        let mut batch_i = Vec::new();
        let cape = CapePhysicsState::at_position([10.0, 64.0, -5.0], 35.0);
        build_armor_layer_mesh_for_wearer_ex(
            pos,
            &anim,
            &ArmorPieceSpec::new(ArmorTier::Diamond, ArmorLayerSlot::Chestplate),
            ArmorWearerKind::Player,
            false,
            0.0,
            &mut batch_v,
            &mut batch_i,
        );
        build_cape_mesh(pos, &anim, &cape, 1.0, &mut batch_v, &mut batch_i);
        build_stuck_arrows_mesh(pos, &anim, 77, 3, &mut batch_v, &mut batch_i);
        assert_eq!(
            batch_v.len(),
            CHESTPLATE_VERTEX_COUNT + CAPE_VERTEX_COUNT + 3 * STUCK_ARROW_VERTEX_COUNT
        );
        assert_eq!(
            batch_i.len(),
            CHESTPLATE_INDEX_COUNT + CAPE_INDEX_COUNT + 3 * STUCK_ARROW_INDEX_COUNT
        );
        assert_mesh_integrity("WearablesBatch", &batch_v, &batch_i, false);
    }

    #[test]
    fn zombie_pigzombie_skeleton_and_baby_armor_transforms_match_vanilla() {
        let pos = [0.0, 64.0, 0.0];
        let idle_anim = PlayerAnimState {
            age_in_ticks: 12.0,
            ..Default::default()
        };
        let anim = PlayerAnimState {
            age_in_ticks: 12.0,
            swing_progress: 0.25,
            ..Default::default()
        };
        let chest = ArmorPieceSpec::new(ArmorTier::Diamond, ArmorLayerSlot::Chestplate);
        let helm = ArmorPieceSpec::new(ArmorTier::Iron, ArmorLayerSlot::Helmet);
        let boots = ArmorPieceSpec::new(ArmorTier::Gold, ArmorLayerSlot::Boots);

        // Idle player chestplate sleeves hang vertically; Zombie/PigZombie sleeves are raised forward (-PI/2).
        let mut p_v = Vec::new();
        let mut p_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &idle_anim, &chest, ArmorWearerKind::Player, false, 0.0, &mut p_v, &mut p_i);

        let mut z_idle_v = Vec::new();
        let mut z_idle_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &idle_anim, &chest, ArmorWearerKind::Zombie, false, 0.0, &mut z_idle_v, &mut z_idle_i);
        assert_mesh_integrity("ZombieChestplateIdle", &z_idle_v, &z_idle_i, true);

        let mut z_v = Vec::new();
        let mut z_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &anim, &chest, ArmorWearerKind::Zombie, false, 0.0, &mut z_v, &mut z_i);
        assert_mesh_integrity("ZombieChestplate", &z_v, &z_i, true);

        // Right sleeve is the 2nd cuboid (indices BOX_VERTEX_COUNT..2*BOX_VERTEX_COUNT).
        let player_sleeve_min_y = p_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT]
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::INFINITY, f32::min);
        let zombie_sleeve_min_y = z_idle_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT]
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::INFINITY, f32::min);
        assert!(
            zombie_sleeve_min_y > player_sleeve_min_y + 0.35,
            "Zombie chestplate sleeve must be raised horizontally instead of hanging down: z={zombie_sleeve_min_y}, p={player_sleeve_min_y}"
        );
        // Swing progress visibly bobs Zombie chestplate sleeves.
        let swing_delta: f32 = z_idle_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT]
            .iter()
            .zip(&z_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT])
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(swing_delta > 1.0, "Zombie sleeve should bob on swing: {swing_delta}");

        // PigZombie & non-bow Skeleton match Zombie raised sleeves; bow Skeleton aims bow instead.
        let mut pz_v = Vec::new();
        let mut pz_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &anim, &chest, ArmorWearerKind::PigZombie, false, 0.0, &mut pz_v, &mut pz_i);
        assert_eq!(z_v, pz_v);

        let mut sk_v = Vec::new();
        let mut sk_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &anim, &chest, ArmorWearerKind::Skeleton, false, 0.0, &mut sk_v, &mut sk_i);
        assert_eq!(z_v, sk_v);

        // Baby Zombie helmet is 0.75x adult size and boots are 0.5x adult size, grounded at pos[1].
        let mut ah_v = Vec::new();
        let mut ah_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &anim, &helm, ArmorWearerKind::Zombie, false, 0.0, &mut ah_v, &mut ah_i);
        let mut bh_v = Vec::new();
        let mut bh_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &anim, &helm, ArmorWearerKind::BabyZombie, false, 0.0, &mut bh_v, &mut bh_i);
        let adult_h_span = ah_v.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
            - ah_v.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        let baby_h_span = bh_v.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
            - bh_v.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        assert!((baby_h_span / adult_h_span - 0.75).abs() < 1e-4);

        let mut ab_v = Vec::new();
        let mut ab_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &anim, &boots, ArmorWearerKind::Zombie, false, 0.0, &mut ab_v, &mut ab_i);
        let mut bb_v = Vec::new();
        let mut bb_i = Vec::new();
        build_armor_layer_mesh_for_wearer_ex(pos, &anim, &boots, ArmorWearerKind::BabyZombie, false, 0.0, &mut bb_v, &mut bb_i);
        let adult_b_span = ab_v.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max)
            - ab_v.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let baby_b_span = bb_v.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max)
            - bb_v.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        assert!((baby_b_span / adult_b_span - 0.5).abs() < 1e-4);
    }

    #[test]
    fn armor_stand_armor_layer_and_leather_overlay_match_model_armor_stand_armor() {
        use crate::map_and_banner::ArmorStandPose;

        let pos = [2.0, 64.0, -3.0];
        let base_pose = ArmorStandPose {
            head: [0.0, 0.0, 0.0],
            body: [0.0, 0.0, 0.0],
            left_arm: [0.0, 0.0, 0.0],
            right_arm: [0.0, 0.0, 0.0],
            left_leg: [0.0, 0.0, 0.0],
            right_leg: [0.0, 0.0, 0.0],
            has_arms: true,
            ..ArmorStandPose::default()
        };
        let raised_pose = ArmorStandPose {
            head: [25.0, -35.0, 15.0],
            body: [10.0, 15.0, -5.0],
            left_arm: [-75.0, 10.0, -20.0],
            right_arm: [-90.0, -15.0, 25.0],
            left_leg: [30.0, 0.0, -10.0],
            right_leg: [-35.0, 0.0, 10.0],
            has_arms: true,
            ..ArmorStandPose::default()
        };

        // Verify all 4 slots emit exact vertex/index counts, valid cuboid normals, and move with pose.
        for slot in ArmorLayerSlot::ALL {
            let spec = ArmorPieceSpec::new(ArmorTier::Diamond, slot);
            let mut v0 = Vec::new();
            let mut i0 = Vec::new();
            build_armor_stand_armor_layer_mesh(pos, &base_pose, &spec, &mut v0, &mut i0);
            assert_eq!(v0.len(), slot.vertex_count());
            assert_eq!(i0.len(), slot.index_count());
            assert_mesh_integrity("ArmorStandArmorNeutral", &v0, &i0, true);

            let mut v1 = Vec::new();
            let mut i1 = Vec::new();
            build_armor_stand_armor_layer_mesh(pos, &raised_pose, &spec, &mut v1, &mut i1);
            assert_eq!(v1.len(), slot.vertex_count());
            assert_mesh_integrity("ArmorStandArmorPosed", &v1, &i1, true);

            let delta: f32 = v0
                .iter()
                .zip(&v1)
                .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
                .sum();
            assert!(delta > 2.0, "slot {slot:?} must follow ArmorStand pose: delta={delta}");
        }

        // Exact ModelArmorStandArmor pivots: head=[0,1,0], left_leg=[1.9,11,0], right_leg=[-1.9,11,0].
        let configured = configure_armor_stand_armor_biped(ARMOR_LAYER_1_INFLATE, &raised_pose);
        assert_eq!(configured.head.pivot, [0.0, 1.0, 0.0]);
        assert_eq!(configured.headwear.pivot, [0.0, 1.0, 0.0]);
        assert_eq!(configured.left_leg.pivot, [1.9, 11.0, 0.0]);
        assert_eq!(configured.right_leg.pivot, [-1.9, 11.0, 0.0]);
        assert!((configured.headwear.rotate_z - 15.0_f32.to_radians()).abs() < 1e-6);

        // No PLAYER_RENDER_SCALE (0.9375): helmet width equals exact full 1.0 scale
        // (headwear box = 8 + 2*(1.0 + 0.5) = 11 px = 0.6875 blocks).
        let helm = ArmorPieceSpec::new(ArmorTier::Iron, ArmorLayerSlot::Helmet);
        let mut hv = Vec::new();
        let mut hi = Vec::new();
        build_armor_stand_armor_layer_mesh(pos, &base_pose, &helm, &mut hv, &mut hi);
        let (h_min, h_max) = bounds(&hv);
        assert!(
            ((h_max.x - h_min.x) - 11.0 * MODEL_SCALE).abs() < 1e-4,
            "ArmorStand helmet must use 1.0 scale (0.6875 wide), got {}",
            h_max.x - h_min.x
        );

        // Raising right_arm to -90 deg raises chestplate right sleeve significantly in +Y and +Z.
        let chest = ArmorPieceSpec::new(ArmorTier::Gold, ArmorLayerSlot::Chestplate);
        let mut c0_v = Vec::new();
        let mut c0_i = Vec::new();
        let mut c1_v = Vec::new();
        let mut c1_i = Vec::new();
        build_armor_stand_armor_layer_mesh(pos, &base_pose, &chest, &mut c0_v, &mut c0_i);
        build_armor_stand_armor_layer_mesh(pos, &raised_pose, &chest, &mut c1_v, &mut c1_i);
        let (r0_min, _) = bounds(&c0_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT]);
        let (r1_min, _) = bounds(&c1_v[BOX_VERTEX_COUNT..2 * BOX_VERTEX_COUNT]);
        assert!(
            r1_min.y > r0_min.y + 0.35,
            "raised right_arm must lift chestplate sleeve: base={}, raised={}",
            r0_min.y,
            r1_min.y
        );

        // Small ArmorStand scales helmet by 0.75x and chestplate/leggings/boots by 0.5x.
        let small_pose = ArmorStandPose {
            is_small: true,
            ..base_pose
        };
        let mut sh_v = Vec::new();
        let mut sh_i = Vec::new();
        build_armor_stand_armor_layer_mesh(pos, &small_pose, &helm, &mut sh_v, &mut sh_i);
        let (sh_min, sh_max) = bounds(&sh_v);
        assert!(((sh_max.x - sh_min.x) / (h_max.x - h_min.x) - 0.75).abs() < 1e-4);

        let mut sc_v = Vec::new();
        let mut sc_i = Vec::new();
        build_armor_stand_armor_layer_mesh(pos, &small_pose, &chest, &mut sc_v, &mut sc_i);
        let (c_min, c_max) = bounds(&c0_v);
        let (sc_min, sc_max) = bounds(&sc_v);
        assert!(((sc_max.x - sc_min.x) / (c_max.x - c_min.x) - 0.5).abs() < 1e-4);

        // Leather dye tint + white overlay pass vs non-leather no-op overlay.
        let dyed_leather = ArmorPieceSpec::new(ArmorTier::Leather, ArmorLayerSlot::Leggings)
            .with_dye_rgb(0x22CC44);
        let mut lv = Vec::new();
        let mut li = Vec::new();
        build_armor_stand_armor_layer_mesh(pos, &raised_pose, &dyed_leather, &mut lv, &mut li);
        assert_eq!(lv.len(), LEGGINGS_VERTEX_COUNT);
        assert!(lv.iter().all(|v| v.color == leather_color_to_rgba(0x22CC44)));

        let mut ov = Vec::new();
        let mut oi = Vec::new();
        build_armor_stand_leather_overlay_mesh(pos, &raised_pose, &dyed_leather, &mut ov, &mut oi);
        assert_eq!(ov.len(), LEGGINGS_VERTEX_COUNT);
        assert!(ov.iter().all(|v| v.color == DEFAULT_COLOR));

        let mut non_ov = Vec::new();
        let mut non_oi = Vec::new();
        build_armor_stand_leather_overlay_mesh(pos, &raised_pose, &chest, &mut non_ov, &mut non_oi);
        assert!(non_ov.is_empty() && non_oi.is_empty());
    }

    #[test]
    fn worn_skull_and_armor_stand_custom_head_and_held_item_match_vanilla() {
        use crate::held_item_3d::{
            HELD_BLOCK_VERTEX_COUNT, HELD_ITEM_VERTEX_COUNT, HeldBlockFaceUvs,
            HeldItemTextureKind, ThirdPersonHeldItem,
        };
        use crate::map_and_banner::ArmorStandPose;

        let pos = [0.0, 64.0, 0.0];
        let pose = ArmorStandPose::default();
        let tilted_pose = ArmorStandPose {
            head: [30.0, -45.0, 20.0],
            right_arm: [-90.0, 0.0, 0.0],
            has_arms: true,
            ..ArmorStandPose::default()
        };
        let small_pose = ArmorStandPose {
            is_small: true,
            right_arm: [-90.0, 0.0, 0.0],
            has_arms: true,
            ..ArmorStandPose::default()
        };

        // 1. Worn skulls on ArmorStand: Skeleton (0), Wither (1), Creeper (4) emit 1 box (24 verts);
        //    Zombie (2) and Player (3) emit 2 boxes (48 verts: inner + outer 0.25-inflated hat (32,0)).
        for stype in [0u8, 1, 4] {
            let mut sv = Vec::new();
            let mut si = Vec::new();
            build_armor_stand_worn_skull_mesh(pos, &pose, stype, &mut sv, &mut si);
            assert_eq!(sv.len(), BOX_VERTEX_COUNT);
            assert_eq!(si.len(), BOX_INDEX_COUNT);
            assert_mesh_integrity("ArmorStandSkeletonSkull", &sv, &si, true);
            // Exact 1.1875 scale over 8 px = 0.59375 blocks wide.
            let (smin, smax) = bounds(&sv);
            assert!(((smax.x - smin.x) - 8.0 * MODEL_SCALE * 1.1875).abs() < 1e-4);
        }

        for stype in [2u8, 3] {
            let mut sv = Vec::new();
            let mut si = Vec::new();
            build_armor_stand_worn_skull_mesh(pos, &pose, stype, &mut sv, &mut si);
            assert_eq!(sv.len(), 2 * BOX_VERTEX_COUNT);
            assert_eq!(si.len(), 2 * BOX_INDEX_COUNT);
            assert_mesh_integrity("ArmorStandHumanoidSkull", &sv, &si, true);
            // Outer hat (box 1) strictly encloses inner skull (box 0) and uses U in [32..64]/64.
            let (in_min, in_max) = bounds(&sv[..BOX_VERTEX_COUNT]);
            let (hat_min, hat_max) = bounds(&sv[BOX_VERTEX_COUNT..]);
            assert!(hat_min.x < in_min.x && hat_max.x > in_max.x);
            assert!(hat_min.y < in_min.y && hat_max.y > in_max.y);
            assert!(sv[BOX_VERTEX_COUNT..].iter().all(|v| v.uv[0] >= 0.5 - 1e-6));
        }

        // Small ArmorStand scales worn skull by 1.4/2.0 = 0.70x (`LayerCustomHead.java:41-46`),
        // and 3-axis head pose rotates it.
        let mut as_skull_adult = Vec::new();
        let mut as_skull_adult_i = Vec::new();
        build_armor_stand_worn_skull_mesh(pos, &pose, 3, &mut as_skull_adult, &mut as_skull_adult_i);
        let mut as_skull_tilted = Vec::new();
        let mut as_skull_tilted_i = Vec::new();
        build_armor_stand_worn_skull_mesh(pos, &tilted_pose, 3, &mut as_skull_tilted, &mut as_skull_tilted_i);
        let skull_delta: f32 = as_skull_adult
            .iter()
            .zip(&as_skull_tilted)
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(skull_delta > 2.0, "pose.head must rotate worn skull: {skull_delta}");

        let mut as_skull_small = Vec::new();
        let mut as_skull_small_i = Vec::new();
        build_armor_stand_worn_skull_mesh(pos, &small_pose, 3, &mut as_skull_small, &mut as_skull_small_i);
        let (aa_min, aa_max) = bounds(&as_skull_adult);
        let (as_min, as_max) = bounds(&as_skull_small);
        assert!(((as_max.x - as_min.x) / (aa_max.x - aa_min.x) - 0.70).abs() < 1e-4);

        // 2. Player/Mob worn skull includes ModelHumanoidHead hat overlay for Zombie (2) and Player (3).
        let player_anim = PlayerAnimState {
            head_yaw_deg: 20.0,
            head_pitch_deg: -15.0,
            ..Default::default()
        };
        let mut pv_skel = Vec::new();
        let mut pi_skel = Vec::new();
        build_worn_skull_mesh(pos, &player_anim, 0, &mut pv_skel, &mut pi_skel);
        assert_eq!(pv_skel.len(), BOX_VERTEX_COUNT);
        assert_mesh_integrity("PlayerWornSkeletonSkull", &pv_skel, &pi_skel, true);

        let mut pv_player = Vec::new();
        let mut pi_player = Vec::new();
        build_worn_skull_mesh(pos, &player_anim, 3, &mut pv_player, &mut pi_player);
        assert_eq!(pv_player.len(), 2 * BOX_VERTEX_COUNT);
        assert_mesh_integrity("PlayerWornPlayerSkull", &pv_player, &pi_player, true);
        assert!(pv_player[BOX_VERTEX_COUNT..].iter().all(|v| v.uv[0] >= 0.5 - 1e-6));

        // 3. Worn block (e.g. Pumpkin) on ArmorStand: 0.625 cube, rotates with head, 0.75x when small.
        let block_uvs = HeldBlockFaceUvs::default();
        let mut wb0_v = Vec::new();
        let mut wb0_i = Vec::new();
        build_armor_stand_worn_block_mesh(pos, &pose, &block_uvs, &mut wb0_v, &mut wb0_i);
        assert_eq!(wb0_v.len(), HELD_BLOCK_VERTEX_COUNT);
        assert_mesh_integrity("ArmorStandWornBlock", &wb0_v, &wb0_i, true);
        let (wb0_min, wb0_max) = bounds(&wb0_v);
        assert!(((wb0_max.x - wb0_min.x) - 0.625).abs() < 1e-4);

        let mut wb_tilted_v = Vec::new();
        let mut wb_tilted_i = Vec::new();
        build_armor_stand_worn_block_mesh(pos, &tilted_pose, &block_uvs, &mut wb_tilted_v, &mut wb_tilted_i);
        assert_mesh_integrity("ArmorStandWornBlockTilted", &wb_tilted_v, &wb_tilted_i, true);
        let wb_delta: f32 = wb0_v
            .iter()
            .zip(&wb_tilted_v)
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(wb_delta > 2.0, "pose.head must rotate worn block: {wb_delta}");

        let mut wb_small_v = Vec::new();
        let mut wb_small_i = Vec::new();
        build_armor_stand_worn_block_mesh(pos, &small_pose, &block_uvs, &mut wb_small_v, &mut wb_small_i);
        let (wbs_min, wbs_max) = bounds(&wb_small_v);
        assert!(
            ((wbs_max.x - wbs_min.x) - 0.625 * 0.70).abs() < 1e-4,
            "small ArmorStand worn block must scale by 1.4/2.0 = 0.70x (`LayerCustomHead.java:41-46`)"
        );

        // 4. Held item in ArmorStand right hand: tracks raised right_arm & small 0.5x scaling.
        let empty = ThirdPersonHeldItem::default();
        let mut ev = Vec::new();
        let mut ei = Vec::new();
        assert_eq!(build_armor_stand_held_item_mesh(pos, &pose, &empty, &mut ev, &mut ei), None);
        assert!(ev.is_empty());

        let sword = ThirdPersonHeldItem {
            item_id: 276, // diamond sword
            ..ThirdPersonHeldItem::default()
        };
        let mut sw0_v = Vec::new();
        let mut sw0_i = Vec::new();
        assert_eq!(
            build_armor_stand_held_item_mesh(pos, &pose, &sword, &mut sw0_v, &mut sw0_i),
            Some(HeldItemTextureKind::ItemAtlas)
        );
        assert_eq!(sw0_v.len(), HELD_ITEM_VERTEX_COUNT);
        assert_mesh_integrity("ArmorStandHeldSwordIdle", &sw0_v, &sw0_i, false);

        let mut sw1_v = Vec::new();
        let mut sw1_i = Vec::new();
        assert_eq!(
            build_armor_stand_held_item_mesh(pos, &tilted_pose, &sword, &mut sw1_v, &mut sw1_i),
            Some(HeldItemTextureKind::ItemAtlas)
        );
        assert_mesh_integrity("ArmorStandHeldSwordRaised", &sw1_v, &sw1_i, false);
        let sw0_cy = sw0_v.iter().map(|v| v.pos[1]).sum::<f32>() / (sw0_v.len() as f32);
        let sw1_cy = sw1_v.iter().map(|v| v.pos[1]).sum::<f32>() / (sw1_v.len() as f32);
        let sw0_cz = sw0_v.iter().map(|v| v.pos[2]).sum::<f32>() / (sw0_v.len() as f32);
        let sw1_cz = sw1_v.iter().map(|v| v.pos[2]).sum::<f32>() / (sw1_v.len() as f32);
        assert!(
            sw1_cy > sw0_cy + 0.7 && sw1_cz > sw0_cz,
            "raising right_arm to -90 deg must lift sword up with raised arm: idle=({sw0_cy},{sw0_cz}), raised=({sw1_cy},{sw1_cz})"
        );

        let mut sw_small_v = Vec::new();
        let mut sw_small_i = Vec::new();
        assert_eq!(
            build_armor_stand_held_item_mesh(pos, &small_pose, &sword, &mut sw_small_v, &mut sw_small_i),
            Some(HeldItemTextureKind::ItemAtlas)
        );
        // Exact `LayerHeldItem.java:28-33`: `T(0, 0.625, 0) * Rx(+20°) * S(0.5)` scales edges by 0.5x
        // AND tilts the held item by +20° around local X compared to adult ArmorStand!
        let adult_edge = (Vec3::from(sw1_v[1].pos) - Vec3::from(sw1_v[0].pos)).length();
        let small_edge = (Vec3::from(sw_small_v[1].pos) - Vec3::from(sw_small_v[0].pos)).length();
        assert!(
            ((small_edge / adult_edge) - 0.5).abs() < 1e-4,
            "small ArmorStand held item must scale to 0.5x: ratio={}",
            small_edge / adult_edge
        );
        let adult_dir = (Vec3::from(sw1_v[2].pos) - Vec3::from(sw1_v[0].pos)).normalize();
        let small_dir = (Vec3::from(sw_small_v[2].pos) - Vec3::from(sw_small_v[0].pos)).normalize();
        let cos_angle = adult_dir.dot(small_dir).clamp(-1.0, 1.0);
        assert!(
            cos_angle < 0.99,
            "small ArmorStand held item must include LayerHeldItem +20° X tilt: dot={cos_angle}"
        );

        // Held 3D block returns BlockAtlas and moves both up (+Y) and forward (+Z) when arm raises to -90 deg.
        let stone = ThirdPersonHeldItem {
            item_id: 1,
            ..ThirdPersonHeldItem::default()
        };
        let mut blk0_v = Vec::new();
        let mut blk0_i = Vec::new();
        assert_eq!(
            build_armor_stand_held_item_mesh(pos, &pose, &stone, &mut blk0_v, &mut blk0_i),
            Some(HeldItemTextureKind::BlockAtlas)
        );
        let mut blk_v = Vec::new();
        let mut blk_i = Vec::new();
        assert_eq!(
            build_armor_stand_held_item_mesh(pos, &tilted_pose, &stone, &mut blk_v, &mut blk_i),
            Some(HeldItemTextureKind::BlockAtlas)
        );
        assert_eq!(blk_v.len(), HELD_BLOCK_VERTEX_COUNT);
        assert_mesh_integrity("ArmorStandHeldBlock", &blk_v, &blk_i, true);
        let blk0_c: Vec3 = blk0_v.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (blk0_v.len() as f32);
        let blk1_c: Vec3 = blk_v.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / (blk_v.len() as f32);
        assert!(
            blk1_c.y > blk0_c.y + 0.7 && blk1_c.z > blk0_c.z + 0.15 && (blk1_c.z - 0.625).abs() < 1e-3,
            "raising right_arm to -90 deg must lift held block up and forward to hand tip: idle={blk0_c:?}, raised={blk1_c:?}"
        );
    }

    #[test]
    fn worn_skull_ex_supports_mob_scale_villager_lift_and_baby_0_7_scaling() {
        let anim = PlayerAnimState::default();
        let mut vz = Vec::new();
        let mut iz = Vec::new();
        let mut vws = Vec::new();
        let mut iws = Vec::new();
        let mut vvil = Vec::new();
        let mut ivil = Vec::new();
        let mut vbz = Vec::new();
        let mut ibz = Vec::new();

        build_worn_skull_mesh_ex([0.0, 64.0, 0.0], &anim, 0, 1.0, false, false, 0.0, &mut vz, &mut iz);
        build_worn_skull_mesh_ex([0.0, 64.0, 0.0], &anim, 1, 1.2, false, false, 0.0, &mut vws, &mut iws);
        build_worn_skull_mesh_ex([0.0, 64.0, 0.0], &anim, 0, 1.0, true, false, 0.0, &mut vvil, &mut ivil);
        build_worn_skull_mesh_ex([0.0, 64.0, 0.0], &anim, 0, 1.0, false, true, 0.0, &mut vbz, &mut ibz);

        let span_x = |v: &[EntityVertex]| {
            v.iter().map(|p| p.pos[0]).fold(f32::NEG_INFINITY, f32::max)
                - v.iter().map(|p| p.pos[0]).fold(f32::INFINITY, f32::min)
        };
        let avg_y = |v: &[EntityVertex]| v.iter().map(|p| p.pos[1]).sum::<f32>() / (v.len() as f32);

        assert!((span_x(&vws) / span_x(&vz) - 1.2).abs() < 1e-4);
        assert!((span_x(&vbz) / span_x(&vz) - 0.7).abs() < 1e-4);
        // Villager skull lifts upward by +0.0625 * 1.1875 = +0.07421875 blocks!
        assert!(((avg_y(&vvil) - avg_y(&vz)) - 0.0625 * 1.1875).abs() < 1e-4);
        assert!(avg_y(&vbz) < avg_y(&vz) - 0.5);
    }
}
