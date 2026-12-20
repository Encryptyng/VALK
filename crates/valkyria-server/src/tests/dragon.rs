use super::*;
use std::io::{BufReader, Read};

#[test]
#[ignore = "requires END_ORACLE_SPAWNS from tools/parity/run_end_parity.ps1"]
fn dragon_end_java_spawns() {
    let path = std::env::var("END_ORACLE_SPAWNS").unwrap();
    let mut trace = Trace(BufReader::new(std::fs::File::open(path).unwrap()));
    assert_eq!(trace.int(), 0x189e0002);
    let count = trace.int();
    let mut crystals = 0;
    for _ in 0..count {
        let seed = trace.long();
        let mut world = arena(seed);
        let players = HashMap::new();
        let mut next = 400;
        ensure_end_dragon_and_crystals(&mut world, &players, &mut next);
        let dragon = world.mobs.iter().find(|m| m.mob_type == 63).unwrap();
        let position = trace.xyz();
        let yaw = trace.float();
        let n = trace.int() as usize;
        let mut expected = Vec::new();
        for _ in 0..n {
            expected.push((
                trace.xyz(),
                trace.float(),
                trace.int() as u16,
                trace.int() as u16,
                trace.int() as u16,
            ));
        }
        let first = world.ender_crystals.first().map(|c| [c.x, c.y, c.z]);
        let detail = || {
            format!(
                "seed={seed} count Java={n} Rust={} dragon yaw Java={yaw} Rust={} first crystal Java={:?} Rust={first:?}",
                world.ender_crystals.len(),
                dragon.yaw,
                expected.first().map(|c| c.0)
            )
        };
        assert_eq!(position, [dragon.x, dragon.y, dragon.z], "{}", detail());
        assert_eq!(n, world.ender_crystals.len(), "{}", detail());
        assert_eq!(yaw, dragon.yaw, "{}", detail());
        for (i, &(pos, yaw, below, before, _)) in expected.iter().enumerate() {
            assert_eq!(
                yaw,
                world.end_gen.crystal_yaws()[i],
                "seed={seed} crystal yaw={i}"
            );
            let c = &world.ender_crystals[i];
            assert_eq!(pos, [c.x, c.y, c.z], "seed={seed} crystal={i}");
            let [x, y, z] = pos.map(|a| a.floor() as i32);
            assert_eq!(
                below,
                world.get_block_in_dim(1, BlockPos::new(x, y - 1, z)),
                "seed={seed} column={i}"
            );
            assert_eq!(
                before,
                world.get_block_in_dim(1, BlockPos::new(x, y, z)),
                "seed={seed} cap={i}"
            );
        }
        tick_ender_crystals(&mut world, &players);
        for (i, &(pos, _, _, _, after)) in expected.iter().enumerate() {
            let [x, y, z] = pos.map(|a| a.floor() as i32);
            assert_eq!(
                after,
                world.get_block_in_dim(1, BlockPos::new(x, y, z)),
                "seed={seed} fire={i}"
            );
            crystals += 1;
        }
    }
    let mut tail = [0u8];
    assert_eq!(trace.0.read(&mut tail).unwrap(), 0);
    println!("end_spawn_seeds={count} crystals={crystals} first_tick_transitions={crystals}");
}

fn arena(seed: i64) -> ServerWorld {
    ServerWorld::new(
        IntegratedServerConfig {
            seed,
            superflat: true,
            difficulty: 2,
            ..Default::default()
        },
        Arc::new(SuperflatChunkProvider),
        None,
    )
}

struct Trace(BufReader<std::fs::File>);
impl Trace {
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut bytes = [0; N];
        self.0.read_exact(&mut bytes).unwrap();
        bytes
    }
    fn long(&mut self) -> i64 {
        i64::from_be_bytes(self.bytes())
    }
    fn int(&mut self) -> i32 {
        i32::from_be_bytes(self.bytes())
    }
    fn boolean(&mut self) -> bool {
        self.bytes::<1>()[0] != 0
    }
    fn float(&mut self) -> f32 {
        f32::from_be_bytes(self.bytes())
    }
    fn double(&mut self) -> f64 {
        f64::from_be_bytes(self.bytes())
    }
    fn xyz(&mut self) -> [f64; 3] {
        [self.double(), self.double(), self.double()]
    }

    fn island(&mut self, world: &mut ServerWorld) {
        // Empty border matches the isolated Java arena outside [-64,64).
        for cx in -12..12 {
            for cz in -12..12 {
                world
                    .end_chunks
                    .insert((cx, cz), ChunkColumnData::new(cx, cz));
            }
        }
        for z in -64i32..64 {
            for x in -64i32..64 {
                let column = world.end_chunks.get_mut(&(x >> 4, z >> 4)).unwrap();
                loop {
                    let start = self.bytes::<1>()[0];
                    if start == 255 {
                        break;
                    }
                    let [end, id] = self.bytes();
                    for y in start..end {
                        column.set_block(
                            (x & 15) as usize,
                            y as usize,
                            (z & 15) as usize,
                            u16::from(id) << 4,
                        );
                    }
                }
            }
        }
    }
}

/// Replay real 1.8.9 EntityDragon.onUpdate calls from tools/parity/DragonOracle.java.
/// Compare every frame before applying player armor, knockback or resistance to
/// the probes. The input contains player positions and external events only.
#[test]
#[ignore = "requires DRAGON_ORACLE from tools/parity/run_dragon_parity.ps1"]
fn dragon_java_replay() {
    let path = std::env::var("DRAGON_ORACLE").unwrap();
    let mut trace = Trace(BufReader::new(std::fs::File::open(path).unwrap()));
    assert_eq!(trace.int(), 0x189d0002);
    let count = trace.int();
    let (
        mut frames,
        mut bites,
        mut pushes,
        mut removed,
        mut slowed,
        mut heals,
        mut broken,
        mut hits,
        mut focus_changes,
    ) = (0, 0, 0, 0, 0, 0, 0, 0, 0);
    let (mut max_error, mut rounded) = (0.0_f64, 0);
    let mut first_rounding = None;
    let (mut islands, mut blasts, mut rays, mut ray_hits) = (0, 0, 0, 0);
    for _ in 0..count {
        let seed = trace.long();
        let kind = trace.int();
        let ticks = trace.int();
        let [x, y, z] = trace.xyz();
        let yaw = trace.float();
        let mut world = arena(seed);
        let mut players = HashMap::new();
        let mut next = 400;
        let dim = i32::from(kind == 4);
        let eid =
            spawn_server_mob_in_dim(63, dim, x, y, z, &mut world, &players, &mut next).unwrap();
        let mob = &mut world.mobs[0];
        mob.yaw = yaw;
        mob.hp = 155.0;
        mob.dragon.as_mut().unwrap().rng.set_seed(seed);
        let n = trace.int();
        for i in 1..=n {
            let (mut p, _) = make_wave8_player(i as u64, i, "Probe", dim, 0.0, 64.0, 0.0);
            p.gamemode = match i {
                2 => 1,
                3 => 3,
                _ => 0,
            };
            players.insert(i as u64, p);
        }
        for i in 0..trace.int() {
            let [x, y, z] = trace.xyz();
            world.ender_crystals.push(EnderCrystal {
                entity_id: 100 + i,
                dimension: dim,
                x,
                y,
                z,
            });
        }
        if kind == 4 {
            trace.island(&mut world);
            islands += 1;
        }
        for tick in 1..=ticks {
            world.world_age += 1;
            for i in 1..=n {
                let p = players.get_mut(&(i as u64)).unwrap();
                [p.x, p.y, p.z] = trace.xyz();
            }
            world.gamerules.mob_griefing = trace.boolean();
            for _ in 0..trace.int() {
                let pos = BlockPos::new(trace.int(), trace.int(), trace.int());
                world.set_block_in_dim(dim, pos, (trace.int() as u16) << 4);
            }
            if trace.boolean() {
                if world
                    .mob_extra
                    .get(&eid)
                    .is_some_and(|e| e.active_crystal_eid.is_some())
                {
                    broken += 1;
                }
                world.ender_crystals.clear();
            }
            let old_hp = world.mobs[0].hp;
            let dragon = world.mobs[0].dragon.as_mut().unwrap();
            let old_focus = dragon.target_player;
            dragon.force_new_target = trace.boolean();
            dragon.no_ai = trace.boolean();
            if trace.boolean() {
                let [ex, ey, ez] = trace.xyz();
                let strength = trace.float();
                trigger_explosion_in_dim(
                    dim,
                    ex,
                    ey,
                    ez,
                    strength,
                    false,
                    &mut world,
                    &mut players,
                    &mut next,
                );
                blasts += 1;
            }
            let part = trace.int();
            if part >= 0 {
                let kind = trace.int();
                let damage = trace.float();
                let src = match kind {
                    0 => DamageSourceKind::Projectile,
                    1 => DamageSourceKind::Explosion,
                    _ => DamageSourceKind::Melee,
                };
                assert!(hit_dragon_part(
                    eid,
                    part as usize,
                    damage,
                    src,
                    (kind == 2).then_some(1),
                    0,
                    &mut world,
                    &players,
                    &mut next
                ));
                hits += 1;
            }
            prepare_dragon_ticks(&mut world, &players, &mut next);
            let mut mob = world.mobs.pop().unwrap();
            let mut effects = DragonEffects::default();
            let targets = snapshot_players(&players);
            dragon_flight(&mut mob, &targets, &[], &mut world, &players, &mut effects);
            let d = mob.dragon.as_ref().unwrap();
            let diagnostic = || format!("seed={seed} scenario={kind} tick={tick}");
            macro_rules! check {
                ($field:expr,$java:expr,$rust:expr) => {
                    assert_eq!(
                        $java,
                        $rust,
                        "{} field={} Java (left), Rust (right)",
                        diagnostic(),
                        $field
                    )
                };
            }
            let mut compare = |field: &str, java: f64, rust: f64| {
                let delta = (java - rust).abs();
                if delta > 0.0 {
                    rounded += 1;
                    max_error = max_error.max(delta);
                    first_rounding.get_or_insert_with(|| {
                        format!("{} {field} Java={java:?} Rust={rust:?}", diagnostic())
                    });
                }
                assert!(
                    delta <= 1e-10,
                    "{} {field} Java={java:?} Rust={rust:?} delta={delta:?}",
                    diagnostic()
                );
            };
            for (name, value) in [
                ("x", mob.x),
                ("y", mob.y),
                ("z", mob.z),
                ("vx", mob.vx),
                ("vy", mob.vy),
                ("vz", mob.vz),
                ("target_x", d.target[0]),
                ("target_y", d.target[1]),
                ("target_z", d.target[2]),
            ] {
                compare(name, trace.double(), value);
            }
            check!("yaw", trace.float(), mob.yaw);
            check!("turn", trace.float(), d.turn);
            check!("health", trace.float(), mob.hp);
            check!("hurtTime", trace.int(), i32::from(mob.hurt_ticks));
            check!("livingSoundTime", trace.int(), d.sound_time);
            check!("ringBufferIndex", trace.int(), d.history.index());
            check!("player", trace.int(), d.target_player.unwrap_or(0) as i32);
            check!(
                "crystal",
                trace.int(),
                world.mob_extra[&eid].active_crystal_eid.unwrap_or(0)
            );
            check!("slowed", trace.boolean(), d.slowed);
            check!("removed", trace.int(), effects.removed_blocks.len() as i32);
            for b in d.parts {
                for value in [b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z] {
                    compare("part AABB", trace.double(), value);
                }
            }
            for i in 1..=n {
                let hit = effects
                    .contacts
                    .iter()
                    .find(|c| c.target == VanillaAiTarget::Player(i as u64));
                let bite = hit.is_some_and(|c| c.bite);
                let push = hit.map_or([0.0; 3], |c| c.push);
                check!("bite", trace.float(), if bite { 10.0 } else { 0.0 });
                for value in push {
                    compare("wing", trace.double(), value);
                }
                if bite {
                    bites += 1;
                }
                if push[1] > 0.0 {
                    pushes += 1;
                }
            }
            if tick % 8 == 0 {
                let start = trace.xyz();
                let end = trace.xyz();
                let hit = d.trace(start, end, true);
                check!(
                    "projectile part",
                    trace.int(),
                    hit.map_or(-1, |(i, _, _)| i as i32)
                );
                compare(
                    "projectile distance squared",
                    trace.double(),
                    hit.map_or(0.0, |(_, distance, _)| distance),
                );
                rays += 1;
                if hit.is_some() {
                    ray_hits += 1;
                }
            }
            removed += effects.removed_blocks.len();
            if d.slowed {
                slowed += 1;
            }
            if mob.hp > old_hp {
                heals += 1;
            }
            if old_focus != d.target_player {
                focus_changes += 1;
            }
            frames += 1;
            world.mobs.push(mob);
        }
    }
    let mut tail = [0u8];
    assert_eq!(trace.0.read(&mut tail).unwrap(), 0);
    println!(
        "seeds={count} ticks={frames} focus_changes={focus_changes} part_hits={hits} bites={bites} wing_contacts={pushes} blocks_removed={removed} slowed_ticks={slowed} heals={heals} linked_crystals_lost={broken}"
    );
    println!(
        "nonidentical_doubles={rounded} max_abs_delta={max_error:?} first_rounding={first_rounding:?}"
    );
    println!(
        "end_arenas={islands} explosions={blasts} projectile_rays={rays} projectile_hits={ray_hits}"
    );
    assert_eq!(rounded, 0, "first f64 difference {first_rounding:?}");
}

fn flying_dragon() -> (ServerWorld, i32, i32) {
    let mut world = arena(189);
    let mut players = HashMap::new();
    let mut next = 400;
    let eid =
        spawn_server_mob_in_dim(63, 0, 0.0, 80.0, 0.0, &mut world, &players, &mut next).unwrap();
    world.mobs[0].yaw = 0.0;
    tick_mobs(&mut world, &mut players, &mut next);
    (world, eid, next)
}

#[test]
fn dragon_legacy_crystal_id_cannot_shadow_the_head() {
    let (mut world, old, mut next) = flying_dragon();
    let [x, y, z] = world.mobs[0].dragon.as_ref().unwrap().part_location(0);
    world.ender_crystals.push(EnderCrystal {
        entity_id: old + 1,
        dimension: 0,
        x: 32.0,
        y,
        z,
    });
    world.mob_extra.entry(old).or_default().active_crystal_eid = Some(old + 1);
    world.reserve_loaded_dragon_parts();
    let eid = world.mobs[0].entity_id;
    assert_ne!(eid, old);
    assert_eq!(world.mob_extra[&eid].active_crystal_eid, Some(old + 1));
    assert_eq!(world.allocate_mca_entity_id(), eid + 8);
    world.reserve_loaded_dragon_parts();
    assert_eq!(world.mobs[0].entity_id, eid);
    let (p, _) = make_wave8_player(1, 10, "Legacy", 0, x, y, z - 2.0);
    let mut players = HashMap::from([(1, p)]);
    handle_use_entity(1, eid + 1, 1, &mut world, &mut players, &mut next);
    assert_eq!(world.mobs[0].hp, 199.0);
    assert_eq!(world.ender_crystals[0].entity_id, old + 1);
}

#[test]
fn dragon_end_crystal_shares_cap_and_lights_it_on_first_tick() {
    let mut world = arena(0);
    let players = HashMap::new();
    let mut next = 400;
    ensure_end_dragon_and_crystals(&mut world, &players, &mut next);
    assert_eq!(world.ender_crystals.len(), 13);
    let c = &world.ender_crystals[0];
    assert_eq!([c.x, c.y, c.z], [-42.5, 74.0, -60.5]);
    let pos = BlockPos::new(-43, 74, -61);
    let below = BlockPos::new(-43, 73, -61);
    assert_eq!(world.get_block_in_dim(1, below), 49 << 4);
    assert_eq!(world.get_block_in_dim(1, pos), block_states::BEDROCK);
    tick_ender_crystals(&mut world, &players);
    assert_eq!(world.get_block_in_dim(1, pos), 51 << 4);
    assert_eq!(world.get_block_in_dim(1, below), 49 << 4);
    ensure_end_dragon_and_crystals(&mut world, &players, &mut next);
    assert_eq!(world.ender_crystals.len(), 13);
}

#[test]
fn dragon_spawn_and_first_tick_match_java() {
    let mut world = arena(0);
    let mut players = HashMap::new();
    let mut next = 400;
    ensure_end_dragon_and_crystals(&mut world, &players, &mut next);
    let d = &mut world.mobs[0];
    assert_eq!((d.x, d.y, d.z), (0.0, 128.0, 0.0));
    assert_eq!(d.dragon.as_ref().unwrap().target, [0.0, 100.0, 0.0]);
    assert!(
        world
            .ender_crystals
            .iter()
            .all(|c| c.entity_id > d.entity_id + DRAGON_PARTS)
    );
    // Java new Random(0x6ab4e83aL).nextFloat() * 360F for the oracle's spawn yaw.
    d.yaw = valkyria_core::JavaRandom::new(0x6ab4e83a).next_float() * 360.0;
    d.dragon.as_mut().unwrap().rng.set_seed(0);
    tick_mobs(&mut world, &mut players, &mut next);
    let d = &world.mobs[0];
    assert_eq!(
        [d.x, d.y, d.z],
        [
            0.004927486181259155,
            127.93999999672174,
            -0.019164135679602623
        ]
    );
}

#[test]
fn dragon_melee_resolves_protocol_part_ids_and_parent_cursor() {
    for (part, parent, damage) in [
        (0, false, 8.0),
        (1, false, 3.0),
        (4, false, 3.0),
        (6, false, 3.0),
        (0, true, 8.0),
    ] {
        let (mut world, eid, mut next) = flying_dragon();
        assert_eq!(next, eid + 8);
        assert_eq!(world.max_loaded_entity_id(), eid + 7);
        let [x, y, z] = world.mobs[0].dragon.as_ref().unwrap().part_location(part);
        let (mut p, _) = make_wave8_player(1, 10, "Melee", 0, x, y, z - 2.75);
        p.on_ground = false;
        p.fall_distance = 3.0;
        p.inventory[36] = Some(ItemStack::new(276, 1, 0));
        let mut players = HashMap::from([(1, p)]);
        let id = if parent { eid } else { eid + 1 + part as i32 };
        handle_use_entity(1, id, 1, &mut world, &mut players, &mut next);
        assert_eq!(
            world.mobs[0].hp,
            200.0 - damage,
            "part={part} parent={parent}"
        );
        assert_eq!(players[&1].inventory[36].as_ref().unwrap().damage, 1);
        assert_eq!(world.mobs[0].hurt_ticks, 10);
        let before = world.mobs[0].dragon.as_ref().unwrap().target;
        handle_use_entity(1, id, 1, &mut world, &mut players, &mut next);
        assert_eq!(world.mobs[0].hp, 200.0 - damage);
        assert_ne!(world.mobs[0].dragon.as_ref().unwrap().target, before);
    }
    let (mut world, eid, mut next) = flying_dragon();
    let [x, y, z] = world.mobs[0].dragon.as_ref().unwrap().part_location(0);
    let (p, _) = make_wave8_player(1, 10, "OutOfReach", 0, x, y, z - 6.1);
    let mut players = HashMap::from([(1, p)]);
    handle_use_entity(1, eid + 1, 1, &mut world, &mut players, &mut next);
    assert_eq!(world.mobs[0].hp, 200.0);
}

#[test]
fn dragon_arrow_hits_tail_outside_old_sphere_and_misses_empty_space() {
    for (part, damage) in [(0, 8.0), (1, 3.0), (4, 3.0), (5, 3.0), (7, 0.0)] {
        let (mut world, eid, mut next) = flying_dragon();
        let d = &world.mobs[0];
        let (pos, vel) = if part == 7 {
            ([d.x, d.y + 5.9, d.z], [0.2, 0.0, 0.0])
        } else {
            let [x, y, z] = d.dragon.as_ref().unwrap().part_location(part);
            ([x, y + 4.0, z], [0.0, -4.0, 0.0])
        };
        let (p, _) = make_wave8_player(1, 10, "Shooter", 0, 16.0, 80.0, 16.0);
        let mut players = HashMap::from([(1, p)]);
        spawn_projectile_from_player(
            1,
            ProjectileKind::Arrow,
            2.0,
            0.0,
            0.05,
            0.99,
            0,
            &mut world,
            &players,
            &mut next,
        );
        let arrow = &mut world.projectiles[0];
        [arrow.x, arrow.y, arrow.z] = pos;
        [arrow.vx, arrow.vy, arrow.vz] = vel;
        tick_projectiles(&mut world, &mut players, &mut next);
        assert_eq!(world.mobs[0].hp, 200.0 - damage, "part {part}");
        assert_eq!(world.projectiles.is_empty(), part != 7);
        assert_eq!(world.mob_extra[&eid].arrow_count, 0);
    }
}

#[test]
fn dragon_bites_every_living_target_except_spectators_and_stops_when_hurt() {
    let (mut world, eid, mut next) = flying_dragon();
    let [x, y, z] = world.mobs[0].dragon.as_ref().unwrap().part_location(0);
    let mut players = HashMap::new();
    for id in 1..=4 {
        let (mut player, _) = make_wave8_player(id, 10 + id as i32, "Target", 0, x, y, z);
        player.gamemode = match id {
            3 => 3,
            4 => 1,
            _ => 0,
        };
        players.insert(id, player);
    }
    let cow = spawn_server_mob_in_dim(92, 0, x, y, z, &mut world, &players, &mut next).unwrap();
    tick_mobs(&mut world, &mut players, &mut next);
    for id in 1..=2 {
        assert_eq!(players[&id].health, 10.0);
        assert_eq!(
            world.player_last_hurt_by_mob[&id].0,
            VanillaAiTarget::Mob(eid)
        );
    }
    assert_eq!(players[&3].health, 20.0);
    assert_eq!(players[&4].health, 20.0);
    assert_eq!(
        world.mobs.iter().find(|m| m.entity_id == cow).unwrap().hp,
        0.0
    );
    let [x, y, z] = world.mobs[0].dragon.as_ref().unwrap().part_location(0);
    let (p, _) = make_wave8_player(5, 15, "FreshTarget", 0, x, y, z);
    players.insert(5, p);
    world.mobs[0].hurt_ticks = 2;
    tick_mobs(&mut world, &mut players, &mut next);
    assert_eq!(players[&5].health, 20.0);
    assert!(!world.player_extra.contains_key(&5));
}

#[test]
fn dragon_wing_pushes_stack_with_motion_and_do_not_need_attack_damage() {
    let (mut world, _, mut next) = flying_dragon();
    world.config.difficulty = 0;
    let [x, y, z] = world.mobs[0].dragon.as_ref().unwrap().part_location(1);
    let (p, rx) = make_wave8_player(1, 10, "Wings", 0, x + 0.9, y, z + 0.3);
    let mut players = HashMap::from([(1, p)]);
    world.player_extra.entry(1).or_default().vy = -0.125;
    tick_mobs(&mut world, &mut players, &mut next);
    let extra = &world.player_extra[&1];
    assert_eq!(extra.vy, -0.125 + f64::from(0.2f32) * 2.0);
    assert_eq!(players[&1].health, 20.0);
    assert!(rx.try_iter().any(|cmd|matches!(cmd,WriterCmd::Send(wp)
        if matches!(ServerPacket::decode(wp.id,&wp.payload),Ok(ServerPacket::EntityVelocity{entity_id:10,vy,..}) if vy>0))));
}

#[test]
fn dragon_no_ai_still_heals_by_entity_age_and_rescans_an_expanded_box() {
    let (mut world, eid, mut next) = flying_dragon();
    let mut players = HashMap::new();
    let d = &mut world.mobs[0];
    d.hp = 180.0;
    d.age_ticks = 8;
    let start = [d.x, d.y, d.z];
    let dragon = d.dragon.as_mut().unwrap();
    dragon.no_ai = true;
    let seed = (0..1000)
        .find(|seed| {
            let mut rng = valkyria_core::JavaRandom::new(*seed);
            rng.next_int(1000);
            rng.next_int(10) == 0
        })
        .unwrap();
    dragon.rng.set_seed(seed);
    world.ender_crystals.push(EnderCrystal {
        entity_id: 500,
        dimension: 0,
        x: d.x + 40.5,
        y: d.y,
        z: d.z + 32.0,
    });
    world.ender_crystals.push(EnderCrystal {
        entity_id: 501,
        dimension: 1,
        x: d.x,
        y: d.y,
        z: d.z,
    });
    world.world_age = 100;
    tick_mobs(&mut world, &mut players, &mut next);
    assert_eq!(world.mob_extra[&eid].active_crystal_eid, Some(500));
    assert_eq!(world.mobs[0].hp, 180.0);
    world.world_age += 1;
    tick_mobs(&mut world, &mut players, &mut next);
    let d = &world.mobs[0];
    assert_eq!(d.hp, 181.0);
    assert_eq!([d.x, d.y, d.z], start);
}

#[test]
#[ignore = "requires DRAGON_ORACLE death trace from tools/parity/run_dragon_parity.ps1"]
fn dragon_java_death_replay() {
    let path = std::env::var("DRAGON_ORACLE").unwrap();
    let mut trace = Trace(BufReader::new(std::fs::File::open(path).unwrap()));
    assert_eq!(trace.int(), 0x189d0004);
    let count = trace.int();
    let (mut orb_count, mut effects, mut blocks, mut crystal_kills) = (0, 0, 0, 0);
    for _ in 0..count {
        let seed = trace.long();
        let mut world = arena(seed);
        world.gamerules.do_mob_loot = trace.boolean();
        let [x, y, z] = trace.xyz();
        let (mut p, rx) = make_wave8_player(1, 10, "Witness", 0, x, y, z);
        p.gamemode = 3;
        let mut players = HashMap::from([(1, p)]);
        let mut next = 400;
        spawn_server_mob_in_dim(63, 0, x, y, z, &mut world, &players, &mut next).unwrap();
        let mob = &mut world.mobs[0];
        mob.yaw = trace.float();
        mob.hp = 0.0;
        mob.dragon.as_mut().unwrap().rng.set_seed(seed);
        if trace.boolean() {
            mob.hp = 10.0;
            [mob.vx, mob.vy, mob.vz] = [0.1, -0.2, -0.35];
            world
                .mob_extra
                .entry(mob.entity_id)
                .or_default()
                .active_crystal_eid = Some(100);
            tick_mobs(&mut world, &mut players, &mut next);
            let d = &world.mobs[0];
            assert_eq!(d.hp, 0.0);
            assert_eq!(
                trace.xyz(),
                [d.x, d.y, d.z],
                "lethal crystal position, seed={seed}"
            );
            assert_eq!(
                trace.xyz(),
                [d.vx, d.vy, d.vz],
                "lethal crystal motion, seed={seed}"
            );
            assert_eq!(trace.float(), d.yaw, "lethal crystal yaw, seed={seed}");
            assert!(!rx.try_iter().any(|cmd| matches!(cmd,WriterCmd::Send(wp)
                if matches!(ServerPacket::decode(wp.id,&wp.payload),Ok(ServerPacket::Effect{effect_id:1018,..})))));
            crystal_kills += 1;
        }
        let x0 = world.mobs[0].x.floor() as i32;
        let z0 = world.mobs[0].z.floor() as i32;
        let mut sounds = 0;
        for tick in 1..=200 {
            tick_mobs(&mut world, &mut players, &mut next);
            let mut particles = Vec::new();
            for cmd in rx.try_iter() {
                let WriterCmd::Send(wp) = cmd else {
                    continue;
                };
                match ServerPacket::decode(wp.id, &wp.payload) {
                    Ok(ServerPacket::Effect {
                        effect_id: 1018,
                        disable_relative_volume: true,
                        ..
                    }) => sounds += 1,
                    Ok(ServerPacket::Particles {
                        particle_id,
                        x,
                        y,
                        z,
                        ..
                    }) => particles.push((particle_id, x, y, z)),
                    _ => {}
                }
            }
            let expected_y = trace.double();
            let expected_yaw = trace.float();
            assert_eq!(
                trace.boolean(),
                world.mobs.is_empty(),
                "seed={seed} tick={tick} despawn"
            );
            if let Some(m) = world.mobs.first() {
                assert_eq!(
                    (expected_y, expected_yaw),
                    (m.y, m.yaw),
                    "seed={seed} tick={tick} pose"
                );
            }
            assert_eq!(trace.int(), sounds, "seed={seed} tick={tick} sound");
            assert_eq!(
                trace.int(),
                world.xp_orbs.len() as i32,
                "seed={seed} tick={tick} orb count"
            );
            for orb in world.xp_orbs.drain(..) {
                assert_eq!(
                    trace.int(),
                    i32::from(orb.value),
                    "seed={seed} tick={tick} XP"
                );
                assert_eq!(
                    trace.xyz(),
                    [orb.x, orb.y, orb.z],
                    "seed={seed} tick={tick} orb location"
                );
                orb_count += 1;
            }
            assert_eq!(
                trace.int(),
                particles.len() as i32,
                "seed={seed} tick={tick} particles"
            );
            for actual in particles {
                assert_eq!(
                    (trace.int(), trace.float(), trace.float(), trace.float()),
                    actual,
                    "seed={seed} tick={tick} particle"
                );
                effects += 1;
            }
        }
        for y in 63..=96 {
            for x in x0 - 4..=x0 + 4 {
                for z in z0 - 4..=z0 + 4 {
                    let pos = BlockPos::new(x, y, z);
                    assert_eq!(
                        trace.int() as u16,
                        world.get_block(pos),
                        "seed={seed} portal block={pos:?}"
                    );
                    blocks += 1;
                }
            }
        }
    }
    let mut tail = [0u8];
    assert_eq!(trace.0.read(&mut tail).unwrap(), 0);
    println!(
        "death_seeds={count} ticks={} lethal_crystal_steps={crystal_kills} xp_orbs={orb_count} particles={effects} portal_states={blocks}",
        count * 200
    );
}
