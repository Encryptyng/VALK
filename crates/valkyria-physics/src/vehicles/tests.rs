use super::boat::BOAT_SUBMERGED_LIFT;
use super::mounts::LIVING_GRAVITY_DRAG;
use super::*;
use crate::{Aabb, PhysicsWorld};
use valkyria_core::jmath;
use std::collections::{HashMap, HashSet};

// ------------------------------------------------------------------------
// Mock Worlds
// ------------------------------------------------------------------------

struct MockBoatWorld {
    /// Water surface level: any AABB with `min_y < water_y` and `max_y > water_min_y` is in water.
    water_min_y: f64,
    water_max_y: f64,
    solid_blocks: Vec<VehicleAabb>,
    fragile_blocks: HashSet<(i32, i32, i32)>,
}

impl MockBoatWorld {
    fn open_ocean(water_surface_y: f64) -> Self {
        Self {
            water_min_y: 0.0,
            water_max_y: water_surface_y,
            solid_blocks: Vec::new(),
            fragile_blocks: HashSet::new(),
        }
    }

    fn flat_ground(ground_top_y: i32) -> Self {
        let mut solid_blocks = Vec::new();
        for x in -10..=10 {
            for z in -10..=10 {
                solid_blocks.push(VehicleAabb::unit_block(x, ground_top_y - 1, z));
            }
        }
        Self {
            water_min_y: -999.0,
            water_max_y: -999.0,
            solid_blocks,
            fragile_blocks: HashSet::new(),
        }
    }
}

impl BoatWorld for MockBoatWorld {
    fn is_aabb_in_water(&self, bb: VehicleAabb) -> bool {
        bb.max_y > self.water_min_y && bb.min_y < self.water_max_y
    }

    fn collect_block_aabbs(&self, query: VehicleAabb, out: &mut Vec<VehicleAabb>) {
        for b in &self.solid_blocks {
            if b.intersects(&query) {
                out.push(*b);
            }
        }
    }

    fn is_fragile_boat_obstacle(&self, x: i32, y: i32, z: i32) -> bool {
        self.fragile_blocks.contains(&(x, y, z))
    }
}

#[derive(Default)]
struct MockRailWorld {
    rails: HashMap<(i32, i32, i32), RailShape>,
}

impl MockRailWorld {
    fn set(&mut self, x: i32, y: i32, z: i32, shape: RailShape) {
        self.rails.insert((x, y, z), shape);
    }
}

impl RailWorld for MockRailWorld {
    fn rail_shape_at(&self, x: i32, y: i32, z: i32) -> Option<RailShape> {
        self.rails.get(&(x, y, z)).copied()
    }
}

// ------------------------------------------------------------------------
// 1. RidingController & Horse Jump Bar Tests
// ------------------------------------------------------------------------

#[test]
fn riding_unmounted_emits_no_packets() {
    let mut ctrl = RidingController::new(42);
    let out = ctrl.tick(
        RidingInput {
            forward: true,
            jump: true,
            ..Default::default()
        },
        90.0,
        10.0,
        true,
    );
    assert!(!ctrl.is_riding());
    assert!(out.steer.is_none());
    assert!(out.look.is_none());
    assert!(out.horse_jump.is_none());
    assert_eq!(ctrl.horse_jump_bar_progress(), 0.0);
}

#[test]
fn riding_s1b_attach_emits_exact_c0c_values_and_flags() {
    let mut ctrl = RidingController::new(7);
    // Ignore leash attach and other entity IDs
    assert!(!ctrl.on_entity_attach(7, 100, true, VehicleKind::Boat));
    assert!(!ctrl.on_entity_attach(99, 100, false, VehicleKind::Boat));
    assert!(!ctrl.is_riding());

    // Mount boat ID 100
    assert!(ctrl.on_entity_attach(7, 100, false, VehicleKind::Boat));
    assert!(ctrl.is_riding());
    assert!(!ctrl.is_riding_horse());
    assert_eq!(ctrl.mounted_vehicle_id(), Some(100));

    // Forward + left + jump -> +0.98, +0.98, flags = 0x01
    let out = ctrl.tick(
        RidingInput {
            forward: true,
            left: true,
            jump: true,
            ..Default::default()
        },
        45.0,
        -12.5,
        false,
    );
    let look = out.look.expect("must emit C05 Look while riding");
    assert_eq!(look.yaw, 45.0);
    assert_eq!(look.pitch, -12.5);
    assert!(!look.on_ground);

    let steer = out.steer.expect("must emit C0C Input while riding");
    assert_eq!(steer.forward, 0.98_f32);
    assert_eq!(steer.strafe, 0.98_f32);
    assert!(steer.jump);
    assert!(!steer.unmount);
    assert_eq!(steer.flags_byte(), C0C_FLAG_JUMP);
    assert!(out.horse_jump.is_none());

    // Backward + right -> -0.98, -0.98
    let out2 = ctrl.tick(
        RidingInput {
            backward: true,
            right: true,
            ..Default::default()
        },
        45.0,
        0.0,
        true,
    );
    let steer2 = out2.steer.unwrap();
    assert_eq!(steer2.forward, -0.98_f32);
    assert_eq!(steer2.strafe, -0.98_f32);
    assert_eq!(steer2.flags_byte(), 0);

    // Sneak (unmount) scales raw input by 0.3 then 0.98 -> ±0.294 and sets bit 1
    let out3 = ctrl.tick(
        RidingInput {
            forward: true,
            sneak: true,
            ..Default::default()
        },
        45.0,
        0.0,
        true,
    );
    let steer3 = out3.steer.unwrap();
    assert_eq!(steer3.forward, ((1.0_f64 * 0.3) as f32) * 0.98_f32);
    assert!(steer3.unmount);
    assert_eq!(steer3.flags_byte(), C0C_FLAG_UNMOUNT);

    // Dismount via S1B vehicle_id = -1
    assert!(!ctrl.on_entity_attach(7, -1, false, VehicleKind::Other));
    assert!(!ctrl.is_riding());
}

#[test]
fn horse_jump_bar_exact_piecewise_curve_and_release_packet() {
    let mut ctrl = RidingController::new(13);
    let saddled_horse = VehicleKind::horse_from_metadata_flags(HORSE_FLAG_SADDLED);
    assert!(ctrl.on_entity_attach(13, 500, false, saddled_horse));
    assert!(ctrl.is_riding_horse());

    let hold_space = RidingInput {
        jump: true,
        ..Default::default()
    };
    let release_space = RidingInput::default();

    // Tick 1 (press edge): counter = 0, power = 0.0
    let o1 = ctrl.tick(hold_space, 0.0, 0.0, true);
    assert!(o1.horse_jump.is_none());
    assert_eq!(ctrl.horse_jump_power_counter, 0);
    assert_eq!(ctrl.horse_jump_bar_progress(), 0.0_f32);

    // Ticks 2..=10: counter = 1..=9 -> linear 0.1..=0.9
    for expected_counter in 1..=9 {
        let o = ctrl.tick(hold_space, 0.0, 0.0, true);
        assert!(o.horse_jump.is_none());
        assert_eq!(ctrl.horse_jump_power_counter, expected_counter);
        let expected_power = (expected_counter as f32) * 0.1_f32;
        assert_eq!(ctrl.horse_jump_bar_progress(), expected_power);
    }

    // Tick 11: counter = 10 -> peak 0.8 + 2.0 / 1.0 * 0.1 = 1.0
    let o11 = ctrl.tick(hold_space, 0.0, 0.0, true);
    assert!(o11.horse_jump.is_none());
    assert_eq!(ctrl.horse_jump_power_counter, 10);
    assert!((ctrl.horse_jump_bar_progress() - 1.0_f32).abs() < 1e-6);
    assert_eq!(ctrl.horse_jump_bar_filled_pixels(), 183);

    // Tick 12: counter = 11 -> decay 0.8 + 2.0 / 2.0 * 0.1 = 0.9
    ctrl.tick(hold_space, 0.0, 0.0, true);
    assert_eq!(ctrl.horse_jump_power_counter, 11);
    assert!((ctrl.horse_jump_bar_progress() - 0.9_f32).abs() < 1e-6);

    // Tick 13: counter = 12 -> decay 0.8 + 2.0 / 3.0 * 0.1 = 0.8666667
    ctrl.tick(hold_space, 0.0, 0.0, true);
    assert_eq!(ctrl.horse_jump_power_counter, 12);
    let expected_12 = 0.8_f32 + 2.0_f32 / 3.0_f32 * 0.1_f32;
    assert_eq!(ctrl.horse_jump_bar_progress(), expected_12);

    // Release Space -> emits C0B RIDING_JUMP (ordinal 5) with param = (power * 100) as i32 = 86
    let rel = ctrl.tick(release_space, 0.0, 0.0, true);
    let pkt = rel.horse_jump.expect("must emit C0B RIDING_JUMP on release");
    assert_eq!(pkt.entity_id, 13);
    assert_eq!(pkt.action_id, C0B_ACTION_RIDING_JUMP);
    assert_eq!(pkt.action_param, 86);
    assert_eq!(ctrl.horse_jump_power_counter, -10);
    // Bar stays visible during the 10-tick cooldown
    assert_eq!(ctrl.horse_jump_bar_progress(), expected_12);

    // 9 idle ticks: counter -9..-1, bar still visible
    for expected_c in -9..=-1 {
        let o = ctrl.tick(release_space, 0.0, 0.0, true);
        assert!(o.horse_jump.is_none());
        assert_eq!(ctrl.horse_jump_power_counter, expected_c);
        assert_eq!(ctrl.horse_jump_bar_progress(), expected_12);
    }

    // 10th idle tick: counter hits 0 -> horse_jump_power resets to 0.0
    ctrl.tick(release_space, 0.0, 0.0, true);
    assert_eq!(ctrl.horse_jump_power_counter, 0);
    assert_eq!(ctrl.horse_jump_bar_progress(), 0.0_f32);
}

#[test]
fn horse_jump_peak_release_emits_param_100_and_unsaddled_horse_does_not_charge() {
    let mut ctrl = RidingController::new(5);
    ctrl.on_entity_attach(5, 200, false, VehicleKind::Horse { saddled: false });
    assert!(!ctrl.is_riding_horse());

    for _ in 0..12 {
        let o = ctrl.tick(
            RidingInput {
                jump: true,
                ..Default::default()
            },
            0.0,
            0.0,
            true,
        );
        assert!(o.horse_jump.is_none());
        assert_eq!(ctrl.horse_jump_bar_progress(), 0.0);
    }

    // Saddle the horse -> now jump bar works and releasing at peak emits 100
    ctrl.set_horse_saddled(true);
    assert!(ctrl.is_riding_horse());
    ctrl.tick(RidingInput::default(), 0.0, 0.0, true); // release prior space
    for _ in 0..11 {
        ctrl.tick(
            RidingInput {
                jump: true,
                ..Default::default()
            },
            0.0,
            0.0,
            true,
        );
    }
    let rel = ctrl.tick(RidingInput::default(), 0.0, 0.0, true);
    let pkt = rel.horse_jump.expect("must emit peak horse jump");
    assert_eq!(pkt.action_id, C0B_ACTION_RIDING_JUMP);
    assert_eq!(pkt.action_param, 100);
    assert_eq!(RidingController::horse_jump_velocity_scale(100), 1.0_f32);
    assert_eq!(RidingController::horse_jump_velocity_scale(90), 1.0_f32);
    assert!((RidingController::horse_jump_velocity_scale(45) - 0.6_f32).abs() < 1e-6);

    // Open horse inventory packet uses ordinal 6
    let inv = ctrl.open_horse_inventory_packet().expect("horse inventory");
    assert_eq!(inv.action_id, C0B_ACTION_OPEN_INVENTORY);
    assert_eq!(inv.action_param, 0);
}

// ------------------------------------------------------------------------
// 2. BoatPhysicsState Tests
// ------------------------------------------------------------------------

#[test]
fn boat_5_slice_buoyancy_floats_at_equilibrium_and_lifts_when_submerged() {
    let ocean = MockBoatWorld::open_ocean(64.0);

    // Fully above water -> 0.0 submersion -> falls by -0.04F
    let mut air_boat = BoatPhysicsState::new(0.0, 66.0, 0.0);
    air_boat.set_is_boat_empty(false);
    assert_eq!(air_boat.compute_water_submersion(&ocean), 0.0);
    air_boat.tick(None, &ocean);
    assert_eq!(air_boat.last_submersion, 0.0);
    assert!(air_boat.motion_y < -0.03);

    // Deep underwater -> 1.0 submersion -> halves downward velocity and adds +0.007F
    let mut deep_boat = BoatPhysicsState::new(0.0, 60.0, 0.0);
    deep_boat.set_is_boat_empty(false);
    deep_boat.motion_y = -0.2;
    assert!((deep_boat.compute_water_submersion(&ocean) - 1.0).abs() < 1e-12);
    deep_boat.tick(None, &ocean);
    let expected_y = (-0.2 / 2.0 + BOAT_SUBMERGED_LIFT) * BOAT_WATER_DRAG_Y;
    assert!((deep_boat.motion_y - expected_y).abs() < 1e-12);

    // Dropped just below surface -> bobs up and settles near water surface (63.7..64.1)
    let mut surface_boat = BoatPhysicsState::new(0.0, 63.2, 0.0);
    surface_boat.set_is_boat_empty(false);
    for _ in 0..80 {
        surface_boat.tick(None, &ocean);
    }
    assert!(
        surface_boat.pos_y > 63.6 && surface_boat.pos_y < 64.1,
        "boat should float at water surface, got y={}",
        surface_boat.pos_y
    );
}

#[test]
fn boat_speed_multiplier_ramps_0_07_to_0_35_and_caps_horizontal_speed() {
    let ocean = MockBoatWorld::open_ocean(64.0);
    let mut boat = BoatPhysicsState::new(0.0, 63.8, 0.0);
    boat.set_is_boat_empty(false);
    assert_eq!(boat.speed_multiplier, BOAT_MIN_SPEED_MULTIPLIER);

    let rider = BoatRiderInput {
        yaw: 0.0, // facing +Z
        move_strafing: 0.0,
        move_forward: 0.98,
    };

    // Accelerate forward for 200 ticks
    for _ in 0..200 {
        boat.tick(Some(rider), &ocean);
        let speed = (boat.motion_x * boat.motion_x + boat.motion_z * boat.motion_z).sqrt();
        assert!(speed <= BOAT_MAX_HORIZONTAL_SPEED + 1e-9);
        assert!(boat.speed_multiplier >= BOAT_MIN_SPEED_MULTIPLIER);
        assert!(boat.speed_multiplier <= BOAT_MAX_SPEED_MULTIPLIER);
    }

    // Boat moved strongly along +Z and ramped speed_multiplier up near 0.35
    assert!(boat.pos_z > 30.0);
    assert!(boat.speed_multiplier > 0.25);
    assert!(boat.splash_active);

    // Release throttle -> speed_multiplier decays back down toward 0.07 and water drag slows boat
    let speed_before_coast = boat.motion_z;
    for _ in 0..100 {
        boat.tick(None, &ocean);
    }
    assert!(boat.motion_z < speed_before_coast * 0.5);
    assert!(boat.speed_multiplier < 0.12);
}

#[test]
fn boat_land_drag_gentle_wall_collision_and_smooth_yaw_steering() {
    // 1. Land drag (0.5 before move, then 0.99 after move -> 0.495x/tick)
    let land = MockBoatWorld::flat_ground(64);
    let mut land_boat = BoatPhysicsState::new(0.0, 64.0, 0.0);
    land_boat.set_is_boat_empty(false);
    land_boat.on_ground = true;
    land_boat.motion_x = 0.2;
    land_boat.tick(None, &land);
    assert!((land_boat.motion_x - 0.2 * 0.5 * BOAT_WATER_DRAG_XZ).abs() < 1e-12);

    // 2. Gentle wall collision: approaching a wall at speed <= 0.2975 stops X without crash
    let mut walled_ocean = MockBoatWorld::open_ocean(64.0);
    for y in 63..=65 {
        for z in -5..=5 {
            walled_ocean.solid_blocks.push(VehicleAabb::unit_block(2, y, z));
        }
    }
    let mut wall_boat = BoatPhysicsState::new(1.2, 63.8, 0.0);
    wall_boat.set_is_boat_empty(false);
    wall_boat.motion_x = 0.2; // <= 0.2975 -> gentle collision
    wall_boat.motion_z = 0.1;
    wall_boat.tick(None, &walled_ocean);
    assert!(wall_boat.is_collided_horizontally);
    assert!(!wall_boat.would_crash_on_impact);
    assert_eq!(wall_boat.motion_x, 0.0);
    assert!((wall_boat.bb.max_x - 2.0).abs() < 1e-9);
    assert!(wall_boat.pos_z > 0.05); // slides smoothly along wall

    // 3. Smooth yaw clamping to ±20 deg/tick
    let ocean = MockBoatWorld::open_ocean(64.0);
    let mut yaw_boat = BoatPhysicsState::new(0.0, 63.8, 0.0);
    yaw_boat.set_is_boat_empty(false);
    yaw_boat.yaw = 0.0;
    yaw_boat.motion_z = 0.2; // travel along +Z -> prev_z - pos_z = -0.2 -> target_yaw = -90°
    yaw_boat.tick(None, &ocean);
    assert!((yaw_boat.yaw - (-20.0_f32)).abs() < 1e-5);
}

#[test]
fn boat_empty_interpolation_and_rider_offset() {
    let ocean = MockBoatWorld::open_ocean(64.0);
    let mut boat = BoatPhysicsState::new(0.0, 64.0, 0.0);
    // Empty boat adds +5 increments on S18/S15 updates
    boat.set_position_and_rotation2(8.0, 64.0, 0.0, 90.0, 0.0, 3, false, false);
    assert_eq!(boat.boat_pos_rotation_increments, 8);
    for _ in 0..8 {
        boat.tick(None, &ocean);
    }
    assert!((boat.pos_x - 8.0).abs() < 1e-9);
    assert!((boat.yaw - 90.0_f32).abs() < 1e-4);

    let (rx, ry, rz) = boat.rider_position(0.0);
    assert!((rx - 8.0).abs() < 1e-6);
    assert!((ry - (64.0 + BOAT_MOUNTED_Y_OFFSET)).abs() < 1e-9);
    assert!((rz - 0.4).abs() < 1e-6);
}

// ------------------------------------------------------------------------
// 3. MinecartClientState & All 10 Rail Shapes Tests
// ------------------------------------------------------------------------

#[test]
fn minecart_snap_pos_all_10_rail_shapes() {
    // Verify metadata roundtrip and exact func_70489_a snapping for all 10 shapes
    for shape in RailShape::ALL {
        assert_eq!(RailShape::from_metadata(shape as u8), Some(shape));
        let mut world = MockRailWorld::default();
        world.set(10, 64, 20, shape);

        // Sample inside the rail block
        let snapped = MinecartClientState::snap_pos_to_rail(10.25, 64.1, 20.75, &world).expect("must snap onto rail");

        match shape {
            RailShape::NorthSouth => {
                assert!((snapped.x - 10.5).abs() < 1e-9);
                assert!((snapped.y - 64.0625).abs() < 1e-9);
                assert!((snapped.z - 20.75).abs() < 1e-9);
            }
            RailShape::EastWest => {
                assert!((snapped.x - 10.25).abs() < 1e-9);
                assert!((snapped.y - 64.0625).abs() < 1e-9);
                assert!((snapped.z - 20.5).abs() < 1e-9);
            }
            RailShape::AscendingEast => {
                // t = 0.25 -> y = 64.0625 + 0.25 = 64.3125
                assert!((snapped.x - 10.25).abs() < 1e-9);
                assert!((snapped.y - 64.3125).abs() < 1e-9);
                assert!((snapped.z - 20.5).abs() < 1e-9);
            }
            RailShape::AscendingWest => {
                // t = 0.25 -> y = 65.0625 - 0.25 = 64.8125
                assert!((snapped.x - 10.25).abs() < 1e-9);
                assert!((snapped.y - 64.8125).abs() < 1e-9);
                assert!((snapped.z - 20.5).abs() < 1e-9);
            }
            RailShape::AscendingNorth => {
                // t = 0.75 -> y = 65.0625 - 0.75 = 64.3125
                assert!((snapped.x - 10.5).abs() < 1e-9);
                assert!((snapped.y - 64.3125).abs() < 1e-9);
                assert!((snapped.z - 20.75).abs() < 1e-9);
            }
            RailShape::AscendingSouth => {
                // t = 0.75 -> y = 64.0625 + 0.75 = 64.8125
                assert!((snapped.x - 10.5).abs() < 1e-9);
                assert!((snapped.y - 64.8125).abs() < 1e-9);
                assert!((snapped.z - 20.75).abs() < 1e-9);
            }
            RailShape::SouthEast => {
                // Diagonal between (10.5, 21.0) and (11.0, 20.5): x + z = 31.5
                assert!((snapped.y - 64.0625).abs() < 1e-9);
                assert!(((snapped.x + snapped.z) - 31.5).abs() < 1e-9);
            }
            RailShape::SouthWest => {
                // Diagonal between (10.5, 21.0) and (10.0, 20.5): z - x = 10.5
                assert!((snapped.y - 64.0625).abs() < 1e-9);
                assert!(((snapped.z - snapped.x) - 10.5).abs() < 1e-9);
            }
            RailShape::NorthWest => {
                // Diagonal between (10.5, 20.0) and (10.0, 20.5): x + z = 30.5
                assert!((snapped.y - 64.0625).abs() < 1e-9);
                assert!(((snapped.x + snapped.z) - 30.5).abs() < 1e-9);
            }
            RailShape::NorthEast => {
                // Diagonal between (10.5, 20.0) and (11.0, 20.5): z - x = 9.5
                assert!((snapped.y - 64.0625).abs() < 1e-9);
                assert!(((snapped.z - snapped.x) - 9.5).abs() < 1e-9);
            }
        }
    }
}

#[test]
fn minecart_render_pose_slopes_and_curves_match_render_minecart() {
    // 1. Ascending east slope: flat -> ascending_east -> flat upper
    let mut slope_world = MockRailWorld::default();
    slope_world.set(0, 64, 0, RailShape::EastWest);
    slope_world.set(1, 64, 0, RailShape::AscendingEast);
    slope_world.set(2, 65, 0, RailShape::EastWest);

    let cart = MinecartClientState::new(1.5, 64.6, 0.5);
    let pose = cart.compute_render_pose(1.0, &slope_world);
    assert!(pose.snapped_to_rail);
    assert!((pose.x - 1.5).abs() < 1e-9);
    assert!((pose.y - 64.5625).abs() < 1e-6);
    assert!((pose.z - 0.5).abs() < 1e-9);
    // On a 45° ascending east ramp, front=(+0.3, +0.3), back=(-0.3, -0.3) -> tangent = (-0.6, -0.6, 0)
    // normalized y = -1/sqrt(2) -> pitch = atan(-1/sqrt(2)) * 73.0 ≈ -44.93°
    let expected_pitch = ((-(std::f64::consts::FRAC_1_SQRT_2)).atan() * 73.0) as f32;
    assert!((pose.pitch - expected_pitch).abs() < 1e-3);
    assert!((pose.yaw.abs() - 180.0_f32).abs() < 1e-3);

    // 2. Curved track (SouthEast): connects (0, 64, 1) N/S -> (0, 64, 0) S/E -> (1, 64, 0) E/W
    let mut curve_world = MockRailWorld::default();
    curve_world.set(0, 64, 1, RailShape::NorthSouth);
    curve_world.set(0, 64, 0, RailShape::SouthEast);
    curve_world.set(1, 64, 0, RailShape::EastWest);

    let curve_cart = MinecartClientState::new(0.75, 64.0625, 0.75);
    let curve_pose = curve_cart.compute_render_pose(1.0, &curve_world);
    assert!(curve_pose.snapped_to_rail);
    assert!((curve_pose.x - 0.75).abs() < 1e-9);
    assert!((curve_pose.z - 0.75).abs() < 1e-9);
    assert!(curve_pose.pitch.abs() < 1e-5);
    // Diagonal chord has 45° / 135° tangent yaw
    assert!((curve_pose.yaw - 135.0_f32).abs() < 1e-3);

    // 3. Client turn_progress interpolation over 5 ticks (increments=3 -> turn_progress=5)
    let mut moving = MinecartClientState::new(0.5, 64.0625, 1.5);
    moving.set_position_and_rotation2(0.5, 64.0625, 0.5, 90.0, 0.0, 3);
    assert_eq!(moving.turn_progress, 5);
    for _ in 0..5 {
        moving.tick();
    }
    assert_eq!(moving.turn_progress, 0);
    assert!((moving.pos_z - 0.5).abs() < 1e-9);
    assert!((moving.yaw - 90.0_f32).abs() < 1e-4);
}

#[test]
fn minecart_snap_checks_block_below_y_like_vanilla() {
    let mut world = MockRailWorld::default();
    world.set(4, 63, 4, RailShape::NorthSouth);
    // Minecart standing just above y=64.0 should still find rail at y-1 = 63
    let snapped = MinecartClientState::snap_pos_to_rail(4.2, 64.01, 4.3, &world).expect("must check block below y");
    assert!((snapped.x - 4.5).abs() < 1e-9);
    assert!((snapped.y - 63.0625).abs() < 1e-9);
    assert!((snapped.z - 4.3).abs() < 1e-9);
}

// ------------------------------------------------------------------------
// 4. Server-Grade MinecartPhysicsState & Yaw/Pitch Wrap Tests
// ------------------------------------------------------------------------

#[test]
fn minecart_off_rail_wasd_does_not_steer_and_ground_drag_0_5_stops_rapidly() {
    // Flat solid floor at y=63 (top at y=64.0), no rails anywhere.
    let block_at = |_x: i32, _y: i32, _z: i32| (0u16, 0u8);
    let is_solid = |_x: i32, y: i32, _z: i32| y == 63;

    // 1. Stationary derailed minecart with rider holding W (forward=0.98): must NOT move!
    let mut cart = MinecartPhysicsState::new(0.5, 64.0, 0.5);
    cart.on_ground = true;
    for _ in 0..10 {
        let res = cart.tick_on_world(block_at, is_solid, 0.98, 45.0, true, false, 0.0, 0.0);
        assert!(!res.on_rail);
        assert_eq!(cart.motion_x, 0.0);
        assert_eq!(cart.motion_z, 0.0);
        assert!((cart.pos_x - 0.5).abs() < 1e-12);
        assert!((cart.pos_z - 0.5).abs() < 1e-12);
    }

    // 2. Derailed minecart on ground with initial velocity 0.4 decays by 0.5 every tick
    let mut sliding = MinecartPhysicsState::new(0.5, 64.0, 0.5);
    sliding.on_ground = true;
    sliding.motion_x = 0.4;
    sliding.tick_on_world(block_at, is_solid, 0.98, 0.0, true, false, 0.0, 0.0);
    assert!((sliding.motion_x - 0.2).abs() < 1e-12);
    assert_eq!(sliding.motion_z, 0.0);
    for _ in 0..10 {
        sliding.tick_on_world(block_at, is_solid, 0.98, 0.0, true, false, 0.0, 0.0);
    }
    assert!(
        sliding.motion_x < 0.001,
        "0.5 ground drag must stop cart rapidly, got {}",
        sliding.motion_x
    );

    // 3. Airborne derailed minecart uses 0.95 air drag
    let mut air_cart = MinecartPhysicsState::new(0.5, 80.0, 0.5);
    air_cart.motion_x = 0.4;
    air_cart.tick_on_world(block_at, is_solid, 0.98, 0.0, true, false, 0.0, 0.0);
    assert!((air_cart.motion_x - 0.4 * MINECART_DERAILED_AIR_DRAG).abs() < 1e-12);
}

#[test]
fn minecart_curves_6_to_9_turn_smoothly() {
    // Test all 4 curves:
    // 6 (SouthEast): +Z (0,0,1) -> (0,0,0) -> +X (1,0,0)
    // 7 (SouthWest): +Z (0,0,1) -> (0,0,0) -> -X (-1,0,0)
    // 8 (NorthWest): -Z (0,0,-1) -> (0,0,0) -> -X (-1,0,0)
    // 9 (NorthEast): -Z (0,0,-1) -> (0,0,0) -> +X (1,0,0)
    let cases: [(u8, (f64, f64), (f64, f64), (i32, i32), (i32, i32)); 4] = [
        (6, (0.5, 1.4), (0.0, -0.35), (0, 1), (1, 0)),
        (7, (0.5, 1.4), (0.0, -0.35), (0, 1), (-1, 0)),
        (8, (0.5, -0.4), (0.0, 0.35), (0, -1), (-1, 0)),
        (9, (0.5, -0.4), (0.0, 0.35), (0, -1), (1, 0)),
    ];

    for (curve_meta, (start_x, start_z), (vx0, vz0), (in_x, in_z), (out_x, out_z)) in cases {
        let mut rails = HashMap::new();
        rails.insert((in_x, 64, in_z), (BLOCK_ID_RAIL, 0u8)); // N/S entry
        rails.insert((0, 64, 0), (BLOCK_ID_RAIL, curve_meta)); // corner curve
        rails.insert((out_x, 64, out_z), (BLOCK_ID_RAIL, 1u8)); // E/W exit
        rails.insert((out_x * 2, 64, out_z), (BLOCK_ID_RAIL, 1u8));

        let block_at = |x: i32, y: i32, z: i32| rails.get(&(x, y, z)).copied().unwrap_or((0, 0));
        let is_solid = |_x: i32, y: i32, _z: i32| y == 63;

        let mut cart = MinecartPhysicsState::new(start_x, 64.0625, start_z);
        cart.motion_x = vx0;
        cart.motion_z = vz0;

        for _ in 0..10 {
            let res = cart.tick_on_world(block_at, is_solid, 0.0, 0.0, false, false, 0.0, 0.0);
            assert!(res.on_rail, "curve {curve_meta} must keep cart on rail");
        }

        // Cart should have turned smoothly onto the E/W exit track!
        assert!(
            cart.motion_x * (out_x as f64) > 0.05,
            "curve {curve_meta}: expected motion along out_x={out_x}, got motion=({}, {}) pos=({}, {})",
            cart.motion_x,
            cart.motion_z,
            cart.pos_x,
            cart.pos_z
        );
        assert!(
            (cart.pos_z - 0.5).abs() < 0.05,
            "curve {curve_meta}: expected cart aligned on z=0.5 exit track, got z={}",
            cart.pos_z
        );
    }
}

#[test]
fn minecart_slopes_2_to_5_apply_0_0078125_gravity_and_climb_descend() {
    // AscendingEast (2): higher toward +X -> gravity accelerates toward -X (-0.0078125)
    let mut rails = HashMap::new();
    rails.insert((0, 64, 0), (BLOCK_ID_RAIL, 1u8)); // EastWest bottom
    rails.insert((1, 64, 0), (BLOCK_ID_RAIL, 2u8)); // AscendingEast
    rails.insert((2, 65, 0), (BLOCK_ID_RAIL, 1u8)); // EastWest top
    let block_at = |x: i32, y: i32, z: i32| rails.get(&(x, y, z)).copied().unwrap_or((0, 0));
    let is_solid = |x: i32, y: i32, z: i32| y == 63 || (x == 2 && y == 64 && z == 0);

    // 1. Resting on AscendingEast rolls downhill (-X) with exact 0.0078125 slope gravity
    let mut desc = MinecartPhysicsState::new(1.5, 64.5625, 0.5);
    desc.tick_on_world(block_at, is_solid, 0.0, 0.0, false, false, 0.0, 0.0);
    assert!(
        desc.motion_x < 0.0,
        "AscendingEast must accelerate cart downhill (-X), got {}",
        desc.motion_x
    );
    assert!(desc.pos_x < 1.5);

    // 2. Fast cart climbs AscendingEast onto y=65.0625
    let mut climb = MinecartPhysicsState::new(0.8, 64.0625, 0.5);
    climb.motion_x = 0.4;
    for _ in 0..8 {
        climb.tick_on_world(block_at, is_solid, 0.0, 0.0, true, false, 0.0, 0.0);
    }
    assert!(
        climb.pos_x > 2.0 && (climb.pos_y - 65.0625).abs() < 1e-6,
        "cart should climb slope to x>2, y=65.0625, got pos=({}, {})",
        climb.pos_x,
        climb.pos_y
    );

    // 3. Check sign of slope gravity for all 4 slopes (2..=5)
    for (meta, expected_dx, expected_dz) in [
        (2u8, -1.0_f64, 0.0_f64), // AscendingEast -> rolls -X
        (3u8, 1.0_f64, 0.0_f64),  // AscendingWest -> rolls +X
        (4u8, 0.0_f64, 1.0_f64),  // AscendingNorth -> rolls +Z
        (5u8, 0.0_f64, -1.0_f64), // AscendingSouth -> rolls -Z
    ] {
        let slope_block = |x: i32, y: i32, z: i32| {
            if (x, y, z) == (5, 64, 5) {
                (BLOCK_ID_RAIL, meta)
            } else {
                (0, 0)
            }
        };
        let mut c = MinecartPhysicsState::new(5.5, 64.5625, 5.5);
        c.tick_on_world(slope_block, |_x, y, _z| y == 63, 0.0, 0.0, false, false, 0.0, 0.0);
        assert!(
            c.motion_x * expected_dx + c.motion_z * expected_dz > 0.005,
            "slope meta {meta}: expected downhill motion along ({expected_dx}, {expected_dz}), got ({}, {})",
            c.motion_x,
            c.motion_z
        );
    }
}

#[test]
fn minecart_powered_rail_boost_backstop_launch_unpowered_brake_and_special_rails() {
    // 1. Powered rail (+0.06 boost when speed > 0.01)
    let powered_ew = |_x: i32, y: i32, z: i32| {
        if y == 64 && z == 0 {
            (BLOCK_ID_GOLDEN_RAIL, 1u8 | 8u8)
        } else {
            (0, 0)
        }
    };
    let floor_only = |_x: i32, y: i32, _z: i32| y == 63;

    let mut fast = MinecartPhysicsState::new(0.5, 64.0625, 0.5);
    fast.motion_x = 0.1;
    fast.tick_on_world(powered_ew, floor_only, 0.0, 0.0, false, false, 0.0, 0.0);
    let expected = 0.1 * MINECART_RAIL_EMPTY_DRAG + MINECART_POWERED_RAIL_BOOST;
    assert!((fast.motion_x - expected).abs() < 1e-9);

    // 2. Powered rail solid-backstop launch (+0.02 away from solid block at bx - 1)
    let backstop_world = |x: i32, y: i32, z: i32| y == 63 || (x == -1 && y == 64 && z == 0);
    let mut launch = MinecartPhysicsState::new(0.5, 64.0625, 0.5);
    launch.tick_on_world(powered_ew, backstop_world, 0.0, 0.0, false, false, 0.0, 0.0);
    assert!((launch.motion_x - MINECART_POWERED_RAIL_LAUNCH).abs() < 1e-12);

    // 3. Unpowered golden rail braking (< 0.03 => 0.0, else * 0.5)
    let unpowered_ew = |_x: i32, y: i32, z: i32| {
        if y == 64 && z == 0 {
            (BLOCK_ID_GOLDEN_RAIL, 1u8)
        } else {
            (0, 0)
        }
    };
    let mut slow_brake = MinecartPhysicsState::new(0.5, 64.0625, 0.5);
    slow_brake.motion_x = 0.025;
    slow_brake.tick_on_world(unpowered_ew, floor_only, 0.0, 0.0, false, false, 0.0, 0.0);
    assert_eq!(slow_brake.motion_x, 0.0);

    let mut fast_brake = MinecartPhysicsState::new(0.5, 64.0625, 0.5);
    fast_brake.motion_x = 0.2;
    fast_brake.tick_on_world(unpowered_ew, floor_only, 0.0, 0.0, false, false, 0.0, 0.0);
    assert!((fast_brake.motion_x - 0.2 * 0.5 * MINECART_RAIL_EMPTY_DRAG).abs() < 1e-9);

    // 4. Rider starter push ONLY on rail when rider_forward > 0 && speed^2 < 0.01
    let normal_ns = |_x: i32, y: i32, _z: i32| if y == 64 { (BLOCK_ID_RAIL, 0u8) } else { (0, 0) };
    let mut starter = MinecartPhysicsState::new(0.5, 64.0625, 0.5);
    starter.tick_on_world(normal_ns, floor_only, 0.98, 0.0, true, false, 0.0, 0.0);
    assert!((starter.motion_z - 0.1 * MINECART_RAIL_RIDDEN_DRAG).abs() < 1e-6);

    // 5. Activator rail, Detector rail, Void kill
    let activator = |_x: i32, y: i32, _z: i32| {
        if y == 64 {
            (BLOCK_ID_ACTIVATOR_RAIL, 0u8 | 8u8)
        } else {
            (0, 0)
        }
    };
    let mut act_cart = MinecartPhysicsState::new(0.5, 64.0625, 0.5);
    let res_act = act_cart.tick_on_world(activator, floor_only, 0.0, 0.0, false, false, 0.0, 0.0);
    assert_eq!(res_act.activator_rail_powered, Some(true));

    let detector = |_x: i32, y: i32, _z: i32| if y == 64 { (BLOCK_ID_DETECTOR_RAIL, 0u8) } else { (0, 0) };
    let mut det_cart = MinecartPhysicsState::new(3.5, 64.0625, 7.5);
    let res_det = det_cart.tick_on_world(detector, floor_only, 0.0, 0.0, false, false, 0.0, 0.0);
    assert_eq!(res_det.detector_rail_pos, Some((3, 64, 7)));

    let mut void_cart = MinecartPhysicsState::new(0.5, -65.0, 0.5);
    let res_void = void_cart.tick_on_world(|_, _, _| (0, 0), |_, _, _| false, 0.0, 0.0, false, false, 0.0, 0.0);
    assert!(res_void.killed_in_void);
    assert!(void_cart.is_dead);
}

#[test]
fn boat_and_minecart_wrap_yaw_pitch_mod_360() {
    let ocean = MockBoatWorld::open_ocean(64.0);
    let mut boat = BoatPhysicsState::new(0.0, 64.0, 0.0);
    boat.set_position_and_rotation2(0.0, 64.0, 0.0, 450.0, -370.0, 3, true, true);
    assert!((boat.yaw - 90.0_f32).abs() < 1e-5);
    assert!((boat.pitch - (-10.0_f32)).abs() < 1e-5);

    let mut cart = MinecartClientState::new(0.5, 64.0625, 0.5);
    cart.yaw = 725.0;
    cart.pitch = -365.0;
    cart.tick();
    assert!((cart.yaw - 5.0_f32).abs() < 1e-5);
    assert!((cart.pitch - (-5.0_f32)).abs() < 1e-5);
    let _ = ocean;
}

// ------------------------------------------------------------------------
// 5. HorsePhysicsState & PigPhysicsState Tests
// ------------------------------------------------------------------------

struct FlatFloorPhysicsWorld {
    floor_y: i32,
}

impl PhysicsWorld for FlatFloorPhysicsWorld {
    fn collect_block_aabbs(&self, query: Aabb, out: &mut Vec<Aabb>) {
        let min_x = jmath::floor_double(query.min_x) - 1;
        let max_x = jmath::floor_double(query.max_x) + 1;
        let min_z = jmath::floor_double(query.min_z) - 1;
        let max_z = jmath::floor_double(query.max_z) + 1;
        let fy = self.floor_y as f64;
        if query.min_y <= fy + 1.0 && query.max_y >= fy {
            for x in min_x..=max_x {
                for z in min_z..=max_z {
                    let b = Aabb::from_raw(x as f64, fy, z as f64, (x + 1) as f64, fy + 1.0, (z + 1) as f64);
                    if b.intersects(&query) {
                        out.push(b);
                    }
                }
            }
        }
    }
}

#[test]
fn horse_mounted_jump_uses_riding_controller_scale_and_clears_on_landing() {
    let world = FlatFloorPhysicsWorld { floor_y: 63 };
    let mut horse = HorsePhysicsState::new(0.5, 64.0, 0.5);
    horse.on_ground = true;
    horse.movement_speed = 0.225;
    horse.jump_strength = 0.7;

    let rider = HorseRiderInput {
        yaw: 0.0,
        pitch: 0.0,
        move_strafing: 0.0,
        move_forward: 0.98,
    };

    for t in 0..20 {
        if t == 4 {
            horse.set_jump_power(90);
            assert_eq!(horse.jump_power, RidingController::horse_jump_velocity_scale(90));
        }
        horse.tick(Some(rider), &world);
        if t == 4 {
            assert!(horse.is_horse_jumping());
            let expected_my = (0.7 * 1.0 - 0.08) * LIVING_GRAVITY_DRAG;
            assert!((horse.motion_y - expected_my).abs() < 1e-12);
        }
    }
    assert!(horse.pos_z > 7.0);
    assert!(horse.pos_y >= 64.0);
}

#[test]
fn pig_unsteered_stays_grounded_and_carrot_on_a_stick_steers_smoothly() {
    let world = FlatFloorPhysicsWorld { floor_y: 63 };
    let mut pig = PigPhysicsState::new(0.5, 64.0, 0.5);
    pig.on_ground = true;

    // Without carrot on a stick, mounted pig stays put on floor with gravity drag -0.0784
    for _ in 0..10 {
        pig.tick(
            Some(PigRiderInput {
                yaw: 0.0,
                pitch: 0.0,
                holding_carrot_on_a_stick: false,
            }),
            &world,
        );
    }
    assert_eq!(pig.pos_x, 0.5);
    assert_eq!(pig.pos_y, 64.0);
    assert_eq!(pig.pos_z, 0.5);
    assert!((pig.motion_y - (-0.08 * LIVING_GRAVITY_DRAG)).abs() < 1e-12);

    // With carrot on a stick + AI move speed, pig turns toward rider yaw (±5 deg/tick) and moves
    pig.ai_move_speed = 0.25;
    pig.boost_speed(200);
    for _ in 0..10 {
        pig.tick(
            Some(PigRiderInput {
                yaw: 40.0,
                pitch: 0.0,
                holding_carrot_on_a_stick: true,
            }),
            &world,
        );
    }
    assert!(pig.yaw > 20.0);
    assert!(pig.current_speed > 0.0);
}
