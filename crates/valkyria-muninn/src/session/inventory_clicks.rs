//! Inventory, Creative, Chest, Anvil, Crafting, and extra-container click, drag, and hotkey handlers.



use crate::session::{SessionScreen, WindowKind};
use crate::item_icons::{to_slot_item, to_slot_item_with_advanced};
use valkyria_chat::strip_formatting;
use valkyria_entities::EntityKind;
use valkyria_inventory::{
    ClickMode, can_add_item_to_slot, click_slot, is_potion_ingredient, is_valid_player_slot_item,
    items_match, player_slot_stack_limit,
};
use valkyria_inventory::recipes::is_furnace_fuel;
use valkyria_nbt::ItemStack;
use valkyria_protocol::{ClientPacket, c17_beacon, c17_item_name, c17_trade_select};
use valkyria_ui::{
    PauseAction, ScaledResolution, SlotItem, chest_slot_at, inventory_origin, pause_button_at,
};
use valkyria_ui::achievements_and_stats::{
    AchievementsScreenState, StatsScreenState,
};
use valkyria_ui::book_and_tooltips::vanilla_item_display_name;
use valkyria_ui::containers_ui::{
    CRAFTING_SLOT_POSITIONS, CreativeClickAction, CreativeTab,
    FURNACE_SLOT_POSITIONS, crafting_slot_at, creative_catalog_item_at_with_origin,
    creative_click_at_with_origin, creative_origin, creative_scrollbar_set_from_res_mouse_y,
    creative_hotbar_slot_pos, creative_survival_slot_pos, furnace_slot_at,
};
use valkyria_ui::extra_containers_ui::{
    ANVIL_SLOT_POSITIONS, BEACON_SLOT_POSITIONS, beacon_origin,
    BREWING_SLOT_POSITIONS, BeaconAction, DISPENSER_SLOT_POSITIONS, ENCHANTING_SLOT_POSITIONS,
    EnchantingAction, hopper_origin, HOPPER_SLOT_POSITIONS,
    MERCHANT_SLOT_POSITIONS, MerchantAction, anvil_click_name_field, anvil_slot_at,
    beacon_click_at_with_slots, beacon_slot_at, brewing_slot_at, dispenser_slot_at, enchanting_click_at, enchanting_slot_at,
    hopper_slot_at, horse_slot_at, horse_slot_pos, merchant_click_at,
    merchant_slot_at,
};
use valkyria_ui::screens::{
    INVENTORY_SLOT_POSITIONS, chest_layout,
    chest_slot_pos, inventory_slot_at,
};
use super::GameSession;

impl GameSession {
    /// Apply a local slot change and queue its matching C0E in the same order.
    /// Only a server window supplies an external slot list. Creative actions
    /// are handled separately using C10 diffs.
    fn click_and_send(&mut self, slot: i16, button: i8, mode: ClickMode) {
        let request = click_slot(&mut self.inventory, self.screen.container_mut(), slot, button, mode);
        self.send_gui_packet(ClientPacket::ClickWindow {
            window_id: request.window_id,
            slot: request.slot,
            button: request.button,
            action_number: request.action_number,
            mode: request.mode,
            clicked_item: request.clicked_item,
        });
    }

    pub fn open_player_inventory(&mut self) {
        // Vanilla `Minecraft.java`: pressing E while mounted on a Horse sends C0B(OPEN_INVENTORY = 6)
        if self.riding.is_riding()
            && self
                .riding
                .mounted_vehicle_id()
                .and_then(|mount_id| self.entities.get(mount_id))
                .is_some_and(|e| matches!(e.kind, EntityKind::Mob(100)))
        {
            self.send_gui_packet(ClientPacket::EntityAction {
                entity_id: self.self_entity_id,
                action_id: 6, // OPEN_INVENTORY
                action_param: 0,
            });
            return;
        }
        self.send_gui_packet(ClientPacket::ClientStatus(2)); // OPEN_INVENTORY_ACHIEVEMENT
        self.show_player_inventory();
    }

    #[inline]
    pub(super) fn empty_armor_slot_uvs(&self) -> [[f32; 4]; 4] {
        let uv = |name: &str| {
            let t = self.item_atlas.get(name);
            [t.u0, t.v0, t.u1, t.v1]
        };
        [
            uv("empty_armor_slot_helmet"),
            uv("empty_armor_slot_chestplate"),
            uv("empty_armor_slot_leggings"),
            uv("empty_armor_slot_boots"),
        ]
    }

    pub fn sync_creative_hotbar(&mut self) {
        self.creative_state.empty_armor_uvs = Some(self.empty_armor_slot_uvs());
        for i in 0..9 {
            self.creative_state.hotbar[i] = match &self.inventory.slots[36 + i] {
                Some(stack) => to_slot_item(
                    stack,
                    &self.block_atlas,
                    &self.item_atlas,
                    Some(&self.block_icon_atlas),
                ),
                None => SlotItem::default(),
            };
        }
        if self.creative_state.survival_slots.len() < 36 {
            self.creative_state
                .survival_slots
                .resize(36, SlotItem::default());
        }
        for slot in 5..=35 {
            self.creative_state.survival_slots[slot] = match &self.inventory.slots[slot] {
                Some(stack) => to_slot_item(
                    stack,
                    &self.block_atlas,
                    &self.item_atlas,
                    Some(&self.block_icon_atlas),
                ),
                None => SlotItem::default(),
            };
        }
    }

    /// One creative operation can affect multiple slots. Preserve slot order on the wire.
    fn send_changed_creative_slots(&self, before: &[Option<ItemStack>]) {
        for (slot, (previous, current)) in before.iter().zip(&self.inventory.slots).enumerate() {
            if current != previous {
                let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                    slot: slot as i16,
                    item: current.clone(),
                });
            }
        }
    }

    pub fn handle_creative_click(
        &mut self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        right_click: bool,
        shift_down: bool,
    ) {
        let pressed_btn = if right_click { 1u8 } else { 0u8 };
        if self.cancel_conflicting_drag(pressed_btn) {
            return;
        }
        let max_stack_for = |id: i16| -> u8 { valkyria_nbt::max_stack_size(id) as u8 };
        let is_valid_armor_slot = |slot: usize, item_id: i16| -> bool {
            match slot {
                5 => matches!(item_id, 298 | 302 | 306 | 310 | 314 | 86 | 397), // Helmet / Pumpkin / Skull
                6 => matches!(item_id, 299 | 303 | 307 | 311 | 315),            // Chestplate
                7 => matches!(item_id, 300 | 304 | 308 | 312 | 316),            // Leggings
                8 => matches!(item_id, 301 | 305 | 309 | 313 | 317),            // Boots
                _ => true,
            }
        };

        let (gui_left, gui_top) = creative_origin(resolution);
        let Some(action) = creative_click_at_with_origin(resolution, gui_left, gui_top, &self.creative_state, mouse_x_px, mouse_y_px) else {
            return;
        };
        match action {
            CreativeClickAction::ClickOutside => {
                // Vanilla GuiContainerCreative.java:68-86: clicking outside drops & clears cursor via C10(-1, stack)!
                if let Some(mut cur) = self.inventory.cursor.take() {
                    let drop_stack = if right_click && cur.count > 1 {
                        cur.count -= 1;
                        let one = ItemStack {
                            item_id: cur.item_id,
                            count: 1,
                            damage: cur.damage,
                            nbt: cur.nbt.clone(),
                        };
                        self.inventory.cursor = Some(cur);
                        one
                    } else {
                        cur
                    };
                    let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                        slot: -1,
                        item: Some(drop_stack),
                    });
                }
            }
            CreativeClickAction::ClickEmptyCatalogSlot => {
                // Vanilla GuiContainerCreative.java:145-165: clicking empty catalog slot deletes cursor item!
                self.inventory.cursor = None;
            }
            CreativeClickAction::SelectTab(tab) => {
                // Vanilla only switches Creative tabs on LMB!
                if !right_click {
                    self.creative_state.select_tab(tab);
                    self.sync_creative_hotbar();
                }
            }
            CreativeClickAction::PickCatalogItem { item_id, damage } => {
                let id_i16 = item_id as i16;
                let dmg_i16 = damage as i16;
                let max_sz = max_stack_for(id_i16);
                let cat_ench = creative_catalog_item_at_with_origin(resolution, gui_left, gui_top, &self.creative_state, mouse_x_px, mouse_y_px)
                    .and_then(|c| c.enchantment);
                let build_stack = |count: u8| -> ItemStack {
                    let nbt = cat_ench.map(|(eid, lvl)| {
                        let mut root = valkyria_nbt::NbtCompound::new();
                        let mut e_tag = valkyria_nbt::NbtCompound::new();
                        e_tag.insert("id", valkyria_nbt::NbtTag::Short(eid as i16));
                        e_tag.insert("lvl", valkyria_nbt::NbtTag::Short(lvl));
                        let key = if id_i16 == 403 {
                            "StoredEnchantments"
                        } else {
                            "ench"
                        };
                        root.insert(
                            key,
                            valkyria_nbt::NbtTag::List(vec![valkyria_nbt::NbtTag::Compound(e_tag)]),
                        );
                        root
                    });
                    ItemStack {
                        item_id: id_i16,
                        count: count.clamp(1, max_sz),
                        damage: dmg_i16,
                        nbt,
                    }
                };

                // Exact vanilla GuiContainerCreative.java:145-165: preserve NBT comparison so enchanted
                // books & custom-NBT catalog items stack/replace accurately.
                let expected_nbt = build_stack(1).nbt;
                if let Some(cur) = &mut self.inventory.cursor {
                    if cur.item_id == id_i16 && cur.damage == dmg_i16 && cur.nbt == expected_nbt {
                        if right_click {
                            if cur.count <= 1 {
                                self.inventory.cursor = None;
                            } else {
                                cur.count -= 1;
                            }
                        } else if shift_down {
                            cur.count = max_sz;
                        } else if cur.count < max_sz {
                            cur.count += 1;
                        }
                    } else {
                        // Clicking a DIFFERENT catalog item while holding cursor item deletes cursor item!
                        self.inventory.cursor = None;
                    }
                } else {
                    let count = if shift_down { max_sz } else { 1 };
                    self.inventory.cursor = Some(build_stack(count));
                }
                if self.creative_state.active_tab == CreativeTab::Search {
                    self.creative_state.clear_search_on_next_type = true;
                }
            }
            CreativeClickAction::ClickHotbarSlot(slot_idx) => {
                if slot_idx < 9 {
                    let inventory_slot = 36 + slot_idx;
                    if !shift_down
                        && self.container_drag.is_none()
                        && self.creative_state.active_tab == CreativeTab::SurvivalInventory
                        && let Some(cur) = self.inventory.cursor.clone()
                        && self.can_drag_into_slot(inventory_slot as i16, &cur)
                    {
                        self.begin_container_drag(u8::from(right_click), Some(inventory_slot as i16));
                        return;
                    }
                    if shift_down {
                        if self.creative_state.active_tab == CreativeTab::SurvivalInventory {
                            // Vanilla GuiContainerCreative.java:103-107: Shift+Click in Survival tab
                            // delegates to ContainerPlayer.slotClick + detectAndSendChanges (C10 diff).
                            let before = self.inventory.slots.clone();
                            let _ = click_slot(
                                &mut self.inventory,
                                None,
                                inventory_slot as i16,
                                if right_click { 1 } else { 0 },
                                ClickMode::QuickMove,
                            );
                            self.send_changed_creative_slots(&before);
                        } else {
                            // Vanilla Creative non-survival tab: Shift+Click hotbar slot clears it!
                            self.inventory.slots[inventory_slot] = None;
                            let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                                slot: inventory_slot as i16,
                                item: None,
                            });
                        }
                    } else if right_click {
                        match (&mut self.inventory.cursor, &mut self.inventory.slots[inventory_slot]) {
                            (Some(cur), None) => {
                                let placed = ItemStack {
                                    item_id: cur.item_id,
                                    count: 1,
                                    damage: cur.damage,
                                    nbt: cur.nbt.clone(),
                                };
                                self.inventory.slots[inventory_slot] = Some(placed.clone());
                                if cur.count <= 1 {
                                    self.inventory.cursor = None;
                                } else {
                                    cur.count -= 1;
                                }
                                let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                                    slot: inventory_slot as i16,
                                    item: Some(placed),
                                });
                            }
                            (Some(cur), Some(existing))
                                if cur.item_id == existing.item_id
                                    && cur.damage == existing.damage
                                    && cur.nbt == existing.nbt =>
                            {
                                let max_sz = max_stack_for(existing.item_id);
                                if existing.count < max_sz {
                                    existing.count += 1;
                                    if cur.count <= 1 {
                                        self.inventory.cursor = None;
                                    } else {
                                        cur.count -= 1;
                                    }
                                    let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                                        slot: inventory_slot as i16,
                                        item: self.inventory.slots[inventory_slot].clone(),
                                    });
                                }
                            }
                            (None, Some(existing)) => {
                                let take = existing.count.div_ceil(2);
                                let rem = existing.count - take;
                                let picked = ItemStack {
                                    item_id: existing.item_id,
                                    count: take,
                                    damage: existing.damage,
                                    nbt: existing.nbt.clone(),
                                };
                                self.inventory.cursor = Some(picked);
                                if rem == 0 {
                                    self.inventory.slots[inventory_slot] = None;
                                } else {
                                    existing.count = rem;
                                }
                                let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                                    slot: inventory_slot as i16,
                                    item: self.inventory.slots[inventory_slot].clone(),
                                });
                            }
                            _ => {
                                let new_item = self.inventory.cursor.take();
                                let prev = std::mem::replace(
                                    &mut self.inventory.slots[inventory_slot],
                                    new_item.clone(),
                                );
                                self.inventory.cursor = prev;
                                let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                                    slot: inventory_slot as i16,
                                    item: new_item,
                                });
                            }
                        }
                    } else {
                        // LMB: merge matching stacks or swap
                        let merged = match (&mut self.inventory.cursor, &mut self.inventory.slots[inventory_slot]) {
                            (Some(cur), Some(existing))
                                if cur.item_id == existing.item_id
                                    && cur.damage == existing.damage
                                    && cur.nbt == existing.nbt =>
                            {
                                let max_sz = max_stack_for(existing.item_id);
                                let room = max_sz.saturating_sub(existing.count);
                                if room > 0 {
                                    let add = room.min(cur.count);
                                    existing.count += add;
                                    if cur.count <= add {
                                        self.inventory.cursor = None;
                                    } else {
                                        cur.count -= add;
                                    }
                                    let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                                        slot: inventory_slot as i16,
                                        item: self.inventory.slots[inventory_slot].clone(),
                                    });
                                    true
                                } else {
                                    false
                                }
                            }
                            _ => false,
                        };
                        if !merged {
                            let new_item = self.inventory.cursor.take();
                            let prev = std::mem::replace(
                                &mut self.inventory.slots[inventory_slot],
                                new_item.clone(),
                            );
                            self.inventory.cursor = prev;
                            let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                                slot: inventory_slot as i16,
                                item: new_item,
                            });
                        }
                    }
                    self.sync_creative_hotbar();
                }
            }
            CreativeClickAction::ClearHotbar => {
                // Vanilla GuiContainerCreative.java:87-93: Shift+Click trash wipes ALL 45 slots (`0..45`,
                // including 2x2 craft grid & armor slots) and sends C10(slot, None) for each!
                if shift_down {
                    self.inventory.cursor = None;
                    for slot in 0..self.inventory.slots.len() {
                        self.inventory.slots[slot] = None;
                        let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                            slot: slot as i16,
                            item: None,
                        });
                    }
                    self.sync_creative_hotbar();
                } else if self.inventory.cursor.is_some() {
                    self.inventory.cursor = None;
                }
            }
            CreativeClickAction::DragScrollbar(ratio) => {
                self.creative_state.scroll_ratio = ratio.clamp(0.0, 1.0);
                self.creative_scrolling = true;
            }
            CreativeClickAction::FocusSearchBar => {
                self.creative_state.search_focused = true;
            }
            CreativeClickAction::ClickSurvivalSlot(slot) => {
                if slot < self.inventory.slots.len() {
                    // Reject non-armor items in armor slots 5..=8 when placing (allow shift-click take-out)!
                    if !shift_down
                        && let Some(cur) = &self.inventory.cursor
                        && !is_valid_armor_slot(slot, cur.item_id)
                    {
                        return;
                    }
                    if !shift_down
                        && self.container_drag.is_none()
                        && let Some(cur) = self.inventory.cursor.clone()
                        && self.can_drag_into_slot(slot as i16, &cur)
                    {
                        self.begin_container_drag(u8::from(right_click), Some(slot as i16));
                        return;
                    }
                    if shift_down {
                        // Exact vanilla GuiContainerCreative.java:103-107 (`detectAndSendChanges`):
                        // quick-move via ContainerPlayer logic and send C10 ONLY for slots that changed!
                        let before = self.inventory.slots.clone();
                        let _ = click_slot(
                            &mut self.inventory,
                            None,
                            slot as i16,
                            if right_click { 1 } else { 0 },
                            ClickMode::QuickMove,
                        );
                        self.send_changed_creative_slots(&before);
                    } else if right_click {
                        let _ = click_slot(&mut self.inventory, None, slot as i16, 1, ClickMode::Pickup);
                        let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                            slot: slot as i16,
                            item: self.inventory.slots[slot].clone(),
                        });
                    } else {
                        let _ = click_slot(&mut self.inventory, None, slot as i16, 0, ClickMode::Pickup);
                        let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                            slot: slot as i16,
                            item: self.inventory.slots[slot].clone(),
                        });
                    }
                    self.sync_creative_hotbar();
                }
            }
        }
    }

    /// Handles container keyboard hotkeys (`1..9` swap/copy, `Q`/`Ctrl+Q` throw, Middle-click clone)
    /// while Inventory, Creative, Chest, or any extra container screen is open.
    pub fn handle_container_hotkey(
        &mut self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        hotbar_key: Option<u8>,
        drop_item: bool,
        drop_stack: bool,
        middle_click: bool,
    ) {
        if self.screen.is_creative() {
            let (gui_left, gui_top) = creative_origin(resolution);
            let build_cat_stack = |cat: &valkyria_ui::containers_ui::CreativeCatalogItem| -> ItemStack {
                let id_i16 = cat.item_id as i16;
                let count = valkyria_nbt::max_stack_size(id_i16) as u8;
                let nbt = cat.enchantment.map(|(eid, lvl)| {
                    let mut root = valkyria_nbt::NbtCompound::new();
                    let mut e_tag = valkyria_nbt::NbtCompound::new();
                    e_tag.insert("id", valkyria_nbt::NbtTag::Short(eid as i16));
                    e_tag.insert("lvl", valkyria_nbt::NbtTag::Short(lvl));
                    let key = if id_i16 == 403 {
                        "StoredEnchantments"
                    } else {
                        "ench"
                    };
                    root.insert(
                        key,
                        valkyria_nbt::NbtTag::List(vec![valkyria_nbt::NbtTag::Compound(e_tag)]),
                    );
                    root
                });
                ItemStack {
                    item_id: id_i16,
                    count: count.max(1),
                    damage: cat.damage as i16,
                    nbt,
                }
            };
            if let Some(hb) = hotbar_key {
                // Vanilla GuiContainer.checkHotbarKeys: only active when cursor is empty!
                if self.inventory.cursor.is_none() {
                    let hotbar_index = hb.min(8);
                    let hb_slot = 36 + (hotbar_index as usize);
                    if let Some(cat) = creative_catalog_item_at_with_origin(
                        resolution,
                        gui_left,
                        gui_top,
                        &self.creative_state,
                        mouse_x_px,
                        mouse_y_px,
                    ) {
                        let stack = build_cat_stack(cat);
                        self.inventory.slots[hb_slot] = Some(stack.clone());
                        let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                            slot: hb_slot as i16,
                            item: Some(stack),
                        });
                        self.sync_creative_hotbar();
                    } else {
                        let target_slot = match creative_click_at_with_origin(
                            resolution,
                            gui_left,
                            gui_top,
                            &self.creative_state,
                            mouse_x_px,
                            mouse_y_px,
                        ) {
                            Some(CreativeClickAction::ClickSurvivalSlot(s))
                                if s < self.inventory.slots.len() =>
                            {
                                Some(s)
                            }
                            Some(CreativeClickAction::ClickHotbarSlot(i)) if i < 9 => {
                                Some(36 + i)
                            }
                            _ => None,
                        };
                        if let Some(s) = target_slot {
                            // Exact vanilla GuiContainerCreative.java:103-107, 167:
                            // delegate 1..9 hotbar swap to ContainerPlayer Mode 2 and sync changed slots via C10!
                            let before = self.inventory.slots.clone();
                            let _ = click_slot(
                                &mut self.inventory,
                                None,
                                s as i16,
                                hotbar_index as i8,
                                ClickMode::SwapHotbar,
                            );
                            self.send_changed_creative_slots(&before);
                            self.sync_creative_hotbar();
                        }
                    }
                }
            } else if middle_click {
                if self.cancel_conflicting_drag(2) {
                    return;
                }
                if let Some(cur) = self.inventory.cursor.clone() {
                    // Exact vanilla GuiContainer.java:316-325: Creative MMB drag (`drag_mode = 2`)
                    // across Survival tab slots when holding a cursor stack!
                    if self.creative_state.active_tab == CreativeTab::SurvivalInventory
                        && self.container_drag.is_none()
                    {
                        let first_slot = self.container_slot_at_with_pos(resolution, mouse_x_px, mouse_y_px)
                            .map(|(slot, _, _)| slot)
                            .filter(|&slot| self.can_drag_into_slot(slot, &cur));
                        self.begin_container_drag(2, first_slot);
                    }
                } else if let Some(cat) = creative_catalog_item_at_with_origin(
                    resolution,
                    gui_left,
                    gui_top,
                    &self.creative_state,
                    mouse_x_px,
                    mouse_y_px,
                ) {
                    self.inventory.cursor = Some(build_cat_stack(cat));
                } else {
                    // Exact vanilla GuiContainerCreative.java:103-107, 167 + Container.java:305-311:
                    // middle-click clone also works on Creative Survival tab slots and hotbar slots!
                    let target_slot = match creative_click_at_with_origin(
                        resolution,
                        gui_left,
                        gui_top,
                        &self.creative_state,
                        mouse_x_px,
                        mouse_y_px,
                    ) {
                        Some(CreativeClickAction::ClickSurvivalSlot(s))
                            if s < self.inventory.slots.len() =>
                        {
                            Some(s)
                        }
                        Some(CreativeClickAction::ClickHotbarSlot(i)) if i < 9 => Some(36 + i),
                        _ => None,
                    };
                    if let Some(slot_idx) = target_slot
                        && let Some(existing) = &self.inventory.slots[slot_idx]
                    {
                        let mut cloned = existing.clone();
                        cloned.count = valkyria_nbt::max_stack_size(cloned.item_id);
                        self.inventory.cursor = Some(cloned);
                    }
                }
            } else if drop_item || drop_stack {
                if let Some(cat) = creative_catalog_item_at_with_origin(
                    resolution,
                    gui_left,
                    gui_top,
                    &self.creative_state,
                    mouse_x_px,
                    mouse_y_px,
                ) {
                    // Exact vanilla GuiContainerCreative.java:134-143:
                    // Q drops 1 and Ctrl+Q drops a full max stack of the hovered catalog item via C10(-1, stack)!
                    let mut dropped = build_cat_stack(cat);
                    if !drop_stack {
                        dropped.count = 1;
                    }
                    let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                        slot: -1,
                        item: Some(dropped),
                    });
                } else {
                    let target_slot = match creative_click_at_with_origin(
                        resolution,
                        gui_left,
                        gui_top,
                        &self.creative_state,
                        mouse_x_px,
                        mouse_y_px,
                    ) {
                        Some(CreativeClickAction::ClickHotbarSlot(i)) if i < 9 => Some(36 + i),
                        Some(CreativeClickAction::ClickSurvivalSlot(s))
                            if s < self.inventory.slots.len() =>
                        {
                            Some(s)
                        }
                        _ => None,
                    };
                    if let Some(slot_idx) = target_slot
                        && let Some(mut existing) = self.inventory.slots[slot_idx].take()
                    {
                        let dropped = if drop_stack || existing.count <= 1 {
                            existing
                        } else {
                            existing.count -= 1;
                            let one = ItemStack {
                                item_id: existing.item_id,
                                count: 1,
                                damage: existing.damage,
                                nbt: existing.nbt.clone(),
                            };
                            self.inventory.slots[slot_idx] = Some(existing);
                            one
                        };
                        let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                            slot: slot_idx as i16,
                            item: self.inventory.slots[slot_idx].clone(),
                        });
                        let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                            slot: -1,
                            item: Some(dropped),
                        });
                        self.sync_creative_hotbar();
                    }
                }
            }
            return;
        }

        let hovered_slot: Option<i16> = self.hovered_non_creative_slot(resolution, mouse_x_px, mouse_y_px);
        let Some(slot) = hovered_slot else {
            return;
        };
        if slot < 0 {
            return;
        }
        let hovered_has_item = if matches!(self.screen, SessionScreen::Inventory) {
            self.inventory
                .slots
                .get(slot as usize)
                .is_some_and(Option::is_some)
        } else {
            self.open_container()
                .and_then(|c| c.slots.get(slot as usize))
                .is_some_and(Option::is_some)
        };
        let (mode, button) = if let Some(hb) = hotbar_key {
            // Vanilla `GuiContainer.checkHotbarKeys`: only allowed when cursor is empty!
            if self.inventory.cursor.is_some() {
                return;
            }
            (ClickMode::SwapHotbar, hb.min(8))
        } else if drop_stack {
            if !hovered_has_item {
                return;
            }
            (ClickMode::Throw, 1)
        } else if drop_item {
            if !hovered_has_item {
                return;
            }
            (ClickMode::Throw, 0)
        } else if middle_click && self.gamemode == 1 {
            if self.cancel_conflicting_drag(2) {
                return;
            }
            // Exact vanilla GuiContainer.java:316-325: in Creative mode with a cursor stack,
            // middle-click initiates Mode 5 Creative clone drag (`drag_mode = 2`, buttons 8/9/10)!
            if let Some(cur) = self.inventory.cursor.clone() {
                if self.container_drag.is_none() {
                    self.begin_container_drag(2, self.can_drag_into_slot(slot, &cur).then_some(slot));
                }
                return;
            }
            if !hovered_has_item {
                return;
            }
            (ClickMode::Clone, 2)
        } else {
            return;
        };
        self.click_and_send(slot, button as i8, mode);
    }

    pub fn update_creative_scrollbar_drag(&mut self, resolution: ScaledResolution, mouse_y_px: f32) {
        if self.creative_scrolling {
            creative_scrollbar_set_from_res_mouse_y(&mut self.creative_state, resolution, mouse_y_px);
        }
    }

    pub fn handle_extra_container_click(
        &mut self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        right_click: bool,
        shift_down: bool,
    ) {
        if self.window_kind() == Some(WindowKind::Anvil)
            && !right_click
            && anvil_click_name_field(resolution, &mut self.anvil_state, mouse_x_px, mouse_y_px)
        {
            return;
        }
        if self.window_kind() == Some(WindowKind::EnchantingTable) && !right_click {
            // Keep Enchanting Table UI live-synced before hit-testing (`C11` click gating!)
            self.enchanting_state.player_level = self.xp_level;
            self.enchanting_state.creative_mode = self.gamemode == 1;
            self.enchanting_state.lapis_count = self
                .open_container()
                .and_then(|c| c.slots.get(1))
                .and_then(Option::as_ref)
                .filter(|stack| stack.item_id == 351 && stack.damage == 4)
                .map(|stack| stack.count.clamp(0, 255) as u8)
                .unwrap_or(0);
            if let Some(EnchantingAction::Enchant(opt_idx)) =
                enchanting_click_at(resolution, &self.enchanting_state, mouse_x_px, mouse_y_px)
                && let Some(c) = self.screen.container()
            {
                self.send_gui_packet(ClientPacket::EnchantItem {
                    window_id: c.window_id,
                    enchantment: opt_idx as i8,
                });
                return;
            }
        }
        if self.window_kind() == Some(WindowKind::Beacon) && !right_click {
            let ui_slots: Vec<SlotItem> = self
                .open_container()
                .map(|c| {
                    c.slots
                        .iter()
                        .map(|s| match s {
                            Some(stack) => to_slot_item(
                                stack,
                                &self.block_atlas,
                                &self.item_atlas,
                                Some(&self.block_icon_atlas),
                            ),
                            None => SlotItem::default(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            self.beacon_state.has_payment = self
                .open_container()
                .and_then(|c| c.slots.first())
                .and_then(Option::as_ref)
                .is_some_and(|stack| matches!(stack.item_id, 264 | 265 | 266 | 388));
            if let Some(act) =
                beacon_click_at_with_slots(resolution, &self.beacon_state, &ui_slots, mouse_x_px, mouse_y_px)
            {
                match act {
                    BeaconAction::SelectPrimary(_) | BeaconAction::SelectSecondary(_) => {
                        self.audio.play_ui_click();
                        self.beacon_state.apply_action(act);
                        return;
                    }
                    BeaconAction::Confirm {
                        primary_effect,
                        secondary_effect,
                    } => {
                        self.audio.play_ui_click();
                        let _ = self
                            .client
                            .send(c17_beacon(primary_effect as i32, secondary_effect as i32));
                        self.close_active_screen();
                        return;
                    }
                    BeaconAction::Cancel => {
                        self.audio.play_ui_click();
                        self.close_active_screen();
                        return;
                    }
                    BeaconAction::ClickSlot(_) | BeaconAction::ClickOutside => {}
                }
            }
        }
        if self.window_kind() == Some(WindowKind::Merchant)
            && !right_click
            && let Some(act) = merchant_click_at(resolution, &self.merchant_state, mouse_x_px, mouse_y_px)
        {
            match act {
                MerchantAction::PreviousRecipe | MerchantAction::NextRecipe => {
                    self.audio.play_ui_click();
                    self.merchant_state.apply_action(act);
                    let _ = self
                        .client
                        .send(c17_trade_select(self.merchant_state.selected_recipe as i32));
                    return;
                }
                MerchantAction::ClickSlot(_) | MerchantAction::ClickOutside => {}
            }
        }
        if let Some(slot) = self.hovered_workstation_slot(resolution, mouse_x_px, mouse_y_px) {
            self.handle_non_creative_slot_click(slot, right_click, shift_down);
        }
    }

    pub(super) fn hovered_non_creative_slot(&self, resolution: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
        if matches!(self.screen, SessionScreen::Inventory) {
            inventory_slot_at(resolution, mouse_x_px, mouse_y_px)
        } else if let Some(rows) = self.screen.chest_rows() {
            chest_slot_at(resolution, rows, mouse_x_px, mouse_y_px)
        } else {
            self.hovered_workstation_slot(resolution, mouse_x_px, mouse_y_px)
        }
    }

    fn hovered_workstation_slot(&self, resolution: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<i16> {
        match self.window_kind()? {
            WindowKind::Chest => None, // chest slots are routed separately
            WindowKind::Crafting => crafting_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::Furnace => furnace_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::Anvil => anvil_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::EnchantingTable => enchanting_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::BrewingStand => brewing_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::Dispenser => dispenser_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::Hopper => hopper_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::Beacon => beacon_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::Merchant => merchant_slot_at(resolution, mouse_x_px, mouse_y_px),
            WindowKind::Horse => horse_slot_at(resolution, &self.horse_state, mouse_x_px, mouse_y_px),
        }
    }

    /// Returns `(gui_x, gui_y)` top-left in scaled GUI coordinates for any slot in the currently
    /// open container screen (including Creative Survival tab).
    pub(super) fn slot_gui_pos(&self, resolution: ScaledResolution, slot: i16) -> Option<(i32, i32)> {
        let slot_index = usize::try_from(slot).ok()?;
        let ((gui_left, gui_top), (slot_x, slot_y)) = if self.screen.is_creative()
            && self.creative_state.active_tab == CreativeTab::SurvivalInventory
        {
            let offset = creative_survival_slot_pos(slot_index)
                .or_else(|| creative_hotbar_slot_pos(slot_index.checked_sub(36)?))?;
            (creative_origin(resolution), offset)
        } else if matches!(self.screen, SessionScreen::Inventory) {
            (inventory_origin(resolution), *INVENTORY_SLOT_POSITIONS.get(slot_index)?)
        } else if let Some(rows) = self.screen.chest_rows() {
            let (left, top, _) = chest_layout(resolution, rows);
            ((left, top), chest_slot_pos(rows, slot_index)?)
        } else {
            let origin = inventory_origin(resolution);
            match self.window_kind()? {
                WindowKind::Chest => return None,
                WindowKind::Crafting => (origin, *CRAFTING_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::Furnace => (origin, *FURNACE_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::Anvil => (origin, *ANVIL_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::EnchantingTable => (origin, *ENCHANTING_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::BrewingStand => (origin, *BREWING_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::Dispenser => (origin, *DISPENSER_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::Hopper => (hopper_origin(resolution), *HOPPER_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::Beacon => (beacon_origin(resolution), *BEACON_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::Merchant => (origin, *MERCHANT_SLOT_POSITIONS.get(slot_index)?),
                WindowKind::Horse => (origin, horse_slot_pos(self.horse_state.has_chest, slot_index)?),
            }
        };
        Some((gui_left + slot_x, gui_top + slot_y))
    }

    /// Returns `(slot_idx, gui_x, gui_y)` under display pixel `(mouse_x_px, mouse_y_px)` for any open container
    /// screen (Inventory, Creative Survival tab, Chest, Crafting, Furnace, or any extra container).
    pub(super) fn container_slot_at_with_pos(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<(i16, i32, i32)> {
        let slot = if self.screen.is_creative()
            && self.creative_state.active_tab == CreativeTab::SurvivalInventory
        {
            let (gui_left, gui_top) = creative_origin(resolution);
            match creative_click_at_with_origin(resolution, gui_left, gui_top, &self.creative_state, mouse_x_px, mouse_y_px)? {
                CreativeClickAction::ClickSurvivalSlot(s) => s as i16,
                CreativeClickAction::ClickHotbarSlot(hb) if hb < 9 => (36 + hb) as i16,
                _ => return None,
            }
        } else {
            self.hovered_non_creative_slot(resolution, mouse_x_px, mouse_y_px)?
        };
        if slot < 0 {
            return None;
        }
        let (gx, gy) = self.slot_gui_pos(resolution, slot)?;
        Some((slot, gx, gy))
    }

    /// Returns `true` for true crafting/smelting/trading output slots excluded from drag-splitting
    /// (`Container.canDragIntoSlot`).
    #[inline]
    pub(super) fn is_output_slot(&self, slot: i16) -> bool {
        if matches!(self.screen, SessionScreen::Inventory) || self.window_kind() == Some(WindowKind::Crafting) {
            slot == 0
        } else if self.window_kind() == Some(WindowKind::Furnace)
            || matches!(
                self.window_kind(),
                Some(WindowKind::Anvil | WindowKind::Merchant)
            )
        {
            slot == 2
        } else {
            false
        }
    }

    /// Returns a reference to the current `ItemStack` in `slot` for the active container screen.
    pub(super) fn container_slot_stack(&self, slot: i16) -> Option<&ItemStack> {
        let slot_index = usize::try_from(slot).ok()?;
        if self.screen.is_player_inventory() {
            self.inventory.slots.get(slot_index)?.as_ref()
        } else {
            self.open_container()?.slots.get(slot_index)?.as_ref()
        }
    }

    /// Returns `true` if `cursor` is allowed by vanilla `Slot.isItemValid` in open container `slot`.
    pub(super) fn is_container_slot_item_valid(&self, slot: i16, cursor: &ItemStack) -> bool {
        if slot < 0 {
            return false;
        }
        match self.window_kind() {
            Some(WindowKind::Crafting) => slot != 0,
            Some(WindowKind::Furnace) => match slot {
                1 => is_furnace_fuel(cursor) || cursor.item_id == 325,
                2 => false,
                _ => true,
            },
            Some(WindowKind::Anvil | WindowKind::Merchant) => slot != 2,
            Some(WindowKind::EnchantingTable) => match slot {
                // ContainerEnchantment.java:59: slot 1 accepts Lapis Lazuli (`351:4`) only
                1 => cursor.item_id == 351 && cursor.damage == 4,
                _ => true,
            },
            Some(WindowKind::BrewingStand) => match slot {
                // ContainerBrewingStand.java:119-121, 138-158
                0..=2 => matches!(cursor.item_id, 373 | 374),
                3 => is_potion_ingredient(cursor),
                _ => true,
            },
            Some(WindowKind::Beacon) => {
                // ContainerBeacon.java:110-114: Emerald, Diamond, Gold Ingot, Iron Ingot
                slot != 0 || matches!(cursor.item_id, 388 | 264 | 266 | 265)
            }
            Some(WindowKind::Horse) => match slot {
                // ContainerHorseInventory.java:21: saddle (`329`) && `!this.getHasStack()`
                0 => cursor.item_id == 329 && self.container_slot_stack(0).is_none(),
                // ContainerHorseInventory.java:26-28: `horse.canWearArmor() && isArmorItem(item)`
                1 => {
                    let can_wear = self.horse_state.can_wear_armor
                        && self
                            .open_container()
                            .is_none_or(|c| c.horse_can_wear_armor);
                    can_wear && matches!(cursor.item_id, 417..=419)
                }
                _ => true,
            },
            Some(WindowKind::Dispenser | WindowKind::Hopper | WindowKind::Chest) | None => true,
        }
    }

    /// Returns vanilla `Slot.getItemStackLimit(stack)` for the active container screen.
    pub(super) fn container_slot_stack_limit(&self, slot: i16, stack: &ItemStack) -> u8 {
        let Ok(slot_index) = usize::try_from(slot) else {
            return 64;
        };
        if self.screen.is_player_inventory() {
            return player_slot_stack_limit(slot_index);
        }
        if self.window_kind() == Some(WindowKind::Furnace) && slot == 1 && stack.item_id == 325 {
            return 1;
        }
        match self.window_kind() {
            Some(WindowKind::EnchantingTable) if slot == 0 => 1,
            Some(WindowKind::Beacon) if slot == 0 => 1,
            Some(WindowKind::BrewingStand) if (0..=2).contains(&slot) => 1,
            Some(WindowKind::Horse) if (0..=1).contains(&slot) => 1,
            _ => 64,
        }
    }

    /// Returns vanilla `Slot.canTakeStack(player)` for `slot` (`ContainerRepair.java:54-58`).
    #[inline]
    pub(super) fn can_take_slot(&self, slot: i16) -> bool {
        if slot < 0 {
            return false;
        }
        if self.window_kind() == Some(WindowKind::Anvil) && slot == 2 {
            return self.open_container().is_some_and(|c| c.anvil_can_take);
        }
        true
    }

    /// Returns the exact vanilla `IInventory` slot range containing `slot` for Shift+Double-Click
    /// (`GuiContainer.java:389-407` `var14.inventory == var4.inventory`), or `None` when
    /// `Container.canMergeSlot(null, slot)` returns `false` (craft output slot `0`).
    pub(super) fn shift_double_click_inventory_range(&self, slot: i16) -> Option<std::ops::Range<usize>> {
        let slot_index = usize::try_from(slot).ok()?;
        if matches!(self.screen, SessionScreen::Inventory) {
            // ContainerPlayer.java:146-148: craftResult (slot 0) has canMergeSlot == false!
            // craftMatrix = 1..5, InventoryPlayer = 5..45.
            if slot_index == 0 || slot_index >= self.inventory.slots.len() {
                return None;
            }
            return if (1..5).contains(&slot_index) {
                Some(1..5)
            } else {
                Some(5..self.inventory.slots.len())
            };
        }
        let c = self.open_container()?;
        let total = c.slots.len();
        if slot_index >= total {
            return None;
        }
        if self.window_kind() == Some(WindowKind::Crafting) {
            // ContainerWorkbench.java:108-110: craftResult (slot 0) has canMergeSlot == false!
            // craftMatrix = 1..10, InventoryPlayer = 10..total.
            if slot_index == 0 {
                return None;
            }
            return if (1..10).contains(&slot_index) {
                Some(1..10.min(total))
            } else {
                Some(10.min(total)..total)
            };
        }
        if self.window_kind() == Some(WindowKind::Anvil) {
            // ContainerRepair.java: inputSlots = 0..2, outputSlot = 2..3, InventoryPlayer = 3..total.
            return if slot_index < 2 {
                Some(0..2.min(total))
            } else if slot_index == 2 {
                Some(2..3.min(total))
            } else {
                Some(3.min(total)..total)
            };
        }
        // Chest, Furnace, Enchanting, Brewing, Dispenser/Dropper, Hopper, Beacon, Villager, Horse:
        // upper container inventory is 0..c_len; lower player inventory is c_len..total.
        let container_len = c.slot_count.min(total);
        if slot_index < container_len {
            Some(0..container_len)
        } else {
            Some(container_len..total)
        }
    }

    /// Executes vanilla `GuiContainer.java:390-401` Shift+Double-Click bulk quick-move strictly
    /// within `slot`'s own `IInventory`, matching `self.shift_clicked_slot` by item ID + damage + NBT.
    /// Returns `true` if the clicked slot allowed merging (`canMergeSlot == true`) and consumed the click.
    pub(super) fn try_shift_double_click_bulk_quick_move(&mut self, slot: i16) -> bool {
        let Some(range) = self.shift_double_click_inventory_range(slot) else {
            return false;
        };
        let Some(target) = self.shift_clicked_slot.clone() else {
            return false;
        };
        let matching: Vec<i16> = range
            .filter(|&slot_index| {
                let slot_id = slot_index as i16;
                self.can_take_slot(slot_id)
                    && self.container_slot_stack(slot_id).is_some_and(|stack| {
                        can_add_item_to_slot(&Some(stack.clone()), &target, true)
                    })
            })
            .map(|slot_index| slot_index as i16)
            .collect();
        for matching_slot in matching {
            self.click_and_send(matching_slot, 0, ClickMode::QuickMove);
        }
        true
    }

    /// Unified non-creative container slot click handler (Inventory, Chest, Crafting, Furnace,
    /// Anvil, Enchanting, Brewing, Dispenser/Dropper, Hopper, Beacon, Villager, Horse) implementing
    /// vanilla Mode 5 drag initiation, Shift+Double-Click bulk quick-move, and Mode 6 `PickupAll`
    /// (including on empty craft output or untakeable output slots such as unaffordable Anvil slot 2).
    pub(super) fn handle_non_creative_slot_click(&mut self, slot: i16, right_click: bool, shift_down: bool) {
        let pressed_btn = if right_click { 1u8 } else { 0u8 };
        if self.cancel_conflicting_drag(pressed_btn) {
            return;
        }
        if !shift_down
            && slot >= 0
            && self.container_drag.is_none()
            && let Some(cur) = self.inventory.cursor.clone()
            && self.can_drag_into_slot(slot, &cur)
        {
            self.begin_container_drag(u8::from(right_click), Some(slot));
            return;
        }
        let continuing = self.continuing_left_click(slot, right_click);
        let is_shift_double_click = continuing && shift_down && self.shift_clicked_slot.is_some();
        if is_shift_double_click && self.try_shift_double_click_bulk_quick_move(slot) {
            self.last_inv_click_slot = -1;
            self.shift_clicked_slot = None;
            return;
        }
        // Exact vanilla `Container.java:322`: Mode 6 `PickupAll` triggers on double-click whenever
        // cursor is non-empty and clicked slot is empty OR `!slot.canTakeStack(player)` (e.g.
        // unaffordable Anvil slot 2 or empty craft output).
        let slot_empty_or_untakeable =
            slot >= 0 && (self.container_slot_stack(slot).is_none() || !self.can_take_slot(slot));
        let is_double_click = continuing
            && !shift_down
            && self.inventory.cursor.is_some()
            && slot_empty_or_untakeable;
        let (mode, button) = if slot == -999 {
            // Vanilla GuiContainer.java:302-311: outside click drops non-empty cursor (mode 0);
            // clicking outside with an empty cursor does NOTHING.
            if self.inventory.cursor.is_some() {
                (ClickMode::Pickup, if right_click { 1 } else { 0 })
            } else {
                return;
            }
        } else if is_double_click {
            (ClickMode::PickupAll, 0)
        } else if shift_down {
            (ClickMode::QuickMove, if right_click { 1 } else { 0 })
        } else {
            (ClickMode::Pickup, if right_click { 1 } else { 0 })
        };
        if mode == ClickMode::QuickMove && slot >= 0 {
            self.shift_clicked_slot = self.container_slot_stack(slot).cloned();
        } else {
            self.shift_clicked_slot = None;
        }
        self.last_inv_click_slot = if mode == ClickMode::PickupAll { -1 } else { slot };
        self.last_inv_click_time = self.elapsed_secs;
        self.last_inv_click_button = if right_click { 1 } else { 0 };
        self.click_and_send(slot, button, mode);
    }

    /// Exact vanilla 1.8.9 `Container.canAddItemToSlot(slot, stack, true)` + `Slot.isItemValid`
    /// + `Container.canDragIntoSlot` (`GuiContainer.java:366-368`, `Container.java:117, 496-504`).
    pub(super) fn can_drag_into_slot(&self, slot: i16, cursor: &ItemStack) -> bool {
        if slot < 0 || self.is_output_slot(slot) {
            return false;
        }
        let slot_index = slot as usize;
        if self.screen.is_player_inventory() {
            if slot_index >= self.inventory.slots.len()
                || !is_valid_player_slot_item(slot_index, cursor.item_id)
            {
                return false;
            }
        } else {
            if let Some(c) = self.screen.container()
                && slot_index >= c.slots.len()
            {
                return false;
            }
            if !self.is_container_slot_item_valid(slot, cursor) {
                return false;
            }
        }
        match self.container_slot_stack(slot) {
            None => true,
            Some(ex) => {
                items_match(ex, cursor) && ex.count <= valkyria_nbt::max_stack_size(ex.item_id)
            }
        }
    }

    /// Computes the exact vanilla 1.8.9 `GuiContainer.dragSplittingRemnant` (`GuiContainer.java:186-247`)
    /// while drag-splitting across 2+ slots. Returns `None` when not actively multi-slot dragging.
    pub(crate) fn drag_splitting_remnant(&self) -> Option<u8> {
        let drag = self.container_drag.as_ref()?;
        if self.drag_slots().len() <= 1 {
            return None;
        }
        let cur = self.inventory.cursor.as_ref()?;
        let max_stack = valkyria_nbt::max_stack_size(cur.item_id) as usize;
        if drag.button == 2 {
            return Some(max_stack.min(255) as u8);
        }
        let n = drag.slots.len();
        let per_slot: usize = if drag.button == 1 {
            1
        } else {
            (cur.count as usize / n).max(1)
        };
        let mut remnant = cur.count as i32;
        for &s in self.drag_slots() {
            let existing = self.container_slot_stack(s).map(|stack| stack.count as usize).unwrap_or(0);
            let slot_lim = self.container_slot_stack_limit(s, cur) as usize;
            let placed = (existing + per_slot).min(max_stack).min(slot_lim);
            remnant -= (placed.saturating_sub(existing)) as i32;
        }
        Some(remnant.clamp(0, 255) as u8)
    }

    /// Builds the exact vanilla 1.8.9 `GuiContainer.drawSlot` (`GuiContainer.java:177-199`)
    /// live drag-split preview [`SlotItem`] for container slot `slot_id`:
    /// - Full preview item icon (3D isometric block / 2D item / 2-layer potion / glint / durability)
    /// - `drag_highlight = true` (`0x80FFFFFF` drawn BEHIND the preview item icon)
    /// - Exact preview stack count + yellow `"§e{limit}"` `count_override` when capped by
    ///   `max_stack` or `slot.getItemStackLimit` (and NO `"1"` text when `count == 1` & uncapped)
    pub(super) fn drag_split_preview_for_slot(&self, slot_id: i16) -> Option<SlotItem> {
        let drag = self.container_drag.as_ref()?;
        if self.drag_slots().len() <= 1 {
            return None;
        }
        if !drag.slots.contains(&slot_id) {
            return None;
        }
        let cur = self.inventory.cursor.as_ref()?;
        if !self.can_drag_into_slot(slot_id, cur) {
            return None;
        }
        let n = drag.slots.len();
        let max_stack = valkyria_nbt::max_stack_size(cur.item_id) as usize;
        let per_slot: usize = match drag.button {
            1 => 1,
            2 => max_stack,
            _ => (cur.count as usize / n).max(1),
        };
        let existing = self
            .container_slot_stack(slot_id)
            .map(|stack| stack.count as usize)
            .unwrap_or(0);
        let slot_lim = self.container_slot_stack_limit(slot_id, cur) as usize;
        let mut preview_count = existing + per_slot;
        let mut count_override: Option<String> = None;
        if preview_count > max_stack {
            count_override = Some(format!("§e{max_stack}"));
            preview_count = max_stack;
        }
        if preview_count > slot_lim {
            count_override = Some(format!("§e{slot_lim}"));
            preview_count = slot_lim;
        }
        let mut preview_stack = cur.clone();
        preview_stack.count = preview_count.clamp(1, 255) as u8;
        let mut item = to_slot_item_with_advanced(
            &preview_stack,
            &self.block_atlas,
            &self.item_atlas,
            Some(&self.block_icon_atlas),
            self.advanced_tooltips,
        );
        item.drag_highlight = true;
        item.count_override = count_override;
        Some(item)
    }

    /// Substitutes live vanilla 1.8.9 drag-split preview [`SlotItem`]s into `slots` before
    /// building container draw batches so every dragged slot renders its `0x80FFFFFF` highlight
    /// behind the live preview item icon with zero overlapping old/new stack counts.
    pub(super) fn apply_drag_split_slot_previews(&self, slots: &mut [SlotItem]) {
        if self.drag_slots().len() <= 1 {
            return;
        }
        for &s in self.drag_slots() {
            if s >= 0
                && let Some(slot_ref) = slots.get_mut(s as usize)
                && let Some(preview) = self.drag_split_preview_for_slot(s)
            {
                *slot_ref = preview;
            }
        }
    }

    /// Advances or commits vanilla 1.8.9 `Mode 5 QuickCraft` drag-splitting across container slots
    /// (`GuiContainer.java:316-325, 362-479`). Supports LMB even-split (`0/1/2`), RMB 1-per-slot
    /// (`4/5/6`), and Creative MMB max-stack clone drag (`8/9/10`).
    pub fn update_container_drag(
        &mut self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        left_down: bool,
        right_down: bool,
        middle_down: bool,
    ) {
        let Some(mut drag) = self.container_drag.take() else { return; };
        let open_container_ui = match self.screen {
            SessionScreen::Creative => self.creative_state.active_tab == CreativeTab::SurvivalInventory,
            SessionScreen::Inventory | SessionScreen::Window(_) => true,
            _ => false,
        };
        if !open_container_ui || self.inventory.cursor.is_none() {
            return;
        }

        let still_held = match drag.button {
            0 => left_down,
            1 => right_down,
            2 => middle_down,
            _ => false,
        };
        if still_held {
            if let Some((slot, _, _)) = self.container_slot_at_with_pos(resolution, mouse_x_px, mouse_y_px)
                && !drag.slots.contains(&slot)
                && let Some(cur) = self.inventory.cursor.clone()
                && (drag.button == 2
                    || drag.slots.len() < (cur.count as usize))
                && self.can_drag_into_slot(slot, &cur)
            {
                drag.slots.push(slot);
            }
            self.container_drag = Some(drag);
            return;
        }

        // A single-slot release acts on the slot currently under the cursor.
        // Multi-slot releases commit in the order the slots were visited.
        let visited = drag.slots;
        let btn = drag.button;
        let is_creative_surv = self.screen.is_creative();

        if visited.len() <= 1 {
            // Releasing MMB without dragging across 2+ slots while holding cursor is a no-op
            // (`GuiContainer.java:461-462` -> Mode 3 Clone requires empty cursor).
            if btn == 2 {
                return;
            }
            let right_click = btn == 1;
            if is_creative_surv {
                let (gui_left, gui_top) = creative_origin(resolution);
                let Some(action) =
                    creative_click_at_with_origin(resolution, gui_left, gui_top, &self.creative_state, mouse_x_px, mouse_y_px)
                else {
                    return;
                };
                match action {
                    CreativeClickAction::ClickSurvivalSlot(s) if s < self.inventory.slots.len() => {
                        let before = self.inventory.slots.clone();
                        let click_btn = if right_click { 1 } else { 0 };
                        let _ = click_slot(
                            &mut self.inventory,
                            None,
                            s as i16,
                            click_btn,
                            ClickMode::Pickup,
                        );
                        self.send_changed_creative_slots(&before);
                        self.sync_creative_hotbar();
                    }
                    CreativeClickAction::ClickHotbarSlot(hb) if hb < 9 => {
                        let s = 36 + hb;
                        let before = self.inventory.slots.clone();
                        let click_btn = if right_click { 1 } else { 0 };
                        let _ = click_slot(
                            &mut self.inventory,
                            None,
                            s as i16,
                            click_btn,
                            ClickMode::Pickup,
                        );
                        self.send_changed_creative_slots(&before);
                        self.sync_creative_hotbar();
                    }
                    CreativeClickAction::ClickOutside => {
                        if let Some(mut cur) = self.inventory.cursor.take() {
                            let drop_stack = if right_click && cur.count > 1 {
                                cur.count -= 1;
                                let one = ItemStack {
                                    item_id: cur.item_id,
                                    count: 1,
                                    damage: cur.damage,
                                    nbt: cur.nbt.clone(),
                                };
                                self.inventory.cursor = Some(cur);
                                one
                            } else {
                                cur
                            };
                            let _ = self.client.send(ClientPacket::CreativeInventoryAction {
                                slot: -1,
                                item: Some(drop_stack),
                            });
                        }
                    }
                    CreativeClickAction::ClearHotbar => {
                        self.inventory.cursor = None;
                    }
                    _ => {}
                }
                return;
            }
            let Some(release_slot) = self.hovered_non_creative_slot(resolution, mouse_x_px, mouse_y_px) else {
                return;
            };
            if release_slot != -999 && release_slot < 0 {
                return;
            }
            let slot_empty_or_untakeable = release_slot >= 0
                && (self.container_slot_stack(release_slot).is_none()
                    || !self.can_take_slot(release_slot));
            let is_double_click = self.continuing_left_click(release_slot, right_click)
                && self.inventory.cursor.is_some()
                && slot_empty_or_untakeable;
            let mode = if is_double_click {
                ClickMode::PickupAll
            } else {
                ClickMode::Pickup
            };
            let click_btn = if is_double_click {
                0
            } else if right_click {
                1
            } else {
                0
            };
            self.shift_clicked_slot = None;
            self.last_inv_click_slot = if is_double_click || release_slot == -999 {
                -1
            } else {
                release_slot
            };
            self.last_inv_click_time = self.elapsed_secs;
            self.last_inv_click_button = if right_click { 1 } else { 0 };
            self.click_and_send(release_slot, click_btn, mode);
            return;
        }

        // Exact vanilla 1.8.9 Mode 5 (`ClickMode::QuickCraft`) 3-phase sequence:
        // 1) (-999, 0|4|8) start   2) (slot, 1|5|9) for each visited slot   3) (-999, 2|6|10) commit
        if btn == 2 && self.gamemode != 1 {
            return;
        }
        let (start_btn, add_btn, end_btn): (i8, i8, i8) = match btn {
            0 => (0, 1, 2),
            1 => (4, 5, 6),
            2 => (8, 9, 10),
            _ => return,
        };
        if btn == 2 {
            self.inventory.set_creative(true);
        }

        if is_creative_surv {
            let before = self.inventory.slots.clone();
            let _ = click_slot(&mut self.inventory, None, -999, start_btn, ClickMode::QuickCraft);
            for &s in &visited {
                let _ = click_slot(&mut self.inventory, None, s, add_btn, ClickMode::QuickCraft);
            }
            let _ = click_slot(&mut self.inventory, None, -999, end_btn, ClickMode::QuickCraft);
            self.send_changed_creative_slots(&before);
            self.sync_creative_hotbar();
        } else {
            self.click_and_send(-999, start_btn, ClickMode::QuickCraft);
            for slot in visited {
                self.click_and_send(slot, add_btn, ClickMode::QuickCraft);
            }
            self.click_and_send(-999, end_btn, ClickMode::QuickCraft);
        }
    }

    /// Handle mouse click inside Inventory (`E`), Chest, or Pause Menu (`Esc`).
    pub fn handle_screen_click(
        &mut self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        right_click: bool,
        shift_down: bool,
    ) {
        match &self.screen {
            SessionScreen::PauseMenu => {
                if !right_click
                    && let Some(action) = pause_button_at(resolution, mouse_x_px, mouse_y_px)
                {
                    self.audio.play_ui_click();
                    match action {
                        PauseAction::BackToGame => self.set_screen(SessionScreen::None),
                        PauseAction::Achievements => {
                            let _ = self.client.send(ClientPacket::ClientStatus(1));
                            let mut achievements = AchievementsScreenState::new();
                            achievements.done_loading();
                            self.achievements_screen = Some(achievements);
                            self.set_screen(SessionScreen::None);
                        }
                        PauseAction::Statistics => {
                            let _ = self.client.send(ClientPacket::ClientStatus(1));
                            let mut statistics = StatsScreenState::new();
                            statistics.sync_from_store(&self.stats_store);
                            self.stats_screen = Some(statistics);
                            self.set_screen(SessionScreen::None);
                        }
                        PauseAction::Options => {
                            self.open_options_requested = true;
                        }
                        PauseAction::OpenToLan => {
                            if self.is_singleplayer && !self.lan_open {
                                self.open_share_to_lan_requested = true;
                            }
                        }
                        PauseAction::Disconnect => {
                            if !self.extras.confirm || self.extras.confirm_until > self.elapsed_secs {
                                self.quit_requested = true;
                            } else {
                                self.extras.confirm_until = self.elapsed_secs + 4.;
                            }
                        }
                    }
                }
            }
            SessionScreen::Inventory => {
                if let Some(slot) = inventory_slot_at(resolution, mouse_x_px, mouse_y_px) {
                    self.handle_non_creative_slot_click(slot, right_click, shift_down);
                }
            }
            SessionScreen::Window(window) if window.kind == WindowKind::Chest => {
                let rows = window.chest_rows();
                if let Some(slot) = chest_slot_at(resolution, rows, mouse_x_px, mouse_y_px) {
                    self.handle_non_creative_slot_click(slot, right_click, shift_down);
                }
            }
            _ => {}
        }
    }

    /// Update slot 0 (2x2 crafting result preview) from slots 1..=4 using `RecipeBook189`
    /// (`ContainerPlayer.java:68-70`). Clears `slots[0]` whenever the grid matches no recipe.
    pub fn refresh_2x2_crafting_preview(&mut self) {
        let grid = [
            self.inventory.slots[1].clone(),
            self.inventory.slots[2].clone(),
            self.inventory.slots[3].clone(),
            self.inventory.slots[4].clone(),
        ];
        self.inventory.slots[0] = self.recipes.match_grid(2, 2, &grid);
    }

    /// Builds a `SlotItem` for Anvil slot 0 whose `display_name` matches vanilla 1.8.9
    /// `ItemStack.getDisplayName()` (plain custom NBT `display.Name` or plain item name,
    /// without tooltip `§f`/`§o` rarity/italic formatting prefixes).
    pub(super) fn anvil_slot0_item(&self, stack: &ItemStack) -> SlotItem {
        let mut slot_item = to_slot_item(
            stack,
            &self.block_atlas,
            &self.item_atlas,
            Some(&self.block_icon_atlas),
        );
        slot_item.display_name = if let Some(custom) = stack.display_name() {
            custom.to_owned()
        } else {
            vanilla_item_display_name(stack.item_id as u16, stack.damage.max(0) as u16)
                .map(str::to_owned)
                .unwrap_or_else(|| strip_formatting(&slot_item.display_name))
        };
        slot_item
    }

    /// Build grouped 3D meshes by real 1.8.9 `MobTextureKey` (all 26 mobs + world objects + 3rd-person self)!
    pub fn send_anvil_rename(&mut self) {
        let slot0_stack = self
            .open_container()
            .and_then(|c| c.slots.first())
            .and_then(Option::as_ref);
        let has_custom_name = slot0_stack.is_some_and(|stack| stack.display_name().is_some());
        let ui_slot0 = slot0_stack.map(|stack| self.anvil_slot0_item(stack));
        let name = self
            .anvil_state
            .rename_packet_text(ui_slot0.as_ref(), has_custom_name);
        self.send_gui_packet(c17_item_name(&name));
    }

}
