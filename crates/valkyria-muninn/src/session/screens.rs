//! Screen lifecycle and deferred GUI packet delivery.

mod dialogs;
mod editors;
mod enchanting_book;
mod primary;

pub(crate) use primary::{ServerWindow, SessionScreen, WindowKind};

use super::GameSession;
use valkyria_inventory::OpenContainer;
use valkyria_protocol::ClientPacket;

/// Only an active QuickCraft gesture carries its button and visited slots.
/// The destination is always the current screen because changing it cancels the gesture.
pub(super) struct ContainerDrag {
    pub(super) button: u8,
    pub(super) slots: Vec<i16>,
}

impl GameSession {
    pub(super) fn begin_container_drag(&mut self, button: u8, first_slot: Option<i16>) {
        self.container_drag = Some(ContainerDrag {
            button,
            slots: first_slot.into_iter().collect(),
        });
    }

    pub(super) fn cancel_conflicting_drag(&mut self, pressed: u8) -> bool {
        if self.container_drag.as_ref().is_some_and(|drag| drag.button != pressed) {
            self.container_drag = None;
            true
        } else {
            false
        }
    }

    pub(super) fn drag_slots(&self) -> &[i16] {
        self.container_drag.as_ref().map_or(&[], |drag| &drag.slots)
    }

    pub(super) fn continuing_left_click(&self, slot: i16, right_click: bool) -> bool {
        !right_click
            && slot >= 0
            && slot == self.last_inv_click_slot
            && self.last_inv_click_button == 0
            && self.elapsed_secs - self.last_inv_click_time < 0.25
    }

    #[cfg(test)]
    pub(crate) fn screen(&self) -> &SessionScreen {
        &self.screen
    }

    pub(crate) fn is_pause_menu_open(&self) -> bool {
        matches!(self.screen, SessionScreen::PauseMenu)
    }

    pub(crate) fn window_kind(&self) -> Option<WindowKind> {
        self.screen.window_kind()
    }

    pub(crate) fn open_container(&self) -> Option<&OpenContainer> {
        self.screen.container()
    }

    #[cfg(test)]
    pub(crate) fn open_container_mut(&mut self) -> Option<&mut OpenContainer> {
        self.screen.container_mut()
    }

    /// The caller decides whether a transition needs a packet. Remote opens and
    /// respawns must never send a CloseWindow back to the server.
    pub(crate) fn set_screen(&mut self, next: SessionScreen) {
        self.reset_window_input();
        self.screen = next;
    }

    /// Clear gestures that cannot survive a window change. S2B inventory switches
    /// intentionally keep the stack attached to the cursor.
    fn reset_window_input(&mut self) {
        self.inventory.reset_drag();
        self.container_drag = None;
        self.last_inv_click_slot = -1;
        self.last_inv_click_time = -10.0;
        self.last_inv_click_button = 0;
        self.shift_clicked_slot = None;
        self.creative_scrolling = false;
    }

    pub(super) fn show_player_inventory(&mut self) {
        let next = if self.gamemode == 1 {
            self.sync_creative_hotbar();
            SessionScreen::Creative
        } else {
            SessionScreen::Inventory
        };
        self.set_screen(next);
    }

    /// An S2E clears the current inventory regardless of the ID. It does not
    /// acknowledge the close or dismiss a pause menu, chat or modal dialog.
    pub(super) fn close_server_window(&mut self) {
        self.inventory.cursor = None;
        if self.screen.window_id().is_some() {
            self.set_screen(SessionScreen::None);
        } else {
            self.reset_window_input();
        }
    }

    /// Join, respawn and death discard the screen and attached cursor silently.
    /// The death packet handler sends any required window close before this.
    pub(super) fn dismiss_player_screens(&mut self) {
        self.inventory.cursor = None;
        self.set_screen(SessionScreen::None);
        self.book_screen = None;
        self.sign_editor = None;
        self.command_block_screen = None;
        self.confirm_link_screen = None;
    }

    pub(super) fn has_modal_screen(&self) -> bool {
        self.dead_screen
            || self.pending_resource_pack_prompt.is_some()
            || self.confirm_link_screen.is_some()
            || self.win_game_screen.is_some()
            || self.command_block_screen.is_some()
            || self.sleeping
            || self.book_screen.is_some()
            || self.sign_editor.is_some()
            || self.achievements_screen.is_some()
            || self.stats_screen.is_some()
    }

    pub fn any_screen_open(&self) -> bool {
        self.has_modal_screen() || !self.spawned || self.overlay_open || self.screen.is_open()
    }

    /// Sends a GUI-triggered packet (`C0E`, `C0D`, `C10`, `C11`, `C17` anvil, `C0B` inv/sleep),
    /// queuing it until the start of the next 20Hz tick when `defer_gui_packets` is active so
    /// GUI packets ALWAYS precede `C03..C06` (exact vanilla `Minecraft.runTick()`, zero GrimAC `Post`).
    #[inline]
    pub(crate) fn send_gui_packet(&mut self, pkt: ClientPacket) {
        if self.defer_gui_packets && self.spawned && !self.dead_screen {
            self.pending_gui_packets.push(pkt);
        } else {
            let _ = self.client.send(pkt);
        }
    }

    /// Flushes all queued GUI packets in FIFO order before tick movement packets (`C03..C06`).
    pub fn flush_pending_gui_packets(&mut self) {
        if self.pending_gui_packets.is_empty() {
            return;
        }
        let queued = std::mem::take(&mut self.pending_gui_packets);
        for pkt in queued {
            let _ = self.client.send(pkt);
        }
    }

    pub fn close_active_screen(&mut self) {
        self.extras.selection = Default::default();
        self.confirm_link_screen = None;
        if let Some((pending, _)) = self.pending_resource_pack_prompt.take() {
            let _ = self.client.send(ClientPacket::ResourcePackStatus {
                hash: pending.hash,
                result: 1, // DECLINED
            });
        }
        if self.win_game_screen.take().is_some() {
            let _ = self.client.send(ClientPacket::ClientStatus(0));
        }
        if self.sleeping {
            self.sleeping = false;
            self.sleep_ticks = 0;
            self.sleep_bed_pos = None;
            self.chat_input.clear_input();
            self.chat.reset_scroll();
            self.send_gui_packet(ClientPacket::EntityAction {
                entity_id: self.self_entity_id,
                action_id: 2, // STOP_SLEEPING
                action_param: 0,
            });
        }
        if let Some(sign) = self.sign_editor.take() {
            self.send_sign_update(sign.block_pos, sign.lines);
        }
        if matches!(self.screen, SessionScreen::ChatInput) {
            // Exact vanilla `GuiChat.onGuiClosed` (`GuiChat.java:53-56`)
            self.chat.reset_scroll();
        }
        if let Some(window_id) = self.screen.window_id() {
            self.send_gui_packet(ClientPacket::CloseWindow(window_id));
        }
        self.inventory.cursor = None;
        self.set_screen(SessionScreen::None);
        for slot in 0..=4 {
            self.inventory.slots[slot] = None;
        }
        self.book_screen = None;
        self.command_block_screen = None;
        self.achievements_screen = None;
        self.stats_screen = None;
        self.tab_complete.reset();
    }
}
