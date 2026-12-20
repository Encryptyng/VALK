//! Targets and flight destinations from tools/parity/StrongholdEyeOracle.java.
use super::*;
use valkyria_world::worldgen::{OverworldGenerator, OverworldWorldType};

fn world(seed: i64, kind: &str, features: bool, options: &str) -> ServerWorld {
    let provider = DefaultOverworldChunkProvider {
        seed,
        generator: OverworldGenerator::new_with_options(
            seed,
            OverworldWorldType::from_level_type(kind),
            options,
            features,
        ),
    };
    let config = IntegratedServerConfig {
        seed,
        superflat: false,
        ..Default::default()
    };
    let mut world = ServerWorld::new(config, Arc::new(provider), None);
    world.map_features = features;
    world
}

fn throw(world: &mut ServerWorld, [x, y, z]: [f64; 3]) -> [f64; 3] {
    let (mut player, _rx) = make_wave8_player(1, 10, "Explorer", 0, x, y, z);
    let eye = ItemStack::new(381, 4, 0);
    player.gamemode = 1;
    player.inventory[36] = Some(eye.clone());
    let mut players = HashMap::from([(1, player)]);
    let mut next = 500;
    handle_use_item_in_air(1, 36, &eye, world, &mut players, &mut next);
    assert_eq!(players[&1].inventory[36].as_ref().unwrap().count, 4);
    let p = world.projectiles.pop().expect("eye projectile");
    assert_eq!(p.kind, ProjectileKind::EyeOfEnder);
    [p.eye_target_x, p.eye_target_y, p.eye_target_z]
}

#[test]
fn eye_discovery_uses_the_portal_box_and_survives_column_unload() {
    let mut w = world(2026189, "default", true, "");
    let from = BlockPos::from_doubles(1206.75, 71.0, -247.5);
    let fallback = BlockPos::new(1224, 64, -248);
    let portal = BlockPos::new(1210, 33, -289);
    assert_eq!(w.nearest_stronghold_pos(from), fallback);
    // Java rounds the query down to BlockPos before comparing distances.
    assert_eq!(
        w.nearest_stronghold_pos(BlockPos::from_doubles(560.001, 65.0, 296.999)),
        fallback
    );
    w.get_or_generate_chunk(85, -24);
    assert_eq!(w.nearest_stronghold_pos(from), fallback);
    w.get_or_generate_chunk(84, -24);
    assert_eq!(w.nearest_stronghold_pos(from), portal);
    assert_eq!(
        throw(&mut w, [1222.0, 41.125, -289.0]),
        [1210.0, 33.0, -289.0]
    );
    assert_eq!(
        throw(&mut w, [1222.000001, 41.125, -289.0]),
        [1210.0000009536743, 49.125, -289.0]
    );
    w.unload_distant_chunks(&HashMap::new());
    assert!(!w.chunks.contains_key(&(84, -24)));
    assert_eq!(
        w.nearest_stronghold_pos(BlockPos::new(-80, 128, 835)),
        portal
    );
    let before = w.chunks.len();
    let direct = BlockPos::from_doubles(-111.999, 44.125, 847.999);
    assert_eq!(
        w.nearest_stronghold_pos(direct),
        BlockPos::new(-95, 33, 858)
    );
    assert_eq!(w.chunks.len(), before, "lookup must not load terrain");
}

#[test]
fn eye_respects_the_provider_and_parallel_chunk_discovery() {
    let mut large = world(2026189, "largeBiomes", true, "");
    let from = BlockPos::from_doubles(-0.01, 74.9, -0.5);
    assert_eq!(
        large.nearest_stronghold_pos(from),
        BlockPos::new(-152, 64, 920)
    );
    large.pregenerate_chunks_parallel(0, &[(77, -25), (78, -25), (78, -26)]);
    assert_eq!(
        large.nearest_stronghold_pos(from),
        BlockPos::new(1048, 31, -268)
    );
    let mut high = world(2026189, "customized", true, r#"{"seaLevel":84}"#);
    high.get_or_generate_chunk(84, -24);
    assert_eq!(
        high.nearest_stronghold_pos(from),
        BlockPos::new(1210, 43, -289)
    );
}

#[test]
fn eye_compares_three_dimensions_and_uses_negative_block_coordinates() {
    let mut w = world(0, "default", true, "");
    for (x, z) in w.overworld_gen().stronghold_origins() {
        w.get_or_generate_chunk(x >> 4, z >> 4);
    }
    assert_eq!(
        w.nearest_stronghold_pos(BlockPos::from_doubles(479.375, 1.0, -90.625)),
        BlockPos::new(1066, 15, 484)
    );
    assert_eq!(
        w.nearest_stronghold_pos(BlockPos::from_doubles(479.375, 128.0, -90.625)),
        BlockPos::new(-108, 45, -667)
    );
}

#[test]
fn disabled_terrain_structures_still_allow_direct_eye_queries() {
    for (kind, features, options) in [
        ("default", false, ""),
        ("customized", true, r#"{"useStrongholds":false}"#),
    ] {
        let mut w = world(2026189, kind, features, options);
        w.get_or_generate_chunk(84, -24);
        assert!(w.stronghold_targets.is_empty());
        assert_eq!(throw(&mut w, [1236., 41.125, -248.]), [1224., 64., -248.]);
        assert_eq!(
            w.nearest_stronghold_pos(BlockPos::new(-112, 44, 847)),
            BlockPos::new(-95, 33, 858)
        );
    }
}

#[test]
#[ignore = "set STRUCTURE_ORACLE_DIR to the directory containing eye.txt from StrongholdEyeOracle.java"]
fn compare_stronghold_eye_queries() {
    let dir = std::env::var("STRUCTURE_ORACLE_DIR").unwrap();
    let cases = std::fs::read_to_string(format!("{dir}/eye.txt")).unwrap();
    let (mut worlds, mut queries, mut chunks) = (0, 0, 0);
    for one in cases.split("world ").skip(1) {
        let mut lines = one.lines();
        let header = lines.next().unwrap();
        let mut h = header.split_whitespace();
        let seed = h.next().unwrap().parse::<i64>().unwrap();
        let kind = h.next().unwrap();
        let features = h.next().unwrap() == "true";
        let options = h.next().unwrap();
        let mut w = world(
            seed,
            kind,
            features,
            if options == "-" { "" } else { options },
        );
        worlds += 1;
        for line in lines {
            let mut fields = line.split_whitespace();
            match fields.next().unwrap() {
                "g" => {
                    let (x, z) = (
                        fields.next().unwrap().parse().unwrap(),
                        fields.next().unwrap().parse().unwrap(),
                    );
                    w.get_or_generate_chunk(x, z);
                    chunks += 1;
                }
                "q" => {
                    let input =
                        std::array::from_fn(|_| fields.next().unwrap().parse::<f64>().unwrap());
                    let [x, y, z] =
                        std::array::from_fn(|_| fields.next().unwrap().parse::<i32>().unwrap());
                    let expected =
                        std::array::from_fn(|_| fields.next().unwrap().parse::<f64>().unwrap());
                    let [px, py, pz] = input;
                    assert_eq!(
                        w.nearest_stronghold_pos(BlockPos::from_doubles(px, py, pz)),
                        BlockPos::new(x, y, z),
                        "{header}: {line}"
                    );
                    assert_eq!(
                        throw(&mut w, input),
                        expected,
                        "moveTowards {header}: {line}"
                    );
                    queries += 1;
                }
                _ => panic!("invalid fixture {line}"),
            }
        }
    }
    assert_eq!(queries, worlds * 15);
    assert!(worlds > 0);
    println!("worlds={worlds} queries={queries} chunks={chunks}");
}
