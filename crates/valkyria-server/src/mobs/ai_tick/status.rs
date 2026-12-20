use super::*;

pub(super) fn tick_timers_and_idle(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    player_targets: &[AiPlayerSnap],
) -> (bool, BlockPos) {
    mob.age_ticks = mob.age_ticks.saturating_add(1);
    mob.hurt_ticks = mob.hurt_ticks.saturating_sub(1);
    mob.attack_cooldown = mob.attack_cooldown.saturating_sub(1);
    mob.panic_ticks = mob.panic_ticks.saturating_sub(1);
    mob.recently_hit_ticks = mob.recently_hit_ticks.saturating_sub(1);
    if mob.in_love_ticks > 0 {
        mob.in_love_ticks -= 1;
        // Vanilla `EntityAnimal.onLivingUpdate` (`EntityAnimal.java:41-43`): periodic love hearts every 10 ticks!
        if mob.in_love_ticks % 10 == 0 {
            broadcast_dim(players, mob.dimension, &pkt_entity_status(mob.entity_id, 18));
        }
        if mob.in_love_ticks == 0
            && let Some(ex) = world.mob_extra.get_mut(&mob.entity_id)
        {
            ex.mating_ticks = 0;
        }
    }
    mob.breed_cooldown = mob.breed_cooldown.saturating_sub(1);
    mob.path_recalc_ticks = mob.path_recalc_ticks.saturating_sub(1);
    if mob.mob_type == MOB_ID_PIG {
        mob.boost_ticks = mob.boost_ticks.saturating_sub(1);
    }
    // Vanilla `EntityLivingBase.onUpdate` (`EntityLivingBase.java:1235-1245`): DW 9 stuck arrow decay every `20 * (30 - count)` ticks!
    let mob_arrow_sync = if let Some(ex) = world.mob_extra.get_mut(&mob.entity_id)
        && ex.arrow_count > 0
    {
        if ex.arrow_hit_timer <= 0 {
            ex.arrow_hit_timer = 20 * (30 - i32::from(ex.arrow_count));
        }
        ex.arrow_hit_timer -= 1;
        if ex.arrow_hit_timer <= 0 {
            ex.arrow_count = ex.arrow_count.saturating_sub(1);
            Some(ex.arrow_count)
        } else {
            None
        }
    } else {
        None
    };
    if let Some(new_ac) = mob_arrow_sync {
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_metadata_byte(mob.entity_id, 9, new_ac),
        );
    }

    // Track `idle_ticks` (`EntityLiving.entityAge`, `EntityMob.java:22-28`):
    // reset to 0 when any live NON-SPECTATOR player in same dim is within 32 blocks (`d2 < 1024.0`),
    // and add +2 extra `idle_ticks` for hostile `EntityMob` in brightness > 0.5F!
    let player_within_32 = player_targets.iter().any(|p| {
        p.dim == mob.dimension
            && !p.is_dead
            && p.gamemode != 3
            && (p.x - mob.x).powi(2) + (p.y - mob.y).powi(2) + (p.z - mob.z).powi(2) < 1024.0
    });
    let mob_pos = BlockPos::new(mob.x.floor() as i32, mob.y.floor() as i32, mob.z.floor() as i32);
    let hostile_bright =
        mob_spec(mob.mob_type).is_some_and(|s| s.hostile) && mob_brightness_at(world, mob.dimension, mob_pos) > 0.5;
    {
        let extra = world.mob_extra.entry(mob.entity_id).or_default();
        if player_within_32 {
            extra.idle_ticks = 0;
        } else {
            let inc = if hostile_bright { 3 } else { 1 };
            extra.idle_ticks = extra.idle_ticks.saturating_add(inc);
        }
    }

    (player_within_32, mob_pos)
}

/// Poison is non-lethal at one HP. Wither may kill the affected mob.
pub(super) fn tick_potions(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    pending: &mut Pending,
) -> StatusEffects {
    let mut smult = 1.0f64;
    let mut dmult = 1.0f32;
    let mut dbonus = 0.0f32;
    let mut fire_res = false;
    let mut water_br = false;
    let max_hp = effective_mob_max_hp(mob, world.mob_extra.get(&mob.entity_id));
    let mut poison_hit = false;
    let mut wither_hit = false;
    if let Some(extra) = world.mob_extra.get_mut(&mob.entity_id)
        && !extra.effects.is_empty()
    {
        let mut expired = Vec::new();
        let mut regen_heal = 0.0f32;
        let mut instant_heal = 0.0f32;
        let mut instant_harm = 0.0f32;
        let is_undead_mob = matches!(mob.mob_type, 51 | 54 | 57 | 64);
        for (&eff_id, eff) in extra.effects.iter_mut() {
            let amp = eff.amplifier;
            match eff_id {
                1 => smult *= 1.0 + 0.2 * f64::from(amp.saturating_add(1)),
                2 => smult *= (1.0 - 0.15 * f64::from(amp.saturating_add(1))).max(0.0),
                5 => dmult *= 1.0 + 1.3 * f32::from(amp.saturating_add(1)),
                6 => {
                    if is_undead_mob {
                        instant_harm += (6i32.wrapping_shl(u32::from(amp & 31))).max(0) as f32;
                    } else {
                        instant_heal += (4i32.wrapping_shl(u32::from(amp & 31))).max(0) as f32;
                    }
                }
                7 => {
                    if is_undead_mob {
                        instant_heal += (4i32.wrapping_shl(u32::from(amp & 31))).max(0) as f32;
                    } else {
                        instant_harm += (6i32.wrapping_shl(u32::from(amp & 31))).max(0) as f32;
                    }
                }
                18 => dbonus -= 0.5 * f32::from(amp.saturating_add(1)),
                12 => fire_res = true,
                13 => water_br = true,
                10 => {
                    let k = 50i32.wrapping_shr(u32::from(amp & 31));
                    if k <= 0 || eff.duration % k == 0 {
                        regen_heal += 1.0;
                    }
                }
                19 => {
                    let k = 25i32.wrapping_shr(u32::from(amp & 31));
                    if k <= 0 || eff.duration % k == 0 {
                        poison_hit = true;
                    }
                }
                20 => {
                    let k = 40i32.wrapping_shr(u32::from(amp & 31));
                    if k <= 0 || eff.duration % k == 0 {
                        wither_hit = true;
                    }
                }
                _ => {}
            }
            eff.duration -= 1;
            if eff.duration <= 0 {
                expired.push(eff_id);
            }
        }
        if instant_heal > 0.0 {
            regen_heal += instant_heal;
        }
        if instant_harm > 0.0 {
            pending
                .mob_env_damage
                .push((mob.entity_id, instant_harm, DamageSourceKind::Magic));
        }
        let mut expired_invis = false;
        let mut expired_hb = false;
        for eid_rm in expired {
            extra.effects.remove(&eid_rm);
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_remove_entity_effect(mob.entity_id, eid_rm as i8),
            );
            if eid_rm == 14 {
                expired_invis = true;
            } else if eid_rm == 21 {
                expired_hb = true;
            } else if eid_rm == 22 {
                extra.absorption_amount = 0.0;
            }
        }
        if expired_hb {
            let new_max = effective_mob_max_hp(mob, Some(extra));
            if mob.hp > new_max {
                mob.hp = new_max;
                broadcast_dim(
                    players,
                    mob.dimension,
                    &pkt_entity_metadata_health(mob.entity_id, mob.hp),
                );
                if mob.mob_type == 95 {
                    broadcast_dim(players, mob.dimension, &pkt_md_float(mob.entity_id, 18, mob.hp));
                }
            }
        }
        if expired_invis {
            let new_flags = compute_mob_entity_flags(mob, Some(extra));
            extra.entity_flags_synced = new_flags;
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_metadata_flags(mob.entity_id, new_flags),
            );
        }
        if regen_heal > 0.0 && mob.hp > 0.0 && mob.hp < max_hp {
            mob.hp = (mob.hp + regen_heal).min(max_hp);
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_metadata_health(mob.entity_id, mob.hp),
            );
            if mob.mob_type == 95 {
                broadcast_dim(players, mob.dimension, &pkt_md_float(mob.entity_id, 18, mob.hp));
            }
        }
    }
    if poison_hit && mob.hp > 1.0 {
        // Exact vanilla `Potion.java:147-149`: Poison deals full `1.0F` Magic damage whenever `hp > 1.0F`!
        pending
            .mob_env_damage
            .push((mob.entity_id, 1.0, DamageSourceKind::Magic));
    }
    if wither_hit {
        pending
            .mob_env_damage
            .push((mob.entity_id, 1.0, DamageSourceKind::DrownOrSuffocation));
    }
    StatusEffects {
        speed: smult,
        damage_multiplier: dmult,
        damage_bonus: dbonus,
        fire_resistance: fire_res,
        water_breathing: water_br,
    }
}

pub(super) fn tick_fire_and_sync_flags(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    pending: &mut Pending,
    fire_immune: bool,
) {
    // Tick mob fire damage (completely immune for fire-immune mobs!) & sync `S1C` index 0 flags (`0x01 | 0x20`)
    // WITHOUT clobbering Invisibility (`0x20`)!
    if fire_immune {
        mob.fire_ticks = 0;
    }
    if mob.fire_ticks > 0 {
        if mob.fire_ticks % 20 == 0 {
            pending
                .mob_env_damage
                .push((mob.entity_id, 1.0, DamageSourceKind::OnFire));
        }
        mob.fire_ticks -= 1;
    }
    {
        let cur_flags = compute_mob_entity_flags(mob, world.mob_extra.get(&mob.entity_id));
        let prev_synced = world
            .mob_extra
            .get(&mob.entity_id)
            .map(|e| e.entity_flags_synced)
            .unwrap_or(if mob.burning_synced { 0x01 } else { 0x00 });
        if cur_flags != prev_synced || mob.burning_synced != (mob.fire_ticks > 0) {
            mob.burning_synced = mob.fire_ticks > 0;
            world.mob_extra.entry(mob.entity_id).or_default().entity_flags_synced = cur_flags;
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_metadata_flags(mob.entity_id, cur_flags),
            );
        }
    }
}
