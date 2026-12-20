use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_CREEPER, MOB_ID_ENDERMAN, MOB_ID_PIG, MOB_ID_SKELETON, MOB_ID_VILLAGER,
    MOB_ID_ZOMBIE,
};
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, DefenseContext, compute_damage_after_armor_and_enchants, signed_potion_level,
};
use valkyria_nbt::commands_and_loot::{JavaRandom, MobKind, MobLootContext, compute_mob_drops};
use valkyria_nbt::ItemStack;

use super::spawning::spawn_server_mob_in_dim_plain;
use super::specs::is_fire_immune_mob;
use crate::*;

/// Unified non-mob entity attack/destruction handler (`Entity.attackEntityFrom` for Ender Crystals `51`,
/// Vehicles `1`/`10`, and Armor Stands `78`), shared by melee `C02 UseEntity` and projectiles.
pub(crate) fn destroy_non_mob_entity_in_dim(
    target_id: i32,
    attacker_conn: Option<u64>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    damage_non_mob_entity_ex(
        target_id,
        attacker_conn,
        100.0,
        false,
        world,
        players,
        next_entity_id,
    )
}

/// Explosion destruction entry point for non-mob entities (`EntityMinecartTNT.java:72`,
/// `EntityMinecartFurnace.java:66`): drops base Minecart without TNT/Furnace block item,
/// and detonates `TntMinecart` (`explodeCart(speedSq)`).
#[cfg(test)]
pub(crate) fn destroy_non_mob_entity_by_explosion_in_dim(
    target_id: i32,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    damage_non_mob_entity_ex(
        target_id,
        None,
        100.0,
        true,
        world,
        players,
        next_entity_id,
    )
}

/// Damage or destroy non-mob entities (`ArmorStand 78`, `EnderCrystal 51`, `Boat 1`, `Minecart 10`, `LeashKnot 77`).
/// Vehicles accumulate `damage_taken += amount * 10.0` with hit wobble (`DW 17/18/19`) and break at `> 40.0` (or immediately in Creative).
pub(crate) fn damage_non_mob_entity_in_dim(
    target_id: i32,
    attacker_conn: Option<u64>,
    amount: f32,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    // Melee needs two survival punches at most five ticks apart.
    // Arrows and explosions use the destruction entry points directly.
    if attacker_conn.and_then(|id| players.get(&id)).is_some_and(|p| p.gamemode == 0)
        && let Some(stand) = world.armor_stands.iter_mut().find(|a| a.entity_id == target_id)
        && !stand.invisible
        && !stand.marker
        && world.world_age.saturating_sub(stand.last_punch_tick) > 5
    {
        stand.last_punch_tick = world.world_age;
        return false;
    }
    damage_non_mob_entity_ex(
        target_id,
        attacker_conn,
        amount,
        false,
        world,
        players,
        next_entity_id,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn damage_non_mob_entity_ex(
    target_id: i32,
    attacker_conn: Option<u64>,
    amount: f32,
    is_explosion: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let is_creative = attacker_conn
        .and_then(|cid| players.get(&cid))
        .is_some_and(|p| p.gamemode == 1);
    let do_entity_drops = gamerule_bool(world, "doEntityDrops", true);

    // 0a. Item Frame (`Object(71)`): occupied -> pop displayed item only (frame survives!);
    // empty -> break frame and drop `389` (`EntityItemFrame.java:41-54`).
    if let Some(fidx) = world
        .item_frames
        .iter()
        .position(|f| f.entity_id == target_id)
    {
        if world.item_frames[fidx].item.is_some() {
            let displayed = world.item_frames[fidx].item.take();
            let feid = world.item_frames[fidx].entity_id;
            let fdim = world.item_frames[fidx].dimension;
            let fpos = world.item_frames[fidx].hanging_pos;
            let frot = world.item_frames[fidx].rotation;
            let fcenter = world.item_frames[fidx].center_pos();
            let fdrop_chance = world.item_frames[fidx].item_drop_chance;
            world
                .dirty_chunks
                .insert((fdim as i8, fpos.x >> 4, fpos.z >> 4));
            remove_item_frame_from_map(feid, displayed.as_ref(), world);
            if !is_creative
                && do_entity_drops
                && let Some(st) = displayed
                && world.rng.next_float() < fdrop_chance
            {
                spawn_dropped_item_at_in_dim(
                    fdim,
                    fcenter[0],
                    fcenter[1],
                    fcenter[2],
                    st,
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
            broadcast_dim(
                players,
                fdim,
                &pkt_entity_metadata_item_frame(feid, None, frot),
            );
            update_comparators_around_in_dim(fdim, fpos, world, players);
            return true;
        }
        return break_item_frame_by_id(target_id, attacker_conn, world, players, next_entity_id);
    }

    // 0b. Painting (`S10`): remove painting and drop `321` (`EntityPainting.java:75-86`).
    if world.paintings.iter().any(|p| p.entity_id == target_id) {
        return break_painting_by_id(target_id, attacker_conn, world, players, next_entity_id);
    }

    // 1. Armor Stand (78) (`EntityArmorStand.java:361-432`):
    //    - Ignore attacks on Invisible or Marker stands, or by Adventure-mode players (`!allowEdit`).
    //    - Creative player destroys immediately with oak planks BLOCK_DUST particles and ZERO drops!
    //    - Survival/explosion drops equipped items + Armor Stand (`416`) when `doEntityDrops`.
    if let Some(aidx) = world.armor_stands.iter().position(|a| a.entity_id == target_id) {
        let is_adventure = attacker_conn
            .and_then(|cid| players.get(&cid))
            .is_some_and(|p| p.gamemode == 2);
        if world.armor_stands[aidx].invisible || world.armor_stands[aidx].marker || is_adventure {
            return false;
        }
        let stand = world.armor_stands.remove(aidx);
        world.mark_chunk_dirty_at(
            stand.dimension as i8,
            BlockPos::new(
                stand.x.floor() as i32,
                stand.y.floor() as i32,
                stand.z.floor() as i32,
            ),
        );
        let stand_extra = world.mob_extra.remove(&stand.entity_id);
        let height = if stand.small { 0.9875_f32 } else { 1.975_f32 };
        let width = if stand.small { 0.25_f32 } else { 0.5_f32 };
        broadcast_dim(
            players,
            stand.dimension,
            &pkt_particles(
                38, // BLOCK_DUST
                false,
                stand.x as f32,
                (stand.y + f64::from(height) / 1.5) as f32,
                stand.z as f32,
                width / 4.0,
                height / 4.0,
                width / 4.0,
                0.05,
                10,
                &[i32::from(block_states::OAK_PLANKS)],
            ),
        );
        broadcast_dim(players, stand.dimension, &pkt_destroy_entities(&[stand.entity_id]));
        if !is_creative {
            for item in stand.equipment.into_iter().flatten() {
                spawn_dropped_item_at_in_dim(
                    stand.dimension,
                    stand.x,
                    stand.y + 0.5,
                    stand.z,
                    item,
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
            if let Some(extra) = stand_extra {
                for item in extra.equipment.into_iter().flatten() {
                    spawn_dropped_item_at_in_dim(
                        stand.dimension,
                        stand.x,
                        stand.y + 0.5,
                        stand.z,
                        item,
                        10,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            }
            if do_entity_drops {
                spawn_dropped_item_at_in_dim(
                    stand.dimension,
                    stand.x,
                    stand.y + 0.5,
                    stand.z,
                    ItemStack::new(416, 1, 0),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
        return true;
    }

    // 2. Ender Crystal (51): explode (`power = 6.0F`) + deal `10.0` HP damage to linked/nearby Ender Dragon!
    if let Some(cidx) = world.ender_crystals.iter().position(|c| c.entity_id == target_id) {
        let crystal = world.ender_crystals.remove(cidx);
        broadcast_dim(players, crystal.dimension, &pkt_destroy_entities(&[crystal.entity_id]));
        trigger_explosion_in_dim(
            crystal.dimension,
            crystal.x,
            crystal.y,
            crystal.z,
            6.0,
            true,
            world,
            players,
            next_entity_id,
        );
        // Linked dragons detect the missing crystal on their next living update.
        return true;
    }

    // 3. Boat (1) / Minecart (10): vanilla damage accumulator (`damage += amount * 10.0`, break when `> 40.0` or Creative)
    // + hit wobble (`DW 17/18/19`), detach player/mob rider, destroy & drop vehicle items + stored inventory!
    if let Some(vidx) = world.vehicles.iter().position(|v| v.entity_id == target_id) {
        let vdim = world.vehicles[vidx].dimension;
        let (sh_pow, sh_dir, dmg_taken) = {
            let vehicle_extra = world.vehicle_extra.entry(target_id).or_default();
            vehicle_extra.shaking_dir = if vehicle_extra.shaking_dir == 0 { -1 } else { -vehicle_extra.shaking_dir };
            vehicle_extra.shaking_power = 10;
            vehicle_extra.damage_taken += amount * 10.0;
            (vehicle_extra.shaking_power, vehicle_extra.shaking_dir, vehicle_extra.damage_taken)
        };
        broadcast_dim(
            players,
            vdim,
            &pkt_entity_metadata_vehicle_wobble(target_id, sh_pow, sh_dir, dmg_taken),
        );
        if !is_creative && dmg_taken <= 40.0 {
            return true;
        }
        let v = world.vehicles.remove(vidx);
        world.mark_chunk_dirty_at(
            v.dimension as i8,
            BlockPos::new(
                v.x.floor() as i32,
                v.y.floor() as i32,
                v.z.floor() as i32,
            ),
        );
        world.vehicle_extra.remove(&v.entity_id);
        if let Some(rcid) = v.rider_conn_id {
            let rp_entity_id = players.get_mut(&rcid).map(|rp| {
                rp.riding_entity_id = None;
                rp.entity_id
            });
            if let Some(eid) = rp_entity_id {
                broadcast_dim(players, v.dimension, &pkt_entity_attach(eid, -1, false));
            }
        }
        if let Some(meid) = v.rider_mob_id {
            broadcast_dim(players, v.dimension, &pkt_entity_attach(meid, -1, false));
        }
        broadcast_dim(players, v.dimension, &pkt_destroy_entities(&[v.entity_id]));
        if !is_creative && do_entity_drops {
            // Exact vanilla `EntityMinecartFurnace.killMinecart` (`EntityMinecartFurnace.java:66`) &
            // `EntityMinecartTNT.killMinecart` (`EntityMinecartTNT.java:72`): explosion kills omit
            // the Furnace (`61`) / TNT (`46`) block item while still dropping the base Minecart (`328`).
            let (base_drop, extra_block_drop): (i16, Option<i16>) = match v.kind {
                VehicleKind::Boat => (333, None),
                VehicleKind::Minecart => (328, None),
                VehicleKind::ChestMinecart => (328, Some(54)),
                VehicleKind::FurnaceMinecart => (328, (!is_explosion).then_some(61)),
                VehicleKind::TntMinecart => (328, (!is_explosion).then_some(46)),
                VehicleKind::HopperMinecart => (328, Some(154)),
                VehicleKind::CommandBlockMinecart => (328, None),
            };
            spawn_dropped_item_at_in_dim(
                v.dimension,
                v.x,
                v.y + 0.3,
                v.z,
                ItemStack::new(base_drop, 1, 0),
                10,
                world,
                players,
                next_entity_id,
            );
            if let Some(block_item_id) = extra_block_drop {
                spawn_dropped_item_at_in_dim(
                    v.dimension,
                    v.x,
                    v.y + 0.3,
                    v.z,
                    ItemStack::new(block_item_id, 1, 0),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
        // Exact vanilla `EntityMinecartTNT.killMinecart` (`EntityMinecartTNT.java:74-77`):
        // breaking a TNT minecart by explosion or while moving fast (`vx^2 + vz^2 >= 0.01`) detonates it!
        if !is_creative && v.kind == VehicleKind::TntMinecart {
            let speed_sq = v.vx * v.vx + v.vz * v.vz;
            if is_explosion || speed_sq >= 0.01 {
                let speed = speed_sq.sqrt().min(5.0);
                let radius = (4.0 + world.rng.next_double() * 1.5 * speed) as f32;
                trigger_explosion_in_dim(
                    v.dimension,
                    v.x,
                    v.y,
                    v.z,
                    radius,
                    true,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
        if do_entity_drops {
            for slot in v.inventory.into_iter().flatten() {
                spawn_dropped_item_at_in_dim(
                    v.dimension,
                    v.x,
                    v.y + 0.3,
                    v.z,
                    slot,
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
        return true;
    }

    // 4. EntityLeashKnot (Object 77): untie all attached mobs, remove knot, broadcast S13, drop Leads only if `!is_creative`.
    if let Some((kdim, kpos, keid)) = world
        .leash_knots
        .iter()
        .find_map(|(&(kdim, kpos), &keid)| (keid == target_id).then_some((kdim, kpos, keid)))
    {
        let dim = i32::from(kdim);
        world.leash_knots.remove(&(kdim, kpos));
        let mut untied = 0usize;
        for m in &mut world.mobs {
            if m.dimension == dim && m.leashed_to_fence == Some((kpos, keid)) {
                m.leashed_to_fence = None;
                broadcast_dim(players, dim, &pkt_entity_attach(m.entity_id, -1, true));
                untied += 1;
            }
        }
        broadcast_dim(players, dim, &pkt_destroy_entities(&[keid]));
        if !is_creative {
            for _ in 0..untied {
                spawn_dropped_item_at_in_dim(
                    dim,
                    f64::from(kpos.x) + 0.5,
                    f64::from(kpos.y) + 0.5,
                    f64::from(kpos.z) + 0.5,
                    ItemStack::new(420, 1, 0),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
        return true;
    }

    false
}


/// Begin vanilla death animation (`death_ticks = 1` for normal mobs, `dragon_death_ticks = 1` for Ender Dragon),
/// broadcasting `S19 status=3` and the mob's death sound immediately.
pub(super) fn start_mob_death(
    mob: &mut ServerMob,
    looting: u8,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let dimension = mob.dimension;
    mob.hp = 0.0;
    if mob.mob_type == 63 {
        if mob.dragon_death_ticks == 0 {
            mob.dragon_death_ticks = 1;
            broadcast_dim(players, dimension, &pkt_entity_status(mob.entity_id, 3));
        }
        return;
    }
    let mob_in_water = matches!(
        world.get_block_in_dim(
            dimension,
            BlockPos::new(mob.x.floor() as i32, mob.y.floor() as i32, mob.z.floor() as i32),
        ) >> 4,
        8 | 9
    );
    let already_started = {
        let extra = world.mob_extra.entry(mob.entity_id).or_default();
        if extra.death_ticks == 0 {
            extra.death_ticks = 1;
            false
        } else {
            true
        }
    };
    if !already_started {
        mob.attack_cooldown = looting; // stash looting level until tick 20
        broadcast_dim(players, dimension, &pkt_entity_status(mob.entity_id, 3));
        let extra_ref = world.mob_extra.get(&mob.entity_id);
        let slime_sz = extra_ref.map(|e| e.slime_size.max(1)).unwrap_or(1);
        if let Some(sound) = mob_death_sound_for(mob, mob_in_water, extra_ref) {
            let vol = mob_sound_volume(mob.mob_type, slime_sz);
            let pitch = mob_sound_pitch(mob.mob_type, mob.is_baby, &mut world.rng);
            broadcast_sound_near(players, dimension, sound, mob.x, mob.y, mob.z, vol, pitch);
        }
    }
}

/// Finalize mob removal, loot drops (`doMobLoot`, baby zero-drops, Pig saddle, Slime/MagmaCube split),
/// XP orbs, boss death phases, and `S1D DestroyEntities`.
pub(super) fn finalize_mob_death(
    dead: &ServerMob,
    looting: u8,
    already_signaled: bool,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let dimension = dead.dimension;
    let extra = world.mob_extra.remove(&dead.entity_id).unwrap_or_default();
    world.mob_ai.remove(&dead.entity_id);
    let slime_size = if matches!(dead.mob_type, 55 | 62) {
        extra.slime_size.max(1)
    } else {
        1
    };
    let do_mob_loot = gamerule_bool(world, "doMobLoot", true);

    if !already_signaled {
        broadcast_dim(players, dimension, &pkt_entity_status(dead.entity_id, 3));
        let in_water = matches!(
            world.get_block_in_dim(
                dimension,
                BlockPos::new(dead.x.floor() as i32, dead.y.floor() as i32, dead.z.floor() as i32),
            ) >> 4,
            8 | 9
        );
        if let Some(sound) = mob_death_sound_for(dead, in_water, Some(&extra)) {
            let vol = mob_sound_volume(dead.mob_type, slime_size);
            let pitch = mob_sound_pitch(dead.mob_type, dead.is_baby, &mut world.rng);
            broadcast_sound_near(players, dimension, sound, dead.x, dead.y, dead.z, vol, pitch);
        }
    }
    // Untie & drop Lead (`420`) if dying mob was leashed (`EntityLiving.updateLeashedState`),
    // and clean up empty fence LeashKnot if no other mobs remain attached to it.
    if dead.leashed_to_player.is_some() || dead.leashed_to_fence.is_some() {
        broadcast_dim(players, dimension, &pkt_entity_attach(dead.entity_id, -1, true));
        spawn_dropped_item_at_in_dim(
            dimension,
            dead.x,
            dead.y + 0.5,
            dead.z,
            ItemStack::new(420, 1, 0),
            10,
            world,
            players,
            next_entity_id,
        );
        if let Some((fpos, knot_eid)) = dead.leashed_to_fence {
            let still_has_attached = world.mobs.iter().any(|m| {
                m.dimension == dimension
                    && m.entity_id != dead.entity_id
                    && m.hp > 0.0
                    && m.leashed_to_fence == Some((fpos, knot_eid))
            });
            if !still_has_attached && world.leash_knots.remove(&(dimension as i8, fpos)).is_some() {
                broadcast_dim(players, dimension, &pkt_destroy_entities(&[knot_eid]));
            }
        }
    }

    // Vanilla `EntityTameable.onDeath` (`EntityTameable.java:186-195`):
    // named tamed pets (Wolf / Ocelot) send a private death message to their online owner!
    if matches!(dead.mob_type, 95 | 98)
        && dead.tamed
        && world.gamerules.show_death_messages
        && let Some(ref pet_name) = dead.custom_name
    {
        let owner_player = dead
            .owner_conn_id
            .and_then(|cid| players.get(&cid))
            .or_else(|| {
                dead.owner_uuid
                    .as_deref()
                    .and_then(|u| players.values().find(|p| p.uuid_str == u))
            });
        if let Some(op) = owner_player {
            op.send(pkt_chat_text(&format!("{pet_name} died"), None, 0));
        }
    }

    broadcast_dim(players, dimension, &pkt_destroy_entities(&[dead.entity_id]));

    // Boss special death handling!
    if dead.mob_type == 63 {
        // Ender Dragon: 12,000 XP split via vanilla `EntityXPOrb.getXPSplit` (`EntityDragon.java:497-522`), End Exit Portal, and S28(1018)!
        let mut rem_xp = 12_000i32;
        while rem_xp > 0 {
            let split = vanilla_xp_split(rem_xp);
            rem_xp -= split;
            spawn_xp_orb_in_dim(
                dimension,
                dead.x,
                dead.y + 0.5,
                dead.z,
                split as i16,
                world,
                players,
                next_entity_id,
            );
        }
        construct_end_exit_portal_at(
            dimension,
            dead.x.floor() as i32,
            dead.z.floor() as i32,
            world,
            players,
        );
        broadcast_all(
            players,
            &pkt_effect(
                1018,
                BlockPos::new(
                    dead.x.floor() as i32,
                    dead.y.floor() as i32,
                    dead.z.floor() as i32,
                ),
                0,
                true,
            ),
        );
        return;
    }

    if dead.mob_type == 64 {
        // Wither Boss: guaranteed Nether Star (399) with `setNoDespawn()` (respects doMobLoot) + 50 XP orb!
        if do_mob_loot {
            spawn_dropped_item_at_in_dim(
                dimension,
                dead.x,
                dead.y + 0.5,
                dead.z,
                ItemStack::new(399, 1, 0),
                10,
                world,
                players,
                next_entity_id,
            );
            if let Some(last_drop) = world.dropped_items.last() {
                world.no_despawn_items.insert(last_drop.entity_id);
            }
            if dead.recently_hit_ticks > 0 {
                spawn_xp_orb_in_dim(
                    dimension,
                    dead.x,
                    dead.y + 0.5,
                    dead.z,
                    50,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
        return;
    }

    // Vanilla `EntitySlime.setDead()` (`EntitySlime.java:157-179`): split into 2..=4 smaller slimes (`size / 2`)!
    if matches!(dead.mob_type, 55 | 62) && slime_size > 1 {
        let split_count = 2 + world.rng.next_int(3);
        let new_size = (slime_size / 2).max(1);
        let new_hp = f32::from(new_size) * f32::from(new_size);
        for i in 0..split_count {
            let ox = (f64::from((i % 2) as i32) - 0.5) * f64::from(slime_size) / 4.0;
            let oz = (f64::from((i / 2) as i32) - 0.5) * f64::from(slime_size) / 4.0;
            if let Some(child_eid) = spawn_server_mob_in_dim(
                dead.mob_type,
                dimension,
                dead.x + ox,
                dead.y + 0.5,
                dead.z + oz,
                world,
                players,
                next_entity_id,
            ) {
                if let Some(child) = world.mobs.iter_mut().find(|m| m.entity_id == child_eid) {
                    child.hp = new_hp;
                    child.persistent = dead.persistent;
                    child.custom_name = dead.custom_name.clone();
                }
                world.mob_extra.entry(child_eid).or_default().slime_size = new_size;
                broadcast_dim(
                    players,
                    dimension,
                    &pkt_entity_metadata_byte(child_eid, 16, new_size),
                );
                broadcast_dim(players, dimension, &pkt_entity_metadata_health(child_eid, new_hp));
                if let Some(ref cname) = dead.custom_name {
                    broadcast_dim(
                        players,
                        dimension,
                        &pkt_entity_metadata_custom_name(child_eid, cname),
                    );
                }
            }
        }
    }

    // Vanilla `EntityCreeper.java:178-181`, `EntityZombie.java:569`, `EntitySkeleton.java:165`:
    // Charged Creeper kill drops the victim's mob head (`397:0/1/2/4`, at most 1 per explosion)!
    if extra.killed_by_charged_creeper && do_mob_loot {
        let skull_meta = match dead.mob_type {
            MOB_ID_SKELETON if extra.is_wither_skeleton => Some(1i16),
            MOB_ID_SKELETON => Some(0i16),
            MOB_ID_ZOMBIE => Some(2i16),
            MOB_ID_CREEPER => Some(4i16),
            _ => None,
        };
        if let Some(sm) = skull_meta {
            spawn_dropped_item_at_in_dim(
                dimension,
                dead.x,
                dead.y + 0.5,
                dead.z,
                ItemStack::new(397, 1, sm),
                10,
                world,
                players,
                next_entity_id,
            );
        }
    }

    // Exact vanilla `EntityCreeper.onDeath`: Creeper killed by a Skeleton drops a random Music Disc (`2256..=2267`)!
    if dead.mob_type == MOB_ID_CREEPER
        && extra.last_attacker_mob_type == Some(MOB_ID_SKELETON)
        && do_mob_loot
    {
        let disc_id = 2256 + (world.rng.next_int(12) as i16);
        spawn_dropped_item_at_in_dim(
            dimension,
            dead.x,
            dead.y + 0.5,
            dead.z,
            ItemStack::new(disc_id, 1, 0),
            10,
            world,
            players,
            next_entity_id,
        );
    }

    // Baby passive animals drop NOTHING and 0 XP!
    if dead.is_baby
        && matches!(
            dead.mob_type,
            90 | 91 | 92 | 93 | 95 | 96 | 98 | 100 | 101 | 120
        )
    {
        return;
    }

    // Saddled Pig (90) drops its Saddle (329) on death!
    if dead.mob_type == MOB_ID_PIG && dead.saddled && !dead.is_baby && do_mob_loot {
        spawn_dropped_item_at_in_dim(
            dimension,
            dead.x,
            dead.y + 0.5,
            dead.z,
            ItemStack::new(329, 1, 0),
            10,
            world,
            players,
            next_entity_id,
        );
    }

    // Horse / Donkey / Mule (100) drops saddle, horse armor, chest, and chest inventory on death (`EntityHorse.onDeath`)!
    if dead.mob_type == 100
        && let Some(hinv) = world.horse_inventories.remove(&dead.entity_id)
    {
        if do_mob_loot {
            if hinv.len() > 2 {
                spawn_dropped_item_at_in_dim(
                    dimension,
                    dead.x,
                    dead.y + 0.5,
                    dead.z,
                    ItemStack::new(54, 1, 0),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
            for stack in hinv.into_iter().flatten() {
                spawn_dropped_item_at_in_dim(
                    dimension,
                    dead.x,
                    dead.y + 0.5,
                    dead.z,
                    stack,
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
    }

    let loot_kind = if dead.mob_type == MOB_ID_SKELETON && extra.is_wither_skeleton {
        MobKind::WitherSkeleton
    } else if dead.mob_type == 68 && extra.is_elder {
        MobKind::ElderGuardian
    } else {
        dead.kind
    };
    let loot_ctx = MobLootContext::new(loot_kind)
        .with_looting(looting)
        .with_fire(dead.fire_ticks > 0)
        .with_killed_by_player(dead.recently_hit_ticks > 0)
        .with_sheep_color(dead.sheep_color, dead.sheared)
        .with_slime_size(slime_size)
        .with_baby(dead.is_baby);
    let drops = compute_mob_drops(&loot_ctx, &mut world.rng);
    if do_mob_loot {
        for d in drops.items {
            // Exact vanilla `EntityHorse.getDropItem()` (`EntityHorse.java:460-470`):
            // Skeleton Horse (`cat_type == 4`) drops Bone (`352`), Zombie Horse (`cat_type == 3`) drops Rotten Flesh (`367`)!
            let item_id = if dead.mob_type == 100 && d.item_id == 334 {
                match dead.cat_type {
                    4 => 352,
                    3 => 367,
                    _ => 334,
                }
            } else {
                d.item_id
            };
            spawn_dropped_item_at_in_dim(
                dimension,
                dead.x,
                dead.y + 0.5,
                dead.z,
                ItemStack::new(item_id, d.count, d.metadata),
                10,
                world,
                players,
                next_entity_id,
            );
        }
        // Vanilla `EntityLiving.dropEquipment` (`EntityLiving.java:543-565`):
        // drop equipped armor & weapons `equipment[0..=4]` honoring persisted `DropChances[slot]`
        // (default `8.5%`) + `1% * looting` (or guaranteed `> 1.0` for picked-up/dispenser gear;
        // naming a mob with `persistent = true` does NOT force 100% gear drops!).
        let killed_by_player = dead.recently_hit_ticks > 0;
        for (slot_idx, eq_opt) in extra.equipment.iter().enumerate() {
            let Some(eq_stack) = eq_opt else {
                continue;
            };
            let base_chance = extra.drop_chances.map(|dc| dc[slot_idx]).unwrap_or(0.085);
            let guaranteed = base_chance > 1.0;
            let drop_chance = base_chance + 0.01 * f32::from(looting);
            if (killed_by_player || guaranteed)
                && (guaranteed || world.rng.next_float() < drop_chance)
            {
                let mut drop_item = eq_stack.clone();
                if !guaranteed {
                    let max_d = max_tool_durability(drop_item.item_id);
                    if max_d > 0 {
                        let bound = (max_d - 25).max(1) as u32;
                        let inner = world.rng.next_int(bound) + 1;
                        let damage = (i32::from(max_d) - world.rng.next_int(inner) as i32)
                            .clamp(1, bound as i32) as i16;
                        drop_item.damage = damage;
                    }
                }
                spawn_dropped_item_at_in_dim(
                    dimension,
                    dead.x,
                    dead.y + 0.5,
                    dead.z,
                    drop_item,
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
    }
    // Exact vanilla `EntityChicken.getExperiencePoints` (`EntityChicken.java:159`): Chicken Jockey yields 10 XP!
    // Plus exact vanilla `EntityLiving.getExperiencePoints` (`EntityLiving.java:150-165`):
    // when base `experienceValue > 0`, add `1 + rand.nextInt(3)` XP for each occupied equipment slot
    // with `drop_chance <= 1.0` (naturally spawned gear, excluding player-dropped picked-up gear `2.0`).
    let mut final_xp = if dead.mob_type == MOB_ID_CHICKEN && extra.is_chicken_jockey && dead.recently_hit_ticks > 0 {
        10u32
    } else {
        drops.xp
    };
    if final_xp > 0 {
        for (slot_idx, slot_item) in extra.equipment.iter().enumerate() {
            if slot_item.is_some() {
                let dc = extra.drop_chances.map(|c| c[slot_idx]).unwrap_or(0.085);
                if dc <= 1.0 {
                    final_xp = final_xp.saturating_add(1 + world.rng.next_int(3));
                }
            }
        }
    }
    if final_xp > 0 && do_mob_loot {
        spawn_xp_orb_in_dim(
            dimension,
            dead.x,
            dead.y + 0.5,
            dead.z,
            final_xp.min(i16::MAX as u32) as i16,
            world,
            players,
            next_entity_id,
        );
    }
}

/// Handle mob death drops, XP orbs, boss death phases (Ender Dragon exit portal + 12,000 XP + S28(1018),
/// Wither Nether Star + 50 XP), and entity destruction packets.
pub(crate) fn handle_mob_death(
    dead: &ServerMob,
    looting: u8,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    finalize_mob_death(dead, looting, false, world, players, next_entity_id);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn damage_mob_by_id(
    target_eid: i32,
    amount: f32,
    knockback: [f64; 3],
    fire_ticks: i16,
    attacker_conn: Option<u64>,
    looting: u8,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    damage_mob_by_id_ex(
        target_eid,
        amount,
        knockback,
        0.0,
        false,
        fire_ticks,
        attacker_conn,
        looting,
        world,
        players,
        next_entity_id,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn damage_mob_by_id_ex(
    target_eid: i32,
    amount: f32,
    knockback: [f64; 3],
    post_clamp_kb_y: f64,
    bypasses_armor: bool,
    fire_ticks: i16,
    attacker_conn: Option<u64>,
    looting: u8,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let source = if bypasses_armor {
        DamageSourceKind::Magic
    } else {
        DamageSourceKind::Melee
    };
    damage_mob_by_id_with_source(
        target_eid,
        amount,
        knockback,
        post_clamp_kb_y,
        source,
        fire_ticks,
        attacker_conn,
        None,
        looting,
        world,
        players,
        next_entity_id,
    )
}

/// Vanilla 1.8.9 `EntityLivingBase.attackEntityFrom` (`EntityLivingBase.java:631-644, 833-888`):
/// 1. Raw `last_damage` check BEFORE armor/potions;
/// 2. Natural armor (`Zombie/PigZombie 2`, `Wither 4`, `MagmaCube 3*sz`, `Horse 5/7/11`) + worn `equipment[1..=4]` armor/EPF;
/// 3. Resistance potion (`-20%*(amp+1)`) & Witch `0.0x` self / `0.15x` magic reduction!
#[allow(clippy::too_many_arguments)]
pub(crate) fn damage_mob_by_id_with_source(
    target_eid: i32,
    amount: f32,
    knockback: [f64; 3],
    post_clamp_kb_y: f64,
    source: DamageSourceKind,
    fire_ticks: i16,
    attacker_conn: Option<u64>,
    attacker_mob_eid: Option<i32>,
    looting: u8,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    damage_mob_by_id_with_extra_kb(
        target_eid,
        amount,
        knockback,
        [0.0, post_clamp_kb_y, 0.0],
        source,
        fire_ticks,
        attacker_conn,
        attacker_mob_eid,
        looting,
        world,
        players,
        next_entity_id,
    )
}

/// Same as [`damage_mob_by_id_with_source`], with full 3D `extra_kb` (`addVelocity` from sprint /
/// Knockback enchant / Bow Punch) applied OUTSIDE `knockBack()` resistance (`EntityPlayer.java:947-952`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn damage_mob_by_id_with_extra_kb(
    target_eid: i32,
    amount: f32,
    knockback: [f64; 3],
    extra_kb: [f64; 3],
    source: DamageSourceKind,
    fire_ticks: i16,
    attacker_conn: Option<u64>,
    attacker_mob_eid: Option<i32>,
    looting: u8,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let Some(idx) = world.mobs.iter().position(|m| m.entity_id == target_eid) else {
        return false;
    };
    let already_dying = world.mobs[idx].dragon_death_ticks > 0
        || world.mobs[idx].hp <= 0.0
        || world
            .mob_extra
            .get(&target_eid)
            .is_some_and(|e| e.death_ticks > 0);
    if already_dying {
        return false;
    }

    let mob_type_pre = world.mobs[idx].mob_type;
    // Vanilla `EntityDragon.attackEntityFrom` / `attackEntityFromPart` (`EntityDragon.java:460-474`):
    // Ender Dragon (`63`) is immune to all non-player, non-explosion, non-thorns, non-void damage
    // (including splash potions/magic, fire/lava, drowning, suffocation, and non-player projectiles)!
    if mob_type_pre == 63 {
        let allowed = (attacker_conn.is_some()
            && !matches!(source, DamageSourceKind::Magic))
            || matches!(
                source,
                DamageSourceKind::Explosion | DamageSourceKind::Thorns | DamageSourceKind::Void
            );
        if !allowed {
            return false;
        }
    }
    // Vanilla `EntityHorse.attackEntityFrom` (`EntityHorse.java:312-315`):
    // a Horse's current rider cannot damage their own mount!
    if mob_type_pre == 100
        && attacker_conn.is_some()
        && world.mobs[idx].rider_conn_id == attacker_conn
    {
        return false;
    }
    // Wither invulnerability phase (`wither_invuln > 0`) & friendly-Wither / non-player Undead immunity (`EntityWither.java:410-427`)!
    if mob_type_pre == 64 && !matches!(source, DamageSourceKind::Void) {
        if world
            .mob_extra
            .get(&target_eid)
            .is_some_and(|e| e.wither_invuln > 0)
        {
            return false;
        }
        if attacker_conn.is_none()
            && let Some(aeid) = attacker_mob_eid
            && world
                .mobs
                .iter()
                .find(|m| m.entity_id == aeid)
                .is_some_and(|m| matches!(m.mob_type, 51 | 54 | 57 | 64))
        {
            return false;
        }
    }

    let (is_wither_skel, has_fire_res) = world
        .mob_extra
        .get(&target_eid)
        .map(|e| (e.is_wither_skeleton, e.effects.contains_key(&12)))
        .unwrap_or((false, false));
    let fire_immune = is_fire_immune_mob(mob_type_pre, is_wither_skel, has_fire_res);
    // Exact vanilla `EntityLivingBase.java:621` & `EntityGhast.java:56-66`:
    // Fire Resistance potion (12) blocks ALL fire damage including `FireProjectile`, while innate
    // `isImmuneToFire` blocks `FireOrLava | OnFire` ONLY (so fireballs still damage Ghasts/Blazes/Pigmen/etc.)!
    let fire_blocked = match source {
        DamageSourceKind::FireProjectile => has_fire_res,
        DamageSourceKind::FireOrLava | DamageSourceKind::OnFire => fire_immune,
        _ => false,
    };
    if fire_blocked {
        return false;
    }

    // Exact vanilla `EntityWolf.attackEntityFrom` (`EntityWolf.java:239-241`):
    // non-player, non-arrow entity attacks deal `(amount + 1.0) / 2.0` to Wolves!
    let amount = if mob_type_pre == 95
        && attacker_mob_eid.is_some()
        && !matches!(source, DamageSourceKind::Projectile)
    {
        (amount + 1.0) * 0.5
    } else {
        amount
    };

    // 1. Exact vanilla `EntityLivingBase.attackEntityFrom` hurt-resistance + RAW `last_damage` check BEFORE armor/potions!
    let prev_hurt_ticks = world.mobs[idx].hurt_ticks;
    let raw_delta = {
        let extra = world.mob_extra.entry(target_eid).or_default();
        if prev_hurt_ticks > 0 {
            if amount <= extra.last_damage {
                return false;
            }
            let diff = amount - extra.last_damage;
            extra.last_damage = amount;
            diff
        } else {
            extra.last_damage = amount;
            amount
        }
    };

    // P1-10: Clear stale `last_attacker_mob_type` on non-mob damage so a later player/environmental kill
    // never falsely triggers Skeleton->Creeper Music Disc drops or Zombie->Villager infections!
    if attacker_mob_eid.is_none()
        && let Some(ex) = world.mob_extra.get_mut(&target_eid)
    {
        ex.last_attacker_mob_type = None;
        ex.last_attacker_mob_eid = None;
    }

    // P0-2: Vanilla `EntitySilverfish.attackEntityFrom` (`EntitySilverfish.java:77-87`):
    // entity or magic damage wakes `AISummonSilverfish` (20-tick delay to crack nearby Monster Eggs)!
    if mob_type_pre == 60
        && (attacker_conn.is_some()
            || attacker_mob_eid.is_some()
            || matches!(source, DamageSourceKind::Magic))
    {
        let ex = world.mob_extra.entry(target_eid).or_default();
        if ex.silverfish_summon_ticks == 0 {
            ex.silverfish_summon_ticks = 20;
        }
    }

    // 2. Apply vanilla armor (natural + worn `equipment[1..=4]`), Resistance (`effects[11]`), EPF, and Witch magic reduction!
    let epf_roll = world.rng.next_float();
    let mob_rabbit_type = world.mobs[idx].rabbit_type;
    let applied_damage = {
        let extra_ref = world.mob_extra.get(&target_eid);
        let natural_armor = match mob_type_pre {
            54 | 57 => 2.0, // EntityZombie & EntityPigZombie (`EntityPigZombie.java:22`)
            64 => 4.0,
            62 => {
                let sz = extra_ref.map(|e| e.slime_size.max(1)).unwrap_or(1);
                3.0 * f32::from(sz)
            }
            100 => match extra_ref.map(|e| e.horse_armor).unwrap_or(0) {
                1 => 5.0,
                2 => 7.0,
                3 => 11.0,
                _ => 0.0,
            },
            // Exact vanilla `EntityRabbit.getTotalArmorValue` (`EntityRabbit.java:263-265`): Killer Bunny has 8 armor!
            101 if mob_rabbit_type == 99 => 8.0,
            _ => 0.0,
        };
        let worn_armor: [Option<&ItemStack>; 4] = [
            extra_ref.and_then(|e| e.equipment[4].as_ref()),
            extra_ref.and_then(|e| e.equipment[3].as_ref()),
            extra_ref.and_then(|e| e.equipment[2].as_ref()),
            extra_ref.and_then(|e| e.equipment[1].as_ref()),
        ];
        let resistance_level = extra_ref
            .and_then(|e| e.effects.get(&11))
            .map(|ef| signed_potion_level(ef.amplifier))
            .unwrap_or(0);
        let ctx = DefenseContext {
            armor: &worn_armor,
            source,
            resistance_level,
            is_sword_blocking: false,
            epf_roll: Some(epf_roll),
        };
        let mut damage = compute_damage_after_armor_and_enchants(raw_delta, &ctx).rolled_damage;
        if !source.bypasses_armor() && natural_armor > 0.0 {
            let worn_pts =
                (valkyria_nbt::combat_and_enchants::total_armor_points(&worn_armor) as f32).min(20.0);
            // EntityMagmaCube overrides getTotalArmorValue with 3 * size.
            // A size-eight cube therefore uses 24 points, not the equipment cap.
            let combined_pts = if mob_type_pre == 62 {
                natural_armor.min(25.0)
            } else {
                (natural_armor + worn_pts).min(20.0)
            };
            if combined_pts > worn_pts {
                damage *= (25.0 - combined_pts) / (25.0 - worn_pts);
            }
        }
        // Vanilla `EntityWitch.applyPotionDamageCalculations` (`EntityWitch.java:143-154`):
        // 0.0 from own potions, 0.15x from all magic damage!
        if mob_type_pre == 66 && matches!(source, DamageSourceKind::Magic | DamageSourceKind::Thorns) {
            if attacker_mob_eid == Some(target_eid) {
                damage = 0.0;
            } else {
                damage *= 0.15;
            }
        }
        damage.max(0.0)
    };

    // Vanilla `EntityLivingBase.knockBack` (`EntityLivingBase.java:765-780`) knockback resistance:
    // Iron Golem (99) = 1.0 (immune), Zombie (54) / PigZombie (57) = random spawn bonus 0.0..=0.05 (`EntityZombie.java:443-444`).
    let kb_roll = if prev_hurt_ticks == 0 && mob_type_pre != 63 {
        world.rng.next_double()
    } else {
        1.0
    };
    let kb_resistance: f64 = match mob_type_pre {
        99 => 1.0,
        MOB_ID_ZOMBIE | 57 => {
            let mut kbr_rng =
                JavaRandom::new((target_eid as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            kbr_rng.next_double() * 0.05000000074505806
        }
        _ => 0.0,
    };

    // Vanilla `EntityLivingBase.damageEntity` (`EntityLivingBase.java:894-901`):
    // deduct Mob Absorption (22) pool before subtracting from `mob.hp`!
    let hp_damage = {
        let absorbed = if let Some(ex) = world.mob_extra.get_mut(&target_eid)
            && ex.absorption_amount > 0.0
        {
            let used = applied_damage.min(ex.absorption_amount);
            ex.absorption_amount = (ex.absorption_amount - used).max(0.0);
            used
        } else {
            0.0
        };
        (applied_damage - absorbed).max(0.0)
    };

    let attacker_is_creative = attacker_conn
        .and_then(|cid| players.get(&cid))
        .is_some_and(|p| p.gamemode == 1);
    let dragon_attacker = if mob_type_pre == 63 && prev_hurt_ticks == 0 {
        attacker_conn
            .and_then(|id| players.get(&id).map(|p| (p.x, p.z)))
            .or_else(|| {
                let id = attacker_mob_eid?;
                world.mobs.iter().find(|m| m.entity_id == id).map(|m| (m.x, m.z))
            })
    } else {
        None
    };
    let (mob_type, mdim, mx, my, mz, died, stood_up_pet, owner_uuid_clone, was_untamed_wolf, enderman_stopped_screaming) = {
        let mob = &mut world.mobs[idx];
        mob.hp = (mob.hp - hp_damage).max(0.0);
        // Vanilla `EntityAnimal.attackEntityFrom` (`EntityAnimal.java:66`): taking damage clears `in_love_ticks`!
        if mob.in_love_ticks > 0 {
            mob.in_love_ticks = 0;
        }
        if prev_hurt_ticks == 0 {
            mob.hurt_ticks = 10;
        }
        if fire_ticks > 0 && !fire_immune {
            mob.fire_ticks = mob.fire_ticks.max(fire_ticks);
        }
        let mut stood_up = false;
        if mob.tamed && mob.sitting && matches!(mob.mob_type, 95 | 98) {
            // Vanilla `EntityWolf.attackEntityFrom`: tamed pet stands up when hurt!
            mob.sitting = false;
            stood_up = true;
        }
        let mut stopped_scream = false;
        if let Some(conn) = attacker_conn {
            mob.last_attacker = Some(conn);
            mob.recently_hit_ticks = 100;
            mob.panic_ticks = 80;
            if mob.mob_type == MOB_ID_ENDERMAN {
                // Exact vanilla `EntityEnderman.attackEntityFrom` (`EntityEnderman.java:298-304`):
                // Creative player clears screaming and does NOT aggro the Enderman!
                if attacker_is_creative {
                    mob.enderman_target = None;
                    if mob.enderman_screaming {
                        mob.enderman_screaming = false;
                        stopped_scream = true;
                    }
                } else {
                    mob.enderman_target = Some(conn);
                    mob.enderman_screaming = true;
                }
            }
        }
        if prev_hurt_ticks == 0 {
            if mob.mob_type == 64 {
                // Wither is a floating boss: resist knockback so it doesn't launch upward out of its 3x4x3 break zone!
                mob.vx = mob.vx * 0.5 + knockback[0] * 0.25;
                mob.vy = 0.0;
                mob.vz = mob.vz * 0.5 + knockback[2] * 0.25;
            } else if let Some(dragon) = mob.dragon.as_mut() {
                // setBeenAttacked and knockBack each roll against zero resistance.
                dragon.rng.next_double();
                if let Some((ax, az)) = dragon_attacker {
                    dragon.rng.next_double();
                    let (dx, dz) = (mob.x - ax, mob.z - az);
                    let len = f64::from((dx * dx + dz * dz).sqrt() as f32);
                    let (ux, uz) = if len < 0.01 {
                        knockback_unit_xz(dx, dz, &mut world.rng)
                    } else {
                        (dx / len, dz / len)
                    };
                    let impulse = f64::from(0.4f32);
                    mob.vx = mob.vx * 0.5 + ux * impulse;
                    mob.vy = (mob.vy * 0.5 + impulse).min(impulse);
                    mob.vz = mob.vz * 0.5 + uz * impulse;
                }
            } else {
                if kb_roll >= kb_resistance {
                    // Exact vanilla `EntityLivingBase.knockBack` (`EntityLivingBase.java:765-780`):
                    // halve existing motion, add base impulse, cap vertical motionY at <= 0.4!
                    mob.vx = mob.vx * 0.5 + knockback[0];
                    mob.vy = (mob.vy * 0.5 + knockback[1]).min(0.4000000059604645);
                    mob.vz = mob.vz * 0.5 + knockback[2];
                }
                // Exact vanilla `EntityPlayer.attackTargetEntityWithCurrentItem` (`EntityPlayer.java:947-952`)
                // & `EntityArrow.onUpdate` Punch: `addVelocity` runs OUTSIDE `knockBack()` resistance!
                mob.vx += extra_kb[0];
                mob.vy += extra_kb[1];
                mob.vz += extra_kb[2];
            }
        } else if mob.mob_type != 63
            && mob.mob_type != 64
            && (extra_kb[0] != 0.0 || extra_kb[1] != 0.0 || extra_kb[2] != 0.0)
        {
            mob.vx += extra_kb[0];
            mob.vy += extra_kb[1];
            mob.vz += extra_kb[2];
        }
        (
            mob.mob_type,
            mob.dimension,
            mob.x,
            mob.y,
            mob.z,
            mob.hp <= 0.0,
            stood_up,
            mob.owner_uuid.clone(),
            mob.mob_type == 95 && !mob.tamed,
            stopped_scream,
        )
    };
    if enderman_stopped_screaming {
        broadcast_dim(players, mdim, &pkt_entity_metadata_byte(target_eid, 18, 0));
    }

    // Feed 1-to-1 `EntityAIHurtByTarget`, `EntityAIOwnerHurtTarget`, `EntityAIDefendVillage`, and Bat ceiling wake-up!
    if let Some(conn) = attacker_conn {
        if died {
            on_mob_killed_by_player_scoreboards(conn, world, players);
        }
        world
            .player_last_attacked_mob
            .insert(conn, (VanillaAiTarget::Mob(target_eid), 100));
        let ai = world
            .mob_ai
            .entry(target_eid)
            .or_insert_with(|| MobAiController::new_for_mob(mob_type, is_wither_skel));
        ai.revenge_target = Some(VanillaAiTarget::Player(conn));
        ai.revenge_ticks = 100;
    } else if let Some(aeid) = attacker_mob_eid
        && aeid != target_eid
    {
        let ai = world
            .mob_ai
            .entry(target_eid)
            .or_insert_with(|| MobAiController::new_for_mob(mob_type, is_wither_skel));
        ai.revenge_target = Some(VanillaAiTarget::Mob(aeid));
        ai.revenge_ticks = 100;
    }
    if mob_type == MOB_ID_VILLAGER {
        let vbp = BlockPos::new(mx.floor() as i32, my.floor() as i32, mz.floor() as i32);
        let is_baby_v = world.mobs[idx].is_baby;
        if let Some(conn) = attacker_conn {
            world
                .village_collection
                .record_aggressor(mdim, vbp, VanillaAiTarget::Player(conn));
            if let Some(pname) = players.get(&conn).map(|p| p.username.clone()) {
                // Exact vanilla `EntityVillager.setRevengeTarget` (`EntityVillager.java:481-489`) & `onDeath` (`495-510`):
                // hurting baby villager = -3 (adult = -1), killing villager = -2!
                let delta = if died {
                    -2
                } else if is_baby_v {
                    -3
                } else {
                    -1
                };
                world
                    .village_collection
                    .modify_player_reputation(mdim, vbp, &pname, delta);
            }
            if !died {
                broadcast_dim(players, mdim, &pkt_entity_status(target_eid, 13));
            }
        } else if let Some(aeid) = attacker_mob_eid {
            world
                .village_collection
                .record_aggressor(mdim, vbp, VanillaAiTarget::Mob(aeid));
        }
        // Vanilla `EntityVillager.onDeath` (`EntityVillager.java:504-508`):
        // villager killed by a non-player mob OR within 16 blocks of a player suspends village mating for 3 minutes!
        if died {
            let player_within_16 = players.values().any(|p| {
                p.dimension == mdim
                    && !p.is_dead
                    && (p.x - mx).powi(2) + (p.y - my).powi(2) + (p.z - mz).powi(2) <= 256.0
            });
            if attacker_mob_eid.is_some() || player_within_16 {
                world.village_collection.end_mating_season(mdim, vbp);
            }
        }
    }
    // Exact vanilla `EntityIronGolem.onDeath` (`EntityIronGolem.java:229-235`):
    // killing a non-player-created village Iron Golem subtracts `-5` reputation from its killer!
    if mob_type == 99
        && died
        && !world
            .mob_extra
            .get(&target_eid)
            .is_some_and(|e| e.player_created)
        && let Some(conn) = attacker_conn
        && let Some(pname) = players.get(&conn).map(|p| p.username.clone())
    {
        let vbp = BlockPos::new(mx.floor() as i32, my.floor() as i32, mz.floor() as i32);
        world
            .village_collection
            .modify_player_reputation(mdim, vbp, &pname, -5);
    }
    // Exact vanilla `EntityGuardian.attackEntityFrom` (`EntityGuardian.java:409-416`):
    // reflect flat `2.0F` Thorns damage back to non-player living melee attackers when spikes are extended (`!guardian_moving`)!
    if mob_type == 68
        && !matches!(source, DamageSourceKind::Magic | DamageSourceKind::Thorns)
        && !world
            .mob_extra
            .get(&target_eid)
            .is_some_and(|e| e.guardian_moving)
        && let Some(aeid) = attacker_mob_eid
        && aeid != target_eid
    {
        damage_mob_by_id_with_source(
            aeid,
            2.0,
            [0.0, 0.0, 0.0],
            0.0,
            DamageSourceKind::Thorns,
            0,
            None,
            Some(target_eid),
            0,
            world,
            players,
            next_entity_id,
        );
    }
    // P1-11: Enderman (`58`) unblockable damage (fire, poison, magic, suffocation, drown, wither, void):
    // 90% chance to teleport away (`EntityEnderman.java:320-322`)!
    if mob_type == MOB_ID_ENDERMAN
        && !died
        && source.bypasses_armor()
        && world.rng.next_int(10) != 0
    {
        let mut em = world.mobs.remove(idx);
        teleport_enderman_randomly(&mut em, world, players);
        world.mobs.insert(idx, em);
    }
    if mob_type == 65
        && let Some(ai) = world.mob_ai.get_mut(&target_eid)
        && ai.bat_hanging
    {
        ai.bat_hanging = false;
        broadcast_dim(players, mdim, &pkt_entity_metadata_byte(target_eid, 16, 0));
    }
    let new_hp = world.mobs[idx].hp;
    let has_extra_kb =
        mob_type != 63 && mob_type != 64 && (extra_kb[0] != 0.0 || extra_kb[1] != 0.0 || extra_kb[2] != 0.0);
    if prev_hurt_ticks == 0 {
        broadcast_dim(players, mdim, &pkt_entity_status(target_eid, 2));
        broadcast_dim(
            players,
            mdim,
            &pkt_entity_velocity(
                target_eid,
                world.mobs[idx].vx,
                world.mobs[idx].vy,
                world.mobs[idx].vz,
            ),
        );
        if !died {
            let in_water = matches!(
                world.get_block_in_dim(
                    mdim,
                    BlockPos::new(mx.floor() as i32, my.floor() as i32, mz.floor() as i32),
                ) >> 4,
                8 | 9
            );
            let extra_ref = world.mob_extra.get(&target_eid);
            let slime_sz = extra_ref.map(|e| e.slime_size.max(1)).unwrap_or(1);
            let is_baby = world.mobs[idx].is_baby;
            if let Some(sound) = mob_hurt_sound_for(&world.mobs[idx], in_water, extra_ref) {
                let vol = mob_sound_volume(mob_type, slime_sz);
                let pitch = if let Some(dragon) = world.mobs[idx].dragon.as_mut() {
                    dragon.sound_pitch()
                } else {
                    mob_sound_pitch(mob_type, is_baby, &mut world.rng)
                };
                broadcast_sound_near(players, mdim, sound, mx, my, mz, vol, pitch);
            }
        } else if let Some(dragon) = world.mobs[idx].dragon.as_mut() {
            // EntityDragon inherits getDeathSound. Effect 1018 is a separate
            // broadcast on the first update of its death sequence.
            broadcast_sound_near(players, mdim, "game.neutral.die", mx, my, mz, 5.0, dragon.sound_pitch());
        }
    } else if has_extra_kb {
        broadcast_dim(
            players,
            mdim,
            &pkt_entity_velocity(
                target_eid,
                world.mobs[idx].vx,
                world.mobs[idx].vy,
                world.mobs[idx].vz,
            ),
        );
    }
    broadcast_dim(players, mdim, &pkt_entity_metadata_health(target_eid, new_hp));
    if mob_type == 95 {
        // Vanilla `EntityWolf.updateAITasks`: sync Wolf tail-angle health in DW 18!
        broadcast_dim(players, mdim, &pkt_md_float(target_eid, 18, new_hp));
    }
    if stood_up_pet {
        broadcast_dim(
            players,
            mdim,
            &pkt_entity_metadata_tameable(target_eid, true, false, owner_uuid_clone.as_deref()),
        );
    }
    if mob_type == MOB_ID_ENDERMAN && world.mobs[idx].enderman_screaming {
        broadcast_dim(players, mdim, &pkt_entity_metadata_byte(target_eid, 18, 1));
    }

    // Zombie Pigman (57): retaliate (`400 + next_int(400)`) against BOTH players AND non-player mobs
    // (`EntityPigZombie.java:131-154`), queue `"mob.zombiepig.zpigangry"`, and alert nearby Pigmen within 32 blocks!
    let pig_aggressor = attacker_conn
        .map(VanillaAiTarget::Player)
        .or_else(|| attacker_mob_eid.filter(|&aeid| aeid != target_eid).map(VanillaAiTarget::Mob));
    if mob_type == 57
        && let Some(agg) = pig_aggressor
    {
        let anger = 400 + world.rng.next_int(400) as i32;
        let sdelay = world.rng.next_int(40) as u8;
        {
            let ex = world.mob_extra.entry(target_eid).or_default();
            ex.pigzombie_anger = anger;
            if ex.pigzombie_sound_delay == 0 {
                ex.pigzombie_sound_delay = sdelay.max(1);
            }
        }
        let ai = world
            .mob_ai
            .entry(target_eid)
            .or_insert_with(|| MobAiController::new_for_mob(57, false));
        ai.revenge_target = Some(agg);
        ai.revenge_ticks = 100;
        let nearby_pigmen: Vec<i32> = world
            .mobs
            .iter()
            .filter(|m| {
                m.mob_type == 57
                    && m.entity_id != target_eid
                    && m.dimension == mdim
                    && m.hp > 0.0
                    && (m.x - mx).powi(2) + (m.y - my).powi(2) + (m.z - mz).powi(2) <= 32.0 * 32.0
            })
            .map(|m| m.entity_id)
            .collect();
        for peid in nearby_pigmen {
            let a = 400 + world.rng.next_int(400) as i32;
            let sd = world.rng.next_int(40) as u8;
            {
                let pex = world.mob_extra.entry(peid).or_default();
                pex.pigzombie_anger = a;
                if pex.pigzombie_sound_delay == 0 {
                    pex.pigzombie_sound_delay = sd.max(1);
                }
            }
            if let VanillaAiTarget::Player(conn) = agg
                && let Some(pm) = world.mobs.iter_mut().find(|m| m.entity_id == peid)
            {
                pm.last_attacker = Some(conn);
            }
            let ai = world
                .mob_ai
                .entry(peid)
                .or_insert_with(|| MobAiController::new_for_mob(57, false));
            ai.revenge_target = Some(agg);
            ai.revenge_ticks = 100;
        }
    }

    // Untamed Wolf (95): pack retaliation! Set angry DW 16 bit `0x02` and alert nearby untamed wolves within 16 blocks!
    if was_untamed_wolf
        && let Some(conn) = attacker_conn
    {
        world.mob_extra.entry(target_eid).or_default().wolf_angry = true;
        broadcast_dim(players, mdim, &pkt_entity_metadata_byte(target_eid, 16, 0x02));
        let pack_wolves: Vec<i32> = world
            .mobs
            .iter()
            .filter(|m| {
                m.mob_type == 95
                    && !m.tamed
                    && m.entity_id != target_eid
                    && m.dimension == mdim
                    && m.hp > 0.0
                    && (m.x - mx).powi(2) + (m.y - my).powi(2) + (m.z - mz).powi(2) <= 16.0 * 16.0
            })
            .map(|m| m.entity_id)
            .collect();
        for weid in pack_wolves {
            if let Some(wm) = world.mobs.iter_mut().find(|m| m.entity_id == weid) {
                wm.last_attacker = Some(conn);
            }
            world.mob_extra.entry(weid).or_default().wolf_angry = true;
            broadcast_dim(players, mdim, &pkt_entity_metadata_byte(weid, 16, 0x02));
        }
    }

    // Exact vanilla `EntityWither.attackEntityFrom` (`EntityWither.java:429-435`):
    // ONLY start 20-tick `blockBreakCounter` when it is currently 0 (so rapid hits never stall block breaking!),
    // AND increment both side-head `wither_idle_ticks` by +3!
    if mob_type == 64 && !died {
        let ex = world.mob_extra.entry(target_eid).or_default();
        if ex.wither_block_break_timer == 0 {
            ex.wither_block_break_timer = 20;
        }
        ex.wither_idle_ticks[0] = ex.wither_idle_ticks[0].saturating_add(3);
        ex.wither_idle_ticks[1] = ex.wither_idle_ticks[1].saturating_add(3);
    }

    // Zombie (54) Hard-mode reinforcement call (`EntityZombie.java:212-255`):
    // triggers on ANY living attacker (player or mob), rolls against `reinforcement_chance`,
    // checks `effective_light < 10`, and applies `-0.05` decay to BOTH caller and reinforcement!
    let zombie_agg = attacker_conn
        .map(VanillaAiTarget::Player)
        .or_else(|| attacker_mob_eid.filter(|&aeid| aeid != target_eid).map(VanillaAiTarget::Mob));
    let caller_reinf = world
        .mob_extra
        .get(&target_eid)
        .map(|e| e.reinforcement_chance)
        .unwrap_or(0.05);
    if mob_type == MOB_ID_ZOMBIE
        && world.config.difficulty == 3
        && !died
        && let Some(zagg) = zombie_agg
        && world.gamerules.do_mob_spawning
        && caller_reinf > 0.0
        && world.rng.next_float() < caller_reinf
    {
        let sky_sub = skylight_subtracted(world.time_of_day, world.weather);
        for _ in 0..50 {
            let rx = mx.floor() as i32
                + (7 + world.rng.next_int(34) as i32) * if world.rng.next_int(2) == 0 { 1 } else { -1 };
            let rz = mz.floor() as i32
                + (7 + world.rng.next_int(34) as i32) * if world.rng.next_int(2) == 0 { 1 } else { -1 };
            if !is_chunk_loaded_in_dim(world, mdim, rx >> 4, rz >> 4) {
                continue;
            }
            let ry = (my.floor() as i32
                + (7 + world.rng.next_int(34) as i32)
                    * if world.rng.next_int(2) == 0 { 1 } else { -1 })
            .clamp(2, 250);
            let sx = f64::from(rx) + 0.5;
            let sy = f64::from(ry);
            let sz = f64::from(rz) + 0.5;
            let below = BlockPos::new(rx, ry - 1, rz);
            let feet = BlockPos::new(rx, ry, rz);
            let head = BlockPos::new(rx, ry + 1, rz);
            let eff_light = if let Some((sl, bl)) = loaded_sky_block_light_in_dim(world, mdim, feet) {
                let eff_sky = if mdim == 0 { sl.saturating_sub(sky_sub) } else { 0 };
                eff_sky.max(bl)
            } else {
                15
            };
            let player_too_close = players.values().any(|p| {
                p.dimension == mdim
                    && !p.is_dead
                    && (p.x - sx).powi(2) + (p.y - sy).powi(2) + (p.z - sz).powi(2) < 49.0
            });
            if eff_light < 10
                && !player_too_close
                && is_projectile_blocking(world.get_block_in_dim(mdim, below) >> 4)
                && !is_projectile_blocking(world.get_block_in_dim(mdim, feet) >> 4)
                && !is_projectile_blocking(world.get_block_in_dim(mdim, head) >> 4)
                && !matches!(world.get_block_in_dim(mdim, feet) >> 4, 8 | 9 | 10 | 11)
            {
                if let Some(reid) =
                    spawn_server_mob_in_dim(MOB_ID_ZOMBIE, mdim, sx, sy, sz, world, players, next_entity_id)
                {
                    if let VanillaAiTarget::Player(conn) = zagg
                        && let Some(rmob) = world.mobs.iter_mut().find(|m| m.entity_id == reid)
                    {
                        rmob.last_attacker = Some(conn);
                    }
                    let c_ex = world.mob_extra.entry(target_eid).or_default();
                    c_ex.reinforcement_chance = (c_ex.reinforcement_chance - 0.05).max(0.0);
                    let r_ex = world.mob_extra.entry(reid).or_default();
                    r_ex.reinforcement_chance = (r_ex.reinforcement_chance - 0.05).max(0.0);
                    if let Some(ai) = world.mob_ai.get_mut(&reid) {
                        ai.attack_target = Some(zagg);
                    }
                }
                break;
            }
        }
    }

    if died {
        // Exact vanilla `EntityZombie.onKillEntity` (`EntityZombie.java:371-394`):
        // instant Villager -> Zombie Villager swap (50% Normal, 100% Hard), preserving `is_baby` &
        // `custom_name`, WITHOUT forcing `persistent = true` and WITHOUT random baby/jockey override!
        let infect_villager = mob_type == MOB_ID_VILLAGER
            && world
                .mob_extra
                .get(&target_eid)
                .and_then(|e| e.last_attacker_mob_type)
                == Some(MOB_ID_ZOMBIE)
            && (world.config.difficulty == 3
                || (world.config.difficulty == 2 && world.rng.next_int(2) == 0));
        if infect_villager {
            let dead = world.mobs.remove(idx);
            world.mob_extra.remove(&dead.entity_id);
            world.mob_ai.remove(&dead.entity_id);
            broadcast_dim(players, mdim, &pkt_destroy_entities(&[dead.entity_id]));
            if let Some(zv_eid) = spawn_server_mob_in_dim_plain(
                MOB_ID_ZOMBIE,
                mdim,
                dead.x,
                dead.y,
                dead.z,
                world,
                players,
                next_entity_id,
            ) {
                if let Some(zv) = world.mobs.iter_mut().find(|m| m.entity_id == zv_eid) {
                    zv.is_baby = dead.is_baby;
                    zv.growth_ticks = if dead.is_baby { -24_000 } else { 0 };
                    zv.custom_name = dead.custom_name.clone();
                    zv.custom_name_visible = dead.custom_name_visible;
                    zv.persistent = dead.persistent || dead.custom_name.is_some();
                }
                world.mob_extra.entry(zv_eid).or_default().is_zombie_villager = true;
                broadcast_dim(players, mdim, &pkt_entity_metadata_byte(zv_eid, 13, 1));
                broadcast_dim(
                    players,
                    mdim,
                    &pkt_entity_metadata_byte(zv_eid, 12, u8::from(dead.is_baby)),
                );
                if let Some(ref cname) = dead.custom_name {
                    broadcast_dim(
                        players,
                        mdim,
                        &pkt_entity_metadata_custom_name_visible(
                            zv_eid,
                            cname,
                            dead.custom_name_visible,
                        ),
                    );
                }
                broadcast_effect_near(
                    players,
                    mdim,
                    1016,
                    BlockPos::new(
                        dead.x.floor() as i32,
                        dead.y.floor() as i32,
                        dead.z.floor() as i32,
                    ),
                    0,
                );
            }
            return true;
        }
        let mut dying = world.mobs.remove(idx);
        if let Some(dragon) = dying.dragon.as_mut()
            && dying.recently_hit_ticks > 0 && world.gamerules.do_mob_loot
        {
            // EntityLivingBase.onDeath rolls for a rare drop even though
            // EntityDragon inherits an empty addRandomDrop.
            dragon.rng.next_float();
        }
        start_mob_death(&mut dying, looting, world, players);
        world.mobs.insert(idx, dying);
    }
    true
}
