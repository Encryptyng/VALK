use crate::living_state::{ExtendedEntityMap, MetadataEntry, MetadataValue};
use crate::{EntityKind, EntityStore, raycast_entities, raycast_entities_with_riding_candidates};
use std::io::{BufReader, Read};

fn pick(store: &EntityStore, eye: [f64; 3]) -> Option<i32> {
    raycast_entities(eye, [0.0, -1.0, 0.0], 6.0, 6.0, store, 1).map(|h| h.entity_id)
}

#[test]
fn dragon_parts_have_adjacent_ids_and_keep_parent_noncollidable() {
    let mut store = EntityStore::new();
    store.spawn_mob(200, 63, 0, 80 * 32, 0, 0, 0, 0, 0, 0, 0);
    store.tick_all();
    let dragon = store.get(200).unwrap();
    assert_eq!(store.len(), 1);
    assert!(!dragon.can_be_collided_with());
    assert!(dragon.is_raycast_candidate());
    let boxes = *dragon.dragon_part_boxes().unwrap();
    for (i, b) in boxes.iter().enumerate() {
        let eye = [
            (b.min_x + b.max_x) * 0.5,
            b.max_y + 2.0,
            (b.min_z + b.max_z) * 0.5,
        ];
        let id = 201 + i as i32;
        assert_eq!(pick(&store, eye), Some(id));
        let with_grid = raycast_entities_with_riding_candidates(
            eye,
            [0.0, -1.0, 0.0],
            6.0,
            6.0,
            &store,
            &[0],
            1,
            None,
        );
        assert_eq!(with_grid.unwrap().entity_id, id);
        assert!(raycast_entities(eye, [0.0, -1.0, 0.0], 6.0, 1.8, &store, 1).is_none());
    }
    assert_eq!(pick(&store, [5.0, 86.0, 6.0]), None);
    let eye = [0.0, 85.0, -5.5];
    // Never direct a part attack at an unrelated real entity whose ID
    // happens to overlap a non-standard server's part ID range.
    store.spawn_mob(201, 92, 6400, 2560, 6400, 0, 0, 0, 0, 0, 0);
    assert_eq!(pick(&store, eye), None);
    store.destroy_entities(&[201]);
    assert_eq!(pick(&store, eye), Some(201));
    store.get_mut(200).unwrap().is_dead = true;
    assert_eq!(pick(&store, eye), None);
    store.destroy_entities(&[200]);
    assert_eq!(pick(&store, eye), None);
    store.spawn_mob(i32::MAX - 6, 63, 0, 80 * 32, 0, 0, 0, 0, 0, 0, 0);
    assert_eq!(pick(&store, [-4.5, 87.0, 0.0]), None);
}

struct Trace(BufReader<std::fs::File>);
impl Trace {
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut bytes = [0; N];
        self.0.read_exact(&mut bytes).unwrap();
        bytes
    }
    fn byte(&mut self) -> i8 {
        self.bytes::<1>()[0] as i8
    }
    fn int(&mut self) -> i32 {
        i32::from_be_bytes(self.bytes())
    }
    fn xyz(&mut self) -> [f64; 3] {
        std::array::from_fn(|_| f64::from_be_bytes(self.bytes()))
    }
}

#[test]
#[ignore = "uses DRAGON_PICKING_ORACLE from tools/parity/DragonPickingOracle.java"]
fn dragon_client_java_replay() {
    let path = std::env::var("DRAGON_PICKING_ORACLE").unwrap();
    let mut trace = Trace(BufReader::new(std::fs::File::open(path).unwrap()));
    let (seeds, ticks) = (trace.int(), trace.int());
    let (mut samples, mut hits, mut no_ai) = (0, 0, 0);
    for _ in 0..seeds {
        let seed = i64::from_be_bytes(trace.bytes());
        let mut store = EntityStore::new();
        let yaw_pos = [trace.int(), trace.int(), trace.int()];
        let yaw = trace.byte();
        let eid = 187;
        store.spawn_mob(
            eid, 63, yaw_pos[0], yaw_pos[1], yaw_pos[2], yaw, 0, yaw, 0, 0, 0,
        );
        let mut metadata = ExtendedEntityMap::default();
        metadata.register_entity(eid, EntityKind::Mob(63));
        let mut was_disabled = false;
        for tick in 0..ticks {
            let disabled = trace.byte() != 0;
            if disabled != was_disabled {
                metadata.apply_metadata(
                    eid,
                    &[MetadataEntry::new(
                        15,
                        MetadataValue::Byte(i8::from(disabled)),
                    )],
                );
                metadata.sync_to_entity_store(&mut store);
                was_disabled = disabled;
            }
            if disabled {
                no_ai += 1;
            }
            let mode = trace.byte();
            match mode {
                0 => {}
                1 => assert!(store.apply_look(eid, trace.byte(), 0, false)),
                2 => assert!(store.apply_rel_move(
                    eid,
                    trace.byte(),
                    trace.byte(),
                    trace.byte(),
                    false
                )),
                3 => assert!(store.apply_look_move(
                    eid,
                    trace.byte(),
                    trace.byte(),
                    trace.byte(),
                    trace.byte(),
                    0,
                    false
                )),
                4 => assert!(store.apply_teleport(
                    eid,
                    trace.int(),
                    trace.int(),
                    trace.int(),
                    trace.byte(),
                    0,
                    false
                )),
                _ => panic!("invalid movement mode {mode}"),
            }
            store.tick_all();
            let d = store.get(eid).unwrap();
            assert_eq!(
                trace.xyz(),
                [d.x, d.y, d.z],
                "position seed={seed} tick={tick} mode={mode}"
            );
            assert_eq!(
                f32::from_be_bytes(trace.bytes()),
                d.yaw,
                "yaw seed={seed} tick={tick} mode={mode}"
            );
            for (i, b) in d.dragon_part_boxes().unwrap().iter().enumerate() {
                assert_eq!(
                    trace.xyz(),
                    [b.min_x, b.min_y, b.min_z],
                    "min seed={seed} tick={tick} part={i}"
                );
                assert_eq!(
                    trace.xyz(),
                    [b.max_x, b.max_y, b.max_z],
                    "max seed={seed} tick={tick} part={i}"
                );
                samples += 1;
            }
            let eye = trace.xyz();
            let index = trace.int();
            let expected = (index >= 0).then_some(eid + index + 1);
            let actual = pick(&store, eye);
            assert_eq!(expected, actual, "pick seed={seed} tick={tick} eye={eye:?}");
            if actual.is_some() {
                hits += 1;
            }
        }
    }
    assert_eq!(trace.0.read(&mut [0u8]).unwrap(), 0);
    println!(
        "seeds={seeds} ticks={} no_ai_ticks={no_ai} part_boxes={samples} cursor_hits={hits} misses={}",
        seeds * ticks,
        seeds * ticks - hits
    );
}
