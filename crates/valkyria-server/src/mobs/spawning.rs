use std::collections::{HashMap, HashSet};

use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_CREEPER, MOB_ID_PIG, MOB_ID_SHEEP, MOB_ID_SKELETON, MOB_ID_SPIDER,
    MOB_ID_VILLAGER, MOB_ID_ZOMBIE, PathBlockKind,
};
use valkyria_inventory::advanced_containers::roll_enchantments;
use valkyria_nbt::combat_and_enchants::DamageSourceKind;
use valkyria_nbt::commands_and_loot::{JavaRandom, MobKind};
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};
use valkyria_world::wave6_mechanics::{
    NaturalSpawnContext, mob_category, pick_natural_spawns_detailed,
};

use super::specs::pkt_md_horse;
use crate::*;

/// Vanilla 1.8.9 `DifficultyInstance.getClampedAdditionalDifficulty()` (`DifficultyInstance.java:14-44`):
/// combines `world.getWorldTime()` (`time_of_day`), local chunk `InhabitedTime`, and current moon phase factor!
fn clamped_additional_difficulty_at(world: &ServerWorld, dimension: i32, x: f64, z: f64) -> f32 {
    let difficulty = world.config.difficulty;
    if difficulty == 0 {
        return 0.0;
    }
    let is_hard = difficulty == 3;
    let mut base = 0.75f32;
    let time_factor =
        ((world.time_of_day as f32 - 72_000.0) / 1_440_000.0).clamp(0.0, 1.0) * 0.25;
    base += time_factor;
    let moon_phase = ((world.time_of_day / 24_000).rem_euclid(8)) as usize;
    const MOON_PHASE_FACTORS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
    let moon = MOON_PHASE_FACTORS[moon_phase];
    let cx = (x.floor() as i32) >> 4;
    let cz = (z.floor() as i32) >> 4;
    let inhabited = world
        .chunk_inhabited_time
        .get(&(dimension as i8, cx, cz))
        .copied()
        .unwrap_or(0);
    let mut local = ((inhabited as f32) / 3_600_000.0).clamp(0.0, 1.0)
        * if is_hard { 1.0 } else { 0.75 };
    local += (moon * 0.25).clamp(0.0, time_factor);
    if difficulty == 1 {
        local *= 0.5;
    }
    base += local;
    let additional = f32::from(difficulty) * base;
    if additional < 2.0 {
        0.0
    } else if additional > 4.0 {
        1.0
    } else {
        (additional - 2.0) / 2.0
    }
}

/// Vanilla 1.8.9 `EntityLiving.getArmorItemForSlot(slot, tier)` (`EntityLiving.java:620-673`).
/// `slot`: `4` Helmet, `3` Chestplate, `2` Leggings, `1` Boots; `tier`: `0` Leather, `1` Gold, `2` Chain, `3` Iron, `4` Diamond.
fn vanilla_armor_item_for_slot(slot: usize, tier: u8) -> Option<i16> {
    match (slot, tier) {
        (4, 0) => Some(298), // leather_helmet
        (4, 1) => Some(314), // golden_helmet
        (4, 2) => Some(302), // chainmail_helmet
        (4, 3) => Some(306), // iron_helmet
        (4, 4) => Some(310), // diamond_helmet
        (3, 0) => Some(299), // leather_chestplate
        (3, 1) => Some(315), // golden_chestplate
        (3, 2) => Some(303), // chainmail_chestplate
        (3, 3) => Some(307), // iron_chestplate
        (3, 4) => Some(311), // diamond_chestplate
        (2, 0) => Some(300), // leather_leggings
        (2, 1) => Some(316), // golden_leggings
        (2, 2) => Some(304), // chainmail_leggings
        (2, 3) => Some(308), // iron_leggings
        (2, 4) => Some(312), // diamond_leggings
        (1, 0) => Some(301), // leather_boots
        (1, 1) => Some(317), // golden_boots
        (1, 2) => Some(305), // chainmail_boots
        (1, 3) => Some(309), // iron_boots
        (1, 4) => Some(313), // diamond_boots
        _ => None,
    }
}

/// Vanilla 1.8.9 `EntityLiving.setEquipmentBasedOnDifficulty` (`EntityLiving.java:567-597`):
/// `0.15 * clamped_diff` chance to roll Leather -> Gold -> Chain -> Iron -> Diamond armor from helmet down to boots.
fn roll_difficulty_armor(
    extra: &mut MobExtraState,
    difficulty: u8,
    clamped_diff: f32,
    rng: &mut JavaRandom,
) {
    if difficulty == 0 || rng.next_float() >= 0.15 * clamped_diff {
        return;
    }
    let mut tier = rng.next_int(2) as u8;
    let stop_chance = if difficulty == 3 { 0.1 } else { 0.25 };
    for _ in 0..3 {
        if rng.next_float() < 0.095 {
            tier = (tier + 1).min(4);
        }
    }
    for idx in (0..4usize).rev() {
        if idx < 3 && rng.next_float() < stop_chance {
            break;
        }
        let slot = idx + 1;
        if extra.equipment[slot].is_none()
            && let Some(item_id) = vanilla_armor_item_for_slot(slot, tier)
        {
            extra.equipment[slot] = Some(ItemStack::new(item_id, 1, 0));
        }
    }
}

/// Vanilla 1.8.9 `EntityLiving.setEnchantmentBasedOnDifficulty` (`EntityLiving.java:675-691`):
/// `0.25 * clamped_diff` on held weapon (`equipment[0]`) and `0.5 * clamped_diff` on each worn armor piece (`1..=4`),
/// enchanting at level `(5.0 + clamped_diff * nextInt(18))`.
fn roll_difficulty_enchantments(
    extra: &mut MobExtraState,
    clamped_diff: f32,
    rng: &mut JavaRandom,
) {
    if clamped_diff <= 0.0 {
        return;
    }
    let attach_ench = |stack: &mut ItemStack, level: i32, rng: &mut JavaRandom| {
        let seed = rng.next_int(i32::MAX as u32) as i32;
        let rolled = roll_enchantments(seed, 0, stack.item_id, level);
        if !rolled.is_empty() {
            let mut list = Vec::with_capacity(rolled.len());
            for (eid, lvl) in rolled {
                let mut ec = NbtCompound::new();
                ec.set_short("id", eid as i16);
                ec.set_short("lvl", lvl);
                list.push(NbtTag::Compound(ec));
            }
            let tag = stack.nbt.get_or_insert_with(NbtCompound::new);
            tag.set_list("ench", list);
        }
    };
    if let Some(ref mut weapon) = extra.equipment[0]
        && rng.next_float() < 0.25 * clamped_diff
    {
        let level = (5.0 + clamped_diff * (rng.next_int(18) as f32)) as i32;
        attach_ench(weapon, level, rng);
    }
    for slot in 1..=4usize {
        if let Some(ref mut armor) = extra.equipment[slot]
            && rng.next_float() < 0.5 * clamped_diff
        {
            let level = (5.0 + clamped_diff * (rng.next_int(18) as f32)) as i32;
            attach_ench(armor, level, rng);
        }
    }
}

#[allow(dead_code)]
pub(crate) fn spawn_server_mob(
    mob_type: u8,
    x: f64,
    y: f64,
    z: f64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> Option<i32> {
    spawn_server_mob_in_dim(mob_type, 0, x, y, z, world, players, next_entity_id)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_server_mob_in_dim(
    mob_type: u8,
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> Option<i32> {
    spawn_server_mob_in_dim_impl(mob_type, dimension, x, y, z, true, None, world, players, next_entity_id)
}

pub(crate) fn spawn_end_dragon(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> Option<i32> {
    let yaw = world.end_gen.dragon_yaw();
    spawn_server_mob_in_dim_impl(63, 1, 0.0, 128.0, 0.0, false, Some(yaw), world, players, next_entity_id)
}

/// Spawn a mob without rolling random baby/villager/jockey spawn variants (used for Villager -> ZombieVillager infection).
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_server_mob_in_dim_plain(
    mob_type: u8,
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> Option<i32> {
    spawn_server_mob_in_dim_impl(mob_type, dimension, x, y, z, false, None, world, players, next_entity_id)
}

/// EntityLiving.onInitialSpawn and the first EntityHorse in a new herd.
/// The three doubles for speed and jump must come from the same draw stream.
fn initial_horse(rng: &mut JavaRandom) -> (u8, i32, bool, HorseAttributes) {
    let follow_range = 16.0 * (1.0 + rng.next_gaussian() * 0.05);
    let donkey = rng.next_int(10) == 0;
    let variant = if donkey { 0 } else { (rng.next_int(7) | (rng.next_int(5) << 8)) as i32 };
    let foal = rng.next_int(5) == 0;
    let max_health = (15 + rng.next_int(8) + rng.next_int(9)) as f32;
    let movement_speed = if donkey {
        f64::from(0.175f32)
    } else {
        (f64::from(0.45f32) + rng.next_double() * 0.3 + rng.next_double() * 0.3 + rng.next_double() * 0.3) * 0.25
    };
    let jump_strength = if donkey {
        0.5
    } else {
        f64::from(0.4f32) + rng.next_double() * 0.2 + rng.next_double() * 0.2 + rng.next_double() * 0.2
    };
    let attributes = HorseAttributes { max_health, movement_speed, jump_strength, follow_range };
    (u8::from(donkey), variant, foal, attributes)
}

#[allow(clippy::too_many_arguments)]
fn spawn_server_mob_in_dim_impl(
    mob_type: u8,
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    allow_spawn_variants: bool,
    spawn_yaw: Option<f32>,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> Option<i32> {
    let spec = mob_spec(mob_type)?;
    let entity_id = *next_entity_id;
    *next_entity_id += if mob_type == 63 { 1 + DRAGON_PARTS } else { 1 };

    let horse = (mob_type == 100 && allow_spawn_variants).then(|| initial_horse(&mut world.rng));
    let yaw = spawn_yaw.unwrap_or_else(|| world.rng.next_float() * 360.0 - 180.0);
    let sheep_color = if mob_type == MOB_ID_SHEEP {
        // Exact vanilla `EntitySheep.getRandomSheepColor` (`EntitySheep.java:196-209`)
        let roll = world.rng.next_int(100);
        if roll < 5 {
            15 // Black (5%)
        } else if roll < 10 {
            7 // Gray (5%)
        } else if roll < 15 {
            8 // Silver (5%)
        } else if roll < 18 {
            12 // Brown (3%)
        } else if world.rng.next_int(500) == 0 {
            6 // Pink (0.164%)
        } else {
            0 // White (81.836%)
        }
    } else {
        0
    };

    let mut extra = MobExtraState::default();
    let mut spawn_hp = spec.max_hp;
    let mut spawn_kind = spec.kind;
    let mut spawn_is_baby = false;
    let mut spawn_growth_ticks = 0i32;
    let difficulty = world.config.difficulty;
    let clamped_diff = clamped_additional_difficulty_at(world, dimension, x, z);
    if matches!(mob_type, 55 | 62) {
        // Exact vanilla `EntitySlime.onInitialSpawn` (`EntitySlime.java:288-297`)
        let mut exp = world.rng.next_int(3) as u8;
        if exp < 2 && world.rng.next_float() < 0.5 * clamped_diff {
            exp += 1;
        }
        let size = 1u8 << exp; // 1, 2, or 4
        extra.slime_size = size;
        spawn_hp = f32::from(size) * f32::from(size);
    } else if mob_type == MOB_ID_SPIDER {
        // Exact vanilla `EntitySpider.onInitialSpawn` (`EntitySpider.java:155-167`):
        // Hard mode `0.1 * clamped_diff` chance for infinite Speed(1), Strength(5), Regen(10), or Invisibility(14)!
        if allow_spawn_variants && difficulty == 3 && world.rng.next_float() < 0.1 * clamped_diff {
            let eff_id: u8 = match world.rng.next_int(5) {
                0 | 1 => 1,  // Speed (2/5)
                2 => 5,      // Strength (1/5)
                3 => 10,     // Regeneration (1/5)
                _ => 14,     // Invisibility (1/5)
            };
            combine_potion_effect(&mut extra.effects, eff_id, 0, i32::MAX);
            if eff_id == 14 {
                extra.entity_flags_synced |= 0x20;
            }
        }
    } else if mob_type == MOB_ID_ZOMBIE {
        // Vanilla `EntityZombie.java:401-452`: 5% Zombie Villager, 5% Baby Zombie,
        // `can_pick_up_loot` (`0.55 * clamped_diff`), `can_break_doors` (`clamped_diff * 0.1`),
        // `reinforcement_chance` (`rand * 0.1`, Leader Zombie `+0.5..0.75` + `can_break_doors`)!
        if allow_spawn_variants {
            if world.rng.next_float() < 0.05 {
                extra.is_zombie_villager = true;
            }
            if world.rng.next_float() < 0.05 {
                spawn_is_baby = true;
                spawn_growth_ticks = -24_000;
            }
        }
        extra.can_pick_up_loot = world.rng.next_float() < 0.55 * clamped_diff;
        extra.can_break_doors = world.rng.next_float() < clamped_diff * 0.1;
        extra.reinforcement_chance = world.rng.next_float() * 0.1;
        if world.rng.next_float() < clamped_diff * 0.05 {
            extra.reinforcement_chance += world.rng.next_float() * 0.25 + 0.5;
            extra.can_break_doors = true;
        }
        if difficulty > 0 {
            roll_difficulty_armor(&mut extra, difficulty, clamped_diff, &mut world.rng);
            // Vanilla `EntityZombie.setEquipmentBasedOnDifficulty` (`EntityZombie.java:309-316`):
            // 1% Normal / 5% Hard: 1/3 Iron Sword (267) or 2/3 Iron Shovel (256).
            let weapon_chance = if difficulty == 3 { 0.05 } else { 0.01 };
            if world.rng.next_float() < weapon_chance {
                let weapon_id = if world.rng.next_int(3) == 0 { 267 } else { 256 };
                extra.equipment[0] = Some(ItemStack::new(weapon_id, 1, 0));
            }
            roll_difficulty_enchantments(&mut extra, clamped_diff, &mut world.rng);
        }
    } else if mob_type == MOB_ID_SKELETON {
        extra.can_pick_up_loot = world.rng.next_float() < 0.55 * clamped_diff;
        if dimension == -1 && world.rng.next_int(5) > 0 {
            extra.is_wither_skeleton = true;
            spawn_kind = MobKind::WitherSkeleton;
            extra.equipment[0] = Some(ItemStack::new(272, 1, 0)); // Stone Sword
        } else {
            extra.equipment[0] = Some(ItemStack::new(261, 1, 0)); // Bow
            if difficulty > 0 {
                roll_difficulty_armor(&mut extra, difficulty, clamped_diff, &mut world.rng);
                roll_difficulty_enchantments(&mut extra, clamped_diff, &mut world.rng);
            }
        }
    } else if mob_type == 57 {
        if allow_spawn_variants && world.rng.next_float() < 0.05 {
            spawn_is_baby = true;
            spawn_growth_ticks = -24_000;
        }
        extra.can_pick_up_loot = world.rng.next_float() < 0.55 * clamped_diff;
        extra.equipment[0] = Some(ItemStack::new(283, 1, 0)); // Golden Sword
        if difficulty > 0 {
            roll_difficulty_armor(&mut extra, difficulty, clamped_diff, &mut world.rng);
            roll_difficulty_enchantments(&mut extra, clamped_diff, &mut world.rng);
        }
    } else if mob_type == 94 {
        // Exact vanilla `EntitySquid.java:33`: `rotationVelocity = 1.0F / (rand.nextFloat() + 1.0F) * 0.2F`
        extra.squid_initialized = true;
        extra.squid_rot_vel = 1.0 / (world.rng.next_float() + 1.0) * 0.2;
    } else if mob_type == MOB_ID_CHICKEN {
        extra.chicken_egg_timer = 6000 + world.rng.next_int(6000) as i32;
    } else if let Some((_, variant, foal, attributes)) = horse {
        extra.horse_variant = variant;
        extra.horse_attributes = Some(Box::new(attributes));
        spawn_hp = attributes.max_health;
        spawn_is_baby = foal;
        spawn_growth_ticks = if foal { -24_000 } else { 0 };
    } else if mob_type == MOB_ID_VILLAGER {
        let prof = world.rng.next_int(5) as i32;
        extra.horse_variant = prof;
        extra.villager_career_id = match prof {
            0 => world.rng.next_int(4) as u8, // Farmer/Fisherman/Shepherd/Fletcher
            3 => world.rng.next_int(3) as u8, // Armorer/Weapon/Tool Smith
            4 => world.rng.next_int(2) as u8, // Butcher/Leatherworker
            _ => 0,
        };
        extra.villager_career_level = 1;
    }

    let spawn_rabbit_type = if mob_type == 101 {
        world.rng.next_int(6) as u8
    } else {
        0
    };

    let mut mob = ServerMob {
        entity_id: entity_id,
        mob_type,
        kind: spawn_kind,
        dimension,
        x,
        y,
        z,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        yaw,
        pitch: 0.0,
        head_yaw: yaw,
        on_ground: false,
        hp: spawn_hp,
        hurt_ticks: 0,
        fire_ticks: 0,
        attack_cooldown: 0,
        ai_timer: 20 + world.rng.next_int(40) as u16,
        wander_dir: (0.0, 0.0),
        panic_ticks: 0,
        creeper_fuse: 0,
        sheep_color,
        sheared: false,
        is_baby: spawn_is_baby,
        growth_ticks: spawn_growth_ticks,
        in_love_ticks: 0,
        breed_cooldown: 0,
        tamed: false,
        sitting: false,
        owner_conn_id: None,
        owner_uuid: None,
        collar_color: 14,
        custom_name: None,
        custom_name_visible: false,
        persistent: false,
        saddled: false,
        rider_conn_id: None,
        boost_ticks: 0,
        leashed_to_player: None,
        leashed_to_fence: None,
        path: Vec::new(),
        path_recalc_ticks: 0,
        last_attacker: None,
        recently_hit_ticks: 0,
        age_ticks: 0,
        dragon: DragonState::for_mob(mob_type, world.config.seed, entity_id, false),
        dragon_death_ticks: 0,
        air_ticks: 300,
        enderman_screaming: false,
        enderman_target: None,
        cat_type: horse.map_or(0, |(kind, _, _, _)| kind),
        rabbit_type: spawn_rabbit_type,
        burning_synced: false,
        net_tracker: MobNetTracker::default(),
    };
    mob.net_tracker = MobNetTracker::from_mob(&mob);

    let sheep_opt = if mob_type == MOB_ID_SHEEP {
        Some(sheep_color)
    } else {
        None
    };
    broadcast_dim(
        players,
        dimension,
        &pkt_spawn_mob(
            entity_id,
            mob_type,
            x,
            y,
            z,
            yaw,
            0.0,
            yaw,
            0.0,
            0.0,
            0.0,
            spawn_hp,
            sheep_opt,
        ),
    );
    // Sync mob-specific DataWatcher & initial equipment via S04/S1C!
    if mob_type == MOB_ID_ZOMBIE {
        if extra.is_zombie_villager {
            broadcast_dim(players, dimension, &pkt_entity_metadata_byte(entity_id, 13, 1));
        }
        if spawn_is_baby {
            broadcast_dim(players, dimension, &pkt_entity_metadata_byte(entity_id, 12, 1));
        }
        for (slot, eq) in extra.equipment.iter().enumerate() {
            if let Some(item) = eq {
                broadcast_dim(
                    players,
                    dimension,
                    &pkt_entity_equipment(entity_id, slot as i16, Some(item)),
                );
            }
        }
    } else if mob_type == MOB_ID_SKELETON {
        if extra.is_wither_skeleton {
            broadcast_dim(players, dimension, &pkt_entity_metadata_byte(entity_id, 13, 1));
        }
        for (slot, eq) in extra.equipment.iter().enumerate() {
            if let Some(item) = eq {
                broadcast_dim(
                    players,
                    dimension,
                    &pkt_entity_equipment(entity_id, slot as i16, Some(item)),
                );
            }
        }
    } else if mob_type == 57 {
        if spawn_is_baby {
            broadcast_dim(players, dimension, &pkt_entity_metadata_byte(entity_id, 12, 1));
        }
        // Vanilla `EntityPigZombie.setEquipmentBasedOnDifficulty`: equips Golden Sword (283) + optional armor!
        for (slot, eq) in extra.equipment.iter().enumerate() {
            if let Some(item) = eq {
                broadcast_dim(
                    players,
                    dimension,
                    &pkt_entity_equipment(entity_id, slot as i16, Some(item)),
                );
            }
        }
    } else if matches!(mob_type, 55 | 62) {
        broadcast_dim(
            players,
            dimension,
            &pkt_entity_metadata_byte(entity_id, 16, extra.slime_size),
        );
    } else if mob_type == 95 {
        broadcast_dim(players, dimension, &pkt_md_float(entity_id, 18, spawn_hp));
    } else if mob_type == 100 {
        broadcast_dim(
            players,
            dimension,
            &pkt_md_horse(entity_id, 0, mob.cat_type, extra.horse_variant, None, 0),
        );
        if let Some(stats) = extra.horse_attributes.as_deref() {
            broadcast_dim(players, dimension, &pkt_horse_attributes(entity_id, stats));
        }
        if spawn_is_baby {
            broadcast_dim(players, dimension, &pkt_entity_metadata_byte(entity_id, 12, 255));
        }
    } else if mob_type == 101 {
        // Vanilla `EntityRabbit` DataWatcher index 18 (Byte): rabbit_type 0..=5 (or 99 = Killer Bunny).
        broadcast_dim(
            players,
            dimension,
            &pkt_entity_metadata_byte(entity_id, 18, spawn_rabbit_type),
        );
    } else if mob_type == MOB_ID_VILLAGER {
        // Vanilla `EntityVillager` DataWatcher index 16 (Int): profession 0..=4.
        broadcast_dim(players, dimension, &pkt_md_int(entity_id, 16, extra.horse_variant));
    } else if mob_type == MOB_ID_SPIDER && !extra.effects.is_empty() {
        for (&eff_id, eff) in &extra.effects {
            broadcast_dim(
                players,
                dimension,
                &pkt_entity_effect(entity_id, eff_id as i8, eff.amplifier as i8, eff.duration, false),
            );
        }
        if extra.effects.contains_key(&14) {
            broadcast_dim(players, dimension, &pkt_entity_metadata_flags(entity_id, extra.entity_flags_synced));
        }
    }
    world.mob_extra.insert(entity_id, extra);
    world.mobs.push(mob);

    // Vanilla Spider Jockey (`EntitySpider.java:147-153`): 1% chance on Spider spawn to mount a Skeleton.
    if allow_spawn_variants
        && mob_type == MOB_ID_SPIDER
        && world.rng.next_int(100) == 0
        && let Some(skel_eid) = spawn_server_mob_in_dim(
            MOB_ID_SKELETON,
            dimension,
            x,
            y + 0.45,
            z,
            world,
            players,
            next_entity_id,
        )
    {
        world.mob_extra.entry(skel_eid).or_default().riding_mob_id = Some(entity_id);
        broadcast_dim(players, dimension, &pkt_entity_attach(skel_eid, entity_id, false));
    }

    // Vanilla Chicken Jockey (`EntityZombie.java:411-429`): 5% chance on Baby Zombie spawn to mount a Chicken.
    if allow_spawn_variants
        && mob_type == MOB_ID_ZOMBIE
        && spawn_is_baby
        && world.rng.next_float() < 0.05
        && let Some(chicken_eid) = spawn_server_mob_in_dim(
            MOB_ID_CHICKEN,
            dimension,
            x,
            y,
            z,
            world,
            players,
            next_entity_id,
        )
    {
        world.mob_extra.entry(entity_id).or_default().riding_mob_id = Some(chicken_eid);
        world.mob_extra.entry(chicken_eid).or_default().is_chicken_jockey = true;
        broadcast_dim(
            players,
            dimension,
            &pkt_entity_attach(entity_id, chicken_eid, false),
        );
    }

    // Vanilla `EntityOcelot.onInitialSpawn` (`EntityOcelot.java:287-294`):
    // 1/7 chance on natural Ocelot spawn to spawn 2 accompanying baby Ocelots!
    if allow_spawn_variants && mob_type == 98 && world.rng.next_int(7) == 0 {
        for _ in 0..2 {
            if let Some(kid_eid) =
                spawn_server_mob_in_dim_plain(98, dimension, x, y, z, world, players, next_entity_id)
            {
                if let Some(kid) = world.mobs.iter_mut().find(|m| m.entity_id == kid_eid) {
                    kid.is_baby = true;
                    kid.growth_ticks = -24_000;
                }
                broadcast_dim(players, dimension, &pkt_entity_metadata_age(kid_eid, -1));
            }
        }
    }

    Some(entity_id)
}

/// Vanilla 1.8.9 `EntityEnderman.teleportRandomly()` (`EntityEnderman.java:173-178`): up to 64 attempts
/// within `±32x, ±32y, ±32z` onto a dry solid block with 3 passable non-liquid blocks above.
pub(crate) fn teleport_enderman_randomly(
    mob: &mut ServerMob,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    let old_x = mob.x;
    let old_y = mob.y;
    let old_z = mob.z;
    for _ in 0..64 {
        let tx = (mob.x + (world.rng.next_double() - 0.5) * 64.0).floor() as i32;
        let ty = ((mob.y + f64::from(world.rng.next_int(64) as i32 - 32)).floor() as i32).clamp(1, 250);
        let tz = (mob.z + (world.rng.next_double() - 0.5) * 64.0).floor() as i32;
        let mut ground_y = ty;
        let mut found = false;
        while ground_y > 1 {
            let below = world.get_block_in_dim(mob.dimension, BlockPos::new(tx, ground_y - 1, tz)) >> 4;
            if is_projectile_blocking(below) {
                found = true;
                break;
            }
            ground_y -= 1;
        }
        if !found {
            continue;
        }
        let mut clear = true;
        for dy in 0..3 {
            let block_id = world.get_block_in_dim(mob.dimension, BlockPos::new(tx, ground_y + dy, tz)) >> 4;
            if is_projectile_blocking(block_id) || matches!(block_id, 8..=11) {
                clear = false;
                break;
            }
        }
        if !clear {
            continue;
        }
        mob.x = f64::from(tx) + 0.5;
        mob.y = f64::from(ground_y);
        mob.z = f64::from(tz) + 0.5;
        mob.vx = 0.0;
        mob.vy = 0.0;
        mob.vz = 0.0;
        mob.path.clear();
        for (px, py, pz) in [(old_x, old_y, old_z), (mob.x, mob.y, mob.z)] {
            broadcast_sound_near(players, mob.dimension, "mob.endermen.portal", px, py, pz, 1.0, 1.0);
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_particles(
                    24, // PORTAL
                    false,
                    px as f32,
                    (py + 1.4) as f32,
                    pz as f32,
                    0.5,
                    1.0,
                    0.5,
                    0.1,
                    32,
                    &[],
                ),
            );
        }
        mob.on_ground = true;
        mob.net_tracker
            .record_teleport(mob.x, mob.y, mob.z, mob.yaw, mob.pitch, true);
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_teleport(mob.entity_id, mob.x, mob.y, mob.z, mob.yaw, mob.pitch, true),
        );
        return true;
    }
    false
}

/// Vanilla 1.8.9 `EntityEnderman.teleportToEntity()` (`EntityEnderman.java:180-190`):
/// teleports up to 16 blocks toward target position `(target_x, target_y, target_z)`.
pub(crate) fn teleport_enderman_toward(
    mob: &mut ServerMob,
    target_x: f64,
    target_y: f64,
    target_z: f64,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> bool {
    let old_x = mob.x;
    let old_y = mob.y;
    let old_z = mob.z;
    let dx = mob.x - target_x;
    let dy = (mob.y + 1.45) - (target_y + 1.62);
    let dz = mob.z - target_z;
    let len = (dx * dx + dy * dy + dz * dz).sqrt().max(0.01);
    let nx = dx / len;
    let ny = dy / len;
    let nz = dz / len;
    let tx = (mob.x + (world.rng.next_double() - 0.5) * 8.0 - nx * 16.0).floor() as i32;
    let ty = ((mob.y + f64::from(world.rng.next_int(16) as i32 - 8) - ny * 16.0).floor() as i32)
        .clamp(1, 250);
    let tz = (mob.z + (world.rng.next_double() - 0.5) * 8.0 - nz * 16.0).floor() as i32;
    let mut ground_y = ty;
    let mut found = false;
    while ground_y > 1 {
        let below = world.get_block_in_dim(mob.dimension, BlockPos::new(tx, ground_y - 1, tz)) >> 4;
        if is_projectile_blocking(below) {
            found = true;
            break;
        }
        ground_y -= 1;
    }
    if !found {
        return false;
    }
    for dy_i in 0..3 {
        let block_id = world.get_block_in_dim(mob.dimension, BlockPos::new(tx, ground_y + dy_i, tz)) >> 4;
        if is_projectile_blocking(block_id) || matches!(block_id, 8..=11) {
            return false;
        }
    }
    mob.x = f64::from(tx) + 0.5;
    mob.y = f64::from(ground_y);
    mob.z = f64::from(tz) + 0.5;
    mob.vx = 0.0;
    mob.vy = 0.0;
    mob.vz = 0.0;
    mob.path.clear();
    for (px, py, pz) in [(old_x, old_y, old_z), (mob.x, mob.y, mob.z)] {
        broadcast_sound_near(players, mob.dimension, "mob.endermen.portal", px, py, pz, 1.0, 1.0);
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_particles(
                24,
                false,
                px as f32,
                (py + 1.4) as f32,
                pz as f32,
                0.5,
                1.0,
                0.5,
                0.1,
                32,
                &[],
            ),
        );
    }
    mob.on_ground = true;
    mob.net_tracker
        .record_teleport(mob.x, mob.y, mob.z, mob.yaw, mob.pitch, true);
    broadcast_dim(
        players,
        mob.dimension,
        &pkt_entity_teleport(mob.entity_id, mob.x, mob.y, mob.z, mob.yaw, mob.pitch, true),
    );
    true
}


/// Vanilla 1.8.9 `SpawnerAnimals.findChunksForSpawning` (`SpawnerAnimals.java:55-124`):
/// runs every tick for hostiles/water/ambient and every 400 ticks for passives, using real world seed,
/// real chunk biomes, all-player + world-spawn 24-block exclusion, and `cap * eligible_chunks / 289`.
/// (Mob despawning now runs EVERY tick in `tick_mobs` per `EntityLiving.despawnEntity()`!)
pub(crate) fn tick_mob_spawning(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if players.is_empty() || !world.gamerules.do_mob_spawning {
        return;
    }

    let player_positions: Vec<(i32, f64, f64, f64)> = players
        .values()
        .filter(|p| !p.is_dead && p.gamemode != 3)
        .map(|p| (p.dimension, p.x, p.y, p.z))
        .collect();
    if player_positions.is_empty() {
        return;
    }

    // Count active mobs per vanilla category `[Hostile, Passive, Water, Ambient]` PER DIMENSION
    // using a 3-slot stack array (dims -1, 0, 1) -> zero HashMap heap allocations per tick!
    // Vanilla `EnumCreatureType`: Villagers (120) and Iron/Snow Golems (97, 99) do NOT count toward the Passive cap.
    let dim_slot = |dim: i32| -> usize {
        match dim {
            -1 => 0,
            1 => 2,
            _ => 1,
        }
    };
    let mut counts_by_dim = [[0usize; 4]; 3];
    for mob in &world.mobs {
        if matches!(mob.mob_type, 97 | 99 | 120) {
            continue;
        }
        counts_by_dim[dim_slot(mob.dimension)][mob_category(mob.mob_type).index()] += 1;
    }

    let skylight_sub = skylight_subtracted(world.time_of_day, world.weather);
    let moon_phase = ((world.time_of_day / 24_000).rem_euclid(8)) as usize;
    const MOON_PHASE_FACTORS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
    let moon_phase_factor = MOON_PHASE_FACTORS[moon_phase];
    let spawn_animals = world.world_age % 400 == 0;
    let world_spawn = [
        f64::from(world.spawn_pos.x) + 0.5,
        f64::from(world.spawn_pos.y),
        f64::from(world.spawn_pos.z) + 0.5,
    ];

    let mut dim_players_buf: Vec<[f64; 3]> = Vec::new();
    for &(dim, px, py, pz) in &player_positions {
        let mut dim_counts = counts_by_dim[dim_slot(dim)];
        let single_player = [[px, py, pz]];
        let dim_players: &[[f64; 3]] = if player_positions.len() == 1 {
            &single_player
        } else {
            dim_players_buf.clear();
            for &(d, x, y, z) in &player_positions {
                if d == dim {
                    dim_players_buf.push([x, y, z]);
                }
            }
            &dim_players_buf
        };
        let eligible_chunks = if dim_players.len() == 1 {
            // Exact vanilla `SpawnerAnimals.java:32-45`: 17x17 = 289 unique chunks around 1 player!
            289
        } else {
            let mut eligible: HashSet<(i32, i32)> = HashSet::with_capacity(dim_players.len() * 289);
            for &[x, _, z] in dim_players {
                let pcx = (x.floor() as i32) >> 4;
                let pcz = (z.floor() as i32) >> 4;
                for dcx in -8..=8 {
                    for dcz in -8..=8 {
                        eligible.insert((pcx + dcx, pcz + dcz));
                    }
                }
            }
            eligible.len().max(1)
        };
        if world.config.difficulty == 0 {
            // Peaceful difficulty: suppress hostile natural spawns.
            dim_counts[0] = usize::MAX;
        }
        let rng_seed = ((u64::from(world.rng.next_int(1 << 30))) << 32)
            ^ u64::from(world.rng.next_int(1 << 30))
            ^ (world.world_age as u64)
            ^ ((px as i64 as u64).wrapping_mul(0x9E37_79B9))
            ^ (pz as i64 as u64);

        let ctx = NaturalSpawnContext {
            world_seed: Some(world.config.seed),
            dimension: dim,
            world_time: world.time_of_day,
            player_pos: [px, py, pz],
            all_players: dim_players,
            world_spawn: (dim == 0).then_some(world_spawn),
            existing_counts: dim_counts,
            eligible_chunks,
            moon_phase_factor,
            spawn_animals,
            rng_seed,
        };

        let candidates = {
            let get_block = |pos: BlockPos| -> u16 {
                get_loaded_block_in_dim(world, dim, pos.x, pos.y, pos.z)
            };
            let read_sky_block = |pos: BlockPos| -> (u8, u8) {
                loaded_sky_block_light_in_dim(world, dim, pos).unwrap_or((0, 0))
            };
            let get_light = |pos: BlockPos| -> u8 {
                let (sky_light, block_light) = read_sky_block(pos);
                let eff_sky = if dim == 0 {
                    sky_light.saturating_sub(skylight_sub)
                } else {
                    0
                };
                eff_sky.max(block_light)
            };
            // Vanilla `EntityMob.isValidLightLevel` (`EntityMob.java:118-123`): during thunderstorms,
            // Overworld hostile checks temporarily override `skylightSubtracted = 10`!
            let skylight_sub_hostile = if dim == 0 && world.weather == WeatherKind::Thunder {
                10
            } else {
                skylight_sub
            };
            let get_hostile_light =
                |pos: BlockPos, _gb: &mut _, _gl: &mut _| -> (u8, u8) {
                    let (sky_light, block_light) = read_sky_block(pos);
                    let eff_sky_hostile = if dim == 0 {
                        sky_light.saturating_sub(skylight_sub_hostile)
                    } else {
                        0
                    };
                    (if dim == 0 { sky_light } else { 0 }, eff_sky_hostile.max(block_light))
                };
            let get_biome = |x: i32, z: i32| -> u8 {
                let cx = x >> 4;
                let cz = z >> 4;
                let Some(chunk) = dim_chunks(world, dim).get(&(cx, cz)) else {
                    return if dim == -1 { 8 } else if dim == 1 { 9 } else { 1 };
                };
                let lx = x.rem_euclid(16) as usize;
                let lz = z.rem_euclid(16) as usize;
                chunk.biomes[(lz << 4) | lx]
            };
            pick_natural_spawns_detailed(
                &ctx,
                get_block,
                get_light,
                get_hostile_light,
                get_biome,
            )
        };

        for cand in candidates {
            // Exact vanilla `SpawnerAnimals.java:75`: never spawn outside the WorldBorder!
            if !world.world_border.contains_block_in_dim(
                dim,
                BlockPos::new(
                    cand.x.floor() as i32,
                    cand.y.floor() as i32,
                    cand.z.floor() as i32,
                ),
            ) {
                continue;
            }
            // Exact vanilla `SpawnerAnimals.java:108` + `EntityLiving.isNotColliding()` (`EntityLiving.java:656`):
            // reject any natural spawn whose entity AABB intersects a solid world block!
            let (mw, mh) = mob_hitbox_size(cand.mob_type, false, 1);
            let hw = mw * 0.5;
            let (hit_solid, _) = aabb_collides_world(
                world,
                dim,
                cand.x - hw,
                cand.x + hw,
                cand.y,
                cand.y + mh,
                cand.z - hw,
                cand.z + hw,
            );
            if hit_solid {
                continue;
            }
            if spawn_server_mob_in_dim(
                cand.mob_type,
                dim,
                cand.x,
                cand.y,
                cand.z,
                world,
                players,
                next_entity_id,
            )
            .is_some()
            {
                counts_by_dim[dim_slot(dim)][mob_category(cand.mob_type).index()] += 1;
            }
        }
    }
}

/// Vanilla 1.8.9 `MobSpawnerBaseLogic.updateSpawner()` 20 TPS tick pass:
/// prunes broken spawners, checks `required_player_range`, decrements `delay`, enforces
/// `max_nearby_entities`, spawns up to `spawn_count` mobs with clearance + light checks,
/// emits `S2A` smoke/flame particles, broadcasts `S24PacketBlockAction(pos, 1, 0, 52)`,
/// and resets `delay` to `[min_spawn_delay, max_spawn_delay)`.
pub(crate) fn tick_mob_spawners(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.mob_spawners.is_empty() {
        return;
    }
    let keys: Vec<(i8, BlockPos)> = world.mob_spawners.keys().copied().collect();
    for key in keys {
        let (dim_i8, pos) = key;
        let dimension = i32::from(dim_i8);
        if (world.get_block_in_dim(dimension, pos) >> 4) != 52 {
            world.mob_spawners.remove(&key);
            continue;
        }
        let (
            cur_delay,
            min_spawn_delay,
            max_spawn_delay,
            spawn_count,
            max_nearby_entities,
            required_player_range,
            spawn_range,
        ) = {
            let Some(sp) = world.mob_spawners.get(&key) else {
                continue;
            };
            (
                sp.delay,
                sp.min_spawn_delay,
                sp.max_spawn_delay,
                sp.spawn_count,
                sp.max_nearby_entities,
                sp.required_player_range,
                sp.spawn_range,
            )
        };

        let req_range = f64::from(if required_player_range > 0 {
            required_player_range
        } else {
            16
        });
        let req_range_sq = req_range * req_range;
        let cx = f64::from(pos.x) + 0.5;
        let cy = f64::from(pos.y) + 0.5;
        let cz = f64::from(pos.z) + 0.5;
        let activated = players.values().any(|p| {
            !p.is_dead
                && p.gamemode != 3
                && p.dimension == dimension
                && {
                    let dx = p.x - cx;
                    let dy = p.y - cy;
                    let dz = p.z - cz;
                    dx * dx + dy * dy + dz * dz < req_range_sq
                }
        });
        if !activated {
            continue;
        }

        let min_d = min_spawn_delay.max(1);
        let max_d = max_spawn_delay.max(min_d);
        let span = (max_d - min_d) as u32;
        let roll_next_delay = |rng: &mut JavaRandom| -> i16 {
            if span == 0 {
                min_d
            } else {
                min_d.saturating_add(rng.next_int(span) as i16)
            }
        };

        // Exact vanilla `MobSpawnerBaseLogic.updateSpawner` (`MobSpawnerBaseLogic.java:72-79`):
        // `-1` resets timer immediately; `> 0` decrements by 1 and returns; `0` attempts spawning!
        if cur_delay == -1 {
            broadcast_dim(players, dimension, &pkt_block_action(pos, 1, 0, 52));
            let next_delay = roll_next_delay(&mut world.rng);
            if let Some(sp) = world.mob_spawners.get_mut(&key) {
                sp.delay = next_delay;
            }
            continue;
        }
        if cur_delay > 0 {
            if let Some(sp) = world.mob_spawners.get_mut(&key) {
                sp.delay = cur_delay - 1;
            }
            continue;
        }

        let Some(mob_type) = world
            .mob_spawners
            .get(&key)
            .and_then(|sp| parse_mob_type_name(&sp.entity_id))
        else {
            continue;
        };

        // Exact vanilla `MobSpawnerBaseLogic.java:92-94`: `AxisAlignedBB(pos, pos+1).expand(spawnRange, spawnRange, spawnRange)`
        let sr_i32 = i32::from(if spawn_range > 0 { spawn_range } else { 4 });
        let sr_f64 = f64::from(sr_i32);
        let min_x = f64::from(pos.x - sr_i32);
        let max_x = f64::from(pos.x + 1 + sr_i32);
        let min_y = f64::from(pos.y - sr_i32);
        let max_y = f64::from(pos.y + 1 + sr_i32);
        let min_z = f64::from(pos.z - sr_i32);
        let max_z = f64::from(pos.z + 1 + sr_i32);
        let mut nearby = world
            .mobs
            .iter()
            .filter(|m| {
                m.dimension == dimension
                    && m.mob_type == mob_type
                    && m.x >= min_x
                    && m.x <= max_x
                    && m.y >= min_y
                    && m.y <= max_y
                    && m.z >= min_z
                    && m.z <= max_z
            })
            .count();

        let max_nearby = usize::try_from(if max_nearby_entities > 0 {
            max_nearby_entities
        } else {
            6
        })
        .unwrap_or(6);
        let attempts = usize::try_from(if spawn_count > 0 { spawn_count } else { 4 }).unwrap_or(4);
        let is_hostile = mob_spec(mob_type).is_some_and(|s| s.hostile);
        let (mob_w, mob_h) = mob_hitbox_size(mob_type, false, 1);
        let half_w = mob_w * 0.5;

        // Exact vanilla `MobSpawnerBaseLogic.java:96-99`: hitting `maxNearbyEntities` resets timer immediately!
        if nearby >= max_nearby {
            broadcast_dim(players, dimension, &pkt_block_action(pos, 1, 0, 52));
            let next_delay = roll_next_delay(&mut world.rng);
            if let Some(sp) = world.mob_spawners.get_mut(&key) {
                sp.delay = next_delay;
            }
            continue;
        }

        let mut spawned_any = false;
        let mut hit_cap = false;
        if !(is_hostile && world.config.difficulty == 0) {
            for _ in 0..attempts {
                if nearby >= max_nearby {
                    hit_cap = true;
                    break;
                }
                let sx = f64::from(pos.x)
                    + (world.rng.next_double() - world.rng.next_double()) * sr_f64
                    + 0.5;
                let sy_i = pos.y + (world.rng.next_int(3) as i32) - 1;
                let sz = f64::from(pos.z)
                    + (world.rng.next_double() - world.rng.next_double()) * sr_f64
                    + 0.5;
                if !(1..254).contains(&sy_i) {
                    continue;
                }
                let sy = f64::from(sy_i);
                let sbp = BlockPos::new(sx.floor() as i32, sy_i, sz.floor() as i32);

                if is_hostile {
                    let bl = loaded_block_light_in_dim(world, dimension, sbp);
                    let light_ok = match mob_type {
                        61 => bl <= 11,                // Blaze
                        55 | 56 | 57 | 60 | 62 => true, // Slime/Ghast/PigZombie/Silverfish/MagmaCube
                        _ => bl <= 7,                  // Standard Overworld hostiles
                    };
                    if !light_ok {
                        continue;
                    }
                }

                let bx0 = (sx - half_w).floor() as i32;
                let bx1 = (sx + half_w).floor() as i32;
                let by0 = sy_i;
                let by1 = (sy + mob_h - 0.01).floor().max(sy) as i32;
                let bz0 = (sz - half_w).floor() as i32;
                let bz1 = (sz + half_w).floor() as i32;
                let mut clear = true;
                'clearance: for bx in bx0..=bx1 {
                    for by in by0..=by1 {
                        for bz in bz0..=bz1 {
                            if !(0..256).contains(&by)
                                || classify_path_block(world, dimension, BlockPos::new(bx, by, bz))
                                    != PathBlockKind::Air
                            {
                                clear = false;
                                break 'clearance;
                            }
                        }
                    }
                }
                if !clear {
                    continue;
                }

                if spawn_server_mob_in_dim(
                    mob_type,
                    dimension,
                    sx,
                    sy,
                    sz,
                    world,
                    players,
                    next_entity_id,
                )
                .is_some()
                {
                    nearby += 1;
                    spawned_any = true;
                    // Exact vanilla `MobSpawnerBaseLogic.java:108-111`: AuxSFX `2004` at spawner + explosion smoke at mob!
                    broadcast_effect_near(players, dimension, 2004, pos, 0);
                    broadcast_dim(
                        players,
                        dimension,
                        &pkt_particles(
                            0, // EXPLOSION_NORMAL (`EntityLiving.spawnExplosionParticle`)
                            false,
                            sx as f32,
                            (sy + 0.5) as f32,
                            sz as f32,
                            0.3,
                            0.3,
                            0.3,
                            0.02,
                            10,
                            &[],
                        ),
                    );
                }
            }
        }

        // Exact vanilla `MobSpawnerBaseLogic.java:117-119`: ONLY call `resetTimer()` if at least one mob spawned
        // (or cap reached mid-loop); if all attempts failed due to light/obstruction, keep `delay = 0` to retry next tick!
        if spawned_any || hit_cap {
            broadcast_dim(players, dimension, &pkt_block_action(pos, 1, 0, 52));
            let next_delay = roll_next_delay(&mut world.rng);
            if let Some(sp) = world.mob_spawners.get_mut(&key) {
                sp.delay = next_delay;
            }
        }
    }
}


/// Exact vanilla 1.8.9 `EntityTracker.java:93-102` `sendVelocityUpdates` table for living mobs:
/// `true` for Squid (`94`), Ender Dragon (`63`), and all `IAnimals`, `false` for Wither (`64`) and Bat (`65`).
#[inline]
pub(crate) fn mob_sends_velocity_updates(mob_type: u8) -> bool {
    !matches!(mob_type, 64 | 65)
}

/// Exact vanilla 1.8.9 `EntityTrackerEntry.updatePlayerList` (`EntityTrackerEntry.java:148-260`):
/// - Runs at exact `updateFrequency = 3` (`mob.age_ticks.is_multiple_of(3)` or `force_sync`).
/// - Emits `S12 EntityVelocity`, `S15 RelMove` / `S16 Look` / `S17 LookMove` / `S18 EntityTeleport`,
///   and threshold-gated `S19 EntityHeadLook`.
/// - Updates `enc_x/y/z` ONLY when a position packet (`S15`/`S17`/`S18`) was sent (zero drift!),
///   and updates `enc_yaw/pitch` when a rotation packet (`S16`/`S17`/`S18`) was sent.
pub(crate) fn sync_mob_entity_tracker(
    mob: &mut ServerMob,
    players: &HashMap<u64, ConnectedPlayer>,
    force_sync: bool,
) {
    if !mob.net_tracker.initialized {
        mob.net_tracker = MobNetTracker::from_mob(mob);
        return;
    }
    if !force_sync && !mob.age_ticks.is_multiple_of(3) {
        return;
    }

    let new_enc_x = encode_fixed_pos(mob.x);
    let new_enc_y = encode_fixed_pos(mob.y);
    let new_enc_z = encode_fixed_pos(mob.z);
    let new_yaw = encode_angle_byte(mob.yaw);
    let new_pitch = encode_angle_byte(mob.pitch);
    let new_head = encode_angle_byte(mob.head_yaw);

    let t = &mut mob.net_tracker;
    t.ticks_since_teleport = t.ticks_since_teleport.saturating_add(1);

    let dx = new_enc_x - t.enc_x;
    let dy = new_enc_y - t.enc_y;
    let dz = new_enc_z - t.enc_z;

    let moved = dx.abs() >= 4
        || dy.abs() >= 4
        || dz.abs() >= 4
        || mob.age_ticks.is_multiple_of(60);
    let rotated = new_yaw.wrapping_sub(t.enc_yaw).unsigned_abs() >= 4
        || new_pitch.wrapping_sub(t.enc_pitch).unsigned_abs() >= 4;
    let use_teleport = t.ticks_since_teleport >= 400
        || !(-128..128).contains(&dx)
        || !(-128..128).contains(&dy)
        || !(-128..128).contains(&dz)
        || t.last_on_ground != mob.on_ground;

    // 1. Velocity sync (`S12 EntityVelocity`) for all `sendVelocityUpdates` mobs (`EntityTrackerEntry.java:194-209`)
    if mob_sends_velocity_updates(mob.mob_type) {
        let dvx = mob.vx - t.last_vx;
        let dvy = mob.vy - t.last_vy;
        let dvz = mob.vz - t.last_vz;
        let dv_sq = dvx * dvx + dvy * dvy + dvz * dvz;
        let is_zero = mob.vx == 0.0 && mob.vy == 0.0 && mob.vz == 0.0;
        if dv_sq > 0.02 * 0.02 || (dv_sq > 0.0 && is_zero) {
            t.last_vx = mob.vx;
            t.last_vy = mob.vy;
            t.last_vz = mob.vz;
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_velocity(mob.entity_id, mob.vx, mob.vy, mob.vz),
            );
        }
    }

    // 2. Position / rotation sync (`S18` / `S17` / `S15` / `S16`) (`EntityTrackerEntry.java:163-225`)
    let mut sent_pos = false;
    let mut sent_rot = false;
    if use_teleport {
        t.last_on_ground = mob.on_ground;
        t.ticks_since_teleport = 0;
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_teleport(
                mob.entity_id,
                mob.x,
                mob.y,
                mob.z,
                mob.yaw,
                mob.pitch,
                mob.on_ground,
            ),
        );
        sent_pos = true;
        sent_rot = true;
    } else if moved && rotated {
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_look_move(
                mob.entity_id,
                dx as i8,
                dy as i8,
                dz as i8,
                mob.yaw,
                mob.pitch,
                mob.on_ground,
            ),
        );
        sent_pos = true;
        sent_rot = true;
    } else if moved {
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_rel_move(
                mob.entity_id,
                dx as i8,
                dy as i8,
                dz as i8,
                mob.on_ground,
            ),
        );
        sent_pos = true;
    } else if rotated {
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_look(mob.entity_id, mob.yaw, mob.pitch, mob.on_ground),
        );
        sent_rot = true;
    }

    if sent_pos {
        t.enc_x = new_enc_x;
        t.enc_y = new_enc_y;
        t.enc_z = new_enc_z;
    }
    if sent_rot {
        t.enc_yaw = new_yaw;
        t.enc_pitch = new_pitch;
    }

    // 3. Head look sync (`S19 EntityHeadLook`) gated on >= 4 byte-angle delta (`EntityTrackerEntry.java:247-251`)
    let head_diff = new_head.wrapping_sub(t.enc_head_yaw).unsigned_abs();
    if head_diff >= 4 || (use_teleport && new_head != t.enc_head_yaw) {
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_head_look(mob.entity_id, mob.head_yaw),
        );
        t.enc_head_yaw = new_head;
    }
}

/// Spawn a vanilla 1.8.9 `EntityLightningBolt` (`S2C` global entity type 1) at `(lx, ly, lz)` in `dim`:
/// plays thunder + explosion sounds, places fire on Normal/Hard when `mobGriefing` is enabled,
/// damages nearby players/mobs (`5.0` fire damage + 8s fire), and runs vanilla lightning conversions
/// (Creeper -> Charged Creeper `DW 17 = 1`, Pig -> PigZombie `57`, Villager -> persistent Witch `66`).
pub(crate) fn spawn_lightning_bolt_in_dim(
    dimension: i32,
    lx: f64,
    ly: f64,
    lz: f64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let bolt_entity_id = *next_entity_id;
    *next_entity_id += 1;
    broadcast_dim(players, dimension, &pkt_spawn_global_entity(bolt_entity_id, 1, lx, ly, lz));
    let thunder_pitch = 0.8 + world.rng.next_float() * 0.2;
    let explode_pitch = 0.5 + world.rng.next_float() * 0.2;
    broadcast_sound_near(
        players,
        dimension,
        "ambient.weather.thunder",
        lx,
        ly,
        lz,
        10_000.0,
        thunder_pitch,
    );
    broadcast_sound_near(players, dimension, "random.explode", lx, ly, lz, 2.0, explode_pitch);
    // Exact vanilla 1.8.9 `EntityLightningBolt` (`EntityLightningBolt.java:32-44` & `onUpdate`):
    // when `doFireTick` is true, ignite air above solid support at strike pos (and on Normal/Hard,
    // also attempt up to 4 random `[-1..=1]` neighbors).
    if world.gamerules.do_fire_tick {
        let block_pos = BlockPos::new(lx.floor() as i32, ly.floor() as i32, lz.floor() as i32);
        let fire_state = 51 << 4;
        if (1..255).contains(&block_pos.y)
            && (world.get_block_in_dim(dimension, block_pos) >> 4) == 0
            && can_block_stay_in_dim(dimension, block_pos, fire_state, world)
        {
            world.set_block_in_dim(dimension, block_pos, fire_state);
            broadcast_dim(players, dimension, &pkt_block_change(block_pos, fire_state));
            schedule_fire_update_in_dim(dimension, block_pos, world);
        }
        if world.config.difficulty >= 2 {
            for _ in 0..4 {
                let ox = world.rng.next_int(3) as i32 - 1;
                let oy = world.rng.next_int(3) as i32 - 1;
                let oz = world.rng.next_int(3) as i32 - 1;
                let neighbor_pos = BlockPos::new(block_pos.x + ox, block_pos.y + oy, block_pos.z + oz);
                if (1..255).contains(&neighbor_pos.y)
                    && (world.get_block_in_dim(dimension, neighbor_pos) >> 4) == 0
                    && can_block_stay_in_dim(dimension, neighbor_pos, fire_state, world)
                {
                    world.set_block_in_dim(dimension, neighbor_pos, fire_state);
                    broadcast_dim(players, dimension, &pkt_block_change(neighbor_pos, fire_state));
                    schedule_fire_update_in_dim(dimension, neighbor_pos, world);
                }
            }
        }
    }
    // Tick 1 entity strike (`EntityLightningBolt.java:69-83`, lightningState 2 -> 1),
    // and enqueue tick 2 (`lightningState 1 -> 0`) so newly converted mobs (e.g. Pig -> PigZombie)
    // also receive vanilla's follow-up 5.0 `DamageSource.lightningBolt` hit + `S19(2)`!
    apply_lightning_entity_strike_in_dim(dimension, lx, ly, lz, world, players, next_entity_id);
    world.pending_lightning_bolts.push((dimension, lx, ly, lz));
}

pub(super) fn apply_lightning_entity_strike_in_dim(
    dimension: i32,
    lx: f64,
    ly: f64,
    lz: f64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    // Damage players within vanilla AABB `[-3, +3]` XZ, `[-3, +9]` Y (`EntityLightningBolt.java:76`).
    // Vanilla `DamageSource.lightningBolt` is NOT fire damage (`isFireDamage() == false`).
    let hit_pconns: Vec<u64> = players
        .values()
        .filter(|p| {
            p.dimension == dimension
                && !p.is_dead
                && p.gamemode != 3
                && (p.x - lx).abs() <= 3.0
                && (p.z - lz).abs() <= 3.0
                && p.y >= ly - 3.0
                && p.y <= ly + 9.0
        })
        .map(|p| p.conn_id)
        .collect();
    for pc in hit_pconns {
        if damage_player(
            pc,
            5.0,
            DamageSourceKind::Melee,
            "was struck by lightning",
            false,
            world,
            players,
            next_entity_id,
        ) && let Some(p) = players.get_mut(&pc)
            && !p.effects.contains_key(&12)
        {
            p.fire_ticks = p.fire_ticks.max(160);
        }
    }
    // Transform Creepers (charged), Pigs (-> PigZombie), Villagers (-> Witch), and damage other mobs
    // within vanilla AABB `[-3.0, +3.0]` XZ and `[-3.0, +9.0]` Y (`EntityLightningBolt.java:76`).
    let hit_mobs: Vec<(i32, u8, f64, f64, f64, f32, f32, Option<String>, bool, bool, Option<u64>)> = world
        .mobs
        .iter()
        .filter(|m| {
            m.dimension == dimension
                && m.hp > 0.0
                && (m.x - lx).abs() <= 3.0
                && (m.z - lz).abs() <= 3.0
                && m.y >= ly - 3.0
                && m.y <= ly + 9.0
        })
        .map(|m| {
            (
                m.entity_id,
                m.mob_type,
                m.x,
                m.y,
                m.z,
                m.yaw,
                m.pitch,
                m.custom_name.clone(),
                m.custom_name_visible,
                m.saddled,
                m.rider_conn_id,
            )
        })
        .collect();
    for (meid, mtype, mx, my, mz, myaw, mpitch, mcname, mcname_vis, msaddled, mrider) in hit_mobs {
        if mtype == MOB_ID_CREEPER {
            world.mob_extra.entry(meid).or_default().creeper_charged = true;
            broadcast_dim(players, dimension, &pkt_entity_metadata_byte(meid, 17, 1));
        } else if mtype == MOB_ID_PIG {
            if let Some(rcid) = mrider
                && let Some(rp) = players.get_mut(&rcid)
            {
                rp.riding_entity_id = None;
                let reid = rp.entity_id;
                broadcast_dim(players, dimension, &pkt_entity_attach(reid, -1, false));
            }
            if msaddled {
                spawn_dropped_item_at_in_dim(
                    dimension,
                    mx,
                    my + 0.5,
                    mz,
                    ItemStack::new(329, 1, 0),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            }
            world.mobs.retain(|m| m.entity_id != meid);
            world.mob_extra.remove(&meid);
            world.mob_ai.remove(&meid);
            broadcast_dim(players, dimension, &pkt_destroy_entities(&[meid]));
            if let Some(pzeid) = spawn_server_mob_in_dim(57, dimension, mx, my, mz, world, players, next_entity_id) {
                if let Some(pz) = world.mobs.iter_mut().find(|m| m.entity_id == pzeid) {
                    pz.yaw = myaw;
                    pz.pitch = mpitch;
                    pz.head_yaw = myaw;
                    pz.custom_name = mcname.clone();
                }
                if let Some(ref cname) = mcname {
                    broadcast_dim(players, dimension, &pkt_entity_metadata_custom_name(pzeid, cname));
                }
            }
        } else if mtype == MOB_ID_VILLAGER {
            world.mobs.retain(|m| m.entity_id != meid);
            world.mob_extra.remove(&meid);
            world.mob_ai.remove(&meid);
            broadcast_dim(players, dimension, &pkt_destroy_entities(&[meid]));
            if let Some(weid) = spawn_server_mob_in_dim(66, dimension, mx, my, mz, world, players, next_entity_id) {
                if let Some(wm) = world.mobs.iter_mut().find(|m| m.entity_id == weid) {
                    wm.persistent = true;
                    wm.yaw = myaw;
                    wm.pitch = mpitch;
                    wm.head_yaw = myaw;
                    wm.custom_name = mcname.clone();
                    wm.custom_name_visible = mcname_vis;
                }
                if let Some(ref cname) = mcname {
                    broadcast_dim(
                        players,
                        dimension,
                        &pkt_entity_metadata_custom_name_visible(weid, cname, mcname_vis),
                    );
                }
            }
        } else {
            // `DamageSource.lightningBolt` is NOT fire damage (`isFireDamage() == false`), so even
            // fire-immune Nether mobs like `PigZombie` take 5.0 damage + emit `S19(2)`!
            damage_mob_by_id_with_source(
                meid,
                5.0,
                [0.0, 0.2, 0.0],
                0.0,
                DamageSourceKind::Melee,
                160,
                None,
                None,
                0,
                world,
                players,
                next_entity_id,
            );
        }
    }
}
