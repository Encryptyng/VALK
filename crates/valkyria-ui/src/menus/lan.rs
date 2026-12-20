//! Share to LAN Screen (`GuiShareToLan.java`)

use super::{OPTION_BUTTON_WIDTH, WHITE, measure_menu_text, push_centered_button_label, push_menu_text};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::i18n_bridge::tr;
use crate::screens::{
    BUTTON_HEIGHT, SCREEN_BACKDROP_BOTTOM_COLOR, SCREEN_BACKDROP_COLOR, ScreenDrawBatches, ScreenTexture,
    mouse_to_gui,
};
use crate::vanilla_hud::ScaledResolution;

/// Game modes selectable in vanilla 1.8.9 `GuiShareToLan`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LanGameMode {
    #[default]
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl LanGameMode {
    /// Cycles `Survival -> Spectator -> Creative -> Adventure -> Survival` (`GuiShareToLan.java:45-53`).
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Survival => Self::Spectator,
            Self::Spectator => Self::Creative,
            Self::Creative => Self::Adventure,
            Self::Adventure => Self::Survival,
        }
    }

    /// Exact vanilla 1.8.9 English display label.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Survival => "Survival",
            Self::Creative => "Creative",
            Self::Adventure => "Adventure",
            Self::Spectator => "Spectator",
        }
    }
}

/// Interactive state for the vanilla 1.8.9 Open to LAN screen (`GuiShareToLan.java`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShareToLanState {
    pub game_mode: LanGameMode,
    pub allow_cheats: bool,
}

/// Interactive actions on the vanilla 1.8.9 `GuiShareToLan` screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShareToLanAction {
    /// Cycled the default game mode for joining LAN players.
    CycleGameMode(LanGameMode),
    /// Toggled Allow Cheats ON/OFF.
    ToggleAllowCheats(bool),
    /// Clicked `"Start LAN World"` with the selected settings.
    StartLanWorld {
        game_mode: LanGameMode,
        allow_cheats: bool,
    },
    /// Clicked `"Cancel"`.
    Cancel,
}

impl ShareToLanState {
    /// Formats `"Game Mode: <mode>"` (`GuiShareToLan.java:36`).
    pub fn game_mode_label(&self) -> String {
        format!("Game Mode: {}", self.game_mode.label())
    }

    /// Formats `"Allow Cheats: ON"` / `"Allow Cheats: OFF"` (`GuiShareToLan.java:37`).
    #[inline]
    pub const fn allow_cheats_label(&self) -> &'static str {
        if self.allow_cheats {
            "Allow Cheats: ON"
        } else {
            "Allow Cheats: OFF"
        }
    }

    /// Applies a [`ShareToLanAction`] to `self`. Returns `true` when the screen should close (`StartLanWorld` or `Cancel`).
    pub fn apply(&mut self, action: ShareToLanAction) -> bool {
        match action {
            ShareToLanAction::CycleGameMode(mode) => {
                self.game_mode = mode;
                false
            }
            ShareToLanAction::ToggleAllowCheats(v) => {
                self.allow_cheats = v;
                false
            }
            ShareToLanAction::StartLanWorld { .. } | ShareToLanAction::Cancel => true,
        }
    }
}

/// Returns `(x, y, width, height)` for `"Game Mode"` (`GuiShareToLan.java:29`: `sw/2 - 155, 100, 150, 20`).
#[inline]
pub const fn share_to_lan_game_mode_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    ((res.scaled_width as i32) / 2 - 155, 100, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns `(x, y, width, height)` for `"Allow Cheats"` (`GuiShareToLan.java:30`: `sw/2 + 5, 100, 150, 20`).
#[inline]
pub const fn share_to_lan_cheats_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    ((res.scaled_width as i32) / 2 + 5, 100, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns `(x, y, width, height)` for `"Start LAN World"` (`GuiShareToLan.java:26`: `sw/2 - 155, sh - 28, 150, 20`).
#[inline]
pub const fn share_to_lan_start_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    (
        (res.scaled_width as i32) / 2 - 155,
        (res.scaled_height as i32) - 28,
        OPTION_BUTTON_WIDTH,
        BUTTON_HEIGHT,
    )
}

/// Returns `(x, y, width, height)` for `"Cancel"` (`GuiShareToLan.java:27`: `sw/2 + 5, sh - 28, 150, 20`).
#[inline]
pub const fn share_to_lan_cancel_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    (
        (res.scaled_width as i32) / 2 + 5,
        (res.scaled_height as i32) - 28,
        OPTION_BUTTON_WIDTH,
        BUTTON_HEIGHT,
    )
}

/// Hit-tests `GuiShareToLan` buttons at display pixel `(mouse_x_px, mouse_y_px)`.
pub fn share_to_lan_click_at(
    res: ScaledResolution,
    state: &ShareToLanState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<ShareToLanAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

    let (gx, gy, gw, gh) = share_to_lan_game_mode_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, gx, gy, gw, gh) {
        return Some(ShareToLanAction::CycleGameMode(state.game_mode.next()));
    }

    let (cx, cy, cw, ch) = share_to_lan_cheats_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, cx, cy, cw, ch) {
        return Some(ShareToLanAction::ToggleAllowCheats(!state.allow_cheats));
    }

    let (sx, sy, sw_btn, sh_btn) = share_to_lan_start_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, sx, sy, sw_btn, sh_btn) {
        return Some(ShareToLanAction::StartLanWorld {
            game_mode: state.game_mode,
            allow_cheats: state.allow_cheats,
        });
    }

    let (kx, ky, kw, kh) = share_to_lan_cancel_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, kx, ky, kw, kh) {
        return Some(ShareToLanAction::Cancel);
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiShareToLan` draw batches.
pub fn build_share_to_lan_screen(
    res: ScaledResolution,
    state: &ShareToLanState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    // 1. Translucent dark pause backdrop (`GuiScreen.drawDefaultBackground`)
    out.batch_mut(ScreenTexture::Solid).push_gradient_rect(
        0.0,
        0.0,
        res.display_width as f32,
        res.display_height as f32,
        SCREEN_BACKDROP_COLOR,
        SCREEN_BACKDROP_BOTTOM_COLOR,
    );

    // 2. Four vanilla 150×20 buttons (`GuiShareToLan.java:26-31`)
    let mode_text = match state.game_mode {
        LanGameMode::Survival => tr("selectWorld.gameMode.survival", "Survival"),
        LanGameMode::Creative => tr("selectWorld.gameMode.creative", "Creative"),
        LanGameMode::Adventure => tr("selectWorld.gameMode.adventure", "Adventure"),
        LanGameMode::Spectator => tr("selectWorld.gameMode.spectator", "Spectator"),
    };
    let gm_label = format!("{}: {mode_text}", tr("selectWorld.gameMode", "Game Mode"));
    let cheats_val = if state.allow_cheats {
        tr("options.on", "ON")
    } else {
        tr("options.off", "OFF")
    };
    let cheats_label = format!(
        "{}: {cheats_val}",
        tr("selectWorld.allowCommands", "Allow Cheats")
    );
    let start_label = tr("lanServer.start", "Start LAN World");
    let cancel_label = tr("gui.cancel", "Cancel");

    let buttons = [
        (share_to_lan_game_mode_rect(res), gm_label.as_str()),
        (share_to_lan_cheats_rect(res), cheats_label.as_str()),
        (share_to_lan_start_rect(res), start_label.as_ref()),
        (share_to_lan_cancel_rect(res), cancel_label.as_ref()),
    ];

    {
        let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
        for &((bx, by, bw, bh), _) in &buttons {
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
    }

    for ((bx, by, bw, bh), label) in buttons {
        let hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, bw, bh));
        push_centered_button_label(
            &mut out,
            bx,
            by,
            bw,
            bh,
            label,
            button_text_color(true, hovered),
            gui_scale,
        );
    }

    // 3. Exact vanilla titles (`GuiShareToLan.java:91-92`)
    let title = tr("lanServer.title", "LAN World Settings");
    let title_w = measure_menu_text(1.0, &title);
    push_menu_text(
        &mut out,
        ((gui_width as f32) * 0.5 - title_w * 0.5) * gui_scale,
        50.0 * gui_scale,
        gui_scale,
        &title,
        WHITE,
        true,
    );
    let subtitle = tr("lanServer.otherPlayers", "Settings for Other Players");
    let sub_w = measure_menu_text(1.0, &subtitle);
    push_menu_text(
        &mut out,
        ((gui_width as f32) * 0.5 - sub_w * 0.5) * gui_scale,
        82.0 * gui_scale,
        gui_scale,
        &subtitle,
        WHITE,
        true,
    );

    out.prune_empty();
    out
}
