//! Minecraft 1.8.9 `blockstates/*.json` and `models/block/*.json` loader and resolver.
//!
//! Resolves parent chains (e.g. `oak_stairs` -> `stairs`, `stone` -> `cube_all` -> `cube`),
//! merges texture variable maps, inherits `ambientocclusion` and `elements`, and resolves
//! recursive `#var` texture references into atlas tile names matching [`crate::BlockAtlas`].

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::resource_packs::ResourcePackStack;
use crate::{AssetError, MISSING_TEXTURE_NAME, VanillaAssets};

fn default_weight() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

/// Parsed `assets/minecraft/blockstates/<name>.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct BlockStateFile {
    #[serde(default)]
    pub variants: HashMap<String, BlockStateVariant>,
}

/// A variant entry in a 1.8.9 blockstate file: either a single model or a weighted list.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum BlockStateVariant {
    Single(VariantModel),
    Multiple(Vec<VariantModel>),
}

impl BlockStateVariant {
    /// View all candidate weighted models in this variant entry.
    pub fn as_slice(&self) -> &[VariantModel] {
        match self {
            Self::Single(v) => std::slice::from_ref(v),
            Self::Multiple(vs) => vs.as_slice(),
        }
    }

    /// Return the first candidate model in this variant entry, if any.
    pub fn first(&self) -> Option<&VariantModel> {
        self.as_slice().first()
    }
}

/// A single model reference and rotation/weight configuration inside a blockstate variant.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct VariantModel {
    pub model: String,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub uvlock: bool,
    #[serde(default = "default_weight")]
    pub weight: u32,
}

impl VariantModel {
    /// Identity (unrotated, `uvlock = false`) variant reference for baking a model as-is
    /// (e.g. for `RenderItem` GUI item models).
    pub fn identity(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            x: 0,
            y: 0,
            uvlock: false,
            weight: 1,
        }
    }
}

/// Vanilla 1.8.9 `ItemCameraTransforms.TransformType` display slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransformType {
    None,
    ThirdPerson,
    FirstPerson,
    Head,
    Gui,
    Ground,
    Fixed,
}

/// Vanilla 1.8.9 `ItemTransformVec3f` (`rotation`, `translation`, `scale`).
///
/// Matches `ItemTransformVec3f.Deserializer` 1-to-1:
/// - `rotation` is in degrees (default `[0, 0, 0]`).
/// - `translation` is already multiplied by `0.0625` (`1/16`) and clamped to `[-1.5, 1.5]`.
/// - `scale` is clamped to `[-4.0, 4.0]` (default `[1, 1, 1]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemTransformVec3f {
    pub rotation: [f32; 3],
    pub translation: [f32; 3],
    pub scale: [f32; 3],
}

impl ItemTransformVec3f {
    /// Exact vanilla `ItemTransformVec3f.DEFAULT`.
    pub const DEFAULT: Self = Self {
        rotation: [0.0, 0.0, 0.0],
        translation: [0.0, 0.0, 0.0],
        scale: [1.0, 1.0, 1.0],
    };

    /// Construct a transform from raw JSON values (`translation` in 1/16 block units),
    /// applying exact `ItemTransformVec3f.Deserializer` scaling (`* 0.0625`) and clamping.
    pub fn from_json_values(rotation: [f32; 3], translation: [f32; 3], scale: [f32; 3]) -> Self {
        Self {
            rotation,
            translation: [
                (translation[0] * 0.0625).clamp(-1.5, 1.5),
                (translation[1] * 0.0625).clamp(-1.5, 1.5),
                (translation[2] * 0.0625).clamp(-1.5, 1.5),
            ],
            scale: [
                scale[0].clamp(-4.0, 4.0),
                scale[1].clamp(-4.0, 4.0),
                scale[2].clamp(-4.0, 4.0),
            ],
        }
    }

    /// Returns `true` if this transform equals `ItemTransformVec3f.DEFAULT`.
    #[inline]
    pub fn is_default(&self) -> bool {
        *self == Self::DEFAULT
    }

    /// Exact `RenderItem.isThereOneNegativeScale(ItemTransformVec3f)`:
    /// returns `true` when an odd number of scale components are negative (reverses face culling).
    #[inline]
    pub fn has_one_negative_scale(&self) -> bool {
        (self.scale[0] < 0.0) ^ (self.scale[1] < 0.0) ^ (self.scale[2] < 0.0)
    }
}

impl Default for ItemTransformVec3f {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
struct RawItemTransform {
    #[serde(default)]
    rotation: [f32; 3],
    #[serde(default)]
    translation: [f32; 3],
    #[serde(default = "default_scale_one")]
    scale: [f32; 3],
}

fn default_scale_one() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

impl From<RawItemTransform> for ItemTransformVec3f {
    fn from(raw: RawItemTransform) -> Self {
        Self::from_json_values(raw.rotation, raw.translation, raw.scale)
    }
}

/// Vanilla 1.8.9 `ItemCameraTransforms` (`display` block in block/item model JSON).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemCameraTransforms {
    pub third_person: ItemTransformVec3f,
    pub first_person: ItemTransformVec3f,
    pub head: ItemTransformVec3f,
    pub gui: ItemTransformVec3f,
    pub ground: ItemTransformVec3f,
    pub fixed: ItemTransformVec3f,
}

impl ItemCameraTransforms {
    /// Exact vanilla `ItemCameraTransforms.DEFAULT`.
    pub const DEFAULT: Self = Self {
        third_person: ItemTransformVec3f::DEFAULT,
        first_person: ItemTransformVec3f::DEFAULT,
        head: ItemTransformVec3f::DEFAULT,
        gui: ItemTransformVec3f::DEFAULT,
        ground: ItemTransformVec3f::DEFAULT,
        fixed: ItemTransformVec3f::DEFAULT,
    };

    /// Exact `ItemCameraTransforms.getTransform(TransformType)`.
    #[inline]
    pub fn get(&self, transform_type: TransformType) -> ItemTransformVec3f {
        match transform_type {
            TransformType::ThirdPerson => self.third_person,
            TransformType::FirstPerson => self.first_person,
            TransformType::Head => self.head,
            TransformType::Gui => self.gui,
            TransformType::Ground => self.ground,
            TransformType::Fixed => self.fixed,
            TransformType::None => ItemTransformVec3f::DEFAULT,
        }
    }

    /// Exact `ItemCameraTransforms.func_181687_c(TransformType)` (`hasCustomTransform`).
    #[inline]
    pub fn has_transform(&self, transform_type: TransformType) -> bool {
        !self.get(transform_type).is_default()
    }
}

impl Default for ItemCameraTransforms {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Raw JSON `"display"` object inside a block or item model before parent inheritance.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawDisplayTransforms {
    #[serde(default)]
    thirdperson: Option<RawItemTransform>,
    #[serde(default)]
    firstperson: Option<RawItemTransform>,
    #[serde(default)]
    head: Option<RawItemTransform>,
    #[serde(default)]
    gui: Option<RawItemTransform>,
    #[serde(default)]
    ground: Option<RawItemTransform>,
    #[serde(default)]
    fixed: Option<RawItemTransform>,
}

impl RawDisplayTransforms {
    /// Convert into [`ItemCameraTransforms`] using exact `ItemCameraTransforms.Deserializer` defaults.
    pub fn to_camera_transforms(&self) -> ItemCameraTransforms {
        ItemCameraTransforms {
            third_person: self.thirdperson.map(Into::into).unwrap_or_default(),
            first_person: self.firstperson.map(Into::into).unwrap_or_default(),
            head: self.head.map(Into::into).unwrap_or_default(),
            gui: self.gui.map(Into::into).unwrap_or_default(),
            ground: self.ground.map(Into::into).unwrap_or_default(),
            fixed: self.fixed.map(Into::into).unwrap_or_default(),
        }
    }
}

/// Raw parsed `assets/minecraft/models/block/<name>.json` (or `models/item/<name>.json`)
/// before parent resolution.
#[derive(Debug, Clone, Deserialize)]
pub struct RawBlockModel {
    pub parent: Option<String>,
    #[serde(rename = "ambientocclusion")]
    pub ambient_occlusion: Option<bool>,
    #[serde(default)]
    pub textures: HashMap<String, String>,
    pub elements: Option<Vec<ModelElement>>,
    #[serde(default)]
    pub display: Option<RawDisplayTransforms>,
}

/// A single cuboid element inside a Minecraft block model (`0..=16` block-space units).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ModelElement {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub rotation: Option<ElementRotation>,
    #[serde(default = "default_true")]
    pub shade: bool,
    #[serde(default)]
    pub faces: HashMap<String, ModelFace>,
}

/// Optional per-element axis rotation (`-45`, `-22.5`, `0`, `22.5`, `45` degrees).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ElementRotation {
    pub origin: [f32; 3],
    pub axis: String,
    pub angle: f32,
    #[serde(default)]
    pub rescale: bool,
}

/// A single face of a [`ModelElement`].
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ModelFace {
    pub uv: Option<[f32; 4]>,
    pub texture: String,
    pub cullface: Option<String>,
    #[serde(default)]
    pub rotation: i32,
    pub tintindex: Option<i32>,
}

/// A fully resolved Minecraft 1.8.9 block model with inherited geometry and resolved textures.
///
/// Every texture value in `textures` and every `face.texture` inside `elements` has had
/// `#var` references resolved recursively and `blocks/` stripped so it matches
/// [`crate::BlockAtlas`] tile names directly.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedModel {
    pub name: String,
    pub ambient_occlusion: bool,
    pub textures: HashMap<String, String>,
    pub elements: Vec<ModelElement>,
}

impl ResolvedModel {
    /// Return the resolved particle texture name, if defined.
    pub fn particle_texture(&self) -> Option<&str> {
        self.textures.get("particle").map(String::as_str)
    }

    /// Look up a resolved texture variable by key (without leading `#`).
    pub fn texture(&self, key: &str) -> Option<&str> {
        self.textures.get(key).map(String::as_str)
    }
}

/// A blockstate variant paired with its resolved block model.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedVariant {
    pub variant: VariantModel,
    pub model: ResolvedModel,
}

/// A fully resolved Minecraft 1.8.9 item model (`assets/minecraft/models/item/<name>.json`)
/// carrying its inherited [`ResolvedModel`], [`ItemCameraTransforms`] (`display`), and
/// `IBakedModel` metadata (`is_gui_3d`, `is_built_in_renderer`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedItemModel {
    pub name: String,
    pub model: ResolvedModel,
    pub display: ItemCameraTransforms,
    pub is_gui_3d: bool,
    pub is_built_in_renderer: bool,
    pub parent_builtin: Option<String>,
}

/// A single baked CCW quad in unit block space (`0.0..=1.0`, though rotated/protruding
/// elements such as torches or fences may extend slightly outside) ready for the chunk mesher.
///
/// `cull_face` uses Minecraft 1.8.9 `EnumFacing` ordering:
/// `0 = down (-Y)`, `1 = up (+Y)`, `2 = north (-Z)`, `3 = south (+Z)`, `4 = west (-X)`, `5 = east (+X)`.
/// `tint_index` is `-1` when untinted, or `>= 0` for biome/block tint channels.
/// `uvs` are normalized `0.0..=1.0` coordinates within the referenced block texture tile.
#[derive(Debug, Clone, PartialEq)]
pub struct BakedQuad {
    pub positions: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub normal: [f32; 3],
    pub cull_face: Option<u8>,
    pub tint_index: i32,
    pub shade: bool,
    pub ambient_occlusion: bool,
    pub texture_name: String,
}

enum ModelSource<'a> {
    None,
    Vanilla(&'a mut VanillaAssets),
    Stack(&'a ResourcePackStack),
}

/// Loader, cache, and parent-chain resolver for Minecraft 1.8.9 blockstates, block models,
/// and item models (`models/item/*.json`).
pub struct ModelResolver<'a> {
    source: ModelSource<'a>,
    blockstates: HashMap<String, BlockStateFile>,
    raw_models: HashMap<String, RawBlockModel>,
    raw_item_models: HashMap<String, RawBlockModel>,
    resolved_models: HashMap<String, ResolvedModel>,
    resolved_displays: HashMap<String, ItemCameraTransforms>,
    resolved_item_models: HashMap<String, ResolvedItemModel>,
}

impl<'a> ModelResolver<'a> {
    /// Create a resolver backed by an opened [`VanillaAssets`] archive.
    pub fn new(assets: &'a mut VanillaAssets) -> Self {
        Self {
            source: ModelSource::Vanilla(assets),
            blockstates: HashMap::new(),
            raw_models: HashMap::new(),
            raw_item_models: HashMap::new(),
            resolved_models: HashMap::new(),
            resolved_displays: HashMap::new(),
            resolved_item_models: HashMap::new(),
        }
    }

    /// Create a resolver backed by a priority-ordered [`ResourcePackStack`], allowing custom
    /// resource pack `assets/minecraft/blockstates/*.json`, `models/block/*.json`, and
    /// `models/item/*.json` files to override vanilla `1.8.9.jar` seamlessly.
    pub fn from_stack(stack: &'a ResourcePackStack) -> Self {
        Self {
            source: ModelSource::Stack(stack),
            blockstates: HashMap::new(),
            raw_models: HashMap::new(),
            raw_item_models: HashMap::new(),
            resolved_models: HashMap::new(),
            resolved_displays: HashMap::new(),
            resolved_item_models: HashMap::new(),
        }
    }

    fn read_asset_bytes(&mut self, path: &str) -> Result<Vec<u8>, AssetError> {
        match &mut self.source {
            ModelSource::Vanilla(assets) => assets.read_bytes(path),
            ModelSource::Stack(stack) => stack
                .read_entry(path)
                .ok_or_else(|| AssetError::Missing(path.to_owned())),
            ModelSource::None => Err(AssetError::Missing(path.to_owned())),
        }
    }

    /// Load and parse `assets/minecraft/blockstates/<name>.json` (cached).
    ///
    /// When backed by a [`ResourcePackStack`], merges `variants` maps across **all** active packs
    /// from lowest to highest priority (`ModelBakery.java:165-192`, `ModelBlockDefinition.java:40-44`)
    /// so higher-priority packs override matching variant keys while preserving untouched vanilla variants.
    pub fn load_blockstate(&mut self, name: &str) -> Result<BlockStateFile, AssetError> {
        let key = normalize_blockstate_name(name);
        if let Some(cached) = self.blockstates.get(&key) {
            return Ok(cached.clone());
        }

        let path = format!("assets/minecraft/blockstates/{key}.json");
        let parsed = match &mut self.source {
            ModelSource::Stack(stack) => {
                let all_entries = stack.read_all_entries(&path);
                if all_entries.is_empty() {
                    return Err(AssetError::Missing(path));
                }
                let mut merged_variants = HashMap::new();
                for (_pack_name, bytes) in all_entries {
                    let clean = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
                    let layer: BlockStateFile = serde_json::from_slice(clean)?;
                    merged_variants.extend(layer.variants);
                }
                BlockStateFile {
                    variants: merged_variants,
                }
            }
            _ => {
                let bytes = self.read_asset_bytes(&path)?;
                let clean = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
                serde_json::from_slice(clean)?
            }
        };
        self.blockstates.insert(key, parsed.clone());
        Ok(parsed)
    }

    /// Load and parse `assets/minecraft/models/block/<name>.json` without resolving parents (cached).
    pub fn load_raw_block_model(&mut self, name: &str) -> Result<RawBlockModel, AssetError> {
        let key = normalize_block_model_name(name);
        if let Some(cached) = self.raw_models.get(&key) {
            return Ok(cached.clone());
        }

        let path = format!("assets/minecraft/models/block/{key}.json");
        let bytes = self.read_asset_bytes(&path)?;
        let clean = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
        let parsed: RawBlockModel = serde_json::from_slice(clean)?;
        self.raw_models.insert(key, parsed.clone());
        Ok(parsed)
    }

    /// Resolve a block model by walking its `parent` chain, merging `textures`, inheriting
    /// `elements` and `ambientocclusion`, and resolving `#var` references recursively.
    pub fn resolve_block_model(&mut self, model_name: &str) -> Result<ResolvedModel, AssetError> {
        let root_key = normalize_block_model_name(model_name);
        if let Some(cached) = self.resolved_models.get(&root_key) {
            return Ok(cached.clone());
        }

        // Collect inheritance chain from child -> parent -> ... -> root.
        let mut chain: Vec<RawBlockModel> = Vec::new();
        let mut visited: HashSet<String> = HashSet::new();
        let mut current = root_key.clone();

        loop {
            if !visited.insert(current.clone()) {
                return Err(AssetError::InvalidModel(format!(
                    "cyclic parent chain involving model '{current}'"
                )));
            }
            let raw = self.load_raw_block_model(&current)?;
            let next_parent = raw.parent.clone();
            chain.push(raw);

            match next_parent {
                Some(parent_ref) => {
                    let trimmed = parent_ref.strip_prefix("minecraft:").unwrap_or(&parent_ref);
                    if trimmed.starts_with("builtin/") {
                        break;
                    }
                    current = normalize_block_model_name(&parent_ref);
                }
                None => break,
            }
        }

        // Vanilla `ModelBlock.isAmbientOcclusion()` (`ModelBlock.java:79-81`) walks up the parent
        // chain (`return this.hasParent() ? this.parent.isAmbientOcclusion() : this.ambientOcclusion;`),
        // so root/ancestor explicit `ambientocclusion` takes precedence over descendant settings.
        // Walking `chain.iter().rev()` matches 100% of vanilla 1.8.9 models while still honoring
        // explicit descendant `ambientocclusion` when ancestors omit the key (`None`).
        let mut ambient_occlusion = true;
        for model in chain.iter().rev() {
            if let Some(ao) = model.ambient_occlusion {
                ambient_occlusion = ao;
                break;
            }
        }

        let mut elements: Vec<ModelElement> = Vec::new();
        for model in &chain {
            if let Some(elems) = &model.elements {
                elements = elems.clone();
                break;
            }
        }

        // Merge texture maps from root ancestor down to child so child bindings win.
        let mut merged_textures: HashMap<String, String> = HashMap::new();
        for model in chain.iter().rev() {
            for (k, v) in &model.textures {
                merged_textures.insert(k.clone(), v.clone());
            }
        }

        // Resolve all `#var` indirections and strip `blocks/` prefixes.
        let resolved_textures: HashMap<String, String> = merged_textures
            .keys()
            .map(|k| {
                let raw_val = &merged_textures[k];
                (k.clone(), resolve_texture_ref(raw_val, &merged_textures))
            })
            .collect();

        for elem in &mut elements {
            for face in elem.faces.values_mut() {
                face.texture = resolve_texture_ref(&face.texture, &merged_textures);
            }
        }

        let resolved = ResolvedModel {
            name: root_key.clone(),
            ambient_occlusion,
            textures: resolved_textures,
            elements,
        };
        let display = merge_display_chain(&chain);
        self.resolved_displays.insert(root_key.clone(), display);
        self.resolved_models.insert(root_key, resolved.clone());
        Ok(resolved)
    }

    /// Load and parse `assets/minecraft/models/item/<name>.json` without resolving parents (cached).
    pub fn load_raw_item_model(&mut self, name: &str) -> Result<RawBlockModel, AssetError> {
        let key = normalize_item_model_name(name);
        if let Some(cached) = self.raw_item_models.get(&key) {
            return Ok(cached.clone());
        }

        let path = format!("assets/minecraft/models/item/{key}.json");
        let bytes = self.read_asset_bytes(&path)?;
        let clean = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
        let parsed: RawBlockModel = serde_json::from_slice(clean)?;
        self.raw_item_models.insert(key, parsed.clone());
        Ok(parsed)
    }

    /// Resolve the inherited [`ItemCameraTransforms`] (`display` block) of a block model.
    pub fn resolve_block_display(
        &mut self,
        model_name: &str,
    ) -> Result<ItemCameraTransforms, AssetError> {
        let key = normalize_block_model_name(model_name);
        if let Some(cached) = self.resolved_displays.get(&key) {
            return Ok(*cached);
        }
        let _ = self.resolve_block_model(&key)?;
        Ok(self
            .resolved_displays
            .get(&key)
            .copied()
            .unwrap_or(ItemCameraTransforms::DEFAULT))
    }

    /// Resolve a Minecraft 1.8.9 item model (`assets/minecraft/models/item/<name>.json`)
    /// by walking its `parent` chain into `models/block/...`, `models/item/...`, or
    /// `builtin/generated` / `builtin/entity` / `builtin/clock` / `builtin/compass`.
    ///
    /// Exact 1-to-1 port of `ModelBlock` parent resolution + `ModelBlock.getAllTransforms()`.
    pub fn resolve_item_model(
        &mut self,
        item_name: &str,
    ) -> Result<ResolvedItemModel, AssetError> {
        let root_key = normalize_item_model_name(item_name);
        if let Some(cached) = self.resolved_item_models.get(&root_key) {
            return Ok(cached.clone());
        }

        let mut chain: Vec<RawBlockModel> = Vec::new();
        let mut visited: HashSet<String> = HashSet::new();
        let mut is_item_ns = true;
        let mut current = root_key.clone();
        let mut parent_builtin: Option<String> = None;

        loop {
            let visit_key = if is_item_ns {
                format!("item/{current}")
            } else {
                format!("block/{current}")
            };
            if !visited.insert(visit_key.clone()) {
                return Err(AssetError::InvalidModel(format!(
                    "cyclic parent chain involving item model '{visit_key}'"
                )));
            }

            let raw = if is_item_ns {
                self.load_raw_item_model(&current)?
            } else {
                self.load_raw_block_model(&current)?
            };
            let next_parent = raw.parent.clone();
            chain.push(raw);

            match next_parent {
                Some(parent_ref) => {
                    let trimmed = parent_ref.strip_prefix("minecraft:").unwrap_or(&parent_ref);
                    if trimmed.starts_with("builtin/") {
                        parent_builtin = Some(trimmed.to_owned());
                        break;
                    } else if trimmed.starts_with("block/") {
                        is_item_ns = false;
                        current = normalize_block_model_name(trimmed);
                    } else if trimmed.starts_with("item/") {
                        is_item_ns = true;
                        current = normalize_item_model_name(trimmed);
                    } else {
                        // Unprefixed parent inside block chain stays in block/, inside item stays in block/
                        is_item_ns = false;
                        current = normalize_block_model_name(trimmed);
                    }
                }
                None => break,
            }
        }

        // Root/parent-first `ambientocclusion` inheritance matching `ModelBlock.java:79-81`.
        let mut ambient_occlusion = true;
        for model in chain.iter().rev() {
            if let Some(ao) = model.ambient_occlusion {
                ambient_occlusion = ao;
                break;
            }
        }

        let mut elements: Vec<ModelElement> = Vec::new();
        for model in &chain {
            if let Some(elems) = &model.elements {
                elements = elems.clone();
                break;
            }
        }

        let mut merged_textures: HashMap<String, String> = HashMap::new();
        for model in chain.iter().rev() {
            for (k, v) in &model.textures {
                merged_textures.insert(k.clone(), v.clone());
            }
        }

        let resolved_textures: HashMap<String, String> = merged_textures
            .keys()
            .map(|k| {
                let raw_val = &merged_textures[k];
                (k.clone(), resolve_texture_ref(raw_val, &merged_textures))
            })
            .collect();

        for elem in &mut elements {
            for face in elem.faces.values_mut() {
                face.texture = resolve_texture_ref(&face.texture, &merged_textures);
            }
        }

        let display = merge_display_chain(&chain);
        let is_built_in_renderer = matches!(parent_builtin.as_deref(), Some("builtin/entity"));
        // In vanilla 1.8.9: `ItemModelGenerator.makeItemModel` sets `gui3d = false` for
        // `builtin/generated` (and clock/compass), whereas `ModelBlock.Deserializer` sets `gui3d = true`
        // for block models and `builtin/entity` (`ModelBakery.MODEL_ENTITY`).
        let is_gui_3d = !matches!(
            parent_builtin.as_deref(),
            Some("builtin/generated" | "builtin/clock" | "builtin/compass")
        );

        let resolved = ResolvedItemModel {
            name: root_key.clone(),
            model: ResolvedModel {
                name: root_key.clone(),
                ambient_occlusion,
                textures: resolved_textures,
                elements,
            },
            display,
            is_gui_3d,
            is_built_in_renderer,
            parent_builtin,
        };
        self.resolved_item_models.insert(root_key, resolved.clone());
        Ok(resolved)
    }

    /// Resolve every weighted model referenced by a specific variant key of a blockstate.
    pub fn resolve_blockstate_variant(
        &mut self,
        block_name: &str,
        variant_key: &str,
    ) -> Result<Vec<ResolvedVariant>, AssetError> {
        let state = self.load_blockstate(block_name)?;
        let variant = state.variants.get(variant_key).ok_or_else(|| {
            AssetError::InvalidModel(format!(
                "variant '{variant_key}' not found in blockstate '{block_name}'"
            ))
        })?;

        let mut out = Vec::with_capacity(variant.as_slice().len());
        for vm in variant.as_slice() {
            let model = self.resolve_block_model(&vm.model)?;
            out.push(ResolvedVariant {
                variant: vm.clone(),
                model,
            });
        }
        Ok(out)
    }

    /// Resolve a blockstate [`VariantModel`] and bake all of its elements and faces into
    /// CCW [`BakedQuad`]s with exact Minecraft 1.8.9 element rotation, variant `x`/`y`
    /// 90-degree rotations around `[0.5, 0.5, 0.5]`, default UV derivation, face UV rotation,
    /// `uvlock`, and rotated `cull_face` indices.
    pub fn bake_variant(&mut self, variant: &VariantModel) -> Result<Vec<BakedQuad>, AssetError> {
        let model = self.resolve_block_model(&variant.model)?;
        Ok(bake_model(&model, variant))
    }
}

impl ModelResolver<'static> {
    /// Create an empty in-memory resolver (useful for unit tests without a jar archive).
    pub fn in_memory() -> Self {
        Self {
            source: ModelSource::None,
            blockstates: HashMap::new(),
            raw_models: HashMap::new(),
            raw_item_models: HashMap::new(),
            resolved_models: HashMap::new(),
            resolved_displays: HashMap::new(),
            resolved_item_models: HashMap::new(),
        }
    }

    /// Register a parsed blockstate in an in-memory resolver.
    pub fn insert_blockstate(&mut self, name: impl AsRef<str>, state: BlockStateFile) {
        self.blockstates
            .insert(normalize_blockstate_name(name.as_ref()), state);
    }

    /// Register a parsed raw block model in an in-memory resolver.
    pub fn insert_raw_model(&mut self, name: impl AsRef<str>, model: RawBlockModel) {
        let key = normalize_block_model_name(name.as_ref());
        self.resolved_models.remove(&key);
        self.resolved_displays.remove(&key);
        self.raw_models.insert(key, model);
    }

    /// Register a parsed raw item model in an in-memory resolver.
    pub fn insert_raw_item_model(&mut self, name: impl AsRef<str>, model: RawBlockModel) {
        let key = normalize_item_model_name(name.as_ref());
        self.resolved_item_models.remove(&key);
        self.raw_item_models.insert(key, model);
    }
}

/// Exact `ModelBlock.getAllTransforms()` / `getTransform(TransformType)` parent-chain merge:
/// child's non-default transform wins per display slot; otherwise inherit from parent.
fn merge_display_chain(chain: &[RawBlockModel]) -> ItemCameraTransforms {
    let pick = |tt: TransformType| -> ItemTransformVec3f {
        for model in chain {
            if let Some(raw_disp) = &model.display {
                let t = raw_disp.to_camera_transforms().get(tt);
                if !t.is_default() {
                    return t;
                }
            }
        }
        ItemTransformVec3f::DEFAULT
    };
    ItemCameraTransforms {
        third_person: pick(TransformType::ThirdPerson),
        first_person: pick(TransformType::FirstPerson),
        head: pick(TransformType::Head),
        gui: pick(TransformType::Gui),
        ground: pick(TransformType::Ground),
        fixed: pick(TransformType::Fixed),
    }
}

/// Normalize an item model reference into its bare stem under `models/item/`
/// (e.g. `"minecraft:item/oak_stairs"` or `"item/oak_stairs"` -> `"oak_stairs"`).
pub(crate) fn normalize_item_model_name(name: &str) -> String {
    let s = name.strip_prefix("minecraft:").unwrap_or(name);
    let s = s.strip_prefix("models/").unwrap_or(s);
    let s = s.strip_prefix("item/").unwrap_or(s);
    let s = s.strip_suffix(".json").unwrap_or(s);
    s.to_owned()
}

/// Normalize a blockstate name into its bare stem (e.g. `"minecraft:oak_stairs"` -> `"oak_stairs"`).
pub(crate) fn normalize_blockstate_name(name: &str) -> String {
    let s = name.strip_prefix("minecraft:").unwrap_or(name);
    let s = s.strip_prefix("blockstates/").unwrap_or(s);
    let s = s.strip_suffix(".json").unwrap_or(s);
    s.to_owned()
}

/// Normalize a block model reference into its bare stem under `models/block/`
/// (e.g. `"minecraft:block/stairs"` or `"block/stairs"` -> `"stairs"`).
pub(crate) fn normalize_block_model_name(name: &str) -> String {
    let s = name.strip_prefix("minecraft:").unwrap_or(name);
    let s = s.strip_prefix("models/").unwrap_or(s);
    let s = s.strip_prefix("block/").unwrap_or(s);
    let s = s.strip_suffix(".json").unwrap_or(s);
    s.to_owned()
}

/// Strip `minecraft:`, `textures/`, `blocks/`, and `.png` from a concrete texture path so it
/// matches tile names stored in [`crate::BlockAtlas`].
pub(crate) fn normalize_texture_name(tex: &str) -> String {
    let s = tex.strip_prefix("minecraft:").unwrap_or(tex);
    let s = s.strip_prefix("textures/").unwrap_or(s);
    let s = s.strip_prefix("blocks/").unwrap_or(s);
    let s = s.strip_suffix(".png").unwrap_or(s);
    s.to_owned()
}

/// Follow `#var` references recursively until reaching a concrete texture name.
/// Unresolved or cyclic references fall back to [`MISSING_TEXTURE_NAME`].
fn resolve_texture_ref(raw: &str, textures: &HashMap<String, String>) -> String {
    let mut current = raw;
    let mut seen: Vec<&str> = Vec::new();

    while let Some(var) = current.strip_prefix('#') {
        if seen.contains(&var) || seen.len() >= 32 {
            return MISSING_TEXTURE_NAME.to_owned();
        }
        seen.push(var);
        match textures.get(var) {
            Some(next) => current = next.as_str(),
            None => return MISSING_TEXTURE_NAME.to_owned(),
        }
    }

    normalize_texture_name(current)
}

/// Canonical 1.8.9 `EnumFacing` names ordered by ID:
/// `0 = down`, `1 = up`, `2 = north`, `3 = south`, `4 = west`, `5 = east`.
const FACE_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// Parse a 1.8.9 face name into its `EnumFacing` index (`0..=5`).
#[inline]
fn face_name_to_id(name: &str) -> Option<u8> {
    match name {
        "down" => Some(0),
        "up" => Some(1),
        "north" => Some(2),
        "south" => Some(3),
        "west" => Some(4),
        "east" => Some(5),
        _ => None,
    }
}

/// Unit outward normal for canonical face ID `0..=5`.
#[inline]
const fn face_base_normal(face_id: u8) -> [f32; 3] {
    match face_id {
        0 => [0.0, -1.0, 0.0], // down
        1 => [0.0, 1.0, 0.0],  // up
        2 => [0.0, 0.0, -1.0], // north
        3 => [0.0, 0.0, 1.0],  // south
        4 => [-1.0, 0.0, 0.0], // west
        _ => [1.0, 0.0, 0.0],  // east
    }
}

/// Default `[u0, v0, u1, v1]` in `0..=16` texel space when `face.uv` is omitted,
/// ported 1-to-1 from Minecraft 1.8.9 `BlockPart.getFaceUvs(EnumFacing)`.
#[inline]
pub fn default_face_uv_16(face_id: u8, from: [f32; 3], to: [f32; 3]) -> [f32; 4] {
    let [fx, fy, fz] = from;
    let [tx, ty, tz] = to;
    match face_id {
        0 | 1 => [fx, fz, tx, tz],                       // DOWN, UP
        2 | 3 => [fx, 16.0 - ty, tx, 16.0 - fy],         // NORTH, SOUTH
        _ => [fz, 16.0 - ty, tz, 16.0 - fy],             // WEST, EAST
    }
}

/// Build the 4 CCW outward-facing vertex positions in block space (`0.0..=1.0`) for `face_id`,
/// ordered `0: TL (u0,v0), 1: BL (u0,v1), 2: BR (u1,v1), 3: TR (u1,v0)`.
#[inline]
fn face_positions(face_id: u8, min: [f32; 3], max: [f32; 3]) -> [[f32; 3]; 4] {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    match face_id {
        // down (-Y): looking from below (+X right, +Z up, -Z down)
        0 => [[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
        // up (+Y): looking from above (+X right, -Z up, +Z down)
        1 => [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        // north (-Z): looking from north (-X right, +Y up)
        2 => [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
        // south (+Z): looking from south (+X right, +Y up)
        3 => [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
        // west (-X): looking from west (+Z right, +Y up)
        4 => [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
        // east (+X): looking from east (-Z right, +Y up)
        _ => [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
    }
}

/// Apply a standard right-handed rotation around `"x"`, `"y"`, or `"z"` by `angle_deg` degrees.
#[inline]
fn rotate_vec_axis(v: [f32; 3], axis: &str, angle_deg: f32) -> [f32; 3] {
    if angle_deg == 0.0 {
        return v;
    }
    let (s, c) = angle_deg.to_radians().sin_cos();
    let [x, y, z] = v;
    match axis {
        "x" => [x, y * c - z * s, y * s + z * c],
        "y" => [x * c + z * s, y, -x * s + z * c],
        "z" => [x * c - y * s, x * s + y * c, z],
        _ => v,
    }
}

/// Exact `FaceBakery.SCALE_ROTATION_22_5` (`1.0 / cos(22.5°) - 1.0`).
const SCALE_ROTATION_22_5: f32 = 1.082_392_2 - 1.0;
/// Exact `FaceBakery.SCALE_ROTATION_GENERAL` (`1.0 / cos(45°) - 1.0`).
const SCALE_ROTATION_GENERAL: f32 = 1.414_213_5 - 1.0;

/// Apply Minecraft 1.8.9 per-element rotation (`FaceBakery.rotatePart`) to a block-space position.
#[inline]
fn apply_element_rotation_pos(pos: [f32; 3], rot: &ElementRotation) -> [f32; 3] {
    let origin = [
        rot.origin[0] / 16.0,
        rot.origin[1] / 16.0,
        rot.origin[2] / 16.0,
    ];
    let rel = [pos[0] - origin[0], pos[1] - origin[1], pos[2] - origin[2]];
    let mut rotated = rotate_vec_axis(rel, &rot.axis, rot.angle);

    if rot.rescale {
        let extra = if (rot.angle.abs() - 22.5).abs() < 1e-4 {
            SCALE_ROTATION_22_5
        } else {
            SCALE_ROTATION_GENERAL
        };
        let scale = 1.0 + extra;
        match rot.axis.as_str() {
            "x" => {
                rotated[1] *= scale;
                rotated[2] *= scale;
            }
            "y" => {
                rotated[0] *= scale;
                rotated[2] *= scale;
            }
            "z" => {
                rotated[0] *= scale;
                rotated[1] *= scale;
            }
            _ => {}
        }
    }

    [
        rotated[0] + origin[0],
        rotated[1] + origin[1],
        rotated[2] + origin[2],
    ]
}

/// Apply blockstate variant `x` rotation (clockwise looking from `+X`, i.e. `-x` right-handed)
/// to a vector relative to the rotation pivot.
#[inline]
fn rotate_variant_x(v: [f32; 3], x_deg: i32) -> [f32; 3] {
    let [x, y, z] = v;
    match x_deg.rem_euclid(360) {
        0 => [x, y, z],
        90 => [x, z, -y],
        180 => [x, -y, -z],
        270 => [x, -z, y],
        deg => {
            let (s, c) = (deg as f32).to_radians().sin_cos();
            [x, y * c + z * s, -y * s + z * c]
        }
    }
}

/// Apply blockstate variant `y` rotation (clockwise looking from `+Y`, i.e. `-y` right-handed)
/// to a vector relative to the rotation pivot.
#[inline]
fn rotate_variant_y(v: [f32; 3], y_deg: i32) -> [f32; 3] {
    let [x, y, z] = v;
    match y_deg.rem_euclid(360) {
        0 => [x, y, z],
        90 => [-z, y, x],
        180 => [-x, y, -z],
        270 => [z, y, -x],
        deg => {
            let (s, c) = (deg as f32).to_radians().sin_cos();
            [x * c - z * s, y, x * s + z * c]
        }
    }
}

/// Apply blockstate variant `x` then `y` rotation to a direction vector.
#[inline]
fn rotate_variant_vec(v: [f32; 3], x_deg: i32, y_deg: i32) -> [f32; 3] {
    rotate_variant_y(rotate_variant_x(v, x_deg), y_deg)
}

/// Apply blockstate variant `x` then `y` rotation around `[0.5, 0.5, 0.5]` to a block-space point.
#[inline]
fn rotate_variant_pos(pos: [f32; 3], x_deg: i32, y_deg: i32) -> [f32; 3] {
    if x_deg.rem_euclid(360) == 0 && y_deg.rem_euclid(360) == 0 {
        return pos;
    }
    let rel = [pos[0] - 0.5, pos[1] - 0.5, pos[2] - 0.5];
    let r = rotate_variant_vec(rel, x_deg, y_deg);
    [r[0] + 0.5, r[1] + 0.5, r[2] + 0.5]
}

/// Rotate a canonical face ID (`0..=5`) by one 90-degree clockwise step around `+X`.
#[inline]
const fn rotate_face_x90(face_id: u8) -> u8 {
    match face_id {
        0 => 3, // down -> south
        3 => 1, // south -> up
        1 => 2, // up -> north
        2 => 0, // north -> down
        other => other,
    }
}

/// Rotate a canonical face ID (`0..=5`) by one 90-degree clockwise step around `+Y`.
#[inline]
const fn rotate_face_y90(face_id: u8) -> u8 {
    match face_id {
        2 => 5, // north -> east
        5 => 3, // east -> south
        3 => 4, // south -> west
        4 => 2, // west -> north
        other => other,
    }
}

/// Rotate a canonical face ID (`0..=5`) by blockstate variant `x` (first) and `y` (second).
#[inline]
fn rotate_face_id(mut face_id: u8, x_deg: i32, y_deg: i32) -> u8 {
    let x_steps = (x_deg.rem_euclid(360) / 90) % 4;
    let y_steps = (y_deg.rem_euclid(360) / 90) % 4;
    for _ in 0..x_steps {
        face_id = rotate_face_x90(face_id);
    }
    for _ in 0..y_steps {
        face_id = rotate_face_y90(face_id);
    }
    face_id
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-7 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Exact `ModelRotation.rotateVertex(EnumFacing, int)`.
#[inline]
fn rotate_vertex_index(face_id: u8, vertex_idx: usize, x_deg: i32, y_deg: i32) -> usize {
    let qx = ((x_deg.rem_euclid(360) / 90) % 4) as usize;
    let qy = ((y_deg.rem_euclid(360) / 90) % 4) as usize;
    let mut idx = vertex_idx;
    if face_id == 4 || face_id == 5 {
        idx = (idx + qx) % 4;
    }
    let mut f = face_id;
    for _ in 0..qx {
        f = rotate_face_x90(f);
    }
    if f == 0 || f == 1 {
        idx = (idx + qy) % 4;
    }
    idx
}

/// Exact `FaceBakery.getFacingFromVertexData(int[])`: computes dominant cardinal `EnumFacing`
/// from vertices `0, 1, 2` via `cross(v2 - v1, v0 - v1)`.
#[inline]
fn get_facing_from_positions(positions: &[[f32; 3]; 4]) -> u8 {
    let v1 = [
        positions[0][0] - positions[1][0],
        positions[0][1] - positions[1][1],
        positions[0][2] - positions[1][2],
    ];
    let v2 = [
        positions[2][0] - positions[1][0],
        positions[2][1] - positions[1][1],
        positions[2][2] - positions[1][2],
    ];
    let cross = [
        v2[1] * v1[2] - v2[2] * v1[1],
        v2[2] * v1[0] - v2[0] * v1[2],
        v2[0] * v1[1] - v2[1] * v1[0],
    ];
    let len = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    if len <= 1e-7 {
        return 1; // EnumFacing.UP
    }
    let n = [cross[0] / len, cross[1] / len, cross[2] / len];
    let mut best_face: Option<u8> = None;
    let mut best_dot = 0.0f32;
    for f in 0u8..6 {
        let d = dot3(n, face_base_normal(f));
        if d >= 0.0 && d > best_dot {
            best_dot = d;
            best_face = Some(f);
        }
    }
    best_face.unwrap_or(1)
}

/// Exact `FaceBakery.lockUv` / `lockVertexUv`: projects each vertex's rotated `(x, y, z)`
/// onto the rotated cardinal face's world UV axes and writes to `BlockFaceUV.func_178345_c(i)`.
#[inline]
fn lock_quad_uvs(positions: &[[f32; 3]; 4], facing: u8, rot_shift: usize, uvs: &mut [[f32; 2]; 4]) {
    let prev = *uvs;
    let _ = prev;
    for i in 0..4 {
        let mut x = positions[i][0];
        let mut y = positions[i][1];
        let mut z = positions[i][2];
        if !(-0.1..1.1).contains(&x) {
            x -= x.floor();
        }
        if !(-0.1..1.1).contains(&y) {
            y -= y.floor();
        }
        if !(-0.1..1.1).contains(&z) {
            z -= z.floor();
        }
        let (u, v) = match facing {
            0 => (x, 1.0 - z),       // DOWN
            1 => (x, z),             // UP
            2 => (1.0 - x, 1.0 - y), // NORTH
            3 => (x, 1.0 - y),       // SOUTH
            4 => (z, 1.0 - y),       // WEST
            _ => (1.0 - z, 1.0 - y), // EAST
        };
        let dst = (i + (4 - (rot_shift % 4))) % 4;
        uvs[dst] = [u, v];
    }
}

/// Exact `FaceBakery.applyFacing(int[], EnumFacing)`: reorders axis-aligned quad vertices
/// into canonical `EnumFaceDirection` order for `facing` while preserving each corner's UV.
#[inline]
fn apply_facing_canonical(positions: &mut [[f32; 3]; 4], uvs: &mut [[f32; 2]; 4], facing: u8) {
    let orig_pos = *positions;
    let orig_uvs = *uvs;
    let mut min = [999.0f32; 3];
    let mut max = [-999.0f32; 3];
    for p in &orig_pos {
        for axis in 0..3 {
            if p[axis] < min[axis] {
                min[axis] = p[axis];
            }
            if p[axis] > max[axis] {
                max[axis] = p[axis];
            }
        }
    }
    let canon = face_positions(facing, min, max);
    for dst in 0..4 {
        let target = canon[dst];
        positions[dst] = target;
        for src in 0..4 {
            let p = orig_pos[src];
            if (target[0] - p[0]).abs() < 1e-4
                && (target[1] - p[1]).abs() < 1e-4
                && (target[2] - p[2]).abs() < 1e-4
            {
                uvs[dst] = orig_uvs[src];
            }
        }
    }
}

/// Bake a pre-resolved [`ResolvedModel`] with the rotation and `uvlock` settings of `variant`
/// into CCW [`BakedQuad`]s, ported 1-to-1 from Minecraft 1.8.9 `FaceBakery.makeBakedQuad`.
pub fn bake_model(model: &ResolvedModel, variant: &VariantModel) -> Vec<BakedQuad> {
    let total_faces: usize = model.elements.iter().map(|e| e.faces.len()).sum();
    let mut quads = Vec::with_capacity(total_faces);

    let rx = variant.x.rem_euclid(360);
    let ry = variant.y.rem_euclid(360);
    let has_variant_rot = rx != 0 || ry != 0;

    for elem in &model.elements {
        let min = [
            elem.from[0] / 16.0,
            elem.from[1] / 16.0,
            elem.from[2] / 16.0,
        ];
        let max = [elem.to[0] / 16.0, elem.to[1] / 16.0, elem.to[2] / 16.0];

        for (face_idx, &face_name) in FACE_NAMES.iter().enumerate() {
            let Some(face) = elem.faces.get(face_name) else {
                continue;
            };
            let face_id = face_idx as u8;

            // 1. Base CCW vertex positions in block space [0..=1] (`EnumFaceDirection`).
            let base_positions = face_positions(face_id, min, max);
            let mut normal = face_base_normal(face_id);

            // 2. Compute base UVs via `BlockPart.getFaceUvs` + `BlockFaceUV` (`face.rotation`).
            let raw_uv = face
                .uv
                .unwrap_or_else(|| default_face_uv_16(face_id, elem.from, elem.to));
            let u0 = raw_uv[0] / 16.0;
            let v0 = raw_uv[1] / 16.0;
            let u1 = raw_uv[2] / 16.0;
            let v1 = raw_uv[3] / 16.0;
            let base_uvs = [[u0, v0], [u0, v1], [u1, v1], [u1, v0]];
            let rot_shift = (face.rotation.div_euclid(90)).rem_euclid(4) as usize;

            // 3. `FaceBakery.fillVertexData`: rotate each vertex by `partRotation` then
            //    `modelRotation`, and store into `modelRotation.rotateVertex(face, v)`.
            let mut positions = [[0.0f32; 3]; 4];
            let mut uvs = [[0.0f32; 2]; 4];
            for v in 0..4 {
                let mut pos = base_positions[v];
                if let Some(rot) = &elem.rotation {
                    pos = apply_element_rotation_pos(pos, rot);
                }
                let dst_v = if has_variant_rot {
                    pos = rotate_variant_pos(pos, rx, ry);
                    rotate_vertex_index(face_id, v, rx, ry)
                } else {
                    v
                };
                positions[dst_v] = pos;
                uvs[dst_v] = base_uvs[(v + rot_shift) % 4];
            }

            if let Some(rot) = &elem.rotation {
                normal = rotate_vec_axis(normal, &rot.axis, rot.angle);
            }
            if has_variant_rot {
                normal = rotate_variant_vec(normal, rx, ry);
            }
            normal = normalize3(normal);

            // 4. `FaceBakery.getFacingFromVertexData` + `lockUv` + `applyFacing`.
            let dominant_face = get_facing_from_positions(&positions);
            if variant.uvlock {
                lock_quad_uvs(&positions, dominant_face, rot_shift, &mut uvs);
            }
            if elem.rotation.is_none() {
                // Only canonicalize non-degenerate axis-aligned quads.
                let e1 = [
                    positions[1][0] - positions[0][0],
                    positions[1][1] - positions[0][1],
                    positions[1][2] - positions[0][2],
                ];
                let e2 = [
                    positions[2][0] - positions[0][0],
                    positions[2][1] - positions[0][1],
                    positions[2][2] - positions[0][2],
                ];
                let cx = e1[1] * e2[2] - e1[2] * e2[1];
                let cy = e1[2] * e2[0] - e1[0] * e2[2];
                let cz = e1[0] * e2[1] - e1[1] * e2[0];
                if cx * cx + cy * cy + cz * cz > 1e-10 {
                    apply_facing_canonical(&mut positions, &mut uvs, dominant_face);
                    normal = face_base_normal(dominant_face);
                }
            } else {
                let e1 = [
                    positions[1][0] - positions[0][0],
                    positions[1][1] - positions[0][1],
                    positions[1][2] - positions[0][2],
                ];
                let e2 = [
                    positions[2][0] - positions[0][0],
                    positions[2][1] - positions[0][1],
                    positions[2][2] - positions[0][2],
                ];
                let cx = e1[1] * e2[2] - e1[2] * e2[1];
                let cy = e1[2] * e2[0] - e1[0] * e2[2];
                let cz = e1[0] * e2[1] - e1[1] * e2[0];
                if cx * normal[0] + cy * normal[1] + cz * normal[2] < 0.0 {
                    normal = [-normal[0], -normal[1], -normal[2]];
                }
            }

            // 5. Rotate cullface by variant x then y.
            let cull_face = face
                .cullface
                .as_deref()
                .and_then(face_name_to_id)
                .map(|id| rotate_face_id(id, rx, ry));

            quads.push(BakedQuad {
                positions,
                uvs,
                normal,
                cull_face,
                tint_index: face.tintindex.unwrap_or(-1),
                shade: elem.shade,
                ambient_occlusion: model.ambient_occlusion,
                texture_name: face.texture.clone(),
            });
        }
    }

    quads
}

/// Exact 1-to-1 port of Minecraft 1.8.9 `ItemModelGenerator.java`:
/// generates the 1/16-thick (`z = 7.5..8.5`) extruded 3D item elements (front/back faces +
/// merged perimeter pixel spans) from an RGBA8 sprite for `builtin/generated` item models.
#[cfg(test)]
fn generate_item_layer_elements(
    rgba: &[u8],
    width: u32,
    height: u32,
    layer_index: i32,
    texture_name: &str,
) -> Vec<ModelElement> {
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
        return Vec::new();
    }

    let mut elements = Vec::new();

    // Front (+Z south) and back (-Z north) faces: `func_178394_a`
    let mut main_faces = HashMap::with_capacity(2);
    main_faces.insert(
        "south".to_owned(),
        ModelFace {
            uv: Some([0.0, 0.0, 16.0, 16.0]),
            texture: texture_name.to_owned(),
            cullface: None,
            rotation: 0,
            tintindex: Some(layer_index),
        },
    );
    main_faces.insert(
        "north".to_owned(),
        ModelFace {
            uv: Some([16.0, 0.0, 0.0, 16.0]),
            texture: texture_name.to_owned(),
            cullface: None,
            rotation: 0,
            tintindex: Some(layer_index),
        },
    );
    elements.push(ModelElement {
        from: [0.0, 0.0, 7.5],
        to: [16.0, 16.0, 8.5],
        rotation: None,
        shade: true,
        faces: main_faces,
    });

    // Edge spans: `ItemModelGenerator.func_178393_a` & `func_178397_a`
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SpanFacing {
        Up,
        Down,
        Left,
        Right,
    }
    impl SpanFacing {
        const ALL: [Self; 4] = [Self::Up, Self::Down, Self::Left, Self::Right];
        const fn face_name(self) -> &'static str {
            match self {
                Self::Up => "up",
                Self::Down => "down",
                Self::Left => "east",
                Self::Right => "west",
            }
        }
        const fn dx(self) -> i32 {
            match self {
                Self::Left => -1,
                Self::Right => 1,
                Self::Up | Self::Down => 0,
            }
        }
        const fn dy(self) -> i32 {
            match self {
                Self::Up => -1,
                Self::Down => 1,
                Self::Left | Self::Right => 0,
            }
        }
        const fn is_horizontal(self) -> bool {
            matches!(self, Self::Up | Self::Down)
        }
    }
    struct Span {
        facing: SpanFacing,
        min: i32,
        max: i32,
        anchor: i32,
    }

    let is_transparent = |x: i32, y: i32| -> bool {
        if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
            return true;
        }
        let idx = ((y as u32 * width + x as u32) * 4) as usize;
        rgba[idx + 3] == 0
    };

    let mut spans: Vec<Span> = Vec::new();
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let opaque = !is_transparent(x, y);
            if !opaque {
                continue;
            }
            for facing in SpanFacing::ALL {
                if is_transparent(x + facing.dx(), y + facing.dy()) {
                    let anchor = if facing.is_horizontal() { y } else { x };
                    let coord = if facing.is_horizontal() { x } else { y };
                    // Exact `ItemModelGenerator.func_178395_a`: only extend a span if contiguous
                    // (`coord == max + 1` or `coord + 1 == min`), never bridging transparent gaps!
                    if let Some(existing) = spans.iter_mut().find(|s| {
                        s.facing == facing
                            && s.anchor == anchor
                            && (coord == s.max + 1 || coord + 1 == s.min)
                    }) {
                        if coord < existing.min {
                            existing.min = coord;
                        } else if coord > existing.max {
                            existing.max = coord;
                        }
                    } else {
                        spans.push(Span {
                            facing,
                            min: coord,
                            max: coord,
                            anchor,
                        });
                    }
                }
            }
        }
    }

    let fw = width as f32;
    let fh = height as f32;
    let sx = 16.0 / fw;
    let sy = 16.0 / fh;

    for span in spans {
        let smin = span.min as f32;
        let smax = span.max as f32;
        let anchor = span.anchor as f32;
        let (
            mut x0,
            mut y0,
            mut x1,
            mut y1,
            mut u0,
            mut v0,
            mut u1,
            mut v1,
            uv_sx,
            uv_sy,
        ) = match span.facing {
            SpanFacing::Up => (
                smin,
                anchor,
                smax + 1.0,
                anchor,
                smin,
                anchor,
                smax + 1.0,
                anchor,
                16.0 / fw,
                16.0 / (fh - 1.0).max(1.0),
            ),
            SpanFacing::Down => (
                smin,
                anchor + 1.0,
                smax + 1.0,
                anchor + 1.0,
                smin,
                anchor,
                smax + 1.0,
                anchor,
                16.0 / fw,
                16.0 / (fh - 1.0).max(1.0),
            ),
            SpanFacing::Left => (
                anchor,
                smin,
                anchor,
                smax + 1.0,
                anchor,
                smax + 1.0,
                anchor,
                smin,
                16.0 / (fw - 1.0).max(1.0),
                16.0 / fh,
            ),
            SpanFacing::Right => (
                anchor + 1.0,
                smin,
                anchor + 1.0,
                smax + 1.0,
                anchor,
                smax + 1.0,
                anchor,
                smin,
                16.0 / (fw - 1.0).max(1.0),
                16.0 / fh,
            ),
        };
        x0 *= sx;
        x1 *= sx;
        y0 = 16.0 - y0 * sy;
        y1 = 16.0 - y1 * sy;
        u0 *= uv_sx;
        u1 *= uv_sx;
        v0 *= uv_sy;
        v1 *= uv_sy;

        let mut faces = HashMap::with_capacity(1);
        faces.insert(
            span.facing.face_name().to_owned(),
            ModelFace {
                uv: Some([u0, v0, u1, v1]),
                texture: texture_name.to_owned(),
                cullface: None,
                rotation: 0,
                tintindex: Some(layer_index),
            },
        );
        let (from, to) = match span.facing {
            SpanFacing::Up => ([x0, y0, 7.5], [x1, y0, 8.5]),
            SpanFacing::Down => ([x0, y1, 7.5], [x1, y1, 8.5]),
            SpanFacing::Left => ([x0, y0, 7.5], [x0, y1, 8.5]),
            SpanFacing::Right => ([x1, y0, 7.5], [x1, y1, 8.5]),
        };
        elements.push(ModelElement {
            from,
            to,
            rotation: None,
            shade: true,
            faces,
        });
    }

    elements
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn parses_single_and_array_blockstate_variants() {
        let json = r#"{
            "variants": {
                "snowy=false": [
                    { "model": "grass_normal" },
                    { "model": "grass_normal", "y": 90, "weight": 3 }
                ],
                "snowy=true": { "model": "grass_snowed", "x": 180, "uvlock": true }
            }
        }"#;
        let state: BlockStateFile = serde_json::from_str(json).expect("valid blockstate JSON");

        match state.variants.get("snowy=false").expect("snowy=false") {
            BlockStateVariant::Multiple(list) => {
                assert_eq!(list.len(), 2);
                assert_eq!(list[0].model, "grass_normal");
                assert_eq!(list[0].y, 0);
                assert_eq!(list[0].weight, 1);
                assert_eq!(list[1].y, 90);
                assert_eq!(list[1].weight, 3);
            }
            other => panic!("expected Multiple variant, got {other:?}"),
        }

        match state.variants.get("snowy=true").expect("snowy=true") {
            BlockStateVariant::Single(v) => {
                assert_eq!(v.model, "grass_snowed");
                assert_eq!(v.x, 180);
                assert!(v.uvlock);
                assert_eq!(v.weight, 1);
            }
            other => panic!("expected Single variant, got {other:?}"),
        }
    }

    #[test]
    fn resolves_parent_chain_and_recursive_texture_vars_in_memory() {
        let mut resolver = ModelResolver::in_memory();

        let cube: RawBlockModel = serde_json::from_str(
            r##"{
                "elements": [{
                    "from": [0, 0, 0],
                    "to": [16, 16, 16],
                    "faces": {
                        "up": { "texture": "#up", "cullface": "up" },
                        "north": { "texture": "#north", "cullface": "north", "rotation": 90 }
                    }
                }]
            }"##,
        )
        .unwrap();

        let cube_all: RawBlockModel = serde_json::from_str(
            r##"{
                "parent": "block/cube",
                "ambientocclusion": false,
                "textures": {
                    "particle": "#all",
                    "up": "#all",
                    "north": "#side"
                }
            }"##,
        )
        .unwrap();

        let child: RawBlockModel = serde_json::from_str(
            r##"{
                "parent": "block/cube_all",
                "textures": {
                    "all": "blocks/stone",
                    "side": "#all"
                }
            }"##,
        )
        .unwrap();

        resolver.insert_raw_model("cube", cube);
        resolver.insert_raw_model("cube_all", cube_all);
        resolver.insert_raw_model("custom_stone", child);

        let resolved = resolver
            .resolve_block_model("custom_stone")
            .expect("resolve custom_stone");
        assert!(!resolved.ambient_occlusion);
        assert_eq!(resolved.particle_texture(), Some("stone"));
        assert_eq!(resolved.elements.len(), 1);
        assert!(resolved.elements[0].shade);
        assert_eq!(resolved.elements[0].faces["up"].texture, "stone");
        assert_eq!(resolved.elements[0].faces["north"].texture, "stone");
        assert_eq!(resolved.elements[0].faces["north"].rotation, 90);
    }

    #[test]
    fn detects_cyclic_parents_and_cyclic_texture_vars() {
        let mut resolver = ModelResolver::in_memory();
        resolver.insert_raw_model(
            "a",
            serde_json::from_str(r#"{ "parent": "block/b" }"#).unwrap(),
        );
        resolver.insert_raw_model(
            "b",
            serde_json::from_str(r#"{ "parent": "block/a" }"#).unwrap(),
        );
        assert!(matches!(
            resolver.resolve_block_model("a"),
            Err(AssetError::InvalidModel(_))
        ));

        resolver.insert_raw_model(
            "bad_tex",
            serde_json::from_str(
                r##"{
                    "textures": { "x": "#y", "y": "#x" },
                    "elements": [{
                        "from": [0, 0, 0],
                        "to": [16, 16, 16],
                        "faces": { "up": { "texture": "#x" } }
                    }]
                }"##,
            )
            .unwrap(),
        );
        let resolved = resolver.resolve_block_model("bad_tex").unwrap();
        assert_eq!(
            resolved.elements[0].faces["up"].texture,
            MISSING_TEXTURE_NAME
        );
    }

    fn vanilla_jar_path() -> Option<&'static Path> {
        let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
        if path.exists() { Some(path) } else { None }
    }

    #[test]
    fn resolves_vanilla_189_showcase_blockstates_and_models() {
        let Some(jar_path) = vanilla_jar_path() else {
            eprintln!("skipping vanilla 1.8.9 model test: client.zip not found");
            return;
        };

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let atlas = assets.build_block_atlas().expect("build block atlas");
        let mut resolver = assets.model_resolver();

        // Real 1.8.9 blockstate names (note: oak fence is named `fence` in 1.8.9 blockstates
        // and references `oak_fence_post`, `oak_fence_n`, ..., `oak_fence_nsew`).
        let blockstates = [
            ("grass", "snowy=false"),
            ("stone", "normal"),
            ("oak_stairs", "facing=east,half=bottom,shape=straight"),
            ("torch", "facing=up"),
            ("tall_grass", "normal"),
            ("fence", "east=false,north=false,south=false,west=false"),
        ];

        for (block_name, variant_key) in blockstates {
            let resolved_variants = resolver
                .resolve_blockstate_variant(block_name, variant_key)
                .unwrap_or_else(|e| {
                    panic!("failed to resolve {block_name}[{variant_key}]: {e}")
                });
            assert!(
                !resolved_variants.is_empty(),
                "{block_name}[{variant_key}] should have at least one variant model"
            );

            for rv in &resolved_variants {
                assert!(
                    !rv.model.elements.is_empty(),
                    "model '{}' for {block_name} should have non-empty elements",
                    rv.model.name
                );
                let mut face_count = 0usize;
                for elem in &rv.model.elements {
                    for (dir, face) in &elem.faces {
                        face_count += 1;
                        assert!(
                            atlas.get_opt(&face.texture).is_some(),
                            "texture '{}' on face '{dir}' of model '{}' (block '{block_name}') must exist in BlockAtlas",
                            face.texture,
                            rv.model.name
                        );
                    }
                }
                assert!(
                    face_count > 0,
                    "model '{}' for {block_name} should have at least one face",
                    rv.model.name
                );
            }
        }

        // Verify specific expected model resolution properties directly.
        let grass = resolver.resolve_block_model("grass_normal").unwrap();
        assert_eq!(grass.elements.len(), 2);
        assert_eq!(grass.texture("top"), Some("grass_top"));
        assert_eq!(grass.texture("overlay"), Some("grass_side_overlay"));
        assert_eq!(grass.elements[0].faces["up"].tintindex, Some(0));

        let stone = resolver.resolve_block_model("stone").unwrap();
        assert_eq!(stone.elements.len(), 1);
        assert_eq!(stone.elements[0].faces["up"].texture, "stone");

        let stairs = resolver.resolve_block_model("oak_stairs").unwrap();
        assert_eq!(stairs.elements.len(), 2);
        assert_eq!(stairs.particle_texture(), Some("planks_oak"));
        assert_eq!(stairs.elements[0].faces["north"].texture, "planks_oak");

        let torch = resolver.resolve_block_model("normal_torch").unwrap();
        assert!(!torch.ambient_occlusion);
        assert_eq!(torch.elements.len(), 3);
        assert!(!torch.elements[0].shade);
        assert_eq!(torch.elements[0].faces["up"].texture, "torch_on");

        let tall_grass = resolver.resolve_block_model("tall_grass").unwrap();
        assert!(!tall_grass.ambient_occlusion);
        assert_eq!(tall_grass.elements.len(), 2);
        assert!(tall_grass.elements[0].rotation.is_some());
        assert_eq!(tall_grass.elements[0].faces["north"].texture, "tallgrass");

        let oak_fence = resolver.resolve_block_model("oak_fence_post").unwrap();
        assert_eq!(oak_fence.elements.len(), 1);
        assert_eq!(oak_fence.elements[0].faces["up"].texture, "planks_oak");
    }

    #[test]
    fn resolves_all_vanilla_189_blockstates_without_error() {
        let Some(jar_path) = vanilla_jar_path() else {
            eprintln!("skipping full vanilla 1.8.9 blockstate sweep: client.zip not found");
            return;
        };

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let atlas = assets.build_block_atlas().expect("build block atlas");
        let blockstate_names = assets.list_blockstates();
        assert!(
            blockstate_names.len() >= 300,
            "expected ~340 vanilla 1.8.9 blockstates, found {}",
            blockstate_names.len()
        );

        let mut resolver = assets.model_resolver();
        let mut resolved_model_refs = 0usize;

        for bs_name in &blockstate_names {
            let state = resolver
                .load_blockstate(bs_name)
                .unwrap_or_else(|e| panic!("failed to parse blockstate '{bs_name}': {e}"));
            for (variant_key, variant) in &state.variants {
                for vm in variant.as_slice() {
                    let model = resolver.resolve_block_model(&vm.model).unwrap_or_else(|e| {
                        panic!(
                            "failed to resolve model '{}' referenced by '{bs_name}[{variant_key}]': {e}",
                            vm.model
                        )
                    });
                    resolved_model_refs += 1;
                    for elem in &model.elements {
                        for face in elem.faces.values() {
                            assert!(
                                atlas.get_opt(&face.texture).is_some(),
                                "unresolved/missing atlas texture '{}' in model '{}' (blockstate '{bs_name}')",
                                face.texture,
                                model.name
                            );
                        }
                    }
                }
            }
        }

        assert!(resolved_model_refs > 500);
    }

    fn assert_valid_baked_quads(quads: &[BakedQuad], label: &str) {
        assert!(!quads.is_empty(), "{label} should produce at least one quad");
        for (i, q) in quads.iter().enumerate() {
            for p in &q.positions {
                assert!(
                    p[0].is_finite() && p[1].is_finite() && p[2].is_finite(),
                    "{label}[{i}] has non-finite position: {p:?}"
                );
            }
            for uv in &q.uvs {
                assert!(
                    uv[0].is_finite() && uv[1].is_finite(),
                    "{label}[{i}] has non-finite uv: {uv:?}"
                );
            }
            assert!(
                q.normal[0].is_finite() && q.normal[1].is_finite() && q.normal[2].is_finite(),
                "{label}[{i}] has non-finite normal: {:?}",
                q.normal
            );
            let nlen = (q.normal[0] * q.normal[0]
                + q.normal[1] * q.normal[1]
                + q.normal[2] * q.normal[2])
                .sqrt();
            assert!(
                (nlen - 1.0).abs() < 1e-4,
                "{label}[{i}] normal is not unit length ({nlen}): {:?}",
                q.normal
            );
            if let Some(cf) = q.cull_face {
                assert!(cf < 6, "{label}[{i}] invalid cull_face {cf}");
            }
            assert!(
                !q.texture_name.is_empty(),
                "{label}[{i}] has empty texture_name"
            );

            // Verify CCW winding matches outward normal for non-degenerate quads.
            let e1 = [
                q.positions[1][0] - q.positions[0][0],
                q.positions[1][1] - q.positions[0][1],
                q.positions[1][2] - q.positions[0][2],
            ];
            let e2 = [
                q.positions[2][0] - q.positions[0][0],
                q.positions[2][1] - q.positions[0][1],
                q.positions[2][2] - q.positions[0][2],
            ];
            let cross = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let area = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
            if area > 1e-6 {
                let geom_n = [cross[0] / area, cross[1] / area, cross[2] / area];
                let alignment = dot3(geom_n, q.normal);
                assert!(
                    alignment > 0.999,
                    "{label}[{i}] CCW winding normal {geom_n:?} disagrees with quad normal {:?} (dot={alignment})",
                    q.normal
                );
            }
        }
    }

    #[test]
    fn bakes_default_uvs_face_rotation_and_cullface_rotation_in_memory() {
        let mut resolver = ModelResolver::in_memory();
        let slab: RawBlockModel = serde_json::from_str(
            r##"{
                "textures": { "all": "blocks/stone" },
                "elements": [{
                    "from": [0, 0, 0],
                    "to": [16, 8, 16],
                    "faces": {
                        "up": { "texture": "#all", "rotation": 90 },
                        "north": { "texture": "#all", "cullface": "north" },
                        "east": { "texture": "#all", "cullface": "east" }
                    }
                }]
            }"##,
        )
        .unwrap();
        resolver.insert_raw_model("half_slab", slab);

        // Unrotated: verify default UVs for north (y in 0..8 -> v in 0.5..1.0) and 90-deg UV rotation on up.
        let v0 = VariantModel {
            model: "half_slab".to_owned(),
            x: 0,
            y: 0,
            uvlock: false,
            weight: 1,
        };
        let quads0 = resolver.bake_variant(&v0).expect("bake unrotated slab");
        assert_eq!(quads0.len(), 3);
        assert_valid_baked_quads(&quads0, "half_slab_0");

        // Order is canonical: up (1), north (2), east (5).
        assert_eq!(quads0[0].normal, [0.0, 1.0, 0.0]);
        assert_eq!(
            quads0[0].uvs,
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]
        );
        assert_eq!(quads0[1].normal, [0.0, 0.0, -1.0]);
        assert_eq!(quads0[1].cull_face, Some(2));
        assert_eq!(
            quads0[1].uvs,
            [[0.0, 0.5], [0.0, 1.0], [1.0, 1.0], [1.0, 0.5]]
        );

        // Rotate x: 180, y: 90:
        // - north (2) -> x180 -> south (3) -> y90 -> west (4)
        // - east (5)  -> x180 -> east (5)  -> y90 -> south (3)
        // - up (1)    -> x180 -> down (0)  -> y90 -> down (0)
        let v_rot = VariantModel {
            model: "half_slab".to_owned(),
            x: 180,
            y: 90,
            uvlock: true,
            weight: 1,
        };
        let quads_rot = resolver.bake_variant(&v_rot).expect("bake rotated slab");
        assert_valid_baked_quads(&quads_rot, "half_slab_x180_y90");
        assert_eq!(quads_rot[0].normal, [0.0, -1.0, 0.0]);
        assert_eq!(quads_rot[1].normal, [-1.0, 0.0, 0.0]);
        assert_eq!(quads_rot[1].cull_face, Some(4));
        assert_eq!(quads_rot[2].normal, [0.0, 0.0, 1.0]);
        assert_eq!(quads_rot[2].cull_face, Some(3));
    }

    #[test]
    fn bakes_vanilla_189_grass_stairs_and_torch_variants() {
        let Some(jar_path) = vanilla_jar_path() else {
            eprintln!("skipping vanilla 1.8.9 bake_variant test: client.zip not found");
            return;
        };

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let mut resolver = assets.model_resolver();

        // 1. Grass (`snowy=false` variants including y=0, 90, 180, 270).
        let grass_state = resolver.load_blockstate("grass").expect("load grass");
        let grass_variants = grass_state.variants["snowy=false"].as_slice();
        assert!(!grass_variants.is_empty());
        for (idx, vm) in grass_variants.iter().enumerate() {
            let quads = resolver
                .bake_variant(vm)
                .unwrap_or_else(|e| panic!("bake grass[{idx}] failed: {e}"));
            assert_eq!(quads.len(), 10, "grass_normal has 6 base + 4 overlay faces");
            assert_valid_baked_quads(&quads, "grass_normal");
            assert!(quads.iter().any(|q| q.texture_name == "grass_top" && q.tint_index == 0));
            assert!(
                quads
                    .iter()
                    .any(|q| q.texture_name == "grass_side_overlay" && q.tint_index == 0)
            );
            assert!(quads.iter().any(|q| q.texture_name == "dirt" && q.tint_index == -1));
        }

        // 2. Oak stairs with y: 90 and x: 180 (plus combined x: 180, y: 90).
        let stairs_y90 = VariantModel {
            model: "oak_stairs".to_owned(),
            x: 0,
            y: 90,
            uvlock: true,
            weight: 1,
        };
        let quads_y90 = resolver
            .bake_variant(&stairs_y90)
            .expect("bake oak_stairs y=90");
        assert_eq!(quads_y90.len(), 12);
        assert_valid_baked_quads(&quads_y90, "oak_stairs_y90");
        // The upper step (originally x in 0.5..1.0) should now occupy z in 0.5..1.0.
        let upper_quads_y90: Vec<&BakedQuad> = quads_y90
            .iter()
            .filter(|q| q.positions.iter().any(|p| p[1] > 0.75))
            .collect();
        assert!(!upper_quads_y90.is_empty());
        for q in &upper_quads_y90 {
            for p in &q.positions {
                assert!(
                    p[2] >= 0.5 - 1e-5,
                    "upper step with y=90 should be on south half (z >= 0.5), got {p:?}"
                );
            }
        }
        // Original east cullface (5) rotated by y=90 becomes south cullface (3).
        assert!(quads_y90.iter().any(|q| q.cull_face == Some(3)));

        let stairs_x180 = VariantModel {
            model: "oak_stairs".to_owned(),
            x: 180,
            y: 0,
            uvlock: true,
            weight: 1,
        };
        let quads_x180 = resolver
            .bake_variant(&stairs_x180)
            .expect("bake oak_stairs x=180");
        assert_eq!(quads_x180.len(), 12);
        assert_valid_baked_quads(&quads_x180, "oak_stairs_x180");
        // Upside-down stair: the lower half (y < 0.25) should only be on the east half (x >= 0.5).
        let lower_quads_x180: Vec<&BakedQuad> = quads_x180
            .iter()
            .filter(|q| q.positions.iter().any(|p| p[1] < 0.25))
            .collect();
        assert!(!lower_quads_x180.is_empty());
        for q in &lower_quads_x180 {
            for p in &q.positions {
                assert!(
                    p[0] >= 0.5 - 1e-5,
                    "inverted lower step with x=180 should stay on east half (x >= 0.5), got {p:?}"
                );
            }
        }
        // Bottom slab's original down face (cull_face 0) flips to up (cull_face 1) at y == 1.0.
        assert!(quads_x180.iter().any(|q| {
            q.cull_face == Some(1)
                && (q.normal[1] - 1.0).abs() < 1e-5
                && q.positions.iter().all(|p| (p[1] - 1.0).abs() < 1e-5)
        }));

        // 3. Torch: standing (`facing=up`) and tilted wall torches (`facing=east`, `facing=south`).
        let torch_state = resolver.load_blockstate("torch").expect("load torch");
        for (key, variant) in &torch_state.variants {
            for vm in variant.as_slice() {
                let quads = resolver
                    .bake_variant(vm)
                    .unwrap_or_else(|e| panic!("bake torch[{key}] failed: {e}"));
                assert_eq!(quads.len(), 6, "torch[{key}] should have 6 quads");
                assert_valid_baked_quads(&quads, &format!("torch[{key}]"));
                assert!(quads.iter().all(|q| !q.shade));
                assert!(quads.iter().all(|q| q.texture_name == "torch_on"));
                assert!(quads.iter().all(|q| q.cull_face.is_none()));
            }
        }

        // Verify wall torch facing=east has its top face normal tilted toward +X by 22.5 deg.
        let wall_east = torch_state.variants["facing=east"].first().unwrap();
        let wall_east_quads = resolver.bake_variant(wall_east).unwrap();
        let expected_sin = 22.5f32.to_radians().sin();
        let expected_cos = 22.5f32.to_radians().cos();
        assert!(
            wall_east_quads.iter().any(|q| {
                (q.normal[0] - expected_sin).abs() < 1e-4
                    && (q.normal[1] - expected_cos).abs() < 1e-4
                    && q.normal[2].abs() < 1e-4
            }),
            "wall torch facing=east should have top normal tilted +22.5 deg toward +X"
        );

        // 4. Verify rescale=true on tall_grass (cross.json 45-deg rotated quads span 0.05..=0.95).
        let tall_grass_v = VariantModel {
            model: "tall_grass".to_owned(),
            x: 0,
            y: 0,
            uvlock: false,
            weight: 1,
        };
        let tg_quads = resolver.bake_variant(&tall_grass_v).expect("bake tall_grass");
        assert_eq!(tg_quads.len(), 4);
        assert_valid_baked_quads(&tg_quads, "tall_grass");
        for q in &tg_quads {
            for p in &q.positions {
                assert!((p[0] - 0.05).abs() < 1e-4 || (p[0] - 0.95).abs() < 1e-4);
                assert!((p[2] - 0.05).abs() < 1e-4 || (p[2] - 0.95).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn bakes_all_vanilla_189_blockstate_variants_cleanly() {
        let Some(jar_path) = vanilla_jar_path() else {
            eprintln!("skipping full vanilla 1.8.9 bake sweep: client.zip not found");
            return;
        };

        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let blockstate_names = assets.list_blockstates();
        let mut resolver = assets.model_resolver();
        let mut total_quads = 0usize;

        for bs_name in &blockstate_names {
            let state = resolver.load_blockstate(bs_name).unwrap();
            for (variant_key, variant) in &state.variants {
                for vm in variant.as_slice() {
                    let quads = resolver.bake_variant(vm).unwrap_or_else(|e| {
                        panic!("bake_variant failed for {bs_name}[{variant_key}] ({}): {e}", vm.model)
                    });
                    if !quads.is_empty() {
                        assert_valid_baked_quads(&quads, &format!("{bs_name}[{variant_key}]"));
                        total_quads += quads.len();
                    }
                }
            }
        }

        assert!(total_quads > 5_000, "expected thousands of baked vanilla quads, got {total_quads}");
    }

    #[test]
    fn baked_quad_propagates_model_ambient_occlusion_flag() {
        let mut resolver = ModelResolver::in_memory();
        resolver.insert_raw_model(
            "cube_ao_default",
            serde_json::from_str(
                r##"{
                    "textures": { "all": "blocks/stone" },
                    "elements": [{
                        "from": [0, 0, 0],
                        "to": [16, 16, 16],
                        "faces": { "up": { "texture": "#all" } }
                    }]
                }"##,
            )
            .unwrap(),
        );
        resolver.insert_raw_model(
            "cross_no_ao",
            serde_json::from_str(
                r##"{
                    "ambientocclusion": false,
                    "textures": { "cross": "blocks/tallgrass" },
                    "elements": [{
                        "from": [0.8, 0, 8],
                        "to": [15.2, 16, 8],
                        "shade": false,
                        "faces": { "north": { "texture": "#cross" } }
                    }]
                }"##,
            )
            .unwrap(),
        );

        let default_quads = resolver
            .bake_variant(&VariantModel {
                model: "cube_ao_default".to_owned(),
                x: 0,
                y: 0,
                uvlock: false,
                weight: 1,
            })
            .unwrap();
        assert_eq!(default_quads.len(), 1);
        assert!(default_quads[0].ambient_occlusion);

        let no_ao_quads = resolver
            .bake_variant(&VariantModel {
                model: "cross_no_ao".to_owned(),
                x: 0,
                y: 0,
                uvlock: false,
                weight: 1,
            })
            .unwrap();
        assert_eq!(no_ao_quads.len(), 1);
        assert!(!no_ao_quads[0].ambient_occlusion);

        // Also check real vanilla client.zip models if present on disk.
        if let Some(jar_path) = vanilla_jar_path() {
            let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
            let mut real_resolver = assets.model_resolver();
            let stone_quads = real_resolver
                .bake_variant(&VariantModel {
                    model: "stone".to_owned(),
                    x: 0,
                    y: 0,
                    uvlock: false,
                    weight: 1,
                })
                .expect("bake stone");
            assert!(stone_quads.iter().all(|q| q.ambient_occlusion));

            let grass_quads = real_resolver
                .bake_variant(&VariantModel {
                    model: "tall_grass".to_owned(),
                    x: 0,
                    y: 0,
                    uvlock: false,
                    weight: 1,
                })
                .expect("bake tall_grass");
            assert!(!grass_quads.is_empty());
            assert!(grass_quads.iter().all(|q| !q.ambient_occlusion));
        }
    }

    #[test]
    fn default_face_uvs_match_vanilla_189_block_part_get_face_uvs() {
        let from = [2.0, 3.0, 4.0];
        let to = [10.0, 13.0, 12.0];
        // DOWN & UP: [from.x, from.z, to.x, to.z]
        assert_eq!(default_face_uv_16(0, from, to), [2.0, 4.0, 10.0, 12.0]);
        assert_eq!(default_face_uv_16(1, from, to), [2.0, 4.0, 10.0, 12.0]);
        // NORTH & SOUTH: [from.x, 16 - to.y, to.x, 16 - from.y]
        assert_eq!(default_face_uv_16(2, from, to), [2.0, 3.0, 10.0, 13.0]);
        assert_eq!(default_face_uv_16(3, from, to), [2.0, 3.0, 10.0, 13.0]);
        // WEST & EAST: [from.z, 16 - to.y, to.z, 16 - from.y]
        assert_eq!(default_face_uv_16(4, from, to), [4.0, 3.0, 12.0, 13.0]);
        assert_eq!(default_face_uv_16(5, from, to), [4.0, 3.0, 12.0, 13.0]);
    }

    #[test]
    fn resolves_vanilla_189_item_models_and_display_transforms() {
        let Some(jar_path) = vanilla_jar_path() else {
            return;
        };
        let mut assets = VanillaAssets::open(jar_path).expect("open client.zip");
        let mut resolver = assets.model_resolver();

        // End Portal Frame: height = 13/16 (`0.8125`), side UV starts at v=3
        let epf = resolver
            .resolve_item_model("end_portal_frame")
            .expect("resolve end_portal_frame");
        assert!(epf.is_gui_3d);
        assert!(!epf.is_built_in_renderer);
        assert_eq!(epf.model.elements.len(), 1);
        assert_eq!(epf.model.elements[0].from, [0.0, 0.0, 0.0]);
        assert_eq!(epf.model.elements[0].to, [16.0, 13.0, 16.0]);
        assert_eq!(
            epf.model.elements[0].faces["north"].uv,
            Some([0.0, 3.0, 16.0, 16.0])
        );

        // Oak Stairs: gui display rotation [0, 180, 0]
        let stairs = resolver
            .resolve_item_model("oak_stairs")
            .expect("resolve oak_stairs");
        assert!(stairs.is_gui_3d);
        assert_eq!(stairs.display.gui.rotation, [0.0, 180.0, 0.0]);
        assert_eq!(stairs.model.elements.len(), 2);

        // Oak Fence: gui display rotation [0, 90, 0]
        let fence = resolver
            .resolve_item_model("oak_fence")
            .expect("resolve oak_fence");
        assert!(fence.is_gui_3d);
        assert_eq!(fence.display.gui.rotation, [0.0, 90.0, 0.0]);
        assert_eq!(fence.model.elements.len(), 4);

        // Chest: builtin/entity
        let chest = resolver.resolve_item_model("chest").expect("resolve chest");
        assert!(chest.is_gui_3d);
        assert!(chest.is_built_in_renderer);

        // Diamond sword: builtin/generated -> is_gui_3d == false
        let sword = resolver
            .resolve_item_model("diamond_sword")
            .expect("resolve diamond_sword");
        assert!(!sword.is_gui_3d);
        assert!(!sword.is_built_in_renderer);
    }

    #[test]
    fn item_model_generator_extrudes_opaque_pixel_spans() {
        // 4x4 sprite with a centered 2x2 opaque square at (1..=2, 1..=2)
        let mut rgba = vec![0u8; 4 * 4 * 4];
        for y in 1..=2 {
            for x in 1..=2 {
                let idx = (y * 4 + x) * 4;
                rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let elems = generate_item_layer_elements(&rgba, 4, 4, 0, "diamond_sword");
        // 1 front/back element + 4 perimeter edge spans (top, bottom, left, right)
        assert_eq!(elems.len(), 5);
        assert_eq!(elems[0].from, [0.0, 0.0, 7.5]);
        assert_eq!(elems[0].to, [16.0, 16.0, 8.5]);
        assert_eq!(elems[0].faces["south"].tintindex, Some(0));
    }

    #[test]
    fn model_resolver_from_stack_overrides_vanilla_blockstate_and_block_model() {
        use std::io::Write as _;
        use crate::resource_packs::ResourcePackSource;

        let make_zip = |files: &[(&str, &[u8])]| -> Vec<u8> {
            let mut cursor = std::io::Cursor::new(Vec::new());
            {
                let mut zip = zip::ZipWriter::new(&mut cursor);
                let opts = zip::write::SimpleFileOptions::default();
                for &(name, data) in files {
                    zip.start_file(name, opts).unwrap();
                    zip.write_all(data).unwrap();
                }
                zip.finish().unwrap();
            }
            cursor.into_inner()
        };

        let base_bytes = make_zip(&[
            (
                "assets/minecraft/blockstates/torch.json",
                br#"{"variants":{"facing=up":{"model":"normal_torch"}}}"#,
            ),
            (
                "assets/minecraft/models/block/normal_torch.json",
                br#"{"parent":"block/torch","textures":{"torch":"blocks/torch_on"}}"#,
            ),
            (
                "assets/minecraft/models/block/torch.json",
                br##"{"elements":[{"from":[7,0,7],"to":[9,10,9],"faces":{"up":{"texture":"#torch"}}}]}"##,
            ),
        ]);
        let overlay_bytes = make_zip(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"Custom 3D Torch Pack"}}"#,
            ),
            (
                "assets/minecraft/models/block/normal_torch.json",
                br#"{"parent":"block/torch","textures":{"torch":"blocks/gold_block"}}"#,
            ),
        ]);

        let base = ResourcePackSource::from_zip_bytes("base.jar", base_bytes).unwrap();
        let overlay = ResourcePackSource::from_zip_bytes("overlay.zip", overlay_bytes).unwrap();
        let stack = ResourcePackStack::with_overlays(base, vec![overlay]);

        let mut resolver = ModelResolver::from_stack(&stack);
        let variants = resolver
            .resolve_blockstate_variant("torch", "facing=up")
            .expect("resolve torch from stack");
        assert_eq!(variants.len(), 1);
        assert_eq!(variants[0].model.texture("torch"), Some("gold_block"));
        assert_eq!(variants[0].model.elements[0].faces["up"].texture, "gold_block");
    }

    #[test]
    fn load_blockstate_merges_variants_across_pack_stack_lowest_to_highest() {
        use std::io::Write as _;
        use crate::resource_packs::ResourcePackSource;

        let make_zip = |files: &[(&str, &[u8])]| -> Vec<u8> {
            let mut cursor = std::io::Cursor::new(Vec::new());
            {
                let mut zip = zip::ZipWriter::new(&mut cursor);
                let opts = zip::write::SimpleFileOptions::default();
                for &(name, data) in files {
                    zip.start_file(name, opts).unwrap();
                    zip.write_all(data).unwrap();
                }
                zip.finish().unwrap();
            }
            cursor.into_inner()
        };

        let base_bytes = make_zip(&[(
            "assets/minecraft/blockstates/rail.json",
            br#"{
                "variants": {
                    "shape=north_south": { "model": "normal_rail_flat" },
                    "shape=east_west": { "model": "normal_rail_flat", "y": 90 },
                    "shape=ascending_east": { "model": "normal_rail_raised_ne", "y": 90 }
                }
            }"#,
        )]);
        // Low overlay overrides east_west and adds a new variant key, leaving north_south & ascending_east untouched.
        let low_bytes = make_zip(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"Low Rail Pack"}}"#,
            ),
            (
                "assets/minecraft/blockstates/rail.json",
                br#"{
                    "variants": {
                        "shape=east_west": { "model": "low_rail_ew", "y": 90 },
                        "shape=ascending_east": { "model": "low_rail_asc", "y": 90 },
                        "shape=custom_extra": { "model": "low_rail_extra" }
                    }
                }"#,
            ),
        ]);
        // High overlay overrides ONLY ascending_east; must preserve base's north_south and low's east_west + custom_extra!
        let high_bytes = make_zip(&[
            (
                "pack.mcmeta",
                br#"{"pack":{"pack_format":1,"description":"High Rail Pack"}}"#,
            ),
            (
                "assets/minecraft/blockstates/rail.json",
                br#"{
                    "variants": {
                        "shape=ascending_east": { "model": "high_rail_asc", "y": 270 }
                    }
                }"#,
            ),
        ]);

        let base = ResourcePackSource::from_zip_bytes("base.jar", base_bytes).unwrap();
        let low = ResourcePackSource::from_zip_bytes("low.zip", low_bytes).unwrap();
        let high = ResourcePackSource::from_zip_bytes("high.zip", high_bytes).unwrap();
        let stack = ResourcePackStack::with_overlays(base, vec![high, low]);

        let mut resolver = ModelResolver::from_stack(&stack);
        let state = resolver.load_blockstate("rail").expect("merge rail blockstate");
        assert_eq!(state.variants.len(), 4);
        assert_eq!(
            state.variants["shape=north_south"].first().unwrap().model,
            "normal_rail_flat"
        );
        assert_eq!(
            state.variants["shape=east_west"].first().unwrap().model,
            "low_rail_ew"
        );
        assert_eq!(
            state.variants["shape=ascending_east"].first().unwrap().model,
            "high_rail_asc"
        );
        assert_eq!(state.variants["shape=ascending_east"].first().unwrap().y, 270);
        assert_eq!(
            state.variants["shape=custom_extra"].first().unwrap().model,
            "low_rail_extra"
        );
    }

    #[test]
    fn ambient_occlusion_parent_inheritance_prefers_root_ancestor_like_vanilla() {
        let mut resolver = ModelResolver::in_memory();
        resolver.insert_raw_model(
            "root_no_ao",
            serde_json::from_str(
                r##"{
                    "ambientocclusion": false,
                    "elements": [{
                        "from": [0, 0, 0],
                        "to": [16, 16, 16],
                        "faces": { "up": { "texture": "#all" } }
                    }]
                }"##,
            )
            .unwrap(),
        );
        resolver.insert_raw_model(
            "child_tries_ao_true",
            serde_json::from_str(
                r##"{
                    "parent": "block/root_no_ao",
                    "ambientocclusion": true,
                    "textures": { "all": "blocks/stone" }
                }"##,
            )
            .unwrap(),
        );

        let resolved = resolver
            .resolve_block_model("child_tries_ao_true")
            .expect("resolve child_tries_ao_true");
        assert!(
            !resolved.ambient_occlusion,
            "root ancestor explicit ambientocclusion=false must take precedence (ModelBlock.java:79-81)"
        );
    }
}
