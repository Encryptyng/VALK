//! 1-to-1 port of vanilla Minecraft 1.8.9 `GuiIngame` and `ScaledResolution`.
//!
//! Uses exact pixel coordinates and UV rectangles from Minecraft 1.8.9's 256x256
//! `textures/gui/widgets.png` and `textures/gui/icons.png` sprite sheets.

use crate::quad::{UiDrawList, UiVertex, measure_text};
use crate::screens::push_item_durability_bar;

/// Visual item descriptor for one slot of the 9-slot vanilla hotbar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HotbarSlot {
    /// Non-zero item identifier (`0` means empty slot).
    pub item_id: u16,
    /// Stack count (`> 1` renders a bottom-right count number).
    pub count: u8,
    /// Optional `[u0, v0, u1, v1]` sprite atlas UV for rendering an item icon.
    pub uv: Option<[f32; 4]>,
    /// Atlas kind: `0` = ItemAtlas, `1` = BlockAtlas, `2` = 3D Isometric BlockIconAtlas.
    pub atlas_kind: u8,
    /// Tint color (for textured icons) or fallback block swatch color when `uv` is `None`.
    pub color: [f32; 4],
    /// Optional second sprite layer drawn directly on top (e.g. potion glass over tinted liquid).
    pub overlay_uv: Option<[f32; 4]>,
    /// Multiplicative tint for [`Self::overlay_uv`].
    pub overlay_color: [f32; 4],
    /// Remaining durability fraction (`0.0..=1.0`) when damaged; `None` when undamaged or non-damageable.
    pub durability_frac: Option<f32>,
    /// `true` when the item should render an enchantment glint sheen overlay.
    pub has_glint: bool,
    /// Remaining item pickup/update pop animation ticks (`stack.animationsToGo - partialTicks`,
    /// `GuiIngame.java:812-824`). Values `<= 0.0` disable the bounce transform.
    pub pop_anim: f32,
}

/// Right-side vanilla sidebar scoreboard data (`GuiIngame.renderScoreboard`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoreboardData {
    pub title: String,
    pub lines: Vec<String>,
}

/// Single chat line shown in the bottom-left vanilla `GuiNewChat` overlay.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatMessage {
    pub text: String,
    /// Age of this message in seconds (fades out over vanilla's 200-tick / 10.0s lifetime).
    pub age_secs: f32,
}

/// Dimension in pixels of vanilla Minecraft 1.8.9 GUI sprite sheets (`widgets.png`, `icons.png`).
pub const GUI_SHEET_SIZE: f32 = 256.0;

/// Exact vanilla XP level text color (`8453920` = `0x80FF20`).
pub const XP_LEVEL_COLOR: [f32; 4] = [128.0 / 255.0, 255.0 / 255.0, 32.0 / 255.0, 1.0];

/// Exact alpha-masked enchantment glint vertex color contract coordinated with `ui.wgsl`
/// (`alpha = -1.0` signals the fragment shader to mask purple glint by the item atlas alpha).
pub const ITEM_GLINT_MASK_COLOR: [f32; 4] = [0.502, 0.251, 0.800, -1.0];

/// Total ticks in Minecraft 1.8.9 Demo mode (`GuiIngame.renderDemo`: `120500L` = 5 in-game days).
pub const DEMO_TOTAL_TICKS: i64 = 120_500;

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Computes normalized `[u0, v0, u1, v1]` UV coordinates on a 256x256 vanilla GUI sheet,
/// matching `Gui.drawTexturedModalRect` (`0.00390625F = 1.0 / 256.0`).
#[inline]
pub const fn sprite_uv(u: u32, v: u32, w: u32, h: u32) -> [f32; 4] {
    let inv = 1.0 / GUI_SHEET_SIZE;
    [
        (u as f32) * inv,
        (v as f32) * inv,
        ((u + w) as f32) * inv,
        ((v + h) as f32) * inv,
    ]
}

// --- Exact 1.8.9 `textures/gui/widgets.png` UVs (256x256) ---

/// Hotbar background `(0, 0, 182, 22)` in `widgets.png`.
pub const UV_HOTBAR: [f32; 4] = sprite_uv(0, 0, 182, 22);
/// Active hotbar slot selector `(0, 22, 24, 22)` in `widgets.png`.
pub const UV_HOTBAR_SELECTOR: [f32; 4] = sprite_uv(0, 22, 24, 22);

// --- Exact 1.8.9 `textures/gui/icons.png` UVs (256x256) ---

/// Center crosshair `(0, 0, 16, 16)` in `icons.png`.
pub const UV_CROSSHAIR: [f32; 4] = sprite_uv(0, 0, 16, 16);
/// XP bar empty background `(0, 64, 182, 5)` in `icons.png`.
pub const UV_XP_BAR_BG: [f32; 4] = sprite_uv(0, 64, 182, 5);
/// Heart container outline `(16, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_CONTAINER: [f32; 4] = sprite_uv(16, 0, 9, 9);
/// Full red heart `(52, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_FULL: [f32; 4] = sprite_uv(52, 0, 9, 9);
/// Half red heart `(61, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_HALF: [f32; 4] = sprite_uv(61, 0, 9, 9);
/// Full golden absorption heart `(160, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_ABSORPTION_FULL: [f32; 4] = sprite_uv(160, 0, 9, 9);
/// Half golden absorption heart `(169, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_ABSORPTION_HALF: [f32; 4] = sprite_uv(169, 0, 9, 9);
/// Full poison green heart `(88, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_POISON_FULL: [f32; 4] = sprite_uv(88, 0, 9, 9);
/// Half poison green heart `(97, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_POISON_HALF: [f32; 4] = sprite_uv(97, 0, 9, 9);
/// Full wither dark heart `(124, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_WITHER_FULL: [f32; 4] = sprite_uv(124, 0, 9, 9);
/// Half wither dark heart `(133, 0, 9, 9)` in `icons.png`.
pub const UV_HEART_WITHER_HALF: [f32; 4] = sprite_uv(133, 0, 9, 9);
/// Hardcore heart container `(16, 45, 9, 9)` in `icons.png`.
pub const UV_HEART_HARDCORE_CONTAINER: [f32; 4] = sprite_uv(16, 45, 9, 9);
/// Full hardcore heart `(52, 45, 9, 9)` in `icons.png`.
pub const UV_HEART_HARDCORE_FULL: [f32; 4] = sprite_uv(52, 45, 9, 9);
/// Half hardcore heart `(61, 45, 9, 9)` in `icons.png`.
pub const UV_HEART_HARDCORE_HALF: [f32; 4] = sprite_uv(61, 45, 9, 9);
/// Full hardcore golden absorption heart `(160, 45, 9, 9)` in `icons.png`.
pub const UV_HEART_HARDCORE_ABSORPTION_FULL: [f32; 4] = sprite_uv(160, 45, 9, 9);
/// Half hardcore golden absorption heart `(169, 45, 9, 9)` in `icons.png`.
pub const UV_HEART_HARDCORE_ABSORPTION_HALF: [f32; 4] = sprite_uv(169, 45, 9, 9);
/// Empty armor icon `(16, 9, 9, 9)` in `icons.png`.
pub const UV_ARMOR_EMPTY: [f32; 4] = sprite_uv(16, 9, 9, 9);
/// Half armor icon `(25, 9, 9, 9)` in `icons.png`.
pub const UV_ARMOR_HALF: [f32; 4] = sprite_uv(25, 9, 9, 9);
/// Full armor icon `(34, 9, 9, 9)` in `icons.png`.
pub const UV_ARMOR_FULL: [f32; 4] = sprite_uv(34, 9, 9, 9);
/// Food / hunger container `(16, 27, 9, 9)` in `icons.png`.
pub const UV_FOOD_CONTAINER: [f32; 4] = sprite_uv(16, 27, 9, 9);
/// Full hunger shank `(52, 27, 9, 9)` in `icons.png`.
pub const UV_FOOD_FULL: [f32; 4] = sprite_uv(52, 27, 9, 9);
/// Half hunger shank `(61, 27, 9, 9)` in `icons.png`.
pub const UV_FOOD_HALF: [f32; 4] = sprite_uv(61, 27, 9, 9);
/// Hunger potion effect food container `(133, 27, 9, 9)` in `icons.png`.
pub const UV_FOOD_HUNGER_CONTAINER: [f32; 4] = sprite_uv(133, 27, 9, 9);
/// Full green hunger-effect shank `(88, 27, 9, 9)` in `icons.png`.
pub const UV_FOOD_HUNGER_FULL: [f32; 4] = sprite_uv(88, 27, 9, 9);
/// Half green hunger-effect shank `(97, 27, 9, 9)` in `icons.png`.
pub const UV_FOOD_HUNGER_HALF: [f32; 4] = sprite_uv(97, 27, 9, 9);
/// Full underwater air bubble `(16, 18, 9, 9)` in `icons.png`.
pub const UV_BUBBLE_FULL: [f32; 4] = sprite_uv(16, 18, 9, 9);
/// Popping underwater air bubble `(25, 18, 9, 9)` in `icons.png`.
pub const UV_BUBBLE_POPPING: [f32; 4] = sprite_uv(25, 18, 9, 9);
/// Boss bar empty background `(0, 74, 182, 5)` in `icons.png`.
pub const UV_BOSS_BAR_BG: [f32; 4] = sprite_uv(0, 74, 182, 5);
/// Horse jump bar empty background `(0, 84, 182, 5)` in `icons.png`.
pub const UV_HORSE_JUMP_BAR_BG: [f32; 4] = sprite_uv(0, 84, 182, 5);
/// Blinking heart container outline `(25, 0, 9, 9)` in `icons.png` (`GuiIngame.java:567`).
pub const UV_HEART_CONTAINER_BLINK: [f32; 4] = sprite_uv(25, 0, 9, 9);
/// Hardcore blinking heart container `(25, 45, 9, 9)` in `icons.png`.
pub const UV_HEART_HARDCORE_CONTAINER_BLINK: [f32; 4] = sprite_uv(25, 45, 9, 9);
/// Mount heart container `(52, 9, 9, 9)` in `icons.png` (`GuiIngame.java:662`).
pub const UV_MOUNT_HEART_CONTAINER: [f32; 4] = sprite_uv(52, 9, 9, 9);
/// Full mount heart `(88, 9, 9, 9)` in `icons.png` (`GuiIngame.java:664`).
pub const UV_MOUNT_HEART_FULL: [f32; 4] = sprite_uv(88, 9, 9, 9);
/// Half mount heart `(97, 9, 9, 9)` in `icons.png` (`GuiIngame.java:668`).
pub const UV_MOUNT_HEART_HALF: [f32; 4] = sprite_uv(97, 9, 9, 9);

/// Exact port of `GuiIngame` health-blink state tracking (`GuiIngame.java:70-73, 478-495`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VanillaHudHealthTracker {
    pub player_health: i32,
    pub last_player_health: i32,
    pub last_system_time_ms: i64,
    pub health_update_counter: i64,
}

impl VanillaHudHealthTracker {
    /// Updates blink state for a frame, returning `(heart_blinking, last_player_health)`.
    ///
    /// Exact `GuiIngame.java:478-495`:
    /// - Damage (`health < playerHealth && hurtResistantTime > 0`): blink for `+20` ticks
    /// - Heal (`health > playerHealth && hurtResistantTime > 0`): blink for `+10` ticks
    /// - After `> 1000ms` without update, syncs `last_player_health = health`
    /// - Blink active when `healthUpdateCounter > updateCounter && (healthUpdateCounter - updateCounter) / 3 % 2 == 1`
    pub fn update(
        &mut self,
        health: f32,
        hurt_resistant_time: i32,
        update_counter: i32,
        system_time_ms: i64,
    ) -> (bool, i32) {
        let health_int = if health.is_finite() {
            health.ceil() as i32
        } else {
            0
        };
        let uc = update_counter as i64;
        let blinking = self.health_update_counter > uc
            && ((self.health_update_counter - uc) / 3) % 2 == 1;

        if health_int < self.player_health && hurt_resistant_time > 0 {
            self.last_system_time_ms = system_time_ms;
            self.health_update_counter = uc + 20;
        } else if health_int > self.player_health && hurt_resistant_time > 0 {
            self.last_system_time_ms = system_time_ms;
            self.health_update_counter = uc + 10;
        }

        if system_time_ms - self.last_system_time_ms > 1000 {
            self.player_health = health_int;
            self.last_player_health = health_int;
            self.last_system_time_ms = system_time_ms;
        }

        self.player_health = health_int;
        (blinking, self.last_player_health)
    }
}

/// Formats the exact vanilla 1.8.9 Demo mode timer text (`GuiIngame.renderDemo`, lines 387-395).
pub fn format_demo_timer(total_world_time: i64) -> String {
    if total_world_time >= DEMO_TOTAL_TICKS {
        crate::i18n_bridge::tr("demo.demoExpired", "Demo time has expired!").into_owned()
    } else {
        let remaining_ticks = (DEMO_TOTAL_TICKS - total_world_time).max(0) as i32;
        let total_secs = remaining_ticks / 20;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        let elapsed = format!("{mins}:{secs:02}");
        crate::i18n_bridge::tr_fmt("demo.remainingTime", "Remaining time: %s", &[&elapsed])
    }
}

/// Texture atlas bound when drawing a [`TexturedUiBatch`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiTexture {
    /// Solid colored quads (`uv.x < 0.0`, no texture sampling needed).
    Solid,
    /// `textures/font/ascii.png` (16x16 glyph grid).
    FontAscii,
    /// `textures/gui/widgets.png` (256x256).
    GuiWidgets,
    /// `textures/gui/icons.png` (256x256).
    GuiIcons,
}

/// A single texture-keyed GPU draw list ready for a `wgpu` draw call.
#[derive(Clone, Debug)]
pub struct TexturedUiBatch {
    pub texture: UiTexture,
    pub list: UiDrawList,
}

impl TexturedUiBatch {
    #[inline]
    pub fn new(texture: UiTexture, list: UiDrawList) -> Self {
        Self { texture, list }
    }
}

/// Separate per-texture draw lists produced by the vanilla 1.8.9 HUD builder.
///
/// Recommended draw order: `widgets` -> `item_icons`/`block_icons`/`block_iso_icons` ->
/// `crosshair` (vanilla inversion blend `OneMinusDstColor, OneMinusSrcColor`) -> `icons` ->
/// `solid` -> `font`.
#[derive(Clone, Debug, Default)]
pub struct VanillaHudBatches {
    pub widgets: UiDrawList,
    pub icons: UiDrawList,
    /// Dedicated center crosshair batch (`icons.png`, `(0, 0, 16, 16)`) rendered with vanilla
    /// 1.8.9 `GL_ONE_MINUS_DST_COLOR, GL_ONE_MINUS_SRC_COLOR` inversion blending (`GuiIngame.java:127`).
    pub crosshair: UiDrawList,
    pub solid: UiDrawList,
    pub font: UiDrawList,
    pub font_unicode04: UiDrawList,
    /// Full 256-page BMP Unicode glyph draw lists (`unicode_page_00.png..ff.png`, excluding
    /// page `0x04` which routes to `font_unicode04`) for HUD chat, scoreboards, boss bars, and
    /// held-item tooltips (`FontRenderer.java:150-218`).
    pub font_unicode_pages: std::collections::BTreeMap<u8, UiDrawList>,
    pub item_icons: UiDrawList,
    pub block_icons: UiDrawList,
    pub block_iso_icons: UiDrawList,
}

impl VanillaHudBatches {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn with_capacity() -> Self {
        Self {
            widgets: UiDrawList::with_capacity(16),
            icons: UiDrawList::with_capacity(96),
            crosshair: UiDrawList::with_capacity(2),
            solid: UiDrawList::with_capacity(32),
            font: UiDrawList::with_capacity(128),
            font_unicode04: UiDrawList::with_capacity(32),
            font_unicode_pages: std::collections::BTreeMap::new(),
            item_icons: UiDrawList::with_capacity(18),
            block_icons: UiDrawList::with_capacity(9),
            block_iso_icons: UiDrawList::with_capacity(9),
        }
    }

    /// Resets all draw lists while retaining allocated capacity for zero-allocation frame reuse.
    #[inline]
    pub fn clear(&mut self) {
        self.widgets.clear();
        self.icons.clear();
        self.crosshair.clear();
        self.solid.clear();
        self.font.clear();
        self.font_unicode04.clear();
        for list in self.font_unicode_pages.values_mut() {
            list.clear();
        }
        self.item_icons.clear();
        self.block_icons.clear();
        self.block_iso_icons.clear();
    }

    /// Consumes `self` into an ordered array of [`TexturedUiBatch`]es in painter's order.
    #[inline]
    pub fn into_batches(self) -> [TexturedUiBatch; 4] {
        [
            TexturedUiBatch::new(UiTexture::GuiWidgets, self.widgets),
            TexturedUiBatch::new(UiTexture::GuiIcons, self.icons),
            TexturedUiBatch::new(UiTexture::Solid, self.solid),
            TexturedUiBatch::new(UiTexture::FontAscii, self.font),
        ]
    }
}

/// Exact port of `net.minecraft.client.gui.ScaledResolution` (1.8.9).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaledResolution {
    pub display_width: u32,
    pub display_height: u32,
    pub scaled_width: u32,
    pub scaled_height: u32,
    pub scaled_width_d: f64,
    pub scaled_height_d: f64,
    pub scale_factor: u32,
}

impl ScaledResolution {
    /// Computes the exact Minecraft 1.8.9 integer GUI scale factor and scaled virtual dimensions.
    ///
    /// - `gui_scale_setting == 0`: Auto (largest integer scale keeping virtual size >= 320x240).
    /// - `gui_scale_setting == 1..=3`: Small / Normal / Large (capped by >= 320x240 constraint).
    /// - `force_unicode`: when `true`, forces an even scale factor (unless `scale_factor == 1`).
    pub fn new(
        display_width: u32,
        display_height: u32,
        gui_scale_setting: u32,
        force_unicode: bool,
    ) -> Self {
        let mut scale_factor = 1u32;
        let max_scale = if gui_scale_setting == 0 {
            1000
        } else {
            gui_scale_setting
        };

        while scale_factor < max_scale
            && display_width / (scale_factor + 1) >= 320
            && display_height / (scale_factor + 1) >= 240
        {
            scale_factor += 1;
        }

        if force_unicode && scale_factor % 2 != 0 && scale_factor != 1 {
            scale_factor -= 1;
        }

        let scaled_width_d = (display_width as f64) / (scale_factor as f64);
        let scaled_height_d = (display_height as f64) / (scale_factor as f64);
        let scaled_width = scaled_width_d.ceil() as u32;
        let scaled_height = scaled_height_d.ceil() as u32;

        Self {
            display_width,
            display_height,
            scaled_width,
            scaled_height,
            scaled_width_d,
            scaled_height_d,
            scale_factor,
        }
    }
}

/// Computes Minecraft 1.8.9 `ScaledResolution` with `force_unicode = false`.
#[inline]
pub fn calc_gui_scale(width: u32, height: u32, gui_scale_setting: u32) -> ScaledResolution {
    ScaledResolution::new(width, height, gui_scale_setting, false)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HotbarStyle {
    pub background: [u8;4],
    pub accent: [u8;3],
    /// In hundredths of a slot so idle HUDs retain a stable cache key.
    pub selector: u16,
    pub size:u8,
    pub gap:u8,
    pub border:u8,
    pub edge:[u8;3],
}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SidebarStyle {
    pub size:u8, pub x:u8, pub y:u8, pub gap:u8, pub alpha:u8,
}

/// Gameplay snapshot for rendering the vanilla 1.8.9 `GuiIngame` HUD.
#[derive(Clone, Debug, PartialEq)]
pub struct VanillaHudState {
    pub custom_hotbar: Option<HotbarStyle>,
    pub sidebar_style: Option<SidebarStyle>,
    pub chat_gap:u8,
    pub chat_bg:Option<u8>,
    /// Active hotbar slot index (`0..=8`).
    pub selected_slot: u8,
    /// 9-slot hotbar items (for optional item swatches & stack counts).
    pub hotbar: [HotbarSlot; 9],
    /// Whether to draw the vanilla 16x16 center crosshair (`icons.png`).
    pub show_crosshair: bool,
    /// Whether survival HUD elements (health, armor, food, air, XP bar) are shown.
    pub show_survival_bars: bool,
    /// Current health (`0.0..=max_health`, vanilla default `20.0`).
    pub health: f32,
    /// Maximum health (vanilla default `20.0`).
    pub max_health: f32,
    /// Golden absorption hearts (`0.0..=20.0`).
    pub absorption: f32,
    /// Total armor value (`0..=20`).
    pub armor: u32,
    /// Food level (`0..=20`).
    pub food_level: u32,
    /// Experience bar progress (`0.0..=1.0`).
    pub xp_progress: f32,
    /// Current experience level (`> 0` renders green `#80FF20` level text above XP bar).
    pub xp_level: u32,
    /// Whether the player is submerged in water (renders air bubbles above hunger bar).
    pub underwater: bool,
    /// Remaining air ticks (`0..=300`, vanilla max `300`).
    pub air_ticks: i32,
    /// Remaining oxygen/air (`0..=300`, vanilla max `300`; renders air bubbles whenever `< 300`).
    pub air: i32,
    /// Whether the player has the Poison status effect (green hearts at `(88, 0)`).
    pub is_poisoned: bool,
    /// Whether the player has the Wither status effect (dark hearts at `(124, 0)`).
    pub is_withered: bool,
    /// Whether the world is in Hardcore mode (fanged hearts at `y = 45`).
    pub is_hardcore: bool,
    /// Whether the player has the Hunger status effect (green shanks at `(88, 27)`).
    pub is_hunger_effect: bool,
    /// Optional active boss name rendered centered above the top-center boss health bar.
    pub boss_name: Option<String>,
    /// Normalized remaining boss health fraction in `0.0..=1.0`.
    pub boss_health_frac: f32,
    /// Optional mounted horse jump charge in `0.0..=1.0`; replaces the XP bar when `Some`.
    pub horse_jump_bar: Option<f32>,
    /// Optional vanilla sidebar scoreboard (skipped when lines are empty).
    pub scoreboard: ScoreboardData,
    /// Optional vanilla bottom-left chat messages.
    pub chat_lines: Vec<ChatMessage>,
    /// Client tick counter (`GuiIngame.updateCounter`) driving low-health jitter, regen bounce, and hunger jitter.
    pub update_counter: i32,
    /// Whether health hearts are currently blinking (`GuiIngame.java:479`).
    pub heart_blinking: bool,
    /// Previous health integer drawn behind current hearts while `heart_blinking == true` (`GuiIngame.java:495`).
    pub last_player_health: i32,
    /// Whether the player has the Regeneration potion effect (bounces one heart up `-2px`).
    pub is_regenerating: bool,
    /// Current food saturation level (`<= 0.0` enables vanilla hunger bar jitter).
    pub food_saturation: f32,
    /// Optional mounted living entity health; when `Some`, replaces the food bar with mount hearts (`GuiIngame.java:638-674`).
    pub mount_health: Option<f32>,
    /// Mounted living entity maximum health (default `20.0`, capped at 30 hearts = `60.0`).
    pub mount_max_health: f32,
    /// Whether the player is riding ANY entity (including non-living Boat/Minecart),
    /// hiding the food bar per `GuiIngame.java:597-638`.
    pub riding_vehicle: bool,
    /// Optional held item display name rendered above the hotbar (`GuiIngame.renderSelectedItem`).
    pub held_item_name: Option<String>,
    /// Whether the held item has a custom anvil name (prepends `§o` italic per `GuiIngame.java:359-361`).
    pub held_item_has_custom_name: bool,
    /// Remaining held item highlight ticks (`40..=0`; fades over last 10 ticks via `min(ticks * 256 / 10, 255)`).
    pub remaining_highlight_ticks: i32,
    /// Optional Demo mode total world time in ticks (`GuiIngame.renderDemo`; `None` outside demo mode).
    pub demo_world_time: Option<i64>,
    /// Whether the chat GUI (`GuiChat`) is currently open (`GuiNewChat.getChatOpen()`).
    pub chat_open: bool,
    /// Vanilla `gameSettings.chatOpacity` in `0.0..=1.0` (effective scale `chat_opacity * 0.9 + 0.1`).
    pub chat_opacity: f32,
    /// Current chat scroll offset in lines (`GuiNewChat.scrollPos`, used for open-chat scrollbar).
    pub chat_scroll_pos: usize,
    /// Total wrapped lines in `drawnChatLines` (used for open-chat scrollbar when `> drawn_count`).
    pub chat_total_lines: usize,
    /// Whether new messages arrived while scrolled up (`GuiNewChat.isScrolled`, switches scrollbar color to red `0xCC3333`).
    pub chat_is_scrolled: bool,
    /// Newest-first row, selected start and end in chat-local pixels.
    pub chat_highlights: Vec<(usize, f32, f32)>,
    /// Vanilla `gameSettings.chatVisibility` (`0` = Shown, `1` = Commands Only, `2` = Hidden).
    pub chat_visibility: u8,
    /// Vanilla `gameSettings.chatColours` (`false` strips `§` formatting codes when rendering chat).
    pub chat_colors: bool,
    /// Vanilla `gameSettings.chatScale` in `0.0..=1.0` (default `1.0`).
    pub chat_scale: f32,
    /// Vanilla `gameSettings.chatWidth` in `0.0..=1.0` (`floor(f * 280 + 40)`, default `1.0` -> `320px`).
    pub chat_width: f32,
    /// Vanilla `gameSettings.chatHeightFocused` in `0.0..=1.0` (`floor(f * 160 + 20)`, default `1.0` -> `180px` / 20 lines).
    pub chat_height_focused: f32,
    /// Vanilla `gameSettings.chatHeightUnfocused` in `0.0..=1.0` (`floor(f * 160 + 20)`, default `0.44366196` -> `90px` / 10 lines).
    pub chat_height_unfocused: f32,
    /// When `true` (Spectator mode `gamemode == 3`), hides hotbar & held-item name (`GuiIngame.java:105`).
    pub is_spectator: bool,
}

impl Default for VanillaHudState {
    fn default() -> Self {
        Self {
            selected_slot: 0,
            custom_hotbar: None,
            sidebar_style:None,
            chat_gap:0,
            chat_bg:None,
            hotbar: [HotbarSlot::default(); 9],
            show_crosshair: true,
            show_survival_bars: true,
            health: 20.0,
            max_health: 20.0,
            absorption: 0.0,
            armor: 0,
            food_level: 20,
            xp_progress: 0.0,
            xp_level: 0,
            underwater: false,
            air_ticks: 300,
            air: 300,
            is_poisoned: false,
            is_withered: false,
            is_hardcore: false,
            is_hunger_effect: false,
            boss_name: None,
            boss_health_frac: 0.0,
            horse_jump_bar: None,
            scoreboard: ScoreboardData::default(),
            chat_lines: Vec::new(),
            update_counter: 0,
            heart_blinking: false,
            last_player_health: 20,
            is_regenerating: false,
            food_saturation: 5.0,
            mount_health: None,
            mount_max_health: 20.0,
            riding_vehicle: false,
            held_item_name: None,
            held_item_has_custom_name: false,
            remaining_highlight_ticks: 0,
            demo_world_time: None,
            chat_open: false,
            chat_opacity: 1.0,
            chat_scroll_pos: 0,
            chat_total_lines: 0,
            chat_is_scrolled: false,
            chat_highlights: Vec::new(),
            chat_visibility: 0,
            chat_colors: true,
            chat_scale: 1.0,
            chat_width: 1.0,
            chat_height_focused: 1.0,
            chat_height_unfocused: 0.44366196,
            is_spectator: false,
        }
    }
}

/// Builds per-texture [`VanillaHudBatches`] matching vanilla Minecraft 1.8.9 `GuiIngame`
/// at exact integer-scaled pixel coordinates.
pub fn build_vanilla_hud(
    display_width: u32,
    display_height: u32,
    gui_scale_setting: u32,
    state: &VanillaHudState,
) -> VanillaHudBatches {
    let mut batches = VanillaHudBatches::with_capacity();
    let res = calc_gui_scale(display_width, display_height, gui_scale_setting);
    build_vanilla_hud_into(&mut batches, res, state);
    batches
}

/// Clears `out` and populates vanilla 1.8.9 `GuiIngame` geometry for `res` (zero-allocation reuse).
pub fn build_vanilla_hud_into(
    out: &mut VanillaHudBatches,
    res: ScaledResolution,
    state: &VanillaHudState,
) {
    out.clear();
    if res.display_width == 0 || res.display_height == 0 || res.scale_factor == 0 {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // 1. Hotbar (`widgets.png` 256x256) — GuiIngame.renderTooltip lines 281-307 (hidden in Spectator!)
    if !state.is_spectator {
        draw_vanilla_hotbar(out, gui_width, gui_height, gui_scale, state);
    }

    // 2. Crosshair (`icons.png` 256x256) into dedicated inversion-blend batch — GuiIngame.java:127-128
    if state.show_crosshair {
        push_modal_rect(&mut out.crosshair, gui_width / 2 - 7, gui_height / 2 - 7, 16, 16, UV_CROSSHAIR, gui_scale);
    }

    let stats_y=gui_height-if state.is_spectator {0} else {state.custom_hotbar.map_or(0,|v|((v.size as i32-100)*22)/100)};
    // 3. Health, Armor, Hunger/Mount, Air (`icons.png`) — GuiIngame.renderPlayerStats lines 475-693
    if state.show_survival_bars {
        draw_vanilla_player_stats(out, gui_width, stats_y, gui_scale, state);
    }

    // 4. Horse Jump Bar (even in Creative) OR Survival XP Bar + Level — GuiIngame.java:158-163
    if state.horse_jump_bar.is_some() || state.show_survival_bars {
        draw_vanilla_xp_bar(out, gui_width, stats_y, gui_scale, state);
    }

    // 4a. Optional held item tooltip fade (`GuiIngame.renderSelectedItem`, hidden in Spectator!)
    if !state.is_spectator {
        draw_vanilla_selected_item(out, gui_width, stats_y, gui_scale, state);
    }

    // 4b. Optional Demo mode timer (`GuiIngame.renderDemo`, lines 387-399)
    draw_vanilla_demo(out, gui_width, gui_scale, state);

    // 4c. Optional top-center Boss Health Bar — GuiIngame.renderBossHealth lines 695-716
    draw_vanilla_boss_bar(out, gui_width, gui_scale, state);

    // 5. Optional vanilla sidebar scoreboard — GuiIngame.renderScoreboard lines 426-473
    draw_vanilla_scoreboard(out, gui_width, gui_height, gui_scale, &state.scoreboard,state.sidebar_style);

    // 6. Optional vanilla bottom-left chat — GuiIngame.renderGameOverlay line 262 + GuiNewChat.drawChat
    draw_vanilla_chat(out, gui_height, gui_scale, state);
}

/// Builds the exact vanilla Minecraft 1.8.9 F3 3D RGB axis debug crosshair
/// (`GuiIngame.java:131-137` + `OpenGlHelper.renderDirections(10)`):
/// - Centered at `(sw / 2, sh / 2)` in GUI coordinates (`* scale_factor` physical px)
/// - World axes of length `10` GUI pixels: `+X` Red (East), `+Y` Green (Up), `+Z` Blue (South)
/// - Rotated by exact vanilla `R_x(-pitch_deg) * R_y(yaw_deg) * S(-1, -1, -1)`
/// - Painter-sorted back-to-front by view-space Z with black backing outline behind RGB axes
pub fn push_f3_debug_crosshair(
    out_solid: &mut UiDrawList,
    res: ScaledResolution,
    yaw_deg: f32,
    pitch_deg: f32,
) {
    if res.display_width == 0
        || res.display_height == 0
        || res.scale_factor == 0
        || !yaw_deg.is_finite()
        || !pitch_deg.is_finite()
    {
        return;
    }

    let gui_scale = res.scale_factor as f32;
    let cx = ((res.scaled_width as i32 / 2) as f32) * gui_scale;
    let cy = ((res.scaled_height as i32 / 2) as f32) * gui_scale;
    let arm_len = 10.0 * gui_scale;

    let yaw_rad = yaw_deg.to_radians();
    let pitch_rad = pitch_deg.to_radians();
    let (sin_y, cos_y) = yaw_rad.sin_cos();
    let (sin_p, cos_p) = pitch_rad.sin_cos();

    // Exact vanilla `R_x(-pitch) * R_y(+yaw) * S(-1, -1, -1)` applied to world basis vectors:
    //   x1 = -vx * cos_y - vz * sin_y
    //   y1 = -vy
    //   z1 =  vx * sin_y - vz * cos_y
    //   x2 =  x1
    //   y2 =  y1 * cos_p + z1 * sin_p
    //   z2 = -y1 * sin_p + z1 * cos_p   (+z2 = toward viewer, -z2 = away into screen)
    let project_axis = |vx: f32, vy: f32, vz: f32| -> (f32, f32, f32) {
        let x1 = -vx * cos_y - vz * sin_y;
        let y1 = -vy;
        let z1 = vx * sin_y - vz * cos_y;
        let y2 = y1 * cos_p + z1 * sin_p;
        let z2 = -y1 * sin_p + z1 * cos_p;
        (x1 * arm_len, y2 * arm_len, z2)
    };

    let (xx, xy, xz) = project_axis(1.0, 0.0, 0.0);
    let (yx, yy, yz) = project_axis(0.0, 1.0, 0.0);
    let (zx, zy, zz) = project_axis(0.0, 0.0, 1.0);

    let mut axes = [
        (xx, xy, xz, [1.0, 0.0, 0.0, 1.0]), // +X Red (East)
        (yx, yy, yz, [0.0, 1.0, 0.0, 1.0]), // +Y Green (Up)
        (zx, zy, zz, [0.0, 0.0, 1.0, 1.0]), // +Z Blue (South)
    ];
    // Painter's back-to-front sort: farthest (-z2) first, closest (+z2) last on top.
    axes.sort_by(|a, b| a.2.total_cmp(&b.2));

    let fg_thick = (0.5 * gui_scale).clamp(1.0, 2.0);
    let bg_thick = fg_thick + 2.0;

    // Pass 1: black outline backing (`GL11.glLineWidth(2.0F)` in `OpenGlHelper.renderDirections`)
    for &(dx, dy, _, _) in &axes {
        out_solid.push_solid_line(cx, cy, cx + dx, cy + dy, bg_thick, 1.0, BLACK);
    }
    // Pass 2: RGB axis foreground (`GL11.glLineWidth(1.0F)` in `OpenGlHelper.renderDirections`)
    for &(dx, dy, _, color) in &axes {
        out_solid.push_solid_line(cx, cy, cx + dx, cy + dy, fg_thick, 0.0, color);
    }
}

/// Emits an alpha-masked enchantment glint quad directly into an item/block atlas draw list
/// with the exact `ui.wgsl` sentinel color `[0.502, 0.251, 0.800, -1.0]`, bypassing
/// `UiDrawList::sanitize_color` alpha clamping.
#[inline]
fn push_alpha_masked_glint_quad(
    list: &mut UiDrawList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    uv: [f32; 4],
) {
    if !(x.is_finite()
        && y.is_finite()
        && w.is_finite()
        && h.is_finite()
        && uv[0].is_finite()
        && uv[1].is_finite()
        && uv[2].is_finite()
        && uv[3].is_finite())
        || w <= 0.0
        || h <= 0.0
    {
        return;
    }
    let base = list.vertices.len() as u32;
    let x1 = x + w;
    let y1 = y + h;
    let [u0, v0, u1, v1] = uv;
    let color = ITEM_GLINT_MASK_COLOR;
    list.vertices.extend_from_slice(&[
        UiVertex { pos: [x, y], uv: [u0, v0], color },
        UiVertex { pos: [x1, y], uv: [u1, v0], color },
        UiVertex { pos: [x1, y1], uv: [u1, v1], color },
        UiVertex { pos: [x, y1], uv: [u0, v1], color },
    ]);
    list.indices.extend_from_slice(&[
        base,
        base + 1,
        base + 2,
        base,
        base + 2,
        base + 3,
    ]);
}

#[inline]
fn push_modal_rect(
    list: &mut UiDrawList,
    gx: i32,
    gy: i32,
    w: u32,
    h: u32,
    uv: [f32; 4],
    scale: f32,
) {
    list.push_textured_rect(
        (gx as f32) * scale,
        (gy as f32) * scale,
        (w as f32) * scale,
        (h as f32) * scale,
        uv,
        WHITE,
    );
}

/// Shared by the game HUD and the interactive settings sample.
pub(crate) fn draw_custom_hotbar(
    widgets: &mut UiDrawList, style: HotbarStyle, hotbar_left_px:f32, hotbar_top_px:f32, hotbar_scale:f32,
) {
    let gap=style.gap as i32;
    let bg = style.background.map(|c| c as f32 / 255.);
    let [r, g, b] = style.accent.map(|c| c as f32 / 255.);
    let slot_step_px = (20 + gap) as f32 * hotbar_scale;
    let selector_left_px = hotbar_left_px + style.selector as f32 * 0.01 * slot_step_px;
    let edge = style.edge.map(|v| v as f32 / 255.);
    let border = [edge[0], edge[1], edge[2], 1.];
    let border_px = style.border as f32 * hotbar_scale * 0.5;
    for i in 0..9 {
        let slot_left_px = hotbar_left_px + i as f32 * slot_step_px;
        widgets.push_rect(slot_left_px, hotbar_top_px, 20. * hotbar_scale, 22. * hotbar_scale, bg);
        if border_px > 0. {
            for dx in [0., 20. * hotbar_scale - border_px] {
                widgets.push_rect(slot_left_px + dx, hotbar_top_px, border_px, 22. * hotbar_scale, border);
            }
            for dy in [0., 22. * hotbar_scale - border_px] {
                widgets.push_rect(slot_left_px, hotbar_top_px + dy, 20. * hotbar_scale, border_px, border);
            }
        } else if i > 0 && gap == 0 {
            widgets.push_rect(
                slot_left_px - 0.5 * hotbar_scale,
                hotbar_top_px + 4. * hotbar_scale,
                hotbar_scale,
                14. * hotbar_scale,
                [1., 1., 1., bg[3] * 0.22],
            );
        }
    }
    widgets.push_rect(
        selector_left_px,
        hotbar_top_px + hotbar_scale,
        20. * hotbar_scale,
        20. * hotbar_scale,
        [r, g, b, 0.22],
    );
    widgets.push_rect(selector_left_px, hotbar_top_px, 20. * hotbar_scale, 1.5 * hotbar_scale, [r, g, b, 1.]);
    widgets.push_rect(
        selector_left_px,
        hotbar_top_px + 21. * hotbar_scale,
        20. * hotbar_scale,
        hotbar_scale,
        [r, g, b, 0.68],
    );
}

fn draw_vanilla_hotbar(
    out: &mut VanillaHudBatches,
    gui_width: i32,
    gui_height: i32,
    gui_scale: f32,
    state: &VanillaHudState,
) {
    let gui_center_x = gui_width / 2;
    let selected = state.selected_slot.min(8) as i32;

    let zoom = state.custom_hotbar.map_or(1., |v| v.size.clamp(70, 140) as f32 * 0.01);
    let gap = state.custom_hotbar.map_or(0, |v| v.gap as i32);
    let hotbar_center_x = (gui_center_x as f32 / zoom).round() as i32;
    let hotbar_bottom = (gui_height as f32 / zoom).round() as i32;
    let hotbar_scale = gui_scale * zoom;
    if let Some(style) = state.custom_hotbar {
        let hotbar_left_px = (hotbar_center_x - 90 - gap * 4) as f32 * hotbar_scale;
        let hotbar_top_px = (hotbar_bottom - 22) as f32 * hotbar_scale;
        draw_custom_hotbar(&mut out.widgets,style,hotbar_left_px,hotbar_top_px,hotbar_scale);
    } else {
        // Hotbar bar: (sw/2 - 91, sh - 22), UV (0, 0, 182, 22)
        push_modal_rect(&mut out.widgets, hotbar_center_x - 91, hotbar_bottom - 22, 182, 22, UV_HOTBAR, hotbar_scale);
        // Active slot selector: (sw/2 - 91 - 1 + selected * 20, sh - 22 - 1), UV (0, 22, 24, 22)
        push_modal_rect(
            &mut out.widgets,
            hotbar_center_x - 91 - 1 + selected * 20,
            hotbar_bottom - 22 - 1,
            24,
            22,
            UV_HOTBAR_SELECTOR,
            hotbar_scale,
        );
    }

    // Hotbar item icons (3D isometric blocks, 2D items, 2-layer potions/eggs) + counts
    for (idx, slot) in state.hotbar.iter().enumerate() {
        if slot.item_id == 0 {
            continue;
        }
        let item_x = hotbar_center_x - 90 - gap * 4 + (idx as i32) * (20 + gap) + 2;
        let item_y = hotbar_bottom - 16 - 3;
        if let Some(uv) = slot.uv {
            // Exact vanilla `GuiIngame.renderHotbarItem` (`GuiIngame.java:812-824`):
            // when `animationsToGo - partialTicks > 0`, pivot around `(item_x + 8, item_y + 12)`
            // with scale `(1 / f, (f + 1) / 2)` where `f = 1 + anim / 5`.
            let (rx, ry, rw, rh) = if slot.pop_anim.is_finite() && slot.pop_anim > 0.0 {
                let f = 1.0 + slot.pop_anim / 5.0;
                let sx = 1.0 / f;
                let sy = (f + 1.0) * 0.5;
                let px = (item_x as f32) + 8.0;
                let py = (item_y as f32) + 12.0;
                (
                    (px - 8.0 * sx) * hotbar_scale,
                    (py - 12.0 * sy) * hotbar_scale,
                    16.0 * sx * hotbar_scale,
                    16.0 * sy * hotbar_scale,
                )
            } else {
                (
                    (item_x as f32) * hotbar_scale,
                    (item_y as f32) * hotbar_scale,
                    16.0 * hotbar_scale,
                    16.0 * hotbar_scale,
                )
            };
            let target = match slot.atlas_kind {
                1 => &mut out.block_icons,
                2 => &mut out.block_iso_icons,
                _ => &mut out.item_icons,
            };
            target.push_textured_rect(rx, ry, rw, rh, uv, slot.color);
            if let Some(ouv) = slot.overlay_uv {
                target.push_textured_rect(rx, ry, rw, rh, ouv, slot.overlay_color);
            }
            // Alpha-masked enchantment glint into the item's OWN atlas batch (ZERO solid purple squares!)
            if slot.has_glint {
                push_alpha_masked_glint_quad(target, rx, ry, rw, rh, uv);
                if let Some(ouv) = slot.overlay_uv {
                    push_alpha_masked_glint_quad(target, rx, ry, rw, rh, ouv);
                }
            }
        }
        if let Some(frac) = slot.durability_frac {
            push_item_durability_bar(&mut out.solid, item_x, item_y, frac, hotbar_scale);
        }
        if slot.count > 1 {
            let text = slot.count.to_string();
            let tw = measure_text(1.0, &text);
            let tx = ((item_x + 19 - 2) as f32 - tw) * hotbar_scale;
            let ty = ((item_y + 6 + 3) as f32) * hotbar_scale;
            out.font.push_text(tx, ty, hotbar_scale, &text, WHITE, true);
        }
    }
}

fn draw_vanilla_player_stats(
    out: &mut VanillaHudBatches,
    gui_width: i32,
    gui_height: i32,
    gui_scale: f32,
    state: &VanillaHudState,
) {
    let left = gui_width / 2 - 91;
    let right = gui_width / 2 + 91;
    let top = gui_height - 39;

    let max_health = if state.max_health.is_finite() && state.max_health > 0.0 {
        state.max_health
    } else {
        20.0
    };
    let health_clamped = if state.health.is_finite() {
        state.health.clamp(0.0, max_health)
    } else {
        0.0
    };
    let health_int = health_clamped.ceil() as i32;
    // Exact GuiIngame.java:506: float f1 = (float)MathHelper.ceiling_float_int(entityplayer.getAbsorptionAmount());
    let absorption = if state.absorption.is_finite() && state.absorption > 0.0 {
        state.absorption.ceil()
    } else {
        0.0
    };

    // Exact GuiIngame.java:496 RNG seed: this.rand.setSeed(this.updateCounter * 312871)
    let mut rand = valkyria_core::JavaLcg::new((state.update_counter.wrapping_mul(312_871)) as i64);

    // Exact GuiIngame.java:507-509 row layout math
    let health_rows = (((max_health + absorption) / 2.0 / 10.0).ceil() as i32).max(1);
    let row_height = (10 - (health_rows - 2)).max(3);
    let armor_y = top - (health_rows - 1) * row_height - 10;

    // Exact GuiIngame.java:512-515 regeneration heart bounce index
    let regen_heart_idx = if state.is_regenerating {
        let cycle = ((max_health + 5.0).ceil() as i32).max(1);
        state.update_counter.rem_euclid(cycle)
    } else {
        -1
    };

    // Armor bar: when armor > 0, 10 icons at (left + i*8, armor_y) — GuiIngame.java:519-534
    let armor = state.armor.min(20) as i32;
    if armor > 0 {
        for i in 0..10i32 {
            let ax = left + i * 8;
            let uv = if i * 2 + 1 < armor {
                UV_ARMOR_FULL
            } else if i * 2 + 1 == armor {
                UV_ARMOR_HALF
            } else {
                UV_ARMOR_EMPTY
            };
            push_modal_rect(&mut out.icons, ax, armor_y, 9, 9, uv, gui_scale);
        }
    }

    // Health + Absorption hearts: exact GuiIngame.java:538-595
    // Precedence matches Java: Poison (+36) else if Wither (+72); Hardcore v=45; Blink container u=25 & prev health +54/+63.
    let heart_v: u32 = if state.is_hardcore { 45 } else { 0 };
    let base_u: u32 = if state.is_poisoned {
        16 + 36
    } else if state.is_withered {
        16 + 72
    } else {
        16
    };
    let container_u: u32 = if state.heart_blinking { 16 + 9 } else { 16 };
    let heart_container_uv = sprite_uv(container_u, heart_v, 9, 9);
    let blink_full_uv = sprite_uv(base_u + 54, heart_v, 9, 9);
    let blink_half_uv = sprite_uv(base_u + 63, heart_v, 9, 9);
    let heart_full_uv = sprite_uv(base_u + 36, heart_v, 9, 9);
    let heart_half_uv = sprite_uv(base_u + 45, heart_v, 9, 9);
    let abs_full_uv = sprite_uv(160, heart_v, 9, 9);
    let abs_half_uv = sprite_uv(169, heart_v, 9, 9);

    let total_hearts = ((max_health + absorption) / 2.0).ceil() as i32;
    let mut abs_remaining = absorption;

    for i in (0..total_hearts).rev() {
        let row = (((i + 1) as f32) / 10.0).ceil() as i32 - 1;
        let hx = left + (i % 10) * 8;
        let mut hy = top - row * row_height;

        // Low-health jitter (`GuiIngame.java:554-556`)
        if health_int <= 4 {
            hy += rand.next_int(2);
        }
        // Regeneration bounce (`GuiIngame.java:558-560`)
        if i == regen_heart_idx {
            hy -= 2;
        }

        // Container (16 or 25 when blinking, 0 or 45 when hardcore, 9x9)
        push_modal_rect(&mut out.icons, hx, hy, 9, 9, heart_container_uv, gui_scale);

        // Previous health ghost pass during damage/heal blink (`GuiIngame.java:568-576`)
        if state.heart_blinking {
            if i * 2 + 1 < state.last_player_health {
                push_modal_rect(&mut out.icons, hx, hy, 9, 9, blink_full_uv, gui_scale);
            }
            if i * 2 + 1 == state.last_player_health {
                push_modal_rect(&mut out.icons, hx, hy, 9, 9, blink_half_uv, gui_scale);
            }
        }

        if abs_remaining > 0.0 {
            let uv = if (abs_remaining - absorption).abs() < f32::EPSILON
                && (absorption % 2.0 - 1.0).abs() < f32::EPSILON
            {
                abs_half_uv
            } else {
                abs_full_uv
            };
            push_modal_rect(&mut out.icons, hx, hy, 9, 9, uv, gui_scale);
            abs_remaining -= 2.0;
        } else if i * 2 + 1 < health_int {
            push_modal_rect(&mut out.icons, hx, hy, 9, 9, heart_full_uv, gui_scale);
        } else if i * 2 + 1 == health_int {
            push_modal_rect(&mut out.icons, hx, hy, 9, 9, heart_half_uv, gui_scale);
        }
    }

    // Food / Hunger bar OR Mounted living entity health — GuiIngame.java:598-674
    if let Some(mount_hp_raw) = state.mount_health {
        let mount_hp = if mount_hp_raw.is_finite() {
            mount_hp_raw.max(0.0).ceil() as i32
        } else {
            0
        };
        let mount_max = if state.mount_max_health.is_finite() && state.mount_max_health > 0.0 {
            state.mount_max_health
        } else {
            20.0
        };
        let mut remaining_hearts = (((mount_max + 0.5) as i32) / 2).min(30);
        let mut row_y = top;
        let mut hp_offset = 0i32;
        while remaining_hearts > 0 {
            let row_hearts = remaining_hearts.min(10);
            remaining_hearts -= row_hearts;
            for i in 0..row_hearts {
                let mx = right - i * 8 - 9;
                push_modal_rect(&mut out.icons, mx, row_y, 9, 9, UV_MOUNT_HEART_CONTAINER, gui_scale);
                if i * 2 + 1 + hp_offset < mount_hp {
                    push_modal_rect(&mut out.icons, mx, row_y, 9, 9, UV_MOUNT_HEART_FULL, gui_scale);
                }
                if i * 2 + 1 + hp_offset == mount_hp {
                    push_modal_rect(&mut out.icons, mx, row_y, 9, 9, UV_MOUNT_HEART_HALF, gui_scale);
                }
            }
            row_y -= 10;
            hp_offset += 20;
        }
    } else if !state.riding_vehicle {
        // Food / Hunger bar: 10 icons right-aligned at (sw/2 + 91 - i*8 - 9, top)
        // Hidden when riding a non-living vehicle (Boat/Minecart) per `GuiIngame.java:597-638`!
        let (food_container_uv, food_full_uv, food_half_uv) = if state.is_hunger_effect {
            (UV_FOOD_HUNGER_CONTAINER, UV_FOOD_HUNGER_FULL, UV_FOOD_HUNGER_HALF)
        } else {
            (UV_FOOD_CONTAINER, UV_FOOD_FULL, UV_FOOD_HALF)
        };
        let food = state.food_level.min(20) as i32;
        let jitter_food = state.food_saturation.is_finite()
            && state.food_saturation <= 0.0
            && state.update_counter.rem_euclid(food * 3 + 1) == 0;
        for i in 0..10i32 {
            let fy = if jitter_food {
                top + (rand.next_int(3) - 1)
            } else {
                top
            };
            let fx = right - i * 8 - 9;
            push_modal_rect(&mut out.icons, fx, fy, 9, 9, food_container_uv, gui_scale);

            if i * 2 + 1 < food {
                push_modal_rect(&mut out.icons, fx, fy, 9, 9, food_full_uv, gui_scale);
            } else if i * 2 + 1 == food {
                push_modal_rect(&mut out.icons, fx, fy, 9, 9, food_half_uv, gui_scale);
            }
        }
    }

    // Underwater air bubbles: exact GuiIngame.java:677-689 (`if (entityplayer.isInsideOfMaterial(Material.water))`)
    let bubble_y = armor_y;
    let show_bubbles = state.underwater;
    if show_bubbles {
        let raw_air = if state.air < 300 {
            state.air
        } else {
            state.air_ticks
        };
        let air = raw_air.clamp(0, 300);
        let full = (((air - 2) as f64) * 10.0 / 300.0).ceil().max(0.0) as i32;
        let popping = ((air as f64) * 10.0 / 300.0).ceil().max(0.0) as i32 - full;
        for i in 0..(full + popping) {
            let bx = right - i * 8 - 9;
            let uv = if i < full {
                UV_BUBBLE_FULL
            } else {
                UV_BUBBLE_POPPING
            };
            push_modal_rect(&mut out.icons, bx, bubble_y, 9, 9, uv, gui_scale);
        }
    }
}

fn draw_vanilla_xp_bar(
    out: &mut VanillaHudBatches,
    gui_width: i32,
    gui_height: i32,
    gui_scale: f32,
    state: &VanillaHudState,
) {
    let x = gui_width / 2 - 91;
    let y = gui_height - 32 + 3; // sh - 29

    // Mounted Horse Jump Bar replaces the XP bar & XP level number (`GuiIngame.java:149-156`)
    if let Some(jump_charge) = state.horse_jump_bar {
        push_modal_rect(&mut out.icons, x, y, 182, 5, UV_HORSE_JUMP_BAR_BG, gui_scale);
        let frac = if jump_charge.is_finite() {
            jump_charge.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let filled_w = ((frac * 183.0) as u32).min(182);
        if filled_w > 0 {
            push_modal_rect(
                &mut out.icons,
                x,
                y,
                filled_w,
                5,
                sprite_uv(0, 89, filled_w, 5),
                gui_scale,
            );
        }
        return;
    }

    // Empty XP bar background: (0, 64, 182, 5)
    push_modal_rect(&mut out.icons, x, y, 182, 5, UV_XP_BAR_BG, gui_scale);

    // Filled XP bar: (0, 69, filled_w, 5), exact Java: (int)(experience * (182 + 1))
    let progress = if state.xp_progress.is_finite() {
        state.xp_progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled_w = ((progress * 183.0) as u32).min(182);
    if filled_w > 0 {
        push_modal_rect(
            &mut out.icons,
            x,
            y,
            filled_w,
            5,
            sprite_uv(0, 69, filled_w, 5),
            gui_scale,
        );
    }

    // XP level number with 4-way black outline: exact GuiIngame.java:339-352
    if state.xp_level > 0 {
        let text = state.xp_level.to_string();
        let text_w = measure_text(1.0, &text) as i32;
        let gx = (gui_width - text_w) / 2;
        let gy = gui_height - 31 - 4; // sh - 35

        // 4-way black outline (+1, 0), (-1, 0), (0, +1), (0, -1)
        out.font.push_text(((gx + 1) as f32) * gui_scale, (gy as f32) * gui_scale, gui_scale, &text, BLACK, false);
        out.font.push_text(((gx - 1) as f32) * gui_scale, (gy as f32) * gui_scale, gui_scale, &text, BLACK, false);
        out.font.push_text((gx as f32) * gui_scale, ((gy + 1) as f32) * gui_scale, gui_scale, &text, BLACK, false);
        out.font.push_text((gx as f32) * gui_scale, ((gy - 1) as f32) * gui_scale, gui_scale, &text, BLACK, false);
        // Foreground green (#80FF20)
        out.font
            .push_text((gx as f32) * gui_scale, (gy as f32) * gui_scale, gui_scale, &text, XP_LEVEL_COLOR, false);
    }
}

/// Renders mixed CP437 ASCII + full 256-page BMP Unicode text into [`VanillaHudBatches`],
/// keeping page `0x04` (Cyrillic) in `out.font_unicode04` and all other pages in `out.font_unicode_pages`.
#[allow(clippy::too_many_arguments)]
fn push_hud_text(
    out: &mut VanillaHudBatches,
    x: f32,
    y: f32,
    scale: f32,
    text: &str,
    default_color: [f32; 4],
    shadow: bool,
) -> f32 {
    let w = crate::quad::push_unicode_text_paged(
        &mut out.font,
        &mut out.font_unicode_pages,
        Some(&mut out.solid),
        x,
        y,
        scale,
        text,
        default_color,
        shadow,
    );
    if let Some(p04) = out.font_unicode_pages.get_mut(&0x04)
        && !p04.is_empty()
    {
        let base = out.font_unicode04.vertices.len() as u32;
        out.font_unicode04.vertices.extend_from_slice(&p04.vertices);
        out.font_unicode04
            .indices
            .extend(p04.indices.iter().map(|&idx| idx + base));
        p04.clear();
    }
    w
}

fn draw_vanilla_selected_item(
    out: &mut VanillaHudBatches,
    gui_width: i32,
    gui_height: i32,
    gui_scale: f32,
    state: &VanillaHudState,
) {
    if state.remaining_highlight_ticks <= 0 {
        return;
    }
    let Some(ref raw_name) = state.held_item_name else {
        return;
    };
    if raw_name.is_empty() {
        return;
    }

    // Exact GuiIngame.renderSelectedItem lines 359-378:
    let display = if state.held_item_has_custom_name {
        format!("§o{raw_name}")
    } else {
        raw_name.clone()
    };
    let text_w = crate::quad::measure_unicode_text(1.0, &display) as i32;
    let x = (gui_width - text_w) / 2;
    let mut y = gui_height - 59;
    if !state.show_survival_bars {
        y += 14;
    }
    let alpha_u8 = ((state.remaining_highlight_ticks as f32) * 256.0 / 10.0) as i32;
    let alpha_u8 = alpha_u8.min(255);
    if alpha_u8 > 0 {
        push_hud_text(
            out,
            (x as f32) * gui_scale,
            (y as f32) * gui_scale,
            gui_scale,
            &display,
            [1.0, 1.0, 1.0, (alpha_u8 as f32) / 255.0],
            true,
        );
    }
}

fn draw_vanilla_demo(
    out: &mut VanillaHudBatches,
    gui_width: i32,
    gui_scale: f32,
    state: &VanillaHudState,
) {
    let Some(total_world_time) = state.demo_world_time else {
        return;
    };
    let text = format_demo_timer(total_world_time);
    let text_w = crate::quad::measure_unicode_text(1.0, &text) as i32;
    let x = gui_width - text_w - 10;
    push_hud_text(out, (x as f32) * gui_scale, 5.0 * gui_scale, gui_scale, &text, WHITE, true);
}

fn draw_vanilla_boss_bar(
    out: &mut VanillaHudBatches,
    gui_width: i32,
    gui_scale: f32,
    state: &VanillaHudState,
) {
    let Some(ref boss_name) = state.boss_name else {
        return;
    };
    if boss_name.is_empty() {
        return;
    }

    let bar_x = gui_width / 2 - 91;
    let bar_y = 12;
    push_modal_rect(&mut out.icons, bar_x, bar_y, 182, 5, UV_BOSS_BAR_BG, gui_scale);

    let frac = if state.boss_health_frac.is_finite() {
        state.boss_health_frac.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled_w = ((frac * 183.0) as u32).min(182);
    if filled_w > 0 {
        push_modal_rect(
            &mut out.icons,
            bar_x,
            bar_y,
            filled_w,
            5,
            sprite_uv(0, 79, filled_w, 5),
            gui_scale,
        );
    }

    // Exact GuiIngame.java:712: drawStringWithShadow(name, sw/2 - getStringWidth(name)/2, bar_y - 10, 0xFFFFFF)
    let name_w = crate::quad::measure_unicode_text(1.0, boss_name) as i32;
    let nx = ((gui_width / 2 - name_w / 2) as f32) * gui_scale;
    let ny = ((bar_y - 10) as f32) * gui_scale;
    push_hud_text(out, nx, ny, gui_scale, boss_name, WHITE, true);
}

fn draw_vanilla_scoreboard(
    out: &mut VanillaHudBatches,
    gui_width: i32,
    gui_height: i32,
    gui_scale: f32,
    sb: &ScoreboardData,
    style: Option<SidebarStyle>,
) {
    // Exact GuiIngame.java:434-455: `#` player-name filtering happens on raw entry names in
    // `Scoreboard` BEFORE team prefix/suffix formatting; do not drop formatted lines starting with `#`!
    let mut visible_lines: Vec<&str> = sb.lines.iter().map(String::as_str).collect();
    if visible_lines.is_empty() {
        return;
    }

    let zoom = style.map_or(1., |v| v.size.clamp(50, 150) as f32 / 100.);
    let viewport_width = (gui_width as f32 / zoom) as i32;
    let viewport_height = (gui_height as f32 / zoom) as i32;
    let sidebar_scale = gui_scale * zoom;
    let line_height = 9 + style.map_or(0, |v| v.gap as i32);
    let all_scored = visible_lines.iter().all(|line| {
        line.rsplit_once('\t')
            .and_then(|(_, sc)| sc.trim().parse::<i32>().ok())
            .is_some()
    });
    if all_scored {
        visible_lines.sort_by(|a, b| {
            let sa = a.rsplit_once('\t').and_then(|(_, sc)| sc.trim().parse::<i32>().ok()).unwrap_or(0);
            let sb = b.rsplit_once('\t').and_then(|(_, sc)| sc.trim().parse::<i32>().ok()).unwrap_or(0);
            sb.cmp(&sa)
        });
    }
    if visible_lines.len() > 15 {
        visible_lines.truncate(15);
    }

    let mut max_w = crate::quad::measure_unicode_text(1.0, &sb.title) as i32;
    for &line in &visible_lines {
        let w = if let Some((entry, score)) = line.rsplit_once('\t') {
            (crate::quad::measure_unicode_text(1.0, entry)
                + crate::quad::measure_unicode_text(1.0, ": ")
                + crate::quad::measure_unicode_text(1.0, score)) as i32
        } else {
            crate::quad::measure_unicode_text(1.0, line) as i32
        };
        max_w = max_w.max(w);
    }

    let total_lines_h = (visible_lines.len() as i32) * line_height;
    let top_margin = line_height + 1;
    let left_x =
        style.map_or(viewport_width - max_w - 3, |v| 2 + (viewport_width - max_w - 5).max(0) * v.x as i32 / 100);
    let right_x = left_x + max_w + 2;
    let bottom_y = style.map_or(viewport_height / 2 + total_lines_h / 3, |v| {
        let low = (total_lines_h + top_margin).min(viewport_height);
        (viewport_height / 2 + total_lines_h / 3 + (v.y as i32 - 50) * viewport_height / 100)
            .clamp(low, viewport_height)
    });
    let body_bg = [0.0, 0.0, 0.0, style.map_or(80. / 255., |v| v.alpha as f32 / 100.)];
    let title_bg = [0.0, 0.0, 0.0, style.map_or(96. / 255., |v| v.alpha as f32 / 100.)];
    let score_red = [1.0, 85.0 / 255.0, 85.0 / 255.0, 1.0];

    let body_top_y = bottom_y - total_lines_h;
    if !sb.title.is_empty() {
        let title_y = body_top_y - line_height - 1;
        out.solid.push_rect(
            ((left_x - 2) as f32) * sidebar_scale,
            (title_y as f32) * sidebar_scale,
            ((right_x - (left_x - 2)) as f32) * sidebar_scale,
            (line_height as f32) * sidebar_scale,
            title_bg,
        );
        out.solid.push_rect(
            ((left_x - 2) as f32) * sidebar_scale,
            ((body_top_y - 1) as f32) * sidebar_scale,
            ((right_x - (left_x - 2)) as f32) * sidebar_scale,
            1.0 * sidebar_scale,
            body_bg,
        );
        let title_w = crate::quad::measure_unicode_text(1.0, &sb.title) as i32;
        push_hud_text(
            out,
            ((left_x + max_w / 2 - title_w / 2) as f32) * sidebar_scale,
            ((body_top_y - line_height) as f32) * sidebar_scale,
            sidebar_scale,
            &sb.title,
            WHITE,
            false,
        );
    }

    for (idx, line) in visible_lines.iter().enumerate() {
        let line_y = body_top_y + (idx as i32) * line_height;
        out.solid.push_rect(
            ((left_x - 2) as f32) * sidebar_scale,
            (line_y as f32) * sidebar_scale,
            ((right_x - (left_x - 2)) as f32) * sidebar_scale,
            (line_height as f32) * sidebar_scale,
            body_bg,
        );
        if let Some((entry, score)) = line.rsplit_once('\t') {
            push_hud_text(
                out,
                (left_x as f32) * sidebar_scale,
                (line_y as f32) * sidebar_scale,
                sidebar_scale,
                entry,
                WHITE,
                false,
            );
            let score_w = crate::quad::measure_unicode_text(1.0, score);
            let score_x = ((right_x as f32) - score_w) * sidebar_scale;
            push_hud_text(out, score_x, (line_y as f32) * sidebar_scale, sidebar_scale, score, score_red, false);
        } else {
            push_hud_text(
                out,
                (left_x as f32) * sidebar_scale,
                (line_y as f32) * sidebar_scale,
                sidebar_scale,
                line,
                WHITE,
                false,
            );
        }
    }
}

/// Exact vanilla 1.8.9 `GuiNewChat.calculateChatboxWidth(float)` (`GuiNewChat.java:311-315`):
/// `MathHelper.floor_float(f * (320 - 40) + 40)` (`40..=320` px).
#[inline]
pub fn calculate_chatbox_width(chat_width: f32) -> i32 {
    let f = if chat_width.is_finite() {
        chat_width.clamp(0.0, 1.0)
    } else {
        1.0
    };
    (f * (320.0 - 40.0) + 40.0).floor() as i32
}

/// Exact vanilla 1.8.9 `GuiNewChat.calculateChatboxHeight(float)` (`GuiNewChat.java:317-321`):
/// `MathHelper.floor_float(f * (180 - 20) + 20)` (`20..=180` px).
#[inline]
pub fn calculate_chatbox_height(chat_height: f32) -> i32 {
    let f = if chat_height.is_finite() {
        chat_height.clamp(0.0, 1.0)
    } else {
        1.0
    };
    (f * (180.0 - 20.0) + 20.0).floor() as i32
}

/// Strips legacy `§<code>` formatting sequences when `gameSettings.chatColours == false`
/// (`EnumChatFormatting.getTextWithoutFormattingCodes`).
fn strip_chat_formatting(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            let _ = chars.next();
            continue;
        }
        out.push(ch);
    }
    out
}

fn draw_vanilla_chat(out: &mut VanillaHudBatches, gui_height: i32, gui_scale: f32, state: &VanillaHudState) {
    // Exact GuiNewChat.java:36: skip drawing entirely when Chat Visibility is Hidden (2).
    if state.chat_visibility >= 2 {
        return;
    }
    let lines = &state.chat_lines;
    if lines.is_empty() {
        return;
    }

    let line_height = 9 + state.chat_gap as i32;
    const FADE_END: f64 = 10.0; // 200 ticks at 20 TPS (GuiNewChat.java:50)

    let chat_scale = if state.chat_scale.is_finite() { state.chat_scale.clamp(0.0, 1.0) } else { 1.0 };
    if chat_scale <= 0.0 {
        return;
    }

    // Exact GuiNewChat.java:297-321 line count and width scaled by chatScale.
    let chat_gui_height =
        calculate_chatbox_height(if state.chat_open { state.chat_height_focused } else { state.chat_height_unfocused });
    let max_visible = (chat_gui_height / line_height).max(1) as usize;
    let chat_gui_width = calculate_chatbox_width(state.chat_width) as f32;
    let chat_width = (chat_gui_width / chat_scale).ceil();
    let chat_pixel_scale = gui_scale * chat_scale;

    let chat_opacity = if state.chat_opacity.is_finite() { state.chat_opacity.clamp(0.0, 1.0) } else { 1.0 };
    let opacity_scale = chat_opacity * 0.9 + 0.1;

    // GuiIngame.java:262 translates (0, sh - 48), GuiNewChat.java:43 translates (2, 20) then scales by chat_scale.
    let base_x_px = 2.0 * gui_scale;
    let base_y_px = ((gui_height - 48 + 20) as f32) * gui_scale;
    let scroll_off = if state.chat_open { state.chat_scroll_pos.min(lines.len().saturating_sub(1)) } else { 0 };
    let end = lines.len().saturating_sub(scroll_off);
    let start = end.saturating_sub(max_visible);
    let mut visible_rows = 0i32;

    for msg in lines[start..end].iter().rev() {
        let base_alpha_u8 = if state.chat_open {
            255i32
        } else {
            if !msg.age_secs.is_finite() || msg.age_secs < 0.0 || (msg.age_secs as f64) >= FADE_END {
                continue;
            }
            // Exact GuiNewChat.java:51-56 IEEE-754 double curve
            let t = ((1.0 - (msg.age_secs as f64) / FADE_END) * 10.0).clamp(0.0, 1.0);
            (255.0 * t * t) as i32
        };

        let alpha_u8 = ((base_alpha_u8 as f32) * opacity_scale) as i32;
        if alpha_u8 <= 3 {
            continue;
        }

        let gy_px = base_y_px - (((visible_rows + 1) * line_height) as f32) * chat_pixel_scale;
        if gy_px < 0.0 {
            break;
        }
        let bg_alpha = state.chat_bg.map_or((alpha_u8 / 2) as f32 / 255., |a| a as f32 / 100. * alpha_u8 as f32 / 255.);
        let text_alpha = (alpha_u8 as f32) / 255.0;

        // GuiNewChat.java:66: drawRect(0, -row*9 - 9, width + 4, -row*9, (alpha_u8 / 2) << 24)
        out.solid.push_rect(
            base_x_px,
            gy_px,
            (chat_width + 4.0) * chat_pixel_scale,
            (line_height as f32) * chat_pixel_scale,
            [0.0, 0.0, 0.0, bg_alpha],
        );
        if state.chat_open
            && let Some(&(_, left, right)) =
                state.chat_highlights.iter().find(|&&(idx, _, _)| idx == scroll_off + visible_rows as usize)
        {
            out.solid.push_rect(
                base_x_px + left * chat_pixel_scale,
                gy_px,
                (right - left) * chat_pixel_scale,
                line_height as f32 * chat_pixel_scale,
                [0.26, 0.49, 0.96, 0.62],
            );
        }
        // GuiNewChat.java:68-69: strip § formatting when chatColours == false, then drawStringWithShadow
        let stripped;
        let display_text = if state.chat_colors {
            msg.text.as_str()
        } else {
            stripped = strip_chat_formatting(&msg.text);
            stripped.as_str()
        };
        push_hud_text(
            out,
            base_x_px,
            gy_px + chat_pixel_scale,
            chat_pixel_scale,
            display_text,
            [1.0, 1.0, 1.0, text_alpha],
            true,
        );
        visible_rows += 1;
    }

    // Exact GuiNewChat.java:77-90 open-chat scrollbar when history exceeds visible lines
    if state.chat_open && visible_rows > 0 {
        let total = state.chat_total_lines.max(lines.len()) as i32;
        let total_px = total * line_height + total;
        let visible_px = visible_rows * line_height + visible_rows;
        if total_px != visible_px && total > 0 && total_px > 0 {
            let scroll_y = (state.chat_scroll_pos as i32) * visible_px / total;
            let bar_h = visible_px * visible_px / total_px;
            let bar_alpha = if scroll_y > 0 { 170.0 / 255.0 } else { 96.0 / 255.0 };
            // 13382451 = 0xCC3333 when isScrolled, 3355562 = 0x3333AA otherwise
            let bar_rgb = if state.chat_is_scrolled {
                [0xCC as f32 / 255.0, 0x33 as f32 / 255.0, 0x33 as f32 / 255.0]
            } else {
                [0x33 as f32 / 255.0, 0x33 as f32 / 255.0, 0xAA as f32 / 255.0]
            };
            // GuiNewChat.java:79 translates -3.0 from base_x=2.0 -> x = -1 (clamp >= 0 for display)
            let sb_x_px = (base_x_px - 3.0 * chat_pixel_scale).max(0.0);
            let sb_top_px = base_y_px - ((scroll_y + bar_h) as f32) * chat_pixel_scale;
            out.solid.push_rect(
                sb_x_px,
                sb_top_px,
                2.0 * chat_pixel_scale,
                (bar_h as f32) * chat_pixel_scale,
                [bar_rgb[0], bar_rgb[1], bar_rgb[2], bar_alpha],
            );
            // Highlight strip: 13421772 = 0xCCCCCC (1px right half)
            out.solid.push_rect(
                sb_x_px + chat_pixel_scale,
                sb_top_px,
                chat_pixel_scale,
                (bar_h as f32) * chat_pixel_scale,
                [0xCC as f32 / 255.0, 0xCC as f32 / 255.0, 0xCC as f32 / 255.0, bar_alpha],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad_uvs(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
        let base = quad_idx * 4;
        [
            list.vertices[base].uv[0],
            list.vertices[base].uv[1],
            list.vertices[base + 2].uv[0],
            list.vertices[base + 2].uv[1],
        ]
    }

    fn quad_rect(list: &UiDrawList, quad_idx: usize) -> [f32; 4] {
        let base = quad_idx * 4;
        let x0 = list.vertices[base].pos[0];
        let y0 = list.vertices[base].pos[1];
        let x1 = list.vertices[base + 2].pos[0];
        let y1 = list.vertices[base + 2].pos[1];
        [x0, y0, x1 - x0, y1 - y0]
    }

    #[test]
    fn vanilla_hud_air_bubbles_absorption_xp_outline_and_scoreboard_exact_189() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_width = res.scaled_width as i32; // 427
        let gui_height = res.scaled_height as i32; // 240
        let gui_scale = res.scale_factor as f32;

        let mut state = VanillaHudState::default();
        state.selected_slot = 8;
        state.health = 20.0;
        state.max_health = 20.0;
        state.absorption = 3.0; // 1 full + 1 half golden absorption heart on row 2
        state.armor = 20;
        state.food_level = 20;
        state.underwater = true;
        // air_ticks = 151 -> full = ceil((149*10)/300) = ceil(4.966) = 5, popping = ceil(151*10/300) - 5 = 6 - 5 = 1
        state.air_ticks = 151;
        state.xp_progress = 1.0;
        state.xp_level = 7;
        state.scoreboard = ScoreboardData {
            title: "SCORE".to_string(),
            lines: vec!["Steve".to_string(), "Alex".to_string()],
        };
        state.chat_lines = vec![ChatMessage {
            text: "Hello".to_string(),
            age_secs: 1.0,
        }];

        let batches = build_vanilla_hud(1280, 720, 0, &state);

        // Hotbar selector at slot 8: (sw/2 - 91 - 1 + 8*20, sh - 23, 24x22)
        assert_eq!(
            quad_rect(&batches.widgets, 1),
            [
                ((gui_width / 2 - 91 - 1 + 8 * 20) as f32) * gui_scale,
                ((gui_height - 23) as f32) * gui_scale,
                24.0 * gui_scale,
                22.0 * gui_scale
            ]
        );

        // With 20 max_health + 3 absorption -> 12 hearts -> 2 health rows -> row_height = 10, armor_y = sh - 59
        // Exact GuiIngame.java:509,684: air bubbles use `var18` (same Y as `armor_y` = sh - 59).
        let expected_armor_y = ((gui_height - 59) as f32) * gui_scale;
        let expected_bubble_y = expected_armor_y;
        let mut full_bubbles = 0;
        let mut popping_bubbles = 0;
        let mut abs_full = 0;
        let mut abs_half = 0;
        for q in 0..batches.icons.quad_count() {
            let uv = quad_uvs(&batches.icons, q);
            let rect = quad_rect(&batches.icons, q);
            if uv == UV_ARMOR_FULL {
                assert_eq!(rect[1], expected_armor_y);
            } else if uv == UV_BUBBLE_FULL {
                assert_eq!(rect[1], expected_bubble_y);
                full_bubbles += 1;
            } else if uv == UV_BUBBLE_POPPING {
                assert_eq!(rect[1], expected_bubble_y);
                // Popping bubble is index 5 (right-aligned): sw/2 + 91 - 5*8 - 9
                assert_eq!(rect[0], ((gui_width / 2 + 91 - 5 * 8 - 9) as f32) * gui_scale);
                popping_bubbles += 1;
            } else if uv == UV_HEART_ABSORPTION_FULL {
                abs_full += 1;
            } else if uv == UV_HEART_ABSORPTION_HALF {
                abs_half += 1;
            }
        }
        assert_eq!(full_bubbles, 5);
        assert_eq!(popping_bubbles, 1);
        assert_eq!(abs_full, 1);
        assert_eq!(abs_half, 1);

        // XP level "7" positioned at ((sw - text_w)/2, sh - 35) with 4 black outline passes + 1 green pass
        let text_w = measure_text(1.0, "7") as i32;
        let gx = (gui_width - text_w) / 2;
        let gy = gui_height - 35;
        assert_eq!(batches.font.vertices[0].pos, [((gx + 1) as f32) * gui_scale, (gy as f32) * gui_scale]);
        assert_eq!(batches.font.vertices[0].color, BLACK);
        assert_eq!(batches.font.vertices[4].pos, [((gx - 1) as f32) * gui_scale, (gy as f32) * gui_scale]);
        assert_eq!(batches.font.vertices[8].pos, [(gx as f32) * gui_scale, ((gy + 1) as f32) * gui_scale]);
        assert_eq!(batches.font.vertices[12].pos, [(gx as f32) * gui_scale, ((gy - 1) as f32) * gui_scale]);
        assert_eq!(batches.font.vertices[16].pos, [(gx as f32) * gui_scale, (gy as f32) * gui_scale]);
        assert_eq!(batches.font.vertices[16].color, XP_LEVEL_COLOR);

        // Scoreboard rects (title + 1px divider + 2 lines = 4 solid quads) + 1 chat solid quad = 5 solid quads
        assert_eq!(batches.solid.quad_count(), 5);
        // Chat rect at (2, sh - 28 - 9, 324, 9) matching GuiIngame.java:262 + GuiNewChat.java:43,66
        assert_eq!(
            quad_rect(&batches.solid, 4),
            [2.0 * gui_scale, ((gui_height - 37) as f32) * gui_scale, 324.0 * gui_scale, 9.0 * gui_scale]
        );
    }

    #[test]
    fn vanilla_hotbar_renders_durability_bar_and_alpha_masked_glint() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_width = res.scaled_width as i32;
        let gui_height = res.scaled_height as i32;
        let gui_scale = res.scale_factor as f32;

        let sword_uv = [0.0, 0.0, 0.0625, 0.0625];
        let block_uv = [0.125, 0.0, 0.1875, 0.0625];
        let iso_uv = [0.25, 0.0, 0.3125, 0.0625];

        let mut state = VanillaHudState::default();
        state.hotbar[0] = HotbarSlot {
            item_id: 276,
            count: 1,
            uv: Some(sword_uv),
            atlas_kind: 0,
            color: WHITE,
            durability_frac: Some(0.5),
            has_glint: true,
            ..HotbarSlot::default()
        };
        state.hotbar[1] = HotbarSlot {
            item_id: 1,
            count: 1,
            uv: Some(block_uv),
            atlas_kind: 1,
            color: WHITE,
            has_glint: true,
            ..HotbarSlot::default()
        };
        state.hotbar[2] = HotbarSlot {
            item_id: 49,
            count: 1,
            uv: Some(iso_uv),
            atlas_kind: 2,
            color: WHITE,
            has_glint: true,
            ..HotbarSlot::default()
        };

        let batches = build_vanilla_hud(1280, 720, 0, &state);
        // ZERO solid purple squares on the hotbar: `batches.solid` holds ONLY the 3 durability quads!
        assert_eq!(batches.solid.quad_count(), 3);
        let item_x = gui_width / 2 - 90 + 2;
        let item_y = gui_height - 16 - 3;

        // Slot 0 (`atlas_kind = 0` -> `item_icons`): item quad + alpha-masked glint quad with SAME UV & sentinel color
        assert_eq!(batches.item_icons.quad_count(), 2);
        assert_eq!(quad_uvs(&batches.item_icons, 0), sword_uv);
        assert_eq!(quad_uvs(&batches.item_icons, 1), sword_uv);
        assert_eq!(
            quad_rect(&batches.item_icons, 1),
            [(item_x as f32) * gui_scale, (item_y as f32) * gui_scale, 16.0 * gui_scale, 16.0 * gui_scale]
        );
        for v in &batches.item_icons.vertices[4..8] {
            assert_eq!(v.color, ITEM_GLINT_MASK_COLOR);
            assert_eq!(v.color, [0.502, 0.251, 0.800, -1.0]);
        }

        // Slot 1 (`atlas_kind = 1` -> `block_icons`): block quad + alpha-masked glint quad
        assert_eq!(batches.block_icons.quad_count(), 2);
        assert_eq!(quad_uvs(&batches.block_icons, 1), block_uv);
        assert_eq!(batches.block_icons.vertices[4].color, ITEM_GLINT_MASK_COLOR);

        // Slot 2 (`atlas_kind = 2` -> `block_iso_icons`): iso block quad + alpha-masked glint quad
        assert_eq!(batches.block_iso_icons.quad_count(), 2);
        assert_eq!(quad_uvs(&batches.block_iso_icons, 1), iso_uv);
        assert_eq!(batches.block_iso_icons.vertices[4].color, ITEM_GLINT_MASK_COLOR);

        // Durability bar black bg at (item_x + 2, item_y + 13, 13, 2)
        assert_eq!(
            quad_rect(&batches.solid, 0),
            [((item_x + 2) as f32) * gui_scale, ((item_y + 13) as f32) * gui_scale, 13.0 * gui_scale, 2.0 * gui_scale]
        );
        // Durability bar dark trough 12x1
        assert_eq!(
            quad_rect(&batches.solid, 1),
            [((item_x + 2) as f32) * gui_scale, ((item_y + 13) as f32) * gui_scale, 12.0 * gui_scale, 1.0 * gui_scale]
        );
        // Durability bar colored fill at 50%: round(13 * 0.5) = 7px wide
        assert_eq!(
            quad_rect(&batches.solid, 2),
            [((item_x + 2) as f32) * gui_scale, ((item_y + 13) as f32) * gui_scale, 7.0 * gui_scale, 1.0 * gui_scale]
        );
    }

    #[test]
    fn vanilla_hud_poison_wither_hardcore_hunger_air_boss_and_horse_jump_bar() {
        // 1. Poison + Hunger effect + air < 300 + Boss bar + Horse jump bar
        let state = VanillaHudState {
            health: 15.0,
            max_health: 20.0,
            food_level: 17,
            air: 150,
            underwater: true,
            is_poisoned: true,
            is_hunger_effect: true,
            boss_name: Some("§5Ender Dragon".to_string()),
            boss_health_frac: 0.5,
            horse_jump_bar: Some(0.5),
            xp_progress: 0.8,
            xp_level: 42,
            ..VanillaHudState::default()
        };
        let batches = build_vanilla_hud(1280, 720, 0, &state);

        let mut poison_full = 0;
        let mut poison_half = 0;
        let mut hunger_full = 0;
        let mut hunger_half = 0;
        let mut bubbles = 0;
        let mut saw_boss_bg = false;
        let mut saw_boss_fill = false;
        let mut saw_jump_bg = false;
        let mut saw_jump_fill = false;
        let mut saw_xp_bg = false;

        for q in 0..batches.icons.quad_count() {
            let uv = quad_uvs(&batches.icons, q);
            if uv == UV_HEART_POISON_FULL {
                poison_full += 1;
            } else if uv == UV_HEART_POISON_HALF {
                poison_half += 1;
            } else if uv == UV_FOOD_HUNGER_FULL {
                hunger_full += 1;
            } else if uv == UV_FOOD_HUNGER_HALF {
                hunger_half += 1;
            } else if uv == UV_BUBBLE_FULL || uv == UV_BUBBLE_POPPING {
                bubbles += 1;
            } else if uv == UV_BOSS_BAR_BG {
                saw_boss_bg = true;
            } else if uv == sprite_uv(0, 79, 91, 5) {
                saw_boss_fill = true;
            } else if uv == UV_HORSE_JUMP_BAR_BG {
                saw_jump_bg = true;
            } else if uv == sprite_uv(0, 89, 91, 5) {
                saw_jump_fill = true;
            } else if uv == UV_XP_BAR_BG {
                saw_xp_bg = true;
            }
        }
        assert_eq!(poison_full, 7);
        assert_eq!(poison_half, 1);
        assert_eq!(hunger_full, 8);
        assert_eq!(hunger_half, 1);
        assert_eq!(bubbles, 5);
        assert!(saw_boss_bg && saw_boss_fill, "boss bar must render bg + purple fill");
        assert!(saw_jump_bg && saw_jump_fill, "horse jump bar must render bg + charge fill");
        assert!(!saw_xp_bg, "horse jump bar must replace XP bar");
        // Boss name "§5Ender Dragon" renders in font with purple color (shadow pass first, then fg)
        assert!(!batches.font.is_empty());
        assert_eq!(
            batches.font.vertices[12 * 4].color,
            [170.0 / 255.0, 0.0, 170.0 / 255.0, 1.0]
        );

        // 2. Wither + Hardcore + Absorption hearts (y = 45 row)
        let hc_state = VanillaHudState {
            health: 10.0,
            max_health: 20.0,
            absorption: 4.0,
            is_withered: true,
            is_hardcore: true,
            ..VanillaHudState::default()
        };
        let hc_batches = build_vanilla_hud(1280, 720, 0, &hc_state);
        let mut hc_containers = 0;
        let mut hc_wither = 0;
        let mut hc_abs = 0;
        for q in 0..hc_batches.icons.quad_count() {
            let uv = quad_uvs(&hc_batches.icons, q);
            if uv == UV_HEART_HARDCORE_CONTAINER {
                hc_containers += 1;
            } else if uv == sprite_uv(124, 45, 9, 9) {
                hc_wither += 1;
            } else if uv == UV_HEART_HARDCORE_ABSORPTION_FULL {
                hc_abs += 1;
            }
        }
        assert_eq!(hc_containers, 12);
        assert_eq!(hc_wither, 5);
        assert_eq!(hc_abs, 2);
    }

    #[test]
    fn gui_ingame_heart_blink_poison_precedence_regen_jitter_mount_selected_and_demo() {
        let res = calc_gui_scale(1280, 720, 0); // scale 3, 427x240
        let gui_width = res.scaled_width as i32;
        let gui_height = res.scaled_height as i32;
        let gui_scale = res.scale_factor as f32;

        // 1. Health tracker blink math (GuiIngame.java:479-495)
        let mut tracker = VanillaHudHealthTracker {
            player_health: 20,
            last_player_health: 20,
            last_system_time_ms: 1000,
            health_update_counter: 0,
        };
        let (_, prev) = tracker.update(14.0, 20, 100, 1200);
        assert_eq!(prev, 20);
        assert_eq!(tracker.health_update_counter, 120);
        // At tick 116: (120 - 116) / 3 = 1 -> 1 % 2 == 1 -> blinking!
        let (blinking, prev_blink) = tracker.update(14.0, 0, 116, 1500);
        assert!(blinking);
        assert_eq!(prev_blink, 20);

        // 2. Poison takes precedence over Wither + blinking containers & prev-health pass + regen bounce + mount health
        let state = VanillaHudState {
            health: 4.0, // <= 4 triggers low-health jitter
            max_health: 20.0,
            update_counter: 3, // regen bounce hits heart index 3 (3 % 25 = 3)
            heart_blinking: true,
            last_player_health: 10,
            is_poisoned: true,
            is_withered: true, // Poison must take precedence per GuiIngame.java:540-544!
            is_regenerating: true,
            mount_health: Some(25.0), // 12 full + 1 half mount heart across 2 rows
            mount_max_health: 30.0,   // 15 mount heart containers
            held_item_name: Some("Excalibur".to_string()),
            held_item_has_custom_name: true,
            remaining_highlight_ticks: 5, // alpha = 5 * 256 / 10 = 128
            demo_world_time: Some(DEMO_TOTAL_TICKS - 1200), // 60 seconds -> "1:00"
            ..VanillaHudState::default()
        };
        let batches = build_vanilla_hud(1280, 720, 0, &state);

        let mut blink_containers = 0;
        let mut poison_full = 0;
        let mut poison_blink_full = 0;
        let mut mount_containers = 0;
        let mut mount_full = 0;
        let mut mount_half = 0;
        let mut saw_regen_bounce = false;
        let heart_y_base = ((gui_height - 39) as f32) * gui_scale;
        let heart_3_x = ((gui_width / 2 - 91 + 3 * 8) as f32) * gui_scale;

        for q in 0..batches.icons.quad_count() {
            let uv = quad_uvs(&batches.icons, q);
            let rect = quad_rect(&batches.icons, q);
            if uv == UV_HEART_CONTAINER_BLINK {
                blink_containers += 1;
                // Heart 3 has regen bounce (-2px) and jitter (0 or +1px), so y < heart_y_base
                if (rect[0] - heart_3_x).abs() < 1e-3 && rect[1] < heart_y_base {
                    saw_regen_bounce = true;
                }
            } else if uv == UV_HEART_POISON_FULL {
                poison_full += 1;
            } else if uv == sprite_uv(52 + 54, 0, 9, 9) {
                poison_blink_full += 1;
            } else if uv == UV_MOUNT_HEART_CONTAINER {
                mount_containers += 1;
            } else if uv == UV_MOUNT_HEART_FULL {
                mount_full += 1;
            } else if uv == UV_MOUNT_HEART_HALF {
                mount_half += 1;
            }
        }
        assert_eq!(blink_containers, 10);
        assert_eq!(poison_full, 2);
        assert_eq!(poison_blink_full, 5);
        assert!(saw_regen_bounce, "regeneration heart must bounce upward by -2px");
        assert_eq!(mount_containers, 15);
        assert_eq!(mount_full, 12);
        assert_eq!(mount_half, 1);

        // Demo timer formatting
        assert_eq!(format_demo_timer(DEMO_TOTAL_TICKS - 1200), "Remaining time: 1:00");
        assert_eq!(format_demo_timer(DEMO_TOTAL_TICKS), "Demo time has expired!");
        assert!(!batches.font.is_empty());

        // 3. Creative mode held item name shifts +14px down (`sh - 45`) and horse jump bar still renders
        let creative = VanillaHudState {
            show_survival_bars: false,
            horse_jump_bar: Some(0.5),
            held_item_name: Some("Sword".to_string()),
            remaining_highlight_ticks: 40,
            ..VanillaHudState::default()
        };
        let c_batches = build_vanilla_hud(1280, 720, 0, &creative);
        assert!(
            (0..c_batches.icons.quad_count()).any(|q| quad_uvs(&c_batches.icons, q) == UV_HORSE_JUMP_BAR_BG),
            "horse jump bar must still render in Creative mode"
        );
        // Foreground quad of "Sword" (5 chars) starts at quad index 5 (quads 0..5 are drop shadow pass)
        let fg_rect = quad_rect(&c_batches.font, 5);
        assert!((fg_rect[1] - ((gui_height - 59 + 14) as f32) * gui_scale).abs() < 1e-3);

        // 4. Open chat with > visible lines emits vanilla scrollbar (2 solid quads beyond message backgrounds)
        let chat_state = VanillaHudState {
            chat_open: true,
            chat_scroll_pos: 2,
            chat_total_lines: 30,
            chat_is_scrolled: true,
            chat_lines: (0..12)
                .map(|i| ChatMessage {
                    text: format!("Msg {i}"),
                    age_secs: 50.0, // old messages still visible when chat_open == true!
                })
                .collect(),
            ..VanillaHudState::default()
        };
        let chat_batches = build_vanilla_hud(1280, 720, 0, &chat_state);
        // 12 chat_lines with chat_scroll_pos=2 shows 10 visible message background quads + 2 scrollbar quads = 12 solid quads
        assert_eq!(chat_batches.solid.quad_count(), 12);
    }

    #[test]
    fn phase8_fractional_absorption_ceil_and_vanilla_chat_settings() {
        // 1. Fractional absorption (`GuiIngame.java:506`: ceiling_float_int):
        //    2.5 -> ceil = 3.0 -> 1 full + 1 half golden absorption heart (NOT 2 full!)
        let mut st_2_5 = VanillaHudState::default();
        st_2_5.absorption = 2.5;
        let b_2_5 = build_vanilla_hud(1280, 720, 0, &st_2_5);
        let mut full = 0;
        let mut half = 0;
        for q in 0..b_2_5.icons.quad_count() {
            let uv = quad_uvs(&b_2_5.icons, q);
            if uv == UV_HEART_ABSORPTION_FULL {
                full += 1;
            } else if uv == UV_HEART_ABSORPTION_HALF {
                half += 1;
            }
        }
        assert_eq!(full, 1, "2.5 absorption (ceil=3) must draw 1 full golden heart");
        assert_eq!(half, 1, "2.5 absorption (ceil=3) must draw 1 half golden heart");

        // 0.25 -> ceil = 1.0 -> 0 full + 1 half golden absorption heart
        let mut st_0_25 = VanillaHudState::default();
        st_0_25.absorption = 0.25;
        let b_0_25 = build_vanilla_hud(1280, 720, 0, &st_0_25);
        let full_small = (0..b_0_25.icons.quad_count())
            .filter(|&q| quad_uvs(&b_0_25.icons, q) == UV_HEART_ABSORPTION_FULL)
            .count();
        let half_small = (0..b_0_25.icons.quad_count())
            .filter(|&q| quad_uvs(&b_0_25.icons, q) == UV_HEART_ABSORPTION_HALF)
            .count();
        assert_eq!(full_small, 0);
        assert_eq!(half_small, 1);

        // 2. Vanilla GuiNewChat formulas & settings:
        assert_eq!(calculate_chatbox_width(1.0), 320);
        assert_eq!(calculate_chatbox_width(0.0), 40);
        assert_eq!(calculate_chatbox_height(1.0), 180);
        assert_eq!(calculate_chatbox_height(0.44366196), 90);
        assert_eq!(calculate_chatbox_height(0.0), 20);

        // Hidden chat (chat_visibility = 2) renders zero chat quads
        let hidden = VanillaHudState {
            chat_visibility: 2,
            chat_lines: vec![ChatMessage {
                text: "§cSecret".to_string(),
                age_secs: 0.0,
            }],
            ..VanillaHudState::default()
        };
        let hidden_batches = build_vanilla_hud(1280, 720, 0, &hidden);
        assert_eq!(hidden_batches.solid.quad_count(), 0);
        assert_eq!(hidden_batches.font.quad_count(), 0);

        // chat_colors = false strips § formatting codes (renders white instead of red §c)
        let no_colors = VanillaHudState {
            chat_colors: false,
            chat_width: 0.5, // floor(0.5 * 280 + 40) = 180
            chat_scale: 0.5,
            chat_height_unfocused: 0.0, // floor(20) / 9 = 2 max lines
            chat_lines: vec![
                ChatMessage { text: "§cOne".to_string(), age_secs: 0.0 },
                ChatMessage { text: "§aTwo".to_string(), age_secs: 0.0 },
                ChatMessage { text: "§bThree".to_string(), age_secs: 0.0 },
            ],
            ..VanillaHudState::default()
        };
        let nc_batches = build_vanilla_hud(1280, 720, 0, &no_colors);
        // Unfocused height 0.0 -> 20px / 9 = 2 visible lines (2 solid bg quads)
        assert_eq!(nc_batches.solid.quad_count(), 2);
        // Foreground glyphs must be pure white (1, 1, 1) since §b/§a were stripped
        let fg_start = nc_batches.font.quad_count() - 3; // "Two" foreground pass (3 chars)
        let fg_color = nc_batches.font.vertices[fg_start * 4].color;
        assert!((fg_color[0] - 1.0).abs() < 1e-4 && (fg_color[1] - 1.0).abs() < 1e-4 && (fg_color[2] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn pass7_hotbar_pop_animation_and_non_living_vehicle_hides_food() {
        let mut state = VanillaHudState::default();
        state.hotbar[0] = HotbarSlot {
            item_id: 264,
            count: 4,
            uv: Some([0.0, 0.0, 1.0, 1.0]),
            atlas_kind: 0,
            color: [1.0; 4],
            pop_anim: 5.0, // f = 2.0 -> sx = 0.5 (w = 8), sy = 1.5 (h = 24)
            ..HotbarSlot::default()
        };
        state.riding_vehicle = true; // e.g. Boat or Minecart (mount_health == None)
        let batches = build_vanilla_hud(1280, 720, 0, &state); // scale = 3
        let gui_scale = 3.0;
        let rect = quad_rect(&batches.item_icons, 0);
        assert!((rect[2] - 8.0 * gui_scale).abs() < 1e-3, "pop_anim=5 must squish width to 8*s, got {}", rect[2]);
        assert!((rect[3] - 24.0 * gui_scale).abs() < 1e-3, "pop_anim=5 must stretch height to 24*s, got {}", rect[3]);
        // Food shanks must NOT be drawn when riding a non-living vehicle!
        let food_quads = (0..batches.icons.quad_count())
            .filter(|&q| quad_uvs(&batches.icons, q) == UV_FOOD_CONTAINER)
            .count();
        assert_eq!(food_quads, 0, "Riding Boat/Minecart must hide food bar (`GuiIngame.java:597-638`)");
    }

    #[test]
    fn hud_chat_and_scoreboard_route_full_bmp_unicode_pages() {
        let mut state = VanillaHudState::default();
        state.chat_lines.push(ChatMessage {
            text: "§6★ §fПривет §c❤".to_string(),
            age_secs: 0.0,
        });
        state.scoreboard = ScoreboardData {
            title: "§e§lBED WARS".to_string(),
            lines: vec!["§aRed ✓\t1".to_string()],
        };
        let batches = build_vanilla_hud(1280, 720, 3, &state);
        assert!(
            batches.font_unicode04.quad_count() > 0,
            "Cyrillic text in HUD chat must route to font_unicode04"
        );
        assert!(
            batches
                .font_unicode_pages
                .get(&0x26)
                .is_some_and(|l| l.quad_count() > 0),
            "Star '★' (U+2605) in HUD chat must route to unicode_page_26"
        );
        assert!(
            batches
                .font_unicode_pages
                .get(&0x27)
                .is_some_and(|l| l.quad_count() > 0),
            "Heart '❤' (U+2764) & Check '✓' (U+2713) in HUD must route to unicode_page_27"
        );
    }

    #[test]
    fn f3_debug_3d_rgb_axis_crosshair_projects_and_sorts_vanilla_directions() {
        let res = calc_gui_scale(1920, 1080, 0); // scale = 4, sw = 480, sh = 270
        let gui_scale = res.scale_factor as f32;
        let cx = ((res.scaled_width as i32 / 2) as f32) * gui_scale;
        let cy = ((res.scaled_height as i32 / 2) as f32) * gui_scale;
        let arm = 10.0 * gui_scale;

        let find_axis_quad = |list: &UiDrawList, color: [f32; 4]| -> (usize, [f32; 4]) {
            for q in 0..list.quad_count() {
                let c = list.vertices[q * 4].color;
                if (c[0] - color[0]).abs() < 1e-4
                    && (c[1] - color[1]).abs() < 1e-4
                    && (c[2] - color[2]).abs() < 1e-4
                {
                    let mut min_x = f32::INFINITY;
                    let mut min_y = f32::INFINITY;
                    let mut max_x = f32::NEG_INFINITY;
                    let mut max_y = f32::NEG_INFINITY;
                    for k in 0..4 {
                        let p = list.vertices[q * 4 + k].pos;
                        min_x = min_x.min(p[0]);
                        min_y = min_y.min(p[1]);
                        max_x = max_x.max(p[0]);
                        max_y = max_y.max(p[1]);
                    }
                    return (q, [min_x, min_y, max_x, max_y]);
                }
            }
            panic!("missing axis quad for color {color:?}");
        };

        // 1. Facing South (+Z, yaw=0, pitch=0): +X Red points LEFT, +Y Green points UP, +Z Blue away (drawn first!)
        let mut south = UiDrawList::new();
        push_f3_debug_crosshair(&mut south, res, 0.0, 0.0);
        assert_eq!(south.quad_count(), 6, "3 black outlines + 3 RGB axes = 6 solid quads");
        for q in 0..3 {
            assert_eq!(south.vertices[q * 4].color, BLACK, "first 3 quads must be black outline");
        }
        let (rq, rb) = find_axis_quad(&south, [1.0, 0.0, 0.0, 1.0]);
        let (gq, gb) = find_axis_quad(&south, [0.0, 1.0, 0.0, 1.0]);
        let (bq, _) = find_axis_quad(&south, [0.0, 0.0, 1.0, 1.0]);
        assert!(bq < rq && bq < gq, "+Z pointing away into screen must sort behind +X and +Y");
        assert!((rb[0] - (cx - arm)).abs() < 1e-2, "+X Red must extend LEFT by 10*s when facing South");
        assert!((gb[1] - (cy - arm)).abs() < 1e-2, "+Y Green must extend UP by 10*s when level");

        // 2. Facing North (-Z, yaw=180, pitch=0): +X Red points RIGHT, +Z Blue toward viewer (drawn last on top!)
        let mut north = UiDrawList::new();
        push_f3_debug_crosshair(&mut north, res, 180.0, 0.0);
        let (rq_n, rb_n) = find_axis_quad(&north, [1.0, 0.0, 0.0, 1.0]);
        let (gq_n, _) = find_axis_quad(&north, [0.0, 1.0, 0.0, 1.0]);
        let (bq_n, _) = find_axis_quad(&north, [0.0, 0.0, 1.0, 1.0]);
        assert!(bq_n > rq_n && bq_n > gq_n, "+Z pointing toward viewer must sort on top");
        assert!((rb_n[2] - (cx + arm)).abs() < 1e-2, "+X Red must extend RIGHT by 10*s when facing North");

        // 3. Facing East (+X, yaw=-90, pitch=0): +Z Blue points RIGHT
        let mut east = UiDrawList::new();
        push_f3_debug_crosshair(&mut east, res, -90.0, 0.0);
        let (_, bb_e) = find_axis_quad(&east, [0.0, 0.0, 1.0, 1.0]);
        assert!((bb_e[2] - (cx + arm)).abs() < 1e-2, "+Z Blue must extend RIGHT by 10*s when facing East");

        // 4. Looking straight down while facing South (yaw=0, pitch=+90): +Z Blue points UP
        let mut down = UiDrawList::new();
        push_f3_debug_crosshair(&mut down, res, 0.0, 90.0);
        let (_, bb_d) = find_axis_quad(&down, [0.0, 0.0, 1.0, 1.0]);
        assert!((bb_d[1] - (cy - arm)).abs() < 1e-2, "+Z Blue must extend UP by 10*s when looking straight down facing South");
    }

    #[test]
    fn hypixel_scoreboard_with_emoji_entry_keys_emits_zero_question_marks() {
        let mut state = VanillaHudState::default();
        state.scoreboard = ScoreboardData {
            title: "§e§lARCADE GAMES".to_string(),
            lines: vec![
                "§712/10/26  §8L5\u{1F382}H\t11".to_string(),
                "  \u{1F389}\t10".to_string(),
                "§fCoins: §6335\u{1F4B0}\t3".to_string(),
                "§ewww.hypixel.ne\u{1F47E}t\t1".to_string(),
            ],
        };
        let batches = build_vanilla_hud(1280, 720, 3, &state);
        let qmark_uv = crate::quad::glyph_uv(b'?');
        for q in 0..batches.font.quad_count() {
            let v0 = batches.font.vertices[q * 4].uv;
            let v2 = batches.font.vertices[q * 4 + 2].uv;
            assert_ne!(
                [v0[0], v0[1], v2[0], v2[1]],
                qmark_uv,
                "Hypixel scoreboard non-BMP emoji keys must NEVER render '?' glyphs"
            );
        }
    }
}
