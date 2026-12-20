use std::collections::HashMap;

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, EnchantmentId, applied_enchantment_level, compute_bow_damage,
};
use valkyria_nbt::commands_and_loot::JavaRandom;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};

use crate::*;
/// Marsaglia polar draw delegated to [`valkyria_core::JavaLcg::next_gaussian_stateless`].
#[inline]
pub(crate) fn next_gaussian(rng: &mut JavaRandom) -> f64 {
    rng.next_gaussian()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_projectile_from_player(
    conn_id: u64,
    kind: ProjectileKind,
    speed: f64,
    pitch_offset: f32,
    gravity: f64,
    drag: f64,
    potion_damage: i16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let Some(p) = players.get(&conn_id) else {
        return;
    };
    let entity_id = *next_entity_id;
    *next_entity_id += 1;

    // Exact vanilla 1.8.9 `EntityArrow` / `EntityThrowable` spawn offset & `setThrowableHeading`:
    let yaw_rad = f64::from(p.yaw).to_radians();
    let pitch_rad = f64::from(p.pitch).to_radians();
    let pitch_off_rad = f64::from(p.pitch + pitch_offset).to_radians();
    let sx = p.x - yaw_rad.cos() * 0.16;
    let sy = p.y + p.eye_height() - 0.10000000149011612;
    let sz = p.z - yaw_rad.sin() * 0.16;

    let mut dx = -yaw_rad.sin() * pitch_rad.cos();
    let mut dy = -pitch_off_rad.sin();
    let mut dz = yaw_rad.cos() * pitch_rad.cos();
    let len = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-7);
    dx /= len;
    dy /= len;
    dz /= len;
    // Vanilla `setThrowableHeading` Gaussian inaccuracy (`0.007499999832361937 * 1.0`).
    dx += next_gaussian(&mut world.rng) * 0.007499999832361937;
    dy += next_gaussian(&mut world.rng) * 0.007499999832361937;
    dz += next_gaussian(&mut world.rng) * 0.007499999832361937;
    let vx = dx * speed;
    let vy = dy * speed;
    let vz = dz * speed;

    // Exact vanilla `EntityArrow` / `EntityThrowable` rotation from velocity vector:
    let horiz = (vx * vx + vz * vz).sqrt();
    let init_yaw = (vx.atan2(vz) * 180.0 / std::f64::consts::PI) as f32;
    let init_pitch = (vy.atan2(horiz) * 180.0 / std::f64::consts::PI) as f32;

    let (obj_type, data) = match kind {
        ProjectileKind::Arrow => (60u8, p.entity_id),
        ProjectileKind::Snowball => (61u8, 0),
        ProjectileKind::Egg => (62u8, 0),
        ProjectileKind::EnderPearl => (65u8, 0),
        ProjectileKind::SplashPotion => (73u8, i32::from(potion_damage)),
        ProjectileKind::ExpBottle => (75u8, 0),
        ProjectileKind::EyeOfEnder => (72u8, 0),
        ProjectileKind::Fireball => (64u8, p.entity_id),
        ProjectileKind::WitherSkull => (66u8, p.entity_id),
        ProjectileKind::Firework => (76u8, 0),
    };

    let dimension = p.dimension;
    let spawn_pkt = pkt_spawn_object(entity_id, obj_type, sx, sy, sz, init_pitch, init_yaw, data, vx, vy, vz);
    let vel_pkt = pkt_entity_velocity(entity_id, vx, vy, vz);
    broadcast_dim(players, dimension, &spawn_pkt);
    broadcast_dim(players, dimension, &vel_pkt);
    match kind {
        ProjectileKind::Firework => {
            broadcast_sound_near(players, dimension, "fireworks.launch", sx, sy, sz, 3.0, 1.0);
        }
        ProjectileKind::Arrow => {
            let charge = ((speed as f32) / 3.0).clamp(0.0, 1.0);
            let bow_pitch = 1.0 / (world.rng.next_float() * 0.4 + 1.2) + charge * 0.5;
            broadcast_sound_near(players, dimension, "random.bow", sx, sy, sz, 1.0, bow_pitch);
        }
        _ => {
            let throw_pitch = 0.4 / (world.rng.next_float() * 0.4 + 0.8);
            broadcast_sound_near(players, dimension, "random.bow", sx, sy, sz, 0.5, throw_pitch);
        }
    }

    // Capture Bow enchantments (Power/Punch/Flame/Infinity) when firing an Arrow (K-P1-5).
    let (bow_power, bow_punch, bow_flame, bow_infinity) = if kind == ProjectileKind::Arrow
        && let Some(bow_stack) = p.held_item()
        && bow_stack.item_id == 261
    {
        let bow_info = compute_bow_damage(bow_stack, 20, Some(speed as f32), None);
        (
            applied_enchantment_level(bow_stack, EnchantmentId::Power).clamp(0, 10) as u8,
            bow_info.punch_level.clamp(0, 10) as u8,
            bow_info.flame_fire_ticks > 0,
            bow_info.has_infinity,
        )
    } else {
        (0, 0, false, false)
    };
    let can_pickup = kind == ProjectileKind::Arrow && p.gamemode != 1 && !bow_infinity;
    if kind == ProjectileKind::Arrow && (p.gamemode == 1 || bow_infinity) {
        // Exact `ItemBow.java:49-53`: Creative-fired or Infinity-fired arrows have `canBePickedUp = 2`
        // (Creative players can pick up & vanish them without adding an item to inventory).
        world.projectile_creative_pickup.insert(entity_id);
    }
    // Vanilla `ItemBow.onPlayerStoppedUsing`: full-charge bow (`charge_factor == 1.0`, launch speed >= 2.99)
    // sets `EntityArrow.setIsCritical(true)` at launch (DW index 16 bit 0x01) — NOT inferred after drag!
    if kind == ProjectileKind::Arrow && speed >= 2.99 {
        world.projectile_critical.insert(entity_id);
        broadcast_dim(players, dimension, &pkt_entity_metadata_byte(entity_id, 16, 1));
    }

    world.projectiles.push(ActiveProjectile {
        entity_id: entity_id,
        kind,
        owner_conn_id: conn_id,
        dimension: dimension,
        x: sx,
        y: sy,
        z: sz,
        vx,
        vy,
        vz,
        yaw: init_yaw,
        pitch: init_pitch,
        gravity,
        drag,
        age_ticks: 0,
        potion_damage,
        bow_power,
        bow_punch,
        bow_flame,
        eye_target_x: 0.0,
        eye_target_y: 0.0,
        eye_target_z: 0.0,
        eye_drop_on_despawn: false,
        in_ground: false,
        stuck_block: None,
        can_pickup,
        ticks_in_ground: 0,
    });
}

#[inline]
pub(crate) fn is_projectile_blocking(block_id: u16) -> bool {
    !matches!(
        block_id,
        0 | 6
            | 8
            | 9
            | 10
            | 11
            | 27
            | 28
            | 31
            | 32
            | 37
            | 38
            | 39
            | 40
            | 50
            | 51
            | 55
            | 59
            | 63
            | 65
            | 66
            | 68
            | 69
            | 70
            | 72
            | 75
            | 76
            | 77
            | 78
            | 83
            | 93
            | 94
            | 104
            | 105
            | 106
            | 111
            | 115
            | 131
            | 132
            | 140
            | 141
            | 142
            | 143
            | 147
            | 148
            | 149
            | 150
            | 157
            | 171
            | 175
            | 176
            | 177
    )
}

/// State-aware collision check that also lets projectiles/entities pass through open doors,
/// open fence gates, and open trapdoors (matching vanilla 1.8.9 `getCollisionBoundingBox`).
#[inline]
pub(super) fn is_projectile_blocking_at(world: &mut ServerWorld, dimension: i32, pos: BlockPos) -> bool {
    let state = world.get_block_in_dim(dimension, pos);
    let block_id = state >> 4;
    if !is_projectile_blocking(block_id) {
        return false;
    }
    let meta = state & 0x0F;
    match block_id {
        // Doors (64 oak, 71 iron, 193..=197 spruce/birch/jungle/acacia/dark_oak):
        // Open flag is bit 2 (0x04) on the lower half; upper half has bit 3 (0x08) set.
        64 | 71 | 193..=197 => {
            let lower_meta = if (meta & 0x08) != 0 {
                world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - 1, pos.z)) & 0x0F
            } else {
                meta
            };
            (lower_meta & 0x04) == 0
        }
        // Fence gates (107, 183..=187) & trapdoors (96, 167): open when bit 2 (0x04) is set.
        96 | 107 | 167 | 183..=187 => (meta & 0x04) == 0,
        _ => true,
    }
}

/// Vanilla 1.8.9 `EntityWitherSkull.onImpact` difficulty-scaled Wither II duration in ticks.
#[inline]
pub(super) fn wither_skull_effect_duration(difficulty: u8) -> i32 {
    match difficulty {
        2 => 200, // Normal: 10s
        3 => 800, // Hard: 40s
        _ => 0,   // Peaceful / Easy: 0s
    }
}

/// Compute arrow damage & Flame fire ticks from an `ActiveProjectile`.
pub(super) fn compute_arrow_hit_damage(proj: &ActiveProjectile, world: &mut ServerWorld) -> (f32, i16) {
    let speed = (proj.vx * proj.vx + proj.vy * proj.vy + proj.vz * proj.vz).sqrt();
    let mut bow_stack = ItemStack::new(261, 1, 0);
    let mut enchs = Vec::new();
    if proj.bow_power > 0 {
        let mut compound = NbtCompound::new();
        compound.set_short("id", EnchantmentId::Power.id());
        compound.set_short("lvl", i16::from(proj.bow_power));
        enchs.push(NbtTag::Compound(compound));
    }
    if proj.bow_punch > 0 {
        let mut compound = NbtCompound::new();
        compound.set_short("id", EnchantmentId::Punch.id());
        compound.set_short("lvl", i16::from(proj.bow_punch));
        enchs.push(NbtTag::Compound(compound));
    }
    if proj.bow_flame {
        let mut compound = NbtCompound::new();
        compound.set_short("id", EnchantmentId::Flame.id());
        compound.set_short("lvl", 1);
        enchs.push(NbtTag::Compound(compound));
    }
    if !enchs.is_empty() {
        let mut nbt = NbtCompound::new();
        nbt.set_list("ench", enchs);
        bow_stack.nbt = Some(nbt);
    }
    let is_crit = world.projectile_critical.contains(&proj.entity_id);
    let charge_ticks = if is_crit { 20 } else { 10 };
    let crit_roll = is_crit.then(|| world.rng.next_double() as f32);
    let bow_res = compute_bow_damage(&bow_stack, charge_ticks, Some(speed as f32), crit_roll);
    (bow_res.rolled_damage, bow_res.flame_fire_ticks as i16)
}

/// Shared vanilla `EntityEnderPearl.onImpact` (`EntityEnderPearl.java:53-77`):
/// 32 PORTAL particles (NO fake `mob.endermen.portal` sound), dismount rider before teleport,
/// 5% Endermite (`67`) spawn, teleport owner, and 5.0 fall damage in non-Creative/Spectator.
pub(super) fn trigger_ender_pearl_impact(
    proj: &ActiveProjectile,
    tp_x: f64,
    tp_y: f64,
    tp_z: f64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let portal_fx = pkt_particles(
        24, // EnumParticleTypes.PORTAL
        false,
        tp_x as f32,
        (tp_y + 0.5) as f32,
        tp_z as f32,
        0.4,
        0.8,
        0.4,
        0.1,
        32,
        &[],
    );
    broadcast_dim(players, proj.dimension, &portal_fx);

    let mut pearl_damage_conn: Option<u64> = None;
    let mut dismount_info: Option<(i32, i32)> = None;
    let mut owner_orig_pos: Option<(f64, f64, f64)> = None;
    if let Some(owner) = players.get_mut(&proj.owner_conn_id)
        && owner.dimension == proj.dimension
        && !owner.is_dead
        && !owner.sleeping
    {
        // Exact vanilla `EntityEnderPearl.onImpact` (`EntityEnderPearl.java:56-62`):
        // capture thrower's pre-teleport position for 5% Endermite spawn before teleporting!
        owner_orig_pos = Some((owner.x, owner.y, owner.z));
        if let Some(vid) = owner.riding_entity_id.take() {
            dismount_info = Some((owner.entity_id, vid));
        }
        owner.x = tp_x;
        owner.y = tp_y;
        owner.z = tp_z;
        owner.fall_distance = 0.0;
        let dest_chunk = ChunkPos::new((tp_x.floor() as i32) >> 4, (tp_z.floor() as i32) >> 4);
        if dest_chunk != owner.last_chunk {
            owner.last_chunk = dest_chunk;
            let unloads = owner.enqueue_chunks_around(dest_chunk);
            for (cx, cz) in unloads {
                owner.send(pkt_chunk_unload(cx, cz));
            }
        }
        owner.send(pkt_player_pos_look(
            owner.x,
            owner.y,
            owner.z,
            owner.yaw,
            owner.pitch,
            0,
        ));
        if owner.gamemode != 1 && owner.gamemode != 3 {
            pearl_damage_conn = Some(proj.owner_conn_id);
        }
    }
    if let Some((owner_eid, vid)) = dismount_info {
        if let Some(v) = world.vehicles.iter_mut().find(|v| v.entity_id == vid) {
            v.rider_conn_id = None;
        }
        if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == vid) {
            m.rider_conn_id = None;
        }
        if let Some(ex) = world.vehicle_extra.get_mut(&vid) {
            ex.steer_forward = 0.0;
            ex.steer_strafe = 0.0;
        }
        broadcast_dim(players, proj.dimension, &pkt_entity_attach(owner_eid, -1, false));
    }
    // 5% chance to spawn player-spawned Endermite (`mob_type = 67`) at thrower's PRE-teleport position
    // (`EntityEnderPearl.java:57-62`: `var3.setSpawnedByPlayer(true)`).
    if let Some((ox, oy, oz)) = owner_orig_pos
        && world.gamerules.do_mob_spawning
        && world.rng.next_float() < 0.05
        && let Some(mite_eid) = spawn_server_mob_in_dim(
            67,
            proj.dimension,
            ox,
            oy,
            oz,
            world,
            players,
            next_entity_id,
        )
    {
        world
            .mob_extra
            .entry(mite_eid)
            .or_default()
            .endermite_player_spawned = true;
    }
    if let Some(pconn) = pearl_damage_conn {
        // Vanilla `EntityEnderPearl.onImpact`: normal `DamageSource.fall` so Feather Falling / Protection / Absorption apply!
        damage_player(
            pconn,
            5.0,
            DamageSourceKind::Fall,
            "hit the ground too hard",
            false,
            world,
            players,
            next_entity_id,
        );
    }
}

pub(super) fn projectile_friendly_fire_blocked(
    world: &ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    shooter: u64,
    victim: u64,
) -> bool {
    let (Some(a), Some(b)) = (players.get(&shooter), players.get(&victim)) else {
        return false;
    };
    // EntityPlayer.canAttackPlayer also applies to the shooter's own arrow.
    world.teams.values().any(|team| {
        !team.friendly_fire && team.members.contains(&a.username) && team.members.contains(&b.username)
    })
}

/// Instant Damage is indirect magic from the thrower. Route it through the
/// ordinary damage handler, then apply living knockback only on a fresh hit.
fn hurt_by_splash(
    proj: &ActiveProjectile,
    target: u64,
    shooter_mob: Option<i32>,
    damage: f32,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next: &mut i32,
) -> bool {
    let owner = proj.owner_conn_id;
    if damage <= 0.0 || projectile_friendly_fire_blocked(world, players, owner, target) {
        return false;
    }
    let previous = world.player_extra.get(&target).and_then(|ex| ex.last_attacker_player);
    let source = if let Some(id) = shooter_mob {
        world.mobs.iter().find(|mob| mob.entity_id == id).map(|mob| (mob.x, mob.z))
    } else {
        players.get(&owner).map(|p| (p.x, p.z))
    };
    let credit = owner != 0 && owner != target && players.contains_key(&owner);
    if credit {
        world.player_extra.entry(target).or_default().last_attacker_player = Some((owner, 100));
    }
    let (hit, fresh) = damage_player_ex(
        target, damage, DamageSourceKind::Magic, "was killed by magic", false,
        world, players, next,
    );
    if !hit && credit {
        world.player_extra.entry(target).or_default().last_attacker_player = previous;
    }
    if fresh && let Some((x, z)) = source
        && let Some(p) = players.get(&target)
        && !p.is_dead
    {
        let (ux, uz) = knockback_unit_xz(p.x - x, p.z - z, &mut world.rng);
        let ex = world.player_extra.entry(target).or_default();
        let k = f64::from(0.4f32);
        let packet = pkt_entity_velocity(
            p.entity_id, ex.vx * 0.5 + ux * k, (ex.vy * 0.5 + k).min(k), ex.vz * 0.5 + uz * k,
        );
        broadcast_dim(players, p.dimension, &packet);
    }
    hit
}

/// Shared vanilla `EntityPotion.onImpact` (`EntityPotion.java:68-102`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn trigger_splash_potion_impact(
    proj: &ActiveProjectile,
    hit_pos: BlockPos,
    impact_x: f64,
    impact_y: f64,
    impact_z: f64,
    direct_hit_player: Option<u64>,
    direct_hit_mob: Option<i32>,
    shooter_mob_eid: Option<i32>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    broadcast_effect_near(players, proj.dimension, 2002, hit_pos, i32::from(proj.potion_damage));
    let mut effects_to_apply: Vec<(u8, u8, i32)> = Vec::new();
    if let Some(custom) = world.projectile_custom_potions.remove(&proj.entity_id) {
        for ce in custom {
            effects_to_apply.push((ce.id, ce.amplifier, ce.duration_ticks));
        }
    } else if let Some((eff_id, amp, base_dur)) = decode_potion_damage(proj.potion_damage) {
        effects_to_apply.push((eff_id, amp, base_dur));
    }
    if effects_to_apply.is_empty() {
        return;
    }

    // Vanilla `EntityPotion.java:68-102`: AABB `expand(4.0, 2.0, 4.0)` and feet `posY` distance!
    let hit_players: Vec<(u64, f64)> = players
        .values()
        .filter(|p| {
            !p.is_dead && p.health > 0.0 && p.gamemode != 3 && p.dimension == proj.dimension
        })
        .filter_map(|p| {
            if direct_hit_player == Some(p.conn_id) {
                return Some((p.conn_id, 1.0));
            }
            if (p.x - impact_x).abs() > 4.3
                || (p.z - impact_z).abs() > 4.3
                || (p.y + 1.8) < (impact_y - 2.0)
                || p.y > (impact_y + 2.25)
            {
                return None;
            }
            let dx = p.x - impact_x;
            let dy = p.y - impact_y;
            let dz = p.z - impact_z;
            let dsq = dx * dx + dy * dy + dz * dz;
            if dsq < 16.0 {
                Some((p.conn_id, (1.0 - dsq.sqrt() / 4.0).clamp(0.0, 1.0)))
            } else {
                None
            }
        })
        .collect();

    let hit_mobs: Vec<(i32, u8, f64)> = world
        .mobs
        .iter()
        .filter(|m| m.dimension == proj.dimension && m.hp > 0.0)
        .filter_map(|m| {
            if direct_hit_mob == Some(m.entity_id) {
                return Some((m.entity_id, m.mob_type, 1.0));
            }
            let (full_w, mh) =
                mob_hitbox_size_for_mob(m.mob_type, m.is_baby, world.mob_extra.get(&m.entity_id));
            let mw = full_w * 0.5;
            if (m.x - impact_x).abs() > 4.0 + mw
                || (m.z - impact_z).abs() > 4.0 + mw
                || (m.y + mh) < (impact_y - 2.0)
                || m.y > (impact_y + 2.25)
            {
                return None;
            }
            let dx = m.x - impact_x;
            let dy = m.y - impact_y;
            let dz = m.z - impact_z;
            let dsq = dx * dx + dy * dy + dz * dz;
            if dsq < 16.0 {
                Some((
                    m.entity_id,
                    m.mob_type,
                    (1.0 - dsq.sqrt() / 4.0).clamp(0.0, 1.0),
                ))
            } else {
                None
            }
        })
        .collect();

    let splash_looting = player_held_looting(proj.owner_conn_id, players);
    for (eff_id, amp, base_dur) in effects_to_apply {
        // EntityPotion constructs a new PotionEffect(id, duration, amplifier).
        let (ambient, show_particles) = (false, true);
        // EntityPotion uses affectEntity for instant types. Saturation has
        // no impact handler. All non-instant effects need more than 20 ticks
        // after scaling, including a direct hit with attenuation 1.
        if eff_id == 23 {
            continue;
        }
        let is_harmful_to_player = matches!(eff_id, 2 | 7 | 18 | 19 | 20);
        for &(pconn, atten) in &hit_players {
            if !matches!(eff_id, 6 | 7) && (atten * f64::from(base_dur) + 0.5) as i32 <= 20 {
                continue;
            }
            if eff_id == 7 {
                let base = 6i32.wrapping_shl(u32::from(amp & 31));
                let amount = (atten * f64::from(base) + 0.5) as i32;
                if !hurt_by_splash(
                    proj, pconn, shooter_mob_eid, amount as f32, world, players, next_entity_id,
                ) {
                    continue;
                }
            } else {
                apply_potion_effect_to_player_ex(
                    pconn, eff_id, amp, base_dur, atten, ambient, show_particles,
                    world, players, next_entity_id,
                );
            }
            // P0-7: Record harmful splash-potion attacker for Tamed Wolf owner-defense!
            if is_harmful_to_player {
                if let Some(seid) = shooter_mob_eid {
                    world
                        .player_last_hurt_by_mob
                        .insert(pconn, (VanillaAiTarget::Mob(seid), 100));
                } else if proj.owner_conn_id != 0 && proj.owner_conn_id != pconn {
                    world
                        .player_last_hurt_by_mob
                        .insert(pconn, (VanillaAiTarget::Player(proj.owner_conn_id), 100));
                    world
                        .player_last_attacked_mob
                        .insert(proj.owner_conn_id, (VanillaAiTarget::Player(pconn), 100));
                }
            }
        }
        for &(mob_eid, mob_type, atten) in &hit_mobs {
            let is_undead = matches!(mob_type, 51 | 54 | 57 | 64);
            let heal_mob = (eff_id == 6 && !is_undead) || (eff_id == 7 && is_undead);
            let harm_mob = (eff_id == 7 && !is_undead) || (eff_id == 6 && is_undead);
            if heal_mob {
                let raw_shift = (4i32.wrapping_shl(u32::from(amp & 31))).max(0);
                let amt = ((atten * f64::from(raw_shift) + 0.5) as i32) as f32;
                let extra_ref = world.mob_extra.get(&mob_eid);
                let is_dying = extra_ref.is_some_and(|e| e.death_ticks > 0);
                if !is_dying
                    && let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == mob_eid && m.hp > 0.0)
                {
                    let max_hp = effective_mob_max_hp(m, extra_ref);
                    m.hp = (m.hp + amt).min(max_hp);
                    let new_hp = m.hp;
                    let mdim = m.dimension;
                    let mtype = m.mob_type;
                    broadcast_dim(players, mdim, &pkt_entity_metadata_health(mob_eid, new_hp));
                    if mtype == 95 {
                        broadcast_dim(players, mdim, &pkt_md_float(mob_eid, 18, new_hp));
                    }
                }
            } else if harm_mob {
                // These immunities apply to indirect damage only. Healing and
                // timed effects still reach endermen and the dragon directly.
                if mob_type == 63 {
                    continue;
                }
                if mob_type == 58 {
                    if let Some(idx) = world.mobs.iter().position(|m| m.entity_id == mob_eid) {
                        let mut mob = world.mobs.remove(idx);
                        teleport_enderman_randomly(&mut mob, world, players);
                        world.mobs.insert(idx, mob);
                    }
                    continue;
                }
                // Vanilla `EntityWitch.applyPotionDamageCalculations`: Witch takes 0.0 from own potions!
                if mob_type == 66 && shooter_mob_eid == Some(mob_eid) {
                    continue;
                }
                let raw_shift = (6i32.wrapping_shl(u32::from(amp & 31))).max(0);
                let damage = ((atten * f64::from(raw_shift) + 0.5) as i32) as f32;
                if damage > 0.0 {
                    damage_mob_by_id_with_source(
                        mob_eid,
                        damage,
                        [0.0, 0.1, 0.0],
                        0.0,
                        DamageSourceKind::Magic,
                        0,
                        (proj.owner_conn_id != 0).then_some(proj.owner_conn_id),
                        shooter_mob_eid,
                        splash_looting,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            } else {
                // Vanilla `EntityWither.addPotionEffect`: Wither (64) is immune to ALL status effects!
                // Vanilla `EntitySpider.isPotionApplicable`: Spiders (52) & Cave Spiders (59) immune to Poison (19)!
                // Vanilla `EntityLivingBase.isPotionApplicable`: Undead immune to Poison (19) & Regeneration (10)!
                if mob_type == 64
                    || (eff_id == 19 && matches!(mob_type, 52 | 59))
                    || (is_undead && matches!(eff_id, 10 | 19))
                {
                    continue;
                }
                let dur = (atten * f64::from(base_dur) + 0.5) as i32;
                if dur > 20 {
                    let res = {
                        let mob_extra = world.mob_extra.entry(mob_eid).or_default();
                        let res = combine_potion_effect_ex(
                            &mut mob_extra.effects,
                            eff_id,
                            amp,
                            dur,
                            ambient,
                            show_particles,
                        );
                        if eff_id == 22 {
                            let abs = 4.0 * f32::from(res.amplifier.saturating_add(1));
                            mob_extra.absorption_amount = mob_extra.absorption_amount.max(abs);
                        }
                        res
                    };
                    broadcast_dim(
                        players,
                        proj.dimension,
                        &pkt_entity_effect(
                            mob_eid,
                            eff_id as i8,
                            res.amplifier as i8,
                            res.duration,
                            !res.show_particles,
                        ),
                    );
                    if eff_id == 14 {
                        sync_mob_entity_flags(mob_eid, world, players);
                    }
                }
            }
        }
    }
}

/// Read `EnchantmentId::Looting` from `owner_conn_id`'s currently held item (`EntityLivingBase.java:744-750`)
/// so ranged/splash-potion kills benefit from Looting on the player's active hotbar weapon!
#[inline]
pub(super) fn player_held_looting(owner_conn_id: u64, players: &HashMap<u64, ConnectedPlayer>) -> u8 {
    if owner_conn_id == 0 {
        return 0;
    }
    players
        .get(&owner_conn_id)
        .and_then(|p| p.held_item())
        .map(|s| applied_enchantment_level(s, EnchantmentId::Looting).clamp(0, 255) as u8)
        .unwrap_or(0)
}

/// Shared vanilla `EntityExpBottle.onImpact`.
#[allow(clippy::too_many_arguments)]
pub(super) fn trigger_exp_bottle_impact(
    proj: &ActiveProjectile,
    hit_pos: BlockPos,
    impact_x: f64,
    impact_y: f64,
    impact_z: f64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    broadcast_effect_near(players, proj.dimension, 2002, hit_pos, 0);
    let xp_amt = 3 + world.rng.next_int(5) as i16 + world.rng.next_int(5) as i16;
    spawn_xp_orb_in_dim(
        proj.dimension,
        impact_x,
        impact_y,
        impact_z,
        xp_amt,
        world,
        players,
        next_entity_id,
    );
}

/// Shared vanilla `EntityEgg.onImpact` (`EntityEgg.java:31-42`):
/// 1/8 chance to hatch 1 baby Chicken (1/32 of that hatches 4 baby Chickens) + egg crack particles.
pub(super) fn trigger_egg_impact(
    proj: &ActiveProjectile,
    impact_x: f64,
    impact_y: f64,
    impact_z: f64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let fx = pkt_particles(
        36, // ITEM_CRACK
        false,
        impact_x as f32,
        impact_y as f32,
        impact_z as f32,
        0.1,
        0.1,
        0.1,
        0.05,
        8,
        &[344, 0],
    );
    broadcast_dim(players, proj.dimension, &fx);
    if world.rng.next_int(8) == 0 {
        let count = if world.rng.next_int(32) == 0 { 4 } else { 1 };
        for _ in 0..count {
            if let Some(chick_eid) = spawn_server_mob_in_dim(
                93, // Chicken
                proj.dimension,
                impact_x,
                impact_y,
                impact_z,
                world,
                players,
                next_entity_id,
            ) {
                if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == chick_eid) {
                    m.is_baby = true;
                    m.growth_ticks = -24000;
                }
                broadcast_dim(players, proj.dimension, &pkt_entity_metadata_age(chick_eid, -1));
            }
        }
    }
}

/// Shared vanilla `EntitySnowball.onImpact` snowball puff particles.
pub(super) fn trigger_snowball_impact(
    proj: &ActiveProjectile,
    impact_x: f64,
    impact_y: f64,
    impact_z: f64,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let fx = pkt_particles(
        31, // SNOWBALL
        false,
        impact_x as f32,
        impact_y as f32,
        impact_z as f32,
        0.1,
        0.1,
        0.1,
        0.05,
        8,
        &[],
    );
    broadcast_dim(players, proj.dimension, &fx);
}
