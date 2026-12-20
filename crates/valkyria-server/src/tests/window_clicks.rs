use super::*;

#[test]
fn wave12b_spectator_and_active_window_id_guards() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, rx1) = make_wave8_player(1, 10, "SpecTester", 0, 0.5, 4.0, 0.5);
    p1.gamemode = 3; // Spectator
    p1.xp_level = 30;
    p1.inventory[36] = Some(ItemStack::new(264, 5, 0)); // 5 Diamonds
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. P0-1: Spectator C0E on player inventory resyncs S30 and NEVER mutates slot or cursor!
    while rx1.try_recv().is_ok() {}
    handle_click_window(1, 0, 36, 0, 1, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((264, 5)),
        "Spectator C0E must NOT mutate inventory slot"
    );
    assert!(players[&1].cursor.is_none(), "Spectator C0E must NOT populate cursor");
    let mut saw_s30 = false;
    let mut saw_s32_true = false;
    while let Ok(cmd) = rx1.try_recv() {
        if let WriterCmd::Send(pkt) = cmd {
            if pkt.id == 0x30 {
                saw_s30 = true;
            } else if pkt.id == 0x32 && pkt.payload.get(3) == Some(&1) {
                saw_s32_true = true;
            }
        }
    }
    assert!(saw_s30, "Spectator C0E must resync S30 WindowItems");
    assert!(!saw_s32_true, "Spectator C0E must NOT send S32 accepted=true");

    // 2. P0-1: Spectator C11 EnchantItem is ignored!
    let epos = BlockPos::new(2, 4, 0);
    world.set_block(epos, 116 << 4);
    open_container_for_player(1, epos, 116, &mut world, &mut players);
    let ewid = players[&1].open_window.as_ref().unwrap().window_id;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, ewid, 0, Some(ItemStack::new(276, 1, 0)));
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, ewid, 1, Some(ItemStack::new(351, 3, 4)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, ewid);
    handle_enchant_item(1, ewid, 0, &mut world, &mut players);
    let slot0 = get_window_slot(&players[&1], &world, ewid, 0).unwrap();
    assert!(
        extract_enchantments(&slot0).is_empty(),
        "Spectator C11 EnchantItem must NOT enchant item"
    );
    assert_eq!(players[&1].xp_level, 30, "Spectator C11 must NOT deduct XP");

    // 3. P0-2: Active window_id match — clicking window_id == 0 while container open is REJECTED!
    players.get_mut(&1).unwrap().gamemode = 0;
    let cpos = BlockPos::new(1, 4, 0);
    world.set_block(cpos, 54 << 4);
    open_container_for_player(1, cpos, 54, &mut world, &mut players);
    let cwid = players[&1].open_window.as_ref().unwrap().window_id;
    assert_ne!(cwid, 0);
    while rx1.try_recv().is_ok() {}
    handle_click_window(1, 0, 36, 0, 7, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((264, 5)),
        "window_id==0 click while container open must NOT mutate player inventory"
    );
    assert!(players[&1].cursor.is_none());
    let mut saw_s32_false = false;
    let mut saw_resync_cwid = false;
    while let Ok(cmd) = rx1.try_recv() {
        if let WriterCmd::Send(pkt) = cmd {
            if pkt.id == 0x32 && pkt.payload.first() == Some(&0) && pkt.payload.get(3) == Some(&0) {
                saw_s32_false = true;
            } else if pkt.id == 0x30 && pkt.payload.first() == Some(&cwid) {
                saw_resync_cwid = true;
            }
        }
    }
    assert!(saw_s32_false, "window_id==0 click while container open must send S32(0, _, false)");
    assert!(saw_resync_cwid, "window_id==0 rejection must resync active container S30");
}

#[test]
fn wave12b_mode3_clone_and_mode6_pickup_all_output_slots() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 1,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 10, "ModeTester", 0, 0.5, 4.0, 0.5);
    p1.gamemode = 1;
    // 1. Mode 3 Creative clone on Player 2x2 output slot 0 (1 Oak Log -> 4 Oak Planks preview)
    p1.inventory[1] = Some(ItemStack::new(17, 1, 0));
    refresh_window_logic(&mut p1, &mut world, 0);
    assert_eq!(p1.inventory[0].as_ref().map(|s| (s.item_id, s.count)), Some((5, 4)));
    players.insert(1, p1);
    let mut next_eid = 100;

    handle_click_window(1, 0, 0, 2, 1, 3, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((5, 64)),
        "Mode 3 Creative clone on 2x2 output slot 0 must clone max stack (64 Planks)"
    );
    assert_eq!(
        players[&1].inventory[1].as_ref().map(|s| (s.item_id, s.count)),
        Some((17, 1)),
        "Mode 3 clone must NOT consume crafting inputs"
    );

    // 2. Mode 3 Creative clone on Crafting Table slot 0 + Mode 6 on empty Crafting Table slot 0
    players.get_mut(&1).unwrap().cursor = None;
    let tpos = BlockPos::new(1, 4, 0);
    world.set_block(tpos, 58 << 4);
    open_container_for_player(1, tpos, 58, &mut world, &mut players);
    let twid = players[&1].open_window.as_ref().unwrap().window_id;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 1, Some(ItemStack::new(17, 1, 0)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, twid);
    handle_click_window(1, twid, 0, 2, 2, 3, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((5, 64)),
        "Mode 3 on CraftingTable slot 0 must clone max stack without consuming ingredients"
    );
    assert_eq!(
        get_window_slot(&players[&1], &world, twid, 1).map(|s| s.count),
        Some(1)
    );
    // Clear grid so slot 0 is empty, place Stone x10 in slot 10 and hold Stone x5 on cursor -> Mode 6 on empty slot 0 gathers!
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 1, None);
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, twid);
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 10, Some(ItemStack::new(1, 10, 0)));
    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(1, 5, 0));
    handle_click_window(1, twid, 0, 0, 3, 6, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((1, 15)),
        "Mode 6 double-click on empty CraftingTable slot 0 must gather matching stacks"
    );
    assert!(get_window_slot(&players[&1], &world, twid, 10).is_none());

    // 3. Mode 3 on Anvil slot 2 + Mode 6 gathering FROM Anvil slot 2 (allowed per Container.java:332, 353!)
    players.get_mut(&1).unwrap().cursor = None;
    let apos = BlockPos::new(2, 4, 0);
    world.set_block(apos, 145 << 4);
    open_container_for_player(1, apos, 145, &mut world, &mut players);
    let awid = players[&1].open_window.as_ref().unwrap().window_id;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, awid, 0, Some(ItemStack::new(1, 3, 0)));
    if let Some(ref mut win) = players.get_mut(&1).unwrap().open_window
        && let OpenContainerKind::Anvil { ref mut rename_text, .. } = win.kind
    {
        *rename_text = "MagicRock".to_string();
    }
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, awid);
    let anvil_out = get_window_slot(&players[&1], &world, awid, 2).expect("Anvil output ready");
    handle_click_window(1, awid, 2, 2, 4, 3, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((1, 64)),
        "Mode 3 on Anvil slot 2 must clone max stack without consuming anvil inputs"
    );
    assert!(get_window_slot(&players[&1], &world, awid, 0).is_some());

    // Mode 6 double-click on empty slot 3 while holding 1 matching MagicRock gathers the 3 from Anvil slot 2!
    let mut cursor_rock = anvil_out.clone();
    cursor_rock.count = 1;
    players.get_mut(&1).unwrap().cursor = Some(cursor_rock);
    handle_click_window(1, awid, 3, 0, 5, 6, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| s.count),
        Some(4),
        "Mode 6 must allow gathering from takeable Anvil output slot 2"
    );
    assert!(
        get_window_slot(&players[&1], &world, awid, 0).is_none(),
        "Gathering from Anvil slot 2 via Mode 6 must consume Anvil inputs"
    );

    // Mode 6 clicking an untakeable (unaffordable Survival) Anvil slot 2 still gathers from other slots without taking slot 2!
    players.get_mut(&1).unwrap().gamemode = 0;
    players.get_mut(&1).unwrap().xp_level = 0; // cannot afford cost=1
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, awid, 0, Some(ItemStack::new(1, 3, 0)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, awid);
    assert!(get_window_slot(&players[&1], &world, awid, 2).is_some());
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, awid, 4, Some(ItemStack::new(4, 7, 0)));
    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(4, 2, 0));
    handle_click_window(1, awid, 2, 0, 6, 6, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((4, 9)),
        "Mode 6 on untakeable Anvil slot 2 must still gather matching stacks from window"
    );
    assert!(get_window_slot(&players[&1], &world, awid, 0).is_some(), "Untakeable Anvil slot 2 must stay untouched");

    // 4. Mode 3 & Mode 6 on Villager slot 2
    players.get_mut(&1).unwrap().gamemode = 1;
    players.get_mut(&1).unwrap().cursor = None;
    let offers = vec![MerchantTrade {
        buy_a: ItemStack::new(296, 10, 0), // 10 Wheat
        buy_b: None,
        sell: ItemStack::new(388, 2, 0), // 2 Emeralds
        uses: 0,
        max_uses: 7,
    }];
    players.get_mut(&1).unwrap().open_window = Some(OpenContainer {
        window_id: 9,
        dimension: 0,
        kind: OpenContainerKind::Villager {
            entity_id: 500,
            slots: vec![Some(ItemStack::new(296, 10, 0)), None, None],
            selected_trade: 0,
            offers,
        },
        upper_len: 3,
    });
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, 9);
    assert_eq!(get_window_slot(&players[&1], &world, 9, 2).map(|s| (s.item_id, s.count)), Some((388, 2)));
    handle_click_window(1, 9, 2, 2, 7, 3, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((388, 64)),
        "Mode 3 on Villager slot 2 must clone 64 Emeralds without consuming wheat"
    );
    assert_eq!(get_window_slot(&players[&1], &world, 9, 0).map(|s| s.count), Some(10));

    // Mode 6 gathers 2 Emeralds from Villager slot 2 and consumes 10 Wheat!
    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(388, 1, 0));
    handle_click_window(1, 9, 3, 1, 8, 6, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((388, 3)),
        "Mode 6 must gather from Villager slot 2"
    );
    assert!(get_window_slot(&players[&1], &world, 9, 0).is_none(), "Villager wheat input must be consumed");
}

#[test]
fn wave12b_mode5_quickcraft_drag_and_cleanup() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 10, "Dragger", 0, 0.5, 4.0, 0.5);
    p1.inventory[9] = Some(ItemStack::new(1, 64, 0)); // Full stack (64 == lim)
    p1.inventory[12] = Some(ItemStack::new(4, 5, 0)); // Cobblestone in slot 12
    p1.cursor = Some(ItemStack::new(1, 10, 0)); // 10 Stone on cursor
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. Non-Mode-5 click while dragging MUST reset drag and RETURN without executing click!
    handle_click_window(1, 0, -999, 0, 1, 5, &mut world, &mut players, &mut next_eid); // start LMB drag
    assert_eq!(players[&1].drag_mode, Some(0));
    handle_click_window(1, 0, 12, 0, 2, 0, &mut world, &mut players, &mut next_eid); // Mode 0 while dragging
    assert!(players[&1].drag_mode.is_none(), "Non-Mode-5 click must reset drag_mode");
    assert_eq!(
        players[&1].inventory[12].as_ref().map(|s| (s.item_id, s.count)),
        Some((4, 5)),
        "Non-Mode-5 click while dragging must NOT swap/mutate slot 12"
    );
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| (s.item_id, s.count)),
        Some((1, 10)),
        "Cursor must remain unchanged after drag-resetting non-Mode-5 click"
    );

    // 2. Event state machine: event==0 while already dragging resets drag; event==0 with empty cursor resets drag!
    handle_click_window(1, 0, -999, 0, 3, 5, &mut world, &mut players, &mut next_eid); // start drag
    assert_eq!(players[&1].drag_mode, Some(0));
    handle_click_window(1, 0, -999, 0, 4, 5, &mut world, &mut players, &mut next_eid); // duplicate start resets!
    assert!(players[&1].drag_mode.is_none(), "Duplicate event==0 during drag must reset drag");
    let saved_cur = players.get_mut(&1).unwrap().cursor.take();
    handle_click_window(1, 0, -999, 0, 5, 5, &mut world, &mut players, &mut next_eid); // start with None cursor
    assert!(players[&1].drag_mode.is_none(), "event==0 with empty cursor must NOT start drag");
    players.get_mut(&1).unwrap().cursor = saved_cur;

    // 3. `ex.count <= lim` allows full 64-stack slot 9 to join drag_slots:
    //    10 Stone split across [slot 9 (64), slot 10 (0), slot 11 (0)] => floor(10/3) = 3 each -> slots 10 & 11 get 3, cursor keeps 4!
    handle_click_window(1, 0, -999, 0, 6, 5, &mut world, &mut players, &mut next_eid); // start LMB drag
    handle_click_window(1, 0, 9, 1, 7, 5, &mut world, &mut players, &mut next_eid); // full 64 stack joins!
    handle_click_window(1, 0, 10, 1, 8, 5, &mut world, &mut players, &mut next_eid);
    handle_click_window(1, 0, 11, 1, 9, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].drag_slots, vec![9, 10, 11], "Full stack (count == lim) must join drag_slots");
    handle_click_window(1, 0, -999, 2, 10, 5, &mut world, &mut players, &mut next_eid); // end drag
    assert_eq!(players[&1].inventory[9].as_ref().map(|s| s.count), Some(64));
    assert_eq!(players[&1].inventory[10].as_ref().map(|s| s.count), Some(3));
    assert_eq!(players[&1].inventory[11].as_ref().map(|s| s.count), Some(3));
    assert_eq!(players[&1].cursor.as_ref().map(|s| s.count), Some(4));

    // 4. Creative drag mode 2: subtracts `new_cnt - existing_cnt` (preserves cursor!) and checks `cur.count > drag_slots.len()`!
    players.get_mut(&1).unwrap().gamemode = 1;
    players.get_mut(&1).unwrap().inventory[13] = Some(ItemStack::new(1, 60, 0));
    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(1, 64, 0));
    // drag_btn=2 -> start=8, add=9, end=10
    handle_click_window(1, 0, -999, 8, 11, 5, &mut world, &mut players, &mut next_eid);
    handle_click_window(1, 0, 13, 9, 12, 5, &mut world, &mut players, &mut next_eid);
    handle_click_window(1, 0, -999, 10, 13, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(players[&1].inventory[13].as_ref().map(|s| s.count), Some(64));
    assert_eq!(
        players[&1].cursor.as_ref().map(|s| s.count),
        Some(60),
        "Creative drag mode 2 must subtract (64 - 60) = 4, leaving 60 on cursor"
    );
    // Creative drag mode 2 with cursor count == 1 cannot add a 2nd slot (`cur.count > drag_slots.len()`)!
    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(1, 1, 0));
    handle_click_window(1, 0, -999, 8, 14, 5, &mut world, &mut players, &mut next_eid);
    handle_click_window(1, 0, 14, 9, 15, 5, &mut world, &mut players, &mut next_eid);
    handle_click_window(1, 0, 15, 9, 16, 5, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].drag_slots,
        vec![14],
        "Creative drag mode 2 must enforce cur.count > drag_slots.len() consistently"
    );

    // 5. Drag state cleared on CloseWindow AND on opening a new container!
    handle_close_window(1, 0, &mut world, &mut players, &mut next_eid);
    assert!(players[&1].drag_mode.is_none() && players[&1].drag_slots.is_empty());

    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(1, 10, 0));
    handle_click_window(1, 0, -999, 0, 17, 5, &mut world, &mut players, &mut next_eid);
    handle_click_window(1, 0, 16, 1, 18, 5, &mut world, &mut players, &mut next_eid);
    assert!(players[&1].drag_mode.is_some());
    let cpos = BlockPos::new(1, 4, 0);
    world.set_block(cpos, 54 << 4);
    open_container_for_player(1, cpos, 54, &mut world, &mut players);
    assert!(
        players[&1].drag_mode.is_none() && players[&1].drag_slots.is_empty(),
        "Opening a new container must clear lingering drag state"
    );
}

#[test]
fn wave12b_container_switch_overflow_and_crafting_remainders_anti_dupe() {
    let mut world = ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            gamemode: 0,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    );
    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let (mut p1, _rx1) = make_wave8_player(1, 10, "OverflowTester", 0, 0.5, 4.0, 0.5);
    // Fill ALL 36 player inventory slots (9..45) with Dirt x64!
    for i in 9..45 {
        p1.inventory[i] = Some(ItemStack::new(3, 64, 0));
    }
    players.insert(1, p1);
    let mut next_eid = 100;

    // 1. P0-6: Container switch (Crafting Table -> Chest) with full inventory + held cursor drops overflow + cursor!
    let tpos = BlockPos::new(1, 4, 0);
    let cpos = BlockPos::new(2, 4, 0);
    world.set_block(tpos, 58 << 4);
    world.set_block(cpos, 54 << 4);
    open_container_for_player_with_eid(1, tpos, 58, &mut world, &mut players, Some(&mut next_eid));
    let twid = players[&1].open_window.as_ref().unwrap().window_id;
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 1, Some(ItemStack::new(264, 7, 0))); // 7 Diamonds in grid
    players.get_mut(&1).unwrap().cursor = Some(ItemStack::new(266, 3, 0)); // 3 Gold Ingots on cursor
    world.dropped_items.clear();
    open_container_for_player_with_eid(1, cpos, 54, &mut world, &mut players, Some(&mut next_eid));
    assert!(players[&1].cursor.is_none(), "Container switch must clear cursor cleanly");
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 264 && d.stack.count == 7),
        "Full-inventory Crafting Table item must drop as EntityItem on container switch"
    );
    assert!(
        world.dropped_items.iter().any(|d| d.stack.item_id == 266 && d.stack.count == 3),
        "Held cursor item must drop as EntityItem on container switch"
    );

    // 2. P0-6: Crafting container remainders (Cake with stacked Milk Buckets):
    //    (a) Hotbar 36..45 tried BEFORE main 9..36 when inventory has space.
    open_container_for_player_with_eid(1, tpos, 58, &mut world, &mut players, Some(&mut next_eid));
    let twid = players[&1].open_window.as_ref().unwrap().window_id;
    players.get_mut(&1).unwrap().inventory[9] = None; // empty main slot
    players.get_mut(&1).unwrap().inventory[36] = None; // empty hotbar slot
    // Cake recipe: top row 3x Milk Bucket (335 x 2), middle Sugar/Egg/Sugar (353, 344, 353), bottom 3x Wheat (296)
    for s in 1..=3 {
        set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, s, Some(ItemStack::new(335, 2, 0)));
    }
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 4, Some(ItemStack::new(353, 2, 0)));
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 5, Some(ItemStack::new(344, 2, 0)));
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 6, Some(ItemStack::new(353, 2, 0)));
    for s in 7..=9 {
        set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, s, Some(ItemStack::new(296, 2, 0)));
    }
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, twid);
    assert_eq!(get_window_slot(&players[&1], &world, twid, 0).map(|s| s.item_id), Some(354));
    handle_click_window(1, twid, 0, 0, 1, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((325, 3)),
        "Crafting empty bucket remainders must fill hotbar 36..45 BEFORE main 9..36"
    );
    assert!(players[&1].inventory[9].is_none());
    assert_eq!(players[&1].achievements.get("achievement.bakeCake"), Some(&1));

    //    (b) When inventory is completely full, overflow empty bucket drops as EntityItem!
    players.get_mut(&1).unwrap().cursor = None;
    for i in 9..45 {
        players.get_mut(&1).unwrap().inventory[i] = Some(ItemStack::new(3, 64, 0));
    }
    for s in 1..=3 {
        set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, s, Some(ItemStack::new(335, 2, 0)));
    }
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, twid);
    world.dropped_items.clear();
    handle_click_window(1, twid, 0, 0, 2, 0, &mut world, &mut players, &mut next_eid);
    let dropped_buckets: u32 = world
        .dropped_items
        .iter()
        .filter(|d| d.stack.item_id == 325)
        .map(|d| u32::from(d.stack.count))
        .sum();
    assert_eq!(dropped_buckets, 3, "Full-inventory crafting empty bucket remainders must drop as EntityItems");

    // 3. Stacked Written Book (387 x 2) & Stacked Patterned Banner (425 x 2) anti-dupe:
    //    Grid decrements 2 -> 1 and single retained copy goes to player inventory (hotbar first)!
    players.get_mut(&1).unwrap().cursor = None;
    players.get_mut(&1).unwrap().inventory[36] = None;
    for s in 1..=9 {
        set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, s, None);
    }
    let mut written = ItemStack::new(387, 2, 0);
    let mut wnbt = NbtCompound::new();
    wnbt.set_string("author", "Steve");
    wnbt.set_string("title", "Guide");
    wnbt.set_list("pages", vec![NbtTag::String("\"Hello\"".to_string())]);
    written.nbt = Some(wnbt);
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 1, Some(written));
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 2, Some(ItemStack::new(386, 1, 0)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, twid);
    assert_eq!(get_window_slot(&players[&1], &world, twid, 0).map(|s| s.item_id), Some(387));
    handle_click_window(1, twid, 0, 0, 3, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        get_window_slot(&players[&1], &world, twid, 1).map(|s| (s.item_id, s.count)),
        Some((387, 1)),
        "Stacked Written Book in grid must decrement 2 -> 1"
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((387, 1)),
        "Retained single Written Book copy must move to player inventory"
    );

    // Stacked Patterned Banner (425 x 2) + blank Banner
    players.get_mut(&1).unwrap().cursor = None;
    players.get_mut(&1).unwrap().inventory[36] = None;
    let mut pat_banner = ItemStack::new(425, 2, 15);
    let mut pat = NbtCompound::new();
    pat.set_string("Pattern", "cre");
    pat.set_int("Color", 0);
    let mut bet = NbtCompound::new();
    bet.set_list("Patterns", vec![NbtTag::Compound(pat)]);
    let mut bnbt = NbtCompound::new();
    bnbt.set_compound("BlockEntityTag", bet);
    pat_banner.nbt = Some(bnbt);
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 1, Some(pat_banner));
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 2, Some(ItemStack::new(425, 1, 15)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, twid);
    handle_click_window(1, twid, 0, 0, 4, 0, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        get_window_slot(&players[&1], &world, twid, 1).map(|s| (s.item_id, s.count)),
        Some((425, 1)),
        "Stacked Patterned Banner in grid must decrement 2 -> 1"
    );
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((425, 1)),
        "Retained single Patterned Banner copy must move to player inventory"
    );

    // 4. Partial-fit output shift-click: 1 Oak Log -> 4 Oak Planks when inventory only has room for 2 Planks!
    players.get_mut(&1).unwrap().cursor = None;
    for i in 9..45 {
        players.get_mut(&1).unwrap().inventory[i] = Some(ItemStack::new(3, 64, 0));
    }
    players.get_mut(&1).unwrap().inventory[36] = Some(ItemStack::new(5, 62, 0)); // room for only 2 Planks!
    for s in 1..=9 {
        set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, s, None);
    }
    set_window_slot(players.get_mut(&1).unwrap(), &mut world, twid, 1, Some(ItemStack::new(17, 2, 0)));
    refresh_window_logic(players.get_mut(&1).unwrap(), &mut world, twid);
    handle_click_window(1, twid, 0, 0, 5, 1, &mut world, &mut players, &mut next_eid);
    assert_eq!(
        players[&1].inventory[36].as_ref().map(|s| (s.item_id, s.count)),
        Some((5, 64)),
        "Partial-fit output shift-click must top up partial stack to 64"
    );
    assert_eq!(
        get_window_slot(&players[&1], &world, twid, 1).map(|s| s.count),
        Some(1),
        "Partial-fit output shift-click must consume 1 Oak Log and stop when full"
    );
}

#[test]
fn wave12b_anvil_five_vanilla_parity_fixes() {
    let make_enchanted = |item_id: i16, key: &str, ench_id: i16, lvl: i16| -> ItemStack {
        let mut st = ItemStack::new(item_id, 1, 0);
        let mut ec = NbtCompound::new();
        ec.set_short("id", ench_id);
        ec.set_short("lvl", lvl);
        let mut nbt = NbtCompound::new();
        nbt.set_list(key, vec![NbtTag::Compound(ec)]);
        st.nbt = Some(nbt);
        st
    };

    // 1. Incompatible enchantment conflict: Fortune III (35) Pickaxe + Silk Touch I (33) Book
    //    MUST output the Fortune III Pickaxe at cost = 1 + prior (NOT None)!
    let fort_pick = make_enchanted(278, "ench", 35, 3);
    let silk_book = make_enchanted(403, "StoredEnchantments", 33, 1);
    let (conflict_out, conflict_cost) = compute_anvil_result(Some(&fort_pick), Some(&silk_book), "");
    let out_pick = conflict_out.expect("Incompatible enchant conflict must still produce output");
    assert_eq!(conflict_cost, 1, "Incompatible enchant conflict cost must be 1");
    let out_enchs = extract_enchantments(&out_pick);
    assert_eq!(out_enchs.len(), 1);
    assert_eq!(
        (out_enchs[0].id, out_enchs[0].level),
        (valkyria_nbt::combat_and_enchants::EnchantmentId::Fortune, 3)
    );

    // 2. Unbreakable item disallowed in same-item combine!
    let mut unbreakable_sword = ItemStack::new(276, 1, 10);
    let mut unbt = NbtCompound::new();
    unbt.set_byte("Unbreakable", 1);
    unbreakable_sword.nbt = Some(unbt);
    let plain_sword = ItemStack::new(276, 1, 0);
    let (unb_same_out, unb_same_cost) =
        compute_anvil_result(Some(&unbreakable_sword), Some(&plain_sword), "");
    assert!(unb_same_out.is_none() && unb_same_cost == 0, "Unbreakable item must NOT same-item combine");
    let sharp_book = make_enchanted(403, "StoredEnchantments", 16, 1);
    let (unb_book_out, unb_book_cost) =
        compute_anvil_result(Some(&unbreakable_sword), Some(&sharp_book), "");
    assert!(unb_book_out.is_some() && unb_book_cost == 1, "Unbreakable item CAN still accept Enchanted Book");

    // 3. Unconditional max_level clamp on ALL merge branches (e.g. Sharpness X book -> Sharpness V)
    let sharp10_book = make_enchanted(403, "StoredEnchantments", 16, 10);
    let (clamped_out, _) = compute_anvil_result(Some(&plain_sword), Some(&sharp10_book), "");
    let clamped_enchs = extract_enchantments(&clamped_out.expect("output"));
    assert_eq!(clamped_enchs[0].level, 5, "Anvil must clamp merged enchantment level to max_level (5)");

    // 4. Directed canApplyTogether (`SilkTouch` vs `Looting` / `LuckOfTheSea`):
    //    - Looting III Book (left) + Silk Touch I Book (right) -> SilkTouch.canApplyTogether(Looting) == TRUE!
    //    - Silk Touch I Book (left) + Looting III Book (right) -> Looting.canApplyTogether(SilkTouch) == FALSE (conflict cost=1)!
    let looting_book = make_enchanted(403, "StoredEnchantments", 21, 3);
    let (l_plus_s_opt, _) = compute_anvil_result(Some(&looting_book), Some(&silk_book), "");
    let l_plus_s_enchs = valkyria_nbt::combat_and_enchants::extract_stored_enchantments(
        &l_plus_s_opt.expect("Looting + SilkTouch book combine succeeds"),
    );
    assert_eq!(l_plus_s_enchs.len(), 2, "SilkTouch applied onto Looting book must be compatible");

    let (s_plus_l_opt, s_plus_l_cost) = compute_anvil_result(Some(&silk_book), Some(&looting_book), "");
    let s_plus_l_enchs = valkyria_nbt::combat_and_enchants::extract_stored_enchantments(
        &s_plus_l_opt.expect("SilkTouch + Looting conflict outputs SilkTouch book"),
    );
    assert_eq!(s_plus_l_cost, 1, "Looting applied onto SilkTouch book must conflict with cost=1");
    assert_eq!(s_plus_l_enchs.len(), 1, "Conflicting Looting must NOT be applied onto SilkTouch");
    assert_eq!(
        s_plus_l_enchs[0].id,
        valkyria_nbt::combat_and_enchants::EnchantmentId::SilkTouch
    );

    // 5. Rename-only 39-level cap uses `rename_cost == op_cost && rename_cost > 0 && cost >= 40`:
    //    Undamaged Diamond Sword (RepairCost=40) + undamaged unenchanted Diamond Sword + rename => op_cost=1 == rename_cost => capped at 39!
    let mut pricey_undamaged = ItemStack::new(276, 1, 0);
    let mut pnbt = NbtCompound::new();
    pnbt.set_int("RepairCost", 40);
    pricey_undamaged.nbt = Some(pnbt);
    let (cap_out, cap_cost) =
        compute_anvil_result(Some(&pricey_undamaged), Some(&plain_sword), "Excalibur");
    assert!(cap_out.is_some());
    assert_eq!(
        cap_cost, 39,
        "Rename-only operation with undamaged same-item in right slot must still cap at 39"
    );

    // 6. Case-sensitive default name comparison: `"Diamond Sword"` -> no-op; `"DIAMOND SWORD"` -> renamed (cost 1)!
    let (same_case_out, same_case_cost) =
        compute_anvil_result(Some(&plain_sword), None, "Diamond Sword");
    assert!(same_case_out.is_none() && same_case_cost == 0);
    let (upper_case_out, upper_case_cost) =
        compute_anvil_result(Some(&plain_sword), None, "DIAMOND SWORD");
    assert_eq!(upper_case_cost, 1, "Case-only rename 'DIAMOND SWORD' must charge +1 level");
    let renamed_name = upper_case_out
        .expect("Case-only rename must produce output")
        .nbt
        .as_ref()
        .and_then(|n| n.get_compound("display"))
        .and_then(|d| d.get_string("Name"))
        .map(str::to_string);
    assert_eq!(renamed_name.as_deref(), Some("DIAMOND SWORD"));
}
