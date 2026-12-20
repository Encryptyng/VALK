//! Local title-screen preferences and the Settings popover.
use super::{NightMenu, Scene, model, studio::Exhibit, valley};
use glam::{Vec3, vec3};
use valkyria_assets::RgbaTexture;
use valkyria_render::{FrameExtras, FrameInput};
use valkyria_ui::menus::{TitleColors, TitleTheme};
use valkyria_ui::modern_font::{ModernFontAtlas, PINNED_MODERN_FONT_ATLAS_KEY};
use valkyria_ui::overlay_state::MenuStyle;
use valkyria_ui::{
    ScaledResolution, ScreenDrawBatches, ScreenTexture, UiDrawList, quad::measure_text,
};
use valkyria_ui::{
    options_view::ButtonStyle,
    overlay_ui::{color_wheel, hsv_rgb},
};
use valkyria_world::ClientWorld;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::{
    fs,
    path::Path,
    sync::{Arc, mpsc},
};

const PREFS: &str = "menu_appearance.json";
const PHOTO: &str = "menu_background.png";
type Photo = Arc<RgbaTexture>;
type PhotoResult = Result<Option<Photo>, &'static str>;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub(super) hide_player: bool,
    #[serde(alias = "launcher_buttons")]
    pub(super) left_layout: bool,
    pub(super) theme: Option<TitleTheme>,
    pub(super) night: bool,
    pub(super) custom_buttons: bool,
    pub(super) use_pack: bool,
    paint: ButtonPaint,
    glass_tint: Option<ButtonPaint>,
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) open: bool,
    pub(super) design: bool,
    pub(super) launcher_theme: TitleTheme,
    uploaded: bool,
    pub(super) settings: Preferences,
    pub(super) photo: Option<Photo>,
    drag: Option<Drag>,
    anim: PanelMotion,
    editing_tint: bool,
    pending: Option<mpsc::Receiver<PhotoResult>>,
    status: &'static str,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct ButtonPaint {
    hsv: [f32; 3],
    opacity: f32,
}

impl Default for ButtonPaint {
    fn default() -> Self {
        Self {
            hsv: [0.61, 0.47, 0.11],
            opacity: 0.80,
        }
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Wheel,
    Brightness,
    Opacity,
}

const WHEEL: [f32; 3] = [56., 239., 32.];
const TRACK_X: f32 = 103.;
const TRACK_W: f32 = 123.;
const LIGHT_Y: f32 = 217.;
const ALPHA_Y: f32 = 244.;
const RESET: [f32; 4] = [144., 256., 82., 18.];
const PANEL_W: f32 = 236.;
const PANEL_H: f32 = 264.;
const ATLAS: u64 = valkyria_ui::menus::TITLE_WORLD_ATLAS;

fn panel_scale(res: ScaledResolution) -> f32 {
    // At 1280x720, GUI scale 2, the panel uses 363x407 physical pixels.
    // Keep controls usable on smaller displays and avoid crowding the preview.
    let width =
        (res.scaled_width as f32 / 582.).min((res.scaled_height as f32 / 610.).clamp(0.77, 1.12));
    let height = (res.scaled_height as f32 - 40.) / PANEL_H;
    width.min(height).max(0.1)
}
fn local_point([x, y]: [f32; 2], scale: f32) -> [f32; 2] {
    [7. + (x - 7.) / scale, 29. + (y - 29.) / scale]
}

const NORMAL: [f32; 4] = [0.93, 0.94, 1., 1.];
const INK: [f32; 4] = [0.04, 0.05, 0.09, 1.];

struct Labels<'a> {
    list: UiDrawList,
    font: Option<&'a ModernFontAtlas>,
    scale: f32,
    offset: [f32; 2],
}

impl Labels<'_> {
    fn width(&self, label: &str) -> f32 {
        self.font.map_or_else(
            || measure_text(1., label),
            |font| font.measure_text(10.5, true, label),
        )
    }

    fn at(&mut self, label: &str, x: f32, mid: f32, color: [f32; 4]) {
        if let Some(font) = self.font {
            font.push_label(&mut self.list,
                self.offset[0] + x * self.scale, self.offset[1] + mid * self.scale,
                10.5 * self.scale, true, label, color);
        } else {
            self.list
                .push_text(x.round(), (mid - 4.).round(), 1., label, color, false);
        }
    }

    fn center(&mut self, label: &str, [x, y, w, h]: [f32; 4], color: [f32; 4]) {
        self.at(label, x + (w - self.width(label)) * 0.5, y + h * 0.5, color);
    }
}

fn surface(
    bg: &mut UiDrawList,
    [x, y, w, h]: [f32; 4],
    radius: f32,
    fill: [f32; 4],
    edge: [f32; 4],
    scale: f32,
) {
    bg.push_rounded_rect(x, y, w, h, radius, fill);
    if radius > 0. {
        // SDF corners use a physical-pixel stroke. Compute the straight edges at the same scale.
        let first = bg.vertices.len();
        bg.push_rounded_border(
            x * scale,
            y * scale,
            w * scale,
            h * scale,
            radius * scale,
            false,
            edge,
        );
        for v in &mut bg.vertices[first..] {
            v.pos = v.pos.map(|p| p / scale);
        }
    } else {
        bg.push_border(x, y, w, h, 0.65, edge);
    }
}

impl Panel {
    fn tint(&self) -> ButtonPaint {
        self.settings.glass_tint.unwrap_or_else(|| {
            let [r, g, b, opacity] = self.theme().glass_style().fill;
            ButtonPaint {
                hsv: valkyria_ui::overlay_ui::to_hsv([r, g, b].map(|v| (v * 255.).round() as u8)),
                opacity,
            }
        })
    }

    fn edit_paint(&mut self, drag: Drag, point: [f32; 2]) {
        if self.editing_tint {
            let mut tint = self.tint();
            tint.update(drag, point);
            self.settings.glass_tint = Some(tint);
        } else {
            self.settings.paint.update(drag, point);
        }
    }

    fn height(&self) -> f32 {
        if self.design && !self.settings.custom_buttons && !self.editing_tint {
            199.
        } else {
            PANEL_H
        }
    }

    #[cfg(test)]
    pub(super) fn set_tint_preview(&mut self, enabled: bool) {
        self.editing_tint = enabled;
        self.settings.glass_tint = enabled.then_some(ButtonPaint { hsv: [0.49, 0.84, 0.32], opacity: 0.68 });
    }

    #[cfg(test)]
    pub(super) fn use_black_example(&mut self) {
        self.settings.paint = ButtonPaint {
            hsv: [0., 0., 0.],
            opacity: 0.89,
        };
    }

    pub(super) fn theme(&self) -> TitleTheme {
        self.settings.theme.unwrap_or(self.launcher_theme)
    }

    pub(super) fn upload_thumbnails(&mut self, frame: &mut FrameExtras) {
        if self.design || self.uploaded {
            return;
        }
        let mut atlas = image::load_from_memory(include_bytes!("../../assets/title-worlds.png"))
            .expect("bundled world previews")
            .into_rgba8();
        let (w, h) = atlas.dimensions();
        for (x, y, px) in atlas.enumerate_pixels_mut() {
            let dx = ((x % 192) as f32 - 95.5).abs() - 82.;
            let dy = ((y % 108) as f32 - 53.5).abs() - 40.;
            px[3] = ((13.5 - dx.max(0.).hypot(dy.max(0.))).clamp(0., 1.) * 255.) as u8;
        }
        frame
            .keyed_ui_icon_uploads
            .push((ATLAS, w, h, atlas.into_raw()));
        self.uploaded = true;
    }
    fn save(&mut self) {
        let saved = serde_json::to_vec_pretty(&self.settings)
            .map_err(std::io::Error::other)
            .and_then(|bytes| {
                fs::create_dir_all(&crate::paths().valk)?;
                fs::write(crate::paths().valk.join(PREFS), bytes)
            });
        if saved.is_err() {
            self.status = "Cannot save settings";
        }
    }
}

impl ButtonPaint {
    fn fill(self) -> [f32; 4] {
        let mut fill = hsv_rgb(self.hsv);
        fill[3] = self.opacity;
        fill
    }

    fn hit([x, y]: [f32; 2]) -> Option<Drag> {
        let [cx, cy, r] = WHEEL;
        if (x - cx).hypot(y - cy) <= r + 2. {
            Some(Drag::Wheel)
        } else if inside([TRACK_X - 3., LIGHT_Y - 7., TRACK_W + 6., 14.], [x, y]) {
            Some(Drag::Brightness)
        } else if inside([TRACK_X - 3., ALPHA_Y - 7., TRACK_W + 6., 14.], [x, y]) {
            Some(Drag::Opacity)
        } else {
            None
        }
    }

    fn update(&mut self, drag: Drag, [x, y]: [f32; 2]) {
        let v = ((x - TRACK_X) / TRACK_W).clamp(0., 1.);
        match drag {
            Drag::Brightness => self.hsv[2] = v,
            Drag::Opacity => self.opacity = v,
            Drag::Wheel => {
                let [cx, cy, r] = WHEEL;
                self.hsv[0] = ((y - cy).atan2(x - cx) / TAU).rem_euclid(1.);
                self.hsv[1] = ((x - cx).hypot(y - cy) / r).min(1.);
                if self.hsv[2] == 0. {
                    self.hsv[2] = 1.;
                }
            }
        }
    }

    fn draw(
        self,
        bg: &mut UiDrawList,
        text: &mut Labels<'_>,
        point: [f32; 2],
        modern: bool,
        scale: f32,
        c: TitleColors,
    ) {
        let [cx, cy, r] = WHEEL;
        let [h, s, v] = self.hsv;
        color_wheel(bg, cx, cy, r);
        let (sin, cos) = (TAU * h).sin_cos();
        let x = cx + cos * r * s;
        let y = cy + sin * r * s;
        if modern {
            bg.push_circle_ring(x, y, 3.2, true, INK);
            bg.push_circle_ring(x, y, 2.5, false, NORMAL);
        } else {
            bg.push_border(x - 3., y - 3., 6., 6., 1., INK);
            bg.push_border(x - 2., y - 2., 4., 4., 1., NORMAL);
        }
        for (label, y, value, from, to) in [
            ("Light", LIGHT_Y, v, [0., 0., 0., 1.], hsv_rgb([h, s, 1.])),
            (
                "Opacity",
                ALPHA_Y,
                self.opacity,
                [0.25, 0.27, 0.34, 1.],
                hsv_rgb(self.hsv),
            ),
        ] {
            text.at(label, TRACK_X, y - 9., c.text);
            let pct = format!("{:.0}%", value * 100.);
            text.at(&pct, TRACK_X + TRACK_W - text.width(&pct), y - 9., c.muted);
            let i = bg.vertices.len();
            bg.push_rounded_rect(
                TRACK_X,
                y - 2.,
                TRACK_W,
                4.,
                if modern { 2. } else { 0. },
                from,
            );
            for vertex in &mut bg.vertices[i..] {
                let t = (vertex.pos[0] - TRACK_X) / TRACK_W;
                vertex.color = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t);
            }
            let thumb = TRACK_X + value * TRACK_W;
            if modern {
                bg.push_circle(thumb, y, 3.9, INK);
                bg.push_circle(thumb, y, 3., NORMAL);
            } else {
                bg.push_rect(thumb - 2., y - 4., 4., 8., INK);
                bg.push_rect(thumb - 1., y - 3., 2., 6., NORMAL);
            }
        }
        let radius = if modern { 4. } else { 0. };
        surface(
            bg,
            [TRACK_X, 256., 35., 18.],
            radius,
            self.fill(),
            [1., 1., 1., 0.26],
            scale,
        );
        surface(
            bg,
            RESET,
            radius,
            if inside(RESET, point) {
                c.selected
            } else {
                c.base
            },
            c.border,
            scale,
        );
        text.center("Reset", RESET, c.text);
    }
}

pub(super) fn load_png(path: &Path, import: bool) -> PhotoResult {
    let mut reader = image::ImageReader::open(path).map_err(|_| "Cannot open PNG")?;
    reader.set_format(image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|_| "Invalid or oversized PNG")?;
    let mut img = if decoded.width().max(decoded.height()) > 4096 {
        decoded.thumbnail(4096, 4096).into_rgba8()
    } else {
        decoded.into_rgba8()
    };
    if img.pixels().all(|p| p[3] == 0) {
        return Err("PNG is transparent");
    }
    // Flatten onto charcoal so transparent pixels never reveal the world clear color.
    for p in img.pixels_mut() {
        if p[3] < 255 {
            let a = u32::from(p[3]);
            for i in 0..3 {
                p[i] = ((u32::from(p[i]) * a + 14 * (255 - a)) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    if import {
        fs::create_dir_all(&crate::paths().valk).map_err(|_| "Cannot save PNG")?;
        let temp = crate::paths()
            .valk
            .join(format!("{PHOTO}.{}.tmp", std::process::id()));
        img.save_with_format(&temp, image::ImageFormat::Png)
            .map_err(|_| "Cannot save PNG")?;
        fs::rename(&temp, crate::paths().valk.join(PHOTO)).map_err(|_| "Cannot replace PNG")?;
    }
    Ok(Some(Arc::new(RgbaTexture {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })))
}

// Use the existing far-sky texture pass with a camera-facing, aspect-fill quad.
// UVs stay fixed as the title camera moves. The player still draws in front.
pub(super) fn background(
    frame_extras: &mut FrameExtras,
    photo: &Photo,
    view: &model::View,
    res: ScaledResolution,
) {
    let (yaw, pitch) = valkyria_render::mc_yaw_pitch_to_camera(view.yaw, view.pitch);
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let forward = vec3(cy * cp, sp, sy * cp);
    let right = forward.cross(Vec3::Y).normalize();
    let down = forward.cross(right);
    let aspect = res.display_width as f32 / res.display_height.max(1) as f32;
    let ratio = photo.width as f32 / photo.height as f32;
    let half = 32. * (model::FOV.to_radians() * 0.5).tan() * 1.0001;
    frame_extras.panorama = Some(photo.clone());
    valley::quad(
        &mut frame_extras.end_sky_verts,
        &mut frame_extras.end_sky_indices,
        view.eye + forward * 32.,
        right * half * aspect.max(ratio),
        down * half * (aspect / ratio).max(1.),
        [1., 1.],
        1.,
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Tab(bool),
    Close,
    Exhibit(Exhibit),
    Scene(Scene),
    Browse,
    Player,
    Night,
    LeftLayout(bool),
    Tint,
    Theme(Option<TitleTheme>),
    Glass,
    Pack,
    Custom,
    Style(MenuStyle),
    PixelText(bool),
}
use Action::{Browse, Custom, Pack, Player};
type Rect = [f32; 4];
const TABS: [(Action, Rect); 3] = [
    (Action::Tab(false), [17., 39., 94., 20.]),
    (Action::Tab(true), [114., 39., 94., 20.]),
    (Action::Close, [213., 39., 20., 20.]),
];
const WORLD_CARDS: [Action; 9] = [
    Action::Scene(Scene::Castle),
    Action::Scene(Scene::Cathedral),
    Action::Scene(Scene::Lake),
    Action::Scene(Scene::Sakura),
    Action::Scene(Scene::Frost),
    Action::Scene(Scene::Dunes),
    Action::Exhibit(Exhibit::Harbor),
    Action::Exhibit(Exhibit::Farm),
    Action::Exhibit(Exhibit::Heartwood),
];
const WORLD_ROWS: [(Action, Rect); 5] = [
    (Action::Scene(Scene::Studio), [17., 226., 69., 19.]),
    (Action::Scene(Scene::Picture), [90., 226., 69., 19.]),
    (Browse, [163., 226., 70., 19.]),
    (Player, [19., 253., 94., 19.]),
    (Action::Night, [137., 253., 94., 19.]),
];
const DESIGN_ROWS: [(Action, Rect); 14] = [
    (Action::Theme(None), [17., 79., 58., 19.]),
    (
        Action::Theme(Some(TitleTheme::Violet)),
        [77., 79., 51., 19.],
    ),
    (
        Action::Theme(Some(TitleTheme::Black)),
        [130., 79., 50., 19.],
    ),
    (
        Action::Theme(Some(TitleTheme::Light)),
        [182., 79., 51., 19.],
    ),
    (Action::Style(MenuStyle::Modern), [81., 110., 75., 19.]),
    (Action::Style(MenuStyle::Minecraft), [158., 110., 75., 19.]),
    (Action::PixelText(false), [81., 133., 75., 19.]),
    (Action::PixelText(true), [158., 133., 75., 19.]),
    (Action::Glass, [17., 172., 49., 19.]),
    (Action::Tint, [68., 172., 19., 19.]),
    (Pack, [90., 172., 70., 19.]),
    (Custom, [163., 172., 70., 19.]),
    (Action::LeftLayout(false), [81., 199., 75., 19.]),
    (Action::LeftLayout(true), [158., 199., 75., 19.]),
];

// Both the pointer tests and the moving selection use the same local rectangles.
#[derive(Default)]
struct PanelMotion {
    page: Option<bool>,
    chevron: Option<f32>,
    hover: [f32; TABS.len() + DESIGN_ROWS.len()],
    selected: [Option<Rect>; 6],
    toggles: [Option<f32>; 2],
}

fn track_index(action: Action) -> Option<usize> {
    match action {
        Action::Tab(_) => Some(0),
        Action::Theme(_) => Some(1),
        Action::Style(_) => Some(2),
        Action::PixelText(_) => Some(3),
        Action::Glass | Pack | Custom => Some(4),
        Action::LeftLayout(_) => Some(5),
        _ => None,
    }
}

fn approach(current: &mut f32, target: f32, step: f32) {
    *current += (target - *current) * step;
    if (*current - target).abs() < 0.001 {
        *current = target;
    }
}

impl NightMenu {
    fn panel_selected(&self, action: Action) -> bool {
        let p = &self.panel.settings;
        let modern = self.motion.menu_style == MenuStyle::Modern;
        match action {
            Action::Tab(page) => self.panel.design == page,
            Action::Theme(t) => p.theme == t,
            Action::Style(style) => self.motion.menu_style == style,
            Action::PixelText(pixel) => pixel == (!modern || self.motion.minecraft_text),
            Action::Glass => modern && !p.use_pack && !p.custom_buttons,
            Pack => !p.custom_buttons && (!modern || p.use_pack),
            Custom => p.custom_buttons,
            Action::LeftLayout(left) => modern && !p.use_pack && !p.custom_buttons
                && !self.panel.editing_tint && left == p.left_layout,
            _ => false,
        }
    }

    pub(super) fn advance_panel(&mut self, res: ScaledResolution, cursor: [f32; 2], dt: f32) {
        let point = local_point(cursor.map(|v| v / res.scale_factor.max(1) as f32), panel_scale(res));
        let next = self.panel.design;
        let open = self.panel.open;
        let step = if self.reduce_motion || dt <= 0. { 1. } else { 1. - (-30. * dt).exp() };
        let expanded = open as u8 as f32;
        let anim = &mut self.panel.anim;
        approach(anim.chevron.get_or_insert(expanded), expanded, step);
        if !open {
            anim.page = None;
            return;
        }
        let fresh = anim.page.is_none();
        if anim.page != Some(next) {
            anim.hover.fill(0.);
            anim.selected[1..].fill(None);
            anim.toggles.fill(None);
            if fresh { anim.selected[0] = None; }
            anim.page = Some(next);
        }
        for (index, (action, rect)) in rows(next).enumerate() {
            let on = self.panel_selected(action);
            let anim = &mut self.panel.anim;
            let hot = inside(rect, point) as u8 as f32;
            approach(&mut anim.hover[index], hot, step);
            if let Some(track) = track_index(action).filter(|_| on) {
                let from = anim.selected[track].get_or_insert(rect);
                for (value, target) in from.iter_mut().zip(rect) {
                    approach(value, target, step);
                }
            }
        }
        let values = [!self.panel.settings.hide_player && !self.uses_cinema_menu(), self.panel.settings.night];
        for (slot, on) in self.panel.anim.toggles.iter_mut().zip(values) {
            let target = on as u8 as f32;
            approach(slot.get_or_insert(target), target, step);
        }
    }

    fn draw_tracks(&self, bg: &mut UiDrawList, c: TitleColors, scale: f32) {
        // Derive each rail from the same rectangles that receive clicks.
        let mut tracks: [Option<(Rect, Option<Rect>)>; 6] = [None; 6];
        for (action, rect) in rows(self.panel.design) {
            let Some(index) = track_index(action) else { continue };
            let (bounds, choice) = tracks[index].get_or_insert((rect, None));
            bounds[2] = rect[0] + rect[2] - bounds[0];
            if self.panel_selected(action) {
                *choice = Some(rect);
            }
        }
        for (index, track) in tracks.into_iter().enumerate() {
            let Some(([x, y, width, h], Some(active))) = track else { continue };
            let rail = [x - 1., y - 1., width + 2., h + 2.];
            let track = std::array::from_fn(|i| c.surface[i] * 0.78 + c.base[i] * 0.22);
            surface(bg, rail, 6., track, c.border, scale);
            let [a, b, w, height] = self.panel.anim.selected[index].unwrap_or(active);
            let fill = if index == 0 { c.primary } else { c.selected };
            let rim = if index == 0 { fill } else { [c.accent[0], c.accent[1], c.accent[2], 0.34] };
            surface(bg, [a + 0.55, b + 0.55, w - 1.1, height - 1.1], 4.7, fill, rim, scale);
        }
    }
}

fn card_rect(i: usize) -> Rect {
    [
        17. + (i % 3) as f32 * 73.5,
        68. + (i / 3) as f32 * 52.,
        69.,
        47.,
    ]
}

fn rows(design: bool) -> impl Iterator<Item = (Action, Rect)> {
    TABS.into_iter()
        .chain(
            WORLD_CARDS
                .into_iter()
                .enumerate()
                .map(|(i, a)| (a, card_rect(i)))
                .filter(move |_| !design),
        )
        .chain(WORLD_ROWS.into_iter().filter(move |_| !design))
        .chain(DESIGN_ROWS.into_iter().filter(move |_| design))
}
fn inside([x, y, w, h]: [f32; 4], [mx, my]: [f32; 2]) -> bool {
    (x..x + w).contains(&mx) && (y..y + h).contains(&my)
}

impl Preferences {
    fn first_night(studio: bool, scene: Scene, requested: Option<&str>) -> bool {
        match requested {
            Some("1") => true,
            Some("0") => false,
            _ => !studio && scene == Scene::Frost,
        }
    }

    fn initial(studio: bool, night: bool) -> Self {
        Self {
            use_pack: studio,
            night,
            ..Default::default()
        }
    }
}

impl NightMenu {
    pub(crate) fn load() -> Self {
        let mut menu = Self::default();
        menu.panel.launcher_theme =
            TitleTheme::from_launcher(&std::env::var("VALK_MENU_THEME").unwrap_or_default());
        menu.panel.settings = fs::read(crate::paths().valk.join(PREFS))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| {
                let studio = std::env::var_os("VALK_STUDIO_FILE").is_some();
                let night = Preferences::first_night(
                    studio,
                    Scene::load().0,
                    std::env::var("VALK_MENU_NIGHT").ok().as_deref(),
                );
                Preferences::initial(studio, night)
            });
        let prefs = &mut menu.panel.settings;
        for paint in std::iter::once(&mut prefs.paint).chain(prefs.glass_tint.iter_mut()) {
            paint.hsv = paint.hsv.map(|n| n.clamp(0., 1.));
            paint.opacity = paint.opacity.clamp(0., 1.);
        }
        menu
    }
    #[cfg(test)]
    pub(crate) fn use_first_run_layout(&mut self) {
        self.panel.settings = Preferences::initial(false, false);
    }

    pub(crate) fn launcher_layout(&self, style: MenuStyle) -> bool {
        style == MenuStyle::Modern
            && self.panel.settings.left_layout
            && !self.panel.settings.custom_buttons
            && !self.panel.settings.use_pack
    }
    pub(crate) fn button_style(&self, accent: [f32; 4]) -> Option<ButtonStyle> {
        self.style_for(self.motion.menu_style, accent)
    }
    pub(crate) fn style_for(&self, mode: MenuStyle, accent: [f32; 4]) -> Option<ButtonStyle> {
        let modern = mode == MenuStyle::Modern;
        if !self.custom_buttons() {
            return (modern && !self.panel.settings.use_pack).then(|| {
                let mut style = self.panel.theme().glass_style();
                if let Some(tint) = self.panel.settings.glass_tint {
                    style.fill = tint.fill();
                }
                style
            });
        }
        let style = {
            let paint = self.panel.settings.paint;
            let [h, s, v] = paint.hsv;
            // Keep the outline legible, fading to neutral as the fill approaches black.
            let accent = if paint.opacity == 0. {
                accent
            } else {
                hsv_rgb([h, s * (v * 4.).min(1.), 0.76 + 0.24 * v])
            };
            ButtonStyle {
                modern,
                glass: false,
                accent,
                fill: paint.fill(),
            }
        };
        Some(style)
    }
    pub(crate) fn panel_open(&self) -> bool {
        self.panel.open
    }
    pub(crate) fn custom_buttons(&self) -> bool {
        self.panel.settings.custom_buttons
    }
    pub(crate) fn game_world<'a>(&'a mut self, world: &'a mut ClientWorld) -> &'a mut ClientWorld {
        self.previous.as_mut().unwrap_or(world)
    }
    pub(super) fn begin_photo(&mut self, choose: bool) {
        if self.panel.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.panel.pending = Some(rx);
        self.panel.status = "";
        std::thread::spawn(move || {
            let result = if choose {
                crate::session::choose_png().map_or(Ok(None), |path| load_png(&path, true))
            } else {
                load_png(&crate::paths().valk.join(PHOTO), false)
            };
            let _ = tx.send(result);
        });
    }
    pub(super) fn poll_photo(&mut self, world: &mut ClientWorld, now: f64) {
        let Some(rx) = &self.panel.pending else {
            return;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("Import interrupted"),
            Ok(result) => result,
        };
        self.panel.pending = None;
        match result {
            Ok(Some(photo)) => {
                self.panel.photo = Some(photo);
                if self.scene != Scene::Picture {
                    self.install_scene(world, Scene::Picture, now);
                }
                self.scene.save();
            }
            Ok(None) => {}
            Err(message) => {
                self.panel.status = message;
                if self.scene == Scene::Picture && self.panel.photo.is_none() {
                    self.install_scene(world, Scene::Castle, now);
                    self.scene.save();
                }
            }
        }
    }
    pub(super) fn handle_panel(
        &mut self,
        world: &mut ClientWorld,
        res: ScaledResolution,
        input: &FrameInput,
        now: f64,
    ) -> bool {
        let cursor = [input.mouse_x_px, input.mouse_y_px];
        let point = local_point(
            cursor.map(|v| v / res.scale_factor.max(1) as f32),
            panel_scale(res),
        );
        if let Some(drag) = self.panel.drag {
            if input.left_mouse_down && !input.escape_pressed {
                self.panel.edit_paint(drag, point);
                return false;
            }
            self.panel.drag = None;
            self.panel.save();
        }
        if self.panel.open && input.escape_pressed {
            self.panel.open = false;
            return true;
        }
        if !input.left_click_pressed {
            return false;
        }
        if self.settings_hovered(res, cursor) {
            self.panel.open = !self.panel.open;

            return true;
        }
        if !self.panel.open {
            return false;
        }
        if self.panel.design && (self.custom_buttons() || self.panel.editing_tint) {
            if inside(RESET, point) {
                if self.panel.editing_tint {
                    self.panel.settings.glass_tint = None;
                } else {
                    self.panel.settings.paint = ButtonPaint::default();
                }
                self.panel.save();
                return true;
            }
            if let Some(drag) = ButtonPaint::hit(point) {
                self.panel.edit_paint(drag, point);
                self.panel.drag = Some(drag);
                return true;
            }
        }
        let Some((action, _)) = rows(self.panel.design).find(|(_, rect)| inside(*rect, point))
        else {
            if !inside([7., 29., PANEL_W, self.panel.height()], point) {
                self.panel.open = false;
            }
            return true;
        };
        self.panel.status = "";
        match action {
            Player if self.uses_cinema_menu() => return true,
            Action::Scene(_) | Action::Exhibit(_) | Browse if self.panel.pending.is_some() => {
                return true;
            }
            Action::Tab(next) => self.panel.design = next,
            Action::Close => self.panel.open = false,
            Action::Theme(value) => {
                self.panel.settings.theme = value;
                self.panel.settings.glass_tint = None;
                self.panel.save();
            }
            Action::Tint => {
                if self.motion.menu_style == MenuStyle::Modern {
                    let prefs = &mut self.panel.settings;
                    prefs.use_pack = false;
                    prefs.custom_buttons = false;
                    self.panel.editing_tint = !self.panel.editing_tint;
                    self.panel.save();
                }
            }
            Action::LeftLayout(left) => {
                if !self.panel.editing_tint && self.motion.menu_style == MenuStyle::Modern && !self.custom_buttons()
                    && !self.panel.settings.use_pack {
                    self.panel.settings.left_layout = left;
                    self.panel.save();
                }
            }
            Action::Night => {
                self.panel.settings.night = !self.panel.settings.night;
                self.panel.save();
            }
            Action::Exhibit(which) => self.studio.exhibit(which, true),
            Action::Scene(Scene::Studio) => self.install_scene(world, Scene::Studio, now),
            Browse => {
                self.studio.cancel_selection(self.scene);
                self.begin_photo(true);
            }
            Action::Scene(Scene::Picture) if self.panel.photo.is_none() => {
                self.studio.cancel_selection(self.scene);
                self.begin_photo(!crate::paths().valk.join(PHOTO).is_file());
            }
            Action::Scene(scene) => {
                self.studio.stop();
                if self.scene != scene {
                    self.install_scene(world, scene, now);
                }
                // Also persist an explicit choice of the temporary Studio fallback.
                self.scene.save();
            }
            Action::Style(style) => {
                self.panel.editing_tint = false;
                self.motion.menu_style = style;
            }
            Action::PixelText(pixel) => {
                if self.motion.menu_style == MenuStyle::Modern {
                    self.motion.minecraft_text = pixel;
                }
            }
            Action::Glass if self.motion.menu_style != MenuStyle::Modern => return true,
            Player | Pack | Custom | Action::Glass => {
                let prefs = &mut self.panel.settings;
                if action == Player {
                    prefs.hide_player = !prefs.hide_player;
                } else {
                    self.panel.editing_tint = false;
                    prefs.custom_buttons = action == Custom;
                    prefs.use_pack = action == Pack;
                }
                self.panel.save();
            }
        }
        true
    }

    pub(super) fn reserved_width(&self, res: ScaledResolution) -> f32 {
        if self.panel.open {
            (7. + PANEL_W * panel_scale(res) + 7.) * res.scale_factor as f32
        } else {
            0.
        }
    }

    pub(super) fn selector(
        &self,
        menu: &mut ScreenDrawBatches,
        res: ScaledResolution,
        cursor: [f32; 2],
    ) {
        let gui = res.scale_factor.max(1) as f32;
        let fit = panel_scale(res);
        let scale = gui * fit;
        let point = local_point(cursor.map(|v| v / gui), fit);
        let mut bg = UiDrawList::new();
        let mut text = Labels {
            list: UiDrawList::new(),
            font: self.motion.font.as_deref(),
            scale: gui,
            offset: [0.; 2],
        };
        let mut pictures = UiDrawList::new();
        let theme = self.panel.theme();
        let c = theme.colors();
        let modern = self.motion.menu_style == MenuStyle::Modern;
        let open = self.panel.open;
        let design = self.panel.design;
        let mix =
            |a: [f32; 4], b: [f32; 4], v: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * v);
        let over = self.scene_hover;
        let anim = &self.panel.anim;
        let edge = if open {
            c.accent
        } else {
            mix(c.border, c.accent, over)
        };
        surface(
            &mut bg,
            [7., 7., 74., 18.],
            5.,
            mix(c.base, c.surface, over),
            edge,
            gui,
        );
        for (i, p) in [15., 11., 16.].into_iter().enumerate() {
            let y = 12. + i as f32 * 3.;
            bg.push_rect(12., y, 9., 0.9, c.muted);
            bg.push_rect(p, y - 1., 2., 3., c.accent);
        }
        text.center("Settings", [22., 7., 46., 18.], c.text);
        for side in [-1., 1.] {
            let sign = 2. * anim.chevron.unwrap_or(open as u8 as f32) - 1.;
            bg.push_solid_line(
                72.,
                16. - 1.4 * sign,
                72. + 2.8 * side,
                16. + 1.4 * sign,
                0.9,
                0.2,
                c.muted,
            );
        }
        let header_bg = bg.vertices.len();
        let header_text = text.list.vertices.len();
        text.scale = scale;
        text.offset = [7. * (gui - scale), 29. * (gui - scale)];
        if open {
            let height = self.panel.height();
            let prefs = &self.panel.settings;
            surface(
                &mut bg,
                [7., 29., PANEL_W, height],
                9.,
                c.base,
                c.border,
                scale,
            );
            self.draw_tracks(&mut bg, c, scale);
            if design {
                for (title, y) in [
                    ("Color theme", 70.),
                    ("Menu style", 119.5),
                    ("Font", 142.5),
                    ("Buttons", 163.),
                ] {
                    text.at(title, 18., y, c.muted);
                }
                if prefs.custom_buttons || self.panel.editing_tint {
                    surface(
                        &mut bg,
                        [17., 198., 216., 85.],
                        6.,
                        c.surface,
                        c.border,
                        scale,
                    );
                    let paint = if self.panel.editing_tint { self.panel.tint() } else { prefs.paint };
                    paint.draw(&mut bg, &mut text, point, true, scale, c);
                } else if prefs.use_pack || !modern {
                    text.at("Using resource pack textures", 18., 208., c.muted);
                } else {
                    text.at("Layout", 18., 208.5, c.muted);
                }
            } else {
                bg.push_rect(17., 249., 216., 0.55, c.border);
                let status = if self.panel.pending.is_some() {
                    "Loading image…"
                } else if !self.panel.status.is_empty() {
                    self.panel.status
                } else if !self.studio.status.is_empty() {
                    self.studio.status
                } else if prefs.theme.is_none() {
                    "Theme from launcher"
                } else {
                    "Settings saved locally"
                };
                text.at(status, 18., 281., c.muted);
                for (i, action) in WORLD_CARDS.into_iter().enumerate() {
                    let [x, y, w, h] = card_rect(i);
                    let active = match action {
                        Action::Scene(s) => self.scene == s,
                        Action::Exhibit(e) => {
                            self.scene == Scene::Studio && self.studio.active == Some(e)
                        }
                        _ => false,
                    };
                    let title = match action {
                        Action::Scene(s) => s.label(),
                        Action::Exhibit(e) => e.label(),
                        _ => unreachable!(),
                    };
                    let hover = anim.hover[TABS.len() + i];
                    surface(
                        &mut bg,
                        [x, y, w, h],
                        5.,
                        if active {
                            c.selected
                        } else {
                            mix(c.surface, c.selected, 0.65 * hover)
                        },
                        if active { c.accent } else { mix(c.border, c.accent, hover) },
                        scale,
                    );
                    let u = (i % 3) as f32 / 3.;
                    let v = (i / 3) as f32 / 3.;
                    let tint = if active { 1. } else { 0.87 + hover * 0.13 };
                    pictures.push_textured_rect(
                        x + 2.,
                        y + 2.,
                        w - 4.,
                        30.,
                        [u, v, u + 1. / 3., v + 1. / 3.],
                        [tint, tint, tint, 1.],
                    );
                    text.center(
                        title,
                        [x, y + 32., w, 14.],
                        if active { c.accent } else { c.text },
                    );
                }
            }
            for (index, (action, rect)) in rows(design).enumerate() {
                if WORLD_CARDS.contains(&action) {
                    continue;
                }
                let [x, y, w, h] = rect;
                let hover = anim.hover[index];
                let (label, on) = match action {
                    Action::Close => {
                        bg.push_rounded_rect(x, y, w, h, 5., mix(c.base, c.surface, 0.52 + 0.48 * hover));
                        let length = 3.4 + 0.6 * hover;
                        for side in [-1., 1.] {
                            bg.push_solid_line(x + 10. - length, y + 10. + length * side,
                                x + 10. + length, y + 10. - length * side,
                                1., 0.22, mix(c.muted, c.text, hover));
                        }
                        continue;
                    }
                    Action::Scene(Scene::Studio) => ("Studio", self.scene == Scene::Studio && self.studio.active.is_none()),
                    Action::Scene(Scene::Picture) => ("PNG", self.scene == Scene::Picture),
                    Action::Exhibit(_) | Action::Scene(_) => continue,
                    Browse => ("Import…", false),
                    Player => ("Player", !prefs.hide_player),
                    Action::Night => ("Night", prefs.night),
                    Action::Tint => {
                        // Preview the current glass tint, even if a different material is active.
                        let fill = if modern { self.panel.tint().fill() } else { c.surface };
                        let mid = [x + w * 0.5, y + h * 0.5];
                        let rim = if !modern { c.border } else if self.panel.editing_tint { c.accent } else { mix(c.muted, c.accent, hover) };
                        let radius = 6.7 + hover * 0.65;
                        bg.push_circle(mid[0], mid[1], radius + 0.8, rim);
                        bg.push_circle(mid[0], mid[1], radius, [fill[0], fill[1], fill[2], 1.]);
                        let mark = if !modern { c.muted } else if fill[0] * 0.3 + fill[1] * 0.59 + fill[2] * 0.11 > 0.55 { INK } else { NORMAL };
                        bg.push_rect(mid[0] - 3., mid[1] - 0.5, 6., 1., mark);
                        if !self.panel.editing_tint {
                            bg.push_rect(mid[0] - 0.5, mid[1] - 3., 1., 6., mark);
                        }
                        continue;
                    }
                    choice => {
                        let label = match choice {
                            Action::Tab(page) => if page { "Interface" } else { "Worlds" },
                            Action::Theme(None) => "Launcher",
                            Action::Theme(Some(TitleTheme::Black)) => "Black",
                            Action::Theme(Some(TitleTheme::Violet)) => "VALK",
                            Action::Theme(Some(TitleTheme::Light)) => "Light",
                            Action::Glass => "Glass",
                            Pack => "Pack",
                            Custom => "Custom",
                            Action::Style(MenuStyle::Modern) => "Modern",
                            Action::Style(MenuStyle::Minecraft) => "Minecraft",
                            Action::PixelText(pixel) => if pixel { "Minecraft" } else { "Manrope" },
                            Action::LeftLayout(left) => {
                                if !modern || prefs.use_pack || prefs.custom_buttons || self.panel.editing_tint { continue; }
                                if left { "Left" } else { "Center" }
                            }
                            _ => unreachable!(),
                        };
                        (label, self.panel_selected(choice))
                    }
                };
                if matches!(action, Player | Action::Night) {
                    let disabled = action == Player && self.uses_cinema_menu();
                    text.at(
                        label,
                        x,
                        y + h * 0.5,
                        if disabled { c.muted } else { c.text },
                    );
                    let level = anim.toggles[usize::from(action == Action::Night)]
                        .unwrap_or((on && !disabled) as u8 as f32);
                    let fill = mix(mix(c.surface, c.muted, 0.34), c.primary, level);
                    surface(&mut bg, [x + w - 23., y + 3.5, 23., 12.], 6., fill,
                        mix(fill, c.accent, if disabled { 0. } else { hover }), scale);
                    bg.push_circle(x + w - 17. + 11. * level, y + 9.5, 4.25 + 0.3 * hover,
                        mix(NORMAL, c.on_primary, level));
                    continue;
                }
                let disabled =
                    !modern && matches!(action, Action::Glass | Action::Tint | Action::PixelText(false));
                let tab = matches!(action, Action::Tab(_));
                if track_index(action).is_none() {
                    let fill = if on { c.selected } else { mix(c.surface, c.selected, 0.6 * hover) };
                    surface(&mut bg, rect, 5., fill, if on { c.accent } else { mix(c.border, c.accent, hover) }, scale);
                } else if !on && !disabled && hover > 0.001 {
                    bg.push_rounded_rect(x + 0.5, y + 0.5, w - 1., h - 1., 4.5,
                        [c.accent[0], c.accent[1], c.accent[2], 0.10 * hover]);
                }
                let ink = if disabled {
                    mix(c.muted, c.surface, 0.47)
                } else if tab {
                    let thumb = anim.selected[0].unwrap_or(TABS[usize::from(design)].1);
                    let overlap = (1. - (thumb[0] - x).abs() / w).clamp(0., 1.);
                    mix(mix(c.muted, c.text, hover), c.on_primary, overlap)
                } else if on { c.accent } else { mix(c.muted, c.text, hover) };
                if let Action::Theme(Some(theme)) = action {
                    let dot = theme.colors();
                    let left = x + (w - text.width(label) - 10.) * 0.5;
                    bg.push_circle(left + 3., y + h * 0.5, 3.5, dot.accent);
                    let color = if theme == TitleTheme::Violet { dot.primary } else { dot.base };
                    bg.push_circle(left + 3., y + h * 0.5, 2.8, color);
                    text.at(label, left + 10., y + h * 0.5, ink);
                } else {
                    text.center(label, rect, ink);
                }
            }
        }
        let font_tex = if text.font.is_some() {
            ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY)
        } else {
            ScreenTexture::FontAscii
        };
        let bitmap = text.font.is_none();
        let transform = |list: &mut UiDrawList, first: usize| {
            for vertex in &mut list.vertices[..first] {
                vertex.pos = vertex.pos.map(|v| v * gui);
            }
            for vertex in &mut list.vertices[first..] {
                let [x, y] = vertex.pos;
                vertex.pos = [7. * gui + (x - 7.) * scale, 29. * gui + (y - 29.) * scale];
            }
        };
        transform(&mut bg, header_bg);
        transform(&mut pictures, 0);
        if bitmap {
            transform(&mut text.list, header_text);
            for v in &mut text.list.vertices {
                v.pos = v.pos.map(f32::round);
            }
        }
        menu.push(ScreenTexture::Solid, bg);
        if !pictures.vertices.is_empty() {
            menu.push(ScreenTexture::DynamicUiIcon(ATLAS), pictures);
        }
        menu.push(font_tex, text.list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_tracks_interpolate_without_moving_targets_and_respect_reduced_motion() {
        let res = ScaledResolution::new(1366, 768, 2, false);
        let mut menu = NightMenu::default();
        menu.panel.open = true;
        menu.advance_panel(res, [0.;2], 0.016);
        let start = menu.panel.anim.selected[0].unwrap()[0];
        menu.panel.design = true;
        menu.advance_panel(res, [0.;2], 0.016);
        let end = TABS[1].1[0];
        let mid = menu.panel.anim.selected[0].unwrap()[0];
        assert!(start < mid && mid < end);
        menu.motion.minecraft_text = true;
        menu.panel.settings.left_layout = true;
        menu.reduce_motion = true;
        menu.advance_panel(res, [0.;2], 0.016);
        for (i, action) in [(0, Action::Tab(true)), (3, Action::PixelText(true)), (5, Action::LeftLayout(true))] {
            let rect = rows(true).find(|(a,_)| *a == action).unwrap().1;
            assert_eq!(menu.panel.anim.selected[i], Some(rect));
        }
    }

    #[test]
    fn title_style_and_font_use_the_same_hitboxes_at_every_scale() {
        let mut world = ClientWorld::new();
        let mut menu = NightMenu::default();
        menu.motion.font = Some(Arc::new(ModernFontAtlas::try_load_bundled().unwrap()));
        menu.panel.open = true;
        menu.panel.settings.custom_buttons = true;
        menu.panel.design = true;
        for (w, h, setting) in [
            (640, 480, 2),
            (854, 480, 2),
            (1280, 720, 2),
            (2560, 1385, 3),
        ] {
            let res = ScaledResolution::new(w, h, setting, false);
            let s = res.scale_factor as f32;
            let fit = panel_scale(res);
            let mut click = |menu: &mut NightMenu, action| {
                let [x, y, width, height] = rows(true).find(|r| r.0 == action).unwrap().1;
                let input = FrameInput {
                    left_click_pressed: true,
                    mouse_x_px: (7. + (x + width * 0.5 - 7.) * fit) * s,
                    mouse_y_px: (29. + (y + height * 0.5 - 29.) * fit) * s,
                    ..Default::default()
                };
                assert!(menu.handle_panel(&mut world, res, &input, 0.));
            };
            click(&mut menu, Action::PixelText(true));
            assert_eq!(menu.motion.menu_style, MenuStyle::Modern);
            assert!(menu.motion.label_font().is_none());
            click(&mut menu, Action::Style(MenuStyle::Minecraft));
            assert_eq!(menu.motion.menu_style, MenuStyle::Minecraft);
            click(&mut menu, Action::Style(MenuStyle::Modern));
            assert!(menu.motion.label_font().is_none());
            click(&mut menu, Action::PixelText(false));
            assert!(menu.motion.label_font().is_some());
            let mut batches = ScreenDrawBatches::new();
            menu.selector(&mut batches, res, [0.; 2]);
            assert!(
                batches
                    .batches
                    .iter()
                    .all(|(_, d)| d.vertices.iter().all(|v| {
                        v.pos[0] >= 0.
                            && v.pos[0] <= menu.reserved_width(res)
                            && v.pos[1] >= 0.
                            && v.pos[1] <= h as f32
                    }))
            );
        }
    }

    #[test]
    fn appearance_panel_stays_compact_at_desktop_scale() {
        let res = ScaledResolution::new(1280, 720, 2, false);
        let scale = panel_scale(res) * res.scale_factor as f32;
        assert!((350.0..=375.0).contains(&(PANEL_W * scale)));
        assert!(PANEL_H * scale < 420.);
    }

    #[test]
    fn appearance_uploads_one_atlas_and_all_controls_fit_small_windows() {
        let mut menu = NightMenu::default();
        let mut frame = FrameExtras::default();
        menu.panel.upload_thumbnails(&mut frame);
        menu.panel.upload_thumbnails(&mut frame);
        assert_eq!(frame.keyed_ui_icon_uploads.len(), 1);
        assert_eq!(frame.keyed_ui_icon_uploads[0].0, ATLAS);
        menu.panel.open = true;
        menu.panel.settings.custom_buttons = true;
        menu.motion.font = Some(Arc::new(ModernFontAtlas::try_load_bundled().unwrap()));
        for (w, h, scale) in [
            (640, 480, 0),
            (854, 480, 2),
            (1280, 720, 3),
            (2560, 1385, 2),
        ] {
            let res = ScaledResolution::new(w, h, scale, false);
            for design in [true, false] {
                menu.panel.design = design;
                let mut out = ScreenDrawBatches::new();
                menu.selector(&mut out, res, [0., 0.]);
                for (_, list) in out.batches {
                    assert!(list.vertices.iter().all(|v| v.pos[0] >= 0.
                        && v.pos[0] <= menu.reserved_width(res)
                        && v.pos[1] >= 0.
                        && v.pos[1] <= h as f32));
                }
            }
        }
    }

    #[test]
    fn fresh_profiles_use_centered_glass_and_legacy_profiles_keep_their_choice() {
        let mut menu = NightMenu::default();
        menu.panel.settings = Preferences::initial(false, true);
        assert!(!menu.launcher_layout(MenuStyle::Modern) && menu.panel.settings.night);
        assert!(menu.style_for(MenuStyle::Modern, [1.; 4]).unwrap().glass);
        menu.panel.settings = serde_json::from_str(r#"{"launcher_buttons":true}"#).unwrap();
        assert!(menu.launcher_layout(MenuStyle::Modern));
        assert!(!menu.launcher_layout(MenuStyle::Minecraft));
        menu.panel.launcher_theme = TitleTheme::Black;
        assert_eq!(menu.panel.theme(), TitleTheme::Black);
        menu.panel.settings.theme = Some(TitleTheme::Light);
        let saved = serde_json::to_vec(&menu.panel.settings).unwrap();
        menu.panel.settings = serde_json::from_slice(&saved).unwrap();
        assert_eq!(menu.panel.theme(), TitleTheme::Light);
        for theme in [TitleTheme::Violet, TitleTheme::Light, TitleTheme::Black] {
            menu.panel.settings.theme = Some(theme);
            for left in [false, true] {
                menu.panel.settings.left_layout = left;
                let style = menu.style_for(MenuStyle::Modern, [1.;4]).unwrap();
                assert!(style.glass && style.fill[3] < 1.);
                assert_eq!(style.fill, theme.glass_style().fill);
                assert_eq!(style.accent, theme.glass_style().accent);
            }
        }
        for json in ["{}", r#"{"use_pack":true}"#, r#"{"custom_buttons":true}"#] {
            menu.panel.settings = serde_json::from_str(json).unwrap();
            assert!(!menu.launcher_layout(MenuStyle::Modern));
        }
        assert!(Preferences::initial(true, false).use_pack);
    }

    #[test]
    fn fresh_frost_uses_night_without_overriding_saved_daytime_or_studio() {
        assert!(Preferences::first_night(false, Scene::Frost, None));
        assert!(!Preferences::first_night(false, Scene::Frost, Some("0")));
        assert!(!Preferences::first_night(true, Scene::Frost, None));
        assert!(!Preferences::first_night(false, Scene::Cathedral, None));
        assert!(Preferences::first_night(false, Scene::Cathedral, Some("1")));
        assert_eq!(TitleTheme::from_launcher(""), TitleTheme::Black);
        assert_eq!(TitleTheme::from_launcher("violet"), TitleTheme::Violet);
        let fresh = Preferences::initial(false, true);
        assert!(fresh.night && !fresh.hide_player && fresh.theme.is_none());
        assert!(!fresh.left_layout && !fresh.use_pack && !fresh.custom_buttons && fresh.glass_tint.is_none());
    }

    #[test]
    fn legacy_night_defaults_off_and_roundtrips_with_existing_settings() {
        let mut prefs: Preferences = serde_json::from_str(r#"{"hide_player":true}"#).unwrap();
        assert!(!prefs.night);
        prefs.night = true;
        let restored: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert!(restored.night && restored.hide_player);
    }

    #[test]
    fn worlds_tab_reaches_every_scene_and_studio() {
        let mut menu = NightMenu::default();
        menu.panel.open = true;
        let res = ScaledResolution::new(1920, 1080, 2, false);
        let mut world = ClientWorld::new();
        let click = |menu: &mut NightMenu, world: &mut ClientWorld, x: f32, y: f32| {
            let input = FrameInput {
                left_click_pressed: true,
                mouse_x_px: (7. + (x - 7.) * panel_scale(res)) * 2.,
                mouse_y_px: (29. + (y - 29.) * panel_scale(res)) * 2.,
                ..Default::default()
            };
            assert!(menu.handle_panel(world, res, &input, 0.));
        };
        let gallery = rows(false).collect::<Vec<_>>();
        let mut count = 0;
        for (i, (action, [x, y, w, h])) in gallery.iter().copied().enumerate() {
            for (_, [a, b, c, d]) in gallery.iter().copied().skip(i + 1) {
                assert!(x + w <= a || a + c <= x || y + h <= b || b + d <= y);
            }
            if let Action::Exhibit(which) = action {
                count += 1;
                assert_eq!(Exhibit::parse(which.label()), Some(which));
                click(&mut menu, &mut world, x + w / 2., y + h / 2.);
                assert!(menu.studio.requested(which));
            }
        }
        assert_eq!(count, 3);
        assert_eq!(
            rows(false)
                .filter(|(action, _)| *action == Action::Night)
                .count(),
            1
        );
        assert!(
            gallery
                .iter()
                .any(|(a, _)| *a == Action::Scene(Scene::Studio))
        );
        click(&mut menu, &mut world, 150., 48.);
        assert!(menu.panel.design);
        click(&mut menu, &mut world, 44., 48.);
        assert!(!menu.panel.design);
    }
    #[test]
    fn nightfall_uses_the_standard_title_and_exposes_the_existing_controls() {
        let mut menu = NightMenu::default();
        menu.scene = Scene::Studio;
        menu.studio.stage = Some(
            serde_json::from_str(
                r#"{
                "props":[{"kind":"block","tex":"stone","at":[0,-1,0],"size":[1,1,1]}],
                "eye":[0,1.683,4.265],"lamp":[1.963,0.258,0.482],
                "night":{"seat":[1.197,0.003,0.184],"yaw":-149}
            }"#,
            )
            .unwrap(),
        );
        assert!(menu.cinematic() && !menu.uses_cinema_menu());
        menu.panel.settings.use_pack = true;
        menu.panel.open = true;
        let mut world = ClientWorld::new();
        let res = ScaledResolution::new(1280, 720, 2, false);
        menu.panel.design = true;
        for (x, y, style, pixel) in [
            (187., 142., MenuStyle::Modern, true),
            (187., 119., MenuStyle::Minecraft, true),
            (90., 119., MenuStyle::Modern, true),
            (100., 142., MenuStyle::Modern, false),
        ] {
            let input = FrameInput {
                left_click_pressed: true,
                mouse_x_px: (7. + (x - 7.) * panel_scale(res)) * 2.,
                mouse_y_px: (29. + (y - 29.) * panel_scale(res)) * 2.,
                ..Default::default()
            };
            assert!(menu.handle_panel(&mut world, res, &input, 0.));
            assert!(menu.panel_open());
            assert_eq!(menu.motion.menu_style, style);
            assert_eq!(menu.motion.minecraft_text, pixel);
        }
        menu.panel.open = false;
        assert!(menu.settings_hovered(res, [45., 30.]));
        assert!(menu.button_style([1.; 4]).is_none());
        let frame = menu.compose(res, 2., [0.; 2], 127, "", false, &mut vec![], true);
        assert!(
            frame
                .screen_batches
                .unwrap()
                .batches
                .iter()
                .any(|(t, _)| *t == ScreenTexture::GuiWidgets)
        );
        let player_drawn = |frame: &FrameExtras| {
            frame.lit_entity_batches.iter().any(|batch| {
                batch.texture
                    == valkyria_render::EntityBatchTexture::CachedPlayerSkin(super::super::PLAYER)
            })
        };
        let shown = menu.compose(res, 2., [0.; 2], 127, "", false, &mut vec![], true);
        assert!(player_drawn(&shown));
        menu.studio.stage.as_mut().unwrap().prepare(false, true);
        let hidden = menu.compose(res, 2., [0.; 2], 127, "", false, &mut vec![], true);
        assert!(!player_drawn(&hidden));
        assert!(
            hidden
                .lit_entity_batches
                .iter()
                .any(|batch| batch.texture == valkyria_render::EntityBatchTexture::CinematicLake)
        );
    }

    #[test]
    fn button_paint_clamps_drag_and_round_trips() {
        let mut prefs: Preferences = serde_json::from_str(r#"{"custom_buttons":true}"#).unwrap();
        assert_eq!(prefs.paint.opacity, 0.8);
        let mut apply =
            |p: [f32; 2], end: [f32; 2]| prefs.paint.update(ButtonPaint::hit(p).unwrap(), end);
        let [cx, cy, r] = WHEEL;
        apply([cx, cy], [cx + r + 2., cy]);
        apply([TRACK_X, LIGHT_Y], [TRACK_X + TRACK_W, LIGHT_Y]);
        apply([TRACK_X, ALPHA_Y], [TRACK_X + TRACK_W, ALPHA_Y]);
        assert_eq!(prefs.paint.fill(), [1., 0., 0., 1.]);
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert_eq!(loaded.paint.fill(), prefs.paint.fill());
        prefs.paint.update(Drag::Opacity, [0., ALPHA_Y]);
        assert_eq!(prefs.paint.fill()[3], 0.);
    }

    #[test]
    fn custom_color_is_visible_in_swatch_without_changing_the_panel() {
        let mut menu = NightMenu::default();
        menu.scene = Scene::Sakura;
        menu.panel.open = true;
        menu.panel.settings.custom_buttons = true;
        let paint = &mut menu.panel.settings.paint;
        paint.hsv = [0.88, 0.8, 0.];
        paint.update(Drag::Wheel, [WHEEL[0] + WHEEL[2] + 2., WHEEL[1]]);
        menu.panel.design = true;
        let fill = menu.button_style(menu.accent).unwrap().fill;
        assert_eq!(fill, [1., 0., 0., 0.8]);
        let mut batches = ScreenDrawBatches::new();
        menu.selector(
            &mut batches,
            ScaledResolution::new(1280, 720, 2, false),
            [0.; 2],
        );
        let swatch = [TRACK_X, 256., 35., 18.];
        assert!(batches.batches[0].1.vertices.iter().any(|v| inside(
            swatch,
            local_point(
                v.pos.map(|n| n * 0.5),
                panel_scale(ScaledResolution::new(1280, 720, 2, false))
            )
        ) && v.color == fill));
        assert!(
            batches.batches[0]
                .1
                .vertices
                .iter()
                .any(|v| v.color == menu.panel.theme().colors().base)
        );
    }

    #[test]
    fn glass_tint_is_independent_of_custom_paint_and_uses_the_same_picker() {
        let mut menu = NightMenu::default();
        let custom = menu.panel.settings.paint.fill();
        menu.panel.editing_tint = true;
        menu.panel.edit_paint(Drag::Opacity, [TRACK_X + TRACK_W * 0.5, ALPHA_Y]);
        menu.panel.edit_paint(Drag::Wheel, [WHEEL[0] + WHEEL[2], WHEEL[1]]);
        menu.panel.editing_tint = false;
        menu.panel.settings = serde_json::from_slice(&serde_json::to_vec(&menu.panel.settings).unwrap()).unwrap();
        for left in [false, true] {
            menu.panel.settings.left_layout = left;
            let style = menu.style_for(MenuStyle::Modern, [1.; 4]).unwrap();
            assert!(style.glass && style.fill[0] > 0.);
            assert_eq!(style.fill[1..], [0., 0., 0.5]);
        }
        menu.panel.settings.custom_buttons = true;
        assert_eq!(menu.style_for(MenuStyle::Modern, [1.; 4]).unwrap().fill, custom);
    }

    #[test]
    fn opacity_drag_tracks_scaled_cursor_outside_panel() {
        let mut menu = NightMenu::default();
        menu.panel.open = true;
        menu.panel.settings.custom_buttons = true;
        let mut world = ClientWorld::new();
        let res = ScaledResolution::new(1280, 720, 2, false);
        menu.panel.design = true;
        let mut input = FrameInput {
            left_click_pressed: true,
            left_mouse_down: true,
            mouse_x_px: (7. + (TRACK_X + TRACK_W * 0.5 - 7.) * panel_scale(res)) * 2.,
            mouse_y_px: (29. + (ALPHA_Y - 29.) * panel_scale(res)) * 2.,
            ..Default::default()
        };
        assert!(menu.handle_panel(&mut world, res, &input, 0.));
        assert_eq!(menu.button_style([1.; 4]).unwrap().fill[3], 0.5);
        input.left_click_pressed = false;
        input.mouse_x_px = 800.;
        menu.handle_panel(&mut world, res, &input, 0.1);
        assert_eq!(menu.button_style([1.; 4]).unwrap().fill[3], 1.);
        assert!(menu.panel_open());
    }
    #[test]
    fn menu_preferences_and_hidden_player() {
        let mut menu = NightMenu::default();
        assert!(!menu.custom_buttons() && !menu.panel.settings.hide_player);
        menu.panel.settings.hide_player = true;
        menu.panel.settings.custom_buttons = true;
        let bytes = serde_json::to_vec(&menu.panel.settings).unwrap();
        let prefs: Preferences = serde_json::from_slice(&bytes).unwrap();
        assert!(prefs.hide_player && prefs.custom_buttons);
        let res = ScaledResolution::new(1280, 720, 2, false);
        let frame = menu.compose(res, 2., [0.; 2], 127, "", false, &mut vec![], false);
        assert!(frame.shadow_indices.is_empty());
        assert!(!frame.lit_entity_batches.iter().any(|b| matches!(
            b.texture,
            valkyria_render::EntityBatchTexture::CachedPlayerSkin(super::super::PLAYER)
        )));
    }
    #[test]
    fn png_is_fitted_and_keeps_the_game_world_separate() {
        let mut world = ClientWorld::new();
        world.set_block(10, 64, 10, 16);
        let mut menu = NightMenu::default();
        menu.install_scene(&mut world, Scene::Picture, 0.);
        assert!(world.chunks.is_empty());
        assert_eq!(menu.game_world(&mut world).get_block(10, 64, 10), 16);
        let photo = Arc::new(RgbaTexture {
            width: 3,
            height: 2,
            rgba: vec![255; 24],
        });
        menu.panel.photo = Some(photo.clone());
        let res = ScaledResolution::new(1280, 720, 2, false);
        let frame = menu.compose(res, 1., [0.; 2], 127, "", false, &mut vec![], true);
        assert!(Arc::ptr_eq(frame.panorama.as_ref().unwrap(), &photo));
        assert_eq!(frame.end_sky_indices.len(), 6);
        let p = &frame.end_sky_verts;
        let w = Vec3::from_array(p[0].pos).distance(Vec3::from_array(p[1].pos));
        let h = Vec3::from_array(p[1].pos).distance(Vec3::from_array(p[2].pos));
        assert!((w / h - 1.5).abs() < 0.001);
        menu.leave(&mut world);
        assert_eq!(world.get_block(10, 64, 10), 16);
    }
}
