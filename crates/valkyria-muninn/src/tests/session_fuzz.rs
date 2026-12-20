use super::*;

#[test]
#[ignore = "Phase 7A-2: 2,000-frame live PlaySession + ClientWorld + RTX 5080 VkFast/wgpu fuzz torture"]
fn fuzz_live_session_and_renderer_torture() {
    use valkyria_core::BlockPos;
    use valkyria_entities::{
        EntityKind,
        living_state::{MetadataEntry, MetadataValue},
    };
    use valkyria_protocol::{ItemStack, LoginInfo, ProtocolClient};
    use valkyria_world::tile_entity_store::TileEntityData;

    struct Rng(u64);
    impl Rng {
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn usize(&mut self, max: usize) -> usize {
            (self.next_u64() as usize) % max
        }
        fn i32_range(&mut self, lo: i32, hi: i32) -> i32 {
            lo + ((self.next_u64() as i64).unsigned_abs() % ((hi - lo + 1) as u64)) as i32
        }
        fn f32_01(&mut self) -> f32 {
            ((self.next_u64() >> 40) as f32) * (1.0 / ((1u32 << 24) as f32))
        }
        fn bool_p(&mut self, num: u64, den: u64) -> bool {
            (self.next_u64() % den) < num
        }
    }

    let jar_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");
    set_active_biome_colormaps(Some(snapshot.biome_colormaps.clone()));

    let mut world = ClientWorld::generate_showcase(8); // 289 chunks
    let (client, _s2c, _c2s, _conn) = ProtocolClient::in_memory_pair();
    let info = LoginInfo {
        uuid: "00000000-0000-3000-8000-000000007a02".to_owned(),
        username: "FuzzRunner".to_owned(),
    };
    let mut session = GameSession::connect_with_client(
        "127.0.0.1",
        25565,
        client,
        info,
        Arc::clone(&snapshot.block_atlas),
        Arc::clone(&snapshot.item_atlas),
        Arc::clone(&snapshot.block_icon_atlas),
    )
    .expect("in-memory session");
    session.on_resources_reloaded(&snapshot);
    session.spawned = true;
    session.self_entity_id = 1;
    session.physics.pos_x = 8.0;
    session.physics.pos_y = 67.0;
    session.physics.pos_z = 8.0;
    session.physics.prev_pos_x = 8.0;
    session.physics.prev_pos_y = 67.0;
    session.physics.prev_pos_z = 8.0;
    session.gamemode = 1;

    let make_stack = |item_id: i16, count: u8, damage: i16, enchanted: bool| {
        let nbt = if enchanted {
            let mut ench_tag = valkyria_nbt::NbtCompound::new();
            ench_tag.insert("id", valkyria_nbt::NbtTag::Short(0));
            ench_tag.insert("lvl", valkyria_nbt::NbtTag::Short(4));
            let mut root = valkyria_nbt::NbtCompound::new();
            root.insert(
                "ench",
                valkyria_nbt::NbtTag::List(vec![valkyria_nbt::NbtTag::Compound(ench_tag)]),
            );
            Some(root)
        } else {
            None
        };
        ItemStack {
            item_id,
            count,
            damage,
            nbt,
        }
    };

    // Equip local player hotbar + armor for Inventory PaperDoll & 3rd-person checks.
    session.inventory.slots[5] = Some(make_stack(310, 1, 0, true));
    session.inventory.slots[6] = Some(make_stack(311, 1, 0, false));
    session.inventory.slots[7] = Some(make_stack(312, 1, 0, true));
    session.inventory.slots[8] = Some(make_stack(313, 1, 0, false));
    session.inventory.slots[36] = Some(make_stack(276, 1, 0, true));
    session.inventory.slots[37] = Some(make_stack(261, 1, 0, false));
    session.inventory.slots[38] = Some(make_stack(346, 1, 0, false));
    session.inventory.slots[39] = Some(make_stack(46, 64, 0, false));
    session.inventory.slots[40] = Some(make_stack(358, 1, 0, false));

    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut renderer = valkyria_render::HeadlessRenderer::new(640, 360, resources);
    renderer.set_fixed_time_ms(Some(0));
    renderer.mesh_and_upload_world(&world, valkyria_render::mesher::MesherOptions::default());

    let mob_ids: &[u8] = &[
        50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 90, 91, 92,
        93, 94, 95, 96, 97, 98, 99, 100, 101, 120,
    ];
    let block_item_ids: &[i16] = &[1, 2, 3, 4, 5, 12, 17, 20, 41, 46, 54, 89, 130];
    let flat_item_ids: &[i16] = &[261, 263, 264, 265, 276, 346, 368, 373, 384, 358];
    let non_living_objs: &[u8] = &[1, 10, 50, 60, 63, 65, 70, 73, 90];

    let mut rng = Rng(0x5E55_10AF_F00D_7A02);
    let mut next_ent_id = 100i32;
    let mut active_ids: Vec<i32> = Vec::with_capacity(512);

    let spawn_random_entity = |rng: &mut Rng,
                               next_id: &mut i32,
                               session: &mut GameSession,
                               active_ids: &mut Vec<i32>| {
        let id = *next_id;
        *next_id += 1;
        let gx = 8.0 + (rng.f32_01() - 0.5) as f64 * 28.0;
        let gy = 65.5 + (rng.f32_01() as f64) * 5.0;
        let gz = 14.0 + (rng.f32_01() - 0.5) as f64 * 26.0;
        let fx = (gx * 32.0) as i32;
        let fy = (gy * 32.0) as i32;
        let fz = (gz * 32.0) as i32;
        let yaw = rng.i32_range(-128, 127) as i8;
        let pitch = rng.i32_range(-64, 64) as i8;

        match rng.usize(10) {
            0..=1 => {
                // Remote Player with varied armor, skulls, held items, sneaking, Dinnerbone
                let mut uuid = [0u8; 16];
                uuid[0] = (id & 0xFF) as u8;
                uuid[1] = ((id >> 8) & 0xFF) as u8;
                uuid[15] = 0x7A;
                let name = if rng.bool_p(1, 12) {
                    "Dinnerbone".to_owned()
                } else {
                    format!("FuzzP{id}")
                };
                let ent = session
                    .entities
                    .spawn_player(id, uuid, name, fx, fy, fz, yaw, pitch);
                ent.sneaking = rng.bool_p(1, 5);
                ent.invisible = rng.bool_p(1, 14);
                let helm = match rng.usize(5) {
                    0 => Some(make_stack(310, 1, 0, rng.bool_p(1, 2))),
                    1 => Some(make_stack(298, 1, 0, false)),
                    2 => Some(make_stack(397, 1, rng.i32_range(0, 4) as i16, false)),
                    3 => Some(make_stack(306, 1, 0, true)),
                    _ => None,
                };
                session.extended_entities.set_equipment(id, 4, helm);
                if rng.bool_p(2, 3) {
                    session.extended_entities.set_equipment(
                        id,
                        3,
                        Some(make_stack(311, 1, 0, rng.bool_p(1, 2))),
                    );
                    session.extended_entities.set_equipment(
                        id,
                        2,
                        Some(make_stack(312, 1, 0, rng.bool_p(1, 3))),
                    );
                    session.extended_entities.set_equipment(
                        id,
                        1,
                        Some(make_stack(313, 1, 0, rng.bool_p(1, 2))),
                    );
                }
                let held = match rng.usize(5) {
                    0 => Some(make_stack(276, 1, 0, rng.bool_p(1, 2))),
                    1 => Some(make_stack(261, 1, 0, false)),
                    2 => Some(make_stack(346, 1, 0, false)),
                    3 => Some(make_stack(46, 1, 0, false)),
                    _ => None,
                };
                session.extended_entities.set_equipment(id, 0, held);
            }
            2..=4 => {
                // All vanilla 1.8.9 mob types with baby/color/jeb_/hurt/death variants
                let mob_id = mob_ids[rng.usize(mob_ids.len())];
                let ent = session
                    .entities
                    .spawn_mob(id, mob_id, fx, fy, fz, yaw, pitch, yaw, 0, 0, 0);
                if rng.bool_p(1, 16) {
                    ent.custom_name = Some("jeb_".to_owned());
                    ent.custom_name_visible = true;
                } else if rng.bool_p(1, 16) {
                    ent.custom_name = Some("Dinnerbone".to_owned());
                }
                if rng.bool_p(1, 8) {
                    ent.hurt_time = rng.i32_range(1, 10) as u8;
                }
                if rng.bool_p(1, 20) {
                    ent.burning = true;
                    ent.swing_progress = rng.f32_01();
                }
                let mut meta = Vec::new();
                if rng.bool_p(1, 4) {
                    meta.push(MetadataEntry {
                        index: 12,
                        value: MetadataValue::Byte(1),
                    });
                }
                if mob_id == 91 {
                    // Sheep dye color + sheared bit
                    let byte = (rng.usize(16) as u8) | if rng.bool_p(1, 4) { 16 } else { 0 };
                    meta.push(MetadataEntry {
                        index: 16,
                        value: MetadataValue::Byte(byte as i8),
                    });
                } else if mob_id == 55 || mob_id == 62 {
                    // Slime / Magma Cube size 1..=4
                    meta.push(MetadataEntry {
                        index: 16,
                        value: MetadataValue::Byte(rng.i32_range(1, 4) as i8),
                    });
                }
                if !meta.is_empty() {
                    session.extended_entities.apply_metadata_with_kind(
                        id,
                        &EntityKind::Mob(mob_id),
                        &meta,
                    );
                }
            }
            5..=6 => {
                // Dropped 3D blocks + flat extruded items + enchanted stacks
                session
                    .entities
                    .spawn_object(id, 2, fx, fy, fz, 0, 0, 0, 0, 0);
                let stack = if rng.bool_p(3, 5) {
                    make_stack(
                        block_item_ids[rng.usize(block_item_ids.len())],
                        rng.i32_range(1, 64) as u8,
                        0,
                        rng.bool_p(1, 6),
                    )
                } else {
                    make_stack(
                        flat_item_ids[rng.usize(flat_item_ids.len())],
                        rng.i32_range(1, 32) as u8,
                        0,
                        rng.bool_p(1, 4),
                    )
                };
                session.extended_entities.apply_metadata_with_kind(
                    id,
                    &EntityKind::Item,
                    &[MetadataEntry {
                        index: 10,
                        value: MetadataValue::ItemStack(Some(stack)),
                    }],
                );
            }
            7 => {
                // ArmorStand: hologram or posed visible stand with skull + armor
                let ent =
                    session
                        .entities
                        .spawn_object(id, 78, fx, fy, fz, yaw, 0, 0, 0, 0);
                if rng.bool_p(1, 2) {
                    ent.invisible = true;
                    ent.custom_name = Some(format!("§b§lFuzz§e#{id}"));
                    ent.custom_name_visible = true;
                } else {
                    let flags = (rng.usize(16) as i8) & 0x0F;
                    session.extended_entities.apply_metadata_with_kind(
                        id,
                        &EntityKind::Object(78),
                        &[MetadataEntry {
                            index: 10,
                            value: MetadataValue::Byte(flags),
                        }],
                    );
                    session.extended_entities.set_equipment(
                        id,
                        4,
                        Some(make_stack(397, 1, 3, false)),
                    );
                    session.extended_entities.set_equipment(
                        id,
                        3,
                        Some(make_stack(311, 1, 0, rng.bool_p(1, 2))),
                    );
                }
            }
            8 => {
                // ItemFrame with maps, flat items, blocks, 8 rotations
                let facing = rng.i32_range(0, 3);
                session.entities.spawn_object_with_data(
                    id, 71, fx, fy, fz, 0, 0, facing, 0, 0, 0,
                );
                let frame_item = match rng.usize(4) {
                    0 => Some(make_stack(358, 1, (id % 8) as i16, false)),
                    1 => Some(make_stack(276, 1, 0, rng.bool_p(1, 2))),
                    2 => Some(make_stack(46, 1, 0, false)),
                    _ => None,
                };
                session.extended_entities.apply_metadata_with_kind(
                    id,
                    &EntityKind::Object(71),
                    &[
                        MetadataEntry {
                            index: 8,
                            value: MetadataValue::ItemStack(frame_item),
                        },
                        MetadataEntry {
                            index: 9,
                            value: MetadataValue::Byte(rng.i32_range(0, 7) as i8),
                        },
                    ],
                );
            }
            _ => {
                // Non-living objects, XP orbs, paintings, lightning
                match rng.usize(4) {
                    0 => {
                        let obj = non_living_objs[rng.usize(non_living_objs.len())];
                        let data = if obj == 70 { 12 } else { 0 };
                        session.entities.spawn_object_with_data(
                            id, obj, fx, fy, fz, yaw, pitch, data, 0, 0, 0,
                        );
                    }
                    1 => {
                        session.entities.spawn_xp_orb(id, fx, fy, fz);
                    }
                    2 => {
                        session.entities.spawn_painting(
                            id,
                            "Kebab".to_owned(),
                            gx as i32,
                            gy as i32,
                            gz as i32,
                            rng.usize(4) as u8,
                        );
                    }
                    _ => {
                        session.entities.spawn_lightning(id, fx, fy, fz);
                    }
                }
            }
        }
        active_ids.push(id);
    };

    // Pre-populate 240 mixed entities so frame 0 is already rich.
    for _ in 0..240 {
        spawn_random_entity(&mut rng, &mut next_ent_id, &mut session, &mut active_ids);
    }

    let check_finite_4 = |a: [f32; 4], label: &str, frame: usize| {
        assert!(
            a.iter().all(|v| v.is_finite()),
            "NaN/Inf in {label} at fuzz frame {frame}: {a:?}"
        );
    };
    let check_finite_3 = |a: [f32; 3], label: &str, frame: usize| {
        assert!(
            a.iter().all(|v| v.is_finite()),
            "NaN/Inf in {label} at fuzz frame {frame}: {a:?}"
        );
    };

    let mut input = FrameInput::default();
    input.display_width = 640;
    input.display_height = 360;
    input.camera_right = [1.0, 0.0, 0.0];
    input.camera_up = [0.0, 1.0, 0.0];
    let mut state = SessionInputState::default();
    let kb = LiveKeyBindings::default();
    let mut extras = valkyria_render::FrameExtras::default();

    let t_start = Instant::now();
    let mut total_world_mutations = 0usize;
    let mut total_entity_spawns = 240usize;
    let mut total_entity_destroys = 0usize;
    let mut parity_checks = 0usize;
    let mut max_parity_mse = 0.0f64;

    const TOTAL_FRAMES: usize = 2000;
    for frame in 0..TOTAL_FRAMES {
        // 1. Entity churn: spawn, move/teleport, tick, destroy
        if active_ids.len() < 400 && rng.bool_p(3, 4) {
            let n = rng.usize(4) + 1;
            for _ in 0..n {
                spawn_random_entity(&mut rng, &mut next_ent_id, &mut session, &mut active_ids);
                total_entity_spawns += 1;
            }
        }
        if active_ids.len() > 160 && rng.bool_p(1, 2) {
            let del_n = rng.usize(5) + 1;
            let mut to_del = Vec::with_capacity(del_n);
            for _ in 0..del_n {
                if !active_ids.is_empty() {
                    let idx = rng.usize(active_ids.len());
                    to_del.push(active_ids.swap_remove(idx));
                }
            }
            session.entities.destroy_entities(&to_del);
            session.extended_entities.destroy_entities(&to_del);
            total_entity_destroys += to_del.len();
        }
        for _ in 0..8 {
            if !active_ids.is_empty() {
                let id = active_ids[rng.usize(active_ids.len())];
                match rng.usize(3) {
                    0 => {
                        session.entities.apply_rel_move(
                            id,
                            rng.i32_range(-16, 16) as i8,
                            rng.i32_range(-8, 8) as i8,
                            rng.i32_range(-16, 16) as i8,
                            true,
                        );
                    }
                    1 => {
                        session.entities.apply_look(
                            id,
                            rng.i32_range(-128, 127) as i8,
                            rng.i32_range(-64, 64) as i8,
                            true,
                        );
                        session
                            .entities
                            .apply_head_look(id, rng.i32_range(-128, 127) as i8);
                    }
                    _ => {
                        let gx = 8.0 + (rng.f32_01() - 0.5) as f64 * 24.0;
                        let gy = 65.5 + (rng.f32_01() as f64) * 4.0;
                        let gz = 14.0 + (rng.f32_01() - 0.5) as f64 * 24.0;
                        session.entities.apply_teleport(
                            id,
                            (gx * 32.0) as i32,
                            (gy * 32.0) as i32,
                            (gz * 32.0) as i32,
                            rng.i32_range(-128, 127) as i8,
                            rng.i32_range(-64, 64) as i8,
                            true,
                        );
                    }
                }
            }
        }
        if frame % 3 == 0 {
            session.entities.tick_all();
        }

        // 2. Live world block + TileEntity churn & incremental chunk remesh
        if frame % 25 == 0 {
            for _ in 0..6 {
                let bx = rng.i32_range(2, 14);
                let by = rng.i32_range(65, 68);
                let bz = rng.i32_range(12, 22);
                let bp = BlockPos::new(bx, by, bz);
                match rng.usize(9) {
                    0 => {
                        world.apply_block_change(bx, by, bz, 0);
                        session.tile_entities.remove(bp);
                    }
                    1 => {
                        world.apply_block_change(bx, by, bz, 1 << 4);
                        session.tile_entities.remove(bp);
                    }
                    2 => {
                        world.apply_block_change(bx, by, bz, (9 << 4) | 0); // water
                        session.tile_entities.remove(bp);
                    }
                    3 => {
                        world.apply_block_change(bx, by, bz, (50 << 4) | 5); // torch
                        session.tile_entities.remove(bp);
                    }
                    4 => {
                        world.apply_block_change(bx, by, bz, (54 << 4) | 2); // chest
                        session
                            .tile_entities
                            .insert(bp, TileEntityData::from_block_id(54).unwrap());
                    }
                    5 => {
                        world.apply_block_change(bx, by, bz, (63 << 4) | (rng.usize(16) as u16));
                        session.tile_entities.insert(
                            bp,
                            TileEntityData::Sign {
                                lines: [
                                    format!("Fuzz {frame}"),
                                    "Line 2".to_owned(),
                                    "§aGreen".to_owned(),
                                    "1.8.9".to_owned(),
                                ],
                            },
                        );
                    }
                    6 => {
                        world.apply_block_change(bx, by, bz, (144 << 4) | 1);
                        session.tile_entities.insert(
                            bp,
                            TileEntityData::Skull {
                                skull_type: rng.usize(5) as u8,
                                rotation: rng.usize(16) as u8,
                                owner_name: None,
                                owner_id: None,
                                owner_textures_b64: None,
                            },
                        );
                    }
                    7 => {
                        world.apply_block_change(bx, by, bz, (176 << 4) | (rng.usize(16) as u16));
                        session.tile_entities.insert(
                            bp,
                            TileEntityData::Banner {
                                base_color: rng.usize(16) as u8,
                                patterns: vec![("bs".to_owned(), 15), ("ts".to_owned(), 4)],
                            },
                        );
                    }
                    _ => {
                        world.apply_block_change(bx, by, bz, 116 << 4); // enchanting table
                        session
                            .tile_entities
                            .insert(bp, TileEntityData::from_block_id(116).unwrap());
                    }
                }
                total_world_mutations += 1;
            }
            let _ = renderer.sync_world_chunks(
                &mut world,
                valkyria_render::mesher::MesherOptions::default(),
            );
        }

        // 3. Particles + UI / Screen / Camera / Perspective / Gamemode fuzzing
        if frame % 10 == 0 {
            session.particles.spawn_block_break(
                [8.0 + (rng.f32_01() - 0.5) * 6.0, 67.0, 14.0],
                [0.0, 0.0, 1.0 / 16.0, 1.0 / 16.0],
                [1.0, 1.0, 1.0],
            );
        }
        if frame % 17 == 0 {
            session.f3_debug_open = rng.bool_p(1, 3);
            session.camera_fx.third_person_mode = rng.usize(3) as u8;
            session.ui_toggles.hide_gui = rng.bool_p(1, 8);
            input.tab_down = rng.bool_p(1, 5);
            session.gamemode = match rng.usize(3) {
                0 => 0,
                1 => 1,
                _ => 3,
            };
            session.set_screen(match rng.usize(6) {
                0 => SessionScreen::Inventory,
                1 => SessionScreen::from_container(valkyria_inventory::OpenContainer::new(
                    1, "minecraft:chest", "Fuzz Chest", 27,
                )),
                2 => SessionScreen::ChatInput,
                3 => SessionScreen::PauseMenu,
                _ => SessionScreen::None,
            });
            session.inventory.selected_hotbar = rng.usize(5) as u8;
        }

        let yaw_deg = ((frame as f32) * 3.7) % 360.0;
        let pitch_deg = ((frame as f32) * 0.13).sin() * 65.0;
        let (yr, pr) = valkyria_render::mc_yaw_pitch_to_camera(yaw_deg, pitch_deg);
        let cam_x = 8.0 + ((frame as f64) * 0.03).sin() * 3.0;
        let cam_z = 8.0 + ((frame as f64) * 0.03).cos() * 3.0;
        session.physics.pos_x = cam_x;
        session.physics.pos_z = cam_z;
        let cam = CameraState {
            pos: [cam_x, 68.62, cam_z],
            yaw_rad: yr,
            pitch_rad: pr,
        };
        input.yaw_rad = yr;
        input.pitch_rad = pr;
        input.mouse_x_px = rng.f32_01() * 640.0;
        input.mouse_y_px = rng.f32_01() * 360.0;

        // 4. Run full GameSession frame extraction
        extras.clear_for_reuse();
        session.update_with_app_state_into(
            &mut world, &cam, &input, 0.016, 1000.0, &mut state, &kb, false, false, false, 16,
            true, &mut extras,
        );

        // 5. Strict NaN/Inf validation on ALL emitted GPU geometry & instances
        for b in extras
            .gpu_entity_boxes
            .iter()
            .chain(extras.gpu_entity_glint_boxes.iter())
            .chain(extras.gpu_entity_translucent_boxes.iter())
        {
            check_finite_4(b.row0, "gpu_entity_box.row0", frame);
            check_finite_4(b.row1, "gpu_entity_box.row1", frame);
            check_finite_4(b.row2, "gpu_entity_box.row2", frame);
        }
        for d in extras
            .gpu_dropped_blocks
            .iter()
            .chain(extras.gpu_dropped_block_glint.iter())
        {
            check_finite_4(d.pos_rot, "gpu_dropped_block.pos_rot", frame);
            assert!(
                d.scale.is_finite(),
                "NaN/Inf in gpu_dropped_block.scale at frame {frame}"
            );
        }
        for e in &extras.gpu_extruded_instances {
            check_finite_4(e.col0_tx, "gpu_extruded.col0_tx", frame);
            check_finite_4(e.col1_ty, "gpu_extruded.col1_ty", frame);
            check_finite_4(e.col2_tz, "gpu_extruded.col2_tz", frame);
            check_finite_4(e.base_color, "gpu_extruded.base_color", frame);
            check_finite_4(e.overlay_color, "gpu_extruded.overlay_color", frame);
            check_finite_4(e.light_meta, "gpu_extruded.light_meta", frame);
        }
        for batch in &extras.lit_entity_batches {
            for v in &batch.verts {
                check_finite_3(v.pos, "lit_entity.pos", frame);
                check_finite_3(v.normal, "lit_entity.normal", frame);
            }
        }
        for v in extras
            .shadow_verts
            .iter()
            .chain(extras.particle_verts.iter())
            .chain(extras.particle_sheet_verts.iter())
        {
            check_finite_3(v.pos, "particle/shadow.pos", frame);
        }
        if let Some(ref gp) = extras.gpu_particles {
            for inst in gp.instances.iter() {
                check_finite_4(inst.prev_pos_scale0, "gpu_particle.prev_pos_scale0", frame);
                check_finite_4(inst.pos_scale1, "gpu_particle.pos_scale1", frame);
                check_finite_4(inst.uv_rect, "gpu_particle.uv_rect", frame);
                check_finite_4(inst.color0, "gpu_particle.color0", frame);
            }
        }
        for v in &extras.first_person_verts {
            check_finite_3(v.pos, "first_person.pos", frame);
        }

        // 6. Execute live RTX 5080 VkFast pass every frame + periodic wgpu parity readback
        let lm = Some(session.current_lightmap_params());
        if frame % 200 == 199 {
            let (_s1, rgba_wgpu) = renderer
                .render_rgba(cam.pos, yaw_deg, pitch_deg, 70.0, &extras, lm, [0.5, 0.9], &[])
                .expect("wgpu render_rgba");
            let (_s2, rgba_vk) = renderer
                .render_vk_fast_rgba(
                    cam.pos, yaw_deg, pitch_deg, 70.0, &extras, lm, [0.5, 0.9], &[],
                )
                .expect("vk_fast render_rgba");
            assert_eq!(rgba_wgpu.len(), rgba_vk.len());
            let inv = valkyria_render::analyze_frame_invariants(&rgba_vk, 640, 360);
            assert!(
                inv.black_pixel_ratio < 0.995,
                "All-black VkFast frame at fuzz frame {frame}: {inv:?}"
            );
            let mut sq_sum = 0.0f64;
            for (a, b) in rgba_wgpu.iter().zip(rgba_vk.iter()) {
                let diff = f64::from(*a) - f64::from(*b);
                sq_sum += diff * diff;
            }
            let mse = sq_sum / (rgba_wgpu.len() as f64);
            if mse > max_parity_mse {
                max_parity_mse = mse;
            }
            assert!(
                mse < 5.0,
                "wgpu vs VkFast divergence at fuzz frame {frame} (screen={:?}, f3={}, tp={}): mse={mse:.4}",
                session.screen(),
                session.f3_debug_open,
                session.camera_fx.third_person_mode
            );
            parity_checks += 1;
        } else {
            let _ = renderer.render_vk_fast_bench(
                cam.pos, yaw_deg, pitch_deg, 70.0, &extras, lm, [0.5, 0.9], &[],
            );
        }
    }
    renderer.wait_vk_idle();
    let elapsed = t_start.elapsed().as_secs_f64();
    eprintln!(
        "FUZZ_7A2_PASS: {TOTAL_FRAMES} live frames in {elapsed:.2}s ({:.0} FPS) | spawns={total_entity_spawns} destroys={total_entity_destroys} world_muts={total_world_mutations} | parity_checks={parity_checks} max_mse={max_parity_mse:.6}",
        (TOTAL_FRAMES as f64) / elapsed.max(1e-6),
    );
}
