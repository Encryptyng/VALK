use super::damage::{calc_raw_epf, compute_final_damage, compute_final_damage_deterministic, roll_epf_deterministic};
use super::explosion::blast_protection_knockback_scale;
use super::items::try_merge_items;
use super::xp::xp_texture_index;
use super::*;
use std::collections::HashMap;

// ------------------------------------------------------------------------
// Test World Helpers
// ------------------------------------------------------------------------

struct FlatWorld {
    floor_y: i32,
    slipperiness: f32,
    slime_floor: bool,
    lava_blocks: Vec<BlockPos>,
    full_cubes: Vec<BlockPos>,
}

impl FlatWorld {
    fn new(floor_y: i32) -> Self {
        Self {
            floor_y,
            slipperiness: DEFAULT_SLIPPERINESS,
            slime_floor: false,
            lava_blocks: Vec::new(),
            full_cubes: Vec::new(),
        }
    }
}

impl EntityPhysicsWorld for FlatWorld {
    fn collect_block_aabbs(&self, query: EntityAabb, out: &mut Vec<EntityAabb>) {
        let min_x = floor_double(query.min_x);
        let max_x = floor_double(query.max_x);
        let min_y = floor_double(query.min_y);
        let max_y = floor_double(query.max_y);
        let min_z = floor_double(query.min_z);
        let max_z = floor_double(query.max_z);

        for y in min_y..=max_y {
            if y <= self.floor_y {
                for x in min_x..=max_x {
                    for z in min_z..=max_z {
                        out.push(EntityAabb::unit_block(x, y, z));
                    }
                }
            }
        }
        for &pos in &self.full_cubes {
            let b = EntityAabb::unit_block(pos.x, pos.y, pos.z);
            if b.intersects(&query) {
                out.push(b);
            }
        }
    }

    fn block_slipperiness(&self, _x: i32, y: i32, _z: i32) -> f32 {
        if y == self.floor_y {
            self.slipperiness
        } else {
            DEFAULT_SLIPPERINESS
        }
    }

    fn is_block_full_cube(&self, x: i32, y: i32, z: i32) -> bool {
        y <= self.floor_y || self.full_cubes.contains(&BlockPos::new(x, y, z))
    }

    fn is_block_lava(&self, x: i32, y: i32, z: i32) -> bool {
        self.lava_blocks.contains(&BlockPos::new(x, y, z))
    }

    fn is_block_slime(&self, _x: i32, y: i32, _z: i32) -> bool {
        self.slime_floor && y == self.floor_y
    }
}

#[derive(Default)]
struct BlockMapExplosionWorld {
    blocks: HashMap<BlockPos, (f32, bool)>, // (block_resistance, solid_for_raytrace)
}

impl BlockMapExplosionWorld {
    fn set_solid(&mut self, x: i32, y: i32, z: i32, resistance: f32) {
        self.blocks.insert(BlockPos::new(x, y, z), (resistance, true));
    }

    fn set_liquid(&mut self, x: i32, y: i32, z: i32, resistance: f32) {
        self.blocks.insert(BlockPos::new(x, y, z), (resistance, false));
    }
}

impl ExplosionWorld for BlockMapExplosionWorld {
    fn block_blast_resistance(&self, x: i32, y: i32, z: i32) -> Option<f32> {
        self.blocks.get(&BlockPos::new(x, y, z)).map(|&(r, _)| r)
    }

    fn block_raytrace_aabb(&self, x: i32, y: i32, z: i32) -> Option<EntityAabb> {
        self.blocks.get(&BlockPos::new(x, y, z)).and_then(|&(_, solid)| {
            if solid {
                Some(EntityAabb::unit_block(x, y, z))
            } else {
                None
            }
        })
    }
}

// ------------------------------------------------------------------------
// 1. Dropped Item Physics Tests
// ------------------------------------------------------------------------

#[test]
fn dropped_item_aabb_gravity_drag_and_ice_slipperiness() {
    let mut world = FlatWorld::new(63);
    let mut rng = JavaRandom::new(12345);
    let mut item = DroppedItemEntity::new_stationary(0.5, 70.0, 0.5, ItemStackData::new(1, 0, 1));

    // Exact 0.25 x 0.25 AABB
    assert!((item.bb.max_x - item.bb.min_x - 0.25).abs() < 1e-12);
    assert!((item.bb.max_y - item.bb.min_y - 0.25).abs() < 1e-12);
    assert!((item.bb.max_z - item.bb.min_z - 0.25).abs() < 1e-12);
    assert_eq!(item.pickup_delay, 10);

    // One tick in air: gravity -0.04, then vertical drag 0.98
    item.motion_x = 1.0;
    item.tick(&world, &mut rng);
    assert!(!item.on_ground);
    assert!((item.pos_y - (70.0 - ITEM_GRAVITY)).abs() < 1e-12);
    assert!((item.motion_y - (-ITEM_GRAVITY * ITEM_VERTICAL_DRAG)).abs() < 1e-12);
    assert!((item.motion_x - 0.98_f32 as f64).abs() < 1e-12);
    assert_eq!(item.pickup_delay, 9);

    // Ground friction: default (0.6 * 0.98 = 0.588) vs Ice (0.98 * 0.98 = 0.9604)
    let mut stone_item = DroppedItemEntity::new_stationary(0.5, 64.0, 0.5, ItemStackData::new(1, 0, 1));
    stone_item.motion_x = 1.0;
    stone_item.tick(&world, &mut rng);
    assert!(stone_item.on_ground);
    let expected_stone_drag = (DEFAULT_SLIPPERINESS * ITEM_AIR_DRAG) as f64;
    assert!((stone_item.motion_x - expected_stone_drag).abs() < 1e-12);

    world.slipperiness = ICE_SLIPPERINESS;
    let mut ice_item = DroppedItemEntity::new_stationary(0.5, 64.0, 0.5, ItemStackData::new(1, 0, 1));
    ice_item.motion_x = 1.0;
    ice_item.tick(&world, &mut rng);
    assert!(ice_item.on_ground);
    let expected_ice_drag = (ICE_SLIPPERINESS * ITEM_AIR_DRAG) as f64;
    assert!((ice_item.motion_x - expected_ice_drag).abs() < 1e-12);
    assert!(ice_item.motion_x > stone_item.motion_x);
}

#[test]
fn dropped_item_slime_landing_bounce_and_player_throw_delay() {
    let mut world = FlatWorld::new(63);
    world.slime_floor = true;
    let mut rng = JavaRandom::new(99);

    // Landing on slime triggers BlockSlime.onLanded (motion_y = -motion_y),
    // followed by vertical drag * -0.5 onGround bounce.
    let mut item = DroppedItemEntity::new_stationary(0.5, 64.05, 0.5, ItemStackData::new(4, 0, 1));
    item.motion_y = -0.5;
    item.tick(&world, &mut rng);
    assert!(item.on_ground);
    let expected_y = (0.5 + ITEM_GRAVITY) * ITEM_VERTICAL_DRAG * ITEM_GROUND_BOUNCE;
    assert!((item.motion_y - expected_y).abs() < 1e-12);

    // Player throw has 40-tick pickup delay
    let thrown = DroppedItemEntity::from_player_throw(
        0.0,
        64.0,
        0.0,
        1.62,
        0.0,
        0.0,
        ItemStackData::new(264, 0, 1),
        false,
        Some("Steve".to_string()),
        &mut rng,
    );
    assert_eq!(thrown.pickup_delay, 40);
    assert!(thrown.cannot_pickup());
    assert_eq!(thrown.thrower.as_deref(), Some("Steve"));
}

#[test]
fn dropped_item_despawn_at_6000_ticks() {
    let world = FlatWorld::new(63);
    let mut rng = JavaRandom::new(7);
    let mut item = DroppedItemEntity::new_stationary(0.5, 64.0, 0.5, ItemStackData::new(3, 0, 1));

    for tick in 1..6000 {
        let res = item.tick(&world, &mut rng);
        assert!(!item.is_dead, "item died early at tick {tick}");
        assert!(!res.despawned);
    }
    assert_eq!(item.age, 5999);
    let res = item.tick(&world, &mut rng);
    assert_eq!(item.age, 6000);
    assert!(item.is_dead);
    assert!(res.despawned);
}

#[test]
fn dropped_item_merge_within_half_block_and_rules() {
    let mut a = DroppedItemEntity::new_stationary(0.0, 64.0, 0.0, ItemStackData::new(4, 0, 12));
    a.age = 500;
    a.pickup_delay = 5;

    let mut b = DroppedItemEntity::new_stationary(0.45, 64.0, 0.0, ItemStackData::new(4, 0, 20));
    b.age = 100;
    b.pickup_delay = 15;

    // Too far away from both a (0.0) and b (0.45): delta X > 0.25 + 0.5 = 0.75
    let c = DroppedItemEntity::new_stationary(2.0, 64.0, 0.0, ItemStackData::new(4, 0, 5));

    // Different metadata (must not merge)
    let d = DroppedItemEntity::new_stationary(0.1, 64.0, 0.0, ItemStackData::new(4, 1, 5));

    let mut items = vec![a, b, c, d];
    let merges = try_merge_items(&mut items);
    assert_eq!(merges, 1);

    // Larger stack (b, 20) absorbs smaller (a, 12) -> 32, min age 100, max delay 15
    assert!(items[0].is_dead);
    assert!(!items[1].is_dead);
    assert_eq!(items[1].stack.stack_size, 32);
    assert_eq!(items[1].age, 100);
    assert_eq!(items[1].pickup_delay, 15);
    assert!(!items[2].is_dead);
    assert!(!items[3].is_dead);

    // Nether Star survives explosion damage
    let mut star = DroppedItemEntity::new_stationary(0.0, 64.0, 0.0, ItemStackData::new(ITEM_ID_NETHER_STAR, 0, 1));
    star.apply_damage(&DamageSource::explosion(), 100.0);
    assert!(!star.is_dead);
}

// ------------------------------------------------------------------------
// 2. XP Orb & Primed TNT Tests
// ------------------------------------------------------------------------

#[test]
fn xp_orb_split_values_and_texture_tiers() {
    assert_eq!(xp_split_values(0), Vec::<i32>::new());
    assert_eq!(xp_split_values(1), vec![1]);
    assert_eq!(xp_split_values(2), vec![1, 1]);
    assert_eq!(xp_split_values(10), vec![7, 3]);
    assert_eq!(xp_split_values(5000), vec![2477, 2477, 37, 7, 1, 1]);
    assert_eq!(xp_split_values(5000).iter().sum::<i32>(), 5000);

    // Every threshold splits cleanly to itself
    for (idx, &val) in XP_SPLIT_THRESHOLDS.iter().enumerate() {
        assert_eq!(get_xp_split(val), val);
        assert_eq!(xp_texture_index(val), (10 - idx) as u8);
    }
}

#[test]
fn xp_orb_magnet_attraction_gravity_and_despawn() {
    let world = FlatWorld::new(63);
    let mut rng = JavaRandom::new(42);

    // Exact magnet formula at distance 4.0 along +X (eye at y = 66.0 matching orb y = 66.0)
    // d/8 = 0.5 -> (1 - 0.5)^2 * 0.1 = 0.025 along +X
    let player = XpOrbTargetPlayer {
        entity_id: 1,
        pos_x: 4.0,
        pos_y: 66.0 - 1.62_f32 as f64,
        pos_z: 0.0,
        eye_height: 1.62,
        is_spectator: false,
    };
    let mut orb = XpOrbEntity::new_stationary(50, 0.0, 66.0, 0.0, 7);
    orb.apply_player_magnet(&player);
    assert!((orb.motion_x - 0.025).abs() < 1e-12);
    assert!(orb.motion_y.abs() < 1e-12);
    assert!(orb.motion_z.abs() < 1e-12);

    // Beyond 8.0 blocks -> zero pull
    let far_player = XpOrbTargetPlayer { pos_x: 9.0, ..player };
    let mut far_orb = XpOrbEntity::new_stationary(50, 0.0, 66.0, 0.0, 7);
    far_orb.apply_player_magnet(&far_player);
    assert_eq!(far_orb.motion_x, 0.0);

    // Full tick pulls orb toward player and applies 0.03 gravity
    let mut ticking_orb = XpOrbEntity::new_stationary(50, 0.0, 66.0, 0.0, 7);
    ticking_orb.tick(&world, &[player], &mut rng);
    assert_eq!(ticking_orb.closest_player_id, Some(1));
    assert!(ticking_orb.pos_x > 0.0);
    assert!((ticking_orb.motion_x - 0.025 * 0.98_f32 as f64).abs() < 1e-12);
    assert!((ticking_orb.motion_y - (-XP_ORB_GRAVITY * XP_ORB_VERTICAL_DRAG)).abs() < 1e-12);

    // Despawns at exactly 6000 ticks
    let mut despawn_orb = XpOrbEntity::new_stationary(50, 0.0, 64.0, 0.0, 1);
    despawn_orb.xp_orb_age = 5999;
    despawn_orb.tick(&world, &[], &mut rng);
    assert!(despawn_orb.is_dead);
}

#[test]
fn primed_tnt_80_tick_fuse_physics_and_detonation() {
    let world = FlatWorld::new(63);
    let mut tnt = PrimedTntEntity::with_velocity(0.5, 64.0, 0.5, 1.0, 0.0, 0.0);
    assert_eq!(tnt.fuse, 80);

    // Tick 1: on ground -> 0.98 drag * 0.7 ground friction = 0.686
    let first = tnt.tick(&world);
    assert!(tnt.on_ground);
    assert!((tnt.motion_x - (TNT_DRAG * TNT_GROUND_FRICTION)).abs() < 1e-12);
    match first {
        TntTickResult::Ticking { fuse_remaining, .. } => assert_eq!(fuse_remaining, 79),
        other => panic!("expected Ticking, got {other:?}"),
    }

    // Ticks 2..=80 still ticking (down to fuse == 0 after tick 80)
    for expected_remaining in (0..79).rev() {
        match tnt.tick(&world) {
            TntTickResult::Ticking { fuse_remaining, .. } => {
                assert_eq!(fuse_remaining, expected_remaining);
            }
            other => panic!("unexpected result at fuse {expected_remaining}: {other:?}"),
        }
    }
    assert!(!tnt.is_dead);

    // Next tick (fuse-- <= 0): explodes with power 4.0 at y = pos_y + 0.98/16
    match tnt.tick(&world) {
        TntTickResult::Exploded { origin, power } => {
            assert_eq!(power, 4.0);
            assert!((origin.y - (64.0 + (TNT_HEIGHT / 16.0_f32) as f64)).abs() < 1e-12);
        }
        other => panic!("expected Exploded, got {other:?}"),
    }
    assert!(tnt.is_dead);
    assert_eq!(tnt.tick(&world), TntTickResult::Dead);
}

// ------------------------------------------------------------------------
// 3. Explosion Solver Tests (16^3 Rays, Obsidian Shielding, Water, Knockback)
// ------------------------------------------------------------------------

#[test]
fn explosion_16_cubed_rays_destroys_stone_but_shielded_by_obsidian() {
    let mut world = BlockMapExplosionWorld::default();
    // Build a 3x3 obsidian blast wall at x = 1 (y = -1..=1, z = -1..=1)
    // and place stone blocks directly behind it at x = 2, and unshielded stone at x = -2.
    for y in -2..=2 {
        for z in -2..=2 {
            world.set_solid(1, y, z, BLAST_RESISTANCE_OBSIDIAN);
        }
    }
    let shielded_stone = BlockPos::new(2, 0, 0);
    let unshielded_stone = BlockPos::new(-2, 0, 0);
    world.set_solid(
        shielded_stone.x,
        shielded_stone.y,
        shielded_stone.z,
        BLAST_RESISTANCE_STONE,
    );
    world.set_solid(
        unshielded_stone.x,
        unshielded_stone.y,
        unshielded_stone.z,
        BLAST_RESISTANCE_STONE,
    );

    let shielded_player = ExplosionEntity {
        entity_id: 10,
        pos_x: 3.5,
        pos_y: -0.5,
        pos_z: 0.5,
        eye_height: 1.62,
        bb: EntityAabb::for_entity(3.5, -0.5, 0.5, 0.6, 1.8),
        immune_to_explosions: false,
        max_blast_protection_level: 0,
        is_damageable_player: true,
    };
    let exposed_player = ExplosionEntity {
        entity_id: 11,
        pos_x: 0.5,
        pos_y: -0.5,
        pos_z: -3.5,
        eye_height: 1.62,
        bb: EntityAabb::for_entity(0.5, -0.5, -3.5, 0.6, 1.8),
        immune_to_explosions: false,
        max_blast_protection_level: 0,
        is_damageable_player: true,
    };

    let mut rng = JavaRandom::new(189);
    let res = compute_explosion(
        &world,
        Vec3d::new(0.5, 0.5, 0.5),
        TNT_EXPLOSION_POWER,
        false,
        None,
        &[shielded_player, exposed_player],
        &mut rng,
    );

    // Obsidian wall survives and protects the stone behind it
    assert!(!res.affected_blocks.contains(&BlockPos::new(1, 0, 0)));
    assert!(!res.affected_blocks.contains(&shielded_stone));
    // Unshielded stone on -X side is destroyed
    assert!(res.affected_blocks.contains(&unshielded_stone));

    // Exposed player gets full exposure (1.0) and high damage + outward -X knockback
    let hit_exposed = res
        .entity_hits
        .iter()
        .find(|h| h.entity_id == 11)
        .expect("exposed player hit");
    let hit_shielded = res
        .entity_hits
        .iter()
        .find(|h| h.entity_id == 10)
        .expect("shielded player hit");

    assert!((hit_exposed.exposure - 1.0).abs() < 1e-6);
    assert!(hit_shielded.exposure < 0.25);
    assert!(hit_exposed.raw_damage > hit_shielded.raw_damage);
    assert!(hit_exposed.knockback_velocity.z < 0.0);
    assert!(hit_exposed.player_knockback_packet.is_some());

    // Exact vanilla explosion damage check at exposed player
    let dist = exposed_player.distance_to(0.5, 0.5, 0.5);
    let double_size = 8.0_f64;
    let expected_impact = (1.0 - dist / double_size) * 1.0;
    let expected_dmg =
        ((expected_impact * expected_impact + expected_impact) / 2.0 * 8.0 * double_size + 1.0) as i32 as f32;
    assert_eq!(hit_exposed.raw_damage, expected_dmg);
}

#[test]
fn explosion_water_absorbs_blocks_but_damages_entities() {
    let mut world = BlockMapExplosionWorld::default();
    // TNT submerged inside water at (0, 0, 0) surrounded by stone at x = 1
    world.set_liquid(0, 0, 0, BLAST_RESISTANCE_LIQUID);
    world.set_solid(1, 0, 0, BLAST_RESISTANCE_STONE);

    let player = ExplosionEntity {
        entity_id: 1,
        pos_x: -2.0,
        pos_y: 0.0,
        pos_z: 0.5,
        eye_height: 1.62,
        bb: EntityAabb::for_entity(-2.0, 0.0, 0.5, 0.6, 1.8),
        immune_to_explosions: false,
        max_blast_protection_level: 0,
        is_damageable_player: true,
    };

    let mut rng = JavaRandom::new(555);
    let res = compute_explosion(&world, Vec3d::new(0.5, 0.5, 0.5), 4.0, false, None, &[player], &mut rng);

    // Water kills every ray immediately -> 0 blocks destroyed
    assert!(res.affected_blocks.is_empty());
    // Liquids do not stop rayTraceBlocks(..., stopOnLiquid=false) -> player still takes damage!
    assert_eq!(res.entity_hits.len(), 1);
    assert!((res.entity_hits[0].exposure - 1.0).abs() < 1e-6);
    assert!(res.entity_hits[0].raw_damage > 10.0);
}

#[test]
fn blast_protection_189_knockback_parity() {
    // Exact 1.8.9 EnchantmentProtection.func_92092_a uses floor_double(impact * level * 0.15F)
    assert!((blast_protection_knockback_scale(0.8, 0) - 0.8).abs() < 1e-12);
    // Survival Blast Prot IV: 0.8 * 0.6 = 0.48 -> floor = 0 -> unchanged in 1.8.9 (MC-72882)
    assert!((blast_protection_knockback_scale(0.8, 4) - 0.8).abs() < 1e-12);
    // Amplified level 10: 0.8 * 1.5 = 1.2 -> floor = 1 -> 0.8 - 1.0 = -0.2
    assert!((blast_protection_knockback_scale(0.8, 10) - (-0.2)).abs() < 1e-12);
}

// ------------------------------------------------------------------------
// 4. Exact 1.8.9 Armor, Resistance, EPF, and Fall Damage Tests
// ------------------------------------------------------------------------

#[test]
fn armor_reduction_and_unblockable_bypass() {
    // Full diamond armor = 20 armor points -> (25 - 20)/25 = 0.2x (80% reduction)
    let diamond = ArmorAndEnchantDefense {
        armor_points: 20,
        ..Default::default()
    };
    let melee = compute_final_damage_deterministic(10.0, &DamageSource::mob(), &diamond, EpfRollMode::Min);
    assert!((melee - 2.0).abs() < 1e-6);

    // Unblockable sources bypass armor completely: Void, Starve, Drown, Fall, Magic, OnFire
    for src in [
        DamageSource::void(),
        DamageSource::starve(),
        DamageSource::drown(),
        DamageSource::fall(),
        DamageSource::magic(),
        DamageSource::on_fire(),
    ] {
        let dmg = compute_final_damage_deterministic(10.0, &src, &diamond, EpfRollMode::Min);
        assert!((dmg - 10.0).abs() < 1e-6, "source {:?} should bypass armor", src.kind);
    }

    // Lava and InFire are NOT unblockable in 1.8.9 (armor reduces them)
    let lava = compute_final_damage_deterministic(10.0, &DamageSource::lava(), &diamond, EpfRollMode::Min);
    assert!((lava - 2.0).abs() < 1e-6);

    // Fire Resistance completely blocks all fire damage (InFire, OnFire, Lava, Fireball)
    let fire_res = ArmorAndEnchantDefense {
        has_fire_resistance: true,
        ..Default::default()
    };
    assert_eq!(
        compute_final_damage_deterministic(10.0, &DamageSource::lava(), &fire_res, EpfRollMode::Min),
        0.0
    );
}

#[test]
fn resistance_potion_and_epf_calculations() {
    // Exact calcModifierDamage values for levels 1..=4
    // Protection: 1, 2, 3, 5
    assert_eq!(
        [1, 2, 3, 4].map(|l| ProtectionEnchantEntry::new(ProtectionEnchantment::Protection, l)
            .calc_modifier_damage(&DamageSource::mob())),
        [1, 2, 3, 5]
    );
    // Fire Protection: 2, 4, 6, 9
    assert_eq!(
        [1, 2, 3, 4].map(
            |l| ProtectionEnchantEntry::new(ProtectionEnchantment::FireProtection, l)
                .calc_modifier_damage(&DamageSource::in_fire())
        ),
        [2, 4, 6, 9]
    );
    // Feather Falling: 5, 8, 12, 18
    assert_eq!(
        [1, 2, 3, 4].map(
            |l| ProtectionEnchantEntry::new(ProtectionEnchantment::FeatherFalling, l)
                .calc_modifier_damage(&DamageSource::fall())
        ),
        [5, 8, 12, 18]
    );
    // Blast Protection: 3, 5, 7, 11
    assert_eq!(
        [1, 2, 3, 4].map(
            |l| ProtectionEnchantEntry::new(ProtectionEnchantment::BlastProtection, l)
                .calc_modifier_damage(&DamageSource::explosion())
        ),
        [3, 5, 7, 11]
    );
    // Projectile Protection: 3, 5, 7, 11
    assert_eq!(
        [1, 2, 3, 4].map(|l| {
            ProtectionEnchantEntry::new(ProtectionEnchantment::ProjectileProtection, l)
                .calc_modifier_damage(&DamageSource::arrow())
        }),
        [3, 5, 7, 11]
    );

    // Full Prot IV (4 * 5 = 20 EPF) + Diamond (20 armor) + Resistance I (amp 0 -> 20% off)
    // Raw 25.0 -> armor: 25 * 5/25 = 5.0 -> Resistance I: 5 * 20/25 = 4.0
    // EPF 20: min roll = 10 -> 4 * 15/25 = 2.4; max roll = 20 -> 4 * 5/25 = 0.8
    let defense = ArmorAndEnchantDefense {
        armor_points: 20,
        resistance_amplifier: Some(0),
        protection_enchants: vec![ProtectionEnchantEntry::new(ProtectionEnchantment::Protection, 4); 4],
        ..Default::default()
    };
    let min_epf_dmg = compute_final_damage_deterministic(25.0, &DamageSource::mob(), &defense, EpfRollMode::Min);
    let max_epf_dmg = compute_final_damage_deterministic(25.0, &DamageSource::mob(), &defense, EpfRollMode::Max);
    assert!((min_epf_dmg - 2.4).abs() < 1e-6);
    assert!((max_epf_dmg - 0.8).abs() < 1e-6);

    // Randomized rolls must stay strictly inside [max_epf_dmg, min_epf_dmg]
    let mut rng = JavaRandom::new(1337);
    for _ in 0..200 {
        let d = compute_final_damage(25.0, &DamageSource::mob(), &defense, &mut rng);
        assert!(d >= max_epf_dmg - 1e-6 && d <= min_epf_dmg + 1e-6);
    }

    // EPF cap at 25 before randomization, then capped at 20 after roll:
    // Feather Falling IV (18) + 3x Prot IV (15) = 33 -> clamped to 25 -> roll in [13..=25] -> capped at 20
    let ff_enchants = vec![
        ProtectionEnchantEntry::new(ProtectionEnchantment::FeatherFalling, 4),
        ProtectionEnchantEntry::new(ProtectionEnchantment::Protection, 4),
        ProtectionEnchantEntry::new(ProtectionEnchantment::Protection, 4),
        ProtectionEnchantEntry::new(ProtectionEnchantment::Protection, 4),
    ];
    assert_eq!(calc_raw_epf(&ff_enchants, &DamageSource::fall()), 25);
    assert_eq!(roll_epf_deterministic(25, EpfRollMode::Min), 13);
    assert_eq!(roll_epf_deterministic(25, EpfRollMode::Max), 25);

    // Starve (absolute) ignores Resistance AND EPF; OutOfWorld ignores Resistance AND EPF
    assert!(
        (compute_final_damage_deterministic(4.0, &DamageSource::starve(), &defense, EpfRollMode::Max) - 4.0).abs()
            < 1e-6
    );
    assert!(
        (compute_final_damage_deterministic(4.0, &DamageSource::out_of_world(), &defense, EpfRollMode::Max) - 4.0)
            .abs()
            < 1e-6
    );
}

#[test]
fn fall_damage_exact_189_rules() {
    // 3.0 blocks = 0 damage; 3.01 blocks = ceil(0.01) = 1 damage; 4.0 blocks = 1 damage
    assert_eq!(
        compute_fall_damage(3.0, None, FallLandingSurface::Solid, false, false),
        0.0
    );
    assert_eq!(
        compute_fall_damage(3.01, None, FallLandingSurface::Solid, false, false),
        1.0
    );
    assert_eq!(
        compute_fall_damage(4.0, None, FallLandingSurface::Solid, false, false),
        1.0
    );
    assert_eq!(
        compute_fall_damage(23.0, None, FallLandingSurface::Solid, false, false),
        20.0
    );

    // Jump Boost I (amp = 0) reduces effective fall distance by 1.0; Jump Boost II (amp = 1) by 2.0
    assert_eq!(
        compute_fall_damage(4.0, Some(0), FallLandingSurface::Solid, false, false),
        0.0
    );
    assert_eq!(
        compute_fall_damage(5.0, Some(0), FallLandingSurface::Solid, false, false),
        1.0
    );
    assert_eq!(
        compute_fall_damage(5.0, Some(1), FallLandingSurface::Solid, false, false),
        0.0
    );
    assert_eq!(
        compute_fall_damage(10.0, Some(1), FallLandingSurface::Solid, false, false),
        5.0
    );

    // Water, Cobweb, Creative -> 0 damage
    assert_eq!(
        compute_fall_damage(50.0, None, FallLandingSurface::Water, false, false),
        0.0
    );
    assert_eq!(
        compute_fall_damage(50.0, None, FallLandingSurface::Cobweb, false, false),
        0.0
    );
    assert_eq!(
        compute_fall_damage(50.0, None, FallLandingSurface::Solid, false, true),
        0.0
    );

    // Slime block: 0 damage normally, FULL damage when sneaking!
    assert_eq!(
        compute_fall_damage(20.0, None, FallLandingSurface::SlimeBlock, false, false),
        0.0
    );
    assert_eq!(
        compute_fall_damage(20.0, None, FallLandingSurface::SlimeBlock, true, false),
        17.0
    );
}

#[test]
fn dropped_item_lava_fizz_and_push_out_of_blocks() {
    let mut world = FlatWorld::new(63);
    world.lava_blocks.push(BlockPos::new(0, 64, 0));
    let mut rng = JavaRandom::new(77);

    let mut item = DroppedItemEntity::new_stationary(0.5, 64.5, 0.5, ItemStackData::new(1, 0, 1));
    item.ticks_existed = 24; // next tick is 25 (% 25 == 0)
    let res = item.tick(&world, &mut rng);
    assert!(res.fizzed_in_lava);
    assert!(res.should_try_merge);

    // Embedded inside a full cube at (5, 65, 5) with air above -> pushed upward with no_clip = true
    let mut cube_world = FlatWorld::new(63);
    cube_world.full_cubes.push(BlockPos::new(5, 65, 5));
    let mut stuck = DroppedItemEntity::new_stationary(5.5, 65.5, 5.5, ItemStackData::new(1, 0, 1));
    stuck.tick(&cube_world, &mut rng);
    assert!(stuck.no_clip);
    assert!(stuck.pos_x != 5.5 || stuck.pos_y != 65.5 || stuck.pos_z != 5.5);
}

#[test]
fn anvil_helmet_reduction_and_flaming_explosion_fire_blocks() {
    // Helmet reduces anvil/fallingBlock damage by 25% before armor
    let helmet_defense = ArmorAndEnchantDefense {
        armor_points: 0,
        has_helmet: true,
        ..Default::default()
    };
    let anvil_dmg = compute_final_damage_deterministic(12.0, &DamageSource::anvil(), &helmet_defense, EpfRollMode::Min);
    assert!((anvil_dmg - 9.0).abs() < 1e-6);

    // Flaming explosion over an obsidian floor places fire blocks above intact full blocks
    let mut world = BlockMapExplosionWorld::default();
    for x in -4..=4 {
        for z in -4..=4 {
            world.set_solid(x, 0, z, BLAST_RESISTANCE_OBSIDIAN);
        }
    }
    let mut rng = JavaRandom::new(2025);
    let res = compute_explosion(&world, Vec3d::new(0.5, 1.5, 0.5), 4.0, true, None, &[], &mut rng);
    assert!(res.affected_blocks.is_empty());
    assert!(!res.fire_blocks.is_empty());
    assert!(res.fire_blocks.iter().all(|p| p.y == 1));
}

#[test]
fn primed_tnt_queries_water_with_vanilla_expanded_contracted_aabb() {
    // [E-P2-3] Entity.handleWaterMovement() uses:
    // bb.expand(0.0, -0.4000000059604645, 0.0).contract(0.001, 0.001, 0.001)
    struct RecordingWaterWorld {
        floor_y: i32,
        water_box: EntityAabb,
        last_query: std::cell::Cell<Option<EntityAabb>>,
    }

    impl EntityPhysicsWorld for RecordingWaterWorld {
        fn collect_block_aabbs(&self, query: EntityAabb, out: &mut Vec<EntityAabb>) {
            let floor = EntityAabb::new(
                -100.0,
                (self.floor_y - 1) as f64,
                -100.0,
                100.0,
                self.floor_y as f64,
                100.0,
            );
            if floor.intersects(&query) {
                out.push(floor);
            }
        }

        fn is_in_water(&self, bb: EntityAabb) -> bool {
            self.last_query.set(Some(bb));
            self.water_box.intersects(&bb)
        }
    }

    // Shallow water at y=64.0..64.2 only overlaps bottom 0.2 of TNT (y=64.0..64.98),
    // which does NOT reach the contracted middle band [64.401, 64.579]
    let shallow_world = RecordingWaterWorld {
        floor_y: 64,
        water_box: EntityAabb::new(-5.0, 64.0, -5.0, 5.0, 64.2, 5.0),
        last_query: std::cell::Cell::new(None),
    };
    let mut tnt = PrimedTntEntity::with_velocity(0.5, 64.0, 0.5, 0.0, 0.0, 0.0);
    let _ = tnt.tick(&shallow_world);
    let expected_bb = tnt
        .bb
        .expand(0.0, -0.4000000059604645, 0.0)
        .contract(0.001, 0.001, 0.001);
    assert_eq!(shallow_world.last_query.get(), Some(expected_bb));
    assert!(!tnt.in_water, "shallow water below 0.401 must not trigger TNT in_water");

    // Full water block at y=64.0..65.0 DOES intersect the contracted middle band
    let full_water_world = RecordingWaterWorld {
        floor_y: 64,
        water_box: EntityAabb::new(-5.0, 64.0, -5.0, 5.0, 65.0, 5.0),
        last_query: std::cell::Cell::new(None),
    };
    let _ = tnt.tick(&full_water_world);
    assert!(tnt.in_water, "full water block must set TNT in_water");
}

#[test]
fn xp_orb_and_dropped_item_water_movement_parity() {
    struct FlowWaterWorld {
        water_box: EntityAabb,
        flow: Vec3d,
        queries: std::cell::RefCell<Vec<EntityAabb>>,
    }
    impl EntityPhysicsWorld for FlowWaterWorld {
        fn collect_block_aabbs(&self, _query: EntityAabb, _out: &mut Vec<EntityAabb>) {}
        fn is_in_water(&self, bb: EntityAabb) -> bool {
            self.queries.borrow_mut().push(bb);
            self.water_box.intersects(&bb)
        }
        fn water_flow_acceleration(&self, _bb: EntityAabb) -> Option<Vec3d> {
            Some(self.flow)
        }
    }

    // 1. XpOrbEntity::tick() calls handle_water_movement with self.bb directly (no -0.4 Y expand)
    let orb_world = FlowWaterWorld {
        water_box: EntityAabb::new(-5.0, 64.0, -5.0, 5.0, 65.0, 5.0),
        flow: Vec3d::new(0.014, 0.0, 0.0),
        queries: std::cell::RefCell::new(Vec::new()),
    };
    let mut orb = XpOrbEntity::new_stationary(1, 0.5, 64.1, 0.5, 5);
    let initial_bb = orb.bb;
    let mut rng = JavaRandom::new(1);
    orb.tick(&orb_world, &[], &mut rng);
    assert!(orb.in_water);
    assert_eq!(orb_world.queries.borrow().as_slice(), &[initial_bb]);
    assert!(orb.motion_x > 0.01);

    // 2. DroppedItemEntity::tick() calls handle_water_movement twice (super.onUpdate + end of tick)
    let item_world = FlowWaterWorld {
        water_box: EntityAabb::new(-5.0, 64.0, -5.0, 5.0, 65.0, 5.0),
        flow: Vec3d::new(0.014, 0.0, 0.0),
        queries: std::cell::RefCell::new(Vec::new()),
    };
    let mut item = DroppedItemEntity::new(0.5, 64.5, 0.5, ItemStackData::new(1, 0, 1), &mut rng);
    item.motion_x = 0.0;
    item.motion_y = 0.0;
    item.motion_z = 0.0;
    let _ = item.tick(&item_world, &mut rng);
    assert!(item.in_water);
    assert_eq!(
        item_world.queries.borrow().len(),
        2,
        "EntityItem::tick must invoke handle_water_movement both in super.onUpdate and at end"
    );
}
