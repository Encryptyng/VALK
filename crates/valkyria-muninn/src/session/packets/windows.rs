//! Server-driven container, slot and transaction state.

use crate::item_icons::to_slot_item;
use crate::session::GameSession;
use crate::session::screens::ServerWindow;
use crate::session::{SessionScreen, WindowKind};
use valkyria_chat::spans_to_plain_text;
use valkyria_inventory::OpenContainer;
use valkyria_nbt::ItemStack;
use valkyria_protocol::ClientPacket;
use valkyria_ui::book_and_tooltips::format_enchantment_line;
use valkyria_ui::containers_ui::{CreativeTab, FurnaceState};
use valkyria_ui::extra_containers_ui::{
    AnvilUiState, BeaconUiState, BrewingUiState, EnchantingUiState, HorseInventoryState, MerchantUiState,
};

impl GameSession {
    pub(super) fn handle_open_window_packet(
        &mut self,
        window_id: u8,
        window_type: String,
        title_json: String,
        slot_count: u8,
        entity_id: Option<i32>,
    ) {
        let title = spans_to_plain_text(&self.parse_chat_json_localized(&title_json));
        let kind = WindowKind::from_type(&window_type);
        let title_or = |fallback: &str| {
            if title.is_empty() {
                fallback.to_owned()
            } else {
                title.clone()
            }
        };
        // Reset container UI state on fresh S2D OpenWindow & populate live player/title state
        self.furnace_state = FurnaceState {
            title: title_or("Furnace"),
            ..FurnaceState::default()
        };
        self.anvil_state = AnvilUiState {
            player_level: self.xp_level,
            creative_mode: self.gamemode == 1,
            ..AnvilUiState::default()
        };
        self.enchanting_state = EnchantingUiState {
            title: title_or("Enchant"),
            player_level: self.xp_level,
            creative_mode: self.gamemode == 1,
            lapis_count: 0,
            ..EnchantingUiState::default()
        };
        self.brewing_state = BrewingUiState {
            title: title_or("Brewing Stand"),
            ..BrewingUiState::default()
        };
        let beacon_hint_ids: [i16; 4] = [388, 264, 266, 265];
        self.beacon_state = BeaconUiState {
            payment_hint_icons: std::array::from_fn(|i| {
                let st = ItemStack {
                    item_id: beacon_hint_ids[i],
                    count: 1,
                    damage: 0,
                    nbt: None,
                };
                Some(to_slot_item(
                    &st,
                    &self.block_atlas,
                    &self.item_atlas,
                    Some(&self.block_icon_atlas),
                ))
            }),
            ..BeaconUiState::default()
        };
        self.merchant_state = MerchantUiState {
            title: title_or("Villager"),
            recipes: Vec::new(),
            selected_recipe: 0,
        };
        // Vanilla EntityHorse: only standard Horse (horse_type == 0) wears armor; Donkey (1)/Mule (2) do not!
        let horse_can_wear_armor = entity_id
            .and_then(|eid| self.extended_entities.state(eid))
            .and_then(|st| st.horse())
            .map(|h| h.horse_type == valkyria_entities::living_state::HorseType::Horse)
            .unwrap_or(slot_count <= 2);
        self.horse_state = HorseInventoryState {
            title: title_or("Horse"),
            has_chest: slot_count > 2,
            can_wear_armor: horse_can_wear_armor,
        };
        let mut container = OpenContainer::open_for_player(
            window_id,
            window_type,
            title,
            kind.slot_count(slot_count),
            &self.inventory,
        );
        container.horse_can_wear_armor = horse_can_wear_armor;
        container.anvil_can_take = self.gamemode == 1;
        self.inventory.cursor = None;
        self.set_screen(SessionScreen::Window(ServerWindow::new(kind, container, entity_id)));
    }

    pub(in crate::session) fn handle_set_slot_packet(&mut self, window_id: i8, slot: i16, item: Option<ItemStack>) {
        self.extras.heads.dirty = true;
        let wid_u8 = window_id as u8;
        if window_id == -1 {
            self.inventory.apply_set_slot(window_id, slot, item);
        } else if window_id == 0 {
            // Exact vanilla `NetHandlerPlayClient.handleSetSlot` (`NetHandlerPlayClient.java:874-889`):
            // - Hotbar slots `36..=44` ALWAYS apply and trigger 5-tick `animationsToGo` pop when count increases.
            // - Other `window_id == 0` slots are ignored while viewing a non-Survival Creative tab!
            let creative_non_inv_tab =
                self.screen.is_creative() && self.creative_state.active_tab != CreativeTab::SurvivalInventory;
            let is_hotbar = (36..=44).contains(&slot);
            if is_hotbar || !creative_non_inv_tab {
                let held_slot = 36 + self.inventory.selected_hotbar as i16;
                let prev_held = self.inventory.held_item().cloned();
                if is_hotbar {
                    let prev_slot_count = self
                        .inventory
                        .slots
                        .get(slot as usize)
                        .and_then(|s| s.as_ref())
                        .map(|s| s.count)
                        .unwrap_or(0);
                    if let Some(ref incoming) = item
                        && incoming.count > 0
                        && prev_slot_count < incoming.count
                    {
                        self.hotbar_pop_ticks[(slot - 36) as usize] = 5;
                    }
                }
                self.inventory.apply_set_slot(window_id, slot, item.clone());
                if slot == held_slot {
                    self.usable_items.clear_item_use();
                    if prev_held != self.inventory.held_item().cloned() {
                        self.refresh_held_item_tooltip();
                    }
                }
                // Mirror window_id == 0 player inventory updates (`9..=44`) into active open_container
                if (9..=44).contains(&slot)
                    && let Some(c) = self.screen.container_mut()
                {
                    let lower_idx = c.container_slots().len() + (slot as usize - 9);
                    if lower_idx < c.slots.len() {
                        c.slots[lower_idx] = item;
                    }
                }
                if self.screen.is_creative() {
                    self.sync_creative_hotbar();
                }
            }
        } else if let Some(c) = self.screen.container_mut()
            && c.window_id == wid_u8
        {
            c.apply_set_slot(window_id, slot, item, &mut self.inventory);
            self.sync_window_slots(Some(slot));
        }
    }

    pub(super) fn handle_window_items_packet(&mut self, window_id: u8, items: Vec<Option<ItemStack>>) {
        self.extras.heads.dirty = true;
        if window_id == 0 {
            let prev_held = self.inventory.held_item().cloned();
            self.inventory.apply_window_items(window_id, items);
            self.usable_items.clear_item_use();
            if prev_held != self.inventory.held_item().cloned() {
                self.refresh_held_item_tooltip();
            }
            // Mirror lower 36 player slots (`9..=44`) into any currently open container
            if let Some(c) = self.screen.container_mut() {
                let container_len = c.container_slots().len();
                for pslot in 9..=44usize {
                    let lower_idx = container_len + (pslot - 9);
                    if let (Some(dst), Some(src)) = (c.slots.get_mut(lower_idx), self.inventory.slots.get(pslot)) {
                        *dst = src.clone();
                    }
                }
            }
            if self.screen.is_creative() {
                self.sync_creative_hotbar();
            }
        } else if let Some(c) = self.screen.container_mut()
            && c.window_id == window_id
        {
            c.apply_window_items(window_id, items, &mut self.inventory);
            self.sync_window_slots(None);
        }
    }

    /// Keep the S2F single-slot and S30 full-window paths in sync.
    fn sync_window_slots(&mut self, changed_slot: Option<i16>) {
        let SessionScreen::Window(window) = &self.screen else {
            return;
        };
        match (window.kind, changed_slot) {
            (WindowKind::Anvil, None | Some(0)) => {
                let input = window
                    .container
                    .slots
                    .first()
                    .and_then(Option::as_ref)
                    .map(|stack| self.anvil_slot0_item(stack));
                self.anvil_state.sync_input_slot(input.as_ref());
                // GuiRepair sends MC|ItemName whenever slot 0 receives an item.
                if input.is_some() {
                    self.send_anvil_rename();
                }
            }
            (WindowKind::EnchantingTable, None | Some(1)) => {
                self.enchanting_state.lapis_count = window
                    .container
                    .slots
                    .get(1)
                    .and_then(Option::as_ref)
                    .filter(|stack| stack.item_id == 351 && stack.damage == 4)
                    .map(|stack| stack.count.clamp(0, 255) as u8)
                    .unwrap_or(0);
            }
            _ => {}
        }
    }

    pub(super) fn refresh_anvil_affordability(&mut self) {
        if let Some(window) = self.screen.container_mut() {
            let cost = self.anvil_state.maximum_cost;
            window.anvil_can_take = self.gamemode == 1 || ((1..40).contains(&cost) && self.xp_level >= cost);
        }
    }

    pub(super) fn handle_window_property_packet(&mut self, window_id: u8, property: i16, value: i16) {
        if self.open_container().is_some_and(|c| c.window_id == window_id) {
            if self.window_kind() == Some(WindowKind::Furnace) {
                match property {
                    0 => self.furnace_state.burn_time = value.max(0) as u16,
                    1 => self.furnace_state.burn_duration = value.max(0) as u16,
                    2 => self.furnace_state.cook_time = value.max(0) as u16,
                    3 => self.furnace_state.total_cook_time = value.max(0) as u16,
                    _ => {}
                }
            } else if self.window_kind() == Some(WindowKind::EnchantingTable) {
                match property {
                    0..=2 => {
                        if let Some(opt) = self.enchanting_state.options.get_mut(property as usize) {
                            opt.level_cost = value.max(0) as u16;
                        }
                    }
                    3 => {
                        self.enchanting_state.xp_seed = value as i32;
                    }
                    4..=6 => {
                        let idx = (property - 4) as usize;
                        // Vanilla `ContainerEnchantment.java:155`: packs `effectId | (level << 8)`
                        if let Some(opt) = self.enchanting_state.options.get_mut(idx) {
                            opt.clue_name = if value >= 0 {
                                let raw = value as u16;
                                let ench_id = raw & 0xFF;
                                let ench_lvl = ((raw >> 8) & 0xFF) as i16;
                                format_enchantment_line(ench_id, ench_lvl.max(1))
                            } else {
                                None
                            };
                        }
                    }
                    _ => {}
                }
            } else if self.window_kind() == Some(WindowKind::BrewingStand) {
                if property == 0 {
                    self.brewing_state.brew_time = value.max(0) as u16;
                }
            } else if self.window_kind() == Some(WindowKind::Anvil) && property == 0 {
                self.anvil_state.maximum_cost = value as i32;
                self.refresh_anvil_affordability();
            } else if self.window_kind() == Some(WindowKind::Beacon) {
                match property {
                    0 => self.beacon_state.levels = value.clamp(0, 4) as u8,
                    1 => self.beacon_state.primary_effect = value.max(0) as u8,
                    2 => self.beacon_state.secondary_effect = value.max(0) as u8,
                    _ => {}
                }
            }
        }
    }

    pub(super) fn handle_held_item_change_packet(&mut self, slot: i8) {
        if (0..=8).contains(&slot) {
            let s = slot as u8;
            if self.inventory.selected_hotbar != s {
                self.inventory.select_hotbar(s);
                self.usable_items.clear_item_use();
                self.refresh_held_item_tooltip();
            }
        }
    }

    pub(super) fn handle_confirm_transaction_packet(&mut self, window_id: u8, action_number: i16, accepted: bool) {
        // Vanilla `NetHandlerPlayClient.java:898-906`: only reply C0F for window 0 or currently open window
        let matches_open = window_id == 0 || self.open_container().is_some_and(|c| c.window_id == window_id as u8);
        if !accepted && matches_open {
            let _ = self.client.send(ClientPacket::ConfirmTransaction {
                window_id,
                action_number,
                accepted: true,
            });
        }
    }
}
