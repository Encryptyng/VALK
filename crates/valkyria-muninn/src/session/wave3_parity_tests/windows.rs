//! Container input, inventory windows, icons and GUI packet ordering.
use super::*;

#[test]
fn wave8_horse_gui_paper_doll_builds_lit_batches_with_layers_and_exact_box() {
    let resolution = ScaledResolution::new(854, 480, 2, false);
    let gui_scale = resolution.scale_factor as f32;
    let (gui_left, gui_top) = horse_origin(resolution);

    // Register a saddled, white-marked, diamond-armored chestnut Horse (`mob 100`)
    let mut ext_map = ExtendedEntityMap::new();
    ext_map.register_entity(77, EntityKind::Mob(100));
    // DW 16 = 0x04 (saddled), DW 19 = 0 (Horse), DW 20 = 2 (Chestnut) | (1 << 8) (White markings), DW 22 = 3 (Diamond armor)
    ext_map.apply_metadata(
        77,
        &[
            MetadataEntry {
                index: 16,
                value: MetadataValue::Int(0x04),
            },
            MetadataEntry {
                index: 19,
                value: MetadataValue::Byte(0),
            },
            MetadataEntry {
                index: 20,
                value: MetadataValue::Int(2 | (1 << 8)),
            },
            MetadataEntry {
                index: 22,
                value: MetadataValue::Int(3),
            },
        ],
    );
    let horse_state = HorseInventoryState::new();
    let ext = ext_map.state(77);

    let (pd, skin, batches) = build_horse_paper_doll(
        resolution,
        ((gui_left + 100) as f32) * gui_scale,
        ((gui_top + 20) as f32) * gui_scale,
        40.0,
        &horse_state,
        None,
        ext,
        false,
        false,
        0,
    )
    .expect("horse GUI paper doll should build");

    // Exact `GuiScreenHorseInventory.java:47` coordinates & Pass 6b empty-verts contract
    assert!(pd.verts.is_empty());
    assert!(pd.indices.is_empty());
    assert!(pd.armor_batches.is_empty());
    assert!(skin.is_none());
    assert_eq!(pd.feet_x_px, ((gui_left + 51) as f32) * gui_scale);
    assert_eq!(pd.feet_y_px, ((gui_top + 60) as f32) * gui_scale);
    assert_eq!(pd.scale_px, 17.0 * gui_scale);
    assert_eq!(
        pd.scissor_px,
        [
            ((gui_left + 26) as u32) * 2,
            ((gui_top + 18) as u32) * 2,
            52 * 2,
            52 * 2
        ]
    );
    // Base coat + markings overlay (translucent) + diamond armor overlay = 3 batches
    assert_eq!(batches.len(), 3);
    assert_eq!(
        batches[0].texture,
        EntityBatchTexture::Extra(ExtraEntityTexture::HorseChestnut)
    );
    assert!(!batches[0].translucent);
    assert_eq!(
        batches[1].texture,
        EntityBatchTexture::Extra(ExtraEntityTexture::HorseMarkingsWhite)
    );
    assert!(batches[1].translucent);
    assert_eq!(
        batches[2].texture,
        EntityBatchTexture::Extra(ExtraEntityTexture::HorseArmorDiamond)
    );
    assert!(!batches[2].translucent);

    // Chested Donkey (`horse_type = 1`, DW 16 = 0x08) builds Donkey texture with extra chest geometry and no armor/markings
    ext_map.register_entity(78, EntityKind::Mob(100));
    ext_map.apply_metadata(
        78,
        &[
            MetadataEntry {
                index: 16,
                value: MetadataValue::Int(0x08),
            },
            MetadataEntry {
                index: 19,
                value: MetadataValue::Byte(1),
            },
        ],
    );
    let (_, _, donkey_batches) = build_horse_paper_doll(
        resolution,
        ((gui_left + 51) as f32) * gui_scale,
        ((gui_top + 25) as f32) * gui_scale,
        0.0,
        &HorseInventoryState::donkey(true),
        None,
        ext_map.state(78),
        false,
        false,
        0,
    )
    .expect("donkey GUI paper doll should build");
    assert_eq!(donkey_batches.len(), 1);
    assert_eq!(
        donkey_batches[0].texture,
        EntityBatchTexture::Extra(ExtraEntityTexture::HorseDonkey)
    );

    // Comparing unsaddled vs saddled standard horse confirms saddle geometry is added
    ext_map.register_entity(79, EntityKind::Mob(100));
    ext_map.apply_metadata(
        79,
        &[
            MetadataEntry {
                index: 16,
                value: MetadataValue::Int(0),
            },
            MetadataEntry {
                index: 19,
                value: MetadataValue::Byte(0),
            },
            MetadataEntry {
                index: 20,
                value: MetadataValue::Int(2),
            },
            MetadataEntry {
                index: 22,
                value: MetadataValue::Int(0),
            },
        ],
    );
    let (_, _, bare_batches) = build_horse_paper_doll(
        resolution,
        ((gui_left + 100) as f32) * gui_scale,
        ((gui_top + 20) as f32) * gui_scale,
        40.0,
        &horse_state,
        None,
        ext_map.state(79),
        false,
        false,
        0,
    )
    .expect("bare horse should build");
    assert!(batches[0].verts.len() > bare_batches[0].verts.len());
}

#[test]
fn wave12b_mode5_can_drag_into_slot_creative_mmb_drag_and_release_slot() {
    let (mut sess, _s2c_tx, c2s_rx, _conn) = make_test_session();
    let resolution = ScaledResolution::new(854, 480, 2, false);
    let slot_center_px = |sess: &GameSession, slot: i16| -> (f32, f32) {
        let (gx, gy) = sess.slot_gui_pos(resolution, slot).expect("slot gui pos");
        (((gx + 8) * resolution.scale_factor as i32) as f32, ((gy + 8) * resolution.scale_factor as i32) as f32)
    };

    // 1. `can_drag_into_slot`: full stack (`ex.count == max_stack_size`, `<= lim`) MUST be allowed!
    sess.set_screen(SessionScreen::Inventory);
    let cobble64 = ItemStack::new(4, 64, 0);
    sess.inventory.slots[9] = Some(cobble64.clone());
    assert!(
        sess.can_drag_into_slot(9, &cobble64),
        "Container.canAddItemToSlot(slot, stack, true) allows ex.count == max_stack_size"
    );
    // Armor slot validation rejects cobblestone in helmet slot 5, accepts diamond helmet (310)
    assert!(!sess.can_drag_into_slot(5, &cobble64));
    assert!(sess.can_drag_into_slot(5, &ItemStack::new(310, 1, 0)));
    // Craft output slot 0 is never draggable
    assert!(!sess.can_drag_into_slot(0, &cobble64));

    // 2. Furnace `is_item_valid`: slot 1 accepts coal (263) & bucket (325), rejects cobble (4); slot 2 rejects all
    sess.set_screen(SessionScreen::None);
    sess.set_screen(SessionScreen::from_container(OpenContainer::open_for_player(
        1,
        "minecraft:furnace",
        "Furnace",
        3,
        &sess.inventory,
    )));
    assert!(sess.can_drag_into_slot(0, &cobble64));
    assert!(sess.can_drag_into_slot(1, &ItemStack::new(263, 4, 0)));
    assert!(sess.can_drag_into_slot(1, &ItemStack::new(325, 1, 0)));
    assert!(!sess.can_drag_into_slot(1, &cobble64));
    assert!(!sess.can_drag_into_slot(2, &ItemStack::new(263, 4, 0)));

    // 3. Brewing Stand `is_item_valid`: slots 0..=2 accept potion (373) & bottle (374),
    //    slot 3 accepts nether wart (372) & pufferfish (349:3), rejects raw cod (349:0) & cobble
    sess.set_screen(SessionScreen::from_container(OpenContainer::open_for_player(
        2,
        "minecraft:brewing_stand",
        "Brewing Stand",
        4,
        &sess.inventory,
    )));
    assert!(sess.can_drag_into_slot(0, &ItemStack::new(373, 1, 0)));
    assert!(sess.can_drag_into_slot(2, &ItemStack::new(374, 2, 0)));
    assert!(!sess.can_drag_into_slot(1, &cobble64));
    assert!(sess.can_drag_into_slot(3, &ItemStack::new(372, 4, 0)));
    assert!(sess.can_drag_into_slot(3, &ItemStack::new(349, 2, 3)));
    assert!(!sess.can_drag_into_slot(3, &ItemStack::new(349, 2, 0)));
    assert!(!sess.can_drag_into_slot(3, &cobble64));

    // 4. Enchanting Table & Beacon `is_item_valid`
    sess.set_screen(SessionScreen::from_container(OpenContainer::open_for_player(
        3,
        "minecraft:enchanting_table",
        "Enchant",
        2,
        &sess.inventory,
    )));
    assert!(sess.can_drag_into_slot(1, &ItemStack::new(351, 4, 4))); // lapis
    assert!(!sess.can_drag_into_slot(1, &ItemStack::new(351, 4, 15))); // bone meal
    sess.set_screen(SessionScreen::from_container(OpenContainer::open_for_player(
        4,
        "minecraft:beacon",
        "Beacon",
        1,
        &sess.inventory,
    )));
    assert!(sess.can_drag_into_slot(0, &ItemStack::new(388, 2, 0))); // emerald
    assert!(!sess.can_drag_into_slot(0, &cobble64));

    // 5. Horse `is_item_valid` including `horse_can_wear_armor` (Horse vs Donkey/Mule)
    let mut horse_c = OpenContainer::open_for_player(
        5,
        "EntityHorse",
        "Horse",
        2,
        &sess.inventory,
    );
    horse_c.horse_can_wear_armor = true;
    sess.horse_state.can_wear_armor = true;
    sess.set_screen(SessionScreen::from_container(horse_c));
    assert!(sess.can_drag_into_slot(0, &ItemStack::new(329, 1, 0))); // saddle when empty
    assert!(sess.can_drag_into_slot(1, &ItemStack::new(419, 1, 0))); // diamond horse armor
    assert!(!sess.can_drag_into_slot(1, &cobble64));
    // Occupied saddle slot rejects saddle (`!this.getHasStack()`)
    sess.open_container_mut().unwrap().slots[0] = Some(ItemStack::new(329, 1, 0));
    assert!(!sess.can_drag_into_slot(0, &ItemStack::new(329, 1, 0)));
    // Donkey/Mule (`horse_can_wear_armor = false`) rejects horse armor in slot 1
    sess.open_container_mut().unwrap().horse_can_wear_armor = false;
    sess.horse_state.can_wear_armor = false;
    assert!(!sess.can_drag_into_slot(1, &ItemStack::new(419, 1, 0)));

    // 6. Creative MMB Mode 5 drag (`buttons 8 / 9 / 10`, full max stack placed in each slot)
    sess.set_screen(SessionScreen::Inventory);
    sess.gamemode = 1;
    sess.inventory.set_creative(true);
    sess.inventory.slots[10] = None;
    sess.inventory.slots[11] = None;
    sess.inventory.cursor = Some(ItemStack::new(4, 2, 0));
    let (x10, y10) = slot_center_px(&sess, 10);
    let (x11, y11) = slot_center_px(&sess, 11);
    // Press MMB over slot 10 -> starts drag_split_button == 2
    sess.handle_container_hotkey(resolution, x10, y10, None, false, false, true);
    assert!(sess.container_drag.is_some());
    assert_eq!(sess.container_drag.as_ref().unwrap().button, 2);
    // Hold MMB while moving over slot 11
    sess.update_container_drag(resolution, x11, y11, false, false, true);
    assert_eq!(sess.drag_slots(), vec![10, 11]);
    // Release MMB -> commits Mode 5 with buttons 8, 9, 9, 10 and fills both slots with 64 cobble
    sess.update_container_drag(resolution, x11, y11, false, false, false);
    assert!(sess.container_drag.is_none());
    assert_eq!(sess.inventory.slots[10], Some(ItemStack::new(4, 64, 0)));
    assert_eq!(sess.inventory.slots[11], Some(ItemStack::new(4, 64, 0)));
    let mode5_pkts: Vec<(i16, i8, i8)> = c2s_rx
        .try_iter()
        .filter_map(|p| match p {
            ClientPacket::ClickWindow {
                slot, button, mode, ..
            } => Some((slot, button, mode)),
            _ => None,
        })
        .collect();
    assert_eq!(
        mode5_pkts,
        vec![(-999, 8, 5), (10, 9, 5), (11, 9, 5), (-999, 10, 5)]
    );

    // 7. Single-slot drag release outside GUI drops cursor (`-999`), NOT committing on `init_slot`!
    sess.inventory.slots[12] = None;
    sess.inventory.cursor = Some(ItemStack::new(1, 5, 0));
    let (x12, y12) = slot_center_px(&sess, 12);
    sess.handle_screen_click(resolution, x12, y12, false, false);
    assert!(sess.container_drag.is_some());
    // Release far outside GUI panel at (2.0, 2.0)
    sess.update_container_drag(resolution, 2.0, 2.0, false, false, false);
    assert!(sess.container_drag.is_none());
    assert_eq!(
        sess.inventory.slots[12], None,
        "releasing outside GUI must NOT place into init_slot 12"
    );
    assert_eq!(sess.inventory.cursor, None);
    let release_pkts: Vec<(i16, i8, i8)> = c2s_rx
        .try_iter()
        .filter_map(|p| match p {
            ClientPacket::ClickWindow {
                slot, button, mode, ..
            } => Some((slot, button, mode)),
            _ => None,
        })
        .collect();
    assert_eq!(release_pkts, vec![(-999, 0, 0)]);
}

#[test]
fn wave12b_anvil_slot0_s2f_and_s30_sync_mc_item_name() {
    let (mut sess, s2c_tx, c2s_rx, _conn) = make_test_session();
    let mut world = ClientWorld::new();

    // Helper to drain `MC|ItemName` strings from outgoing C17 packets
    let drain_item_names = |rx: &std::sync::mpsc::Receiver<ClientPacket>| -> Vec<String> {
        rx.try_iter()
            .filter_map(|pkt| match pkt {
                ClientPacket::CustomPayload { channel, data }
                    if channel == "MC|ItemName" =>
                {
                    let mut cur = std::io::Cursor::new(data.as_slice());
                    valkyria_protocol::read_string(&mut cur).ok()
                }
                _ => None,
            })
            .collect()
    };

    // Open Anvil (window_id = 7)
    let _ = s2c_tx.send(ServerPacket::OpenWindow {
        window_id: 7,
        window_type: "minecraft:anvil".to_owned(),
        title_json: r#"{"text":"Repair & Name"}"#.to_owned(),
        slot_count: 0,
        entity_id: None,
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.window_kind(), Some(WindowKind::Anvil));
    assert!(drain_item_names(&c2s_rx).is_empty());

    // 1. Server sends S2F(slot=0, un-renamed Diamond Sword): must sync name_field AND
    //    immediately emit MC|ItemName("") so server clears any stale previous rename text!
    let _ = s2c_tx.send(ServerPacket::SetSlot {
        window_id: 7,
        slot: 0,
        item: Some(ItemStack::new(276, 1, 0)),
    });
    sess.pump_packets(&mut world);
    assert!(sess.anvil_state.name_field.enabled);
    assert_eq!(drain_item_names(&c2s_rx), vec!["".to_owned()]);

    // 2. Server clears slot 0 via S2F(slot=0, None): disables name_field, sends NO MC|ItemName
    let _ = s2c_tx.send(ServerPacket::SetSlot {
        window_id: 7,
        slot: 0,
        item: None,
    });
    sess.pump_packets(&mut world);
    assert!(!sess.anvil_state.name_field.enabled);
    assert!(drain_item_names(&c2s_rx).is_empty());

    // 3. Server places custom-named sword "Excalibur" in slot 0 via S2F: emits MC|ItemName("Excalibur")
    let mut display = NbtCompound::new();
    display.insert("Name", NbtTag::String("Excalibur".to_owned()));
    let mut nbt = NbtCompound::new();
    nbt.insert("display", NbtTag::Compound(display));
    let named_sword = ItemStack {
        item_id: 276,
        count: 1,
        damage: 0,
        nbt: Some(nbt),
    };
    let _ = s2c_tx.send(ServerPacket::SetSlot {
        window_id: 7,
        slot: 0,
        item: Some(named_sword.clone()),
    });
    sess.pump_packets(&mut world);
    assert_eq!(sess.anvil_state.name_field.text(), "Excalibur");
    assert_eq!(drain_item_names(&c2s_rx), vec!["Excalibur".to_owned()]);

    // 4. S30 WindowItems populating slot 0 with a plain Iron Pickaxe also emits MC|ItemName("")
    let mut items = vec![None; 39];
    items[0] = Some(ItemStack::new(257, 1, 0));
    let _ = s2c_tx.send(ServerPacket::WindowItems {
        window_id: 7,
        items,
    });
    sess.pump_packets(&mut world);
    assert_eq!(drain_item_names(&c2s_rx), vec!["".to_owned()]);
}

#[test]
fn wave12b_shift_double_click_chest_half_nbt_and_extra_container_mode6() {
    let (mut sess, _s2c_tx, c2s_rx, _conn) = make_test_session();
    let resolution = ScaledResolution::new(854, 480, 2, false);
    let slot_center_px = |sess: &GameSession, slot: i16| -> (f32, f32) {
        let (gx, gy) = sess.slot_gui_pos(resolution, slot).expect("slot gui pos");
        (((gx + 8) * resolution.scale_factor as i32) as f32, ((gy + 8) * resolution.scale_factor as i32) as f32)
    };

    // 1. Chest Shift+Double-Click:
    //    - Cursor holds Dirt (id 3) — DIFFERENT from clicked Cobblestone (id 4)!
    //    - Chest slot 0 = Cobblestone (plain), Chest slot 1 = Cobblestone (plain),
    //      Chest slot 2 = Cobblestone (custom NBT "Special"),
    //      Player slot 27 (first player slot in 27-slot chest) = Cobblestone (plain).
    sess.inventory.slots[9] = Some(ItemStack::new(4, 10, 0)); // maps to chest window slot 27
    let mut chest = OpenContainer::open_for_player(
        2,
        "minecraft:chest",
        "Chest",
        27,
        &sess.inventory,
    );
    chest.slots[0] = Some(ItemStack::new(4, 16, 0));
    chest.slots[1] = Some(ItemStack::new(4, 32, 0));
    let mut special_disp = NbtCompound::new();
    special_disp.insert("Name", NbtTag::String("Special".to_owned()));
    let mut special_nbt = NbtCompound::new();
    special_nbt.insert("display", NbtTag::Compound(special_disp));
    let special_cobble = ItemStack {
        item_id: 4,
        count: 8,
        damage: 0,
        nbt: Some(special_nbt),
    };
    chest.slots[2] = Some(special_cobble.clone());
    sess.set_screen(SessionScreen::from_container(chest));
    sess.inventory.cursor = Some(ItemStack::new(3, 5, 0)); // Dirt on cursor!

    let (x0, y0) = slot_center_px(&sess, 0);
    sess.elapsed_secs = 1.0;
    sess.handle_screen_click(resolution, x0, y0, false, true); // Shift+Click 1 on Chest slot 0
    assert_eq!(sess.shift_clicked_slot, Some(ItemStack::new(4, 16, 0)));
    sess.elapsed_secs = 1.1;
    sess.handle_screen_click(resolution, x0, y0, false, true); // Shift+Click 2 (<250ms) -> bulk move!

    let clicked_slots: Vec<(i16, i8)> = c2s_rx
        .try_iter()
        .filter_map(|p| match p {
            ClientPacket::ClickWindow { slot, mode, .. } => Some((slot, mode)),
            _ => None,
        })
        .collect();
    // MUST move ONLY Chest slot 0 and Chest slot 1 (NEVER slot 2 w/ different NBT, NEVER player slot 27!)
    assert_eq!(clicked_slots, vec![(0, 1), (1, 1)]);
    let c = sess.open_container().unwrap();
    assert_eq!(c.slots[0], None);
    assert_eq!(c.slots[1], None);
    assert_eq!(
        c.slots[2],
        Some(special_cobble),
        "NBT-mismatched cobblestone must NOT be quick-moved"
    );
    // Player slot 27 kept its original 10 + received merged cobble (never moved back to chest!)
    assert!(
        c.slots[27].as_ref().is_some_and(|st| st.item_id == 4 && st.count >= 10),
        "player inventory half must NOT be bulk-moved when Shift+Double-Clicking chest half"
    );

    // 2. Extra container (Anvil) Mode 6 `PickupAll` on untakeable output slot 2 (`!anvil_can_take`)
    sess.set_screen(SessionScreen::None);
    sess.inventory.slots = std::array::from_fn(|_| None);
    sess.inventory.slots[9] = Some(ItemStack::new(4, 20, 0)); // Anvil window slot 3
    let mut anvil = OpenContainer::open_for_player(
        3,
        "minecraft:anvil",
        "Anvil",
        3,
        &sess.inventory,
    );
    anvil.anvil_can_take = false;
    anvil.slots[2] = Some(ItemStack::new(276, 1, 0)); // Unaffordable output sword
    sess.set_screen(SessionScreen::from_container(anvil));
    sess.inventory.cursor = Some(ItemStack::new(4, 10, 0));

    let (ax2, ay2) = slot_center_px(&sess, 2);
    sess.elapsed_secs = 2.0;
    sess.handle_extra_container_click(resolution, ax2, ay2, false, false);
    sess.elapsed_secs = 2.1;
    sess.handle_extra_container_click(resolution, ax2, ay2, false, false);

    let anvil_pkts: Vec<(i16, i8, i8)> = c2s_rx
        .try_iter()
        .filter_map(|p| match p {
            ClientPacket::ClickWindow {
                slot, button, mode, ..
            } => Some((slot, button, mode)),
            _ => None,
        })
        .collect();
    assert_eq!(anvil_pkts, vec![(2, 0, 0), (2, 0, 6)]);
    assert_eq!(sess.inventory.cursor, Some(ItemStack::new(4, 30, 0)));
    assert_eq!(sess.open_container().unwrap().slots[3], None);

    // 3. Extra container (Crafting Table) Mode 6 `PickupAll` on empty craft output slot 0
    sess.inventory.slots = std::array::from_fn(|_| None);
    sess.inventory.slots[9] = Some(ItemStack::new(4, 15, 0)); // Crafting window slot 10
    let bench = OpenContainer::open_for_player(
        4,
        "minecraft:crafting_table",
        "Crafting",
        10,
        &sess.inventory,
    );
    sess.set_screen(SessionScreen::from_container(bench));
    sess.inventory.cursor = Some(ItemStack::new(4, 10, 0));

    let (cx0, cy0) = slot_center_px(&sess, 0);
    sess.elapsed_secs = 3.0;
    sess.handle_extra_container_click(resolution, cx0, cy0, false, false);
    sess.elapsed_secs = 3.1;
    sess.handle_extra_container_click(resolution, cx0, cy0, false, false);

    let craft_pkts: Vec<(i16, i8, i8)> = c2s_rx
        .try_iter()
        .filter_map(|p| match p {
            ClientPacket::ClickWindow {
                slot, button, mode, ..
            } => Some((slot, button, mode)),
            _ => None,
        })
        .collect();
    assert_eq!(craft_pkts, vec![(0, 0, 0), (0, 0, 6)]);
    assert_eq!(sess.inventory.cursor, Some(ItemStack::new(4, 25, 0)));
}

#[test]
fn potion_changes_keep_inventory_and_click_targets_centered() {
    use valkyria_ui::ScreenTexture;
    let (mut sess, _tx, _rx, _conn) = make_test_session();
    sess.set_screen(SessionScreen::Inventory);
    for creative in [false, true] {
        sess.set_screen(if creative { SessionScreen::Creative } else { SessionScreen::Inventory });
        sess.creative_state.select_tab(CreativeTab::SurvivalInventory);
        for (w, h, scale) in [(2559, 1384, 2), (1280, 720, 0), (640, 480, 2)] {
            let resolution = ScaledResolution::new(w, h, scale, false);
            let gui_scale = resolution.scale_factor as f32;
            let (width, tex) = if creative {
                (195, ScreenTexture::CreativeInventory)
            } else {
                (176, ScreenTexture::GuiInventory)
            };
            let left = ((resolution.scaled_width - width) / 2) as f32 * gui_scale;
            let (x, y) = sess.slot_gui_pos(resolution, 9).unwrap();
            let (mouse_x_px, mouse_y_px) = ((x + 8) as f32 * gui_scale, (y + 8) as f32 * gui_scale);
            for active in [false, true, false] {
                sess.potions = PotionEffects::new();
                if active {
                    sess.potions.add_effect(ActivePotionEffect::new(1, 0, 200, false));
                }
                let ((_, screen), _) = if creative {
                    sess.build_creative_screen_cached(resolution, mouse_x_px, mouse_y_px)
                } else {
                    sess.build_inventory_screen_cached(resolution, mouse_x_px, mouse_y_px)
                };
                let panel = &screen.batches.iter().find(|(t, _)| *t == tex).unwrap().1;
                assert_eq!(panel.vertices[0].pos[0], left);
                assert_eq!(sess.container_slot_at_with_pos(resolution, mouse_x_px, mouse_y_px), Some((9, x, y)));
                if active {
                    let card = screen.batches.iter().filter(|(t, _)| *t == ScreenTexture::GuiInventory)
                        .flat_map(|(_, list)| list.vertices.iter())
                        .any(|v| v.pos[0] == (left - 124. * gui_scale).max(0.));
                    assert!(card, "effect should fit left of the inventory");
                }
            }
        }
    }
}

#[test]
fn wave12b_creative_inventory_pick_block_and_2x2_preview() {
    let (mut sess, _s2c_tx, c2s_rx, _conn) = make_test_session();
    let resolution = ScaledResolution::new(854, 480, 2, false);
    sess.gamemode = 1;
    sess.inventory.set_creative(true);

    let drain_c10 = |rx: &std::sync::mpsc::Receiver<ClientPacket>| -> Vec<(i16, Option<ItemStack>)> {
        rx.try_iter()
            .filter_map(|p| match p {
                ClientPacket::CreativeInventoryAction { slot, item } => Some((slot, item)),
                _ => None,
            })
            .collect()
    };

    // 1. Creative Survival tab Shift+Click sends C10 ONLY for slots that actually changed!
    sess.set_screen(SessionScreen::Creative);
    sess.creative_state.select_tab(CreativeTab::SurvivalInventory);
    sess.inventory.slots[9] = Some(ItemStack::new(4, 12, 0));
    sess.sync_creative_hotbar();
    let (sx9, sy9) = {
        let (gx, gy) = sess.slot_gui_pos(resolution, 9).expect("survival slot 9 pos");
        (((gx + 8) * resolution.scale_factor as i32) as f32, ((gy + 8) * resolution.scale_factor as i32) as f32)
    };
    sess.handle_creative_click(resolution, sx9, sy9, false, true);
    let shift_c10 = drain_c10(&c2s_rx);
    assert_eq!(
        shift_c10.len(),
        2,
        "Creative Survival shift-click must send C10 ONLY for changed slots (got {shift_c10:?})"
    );
    assert_eq!(shift_c10[0], (9, None));
    assert_eq!(shift_c10[1], (36, Some(ItemStack::new(4, 12, 0))));

    // 2. Creative Survival tab middle-click clone on hotbar slot 36 clones full max stack onto cursor
    let (hx36, hy36) = {
        let (gx, gy) = sess.slot_gui_pos(resolution, 36).expect("hotbar slot 36 pos");
        (((gx + 8) * resolution.scale_factor as i32) as f32, ((gy + 8) * resolution.scale_factor as i32) as f32)
    };
    sess.inventory.cursor = None;
    sess.handle_container_hotkey(resolution, hx36, hy36, None, false, false, true);
    assert_eq!(sess.inventory.cursor, Some(ItemStack::new(4, 64, 0)));
    sess.inventory.cursor = None;

    // 3. Creative Survival tab `1..9` hotbar swap works on survival slots and hotbar slots
    sess.inventory.slots[10] = Some(ItemStack::new(1, 7, 0));
    let (sx10, sy10) = {
        let (gx, gy) = sess.slot_gui_pos(resolution, 10).expect("survival slot 10 pos");
        (((gx + 8) * resolution.scale_factor as i32) as f32, ((gy + 8) * resolution.scale_factor as i32) as f32)
    };
    sess.handle_container_hotkey(resolution, sx10, sy10, Some(1), false, false, false);
    assert_eq!(sess.inventory.slots[37], Some(ItemStack::new(1, 7, 0)));
    assert_eq!(sess.inventory.slots[10], None);
    let swap_c10 = drain_c10(&c2s_rx);
    assert_eq!(swap_c10.len(), 2);

    // 4. Creative `Q` / `Ctrl+Q` on hovered catalog item drops 1 / max stack via C10(-1, stack)
    sess.creative_state.select_tab(CreativeTab::BuildingBlocks);
    let (gui_left, gui_top) = valkyria_ui::containers_ui::creative_origin(resolution);
    let cat0_x = ((gui_left + 9 + 8) * resolution.scale_factor as i32) as f32;
    let cat0_y = ((gui_top + 18 + 8) * resolution.scale_factor as i32) as f32;
    sess.handle_container_hotkey(resolution, cat0_x, cat0_y, None, true, false, false);
    let drop_one = drain_c10(&c2s_rx);
    assert_eq!(drop_one.len(), 1);
    assert_eq!(drop_one[0].0, -1);
    assert_eq!(drop_one[0].1.as_ref().map(|s| s.count), Some(1));

    sess.handle_container_hotkey(resolution, cat0_x, cat0_y, None, false, true, false);
    let drop_stack = drain_c10(&c2s_rx);
    assert_eq!(drop_stack.len(), 1);
    assert_eq!(drop_stack[0].0, -1);
    assert_eq!(drop_stack[0].1.as_ref().map(|s| s.count), Some(64));

    // 5. Creative Survival tab Shift+Click Trash clears ALL 45 slots (`0..45`, incl. 2x2 craft & armor)
    sess.creative_state.select_tab(CreativeTab::SurvivalInventory);
    sess.inventory.slots[1] = Some(ItemStack::new(17, 1, 0)); // 2x2 craft grid
    sess.inventory.slots[5] = Some(ItemStack::new(310, 1, 0)); // helmet
    sess.inventory.slots[36] = Some(ItemStack::new(4, 12, 0)); // hotbar
    let trash_x = ((gui_left + 173 + 8) * resolution.scale_factor as i32) as f32;
    let trash_y = ((gui_top + 112 + 8) * resolution.scale_factor as i32) as f32;
    sess.handle_creative_click(resolution, trash_x, trash_y, false, true);
    let trash_c10 = drain_c10(&c2s_rx);
    assert_eq!(
        trash_c10.len(),
        45,
        "Shift+Click Creative trash must send C10(slot, None) for all 45 slots 0..45"
    );
    assert_eq!(trash_c10[0], (0, None));
    assert_eq!(trash_c10[44], (44, None));
    assert!(sess.inventory.slots.iter().all(Option::is_none));
    sess.set_screen(SessionScreen::None);

    // 6. Creative pick-block swaps existing matching stack from main inventory (`9..36`)
    //    into the target hotbar slot before synthesizing a fresh count=1 stack!
    let mut world = ClientWorld::new();
    world.set_block(4, 64, 4, 1u16 << 4); // Stone (block 1:0)
    // Fill all 9 hotbar slots with dirt so target hotbar slot is selected_hotbar (0 -> slot 36)
    for i in 0..9 {
        sess.inventory.slots[36 + i] = Some(ItemStack::new(3, 1, 0));
    }
    sess.inventory.selected_hotbar = 0;
    sess.inventory.slots[15] = Some(ItemStack::new(1, 32, 0)); // Existing Stone x32 in bag slot 15!
    let hit = BlockHit {
        pos: BlockPos::new(4, 64, 4),
        face: Face::Up,
        hit_pos: [4.5, 65.0, 4.5],
        distance: 2.0,
    };
    sess.handle_middle_click_pick_block(&world, Some(&hit));
    assert_eq!(
        sess.inventory.slots[36],
        Some(ItemStack::new(1, 32, 0)),
        "Creative pick-block must swap existing 32-stack from bag slot 15 into hotbar"
    );
    assert_eq!(
        sess.inventory.slots[15],
        Some(ItemStack::new(3, 1, 0)),
        "Previous hotbar item must be swapped back into bag slot 15"
    );
    let pick_c10 = drain_c10(&c2s_rx);
    assert_eq!(
        pick_c10,
        vec![
            (15, Some(ItemStack::new(3, 1, 0))),
            (36, Some(ItemStack::new(1, 32, 0))),
        ]
    );

    // 7. 2x2 Crafting preview (`refresh_2x2_crafting_preview`) clears `slots[0]` when
    //    the 2x2 grid is non-empty and matches NO recipe!
    sess.inventory.slots[0..=4].fill(None);
    sess.inventory.slots[1] = Some(ItemStack::new(17, 1, 0)); // Oak Log -> 4 Oak Planks
    sess.refresh_2x2_crafting_preview();
    assert_eq!(sess.inventory.slots[0], Some(ItemStack::new(5, 4, 0)));
    sess.inventory.slots[2] = Some(ItemStack::new(3, 1, 0)); // Log + Dirt = invalid recipe!
    sess.refresh_2x2_crafting_preview();
    assert_eq!(
        sess.inventory.slots[0], None,
        "refresh_2x2_crafting_preview must clear slots[0] on non-empty invalid pattern"
    );
}

#[test]
fn grimac_post_click_window_deferred_before_tick_flying_packet() {
    let (mut sess, _s2c_tx, c2s_rx, _conn) = make_test_session();
    let mut world = ClientWorld::new();
    let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            col.set_block(x, 63, z, 1 << 4);
        }
    }
    world.chunks.insert(ChunkPos::new(0, 0), col);
    sess.spawned = true;
    sess.physics.set_position(0.5, 64.0, 0.5);
    sess.physics.on_ground = true;
    sess.set_screen(SessionScreen::Inventory);
    sess.inventory.slots[36] = Some(ItemStack::new(4, 16, 0));
    while c2s_rx.try_recv().is_ok() {}

    // Simulate frame-level GUI input in main.rs (`defer_gui_packets = true`)
    sess.defer_gui_packets = true;
    sess.handle_non_creative_slot_click(36, false, false);
    sess.close_active_screen();
    sess.defer_gui_packets = false;

    // Zero C0E/C0D packets may leak between ticks!
    assert!(
        c2s_rx.try_recv().is_err(),
        "C0E/C0D must NOT be sent on intermediate render frames before tick_20tps"
    );
    assert_eq!(sess.pending_gui_packets.len(), 2);

    // On next 20Hz tick, C0E and C0D flush strictly BEFORE C03/C04/C05/C06!
    sess.tick_20tps(&mut world, PlayerInput::default(), 0.0, 0.0, None, false, false);
    let mut pkts = Vec::new();
    while let Ok(p) = c2s_rx.try_recv() {
        pkts.push(p);
    }
    let click_idx = pkts
        .iter()
        .position(|p| matches!(p, ClientPacket::ClickWindow { .. }))
        .expect("C0E ClickWindow flushed on tick");
    let close_idx = pkts
        .iter()
        .position(|p| matches!(p, ClientPacket::CloseWindow(0)))
        .expect("C0D CloseWindow flushed on tick");
    let flying_idx = pkts
        .iter()
        .position(|p| {
            matches!(
                p,
                ClientPacket::PlayerOnGround(_)
                    | ClientPacket::PlayerPosition { .. }
                    | ClientPacket::PlayerLook { .. }
                    | ClientPacket::PlayerPosLook { .. }
            )
        })
        .expect("Flying packet sent on tick");
    assert!(click_idx < close_idx && close_idx < flying_idx);
}

#[test]
fn inventory_head_icons_follow_owner_and_reuse_baked_tiles() {
    use valkyria_assets::skins::{ResolvedPlayerSkin,SkinCache};
    let (mut game,_,_,_) = make_test_session();
    game.skin_cache = SkinCache::new_offline("../../target/test-head-icons");
    let tex = &mut Arc::make_mut(&mut game.block_icon_atlas).texture;
    *tex = RgbaTexture { width:1024,height:1024,rgba:vec![0;1024*1024*4] };
    for (i,b64) in ["eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYSJ9fX0=","eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYiJ9fX0="].into_iter().enumerate() {
        let mut entry = NbtCompound::new();
        entry.set_string("Value", b64);
        let mut props = NbtCompound::new();
        props.set_list("textures",vec![NbtTag::Compound(entry)]);
        let mut owner = NbtCompound::new();
        owner.set_compound("Properties",props);
        let mut root = NbtCompound::new();
        root.set_compound("SkullOwner",owner);
        let mut item = ItemStack::new(397,1,3);
        item.nbt = Some(root);
        let id = extract_skull_owner_profile(item.nbt.as_ref()).unwrap().0;
        let color = if i==0 { [240,20,20,255] } else { [20,240,20,255] };
        game.skin_cache.save_to_cache(id,&ResolvedPlayerSkin {
            skin_rgba:color.repeat(64*64), skin_width:64,skin_height:64,is_slim_alex:false,cape_rgba:None
        }).unwrap();
        game.handle_set_slot_packet(0,36+i as i16,Some(item));
    }
    game.update_head_icons();
    let one = game.inventory.slots[36].as_ref().unwrap();
    let two = game.inventory.slots[37].as_ref().unwrap();
    assert_ne!(game.head_uv(one).unwrap(),game.head_uv(two).unwrap());
    assert_eq!(game.inventory_icon(one,false).uv,game.head_uv(one));
    assert_eq!(game.extras.heads.pending.len(),2);
    assert_ne!(game.extras.heads.pending[0].1,game.extras.heads.pending[1].1);
    game.update_head_icons();
    assert_eq!(game.extras.heads.pending.len(),2);
    assert!(game.head_uv(&ItemStack::new(397,1,3)).is_none());
}
