//! Physical viewport shared by settings input and drawing. The surrounding game
//! keeps its real viewport, camera aspect ratio and render resolution.
use crate::{
    ScaledResolution, ScreenDrawBatches, UiDrawList,
    menus::{OptionsControl, measure_menu_text, options_control_rect, options_title_y},
    overlay_ui::clip_quads_y,
    resource_pack_and_lang_screens::{ResourcePackColumn, language_list_bounds, resource_pack_list_bounds},
    screens::{BUTTON_TEXT_HOVERED, ScreenTexture, UV_BUTTON_DISABLED, UV_BUTTON_HOVERED, UV_BUTTON_NORMAL},
    settings_screens::controls_list_bounds,
    shader_screens::{shader_options_bounds, shaders_list_bounds},
};

mod labels;
pub use labels::{modern_text_active, with_menu_style};
pub(crate) use labels::{modern_caption, modern_controls, modern_label, push_modern_label};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Options,
    Video,
    Controls,
    Skin,
    Chat,
    Sounds,
    Packs,
    Language,
    Shaders,
    ShaderOptions,
    Worlds,
    WorldForm,
    RenameWorld,
    CustomizeWorld,
    Confirm,
    AddServer,
    ShareToLan,
    Flat(bool),
    Servers,
    ServerForm,
    Connecting,
    Disconnected,
}

impl Page {
    // Center on the interactive rows, excluding unused space in the original GUI.
    // Scrolling lists keep a stable viewport regardless of item count and scroll position.
    fn center_y(self, res: ScaledResolution) -> f32 {
        use crate::{extra_menus as extra, settings_screens as settings, world_and_server_screens as forms};
        let center = |top: i32, (_, y, _, h): (i32, i32, i32, i32)| (top + y + h) as f32 * 0.5;
        match self {
            Self::Options => center(
                options_title_y(res),
                options_control_rect(res, OptionsControl::DoneButton),
            ),
            Self::Skin => center(
                extra::skin_part_rect(res, extra::SkinPart::Cape).1,
                extra::skin_done_rect(res),
            ),
            Self::Chat => center(
                extra::chat_option_rect(res, extra::ChatOptionControl::Visibility).1,
                extra::chat_options_done_rect(res),
            ),
            Self::Sounds => center(
                settings::sound_slider_rect(res, settings::SoundCategory::Master).1,
                settings::sounds_done_button_rect(res),
            ),
            Self::Controls => center(
                settings::controls_top_option_rect(res, settings::ControlsTopOption::InvertMouse).1,
                settings::controls_done_button_rect(res),
            ),
            Self::WorldForm => center(
                forms::create_world_field_rect(res).1,
                forms::create_world_button_rect(res, forms::CreateWorldButton::Cancel),
            ),
            Self::RenameWorld => center(
                extra::rename_world_field_rect(res).1,
                extra::rename_world_cancel_rect(res),
            ),
            Self::ServerForm => center(
                forms::direct_connect_field_rect(res).1,
                forms::direct_connect_button_rect(res, forms::DirectConnectButton::Cancel),
            ),
            Self::AddServer => center(
                forms::add_server_name_field_rect(res).1,
                forms::add_server_button_rect(res, forms::AddServerButton::Cancel),
            ),
            Self::ShareToLan => center(
                crate::menus::share_to_lan_game_mode_rect(res).1,
                crate::menus::share_to_lan_start_rect(res),
            ),
            Self::Confirm => {
                use crate::resource_pack_and_lang_screens::{YesNoAction, yes_no_button_rect};
                center(70, yes_no_button_rect(res, YesNoAction::Yes))
            }
            Self::Connecting => center(
                res.scaled_height as i32 / 2 - 50,
                forms::connecting_cancel_button_rect(res),
            ),
            Self::Worlds => center(
                forms::select_world_list_bounds(res).1,
                forms::select_world_button_rect(res, forms::SelectWorldButton::Cancel),
            ),
            Self::Servers => {
                use crate::menus::{MultiplayerAction, multiplayer_button_rect, multiplayer_list_bounds};
                center(
                    multiplayer_list_bounds(res).1,
                    multiplayer_button_rect(res, MultiplayerAction::Cancel).unwrap(),
                )
            }
            Self::Language => {
                use crate::resource_pack_and_lang_screens::{LanguageButton, language_button_rect};
                center(
                    language_list_bounds(res).1,
                    language_button_rect(res, LanguageButton::Done),
                )
            }
            Self::Packs => {
                use crate::resource_pack_and_lang_screens::{ResourcePacksButton, resource_packs_button_rect};
                center(
                    resource_pack_list_bounds(res, ResourcePackColumn::Available).1,
                    resource_packs_button_rect(res, ResourcePacksButton::Done),
                )
            }
            _ => res.scaled_height as f32 * 0.5,
        }
    }

    fn list(self, res: ScaledResolution) -> Option<(i32, i32)> {
        Some(match self {
            Self::Worlds => {
                let (_, top, _, bottom) = crate::world_and_server_screens::select_world_list_bounds(res);
                (top, bottom)
            }
            Self::Flat(presets) => {
                use crate::extra_menus::*;
                let gui_height = res.scaled_height as i32;
                if presets {
                    (FLAT_PRESETS_LIST_TOP, gui_height - FLAT_PRESETS_LIST_BOTTOM_MARGIN)
                } else {
                    (FLAT_LIST_TOP, gui_height - FLAT_LIST_BOTTOM_MARGIN)
                }
            }
            Self::Servers => {
                let (_, top, _, bottom) = crate::menus::multiplayer_list_bounds(res);
                (top, bottom)
            }
            Self::Controls => controls_list_bounds(res),
            Self::Language => {
                let (_, a, _, b) = language_list_bounds(res);
                (a, b)
            }
            Self::Packs => {
                let (_, a, _, b) = resource_pack_list_bounds(res, ResourcePackColumn::Available);
                (a, b)
            }
            Self::Shaders => shaders_list_bounds(res),
            Self::ShaderOptions => shader_options_bounds(res),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
pub struct View {
    pub res: ScaledResolution,
    pub page: Page,
    pub mouse: [f32; 2],
    screen: [f32; 2],
    offset: [f32; 2],
    fit: f32,
}

impl View {
    pub fn new(page: Page, screen: ScaledResolution, cursor: [f32; 2]) -> Self {
        let gui_scale = screen.scale_factor.max(1);
        // Fit whole GUI pixels so rounding up an odd window size never shrinks the text.
        let width = match page {
            Page::Options | Page::Video => (screen.display_width / gui_scale).clamp(320, 360) & !1,
            Page::Packs | Page::Shaders | Page::ShaderOptions => 428,
            Page::Controls => 400,
            _ => 340,
        };
        let height = match page {
            Page::Options
            | Page::Sounds
            | Page::Skin
            | Page::Chat
            | Page::WorldForm
            | Page::ServerForm
            | Page::RenameWorld
            | Page::CustomizeWorld
            | Page::AddServer
            | Page::ShareToLan
            | Page::Confirm
            | Page::Connecting => 240,
            Page::Video => (screen.display_height / gui_scale).clamp(240, 272) & !1,
            _ => screen.scaled_height.clamp(240, 352) & !1,
        };
        let res = ScaledResolution {
            display_width: width * gui_scale,
            display_height: height * gui_scale,
            scaled_width: width,
            scaled_height: height,
            scaled_width_d: width as f64,
            scaled_height_d: height as f64,
            scale_factor: gui_scale,
        };
        let screen = [screen.display_width as f32, screen.display_height as f32];
        let fit = (screen[0] / res.display_width as f32)
            .min(screen[1] / res.display_height as f32)
            .clamp(0.01, 1.);
        let center_y = page.center_y(res);
        let offset = [
            (screen[0] * 0.5 - res.display_width as f32 * fit * 0.5).round(),
            (screen[1] * 0.5 - center_y * gui_scale as f32 * fit).round(),
        ];
        let mouse = std::array::from_fn(|i| (cursor[i] - offset[i]) / fit);
        Self {
            res,
            page,
            screen,
            offset,
            fit,
            mouse,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonStyle {
    pub modern: bool,
    pub glass: bool,
    pub accent: [f32; 4],
    pub fill: [f32; 4],
}

impl ButtonStyle {
    pub fn glass(accent: [f32; 4]) -> Self {
        Self { modern: true, glass: true, accent, fill: [0.036, 0.048, 0.098, 0.31] }
    }

    pub(crate) fn dark_text(self) -> bool {
        let [r, g, b, a] = self.fill;
        (r * 0.299 + g * 0.587 + b * 0.114) * a > 0.57
    }
}

#[derive(Default)]
pub struct Motion {
    pub style: Option<ButtonStyle>,
    light_buttons: Vec<[f32; 4]>,
    last_page: Option<Page>,
    opened: f64,
    changed: f64,
    last_time: f64,
    hover: Vec<f32>,
}

fn ease(t: f64) -> f32 {
    let v = t.clamp(0., 1.) as f32;
    v * v * (3. - 2. * v)
}

impl Motion {
    pub fn leave(&mut self) {
        self.last_page = None;
        self.hover.clear();
    }

    /// Keep transitions local to the settings stack. Swapping pages never
    /// removes the dim layer or restarts world blur.
    pub fn paint(&mut self, view: View, now: f64, accent: [f32; 4], batches: &mut ScreenDrawBatches) -> u32 {
        if self.last_page != Some(view.page) {
            if self.last_page.is_none() {
                self.opened = now;
            }
            self.changed = now;
            self.last_page = Some(view.page);
            self.hover.clear();
        }
        let dt = (now - self.last_time).clamp(0., 0.1) as f32;
        self.last_time = now;
        let open = ease((now - self.opened) / 0.18);
        let fade = if self.opened == self.changed {
            open
        } else {
            0.72 + 0.28 * ease((now - self.changed) / 0.14)
        };
        let [w, h] = view.screen;
        let mut backdrop = UiDrawList::new();
        backdrop.push_gradient_rect(
            0.,
            0.,
            w,
            h,
            [0.009, 0.013, 0.025, 0.42 * open],
            [0.005, 0.009, 0.019, 0.50 * open],
        );
        let gui_scale = view.res.scale_factor as f32;
        let width = view.res.display_width as f32;
        let mut trim = UiDrawList::new();
        let bounds = view.page.list(view.res);
        if let Some((a, b)) = bounds {
            let y = a as f32 * gui_scale;
            let height = (b - a) as f32 * gui_scale;
            if self.style.is_some_and(|s| s.modern) {
                let r = 5. * gui_scale;
                trim.push_rounded_rect(0., y, width, height, r, [0.055, 0.07, 0.115, 0.68]);
                trim.push_rounded_border(0., y, width, height, r, false, [0.78, 0.84, 1., 0.21]);
            } else {
                trim.push_rect(0., y, width, height, [0.035, 0.045, 0.07, 0.44]);
                for y in [a, b] {
                    trim.push_rect(0., y as f32 * gui_scale, width, 1., [0.84, 0.88, 1., 0.24]);
                }
            }
        }
        if view.page == Page::Options {
            let top = options_title_y(view.res) as f32 * gui_scale;
            let title = crate::i18n_bridge::tr("options.title", "Options");
            let title_width = measure_menu_text(gui_scale, &title);
            let y = top + gui_scale * 4.;
            let edge = options_control_rect(view.res, OptionsControl::FovSlider).0 as f32 * gui_scale;
            let end = ((width - title_width) * 0.5 - 10. * gui_scale).floor();
            let line = (gui_scale * 0.5).round().max(1.);
            if end > edge + 10. * gui_scale {
                for x in [edge, width - end] {
                    trim.push_rect(x, y, end - edge, line, [0.8, 0.87, 1., 0.29]);
                }
                for x in [end - 8. * gui_scale, width - end] {
                    trim.push_rect(x, y, 8. * gui_scale, line, [accent[0], accent[1], accent[2], 0.92]);
                }
            }
        }
        let mut output = ScreenDrawBatches::new();
        output.push(ScreenTexture::Solid, trim);
        // Vanilla lists paint rows first, then mask their overflow with opaque
        // dirt caps. Clip the geometry instead so the world remains visible.
        let caps = batches
            .batches
            .iter()
            .rposition(|(t, _)| *t == ScreenTexture::OptionsBackground)
            .unwrap_or(0);
        self.light_buttons.clear();
        let mut slot = 0;
        for (index, (tex, mut draw)) in batches.batches.drain(..).enumerate() {
            if tex == ScreenTexture::OptionsBackground {
                continue;
            }
            if tex == ScreenTexture::GuiWidgets
                && let Some(style) = self.style
            {
                draw = self.widgets(draw, gui_scale, view.mouse, style, dt, &mut slot);
            } else if tex == ScreenTexture::Solid {
                for q in draw.vertices.chunks_exact_mut(4) {
                    if q[1].pos[0] - q[0].pos[0] >= width - 1. {
                        for v in q {
                            v.color[3] *= 0.25;
                        }
                    }
                }
            } else if self.style.is_some() && tex == ScreenTexture::FontAscii {
                for v in &mut draw.vertices {
                    if v.color == BUTTON_TEXT_HOVERED {
                        v.color = [1.; 4];
                    }
                }
            }
            if index < caps
                && let Some((top, bottom)) = bounds
            {
                clip_quads_y(&mut draw, 0, top as f32 * gui_scale, bottom as f32 * gui_scale);
            }
            output.push(tex, draw);
        }
        self.hover.truncate(slot);
        for (tex, draw) in &mut output.batches {
            if !self.light_buttons.is_empty()
                && matches!(
                    tex,
                    ScreenTexture::FontAscii | ScreenTexture::FontUnicode04 | ScreenTexture::FontUnicodePage(_)
                    | ScreenTexture::DynamicUiIcon(crate::modern_font::PINNED_MODERN_FONT_ATLAS_KEY)
                )
            {
                for q in draw.vertices.chunks_exact_mut(4) {
                    let cx = (q[0].pos[0] + q[2].pos[0]) * 0.5;
                    let cy = (q[0].pos[1] + q[2].pos[1]) * 0.5;
                    if self
                        .light_buttons
                        .iter()
                        .any(|&[x, y, w, h]| cx >= x && cx < x + w && cy >= y && cy < y + h)
                    {
                        for v in q {
                            v.color = if v.color[0] < 0.32 {
                                [0.; 4]
                            } else {
                                [0.055, 0.06, 0.09, v.color[3]]
                            };
                        }
                    }
                }
            }
            for vertex in &mut draw.vertices {
                for i in 0..2 {
                    vertex.pos[i] = vertex.pos[i] * view.fit + view.offset[i];
                }
                vertex.color[3] *= fade;
            }
        }
        output.batches.insert(0, (ScreenTexture::Solid, backdrop));
        *batches = output;
        (open * 7.).round() as u32
    }

    // GuiWidgets uses a full button sprite or two adjoining end caps. Keep
    // unrelated sprites (e.g. the difficulty lock) as textured quads.
    fn widgets(
        &mut self,
        source: UiDrawList,
        gui_scale: f32,
        mouse: [f32; 2],
        style: ButtonStyle,
        dt: f32,
        slot: &mut usize,
    ) -> UiDrawList {
        // The shared vanilla builders emit buttons as either one atlas quad or
        // two end caps. Consume the pair and optional thumb as one control.
        // Leave non-button sprites (e.g. the difficulty lock) untouched.
        let mut d = UiDrawList::new();
        let quads = source.vertices.as_chunks::<4>().0;
        let mut i = 0;
        while i < quads.len() {
            let q = &quads[i];
            let [x, y] = q[0].pos;
            let [u, v] = q[0].uv;
            let mut end = q[2];
            i += 1;
            let button = u == 0.
                && [UV_BUTTON_NORMAL[1], UV_BUTTON_DISABLED[1], UV_BUTTON_HOVERED[1]].contains(&v)
                && end.uv[1] - v == 20. / 256.;
            if !button {
                d.push_textured_rect(
                    x,
                    y,
                    end.pos[0] - x,
                    end.pos[1] - y,
                    [u, v, end.uv[0], end.uv[1]],
                    q[0].color,
                );
                continue;
            }
            if end.uv[0] != UV_BUTTON_NORMAL[2]
                && let Some(next) = quads.get(i)
                && next[0].pos == [end.pos[0], y]
                && next[0].uv[1] == v
                && next[2].uv[0] == UV_BUTTON_NORMAL[2]
            {
                end = next[2];
                i += 1;
            }
            let (w, h) = (end.pos[0] - x, end.pos[1] - y);
            let slider = v == UV_BUTTON_DISABLED[1]
                && quads.get(i..i + 2).is_some_and(|pair| {
                    pair[0][0].uv == [0., UV_BUTTON_NORMAL[1]]
                        && pair[0][0].pos[1] == y
                        && pair[0][1].uv[0] == 4. / 256.
                        && pair[1][0].uv[0] == 196. / 256.
                });
            let knob = if slider {
                let k = quads[i][0].pos[0] + 4. * gui_scale;
                i += 2;
                Some(k)
            } else {
                None
            };
            let disabled = v == UV_BUTTON_DISABLED[1] && !slider;
            let hot = v == UV_BUTTON_HOVERED[1]
                || (slider && mouse[0] >= x && mouse[0] < x + w && mouse[1] >= y && mouse[1] < y + h);
            if self.hover.len() <= *slot {
                self.hover.push(0.);
            }
            let value = &mut self.hover[*slot];
            *value += (f32::from(hot) - *value) * (1. - (-dt * 21.).exp());
            let t = *value;
            *slot += 1;
            if style.dark_text() {
                self.light_buttons.push([x, y, w, h]);
            }
            custom_button(&mut d, [x, y, w, h], gui_scale, style, t, disabled, knob);
        }
        d
    }
}

pub(crate) fn custom_button(
    d: &mut UiDrawList,
    [x, y, w, h]: [f32; 4],
    gui_scale: f32,
    style: ButtonStyle,
    t: f32,
    disabled: bool,
    knob: Option<f32>,
) {
    let border = (gui_scale * 0.65).round().max(1.);
    let [r, g, b, _] = style.accent;
    let [fr, fg, fb, a] = style.fill;
    let tint = if disabled { 0.80 } else { 1. };
    let bg = [
        (fr * tint + r * t * 0.15).min(1.),
        (fg * tint + g * t * 0.15).min(1.),
        (fb * tint + b * t * 0.15).min(1.),
        a,
    ];
    if style.modern {
        let radius = (4.8 * gui_scale).min(h * 0.5).min(w * 0.5);
        let mut fill = bg;
        for channel in &mut fill[..3] {
            *channel = (*channel + 0.072 * t).min(1.);
        }
        let edge = if disabled {
            [0.81, 0.85, 1., 0.10]
        } else {
            [0.79 + (r - 0.79) * t * 0.5, 0.84 + (g - 0.84) * t * 0.5, 0.99 + (b - 0.99) * t * 0.5, 0.24 + 0.58 * t]
        };
        if style.glass {
            // Keep the palette hue on the entire rim, including idle and disabled controls.
            fill[3] = if disabled { a * 0.85 } else { (a + 0.14 * t).min(1.) };
            let mut rim = style.accent;
            rim[3] = if disabled { 0.19 } else { 0.46 + 0.43 * t };
            d.push_glass([x, y, w, h], radius, fill, rim);
        } else {
            d.push_rounded_rect(x, y, w, h, radius, fill);
            d.push_rounded_border(x, y, w, h, radius, false, edge);
        }
        if let Some(cx) = knob {
            let cy = y + h - 2.8 * gui_scale;
            let inset = 5. * gui_scale;
            let cx = cx.clamp(x + inset, x + w - inset);
            d.push_rounded_rect(x + inset, cy, w - inset * 2., gui_scale, gui_scale * 0.5, [0.86, 0.90, 1., 0.25]);
            if cx > x + inset {
                d.push_rect(x + inset, cy, cx - x - inset, gui_scale, [r, g, b, 1.]);
            }
            d.push_circle(cx, cy + gui_scale * 0.5, 1.65 * gui_scale, [0.97, 0.98, 1., 1.]);
        }
        return;
    }
    d.push_rect(x, y, w, h, bg);
    let edge = if disabled {
        [0.85, 0.9, 1., 0.12]
    } else {
        [
            0.77 + (r - 0.77) * t,
            0.83 + (g - 0.83) * t,
            0.94 + (b - 0.94) * t,
            0.30 + 0.67 * t,
        ]
    };
    d.push_border(x, y, w, h, border, edge);
    if let Some(cx) = knob {
        let cy = y + h - 3. * gui_scale;
        d.push_rect(x + 4. * gui_scale, cy, w - 8. * gui_scale, gui_scale, [0.85, 0.88, 1., 0.19]);
        d.push_rect(x + 4. * gui_scale, cy, cx - x - 4. * gui_scale, gui_scale, [r, g, b, 0.94]);
        d.push_rect(cx - 1.5 * gui_scale, cy - gui_scale, 3. * gui_scale, 3. * gui_scale, [0.95, 0.96, 1., 1.]);
    } else if t > 0.01 {
        d.push_rect(x, y, 2. * gui_scale, h, [r, g, b, t]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::{OptionsAction, OptionsDifficultyMode, build_options_menu_ex, options_click_at_ex};

    #[test]
    fn custom_button_opacity_applies_to_hover_and_disabled_fill() {
        for a in [0., 0.4, 1.] {
            for (hover, disabled) in [(0., false), (1., false), (0., true)] {
                let mut d = UiDrawList::default();
                let style = ButtonStyle {
                    modern: false,
                    glass: false,
                    accent: [0.5; 4],
                    fill: [0.8, 0.9, 1., a],
                };
                custom_button(&mut d, [0., 0., 200., 20.], 1., style, hover, disabled, None);
                assert!(d.vertices[..4].iter().all(|v| v.color[3] == a));
            }
        }
    }

    #[test]
    fn pack_widgets_survive_menu_transparency_by_default() {
        let v = View::new(Page::Options, ScaledResolution::new(1280, 720, 2, false), [0.; 2]);
        let make = || build_options_menu_ex(v.res, &Default::default(), 0., 0., OptionsDifficultyMode::Hidden);
        let sprites = |b: &ScreenDrawBatches| {
            b.batches
                .iter()
                .filter(|(t, _)| *t == ScreenTexture::GuiWidgets)
                .flat_map(|(_, draw)| draw.vertices.iter().map(|vertex| vertex.uv))
                .collect::<Vec<_>>()
        };
        let mut motion = Motion::default();
        let mut b = make();
        let original = sprites(&b);
        assert!(!original.is_empty());
        motion.paint(v, 0., [1.; 4], &mut b);
        assert_eq!(sprites(&b), original);
        motion.style = Some(ButtonStyle {
            modern: false,
            glass: false,
            accent: [1.; 4],
            fill: [0.1; 4],
        });
        let mut custom = make();
        motion.paint(v, 1., [1.; 4], &mut custom);
        assert_ne!(sprites(&custom), original);
    }

    #[test]
    fn options_and_video_share_the_resolved_gui_scale() {
        for (w, h) in [
            (2560, 1385),
            (1920, 1200),
            (1920, 1080),
            (1280, 720),
            (965, 725),
            (640, 480),
            (300, 180),
        ] {
            for setting in 0..=3 {
                for unicode in [false, true] {
                    let screen = ScaledResolution::new(w, h, setting, unicode);
                    let options = View::new(Page::Options, screen, [0.; 2]);
                    let video = View::new(Page::Video, screen, [0.; 2]);
                    assert_eq!(options.res.scale_factor, screen.scale_factor);
                    assert_eq!(video.res.scale_factor, screen.scale_factor);
                    assert_eq!(options.fit, video.fit);
                    if w >= 320 && h >= 240 {
                        assert_eq!(options.fit, 1., "{w}x{h} at GUI scale {setting}");
                    }
                }
            }
        }
    }

    #[test]
    fn centered_clicks_follow_the_viewport() {
        for (w, h, scale) in [
            (640, 480, 2),
            (854, 480, 0),
            (1280, 720, 2),
            (2560, 1385, 2),
            (2559, 1384, 2),
            (1920, 1080, 0),
            (305, 170, 1),
        ] {
            let screen = ScaledResolution::new(w, h, scale, false);
            let origin = View::new(Page::Options, screen, [0.; 2]);
            let factor = origin.fit * origin.res.scale_factor as f32;
            let top = options_title_y(origin.res) as f32;
            let (_, done, _, height) = options_control_rect(origin.res, OptionsControl::DoneButton);
            let above = origin.offset[1] + top * factor;
            let below = h as f32 - (origin.offset[1] + (done + height) as f32 * factor);
            assert!((above - below).abs() <= 1.001, "{w}x{h}: {above} vs {below}");
            for (control, action) in [
                (OptionsControl::VideoSettingsButton, OptionsAction::OpenVideoSettings),
                (OptionsControl::DoneButton, OptionsAction::Done),
            ] {
                let (x, y, bw, bh) = options_control_rect(origin.res, control);
                let v = View::new(
                    Page::Options,
                    screen,
                    [
                        origin.offset[0] + (x + bw / 2) as f32 * factor,
                        origin.offset[1] + (y + bh / 2) as f32 * factor,
                    ],
                );
                assert_eq!(
                    options_click_at_ex(
                        v.res,
                        &Default::default(),
                        v.mouse[0],
                        v.mouse[1],
                        OptionsDifficultyMode::Hidden
                    ),
                    Some(action)
                );
            }
            assert_eq!(
                options_click_at_ex(
                    origin.res,
                    &Default::default(),
                    origin.mouse[0],
                    origin.mouse[1],
                    OptionsDifficultyMode::Hidden
                ),
                None
            );
        }
    }

    #[test]
    fn settings_and_pause_keep_their_centers_on_resize() {
        use crate::{extra_menus as extra, menus, screens, settings_screens as settings};
        for (w, h) in [
            (640, 480),
            (1022, 538),
            (1280, 720),
            (1365, 767),
            (1920, 1080),
            (2559, 1385),
            (3440, 1440),
        ] {
            for scale in [0, 1, 2, 3] {
                let screen = ScaledResolution::new(w, h, scale, false);
                let unit = screen.scale_factor as f32;
                let top = menus::main_menu_button_rect(screen, menus::MainMenuAction::Singleplayer).1;
                let (_, y, _, bh) = menus::main_menu_button_rect(screen, menus::MainMenuAction::Quit);
                assert!(((top + y + bh) as f32 * unit - h as f32).abs() <= unit);
                let top = screens::pause_button_rect(screen, screens::PauseAction::BackToGame).1;
                let (_, y, _, bh) = screens::pause_button_rect(screen, screens::PauseAction::Disconnect);
                assert!(((top + y + bh) as f32 * unit - h as f32).abs() <= unit);
                for page in [Page::Skin, Page::Chat, Page::Sounds, Page::Controls, Page::Video] {
                    let view = View::new(page, screen, [0.; 2]);
                    let r = view.res;
                    let (first, last) = match page {
                        Page::Skin => (
                            extra::skin_part_rect(r, extra::SkinPart::Cape),
                            extra::skin_done_rect(r),
                        ),
                        Page::Chat => (
                            extra::chat_option_rect(r, extra::ChatOptionControl::Visibility),
                            extra::chat_options_done_rect(r),
                        ),
                        Page::Sounds => (
                            settings::sound_slider_rect(r, settings::SoundCategory::Master),
                            settings::sounds_done_button_rect(r),
                        ),
                        Page::Controls => (
                            settings::controls_top_option_rect(r, settings::ControlsTopOption::InvertMouse),
                            settings::controls_done_button_rect(r),
                        ),
                        Page::Video => (
                            settings::video_option_rect(r, settings::VideoOption::Graphics),
                            settings::video_done_button_rect(r),
                        ),
                        _ => unreachable!(),
                    };
                    let factor = unit * view.fit;
                    let top = view.offset[1] + first.1 as f32 * factor;
                    let bottom = h as f32 - view.offset[1] - (last.1 + last.3) as f32 * factor;
                    assert!(
                        top > 0. && bottom > 0. && (top - bottom).abs() <= unit + 0.001,
                        "{page:?} {w}x{h} scale {scale}: {top} vs {bottom}"
                    );
                    let mouse = [
                        view.offset[0] + (last.0 + last.2 / 2) as f32 * factor,
                        view.offset[1] + (last.1 + last.3 / 2) as f32 * factor,
                    ];
                    let local = View::new(page, screen, mouse).mouse;
                    assert!((local[0] - (last.0 + last.2 / 2) as f32 * unit).abs() < 0.01);
                    assert!((local[1] - (last.1 + last.3 / 2) as f32 * unit).abs() < 0.01);
                }
            }
        }
    }

    #[test]
    fn video_grid_and_footer_fit_and_receive_clicks_without_scrolling() {
        use crate::settings_screens::{
            VIDEO_OPTIONS, VideoSettingsValues, video_aa_button_rect, video_done_button_rect, video_option_rect,
            video_settings_click_at, video_shaders_button_rect,
        };
        let vals = VideoSettingsValues::default();
        for (w, h, scale) in [
            (300, 180, 1),
            (640, 480, 2),
            (1022, 538, 2),
            (1280, 720, 0),
            (1365, 767, 3),
            (2560, 1440, 2),
        ] {
            let screen = ScaledResolution::new(w, h, scale, false);
            let view = View::new(Page::Video, screen, [0.; 2]);
            let res = view.res;
            let unit = res.scale_factor as f32 * view.fit;
            let mut rects = VIDEO_OPTIONS.map(|opt| video_option_rect(res, opt)).to_vec();
            rects.extend([
                video_aa_button_rect(res),
                video_done_button_rect(res),
                video_shaders_button_rect(res),
            ]);
            for (i, &(x, y, width, height)) in rects.iter().enumerate() {
                let left = view.offset[0] + x as f32 * unit;
                let top = view.offset[1] + y as f32 * unit;
                assert!(left >= 0. && top >= 0.);
                assert!(left + width as f32 * unit <= w as f32 && top + height as f32 * unit <= h as f32);
                for &(bx, by, bw, bh) in &rects[..i] {
                    assert!(x + width <= bx || bx + bw <= x || y + height <= by || by + bh <= y);
                }
                let cursor = [left + width as f32 * unit * 0.5, top + height as f32 * unit * 0.5];
                let [mx, my] = View::new(Page::Video, screen, cursor).mouse;
                assert!(video_settings_click_at(res, &vals, mx, my).is_some());
            }
        }
    }

    #[test]
    fn fade_covers_only_one_entry_and_removes_dirt() {
        let mut motion = Motion::default();
        let screen = ScaledResolution::new(1280, 720, 2, false);
        let mut v = View::new(Page::Options, screen, [0.; 2]);
        let mut b = build_options_menu_ex(v.res, &Default::default(), 0., 0., OptionsDifficultyMode::Hidden);
        assert_eq!(motion.paint(v, 1., [1.; 4], &mut b), 0);
        assert!(
            b.batches
                .iter()
                .all(|(t, d)| *t != ScreenTexture::OptionsBackground && d.vertices.iter().all(|v| v.color[3] == 0.))
        );
        assert_eq!(motion.paint(v, 1.2, [1.; 4], &mut Default::default()), 7);
        v.page = Page::Video;
        assert_eq!(motion.paint(v, 1.3, [1.; 4], &mut Default::default()), 7);
        motion.leave();
        assert_eq!(motion.paint(v, 2., [1.; 4], &mut Default::default()), 0);
    }
}
