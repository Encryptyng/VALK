//! Skin Customization (`GuiCustomizeSkin.java` + `EnumPlayerModelParts.java`)

use super::{OPTION_BUTTON_WIDTH, SKIN_ALL_PARTS_MASK, SKIN_MODEL_PART_COUNT};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_scrolled_background;
use crate::components::buttons::{button_text_color, button_uv, on_off_label, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_title_screen};
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

/// All 7 vanilla 1.8.9 player skin model parts (`EnumPlayerModelParts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkinModelPart {
    Cape = 0,
    Jacket = 1,
    LeftSleeve = 2,
    RightSleeve = 3,
    LeftPantsLeg = 4,
    RightPantsLeg = 5,
    Hat = 6,
}

impl SkinModelPart {
    /// Alias matching [`crate::extra_menus::SkinPart`]`::LeftPants`.
    #[allow(non_upper_case_globals)]
    pub const LeftPants: Self = Self::LeftPantsLeg;

    /// Alias matching [`crate::extra_menus::SkinPart`]`::RightPants`.
    #[allow(non_upper_case_globals)]
    pub const RightPants: Self = Self::RightPantsLeg;

    /// Canonical `EnumPlayerModelParts.values()` array.
    pub const ALL: [Self; SKIN_MODEL_PART_COUNT] = [
        Self::Cape,
        Self::Jacket,
        Self::LeftSleeve,
        Self::RightSleeve,
        Self::LeftPantsLeg,
        Self::RightPantsLeg,
        Self::Hat,
    ];

    /// Numeric part ID (`0..=6`).
    #[inline]
    pub const fn part_id(self) -> u8 {
        self as u8
    }

    /// Protocol / `C15PacketClientSettings` bitmask (`1 << part_id`).
    #[inline]
    pub const fn part_mask(self) -> u8 {
        1u8 << (self as u8)
    }

    /// Alias for [`Self::part_mask`] matching `C15 ClientSettings` `displayed_skin_parts`.
    #[inline]
    pub const fn bitmask(self) -> u8 {
        self.part_mask()
    }

    /// Exact vanilla 1.8.9 `en_US.lang` translation key (`options.modelPart.*`).
    #[inline]
    pub const fn lang_key(self) -> &'static str {
        match self {
            Self::Cape => "options.modelPart.cape",
            Self::Jacket => "options.modelPart.jacket",
            Self::LeftSleeve => "options.modelPart.left_sleeve",
            Self::RightSleeve => "options.modelPart.right_sleeve",
            Self::LeftPantsLeg => "options.modelPart.left_pants_leg",
            Self::RightPantsLeg => "options.modelPart.right_pants_leg",
            Self::Hat => "options.modelPart.hat",
        }
    }

    /// Exact vanilla 1.8.9 `en_US.lang` display label (`options.modelPart.*`).
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cape => "Cape",
            Self::Jacket => "Jacket",
            Self::LeftSleeve => "Left Sleeve",
            Self::RightSleeve => "Right Sleeve",
            Self::LeftPantsLeg => "Left Pants Leg",
            Self::RightPantsLeg => "Right Pants Leg",
            Self::Hat => "Hat",
        }
    }
}

/// Enabled-part bitmask state for the vanilla 1.8.9 Skin Customization screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkinCustomizationValues {
    /// Bitmask of enabled `SkinModelPart` layers (vanilla default: all 7 ON = `0x7F`).
    pub enabled_mask: u8,
}

impl Default for SkinCustomizationValues {
    fn default() -> Self {
        Self {
            enabled_mask: SKIN_ALL_PARTS_MASK,
        }
    }
}

/// Interactive action returned by [`skin_customization_click_at`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinCustomizationAction {
    TogglePart(SkinModelPart, bool),
    Done,
}

impl SkinCustomizationValues {
    /// Creates a [`SkinCustomizationValues`] from a `C15PacketClientSettings` skin bitmask.
    #[inline]
    pub const fn from_bitmask(mask: u8) -> Self {
        Self {
            enabled_mask: mask & SKIN_ALL_PARTS_MASK,
        }
    }

    /// Returns the 7-bit skin parts bitmask (`0x00..=0x7F`).
    #[inline]
    pub const fn bitmask(self) -> u8 {
        self.enabled_mask & SKIN_ALL_PARTS_MASK
    }

    /// Returns `true` if `part` is currently enabled.
    #[inline]
    pub const fn is_enabled(self, part: SkinModelPart) -> bool {
        (self.enabled_mask & part.part_mask()) != 0
    }

    /// Sets `part` enabled/disabled.
    #[inline]
    pub fn set_enabled(&mut self, part: SkinModelPart, enabled: bool) {
        if enabled {
            self.enabled_mask |= part.part_mask();
        } else {
            self.enabled_mask &= !part.part_mask();
        }
        self.enabled_mask &= SKIN_ALL_PARTS_MASK;
    }

    /// Applies a [`SkinCustomizationAction`] directly to `self`. Returns `true` when `Done`.
    pub fn apply(&mut self, action: SkinCustomizationAction) -> bool {
        match action {
            SkinCustomizationAction::TogglePart(part, enabled) => {
                self.set_enabled(part, enabled);
                false
            }
            SkinCustomizationAction::Done => true,
        }
    }
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a Skin Customization part button
/// (`GuiCustomizeSkin.java:19-23`).
#[inline]
pub const fn skin_part_button_rect(
    res: ScaledResolution,
    part: SkinModelPart,
) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let base_y = (res.scaled_height as i32) / 6;
    let idx = part as i32;
    let x = gui_width / 2 - 155 + (idx % 2) * 160;
    let y = base_y + 24 * (idx / 2);
    (x, y, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns `(x, y, width, height)` for the Skin Customization `"Done"` button
/// (`GuiCustomizeSkin.java:25-29`: 7 parts -> rounds up to row 4 -> `sh / 6 + 96`).
#[inline]
pub const fn skin_done_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let rows = (SKIN_MODEL_PART_COUNT as i32 + 1) / 2;
    (gui_width / 2 - BUTTON_WIDTH / 2, gui_height / 6 + 24 * rows, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Formats a localized Skin Customization part button label (`"{Part}: ON"` / `"{Part}: OFF"`).
pub fn format_skin_part_label(part: SkinModelPart, enabled: bool) -> String {
    let prefix = tr(part.lang_key(), part.label());
    on_off_label(&prefix, enabled)
}

/// Hit-tests the Skin Customization screen at display pixel `(mouse_x_px, mouse_y_px)`.
pub fn skin_customization_click_at(
    res: ScaledResolution,
    vals: &SkinCustomizationValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<SkinCustomizationAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

    for part in SkinModelPart::ALL {
        let (bx, by, bw, bh) = skin_part_button_rect(res, part);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(SkinCustomizationAction::TogglePart(
                part,
                !vals.is_enabled(part),
            ));
        }
    }

    let (dx, dy, dw, dh) = skin_done_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, dx, dy, dw, dh) {
        return Some(SkinCustomizationAction::Done);
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiCustomizeSkin` draw batches.
pub fn build_skin_customization_screen(
    res: ScaledResolution,
    vals: &SkinCustomizationValues,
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
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    // 1. Full-screen tiled `options_background.png` (`64/255` tint)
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

    // 2. All 7 model-part toggle buttons + `"Done"` button in `widgets.png`
    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for part in SkinModelPart::ALL {
        let (bx, by, bw, bh) = skin_part_button_rect(res, part);
        let hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, bw, bh));
        push_vanilla_button_bg(
            widgets,
            bx,
            by,
            bw,
            bh,
            button_uv(true, hovered),
            gui_scale,
        );
    }

    let (dx, dy, dw, dh) = skin_done_button_rect(res);
    let done_hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, dx, dy, dw, dh));
    push_vanilla_button_bg(
        widgets,
        dx,
        dy,
        dw,
        dh,
        button_uv(true, done_hovered),
        gui_scale,
    );

    // 3. Title `"Skin Customization"` at `y = 20` (`GuiCustomizeSkin.java:49`) + labels
    let title = tr("options.skinCustomisation.title", "Skin Customization");
    push_centered_title_screen(&mut out, gui_width, 20, &title, gui_scale);

    for part in SkinModelPart::ALL {
        let (bx, by, bw, bh) = skin_part_button_rect(res, part);
        let hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, bw, bh));
        let label = format_skin_part_label(part, vals.is_enabled(part));
        push_centered_button_label(
            &mut out,
            bx,
            by,
            bw,
            bh,
            &label,
            button_text_color(true, hovered),
            gui_scale,
        );
    }

    let done_label = tr("gui.done", "Done");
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
