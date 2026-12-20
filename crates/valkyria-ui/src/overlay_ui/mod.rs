//! Valk overlay, HUD editor and mods menu.
//!
//! The public entry points are the HUD pass, the composed overlay and input handling.
//! Screen-space hit regions are recorded while painting, then tested in reverse order.

use crate::modern_font::ModernFontAtlas;
#[cfg(test)]
use crate::overlay_state::CrosshairStyle;
use crate::overlay_state::{
    HudAnchor, KeybindSlot, ModCategory, ModConfig, ModId, OverlayMode, OverlayPage,
    OverlayRuntime, OverlayTelemetry, SliderTarget,
};
use crate::screens::{ScreenDrawBatches, ScreenTexture};
use crate::vanilla_hud::ScaledResolution;

mod actions;
mod canvas;
mod catalog;
mod retained;
pub use retained::build_retained_catalog;
mod color;
mod counter;
mod editor;
mod hud;
mod icons;
mod input;
mod keybinds;
mod library;
mod menu;
mod motion;
mod navigation;
mod native;
pub use native::{NativeAction, NATIVE_SCENES, native_preview_scene};
mod preferences;
mod ram;
pub use ram::RamEditor;
mod profiles;
mod resize;
mod rows;
mod settings;
mod studio;
mod switches;
#[cfg(test)]
mod tests;
mod widgets;

pub use color::{ColorPicker, ColorTarget, PickerControl, hsv_rgb, to_hsv, wheel as color_wheel};
pub use counter::CounterAction;
pub use hud::build_overlay_hud_batches;
pub use input::handle_overlay_input;
pub use library::{HudLibrary, LibraryAction, LibraryFilter};
pub use resize::HudResize;
pub use studio::{Studio, StudioAction};
pub use native::controls::Setting;
pub use switches::{BoolField, PrefField};

use canvas::Canvas;
pub(crate) use canvas::clip_quads_y;
use editor::build_hud_editor_foreground;
use menu::build_mod_menu;
use motion::{Motion, ease};

const INK: [f32; 4] = [0.914, 0.929, 0.969, 1.0];
const INK_2: [f32; 4] = [0.739, 0.75, 0.84, 1.0];
const INK_3: [f32; 4] = [0.58, 0.60, 0.71, 1.0];
const PANEL_SOLID: [f32; 4] = [0.051, 0.067, 0.106, 0.97];
const RAISE: [f32; 4] = [1.0, 1.0, 1.0, 0.04];
const RAISE_2: [f32; 4] = [1.0, 1.0, 1.0, 0.08];
const RAISE_3: [f32; 4] = [1.0, 1.0, 1.0, 0.13];
const LINE: [f32; 4] = [1.0, 1.0, 1.0, 0.08];
const LINE_2: [f32; 4] = [1.0, 1.0, 1.0, 0.15];
const WARN: [f32; 4] = [1.0, 0.710, 0.278, 1.0];
const BAD: [f32; 4] = [1.0, 0.365, 0.424, 1.0];
const BAD_SOFT: [f32; 4] = [1.0, 0.365, 0.424, 0.17];
const GOOD: [f32; 4] = [0.239, 0.863, 0.592, 1.0];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const DARK_INK: [f32; 4] = [0.07, 0.08, 0.11, 1.0];

/// Input frame snapshot passed into [`handle_overlay_input`].
#[derive(Clone, Debug, Default)]
pub struct OverlayInput<'a> {
    pub display_width: u32,
    pub display_height: u32,
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub left_pressed: bool,
    pub left_down: bool,
    pub left_released: bool,
    pub right_pressed: bool,
    pub scroll_delta: i32,
    pub shift_down: bool,
    pub ctrl_down: bool,
    pub escape_pressed: bool,
    pub backspace_pressed: bool,
    pub enter_pressed: bool,
    pub last_pressed_key: Option<&'a str>,
    pub typed_chars: &'a [char],
    pub paste_text: Option<&'a str>,
    pub now_secs: f64,
}

/// Optional side-effect emitted by [`handle_overlay_input`] (e.g. clipboard write for Share Codes).
#[derive(Clone, Debug, Default)]
pub struct OverlayActionOutput {
    pub copy_to_clipboard: Option<String>,
    /// Submitted GB value. An empty string restores automatic memory management.
    pub ram_limit: Option<String>,
}

/// Clickable / draggable UI region recorded during layout for 100% pixel-exact hit-testing.
#[derive(Clone, Debug)]
pub enum HitAction {
    Native(NativeAction),
    Studio(StudioAction),
    Sky(crate::customization::SkyAction),
    CloseMenu,
    EnterEditor,
    ExitEditor,
    EditorOpenMods,
    AddHud,
    Library(LibraryAction),
    EditorToggleSnap,
    EditorResetLayout,
    EditorToolSettings(ModId),
    ResizeHud(ModId, i8, i8),
    OpenColor(ColorTarget),
    Picker(PickerControl),
    EditorToolLock(ModId),
    EditorScale(ModId, i8),
    EditorToolReset(ModId),
    EditorToolDisable(ModId),
    NavPage(OverlayPage),
    BackToMods,
    Counter(CounterAction),
    FocusSearch,
    CatalogList(bool),
    GlassOpacity,
    RamEdit,
    RamApply,
    RamAuto,
    ClearSearch,
    SelectCategory(ModCategory),
    ToggleMod(ModId),
    ToggleFavorite(ModId),
    OpenModSettings(ModId),
    JumpToModInEditor(ModId),
    ResetMod(ModId),
    ToggleField(ModId, BoolField),
    SetSegment(ModId, SegField, u8),
    DragSlider(ModId, SliderTarget, f32, f32), // (mod, target, track_x0, track_x1)
    PickColor(ModId, ColorField, [u8; 3]),
    ToggleChroma(ModId),
    SelectProfile(String),
    NewProfile,
    DuplicateProfile(String),
    DeleteProfile(String),
    CopyShareCode,
    ImportShareCodeHint,
    StartRebind(KeybindSlot),
    ResetKeybind(KeybindSlot),
    ShowUnboundMods,
    SetAccent(usize),
    SetThemeColor(ColorTarget, [u8; 3]),
    SettingRow(Setting),
    ResetSetting(Setting),
    ResetMenuColors,
    SetMenuPalette(Option<crate::menus::TitleTheme>),
    SetSidebar(crate::overlay_state::SidebarLayout),
    EditValue(SliderTarget),
    TrySlot(u8),
    SetInterfaceScale(u16),
    TogglePref(PrefField),
    ScrimClose,
    ModalConsume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegField {
    Mode,
    Font,
    CpsFormat,
    CoordsDecimals,
    ClockFormat,
    CrosshairStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorField {
    Edge,
    Effect,
    TextColor,
    PressColor,
    Background,
    CrosshairColor,
}

#[derive(Clone, Debug)]
pub struct HitRegion {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: HitAction,
}

impl HitRegion {
    #[inline]
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// Stateful UI helper holding the last-frame hit-test regions & scroll clamp.
#[derive(Clone, Debug, Default)]
pub struct OverlayUiState {
    preview: Option<Box<OverlayRuntime>>,
    pub hits: Vec<HitRegion>,
    motion: Motion,
    catalog_cache: Option<Box<retained::CatalogCache>>,
    live_preview: bool,
    pub max_scroll_y: f32,
    pub scroll_area: Option<[f32; 4]>,
    pub last_vanilla_ghosts: Vec<(&'static str, f32, f32, f32, f32)>,
}

const MENU_W: f32 = 1140.;
const MENU_H: f32 = 601.;
const MENU_PAD: f32 = 22.;

/// Follow both window dimensions continuously. Doubling both axes grows the
/// controls by sqrt(2), leaving more of the world visible on larger displays.
fn interface_scale(width: f32, height: f32, percent: u16, menu: bool) -> f32 {
    let fit = (width / (MENU_W + 2. * MENU_PAD)).min(height / (MENU_H + 2. * MENU_PAD));
    let area = (width / 2048.) * (height / 1080.);
    let auto = if menu { (area.sqrt().sqrt() * 1.24).min(fit * 0.86) } else { area.sqrt().sqrt().min(fit * 0.76) };
    (auto * percent as f32 / 100.).min(fit * 0.94)
}

fn scale_label(value: u16) -> String {
    if value == 100 { "Auto".to_owned() } else { format!("{value}%") }
}

fn set_interface_scale(rt: &mut OverlayRuntime, value: u16, now: f64) {
    if !crate::overlay_state::INTERFACE_SCALES.contains(&value) {
        return;
    }
    rt.store.prefs.interface_scale = value;
    rt.dragging_slider = None;
    rt.scroll_y = 0.;
    rt.mark_changed(now);
    rt.push_toast(format!("GUI scale: {}", scale_label(value)), now);
}

/// Keep the gameplay HUD independent of the window and editor scaling.

#[inline]
pub fn overlay_ui_scale(display_w: u32, display_h: u32) -> f32 {
    let screen_height_px = display_h.max(1) as f32;
    let screen_width_px = display_w.max(1) as f32;
    if screen_height_px >= 2000.0 && screen_width_px >= 3200.0 {
        1.65
    } else if screen_height_px >= 1350.0 && screen_width_px >= 2200.0 {
        1.25
    } else {
        1.0
    }
}

/// Computes invisible snap targets for vanilla HUD elements in display pixels.
pub fn compute_vanilla_ghosts(res: ScaledResolution) -> Vec<(&'static str, f32, f32, f32, f32)> {
    let gui_scale = res.scale_factor.max(1) as f32;
    let screen_width_px = res.display_width as f32;
    let screen_height_px = res.display_height as f32;
    let hotbar_width_px = 182.0 * gui_scale;
    let hotbar_height_px = 22.0 * gui_scale;
    let sidebar_width_px = (128.0 * gui_scale).min(screen_width_px * 0.24);
    let sidebar_height_px = (120.0 * gui_scale).min(screen_height_px * 0.34);
    let chat_width_px = (320.0 * gui_scale * 0.55).min(screen_width_px * 0.36);
    let chat_height_px = (110.0 * gui_scale * 0.65).min(screen_height_px * 0.28);
    vec![
        ("BOSS BAR", (screen_width_px - hotbar_width_px) * 0.5, 10.0 * gui_scale, hotbar_width_px, 16.0 * gui_scale),
        (
            "HOTBAR",
            (screen_width_px - hotbar_width_px) * 0.5,
            screen_height_px - hotbar_height_px - 1.0,
            hotbar_width_px,
            hotbar_height_px,
        ),
        (
            "HEALTH + FOOD",
            (screen_width_px - hotbar_width_px) * 0.5,
            screen_height_px - 41.0 * gui_scale,
            hotbar_width_px,
            18.0 * gui_scale,
        ),
        ("CHAT", 4.0 * gui_scale, screen_height_px - 48.0 * gui_scale - chat_height_px, chat_width_px, chat_height_px),
        (
            "SCOREBOARD",
            screen_width_px - sidebar_width_px - 4.0,
            (screen_height_px - sidebar_height_px) * 0.5,
            sidebar_width_px,
            sidebar_height_px,
        ),
        ("TITLE", screen_width_px * 0.5 - 150.0, screen_height_px * 0.5 - 115.0, 300.0, 62.0),
    ]
}

fn infer_anchor(x_px: f32, y_px: f32, w: f32, h: f32, screen_width_px: f32, screen_height_px: f32) -> HudAnchor {
    let cx = x_px + w * 0.5;
    let cy = y_px + h * 0.5;
    let right = cx > screen_width_px * 0.65;
    let bottom = cy > screen_height_px * 0.65;
    let mid_y = cy >= screen_height_px * 0.35 && cy <= screen_height_px * 0.65;
    match (right, bottom, mid_y) {
        (true, true, _) => HudAnchor::BottomRight,
        (true, false, true) => HudAnchor::MiddleRight,
        (true, false, false) => HudAnchor::TopRight,
        (false, true, _) => HudAnchor::BottomLeft,
        _ => HudAnchor::TopLeft,
    }
}

/// Resolves normalized `[0..1]` widget coordinates with anchor-safe clamping to exact screen pixels.
fn resolve_hud_pos(cfg: &ModConfig, widget_w: f32, widget_h: f32, screen_width_px: f32, screen_height_px: f32) -> (f32, f32) {
    if cfg.anchor == HudAnchor::BottomRight && cfg.x == 1. && cfg.y == 1. {
        let inset = (8. * overlay_ui_scale(screen_width_px as u32, screen_height_px as u32)).round();
        return ((screen_width_px - widget_w - inset).max(0.).round(), (screen_height_px - widget_h - inset).max(0.).round());
    }
    let x = (cfg.x * screen_width_px).clamp(0.0, (screen_width_px - widget_w).max(0.0));
    let y = (cfg.y * screen_height_px).clamp(0.0, (screen_height_px - widget_h).max(0.0));
    (x.round(), y.round())
}

/// Builds a complete composite frame for an open overlay (`Menu` or `HudEditor`) in exact
/// painter's z-order matching `prototypes/valkyria_overlay.html`:
/// - `Menu`: live HUD widgets -> dimmed scrim -> glass modal -> toast
/// - `HudEditor`: dimmed scrim -> full-brightness HUD widgets ->
///   magnetic snap guides -> selection box + quick toolbar -> floating top island -> toast
pub fn build_overlay_full_batches(
    runtime: &mut OverlayRuntime,
    ui: &mut OverlayUiState,
    tel: &OverlayTelemetry,
    res: ScaledResolution,
    mouse_x: f32,
    mouse_y: f32,
    modern_font: Option<&ModernFontAtlas>,
) -> ScreenDrawBatches {
    ui.catalog_cache = None;
    ui.live_preview = false;
    let hud_batches = if runtime.mode == OverlayMode::Menu {
        runtime.prune_clicks(tel.elapsed_secs);
        ScreenDrawBatches::new()
    } else {
        build_overlay_hud_batches(runtime, tel, res, modern_font)
    };
    if !runtime.is_open() {
        ui.hits.clear();
        return hud_batches;
    }

    ui.hits.clear();
    ui.scroll_area = None;
    ui.max_scroll_y = 0.0;

    let screen_width_px = res.display_width.max(1) as f32;
    let screen_height_px = res.display_height.max(1) as f32;
    let dp = interface_scale(
        screen_width_px,
        screen_height_px,
        runtime.store.prefs.interface_scale,
        runtime.mode == OverlayMode::Menu,
    );

    ui.motion.advance(runtime, tel);
    let mut result = match runtime.mode {
        OverlayMode::Closed => hud_batches,
        OverlayMode::Menu => {
            // Keep gameplay statistics out of the backdrop while browsing mods.
            let mut out = hud_batches;
            let mut canvas = Canvas::overlay(modern_font, &runtime.store.prefs);
            canvas.light=runtime.store.prefs.light_menu();
            if runtime.store.prefs.native_menu && modern_font.is_some() {
                canvas.modern_menu=true;
                canvas.glass=false;
                canvas.native=true;
                native::draw(&mut canvas,runtime,ui,tel,res,[mouse_x,mouse_y]);
                draw_toast_if_active(&mut canvas,runtime,tel.elapsed_secs,screen_width_px,screen_height_px,dp);
                canvas.finish()
            } else {
            build_mod_menu(&mut canvas, runtime, ui, tel, screen_width_px, screen_height_px, mouse_x, mouse_y, dp);
            let t = ui.motion.open;
            // Fade the backdrop and controls together.
            if runtime.store.prefs.dim_backdrop {
                out.batch_mut(ScreenTexture::Solid).push_rect(
                    0.,
                    0.,
                    screen_width_px,
                    screen_height_px,
                    [0.012, 0.023, 0.041, if canvas.glass { 0.19 * t } else if canvas.modern_menu { 0.28 * t } else { 0.42 * t }],
                );
            }
            if t < 1.0 {
                // Alpha only: scaling the completed glyph quads breaks pixel alignment
                // and moves hit regions under the cursor during the first frames.
                canvas.modulate_since((0, 0), |_| t);
            }
            draw_toast_if_active(&mut canvas, runtime, tel.elapsed_secs, screen_width_px, screen_height_px, dp);
            out.batches.extend(canvas.finish().batches);
            out
            }
        }
        OverlayMode::HudEditor => {
            // Keep vanilla bounds for snapping without drawing them over the game.
            ui.last_vanilla_ghosts = compute_vanilla_ghosts(res);
            let mut out = ScreenDrawBatches::new();
            out.batch_mut(ScreenTexture::Solid).push_rect(
                0.,
                0.,
                screen_width_px,
                screen_height_px,
                [0.02, 0.03, 0.06, 0.44],
            );
            // Layer 2: Full-brightness live HUD widgets above the world scrim
            out.batches.extend(hud_batches.batches);
            // Layer 3: Hover frame, magnetic snap guides, selection box + quick toolbar, top island, toast
            let mut fg_canvas = Canvas::overlay(modern_font, &runtime.store.prefs);
            build_hud_editor_foreground(&mut fg_canvas, runtime, ui, tel, res, mouse_x, mouse_y, dp);
            draw_toast_if_active(&mut fg_canvas, runtime, tel.elapsed_secs, screen_width_px, screen_height_px, dp);
            out.batches.extend(fg_canvas.finish().batches);
            out
        }
    };
    if let Some(picker) = &runtime.color_picker {
        ui.hits.clear();
        ui.scroll_area = None;
        let mut popup = Canvas::overlay(modern_font, &runtime.store.prefs);
        let widget_x = runtime
            .hud_rects
            .iter()
            .find(|r| runtime.mode == OverlayMode::HudEditor && Some(r.0) == runtime.editing_selected)
            .map(|r| r.1 + 0.5 * r.3);
        popup.light = runtime.store.prefs.light_menu();
        popup.glass = false;
        color::draw(&mut popup, ui, picker, widget_x, [screen_width_px, screen_height_px],
            [mouse_x, mouse_y], dp, runtime, tel.elapsed_secs);
        result.batches.extend(popup.finish().batches);
    }
    result
}

fn draw_toast_if_active(
    canvas: &mut Canvas<'_>,
    runtime: &mut OverlayRuntime,
    now_secs: f64,
    screen_width_px: f32,
    screen_height_px: f32,
    dp: f32,
) {
    if let Some((ref msg, until)) = runtime.toast {
        if now_secs >= until {
            runtime.toast = None;
            return;
        }
        let fade = if runtime.store.prefs.reduce_motion { 1. } else {
            ease(((until - now_secs) / 0.28) as f32) * ease(((now_secs + 1.8 - until) / 0.19) as f32)
        };
        let px = 13.0 * dp;
        let modern = canvas.modern_menu || !msg.is_ascii();
        let tw = canvas.measure(px, true, modern, msg);
        let pw = tw + 28.0 * dp;
        let ph = 34.0 * dp;
        let x = (screen_width_px - pw) * 0.5;
        let y = screen_height_px - ph - (14.0 + 14.0 * fade) * dp;
        let bg = if canvas.light { motion::alpha(WHITE, fade) }
            else { motion::alpha(PANEL_SOLID, PANEL_SOLID[3] * fade) };
        let br = [LINE_2[0], LINE_2[1], LINE_2[2], LINE_2[3] * fade];
        let fg = [INK[0], INK[1], INK[2], fade];
        canvas.shadow([x, y, pw, ph], 9. * dp, 14. * dp, 0.40 * fade);
        canvas.panel([x, y, pw, ph], 9. * dp, (2. * dp).max(1.), bg, br);
        canvas.text_centered_in(x, y, pw, ph, px, true, modern, msg, fg, false);
    }
}


/// Launcher and in-game browser use the same 64 by 64 Lucide masks.
pub fn mod_icon_mask(id: ModId)->&'static [u8] {icons::mod_symbol(id).mask()}

pub fn mod_matches_query(id: ModId, query: &str)->bool {menu::matches_query(id,query)}
