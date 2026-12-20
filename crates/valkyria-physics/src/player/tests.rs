use super::*;
use crate::world_view::{DEFAULT_SLIPPERINESS, ICE_SLIPPERINESS};

/// Simple test world storing custom block AABBs, slipperiness, liquids, and ladders.
struct TestWorld {
    blocks: Vec<Aabb>,
    slipperiness: f32,
    chunk_loaded: bool,
    water_boxes: Vec<Aabb>,
    lava_boxes: Vec<Aabb>,
    web_boxes: Vec<Aabb>,
    ladders: Vec<(i32, i32, i32)>,
}

impl TestWorld {
    fn flat_floor(y_top: i32, slipperiness: f32) -> Self {
        // Large flat floor spanning [-100..100] at y in [y_top - 1, y_top]
        Self {
            blocks: vec![Aabb::new(
                -100.0,
                (y_top - 1) as f64,
                -100.0,
                100.0,
                y_top as f64,
                100.0,
            )],
            slipperiness,
            chunk_loaded: true,
            water_boxes: Vec::new(),
            lava_boxes: Vec::new(),
            web_boxes: Vec::new(),
            ladders: Vec::new(),
        }
    }

    fn empty() -> Self {
        Self {
            blocks: Vec::new(),
            slipperiness: DEFAULT_SLIPPERINESS,
            chunk_loaded: true,
            water_boxes: Vec::new(),
            lava_boxes: Vec::new(),
            web_boxes: Vec::new(),
            ladders: Vec::new(),
        }
    }

    fn add_box(&mut self, bb: Aabb) {
        self.blocks.push(bb);
    }
}

impl PhysicsWorld for TestWorld {
    fn collect_block_aabbs(&self, query: Aabb, out: &mut Vec<Aabb>) {
        for &b in &self.blocks {
            if b.intersects(&query) {
                out.push(b);
            }
        }
    }

    fn block_slipperiness(&self, _x: i32, _y: i32, _z: i32) -> f32 {
        self.slipperiness
    }

    fn is_chunk_loaded(&self, _x: i32, _z: i32) -> bool {
        self.chunk_loaded
    }

    fn is_in_water(&self, bb: Aabb) -> bool {
        self.water_boxes.iter().any(|w| w.intersects(&bb))
    }

    fn is_in_lava(&self, bb: Aabb) -> bool {
        self.lava_boxes.iter().any(|l| l.intersects(&bb))
    }

    fn is_on_ladder(&self, x: i32, y: i32, z: i32) -> bool {
        self.ladders.contains(&(x, y, z))
    }

    fn is_in_web(&self, bb: Aabb) -> bool {
        self.web_boxes.iter().any(|w| w.intersects(&bb))
    }
}

#[test]
fn aabb_offsets_and_operations() {
    let block = Aabb::unit_block(1, 0, 0);
    let player = Aabb::new(0.0, 0.0, 0.2, 0.6, 1.8, 0.8);

    // Moving +X into block at x=1..2 should clamp to 0.4
    assert!((block.calculate_x_offset(&player, 1.0) - 0.4).abs() < 1e-12);
    // Moving -X away from block should remain untouched
    assert!((block.calculate_x_offset(&player, -1.0) - (-1.0)).abs() < 1e-12);
    // Non-overlapping in Z should not collide
    let displaced = player.offset(0.0, 0.0, 1.0);
    assert!((block.calculate_x_offset(&displaced, 1.0) - 1.0).abs() < 1e-12);

    // Touching faces do NOT intersect
    let touching = Aabb::unit_block(0, 0, 0);
    assert!(!block.intersects(&touching));
    assert!(block.intersects(&touching.offset(0.001, 0.0, 0.0)));

    // add_coord extends only in sign direction
    let extended = touching.add_coord(-0.5, 0.25, 0.0);
    assert_eq!(extended, Aabb::new(-0.5, 0.0, 0.0, 1.0, 1.25, 1.0));
}

/// Settles a newly created player onto the ground so `on_ground == true` and
/// `motion_y == -0.0784000015258789` (vanilla grounded resting velocity).
fn settle_on_ground(p: &mut PlayerPhysicsState, world: &dyn PhysicsWorld) {
    p.tick(PlayerInput::default(), world);
    p.tick(PlayerInput::default(), world);
    assert!(p.on_ground);
    assert!((p.motion_y - (-0.08 * 0.9800000190734863)).abs() < 1e-12);
}

#[test]
fn flat_walking_steady_state_speed() {
    let world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    // Yaw = 0 faces +Z in Minecraft 1.8.9
    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    settle_on_ground(&mut p, &world);

    let walk = PlayerInput {
        forward: true,
        ..Default::default()
    };

    let mut last_dz = 0.0;
    for _ in 0..40 {
        let prev_z = p.pos_z;
        p.tick(walk, &world);
        last_dz = p.pos_z - prev_z;
        assert!(p.on_ground);
        assert!((p.pos_y - 64.0).abs() < 1e-12);
        assert!(p.pos_x.abs() < 1e-6);
    }

    // Vanilla 1.8.9 walking steady-state speed:
    // accel = 0.1F * (0.16277136F / 0.546F^3) * 0.98F = 0.0980000019...
    // steady-state dz = accel / (1 - 0.546) ~= 0.215859 blocks/tick (4.317 blocks/s)
    assert!(
        (last_dz - 0.215859).abs() < 1e-4,
        "expected ~0.215859 b/tick, got {last_dz}"
    );
}

#[test]
fn flat_sprinting_steady_state_speed() {
    let world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p.on_ground = true;

    let sprint = PlayerInput {
        forward: true,
        sprint: true,
        ..Default::default()
    };

    let mut last_dz = 0.0;
    for _ in 0..40 {
        let prev_z = p.pos_z;
        p.tick(sprint, &world);
        last_dz = p.pos_z - prev_z;
    }

    assert!(p.sprinting);
    // Vanilla 1.8.9 sprinting steady-state speed: 1.3x walk ~= 0.280617 blocks/tick (5.612 b/s)
    assert!(
        (last_dz - 0.280617).abs() < 1e-4,
        "expected ~0.280617 b/tick, got {last_dz}"
    );
}

#[test]
fn jump_arc_apex_and_landing_tick_exact_189() {
    let world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p.on_ground = true;

    let mut max_y = p.pos_y;
    let mut landed_tick = None;

    for tick in 1..=20 {
        let input = PlayerInput {
            jump: tick == 1,
            ..Default::default()
        };
        p.tick(input, &world);
        if p.pos_y > max_y {
            max_y = p.pos_y;
        }
        if tick > 1 && p.on_ground && landed_tick.is_none() {
            landed_tick = Some(tick);
        }
    }

    let jump_height = max_y - 64.0;
    // Exact 1.8.9 jump height with 0.005 deadzone clamp: 1.2491870787446828 (NOT 1.9+'s 1.252203)
    assert!(
        (jump_height - 1.24918707874468).abs() < 1e-9,
        "expected exact 1.8.9 jump apex ~1.2491870787, got {jump_height}"
    );
    assert_eq!(landed_tick, Some(12), "expected landing on tick 12");
    assert!((p.pos_y - 64.0).abs() < 1e-12);
}

#[test]
fn sprint_jump_applies_horizontal_boost_and_cooldown() {
    let mut world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    // Low ceiling at y=66..67 (only 2.0 blocks clearance above y=64 -> blocks jump immediately)
    world.add_box(Aabb::new(-10.0, 66.0, -10.0, 10.0, 67.0, 10.0));

    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p.on_ground = true;

    let sprint_jump = PlayerInput {
        forward: true,
        sprint: true,
        jump: true,
        ..Default::default()
    };

    // Tick 1: starts sprinting & jumps -> gets 0.2 horizontal boost along +Z (cos(0)=1)
    p.tick(sprint_jump, &world);
    assert!(p.sprinting);
    assert_eq!(p.jump_ticks, 10);
    // Should move significantly further than plain sprinting tick 1 (~0.1274 vs ~0.3274)
    assert!(
        p.pos_z > 0.30,
        "expected sprint-jump boost > 0.30 on tick 1, got {}",
        p.pos_z
    );

    // Hold jump continuously under low ceiling: player lands early, must wait for 10-tick cooldown
    let mut second_jump_tick = None;
    for tick in 2..=15 {
        let was_on_ground = p.on_ground;
        p.tick(sprint_jump, &world);
        if was_on_ground && !p.on_ground {
            second_jump_tick = Some(tick);
            break;
        }
    }
    assert_eq!(
        second_jump_tick,
        Some(11),
        "holding jump must respect 10-tick jump_ticks cooldown (tick 1 -> tick 11)"
    );
}

#[test]
fn sneaking_prevents_falling_off_edge() {
    // Single 1x1 platform at x=[0,1], y=[63,64], z=[0,1]
    let mut world = TestWorld::empty();
    world.add_box(Aabb::unit_block(0, 63, 0));

    let mut p = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    settle_on_ground(&mut p, &world);

    let sneak_forward = PlayerInput {
        forward: true,
        sneak: true,
        ..Default::default()
    };

    // Walk forward (+Z) while sneaking for 40 ticks -> must NOT fall off z=1.0!
    for _ in 0..40 {
        p.tick(sneak_forward, &world);
        assert!(p.on_ground, "player fell off edge while sneaking at z={}", p.pos_z);
        assert!((p.pos_y - 64.0).abs() < 1e-12);
    }
    // Should be clamped near the edge (bb.min_z < 1.0, pos_z <= 1.3)
    assert!(p.pos_z > 0.9 && p.pos_z < 1.31, "pos_z={}", p.pos_z);

    // Now also test diagonal sneaking off the (+X, +Z) corner
    p.set_rotation(-45.0, 0.0); // faces +X, +Z
    for _ in 0..40 {
        p.tick(sneak_forward, &world);
        assert!(
            p.on_ground,
            "player fell off corner while sneaking at ({}, {})",
            p.pos_x, p.pos_z
        );
    }
}

#[test]
fn step_up_half_slab_and_reject_too_tall_ledge() {
    let mut world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    // 0.5-block tall slab starting at z = 1.0 (height 0.5 <= stepHeight 0.6F)
    world.add_box(Aabb::new(-10.0, 64.0, 1.0, 10.0, 64.5, 3.0));
    // 0.75-block tall ledge starting at z = 3.0 (step delta 0.75 from 64.5 -> 65.25 > 0.6F)
    world.add_box(Aabb::new(-10.0, 64.0, 3.0, 10.0, 65.25, 5.0));

    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.4, 0.0, 0.0);
    p.on_ground = true;

    let walk = PlayerInput {
        forward: true,
        ..Default::default()
    };

    // Walk onto the 0.5-block slab
    let mut stepped_onto_slab = false;
    for _ in 0..20 {
        p.tick(walk, &world);
        if (p.pos_y - 64.5).abs() < 1e-9 {
            stepped_onto_slab = true;
        }
    }
    assert!(
        stepped_onto_slab,
        "expected player to step onto 0.5 slab, final y={}, z={}",
        p.pos_y, p.pos_z
    );

    // Keep walking into the 0.75-block ledge -> must be blocked horizontally at z = 3.0 - 0.3
    for _ in 0..20 {
        p.tick(walk, &world);
    }
    assert!(
        (p.pos_y - 64.5).abs() < 1e-9,
        "must NOT step up 0.75-block ledge, y={}",
        p.pos_y
    );
    assert!(p.is_collided_horizontally);
    assert!((p.bb.max_z - 3.0).abs() < 1e-9);
}

#[test]
fn ice_slipperiness_slides_farther_than_normal_ground() {
    let normal_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    let ice_world = TestWorld::flat_floor(64, ICE_SLIPPERINESS);

    let mut p_norm = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p_norm.on_ground = true;
    let mut p_ice = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p_ice.on_ground = true;

    let walk = PlayerInput {
        forward: true,
        ..Default::default()
    };
    let idle = PlayerInput::default();

    // Walk for 15 ticks, then release W and coast for 30 ticks
    for _ in 0..15 {
        p_norm.tick(walk, &normal_world);
        p_ice.tick(walk, &ice_world);
    }
    let norm_release_z = p_norm.pos_z;
    let ice_release_z = p_ice.pos_z;

    for _ in 0..30 {
        p_norm.tick(idle, &normal_world);
        p_ice.tick(idle, &ice_world);
    }

    let norm_slide = p_norm.pos_z - norm_release_z;
    let ice_slide = p_ice.pos_z - ice_release_z;
    assert!(
        ice_slide > norm_slide * 5.0,
        "expected ice slide ({ice_slide}) >> normal slide ({norm_slide})"
    );
}

#[test]
fn attack_sprint_reset_multiplies_velocity_and_clears_sprint() {
    let world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p.on_ground = true;
    p.sync_last_reported();

    let sprint = PlayerInput {
        forward: true,
        sprint: true,
        ..Default::default()
    };
    for _ in 0..5 {
        p.tick(sprint, &world);
        let _ = p.build_walking_packets();
    }
    assert!(p.sprinting);
    assert!(p.server_sprint_state);

    let before_vx = p.motion_x;
    let before_vz = p.motion_z;
    assert!(before_vz > 0.1);

    p.apply_attack_sprint_reset();
    assert!(!p.sprinting);
    assert_eq!(p.sprinting_ticks_left, 0);
    assert!((p.motion_x - before_vx * 0.6).abs() < 1e-12);
    assert!((p.motion_z - before_vz * 0.6).abs() < 1e-12);

    let pkts = p.build_walking_packets();
    assert_eq!(pkts[0], WalkingPacket::EntityAction(EntityAction::StopSprinting));
}

#[test]
fn walking_packet_emission_cadence_and_thresholds() {
    let mut p = PlayerPhysicsState::new(10.0, 64.0, -5.0, 45.0, 10.0);
    p.on_ground = true;
    p.sync_last_reported();

    // Stationary for 20 ticks -> emits C03 OnGroundOnly each tick (ticks 0..19)
    for i in 0..20 {
        let pkts = p.build_walking_packets();
        assert_eq!(
            pkts,
            vec![WalkingPacket::OnGroundOnly { on_ground: true }],
            "tick {i} should emit C03"
        );
    }

    // Tick 21 (position_update_ticks == 20): forces C04 Position and resets counter to 0
    let pkts = p.build_walking_packets();
    assert_eq!(
        pkts,
        vec![WalkingPacket::Position {
            x: 10.0,
            y: 64.0,
            z: -5.0,
            on_ground: true,
        }]
    );
    assert_eq!(p.position_update_ticks, 0);

    // Micro-movement <= sqrt(9e-4) = 0.03 should NOT trigger C04
    p.set_position(10.02, 64.0, -5.0);
    let pkts = p.build_walking_packets();
    assert_eq!(pkts, vec![WalkingPacket::OnGroundOnly { on_ground: true }]);

    // Rotation only -> C05 Look
    p.set_rotation(46.0, 10.0);
    let pkts = p.build_walking_packets();
    assert_eq!(
        pkts,
        vec![WalkingPacket::Look {
            yaw: 46.0,
            pitch: 10.0,
            on_ground: true,
        }]
    );

    // Both movement > 0.03 and rotation + sprint/sneak transitions -> C0B Sprint, C0B Sneak, C06 PosLook
    p.set_position(10.5, 64.0, -5.0);
    p.set_rotation(90.0, -5.0);
    p.set_sprinting(true);
    p.sneaking = true;
    let pkts = p.build_walking_packets();
    assert_eq!(
        pkts,
        vec![
            WalkingPacket::EntityAction(EntityAction::StartSprinting),
            WalkingPacket::EntityAction(EntityAction::StartSneaking),
            WalkingPacket::PositionLook {
                x: 10.5,
                y: 64.0,
                z: -5.0,
                yaw: 90.0,
                pitch: -5.0,
                on_ground: true,
            }
        ]
    );
}

#[test]
fn cobweb_and_ladder_and_water_physics() {
    // 1) Cobweb slows movement to 0.25 XZ / 0.05 Y and zeroes velocity
    let mut web_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    web_world.web_boxes.push(Aabb::unit_block(0, 64, 0));
    let mut p = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    p.on_ground = true;
    p.is_in_web = true;
    p.motion_z = 0.2;
    p.move_entity(0.0, 0.0, 0.2, &web_world);
    assert!((p.pos_z - 0.55).abs() < 1e-12);
    assert_eq!(p.motion_z, 0.0);
    assert!(p.is_in_web, "still inside cobweb after move -> re-flagged");

    // 2) Ladder clamps falling to -0.15 and sneaking holds position (motion_y = 0)
    let mut ladder_world = TestWorld::empty();
    ladder_world.ladders.push((0, 64, 0));
    let mut pl = PlayerPhysicsState::new(0.5, 64.5, 0.5, 0.0, 0.0);
    pl.motion_y = -0.8;
    pl.tick(
        PlayerInput {
            sneak: true,
            ..Default::default()
        },
        &ladder_world,
    );
    // Sneaking clamped downward motion_y to 0.0 before move_entity -> stayed at y=64.5!
    assert!((pl.pos_y - 64.5).abs() < 1e-12);

    // 3) Water buoyancy & drag
    let mut water_world = TestWorld::empty();
    water_world
        .water_boxes
        .push(Aabb::new(-10.0, 60.0, -10.0, 10.0, 70.0, 10.0));
    let mut pw = PlayerPhysicsState::new(0.5, 65.0, 0.5, 0.0, 0.0);
    pw.tick(
        PlayerInput {
            jump: true,
            ..Default::default()
        },
        &water_world,
    );
    assert!(pw.in_water);
    // Swim up adds 0.03999999910593033 before moveEntity -> rises above 65.0
    assert!(pw.pos_y > 65.03);
}

#[test]
fn deadzone_clamp_0005() {
    let world = TestWorld::empty();
    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p.motion_x = 0.0049;
    p.motion_z = -0.0049;
    p.tick(PlayerInput::default(), &world);
    // Clamped to 0.0 before move_entity -> zero horizontal displacement
    assert_eq!(p.pos_x, 0.0);
    assert_eq!(p.pos_z, 0.0);
}

#[test]
fn lava_drag_and_unloaded_chunk_gravity() {
    // Lava drag: motionX/Y/Z *= 0.5, motionY -= 0.02
    let mut lava_world = TestWorld::empty();
    lava_world
        .lava_boxes
        .push(Aabb::new(-10.0, 60.0, -10.0, 10.0, 70.0, 10.0));
    let mut p = PlayerPhysicsState::new(0.0, 65.0, 0.0, 0.0, 0.0);
    p.motion_z = 0.4;
    p.tick(PlayerInput::default(), &lava_world);
    assert!((p.motion_z - 0.2).abs() < 1e-12);
    assert!((p.motion_y - (-0.02)).abs() < 1e-12);

    // Unloaded chunk slows fall to -0.1 * 0.9800000190734863 when posY > 0
    let mut unloaded = TestWorld::empty();
    unloaded.chunk_loaded = false;
    let mut pu = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    pu.tick(PlayerInput::default(), &unloaded);
    assert!((pu.motion_y - (-0.1 * 0.9800000190734863)).abs() < 1e-12);

    // Unloaded chunk at posY <= 0 sets motionY = 0
    let mut pu_void = PlayerPhysicsState::new(0.0, 0.0, 0.0, 0.0, 0.0);
    pu_void.tick(PlayerInput::default(), &unloaded);
    assert_eq!(pu_void.motion_y, 0.0);
}

#[test]
fn step_up_blocked_by_low_ceiling() {
    let mut world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    // 0.5-block slab at z = 1..3
    world.add_box(Aabb::new(-10.0, 64.0, 1.0, 10.0, 64.5, 3.0));
    // Low ceiling at y = 66.0 above the slab -> only 1.5 blocks headroom (< 1.8 player height)
    world.add_box(Aabb::new(-10.0, 66.0, 1.0, 10.0, 67.0, 3.0));

    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.4, 0.0, 0.0);
    settle_on_ground(&mut p, &world);

    let walk = PlayerInput {
        forward: true,
        ..Default::default()
    };
    for _ in 0..20 {
        p.tick(walk, &world);
    }
    // Must NOT step onto the slab due to insufficient headroom
    assert!((p.pos_y - 64.0).abs() < 1e-12);
    assert!(p.is_collided_horizontally);
    assert!((p.bb.max_z - 1.0).abs() < 1e-9);
}

#[test]
fn slime_block_landing_bounce_sneak_and_walk_slowdown() {
    let world = TestWorld::flat_floor(64, SLIME_SLIPPERINESS);

    // 1) Landing on slime without sneaking bounces motion_y = -motion_y
    let mut p = PlayerPhysicsState::new(0.5, 64.3, 0.5, 0.0, 0.0);
    p.motion_y = -0.8;
    p.fall_distance = 5.0;
    p.move_entity(0.0, p.motion_y, 0.0, &world);
    assert!(p.on_ground);
    assert_eq!(p.fall_distance, 0.0);
    assert!(
        (p.motion_y - 0.8).abs() < 1e-12,
        "expected bounce motion_y=0.8, got {}",
        p.motion_y
    );

    // 2) Landing on slime while sneaking zeroes motion_y (BlockSlime.onLanded -> super.onLanded)
    let mut ps = PlayerPhysicsState::new(0.5, 64.3, 0.5, 0.0, 0.0);
    ps.sneaking = true;
    ps.motion_y = -0.8;
    ps.move_entity(0.0, ps.motion_y, 0.0, &world);
    assert!(ps.on_ground);
    assert_eq!(ps.motion_y, 0.0);

    // 3) Walking on slime with |motion_y| < 0.1 scales XZ by 0.4 + |motion_y| * 0.2
    let mut pw = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    pw.on_ground = true;
    pw.motion_x = 0.2;
    pw.motion_y = -0.05;
    pw.motion_z = 0.2;
    pw.move_entity(pw.motion_x, pw.motion_y, pw.motion_z, &world);
    let expected_scale = 0.4 + 0.05 * 0.2;
    assert!((pw.motion_x - 0.2 * expected_scale).abs() < 1e-12);
    assert!((pw.motion_z - 0.2 * expected_scale).abs() < 1e-12);
}

#[test]
fn soul_sand_horizontal_slowdown_single_and_straddle() {
    // Single Soul Sand block at (0, 63, 0): AABB [0, 63, 0]..[1, 63.875, 1]
    let mut world = TestWorld::empty();
    world.add_box(Aabb::from_raw(0.0, 63.0, 0.0, 1.0, 63.875, 1.0));
    world.add_box(Aabb::from_raw(1.0, 63.0, 0.0, 2.0, 63.875, 1.0));

    // Centered on one soul sand block -> single 0.4x slowdown
    let mut p1 = PlayerPhysicsState::new(0.5, 63.875, 0.5, 0.0, 0.0);
    p1.on_ground = true;
    p1.motion_x = 0.2;
    p1.motion_z = 0.0;
    p1.move_entity(0.0, -0.08, 0.0, &world);
    assert!((p1.motion_x - 0.08).abs() < 1e-12);

    // Straddling two soul sand blocks at x = 1.0 -> doBlockCollisions visits both (0.4 * 0.4 = 0.16x)
    let mut p2 = PlayerPhysicsState::new(1.0, 63.875, 0.5, 0.0, 0.0);
    p2.on_ground = true;
    p2.motion_x = 0.2;
    p2.motion_z = 0.0;
    p2.move_entity(0.0, -0.08, 0.0, &world);
    assert!((p2.motion_x - 0.2 * 0.4 * 0.4).abs() < 1e-12);
}

#[test]
fn cobweb_resets_fall_distance_and_ignores_flying() {
    let mut world = TestWorld::empty();
    world.web_boxes.push(Aabb::unit_block(0, 64, 0));

    let mut p = PlayerPhysicsState::new(0.5, 65.0, 0.5, 0.0, 0.0);
    p.fall_distance = 12.0;
    p.move_entity(0.0, -0.5, 0.0, &world);
    assert!(p.is_in_web);
    assert_eq!(p.fall_distance, 0.0);

    // Flying ignores setInWeb() (EntityPlayer.setInWeb)
    let mut pf = PlayerPhysicsState::new(0.5, 65.0, 0.5, 0.0, 0.0);
    pf.is_flying = true;
    pf.fall_distance = 4.0;
    pf.move_entity(0.0, -0.5, 0.0, &world);
    assert!(!pf.is_in_web);
    assert!((pf.fall_distance - 4.5).abs() < 1e-6);
}

#[test]
fn water_depth_strider_jump_out_and_mid_fall_mlg_reset() {
    // 1) Depth Strider III on ground interpolates drag to 0.54600006F and accel to ai_move_speed()
    let mut water_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    water_world
        .water_boxes
        .push(Aabb::new(-10.0, 64.0, -10.0, 10.0, 70.0, 10.0));

    let mut p_ds0 = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    p_ds0.on_ground = true;
    let mut p_ds3 = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    p_ds3.on_ground = true;
    p_ds3.depth_strider_level = 3;

    let fwd = PlayerInput {
        forward: true,
        ..Default::default()
    };
    for _ in 0..10 {
        p_ds0.tick(fwd, &water_world);
        p_ds3.tick(fwd, &water_world);
    }
    assert!(p_ds0.in_water && p_ds3.in_water);
    assert!(
        p_ds3.pos_z > p_ds0.pos_z * 1.5,
        "Depth Strider III ({}) should swim much faster than DS0 ({})",
        p_ds3.pos_z,
        p_ds0.pos_z
    );

    // 2) Jump-out-of-water onto ledge: horizontal collision + clear offset sets motion_y = 0.30000001192092896
    let mut ledge_world = TestWorld::empty();
    ledge_world
        .water_boxes
        .push(Aabb::new(-10.0, 60.0, -10.0, 10.0, 65.0, 1.0));
    ledge_world.add_box(Aabb::new(-10.0, 60.0, 1.0, 10.0, 65.0, 5.0));
    let mut pl = PlayerPhysicsState::new(0.0, 64.5, 0.65, 0.0, 0.0);
    pl.in_water = true;
    pl.motion_z = 0.2;
    pl.move_entity_with_heading(0.0, 0.98, &ledge_world);
    assert!(pl.is_collided_horizontally);
    assert!((pl.motion_y - 0.30000001192092896).abs() < 1e-12);

    // 3) Mid-fall entry into 1-block water immediately calls handleWaterMovement in updateFallState:
    //    - Mid-water (not on ground): 20.0 is cleared to 0.0 before super.updateFallState adds -y (0.8)
    //    - Landing on pool floor (on_ground = true): 20.0 is cleared to 0.0 before onFallenUpon, stays 0.0
    let mut pool_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    pool_world
        .water_boxes
        .push(Aabb::new(-10.0, 64.0, -10.0, 10.0, 65.0, 10.0));
    let mut p_mid = PlayerPhysicsState::new(0.5, 65.2, 0.5, 0.0, 0.0);
    p_mid.fall_distance = 20.0;
    p_mid.motion_y = -0.8;
    p_mid.move_entity(0.0, -0.8, 0.0, &pool_world);
    assert!(p_mid.in_water);
    assert!(!p_mid.on_ground);
    assert!((p_mid.fall_distance - 0.8_f32).abs() < 1e-6);

    let mut p_mlg = PlayerPhysicsState::new(0.5, 64.6, 0.5, 0.0, 0.0);
    p_mlg.fall_distance = 20.0;
    p_mlg.motion_y = -0.8;
    p_mlg.move_entity(0.0, -0.8, 0.0, &pool_world);
    assert!(p_mlg.in_water);
    assert!(p_mlg.on_ground);
    assert_eq!(p_mlg.fall_distance, 0.0);
}

#[test]
fn lava_jump_out_and_fall_distance_halving() {
    let mut lava_world = TestWorld::empty();
    lava_world
        .lava_boxes
        .push(Aabb::new(-10.0, 60.0, -10.0, 10.0, 65.0, 1.0));
    lava_world.add_box(Aabb::new(-10.0, 60.0, 1.0, 10.0, 65.0, 5.0));

    // Fall distance halves on tick in lava
    let mut p = PlayerPhysicsState::new(0.0, 62.0, 0.0, 0.0, 0.0);
    p.fall_distance = 8.0;
    p.tick(PlayerInput::default(), &lava_world);
    assert!(
        (p.fall_distance - 4.0).abs() < 1e-6,
        "expected fall_distance halved to 4.0, got {}",
        p.fall_distance
    );

    // Jump-out-of-lava onto ledge sets motion_y = 0.30000001192092896
    let mut pl = PlayerPhysicsState::new(0.0, 64.5, 0.65, 0.0, 0.0);
    pl.motion_z = 0.2;
    pl.move_entity_with_heading(0.0, 0.98, &lava_world);
    assert!(pl.is_collided_horizontally);
    assert!((pl.motion_y - 0.30000001192092896).abs() < 1e-12);
}

#[test]
fn ladder_xz_clamp_climb_and_fall_distance_reset() {
    let mut world = TestWorld::empty();
    world.ladders.push((0, 64, 0));
    // Solid wall at z = 1.0 so horizontal collision triggers ladder climb (motion_y = 0.2)
    world.add_box(Aabb::unit_block(0, 64, 1));
    world.add_box(Aabb::unit_block(0, 65, 1));

    let mut p = PlayerPhysicsState::new(0.5, 64.5, 0.65, 0.0, 0.0);
    p.motion_x = 0.5;
    p.motion_y = -0.9;
    p.motion_z = 0.5;
    p.fall_distance = 15.0;
    p.move_entity_with_heading(0.0, 0.98, &world);

    // Ladder resets fall_distance = 0.0 and clamps motion_y to -0.15 BEFORE move_entity;
    // descending -0.15 during move_entity then adds 0.15 in updateFallState (reset next tick).
    assert!((p.fall_distance - 0.15_f32).abs() < 1e-6);
    assert!(p.is_collided_horizontally);
    // After motion_y = 0.2 -> gravity (0.2 - 0.08) * 0.9800000190734863
    let expected_my = (0.2 - 0.08) * 0.9800000190734863;
    assert!((p.motion_y - expected_my).abs() < 1e-12);
    // X was clamped to 0.15F before move_entity, then multiplied by 0.91F
    let expected_mx = (0.15_f32 as f64) * (0.91_f32 as f64);
    assert!((p.motion_x - expected_mx).abs() < 1e-12);
}

#[test]
fn slime_block_fall_bounce_zero_fall_damage_and_sneak_suppression() {
    let slime_world = TestWorld::flat_floor(64, SLIME_SLIPPERINESS);

    // 1) Multi-tick fall from 10 blocks above Slime Block without sneaking:
    //    impacts with fall_distance > 3, takes 0 fall damage (BlockSlime.onFallenUpon),
    //    bounces with motion_y = -prev_motion_y, and launches cleanly upward on the next tick.
    let mut bouncer = PlayerPhysicsState::new(0.5, 74.0, 0.5, 0.0, 0.0);
    let mut impacted = false;
    let mut peak_after_bounce = 64.0_f64;
    for _ in 0..40 {
        let pre_vy = bouncer.motion_y;
        bouncer.tick(PlayerInput::default(), &slime_world);
        if !impacted && bouncer.on_ground {
            impacted = true;
            assert_eq!(bouncer.fall_distance, 0.0);
            assert_eq!(
                bouncer.last_fall_damage, 0.0,
                "landing on Slime Block without sneaking must deal 0 fall damage"
            );
            // After BlockSlime.onLanded flips motion_y = -pre_vy, moveEntityWithHeading applies
            // (motion_y - 0.08) * 0.9800000190734863
            let expected_post_vy = (-pre_vy - 0.08) * 0.9800000190734863;
            assert!(
                (bouncer.motion_y - expected_post_vy).abs() < 1e-12,
                "expected post-bounce vy={expected_post_vy}, got {}",
                bouncer.motion_y
            );
        } else if impacted && bouncer.pos_y > peak_after_bounce {
            peak_after_bounce = bouncer.pos_y;
        }
    }
    assert!(impacted, "player should have impacted the slime floor");
    assert!(
        peak_after_bounce > 69.0,
        "slime bounce should launch player high back into the air, peak={peak_after_bounce}"
    );

    // 2) Same 10-block fall onto Slime Block WHILE sneaking:
    //    suppresses bounce (stays at y=64.0) and takes normal fall damage (ceil(10 - 3) = 7).
    let mut sneaker = PlayerPhysicsState::new(0.5, 74.0, 0.5, 0.0, 0.0);
    let sneak_input = PlayerInput {
        sneak: true,
        ..Default::default()
    };
    let mut sneak_impact_damage = 0.0_f32;
    for _ in 0..25 {
        sneaker.tick(sneak_input, &slime_world);
        if sneaker.last_fall_damage > 0.0 {
            sneak_impact_damage = sneaker.last_fall_damage;
        }
    }
    assert!(sneaker.on_ground);
    assert!((sneaker.pos_y - 64.0).abs() < 1e-12);
    assert!(
        sneak_impact_damage >= 7.0,
        "sneaking onto slime from 10 blocks must incur full fall damage, got {sneak_impact_damage}"
    );

    // 3) Flying player skimming slime does NOT trigger sticky walk slowdown (`canTriggerWalking()`).
    let mut flyer = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    flyer.is_flying = true;
    flyer.on_ground = true;
    flyer.motion_x = 0.2;
    flyer.motion_y = -0.05;
    flyer.move_entity(flyer.motion_x, flyer.motion_y, 0.0, &slime_world);
    assert!((flyer.motion_x - 0.2).abs() < 1e-12);
}

#[test]
fn slime_block_walking_is_slower_than_normal_ground() {
    let normal_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    let slime_world = TestWorld::flat_floor(64, SLIME_SLIPPERINESS);

    let mut p_norm = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    let mut p_slime = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    settle_on_ground(&mut p_norm, &normal_world);
    p_slime.on_ground = true;

    let walk = PlayerInput {
        forward: true,
        ..Default::default()
    };
    for _ in 0..30 {
        p_norm.tick(walk, &normal_world);
        p_slime.tick(walk, &slime_world);
    }
    assert!(
        p_slime.pos_z < p_norm.pos_z * 0.65,
        "sticky slime walk ({}) must be significantly slower than normal walk ({})",
        p_slime.pos_z,
        p_norm.pos_z
    );
}

#[test]
fn soul_sand_sinks_and_dampens_walking_speed() {
    let normal_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    // Soul sand blocks spanning z = -2..20 with exact 1.8.9 height 0.875 (`1.0 - 0.125F`)
    let mut soul_world = TestWorld::empty();
    for z in -2..20 {
        soul_world.add_box(Aabb::from_raw(0.0, 63.0, z as f64, 1.0, 63.875, (z + 1) as f64));
    }

    let mut p_norm = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    settle_on_ground(&mut p_norm, &normal_world);

    let mut p_soul = PlayerPhysicsState::new(0.5, 64.5, 0.5, 0.0, 0.0);
    for _ in 0..10 {
        p_soul.tick(PlayerInput::default(), &soul_world);
    }
    assert!(p_soul.on_ground);
    assert!(
        (p_soul.pos_y - 63.875).abs() < 1e-12,
        "player feet must sink 0.125 into soul sand (y=63.875), got {}",
        p_soul.pos_y
    );

    let walk = PlayerInput {
        forward: true,
        ..Default::default()
    };
    let norm_start = p_norm.pos_z;
    let soul_start = p_soul.pos_z;
    for _ in 0..20 {
        p_norm.tick(walk, &normal_world);
        p_soul.tick(walk, &soul_world);
    }
    let norm_dist = p_norm.pos_z - norm_start;
    let soul_dist = p_soul.pos_z - soul_start;
    // Analytical 1.8.9 steady-state ratio on single soul sand:
    // (1 - 0.546) / (1 - 0.4 * 0.546) = 0.454 / 0.7816 ~= 0.581 (slightly lower when straddling)
    assert!(
        soul_dist < norm_dist * 0.60,
        "soul sand 0.4x drag ({soul_dist}) must drastically slow walking vs normal ({norm_dist})"
    );
}

#[test]
fn cobweb_snares_vertical_and_horizontal_motion_and_prevents_fall_damage() {
    // Cobweb spanning z=0..2 suspended above solid ground at y=64..65
    let mut world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    world.web_boxes.push(Aabb::new(0.0, 64.0, 0.0, 1.0, 65.0, 2.0));

    // Fall into cobweb with high downward speed and large accumulated fall_distance
    let mut p = PlayerPhysicsState::new(0.5, 65.2, 0.2, 0.0, 0.0);
    p.motion_y = -1.0;
    p.motion_z = 0.4;
    p.fall_distance = 18.0;

    // Tick 1: enters cobweb -> doBlockCollisions calls set_in_web(), resetting fall_distance=0
    p.tick(
        PlayerInput {
            forward: true,
            ..Default::default()
        },
        &world,
    );
    assert!(p.is_in_web);
    assert_eq!(p.fall_distance, 0.0);
    assert_eq!(p.last_fall_damage, 0.0);

    // Tick 2: inside cobweb -> move_entity scales XZ by 0.25 and Y by 0.05000000074505806,
    // and zeroes motion_x/y/z immediately.
    let prev_y = p.pos_y;
    let prev_z = p.pos_z;
    let pre_vy = p.motion_y;
    p.tick(
        PlayerInput {
            forward: true,
            ..Default::default()
        },
        &world,
    );
    let dy = prev_y - p.pos_y;
    let dz = p.pos_z - prev_z;
    assert!(
        (dy - (-pre_vy * 0.05000000074505806)).abs() < 1e-12,
        "cobweb must scale vertical drop by exact 0.05000000074505806, got dy={dy}"
    );
    assert!(
        dz < 0.12 && p.motion_z == 0.0,
        "cobweb must scale horizontal movement by 0.25 and zero velocity, dz={dz}, vz={}",
        p.motion_z
    );
    assert_eq!(p.fall_distance, 0.0);
    assert_eq!(p.last_fall_damage, 0.0);

    // Tick 3: steady-state walking inside cobweb (starting from zeroed velocity) barely creeps
    let prev_z2 = p.pos_z;
    p.tick(
        PlayerInput {
            forward: true,
            ..Default::default()
        },
        &world,
    );
    let dz_steady = p.pos_z - prev_z2;
    assert!(
        dz_steady < 0.03,
        "steady-state cobweb creep must be < 0.03 b/tick, got {dz_steady}"
    );
    assert_eq!(p.fall_distance, 0.0);
    assert_eq!(p.last_fall_damage, 0.0);
}

#[test]
fn ice_and_packed_ice_exact_098_slipperiness_decay_rate() {
    // Both BlockIce (79) and BlockPackedIce (174) use ICE_SLIPPERINESS = 0.98F
    let ice_world = TestWorld::flat_floor(64, ICE_SLIPPERINESS);
    let slime_world = TestWorld::flat_floor(64, SLIME_SLIPPERINESS);
    let stone_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);

    let mut p_ice = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    let mut p_slime = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    let mut p_stone = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    settle_on_ground(&mut p_ice, &ice_world);
    p_slime.on_ground = true;
    settle_on_ground(&mut p_stone, &stone_world);

    // Give each identical initial horizontal velocity and coast 1 tick with no input
    p_ice.motion_z = 0.5;
    p_slime.motion_z = 0.5;
    p_slime.motion_y = -0.2; // |vy| >= 0.1 so slime sticky drag does not trigger
    p_stone.motion_z = 0.5;

    p_ice.tick(PlayerInput::default(), &ice_world);
    p_slime.tick(PlayerInput::default(), &slime_world);
    p_stone.tick(PlayerInput::default(), &stone_world);

    // Exact 1.8.9 friction = slipperiness * 0.91F
    let expected_ice = 0.5 * ((ICE_SLIPPERINESS * 0.91_f32) as f64); // 0.8918F
    let expected_slime = 0.5 * ((SLIME_SLIPPERINESS * 0.91_f32) as f64); // 0.728F
    let expected_stone = 0.5 * ((DEFAULT_SLIPPERINESS * 0.91_f32) as f64); // 0.546F

    assert!(
        (p_ice.motion_z - expected_ice).abs() < 1e-12,
        "expected ice coast vz={expected_ice}, got {}",
        p_ice.motion_z
    );
    assert!(
        (p_slime.motion_z - expected_slime).abs() < 1e-12,
        "expected slime coast vz={expected_slime}, got {}",
        p_slime.motion_z
    );
    assert!(
        (p_stone.motion_z - expected_stone).abs() < 1e-12,
        "expected stone coast vz={expected_stone}, got {}",
        p_stone.motion_z
    );
}

// --- Wave 7 audit regression tests ---

struct FlowAndBlockWorld {
    base: TestWorld,
    flow_vector: Option<(f64, f64, f64)>,
    soul_sand_override: Option<bool>,
    normal_cubes: Vec<(i32, i32, i32)>,
    use_explicit_normal_cubes: bool,
}

impl FlowAndBlockWorld {
    fn new(base: TestWorld) -> Self {
        Self {
            base,
            flow_vector: None,
            soul_sand_override: None,
            normal_cubes: Vec::new(),
            use_explicit_normal_cubes: false,
        }
    }
}

impl PhysicsWorld for FlowAndBlockWorld {
    fn collect_block_aabbs(&self, query: Aabb, out: &mut Vec<Aabb>) {
        self.base.collect_block_aabbs(query, out);
    }

    fn block_slipperiness(&self, x: i32, y: i32, z: i32) -> f32 {
        self.base.block_slipperiness(x, y, z)
    }

    fn is_chunk_loaded(&self, x: i32, z: i32) -> bool {
        self.base.is_chunk_loaded(x, z)
    }

    fn is_in_water(&self, bb: Aabb) -> bool {
        self.base.is_in_water(bb)
    }

    fn is_in_lava(&self, bb: Aabb) -> bool {
        self.base.is_in_lava(bb)
    }

    fn is_on_ladder(&self, x: i32, y: i32, z: i32) -> bool {
        self.base.is_on_ladder(x, y, z)
    }

    fn is_in_web(&self, bb: Aabb) -> bool {
        self.base.is_in_web(bb)
    }

    fn water_flow_vector_in_aabb(&self, _bb: Aabb) -> Option<(f64, f64, f64)> {
        self.flow_vector
    }

    fn is_soul_sand_at(&self, _x: i32, _y: i32, _z: i32) -> Option<bool> {
        self.soul_sand_override
    }

    fn is_normal_cube_at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        if self.use_explicit_normal_cubes {
            Some(self.normal_cubes.contains(&(x, y, z)))
        } else {
            None
        }
    }
}

#[test]
fn water_current_push_applies_0_014_normalized_flow_on_main_and_entry_ticks() {
    // [E-P0-5] Unnormalized flow (3, 0, 4) -> normalized (0.6, 0.0, 0.8) * 0.014
    let mut base = TestWorld::empty();
    base.water_boxes.push(Aabb::new(-10.0, 60.0, -10.0, 10.0, 66.0, 10.0));
    let mut world = FlowAndBlockWorld::new(base);
    world.flow_vector = Some((3.0, 0.0, 4.0));

    // 1. Main tick push when not flying
    let mut p = PlayerPhysicsState::new(0.5, 63.0, 0.5, 0.0, 0.0);
    p.handle_water_movement(&world);
    assert!(p.in_water);
    assert!((p.motion_x - 0.6 * 0.014).abs() < 1e-9);
    assert!((p.motion_y - 0.0).abs() < 1e-12);
    assert!((p.motion_z - 0.8 * 0.014).abs() < 1e-9);

    // 2. Flying player is NOT pushed by water current (EntityPlayer.isPushedByWater)
    let mut flying = PlayerPhysicsState::new(0.5, 63.0, 0.5, 0.0, 0.0);
    flying.is_flying = true;
    flying.handle_water_movement(&world);
    assert!(flying.in_water);
    assert_eq!(flying.motion_x, 0.0);
    assert_eq!(flying.motion_z, 0.0);

    // 3. Water-entry tick inside update_fall_state (falling from air into flowing water)
    let mut entry_base = TestWorld::empty();
    entry_base
        .water_boxes
        .push(Aabb::new(-10.0, 60.0, -10.0, 10.0, 64.0, 10.0));
    let mut entry_world = FlowAndBlockWorld::new(entry_base);
    entry_world.flow_vector = Some((1.0, 0.0, 0.0));

    // Start just above water so tick-start handle_water_movement sees air, then move_entity enters water
    let mut diver = PlayerPhysicsState::new(0.5, 64.5, 0.5, 0.0, 0.0);
    diver.motion_y = -1.0;
    diver.fall_distance = 5.0;
    diver.tick(PlayerInput::default(), &entry_world);
    assert!(
        diver.in_water,
        "diver must enter water during move_entity/update_fall_state"
    );
    // handle_water_movement reset the 5.0 fall_distance to 0.0 before super.updateFallState
    // added -y (1.0) on this airborne entry tick (matching EntityLivingBase.updateFallState)
    assert!(
        (diver.fall_distance - 1.0).abs() < 1e-6,
        "expected fall_distance reset from 5.0 to 0.0 then +1.0, got {}",
        diver.fall_distance
    );
    // After entry push (+0.014 in X) and air friction (0.91) applied in move_entity_with_heading
    let expected_vx = 0.014 * (0.91_f32 as f64);
    assert!(
        (diver.motion_x - expected_vx).abs() < 1e-9,
        "water-entry tick must apply 0.014 flow push, expected {expected_vx}, got {}",
        diver.motion_x
    );
}

#[test]
fn sleeping_suppresses_is_sneaking_eye_height_and_sneak_packets() {
    // [E-P0-9] EntityPlayerSP.isSneaking() == sneaking && !sleeping
    let mut p = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    assert!(!p.sleeping);
    p.sneaking = true;
    assert!(p.is_sneaking());
    assert!((p.eye_height() - 1.54_f32).abs() < 1e-6);

    let pkts1 = p.build_walking_packets();
    assert!(pkts1.contains(&WalkingPacket::EntityAction(EntityAction::StartSneaking)));

    // Entering bed suppresses is_sneaking() even while sneaking key flag is set,
    // and sets eye_height() to exact vanilla 0.2F (EntityPlayer.java:1646-1648).
    p.sleeping = true;
    assert!(!p.is_sneaking());
    assert!((p.eye_height() - 0.2_f32).abs() < 1e-6);

    let pkts2 = p.build_walking_packets();
    assert!(pkts2.contains(&WalkingPacket::EntityAction(EntityAction::StopSneaking)));
}

#[test]
fn eight_layer_snow_does_not_trigger_soul_sand_slowdown() {
    // [E-P1-1] 8-layer snow has 0.875 collision height just like Soul Sand,
    // but is_soul_sand_at() == Some(false) must prevent 0.4x slowdown!
    let mut snow_base = TestWorld::empty();
    snow_base.add_box(Aabb::new(-10.0, 63.0, -10.0, 10.0, 63.875, 10.0));
    let mut snow_world = FlowAndBlockWorld::new(snow_base);
    snow_world.soul_sand_override = Some(false);

    let mut soul_base = TestWorld::empty();
    soul_base.add_box(Aabb::new(-10.0, 63.0, -10.0, 10.0, 63.875, 10.0));
    let mut soul_world = FlowAndBlockWorld::new(soul_base);
    soul_world.soul_sand_override = Some(true);

    let normal_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);

    let mut p_snow = PlayerPhysicsState::new(0.5, 64.5, 0.5, 0.0, 0.0);
    let mut p_soul = PlayerPhysicsState::new(0.5, 64.5, 0.5, 0.0, 0.0);
    let mut p_norm = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    for _ in 0..10 {
        p_snow.tick(PlayerInput::default(), &snow_world);
        p_soul.tick(PlayerInput::default(), &soul_world);
    }
    settle_on_ground(&mut p_norm, &normal_world);

    let walk = PlayerInput {
        forward: true,
        ..Default::default()
    };
    let z_snow0 = p_snow.pos_z;
    let z_soul0 = p_soul.pos_z;
    let z_norm0 = p_norm.pos_z;
    for _ in 0..20 {
        p_snow.tick(walk, &snow_world);
        p_soul.tick(walk, &soul_world);
        p_norm.tick(walk, &normal_world);
    }

    let d_snow = p_snow.pos_z - z_snow0;
    let d_soul = p_soul.pos_z - z_soul0;
    let d_norm = p_norm.pos_z - z_norm0;
    assert!(
        (d_snow - d_norm).abs() < 1e-6,
        "8-layer snow (is_soul_sand_at=Some(false)) must walk at normal speed: snow={d_snow}, norm={d_norm}"
    );
    assert!(
        d_soul < d_snow * 0.60,
        "true soul sand (is_soul_sand_at=Some(true)) must slow down: soul={d_soul}, snow={d_snow}"
    );
}

#[test]
fn push_out_of_blocks_pushes_toward_nearest_open_face_and_respects_no_clip() {
    // [E-P1-2] Solid block at (0, 64, 0); all 4 cardinal neighbors open
    let mut world = FlowAndBlockWorld::new(TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS));
    world.use_explicit_normal_cubes = true;
    world.normal_cubes.push((0, 64, 0));

    let push = 0.1_f32 as f64;

    // Closest to west (-X): d0 = 0.2, d1 = 0.5 -> motion_x = -0.1F
    let mut p = PlayerPhysicsState::new(0.2, 64.0, 0.5, 0.0, 0.0);
    p.push_out_of_blocks(0.2, 64.5, 0.5, &world);
    assert!((p.motion_x - (-push)).abs() < 1e-12);
    assert_eq!(p.motion_z, 0.0);

    // Closest to east (+X): d0 = 0.85 -> 1 - d0 = 0.15 -> motion_x = +0.1F
    let mut p_east = PlayerPhysicsState::new(0.85, 64.0, 0.5, 0.0, 0.0);
    p_east.push_out_of_blocks(0.85, 64.5, 0.5, &world);
    assert!((p_east.motion_x - push).abs() < 1e-12);

    // Closest to north (-Z): d1 = 0.1 -> motion_z = -0.1F
    let mut p_north = PlayerPhysicsState::new(0.5, 64.0, 0.1, 0.0, 0.0);
    p_north.push_out_of_blocks(0.5, 64.5, 0.1, &world);
    assert!((p_north.motion_z - (-push)).abs() < 1e-12);

    // Closest to south (+Z): d1 = 0.9 -> 1 - d1 = 0.1 -> motion_z = +0.1F
    let mut p_south = PlayerPhysicsState::new(0.5, 64.0, 0.9, 0.0, 0.0);
    p_south.push_out_of_blocks(0.5, 64.5, 0.9, &world);
    assert!((p_south.motion_z - push).abs() < 1e-12);

    // Blocked west & north -> chooses nearest remaining open face (east vs south)
    world.normal_cubes.push((-1, 64, 0)); // block west
    world.normal_cubes.push((0, 64, -1)); // block north
    let mut p_blocked = PlayerPhysicsState::new(0.2, 64.0, 0.5, 0.0, 0.0);
    p_blocked.push_out_of_blocks(0.2, 64.5, 0.5, &world);
    // east dist = 0.8, south dist = 0.5 -> pushes south (+Z)
    assert!((p_blocked.motion_z - push).abs() < 1e-12);

    // no_clip disables pushOutOfBlocks
    let mut p_noclip = PlayerPhysicsState::new(0.2, 64.0, 0.5, 0.0, 0.0);
    p_noclip.no_clip = true;
    p_noclip.push_out_of_blocks(0.2, 64.5, 0.5, &world);
    assert_eq!(p_noclip.motion_x, 0.0);
    assert_eq!(p_noclip.motion_z, 0.0);

    // Full tick() invokes push_out_of_blocks across all 4 corners and displaces embedded player:
    // At pos_x=0.95, west corners are at x=0.74 (east dist 0.26 < north/south dist 0.29) -> +0.1F in X
    let mut tick_world = FlowAndBlockWorld::new(TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS));
    tick_world.use_explicit_normal_cubes = true;
    tick_world.normal_cubes.push((0, 64, 0));
    let mut p_tick = PlayerPhysicsState::new(0.95, 64.0, 0.5, 0.0, 0.0);
    p_tick.on_ground = true;
    p_tick.tick(PlayerInput::default(), &tick_world);
    assert!(
        p_tick.pos_x > 0.95,
        "tick() pushOutOfBlocks must push player out toward +X, got pos_x={}",
        p_tick.pos_x
    );
}

#[test]
fn riding_guards_creative_flight_slime_slowdown_and_walking_packets() {
    // 1. EntityPlayer.java:1290: creative flight drag/speed skipped while riding
    let world = TestWorld::empty();
    let mut riding_fly = PlayerPhysicsState::new(0.0, 70.0, 0.0, 0.0, 0.0);
    riding_fly.is_flying = true;
    riding_fly.is_riding = true;
    riding_fly.motion_y = 0.0;
    riding_fly.player_move_entity_with_heading(0.0, 0.0, &world);
    // Should fall with normal gravity (-0.08 * 0.98) rather than preserving motion_y * 0.6 (= 0.0)
    assert!(
        riding_fly.motion_y < -0.05,
        "riding while is_flying must not run creative flight branch, got motion_y={}",
        riding_fly.motion_y
    );

    // 2. Entity.java:577: slime walking slowdown skipped while riding
    let slime_world = TestWorld::flat_floor(64, SLIME_SLIPPERINESS);
    let mut p_walk = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p_walk.on_ground = true;
    p_walk.motion_x = 0.2;
    p_walk.move_entity(0.2, -0.05, 0.0, &slime_world);

    let mut p_ride = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
    p_ride.on_ground = true;
    p_ride.is_riding = true;
    p_ride.motion_x = 0.2;
    p_ride.move_entity(0.2, -0.05, 0.0, &slime_world);
    assert!(
        p_walk.motion_x < 0.1 && (p_ride.motion_x - 0.2).abs() < 1e-9,
        "slime slowdown should apply only when !is_riding: walk={}, ride={}",
        p_walk.motion_x,
        p_ride.motion_x
    );

    // 3. EntityPlayerSP.java:149-171: riding emits C06 (motionX, -999.0, motionZ, yaw, pitch, onGround)
    // and does NOT update last_reported_pos or reset position_update_ticks
    let mut p_pkt = PlayerPhysicsState::new(10.0, 64.0, 20.0, 45.0, -15.0);
    p_pkt.sync_last_reported();
    p_pkt.set_position(15.0, 66.0, 25.0);
    p_pkt.yaw = 90.0;
    p_pkt.pitch = 10.0;
    p_pkt.motion_x = 0.25;
    p_pkt.motion_z = -0.125;
    p_pkt.on_ground = false;
    p_pkt.is_riding = true;
    p_pkt.position_update_ticks = 5;

    let pkts = p_pkt.build_walking_packets();
    assert_eq!(
        pkts,
        vec![WalkingPacket::PositionLook {
            x: 0.25,
            y: -999.0,
            z: -0.125,
            yaw: 90.0,
            pitch: 10.0,
            on_ground: false,
        }]
    );
    assert_eq!(p_pkt.last_reported_pos_x, 10.0);
    assert_eq!(p_pkt.last_reported_pos_y, 64.0);
    assert_eq!(p_pkt.last_reported_pos_z, 20.0);
    assert_eq!(p_pkt.position_update_ticks, 6);
    assert_eq!(p_pkt.last_reported_yaw, 90.0);
    assert_eq!(p_pkt.last_reported_pitch, 10.0);
}

#[test]
fn fence_fallback_checks_block_below_when_under_block_is_air() {
    // Fence-like block at y=63 with 1.5-tall AABB [63.0, 64.5] and slime slipperiness
    // (to observe which block y was queried by move_entity).
    struct FenceProbeWorld {
        fence_box: Aabb,
    }
    impl PhysicsWorld for FenceProbeWorld {
        fn collect_block_aabbs(&self, query: Aabb, out: &mut Vec<Aabb>) {
            if self.fence_box.intersects(&query) {
                out.push(self.fence_box);
            }
        }
        fn block_slipperiness(&self, _x: i32, y: i32, _z: i32) -> f32 {
            if y == 63 {
                SLIME_SLIPPERINESS
            } else {
                DEFAULT_SLIPPERINESS
            }
        }
    }
    let world = FenceProbeWorld {
        fence_box: Aabb::new(-5.0, 63.0, -5.0, 5.0, 64.5, 5.0),
    };
    // Player standing on top of fence at y = 64.5: floor(64.5 - 0.2) = 64 (air),
    // so Entity.java:556-562 falls back to y - 1 = 63 (the fence block).
    let mut p = PlayerPhysicsState::new(0.5, 64.5, 0.5, 0.0, 0.0);
    p.motion_x = 0.2;
    p.move_entity(0.2, -0.05, 0.0, &world);
    assert!(p.on_ground);
    // Because block y=63 had SLIME_SLIPPERINESS, slowdown confirms y-1 fallback ran!
    assert!(
        p.motion_x < 0.1,
        "expected y-1 fence fallback to query y=63, got motion_x={}",
        p.motion_x
    );
}

#[test]
fn entity_push_boat_solid_aabb_and_moving_piston_push() {
    // 1. Entity.applyEntityCollision exact push & boat suppression
    let mut vel = [0.0; 3];
    apply_entity_push_189([1.0, 64.0, 0.0], &mut vel, [0.5, 64.0, 0.0], false);
    assert!(vel[0] > 0.0, "expected +X push away from other entity");
    assert_eq!(vel[1], 0.0);
    assert_eq!(vel[2], 0.0);

    // Boat entity does not apply soft push
    let mut boat_vel = [0.0; 3];
    apply_entity_push_189([1.0, 64.0, 0.0], &mut boat_vel, [0.5, 64.0, 0.0], true);
    assert_eq!(boat_vel, [0.0, 0.0, 0.0]);

    // Below 0.01F threshold -> no push
    let mut tiny_vel = [0.0; 3];
    apply_entity_push_189([0.005, 64.0, 0.0], &mut tiny_vel, [0.0, 64.0, 0.0], false);
    assert_eq!(tiny_vel, [0.0, 0.0, 0.0]);

    // 2. EntityBoat solid top-standing AABB (1.5W x 0.6H)
    let (bmin, bmax) = boat_solid_aabb_189([10.0, 62.0, -4.0]);
    assert_eq!(bmin, [9.25, 62.0, -4.75]);
    assert_eq!(bmax[0], 10.75);
    assert!((bmax[1] - 62.6).abs() < 1e-6);
    assert_eq!(bmax[2], -3.25);

    // 3. Moving piston push & Slime Block velocity launch
    let mut p_pos = [0.5, 64.0, 0.5];
    let mut p_vel = [0.0; 3];
    assert!(resolve_moving_piston_push(
        &mut p_pos,
        &mut p_vel,
        [0.0, 64.0, 0.0],
        [1.0, 64.5, 1.0],
        1, // Up
        true,
    ));
    assert!((p_pos[1] - 64.5).abs() < 1e-12);
    assert_eq!(p_vel, [0.0, 1.0, 0.0]);

    // Non-overlapping -> false and unchanged
    let prev_pos = p_pos;
    let prev_vel = p_vel;
    assert!(!resolve_moving_piston_push(
        &mut p_pos,
        &mut p_vel,
        [0.0, 64.0, 0.0],
        [1.0, 64.5, 1.0],
        1,
        true,
    ));
    assert_eq!(p_pos, prev_pos);
    assert_eq!(p_vel, prev_vel);

    // Non-slime horizontal push does not alter velocity
    let mut h_pos = [0.5, 64.0, 0.5];
    let mut h_vel = [0.0; 3];
    assert!(resolve_moving_piston_push(
        &mut h_pos,
        &mut h_vel,
        [0.0, 64.0, 0.0],
        [0.5, 65.0, 1.0],
        5, // East (+X)
        false,
    ));
    assert!(h_pos[0] > 0.79);
    assert_eq!(h_vel, [0.0, 0.0, 0.0]);
}

#[test]
fn ai_move_speed_no_double_application_and_final_clamp_189() {
    let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);

    // When S20 already includes Speed UUID, setting speed_potion_level must NOT double-multiply
    p.set_movement_speed_attribute(
        BASE_WALK_SPEED,
        &[(PlayerPhysicsState::SPEED_POTION_UUID, SPEED_POTION_MODIFIER, 2)],
    );
    p.speed_potion_level = 1;
    let expected_speed_1 = (BASE_WALK_SPEED * (1.0 + SPEED_POTION_MODIFIER)) as f32;
    assert!((p.ai_move_speed() - expected_speed_1).abs() < 1e-7);

    // Same for Slowness UUID
    p.set_movement_speed_attribute(
        BASE_WALK_SPEED,
        &[(PlayerPhysicsState::SLOWNESS_POTION_UUID, SLOWNESS_POTION_MODIFIER, 2)],
    );
    p.speed_potion_level = 0;
    p.slowness_potion_level = 1;
    let expected_slow_1 = (BASE_WALK_SPEED * (1.0 + SLOWNESS_POTION_MODIFIER)) as f32;
    assert!((p.ai_move_speed() - expected_slow_1).abs() < 1e-7);

    // Vanilla ModifiableAttributeInstance.computeValue() does NOT clamp each op-2 factor individually:
    // two negative op-2 factors multiply to a positive value before the final [0.0, 1024.0] clamp!
    p.set_movement_speed_attribute(BASE_WALK_SPEED, &[]);
    p.speed_potion_level = -6; // 1.0 + 0.2 * -6 = -0.2
    p.slowness_potion_level = 7; // 1.0 - 0.15 * 7 = -0.05
    let expected_double_neg =
        (BASE_WALK_SPEED * (1.0 + SPEED_POTION_MODIFIER * (-6.0)) * (1.0 + SLOWNESS_POTION_MODIFIER * 7.0)) as f32;
    assert!(expected_double_neg > 0.0);
    assert!((p.ai_move_speed() - expected_double_neg).abs() < 1e-7);
}

#[test]
fn sleeping_blocks_living_update_movement_and_jumping_189() {
    let world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    let mut p = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    settle_on_ground(&mut p, &world);
    p.sleeping = true;

    p.tick(
        PlayerInput {
            forward: true,
            left: true,
            jump: true,
            ..Default::default()
        },
        &world,
    );
    assert_eq!(p.move_forward, 0.0);
    assert_eq!(p.move_strafing, 0.0);
    assert!(!p.is_jumping);
    assert!(p.on_ground);
    assert!((p.pos_x - 0.5).abs() < 1e-12);
    assert!((p.pos_y - 64.0).abs() < 1e-12);
    assert!((p.pos_z - 0.5).abs() < 1e-12);
}

#[test]
fn moving_piston_push_189_slime_launch_and_collision_checked_push() {
    // 1. Extending slime block ONLY sets velocity without teleporting position
    let world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    let mut p_slime = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    assert!(p_slime.resolve_moving_piston_push_189(
        &world,
        [0.0, 64.0, 0.0],
        [1.0, 64.5, 1.0],
        1,    // Up
        true, // extending
        true, // is_slime
        0.5,
    ));
    assert!(
        (p_slime.pos_y - 64.0).abs() < 1e-12,
        "slime extending must not teleport position"
    );
    assert_eq!(p_slime.motion_y, 1.0);

    // 2. Retracting slime block (extending == false) pushes via move_entity, NOT velocity launch
    let mut p_retract = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    assert!(p_retract.resolve_moving_piston_push_189(
        &world,
        [0.0, 64.0, 0.0],
        [1.0, 64.5, 1.0],
        5,     // East (+X)
        false, // retracting
        true,  // is_slime
        0.5,
    ));
    assert!((p_retract.pos_x - (0.5 + 0.5625)).abs() < 1e-12);
    assert_eq!(p_retract.motion_x, 0.0);

    // 3. Non-slime push into a solid wall stops at wall face (no clipping!)
    let mut wall_world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    wall_world.add_box(Aabb::unit_block(1, 64, 0));
    wall_world.add_box(Aabb::unit_block(1, 65, 0));
    let mut p_wall = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    assert!(p_wall.resolve_moving_piston_push_189(
        &wall_world,
        [0.0, 64.0, 0.0],
        [0.5, 65.0, 1.0],
        5,     // East (+X)
        true,  // extending
        false, // non-slime
        0.5,
    ));
    // Player half-width is (PLAYER_WIDTH / 2.0) as f64, wall starts at x=1.0!
    assert!(
        (p_wall.pos_x - (1.0 - (PLAYER_WIDTH / 2.0) as f64)).abs() < 1e-12,
        "must stop at wall x=1.0, got {}",
        p_wall.pos_x
    );
}

#[test]
fn tick_with_extra_aabbs_collides_with_solid_boat_on_all_faces() {
    let world = TestWorld::flat_floor(64, DEFAULT_SLIPPERINESS);
    let (bmin, bmax) = boat_solid_aabb_189([0.5, 64.0, 2.0]);
    let boat_bb = Aabb::new(bmin[0], bmin[1], bmin[2], bmax[0], bmax[1], bmax[2]);

    // 1. Falling onto boat deck lands at boat top (64.6)
    let mut p_top = PlayerPhysicsState::new(0.5, 65.5, 2.0, 0.0, 0.0);
    for _ in 0..15 {
        p_top.tick_with_extra_aabbs(PlayerInput::default(), &world, &[boat_bb]);
    }
    assert!(p_top.on_ground);
    assert!((p_top.pos_y - bmax[1]).abs() < 1e-6);

    // 2. Walking horizontally into side of boat (when step_height = 0) is blocked by boat front face
    let mut p_side = PlayerPhysicsState::new(0.5, 64.0, 0.5, 0.0, 0.0);
    p_side.step_height = 0.0;
    settle_on_ground(&mut p_side, &world);
    for _ in 0..20 {
        p_side.tick_with_extra_aabbs(
            PlayerInput {
                forward: true,
                ..Default::default()
            },
            &world,
            &[boat_bb],
        );
    }
    assert!(p_side.is_collided_horizontally);
    assert!((p_side.bb.max_z - bmin[2]).abs() < 1e-9);
}

#[test]
fn pass1_non_current_view_skips_position_sync_and_riding_timers_tick() {
    let mut p = PlayerPhysicsState::new(10.0, 64.0, 20.0, 45.0, 10.0);
    // First view-entity packet establishes baseline reported state
    let pkts_view = p.build_walking_packets_for_view(true);
    assert!(!pkts_view.is_empty());
    let saved_ticks = p.position_update_ticks;

    // Move player while NOT current view entity (Spectator camera): must NOT send packets or advance counter!
    p.pos_x += 5.0;
    p.yaw += 30.0;
    let pkts_camera = p.build_walking_packets_for_view(false);
    assert!(pkts_camera.is_empty());
    assert_eq!(p.position_update_ticks, saved_ticks);

    // Returning to view entity MUST detect the delta and emit PlayerPosLook!
    let pkts_back = p.build_walking_packets_for_view(true);
    assert_eq!(pkts_back.len(), 1);

    // Riding/sleeping timer tick updates sprint_toggle_timer & sprinting_ticks_left without moving
    p.sprint_toggle_timer = 5;
    p.sprinting_ticks_left = 4;
    let x_before = p.pos_x;
    p.tick_riding_or_sleeping_timers(PlayerInput::default());
    assert_eq!(p.sprint_toggle_timer, 4);
    assert_eq!(p.sprinting_ticks_left, 3);
    assert_eq!(p.pos_x, x_before);
}

/// Exact vanilla 1.8.9 `Entity.applyEntityCollision(Entity)` horizontal separation push
/// (`Entity.java:955-986`).
///
/// Computes the horizontal push vector away from `other_pos` and adds it to `player_vel` when
/// `!other_is_boat` (boats use a solid collision AABB via [`boat_solid_aabb_189`] instead).
fn apply_entity_push_189(player_pos: [f64; 3], player_vel: &mut [f64; 3], other_pos: [f64; 3], other_is_boat: bool) {
    let mut dx = player_pos[0] - other_pos[0];
    let mut dz = player_pos[2] - other_pos[2];
    let mut d2 = dx.abs().max(dz.abs());
    if d2 >= 0.009999999776482582 {
        d2 = (d2.sqrt() as f32) as f64;
        dx /= d2;
        dz /= d2;
        let d3 = (1.0 / d2).min(1.0);
        dx *= d3;
        dz *= d3;
        dx *= 0.05000000074505806;
        dz *= 0.05000000074505806;
        if !other_is_boat {
            player_vel[0] += dx;
            player_vel[2] += dz;
        }
    }
}

/// Resolves moving piston push and Slime Block (`165`) velocity launch against a standing player
/// (`TileEntityPiston.java:80-115, 130-150`).
///
/// If the player's standing AABB overlaps `[piston_aabb_min, piston_aabb_max]`, pushes `player_pos`
/// out along `facing` (`0=Down, 1=Up, 2=North, 3=South, 4=West, 5=East`), sets the matching axis
/// velocity to `±1.0` when `is_slime` is `true`, and returns `true`. Returns `false` if not
/// overlapping or if `facing > 5`.
fn resolve_moving_piston_push(
    player_pos: &mut [f64; 3],
    player_vel: &mut [f64; 3],
    piston_aabb_min: [f64; 3],
    piston_aabb_max: [f64; 3],
    facing: u8,
    is_slime: bool,
) -> bool {
    if facing > 5 {
        return false;
    }
    let player_bb = Aabb::for_entity(player_pos[0], player_pos[1], player_pos[2], PLAYER_WIDTH, PLAYER_HEIGHT);
    let piston_bb = Aabb::new(
        piston_aabb_min[0],
        piston_aabb_min[1],
        piston_aabb_min[2],
        piston_aabb_max[0],
        piston_aabb_max[1],
        piston_aabb_max[2],
    );
    if !player_bb.intersects(&piston_bb) {
        return false;
    }

    match facing {
        0 => {
            player_pos[1] += piston_bb.min_y - player_bb.max_y;
            if is_slime {
                player_vel[1] = -1.0;
            }
        }
        1 => {
            player_pos[1] += piston_bb.max_y - player_bb.min_y;
            if is_slime {
                player_vel[1] = 1.0;
            }
        }
        2 => {
            player_pos[2] += piston_bb.min_z - player_bb.max_z;
            if is_slime {
                player_vel[2] = -1.0;
            }
        }
        3 => {
            player_pos[2] += piston_bb.max_z - player_bb.min_z;
            if is_slime {
                player_vel[2] = 1.0;
            }
        }
        4 => {
            player_pos[0] += piston_bb.min_x - player_bb.max_x;
            if is_slime {
                player_vel[0] = -1.0;
            }
        }
        5 => {
            player_pos[0] += piston_bb.max_x - player_bb.min_x;
            if is_slime {
                player_vel[0] = 1.0;
            }
        }
        _ => return false,
    }

    true
}
