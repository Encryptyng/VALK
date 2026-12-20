use std::collections::HashMap;

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::combat_and_enchants::{
    CustomPotionEffect, EnchantmentId, STANDARD_EAT_TICKS, applied_enchantment_level,
    extract_custom_potion_effects, food_stats, unbreaking_damage_probability,
};
use valkyria_nbt::{ItemStack, NbtTag, is_food};
use valkyria_world::wave6_mechanics::compute_dragon_egg_teleport;

use crate::*;

/// A present, even empty CustomPotionEffects list replaces the metadata recipe.
fn potion_overrides(item: &ItemStack) -> Option<Vec<CustomPotionEffect>> {
    item.nbt.as_ref()?.get_list("CustomPotionEffects")?;
    let mut effects = extract_custom_potion_effects(item);
    effects.retain(|e| (1..=23).contains(&e.id));
    Some(effects)
}

pub(crate) fn tick_player_item_use(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    enum FinishedUse {
        Food {
            conn_id: u64,
            slot_idx: usize,
            item_id: i16,
            damage: i16,
        },
        DrinkPotion {
            conn_id: u64,
            slot_idx: usize,
            damage: i16,
            custom_effects: Option<Vec<CustomPotionEffect>>,
        },
        MilkBucket {
            conn_id: u64,
            slot_idx: usize,
        },
    }

    let mut finished = Vec::new();
    let mut use_sounds: Vec<(u64, i32, bool, f64, f64, f64)> = Vec::new();
    for p in players.values_mut() {
        let Some(start) = p.item_use_start_tick else {
            continue;
        };
        let elapsed = world.world_age.saturating_sub(start);
        let slot_idx = 36 + (p.held_slot as usize).min(8);
        let Some((item_id, damage)) = p.inventory[slot_idx].as_ref().map(|s| (s.item_id, s.damage))
        else {
            p.item_use_start_tick = None;
            continue;
        };
        if elapsed < i64::from(STANDARD_EAT_TICKS) {
            // Exact vanilla `EntityPlayer.onUpdate` (`EntityPlayer.java:191-193`):
            // `itemInUseCount <= 25 && itemInUseCount % 4 == 0` -> silent for the first 7 ticks (`32..=26`),
            // playing crunch/drink audio at remaining `24, 20, 16, 12, 8, 4` (`elapsed = 8, 12, ..., 28`)!
            let rem = i64::from(STANDARD_EAT_TICKS) - elapsed;
            if rem <= 25 && rem % 4 == 0 {
                if item_id == 335 || (item_id == 373 && (damage & 0x4000) == 0) {
                    use_sounds.push((p.conn_id, p.dimension, true, p.x, p.y, p.z));
                } else if is_food(item_id) {
                    use_sounds.push((p.conn_id, p.dimension, false, p.x, p.y, p.z));
                }
            }
            continue;
        }
        if item_id == 335 {
            p.item_use_start_tick = None;
            finished.push(FinishedUse::MilkBucket {
                conn_id: p.conn_id,
                slot_idx,
            });
        } else if item_id == 373 && (damage & 0x4000) == 0 {
            let custom_effects = p.inventory[slot_idx].as_ref().and_then(potion_overrides);
            p.item_use_start_tick = None;
            finished.push(FinishedUse::DrinkPotion {
                conn_id: p.conn_id,
                slot_idx,
                damage,
                custom_effects,
            });
        } else if is_food(item_id) {
            p.item_use_start_tick = None;
            finished.push(FinishedUse::Food {
                conn_id: p.conn_id,
                slot_idx,
                item_id,
                damage,
            });
        }
    }

    for (cid, dim, is_drink, px, py, pz) in use_sounds {
        if is_drink {
            let pitch = 0.9 + world.rng.next_float() * 0.1;
            broadcast_sound_near_except(players, dim, cid, "random.drink", px, py, pz, 0.5, pitch);
        } else {
            let vol = 0.5 + 0.5 * (world.rng.next_int(2) as f32);
            let pitch = 1.0 + (world.rng.next_float() - world.rng.next_float()) * 0.2;
            broadcast_sound_near_except(players, dim, cid, "random.eat", px, py, pz, vol, pitch);
        }
    }

    for action in finished {
        match action {
            FinishedUse::Food {
                conn_id,
                slot_idx,
                item_id,
                damage,
            } => {
                let mut food_effects: Vec<(u8, u8, i32)> = Vec::new();
                let mut return_bowl = false;
                let mut burp_pos: Option<(i32, f64, f64, f64)> = None;
                // ItemFood checks hunger on right-click. A Saturation effect can fill
                // the bar during eating without cancelling the final bite.
                if let Some(p) = players.get_mut(&conn_id)
                    && p.gamemode != 1
                    && p.gamemode != 3
                {
                    let (food_gain, sat_gain) = food_stats(item_id, damage)
                        .map(|fs| (i32::from(fs.hunger), fs.saturation_points()))
                        .unwrap_or_else(|| food_nutrition(item_id));
                    p.food = (p.food + food_gain).min(20);
                    p.saturation = (p.saturation + sat_gain).min(p.food as f32);
                    *p.stats_use_item.entry(item_id).or_insert(0) += 1;
                    p.send(pkt_update_health(p.health, p.food, p.saturation));
                    p.send(pkt_entity_status(p.entity_id, 9));
                    burp_pos = Some((p.dimension, p.x, p.y, p.z));
                    if let Some(fs) = food_stats(item_id, damage) {
                        for eff in fs.effects {
                            if eff.probability >= 1.0
                                || (world.rng.next_double() as f32) < eff.probability
                            {
                                food_effects.push((
                                    eff.effect_id,
                                    eff.amplifier,
                                    eff.duration_ticks as i32,
                                ));
                            }
                        }
                    }
                    if p.gamemode != 1 {
                        if matches!(item_id, 282 | 413) {
                            return_bowl = true;
                        } else if let Some(stack) = p.inventory[slot_idx].as_mut() {
                            if stack.count <= 1 {
                                p.inventory[slot_idx] = None;
                            } else {
                                stack.count -= 1;
                            }
                            let updated = p.inventory[slot_idx].clone();
                            p.send(pkt_set_slot(0, slot_idx as i16, updated.as_ref()));
                        }
                    }
                }
                if let Some((bdim, bx, by, bz)) = burp_pos {
                    let pitch = 0.9 + world.rng.next_float() * 0.1;
                    broadcast_sound_near(players, bdim, "random.burp", bx, by, bz, 0.5, pitch);
                }
                if return_bowl {
                    replace_held_item_in_survival(
                        conn_id,
                        slot_idx,
                        ItemStack::new(281, 1, 0),
                        world,
                        players,
                        next_entity_id,
                    );
                }
                sync_player_flags_now(conn_id, world, players);
                for (eid, amp, dur) in food_effects {
                    apply_potion_effect_to_player(
                        conn_id,
                        eid,
                        amp,
                        dur,
                        1.0,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            }
            FinishedUse::DrinkPotion {
                conn_id,
                slot_idx,
                damage,
                custom_effects,
            } => {
                if let Some(p) = players.get_mut(&conn_id) {
                    *p.stats_use_item.entry(373).or_insert(0) += 1;
                    p.send(pkt_entity_status(p.entity_id, 9));
                    let (dim, px, py, pz) = (p.dimension, p.x, p.y, p.z);
                    let pitch = 0.9 + world.rng.next_float() * 0.1;
                    broadcast_sound_near_except(
                        players,
                        dim,
                        conn_id,
                        "random.drink",
                        px,
                        py,
                        pz,
                        0.5,
                        pitch,
                    );
                }
                sync_player_flags_now(conn_id, world, players);
                // ItemPotion.onItemUseFinish adds a timed effect even for instant
                // types. A custom drink can therefore heal for several ticks.
                if let Some(custom) = custom_effects {
                    for ce in custom {
                        add_timed_player_effect(
                            conn_id, ce.id, ce.amplifier, ce.duration_ticks,
                            ce.ambient, ce.show_particles, world, players,
                        );
                    }
                } else if let Some((eff_id, amp, dur)) = decode_potion_damage(damage) {
                    add_timed_player_effect(conn_id, eff_id, amp, dur, false, true, world, players);
                }
                replace_held_item_in_survival(
                    conn_id,
                    slot_idx,
                    ItemStack::new(374, 1, 0),
                    world,
                    players,
                    next_entity_id,
                );
            }
            FinishedUse::MilkBucket { conn_id, slot_idx } => {
                let removed: Option<(i32, i32, f64, f64, f64, Vec<u8>, bool, Option<WirePacket>)> =
                    players.get_mut(&conn_id).map(|p| {
                        *p.stats_use_item.entry(335).or_insert(0) += 1;
                        p.send(pkt_entity_status(p.entity_id, 9));
                        let had_hb = p.effects.contains_key(&21);
                        let had_move = p.effects.contains_key(&1) || p.effects.contains_key(&2);
                        let ids: Vec<u8> = p.effects.keys().copied().collect();
                        p.effects.clear();
                        let spkt = had_move.then(|| pkt_player_movement_speed(p));
                        if had_hb && p.health > 20.0 {
                            p.health = 20.0;
                            p.send(pkt_update_health(p.health, p.food, p.saturation));
                        }
                        (p.entity_id, p.dimension, p.x, p.y, p.z, ids, had_hb, spkt)
                    });
                if let Some((eid, dim, px, py, pz, eff_ids, had_hb, spkt)) = removed {
                    for eff_id in eff_ids {
                        broadcast_dim(players, dim, &pkt_remove_entity_effect(eid, eff_id as i8));
                    }
                    if had_hb {
                        broadcast_dim(players, dim, &pkt_entity_max_health(eid, 20.0));
                    }
                    if let Some(pkt) = spkt {
                        broadcast_dim(players, dim, &pkt);
                    }
                    let extra = world.player_extra.entry(conn_id).or_default();
                    if extra.absorption_amount > 0.0 {
                        extra.absorption_amount = 0.0;
                        broadcast_dim(players, dim, &pkt_entity_metadata_absorption(eid, 0.0));
                    }
                    let pitch = 0.9 + world.rng.next_float() * 0.1;
                    broadcast_sound_near_except(
                        players,
                        dim,
                        conn_id,
                        "random.drink",
                        px,
                        py,
                        pz,
                        0.5,
                        pitch,
                    );
                }
                sync_player_flags_now(conn_id, world, players);
                replace_held_item_in_survival(
                    conn_id,
                    slot_idx,
                    ItemStack::new(325, 1, 0),
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
    }
}

#[inline]
pub(crate) fn food_nutrition(item_id: i16) -> (i32, f32) {
    food_stats(item_id, 0)
        .map(|fs| (i32::from(fs.hunger), fs.saturation_points()))
        .unwrap_or((4, 2.4))
}



/// Handle `C08` when `face == -1` (right-click in air: throwables, buckets, bow draw, food).
pub(crate) fn handle_use_item_in_air(
    conn_id: u64,
    held_slot_idx: usize,
    item: &ItemStack,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    match item.item_id {
        // Snowball (332)
        332 => {
            spawn_projectile_from_player(
                conn_id,
                ProjectileKind::Snowball,
                1.5,
                0.0,
                0.03,
                0.99,
                0,
                world,
                players,
                next_entity_id,
            );
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(332).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        // Egg (344)
        344 => {
            spawn_projectile_from_player(
                conn_id,
                ProjectileKind::Egg,
                1.5,
                0.0,
                0.03,
                0.99,
                0,
                world,
                players,
                next_entity_id,
            );
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(344).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        // Ender Pearl (368): exact vanilla `ItemEnderPearl.onItemRightClick` (`ItemEnderPearl.java:17-19`):
        // Creative players (`gamemode == 1`) CANNOT throw Ender Pearls!
        368 => {
            if players.get(&conn_id).is_some_and(|p| p.gamemode == 1 || p.gamemode == 3) {
                return;
            }
            spawn_projectile_from_player(
                conn_id,
                ProjectileKind::EnderPearl,
                1.5,
                0.0,
                0.03,
                0.99,
                0,
                world,
                players,
                next_entity_id,
            );
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(368).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        // Splash Potion (373 with damage & 0x4000 != 0)
        373 if (item.damage & 0x4000) != 0 => {
            let custom_effects = potion_overrides(item);
            spawn_projectile_from_player(
                conn_id,
                ProjectileKind::SplashPotion,
                0.5,
                -20.0,
                0.05,
                0.99,
                item.damage,
                world,
                players,
                next_entity_id,
            );
            if let Some(custom_effects) = custom_effects
                && let Some(last_proj) = world.projectiles.last()
            {
                world
                    .projectile_custom_potions
                    .insert(last_proj.entity_id, custom_effects);
            }
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(373).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        // Drinkable Potion (373 without 0x4000) & Milk Bucket (335) — 32-tick drink timer
        373 | 335 => {
            if let Some(p) = players.get_mut(&conn_id) {
                p.item_use_start_tick = Some(world.world_age);
            }
            sync_player_flags_now(conn_id, world, players);
        }
        // Bottle o' Enchanting (384)
        384 => {
            spawn_projectile_from_player(
                conn_id,
                ProjectileKind::ExpBottle,
                0.7,
                -20.0,
                0.07,
                0.99,
                0,
                world,
                players,
                next_entity_id,
            );
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(384).or_insert(0) += 1;
            }
            consume_held_item_in_survival(conn_id, held_slot_idx, players);
        }
        // Glass Bottle (374) in air: exact vanilla `ItemGlassBottle.onItemRightClick` (`ItemGlassBottle.java:18-48`):
        // liquid-aware 5.0-block raycast hitting Water (`8|9`, any level) fills Water Bottle (`373:0`) without consuming water!
        374 => {
            let Some((dim, ox, oy, oz, yaw, pitch, gm)) = players.get(&conn_id).map(|p| {
                (
                    p.dimension,
                    p.x,
                    p.y + p.eye_height(),
                    p.z,
                    p.yaw,
                    p.pitch,
                    p.gamemode,
                )
            }) else {
                return;
            };
            if gm == 3 {
                return;
            }
            let (dx, dy, dz) = look_direction(yaw, pitch);
            for step in 1..=100 {
                let d = f64::from(step) * 0.05;
                let block_pos = BlockPos::new(
                    (ox + dx * d).floor() as i32,
                    (oy + dy * d).floor() as i32,
                    (oz + dz * d).floor() as i32,
                );
                if !(0..256).contains(&block_pos.y) {
                    continue;
                }
                let block_state = world.get_block_in_dim(dim, block_pos);
                let block_id = block_state >> 4;
                if block_id == 0 {
                    continue;
                }
                if block_id == 8 || block_id == 9 {
                    if gm == 2 && !item.can_place_on_block(block_id) {
                        return;
                    }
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
                }
                return;
            }
        }
        // Lily Pad (111) in air: exact vanilla `ItemLilyPad.onItemRightClick` (`ItemLilyPad.java:20-49`):
        // liquid-aware 5.0-block raycast hitting Water source (`(8|9) && meta == 0`) with Air above places Lily Pad!
        111 => {
            let Some((dim, ox, oy, oz, yaw, pitch, gm)) = players.get(&conn_id).map(|p| {
                (
                    p.dimension,
                    p.x,
                    p.y + p.eye_height(),
                    p.z,
                    p.yaw,
                    p.pitch,
                    p.gamemode,
                )
            }) else {
                return;
            };
            if gm == 3 {
                return;
            }
            let (dx, dy, dz) = look_direction(yaw, pitch);
            for step in 1..=100 {
                let d = f64::from(step) * 0.05;
                let block_pos = BlockPos::new(
                    (ox + dx * d).floor() as i32,
                    (oy + dy * d).floor() as i32,
                    (oz + dz * d).floor() as i32,
                );
                if !(0..256).contains(&block_pos.y) {
                    continue;
                }
                let block_state = world.get_block_in_dim(dim, block_pos);
                let block_id = block_state >> 4;
                if block_id == 0 {
                    continue;
                }
                if (block_id == 8 || block_id == 9) && (block_state & 0x0F) == 0 {
                    if gm == 2 && !item.can_place_on_block(block_id) {
                        return;
                    }
                    let up = BlockPos::new(block_pos.x, block_pos.y + 1, block_pos.z);
                    if up.y < 256
                        && (world.get_block_in_dim(dim, up) >> 4) == 0
                        && world.world_border.contains_block_in_dim(dim, up)
                    {
                        let lily_state = 111 << 4;
                        world.set_block_in_dim(dim, up, lily_state);
                        broadcast_dim(players, dim, &pkt_block_change(up, lily_state));
                        play_block_place_sound(dim, up, 111, players);
                        if let Some(p) = players.get_mut(&conn_id) {
                            p.blocks_placed += 1;
                            *p.stats_use_item.entry(111).or_insert(0) += 1;
                        }
                        consume_held_item_in_survival(conn_id, held_slot_idx, players);
                        on_block_changed_in_dim(dim, up, world, players, next_entity_id);
                    }
                }
                return;
            }
        }
        // Spawn Egg (383) in air: exact vanilla `ItemMonsterPlacer.onItemRightClick` (`ItemMonsterPlacer.java:86-123`):
        // liquid-aware 5.0-block raycast hitting Water/Lava (`8..=11`) spawns mob on the liquid surface!
        383 => {
            let Some((dim, ox, oy, oz, yaw, pitch, gm)) = players.get(&conn_id).map(|p| {
                (
                    p.dimension,
                    p.x,
                    p.y + p.eye_height(),
                    p.z,
                    p.yaw,
                    p.pitch,
                    p.gamemode,
                )
            }) else {
                return;
            };
            if gm == 3 {
                return;
            }
            let (dx, dy, dz) = look_direction(yaw, pitch);
            for step in 1..=100 {
                let d = f64::from(step) * 0.05;
                let block_pos = BlockPos::new(
                    (ox + dx * d).floor() as i32,
                    (oy + dy * d).floor() as i32,
                    (oz + dz * d).floor() as i32,
                );
                if !(0..256).contains(&block_pos.y) {
                    continue;
                }
                let block_state = world.get_block_in_dim(dim, block_pos);
                let block_id = block_state >> 4;
                if block_id == 0 {
                    continue;
                }
                if matches!(block_id, 8..=11) {
                    if gm == 2 && !item.can_place_on_block(block_id) {
                        return;
                    }
                    let mtype = (item.damage & 0xFF) as u8;
                    if let Some(meid) = spawn_server_mob_in_dim(
                        mtype,
                        dim,
                        f64::from(block_pos.x) + 0.5,
                        f64::from(block_pos.y) + 0.5,
                        f64::from(block_pos.z) + 0.5,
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
                            broadcast_dim(players, dim, &pkt_entity_metadata_custom_name(meid, cname));
                        }
                        if let Some(p) = players.get_mut(&conn_id) {
                            *p.stats_use_item.entry(383).or_insert(0) += 1;
                        }
                        consume_held_item_in_survival(conn_id, held_slot_idx, players);
                    }
                }
                return;
            }
        }
        // Eye of Ender (381) -> exact 1-to-1 port of `ItemEnderEye.onItemRightClick` +
        // `EntityEnderEye.moveTowards` (`ItemEnderEye.java:109-134`, `EntityEnderEye.java:28-54`).
        381 => {
            if let Some((dim, px, py, pz)) = players
                .get(&conn_id)
                .map(|p| (p.dimension, p.x, p.y, p.z))
            {
                // ChunkProviderGenerate.getStrongholdGen remains available
                // even if MapFeatures disables ordinary structure placement.
                if dim == 0 && !world.config.superflat {
                    let ppos = BlockPos::from_doubles(px, py, pz);
                    let target = world.nearest_stronghold_pos(ppos);
                    let tx = f64::from(target.x);
                    let ty = f64::from(target.y);
                    let tz = f64::from(target.z);
                    let dx = tx - px;
                    let dz = tz - pz;
                    let horiz_dist = (dx * dx + dz * dz).sqrt() as f32;
                    let (eye_target_x, eye_target_y, eye_target_z) = if horiz_dist > 12.0 {
                        (
                            px + dx / f64::from(horiz_dist) * 12.0,
                            py + 8.0,
                            pz + dz / f64::from(horiz_dist) * 12.0,
                        )
                    } else {
                        (tx, ty, tz)
                    };
                    let eye_drop_on_despawn = world.rng.next_int(5) > 0;
                    let eid = *next_entity_id;
                    *next_entity_id += 1;

                    // `EntityTrackerEntry.java:435`: `new S0EPacketSpawnObject(entity, 72)` (`data = 0`)
                    broadcast_dim(
                        players,
                        dim,
                        &pkt_spawn_object(eid, 72, px, py, pz, 0.0, 0.0, 0, 0.0, 0.0, 0.0),
                    );
                    broadcast_dim(players, dim, &pkt_entity_velocity(eid, 0.0, 0.0, 0.0));
                    let bow_pitch = (0.4 / (world.rng.next_double() * 0.4 + 0.8)) as f32;
                    broadcast_sound_near(players, dim, "random.bow", px, py, pz, 0.5, bow_pitch);
                    broadcast_effect_near(players, dim, 1002, ppos, 0);

                    world.projectiles.push(ActiveProjectile {
                        entity_id: eid,
                        kind: ProjectileKind::EyeOfEnder,
                        owner_conn_id: conn_id,
                        dimension: dim,
                        x: px,
                        y: py,
                        z: pz,
                        vx: 0.0,
                        vy: 0.0,
                        vz: 0.0,
                        yaw: 0.0,
                        pitch: 0.0,
                        gravity: 0.0,
                        drag: 1.0,
                        age_ticks: 0,
                        potion_damage: 0,
                        bow_power: 0,
                        bow_punch: 0,
                        bow_flame: false,
                        eye_target_x,
                        eye_target_y,
                        eye_target_z,
                        eye_drop_on_despawn,
                        in_ground: false,
                        stuck_block: None,
                        can_pickup: false,
                        ticks_in_ground: 0,
                    });
                    if let Some(p) = players.get_mut(&conn_id) {
                        *p.stats_use_item.entry(381).or_insert(0) += 1;
                    }
                    consume_held_item_in_survival(conn_id, held_slot_idx, players);
                }
            }
        }
        // Firework Rocket (401): exact vanilla 1.8.9 `ItemFirework.java` ONLY overrides `onItemUse`
        // (clicking on a block face, handled in `blocks.rs`); right-clicking in air does NOTHING
        // (air rocket boosting was added in 1.11.1 for Elytra).
        401 => {}
        // Armor (298..=317): exact vanilla 1.8.9 `ItemArmor.onItemRightClick` (`ItemArmor.java:144-153`):
        // right-clicking any armor piece auto-equips it into its armor slot if that slot is empty!
        298..=317 => {
            if let Some(armor_slot) = shift_click_armor_slot_for_item(item.item_id) {
                let eq_slot = (9 - armor_slot) as i16; // 5->4 helmet, 6->3 chest, 7->2 legs, 8->1 boots
                let mut equip_bcast: Option<(i32, i32, ItemStack)> = None;
                if let Some(p) = players.get_mut(&conn_id)
                    && p.inventory[armor_slot].is_none()
                    && let Some(mut held_stack) = p.inventory[held_slot_idx].clone()
                    && held_stack.item_id == item.item_id
                {
                    let mut equipped = held_stack.clone();
                    equipped.count = 1;
                    p.inventory[armor_slot] = Some(equipped.clone());
                    p.send(pkt_set_slot(0, armor_slot as i16, Some(&equipped)));
                    if held_stack.count <= 1 {
                        p.inventory[held_slot_idx] = None;
                        p.send(pkt_set_slot(0, held_slot_idx as i16, None));
                    } else {
                        held_stack.count -= 1;
                        p.inventory[held_slot_idx] = Some(held_stack.clone());
                        p.send(pkt_set_slot(0, held_slot_idx as i16, Some(&held_stack)));
                    }
                    equip_bcast = Some((p.dimension, p.entity_id, equipped));
                }
                if let Some((dim, peid, equipped)) = equip_bcast {
                    let pkt = pkt_entity_equipment(peid, eq_slot, Some(&equipped));
                    for (&oid, other) in players.iter() {
                        if oid != conn_id && other.dimension == dim {
                            other.send(pkt.clone());
                        }
                    }
                }
            }
        }
        // Empty Map (395) in air: replace 1 Empty Map with Filled Map (358:map_id) + send S34PacketMaps!
        395 => {
            handle_use_empty_map(conn_id, held_slot_idx, world, players, next_entity_id);
        }
        // Carrot on a Stick (398): boost speed when riding a Pig (90) and damage rod by 1!
        398 => {
            handle_carrot_on_a_stick_boost(conn_id, held_slot_idx, world, players);
        }
        // Fishing Rod (346): cast bobber (`S0E type=90`) or reel in fish + XP!
        346 => {
            handle_fishing_rod_use(conn_id, world, players, next_entity_id);
        }
        // Boat (333) in air: exact vanilla liquid-aware 5.0-block raycast (`ItemBoat.java:40-87`)
        // so boats place onto water/solid surfaces and never spawn floating in mid-air!
        333 => {
            if let Some((px, py, pz, yaw, pitch, dim, gm)) = players.get(&conn_id).map(|p| {
                (
                    p.x,
                    p.y + p.eye_height(),
                    p.z,
                    p.yaw,
                    p.pitch,
                    p.dimension,
                    p.gamemode,
                )
            }) {
                if gm == 2 || gm == 3 {
                    return;
                }
                let (dx, dy, dz) = look_direction(yaw, pitch);
                let mut hit_pos: Option<BlockPos> = None;
                for step in 1..=100 {
                    let d = f64::from(step) * 0.05;
                    let block_pos = BlockPos::new(
                        (px + dx * d).floor() as i32,
                        (py + dy * d).floor() as i32,
                        (pz + dz * d).floor() as i32,
                    );
                    if !(0..256).contains(&block_pos.y) {
                        continue;
                    }
                    let block_state = world.get_block_in_dim(dim, block_pos);
                    let block_id = block_state >> 4;
                    if block_id != 0 {
                        hit_pos = Some(block_pos);
                        break;
                    }
                }
                if let Some(mut block_pos) = hit_pos {
                    if (world.get_block_in_dim(dim, block_pos) >> 4) == 78 {
                        block_pos = BlockPos::new(block_pos.x, block_pos.y - 1, block_pos.z);
                    }
                    let bx = f64::from(block_pos.x) + 0.5;
                    let by = f64::from(block_pos.y) + 1.0;
                    let bz = f64::from(block_pos.z) + 0.5;
                    // Reject spawn if Boat AABB (shrunk by 0.1 per `ItemBoat.java:73`) intersects solid blocks.
                    let mut blocked = false;
                    let min_bx = (bx - 0.65).floor() as i32;
                    let max_bx = (bx + 0.65).floor() as i32;
                    let min_by = (by + 0.1).floor() as i32;
                    let max_by = (by + 0.5).floor() as i32;
                    let min_bz = (bz - 0.65).floor() as i32;
                    let max_bz = (bz + 0.65).floor() as i32;
                    'check_boat: for cx in min_bx..=max_bx {
                        for cy in min_by..=max_by {
                            for cz in min_bz..=max_bz {
                                let cst = world.get_block_in_dim(dim, BlockPos::new(cx, cy, cz));
                                let cbid = cst >> 4;
                                if cbid == 78 && f64::from(cy) + f64::from(cst & 7) * 0.125 <= by + 0.1 {
                                    continue;
                                }
                                if is_projectile_blocking(cbid) {
                                    blocked = true;
                                    break 'check_boat;
                                }
                            }
                        }
                    }
                    if !blocked {
                        let boat_yaw =
                            ((((f64::from(yaw) * 4.0 / 360.0 + 0.5).floor() as i32) & 3) - 1) as f32
                                * 90.0;
                        spawn_server_vehicle(
                            VehicleKind::Boat,
                            dim,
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
            }
        }
        // ItemBucket.onItemRightClick performs one five-block ray from the player's
        // eyes. The preceding block interaction packet may have hit a plant or web.
        325..=327 => {
            use valkyria_world::physics_bridge::{BlockRayMode, raycast_blocks_with_mode};
            let Some(p) = players.get(&conn_id) else { return };
            if matches!(p.gamemode, 2 | 3) {
                return;
            }
            let dim = p.dimension;
            let origin = [p.x, p.y + p.eye_height(), p.z];
            let (dx, dy, dz) = look_direction(p.yaw, p.pitch);
            let mode = if item.item_id == 325 {
                BlockRayMode::FluidSource
            } else {
                BlockRayMode::CollisionOnly
            };
            let Some(hit) = raycast_blocks_with_mode(
                &server_block_lookup(world, dim), origin, [dx, dy, dz], 5.0, mode,
            ) else { return };
            if !world.world_border.contains_block_in_dim(dim, hit.pos) {
                return;
            }
            let result = if item.item_id == 325 {
                let state = world.get_block_in_dim(dim, hit.pos);
                let filled = match (state >> 4, state & 15) {
                    (8 | 9, 0) => 326,
                    (10 | 11, 0) => 327,
                    _ => return,
                };
                world.set_block_in_dim(dim, hit.pos, block_states::AIR);
                broadcast_dim(players, dim, &pkt_block_change(hit.pos, block_states::AIR));
                enqueue_neighbor_fluids_in_dim(dim, hit.pos, world);
                on_block_changed_in_dim(dim, hit.pos, world, players, next_entity_id);
                filled
            } else {
                let [x, y, z] = hit.face.normal();
                let target = BlockPos::new(hit.pos.x + x, hit.pos.y + y, hit.pos.z + z);
                if !world.world_border.contains_block_in_dim(dim, target)
                    || !try_place_bucket_liquid_in_dim(dim, target, item.item_id == 326, world, players, next_entity_id)
                {
                    return;
                }
                325
            };
            if let Some(p) = players.get_mut(&conn_id) {
                *p.stats_use_item.entry(item.item_id).or_insert(0) += 1;
            }
            replace_held_item_in_survival(
                conn_id, held_slot_idx, ItemStack::new(result, 1, 0), world, players, next_entity_id,
            );
        }
        // Swords (267, 268, 272, 276, 283) — right-click starts sword blocking (50% damage reduction, K-P1-5)!
        id if valkyria_nbt::is_sword(id) => {
            if let Some(p) = players.get_mut(&conn_id) {
                p.item_use_start_tick = Some(world.world_age);
            }
            sync_player_flags_now(conn_id, world, players);
        }
        // Bow (261) — record draw start tick
        261 => {
            let mut started = false;
            if let Some(p) = players.get_mut(&conn_id) {
                let has_arrow = p.gamemode == 1
                    || (9..45).any(|i| p.inventory[i].as_ref().is_some_and(|s| s.item_id == 262));
                if has_arrow {
                    p.item_use_start_tick = Some(world.world_age);
                    started = true;
                }
            }
            if started {
                sync_player_flags_now(conn_id, world, players);
            }
        }
        // Written Book (387) in air: exact vanilla `ItemEditableBook.onItemRightClick` (`ItemEditableBook.java:51-91`):
        // 1) `resolveContents`: if `resolved` is absent/false, mark `resolved: 1b`, validate & normalize pages to JSON,
        //    and sync `S2F SetSlot` for the held hotbar slot.
        // 2) `EntityPlayerMP.displayGUIBook`: send `S3F MC|BOpen`.
        // 3) Increment `stat.useItem.387`.
        387 => {
            let book_resolve_ctx: Option<((f64, f64, f64), i32, String, Vec<String>)> =
                players.get(&conn_id).and_then(|p| {
                    let held = p.inventory[held_slot_idx].as_ref()?;
                    if held.item_id != 387 {
                        return None;
                    }
                    let root = held.nbt.as_ref()?;
                    if root.get_byte("resolved").unwrap_or(0) != 0 {
                        return None;
                    }
                    let valid = root.get_string("title").is_some_and(|t| t.chars().count() <= 32)
                        && root.get_string("author").is_some()
                        && root.get_list("pages").is_some_and(|pages| {
                            pages.iter().all(|tag| {
                                matches!(tag, NbtTag::String(s) if s.len() <= 32767)
                            })
                        });
                    if !valid {
                        return None;
                    }
                    let raw_pages: Vec<String> = root
                        .get_list("pages")
                        .map(|pages| {
                            pages
                                .iter()
                                .filter_map(|tag| match tag {
                                    NbtTag::String(s) => Some(s.clone()),
                                    _ => None,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(((p.x, p.y, p.z), p.dimension, p.username.clone(), raw_pages))
                });
            let resolved_pages: Option<Vec<String>> =
                book_resolve_ctx.map(|(origin, dim, uname, raw_pages)| {
                    raw_pages
                        .into_iter()
                        .map(|raw| {
                            // Exact vanilla `ItemEditableBook.resolveContents` (`ItemEditableBook.java:78-83`):
                            // parse JSON and run `ChatComponentProcessor.processComponent(player, comp, player)`,
                            // falling back to plain `{"text":"..."}` on non-JSON or processor error.
                            let trimmed = raw.trim();
                            let looks_json = (trimmed.starts_with('{') && trimmed.ends_with('}'))
                                || (trimmed.starts_with('[') && trimmed.ends_with(']'))
                                || (trimmed.starts_with('"')
                                    && trimmed.ends_with('"')
                                    && trimmed.len() >= 2);
                            if looks_json
                                && let Ok(processed) = process_chat_component_json(
                                    trimmed,
                                    origin,
                                    dim,
                                    Some(ResolvedEntity::Player(conn_id)),
                                    Some(&uname),
                                    world,
                                    players,
                                )
                            {
                                processed
                            } else {
                                let mut escaped = String::with_capacity(raw.len() + 16);
                                escaped.push_str("{\"text\":\"");
                                for ch in raw.chars() {
                                    match ch {
                                        '\\' => escaped.push_str("\\\\"),
                                        '"' => escaped.push_str("\\\""),
                                        '\n' => escaped.push_str("\\n"),
                                        '\r' => escaped.push_str("\\r"),
                                        '\t' => escaped.push_str("\\t"),
                                        c if (c as u32) < 0x20 => {}
                                        c => escaped.push(c),
                                    }
                                }
                                escaped.push_str("\"}");
                                escaped
                            }
                        })
                        .collect()
                });
            if let Some(p) = players.get_mut(&conn_id) {
                if let Some(ref mut held) = p.inventory[held_slot_idx]
                    && held.item_id == 387
                    && let Some(ref mut root) = held.nbt
                    && root.get_byte("resolved").unwrap_or(0) == 0
                {
                    root.set_byte("resolved", 1);
                    if let Some(new_pages) = resolved_pages {
                        root.set_list(
                            "pages",
                            new_pages.into_iter().map(NbtTag::String).collect(),
                        );
                        let synced = held.clone();
                        p.send(pkt_set_slot(0, held_slot_idx as i16, Some(&synced)));
                    }
                }
                *p.stats_use_item.entry(387).or_insert(0) += 1;
                p.send(pkt_custom_payload("MC|BOpen", &[]));
            }
        }
        // Food items — vanilla `EntityPlayer.canEat(alwaysEdible)` (`!disableDamage`): Creative (`1`) & Spectator (`3`) CANNOT eat!
        id if is_food(id) => {
            let always_edible =
                food_stats(id, item.damage).is_some_and(|fs| fs.always_edible) || id == 322;
            let mut eat_anim: Option<(i32, i32)> = None;
            if let Some(p) = players.get_mut(&conn_id)
                && p.gamemode != 1
                && p.gamemode != 3
                && (p.food < 20 || always_edible)
            {
                p.item_use_start_tick = Some(world.world_age);
                eat_anim = Some((p.entity_id, p.dimension));
            }
            if let Some((eid, dim)) = eat_anim {
                sync_player_flags_now(conn_id, world, players);
                // Exact vanilla `EntityPlayerMP.setItemInUse` (`EntityPlayerMP.java:757-759`):
                // broadcast `S0B(eid, 3)` (`EAT_FOOD`) animation!
                broadcast_dim(players, dim, &pkt_entity_animation(eid, 3));
            }
        }
        _ => {}
    }
}

/// Teleport Dragon Egg (`122`) to a random nearby air position via `compute_dragon_egg_teleport`
/// and broadcast portal particles (`S2A id=24`).
pub(crate) fn try_teleport_dragon_egg(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let seed = ((u64::from(world.rng.next_int(1 << 30))) << 32)
        ^ u64::from(world.rng.next_int(1 << 30))
        ^ (world.world_age as u64)
        ^ ((pos.x as i64 as u64).wrapping_mul(31))
        ^ ((pos.z as i64 as u64).wrapping_mul(17));
    let Some(dest) = compute_dragon_egg_teleport(pos, seed, |p| world.get_block_in_dim(dimension, p))
    else {
        return false;
    };
    world.set_block_in_dim(dimension, pos, block_states::AIR);
    world.set_block_in_dim(dimension, dest, 122 << 4);
    broadcast_dim(players, dimension, &pkt_block_change(pos, block_states::AIR));
    broadcast_dim(players, dimension, &pkt_block_change(dest, 122 << 4));
    for p in [pos, dest] {
        broadcast_dim(
            players,
            dimension,
            &pkt_particles(
                24, // PORTAL
                false,
                p.x as f32 + 0.5,
                p.y as f32 + 0.5,
                p.z as f32 + 0.5,
                0.4,
                0.5,
                0.4,
                0.1,
                32,
                &[],
            ),
        );
    }
    settle_falling_column_in_dim(dimension, dest, world, players, next_entity_id);
    true
}

/// Reverse lookup from legacy Flower Pot (`140`) metadata `1..=15` to `(item_id, damage)`.
#[inline]
pub(crate) fn flower_pot_item_for_meta(meta: u16) -> Option<(i16, i16)> {
    match meta {
        1 => Some((38, 0)),  // Poppy
        2 => Some((37, 0)),  // Dandelion
        3 => Some((6, 0)),   // Oak Sapling
        4 => Some((6, 1)),   // Spruce Sapling
        5 => Some((6, 2)),   // Birch Sapling
        6 => Some((6, 3)),   // Jungle Sapling
        7 => Some((40, 0)),  // Red Mushroom
        8 => Some((39, 0)),  // Brown Mushroom
        9 => Some((81, 0)),  // Cactus
        10 => Some((32, 0)), // Dead Bush
        11 => Some((31, 2)), // Fern
        12 => Some((6, 4)),  // Acacia Sapling
        13 => Some((6, 5)),  // Dark Oak Sapling
        14 => Some((38, 1)), // Blue Orchid
        15 => Some((38, 2)), // Allium
        _ => None,
    }
}

/// Spawn an ascending Firework Rocket entity (`S0E type=76`) in `dim` carrying optional `Fireworks` NBT
/// (flight duration `10 * (1 + Flight) + rand(6) + rand(7)` ticks, `EntityFireworkRocket.java:29-42`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_firework_rocket_in_dim(
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    conn_id: u64,
    firework_item: Option<&ItemStack>,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> i32 {
    let entity_id = *next_entity_id;
    *next_entity_id += 1;
    let mut flight: i32 = 1;
    let stack_for_dw = if let Some(item) = firework_item {
        if let Some(ref root) = item.nbt
            && let Some(fw) = root.get_compound("Fireworks")
            && let Some(fl) = fw.get_byte("Flight")
        {
            flight = flight.saturating_add(i32::from(fl));
        }
        let mut one = item.clone();
        one.count = 1;
        one
    } else {
        ItemStack::new(401, 1, 0)
    };
    let lifetime = (flight.max(1) * 10
        + world.rng.next_int(6) as i32
        + world.rng.next_int(7) as i32)
        .clamp(10, 600) as u16;
    let vx = next_gaussian(&mut world.rng) * 0.001;
    let vy = 0.05;
    let vz = next_gaussian(&mut world.rng) * 0.001;
    broadcast_dim(
        players,
        dimension,
        &pkt_spawn_object(entity_id, 76, x, y, z, 0.0, 0.0, 0, vx, vy, vz),
    );
    broadcast_dim(players, dimension, &pkt_entity_metadata_firework(entity_id, &stack_for_dw));
    broadcast_dim(players, dimension, &pkt_entity_velocity(entity_id, vx, vy, vz));
    broadcast_sound_near(players, dimension, "fireworks.launch", x, y, z, 3.0, 1.0);
    world
        .projectile_firework_meta
        .insert(entity_id, (lifetime, stack_for_dw));
    world.projectiles.push(ActiveProjectile {
        entity_id: entity_id,
        kind: ProjectileKind::Firework,
        owner_conn_id: conn_id,
        dimension: dimension,
        x,
        y,
        z,
        vx,
        vy,
        vz,
        yaw: 0.0,
        pitch: 0.0,
        gravity: -0.02,
        drag: 1.0,
        age_ticks: 0,
        potion_damage: 0,
        bow_power: 0,
        bow_punch: 0,
        bow_flame: false,
        eye_target_x: 0.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: false,
        stuck_block: None,
        can_pickup: false,
        ticks_in_ground: 0,
    });
    entity_id
}

/// Spawn an ascending Firework Rocket entity (`S0E type=76`) in the player's dimension.
pub(crate) fn spawn_firework_rocket(
    x: f64,
    y: f64,
    z: f64,
    conn_id: u64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> i32 {
    let (dim, held) = players
        .get(&conn_id)
        .map(|p| (p.dimension, p.held_item().cloned()))
        .unwrap_or((0, None));
    spawn_firework_rocket_in_dim(
        dim,
        x,
        y,
        z,
        conn_id,
        held.as_ref().filter(|s| s.item_id == 401),
        world,
        players,
        next_entity_id,
    )
}


/// Open a tamed Horse/Donkey/Mule inventory GUI (`S2D EntityHorse`) for `conn_id` (`EntityHorse.openGUI`).
pub(crate) fn open_horse_gui(
    conn_id: u64,
    horse_eid: i32,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) -> bool {
    let valid_horse = world
        .mobs
        .iter()
        .any(|m| {
            m.entity_id == horse_eid
                && m.mob_type == 100
                && m.tamed
                && !m.is_baby
                && (m.rider_conn_id.is_none() || m.rider_conn_id == Some(conn_id))
        });
    if !valid_horse {
        return false;
    }
    let slot_count = world
        .horse_inventories
        .get(&horse_eid)
        .map(|inv| inv.len().max(2))
        .unwrap_or(2); // slot 0 = saddle, slot 1 = armor (+ 15 chest slots if chested)
    world
        .horse_inventories
        .entry(horse_eid)
        .or_insert_with(|| vec![None; slot_count]);
    close_prev_window_for_container_switch(conn_id, world, players, None);
    if let Some(p) = players.get_mut(&conn_id) {
        let wid = p.allocate_window_id();
        let dimension = p.dimension as i8;
        p.open_window = Some(OpenContainer {
            window_id: wid,
            dimension: dimension,
            kind: OpenContainerKind::Horse {
                entity_id: horse_eid,
            },
            upper_len: slot_count,
        });
        p.send(pkt_open_window_horse(
            wid,
            r#"{"translate":"entity.horse.name"}"#,
            slot_count as u8,
            horse_eid,
        ));
        let items = collect_open_window_items(p, world);
        p.send(pkt_window_items(wid, &items));
        true
    } else {
        false
    }
}

/// Boost speed of a ridden Pig (`90`) when using Carrot on a Stick (`398`) and damage rod by 7 (`ItemCarrotOnAStick.java:18-30`).
pub(crate) fn handle_carrot_on_a_stick_boost(
    conn_id: u64,
    held_slot_idx: usize,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) -> bool {
    let Some((riding_eid, pyaw, has_durability)) = players.get(&conn_id).and_then(|p| {
        let entity_id = p.riding_entity_id?;
        let ok = p.inventory[held_slot_idx].as_ref().is_some_and(|st| {
            st.item_id == 398 && (max_tool_durability(398) - st.damage) >= 7
        });
        Some((entity_id, p.yaw, ok))
    }) else {
        return false;
    };
    if !has_durability {
        return false;
    }
    let can_boost = world
        .mobs
        .iter()
        .any(|m| m.entity_id == riding_eid && m.mob_type == 90 && m.boost_ticks == 0);
    if !can_boost {
        return false;
    }
    let boost_duration = 140u16 + world.rng.next_int(841) as u16;
    let Some(pig) = world
        .mobs
        .iter_mut()
        .find(|m| m.entity_id == riding_eid && m.mob_type == 90)
    else {
        return false;
    };
    let rad = f64::from(pyaw).to_radians();
    pig.boost_ticks = boost_duration;
    pig.vx = -rad.sin() * 0.45;
    pig.vz = rad.cos() * 0.45;
    pig.yaw = pyaw;
    pig.head_yaw = pyaw;
    let (pig_dim, vx, vy, vz) = (pig.dimension, pig.vx, pig.vy, pig.vz);
    world
        .mob_ai
        .entry(riding_eid)
        .or_insert_with(|| MobAiController::new_for_mob(90, false))
        .pig_boost_max_ticks = boost_duration;
    broadcast_dim(players, pig_dim, &pkt_entity_velocity(riding_eid, vx, vy, vz));

    // Damage Carrot on a Stick by 7 in Survival/Adventure (`ItemCarrotOnAStick.java:23-28`),
    // respecting `Unbreakable: 1b` & Unbreaking and reverting to Fishing Rod 346 preserving NBT on `damage > max_dur`.
    if let Some(p) = players.get_mut(&conn_id) {
        *p.stats_use_item.entry(398).or_insert(0) += 1;
        if p.gamemode != 1
            && p.gamemode != 3
            && let Some(stack) = p.inventory[held_slot_idx].as_mut()
            && stack.item_id == 398
            && !is_item_unbreakable(stack)
        {
            let max_dur = max_tool_durability(398);
            let unbreaking = applied_enchantment_level(stack, EnchantmentId::Unbreaking);
            let mut applied = 0i16;
            for _ in 0..7 {
                if unbreaking <= 0
                    || world.rng.next_double() < unbreaking_damage_probability(unbreaking, false)
                {
                    applied += 1;
                }
            }
            if applied > 0 {
                stack.damage = stack.damage.saturating_add(applied);
                if stack.damage > max_dur {
                    let mut rod = ItemStack::new(346, 1, 0);
                    rod.nbt = stack.nbt.clone();
                    p.inventory[held_slot_idx] = Some(rod.clone());
                    p.send(pkt_set_slot(0, held_slot_idx as i16, Some(&rod)));
                } else {
                    let updated = stack.clone();
                    p.send(pkt_set_slot(0, held_slot_idx as i16, Some(&updated)));
                }
            }
        }
    }
    true
}


/// Exact vanilla 1.8.9 `BlockBed.getSafeExitLocation` (`BlockBed.java:131-164`):
/// searches a 3x3 area around both bed halves at `bed_pos.y` for a 2-high unobstructed air/non-solid
/// column above a solid top surface. Returns `None` if the bed is missing or completely obstructed.
pub(crate) fn find_safe_bed_respawn(bed_pos: BlockPos, world: &mut ServerWorld) -> Option<BlockPos> {
    let block_state = world.get_block_in_dim(0, bed_pos);
    if (block_state >> 4) != 26 {
        return None;
    }
    let meta = (block_state & 0x0F) as u8;
    let (fx, fz) = horiz_offset(meta & 3);
    // If `bed_pos` is HEAD (`meta & 8 != 0`), foot is `-facing`; if FOOT, head is `+facing`.
    let (step_x, step_z) = if (meta & 8) != 0 {
        (-fx, -fz)
    } else {
        (fx, fz)
    };
    let has_room = |world: &mut ServerWorld, candidate: BlockPos| -> bool {
        if !(1..255).contains(&candidate.y) {
            return false;
        }
        let below = world.get_block_in_dim(0, BlockPos::new(candidate.x, candidate.y - 1, candidate.z));
        let feet = world.get_block_in_dim(0, candidate);
        let head = world.get_block_in_dim(0, BlockPos::new(candidate.x, candidate.y + 1, candidate.z));
        is_solid_top_surface(below)
            && !valkyria_world::interactions::is_material_solid(feet)
            && !valkyria_world::interactions::is_material_solid(head)
    };
    for part in 0..=1i32 {
        let min_x = bed_pos.x + step_x * part - 1;
        let min_z = bed_pos.z + step_z * part - 1;
        for cx in min_x..=(min_x + 2) {
            for cz in min_z..=(min_z + 2) {
                let cand = BlockPos::new(cx, bed_pos.y, cz);
                if has_room(world, cand) {
                    return Some(cand);
                }
            }
        }
    }
    None
}

pub(crate) fn handle_client_status(
    conn_id: u64,
    status: i32,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    match status {
        // 0 = PERFORM_RESPAWN (K-P0-4)
        0 => {
            let Some((was_dead, cur_dim, bed_opt, spawn_forced)) = players
                .get(&conn_id)
                .map(|p| (p.is_dead, p.dimension, p.spawn_point, p.spawn_forced))
            else {
                return;
            };
            if !was_dead && cur_dim != 1 {
                return;
            }
            let alive_end_exit = !was_dead && cur_dim == 1;
            // Vanilla `NetHandlerPlayServer.processClientStatus` (`NetHandlerPlayServer.java:767-777`):
            // dying in Hardcore mode disconnects the player instead of respawning!
            if world.hardcore && !alive_end_exit {
                if let Some(p) = players.get(&conn_id) {
                    let _ = p.tx.send(WriterCmd::DisconnectAndClose(pkt_disconnect(
                        r#"{"text":"You have died. Game over, man, it's game over!"}"#,
                    )));
                }
                disconnect_player_cleanup(conn_id, world, players, None);
                return;
            }
            let level_type = world.level_type().to_string();
            let difficulty = world.config.difficulty;
            let default_spawn = world.spawn_pos;
            // Exact vanilla `EntityPlayer.getBedSpawnLocation` (`EntityPlayer.java:1156-1169`):
            // verify bed exists AND has a safe 2-high unobstructed exit column above solid ground!
            let mut missing_bed_notify = false;
            let mut used_bed_spawn = false;
            let mut spawn = if let Some(sp) = bed_opt {
                if let Some(safe) = find_safe_bed_respawn(sp, world) {
                    used_bed_spawn = true;
                    safe
                } else if spawn_forced {
                    let feet_ok = !valkyria_world::interactions::is_material_solid(
                        world.get_block_in_dim(0, sp),
                    );
                    let head_ok = sp.y + 1 < 256
                        && !valkyria_world::interactions::is_material_solid(
                            world.get_block_in_dim(0, BlockPos::new(sp.x, sp.y + 1, sp.z)),
                        );
                    if feet_ok && head_ok {
                        used_bed_spawn = true;
                        sp
                    } else {
                        missing_bed_notify = true;
                        default_spawn
                    }
                } else {
                    missing_bed_notify = true;
                    default_spawn
                }
            } else {
                default_spawn
            };
            // Exact vanilla `ServerConfigurationManager.recreatePlayerEntity` (`ServerConfigurationManager.java:393-395`):
            // lift respawn Y until neither feet nor head collide with solid blocks (prevents world-spawn suffocation!).
            while spawn.y < 255 {
                let feet_solid = valkyria_world::interactions::is_material_solid(
                    world.get_block_in_dim(0, spawn),
                );
                let head_solid = valkyria_world::interactions::is_material_solid(
                    world.get_block_in_dim(0, BlockPos::new(spawn.x, spawn.y + 1, spawn.z)),
                );
                if !feet_solid && !head_solid {
                    break;
                }
                spawn.y += 1;
            }
            let overworld_others = collect_dim_other_players(conn_id, 0, world, players);
            let mut respawn_broadcast: Option<(i32, i32, WirePacket, [Option<ItemStack>; 5], u8)> = None;
            if let Some(p) = players.get_mut(&conn_id) {
                let entity_id = p.entity_id;
                let had_health_boost = !alive_end_exit && p.effects.contains_key(&21);
                if !alive_end_exit {
                    p.effects.clear();
                }
                if missing_bed_notify {
                    p.spawn_point = None;
                }
                let old_dim = p.dimension;
                if old_dim == 0 {
                    let old_chunks: Vec<(i32, i32)> = p.loaded_chunks.iter().copied().collect();
                    for (cx, cz) in old_chunks {
                        p.send(pkt_chunk_unload(cx, cz));
                    }
                }
                p.dimension = 0;
                p.portal_cooldown = 0;
                p.riding_entity_id = None;
                p.sleeping = false;
                p.sleep_timer = 0;
                p.sleep_bed_pos = None;
                p.is_dead = false;
                p.is_sprinting = false;
                p.is_sneaking = false;
                p.item_use_start_tick = None;
                // Vanilla `ServerConfigurationManager.recreatePlayerEntity` (`conqueredEnd == true`):
                // returning alive from End credits preserves health, food, saturation, and active potion effects!
                if !alive_end_exit {
                    p.health = 20.0;
                    p.food = 20;
                    p.saturation = 5.0;
                    p.food_exhaustion = 0.0;
                    p.food_tick_timer = 0;
                }
                p.fall_distance = 0.0;
                p.air_ticks = 300;
                p.fire_ticks = -20;
                p.hurt_resistant_ticks = 0;
                p.x = f64::from(spawn.x) + 0.5;
                // Exact vanilla `ServerConfigurationManager.recreatePlayerEntity` (`ServerConfigurationManager.java:384`):
                // bed respawn sets `y = bedSpawn.getY() + 0.1F`!
                p.y = f64::from(spawn.y) + if used_bed_spawn { 0.1 } else { 0.0 };
                p.z = f64::from(spawn.z) + 0.5;
                p.yaw = 0.0;
                p.pitch = 0.0;
                p.is_flying = p.gamemode == 3;
                p.loaded_chunks.clear();
                p.pending_chunks.clear();
                let dest_chunk = ChunkPos::new(spawn.x >> 4, spawn.z >> 4);
                p.last_chunk = dest_chunk;

                p.send(pkt_respawn(0, difficulty, p.gamemode, &level_type));
                p.send(pkt_spawn_position(world.spawn_pos));
                p.send(pkt_world_border_initialize_for_dim(&world.world_border, 0));
                p.send(pkt_player_abilities_full(
                    p.gamemode,
                    p.is_flying,
                    p.fly_speed,
                    p.walk_speed,
                ));

                // Stream fresh Overworld spawn chunks immediately so Nether/End or far-away deaths land on solid ground!
                let _ = p.enqueue_chunks_around(dest_chunk);
                send_pending_chunk_batch(p, world, 0, 9, false, true);

                // Re-sync ALL Overworld entities (players+S04+DW9/10, mobs, vehicles, items, XP orbs,
                // armor stands, crystals, leash knots, frames, paintings, framed maps) after S07 Respawn!
                sync_dimension_entities_to_player(p, 0, &overworld_others, world);

                p.send(pkt_player_pos_look(p.x, p.y, p.z, p.yaw, p.pitch, 0));
                p.send(pkt_time_update_with_cycle(
                    world.world_age,
                    world.time_of_day,
                    world.gamerules.do_daylight_cycle,
                ));
                if world.weather != WeatherKind::Clear {
                    send_weather_to_player(p, world.weather);
                }
                if missing_bed_notify {
                    p.send(pkt_change_game_state(0, 0.0));
                }
                if had_health_boost {
                    p.send(pkt_entity_max_health(entity_id, 20.0));
                } else {
                    let max_hp = player_max_health(p);
                    if max_hp > 20.0 {
                        p.send(pkt_entity_max_health(entity_id, f64::from(max_hp)));
                    }
                }
                p.send(pkt_player_movement_speed(p));
                p.send(pkt_update_health(p.health, p.food, p.saturation));
                p.send(pkt_set_experience(p.xp_bar, p.xp_level, p.xp_total));
                p.send(pkt_window_items(0, &p.inventory));
                // Exact vanilla `ServerConfigurationManager.syncPlayerInventory` (`ServerConfigurationManager.java:687`).
                p.send(pkt_held_item_change(p.held_slot as i8));
                if alive_end_exit {
                    // Re-send active potion effects after `S07 Respawn` wipes client effect list!
                    for (&eff_id, eff) in &p.effects {
                        p.send(pkt_entity_effect(
                            entity_id,
                            eff_id as i8,
                            eff.amplifier as i8,
                            eff.duration,
                            !eff.show_particles,
                        ));
                    }
                }
                p.send(pkt_entity_metadata_absorption(entity_id, 0.0));
                p.send(pkt_entity_metadata_flags(entity_id, 0));
                p.send(pkt_entity_metadata_air(entity_id, 300));
                p.send(pkt_entity_metadata_byte(entity_id, 9, 0));
                let extra = world.player_extra.entry(conn_id).or_default();
                extra.absorption_amount = 0.0;
                extra.last_damage = 0.0;
                extra.respawn_invuln_ticks = 60;
                extra.synced_flags = 0;
                extra.synced_air = 300;
                extra.in_portal_ticks = 0;
                extra.arrow_count = 0;
                extra.arrow_hit_timer = 0;
                extra.last_attacker_player = None;
                extra.vx = 0.0;
                extra.vy = 0.0;
                extra.vz = 0.0;
                extra.pending_attack_equipment = None;
                let held_id = p.held_item().map(|s| s.item_id).unwrap_or(0);
                let equip = current_player_equipment(p);
                let spkt = pkt_spawn_player(
                    entity_id,
                    &p.uuid_bytes,
                    p.x,
                    p.y,
                    p.z,
                    p.yaw,
                    p.pitch,
                    held_id,
                    p.health,
                );
                respawn_broadcast = Some((old_dim, entity_id, spkt, equip, p.skin_parts));
            }
            // Multiplayer respawn sync: despawn dead body (`S13`) in `old_dim` and spawn fresh player (`S0C` + `S04` + `DW 10`) in Overworld!
            if let Some((old_dim, entity_id, spkt, equip, skin_parts)) = respawn_broadcast {
                broadcast_dim_except(players, old_dim, conn_id, &pkt_destroy_entities(&[entity_id]));
                broadcast_dim_except(players, 0, conn_id, &spkt);
                for (slot_i, eq) in equip.iter().enumerate() {
                    if eq.is_some() {
                        broadcast_dim_except(
                            players,
                            0,
                            conn_id,
                            &pkt_entity_equipment(entity_id, slot_i as i16, eq.as_ref()),
                        );
                    }
                }
                broadcast_dim_except(players, 0, conn_id, &pkt_entity_metadata_byte(entity_id, 10, skin_parts));
            }
            sync_player_health_scoreboard(conn_id, world, players);
        }
        // 1 = REQUEST_STATS -> S37PacketStatistics (vanilla keys: stat.mineBlock.<id>, stat.useItem.<id>,
        //     stat.killEntity.<name>, stat.walkOneCm, stat.playOneMinute, achievement.*)
        1 => {
            if let Some(p) = players.get(&conn_id) {
                let owned = collect_player_stats(p);
                let refs: Vec<(&str, i32)> =
                    owned.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                p.send(pkt_statistics(&refs));
            }
        }
        // 2 = OPEN_INVENTORY_ACHIEVEMENT -> grant `achievement.openInventory` & send S37
        2 => {
            if let Some(p) = players.get_mut(&conn_id) {
                grant_achievement(p, "achievement.openInventory");
            }
        }
        _ => {}
    }
}
