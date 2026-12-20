use super::*;

pub(super) fn tick_witch_drinking(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    player_targets: &[AiPlayerSnap],
    mut eff_speed_mult: f64,
    has_fire_res: bool,
    has_water_breathing: bool,
) -> f64 {
    // Tick Witch self-potion drinking (`EntityWitch.java:86-140`, `DW 21`, `S04` slot 0, `-0.25` speed -> 0.0)!
    if mob.mob_type == 66 {
        let drink_rem = world
            .mob_extra
            .get(&mob.entity_id)
            .map(|e| e.witch_drink_ticks)
            .unwrap_or(0);
        if drink_rem > 0 {
            // Vanilla `EntityWitch`: `-0.25` additive modifier on `0.25` base movementSpeed = completely stationary!
            eff_speed_mult = 0.0;
            let next_d = drink_rem - 1;
            let pot_dmg = {
                let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                mob_extra.witch_drink_ticks = next_d;
                mob_extra.witch_drink_potion
            };
            if next_d == 0 {
                {
                    let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                    mob_extra.witch_drink_potion = 0;
                    mob_extra.equipment[0] = None;
                    match pot_dmg {
                        8237 => {
                            combine_potion_effect(&mut mob_extra.effects, 13, 0, 3600);
                        } // Water Breathing
                        16307 => {
                            combine_potion_effect(&mut mob_extra.effects, 12, 0, 3600);
                        } // Fire Resistance
                        16274 => {
                            combine_potion_effect(&mut mob_extra.effects, 1, 0, 3600);
                        } // Swiftness
                        _ => {}
                    }
                }
                if pot_dmg == 16341 && mob.hp > 0.0 {
                    mob.hp = (mob.hp + 4.0).min(26.0);
                    broadcast_dim(
                        players,
                        mob.dimension,
                        &pkt_entity_metadata_health(mob.entity_id, mob.hp),
                    );
                }
                broadcast_dim(players, mob.dimension, &pkt_entity_metadata_byte(mob.entity_id, 21, 0));
                broadcast_dim(players, mob.dimension, &pkt_entity_equipment(mob.entity_id, 0, None));
            }
        } else {
            // Vanilla `EntityWitch.java:105`: `isInsideOfMaterial(Material.water)` checks EYES, not feet!
            let eyes_in_water =
                is_eye_in_water_in_dim(mob.dimension, mob.x, mob.y + mob_eye_height(66, false, 1), mob.z, world);
            let has_speed = world
                .mob_extra
                .get(&mob.entity_id)
                .is_some_and(|e| e.effects.contains_key(&1));
            let has_target_far = world
                .mob_ai
                .get(&mob.entity_id)
                .and_then(|a| a.attack_target)
                .is_some_and(|tgt| match tgt {
                    VanillaAiTarget::Player(cid) => player_targets
                        .iter()
                        .find(|p| p.conn_id == cid)
                        .is_some_and(|p| (p.x - mob.x).powi(2) + (p.z - mob.z).powi(2) > 121.0),
                    _ => false,
                });
            // Exact vanilla `EntityWitch.java:105-122`: double 25% Swiftness branch (`43.75%` total)!
            let witch_max_hp = effective_mob_max_hp(mob, world.mob_extra.get(&mob.entity_id));
            let chosen: i16 = if world.rng.next_float() < 0.15 && eyes_in_water && !has_water_breathing {
                8237
            } else if world.rng.next_float() < 0.15 && mob.fire_ticks > 0 && !has_fire_res {
                16307
            } else if world.rng.next_float() < 0.05 && mob.hp < witch_max_hp {
                16341
            } else if world.rng.next_float() < 0.25 && has_target_far && !has_speed {
                16274
            } else if world.rng.next_float() < 0.25 && has_target_far && !has_speed {
                16274
            } else {
                0
            };
            if chosen != 0 {
                let pot_stack = ItemStack::new(373, 1, chosen);
                {
                    let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                    mob_extra.witch_drink_ticks = 32;
                    mob_extra.witch_drink_potion = chosen;
                    mob_extra.equipment[0] = Some(pot_stack.clone());
                }
                broadcast_dim(players, mob.dimension, &pkt_entity_metadata_byte(mob.entity_id, 21, 1));
                broadcast_dim(
                    players,
                    mob.dimension,
                    &pkt_entity_equipment(mob.entity_id, 0, Some(&pot_stack)),
                );
            }
        }
        // Exact vanilla `EntityWitch.onLivingUpdate` (`EntityWitch.java:134-136`): periodic witch magic particles!
        if world.rng.next_float() < 7.5e-4 {
            broadcast_dim(players, mob.dimension, &pkt_entity_status(mob.entity_id, 15));
        }
    }

    eff_speed_mult
}

pub(super) fn tick_elder_guardian(
    world: &mut ServerWorld,
    mob: &mut ServerMob,
    player_targets: &[AiPlayerSnap],
    pending: &mut Pending,
) {
    // Tick Elder Guardian 1200-tick Mining Fatigue III + S2B(10, 0.0) aura (`EntityGuardian.java:340-366`)!
    if mob.mob_type == 68 && world.mob_extra.get(&mob.entity_id).is_some_and(|e| e.is_elder) {
        let trigger_curse = {
            let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
            mob_extra.guardian_curse_ticks = mob_extra.guardian_curse_ticks.saturating_add(1);
            if mob_extra.guardian_curse_ticks >= 1200 {
                mob_extra.guardian_curse_ticks = 0;
                true
            } else {
                false
            }
        };
        if trigger_curse {
            for p in player_targets {
                if p.dim == mob.dimension
                    && !p.is_dead
                    && (p.gamemode == 0 || p.gamemode == 2)
                    && (p.x - mob.x).powi(2) + (p.y - mob.y).powi(2) + (p.z - mob.z).powi(2) < 2500.0
                {
                    pending.elder_curses.push((p.conn_id, mob.dimension));
                }
            }
        }
    }
}

pub(super) fn tick_pig_zombie_anger(world: &mut ServerWorld, players: &mut Players, mob: &mut ServerMob) -> i32 {
    // Zombie Pigman (57): tick down anger timer & play delayed `"mob.zombiepig.zpigangry"` (`EntityPigZombie.java:75-79`)!
    if mob.mob_type == 57 {
        let (anger, play_angry) = {
            let extra = world.mob_extra.entry(mob.entity_id).or_default();
            if extra.pigzombie_anger > 0 {
                extra.pigzombie_anger -= 1;
            }
            let play = if extra.pigzombie_sound_delay > 0 {
                extra.pigzombie_sound_delay -= 1;
                extra.pigzombie_sound_delay == 0
            } else {
                false
            };
            (extra.pigzombie_anger, play)
        };
        if play_angry {
            let pitch = ((world.rng.next_float() - world.rng.next_float()) * 0.2 + 1.0) * 1.8;
            broadcast_sound_near(
                players,
                mob.dimension,
                "mob.zombiepig.zpigangry",
                mob.x,
                mob.y,
                mob.z,
                2.0,
                pitch,
            );
        }
        anger
    } else {
        0
    }
}

pub(super) fn tick_enderman(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    player_targets: &[AiPlayerSnap],
    mob_pos: BlockPos,
    is_day: bool,
    difficulty: u8,
    open_sky: bool,
) {
    // Enderman (58): 5-tick stare lock-on (`EntityEnderman.java:381, 412-426`), close-range `< 4` teleport,
    // `1/100` idle scream clear (`EntityEnderman.java:156-158`), + exact daylight brightness de-aggro/teleport (`160-168`)!
    if mob.mob_type == MOB_ID_ENDERMAN {
        if mob.enderman_screaming && mob.enderman_target.is_none() && world.rng.next_int(100) == 0 {
            mob.enderman_screaming = false;
            broadcast_dim(players, mob.dimension, &pkt_entity_metadata_byte(mob.entity_id, 18, 0));
        }
        if is_day && open_sky && mob.dimension == 0 {
            let bright = mob_brightness_at(world, mob.dimension, mob_pos);
            if bright > 0.5 && world.rng.next_float() * 30.0 < (bright - 0.4) * 2.0 {
                mob.enderman_target = None;
                if let Some(ex) = world.mob_extra.get_mut(&mob.entity_id) {
                    ex.enderman_stare_candidate = None;
                    ex.enderman_stare_ticks = 0;
                }
                if mob.enderman_screaming {
                    mob.enderman_screaming = false;
                    broadcast_dim(players, mob.dimension, &pkt_entity_metadata_byte(mob.entity_id, 18, 0));
                }
                teleport_enderman_randomly(mob, world, players);
            }
        }
        let player_is_staring = |player: &AiPlayerSnap, world: &mut ServerWorld, mob: &ServerMob| -> bool {
            if player.dim != mob.dimension || player.is_dead || !(player.gamemode == 0 || player.gamemode == 2) || player.wearing_pumpkin {
                return false;
            }
            let (lx, ly, lz) = look_direction(player.yaw, player.pitch);
            let vx = mob.x - player.x;
            let vy = (mob.y + 1.45) - (player.y + player.eye_height);
            let vz = mob.z - player.z;
            let dist = (vx * vx + vy * vy + vz * vz).sqrt();
            if dist <= 0.1 || dist > 64.0 {
                return false;
            }
            let dot = (vx * lx + vy * ly + vz * lz) / dist;
            dot > 1.0 - 0.025 / dist
                && has_line_of_sight(
                    world,
                    mob.dimension,
                    player.x,
                    player.y + player.eye_height,
                    player.z,
                    mob.x,
                    mob.y + 2.55,
                    mob.z,
                )
        };
        if difficulty > 0 && mob.enderman_target.is_none() {
            let mut found_starer: Option<u64> = None;
            for p in player_targets {
                if player_is_staring(p, world, mob) {
                    found_starer = Some(p.conn_id);
                    break;
                }
            }
            if let Some(scid) = found_starer {
                let locked_now = {
                    let ex = world.mob_extra.entry(mob.entity_id).or_default();
                    if ex.enderman_stare_candidate == Some(scid) {
                        ex.enderman_stare_ticks = ex.enderman_stare_ticks.saturating_sub(1);
                        if ex.enderman_stare_ticks == 0 {
                            ex.enderman_stare_candidate = None;
                            true
                        } else {
                            false
                        }
                    } else {
                        ex.enderman_stare_candidate = Some(scid);
                        ex.enderman_stare_ticks = 5;
                        false
                    }
                };
                if locked_now {
                    mob.enderman_target = Some(scid);
                    if !mob.enderman_screaming {
                        mob.enderman_screaming = true;
                        broadcast_dim(players, mob.dimension, &pkt_entity_metadata_byte(mob.entity_id, 18, 1));
                        broadcast_sound_near(
                            players,
                            mob.dimension,
                            "mob.endermen.stare",
                            mob.x,
                            mob.y,
                            mob.z,
                            1.0,
                            1.0,
                        );
                    }
                }
            } else if let Some(ex) = world.mob_extra.get_mut(&mob.entity_id) {
                ex.enderman_stare_candidate = None;
                ex.enderman_stare_ticks = 0;
            }
        } else if let Some(tcid) = mob.enderman_target {
            let target_snap = player_targets.iter().find(|p| {
                p.conn_id == tcid
                    && p.dim == mob.dimension
                    && !p.is_dead
                    && (p.gamemode == 0 || p.gamemode == 2)
                    && (p.x - mob.x).powi(2) + (p.y - mob.y).powi(2) + (p.z - mob.z).powi(2) <= 64.0 * 64.0
            });
            if let Some(tp) = target_snap {
                let distance_sq = (tp.x - mob.x).powi(2) + (tp.y - mob.y).powi(2) + (tp.z - mob.z).powi(2);
                if player_is_staring(tp, world, mob) {
                    if distance_sq < 16.0 {
                        teleport_enderman_randomly(mob, world, players);
                    }
                    world
                        .mob_extra
                        .entry(mob.entity_id)
                        .or_default()
                        .enderman_teleport_timer = 0;
                }
            } else {
                mob.enderman_target = None;
                if mob.enderman_screaming {
                    mob.enderman_screaming = false;
                    broadcast_dim(players, mob.dimension, &pkt_entity_metadata_byte(mob.entity_id, 18, 0));
                }
            }
        }
    }
}
