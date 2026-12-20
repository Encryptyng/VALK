//! Scripted inventory and world screenshots for the capture CLI.

use crate::session::SessionScreen;
use crate::session::GameSession;
use valkyria_nbt::ItemStack;
use valkyria_render::FrameInput;
use valkyria_ui::containers_ui::{CreativeTab, creative_catalog_slot_pos, creative_origin};
use valkyria_ui::ScaledResolution;
use valkyria_world::ClientWorld;
use std::path::PathBuf;

pub(crate) struct CaptureShotsScript {
    pub(crate) out_dir: PathBuf,
    pub(crate) ready_frames: u32,
    pub(crate) stage: u8,
}

impl CaptureShotsScript {
    pub(super) fn step(
        &mut self,
        session: &mut GameSession,
        world: &ClientWorld,
        res: ScaledResolution,
        scripted_input: &mut FrameInput,
    ) -> (Option<PathBuf>, bool) {
        let mut scripted_shot = None;
        let mut scripted_quit = false;
        if session.spawned && world.chunks.len() >= 25 {
            self.ready_frames += 1;
        }
        if self.ready_frames >= 20 {
            // Seed representative hotbar + diamond armor once for visual inspection
            if self.stage == 0 {
                let stack = |id: i16, count: u8, damage: i16| {
                    Some(ItemStack {
                        item_id: id,
                        count,
                        damage,
                        nbt: None,
                    })
                };
                session.inventory.slots[5] = stack(310, 1, 0); // Diamond Helmet
                session.inventory.slots[6] = stack(311, 1, 0); // Diamond Chestplate
                session.inventory.slots[7] = stack(312, 1, 0); // Diamond Leggings
                session.inventory.slots[8] = stack(313, 1, 0); // Diamond Boots
                session.inventory.slots[36] = stack(2, 64, 0); // Grass Block
                session.inventory.slots[37] = stack(276, 1, 0); // Diamond Sword
                session.inventory.slots[38] = stack(373, 1, 16421); // Splash Healing II
                session.inventory.slots[39] = stack(53, 16, 0); // Oak Stairs
                session.inventory.slots[40] = stack(89, 32, 0); // Glowstone
                session.inventory.slots[41] = stack(20, 64, 0); // Glass
                session.inventory.slots[42] = stack(44, 12, 0); // Stone Slab
                session.inventory.slots[43] = stack(116, 1, 0); // Enchanting Table
                session.inventory.slots[44] = stack(383, 4, 50); // Creeper Spawn Egg
                session.sync_creative_hotbar();
            }
            let gui_scale = res.scale_factor.max(1) as f32;
            match self.stage {
                0 => {
                    // Shot 1: 3D World + F3 + 3D Isometric Hotbar
                    session.f3_debug_open = true;
                    session.set_screen(SessionScreen::None);
                    scripted_shot = Some(self.out_dir.join("01_world_hud_f3.png"));
                }
                1 => {
                    // Shot 2: Creative Building Blocks + Hover over Obsidian + Vanilla Tooltip
                    session.f3_debug_open = false;
                    session.set_screen(SessionScreen::Creative);
                    session.creative_state.select_tab(CreativeTab::BuildingBlocks);
                    session.creative_state.set_scroll_ratio(0.5);
                    let (gui_left, gui_top) = creative_origin(res);
                    // Aim mouse directly at slot 26 (row 2 col 8)
                    if let Some((slot_x, slot_y)) = creative_catalog_slot_pos(26) {
                        scripted_input.mouse_x_px = (gui_left + slot_x + 8) as f32 * gui_scale;
                        scripted_input.mouse_y_px = (gui_top + slot_y + 8) as f32 * gui_scale;
                    }
                    scripted_shot = Some(self.out_dir.join("02_creative_building_hover.png"));
                }
                2 => {
                    // Shot 3: Creative Brewing Tab (2-layer colored potions!)
                    session.set_screen(SessionScreen::Creative);
                    session.creative_state.select_tab(CreativeTab::Brewing);
                    scripted_input.mouse_x_px = 10.0;
                    scripted_input.mouse_y_px = 10.0;
                    scripted_shot = Some(self.out_dir.join("03_creative_brewing_potions.png"));
                }
                3 => {
                    // Shot 4: Creative Survival Inventory Tab (tab_inventory.png + 3D Paper Doll!)
                    session.set_screen(SessionScreen::Creative);
                    session.sync_creative_hotbar();
                    session.creative_state.select_tab(CreativeTab::SurvivalInventory);
                    scripted_input.mouse_x_px = (res.display_width as f32) * 0.65;
                    scripted_input.mouse_y_px = (res.display_height as f32) * 0.40;
                    scripted_shot = Some(self.out_dir.join("04_creative_survival_tab.png"));
                }
                4 => {
                    // Shot 5: Full Survival Inventory (inventory.png + 3D Steve + Diamond Armor!)
                    session.set_screen(SessionScreen::Inventory);
                    scripted_input.mouse_x_px = (res.display_width as f32) * 0.62;
                    scripted_input.mouse_y_px = (res.display_height as f32) * 0.38;
                    scripted_shot = Some(self.out_dir.join("05_survival_inventory.png"));
                }
                _ => {
                    scripted_quit = true;
                }
            }
            self.stage += 1;
        }

        (scripted_shot, scripted_quit)
    }
}
