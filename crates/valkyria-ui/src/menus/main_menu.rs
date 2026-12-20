//! Main Menu (`GuiMainMenu.java`)

use super::{
    MAIN_MENU_FOOTER_LEFT, MAIN_MENU_FOOTER_RIGHT, MAIN_MENU_HALF_BUTTON_WIDTH, MainMenuSplash, SPLASH_YELLOW,
    UV_TITLE_LEFT, UV_TITLE_RIGHT, WHITE, measure_menu_text, push_centered_button_label, push_menu_text,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_gradient_rect, push_scaled_textured_rect};
use crate::components::buttons::{button_uv, push_vanilla_button_bg};
use crate::i18n_bridge::tr;
use crate::modern_font::ModernFontAtlas;
use crate::overlay_state::MenuStyle;
use std::sync::Arc;
use crate::quad::{UiDrawList, measure_text};
use crate::screens::{
    BUTTON_HEIGHT, BUTTON_TEXT_HOVERED, BUTTON_TEXT_NORMAL, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture,
    mouse_to_gui,
};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};
#[cfg(test)]
use super::MAIN_MENU_SPLASH;

mod modern;
mod launcher;
pub use launcher::{LauncherColors,TitleColors,TitleTheme,launcher_action_at,launcher_buttons,TITLE_WORLD_ATLAS};
mod cinema;
pub use cinema::{cinema_action_at,cinema_menu,cinema_settings_at};

/// Interactive actions on the title screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MainMenuAction {
    Singleplayer,
    Multiplayer,
    Options,
    Quit,
    Language,
    Mods,
}

pub(super) const MAIN_MENU_ACTIONS: [MainMenuAction; 5] = [
    MainMenuAction::Singleplayer,
    MainMenuAction::Multiplayer,
    MainMenuAction::Options,
    MainMenuAction::Quit,
    MainMenuAction::Language,
];

/// Vanilla `GuiButtonLanguage` globe sprite UV in `widgets.png` (`(0, 106, 20, 20)` normal, `(0, 126, 20, 20)` hovered).
pub const UV_LANGUAGE_BUTTON_NORMAL: [f32; 4] = sprite_uv(0, 106, 20, 20);
pub const UV_LANGUAGE_BUTTON_HOVERED: [f32; 4] = sprite_uv(0, 126, 20, 20);

/// The main stack runs from Singleplayer through Quit. The globe sits beside it.
#[inline]
pub const fn main_menu_button_rect(
    res: ScaledResolution,
    action: MainMenuAction,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let base_y = (res.scaled_height as i32) / 2 - 52;
    match action {
        MainMenuAction::Mods => main_menu_realms_button_rect(res),
        MainMenuAction::Singleplayer => (gui_center_x - 100, base_y, BUTTON_WIDTH, BUTTON_HEIGHT),
        MainMenuAction::Multiplayer => (gui_center_x - 100, base_y + 24, BUTTON_WIDTH, BUTTON_HEIGHT),
        MainMenuAction::Options => (
            gui_center_x - 100,
            base_y + 72 + 12,
            MAIN_MENU_HALF_BUTTON_WIDTH,
            BUTTON_HEIGHT,
        ),
        MainMenuAction::Quit => (
            gui_center_x + 2,
            base_y + 72 + 12,
            MAIN_MENU_HALF_BUTTON_WIDTH,
            BUTTON_HEIGHT,
        ),
        MainMenuAction::Language => (gui_center_x - 124, base_y + 72 + 12, 20, 20),
    }
}

/// Hit-tests the Main Menu buttons at physical display pixel `(mouse_x_px, mouse_y_px)`.
pub fn main_menu_button_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<MainMenuAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for action in MAIN_MENU_ACTIONS {
        let (bx, by, bw, bh) = main_menu_button_rect(res, action);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(action);
        }
    }
    None
}

/// Use the same geometry for clicks and animation, including the modern Mods shortcut.
pub fn title_action_at(style: MenuStyle, res: ScaledResolution, x: f32, y: f32) -> Option<MainMenuAction> {
    if style == MenuStyle::Minecraft {
        return main_menu_button_at(res, x, y);
    }
    let (mx, my) = mouse_to_gui(res, x, y)?;
    modern::buttons(res).into_iter().find_map(|(action, (x, y, w, h))| {
        point_in_rect(mx, my, x, y, w, h).then_some(action)
    })
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiMainMenu` draw batches using the default [`MAIN_MENU_SPLASH`].
///
/// Backwards-compatible wrapper around [`build_main_menu_with_splash`].
#[cfg(test)]
pub(crate) fn build_main_menu(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
    time_secs: f64,
) -> ScreenDrawBatches {
    build_main_menu_with_splash(res, MAIN_MENU_SPLASH, time_secs, mouse_x_px, mouse_y_px)
}

/// Returns the exact vanilla 1.8.9 holiday splash override for `(month, day)` (`1..=12`, `1..=31`),
/// matching `GuiMainMenu.java:141-149`.
#[inline]
pub const fn holiday_splash_override(month: u32, day: u32) -> Option<&'static str> {
    match (month, day) {
        (12, 24) => Some("Merry X-mas!"),
        (1, 1) => Some("Happy new year!"),
        (10, 31) => Some("OOoooOOOoooo! Spooky!"),
        _ => None,
    }
}

/// Returns `true` when the uniform `[0.0, 1.0)` roll triggers vanilla 1.8.9's 1-in-10,000
/// `"MINCERAFT"` title logo easter egg (`GuiMainMenu.java:418`: `updateCounter < 1.0E-4`).
#[inline]
pub fn is_minceraft_easter_egg(roll: f64) -> bool {
    roll.is_finite() && roll >= 0.0 && roll < 1.0e-4
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for the vanilla 1.8.9
/// `"Minecraft Realms"` Main Menu button (`GuiMainMenu.java:188`: `(sw / 2 - 100, base_y + 48, 200, 20)`).
#[inline]
pub const fn main_menu_realms_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let base_y = (res.scaled_height as i32) / 2 - 52;
    (gui_center_x - 100, base_y + 48, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns `true` if physical display pixel `(mouse_x_px, mouse_y_px)` hovers the
/// `"Minecraft Realms"` Main Menu button (`GuiMainMenu.java:188`).
pub fn is_main_menu_realms_hovered(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> bool {
    let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
        return false;
    };
    let (bx, by, bw, bh) = main_menu_realms_button_rect(res);
    point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiMainMenu` draw batches with custom pulsing yellow `splash_text`.
///
/// Renders:
/// - Exact vanilla 1.8.9 panorama gradient veils over the live rotating 3D skybox
/// - Exact two-piece vanilla `title/minecraft.png` logo (`(sw/2 - 137, 30)`)
/// - Pulsing, `-20°`-tilted `#FFFF00` splash text (`1.8 - |sin((ms % 1000) / 1000 * 2π) * 0.1|`)
///   anchored to the right of the title logo at `(sw/2 + 90, 70)` (`GuiMainMenu.java:429-436`)
/// - Exact vanilla `widgets.png` buttons (`Singleplayer`, `Multiplayer`, `Minecraft Realms`,
///   `Options...`, `Quit Game`, and `Language` globe)
/// - Bottom-left (`"Minecraft 1.8.9"`) & bottom-right (`"Copyright Mojang AB. Do not distribute!"`) footers
#[cfg(test)]
pub(crate) fn build_main_menu_with_splash(
    res: ScaledResolution,
    splash_text: &str,
    time_secs: f64,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_main_menu_with_options(res, splash_text, time_secs, mouse_x_px, mouse_y_px, false)
}

/// Per-window hover phases. Hit-testing stays on the original button rectangles.
#[derive(Default)]
pub struct MainMenuMotion {
    pub launcher_theme: Option<TitleTheme>,
    pub renderer: Option<&'static str>,
    pub menu_style: MenuStyle,
    pub minecraft_text: bool,
    pub font: Option<Arc<ModernFontAtlas>>,
    /// Left edge reserved by the modal appearance panel, in physical pixels.
    pub reserved_left: f32,
    pub button_style: Option<crate::options_view::ButtonStyle>,
    pub(super) phase: [f32; 6],
}

impl MainMenuMotion {
    /// Reuse the button rectangles used for clicks. When the panel is open
    /// its scaled preview moves independently, so leave the live scene sharp.
    pub fn glass_regions(&self, res: ScaledResolution) -> Vec<[u32; 5]> {
        if self.reserved_left > 0. || self.menu_style != MenuStyle::Modern
            || !self.button_style.is_some_and(|s| s.glass) {
            return Vec::new();
        }
        let s = res.scale_factor.max(1);
        if self.launcher_theme.is_some() {
            return launcher_buttons(res, 0.).into_iter().map(|(_, rect)| {
                let [x, y, w, h] = rect.map(|v| v.round().max(0.) as u32);
                [x, y, w, h, s.clamp(2, 6)]
            }).collect();
        }
        modern::buttons(res).into_iter().map(|(_, (x, y, w, h))| {
            [x.max(0) as u32*s, y.max(0) as u32*s, w as u32*s, h as u32*s, s.clamp(2, 6)]
        }).collect()
    }
    pub fn label_font(&self) -> Option<&ModernFontAtlas> {
        if self.menu_style == MenuStyle::Modern && !self.minecraft_text { self.font.as_deref() } else { None }
    }

    pub fn update(&mut self, res: ScaledResolution, cursor: [f32; 2], dt: f32) {
        let [x, y] = cursor;
        let hovered = if self.launcher_theme.is_some() {launcher_action_at(res,x,y)} else {title_action_at(self.menu_style,res,x,y)};
        let realms = match self.menu_style {
            MenuStyle::Modern => hovered == Some(MainMenuAction::Mods),
            MenuStyle::Minecraft => is_main_menu_realms_hovered(res, x, y),
        };
        for (i, phase) in self.phase.iter_mut().enumerate() {
            let active = MAIN_MENU_ACTIONS.get(i).map_or(realms, |&a| hovered == Some(a));
            let rate = if active { 1.0 / 0.145 } else { -1.0 / 0.185 };
            *phase = (*phase + dt.max(0.) * rate).clamp(0., 1.);
        }
    }

    pub(super) fn amount(&self, index: usize) -> f32 {
        let p = self.phase[index];
        p * p * (3. - 2. * p)
    }

    fn label_color(&self, index: usize) -> [f32; 4] {
        if self.button_style.is_some_and(|style| style.dark_text()) {
            return [0.055, 0.06, 0.09, 1.];
        }
        let t = self.amount(index);
        std::array::from_fn(|i| BUTTON_TEXT_NORMAL[i] * (1. - t) + BUTTON_TEXT_HOVERED[i] * t)
    }
}

fn title_widget(
    list: &mut UiDrawList,
    rect: (i32, i32, i32, i32),
    globe: bool,
    t: f32,
    scale: f32,
) {
    let (x, y, w, h) = rect;
    for (hot, opacity) in [(false, if t < 1. { 1. } else { 0. }), (true, t)] {
        if opacity <= 0. {
            continue;
        }
        let first = list.vertices.len();
        if globe {
            let uv = if hot { UV_LANGUAGE_BUTTON_HOVERED } else { UV_LANGUAGE_BUTTON_NORMAL };
            push_scaled_textured_rect(list, x, y, w, h, uv, WHITE, scale);
        } else {
            let uv = button_uv(true, hot);
            push_vanilla_button_bg(list, x, y, w, h, uv, scale);
        }
        for vertex in &mut list.vertices[first..] {
            vertex.color[3] *= opacity;
        }
    }
}

// Pixel chevrons ease in from both ends without moving the label or click area.
fn title_markers(
    out: &mut ScreenDrawBatches,
    (x, y, w, h): (i32, i32, i32, i32),
    label: &str,
    t: f32,
    gui_scale: f32,
) {
    if t <= 0.0 || measure_menu_text(1., label) + 32. > w as f32 {
        return;
    }
    let list = out.batch_mut(ScreenTexture::Solid);
    let color = [1., 1., 0.80, 0.9 * t];
    for row in -3i32..=3 {
        let inset = ((11 - row.abs()) as f32 - 4. * (1. - t)) * gui_scale;
        for px in [x as f32 * gui_scale + inset, (x + w - 1) as f32 * gui_scale - inset] {
            list.push_rect(px.round(), (y + h / 2 + row) as f32 * gui_scale, gui_scale, gui_scale, color);
        }
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiMainMenu` draw batches with explicit `"MINCERAFT"` easter-egg
/// logo toggle (`GuiMainMenu.java:418-427`).
pub fn build_main_menu_with_options(
    res: ScaledResolution,
    splash_text: &str,
    time_secs: f64,
    mouse_x_px: f32,
    mouse_y_px: f32,
    minceraft: bool,
) -> ScreenDrawBatches {
    let mut motion = MainMenuMotion { menu_style: MenuStyle::Minecraft, ..Default::default() };
    motion.update(res, [mouse_x_px, mouse_y_px], 1.);
    draw_title(res, splash_text, time_secs, minceraft, &motion, false)
}

pub fn build_animated_main_menu(
    res: ScaledResolution,
    splash_text: &str,
    time_secs: f64,
    minceraft: bool,
    motion: &MainMenuMotion,
) -> ScreenDrawBatches {
    if let Some(theme)=motion.launcher_theme { return launcher::draw(res,motion,theme); }
    draw_title(res, splash_text, time_secs, minceraft, motion, true)
}

fn draw_title(
    res: ScaledResolution,
    splash_text: &str,
    time_secs: f64,
    minceraft: bool,
    motion: &MainMenuMotion,
    markers: bool,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // 1. Exact vanilla 1.8.9 `GuiMainMenu.drawScreen` panorama tint veils (`GuiMainMenu.java:395-396`):
    //    Top bright soft haze (`0x80FFFFFF` -> `0x00FFFFFF`) + bottom subtle vignette (`0x00000000` -> `0x80000000`)
    //    drawn over the live rotating 3D `panorama_0..5` skybox cube rendered in Pass 0.
    let solid = out.batch_mut(ScreenTexture::Solid);
    push_scaled_gradient_rect(
        solid,
        0,
        0,
        gui_width,
        gui_height,
        [1.0, 1.0, 1.0, 128.0 / 255.0],
        [1.0, 1.0, 1.0, 0.0],
        gui_scale,
    );
    push_scaled_gradient_rect(
        solid,
        0,
        0,
        gui_width,
        gui_height,
        [0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 128.0 / 255.0],
        gui_scale,
    );

    let modern = markers && motion.menu_style == MenuStyle::Modern;
    if modern {
        modern::draw(&mut out, res, motion);
    } else {
        draw_classic(&mut out, res, splash_text, time_secs, minceraft, motion, markers);
    }

    // While Settings owns input, keep the title and controls visible as a scaled preview.
    // Once dismissed, drawing and hit-testing both use the original coordinates.
    if motion.reserved_left > 0. {
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        for (_, list) in out.batches.iter().skip(1) {
            for v in &list.vertices {
                left = left.min(v.pos[0]);
                right = right.max(v.pos[0]);
            }
        }
        if left < motion.reserved_left {
            let room = res.display_width as f32 - motion.reserved_left - 6. * gui_scale;
            let fit = (room / (right - left).max(1.)).clamp(0., 1.);
            let mid = res.display_height as f32 * 0.5;
            for (_, list) in out.batches.iter_mut().skip(1) {
                for v in &mut list.vertices {
                    v.pos[0] = motion.reserved_left + (v.pos[0] - left) * fit;
                    v.pos[1] = mid + (v.pos[1] - mid) * fit;
                }
            }
        }
    }

    // Footer version strings (`GuiMainMenu.java:442-444`)
    let footer_y = ((gui_height - if markers { 16 } else { 10 }).max(0) as f32) * gui_scale;
    if markers && !modern {
        push_scaled_textured_rect(
            out.batch_mut(ScreenTexture::ValkLogo), 6, gui_height - 21, 18, 18,
            [0., 0., 1., 1.], WHITE, gui_scale,
        );
        push_menu_text(&mut out, 28. * gui_scale, footer_y, gui_scale, "VALK", WHITE, true);
        let version_x = 34. + measure_menu_text(1., "VALK");
        push_menu_text(&mut out, version_x * gui_scale, footer_y, gui_scale, "1.8.9", [0.79, 0.76, 0.96, 1.], true);
    } else if !modern {
        push_menu_text(&mut out, 2.0 * gui_scale, footer_y, gui_scale, MAIN_MENU_FOOTER_LEFT, WHITE, true);
    }
    let right_w = measure_menu_text(1.0, MAIN_MENU_FOOTER_RIGHT);
    push_menu_text(
        &mut out,
        ((gui_width as f32) - right_w - 2.0) * gui_scale,
        footer_y,
        gui_scale,
        MAIN_MENU_FOOTER_RIGHT,
        WHITE,
        true,
    );

    out.prune_empty();
    out
}

fn draw_classic(
    out: &mut ScreenDrawBatches, res: ScaledResolution, splash_text: &str,
    time_secs: f64, minceraft: bool, motion: &MainMenuMotion, markers: bool,
) {
    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;
    // 2. Real vanilla `title/minecraft.png` logo (`GuiMainMenu.java:411-427`),
    //    including the 1-in-10,000 5-slice `"MINCERAFT"` swap when `minceraft == true`.
    let title_x = gui_width / 2 - 137;
    let title_y = 30;
    let title_tex = out.batch_mut(ScreenTexture::TitleMinecraft);
    if minceraft {
        push_scaled_textured_rect(title_tex, title_x, title_y, 99, 44, sprite_uv(0, 0, 99, 44), WHITE, gui_scale);
        push_scaled_textured_rect(
            title_tex,
            title_x + 99,
            title_y,
            27,
            44,
            sprite_uv(129, 0, 27, 44),
            WHITE,
            gui_scale,
        );
        push_scaled_textured_rect(
            title_tex,
            title_x + 99 + 26,
            title_y,
            3,
            44,
            sprite_uv(126, 0, 3, 44),
            WHITE,
            gui_scale,
        );
        push_scaled_textured_rect(
            title_tex,
            title_x + 99 + 26 + 3,
            title_y,
            26,
            44,
            sprite_uv(99, 0, 26, 44),
            WHITE,
            gui_scale,
        );
        push_scaled_textured_rect(title_tex, title_x + 155, title_y, 155, 44, UV_TITLE_RIGHT, WHITE, gui_scale);
    } else {
        push_scaled_textured_rect(title_tex, title_x, title_y, 155, 44, UV_TITLE_LEFT, WHITE, gui_scale);
        push_scaled_textured_rect(
            title_tex,
            title_x + 155,
            title_y,
            155,
            44,
            UV_TITLE_RIGHT,
            WHITE,
            gui_scale,
        );
    }

    // Reduce the logo and splash together on short screens, leaving room for Settings.
    let first_y = main_menu_button_rect(res, MainMenuAction::Singleplayer).1 as f32;
    let beside_settings = ((gui_width as f32 * 0.5 - 87.0) / 137.0).min((first_y - 9.0) / 68.0);
    let below_settings = (first_y - 31.0) / 68.0;
    let logo_scale = beside_settings.max(below_settings).clamp(0.0, 1.0);
    let logo_y = (first_y - 68.0 * logo_scale - 3.0).min(30.0);
    let cx = (gui_width / 2) as f32 * gui_scale;
    for vertex in &mut title_tex.vertices {
        vertex.pos[0] = cx + (vertex.pos[0] - cx) * logo_scale;
        vertex.pos[1] = logo_y * gui_scale + (vertex.pos[1] - title_y as f32 * gui_scale) * logo_scale;
    }

    // 3. Vanilla `widgets.png` buttons (`200×20` Singleplayer/Multiplayer, `98×20` Options/Quit,
    //    `20×20` Language globe, and `200×20` Minecraft Realms at `base_y + 48`).
    let custom = motion.button_style.is_some();
    let mut widgets = UiDrawList::new();
    let realms = main_menu_realms_button_rect(res);
    let buttons = MAIN_MENU_ACTIONS.into_iter().map(|action| {
        (main_menu_button_rect(res, action), action == MainMenuAction::Language)
    }).chain([(realms, false)]);
    for (i, (rect, globe)) in buttons.enumerate() {
        if let Some(style) = motion.button_style.filter(|_| !globe) {
            let (x, y, w, h) = rect;
            let bounds = [x, y, w, h].map(|v| v as f32 * gui_scale);
            crate::options_view::custom_button(&mut widgets, bounds, gui_scale, style, motion.amount(i), false, None);
        } else {
            title_widget(&mut widgets, rect, globe, motion.amount(i), gui_scale);
        }
    }

    out.push(ScreenTexture::GuiWidgets, widgets);

    // 4. Pulsing tilted yellow splash, button labels, and footer strings
    // Exact vanilla `GuiMainMenu.java:429-436`:
    // translate(width / 2 + 90, 70), rotate(-20 deg),
    // scale = (1.8 - |sin((ms % 1000) / 1000 * 2π) * 0.1|) * 100 / (stringWidth + 32),
    // drawCenteredString(0, -8)
    if !splash_text.is_empty() {
        let font = out.batch_mut(ScreenTexture::FontAscii);
        let pulse = MainMenuSplash::pulse_scale(time_secs);
        let raw_splash_w = measure_text(1.0, splash_text);
        let splash_scale = (pulse * 100.0 / (raw_splash_w + 32.0)) * gui_scale * logo_scale;
        let pivot_x = cx + 90.0 * gui_scale * logo_scale;
        let pivot_y = (logo_y + 40.0 * logo_scale) * gui_scale;
        let splash_w = measure_text(splash_scale, splash_text);
        let splash_start_vert = font.vertices.len();
        font.push_text(
            pivot_x - splash_w * 0.5,
            pivot_y - 8.0 * splash_scale,
            splash_scale,
            splash_text,
            SPLASH_YELLOW,
            true,
        );
        let (sin_a, cos_a) = (-20.0_f32).to_radians().sin_cos();
        for v in &mut font.vertices[splash_start_vert..] {
            let dx = v.pos[0] - pivot_x;
            let dy = v.pos[1] - pivot_y;
            v.pos[0] = pivot_x + dx * cos_a - dy * sin_a;
            v.pos[1] = pivot_y + dx * sin_a + dy * cos_a;
        }
    }

    // Texture and label use the same hover phase, including translated labels.
    for (i, key, fallback) in [
        (0, "menu.singleplayer", "Singleplayer"),
        (1, "menu.multiplayer", "Multiplayer"),
        (2, "menu.options", "Options..."),
        (3, "menu.quit", "Quit Game"),
        (5, "menu.online", "Minecraft Realms"),
    ] {
        let rect = MAIN_MENU_ACTIONS.get(i).map_or(realms, |&a| main_menu_button_rect(res, a));
        let (bx, by, bw, bh) = rect;
        let label = tr(key, fallback);
        push_centered_button_label(out, bx, by, bw, bh, &label, motion.label_color(i), gui_scale);
        if markers && !custom {
            title_markers(out, rect, &label, motion.amount(i), gui_scale);
        }
    }
}
