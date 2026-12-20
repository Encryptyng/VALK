//! Minecraft 1.8.9 crafting recipes (`CraftingManager`, `ShapedRecipes`, `ShapelessRecipes`)
//! and furnace smelting recipes (`FurnaceRecipes`).
//!
//! All item/block IDs, metadata values, output counts, and wildcard semantics are verified
//! directly against vanilla 1.8.9:
//! - `net.minecraft.item.crafting.CraftingManager`
//! - `net.minecraft.item.crafting.ShapedRecipes`
//! - `net.minecraft.item.crafting.ShapelessRecipes`
//! - `net.minecraft.item.crafting.RecipesTools`
//! - `net.minecraft.item.crafting.RecipesWeapons`
//! - `net.minecraft.item.crafting.RecipesArmor`
//! - `net.minecraft.item.crafting.RecipesIngots`
//! - `net.minecraft.item.crafting.RecipesFood`
//! - `net.minecraft.item.crafting.RecipesCrafting`
//! - `net.minecraft.item.crafting.FurnaceRecipes`

use std::sync::OnceLock;

use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};

/// Vanilla 1.8.9 item ID for an empty bucket (`Items.bucket`), left behind when crafting with
/// water/lava/milk buckets.
pub const ITEM_ID_BUCKET: i16 = 325;
/// Vanilla 1.8.9 item ID for a water bucket (`Items.water_bucket`).
pub const ITEM_ID_WATER_BUCKET: i16 = 326;
/// Vanilla 1.8.9 item ID for a lava bucket (`Items.lava_bucket`).
pub const ITEM_ID_LAVA_BUCKET: i16 = 327;
/// Vanilla 1.8.9 item ID for a milk bucket (`Items.milk_bucket`).
pub const ITEM_ID_MILK_BUCKET: i16 = 335;

/// Lazily initialized global vanilla 1.8.9 crafting recipe registry (`CraftingManager.getInstance()`).
pub fn crafting_manager() -> &'static RecipeBook189 {
    static INSTANCE: OnceLock<RecipeBook189> = OnceLock::new();
    INSTANCE.get_or_init(RecipeBook189::new)
}

/// Return the vanilla 1.8.9 crafting container item ID (`Item.getContainerItem()`) left behind
/// in the crafting grid after consuming `item_id`, or `None` if the item has no container item.
///
/// Exact match to `net.minecraft.item.Item.registerItems()` lines 605–616:
/// - `water_bucket` (`326`) -> `bucket` (`325`)
/// - `lava_bucket` (`327`) -> `bucket` (`325`)
/// - `milk_bucket` (`335`) -> `bucket` (`325`)
#[inline]
pub const fn crafting_container_item_id(item_id: i16) -> Option<i16> {
    match item_id {
        ITEM_ID_WATER_BUCKET | ITEM_ID_LAVA_BUCKET | ITEM_ID_MILK_BUCKET => Some(ITEM_ID_BUCKET),
        _ => None,
    }
}

/// Return the remaining [`ItemStack`] (`count = 1, damage = 0`) left behind when crafting
/// consumes `item_id`, matching `ShapedRecipes.getRemainingItems` / `ShapelessRecipes.getRemainingItems`.
#[inline]
pub const fn crafting_container_item(item_id: i16) -> Option<ItemStack> {
    match crafting_container_item_id(item_id) {
        Some(container_id) => Some(ItemStack::new(container_id, 1, 0)),
        None => None,
    }
}

/// Vanilla 1.8.9 wildcard damage/metadata sentinel (`OreDictionary.WILDCARD_VALUE` / `32767`).
pub const WILDCARD_DAMAGE: i16 = 32767;

/// A single crafting or smelting ingredient matcher.
///
/// - `damage: None` matches any damage/metadata value (equivalent to vanilla `32767`).
/// - `damage: Some(d)` matches only stacks with `stack.damage == d` (or any damage if `d == 32767`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ingredient {
    /// Vanilla 1.8.9 numeric item or block ID.
    pub item_id: i16,
    /// Required damage/metadata value, or `None` for wildcard (`32767`).
    pub damage: Option<i16>,
}

impl Ingredient {
    /// Match `item_id` with exact damage/metadata `damage`.
    #[inline]
    pub const fn exact(item_id: i16, damage: i16) -> Self {
        Self {
            item_id,
            damage: Some(damage),
        }
    }

    /// Match `item_id` with exact damage `0` (standard vanilla `Item` ingredient).
    #[inline]
    pub const fn item(item_id: i16) -> Self {
        Self {
            item_id,
            damage: Some(0),
        }
    }

    /// Match `item_id` with any damage/metadata value (`damage = None`, vanilla `32767`).
    #[inline]
    pub const fn any(item_id: i16) -> Self {
        Self {
            item_id,
            damage: None,
        }
    }

    /// Construct from a raw vanilla `(item_id, damage)` pair, mapping `32767` to `None`.
    #[inline]
    pub const fn from_raw(item_id: i16, damage: i16) -> Self {
        Self {
            item_id,
            damage: if damage == WILDCARD_DAMAGE {
                None
            } else {
                Some(damage)
            },
        }
    }

    /// Return `true` if `stack` is non-empty and satisfies this ingredient's ID and damage constraint.
    #[inline]
    pub const fn matches(&self, stack: &ItemStack) -> bool {
        if stack.is_empty() || stack.item_id != self.item_id {
            return false;
        }
        match self.damage {
            None => true,
            Some(WILDCARD_DAMAGE) => true,
            Some(expected) => stack.damage == expected,
        }
    }
}

/// Normalize an optional grid slot, treating empty stacks (`item_id < 0 || count == 0`) as `None`.
#[inline]
fn slot_item(slot: &Option<ItemStack>) -> Option<&ItemStack> {
    slot.as_ref().filter(|s| !s.is_empty())
}

/// A vanilla 1.8.9 shaped crafting recipe (`net.minecraft.item.crafting.ShapedRecipes`).
///
/// Supports patterns of size `1..=3` × `1..=3` and matches both shifted and horizontally
/// mirrored placements inside any crafting grid (e.g. 2×2 player crafting or 3×3 workbench).
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedRecipe {
    /// Pattern width (`1..=3`).
    pub width: usize,
    /// Pattern height (`1..=3`).
    pub height: usize,
    /// Row-major pattern of length `width * height` (`None` = required empty slot).
    pub pattern: Vec<Option<Ingredient>>,
    /// Output stack produced when this recipe matches.
    pub output: ItemStack,
}

impl ShapedRecipe {
    /// Create a new [`ShapedRecipe`].
    ///
    /// # Panics
    /// Panics if `width` or `height` is outside `1..=3` or `pattern.len() != width * height`.
    pub fn new(
        width: usize,
        height: usize,
        pattern: Vec<Option<Ingredient>>,
        output: ItemStack,
    ) -> Self {
        assert!(
            (1..=3).contains(&width),
            "shaped recipe width must be in 1..=3, got {width}"
        );
        assert!(
            (1..=3).contains(&height),
            "shaped recipe height must be in 1..=3, got {height}"
        );
        assert_eq!(
            pattern.len(),
            width * height,
            "shaped recipe pattern length must equal width * height"
        );
        Self {
            width,
            height,
            pattern,
            output,
        }
    }

    /// Return `width * height`, matching `ShapedRecipes.getRecipeSize()`.
    #[inline]
    pub fn recipe_size(&self) -> usize {
        self.width * self.height
    }

    /// Return `true` if `grid` (`grid_width × grid_height`, row-major) matches this recipe
    /// at any valid shifted offset, either normal or horizontally mirrored.
    ///
    /// Matches `ShapedRecipes.matches()` / `ShapedRecipes.checkMatch()` verbatim.
    pub fn matches(
        &self,
        grid_width: usize,
        grid_height: usize,
        grid: &[Option<ItemStack>],
    ) -> bool {
        if grid_width == 0
            || grid_height == 0
            || grid.len() != grid_width.saturating_mul(grid_height)
            || self.width > grid_width
            || self.height > grid_height
        {
            return false;
        }

        for offset_x in 0..=(grid_width - self.width) {
            for offset_y in 0..=(grid_height - self.height) {
                if self.check_match(grid_width, grid_height, grid, offset_x, offset_y, true) {
                    return true;
                }
                if self.check_match(grid_width, grid_height, grid, offset_x, offset_y, false) {
                    return true;
                }
            }
        }
        false
    }

    /// Return a cloned output stack if `grid` matches this recipe.
    pub fn craft(
        &self,
        grid_width: usize,
        grid_height: usize,
        grid: &[Option<ItemStack>],
    ) -> Option<ItemStack> {
        if self.matches(grid_width, grid_height, grid) {
            Some(self.output.clone())
        } else {
            None
        }
    }

    fn check_match(
        &self,
        grid_width: usize,
        grid_height: usize,
        grid: &[Option<ItemStack>],
        offset_x: usize,
        offset_y: usize,
        mirrored: bool,
    ) -> bool {
        for y in 0..grid_height {
            for x in 0..grid_width {
                let expected = if x >= offset_x
                    && y >= offset_y
                    && (x - offset_x) < self.width
                    && (y - offset_y) < self.height
                {
                    let rx = x - offset_x;
                    let ry = y - offset_y;
                    let px = if mirrored { self.width - rx - 1 } else { rx };
                    self.pattern[ry * self.width + px]
                } else {
                    None
                };

                let actual = slot_item(&grid[y * grid_width + x]);
                match (expected, actual) {
                    (None, None) => {}
                    (Some(ing), Some(stack)) if ing.matches(stack) => {}
                    _ => return false,
                }
            }
        }
        true
    }
}

/// A vanilla 1.8.9 shapeless crafting recipe (`net.minecraft.item.crafting.ShapelessRecipes`).
///
/// Performs order-independent multiset matching across all non-empty cells in the crafting grid.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapelessRecipe {
    /// Required ingredients (order-independent multiset).
    pub ingredients: Vec<Ingredient>,
    /// Output stack produced when this recipe matches.
    pub output: ItemStack,
}

impl ShapelessRecipe {
    /// Create a new [`ShapelessRecipe`].
    pub fn new(ingredients: Vec<Ingredient>, output: ItemStack) -> Self {
        Self {
            ingredients,
            output,
        }
    }

    /// Return the number of ingredients, matching `ShapelessRecipes.getRecipeSize()`.
    #[inline]
    pub fn recipe_size(&self) -> usize {
        self.ingredients.len()
    }

    /// Return `true` if the non-empty items in `grid` form the exact multiset required by
    /// `self.ingredients`, regardless of slot order.
    pub fn matches(
        &self,
        grid_width: usize,
        grid_height: usize,
        grid: &[Option<ItemStack>],
    ) -> bool {
        if grid_width == 0
            || grid_height == 0
            || grid.len() != grid_width.saturating_mul(grid_height)
        {
            return false;
        }

        let required = self.ingredients.len();
        if required == 0 || required > grid.len() {
            return false;
        }

        let mut used = [false; 9];
        let mut used_heap;
        let used_slice: &mut [bool] = if required <= used.len() {
            &mut used[..required]
        } else {
            used_heap = vec![false; required];
            &mut used_heap
        };

        let mut matched_count = 0usize;
        for slot in grid {
            let Some(stack) = slot_item(slot) else {
                continue;
            };

            // Prefer exact-damage ingredients before wildcard ingredients to avoid greedy misses.
            let found = self
                .ingredients
                .iter()
                .enumerate()
                .find(|(idx, ing)| {
                    !used_slice[*idx]
                        && ing.damage.is_some_and(|d| d != WILDCARD_DAMAGE)
                        && ing.matches(stack)
                })
                .or_else(|| {
                    self.ingredients
                        .iter()
                        .enumerate()
                        .find(|(idx, ing)| !used_slice[*idx] && ing.matches(stack))
                });

            if let Some((idx, _)) = found {
                used_slice[idx] = true;
                matched_count += 1;
            } else {
                return false;
            }
        }

        matched_count == required
    }

    /// Return a cloned output stack if `grid` matches this recipe.
    pub fn craft(
        &self,
        grid_width: usize,
        grid_height: usize,
        grid: &[Option<ItemStack>],
    ) -> Option<ItemStack> {
        if self.matches(grid_width, grid_height, grid) {
            Some(self.output.clone())
        } else {
            None
        }
    }
}

/// A crafting recipe entry stored inside [`RecipeBook189`].
#[derive(Debug, Clone, PartialEq)]
pub enum Recipe {
    Shaped(ShapedRecipe),
    Shapeless(ShapelessRecipe),
}

impl Recipe {
    /// Return `true` if `grid` (`width × height`) matches this recipe.
    pub fn matches(&self, width: usize, height: usize, grid: &[Option<ItemStack>]) -> bool {
        match self {
            Self::Shaped(r) => r.matches(width, height, grid),
            Self::Shapeless(r) => r.matches(width, height, grid),
        }
    }

    /// Return a reference to the recipe's output stack.
    pub fn output(&self) -> &ItemStack {
        match self {
            Self::Shaped(r) => &r.output,
            Self::Shapeless(r) => &r.output,
        }
    }

    /// Return the recipe's size (`width * height` for shaped, ingredient count for shapeless).
    pub fn recipe_size(&self) -> usize {
        match self {
            Self::Shaped(r) => r.recipe_size(),
            Self::Shapeless(r) => r.recipe_size(),
        }
    }

    #[inline]
    fn is_shapeless(&self) -> bool {
        matches!(self, Self::Shapeless(_))
    }
}

/// Helper to construct a [`ShapedRecipe`] from ASCII pattern rows and a character legend,
/// mirroring `CraftingManager.addRecipe(ItemStack, Object...)`.
fn shaped_pattern(
    rows: &[&str],
    legend: &[(char, Ingredient)],
    output: ItemStack,
) -> ShapedRecipe {
    let height = rows.len();
    assert!((1..=3).contains(&height), "recipe height must be 1..=3");
    let width = rows[0].len();
    assert!((1..=3).contains(&width), "recipe width must be 1..=3");

    let mut pattern = Vec::with_capacity(width * height);
    for row in rows {
        assert_eq!(row.len(), width, "all pattern rows must have equal width");
        for ch in row.chars() {
            if ch == ' ' {
                pattern.push(None);
            } else {
                let ing = legend
                    .iter()
                    .find(|(k, _)| *k == ch)
                    .map(|(_, v)| *v)
                    .unwrap_or_else(|| panic!("missing legend entry for '{ch}'"));
                pattern.push(Some(ing));
            }
        }
    }

    ShapedRecipe::new(width, height, pattern, output)
}

/// Preloaded Minecraft 1.8.9 crafting recipe registry (`net.minecraft.item.crafting.CraftingManager`).
///
/// Works identically for both the 2×2 player inventory crafting grid (`ContainerPlayer`) and the
/// 3×3 crafting table grid (`ContainerWorkbench`).
#[derive(Debug, Clone)]
pub struct RecipeBook189 {
    recipes: Vec<Recipe>,
}

impl Default for RecipeBook189 {
    fn default() -> Self {
        Self::new()
    }
}

impl RecipeBook189 {
    /// Construct a [`RecipeBook189`] preloaded with all core vanilla 1.8.9 crafting recipes,
    /// sorted in vanilla `CraftingManager` priority order (shaped before shapeless, largest first).
    pub fn new() -> Self {
        let mut book = Self {
            recipes: Vec::with_capacity(380),
        };
        book.register_vanilla_189_recipes();
        book.sort_vanilla_order();
        book
    }

    /// Return all registered recipes.
    #[inline]
    pub fn recipes(&self) -> &[Recipe] {
        &self.recipes
    }

    /// Return the total number of registered recipes.
    #[inline]
    pub fn len(&self) -> usize {
        self.recipes.len()
    }

    /// Return `true` if no recipes are registered.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
    }

    /// Register an additional [`ShapedRecipe`].
    pub fn add_shaped(&mut self, recipe: ShapedRecipe) {
        self.recipes.push(Recipe::Shaped(recipe));
    }

    /// Register an additional [`ShapelessRecipe`].
    pub fn add_shapeless(&mut self, recipe: ShapelessRecipe) {
        self.recipes.push(Recipe::Shapeless(recipe));
    }

    /// Find the first matching crafting recipe for a `width × height` row-major grid
    /// and return its crafted output [`ItemStack`], or `None` if no recipe matches.
    ///
    /// Supports both 2×2 player crafting grids (`width = 2, height = 2, grid.len() == 4`)
    /// and 3×3 crafting table grids (`width = 3, height = 3, grid.len() == 9`).
    pub fn match_grid(
        &self,
        width: usize,
        height: usize,
        grid: &[Option<ItemStack>],
    ) -> Option<ItemStack> {
        if width == 0 || height == 0 || grid.len() != width.saturating_mul(height) {
            return None;
        }
        // Fast reject completely empty crafting grids.
        if !grid.iter().any(|s| slot_item(s).is_some()) {
            return None;
        }

        for recipe in &self.recipes {
            if recipe.matches(width, height, grid) {
                return Some(recipe.output().clone());
            }
        }
        match_special_recipes(width, height, grid)
    }

    /// Convenience wrapper for matching a 2×2 player inventory crafting grid.
    #[inline]
    pub fn match_2x2(&self, grid: &[Option<ItemStack>; 4]) -> Option<ItemStack> {
        self.match_grid(2, 2, grid)
    }

    /// Convenience wrapper for matching a 3×3 crafting table grid.
    #[inline]
    pub fn match_3x3(&self, grid: &[Option<ItemStack>; 9]) -> Option<ItemStack> {
        self.match_grid(3, 3, grid)
    }

    /// Return the per-slot remaining items left in the crafting grid after taking the crafted
    /// output, matching vanilla 1.8.9 `CraftingManager.func_180303_b(InventoryCrafting, World)`:
    /// - `RecipeBookCloning`: preserves the original Written Book (`387`) in its slot.
    /// - `RecipesBanners.RecipeDuplicatePattern`: preserves a single copy of the patterned
    ///   Banner (`425`) in its slot.
    /// - All other matching recipes: leaves container items (`water_bucket`/`lava_bucket`/
    ///   `milk_bucket` -> empty `bucket` `325`).
    pub fn remaining_items(
        &self,
        width: usize,
        height: usize,
        grid: &[Option<ItemStack>],
    ) -> Vec<Option<ItemStack>> {
        if width == 0 || height == 0 || grid.len() != width.saturating_mul(height) {
            return Vec::new();
        }

        let mut remaining = vec![None; grid.len()];

        // Check special recipes with custom getRemainingItems overrides first.
        if match_book_cloning(grid).is_some() {
            // RecipeBookCloning.java lines 87-99: returns the original written book.
            for (idx, slot) in grid.iter().enumerate() {
                if let Some(stack) = slot_item(slot)
                    && stack.item_id == ITEM_ID_WRITTEN_BOOK
                {
                    let mut kept = stack.clone();
                    kept.count = 1;
                    remaining[idx] = Some(kept);
                    break;
                }
            }
            return remaining;
        }

        if match_banner_duplicate(grid).is_some() {
            // RecipesBanners.RecipeDuplicatePattern.java lines 271-287:
            // preserves a single copy of the patterned banner (patterns > 0).
            for (idx, slot) in grid.iter().enumerate() {
                if let Some(stack) = slot_item(slot) {
                    if let Some(rem) = crafting_container_item(stack.item_id) {
                        remaining[idx] = Some(rem);
                    } else if stack.item_id == ITEM_ID_BANNER && banner_pattern_count(stack) > 0 {
                        let mut kept = stack.clone();
                        kept.count = 1;
                        remaining[idx] = Some(kept);
                    }
                }
            }
            return remaining;
        }

        // Standard ShapedRecipes / ShapelessRecipes / other special recipes:
        // leave container items (e.g. empty bucket 325 for milk/water/lava buckets).
        for (idx, slot) in grid.iter().enumerate() {
            if let Some(stack) = slot_item(slot) {
                remaining[idx] = crafting_container_item(stack.item_id);
            }
        }
        remaining
    }

    /// Sort recipes in exact `CraftingManager` comparator order:
    /// shaped recipes before shapeless recipes, and larger `recipe_size()` before smaller.
    fn sort_vanilla_order(&mut self) {
        self.recipes.sort_by(|a, b| {
            a.is_shapeless()
                .cmp(&b.is_shapeless())
                .then_with(|| b.recipe_size().cmp(&a.recipe_size()))
        });
    }

    fn push_shaped(&mut self, rows: &[&str], legend: &[(char, Ingredient)], output: ItemStack) {
        self.recipes
            .push(Recipe::Shaped(shaped_pattern(rows, legend, output)));
    }

    fn push_shapeless(&mut self, ingredients: &[Ingredient], output: ItemStack) {
        self.recipes
            .push(Recipe::Shapeless(ShapelessRecipe::new(ingredients.to_vec(), output)));
    }

    fn register_vanilla_189_recipes(&mut self) {
        // Common vanilla 1.8.9 ingredients
        let stone = Ingredient::exact(1, 0);
        let cobble = Ingredient::any(4);
        let planks_any = Ingredient::any(5);
        let sand_any = Ingredient::any(12);
        let glass = Ingredient::any(20);
        let sandstone_any = Ingredient::any(24);
        let wool_any = Ingredient::any(35);
        let brick_block = Ingredient::any(45);
        let mossy_cobble = Ingredient::any(48);
        let obsidian = Ingredient::any(49);
        let torch = Ingredient::any(50);
        let chest = Ingredient::any(54);
        let furnace = Ingredient::any(61);
        let redstone_torch = Ingredient::any(76);
        let snow_block = Ingredient::any(80);
        let pumpkin = Ingredient::any(86);
        let glowstone = Ingredient::any(89);
        let stonebrick_any = Ingredient::any(98);
        let nether_brick_block = Ingredient::any(112);
        let wooden_slab_any = Ingredient::any(126);
        let tripwire_hook = Ingredient::any(131);
        let quartz_block = Ingredient::any(155);
        let red_sandstone_any = Ingredient::any(179);

        let apple = Ingredient::item(260);
        let bow = Ingredient::item(261);
        let coal = Ingredient::exact(263, 0);
        let charcoal = Ingredient::exact(263, 1);
        let diamond = Ingredient::item(264);
        let iron_ingot = Ingredient::item(265);
        let gold_ingot = Ingredient::item(266);
        let stick = Ingredient::item(280);
        let bowl = Ingredient::item(281);
        let string = Ingredient::item(287);
        let feather = Ingredient::item(288);
        let gunpowder = Ingredient::item(289);
        let wheat = Ingredient::item(296);
        let flint = Ingredient::item(318);
        let minecart = Ingredient::item(328);
        let redstone = Ingredient::item(331);
        let snowball = Ingredient::item(332);
        let leather = Ingredient::item(334);
        let milk_bucket = Ingredient::item(335);
        let brick_item = Ingredient::item(336);
        let clay_ball = Ingredient::item(337);
        let reeds = Ingredient::item(338);
        let paper = Ingredient::item(339);
        let book = Ingredient::item(340);
        let slime_ball = Ingredient::item(341);
        let egg = Ingredient::item(344);
        let compass = Ingredient::item(345);
        let fishing_rod = Ingredient::item(346);
        let glowstone_dust = Ingredient::item(348);
        let ink_sac = Ingredient::exact(351, 0);
        let cocoa_beans = Ingredient::exact(351, 3);
        let lapis = Ingredient::exact(351, 4);
        let bone = Ingredient::item(352);
        let sugar = Ingredient::item(353);
        let melon = Ingredient::item(360);
        let ender_pearl = Ingredient::item(368);
        let blaze_rod = Ingredient::item(369);
        let gold_nugget = Ingredient::item(371);
        let spider_eye = Ingredient::item(375);
        let blaze_powder = Ingredient::item(377);
        let ender_eye = Ingredient::item(381);
        let emerald = Ingredient::item(388);
        let carrot = Ingredient::item(391);
        let baked_potato = Ingredient::item(393);
        let nether_star = Ingredient::item(399);
        let nether_brick_item = Ingredient::item(405);
        let quartz = Ingredient::item(406);
        let prismarine_shard = Ingredient::item(409);
        let prismarine_crystals = Ingredient::item(410);
        let cooked_rabbit = Ingredient::item(412);
        let rabbit_hide = Ingredient::item(415);

        // =========================================================================
        // 1. Wood Planks (all 6 log types -> 4 matching planks)
        // =========================================================================
        // log (17): 0=Oak, 1=Spruce, 2=Birch, 3=Jungle
        for meta in 0..=3i16 {
            self.push_shaped(
                &["#"],
                &[('#', Ingredient::exact(17, meta))],
                ItemStack::new(5, 4, meta),
            );
        }
        // log2 (162): 0=Acacia -> planks 4, 1=Dark Oak -> planks 5
        self.push_shaped(
            &["#"],
            &[('#', Ingredient::exact(162, 0))],
            ItemStack::new(5, 4, 4),
        );
        self.push_shaped(
            &["#"],
            &[('#', Ingredient::exact(162, 1))],
            ItemStack::new(5, 4, 5),
        );

        // =========================================================================
        // 2. Basic Essentials & Woodwork
        // =========================================================================
        // Sticks (4)
        self.push_shaped(&["#", "#"], &[('#', planks_any)], ItemStack::new(280, 4, 0));
        // Crafting Table
        self.push_shaped(
            &["##", "##"],
            &[('#', planks_any)],
            ItemStack::new(58, 1, 0),
        );
        // Torches (4) from coal OR charcoal
        self.push_shaped(
            &["X", "#"],
            &[('X', coal), ('#', stick)],
            ItemStack::new(50, 4, 0),
        );
        self.push_shaped(
            &["X", "#"],
            &[('X', charcoal), ('#', stick)],
            ItemStack::new(50, 4, 0),
        );
        // Chest & Trapped Chest & Ender Chest
        self.push_shaped(
            &["###", "# #", "###"],
            &[('#', planks_any)],
            ItemStack::new(54, 1, 0),
        );
        // Exact vanilla 1.8.9 `RecipesCrafting.java:21`: Trapped Chest is SHAPED `"#-"`
        // (`'#'` = Chest, `'-'` = Tripwire Hook; horizontally adjacent, mirroring allowed).
        self.push_shaped(
            &["#-"],
            &[('#', chest), ('-', tripwire_hook)],
            ItemStack::new(146, 1, 0),
        );
        self.push_shaped(
            &["###", "#E#", "###"],
            &[('#', obsidian), ('E', ender_eye)],
            ItemStack::new(130, 1, 0),
        );
        // Furnace
        self.push_shaped(
            &["###", "# #", "###"],
            &[('#', cobble)],
            ItemStack::new(61, 1, 0),
        );
        // Ladders (3)
        self.push_shaped(
            &["# #", "###", "# #"],
            &[('#', stick)],
            ItemStack::new(65, 3, 0),
        );
        // Wooden Fences (3), Fence Gates (1), Doors (3), Slabs (6), Stairs (4) for all 6 wood types
        // (planks_meta, fence_id, fence_gate_id, door_item_id, stairs_id)
        const WOOD_VARIANTS: [(i16, i16, i16, i16, i16); 6] = [
            (0, 85, 107, 324, 53),   // Oak
            (1, 188, 183, 427, 134), // Spruce
            (2, 189, 184, 428, 135), // Birch
            (3, 190, 185, 429, 136), // Jungle
            (4, 192, 187, 430, 163), // Acacia
            (5, 191, 186, 431, 164), // Dark Oak
        ];
        for (meta, fence_id, gate_id, door_id, stairs_id) in WOOD_VARIANTS {
            let wood = Ingredient::exact(5, meta);
            // Fence (3)
            self.push_shaped(
                &["W#W", "W#W"],
                &[('W', wood), ('#', stick)],
                ItemStack::new(fence_id, 3, 0),
            );
            // Fence Gate (1)
            self.push_shaped(
                &["#W#", "#W#"],
                &[('W', wood), ('#', stick)],
                ItemStack::new(gate_id, 1, 0),
            );
            // Door (3)
            self.push_shaped(
                &["##", "##", "##"],
                &[('#', wood)],
                ItemStack::new(door_id, 3, 0),
            );
            // Wooden Slab (6)
            self.push_shaped(
                &["###"],
                &[('#', wood)],
                ItemStack::new(126, 6, meta),
            );
            // Wooden Stairs (4)
            self.push_shaped(
                &["#  ", "## ", "###"],
                &[('#', wood)],
                ItemStack::new(stairs_id, 4, 0),
            );
        }
        // Iron Door (3)
        self.push_shaped(
            &["##", "##", "##"],
            &[('#', iron_ingot)],
            ItemStack::new(330, 3, 0),
        );
        // Wooden Trapdoor (2) & Iron Trapdoor (1)
        self.push_shaped(
            &["###", "###"],
            &[('#', planks_any)],
            ItemStack::new(96, 2, 0),
        );
        self.push_shaped(
            &["##", "##"],
            &[('#', iron_ingot)],
            ItemStack::new(167, 1, 0),
        );
        // Bed (1)
        self.push_shaped(
            &["###", "XXX"],
            &[('#', wool_any), ('X', planks_any)],
            ItemStack::new(355, 1, 0),
        );
        // Boat (1)
        self.push_shaped(
            &["# #", "###"],
            &[('#', planks_any)],
            ItemStack::new(333, 1, 0),
        );
        // Signs (3)
        self.push_shaped(
            &["###", "###", " X "],
            &[('#', planks_any), ('X', stick)],
            ItemStack::new(323, 3, 0),
        );
        // Bowls (4)
        self.push_shaped(
            &["# #", " # "],
            &[('#', planks_any)],
            ItemStack::new(281, 4, 0),
        );
        // Bookshelf (1)
        self.push_shaped(
            &["###", "XXX", "###"],
            &[('#', planks_any), ('X', book)],
            ItemStack::new(47, 1, 0),
        );
        // TNT (1)
        self.push_shaped(
            &["X#X", "#X#", "X#X"],
            &[('X', gunpowder), ('#', sand_any)],
            ItemStack::new(46, 1, 0),
        );

        // =========================================================================
        // 3. Stone Slabs (6), Stone/Mineral Stairs (4), Walls (6), Bars & Panes (16)
        // =========================================================================
        // Stone Slabs (block 44, count 6)
        self.push_shaped(&["###"], &[('#', stone)], ItemStack::new(44, 6, 0));
        self.push_shaped(&["###"], &[('#', sandstone_any)], ItemStack::new(44, 6, 1));
        self.push_shaped(&["###"], &[('#', cobble)], ItemStack::new(44, 6, 3));
        self.push_shaped(&["###"], &[('#', brick_block)], ItemStack::new(44, 6, 4));
        self.push_shaped(&["###"], &[('#', stonebrick_any)], ItemStack::new(44, 6, 5));
        self.push_shaped(
            &["###"],
            &[('#', nether_brick_block)],
            ItemStack::new(44, 6, 6),
        );
        self.push_shaped(&["###"], &[('#', quartz_block)], ItemStack::new(44, 6, 7));
        // Red Sandstone Slab (block 182, count 6)
        self.push_shaped(
            &["###"],
            &[('#', red_sandstone_any)],
            ItemStack::new(182, 6, 0),
        );

        // Non-wood Stairs (4)
        let stone_stairs_defs = [
            (cobble, 67),             // Cobblestone stairs (stone_stairs)
            (brick_block, 108),       // Brick stairs
            (stonebrick_any, 109),    // Stone brick stairs
            (nether_brick_block, 114),// Nether brick stairs
            (sandstone_any, 128),     // Sandstone stairs
            (quartz_block, 156),      // Quartz stairs
            (red_sandstone_any, 180), // Red sandstone stairs
        ];
        for (mat, stairs_id) in stone_stairs_defs {
            self.push_shaped(
                &["#  ", "## ", "###"],
                &[('#', mat)],
                ItemStack::new(stairs_id, 4, 0),
            );
        }

        // Cobblestone Walls (6: normal & mossy) & Nether Brick Fence (6)
        self.push_shaped(
            &["###", "###"],
            &[('#', cobble)],
            ItemStack::new(139, 6, 0),
        );
        self.push_shaped(
            &["###", "###"],
            &[('#', mossy_cobble)],
            ItemStack::new(139, 6, 1),
        );
        self.push_shaped(
            &["###", "###"],
            &[('#', nether_brick_block)],
            ItemStack::new(113, 6, 0),
        );
        // Iron Bars (16) & Glass Panes (16)
        self.push_shaped(
            &["###", "###"],
            &[('#', iron_ingot)],
            ItemStack::new(101, 16, 0),
        );
        self.push_shaped(
            &["###", "###"],
            &[('#', glass)],
            ItemStack::new(102, 16, 0),
        );

        // =========================================================================
        // 4. All 5 Tiers of Swords & Tools (Wood, Stone, Iron, Gold, Diamond)
        // =========================================================================
        // (material, sword, pickaxe, axe, shovel, hoe)
        let tool_tiers = [
            (planks_any, 268, 270, 271, 269, 290), // Wood
            (cobble, 272, 274, 275, 273, 291),     // Stone
            (iron_ingot, 267, 257, 258, 256, 292), // Iron
            (gold_ingot, 283, 285, 286, 284, 294), // Gold
            (diamond, 276, 278, 279, 277, 293),    // Diamond
        ];
        for (mat, sword, pickaxe, axe, shovel, hoe) in tool_tiers {
            // Sword
            self.push_shaped(
                &["X", "X", "#"],
                &[('X', mat), ('#', stick)],
                ItemStack::new(sword, 1, 0),
            );
            // Pickaxe
            self.push_shaped(
                &["XXX", " # ", " # "],
                &[('X', mat), ('#', stick)],
                ItemStack::new(pickaxe, 1, 0),
            );
            // Axe (mirrored variant matches automatically)
            self.push_shaped(
                &["XX", "X#", " #"],
                &[('X', mat), ('#', stick)],
                ItemStack::new(axe, 1, 0),
            );
            // Shovel
            self.push_shaped(
                &["X", "#", "#"],
                &[('X', mat), ('#', stick)],
                ItemStack::new(shovel, 1, 0),
            );
            // Hoe (mirrored variant matches automatically)
            self.push_shaped(
                &["XX", " #", " #"],
                &[('X', mat), ('#', stick)],
                ItemStack::new(hoe, 1, 0),
            );
        }

        // =========================================================================
        // 5. All 4 Craftable Armor Tiers (Leather, Iron, Gold, Diamond)
        // =========================================================================
        // (material, helmet, chestplate, leggings, boots)
        let armor_tiers = [
            (leather, 298, 299, 300, 301),    // Leather
            (iron_ingot, 306, 307, 308, 309), // Iron
            (gold_ingot, 314, 315, 316, 317), // Gold
            (diamond, 310, 311, 312, 313),    // Diamond
        ];
        for (mat, helmet, chestplate, leggings, boots) in armor_tiers {
            self.push_shaped(&["XXX", "X X"], &[('X', mat)], ItemStack::new(helmet, 1, 0));
            self.push_shaped(
                &["X X", "XXX", "XXX"],
                &[('X', mat)],
                ItemStack::new(chestplate, 1, 0),
            );
            self.push_shaped(
                &["XXX", "X X", "X X"],
                &[('X', mat)],
                ItemStack::new(leggings, 1, 0),
            );
            self.push_shaped(&["X X", "X X"], &[('X', mat)], ItemStack::new(boots, 1, 0));
        }

        // =========================================================================
        // 6. Combat, Utility, Food, Paper/Books & Crafting Stations
        // =========================================================================
        // Bow
        self.push_shaped(
            &[" #X", "# X", " #X"],
            &[('#', stick), ('X', string)],
            ItemStack::new(261, 1, 0),
        );
        // Arrows (4)
        self.push_shaped(
            &["X", "#", "Y"],
            &[('X', flint), ('#', stick), ('Y', feather)],
            ItemStack::new(262, 4, 0),
        );
        // Fishing Rod & Carrot on a Stick
        self.push_shaped(
            &["  #", " #X", "# X"],
            &[('#', stick), ('X', string)],
            ItemStack::new(346, 1, 0),
        );
        self.push_shaped(
            &["# ", " X"],
            &[('#', fishing_rod), ('X', carrot)],
            ItemStack::new(398, 1, 0),
        );
        // Flint & Steel (shapeless)
        self.push_shapeless(&[iron_ingot, flint], ItemStack::new(259, 1, 0));
        // Shears
        self.push_shaped(
            &[" #", "# "],
            &[('#', iron_ingot)],
            ItemStack::new(359, 1, 0),
        );
        // Bucket
        self.push_shaped(
            &["# #", " # "],
            &[('#', iron_ingot)],
            ItemStack::new(325, 1, 0),
        );
        // Compass & Clock & Empty Map
        self.push_shaped(
            &[" # ", "#X#", " # "],
            &[('#', iron_ingot), ('X', redstone)],
            ItemStack::new(345, 1, 0),
        );
        self.push_shaped(
            &[" # ", "#X#", " # "],
            &[('#', gold_ingot), ('X', redstone)],
            ItemStack::new(347, 1, 0),
        );
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', paper), ('X', compass)],
            ItemStack::new(395, 1, 0),
        );
        // Golden Apple (regular dmg 0, Enchanted/Notch apple dmg 1)
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', gold_ingot), ('X', apple)],
            ItemStack::new(322, 1, 0),
        );
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', Ingredient::any(41)), ('X', apple)],
            ItemStack::new(322, 1, 1),
        );
        // Golden Carrot & Glistering Melon
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', gold_nugget), ('X', carrot)],
            ItemStack::new(396, 1, 0),
        );
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', gold_nugget), ('X', melon)],
            ItemStack::new(382, 1, 0),
        );
        // Bread
        self.push_shaped(&["###"], &[('#', wheat)], ItemStack::new(297, 1, 0));
        // Cake
        self.push_shaped(
            &["AAA", "BEB", "CCC"],
            &[('A', milk_bucket), ('B', sugar), ('E', egg), ('C', wheat)],
            ItemStack::new(354, 1, 0),
        );
        // Cookie (8)
        self.push_shaped(
            &["#X#"],
            &[('#', wheat), ('X', cocoa_beans)],
            ItemStack::new(357, 8, 0),
        );
        // Mushroom Stew (shapeless)
        self.push_shapeless(
            &[Ingredient::exact(39, 0), Ingredient::exact(40, 0), bowl],
            ItemStack::new(282, 1, 0),
        );
        // Rabbit Stew (brown or red mushroom)
        self.push_shaped(
            &[" R ", "CPM", " B "],
            &[
                ('R', cooked_rabbit),
                ('C', carrot),
                ('P', baked_potato),
                ('M', Ingredient::any(39)),
                ('B', bowl),
            ],
            ItemStack::new(413, 1, 0),
        );
        self.push_shaped(
            &[" R ", "CPD", " B "],
            &[
                ('R', cooked_rabbit),
                ('C', carrot),
                ('P', baked_potato),
                ('D', Ingredient::any(40)),
                ('B', bowl),
            ],
            ItemStack::new(413, 1, 0),
        );
        // Sugar, Pumpkin Pie, Melon/Pumpkin Seeds, Fermented Spider Eye, Blaze Powder, Magma Cream, Eye of Ender
        self.push_shaped(&["#"], &[('#', reeds)], ItemStack::new(353, 1, 0));
        self.push_shapeless(
            &[Ingredient::exact(86, 0), sugar, egg],
            ItemStack::new(400, 1, 0),
        );
        self.push_shaped(&["M"], &[('M', melon)], ItemStack::new(362, 1, 0));
        self.push_shaped(&["M"], &[('M', pumpkin)], ItemStack::new(361, 4, 0));
        self.push_shapeless(
            &[spider_eye, Ingredient::exact(39, 0), sugar],
            ItemStack::new(376, 1, 0),
        );
        self.push_shapeless(&[blaze_rod], ItemStack::new(377, 2, 0));
        self.push_shapeless(&[blaze_powder, slime_ball], ItemStack::new(378, 1, 0));
        self.push_shapeless(&[ender_pearl, blaze_powder], ItemStack::new(381, 1, 0));
        // Fire Charge (3) with coal or charcoal
        self.push_shapeless(
            &[gunpowder, blaze_powder, coal],
            ItemStack::new(385, 3, 0),
        );
        self.push_shapeless(
            &[gunpowder, blaze_powder, charcoal],
            ItemStack::new(385, 3, 0),
        );
        // Bone Meal (3) from Bone
        self.push_shapeless(&[bone], ItemStack::new(351, 3, 15));

        // Paper (3), Book (1, shapeless), Book and Quill (1, shapeless)
        self.push_shaped(&["###"], &[('#', reeds)], ItemStack::new(339, 3, 0));
        self.push_shapeless(&[paper, paper, paper, leather], ItemStack::new(340, 1, 0));
        self.push_shapeless(&[book, ink_sac, feather], ItemStack::new(386, 1, 0));

        // Enchanting Table
        self.push_shaped(
            &[" B ", "D#D", "###"],
            &[('B', book), ('D', diamond), ('#', obsidian)],
            ItemStack::new(116, 1, 0),
        );
        // Anvil
        self.push_shaped(
            &["III", " i ", "iii"],
            &[('I', Ingredient::any(42)), ('i', iron_ingot)],
            ItemStack::new(145, 1, 0),
        );
        // Brewing Stand (item 379)
        self.push_shaped(
            &[" B ", "###"],
            &[('B', blaze_rod), ('#', cobble)],
            ItemStack::new(379, 1, 0),
        );
        // Beacon
        self.push_shaped(
            &["GGG", "GSG", "OOO"],
            &[('G', glass), ('S', nether_star), ('O', obsidian)],
            ItemStack::new(138, 1, 0),
        );

        // =========================================================================
        // 7. Storage Block Compression & Decompression (RecipesIngots & CraftingManager)
        // =========================================================================
        // 3×3 <-> 9 items (reversible)
        let reversible_blocks = [
            (173, coal, ItemStack::new(263, 9, 0)),       // Coal Block <-> 9 Coal (not charcoal!)
            (42, iron_ingot, ItemStack::new(265, 9, 0)),  // Iron Block <-> 9 Iron Ingots
            (41, gold_ingot, ItemStack::new(266, 9, 0)),  // Gold Block <-> 9 Gold Ingots
            (57, diamond, ItemStack::new(264, 9, 0)),     // Diamond Block <-> 9 Diamonds
            (133, emerald, ItemStack::new(388, 9, 0)),    // Emerald Block <-> 9 Emeralds
            (152, redstone, ItemStack::new(331, 9, 0)),   // Redstone Block <-> 9 Redstone
            (22, lapis, ItemStack::new(351, 9, 4)),       // Lapis Block <-> 9 Lapis Lazuli
            (170, wheat, ItemStack::new(296, 9, 0)),      // Hay Bale <-> 9 Wheat
            (165, slime_ball, ItemStack::new(341, 9, 0)), // Slime Block <-> 9 Slimeballs
        ];
        for (block_id, item_ing, unpacked_stack) in reversible_blocks {
            // Compress 3×3 -> 1 block
            self.push_shaped(
                &["###", "###", "###"],
                &[('#', item_ing)],
                ItemStack::new(block_id, 1, 0),
            );
            // Decompress 1 block -> 9 items
            self.push_shaped(&["#"], &[('#', Ingredient::any(block_id))], unpacked_stack);
        }
        // Gold Nuggets <-> Gold Ingot (reversible)
        self.push_shaped(
            &["###", "###", "###"],
            &[('#', gold_nugget)],
            ItemStack::new(266, 1, 0),
        );
        self.push_shaped(
            &["#"],
            &[('#', gold_ingot)],
            ItemStack::new(371, 9, 0),
        );

        // 2×2 compression blocks (vanilla 1.8.9 one-way)
        self.push_shaped(&["##", "##"], &[('#', glowstone_dust)], ItemStack::new(89, 1, 0));
        self.push_shaped(&["##", "##"], &[('#', snowball)], ItemStack::new(80, 1, 0));
        self.push_shaped(&["###"], &[('#', snow_block)], ItemStack::new(78, 6, 0));
        self.push_shaped(&["##", "##"], &[('#', clay_ball)], ItemStack::new(82, 1, 0));
        self.push_shaped(&["##", "##"], &[('#', brick_item)], ItemStack::new(45, 1, 0));
        self.push_shaped(&["##", "##"], &[('#', quartz)], ItemStack::new(155, 1, 0));
        self.push_shaped(
            &["NN", "NN"],
            &[('N', nether_brick_item)],
            ItemStack::new(112, 1, 0),
        );
        self.push_shaped(&["##", "##"], &[('#', string)], ItemStack::new(35, 1, 0));
        self.push_shaped(
            &["MMM", "MMM", "MMM"],
            &[('M', melon)],
            ItemStack::new(103, 1, 0),
        );
        self.push_shaped(&["##", "##"], &[('#', rabbit_hide)], ItemStack::new(334, 1, 0));

        // =========================================================================
        // 8. Additional Core Vanilla 1.8.9 Blocks, Redstone & Mechanisms
        // =========================================================================
        // Sandstone, Red Sandstone, Stone Bricks, Quartz Pillar/Chiseled, Diorite/Granite/Andesite
        self.push_shaped(
            &["##", "##"],
            &[('#', Ingredient::exact(12, 0))],
            ItemStack::new(24, 1, 0),
        );
        self.push_shaped(
            &["##", "##"],
            &[('#', Ingredient::exact(12, 1))],
            ItemStack::new(179, 1, 0),
        );
        self.push_shaped(
            &["##", "##"],
            &[('#', Ingredient::exact(24, 0))],
            ItemStack::new(24, 4, 2),
        );
        self.push_shaped(
            &["##", "##"],
            &[('#', Ingredient::exact(179, 0))],
            ItemStack::new(179, 4, 2),
        );
        // Chiseled Sandstone, Chiseled Red Sandstone, Chiseled Quartz, Chiseled Stone Brick
        // (RecipesCrafting.java lines 41-76)
        self.push_shaped(
            &["#", "#"],
            &[('#', Ingredient::exact(44, 1))],
            ItemStack::new(24, 1, 1),
        );
        self.push_shaped(
            &["#", "#"],
            &[('#', Ingredient::exact(182, 0))],
            ItemStack::new(179, 1, 1),
        );
        self.push_shaped(
            &["#", "#"],
            &[('#', Ingredient::exact(44, 7))],
            ItemStack::new(155, 1, 1),
        );
        self.push_shaped(
            &["##", "##"],
            &[('#', stone)],
            ItemStack::new(98, 4, 0),
        );
        self.push_shaped(
            &["#", "#"],
            &[('#', Ingredient::exact(44, 5))],
            ItemStack::new(98, 1, 3),
        );
        self.push_shaped(
            &["#", "#"],
            &[('#', Ingredient::exact(155, 0))],
            ItemStack::new(155, 2, 2),
        );
        self.push_shapeless(
            &[Ingredient::exact(98, 0), Ingredient::exact(106, 0)],
            ItemStack::new(98, 1, 1),
        );
        self.push_shapeless(
            &[Ingredient::exact(4, 0), Ingredient::exact(106, 0)],
            ItemStack::new(48, 1, 0),
        );
        self.push_shaped(
            &["CQ", "QC"],
            &[('C', cobble), ('Q', quartz)],
            ItemStack::new(1, 2, 3), // Diorite
        );
        self.push_shapeless(&[Ingredient::exact(1, 3), quartz], ItemStack::new(1, 1, 1)); // Granite
        self.push_shapeless(
            &[Ingredient::exact(1, 3), Ingredient::exact(4, 0)],
            ItemStack::new(1, 2, 5), // Andesite
        );
        self.push_shaped(
            &["SS", "SS"],
            &[('S', Ingredient::exact(1, 1))],
            ItemStack::new(1, 4, 2),
        );
        self.push_shaped(
            &["SS", "SS"],
            &[('S', Ingredient::exact(1, 3))],
            ItemStack::new(1, 4, 4),
        );
        self.push_shaped(
            &["SS", "SS"],
            &[('S', Ingredient::exact(1, 5))],
            ItemStack::new(1, 4, 6),
        );
        self.push_shaped(
            &["DG", "GD"],
            &[('D', Ingredient::exact(3, 0)), ('G', Ingredient::any(13))],
            ItemStack::new(3, 4, 1), // Coarse Dirt
        );
        // Prismarine & Sea Lantern
        self.push_shaped(
            &["SS", "SS"],
            &[('S', prismarine_shard)],
            ItemStack::new(168, 1, 0),
        );
        self.push_shaped(
            &["SSS", "SSS", "SSS"],
            &[('S', prismarine_shard)],
            ItemStack::new(168, 1, 1),
        );
        self.push_shaped(
            &["SSS", "SIS", "SSS"],
            &[('S', prismarine_shard), ('I', ink_sac)],
            ItemStack::new(168, 1, 2),
        );
        self.push_shaped(
            &["SCS", "CCC", "SCS"],
            &[('S', prismarine_shard), ('C', prismarine_crystals)],
            ItemStack::new(169, 1, 0),
        );

        // Glass Bottle, Cauldron, Flower Pot, Painting, Item Frame, Lead, Jukebox, Note Block, Jack o'Lantern
        self.push_shaped(&["# #", " # "], &[('#', glass)], ItemStack::new(374, 3, 0));
        self.push_shaped(
            &["# #", "# #", "###"],
            &[('#', iron_ingot)],
            ItemStack::new(380, 1, 0),
        );
        self.push_shaped(
            &["# #", " # "],
            &[('#', brick_item)],
            ItemStack::new(390, 1, 0),
        );
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', stick), ('X', wool_any)],
            ItemStack::new(321, 1, 0),
        );
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', stick), ('X', leather)],
            ItemStack::new(389, 1, 0),
        );
        self.push_shaped(
            &["~~ ", "~O ", "  ~"],
            &[('~', string), ('O', slime_ball)],
            ItemStack::new(420, 2, 0),
        );
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', planks_any), ('X', diamond)],
            ItemStack::new(84, 1, 0),
        );
        self.push_shaped(
            &["###", "#X#", "###"],
            &[('#', planks_any), ('X', redstone)],
            ItemStack::new(25, 1, 0),
        );
        self.push_shaped(
            &["A", "B"],
            &[('A', pumpkin), ('B', torch)],
            ItemStack::new(91, 1, 0),
        );
        self.push_shaped(
            &["///", " / ", "/_/"],
            &[('/', stick), ('_', Ingredient::exact(44, 0))],
            ItemStack::new(416, 1, 0), // Armor Stand
        );

        // Redstone, Rails & Minecarts
        self.push_shaped(&["X", "#"], &[('X', redstone), ('#', stick)], ItemStack::new(76, 1, 0));
        self.push_shaped(&["X", "#"], &[('X', stick), ('#', cobble)], ItemStack::new(69, 1, 0));
        self.push_shaped(
            &["I", "S", "#"],
            &[('I', iron_ingot), ('S', stick), ('#', planks_any)],
            ItemStack::new(131, 2, 0),
        );
        self.push_shaped(
            &["#X#", "III"],
            &[('#', redstone_torch), ('X', redstone), ('I', stone)],
            ItemStack::new(356, 1, 0),
        );
        self.push_shaped(
            &[" # ", "#X#", "III"],
            &[('#', redstone_torch), ('X', quartz), ('I', stone)],
            ItemStack::new(404, 1, 0),
        );
        self.push_shaped(&["#"], &[('#', stone)], ItemStack::new(77, 1, 0));
        self.push_shaped(&["#"], &[('#', planks_any)], ItemStack::new(143, 1, 0));
        self.push_shaped(&["##"], &[('#', stone)], ItemStack::new(70, 1, 0));
        self.push_shaped(&["##"], &[('#', planks_any)], ItemStack::new(72, 1, 0));
        self.push_shaped(&["##"], &[('#', iron_ingot)], ItemStack::new(148, 1, 0));
        self.push_shaped(&["##"], &[('#', gold_ingot)], ItemStack::new(147, 1, 0));
        self.push_shaped(
            &["###", "#X#", "#R#"],
            &[('#', cobble), ('X', bow), ('R', redstone)],
            ItemStack::new(23, 1, 0), // Dispenser
        );
        self.push_shaped(
            &["###", "# #", "#R#"],
            &[('#', cobble), ('R', redstone)],
            ItemStack::new(158, 1, 0), // Dropper
        );
        self.push_shaped(
            &["TTT", "#X#", "#R#"],
            &[('T', planks_any), ('#', cobble), ('X', iron_ingot), ('R', redstone)],
            ItemStack::new(33, 1, 0), // Piston
        );
        self.push_shaped(
            &["S", "P"],
            &[('S', slime_ball), ('P', Ingredient::any(33))],
            ItemStack::new(29, 1, 0), // Sticky Piston
        );
        self.push_shaped(
            &[" R ", "RGR", " R "],
            &[('R', redstone), ('G', glowstone)],
            ItemStack::new(123, 1, 0), // Redstone Lamp
        );
        self.push_shaped(
            &["GGG", "QQQ", "WWW"],
            &[('G', glass), ('Q', quartz), ('W', wooden_slab_any)],
            ItemStack::new(151, 1, 0), // Daylight Detector
        );
        self.push_shaped(
            &["I I", "ICI", " I "],
            &[('I', iron_ingot), ('C', chest)],
            ItemStack::new(154, 1, 0), // Hopper
        );
        self.push_shaped(
            &["X X", "X#X", "X X"],
            &[('X', iron_ingot), ('#', stick)],
            ItemStack::new(66, 16, 0), // Rail
        );
        self.push_shaped(
            &["X X", "X#X", "XRX"],
            &[('X', gold_ingot), ('#', stick), ('R', redstone)],
            ItemStack::new(27, 6, 0), // Powered Rail
        );
        self.push_shaped(
            &["XSX", "X#X", "XSX"],
            &[('X', iron_ingot), ('S', stick), ('#', redstone_torch)],
            ItemStack::new(157, 6, 0), // Activator Rail
        );
        self.push_shaped(
            &["X X", "X#X", "XRX"],
            &[('X', iron_ingot), ('#', Ingredient::any(70)), ('R', redstone)],
            ItemStack::new(28, 6, 0), // Detector Rail
        );
        self.push_shaped(
            &["# #", "###"],
            &[('#', iron_ingot)],
            ItemStack::new(328, 1, 0), // Minecart
        );
        self.push_shaped(
            &["A", "B"],
            &[('A', chest), ('B', minecart)],
            ItemStack::new(342, 1, 0),
        );
        self.push_shaped(
            &["A", "B"],
            &[('A', furnace), ('B', minecart)],
            ItemStack::new(343, 1, 0),
        );
        self.push_shaped(
            &["A", "B"],
            &[('A', Ingredient::any(46)), ('B', minecart)],
            ItemStack::new(407, 1, 0),
        );
        self.push_shaped(
            &["A", "B"],
            &[('A', Ingredient::any(154)), ('B', minecart)],
            ItemStack::new(408, 1, 0),
        );

        // =========================================================================
        // 9. Dyes, Dyed Wool, Stained Clay, Stained Glass & Panes, Carpets (RecipesDyes.java)
        //    and Base Banners (RecipesBanners.java)
        // =========================================================================
        let hardened_clay = Ingredient::exact(172, 0);
        let glass_exact = Ingredient::exact(20, 0);
        let white_wool = Ingredient::exact(35, 0);
        for color_idx in 0..16i16 {
            let inv = 15 - color_idx;
            let dye_for_wool = Ingredient::exact(351, inv);
            let dye_exact = Ingredient::exact(351, color_idx);

            // Dyed Wool (1): white wool (35:0) + dye (351:(15 - meta)) -> wool (35:meta)
            self.push_shapeless(&[dye_for_wool, white_wool], ItemStack::new(35, 1, color_idx));

            // Stained Hardened Clay (8): 8 hardened_clay (172:0) + 1 dye (351:c) -> 159:(15 - c)
            self.push_shaped(
                &["###", "#X#", "###"],
                &[('#', hardened_clay), ('X', dye_exact)],
                ItemStack::new(159, 8, inv),
            );

            // Stained Glass (8): 8 glass (20:0) + 1 dye (351:c) -> 95:(15 - c)
            self.push_shaped(
                &["###", "#X#", "###"],
                &[('#', glass_exact), ('X', dye_exact)],
                ItemStack::new(95, 8, inv),
            );

            // Stained Glass Pane (16): 6 stained_glass (95:meta) -> 160:meta
            self.push_shaped(
                &["###", "###"],
                &[('#', Ingredient::exact(95, color_idx))],
                ItemStack::new(160, 16, color_idx),
            );

            // Carpet (3): 2 wool (35:meta) -> 171:meta
            self.push_shaped(
                &["##"],
                &[('#', Ingredient::exact(35, color_idx))],
                ItemStack::new(171, 3, color_idx),
            );

            // Base Banner (1): 6 wool (35:meta) + 1 stick -> banner (425:(15 - meta))
            // (RecipesBanners.java lines 15-19)
            self.push_shaped(
                &["###", "###", " | "],
                &[('#', Ingredient::exact(35, color_idx)), ('|', stick)],
                ItemStack::new(425, 1, inv),
            );
        }

        // Flowers -> Dyes (RecipesDyes.java lines 33-39, 105-144)
        // yellow_flower (37): 0=Dandelion
        self.push_shapeless(&[Ingredient::exact(37, 0)], ItemStack::new(351, 1, 11));
        // red_flower (38): 0=Poppy, 1=Blue Orchid, 2=Allium, 3=Azure Bluet, 4..=7=Tulips, 8=Oxeye Daisy
        let red_flower_dyes: [(i16, i16); 9] = [
            (0, 1),  // Poppy -> Red
            (1, 12), // Blue Orchid -> Light Blue
            (2, 13), // Allium -> Magenta
            (3, 7),  // Azure Bluet (Houstonia) -> Light Gray
            (4, 1),  // Red Tulip -> Red
            (5, 14), // Orange Tulip -> Orange
            (6, 7),  // White Tulip -> Light Gray
            (7, 9),  // Pink Tulip -> Pink
            (8, 7),  // Oxeye Daisy -> Light Gray
        ];
        for (flower_meta, dye_dmg) in red_flower_dyes {
            self.push_shapeless(
                &[Ingredient::exact(38, flower_meta)],
                ItemStack::new(351, 1, dye_dmg),
            );
        }
        // double_plant (175): 0=Sunflower, 1=Lilac (Syringa), 4=Rose Bush, 5=Peony (Paeonia) -> 2 dye
        let double_plant_dyes: [(i16, i16); 4] = [
            (0, 11), // Sunflower -> 2 Yellow
            (1, 13), // Lilac -> 2 Magenta
            (4, 1),  // Rose Bush -> 2 Red
            (5, 9),  // Peony -> 2 Pink
        ];
        for (plant_meta, dye_dmg) in double_plant_dyes {
            self.push_shapeless(
                &[Ingredient::exact(175, plant_meta)],
                ItemStack::new(351, 2, dye_dmg),
            );
        }

        // Dye Mixing (RecipesDyes.java lines 41-104)
        let dye_red = Ingredient::exact(351, 1);
        let dye_green = Ingredient::exact(351, 2);
        let dye_blue = Ingredient::exact(351, 4);
        let dye_purple = Ingredient::exact(351, 5);
        let dye_gray = Ingredient::exact(351, 8);
        let dye_pink = Ingredient::exact(351, 9);
        let dye_yellow = Ingredient::exact(351, 11);
        let dye_white = Ingredient::exact(351, 15);
        self.push_shapeless(&[dye_red, dye_white], ItemStack::new(351, 2, 9)); // Pink
        self.push_shapeless(&[dye_red, dye_yellow], ItemStack::new(351, 2, 14)); // Orange
        self.push_shapeless(&[dye_green, dye_white], ItemStack::new(351, 2, 10)); // Lime
        self.push_shapeless(&[ink_sac, dye_white], ItemStack::new(351, 2, 8)); // Gray
        self.push_shapeless(&[dye_gray, dye_white], ItemStack::new(351, 2, 7)); // Light Gray
        self.push_shapeless(&[ink_sac, dye_white, dye_white], ItemStack::new(351, 3, 7)); // Light Gray (3)
        self.push_shapeless(&[dye_blue, dye_white], ItemStack::new(351, 2, 12)); // Light Blue
        self.push_shapeless(&[dye_blue, dye_green], ItemStack::new(351, 2, 6)); // Cyan
        self.push_shapeless(&[dye_blue, dye_red], ItemStack::new(351, 2, 5)); // Purple
        self.push_shapeless(&[dye_purple, dye_pink], ItemStack::new(351, 2, 13)); // Magenta (2)
        self.push_shapeless(&[dye_blue, dye_red, dye_pink], ItemStack::new(351, 3, 13)); // Magenta (3)
        self.push_shapeless(
            &[dye_blue, dye_red, dye_red, dye_white],
            ItemStack::new(351, 4, 13),
        ); // Magenta (4)
    }
}

/// Vanilla 1.8.9 item IDs used by special dynamic crafting recipes.
pub const ITEM_ID_DIAMOND: i16 = 264;
pub const ITEM_ID_FEATHER: i16 = 288;
pub const ITEM_ID_GUNPOWDER: i16 = 289;
pub const ITEM_ID_PAPER: i16 = 339;
pub const ITEM_ID_GLOWSTONE_DUST: i16 = 348;
pub const ITEM_ID_DYE: i16 = 351;
pub const ITEM_ID_FILLED_MAP: i16 = 358;
pub const ITEM_ID_GOLD_NUGGET: i16 = 371;
pub const ITEM_ID_FIRE_CHARGE: i16 = 385;
pub const ITEM_ID_WRITABLE_BOOK: i16 = 386;
pub const ITEM_ID_WRITTEN_BOOK: i16 = 387;
pub const ITEM_ID_EMPTY_MAP: i16 = 395;
pub const ITEM_ID_SKULL: i16 = 397;
pub const ITEM_ID_FIREWORKS: i16 = 401;
pub const ITEM_ID_FIREWORK_CHARGE: i16 = 402;
pub const ITEM_ID_BANNER: i16 = 425;

/// Exact vanilla 1.8.9 `EntitySheep.DYE_TO_RGB` normalized RGB table indexed by dye damage (`0..=15`),
/// used by `RecipesArmorDyes.getCraftingResult`.
pub const SHEEP_DYE_RGB_189: [[f32; 3]; 16] = [
    [0.1, 0.1, 0.1],    // 0: Black
    [0.6, 0.2, 0.2],    // 1: Red
    [0.4, 0.5, 0.2],    // 2: Green
    [0.4, 0.3, 0.2],    // 3: Brown
    [0.2, 0.3, 0.7],    // 4: Blue
    [0.5, 0.25, 0.7],   // 5: Purple
    [0.3, 0.5, 0.6],    // 6: Cyan
    [0.6, 0.6, 0.6],    // 7: Light Gray (Silver)
    [0.3, 0.3, 0.3],    // 8: Gray
    [0.95, 0.5, 0.65],  // 9: Pink
    [0.5, 0.8, 0.1],    // 10: Lime
    [0.9, 0.9, 0.2],    // 11: Yellow
    [0.4, 0.6, 0.85],   // 12: Light Blue
    [0.7, 0.3, 0.85],   // 13: Magenta
    [0.85, 0.5, 0.2],   // 14: Orange
    [1.0, 1.0, 1.0],    // 15: White
];

/// Exact vanilla 1.8.9 `ItemDye.dyeColors` packed RGB table indexed by dye metadata (`0..=15`).
pub const DYE_COLORS_189: [i32; 16] = [
    1_973_019,  // 0: Black (Ink Sac)
    11_743_532, // 1: Red (Rose Red)
    3_887_386,  // 2: Green (Cactus Green)
    5_320_730,  // 3: Brown (Cocoa Beans)
    2_437_522,  // 4: Blue (Lapis Lazuli)
    8_073_150,  // 5: Purple
    2_651_799,  // 6: Cyan
    11_250_603, // 7: Light Gray
    4_408_131,  // 8: Gray
    14_188_952, // 9: Pink
    4_312_372,  // 10: Lime
    14_602_026, // 11: Yellow (Dandelion)
    6_719_955,  // 12: Light Blue
    12_801_229, // 13: Magenta
    15_435_844, // 14: Orange
    15_790_320, // 15: White (Bone Meal)
];

/// Return the exact vanilla 1.8.9 maximum durability (`Item.getMaxDamage()`) for damageable items
/// (`Item.isDamageable() == true`), or `None` if `item_id` is not damageable.
///
/// Verified directly against `Item.ToolMaterial`, `ItemArmor.ArmorMaterial`, `ItemBow`,
/// `ItemFlintAndSteel`, `ItemFishingRod`, `ItemShears`, and `ItemCarrotOnAStick`.
#[inline]
pub const fn item_max_durability(item_id: i16) -> Option<i16> {
    match item_id {
        // Wood tools, sword, hoe (`ToolMaterial.WOOD`: 59)
        268 | 269 | 270 | 271 | 290 => Some(59),
        // Stone tools, sword, hoe (`ToolMaterial.STONE`: 131)
        272 | 273 | 274 | 275 | 291 => Some(131),
        // Iron tools, sword, hoe (`ToolMaterial.IRON`: 250)
        256 | 257 | 258 | 267 | 292 => Some(250),
        // Diamond tools, sword, hoe (`ToolMaterial.EMERALD`: 1561)
        276 | 277 | 278 | 279 | 293 => Some(1561),
        // Gold tools, sword, hoe (`ToolMaterial.GOLD`: 32)
        283 | 284 | 285 | 286 | 294 => Some(32),

        // Utility & ranged tools
        259 => Some(64),  // flint_and_steel
        261 => Some(384), // bow
        346 => Some(64),  // fishing_rod
        359 => Some(238), // shears
        398 => Some(25),  // carrot_on_a_stick

        // Leather armor (`maxDamageArray = [11, 16, 15, 13]` * 5)
        298 => Some(55), // leather_helmet
        299 => Some(80), // leather_chestplate
        300 => Some(75), // leather_leggings
        301 => Some(65), // leather_boots

        // Chainmail armor (`[11, 16, 15, 13]` * 15)
        302 => Some(165), // chainmail_helmet
        303 => Some(240), // chainmail_chestplate
        304 => Some(225), // chainmail_leggings
        305 => Some(195), // chainmail_boots

        // Iron armor (`[11, 16, 15, 13]` * 15)
        306 => Some(165), // iron_helmet
        307 => Some(240), // iron_chestplate
        308 => Some(225), // iron_leggings
        309 => Some(195), // iron_boots

        // Diamond armor (`[11, 16, 15, 13]` * 33)
        310 => Some(363), // diamond_helmet
        311 => Some(528), // diamond_chestplate
        312 => Some(495), // diamond_leggings
        313 => Some(429), // diamond_boots

        // Gold armor (`[11, 16, 15, 13]` * 7)
        314 => Some(77),  // golden_helmet
        315 => Some(112), // golden_chestplate
        316 => Some(105), // golden_leggings
        317 => Some(91),  // golden_boots

        _ => None,
    }
}

/// Vanilla 1.8.9 `RecipeRepairItem`: combines two identical damageable items (`stackSize == 1`)
/// into a single repaired item with a `+5%` max-durability bonus, stripping enchantments/NBT.
pub fn match_repair_item(grid: &[Option<ItemStack>]) -> Option<ItemStack> {
    let mut first: Option<&ItemStack> = None;
    let mut second: Option<&ItemStack> = None;

    for slot in grid {
        let Some(stack) = slot_item(slot) else {
            continue;
        };
        if first.is_none() {
            first = Some(stack);
        } else if second.is_none() {
            second = Some(stack);
        } else {
            return None;
        }
    }

    let (a, b) = (first?, second?);
    if a.item_id != b.item_id || a.count != 1 || b.count != 1 {
        return None;
    }

    let max_dur = item_max_durability(a.item_id)? as i32;
    let rem_a = max_dur - a.damage as i32;
    let rem_b = max_dur - b.damage as i32;
    let combined = (rem_a + rem_b + max_dur * 5 / 100).min(max_dur);
    let new_damage = (max_dur - combined).max(0) as i16;

    // `new ItemStack(item, 1, new_damage)` strips enchantments and all NBT, matching vanilla.
    Some(ItemStack::new(a.item_id, 1, new_damage))
}

/// Vanilla 1.8.9 `RecipeBookCloning`: 1 Written Book (`387`, `generation < 2`) + `1..=8`
/// Book and Quill (`386`) -> `k` copies of Written Book (`387`) with `generation + 1`
/// and preserved `title`, `author`, `pages`, and other NBT tags.
pub fn match_book_cloning(grid: &[Option<ItemStack>]) -> Option<ItemStack> {
    let mut written: Option<&ItemStack> = None;
    let mut writable_count: usize = 0;

    for slot in grid {
        let Some(stack) = slot_item(slot) else {
            continue;
        };
        match stack.item_id {
            ITEM_ID_WRITTEN_BOOK => {
                if written.is_some() {
                    return None;
                }
                written = Some(stack);
            }
            ITEM_ID_WRITABLE_BOOK => {
                writable_count += 1;
            }
            _ => return None,
        }
    }

    let src = written?;
    if !(1..=8).contains(&writable_count) {
        return None;
    }

    let src_generation = src
        .nbt
        .as_ref()
        .and_then(|nbt| nbt.get("generation"))
        .and_then(NbtTag::as_i32_lossy)
        .unwrap_or(0);
    if src_generation >= 2 {
        return None;
    }

    let mut out_nbt = src.nbt.clone().unwrap_or_default();
    out_nbt.set_int("generation", src_generation + 1);

    Some(ItemStack::with_nbt(
        ITEM_ID_WRITTEN_BOOK,
        writable_count as u8,
        0,
        out_nbt,
    ))
}

/// Vanilla 1.8.9 `RecipesMapCloning`: 1 Filled Map (`358`) + `1..=8` Empty Map (`395`)
/// -> `k + 1` copies of Filled Map (`358`) with identical `damage` (map ID) and custom name.
pub fn match_map_cloning(grid: &[Option<ItemStack>]) -> Option<ItemStack> {
    let mut filled: Option<&ItemStack> = None;
    let mut empty_count: usize = 0;

    for slot in grid {
        let Some(stack) = slot_item(slot) else {
            continue;
        };
        match stack.item_id {
            ITEM_ID_FILLED_MAP => {
                if filled.is_some() {
                    return None;
                }
                filled = Some(stack);
            }
            ITEM_ID_EMPTY_MAP => {
                empty_count += 1;
            }
            _ => return None,
        }
    }

    let src = filled?;
    if !(1..=8).contains(&empty_count) {
        return None;
    }

    let mut out = ItemStack::new(ITEM_ID_FILLED_MAP, (empty_count + 1) as u8, src.damage);
    if let Some(name) = src.display_name() {
        let mut display = NbtCompound::new();
        display.set_string("Name", name);
        let mut root = NbtCompound::new();
        root.set_compound("display", display);
        out.nbt = Some(root);
    }
    Some(out)
}

/// Vanilla 1.8.9 `RecipesMapExtending`: exact 3×3 grid with 1 Filled Map (`358`) in the center
/// `(1, 1)` surrounded by 8 Paper (`339`) -> 1 Filled Map (`358`) with `map_is_scaling: 1i8`.
pub fn match_map_extending(
    width: usize,
    height: usize,
    grid: &[Option<ItemStack>],
) -> Option<ItemStack> {
    if width != 3 || height != 3 || grid.len() != 9 {
        return None;
    }

    let center = slot_item(&grid[4])?;
    if center.item_id != ITEM_ID_FILLED_MAP {
        return None;
    }

    for (idx, slot) in grid.iter().enumerate() {
        if idx == 4 {
            continue;
        }
        let stack = slot_item(slot)?;
        if stack.item_id != ITEM_ID_PAPER || stack.damage != 0 {
            return None;
        }
    }

    let mut out = center.clone();
    out.count = 1;
    let nbt = out.nbt.get_or_insert_with(NbtCompound::new);
    nbt.set_byte("map_is_scaling", 1);
    Some(out)
}

/// Vanilla 1.8.9 `RecipeFireworks` (`net.minecraft.item.crafting.RecipeFireworks`):
/// - **Firework Rocket (`401`, count 1):** 1 Paper (`339`) + `1..=3` Gunpowder (`289`) + `0+`
///   Firework Stars (`402`). When `star_count > 0`, attaches
///   `Fireworks { Flight: i8, Explosions: List<Compound> }` (`RecipeFireworks.java:61-78`).
/// - **Firework Star (`402`, count 1):** 1 Gunpowder (`289`) + `>= 1` Dye (`351:0..=15`) +
///   optional 1 shape modifier (Fire Charge `385` -> `1`, Gold Nugget `371` -> `2`,
///   Mob Head `397` -> `3`, Feather `288` -> `4`, default `0`) + optional effect modifiers
///   (Diamond `264` -> `Trail: 1i8`, Glowstone Dust `348` -> `Flicker: 1i8`).
/// - **Firework Star Fade (`402`, count 1):** 1 existing Firework Star (`402` with `Explosion` NBT)
///   + `>= 1` Dye (`351:0..=15`) -> copies `Explosion` NBT and sets `FadeColors: IntArray`.
pub fn match_fireworks(grid: &[Option<ItemStack>]) -> Option<ItemStack> {
    let mut paper_count = 0usize;
    let mut gunpowder_count = 0usize;
    let mut dye_count = 0usize;
    let mut star_count = 0usize;
    let mut effect_count = 0usize;
    let mut shape_count = 0usize;

    for slot in grid {
        let Some(stack) = slot_item(slot) else {
            continue;
        };
        match stack.item_id {
            ITEM_ID_GUNPOWDER => gunpowder_count += 1,
            ITEM_ID_FIREWORK_CHARGE => star_count += 1,
            ITEM_ID_DYE => dye_count += 1,
            ITEM_ID_PAPER => paper_count += 1,
            ITEM_ID_GLOWSTONE_DUST | ITEM_ID_DIAMOND => effect_count += 1,
            ITEM_ID_FIRE_CHARGE | ITEM_ID_FEATHER | ITEM_ID_GOLD_NUGGET | ITEM_ID_SKULL => {
                shape_count += 1;
            }
            _ => return None,
        }
    }

    if gunpowder_count > 3 || paper_count > 1 {
        return None;
    }

    // 1. Firework Rocket (401, count 1): 1 Paper + 1..=3 Gunpowder + 0+ Stars
    //    Matches RecipeFireworks.java lines 60-80 verbatim.
    if gunpowder_count >= 1
        && paper_count == 1
        && dye_count == 0
        && effect_count == 0
        && shape_count == 0
    {
        if star_count > 0 {
            let mut explosions = Vec::new();
            for slot in grid {
                if let Some(stack) = slot_item(slot)
                    && stack.item_id == ITEM_ID_FIREWORK_CHARGE
                    && let Some(explosion) = stack
                        .nbt
                        .as_ref()
                        .and_then(|nbt| nbt.get_compound("Explosion"))
                {
                    explosions.push(NbtTag::Compound(explosion.clone()));
                }
            }

            let mut fireworks = NbtCompound::new();
            fireworks.set_list("Explosions", explosions);
            fireworks.set_byte("Flight", gunpowder_count as i8);

            let mut root = NbtCompound::new();
            root.set_compound("Fireworks", fireworks);
            return Some(ItemStack::with_nbt(ITEM_ID_FIREWORKS, 1, 0, root));
        }

        return Some(ItemStack::new(ITEM_ID_FIREWORKS, 1, 0));
    }

    // 2. Firework Star (402): 1 Gunpowder + >=1 Dye + <=1 Shape + optional Trail/Flicker
    if gunpowder_count == 1
        && paper_count == 0
        && star_count == 0
        && dye_count > 0
        && shape_count <= 1
    {
        let mut explosion = NbtCompound::new();
        let mut shape_type: i8 = 0;
        let mut colors = Vec::with_capacity(dye_count);

        for slot in grid {
            let Some(stack) = slot_item(slot) else {
                continue;
            };
            match stack.item_id {
                ITEM_ID_DYE => {
                    colors.push(DYE_COLORS_189[(stack.damage & 15) as usize]);
                }
                ITEM_ID_GLOWSTONE_DUST => {
                    explosion.set_byte("Flicker", 1);
                }
                ITEM_ID_DIAMOND => {
                    explosion.set_byte("Trail", 1);
                }
                ITEM_ID_FIRE_CHARGE => shape_type = 1,
                ITEM_ID_GOLD_NUGGET => shape_type = 2,
                ITEM_ID_SKULL => shape_type = 3,
                ITEM_ID_FEATHER => shape_type = 4,
                _ => {}
            }
        }

        explosion.set_int_array("Colors", colors);
        explosion.set_byte("Type", shape_type);

        let mut root = NbtCompound::new();
        root.set_compound("Explosion", explosion);
        return Some(ItemStack::with_nbt(ITEM_ID_FIREWORK_CHARGE, 1, 0, root));
    }

    // 3. Firework Star Fade (402): 1 existing Firework Star + >=1 Dye (no other modifiers)
    if gunpowder_count == 0
        && paper_count == 0
        && star_count == 1
        && dye_count > 0
        && effect_count == 0
        && shape_count == 0
    {
        let mut fade_colors = Vec::with_capacity(dye_count);
        let mut out_star: Option<ItemStack> = None;

        for slot in grid {
            let Some(stack) = slot_item(slot) else {
                continue;
            };
            match stack.item_id {
                ITEM_ID_DYE => {
                    fade_colors.push(DYE_COLORS_189[(stack.damage & 15) as usize]);
                }
                ITEM_ID_FIREWORK_CHARGE => {
                    let mut copy = stack.clone();
                    copy.count = 1;
                    out_star = Some(copy);
                }
                _ => {}
            }
        }

        let mut star = out_star?;
        let nbt = star.nbt.as_mut()?;
        let Some(NbtTag::Compound(explosion)) = nbt.get_mut("Explosion") else {
            return None;
        };
        explosion.set_int_array("FadeColors", fade_colors);
        return Some(star);
    }

    None
}

/// Return the base color of a Banner item (`TileEntityBanner.getBaseColor`).
fn banner_base_color(stack: &ItemStack) -> i32 {
    if let Some(be) = stack.nbt.as_ref().and_then(|n| n.get_compound("BlockEntityTag"))
        && let Some(base) = be.get("Base").and_then(NbtTag::as_i32_lossy)
    {
        return base;
    }
    i32::from(stack.damage)
}

/// Return the number of pattern layers on a Banner item (`TileEntityBanner.getPatterns`).
fn banner_pattern_count(stack: &ItemStack) -> usize {
    stack
        .nbt
        .as_ref()
        .and_then(|n| n.get_compound("BlockEntityTag"))
        .and_then(|be| be.get_list("Patterns"))
        .map_or(0, <[NbtTag]>::len)
}

/// Vanilla 1.8.9 `RecipesArmorDyes`: 1 Leather Armor piece (`298..=301`) + `>= 1` Dye (`351:0..=15`)
/// -> dyed leather armor with `display.color` computed using exact `EntitySheep.getDyeRgb`
/// RGB averaging & brightness scaling (`RecipesArmorDyes.java:43-106`).
pub fn match_armor_dyes(grid: &[Option<ItemStack>]) -> Option<ItemStack> {
    let mut armor: Option<ItemStack> = None;
    let mut rgb = [0i32; 3];
    let mut max_sum = 0i32;
    let mut color_count = 0i32;
    let mut dye_count = 0usize;

    for slot in grid {
        let Some(stack) = slot_item(slot) else {
            continue;
        };
        if matches!(stack.item_id, 298..=301) {
            if armor.is_some() {
                return None;
            }
            let mut copy = stack.clone();
            copy.count = 1;
            // ItemArmor.hasColor / getColor: display.color (TAG_Int)
            if let Some(existing_color) = copy
                .nbt
                .as_ref()
                .and_then(|n| n.get_compound("display"))
                .and_then(|d| d.get_int("color"))
            {
                let r = ((existing_color >> 16) & 0xFF) as f32 / 255.0;
                let g = ((existing_color >> 8) & 0xFF) as f32 / 255.0;
                let b = (existing_color & 0xFF) as f32 / 255.0;
                max_sum = (max_sum as f32 + r.max(g.max(b)) * 255.0) as i32;
                rgb[0] = (rgb[0] as f32 + r * 255.0) as i32;
                rgb[1] = (rgb[1] as f32 + g * 255.0) as i32;
                rgb[2] = (rgb[2] as f32 + b * 255.0) as i32;
                color_count += 1;
            }
            armor = Some(copy);
        } else if stack.item_id == ITEM_ID_DYE {
            let dye_idx = if (0..16).contains(&stack.damage) {
                stack.damage as usize
            } else {
                0
            };
            let dye_rgb = SHEEP_DYE_RGB_189[dye_idx];
            let r = (dye_rgb[0] * 255.0) as i32;
            let g = (dye_rgb[1] * 255.0) as i32;
            let b = (dye_rgb[2] * 255.0) as i32;
            max_sum += r.max(g.max(b));
            rgb[0] += r;
            rgb[1] += g;
            rgb[2] += b;
            color_count += 1;
            dye_count += 1;
        } else {
            return None;
        }
    }

    let mut out = armor?;
    if dye_count == 0 || color_count == 0 {
        return None;
    }

    let mut r = rgb[0] / color_count;
    let mut g = rgb[1] / color_count;
    let mut b = rgb[2] / color_count;
    let avg_max = max_sum as f32 / color_count as f32;
    let channel_max = r.max(g.max(b)) as f32;
    if channel_max > 0.0 {
        r = (r as f32 * avg_max / channel_max) as i32;
        g = (g as f32 * avg_max / channel_max) as i32;
        b = (b as f32 * avg_max / channel_max) as i32;
    }
    let packed = (((r << 8) + g) << 8) + b;

    let root = out.nbt.get_or_insert_with(NbtCompound::new);
    match root.get_mut("display") {
        Some(NbtTag::Compound(display)) => {
            display.set_int("color", packed);
        }
        _ => {
            let mut display = NbtCompound::new();
            display.set_int("color", packed);
            root.set_compound("display", display);
        }
    }
    Some(out)
}

/// Vanilla 1.8.9 `RecipesBanners.RecipeDuplicatePattern`: 1 patterned Banner (`425`, `patterns > 0`)
/// + 1 blank Banner (`425`, `patterns == 0`) with identical base color -> 1 copy of the patterned banner.
pub fn match_banner_duplicate(grid: &[Option<ItemStack>]) -> Option<ItemStack> {
    let mut patterned: Option<&ItemStack> = None;
    let mut blank: Option<&ItemStack> = None;

    for slot in grid {
        let Some(stack) = slot_item(slot) else {
            continue;
        };
        if stack.item_id != ITEM_ID_BANNER {
            return None;
        }
        if patterned.is_some() && blank.is_some() {
            return None;
        }

        let base = banner_base_color(stack);
        let has_patterns = banner_pattern_count(stack) > 0;
        if let Some(p) = patterned {
            if has_patterns || base != banner_base_color(p) {
                return None;
            }
            blank = Some(stack);
        } else if let Some(b) = blank {
            if !has_patterns || base != banner_base_color(b) {
                return None;
            }
            patterned = Some(stack);
        } else if has_patterns {
            patterned = Some(stack);
        } else {
            blank = Some(stack);
        }
    }

    let src = patterned?;
    blank?;
    let mut out = src.clone();
    out.count = 1;
    Some(out)
}

/// Vanilla 1.8.9 `TileEntityBanner.EnumBannerPattern` crafting definitions in exact enum order.
enum BannerPatternSpec {
    Grid(&'static str, [&'static str; 3]),
    Item(&'static str, i16, i16),
}

const BANNER_PATTERN_SPECS: &[BannerPatternSpec] = &[
    BannerPatternSpec::Grid("bl", ["   ", "   ", "#  "]),
    BannerPatternSpec::Grid("br", ["   ", "   ", "  #"]),
    BannerPatternSpec::Grid("tl", ["#  ", "   ", "   "]),
    BannerPatternSpec::Grid("tr", ["  #", "   ", "   "]),
    BannerPatternSpec::Grid("bs", ["   ", "   ", "###"]),
    BannerPatternSpec::Grid("ts", ["###", "   ", "   "]),
    BannerPatternSpec::Grid("ls", ["#  ", "#  ", "#  "]),
    BannerPatternSpec::Grid("rs", ["  #", "  #", "  #"]),
    BannerPatternSpec::Grid("cs", [" # ", " # ", " # "]),
    BannerPatternSpec::Grid("ms", ["   ", "###", "   "]),
    BannerPatternSpec::Grid("drs", ["#  ", " # ", "  #"]),
    BannerPatternSpec::Grid("dls", ["  #", " # ", "#  "]),
    BannerPatternSpec::Grid("ss", ["# #", "# #", "   "]),
    BannerPatternSpec::Grid("cr", ["# #", " # ", "# #"]),
    BannerPatternSpec::Grid("sc", [" # ", "###", " # "]),
    BannerPatternSpec::Grid("bt", ["   ", " # ", "# #"]),
    BannerPatternSpec::Grid("tt", ["# #", " # ", "   "]),
    BannerPatternSpec::Grid("bts", ["   ", "# #", " # "]),
    BannerPatternSpec::Grid("tts", [" # ", "# #", "   "]),
    BannerPatternSpec::Grid("ld", ["## ", "#  ", "   "]),
    BannerPatternSpec::Grid("rd", ["   ", "  #", " ##"]),
    BannerPatternSpec::Grid("lud", ["   ", "#  ", "## "]),
    BannerPatternSpec::Grid("rud", [" ##", "  #", "   "]),
    BannerPatternSpec::Grid("mc", ["   ", " # ", "   "]),
    BannerPatternSpec::Grid("mr", [" # ", "# #", " # "]),
    BannerPatternSpec::Grid("vh", ["## ", "## ", "## "]),
    BannerPatternSpec::Grid("hh", ["###", "###", "   "]),
    BannerPatternSpec::Grid("vhr", [" ##", " ##", " ##"]),
    BannerPatternSpec::Grid("hhb", ["   ", "###", "###"]),
    BannerPatternSpec::Grid("bo", ["###", "# #", "###"]),
    BannerPatternSpec::Item("cbo", 106, 0), // Vine
    BannerPatternSpec::Item("cre", 397, 4), // Creeper Head
    BannerPatternSpec::Grid("gra", ["# #", " # ", " # "]),
    BannerPatternSpec::Grid("gru", [" # ", " # ", "# #"]),
    BannerPatternSpec::Item("bri", 45, 0),  // Brick Block
    BannerPatternSpec::Item("sku", 397, 1), // Wither Skeleton Skull
    BannerPatternSpec::Item("flo", 38, 8),  // Oxeye Daisy
    BannerPatternSpec::Item("moj", 322, 1), // Enchanted Golden Apple
];

/// Vanilla 1.8.9 `RecipesBanners.RecipeAddPattern`: adds a single pattern layer to a Banner (`425`)
/// that currently has `< 6` pattern layers (`RecipesBanners.java:25-191`).
pub fn match_banner_add_pattern(
    width: usize,
    height: usize,
    grid: &[Option<ItemStack>],
) -> Option<ItemStack> {
    let mut banner: Option<&ItemStack> = None;
    for slot in grid {
        if let Some(stack) = slot_item(slot)
            && stack.item_id == ITEM_ID_BANNER
        {
            if banner.is_some() || banner_pattern_count(stack) >= 6 {
                return None;
            }
            banner = Some(stack);
        }
    }
    let src_banner = banner?;

    let mut matched_pattern_id: Option<&'static str> = None;
    for spec in BANNER_PATTERN_SPECS {
        match *spec {
            BannerPatternSpec::Item(id, req_item, req_dmg) => {
                let mut found_item = false;
                let mut found_dye = false;
                let mut ok = true;
                for slot in grid {
                    let Some(stack) = slot_item(slot) else {
                        continue;
                    };
                    if stack.item_id == ITEM_ID_BANNER {
                        continue;
                    }
                    if stack.item_id == ITEM_ID_DYE {
                        if found_dye {
                            ok = false;
                            break;
                        }
                        found_dye = true;
                    } else if found_item || stack.item_id != req_item || stack.damage != req_dmg {
                        ok = false;
                        break;
                    } else {
                        found_item = true;
                    }
                }
                if ok && found_item {
                    matched_pattern_id = Some(id);
                    break;
                }
            }
            BannerPatternSpec::Grid(id, rows) => {
                if width != 3 || height != 3 || grid.len() != 9 {
                    continue;
                }
                let mut dye_meta: Option<i16> = None;
                let mut ok = true;
                for (idx, slot) in grid.iter().enumerate() {
                    let row = idx / 3;
                    let col = idx % 3;
                    let expects_dye = rows[row].as_bytes()[col] != b' ';
                    match slot_item(slot) {
                        Some(stack) if stack.item_id != ITEM_ID_BANNER => {
                            if stack.item_id != ITEM_ID_DYE || !expects_dye {
                                ok = false;
                                break;
                            }
                            if let Some(prev) = dye_meta
                                && prev != stack.damage
                            {
                                ok = false;
                                break;
                            }
                            dye_meta = Some(stack.damage);
                        }
                        _ => {
                            if expects_dye {
                                ok = false;
                                break;
                            }
                        }
                    }
                }
                if ok {
                    matched_pattern_id = Some(id);
                    break;
                }
            }
        }
    }

    let pattern_id = matched_pattern_id?;
    let mut dye_color = 0i32;
    for slot in grid {
        if let Some(stack) = slot_item(slot)
            && stack.item_id == ITEM_ID_DYE
        {
            dye_color = i32::from(stack.damage);
            break;
        }
    }

    let mut out = src_banner.clone();
    out.count = 1;
    let root = out.nbt.get_or_insert_with(NbtCompound::new);
    let mut entry = NbtCompound::new();
    entry.set_string("Pattern", pattern_id);
    entry.set_int("Color", dye_color);

    if let Some(NbtTag::Compound(be)) = root.get_mut("BlockEntityTag") {
        match be.get_mut("Patterns") {
            Some(NbtTag::List(list)) => list.push(NbtTag::Compound(entry)),
            _ => be.set_list("Patterns", vec![NbtTag::Compound(entry)]),
        }
    } else {
        let mut be = NbtCompound::new();
        be.set_list("Patterns", vec![NbtTag::Compound(entry)]);
        root.set_compound("BlockEntityTag", be);
    }

    Some(out)
}

/// Evaluate all 8 vanilla 1.8.9 dynamic special crafting recipes (`RecipesArmorDyes`,
/// `RecipeFireworks`, `RecipesMapExtending`, `RecipeBookCloning`, `RecipesMapCloning`,
/// `RecipesBanners.RecipeDuplicatePattern`, `RecipesBanners.RecipeAddPattern`, `RecipeRepairItem`).
pub fn match_special_recipes(
    width: usize,
    height: usize,
    grid: &[Option<ItemStack>],
) -> Option<ItemStack> {
    if width == 0 || height == 0 || grid.len() != width.saturating_mul(height) {
        return None;
    }

    match_armor_dyes(grid)
        .or_else(|| match_fireworks(grid))
        .or_else(|| match_map_extending(width, height, grid))
        .or_else(|| match_book_cloning(grid))
        .or_else(|| match_map_cloning(grid))
        .or_else(|| match_banner_duplicate(grid))
        .or_else(|| match_banner_add_pattern(width, height, grid))
        .or_else(|| match_repair_item(grid))
}

/// Return the vanilla 1.8.9 furnace smelting output for `input`, matching
/// `net.minecraft.item.crafting.FurnaceRecipes.getSmeltingResult(ItemStack)` verbatim.
///
/// Returns `None` if `input` is empty or cannot be smelted.
pub fn smelting_result(input: &ItemStack) -> Option<ItemStack> {
    if input.is_empty() {
        return None;
    }

    match (input.item_id, input.damage) {
        // Ores -> ingots / gems / dust
        (15, _) => Some(ItemStack::new(265, 1, 0)),  // iron_ore -> iron_ingot
        (14, _) => Some(ItemStack::new(266, 1, 0)),  // gold_ore -> gold_ingot
        (56, _) => Some(ItemStack::new(264, 1, 0)),  // diamond_ore -> diamond
        (129, _) => Some(ItemStack::new(388, 1, 0)), // emerald_ore -> emerald
        (16, _) => Some(ItemStack::new(263, 1, 0)),  // coal_ore -> coal
        (73, _) => Some(ItemStack::new(331, 1, 0)),  // redstone_ore -> redstone
        (21, _) => Some(ItemStack::new(351, 1, 4)),  // lapis_ore -> lapis lazuli (dye dmg 4)
        (153, _) => Some(ItemStack::new(406, 1, 0)), // quartz_ore -> quartz

        // Blocks & raw materials
        (4, _) => Some(ItemStack::new(1, 1, 0)),     // cobblestone -> stone
        (12, _) => Some(ItemStack::new(20, 1, 0)),   // sand / red_sand -> glass
        (98, 0) => Some(ItemStack::new(98, 1, 2)),   // stonebrick (default) -> cracked stonebrick
        (337, _) => Some(ItemStack::new(336, 1, 0)), // clay_ball -> brick
        (82, _) => Some(ItemStack::new(172, 1, 0)),  // clay block -> hardened_clay
        (81, _) => Some(ItemStack::new(351, 1, 2)),  // cactus -> cactus green dye (dmg 2)
        (17, _) => Some(ItemStack::new(263, 1, 1)),  // log (oak/spruce/birch/jungle) -> charcoal
        (162, _) => Some(ItemStack::new(263, 1, 1)), // log2 (acacia/dark_oak) -> charcoal
        (87, _) => Some(ItemStack::new(405, 1, 0)),  // netherrack -> netherbrick item
        (19, 1) => Some(ItemStack::new(19, 1, 0)),   // wet sponge (19:1) -> dry sponge (19:0)

        // Raw meats, fish & potato -> cooked food
        (319, _) => Some(ItemStack::new(320, 1, 0)), // porkchop -> cooked_porkchop
        (363, _) => Some(ItemStack::new(364, 1, 0)), // beef -> cooked_beef
        (365, _) => Some(ItemStack::new(366, 1, 0)), // chicken -> cooked_chicken
        (411, _) => Some(ItemStack::new(412, 1, 0)), // rabbit -> cooked_rabbit
        (423, _) => Some(ItemStack::new(424, 1, 0)), // mutton -> cooked_mutton
        (392, _) => Some(ItemStack::new(393, 1, 0)), // potato -> baked_potato
        // Only Cod (0) and Salmon (1) can cook; Clownfish (2) and Pufferfish (3) cannot.
        (349, 0) => Some(ItemStack::new(350, 1, 0)), // raw cod -> cooked cod
        (349, 1) => Some(ItemStack::new(350, 1, 1)), // raw salmon -> cooked salmon

        _ => None,
    }
}

/// Return the vanilla 1.8.9 furnace smelting experience reward per output item,
/// matching `FurnaceRecipes.getSmeltingExperience(ItemStack)`.
pub fn smelting_experience(output: &ItemStack) -> f32 {
    if output.is_empty() {
        return 0.0;
    }

    match (output.item_id, output.damage) {
        (266, 0) | (264, 0) | (388, 0) => 1.0, // gold_ingot, diamond, emerald
        (265, 0) | (331, 0) => 0.7,            // iron_ingot, redstone
        (320, 0) | (364, 0) | (366, 0) | (412, 0) | (424, 0) | (393, 0) | (172, 0)
        | (350, 0) | (350, 1) => 0.35,         // cooked foods & hardened_clay
        (336, 0) => 0.3,                       // brick
        (351, 2) | (351, 4) | (406, 0) => 0.2, // green dye, lapis, quartz
        (263, 1) | (19, 0) => 0.15,            // charcoal, dry sponge
        (20, 0) | (1, 0) | (98, 2) | (405, 0) | (263, 0) => 0.1, // glass, stone, cracked brick, netherbrick, coal
        _ => 0.0,
    }
}

/// Return the vanilla 1.8.9 furnace fuel burn time in ticks for `item_id`, matching
/// `net.minecraft.tileentity.TileEntityFurnace.getItemBurnTime(ItemStack)` verbatim.
///
/// Returns `0` if `item_id` is not a furnace fuel.
#[inline]
pub const fn furnace_fuel_burn_time(item_id: i16) -> u16 {
    match item_id {
        // Blocks.wooden_slab (126) -> 150 ticks
        126 => 150,
        // Material.wood ItemBlocks -> 300 ticks:
        // planks (5), log (17), noteblock (25), bookshelf (47), oak_stairs (53), chest (54),
        // crafting_table (58), wooden_pressure_plate (72), jukebox (84), oak_fence (85),
        // trapdoor (96), brown/red_mushroom_block (99, 100), oak_fence_gate (107),
        // spruce/birch/jungle_stairs (134..=136), trapped_chest (146), daylight_detector (151),
        // log2 (162), acacia/dark_oak_stairs (163, 164), spruce..acacia fence gates & fences (183..=192),
        // banner (425, ItemBanner extends ItemBlock(Blocks.standing_banner) which is Material.wood)
        5 | 17 | 25 | 47 | 53 | 54 | 58 | 72 | 84 | 85 | 96 | 99 | 100 | 107 | 134..=136 | 146
        | 151 | 162 | 163 | 164 | 183..=192 | 425 => 300,
        // Blocks.coal_block (173) -> 16000 ticks
        173 => 16000,
        // Wooden tools / sword / hoe -> 200 ticks
        268 | 269 | 270 | 271 | 290 => 200,
        // Items.stick (280), Blocks.sapling (6) -> 100 ticks
        280 | 6 => 100,
        // Items.coal (263, both coal and charcoal) -> 1600 ticks
        263 => 1600,
        // Items.lava_bucket (327) -> 20000 ticks
        327 => 20000,
        // Items.blaze_rod (369) -> 2400 ticks
        369 => 2400,
        _ => 0,
    }
}

/// Return `true` if `stack` is a valid vanilla 1.8.9 furnace fuel (`TileEntityFurnace.isItemFuel`).
#[inline]
pub const fn is_furnace_fuel(stack: &ItemStack) -> bool {
    !stack.is_empty() && furnace_fuel_burn_time(stack.item_id) > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(item_id: i16) -> Option<ItemStack> {
        Some(ItemStack::new(item_id, 1, 0))
    }

    fn stack_dmg(item_id: i16, damage: i16) -> Option<ItemStack> {
        Some(ItemStack::new(item_id, 1, damage))
    }

    #[test]
    fn ingredient_matching_exact_and_wildcard() {
        let oak_plank = ItemStack::new(5, 64, 0);
        let dark_oak_plank = ItemStack::new(5, 1, 5);
        let empty = ItemStack::new(5, 0, 0);

        let exact_oak = Ingredient::exact(5, 0);
        assert!(exact_oak.matches(&oak_plank));
        assert!(!exact_oak.matches(&dark_oak_plank));
        assert!(!exact_oak.matches(&empty));

        let any_plank = Ingredient::any(5);
        assert!(any_plank.matches(&oak_plank));
        assert!(any_plank.matches(&dark_oak_plank));
        assert!(!any_plank.matches(&empty));

        let raw_wild = Ingredient::from_raw(5, WILDCARD_DAMAGE);
        assert_eq!(raw_wild.damage, None);
        assert!(raw_wild.matches(&dark_oak_plank));

        // Explicit Some(32767) also behaves as wildcard.
        let explicit_wild = Ingredient {
            item_id: 5,
            damage: Some(32767),
        };
        assert!(explicit_wild.matches(&dark_oak_plank));
    }

    #[test]
    fn shaped_2x2_and_3x3_shifted_matching() {
        let book = RecipeBook189::new();

        // All 6 log types -> 4 matching planks at every shifted position in 2×2 and 3×3
        let log_to_plank = [
            (17, 0, 0),
            (17, 1, 1),
            (17, 2, 2),
            (17, 3, 3),
            (162, 0, 4),
            (162, 1, 5),
        ];
        for (log_id, log_meta, plank_meta) in log_to_plank {
            for pos in 0..4 {
                let mut g2 = [None, None, None, None];
                g2[pos] = stack_dmg(log_id, log_meta);
                assert_eq!(
                    book.match_2x2(&g2),
                    Some(ItemStack::new(5, 4, plank_meta)),
                    "2x2 log {log_id}:{log_meta} at slot {pos}"
                );
            }
            for pos in 0..9 {
                let mut g3: [Option<ItemStack>; 9] = std::array::from_fn(|_| None);
                g3[pos] = stack_dmg(log_id, log_meta);
                assert_eq!(
                    book.match_3x3(&g3),
                    Some(ItemStack::new(5, 4, plank_meta)),
                    "3x3 log {log_id}:{log_meta} at slot {pos}"
                );
            }
        }

        // Sticks (1×2) shifted left/right in 2×2 with mixed wood plank subtypes (wildcard!)
        let sticks_left = [stack_dmg(5, 0), None, stack_dmg(5, 4), None];
        let sticks_right = [None, stack_dmg(5, 2), None, stack_dmg(5, 5)];
        assert_eq!(book.match_2x2(&sticks_left), Some(ItemStack::new(280, 4, 0)));
        assert_eq!(book.match_2x2(&sticks_right), Some(ItemStack::new(280, 4, 0)));

        // Crafting table (2×2) in 2×2 and shifted to bottom-right of 3×3 with mixed planks
        let table_2x2 = [
            stack_dmg(5, 0),
            stack_dmg(5, 1),
            stack_dmg(5, 2),
            stack_dmg(5, 3),
        ];
        assert_eq!(book.match_2x2(&table_2x2), Some(ItemStack::new(58, 1, 0)));

        let table_3x3_br = [
            None,
            None,
            None,
            None,
            stack_dmg(5, 4),
            stack_dmg(5, 5),
            None,
            stack_dmg(5, 0),
            stack_dmg(5, 1),
        ];
        assert_eq!(book.match_3x3(&table_3x3_br), Some(ItemStack::new(58, 1, 0)));

        // Extra stray item must prevent matching
        let mut table_with_extra = table_3x3_br;
        table_with_extra[0] = stack(280);
        assert_eq!(book.match_3x3(&table_with_extra), None);

        // Torches from coal (263:0) and charcoal (263:1) in 2×2
        let torch_coal = [stack_dmg(263, 0), None, stack(280), None];
        let torch_charcoal = [None, stack_dmg(263, 1), None, stack(280)];
        assert_eq!(book.match_2x2(&torch_coal), Some(ItemStack::new(50, 4, 0)));
        assert_eq!(
            book.match_2x2(&torch_charcoal),
            Some(ItemStack::new(50, 4, 0))
        );
    }

    #[test]
    fn shaped_mirrored_matching_axes_hoes_stairs_bow_fishing_rod_shears() {
        let book = RecipeBook189::new();

        // Diamond Axe: left-facing and mirrored right-facing, plus shifted right
        let axe_left = [
            stack(264), stack(264), None,
            stack(264), stack(280), None,
            None,       stack(280), None,
        ];
        let axe_mirrored = [
            stack(264), stack(264), None,
            stack(280), stack(264), None,
            stack(280), None,       None,
        ];
        let axe_mirrored_shifted = [
            None, stack(264), stack(264),
            None, stack(280), stack(264),
            None, stack(280), None,
        ];
        let expected_axe = Some(ItemStack::new(279, 1, 0));
        assert_eq!(book.match_3x3(&axe_left), expected_axe);
        assert_eq!(book.match_3x3(&axe_mirrored), expected_axe);
        assert_eq!(book.match_3x3(&axe_mirrored_shifted), expected_axe);

        // Cobblestone Stairs: normal and horizontally mirrored
        let stairs_left = [
            stack(4), None,     None,
            stack(4), stack(4), None,
            stack(4), stack(4), stack(4),
        ];
        let stairs_right = [
            None,     None,     stack(4),
            None,     stack(4), stack(4),
            stack(4), stack(4), stack(4),
        ];
        assert_eq!(book.match_3x3(&stairs_left), Some(ItemStack::new(67, 4, 0)));
        assert_eq!(book.match_3x3(&stairs_right), Some(ItemStack::new(67, 4, 0)));

        // Bow: normal and mirrored
        let bow_normal = [
            None,       stack(280), stack(287),
            stack(280), None,       stack(287),
            None,       stack(280), stack(287),
        ];
        let bow_mirrored = [
            stack(287), stack(280), None,
            stack(287), None,       stack(280),
            stack(287), stack(280), None,
        ];
        assert_eq!(book.match_3x3(&bow_normal), Some(ItemStack::new(261, 1, 0)));
        assert_eq!(book.match_3x3(&bow_mirrored), Some(ItemStack::new(261, 1, 0)));

        // Fishing rod: normal and mirrored
        let rod_normal = [
            None,       None,       stack(280),
            None,       stack(280), stack(287),
            stack(280), None,       stack(287),
        ];
        let rod_mirrored = [
            stack(280), None,       None,
            stack(287), stack(280), None,
            stack(287), None,       stack(280),
        ];
        assert_eq!(book.match_3x3(&rod_normal), Some(ItemStack::new(346, 1, 0)));
        assert_eq!(book.match_3x3(&rod_mirrored), Some(ItemStack::new(346, 1, 0)));

        // Shears in 2×2: both diagonals
        let shears_a = [None, stack(265), stack(265), None];
        let shears_b = [stack(265), None, None, stack(265)];
        assert_eq!(book.match_2x2(&shears_a), Some(ItemStack::new(359, 1, 0)));
        assert_eq!(book.match_2x2(&shears_b), Some(ItemStack::new(359, 1, 0)));
    }

    #[test]
    fn shapeless_recipes_any_order() {
        let book = RecipeBook189::new();

        // Flint & Steel in 2×2 (different orders)
        assert_eq!(
            book.match_2x2(&[stack(265), None, None, stack(318)]),
            Some(ItemStack::new(259, 1, 0))
        );
        assert_eq!(
            book.match_2x2(&[None, stack(318), stack(265), None]),
            Some(ItemStack::new(259, 1, 0))
        );

        // Book (3 paper + 1 leather) in 2×2 and 3×3
        assert_eq!(
            book.match_2x2(&[stack(339), stack(334), stack(339), stack(339)]),
            Some(ItemStack::new(340, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(334), None,       stack(339),
                None,       stack(339), None,
                stack(339), None,       None,
            ]),
            Some(ItemStack::new(340, 1, 0))
        );
        // Wrong count (only 2 paper + 1 leather) must not match
        assert_eq!(
            book.match_2x2(&[stack(339), stack(334), stack(339), None]),
            None
        );

        // Mushroom Stew (brown mushroom + red mushroom + bowl) in arbitrary slots
        assert_eq!(
            book.match_2x2(&[stack(281), stack(40), None, stack(39)]),
            Some(ItemStack::new(282, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                None,       None,      stack(39),
                None,       stack(281), None,
                stack(40),  None,      None,
            ]),
            Some(ItemStack::new(282, 1, 0))
        );
    }

    #[test]
    fn wildcard_vs_exact_wood_planks() {
        let book = RecipeBook189::new();

        // Chest accepts mixed wood planks (wildcard)
        let mixed_chest = [
            stack_dmg(5, 0), stack_dmg(5, 1), stack_dmg(5, 2),
            stack_dmg(5, 3), None,            stack_dmg(5, 4),
            stack_dmg(5, 5), stack_dmg(5, 0), stack_dmg(5, 2),
        ];
        assert_eq!(book.match_3x3(&mixed_chest), Some(ItemStack::new(54, 1, 0)));

        // Wooden Pickaxe accepts mixed planks (wildcard)
        let mixed_pick = [
            stack_dmg(5, 0), stack_dmg(5, 3), stack_dmg(5, 5),
            None,            stack(280),      None,
            None,            stack(280),      None,
        ];
        assert_eq!(book.match_3x3(&mixed_pick), Some(ItemStack::new(270, 1, 0)));

        // Doors, fences, fence gates, slabs, stairs require matching wood type
        let birch_door = [
            stack_dmg(5, 2), stack_dmg(5, 2), None,
            stack_dmg(5, 2), stack_dmg(5, 2), None,
            stack_dmg(5, 2), stack_dmg(5, 2), None,
        ];
        assert_eq!(book.match_3x3(&birch_door), Some(ItemStack::new(428, 3, 0)));

        let mixed_door = [
            stack_dmg(5, 0), stack_dmg(5, 2), None,
            stack_dmg(5, 2), stack_dmg(5, 2), None,
            stack_dmg(5, 2), stack_dmg(5, 2), None,
        ];
        assert_eq!(book.match_3x3(&mixed_door), None);

        // Dark Oak Fence (191) & Acacia Fence (192)
        let dark_oak_fence = [
            stack_dmg(5, 5), stack(280), stack_dmg(5, 5),
            stack_dmg(5, 5), stack(280), stack_dmg(5, 5),
            None,            None,       None,
        ];
        assert_eq!(
            book.match_3x3(&dark_oak_fence),
            Some(ItemStack::new(191, 3, 0))
        );
        let acacia_gate = [
            stack(280), stack_dmg(5, 4), stack(280),
            stack(280), stack_dmg(5, 4), stack(280),
            None,       None,            None,
        ];
        assert_eq!(
            book.match_3x3(&acacia_gate),
            Some(ItemStack::new(187, 1, 0))
        );
    }

    #[test]
    fn all_five_tool_and_sword_tiers() {
        let book = RecipeBook189::new();
        let tiers = [
            (stack_dmg(5, 3), 268, 270, 271, 269, 290), // Wood (jungle planks)
            (stack(4), 272, 274, 275, 273, 291),        // Stone
            (stack(265), 267, 257, 258, 256, 292),      // Iron
            (stack(266), 283, 285, 286, 284, 294),      // Gold
            (stack(264), 276, 278, 279, 277, 293),      // Diamond
        ];

        for (mat, sword, pick, axe, shovel, hoe) in tiers {
            assert_eq!(
                book.match_3x3(&[
                    None, mat.clone(), None,
                    None, mat.clone(), None,
                    None, stack(280),  None,
                ]),
                Some(ItemStack::new(sword, 1, 0))
            );
            assert_eq!(
                book.match_3x3(&[
                    mat.clone(), mat.clone(), mat.clone(),
                    None,        stack(280),  None,
                    None,        stack(280),  None,
                ]),
                Some(ItemStack::new(pick, 1, 0))
            );
            assert_eq!(
                book.match_3x3(&[
                    mat.clone(), mat.clone(), None,
                    mat.clone(), stack(280),  None,
                    None,        stack(280),  None,
                ]),
                Some(ItemStack::new(axe, 1, 0))
            );
            assert_eq!(
                book.match_3x3(&[
                    None, mat.clone(), None,
                    None, stack(280),  None,
                    None, stack(280),  None,
                ]),
                Some(ItemStack::new(shovel, 1, 0))
            );
            assert_eq!(
                book.match_3x3(&[
                    mat.clone(), mat.clone(), None,
                    None,        stack(280),  None,
                    None,        stack(280),  None,
                ]),
                Some(ItemStack::new(hoe, 1, 0))
            );
        }
    }

    #[test]
    fn all_four_armor_tiers() {
        let book = RecipeBook189::new();
        let tiers = [
            (334, 298, 299, 300, 301), // Leather
            (265, 306, 307, 308, 309), // Iron
            (266, 314, 315, 316, 317), // Gold
            (264, 310, 311, 312, 313), // Diamond
        ];

        for (mat_id, helm, chest, legs, boots) in tiers {
            let m = stack(mat_id);
            // Helmet (bottom-shifted too)
            assert_eq!(
                book.match_3x3(&[
                    None,      None, None,
                    m.clone(), m.clone(), m.clone(),
                    m.clone(), None, m.clone(),
                ]),
                Some(ItemStack::new(helm, 1, 0))
            );
            // Chestplate
            assert_eq!(
                book.match_3x3(&[
                    m.clone(), None,      m.clone(),
                    m.clone(), m.clone(), m.clone(),
                    m.clone(), m.clone(), m.clone(),
                ]),
                Some(ItemStack::new(chest, 1, 0))
            );
            // Leggings
            assert_eq!(
                book.match_3x3(&[
                    m.clone(), m.clone(), m.clone(),
                    m.clone(), None,      m.clone(),
                    m.clone(), None,      m.clone(),
                ]),
                Some(ItemStack::new(legs, 1, 0))
            );
            // Boots
            assert_eq!(
                book.match_3x3(&[
                    m.clone(), None, m.clone(),
                    m.clone(), None, m.clone(),
                    None,      None, None,
                ]),
                Some(ItemStack::new(boots, 1, 0))
            );
        }
    }

    #[test]
    fn storage_blocks_and_special_recipes() {
        let book = RecipeBook189::new();

        // Reversible 3×3 storage blocks
        let reversible = [
            (173, 263, 0), // Coal block <-> coal
            (42, 265, 0),  // Iron block <-> iron ingot
            (41, 266, 0),  // Gold block <-> gold ingot
            (57, 264, 0),  // Diamond block <-> diamond
            (133, 388, 0), // Emerald block <-> emerald
            (152, 331, 0), // Redstone block <-> redstone
            (22, 351, 4),  // Lapis block <-> lapis lazuli
            (170, 296, 0), // Hay bale <-> wheat
            (165, 341, 0), // Slime block <-> slimeball
        ];
        for (block_id, item_id, item_dmg) in reversible {
            let full: [Option<ItemStack>; 9] =
                std::array::from_fn(|_| stack_dmg(item_id, item_dmg));
            assert_eq!(book.match_3x3(&full), Some(ItemStack::new(block_id, 1, 0)));

            let unpack = [stack(block_id), None, None, None];
            assert_eq!(
                book.match_2x2(&unpack),
                Some(ItemStack::new(item_id, 9, item_dmg))
            );
        }
        // Charcoal (263:1) must NOT craft a coal block!
        let charcoal_full: [Option<ItemStack>; 9] = std::array::from_fn(|_| stack_dmg(263, 1));
        assert_eq!(book.match_3x3(&charcoal_full), None);

        // 2×2 storage blocks: Glowstone, Snow, Brick, Quartz
        assert_eq!(
            book.match_2x2(&[stack(348), stack(348), stack(348), stack(348)]),
            Some(ItemStack::new(89, 1, 0))
        );
        assert_eq!(
            book.match_2x2(&[stack(332), stack(332), stack(332), stack(332)]),
            Some(ItemStack::new(80, 1, 0))
        );
        assert_eq!(
            book.match_2x2(&[stack(336), stack(336), stack(336), stack(336)]),
            Some(ItemStack::new(45, 1, 0))
        );
        assert_eq!(
            book.match_2x2(&[stack(406), stack(406), stack(406), stack(406)]),
            Some(ItemStack::new(155, 1, 0))
        );

        // Enchanting Table, Anvil, Brewing Stand, Beacon, Ender Chest, Golden Apple, Cake, Cookie
        assert_eq!(
            book.match_3x3(&[
                None,      stack(340), None,
                stack(264), stack(49), stack(264),
                stack(49), stack(49),  stack(49),
            ]),
            Some(ItemStack::new(116, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(42),  stack(42),  stack(42),
                None,       stack(265), None,
                stack(265), stack(265), stack(265),
            ]),
            Some(ItemStack::new(145, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                None,     stack(369), None,
                stack(4), stack(4),   stack(4),
                None,     None,       None,
            ]),
            Some(ItemStack::new(379, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(20), stack(20),  stack(20),
                stack(20), stack(399), stack(20),
                stack(49), stack(49),  stack(49),
            ]),
            Some(ItemStack::new(138, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(49), stack(49),  stack(49),
                stack(49), stack(381), stack(49),
                stack(49), stack(49),  stack(49),
            ]),
            Some(ItemStack::new(130, 1, 0))
        );
        // Regular Golden Apple & Enchanted (Notch) Golden Apple
        assert_eq!(
            book.match_3x3(&[
                stack(266), stack(266), stack(266),
                stack(266), stack(260), stack(266),
                stack(266), stack(266), stack(266),
            ]),
            Some(ItemStack::new(322, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(41), stack(41),  stack(41),
                stack(41), stack(260), stack(41),
                stack(41), stack(41),  stack(41),
            ]),
            Some(ItemStack::new(322, 1, 1))
        );
        // Cake & Cookie
        assert_eq!(
            book.match_3x3(&[
                stack(335), stack(335), stack(335),
                stack(353), stack(344), stack(353),
                stack(296), stack(296), stack(296),
            ]),
            Some(ItemStack::new(354, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                None,       None,            None,
                stack(296), stack_dmg(351, 3), stack(296),
                None,       None,            None,
            ]),
            Some(ItemStack::new(357, 8, 0))
        );
        // Arrows (4), TNT, Bookshelf, Bed, Iron Bars (16), Glass Panes (16), Cobble Wall (6)
        assert_eq!(
            book.match_3x3(&[
                None, stack(318), None,
                None, stack(280), None,
                None, stack(288), None,
            ]),
            Some(ItemStack::new(262, 4, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(289), stack_dmg(12, 1), stack(289),
                stack(12),  stack(289),       stack(12),
                stack(289), stack(12),        stack(289),
            ]),
            Some(ItemStack::new(46, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack_dmg(35, 14), stack_dmg(35, 0), stack_dmg(35, 11),
                stack_dmg(5, 0),   stack_dmg(5, 2),  stack_dmg(5, 5),
                None,              None,             None,
            ]),
            Some(ItemStack::new(355, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(265), stack(265), stack(265),
                stack(265), stack(265), stack(265),
                None,       None,       None,
            ]),
            Some(ItemStack::new(101, 16, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(20), stack(20), stack(20),
                stack(20), stack(20), stack(20),
                None,      None,      None,
            ]),
            Some(ItemStack::new(102, 16, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(4), stack(4), stack(4),
                stack(4), stack(4), stack(4),
                None,     None,     None,
            ]),
            Some(ItemStack::new(139, 6, 0))
        );
    }

    #[test]
    fn furnace_smelting_all_vanilla_189_recipes() {
        // Ores -> ingots / gems / dust
        assert_eq!(
            smelting_result(&ItemStack::new(15, 1, 0)),
            Some(ItemStack::new(265, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(14, 1, 0)),
            Some(ItemStack::new(266, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(56, 1, 0)),
            Some(ItemStack::new(264, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(129, 1, 0)),
            Some(ItemStack::new(388, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(16, 1, 0)),
            Some(ItemStack::new(263, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(73, 1, 0)),
            Some(ItemStack::new(331, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(21, 1, 0)),
            Some(ItemStack::new(351, 1, 4))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(153, 1, 0)),
            Some(ItemStack::new(406, 1, 0))
        );

        // Blocks & materials
        assert_eq!(
            smelting_result(&ItemStack::new(4, 1, 0)),
            Some(ItemStack::new(1, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(12, 1, 0)),
            Some(ItemStack::new(20, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(12, 1, 1)), // red sand -> glass
            Some(ItemStack::new(20, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(337, 1, 0)),
            Some(ItemStack::new(336, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(82, 1, 0)),
            Some(ItemStack::new(172, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(98, 1, 0)), // stonebrick -> cracked
            Some(ItemStack::new(98, 1, 2))
        );
        assert_eq!(smelting_result(&ItemStack::new(98, 1, 1)), None); // mossy cannot smelt
        assert_eq!(
            smelting_result(&ItemStack::new(17, 1, 2)), // birch log -> charcoal
            Some(ItemStack::new(263, 1, 1))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(162, 1, 1)), // dark oak log -> charcoal
            Some(ItemStack::new(263, 1, 1))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(19, 1, 1)), // wet sponge -> dry sponge
            Some(ItemStack::new(19, 1, 0))
        );
        assert_eq!(smelting_result(&ItemStack::new(19, 1, 0)), None); // dry sponge cannot smelt
        assert_eq!(
            smelting_result(&ItemStack::new(87, 1, 0)), // netherrack -> nether brick
            Some(ItemStack::new(405, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(81, 1, 0)), // cactus -> green dye (351:2)
            Some(ItemStack::new(351, 1, 2))
        );

        // Raw meats, fish & potato
        assert_eq!(
            smelting_result(&ItemStack::new(319, 1, 0)),
            Some(ItemStack::new(320, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(363, 1, 0)),
            Some(ItemStack::new(364, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(365, 1, 0)),
            Some(ItemStack::new(366, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(411, 1, 0)),
            Some(ItemStack::new(412, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(423, 1, 0)),
            Some(ItemStack::new(424, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(392, 1, 0)),
            Some(ItemStack::new(393, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(349, 1, 0)), // cod
            Some(ItemStack::new(350, 1, 0))
        );
        assert_eq!(
            smelting_result(&ItemStack::new(349, 1, 1)), // salmon
            Some(ItemStack::new(350, 1, 1))
        );
        assert_eq!(smelting_result(&ItemStack::new(349, 1, 2)), None); // clownfish
        assert_eq!(smelting_result(&ItemStack::new(349, 1, 3)), None); // pufferfish

        // Empty or non-smeltable inputs
        assert_eq!(smelting_result(&ItemStack::new(15, 0, 0)), None);
        assert_eq!(smelting_result(&ItemStack::new(3, 1, 0)), None); // dirt

        // Experience spot checks
        assert_eq!(smelting_experience(&ItemStack::new(265, 1, 0)), 0.7);
        assert_eq!(smelting_experience(&ItemStack::new(266, 1, 0)), 1.0);
        assert_eq!(smelting_experience(&ItemStack::new(320, 1, 0)), 0.35);
        assert_eq!(smelting_experience(&ItemStack::new(263, 1, 1)), 0.15);
    }

    #[test]
    fn handles_invalid_and_empty_grids_cleanly() {
        let book = RecipeBook189::new();
        assert_eq!(book.match_grid(0, 0, &[]), None);
        assert_eq!(book.match_grid(2, 2, &[None, None, None]), None);
        assert_eq!(book.match_2x2(&[None, None, None, None]), None);
        assert_eq!(
            book.match_2x2(&[Some(ItemStack::new(17, 0, 0)), None, None, None]),
            None
        );
    }

    #[test]
    fn core_utility_blocks_slabs_stairs_and_items() {
        let book = RecipeBook189::new();

        // Furnace
        assert_eq!(
            book.match_3x3(&[
                stack(4), stack(4), stack(4),
                stack(4), None,     stack(4),
                stack(4), stack(4), stack(4),
            ]),
            Some(ItemStack::new(61, 1, 0))
        );
        // Ladders (3)
        assert_eq!(
            book.match_3x3(&[
                stack(280), None,       stack(280),
                stack(280), stack(280), stack(280),
                stack(280), None,       stack(280),
            ]),
            Some(ItemStack::new(65, 3, 0))
        );
        // Wooden trapdoor (2) & Iron trapdoor (1)
        assert_eq!(
            book.match_3x3(&[
                stack_dmg(5, 0), stack_dmg(5, 3), stack_dmg(5, 5),
                stack_dmg(5, 1), stack_dmg(5, 2), stack_dmg(5, 4),
                None,            None,            None,
            ]),
            Some(ItemStack::new(96, 2, 0))
        );
        assert_eq!(
            book.match_2x2(&[stack(265), stack(265), stack(265), stack(265)]),
            Some(ItemStack::new(167, 1, 0))
        );
        // Boat (1), Signs (3), Bowls (4), Bookshelf (1)
        assert_eq!(
            book.match_3x3(&[
                stack_dmg(5, 1), None,            stack_dmg(5, 2),
                stack_dmg(5, 3), stack_dmg(5, 4), stack_dmg(5, 5),
                None,            None,            None,
            ]),
            Some(ItemStack::new(333, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack_dmg(5, 0), stack_dmg(5, 0), stack_dmg(5, 0),
                stack_dmg(5, 1), stack_dmg(5, 1), stack_dmg(5, 1),
                None,            stack(280),      None,
            ]),
            Some(ItemStack::new(323, 3, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack_dmg(5, 2), None,            stack_dmg(5, 4),
                None,            stack_dmg(5, 5), None,
                None,            None,            None,
            ]),
            Some(ItemStack::new(281, 4, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack_dmg(5, 0), stack_dmg(5, 0), stack_dmg(5, 0),
                stack(340),      stack(340),      stack(340),
                stack_dmg(5, 3), stack_dmg(5, 3), stack_dmg(5, 3),
            ]),
            Some(ItemStack::new(47, 1, 0))
        );
        // Slabs (6): stone (44:0), cobblestone (44:3), spruce wooden slab (126:1)
        assert_eq!(
            book.match_3x3(&[
                None,     None,     None,
                None,     None,     None,
                stack(1), stack(1), stack(1),
            ]),
            Some(ItemStack::new(44, 6, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(4), stack(4), stack(4),
                None,     None,     None,
                None,     None,     None,
            ]),
            Some(ItemStack::new(44, 6, 3))
        );
        assert_eq!(
            book.match_3x3(&[
                None,            None,            None,
                stack_dmg(5, 1), stack_dmg(5, 1), stack_dmg(5, 1),
                None,            None,            None,
            ]),
            Some(ItemStack::new(126, 6, 1))
        );
        // Bucket, Compass, Clock, Bread, Paper (3), Mossy Cobble Wall (6), Iron Door (3)
        assert_eq!(
            book.match_3x3(&[
                stack(265), None,       stack(265),
                None,       stack(265), None,
                None,       None,       None,
            ]),
            Some(ItemStack::new(325, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                None,       stack(265), None,
                stack(265), stack(331), stack(265),
                None,       stack(265), None,
            ]),
            Some(ItemStack::new(345, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                None,       stack(266), None,
                stack(266), stack(331), stack(266),
                None,       stack(266), None,
            ]),
            Some(ItemStack::new(347, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(296), stack(296), stack(296),
                None,       None,       None,
                None,       None,       None,
            ]),
            Some(ItemStack::new(297, 1, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                None,       None,       None,
                stack(338), stack(338), stack(338),
                None,       None,       None,
            ]),
            Some(ItemStack::new(339, 3, 0))
        );
        assert_eq!(
            book.match_3x3(&[
                stack(48), stack(48), stack(48),
                stack(48), stack(48), stack(48),
                None,      None,      None,
            ]),
            Some(ItemStack::new(139, 6, 1))
        );
        assert_eq!(
            book.match_3x3(&[
                None, stack(265), stack(265),
                None, stack(265), stack(265),
                None, stack(265), stack(265),
            ]),
            Some(ItemStack::new(330, 3, 0))
        );
    }

    #[test]
    fn crafting_container_items_and_furnace_fuels_match_vanilla_189() {
        // Milk, water, and lava buckets leave an empty bucket (325) behind when crafted.
        assert_eq!(crafting_container_item(ITEM_ID_MILK_BUCKET), Some(ItemStack::new(325, 1, 0)));
        assert_eq!(crafting_container_item(ITEM_ID_WATER_BUCKET), Some(ItemStack::new(325, 1, 0)));
        assert_eq!(crafting_container_item(ITEM_ID_LAVA_BUCKET), Some(ItemStack::new(325, 1, 0)));
        assert_eq!(crafting_container_item(ITEM_ID_BUCKET), None);
        assert_eq!(crafting_container_item(296), None); // wheat

        // Vanilla 1.8.9 TileEntityFurnace.getItemBurnTime exact ticks
        assert_eq!(furnace_fuel_burn_time(126), 150);   // wooden_slab
        assert_eq!(furnace_fuel_burn_time(5), 300);     // planks
        assert_eq!(furnace_fuel_burn_time(17), 300);    // log
        assert_eq!(furnace_fuel_burn_time(162), 300);   // log2
        assert_eq!(furnace_fuel_burn_time(58), 300);    // crafting_table
        assert_eq!(furnace_fuel_burn_time(173), 16000); // coal_block
        assert_eq!(furnace_fuel_burn_time(270), 200);   // wooden_pickaxe
        assert_eq!(furnace_fuel_burn_time(280), 100);   // stick
        assert_eq!(furnace_fuel_burn_time(6), 100);     // sapling
        assert_eq!(furnace_fuel_burn_time(263), 1600);  // coal / charcoal
        assert_eq!(furnace_fuel_burn_time(327), 20000); // lava_bucket
        assert_eq!(furnace_fuel_burn_time(369), 2400);  // blaze_rod
        assert_eq!(furnace_fuel_burn_time(4), 0);       // cobblestone
        assert_eq!(furnace_fuel_burn_time(325), 0);     // empty bucket is NOT fuel

        assert!(is_furnace_fuel(&ItemStack::new(263, 1, 0)));
        assert!(is_furnace_fuel(&ItemStack::new(263, 1, 1)));
        assert!(!is_furnace_fuel(&ItemStack::new(263, 0, 0)));
        assert!(!is_furnace_fuel(&ItemStack::new(325, 1, 0)));
    }

    #[test]
    fn special_recipe_repair_item_durability_bonus_and_enchant_stripping() {
        let book = RecipeBook189::new();

        // Verify exact 1.8.9 durability table spot checks across tools, armor, and utility items
        assert_eq!(item_max_durability(268), Some(59));   // wooden_sword
        assert_eq!(item_max_durability(274), Some(131));  // stone_pickaxe
        assert_eq!(item_max_durability(257), Some(250));  // iron_pickaxe
        assert_eq!(item_max_durability(276), Some(1561)); // diamond_sword
        assert_eq!(item_max_durability(285), Some(32));   // golden_pickaxe
        assert_eq!(item_max_durability(259), Some(64));   // flint_and_steel
        assert_eq!(item_max_durability(261), Some(384));  // bow
        assert_eq!(item_max_durability(346), Some(64));   // fishing_rod
        assert_eq!(item_max_durability(359), Some(238));  // shears
        assert_eq!(item_max_durability(398), Some(25));   // carrot_on_a_stick
        assert_eq!(item_max_durability(298), Some(55));   // leather_helmet
        assert_eq!(item_max_durability(303), Some(240));  // chainmail_chestplate
        assert_eq!(item_max_durability(308), Some(225));  // iron_leggings
        assert_eq!(item_max_durability(311), Some(528));  // diamond_chestplate
        assert_eq!(item_max_durability(317), Some(91));   // golden_boots
        assert_eq!(item_max_durability(264), None);       // diamond is not damageable

        // Two damaged iron pickaxes (max_dur = 250):
        // rem_a = 250 - 200 = 50, rem_b = 250 - 150 = 100, bonus = 250 * 5 / 100 = 12
        // combined = 162 -> damage = 250 - 162 = 88
        let mut sharp = NbtCompound::new();
        sharp.set_short("id", 32); // Efficiency
        sharp.set_short("lvl", 4);
        let mut ench_nbt = NbtCompound::new();
        ench_nbt.set_list("ench", vec![NbtTag::Compound(sharp)]);
        let ench_pick = Some(ItemStack::with_nbt(257, 1, 200, ench_nbt));
        let plain_pick = Some(ItemStack::new(257, 1, 150));

        let repaired = book
            .match_2x2(&[ench_pick, None, None, plain_pick])
            .expect("repair iron pickaxes");
        assert_eq!(repaired, ItemStack::new(257, 1, 88));
        assert_eq!(repaired.nbt, None, "repair must strip enchantments/NBT");

        // Clamps to damage = 0 when combined remaining + 5% bonus exceeds max durability
        let bow_a = Some(ItemStack::new(261, 1, 100)); // rem 284
        let bow_b = Some(ItemStack::new(261, 1, 100)); // rem 284
        let repaired_bow = book.match_2x2(&[bow_a, bow_b, None, None]).unwrap();
        assert_eq!(repaired_bow, ItemStack::new(261, 1, 0));

        // Diamond chestplate repair (max_dur = 528, bonus = 26)
        // rem_a = 528 - 400 = 128, rem_b = 528 - 428 = 100 -> combined = 254 -> damage = 274
        let armor_repaired = book
            .match_2x2(&[stack_dmg(311, 400), stack_dmg(311, 428), None, None])
            .unwrap();
        assert_eq!(armor_repaired, ItemStack::new(311, 1, 274));

        // Rejects mismatched items, 3 items, stack_size > 1, or non-damageable items
        assert_eq!(book.match_2x2(&[stack_dmg(257, 10), stack_dmg(258, 10), None, None]), None);
        assert_eq!(
            book.match_2x2(&[stack_dmg(257, 10), stack_dmg(257, 10), stack_dmg(257, 10), None]),
            None
        );
        assert_eq!(
            book.match_2x2(&[Some(ItemStack::new(257, 2, 10)), stack_dmg(257, 10), None, None]),
            None
        );
        assert_eq!(book.match_2x2(&[stack(264), stack(264), None, None]), None);
    }

    #[test]
    fn special_recipe_book_cloning_generations_and_nbt_preservation() {
        let book = RecipeBook189::new();

        let mut book_nbt = NbtCompound::new();
        book_nbt.set_string("title", "Valkyria Guide");
        book_nbt.set_string("author", "Notch");
        book_nbt.set_list(
            "pages",
            vec![
                NbtTag::String("Page 1".to_owned()),
                NbtTag::String("Page 2".to_owned()),
            ],
        );
        // Original (generation 0)
        book_nbt.set_int("generation", 0);

        let orig = Some(ItemStack::with_nbt(387, 1, 0, book_nbt.clone()));

        // 1 Written Book + 3 Book and Quill -> 3 copies with generation = 1
        let cloned_gen1 = book
            .match_3x3(&[
                orig.clone(), stack(386), stack(386),
                stack(386),   None,       None,
                None,         None,       None,
            ])
            .expect("clone generation 0 book");
        assert_eq!(cloned_gen1.item_id, 387);
        assert_eq!(cloned_gen1.count, 3);
        let nbt1 = cloned_gen1.nbt.as_ref().expect("cloned book NBT");
        assert_eq!(nbt1.get_int("generation"), Some(1));
        assert_eq!(nbt1.get_string("title"), Some("Valkyria Guide"));
        assert_eq!(nbt1.get_string("author"), Some("Notch"));
        assert_eq!(
            nbt1.get_list("pages"),
            Some(
                &[
                    NbtTag::String("Page 1".to_owned()),
                    NbtTag::String("Page 2".to_owned()),
                ][..]
            )
        );

        // Clone generation 1 book + 1 Book and Quill -> 1 copy with generation = 2
        let mut gen1_stack = cloned_gen1.clone();
        gen1_stack.count = 1;
        let cloned_gen2 = book
            .match_2x2(&[Some(gen1_stack), stack(386), None, None])
            .expect("clone generation 1 book");
        assert_eq!(cloned_gen2.count, 1);
        assert_eq!(cloned_gen2.nbt.as_ref().unwrap().get_int("generation"), Some(2));

        // Generation 2 ("Copy of a copy") MUST NOT be cloneable (RecipeBookCloning.java:62)
        assert_eq!(book.match_2x2(&[Some(cloned_gen2), stack(386), None, None]), None);

        // 2 Written Books or missing Book and Quill must not match
        assert_eq!(book.match_2x2(&[orig.clone(), orig.clone(), stack(386), None]), None);
        assert_eq!(book.match_2x2(&[orig, None, None, None]), None);
    }

    #[test]
    fn special_recipe_map_cloning_and_map_extending() {
        let book = RecipeBook189::new();

        // Map Cloning: 1 Filled Map (358:42) + 3 Empty Maps (395) -> 4 Filled Maps (358:42)
        let mut display = NbtCompound::new();
        display.set_string("Name", "Spawn Map");
        let mut map_nbt = NbtCompound::new();
        map_nbt.set_compound("display", display);
        let filled = Some(ItemStack::with_nbt(358, 1, 42, map_nbt));

        let cloned_maps = book
            .match_3x3(&[
                filled.clone(), stack(395), None,
                stack(395),     stack(395), None,
                None,           None,       None,
            ])
            .expect("map cloning");
        assert_eq!(cloned_maps.item_id, 358);
        assert_eq!(cloned_maps.count, 4);
        assert_eq!(cloned_maps.damage, 42);
        assert_eq!(cloned_maps.display_name(), Some("Spawn Map"));

        // Max 8 empty maps -> 9 filled maps
        let mut full_clone_grid: [Option<ItemStack>; 9] = std::array::from_fn(|_| stack(395));
        full_clone_grid[4] = stack_dmg(358, 7);
        let cloned_9 = book.match_3x3(&full_clone_grid).unwrap();
        assert_eq!(cloned_9, ItemStack::new(358, 9, 7));

        // Rejects 2 filled maps or 0 empty maps
        assert_eq!(book.match_2x2(&[stack_dmg(358, 1), stack_dmg(358, 1), stack(395), None]), None);
        assert_eq!(book.match_2x2(&[stack_dmg(358, 1), None, None, None]), None);

        // Map Extending: 8 Paper (339) around 1 Filled Map (358:19) in exact 3×3 grid
        let extend_grid = [
            stack(339), stack(339),        stack(339),
            stack(339), stack_dmg(358, 19), stack(339),
            stack(339), stack(339),        stack(339),
        ];
        let extended = book.match_3x3(&extend_grid).expect("map extending");
        assert_eq!(extended.item_id, 358);
        assert_eq!(extended.count, 1);
        assert_eq!(extended.damage, 19);
        assert_eq!(
            extended.nbt.as_ref().and_then(|n| n.get_byte("map_is_scaling")),
            Some(1i8)
        );

        // Map extending must fail if missing any paper or map is not in center
        let mut bad_extend = extend_grid;
        bad_extend[0] = None;
        assert_eq!(book.match_3x3(&bad_extend), None);
    }

    #[test]
    fn special_recipe_fireworks_star_fade_and_rocket() {
        let book = RecipeBook189::new();

        // 1. Firework Star (402): 1 Gunpowder + Red (1) & Blue (4) Dye + Star shape (Gold Nugget 371)
        //    + Diamond (Trail) + Glowstone Dust (Flicker)
        let star_grid = [
            stack(289),      stack_dmg(351, 1), stack_dmg(351, 4),
            stack(371),      stack(264),        stack(348),
            None,            None,              None,
        ];
        let star = book.match_3x3(&star_grid).expect("firework star");
        assert_eq!(star.item_id, 402);
        assert_eq!(star.count, 1);
        let exp = star
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("Explosion"))
            .expect("Explosion compound");
        assert_eq!(exp.get_byte("Type"), Some(2)); // Star
        assert_eq!(exp.get_byte("Trail"), Some(1));
        assert_eq!(exp.get_byte("Flicker"), Some(1));
        assert_eq!(
            exp.get_int_array("Colors"),
            Some(&[DYE_COLORS_189[1], DYE_COLORS_189[4]][..])
        );

        // Verify all 5 firework shapes: default(0), Fire Charge(1), Gold Nugget(2), Skull(3), Feather(4)
        let shape_cases = [
            (None, 0i8),
            (stack(385), 1i8),
            (stack(371), 2i8),
            (stack_dmg(397, 4), 3i8), // Creeper head (397:4)
            (stack(288), 4i8),
        ];
        for (mod_item, expected_type) in shape_cases {
            let s = book
                .match_2x2(&[stack(289), stack_dmg(351, 15), mod_item, None])
                .expect("shape star");
            let e = s.nbt.as_ref().unwrap().get_compound("Explosion").unwrap();
            assert_eq!(e.get_byte("Type"), Some(expected_type));
            assert_eq!(e.get_byte("Trail"), None);
            assert_eq!(e.get_byte("Flicker"), None);
        }

        // Multiple shape modifiers must fail
        assert_eq!(
            book.match_2x2(&[stack(289), stack_dmg(351, 1), stack(385), stack(288)]),
            None
        );

        // 2. Firework Star Fade (402): existing Firework Star + Yellow (11) & White (15) Dye
        let faded_star = book
            .match_2x2(&[Some(star.clone()), stack_dmg(351, 11), stack_dmg(351, 15), None])
            .expect("firework star fade");
        assert_eq!(faded_star.item_id, 402);
        assert_eq!(faded_star.count, 1);
        let faded_exp = faded_star.nbt.as_ref().unwrap().get_compound("Explosion").unwrap();
        assert_eq!(faded_exp.get_byte("Type"), Some(2));
        assert_eq!(
            faded_exp.get_int_array("Colors"),
            Some(&[DYE_COLORS_189[1], DYE_COLORS_189[4]][..])
        );
        assert_eq!(
            faded_exp.get_int_array("FadeColors"),
            Some(&[DYE_COLORS_189[11], DYE_COLORS_189[15]][..])
        );

        // Fade fails if star has no Explosion NBT
        assert_eq!(
            book.match_2x2(&[stack(402), stack_dmg(351, 1), None, None]),
            None
        );

        // 3. Firework Rocket (401): 1 Paper + 3 Gunpowder + 2 Firework Stars -> 1 rocket, Flight=3
        //    (RecipeFireworks.java lines 61-78: count is 1 in vanilla 1.8.9!)
        let rocket_grid = [
            stack(339),        stack(289),              stack(289),
            stack(289),        Some(star.clone()),      Some(faded_star.clone()),
            None,              None,                    None,
        ];
        let rocket = book.match_3x3(&rocket_grid).expect("firework rocket");
        assert_eq!(rocket.item_id, 401);
        assert_eq!(rocket.count, 1);
        let fw = rocket
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("Fireworks"))
            .expect("Fireworks compound");
        assert_eq!(fw.get_byte("Flight"), Some(3));
        let explosions = fw.get_list("Explosions").expect("Explosions list");
        assert_eq!(explosions.len(), 2);
        assert_eq!(
            explosions[0],
            NbtTag::Compound(star.nbt.as_ref().unwrap().get_compound("Explosion").unwrap().clone())
        );
        assert_eq!(
            explosions[1],
            NbtTag::Compound(faded_exp.clone())
        );

        // Plain rocket with 0 stars (1 Paper + 1 Gunpowder) -> 1 rocket, no NBT in vanilla 1.8.9
        // (RecipeFireworks.java:62 `if (var6 > 0)`)
        let plain_rocket = book
            .match_2x2(&[stack(339), stack(289), None, None])
            .expect("plain rocket");
        assert_eq!(plain_rocket, ItemStack::new(401, 1, 0));

        // 4 gunpowder must fail
        assert_eq!(
            book.match_3x3(&[
                stack(339), stack(289), stack(289),
                stack(289), stack(289), None,
                None,       None,       None,
            ]),
            None
        );
    }

    #[test]
    fn recipes_dyes_stained_blocks_carpet_flowers_and_chiseled_blocks() {
        let book = RecipeBook189::new();

        // Eye of Ender (381) = Ender Pearl (368) + Blaze Powder (377) shapeless; Blaze Rod -> 2 Blaze Powder
        assert_eq!(
            book.match_2x2(&[stack(369), None, None, None]),
            Some(ItemStack::new(377, 2, 0))
        );
        assert_eq!(
            book.match_2x2(&[stack(377), None, None, stack(368)]),
            Some(ItemStack::new(381, 1, 0))
        );

        // Dyed Wool: White Wool (35:0) + Red Dye (351:1) -> Red Wool (35:14)
        assert_eq!(
            book.match_2x2(&[stack_dmg(35, 0), stack_dmg(351, 1), None, None]),
            Some(ItemStack::new(35, 1, 14))
        );
        // Non-white wool cannot be re-dyed in 1.8.9
        assert_eq!(
            book.match_2x2(&[stack_dmg(35, 14), stack_dmg(351, 4), None, None]),
            None
        );

        // Stained Hardened Clay (8): 8 Hardened Clay (172) + Lapis (351:4) -> Blue Clay (159:11)
        assert_eq!(
            book.match_3x3(&[
                stack(172), stack(172),        stack(172),
                stack(172), stack_dmg(351, 4), stack(172),
                stack(172), stack(172),        stack(172),
            ]),
            Some(ItemStack::new(159, 8, 11))
        );

        // Stained Glass (8) & Stained Glass Panes (16)
        assert_eq!(
            book.match_3x3(&[
                stack(20), stack(20),         stack(20),
                stack(20), stack_dmg(351, 1), stack(20),
                stack(20), stack(20),         stack(20),
            ]),
            Some(ItemStack::new(95, 8, 14))
        );
        assert_eq!(
            book.match_3x3(&[
                stack_dmg(95, 14), stack_dmg(95, 14), stack_dmg(95, 14),
                stack_dmg(95, 14), stack_dmg(95, 14), stack_dmg(95, 14),
                None,              None,              None,
            ]),
            Some(ItemStack::new(160, 16, 14))
        );

        // Carpet (3): 2 Blue Wool (35:11) -> 3 Blue Carpet (171:11)
        assert_eq!(
            book.match_2x2(&[stack_dmg(35, 11), stack_dmg(35, 11), None, None]),
            Some(ItemStack::new(171, 3, 11))
        );

        // Flowers -> Dyes & Dye Mixing
        assert_eq!(
            book.match_2x2(&[stack_dmg(37, 0), None, None, None]),
            Some(ItemStack::new(351, 1, 11))
        ); // Dandelion -> Yellow
        assert_eq!(
            book.match_2x2(&[stack_dmg(38, 1), None, None, None]),
            Some(ItemStack::new(351, 1, 12))
        ); // Blue Orchid -> Light Blue
        assert_eq!(
            book.match_2x2(&[stack_dmg(175, 4), None, None, None]),
            Some(ItemStack::new(351, 2, 1))
        ); // Rose Bush -> 2 Red
        assert_eq!(
            book.match_2x2(&[stack_dmg(351, 1), stack_dmg(351, 4), None, None]),
            Some(ItemStack::new(351, 2, 5))
        ); // Red + Blue -> 2 Purple
        assert_eq!(
            book.match_2x2(&[
                stack_dmg(351, 4),
                stack_dmg(351, 1),
                stack_dmg(351, 1),
                stack_dmg(351, 15),
            ]),
            Some(ItemStack::new(351, 4, 13))
        ); // Blue + 2 Red + White -> 4 Magenta

        // Chiseled blocks (RecipesCrafting.java:41-76)
        assert_eq!(
            book.match_2x2(&[stack_dmg(44, 1), None, stack_dmg(44, 1), None]),
            Some(ItemStack::new(24, 1, 1))
        ); // Chiseled Sandstone
        assert_eq!(
            book.match_2x2(&[stack_dmg(182, 0), None, stack_dmg(182, 0), None]),
            Some(ItemStack::new(179, 1, 1))
        ); // Chiseled Red Sandstone
        assert_eq!(
            book.match_2x2(&[stack_dmg(44, 7), None, stack_dmg(44, 7), None]),
            Some(ItemStack::new(155, 1, 1))
        ); // Chiseled Quartz
        assert_eq!(
            book.match_2x2(&[stack_dmg(44, 5), None, stack_dmg(44, 5), None]),
            Some(ItemStack::new(98, 1, 3))
        ); // Chiseled Stone Brick
    }

    #[test]
    fn special_recipe_leather_armor_dyes_and_banners() {
        let book = RecipeBook189::new();

        // RecipesArmorDyes: Leather Helmet (298) + Red Dye (351:1, RGB=[0.6,0.2,0.2] -> 153,51,51 -> 0x993333)
        let red_helmet = book
            .match_2x2(&[stack(298), stack_dmg(351, 1), None, None])
            .expect("dye leather helmet red");
        assert_eq!(red_helmet.item_id, 298);
        assert_eq!(red_helmet.count, 1);
        let red_color = red_helmet
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("display"))
            .and_then(|d| d.get_int("color"));
        assert_eq!(red_color, Some(0x993333));

        // Re-dyeing already dyed helmet mixes existing color with White Dye (351:15)
        let pink_helmet = book
            .match_2x2(&[Some(red_helmet), stack_dmg(351, 15), None, None])
            .expect("re-dye helmet");
        let pink_color = pink_helmet
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("display"))
            .and_then(|d| d.get_int("color"))
            .unwrap();
        assert_ne!(pink_color, 0x993333);
        // Iron helmet cannot be dyed
        assert_eq!(book.match_2x2(&[stack(306), stack_dmg(351, 1), None, None]), None);

        // Base Banner: 6 White Wool (35:0) + 1 Stick -> White Banner (425:15)
        let white_banner = book
            .match_3x3(&[
                stack_dmg(35, 0), stack_dmg(35, 0), stack_dmg(35, 0),
                stack_dmg(35, 0), stack_dmg(35, 0), stack_dmg(35, 0),
                None,             stack(280),       None,
            ])
            .expect("white banner");
        assert_eq!(white_banner, ItemStack::new(425, 1, 15));

        // RecipeAddPattern (Grid): Stripe Center ("cs") with Red Dye (351:1)
        let patterned = book
            .match_3x3(&[
                Some(white_banner.clone()), stack_dmg(351, 1), None,
                None,                       stack_dmg(351, 1), None,
                None,                       stack_dmg(351, 1), None,
            ])
            .expect("add center stripe pattern");
        let patterns = patterned
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("BlockEntityTag"))
            .and_then(|b| b.get_list("Patterns"))
            .expect("Patterns list");
        assert_eq!(patterns.len(), 1);
        let NbtTag::Compound(layer0) = &patterns[0] else {
            panic!("expected compound");
        };
        assert_eq!(layer0.get_string("Pattern"), Some("cs"));
        assert_eq!(layer0.get_int("Color"), Some(1));

        // RecipeAddPattern (Item): Mojang Logo ("moj") with Enchanted Golden Apple (322:1) + Blue Dye (351:4)
        let mojang_banner = book
            .match_2x2(&[Some(patterned.clone()), stack_dmg(322, 1), stack_dmg(351, 4), None])
            .expect("add mojang pattern");
        let mojang_patterns = mojang_banner
            .nbt
            .as_ref()
            .unwrap()
            .get_compound("BlockEntityTag")
            .unwrap()
            .get_list("Patterns")
            .unwrap();
        assert_eq!(mojang_patterns.len(), 2);

        // RecipeDuplicatePattern: patterned banner + blank banner of same base color (15)
        let dup_grid = [Some(patterned.clone()), Some(white_banner), None, None];
        let dup = book.match_2x2(&dup_grid).expect("duplicate banner");
        assert_eq!(dup, patterned);
        // remaining_items keeps the original patterned banner in slot 0!
        let rem = book.remaining_items(2, 2, &dup_grid);
        assert_eq!(rem[0], Some(patterned));
        assert_eq!(rem[1], None);
    }

    #[test]
    fn wave6b1_trapped_chest_is_shaped_horizontal_adjacent_only() {
        // Exact vanilla 1.8.9 `RecipesCrafting.java:21`:
        // `addRecipe(new ItemStack(Blocks.trapped_chest), "#-", '#', Blocks.chest, '-', Blocks.tripwire_hook)`
        let book = RecipeBook189::new();
        let expected = Some(ItemStack::new(146, 1, 0));

        // 1. Horizontal `[Chest, TripwireHook]` and horizontally mirrored `[TripwireHook, Chest]` in 2x2 & 3x3
        assert_eq!(
            book.match_2x2(&[stack(54), stack(131), None, None]),
            expected
        );
        assert_eq!(
            book.match_2x2(&[stack(131), stack(54), None, None]),
            expected
        );
        assert_eq!(
            book.match_2x2(&[None, None, stack(54), stack(131)]),
            expected
        );
        assert_eq!(
            book.match_3x3(&[
                None, None, None,
                None, stack(131), stack(54),
                None, None, None,
            ]),
            expected
        );

        // 2. Vertical, diagonal, or gapped placements MUST NOT match (shaped `"#-"` != shapeless!)
        assert_eq!(
            book.match_2x2(&[stack(54), None, stack(131), None]),
            None,
            "vertical chest + tripwire hook must not craft Trapped Chest in 1.8.9"
        );
        assert_eq!(
            book.match_2x2(&[stack(54), None, None, stack(131)]),
            None,
            "diagonal chest + tripwire hook must not craft Trapped Chest in 1.8.9"
        );
        assert_eq!(
            book.match_3x3(&[
                stack(54), None, stack(131),
                None, None, None,
                None, None, None,
            ]),
            None,
            "non-adjacent horizontal chest + tripwire hook must not craft Trapped Chest in 1.8.9"
        );
    }
}
