use super::*;

pub(super) fn tick_lightning(world: &mut ServerWorld, players: &mut Players, next_entity_id: &mut i32) {
    // 0. Process pending tick-2 lightning strikes (`EntityLightningBolt.java:69-83`).
    if !world.pending_lightning_bolts.is_empty() {
        let bolts = std::mem::take(&mut world.pending_lightning_bolts);
        for (dim, lx, ly, lz) in bolts {
            apply_lightning_entity_strike_in_dim(dim, lx, ly, lz, world, players, next_entity_id);
        }
    }

    // 0a. Vanilla Thunderstorm Lightning (`WorldServer.java:291-293`):
    // 1/100,000 per loaded chunk near Overworld players -> S2C thunderbolt, fire, 5 dmg,
    // Charged Creepers (`DW 17 = 1`), Pig -> PigZombie (`57`), Villager -> Witch (`66`)!
    if world.weather == WeatherKind::Thunder && !players.is_empty() {
        let ow_chunks: Vec<(i32, i32)> = {
            let mut seen = HashSet::new();
            for p in players.values() {
                if p.dimension == 0 && !p.is_dead {
                    let pcx = (p.x.floor() as i32) >> 4;
                    let pcz = (p.z.floor() as i32) >> 4;
                    for dcx in -7..=7 {
                        for dcz in -7..=7 {
                            if world.chunks.contains_key(&(pcx + dcx, pcz + dcz)) {
                                seen.insert((pcx + dcx, pcz + dcz));
                            }
                        }
                    }
                }
            }
            seen.into_iter().collect()
        };
        let mut strikes: Vec<(f64, f64, f64)> = Vec::new();
        for (cx, cz) in ow_chunks {
            if world.rng.next_int(100_000) == 0 {
                let lx = world.rng.next_int(16) as i32;
                let lz = world.rng.next_int(16) as i32;
                let bx = (cx << 4) + lx;
                let bz = (cz << 4) + lz;
                let by = world
                    .chunks
                    .get(&(cx, cz))
                    .map(|c| c.highest_non_air_y(lx as usize, lz as usize) + 1)
                    .unwrap_or(64)
                    .clamp(1, 254);
                strikes.push((f64::from(bx) + 0.5, f64::from(by), f64::from(bz) + 0.5));
            }
        }
        for (lx, ly, lz) in strikes {
            spawn_lightning_bolt_in_dim(0, lx, ly, lz, world, players, next_entity_id);
        }
    }
}

pub(super) fn despawn_distant_mobs(world: &mut ServerWorld, players: &mut Players) {
    // 0b. Exact vanilla per-tick `EntityLiving.despawnEntity()` (`EntityLiving.java:396-424`,
    //     `EntityWolf.java:417`, `EntityOcelot.java:81`, `EntityZombie.java:491`, `EntityEndermite.java:104`):
    //     runs EVERY tick (not every 40 ticks!) so >128 instant despawn and 1/800 random despawn match 1.8.9!
    if players.is_empty() {
        return;
    }
    let mut single_p = [(0i32, 0.0f64, 0.0f64, 0.0f64); 1];
    let mut multi_p: Vec<(i32, f64, f64, f64)> = Vec::new();
    let non_spec_players: &[(i32, f64, f64, f64)] = if players.len() == 1 {
        if let Some(p) = players.values().next()
            && !p.is_dead
            && p.gamemode != 3
        {
            single_p[0] = (p.dimension, p.x, p.y, p.z);
            &single_p
        } else {
            &[]
        }
    } else {
        multi_p.extend(
            players
                .values()
                .filter(|p| !p.is_dead && p.gamemode != 3)
                .map(|p| (p.dimension, p.x, p.y, p.z)),
        );
        &multi_p
    };
    if non_spec_players.is_empty() {
        return;
    }

    let mut ridden_mounts: Vec<i32> = Vec::new();
    for e in world.mob_extra.values() {
        if let Some(mid) = e.riding_mob_id {
            ridden_mounts.push(mid);
        }
    }
    let is_ridden_mount = |eid: i32| !ridden_mounts.is_empty() && ridden_mounts.contains(&eid);

    let mut despawned_by_dim: Option<HashMap<i32, Vec<i32>>> = None;
    let mut write_idx = 0usize;
    let total = world.mobs.len();
    for read_idx in 0..total {
        let (mob_eid, mob_dim, mob_x, mob_y, mob_z, mob_type, mob_age, mob_persistent_or_named, mob_flags_cannot) = {
            let m = &world.mobs[read_idx];
            let p_or_n = m.persistent || m.custom_name.is_some();
            (
                m.entity_id,
                m.dimension,
                m.x,
                m.y,
                m.z,
                m.mob_type,
                m.age_ticks,
                p_or_n,
                p_or_n
                    || m.tamed
                    || m.leashed_to_player.is_some()
                    || m.leashed_to_fence.is_some()
                    || m.rider_conn_id.is_some(),
            )
        };
        let mut min_dist_sq = f64::INFINITY;
        for &(dim, px, py, pz) in non_spec_players {
            if dim == mob_dim {
                let dx = px - mob_x;
                let dy = py - mob_y;
                let dz = pz - mob_z;
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 < min_dist_sq {
                    min_dist_sq = d2;
                }
            }
        }
        let ex_ref = world.mob_extra.get(&mob_eid);
        let converting_zv = ex_ref.is_some_and(|e| e.conversion_ticks > 0);
        let wolf_or_ocelot_grace = matches!(mob_type, 95 | 98) && mob_age <= 2400;
        let ridden = is_ridden_mount(mob_eid);
        let is_unridden_jockey_chicken =
            mob_type == MOB_ID_CHICKEN && ex_ref.is_some_and(|e| e.is_chicken_jockey) && !ridden;
        let cannot_despawn = mob_flags_cannot
            || converting_zv
            || wolf_or_ocelot_grace
            || ex_ref.is_some_and(|e| e.is_elder)
            || (matches!(mob_type, 63 | 64 | 90..=93 | 96 | 97 | 99 | 100 | 101 | 120)
                && !is_unridden_jockey_chicken)
            || ridden;
        let endermite_expired = mob_type == 67 && !mob_persistent_or_named && mob_age >= 2400;
        let idle_ticks = ex_ref.map_or(0, |e| e.idle_ticks);
        // EntityLiving short-circuits the despawn roll until after 600
        // idle ticks. Earlier draws also perturb subsequent AI decisions.
        let rng_u32 = if !mob_persistent_or_named && idle_ticks > 600 && min_dist_sq.is_finite() {
            world.rng.next_int(800)
        } else {
            1
        };
        if endermite_expired
            || (min_dist_sq.is_finite() && should_despawn(min_dist_sq, cannot_despawn, idle_ticks, rng_u32))
        {
            world.mob_extra.remove(&mob_eid);
            despawned_by_dim
                .get_or_insert_with(HashMap::new)
                .entry(mob_dim)
                .or_default()
                .push(mob_eid);
        } else {
            if write_idx != read_idx {
                world.mobs.swap(write_idx, read_idx);
            }
            write_idx += 1;
        }
    }
    if write_idx < total {
        world.mobs.truncate(write_idx);
    }
    if let Some(map) = despawned_by_dim {
        for (dim, ids) in map {
            broadcast_dim(players, dim, &pkt_destroy_entities(&ids));
        }
    }
}

pub(crate) fn snapshot_players(players: &Players) -> Vec<AiPlayerSnap> {
    players
        .values()
        .map(|p| AiPlayerSnap {
            conn_id: p.conn_id,
            entity_id: p.entity_id,
            dim: p.dimension,
            x: p.x,
            y: p.y,
            z: p.z,
            eye_height: p.eye_height(),
            yaw: p.yaw,
            pitch: p.pitch,
            on_ground: p.on_ground,
            sneaking: p.is_sneaking,
            riding_entity_id: p.riding_entity_id,
            gamemode: p.gamemode,
            is_dead: p.is_dead,
            wearing_pumpkin: p.inventory[5].as_ref().is_some_and(|s| s.item_id == 86),
            held_item_id: p.held_item().map(|s| s.item_id),
            health: p.health,
            has_slowness: p.effects.contains_key(&2),
            has_poison: p.effects.contains_key(&19),
            has_weakness: p.effects.contains_key(&18),
            is_invisible: p.effects.contains_key(&14),
            armor_visibility: (5..=8usize).filter(|&si| p.inventory[si].is_some()).count() as f64 / 4.0,
            trading_villager_eid: match p.open_window.as_ref().map(|w| &w.kind) {
                Some(OpenContainerKind::Villager { entity_id, .. }) => Some(*entity_id),
                _ => None,
            },
        })
        .collect()
}

pub(super) fn snapshot_living_mobs(world: &ServerWorld, active: &[ServerMob]) -> Vec<AiMobSnap> {
    // Full snapshot of living mobs for 1-to-1 mob-vs-mob AI (`HurtByTarget`, Zombie->Villager, AvoidEntity, FollowParent, Mate, Golems).
    let mut snaps = Vec::with_capacity(active.len());
    for m in active {
        if m.hp <= 0.0 || m.dragon_death_ticks != 0 {
            continue;
        }
        let extra = world.mob_extra.get(&m.entity_id);
        if extra.is_some_and(|e| e.death_ticks > 0) {
            continue;
        }
        let (slime_sz, is_wither, is_elder) = extra
            .map(|e| (e.slime_size.max(1), e.is_wither_skeleton, e.is_elder))
            .unwrap_or((1, false, false));
        let hostile = mob_spec(m.mob_type).is_some_and(|s| s.hostile);
        // Exact vanilla `IMob` interface (`EntityMob` subclasses + Slime/MagmaCube/Ghast/Shulker/Guardian/Bosses):
        // includes Enderman (58) & Zombie Pigman (57) so Iron Golems & Snow Golems target them!
        let is_imob = matches!(m.mob_type, 50..=64 | 66..=68);
        let width = mob_hitbox_size_for_mob(m.mob_type, m.is_baby, extra).0;
        snaps.push(AiMobSnap {
            entity_id: m.entity_id,
            mob_type: m.mob_type,
            dim: m.dimension,
            x: m.x,
            y: m.y,
            z: m.z,
            eye_h: mob_eye_height_ex(m.mob_type, m.is_baby, slime_sz, is_wither, is_elder),
            width,
            hostile,
            is_imob,
            is_baby: m.is_baby,
            in_love: m.in_love_ticks > 0,
            sitting: m.sitting,
            tamed: m.tamed,
            owner_conn_id: m.owner_conn_id,
        });
    }
    snaps
}

pub(super) fn apply_contact_pushes(world: &ServerWorld, active: &mut [ServerMob], player_targets: &[AiPlayerSnap]) {
    // Vanilla `Entity.applyEntityCollision`: soft horizontal pushing between overlapping living mobs
    // and between living mobs and non-spectator, non-riding players (applied before wall-aware physics!).
    // Precompute `(pushable, w, h)` once in O(N) instead of O(N^2) `mob_extra` HashMap lookups!
    let n = active.len();
    let mut push_meta: Vec<(bool, f64, f64)> = Vec::with_capacity(n);
    for m in active.iter() {
        let extra = world.mob_extra.get(&m.entity_id);
        let alive_pushable = m.hp > 0.0
            && m.dragon_death_ticks == 0
            && !matches!(m.mob_type, 56 | 63 | 64 | 65)
            && !extra.is_some_and(|e| e.death_ticks > 0);
        let (w, h) = if alive_pushable {
            mob_hitbox_size_for_mob(m.mob_type, m.is_baby, extra)
        } else {
            (0.0, 0.0)
        };
        push_meta.push((alive_pushable, w, h));
    }

    for i in 0..n {
        let (ok_i, wi, hi) = push_meta[i];
        if !ok_i {
            continue;
        }
        let dim_i = active[i].dimension;
        let xi = active[i].x;
        let yi = active[i].y;
        let zi = active[i].z;
        for j in (i + 1)..n {
            let (ok_j, wj, hj) = push_meta[j];
            if !ok_j || active[j].dimension != dim_i {
                continue;
            }
            let w_sum = (wi + wj) * 0.5 + 0.2;
            let dx = active[j].x - xi;
            if dx.abs() >= w_sum {
                continue;
            }
            let dz = active[j].z - zi;
            if dz.abs() >= w_sum {
                continue;
            }
            let yj = active[j].y;
            if yi < yj + hj && yj < yi + hi {
                // Exact vanilla `Entity.applyEntityCollision` (`Entity.java:925-947`): `abs_max(dx, dz)` push!
                let mut d = dx.abs().max(dz.abs());
                if d >= 0.009999999776482582 {
                    d = d.sqrt();
                    let inv = (1.0 / d).min(1.0);
                    let px = (dx / d) * inv * 0.05000000074505806;
                    let pz = (dz / d) * inv * 0.05000000074505806;
                    if active[i].rider_conn_id.is_none() {
                        active[i].vx -= px;
                        active[i].vz -= pz;
                    }
                    if active[j].rider_conn_id.is_none() {
                        active[j].vx += px;
                        active[j].vz += pz;
                    }
                }
            }
        }
    }

    for (m, &(ok, mw, mh)) in active.iter_mut().zip(&push_meta) {
        if !ok {
            continue;
        }
        let w_sum = mw * 0.5 + 0.3 + 0.2;
        for tp in player_targets {
            if tp.is_dead
                || tp.gamemode == 3
                || tp.dim != m.dimension
                || tp.riding_entity_id.is_some()
                || m.rider_conn_id == Some(tp.conn_id)
            {
                continue;
            }
            let dx = tp.x - m.x;
            let dz = tp.z - m.z;
            let y_overlap = m.y < tp.y + 1.8 && tp.y < m.y + mh;
            if dx.abs() < w_sum && dz.abs() < w_sum && y_overlap {
                let mut d = dx.abs().max(dz.abs());
                if d >= 0.009999999776482582 {
                    d = d.sqrt();
                    let inv = (1.0 / d).min(1.0);
                    let px = (dx / d) * inv * 0.05000000074505806;
                    let pz = (dz / d) * inv * 0.05000000074505806;
                    if m.rider_conn_id.is_none() {
                        m.vx -= px;
                        m.vz -= pz;
                    }
                }
            }
        }
    }
}
