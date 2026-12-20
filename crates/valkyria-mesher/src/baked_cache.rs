//! O(1) cache of baked Minecraft 1.8.9 JSON blockstate variants ([`BakedQuad`] slices).
//!
//! Each unique `(blockstate_name, variant_key)` pair is resolved and baked at most once via
//! [`ModelResolver`] and reused across every chunk mesh with zero heap allocation on cache hits.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use valkyria_assets::models::bake_model;
use valkyria_assets::resource_packs::ResourcePackStack;
use valkyria_assets::{BakedQuad, ModelResolver};

use crate::state_mapper::{
    AGE_0_7, ALL_DOOR_BLOCKSTATES, ALL_DOOR_VARIANTS, ALL_FENCE_BLOCKSTATES,
    ALL_FENCE_GATE_BLOCKSTATES, ALL_SLAB_BLOCKSTATES, ALL_STAIR_BLOCKSTATES, ALL_TORCH_BLOCKSTATES,
    ANVIL_VARIANTS, BED_VARIANTS, BREWING_STAND_VARIANTS, BUTTON_VARIANTS, BlockNeighbors,
    CAKE_BITES, CARPET_BLOCKSTATES, CAULDRON_VARIANTS, COCOA_VARIANTS, COMPARATOR_VARIANTS,
    DOUBLE_PLANT_BLOCKSTATES, END_PORTAL_FRAME_VARIANTS, FENCE_GATE_VARIANTS, FIRE_VARIANTS,
    FLOWER_BLOCKSTATES, FLOWER_POT_VARIANTS, HOPPER_VARIANTS, LADDER_VARIANTS, LEVER_VARIANTS,
    MOISTURE_0_7, NETHER_WART_AGES, NSEW_VARIANTS, PISTON_HEAD_VARIANTS, PISTON_VARIANTS,
    PORTAL_VARIANTS, POWER_0_15, POWERED_RAIL_VARIANTS, RAIL_VARIANTS, REDSTONE_WIRE_VARIANTS,
    REPEATER_VARIANTS, SAPLING_BLOCKSTATES, SLAB_VARIANTS, SNOW_LAYERS,
    STAINED_GLASS_PANE_BLOCKSTATES, STAIR_VARIANTS, STEM_VARIANTS, TORCH_VARIANTS,
    TRAPDOOR_VARIANTS, TRIPWIRE_HOOK_VARIANTS, TRIPWIRE_VARIANTS, VINE_VARIANTS, WALL_VARIANTS,
    block_state_to_vanilla_key, block_state_to_vanilla_key_full_at,
    block_state_to_vanilla_key_with_neighbors,
};

/// Borrowable trait object key enabling zero-allocation `(&str, &str)` lookups into
/// [`HashMap<CacheKey, ...>`].
trait KeyPair {
    fn parts(&self) -> (&str, &str);
}

impl PartialEq for dyn KeyPair + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl Eq for dyn KeyPair + '_ {}

impl Hash for dyn KeyPair + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts().hash(state);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheKey {
    blockstate: String,
    variant: String,
}

impl Hash for CacheKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.blockstate.as_str(), self.variant.as_str()).hash(state);
    }
}

impl KeyPair for CacheKey {
    fn parts(&self) -> (&str, &str) {
        (self.blockstate.as_str(), self.variant.as_str())
    }
}

impl<'a> Borrow<dyn KeyPair + 'a> for CacheKey {
    fn borrow(&self) -> &(dyn KeyPair + 'a) {
        self
    }
}

struct BorrowedKey<'a>(&'a str, &'a str);

impl KeyPair for BorrowedKey<'_> {
    fn parts(&self) -> (&str, &str) {
        (self.0, self.1)
    }
}

/// Exact vanilla 1.8.9 `MathHelper.getCoordinateRandom(x, y, z)` / `getPositionRandom`.
#[inline]
pub const fn get_position_random(wx: i32, wy: i32, wz: i32) -> i64 {
    let x = wx.wrapping_mul(3_129_871) as i64;
    let z = (wz as i64).wrapping_mul(116_129_781);
    let v = x ^ z ^ (wy as i64);
    v.wrapping_mul(v)
        .wrapping_mul(42_317_861)
        .wrapping_add(v.wrapping_mul(11))
}

/// One or more weighted candidate baked models for a single `(blockstate_name, variant_key)`.
#[derive(Debug, Clone)]
struct BakedVariantEntry {
    variants: Vec<(u32, Vec<BakedQuad>)>,
    total_weight: u32,
}

impl BakedVariantEntry {
    #[inline]
    fn primary(&self) -> &[BakedQuad] {
        &self.variants[0].1
    }

    #[inline]
    fn select_for_pos(&self, wx: i32, wy: i32, wz: i32) -> &[BakedQuad] {
        if self.variants.len() <= 1 || self.total_weight == 0 {
            return self.primary();
        }
        // Exact vanilla 1.8.9 `WeightedBakedModel.getAlternativeModel(long posRand)`:
        // `WeightedRandom.getRandomItem(models, Math.abs((int)posRand >> 16) % totalWeight)`.
        let pos_rand = get_position_random(wx, wy, wz);
        let mut pick = ((pos_rand as i32) >> 16).unsigned_abs() % self.total_weight;
        for (weight, quads) in &self.variants {
            if pick < *weight {
                return quads.as_slice();
            }
            pick -= *weight;
        }
        self.primary()
    }
}

/// Cache of baked Minecraft 1.8.9 blockstate variants mapped by `(blockstate_name, variant_key)`.
///
/// Resolved variants are baked once via [`ModelResolver`] + [`bake_model`] and cached for O(1)
/// reuse across all chunk meshes. Supports vanilla weighted random variant selection via
/// [`Self::get_model_for_pos`].
#[derive(Debug, Default)]
pub struct BakedBlockCache {
    entries: HashMap<CacheKey, Option<BakedVariantEntry>>,
    valid_count: usize,
}

impl BakedBlockCache {
    /// Create an empty baked block model cache.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            valid_count: 0,
        }
    }

    /// Number of successfully baked (non-empty) blockstate variants stored in this cache.
    #[inline]
    pub fn len(&self) -> usize {
        self.valid_count
    }

    /// Returns `true` if no baked blockstate variants are cached yet.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.valid_count == 0
    }

    /// Total number of [`BakedQuad`]s across all cached variants.
    pub fn baked_quad_count(&self) -> usize {
        self.entries
            .values()
            .filter_map(|v| v.as_ref())
            .flat_map(|e| e.variants.iter())
            .map(|(_, q)| q.len())
            .sum()
    }

    /// O(1) read-only lookup for an already-cached `(blockstate_name, variant_key)` returning
    /// the primary candidate model without allocating or requiring a [`ModelResolver`].
    #[inline]
    pub fn get(&self, blockstate_name: &str, variant_key: &str) -> Option<&[BakedQuad]> {
        let lookup = BorrowedKey(blockstate_name, variant_key);
        self.entries
            .get(&lookup as &dyn KeyPair)
            .and_then(|opt| opt.as_ref())
            .map(BakedVariantEntry::primary)
    }

    /// Alias for [`Self::get`] kept for callers expecting `get_model`.
    #[inline]
    pub fn get_model(&self, blockstate_name: &str, variant_key: &str) -> Option<&[BakedQuad]> {
        self.get(blockstate_name, variant_key)
    }

    /// O(1) read-only lookup selecting a weighted random variant for world position `(wx, wy, wz)`
    /// using exact vanilla 1.8.9 `MathHelper.getPositionRandom(wx, wy, wz)` + `WeightedBakedModel`.
    #[inline]
    pub fn get_model_for_pos(
        &self,
        blockstate_name: &str,
        variant_key: &str,
        wx: i32,
        wy: i32,
        wz: i32,
    ) -> Option<&[BakedQuad]> {
        let lookup = BorrowedKey(blockstate_name, variant_key);
        self.entries
            .get(&lookup as &dyn KeyPair)
            .and_then(|opt| opt.as_ref())
            .map(|entry| entry.select_for_pos(wx, wy, wz))
    }

    /// Number of weighted candidate models cached for `(blockstate_name, variant_key)`.
    #[inline]
    pub fn variant_candidate_count(&self, blockstate_name: &str, variant_key: &str) -> usize {
        let lookup = BorrowedKey(blockstate_name, variant_key);
        self.entries
            .get(&lookup as &dyn KeyPair)
            .and_then(|opt| opt.as_ref())
            .map_or(0, |e| e.variants.len())
    }

    /// O(1) read-only lookup for a Minecraft 1.8.9 16-bit block state and 4-bit cardinal
    /// neighbor mask (`N=1, S=2, W=4, E=8`).
    #[inline]
    pub fn get_for_state(&self, state: u16, neighbors_solid: u8) -> Option<&[BakedQuad]> {
        let (bs_name, variant_key) = block_state_to_vanilla_key(state, neighbors_solid)?;
        self.get(bs_name, variant_key)
    }

    /// O(1) read-only neighbor-aware lookup including vertical neighbors `(below_state, above_state)`
    /// for two-block doors, double plants, and ceiling vines.
    #[inline]
    pub fn get_for_state_with_neighbors(
        &self,
        state: u16,
        neighbors_solid: u8,
        below_state: u16,
        above_state: u16,
    ) -> Option<&[BakedQuad]> {
        let (bs_name, variant_key) = block_state_to_vanilla_key_with_neighbors(
            state,
            neighbors_solid,
            below_state,
            above_state,
        )?;
        self.get(bs_name, variant_key)
    }

    /// O(1) read-only lookup using full 3D neighbor context and position-seeded weighted variant selection.
    #[inline]
    pub fn get_for_state_full_at(
        &self,
        state: u16,
        nb: &BlockNeighbors,
        wx: i32,
        wy: i32,
        wz: i32,
    ) -> Option<&[BakedQuad]> {
        self.get_for_state_full_at_with_alternatives(state, nb, wx, wy, wz, true)
    }

    /// O(1) read-only lookup using full 3D neighbor context, honoring `block_alternatives`
    /// (`false` always returns the primary variant, matching vanilla `useBlockAlternatives`).
    #[inline]
    pub fn get_for_state_full_at_with_alternatives(
        &self,
        state: u16,
        nb: &BlockNeighbors,
        wx: i32,
        wy: i32,
        wz: i32,
        block_alternatives: bool,
    ) -> Option<&[BakedQuad]> {
        let (bs_name, variant_key) = block_state_to_vanilla_key_full_at(state, nb, wx, wy, wz)?;
        if block_alternatives {
            self.get_model_for_pos(bs_name, variant_key, wx, wy, wz)
        } else {
            self.get(bs_name, variant_key)
        }
    }

    /// Return cached [`BakedQuad`]s for `(blockstate_name, variant_key)`, baking and caching
    /// all weighted candidates on first request using `resolver`.
    ///
    /// Subsequent lookups for the same `(blockstate_name, variant_key)` are O(1) with zero
    /// heap allocation. Both hits and misses are cached so missing/invalid variants are not
    /// re-parsed repeatedly.
    pub fn get_or_bake(
        &mut self,
        resolver: &mut ModelResolver<'_>,
        blockstate_name: &str,
        variant_key: &str,
    ) -> Option<&[BakedQuad]> {
        let lookup = BorrowedKey(blockstate_name, variant_key);
        if self.entries.contains_key(&lookup as &dyn KeyPair) {
            return self
                .entries
                .get(&lookup as &dyn KeyPair)
                .and_then(|opt| opt.as_ref())
                .map(BakedVariantEntry::primary);
        }

        let baked = bake_or_synthesize(resolver, blockstate_name, variant_key);
        if baked.is_some() {
            self.valid_count += 1;
        }

        let key = CacheKey {
            blockstate: blockstate_name.to_owned(),
            variant: variant_key.to_owned(),
        };
        self.entries.insert(key, baked);

        let lookup = BorrowedKey(blockstate_name, variant_key);
        self.entries
            .get(&lookup as &dyn KeyPair)
            .and_then(|opt| opt.as_ref())
            .map(BakedVariantEntry::primary)
    }

    /// Resolve, bake (if needed), and return [`BakedQuad`]s for a 1.8.9 block state and 4-bit
    /// cardinal neighbor mask (`N=1, S=2, W=4, E=8`).
    pub fn get_or_bake_state(
        &mut self,
        resolver: &mut ModelResolver<'_>,
        state: u16,
        neighbors_solid: u8,
    ) -> Option<&[BakedQuad]> {
        let (bs_name, variant_key) = block_state_to_vanilla_key(state, neighbors_solid)?;
        self.get_or_bake(resolver, bs_name, variant_key)
    }

    /// Pre-bake all common non-full-cube 1.8.9 block variants (stairs, slabs, torches, fences,
    /// fence gates, doors, trapdoors, ladders, beds, rails, flowers, tall grass, saplings,
    /// glass panes, iron bars, cobblestone walls, buttons, levers, pressure plates, utility
    /// blocks, and chests) in a few milliseconds.
    ///
    /// Returns the number of successfully baked variants loaded by this call.
    pub fn preload_common(&mut self, resolver: &mut ModelResolver<'_>) -> usize {
        let mut baked = 0usize;

        let mut load = |cache: &mut Self, bs: &str, var: &str| {
            if cache.get_or_bake(resolver, bs, var).is_some() {
                baked += 1;
            }
        };

        // 1. All 13 stairs (all 40 straight + inner/outer corner variants each = 520).
        for &bs in &ALL_STAIR_BLOCKSTATES {
            for &var in &STAIR_VARIANTS {
                load(self, bs, var);
            }
        }

        // 2. All 15 slabs (bottom & top = 30).
        for &bs in &ALL_SLAB_BLOCKSTATES {
            for &var in &SLAB_VARIANTS {
                load(self, bs, var);
            }
        }

        // 3. All 3 torches (5 facings each = 15).
        for &bs in &ALL_TORCH_BLOCKSTATES {
            for &var in &TORCH_VARIANTS {
                load(self, bs, var);
            }
        }

        // 4. All 7 fences (16 NSEW connection masks each = 112).
        for &bs in &ALL_FENCE_BLOCKSTATES {
            for &var in &NSEW_VARIANTS {
                load(self, bs, var);
            }
        }

        // 5. All 6 fence gates (8 facing x open variants each = 48).
        for &bs in &ALL_FENCE_GATE_BLOCKSTATES {
            for &var in &FENCE_GATE_VARIANTS {
                load(self, bs, var);
            }
        }

        // 6. All 7 doors (32 half x hinge x open x facing variants each = 224).
        for &bs in &ALL_DOOR_BLOCKSTATES {
            for &var in &ALL_DOOR_VARIANTS {
                load(self, bs, var);
            }
        }

        // 7. Wooden & iron trapdoors (16 variants each = 32).
        for bs in ["trapdoor", "iron_trapdoor"] {
            for &var in &TRAPDOOR_VARIANTS {
                load(self, bs, var);
            }
        }

        // 8. Ladder (4 facings).
        for &var in &LADDER_VARIANTS {
            load(self, "ladder", var);
        }

        // 9. Bed (8 facing x head/foot variants).
        for &var in &BED_VARIANTS {
            load(self, "bed", var);
        }

        // 10. Rails (10 regular + 3 x 12 powered/detector/activator = 46).
        for &var in &RAIL_VARIANTS {
            load(self, "rail", var);
        }
        for bs in ["golden_rail", "detector_rail", "activator_rail"] {
            for &var in &POWERED_RAIL_VARIANTS {
                load(self, bs, var);
            }
        }

        // 11. Flowers, tall grass, ferns, dead bush, double plants, saplings, mushrooms, reeds, web, lily pad.
        for &bs in &FLOWER_BLOCKSTATES {
            load(self, bs, "normal");
        }
        for bs in [
            "tall_grass",
            "fern",
            "dead_bush",
            "brown_mushroom",
            "red_mushroom",
            "web",
            "reeds",
            "waterlily",
        ] {
            load(self, bs, "normal");
        }
        for &bs in &DOUBLE_PLANT_BLOCKSTATES {
            load(self, bs, "half=lower");
            load(self, bs, "half=upper");
        }
        for &bs in &SAPLING_BLOCKSTATES {
            load(self, bs, "stage=0");
            load(self, bs, "stage=1");
        }

        // 12. Glass panes & iron bars (16 NSEW masks each = 32).
        for bs in ["glass_pane", "iron_bars"] {
            for &var in &NSEW_VARIANTS {
                load(self, bs, var);
            }
        }

        // 13. Cobblestone & mossy cobblestone walls (16 NSEW masks each = 32).
        for bs in ["cobblestone_wall", "mossy_cobblestone_wall"] {
            for &var in &WALL_VARIANTS {
                load(self, bs, var);
            }
        }

        // 14. Buttons, lever, pressure plates.
        for bs in ["stone_button", "wooden_button"] {
            for &var in &BUTTON_VARIANTS {
                load(self, bs, var);
            }
        }
        for &var in &LEVER_VARIANTS {
            load(self, "lever", var);
        }
        for bs in ["stone_pressure_plate", "wooden_pressure_plate"] {
            load(self, bs, "powered=false");
            load(self, bs, "powered=true");
        }
        for bs in [
            "light_weighted_pressure_plate",
            "heavy_weighted_pressure_plate",
        ] {
            for &var in &POWER_0_15 {
                load(self, bs, var);
            }
        }

        // 15. Enchanting table, brewing stand, anvil, cauldron, cactus, snow layer, cake,
        //     hopper, end portal frame, farmland, dragon egg.
        load(self, "enchanting_table", "normal");
        load(self, "cactus", "normal");
        load(self, "dragon_egg", "normal");
        for &var in &BREWING_STAND_VARIANTS {
            load(self, "brewing_stand", var);
        }
        for &var in &ANVIL_VARIANTS {
            load(self, "anvil", var);
        }
        for &var in &CAULDRON_VARIANTS {
            load(self, "cauldron", var);
        }
        for &var in &SNOW_LAYERS {
            load(self, "snow_layer", var);
        }
        for &var in &CAKE_BITES {
            load(self, "cake", var);
        }
        for &var in &HOPPER_VARIANTS {
            load(self, "hopper", var);
        }
        for &var in &END_PORTAL_FRAME_VARIANTS {
            load(self, "end_portal_frame", var);
        }
        for &var in &MOISTURE_0_7 {
            load(self, "farmland", var);
        }

        // 16. Chests (54, 130, 146) are built-in TileEntitySpecialRenderer blocks in vanilla 1.8.9
        //     (`BlockModelShapes.java:150-152`) and have no chunk-baked JSON block models.

        // 17. Stained glass panes (16 colors x 16 NSEW masks = 256).
        for &bs in &STAINED_GLASS_PANE_BLOCKSTATES {
            for &var in &NSEW_VARIANTS {
                load(self, bs, var);
            }
        }

        // 18. Carpets (16 colors).
        for &bs in &CARPET_BLOCKSTATES {
            load(self, bs, "normal");
        }

        // 19. Crops (wheat, carrots, potatoes x 8 stages; nether wart x 4 stages).
        for bs in ["wheat", "carrots", "potatoes"] {
            for &var in &AGE_0_7 {
                load(self, bs, var);
            }
        }
        for &var in &NETHER_WART_AGES {
            load(self, "nether_wart", var);
        }

        // 20. Flower pot (all 22 vanilla content variants).
        for &var in &FLOWER_POT_VARIANTS {
            load(self, "flower_pot", var);
        }

        // 21. Daylight detectors (normal & inverted x power 0..=15 = 32).
        for bs in ["daylight_detector", "daylight_detector_inverted"] {
            for &var in &POWER_0_15 {
                load(self, bs, var);
            }
        }

        // 22. Pistons, sticky pistons, piston heads, vines, cocoa, redstone wire, repeaters,
        //     comparators, nether portal, tripwire hooks/strings, beacon, and slime.
        for bs in ["piston", "sticky_piston"] {
            for &var in &PISTON_VARIANTS {
                load(self, bs, var);
            }
        }
        for &var in &PISTON_HEAD_VARIANTS {
            load(self, "piston_head", var);
        }
        for &var in &VINE_VARIANTS {
            load(self, "vine", var);
        }
        for &var in &COCOA_VARIANTS {
            load(self, "cocoa", var);
        }
        for &var in &REDSTONE_WIRE_VARIANTS {
            load(self, "redstone_wire", var);
        }
        for bs in ["unpowered_repeater", "powered_repeater"] {
            for &var in &REPEATER_VARIANTS {
                load(self, bs, var);
            }
        }
        for bs in ["unpowered_comparator", "powered_comparator"] {
            for &var in &COMPARATOR_VARIANTS {
                load(self, bs, var);
            }
        }
        for &var in &PORTAL_VARIANTS {
            load(self, "portal", var);
        }
        for &var in &TRIPWIRE_HOOK_VARIANTS {
            load(self, "tripwire_hook", var);
        }
        for &var in &TRIPWIRE_VARIANTS {
            load(self, "tripwire", var);
        }
        load(self, "beacon", "normal");
        load(self, "slime", "normal");

        // 23. Pumpkin & melon stems (12 variants each = 24) and fire (192 variants).
        for bs in ["pumpkin_stem", "melon_stem"] {
            for &var in &STEM_VARIANTS {
                load(self, bs, var);
            }
        }
        for &var in &FIRE_VARIANTS {
            load(self, "fire", var);
        }

        baked
    }

    /// Pre-bake all common non-full-cube 1.8.9 block variants directly from a priority-ordered
    /// [`ResourcePackStack`], honoring custom pack `assets/minecraft/blockstates/*.json` and
    /// `assets/minecraft/models/block/*.json` overrides seamlessly on startup and hot-reload.
    ///
    /// Returns the number of successfully baked variants loaded by this call.
    pub fn preload_common_from_stack(&mut self, stack: &ResourcePackStack) -> usize {
        let mut resolver = ModelResolver::from_stack(stack);
        self.preload_common(&mut resolver)
    }
}

/// Resolve a blockstate variant from the jar via [`ModelResolver`] and bake ALL weighted candidate
/// models. Built-in TileEntitySpecialRenderer blocks (`chest`, `trapped_chest`, `ender_chest`)
/// have no JSON blockstates in `1.8.9.jar` (`BlockModelShapes.java:150-152`) and return `None`.
fn bake_or_synthesize(
    resolver: &mut ModelResolver<'_>,
    blockstate_name: &str,
    variant_key: &str,
) -> Option<BakedVariantEntry> {
    let variants = resolver
        .resolve_blockstate_variant(blockstate_name, variant_key)
        .ok()?;
    let mut baked_list = Vec::with_capacity(variants.len());
    let mut total_weight = 0u32;
    for candidate in &variants {
        let quads = bake_model(&candidate.model, &candidate.variant);
        if !quads.is_empty() {
            let weight = candidate.variant.weight.max(1);
            total_weight = total_weight.saturating_add(weight);
            baked_list.push((weight, quads));
        }
    }
    if baked_list.is_empty() {
        None
    } else {
        // Exact vanilla 1.8.9 `WeightedBakedModel.Builder.build()` ordering:
        // sort by weight descending, then quad count ascending (`MyWeighedRandomItem.compareTo`).
        baked_list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.len().cmp(&b.1.len())));
        Some(BakedVariantEntry {
            variants: baked_list,
            total_weight,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Instant;

    use valkyria_assets::{MISSING_TEXTURE_NAME, VanillaAssets};

    use super::*;
    use crate::state_mapper::{NEIGHBOR_EAST, NEIGHBOR_NORTH, NEIGHBOR_SOUTH, NEIGHBOR_WEST};

    const CLIENT_ZIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip");

    fn assert_valid_quads(quads: &[BakedQuad], label: &str) {
        assert!(
            !quads.is_empty(),
            "{label}: expected non-empty BakedQuad slice"
        );
        for (i, q) in quads.iter().enumerate() {
            for pos in &q.positions {
                assert!(
                    pos.iter().all(|v| v.is_finite()),
                    "{label}[{i}]: non-finite position {pos:?}"
                );
            }
            for uv in &q.uvs {
                assert!(
                    uv.iter().all(|v| v.is_finite()),
                    "{label}[{i}]: non-finite UV {uv:?}"
                );
            }
            let nlen = (q.normal[0] * q.normal[0]
                + q.normal[1] * q.normal[1]
                + q.normal[2] * q.normal[2])
                .sqrt();
            assert!(
                (nlen - 1.0).abs() < 1e-3,
                "{label}[{i}]: non-unit normal {:?} (len={nlen})",
                q.normal
            );
            assert!(
                !q.texture_name.is_empty() && q.texture_name != MISSING_TEXTURE_NAME,
                "{label}[{i}]: unresolved texture name '{}'",
                q.texture_name
            );
            if let Some(cf) = q.cull_face {
                assert!(cf < 6, "{label}[{i}]: invalid cull_face {cf}");
            }
        }
    }

    #[test]
    fn preload_common_succeeds_with_hundreds_of_cached_variants() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        let path = Path::new(CLIENT_ZIP);
        assert!(
            path.exists(),
            "client.zip must exist at {CLIENT_ZIP} for vanilla 1.8.9 mesher tests"
        );

        let mut assets = VanillaAssets::open(path).expect("open client.zip");
        let mut resolver = assets.model_resolver();
        let mut cache = BakedBlockCache::new();
        assert!(cache.is_empty());

        let start = Instant::now();
        let loaded = cache.preload_common(&mut resolver);
        let elapsed = start.elapsed();

        assert!(
            loaded >= 500,
            "expected hundreds of preloaded variants, got {loaded}"
        );
        assert_eq!(cache.len(), loaded);
        assert!(cache.baked_quad_count() > 5_000);
        eprintln!(
            "preload_common baked {loaded} variants ({} total quads) in {:.2} ms",
            cache.baked_quad_count(),
            elapsed.as_secs_f64() * 1000.0
        );

        // Second call hits the O(1) cache cleanly without growing cache size.
        let loaded_again = cache.preload_common(&mut resolver);
        assert_eq!(loaded_again, loaded);
        assert_eq!(cache.len(), loaded);
    }

    #[test]
    fn bakes_oak_stairs_fence_torch_door_bed_ladder_and_chest() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        let mut assets = VanillaAssets::open(CLIENT_ZIP).expect("open client.zip");
        let mut resolver = assets.model_resolver();
        let mut cache = BakedBlockCache::new();

        // 1. oak_stairs (bottom east + top north)
        let (bs, var) = block_state_to_vanilla_key((53 << 4) | 0, 0).expect("oak_stairs bottom");
        assert_eq!(bs, "oak_stairs");
        assert_eq!(var, "facing=east,half=bottom,shape=straight");
        let stair_quads = cache
            .get_or_bake(&mut resolver, bs, var)
            .expect("oak_stairs quads");
        assert_valid_quads(stair_quads, "oak_stairs bottom east");
        assert!(
            stair_quads.len() >= 10,
            "stairs should have two cuboids (>= 10 quads), got {}",
            stair_quads.len()
        );
        assert!(stair_quads.iter().all(|q| q.texture_name == "planks_oak"));

        let stair_top = cache
            .get_or_bake_state(&mut resolver, (53 << 4) | 7, 0)
            .expect("oak_stairs top north");
        assert_valid_quads(stair_top, "oak_stairs top north");

        // 2. fence: isolated vs connected NSEW
        let isolated_len = {
            let quads = cache
                .get_or_bake_state(&mut resolver, 85 << 4, 0)
                .expect("fence isolated");
            assert_valid_quads(quads, "fence isolated");
            quads.len()
        };
        let nsew_mask = NEIGHBOR_NORTH | NEIGHBOR_SOUTH | NEIGHBOR_WEST | NEIGHBOR_EAST;
        let (fbs, fvar) = block_state_to_vanilla_key(85 << 4, nsew_mask).expect("fence NSEW");
        assert_eq!(fbs, "fence");
        assert_eq!(fvar, "east=true,north=true,south=true,west=true");
        let connected_quads = cache
            .get_or_bake(&mut resolver, fbs, fvar)
            .expect("fence NSEW quads");
        assert_valid_quads(connected_quads, "fence connected NSEW");
        assert!(
            connected_quads.len() > isolated_len,
            "connected NSEW fence ({}) should have more quads than isolated post ({isolated_len})",
            connected_quads.len()
        );
        assert!(
            connected_quads
                .iter()
                .all(|q| q.texture_name == "planks_oak")
        );

        // 3. torch: floor (meta 5) + all 4 wall facings (meta 1..=4)
        for meta in 1u16..=5 {
            let quads = cache
                .get_or_bake_state(&mut resolver, (50 << 4) | meta, 0)
                .expect("torch quads");
            assert_valid_quads(quads, &format!("torch meta={meta}"));
            assert!(quads.iter().all(|q| q.texture_name == "torch_on"));
        }

        // 4. wooden_door: lower closed, lower open, upper left, upper right
        for meta in [0u16, 4, 8, 9] {
            let quads = cache
                .get_or_bake_state(&mut resolver, (64 << 4) | meta, 0)
                .expect("wooden_door quads");
            assert_valid_quads(quads, &format!("wooden_door meta={meta}"));
        }

        // 5. bed: foot & head across all 4 facings
        for meta in [0u16, 1, 2, 3, 8, 9, 10, 11] {
            let quads = cache
                .get_or_bake_state(&mut resolver, (26 << 4) | meta, 0)
                .expect("bed quads");
            assert_valid_quads(quads, &format!("bed meta={meta}"));
        }

        // 6. ladder: all 4 facings (2=N, 3=S, 4=W, 5=E)
        for meta in 2u16..=5 {
            let quads = cache
                .get_or_bake_state(&mut resolver, (65 << 4) | meta, 0)
                .expect("ladder quads");
            assert_valid_quads(quads, &format!("ladder meta={meta}"));
            assert!(quads.iter().all(|q| q.texture_name == "ladder"));
        }

        // 7. chest / ender_chest / trapped_chest: built-in TESR blocks (`BlockModelShapes.java:150-152`)
        //    must return None so world chests render exclusively via `TileEntityChestRenderer`.
        assert!(cache.get_or_bake_state(&mut resolver, (54 << 4) | 2, 0).is_none());
        assert!(cache.get_or_bake_state(&mut resolver, (130 << 4) | 5, 0).is_none());
        assert!(cache.get_or_bake_state(&mut resolver, (146 << 4) | 3, 0).is_none());
    }

    #[test]
    fn every_mapped_block_state_across_all_198_ids_bakes_cleanly() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        let mut assets = VanillaAssets::open(CLIENT_ZIP).expect("open client.zip");
        let mut resolver = assets.model_resolver();
        let mut cache = BakedBlockCache::new();

        let neighbor_samples = [
            0u8,
            NEIGHBOR_NORTH,
            NEIGHBOR_NORTH | NEIGHBOR_SOUTH,
            NEIGHBOR_WEST | NEIGHBOR_EAST,
            NEIGHBOR_NORTH | NEIGHBOR_EAST,
            NEIGHBOR_NORTH | NEIGHBOR_SOUTH | NEIGHBOR_WEST | NEIGHBOR_EAST,
        ];

        let mut checked_mappings = 0usize;
        for id in 0u16..198 {
            for meta in 0u16..16 {
                let state = (id << 4) | meta;
                for &mask in &neighbor_samples {
                    if let Some((bs, var)) = block_state_to_vanilla_key(state, mask) {
                        checked_mappings += 1;
                        let quads = cache
                            .get_or_bake(&mut resolver, bs, var)
                            .unwrap_or_else(|| {
                                panic!(
                                    "failed to bake block id={id} meta={meta} mask={mask} -> ({bs}, {var})"
                                )
                            });
                        assert_valid_quads(quads, &format!("{bs}[{var}]"));
                    }
                }
            }
        }

        assert!(
            checked_mappings > 5_000,
            "expected comprehensive coverage, checked {checked_mappings} state mappings"
        );
        // Verify read-only O(1) lookup returns identical cached slices.
        assert!(cache.get("oak_stairs", "facing=east,half=bottom,shape=straight").is_some());
        assert!(cache.get_for_state((53 << 4) | 0, 0).is_some());
        assert!(cache.get("nonexistent_block", "normal").is_none());
    }

    #[test]
    fn weighted_random_variant_selection_and_new_variants_bake_cleanly() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        let mut assets = VanillaAssets::open(CLIENT_ZIP).expect("open client.zip");
        let mut resolver = assets.model_resolver();
        let mut cache = BakedBlockCache::new();

        // Stone (`normal`) has 4 rotated weighted variants in vanilla 1.8.9 (`stone.json`).
        assert!(cache.get_or_bake(&mut resolver, "stone", "normal").is_some());
        assert!(
            cache.variant_candidate_count("stone", "normal") >= 4,
            "expected >= 4 weighted variants for stone"
        );
        // Distinct world coordinates should select more than one distinct variant deterministically.
        let mut seen_ptrs = std::collections::HashSet::new();
        for x in 0..32 {
            let q1 = cache
                .get_model_for_pos("stone", "normal", x, 64, x * 3)
                .expect("stone variant");
            let q2 = cache
                .get_model_for_pos("stone", "normal", x, 64, x * 3)
                .expect("deterministic stone variant");
            assert_eq!(q1.as_ptr(), q2.as_ptr());
            seen_ptrs.insert(q1.as_ptr());
        }
        assert!(
            seen_ptrs.len() > 1,
            "weighted position random should select multiple stone variants"
        );

        // Corner stairs, stems, fire, climbing redstone wire, locked repeater, in_wall gate, suspended hook all bake cleanly.
        for (bs, var) in [
            ("oak_stairs", "facing=east,half=bottom,shape=inner_left"),
            ("oak_stairs", "facing=north,half=top,shape=outer_right"),
            ("pumpkin_stem", "age=7,facing=up"),
            ("pumpkin_stem", "facing=east"),
            ("melon_stem", "age=3,facing=up"),
            ("melon_stem", "facing=south"),
            ("fire", "alt=false,east=false,flip=false,north=false,south=false,upper=0,west=false"),
            ("fire", "alt=true,east=false,flip=true,north=true,south=false,upper=1,west=false"),
            ("redstone_wire", "east=none,north=up,south=side,west=none"),
            ("unpowered_repeater", "delay=2,facing=north,locked=true"),
            ("fence_gate", "facing=south,in_wall=true,open=false"),
            ("tripwire_hook", "attached=true,facing=east,powered=true,suspended=true"),
            ("cobblestone_wall", "east=false,north=true,south=true,up=true,west=false"),
        ] {
            let quads = cache
                .get_or_bake(&mut resolver, bs, var)
                .unwrap_or_else(|| panic!("failed to bake {bs}[{var}]"));
            assert_valid_quads(quads, &format!("{bs}[{var}]"));
        }
    }

    #[test]
    fn end_portal_frame_eye_false_vs_eye_true_bakes_exact_eye_cube() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        let mut assets = VanillaAssets::open(CLIENT_ZIP).expect("open client.zip");
        let mut resolver = assets.model_resolver();
        let mut cache = BakedBlockCache::new();
        cache.preload_common(&mut resolver);

        // meta 0..=3: eye=false -> 6 frame quads, no endframe_eye texture, max Y == 13/16 = 0.8125.
        for meta in 0u16..4 {
            let quads = cache
                .get_for_state((120 << 4) | meta, 0)
                .expect("preloaded end_portal_frame empty");
            assert_valid_quads(quads, &format!("end_portal_frame empty meta={meta}"));
            assert_eq!(quads.len(), 6, "empty frame must have 6 quads");
            assert!(
                quads.iter().all(|q| q.texture_name != "endframe_eye"),
                "empty frame must not contain eye cube"
            );
            let max_y = quads
                .iter()
                .flat_map(|q| q.positions.iter().map(|p| p[1]))
                .fold(f32::NEG_INFINITY, f32::max);
            assert!((max_y - 13.0 / 16.0).abs() < 1e-5, "empty max_y={max_y}");
        }

        // meta 4..=7: eye=true -> 12 quads (6 frame + 6 Eye of Ender cube at [4..12, 13..16, 4..12]).
        for meta in 4u16..8 {
            let quads = cache
                .get_for_state((120 << 4) | meta, 0)
                .expect("preloaded end_portal_frame filled");
            assert_valid_quads(quads, &format!("end_portal_frame filled meta={meta}"));
            assert_eq!(quads.len(), 12, "filled frame must have 12 quads (frame + eye)");
            let eye_quads: Vec<_> = quads
                .iter()
                .filter(|q| q.texture_name == "endframe_eye")
                .collect();
            assert_eq!(eye_quads.len(), 6, "eye cube must have 6 endframe_eye quads");
            let max_y = eye_quads
                .iter()
                .flat_map(|q| q.positions.iter().map(|p| p[1]))
                .fold(f32::NEG_INFINITY, f32::max);
            let min_y = eye_quads
                .iter()
                .flat_map(|q| q.positions.iter().map(|p| p[1]))
                .fold(f32::INFINITY, f32::min);
            assert!((min_y - 13.0 / 16.0).abs() < 1e-5, "eye min_y={min_y}");
            assert!((max_y - 1.0).abs() < 1e-5, "eye max_y={max_y}");
        }
    }

    #[test]
    fn preload_common_from_stack_applies_resource_pack_model_override() {
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip")).try_exists().unwrap() {
            eprintln!("Skipping game integration test: supply client.zip at the workspace root.");
            return;
        }
        use valkyria_assets::resource_packs::{ResourcePackSource, ResourcePackStack};

        let mut dir = std::env::temp_dir();
        dir.push(format!("valkyria_baked_cache_stack_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let model_dir = dir.join("assets").join("minecraft").join("models").join("block");
        std::fs::create_dir_all(&model_dir).unwrap();
        std::fs::write(
            dir.join("pack.mcmeta"),
            br#"{"pack":{"pack_format":1,"description":"Custom Torch Model"}}"#,
        )
        .unwrap();
        std::fs::write(
            model_dir.join("normal_torch.json"),
            br#"{"parent":"block/torch","textures":{"torch":"blocks/diamond_block"}}"#,
        )
        .unwrap();

        let base = ResourcePackSource::open(CLIENT_ZIP).expect("open client.zip");
        let overlay = ResourcePackSource::open_folder(&dir).expect("open folder overlay");
        let stack = ResourcePackStack::with_overlays(base, vec![overlay]);

        let mut cache = BakedBlockCache::new();
        let count = cache.preload_common_from_stack(&stack);
        assert!(count > 1000, "expected >1000 baked variants from stack, got {count}");

        let torch_quads = cache
            .get("torch", "facing=up")
            .expect("preloaded torch facing=up");
        assert!(!torch_quads.is_empty());
        assert!(
            torch_quads.iter().all(|q| q.texture_name == "diamond_block"),
            "custom pack block model override must take effect in BakedBlockCache"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
