//! Video Settings (`GuiVideoSettings.java` + `GuiOptionsRowList.java`)

use super::{
    FRAMERATE_MAX, FRAMERATE_MIN, FRAMERATE_STEP, MIPMAP_MAX, MIPMAP_MIN, RENDER_DISTANCE_MAX, RENDER_DISTANCE_MIN,
    SettingsTextLists, slider_ratio_at,
};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_scrolled_background;
use crate::components::buttons::{
    button_text_color, button_uv, clamp_unit_ratio, on_off_label, push_vanilla_button_bg, push_vanilla_slider,
};
use crate::components::text::{push_centered_button_label, push_centered_title_screen};
use crate::i18n_bridge::{tr, tr_fmt};
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{BUTTON_HEIGHT, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

/// Exact 16 vanilla 1.8.9 video options in `GuiVideoSettings.videoOptions` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VideoOption {
    Graphics,
    RenderDistance,
    AmbientOcclusion,
    FramerateLimit,
    Anaglyph,
    ViewBobbing,
    GuiScale,
    Gamma,
    RenderClouds,
    Particles,
    UseFullscreen,
    EnableVsync,
    MipmapLevels,
    BlockAlternatives,
    UseVbo,
    EntityShadows,
}

/// All 16 vanilla 1.8.9 `GuiVideoSettings.videoOptions` entries in canonical 2-column order.
pub const VIDEO_OPTIONS: [VideoOption; 16] = [
    VideoOption::Graphics,
    VideoOption::RenderDistance,
    VideoOption::AmbientOcclusion,
    VideoOption::FramerateLimit,
    VideoOption::Anaglyph,
    VideoOption::ViewBobbing,
    VideoOption::GuiScale,
    VideoOption::Gamma,
    VideoOption::RenderClouds,
    VideoOption::Particles,
    VideoOption::UseFullscreen,
    VideoOption::EnableVsync,
    VideoOption::MipmapLevels,
    VideoOption::BlockAlternatives,
    VideoOption::UseVbo,
    VideoOption::EntityShadows,
];

impl VideoOption {
    /// Returns `true` if this option renders as a `GuiOptionSlider`.
    #[inline]
    pub const fn is_slider(self) -> bool {
        matches!(
            self,
            Self::RenderDistance | Self::FramerateLimit | Self::Gamma | Self::MipmapLevels
        )
    }
}

/// Live values displayed and edited by the vanilla 1.8.9 Video Settings screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoSettingsValues {
    /// Graphics quality (`true` = Fancy, `false` = Fast; vanilla default `true`).
    pub fancy_graphics: bool,
    /// Render distance in chunks (`2..=32`, vanilla 64-bit default `12`).
    pub render_distance: u8,
    /// Smooth lighting (`0` = OFF, `1` = Minimum, `2` = Maximum; vanilla default `2`).
    pub ambient_occlusion: u8,
    /// Max framerate (`10..=260` in steps of `10`; `260` = Unlimited; vanilla default `120`).
    pub max_framerate: u16,
    /// 3D Anaglyph rendering enabled (vanilla default `false`).
    pub anaglyph: bool,
    /// View bobbing enabled (vanilla default `true`).
    pub view_bobbing: bool,
    /// GUI scale (`0` = Auto, `1` = Small, `2` = Normal, `3` = Large; vanilla default `0`).
    pub gui_scale: u8,
    /// Brightness / gamma (`0.0` = Moody .. `1.0` = Bright; vanilla default `0.0`).
    pub gamma: f32,
    /// Clouds (`0` = OFF, `1` = Fast, `2` = Fancy; vanilla default `2`).
    pub clouds: u8,
    /// Particles (`0` = All, `1` = Decreased, `2` = Minimal; vanilla default `0`).
    pub particles: u8,
    /// Fullscreen enabled (vanilla default `false`).
    pub fullscreen: bool,
    /// VSync enabled (vanilla default `true`).
    pub enable_vsync: bool,
    /// Mipmap levels (`0` = OFF, `1..=4`; vanilla default `4`).
    pub mipmap_levels: u8,
    /// Alternate blocks enabled (vanilla default `true`).
    pub block_alternatives: bool,
    /// Use VBOs enabled (vanilla default `false`).
    pub use_vbo: bool,
    /// Entity shadows enabled (vanilla default `true`).
    pub entity_shadows: bool,
    /// Optional World-Only FXAA 3.11 anti-aliasing when Shaders are OFF (default `false` for max FPS).
    pub anti_aliasing: bool,
}

impl Default for VideoSettingsValues {
    fn default() -> Self {
        Self {
            fancy_graphics: true,
            render_distance: 12,
            ambient_occlusion: 2,
            max_framerate: 120,
            anaglyph: false,
            view_bobbing: true,
            gui_scale: 0,
            gamma: 0.0,
            clouds: 2,
            particles: 0,
            fullscreen: false,
            enable_vsync: true,
            mipmap_levels: 4,
            block_alternatives: true,
            use_vbo: false,
            entity_shadows: true,
            anti_aliasing: false,
        }
    }
}

/// Interactive action emitted when clicking or dragging on the Video Settings screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VideoSettingsAction {
    ToggleGraphics(bool),
    SetRenderDistance(u8),
    CycleAmbientOcclusion(u8),
    SetMaxFramerate(u16),
    ToggleAnaglyph(bool),
    ToggleViewBobbing(bool),
    CycleGuiScale(u8),
    SetGamma(f32),
    CycleClouds(u8),
    CycleParticles(u8),
    ToggleFullscreen(bool),
    ToggleVsync(bool),
    SetMipmapLevels(u8),
    ToggleBlockAlternatives(bool),
    ToggleUseVbo(bool),
    ToggleEntityShadows(bool),
    ToggleAntiAliasing(bool),
    OpenShaders,
    Done,
}

impl VideoSettingsValues {
    /// Applies a [`VideoSettingsAction`] directly to `self`. Returns `true` on `Done`.
    pub fn apply(&mut self, action: VideoSettingsAction) -> bool {
        match action {
            VideoSettingsAction::ToggleGraphics(v) => {
                self.fancy_graphics = v;
                false
            }
            VideoSettingsAction::SetRenderDistance(chunks) => {
                self.render_distance = chunks.clamp(RENDER_DISTANCE_MIN, RENDER_DISTANCE_MAX);
                false
            }
            VideoSettingsAction::CycleAmbientOcclusion(ao) => {
                self.ambient_occlusion = ao % 3;
                false
            }
            VideoSettingsAction::SetMaxFramerate(fps) => {
                self.max_framerate = snap_framerate(fps);
                false
            }
            VideoSettingsAction::ToggleAnaglyph(v) => {
                self.anaglyph = v;
                false
            }
            VideoSettingsAction::ToggleViewBobbing(v) => {
                self.view_bobbing = v;
                false
            }
            VideoSettingsAction::CycleGuiScale(scale) => {
                self.gui_scale = scale % 4;
                false
            }
            VideoSettingsAction::SetGamma(gamma) => {
                if gamma.is_finite() {
                    self.gamma = gamma.clamp(0.0, 1.0);
                }
                false
            }
            VideoSettingsAction::CycleClouds(clouds) => {
                self.clouds = clouds % 3;
                false
            }
            VideoSettingsAction::CycleParticles(particles) => {
                self.particles = particles % 3;
                false
            }
            VideoSettingsAction::ToggleFullscreen(v) => {
                self.fullscreen = v;
                false
            }
            VideoSettingsAction::ToggleVsync(v) => {
                self.enable_vsync = v;
                false
            }
            VideoSettingsAction::SetMipmapLevels(levels) => {
                self.mipmap_levels = levels.clamp(MIPMAP_MIN, MIPMAP_MAX);
                false
            }
            VideoSettingsAction::ToggleBlockAlternatives(v) => {
                self.block_alternatives = v;
                false
            }
            VideoSettingsAction::ToggleUseVbo(v) => {
                self.use_vbo = v;
                false
            }
            VideoSettingsAction::ToggleEntityShadows(v) => {
                self.entity_shadows = v;
                false
            }
            VideoSettingsAction::ToggleAntiAliasing(v) => {
                self.anti_aliasing = v;
                false
            }
            VideoSettingsAction::OpenShaders => false,
            VideoSettingsAction::Done => true,
        }
    }
}

/// Snaps a framerate value to vanilla's `10..=260` step-10 grid (`260` = Unlimited).
#[inline]
pub const fn snap_framerate(fps: u16) -> u16 {
    if fps <= FRAMERATE_MIN {
        return FRAMERATE_MIN;
    }
    if fps >= FRAMERATE_MAX {
        return FRAMERATE_MAX;
    }
    let rounded = ((fps + FRAMERATE_STEP / 2) / FRAMERATE_STEP) * FRAMERATE_STEP;
    if rounded < FRAMERATE_MIN {
        FRAMERATE_MIN
    } else if rounded > FRAMERATE_MAX {
        FRAMERATE_MAX
    } else {
        rounded
    }
}

/// Normalized slider ratio `0.0..=1.0` for Render Distance (`2..=32` chunks).
#[inline]
pub fn video_render_distance_to_ratio(chunks: u8) -> f32 {
    let c = chunks.clamp(RENDER_DISTANCE_MIN, RENDER_DISTANCE_MAX);
    ((c - RENDER_DISTANCE_MIN) as f32) / ((RENDER_DISTANCE_MAX - RENDER_DISTANCE_MIN) as f32)
}

/// Denormalizes slider ratio `0.0..=1.0` to Render Distance (`2..=32` chunks).
#[inline]
pub fn ratio_to_video_render_distance(ratio: f32) -> u8 {
    let r = clamp_unit_ratio(ratio);
    let span = (RENDER_DISTANCE_MAX - RENDER_DISTANCE_MIN) as f32;
    ((RENDER_DISTANCE_MIN as f32) + r * span)
        .round()
        .clamp(RENDER_DISTANCE_MIN as f32, RENDER_DISTANCE_MAX as f32) as u8
}

/// Normalized slider ratio `0.0..=1.0` for Max Framerate (`10..=260`, step `10`).
#[inline]
pub fn framerate_to_ratio(fps: u16) -> f32 {
    let snapped = snap_framerate(fps);
    ((snapped - FRAMERATE_MIN) as f32) / ((FRAMERATE_MAX - FRAMERATE_MIN) as f32)
}

/// Denormalizes slider ratio `0.0..=1.0` to Max Framerate (`10..=260`, step `10`; `260` = Unlimited).
#[inline]
pub fn ratio_to_framerate(ratio: f32) -> u16 {
    let r = clamp_unit_ratio(ratio);
    let raw = (FRAMERATE_MIN as f32) + r * ((FRAMERATE_MAX - FRAMERATE_MIN) as f32);
    let stepped = ((raw / (FRAMERATE_STEP as f32)).round() as u16).saturating_mul(FRAMERATE_STEP);
    stepped.clamp(FRAMERATE_MIN, FRAMERATE_MAX)
}

/// Normalized slider ratio `0.0..=1.0` for Mipmap Levels (`0..=4`).
#[inline]
pub fn mipmap_to_ratio(levels: u8) -> f32 {
    let c = levels.clamp(MIPMAP_MIN, MIPMAP_MAX);
    (c as f32) / (MIPMAP_MAX as f32)
}

/// Denormalizes slider ratio `0.0..=1.0` to Mipmap Levels (`0..=4`).
#[inline]
pub fn ratio_to_mipmap(ratio: f32) -> u8 {
    let r = clamp_unit_ratio(ratio);
    (r * (MIPMAP_MAX as f32))
        .round()
        .clamp(MIPMAP_MIN as f32, MIPMAP_MAX as f32) as u8
}

/// The video page fits the minimum 320 x 240 GUI. Keep button sprites at their
/// native height and spend any extra space on margins and row spacing.
struct VideoLayout {
    left: i32,
    top: i32,
    column: i32,
    stride: i32,
    footer: i32,
    title: i32,
}

impl VideoLayout {
    const GAP: i32 = 8;
    const ROWS: i32 = VIDEO_OPTIONS.len().div_ceil(2) as i32;

    fn new(res: ScaledResolution) -> Self {
        let gui_width = res.scaled_width as i32;
        let gui_height = res.scaled_height as i32;
        let column = ((gui_width - 20) / 2).clamp(150, 168);
        let left = gui_width / 2 - column - Self::GAP / 2;
        let height = gui_height.clamp(240, 272);
        let margin = (gui_height - height) / 2;
        // Reserve a title margin on both sides so the rows and footer stay centered.
        let stride = ((height - 2 * BUTTON_HEIGHT - 12 - 34) / (Self::ROWS - 1)).clamp(22, 26);
        let grid = (Self::ROWS - 1) * stride + BUTTON_HEIGHT;
        let top = margin + (height - grid - BUTTON_HEIGHT - 12) / 2;
        let footer = top + grid + 12;
        let title = margin + (top - margin - 8) / 2;
        Self { left, top, column, stride, footer, title }
    }

    fn width(&self) -> i32 {
        self.column * 2 + Self::GAP
    }

    fn option(&self, index: usize) -> (i32, i32, i32, i32) {
        let x = self.left + (index as i32 % 2) * (self.column + Self::GAP);
        let y = self.top + (index as i32 / 2) * self.stride;
        (x, y, self.column, BUTTON_HEIGHT)
    }

    fn footer_button(&self, index: usize) -> (i32, i32, i32, i32) {
        let side = (self.width() - 2 * Self::GAP) * 3 / 10;
        let (offset, width) = match index {
            0 => (0, side),
            1 => (side + Self::GAP, self.width() - 2 * (side + Self::GAP)),
            _ => (self.width() - side, side),
        };
        (self.left + offset, self.footer, width, BUTTON_HEIGHT)
    }
}

pub fn video_option_rect(res: ScaledResolution, option: VideoOption) -> (i32, i32, i32, i32) {
    let index = VIDEO_OPTIONS.iter().position(|&o| o == option).unwrap();
    VideoLayout::new(res).option(index)
}

pub fn video_done_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    VideoLayout::new(res).footer_button(1)
}

pub fn video_shaders_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    VideoLayout::new(res).footer_button(2)
}

pub fn video_aa_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    VideoLayout::new(res).footer_button(0)
}

/// Formats the exact vanilla 1.8.9 localized display label for a [`VideoOption`].
pub fn format_video_option_label(option: VideoOption, vals: &VideoSettingsValues) -> String {
    match option {
        VideoOption::Graphics => {
            let prefix = tr("options.graphics", "Graphics");
            let val = if vals.fancy_graphics {
                tr("options.graphics.fancy", "Fancy")
            } else {
                tr("options.graphics.fast", "Fast")
            };
            format!("{prefix}: {val}")
        }
        VideoOption::RenderDistance => {
            let chunks = vals
                .render_distance
                .clamp(RENDER_DISTANCE_MIN, RENDER_DISTANCE_MAX);
            let prefix = tr("options.renderDistance", "Render Distance");
            let chunks_s = chunks.to_string();
            let val = tr_fmt("options.chunks", "%s chunks", &[&chunks_s]);
            format!("{prefix}: {val}")
        }
        VideoOption::AmbientOcclusion => {
            let prefix = tr("options.ao", "Smooth Lighting");
            let val = match vals.ambient_occlusion % 3 {
                0 => tr("options.ao.off", "OFF"),
                1 => tr("options.ao.min", "Minimum"),
                _ => tr("options.ao.max", "Maximum"),
            };
            format!("{prefix}: {val}")
        }
        VideoOption::FramerateLimit => {
            let prefix = tr("options.framerateLimit", "Max Framerate");
            let fps = snap_framerate(vals.max_framerate);
            if fps >= FRAMERATE_MAX {
                format!("{prefix}: {}", tr("options.framerateLimit.max", "Unlimited"))
            } else {
                let fps_s = fps.to_string();
                let val = tr_fmt("options.framerate", "%s fps", &[&fps_s]);
                format!("{prefix}: {val}")
            }
        }
        VideoOption::Anaglyph => {
            let prefix = tr("options.anaglyph", "3D Anaglyph");
            on_off_label(&prefix, vals.anaglyph)
        }
        VideoOption::ViewBobbing => {
            let prefix = tr("options.viewBobbing", "View Bobbing");
            on_off_label(&prefix, vals.view_bobbing)
        }
        VideoOption::GuiScale => {
            let prefix = tr("options.guiScale", "GUI Scale");
            let val = match vals.gui_scale % 4 {
                0 => tr("options.guiScale.auto", "Auto"),
                1 => tr("options.guiScale.small", "Small"),
                2 => tr("options.guiScale.normal", "Normal"),
                _ => tr("options.guiScale.large", "Large"),
            };
            format!("{prefix}: {val}")
        }
        VideoOption::Gamma => {
            let prefix = tr("options.gamma", "Brightness");
            let g = clamp_unit_ratio(vals.gamma);
            if g <= 0.0001 {
                format!("{prefix}: {}", tr("options.gamma.min", "Moody"))
            } else if g >= 0.9999 {
                format!("{prefix}: {}", tr("options.gamma.max", "Bright"))
            } else {
                let pct = (g * 100.0).round() as i32;
                format!("{prefix}: +{pct}%")
            }
        }
        VideoOption::RenderClouds => {
            let prefix = tr("options.renderClouds", "Clouds");
            let val = match vals.clouds % 3 {
                0 => tr("options.off", "OFF"),
                1 => tr("options.clouds.fast", "Fast"),
                _ => tr("options.clouds.fancy", "Fancy"),
            };
            format!("{prefix}: {val}")
        }
        VideoOption::Particles => {
            let prefix = tr("options.particles", "Particles");
            let val = match vals.particles % 3 {
                0 => tr("options.particles.all", "All"),
                1 => tr("options.particles.decreased", "Decreased"),
                _ => tr("options.particles.minimal", "Minimal"),
            };
            format!("{prefix}: {val}")
        }
        VideoOption::UseFullscreen => {
            let prefix = tr("options.fullscreen", "Fullscreen");
            on_off_label(&prefix, vals.fullscreen)
        }
        VideoOption::EnableVsync => {
            let prefix = tr("options.vsync", "Use VSync");
            on_off_label(&prefix, vals.enable_vsync)
        }
        VideoOption::MipmapLevels => {
            let prefix = tr("options.mipmapLevels", "Mipmap Levels");
            let m = vals.mipmap_levels.clamp(MIPMAP_MIN, MIPMAP_MAX);
            if m == 0 {
                format!("{prefix}: {}", tr("options.off", "OFF"))
            } else {
                format!("{prefix}: {m}")
            }
        }
        VideoOption::BlockAlternatives => {
            let prefix = tr("options.blockAlternatives", "Alternate Blocks");
            on_off_label(&prefix, vals.block_alternatives)
        }
        VideoOption::UseVbo => {
            let prefix = tr("options.vbo", "Use VBOs");
            on_off_label(&prefix, vals.use_vbo)
        }
        VideoOption::EntityShadows => {
            let prefix = tr("options.entityShadows", "Entity Shadows");
            on_off_label(&prefix, vals.entity_shadows)
        }
    }
}

/// Hit-tests the Video Settings screen at display pixel `(mouse_x_px, mouse_y_px)` and computes
/// the resulting [`VideoSettingsAction`].
pub fn video_settings_click_at(
    res: ScaledResolution,
    vals: &VideoSettingsValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<VideoSettingsAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let slider_gui_x = mouse_x_px / (res.scale_factor as f32);

    // Done, FXAA and Shaders share the footer.
    let (dx, dy, dw, dh) = video_done_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, dx, dy, dw, dh) {
        return Some(VideoSettingsAction::Done);
    }
    let (aax, aay, aaw, aah) = video_aa_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, aax, aay, aaw, aah) {
        return Some(VideoSettingsAction::ToggleAntiAliasing(!vals.anti_aliasing));
    }
    let (sx, sy, sw_btn, sh_btn) = video_shaders_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, sx, sy, sw_btn, sh_btn) {
        return Some(VideoSettingsAction::OpenShaders);
    }

    let layout = VideoLayout::new(res);
    for (index, option) in VIDEO_OPTIONS.into_iter().enumerate() {
        let (bx, by, bw, bh) = layout.option(index);
        if !point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            continue;
        }
        return Some(match option {
            VideoOption::Graphics => VideoSettingsAction::ToggleGraphics(!vals.fancy_graphics),
            VideoOption::RenderDistance => {
                let r = slider_ratio_at(slider_gui_x, bx, bw);
                VideoSettingsAction::SetRenderDistance(ratio_to_video_render_distance(r))
            }
            VideoOption::AmbientOcclusion => {
                VideoSettingsAction::CycleAmbientOcclusion((vals.ambient_occlusion + 1) % 3)
            }
            VideoOption::FramerateLimit => {
                let r = slider_ratio_at(slider_gui_x, bx, bw);
                VideoSettingsAction::SetMaxFramerate(ratio_to_framerate(r))
            }
            VideoOption::Anaglyph => VideoSettingsAction::ToggleAnaglyph(!vals.anaglyph),
            VideoOption::ViewBobbing => VideoSettingsAction::ToggleViewBobbing(!vals.view_bobbing),
            VideoOption::GuiScale => {
                VideoSettingsAction::CycleGuiScale((vals.gui_scale.wrapping_add(1)) % 4)
            }
            VideoOption::Gamma => {
                let r = slider_ratio_at(slider_gui_x, bx, bw);
                VideoSettingsAction::SetGamma(r)
            }
            VideoOption::RenderClouds => {
                VideoSettingsAction::CycleClouds((vals.clouds + 1) % 3)
            }
            VideoOption::Particles => {
                VideoSettingsAction::CycleParticles((vals.particles + 1) % 3)
            }
            VideoOption::UseFullscreen => VideoSettingsAction::ToggleFullscreen(!vals.fullscreen),
            VideoOption::EnableVsync => VideoSettingsAction::ToggleVsync(!vals.enable_vsync),
            VideoOption::MipmapLevels => {
                let r = slider_ratio_at(slider_gui_x, bx, bw);
                VideoSettingsAction::SetMipmapLevels(ratio_to_mipmap(r))
            }
            VideoOption::BlockAlternatives => {
                VideoSettingsAction::ToggleBlockAlternatives(!vals.block_alternatives)
            }
            VideoOption::UseVbo => VideoSettingsAction::ToggleUseVbo(!vals.use_vbo),
            VideoOption::EntityShadows => {
                VideoSettingsAction::ToggleEntityShadows(!vals.entity_shadows)
            }
        });
    }
    None
}

/// Continuous drag helper for Video Settings sliders (`RenderDistance`, `FramerateLimit`, `Gamma`,
/// `MipmapLevels`).
///
/// Dragging never toggles discrete buttons or activates Done.
#[cfg(test)]
pub(super) fn video_settings_drag_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<VideoSettingsAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let slider_gui_x = mouse_x_px / (res.scale_factor as f32);

    for option in VIDEO_OPTIONS {
        if !option.is_slider() {
            continue;
        }
        let (bx, by, bw, bh) = video_option_rect(res, option);
        if !point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            continue;
        }
        return video_slider_action_for_x(option, slider_gui_x, bx, bw);
    }
    None
}

/// Computes a continuous drag update for a locked Video Settings slider `option` at horizontal
/// display coordinate `mouse_x_px` (clamped smoothly to `0.0..=1.0` even if dragged past the edges).
pub fn video_slider_drag_value(
    res: ScaledResolution,
    option: VideoOption,
    mouse_x_px: f32,
) -> Option<VideoSettingsAction> {
    if !is_valid_resolution(res) || !mouse_x_px.is_finite() || !option.is_slider() {
        return None;
    }
    let mouse_gui_x = mouse_x_px / (res.scale_factor as f32);
    let (bx, _, bw, _) = video_option_rect(res, option);
    video_slider_action_for_x(option, mouse_gui_x, bx, bw)
}

#[inline]
fn video_slider_action_for_x(
    option: VideoOption,
    mouse_gui_x: f32,
    bx: i32,
    bw: i32,
) -> Option<VideoSettingsAction> {
    let r = slider_ratio_at(mouse_gui_x, bx, bw);
    match option {
        VideoOption::RenderDistance => {
            Some(VideoSettingsAction::SetRenderDistance(ratio_to_video_render_distance(r)))
        }
        VideoOption::FramerateLimit => {
            Some(VideoSettingsAction::SetMaxFramerate(ratio_to_framerate(r)))
        }
        VideoOption::Gamma => Some(VideoSettingsAction::SetGamma(r)),
        VideoOption::MipmapLevels => Some(VideoSettingsAction::SetMipmapLevels(ratio_to_mipmap(r))),
        _ => None,
    }
}

/// Builds all video settings and the footer in one view.
pub fn build_video_settings_screen(
    res: ScaledResolution,
    vals: &VideoSettingsValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let layout = VideoLayout::new(res);
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);
    push_scrolled_background(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        0,
        gui_width,
        gui_height,
        gui_scale,
        false,
        0,
    );

    let mut list_widgets = UiDrawList::new();
    let mut list_text = SettingsTextLists::default();
    for (index, option) in VIDEO_OPTIONS.into_iter().enumerate() {
        let (bx, by, bw, bh) = layout.option(index);
        let hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, bw, bh));
        if option.is_slider() {
            let ratio = match option {
                VideoOption::RenderDistance => video_render_distance_to_ratio(vals.render_distance),
                VideoOption::FramerateLimit => framerate_to_ratio(vals.max_framerate),
                VideoOption::Gamma => clamp_unit_ratio(vals.gamma),
                VideoOption::MipmapLevels => mipmap_to_ratio(vals.mipmap_levels),
                _ => 0.0,
            };
            push_vanilla_slider(&mut list_widgets, bx, by, bw, bh, ratio, gui_scale);
        } else {
            let uv = button_uv(true, hovered);
            push_vanilla_button_bg(&mut list_widgets, bx, by, bw, bh, uv, gui_scale);
        }
        let label = format_video_option_label(option, vals);
        let text_color = button_text_color(true, hovered);
        if crate::options_view::modern_label(&mut list_text.modern, [bx, by, bw, bh], gui_scale, &label, text_color) {
            continue;
        }
        // Long translations must stay inside their column even at the smallest GUI size.
        let label_width = measure_unicode_text(1.0, &label);
        let text_scale = gui_scale * ((bw - 8) as f32 / label_width.max(1.0)).min(1.0);
        let x = (bx as f32 + bw as f32 * 0.5) * gui_scale - label_width * text_scale * 0.5;
        let y = (by as f32 + bh as f32 * 0.5) * gui_scale - 4.0 * text_scale;
        list_text.push_text(x, y, text_scale, &label, text_color, true);
    }

    out.push(ScreenTexture::GuiWidgets, list_widgets);
    list_text.flush_into(&mut out);

    // Keep the footer flush with the grid and frame only the localized heading.
    let title = tr("options.videoTitle", "Video Settings");
    let trim = out.batch_mut(ScreenTexture::Solid);
    let line = [0.80, 0.87, 1.0, 0.30];
    let thickness = (gui_scale * 0.5).round().max(1.0);
    let width = layout.width() as f32;
    let left = layout.left as f32;
    let wing = ((width - measure_unicode_text(1.0, &title)) * 0.5 - 10.0).floor();
    if wing > 0.0 {
        for x in [left, left + width - wing] {
            trim.push_rect(x * gui_scale, (layout.title + 4) as f32 * gui_scale, wing * gui_scale, thickness, line);
        }
    }
    trim.push_rect(left * gui_scale, (layout.footer - 6) as f32 * gui_scale, width * gui_scale, thickness, line);

    let (aax, aay, aaw, aah) = video_aa_button_rect(res);
    let aa_hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, aax, aay, aaw, aah));
    let aa_uv = button_uv(true, aa_hovered);
    let (dx, dy, dw, dh) = video_done_button_rect(res);
    let done_hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, dx, dy, dw, dh));
    let done_uv = button_uv(true, done_hovered);
    let (shx, shy, shw, shh) = video_shaders_button_rect(res);
    let shaders_hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, shx, shy, shw, shh));
    let shaders_uv = button_uv(true, shaders_hovered);
    {
        let wb = out.batch_mut(ScreenTexture::GuiWidgets);
        push_vanilla_button_bg(wb, aax, aay, aaw, aah, aa_uv, gui_scale);
        push_vanilla_button_bg(wb, dx, dy, dw, dh, done_uv, gui_scale);
        push_vanilla_button_bg(wb, shx, shy, shw, shh, shaders_uv, gui_scale);
    }

    let done_label = tr("gui.done", "Done");
    let aa_label = if vals.anti_aliasing { "FXAA: ON" } else { "FXAA: OFF" };
    push_centered_title_screen(&mut out, gui_width, layout.title, &title, gui_scale);
    push_centered_button_label(
        &mut out,
        aax,
        aay,
        aaw,
        aah,
        aa_label,
        button_text_color(true, aa_hovered),
        gui_scale,
    );
    push_centered_button_label(
        &mut out,
        shx,
        shy,
        shw,
        shh,
        "Shaders...",
        button_text_color(true, shaders_hovered),
        gui_scale,
    );
    push_centered_button_label(
        &mut out,
        dx,
        dy,
        dw,
        dh,
        &done_label,
        button_text_color(true, done_hovered),
        gui_scale,
    );

    out.prune_empty();
    out
}
