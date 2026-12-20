//! Multiplayer Server List (`GuiMultiplayer.java`)

use super::{
    BLACK, GRAY_TEXT, MULTIPLAYER_FOOTER_HEIGHT, MULTIPLAYER_LIST_TOP, MULTIPLAYER_LIST_WIDTH,
    MULTIPLAYER_ROW_HEIGHT, SELECTION_BORDER_GRAY, TRANSPARENT_BLACK, WHITE,
    push_centered_button_label,
};
use crate::components::{
    is_valid_resolution, point_in_rect, push_scaled_gradient_rect, push_scaled_rect, push_scaled_textured_rect,
};
use crate::components::background::{push_options_bg_tiled_region, push_scrolled_background};
use crate::components::buttons::push_vanilla_button_bg;
use crate::i18n_bridge::tr;
use crate::quad::{UiDrawList, measure_unicode_text};
use crate::screens::{
    BUTTON_HEIGHT, BUTTON_TEXT_DISABLED, BUTTON_TEXT_HOVERED, BUTTON_TEXT_NORMAL, ScreenDrawBatches, ScreenTexture,
    UV_BUTTON_DISABLED, UV_BUTTON_HOVERED, UV_BUTTON_NORMAL, mouse_to_gui,
};
use crate::vanilla_hud::{ScaledResolution, sprite_uv};

/// Display data for a single server entry in the Multiplayer server list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MultiplayerServerRow {
    pub name: String,
    pub ip: String,
    pub motd: String,
    pub players_text: String,
    /// Latency in milliseconds; negative values indicate unreachable / no connection.
    pub ping_ms: i32,
    /// Optional GPU UI icon cache key for the server's decoded 64×64 PNG favicon
    /// (`ScreenTexture::DynamicUiIcon`). When `None`, falls back to `ScreenTexture::UnknownServer`.
    pub favicon_key: Option<u64>,
}

/// Interactive actions on the vanilla 1.8.9 Multiplayer screen (`GuiMultiplayer.java:103-111`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MultiplayerAction {
    SelectRow(usize),
    JoinSelected,
    DirectConnect,
    AddServer,
    EditServer,
    DeleteServer,
    Refresh,
    Cancel,
}

const MULTIPLAYER_BUTTONS: [MultiplayerAction; 7] = [
    MultiplayerAction::JoinSelected,
    MultiplayerAction::DirectConnect,
    MultiplayerAction::AddServer,
    MultiplayerAction::EditServer,
    MultiplayerAction::DeleteServer,
    MultiplayerAction::Refresh,
    MultiplayerAction::Cancel,
];

#[cfg(test)]
#[inline]
const fn multiplayer_button_requires_selection(action: MultiplayerAction) -> bool {
    matches!(
        action,
        MultiplayerAction::JoinSelected
            | MultiplayerAction::EditServer
            | MultiplayerAction::DeleteServer
    )
}

/// Returns `(list_left, list_top, list_width, list_bottom)` in scaled GUI pixels.
#[inline]
pub fn multiplayer_list_bounds(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let list_w = MULTIPLAYER_LIST_WIDTH.min((gui_width - 12).max(0));
    let list_left = (gui_width - list_w) / 2;
    let top = MULTIPLAYER_LIST_TOP;
    let bottom = (gui_height - MULTIPLAYER_FOOTER_HEIGHT).max(top);
    (list_left, top, list_w, bottom)
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for server list row `row_idx`,
/// or `None` if the row lies outside the visible list viewport (`top..bottom`).
#[cfg(test)]
pub(super) fn multiplayer_row_rect(res: ScaledResolution, row_idx: usize) -> Option<(i32, i32, i32, i32)> {
    let (list_left, top, list_w, bottom) = multiplayer_list_bounds(res);
    if list_w <= 0 || bottom <= top {
        return None;
    }
    let idx = i32::try_from(row_idx).ok()?;
    let y = top + 4 + idx.checked_mul(MULTIPLAYER_ROW_HEIGHT)?;
    let row_h = MULTIPLAYER_ROW_HEIGHT - 4; // 32px inner content height (`GuiSlot.java:324`)
    if y < top || y + row_h > bottom {
        return None;
    }
    Some((list_left, y, list_w, row_h))
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a Multiplayer footer button.
///
/// Exact vanilla 1.8.9 `GuiMultiplayer.java:103-111` 2-row footer:
/// - Top row (`sh - 52`): `Join Server` (`100×20`), `Direct Connect` (`100×20`), `Add Server` (`100×20`)
/// - Bottom row (`sh - 28`): `Edit` (`70×20`), `Delete` (`70×20`), `Refresh` (`70×20`), `Cancel` (`74×20`)
pub const fn multiplayer_button_rect(
    res: ScaledResolution,
    action: MultiplayerAction,
) -> Option<(i32, i32, i32, i32)> {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let gui_height = res.scaled_height as i32;
    match action {
        MultiplayerAction::JoinSelected => Some((gui_center_x - 154, gui_height - 52, 100, BUTTON_HEIGHT)),
        MultiplayerAction::DirectConnect => Some((gui_center_x - 50, gui_height - 52, 100, BUTTON_HEIGHT)),
        MultiplayerAction::AddServer => Some((gui_center_x + 54, gui_height - 52, 100, BUTTON_HEIGHT)),
        MultiplayerAction::EditServer => Some((gui_center_x - 154, gui_height - 28, 70, BUTTON_HEIGHT)),
        MultiplayerAction::DeleteServer => Some((gui_center_x - 74, gui_height - 28, 70, BUTTON_HEIGHT)),
        MultiplayerAction::Refresh => Some((gui_center_x + 4, gui_height - 28, 70, BUTTON_HEIGHT)),
        MultiplayerAction::Cancel => Some((gui_center_x + 80, gui_height - 28, 75, BUTTON_HEIGHT)),
        MultiplayerAction::SelectRow(_) => None,
    }
}

/// Returns the exact vanilla 1.8.9 `icons.png` ping bar UV (`10×8` at `u = 0, v = 176 + idx * 8`),
/// matching `ServerListEntryNormal.java:93-125`.
#[inline]
pub const fn ping_icon_uv(ping_ms: i32) -> [f32; 4] {
    let v_idx: u32 = if ping_ms < 0 {
        5 // Red X (no connection)
    } else if ping_ms < 150 {
        0 // 5 green bars
    } else if ping_ms < 300 {
        1 // 4 green bars
    } else if ping_ms < 600 {
        2 // 3 bars
    } else if ping_ms < 1000 {
        3 // 2 bars
    } else {
        4 // 1 bar
    };
    sprite_uv(0, 176 + v_idx * 8, 10, 8)
}

/// Hit-tests the Multiplayer screen server rows and footer buttons at `(mouse_x_px, mouse_y_px)`.
///
/// `JoinSelected` is disabled (returns `None`) when `selected_idx` is `None` or out of range,
/// matching `GuiMultiplayer.java:289-293`.
#[cfg(test)]
pub(super) fn multiplayer_action_at(
    res: ScaledResolution,
    rows: &[MultiplayerServerRow],
    selected_idx: Option<usize>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<MultiplayerAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let has_valid_selection = selected_idx.is_some_and(|idx| idx < rows.len());

    // 1. Check footer buttons first
    for action in MULTIPLAYER_BUTTONS {
        if multiplayer_button_requires_selection(action) && !has_valid_selection {
            continue;
        }
        if let Some((bx, by, bw, bh)) = multiplayer_button_rect(res, action)
            && point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh)
        {
            return Some(action);
        }
    }

    // 2. Check visible server list rows inside `[top, bottom)` (aligned with `build_multiplayer_menu` clip!)
    let (_, top, _, bottom) = multiplayer_list_bounds(res);
    if mouse_gui_y >= top && mouse_gui_y < bottom {
        for idx in 0..rows.len() {
            let Some((rx, ry, rw, rh)) = multiplayer_row_rect(res, idx) else {
                break;
            };
            if ry + rh > bottom {
                break;
            }
            if point_in_rect(mouse_gui_x, mouse_gui_y, rx, ry, rw, rh) {
                return Some(MultiplayerAction::SelectRow(idx));
            }
        }
    }

    None
}

/// Scrolled hit-testing for `GuiMultiplayer` supporting arbitrary server lists (`GuiSlot`).
#[cfg(test)]
pub(super) fn multiplayer_action_at_scrolled(
    res: ScaledResolution,
    rows: &[MultiplayerServerRow],
    selected_idx: Option<usize>,
    scroll_px: i32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<MultiplayerAction> {
    multiplayer_action_at_scrolled_ex(
        res,
        rows,
        selected_idx,
        true,
        scroll_px,
        mouse_x_px,
        mouse_y_px,
    )
}

/// Scrolled hit-testing for `GuiMultiplayer` with explicit `selected_is_editable` flag
/// (LAN rows cannot be Edited or Deleted, matching `GuiMultiplayer.selectServer`).
pub fn multiplayer_action_at_scrolled_ex(
    res: ScaledResolution,
    rows: &[MultiplayerServerRow],
    selected_idx: Option<usize>,
    selected_is_editable: bool,
    scroll_px: i32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<MultiplayerAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let has_valid_selection = selected_idx.is_some_and(|idx| idx < rows.len());

    for action in MULTIPLAYER_BUTTONS {
        let enabled = match action {
            MultiplayerAction::JoinSelected => has_valid_selection,
            MultiplayerAction::EditServer | MultiplayerAction::DeleteServer => {
                has_valid_selection && selected_is_editable
            }
            _ => true,
        };
        if !enabled {
            continue;
        }
        if let Some((bx, by, bw, bh)) = multiplayer_button_rect(res, action)
            && point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh)
        {
            return Some(action);
        }
    }

    let (list_left, top, list_w, bottom) = multiplayer_list_bounds(res);
    let max_scroll = multiplayer_max_scroll(res, rows.len());
    let scrollbar_x = (((res.scaled_width as i32) / 2) + 124 + 30).min((res.scaled_width as i32 - 6).max(0));
    if mouse_gui_y >= top && mouse_gui_y < bottom && (max_scroll <= 0 || mouse_gui_x < scrollbar_x) {
        let scroll = scroll_px.clamp(0, max_scroll);
        for idx in 0..rows.len() {
            let ry = top + 4 + (idx as i32) * MULTIPLAYER_ROW_HEIGHT - scroll;
            let rh = MULTIPLAYER_ROW_HEIGHT - 4;
            if ry < top || ry + rh > bottom {
                continue;
            }
            if point_in_rect(mouse_gui_x, mouse_gui_y, list_left, ry, list_w, rh) {
                return Some(MultiplayerAction::SelectRow(idx));
            }
        }
    }
    None
}

/// Computes maximum scroll distance in GUI pixels for a Multiplayer server list
/// (exact `GuiSlot.func_148135_f`, `GuiSlot.java:111-113`).
pub fn multiplayer_max_scroll(res: ScaledResolution, row_count: usize) -> i32 {
    let (_, top, _, bottom) = multiplayer_list_bounds(res);
    let content_h = (row_count as i32) * MULTIPLAYER_ROW_HEIGHT;
    let visible_h = (bottom - top - 4).max(0);
    (content_h - visible_h).max(0)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiMultiplayer` draw batches (unscrolled wrapper).
#[cfg(test)]
pub(crate) fn build_multiplayer_menu(
    res: ScaledResolution,
    rows: &[MultiplayerServerRow],
    selected_idx: Option<usize>,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_multiplayer_menu_scrolled(res, rows, selected_idx, 0, mouse_x_px, mouse_y_px)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiMultiplayer` draw batches with vertical scrolling (`scroll_px`).
#[cfg(test)]
pub(super) fn build_multiplayer_menu_scrolled(
    res: ScaledResolution,
    rows: &[MultiplayerServerRow],
    selected_idx: Option<usize>,
    scroll_px: i32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_multiplayer_menu_scrolled_ex(
        res,
        rows,
        selected_idx,
        true,
        scroll_px,
        mouse_x_px,
        mouse_y_px,
    )
}

/// Returns the exact vanilla 1.8.9 `ServerListEntryLanScan` 300ms spinner text
/// (`ServerListEntryLanScan.java:21-32`).
#[inline]
pub const fn lan_scan_spinner_frame(now_ms: u64) -> &'static str {
    match (now_ms / 300) % 4 {
        0 => "O o o",
        1 | 3 => "o O o",
        _ => "o o O",
    }
}

/// Returns the exact vanilla 1.8.9 `GuiLockIconButton` 20×20 sprite UV in `widgets.png`
/// (`GuiLockIconButton.java:48-71`).
#[inline]
pub const fn lock_icon_uv(locked: bool, enabled: bool, hovered: bool) -> [f32; 4] {
    let u = if locked { 0 } else { 20 };
    let v = if !enabled {
        186
    } else if hovered {
        166
    } else {
        146
    };
    sprite_uv(u, v, 20, 20)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiMultiplayer` draw batches with vertical scrolling (`scroll_px`)
/// and explicit `selected_is_editable` flag (disabling Edit/Delete on LAN server rows).
#[cfg(test)]
pub(crate) fn build_multiplayer_menu_scrolled_ex(
    res: ScaledResolution,
    rows: &[MultiplayerServerRow],
    selected_idx: Option<usize>,
    selected_is_editable: bool,
    scroll_px: i32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_multiplayer_menu_with_lan_scan(
        res,
        rows,
        selected_idx,
        selected_is_editable,
        scroll_px,
        mouse_x_px,
        mouse_y_px,
        None,
    )
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiMultiplayer` draw batches with optional `ServerListEntryLanScan`
/// animated LAN scanning footer entry (`ServerListEntryLanScan.java:10-39`, `ServerSelectionList.java:27, 45`).
#[allow(clippy::too_many_arguments)]
pub fn build_multiplayer_menu_with_lan_scan(
    res: ScaledResolution,
    rows: &[MultiplayerServerRow],
    selected_idx: Option<usize>,
    selected_is_editable: bool,
    scroll_px: i32,
    mouse_x_px: f32,
    mouse_y_px: f32,
    lan_scan_ms: Option<u64>,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let (list_left, top, list_w, bottom) = multiplayer_list_bounds(res);
    let list_right = list_left + list_w;
    let has_valid_selection = selected_idx.is_some_and(|idx| idx < rows.len());
    let total_rows = rows.len() + usize::from(lan_scan_ms.is_some());
    let max_scroll = multiplayer_max_scroll(res, total_rows);
    let scroll = scroll_px.clamp(0, max_scroll);
    let hovered_action = multiplayer_action_at_scrolled_ex(
        res,
        rows,
        selected_idx,
        selected_is_editable,
        scroll,
        mouse_x_px,
        mouse_y_px,
    );

    // 1. Recessed `options_background.png` list viewport (`GuiSlot.java:155-163`, `32/255` tint, scrolled)
    if bottom > top {
        let recessed_bg = out.batch_mut(ScreenTexture::OptionsBackground);
        push_scrolled_background(recessed_bg, 0, top, gui_width, bottom - top, gui_scale, true, scroll);
    }

    // 2. Server rows inside `[top, bottom)`
    let mut icons_list = UiDrawList::new();
    let mut server_icon_batches = ScreenDrawBatches::new();
    let mut hover_overlay_solid = UiDrawList::new();
    let mut server_selection_list = UiDrawList::new();
    let mut text_list = UiDrawList::new();
    let mut text_unicode04 = UiDrawList::new();
    let mut text_decor_solid = UiDrawList::new();
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    {
        let solid = out.batch_mut(ScreenTexture::Solid);

        for (idx, row) in rows.iter().enumerate() {
            let ry = top + 4 + (idx as i32) * MULTIPLAYER_ROW_HEIGHT - scroll;
            let rh = MULTIPLAYER_ROW_HEIGHT - 4;
            // Skip rows clipped above top or past footer bar (matches `multiplayer_action_at_scrolled`)
            if ry < top || ry + rh > bottom {
                continue;
            }

            let is_selected = selected_idx == Some(idx);
            let is_hovered = hovered_action == Some(MultiplayerAction::SelectRow(idx));

            if is_selected {
                // A separate outline keeps the selected server translucent too.
                push_scaled_rect(solid, list_left, ry - 2, list_w, rh + 4, [0.07, 0.09, 0.15, 0.70], gui_scale);
                solid.push_border(list_left as f32 * gui_scale, (ry - 2) as f32 * gui_scale, list_w as f32 * gui_scale,
                    (rh + 4) as f32 * gui_scale, gui_scale, [0.75, 0.80, 0.94, 0.70]);
            }

            // Authentic 32×32 server favicon (`ScreenTexture::DynamicUiIcon`) or
            // `textures/misc/unknown_server.png` (`ServerListEntryNormal.java:132-136`)
            let icon_x = list_left + 2;
            let server_icon_tex = match row.favicon_key {
                Some(key) => ScreenTexture::DynamicUiIcon(key),
                None => ScreenTexture::UnknownServer,
            };
            push_scaled_textured_rect(
                server_icon_batches.batch_mut(server_icon_tex),
                icon_x,
                ry,
                32,
                32,
                [0.0, 0.0, 1.0, 1.0],
                WHITE,
                gui_scale,
            );
            // Vanilla hover join/reorder overlay from `textures/gui/server_selection.png`
            if is_hovered {
                push_scaled_rect(
                    &mut hover_overlay_solid,
                    icon_x,
                    ry,
                    32,
                    32,
                    [160.0 / 255.0, 144.0 / 255.0, 144.0 / 255.0, 160.0 / 255.0],
                    gui_scale,
                );
                let icon_hovered = mouse_gui.is_some_and(|(mx, my)| {
                    mx >= icon_x && mx < icon_x + 32 && my >= ry && my < ry + 32
                });
                let arrow_v: u32 = if icon_hovered { 32 } else { 0 };
                push_scaled_textured_rect(
                    &mut server_selection_list,
                    icon_x,
                    ry,
                    32,
                    32,
                    sprite_uv(0, arrow_v, 32, 32),
                    WHITE,
                    gui_scale,
                );
            }

            // Ping signal bars (`ServerListEntryNormal.java:125`: `slot_x + list_w - 15 = list_right - 13`)
            let ping_x = list_right - 13;
            push_scaled_textured_rect(
                &mut icons_list,
                ping_x,
                ry,
                10,
                8,
                ping_icon_uv(row.ping_ms),
                WHITE,
                gui_scale,
            );

            // Row text: server name, player count, MOTD (up to 2 lines, fallback to IP, ASCII + Cyrillic)
            let text_x = icon_x + 35;
            let name = if row.name.is_empty() {
                row.ip.as_str()
            } else {
                row.name.as_str()
            };
            crate::quad::push_unicode_text(
                &mut text_list,
                &mut text_unicode04,
                Some(&mut text_decor_solid),
                (text_x as f32) * gui_scale,
                ((ry + 1) as f32) * gui_scale,
                gui_scale,
                name,
                WHITE,
                true,
            );

            if !row.players_text.is_empty() {
                let pw = measure_unicode_text(1.0, &row.players_text);
                // Exact ServerListEntryNormal.java:83: `slot_x + list_w - pw - 15 - 2 = list_right - 15 - pw`
                let px = ((list_right - 15) as f32) - pw;
                crate::quad::push_unicode_text(
                    &mut text_list,
                    &mut text_unicode04,
                    Some(&mut text_decor_solid),
                    px * gui_scale,
                    ((ry + 1) as f32) * gui_scale,
                    gui_scale,
                    &row.players_text,
                    GRAY_TEXT,
                    false,
                );
            }

            let motd_source = if row.motd.is_empty() {
                row.ip.as_str()
            } else {
                row.motd.as_str()
            };
            for (line_idx, line) in motd_source.lines().take(2).enumerate() {
                let line_y = ry + 12 + (line_idx as i32) * 9;
                crate::quad::push_unicode_text(
                    &mut text_list,
                    &mut text_unicode04,
                    Some(&mut text_decor_solid),
                    (text_x as f32) * gui_scale,
                    (line_y as f32) * gui_scale,
                    gui_scale,
                    line,
                    GRAY_TEXT,
                    false,
                );
            }
        }

        // Exact vanilla `ServerListEntryLanScan.drawEntry` (`ServerListEntryLanScan.java:10-39`):
        // non-selectable centered "Scanning for games on your local network" + 300ms spinner below server rows.
        if let Some(now_ms) = lan_scan_ms {
            let ry = top + 4 + (rows.len() as i32) * MULTIPLAYER_ROW_HEIGHT - scroll;
            let rh = MULTIPLAYER_ROW_HEIGHT - 4;
            if ry >= top && ry + rh <= bottom {
                let scan_y = ry + rh / 2 - 4;
                let scan_label = tr(
                    "lanServer.scanning",
                    "Scanning for games on your local network",
                );
                let scan_w = measure_unicode_text(1.0, &scan_label);
                crate::quad::push_unicode_text(
                    &mut text_list,
                    &mut text_unicode04,
                    Some(&mut text_decor_solid),
                    ((gui_width as f32) * 0.5 - scan_w * 0.5) * gui_scale,
                    (scan_y as f32) * gui_scale,
                    gui_scale,
                    &scan_label,
                    WHITE,
                    false,
                );
                let spinner = lan_scan_spinner_frame(now_ms);
                let spin_w = measure_unicode_text(1.0, spinner);
                crate::quad::push_unicode_text(
                    &mut text_list,
                    &mut text_unicode04,
                    Some(&mut text_decor_solid),
                    ((gui_width as f32) * 0.5 - spin_w * 0.5) * gui_scale,
                    ((scan_y + 9) as f32) * gui_scale,
                    gui_scale,
                    spinner,
                    GRAY_TEXT,
                    false,
                );
            }
        }
    }

    // 3. Push server icons, hover tint, selection arrows, ping bar icons & row text before header/footer overlays
    for (icon_tex, icon_list) in server_icon_batches.batches {
        out.push(icon_tex, icon_list);
    }
    out.push(ScreenTexture::Solid, hover_overlay_solid);
    out.push(ScreenTexture::ServerSelection, server_selection_list);
    out.push(ScreenTexture::GuiIcons, icons_list);
    out.push(ScreenTexture::FontAscii, text_list);
    out.push(ScreenTexture::FontUnicode04, text_unicode04);
    out.push(ScreenTexture::Solid, text_decor_solid);

    // 4. Top header (`0..top`) and bottom footer (`bottom..sh`) `options_background.png` overlays
    // (`GuiSlot.overlayBackground`: `64/255` tint, screen-aligned 32×32 tiles)
    {
        let overlay_bg = out.batch_mut(ScreenTexture::OptionsBackground);
        push_options_bg_tiled_region(overlay_bg, 0, 0, gui_width, top, gui_scale, false);
        if gui_height > bottom {
            push_options_bg_tiled_region(overlay_bg, 0, bottom, gui_width, gui_height - bottom, gui_scale, false);
        }
    }

    // 5. Exact vanilla 4px black edge shadows (`GuiSlot.java:180-191`) + scrollbar (`ServerSelectionList.java:67`)
    if bottom > top {
        let shadows = out.batch_mut(ScreenTexture::Solid);
        push_scaled_gradient_rect(shadows, 0, top, gui_width, 4, BLACK, TRANSPARENT_BLACK, gui_scale);
        push_scaled_gradient_rect(shadows, 0, bottom - 4, gui_width, 4, TRANSPARENT_BLACK, BLACK, gui_scale);

        if max_scroll > 0 {
            let vp_h = bottom - top;
            let content_h = ((total_rows as i32) * MULTIPLAYER_ROW_HEIGHT).max(1);
            let max_thumb = (vp_h - 8).max(1);
            let min_thumb = 32.min(max_thumb);
            let thumb_h = (((vp_h as i64) * (vp_h as i64) / (content_h as i64)) as i32)
                .clamp(min_thumb, max_thumb);
            let thumb_y = (top
                + ((scroll as i64) * ((vp_h - thumb_h).max(0) as i64) / (max_scroll as i64)) as i32)
                .clamp(top, bottom - thumb_h);
            let sb_x = (gui_width / 2 + 124 + 30).min((gui_width - 6).max(0));

            push_scaled_rect(shadows, sb_x, top, 6, vp_h, BLACK, gui_scale);
            push_scaled_rect(shadows, sb_x, thumb_y, 6, thumb_h, SELECTION_BORDER_GRAY, gui_scale);
            if thumb_h > 1 {
                push_scaled_rect(
                    shadows,
                    sb_x,
                    thumb_y,
                    5,
                    thumb_h - 1,
                    [192.0 / 255.0, 192.0 / 255.0, 192.0 / 255.0, 1.0],
                    gui_scale,
                );
            }
        }
    }

    // 6. Footer buttons (`widgets.png`)
    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for action in MULTIPLAYER_BUTTONS {
        let Some((bx, by, bw, bh)) = multiplayer_button_rect(res, action) else {
            continue;
        };
        let enabled = match action {
            MultiplayerAction::JoinSelected => has_valid_selection,
            MultiplayerAction::EditServer | MultiplayerAction::DeleteServer => {
                has_valid_selection && selected_is_editable
            }
            _ => true,
        };
        let uv = if !enabled {
            UV_BUTTON_DISABLED
        } else if hovered_action == Some(action) {
            UV_BUTTON_HOVERED
        } else {
            UV_BUTTON_NORMAL
        };
        push_vanilla_button_bg(widgets, bx, by, bw, bh, uv, gui_scale);
    }

    // 7. Title `"Play Multiplayer"` (`GuiMultiplayer.java:263`) + footer button labels
    let title = tr("multiplayer.title", "Play Multiplayer");
    crate::components::text::push_centered_title_screen(&mut out, gui_width, 20, &title, gui_scale);

    for (action, key, fallback) in [
        (MultiplayerAction::JoinSelected, "selectServer.select", "Join Server"),
        (MultiplayerAction::DirectConnect, "selectServer.direct", "Direct Connect"),
        (MultiplayerAction::AddServer, "selectServer.add", "Add Server"),
        (MultiplayerAction::EditServer, "selectServer.edit", "Edit"),
        (MultiplayerAction::DeleteServer, "selectServer.delete", "Delete"),
        (MultiplayerAction::Refresh, "selectServer.refresh", "Refresh"),
        (MultiplayerAction::Cancel, "gui.cancel", "Cancel"),
    ] {
        let Some((bx, by, bw, bh)) = multiplayer_button_rect(res, action) else {
            continue;
        };
        let enabled = match action {
            MultiplayerAction::JoinSelected => has_valid_selection,
            MultiplayerAction::EditServer | MultiplayerAction::DeleteServer => {
                has_valid_selection && selected_is_editable
            }
            _ => true,
        };
        let text_color = if !enabled {
            BUTTON_TEXT_DISABLED
        } else if hovered_action == Some(action) {
            BUTTON_TEXT_HOVERED
        } else {
            BUTTON_TEXT_NORMAL
        };
        let label = tr(key, fallback);
        push_centered_button_label(&mut out, bx, by, bw, bh, &label, text_color, gui_scale);
    }

    out.prune_empty();
    out
}
