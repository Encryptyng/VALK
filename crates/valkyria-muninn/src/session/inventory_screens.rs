//! Cached inventory/container screen builders, screen draw batches, paper dolls, and enchanting book.



use crate::session::{SessionScreen, WindowKind};
use super::screens::ServerWindow;
use crate::item_icons::stack_has_glint;
use valkyria_entities::TrackedEntity;
use valkyria_models::{MobTextureKey, PlayerAnimState};
use valkyria_models::armor_layers::{ArmorPieceSpec, ArmorWearerKind};
use valkyria_models::extra_mobs::{
    HorseVisualFlags, build_horse_armor_mesh, build_horse_markings_mesh,
    build_horse_mesh_with_flags,
};
use valkyria_models::held_item_3d::ThirdPersonHolder;
use valkyria_models::tile_entities::build_enchanting_book_mesh;
use valkyria_render::{
    EntityBatchTexture, ExtraEntityTexture, Gui3dBookRender, LitEntityBatch, PaperDollRender,
};
use valkyria_ui::{
    PauseMenuState, ScaledResolution, ScreenDrawBatches,
    ScreenRenderState, SlotItem, build_active_screen, inventory_origin,
    mouse_to_gui,
};
use valkyria_ui::achievements_and_stats::{
    build_achievements_screen, build_stats_screen,
};
use valkyria_ui::book_and_tooltips::build_book_screen;
use valkyria_ui::containers_ui::{
    CreativeTab, build_crafting_screen, build_creative_screen_with_effects,
    build_furnace_screen, creative_origin,
};
use valkyria_ui::extra_containers_ui::{
    HorseInventoryState, build_anvil_screen,
    build_beacon_screen, build_brewing_screen, build_command_block_screen, build_dispenser_screen,
    build_enchanting_screen, build_hopper_screen, build_horse_inventory_screen,
    build_merchant_screen, enchanting_origin, horse_origin,
};
use valkyria_ui::extra_menus::{build_confirm_link_screen, build_win_game_screen};
use valkyria_ui::menus::build_sleep_screen_with_chat_state;
use valkyria_ui::nametags_and_signs::build_sign_editor_screen;
use valkyria_ui::resource_pack_and_lang_screens::build_yes_no_screen;
use valkyria_ui::screens::{
    build_chest_screen_ex, build_inventory_screen_full,
};
use valkyria_world::wave6_mechanics::is_name_tag_upside_down;
use super::GameSession;

use super::caches::*;
use super::render_entities::*;
use super::render_items::*;

fn preview_scissor_px([x, y, width, height]: [i32; 4], gui_scale: f32) -> [u32; 4] {
    [x.max(0), y.max(0), width.max(1), height.max(1)]
        .map(|value| (value as f32 * gui_scale).round() as u32)
}

impl GameSession {
    /// Fast exact-equality cache for Survival Inventory (`SessionScreen::Inventory`), returning a
    /// version-tagged `Arc<ScreenDrawBatches>` so both CPU cloning AND `pack_ui_batches_full` /
    /// steady-state GPU uploads are completely skipped when unchanged.
    pub(super) fn build_inventory_screen_cached(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> ((u64, std::sync::Arc<ScreenDrawBatches>), Option<ScreenDrawBatches>) {
        let obf_tick = valkyria_ui::quad::obfuscation_tick();
        let force_uni = valkyria_ui::quad::force_unicode_font();
        let base_key = (
            resolution.display_width,
            resolution.display_height,
            resolution.scale_factor,
            force_uni,
            mouse_x_px.to_bits(),
            mouse_y_px.to_bits(),
            self.advanced_tooltips,
        );
        {
            let cache = self.caches.inventory_screen.borrow();
            if let Some(ck) = cache.key
                && let Some(ref arc) = cache.batches
            {
                let eff_obf = if cache.any_obfuscated { obf_tick } else { 0 };
                if ck
                    == (
                        base_key.0,
                        base_key.1,
                        base_key.2,
                        base_key.3,
                        base_key.4,
                        base_key.5,
                        base_key.6,
                        eff_obf,
                    )
                    && cache.tooltip_scroll_rev == self.extras.tooltip_scroll_rev
                    && cache.slots.as_slice() == self.inventory.slots.as_slice()
                    && cache.cursor == self.inventory.cursor
                    && cache.potions.len() == self.potions.iter().count()
                    && self
                        .potions
                        .iter()
                        .zip(&cache.potions)
                        .all(|(e, &(id, amp, dur))| {
                            let ed = if e.is_duration_max {
                                32767
                            } else {
                                e.duration_ticks
                            };
                            e.id == id && e.amplifier == amp && ed == dur
                        })
                {
                    return (
                        (cache.version, std::sync::Arc::clone(arc)),
                        cache.post_doll.clone(),
                    );
                }
            }
        }
        let cursor_slot = self.inventory.cursor.as_ref().map(|st| {
            self.inventory_icon(st, false)
        });
        let slot_items: Vec<SlotItem> = self
            .inventory
            .slots
            .iter()
            .map(|opt| match opt {
                Some(st) => self.inventory_icon(st, self.advanced_tooltips),
                None => SlotItem::default(),
            })
            .collect();
        let any_obf = slot_items.iter().any(|s| {
            s.display_name.contains("§k")
                || s.lore.iter().any(|l| l.contains("§k"))
                || s.count_override.as_ref().is_some_and(|c| c.contains("§k"))
        }) || cursor_slot.as_ref().is_some_and(|s| {
            s.display_name.contains("§k")
                || s.lore.iter().any(|l| l.contains("§k"))
                || s.count_override.as_ref().is_some_and(|c| c.contains("§k"))
        });
        let potion_cards = self.active_potion_cards();
        let (inv, post_doll_batches) = build_inventory_screen_full(
            resolution,
            &slot_items,
            cursor_slot.as_ref(),
            mouse_x_px,
            mouse_y_px,
            true,
            &potion_cards,
            Some(self.empty_armor_slot_uvs()),
        );
        let arc = std::sync::Arc::new(inv);
        let mut cache = self.caches.inventory_screen.borrow_mut();
        let eff_obf = if any_obf { obf_tick } else { 0 };
        cache.key = Some((
            base_key.0,
            base_key.1,
            base_key.2,
            base_key.3,
            base_key.4,
            base_key.5,
            base_key.6,
            eff_obf,
        ));
        cache.tooltip_scroll_rev = self.extras.tooltip_scroll_rev;
        cache.any_obfuscated = any_obf;
        let next_seq = (cache.version & 0x00FF_FFFF_FFFF_FFFF).wrapping_add(1).max(1);
        cache.version = (0x01u64 << 56) | next_seq;
        cache.slots.clear();
        cache.slots.extend_from_slice(&self.inventory.slots);
        cache.cursor = self.inventory.cursor.clone();
        cache.potions.clear();
        cache.potions.extend(self.potions.iter().map(|e| {
            (
                e.id,
                e.amplifier,
                if e.is_duration_max {
                    32767
                } else {
                    e.duration_ticks
                },
            )
        }));
        cache.batches = Some(std::sync::Arc::clone(&arc));
        cache.post_doll = post_doll_batches.clone();
        ((cache.version, arc), post_doll_batches)
    }

    /// Exact-equality cache for Chest / Server Selector menus (`WindowKind::Chest`), returning a
    /// version-tagged `Arc<ScreenDrawBatches>` so steady-state 54-slot server selectors skip all
    /// `SlotItem` tooltip/String rebuilding AND upload zero vertices on GPU (`VkRetainedBuf`).
    fn build_chest_screen_cached(
        &self,
        resolution: ScaledResolution,
        window: &ServerWindow,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> (u64, std::sync::Arc<ScreenDrawBatches>) {
        let obf_tick = valkyria_ui::quad::obfuscation_tick();
        let force_uni = valkyria_ui::quad::force_unicode_font();
        let title = window.container.title.as_str();
        let rows = window.chest_rows();
        let cur_slots = window.container.slots.as_slice();
        let base_key = (
            resolution.display_width,
            resolution.display_height,
            resolution.scale_factor,
            force_uni,
            mouse_x_px.to_bits(),
            mouse_y_px.to_bits(),
            self.advanced_tooltips,
        );
        {
            let cache = self.caches.chest_screen.borrow();
            if let Some(ck) = cache.key
                && let Some(ref arc) = cache.batches
            {
                let eff_obf = if cache.any_obfuscated { obf_tick } else { 0 };
                if ck
                    == (
                        base_key.0,
                        base_key.1,
                        base_key.2,
                        base_key.3,
                        base_key.4,
                        base_key.5,
                        base_key.6,
                        eff_obf,
                        rows,
                    )
                    && cache.tooltip_scroll_rev == self.extras.tooltip_scroll_rev
                    && cache.title == title
                    && cache.slots.as_slice() == cur_slots
                    && cache.cursor == self.inventory.cursor
                {
                    return (cache.version, std::sync::Arc::clone(arc));
                }
            }
        }
        let cursor_slot = self.inventory.cursor.as_ref().map(|st| {
            self.inventory_icon(st, false)
        });
        let slot_items: Vec<SlotItem> = cur_slots
            .iter()
            .map(|opt| match opt {
                Some(st) => self.inventory_icon(st, self.advanced_tooltips),
                None => SlotItem::default(),
            })
            .collect();
        let any_obf = title.contains("§k")
            || title.contains("§K")
            || slot_items.iter().any(|s| {
                s.display_name.contains("§k")
                    || s.display_name.contains("§K")
                    || s.lore.iter().any(|l| l.contains("§k") || l.contains("§K"))
                    || s.count_override
                        .as_ref()
                        .is_some_and(|c| c.contains("§k") || c.contains("§K"))
            })
            || cursor_slot.as_ref().is_some_and(|s| {
                s.display_name.contains("§k")
                    || s.display_name.contains("§K")
                    || s.lore.iter().any(|l| l.contains("§k") || l.contains("§K"))
                    || s.count_override
                        .as_ref()
                        .is_some_and(|c| c.contains("§k") || c.contains("§K"))
            });
        let batches = build_chest_screen_ex(
            resolution,
            title,
            rows,
            &slot_items,
            cursor_slot.as_ref(),
            mouse_x_px,
            mouse_y_px,
            true,
        );
        let arc = std::sync::Arc::new(batches);
        let mut cache = self.caches.chest_screen.borrow_mut();
        let eff_obf = if any_obf { obf_tick } else { 0 };
        cache.key = Some((
            base_key.0,
            base_key.1,
            base_key.2,
            base_key.3,
            base_key.4,
            base_key.5,
            base_key.6,
            eff_obf,
            rows,
        ));
        cache.tooltip_scroll_rev = self.extras.tooltip_scroll_rev;
        cache.title.clear();
        cache.title.push_str(title);
        cache.any_obfuscated = any_obf;
        let next_seq = (cache.version & 0x00FF_FFFF_FFFF_FFFF).wrapping_add(1).max(1);
        cache.version = (0x02u64 << 56) | next_seq;
        cache.slots.clear();
        cache.slots.extend_from_slice(cur_slots);
        cache.cursor = self.inventory.cursor.clone();
        cache.batches = Some(std::sync::Arc::clone(&arc));
        (cache.version, arc)
    }

    /// Exact-equality cache for the ESC Pause Menu (`SessionScreen::PauseMenu`), promoting
    /// steady pause overlays directly to GPU `VkRetainedBuf` with zero CPU quad rebuilds.
    pub(super) fn build_pause_screen_cached(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> (u64, std::sync::Arc<ScreenDrawBatches>) {
        let key = (
            resolution.display_width,
            resolution.display_height,
            resolution.scale_factor,
            valkyria_ui::quad::force_unicode_font(),
            mouse_x_px.to_bits(),
            mouse_y_px.to_bits(),
            self.is_singleplayer,
            self.lan_open,
            valkyria_ui::options_view::modern_text_active(),
            self.pause_style,
        );
        {
            let cache = self.caches.pause_screen.borrow();
            if cache.key == Some(key)
                && let Some(ref arc) = cache.batches
            {
                return (cache.version, std::sync::Arc::clone(arc));
            }
        }
        let state = PauseMenuState {
            is_singleplayer: self.is_singleplayer,
            is_lan_open: self.lan_open,
        };
        let batches = valkyria_ui::screens::build_styled_pause_screen(
            resolution, &state, mouse_x_px, mouse_y_px, self.pause_style,
        );
        let arc = std::sync::Arc::new(batches);
        let mut cache = self.caches.pause_screen.borrow_mut();
        cache.key = Some(key);
        let next_seq = (cache.version & 0x00FF_FFFF_FFFF_FFFF).wrapping_add(1).max(1);
        cache.version = (0x03u64 << 56) | next_seq;
        cache.batches = Some(std::sync::Arc::clone(&arc));
        (cache.version, arc)
    }

    /// Exact-equality cache for the Creative Inventory screen (`SessionScreen::Creative`), skipping all
    /// catalog/tab/tooltip quad rebuilds and keeping steady Creative menus resident in GPU `VkRetainedBuf`.
    pub(super) fn build_creative_screen_cached(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> (
        (u64, std::sync::Arc<ScreenDrawBatches>),
        Option<ScreenDrawBatches>,
    ) {
        let obf_tick = valkyria_ui::quad::obfuscation_tick();
        let force_uni = valkyria_ui::quad::force_unicode_font();
        let tab_u8 = self.creative_state.active_tab as u8;
        let scroll_bits = self.creative_state.scroll_ratio.to_bits();
        let search_focused = self.creative_state.search_focused
            && self.creative_state.active_tab == CreativeTab::Search;
        let blink_on = if search_focused {
            if self.elapsed_secs.is_finite() {
                ((self.elapsed_secs.abs() / 0.3) as u64).is_multiple_of(2)
            } else {
                true
            }
        } else {
            false
        };
        let base_key = (
            resolution.display_width,
            resolution.display_height,
            resolution.scale_factor,
            force_uni,
            mouse_x_px.to_bits(),
            mouse_y_px.to_bits(),
            self.advanced_tooltips,
            tab_u8,
            scroll_bits,
            search_focused,
            blink_on,
        );
        {
            let cache = self.caches.creative_screen.borrow();
            if let Some(ck) = cache.key
                && let Some(ref arc) = cache.batches
            {
                let eff_obf = if cache.any_obfuscated { obf_tick } else { 0 };
                if ck
                    == (
                        base_key.0,
                        base_key.1,
                        base_key.2,
                        base_key.3,
                        base_key.4,
                        base_key.5,
                        base_key.6,
                        base_key.7,
                        base_key.8,
                        base_key.9,
                        base_key.10,
                        eff_obf,
                    )
                    && cache.tooltip_scroll_rev == self.extras.tooltip_scroll_rev
                    && cache.search_query == self.creative_state.search_query
                    && cache.slots.as_slice() == self.inventory.slots.as_slice()
                    && cache.cursor == self.inventory.cursor
                    && cache.potions.len() == self.potions.iter().count()
                    && self
                        .potions
                        .iter()
                        .zip(&cache.potions)
                        .all(|(e, &(id, amp, dur))| {
                            let ed = if e.is_duration_max {
                                32767
                            } else {
                                e.duration_ticks
                            };
                            e.id == id && e.amplifier == amp && ed == dur
                        })
                {
                    return (
                        (cache.version, std::sync::Arc::clone(arc)),
                        cache.post_doll.clone(),
                    );
                }
            }
        }
        let cursor_slot = self.inventory.cursor.as_ref().map(|st| {
            self.inventory_icon(st, false)
        });
        let any_obf = self.creative_state.hotbar.iter().any(|s| {
            s.display_name.contains("§k")
                || s.display_name.contains("§K")
                || s.lore.iter().any(|l| l.contains("§k") || l.contains("§K"))
        }) || (self.creative_state.active_tab == CreativeTab::SurvivalInventory
            && self.creative_state.survival_slots.iter().any(|s| {
                s.display_name.contains("§k")
                    || s.display_name.contains("§K")
                    || s.lore.iter().any(|l| l.contains("§k") || l.contains("§K"))
            }))
            || cursor_slot.as_ref().is_some_and(|s| {
                s.display_name.contains("§k")
                    || s.display_name.contains("§K")
                    || s.lore.iter().any(|l| l.contains("§k") || l.contains("§K"))
            });
        let potion_cards = self.active_potion_cards();
        let split_post_doll = self.creative_state.active_tab == CreativeTab::SurvivalInventory;
        let (batches, post_doll) = build_creative_screen_with_effects(
            resolution,
            &self.creative_state,
            cursor_slot.as_ref(),
            mouse_x_px,
            mouse_y_px,
            self.elapsed_secs,
            &potion_cards,
            split_post_doll,
        );
        let arc = std::sync::Arc::new(batches);
        let mut cache = self.caches.creative_screen.borrow_mut();
        let eff_obf = if any_obf { obf_tick } else { 0 };
        cache.key = Some((
            base_key.0,
            base_key.1,
            base_key.2,
            base_key.3,
            base_key.4,
            base_key.5,
            base_key.6,
            base_key.7,
            base_key.8,
            base_key.9,
            base_key.10,
            eff_obf,
        ));
        cache.tooltip_scroll_rev = self.extras.tooltip_scroll_rev;
        cache.search_query.clear();
        cache.search_query.push_str(&self.creative_state.search_query);
        cache.any_obfuscated = any_obf;
        let next_seq = (cache.version & 0x00FF_FFFF_FFFF_FFFF).wrapping_add(1).max(1);
        cache.version = (0x04u64 << 56) | next_seq;
        cache.slots.clear();
        cache.slots.extend_from_slice(&self.inventory.slots);
        cache.cursor = self.inventory.cursor.clone();
        cache.potions.clear();
        cache.potions.extend(self.potions.iter().map(|e| {
            (
                e.id,
                e.amplifier,
                if e.is_duration_max {
                    32767
                } else {
                    e.duration_ticks
                },
            )
        }));
        cache.batches = Some(std::sync::Arc::clone(&arc));
        cache.post_doll = post_doll.clone();
        ((cache.version, arc), post_doll)
    }

    /// Exact-equality cache for open Chat Input (`SessionScreen::ChatInput`), promoting steady
    /// chat input + hover tooltips directly to GPU `VkRetainedBuf`.
    pub(super) fn build_chat_screen_cached(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> (u64, std::sync::Arc<ScreenDrawBatches>) {
        let blink_on = if self.elapsed_secs.is_finite() {
            ((self.elapsed_secs.abs() / 0.3) as u64).is_multiple_of(2)
        } else {
            true
        };
        let max_lines = (((self.chat_height_focused.clamp(0.0, 1.0) * 160.0 + 20.0) / 9.0)
            .floor() as usize)
            .max(1);
        let chat_vis_key = self.chat.visual_cache_key(self.tick_count, true, max_lines);
        let key = (
            resolution.display_width,
            resolution.display_height,
            resolution.scale_factor,
            valkyria_ui::quad::force_unicode_font(),
            mouse_x_px.to_bits(),
            mouse_y_px.to_bits(),
            self.chat_input.cursor,
            blink_on,
            chat_vis_key,
        );
        {
            let cache = self.caches.chat_screen.borrow();
            if cache.key == Some(key)
                && cache.text == self.chat_input.text
                && let Some(ref arc) = cache.batches
            {
                return (cache.version, std::sync::Arc::clone(arc));
            }
        }
        let render_state = ScreenRenderState {
            mouse_x_px,
            mouse_y_px,
            time_secs: self.elapsed_secs,
            slots: &[],
            cursor_item: None,
            chat: Some(&self.chat_input),
            pause: PauseMenuState {
                is_singleplayer: self.is_singleplayer,
                is_lan_open: self.lan_open,
            },
        };
        let mut batches = build_active_screen(resolution, &valkyria_ui::ActiveScreen::ChatInput, &render_state);
        self.push_chat_hover_tooltip(&mut batches, resolution, mouse_x_px, mouse_y_px);
        let arc = std::sync::Arc::new(batches);
        let mut cache = self.caches.chat_screen.borrow_mut();
        cache.key = Some(key);
        cache.text.clear();
        cache.text.push_str(&self.chat_input.text);
        let next_seq = (cache.version & 0x00FF_FFFF_FFFF_FFFF).wrapping_add(1).max(1);
        cache.version = (0x05u64 << 56) | next_seq;
        cache.batches = Some(std::sync::Arc::clone(&arc));
        (cache.version, arc)
    }

    /// Exact-equality cache for open Crafting Table screens (`WindowKind::Crafting`), promoting steady
    /// crafting screens directly to GPU `VkRetainedBuf`.
    fn build_crafting_screen_cached(
        &self,
        resolution: ScaledResolution,
        window: &ServerWindow,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> (u64, std::sync::Arc<ScreenDrawBatches>) {
        let obf_tick = valkyria_ui::quad::obfuscation_tick();
        let force_uni = valkyria_ui::quad::force_unicode_font();
        let cur_slots = window.container.slots.as_slice();
        let base_key = (
            resolution.display_width,
            resolution.display_height,
            resolution.scale_factor,
            force_uni,
            mouse_x_px.to_bits(),
            mouse_y_px.to_bits(),
            self.advanced_tooltips,
        );
        {
            let cache = self.caches.crafting_screen.borrow();
            if let Some(ck) = cache.key
                && let Some(ref arc) = cache.batches
            {
                let eff_obf = if cache.any_obfuscated { obf_tick } else { 0 };
                if ck
                    == (
                        base_key.0,
                        base_key.1,
                        base_key.2,
                        base_key.3,
                        base_key.4,
                        base_key.5,
                        base_key.6,
                        eff_obf,
                    )
                    && cache.tooltip_scroll_rev == self.extras.tooltip_scroll_rev
                    && cache.slots.as_slice() == cur_slots
                    && cache.cursor == self.inventory.cursor
                {
                    return (cache.version, std::sync::Arc::clone(arc));
                }
            }
        }
        let cursor_slot = self.inventory.cursor.as_ref().map(|st| {
            self.inventory_icon(st, false)
        });
        let slot_items: Vec<SlotItem> = cur_slots
            .iter()
            .map(|opt| match opt {
                Some(st) => self.inventory_icon(st, self.advanced_tooltips),
                None => SlotItem::default(),
            })
            .collect();
        let any_obf = slot_items.iter().any(|s| {
            s.display_name.contains("§k")
                || s.display_name.contains("§K")
                || s.lore.iter().any(|l| l.contains("§k") || l.contains("§K"))
        }) || cursor_slot.as_ref().is_some_and(|s| {
            s.display_name.contains("§k")
                || s.display_name.contains("§K")
                || s.lore.iter().any(|l| l.contains("§k") || l.contains("§K"))
        });
        let batches = build_crafting_screen(
            resolution,
            &slot_items,
            cursor_slot.as_ref(),
            mouse_x_px,
            mouse_y_px,
        );
        let arc = std::sync::Arc::new(batches);
        let mut cache = self.caches.crafting_screen.borrow_mut();
        let eff_obf = if any_obf { obf_tick } else { 0 };
        cache.key = Some((
            base_key.0,
            base_key.1,
            base_key.2,
            base_key.3,
            base_key.4,
            base_key.5,
            base_key.6,
            eff_obf,
        ));
        cache.tooltip_scroll_rev = self.extras.tooltip_scroll_rev;
        cache.any_obfuscated = any_obf;
        let next_seq = (cache.version & 0x00FF_FFFF_FFFF_FFFF).wrapping_add(1).max(1);
        cache.version = (0x06u64 << 56) | next_seq;
        cache.slots.clear();
        cache.slots.extend_from_slice(cur_slots);
        cache.cursor = self.inventory.cursor.clone();
        cache.batches = Some(std::sync::Arc::clone(&arc));
        (cache.version, arc)
    }

    pub(crate) fn build_screen_batches_cached_with_post_doll(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> (
        Option<ScreenDrawBatches>,
        Option<(u64, std::sync::Arc<ScreenDrawBatches>)>,
        Option<ScreenDrawBatches>,
    ) {
        if !self.has_modal_screen() {
            match &self.screen {
                SessionScreen::Creative if self.container_drag.is_none() => {
                    let (cached, post_doll) = self.build_creative_screen_cached(resolution, mouse_x_px, mouse_y_px);
                    return (None, Some(cached), post_doll);
                }
                SessionScreen::Inventory if self.container_drag.is_none() => {
                    let (cached, post_doll) = self.build_inventory_screen_cached(resolution, mouse_x_px, mouse_y_px);
                    return (None, Some(cached), post_doll);
                }
                SessionScreen::Window(window) if self.container_drag.is_none() => match window.kind {
                    WindowKind::Crafting => {
                        let cached = self.build_crafting_screen_cached(resolution, window, mouse_x_px, mouse_y_px);
                        return (None, Some(cached), None);
                    }
                    WindowKind::Chest => {
                        let cached = self.build_chest_screen_cached(
                            resolution,
                            window,
                            mouse_x_px,
                            mouse_y_px,
                        );
                        return (None, Some(cached), None);
                    }
                    _ => {}
                },
                SessionScreen::PauseMenu => {
                    let cached = self.build_pause_screen_cached(resolution, mouse_x_px, mouse_y_px);
                    return (None, Some(cached), None);
                }
                SessionScreen::ChatInput => {
                    let cached = self.build_chat_screen_cached(resolution, mouse_x_px, mouse_y_px);
                    return (None, Some(cached), None);
                }
                _ => {}
            }
        }
        let (screen_batches, post_doll_batches) = self.build_screen_batches_with_post_doll(resolution, mouse_x_px, mouse_y_px);
        (screen_batches, None, post_doll_batches)
    }

    pub fn build_screen_batches_with_post_doll(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> (Option<ScreenDrawBatches>, Option<ScreenDrawBatches>) {
        if self.dead_screen {
            let player_score = self
                .extended_entities
                .state(self.self_entity_id)
                .and_then(|st| st.player())
                .map(|p| p.score)
                .filter(|&s| s > 0)
                .unwrap_or(self.xp_level * 7);
            return (
                Some(valkyria_ui::menus::build_death_screen_hardcore(
                    resolution,
                    player_score,
                    self.death_screen_ticks,
                    self.is_hardcore,
                    self.is_singleplayer,
                    mouse_x_px,
                    mouse_y_px,
                )),
                None,
            );
        }
        if let Some((_, dialog)) = &self.pending_resource_pack_prompt {
            return (
                Some(build_yes_no_screen(resolution, dialog, mouse_x_px, mouse_y_px)),
                None,
            );
        }
        if let Some(link) = &self.confirm_link_screen {
            return (
                Some(build_confirm_link_screen(resolution, link, mouse_x_px, mouse_y_px)),
                None,
            );
        }
        if let Some(credits) = &self.win_game_screen {
            return (Some(build_win_game_screen(resolution, credits)), None);
        }
        if let Some((_, cb)) = &self.command_block_screen {
            return (
                Some(build_command_block_screen(
                    resolution,
                    cb,
                    mouse_x_px,
                    mouse_y_px,
                    self.elapsed_secs,
                )),
                None,
            );
        }
        if self.sleeping {
            let mut batches = build_sleep_screen_with_chat_state(
                resolution,
                mouse_x_px,
                mouse_y_px,
                &self.chat_input,
                self.elapsed_secs,
            );
            self.push_chat_hover_tooltip(&mut batches, resolution, mouse_x_px, mouse_y_px);
            return (Some(batches), None);
        }
        if let Some(book) = &self.book_screen {
            return (
                Some(build_book_screen(resolution, book, mouse_x_px, mouse_y_px)),
                None,
            );
        }
        if let Some(sign) = &self.sign_editor {
            return (
                Some(build_sign_editor_screen(resolution, sign, mouse_x_px, mouse_y_px)),
                None,
            );
        }
        if let Some(ach) = &self.achievements_screen {
            return (
                Some(build_achievements_screen(
                    resolution,
                    ach,
                    &self.stats_store,
                    &self.creative_state.icon_overrides,
                    mouse_x_px,
                    mouse_y_px,
                    self.elapsed_secs,
                )),
                None,
            );
        }
        if let Some(st) = &self.stats_screen {
            return (
                Some(build_stats_screen(
                    resolution,
                    st,
                    &self.stats_store,
                    &self.creative_state.icon_overrides,
                    mouse_x_px,
                    mouse_y_px,
                    self.elapsed_secs,
                )),
                None,
            );
        }
        let drag_remnant = self.drag_splitting_remnant();
        let cursor_slot = self.inventory.cursor.as_ref().map(|st| {
            let mut item = self.inventory_icon(st, false);
            if let Some(rem) = drag_remnant {
                // Exact vanilla GuiContainer.java:116-120: keep icon visible (count=1) and
                // render yellow "§e0" directly through `push_item_count` when remnant == 0.
                if rem == 0 {
                    item.count = 1;
                    item.count_override = Some("§e0".to_string());
                } else {
                    item.count = rem;
                }
            }
            item
        });
        if self.screen.is_creative() {
            let potion_cards = self.active_potion_cards();
            let split_post_doll =
                self.creative_state.active_tab == CreativeTab::SurvivalInventory;
            let (batches, post_doll) =
                if split_post_doll && self.drag_slots().len() > 1 {
                    let mut preview_state = self.creative_state.clone();
                    for &s in self.drag_slots() {
                        if let Some(preview) = self.drag_split_preview_for_slot(s) {
                            let idx = s as usize;
                            if (5..=35).contains(&idx) && idx < preview_state.survival_slots.len() {
                                preview_state.survival_slots[idx] = preview;
                            } else if (36..=44).contains(&idx) {
                                preview_state.hotbar[idx - 36] = preview;
                            }
                        }
                    }
                    build_creative_screen_with_effects(
                        resolution,
                        &preview_state,
                        cursor_slot.as_ref(),
                        mouse_x_px,
                        mouse_y_px,
                        self.elapsed_secs,
                        &potion_cards,
                        split_post_doll,
                    )
                } else {
                    build_creative_screen_with_effects(
                        resolution,
                        &self.creative_state,
                        cursor_slot.as_ref(),
                        mouse_x_px,
                        mouse_y_px,
                        self.elapsed_secs,
                        &potion_cards,
                        split_post_doll,
                    )
                };
            return (Some(batches), post_doll);
        }
        if let SessionScreen::Window(window) = &self.screen {
            let title = window.container.title.as_str();
            let mut slots: Vec<_> = window.container.slots.iter().map(|slot| {
                slot.as_ref().map(|stack| self.inventory_icon(stack, self.advanced_tooltips)).unwrap_or_default()
            }).collect();
            self.apply_drag_split_slot_previews(&mut slots);
            let batches = match window.kind {
                WindowKind::Chest => build_chest_screen_ex(
                    resolution, title, window.chest_rows(), &slots, cursor_slot.as_ref(), mouse_x_px, mouse_y_px, true,
                ),
                WindowKind::Crafting => build_crafting_screen(
                    resolution, &slots, cursor_slot.as_ref(), mouse_x_px, mouse_y_px,
                ),
                WindowKind::Furnace => build_furnace_screen(
                    resolution, &self.furnace_state, &slots, cursor_slot.as_ref(), mouse_x_px, mouse_y_px,
                ),
                WindowKind::Anvil => build_anvil_screen(
                    resolution,
                    &self.anvil_state,
                    &slots,
                    cursor_slot.as_ref(),
                    mouse_x_px,
                    mouse_y_px,
                    self.elapsed_secs,
                ),
                WindowKind::EnchantingTable => build_enchanting_screen(
                    resolution,
                    &self.enchanting_state,
                    &slots,
                    cursor_slot.as_ref(),
                    mouse_x_px,
                    mouse_y_px,
                ),
                WindowKind::BrewingStand => build_brewing_screen(
                    resolution,
                    &self.brewing_state,
                    &slots,
                    cursor_slot.as_ref(),
                    mouse_x_px,
                    mouse_y_px,
                ),
                WindowKind::Dispenser => build_dispenser_screen(
                    resolution,
                    title,
                    &slots,
                    cursor_slot.as_ref(),
                    mouse_x_px,
                    mouse_y_px,
                ),
                WindowKind::Hopper => build_hopper_screen(
                    resolution,
                    title,
                    &slots,
                    cursor_slot.as_ref(),
                    mouse_x_px,
                    mouse_y_px,
                ),
                WindowKind::Beacon => build_beacon_screen(
                    resolution,
                    &self.beacon_state,
                    &slots,
                    cursor_slot.as_ref(),
                    mouse_x_px,
                    mouse_y_px,
                ),
                WindowKind::Merchant => build_merchant_screen(
                    resolution,
                    &self.merchant_state,
                    &slots,
                    cursor_slot.as_ref(),
                    mouse_x_px,
                    mouse_y_px,
                ),
                WindowKind::Horse => build_horse_inventory_screen(
                    resolution,
                    &self.horse_state,
                    &slots,
                    cursor_slot.as_ref(),
                    mouse_x_px,
                    mouse_y_px,
                ),
            };
            return (Some(batches), None);
        }
        if matches!(self.screen, SessionScreen::Inventory) {
            if self.container_drag.is_none() {
                let ((_, arc), post_doll) = self.build_inventory_screen_cached(resolution, mouse_x_px, mouse_y_px);
                return (Some((*arc).clone()), post_doll);
            }
            let mut slots: Vec<_> = self.inventory.slots.iter().map(|slot| {
                slot.as_ref().map(|stack| self.inventory_icon(stack, self.advanced_tooltips)).unwrap_or_default()
            }).collect();
            self.apply_drag_split_slot_previews(&mut slots);
            let (inventory, post_doll) = build_inventory_screen_full(
                resolution,
                &slots,
                cursor_slot.as_ref(),
                mouse_x_px,
                mouse_y_px,
                true,
                &self.active_potion_cards(),
                Some(self.empty_armor_slot_uvs()),
            );
            return (Some(inventory), post_doll);
        }

        let pause = PauseMenuState {
            is_singleplayer: self.is_singleplayer,
            is_lan_open: self.lan_open,
        };
        let batches = match self.screen {
            SessionScreen::ChatInput => {
                let render_state = ScreenRenderState {
                    mouse_x_px,
                    mouse_y_px,
                    time_secs: self.elapsed_secs,
                    slots: &[],
                    cursor_item: cursor_slot.as_ref(),
                    chat: Some(&self.chat_input),
                    pause,
                };
                let mut batches = build_active_screen(resolution, &valkyria_ui::ActiveScreen::ChatInput, &render_state);
                self.push_chat_hover_tooltip(&mut batches, resolution, mouse_x_px, mouse_y_px);
                batches
            }
            SessionScreen::PauseMenu => valkyria_ui::screens::build_styled_pause_screen(
                resolution, &pause, mouse_x_px, mouse_y_px, self.pause_style,
            ),
            _ => return (None, None),
        };
        (Some(batches), None)
    }

    /// Builds the live 3D Inventory Player Paper Doll (`GuiInventory.drawEntityOnScreen`),
    /// tracking the mouse cursor and rendering the player (with real custom/Alex/Steve skin, hidden
    /// body when locally invisible) plus full `LitEntityBatch` armor (with enchantment glint & dyed
    /// leather overlays), worn Pumpkin/Skull head item, and held item (with glint!).
    pub fn build_paper_doll(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<std::sync::Arc<(PaperDollRender, Option<EntityBatchTexture>, Vec<LitEntityBatch>)>> {
        self.build_player_preview(resolution, mouse_x_px, mouse_y_px, None)
    }

    pub(super) fn build_player_preview(
        &self,
        resolution: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        hud: Option<[f32; 4]>,
    ) -> Option<std::sync::Arc<(PaperDollRender, Option<EntityBatchTexture>, Vec<LitEntityBatch>)>> {
        if resolution.scale_factor == 0
            || self.dead_screen
            || self.sleeping
            || self.book_screen.is_some()
            || self.sign_editor.is_some()
            || self.command_block_screen.is_some()
            || self.achievements_screen.is_some()
            || self.stats_screen.is_some()
        {
            return None;
        }
        // Vanilla `GuiScreenHorseInventory.java:47`: 3D live Horse preview inside the black
        // recess (`box_gui = [gui_left + 26, gui_top + 18, 52, 52]`, feet at `(gui_left + 51, gui_top + 60)`, scale `17`).
        if let SessionScreen::Window(window) = &self.screen
            && window.kind == WindowKind::Horse
        {
            let horse_eid = window.horse_entity_id.or_else(|| self.riding.mounted_vehicle_id());
            let ent_opt = horse_eid.and_then(|eid| self.entities.get(eid));
            let ext_opt = horse_eid.and_then(|eid| self.extended_entities.state(eid));
            let is_ridden = horse_eid.is_some_and(|eid| {
                self.riding.mounted_vehicle_id() == Some(eid)
                    || self.extended_entities.riding().rider_of(eid).is_some()
            });
            let slot_saddled = window.container.slots.first()
                .and_then(Option::as_ref)
                .is_some_and(|st| st.item_id == 329 && st.count > 0);
            let slot_armor_id = window.container.slots.get(1)
                .and_then(Option::as_ref)
                .filter(|st| st.count > 0)
                .map(|st| match st.item_id {
                    417 => 1,
                    418 => 2,
                    419 => 3,
                    _ => 0,
                })
                .unwrap_or(0);
            return build_horse_paper_doll(
                resolution,
                mouse_x_px,
                mouse_y_px,
                self.tick_count as f32,
                &self.horse_state,
                ent_opt,
                ext_opt,
                is_ridden,
                slot_saddled,
                slot_armor_id,
            )
            .map(std::sync::Arc::new);
        }
        let gui_scale = resolution.scale_factor as f32;
        let (feet_gui_x, feet_gui_y, model_scale_gui, eye_offset_gui, preview_bounds_gui) =
            if let Some([x_px, y_px, width_px, height_px]) = hud {
                (
                    (x_px + width_px * 0.5) / gui_scale,
                    (y_px + height_px * 0.95) / gui_scale,
                    (height_px * 0.43).min(width_px * 0.69) / gui_scale,
                    0.,
                    [
                        (x_px / gui_scale) as i32,
                        (y_px / gui_scale) as i32,
                        (width_px / gui_scale).ceil() as i32,
                        (height_px / gui_scale).ceil() as i32,
                    ],
                )
            } else if self.screen.is_creative() && self.creative_state.active_tab == CreativeTab::SurvivalInventory
            {
                let (gui_left, gui_top) = creative_origin(resolution);
                // Exact GuiContainerCreative.java:521 (guiLeft+43, guiTop+45, scale 20, recess 33×43)
                (
                    (gui_left + 43) as f32,
                    (gui_top + 45) as f32,
                    20.0f32,
                    30.0f32,
                    [gui_left + 26, gui_top + 6, 33, 43],
                )
            } else if matches!(self.screen, SessionScreen::Inventory) {
                let (gui_left, gui_top) = inventory_origin(resolution);
                // Exact GuiInventory.java:63 (guiLeft+51, guiTop+75, scale 30)
                (
                    (gui_left + 51) as f32,
                    (gui_top + 75) as f32,
                    30.0f32,
                    50.0f32,
                    [gui_left + 26, gui_top + 8, 52, 70],
                )
            } else {
                return None;
            };

        let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(resolution, mouse_x_px, mouse_y_px)
            .map(|(x, y)| (x as f32, y as f32))
            .unwrap_or((feet_gui_x, feet_gui_y - eye_offset_gui));
        let dx = if hud.is_some() { -16. } else { feet_gui_x - mouse_gui_x };
        let dy = if hud.is_some() { 2. } else { feet_gui_y - eye_offset_gui - mouse_gui_y };
        // Exact GuiInventory.java:81-83: Math.atan(...) is in RADIANS (NOT degrees!)
        let atan_x = (dx / 40.0).atan();
        let atan_y = (dy / 40.0).atan();

        let held_opt = self.inventory.held_item().filter(|st| st.item_id > 0);
        let is_invis = self.is_self_invisible();
        let fishing_active = held_opt.is_some_and(|h| {
            h.item_id == 346 && self.has_active_fishing_bobber(self.self_entity_id)
        });
        let pd_flags: u16 = u16::from(self.self_skin_parts)
            | (u16::from(self.screen.is_creative()) << 8)
            | (u16::from(is_invis) << 10)
            | (u16::from(self.self_slim_arms) << 11)
            | (u16::from(self.self_has_custom_skin) << 12)
            | (u16::from(fishing_active) << 13);
        let pd_key = (
            resolution.display_width,
            resolution.display_height,
            resolution.scale_factor,
            mouse_x_px.to_bits(),
            mouse_y_px.to_bits(),
            self.tick_count,
            pd_flags,
            hud.map(|r| r.map(f32::to_bits)),
        );
        {
            let cache = self.caches.paper_doll.borrow();
            if cache.key == Some(pd_key)
                && cache.held.as_ref() == held_opt
                && (0..4).all(|i| {
                    cache.armor[i].as_ref()
                        == self.inventory.slots.get(5 + i).and_then(Option::as_ref)
                })
            {
                return cache.result.clone();
            }
        }
        let anim = PlayerAnimState {
            limb_swing: 0.0,
            limb_swing_amount: 0.0,
            age_in_ticks: self.tick_count as f32,
            body_yaw_deg: atan_x * 20.0,
            head_yaw_deg: atan_x * 40.0,
            head_pitch_deg: -atan_y * 20.0,
            swing_progress: 0.0,
            is_sneaking: false,
            held_item_right: if held_opt.is_some() { 1 } else { 0 },
            aimed_bow: false,
            hurt_flash: false,
        };

        let mut verts = Vec::new();
        let mut indices = Vec::new();
        if !self.is_self_invisible() {
            verts.reserve(256);
            indices.reserve(384);
            let mut p_anim = valkyria_models::mobs::player::PlayerAnimState::from(anim);
            p_anim.slim_arms = self.self_slim_arms;
            p_anim.hidden_skin_parts = (!self.self_skin_parts) & 0x7F;
            valkyria_models::mobs::player::build_player_mesh(
                [0.0, 0.0, 0.0],
                &p_anim,
                &mut verts,
                &mut indices,
            );
            if let Some(pixels) = self.extras.local_mask.as_ref() {
                valkyria_models::cosmetics::extrude_mask(&mut verts,&mut indices,144,pixels,self.extras.skin_depth);
            }
        }

        let paper_doll_skin = Some(if self.self_has_custom_skin {
            EntityBatchTexture::Extra(ExtraEntityTexture::CustomPlayerSkin)
        } else if self.self_slim_arms {
            EntityBatchTexture::Extra(ExtraEntityTexture::Alex)
        } else {
            EntityBatchTexture::Mob(MobTextureKey::Steve)
        });

        let mut lit_batches: Vec<LitEntityBatch> = Vec::new();
        for slot_idx in 5..=8 {
            if let Some(Some(st)) = self.inventory.slots.get(slot_idx)
                && let Some(spec) = ArmorPieceSpec::from_item_id(
                    st.item_id.max(0) as u16,
                    leather_dye_rgb(st),
                    stack_has_glint(st),
                )
            {
                let mut no_pool = None;
                Self::push_armor_piece_batch(
                    [0.0, 0.0, 0.0],
                    &anim,
                    &spec,
                    ArmorWearerKind::Player,
                    false,
                    0.0,
                    15,
                    15,
                    [0.0; 4],
                    true,
                    &mut no_pool,
                    &mut lit_batches,
                );
            }
        }
        if let Some(Some(helm)) = self.inventory.slots.get(5) {
            self.append_worn_head_item(
                [0.0, 0.0, 0.0],
                &anim,
                helm,
                15,
                15,
                [0.0; 4],
                &mut lit_batches,
            );
        }
        if let Some(held_st) = held_opt {
            let variant = if held_st.item_id == 346
                && self.has_active_fishing_bobber(self.self_entity_id)
            {
                ThirdPersonItemVariant::FishingRodCast
            } else {
                ThirdPersonItemVariant::Default
            };
            self.append_third_person_held_item_lit(
                ThirdPersonHolder::Player,
                [0.0, 0.0, 0.0],
                &anim,
                held_st,
                variant,
                self.self_slim_arms,
                false,
                false,
                15,
                15,
                None,
                None,
                None,
                None,
                None,
                &mut lit_batches,
            );
        }

        let result = Some(std::sync::Arc::new((
            PaperDollRender {
                feet_x_px: feet_gui_x * gui_scale,
                feet_y_px: feet_gui_y * gui_scale,
                scale_px: model_scale_gui * gui_scale,
                scissor_px: preview_scissor_px(preview_bounds_gui, gui_scale),
                verts,
                indices,
                armor_batches: Vec::new(),
                body_pitch_deg: -atan_y * 20.0,
            },
            paper_doll_skin,
            lit_batches,
        )));
        let mut cache = self.caches.paper_doll.borrow_mut();
        cache.key = Some(pd_key);
        for i in 0..4 {
            cache.armor[i] = self.inventory.slots.get(5 + i).cloned().flatten();
        }
        cache.held = held_opt.cloned();
        cache.result = result.clone();
        result
    }

    /// Builds the live 3D Enchanting Table `ModelBook` render payload for Pass 6b2
    /// (`GuiEnchantment.java:81-137`) when the Enchanting Table GUI is open.
    pub fn build_gui_enchanting_book(
        &self,
        resolution: ScaledResolution,
        partial_ticks: f32,
    ) -> Option<Gui3dBookRender> {
        if resolution.scale_factor == 0
            || self.dead_screen
        {
            return None;
        }
        let gui_scale = resolution.scale_factor as f32;
        let (gui_left, gui_top) = enchanting_origin(resolution);
        let (open, flip) = self.screen.window()?.book_pose(partial_ticks)?;
        let time_ticks = flip * 100.0;
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_enchanting_book_mesh([0.0, 0.0, 0.0], time_ticks, open, 0.0, &mut verts, &mut indices);
        if verts.is_empty() || indices.is_empty() {
            return None;
        }
        // Recover raw local `ModelBook` geometry and apply exact `GuiEnchantment.java:102-108` orientation
        let bob_y = 0.1 + (time_ticks * 0.1).sin() * 0.01;
        let m_gui = glam::Mat4::from_rotation_z(std::f32::consts::PI)
            * glam::Mat4::from_rotation_x(20.0_f32.to_radians())
            * glam::Mat4::from_translation(glam::Vec3::new(
                (1.0 - open) * 0.2,
                (1.0 - open) * 0.1,
                (1.0 - open) * 0.25,
            ))
            * glam::Mat4::from_rotation_y((-(1.0 - open) * 90.0 - 90.0).to_radians())
            * glam::Mat4::from_rotation_x(std::f32::consts::PI);
        let delta = m_gui
            * glam::Mat4::from_rotation_z(-80.0_f32.to_radians())
            * glam::Mat4::from_translation(glam::Vec3::new(-0.5, -(0.75 + bob_y), -0.5));
        for v in &mut verts {
            let p = delta.transform_point3(glam::Vec3::from(v.pos));
            let n = delta
                .transform_vector3(glam::Vec3::from(v.normal))
                .normalize_or_zero();
            v.pos = p.to_array();
            v.normal = n.to_array();
        }
        Some(Gui3dBookRender {
            center_x_px: (gui_left + 33) as f32 * gui_scale,
            center_y_px: (gui_top + 31) as f32 * gui_scale,
            scale: gui_scale,
            scissor_px: [
                (gui_left.max(0) as f32 * gui_scale) as u32,
                (gui_top.max(0) as f32 * gui_scale) as u32,
                (176.0 * gui_scale) as u32,
                (166.0 * gui_scale) as u32,
            ],
            verts,
            indices,
        })
    }
}

/// Builds the live 3D Horse preview for `GuiScreenHorseInventory` (`GuiScreenHorseInventory.java:47`).
///
/// Renders into `paper_doll_lit_batches` (leaving `PaperDollRender::verts` and `armor_batches` empty)
/// so Pass 6b draws the Horse base coat (including saddle & side-chest geometry when enabled),
/// markings translucent overlay, and Iron/Gold/Diamond horse armor layer inside the exact
/// `[gui_left + 26, gui_top + 18, 52, 52]` black preview box at feet `(gui_left + 51, gui_top + 60)`, scale `17.0`.
#[allow(clippy::too_many_arguments)]
pub fn build_horse_paper_doll(
    resolution: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
    age_in_ticks: f32,
    horse_state: &HorseInventoryState,
    ent_opt: Option<&TrackedEntity>,
    ext_opt: Option<&valkyria_entities::living_state::EntityExtendedState>,
    is_ridden: bool,
    fallback_saddled: bool,
    fallback_armor_id: u8,
) -> Option<(PaperDollRender, Option<EntityBatchTexture>, Vec<LitEntityBatch>)> {
    if resolution.scale_factor == 0 || ent_opt.is_some_and(|e| e.invisible) {
        return None;
    }
    let gui_scale = resolution.scale_factor as f32;
    let (gui_left, gui_top) = horse_origin(resolution);
    // Exact `GuiScreenHorseInventory.java:47`:
    // `GuiInventory.drawEntityOnScreen(gui_left + 51, gui_top + 60, 17, gui_left + 51 - mouseX, gui_top + 75 - 50 - mouseY, horseEntity)`
    let feet_gui_x = (gui_left + 51) as f32;
    let feet_gui_y = (gui_top + 60) as f32;
    let model_scale_gui = 17.0f32;
    let eye_offset_gui = 35.0f32; // (gui_top + 60) - 35 = gui_top + 25 = gui_top + 75 - 50
    let preview_bounds_gui = [gui_left + 26, gui_top + 18, 52, 52];

    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(resolution, mouse_x_px, mouse_y_px)
        .map(|(x, y)| (x as f32, y as f32))
        .unwrap_or((feet_gui_x, feet_gui_y - eye_offset_gui));
    let dx = feet_gui_x - mouse_gui_x;
    let dy = feet_gui_y - eye_offset_gui - mouse_gui_y;
    // Exact `GuiInventory.java:80-83`: `Math.atan(...)` in radians!
    let atan_x = (dx / 40.0).atan();
    let atan_y = (dy / 40.0).atan();

    let anim = PlayerAnimState {
        limb_swing: 0.0,
        limb_swing_amount: 0.0,
        age_in_ticks,
        body_yaw_deg: atan_x * 20.0,
        head_yaw_deg: atan_x * 40.0,
        head_pitch_deg: -atan_y * 20.0,
        swing_progress: 0.0,
        is_sneaking: false,
        held_item_right: 0,
        aimed_bow: false,
        hurt_flash: false,
    };

    let hm = ext_opt.and_then(|e| e.horse());
    let horse_type = hm
        .map(|h| h.horse_type_id())
        .unwrap_or_else(|| if horse_state.can_wear_armor { 0 } else { 1 });
    let saddled = hm.map(|h| h.is_saddled()).unwrap_or(fallback_saddled);
    let chested = hm
        .map(|h| h.has_chest())
        .unwrap_or(horse_state.has_chest);
    let armor_id = hm.map(|h| h.armor_id()).unwrap_or(fallback_armor_id);
    let flags = HorseVisualFlags {
        saddled,
        chested,
        is_donkey_or_mule: hm
            .map(|h| h.is_donkey_or_mule())
            .unwrap_or(matches!(horse_type, 1 | 2)),
        is_ridden,
        is_baby: ent_opt.is_some_and(|e| e.is_baby),
        horse_type,
        rearing: ext_opt.map(|e| e.horse_rearing_amount(1.0)).unwrap_or(0.0),
        mouth_open: ext_opt.map(|e| e.horse_mouth_openness(1.0)).unwrap_or(0.0),
        eating: ext_opt.map(|e| e.horse_eating_amount(1.0)).unwrap_or(0.0),
        tail_swishing: ext_opt.is_some_and(|e| e.horse_tail_swishing()),
        death_time: 0.0,
    };

    let is_upside_down = ent_opt
        .and_then(|e| e.custom_name.as_deref())
        .or_else(|| ext_opt.and_then(|e| e.custom_name.as_deref()))
        .map(strip_name_formatting)
        .as_deref()
        .is_some_and(is_name_tag_upside_down);
    let ent_height = ent_opt.map(|e| e.height).unwrap_or(1.6);

    let mut lit_batches: Vec<LitEntityBatch> = Vec::with_capacity(3);

    // 1. Horse base coat (plus saddle/bridle/stirrups/reins & donkey/mule side chests)
    let mut mv = Vec::new();
    let mut mi = Vec::new();
    build_horse_mesh_with_flags([0.0, 0.0, 0.0], &anim, &flags, &mut mv, &mut mi);
    if is_upside_down {
        apply_upside_down_transform(&mut mv, [0.0, 0.0, 0.0], ent_height, anim.body_yaw_deg);
    }
    let htex = match horse_type {
        1 => ExtraEntityTexture::HorseDonkey,
        2 => ExtraEntityTexture::HorseMule,
        3 => ExtraEntityTexture::HorseZombie,
        4 => ExtraEntityTexture::HorseSkeleton,
        _ => match hm.map(|h| h.coat_color()).unwrap_or(3) {
            0 => ExtraEntityTexture::HorseWhite,
            1 => ExtraEntityTexture::HorseCreamy,
            2 => ExtraEntityTexture::HorseChestnut,
            4 => ExtraEntityTexture::HorseBlack,
            5 => ExtraEntityTexture::HorseGray,
            6 => ExtraEntityTexture::HorseDarkBrown,
            _ => ExtraEntityTexture::HorseBrown,
        },
    };
    if !mv.is_empty() && !mi.is_empty() {
        lit_batches.push(LitEntityBatch::opaque(
            EntityBatchTexture::Extra(htex),
            mv,
            mi,
            15,
            15,
        ));
    }

    // 2. Markings & Armor overlays (standard Horse `horse_type == 0`, matching `RenderHorse.java`)
    if horse_type == 0 {
        let mark_tex = match hm.map(|h| h.markings()).unwrap_or(0) {
            1 => Some(ExtraEntityTexture::HorseMarkingsWhite),
            2 => Some(ExtraEntityTexture::HorseMarkingsWhitefield),
            3 => Some(ExtraEntityTexture::HorseMarkingsWhitedots),
            4 => Some(ExtraEntityTexture::HorseMarkingsBlackdots),
            _ => None,
        };
        if let Some(mtex) = mark_tex {
            let mut mkv = Vec::new();
            let mut mki = Vec::new();
            build_horse_markings_mesh([0.0, 0.0, 0.0], &anim, &flags, &mut mkv, &mut mki);
            if is_upside_down {
                apply_upside_down_transform(
                    &mut mkv,
                    [0.0, 0.0, 0.0],
                    ent_height,
                    anim.body_yaw_deg,
                );
            }
            if !mkv.is_empty() && !mki.is_empty() {
                lit_batches.push(LitEntityBatch::translucent(
                    EntityBatchTexture::Extra(mtex),
                    mkv,
                    mki,
                    15,
                    15,
                    false,
                ));
            }
        }

        let armor_tex = match armor_id {
            1 => Some(ExtraEntityTexture::HorseArmorIron),
            2 => Some(ExtraEntityTexture::HorseArmorGold),
            3 => Some(ExtraEntityTexture::HorseArmorDiamond),
            _ => None,
        };
        if let Some(atex) = armor_tex {
            let mut av = Vec::new();
            let mut ai = Vec::new();
            build_horse_armor_mesh([0.0, 0.0, 0.0], &anim, &flags, &mut av, &mut ai);
            if is_upside_down {
                apply_upside_down_transform(
                    &mut av,
                    [0.0, 0.0, 0.0],
                    ent_height,
                    anim.body_yaw_deg,
                );
            }
            if !av.is_empty() && !ai.is_empty() {
                lit_batches.push(LitEntityBatch::opaque(
                    EntityBatchTexture::Extra(atex),
                    av,
                    ai,
                    15,
                    15,
                ));
            }
        }
    }

    if lit_batches.is_empty() {
        return None;
    }

    Some((
        PaperDollRender {
            feet_x_px: feet_gui_x * gui_scale,
            feet_y_px: feet_gui_y * gui_scale,
            scale_px: model_scale_gui * gui_scale,
            scissor_px: preview_scissor_px(preview_bounds_gui, gui_scale),
            verts: Vec::new(),
            indices: Vec::new(),
            armor_batches: Vec::new(),
            body_pitch_deg: -atan_y * 20.0,
        },
        None,
        lit_batches,
    ))
}

