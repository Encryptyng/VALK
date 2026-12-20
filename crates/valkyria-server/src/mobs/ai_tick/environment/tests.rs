//! Server results from tools/parity/MobBreathingOracle.java. Position and
//! velocity stay fixed for these isolated onEntityUpdate traces. A separate
//! test below runs the regular mob tick loop on a dry bank and in water.
use super::*;

const JAVA: &str = include_str!("reference.txt");

fn world() -> ServerWorld {
    ServerWorld::new(
        IntegratedServerConfig {
            superflat: true,
            difficulty: 2,
            ..Default::default()
        },
        std::sync::Arc::new(SuperflatChunkProvider),
        None,
    )
}

#[test]
fn wall_samples_use_java_visual_opacity_for_every_block_id() {
    let ids = JAVA
        .lines()
        .next()
        .unwrap()
        .strip_prefix("opaque ")
        .unwrap();
    let solid: HashSet<u16> = ids.split_whitespace().map(|s| s.parse().unwrap()).collect();
    let mut w = world();
    let p = BlockPos::new(8, 64, 8);
    for id in 0..198 {
        w.set_block(p, id << 4);
        assert_eq!(
            is_entity_inside_opaque_block(&mut w, 0, [8.5, 64.0, 8.5], 0.9, 0.765),
            solid.contains(&id),
            "Block.isVisuallyOpaque({id})"
        );
    }
}

#[test]
fn head_probe_dimensions_match_java_floats() {
    let mut count = 0;
    for line in JAVA.lines().filter(|l| l.starts_with("size ")) {
        let v: Vec<_> = line.split_whitespace().collect();
        let kind: u8 = v[1].parse().unwrap();
        let variant: u8 = v[2].parse().unwrap();
        let child = variant != 0 && !matches!(kind, 51 | 55 | 62 | 68);
        let wither = kind == 51 && variant == 1;
        let elder = kind == 68 && variant == 1;
        let width = breathing_width(kind, child, variant.max(1), wither, elder);
        let eye = mob_eye_height_ex(kind, child, variant.max(1), wither, elder);
        assert_eq!(
            width.to_bits(),
            u32::from_str_radix(v[3], 16).unwrap(),
            "{line}"
        );
        let expected = f32::from_bits(u32::from_str_radix(v[4], 16).unwrap());
        assert_eq!(eye, f64::from(expected), "{line}");
        count += 1;
    }
    assert_eq!(count, 51);
}

#[test]
fn breathing_and_damage_match_java_ticks() {
    let mut count = 0;
    for line in JAVA.lines().filter(|l| l.starts_with("tick ")) {
        let v: Vec<_> = line.split_whitespace().collect();
        let kind = v[1].parse().unwrap();
        let position = |i: usize| v[i].parse::<f64>().unwrap();
        let coordinate = |i: usize| v[i].parse::<i32>().unwrap();
        let block = BlockPos::new(coordinate(6), coordinate(7), coordinate(8));
        let state = (v[9].parse::<u16>().unwrap() << 4) | v[10].parse::<u16>().unwrap();
        let ticks = coordinate(11);
        let mut w = world();
        let mut players = Players::new();
        let mut next = 2000;
        spawn_server_mob_in_dim(
            kind,
            0,
            position(2),
            position(3),
            position(4),
            &mut w,
            &players,
            &mut next,
        )
        .unwrap();
        w.mobs[0].air_ticks = v[5].parse().unwrap();
        w.set_block(block, state);
        for _ in 0..ticks {
            let mut active = std::mem::take(&mut w.mobs);
            let mob = &mut active[0];
            let mut pending = Pending::default();
            status::tick_timers_and_idle(&mut w, &mut players, mob, &[]);
            tick_breathing(
                &mut w,
                &mut players,
                mob,
                &mut pending,
                false,
                1,
                false,
                false,
            );
            pending.finish(active, &mut w, &mut players, &mut next);
        }
        assert_eq!(w.mobs[0].air_ticks, v[12].parse::<i16>().unwrap(), "{line}");
        assert_eq!(w.mobs[0].hp, v[13].parse::<f32>().unwrap(), "{line}");
        count += 1;
    }
    assert_eq!(count, 78);
}

#[test]
fn squid_dries_on_tick_320_then_every_20_and_refills_immediately() {
    let mut w = world();
    let mut players = Players::new();
    let mut next = 2000;
    let id = spawn_server_mob_in_dim(94, 0, 8.5, 4.0, 8.5, &mut w, &players, &mut next).unwrap();
    w.mobs[0].persistent = true;
    for tick in 1..=340 {
        w.world_age += 1;
        tick_mobs(&mut w, &mut players, &mut next);
        let (air, hp) = match tick {
            1..=319 => (300 - tick, 10.0),
            320..=339 => (320 - tick, 8.0),
            _ => (0, 6.0),
        };
        assert_eq!(
            (w.mobs[0].air_ticks, w.mobs[0].hp),
            (air, hp),
            "tick {tick}"
        );
    }

    w.set_block(BlockPos::new(8, 4, 8), block_states::WATER);
    tick_mobs(&mut w, &mut players, &mut next);
    assert_eq!(w.mobs[0].air_ticks, 300);

    w.set_block(BlockPos::new(8, 4, 8), block_states::AIR);
    w.mobs[0].hurt_ticks = 0;
    w.mobs[0].air_ticks = -19;
    w.mob_extra.get_mut(&id).unwrap().absorption_amount = 2.0;
    tick_mobs(&mut w, &mut players, &mut next);
    assert_eq!(w.mobs[0].air_ticks, 0);
    assert_eq!(w.mobs[0].hp, 6.0);
    assert_eq!(w.mob_extra[&id].absorption_amount, 0.0);
}

#[test]
fn respiration_uses_the_highest_level_across_all_equipment() {
    use valkyria_nbt::commands_and_loot::JavaRandom;
    use valkyria_nbt::{NbtCompound, NbtTag};

    let mut w = world();
    let mut players = Players::new();
    let mut next = 2000;
    let id = spawn_server_mob_in_dim(90, 0, 8.5, 64.0, 8.5, &mut w, &players, &mut next).unwrap();
    let mut pig = w.mobs.pop().unwrap();
    w.set_block(BlockPos::new(8, 64, 8), block_states::WATER);
    for (slot, level) in [(0, 3), (4, 1)] {
        let mut item = ItemStack::new(310, 1, 0);
        let mut tag = NbtCompound::new();
        let mut ench = NbtCompound::new();
        ench.set_short("id", 5);
        ench.set_short("lvl", level);
        tag.set_list("ench", vec![NbtTag::Compound(ench)]);
        item.nbt = Some(tag);
        w.mob_extra.get_mut(&id).unwrap().equipment[slot] = Some(item);
    }
    let mut expected = 300;
    let mut rng = JavaRandom::new(189);
    w.rng = JavaRandom::new(189);
    let mut pending = Pending::default();
    for _ in 0..100 {
        if rng.next_int(4) == 0 {
            expected -= 1;
        }
        tick_breathing(
            &mut w,
            &mut players,
            &mut pig,
            &mut pending,
            false,
            1,
            false,
            false,
        );
        assert_eq!(pig.air_ticks, expected);
    }
    assert!(pending.mob_env_damage.is_empty());
}

#[test]
fn submerged_riders_dismount_even_with_water_breathing_and_refill_above_water() {
    let mut w = world();
    let mut players = Players::new();
    let mut next = 2000;
    let id = spawn_server_mob_in_dim(90, 0, 8.5, 64.0, 8.5, &mut w, &players, &mut next).unwrap();
    let mut pig = w.mobs.pop().unwrap();
    pig.air_ticks = 42;
    w.mob_extra.get_mut(&id).unwrap().riding_mob_id = Some(12);
    let mut pending = Pending::default();
    w.set_block(BlockPos::new(8, 64, 8), block_states::WATER);
    tick_breathing(
        &mut w,
        &mut players,
        &mut pig,
        &mut pending,
        true,
        1,
        false,
        false,
    );
    assert_eq!(pig.air_ticks, 42);
    assert_eq!(w.mob_extra[&id].riding_mob_id, None);
    pig.y = 256.0;
    tick_breathing(
        &mut w,
        &mut players,
        &mut pig,
        &mut pending,
        false,
        1,
        false,
        false,
    );
    assert_eq!(pig.air_ticks, 300);
    assert!(pending.mob_env_damage.is_empty());
}
