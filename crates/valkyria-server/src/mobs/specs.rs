use std::cell::RefCell;
use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_COW, MOB_ID_CREEPER, MOB_ID_ENDERMAN, MOB_ID_PIG, MOB_ID_SHEEP,
    MOB_ID_SKELETON, MOB_ID_SPIDER, MOB_ID_VILLAGER, MOB_ID_ZOMBIE, MobType, PathBlockKind,
    PathFinder, PathFinderConfig, PathWorld,
};
use valkyria_nbt::combat_and_enchants::{
    CreatureAttribute, DamageSourceKind, EnchantmentId, applied_enchantment_level,
};
use valkyria_nbt::commands_and_loot::{JavaRandom, MobKind};

use crate::*;

// ============================================================================
// Live 20 TPS Server Mobs, AI, Spawning, Combat & Vanilla Loot
// ============================================================================

pub(crate) struct MobSpec {
    pub(crate) kind: MobKind,
    pub(crate) max_hp: f32,
    pub(crate) attribute: CreatureAttribute,
    pub(crate) hostile: bool,
    #[allow(dead_code)]
    pub(crate) speed: f64,
    pub(crate) melee_damage: f32,
    pub(crate) hurt_sound: &'static str,
    pub(crate) death_sound: &'static str,
    pub(crate) name: &'static str,
}

/// Vanilla 1.8.9 effective max HP per mob instance (`EntityWolf.java:80`, `EntitySlime.java:150`,
/// `EntityGuardian.java:123-141`, plus `Potion.healthBoost` +4*(amp+1) per `PotionHealthBoost.java`).
pub(crate) fn effective_mob_max_hp(mob: &ServerMob, extra: Option<&MobExtraState>) -> f32 {
    let base = match mob.mob_type {
        95 => if mob.tamed { 20.0 } else { 8.0 },
        55 | 62 => {
            let sz = extra.map(|e| e.slime_size.max(1)).unwrap_or(1);
            f32::from(sz) * f32::from(sz)
        }
        68 if extra.is_some_and(|e| e.is_elder) => 80.0,
        100 => extra.and_then(|e| e.horse_attributes.as_deref()).map_or(53.0, |a| a.max_health),
        _ => mob_spec(mob.mob_type).map(|s| s.max_hp).unwrap_or(20.0),
    };
    let hb_bonus = extra
        .and_then(|e| e.effects.get(&21))
        .map(|ef| 4.0 * f32::from(ef.amplifier.saturating_add(1)))
        .unwrap_or(0.0);
    base + hb_bonus
}

/// Vanilla 1.8.9 `Entity` DataWatcher index 0 bitmask for mobs:
/// bit `0x01` (on fire) | bit `0x20` (invisibility active), never clobbering one with the other!
#[inline]
pub(crate) fn compute_mob_entity_flags(mob: &ServerMob, extra: Option<&MobExtraState>) -> u8 {
    let mut flags = 0u8;
    if mob.fire_ticks > 0 {
        flags |= 0x01;
    }
    if extra.is_some_and(|e| e.effects.contains_key(&14)) {
        flags |= 0x20;
    }
    flags
}

/// Broadcast `S1C` DW 0 flags for `mob_eid` combining fire (`0x01`) and invisibility (`0x20`).
pub(crate) fn sync_mob_entity_flags(
    mob_eid: i32,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let Some((mdim, flags, burning)) = world
        .mobs
        .iter()
        .find(|m| m.entity_id == mob_eid)
        .map(|m| {
            let fl = compute_mob_entity_flags(m, world.mob_extra.get(&mob_eid));
            (m.dimension, fl, m.fire_ticks > 0)
        })
    else {
        return;
    };
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == mob_eid) {
        m.burning_synced = burning;
    }
    world.mob_extra.entry(mob_eid).or_default().entity_flags_synced = flags;
    broadcast_dim(players, mdim, &pkt_entity_metadata_flags(mob_eid, flags));
}

/// Encode `S2CPacketSpawnGlobalEntity` (id `0x2C`, type `1` = Thunderbolt).
pub(crate) fn pkt_spawn_global_entity(
    entity_id: i32,
    entity_type: u8,
    x: f64,
    y: f64,
    z: f64,
) -> WirePacket {
    let mut buf = Vec::with_capacity(20);
    let _ = write_varint(&mut buf, entity_id);
    buf.push(entity_type);
    buf.extend_from_slice(&((x * 32.0).floor() as i32).to_be_bytes());
    buf.extend_from_slice(&((y * 32.0).floor() as i32).to_be_bytes());
    buf.extend_from_slice(&((z * 32.0).floor() as i32).to_be_bytes());
    WirePacket {
        id: 0x2C,
        payload: buf,
    }
}

/// Vanilla 1.8.9 `EntitySheep.getDyeColorMixFromParents` (`EntitySheep.java:233-247`):
/// combines two wool colors via vanilla dye crafting recipes when valid, else picks one parent's color randomly.
pub(super) fn mix_sheep_wool_color(c1: u8, c2: u8, rng: &mut JavaRandom) -> u8 {
    let a = c1.min(c2);
    let b = c1.max(c2);
    match (a, b) {
        (0, 14) => 6,  // White + Red -> Pink
        (0, 15) => 8,  // White + Black -> Silver (Light Gray)
        (0, 7) => 8,   // White + Gray -> Light Gray
        (0, 13) => 5,  // White + Green -> Lime
        (0, 11) => 3,  // White + Blue -> Light Blue
        (14, 4) => 1,  // Red + Yellow -> Orange
        (14, 11) => 10, // Red + Blue -> Purple
        (11, 13) => 9, // Blue + Green -> Cyan
        (10, 6) => 2,  // Purple + Pink -> Magenta
        (7, 15) => 7,
        _ => {
            if rng.next_int(2) == 0 {
                c1
            } else {
                c2
            }
        }
    }
}

/// Shared vanilla 1.8.9 `EnchantmentHelper.applyThornEnchantments` + `EnchantmentThorns.onUserHurt`
/// (`EnchantmentThorns.java:38-53`, `EntityLivingBase.java:680`):
/// rolls boots-first (`[8, 7, 6, 5]`), applies durability (`3` hit / `1` miss with Unbreaking) to the first
/// Exact vanilla 1.8.9 `EntityLivingBase.attackEntityFrom` (`EntityLivingBase.java:676-684`):
/// returns unit `(kx, kz)` pointing away from attacker toward victim `(dx = vx - ax, dz = vz - az)`.
/// When `dx^2 + dz^2 < 1.0E-4` (stacked/overlapping entities), picks a random non-zero horizontal vector!
pub(crate) fn knockback_unit_xz(dx: f64, dz: f64, rng: &mut JavaRandom) -> (f64, f64) {
    let mut rx = dx;
    let mut rz = dz;
    let mut attempts = 0;
    while rx * rx + rz * rz < 1.0e-4 && attempts < 16 {
        rx = (rng.next_double() - rng.next_double()) * 0.01;
        rz = (rng.next_double() - rng.next_double()) * 0.01;
        attempts += 1;
    }
    let len = (rx * rx + rz * rz).sqrt();
    if len < 1.0e-9 {
        (1.0, 0.0)
    } else {
        (rx / len, rz / len)
    }
}

/// Neighbour-aware shape queries in a server dimension, including unloaded chunks.
pub(crate) fn server_block_lookup(
    world: &mut ServerWorld,
    dim: i32,
) -> impl valkyria_world::block_shapes::BlockStateLookup + '_ {
    ServerMobWorld {
        world: RefCell::new(world),
        dim,
    }
}

/// Trace a finite segment through the dimension's actual block states.
/// Client selection and server sight share one DDA and neighbour-dependent
/// selection geometry. Block queries may populate the normal chunk cache.
pub(crate) fn raycast_server_blocks(
    world: &mut ServerWorld,
    dim: i32,
    from: [f64; 3],
    to: [f64; 3],
) -> Option<valkyria_world::physics_bridge::BlockHit> {
    let dir = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let distance = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if !distance.is_finite() {
        return None;
    }
    let view = server_block_lookup(world, dim);
    valkyria_world::raycast_blocks(&view, from, dir, distance).filter(|hit| {
        // Java stops in floor(to). At an integral endpoint the floating-point
        // traversal may touch a voxel just outside this closed segment.
        [hit.pos.x, hit.pos.y, hit.pos.z].into_iter().enumerate().all(|(i, v)| {
            v >= from[i].min(to[i]).floor() as i32 && v <= from[i].max(to[i]).floor() as i32
        })
    })
}

/// Visibility for player interactions between two eye positions.
pub(crate) fn has_line_of_sight_in_dim(
    world: &mut ServerWorld,
    dimension: i32,
    from: [f64; 3],
    to: [f64; 3],
) -> bool {
    raycast_server_blocks(world, dimension, from, to).is_none()
}

/// Thorns piece, plays `"damage.thorns"` vol `0.5` at the attacker, and deals Thorns damage + away-from-wearer
/// `0.4` XZ + `0.4` Y knockback to either a mob or player attacker!
pub(crate) fn apply_player_thorns(
    wearer_conn: u64,
    attacker_mob_eid: Option<i32>,
    attacker_player_conn: Option<u64>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if attacker_mob_eid.is_none() && attacker_player_conn.is_none() {
        return;
    }
    // Exact vanilla `EnchantmentHelper.applyThornEnchantments` (`EnchantmentHelper.java:149-159`):
    // iterates armor slots AND wearer's held item when attacked by a player!
    let Some((wx, wz, thorns_rolls)) = players.get(&wearer_conn).map(|p| {
        let mut rolls: Vec<i16> = [8usize, 7, 6, 5]
            .into_iter()
            .filter_map(|si| {
                p.inventory
                    .get(si)
                    .and_then(|s| s.as_ref())
                    .map(|st| applied_enchantment_level(st, EnchantmentId::Thorns))
                    .filter(|&lvl| lvl > 0)
            })
            .collect();
        if attacker_player_conn.is_some()
            && let Some(held) = p.held_item()
        {
            let hlvl = applied_enchantment_level(held, EnchantmentId::Thorns);
            if hlvl > 0 {
                rolls.push(hlvl);
            }
        }
        (p.x, p.z, rolls)
    }) else {
        return;
    };
    for thorns_lvl in thorns_rolls {
        let prob = valkyria_nbt::combat_and_enchants::thorns_trigger_probability(thorns_lvl);
        let triggered = world.rng.next_float() < prob;
        let extra_dur = if triggered { 3i16 } else { 1i16 };
        let mut broke_armor_sound: Option<(i32, f64, f64, f64, f32)> = None;
        if let Some(p) = players.get_mut(&wearer_conn)
            && (p.gamemode == 0 || p.gamemode == 2)
        {
            // Exact vanilla `EnchantmentHelper.getEnchantedItem(Enchantment.thorns, player)`
            // (`EnchantmentHelper.java:244-262` + `EntityPlayer.getInventory()` = `armorInventory` ONLY):
            // iterate armor slots `[8, 7, 6, 5]` (boots..helmet) and pick uniformly at random — NEVER `held_idx`!
            let candidates: Vec<usize> = [8usize, 7, 6, 5]
                .into_iter()
                .filter(|&si| {
                    p.inventory.get(si).and_then(|s| s.as_ref()).is_some_and(|st| {
                        applied_enchantment_level(st, EnchantmentId::Thorns) > 0
                    })
                })
                .collect();
            let chosen_slot = if candidates.is_empty() {
                None
            } else {
                let pick = world.rng.next_int(candidates.len() as u32) as usize;
                candidates.get(pick).copied()
            };
            if let Some(thorns_slot) = chosen_slot
                && let Some(Some(piece)) = p.inventory.get_mut(thorns_slot)
            {
                let max_d = max_tool_durability(piece.item_id);
                if max_d > 0 {
                    let unbreaking =
                        applied_enchantment_level(piece, EnchantmentId::Unbreaking).max(0);
                    let dprob =
                        valkyria_nbt::combat_and_enchants::unbreaking_damage_probability(
                            unbreaking, true,
                        );
                    let mut applied = 0i16;
                    for _ in 0..extra_dur {
                        if dprob >= 1.0 || world.rng.next_double() < dprob {
                            applied += 1;
                        }
                    }
                    if applied > 0 {
                        piece.damage = piece.damage.saturating_add(applied);
                        if piece.damage > max_d {
                            p.inventory[thorns_slot] = None;
                            let bpitch = 0.8 + world.rng.next_float() * 0.4;
                            broke_armor_sound = Some((p.dimension, p.x, p.y, p.z, bpitch));
                        }
                        p.send(pkt_set_slot(
                            0,
                            thorns_slot as i16,
                            p.inventory[thorns_slot].as_ref(),
                        ));
                    }
                }
            }
        }
        if let Some((bdim, bx, by, bz, bpitch)) = broke_armor_sound {
            broadcast_sound_near(players, bdim, "random.break", bx, by, bz, 0.8, bpitch);
            sync_player_equipment(wearer_conn, world, players);
        }
        if triggered {
            let (tmin, tmax) =
                valkyria_nbt::combat_and_enchants::thorns_damage_range(thorns_lvl);
            let tdmg = if tmax > tmin {
                (tmin + world.rng.next_int((tmax - tmin + 1) as u32) as i32) as f32
            } else {
                tmin as f32
            };
            if let Some(mob_eid) = attacker_mob_eid {
                let mut kb = [0.0, 0.4, 0.0];
                let mob_sound = world
                    .mobs
                    .iter()
                    .find(|m| m.entity_id == mob_eid)
                    .map(|m| (m.dimension, m.x, m.y, m.z));
                if let Some((_, mx, _, mz)) = mob_sound {
                    let (ux, uz) = knockback_unit_xz(mx - wx, mz - wz, &mut world.rng);
                    kb = [ux * 0.4, 0.4, uz * 0.4];
                }
                damage_mob_by_id_with_source(
                    mob_eid,
                    tdmg,
                    kb,
                    0.0,
                    DamageSourceKind::Thorns,
                    0,
                    Some(wearer_conn),
                    None,
                    0,
                    world,
                    players,
                    next_entity_id,
                );
                // Vanilla `EnchantmentThorns.java:44-45`: play `"damage.thorns"` right after `attackEntityFrom`!
                if let Some((mdim, mx, my, mz)) = mob_sound {
                    broadcast_sound_near(players, mdim, "damage.thorns", mx, my, mz, 0.5, 1.0);
                }
            } else if let Some(att_conn) = attacker_player_conn {
                let att_pos = players
                    .get(&att_conn)
                    .map(|ap| (ap.entity_id, ap.dimension, ap.x, ap.y, ap.z));
                if let Some((aeid, adim, ax, ay, az)) = att_pos {
                    let (_, play_hurt) = damage_player_ex(
                        att_conn,
                        tdmg,
                        DamageSourceKind::Thorns,
                        "was killed trying to hurt a player",
                        false,
                        world,
                        players,
                        next_entity_id,
                    );
                    // Vanilla `EnchantmentThorns.java:44-45`: play `"damage.thorns"` right after `attackEntityFrom`!
                    broadcast_sound_near(players, adim, "damage.thorns", ax, ay, az, 0.5, 1.0);
                    if play_hurt {
                        let (ux, uz) = knockback_unit_xz(ax - wx, az - wz, &mut world.rng);
                        let (avx, avy, avz) = world
                            .player_extra
                            .get(&att_conn)
                            .map(|ex| (ex.vx, ex.vy, ex.vz))
                            .unwrap_or((0.0, 0.0, 0.0));
                        broadcast_dim(
                            players,
                            adim,
                            &pkt_entity_velocity(
                                aeid,
                                avx * 0.5 + ux * 0.4,
                                (avy * 0.5 + 0.4).min(0.4000000059604645),
                                avz * 0.5 + uz * 0.4,
                            ),
                        );
                    }
                }
            }
        }
    }
}

pub(crate) fn mob_spec(mob_type: u8) -> Option<MobSpec> {
    let name = valkyria_core::entities::mob_name(mob_type)?;
    match mob_type {
        MOB_ID_CREEPER => {
            let stats = MobType::Creeper.stats();
            Some(MobSpec {
                kind: MobKind::Creeper,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undefined,
                hostile: true,
                speed: 0.14,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.creeper.say",
                death_sound: "mob.creeper.death",
                name,
            })
        }
        MOB_ID_SKELETON => {
            let stats = MobType::Skeleton.stats();
            Some(MobSpec {
                kind: MobKind::Skeleton,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undead,
                hostile: true,
                speed: 0.13,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.skeleton.hurt",
                death_sound: "mob.skeleton.death",
                name,
            })
        }
        MOB_ID_SPIDER => {
            let stats = MobType::Spider.stats();
            Some(MobSpec {
                kind: MobKind::Spider,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Arthropod,
                hostile: true,
                speed: 0.17,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.spider.say",
                death_sound: "mob.spider.death",
                name,
            })
        }
        53 => Some(MobSpec {
            kind: MobKind::Giant,
            max_hp: 100.0,
            attribute: CreatureAttribute::Undefined,
            hostile: true,
            speed: 0.5,
            melee_damage: 50.0,
            hurt_sound: "game.hostile.hurt",
            death_sound: "game.hostile.die",
            name,
        }),
        MOB_ID_ZOMBIE => {
            let stats = MobType::Zombie.stats();
            Some(MobSpec {
                kind: MobKind::Zombie,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undead,
                hostile: true,
                speed: 0.13,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.zombie.hurt",
                death_sound: "mob.zombie.death",
                name,
            })
        }
        55 => Some(MobSpec {
            kind: MobKind::Slime,
            max_hp: 16.0,
            attribute: CreatureAttribute::Undefined,
            hostile: true,
            speed: 0.12,
            melee_damage: 3.0,
            hurt_sound: "mob.slime.big",
            death_sound: "mob.slime.big",
            name,
        }),
        56 => Some(MobSpec {
            kind: MobKind::Ghast,
            max_hp: 10.0,
            attribute: CreatureAttribute::Undefined,
            hostile: true,
            speed: 0.12,
            melee_damage: 0.0,
            hurt_sound: "mob.ghast.scream",
            death_sound: "mob.ghast.death",
            name,
        }),
        57 => Some(MobSpec {
            kind: MobKind::ZombiePigman,
            max_hp: 20.0,
            attribute: CreatureAttribute::Undead,
            hostile: false,
            speed: 0.14,
            melee_damage: 5.0,
            hurt_sound: "mob.zombiepig.zpighurt",
            death_sound: "mob.zombiepig.zpigdeath",
            name,
        }),
        MOB_ID_ENDERMAN => {
            let stats = MobType::Enderman.stats();
            Some(MobSpec {
                kind: MobKind::Enderman,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undefined,
                hostile: false,
                speed: 0.18,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.endermen.hit",
                death_sound: "mob.endermen.death",
                name,
            })
        }
        59 => Some(MobSpec {
            kind: MobKind::CaveSpider,
            max_hp: 12.0,
            attribute: CreatureAttribute::Arthropod,
            hostile: true,
            speed: 0.17,
            melee_damage: 2.0,
            hurt_sound: "mob.spider.say",
            death_sound: "mob.spider.death",
            name,
        }),
        60 => Some(MobSpec {
            kind: MobKind::Silverfish,
            max_hp: 8.0,
            attribute: CreatureAttribute::Arthropod,
            hostile: true,
            speed: 0.16,
            melee_damage: 1.0,
            hurt_sound: "mob.silverfish.hit",
            death_sound: "mob.silverfish.kill",
            name,
        }),
        61 => Some(MobSpec {
            kind: MobKind::Blaze,
            max_hp: 20.0,
            attribute: CreatureAttribute::Undefined,
            hostile: true,
            speed: 0.13,
            melee_damage: 6.0,
            hurt_sound: "mob.blaze.hit",
            death_sound: "mob.blaze.death",
            name,
        }),
        62 => Some(MobSpec {
            kind: MobKind::MagmaCube,
            max_hp: 16.0,
            attribute: CreatureAttribute::Undefined,
            hostile: true,
            speed: 0.13,
            melee_damage: 4.0,
            hurt_sound: "mob.magmacube.big",
            death_sound: "mob.magmacube.big",
            name,
        }),
        63 => Some(MobSpec {
            kind: MobKind::EnderDragon,
            max_hp: 200.0,
            attribute: CreatureAttribute::Undefined,
            hostile: true,
            speed: 0.25,
            melee_damage: 10.0,
            hurt_sound: "mob.enderdragon.hit",
            death_sound: "mob.enderdragon.end",
            name,
        }),
        64 => Some(MobSpec {
            kind: MobKind::Wither,
            max_hp: 300.0,
            attribute: CreatureAttribute::Undead,
            hostile: true,
            speed: 0.18,
            melee_damage: 8.0,
            hurt_sound: "mob.wither.hurt",
            death_sound: "mob.wither.death",
            name,
        }),
        65 => Some(MobSpec {
            kind: MobKind::Bat,
            max_hp: 6.0,
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.14,
            melee_damage: 0.0,
            hurt_sound: "mob.bat.hurt",
            death_sound: "mob.bat.death",
            name,
        }),
        66 => Some(MobSpec {
            kind: MobKind::Witch,
            max_hp: 26.0,
            attribute: CreatureAttribute::Undefined,
            hostile: true,
            speed: 0.13,
            melee_damage: 2.0,
            hurt_sound: "game.neutral.hurt",
            death_sound: "game.neutral.die",
            name,
        }),
        67 => Some(MobSpec {
            kind: MobKind::Endermite,
            max_hp: 8.0,
            attribute: CreatureAttribute::Arthropod,
            hostile: true,
            speed: 0.16,
            melee_damage: 2.0,
            hurt_sound: "mob.silverfish.hit",
            death_sound: "mob.silverfish.kill",
            name,
        }),
        68 => Some(MobSpec {
            kind: MobKind::Guardian,
            max_hp: 30.0,
            attribute: CreatureAttribute::Undefined,
            hostile: true,
            speed: 0.12,
            melee_damage: 6.0,
            hurt_sound: "mob.guardian.hit",
            death_sound: "mob.guardian.death",
            name,
        }),
        MOB_ID_PIG => {
            let stats = MobType::Pig.stats();
            Some(MobSpec {
                kind: MobKind::Pig,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undefined,
                hostile: false,
                speed: 0.10,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.pig.say",
                death_sound: "mob.pig.death",
                name,
            })
        }
        MOB_ID_SHEEP => {
            let stats = MobType::Sheep.stats();
            Some(MobSpec {
                kind: MobKind::Sheep,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undefined,
                hostile: false,
                speed: 0.10,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.sheep.say",
                death_sound: "mob.sheep.say",
                name,
            })
        }
        MOB_ID_COW => {
            let stats = MobType::Cow.stats();
            Some(MobSpec {
                kind: MobKind::Cow,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undefined,
                hostile: false,
                speed: 0.10,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.cow.hurt",
                death_sound: "mob.cow.hurt",
                name,
            })
        }
        MOB_ID_CHICKEN => {
            let stats = MobType::Chicken.stats();
            Some(MobSpec {
                kind: MobKind::Chicken,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undefined,
                hostile: false,
                speed: 0.11,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.chicken.hurt",
                death_sound: "mob.chicken.hurt",
                name,
            })
        }
        94 => Some(MobSpec {
            kind: MobKind::Squid,
            max_hp: 10.0,
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.08,
            melee_damage: 0.0,
            hurt_sound: "game.neutral.hurt",
            death_sound: "game.neutral.die",
            name,
        }),
        95 => Some(MobSpec {
            kind: MobKind::Wolf,
            max_hp: 8.0,
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.14,
            melee_damage: 4.0,
            hurt_sound: "mob.wolf.hurt",
            death_sound: "mob.wolf.death",
            name,
        }),
        96 => Some(MobSpec {
            kind: MobKind::Mooshroom,
            max_hp: 10.0,
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.10,
            melee_damage: 0.0,
            hurt_sound: "mob.cow.hurt",
            death_sound: "mob.cow.hurt",
            name,
        }),
        97 => Some(MobSpec {
            kind: MobKind::SnowGolem,
            max_hp: 4.0,
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.12,
            melee_damage: 0.0,
            hurt_sound: "game.neutral.hurt",
            death_sound: "game.neutral.die",
            name,
        }),
        98 => Some(MobSpec {
            kind: MobKind::Ocelot,
            max_hp: 10.0,
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.16,
            melee_damage: 0.0,
            hurt_sound: "mob.cat.hitt",
            death_sound: "mob.cat.hitt",
            name,
        }),
        99 => Some(MobSpec {
            kind: MobKind::IronGolem,
            max_hp: 100.0,
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.12,
            melee_damage: 14.0,
            hurt_sound: "mob.irongolem.hit",
            death_sound: "mob.irongolem.death",
            name,
        }),
        100 => Some(MobSpec {
            kind: MobKind::Horse,
            max_hp: 53.0, // EntityHorse.applyEntityAttributes, before onInitialSpawn
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.16,
            melee_damage: 0.0,
            hurt_sound: "mob.horse.hit",
            death_sound: "mob.horse.death",
            name,
        }),
        101 => Some(MobSpec {
            kind: MobKind::Rabbit,
            max_hp: 10.0,
            attribute: CreatureAttribute::Undefined,
            hostile: false,
            speed: 0.15,
            melee_damage: 0.0,
            hurt_sound: "mob.rabbit.hurt",
            death_sound: "mob.rabbit.death",
            name,
        }),
        MOB_ID_VILLAGER => {
            let stats = MobType::Villager.stats();
            Some(MobSpec {
                kind: MobKind::Villager,
                max_hp: stats.max_health,
                attribute: CreatureAttribute::Undefined,
                hostile: false,
                speed: 0.10,
                melee_damage: stats.attack_damage,
                hurt_sound: "mob.villager.hit",
                death_sound: "mob.villager.death",
                name,
            })
        }
        _ => None,
    }
}

pub(crate) fn parse_mob_type_name(raw: &str) -> Option<u8> {
    valkyria_core::entities::parse_mob_name(raw)
}

// ============================================================================
// Internal 1.8.9 DataWatcher & Mob Parity Helpers
// ============================================================================

/// Encode `S1CPacketEntityMetadata` setting a single Int (type 2) DataWatcher entry.
pub(crate) fn pkt_md_int(entity_id: i32, index: u8, value: i32) -> WirePacket {
    let mut buf = Vec::with_capacity(12);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((2u8 << 5) | (index & 0x1F)); // type 2 (Int)
    buf.extend_from_slice(&value.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// Encode `S1CPacketEntityMetadata` setting a single Float (type 3) DataWatcher entry (e.g., Wolf DW 18 health).
pub(crate) fn pkt_md_float(entity_id: i32, index: u8, value: f32) -> WirePacket {
    let mut buf = Vec::with_capacity(12);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((3u8 << 5) | (index & 0x1F)); // type 3 (Float)
    buf.extend_from_slice(&value.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

/// The three watched horse attributes used by mounted movement and the health bar.
pub(crate) fn pkt_horse_attributes(entity_id: i32, stats: &HorseAttributes) -> WirePacket {
    let mut buf = Vec::with_capacity(96);
    let _ = write_varint(&mut buf, entity_id);
    buf.extend_from_slice(&3i32.to_be_bytes());
    for (name, value) in [
        ("generic.maxHealth", f64::from(stats.max_health)),
        ("generic.movementSpeed", stats.movement_speed),
        ("horse.jumpStrength", stats.jump_strength),
    ] {
        let _ = write_string(&mut buf, name);
        buf.extend_from_slice(&value.to_be_bytes());
        buf.push(0); // zero modifiers
    }
    WirePacket { id: 0x20, payload: buf }
}

/// Encode `S1CPacketEntityMetadata` for `EntityHorse` (DW 16 Int flags, DW 19 Byte type,
/// DW 20 Int variant, DW 21 String owner UUID, DW 22 Int armor index).
pub(super) fn pkt_md_horse(
    entity_id: i32,
    flags: i32,
    horse_type: u8,
    variant: i32,
    owner_uuid: Option<&str>,
    armor: i32,
) -> WirePacket {
    let mut buf = Vec::with_capacity(64);
    let _ = write_varint(&mut buf, entity_id);
    buf.push((2u8 << 5) | 16u8); // type 2 (Int), index 16: horse flags (0x02 tamed | 0x04 saddled | 0x08 chested)
    buf.extend_from_slice(&flags.to_be_bytes());
    buf.push((0u8 << 5) | 19u8); // type 0 (Byte), index 19: horse type (0 = Horse, 1 = Donkey, 2 = Mule)
    buf.push(horse_type);
    buf.push((2u8 << 5) | 20u8); // type 2 (Int), index 20: coat variant
    buf.extend_from_slice(&variant.to_be_bytes());
    buf.push((4u8 << 5) | 21u8); // type 4 (String), index 21: owner UUID
    let _ = write_string(&mut buf, owner_uuid.unwrap_or(""));
    buf.push((2u8 << 5) | 22u8); // type 2 (Int), index 22: armor index (0..=3)
    buf.extend_from_slice(&armor.to_be_bytes());
    buf.push(127u8);
    WirePacket {
        id: 0x1C,
        payload: buf,
    }
}

#[inline]
pub(crate) fn mob_eye_height(mob_type: u8, is_baby: bool, slime_size: u8) -> f64 {
    mob_eye_height_ex(mob_type, is_baby, slime_size, false, false)
}

/// Entity.getEyeHeight and its mob-specific overrides return Java floats.
/// Preserve that precision at block edges and at flowing-water surfaces.
#[inline]
pub(crate) fn mob_eye_height_ex(
    mob_type: u8,
    is_baby: bool,
    slime_size: u8,
    is_wither_skeleton: bool,
    is_elder: bool,
) -> f64 {
    let eye: f32 = match mob_type {
        MOB_ID_SKELETON if is_wither_skeleton => 2.535 * 0.85,
        MOB_ID_SKELETON => 1.74,
        MOB_ID_SPIDER => 0.65,
        53 => 10.440001,
        MOB_ID_ZOMBIE | 57 if is_baby => 0.93,
        MOB_ID_ZOMBIE | 57 => 1.74,
        55 | 62 => 0.625 * (0.51000005 * f32::from(slime_size.max(1))),
        56 => 2.6,
        MOB_ID_ENDERMAN => 2.55,
        59 | 65 => 0.45,
        60 | 67 => 0.1,
        66 => 1.62,
        68 if is_elder => 1.9975 * 0.5,
        68 => 0.85 * 0.5,
        94 => 0.95 * 0.5,
        97 => 1.7,
        MOB_ID_VILLAGER if is_baby => 0.81,
        MOB_ID_VILLAGER => 1.62,
        MOB_ID_CREEPER | 61 | 64 | MOB_ID_PIG | MOB_ID_SHEEP | MOB_ID_COW | MOB_ID_CHICKEN
        | 95 | 96 | 98 | 99 | 100 | 101 => {
            let height = mob_hitbox_size(mob_type, is_baby, slime_size).1 as f32;
            match mob_type {
                MOB_ID_SHEEP => 0.95 * height,
                MOB_ID_COW | 96 | MOB_ID_CHICKEN | 100 => height,
                95 => 0.8 * height,
                _ => 0.85 * height,
            }
        }
        _ => return mob_hitbox_size(mob_type, is_baby, slime_size).1 * 0.85,
    };
    f64::from(eye)
}

/// Vanilla 1.8.9 `EntityLivingBase.getSoundVolume()` per mob type.
#[inline]
pub(crate) fn mob_sound_volume(mob_type: u8, slime_size: u8) -> f32 {
    match mob_type {
        56 => 10.0, // EntityGhast
        63 => 5.0,  // EntityDragon
        100 => 0.8, // EntityHorse
        92 | 94 | 95 | 96 | 98 => 0.4, // Cow, Squid, Wolf, Mooshroom, Ocelot
        65 => 0.1,  // EntityBat
        55 | 62 => 0.4 * f32::from(slime_size.max(1)), // Slime / MagmaCube
        _ => 1.0,
    }
}

/// Vanilla 1.8.9 `EntityLivingBase.getSoundPitch()` (`(baby ? 1.5 : 1.0) + (r1 - r2) * 0.2`,
/// scaled by `0.95` for Bat per `EntityBat.java:34`).
#[inline]
pub(crate) fn mob_sound_pitch(mob_type: u8, is_baby: bool, rng: &mut JavaRandom) -> f32 {
    let base = (if is_baby { 1.5 } else { 1.0 }) + (rng.next_float() - rng.next_float()) * 0.2;
    if mob_type == 65 { base * 0.95 } else { base }
}

/// Vanilla 1.8.9 ambient / living sound string (`EntityLiving.getLivingSound`).
#[inline]
pub(crate) fn mob_ambient_sound(mob_type: u8, tamed: bool) -> Option<&'static str> {
    match mob_type {
        MOB_ID_VILLAGER => Some("mob.villager.idle"),
        MOB_ID_ZOMBIE => Some("mob.zombie.say"),
        MOB_ID_SKELETON => Some("mob.skeleton.say"),
        MOB_ID_SPIDER | 59 => Some("mob.spider.say"),
        MOB_ID_ENDERMAN => Some("mob.endermen.idle"),
        57 => Some("mob.zombiepig.zpig"),
        56 => Some("mob.ghast.moan"),
        61 => Some("mob.blaze.breathe"),
        63 => Some("mob.enderdragon.growl"),
        64 => Some("mob.wither.idle"),
        67 => Some("mob.silverfish.say"),
        MOB_ID_COW | 96 => Some("mob.cow.say"),
        MOB_ID_SHEEP => Some("mob.sheep.say"),
        MOB_ID_PIG => Some("mob.pig.say"),
        MOB_ID_CHICKEN => Some("mob.chicken.say"),
        95 => Some(if tamed {
            "mob.wolf.panting"
        } else {
            "mob.wolf.bark"
        }),
        98 => tamed.then_some("mob.cat.meow"),
        100 => Some("mob.horse.idle"),
        101 => Some("mob.rabbit.idle"),
        65 => Some("mob.bat.idle"),
        60 => Some("mob.silverfish.say"),
        68 => Some("mob.guardian.idle"),
        _ => None,
    }
}

/// Full variant-aware vanilla 1.8.9 living sound (`getLivingSound`) accounting for
/// Guardian elder/land, Horse variants, Enderman screaming, Wolf angry/whine, Ocelot purr,
/// Wither, Dragon, Rabbit, and Endermite.
pub(crate) fn mob_ambient_sound_for(
    mob: &ServerMob,
    in_water: bool,
    extra: Option<&MobExtraState>,
    rng: &mut JavaRandom,
) -> Option<&'static str> {
    match mob.mob_type {
        MOB_ID_ENDERMAN => Some(if mob.enderman_screaming {
            "mob.endermen.scream"
        } else {
            "mob.endermen.idle"
        }),
        68 => {
            if !in_water {
                Some("mob.guardian.land.idle")
            } else if extra.is_some_and(|e| e.is_elder) {
                Some("mob.guardian.elder.idle")
            } else {
                Some("mob.guardian.idle")
            }
        }
        100 => match mob.cat_type {
            3 => Some("mob.horse.zombie.idle"),
            4 => Some("mob.horse.skeleton.idle"),
            1 | 2 => Some("mob.horse.donkey.idle"),
            _ => Some("mob.horse.idle"),
        },
        95 => {
            if mob.last_attacker.is_some() {
                Some("mob.wolf.growl")
            } else if rng.next_int(3) == 0 {
                Some(if mob.tamed && mob.hp < 10.0 {
                    "mob.wolf.whine"
                } else {
                    "mob.wolf.panting"
                })
            } else {
                Some("mob.wolf.bark")
            }
        }
        98 => {
            if !mob.tamed {
                None
            } else if mob.in_love_ticks > 0 {
                Some("mob.cat.purr")
            } else if rng.next_int(4) == 0 {
                Some("mob.cat.purreow")
            } else {
                Some("mob.cat.meow")
            }
        }
        _ => mob_ambient_sound(mob.mob_type, mob.tamed),
    }
}

/// Exact variant-aware vanilla 1.8.9 `getHurtSound()` (`None` for silent Witch/Squid/Snowman).
pub(crate) fn mob_hurt_sound_for(
    mob: &ServerMob,
    in_water: bool,
    extra: Option<&MobExtraState>,
) -> Option<&'static str> {
    match mob.mob_type {
        66 | 94 | 97 => None,
        55 | 62 => {
            let sz = extra.map(|e| e.slime_size.max(1)).unwrap_or(1);
            Some(if sz > 1 {
                "mob.slime.big"
            } else {
                "mob.slime.small"
            })
        }
        68 => {
            if !in_water {
                Some("mob.guardian.land.hit")
            } else if extra.is_some_and(|e| e.is_elder) {
                Some("mob.guardian.elder.hit")
            } else {
                Some("mob.guardian.hit")
            }
        }
        100 => match mob.cat_type {
            3 => Some("mob.horse.zombie.hit"),
            4 => Some("mob.horse.skeleton.hit"),
            1 | 2 => Some("mob.horse.donkey.hit"),
            _ => Some("mob.horse.hit"),
        },
        _ => mob_spec(mob.mob_type).map(|s| s.hurt_sound),
    }
}

/// Exact variant-aware vanilla 1.8.9 `getDeathSound()` (`None` for silent Witch/Squid/Snowman & Dragon which uses `S28(1018)`).
pub(crate) fn mob_death_sound_for(
    mob: &ServerMob,
    in_water: bool,
    extra: Option<&MobExtraState>,
) -> Option<&'static str> {
    match mob.mob_type {
        63 | 66 | 94 | 97 => None,
        55 | 62 => {
            let sz = extra.map(|e| e.slime_size.max(1)).unwrap_or(1);
            Some(if sz > 1 {
                "mob.slime.big"
            } else {
                "mob.slime.small"
            })
        }
        68 => {
            if !in_water {
                Some("mob.guardian.land.death")
            } else if extra.is_some_and(|e| e.is_elder) {
                Some("mob.guardian.elder.death")
            } else {
                Some("mob.guardian.death")
            }
        }
        100 => match mob.cat_type {
            3 => Some("mob.horse.zombie.death"),
            4 => Some("mob.horse.skeleton.death"),
            1 | 2 => Some("mob.horse.donkey.death"),
            _ => Some("mob.horse.death"),
        },
        _ => mob_spec(mob.mob_type).map(|s| s.death_sound),
    }
}

/// Find the sheltered side of the nearest wooden door within 16 blocks for a Villager seeking refuge at night/rain.
pub(crate) fn find_villager_shelter_goal(
    world: &mut ServerWorld,
    dimension: i32,
    origin: BlockPos,
) -> Option<BlockPos> {
    let mut best: Option<(i32, BlockPos)> = None;
    for dx in -16..=16 {
        let bx = origin.x + dx;
        for dz in -16..=16 {
            let bz = origin.z + dz;
            if !is_chunk_loaded_in_dim(world, dimension, bx >> 4, bz >> 4) {
                continue;
            }
            for dy in -3..=3 {
                let by = origin.y + dy;
                if !(2..252).contains(&by) {
                    continue;
                }
                let dpos = BlockPos::new(bx, by, bz);
                let block_state = world.get_block_in_dim(dimension, dpos);
                let block_id = block_state >> 4;
                if !matches!(block_id, 64 | 193..=197) || (block_state & 8) != 0 {
                    continue;
                }
                let distance_sq = dx * dx + dy * dy + dz * dz;
                if best.is_some_and(|(bd2, _)| distance_sq >= bd2) {
                    continue;
                }
                // Pick an adjacent passable indoor tile behind the door (roofed = !open_sky).
                for (ox, oz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let inside = BlockPos::new(bx + ox, by, bz + oz);
                    if !is_chunk_loaded_in_dim(world, dimension, inside.x >> 4, inside.z >> 4) {
                        continue;
                    }
                    let below = BlockPos::new(inside.x, inside.y - 1, inside.z);
                    let head = BlockPos::new(inside.x, inside.y + 1, inside.z);
                    if is_projectile_blocking(world.get_block_in_dim(dimension, below) >> 4)
                        && is_mob_block_passable(world, dimension, inside, true)
                        && is_mob_block_passable(world, dimension, head, true)
                        && !is_mob_open_sky(
                            world,
                            dimension,
                            f64::from(inside.x) + 0.5,
                            f64::from(inside.y),
                            f64::from(inside.z) + 0.5,
                        )
                    {
                        best = Some((distance_sq, inside));
                        break;
                    }
                }
            }
        }
    }
    best.map(|(_, pos)| pos)
}

/// Find nearest mature Wheat (`59:7`), Carrots (`141:7`), or Potatoes (`142:7`) within `radius` XZ, `±2` Y.
pub(crate) fn find_nearby_mature_crop(
    world: &mut ServerWorld,
    dimension: i32,
    origin: BlockPos,
    radius: i32,
) -> Option<BlockPos> {
    let mut best: Option<(i32, BlockPos)> = None;
    for dx in -radius..=radius {
        let bx = origin.x + dx;
        for dz in -radius..=radius {
            let bz = origin.z + dz;
            if !is_chunk_loaded_in_dim(world, dimension, bx >> 4, bz >> 4) {
                continue;
            }
            for dy in -2..=2 {
                let by = origin.y + dy;
                if !(1..255).contains(&by) {
                    continue;
                }
                let pos = BlockPos::new(bx, by, bz);
                let block_state = world.get_block_in_dim(dimension, pos);
                let block_id = block_state >> 4;
                let meta = block_state & 0x0F;
                if matches!(block_id, 59 | 141 | 142) && meta == 7 {
                    let distance_sq = dx * dx + dy * dy + dz * dz;
                    if best.is_none_or(|(bd2, _)| distance_sq < bd2) {
                        best = Some((distance_sq, pos));
                    }
                }
            }
        }
    }
    best.map(|(_, pos)| pos)
}

/// Vanilla 1.8.9 inherent fire-immune mob check (`Entity.isImmuneToFire`).
#[inline]
pub(crate) fn is_mob_fire_immune(mob_type: u8, is_wither_skeleton: bool) -> bool {
    matches!(mob_type, 56 | 57 | 61 | 62 | 63 | 64)
        || (mob_type == MOB_ID_SKELETON && is_wither_skeleton)
}

/// Vanilla 1.8.9 fire-immune mob check (`Entity.isImmuneToFire` + Fire Resistance potion `12`).
#[inline]
pub(super) fn is_fire_immune_mob(mob_type: u8, is_wither_skeleton: bool, has_fire_res: bool) -> bool {
    has_fire_res || is_mob_fire_immune(mob_type, is_wither_skeleton)
}

/// Vanilla 1.8.9 hurt sound string for `mob_type`.
#[inline]
#[allow(dead_code)]
pub(crate) fn mob_hurt_sound(mob_type: u8) -> &'static str {
    mob_spec(mob_type)
        .map(|s| s.hurt_sound)
        .unwrap_or("game.neutral.hurt")
}

/// Vanilla 1.8.9 `(width, height)` hitbox dimensions for `mob_type`.
#[inline]
pub(crate) fn mob_hitbox_size(mob_type: u8, is_baby: bool, slime_size: u8) -> (f64, f64) {
    let (w, h) = match mob_type {
        MOB_ID_CREEPER => (0.6, 1.8),
        MOB_ID_SKELETON => (0.6, 1.95),
        MOB_ID_SPIDER => (1.4, 0.9),
        53 => (3.6, 10.8),
        MOB_ID_ZOMBIE => (0.6, 1.95),
        55 | 62 => {
            let s = 0.51 * f64::from(slime_size.max(1));
            (s, s)
        }
        56 => (4.0, 4.0),
        57 => (0.6, 1.95),
        MOB_ID_ENDERMAN => (0.6, 2.9),
        59 => (0.7, 0.5),
        60 | 67 => (0.4, 0.3),
        61 => (0.6, 1.8),
        63 => (16.0, 8.0),
        64 => (0.9, 3.5),
        65 => (0.5, 0.9),
        66 => (0.6, 1.95),
        68 => (0.85, 0.85),
        MOB_ID_PIG => (0.9, 0.9),
        MOB_ID_SHEEP | MOB_ID_COW | 96 => (0.9, 1.3),
        MOB_ID_CHICKEN => (0.4, 0.7),
        94 => (0.95, 0.95),
        95 => (0.6, 0.8),
        97 => (0.7, 1.9),
        98 | 101 => (0.6, 0.7),
        99 => (1.4, 2.9),
        100 => (1.4, 1.6),
        MOB_ID_VILLAGER => (0.6, 1.8),
        _ => (0.6, 1.8),
    };
    if is_baby { (w * 0.5, h * 0.5) } else { (w, h) }
}

/// Variant-aware hitbox dimensions: Wither Skeleton (`51`, `is_wither_skeleton = true`) is `0.72 × 2.535`
/// (`EntitySkeleton.java:274-284`).
#[inline]
pub(crate) fn mob_hitbox_size_ex(
    mob_type: u8,
    is_baby: bool,
    slime_size: u8,
    is_wither_skeleton: bool,
) -> (f64, f64) {
    if mob_type == MOB_ID_SKELETON && is_wither_skeleton {
        (0.72, 2.535)
    } else {
        mob_hitbox_size(mob_type, is_baby, slime_size)
    }
}

/// Full variant-aware hitbox dimensions including Elder Guardian `1.9975 × 1.9975`
/// (`EntityGuardian.java:134`: `0.85F * 2.35F`) and Wither Skeleton `0.72 × 2.535`.
#[inline]
pub(crate) fn mob_hitbox_size_for_mob(
    mob_type: u8,
    is_baby: bool,
    extra: Option<&MobExtraState>,
) -> (f64, f64) {
    // EntitySkeleton leaves Entity's initial size alone until setSkeletonType
    // runs. Even an explicit zero read from NBT sets height to 1.95.
    if mob_type == MOB_ID_SKELETON && !extra.is_some_and(|e| e.skeleton_type_explicit || e.is_wither_skeleton) {
        return (0.6, 1.8);
    }
    if mob_type == 68 && extra.is_some_and(|e| e.is_elder) {
        return (1.9975, 1.9975);
    }
    let (slime_sz, is_wither) = extra
        .map(|e| (e.slime_size.max(1), e.is_wither_skeleton))
        .unwrap_or((1, false));
    mob_hitbox_size_ex(mob_type, is_baby, slime_sz, is_wither)
}

/// EntityAIMate expands the first adult's hitbox by eight blocks in every
/// direction and tests the other adult's full hitbox for overlap.
pub(crate) fn in_mate_search_box(mob: &ServerMob, x: f64, y: f64, z: f64) -> bool {
    let (width, height) = mob_hitbox_size(mob.mob_type, false, 1);
    // Entity.setSize receives floats. The small rounding difference
    // matters at a strict box edge (e.g. two chickens 8.4 blocks apart).
    let width = f64::from(width as f32);
    let height = f64::from(height as f32);
    (x - mob.x).abs() < 8.0 + width
        && (z - mob.z).abs() < 8.0 + width
        && (y - mob.y).abs() < 8.0 + height
}

/// Vanilla 1.8.9 Villager profession (`0` Farmer, `1` Librarian, `2` Priest, `3` Blacksmith, `4` Butcher),
/// stored in `MobExtraState.horse_variant` (unused for non-horses) and synced via DW index 16.
#[inline]
pub(crate) fn villager_profession(world: &ServerWorld, entity_id: i32) -> i32 {
    world
        .mob_extra
        .get(&entity_id)
        .map(|e| e.horse_variant.rem_euclid(5))
        .unwrap_or_else(|| entity_id.rem_euclid(5))
}

/// Exact vanilla 1.8.9 difficulty-scaled mob damage (`EntityPlayer.java:748-760`).
#[inline]
pub(crate) fn scale_mob_damage(base: f32, difficulty: u8) -> f32 {
    match difficulty {
        0 => 0.0,
        1 => base / 2.0 + 1.0,
        3 => base * 1.5,
        _ => base,
    }
}

/// Vanilla `ItemFood.isWolfsFavoriteMeat()` heal amounts (`EntityWolf.java:278-283`).
#[inline]
pub(super) fn wolf_meat_heal_amount(item_id: i16) -> Option<f32> {
    match item_id {
        319 => Some(3.0), // Raw Porkchop
        320 => Some(8.0), // Cooked Porkchop
        363 => Some(3.0), // Raw Beef
        364 => Some(8.0), // Steak
        365 => Some(2.0), // Raw Chicken
        366 => Some(6.0), // Cooked Chicken
        367 => Some(4.0), // Rotten Flesh
        411 => Some(3.0), // Raw Rabbit
        412 => Some(5.0), // Cooked Rabbit
        423 => Some(2.0), // Raw Mutton
        424 => Some(6.0), // Cooked Mutton
        _ => None,
    }
}

/// Compute full vanilla 1.8.9 `EntityHorse` DW 16 bitmask (`0x02` tamed, `0x04` saddled, `0x08` chested, `0x20` eating, `0x40` rearing, `0x80` mouth open).
#[inline]
pub(crate) fn horse_dw16_flags(mob: &ServerMob, world: &ServerWorld) -> i32 {
    let is_chested = world
        .horse_inventories
        .get(&mob.entity_id)
        .is_some_and(|inv| inv.len() > 2);
    let extra = world.mob_extra.get(&mob.entity_id);
    (if mob.tamed { 0x02 } else { 0 })
        | (if mob.saddled { 0x04 } else { 0 })
        | (if is_chested { 0x08 } else { 0 })
        | (if extra.is_some_and(|e| e.horse_eating_ticks > 0) { 0x20 } else { 0 })
        | (if extra.is_some_and(|e| e.horse_rearing_ticks > 0) { 0x40 } else { 0 })
        | (if extra.is_some_and(|e| e.horse_mouth_ticks > 0) { 0x80 } else { 0 })
}

/// Exact vanilla 1.8.9 `EntityXPOrb.getXPSplit` (`EntityXPOrb.java:176-198`).
#[inline]
pub(crate) fn vanilla_xp_split(exp_value: i32) -> i32 {
    if exp_value >= 2477 {
        2477
    } else if exp_value >= 1237 {
        1237
    } else if exp_value >= 617 {
        617
    } else if exp_value >= 307 {
        307
    } else if exp_value >= 149 {
        149
    } else if exp_value >= 73 {
        73
    } else if exp_value >= 37 {
        37
    } else if exp_value >= 17 {
        17
    } else if exp_value >= 7 {
        7
    } else if exp_value >= 3 {
        3
    } else {
        1
    }
}

/// Vanilla `EntityHorse.interact` food `(heal_hp, growth_secs, temper_gain, can_breed)` (`EntityHorse.java:625-656`).
#[inline]
pub(super) fn horse_food_effect(item_id: i16) -> Option<(f32, i32, i32, bool)> {
    match item_id {
        296 => Some((2.0, 20, 3, false)),   // Wheat (+20s)
        353 => Some((1.0, 30, 3, false)),   // Sugar (+30s)
        260 => Some((3.0, 60, 3, false)),   // Apple (+60s)
        396 => Some((4.0, 60, 5, true)),    // Golden Carrot (+60s)
        170 => Some((20.0, 180, 0, false)), // Hay Bale (+180s, temper bonus = 0 per `EntityHorse.java:633-635`)
        322 => Some((10.0, 240, 10, true)), // Golden Apple (+240s)
        _ => None,
    }
}

/// Mob eye-to-eye ray (`EntityLivingBase.canEntityBeSeen`).
pub(crate) fn has_line_of_sight(
    world: &mut ServerWorld,
    dimension: i32,
    x0: f64,
    y0: f64,
    z0: f64,
    x1: f64,
    y1: f64,
    z1: f64,
) -> bool {
    has_line_of_sight_in_dim(world, dimension, [x0, y0, z0], [x1, y1, z1])
}

/// Exact vanilla `World.canSeeSky` (`Chunk.heightMap`): checks for any block with `light_opacity > 0`
/// at or above `y` (so transparent glass/torches/flowers do NOT shield Zombies/Skeletons from sunlight!).
#[inline]
pub(crate) fn is_mob_open_sky(world: &ServerWorld, dimension: i32, x: f64, y: f64, z: f64) -> bool {
    if dimension != 0 {
        return false;
    }
    let fx = x.floor() as i32;
    let fy = y.floor().max(0.0) as i32;
    let fz = z.floor() as i32;
    let Some(chunk) = world.chunks.get(&(fx >> 4, fz >> 4)) else {
        return false;
    };
    let lx = fx.rem_euclid(16) as usize;
    let lz = fz.rem_euclid(16) as usize;
    for by in (fy as usize)..256 {
        let block_state = chunk.get_block(lx, by, lz);
        if block_state != 0 && valkyria_world::block_registry::block_props(block_state).light_opacity > 0 {
            return false;
        }
    }
    true
}

/// Vanilla 1.8.9 per-mob `SharedMonsterAttributes.followRange`.
#[inline]
pub(crate) fn mob_follow_range(mob_type: u8) -> f64 {
    match mob_type {
        MOB_ID_ZOMBIE | 57 => 35.0, // EntityZombie & EntityPigZombie (`EntityPigZombie` inherits 35.0)
        56 => 100.0,                // Ghast
        58 => 64.0,                 // Enderman
        61 => 48.0,                 // Blaze
        64 => 40.0,                 // Wither
        _ => 16.0,
    }
}


/// Check if a block ID is hazardous to ground mobs (lava, fire, cactus).
#[inline]
pub(crate) fn is_hazard_block(block_id: u16) -> bool {
    matches!(block_id, 10 | 11 | 51 | 81)
}

/// Classify a `ServerWorld` block at `(dim, pos)` into [`PathBlockKind`] for
/// [`valkyria_entities::mob_ai::PathFinder`] and mob collision checks.
/// Open doors (checking lower-half bit 4!) and open fence gates are passable for ALL mobs (K-P1-7)!
pub(crate) fn classify_path_block(
    world: &mut ServerWorld,
    dimension: i32,
    pos: BlockPos,
) -> PathBlockKind {
    if !(0..256).contains(&pos.y) {
        return PathBlockKind::Air;
    }
    let state = world.get_block_in_dim(dimension, pos);
    let block_id = state >> 4;
    if matches!(block_id, 8 | 9) {
        return PathBlockKind::Water;
    }
    if is_hazard_block(block_id) {
        return PathBlockKind::Hazard;
    }
    if matches!(block_id, 64 | 71 | 193..=197) {
        // Upper door half stores hinge/power, NOT open bit — read lower half at y - 1!
        let lower_st = if (state & 8) != 0 && pos.y > 0 {
            world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - 1, pos.z))
        } else {
            state
        };
        let open = (lower_st & 4) != 0;
        if block_id == 71 {
            // Iron door: passable only when already open; cannot be opened by Villagers/Zombies
            return if open {
                PathBlockKind::Air
            } else {
                PathBlockKind::Solid
            };
        }
        return PathBlockKind::Door { open };
    }
    if matches!(block_id, 96 | 167) {
        return PathBlockKind::Trapdoor {
            open: (state & 4) != 0,
        };
    }
    if matches!(block_id, 107 | 183..=187) {
        // Fence gate: passable when open (bit 4), tall unsteppable barrier when closed
        return if (state & 4) != 0 {
            PathBlockKind::Air
        } else {
            PathBlockKind::FenceOrWall
        };
    }
    if matches!(block_id, 85 | 113 | 139 | 188..=192) {
        return PathBlockKind::FenceOrWall;
    }
    // Exact vanilla `WalkNodeProcessor.java:184-188`: `BlockRailBase` blocks pathing unless already on a rail!
    if matches!(block_id, 27 | 28 | 66 | 157) {
        return PathBlockKind::Rail;
    }
    if is_projectile_blocking(block_id) {
        PathBlockKind::Solid
    } else {
        PathBlockKind::Air
    }
}

/// Check if a block space at `(dim, pos)` is passable for mobs (A* & movement).
/// Open doors (checking lower-half bit 4!) and open fence gates are passable for ALL mobs (K-P1-7)!
pub(crate) fn is_mob_block_passable(
    world: &mut ServerWorld,
    dimension: i32,
    pos: BlockPos,
    can_open_doors: bool,
) -> bool {
    match classify_path_block(world, dimension, pos) {
        PathBlockKind::Air | PathBlockKind::Water | PathBlockKind::Rail => true,
        PathBlockKind::Door { open } => open || can_open_doors,
        PathBlockKind::Trapdoor { open } => open,
        PathBlockKind::Solid | PathBlockKind::Hazard | PathBlockKind::FenceOrWall => false,
    }
}

/// Adapter exposing [`ServerWorld`] to [`valkyria_entities::mob_ai::PathFinder`] via [`PathWorld`].
struct ServerMobWorld<'a> {
    world: RefCell<&'a mut ServerWorld>,
    dim: i32,
}

impl valkyria_world::block_shapes::BlockStateLookup for ServerMobWorld<'_> {
    #[inline]
    fn lookup_block_state(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(0..256).contains(&y) {
            return 0;
        }
        self.world.borrow_mut().get_block_in_dim(self.dim, BlockPos::new(x, y, z))
    }
}

impl PathWorld for ServerMobWorld<'_> {
    fn path_block_at(&self, x: i32, y: i32, z: i32) -> PathBlockKind {
        let mut world = self.world.borrow_mut();
        classify_path_block(&mut world, self.dim, BlockPos::new(x, y, z))
    }
}

/// Bounded 3D grid A* pathfinder powered by [`valkyria_entities::mob_ai::PathFinder`].
/// Navigates around solid walls, climbs 1-block steps, avoids lava/fire/cactus and drops > 3 blocks,
/// swims through water, and routes through wooden doors when `can_open_doors` is true.
#[allow(dead_code)]
pub(crate) fn find_path_astar(
    world: &mut ServerWorld,
    dimension: i32,
    start: BlockPos,
    goal: BlockPos,
    can_open_doors: bool,
) -> Vec<BlockPos> {
    find_path_astar_for_mob(world, dimension, start, goal, can_open_doors, 0, (0.6, 1.95), false, 3)
}

/// Mob-aware 3D grid A* pathfinder passing actual hitbox dimensions (`width`, `height`),
/// vanilla `setAvoidsWater(true)` mobs (disabled temporarily during `Tempt`/`FollowOwner`),
/// Creeper dynamic `getMaxFallHeight()`, and `can_break_doors` for Zombie (`54`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn find_path_astar_for_mob(
    world: &mut ServerWorld,
    dimension: i32,
    start: BlockPos,
    goal: BlockPos,
    can_open_doors: bool,
    mob_type: u8,
    mob_size: (f64, f64),
    allow_water_override: bool,
    max_fall_height: i32,
) -> Vec<BlockPos> {
    find_path_from_position(
        world, dimension,
        [f64::from(start.x) + 0.5, f64::from(start.y), f64::from(start.z) + 0.5],
        goal, can_open_doors, mob_type, mob_size, allow_water_override, max_fall_height,
    ).into_iter().skip(1).collect()
}

/// WalkNodeProcessor tests the footprint from its lower corner. The
/// server stores the cell containing the waypoint center in ServerMob.path.
#[allow(clippy::too_many_arguments)]
pub(crate) fn find_path_from_position(
    world: &mut ServerWorld,
    dimension: i32,
    start_pos: [f64; 3],
    goal: BlockPos,
    can_open_doors: bool,
    mob_type: u8,
    mob_size: (f64, f64),
    allow_water_override: bool,
    max_fall_height: i32,
) -> Vec<BlockPos> {
    let [x, y, z] = start_pos.map(|value| value.floor() as i32);
    let start = BlockPos::new(x, y, z);
    const MAX_EXPANSIONS: usize = 256;
    const MAX_RANGE: i32 = 48;

    if start == goal {
        return Vec::new();
    }
    if (goal.x - start.x).abs() > MAX_RANGE
        || (goal.z - start.z).abs() > MAX_RANGE
        || (goal.y - start.y).abs() > MAX_RANGE
    {
        return Vec::new();
    }

    let start_block_id = world.get_block_in_dim(dimension, start) >> 4;
    let start_in_water = matches!(start_block_id, 8 | 9);
    let start_in_lava = matches!(start_block_id, 10 | 11);

    let (width, height) = mob_size;
    // Endermen and blazes take damage in water but their constructors
    // do not turn on the navigator's avoid-water flag.
    let avoids_water = !allow_water_override && matches!(
        mob_type, 90 | 91 | 92 | 95 | 96 | 97 | 98 | 99 | 100 | 101 | 120
    );
    let finder = PathFinder::new(PathFinderConfig {
        entity_width: width as f32,
        entity_height: height as f32,
        max_fall_height: max_fall_height.max(1),
        max_distance: mob_follow_range(mob_type) as f32,
        max_nodes: MAX_EXPANSIONS,
        // Exact vanilla `EntityAISwimming.java:12`: `canSwim` is ONLY enabled for mobs with `EntityAISwimming`/`AISlimeFloat`
        can_swim: !matches!(mob_type, 61 | 97 | 99),
        avoids_water,
        can_enter_doors: can_open_doors,
        can_break_doors: mob_type == MOB_ID_ZOMBIE,
        min_y: 0,
    });
    let path_world = ServerMobWorld {
        world: RefCell::new(world),
        dim: dimension,
    };

    finder
        .find_path_coords(
            &path_world,
            start_pos,
            [f64::from(goal.x) + 0.5, f64::from(goal.y) + 0.5, f64::from(goal.z) + 0.5],
            start_in_water,
            start_in_lava,
        )
        .map(|path| {
            let shift = ((width as f32 + 1.0) as i32) / 2;
            path.nodes
                .into_iter()
                .map(|n| BlockPos::new(n.x + shift, n.y, n.z + shift))
                .collect()
        })
        .unwrap_or_default()
}

/// PathEntity.getVectorFromIndex adds half the integer clearance width
/// to the corner. Only its fractional part remains after cell conversion.
#[inline]
pub(crate) fn mob_waypoint_center(pos: BlockPos, width: f64) -> [f64; 3] {
    let offset = if (width as f32 + 1.0) as i32 & 1 == 0 { 0.0 } else { 0.5 };
    [f64::from(pos.x) + offset, f64::from(pos.y), f64::from(pos.z) + offset]
}

#[inline]
pub(crate) fn is_breeding_food(mob_type: u8, item_id: i16) -> bool {
    match mob_type {
        MOB_ID_SHEEP | MOB_ID_COW | 96 => item_id == 296, // Sheep, Cow, Mooshroom -> Wheat
        MOB_ID_PIG => item_id == 391,                     // Pig -> Carrot
        MOB_ID_CHICKEN => item_id == 295,                 // Chicken -> Wheat Seeds
        95 => matches!(
            item_id,
            319 | 320 | 363 | 364 | 365 | 366 | 367 | 411 | 412 | 423 | 424
        ), // Wolf -> Meat
        98 => item_id == 349,                             // Vanilla `EntityOcelot.java:209`: Raw Fish ONLY!
        101 => matches!(item_id, 391 | 396 | 37),         // Rabbit -> Carrot, Golden Carrot, Dandelion
        _ => false,
    }
}
