use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::{
    MOB_ID_COW, MOB_ID_CREEPER, MOB_ID_PIG, MOB_ID_SHEEP, MOB_ID_SPIDER, MOB_ID_VILLAGER,
    MOB_ID_ZOMBIE,
};
use valkyria_nbt::combat_and_enchants::{
    CreatureAttribute, CritConditions, DamageSourceKind, EnchantmentId, MeleeAttackContext,
    applied_enchantment_level, compute_knockback_impulse, compute_melee_damage_with_attributes, signed_potion_level,
};
use valkyria_nbt::{ItemStack, is_axe, is_pickaxe, is_shovel, is_sword};

use super::spawning::spawn_server_mob_in_dim_plain;
use super::specs::{horse_food_effect, pkt_md_horse, wolf_meat_heal_amount};
use crate::*;

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn handle_use_entity(
    conn_id: u64,
    target_id: i32,
    action: i32,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    handle_use_entity_at(conn_id, target_id, action, None, world, players, next_entity_id);
}

pub(crate) fn handle_use_entity_at(
    conn_id: u64,
    target_id: i32,
    action: i32,
    hit_vec: Option<[f32; 3]>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    // action == 2 (INTERACT_AT): exact vanilla `NetHandlerPlayServer.java:743-744` +
    // `EntityArmorStand.interactAt` (`EntityArmorStand.java:268-358`)!
    if action == 2 {
        let Some((pdim, pgamemode, px, py, pz, peye_h, held_slot_idx, held_item)) =
            players.get(&conn_id).and_then(|p| {
                if p.is_dead || p.gamemode == 3 {
                    None
                } else {
                    Some((
                        p.dimension,
                        p.gamemode,
                        p.x,
                        p.y,
                        p.z,
                        p.eye_height(),
                        36 + (p.held_slot as usize).min(8),
                        p.held_item().cloned(),
                    ))
                }
            })
        else {
            return;
        };
        let Some(aidx) = world
            .armor_stands
            .iter()
            .position(|a| a.dimension == pdim && a.entity_id == target_id)
        else {
            return;
        };
        if world.armor_stands[aidx].marker {
            return;
        }
        let (ax, ay, az) = (
            world.armor_stands[aidx].x,
            world.armor_stands[aidx].y,
            world.armor_stands[aidx].z,
        );
        let dsq = (ax - px).powi(2) + (ay - py).powi(2) + (az - pz).powi(2);
        let limit = if has_line_of_sight_in_dim(world, pdim, [px, py + peye_h, pz], [ax, ay + 1.0, az]) {
            36.0
        } else {
            9.0
        };
        if dsq >= limit {
            return;
        }
        let hit_y = f64::from(hit_vec.map(|v| v[1]).unwrap_or(0.0));
        let has_held = held_item.is_some();
        let target_slot: usize = match held_item.as_ref().map(|s| s.item_id) {
            Some(301 | 305 | 309 | 313 | 317) => 1, // Boots
            Some(300 | 304 | 308 | 312 | 316) => 2, // Leggings
            Some(299 | 303 | 307 | 311 | 315) => 3, // Chestplate
            Some(298 | 302 | 306 | 310 | 314 | 397 | 86) => 4, // Helmet, Skull, Pumpkin
            _ => 0,                                 // Hand
        };
        let stand = &world.armor_stands[aidx];
        let small = stand.small;
        let scaled_y = if small { hit_y * 2.0 } else { hit_y };
        let mut clicked_slot: usize = if scaled_y >= 0.1
            && scaled_y < 0.1 + if small { 0.8 } else { 0.45 }
            && stand.equipment[1].is_some()
        {
            1
        } else if scaled_y >= 0.9 + if small { 0.3 } else { 0.0 }
            && scaled_y < 0.9 + if small { 1.0 } else { 0.7 }
            && stand.equipment[3].is_some()
        {
            3
        } else if scaled_y >= 0.4
            && scaled_y < 0.4 + if small { 1.0 } else { 0.8 }
            && stand.equipment[2].is_some()
        {
            2
        } else if scaled_y >= 1.6 && stand.equipment[4].is_some() {
            4
        } else {
            0
        };
        let has_clicked = stand.equipment[clicked_slot].is_some();
        let disabled = stand.disabled_slots;
        if (disabled & (1 << clicked_slot)) != 0 || (disabled & (1 << target_slot)) != 0 {
            clicked_slot = target_slot;
            if (disabled & (1 << target_slot)) != 0 {
                if (disabled & 1) != 0 {
                    return;
                }
                clicked_slot = 0;
            }
        }
        if has_held && target_slot == 0 && !stand.show_arms {
            return;
        }
        let chosen_slot = if has_held {
            Some(target_slot)
        } else if has_clicked {
            Some(clicked_slot)
        } else {
            None
        };
        if let Some(slot) = chosen_slot {
            let existing = world.armor_stands[aidx].equipment[slot].clone();
            if existing.is_some() && (disabled & (1 << (slot + 8))) != 0 {
                return;
            }
            if existing.is_none() && (disabled & (1 << (slot + 16))) != 0 {
                return;
            }
            let is_creative = pgamemode == 1;
            let mut changed = false;
            if is_creative && existing.is_none() && held_item.is_some() {
                if let Some(mut copy) = held_item {
                    copy.count = 1;
                    world.armor_stands[aidx].equipment[slot] = Some(copy);
                    changed = true;
                }
            } else if held_item.as_ref().is_none_or(|h| h.count <= 1) {
                world.armor_stands[aidx].equipment[slot] = held_item;
                if let Some(p) = players.get_mut(&conn_id) {
                    p.inventory[held_slot_idx] = existing;
                    p.send(pkt_set_slot(0, held_slot_idx as i16, p.inventory[held_slot_idx].as_ref()));
                }
                changed = true;
            } else if existing.is_none()
                && let Some(mut copy) = held_item
            {
                copy.count = 1;
                world.armor_stands[aidx].equipment[slot] = Some(copy);
                if let Some(p) = players.get_mut(&conn_id) {
                    if let Some(h) = p.inventory[held_slot_idx].as_mut() {
                        h.count = h.count.saturating_sub(1);
                        if h.count == 0 {
                            p.inventory[held_slot_idx] = None;
                        }
                    }
                    p.send(pkt_set_slot(0, held_slot_idx as i16, p.inventory[held_slot_idx].as_ref()));
                }
                changed = true;
            }
            if changed {
                let new_eq = world.armor_stands[aidx].equipment[slot].clone();
                world.mark_chunk_dirty_at(
                    pdim as i8,
                    BlockPos::new(ax.floor() as i32, ay.floor() as i32, az.floor() as i32),
                );
                broadcast_dim(
                    players,
                    pdim,
                    &pkt_entity_equipment(target_id, slot as i16, new_eq.as_ref()),
                );
            }
        }
        return;
    }

    // action == 0 (INTERACT): Vehicles, Sheep, Cow, Mooshroom, Villager, Taming, Leads!
    // Vanilla 1.8.9 sends BOTH INTERACT_AT (2) and INTERACT (0) on every entity right-click;
    // only ArmorStands consume INTERACT_AT (2), whereas regular mobs handle INTERACT (0) only!
    if action == 0 {
        let Some((peid, pdim, pgamemode, px, py, pz, held_slot_idx, held_item)) =
            players.get(&conn_id).and_then(|p| {
                if p.is_dead {
                    None
                } else {
                    Some((
                        p.entity_id,
                        p.dimension,
                        p.gamemode,
                        p.x,
                        p.y,
                        p.z,
                        36 + (p.held_slot as usize).min(8),
                        p.held_item().cloned(),
                    ))
                }
            })
        else {
            return;
        };

        // Exact vanilla `EntityMinecartContainer.interactFirst`: Spectators CAN peek Chest/Hopper Minecarts!
        if pgamemode == 3 {
            if let Some(v) = world
                .vehicles
                .iter()
                .find(|v| v.entity_id == target_id && v.dimension == pdim)
                && (v.x - px).powi(2) + (v.y - py).powi(2) + (v.z - pz).powi(2) <= 36.0
                && matches!(v.kind, VehicleKind::ChestMinecart | VehicleKind::HopperMinecart)
            {
                let (gui_type, title, slots_len) = if v.kind == VehicleKind::ChestMinecart {
                    ("minecraft:chest", r#"{"translate":"entity.MinecartChest.name"}"#, 27usize)
                } else {
                    ("minecraft:hopper", r#"{"translate":"entity.MinecartHopper.name"}"#, 5usize)
                };
                close_prev_window_for_container_switch(conn_id, world, players, Some(next_entity_id));
                if let Some(p) = players.get_mut(&conn_id) {
                    let wid = p.allocate_window_id();
                    let dimension = p.dimension as i8;
                    p.open_window = Some(OpenContainer {
                        window_id: wid,
                        dimension: dimension,
                        kind: OpenContainerKind::Vehicle(target_id),
                        upper_len: slots_len,
                    });
                    p.send(pkt_open_window(wid, gui_type, title, slots_len as u8));
                    let items = collect_open_window_items(p, world);
                    p.send(pkt_window_items(wid, &items));
                }
            }
            return;
        }

        // 0a. EntityItemFrame (`Object(71)`): empty + holding item -> store 1-count copy & attach map pin if `358`;
        // occupied -> rotate `(rotation + 1) % 8`, broadcast S1C, update comparators (`EntityItemFrame.java:172-186`).
        if let Some(fidx) = world
            .item_frames
            .iter()
            .position(|f| f.dimension == pdim && f.entity_id == target_id)
        {
            let fc = world.item_frames[fidx].center_pos();
            if (fc[0] - px).powi(2) + (fc[1] - py).powi(2) + (fc[2] - pz).powi(2) <= 36.0 {
                if world.item_frames[fidx].item.is_none() {
                    if let Some(mut held) = held_item {
                        held.count = 1;
                        let map_id_opt = (held.item_id == 358).then_some(held.damage);
                        let fpos = world.item_frames[fidx].hanging_pos;
                        let fdir = world.item_frames[fidx].facing;
                        let frot = world.item_frames[fidx].rotation;
                        world.item_frames[fidx].item = Some(held.clone());
                        world
                            .dirty_chunks
                            .insert((pdim as i8, fpos.x >> 4, fpos.z >> 4));
                        broadcast_dim(
                            players,
                            pdim,
                            &pkt_entity_metadata_item_frame(target_id, Some(&held), frot),
                        );
                        consume_held_item_in_survival(conn_id, held_slot_idx, players);
                        update_comparators_around_in_dim(pdim, fpos, world, players);
                        if let Some(map_id) = map_id_opt {
                            let time_of_day = world.time_of_day;
                            let map = world.ensure_map_exists(map_id, pdim);
                            if map.dimension == pdim as i8 {
                                map.update_decoration(
                                    1,
                                    time_of_day,
                                    &format!("frame-{target_id}"),
                                    f64::from(fpos.x),
                                    f64::from(fpos.z),
                                    f64::from(fdir & 3) * 90.0,
                                );
                            }
                            let dim_viewers: Vec<u64> = players
                                .iter()
                                .filter(|(_, pl)| pl.dimension == pdim)
                                .map(|(&cid, _)| cid)
                                .collect();
                            for cid in dim_viewers {
                                map.ensure_viewer(cid);
                                if let Some(pkt) = map.build_update_packet(map_id, cid, true)
                                    && let Some(pl) = players.get(&cid)
                                {
                                    pl.send(pkt);
                                }
                            }
                        }
                    }
                } else {
                    world.item_frames[fidx].rotation =
                        (world.item_frames[fidx].rotation + 1) % 8;
                    let fpos = world.item_frames[fidx].hanging_pos;
                    let frot = world.item_frames[fidx].rotation;
                    let item_clone = world.item_frames[fidx].item.clone();
                    world
                        .dirty_chunks
                        .insert((pdim as i8, fpos.x >> 4, fpos.z >> 4));
                    broadcast_dim(
                        players,
                        pdim,
                        &pkt_entity_metadata_item_frame(target_id, item_clone.as_ref(), frot),
                    );
                    update_comparators_around_in_dim(pdim, fpos, world, players);
                }
            }
            return;
        }

        // 0. EntityLeashKnot (`Object(77)`): tie player-leashed mobs within ±7.0 blocks (`ItemLead.java:37-44`);
        // if none were tied, untie all mobs on this knot, remove knot, broadcast S13, and drop Leads only if `!is_creative` (`EntityLeashKnot.java:96-108`).
        if let Some((kdim, kpos, keid)) = world.leash_knots.iter().find_map(|(&(kdim, kpos), &keid)| {
            (i32::from(kdim) == pdim && keid == target_id).then_some((kdim, kpos, keid))
        }) {
            let kx = f64::from(kpos.x) + 0.5;
            let ky = f64::from(kpos.y) + 0.5;
            let kz = f64::from(kpos.z) + 0.5;
            if (kx - px).powi(2) + (ky - py).powi(2) + (kz - pz).powi(2) <= 36.0 {
                let leashed_indices: Vec<usize> = world
                    .mobs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, m)| {
                        (m.dimension == pdim
                            && m.leashed_to_player == Some(conn_id)
                            && (m.x - kx).abs() <= 7.0
                            && (m.y - ky).abs() <= 7.0
                            && (m.z - kz).abs() <= 7.0)
                            .then_some(i)
                    })
                    .collect();
                if !leashed_indices.is_empty() {
                    for idx in leashed_indices {
                        let meid = world.mobs[idx].entity_id;
                        world.mobs[idx].leashed_to_player = None;
                        world.mobs[idx].leashed_to_fence = Some((kpos, keid));
                        broadcast_dim(players, pdim, &pkt_entity_attach(meid, keid, true));
                    }
                } else {
                    world.leash_knots.remove(&(kdim, kpos));
                    let mut untied = 0usize;
                    for m in &mut world.mobs {
                        if m.dimension == pdim && m.leashed_to_fence == Some((kpos, keid)) {
                            m.leashed_to_fence = None;
                            broadcast_dim(players, pdim, &pkt_entity_attach(m.entity_id, -1, true));
                            untied += 1;
                        }
                    }
                    broadcast_dim(players, pdim, &pkt_destroy_entities(&[keid]));
                    if pgamemode != 1 {
                        for _ in 0..untied {
                            spawn_dropped_item_at_in_dim(
                                pdim,
                                kx,
                                ky,
                                kz,
                                ItemStack::new(420, 1, 0),
                                10,
                                world,
                                players,
                                next_entity_id,
                            );
                        }
                    }
                }
            }
            return;
        }

        // 1. Vehicle interactions (`Boat`, `Minecart`, `ChestMinecart`, `FurnaceMinecart`, `HopperMinecart`)
        if let Some(vidx) = world
            .vehicles
            .iter()
            .position(|v| v.entity_id == target_id && v.dimension == pdim)
        {
            let (vdim, vx, vy, vz, vkind, rider_cid, rider_mid) = {
                let v = &world.vehicles[vidx];
                (v.dimension, v.x, v.y, v.z, v.kind, v.rider_conn_id, v.rider_mob_id)
            };
            if (vx - px).powi(2) + (vy - py).powi(2) + (vz - pz).powi(2) <= 36.0 {
                match vkind {
                    VehicleKind::Boat | VehicleKind::Minecart => {
                        if rider_cid == Some(conn_id) {
                            // Vanilla `EntityBoat.interactFirst` / `EntityMinecartEmpty.interactFirst`:
                            // right-clicking an already-ridden Boat/Minecart dismounts cleanly!
                            world.vehicles[vidx].rider_conn_id = None;
                            if let Some(p) = players.get_mut(&conn_id) {
                                p.riding_entity_id = None;
                            }
                            if let Some(ex) = world.vehicle_extra.get_mut(&target_id) {
                                ex.steer_forward = 0.0;
                                ex.steer_strafe = 0.0;
                            }
                            broadcast_dim(players, vdim, &pkt_entity_attach(peid, -1, false));
                        } else if rider_cid.is_none() && rider_mid.is_none() {
                            world.vehicles[vidx].rider_conn_id = Some(conn_id);
                            if let Some(p) = players.get_mut(&conn_id) {
                                p.riding_entity_id = Some(target_id);
                                p.x = vx;
                                p.y = vy + 0.35;
                                p.z = vz;
                            }
                            broadcast_dim(players, vdim, &pkt_entity_attach(peid, target_id, false));
                        }
                    }
                    VehicleKind::ChestMinecart => {
                        close_prev_window_for_container_switch(
                            conn_id,
                            world,
                            players,
                            Some(next_entity_id),
                        );
                        if let Some(p) = players.get_mut(&conn_id) {
                            let wid = p.allocate_window_id();
                            let dimension = p.dimension as i8;
                            p.open_window = Some(OpenContainer {
                                window_id: wid,
                                dimension: dimension,
                                kind: OpenContainerKind::Vehicle(target_id),
                                upper_len: 27,
                            });
                            p.send(pkt_open_window(
                                wid,
                                "minecraft:chest",
                                r#"{"translate":"entity.MinecartChest.name"}"#,
                                27,
                            ));
                            let items = collect_open_window_items(p, world);
                            p.send(pkt_window_items(wid, &items));
                        }
                    }
                    VehicleKind::HopperMinecart => {
                        close_prev_window_for_container_switch(
                            conn_id,
                            world,
                            players,
                            Some(next_entity_id),
                        );
                        if let Some(p) = players.get_mut(&conn_id) {
                            let wid = p.allocate_window_id();
                            let dimension = p.dimension as i8;
                            p.open_window = Some(OpenContainer {
                                window_id: wid,
                                dimension: dimension,
                                kind: OpenContainerKind::Vehicle(target_id),
                                upper_len: 5,
                            });
                            p.send(pkt_open_window(
                                wid,
                                "minecraft:hopper",
                                r#"{"translate":"entity.MinecartHopper.name"}"#,
                                5,
                            ));
                            let items = collect_open_window_items(p, world);
                            p.send(pkt_window_items(wid, &items));
                        }
                    }
                    VehicleKind::FurnaceMinecart => {
                        // Exact vanilla `EntityMinecartFurnace.interactFirst` (`EntityMinecartFurnace.java:113-126`):
                        // coal (`263`) adds 3600 fuel ticks; right-clicking even WITHOUT coal updates `pushX`/`pushZ`
                        // to push away from the clicking player (allowing direction reversal without spending coal).
                        if held_item.as_ref().is_some_and(|s| s.item_id == 263) {
                            let v = &mut world.vehicles[vidx];
                            let was_powered = v.fuel_ticks > 0;
                            v.fuel_ticks = v.fuel_ticks.saturating_add(3600);
                            let ex = world.vehicle_extra.entry(target_id).or_default();
                            ex.furnace_powered = true;
                            if !was_powered {
                                broadcast_dim(
                                    players,
                                    vdim,
                                    &pkt_entity_metadata_byte(target_id, 16, 1),
                                );
                            }
                            consume_held_item_in_survival(conn_id, held_slot_idx, players);
                        }
                        let ex = world.vehicle_extra.entry(target_id).or_default();
                        ex.push_x = vx - px;
                        ex.push_z = vz - pz;
                    }
                    VehicleKind::TntMinecart | VehicleKind::CommandBlockMinecart => {}
                }
            }
            return;
        }

        // 2. Mob interactions (within 6 blocks): Lead, Taming, Breeding, Sheep+Shears/Dye, Cow+Bucket, Mooshroom+Bowl, Creeper+Flint&Steel, Horse, Villager
        let Some(midx) = world
            .mobs
            .iter()
            .position(|m| m.entity_id == target_id && m.dimension == pdim && m.hp > 0.0)
        else {
            return;
        };
        let (
            mtype,
            mdim,
            mx,
            my,
            mz,
            mhp,
            mcolor,
            msheared,
            mbaby,
            mtamed,
            msitting,
            min_love,
            mcooldown,
            mleashed_by,
        ) = {
            let m = &world.mobs[midx];
            (
                m.mob_type,
                m.dimension,
                m.x,
                m.y,
                m.z,
                m.hp,
                m.sheep_color,
                m.sheared,
                m.is_baby,
                m.tamed,
                m.sitting,
                m.in_love_ticks,
                m.breed_cooldown,
                m.leashed_to_player,
            )
        };
        if (mx - px).powi(2) + (my - py).powi(2) + (mz - pz).powi(2) > 36.0 {
            return;
        }
        let is_owner = {
            let p_uuid = players.get(&conn_id).map(|p| p.uuid_str.as_str());
            let m = &world.mobs[midx];
            m.owner_conn_id == Some(conn_id)
                || (m.owner_uuid.is_some() && m.owner_uuid.as_deref() == p_uuid)
                || (m.owner_conn_id.is_none() && m.owner_uuid.is_none())
        };

        // Name Tag (421): apply `display.Name` to mob, mark `persistent = true`, broadcast S1C(2 & 3 with always_show = false, `ItemNameTag.java:19`), consume 1 in survival!
        if let Some(ref st) = held_item
            && st.item_id == 421
            && let Some(custom_name) = st
                .nbt
                .as_ref()
                .and_then(|n| n.get_compound("display"))
                .and_then(|d| d.get_string("Name"))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        {
            world.mobs[midx].custom_name = Some(custom_name.clone());
            world.mobs[midx].persistent = true;
            broadcast_dim(
                players,
                mdim,
                &pkt_entity_metadata_custom_name_visible(target_id, &custom_name, false),
            );
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            return;
        }

        let wolf_is_angry = mtype == 95
            && (world.mobs[midx].last_attacker.is_some()
                || world
                    .mob_extra
                    .get(&target_id)
                    .is_some_and(|e| e.wolf_angry)
                || world
                    .mob_ai
                    .get(&target_id)
                    .is_some_and(|ai| ai.attack_target.is_some()));

        // Lead (420): unleash if already leashed by this player (no Lead drop in Creative!),
        // or leash eligible non-hostile mob (`EntityLiving.allowLeashing`: not already leashed to player/fence,
        // non-hostile, not angry Wolf `EntityWolf.java:441`, not undead Horse `EntityHorse.java:226`, not non-owned tamed pet).
        if mleashed_by == Some(conn_id) {
            world.mobs[midx].leashed_to_player = None;
            broadcast_dim(players, mdim, &pkt_entity_attach(target_id, -1, true));
            if pgamemode != 1 {
                spawn_dropped_item_at_in_dim(
                    mdim,
                    mx,
                    my + 0.5,
                    mz,
                    ItemStack::new(420, 1, 0),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
            return;
        }
        if held_item.as_ref().is_some_and(|s| s.item_id == 420) {
            let is_hostile = mob_spec(mtype).is_none_or(|s| s.hostile);
            let is_undead_horse = mtype == 100 && matches!(world.mobs[midx].cat_type, 3 | 4);
            let allow_leash = mleashed_by.is_none()
                && world.mobs[midx].leashed_to_fence.is_none()
                && !is_hostile
                && !wolf_is_angry
                && !is_undead_horse
                && !matches!(mtype, 57 | 58 | 63 | 64 | 65 | 120)
                && (!mtamed || is_owner);
            if allow_leash {
                world.mobs[midx].leashed_to_player = Some(conn_id);
                world.mobs[midx].leashed_to_fence = None;
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
                broadcast_dim(players, mdim, &pkt_entity_attach(target_id, peid, true));
                return;
            }
        }

        // Exact vanilla `EntityAgeable.interact` (`EntityAgeable.java:25-54`):
        // right-clicking an ageable mob with its matching Spawn Egg (`383`, damage == mob_type)
        // spawns a baby (`growingAge = -24000`), transfers custom display name if present, and consumes 1 egg in Survival!
        if let Some(ref st) = held_item
            && st.item_id == 383
            && (st.damage & 0xFF) as u8 == mtype
            && matches!(mtype, 90 | 91 | 92 | 93 | 95 | 96 | 98 | 100 | 101 | 120)
        {
            let (parent_color, parent_cat) = {
                let pm = &world.mobs[midx];
                (pm.sheep_color, pm.cat_type)
            };
            let parent_horse_var = world
                .mob_extra
                .get(&target_id)
                .map(|e| e.horse_variant)
                .unwrap_or(0);
            let custom_name = st
                .nbt
                .as_ref()
                .and_then(|n| n.get_compound("display"))
                .and_then(|d| d.get_string("Name"))
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if let Some(baby_eid) =
                spawn_server_mob_in_dim_plain(mtype, mdim, mx, my, mz, world, players, next_entity_id)
            {
                if let Some(baby) = world.mobs.iter_mut().find(|m| m.entity_id == baby_eid) {
                    baby.is_baby = true;
                    baby.growth_ticks = -24_000;
                    baby.yaw = 0.0;
                    baby.head_yaw = 0.0;
                    baby.pitch = 0.0;
                    baby.sheep_color = parent_color;
                    baby.cat_type = parent_cat;
                    if let Some(ref cname) = custom_name {
                        baby.custom_name = Some(cname.clone());
                        baby.persistent = true;
                    }
                }
                if matches!(mtype, 100 | 120) {
                    world.mob_extra.entry(baby_eid).or_default().horse_variant = parent_horse_var;
                }
                broadcast_dim(players, mdim, &pkt_entity_metadata_byte(baby_eid, 12, 0xFF));
                if mtype == 91 {
                    broadcast_dim(
                        players,
                        mdim,
                        &pkt_entity_metadata_byte(baby_eid, 16, parent_color & 0x0F),
                    );
                } else if mtype == 120 {
                    broadcast_dim(
                        players,
                        mdim,
                        &pkt_md_int(baby_eid, 16, parent_horse_var.rem_euclid(5)),
                    );
                } else if mtype == 100 {
                    broadcast_dim(
                        players,
                        mdim,
                        &pkt_entity_metadata_byte(baby_eid, 19, parent_cat),
                    );
                    broadcast_dim(players, mdim, &pkt_md_int(baby_eid, 20, parent_horse_var));
                } else if mtype == 101 {
                    broadcast_dim(
                        players,
                        mdim,
                        &pkt_entity_metadata_byte(baby_eid, 18, parent_cat),
                    );
                }
                if let Some(ref cname) = custom_name {
                    broadcast_dim(
                        players,
                        mdim,
                        &pkt_entity_metadata_custom_name_visible(baby_eid, cname, false),
                    );
                }
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
            }
            return;
        }

        // Creeper (50) + Flint & Steel (259) -> forced ignition (`EntityCreeper.java:184-195`)!
        if mtype == MOB_ID_CREEPER && held_item.as_ref().is_some_and(|s| s.item_id == 259) {
            world.mobs[midx].boost_ticks = 1; // forced ignite flag (`hasIgnited`)
            world.mob_extra.entry(target_id).or_default().creeper_swelling = true;
            let pitch = world.rng.next_float() * 0.4 + 0.8;
            broadcast_sound_near(players, mdim, "fire.ignite", mx, my, mz, 1.0, pitch);
            broadcast_dim(players, mdim, &pkt_entity_metadata_byte(target_id, 16, 1));
            broadcast_dim(players, mdim, &pkt_entity_metadata_byte(target_id, 18, 1));
            damage_held_tool_in_survival(conn_id, 1, world, players);
            return;
        }

        // Taming: Untamed non-angry Wolf (95) + Bone (352) OR Untamed Ocelot (98) + Raw Fish (349)
        // (`EntityOcelot.java:167`: Ocelot requires `< 3.0` blocks AND active `aiTempt`!).
        let ocelot_tame_ok = mtype == 98
            && held_item.as_ref().is_some_and(|s| s.item_id == 349)
            && (mx - px).powi(2) + (my - py).powi(2) + (mz - pz).powi(2) < 9.0
            && world
                .mob_ai
                .get(&target_id)
                .is_some_and(|ai| ai.tasks.is_goal_active(|g| matches!(g, VanillaAiGoal::Tempt { .. })));
        if !mtamed
            && !wolf_is_angry
            && ((mtype == 95 && held_item.as_ref().is_some_and(|s| s.item_id == 352))
                || ocelot_tame_ok)
        {
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            if world.rng.next_int(3) == 0 {
                let owner_uuid = players.get(&conn_id).map(|p| p.uuid_str.clone());
                let cat_skin = if mtype == 98 {
                    (1 + world.rng.next_int(3)) as u8
                } else {
                    0
                };
                if let Some(ai) = world.mob_ai.get_mut(&target_id) {
                    ai.attack_target = None;
                    ai.revenge_target = None;
                }
                let (collar, hp) = {
                    let m = &mut world.mobs[midx];
                    m.tamed = true;
                    m.sitting = true; // Vanilla `EntityWolf.java:328` / `EntityOcelot.java:209`: sit on tame!
                    m.last_attacker = None;
                    m.owner_conn_id = Some(conn_id);
                    m.owner_uuid = owner_uuid.clone();
                    if mtype == 95 {
                        m.hp = 20.0;
                    } else if mtype == 98 {
                        m.cat_type = cat_skin;
                    }
                    (m.collar_color, m.hp)
                };
                broadcast_dim(
                    players,
                    mdim,
                    &pkt_entity_metadata_tameable(target_id, true, true, owner_uuid.as_deref()),
                );
                if mtype == 95 {
                    broadcast_dim(players, mdim, &pkt_entity_metadata_health(target_id, hp));
                    broadcast_dim(players, mdim, &pkt_md_float(target_id, 18, hp));
                    broadcast_dim(players, mdim, &pkt_entity_metadata_wolf_collar(target_id, collar));
                } else if mtype == 98 {
                    broadcast_dim(players, mdim, &pkt_entity_metadata_byte(target_id, 18, cat_skin));
                }
                broadcast_dim(players, mdim, &pkt_entity_status(target_id, 7));
            } else {
                broadcast_dim(players, mdim, &pkt_entity_status(target_id, 6));
            }
            return;
        }

        // Damaged tamed Wolf (95) + Meat -> heal up to 20.0 HP and sync DW 6 & DW 18 (`EntityWolf.java:276-289`)!
        if mtype == 95
            && mtamed
            && mhp < 20.0
            && let Some(ref st) = held_item
            && let Some(heal_amt) = wolf_meat_heal_amount(st.item_id)
        {
            let new_hp = (mhp + heal_amt).min(20.0);
            world.mobs[midx].hp = new_hp;
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            broadcast_dim(players, mdim, &pkt_entity_metadata_health(target_id, new_hp));
            broadcast_dim(players, mdim, &pkt_md_float(target_id, 18, new_hp));
            broadcast_dim(
                players,
                mdim,
                &pkt_particles(
                    34,
                    false,
                    mx as f32,
                    (my + 0.8) as f32,
                    mz as f32,
                    0.3,
                    0.3,
                    0.3,
                    0.0,
                    5,
                    &[],
                ),
            );
            return;
        }

        // Dye (351) on owned tamed Wolf (95) -> set collar color (`S1C` index 20 = `EnumDyeColor.getDyeDamage()`),
        // skipping if already that color (`EntityWolf.java:314-316, 409-415`)!
        if mtype == 95
            && mtamed
            && is_owner
            && let Some(ref st) = held_item
            && st.item_id == 351
        {
            let collar = (st.damage & 0x0F) as u8;
            if world.mobs[midx].collar_color != collar {
                world.mobs[midx].collar_color = collar;
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
                broadcast_dim(players, mdim, &pkt_entity_metadata_wolf_collar(target_id, collar));
                return;
            }
        }

        // Dye (351) on un-sheared Sheep (91) -> dye wool color (`15 - dyeDamage`) and sync DW 16 (`ItemDye.java:149`)!
        if mtype == MOB_ID_SHEEP
            && !msheared
            && let Some(ref st) = held_item
            && st.item_id == 351
        {
            let new_color = (15i16 - (st.damage & 0x0F)).clamp(0, 15) as u8;
            if new_color != mcolor {
                world.mobs[midx].sheep_color = new_color;
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
                broadcast_dim(
                    players,
                    mdim,
                    &pkt_entity_metadata_sheep(target_id, new_color, msheared),
                );
                return;
            }
        }

        // Vanilla `EntityAnimal.java:126-130`: feeding breeding food to a BABY accelerates growth by 10% of remaining time!
        if mbaby
            && let Some(ref st) = held_item
            && is_breeding_food(mtype, st.item_id)
        {
            // EntityAnimal passes a whole number of seconds to EntityAgeable.
            let seconds = world.mobs[midx].growth_ticks.saturating_neg().max(0) / 20;
            let boost = (seconds as f32 * 0.1) as i32 * 20;
            world.mobs[midx].growth_ticks = (world.mobs[midx].growth_ticks + boost).min(0);
            if world.mobs[midx].growth_ticks >= 0 {
                world.mobs[midx].is_baby = false;
                broadcast_dim(players, mdim, &pkt_entity_metadata_age(target_id, 0));
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            broadcast_dim(
                players,
                mdim,
                &pkt_particles(
                    21, // VILLAGER_HAPPY
                    false,
                    mx as f32,
                    (my + 0.6) as f32,
                    mz as f32,
                    0.35,
                    0.35,
                    0.35,
                    0.0,
                    5,
                    &[],
                ),
            );
            return;
        }

        // Animal Breeding (`EntityAIMate`): feed favorite food -> `in_love_ticks = 600` + heart particles (`S2A id=34`)!
        // Feeding and eligibility to mate are separate checks. Sit/tame restrictions
        // are enforced by the mate goal, after the animal accepts food.
        if !mbaby
            && min_love == 0
            && mcooldown == 0
            && let Some(ref st) = held_item
            && is_breeding_food(mtype, st.item_id)
        {
            world.mobs[midx].in_love_ticks = 600;
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
            // Exact vanilla `EntityAnimal.setInLove` (`EntityAnimal.java:148`): S19(18) BreedHearts + S2A heart particles.
            broadcast_dim(players, mdim, &pkt_entity_status(target_id, 18));
            broadcast_dim(
                players,
                mdim,
                &pkt_particles(
                    34,
                    false,
                    mx as f32,
                    (my + 1.0) as f32,
                    mz as f32,
                    0.35,
                    0.35,
                    0.35,
                    0.0,
                    7,
                    &[],
                ),
            );
            return;
        }

        // Right-clicking your own tamed Wolf (95) or Ocelot (98) toggles sitting (`0x01`),
        // EXCEPT when holding breeding food (`EntityWolf.java:303`, `EntityOcelot.java:164`)!
        if mtamed && matches!(mtype, 95 | 98) {
            let holding_breeding_food = held_item
                .as_ref()
                .is_some_and(|st| is_breeding_food(mtype, st.item_id));
            if is_owner && !holding_breeding_food {
                let new_sit = !msitting;
                world.mobs[midx].sitting = new_sit;
                let owner_uuid = world.mobs[midx].owner_uuid.clone();
                broadcast_dim(
                    players,
                    mdim,
                    &pkt_entity_metadata_tameable(target_id, true, new_sit, owner_uuid.as_deref()),
                );
            }
            return;
        }

        match mtype {
            // Pig (90) + Saddle (329) -> saddle Pig (`ItemSaddle.java:20`: "mob.horse.leather" 0.5, 1.0); right-click saddled Pig -> mount Pig!
            MOB_ID_PIG
                if !world.mobs[midx].saddled
                    && !mbaby
                    && held_item.as_ref().is_some_and(|s| s.item_id == 329) =>
            {
                world.mobs[midx].saddled = true;
                broadcast_dim(players, mdim, &pkt_entity_metadata_pig_saddled(target_id, true));
                broadcast_sound_near(players, mdim, "mob.horse.leather", mx, my, mz, 0.5, 1.0);
                consume_held_item_in_survival(conn_id, held_slot_idx, players);
            }
            MOB_ID_PIG if world.mobs[midx].saddled && world.mobs[midx].rider_conn_id.is_none() => {
                world.mobs[midx].rider_conn_id = Some(conn_id);
                if let Some(p) = players.get_mut(&conn_id) {
                    p.riding_entity_id = Some(target_id);
                    p.x = mx;
                    // Exact vanilla Pig rider Y offset (`0.9 * 0.75 - 0.35 = 0.325`).
                    p.y = my + 0.325;
                    p.z = mz;
                }
                broadcast_dim(players, mdim, &pkt_entity_attach(peid, target_id, false));
            }
            // Sheep (91) + Shears (359) -> drop 1..=3 Wool (35:color), blocked for baby Sheep!
            MOB_ID_SHEEP
                if !mbaby
                    && !msheared
                    && held_item.as_ref().is_some_and(|s| s.item_id == 359) =>
            {
                world.mobs[midx].sheared = true;
                broadcast_dim(players, mdim, &pkt_entity_metadata_sheep(target_id, mcolor, true));
                broadcast_sound_near(players, mdim, "mob.sheep.shear", mx, my, mz, 1.0, 1.0);
                let count = 1 + (world.rng.next_int(3) as u8);
                spawn_dropped_item_at_in_dim(
                    mdim,
                    mx,
                    my + 0.8,
                    mz,
                    ItemStack::new(35, count, i16::from(mcolor & 0x0F)),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
                damage_held_tool_in_survival(conn_id, 1, world, players);
            }
            // Cow (92) or Mooshroom (96) + Empty Bucket (325) -> Milk Bucket (335), blocked for babies & Creative players!
            // Vanilla 1.8.9 `EntityCow.interact` (`EntityCow.java:96`): `!player.capabilities.isCreativeMode` and NO sound.
            MOB_ID_COW | 96
                if !mbaby
                    && held_item.as_ref().is_some_and(|s| s.item_id == 325)
                    && !players.get(&conn_id).is_some_and(|p| p.gamemode == 1) =>
            {
                replace_held_item_in_survival(
                    conn_id,
                    held_slot_idx,
                    ItemStack::new(335, 1, 0),
                    world,
                    players,
                    next_entity_id,
                );
            }
            // Mooshroom (96) + Shears (359) -> convert into Cow (92) + EXPLOSION_LARGE + HP/custom_name sync + drop 5 Red Mushrooms (40)!
            96 if !mbaby && held_item.as_ref().is_some_and(|s| s.item_id == 359) => {
                let (m_hp, m_yaw, m_pitch, m_name, m_name_vis) = {
                    let m = &world.mobs[midx];
                    (m.hp, m.yaw, m.pitch, m.custom_name.clone(), m.custom_name_visible)
                };
                world.mobs.remove(midx);
                world.mob_extra.remove(&target_id);
                world.mob_ai.remove(&target_id);
                broadcast_dim(players, mdim, &pkt_destroy_entities(&[target_id]));
                broadcast_dim(
                    players,
                    mdim,
                    &pkt_particles(
                        1, // EXPLOSION_LARGE (`EntityMooshroom.java:36`)
                        false,
                        mx as f32,
                        (my + 0.65) as f32,
                        mz as f32,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        1,
                        &[],
                    ),
                );
                broadcast_sound_near(players, mdim, "mob.sheep.shear", mx, my, mz, 1.0, 1.0);
                if let Some(cow_eid) = spawn_server_mob_in_dim(
                    MOB_ID_COW,
                    mdim,
                    mx,
                    my,
                    mz,
                    world,
                    players,
                    next_entity_id,
                ) {
                    if let Some(cow) = world.mobs.iter_mut().find(|m| m.entity_id == cow_eid) {
                        cow.hp = m_hp;
                        cow.yaw = m_yaw;
                        cow.pitch = m_pitch;
                        cow.head_yaw = m_yaw;
                        cow.custom_name = m_name.clone();
                        cow.custom_name_visible = m_name_vis;
                    }
                    if m_hp < 10.0 {
                        broadcast_dim(players, mdim, &pkt_entity_metadata_health(cow_eid, m_hp));
                    }
                    if let Some(ref cname) = m_name {
                        broadcast_dim(
                            players,
                            mdim,
                            &pkt_entity_metadata_custom_name_visible(cow_eid, cname, m_name_vis),
                        );
                    }
                }
                for _ in 0..5 {
                    spawn_dropped_item_at_in_dim(
                        mdim,
                        mx,
                        my + 0.8,
                        mz,
                        ItemStack::new(40, 1, 0),
                        10,
                        world,
                        players,
                        next_entity_id,
                    );
                }
                damage_held_tool_in_survival(conn_id, 1, world, players);
            }
            // Mooshroom (96) + Bowl (281) -> Mushroom Stew (282), blocked for baby Mooshroom!
            // Vanilla `EntityMooshroom.java:23-31`: single bowl replaces in-place (even in Creative);
            // stacked bowls check inventory space before consuming in Survival!
            96 if !mbaby && held_item.as_ref().is_some_and(|s| s.item_id == 281) => {
                let single_bowl = held_item.as_ref().is_some_and(|s| s.count == 1);
                if single_bowl {
                    let stew = ItemStack::new(282, 1, 0);
                    if let Some(p) = players.get_mut(&conn_id) {
                        p.inventory[held_slot_idx] = Some(stew.clone());
                        p.send(pkt_set_slot(0, held_slot_idx as i16, Some(&stew)));
                    }
                } else {
                    let has_space = players
                        .get(&conn_id)
                        .is_some_and(|p| (9..45usize).any(|si| p.inventory[si].is_none()));
                    if has_space {
                        consume_held_item_in_survival(conn_id, held_slot_idx, players);
                        if let Some(p) = players.get_mut(&conn_id) {
                            let mut stew = ItemStack::new(282, 1, 0);
                            let changed = try_insert_into_player_inventory(p, &mut stew);
                            for si in changed {
                                let st = p.inventory[si].clone();
                                p.send(pkt_set_slot(0, si as i16, st.as_ref()));
                            }
                        }
                    }
                }
            }
            // Zombie Villager (54, `is_zombie_villager`) + regular Golden Apple (322:0) while Weakened (`effects[18]`) -> start curing (`EntityZombie.java:461-543`)!
            MOB_ID_ZOMBIE
                if held_item
                    .as_ref()
                    .is_some_and(|s| s.item_id == 322 && s.damage == 0) =>
            {
                let can_cure = world.mob_extra.get(&target_id).is_some_and(|e| {
                    e.is_zombie_villager && e.conversion_ticks == 0 && e.effects.contains_key(&18)
                });
                if can_cure {
                    consume_held_item_in_survival(conn_id, held_slot_idx, players);
                    let conv_ticks = 3600 + world.rng.next_int(2401) as i32;
                    // Exact vanilla 1.8.9 `EntityZombie.java:486`: `Math.min(diff - 1, 0)` -> Strength I (`amp = 0`) on all difficulties!
                    let str_amp: u8 = 0;
                    {
                        let extra = world.mob_extra.entry(target_id).or_default();
                        extra.conversion_ticks = conv_ticks;
                        extra.effects.remove(&18);
                        combine_potion_effect(&mut extra.effects, 5, str_amp, conv_ticks);
                    }
                    world.mobs[midx].persistent = true;
                    broadcast_dim(players, mdim, &pkt_remove_entity_effect(target_id, 18));
                    broadcast_dim(
                        players,
                        mdim,
                        &pkt_entity_effect(target_id, 5, str_amp as i8, conv_ticks, false),
                    );
                    broadcast_dim(players, mdim, &pkt_entity_metadata_byte(target_id, 14, 1));
                    broadcast_dim(players, mdim, &pkt_entity_status(target_id, 16));
                }
            }
            // Horse (100): sneak+right-click GUI, feed food (heal + foal growth + temper + breeding), equip saddle/armor/chest, or mount!
            100 => {
                let horse_type = world.mobs[midx].cat_type.min(4);
                let is_undead = matches!(horse_type, 3 | 4);
                let is_sterile = matches!(horse_type, 2 | 3 | 4);
                // Vanilla `EntityHorse.java:590-591`: untamed undead horses cannot be interacted with / mounted.
                if !mtamed && is_undead {
                    return;
                }
                // Vanilla `EntityHorse.java:592-594`: sneak + right-click tamed adult horse opens Horse GUI instead of mounting!
                if mtamed
                    && !mbaby
                    && players.get(&conn_id).is_some_and(|p| p.is_sneaking)
                {
                    open_horse_gui(conn_id, target_id, world, players);
                    return;
                }
                if !is_undead
                    && let Some(ref st) = held_item
                    && let Some((heal_amt, growth_secs, temper_gain, can_breed)) =
                        horse_food_effect(st.item_id)
                {
                    let mut consumed = false;
                    let max_hp = effective_mob_max_hp(&world.mobs[midx], world.mob_extra.get(&target_id));
                    if mhp < max_hp && heal_amt > 0.0 {
                        let new_hp = (mhp + heal_amt).min(max_hp);
                        world.mobs[midx].hp = new_hp;
                        broadcast_dim(players, mdim, &pkt_entity_metadata_health(target_id, new_hp));
                        consumed = true;
                    }
                    if mbaby && growth_secs > 0 {
                        world.mobs[midx].growth_ticks =
                            (world.mobs[midx].growth_ticks + growth_secs * 20).min(0);
                        if world.mobs[midx].growth_ticks >= 0 {
                            world.mobs[midx].is_baby = false;
                            broadcast_dim(players, mdim, &pkt_entity_metadata_age(target_id, 0));
                        }
                        consumed = true;
                    }
                    if can_breed
                        && mtamed
                        && !mbaby
                        && !is_sterile
                        && min_love == 0
                        && mcooldown == 0
                    {
                        world.mobs[midx].in_love_ticks = 600;
                        consumed = true;
                        broadcast_dim(players, mdim, &pkt_entity_status(target_id, 18));
                    }
                    if temper_gain > 0 && (consumed || !mtamed) {
                        let extra = world.mob_extra.entry(target_id).or_default();
                        extra.horse_temper = (extra.horse_temper + temper_gain).min(100);
                        consumed = true;
                    }
                    if consumed {
                        world.mob_extra.entry(target_id).or_default().horse_mouth_ticks = 30;
                        let flags = horse_dw16_flags(&world.mobs[midx], world);
                        broadcast_dim(players, mdim, &pkt_md_int(target_id, 16, flags));
                        let epitch = 1.0 + (world.rng.next_float() - world.rng.next_float()) * 0.2;
                        broadcast_sound_near(players, mdim, "eating", mx, my, mz, 1.0, epitch);
                        consume_held_item_in_survival(conn_id, held_slot_idx, players);
                        return;
                    }
                }
                // Direct right-click equipping of Saddle (329), Horse Armor (417..=419), or Chest (54 on Donkey/Mule) on a tamed adult Horse!
                if mtamed
                    && !mbaby
                    && let Some(ref st) = held_item
                {
                    let mut equipped_snd: Option<&'static str> = None;
                    if st.item_id == 329 && !world.mobs[midx].saddled {
                        let inv = world
                            .horse_inventories
                            .entry(target_id)
                            .or_insert_with(|| vec![None; 2]);
                        if inv.first().is_none_or(|s| s.is_none()) {
                            if inv.is_empty() {
                                inv.resize(2, None);
                            }
                            inv[0] = Some(ItemStack::new(329, 1, 0));
                            world.mobs[midx].saddled = true;
                            equipped_snd = Some("mob.horse.leather");
                        }
                    } else if horse_type == 0 && matches!(st.item_id, 417..=419) {
                        let new_armor = match st.item_id {
                            417 => 1,
                            418 => 2,
                            419 => 3,
                            _ => 0,
                        };
                        let cur_armor = world
                            .mob_extra
                            .get(&target_id)
                            .map(|e| e.horse_armor)
                            .unwrap_or(0);
                        if cur_armor == 0 {
                            let inv = world
                                .horse_inventories
                                .entry(target_id)
                                .or_insert_with(|| vec![None; 2]);
                            if inv.len() < 2 {
                                inv.resize(2, None);
                            }
                            if inv[1].is_none() {
                                inv[1] = Some(ItemStack::new(st.item_id, 1, 0));
                                world.mob_extra.entry(target_id).or_default().horse_armor = new_armor;
                                equipped_snd = Some("mob.horse.armor");
                            }
                        }
                    } else if st.item_id == 54 && matches!(horse_type, 1 | 2) {
                        let inv = world
                            .horse_inventories
                            .entry(target_id)
                            .or_insert_with(|| vec![None; 2]);
                        if inv.len() <= 2 {
                            inv.resize(17, None); // 2 saddle/armor + 15 chest slots
                            equipped_snd = Some("mob.chicken.plop");
                        }
                    }
                    if let Some(snd) = equipped_snd {
                        consume_held_item_in_survival(conn_id, held_slot_idx, players);
                        let flags = horse_dw16_flags(&world.mobs[midx], world);
                        let (variant, armor_idx) = world
                            .mob_extra
                            .get(&target_id)
                            .map(|e| (e.horse_variant, e.horse_armor))
                            .unwrap_or((0, 0));
                        let owner_uuid = world.mobs[midx].owner_uuid.clone();
                        broadcast_dim(
                            players,
                            mdim,
                            &pkt_md_horse(
                                target_id,
                                flags,
                                horse_type,
                                variant,
                                owner_uuid.as_deref(),
                                armor_idx,
                            ),
                        );
                        broadcast_sound_near(players, mdim, snd, mx, my, mz, 0.5, 1.0);
                        return;
                    }
                }
                // Untamed horse right-clicked with a non-food item rears with angry sound (`EntityHorse.java:678-685`).
                if !mtamed && held_item.is_some() {
                    let extra = world.mob_extra.entry(target_id).or_default();
                    extra.horse_rearing_ticks = 20;
                    extra.horse_eating_ticks = 0;
                    let flags = horse_dw16_flags(&world.mobs[midx], world);
                    broadcast_dim(players, mdim, &pkt_md_int(target_id, 16, flags));
                    if !matches!(horse_type, 3 | 4) {
                        let angry_snd = if matches!(horse_type, 1 | 2) {
                            "mob.horse.donkey.angry"
                        } else {
                            "mob.horse.angry"
                        };
                        let apitch = mob_sound_pitch(100, mbaby, &mut world.rng);
                        broadcast_sound_near(players, mdim, angry_snd, mx, my, mz, 0.8, apitch);
                    }
                    return;
                }
                if !mbaby && world.mobs[midx].rider_conn_id.is_none() {
                    {
                        let extra = world.mob_extra.entry(target_id).or_default();
                        let had_anim = extra.horse_eating_ticks > 0 || extra.horse_rearing_ticks > 0;
                        extra.horse_eating_ticks = 0;
                        extra.horse_rearing_ticks = 0;
                        if had_anim {
                            let flags = horse_dw16_flags(&world.mobs[midx], world);
                            broadcast_dim(players, mdim, &pkt_md_int(target_id, 16, flags));
                        }
                    }
                    world.mobs[midx].rider_conn_id = Some(conn_id);
                    if let Some(p) = players.get_mut(&conn_id) {
                        p.riding_entity_id = Some(target_id);
                        p.x = mx;
                        // Exact vanilla Horse rider Y offset (`1.6 * 0.75 - 0.35 = 0.85`).
                        p.y = my + 0.85;
                        p.z = mz;
                    }
                    broadcast_dim(players, mdim, &pkt_entity_attach(peid, target_id, false));
                }
            }
            // Villager (120) -> Open `minecraft:villager` (`S2D` slot_count=3) for ADULT villagers only + close previous window!
            // Uses per-villager career/tier offers (`EntityVillager.java:528-585`) with 40-tick restock & tier unlocking!
            MOB_ID_VILLAGER if !mbaby => {
                // Exact vanilla `EntityVillager.interact` (`EntityVillager.java:361`):
                // reject concurrent second trader while another player is trading (`!this.isTrading()`).
                let already_trading = players.iter().any(|(&cid, op)| {
                    cid != conn_id
                        && matches!(
                            op.open_window.as_ref().map(|w| &w.kind),
                            Some(OpenContainerKind::Villager { entity_id, .. }) if *entity_id == target_id
                        )
                });
                if already_trading {
                    return;
                }
                handle_close_window(conn_id, 0, world, players, next_entity_id);
                let prof = villager_profession(world, target_id);
                let career_id = world
                    .mob_extra
                    .get(&target_id)
                    .map(|e| e.villager_career_id)
                    .unwrap_or(0);
                let offers = {
                    let has_offers = world
                        .mob_extra
                        .get(&target_id)
                        .is_some_and(|e| !e.villager_offers.is_empty());
                    if !has_offers {
                        let init_level = world
                            .mob_extra
                            .get(&target_id)
                            .map(|e| e.villager_career_level.max(1))
                            .unwrap_or(1);
                        let mut init_offers = Vec::new();
                        for tier in 1..=init_level {
                            init_offers.extend(villager_trades_for_career(
                                prof,
                                career_id,
                                tier,
                                &mut world.rng,
                            ));
                        }
                        if let Some(saved_uses) = world.villager_trade_uses.get(&target_id) {
                            for (i, trade) in init_offers.iter_mut().enumerate() {
                                if let Some(&u) = saved_uses.get(i) {
                                    trade.uses = u;
                                }
                            }
                        }
                        let ex = world.mob_extra.entry(target_id).or_default();
                        ex.villager_career_level = init_level;
                        ex.villager_offers = init_offers;
                    }
                    let mut cur_offers = world
                        .mob_extra
                        .get(&target_id)
                        .map(|e| e.villager_offers.clone())
                        .unwrap_or_default();
                    if let Some(saved_uses) = world.villager_trade_uses.get(&target_id) {
                        for (i, trade) in cur_offers.iter_mut().enumerate() {
                            if let Some(&u) = saved_uses.get(i) {
                                trade.uses = u;
                            }
                        }
                    }
                    cur_offers
                };
                let title_json = villager_career_title_json(prof, career_id);
                close_prev_window_for_container_switch(
                    conn_id,
                    world,
                    players,
                    Some(next_entity_id),
                );
                if let Some(p) = players.get_mut(&conn_id) {
                    let wid = p.allocate_window_id();
                    let dimension = p.dimension as i8;
                    p.open_window = Some(OpenContainer {
                        window_id: wid,
                        dimension: dimension,
                        kind: OpenContainerKind::Villager {
                            entity_id: target_id,
                            slots: vec![None; 3],
                            selected_trade: 0,
                            offers: offers.clone(),
                        },
                        upper_len: 3,
                    });
                    p.send(pkt_open_window(
                        wid,
                        "minecraft:villager",
                        title_json,
                        3,
                    ));
                    p.add_stat("stat.talkedToVillager", 1);
                    let items = collect_open_window_items(p, world);
                    p.send(pkt_window_items(wid, &items));
                    p.send(pkt_trade_list(i32::from(wid), &offers));
                }
            }
            _ => {}
        }
        return;
    }

    // action == 1 is ATTACK in Protocol 47 C02PacketUseEntity
    if action != 1 {
        return;
    }

    // Exact vanilla `NetHandlerPlayServer.processUseEntity` (`NetHandlerPlayServer.java:728-756`)
    // & `EntityPlayerMP.attackTargetEntityWithCurrentItem` (`EntityPlayerMP.java:924-930`):
    // 1. Validate attacker is alive; handle Spectator camera attach (`S43PacketCamera`) BEFORE blocking gamemode 3!
    let Some((
        peid,
        pdim,
        px,
        py,
        pz,
        peye_h,
        yaw,
        pitch,
        on_ground,
        fall_distance,
        is_sprinting,
        is_riding,
        gamemode,
        weapon,
        strength_level,
        weakness_level,
        blinded,
        attacker_name,
    )) = players.get(&conn_id).and_then(|p| {
        if p.is_dead {
            None
        } else {
            Some((
                p.entity_id,
                p.dimension,
                p.x,
                p.y,
                p.z,
                p.eye_height(),
                p.yaw,
                p.pitch,
                p.on_ground,
                p.fall_distance,
                p.is_sprinting,
                p.riding_entity_id.is_some(),
                p.gamemode,
                p.held_item().cloned(),
                p.effects
                    .get(&5)
                    .map(|e| signed_potion_level(e.amplifier))
                    .unwrap_or(0),
                p.effects
                    .get(&18)
                    .map(|e| signed_potion_level(e.amplifier))
                    .unwrap_or(0),
                p.effects.contains_key(&15),
                p.username.clone(),
            ))
        }
    })
    else {
        return;
    };

    // C09 changes the held stack before the next player update applies its attributes.
    let pending = world.player_extra.get(&conn_id).and_then(|ex| ex.pending_attack_equipment.clone());
    let equipped = pending.as_ref().map(Option::as_ref).unwrap_or(weapon.as_ref());

    // Vanilla `NetHandlerPlayServer.java:746-750`: kick client attacking self, EntityItem, EntityXPOrb, or EntityArrow!
    let is_invalid_attack_target = target_id == peid
        || world
            .dropped_items
            .iter()
            .any(|it| it.dimension == pdim && it.entity_id == target_id)
        || world
            .xp_orbs
            .iter()
            .any(|o| o.dimension == pdim && o.entity_id == target_id)
        || world
            .projectiles
            .iter()
            .any(|pr| pr.dimension == pdim && pr.entity_id == target_id && pr.kind == ProjectileKind::Arrow);
    if is_invalid_attack_target {
        if let Some(p) = players.get(&conn_id) {
            let _ = p.tx.send(WriterCmd::DisconnectAndClose(pkt_disconnect(
                r#"{"text":"Attempting to attack an invalid entity"}"#,
            )));
        }
        disconnect_player_cleanup(conn_id, world, players, None);
        return;
    }

    // Exact vanilla `EntityPlayerMP.attackTargetEntityWithCurrentItem` (`EntityPlayerMP.java:924-930`):
    // Spectators left-clicking a nearby entity attach their camera (`S43PacketCamera`) without dealing damage!
    if gamemode == 3 {
        let spec_target = players
            .values()
            .find(|vp| vp.entity_id == target_id && vp.dimension == pdim && !vp.is_dead)
            .map(|vp| (vp.x, vp.y, vp.z, vp.eye_height()))
            .or_else(|| {
                world
                    .mobs
                    .iter()
                    .find(|m| m.entity_id == target_id && m.dimension == pdim && m.hp > 0.0)
                    .map(|m| (m.x, m.y, m.z, 1.0))
            });
        if let Some((tx, ty, tz, teye)) = spec_target {
            let dsq = (tx - px).powi(2) + (ty - py).powi(2) + (tz - pz).powi(2);
            let limit = if has_line_of_sight_in_dim(world, pdim, [px, py + peye_h, pz], [tx, ty + teye, tz]) {
                36.0
            } else {
                9.0
            };
            if dsq < limit
                && let Some(p) = players.get_mut(&conn_id)
            {
                world.player_extra.entry(conn_id).or_default().spectating_entity_id =
                    Some(target_id);
                p.x = tx;
                p.y = ty;
                p.z = tz;
                p.send(pkt_camera(target_id));
                p.send(pkt_player_pos_look(tx, ty, tz, p.yaw, p.pitch, 0));
            }
        }
        return;
    }

    // Unified non-mob entity melee attack: Armor Stands (78), Ender Crystals (51), Boats (1), Minecarts (10),
    // Item Frames (71), Paintings & LeashKnots (77) — strictly validated for same dimension & reach (< 36.0 / < 9.0)!
    let non_mob_pos: Option<[f64; 3]> = world
        .item_frames
        .iter()
        .find(|f| f.dimension == pdim && f.entity_id == target_id)
        .map(|f| f.center_pos())
        .or_else(|| {
            world
                .paintings
                .iter()
                .find(|pt| pt.dimension == pdim && pt.entity_id == target_id)
                .map(|pt| [f64::from(pt.hanging_pos.x) + 0.5, f64::from(pt.hanging_pos.y) + 0.5, f64::from(pt.hanging_pos.z) + 0.5])
        })
        .or_else(|| {
            world
                .armor_stands
                .iter()
                .find(|a| a.dimension == pdim && a.entity_id == target_id)
                .map(|a| [a.x, a.y, a.z])
        })
        .or_else(|| {
            world
                .ender_crystals
                .iter()
                .find(|c| c.dimension == pdim && c.entity_id == target_id)
                .map(|c| [c.x, c.y, c.z])
        })
        .or_else(|| {
            world
                .vehicles
                .iter()
                .find(|v| v.dimension == pdim && v.entity_id == target_id)
                .map(|v| [v.x, v.y, v.z])
        })
        .or_else(|| {
            world.leash_knots.iter().find_map(|(&(kdim, kpos), &keid)| {
                (i32::from(kdim) == pdim && keid == target_id).then_some([
                    f64::from(kpos.x) + 0.5,
                    f64::from(kpos.y) + 0.5,
                    f64::from(kpos.z) + 0.5,
                ])
            })
        });
    if let Some([nx, ny, nz]) = non_mob_pos {
        let dsq = (nx - px).powi(2) + (ny - py).powi(2) + (nz - pz).powi(2);
        let limit = if has_line_of_sight_in_dim(world, pdim, [px, py + peye_h, pz], [nx, ny + 0.5, nz]) {
            36.0
        } else {
            9.0
        };
        if dsq < limit {
            let ctx = MeleeAttackContext {
                weapon: weapon.as_ref(),
                target_attribute: CreatureAttribute::Undefined,
                crit: CritConditions::default(),
                strength_level,
                weakness_level,
                is_sprinting,
                attacker_yaw_deg: yaw,
            };
            let melee_non_mob_dmg = compute_melee_damage_with_attributes(&ctx, equipped).total_damage.max(1.0);
            let _ = damage_non_mob_entity_in_dim(
                target_id,
                Some(conn_id),
                melee_non_mob_dmg,
                world,
                players,
                next_entity_id,
            );
        }
        return;
    }

    // Vanilla `EntityFireball.attackEntityFrom` (`EntityFireball.java:238-263`):
    // attacking a Ghast Large Fireball reflects it along the player's look vector ("Return to Sender")!
    if let Some(proj) = world
        .projectiles
        .iter_mut()
        .find(|pr| pr.entity_id == target_id && pr.dimension == pdim && pr.kind == ProjectileKind::Fireball && pr.bow_power > 0)
    {
        let dx = proj.x - px;
        let dy = proj.y - py;
        let dz = proj.z - pz;
        if dx * dx + dy * dy + dz * dz < 36.0 {
            let (lx, ly, lz) = look_direction(yaw, pitch);
            proj.vx = lx * 0.9;
            proj.vy = ly * 0.9;
            proj.vz = lz * 0.9;
            proj.owner_conn_id = conn_id;
            let (peid, vx, vy, vz) = (proj.entity_id, proj.vx, proj.vy, proj.vz);
            world.projectile_shooters.remove(&peid);
            broadcast_dim(players, pdim, &pkt_entity_velocity(peid, vx, vy, vz));
        }
        return;
    }

    // Vanilla `EntityPlayer.attackTargetEntityWithCurrentItem` (`EntityPlayer.java:939-1048`):
    // Full PvP melee combat against another live non-spectator player within exact vanilla reach (`36.0` LOS / `9.0` occluded)!
    let target_player_info = players
        .values()
        .find(|vp| vp.entity_id == target_id && vp.conn_id != conn_id && vp.dimension == pdim && !vp.is_dead && vp.gamemode != 3)
        .map(|vp| (vp.conn_id, vp.entity_id, vp.x, vp.y, vp.z, vp.eye_height(), vp.username.clone()));
    if let Some((vconn, veid, vx, vy, vz, veye, vname)) = target_player_info {
        let dx = vx - px;
        let dy = vy - py;
        let dz = vz - pz;
        let limit = if has_line_of_sight_in_dim(world, pdim, [px, py + peye_h, pz], [vx, vy + veye, vz]) {
            36.0
        } else {
            9.0
        };
        if dx * dx + dy * dy + dz * dz >= limit {
            return;
        }
        let same_no_ff_team = world.teams.values().any(|t| {
            !t.friendly_fire && t.members.contains(&attacker_name) && t.members.contains(&vname)
        });
        if same_no_ff_team {
            return;
        }
        let feet_id = world.get_block_in_dim(
            pdim,
            BlockPos::new(px.floor() as i32, py.floor() as i32, pz.floor() as i32),
        ) >> 4;
        let (in_water_aabb, _, _) = check_player_fall_aabb(world, pdim, px, py, pz);
        let attack_ctx = MeleeAttackContext {
            weapon: weapon.as_ref(),
            target_attribute: CreatureAttribute::Undefined,
            crit: CritConditions {
                fall_distance,
                on_ground,
                on_ladder: matches!(feet_id, 65 | 106),
                in_water: in_water_aabb,
                blinded,
                riding: is_riding,
            },
            strength_level,
            weakness_level,
            is_sprinting,
            attacker_yaw_deg: yaw,
        };
        let res = compute_melee_damage_with_attributes(&attack_ctx, equipped);
        if res.total_damage <= 0.0 {
            return;
        }
        let kb_ench = weapon
            .as_ref()
            .map(|w| applied_enchantment_level(w, EnchantmentId::Knockback))
            .unwrap_or(0);
        let extra_kb = compute_knockback_impulse(yaw, kb_ench, is_sprinting);
        // Record PvP attacker BEFORE `damage_player_ex` so one-hit kills credit `playerKillCount`,
        // `totalKillCount`, `teamkill.<color>`, and `killedByTeam.<color>` (`EntityPlayerMP.onDeath`).
        let prev_attacker = world
            .player_extra
            .get(&vconn)
            .and_then(|ex| ex.last_attacker_player);
        if conn_id != vconn {
            world.player_extra.entry(vconn).or_default().last_attacker_player =
                Some((conn_id, 100));
        }
        let (was_hurt, play_hurt) = damage_player_ex(
            vconn,
            res.total_damage,
            DamageSourceKind::Melee,
            &format!("was slain by {attacker_name}"),
            false,
            world,
            players,
            next_entity_id,
        );
        if !was_hurt && conn_id != vconn {
            if let Some(ex) = world.player_extra.get_mut(&vconn) {
                ex.last_attacker_player = prev_attacker;
            }
        }
        if was_hurt {
            // P0-7: Record PvP attacker/target for tamed Wolf `OwnerHurtTarget` & `OwnerHurtByTarget`!
            world
                .player_last_attacked_mob
                .insert(conn_id, (VanillaAiTarget::Player(vconn), 100));
            world
                .player_last_hurt_by_mob
                .insert(vconn, (VanillaAiTarget::Player(conn_id), 100));
            if res.fire_aspect_ticks > 0
                && let Some(vp) = players.get_mut(&vconn)
            {
                let max_fp = (5..=8usize)
                    .filter_map(|si| vp.inventory.get(si).and_then(|s| s.as_ref()))
                    .map(|st| applied_enchantment_level(st, EnchantmentId::FireProtection))
                    .max()
                    .unwrap_or(0);
                let ft = valkyria_nbt::combat_and_enchants::fire_protection_burn_ticks(
                    res.fire_aspect_ticks as i32,
                    max_fp,
                ) as i16;
                vp.fire_ticks = vp.fire_ticks.max(ft);
                sync_player_flags_now(vconn, world, players);
            }
            // Exact vanilla `EntityLivingBase.knockBack` (`EntityLivingBase.java:676-684, 769-784`)
            // + `EntityPlayer.attackTargetEntityWithCurrentItem` (`EntityPlayer.java:981-998`):
            // halve existing victim velocity, apply base horizontal `0.4` (with `< 1e-4` overlap jitter)
            // & capped Y `0.4000000059604645`, THEN add sprint/KB-enchant `(-sin*i*0.5, 0.1, cos*i*0.5)`!
            let (pvx, pvy, pvz) = world
                .player_extra
                .get(&vconn)
                .map(|ex| (ex.vx, ex.vy, ex.vz))
                .unwrap_or((0.0, 0.0, 0.0));
            if play_hurt {
                let (ux, uz) = knockback_unit_xz(dx, dz, &mut world.rng);
                let impulse = f64::from(0.4_f32);
                // MathHelper.sqrt_double returns float. Preserve that rounding before
                // truncation to the shorts in S12, even at axis-aligned yaw angles.
                let distance = (dx * dx + dz * dz).sqrt();
                let scale = if distance > 0.0 { distance / f64::from(distance as f32) } else { 1.0 };
                let base_kx = pvx * 0.5 + ux * scale * impulse;
                let base_ky = (pvy * 0.5 + impulse).min(impulse);
                let base_kz = pvz * 0.5 + uz * scale * impulse;
                let kx = base_kx + extra_kb[0];
                let ky = base_ky + extra_kb[1];
                let kz = base_kz + extra_kb[2];
                // The direct S12 goes to the victim. Observers track ordinary movement.
                if let Some(victim) = players.get(&vconn) {
                    victim.send(pkt_entity_velocity(veid, kx, ky, kz));
                }
            } else if extra_kb != [0.0; 3] {
                // A stronger hit during hurt resistance applies only the extra
                // impulse, without setting velocityChanged or sending another S12.
                let motion = world.player_extra.entry(vconn).or_default();
                motion.vx += extra_kb[0];
                motion.vy += extra_kb[1];
                motion.vz += extra_kb[2];
            }
            // Exact vanilla `EntityPlayerMP.onCriticalHit` (`S0B(4)`) & `onEnchantmentCritical` (`S0B(5)`) (`EntityPlayerMP.java:795-802`)!
            if res.is_critical {
                broadcast_dim(players, pdim, &pkt_entity_animation(veid, 4));
            }
            if res.enchantment_bonus > 0.0 {
                broadcast_dim(players, pdim, &pkt_entity_animation(veid, 5));
            }
            if res.total_damage > 0.0
                && let Some(ap) = players.get_mut(&conn_id)
            {
                ap.add_stat("stat.damageDealt", (res.total_damage * 10.0).round() as i32);
                if res.total_damage >= 18.0 {
                    grant_achievement(ap, "achievement.overkill");
                }
            }
            apply_player_thorns(vconn, None, Some(conn_id), world, players, next_entity_id);
            if is_sprinting || kb_ench > 0 {
                let motion = world.player_extra.entry(conn_id).or_default();
                motion.vx *= 0.6;
                motion.vz *= 0.6;
                if let Some(p) = players.get_mut(&conn_id) {
                    p.is_sprinting = false;
                }
                sync_player_flags_now(conn_id, world, players);
            }
            if gamemode == 0 || gamemode == 2 {
                if let Some(p) = players.get_mut(&conn_id) {
                    p.food_exhaustion += 0.3;
                }
                if let Some(ref w) = weapon {
                    let dur_loss = if is_sword(w.item_id) {
                        1
                    } else if is_pickaxe(w.item_id) || is_shovel(w.item_id) || is_axe(w.item_id) {
                        2
                    } else {
                        0
                    };
                    if dur_loss > 0 {
                        damage_held_tool_in_survival(conn_id, dur_loss, world, players);
                    }
                }
            }
        }
        return;
    }

    // C02 measures distance and visibility to the addressed dragon part.
    let target_mob = world.mobs.iter().find(|m| {
        m.dimension == pdim && (m.entity_id == target_id ||
            (m.dragon.is_some() && (1..=DRAGON_PARTS).contains(&target_id.saturating_sub(m.entity_id))))
    });
    let Some(target) = target_mob else {
        return;
    };
    let mob_type = target.mob_type;
    let eye = [px, py + peye_h, pz];
    let (dragon_part, [mx, my, mz], eye_height) = if let Some(dragon) = &target.dragon {
        let Some(index) = dragon.melee_part(target.entity_id, target_id, eye, yaw, pitch) else {
            return;
        };
        let bounds = dragon.parts[index];
        let height = f64::from((bounds.max_y - bounds.min_y) as f32 * 0.85);
        (Some(index), dragon.part_location(index), height)
    } else {
        (None, [target.x, target.y, target.z], 0.9)
    };
    let target_id = target.entity_id;
    let dx = mx - px;
    let dy = my - py;
    let dz = mz - pz;
    let max_reach_sq = if has_line_of_sight_in_dim(world, pdim, eye, [mx, my + eye_height, mz]) {
        36.0
    } else {
        9.0
    };
    if dx * dx + dy * dy + dz * dz >= max_reach_sq {
        return;
    }

    let feet_id = world.get_block_in_dim(
        pdim,
        BlockPos::new(px.floor() as i32, py.floor() as i32, pz.floor() as i32),
    ) >> 4;
    let (in_water, _, _) = check_player_fall_aabb(world, pdim, px, py, pz);
    let on_ladder = matches!(feet_id, 65 | 106);

    let target_attr = mob_spec(mob_type)
        .map(|s| s.attribute)
        .unwrap_or(CreatureAttribute::Undefined);

    let attack_ctx = MeleeAttackContext {
        weapon: weapon.as_ref(),
        target_attribute: target_attr,
        crit: CritConditions {
            // EntityDragonPart is an Entity, so falling attacks cannot crit.
            fall_distance: if dragon_part.is_some() { 0.0 } else { fall_distance },
            on_ground,
            on_ladder,
            in_water,
            blinded,
            riding: is_riding,
        },
        strength_level,
        weakness_level,
        is_sprinting,
        attacker_yaw_deg: yaw,
    };
    let result = compute_melee_damage_with_attributes(&attack_ctx, equipped);
    let looting = weapon
        .as_ref()
        .map(|w| applied_enchantment_level(w, EnchantmentId::Looting).clamp(0, 255) as u8)
        .unwrap_or(0);

    let final_damage = result.total_damage;

    // Base vanilla `EntityLivingBase.knockBack` away from attacker (`0.4` horizontal with `< 1e-4` overlap jitter, `0.4` vertical)
    // plus exact 1.8.9 Knockback enchantment & sprint impulse via `compute_knockback_impulse`.
    let (ux, uz) = knockback_unit_xz(dx, dz, &mut world.rng);
    let kb_ench = weapon
        .as_ref()
        .map(|w| applied_enchantment_level(w, EnchantmentId::Knockback))
        .unwrap_or(0);
    let extra_kb = if final_damage > 0.0 {
        compute_knockback_impulse(yaw, kb_ench, is_sprinting)
    } else {
        [0.0, 0.0, 0.0]
    };
    let kb = [ux * 0.4, 0.4, uz * 0.4];

    // Vanilla `EntityGuardian.attackEntityFrom` (`EntityGuardian.java:409-416`):
    // spikes thorns fires ONLY when `!isMoving()` (`!guardian_moving`), dealing flat `2.0F` Thorns (NOT difficulty-scaled)!
    let guardian_spikes_out = mob_type == 68
        && !world
            .mob_extra
            .get(&target_id)
            .is_some_and(|e| e.guardian_moving);
    if guardian_spikes_out && gamemode != 1 && final_damage > 0.0 && world.config.difficulty > 0 {
        let spike_dmg = 2.0f32;
        damage_player(
            conn_id,
            spike_dmg,
            DamageSourceKind::Thorns,
            "was killed trying to hurt Guardian",
            false,
            world,
            players,
            next_entity_id,
        );
        broadcast_sound_near(players, pdim, "damage.thorns", px, py, pz, 0.5, 1.0);
    }

    // Vanilla `EntityPlayer.attackTargetEntityWithCurrentItem`: skip attack completely when `total_damage <= 0.0` (e.g. Weakness II fist)!
    let did_hit = if let Some(part) = dragon_part {
        final_damage > 0.0
            && hit_dragon_part(
                target_id,
                part,
                final_damage,
                DamageSourceKind::Melee,
                Some(conn_id),
                looting,
                world,
                players,
                next_entity_id,
            )
    } else if final_damage > 0.0 {
        damage_mob_by_id_with_extra_kb(
            target_id,
            final_damage,
            kb,
            extra_kb,
            DamageSourceKind::Melee,
            result.fire_aspect_ticks.min(i16::MAX as u32) as i16,
            Some(conn_id),
            None,
            looting,
            world,
            players,
            next_entity_id,
        )
    } else {
        false
    };

    if did_hit {
        // Wave 9D B6: Mob-worn Thorns (`equipment[0..=4]`, `EnchantmentHelper.java:149-159`)!
        if dragon_part.is_none() && gamemode != 1 && gamemode != 3 {
            let mob_thorns_rolls: Vec<i16> = world
                .mob_extra
                .get(&target_id)
                .map(|ex| {
                    [1usize, 2, 3, 4, 0]
                        .into_iter()
                        .filter_map(|si| {
                            ex.equipment[si]
                                .as_ref()
                                .map(|st| applied_enchantment_level(st, EnchantmentId::Thorns))
                                .filter(|&lvl| lvl > 0)
                        })
                        .collect()
                })
                .unwrap_or_default();
            for thorns_lvl in mob_thorns_rolls {
                let prob =
                    valkyria_nbt::combat_and_enchants::thorns_trigger_probability(thorns_lvl);
                let triggered = world.rng.next_float() < prob;
                let dur_cost = if triggered { 3i16 } else { 1i16 };
                let chosen_tslot = world.mob_extra.get(&target_id).and_then(|ex| {
                    let cands: Vec<usize> = [1usize, 2, 3, 4, 0]
                        .into_iter()
                        .filter(|&si| {
                            ex.equipment[si].as_ref().is_some_and(|st| {
                                applied_enchantment_level(st, EnchantmentId::Thorns) > 0
                            })
                        })
                        .collect();
                    if cands.is_empty() {
                        None
                    } else {
                        cands
                            .get(world.rng.next_int(cands.len() as u32) as usize)
                            .copied()
                    }
                });
                if let Some(ex) = world.mob_extra.get_mut(&target_id)
                    && let Some(tslot) = chosen_tslot
                    && let Some(ref mut piece) = ex.equipment[tslot]
                {
                    let max_d = max_tool_durability(piece.item_id);
                    if max_d > 0 {
                        let unb =
                            applied_enchantment_level(piece, EnchantmentId::Unbreaking).max(0);
                        // Vanilla `EnchantmentDurability.negateDamage`: `is_armor` only for armor slots (`1..=4`), NOT held slot `0`!
                        let dprob =
                            valkyria_nbt::combat_and_enchants::unbreaking_damage_probability(
                                unb,
                                tslot != 0,
                            );
                        let mut applied = 0i16;
                        for _ in 0..dur_cost {
                            if dprob >= 1.0 || world.rng.next_double() < dprob {
                                applied += 1;
                            }
                        }
                        if applied > 0 {
                            piece.damage = piece.damage.saturating_add(applied);
                            if piece.damage > max_d {
                                ex.equipment[tslot] = None;
                                broadcast_dim(
                                    players,
                                    pdim,
                                    &pkt_entity_equipment(target_id, tslot as i16, None),
                                );
                            }
                        }
                    }
                }
                if triggered {
                    let (tmin, tmax) =
                        valkyria_nbt::combat_and_enchants::thorns_damage_range(thorns_lvl);
                    let tdmg = if tmax > tmin {
                        (tmin + world.rng.next_int((tmax - tmin + 1) as u32) as i32) as f32
                    } else {
                        tmin as f32
                    };
                    let mob_name = mob_spec(mob_type).map(|s| s.name).unwrap_or("mob");
                    let (_, play_hurt) = damage_player_ex(
                        conn_id,
                        tdmg,
                        DamageSourceKind::Thorns,
                        &format!("was killed trying to hurt {mob_name}"),
                        false,
                        world,
                        players,
                        next_entity_id,
                    );
                    // Vanilla `EnchantmentThorns.java:44-45`: play `"damage.thorns"` right after `attackEntityFrom`!
                    broadcast_sound_near(players, pdim, "damage.thorns", px, py, pz, 0.5, 1.0);
                    if play_hurt && let Some(peid) = players.get(&conn_id).map(|p| p.entity_id) {
                        let (ux, uz) = knockback_unit_xz(px - mx, pz - mz, &mut world.rng);
                        let (avx, avy, avz) = world
                            .player_extra
                            .get(&conn_id)
                            .map(|ex| (ex.vx, ex.vy, ex.vz))
                            .unwrap_or((0.0, 0.0, 0.0));
                        broadcast_dim(
                            players,
                            pdim,
                            &pkt_entity_velocity(
                                peid,
                                avx * 0.5 + ux * 0.4,
                                (avy * 0.5 + 0.4).min(0.4000000059604645),
                                avz * 0.5 + uz * 0.4,
                            ),
                        );
                    }
                }
            }
        }
        // Exact vanilla `EntityPlayerMP.onCriticalHit` (`S0B(4)`) & `onEnchantmentCritical` (`S0B(5)`) (`EntityPlayerMP.java:795-802`)!
        if result.is_critical {
            broadcast_dim(players, pdim, &pkt_entity_animation(target_id, 4));
        }
        if result.enchantment_bonus > 0.0 {
            broadcast_dim(players, pdim, &pkt_entity_animation(target_id, 5));
        }
        if final_damage > 0.0
            && let Some(ap) = players.get_mut(&conn_id)
        {
            if dragon_part.is_none() {
                ap.add_stat("stat.damageDealt", (final_damage * 10.0).round() as i32);
            }
            if final_damage >= 18.0 {
                grant_achievement(ap, "achievement.overkill");
            }
        }
        // Vanilla `EnchantmentDamage.onEntityDamaged`: Bane of Arthropods applies Slowness IV (amp=3)
        // for `20 + rand.nextInt(10 * level)` ticks to arthropods!
        if matches!(mob_type, MOB_ID_SPIDER | 59 | 60 | 67)
            && let Some(ref w) = weapon
        {
            let boa_lvl = applied_enchantment_level(w, EnchantmentId::BaneOfArthropods);
            if boa_lvl > 0 {
                let dur = 20 + world.rng.next_int((10 * boa_lvl) as u32) as i32;
                let (eamp, edur) = combine_potion_effect(
                    &mut world.mob_extra.entry(target_id).or_default().effects,
                    2,
                    3,
                    dur,
                );
                broadcast_dim(
                    players,
                    pdim,
                    &pkt_entity_effect(target_id, 2, eamp as i8, edur, false),
                );
            }
        }
        if is_sprinting || kb_ench > 0 {
            let motion = world.player_extra.entry(conn_id).or_default();
            motion.vx *= 0.6;
            motion.vz *= 0.6;
            if let Some(p) = players.get_mut(&conn_id) {
                p.is_sprinting = false;
            }
            sync_player_flags_now(conn_id, world, players);
        }
        if gamemode == 0 || gamemode == 2 {
            if let Some(p) = players.get_mut(&conn_id) {
                p.food_exhaustion += 0.3;
            }
            if let Some(ref w) = weapon {
                // Vanilla `ItemSword.hitEntity` (1) & `ItemTool.hitEntity` (2); Bows/Hoes/Rods/Shears/Armor take 0!
                let dur_loss = if is_sword(w.item_id) {
                    1
                } else if is_pickaxe(w.item_id) || is_shovel(w.item_id) || is_axe(w.item_id) {
                    2
                } else {
                    0
                };
                if dur_loss > 0 {
                    damage_held_tool_in_survival(conn_id, dur_loss, world, players);
                }
            }
        }
    }
}
