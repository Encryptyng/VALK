use super::block_use::{apply_block_interaction, classify_block_interaction};
use super::placement::{compute_placement_state, compute_placement_state_with_eye};
use super::*;

const fn st(id: u16, meta: u8) -> u16 {
    (id << 4) | (meta as u16)
}

// ------------------------------------------------------------------------
// 1. Block Interaction Classification & Toggles
// ------------------------------------------------------------------------

#[test]
fn container_classifications_and_chest_obstruction() {
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(4, 64, 4);

    let cases = [
        (54, ContainerKind::Chest),
        (146, ContainerKind::TrappedChest),
        (130, ContainerKind::EnderChest),
        (58, ContainerKind::Workbench),
        (61, ContainerKind::Furnace),
        (62, ContainerKind::Furnace),
        (145, ContainerKind::Anvil),
        (116, ContainerKind::EnchantingTable),
        (117, ContainerKind::BrewingStand),
        (23, ContainerKind::Dispenser),
        (158, ContainerKind::Dropper),
        (154, ContainerKind::Hopper),
        (138, ContainerKind::Beacon),
    ];

    for (id, expected) in cases {
        let s = st(id, 2);
        world.set_block(pos.x, pos.y, pos.z, s);
        assert_eq!(
            classify_block_interaction(&world, pos, s, false, -1),
            BlockInteraction::OpenContainer(expected),
            "block id {id}"
        );
        // Sneaking with a held block bypasses container opening -> PlaceBlock.
        assert_eq!(
            classify_block_interaction(&world, pos, s, true, 1),
            BlockInteraction::PlaceBlock,
            "sneaking+item on block id {id}"
        );
        // Sneaking with empty hand still opens container in vanilla 1.8.9.
        assert_eq!(
            classify_block_interaction(&world, pos, s, true, -1),
            BlockInteraction::OpenContainer(expected),
            "sneaking+empty hand on block id {id}"
        );
    }

    // Solid cube above chest blocks opening; glass above does NOT block.
    world.set_block(pos.x, pos.y, pos.z, st(54, 2));
    world.set_block(pos.x, pos.y + 1, pos.z, blocks::GLASS);
    assert_eq!(
        classify_block_interaction(&world, pos, st(54, 2), false, -1),
        BlockInteraction::OpenContainer(ContainerKind::Chest)
    );
    world.set_block(pos.x, pos.y + 1, pos.z, blocks::STONE);
    assert_eq!(
        classify_block_interaction(&world, pos, st(54, 2), false, -1),
        BlockInteraction::Blocked
    );

    // Double chest: solid cube above partner half also blocks opening.
    world.set_block(pos.x, pos.y + 1, pos.z, blocks::AIR);
    world.set_block(pos.x + 1, pos.y, pos.z, st(54, 2));
    world.set_block(pos.x + 1, pos.y + 1, pos.z, blocks::STONE);
    assert_eq!(
        classify_block_interaction(&world, pos, st(54, 2), false, -1),
        BlockInteraction::Blocked
    );

    // Ender chest blocked by stone above.
    let epos = BlockPos::new(10, 64, 10);
    world.set_block(epos.x, epos.y, epos.z, st(130, 2));
    world.set_block(epos.x, epos.y + 1, epos.z, blocks::COBBLESTONE);
    assert_eq!(
        classify_block_interaction(&world, epos, st(130, 2), false, -1),
        BlockInteraction::Blocked
    );
}

#[test]
fn wooden_doors_toggle_lower_half_and_dirty_both_sections_while_iron_door_blocked() {
    for door_id in [64u16, 193, 194, 195, 196, 197] {
        let mut world = ClientWorld::new();
        // Place across a 16-block section boundary (y=63 in sec 3, y=64 in sec 4)!
        let lower = BlockPos::new(2, 63, 2);
        let upper = BlockPos::new(2, 64, 2);
        world.apply_block_change(lower.x, lower.y, lower.z, st(door_id, 1)); // South, closed
        world.apply_block_change(upper.x, upper.y, upper.z, st(door_id, 8)); // Upper, left hinge
        let _ = world.take_dirty_chunks();

        // Click UPPER half -> must still flip bit 0x04 on LOWER half and dirty BOTH sections!
        let action = apply_block_interaction(&mut world, upper, false, -1, 0.0);
        assert_eq!(action, BlockInteraction::ToggleDoor);
        assert_eq!(world.get_block(lower.x, lower.y, lower.z), st(door_id, 1 | 4));
        assert_eq!(world.get_block(upper.x, upper.y, upper.z), st(door_id, 8));

        let cp = lower.chunk_pos();
        let col = world.chunks.get(&cp).unwrap();
        assert!(col.sections[3].as_ref().unwrap().dirty, "lower section dirty");
        assert!(col.sections[4].as_ref().unwrap().dirty, "upper section dirty");
        assert!(world.dirty_chunks.contains(&cp));

        // Click LOWER half -> closes door (clears bit 0x04).
        let _ = world.take_dirty_chunks();
        let action2 = apply_block_interaction(&mut world, lower, false, -1, 0.0);
        assert_eq!(action2, BlockInteraction::ToggleDoor);
        assert_eq!(world.get_block(lower.x, lower.y, lower.z), st(door_id, 1));
    }

    // Iron door (71) returns `true` in vanilla 1.8.9 `BlockDoor.onBlockActivated` (`BlockDoor.java:120, 127`)
    // without toggling, blocking block placement (`BlockInteraction::Blocked`).
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(0, 64, 0);
    world.apply_block_change(0, 64, 0, st(71, 0));
    world.apply_block_change(0, 65, 0, st(71, 8));
    assert_eq!(
        apply_block_interaction(&mut world, pos, false, -1, 0.0),
        BlockInteraction::Blocked
    );
    assert_eq!(world.get_block(0, 64, 0), st(71, 0));
}

#[test]
fn trapdoor_fence_gate_lever_button_repeater_comparator_cake_bed_noteblock() {
    let mut world = ClientWorld::new();

    // Wooden trapdoor flips bit 0x04; iron trapdoor is blocked.
    let tp = BlockPos::new(1, 64, 1);
    world.apply_block_change(tp.x, tp.y, tp.z, st(96, 0x08 | 2)); // top, West, closed
    assert_eq!(
        apply_block_interaction(&mut world, tp, false, -1, 0.0),
        BlockInteraction::ToggleTrapdoor
    );
    assert_eq!(world.get_block(tp.x, tp.y, tp.z), st(96, 0x08 | 0x04 | 2));
    assert_eq!(
        apply_block_interaction(&mut world, tp, false, -1, 0.0),
        BlockInteraction::ToggleTrapdoor
    );
    assert_eq!(world.get_block(tp.x, tp.y, tp.z), st(96, 0x08 | 2));

    let itp = BlockPos::new(2, 64, 1);
    world.apply_block_change(itp.x, itp.y, itp.z, st(167, 0));
    assert_eq!(
        apply_block_interaction(&mut world, itp, false, -1, 0.0),
        BlockInteraction::Blocked
    );

    // All 6 fence gates flip 0x04 AND orient away from player when opposite.
    for gate_id in [107u16, 183, 184, 185, 186, 187] {
        let gp = BlockPos::new(3, 64, 1);
        // Gate faces South (0), closed. Player looks North (yaw=180°, facing index 2, opposite of 0).
        world.apply_block_change(gp.x, gp.y, gp.z, st(gate_id, 0));
        assert_eq!(
            apply_block_interaction(&mut world, gp, false, -1, 180.0),
            BlockInteraction::ToggleFenceGate
        );
        // Should now be open (0x04) and facing North (2) — away from player!
        assert_eq!(world.get_block(gp.x, gp.y, gp.z), st(gate_id, 0x04 | 2));

        // Closing clears 0x04 while keeping facing (2).
        assert_eq!(
            apply_block_interaction(&mut world, gp, false, -1, 180.0),
            BlockInteraction::ToggleFenceGate
        );
        assert_eq!(world.get_block(gp.x, gp.y, gp.z), st(gate_id, 2));
    }

    // Lever flips bit 0x08.
    let lp = BlockPos::new(4, 64, 1);
    world.apply_block_change(lp.x, lp.y, lp.z, st(69, 5));
    assert_eq!(
        apply_block_interaction(&mut world, lp, false, -1, 0.0),
        BlockInteraction::ToggleLever
    );
    assert_eq!(world.get_block(lp.x, lp.y, lp.z), st(69, 5 | 8));
    assert_eq!(
        apply_block_interaction(&mut world, lp, false, -1, 0.0),
        BlockInteraction::ToggleLever
    );
    assert_eq!(world.get_block(lp.x, lp.y, lp.z), st(69, 5));

    // Stone & wooden buttons set bit 0x08.
    for btn_id in [77u16, 143] {
        let bp = BlockPos::new(5, 64, 1);
        world.apply_block_change(bp.x, bp.y, bp.z, st(btn_id, 3));
        assert_eq!(
            apply_block_interaction(&mut world, bp, false, -1, 0.0),
            BlockInteraction::PressButton
        );
        assert_eq!(world.get_block(bp.x, bp.y, bp.z), st(btn_id, 3 | 8));
    }

    // Repeater cycles delay 0 -> 1 -> 2 -> 3 -> 0 while preserving facing bits.
    let rp = BlockPos::new(6, 64, 1);
    world.apply_block_change(rp.x, rp.y, rp.z, st(93, 2)); // facing=2, delay=0
    for expected_delay in [1u8, 2, 3, 0] {
        assert_eq!(
            apply_block_interaction(&mut world, rp, false, -1, 0.0),
            BlockInteraction::CycleRepeater
        );
        assert_eq!(
            world.get_block(rp.x, rp.y, rp.z),
            st(93, 2 | (expected_delay << 2))
        );
    }

    // Comparator toggles subtract bit 0x04.
    let cp = BlockPos::new(7, 64, 1);
    world.apply_block_change(cp.x, cp.y, cp.z, st(149, 1));
    assert_eq!(
        apply_block_interaction(&mut world, cp, false, -1, 0.0),
        BlockInteraction::ToggleComparator
    );
    assert_eq!(world.get_block(cp.x, cp.y, cp.z), st(149, 1 | 4));

    // Cake eats 7 slices (bites 0..=6) then turns into air on the 7th bite.
    let cake_pos = BlockPos::new(8, 64, 1);
    world.apply_block_change(cake_pos.x, cake_pos.y, cake_pos.z, st(92, 0));
    for next_bites in 1..=6u8 {
        assert_eq!(
            apply_block_interaction(&mut world, cake_pos, false, -1, 0.0),
            BlockInteraction::EatCakeSlice
        );
        assert_eq!(
            world.get_block(cake_pos.x, cake_pos.y, cake_pos.z),
            st(92, next_bites)
        );
    }
    assert_eq!(
        apply_block_interaction(&mut world, cake_pos, false, -1, 0.0),
        BlockInteraction::EatCakeSlice
    );
    assert_eq!(
        world.get_block(cake_pos.x, cake_pos.y, cake_pos.z),
        blocks::AIR
    );

    // Note block, Bed, and non-interactive Stone.
    assert_eq!(
        classify_block_interaction(&world, BlockPos::new(0, 64, 0), st(25, 0), false, -1),
        BlockInteraction::TuneNoteBlock
    );
    assert_eq!(
        classify_block_interaction(&world, BlockPos::new(0, 64, 0), st(26, 8), false, -1),
        BlockInteraction::SleepInBed
    );
    assert_eq!(
        classify_block_interaction(&world, BlockPos::new(0, 64, 0), blocks::STONE, false, 1),
        BlockInteraction::PlaceBlock
    );
}

// ------------------------------------------------------------------------
// 2. Placement Metadata Calculations
// ------------------------------------------------------------------------

#[test]
fn logs_hay_and_quartz_pillar_axis_orientations() {
    let world = ClientWorld::new();
    let pos = BlockPos::new(0, 64, 0);

    // Birch log (17, damage=2) on Y, X, Z faces
    for (face, axis) in [
        (Face::Up, 0u8),
        (Face::Down, 0),
        (Face::East, 4),
        (Face::West, 4),
        (Face::North, 8),
        (Face::South, 8),
    ] {
        let log = compute_placement_state(17, 2, face, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
        assert_eq!(log.primary.state, st(17, 2 | axis));

        let hay =
            compute_placement_state(170, 0, face, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
        assert_eq!(hay.primary.state, st(170, axis));
    }

    // Quartz pillar (155, damage=2): Up/Down -> 2, East/West -> 3, North/South -> 4
    assert_eq!(
        compute_placement_state(155, 2, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos)
            .unwrap()
            .primary
            .state,
        st(155, 2)
    );
    assert_eq!(
        compute_placement_state(155, 2, Face::East, [0.5; 3], 0.0, 0.0, &world, pos)
            .unwrap()
            .primary
            .state,
        st(155, 3)
    );
    assert_eq!(
        compute_placement_state(155, 2, Face::South, [0.5; 3], 0.0, 0.0, &world, pos)
            .unwrap()
            .primary
            .state,
        st(155, 4)
    );
}

#[test]
fn all_13_stairs_facing_and_upside_down_bits() {
    let world = ClientWorld::new();
    let pos = BlockPos::new(0, 64, 0);
    let all_stairs: [i16; 13] = [
        53, 67, 108, 109, 114, 128, 134, 135, 136, 156, 163, 164, 180,
    ];

    for &stair_id in &all_stairs {
        // Yaw -> facing bits: East(-90)->0, West(90)->1, South(0)->2, North(180)->3
        for (yaw, expected_facing) in [(-90.0f32, 0u8), (90.0, 1), (0.0, 2), (180.0, 3)] {
            // Clicking Face::Up (even with hit_y = 1.0) is ALWAYS bottom half!
            let up = compute_placement_state(
                stair_id,
                0,
                Face::Up,
                [0.5, 1.0, 0.5],
                yaw,
                0.0,
                &world,
                pos,
            )
            .unwrap();
            assert_eq!(up.primary.state, st(stair_id as u16, expected_facing));

            // Clicking Face::Down is ALWAYS upside-down (bit 0x04)!
            let down = compute_placement_state(
                stair_id,
                0,
                Face::Down,
                [0.5, 0.0, 0.5],
                yaw,
                0.0,
                &world,
                pos,
            )
            .unwrap();
            assert_eq!(
                down.primary.state,
                st(stair_id as u16, expected_facing | 0x04)
            );

            // Side face: hit_y <= 0.5 -> bottom (exact 0.5 is bottom!), strict hit_y > 0.5 -> upside-down
            let side_exact_half = compute_placement_state(
                stair_id,
                0,
                Face::North,
                [0.5, 0.5, 0.0],
                yaw,
                0.0,
                &world,
                pos,
            )
            .unwrap();
            assert_eq!(
                side_exact_half.primary.state,
                st(stair_id as u16, expected_facing)
            );

            let side_hi = compute_placement_state(
                stair_id,
                0,
                Face::North,
                [0.5, 0.51, 0.0],
                yaw,
                0.0,
                &world,
                pos,
            )
            .unwrap();
            assert_eq!(
                side_hi.primary.state,
                st(stair_id as u16, expected_facing | 0x04)
            );
        }
    }
}

#[test]
fn slabs_top_bottom_and_double_slab_merging() {
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(5, 64, 5);

    // Bottom stone brick slab (44, damage=5) on Face::Up
    let bot = compute_placement_state(44, 5, Face::Up, [0.5, 1.0, 0.5], 0.0, 0.0, &world, pos)
        .unwrap();
    assert!(!bot.merged_double_slab);
    assert_eq!(bot.primary.state, st(44, 5));

    // Top stone brick slab on Face::Down or side hit_y >= 0.5
    let top =
        compute_placement_state(44, 5, Face::Down, [0.5, 0.0, 0.5], 0.0, 0.0, &world, pos)
            .unwrap();
    assert_eq!(top.primary.state, st(44, 5 | 8));

    let side_top =
        compute_placement_state(44, 5, Face::East, [0.0, 0.75, 0.5], 0.0, 0.0, &world, pos)
            .unwrap();
    assert_eq!(side_top.primary.state, st(44, 5 | 8));

    // Double-slab merge: place bottom brick slab (damage=4) at (5,64,5), then click its Up face!
    world.apply_block_change(5, 64, 5, st(44, 4));
    let merged = compute_placement_state(
        44,
        4,
        Face::Up,
        [0.5, 0.5, 0.5],
        0.0,
        0.0,
        &world,
        BlockPos::new(5, 65, 5),
    )
    .unwrap();
    assert!(merged.merged_double_slab);
    assert_eq!(merged.primary.pos, BlockPos::new(5, 64, 5));
    assert_eq!(merged.primary.state, st(43, 4));

    // Different slab variant does NOT merge; places new bottom slab above.
    let no_merge = compute_placement_state(
        44,
        3,
        Face::Up,
        [0.5, 0.5, 0.5],
        0.0,
        0.0,
        &world,
        BlockPos::new(5, 65, 5),
    )
    .unwrap();
    assert!(!no_merge.merged_double_slab);
    assert_eq!(no_merge.primary.pos, BlockPos::new(5, 65, 5));
    assert_eq!(no_merge.primary.state, st(44, 3));

    // Wooden slab (126 -> 125) top-to-bottom merge clicking Down face of top spruce slab (damage=1).
    world.apply_block_change(6, 65, 6, st(126, 1 | 8));
    let wood_merge = compute_placement_state(
        126,
        1,
        Face::Down,
        [0.5, 0.5, 0.5],
        0.0,
        0.0,
        &world,
        BlockPos::new(6, 64, 6),
    )
    .unwrap();
    assert!(wood_merge.merged_double_slab);
    assert_eq!(wood_merge.primary.pos, BlockPos::new(6, 65, 6));
    assert_eq!(wood_merge.primary.state, st(125, 1));

    // Red sandstone slab (182 -> 181) merge.
    world.apply_block_change(7, 64, 7, st(182, 0));
    let red_merge = compute_placement_state(
        182,
        0,
        Face::Up,
        [0.5, 0.5, 0.5],
        0.0,
        0.0,
        &world,
        BlockPos::new(7, 65, 7),
    )
    .unwrap();
    assert!(red_merge.merged_double_slab);
    assert_eq!(red_merge.primary.state, st(181, 0));
}

#[test]
fn torches_ladders_furnaces_chests_pumpkins_signs_repeaters_pistons_hoppers_anvils() {
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(0, 64, 0);
    // Surround `pos` with solid stone on all 6 faces so directional support checks pass.
    for f in [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East] {
        let sp = offset_pos(pos, f);
        world.set_block(sp.x, sp.y, sp.z, blocks::STONE);
    }

    // Torches (50) & Redstone Torches (76): East=1, West=2, South=3, North=4, Up=5
    for torch_id in [50i16, 76] {
        for (face, meta) in [
            (Face::East, 1u8),
            (Face::West, 2),
            (Face::South, 3),
            (Face::North, 4),
            (Face::Up, 5),
        ] {
            let r = compute_placement_state(
                torch_id,
                0,
                face,
                [0.5; 3],
                0.0,
                0.0,
                &world,
                pos,
            )
            .unwrap();
            assert_eq!(r.primary.state, st(torch_id as u16, meta));
        }
    }

    // Ladders (65): North=2, South=3, West=4, East=5
    for (face, meta) in [
        (Face::North, 2u8),
        (Face::South, 3),
        (Face::West, 4),
        (Face::East, 5),
    ] {
        let r = compute_placement_state(65, 0, face, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
        assert_eq!(r.primary.state, st(65, meta));
    }

    // Chest (54) & Furnace (61): face towards player (South yaw 0° -> North meta 2, North yaw 180° -> South meta 3)
    for id in [54i16, 61, 130, 146] {
        let r_s = compute_placement_state(id, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos)
            .unwrap();
        assert_eq!(r_s.primary.state, st(id as u16, 2)); // North
        let r_w = compute_placement_state(id, 0, Face::Up, [0.5; 3], 90.0, 0.0, &world, pos)
            .unwrap();
        assert_eq!(r_w.primary.state, st(id as u16, 5)); // East
    }

    // Pumpkin (86): South yaw 0° -> faces North (horizontal_index = 2)
    let p = compute_placement_state(86, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(p.primary.state, st(86, 2));

    // Sign (item 323): Up -> standing_sign (63) rot=8 for yaw=0°; East -> wall_sign (68) meta=5; Down -> None
    let s_up =
        compute_placement_state(323, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(s_up.primary.state, st(63, 8));
    let s_wall =
        compute_placement_state(323, 0, Face::East, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(s_wall.primary.state, st(68, 5));
    assert!(compute_placement_state(323, 0, Face::Down, [0.5; 3], 0.0, 0.0, &world, pos).is_none());

    // Repeater (item 356) & Comparator (item 404): yaw=180° (looking North) -> meta 0 (outputs North)
    let rep =
        compute_placement_state(356, 0, Face::Up, [0.5; 3], 180.0, 0.0, &world, pos).unwrap();
    assert_eq!(rep.primary.state, st(93, 0));
    let cmp =
        compute_placement_state(404, 0, Face::Up, [0.5; 3], -90.0, 0.0, &world, pos).unwrap();
    assert_eq!(cmp.primary.state, st(149, 1)); // looking East -> outputs East (1)

    // Piston (33), Sticky Piston (29), Dispenser (23), Dropper (158): pitch >= 45 -> Up(1), pitch <= -45 -> Down(0)
    for id in [23i16, 29, 33, 158] {
        let up = compute_placement_state(id, 0, Face::Up, [0.5; 3], 0.0, 60.0, &world, pos)
            .unwrap();
        assert_eq!(up.primary.state, st(id as u16, 1));
        let dn = compute_placement_state(id, 0, Face::Down, [0.5; 3], 0.0, -60.0, &world, pos)
            .unwrap();
        assert_eq!(dn.primary.state, st(id as u16, 0));
        let hz = compute_placement_state(id, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos)
            .unwrap();
        assert_eq!(hz.primary.state, st(id as u16, 2)); // looking South -> faces North (2)
    }

    // Hopper (154): points into clicked block, Down face clamps to Down(0) instead of Up(1)
    assert_eq!(
        compute_placement_state(154, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos)
            .unwrap()
            .primary
            .state,
        st(154, 0)
    );
    assert_eq!(
        compute_placement_state(154, 0, Face::Down, [0.5; 3], 0.0, 0.0, &world, pos)
            .unwrap()
            .primary
            .state,
        st(154, 0)
    );
    assert_eq!(
        compute_placement_state(154, 0, Face::East, [0.5; 3], 0.0, 0.0, &world, pos)
            .unwrap()
            .primary
            .state,
        st(154, 4) // points West into clicked block
    );

    // Trapdoor (96): clicked South face, upper half hit_y=0.8 -> facing=1 | top=8
    let td = compute_placement_state(96, 0, Face::South, [0.5, 0.8, 0.5], 0.0, 0.0, &world, pos)
        .unwrap();
    assert_eq!(td.primary.state, st(96, 1 | 8));

    // Fence gate (107): yaw=90° (West) -> meta 1
    let fg =
        compute_placement_state(107, 0, Face::Up, [0.5; 3], 90.0, 0.0, &world, pos).unwrap();
    assert_eq!(fg.primary.state, st(107, 1));

    // Anvil (145): yaw=0° (South) -> rotated CW = West (1), slightly damaged (damage=1 -> << 2 = 4)
    let anv =
        compute_placement_state(145, 1, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(anv.primary.state, st(145, 1 | 4));
}

#[test]
fn door_two_block_placement_and_hinge_detection_and_bed_two_block_placement() {
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(10, 64, 10);
    // Solid floor required beneath doors and beds (`ItemDoor.java`, `ItemBed.java`).
    for x in 9..=35 {
        for z in 9..=35 {
            world.set_block(x, 63, z, blocks::STONE);
        }
    }

    // Oak door (item 324 -> block 64), player looking North (yaw=180°):
    // lower_meta = 3 (North); no neighbors -> left hinge (upper_meta = 8).
    let door1 =
        compute_placement_state(324, 0, Face::Up, [0.5; 3], 180.0, 0.0, &world, pos).unwrap();
    assert_eq!(door1.primary.pos, pos);
    assert_eq!(door1.primary.state, st(64, 3));
    let upper1 = door1.secondary.expect("upper door half");
    assert_eq!(upper1.pos, BlockPos::new(10, 65, 10));
    assert_eq!(upper1.state, st(64, 8)); // left hinge

    // Place door1, then place a second oak door immediately to its East (player's right when looking North).
    // Because left neighbor (10,64,10) is an oak door, door2 MUST get RIGHT hinge (upper_meta = 9)!
    apply_placement(&mut world, &door1);
    let door2_pos = BlockPos::new(11, 64, 10);
    let door2 =
        compute_placement_state(324, 0, Face::Up, [0.5; 3], 180.0, 0.0, &world, door2_pos)
            .unwrap();
    assert_eq!(door2.primary.state, st(64, 3));
    assert_eq!(door2.secondary.unwrap().state, st(64, 8 | 1)); // right hinge!

    // Blocked upper half prevents door placement.
    let blocked_pos = BlockPos::new(20, 64, 20);
    world.apply_block_change(20, 65, 20, blocks::STONE);
    assert!(
        compute_placement_state(324, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, blocked_pos)
            .is_none()
    );

    // Bed (item 355 -> block 26), player looking East (yaw=-90° -> horizontal index 3):
    // foot at (30,64,30) meta=3, head at (31,64,30) meta=3|8=11.
    let bed_pos = BlockPos::new(30, 64, 30);
    let bed =
        compute_placement_state(355, 0, Face::Up, [0.5; 3], -90.0, 0.0, &world, bed_pos)
            .unwrap();
    assert_eq!(bed.primary.pos, bed_pos);
    assert_eq!(bed.primary.state, st(26, 3));
    let head = bed.secondary.expect("bed head");
    assert_eq!(head.pos, BlockPos::new(31, 64, 30));
    assert_eq!(head.state, st(26, 3 | 8));

    // Obstructed head position prevents bed placement.
    world.apply_block_change(31, 64, 30, blocks::STONE);
    assert!(
        compute_placement_state(355, 0, Face::Up, [0.5; 3], -90.0, 0.0, &world, bed_pos)
            .is_none()
    );
}

// ------------------------------------------------------------------------
// 3. Environmental Block Contact Effects
// ------------------------------------------------------------------------

#[test]
fn environmental_block_contact_effects_all_special_blocks() {
    let mut world = ClientWorld::new();

    // Cactus (81): standing pressed against cactus cell overlaps by 0.0625 -> damage 1.0.
    world.set_block(0, 64, 0, st(81, 0));
    let cactus_bb = Aabb::for_entity(0.5, 64.0, 0.5, 0.6, 1.8);
    let ce = block_contact_effect(&world, cactus_bb, 0.0, false);
    assert_eq!(ce.cactus_damage, CACTUS_DAMAGE);
    assert!(ce.has_any_effect());

    // Fire (51) vs Lava (11) ignition and burn damage.
    world.set_block(5, 64, 0, st(51, 0));
    let fe = block_contact_effect(&world, Aabb::for_entity(5.5, 64.0, 0.5, 0.6, 1.8), 0.0, false);
    assert!(fe.in_fire && !fe.in_lava && fe.is_ignited());
    assert_eq!(fe.burn_damage, FIRE_DAMAGE);
    assert_eq!(fe.fire_ignition_ticks, FIRE_IGNITION_TICKS);

    world.set_block(10, 64, 0, st(11, 0));
    let le =
        block_contact_effect(&world, Aabb::for_entity(10.5, 64.0, 0.5, 0.6, 1.8), 0.0, false);
    assert!(le.in_lava && le.is_ignited());
    assert_eq!(le.burn_damage, LAVA_DAMAGE);
    assert_eq!(le.fire_ignition_ticks, LAVA_IGNITION_TICKS);

    // Cobweb (30): 0.25x horizontal, 0.05x vertical.
    world.set_block(15, 64, 0, st(30, 0));
    let we =
        block_contact_effect(&world, Aabb::for_entity(15.5, 64.0, 0.5, 0.6, 1.8), 0.0, false);
    assert!(we.in_cobweb);
    assert!((we.horizontal_speed_multiplier - 0.25).abs() < 1e-9);
    assert!((we.vertical_speed_multiplier - 0.05).abs() < 1e-9);

    // Soul Sand (88): player standing at y = 64.875 overlaps cell y = 64 -> 0.4x horizontal slowdown!
    world.set_block(20, 64, 0, st(88, 0));
    let sse = block_contact_effect(
        &world,
        Aabb::for_entity(20.5, 64.875, 0.5, 0.6, 1.8),
        0.0,
        false,
    );
    assert!(sse.on_soul_sand);
    assert!((sse.horizontal_speed_multiplier - 0.4).abs() < 1e-9);

    // Slime Block (165): landing at y = 65.0 with motion_y = -0.8 bounces to +0.8 when not sneaking,
    // and suppresses bounce when sneaking!
    world.set_block(25, 64, 0, st(165, 0));
    let slime_bb = Aabb::for_entity(25.5, 65.0, 0.5, 0.6, 1.8);
    let bounce = block_contact_effect(&world, slime_bb, -0.8, false);
    assert!(bounce.on_slime);
    assert_eq!(bounce.slime_bounce_motion_y, Some(0.8));

    let no_bounce_sneak = block_contact_effect(&world, slime_bb, -0.8, true);
    assert!(no_bounce_sneak.on_slime);
    assert_eq!(no_bounce_sneak.slime_bounce_motion_y, None);

    // Nether Portal (90) & End Portal (119).
    world.set_block(30, 64, 0, st(90, 1));
    let npe =
        block_contact_effect(&world, Aabb::for_entity(30.5, 64.0, 0.5, 0.6, 1.8), 0.0, false);
    assert!(npe.in_nether_portal && !npe.in_end_portal);

    world.set_block(35, 64, 0, st(119, 0));
    let epe =
        block_contact_effect(&world, Aabb::for_entity(35.5, 64.0, 0.5, 0.6, 1.8), 0.0, false);
    assert!(epe.in_end_portal && !epe.in_nether_portal);

    // Pressure Plate (70) & Tripwire (132).
    world.set_block(40, 64, 0, st(70, 0));
    let ppe =
        block_contact_effect(&world, Aabb::for_entity(40.5, 64.0, 0.5, 0.6, 1.8), 0.0, false);
    assert!(ppe.triggers_pressure_plate());
    assert_eq!(ppe.pressure_plates, vec![BlockPos::new(40, 64, 0)]);

    // Standing above pressure plate (y = 64.5) does NOT trigger it!
    let ppe_above =
        block_contact_effect(&world, Aabb::for_entity(40.5, 64.5, 0.5, 0.6, 1.8), 0.0, false);
    assert!(!ppe_above.triggers_pressure_plate());

    world.set_block(45, 64, 0, st(132, 0));
    let twe =
        block_contact_effect(&world, Aabb::for_entity(45.5, 64.0, 0.5, 0.6, 1.8), 0.0, false);
    assert!(twe.triggers_tripwire());
    assert_eq!(twe.tripwires, vec![BlockPos::new(45, 64, 0)]);

    // Combined Soul Sand + Cobweb multiplies both slowdowns (0.4 * 0.25 = 0.10).
    world.set_block(50, 64, 0, st(88, 0));
    world.set_block(50, 65, 0, st(30, 0));
    let both = block_contact_effect(
        &world,
        Aabb::for_entity(50.5, 64.875, 0.5, 0.6, 1.8),
        0.0,
        false,
    );
    assert!(both.on_soul_sand && both.in_cobweb);
    assert!((both.horizontal_speed_multiplier - 0.1).abs() < 1e-9);
    assert!((both.vertical_speed_multiplier - 0.05).abs() < 1e-9);
}

#[test]
fn double_chest_alignment_door_wall_hinge_lever_button_and_daylight_detector() {
    let mut world = ClientWorld::new();

    // Double chest: existing chest to the North forces front to face West/East even if player faces South.
    world.apply_block_change(0, 64, -1, st(54, 4));
    let dbl = compute_placement_state(
        54,
        0,
        Face::Up,
        [0.5; 3],
        0.0, // looking South -> default would be North (2), must align East (5) or West (4)
        0.0,
        &world,
        BlockPos::new(0, 64, 0),
    )
    .unwrap();
    assert!(matches!(blocks::meta(dbl.primary.state), 4 | 5));

    // Door solid-block hinge rule: player looking North (yaw=180°), solid wall on East (right) -> right hinge (9).
    let dp = BlockPos::new(10, 64, 10);
    world.apply_block_change(10, 63, 10, blocks::STONE);
    world.apply_block_change(11, 64, 10, blocks::STONE);
    world.apply_block_change(11, 65, 10, blocks::STONE);
    let wall_door =
        compute_placement_state(324, 0, Face::Up, [0.5; 3], 180.0, 0.0, &world, dp).unwrap();
    assert_eq!(wall_door.secondary.unwrap().state, st(64, 8 | 1));

    // Lever on Up face: yaw=0° (Z axis) -> meta 5; yaw=90° (X axis) -> meta 6.
    world.set_block(2, 63, 2, blocks::STONE);
    let lev_z =
        compute_placement_state(69, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(2, 64, 2))
            .unwrap();
    assert_eq!(lev_z.primary.state, st(69, 5));
    let lev_x =
        compute_placement_state(69, 0, Face::Up, [0.5; 3], 90.0, 0.0, &world, BlockPos::new(2, 64, 2))
            .unwrap();
    assert_eq!(lev_x.primary.state, st(69, 6));

    // Button on all 6 faces: Down=0, East=1, West=2, South=3, North=4, Up=5.
    let btn_pos = BlockPos::new(3, 64, 3);
    for f in [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East] {
        let sp = offset_pos(btn_pos, f);
        world.set_block(sp.x, sp.y, sp.z, blocks::STONE);
    }
    for (face, expected) in [
        (Face::Down, 0u8),
        (Face::East, 1),
        (Face::West, 2),
        (Face::South, 3),
        (Face::North, 4),
        (Face::Up, 5),
    ] {
        let b = compute_placement_state(
            77,
            0,
            face,
            [0.5; 3],
            0.0,
            0.0,
            &world,
            btn_pos,
        )
        .unwrap();
        assert_eq!(b.primary.state, st(77, expected));
    }

    // Daylight detector toggles 151 <-> 178.
    let dd_pos = BlockPos::new(4, 64, 4);
    world.apply_block_change(dd_pos.x, dd_pos.y, dd_pos.z, st(151, 3));
    assert_eq!(
        apply_block_interaction(&mut world, dd_pos, false, -1, 0.0),
        BlockInteraction::ToggleDaylightDetector
    );
    assert_eq!(world.get_block(dd_pos.x, dd_pos.y, dd_pos.z), st(178, 3));
    assert_eq!(
        apply_block_interaction(&mut world, dd_pos, false, -1, 0.0),
        BlockInteraction::ToggleDaylightDetector
    );
    assert_eq!(world.get_block(dd_pos.x, dd_pos.y, dd_pos.z), st(151, 3));
}

#[test]
fn parity_fixes_skull_trapdoor_piston_door_bed_snow_double_plant_leaves_cocoa_chest_hook_vine() {
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(10, 64, 10);
    world.set_block(10, 63, 10, blocks::STONE);

    // 1. Strict hit_y > 0.5 on slabs and trapdoors (hit_y == 0.5 is bottom!).
    let slab_half =
        compute_placement_state(44, 0, Face::North, [0.5, 0.5, 0.0], 0.0, 0.0, &world, pos)
            .unwrap();
    assert_eq!(slab_half.primary.state, st(44, 0));
    let slab_above =
        compute_placement_state(44, 0, Face::North, [0.5, 0.501, 0.0], 0.0, 0.0, &world, pos)
            .unwrap();
    assert_eq!(slab_above.primary.state, st(44, 8));

    // Provide North support at (10, 64, 9) for South-facing trapdoor placement.
    world.set_block(10, 64, 9, blocks::STONE);
    let td_half =
        compute_placement_state(96, 0, Face::South, [0.5, 0.5, 0.0], 0.0, 0.0, &world, pos)
            .unwrap();
    assert_eq!(td_half.primary.state, st(96, 1));
    let td_above =
        compute_placement_state(96, 0, Face::South, [0.5, 0.51, 0.0], 0.0, 0.0, &world, pos)
            .unwrap();
    assert_eq!(td_above.primary.state, st(96, 1 | 8));
    // Trapdoors reject Up/Down in 1.8.9.
    assert!(compute_placement_state(96, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).is_none());
    assert!(
        compute_placement_state(167, 0, Face::Down, [0.5; 3], 0.0, 0.0, &world, pos).is_none()
    );

    // 2. Skull (397 -> 144): reject Down, require solid clicked block, meta = clicked_face.
    assert!(
        compute_placement_state(397, 0, Face::Down, [0.5; 3], 0.0, 0.0, &world, pos).is_none()
    );
    let skull_floor =
        compute_placement_state(397, 3, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(skull_floor.primary.state, st(144, Face::Up as u8));
    // Wall skull against air fails; against stone succeeds.
    assert!(
        compute_placement_state(397, 0, Face::East, [0.5; 3], 0.0, 0.0, &world, pos).is_none()
    );
    world.set_block(9, 64, 10, blocks::STONE);
    let skull_wall =
        compute_placement_state(397, 0, Face::East, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(skull_wall.primary.state, st(144, Face::East as u8));
    // Skull rotation helper (no +180): yaw=0 -> 0, yaw=90 -> 4, yaw=180 -> 8, yaw=-90 -> 12.
    assert_eq!(compute_skull_rotation(0.0), 0);
    assert_eq!(compute_skull_rotation(90.0), 4);
    assert_eq!(compute_skull_rotation(180.0), 8);
    assert_eq!(compute_skull_rotation(-90.0), 12);

    // 3. Pistons/Dispensers/Droppers with player_eye_pos (`BlockPistonBase.getFacingFromEntity`).
    for id in [23i16, 29, 33, 158] {
        // Eye above block by > 2.0 and within 2 blocks horizontally -> Up (1), even if pitch=0!
        let up = compute_placement_state_with_eye(
            id,
            0,
            Face::Up,
            [0.5; 3],
            0.0,
            0.0,
            Some([10.5, 66.5, 10.5]),
            &world,
            pos,
        )
        .unwrap();
        assert_eq!(up.primary.state, st(id as u16, Face::Up as u8));
        // Eye below block (place_pos.y - eye_y > 0.0) -> Down (0), even if pitch=0!
        let dn = compute_placement_state_with_eye(
            id,
            0,
            Face::Down,
            [0.5; 3],
            0.0,
            0.0,
            Some([10.5, 63.5, 10.5]),
            &world,
            pos,
        )
        .unwrap();
        assert_eq!(dn.primary.state, st(id as u16, Face::Down as u8));
        // Eye > 2 blocks away horizontally -> horizontal facing opposite player even if high above!
        let far = compute_placement_state_with_eye(
            id,
            0,
            Face::Up,
            [0.5; 3],
            0.0,
            80.0,
            Some([13.5, 68.0, 10.5]),
            &world,
            pos,
        )
        .unwrap();
        assert_eq!(far.primary.state, st(id as u16, Face::North as u8));
    }

    // 4. Doors & Beds reject non-Up faces and missing solid floor.
    assert!(
        compute_placement_state(324, 0, Face::North, [0.5; 3], 0.0, 0.0, &world, pos).is_none()
    );
    assert!(
        compute_placement_state(355, 0, Face::North, [0.5; 3], 0.0, 0.0, &world, pos).is_none()
    );
    // No floor at (50, 63, 50) -> rejected.
    assert!(compute_placement_state(
        324,
        0,
        Face::Up,
        [0.5; 3],
        0.0,
        0.0,
        &world,
        BlockPos::new(50, 64, 50)
    )
    .is_none());
    // Bed needs solid floor under BOTH foot and head!
    world.set_block(50, 63, 50, blocks::STONE);
    assert!(compute_placement_state(
        355,
        0,
        Face::Up,
        [0.5; 3],
        0.0, // head at (50, 64, 51), no floor at (50, 63, 51)!
        0.0,
        &world,
        BlockPos::new(50, 64, 50)
    )
    .is_none());

    // 5. Snow layer stacking 0..=7 (`ItemSnow.java:35-53`), requires solid floor below (`BlockSnow.canPlaceBlockAt`).
    let snow_pos = BlockPos::new(20, 64, 20);
    world.set_block(20, 63, 20, blocks::STONE);
    let s0 = compute_placement_state(78, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, snow_pos)
        .unwrap();
    assert_eq!(s0.primary.pos, snow_pos);
    assert_eq!(s0.primary.state, st(78, 0));
    apply_placement(&mut world, &s0);
    for next_meta in 1..=7u8 {
        let stacked = compute_placement_state(
            78,
            0,
            Face::Up,
            [0.5; 3],
            0.0,
            0.0,
            &world,
            BlockPos::new(20, 65, 20),
        )
        .unwrap();
        assert_eq!(stacked.primary.pos, snow_pos);
        assert_eq!(stacked.primary.state, st(78, next_meta));
        apply_placement(&mut world, &stacked);
    }
    // Once at meta 7 (8 layers), clicking Up places a fresh layer 0 at y+1.
    let s_above = compute_placement_state(
        78,
        0,
        Face::Up,
        [0.5; 3],
        0.0,
        0.0,
        &world,
        BlockPos::new(20, 65, 20),
    )
    .unwrap();
    assert_eq!(s_above.primary.pos, BlockPos::new(20, 65, 20));
    assert_eq!(s_above.primary.state, st(78, 0));

    // 6. Double plants (175) place upper half meta = 8; requires grass/dirt/farmland below (`BlockDoublePlant.canPlaceBlockAt`).
    let dp_pos = BlockPos::new(22, 64, 22);
    world.set_block(22, 63, 22, blocks::GRASS);
    let dp = compute_placement_state(175, 2, Face::Up, [0.5; 3], 0.0, 0.0, &world, dp_pos)
        .unwrap();
    assert_eq!(dp.primary.state, st(175, 2));
    assert_eq!(dp.secondary.unwrap().pos, BlockPos::new(22, 65, 22));
    assert_eq!(dp.secondary.unwrap().state, st(175, 8));
    apply_placement(&mut world, &dp);
    assert!(is_replaceable(st(175, 2)));
    assert!(is_replaceable(st(175, 3)));
    assert!(!is_replaceable(st(175, 0))); // sunflower not replaceable
    assert!(is_replaceable_at(&world, BlockPos::new(22, 65, 22)));

    // 7. Leaves (18, 161) OR non-decay bit | 4.
    let oak_leaf =
        compute_placement_state(18, 2, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(oak_leaf.primary.state, st(18, 2 | 4));
    let dark_leaf =
        compute_placement_state(161, 1, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(dark_leaf.primary.state, st(161, 1 | 4));

    // 8. Cocoa (351:3 -> 127) on horizontal faces of Jungle Log (17, variant 3).
    world.set_block(30, 64, 30, st(17, 3)); // jungle log
    let cocoa_ok = compute_placement_state(
        351,
        3,
        Face::South,
        [0.5; 3],
        0.0,
        0.0,
        &world,
        BlockPos::new(30, 64, 31),
    )
    .unwrap();
    assert_eq!(cocoa_ok.primary.state, st(127, 2)); // attached to North (horizontal_index(North)=2)
    // Reject vertical faces, non-brown dye, and non-jungle logs.
    assert!(compute_placement_state(
        351,
        3,
        Face::Up,
        [0.5; 3],
        0.0,
        0.0,
        &world,
        BlockPos::new(30, 65, 30),
    )
    .is_none());
    assert!(compute_placement_state(
        351,
        15, // bonemeal, not cocoa
        Face::South,
        [0.5; 3],
        0.0,
        0.0,
        &world,
        BlockPos::new(30, 64, 31),
    )
    .is_none());
    world.set_block(32, 64, 30, st(17, 0)); // oak log
    assert!(compute_placement_state(
        351,
        3,
        Face::South,
        [0.5; 3],
        0.0,
        0.0,
        &world,
        BlockPos::new(32, 64, 31),
    )
    .is_none());

    // 9. Chests: partner facing update + reject triple and L-shaped chests.
    world.set_block(40, 64, 40, st(54, 2)); // single chest facing North
    let pair = compute_placement_state(
        54,
        0,
        Face::Up,
        [0.5; 3],
        90.0, // looking West -> opposite East(5); partner at North(40,64,40) must rotate to East(5)!
        0.0,
        &world,
        BlockPos::new(40, 64, 41),
    )
    .unwrap();
    assert_eq!(pair.primary.state, st(54, 5));
    let partner_upd = pair.secondary.expect("partner chest must rotate to East");
    assert_eq!(partner_upd.pos, BlockPos::new(40, 64, 40));
    assert_eq!(partner_upd.state, st(54, 5));
    apply_placement(&mut world, &pair);
    // Triple chest at (40, 64, 42) or L-chest at (41, 64, 40) rejected!
    assert!(compute_placement_state(
        54,
        0,
        Face::Up,
        [0.5; 3],
        0.0,
        0.0,
        &world,
        BlockPos::new(40, 64, 42),
    )
    .is_none());
    assert!(compute_placement_state(
        54,
        0,
        Face::Up,
        [0.5; 3],
        0.0,
        0.0,
        &world,
        BlockPos::new(41, 64, 40),
    )
    .is_none());

    // 10. Tripwire hook rejects Up/Down; Vine rejects Down.
    assert!(
        compute_placement_state(131, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).is_none()
    );
    assert!(
        compute_placement_state(131, 0, Face::Down, [0.5; 3], 0.0, 0.0, &world, pos).is_none()
    );
    assert!(
        compute_placement_state(106, 0, Face::Down, [0.5; 3], 0.0, 0.0, &world, pos).is_none()
    );
    // Provide South wall support at (10, 64, 11) for North-facing vine attachment.
    world.set_block(10, 64, 11, blocks::STONE);
    assert!(
        compute_placement_state(106, 0, Face::North, [0.5; 3], 0.0, 0.0, &world, pos).is_some()
    );

    // 11. Torch & Ladder horizontal fallback order is [North, East, South, West].
    let fb_pos = BlockPos::new(60, 64, 60);
    // Place solid blocks on BOTH South (for North-facing) AND West (for East-facing):
    // North (support at South = z+1) must win over East (support at West = x-1)!
    world.set_block(60, 64, 61, blocks::STONE);
    world.set_block(59, 64, 60, blocks::STONE);
    let torch_fb =
        compute_placement_state(50, 0, Face::Down, [0.5; 3], 0.0, 0.0, &world, fb_pos).unwrap();
    assert_eq!(torch_fb.primary.state, st(50, 4)); // North = meta 4
    let ladder_fb =
        compute_placement_state(65, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, fb_pos).unwrap();
    assert_eq!(ladder_fb.primary.state, st(65, Face::North as u8));
    // Remove South support, keep West (East-facing) and North (South-facing): East must win!
    world.set_block(60, 64, 61, blocks::AIR);
    world.set_block(60, 64, 59, blocks::STONE);
    let ladder_fb2 =
        compute_placement_state(65, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, fb_pos).unwrap();
    assert_eq!(ladder_fb2.primary.state, st(65, Face::East as u8));
}

#[test]
fn missing_interaction_classifications_and_placement_entity_collision() {
    let world = ClientWorld::new();
    let pos = BlockPos::new(5, 64, 5);

    // Jukebox: empty without disc -> PlaceBlock; with disc or has record -> UseJukebox.
    assert_eq!(
        classify_block_interaction(&world, pos, st(84, 0), false, 1),
        BlockInteraction::PlaceBlock
    );
    assert_eq!(
        classify_block_interaction(&world, pos, st(84, 0), false, 2256),
        BlockInteraction::UseJukebox
    );
    assert_eq!(
        classify_block_interaction(&world, pos, st(84, 1), false, -1),
        BlockInteraction::UseJukebox
    );

    // Cauldron, Dragon Egg, Command Block, Fences.
    assert_eq!(
        classify_block_interaction(&world, pos, st(118, 0), false, -1),
        BlockInteraction::UseCauldron
    );
    assert_eq!(
        classify_block_interaction(&world, pos, st(122, 0), false, -1),
        BlockInteraction::TeleportDragonEgg
    );
    assert_eq!(
        classify_block_interaction(&world, pos, st(137, 0), false, -1),
        BlockInteraction::OpenCommandBlock
    );
    for fence_id in [85u16, 113, 188, 189, 190, 191, 192] {
        assert_eq!(
            classify_block_interaction(&world, pos, st(fence_id, 0), false, -1),
            BlockInteraction::UseFence
        );
    }

    // Flower pot: pottable flower -> UseFlowerPot; stone -> PlaceBlock.
    assert_eq!(
        classify_block_interaction(&world, pos, st(140, 0), false, 38),
        BlockInteraction::UseFlowerPot
    );
    assert_eq!(
        classify_block_interaction(&world, pos, st(140, 0), false, 1),
        BlockInteraction::PlaceBlock
    );

    // TNT: flint & steel (259) or fire charge (385) -> IgniteTnt; hand/stone -> PlaceBlock.
    assert_eq!(
        classify_block_interaction(&world, pos, st(46, 0), false, 259),
        BlockInteraction::IgniteTnt
    );
    assert_eq!(
        classify_block_interaction(&world, pos, st(46, 0), false, 385),
        BlockInteraction::IgniteTnt
    );
    assert_eq!(
        classify_block_interaction(&world, pos, st(46, 0), false, 1),
        BlockInteraction::PlaceBlock
    );

    // placement_collides_entities: player standing at (5.5, 64.5, 5.5) on a bottom slab!
    let player_on_slab = [([5.2, 64.5, 5.2], [5.8, 66.3, 5.8])];
    // Merging into double stone slab (43) at (5,64,5) intersects player feet at 64.5 < 65.0!
    assert!(placement_collides_entities(pos, 43, 0, &world, &player_on_slab));
    // Bottom slab (44, meta 0: 64.0..64.5) touches at 64.5 (strict inequality -> NO collision!).
    assert!(!placement_collides_entities(pos, 44, 0, &world, &player_on_slab));
    // Torch (50) has no collision -> NEVER collides!
    assert!(!placement_collides_entities(pos, 50, 5, &world, &player_on_slab));
    // Standing at y = 65.0 directly on top of (5,64,5) -> full stone block does NOT collide!
    let player_above = [([5.2, 65.0, 5.2], [5.8, 66.8, 5.8])];
    assert!(!placement_collides_entities(pos, 1, 0, &world, &player_above));
}

#[test]
fn carrots_potatoes_replaceable_clicked_pos_support_validation_flower_pot_and_cake_guard() {
    let mut world = ClientWorld::new();
    let pos = BlockPos::new(10, 64, 10);

    // 1. Carrots (391) & Potatoes (392): only plant on Face::Up of Farmland (60) into Air.
    world.set_block(10, 63, 10, blocks::STONE);
    assert!(compute_placement_state(391, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).is_none());
    assert!(compute_placement_state(392, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).is_none());
    world.set_block(10, 63, 10, st(60, 0)); // farmland
    assert!(compute_placement_state(391, 0, Face::North, [0.5; 3], 0.0, 0.0, &world, pos).is_none());
    let carrot = compute_placement_state(391, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(carrot.primary.state, st(141, 0));
    let potato = compute_placement_state(392, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).unwrap();
    assert_eq!(potato.primary.state, st(142, 0));
    // Non-air target (tallgrass on farmland) rejects planting so food can be eaten!
    world.set_block(10, 64, 10, st(31, 1));
    assert!(compute_placement_state(391, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, pos).is_none());
    world.set_block(10, 64, 10, blocks::AIR);

    // 2. Replaceable-block `clicked_pos` corruption fix:
    // Tallgrass at (20, 64, 21) adjacent to jungle log at (20, 64, 20): clicking tallgrass with cocoa -> None!
    world.set_block(20, 64, 20, st(17, 3));
    world.set_block(20, 64, 21, st(31, 1));
    assert!(
        compute_placement_state(351, 3, Face::South, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(20, 64, 21))
            .is_none()
    );
    // Clicking tallgrass at (20, 64, 21) with skull -> None (tallgrass is not solid)!
    assert!(
        compute_placement_state(397, 0, Face::South, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(20, 64, 21))
            .is_none()
    );
    // Clicking tallgrass above a bottom slab with a slab replaces tallgrass instead of merging into slab below!
    world.set_block(21, 63, 21, st(44, 0));
    world.set_block(21, 64, 21, st(31, 1));
    let slab_over_grass =
        compute_placement_state(44, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(21, 64, 21))
            .unwrap();
    assert!(!slab_over_grass.merged_double_slab);
    assert_eq!(slab_over_grass.primary.pos, BlockPos::new(21, 64, 21));
    assert_eq!(slab_over_grass.primary.state, st(44, 0));

    // 3. Support & soil validation checks (empty air at (50, 64, 50)):
    let air_pos = BlockPos::new(50, 64, 50);
    for item_id in [
        50i16, 76, 65, 77, 143, 69, 96, 167, 323, 425, 106, 27, 28, 66, 157, 295, 372, 361,
        362, 6, 37, 38, 338, 354, 171, 331, 356, 404, 70, 72, 147, 148,
    ] {
        assert!(
            compute_placement_state(item_id, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, air_pos).is_none(),
            "item {item_id} must reject unsupported placement in midair"
        );
    }
    // Nether wart (372) succeeds on soul sand (88), fails on dirt.
    world.set_block(51, 63, 50, st(88, 0));
    assert_eq!(
        compute_placement_state(372, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(51, 64, 50))
            .unwrap()
            .primary
            .state,
        st(115, 0)
    );
    // Reeds (338) require adjacent water next to sand/dirt/grass, or reeds below.
    world.set_block(52, 63, 50, blocks::SAND);
    assert!(compute_placement_state(338, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(52, 64, 50)).is_none());
    world.set_block(53, 63, 50, blocks::WATER);
    assert_eq!(
        compute_placement_state(338, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(52, 64, 50))
            .unwrap()
            .primary
            .state,
        st(83, 0)
    );
    // Sapling/Flower succeed on grass/dirt/farmland, fail on stone.
    world.set_block(54, 63, 50, blocks::STONE);
    assert!(compute_placement_state(6, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(54, 64, 50)).is_none());
    world.set_block(54, 63, 50, blocks::GRASS);
    assert!(compute_placement_state(6, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(54, 64, 50)).is_some());
    assert!(compute_placement_state(37, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, BlockPos::new(54, 64, 50)).is_some());

    // 4. Flower pot (140): only Fern (31:2), NOT deadbush-tallgrass (31:0) or tallgrass (31:1).
    let pot_pos = BlockPos::new(60, 64, 60);
    assert_eq!(
        classify_block_interaction_with_damage(&world, pot_pos, st(140, 0), false, 31, 0),
        BlockInteraction::PlaceBlock
    );
    assert_eq!(
        classify_block_interaction_with_damage(&world, pot_pos, st(140, 0), false, 31, 1),
        BlockInteraction::PlaceBlock
    );
    assert_eq!(
        classify_block_interaction_with_damage(&world, pot_pos, st(140, 0), false, 31, 2),
        BlockInteraction::UseFlowerPot
    );

    // 5. Cake (92): not eaten client-side at full hunger or in Creative!
    let cake_pos = BlockPos::new(61, 64, 60);
    world.set_block(cake_pos.x, cake_pos.y, cake_pos.z, st(92, 0));
    assert!(!player_can_eat_cake(20, false));
    assert!(!player_can_eat_cake(10, true));
    assert!(player_can_eat_cake(19, false));
    let act_full = apply_block_interaction_with_player_state(
        &mut world,
        cake_pos,
        false,
        -1,
        0,
        0.0,
        player_can_eat_cake(20, false),
    );
    assert_eq!(act_full, BlockInteraction::EatCakeSlice);
    assert_eq!(world.get_block(cake_pos.x, cake_pos.y, cake_pos.z), st(92, 0));
    let act_hungry = apply_block_interaction_with_player_state(
        &mut world,
        cake_pos,
        false,
        -1,
        0,
        0.0,
        player_can_eat_cake(18, false),
    );
    assert_eq!(act_hungry, BlockInteraction::EatCakeSlice);
    assert_eq!(world.get_block(cake_pos.x, cake_pos.y, cake_pos.z), st(92, 1));
}

#[test]
fn end_portal_frame_eye_insertion_even_while_sneaking_and_3x3_ring_activation() {
    let mut world = ClientWorld::new();

    // Build a standard 12-frame 3x3 End Portal ring centered at (10, 64, 10):
    // Interior portal occupies x in 9..=11, z in 9..=11.
    // North edge (z=8, x=9..=11) faces South (meta=0).
    // South edge (z=12, x=9..=11) faces North (meta=2).
    // West edge (x=8, z=9..=11) faces East (meta=3).
    // East edge (x=12, z=9..=11) faces West (meta=1).
    let frames: [(i32, i32, u8); 12] = [
        (9, 8, 0),
        (10, 8, 0),
        (11, 8, 0),
        (9, 12, 2),
        (10, 12, 2),
        (11, 12, 2),
        (8, 9, 3),
        (8, 10, 3),
        (8, 11, 3),
        (12, 9, 1),
        (12, 10, 1),
        (12, 11, 1),
    ];
    for &(x, z, facing) in &frames {
        world.set_block(x, 64, z, st(120, facing));
    }

    // Non-eye items (stone=1, empty hand=-1) on empty frame -> PlaceBlock (not InsertEnderEye).
    let first_pos = BlockPos::new(9, 64, 8);
    assert_eq!(
        classify_block_interaction(&world, first_pos, st(120, 0), false, 1),
        BlockInteraction::PlaceBlock
    );
    assert_eq!(
        classify_block_interaction(&world, first_pos, st(120, 0), false, -1),
        BlockInteraction::PlaceBlock
    );

    // Insert Eye of Ender (381) into the first 11 frames — including while SNEAKING!
    for (idx, &(x, z, facing)) in frames[..11].iter().enumerate() {
        let p = BlockPos::new(x, 64, z);
        let sneaking = idx % 2 == 1;
        let action = apply_block_interaction(&mut world, p, sneaking, 381, 0.0);
        assert_eq!(
            action,
            BlockInteraction::InsertEnderEye,
            "frame {idx} at ({x}, 64, {z}) sneaking={sneaking}"
        );
        assert_eq!(world.get_block(x, 64, z), st(120, facing | 4));
    }

    // Clicking an already-filled frame with Eye of Ender -> Blocked (never throws eye or clears bit 4).
    assert_eq!(
        apply_block_interaction(&mut world, first_pos, false, 381, 0.0),
        BlockInteraction::Blocked
    );
    assert_eq!(
        apply_block_interaction(&mut world, first_pos, true, 381, 0.0),
        BlockInteraction::Blocked
    );
    assert_eq!(world.get_block(9, 64, 8), st(120, 0 | 4));

    // With 11/12 eyes inserted, interior must still be AIR!
    for z in 9..=11 {
        for x in 9..=11 {
            assert_eq!(world.get_block(x, 64, z), blocks::AIR);
        }
    }

    // Insert the 12th eye at (12, 64, 11) while sneaking -> completes 3x3 ring and fills all 9 End Portal blocks (119)!
    let last_pos = BlockPos::new(12, 64, 11);
    assert_eq!(
        apply_block_interaction(&mut world, last_pos, true, 381, 0.0),
        BlockInteraction::InsertEnderEye
    );
    assert_eq!(world.get_block(12, 64, 11), st(120, 1 | 4));

    for z in 9..=11 {
        for x in 9..=11 {
            assert_eq!(
                world.get_block(x, 64, z),
                st(119, 0),
                "expected End Portal (119) at ({x}, 64, {z})"
            );
        }
    }
    // Corners outside the 3x3 ring must remain untouched AIR.
    for &(cx, cz) in &[(8, 8), (12, 8), (8, 12), (12, 12)] {
        assert_eq!(world.get_block(cx, 64, cz), blocks::AIR);
    }

    // Music disc (2256) into empty Jukebox (84:0) while sneaking also runs `ItemRecord.onItemUse`!
    let juke = BlockPos::new(30, 64, 30);
    world.set_block(juke.x, juke.y, juke.z, st(84, 0));
    assert_eq!(
        classify_block_interaction(&world, juke, st(84, 0), true, 2256),
        BlockInteraction::UseJukebox
    );
}

// ------------------------------------------------------------------------
// 4. Rail Auto-Connection, Curves, Slopes & Straight-Only Powered Rails
// ------------------------------------------------------------------------

#[test]
fn rail_straight_ns_and_ew_auto_connect_and_rotate_neighbor() {
    let mut world = ClientWorld::new();
    for x in 0..=6 {
        for z in 0..=6 {
            world.set_block(x, 63, z, blocks::STONE);
        }
    }

    // First isolated rail defaults to NORTH_SOUTH (0) with no neighbor updates.
    let p0 = BlockPos::new(2, 64, 2);
    let r0 = compute_placement_state(66, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, p0).unwrap();
    assert_eq!(r0.primary.state, st(66, RAIL_NORTH_SOUTH));
    assert_eq!(r0.secondary, None);
    apply_placement(&mut world, &r0);

    // Placing a second rail to the EAST (x+1) must orient the new rail EAST_WEST (1)
    // AND automatically rotate the previously placed neighbor at p0 from NORTH_SOUTH (0) -> EAST_WEST (1)!
    let p1 = BlockPos::new(3, 64, 2);
    let r1 = compute_placement_state(66, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, p1).unwrap();
    assert_eq!(r1.primary.state, st(66, RAIL_EAST_WEST));
    assert_eq!(
        r1.secondary,
        Some(BlockPlacement {
            pos: p0,
            state: st(66, RAIL_EAST_WEST),
        })
    );
    apply_placement(&mut world, &r1);
    assert_eq!(world.get_block(p0.x, p0.y, p0.z), st(66, RAIL_EAST_WEST));
    assert_eq!(world.get_block(p1.x, p1.y, p1.z), st(66, RAIL_EAST_WEST));

    // Extending further EAST keeps EAST_WEST with no redundant neighbor mutation.
    let p2 = BlockPos::new(4, 64, 2);
    let r2 = compute_placement_state(66, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, p2).unwrap();
    assert_eq!(r2.primary.state, st(66, RAIL_EAST_WEST));
    assert_eq!(r2.secondary, None);
    apply_placement(&mut world, &r2);

    // Placing a N-S track independently stays NORTH_SOUTH (0).
    let q0 = BlockPos::new(0, 64, 0);
    let q1 = BlockPos::new(0, 64, 1);
    let rq0 = compute_placement_state(66, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, q0).unwrap();
    apply_placement(&mut world, &rq0);
    let rq1 = compute_placement_state(66, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, q1).unwrap();
    assert_eq!(rq1.primary.state, st(66, RAIL_NORTH_SOUTH));
    assert_eq!(rq1.secondary, None);
}

#[test]
fn rail_all_four_90_degree_curves_and_extension_bending() {
    // Test all 4 curves when placing the corner rail last between two perpendicular rails:
    // 6 = SOUTH_EAST (+Z, +X), 7 = SOUTH_WEST (+Z, -X), 8 = NORTH_WEST (-Z, -X), 9 = NORTH_EAST (-Z, +X)
    let cases: [((i32, i32), (i32, i32), u8); 4] = [
        ((0, 1), (1, 0), RAIL_SOUTH_EAST),
        ((0, 1), (-1, 0), RAIL_SOUTH_WEST),
        ((0, -1), (-1, 0), RAIL_NORTH_WEST),
        ((0, -1), (1, 0), RAIL_NORTH_EAST),
    ];

    for &((dx1, dz1), (dx2, dz2), expected_shape) in &cases {
        let mut world = ClientWorld::new();
        let center = BlockPos::new(10, 64, 10);
        let n1 = BlockPos::new(center.x + dx1, 64, center.z + dz1);
        let n2 = BlockPos::new(center.x + dx2, 64, center.z + dz2);
        world.set_block(n1.x, n1.y, n1.z, st(66, RAIL_NORTH_SOUTH));
        world.set_block(n2.x, n2.y, n2.z, st(66, RAIL_NORTH_SOUTH));

        let (shape, updates) = compute_rail_shape_and_neighbor_updates(
            |x, y, z| world.get_block(x, y, z),
            center,
            66,
        );
        assert_eq!(
            shape, expected_shape,
            "corner between ({dx1},{dz1}) and ({dx2},{dz2}) must curve to {expected_shape}"
        );
        // The E/W neighbor (n2) must also be rotated from N-S (0) -> E-W (1).
        assert!(
            updates.contains(&(n2, st(66, RAIL_EAST_WEST))),
            "expected E/W neighbor {n2:?} to rotate to EAST_WEST, got {updates:?}"
        );
    }

    // Also test bending an existing straight E-W track into a 90° curve by placing a rail to its south!
    let mut world = ClientWorld::new();
    for x in 0..=4 {
        for z in 0..=4 {
            world.set_block(x, 63, z, blocks::STONE);
        }
    }
    world.set_block(1, 64, 1, st(66, RAIL_EAST_WEST));
    world.set_block(2, 64, 1, st(66, RAIL_EAST_WEST));
    let turn_pos = BlockPos::new(2, 64, 2);
    let placed =
        compute_placement_state(66, 0, Face::Up, [0.5; 3], 0.0, 0.0, &world, turn_pos).unwrap();
    assert_eq!(placed.primary.state, st(66, RAIL_NORTH_SOUTH));
    assert_eq!(
        placed.secondary,
        Some(BlockPlacement {
            pos: BlockPos::new(2, 64, 1),
            state: st(66, RAIL_SOUTH_WEST),
        })
    );
}

#[test]
fn rail_all_four_ascending_slopes_both_placement_orders() {
    // 2 = ASCENDING_EAST (+X), 3 = ASCENDING_WEST (-X), 4 = ASCENDING_NORTH (-Z), 5 = ASCENDING_SOUTH (+Z)
    let slopes: [(Face, u8, u8); 4] = [
        (Face::East, RAIL_ASCENDING_EAST, RAIL_EAST_WEST),
        (Face::West, RAIL_ASCENDING_WEST, RAIL_EAST_WEST),
        (Face::North, RAIL_ASCENDING_NORTH, RAIL_NORTH_SOUTH),
        (Face::South, RAIL_ASCENDING_SOUTH, RAIL_NORTH_SOUTH),
    ];

    for &(dir, expected_slope, expected_top_flat) in &slopes {
        // Order A: high rail already exists at (low + dir + up); placing low rail makes IT ascend!
        let mut world_a = ClientWorld::new();
        let low = BlockPos::new(10, 64, 10);
        let high = offset_pos(offset_pos(low, dir), Face::Up);
        world_a.set_block(high.x, high.y, high.z, st(66, RAIL_NORTH_SOUTH));

        let (shape_a, updates_a) = compute_rail_shape_and_neighbor_updates(
            |x, y, z| world_a.get_block(x, y, z),
            low,
            66,
        );
        assert_eq!(shape_a, expected_slope, "Order A dir={dir:?}");
        if expected_top_flat != RAIL_NORTH_SOUTH {
            assert!(
                updates_a.contains(&(high, st(66, expected_top_flat))),
                "Order A dir={dir:?} should align top rail to {expected_top_flat}, got {updates_a:?}"
            );
        }

        // Order B: low rail already exists at `low`; placing high rail makes the LOWER neighbor ascend!
        let mut world_b = ClientWorld::new();
        world_b.set_block(low.x, low.y, low.z, st(66, RAIL_NORTH_SOUTH));

        let (shape_b, updates_b) = compute_rail_shape_and_neighbor_updates(
            |x, y, z| world_b.get_block(x, y, z),
            high,
            66,
        );
        assert_eq!(shape_b, expected_top_flat, "Order B dir={dir:?}");
        assert_eq!(
            updates_b,
            vec![(low, st(66, expected_slope))],
            "Order B dir={dir:?} should turn lower rail into slope {expected_slope}"
        );
    }
}

#[test]
fn powered_detector_activator_rails_never_curve_preserve_powered_bit_and_support_slopes() {
    for rail_id in [27u16, 28, 157] {
        let mut world = ClientWorld::new();
        let center = BlockPos::new(10, 64, 10);
        // Neighbors to South and East (would curve to SOUTH_EAST=6 on normal rail 66).
        world.set_block(10, 64, 11, st(66, RAIL_NORTH_SOUTH));
        world.set_block(11, 64, 10, st(66, RAIL_EAST_WEST));

        let (shape, _) = compute_rail_shape_and_neighbor_updates(
            |x, y, z| world.get_block(x, y, z),
            center,
            rail_id,
        );
        assert!(
            shape <= 5,
            "rail_id {rail_id} must NEVER produce curved shape 6..=9, got {shape}"
        );
        assert_eq!(shape, RAIL_EAST_WEST);

        // Ascending slope IS supported on powered/detector/activator rails!
        let mut slope_world = ClientWorld::new();
        slope_world.set_block(11, 65, 10, st(rail_id, RAIL_EAST_WEST));
        let (slope_shape, _) = compute_rail_shape_and_neighbor_updates(
            |x, y, z| slope_world.get_block(x, y, z),
            center,
            rail_id,
        );
        assert_eq!(slope_shape, RAIL_ASCENDING_EAST);
    }

    // Updating an already-powered neighbor rail (27 with meta 8 = powered N-S) to E-W
    // MUST preserve bit 0x08 (new meta = 8 | 1 = 9)!
    let mut world = ClientWorld::new();
    let existing_powered = BlockPos::new(10, 64, 10);
    world.set_block(10, 64, 10, st(27, 0x08 | RAIL_NORTH_SOUTH));
    let (new_shape, updates) = compute_rail_shape_and_neighbor_updates(
        |x, y, z| world.get_block(x, y, z),
        BlockPos::new(11, 64, 10),
        66,
    );
    assert_eq!(new_shape, RAIL_EAST_WEST);
    assert_eq!(
        updates,
        vec![(existing_powered, st(27, 0x08 | RAIL_EAST_WEST))]
    );
}

#[test]
fn rail_does_not_break_existing_two_connection_track() {
    // Existing completed N-S track at (10, 64, 9), (10, 64, 10), (10, 64, 11).
    // Placing a new rail at (11, 64, 10) must NOT steal/curve (10, 64, 10) because it
    // already has 2 valid connections (`BlockRailBase.Rail.func_150649_b`)!
    let mut world = ClientWorld::new();
    world.set_block(10, 64, 9, st(66, RAIL_NORTH_SOUTH));
    world.set_block(10, 64, 10, st(66, RAIL_NORTH_SOUTH));
    world.set_block(10, 64, 11, st(66, RAIL_NORTH_SOUTH));

    let (shape, updates) = compute_rail_shape_and_neighbor_updates(
        |x, y, z| world.get_block(x, y, z),
        BlockPos::new(11, 64, 10),
        66,
    );
    assert_eq!(shape, RAIL_NORTH_SOUTH);
    assert!(updates.is_empty(), "existing 2-connection track must stay untouched");
}

#[test]
fn wave1b_solid_top_surface_tripwire_aabb_and_two_neighbor_rail_updates() {
    // World.java:1694-1708 solid top surface parity
    assert!(has_solid_top_surface(st(52, 0)));  // Mob Spawner
    assert!(has_solid_top_surface(st(152, 0))); // Redstone Block
    assert!(has_solid_top_surface(st(165, 0))); // Slime Block
    assert!(has_solid_top_surface(st(166, 0))); // Barrier
    assert!(has_solid_top_surface(st(154, 0))); // Hopper
    assert!(has_solid_top_surface(st(78, 6)));  // 7-layer snow ONLY
    assert!(!has_solid_top_surface(st(78, 7))); // 8-layer snow is FALSE in 1.8.9!

    // Tripwire contact AABB for ATTACHED (0x04) vs SUSPENDED (0x02)
    let mut world = ClientWorld::new();
    // Grounded (!suspended): [0, 0.09375]
    world.set_block(2, 64, 2, st(132, 0x00));
    assert!(block_contact_effect(&world, Aabb::from_raw(2.2, 64.05, 2.2, 2.8, 65.0, 2.8), 0.0, false).triggers_tripwire());
    assert!(!block_contact_effect(&world, Aabb::from_raw(2.2, 64.12, 2.2, 2.8, 65.0, 2.8), 0.0, false).triggers_tripwire());
    // Suspended & unattached (0x02): [0, 0.5]
    world.set_block(4, 64, 2, st(132, 0x02));
    assert!(block_contact_effect(&world, Aabb::from_raw(4.2, 64.45, 2.2, 4.8, 65.0, 2.8), 0.0, false).triggers_tripwire());
    // Suspended & attached (0x06): [0.0625, 0.15625]
    world.set_block(6, 64, 2, st(132, 0x06));
    assert!(block_contact_effect(&world, Aabb::from_raw(6.2, 64.10, 2.2, 6.8, 65.0, 2.8), 0.0, false).triggers_tripwire());
    assert!(!block_contact_effect(&world, Aabb::from_raw(6.2, 64.20, 2.2, 6.8, 65.0, 2.8), 0.0, false).triggers_tripwire());
    assert!(!block_contact_effect(&world, Aabb::from_raw(6.2, 64.0, 2.2, 6.8, 64.05, 2.8), 0.0, false).triggers_tripwire());

    // Rail placement between two parallel N-S rails at (9, 64, 10) and (11, 64, 10) must update BOTH neighbors!
    for x in 8..=12 {
        world.set_block(x, 63, 10, blocks::STONE);
    }
    world.set_block(9, 64, 10, st(66, RAIL_NORTH_SOUTH));
    world.set_block(11, 64, 10, st(66, RAIL_NORTH_SOUTH));
    let plan = compute_placement_state(
        66,
        0,
        Face::Up,
        [0.5, 1.0, 0.5],
        0.0,
        0.0,
        &world,
        BlockPos::new(10, 64, 10),
    )
    .expect("rail placement");
    assert_eq!(plan.all_neighbor_updates().len(), 2, "must preserve both neighbor rail updates");
    apply_placement(&mut world, &plan);
    assert_eq!(world.get_block(9, 64, 10), st(66, RAIL_EAST_WEST));
    assert_eq!(world.get_block(10, 64, 10), st(66, RAIL_EAST_WEST));
    assert_eq!(world.get_block(11, 64, 10), st(66, RAIL_EAST_WEST));
}
