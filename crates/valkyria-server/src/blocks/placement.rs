use std::collections::HashMap;

use valkyria_core::{BlockPos, Face};
use valkyria_entities::entity::painting_motive_pixels;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};
use valkyria_region::anvil_writer::item_stack_from_nbt;

use super::fluids::wash_away_block_for_fluid;
use crate::*;

/// Compute exact vanilla 1.8.9 metadata for block items (`1..=255`), delegated to the canonical
/// implementation in `valkyria-world`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn compute_block_placement_meta(
    block_id: u16,
    item_damage: i16,
    face: i8,
    hit_y: f32,
    target: BlockPos,
    px: f64,
    py: f64,
    pz: f64,
    eye_height: f64,
    yaw: f32,
) -> Option<u16> {
    valkyria_world::interactions::placement::compute_basic_block_placement_meta(
        block_id,
        item_damage,
        face,
        hit_y,
        target,
        px,
        py,
        pz,
        eye_height,
        yaw,
    )
}

/// Returns `true` if `bid` is any vanilla 1.8.9 rail block (delegated to `valkyria-world`).
#[inline]
pub(crate) fn is_rail_block_id(block_id: u16) -> bool {
    valkyria_world::is_rail_block_id(block_id)
}

/// Vanilla 1.8.9 `BlockRailBase.Rail.place` shape resolver for `origin` and its adjacent rails,
/// delegated directly to `valkyria_world::interactions::compute_rail_shape_and_neighbor_updates_with_power`.
/// Computes flat (`0` N-S, `1` E-W), ascending slopes (`2..=5`), and curves (`6..=9` for normal rail `66`),
/// preserving the power bit `0x08` on `27 | 28 | 157`, and broadcasts `S23` for every updated rail.
pub(crate) fn update_rail_placement_in_dim(
    dimension: i32,
    origin: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let cur = world.get_block_in_dim(dimension, origin);
    let block_id = cur >> 4;
    if !is_rail_block_id(block_id) {
        return;
    }
    let is_powered = block_is_powered_in_dim(dimension, origin, world);

    // Ensure all chunks within ±2 blocks horizontally are loaded for the read-only lookup closure.
    let min_cx = (origin.x - 2).div_euclid(16);
    let max_cx = (origin.x + 2).div_euclid(16);
    let min_cz = (origin.z - 2).div_euclid(16);
    let max_cz = (origin.z + 2).div_euclid(16);
    for cx in min_cx..=max_cx {
        for cz in min_cz..=max_cz {
            let _ = world.get_or_generate_chunk_in_dim(dimension, cx, cz);
        }
    }

    let (shape, neighbor_updates) =
        valkyria_world::interactions::compute_rail_shape_and_neighbor_updates_with_power(
            |x, y, z| get_loaded_block_in_dim(world, dimension, x, y, z),
            origin,
            block_id,
            is_powered,
        );

    let power_bit = if block_id == 66 { 0 } else { cur & 0x08 };
    let new_state = (block_id << 4) | power_bit | u16::from(shape & 0x0F);
    if new_state != cur {
        world.set_block_in_dim(dimension, origin, new_state);
        broadcast_dim(players, dimension, &pkt_block_change(origin, new_state));
    }
    for (npos, nstate) in neighbor_updates {
        if world.get_block_in_dim(dimension, npos) != nstate {
            world.set_block_in_dim(dimension, npos, nstate);
            broadcast_dim(players, dimension, &pkt_block_change(npos, nstate));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_block_placement(
    conn_id: u64,
    pos: BlockPos,
    face: i8,
    packet_item: Option<ItemStack>,
    cursor_x: u8,
    cursor_y: u8,
    cursor_z: u8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let hit_x = f32::from(cursor_x) / 16.0;
    let hit_y = f32::from(cursor_y) / 16.0;
    let hit_z = f32::from(cursor_z) / 16.0;
    let _ = (hit_x, hit_z);

    let (gamemode, is_sneaking, px, py, pz, eye_height, yaw, held_slot_idx, effective_item) = {
        let Some(p) = players.get(&conn_id) else {
            return;
        };
        let slot_idx = 36 + (p.held_slot as usize).min(8);
        // Server-authoritative held item; only fall back to packet_item if empty in Creative.
        let server_item = p.held_item().cloned();
        let item = match server_item {
            Some(s) => Some(s),
            None if p.gamemode == 1 => packet_item,
            None => None,
        };
        (
            p.gamemode,
            p.is_sneaking,
            p.x,
            p.y,
            p.z,
            p.eye_height(),
            p.yaw,
            slot_idx,
            item,
        )
    };

    // 1. Handle face == -1 (0xFF on wire): use item in air (throwables, buckets, bow, food).
    //    Spectators cannot use items in air (`ItemInWorldManager.java:235`).
    if face == -1 {
        if gamemode != 3
            && let Some(ref item) = effective_item
        {
            handle_use_item_in_air(conn_id, held_slot_idx, item, world, players, next_entity_id);
        }
        return;
    }

    if !(0..=5).contains(&face) {
        return;
    }
    let Some(face_enum) = Face::ALL.get(face as usize).copied() else {
        return;
    };
    let dimension = players.get(&conn_id).map(|p| p.dimension).unwrap_or(0);
    let [dx, dy, dz] = face_enum.normal();
    let offset_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);

    // Exact vanilla `NetHandlerPlayServer.processPlayerBlockPlacement` (`NetHandlerPlayServer.java:493-516`):
    // Check build height (`pos.y < 255 || (face != UP && pos.y < 256)`) and resync `pos` + `offset_pos`!
    if pos.y >= 256 || (pos.y >= 255 && face == 1) {
        if let Some(p) = players.get(&conn_id) {
            p.send(pkt_chat(
                r#"{"translate":"build.tooHigh","with":["256"],"color":"red"}"#,
                1,
            ));
            p.send(pkt_block_change(pos, world.get_block_in_dim(dimension, pos)));
            if (0..256).contains(&offset_pos.y) {
                p.send(pkt_block_change(
                    offset_pos,
                    world.get_block_in_dim(dimension, offset_pos),
                ));
            }
        }
        return;
    }

    // Reach check: squared distance to block center must be < 64.0 (`NetHandlerPlayServer.java:495`).
    let ddx = (f64::from(pos.x) + 0.5) - px;
    let ddy = (f64::from(pos.y) + 0.5) - py;
    let ddz = (f64::from(pos.z) + 0.5) - pz;
    if ddx * ddx + ddy * ddy + ddz * ddz >= 64.0 {
        return;
    }

    // WorldBorder containment check (`NetHandlerPlayServer.java:497`).
    if !world.world_border.contains_block_in_dim(dimension, pos) {
        if let Some(p) = players.get(&conn_id) {
            p.send(pkt_block_change(pos, world.get_block_in_dim(dimension, pos)));
            if (0..256).contains(&offset_pos.y) {
                p.send(pkt_block_change(
                    offset_pos,
                    world.get_block_in_dim(dimension, offset_pos),
                ));
            }
        }
        return;
    }

    let clicked_state = world.get_block_in_dim(dimension, pos);
    let clicked_id = clicked_state >> 4;
    let clicked_meta = clicked_state & 0x0F;

    // Exact vanilla `ItemInWorldManager.activateBlockOrUseItem` (`ItemInWorldManager.java:266-285`):
    // Spectators (`gamemode == 3`) CAN peek `IInventory` / `ILockableContainer` tile entities read-only!
    if gamemode == 3 {
        if matches!(clicked_id, 54 | 146 | 61 | 62 | 23 | 158 | 154 | 117 | 138) {
            open_container_for_player_with_eid(
                conn_id,
                pos,
                clicked_id,
                world,
                players,
                Some(next_entity_id),
            );
        }
        return;
    }

    // 2. Interactive Blocks + Sneak Bypass BEFORE placement (ItemInWorldManager.java:286-291).
    if (!is_sneaking || effective_item.is_none())
        && try_activate_block(conn_id, pos, world, players, next_entity_id)
    {
        return;
    }

    let Some(item) = effective_item else {
        return;
    };

    // Adventure (2) can ONLY place blocks / use placement items when `CanPlaceOn` NBT matches `clicked_id`!
    if gamemode == 2 && !item.can_place_on_block(clicked_id) {
        resync_placement_reject(conn_id, offset_pos, held_slot_idx, world, players);
        return;
    }

    // 2b. End Portal Frame (120) + Eye of Ender (381): insert eye (`meta |= 4`) & complete 3x3 ring!
    // Exact 1-to-1 port of `ItemEnderEye.onItemUse` (`ItemEnderEye.java:22-105`).
    if item.item_id == 381 && clicked_id == 120 && (clicked_meta & 4) == 0 {
        let filled_state = (120 << 4) | (clicked_meta | 4);
        world.set_block_in_dim(dimension, pos, filled_state);
        broadcast_dim(players, dimension, &pkt_block_change(pos, filled_state));
        update_comparators_around_in_dim(dimension, pos, world, players);
        if let Some(p) = players.get_mut(&conn_id) {
            *p.stats_use_item.entry(381).or_insert(0) += 1;
        }
        consume_held_item_in_survival(conn_id, held_slot_idx, players);
        for _ in 0..16 {
            let sx = f64::from(pos.x) + (5.0 + world.rng.next_double() * 6.0) / 16.0;
            let sy = f64::from(pos.y) + 0.8125;
            let sz = f64::from(pos.z) + (5.0 + world.rng.next_double() * 6.0) / 16.0;
            broadcast_dim(
                players,
                dimension,
                &pkt_particles(11, false, sx as f32, sy as f32, sz as f32, 0.0, 0.0, 0.0, 0.0, 1, &[]),
            );
        }
        try_complete_end_portal(dimension, pos, (clicked_meta & 3) as u8, world, players);
        return;
    }

    // 2b2. Music Disc (`2256..=2267`) on empty Jukebox (`84:0`): runs via `ItemRecord.onItemUse` (`ItemRecord.java:27-40`)
    // even while sneaking!
    if (2256..=2267).contains(&item.item_id) && clicked_id == 84 && clicked_meta == 0 {
        let key = (dimension as i8, pos);
        let mut rec_stack = item.clone();
        rec_stack.count = 1;
        let disc_id = rec_stack.item_id;
        world.jukeboxes.insert(key, disc_id);
        world.jukebox_record_items.insert(key, rec_stack);
        let ns = (84 << 4) | 1;
        world.set_block_in_dim(dimension, pos, ns);
        world.mark_chunk_dirty_at(dimension as i8, pos);
        broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
        broadcast_effect_near(players, dimension, 1005, pos, i32::from(disc_id));
        if let Some(p) = players.get_mut(&conn_id) {
            *p.stats_use_item.entry(disc_id).or_insert(0) += 1;
            p.add_stat("stat.recordPlayed", 1);
        }
        consume_held_item_in_survival(conn_id, held_slot_idx, players);
        update_comparators_around_in_dim(dimension, pos, world, players);
        propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
        return;
    }

    // 2c. Bone Meal (351:15): grow crops/saplings/mushrooms/tallgrass/double flowers or spawn flowers/tallgrass on grass!
    if item.item_id == 351 && item.damage == 15 {
        if apply_bone_meal_with_drops(dimension, pos, world, players, Some(next_entity_id)) {
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(351).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        return;
    }

    // 2d. All 6 Minecarts (328/342/343/407/408/422) placed on Rail (66, 27, 28, 157) -> spawn Minecart vehicle!
    if matches!(item.item_id, 328 | 342 | 343 | 407 | 408 | 422)
        && matches!(clicked_id, 66 | 27 | 28 | 157)
    {
        let vkind = match item.item_id {
            342 => VehicleKind::ChestMinecart,
            343 => VehicleKind::FurnaceMinecart,
            407 => VehicleKind::TntMinecart,
            408 => VehicleKind::HopperMinecart,
            422 => VehicleKind::CommandBlockMinecart,
            _ => VehicleKind::Minecart,
        };
        // Exact vanilla `ItemMinecart.java:88-93`: `pos.y + 0.0625 + (isAscending ? 0.5 : 0.0)` -> `0.5625` on ascending rails!
        let y_off = if matches!(clicked_meta & 7, 2..=5) {
            0.5625
        } else {
            0.0625
        };
        let veid = spawn_server_vehicle(
            vkind,
            dimension,
            f64::from(pos.x) + 0.5,
            f64::from(pos.y) + y_off,
            f64::from(pos.z) + 0.5,
            0.0,
            world,
            players,
            next_entity_id,
        );
        // Exact vanilla `ItemMinecart.onItemUse` (`ItemMinecart.java:94-96`): preserve renamed Minecart item `display.Name`!
        if let Some(cname) = item
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("display"))
            .and_then(|d| d.get_string("Name"))
            .filter(|s| !s.is_empty())
        {
            world.vehicle_extra.entry(veid).or_default().custom_name = Some(cname.to_string());
            broadcast_dim(players, dimension, &pkt_entity_metadata_custom_name(veid, cname));
        }
        if let Some(p) = players.get_mut(&conn_id) {
            *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
        }
        consume_held_item_in_survival(conn_id, held_slot_idx, players);
        return;
    }

    // 3. Special multi-step merge/stacking: Slabs & Snow layers BEFORE standard target check.
    if matches!(item.item_id, 44 | 126 | 182) {
        let slab_id = item.item_id as u16;
        let double_id = match slab_id {
            44 => 43u16,
            126 => 125u16,
            _ => 181u16,
        };
        let variant = (item.damage as u16) & 7;

        // Case A: clicked directly on matching single slab's inner face -> merge at `pos`.
        let clicked_is_top = (clicked_meta & 8) != 0;
        let face_merges_clicked =
            clicked_id == slab_id && (clicked_meta & 7) == variant && ((face == 1 && !clicked_is_top) || (face == 0 && clicked_is_top));
        if face_merges_clicked {
            if placement_blocked_by_entity(world, players, dimension, double_id, variant, pos) {
                resync_placement_reject(conn_id, pos, held_slot_idx, world, players);
                return;
            }
            let double_state = (double_id << 4) | variant;
            world.set_block_in_dim(dimension, pos, double_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, double_state));
            play_block_place_sound(dimension, pos, double_id, players);
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            on_block_changed_in_dim(dimension, pos, world, players, next_entity_id);
            return;
        }

        // Case B: adjacent block at `pos + face` is already a matching single slab -> merge at `adj`.
        let adj = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if (0..256).contains(&adj.y) {
            let adj_state = world.get_block_in_dim(dimension, adj);
            if (adj_state >> 4) == slab_id && (adj_state & 7) == variant {
                if placement_blocked_by_entity(world, players, dimension, double_id, variant, adj) {
                    resync_placement_reject(conn_id, adj, held_slot_idx, world, players);
                    return;
                }
                let double_state = (double_id << 4) | variant;
                world.set_block_in_dim(dimension, adj, double_state);
                broadcast_dim(players, dimension, &pkt_block_change(adj, double_state));
                play_block_place_sound(dimension, adj, double_id, players);
                if let Some(p) = players.get_mut(&conn_id) {
                    p.blocks_placed += 1;
                    *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
                }
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
                on_block_changed_in_dim(dimension, adj, world, players, next_entity_id);
                return;
            }
        }
    }

    // Snow Layer (78) stacking (ItemSnow.java)
    if item.item_id == 78 && clicked_id == 78 && (face == 1 || clicked_meta == 0) && clicked_meta < 7 {
        let new_meta = clicked_meta + 1;
        if placement_blocked_by_entity(world, players, dimension, 78, new_meta, pos) {
            resync_placement_reject(conn_id, pos, held_slot_idx, world, players);
            return;
        }
        let new_state = (78 << 4) | new_meta;
        world.set_block_in_dim(dimension, pos, new_state);
        broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
        play_block_place_sound(dimension, pos, 78, players);
        if let Some(p) = players.get_mut(&conn_id) {
            p.blocks_placed += 1;
            *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
        }
        consume_held_item_in_survival(conn_id, held_slot_idx, players);
        on_block_changed_in_dim(dimension, pos, world, players, next_entity_id);
        return;
    }

    // 4. Special tool/bucket actions operating directly on clicked `pos` (Hoes, Empty Bucket).
    if (290..=294).contains(&item.item_id) {
        // Hoes: convert grass (2) or dirt (3:0) -> farmland (60:0); coarse dirt (3:1) -> dirt (3:0)
        if face != 0 && (pos.y + 1) < 256 && (world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y + 1, pos.z)) >> 4) == 0 {
            let new_state = match (clicked_id, clicked_meta) {
                (2, _) | (3, 0) => Some(60 << 4),
                (3, 1) => Some(3 << 4),
                _ => None,
            };
            if let Some(st) = new_state {
                world.set_block_in_dim(dimension, pos, st);
                broadcast_dim(players, dimension, &pkt_block_change(pos, st));
                broadcast_sound_near(
                    players,
                    dimension,
                    "step.gravel",
                    f64::from(pos.x) + 0.5,
                    f64::from(pos.y) + 0.5,
                    f64::from(pos.z) + 0.5,
                    1.0,
                    0.8,
                );
                if let Some(p) = players.get_mut(&conn_id) {
                    *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
                }
                damage_held_tool_in_survival(conn_id, 1, world, players);
                on_block_changed_in_dim(dimension, pos, world, players, next_entity_id);
            }
        }
        return;
    }

    // 4b. Spawn Egg (383) directly on Mob Spawner (52) (`ItemMonsterPlacer.java:49-62`):
    // changes the spawner's EntityId, broadcasts S35 action 1, and consumes 1 egg in non-Creative!
    if item.item_id == 383 && clicked_id == 52 {
        let mtype = (item.damage & 0xFF) as u8;
        if let Some(spec) = mob_spec(mtype) {
            let key = (dimension as i8, pos);
            let sp = world.mob_spawners.entry(key).or_default();
            sp.entity_id = spec.name.to_string();
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "MobSpawner");
            nbt.set_int("x", pos.x);
            nbt.set_int("y", pos.y);
            nbt.set_int("z", pos.z);
            nbt.set_string("EntityId", &sp.entity_id);
            nbt.set_short("Delay", sp.delay);
            nbt.set_short("MinSpawnDelay", sp.min_spawn_delay);
            nbt.set_short("MaxSpawnDelay", sp.max_spawn_delay);
            nbt.set_short("SpawnCount", sp.spawn_count);
            nbt.set_short("MaxNearbyEntities", sp.max_nearby_entities);
            nbt.set_short("RequiredPlayerRange", sp.required_player_range);
            nbt.set_short("SpawnRange", sp.spawn_range);
            if let Some(ref sd) = sp.spawn_data {
                nbt.set_compound("SpawnData", sd.clone());
            }
            if let Some(ref pots) = sp.spawn_potentials {
                nbt.set_list("SpawnPotentials", pots.clone());
            }
            world.mark_chunk_dirty_at(dimension as i8, pos);
            broadcast_dim(players, dimension, &pkt_update_tile_entity(pos, 1, Some(&nbt)));
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(383).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        return;
    }

    // 4c. Glass Bottle (374) clicked against/adjacent to Water (`8|9`): fills Water Bottle (`373:0`) (`ItemGlassBottle.java:18-48`).
    if item.item_id == 374 {
        let adj = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        for check_pos in [pos, adj] {
            let bid = world.get_block_in_dim(dimension, check_pos) >> 4;
            if bid == 8 || bid == 9 {
                if let Some(p) = players.get_mut(&conn_id) {
                    *p.stats_use_item.entry(374).or_insert(0) += 1;
                }
                replace_held_item_in_survival(
                    conn_id,
                    held_slot_idx,
                    ItemStack::new(373, 1, 0),
                    world,
                    players,
                    next_entity_id,
                );
                return;
            }
        }
        return;
    }

    // ItemBucket has no onItemUse. Only the subsequent use-in-air packet casts
    // the bucket ray, including when the mouse selected a different block.
    if matches!(item.item_id, 325..=327) {
        return;
    }

    // Flint & Steel (259) or Fire Charge (385) directly on TNT (46) (when not sneaking) -> ignite 80-tick Primed TNT!
    // Matches vanilla 1.8.9 `BlockTNT.onBlockActivated` (`BlockTNT.java:104-119`) + neighbor notification.
    if !is_sneaking && matches!(item.item_id, 259 | 385) && clicked_id == 46 {
        world.set_block_in_dim(dimension, pos, block_states::AIR);
        broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
        spawn_primed_tnt_in_dim(dimension, pos, 80, world, players, next_entity_id);
        on_block_changed_in_dim(dimension, pos, world, players, next_entity_id);
        if let Some(p) = players.get_mut(&conn_id) {
            *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
        }
        if item.item_id == 259 {
            damage_held_tool_in_survival(conn_id, 1, world, players);
        } else {
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        return;
    }

    // Item Frame (389) & Painting (321) wall placement (`ItemHangingEntity.onItemUse`, `ItemHangingEntity.java:21-43`).
    // Must run before `is_replaceable_block(target)` so hanging entities can share non-colliding blocks (e.g. torches)
    // and always use `clicked_pos.offset(face)` rather than collapsing onto replaceable clicked blocks.
    if matches!(item.item_id, 389 | 321) {
        let Some(facing) = (match face {
            3 => Some(0u8), // South (+Z)
            4 => Some(1u8), // West (-X)
            2 => Some(2u8), // North (-Z)
            5 => Some(3u8), // East (+X)
            _ => None,      // 0 DOWN & 1 UP rejected
        }) else {
            return;
        };
        let hanging_pos = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if !(0..256).contains(&hanging_pos.y) {
            return;
        }
        if item.item_id == 389 {
            if !hanging_on_valid_surface(dimension, hanging_pos, 12, 12, facing, None, world) {
                return;
            }
            let entity_id = *next_entity_id;
            *next_entity_id += 1;
            world.item_frames.push(ServerItemFrame {
                entity_id: entity_id,
                dimension: dimension,
                hanging_pos,
                facing,
                item: None,
                rotation: 0,
                item_drop_chance: 1.0,
                check_ticks: 0,
            });
            world
                .dirty_chunks
                .insert((dimension as i8, hanging_pos.x >> 4, hanging_pos.z >> 4));
            broadcast_dim(
                players,
                dimension,
                &pkt_spawn_object(
                    entity_id,
                    71,
                    f64::from(hanging_pos.x),
                    f64::from(hanging_pos.y),
                    f64::from(hanging_pos.z),
                    0.0,
                    f32::from(facing & 3) * 90.0,
                    i32::from(facing & 3),
                    0.0,
                    0.0,
                    0.0,
                ),
            );
            broadcast_dim(
                players,
                dimension,
                &pkt_entity_metadata_item_frame(entity_id, None, 0),
            );
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            update_comparators_around_in_dim(dimension, hanging_pos, world, players);
        } else {
            // Painting (321): collect ALL fitting EnumArt motives & pick uniformly at random (`EntityPainting.java:26-36`).
            let mut fitting: Vec<&'static str> = Vec::new();
            for &motive in &VANILLA_PAINTING_MOTIVES {
                let (w_px, h_px) = painting_motive_pixels(motive);
                if hanging_on_valid_surface(dimension, hanging_pos, w_px, h_px, facing, None, world) {
                    fitting.push(motive);
                }
            }
            if fitting.is_empty() {
                return;
            }
            let pick = world.rng.next_int(fitting.len() as u32) as usize;
            let motive = fitting[pick].to_string();
            let entity_id = *next_entity_id;
            *next_entity_id += 1;
            world.paintings.push(ServerPainting {
                entity_id: entity_id,
                dimension: dimension,
                hanging_pos,
                facing,
                motive: motive.clone(),
                check_ticks: 0,
            });
            world
                .dirty_chunks
                .insert((dimension as i8, hanging_pos.x >> 4, hanging_pos.z >> 4));
            broadcast_dim(
                players,
                dimension,
                &pkt_spawn_painting(entity_id, &motive, hanging_pos, facing),
            );
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        return;
    }

    // 5. Compute `target` respecting world-aware replaceable blocks (`ItemBlock.java:30-34`, `BlockDoublePlant.java:65-72`).
    let target = if !matches!(item.item_id, 259 | 385) && is_replaceable_block_at_in_dim(dimension, pos, world) {
        pos
    } else {
        BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)
    };

    if target.y >= 256 {
        if let Some(p) = players.get(&conn_id) {
            p.send(pkt_chat_text(
                "Height limit for building is 256 blocks",
                Some("red"),
                0,
            ));
        }
        return;
    }
    if target.y < 0 {
        return;
    }

    // Fire tools can be used against an occupied adjacent cell. They only
    // create fire in air, but the action still consumes a charge or durability.
    let target_state_pre = world.get_block_in_dim(dimension, target);
    let anvil_can_place = item.item_id == 145
        && valkyria_world::interactions::is_material_circuits(target_state_pre);
    if !matches!(item.item_id, 259 | 385) && !anvil_can_place && !is_replaceable_block_at_in_dim(dimension, target, world) {
        resync_placement_reject(conn_id, target, held_slot_idx, world, players);
        return;
    }

    // 6. Placeable items with `item_id >= 256`.
    if item.item_id >= 256 {
        handle_item_block_placement(
            conn_id,
            pos,
            target,
            face,
            hit_x,
            hit_y,
            hit_z,
            clicked_id,
            clicked_meta,
            &item,
            yaw,
            held_slot_idx,
            world,
            players,
            next_entity_id,
        );
        return;
    }

    // 7. Standard block items (`1..=255`).
    if !(1..=255).contains(&item.item_id) {
        return;
    }
    let block_id = item.item_id as u16;

    // Double Plants (175): require valid soil below & space at `target.up()`, place lower + upper (UPPER bit plus NORTH).
    if block_id == 175 {
        let upper = BlockPos::new(target.x, target.y + 1, target.z);
        let below_id = if target.y > 0 {
            world.get_block_in_dim(dimension, BlockPos::new(target.x, target.y - 1, target.z)) >> 4
        } else {
            0
        };
        if upper.y >= 256
            || !matches!(below_id, 2 | 3 | 60)
            || !is_replaceable_block_at_in_dim(dimension, upper, world)
        {
            resync_placement_reject(conn_id, target, held_slot_idx, world, players);
            return;
        }
        let lower_state = (175 << 4) | ((item.damage as u16) & 7);
        let upper_state = (175 << 4) | 10; // UPPER and the default NORTH facing.
        world.set_block_in_dim(dimension, target, lower_state);
        world.set_block_in_dim(dimension, upper, upper_state);
        broadcast_dim(players, dimension, &pkt_block_change(target, lower_state));
        broadcast_dim(players, dimension, &pkt_block_change(upper, upper_state));
        play_block_place_sound(dimension, target, 175, players);
        if let Some(p) = players.get_mut(&conn_id) {
            p.blocks_placed += 1;
            *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
        }
        consume_held_item_in_survival(conn_id, held_slot_idx, players);
        on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
        on_block_changed_in_dim(dimension, upper, world, players, next_entity_id);
        return;
    }

    // Exact vanilla `BlockTorch.onBlockPlaced` (`BlockTorch.java:67-86`):
    // if the clicked face cannot hold the torch (e.g. clicking ceiling bottom or side of Glass),
    // search `EnumFacing.Plane.HORIZONTAL` (`NORTH, EAST, SOUTH, WEST`) for an adjacent solid wall,
    // and finally fall back to `UP` (`meta = 5`, floor) before `can_block_stay_in_dim` validates!
    let meta = if matches!(block_id, 50 | 76) {
        let clicked_meta = compute_block_placement_meta(
            block_id,
            item.damage,
            face,
            hit_y,
            target,
            px,
            py,
            pz,
            eye_height,
            yaw,
        );
        if let Some(m) = clicked_meta
            && can_block_stay_in_dim(dimension, target, (block_id << 4) | m, world)
        {
            m
        } else {
            // `EnumFacing.Plane.HORIZONTAL` order: NORTH(meta 4), EAST(meta 1), SOUTH(meta 3), WEST(meta 2), then UP(meta 5)
            let mut chosen = 5u16;
            for cand in [4u16, 1u16, 3u16, 2u16] {
                if can_block_stay_in_dim(dimension, target, (block_id << 4) | cand, world) {
                    chosen = cand;
                    break;
                }
            }
            chosen
        }
    } else {
        let Some(m) = compute_block_placement_meta(
            block_id,
            item.damage,
            face,
            hit_y,
            target,
            px,
            py,
            pz,
            eye_height,
            yaw,
        ) else {
            resync_placement_reject(conn_id, target, held_slot_idx, world, players);
            return;
        };
        m
    };

    let state_id = (block_id << 4) | (meta & 0x0F);

    // Placement Support Validation (`Block.canPlaceBlockAt` / `canBlockStay`) BEFORE placing!
    if !can_block_stay_in_dim(dimension, target, state_id, world) {
        resync_placement_reject(conn_id, target, held_slot_idx, world, players);
        return;
    }

    // Vanilla `BlockChest.canPlaceBlockAt` (`BlockChest.java:196-210`): reject triple / L-shaped chests!
    // Also resolve double-chest perpendicular facing alignment (`BlockChest.checkForSurroundingChests`).
    let mut final_state_id = state_id;
    let mut chest_partner_update: Option<(BlockPos, u16)> = None;
    if matches!(block_id, 54 | 146) {
        let mut adj_chests: Vec<(BlockPos, i32, i32)> = Vec::new();
        for (cdx, cdz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
            let np = BlockPos::new(target.x + cdx, target.y, target.z + cdz);
            if (world.get_block_in_dim(dimension, np) >> 4) == block_id {
                adj_chests.push((np, cdx, cdz));
            }
        }
        let neighbor_already_double = adj_chests.iter().any(|&(np, _, _)| {
            [(0, -1), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ndx, ndz)| {
                let nnp = BlockPos::new(np.x + ndx, np.y, np.z + ndz);
                nnp != target && (world.get_block_in_dim(dimension, nnp) >> 4) == block_id
            })
        });
        if adj_chests.len() > 1 || neighbor_already_double {
            resync_placement_reject(conn_id, target, held_slot_idx, world, players);
            return;
        }
        if let Some(&(partner_pos, cdx, _cdz)) = adj_chests.first() {
            let cur_dir = final_state_id & 7;
            // Partners along East-West (`cdx != 0`) must face North (`2`) or South (`3`);
            // Partners along North-South (`cdz != 0`) must face West (`4`) or East (`5`).
            let aligned_dir = if cdx != 0 {
                if matches!(cur_dir, 2 | 3) {
                    cur_dir
                } else {
                    let pdir = world.get_block_in_dim(dimension, partner_pos) & 7;
                    if matches!(pdir, 2 | 3) { pdir } else { 3 }
                }
            } else if matches!(cur_dir, 4 | 5) {
                cur_dir
            } else {
                let pdir = world.get_block_in_dim(dimension, partner_pos) & 7;
                if matches!(pdir, 4 | 5) { pdir } else { 5 }
            };
            final_state_id = (block_id << 4) | aligned_dir;
            let partner_new = (block_id << 4) | aligned_dir;
            if world.get_block_in_dim(dimension, partner_pos) != partner_new {
                chest_partner_update = Some((partner_pos, partner_new));
            }
        }
    }

    // ItemBlock uses the default collision shape before placement computes its facing.
    if placement_blocked_by_entity(world, players, dimension, block_id, 0, target) {
        resync_placement_reject(conn_id, target, held_slot_idx, world, players);
        return;
    }

    // Clean up replaced `Material.circuits` tile entities (`BlockFlowerPot.breakBlock` / `BlockSkull.breakBlock`)
    // when an Anvil (`145`) replaces them via `World.canBlockBePlaced` (`World.java:2043-2045`).
    if anvil_can_place {
        let prev_block_id = target_state_pre >> 4;
        if prev_block_id == 140 {
            if let Some((pot_item, pot_data)) = world.flower_pots.remove(&(dimension as i8, target))
                && pot_item != 0
                && world.gamerules.do_tile_drops
            {
                spawn_dropped_item_at_in_dim(
                    dimension,
                    f64::from(target.x) + 0.5,
                    f64::from(target.y) + 0.5,
                    f64::from(target.z) + 0.5,
                    ItemStack::new(pot_item, 1, pot_data),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
        } else if prev_block_id == 144 {
            world.skulls.remove(&(dimension as i8, target));
        }
    }

    world.set_block_in_dim(dimension, target, final_state_id);
    broadcast_dim(players, dimension, &pkt_block_change(target, final_state_id));
    if let Some((ppos, pst)) = chest_partner_update {
        world.set_block_in_dim(dimension, ppos, pst);
        broadcast_dim(players, dimension, &pkt_block_change(ppos, pst));
    }
    // Exact vanilla `ItemBlock.setTileEntityNBT` (`ItemBlock.java:64-94`): merge `"BlockEntityTag"` NBT
    // BEFORE `onBlockPlacedBy` so anvil `display.Name` still takes precedence on renamed containers!
    let _ = apply_item_block_entity_tag(dimension, target, block_id, &item, world, players);
    // Exact vanilla `onBlockPlacedBy` (`BlockChest`, `BlockFurnace`, `BlockDispenser`, `BlockHopper`,
    // `BlockBrewingStand`, `BlockEnchantmentTable`, `BlockBeacon`, `BlockCommandBlock.java:78-90`):
    // preserve renamed item `display.Name` in `tile_custom_names`, and init CommandBlock `trackOutput`!
    if matches!(
        block_id,
        23 | 54 | 61 | 62 | 116 | 117 | 137 | 138 | 146 | 154 | 158
    ) {
        if let Some(cname) = item
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("display"))
            .and_then(|d| d.get_string("Name"))
            .filter(|s| !s.is_empty())
        {
            world
                .tile_custom_names
                .insert((dimension as i8, target), cname.to_string());
        }
        if block_id == 137 {
            let track = world.gamerules.send_command_feedback;
            world
                .command_blocks
                .entry((dimension as i8, target))
                .or_insert_with(|| (String::new(), track));
        }
    }
    play_block_place_sound(dimension, target, block_id, players);

    if let Some(p) = players.get_mut(&conn_id) {
        p.blocks_placed += 1;
        *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
    }
    consume_held_item_in_survival(conn_id, held_slot_idx, players);

    // Dry Sponge (19:0) absorbs water (8/9) in 7-block radius -> Wet Sponge (19:1)!
    if block_id == 19 && (meta & 0x0F) == 0 {
        absorb_sponge_water(dimension, target, world, players, next_entity_id);
    }

    // Constructible Snow Golem (`97`) & Iron Golem (`99`) on Pumpkin (`86`) / Jack-o-Lantern (`91`) placement (`BlockPumpkin.java:41-111`)!
    if matches!(block_id, 86 | 91)
        && try_spawn_pumpkin_golem_in_dim(dimension, target, world, players, next_entity_id)
    {
        return;
    }

    // Post-placement world simulation triggers (rail connections, fluids, daylight, redstone, unified neighbor/falling updates).
    if is_rail_block_id(block_id) {
        update_rail_placement_in_dim(dimension, target, world, players);
        // Vanilla `BlockRailDetector.onBlockAdded` (`BlockRailDetector.java:118-121`):
        // placing a Detector Rail (28) underneath an existing Minecart immediately powers it & schedules +20t check!
        if block_id == 28 && detector_rail_has_minecart(dimension, target, world) {
            let cur_st = world.get_block_in_dim(dimension, target);
            if (cur_st >> 4) == 28 && (cur_st & 8) == 0 {
                let powered_st = cur_st | 8;
                world.set_block_in_dim(dimension, target, powered_st);
                broadcast_dim(players, dimension, &pkt_block_change(target, powered_st));
                world.scheduled_updates.push(ScheduledBlockUpdate {
                    due_tick: world.world_age + 20,
                    priority: 0,
                    dimension: dimension,
                    pos: target,
                    expected_block_id: 28,
                    new_state: cur_st & !8,
                    click_sound: false,
                });
                update_comparators_around_in_dim(dimension, target, world, players);
            }
        }
    }
    if block_id == 8 || block_id == 9 {
        enqueue_fluid_pos_in_dim(dimension, target, 5, world);
    } else if block_id == 10 || block_id == 11 {
        let _ = check_lava_mixing_in_dim(dimension, target, world, players);
        enqueue_fluid_pos_in_dim(dimension, target, if dimension == -1 { 10 } else { 30 }, world);
    } else if block_id == 51 {
        schedule_fire_update_in_dim(dimension, target, world);
    }
    // TileEntityDaylightDetector samples the sky at the next 20-tick update.
    if matches!(block_id, 70 | 72 | 131 | 132 | 147 | 148) {
        tick_redstone_sensors(world, players, next_entity_id);
    }
    on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
}

/// Vanilla 1.8.9 `ItemBlock.onItemUse` (`ItemBlock.java:47-54`) + `Block.SoundType.getPlaceSound()`
/// (`Block.java:45-91`): `vol = (g.volume() + 1.0) / 2.0`, `pitch = g.frequency() * 0.8`.
pub(crate) fn play_block_place_sound(
    dimension: i32,
    pos: BlockPos,
    block_id: u16,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    use valkyria_world::world_events::{BlockSoundType, block_sound_type};
    let Some(g) = block_sound_type(block_id) else {
        return;
    };
    let place_sound = match g {
        BlockSoundType::Glass => "step.stone",
        BlockSoundType::Anvil => "random.anvil_land",
        _ => g.break_sound(),
    };
    let vol = (g.volume() + 1.0) * 0.5;
    let pitch = g.frequency() * 0.8;
    broadcast_sound_near(
        players,
        dimension,
        place_sound,
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
        vol,
        pitch,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_item_block_placement(
    conn_id: u64,
    pos: BlockPos,
    target: BlockPos,
    face: i8,
    hit_x: f32,
    hit_y: f32,
    hit_z: f32,
    clicked_id: u16,
    clicked_meta: u16,
    item: &ItemStack,
    yaw: f32,
    held_slot_idx: usize,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let dimension = players.get(&conn_id).map(|p| p.dimension).unwrap_or(0);
    let horiz = player_horizontal_facing(yaw);

    match item.item_id {
        // Skull (397 -> 144) + S35 UpdateTileEntity
        397 => {
            if face == 0 {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let meta = (face as u16) & 7;
            if intersects_any_player(players, dimension, 144, meta, target) {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let state = (144 << 4) | meta;
            world.set_block_in_dim(dimension, target, state);
            broadcast_dim(players, dimension, &pkt_block_change(target, state));

            let rot = if face == 1 {
                (((f64::from(yaw) * 16.0 / 360.0 + 0.5).floor() as i32) & 15) as i8
            } else {
                0
            };
            let skull_type = (item.damage & 0xFF) as i8;
            let (owner_opt, extra_type_opt) = if let Some(ref item_nbt) = item.nbt {
                if let Some(owner) = item_nbt.get_compound("SkullOwner") {
                    (Some(owner.clone()), None)
                } else if let Some(name) = item_nbt.get_string("SkullOwner") {
                    (None, Some(name.to_string()))
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            };
            world.skulls.insert(
                (dimension as i8, target),
                SkullState {
                    skull_type,
                    rot,
                    owner: owner_opt.clone(),
                    extra_type: extra_type_opt.clone(),
                },
            );
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "Skull");
            nbt.set_int("x", target.x);
            nbt.set_int("y", target.y);
            nbt.set_int("z", target.z);
            nbt.set_byte("SkullType", skull_type);
            nbt.set_byte("Rot", rot);
            if let Some(ref owner) = owner_opt {
                nbt.set_compound("Owner", owner.clone());
            } else if let Some(ref name) = extra_type_opt {
                nbt.set_string("ExtraType", name);
            }
            broadcast_dim(players, dimension, &pkt_update_tile_entity(target, 4, Some(&nbt)));
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            if !try_spawn_wither_in_dim(dimension, target, world, players, next_entity_id) {
                on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
            }
        }
        // Doors (324->64, 330->71, 427..=431->193..=197)
        324 | 330 | 427..=431 => {
            let door_id = match item.item_id {
                324 => 64u16,
                330 => 71u16,
                427 => 193u16,
                428 => 194u16,
                429 => 195u16,
                430 => 196u16,
                _ => 197u16,
            };
            let upper = BlockPos::new(target.x, target.y + 1, target.z);
            let below_ok = target.y > 0
                && is_solid_top_surface(
                    world.get_block_in_dim(dimension, BlockPos::new(target.x, target.y - 1, target.z)),
                );
            if face != 1
                || !below_ok
                || upper.y >= 256
                || !is_replaceable_block_at_in_dim(dimension, upper, world)
                || intersects_any_player(players, dimension, door_id, 0, target)
                || intersects_any_player(players, dimension, door_id, 8, upper)
            {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let (rx, rz) = horiz_offset((horiz + 1) & 3);
            let (lx, lz) = horiz_offset((horiz + 3) & 3);
            let r_lo = BlockPos::new(target.x + rx, target.y, target.z + rz);
            let r_hi = BlockPos::new(target.x + rx, target.y + 1, target.z + rz);
            let l_lo = BlockPos::new(target.x + lx, target.y, target.z + lz);
            let l_hi = BlockPos::new(target.x + lx, target.y + 1, target.z + lz);
            let r_door = (world.get_block_in_dim(dimension, r_lo) >> 4) == door_id
                || (world.get_block_in_dim(dimension, r_hi) >> 4) == door_id;
            let l_door = (world.get_block_in_dim(dimension, l_lo) >> 4) == door_id
                || (world.get_block_in_dim(dimension, l_hi) >> 4) == door_id;
            let r_solid = usize::from(is_solid_support_block(world.get_block_in_dim(dimension, r_lo)))
                + usize::from(is_solid_support_block(world.get_block_in_dim(dimension, r_hi)));
            let l_solid = usize::from(is_solid_support_block(world.get_block_in_dim(dimension, l_lo)))
                + usize::from(is_solid_support_block(world.get_block_in_dim(dimension, l_hi)));
            // Exact vanilla `ItemDoor.placeDoor` (`ItemDoor.java:51`):
            let right_hinge = (l_door && !r_door) || r_solid > l_solid;

            // BlockDoor.java:317 -> facing.rotateY().getHorizontalIndex()
            let lower_meta = u16::from((horiz + 1) & 3);
            let upper_meta = 8 | if right_hinge { 1 } else { 0 };
            let lower_state = (door_id << 4) | lower_meta;
            let upper_state = (door_id << 4) | upper_meta;
            world.set_block_in_dim(dimension, target, lower_state);
            world.set_block_in_dim(dimension, upper, upper_state);
            broadcast_dim(players, dimension, &pkt_block_change(target, lower_state));
            broadcast_dim(players, dimension, &pkt_block_change(upper, upper_state));
            play_block_place_sound(dimension, target, door_id, players);
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
            on_block_changed_in_dim(dimension, upper, world, players, next_entity_id);
        }
        // Bed (355 -> 26)
        355 => {
            let (hx, hz) = horiz_offset(horiz);
            let head = BlockPos::new(target.x + hx, target.y, target.z + hz);
            let support_ok = target.y > 0
                && is_solid_top_surface(
                    world.get_block_in_dim(dimension, BlockPos::new(target.x, target.y - 1, target.z)),
                )
                && is_solid_top_surface(
                    world.get_block_in_dim(dimension, BlockPos::new(head.x, head.y - 1, head.z)),
                );
            if face != 1
                || !support_ok
                || !is_replaceable_block_at_in_dim(dimension, head, world)
                || intersects_any_player(players, dimension, 26, u16::from(horiz), target)
                || intersects_any_player(players, dimension, 26, u16::from(horiz) | 8, head)
            {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let foot_state = (26 << 4) | u16::from(horiz);
            let head_state = (26 << 4) | (u16::from(horiz) | 8);
            world.set_block_in_dim(dimension, target, foot_state);
            world.set_block_in_dim(dimension, head, head_state);
            broadcast_dim(players, dimension, &pkt_block_change(target, foot_state));
            broadcast_dim(players, dimension, &pkt_block_change(head, head_state));
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
            on_block_changed_in_dim(dimension, head, world, players, next_entity_id);
        }
        // Sign (323 -> 63 standing / 68 wall) + S36 SignEditorOpen
        323 => {
            if face == 0 {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let state = if face == 1 {
                let rot = (((f64::from(yaw) + 180.0) * 16.0 / 360.0 + 0.5).floor() as i32 & 15) as u16;
                (63 << 4) | rot
            } else {
                (68 << 4) | (face as u16)
            };
            if !can_block_stay_in_dim(dimension, target, state, world) {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            world.set_block_in_dim(dimension, target, state);
            broadcast_dim(players, dimension, &pkt_block_change(target, state));
            // Exact vanilla `ItemSign.onItemUse` (`ItemSign.java:45`):
            // if `"BlockEntityTag"` was applied (requires op/cheats per `ItemBlock.java:78-80`),
            // keep the imported sign text & do NOT open the Sign Editor GUI!
            let sign_bid = if face == 1 { 63u16 } else { 68u16 };
            let had_be_tag =
                apply_item_block_entity_tag(dimension, target, sign_bid, item, world, players);
            if !had_be_tag {
                // Vanilla 1.8.9 emits an initial empty `S33 UpdateSign` (`["\"\"","\"\"","\"\"","\"\""]`)
                // when a Sign TileEntity is created alongside `S36 SignEditorOpen`.
                let empty_sign: [String; 4] = [
                    r#""""#.to_string(),
                    r#""""#.to_string(),
                    r#""""#.to_string(),
                    r#""""#.to_string(),
                ];
                world.sign_lines.insert((dimension as i8, target), empty_sign.clone());
                world.sign_editors.insert((dimension as i8, target), conn_id);
                broadcast_dim(players, dimension, &pkt_update_sign(target, &empty_sign));
            }
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
                if !had_be_tag {
                    p.send(pkt_sign_editor_open(target));
                }
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
        }
        // Banner (425 -> 176 standing / 177 wall) + TileEntityBanner (`S35` action 6)
        425 => {
            // Exact vanilla `ItemBanner.onItemUse` (`ItemBanner.java:25-33`):
            // rejects `EnumFacing.DOWN` (`face == 0`) AND non-solid clicked block (`!Material.isSolid()`).
            if face == 0
                || !valkyria_world::interactions::is_material_solid(
                    world.get_block_in_dim(dimension, pos),
                )
            {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let state = if face == 1 {
                let rot = (((f64::from(yaw) + 180.0) * 16.0 / 360.0 + 0.5).floor() as i32 & 15) as u16;
                (176 << 4) | rot
            } else {
                (177 << 4) | (face as u16)
            };
            if !can_block_stay_in_dim(dimension, target, state, world) {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            world.set_block_in_dim(dimension, target, state);
            broadcast_dim(players, dimension, &pkt_block_change(target, state));
            let banner_state = extract_banner_state_from_item(item);
            let mut nbt = NbtCompound::new();
            nbt.set_string("id", "Banner");
            nbt.set_int("x", target.x);
            nbt.set_int("y", target.y);
            nbt.set_int("z", target.z);
            nbt.set_int("Base", banner_state.base_color);
            nbt.set_list("Patterns", banner_state.patterns.clone());
            world.banners.insert((dimension as i8, target), banner_state);
            broadcast_dim(players, dimension, &pkt_update_tile_entity(target, 6, Some(&nbt)));
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
        }
        // Redstone (331->55), String (287->132), Reeds (338->83), Cake (354->92),
        // Brewing Stand (379->117), Cauldron (380->118), Flower Pot (390->140)
        331 | 287 | 338 | 354 | 379 | 380 | 390 => {
            let block_id = match item.item_id {
                331 => 55u16,
                287 => 132u16,
                338 => 83u16,
                354 => 92u16,
                379 => 117u16,
                380 => 118u16,
                _ => 140u16,
            };
            let state = block_id << 4;
            if !can_block_stay_in_dim(dimension, target, state, world)
                || intersects_any_player(players, dimension, block_id, 0, target)
            {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            world.set_block_in_dim(dimension, target, state);
            broadcast_dim(players, dimension, &pkt_block_change(target, state));
            if item.item_id != 331 {
                play_block_place_sound(dimension, target, block_id, players);
            }
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            if block_id == 132 {
                tick_redstone_sensors(world, players, next_entity_id);
            }
            on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
        }
        // Repeater (356->93), Comparator (404->149)
        356 | 404 => {
            let block_id = if item.item_id == 356 { 93u16 } else { 149u16 };
            let meta = u16::from((horiz + 2) & 3);
            let state = (block_id << 4) | meta;
            if !can_block_stay_in_dim(dimension, target, state, world)
                || intersects_any_player(players, dimension, block_id, meta, target)
            {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            world.set_block_in_dim(dimension, target, state);
            broadcast_dim(players, dimension, &pkt_block_change(target, state));
            play_block_place_sound(dimension, target, block_id, players);
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
        }
        // Crops (295->59, 361->104, 362->105, 372->115, 391->141, 392->142)
        295 | 361 | 362 | 372 | 391 | 392 => {
            let (crop_id, required_soil) = match item.item_id {
                295 => (59u16, 60u16),  // Wheat on Farmland
                361 => (104u16, 60u16), // Pumpkin Stem
                362 => (105u16, 60u16), // Melon Stem
                372 => (115u16, 88u16), // Nether Wart on Soul Sand
                391 => (141u16, 60u16), // Carrots
                _ => (142u16, 60u16),   // Potatoes
            };
            // ItemSeeds and ItemSeedFood require the clicked soil and air above.
            if face != 1 || clicked_id != required_soil || world.get_block_in_dim(dimension, target) != 0 {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let state = crop_id << 4;
            world.set_block_in_dim(dimension, target, state);
            broadcast_dim(players, dimension, &pkt_block_change(target, state));
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
        }
        // Cocoa Beans (351:3 -> 127) on Jungle Log (17, meta & 3 == 3)
        351 if item.damage == 3 => {
            let opp_horiz = face_to_horiz(opposite_face(face));
            if clicked_id != 17
                || (clicked_meta & 3) != 3
                || opp_horiz.is_none()
                || world.get_block_in_dim(dimension, target) != 0
            {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let state = (127 << 4) | u16::from(opp_horiz.unwrap());
            world.set_block_in_dim(dimension, target, state);
            broadcast_dim(players, dimension, &pkt_block_change(target, state));
            if let Some(p) = players.get_mut(&conn_id) {
                p.blocks_placed += 1;
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
        }
        // ItemFlintAndSteel and ItemFireball both consume the item on a valid
        // click even when the adjacent space is occupied or fire cannot persist.
        259 | 385 => {
            if world.get_block_in_dim(dimension, target) >> 4 == 0 {
                let (sound, pitch) = if item.item_id == 259 {
                    ("fire.ignite", world.rng.next_float() * 0.4 + 0.8)
                } else {
                    ("item.fireCharge.use", (world.rng.next_float() - world.rng.next_float()) * 0.2 + 1.0)
                };
                broadcast_sound_near(
                    players, dimension, sound, f64::from(target.x) + 0.5,
                    f64::from(target.y) + 0.5, f64::from(target.z) + 0.5, 1.0, pitch,
                );
                let portal_lit = matches!(dimension, 0 | -1)
                    && try_ignite_nether_portal(dimension, target, world, players);
                let fire = 51 << 4;
                if !portal_lit && can_block_stay_in_dim(dimension, target, fire, world) {
                    world.set_block_in_dim(dimension, target, fire);
                    broadcast_dim(players, dimension, &pkt_block_change(target, fire));
                    schedule_fire_update_in_dim(dimension, target, world);
                    on_block_changed_in_dim(dimension, target, world, players, next_entity_id);
                }
            }
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            if item.item_id == 259 {
                damage_held_tool_in_survival(conn_id, 1, world, players);
            } else {
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
            }
        }
        // Boat (333) right-click on block (`ItemBoat.java:65-86`): snow layer Y-1 adjustment,
        // `pos.y + 1.0`, 90°-snapped yaw, and shrunk-by-0.1 solid AABB collision check!
        // All 6 Minecarts (328/342/343/407/408/422) are strictly rail-only via step 2d above (`ItemMinecart.java:83`)!
        333 => {
            let block_pos = if clicked_id == 78 {
                BlockPos::new(pos.x, pos.y - 1, pos.z)
            } else {
                pos
            };
            let bx = f64::from(block_pos.x) + 0.5;
            let by = f64::from(block_pos.y) + 1.0;
            let bz = f64::from(block_pos.z) + 0.5;
            let mut blocked = false;
            let min_bx = (bx - 0.65).floor() as i32;
            let max_bx = (bx + 0.65).floor() as i32;
            let min_by = (by + 0.1).floor() as i32;
            let max_by = (by + 0.5).floor() as i32;
            let min_bz = (bz - 0.65).floor() as i32;
            let max_bz = (bz + 0.65).floor() as i32;
            'check_boat_blk: for cx in min_bx..=max_bx {
                for cy in min_by..=max_by {
                    for cz in min_bz..=max_bz {
                        let cst = world.get_block_in_dim(dimension, BlockPos::new(cx, cy, cz));
                        let cbid = cst >> 4;
                        if cbid == 78 && f64::from(cy) + f64::from(cst & 7) * 0.125 <= by + 0.1 {
                            continue;
                        }
                        if is_projectile_blocking(cbid) {
                            blocked = true;
                            break 'check_boat_blk;
                        }
                    }
                }
            }
            if !blocked {
                let boat_yaw =
                    ((((f64::from(yaw) * 4.0 / 360.0 + 0.5).floor() as i32) & 3) - 1) as f32 * 90.0;
                spawn_server_vehicle(
                    VehicleKind::Boat,
                    dimension,
                    bx,
                    by,
                    bz,
                    boat_yaw,
                    world,
                    players,
                    next_entity_id,
                );
                if let Some(p) = players.get_mut(&conn_id) {
                    *p.stats_use_item.entry(333).or_insert(0) += 1;
                }
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
            }
        }
        328 | 342 | 343 | 407 | 408 | 422 => {}
        // Firework Rocket (401) right-click on block -> spawn ascending S0E(76) rocket at exact click point (`ItemFirework.java:18`)!
        401 => {
            spawn_firework_rocket(
                f64::from(pos.x) + f64::from(hit_x),
                f64::from(pos.y) + f64::from(hit_y),
                f64::from(pos.z) + f64::from(hit_z),
                conn_id,
                world,
                players,
                next_entity_id,
            );
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(401).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        // Empty Map (395) right-click on block -> Filled Map (358:map_id) + S34PacketMaps!
        395 => {
            handle_use_empty_map(conn_id, held_slot_idx, world, players, next_entity_id);
        }
        // Carrot on a Stick (398) right-click on block -> boost ridden Pig!
        398 => {
            handle_carrot_on_a_stick_boost(conn_id, held_slot_idx, world, players);
        }
        // Armor Stand (416) right-click on block (`ItemArmorStand.java:22-82`):
        // rejects DOWN, checks 2-block replaceability & entity overlap, clears replaceable blocks,
        // snaps yaw to 45°, applies random head/body rotations, merges `"EntityTag"` NBT, and broadcasts S0E/S1C/S04!
        416 => {
            let upper = BlockPos::new(target.x, target.y + 1, target.z);
            if face == 0 || upper.y >= 256 || !is_replaceable_block_at_in_dim(dimension, upper, world) {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            let min_x = f64::from(target.x);
            let min_y = f64::from(target.y);
            let min_z = f64::from(target.z);
            let max_x = min_x + 1.0;
            let max_y = min_y + 2.0;
            let max_z = min_z + 1.0;
            let overlaps = |ex: f64, ey: f64, ez: f64, hw: f64, h: f64| -> bool {
                ex + hw > min_x && ex - hw < max_x && ey + h > min_y && ey < max_y && ez + hw > min_z && ez - hw < max_z
            };
            let entity_blocked = players
                .values()
                .any(|p| p.dimension == dimension && !p.is_dead && p.gamemode != 3 && overlaps(p.x, p.y, p.z, 0.3, 1.8))
                || world
                    .mobs
                    .iter()
                    .any(|m| m.dimension == dimension && m.hp > 0.0 && overlaps(m.x, m.y, m.z, 0.35, 1.5))
                || world
                    .vehicles
                    .iter()
                    .any(|v| v.dimension == dimension && overlaps(v.x, v.y, v.z, 0.5, 0.7))
                || world
                    .armor_stands
                    .iter()
                    .any(|s| s.dimension == dimension && overlaps(s.x, s.y, s.z, 0.25, 1.975));
            if entity_blocked {
                resync_placement_reject(conn_id, target, held_slot_idx, world, players);
                return;
            }
            // Vanilla `ItemArmorStand.java:53-54`: clear replaceable blocks (e.g. tall grass/snow) at `target` & `upper`.
            for clear_pos in [target, upper] {
                if (world.get_block_in_dim(dimension, clear_pos) >> 4) != 0 {
                    world.set_block_in_dim(dimension, clear_pos, block_states::AIR);
                    broadcast_dim(players, dimension, &pkt_block_change(clear_pos, block_states::AIR));
                }
            }
            let entity_id = *next_entity_id;
            *next_entity_id += 1;
            let mut wrapped = (yaw - 180.0) % 360.0;
            if wrapped >= 180.0 {
                wrapped -= 360.0;
            }
            if wrapped < -180.0 {
                wrapped += 360.0;
            }
            let stand_yaw = ((wrapped + 22.5) / 45.0).floor() * 45.0;
            let sx = min_x + 0.5;
            let sy = min_y;
            let sz = min_z + 0.5;
            let mut stand = ServerArmorStand::new(entity_id, dimension, sx, sy, sz, stand_yaw);
            // Exact vanilla `ItemArmorStand.applyRandomRotations` (`ItemArmorStand.java:74-82`).
            stand.head_pose[0] += world.rng.next_float() * 5.0;
            stand.head_pose[1] += world.rng.next_float() * 20.0 - 10.0;
            stand.body_pose[1] += world.rng.next_float() * 10.0 - 5.0;
            // Exact vanilla `ItemArmorStand.java:59-64`: merge `"EntityTag"` compound if present!
            if let Some(etag) = item.nbt.as_ref().and_then(|n| n.get_compound("EntityTag")) {
                let get_b = |k: &str| -> Option<bool> {
                    etag.get(k).and_then(NbtTag::as_i32_lossy).map(|v| v != 0)
                };
                if let Some(v) = get_b("Small") {
                    stand.small = v;
                }
                if let Some(v) = get_b("ShowArms") {
                    stand.show_arms = v;
                }
                if let Some(v) = get_b("NoBasePlate") {
                    stand.no_base_plate = v;
                }
                if let Some(v) = get_b("Marker") {
                    stand.marker = v;
                }
                if let Some(v) = get_b("Invisible") {
                    stand.invisible = v;
                }
                if let Some(v) = get_b("NoGravity") {
                    stand.no_gravity = v;
                }
                if let Some(v) = etag.get("DisabledSlots").and_then(NbtTag::as_i32_lossy) {
                    stand.disabled_slots = v;
                }
                if let Some(eq_list) = etag.get_list("Equipment") {
                    for (i, item_tag) in eq_list.iter().take(5).enumerate() {
                        if let NbtTag::Compound(ic) = item_tag {
                            stand.equipment[i] = item_stack_from_nbt(ic);
                        }
                    }
                }
                if let Some(pose) = etag.get_compound("Pose") {
                    let read_vec3 = |k: &str| -> Option<[f32; 3]> {
                        let l = pose.get_list(k)?;
                        if l.len() >= 3 {
                            let to_f = |t: &NbtTag| -> Option<f32> {
                                match t {
                                    NbtTag::Float(v) => Some(*v),
                                    NbtTag::Double(v) => Some(*v as f32),
                                    NbtTag::Int(v) => Some(*v as f32),
                                    NbtTag::Short(v) => Some(f32::from(*v)),
                                    NbtTag::Byte(v) => Some(f32::from(*v)),
                                    _ => None,
                                }
                            };
                            Some([to_f(&l[0])?, to_f(&l[1])?, to_f(&l[2])?])
                        } else {
                            None
                        }
                    };
                    if let Some(p) = read_vec3("Head") {
                        stand.head_pose = p;
                    }
                    if let Some(p) = read_vec3("Body") {
                        stand.body_pose = p;
                    }
                    if let Some(p) = read_vec3("LeftArm") {
                        stand.left_arm_pose = p;
                    }
                    if let Some(p) = read_vec3("RightArm") {
                        stand.right_arm_pose = p;
                    }
                    if let Some(p) = read_vec3("LeftLeg") {
                        stand.left_leg_pose = p;
                    }
                    if let Some(p) = read_vec3("RightLeg") {
                        stand.right_leg_pose = p;
                    }
                }
            }
            broadcast_dim(
                players,
                dimension,
                &pkt_spawn_object(entity_id, 78, sx, sy, sz, 0.0, stand_yaw, 0, 0.0, 0.0, 0.0),
            );
            broadcast_dim(players, dimension, &pkt_entity_metadata_armor_stand(&stand));
            for (slot_i, eq) in stand.equipment.iter().enumerate() {
                if eq.is_some() {
                    broadcast_dim(
                        players,
                        dimension,
                        &pkt_entity_equipment(entity_id, slot_i as i16, eq.as_ref()),
                    );
                }
            }
            world.armor_stands.push(stand);
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(416).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        // Spawn Egg (383) right-click on block (`ItemMonsterPlacer.java:64-83`):
        // top of Fence gets `+0.5` Y offset, and renamed egg copies `display.Name` to the spawned mob!
        383 => {
            let mtype = (item.damage & 0xFF) as u8;
            let y_off = if face == 1 && matches!(clicked_id, 85 | 113 | 188..=192) {
                0.5
            } else {
                0.0
            };
            if let Some(meid) = spawn_server_mob_in_dim(
                mtype,
                dimension,
                f64::from(target.x) + 0.5,
                f64::from(target.y) + y_off,
                f64::from(target.z) + 0.5,
                world,
                players,
                next_entity_id,
            ) {
                if let Some(cname) = item
                    .nbt
                    .as_ref()
                    .and_then(|n| n.get_compound("display"))
                    .and_then(|d| d.get_string("Name"))
                    .filter(|s| !s.is_empty())
                {
                    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == meid) {
                        m.custom_name = Some(cname.to_string());
                    }
                    broadcast_dim(players, dimension, &pkt_entity_metadata_custom_name(meid, cname));
                }
                if let Some(p) = players.get_mut(&conn_id) {
                    *p.stats_use_item.entry(383).or_insert(0) += 1;
                }
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
            }
        }
        _ => {}
    }
}

/// Exact vanilla 1.8.9 `ItemBlock.setTileEntityNBT` (`ItemBlock.java:64-94`):
/// applies `item.nbt["BlockEntityTag"]` to the placed TileEntity at `(dim, pos)`, enforcing
/// `allow_cheats` on privileged TileEntities (`Control` Command Block & `Sign` per `func_183000_F()`),
/// stamping coordinates `(x, y, z)` + `"id"`, and broadcasting `S33`/`S35` visual updates.
/// Returns `true` if a `BlockEntityTag` was successfully applied.
pub(crate) fn apply_item_block_entity_tag(
    dimension: i32,
    pos: BlockPos,
    block_id: u16,
    item: &ItemStack,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    let Some(be_tag) = item
        .nbt
        .as_ref()
        .and_then(|n| n.get_compound("BlockEntityTag"))
    else {
        return false;
    };
    let (te_id, requires_op) = match block_id {
        54 | 146 => ("Chest", false),
        61 | 62 => ("Furnace", false),
        23 => ("Trap", false),
        158 => ("Dropper", false),
        154 => ("Hopper", false),
        117 => ("Cauldron", false),
        138 => ("Beacon", false),
        116 => ("EnchantTable", false),
        52 => ("MobSpawner", false),
        137 => ("Control", true),
        63 | 68 => ("Sign", true),
        84 => ("RecordPlayer", false),
        25 => ("Music", false),
        140 => ("FlowerPot", false),
        _ => return false,
    };
    if requires_op && !world.config.allow_cheats {
        return false;
    }

    let dim_i8 = dimension as i8;
    let key = (dim_i8, pos);
    // Clear any stale entries at this position before importing the new BlockEntityTag.
    world.tile_inventories.remove(&key);
    world.tile_custom_names.remove(&key);
    world.tile_locks.remove(&key);
    world.furnaces.remove(&key);
    world.brewing_stands.remove(&key);
    world.beacons.remove(&key);
    world.command_blocks.remove(&key);
    world.command_block_meta.remove(&key);
    world.sign_lines.remove(&key);
    world.mob_spawners.remove(&key);
    world.jukeboxes.remove(&key);
    world.jukebox_record_items.remove(&key);
    world.note_pitches.remove(&key);
    world.flower_pots.remove(&key);

    let mut te = be_tag.clone();
    te.set_string("id", te_id);
    te.set_int("x", pos.x);
    te.set_int("y", pos.y);
    te.set_int("z", pos.z);
    world.import_mca_tile_entities(dim_i8, &[te.clone()]);
    world.mark_chunk_dirty_at(dim_i8, pos);

    match te_id {
        "Sign" => {
            if let Some(lines) = world.sign_lines.get(&key) {
                broadcast_dim(players, dimension, &pkt_update_sign(pos, lines));
            }
        }
        "MobSpawner" => {
            broadcast_dim(players, dimension, &pkt_update_tile_entity(pos, 1, Some(&te)));
        }
        "Control" => {
            broadcast_dim(players, dimension, &pkt_update_tile_entity(pos, 2, Some(&te)));
        }
        "Beacon" => {
            broadcast_dim(players, dimension, &pkt_update_tile_entity(pos, 3, Some(&te)));
        }
        "FlowerPot" => {
            broadcast_dim(players, dimension, &pkt_update_tile_entity(pos, 5, Some(&te)));
        }
        _ => {}
    }
    true
}

/// Vanilla 1.8.9 `ItemBucket.tryPlaceContainedLiquid` (`ItemBucket.java:92-121`), shared by
/// both player bucket use and Dispenser bucket dispensing (`Bootstrap.java:214-231`):
/// allows placing into Air OR any `!Material.isSolid()` block (breaking & dropping non-liquid non-solid blocks
/// like torches, redstone dust, crops, rails, carpets, flowers, and buttons), calls `check_lava_mixing_in_dim`,
/// enqueues fluid tick, and runs `on_block_changed_in_dim`!
pub(crate) fn try_place_bucket_liquid_in_dim(
    dimension: i32,
    pos: BlockPos,
    is_water: bool,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    if !(0..256).contains(&pos.y) {
        return false;
    }
    let existing = world.get_block_in_dim(dimension, pos);
    let existing_block_id = existing >> 4;
    let is_non_solid = existing_block_id == 0 || !valkyria_world::interactions::is_material_solid(existing);
    if !is_non_solid {
        return false;
    }
    if is_water && dimension == -1 {
        // Water evaporates in the Nether with fizz + 8 SMOKE_LARGE particles (`ItemBucket.java:101-109`)!
        let pitch = 2.6 + (world.rng.next_float() - world.rng.next_float()) * 0.8;
        broadcast_sound_near(
            players,
            dimension,
            "random.fizz",
            f64::from(pos.x) + 0.5,
            f64::from(pos.y) + 0.5,
            f64::from(pos.z) + 0.5,
            0.5,
            pitch,
        );
        for _ in 0..8 {
            let px = f64::from(pos.x) + world.rng.next_double();
            let py = f64::from(pos.y) + world.rng.next_double();
            let pz = f64::from(pos.z) + world.rng.next_double();
            broadcast_dim(
                players,
                dimension,
                &pkt_particles(
                    12,
                    false,
                    px as f32,
                    py as f32,
                    pz as f32,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1,
                    &[],
                ),
            );
        }
        return true;
    }

    // Vanilla `ItemBucket.java:111-113`: destroy & drop non-solid, non-liquid blocks (torches, redstone, crops, rails, carpets, flowers, buttons)!
    if existing_block_id != 0 && !matches!(existing_block_id, 8..=11) {
        let effect_data = (i32::from(existing & 0x0F) << 12) | i32::from(existing_block_id & 0x0FFF);
        broadcast_effect_near(players, dimension, EFFECT_BLOCK_BREAK, pos, effect_data);
        let _ = wash_away_block_for_fluid(dimension, pos, existing, true, world, players, next_entity_id);
    }

    let fluid_state = if is_water { 8 << 4 } else { 10 << 4 };
    world.set_block_in_dim(dimension, pos, fluid_state);
    broadcast_dim(players, dimension, &pkt_block_change(pos, fluid_state));
    if !is_water {
        let _ = check_lava_mixing_in_dim(dimension, pos, world, players);
    }
    enqueue_fluid_pos_in_dim(
        dimension,
        pos,
        if is_water {
            5
        } else if dimension == -1 {
            10
        } else {
            30
        },
        world,
    );
    on_block_changed_in_dim(dimension, pos, world, players, next_entity_id);
    true
}
