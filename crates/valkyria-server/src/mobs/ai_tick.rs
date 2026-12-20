//! Mob updates run in order: weather and despawns, snapshots and contact,
//! individual simulation, then deferred events. Keep RNG draws within each phase.

mod environment;
mod equipment;
mod hostile;
mod passive;
mod population;
mod squid;
mod status;
mod villagers;
pub(crate) use population::snapshot_players;

use std::collections::{HashMap, HashSet};

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_ENDERMAN, MOB_ID_PIG, MOB_ID_SHEEP, MOB_ID_SKELETON, MOB_ID_VILLAGER, MOB_ID_ZOMBIE,
    VANILLA_DRAG_Y, VANILLA_GRAVITY,
};
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, EnchantmentId, applied_enchantment_level, armor_points, is_boots, is_chestplate, is_helmet,
    is_leggings, weapon_damage_bonus,
};
use valkyria_nbt::{ItemStack, is_sword};
use valkyria_world::wave6_mechanics::should_despawn;

use super::bosses::{tick_ender_dragon_mob, tick_wither_boss_mob};
use super::spawning::apply_lightning_entity_strike_in_dim;
use super::specs::{is_fire_immune_mob, mix_sheep_wool_color, pkt_md_horse};
use super::tick_post::finalize_tick_mobs_post_pass;
use crate::*;

type Players = HashMap<u64, ConnectedPlayer>;

/// Events accumulated while the active mobs are temporarily outside the world.
/// Apply them only after all mobs have observed the same pre-tick snapshots.
#[derive(Default)]
struct Pending {
    player_hits: Vec<PendingPlayerHit>,
    player_hurt_by: Vec<(u64, i32)>,
    player_effects: Vec<(u64, i32, u8, u8, i32)>,
    player_fire: Vec<(u64, i16)>,
    explosions: Vec<(i32, f64, f64, f64, f32, bool, bool, Option<i32>)>,
    mob_deaths: Vec<(ServerMob, u8)>,
    mob_attacks: Vec<PendingMobAttack>,
    mob_fall_damage: Vec<(i32, f32)>,
    mob_env_damage: Vec<(i32, f32, DamageSourceKind)>,
    villager_cures: Vec<(i32, i32, f64, f64, f64, bool, Option<String>, bool)>,
    silverfish_spawns: Vec<(i32, f64, f64, f64)>,
    elder_curses: Vec<(u64, i32)>,
    call_for_help: Vec<(u8, i32, f64, f64, f64, VanillaAiTarget)>,
    babies: Vec<(u8, i32, f64, f64, f64, u8, u8, u8, bool, Option<u64>, Option<String>)>,
    item_drops: Vec<(i32, f64, f64, f64, ItemStack)>,
    xp_orbs: Vec<(i32, f64, f64, f64, i16)>,
    exit_portals: Vec<(i32, i32, i32)>,
    dragon_effects: DragonEffects,
    pig_rod_wear: Vec<u64>,
}

impl Pending {
    fn finish(
        self,
        survivors: Vec<ServerMob>,
        world: &mut ServerWorld,
        players: &mut Players,
        next_entity_id: &mut i32,
    ) {
        finalize_tick_mobs_post_pass(
            survivors,
            self.player_hits,
            self.player_hurt_by,
            self.player_effects,
            self.player_fire,
            self.explosions,
            self.mob_deaths,
            self.mob_attacks,
            self.mob_fall_damage,
            self.mob_env_damage,
            self.villager_cures,
            self.silverfish_spawns,
            self.elder_curses,
            self.call_for_help,
            self.babies,
            self.item_drops,
            self.xp_orbs,
            self.exit_portals,
            self.dragon_effects,
            self.pig_rod_wear,
            world,
            players,
            next_entity_id,
        );
    }

    fn ai_effects(&mut self) -> AiTickEffects<'_> {
        AiTickEffects {
            pending_player_hits: &mut self.player_hits,
            pending_player_hurt_by: &mut self.player_hurt_by,
            pending_player_effects: &mut self.player_effects,
            pending_player_fire: &mut self.player_fire,
            pending_explosions: &mut self.explosions,
            pending_mob_attacks: &mut self.mob_attacks,
            pending_mob_fall_damage: &mut self.mob_fall_damage,
            pending_call_for_help: &mut self.call_for_help,
            pending_silverfish_spawns: &mut self.silverfish_spawns,
            pending_pig_rod_wear: &mut self.pig_rod_wear,
        }
    }
}

struct StatusEffects {
    speed: f64,
    damage_multiplier: f32,
    damage_bonus: f32,
    fire_resistance: bool,
    water_breathing: bool,
}

/// All mobs in a tick see the same players, neighboring mobs and weather.
struct TickSnapshot {
    player_targets: Vec<AiPlayerSnap>,
    alive_mob_snaps: Vec<AiMobSnap>,
    seated_mob_ids: HashSet<i32>,
    daytime: i64,
    difficulty: u8,
    is_day: bool,
    is_raining: bool,
    mob_griefing: bool,
}

pub(crate) fn tick_mobs(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let mob_griefing = world.gamerules.mob_griefing;

    population::tick_lightning(world, players, next_entity_id);
    if world.mobs.is_empty() {
        return;
    }
    population::despawn_distant_mobs(world, players);
    if world.mobs.is_empty() {
        return;
    }

    let difficulty = world.config.difficulty;
    let daytime = world.time_of_day.rem_euclid(24_000);
    let is_day = daytime < 12_500 && world.weather == WeatherKind::Clear;
    let is_raining = world.weather != WeatherKind::Clear;

    let player_targets = snapshot_players(players);
    prepare_dragon_ticks(world, players, next_entity_id);
    let mut active = std::mem::take(&mut world.mobs);
    let mut survivors = Vec::with_capacity(active.len());
    let mut pending = Pending::default();

    // Preserve the timing of the AI snapshots relative to breeding and contact pushes.
    passive::tick_breeding(world, &mut active, &mut pending);
    let alive_mob_snaps = population::snapshot_living_mobs(world, &active);
    population::apply_contact_pushes(world, &mut active, &player_targets);
    let seated_mob_ids: HashSet<i32> = if world.vehicles.is_empty() {
        HashSet::new()
    } else {
        world.vehicles.iter().filter_map(|v| v.rider_mob_id).collect()
    };

    let snapshot = TickSnapshot {
        player_targets,
        alive_mob_snaps,
        seated_mob_ids,
        daytime,
        difficulty,
        is_day,
        is_raining,
        mob_griefing,
    };

    for mut mob in active.drain(..) {
        // 0. Vanilla 20-tick `death_ticks` sequence before `S1D DestroyEntities` & loot!
        let cur_death_ticks = world.mob_extra.get(&mob.entity_id).map(|e| e.death_ticks).unwrap_or(0);
        if cur_death_ticks > 0 {
            let next_dt = cur_death_ticks.saturating_add(1);
            world.mob_extra.entry(mob.entity_id).or_default().death_ticks = next_dt;
            if next_dt >= 20 {
                let stashed_looting = mob.attack_cooldown;
                pending.mob_deaths.push((mob, stashed_looting));
                continue;
            }
            // Gently settle dying mob velocity while tipping over
            mob.vx *= 0.8;
            mob.vz *= 0.8;
            if !mob.on_ground && !matches!(mob.mob_type, 56 | 63 | 64 | 65) {
                mob.vy = ((mob.vy - VANILLA_GRAVITY) * VANILLA_DRAG_Y).max(-2.0);
                let ny = mob.y + mob.vy;
                let below = BlockPos::new(mob.x.floor() as i32, ny.floor() as i32, mob.z.floor() as i32);
                if is_projectile_blocking(world.get_block_in_dim(mob.dimension, below) >> 4) {
                    mob.y = f64::from(below.y + 1);
                    mob.vy = 0.0;
                    mob.on_ground = true;
                } else {
                    mob.y = ny;
                }
            }
            survivors.push(mob);
            continue;
        }

        if tick_living_mob(world, players, next_entity_id, &mut mob, &snapshot, &mut pending) {
            survivors.push(mob);
        }
    }

    pending.finish(survivors, world, players, next_entity_id);
}

/// Return true when this mob remains in the active set. Death animation
/// and delayed removal are handled by the outer loop, before this stage.
fn tick_living_mob(
    world: &mut ServerWorld,
    players: &mut Players,
    next_entity_id: &mut i32,
    mob: &mut ServerMob,
    snapshot: &TickSnapshot,
    pending: &mut Pending,
) -> bool {
    let TickSnapshot {
        difficulty,
        daytime,
        is_day,
        is_raining,
        mob_griefing,
        ..
    } = *snapshot;
    if mob.mob_type == 63 {
        return tick_ender_dragon_mob(
            mob,
            &snapshot.player_targets,
            &snapshot.alive_mob_snaps,
            &mut pending.xp_orbs,
            &mut pending.exit_portals,
            &mut pending.dragon_effects,
            world,
            players,
        );
    }
    let (player_within_32, mob_bp) = status::tick_timers_and_idle(world, players, mob, &snapshot.player_targets);
    let status = status::tick_potions(world, players, mob, pending);
    if villagers::tick_zombie_cure(world, mob, pending) {
        return false;
    }
    villagers::tick_villager_restock(world, players, mob);
    let speed = hostile::tick_witch_drinking(
        world,
        players,
        mob,
        &snapshot.player_targets,
        status.speed,
        status.fire_resistance,
        status.water_breathing,
    );
    hostile::tick_elder_guardian(world, mob, &snapshot.player_targets, pending);
    passive::tick_growth(players, mob);

    if mob.mob_type == 94 {
        environment::tick_breathing(world, players, mob, pending, status.water_breathing, 1, false, false);
        squid::tick_squid(world, players, mob, player_within_32);
        return true;
    }

    let Some(spec) = mob_spec(mob.mob_type) else {
        world.mob_extra.remove(&mob.entity_id);
        broadcast_dim(players, mob.dimension, &pkt_destroy_entities(&[mob.entity_id]));
        return false;
    };

    let (is_wither_skel, has_helmet, slime_size) = world
        .mob_extra
        .get(&mob.entity_id)
        .map(|e| (e.is_wither_skeleton, e.equipment[4].is_some(), e.slime_size.max(1)))
        .unwrap_or((false, false, 1));

    // Vanilla void kill threshold (`y < -64.0`) or hostile despawn on Peaceful!
    // `EntityMob` (including PigZombie 57, Enderman 58, Wither 64) AND ALL Slimes/Magma Cubes
    // (including `size == 1`, `EntitySlime.java:94`) despawn on Peaceful; only Ender Dragon (63) survives!
    let despawn_on_peaceful =
        difficulty == 0 && (matches!(mob.mob_type, 55 | 57 | 58 | 62 | 64) || (spec.hostile && mob.mob_type != 63));
    if mob.y < -64.0 || despawn_on_peaceful {
        world.mob_extra.remove(&mob.entity_id);
        broadcast_dim(players, mob.dimension, &pkt_destroy_entities(&[mob.entity_id]));
        return false;
    }
    let fire_immune = is_fire_immune_mob(mob.mob_type, is_wither_skel, status.fire_resistance);

    let has_helmet = equipment::pick_up_equipment(world, players, mob, pending, mob_griefing, has_helmet);
    villagers::villager_pickup_food(world, players, mob, mob_griefing);

    if mob.mob_type == 64
        && tick_wither_boss_mob(
            mob,
            mob_griefing,
            difficulty,
            &snapshot.player_targets,
            &snapshot.alive_mob_snaps,
            &mut pending.explosions,
            &mut pending.item_drops,
            world,
            players,
            next_entity_id,
        )
    {
        return true;
    }

    passive::tick_chicken(world, players, mob, pending);
    passive::tick_horse(world, players, mob);
    let pigzombie_anger = hostile::tick_pig_zombie_anger(world, players, mob);
    // Feet/body water & open-sky check (extinguishes fire in water; handles daylight burning & wet damage)
    let is_elder_mob = world.mob_extra.get(&mob.entity_id).is_some_and(|e| e.is_elder);
    let (mob_width, mob_height) =
        mob_hitbox_size_for_mob(mob.mob_type, mob.is_baby, world.mob_extra.get(&mob.entity_id));
    let half_w = mob_width * 0.5;
    let feet_pos = BlockPos::new(mob.x.floor() as i32, mob.y.floor() as i32, mob.z.floor() as i32);
    let body_water_pos = BlockPos::new(mob.x.floor() as i32, (mob.y + 0.4).floor() as i32, mob.z.floor() as i32);
    let in_water = environment::water_contact(
        world, mob, mob_width as f32, mob_height as f32, 0.4, 0.001,
    );
    let open_sky = is_mob_open_sky(world, mob.dimension, mob.x, mob.y, mob.z);
    let in_rain = is_raining && open_sky;

    let touching_lava = environment::tick_water_and_block_contact(
        world,
        players,
        mob,
        pending,
        fire_immune,
        half_w,
        mob_height,
        feet_pos,
        body_water_pos,
        in_water,
    );
    environment::tick_breathing(
        world,
        players,
        mob,
        pending,
        status.water_breathing,
        slime_size,
        is_wither_skel,
        is_elder_mob,
    );
    environment::tick_daylight(
        world,
        players,
        mob,
        mob_bp,
        is_day,
        fire_immune,
        has_helmet,
        in_water,
        is_wither_skel,
        open_sky,
    );
    environment::tick_weather_damage(world, players, mob, pending, mob_bp, in_water, in_rain, mob_griefing);
    hostile::tick_enderman(
        world,
        players,
        mob,
        &snapshot.player_targets,
        mob_bp,
        is_day,
        difficulty,
        open_sky,
    );
    status::tick_fire_and_sync_flags(world, players, mob, pending, fire_immune);

    // Seated mob in a Minecart stays locked to the vehicle (position synced by `tick_vehicles`).
    if snapshot.seated_mob_ids.contains(&mob.entity_id) {
        return true;
    }

    // Run 1-to-1 vanilla `EntityAITasks` (`targetTasks` + `tasks`), `EntityMoveHelper`, `EntityLookHelper`,
    // `EntityBodyHelper`, `EntityJumpHelper`, and full 3D AABB `step_mob_vanilla_physics`!
    let prev_on_ground = mob.on_ground;

    let cur_bx = mob.x.floor() as i32;
    let cur_bz = mob.z.floor() as i32;
    let feet_y = mob.y.floor() as i32;
    let sub_y = (mob.y + 0.4).floor() as i32;
    let feet_block_id = world.get_block_in_dim(mob.dimension, BlockPos::new(cur_bx, feet_y, cur_bz)) >> 4;
    let body_block_id = world.get_block_in_dim(mob.dimension, BlockPos::new(cur_bx, sub_y, cur_bz)) >> 4;
    let body_in_water = matches!(body_block_id, 8 | 9);
    let cur_in_water = in_water;
    let body_in_lava = matches!(body_block_id, 10 | 11);
    let cur_in_lava = matches!(feet_block_id, 10 | 11) || body_in_lava || touching_lava;
    let eye_h = mob_eye_height_ex(mob.mob_type, mob.is_baby, slime_size, is_wither_skel, is_elder_mob);

    let mut ai = world
        .mob_ai
        .remove(&mob.entity_id)
        .unwrap_or_else(|| MobAiController::new_for_mob(mob.mob_type, is_wither_skel));

    let mut ai_effects = pending.ai_effects();

    let is_riding_mob = world
        .mob_extra
        .get(&mob.entity_id)
        .and_then(|e| e.riding_mob_id)
        .is_some();
    let saved_rider_pos = (mob.x, mob.y, mob.z);

    let mob_removed = run_vanilla_mob_ai_and_physics_tick(
        mob,
        &mut ai,
        world,
        players,
        &snapshot.player_targets,
        &snapshot.alive_mob_snaps,
        next_entity_id,
        &spec,
        difficulty,
        daytime,
        is_day,
        is_raining,
        open_sky,
        cur_in_water,
        body_in_water,
        cur_in_lava,
        body_in_lava,
        mob_griefing,
        is_wither_skel,
        has_helmet,
        slime_size,
        if is_riding_mob { 0.0 } else { speed },
        status.damage_multiplier,
        status.damage_bonus,
        pigzombie_anger,
        mob_width,
        mob_height,
        eye_h,
        &mut ai_effects,
    );

    if mob_removed {
        return false;
    }
    if is_riding_mob {
        mob.x = saved_rider_pos.0;
        mob.y = saved_rider_pos.1;
        mob.z = saved_rider_pos.2;
        mob.vx = 0.0;
        mob.vy = 0.0;
        mob.vz = 0.0;
        mob.on_ground = false;
    }
    world.mob_ai.insert(mob.entity_id, ai);

    sync_tracking(world, players, mob, prev_on_ground);
    true
}

fn sync_tracking(world: &mut ServerWorld, players: &mut Players, mob: &mut ServerMob, prev_on_ground: bool) {
    // Exact vanilla `EntityTrackerEntry` (`updateFrequency = 3`, or immediate on ridden / jump launch)!
    let jump_airborne = prev_on_ground && !mob.on_ground && mob.vy > 0.0;
    let force_sync = mob.rider_conn_id.is_some() || jump_airborne;
    sync_mob_entity_tracker(mob, players, force_sync);
    if let Some(rcid) = mob.rider_conn_id
        && let Some(rp) = players.get_mut(&rcid)
        && rp.riding_entity_id == Some(mob.entity_id)
    {
        rp.x = mob.x;
        // Exact vanilla rider Y offset: Horse `1.6 * 0.75 - 0.35 = 0.85`, Pig `0.9 * 0.75 - 0.35 = 0.325`!
        rp.y = if mob.mob_type == 100 {
            mob.y + 0.85
        } else {
            mob.y + 0.325
        };
        rp.z = mob.z;
        rp.fall_distance = 0.0;
        let new_chunk = ChunkPos::new((rp.x.floor() as i32) >> 4, (rp.z.floor() as i32) >> 4);
        if new_chunk != rp.last_chunk {
            rp.last_chunk = new_chunk;
            let unloads = rp.enqueue_chunks_around(new_chunk);
            for (cx, cz) in unloads {
                rp.send(pkt_chunk_unload(cx, cz));
            }
            let rdim = rp.dimension;
            send_pending_chunk_batch(rp, world, rdim, 8, false, false);
        }
    }
}
