use super::*;

pub(super) fn tick_breeding(world: &mut ServerWorld, active: &mut [ServerMob], pending: &mut Pending) {
    // Keep an established pair together throughout the 60-tick courtship.
    // The three-block distance is checked only when the child is due.
    let mut currently_mating = HashSet::new();
    for i in 0..active.len() {
        let m_i = &active[i];
        if m_i.is_baby
            || m_i.hp <= 0.0
            || m_i.in_love_ticks == 0
            || m_i.sitting
            || (matches!(m_i.mob_type, 95 | 98) && !m_i.tamed)
            || (m_i.mob_type == 100
                && (!m_i.tamed
                    || matches!(m_i.cat_type, 2 | 3 | 4)
                    || m_i.rider_conn_id.is_some()
                    || m_i.hp < effective_mob_max_hp(m_i, world.mob_extra.get(&m_i.entity_id))))
            || currently_mating.contains(&m_i.entity_id)
        {
            continue;
        }
        let eid_i = m_i.entity_id;
        let old_partner = world.mob_extra.get(&eid_i).and_then(|e| e.mate_id);
        let mut nearest = None;
        let mut best = f64::INFINITY;
        for (j, m_j) in active.iter().enumerate().skip(i + 1) {
            if m_j.mob_type != m_i.mob_type
                || m_j.dimension != m_i.dimension
                || m_j.is_baby
                || m_j.hp <= 0.0
                || m_j.in_love_ticks == 0
                || m_j.sitting
                || (matches!(m_j.mob_type, 95 | 98) && !m_j.tamed)
                || (m_j.mob_type == 100
                    && (!m_j.tamed
                        || matches!(m_j.cat_type, 2 | 3 | 4)
                        || m_j.rider_conn_id.is_some()
                        || m_j.hp < effective_mob_max_hp(m_j, world.mob_extra.get(&m_j.entity_id))))
                || currently_mating.contains(&m_j.entity_id)
            {
                continue;
            }
            // Vanilla `EntityHorse.canMateWith`: Horse+Horse, Donkey+Donkey, or Horse+Donkey only!
            if m_i.mob_type == 100 {
                let (t1, t2) = (m_i.cat_type, m_j.cat_type);
                if !(t1 == t2 || (t1 == 0 && t2 == 1) || (t1 == 1 && t2 == 0)) {
                    continue;
                }
            }
            let dx = m_j.x - m_i.x;
            let dy = m_j.y - m_i.y;
            let dz = m_j.z - m_i.z;
            let distance = dx * dx + dy * dy + dz * dz;
            if old_partner == Some(m_j.entity_id) {
                nearest = Some((j, distance));
                break;
            }
            if distance < best && in_mate_search_box(m_i, m_j.x, m_j.y, m_j.z) {
                best = distance;
                nearest = Some((j, distance));
            }
        }
        let Some((j, distance)) = nearest else { continue };
        let eid_j = active[j].entity_id;
        currently_mating.insert(eid_i);
        currently_mating.insert(eid_j);
        let ticks = {
            let extra = world.mob_extra.entry(eid_i).or_default();
            if old_partner.is_some_and(|id| id != eid_j) {
                extra.mating_ticks = 0;
            }
            extra.mating_ticks.saturating_add(1)
        };
        for (id, partner) in [(eid_i, eid_j), (eid_j, eid_i)] {
            let extra = world.mob_extra.entry(id).or_default();
            extra.mating_ticks = if ticks < 60 { ticks } else { 0 };
            extra.mate_id = (ticks < 60).then_some(partner);
        }
        if ticks < 60 || distance >= 9.0 {
            continue;
        }
        let mid_x = (active[i].x + active[j].x) * 0.5;
        let mid_y = active[i].y.max(active[j].y);
        let mid_z = (active[i].z + active[j].z) * 0.5;
        let mtype = active[i].mob_type;
        let dimension = active[i].dimension;
        let scolor = if mtype == MOB_ID_SHEEP {
            mix_sheep_wool_color(active[i].sheep_color, active[j].sheep_color, &mut world.rng)
        } else {
            active[i].sheep_color
        };
        // Vanilla `EntityHorse.createChild` (`EntityHorse.java:1133-1140`):
        // Horse+Horse -> Horse(0), Donkey+Donkey -> Donkey(1), Horse+Donkey -> Mule(2), and bred foals spawn UNTAMED!
        let cat_skin = if mtype == 100 {
            let (t1, t2) = (active[i].cat_type, active[j].cat_type);
            if t1 == t2 {
                t1
            } else if (t1 == 0 && t2 == 1) || (t1 == 1 && t2 == 0) {
                2
            } else {
                0
            }
        } else if active[i].cat_type != 0 {
            active[i].cat_type
        } else {
            active[j].cat_type
        };
        let (tamed, owner_conn, owner_uuid) = if mtype == 100 {
            (false, None, None)
        } else {
            (
                active[i].tamed || active[j].tamed,
                active[i].owner_conn_id.or(active[j].owner_conn_id),
                active[i].owner_uuid.clone().or_else(|| active[j].owner_uuid.clone()),
            )
        };
        let rtype = if mtype == 101 {
            if world.rng.next_boolean() {
                active[i].rabbit_type
            } else {
                active[j].rabbit_type
            }
        } else {
            0
        };
        active[i].in_love_ticks = 0;
        active[i].breed_cooldown = 6000;
        active[j].in_love_ticks = 0;
        active[j].breed_cooldown = 6000;
        pending.babies.push((
            mtype, dimension, mid_x, mid_y, mid_z, scolor, cat_skin, rtype, tamed, owner_conn, owner_uuid,
        ));
    }
    for m in active.iter() {
        if !currently_mating.contains(&m.entity_id)
            && let Some(e) = world.mob_extra.get_mut(&m.entity_id)
        {
            e.mating_ticks = 0;
            e.mate_id = None;
        }
    }
}

pub(super) fn tick_chicken(world: &mut ServerWorld, players: &mut Players, mob: &mut ServerMob, pending: &mut Pending) {
    // Chicken (93): adult non-jockey egg laying (`6000..12000` ticks, `EntityChicken.java:76-84`)!
    if mob.mob_type == MOB_ID_CHICKEN
        && !mob.is_baby
        && !world.mob_extra.get(&mob.entity_id).is_some_and(|e| e.is_chicken_jockey)
    {
        let lay_egg = {
            let extra = world.mob_extra.entry(mob.entity_id).or_default();
            if extra.chicken_egg_timer <= 0 {
                extra.chicken_egg_timer = 6000 + world.rng.next_int(6000) as i32;
                false
            } else {
                extra.chicken_egg_timer -= 1;
                if extra.chicken_egg_timer <= 0 {
                    extra.chicken_egg_timer = 6000 + world.rng.next_int(6000) as i32;
                    true
                } else {
                    false
                }
            }
        };
        if lay_egg {
            let plop_pitch = 1.0 + (world.rng.next_float() - world.rng.next_float()) * 0.2;
            broadcast_sound_near(
                players,
                mob.dimension,
                "mob.chicken.plop",
                mob.x,
                mob.y,
                mob.z,
                1.0,
                plop_pitch,
            );
            pending
                .item_drops
                .push((mob.dimension, mob.x, mob.y + 0.3, mob.z, ItemStack::new(344, 1, 0)));
        }
    }
}

pub(super) fn tick_horse(world: &mut ServerWorld, players: &mut Players, mob: &mut ServerMob) {
    // Horse (100): natural 1/900 heal (`EntityHorse.java:841-843`), sync saddle/armor/chest + DW 16 rearing/eating/mouth flags + temper/bucking taming while ridden!
    if mob.mob_type == 100 {
        let horse_max_hp = effective_mob_max_hp(mob, world.mob_extra.get(&mob.entity_id));
        if mob.hp > 0.0 && mob.hp < horse_max_hp && world.rng.next_int(900) == 0 {
            mob.hp = (mob.hp + 1.0).min(horse_max_hp);
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_metadata_health(mob.entity_id, mob.hp),
            );
        }
        let horse_type = mob.cat_type.min(4);
        let mut anim_dw16_changed = false;
        {
            let extra = world.mob_extra.entry(mob.entity_id).or_default();
            if extra.horse_rearing_ticks > 0 {
                extra.horse_rearing_ticks -= 1;
                if extra.horse_rearing_ticks == 0 {
                    anim_dw16_changed = true;
                }
            }
            if extra.horse_mouth_ticks > 0 {
                extra.horse_mouth_ticks -= 1;
                if extra.horse_mouth_ticks == 0 {
                    anim_dw16_changed = true;
                }
            }
            if extra.horse_eating_ticks > 0 {
                extra.horse_eating_ticks -= 1;
                if extra.horse_eating_ticks == 0 {
                    anim_dw16_changed = true;
                }
            }
        }
        // Random grass grazing (`EntityHorse.java:781-789`): set `0x20` eating haystack for 50 ticks!
        if mob.rider_conn_id.is_none()
            && world
                .mob_extra
                .get(&mob.entity_id)
                .is_none_or(|e| e.horse_eating_ticks == 0 && e.horse_rearing_ticks == 0)
            && world.rng.next_int(300) == 0
        {
            let below = BlockPos::new(mob.x.floor() as i32, mob.y.floor() as i32 - 1, mob.z.floor() as i32);
            if (world.get_block_in_dim(mob.dimension, below) >> 4) == 2 {
                world.mob_extra.entry(mob.entity_id).or_default().horse_eating_ticks = 50;
                anim_dw16_changed = true;
            }
        }
        if anim_dw16_changed {
            let flags = horse_dw16_flags(mob, world);
            broadcast_dim(players, mob.dimension, &pkt_md_int(mob.entity_id, 16, flags));
        }
        if let Some(inv) = world.horse_inventories.get(&mob.entity_id) {
            let has_saddle = inv.first().and_then(|s| s.as_ref()).is_some_and(|s| s.item_id == 329);
            let armor_idx = if horse_type == 0 {
                match inv.get(1).and_then(|s| s.as_ref()).map(|s| s.item_id) {
                    Some(417) => 1, // Iron Horse Armor
                    Some(418) => 2, // Gold Horse Armor
                    Some(419) => 3, // Diamond Horse Armor
                    _ => 0,
                }
            } else {
                0
            };
            let (changed, variant) = {
                let extra = world.mob_extra.entry(mob.entity_id).or_default();
                let ch = mob.saddled != has_saddle || extra.horse_armor != armor_idx;
                mob.saddled = has_saddle;
                extra.horse_armor = armor_idx;
                (ch, extra.horse_variant)
            };
            if changed {
                let flags = horse_dw16_flags(mob, world);
                broadcast_dim(
                    players,
                    mob.dimension,
                    &pkt_md_horse(
                        mob.entity_id,
                        flags,
                        horse_type,
                        variant,
                        mob.owner_uuid.as_deref(),
                        armor_idx,
                    ),
                );
            }
        }
        if !mob.tamed
            && let Some(rcid) = mob.rider_conn_id
            && mob.age_ticks.is_multiple_of(50)
        {
            let (temper, variant, armor_idx) = {
                let extra = world.mob_extra.entry(mob.entity_id).or_default();
                (extra.horse_temper, extra.horse_variant, extra.horse_armor)
            };
            if (world.rng.next_int(100) as i32) < temper {
                let owner_uuid = players.get(&rcid).map(|p| p.uuid_str.clone());
                mob.tamed = true;
                mob.owner_conn_id = Some(rcid);
                mob.owner_uuid = owner_uuid.clone();
                let flags = horse_dw16_flags(mob, world);
                broadcast_dim(
                    players,
                    mob.dimension,
                    &pkt_md_horse(
                        mob.entity_id,
                        flags,
                        horse_type,
                        variant,
                        owner_uuid.as_deref(),
                        armor_idx,
                    ),
                );
                broadcast_dim(players, mob.dimension, &pkt_entity_status(mob.entity_id, 7));
            } else {
                {
                    let extra = world.mob_extra.entry(mob.entity_id).or_default();
                    extra.horse_temper = (temper + 5).min(100);
                    extra.horse_rearing_ticks = 20;
                    extra.horse_eating_ticks = 0;
                }
                mob.rider_conn_id = None;
                if let Some(rp) = players.get_mut(&rcid)
                    && rp.riding_entity_id == Some(mob.entity_id)
                {
                    rp.riding_entity_id = None;
                    let rp_entity_id = rp.entity_id;
                    broadcast_dim(players, mob.dimension, &pkt_entity_attach(rp_entity_id, -1, false));
                }
                let flags = horse_dw16_flags(mob, world);
                broadcast_dim(players, mob.dimension, &pkt_md_int(mob.entity_id, 16, flags));
                broadcast_dim(players, mob.dimension, &pkt_entity_status(mob.entity_id, 6));
                if !matches!(mob.cat_type, 3 | 4) {
                    let angry_snd = if matches!(mob.cat_type, 1 | 2) {
                        "mob.horse.donkey.angry"
                    } else {
                        "mob.horse.angry"
                    };
                    let apitch = mob_sound_pitch(100, mob.is_baby, &mut world.rng);
                    broadcast_sound_near(players, mob.dimension, angry_snd, mob.x, mob.y, mob.z, 0.8, apitch);
                }
            }
        }
    }
}

pub(super) fn tick_growth(players: &mut Players, mob: &mut ServerMob) {
    // Baby growth timer (-24000 -> 0); Baby Zombies (`54`) & PigZombies (`57`) NEVER grow up in vanilla 1.8.9!
    if mob.is_baby && !matches!(mob.mob_type, MOB_ID_ZOMBIE | 57) {
        mob.growth_ticks += 1;
        if mob.growth_ticks >= 0 {
            mob.is_baby = false;
            broadcast_dim(players, mob.dimension, &pkt_entity_metadata_age(mob.entity_id, 0));
        }
    }
}
