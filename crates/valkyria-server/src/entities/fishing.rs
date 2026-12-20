use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_inventory::advanced_containers::build_enchantment_list;
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, EnchantmentId, applied_enchantment_level,
};
use valkyria_nbt::commands_and_loot::JavaRandom;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};
use valkyria_physics::vehicles::floor_double;

use super::projectile_impacts::is_projectile_blocking_at;
use crate::*;
/// Vanilla 1.8.9 `EntityFishHook.getFishingResult` (`EntityFishHook.java:436-495`) loot table
/// respecting Luck of the Sea (`61`) AND Lure (`62`: subtracts `lure * 0.01` from both junk & treasure!).
#[cfg(test)]
pub(crate) fn roll_fishing_loot(luck_of_the_sea: i32, lure: i32, rng: &mut JavaRandom) -> ItemStack {
    roll_fishing_loot_with_stat(luck_of_the_sea, lure, rng).0
}

/// Exact vanilla 1.8.9 `WeightedRandomFishable.getItemStack` (`WeightedRandomFishable.java:19-31`)
/// item damage roll (`max_dmg - rng.nextInt(rng.nextInt(max_dmg_cap) + 1)` clamped to `[1, max_dmg_cap]`).
pub(crate) fn apply_fishable_damage(
    max_damage: i32,
    max_damage_percent: f32,
    rng: &mut JavaRandom,
) -> i16 {
    if max_damage_percent <= 0.0 || max_damage <= 0 {
        return 0;
    }
    let cap = (max_damage_percent * (max_damage as f32)) as i32;
    let rolled = if cap > 0 {
        let inner = rng.next_int(cap as u32) + 1;
        max_damage - (rng.next_int(inner) as i32)
    } else {
        max_damage
    };
    rolled.min(cap).max(1) as i16
}

pub(crate) fn roll_fishing_loot_with_stat(
    luck_of_the_sea: i32,
    lure: i32,
    rng: &mut JavaRandom,
) -> (ItemStack, &'static str) {
    let junk_chance =
        (0.1_f32 - (luck_of_the_sea as f32) * 0.025_f32 - (lure as f32) * 0.01_f32).clamp(0.0, 1.0);
    let treasure_chance =
        (0.05_f32 + (luck_of_the_sea as f32) * 0.01_f32 - (lure as f32) * 0.01_f32).clamp(0.0, 1.0);
    let roll = rng.next_float();
    if roll < junk_chance {
        // Exact vanilla 1.8.9 `EntityFishHook.JUNK` table (`EntityFishHook.java:33-45`, total weight = 83;
        // Waterlily/Lily Pad is ONLY in `TREASURE` in 1.8.9, never `JUNK`!).
        let j = rng.next_int(83);
        let stack = if j < 10 {
            let damage = apply_fishable_damage(65, 0.9, rng);
            ItemStack::new(301, 1, damage) // Leather Boots (maxDamage 65, maxDamagePercent 0.9F)
        } else if j < 20 {
            ItemStack::new(334, 1, 0) // Leather
        } else if j < 30 {
            ItemStack::new(352, 1, 0) // Bone
        } else if j < 40 {
            ItemStack::new(373, 1, 0) // Water Bottle
        } else if j < 45 {
            ItemStack::new(287, 1, 0) // String
        } else if j < 47 {
            let damage = apply_fishable_damage(64, 0.9, rng);
            ItemStack::new(346, 1, damage) // Fishing Rod (maxDamage 64, maxDamagePercent 0.9F)
        } else if j < 57 {
            ItemStack::new(281, 1, 0) // Bowl
        } else if j < 62 {
            ItemStack::new(280, 1, 0) // Stick
        } else if j < 63 {
            ItemStack::new(351, 10, 0) // Ink Sac x10
        } else if j < 73 {
            ItemStack::new(131, 1, 0) // Tripwire Hook
        } else {
            ItemStack::new(367, 1, 0) // Rotten Flesh
        };
        (stack, "stat.junkFished")
    } else if roll - junk_chance < treasure_chance {
        // Treasure table (6 equal-weight items; Bow/Rod/Book get level-30 vanilla enchantments!)
        let enchant_treasure = |mut stack: ItemStack, is_book: bool, rng: &mut JavaRandom| -> ItemStack {
            let roll_id = if is_book { 340 } else { stack.item_id };
            let eseed = ((u64::from(rng.next_int(1 << 30))) << 32) ^ u64::from(rng.next_int(1 << 30));
            let mut erng = valkyria_inventory::advanced_containers::JavaRandom::new(eseed as i64);
            let enchs = build_enchantment_list(&mut erng, roll_id, 30);
            if !enchs.is_empty() {
                let mut list = Vec::new();
                for (eid, lvl) in enchs {
                    let mut compound = NbtCompound::new();
                    compound.set_short("id", eid as i16);
                    compound.set_short("lvl", lvl);
                    list.push(NbtTag::Compound(compound));
                }
                let mut nbt = NbtCompound::new();
                nbt.set_list(if is_book { "StoredEnchantments" } else { "ench" }, list);
                stack.nbt = Some(nbt);
            }
            stack
        };
        let stack = match rng.next_int(6) {
            0 => ItemStack::new(111, 1, 0), // Lily Pad
            1 => ItemStack::new(329, 1, 0), // Saddle
            2 => {
                let damage = apply_fishable_damage(384, 0.25, rng);
                enchant_treasure(ItemStack::new(261, 1, damage), false, rng) // Enchanted Bow (maxDamage 384, 0.25F)
            }
            3 => {
                let damage = apply_fishable_damage(64, 0.25, rng);
                enchant_treasure(ItemStack::new(346, 1, damage), false, rng) // Enchanted Fishing Rod (maxDamage 64, 0.25F)
            }
            4 => enchant_treasure(ItemStack::new(403, 1, 0), true, rng), // Enchanted Book
            _ => ItemStack::new(421, 1, 0), // Name Tag
        };
        (stack, "stat.treasureFished")
    } else {
        // Fish table: Cod (60%), Salmon (25%), Pufferfish (13%), Clownfish (2%)
        let f = rng.next_int(100);
        let fish_meta = if f < 60 {
            0
        } else if f < 85 {
            1
        } else if f < 98 {
            3
        } else {
            2
        };
        (ItemStack::new(349, 1, fish_meta), "stat.fishCaught")
    }
}

/// Exact slab ray-AABB intersection for `EntityFishHook` segment vs expanded entity bounding box.
#[allow(clippy::too_many_arguments)]
fn ray_intersects_aabb(
    ox: f64,
    oy: f64,
    oz: f64,
    dx: f64,
    dy: f64,
    dz: f64,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    min_z: f64,
    max_z: f64,
) -> Option<f64> {
    let mut tmin = 0.0_f64;
    let mut tmax = 1.0_f64;
    for (o, d, lo, hi) in [
        (ox, dx, min_x, max_x),
        (oy, dy, min_y, max_y),
        (oz, dz, min_z, max_z),
    ] {
        if d.abs() < 1.0e-12 {
            if o < lo || o > hi {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (lo - o) * inv;
            let mut t2 = (hi - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

/// Cast or reel in Fishing Rod (`346`): casts bobber (`S0E type=90`) at speed `1.5`,
/// reels in hooked entity (`EntityFishHook.java:435-444`), Junk/Treasure/Fish loot + XP,
/// with exact vanilla 1.8.9 durability (`3` caught entity, `2` in_ground override, `1` fish, `0` empty)!
pub(crate) fn handle_fishing_rod_use(
    conn_id: u64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if let Some(idx) = world
        .fishing_hooks
        .iter()
        .position(|h| h.owner_conn_id == conn_id)
    {
        let hook = world.fishing_hooks.remove(idx);
        broadcast_dim(players, hook.dimension, &pkt_destroy_entities(&[hook.entity_id]));
        let (px, py, pz, luck_level, reel_lure_level) = players
            .get(&conn_id)
            .map(|p| {
                let luck = p
                    .held_item()
                    .map(|s| applied_enchantment_level(s, EnchantmentId::LuckOfTheSea).clamp(0, 5))
                    .unwrap_or(0);
                let lure = p
                    .held_item()
                    .map(|s| applied_enchantment_level(s, EnchantmentId::Lure).clamp(0, 5))
                    .unwrap_or(i16::from(hook.lure_level));
                (p.x, p.y, p.z, luck, lure)
            })
            .unwrap_or((hook.x, hook.y, hook.z, 0, i16::from(hook.lure_level)));

        let mut durability_cost: i16 = 0;

        if let Some(caught) = hook.caught_entity {
            // Vanilla `EntityFishHook.handleHookRetraction` (`EntityFishHook.java:435-444`):
            // pull caught entity with `(dx*0.1, dy*0.1 + sqrt(dist)*0.08, dz*0.1)` and cost 3 durability!
            let dx = px - hook.x;
            let dy = py - hook.y;
            let dz = pz - hook.z;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            let pull_vx = dx * 0.1;
            let pull_vy = dy * 0.1 + dist.sqrt() * 0.08;
            let pull_vz = dz * 0.1;
            match caught {
                CaughtHookEntity::Player(tcid) => {
                    if let Some(tp) = players.get(&tcid)
                        && !tp.is_dead
                        && tp.dimension == hook.dimension
                    {
                        let teid = tp.entity_id;
                        let player_extra = world.player_extra.entry(tcid).or_default();
                        player_extra.vx += pull_vx;
                        player_extra.vy += pull_vy;
                        player_extra.vz += pull_vz;
                        broadcast_dim(
                            players,
                            hook.dimension,
                            &pkt_entity_velocity(teid, pull_vx, pull_vy, pull_vz),
                        );
                    }
                }
                CaughtHookEntity::Mob(meid) => {
                    if let Some(m) = world
                        .mobs
                        .iter_mut()
                        .find(|m| m.entity_id == meid && m.dimension == hook.dimension && m.hp > 0.0)
                    {
                        m.vx += pull_vx;
                        m.vy += pull_vy;
                        m.vz += pull_vz;
                        m.on_ground = false;
                        let (vx, vy, vz) = (m.vx, m.vy, m.vz);
                        broadcast_dim(
                            players,
                            hook.dimension,
                            &pkt_entity_velocity(meid, vx, vy, vz),
                        );
                    }
                }
                // EntityDragonPart receives the pull, then its parent places
                // the part again. It never inherits the part's pull velocity.
                CaughtHookEntity::DragonPart(_, _) => {}
                CaughtHookEntity::Vehicle(veid) => {
                    if let Some(v) = world
                        .vehicles
                        .iter_mut()
                        .find(|v| v.entity_id == veid && v.dimension == hook.dimension)
                    {
                        v.vx += pull_vx;
                        v.vy += pull_vy;
                        v.vz += pull_vz;
                        let (vx, vy, vz) = (v.vx, v.vy, v.vz);
                        broadcast_dim(
                            players,
                            hook.dimension,
                            &pkt_entity_velocity(veid, vx, vy, vz),
                        );
                    }
                }
            }
            durability_cost = 3;
        } else if hook.bite_ready || (hook.in_water && hook.water_ticks >= hook.bite_ticks) {
            let (loot_stack, fish_stat_key) = roll_fishing_loot_with_stat(
                i32::from(luck_level),
                i32::from(reel_lure_level),
                &mut world.rng,
            );
            if let Some(p) = players.get_mut(&conn_id) {
                p.add_stat(fish_stat_key, 1);
            }
            // Vanilla `EntityFishHook.handleHookRetraction` (`EntityFishHook.java:445-462`):
            // spawn caught item at bobber position in `hook.dimension` and fling it toward player!
            let dx = px - hook.x;
            let dy = py - hook.y;
            let dz = pz - hook.z;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            let mult = 0.1;
            let fvx = dx * mult;
            let fvy = dy * mult + dist.sqrt() * 0.08;
            let fvz = dz * mult;

            let ieid = *next_entity_id;
            *next_entity_id += 1;
            let spawn_pkt = pkt_spawn_object(
                ieid,
                2,
                hook.x,
                hook.y,
                hook.z,
                0.0,
                0.0,
                1,
                fvx,
                fvy,
                fvz,
            );
            let meta_pkt = pkt_entity_metadata_item(ieid, &loot_stack);
            let vel_pkt = pkt_entity_velocity(ieid, fvx, fvy, fvz);
            broadcast_dim(players, hook.dimension, &spawn_pkt);
            broadcast_dim(players, hook.dimension, &meta_pkt);
            broadcast_dim(players, hook.dimension, &vel_pkt);
            world.dropped_items.push(DroppedItem {
                health: 5,
                entity_id: ieid,
                dimension: hook.dimension,
                stack: loot_stack,
                x: hook.x,
                y: hook.y,
                z: hook.z,
                vx: fvx,
                vy: fvy,
                vz: fvz,
                pickup_delay: 0,
                age_ticks: 0,
            });

            let xp = 1 + world.rng.next_int(6) as i16;
            spawn_xp_orb_in_dim(
                hook.dimension,
                px,
                py + 0.5,
                pz,
                xp,
                world,
                players,
                next_entity_id,
            );
            durability_cost = 1;
        }

        // Exact vanilla `EntityFishHook.java:464-466`: `inGround` overrides durability cost to `2`!
        if hook.in_ground {
            durability_cost = 2;
        }
        if durability_cost > 0 {
            damage_held_tool_in_survival(conn_id, durability_cost, world, players);
        }
        return;
    }

    let Some((peid, dim, px, py, pz, yaw, pitch, lure_level)) = players.get(&conn_id).map(|p| {
        let lure = p
            .held_item()
            .map(|s| applied_enchantment_level(s, EnchantmentId::Lure).clamp(0, 5))
            .unwrap_or(0);
        (
            p.entity_id,
            p.dimension,
            p.x,
            p.y + p.eye_height(),
            p.z,
            p.yaw,
            p.pitch,
            lure,
        )
    }) else {
        return;
    };
    let entity_id = *next_entity_id;
    *next_entity_id += 1;

    // Vanilla `EntityFishHook` cast (`EntityFishHook.java:91-131`): speed `1.5` + Gaussian inaccuracy.
    let yaw_rad = f64::from(yaw).to_radians();
    let sx = px - yaw_rad.cos() * 0.16;
    let sy = py - 0.10000000149011612;
    let sz = pz - yaw_rad.sin() * 0.16;
    let (mut dx, mut dy, mut dz) = look_direction(yaw, pitch);
    let len = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-7);
    dx = dx / len + next_gaussian(&mut world.rng) * 0.007499999832361937;
    dy = dy / len + next_gaussian(&mut world.rng) * 0.007499999832361937;
    dz = dz / len + next_gaussian(&mut world.rng) * 0.007499999832361937;
    let vx = dx * 1.5;
    let vy = dy * 1.5;
    let vz = dz * 1.5;

    let cast_pitch = 0.4_f32 / (world.rng.next_float() * 0.4_f32 + 0.8_f32);
    broadcast_dim(
        players,
        dim,
        &pkt_spawn_object(entity_id, 90, sx, sy, sz, pitch, yaw, peid, vx, vy, vz),
    );
    broadcast_dim(players, dim, &pkt_entity_velocity(entity_id, vx, vy, vz));
    broadcast_sound_near(players, dim, "random.bow", sx, sy, sz, 0.5, cast_pitch);

    // Exact vanilla `EntityFishHook.java:380-381`: `getRandomIntegerInRange(rand, 100, 900) - lure * 100` (no 20-tick floor!).
    let base_wait = 100_i32 + (world.rng.next_int(801) as i32);
    let bite_ticks = (base_wait - i32::from(lure_level) * 100).max(0) as u16;
    world.fishing_hooks.push(ActiveFishingHook {
        entity_id: entity_id,
        owner_conn_id: conn_id,
        dimension: dim,
        x: sx,
        y: sy,
        z: sz,
        vx,
        vy,
        vz,
        in_water: false,
        water_ticks: 0,
        bite_ticks,
        lure_level: lure_level.clamp(0, 255) as u8,
        bite_window_ticks: 0,
        bite_ready: false,
        age_ticks: 0,
        caught_entity: None,
        in_ground: false,
        in_ground_pos: None,
        in_ground_block_id: 0,
        ticks_in_ground: 0,
        ticks_in_air: 0,
    });
    if let Some(p) = players.get_mut(&conn_id) {
        *p.stats_use_item.entry(346).or_insert(0) += 1;
    }
}

/// Simulate fishing bobbers: caught-entity tracking (`EntityFishHook.java:159-170`),
/// ground sticking (`176-194`), segment-vs-AABB entity hooking with 0-dmg PvP/mob knockback (`196-238`),
/// 5-slice water buoyancy (`272-399`), rain/bite splash, and dimension-scoped broadcasts.
pub(crate) fn tick_fishing_hooks(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.fishing_hooks.is_empty() {
        return;
    }
    let mut active = std::mem::take(&mut world.fishing_hooks);
    let mut survivors = Vec::with_capacity(active.len());

    for mut h in active.drain(..) {
        h.age_ticks = h.age_ticks.saturating_add(1);
        let owner_info = players.get(&h.owner_conn_id).and_then(|p| {
            let dist_sq = (p.x - h.x).powi(2) + (p.y - h.y).powi(2) + (p.z - h.z).powi(2);
            if !p.is_dead
                && p.dimension == h.dimension
                && p.held_item().is_some_and(|s| s.item_id == 346)
                && dist_sq <= 1024.0
            {
                Some((p.x, p.z))
            } else {
                None
            }
        });
        let Some((owner_x, owner_z)) = owner_info else {
            broadcast_dim(players, h.dimension, &pkt_destroy_entities(&[h.entity_id]));
            continue;
        };
        if h.age_ticks >= 2400 || h.y < -64.0 {
            broadcast_dim(players, h.dimension, &pkt_destroy_entities(&[h.entity_id]));
            continue;
        }

        // 1. Track hooked entity (`EntityFishHook.java:159-169`): `(tx, ty + height * 0.8, tz)` + `S18`!
        if let Some(caught) = h.caught_entity {
            let tracked = match caught {
                CaughtHookEntity::Player(tcid) => players.get(&tcid).and_then(|tp| {
                    (!tp.is_dead && tp.dimension == h.dimension).then_some((tp.x, tp.y, tp.z, 1.8_f64))
                }),
                CaughtHookEntity::Mob(meid) => world.mobs.iter().find_map(|m| {
                    if m.entity_id == meid
                        && m.dimension == h.dimension
                        && m.hp > 0.0
                        && !world
                            .mob_extra
                            .get(&meid)
                            .is_some_and(|e| e.death_ticks > 0)
                    {
                        let sl = world
                            .mob_extra
                            .get(&meid)
                            .map(|e| e.slime_size.max(1))
                            .unwrap_or(1);
                        let (_, mh) = mob_hitbox_size(m.mob_type, m.is_baby, sl);
                        Some((m.x, m.y, m.z, mh))
                    } else {
                        None
                    }
                }),
                CaughtHookEntity::DragonPart(eid, index) => world.mobs.iter().find_map(|m| {
                    if m.entity_id != eid || m.dimension != h.dimension || m.hp <= 0.0 {
                        return None;
                    }
                    let dragon = m.dragon.as_ref()?;
                    let [x, y, z] = dragon.part_location(index);
                    let b = dragon.parts[index];
                    Some((x, y, z, b.max_y - b.min_y))
                }),
                CaughtHookEntity::Vehicle(veid) => world.vehicles.iter().find_map(|v| {
                    (v.entity_id == veid && v.dimension == h.dimension).then_some((
                        v.x,
                        v.y,
                        v.z,
                        if v.kind == VehicleKind::Boat { 0.6 } else { 0.7 },
                    ))
                }),
            };
            if let Some((tx, ty, tz, th)) = tracked {
                h.x = tx;
                h.y = ty + th * 0.8;
                h.z = tz;
                h.vx = 0.0;
                h.vy = 0.0;
                h.vz = 0.0;
                broadcast_dim(
                    players,
                    h.dimension,
                    &pkt_entity_teleport(h.entity_id, h.x, h.y, h.z, 0.0, 0.0, false),
                );
                survivors.push(h);
                continue;
            }
            h.caught_entity = None;
        }

        // 2. Ground sticking check (`EntityFishHook.java:176-194`)
        if h.in_ground {
            let still_in_block = h.in_ground_pos.is_some_and(|block_pos| {
                let block_id = world.get_block_in_dim(h.dimension, block_pos) >> 4;
                block_id != 0 && block_id == h.in_ground_block_id
            });
            if still_in_block {
                h.ticks_in_ground = h.ticks_in_ground.saturating_add(1);
                if h.ticks_in_ground >= 1200 {
                    broadcast_dim(players, h.dimension, &pkt_destroy_entities(&[h.entity_id]));
                    continue;
                }
                survivors.push(h);
                continue;
            }
            h.in_ground = false;
            h.in_ground_pos = None;
            h.in_ground_block_id = 0;
            h.vx *= f64::from(world.rng.next_float() * 0.2);
            h.vy *= f64::from(world.rng.next_float() * 0.2);
            h.vz *= f64::from(world.rng.next_float() * 0.2);
            h.ticks_in_ground = 0;
            h.ticks_in_air = 0;
        } else {
            h.ticks_in_air = h.ticks_in_air.saturating_add(1);
        }

        // 3. Raycast solid block along `(x, y, z) -> (x+vx, y+vy, z+vz)` and sweep against 0.3-expanded entity AABBs (`EntityFishHook.java:196-238`)
        let seg_len = (h.vx * h.vx + h.vy * h.vy + h.vz * h.vz).sqrt();
        let steps = ((seg_len * 4.0).ceil() as i32).clamp(1, 32);
        let mut block_hit: Option<(f64, BlockPos, u16, f64, f64, f64)> = None;
        if seg_len > 1.0e-7 {
            for s in 1..=steps {
                let t = f64::from(s) / f64::from(steps);
                let sx = h.x + h.vx * t;
                let sy = h.y + h.vy * t;
                let sz = h.z + h.vz * t;
                let block_pos = BlockPos::new(floor_double(sx), floor_double(sy), floor_double(sz));
                if is_projectile_blocking_at(world, h.dimension, block_pos) {
                    let block_id = world.get_block_in_dim(h.dimension, block_pos) >> 4;
                    let prev_t = f64::from(s - 1) / f64::from(steps);
                    block_hit = Some((
                        t,
                        block_pos,
                        block_id,
                        h.x + h.vx * prev_t,
                        h.y + h.vy * prev_t,
                        h.z + h.vz * prev_t,
                    ));
                    break;
                }
            }
        }
        let sweep_scale = block_hit.map(|(t, ..)| t).unwrap_or(1.0);
        let sdx = h.vx * sweep_scale;
        let sdy = h.vy * sweep_scale;
        let sdz = h.vz * sweep_scale;

        let mut best_ent: Option<(f64, CaughtHookEntity, f64, f64, f64, f64)> = None;
        // Sweep players (skipping owner while `ticks_in_air < 5`)
        for p in players.values() {
            if p.dimension != h.dimension
                || p.is_dead
                || p.gamemode == 3
                || (p.conn_id == h.owner_conn_id && h.ticks_in_air < 5)
            {
                continue;
            }
            if let Some(t) = ray_intersects_aabb(
                h.x,
                h.y,
                h.z,
                sdx,
                sdy,
                sdz,
                p.x - 0.6,
                p.x + 0.6,
                p.y - 0.3,
                p.y + 2.1,
                p.z - 0.6,
                p.z + 0.6,
            ) && best_ent.is_none_or(|b| t < b.0)
            {
                best_ent = Some((t, CaughtHookEntity::Player(p.conn_id), p.x, p.y, p.z, 1.8));
            }
        }
        // Sweep mobs
        for m in &world.mobs {
            if m.dimension != h.dimension
                || m.hp <= 0.0
                || m.dragon_death_ticks > 0
                || world
                    .mob_extra
                    .get(&m.entity_id)
                    .is_some_and(|e| e.death_ticks > 0)
            {
                continue;
            }
            if let Some(dragon) = &m.dragon {
                let start = [h.x, h.y, h.z];
                let end = [h.x + sdx, h.y + sdy, h.z + sdz];
                let length_sq = sdx * sdx + sdy * sdy + sdz * sdz;
                if let Some((index, distance_sq, _)) = dragon.trace(start, end, true) {
                    let t = (distance_sq / length_sq).sqrt();
                    if best_ent.is_none_or(|b| t < b.0) {
                        let [x, y, z] = dragon.part_location(index);
                        let b = dragon.parts[index];
                        best_ent = Some((t, CaughtHookEntity::DragonPart(m.entity_id, index), x, y, z, b.max_y - b.min_y));
                    }
                }
                continue;
            }
            let sl = world
                .mob_extra
                .get(&m.entity_id)
                .map(|e| e.slime_size.max(1))
                .unwrap_or(1);
            let (mw, mh) = mob_hitbox_size(m.mob_type, m.is_baby, sl);
            let hw = mw * 0.5 + 0.3;
            if let Some(t) = ray_intersects_aabb(
                h.x,
                h.y,
                h.z,
                sdx,
                sdy,
                sdz,
                m.x - hw,
                m.x + hw,
                m.y - 0.3,
                m.y + mh + 0.3,
                m.z - hw,
                m.z + hw,
            ) && best_ent.is_none_or(|b| t < b.0)
            {
                best_ent = Some((t, CaughtHookEntity::Mob(m.entity_id), m.x, m.y, m.z, mh));
            }
        }
        // Sweep vehicles
        for v in &world.vehicles {
            if v.dimension != h.dimension {
                continue;
            }
            let (hw, vh) = if v.kind == VehicleKind::Boat {
                (0.75 + 0.3, 0.6)
            } else {
                (0.49 + 0.3, 0.7)
            };
            if let Some(t) = ray_intersects_aabb(
                h.x,
                h.y,
                h.z,
                sdx,
                sdy,
                sdz,
                v.x - hw,
                v.x + hw,
                v.y - 0.3,
                v.y + vh + 0.3,
                v.z - hw,
                v.z + hw,
            ) && best_ent.is_none_or(|b| t < b.0)
            {
                best_ent = Some((t, CaughtHookEntity::Vehicle(v.entity_id), v.x, v.y, v.z, vh));
            }
        }

        if let Some((_, caught, tx, ty, tz, th)) = best_ent {
            let mut kdx = tx - owner_x;
            let mut kdz = tz - owner_z;
            let kd = (kdx * kdx + kdz * kdz).sqrt();
            if kd > 1.0e-4 {
                kdx /= kd;
                kdz /= kd;
            } else {
                let hlen = (h.vx * h.vx + h.vz * h.vz).sqrt().max(1.0e-4);
                kdx = h.vx / hlen;
                kdz = h.vz / hlen;
            }
            let hooked = match caught {
                // EntityPlayer.attackEntityFrom rejects the hook's zero damage,
                // so no hit, drag attachment, or rod durability cost is created.
                CaughtHookEntity::Player(_) => false,
                CaughtHookEntity::Mob(meid) => damage_mob_by_id_with_source(
                    meid,
                    0.0,
                    [kdx * 0.4, 0.4, kdz * 0.4],
                    0.0,
                    DamageSourceKind::Projectile,
                    0,
                    Some(h.owner_conn_id),
                    None,
                    0,
                    world,
                    players,
                    next_entity_id,
                ),
                CaughtHookEntity::DragonPart(eid, part) => hit_dragon_part(
                    eid, part, 0.0, DamageSourceKind::Projectile, Some(h.owner_conn_id), 0,
                    world, players, next_entity_id,
                ),
                CaughtHookEntity::Vehicle(_veid) => true,
            };
            if hooked {
                h.caught_entity = Some(caught);
                h.x = tx;
                h.y = ty + th * 0.8;
                h.z = tz;
                h.vx = 0.0;
                h.vy = 0.0;
                h.vz = 0.0;
                broadcast_dim(
                    players,
                    h.dimension,
                    &pkt_entity_teleport(h.entity_id, h.x, h.y, h.z, 0.0, 0.0, false),
                );
                broadcast_dim(
                    players,
                    h.dimension,
                    &pkt_entity_velocity(h.entity_id, 0.0, 0.0, 0.0),
                );
                survivors.push(h);
                continue;
            }
        } else if let Some((_, block_pos, block_id, hx, hy, hz)) = block_hit {
            h.in_ground = true;
            h.in_ground_pos = Some(block_pos);
            h.in_ground_block_id = block_id;
            h.x = hx;
            h.y = hy;
            h.z = hz;
            h.vx = 0.0;
            h.vy = 0.0;
            h.vz = 0.0;
            h.ticks_in_ground = 0;
            broadcast_dim(
                players,
                h.dimension,
                &pkt_entity_teleport(h.entity_id, h.x, h.y, h.z, 0.0, 0.0, true),
            );
            broadcast_dim(
                players,
                h.dimension,
                &pkt_entity_velocity(h.entity_id, 0.0, 0.0, 0.0),
            );
            survivors.push(h);
            continue;
        }

        // 4. Advance bobber through open space & compute 5-slice water buoyancy (`EntityFishHook.java:240-400`)
        let prev_in_water = h.in_water;
        let prev_vx = h.vx;
        let prev_vy = h.vy;
        let prev_vz = h.vz;
        let mut bite_triggered = false;

        h.x += h.vx;
        h.y += h.vy;
        h.z += h.vz;

        let mut submersion = 0.0_f64;
        let slices = 5usize;
        let height = 0.25_f64;
        let bx = floor_double(h.x);
        let bz = floor_double(h.z);
        for i in 0..slices {
            let min_y = h.y + height * (i as f64) / (slices as f64) - 0.125;
            let max_y = h.y + height * ((i + 1) as f64) / (slices as f64) - 0.125;
            let mut slice_in_water = false;
            for by in floor_double(min_y)..=floor_double(max_y) {
                let block_id = world.get_block_in_dim(h.dimension, BlockPos::new(bx, by, bz)) >> 4;
                if (block_id == 8 || block_id == 9) && (f64::from(by) < max_y && f64::from(by + 1) > min_y) {
                    slice_in_water = true;
                    break;
                }
            }
            if slice_in_water {
                submersion += 1.0 / (slices as f64);
            }
        }

        // Unified vanilla buoyancy + gravity (`EntityFishHook.java:389-399`)
        let buoyancy = submersion * 2.0 - 1.0;
        h.vy += 0.03999999910593033 * buoyancy;

        if submersion > 0.0 {
            h.in_water = true;
            h.vx *= 0.92 * 0.9;
            h.vz *= 0.92 * 0.9;
            h.vy *= 0.8 * 0.92 * 0.9;
            // Exact `EntityFishHook.java:403-412`:
            // Base progress = 1; +1 on 25% chance if raining AT `bobber.up()`, -1 on 50% chance if sky blocked!
            let above_bobber = BlockPos::new(bx, (floor_double(h.y) + 1).clamp(0, 255), bz);
            let mut progress: i32 = 1;
            if is_raining_at_in_dim(h.dimension, above_bobber, world) && world.rng.next_float() < 0.25
            {
                progress += 1;
            }
            let can_see_sky = ((above_bobber.y)..256).all(|sy| {
                let block_id = world.get_block_in_dim(h.dimension, BlockPos::new(bx, sy, bz)) >> 4;
                block_light_opacity(block_id) == 0
            });
            if !can_see_sky && world.rng.next_float() < 0.5 {
                progress -= 1;
            }
            if progress > 0 {
                h.water_ticks = h.water_ticks.saturating_add(progress as u16);
            }
            if h.bite_ready {
                // Vanilla `EntityFishHook.java:295`: bite window lasts 10..30 ticks, then expires!
                if h.bite_window_ticks > 0 {
                    h.bite_window_ticks -= 1;
                }
                if h.bite_window_ticks == 0 {
                    h.bite_ready = false;
                    h.water_ticks = 0;
                    let base_wait = 100_i32 + (world.rng.next_int(801) as i32);
                    h.bite_ticks = (base_wait - i32::from(h.lure_level) * 100).max(0) as u16;
                }
            } else if h.water_ticks >= h.bite_ticks {
                h.bite_ready = true;
                bite_triggered = true;
                h.bite_window_ticks = (10 + world.rng.next_int(21)) as u16;
                h.vy -= 0.2;
                let splash_pitch = 1.0 + (world.rng.next_float() - world.rng.next_float()) * 0.4;
                broadcast_sound_near(
                    players,
                    h.dimension,
                    "random.splash",
                    h.x,
                    h.y,
                    h.z,
                    0.25,
                    splash_pitch,
                );
                broadcast_dim(
                    players,
                    h.dimension,
                    &pkt_particles(
                        5, // WATER_SPLASH
                        false,
                        h.x as f32,
                        h.y as f32,
                        h.z as f32,
                        0.2,
                        0.1,
                        0.2,
                        0.1,
                        10,
                        &[],
                    ),
                );
                broadcast_dim(
                    players,
                    h.dimension,
                    &pkt_particles(
                        4, // WATER_BUBBLE
                        false,
                        h.x as f32,
                        h.y as f32,
                        h.z as f32,
                        0.2,
                        0.05,
                        0.2,
                        0.1,
                        8,
                        &[],
                    ),
                );
            }
        } else {
            h.in_water = false;
            h.vx *= 0.92;
            h.vy *= 0.92;
            h.vz *= 0.92;
        }

        // Exact vanilla `EntityTracker.java:93` (`EntityFishHook`: `updateFrequency = 5`, `sendVelocityUpdates = true`):
        // sync position + velocity every 5 ticks (and immediately on water entry/exit or fish bite) so
        // client `EntityFishHook.onUpdate` smoothly integrates physics between syncs instead of stalling
        // permanently at `fishPosRotationIncrements = 3`!
        let dv_sq = (h.vx - prev_vx).powi(2) + (h.vy - prev_vy).powi(2) + (h.vz - prev_vz).powi(2);
        if h.age_ticks.is_multiple_of(5) || h.in_water != prev_in_water || bite_triggered {
            broadcast_dim(
                players,
                h.dimension,
                &pkt_entity_teleport(h.entity_id, h.x, h.y, h.z, 0.0, 0.0, false),
            );
            broadcast_dim(
                players,
                h.dimension,
                &pkt_entity_velocity(h.entity_id, h.vx, h.vy, h.vz),
            );
        } else if dv_sq > 0.02 {
            broadcast_dim(
                players,
                h.dimension,
                &pkt_entity_velocity(h.entity_id, h.vx, h.vy, h.vz),
            );
        }
        survivors.push(h);
    }
    world.fishing_hooks = survivors;
}

