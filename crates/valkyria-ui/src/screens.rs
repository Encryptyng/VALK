//! 1-to-1 port of vanilla Minecraft 1.8.9 interactive GUI screens:
//! - [`ActiveScreen::Inventory`] (`GuiInventory` + `ContainerPlayer`, 45 slots)
//! - [`ActiveScreen::Chest`] (`GuiChest` + `ContainerChest`, 1–6 rows + 36 player slots)
//! - [`ActiveScreen::ChatInput`] (`GuiChat` bottom input bar with history & blinking cursor)
//! - [`ActiveScreen::PauseMenu`] (`GuiIngameMenu` + `GuiButton` using `widgets.png`)
//! - Exact vanilla purple-bordered hover tooltip (`GuiScreen.drawHoveringText`)
//!
//! Produces ordered [`ScreenDrawBatches`] rendered with the exact same [`crate::UiVertex`]
//! and [`crate::UI_SHADER_WGSL`] pipeline as the HUD.

use crate::components::items::draw_container_slots_and_overlays;
use crate::components::{push_scaled_gradient_rect, push_scaled_rect, push_scaled_textured_rect};
use crate::components::background::push_screen_backdrop;
use crate::components::buttons::push_vanilla_button_bg;
use crate::components::slots::is_point_in_slot;
use crate::components::text::char_to_byte_idx;
use crate::quad::{UiDrawList, measure_text};
use crate::vanilla_hud::{HotbarSlot, ScaledResolution, sprite_uv};

// --- Exact 1.8.9 container & button dimensions (in scaled GUI pixels) ---

/// Vanilla `GuiContainer.xSize` (`176`).
pub const CONTAINER_WIDTH: i32 = 176;
/// Vanilla `GuiInventory` (`GuiContainer.ySize = 166`).
pub const INVENTORY_HEIGHT: i32 = 166;
/// Number of slots in `ContainerPlayer` (`0..=44`).
pub const INVENTORY_SLOT_COUNT: usize = 45;
/// Special vanilla window-click slot index returned when clicking outside a container panel.
pub const OUTSIDE_CONTAINER_SLOT: i16 = -999;

/// Vanilla `GuiButton` default width (`200`).
pub const BUTTON_WIDTH: i32 = 200;
/// Vanilla `GuiButton` height (`20`).
pub const BUTTON_HEIGHT: i32 = 20;
/// Maximum chat message length in vanilla 1.8.9 (`GuiChat.java:40`).
pub const CHAT_MAX_LEN: usize = 100;

// --- Exact 1.8.9 GUI sprite sheet UVs (256x256) ---

/// `textures/gui/container/inventory.png` main panel `(0, 0, 176, 166)`.
pub const UV_INVENTORY_BG: [f32; 4] = sprite_uv(0, 0, 176, 166);
/// `textures/gui/container/inventory.png` active potion effect card `(0, 166, 140, 32)` (`InventoryEffectRenderer.java:53`).
pub const UV_EFFECT_CARD_BG: [f32; 4] = sprite_uv(0, 166, 140, 32);
/// Width of a vanilla `InventoryEffectRenderer` potion card in scaled GUI pixels (`140`).
pub const EFFECT_CARD_WIDTH: i32 = 140;
/// Height of a vanilla `InventoryEffectRenderer` potion card in scaled GUI pixels (`32`).
pub const EFFECT_CARD_HEIGHT: i32 = 32;
/// `textures/gui/container/generic_54.png` bottom player inventory section `(0, 126, 176, 96)`.
pub const UV_GENERIC_54_BOTTOM: [f32; 4] = sprite_uv(0, 126, 176, 96);
/// `textures/gui/widgets.png` disabled button `(0, 46, 200, 20)`.
pub const UV_BUTTON_DISABLED: [f32; 4] = sprite_uv(0, 46, 200, 20);
/// `textures/gui/widgets.png` normal button `(0, 66, 200, 20)`.
pub const UV_BUTTON_NORMAL: [f32; 4] = sprite_uv(0, 66, 200, 20);
/// `textures/gui/widgets.png` hovered button `(0, 86, 200, 20)`.
pub const UV_BUTTON_HOVERED: [f32; 4] = sprite_uv(0, 86, 200, 20);

// --- Exact vanilla colors ---

/// Translucent dark screen backdrop top `#C0101010` (`GuiScreen.drawWorldBackground`, `-1072689136`).
pub const SCREEN_BACKDROP_COLOR: [f32; 4] = [16.0 / 255.0, 16.0 / 255.0, 16.0 / 255.0, 192.0 / 255.0];
/// Translucent dark screen backdrop bottom `#D0101010` (`GuiScreen.drawWorldBackground`, `-804253680`).
pub const SCREEN_BACKDROP_BOTTOM_COLOR: [f32; 4] =
    [16.0 / 255.0, 16.0 / 255.0, 16.0 / 255.0, 208.0 / 255.0];
/// Vanilla container hovered-slot white highlight `0x80FFFFFF` (`GuiContainer.java:96`, `-2130706433`).
pub const SLOT_HOVER_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 128.0 / 255.0];
/// Vanilla tooltip background `0xF0100010` (`GuiScreen.java:154`, `-267386864`).
pub const TOOLTIP_BG_COLOR: [f32; 4] = [16.0 / 255.0, 0.0, 16.0 / 255.0, 240.0 / 255.0];
/// Vanilla tooltip purple border top `0x505000FF` (`GuiScreen.java:160`, `1347420415`).
pub const TOOLTIP_BORDER_TOP_COLOR: [f32; 4] = [80.0 / 255.0, 0.0, 1.0, 80.0 / 255.0];
/// Vanilla tooltip purple border bottom `0x5028007F` (`GuiScreen.java:161`).
pub const TOOLTIP_BORDER_BOTTOM_COLOR: [f32; 4] = [40.0 / 255.0, 0.0, 127.0 / 255.0, 80.0 / 255.0];
/// Vanilla container foreground label color `#404040` (`4210752`).
pub const CONTAINER_LABEL_COLOR: [f32; 4] = [64.0 / 255.0, 64.0 / 255.0, 64.0 / 255.0, 1.0];
/// Vanilla `GuiChat` input bar background `0x80000000` (`GuiChat.java:203`, `-2147483648`).
pub const CHAT_INPUT_BG_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 128.0 / 255.0];
/// Vanilla `GuiButton` normal text color `#E0E0E0` (`14737632`).
pub const BUTTON_TEXT_NORMAL: [f32; 4] = [224.0 / 255.0, 224.0 / 255.0, 224.0 / 255.0, 1.0];
/// Vanilla `GuiButton` hovered text color `#FFFFA0` (`16777120`).
pub const BUTTON_TEXT_HOVERED: [f32; 4] = [1.0, 1.0, 160.0 / 255.0, 1.0];
/// Vanilla `GuiButton` disabled text color `#A0A0A0` (`10526880`).
pub const BUTTON_TEXT_DISABLED: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];
/// Translucent purple-magenta enchantment glint sheen color (retained for backwards compatibility).
pub const ITEM_GLINT_COLOR: [f32; 4] = [148.0 / 255.0, 68.0 / 255.0, 232.0 / 255.0, 72.0 / 255.0];
/// Alpha-masked enchantment glint sentinel color (`color.a = -1.0`) coordinated with `ui.wgsl`.
///
/// Emitted into the item's own texture atlas batch (`ItemAtlas` / `BlockAtlas` / `BlockIconAtlas`)
/// with the item's exact sprite UV so `ui.wgsl` discards transparent pixels (`item_tex.a < 0.1`)
/// and composites scrolling vanilla `enchanted_item_glint.png` ONLY over the item silhouette.
pub const ITEM_GLINT_MASKED_COLOR: [f32; 4] = crate::quad::ITEM_GLINT_MASKED_COLOR;
/// Vanilla `InventoryEffectRenderer` potion duration text color `#7F7F7F` (`8355711`).
pub const EFFECT_DURATION_COLOR: [f32; 4] = [127.0 / 255.0, 127.0 / 255.0, 127.0 / 255.0, 1.0];
/// Vanilla drag-splitting slot highlight color `0x80FFFFFF` (`GuiContainer.java:217`, `-2130706433`).
pub const DRAG_SPLIT_HIGHLIGHT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 0.5];

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const CHAT_CURSOR_BAR_COLOR: [f32; 4] = [208.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];

/// Exact 1.8.9 `ContainerPlayer` 45-slot `(x, y)` coordinates relative to `(gui_left, gui_top)`.
///
/// - `0`: 2×2 crafting output `(144, 36)`
/// - `1..=4`: 2×2 crafting grid `(88 + col*18, 26 + row*18)`
/// - `5..=8`: Armor slots (helmet..boots) `(8, 8 + i*18)`
/// - `9..=35`: Main inventory 3×9 `(8 + col*18, 84 + row*18)`
/// - `36..=44`: Hotbar 1×9 `(8 + col*18, 142)`
pub const INVENTORY_SLOT_POSITIONS: [(i32, i32); INVENTORY_SLOT_COUNT] = [
    // Slot 0: Crafting output
    (144, 36),
    // Slots 1..=4: 2x2 Crafting input
    (88, 26),
    (106, 26),
    (88, 44),
    (106, 44),
    // Slots 5..=8: Armor (helmet, chestplate, leggings, boots)
    (8, 8),
    (8, 26),
    (8, 44),
    (8, 62),
    // Slots 9..=17: Main inventory row 0
    (8, 84),
    (26, 84),
    (44, 84),
    (62, 84),
    (80, 84),
    (98, 84),
    (116, 84),
    (134, 84),
    (152, 84),
    // Slots 18..=26: Main inventory row 1
    (8, 102),
    (26, 102),
    (44, 102),
    (62, 102),
    (80, 102),
    (98, 102),
    (116, 102),
    (134, 102),
    (152, 102),
    // Slots 27..=35: Main inventory row 2
    (8, 120),
    (26, 120),
    (44, 120),
    (62, 120),
    (80, 120),
    (98, 120),
    (116, 120),
    (134, 120),
    (152, 120),
    // Slots 36..=44: Hotbar
    (8, 142),
    (26, 142),
    (44, 142),
    (62, 142),
    (80, 142),
    (98, 142),
    (116, 142),
    (134, 142),
    (152, 142),
];

/// Texture binding required for each batch in [`ScreenDrawBatches`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenTexture {
    Solid,
    FontAscii,
    FontUnicode04,
    GuiWidgets,
    GuiIcons,
    GuiInventory,
    GuiGeneric54,
    ItemAtlas,
    BlockAtlas,
    BlockIconAtlas,
    OptionsBackground,
    TitleMinecraft,
    ValkLogo,
    CraftingTable,
    Furnace,
    CreativeItems,
    CreativeSearch,
    CreativeTabs,
    CreativeInventory,
    Anvil,
    EnchantingTable,
    BrewingStand,
    Dispenser,
    Hopper,
    Villager,
    Beacon,
    Horse,
    Book,
    AchievementBackground,
    StatsIcons,
    ResourcePacks,
    ServerSelection,
    UnknownServer,
    UnknownPack,
    DynamicUiIcon(u64),
    SpectatorWidgets,
    PumpkinBlur,
    Vignette,
    Underwater,
    FontSga,
    /// Multi-page vanilla Unicode BMP font sheet (`textures/font/unicode_page_{page:02x}.png`).
    FontUnicodePage(u8),
    /// Vanilla 64×32 oak wooden sign entity sheet (`textures/entity/sign.png`, `ModelSign.java`).
    EntitySign,
}

impl ScreenTexture {
    /// Maps a Unicode BMP page index (`0x00..=0xFF`) to its canonical [`ScreenTexture`],
    /// preserving [`ScreenTexture::FontUnicode04`] for Cyrillic (`0x04`) and emitting
    /// [`ScreenTexture::FontUnicodePage`] for all other pages (`0x00..=0xFF`).
    #[inline]
    pub const fn for_unicode_page(page: u8) -> Self {
        if page == 0x04 {
            Self::FontUnicode04
        } else {
            Self::FontUnicodePage(page)
        }
    }
}

/// Ordered sequence of texture-keyed 2D draw lists for rendering an interactive GUI screen.
///
/// Render each `(texture, draw_list)` in order using the same `UiVertex` / `UI_SHADER_WGSL`
/// pipeline as the HUD.
#[derive(Clone, Debug, Default)]
pub struct ScreenDrawBatches {
    pub batches: Vec<(ScreenTexture, UiDrawList)>,
}

impl ScreenDrawBatches {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn clear(&mut self) {
        self.batches.clear();
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.batches.iter().all(|(_, list)| list.is_empty())
    }

    /// Total number of quads across all texture batches.
    #[inline]
    pub fn total_quad_count(&self) -> usize {
        self.batches.iter().map(|(_, list)| list.quad_count()).sum()
    }

    /// Appends a non-empty draw list, merging into the last batch if its texture matches.
    pub fn push(&mut self, texture: ScreenTexture, list: UiDrawList) {
        if list.is_empty() {
            return;
        }
        if let Some((last_tex, last_list)) = self.batches.last_mut()
            && *last_tex == texture
        {
            let base = last_list.vertices.len() as u32;
            last_list.vertices.extend_from_slice(&list.vertices);
            last_list
                .indices
                .extend(list.indices.iter().map(|&idx| idx + base));
            return;
        }
        self.batches.push((texture, list));
    }

    /// Returns a mutable reference to the active draw list for `texture`, creating a new
    /// batch if the trailing batch targets a different texture.
    pub fn batch_mut(&mut self, texture: ScreenTexture) -> &mut UiDrawList {
        let same_tex = self.batches.last().is_some_and(|(t, _)| *t == texture);
        if !same_tex {
            self.batches.push((texture, UiDrawList::new()));
        }
        &mut self.batches.last_mut().unwrap().1
    }

    /// Drops any batches that ended up with zero quads.
    pub fn prune_empty(&mut self) {
        self.batches.retain(|(_, list)| !list.is_empty());
    }
}

/// Which interactive vanilla 1.8.9 GUI screen (if any) is currently open.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum ActiveScreen {
    #[default]
    None,
    Inventory,
    Chest {
        title: String,
        rows: u8,
    },
    ChatInput,
    PauseMenu,
}

impl ActiveScreen {
    /// Returns `true` when any interactive screen is open (cursor should be ungrabbed).
    #[inline]
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Which item/block sprite atlas a [`SlotItem`]'s UV rect references.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ItemIconAtlas {
    #[default]
    Items,
    Blocks,
    BlockIcons,
}

impl ItemIconAtlas {
    #[inline]
    pub const fn screen_texture(self) -> ScreenTexture {
        match self {
            Self::Items => ScreenTexture::ItemAtlas,
            Self::Blocks => ScreenTexture::BlockAtlas,
            Self::BlockIcons => ScreenTexture::BlockIconAtlas,
        }
    }
}

/// Visual representation of an item stack inside a container slot or held on the mouse cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotItem {
    /// Item/block numeric ID (`0` = empty slot).
    pub item_id: u16,
    /// Stack count (`0` = empty; `> 1` renders white shadowed stack count in bottom-right).
    pub count: u8,
    /// Optional `[u0, v0, u1, v1]` UV rect in [`Self::atlas`]; `None` draws a solid `color` swatch.
    pub uv: Option<[f32; 4]>,
    /// Atlas texture targeted when `uv` is `Some(_)`.
    pub atlas: ItemIconAtlas,
    /// Multiplicative tint (for textured icons) or fallback swatch color when `uv` is `None`.
    pub color: [f32; 4],
    /// Optional second sprite layer drawn directly on top (e.g. potion glass over tinted liquid, spawn egg spots).
    pub overlay_uv: Option<[f32; 4]>,
    /// Multiplicative tint for [`Self::overlay_uv`].
    pub overlay_color: [f32; 4],
    /// Tooltip title line (supports Minecraft `§` formatting codes).
    pub display_name: String,
    /// Additional tooltip lore / enchantment lines rendered beneath `display_name`.
    pub lore: Vec<String>,
    /// Remaining durability fraction (`0.0..=1.0`) when damaged; `None` when undamaged or non-damageable.
    pub durability_frac: Option<f32>,
    /// `true` when the item should render an enchantment glint sheen overlay.
    pub has_glint: bool,
    /// `true` when this slot is part of an active 2+ slot drag-split preview
    /// (`GuiContainer.java:184, 216-218`): renders `0x80FFFFFF` highlight BEHIND the item icon.
    pub drag_highlight: bool,
    /// Optional formatted stack count override (`RenderItem.renderItemOverlayIntoGUI`,
    /// `GuiContainer.java:118-120, 186-194`): e.g. `"§e64"` when capped by max/slot limit,
    /// or `"§e0"` on the cursor stack when drag-splitting leaves zero remnant.
    pub count_override: Option<String>,
}

impl Default for SlotItem {
    fn default() -> Self {
        Self {
            item_id: 0,
            count: 0,
            uv: None,
            atlas: ItemIconAtlas::Items,
            color: WHITE,
            overlay_uv: None,
            overlay_color: WHITE,
            display_name: String::new(),
            lore: Vec::new(),
            durability_frac: None,
            has_glint: false,
            drag_highlight: false,
            count_override: None,
        }
    }
}

impl SlotItem {
    /// Returns `true` when the slot contains no item.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.item_id == 0 || self.count == 0
    }

    /// Creates a solid-color swatch item (useful when an atlas UV is not bound).
    pub fn swatch(
        item_id: u16,
        count: u8,
        color: [f32; 4],
        display_name: impl Into<String>,
    ) -> Self {
        Self {
            item_id,
            count,
            uv: None,
            atlas: ItemIconAtlas::Items,
            color,
            overlay_uv: None,
            overlay_color: WHITE,
            display_name: display_name.into(),
            lore: Vec::new(),
            durability_frac: None,
            has_glint: false,
            drag_highlight: false,
            count_override: None,
        }
    }

    /// Creates a textured atlas item with white multiplicative tint.
    pub fn textured(
        item_id: u16,
        count: u8,
        atlas: ItemIconAtlas,
        uv: [f32; 4],
        display_name: impl Into<String>,
    ) -> Self {
        Self {
            item_id,
            count,
            uv: Some(uv),
            atlas,
            color: WHITE,
            overlay_uv: None,
            overlay_color: WHITE,
            display_name: display_name.into(),
            lore: Vec::new(),
            durability_frac: None,
            has_glint: false,
            drag_highlight: false,
            count_override: None,
        }
    }

    /// Converts an existing [`HotbarSlot`] into a [`SlotItem`].
    pub fn from_hotbar_slot(slot: &HotbarSlot, display_name: impl Into<String>) -> Self {
        Self {
            item_id: slot.item_id,
            count: slot.count,
            uv: slot.uv,
            atlas: match slot.atlas_kind {
                1 => ItemIconAtlas::Blocks,
                2 => ItemIconAtlas::BlockIcons,
                _ => ItemIconAtlas::Items,
            },
            color: slot.color,
            overlay_uv: slot.overlay_uv,
            overlay_color: slot.overlay_color,
            display_name: display_name.into(),
            lore: Vec::new(),
            durability_frac: slot.durability_frac,
            has_glint: slot.has_glint,
            drag_highlight: false,
            count_override: None,
        }
    }
}

/// Interactive state for the vanilla 1.8.9 `GuiChat` input bar (`T` / `/` key).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatInputState {
    pub text: String,
    pub cursor: usize,
    pub history: Vec<String>,
    pub history_idx: Option<usize>,
    /// Unsent draft saved when navigating upward into `history` (`GuiChat.historyBuffer`, `GuiChat.java:19, 187-194`).
    pub history_buffer: String,
}

impl ChatInputState {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens chat pre-populated with `initial` (e.g. `"/"` when pressing `/` key).
    pub fn open_with(&mut self, initial: &str) {
        self.text.clear();
        for ch in initial.chars().take(CHAT_MAX_LEN) {
            if !ch.is_control() {
                self.text.push(ch);
            }
        }
        self.cursor = self.text.chars().count();
        self.history_idx = None;
        self.history_buffer.clear();
    }

    /// Clears the current input text without clearing sent message history.
    pub fn clear_input(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.history_idx = None;
        self.history_buffer.clear();
    }

    /// Inserts a printable character at `cursor`, respecting vanilla's 100-char limit.
    pub fn push_char(&mut self, ch: char) {
        // Exact vanilla `ChatAllowedCharacters.isAllowedCharacter`: reject control chars and `§` (`\u{00A7}`).
        if ch.is_control() || ch == '§' {
            return;
        }
        let char_count = self.text.chars().count();
        if char_count >= CHAT_MAX_LEN {
            return;
        }
        let clamped = self.cursor.min(char_count);
        let byte_idx = char_to_byte_idx(&self.text, clamped);
        self.text.insert(byte_idx, ch);
        self.cursor = clamped + 1;
        self.history_idx = None;
    }

    /// Deletes the character immediately before `cursor`.
    pub fn backspace(&mut self) {
        let char_count = self.text.chars().count();
        let clamped = self.cursor.min(char_count);
        if clamped == 0 {
            self.cursor = 0;
            return;
        }
        let start_byte = char_to_byte_idx(&self.text, clamped - 1);
        let end_byte = char_to_byte_idx(&self.text, clamped);
        self.text.replace_range(start_byte..end_byte, "");
        self.cursor = clamped - 1;
        self.history_idx = None;
    }

    /// Deletes the character at `cursor` (`Delete` key).
    pub fn delete_forward(&mut self) {
        let char_count = self.text.chars().count();
        let clamped = self.cursor.min(char_count);
        if clamped >= char_count {
            self.cursor = char_count;
            return;
        }
        let start_byte = char_to_byte_idx(&self.text, clamped);
        let end_byte = char_to_byte_idx(&self.text, clamped + 1);
        self.text.replace_range(start_byte..end_byte, "");
        self.cursor = clamped;
        self.history_idx = None;
    }

    /// Moves the text cursor one character left.
    #[inline]
    pub fn move_left(&mut self) {
        let char_count = self.text.chars().count();
        self.cursor = self.cursor.min(char_count).saturating_sub(1);
    }

    /// Moves the text cursor one character right.
    #[inline]
    pub fn move_right(&mut self) {
        let char_count = self.text.chars().count();
        self.cursor = (self.cursor.min(char_count) + 1).min(char_count);
    }

    /// Moves the text cursor to the start of the input (`Home` key).
    #[inline]
    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    /// Moves the text cursor to the end of the input (`End` key).
    #[inline]
    pub fn move_end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    /// Inserts all non-control characters of `s` at `cursor`, respecting vanilla's 100-char limit.
    pub fn insert_str(&mut self, s: &str) {
        for ch in s.chars() {
            if self.text.chars().count() >= CHAT_MAX_LEN {
                break;
            }
            self.push_char(ch);
        }
    }

    /// Submits the current trimmed message, recording it in `history` and clearing input.
    ///
    /// Returns `None` if the input is empty or whitespace-only (matching `GuiChat.java:70-73`).
    pub fn submit(&mut self) -> Option<String> {
        let trimmed = self.text.trim().to_string();
        self.text.clear();
        self.cursor = 0;
        self.history_idx = None;
        self.history_buffer.clear();
        if trimmed.is_empty() {
            return None;
        }
        if self.history.last() != Some(&trimmed) {
            self.history.push(trimmed.clone());
        }
        Some(trimmed)
    }

    /// Walks backward (older) through previously submitted chat messages (`Up` arrow, `GuiChat.java:182-199`).
    pub fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next_idx = match self.history_idx {
            None => {
                // Exact GuiChat.java:187-189: snapshot unsent draft before stepping into history.
                self.history_buffer = self.text.clone();
                self.history.len() - 1
            }
            Some(idx) => idx.saturating_sub(1),
        };
        self.history_idx = Some(next_idx);
        self.text = self.history[next_idx].clone();
        self.cursor = self.text.chars().count();
    }

    /// Walks forward (newer) through chat history (`Down` arrow, `GuiChat.java:182-199`),
    /// restoring the unsent `history_buffer` draft when stepping past the newest entry.
    pub fn history_down(&mut self) {
        let Some(idx) = self.history_idx else {
            return;
        };
        if idx + 1 < self.history.len() {
            let next_idx = idx + 1;
            self.history_idx = Some(next_idx);
            self.text = self.history[next_idx].clone();
            self.cursor = self.text.chars().count();
        } else {
            self.history_idx = None;
            self.text = self.history_buffer.clone();
            self.cursor = self.text.chars().count();
        }
    }
}

/// Exact vanilla 1.8.9 `GuiIngameMenu` button actions (`Esc`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PauseAction {
    /// `id = 4` — `"Back to Game"` (`menu.returnToGame`).
    BackToGame,
    /// `id = 5` — `"Achievements"` (`gui.achievements`).
    Achievements,
    /// `id = 6` — `"Statistics"` (`gui.stats`).
    Statistics,
    /// `id = 0` — `"Options..."` (`menu.options`).
    Options,
    /// `id = 7` — `"Open to LAN"` (`menu.shareToLan`).
    OpenToLan,
    /// `id = 1` — `"Disconnect"` (`menu.disconnect`) / `"Save and Quit to Title"` (`menu.returnToMenu`).
    Disconnect,
}

impl PauseAction {
    /// Exact vanilla 1.8.9 `GuiIngameMenu` button ID (`GuiIngameMenu.java:18-28`).
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::BackToGame => 4,
            Self::Achievements => 5,
            Self::Statistics => 6,
            Self::Options => 0,
            Self::OpenToLan => 7,
            Self::Disconnect => 1,
        }
    }
}

/// Vanilla 1.8.9 `GuiIngameMenu` session flags controlling button labels and enabled state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PauseMenuState {
    /// `true` when playing on a local integrated server (`mc.isSingleplayer()` / `mc.isIntegratedServerRunning()`).
    pub is_singleplayer: bool,
    /// `true` when the integrated server is already open to LAN (`mc.getIntegratedServer().getPublic()`).
    pub is_lan_open: bool,
}

impl PauseMenuState {
    /// Exact `GuiIngameMenu.java:29`: `var3.enabled = this.mc.isSingleplayer() && !this.mc.getIntegratedServer().getPublic();`
    #[inline]
    pub const fn open_to_lan_enabled(self) -> bool {
        self.is_singleplayer && !self.is_lan_open
    }

    /// Exact `GuiIngameMenu.java:18-21`: `"Save and Quit to Title"` in singleplayer, `"Disconnect"` in multiplayer.
    #[inline]
    pub const fn disconnect_label(self) -> &'static str {
        if self.is_singleplayer {
            "Save and Quit to Title"
        } else {
            "Disconnect"
        }
    }

    /// Returns whether `action`'s button is enabled in vanilla `GuiIngameMenu`.
    #[inline]
    pub const fn is_button_enabled(self, action: PauseAction) -> bool {
        match action {
            PauseAction::OpenToLan => self.open_to_lan_enabled(),
            _ => true,
        }
    }
}

/// Active status effect card rendered left of the inventory (`InventoryEffectRenderer.java`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveEffectCard {
    /// Vanilla Minecraft 1.8.9 potion effect ID (`1..=23`).
    pub effect_id: u8,
    /// Display name (e.g. `"Speed"`, `"Strength"`, `"Fire Resistance"`).
    pub name: String,
    /// Zero-based amplifier (`0` = I, `1` = II, `2` = III, `3` = IV).
    pub amplifier: u8,
    /// Remaining duration in 20 Hz ticks (`>= 32767` formats as `"**:**"`).
    pub duration_ticks: i32,
    /// Optional explicit `inventory.png` 18×18 status icon index (`0..=23`);
    /// when `None`, resolved automatically from `effect_id` via [`potion_id_to_icon_index`].
    pub icon_index: Option<u8>,
}

/// Maps a vanilla Minecraft 1.8.9 potion effect ID (`1..=23`) to its 18×18 status icon index
/// in `textures/gui/container/inventory.png` (`Potion.java` `statusIconIndex`).
#[inline]
pub const fn potion_id_to_icon_index(effect_id: u8) -> Option<u8> {
    match effect_id {
        1 => Some(0),   // Speed
        2 => Some(1),   // Slowness
        3 => Some(2),   // Haste
        4 => Some(3),   // Mining Fatigue
        5 => Some(4),   // Strength
        8 => Some(10),  // Jump Boost
        9 => Some(11),  // Nausea
        10 => Some(7),  // Regeneration
        11 => Some(14), // Resistance
        12 => Some(15), // Fire Resistance
        13 => Some(16), // Water Breathing
        14 => Some(8),  // Invisibility
        15 => Some(13), // Blindness
        16 => Some(12), // Night Vision
        17 => Some(9),  // Hunger
        18 => Some(5),  // Weakness
        19 => Some(6),  // Poison
        20 => Some(17), // Wither
        21 => Some(18), // Health Boost
        22 => Some(18), // Absorption
        _ => None,
    }
}

/// Computes the exact 18×18 `[u0, v0, u1, v1]` UV rectangle in `inventory.png` starting at `(0, 198)`
/// for a vanilla potion `statusIconIndex` (`8` icons per row).
#[inline]
pub const fn potion_effect_icon_uv(icon_index: u8) -> [f32; 4] {
    let col = (icon_index % 8) as u32;
    let row = (icon_index / 8) as u32;
    sprite_uv(col * 18, 198 + row * 18, 18, 18)
}

/// Formats remaining potion duration in 20 Hz ticks as vanilla `MM:SS` (or `"**:**"` when permanent).
pub fn format_potion_duration(duration_ticks: i32) -> String {
    if duration_ticks >= 32767 {
        return "**:**".to_string();
    }
    let total_secs = (duration_ticks.max(0)) / 20;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

/// Fits active potion cards into the margin left of the centered inventory.
///
/// - The visible card occupies the first 120 pixels of the inventory sprite.
/// - Vertical stride: `33px` for `<= 5` effects, or `132 / (n - 1)` when `> 5` effects
/// - Potion icon: `18×18` from `inventory.png` `(0, 198)` grid at `(card_x + 6, card_y + 7)`
/// - Title + Roman amplifier in white at `(card_x + 28, card_y + 6)`, `MM:SS` duration in `#7F7F7F` at `(card_x + 28, card_y + 16)`
pub fn push_inventory_potion_cards(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    gui_left: i32,
    gui_top: i32,
    effects: &[ActiveEffectCard],
) {
    if effects.is_empty()
        || res.display_width == 0
        || res.display_height == 0
        || res.scale_factor == 0
    {
        return;
    }

    let gui_scale = res.scale_factor as f32;
    let card_width = (gui_left - 4).min(120);
    if card_width < 28 {
        return;
    }
    let card_x = gui_left - 4 - card_width;
    let (width, uv) = if card_width < 120 {
        (card_width, sprite_uv(0, 166, 120, 32))
    } else {
        (EFFECT_CARD_WIDTH, UV_EFFECT_CARD_BG)
    };
    let step_y = if effects.len() > 5 {
        132 / ((effects.len() as i32) - 1)
    } else {
        33
    };

    // Exact `InventoryEffectRenderer.java:46-74` per-card painter's order:
    // draw each card's background + icon BEFORE its text, then move to the next card so
    // overlapping cards when `effects.len() > 5` cleanly occlude earlier cards' text.
    for (idx, effect) in effects.iter().enumerate() {
        let card_y = gui_top + (idx as i32) * step_y;
        {
            let inv = out.batch_mut(ScreenTexture::GuiInventory);
            push_scaled_textured_rect(
                inv,
                card_x,
                card_y,
                width,
                EFFECT_CARD_HEIGHT,
                uv,
                WHITE,
                gui_scale,
            );
            if let Some(icon_idx) = effect
                .icon_index
                .or_else(|| potion_id_to_icon_index(effect.effect_id))
            {
                push_scaled_textured_rect(
                    inv,
                    card_x + 6,
                    card_y + 7,
                    18,
                    18,
                    potion_effect_icon_uv(icon_idx),
                    WHITE,
                    gui_scale,
                );
            }
        }
        {
            let title = match effect.amplifier {
                0 => effect.name.clone(),
                1 => format!("{} II", effect.name),
                2 => format!("{} III", effect.name),
                3 => format!("{} IV", effect.name),
                _ => effect.name.clone(), // Exact `InventoryEffectRenderer.java:65-71`
            };
            let text_width = (card_width - 32).max(0) as f32;
            let text_scale = |text: &str| gui_scale * (text_width / measure_text(1., text).max(1.)).min(1.);
            push_screen_text(
                out,
                ((card_x + 28) as f32) * gui_scale,
                ((card_y + 6) as f32) * gui_scale,
                text_scale(&title),
                &title,
                WHITE,
                true,
            );
            let duration = format_potion_duration(effect.duration_ticks);
            push_screen_text(
                out,
                ((card_x + 28) as f32) * gui_scale,
                ((card_y + 16) as f32) * gui_scale,
                text_scale(&duration),
                &duration,
                EFFECT_DURATION_COLOR,
                true,
            );
        }
    }
}

/// Builds standalone vanilla 1.8.9 `InventoryEffectRenderer` potion effect card batches
/// positioned to the left of an inventory panel at `(gui_left, gui_top)`.
#[cfg(test)]
fn build_inventory_potion_cards(
    res: ScaledResolution,
    gui_left: i32,
    gui_top: i32,
    effects: &[ActiveEffectCard],
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    push_inventory_potion_cards(&mut out, res, gui_left, gui_top, effects);
    out.prune_empty();
    out
}

/// Borrowed frame snapshot for rendering any [`ActiveScreen`] via [`build_active_screen`].
#[derive(Clone, Debug, Default)]
pub struct ScreenRenderState<'a> {
    pub mouse_x_px: f32,
    pub mouse_y_px: f32,
    pub time_secs: f64,
    pub slots: &'a [SlotItem],
    pub cursor_item: Option<&'a SlotItem>,
    pub chat: Option<&'a ChatInputState>,
    pub pause: PauseMenuState,
}

// ============================================================================
// Coordinate & Hit-Testing Helpers (Exact 1.8.9 Math)
// ============================================================================

/// Converts physical display pixel coordinates into vanilla scaled GUI integer coordinates.
#[inline]
pub fn mouse_to_gui(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<(i32, i32)> {
    if res.scale_factor == 0
        || res.display_width == 0
        || res.display_height == 0
        || !mouse_x_px.is_finite()
        || !mouse_y_px.is_finite()
    {
        return None;
    }
    let gui_scale = res.scale_factor as f32;
    Some(((mouse_x_px / gui_scale).floor() as i32, (mouse_y_px / gui_scale).floor() as i32))
}

/// Returns `(gui_left, gui_top)` for the centered 176×166 `GuiInventory` panel.
#[inline]
pub const fn inventory_origin(res: ScaledResolution) -> (i32, i32) {
    (
        (res.scaled_width as i32 - CONTAINER_WIDTH) / 2,
        (res.scaled_height as i32 - INVENTORY_HEIGHT) / 2,
    )
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerPlayer` slot (`0..45`).
#[cfg(test)]
#[inline]
pub(crate) const fn inventory_slot_pos(slot: usize) -> Option<(i32, i32)> {
    if slot < INVENTORY_SLOT_COUNT {
        Some(INVENTORY_SLOT_POSITIONS[slot])
    } else {
        None
    }
}

/// Exact vanilla 1.8.9 `GuiContainer.isPointInRegion` (`GuiContainer.java:485-491`):
/// tests whether GUI-relative point `(rel_x, rel_y)` lies inside `[rect_x - 1, rect_x + rect_w + 1)`
/// × `[rect_y - 1, rect_y + rect_h + 1)`.
#[inline]
pub const fn is_point_in_region(
    rect_x: i32,
    rect_y: i32,
    rect_w: i32,
    rect_h: i32,
    rel_x: i32,
    rel_y: i32,
) -> bool {
    rel_x >= rect_x - 1
        && rel_x < rect_x + rect_w + 1
        && rel_y >= rect_y - 1
        && rel_y < rect_y + rect_h + 1
}

/// Hit-tests the 176×166 vanilla 1.8.9 `GuiInventory` panel using an explicit `(gui_left, gui_top)`
/// origin.
pub fn inventory_slot_at_with_origin(
    res: ScaledResolution,
    gui_left: i32,
    gui_top: i32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<i16> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    if mouse_gui_x < gui_left
        || mouse_gui_y < gui_top
        || mouse_gui_x >= gui_left + CONTAINER_WIDTH
        || mouse_gui_y >= gui_top + INVENTORY_HEIGHT
    {
        return Some(OUTSIDE_CONTAINER_SLOT);
    }

    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;
    for (idx, &(sx, sy)) in INVENTORY_SLOT_POSITIONS.iter().enumerate() {
        if is_point_in_slot(rel_x, rel_y, sx, sy) {
            return Some(idx as i16);
        }
    }
    None
}

/// Hit-tests the 176×166 vanilla 1.8.9 `GuiInventory` panel at display pixel `(mouse_x_px, mouse_y_px)`.
///
/// Matches `GuiContainer.mouseClicked` & `GuiContainer.isPointInRegion`:
/// - Returns `Some(-999)` when outside the `176×166` container rectangle (drop item).
/// - Returns `Some(0..=44)` when hovering a slot (exact 18×18 tiling `[sx - 1, sx + 17)`).
/// - Returns `None` when inside container padding (e.g. player portrait area or borders),
///   or if `res` / mouse coordinates are invalid.
pub fn inventory_slot_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<i16> {
    let (gui_left, gui_top) = inventory_origin(res);
    inventory_slot_at_with_origin(res, gui_left, gui_top, mouse_x_px, mouse_y_px)
}

/// Clamps chest row count to vanilla `generic_54.png` bounds (`1..=6`).
#[inline]
pub const fn clamp_chest_rows(rows: u8) -> u8 {
    if rows < 1 {
        1
    } else if rows > 6 {
        6
    } else {
        rows
    }
}

/// Returns `(gui_left, gui_top, y_size)` for a vanilla `GuiChest` with `rows` (`1..=6`).
///
/// Exact `GuiChest.java:20-23`: `ySize = (222 - 108) + rows * 18 = 114 + rows * 18`.
#[inline]
pub const fn chest_layout(res: ScaledResolution, rows: u8) -> (i32, i32, i32) {
    let r = clamp_chest_rows(rows) as i32;
    let y_size = 114 + r * 18;
    let gui_left = (res.scaled_width as i32 - CONTAINER_WIDTH) / 2;
    let gui_top = (res.scaled_height as i32 - y_size) / 2;
    (gui_left, gui_top, y_size)
}

/// Total slot count in `ContainerChest` (`rows * 9 + 36`).
#[inline]
pub const fn chest_slot_count(rows: u8) -> usize {
    (clamp_chest_rows(rows) as usize) * 9 + 36
}

/// Returns `(x, y)` relative to `(gui_left, gui_top)` for a `ContainerChest` slot.
///
/// Exact `ContainerChest.java:14-30`:
/// - `0 .. rows*9`: chest slots `(8 + col*18, 18 + row*18)`
/// - `rows*9 .. rows*9 + 27`: player main inventory `(8 + col*18, 103 + row*18 + (rows - 4)*18)`
/// - `rows*9 + 27 .. rows*9 + 36`: player hotbar `(8 + col*18, 161 + (rows - 4)*18)`
pub const fn chest_slot_pos(rows: u8, slot: usize) -> Option<(i32, i32)> {
    let r = clamp_chest_rows(rows) as usize;
    let chest_slots = r * 9;
    let offset_y = (r as i32 - 4) * 18;
    if slot < chest_slots {
        let row = (slot / 9) as i32;
        let col = (slot % 9) as i32;
        Some((8 + col * 18, 18 + row * 18))
    } else if slot < chest_slots + 27 {
        let rel = slot - chest_slots;
        let row = (rel / 9) as i32;
        let col = (rel % 9) as i32;
        Some((8 + col * 18, 103 + row * 18 + offset_y))
    } else if slot < chest_slots + 36 {
        let col = (slot - chest_slots - 27) as i32;
        Some((8 + col * 18, 161 + offset_y))
    } else {
        None
    }
}

/// Hit-tests a vanilla 1.8.9 `GuiChest` panel (`rows` in `1..=6`) at display pixel `(mouse_x_px, mouse_y_px)`.
///
/// - Returns `Some(-999)` when outside the `176 × (114 + rows*18)` container box.
/// - Returns `Some(0 .. rows*9 + 36)` when over a chest or player inventory slot.
/// - Returns `None` when inside container padding.
pub fn chest_slot_at(
    res: ScaledResolution,
    rows: u8,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<i16> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let r = clamp_chest_rows(rows);
    let (gui_left, gui_top, y_size) = chest_layout(res, r);
    if mouse_gui_x < gui_left
        || mouse_gui_y < gui_top
        || mouse_gui_x >= gui_left + CONTAINER_WIDTH
        || mouse_gui_y >= gui_top + y_size
    {
        return Some(OUTSIDE_CONTAINER_SLOT);
    }

    let rel_x = mouse_gui_x - gui_left;
    let rel_y = mouse_gui_y - gui_top;
    let total = chest_slot_count(r);
    for idx in 0..total {
        if let Some((sx, sy)) = chest_slot_pos(r, idx)
            && is_point_in_slot(rel_x, rel_y, sx, sy)
        {
            return Some(idx as i16);
        }
    }
    None
}

/// The first and last pause buttons span 116 GUI pixels, including the middle gap.
/// Use the same centered origin for drawing and hit testing.
#[inline]
pub const fn pause_button_rect(res: ScaledResolution, action: PauseAction) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let base_y = (res.scaled_height as i32) / 2 - 58;
    match action {
        PauseAction::BackToGame => (gui_center_x - 100, base_y, BUTTON_WIDTH, BUTTON_HEIGHT),
        PauseAction::Achievements => (gui_center_x - 100, base_y + 24, 98, BUTTON_HEIGHT),
        PauseAction::Statistics => (gui_center_x + 2, base_y + 24, 98, BUTTON_HEIGHT),
        PauseAction::Options => (gui_center_x - 100, base_y + 72, 98, BUTTON_HEIGHT),
        PauseAction::OpenToLan => (gui_center_x + 2, base_y + 72, 98, BUTTON_HEIGHT),
        PauseAction::Disconnect => (gui_center_x - 100, base_y + 96, BUTTON_WIDTH, BUTTON_HEIGHT),
    }
}

const PAUSE_ACTIONS: [PauseAction; 6] = [
    PauseAction::BackToGame,
    PauseAction::Achievements,
    PauseAction::Statistics,
    PauseAction::Options,
    PauseAction::OpenToLan,
    PauseAction::Disconnect,
];

/// Hit-tests the vanilla 1.8.9 `GuiIngameMenu` buttons at display pixel `(mouse_x_px, mouse_y_px)`.
pub fn pause_button_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<PauseAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for action in PAUSE_ACTIONS {
        let (bx, by, bw, bh) = pause_button_rect(res, action);
        if mouse_gui_x >= bx && mouse_gui_y >= by && mouse_gui_x < bx + bw && mouse_gui_y < by + bh {
            return Some(action);
        }
    }
    None
}

/// Hit-tests enabled vanilla 1.8.9 `GuiIngameMenu` buttons (matching `GuiButton.mousePressed`).
#[cfg(test)]
fn pause_button_at_for_state(
    res: ScaledResolution,
    state: &PauseMenuState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<PauseAction> {
    pause_button_at(res, mouse_x_px, mouse_y_px).filter(|&action| state.is_button_enabled(action))
}

// ============================================================================
// Screen Geometry Builders
// ============================================================================

/// Builds ordered [`ScreenDrawBatches`] for whichever [`ActiveScreen`] is open.
///
/// Returns an empty [`ScreenDrawBatches`] when `screen` is [`ActiveScreen::None`].
pub fn build_active_screen(
    res: ScaledResolution,
    screen: &ActiveScreen,
    state: &ScreenRenderState<'_>,
) -> ScreenDrawBatches {
    match screen {
        ActiveScreen::None => ScreenDrawBatches::new(),
        ActiveScreen::Inventory => build_inventory_screen(
            res,
            state.slots,
            state.cursor_item,
            state.mouse_x_px,
            state.mouse_y_px,
        ),
        ActiveScreen::Chest { title, rows } => build_chest_screen(
            res,
            title,
            *rows,
            state.slots,
            state.cursor_item,
            state.mouse_x_px,
            state.mouse_y_px,
        ),
        ActiveScreen::ChatInput => {
            let default_chat = ChatInputState::default();
            let chat = state.chat.unwrap_or(&default_chat);
            build_chat_screen(res, chat, state.time_secs)
        }
        ActiveScreen::PauseMenu => {
            build_pause_screen(res, &state.pause, state.mouse_x_px, state.mouse_y_px)
        }
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiInventory` (`E` key) draw batches.
pub fn build_inventory_screen(
    res: ScaledResolution,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_inventory_screen_ex(res, slots, cursor_item, mouse_x_px, mouse_y_px, true)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiInventory` draw batches with optional built-in hover tooltip.
///
/// Pass `draw_hover_tooltip = false` when a separate `F3+H` pass draws the tooltip afterward.
pub fn build_inventory_screen_ex(
    res: ScaledResolution,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    draw_hover_tooltip: bool,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return out;
    }

    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = inventory_origin(res);

    // 1. Translucent dark backdrop
    push_screen_backdrop(&mut out, res);

    // 2. Centered 176x166 `inventory.png` panel
    push_scaled_textured_rect(
        out.batch_mut(ScreenTexture::GuiInventory),
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        UV_INVENTORY_BG,
        WHITE,
        gui_scale,
    );

    // 3. Slots + hover highlight + foreground label + cursor item + optional tooltip
    let hovered_slot = inventory_slot_at(res, mouse_x_px, mouse_y_px)
        .filter(|&id| id >= 0 && (id as usize) < INVENTORY_SLOT_COUNT)
        .map(|id| id as usize);

    let crafting_label = crate::i18n_bridge::tr("container.crafting", "Crafting");
    draw_container_slots_and_overlays(
        &mut out,
        res,
        gui_left,
        gui_top,
        &INVENTORY_SLOT_POSITIONS,
        slots,
        hovered_slot,
        &[(crafting_label.as_ref(), 86, 16)],
        cursor_item,
        mouse_x_px,
        mouse_y_px,
        draw_hover_tooltip,
    );

    out.prune_empty();
    out
}

/// Builds the centered player inventory with:
/// - Potion effect cards rendered BEHIND slots, cursor, and tooltips
/// - Authentic `empty_armor_slot_*` `ItemAtlas` icons for empty armor slots `5..=8` when
///   `empty_armor_uvs` is `Some([helm_uv, chest_uv, legs_uv, boots_uv])` (draws nothing when `None`)
/// - Cursor-held item & hover tooltip split into the second `Option<ScreenDrawBatches>` for
///   Pass 6c (`FrameExtras::post_doll_batches`) so they ALWAYS render ON TOP of the 3D Paper Doll!
#[allow(clippy::too_many_arguments)]
pub fn build_inventory_screen_full(
    res: ScaledResolution,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    draw_hover_tooltip: bool,
    effects: &[ActiveEffectCard],
    empty_armor_uvs: Option<[[f32; 4]; 4]>,
) -> (ScreenDrawBatches, Option<ScreenDrawBatches>) {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return (out, None);
    }

    let gui_scale = res.scale_factor as f32;
    let (gui_left, gui_top) = inventory_origin(res);

    // 1. Translucent dark backdrop
    push_screen_backdrop(&mut out, res);

    // 2. Centered 176x166 `inventory.png` panel
    push_scaled_textured_rect(
        out.batch_mut(ScreenTexture::GuiInventory),
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        INVENTORY_HEIGHT,
        UV_INVENTORY_BG,
        WHITE,
        gui_scale,
    );

    // 2a. Potion effect cards drawn BEHIND slots, cursor, and tooltips
    if !effects.is_empty() {
        push_inventory_potion_cards(&mut out, res, gui_left, gui_top, effects);
    }

    // 2b. Authentic vanilla `empty_armor_slot_*` icons from `ItemAtlas` for empty slots 5..=8
    let armor_positions = [
        INVENTORY_SLOT_POSITIONS[5],
        INVENTORY_SLOT_POSITIONS[6],
        INVENTORY_SLOT_POSITIONS[7],
        INVENTORY_SLOT_POSITIONS[8],
    ];
    push_empty_armor_icons(
        &mut out,
        gui_left,
        gui_top,
        &armor_positions,
        slots,
        empty_armor_uvs,
        gui_scale,
    );

    // 3. Slots + hover highlight + foreground label (WITHOUT cursor/tooltip so Pass 6c draws them over Paper Doll)
    let hovered_slot = inventory_slot_at_with_origin(res, gui_left, gui_top, mouse_x_px, mouse_y_px)
        .filter(|&id| id >= 0 && (id as usize) < INVENTORY_SLOT_COUNT)
        .map(|id| id as usize);

    let crafting_label = crate::i18n_bridge::tr("container.crafting", "Crafting");
    draw_container_slots_and_overlays(
        &mut out,
        res,
        gui_left,
        gui_top,
        &INVENTORY_SLOT_POSITIONS,
        slots,
        hovered_slot,
        &[(crafting_label.as_ref(), 86, 16)],
        None,
        mouse_x_px,
        mouse_y_px,
        false,
    );
    out.prune_empty();

    // 4. Pass 6c post-Paper-Doll overlay: cursor item + hovered tooltip (drawn ON TOP of Steve!)
    let mut post_doll = ScreenDrawBatches::new();
    if let Some(cursor) = cursor_item
        && !cursor.is_empty()
        && let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px)
    {
        draw_single_item_with_glint(&mut post_doll, mouse_gui_x - 8, mouse_gui_y - 8, cursor, gui_scale);
    } else if draw_hover_tooltip
        && let Some(idx) = hovered_slot
        && let Some(item) = slots.get(idx)
        && !item.is_empty()
        && let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px)
    {
        let mut lines: Vec<String> = Vec::new();
        if !item.display_name.is_empty() {
            lines.push(item.display_name.clone());
        }
        for l in &item.lore {
            lines.push(l.clone());
        }
        if !lines.is_empty() {
            push_vanilla_tooltip(&mut post_doll, res, &lines, mouse_gui_x, mouse_gui_y);
        }
    }
    post_doll.prune_empty();
    let post_opt = if post_doll.batches.is_empty() {
        None
    } else {
        Some(post_doll)
    };
    (out, post_opt)
}

pub use crate::components::items::draw_single_item_with_glint;

/// Builds 1-to-1 vanilla 1.8.9 `GuiChest` (`generic_54.png`) draw batches.
pub fn build_chest_screen(
    res: ScaledResolution,
    title: &str,
    rows: u8,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_chest_screen_ex(res, title, rows, slots, cursor_item, mouse_x_px, mouse_y_px, true)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiChest` draw batches with optional built-in hover tooltip.
#[allow(clippy::too_many_arguments)]
pub fn build_chest_screen_ex(
    res: ScaledResolution,
    title: &str,
    rows: u8,
    slots: &[SlotItem],
    cursor_item: Option<&SlotItem>,
    mouse_x_px: f32,
    mouse_y_px: f32,
    draw_hover_tooltip: bool,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return out;
    }

    let gui_scale = res.scale_factor as f32;
    let r = clamp_chest_rows(rows);
    let (gui_left, gui_top, y_size) = chest_layout(res, r);
    let top_h = (r as i32) * 18 + 17;

    // 1. Translucent dark backdrop
    push_screen_backdrop(&mut out, res);

    // 2. `generic_54.png` top (`rows*18 + 17`) + bottom player inventory (`96px`)
    let panel = out.batch_mut(ScreenTexture::GuiGeneric54);
    push_scaled_textured_rect(
        panel,
        gui_left,
        gui_top,
        CONTAINER_WIDTH,
        top_h,
        sprite_uv(0, 0, CONTAINER_WIDTH as u32, top_h as u32),
        WHITE,
        gui_scale,
    );
    push_scaled_textured_rect(
        panel,
        gui_left,
        gui_top + top_h,
        CONTAINER_WIDTH,
        96,
        UV_GENERIC_54_BOTTOM,
        WHITE,
        gui_scale,
    );

    // 3. Collect exact ContainerChest slot coordinates
    let total_slots = chest_slot_count(r);
    let mut positions = Vec::with_capacity(total_slots);
    for idx in 0..total_slots {
        if let Some(pos) = chest_slot_pos(r, idx) {
            positions.push(pos);
        }
    }

    let hovered_slot = chest_slot_at(res, r, mouse_x_px, mouse_y_px)
        .filter(|&id| id >= 0 && (id as usize) < total_slots)
        .map(|id| id as usize);

    let chest_title = crate::extra_containers_ui::resolve_container_title(
        title,
        "container.chest",
        "Chest",
    );
    let inv_label = crate::i18n_bridge::tr("container.inventory", "Inventory");
    draw_container_slots_and_overlays(
        &mut out,
        res,
        gui_left,
        gui_top,
        &positions,
        slots,
        hovered_slot,
        &[
            (chest_title.as_ref(), 8, 6),
            (inv_label.as_ref(), 8, y_size - 96 + 2),
        ],
        cursor_item,
        mouse_x_px,
        mouse_y_px,
        draw_hover_tooltip,
    );

    out.prune_empty();
    out
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiChat` bottom input bar (`(2, sh - 14, sw - 4, 12)`).
pub fn build_chat_screen(
    res: ScaledResolution,
    chat: &ChatInputState,
    time_secs: f64,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // 1. Translucent bar at (2, sh - 14, sw - 4, 12) — GuiChat.java:203
    let bar_w = (gui_width - 4).max(1) as f32;
    out.batch_mut(ScreenTexture::Solid).push_rect(
        2.0 * gui_scale,
        ((gui_height - 14) as f32) * gui_scale,
        bar_w * gui_scale,
        12.0 * gui_scale,
        CHAT_INPUT_BG_COLOR,
    );

    // 2. Typed text at (4, sh - 12) — GuiChat.java:39 + GuiTextField horizontal scroll so long
    //    messages stay inside the bar width `(sw - 4)` with full BMP Unicode support.
    let text_x = 4.0 * gui_scale;
    let text_y = ((gui_height - 12) as f32) * gui_scale;
    let char_count = chat.text.chars().count();
    let clamped_cursor = chat.cursor.min(char_count);
    let max_text_w_gui = (bar_w - 10.0).max(16.0);

    let mut scroll_char = 0usize;
    if !chat.text.is_empty() {
        let prefix_end = char_to_byte_idx(&chat.text, clamped_cursor);
        let full_prefix_w = crate::quad::measure_unicode_text(1.0, &chat.text[..prefix_end]);
        if full_prefix_w > max_text_w_gui {
            let mut cur_start = 0usize;
            while cur_start < clamped_cursor {
                let b0 = char_to_byte_idx(&chat.text, cur_start);
                if crate::quad::measure_unicode_text(1.0, &chat.text[b0..prefix_end])
                    <= max_text_w_gui
                {
                    break;
                }
                cur_start += 1;
            }
            scroll_char = cur_start;
        }
    }
    let vis_start_byte = char_to_byte_idx(&chat.text, scroll_char);
    let mut vis_end_char = scroll_char;
    let mut vis_w_gui = 0.0_f32;
    for ch in chat.text[vis_start_byte..].chars() {
        let mut buf = [0u8; 4];
        let cw = crate::quad::measure_unicode_text(1.0, ch.encode_utf8(&mut buf));
        if vis_w_gui + cw > max_text_w_gui && vis_end_char > scroll_char {
            break;
        }
        vis_w_gui += cw;
        vis_end_char += 1;
    }
    let vis_end_byte = char_to_byte_idx(&chat.text, vis_end_char);
    let visible_slice = &chat.text[vis_start_byte..vis_end_byte];

    if !visible_slice.is_empty() {
        push_screen_text(
            &mut out,
            text_x,
            text_y,
            gui_scale,
            visible_slice,
            BUTTON_TEXT_NORMAL,
            true,
        );
    }

    // 3. Blinking cursor (`_` at end of line when under max length, vertical bar mid-line — GuiTextField.java:357-376)
    let blink_on = if time_secs.is_finite() {
        ((time_secs.abs() / 0.3) as u64).is_multiple_of(2)
    } else {
        true
    };
    if blink_on {
        let prefix_end = char_to_byte_idx(&chat.text, clamped_cursor);
        let prefix_w = crate::quad::measure_unicode_text(gui_scale, &chat.text[vis_start_byte..prefix_end]);
        let use_vertical_bar = clamped_cursor < char_count || char_count >= CHAT_MAX_LEN;
        if !use_vertical_bar {
            out.batch_mut(ScreenTexture::FontAscii).push_text(
                text_x + prefix_w,
                text_y,
                gui_scale,
                "_",
                BUTTON_TEXT_NORMAL,
                true,
            );
        } else {
            out.batch_mut(ScreenTexture::Solid).push_rect(
                text_x + prefix_w - 1.0 * gui_scale,
                ((gui_height - 13) as f32) * gui_scale,
                1.0 * gui_scale,
                11.0 * gui_scale,
                CHAT_CURSOR_BAR_COLOR,
            );
        }
    }

    out.prune_empty();
    out
}

/// Builds the centered pause menu.
pub fn build_pause_screen(
    res: ScaledResolution,
    state: &PauseMenuState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_styled_pause_screen(res, state, mouse_x_px, mouse_y_px, None)
}

pub fn build_styled_pause_screen(
    res: ScaledResolution,
    state: &PauseMenuState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    style: Option<crate::options_view::ButtonStyle>,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;
    let hovered = pause_button_at(res, mouse_x_px, mouse_y_px);

    // 1. Translucent dark backdrop
    push_screen_backdrop(&mut out, res);

    // 2. Vanilla `widgets.png` buttons (`(0, 46)` disabled, `(0, 66)` normal, `(0, 86)` hovered)
    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for action in PAUSE_ACTIONS {
        let (bx, by, bw, bh) = pause_button_rect(res, action);
        let enabled = state.is_button_enabled(action);
        if let Some(style) = style {
            let bounds = [bx, by, bw, bh].map(|v| v as f32 * gui_scale);
            let hover = f32::from(enabled && hovered == Some(action));
            crate::options_view::custom_button(widgets, bounds, gui_scale, style, hover, !enabled, None);
            continue;
        }
        let uv = if !enabled {
            UV_BUTTON_DISABLED
        } else if hovered == Some(action) {
            UV_BUTTON_HOVERED
        } else {
            UV_BUTTON_NORMAL
        };
        push_vanilla_button_bg(widgets, bx, by, bw, bh, uv, gui_scale);
    }

    // Keep the heading attached to the buttons at every GUI scale.
    let title = crate::i18n_bridge::tr("menu.game", "Game menu");
    crate::components::text::push_centered_title_screen(
        &mut out, gui_width, pause_button_rect(res, PauseAction::BackToGame).1 - 22, &title, gui_scale,
    );

    let back_label = crate::i18n_bridge::tr("menu.returnToGame", "Back to Game");
    let ach_label = crate::i18n_bridge::tr("gui.achievements", "Achievements");
    let stats_label = crate::i18n_bridge::tr("gui.stats", "Statistics");
    let opts_label = crate::i18n_bridge::tr("menu.options", "Options...");
    let lan_label = crate::i18n_bridge::tr("menu.shareToLan", "Open to LAN");
    let disconnect_label = if state.is_singleplayer {
        crate::i18n_bridge::tr("menu.returnToMenu", "Save and Quit to Title")
    } else {
        crate::i18n_bridge::tr("menu.disconnect", "Disconnect")
    };
    for (action, label) in [
        (PauseAction::BackToGame, back_label.as_ref()),
        (PauseAction::Achievements, ach_label.as_ref()),
        (PauseAction::Statistics, stats_label.as_ref()),
        (PauseAction::Options, opts_label.as_ref()),
        (PauseAction::OpenToLan, lan_label.as_ref()),
        (PauseAction::Disconnect, disconnect_label.as_ref()),
    ] {
        let (bx, by, bw, bh) = pause_button_rect(res, action);
        let enabled = state.is_button_enabled(action);
        let dark = style.is_some_and(|style| style.dark_text());
        let text_color = if dark {
            [0.055, 0.06, 0.09, if enabled { 1. } else { 0.60 }]
        } else if !enabled {
            BUTTON_TEXT_DISABLED
        } else if style.is_some_and(|s| s.modern) {
            WHITE
        } else if hovered == Some(action) {
            BUTTON_TEXT_HOVERED
        } else {
            BUTTON_TEXT_NORMAL
        };
        if crate::options_view::push_modern_label(&mut out, [bx, by, bw, bh], gui_scale, label, text_color) {
            continue;
        }
        let label_w = crate::quad::measure_unicode_text(1.0, label);
        let lx = ((bx as f32) + ((bw as f32) - label_w) * 0.5) * gui_scale;
        let ly = ((by + (bh - 8) / 2) as f32) * gui_scale;
        push_screen_text(&mut out, lx, ly, gui_scale, label, text_color, !dark);
    }

    out.prune_empty();
    out
}

/// Renders mixed ASCII + multi-page Unicode BMP (`U+0000..=U+FFFF`) text with full vanilla `§`
/// formatting and `force_unicode_font()` support into [`ScreenDrawBatches`], automatically routing:
/// - CP437 glyphs (when `!force_unicode_font()`) -> [`ScreenTexture::FontAscii`] (`font/ascii.png`)
/// - Cyrillic (`U+0400..=U+04FF`) -> [`ScreenTexture::FontUnicode04`] (`font/unicode_page_04.png`)
/// - All other Unicode BMP pages -> [`ScreenTexture::FontUnicodePage`] (`font/unicode_page_XX.png`)
/// - Underline (`§n`) & strikethrough (`§m`) bars -> [`ScreenTexture::Solid`]
///
/// Returns the total horizontal advance width in pixels (matching [`crate::quad::measure_unicode_text`]).
pub fn push_screen_text(
    batches: &mut ScreenDrawBatches,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    color: [f32; 4],
    shadow: bool,
) -> f32 {
    if text.is_empty() || !x.is_finite() || !y.is_finite() || !scale.is_finite() || scale <= 0.0 {
        return 0.0;
    }
    let mut ascii = UiDrawList::new();
    let mut unicode_pages = std::collections::BTreeMap::new();
    let mut solid = UiDrawList::new();
    let width = crate::quad::push_unicode_text_paged(
        &mut ascii,
        &mut unicode_pages,
        Some(&mut solid),
        x,
        y,
        scale,
        text,
        color,
        shadow,
    );
    batches.push(ScreenTexture::FontAscii, ascii);
    for (page, list) in unicode_pages {
        batches.push(ScreenTexture::for_unicode_page(page), list);
    }
    batches.push(ScreenTexture::Solid, solid);
    width
}

#[derive(Clone, Copy, Default, Debug)]
pub struct TooltipScroll {
    key: u64,
    offset: usize,
    pub active: bool,
}

thread_local! {
    static TOOLTIP: std::cell::Cell<Option<(TooltipScroll, i32)>> = const { std::cell::Cell::new(None) };
}

/// Only the current inventory build receives the wheel delta, including nested container renderers.
pub fn with_tooltip_scroll<R>(mut state: TooltipScroll, wheel: i32, build: impl FnOnce() -> R) -> (R, TooltipScroll) {
    state.active = false;
    let previous = TOOLTIP.replace(Some((state, wheel)));
    let result = build();
    let (state, _) = TOOLTIP.replace(previous).unwrap();
    (result, if state.active { state } else { TooltipScroll::default() })
}

fn tooltip_page(lines: &[String], height: i32) -> &[String] {
    use std::hash::{Hash, Hasher};
    let limit = ((height - 16) / 10).max(1) as usize;
    if lines.len() <= limit { return lines; }
    let Some((mut state, wheel)) = TOOLTIP.get() else { return lines };
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    lines.hash(&mut hash);
    if state.key != hash.finish() {
        state.key = hash.finish();
        state.offset = 0;
    }
    state.active = true;
    state.offset = state.offset.saturating_add_signed(-(wheel as isize)).min(lines.len() - limit);
    TOOLTIP.set(Some((state, 0)));
    &lines[state.offset..state.offset + limit]
}


/// Renders the exact vanilla 1.8.9 purple-bordered hover tooltip (`GuiScreen.drawHoveringText`).
///
/// Uses `#100010F0` notched background and `#5000FF80` -> `#28007F80` vertical gradient border.
pub fn push_vanilla_tooltip(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    lines: &[String],
    mouse_gui_x: i32,
    mouse_gui_y: i32,
) {
    if lines.is_empty() || res.scale_factor == 0 {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    let lines = tooltip_page(lines, gui_height);
    let mut max_w = 0i32;
    for line in lines {
        max_w = max_w.max(crate::quad::measure_unicode_text(1.0, line).ceil() as i32);
    }

    let mut tx = mouse_gui_x + 12;
    let mut ty = mouse_gui_y - 12;
    let mut box_h = 8i32;
    if lines.len() > 1 {
        box_h += 2 + ((lines.len() as i32) - 1) * 10;
    }

    // Exact GuiScreen.java:144-150 screen clamping + top/left safety floor
    if tx + max_w > gui_width {
        tx -= 28 + max_w;
    }
    if ty + box_h + 6 > gui_height {
        ty = gui_height - box_h - 6;
    }
    if tx < 4 {
        tx = 4;
    }
    if ty < 4 {
        ty = 4;
    }

    // Background (`#100010F0`): 5 notched quads matching GuiScreen.java:155-159
    let solid = out.batch_mut(ScreenTexture::Solid);
    push_scaled_rect(solid, tx - 3, ty - 4, max_w + 6, 1, TOOLTIP_BG_COLOR, gui_scale);
    push_scaled_rect(solid, tx - 3, ty + box_h + 3, max_w + 6, 1, TOOLTIP_BG_COLOR, gui_scale);
    push_scaled_rect(solid, tx - 3, ty - 3, max_w + 6, box_h + 6, TOOLTIP_BG_COLOR, gui_scale);
    push_scaled_rect(solid, tx - 4, ty - 3, 1, box_h + 6, TOOLTIP_BG_COLOR, gui_scale);
    push_scaled_rect(solid, tx + max_w + 3, ty - 3, 1, box_h + 6, TOOLTIP_BG_COLOR, gui_scale);

    // Purple vertical gradient border (`#5000FF80` -> `#28007F80`): GuiScreen.java:160-165
    push_scaled_gradient_rect(
        solid,
        tx - 3,
        ty - 2,
        1,
        box_h + 4,
        TOOLTIP_BORDER_TOP_COLOR,
        TOOLTIP_BORDER_BOTTOM_COLOR,
        gui_scale,
    );
    push_scaled_gradient_rect(
        solid,
        tx + max_w + 2,
        ty - 2,
        1,
        box_h + 4,
        TOOLTIP_BORDER_TOP_COLOR,
        TOOLTIP_BORDER_BOTTOM_COLOR,
        gui_scale,
    );
    push_scaled_rect(solid, tx - 3, ty - 3, max_w + 6, 1, TOOLTIP_BORDER_TOP_COLOR, gui_scale);
    push_scaled_rect(
        solid,
        tx - 3,
        ty + box_h + 2,
        max_w + 6,
        1,
        TOOLTIP_BORDER_BOTTOM_COLOR,
        gui_scale,
    );

    // Tooltip text lines with vanilla drop shadow & full Unicode/Cyrillic support: GuiScreen.java:167-175
    // Vanilla `drawHoveringText` passes `-1` (`WHITE`) for ALL lines (lore gray comes from `§7`/`§5` codes).
    let mut line_y = ty;
    for (idx, line) in lines.iter().enumerate() {
        push_screen_text(out, (tx as f32) * gui_scale, (line_y as f32) * gui_scale, gui_scale, line, WHITE, true);
        if idx == 0 {
            line_y += 2;
        }
        line_y += 10;
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Draws crisp `16×16` vanilla `empty_armor_slot_*` (`helmet`, `chestplate`, `leggings`, `boots`)
/// icons from [`ScreenTexture::ItemAtlas`] into empty armor slots `5..=8` with `WHITE` color.
///
/// When `empty_armor_uvs` is `None`, draws nothing (zero fake procedural gray rectangles).
pub fn push_empty_armor_icons(
    out: &mut ScreenDrawBatches,
    gui_left: i32,
    gui_top: i32,
    armor_slot_positions: &[(i32, i32); 4],
    slots: &[SlotItem],
    empty_armor_uvs: Option<[[f32; 4]; 4]>,
    gui_scale: f32,
) {
    let Some(uvs) = empty_armor_uvs else {
        return;
    };
    let mut any_empty = false;
    for slot_idx in 5..=8 {
        if slots.get(slot_idx).is_none_or(SlotItem::is_empty) {
            any_empty = true;
            break;
        }
    }
    if !any_empty {
        return;
    }

    let atlas = out.batch_mut(ScreenTexture::ItemAtlas);
    for (armor_idx, &(sx, sy)) in armor_slot_positions.iter().enumerate() {
        let slot_idx = 5 + armor_idx;
        if slots.get(slot_idx).is_none_or(SlotItem::is_empty) {
            push_scaled_textured_rect(
                atlas,
                gui_left + sx,
                gui_top + sy,
                16,
                16,
                uvs[armor_idx],
                WHITE,
                gui_scale,
            );
        }
    }
}

/// Pushes an alpha-masked enchantment glint quad into the item's own texture atlas draw list
/// (`ItemAtlas` / `BlockAtlas` / `BlockIconAtlas`) with the item's exact `[u0, v0, u1, v1]` UV
/// and `ITEM_GLINT_MASKED_COLOR` (`[0.502, 0.251, 0.800, -1.0]`).
#[inline]
pub fn push_item_glint_textured(list: &mut UiDrawList, gx: i32, gy: i32, uv: [f32; 4], gui_scale: f32) {
    push_scaled_textured_rect(list, gx, gy, 16, 16, uv, ITEM_GLINT_MASKED_COLOR, gui_scale);
}

/// Pushes the exact vanilla 1.8.9 `RenderItem.renderItemOverlayIntoGUI` 13px durability bar
/// (`RenderItem.java:378-390`) at `(gx + 2, gy + 13)` for remaining fraction `durability_frac`
/// in `0.0..=1.0`.
pub fn push_item_durability_bar(
    list: &mut UiDrawList,
    gx: i32,
    gy: i32,
    durability_frac: f32,
    gui_scale: f32,
) {
    if !durability_frac.is_finite() {
        return;
    }
    let frac = durability_frac.clamp(0.0, 1.0);
    let bar_w = (frac * 13.0).round().clamp(0.0, 13.0) as i32;
    let i = (frac * 255.0).round().clamp(0.0, 255.0) as i32;
    let red = 255 - i;

    // 13×2 solid black background
    push_scaled_rect(list, gx + 2, gy + 13, 13, 2, [0.0, 0.0, 0.0, 1.0], gui_scale);
    // 12×1 dark recessed trough: rgb((255 - i) / 4, 64, 0)
    push_scaled_rect(
        list,
        gx + 2,
        gy + 13,
        12,
        1,
        [(red / 4) as f32 / 255.0, 64.0 / 255.0, 0.0, 1.0],
        gui_scale,
    );
    // Colored durability fill: rgb(255 - i, i, 0)
    if bar_w > 0 {
        push_scaled_rect(
            list,
            gx + 2,
            gy + 13,
            bar_w,
            1,
            [red as f32 / 255.0, i as f32 / 255.0, 0.0, 1.0],
            gui_scale,
        );
    }
}

/// Exact vanilla 1.8.9 `RenderItem.renderItemOverlayIntoGUI` (`RenderItem.java:364-376`):
/// renders `item.count_override` (e.g. `"§e64"` / `"§e0"`) when present, otherwise renders
/// `item.count` ONLY when `item.count != 1` (single-item slots show NO `"1"` label).
pub(crate) fn push_item_count(item: &SlotItem, gx: i32, gy: i32, gui_scale: f32, font: &mut UiDrawList) {
    let owned;
    let text: &str = if let Some(override_text) = item.count_override.as_deref() {
        override_text
    } else if item.count != 1 {
        owned = item.count.to_string();
        &owned
    } else {
        return;
    };
    let tw = measure_text(1.0, text);
    // Exact vanilla RenderItem.renderItemOverlayIntoGUI: x + 19 - 2 - strWidth, y + 6 + 3
    let tx = ((gx + 17) as f32 - tw) * gui_scale;
    let ty = ((gy + 9) as f32) * gui_scale;
    font.push_text(tx, ty, gui_scale, text, WHITE, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vanilla_hud::calc_gui_scale;

    fn quad_uvs(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
        let base = quad_idx * 4;
        [
            list.vertices[base].uv[0],
            list.vertices[base].uv[1],
            list.vertices[base + 2].uv[0],
            list.vertices[base + 2].uv[1],
        ]
    }

    #[test]
    fn centered_pause_menu_layout_and_button_ids() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_width = res.scaled_width as i32; // 427
        let gui_height = res.scaled_height as i32; // 240
        let gui_scale = res.scale_factor as f32;

        // Verify exact vanilla 1.8.9 GuiIngameMenu.java button IDs and rectangles
        assert_eq!(PauseAction::BackToGame.button_id(), 4);
        assert_eq!(PauseAction::Achievements.button_id(), 5);
        assert_eq!(PauseAction::Statistics.button_id(), 6);
        assert_eq!(PauseAction::Options.button_id(), 0);
        assert_eq!(PauseAction::OpenToLan.button_id(), 7);
        assert_eq!(PauseAction::Disconnect.button_id(), 1);

        assert_eq!(
            pause_button_rect(res, PauseAction::BackToGame),
            (gui_width / 2 - 100, gui_height / 2 - 58, 200, 20)
        );
        assert_eq!(
            pause_button_rect(res, PauseAction::Achievements),
            (gui_width / 2 - 100, gui_height / 2 - 34, 98, 20)
        );
        assert_eq!(
            pause_button_rect(res, PauseAction::Statistics),
            (gui_width / 2 + 2, gui_height / 2 - 34, 98, 20)
        );
        assert_eq!(
            pause_button_rect(res, PauseAction::Options),
            (gui_width / 2 - 100, gui_height / 2 + 14, 98, 20)
        );
        assert_eq!(
            pause_button_rect(res, PauseAction::OpenToLan),
            (gui_width / 2 + 2, gui_height / 2 + 14, 98, 20)
        );
        assert_eq!(
            pause_button_rect(res, PauseAction::Disconnect),
            (gui_width / 2 - 100, gui_height / 2 + 38, 200, 20)
        );

        // Blank middle row hits no button
        let gap_y = gui_height / 2;
        assert_eq!(pause_button_at(res, ((gui_width / 2) as f32) * gui_scale, (gap_y as f32) * gui_scale), None);

        // 4px center gap between 98px paired buttons hits no button
        let pair_y = gui_height / 2 - 24;
        assert_eq!(pause_button_at(res, ((gui_width / 2) as f32) * gui_scale, (pair_y as f32) * gui_scale), None);

        // Multiplayer default: Open to LAN is disabled, Disconnect label is "Disconnect"
        let mp = PauseMenuState::default();
        assert!(!mp.open_to_lan_enabled());
        assert_eq!(mp.disconnect_label(), "Disconnect");
        let (lx, ly, lw, lh) = pause_button_rect(res, PauseAction::OpenToLan);
        assert_eq!(
            pause_button_at_for_state(
                res,
                &mp,
                ((lx + lw / 2) as f32) * gui_scale,
                ((ly + lh / 2) as f32) * gui_scale
            ),
            None
        );

        // Singleplayer (not yet LAN): Open to LAN enabled, Disconnect reads "Save and Quit to Title"
        let sp = PauseMenuState {
            is_singleplayer: true,
            is_lan_open: false,
        };
        assert!(sp.open_to_lan_enabled());
        assert_eq!(sp.disconnect_label(), "Save and Quit to Title");
        assert_eq!(
            pause_button_at_for_state(
                res,
                &sp,
                ((lx + lw / 2) as f32) * gui_scale,
                ((ly + lh / 2) as f32) * gui_scale
            ),
            Some(PauseAction::OpenToLan)
        );

        // Widgets quad count: 2 full-width buttons (1 quad each) + 4 half-width 98px buttons (2 quads each) = 10 quads
        let (ox, oy, ow, oh) = pause_button_rect(res, PauseAction::Options);
        let batches = build_pause_screen(
            res,
            &mp,
            ((ox + ow / 2) as f32) * gui_scale,
            ((oy + oh / 2) as f32) * gui_scale,
        );
        let widgets = batches
            .batches
            .iter()
            .find(|(tex, _)| *tex == ScreenTexture::GuiWidgets)
            .map(|(_, list)| list)
            .expect("pause screen must include GuiWidgets batch");
        assert_eq!(widgets.quad_count(), 10);
        // Quad 0: BackToGame (normal 200px)
        assert_eq!(quad_uvs(widgets, 0), UV_BUTTON_NORMAL);
        // Quads 1..=2: Achievements (normal 98px two-half)
        assert_eq!(quad_uvs(widgets, 1)[1], UV_BUTTON_NORMAL[1]);
        // Quads 3..=4: Statistics (normal 98px two-half)
        assert_eq!(quad_uvs(widgets, 3)[1], UV_BUTTON_NORMAL[1]);
        // Quads 5..=6: Options (hovered 98px two-half)
        assert_eq!(quad_uvs(widgets, 5)[1], UV_BUTTON_HOVERED[1]);
        assert_eq!(quad_uvs(widgets, 6)[1], UV_BUTTON_HOVERED[1]);
        // Quads 7..=8: OpenToLan (disabled 98px two-half in multiplayer)
        assert_eq!(quad_uvs(widgets, 7)[1], UV_BUTTON_DISABLED[1]);
        assert_eq!(quad_uvs(widgets, 8)[1], UV_BUTTON_DISABLED[1]);
        // Quad 9: Disconnect (normal 200px)
        assert_eq!(quad_uvs(widgets, 9), UV_BUTTON_NORMAL);
    }

    #[test]
    fn vanilla_inventory_and_chest_exact_uvs_and_tooltip_colors() {
        // Exact GuiScreen.java:154-161 ARGB constants
        assert_eq!(TOOLTIP_BG_COLOR, [16.0 / 255.0, 0.0, 16.0 / 255.0, 240.0 / 255.0]);
        assert_eq!(TOOLTIP_BORDER_TOP_COLOR, [80.0 / 255.0, 0.0, 1.0, 80.0 / 255.0]);
        assert_eq!(
            TOOLTIP_BORDER_BOTTOM_COLOR,
            [40.0 / 255.0, 0.0, 127.0 / 255.0, 80.0 / 255.0]
        );
        // Exact GuiInventory.png and generic_54.png UVs
        assert_eq!(UV_INVENTORY_BG, sprite_uv(0, 0, 176, 166));
        assert_eq!(UV_GENERIC_54_BOTTOM, sprite_uv(0, 126, 176, 96));
    }

    #[test]
    fn slot_durability_bar_glint_and_no_double_tooltip() {
        let res = calc_gui_scale(1280, 720, 0);
        let gui_scale = res.scale_factor as f32;
        let (gui_left, gui_top) = inventory_origin(res);
        let mut slots = vec![SlotItem::default(); INVENTORY_SLOT_COUNT];
        let mut sword = SlotItem::textured(
            276,
            1,
            ItemIconAtlas::Items,
            [0.0, 0.0, 0.0625, 0.0625],
            "Diamond Sword",
        );
        sword.durability_frac = Some(0.5);
        sword.has_glint = true;
        slots[36] = sword;

        let (sx, sy) = INVENTORY_SLOT_POSITIONS[36];
        let mx = ((gui_left + sx + 8) as f32) * gui_scale;
        let my = ((gui_top + sy + 8) as f32) * gui_scale;

        let with_tt = build_inventory_screen_ex(res, &slots, None, mx, my, true);
        let without_tt = build_inventory_screen_ex(res, &slots, None, mx, my, false);

        // Enchanted item glint MUST be alpha-masked in ItemAtlas (negative alpha -1.0), NEVER a solid purple square!
        assert!(
            !with_tt.batches.iter().any(|(t, l)| {
                *t == ScreenTexture::Solid
                    && l.vertices
                        .iter()
                        .any(|v| v.color == ITEM_GLINT_COLOR || v.color[3] < 0.0)
            }),
            "glint must never emit a solid purple square into ScreenTexture::Solid"
        );
        assert!(
            with_tt.batches.iter().any(|(t, l)| {
                *t == ScreenTexture::ItemAtlas
                    && l.vertices.chunks_exact(4).any(|q| {
                        q[0].color == ITEM_GLINT_MASKED_COLOR
                            && q[0].uv == [0.0, 0.0]
                            && q[2].uv == [0.0625, 0.0625]
                    })
            }),
            "enchanted textured item must emit alpha-masked glint quad in ItemAtlas with matching UV"
        );
        assert!(with_tt.batches.iter().any(|(t, l)| {
            *t == ScreenTexture::Solid && l.vertices.iter().any(|v| v.color == TOOLTIP_BG_COLOR)
        }));
        assert!(!without_tt.batches.iter().any(|(t, l)| {
            *t == ScreenTexture::Solid && l.vertices.iter().any(|v| v.color == TOOLTIP_BG_COLOR)
        }));

        // Potion with base liquid UV + overlay bottle UV emits alpha-masked glint on both layers in ItemAtlas,
        // and cursor-held enchanted item also emits alpha-masked glint in its own atlas (never Solid).
        let mut potion = SlotItem::textured(
            373,
            1,
            ItemIconAtlas::Items,
            [0.0625, 0.0, 0.125, 0.0625],
            "Potion of Speed",
        );
        potion.overlay_uv = Some([0.125, 0.0, 0.1875, 0.0625]);
        potion.has_glint = true;
        slots[37] = potion.clone();
        // Untextured swatch with has_glint=true must also never emit a solid purple square.
        let mut swatch_ench = SlotItem::swatch(403, 1, [0.5, 0.3, 0.8, 1.0], "Enchanted Book");
        swatch_ench.has_glint = true;
        slots[38] = swatch_ench;

        let with_potion = build_inventory_screen_ex(res, &slots, Some(&potion), mx, my, false);
        assert!(
            !with_potion.batches.iter().any(|(t, l)| {
                *t == ScreenTexture::Solid
                    && l.vertices
                        .iter()
                        .any(|v| v.color == ITEM_GLINT_COLOR || v.color[3] < 0.0)
            }),
            "potions, cursor items, and swatches must never emit solid purple glint quads"
        );
        let glint_quad_count: usize = with_potion
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::ItemAtlas)
            .map(|(_, l)| {
                l.vertices
                    .chunks_exact(4)
                    .filter(|q| q[0].color == ITEM_GLINT_MASKED_COLOR)
                    .count()
            })
            .sum();
        // 1 (sword) + 2 (slot 37 potion base+overlay) + 2 (cursor potion base+overlay) = 5 alpha-masked glint quads
        assert_eq!(glint_quad_count, 5);

        // Verify GuiContainer.isPointInRegion exact 1.8.9 bounds: [x-1, x+w+1) x [y-1, y+h+1)
        assert!(is_point_in_region(8, 84, 16, 16, 7, 83));
        assert!(is_point_in_region(8, 84, 16, 16, 24, 100));
        assert!(!is_point_in_region(8, 84, 16, 16, 6, 84));
        assert!(!is_point_in_region(8, 84, 16, 16, 25, 84));
        assert!(!is_point_in_region(8, 84, 16, 16, 8, 82));
        assert!(!is_point_in_region(8, 84, 16, 16, 8, 101));
    }

    #[test]
    fn inventory_potion_effect_cards_and_empty_armor_silhouettes() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_scale = res.scale_factor as f32;
        let (gui_left, gui_top) = inventory_origin(res);

        // Duration formatting
        assert_eq!(format_potion_duration(0), "0:00");
        assert_eq!(format_potion_duration(125 * 20), "2:05");
        assert_eq!(format_potion_duration(32767), "**:**");

        // Empty effects produces empty batches
        assert!(build_inventory_potion_cards(res, gui_left, gui_top, &[]).is_empty());

        // 2 active effects: Speed II + Fire Resistance (permanent)
        let effects = vec![
            ActiveEffectCard {
                effect_id: 1,
                name: "Speed".to_string(),
                amplifier: 1,
                duration_ticks: 185 * 20, // 3:05
                icon_index: None,
            },
            ActiveEffectCard {
                effect_id: 12,
                name: "Fire Resistance".to_string(),
                amplifier: 0,
                duration_ticks: 32767,
                icon_index: None,
            },
        ];
        let cards = build_inventory_potion_cards(res, gui_left, gui_top, &effects);
        assert!(!cards.is_empty());
        let inv_batches: Vec<&UiDrawList> = cards
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::GuiInventory)
            .map(|(_, l)| l)
            .collect();
        // Per-card painter's order: 2 separate GuiInventory batches (each 1 bg + 1 icon = 2 quads)
        assert_eq!(inv_batches.len(), 2);
        assert_eq!(inv_batches[0].quad_count(), 2);
        assert_eq!(quad_uvs(inv_batches[0], 0), UV_EFFECT_CARD_BG);
        assert_eq!(quad_uvs(inv_batches[0], 1), sprite_uv(0, 198, 18, 18)); // Speed icon index 0
        assert_eq!(inv_batches[1].quad_count(), 2);
        assert_eq!(quad_uvs(inv_batches[1], 0), UV_EFFECT_CARD_BG);
        assert_eq!(quad_uvs(inv_batches[1], 1), sprite_uv(7 * 18, 198 + 18, 18, 18)); // Fire Res icon index 15

        // Verify card 0 sits at (gl - 124, gt) with 140px width and card 1 sits 33px lower
        assert_eq!(inv_batches[0].vertices[0].pos, [((gui_left - 124) as f32) * gui_scale, (gui_top as f32) * gui_scale]);
        assert_eq!(
            inv_batches[0].vertices[2].pos[0] - inv_batches[0].vertices[0].pos[0],
            140.0 * gui_scale
        );
        assert_eq!(
            inv_batches[1].vertices[0].pos,
            [((gui_left - 124) as f32) * gui_scale, ((gui_top + 33) as f32) * gui_scale]
        );

        // Vertical compression when > 5 effects (6 effects -> step = 132 / 5 = 26)
        let six_effects: Vec<ActiveEffectCard> = (0..6)
            .map(|i| ActiveEffectCard {
                effect_id: 1 + i,
                name: format!("Buff {i}"),
                amplifier: 0,
                duration_ticks: 200,
                icon_index: Some(i),
            })
            .collect();
        let compressed = build_inventory_potion_cards(res, gui_left, gui_top, &six_effects);
        let comp_invs: Vec<&UiDrawList> = compressed
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::GuiInventory)
            .map(|(_, l)| l)
            .collect();
        assert_eq!(comp_invs.len(), 6);
        assert_eq!(
            comp_invs[1].vertices[0].pos[1],
            ((gui_top + 26) as f32) * gui_scale
        );

        // Authentic `empty_armor_slot_*` ItemAtlas quads when `empty_armor_uvs` is `Some`;
        // draws NOTHING (no procedural gray rectangles) when `None` or when armor is equipped!
        let empty_slots = vec![SlotItem::default(); INVENTORY_SLOT_COUNT];
        let inv_no_uvs = build_inventory_screen(res, &empty_slots, None, 0.0, 0.0);
        assert!(
            !inv_no_uvs
                .batches
                .iter()
                .any(|(t, _)| *t == ScreenTexture::ItemAtlas),
            "empty_armor_uvs = None must emit zero ItemAtlas quads"
        );
        // Only backdrop quad in Solid (no procedural gray silhouette rectangles!)
        let solid_quads_no_uvs: usize = inv_no_uvs
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::Solid)
            .map(|(_, l)| l.quad_count())
            .sum();
        assert_eq!(
            solid_quads_no_uvs, 1,
            "only the backdrop gradient quad should be in Solid when no armor icons are provided"
        );

        let armor_uvs = [
            [0.0, 0.0, 0.0625, 0.0625],
            [0.0625, 0.0, 0.125, 0.0625],
            [0.125, 0.0, 0.1875, 0.0625],
            [0.1875, 0.0, 0.25, 0.0625],
        ];
        let (inv_with_uvs, _) = build_inventory_screen_full(
            res,
            &empty_slots,
            None,
            0.0,
            0.0,
            false,
            &[],
            Some(armor_uvs),
        );
        let armor_atlas = inv_with_uvs
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::ItemAtlas)
            .map(|(_, l)| l)
            .expect("empty_armor_uvs = Some must draw 4 ItemAtlas quads for empty slots 5..=8");
        assert_eq!(armor_atlas.quad_count(), 4);
        assert_eq!(quad_uvs(armor_atlas, 0), armor_uvs[0]);
        assert_eq!(quad_uvs(armor_atlas, 3), armor_uvs[3]);

        let mut full_armor_slots = vec![SlotItem::default(); INVENTORY_SLOT_COUNT];
        for idx in 5..=8 {
            full_armor_slots[idx] =
                SlotItem::swatch(310 + (idx as u16 - 5), 1, [0.3, 0.8, 0.9, 1.0], "Diamond Armor");
        }
        let (inv_equipped, _) = build_inventory_screen_full(
            res,
            &full_armor_slots,
            None,
            0.0,
            0.0,
            false,
            &[],
            Some(armor_uvs),
        );
        assert!(
            !inv_equipped
                .batches
                .iter()
                .any(|(t, _)| *t == ScreenTexture::ItemAtlas),
            "equipped armor slots must not draw empty armor icons"
        );
    }

    #[test]
    fn chest_screen_resolves_raw_enderchest_and_container_titles() {
        let _guard = crate::i18n_bridge::test_read_guard();
        let res = calc_gui_scale(1280, 720, 0);
        let slots = vec![SlotItem::default(); chest_slot_count(3)];

        let ender_raw = build_chest_screen_ex(res, "container.enderchest", 3, &slots, None, 0.0, 0.0, false);
        let ender_plain = build_chest_screen_ex(res, "Ender Chest", 3, &slots, None, 0.0, 0.0, false);
        let font_quads = |b: &ScreenDrawBatches| -> usize {
            b.batches
                .iter()
                .filter(|(t, _)| *t == ScreenTexture::FontAscii)
                .map(|(_, l)| l.quad_count())
                .sum()
        };
        assert_eq!(
            font_quads(&ender_raw),
            font_quads(&ender_plain),
            "raw 'container.enderchest' must resolve to 'Ender Chest'"
        );

        let double_raw = build_chest_screen_ex(res, "container.chestDouble", 6, &slots, None, 0.0, 0.0, false);
        let double_plain = build_chest_screen_ex(res, "Large Chest", 6, &slots, None, 0.0, 0.0, false);
        assert_eq!(font_quads(&double_raw), font_quads(&double_plain));
    }

    #[test]
    fn drag_split_preview_draws_highlight_behind_item_icon_hides_1_and_shows_yellow_cap() {
        let res = calc_gui_scale(1280, 720, 0);
        let mut slots = vec![SlotItem::default(); INVENTORY_SLOT_COUNT];

        // Slot 9: right-click drag preview of 1 Oak Plank (NO "1" text, icon + highlight behind!)
        let mut s9 = SlotItem::textured(5, 1, ItemIconAtlas::BlockIcons, [0.0, 0.0, 0.25, 0.25], "Oak Wood Planks");
        s9.drag_highlight = true;
        slots[9] = s9;

        // Slot 10: capped preview hitting 64 -> yellow "§e64"
        let mut s10 = SlotItem::textured(5, 64, ItemIconAtlas::BlockIcons, [0.0, 0.0, 0.25, 0.25], "Oak Wood Planks");
        s10.drag_highlight = true;
        s10.count_override = Some("§e64".to_string());
        slots[10] = s10;

        // Cursor with 0 remnant -> icon visible (count=1) + yellow "§e0"
        let mut cursor = SlotItem::textured(5, 1, ItemIconAtlas::BlockIcons, [0.0, 0.0, 0.25, 0.25], "Oak Wood Planks");
        cursor.count_override = Some("§e0".to_string());

        let (inv, post_doll) = build_inventory_screen_full(
            res,
            &slots,
            Some(&cursor),
            640.0,
            360.0,
            false,
            &[],
            None,
        );

        // Find drag highlight Solid batch (after backdrop & panel) and BlockIconAtlas batch
        let drag_solid_idx = inv
            .batches
            .iter()
            .position(|(t, l)| {
                *t == ScreenTexture::Solid
                    && l.vertices.iter().any(|v| v.color == DRAG_SPLIT_HIGHLIGHT_COLOR)
            })
            .expect("missing drag_highlight Solid batch");
        let icon_idx = inv
            .batches
            .iter()
            .position(|(t, _)| *t == ScreenTexture::BlockIconAtlas)
            .expect("missing BlockIconAtlas preview icon batch");
        assert!(
            drag_solid_idx < icon_idx,
            "vanilla GuiContainer.java:216-222 draws 0x80FFFFFF highlight BEHIND preview item icon"
        );
        assert_eq!(inv.batches[drag_solid_idx].1.quad_count(), 2);
        assert_eq!(inv.batches[icon_idx].1.quad_count(), 2);

        // Slot 9 (count=1, no override) emits ZERO count digits; Slot 10 ("§e64") emits 2 digits (4 quads with shadow)
        // plus "Crafting" label is emitted separately after slots.
        let slot_count_font = inv
            .batches
            .iter()
            .skip(icon_idx + 1)
            .find(|(t, _)| *t == ScreenTexture::FontAscii)
            .map(|(_, l)| l)
            .expect("missing slot count FontAscii batch");
        // Verify yellow (§e = [1.0, 1.0, 85/255, 1.0]) foreground vertex exists for "§e64"
        let yellow = crate::quad::minecraft_color_code('e').unwrap();
        assert!(
            slot_count_font
                .vertices
                .iter()
                .any(|v| (v.color[0] - yellow[0]).abs() < 1e-3 && (v.color[2] - yellow[2]).abs() < 1e-3),
            "capped drag-split preview must render yellow §e count"
        );

        // Post-doll cursor batch must include BOTH the cursor BlockIconAtlas icon AND yellow "§e0"
        let pd = post_doll.expect("expected post_doll batch for cursor");
        assert!(pd.batches.iter().any(|(t, l)| *t == ScreenTexture::BlockIconAtlas && l.quad_count() == 1));
        let cursor_font = pd
            .batches
            .iter()
            .find(|(t, _)| *t == ScreenTexture::FontAscii)
            .map(|(_, l)| l)
            .expect("missing cursor §e0 FontAscii batch");
        assert_eq!(cursor_font.quad_count(), 2, "cursor '§e0' = 1 glyph * (shadow + fg)");
        assert!(
            cursor_font
                .vertices
                .iter()
                .any(|v| (v.color[0] - yellow[0]).abs() < 1e-3 && (v.color[2] - yellow[2]).abs() < 1e-3),
            "cursor zero-remnant must render yellow §e0"
        );
    }

    #[test]
    fn push_screen_text_routes_ascii_cyrillic_and_style_bars() {
        let mut batches = ScreenDrawBatches::new();
        let w = push_screen_text(
            &mut batches,
            10.0,
            20.0,
            2.0,
            "§bHi §e§nПривет",
            WHITE,
            false,
        );
        let expected_w = crate::quad::measure_unicode_text(2.0, "§bHi §e§nПривет");
        assert!((w - expected_w).abs() < 1e-4);

        let ascii_quads: usize = batches
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::FontAscii)
            .map(|(_, l)| l.quad_count())
            .sum();
        let cyrillic_quads: usize = batches
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::FontUnicode04)
            .map(|(_, l)| l.quad_count())
            .sum();
        let solid_quads: usize = batches
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::Solid)
            .map(|(_, l)| l.quad_count())
            .sum();

        // "Hi" -> 2 ASCII quads, "Привет" -> 6 Cyrillic quads, 6 underlined Cyrillic chars -> 6 solid quads
        assert_eq!(ascii_quads, 2);
        assert_eq!(cyrillic_quads, 6);
        assert_eq!(solid_quads, 6);

        // Pure ASCII text does NOT emit a FontUnicode04 or Solid batch
        let mut ascii_only = ScreenDrawBatches::new();
        push_screen_text(&mut ascii_only, 0.0, 0.0, 1.0, "Hello", WHITE, true);
        assert_eq!(ascii_only.batches.len(), 1);
        assert_eq!(ascii_only.batches[0].0, ScreenTexture::FontAscii);
    }

    #[test]
    fn chat_input_full_cursor_editing_home_end_delete_insert_and_cyrillic() {
        let mut chat = ChatInputState::new();
        chat.insert_str("Привет мир");
        assert_eq!(chat.text, "Привет мир");
        assert_eq!(chat.cursor, 10);

        chat.move_home();
        assert_eq!(chat.cursor, 0);
        chat.delete_forward();
        assert_eq!(chat.text, "ривет мир");
        assert_eq!(chat.cursor, 0);
        chat.push_char('П');
        assert_eq!(chat.text, "Привет мир");
        assert_eq!(chat.cursor, 1);

        chat.move_end();
        assert_eq!(chat.cursor, 10);
        chat.move_left();
        chat.move_left();
        chat.move_left();
        assert_eq!(chat.cursor, 7);
        chat.insert_str("новый ");
        assert_eq!(chat.text, "Привет новый мир");
        assert_eq!(chat.cursor, 13);

        // Delete forward in the middle of UTF-8 text
        chat.delete_forward();
        assert_eq!(chat.text, "Привет новый ир");
        chat.move_right();
        assert_eq!(chat.cursor, 14);

        // Control chars stripped & CHAT_MAX_LEN enforced in insert_str
        let long = format!("!\n\t{}", "x".repeat(CHAT_MAX_LEN + 20));
        chat.insert_str(&long);
        assert_eq!(chat.text.chars().count(), CHAT_MAX_LEN);
        assert!(!chat.text.contains('\n') && !chat.text.contains('\t'));

        // Rendering Cyrillic chat routes to FontUnicode04 and places vertical bar mid-line
        let res = calc_gui_scale(1280, 720, 0);
        let mut cyr_chat = ChatInputState::new();
        cyr_chat.insert_str("Привет");
        cyr_chat.move_home();
        cyr_chat.move_right();
        let batches = build_chat_screen(res, &cyr_chat, 0.0);
        assert!(
            batches
                .batches
                .iter()
                .any(|(t, _)| *t == ScreenTexture::FontUnicode04),
            "Cyrillic chat input must emit FontUnicode04 batch"
        );
        assert!(
            batches.batches.iter().any(|(t, l)| {
                *t == ScreenTexture::Solid
                    && l.vertices.iter().any(|v| v.color == CHAT_CURSOR_BAR_COLOR)
            }),
            "mid-line cursor must emit solid vertical bar"
        );
    }

    #[test]
    fn enchanting_sga_font_atlas_emits_textured_font_sga_batch() {
        use crate::extra_containers_ui::{EnchantingUiState, build_enchanting_screen};

        let res = calc_gui_scale(1280, 720, 0);
        let mut state = EnchantingUiState::default();
        state.xp_seed = 12345;
        state.player_level = 30;
        state.lapis_count = 3;
        state.options[0].level_cost = 4;
        state.options[1].level_cost = 12;
        state.options[2].level_cost = 30;
        let slots = vec![SlotItem::default(); 38];
        let batches = build_enchanting_screen(res, &state, &slots, None, 0.0, 0.0);

        let sga_quads: usize = batches
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::FontSga)
            .map(|(_, l)| l.quad_count())
            .sum();
        assert!(
            sga_quads >= 10,
            "expected textured FontSga rune quads across 3 enchanting rows, got {}",
            sga_quads
        );
    }

    #[test]
    fn untextured_slot_items_never_emit_fake_solid_squares() {
        let res = calc_gui_scale(1280, 720, 0);
        let mut slots = vec![SlotItem::default(); INVENTORY_SLOT_COUNT];
        slots[36] = SlotItem::swatch(276, 1, [0.2, 0.85, 0.9, 1.0], "Diamond Sword");
        let cursor = SlotItem::swatch(264, 5, [0.1, 0.9, 0.95, 1.0], "Diamond");

        let batches = build_inventory_screen(res, &slots, Some(&cursor), 100.0, 100.0);
        // Only the 1 darkened screen backdrop gradient quad should appear in Solid (0 fake item squares!).
        let solid_quads: usize = batches
            .batches
            .iter()
            .filter(|(t, _)| *t == ScreenTexture::Solid)
            .map(|(_, l)| l.quad_count())
            .sum();
        assert_eq!(
            solid_quads, 1,
            "untextured SlotItem::swatch must never emit fake colored squares into ScreenTexture::Solid"
        );

        // Hotbar with untextured swatch item also emits 0 Solid quads.
        let mut hud_state = crate::vanilla_hud::VanillaHudState::default();
        hud_state.hotbar[0] = crate::vanilla_hud::HotbarSlot {
            item_id: 276,
            count: 1,
            uv: None,
            color: [0.2, 0.85, 0.9, 1.0],
            ..Default::default()
        };
        let hud = crate::vanilla_hud::build_vanilla_hud(1280, 720, 0, &hud_state);
        assert_eq!(
            hud.solid.quad_count(),
            0,
            "hotbar slot with uv=None must never emit fake solid-color square"
        );
    }

    #[test]
    fn pass14_chat_input_history_buffer_preserves_unsent_draft() {
        let mut chat = ChatInputState::new();
        chat.open_with("");
        chat.insert_str("first");
        assert_eq!(chat.submit().as_deref(), Some("first"));
        chat.open_with("");
        chat.insert_str("second");
        assert_eq!(chat.submit().as_deref(), Some("second"));

        // Type unsent draft, navigate Up into history, then Down past newest to restore draft (`GuiChat.java:187-194`).
        chat.open_with("");
        chat.insert_str("my draft");
        chat.history_up();
        assert_eq!(chat.text, "second");
        chat.history_up();
        assert_eq!(chat.text, "first");
        chat.history_down();
        assert_eq!(chat.text, "second");
        chat.history_down();
        assert_eq!(chat.text, "my draft");
    }
}
