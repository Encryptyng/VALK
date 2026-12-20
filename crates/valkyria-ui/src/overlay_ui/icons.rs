//! Vector icon primitives and mapping from mods to icons.

use super::canvas::Canvas;
use crate::modern_font::{Symbol, PINNED_MODERN_FONT_ATLAS_KEY};
use crate::screens::ScreenTexture;
use crate::overlay_state::ModId;
use crate::quad::UiDrawList;

#[derive(Clone, Copy, Debug)]
pub(super) enum IconKind {
    Keys,
    Mouse,
    Gauge,
    Pin,
    Signal,
    Clock,
    Run,
    Cross,
    Zoom,
    Sun,
    Eye,
    EyeOff,
    Shield,
    Potion,
    Board,
    Sword,
    Gear,
    Lock,
    Reset,
    Grid,
    Layout,
    User,
    Keyboard,
    Search,
    Close,
    Back,
    Magnet,
    Plus,
}

impl IconKind {
    fn symbol(self) -> Symbol {
        match self {
            Self::Keys => Symbol::Keys,
            Self::Mouse => Symbol::Mouse,
            Self::Gauge => Symbol::Gauge,
            Self::Pin => Symbol::Pin,
            Self::Signal => Symbol::Signal,
            Self::Clock => Symbol::Clock,
            Self::Run => Symbol::Run,
            Self::Cross => Symbol::Cross,
            Self::Zoom => Symbol::Zoom,
            Self::Sun => Symbol::Sun,
            Self::Eye => Symbol::Eye,
            Self::EyeOff => Symbol::EyeOff,
            Self::Shield => Symbol::Shield,
            Self::Potion => Symbol::Potion,
            Self::Board => Symbol::Board,
            Self::Sword => Symbol::Sword,
            Self::Gear => Symbol::Gear,
            Self::Lock => Symbol::Lock,
            Self::Reset => Symbol::Reset,
            Self::Grid => Symbol::Grid,
            Self::Layout => Symbol::Layout,
            Self::User => Symbol::User,
            Self::Keyboard => Symbol::Keyboard,
            Self::Search => Symbol::Search,
            Self::Close => Symbol::Close,
            Self::Back => Symbol::Back,
            Self::Magnet => Symbol::Magnet,
            Self::Plus => Symbol::Plus,
        }
    }
}

pub(super) fn mod_symbol(id: ModId) -> Symbol {
    match id {
        ModId::ItemPhysics => Symbol::ItemPhysics,
        ModId::OldAnimations => Symbol::OldAnimations,
        ModId::BlockHighlight => Symbol::BlockHighlight,
        ModId::DamageTint => Symbol::DamageTint,
        ModId::HurtCam => Symbol::HurtCam,
        ModId::GlintCustomizer => Symbol::GlintCustomizer,
        ModId::LowFire => Symbol::LowFire,
        ModId::FovChanger => Symbol::FovChanger,
        ModId::Particles => Symbol::Particles,
        ModId::TimeChanger => Symbol::TimeChanger,
        ModId::WeatherChanger => Symbol::WeatherChanger,
        ModId::ChatTweaks => Symbol::ChatTweaks,
        ModId::ConfirmDisconnect => Symbol::ConfirmDisconnect,
        ModId::ScrollableTooltips => Symbol::ScrollableTooltips,
        ModId::Exclusive => Symbol::Exclusive,
        ModId::SkinLayers => Symbol::ItemPhysics,
        ModId::WavyCapes => Symbol::WeatherChanger,
        ModId::InventoryHud => Symbol::InventoryHud,
        ModId::PlayerPreview => Symbol::PlayerPreview,
        ModId::GuiBlur => Symbol::GuiBlur,
        ModId::MotionBlur => Symbol::MotionBlur,
        ModId::Skybox => Symbol::Skybox,
        ModId::Viewmodel => Symbol::Viewmodel,
        ModId::ColorCorrection => Symbol::ColorCorrection,
        ModId::Hotbar => Symbol::Hotbar,
        ModId::CameraTweaks => Symbol::CameraTweaks,
        ModId::Nametags => Symbol::Nametags,
        ModId::ItemCounter => Symbol::ItemCounter,
        _ => mod_icon(id).symbol(),
    }
}

/// Keep symbols in the text batch, including partial cards at the scroll boundaries.
pub(super) fn symbol(c: &mut Canvas<'_>, mark: Symbol, cx: f32, cy: f32, size: f32, color: [f32; 4]) {
    let color=c.foreground(color);
    let clip = c.clip_y;
    let list = c.current_list_mut(ScreenTexture::DynamicUiIcon(PINNED_MODERN_FONT_ATLAS_KEY));
    let first = list.quad_count();
    // Match the exact pixel footprint of the small masks, including at 85% scale.
    let size = if (11.0..25.0).contains(&size) {
        (size * 0.5).round().clamp(6., 12.) * 2.
    } else {
        size.round().max(1.)
    };
    list.push_textured_rect((cx - size * 0.5).round(), (cy - size * 0.5).round(), size, size, mark.at_size(size), color);
    if let Some((top, bottom)) = clip {
        super::clip_quads_y(list, first, top, bottom);
    }
}

pub(super) fn mod_icon(id: ModId) -> IconKind {
    match id {
        ModId::Keystrokes => IconKind::Keys,
        ModId::Cps => IconKind::Mouse,
        ModId::Fps => IconKind::Gauge,
        ModId::Coordinates => IconKind::Pin,
        ModId::Ping => IconKind::Signal,
        ModId::Clock => IconKind::Clock,
        ModId::ToggleSprint => IconKind::Run,
        ModId::Crosshair => IconKind::Cross,
        ModId::Zoom => IconKind::Zoom,
        ModId::Fullbright => IconKind::Sun,
        ModId::Freelook => IconKind::Eye,
        ModId::ArmorStatus => IconKind::Shield,
        ModId::PotionEffects => IconKind::Potion,
        ModId::ScoreboardTweaks => IconKind::Board,
        ModId::ReachCombo => IconKind::Sword,
        ModId::LowFire => IconKind::Sun,
        ModId::FovChanger => IconKind::Eye,
        ModId::Particles => IconKind::Plus,
        ModId::TimeChanger => IconKind::Clock,
        ModId::WeatherChanger => IconKind::Sun,
        ModId::ChatTweaks => IconKind::Board,
        ModId::ConfirmDisconnect => IconKind::Lock,
        ModId::ScrollableTooltips => IconKind::Mouse,
        ModId::Exclusive => IconKind::Layout,
        ModId::SkinLayers => IconKind::User,
        ModId::WavyCapes => IconKind::Run,
        ModId::InventoryHud | ModId::ItemCounter => IconKind::Grid,
        ModId::PlayerPreview => IconKind::User,
        ModId::GuiBlur => IconKind::Layout,
        ModId::MotionBlur => IconKind::Run,
        ModId::Skybox => IconKind::Sun,
        ModId::Viewmodel => IconKind::Sword,
        ModId::ColorCorrection => IconKind::Eye,
        ModId::Hotbar => IconKind::Layout,
        ModId::CameraTweaks => IconKind::Zoom,
        ModId::Nametags => IconKind::User,

        ModId::ItemPhysics => IconKind::Magnet,
        ModId::OldAnimations => IconKind::Sword,
        ModId::BlockHighlight => IconKind::Layout,
        ModId::DamageTint => IconKind::Shield,
        ModId::HurtCam => IconKind::Eye,
        ModId::GlintCustomizer => IconKind::Sun,
    }
}

pub(super) fn draw_icon(canvas: &mut Canvas<'_>, kind: IconKind, cx: f32, cy: f32, size: f32, col: [f32; 4]) {
    if canvas.modern_menu && canvas.modern_font.is_some() {
        symbol(canvas, kind.symbol(), cx, cy, size, col);
        return;
    }
    let s = size / 24.0;
    let ox = cx - 12.0 * s;
    let oy = cy - 12.0 * s;
    let t = (1.75 * s).clamp(1.2, 2.6);
    let ln = |d: &mut UiDrawList, x0: f32, y0: f32, x1: f32, y1: f32, thick: f32, cap: f32| {
        d.push_solid_line(ox + x0 * s, oy + y0 * s, ox + x1 * s, oy + y1 * s, thick, cap, col);
    };
    canvas.push_solid(|d| match kind {
        IconKind::Keys => {
            d.push_rounded_border(ox + 9.0 * s, oy + 3.0 * s, 6.0 * s, 6.0 * s, 1.5 * s, false, col);
            d.push_rounded_border(ox + 3.0 * s, oy + 11.0 * s, 6.0 * s, 6.0 * s, 1.5 * s, false, col);
            d.push_rounded_border(ox + 9.0 * s, oy + 11.0 * s, 6.0 * s, 6.0 * s, 1.5 * s, false, col);
            d.push_rounded_border(ox + 15.0 * s, oy + 11.0 * s, 6.0 * s, 6.0 * s, 1.5 * s, false, col);
            ln(d, 5.0, 20.5, 19.0, 20.5, t, 0.5);
        }
        IconKind::Mouse => {
            d.push_rounded_border(ox + 6.0 * s, oy + 3.0 * s, 12.0 * s, 18.0 * s, 6.0 * s, false, col);
            ln(d, 12.0, 3.5, 12.0, 10.0, t, 0.0);
            ln(d, 6.5, 10.0, 17.5, 10.0, t, 0.0);
        }
        IconKind::Gauge => {
            d.push_circle_ring(ox + 12.0 * s, oy + 13.5 * s, 8.0 * s, false, col);
            ln(d, 12.0, 13.5, 16.5, 8.5, t, 0.4);
            d.push_circle(ox + 12.0 * s, oy + 13.5 * s, 1.8 * s, col);
            ln(d, 5.0, 20.5, 19.0, 20.5, t, 0.4);
        }
        IconKind::Pin => {
            d.push_circle_ring(ox + 12.0 * s, oy + 9.5 * s, 6.0 * s, false, col);
            d.push_circle(ox + 12.0 * s, oy + 9.5 * s, 2.0 * s, col);
            ln(d, 7.5, 13.5, 12.0, 21.0, t, 0.3);
            ln(d, 16.5, 13.5, 12.0, 21.0, t, 0.3);
        }
        IconKind::Signal => {
            ln(d, 5.0, 19.0, 5.0, 15.5, t * 1.2, 0.4);
            ln(d, 10.0, 19.0, 10.0, 12.5, t * 1.2, 0.4);
            ln(d, 15.0, 19.0, 15.0, 9.5, t * 1.2, 0.4);
            ln(d, 20.0, 19.0, 20.0, 6.0, t * 1.2, 0.4);
        }
        IconKind::Clock => {
            d.push_circle_ring(ox + 12.0 * s, oy + 12.0 * s, 8.5 * s, false, col);
            ln(d, 12.0, 7.5, 12.0, 12.0, t, 0.3);
            ln(d, 12.0, 12.0, 15.5, 14.0, t, 0.3);
        }
        IconKind::Run => {
            for dx in [0.0, 7.0] {
                ln(d, 5.0 + dx, 6.0, 11.0 + dx, 12.0, t, 0.4);
                ln(d, 11.0 + dx, 12.0, 5.0 + dx, 18.0, t, 0.4);
            }
        }
        IconKind::Cross => {
            d.push_circle_ring(ox + 12.0 * s, oy + 12.0 * s, 6.8 * s, false, col);
            ln(d, 12.0, 2.5, 12.0, 7.5, t, 0.2);
            ln(d, 12.0, 16.5, 12.0, 21.5, t, 0.2);
            ln(d, 2.5, 12.0, 7.5, 12.0, t, 0.2);
            ln(d, 16.5, 12.0, 21.5, 12.0, t, 0.2);
        }
        IconKind::Zoom => {
            d.push_circle_ring(ox + 11.0 * s, oy + 11.0 * s, 6.5 * s, false, col);
            ln(d, 15.8, 15.8, 20.5, 20.5, t * 1.1, 0.4);
            ln(d, 11.0, 8.0, 11.0, 14.0, t, 0.2);
            ln(d, 8.0, 11.0, 14.0, 11.0, t, 0.2);
        }
        IconKind::Sun => {
            d.push_circle(ox + 12.0 * s, oy + 12.0 * s, 4.0 * s, col);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = ang.sin_cos();
                ln(d, 12.0 + cs * 6.8, 12.0 + sn * 6.8, 12.0 + cs * 9.8, 12.0 + sn * 9.8, t, 0.3);
            }
        }
        IconKind::Eye => {
            d.push_rounded_border(ox + 2.5 * s, oy + 6.5 * s, 19.0 * s, 11.0 * s, 5.5 * s, false, col);
            d.push_circle(ox + 12.0 * s, oy + 12.0 * s, 3.0 * s, col);
        }
        IconKind::EyeOff => {
            d.push_rounded_border(ox + 2.5 * s, oy + 6.5 * s, 19.0 * s, 11.0 * s, 5.5 * s, false, col);
            ln(d, 3.5, 3.5, 20.5, 20.5, t, 0.4);
        }
        IconKind::Shield => {
            d.push_rounded_border(ox + 5.0 * s, oy + 3.5 * s, 14.0 * s, 11.0 * s, 2.5 * s, false, col);
            ln(d, 5.5, 13.5, 12.0, 20.5, t, 0.3);
            ln(d, 18.5, 13.5, 12.0, 20.5, t, 0.3);
        }
        IconKind::Potion => {
            ln(d, 9.0, 4.0, 15.0, 4.0, t, 0.3);
            ln(d, 10.5, 4.5, 10.5, 9.0, t, 0.0);
            ln(d, 13.5, 4.5, 13.5, 9.0, t, 0.0);
            d.push_circle_ring(ox + 12.0 * s, oy + 15.0 * s, 6.0 * s, false, col);
        }
        IconKind::Board => {
            d.push_rounded_border(ox + 4.0 * s, oy + 3.5 * s, 16.0 * s, 17.0 * s, 2.5 * s, false, col);
            ln(d, 7.5, 8.5, 16.5, 8.5, t, 0.2);
            ln(d, 7.5, 12.5, 16.5, 12.5, t, 0.2);
            ln(d, 7.5, 16.5, 13.5, 16.5, t, 0.2);
        }
        IconKind::Sword => {
            ln(d, 5.5, 18.5, 19.0, 5.0, t * 1.15, 0.4);
            ln(d, 7.0, 12.0, 12.0, 17.0, t, 0.4);
        }
        IconKind::Gear => {
            d.push_circle_ring(ox + 12.0 * s, oy + 12.0 * s, 6.2 * s, false, col);
            d.push_circle(ox + 12.0 * s, oy + 12.0 * s, 2.4 * s, col);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = ang.sin_cos();
                ln(d, 12.0 + cs * 6.5, 12.0 + sn * 6.5, 12.0 + cs * 9.0, 12.0 + sn * 9.0, t, 0.2);
            }
        }
        IconKind::Lock => {
            d.push_rounded_border(ox + 5.0 * s, oy + 11.0 * s, 14.0 * s, 10.0 * s, 2.5 * s, false, col);
            d.push_circle_ring(ox + 12.0 * s, oy + 8.5 * s, 4.0 * s, false, col);
        }
        IconKind::Reset => {
            d.push_circle_ring(ox + 12.0 * s, oy + 12.5 * s, 7.5 * s, false, col);
            ln(d, 4.5, 4.5, 4.5, 9.5, t, 0.3);
            ln(d, 4.5, 9.5, 9.5, 9.5, t, 0.3);
        }
        IconKind::Grid => {
            d.push_rounded_border(ox + 3.5 * s, oy + 3.5 * s, 7.0 * s, 7.0 * s, 2.0 * s, false, col);
            d.push_rounded_border(ox + 13.5 * s, oy + 3.5 * s, 7.0 * s, 7.0 * s, 2.0 * s, false, col);
            d.push_rounded_border(ox + 3.5 * s, oy + 13.5 * s, 7.0 * s, 7.0 * s, 2.0 * s, false, col);
            d.push_rounded_border(ox + 13.5 * s, oy + 13.5 * s, 7.0 * s, 7.0 * s, 2.0 * s, false, col);
        }
        IconKind::Layout => {
            d.push_rounded_border(ox + 3.0 * s, oy + 4.0 * s, 18.0 * s, 16.0 * s, 2.5 * s, false, col);
            d.push_rect(ox + 7.0 * s, oy + 8.0 * s, 4.5 * s, 3.5 * s, col);
            ln(d, 13.0, 15.0, 17.5, 15.0, t, 0.2);
        }
        IconKind::User => {
            d.push_circle_ring(ox + 12.0 * s, oy + 8.0 * s, 4.0 * s, false, col);
            d.push_rounded_border(ox + 4.5 * s, oy + 14.5 * s, 15.0 * s, 6.5 * s, 3.2 * s, false, col);
        }
        IconKind::Keyboard => {
            d.push_rounded_border(ox + 2.5 * s, oy + 6.0 * s, 19.0 * s, 12.0 * s, 2.5 * s, false, col);
            for kx in [6.5, 10.2, 13.8, 17.5] {
                d.push_circle(ox + kx * s, oy + 10.0 * s, 1.1 * s, col);
            }
            ln(d, 7.0, 14.2, 17.0, 14.2, t, 0.3);
        }
        IconKind::Search => {
            d.push_circle_ring(ox + 10.8 * s, oy + 10.8 * s, 6.2 * s, false, col);
            ln(d, 15.5, 15.5, 20.0, 20.0, t * 1.1, 0.4);
        }
        IconKind::Close => {
            ln(d, 6.0, 6.0, 18.0, 18.0, t, 0.4);
            ln(d, 18.0, 6.0, 6.0, 18.0, t, 0.4);
        }
        IconKind::Back => {
            ln(d, 15.0, 5.5, 8.5, 12.0, t, 0.4);
            ln(d, 8.5, 12.0, 15.0, 18.5, t, 0.4);
        }
        IconKind::Magnet => {
            ln(d, 6.5, 4.5, 6.5, 14.5, t * 1.3, 0.2);
            ln(d, 17.5, 4.5, 17.5, 14.5, t * 1.3, 0.2);
            ln(d, 6.5, 15.5, 17.5, 15.5, t * 1.3, 0.4);
        }
        IconKind::Plus => {
            ln(d, 12.0, 5.0, 12.0, 19.0, t, 0.3);
            ln(d, 5.0, 12.0, 19.0, 12.0, t, 0.3);
        }
    });
}
