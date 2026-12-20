//! Small World.setBlockState(..., 2) sequences measured in the 1.8.9 JAR.
use super::*;

const LOADED: [i32; 4] = [-16, -16, 47, 47];

#[test]
fn canopy_light_changes_after_each_leaf_and_brown_mushroom() {
    let g = OverworldGenerator::new(1);
    let mut patch = Patch::empty(&g);
    patch.loaded = LOADED;
    let index = (65 << 10) | (20 << 5) | 20;
    patch.set(20, 64, 20, GRASS);
    patch.set(20, 68, 20, OAK_LEAVES);
    assert!(!patch.mushroom_can_stay(20, 65, 20, GRASS));
    assert_eq!(patch.sky_history.lateral.get().unwrap().read(index), 14);
    patch.set(20, 69, 20, OAK_LEAVES);
    assert!(patch.mushroom_can_stay(20, 65, 20, GRASS));
    assert_eq!(patch.sky_history.lateral.get().unwrap().read(index), 10);
    patch.set(20, 65, 20, BROWN_MUSHROOM);
    assert_eq!(patch.sky_history.lateral.get().unwrap().read(index), 14);
}

#[test]
fn preceding_window_replays_its_canopy_in_the_shared_chunk() {
    let g = OverworldGenerator::new(1);
    let mut earlier = Patch::empty(&g);
    earlier.loaded = LOADED;
    earlier.set(20, 64, 20, GRASS);
    earlier.set(20, 68, 20, OAK_LEAVES);
    let plan = earlier.finish(WorldGenRng::new(0));
    let mut input = Patch::empty(&g).input;
    // The southeast column of the preceding window is now the northwest one.
    plan.apply(&mut Arc::get_mut(&mut input[0]).unwrap().chunk, 3);
    let mut patch = Patch::new(&g, input);
    patch.loaded = LOADED;
    patch.sky_history.previous[0] = plan.light_edits;
    assert!(!patch.mushroom_can_stay(4, 65, 4, GRASS));
    let index = (65 << 10) | (4 << 5) | 4;
    assert_eq!(patch.sky_history.lateral.get().unwrap().read(index), 14);
}

#[test]
fn disconnected_spring_does_not_activate_raw_cave_lava() {
    let g = OverworldGenerator::new(1);
    let mut input = Patch::empty(&g).input;
    let col = &mut Arc::get_mut(&mut input[0]).unwrap().chunk;
    for x in 0..16 {
        for z in 0..16 {
            for y in 6..15 {
                let gap = (3..=13).contains(&x) && x != 7 && z == 8 && y == 11;
                let state = match (gap, x) {
                    (true, 10) => LAVA,
                    (true, _) => AIR,
                    _ => STONE,
                };
                col.set_block(x, y, z, state);
            }
        }
    }
    let mut patch = Patch::new(&g, input);
    patch.loaded = LOADED;
    assert!(patch.mushroom_can_stay(12, 11, 8, STONE));
    patch.set(5, 11, 8, FLOWING_LAVA);
    assert!(patch.mushroom_can_stay(12, 11, 8, STONE));
    patch.set(12, 11, 8, RED_MUSHROOM);
    patch.check_mushroom_neighbor(12, 11, 8);
    assert_eq!(patch.get(12, 11, 8), RED_MUSHROOM);
    patch.set(8, 11, 8, FLOWING_LAVA);
    assert!(!patch.mushroom_can_stay(12, 11, 8, STONE));
    patch.check_mushroom_neighbor(12, 11, 8);
    assert_eq!(patch.get(12, 11, 8), AIR);
}

#[test]
fn isolated_columns_keep_vertical_light_only() {
    let g = OverworldGenerator::new(1);
    let mut patch = Patch::empty(&g);
    patch.set(20, 64, 20, GRASS);
    patch.set(20, 68, 20, OAK_LEAVES);
    assert!(patch.mushroom_can_stay(20, 65, 20, GRASS));
    patch.set(20, 69, 20, OAK_LEAVES);
    patch.set(20, 65, 20, BROWN_MUSHROOM);
    assert!(patch.mushroom_can_stay(20, 65, 20, GRASS));
    assert!(patch.sky_history.lateral.get().is_none());
}
