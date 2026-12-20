use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, EnchantmentId, apply_absorption, applied_enchantment_level, armor_points,
    damage_after_blocking, fire_protection_burn_ticks, rolled_damage_after_wear, signed_potion_level,
    total_armor_points,
};
use valkyria_nbt::ItemStack;
use valkyria_physics::entity_physics::ITEM_PLAYER_THROW_PICKUP_DELAY;

use super::movement::PLAYER_SWIM_STATES;
use crate::*;

// ============================================================================
// Survival Vitals, Damage, Death, Respawn & Experience
// ============================================================================

/// Vanilla 1.8.9 XP required to advance from `level` to `level + 1` (`EntityPlayer.xpBarCap`).
#[inline]
pub(crate) fn xp_bar_cap(level: i32) -> i32 {
    if level >= 30 {
        112 + (level - 30) * 9
    } else if level >= 15 {
        37 + (level - 15) * 5
    } else {
        7 + level * 2
    }
}

/// Add XP points to a player (updating `xp_total`, `xp_level`, `xp_bar`, sending `S1F`).
/// Returns `Some((dim, x, y, z, vol))` when vanilla 1.8.9 `EntityPlayer.addExperienceLevel`
/// triggers the every-5-levels `"random.levelup"` broadcast (with 100-tick cooldown).
pub(crate) fn add_player_xp_points(
    player: &mut ConnectedPlayer,
    amount: i32,
) -> Option<(i32, f64, f64, f64, f32)> {
    if amount <= 0 {
        return None;
    }
    let mut levelup_snd = None;
    player.xp_total = player.xp_total.saturating_add(amount);
    let mut rem = amount as f32;
    while rem > 0.0 {
        let cap = xp_bar_cap(player.xp_level).max(1) as f32;
        let needed = (1.0 - player.xp_bar) * cap;
        if rem >= needed {
            rem -= needed;
            player.xp_level += 1;
            player.xp_bar = 0.0;
            if player.xp_level > 0
                && player.xp_level % 5 == 0
                && player.ticks_played.saturating_sub(player.last_xp_sound_tick) >= 100
            {
                let scale = if player.xp_level > 30 {
                    1.0
                } else {
                    player.xp_level as f32 / 30.0
                };
                player.last_xp_sound_tick = player.ticks_played;
                levelup_snd = Some((player.dimension, player.x, player.y, player.z, scale * 0.75));
            }
        } else {
            player.xp_bar = (player.xp_bar + rem / cap).clamp(0.0, 0.9999);
            rem = 0.0;
        }
    }
    player.send(pkt_set_experience(player.xp_bar, player.xp_level, player.xp_total));
    levelup_snd
}

/// Add (or subtract) XP levels on a player and sync via `S1F SetExperience`.
/// Returns `Some((dim, x, y, z, vol))` when vanilla `"random.levelup"` should be broadcast nearby.
pub(crate) fn add_player_xp_levels(
    player: &mut ConnectedPlayer,
    delta_levels: i32,
) -> Option<(i32, f64, f64, f64, f32)> {
    player.xp_level += delta_levels;
    if player.xp_level < 0 {
        player.xp_level = 0;
        player.xp_bar = 0.0;
        player.xp_total = 0;
    }
    player.send(pkt_set_experience(player.xp_bar, player.xp_level, player.xp_total));
    if delta_levels > 0
        && player.xp_level > 0
        && player.xp_level % 5 == 0
        && player.ticks_played.saturating_sub(player.last_xp_sound_tick) >= 100
    {
        let scale = if player.xp_level > 30 {
            1.0
        } else {
            player.xp_level as f32 / 30.0
        };
        player.last_xp_sound_tick = player.ticks_played;
        Some((player.dimension, player.x, player.y, player.z, scale * 0.75))
    } else {
        None
    }
}

/// Snapshot a player's 5 equipment slots (`0` = held, `1..=4` = boots..helmet).
pub(crate) fn current_player_equipment(player: &ConnectedPlayer) -> [Option<ItemStack>; 5] {
    [
        player.held_item().cloned(),
        player.inventory.get(8).cloned().flatten(),
        player.inventory.get(7).cloned().flatten(),
        player.inventory.get(6).cloned().flatten(),
        player.inventory.get(5).cloned().flatten(),
    ]
}

/// Broadcast `S04PacketEntityEquipment` (`slots 0..=4`) to other players in the same dimension
/// whenever held item or armor changes.
pub(crate) fn sync_player_equipment(
    conn_id: u64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let Some(p) = players.get(&conn_id) else {
        return;
    };
    let cur = current_player_equipment(p);
    let entity_id = p.entity_id;
    let dimension = p.dimension;
    let extra = world.player_extra.entry(conn_id).or_default();
    let mut changed_slots: Vec<(i16, Option<ItemStack>)> = Vec::new();
    for slot in 0..5usize {
        if extra.last_sent_equipment[slot] != cur[slot] {
            extra.last_sent_equipment[slot] = cur[slot].clone();
            changed_slots.push((slot as i16, cur[slot].clone()));
        }
    }
    for (slot_id, item_opt) in changed_slots {
        broadcast_dim_except(
            players,
            dimension,
            conn_id,
            &pkt_entity_equipment(entity_id, slot_id, item_opt.as_ref()),
        );
    }
}

/// Compute DataWatcher index 0 entity flag byte for a player.
#[inline]
pub(crate) fn compute_player_flags(
    player: &ConnectedPlayer,
    in_flammable: bool,
    is_wet: bool,
) -> u8 {
    let is_burning = player.fire_ticks > 0
        || ((player.gamemode == 1 || player.gamemode == 3) && in_flammable && !is_wet);
    let mut flags = 0u8;
    if is_burning {
        flags |= 0x01;
    }
    if player.is_sneaking {
        flags |= 0x02;
    }
    if player.is_sprinting {
        flags |= 0x08;
    }
    if player.item_use_start_tick.is_some() {
        flags |= 0x10;
    }
    // Exact vanilla `EntityPlayerMP.updatePotionMetadata` (`EntityPlayerMP.java:900-902`):
    // Spectators are always invisible (`0x20`), in addition to Potion.invisibility (14).
    if player.gamemode == 3 || player.effects.contains_key(&14) {
        flags |= 0x20;
    }
    flags
}

/// Immediately sync player DataWatcher index 0 flags if changed (preserving current burning bit when called outside vitals tick).
pub(crate) fn sync_player_flags_now(
    conn_id: u64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let Some(p) = players.get(&conn_id) else {
        return;
    };
    let entity_id = p.entity_id;
    let dimension = p.dimension;
    let extra = world.player_extra.entry(conn_id).or_default();
    let prev_burning = (extra.synced_flags & 0x01) != 0 && (p.gamemode == 1 || p.gamemode == 3);
    let flags = compute_player_flags(p, prev_burning, false);
    if flags != extra.synced_flags {
        let sprint_changed = (extra.synced_flags ^ flags) & 0x08 != 0;
        extra.synced_flags = flags;
        broadcast_dim(players, dimension, &pkt_entity_metadata_flags(entity_id, flags));
        if sprint_changed {
            broadcast_dim(players, dimension, &pkt_player_movement_speed(p));
        }
    }
}

/// Vanilla 1.8.9 `BlockLiquid.getLiquidHeightPercent(meta)` (`BlockLiquid.java:34-40`).
#[inline]
pub(crate) fn liquid_height_percent(meta: u8) -> f32 {
    let lvl = if meta >= 8 { 0 } else { meta };
    f32::from(lvl + 1) / 9.0_f32
}

/// Exact vanilla 1.8.9 `Entity.isInsideOfMaterial(Material.water)` (`Entity.java:803-816`):
/// returns `true` iff the block at `(floor(x), floor(eye_y), floor(z))` is Water (`8 | 9`)
/// and `eye_y < (by + 1) - (liquid_height_percent(meta) - 1/9)`.
pub(crate) fn is_eye_in_water_in_dim(
    dimension: i32,
    x: f64,
    eye_y: f64,
    z: f64,
    world: &mut ServerWorld,
) -> bool {
    let by = eye_y.floor() as i32;
    if !(0..256).contains(&by) {
        return false;
    }
    let pos = BlockPos::new(x.floor() as i32, by, z.floor() as i32);
    let state = world.get_block_in_dim(dimension, pos);
    let block_id = state >> 4;
    if block_id != 8 && block_id != 9 {
        return false;
    }
    let meta = (state & 0x0F) as u8;
    // Both subtractions are rounded to float by Entity.isInsideOfMaterial.
    let surface_y = (by + 1) as f32 - (liquid_height_percent(meta) - 1.0_f32 / 9.0_f32);
    eye_y < f64::from(surface_y)
}

#[derive(Default)]
struct PlayerContacts {
    water: bool,
    lava: bool,
    flammable: bool,
    cactus: bool,
    web: bool,
}

/// Entity uses three overlapping boxes. Water excludes the lower and upper
/// 0.401 blocks. Lava immersion also insets the sides, but even a graze
/// against lava still counts as fire contact during moveEntity.
fn player_contacts(
    world: &mut ServerWorld,
    dimension: i32,
    px: f64,
    py: f64,
    pz: f64,
) -> PlayerContacts {
    let half = f64::from(0.6_f32) * 0.5;
    let top = py + f64::from(1.8_f32);
    let vertical = f64::from(0.4_f32);
    let side = f64::from(0.1_f32);
    let wide = |c: f64| (c - half + 0.001).floor() as i32..=(c + half - 0.001).floor() as i32;
    let narrow = |c: f64| (c - half + side).floor() as i32..=(c + half - side).floor() as i32;
    let water_y = (py + vertical + 0.001).floor() as i32..=(top - vertical - 0.001).floor() as i32;
    let lava_y = (py + vertical).floor() as i32..=(top - vertical).floor() as i32;
    let mut touch = PlayerContacts::default();
    for y in (py + 0.001).floor() as i32..=(top - 0.001).floor() as i32 {
        for z in wide(pz) {
            for x in wide(px) {
                match world.get_block_in_dim(dimension, BlockPos::new(x, y, z)) >> 4 {
                    8 | 9 => touch.water |= water_y.contains(&y),
                    10 | 11 => {
                        touch.flammable = true;
                        touch.lava |= lava_y.contains(&y)
                            && narrow(px).contains(&x)
                            && narrow(pz).contains(&z);
                    }
                    30 => touch.web = true,
                    51 => touch.flammable = true,
                    81 => touch.cactus = true,
                    _ => {}
                }
            }
        }
    }
    touch
}

pub(crate) fn check_player_fall_aabb(
    world: &mut ServerWorld,
    dimension: i32,
    px: f64,
    py: f64,
    pz: f64,
) -> (bool, bool, bool) {
    let contact = player_contacts(world, dimension, px, py, pz);
    (contact.water, contact.web, contact.lava)
}

/// Build `S20PacketEntityProperties` (`generic.movementSpeed`) for `p` reflecting active Speed (`1`) / Slowness (`2`).
pub(crate) fn pkt_player_movement_speed(player: &ConnectedPlayer) -> WirePacket {
    // Exact vanilla 1.8.9 `PlayerCapabilities.walkSpeed = 0.1F` widens via `f64::from(f32)`
    // (`0.10000000149011612`) in `S20PacketEntityProperties`.
    let base = f64::from(player.walk_speed);
    let speed_amp = player.effects.get(&1).map(|e| e.amplifier);
    let slow_amp = player.effects.get(&2).map(|e| e.amplifier);
    pkt_entity_movement_speed(player.entity_id, base, speed_amp, slow_amp, player.is_sprinting)
}

/// Return `true` when `(px, py, pz)` has open sky above the player's feet/head (for rain extinguish).
fn player_can_see_sky(world: &mut ServerWorld, dimension: i32, px: f64, py: f64, pz: f64) -> bool {
    let bx = px.floor() as i32;
    let bz = pz.floor() as i32;
    let top_check = (py + 1.8).floor() as i32;
    let chunk = world.get_or_generate_chunk_in_dim(dimension, bx >> 4, bz >> 4);
    let highest = chunk.highest_non_air_y(bx.rem_euclid(16) as usize, bz.rem_euclid(16) as usize);
    highest < top_check
}

/// Entity.isEntityInsideOpaqueBlock probes the corners of a box centered
/// on the eyes. Sample only the two endpoints on each axis, even for large
/// mobs whose head spans more than two blocks.
pub(crate) fn is_entity_inside_opaque_block(
    world: &mut ServerWorld,
    dimension: i32,
    [px, py, pz]: [f64; 3],
    width: f32,
    eye_height: f64,
) -> bool {
    fn endpoints(a: f64, b: f64) -> impl Iterator<Item = i32> {
        let lo = a.floor() as i32;
        let hi = b.floor() as i32;
        std::iter::once(lo).chain((lo != hi).then_some(hi))
    }
    // The offsets use Java float arithmetic before widening to double.
    let r = f64::from(0.5 * width * 0.8);
    let dy = f64::from(0.05_f32);
    for z in endpoints(pz - r, pz + r) {
        for x in endpoints(px - r, px + r) {
            for y in endpoints(py - dy + eye_height, py + dy + eye_height) {
                let state = world.get_block_in_dim(dimension, BlockPos::new(x, y, z));
                // Block.isVisuallyOpaque uses blocksMovement && isFullCube.
                // Spawners, ice, portal frames, slime and barriers pass this
                // test even though their rendering opacity is false.
                if matches!(state >> 4, 52 | 79 | 120 | 165 | 166)
                    || valkyria_world::block_props(state).opaque
                {
                    return true;
                }
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn damage_player(
    conn_id: u64,
    raw_amount: f32,
    source: DamageSourceKind,
    death_reason: &str,
    bypass_invuln: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    damage_player_ex(
        conn_id,
        raw_amount,
        source,
        death_reason,
        bypass_invuln,
        world,
        players,
        next_entity_id,
    )
    .0
}

fn equipped_armor(p: &ConnectedPlayer) -> [Option<&ItemStack>; 4] {
    std::array::from_fn(|i| p.inventory.get(i + 5).and_then(Option::as_ref))
}

/// Wear a single piece in the same order as ItemStack.attemptDamageItem.
/// EnchantmentDurability draws the armor gate before its bounded integer roll.
fn wear_armor_piece(
    p: &mut ConnectedPlayer,
    slot: usize,
    amount: i16,
    rng: &mut valkyria_nbt::commands_and_loot::JavaRandom,
) -> bool {
    let Some(Some(piece)) = p.inventory.get_mut(slot) else {
        return false;
    };
    let max_damage = max_tool_durability(piece.item_id);
    if amount <= 0 || max_damage <= 0 || armor_points(piece.item_id) == 0 || is_item_unbreakable(piece) {
        return false;
    }
    let level = applied_enchantment_level(piece, EnchantmentId::Unbreaking);
    let wear = if level > 0 {
        (0..amount)
            .filter(|_| rng.next_float() < 0.6 || rng.next_int(level as u32 + 1) == 0)
            .count() as i16
    } else {
        amount
    };
    if wear == 0 {
        return false;
    }
    piece.damage = piece.damage.saturating_add(wear);
    if piece.damage > max_damage {
        let item_id = piece.item_id;
        p.inventory[slot] = None;
        *p.stats_break_item.entry(item_id).or_insert(0) += 1;
    }
    p.send(pkt_set_slot(0, slot as i16, p.inventory[slot].as_ref()));
    true
}

/// Vanilla 1.8.9 `EntityLivingBase.attackEntityFrom` returning `(was_hurt, play_hurt_effects)`.
/// `play_hurt_effects` is `true` on full hits (`hurtResistantTime <= 10`) and `false` on differential hits,
/// gating knockback/hurt sound/animations (`EntityLivingBase.java:631-684`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn damage_player_ex(
    conn_id: u64,
    raw_amount: f32,
    source: DamageSourceKind,
    death_reason: &str,
    bypass_invuln: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> (bool, bool) {
    if raw_amount <= 0.0 {
        return (false, false);
    }

    let (
        should_die,
        play_hurt_effects,
        applied_damage,
        entity_id,
        pdim,
        px,
        py,
        pz,
        username,
        dropped_stacks,
        drop_xp,
        abs_sync,
        armor_changed,
    ) = {
        let Some(p) = players.get_mut(&conn_id) else {
            return (false, false);
        };
        if p.is_dead {
            return (false, false);
        }
        // Creative/Spectator are invulnerable except to Void (/kill or void).
        if !bypass_invuln
            && (p.gamemode == 1 || p.gamemode == 3)
            && source != DamageSourceKind::Void
        {
            return (false, false);
        }
        // Respawn invulnerability grace period (`EntityPlayerMP.respawnInvulnerabilityTicks`).
        if !bypass_invuln
            && source != DamageSourceKind::Void
            && world
                .player_extra
                .get(&conn_id)
                .is_some_and(|ex| ex.respawn_invuln_ticks > 0)
        {
            return (false, false);
        }
        // Fire Resistance (effect 12) blocks fire, lava & fire-projectile damage BEFORE hurtResistantTime!
        if matches!(
            source,
            DamageSourceKind::FireOrLava
                | DamageSourceKind::OnFire
                | DamageSourceKind::FireProjectile
        ) && p.effects.contains_key(&12)
        {
            return (false, false);
        }

        // Even a helmet broken by the initial falling-block impact contributes
        // its base points to this hit. Its enchantments will no longer apply.
        let base_armor = total_armor_points(&equipped_armor(p));
        let mut raw_amount = raw_amount;
        let mut any_armor_changed = false;
        let is_anvil_or_falling_block = death_reason.contains("falling anvil")
            || death_reason.contains("falling block");
        if !bypass_invuln
            && is_anvil_or_falling_block
            && p.inventory.get(5).is_some_and(Option::is_some)
        {
            if matches!(p.gamemode, 0 | 2) {
                let wear = (raw_amount * 4.0 + world.rng.next_float() * raw_amount * 2.0) as i16;
                any_armor_changed |= wear_armor_piece(p, 5, wear, &mut world.rng);
            }
            raw_amount *= 0.75;
        }

        // Vanilla 1.8.9 `EntityLivingBase.attackEntityFrom` hurtResistantTime (20 ticks) + lastDamage delta.
        let mut effective_raw = raw_amount;
        let mut play_hurt = true;
        if !bypass_invuln {
            let extra = world.player_extra.entry(conn_id).or_default();
            if p.hurt_resistant_ticks > 10 {
                if raw_amount <= extra.last_damage {
                    return (false, false);
                }
                effective_raw = raw_amount - extra.last_damage;
                extra.last_damage = raw_amount;
                play_hurt = false;
            } else {
                extra.last_damage = raw_amount;
                p.hurt_resistant_ticks = 20;
            }
        }

        let is_sword_blocking = p.item_use_start_tick.is_some()
            && p.held_item()
                .is_some_and(|st| valkyria_nbt::is_sword(st.item_id));
        let final_damage = if bypass_invuln || source == DamageSourceKind::Void {
            effective_raw
        } else {
            let after_blocking = damage_after_blocking(effective_raw, source, is_sword_blocking);
            // InventoryPlayer.damageArmor runs before Resistance and Protection.
            // Boots come first in Java's armorInventory, helmet last.
            if matches!(p.gamemode, 0 | 2) && !source.bypasses_armor() {
                let wear = (after_blocking / 4.0).floor().max(1.0) as i16;
                for slot in (5..=8).rev() {
                    any_armor_changed |= wear_armor_piece(p, slot, wear, &mut world.rng);
                }
            }
            let resistance_level = p
                .effects
                .get(&11)
                .map(|e| signed_potion_level(e.amplifier))
                .unwrap_or(0);
            rolled_damage_after_wear(
                after_blocking,
                base_armor,
                &equipped_armor(p),
                source,
                resistance_level,
                &mut world.rng,
            )
        };

        // Apply Absorption (`Potion.absorption`, id 22) BEFORE deducting `p.health` (including Void!).
        let mut remaining_damage = final_damage.max(0.0);
        let mut abs_sync_val: Option<f32> = None;
        if !bypass_invuln && remaining_damage > 0.0 {
            let extra = world.player_extra.entry(conn_id).or_default();
            if extra.absorption_amount > 0.0 {
                let (rem, new_abs) = apply_absorption(remaining_damage, extra.absorption_amount);
                remaining_damage = rem;
                extra.absorption_amount = new_abs;
                abs_sync_val = Some(new_abs);
            }
        }

        p.health = (p.health - remaining_damage).max(0.0);
        // Exact vanilla `EntityPlayer.damageEntity` (`EntityPlayer.java:1032`):
        // record `stat.damageTaken` in tenths of a heart (`Math.round(dmg * 10.0F)`).
        if remaining_damage > 0.0 && remaining_damage < 3.4028235e37 {
            p.add_stat("stat.damageTaken", (remaining_damage * 10.0).round() as i32);
        }
        // Exact vanilla `EntityPlayer.damageEntity`: only add 0.3 exhaustion on non-armor-bypassing damage
        // that actually passes Absorption (`remaining_damage > 0.0`).
        if !bypass_invuln && !source.bypasses_armor() && remaining_damage > 0.0 {
            p.add_exhaustion(0.3);
        }
        p.send(pkt_update_health(p.health, p.food, p.saturation));

        let died = p.health <= 0.0;
        let mut drops = Vec::new();
        let mut xp_to_drop = 0i32;
        if died {
            p.is_dead = true;
            p.add_stat("stat.deaths", 1);
            p.stats_general.remove("stat.timeSinceDeath");
            p.fire_ticks = 0;
            p.fall_distance = 0.0;
            let extra = world.player_extra.entry(conn_id).or_default();
            if extra.absorption_amount > 0.0 {
                extra.absorption_amount = 0.0;
                abs_sync_val = Some(0.0);
            }
            if !world.gamerules.keep_inventory {
                // Never drop virtual 2x2 crafting preview slot 0 (K-P0-2).
                if let Some(s0) = p.inventory.get_mut(0) {
                    *s0 = None;
                }
                for slot in p.inventory.iter_mut().skip(1) {
                    if let Some(st) = slot.take() {
                        drops.push(st);
                    }
                }
                if let Some(cur) = p.cursor.take() {
                    drops.push(cur);
                }
                p.send(pkt_window_items(0, &p.inventory));
                p.send(pkt_set_slot(-1, -1, None));
                xp_to_drop = (p.xp_level * 7).min(100);
                p.xp_level = 0;
                p.xp_total = 0;
                p.xp_bar = 0.0;
                p.send(pkt_set_experience(0.0, 0, 0));
            }
        }
        (
            died,
            play_hurt,
            final_damage,
            p.entity_id,
            p.dimension,
            p.x,
            p.y,
            p.z,
            p.username.clone(),
            drops,
            xp_to_drop,
            abs_sync_val,
            any_armor_changed,
        )
    };

    if let Some(new_abs) = abs_sync {
        broadcast_dim(
            players,
            pdim,
            &pkt_entity_metadata_absorption(entity_id, new_abs),
        );
    }
    // Vanilla `EntityPlayer.attackEntityFrom`: wake up immediately if damaged while sleeping!
    if players.get(&conn_id).is_some_and(|p| p.sleeping) {
        wake_player_from_bed(conn_id, world, players);
    }
    if armor_changed {
        sync_player_equipment(conn_id, world, players);
    }

    let _ = applied_damage;
    if play_hurt_effects {
        if !should_die {
            broadcast_dim(players, pdim, &pkt_entity_status(entity_id, 2));
            // Vanilla `EntityLivingBase.attackEntityFrom` (`EntityLivingBase.java:698-702`):
            // play `"game.player.hurt"` to nearby players (victim plays it locally via `S19(2)`).
            let hpitch = 1.0 + (world.rng.next_float() - world.rng.next_float()) * 0.2;
            broadcast_sound_near_except(
                players,
                pdim,
                conn_id,
                "game.player.hurt",
                px,
                py,
                pz,
                1.0,
                hpitch,
            );
        }
        // Vanilla `EntityLivingBase.fall`: threshold uses raw fall damage (> 4), and Ender Pearl
        // calls `attackEntityFrom(DamageSource.fall, 5.0F)` directly without fall crunch sound.
        if source == DamageSourceKind::Fall && death_reason != "hit the ground too hard" {
            let fall_snd = if raw_amount > 4.0 {
                "game.player.hurt.fall.big"
            } else {
                "game.player.hurt.fall.small"
            };
            broadcast_sound_near_except(players, pdim, conn_id, fall_snd, px, py, pz, 1.0, 1.0);
        }
    }

    if should_die {
        // Vanilla `EntityLivingBase.java:686-698`: death sound is EXCLUSIVE with hurt sound on lethal hit!
        broadcast_dim(players, pdim, &pkt_entity_status(entity_id, 3));
        if play_hurt_effects {
            let pitch = 1.0 + (world.rng.next_float() - world.rng.next_float()) * 0.2;
            broadcast_sound_near_except(
                players,
                pdim,
                conn_id,
                "game.player.die",
                px,
                py,
                pz,
                1.0,
                pitch,
            );
        }
        let death_msg = format!("{username} {death_reason}");
        if let Some(p) = players.get(&conn_id) {
            p.send(pkt_combat_event_died(entity_id, -1, &death_msg));
        }
        if world.gamerules.show_death_messages {
            // Exact vanilla 1.8.9 `EntityPlayerMP.onDeath` (`EntityPlayerMP.java:368-386`):
            // respect `ScorePlayerTeam.getDeathMessageVisibility()` (`always`, `never`,
            // `hideForOtherTeams`, `hideForOwnTeam`).
            let victim_team = world
                .teams
                .iter()
                .find(|(_, t)| t.members.contains(&username))
                .map(|(k, t)| (k.as_str(), t.death_message_visibility.as_str()));
            let death_pkt = pkt_chat_text(&death_msg, None, 0);
            match victim_team {
                Some((_, "never")) => {}
                Some((vtname, "hideForOtherTeams")) => {
                    for p in players.values() {
                        let on_same = world
                            .teams
                            .get(vtname)
                            .is_some_and(|t| t.members.contains(&p.username));
                        if on_same {
                            p.send(death_pkt.clone());
                        }
                    }
                }
                Some((vtname, "hideForOwnTeam")) => {
                    for p in players.values() {
                        let on_same = world
                            .teams
                            .get(vtname)
                            .is_some_and(|t| t.members.contains(&p.username));
                        if !on_same {
                            p.send(death_pkt.clone());
                        }
                    }
                }
                _ => broadcast_all(players, &death_pkt),
            }
        }
        let killer_conn = on_player_death_scoreboards(conn_id, world, players);
        if let Some(kconn) = killer_conn {
            if let Some(kp) = players.get_mut(&kconn) {
                kp.add_stat("stat.playerKills", 1);
            }
        } else if let Some((VanillaAiTarget::Mob(meid), rem)) =
            world.player_last_hurt_by_mob.get(&conn_id).copied()
            && rem > 0
            && let Some(mtype) = world
                .mobs
                .iter()
                .find(|m| m.entity_id == meid)
                .map(|m| m.mob_type)
            && let Some(spec) = mob_spec(mtype)
            && let Some(vp) = players.get_mut(&conn_id)
        {
            *vp.stats_killed_by
                .entry(spec.name.to_string())
                .or_insert(0) += 1;
        }
        sync_player_flags_now(conn_id, world, players);
        for stack in dropped_stacks {
            spawn_dropped_item_at_in_dim(
                pdim,
                px,
                py + 0.5,
                pz,
                stack,
                ITEM_PLAYER_THROW_PICKUP_DELAY as u16,
                world,
                players,
                next_entity_id,
            );
        }
        if drop_xp > 0 {
            spawn_xp_orb_in_dim(
                pdim,
                px,
                py + 0.5,
                pz,
                drop_xp as i16,
                world,
                players,
                next_entity_id,
            );
        }
    }
    sync_player_health_scoreboard(conn_id, world, players);
    (true, play_hurt_effects)
}

/// Exact vanilla 1.8.9 `EntityPlayer.wakeUpPlayer` (`EntityPlayer.java:1169-1191`):
/// clears bed `OCCUPIED` bit, places the waking player at `BlockBed.getSafeExitLocation`
/// (fallback `bed_pos.up()`) at `(x + 0.5, y + 0.1, z + 0.5)` with `S08`, and broadcasts `S0B(eid, 2)`.
pub(crate) fn wake_player_from_bed(
    conn_id: u64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    let wake_info = if let Some(p) = players.get_mut(&conn_id) {
        let bpos = p.sleep_bed_pos.take();
        p.sleeping = false;
        p.sleep_timer = 0;
        Some((p.entity_id, p.dimension, p.yaw, p.pitch, bpos))
    } else {
        None
    };
    if let Some((eid, dim, yaw, pitch, bpos_opt)) = wake_info {
        if let Some(bpos) = bpos_opt {
            let block_state = world.get_block_in_dim(dim, bpos);
            if (block_state >> 4) == 26 {
                if (block_state & 4) != 0 {
                    world.set_block_in_dim(dim, bpos, block_state & !4);
                }
                let exit = if dim == 0 {
                    find_safe_bed_respawn(bpos, world)
                        .unwrap_or_else(|| BlockPos::new(bpos.x, bpos.y + 1, bpos.z))
                } else {
                    BlockPos::new(bpos.x, bpos.y + 1, bpos.z)
                };
                if let Some(p) = players.get_mut(&conn_id) {
                    p.x = f64::from(exit.x) + 0.5;
                    p.y = f64::from(exit.y) + 0.1;
                    p.z = f64::from(exit.z) + 0.5;
                    p.send(pkt_player_pos_look(p.x, p.y, p.z, yaw, pitch, 0));
                }
            }
        }
        broadcast_dim(players, dim, &pkt_entity_animation(eid, 2));
    }
}

/// Vanilla 1.8.9 100-tick bed sleep timer & Overworld all-players-asleep morning skip
/// (`EntityPlayer.onUpdate` + `WorldServer.areAllPlayersAsleep` / `wakeAllPlayers`).
pub(crate) fn tick_player_sleeping(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    let daytime = world.time_of_day.rem_euclid(24_000);
    let can_sleep_now = (12_541..=23_458).contains(&daytime) || world.weather == WeatherKind::Thunder;

    // 1. Advance `sleep_timer` (clamped at 100) and wake any player whose bed broke / died / daytime arrived.
    let mut forced_wakes: Vec<u64> = Vec::new();
    for p in players.values_mut() {
        if !p.sleeping {
            continue;
        }
        let bed_intact = p.sleep_bed_pos.is_some_and(|bed_pos| {
            p.dimension == 0 && (world.get_block_in_dim(0, bed_pos) >> 4) == 26
        });
        if p.is_dead || p.dimension != 0 || !bed_intact || !can_sleep_now {
            forced_wakes.push(p.conn_id);
        } else {
            p.sleep_timer = p.sleep_timer.saturating_add(1).min(100);
        }
    }
    for cid in forced_wakes {
        wake_player_from_bed(cid, world, players);
    }

    // 2. Check if at least 1 Overworld non-spectator player exists AND all of them are fully asleep (`sleep_timer >= 100`).
    let mut overworld_non_spec = 0usize;
    let mut fully_asleep = 0usize;
    for p in players.values() {
        if p.dimension == 0 && p.gamemode != 3 && !p.is_dead {
            overworld_non_spec += 1;
            if p.sleeping && p.sleep_timer >= 100 {
                fully_asleep += 1;
            }
        }
    }
    if overworld_non_spec > 0 && fully_asleep == overworld_non_spec {
        if world.gamerules.do_daylight_cycle {
            let next_day = (world.time_of_day.div_euclid(24_000) + 1) * 24_000;
            world.time_of_day = next_day;
        }
        broadcast_all(
            players,
            &pkt_time_update_with_cycle(
                world.world_age,
                world.time_of_day,
                world.gamerules.do_daylight_cycle,
            ),
        );
        if world.weather != WeatherKind::Clear {
            world.weather = WeatherKind::Clear;
            for p in players.values() {
                if p.dimension == 0 {
                    send_weather_to_player(p, WeatherKind::Clear);
                }
            }
        }
        let woken: Vec<u64> = players
            .values()
            .filter(|p| p.dimension == 0 && p.sleeping)
            .map(|p| p.conn_id)
            .collect();
        for cid in woken {
            wake_player_from_bed(cid, world, players);
        }
    }
}

pub(crate) fn tick_player_vitals(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let conn_ids: Vec<u64> = players.keys().copied().collect();
    let world_age = world.world_age;
    let difficulty = world.config.difficulty;
    let natural_regen = world.gamerules.natural_regeneration;

    for conn_id in conn_ids {
        let mut pending_damage: Vec<(f32, DamageSourceKind, &'static str, bool)> = Vec::new();
        let mut expired_effects: Vec<(i32, i32, i8)> = Vec::new();
        let mut flags_to_broadcast: Option<(i32, i32, u8)> = None;
        let mut fizz_sound: Option<(i32, f64, f64, f64, f32)> = None;
        let mut cauldron_extinguish: Option<(i32, BlockPos, u16)> = None;
        let mut abs_clear: Option<(i32, i32)> = None;
        let mut max_hp_sync: Option<(i32, i32, f64)> = None;
        let mut move_speed_sync: Option<(i32, WirePacket)> = None;
        let mut arrow_count_sync: Option<(i32, i32, u8)> = None;
        let mut pending_portal_teleport: Option<u16> = None;
        let mut pending_underwater_dismount: Option<i32> = None;

        // Exact vanilla `EntityPlayerMP.onUpdate` (`EntityPlayerMP.java:271-282`):
        // keep Spectator attached to `spectating_entity_id`, detaching via `S43(self_eid)`
        // when sneaking or when the spectated target dies / leaves the dimension!
        if let Some(spec_tid) = world
            .player_extra
            .get(&conn_id)
            .and_then(|ex| ex.spectating_entity_id)
            && let Some((self_eid, sdim, is_spec, is_sneak)) = players
                .get(&conn_id)
                .map(|p| (p.entity_id, p.dimension, p.gamemode == 3, p.is_sneaking))
        {
            let target_pose = if is_spec && !is_sneak {
                players
                    .values()
                    .find(|op| op.entity_id == spec_tid && op.dimension == sdim && !op.is_dead)
                    .map(|op| (op.x, op.y, op.z, op.yaw, op.pitch))
                    .or_else(|| {
                        world
                            .mobs
                            .iter()
                            .find(|m| m.entity_id == spec_tid && m.dimension == sdim && m.hp > 0.0)
                            .map(|m| (m.x, m.y, m.z, m.yaw, m.pitch))
                    })
            } else {
                None
            };
            if let Some((tx, ty, tz, tyaw, tpitch)) = target_pose {
                if let Some(p) = players.get_mut(&conn_id) {
                    p.x = tx;
                    p.y = ty;
                    p.z = tz;
                    p.yaw = tyaw;
                    p.pitch = tpitch;
                }
            } else {
                if let Some(ex) = world.player_extra.get_mut(&conn_id) {
                    ex.spectating_entity_id = None;
                }
                if let Some(p) = players.get(&conn_id) {
                    p.send(pkt_camera(self_eid));
                }
            }
        }

        {
            if let Some(ex) = world.player_extra.get_mut(&conn_id)
                && ex.respawn_invuln_ticks > 0
            {
                ex.respawn_invuln_ticks -= 1;
            }

            let Some(p) = players.get_mut(&conn_id) else {
                continue;
            };
            if p.hurt_resistant_ticks > 0 {
                p.hurt_resistant_ticks -= 1;
            }
            // Vanilla `EntityLivingBase.onUpdate` (`EntityLivingBase.java:1235-1245`): DW 9 stuck arrow decay every `20 * (30 - count)` ticks!
            if !p.is_dead
                && let Some(ex) = world.player_extra.get_mut(&conn_id)
                && ex.arrow_count > 0
            {
                if ex.arrow_hit_timer <= 0 {
                    ex.arrow_hit_timer = 20 * (30 - i32::from(ex.arrow_count));
                }
                ex.arrow_hit_timer -= 1;
                if ex.arrow_hit_timer <= 0 {
                    ex.arrow_count = ex.arrow_count.saturating_sub(1);
                    arrow_count_sync = Some((p.entity_id, p.dimension, ex.arrow_count));
                }
            }
            // Vanilla 1.8.9 `Entity.onEntityUpdate` & `Entity.setPortal` (`Entity.java:232-267`, `EntityPlayer.java:279-296`):
            // - While standing in Nether Portal (`90`) with active `portal_cooldown > 0`, refresh `portal_cooldown = 10`
            //   so players never involuntarily bounce back while standing inside the arrival portal!
            // - Once `portal_cooldown == 0`, Creative (`gamemode == 1`) teleports immediately (`>= 0`), while
            //   Survival/Adventure (`gamemode != 1`) increments `in_portal_ticks` each tick until `>= 80` (4 seconds).
            let portal_feet_pos = BlockPos::new(
                p.x.floor() as i32,
                p.y.floor() as i32,
                p.z.floor() as i32,
            );
            let in_nether_portal = !p.is_dead
                && p.gamemode != 3
                && (0..256).contains(&portal_feet_pos.y)
                && (world.get_block_in_dim(p.dimension, portal_feet_pos) >> 4) == 90;
            if in_nether_portal {
                if p.portal_cooldown > 0 {
                    p.portal_cooldown = 10;
                    world.player_extra.entry(conn_id).or_default().in_portal_ticks = 0;
                } else if p.gamemode == 1 {
                    world.player_extra.entry(conn_id).or_default().in_portal_ticks = 0;
                    pending_portal_teleport = Some(90);
                } else {
                    let ex = world.player_extra.entry(conn_id).or_default();
                    ex.in_portal_ticks = ex.in_portal_ticks.saturating_add(1);
                    if ex.in_portal_ticks >= 80 {
                        ex.in_portal_ticks = 0;
                        pending_portal_teleport = Some(90);
                    }
                }
            } else {
                if p.portal_cooldown > 0 {
                    p.portal_cooldown -= 1;
                }
                if let Some(ex) = world.player_extra.get_mut(&conn_id) {
                    ex.in_portal_ticks = 0;
                }
            }

            // EntityLivingBase samples breathing before updating potion durations.
            let has_water_breathing = p.effects.contains_key(&13);
            let eid = p.entity_id;
            let pdim = p.dimension;
            let mut poison_tick = false;
            let mut wither_tick = false;
            let mut regen_tick = false;
            let mut instant_heal_amp: Option<u8> = None;
            let mut instant_harm_amp: Option<u8> = None;
            let mut hunger_amp: Option<u8> = None;
            let mut saturation_amp: Option<u8> = None;
            let mut absorption_expired = false;
            let mut health_boost_expired = false;
            let mut move_speed_expired = false;

            p.effects.retain(|&effect_id, eff| {
                // Vanilla `PotionEffect.onUpdate`: check `isReady(duration, amplifier)` BEFORE decrementing!
                if !p.is_dead && eff.duration > 0 {
                    match effect_id {
                        6 => {
                            // Instant Health
                            instant_heal_amp = Some(eff.amplifier);
                        }
                        7 => {
                            // Instant Damage
                            instant_harm_amp = Some(eff.amplifier);
                        }
                        10 => {
                            // Regeneration (`Potion.isReady`, `Potion.java:149-152`: Java 32-bit `50 >> amp`)
                            let k = 50i32.wrapping_shr(u32::from(eff.amplifier & 31));
                            if k <= 0 || eff.duration % k == 0 {
                                regen_tick = true;
                            }
                        }
                        17 => {
                            // Hunger
                            hunger_amp = Some(eff.amplifier);
                        }
                        19 => {
                            // Poison (`Potion.isReady`, `Potion.java:153-156`: Java 32-bit `25 >> amp`, stops at 1.0 health)
                            let k = 25i32.wrapping_shr(u32::from(eff.amplifier & 31));
                            if k <= 0 || eff.duration % k == 0 {
                                poison_tick = true;
                            }
                        }
                        20 => {
                            // Wither (`Potion.isReady`, `Potion.java:157-160`: Java 32-bit `40 >> amp`, can kill)
                            let k = 40i32.wrapping_shr(u32::from(eff.amplifier & 31));
                            if k <= 0 || eff.duration % k == 0 {
                                wither_tick = true;
                            }
                        }
                        23 => {
                            // Saturation
                            saturation_amp = Some(eff.amplifier);
                        }
                        _ => {}
                    }
                }
                eff.duration -= 1;
                if eff.duration <= 0 {
                    if effect_id == 22 {
                        absorption_expired = true;
                    } else if effect_id == 21 {
                        health_boost_expired = true;
                    } else if effect_id == 1 || effect_id == 2 {
                        move_speed_expired = true;
                    }
                    expired_effects.push((eid, pdim, effect_id as i8));
                    false
                } else {
                    true
                }
            });

            if move_speed_expired {
                move_speed_sync = Some((pdim, pkt_player_movement_speed(p)));
            }

            if absorption_expired {
                let extra = world.player_extra.entry(conn_id).or_default();
                if extra.absorption_amount > 0.0 {
                    extra.absorption_amount = 0.0;
                    abs_clear = Some((eid, pdim));
                }
            }

            if p.is_dead {
                // Skip survival hazards while waiting for respawn.
                continue;
            }

            let max_hp = player_max_health(p);
            let mut vitals_changed = false;
            if health_boost_expired {
                max_hp_sync = Some((eid, pdim, f64::from(max_hp)));
                if p.health > max_hp {
                    p.health = max_hp;
                    vitals_changed = true;
                }
            }
            if regen_tick && p.health < max_hp {
                p.health = (p.health + 1.0).min(max_hp);
                vitals_changed = true;
            }
            if let Some(amp) = instant_heal_amp {
                let heal = (4i32.wrapping_shl(u32::from(amp & 31))).max(0) as f32;
                if heal > 0.0 && p.health < max_hp {
                    p.health = (p.health + heal).min(max_hp);
                    vitals_changed = true;
                }
            }
            if let Some(amp) = instant_harm_amp {
                let dmg = (6i32.wrapping_shl(u32::from(amp & 31))).max(0) as f32;
                if dmg > 0.0 {
                    pending_damage.push((dmg, DamageSourceKind::Magic, "was killed by magic", false));
                }
            }
            if let Some(amp) = saturation_amp {
                let add_food = i32::from(amp.saturating_add(1));
                p.food = (p.food + add_food).min(20);
                p.saturation = (p.saturation + 2.0 * (add_food as f32)).min(p.food as f32);
                vitals_changed = true;
            }
            if let Some(amp) = hunger_amp
                && (p.gamemode == 0 || p.gamemode == 2)
            {
                p.add_exhaustion(0.025 * f32::from(amp.saturating_add(1)));
            }
            if poison_tick && p.health > 1.0 && (p.gamemode == 0 || p.gamemode == 2) {
                pending_damage.push((1.0, DamageSourceKind::Magic, "died of poison", false));
            }
            if wither_tick && (p.gamemode == 0 || p.gamemode == 2) {
                pending_damage.push((
                    1.0,
                    DamageSourceKind::DrownOrSuffocation,
                    "withered away",
                    false,
                ));
            }

            let px = p.x;
            let py = p.y;
            let pz = p.z;
            let dim = p.dimension;
            let is_survival_like = p.gamemode == 0 || p.gamemode == 2;

            // 1. Void damage (`y < -64.0`) applies to ALL players including Creative/Spectator (`DamageSource.outOfWorld`),
            // naturally rate-limited by 10-tick `hurtResistantTime` and respecting Absorption (`Entity.kill()`).
            if py < -64.0 {
                pending_damage.push((
                    4.0,
                    DamageSourceKind::Void,
                    "fell out of the world",
                    false,
                ));
            }

            // 2. AABB-contracted Fire / Lava / Water / Cactus & Rain extinguish for ALL players!
            let contact = player_contacts(world, dim, px, py, pz);
            let in_water = contact.water;
            let in_lava = contact.lava;
            let in_cactus = contact.cactus;
            let in_rain = dim == 0
                && world.weather != WeatherKind::Clear
                && player_can_see_sky(world, dim, px, py, pz);
            let is_wet = in_water || in_rain;
            let in_flammable = contact.flammable;
            // handleWaterMovement runs before the periodic onFire damage.
            if in_water {
                p.fire_ticks = 0;
                p.fall_distance = 0.0;
            }

            let max_fire_prot = (5..=8usize)
                .filter_map(|si| p.inventory.get(si).and_then(|s| s.as_ref()))
                .map(|st| applied_enchantment_level(st, EnchantmentId::FireProtection))
                .max()
                .unwrap_or(0);

            // Vanilla `Entity.java:280-286`: `onEntityUpdate` ticks active `fire` and deals armor-bypassing
            // `DamageSource.onFire` on `fire % 20 == 0` BEFORE `moveEntity` fire-block increments.
            if p.fire_ticks > 0 {
                if p.fire_ticks % 20 == 0 && is_survival_like {
                    pending_damage.push((
                        1.0,
                        DamageSourceKind::OnFire,
                        "burned to death",
                        false,
                    ));
                }
                p.fire_ticks -= 1;
            }

            if in_lava {
                p.fall_distance *= 0.5;
                let burn_ticks = fire_protection_burn_ticks(300, max_fire_prot) as i16;
                if p.fire_ticks < burn_ticks {
                    p.fire_ticks = burn_ticks;
                }
                if is_survival_like {
                    pending_damage.push((
                        4.0,
                        DamageSourceKind::FireOrLava,
                        "tried to swim in lava",
                        false,
                    ));
                }
            }
            if in_flammable {
                // Vanilla `Entity.java:591-600` + `EntityPlayer.java:125`: 20-tick `fireResistance` grace period;
                // increment `fire_ticks` by 1 each tick (setting to `setFire(8)` when reaching 0).
                if !is_wet {
                    p.fire_ticks = p.fire_ticks.saturating_add(1);
                    if p.fire_ticks == 0 {
                        let burn_ticks = fire_protection_burn_ticks(160, max_fire_prot) as i16;
                        p.fire_ticks = burn_ticks;
                    }
                }
                if !in_lava && is_survival_like {
                    pending_damage.push((
                        1.0,
                        DamageSourceKind::FireOrLava,
                        "went up in flames",
                        false,
                    ));
                }
            } else if p.fire_ticks <= 0 {
                p.fire_ticks = -20;
            }

            if is_wet && p.fire_ticks > 0 {
                let pitch = 1.6 + (world.rng.next_double() - world.rng.next_double()) as f32 * 0.4;
                fizz_sound = Some((dim, px, py, pz, pitch));
                p.fire_ticks = -20;
            }
            // Vanilla `BlockCauldron.onEntityCollidedWithBlock` (`BlockCauldron.java:67-74`):
            // burning player stepping into a water-filled Cauldron (`118`, level > 0) is extinguished & lowers level by 1!
            if p.fire_ticks > 0 {
                let cbp = BlockPos::new(px.floor() as i32, py.floor() as i32, pz.floor() as i32);
                if (0..256).contains(&cbp.y) {
                    let cst = world.get_block_in_dim(dim, cbp);
                    if (cst >> 4) == 118 {
                        let clvl = cst & 0x0F;
                        let water_top = f64::from(cbp.y) + (6.0 + 3.0 * f64::from(clvl)) / 16.0;
                        if clvl > 0 && py <= water_top {
                            p.fire_ticks = -20;
                            let new_cst = (118 << 4) | (clvl - 1);
                            world.set_block_in_dim(dim, cbp, new_cst);
                            cauldron_extinguish = Some((dim, cbp, new_cst));
                        }
                    }
                }
            }

            // Compute DataWatcher index 0 flag byte BEFORE Creative/Spectator extinguish!
            let flags = compute_player_flags(p, in_flammable, is_wet);
            {
                let extra = world.player_extra.entry(conn_id).or_default();
                if flags != extra.synced_flags {
                    extra.synced_flags = flags;
                    flags_to_broadcast = Some((eid, dim, flags));
                }
            }

            // Creative (1) and Spectator (3) extinguish fire after flag update & skip survival-only hazards.
            if !is_survival_like {
                p.air_ticks = 300;
                p.fire_ticks = 0;
                let extra = world.player_extra.entry(conn_id).or_default();
                if extra.synced_air != 300 {
                    extra.synced_air = 300;
                    p.send(pkt_entity_metadata_air(eid, 300));
                }
                if vitals_changed {
                    p.send(pkt_update_health(p.health, p.food, p.saturation));
                }
                continue;
            }

            let eye_h = p.eye_height();
            let eye_y = py + eye_h;
            let eye_submerged_water = is_eye_in_water_in_dim(dim, px, eye_y, pz, world);

            // 3. Suffocation (`EntityPlayer.isEntityInsideOpaqueBlock` skips sleeping players, `EntityPlayer.java:1221`)
            //    or WorldBorder damage (`EntityLivingBase.java:184-191`).
            if !p.sleeping && is_entity_inside_opaque_block(world, dim, [px, py, pz], 0.6, eye_h) {
                pending_damage.push((
                    1.0,
                    DamageSourceKind::DrownOrSuffocation,
                    "suffocated in a wall",
                    false,
                ));
            } else {
                // Exact vanilla 1.8.9 `WorldBorder.getClosestDistance(double x, double z)` (`WorldBorder.java:63-70`):
                // clamp `minX/maxX/minZ/maxZ` to `±29_999_984.0` before computing closest wall distance.
                let half = world.world_border.current_diameter() * 0.5;
                let (wb_cx, wb_cz) = world.world_border.center_for_dim(dim);
                let min_x = (wb_cx - half).max(-29_999_984.0);
                let max_x = (wb_cx + half).min(29_999_984.0);
                let min_z = (wb_cz - half).max(-29_999_984.0);
                let max_z = (wb_cz + half).min(29_999_984.0);
                let closest = (pz - min_z)
                    .min(max_z - pz)
                    .min(px - min_x)
                    .min(max_x - px);
                if closest < 0.0 {
                    let excess = closest + world.world_border.damage_buffer;
                    if excess < 0.0 {
                        let wb_dmg =
                            ((-excess * world.world_border.damage_per_block).floor() as i32).max(1)
                                as f32;
                        pending_damage.push((
                            wb_dmg,
                            DamageSourceKind::DrownOrSuffocation,
                            "suffocated in a wall",
                            false,
                        ));
                    }
                }
            }

            // 4. Cactus (81) contact damage: vanilla `Entity.doBlockCollisions` contracted AABB (`±0.299` XZ, `+0.001..+1.799` Y).
            if in_cactus && p.hurt_resistant_ticks <= 10 {
                pending_damage.push((
                    1.0,
                    DamageSourceKind::Melee,
                    "was pricked to death",
                    false,
                ));
            }

            // 5. Drowning: exact vanilla `Entity.isInsideOfMaterial(Material.water)` surface height,
            // with Respiration helmet check & S1C index 1 Short air sync.
            if eye_submerged_water {
                if !has_water_breathing {
                    // Vanilla `EnchantmentHelper.getRespiration` (`EnchantmentHelper.java:181-187`):
                    // scans all 4 armor slots (`player.getInventory()` = `armorInventory`, slots `5..=8`).
                    let respiration_lvl = (5..=8usize)
                        .filter_map(|si| p.inventory.get(si).and_then(|s| s.as_ref()))
                        .map(|st| applied_enchantment_level(st, EnchantmentId::Respiration).max(0))
                        .max()
                        .unwrap_or(0);
                    let keep_air = respiration_lvl > 0
                        && world.rng.next_int((respiration_lvl + 1) as u32) > 0;
                    if !keep_air {
                        p.air_ticks -= 1;
                    }
                    if p.air_ticks <= -20 {
                        p.air_ticks = 0;
                        pending_damage.push((
                            2.0,
                            DamageSourceKind::DrownOrSuffocation,
                            "drowned",
                            false,
                        ));
                    }
                }
                // Exact vanilla `EntityLivingBase.onEntityUpdate` (`EntityLivingBase.java:220-222`):
                // riding a living mount (Horse / Pig — NOT Boat/Minecart!) with eyes submerged in water
                // forces immediate dismount!
                if let Some(rid) = p.riding_entity_id
                    && world.mobs.iter().any(|m| m.entity_id == rid)
                {
                    pending_underwater_dismount = Some(rid);
                }
            } else {
                p.air_ticks = 300;
            }
            {
                let extra = world.player_extra.entry(conn_id).or_default();
                if p.air_ticks != extra.synced_air {
                    extra.synced_air = p.air_ticks;
                    p.send(pkt_entity_metadata_air(eid, p.air_ticks));
                }
            }

            // 6. Exhaustion -> saturation/food drain & Natural Regen / Peaceful / Starvation
            // Vanilla `FoodStats.java:32,87`: single `if (foodExhaustionLevel > 4.0F)` per tick, capped at 40.0.
            p.food_exhaustion = p.food_exhaustion.min(40.0);
            if p.food_exhaustion > 4.0 {
                p.food_exhaustion -= 4.0;
                if p.saturation > 0.0 {
                    p.saturation = (p.saturation - 1.0).max(0.0);
                    vitals_changed = true;
                } else if difficulty > 0 {
                    p.food = (p.food - 1).max(0);
                    vitals_changed = true;
                }
            }

            // Peaceful passive healing (every 20 ticks) & food restore (every 10 ticks), both gated on `naturalRegeneration` (`EntityPlayer.java:411`).
            if difficulty == 0 && natural_regen {
                if world_age % 20 == 0 && p.health < max_hp {
                    p.health = (p.health + 1.0).min(max_hp);
                    vitals_changed = true;
                }
                if world_age % 10 == 0 && p.food < 20 {
                    p.food = (p.food + 1).min(20);
                    vitals_changed = true;
                }
            }

            if natural_regen && p.food >= 18 && p.health > 0.0 && p.health < max_hp {
                p.food_tick_timer += 1;
                if p.food_tick_timer >= 80 {
                    p.food_tick_timer = 0;
                    p.health = (p.health + 1.0).min(max_hp);
                    p.add_exhaustion(3.0);
                    vitals_changed = true;
                }
            } else if p.food <= 0 {
                // Vanilla `FoodStats.java:48-56`: starvation ticks whenever `food == 0` regardless of difficulty
                // (including Peaceful when `naturalRegeneration == false`, stopping at 10.0 HP).
                p.food_tick_timer += 1;
                if p.food_tick_timer >= 80 {
                    p.food_tick_timer = 0;
                    // Vanilla `FoodStats.java:78`: Easy stops at 10.0, Normal stops at 1.0, Hard kills.
                    if p.health > 10.0 || difficulty == 3 || (p.health > 1.0 && difficulty == 2) {
                        pending_damage.push((
                            1.0,
                            DamageSourceKind::Starve,
                            "starved to death",
                            false,
                        ));
                    }
                }
            } else {
                p.food_tick_timer = 0;
            }

            if vitals_changed {
                p.send(pkt_update_health(p.health, p.food, p.saturation));
            }
        }

        if let Some((dim, fx, fy, fz, pitch)) = fizz_sound {
            broadcast_sound_near_except(players, dim, conn_id, "random.fizz", fx, fy, fz, 0.7, pitch);
        }

        if let Some((cdim, cpos, new_cst)) = cauldron_extinguish {
            broadcast_dim(players, cdim, &pkt_block_change(cpos, new_cst));
            update_comparators_around_in_dim(cdim, cpos, world, players);
        }

        if let Some((eid, dim, flags)) = flags_to_broadcast {
            broadcast_dim(players, dim, &pkt_entity_metadata_flags(eid, flags));
        }

        if let Some((eid, dim)) = abs_clear {
            broadcast_dim(players, dim, &pkt_entity_metadata_absorption(eid, 0.0));
        }

        if let Some((eid, dim, new_max)) = max_hp_sync {
            broadcast_dim(players, dim, &pkt_entity_max_health(eid, new_max));
        }

        if let Some((dim, spkt)) = move_speed_sync {
            broadcast_dim(players, dim, &spkt);
        }

        if let Some((eid, dim, new_ac)) = arrow_count_sync {
            broadcast_dim(players, dim, &pkt_entity_metadata_byte(eid, 9, new_ac));
        }

        for (eid, dim, eff_id) in expired_effects {
            broadcast_dim(players, dim, &pkt_remove_entity_effect(eid, eff_id));
        }

        for (dmg, src, reason, bypass) in pending_damage {
            damage_player(
                conn_id,
                dmg,
                src,
                reason,
                bypass,
                world,
                players,
                next_entity_id,
            );
        }

        if let Some(rid) = pending_underwater_dismount {
            dismount_player_from_entity(conn_id, rid, world, players);
        }

        if let Some(portal_bid) = pending_portal_teleport {
            handle_player_portal_teleport(conn_id, portal_bid, world, players, next_entity_id);
        }

        sync_player_equipment(conn_id, world, players);
        sync_player_health_scoreboard(conn_id, world, players);
    }

    let world_key = (world as *const ServerWorld) as usize;
    PLAYER_SWIM_STATES.with(|cell| {
        cell.borrow_mut()
            .retain(|&(wk, cid), _| wk != world_key || players.contains_key(&cid));
    });

    tick_validate_open_windows(world, players, next_entity_id);
}


/// Decode vanilla 1.8.9 potion damage metadata (`PotionHelper.getPotionEffects`)
/// into `(effect_id, amplifier, duration_ticks)`. Instant effects return `duration = 1`.
pub(crate) fn decode_potion_damage(damage: i16) -> Option<(u8, u8, i32)> {
    let decoded = valkyria_nbt::combat_and_enchants::decode_potion_damage(damage);
    let eff_id = decoded.status_effect_id?;
    let dur = if decoded.effect.is_instant() {
        1
    } else {
        (decoded.duration_ticks as i32).max(1)
    };
    Some((eff_id, decoded.amplifier, dur))
}

/// Vanilla 1.8.9 effective player max health (`20.0 + 4.0 * (amp + 1)` with Health Boost `21`).
#[inline]
pub(crate) fn player_max_health(player: &ConnectedPlayer) -> f32 {
    20.0 + player
        .effects
        .get(&21)
        .map(|e| 4.0 * f32::from(e.amplifier.saturating_add(1)))
        .unwrap_or(0.0)
}

/// Exact vanilla 1.8.9 `PotionEffect.combine` (`PotionEffect.java:46-55`):
/// - Higher amplifier replaces both amplifier & duration.
/// - Equal amplifier keeps `max(existing.duration, new_dur)`.
/// - Otherwise (`amp < ex.amplifier` or `amp == ex.amplifier && clamped_dur <= ex.duration`),
///   if `!ambient && ex.ambient`, flips `ex.ambient = false` (non-ambient overrides Beacon ambient!).
/// - Always updates `ex.show_particles = show_particles`.
/// Returns the resulting `ActivePotionEffect`.
pub(crate) fn combine_potion_effect_ex(
    effects: &mut HashMap<u8, ActivePotionEffect>,
    eff_id: u8,
    amp: u8,
    dur: i32,
    ambient: bool,
    show_particles: bool,
) -> ActivePotionEffect {
    let clamped_dur = dur.max(1);
    if let Some(ex) = effects.get_mut(&eff_id) {
        if amp > ex.amplifier {
            ex.amplifier = amp;
            ex.duration = clamped_dur;
        } else if amp == ex.amplifier && ex.duration < clamped_dur {
            ex.duration = clamped_dur;
        } else if !ambient && ex.ambient {
            ex.ambient = false;
        }
        ex.show_particles = show_particles;
        *ex
    } else {
        let entry = ActivePotionEffect {
            amplifier: amp,
            duration: clamped_dur,
            ambient,
            show_particles,
        };
        effects.insert(eff_id, entry);
        entry
    }
}

/// Convenience wrapper for non-ambient, particle-visible `PotionEffect.combine` (`ambient = false, show_particles = true`).
/// Returns the resulting `(effective_amplifier, effective_duration)`.
pub(crate) fn combine_potion_effect(
    effects: &mut HashMap<u8, ActivePotionEffect>,
    eff_id: u8,
    amp: u8,
    dur: i32,
) -> (u8, i32) {
    let res = combine_potion_effect_ex(effects, eff_id, amp, dur, false, true);
    (res.amplifier, res.duration)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_potion_effect_to_player(
    conn_id: u64,
    eff_id: u8,
    amp: u8,
    base_dur: i32,
    atten: f64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    apply_potion_effect_to_player_ex(
        conn_id,
        eff_id,
        amp,
        base_dur,
        atten,
        false,
        true,
        world,
        players,
        next_entity_id,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_potion_effect_to_player_ex(
    conn_id: u64,
    eff_id: u8,
    amp: u8,
    base_dur: i32,
    atten: f64,
    ambient: bool,
    show_particles: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if eff_id == 6 {
        // Instant Health (Java `int` shift `4 << (amp & 31)` matching `Potion.affectEntity`)
        let raw_shift = (4i32.wrapping_shl(u32::from(amp & 31))).max(0);
        let heal = (atten * f64::from(raw_shift) + 0.5) as i32 as f32;
        if let Some(p) = players.get_mut(&conn_id)
            && !p.is_dead
        {
            let max_hp = player_max_health(p);
            p.health = (p.health + heal).min(max_hp);
            p.send(pkt_update_health(p.health, p.food, p.saturation));
        }
    } else if eff_id == 7 {
        // Instant Damage (Java `int` shift `6 << (amp & 31)`, bypass_invuln = false so Creative/hurtResistantTime apply!)
        let raw_shift = (6i32.wrapping_shl(u32::from(amp & 31))).max(0);
        let damage = (atten * f64::from(raw_shift) + 0.5) as i32 as f32;
        if damage > 0.0 {
            damage_player(
                conn_id,
                damage,
                DamageSourceKind::Magic,
                "was killed by magic",
                false,
                world,
                players,
                next_entity_id,
            );
        }
    } else if eff_id == 23 {
        // Saturation (instant food + saturation restore)
        let add_food = i32::from(amp.saturating_add(1));
        if let Some(p) = players.get_mut(&conn_id)
            && !p.is_dead
        {
            p.food = (p.food + add_food).min(20);
            p.saturation = (p.saturation + 2.0 * (add_food as f32)).min(p.food as f32);
            p.send(pkt_update_health(p.health, p.food, p.saturation));
        }
    } else {
        let dur = if (atten - 1.0).abs() < f64::EPSILON {
            base_dur
        } else {
            (atten * f64::from(base_dur) + 0.5) as i32
        };
        if dur > 20 || (atten - 1.0).abs() < f64::EPSILON {
            add_timed_player_effect(conn_id, eff_id, amp, dur, ambient, show_particles, world, players);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn add_timed_player_effect(
    conn_id: u64,
    eff_id: u8,
    amp: u8,
    dur: i32,
    ambient: bool,
    show_particles: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    if dur <= 0 {
        return;
    }
    let pinfo = if let Some(p) = players.get_mut(&conn_id) {
        let res = combine_potion_effect_ex(
            &mut p.effects,
            eff_id,
            amp,
            dur,
            ambient,
            show_particles,
        );
        let new_max_hp = player_max_health(p);
        let spkt = matches!(eff_id, 1 | 2).then(|| pkt_player_movement_speed(p));
        Some((
            p.entity_id,
            p.dimension,
            res.amplifier,
            res.duration,
            !res.show_particles,
            new_max_hp,
            spkt,
        ))
    } else {
        None
    };
    if let Some((eid, dim, eff_amp, eff_dur, hide_particles, new_max_hp, spkt)) = pinfo {
        broadcast_dim(
            players,
            dim,
            &pkt_entity_effect(eid, eff_id as i8, eff_amp as i8, eff_dur, hide_particles),
        );
        if eff_id == 22 {
            let abs = 4.0 * f32::from(eff_amp.saturating_add(1));
            let extra = world.player_extra.entry(conn_id).or_default();
            if abs > extra.absorption_amount {
                extra.absorption_amount = abs;
            }
            let sync_abs = extra.absorption_amount;
            broadcast_dim(players, dim, &pkt_entity_metadata_absorption(eid, sync_abs));
        } else if eff_id == 21 {
            broadcast_dim(players, dim, &pkt_entity_max_health(eid, f64::from(new_max_hp)));
        } else if eff_id == 14 {
            sync_player_flags_now(conn_id, world, players);
        }
        if let Some(pkt) = spkt {
            broadcast_dim(players, dim, &pkt);
        }
    }
}
