use super::*;

#[cfg(test)]
mod tests;

pub(super) fn tick_water_and_block_contact(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    pending: &mut Pending,
    fire_immune: bool,
    half_w: f64,
    mob_height: f64,
    feet_pos: BlockPos,
    body_water_pos: BlockPos,
    in_water: bool,
) -> bool {
    // Entering water extinguishes fire immediately & applies vanilla water flow currents (`World.handleMaterialAcceleration`)!
    if in_water {
        if mob.fire_ticks > 0 {
            mob.fire_ticks = 0;
        }
        if !matches!(mob.mob_type, 56 | 63 | 64 | 65)
            && let Some((fx, fz)) = water_flow_acceleration_at(world, mob.dimension, feet_pos)
                .or_else(|| water_flow_acceleration_at(world, mob.dimension, body_water_pos))
        {
            mob.vx += fx;
            mob.vz += fz;
        }
    }
    // Vanilla `BlockCauldron.onEntityCollidedWithBlock` (`BlockCauldron.java:67-74`):
    // burning mob inside a water-filled Cauldron (`118`, level > 0) is extinguished & lowers level by 1!
    if mob.fire_ticks > 0 && (0..256).contains(&feet_pos.y) {
        let cst = world.get_block_in_dim(mob.dimension, feet_pos);
        if (cst >> 4) == 118 {
            let clvl = cst & 0x0F;
            let water_top = f64::from(feet_pos.y) + (6.0 + 3.0 * f64::from(clvl)) / 16.0;
            if clvl > 0 && mob.y <= water_top {
                mob.fire_ticks = 0;
                let new_cst = (118 << 4) | (clvl - 1);
                world.set_block_in_dim(mob.dimension, feet_pos, new_cst);
                broadcast_dim(players, mob.dimension, &pkt_block_change(feet_pos, new_cst));
                update_comparators_around_in_dim(mob.dimension, feet_pos, world, players);
            }
        }
    }

    // Environmental block hazard inspection: Lava (10|11), Fire (51), Cactus (81)
    // (`Entity.java:289-292, 590-606`, `BlockCactus.java`).
    let mut touching_lava = false;
    let mut touching_fire = false;
    let mut touching_cactus = false;
    {
        let min_bx = (mob.x - half_w + 0.001).floor() as i32;
        let max_bx = (mob.x + half_w - 0.001).floor() as i32;
        let min_by = ((mob.y + 0.001).floor() as i32).clamp(0, 255);
        let max_by = ((mob.y + (mob_height * 0.6).max(0.1) - 0.001).floor() as i32).clamp(0, 255);
        let min_bz = (mob.z - half_w + 0.001).floor() as i32;
        let max_bz = (mob.z + half_w - 0.001).floor() as i32;
        for bx in min_bx..=max_bx {
            for by in min_by..=max_by {
                for bz in min_bz..=max_bz {
                    let block_id = world.get_block_in_dim(mob.dimension, BlockPos::new(bx, by, bz)) >> 4;
                    match block_id {
                        10 | 11 => touching_lava = true,
                        51 => touching_fire = true,
                        81 => touching_cactus = true,
                        _ => {}
                    }
                }
            }
        }
    }

    // Environmental block hazards (Lava, Fire, Cactus, Drowning, Suffocation) routed through `damage_mob_by_id_with_source`!
    if touching_lava && !fire_immune {
        mob.fire_ticks = mob.fire_ticks.max(300);
        if !mob.burning_synced {
            mob.burning_synced = true;
            let fl = compute_mob_entity_flags(mob, world.mob_extra.get(&mob.entity_id));
            world.mob_extra.entry(mob.entity_id).or_default().entity_flags_synced = fl;
            broadcast_dim(players, mob.dimension, &pkt_entity_metadata_flags(mob.entity_id, fl));
        }
        pending
            .mob_env_damage
            .push((mob.entity_id, 4.0, DamageSourceKind::FireOrLava));
    }
    if touching_fire && !fire_immune {
        mob.fire_ticks = mob.fire_ticks.max(160);
        if !mob.burning_synced {
            mob.burning_synced = true;
            let fl = compute_mob_entity_flags(mob, world.mob_extra.get(&mob.entity_id));
            world.mob_extra.entry(mob.entity_id).or_default().entity_flags_synced = fl;
            broadcast_dim(players, mob.dimension, &pkt_entity_metadata_flags(mob.entity_id, fl));
        }
        pending
            .mob_env_damage
            .push((mob.entity_id, 1.0, DamageSourceKind::FireOrLava));
    }
    if touching_cactus {
        pending
            .mob_env_damage
            .push((mob.entity_id, 1.0, DamageSourceKind::Melee));
    }
    touching_lava
}

/// World.handleMaterialAcceleration for the mob's actual width and height.
/// The upper bound is floor(max + 1), including exact block edges.
/// Java compares that integer with the liquid surface, so every water block
/// visited by these loops qualifies, including shallow flowing water.
pub(super) fn water_contact(
    world: &mut ServerWorld,
    mob: &ServerMob,
    width: f32,
    height: f32,
    inset_y: f32,
    margin: f64,
) -> bool {
    let half = f64::from(width * 0.5);
    // AxisAlignedBB.expand reorders inverted endpoints. Squid have a height
    // of 0.95 and shrink by 0.6 at both ends for their breathing test.
    let a = mob.y + f64::from(inset_y);
    let b = mob.y + f64::from(height) - f64::from(inset_y);
    let y0 = ((a.min(b) + margin).floor() as i32).max(0);
    let y1 = ((a.max(b) - margin + 1.0).floor() as i32).min(256);
    let x0 = (mob.x - half + margin).floor() as i32;
    let x1 = (mob.x + half - margin + 1.0).floor() as i32;
    let z0 = (mob.z - half + margin).floor() as i32;
    let z1 = (mob.z + half - margin + 1.0).floor() as i32;
    for x in x0..x1 {
        for y in y0..y1 {
            for z in z0..z1 {
                if matches!(world.get_block_in_dim(mob.dimension, BlockPos::new(x, y, z)) >> 4, 8 | 9) {
                    return true;
                }
            }
        }
    }
    false
}

pub(super) fn aquatic_body_in_water(world: &mut ServerWorld, mob: &ServerMob, size: f32) -> bool {
    water_contact(world, mob, size, size, 0.4, 0.001)
}

fn breathing_width(
    mob_type: u8,
    is_baby: bool,
    slime_size: u8,
    is_wither_skel: bool,
    is_elder: bool,
) -> f32 {
    match mob_type {
        // Java computes these widths from the original single-precision size.
        53 => 0.6 * 6.0,
        55 | 62 => 0.51000005 * f32::from(slime_size.max(1)),
        68 if is_elder => 1.9975,
        _ => mob_hitbox_size_ex(mob_type, is_baby, slime_size, is_wither_skel).0 as f32,
    }
}

pub(super) fn tick_breathing(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    pending: &mut Pending,
    has_water_breathing: bool,
    slime_size: u8,
    is_wither_skel: bool,
    is_elder_mob: bool,
) {
    if mob.hp <= 0.0 {
        return;
    }
    let width = breathing_width(mob.mob_type, mob.is_baby, slime_size, is_wither_skel, is_elder_mob);
    let eye_h = mob_eye_height_ex(mob.mob_type, mob.is_baby, slime_size, is_wither_skel, is_elder_mob);
    if is_entity_inside_opaque_block(world, mob.dimension, [mob.x, mob.y, mob.z], width, eye_h) {
        pending.mob_env_damage.push((mob.entity_id, 1.0, DamageSourceKind::DrownOrSuffocation));
    }

    let submerged = is_eye_in_water_in_dim(mob.dimension, mob.x, mob.y + eye_h, mob.z, world);
    if submerged
        && let Some(ex) = world.mob_extra.get_mut(&mob.entity_id)
        && ex.riding_mob_id.take().is_some()
    {
        broadcast_dim(players, mob.dimension, &pkt_entity_attach(mob.entity_id, -1, false));
    }

    if mob.mob_type == 94 {
        // EntityWaterMob saves the old air value before its superclass can
        // reset it. EntitySquid.isInWater uses a separate box from swimming.
        if water_contact(world, mob, width, width, 0.6, 0.0) {
            mob.air_ticks = 300;
            return;
        }
        mob.air_ticks = mob.air_ticks.wrapping_sub(1);
    } else if !submerged {
        mob.air_ticks = 300;
        return;
    } else if !has_water_breathing && mob.mob_type != 99 {
        // EntityIronGolem.decreaseAirSupply returns the old value. Other
        // living mobs check Respiration across all five equipment slots.
        let respiration = world.mob_extra.get(&mob.entity_id)
            .and_then(|e| e.equipment.iter().flatten()
                .map(|st| applied_enchantment_level(st, EnchantmentId::Respiration).max(0) as u32)
                .max())
            .unwrap_or(0);
        if respiration == 0 || world.rng.next_int(respiration + 1) == 0 {
            mob.air_ticks = mob.air_ticks.wrapping_sub(1);
        }
    }

    // DataWatcher stores a signed short. Withers consume air normally but
    // reject DamageSource.drown while remaining vulnerable to inWall.
    if mob.air_ticks == -20 && (mob.mob_type == 94 || !has_water_breathing) {
        mob.air_ticks = 0;
        if mob.mob_type != 64 {
            pending.mob_env_damage.push((mob.entity_id, 2.0, DamageSourceKind::DrownOrSuffocation));
        }
    }
    // EntityGuardian.onLivingUpdate refills air after the base drowning check.
    if mob.mob_type == 68 && aquatic_body_in_water(world, mob, width) {
        mob.air_ticks = 300;
    }
}

pub(super) fn tick_daylight(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    mob_pos: BlockPos,
    is_day: bool,
    fire_immune: bool,
    has_helmet: bool,
    in_water: bool,
    is_wither_skel: bool,
    open_sky: bool,
) {
    // Daylight burning & sun helmet durability (`EntityZombie.java:159-182`, `EntitySkeleton.java:115-136`):
    // gate BOTH helmet wear (~4%/tick) AND ignition behind `brightness > 0.5 && rand.nextFloat() * 30.0 < (brightness - 0.4) * 2.0`!
    if is_day
        && mob.dimension == 0
        && matches!(mob.mob_type, MOB_ID_SKELETON | MOB_ID_ZOMBIE)
        && !mob.is_baby
        && !is_wither_skel
        && !fire_immune
        && !in_water
        && open_sky
    {
        let sun_bright = mob_brightness_at(world, mob.dimension, mob_pos);
        if sun_bright > 0.5 && world.rng.next_float() * 30.0 < (sun_bright - 0.4) * 2.0 {
            if has_helmet {
                let broke_helmet = {
                    let extra = world.mob_extra.entry(mob.entity_id).or_default();
                    if let Some(ref mut helm) = extra.equipment[4] {
                        let max_d = max_tool_durability(helm.item_id);
                        if max_d > 0 {
                            helm.damage = helm.damage.saturating_add(world.rng.next_int(2) as i16);
                            if helm.damage >= max_d {
                                extra.equipment[4] = None;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                };
                if broke_helmet {
                    broadcast_dim(players, mob.dimension, &pkt_entity_equipment(mob.entity_id, 4, None));
                }
            } else {
                mob.fire_ticks = mob.fire_ticks.max(160);
            }
        }
    }
}

pub(super) fn tick_weather_damage(
    world: &mut ServerWorld,
    players: &mut Players,
    mob: &mut ServerMob,
    pending: &mut Pending,
    mob_pos: BlockPos,
    in_water: bool,
    in_rain: bool,
    mob_griefing: bool,
) {
    // Water / rain damage for Enderman (58), Snow Golem (97), and Blaze (61)!
    if matches!(mob.mob_type, MOB_ID_ENDERMAN | 97 | 61) && (in_water || in_rain) {
        pending
            .mob_env_damage
            .push((mob.entity_id, 1.0, DamageSourceKind::DrownOrSuffocation));
        if mob.mob_type == MOB_ID_ENDERMAN {
            teleport_enderman_randomly(mob, world, players);
        }
    }

    // Snow Golem (97) hot-biome melt (`temp > 1.0F`) & 4-corner `snow_layer` (`78`) trail (`temp < 0.8F`, `EntitySnowman.java:54-68`)!
    if mob.mob_type == 97 {
        let biome_at = |world: &ServerWorld, dimension: i32, block_pos: BlockPos| -> u8 {
            if dimension == -1 {
                8u8
            } else if dimension == 1 {
                9u8
            } else {
                let cx = block_pos.x >> 4;
                let cz = block_pos.z >> 4;
                let lx = block_pos.x.rem_euclid(16) as usize;
                let lz = block_pos.z.rem_euclid(16) as usize;
                world
                    .chunks
                    .get(&(cx, cz))
                    .map(|c| c.biomes[(lz << 4) | lx])
                    .unwrap_or(1)
            }
        };
        let is_hot_biome = |b: u8| {
            matches!(
                b,
                2 | 8 | 17 | 35 | 36 | 37 | 38 | 39 | 130 | 163 | 164 | 165 | 166 | 167
            )
        };
        let is_cool_biome =
            |b: u8| !is_hot_biome(b) && !matches!(b, 1 | 6 | 14 | 15 | 21 | 22 | 23 | 129 | 134 | 149 | 151);
        if is_hot_biome(biome_at(world, mob.dimension, mob_pos)) {
            // Exact vanilla `EntitySnowman.java:54-56`: called every tick (throttled naturally by `hurt_ticks = 10`)!
            pending
                .mob_env_damage
                .push((mob.entity_id, 1.0, DamageSourceKind::OnFire));
        }
        if mob_griefing && mob.on_ground && (1..255).contains(&mob_pos.y) {
            for l in 0..4i32 {
                let sx = (mob.x + f64::from((l % 2) * 2 - 1) * 0.25).floor() as i32;
                let sy = mob.y.floor() as i32;
                let sz = (mob.z + f64::from(((l / 2) % 2) * 2 - 1) * 0.25).floor() as i32;
                let sp = BlockPos::new(sx, sy, sz);
                if !is_cool_biome(biome_at(world, mob.dimension, sp)) {
                    continue;
                }
                let feet_st = world.get_block_in_dim(mob.dimension, sp);
                let below_st = world.get_block_in_dim(mob.dimension, BlockPos::new(sx, sy - 1, sz));
                if (feet_st >> 4) == 0 && valkyria_world::block_registry::block_props(below_st).opaque {
                    world.set_block_in_dim(mob.dimension, sp, 78 << 4);
                    broadcast_dim(players, mob.dimension, &pkt_block_change(sp, 78 << 4));
                }
            }
        }
    }
}
