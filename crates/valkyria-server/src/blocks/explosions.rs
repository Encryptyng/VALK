use std::collections::{HashMap, HashSet};

use valkyria_core::BlockPos;
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, EnchantmentId, applied_enchantment_level,
};
use valkyria_nbt::commands_and_loot::{BlockLootContext, compute_block_drops};
use valkyria_nbt::ItemStack;
use valkyria_physics::entity_physics::{
    EntityAabb, ExplosionEntity, ExplosionEntityHit, ExplosionWorld, Vec3d, compute_explosion_entity_hits,
};

use crate::*;

// Keep the density samples on the pre-explosion world even when a ray needs
// to load a chunk. The blast-resistance lookup is shared with the block phase.
struct BlastView<'a> {
    dimension: i32,
    world: std::cell::RefCell<&'a mut ServerWorld>,
}

impl ExplosionWorld for BlastView<'_> {
    fn block_blast_resistance(&self, x: i32, y: i32, z: i32) -> Option<f32> {
        let id = self
            .world
            .borrow_mut()
            .get_block_in_dim(self.dimension, BlockPos::new(x, y, z))
            >> 4;
        (id != 0).then(|| block_blast_resistance(id))
    }

    fn explosion_ray_clear(&self, start: Vec3d, end: Vec3d) -> bool {
        raycast_server_blocks(
            &mut self.world.borrow_mut(),
            self.dimension,
            [start.x, start.y, start.z],
            [end.x, end.y, end.z],
        )
        .is_none()
    }
}

fn dragon_blast_hits(
    world: &mut ServerWorld,
    dimension: i32,
    origin: Vec3d,
    radius: f32,
    excluded: Option<i32>,
) -> Vec<(i32, ExplosionEntityHit)> {
    let mut hits = Vec::new();
    for i in 0..world.mobs.len() {
        let m = &world.mobs[i];
        let Some(dragon) = m.dragon.as_ref() else {
            continue;
        };
        let eid = m.entity_id;
        if m.dimension != dimension || excluded == Some(eid) || m.hp <= 0.0 {
            continue;
        }
        let root = dragon.bounds(m);
        let reach = f64::from(radius * 2.0);
        let search = EntityAabb::new(
            (origin.x - reach - 1.0).floor(),
            (origin.y - reach - 1.0).floor(),
            (origin.z - reach - 1.0).floor(),
            (origin.x + reach + 1.0).floor(),
            (origin.y + reach + 1.0).floor(),
            (origin.z + reach + 1.0).floor(),
        );
        if !root.intersects(&search) {
            continue;
        }
        // Chunk.getEntitiesWithinAABBForEntity yields parent, then head, body,
        // three tail segments and both wings. Resistance applies across them.
        let targets: [ExplosionEntity; 8] = std::array::from_fn(|index| {
            let (bb, [pos_x, pos_y, pos_z]) = if index == 0 {
                (root, [m.x, m.y, m.z])
            } else {
                (dragon.parts[index - 1], dragon.part_location(index - 1))
            };
            ExplosionEntity {
                entity_id: index as i32,
                pos_x,
                pos_y,
                pos_z,
                eye_height: (bb.max_y - bb.min_y) as f32 * 0.85,
                bb,
                immune_to_explosions: false,
                max_blast_protection_level: 0,
                is_damageable_player: false,
            }
        });
        let view = BlastView {
            dimension,
            world: std::cell::RefCell::new(&mut *world),
        };
        hits.extend(
            compute_explosion_entity_hits(&view, origin, radius, None, &targets)
                .into_iter()
                .map(|hit| (eid, hit)),
        );
    }
    hits
}

pub(crate) fn spawn_primed_tnt_in_dim(
    dimension: i32,
    pos: BlockPos,
    fuse: i16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> i32 {
    spawn_primed_tnt_ex_in_dim(dimension, pos, fuse, true, world, players, next_entity_id)
}

/// Spawn `EntityTNTPrimed` with optional `"game.tnt.primed"` sound:
/// `BlockTNT.explode()` plays the sound (`true`), whereas `BlockTNT.onBlockDestroyedByExplosion`
/// (chain explosion ignition, `BlockTNT.java:47-53`) spawns silent primed TNT (`false`)!
pub(crate) fn spawn_primed_tnt_ex_in_dim(
    dimension: i32,
    pos: BlockPos,
    fuse: i16,
    play_sound: bool,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> i32 {
    let entity_id = *next_entity_id;
    *next_entity_id += 1;
    let x = f64::from(pos.x) + 0.5;
    let y = f64::from(pos.y);
    let z = f64::from(pos.z) + 0.5;
    let angle = world.rng.next_double() * std::f64::consts::TAU;
    let vx = -angle.sin() * 0.02;
    let vy = 0.2;
    let vz = -angle.cos() * 0.02;

    broadcast_dim(
        players,
        dimension,
        &pkt_spawn_object(entity_id, 50, x, y, z, 0.0, 0.0, 0, vx, vy, vz),
    );
    if play_sound {
        broadcast_sound_near(players, dimension, "game.tnt.primed", x, y + 0.5, z, 1.0, 1.0);
    }

    world.primed_tnts.push(PrimedTnt {
        entity_id: entity_id,
        dimension,
        x,
        y,
        z,
        vx,
        vy,
        vz,
        fuse,
    });
    entity_id
}

pub(crate) fn tick_primed_tnt(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.primed_tnts.is_empty() {
        return;
    }
    // Process the original entities in order, leaving later TNT in the world
    // so an earlier detonation can change its motion before it moves.
    let mut index = 0;
    for _ in 0..world.primed_tnts.len() {
        let mut tnt = world.primed_tnts[index];
        // Water flow current push (`EntityTNTPrimed` -> `Entity.handleWaterMovement`)
        let tnt_pos = BlockPos::new(
            tnt.x.floor() as i32,
            tnt.y.floor() as i32,
            tnt.z.floor() as i32,
        );
        if let Some((fx, fz)) = water_flow_acceleration_at(world, tnt.dimension, tnt_pos) {
            tnt.vx += fx;
            tnt.vz += fz;
        }

        tnt.vy -= 0.03999999910593033;

        // Move horizontally with per-axis collision so TNT slides along the ground (`EntityTNTPrimed.onUpdate`)
        let nx = tnt.x + tnt.vx;
        let check_x = BlockPos::new(nx.floor() as i32, tnt.y.floor() as i32, tnt.z.floor() as i32);
        if is_projectile_blocking(world.get_block_in_dim(tnt.dimension, check_x) >> 4) {
            tnt.vx = 0.0;
        } else {
            tnt.x = nx;
        }

        let nz = tnt.z + tnt.vz;
        let check_z = BlockPos::new(tnt.x.floor() as i32, tnt.y.floor() as i32, nz.floor() as i32);
        if is_projectile_blocking(world.get_block_in_dim(tnt.dimension, check_z) >> 4) {
            tnt.vz = 0.0;
        } else {
            tnt.z = nz;
        }

        let ny = tnt.y + tnt.vy;
        let below = BlockPos::new(tnt.x.floor() as i32, ny.floor() as i32, tnt.z.floor() as i32);
        let on_ground = if tnt.vy <= 0.0
            && is_projectile_blocking(world.get_block_in_dim(tnt.dimension, below) >> 4)
        {
            tnt.y = f64::from(below.y + 1);
            true
        } else {
            tnt.y = ny;
            false
        };

        tnt.vx *= 0.9800000190734863;
        tnt.vy *= 0.9800000190734863;
        tnt.vz *= 0.9800000190734863;
        if on_ground {
            tnt.vx *= 0.699999988079071;
            tnt.vz *= 0.699999988079071;
            tnt.vy *= -0.5;
        }

        // EntityTNTPrimed.onUpdate tests the old fuse before decrementing it.
        if tnt.fuse <= 0 {
            world.primed_tnts.remove(index);
            broadcast_dim(players, tnt.dimension, &pkt_destroy_entities(&[tnt.entity_id]));
            let center_y = tnt.y + f64::from(0.98f32 / 16.0);
            trigger_explosion_in_dim(tnt.dimension, tnt.x, center_y, tnt.z, 4.0, true, world, players, next_entity_id);
        } else {
            tnt.fuse -= 1;
            broadcast_dim(
                players,
                tnt.dimension,
                &pkt_entity_teleport(tnt.entity_id, tnt.x, tnt.y, tnt.z, 0.0, 0.0, on_ground),
            );
            world.primed_tnts[index] = tnt;
            index += 1;
        }
    }
}

/// Vanilla 1.8.9 `Block.blockResistance` (`setResistance(r) => r * 3`, `setHardness(h) => max(r, h * 5)`).
/// `Explosion.doExplosionA` attenuates by `(resistance / 5.0 + 0.3) * 0.3`.
#[inline]
pub(crate) fn block_blast_resistance(block_id: u16) -> f32 {
    match block_id {
        0 | 6 | 31 | 32 | 36 | 37..=40 | 46 | 50 | 51 | 55 | 59 | 75 | 76 | 83 | 90 | 93 | 94
        | 104 | 105 | 111 | 115 | 131 | 132 | 140..=142 | 149 | 150 | 165 | 175 => 0.0,
        78 | 171 => 0.5,
        18 | 26 | 80 | 99 | 100 | 106 | 151 | 161 | 178 => 1.0,
        20 | 89 | 95 | 102 | 123 | 124 | 160 | 169 => 1.5,
        65 | 81 | 87 => 2.0,
        3 | 12 | 29 | 33 | 34 | 69 | 70 | 72 | 77 | 79 | 88 | 92 | 117 | 143 | 147 | 148 | 170
        | 174 => 2.5,
        2 | 13 | 19 | 60 | 82 | 110 => 3.0,
        27 | 28 | 66 | 157 => 3.5,
        97 => 3.75,
        24 | 25 | 35 | 128 | 155 | 156 | 179 | 180 => 4.0,
        63 | 68 | 86 | 91 | 103 | 144 | 176 | 177 => 5.0,
        47 => 7.5,
        17 | 118 | 162 => 10.0,
        54 | 58 | 146 => 12.5,
        5 | 14..=16 | 21 | 22 | 53 | 56 | 64 | 73 | 74 | 85 | 96 | 107 | 125..=127 | 129
        | 134..=136 | 138 | 153 | 163 | 164 | 183..=197 => 15.0,
        23 | 61 | 62 | 158 => 17.5,
        30 => 20.0,
        159 | 172 => 21.0,
        154 => 24.0,
        52 | 71 | 167 => 25.0,
        1 | 4 | 41..=45 | 48 | 57 | 67 | 84 | 98 | 101 | 108 | 109 | 112..=114 | 133 | 139 | 152
        | 168 | 173 | 181 | 182 => 30.0,
        121 | 122 => 45.0,
        8..=11 => 500.0,
        130 => 3000.0,
        49 | 116 | 145 => 6000.0,
        7 | 119 | 120 | 137 => 18_000_000.0,
        166 => 18_000_003.0,
        _ => 10.0,
    }
}

#[derive(Clone, Copy)]
enum BlastTarget {
    Player(u64),
    Mob(i32),
    Tnt(i32),
    Falling(i32),
    Item(i32),
    Vehicle(i32),
    Breakable(i32),
}

/// Collect the entities present before the explosion. Items dropped by this
/// damage or by the crater itself are not targets of the originating blast.
fn collect_blast_hits(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    dimension: i32,
    origin: Vec3d,
    radius: f32,
    excluded: Option<i32>,
) -> Vec<(BlastTarget, ExplosionEntityHit)> {
    let mut targets = Vec::new();
    let mut entities = Vec::new();
    let reach = f64::from(radius * 2.0) + 1.0;
    let mut add = |recipient: BlastTarget, [x, y, z]: [f64; 3], width: f32, height: f32,
                   eye_height: f32, protection: i32, player: bool| {
        if (x - origin.x).abs() > reach || (y - origin.y).abs() > reach || (z - origin.z).abs() > reach {
            return;
        }
        let half = f64::from(width / 2.0);
        let bb = EntityAabb::from_raw(x - half, y, z - half, x + half, y + f64::from(height), z + half);
        entities.push(ExplosionEntity {
            entity_id: targets.len() as i32,
            pos_x: x,
            pos_y: y,
            pos_z: z,
            eye_height,
            bb,
            immune_to_explosions: false,
            max_blast_protection_level: protection,
            is_damageable_player: player,
        });
        targets.push(recipient);
    };

    let mut ordered: Vec<_> = players.values()
        .filter(|p| p.dimension == dimension && p.gamemode != 3 && !p.is_dead)
        .collect();
    ordered.sort_by_key(|p| p.entity_id);
    for p in ordered {
        let protection = (5..=8)
            .filter_map(|slot| p.inventory.get(slot).and_then(Option::as_ref))
            .map(|s| applied_enchantment_level(s, EnchantmentId::BlastProtection))
            .max().unwrap_or(0);
        add(BlastTarget::Player(p.conn_id), [p.x,p.y,p.z], 0.6, 1.8,
            p.eye_height() as f32, i32::from(protection), p.gamemode != 1);
    }
    for m in &world.mobs {
        if m.dimension != dimension || m.dragon.is_some() || excluded == Some(m.entity_id) || m.hp <= 0.0 {
            continue;
        }
        let extra = world.mob_extra.get(&m.entity_id);
        let (width, height) = mob_hitbox_size_for_mob(m.mob_type, m.is_baby, extra);
        let eye = mob_eye_height_ex(
            m.mob_type, m.is_baby, extra.map_or(1, |e| e.slime_size.max(1)),
            extra.is_some_and(|e| e.is_wither_skeleton), extra.is_some_and(|e| e.is_elder),
        );
        add(BlastTarget::Mob(m.entity_id), [m.x,m.y,m.z], width as f32, height as f32, eye as f32, 0, false);
    }
    for t in world.primed_tnts.iter().filter(|t| t.dimension == dimension) {
        add(BlastTarget::Tnt(t.entity_id), [t.x,t.y,t.z], 0.98, 0.98, 0.0, 0, false);
    }
    for f in world.falling_blocks.iter().filter(|f| f.dimension == dimension) {
        add(BlastTarget::Falling(f.entity_id), [f.x,f.y,f.z], 0.98, 0.98, 0.98 * 0.85, 0, false);
    }
    for d in world.dropped_items.iter().filter(|d| d.dimension == dimension) {
        add(BlastTarget::Item(d.entity_id), [d.x,d.y,d.z], 0.25, 0.25, 0.25 * 0.85, 0, false);
    }
    for c in world.ender_crystals.iter().filter(|c| c.dimension == dimension) {
        add(BlastTarget::Breakable(c.entity_id), [c.x,c.y,c.z], 2.0, 2.0, 2.0 * 0.85, 0, false);
    }
    for v in world.vehicles.iter().filter(|v| v.dimension == dimension) {
        let (width,height) = if v.kind == VehicleKind::Boat { (1.5, 0.6) } else { (0.98,0.7) };
        add(BlastTarget::Vehicle(v.entity_id), [v.x,v.y,v.z], width, height, height * 0.85, 0, false);
    }
    for a in world.armor_stands.iter().filter(|a| a.dimension == dimension && !a.marker && !a.invisible) {
        let height = if a.small { 0.9875 } else { 1.975 };
        let eye = height * if a.small { 0.5 } else { 0.9 };
        add(BlastTarget::Breakable(a.entity_id), [a.x,a.y,a.z], 0.5, height, eye, 0, false);
    }
    let view = BlastView { dimension, world: std::cell::RefCell::new(world) };
    compute_explosion_entity_hits(&view, origin, radius, None, &entities)
        .into_iter()
        .map(|hit| (targets[hit.entity_id as usize], hit))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn trigger_explosion_in_dim(
    dimension: i32,
    ex: f64,
    ey: f64,
    ez: f64,
    radius: f32,
    destroy_blocks: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    trigger_explosion_ex_in_dim(
        dimension,
        ex,
        ey,
        ez,
        radius,
        destroy_blocks,
        false,
        world,
        players,
        next_entity_id,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn trigger_explosion_ex_in_dim(
    dimension: i32,
    ex: f64,
    ey: f64,
    ez: f64,
    radius: f32,
    destroy_blocks: bool,
    is_flaming: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    trigger_explosion_full_in_dim(
        dimension,
        ex,
        ey,
        ez,
        radius,
        destroy_blocks,
        is_flaming,
        false,
        false,
        world,
        players,
        next_entity_id,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn trigger_explosion_full_in_dim(
    dimension: i32,
    ex: f64,
    ey: f64,
    ez: f64,
    radius: f32,
    destroy_blocks: bool,
    is_flaming: bool,
    charged_creeper: bool,
    blue_wither_skull: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    trigger_explosion_full_in_dim_ex(
        dimension,
        ex,
        ey,
        ez,
        radius,
        destroy_blocks,
        is_flaming,
        charged_creeper,
        blue_wither_skull,
        None,
        world,
        players,
        next_entity_id,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn trigger_explosion_full_in_dim_ex(
    dimension: i32,
    ex: f64,
    ey: f64,
    ez: f64,
    radius: f32,
    destroy_blocks: bool,
    is_flaming: bool,
    charged_creeper: bool,
    blue_wither_skull: bool,
    exclude_mob_eid: Option<i32>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    // Exact vanilla `S27PacketExplosion.writePacketData`: `(int)` truncation toward zero (NOT `.floor()`),
    // matching client `Explosion.doExplosionB` so negative X/Z craters never shift by 1 block!
    let cx = ex as i32;
    let cy = ey as i32;
    let cz = ez as i32;

    // 1. Exact vanilla `Explosion.doExplosionA` 16x16x16 boundary cube raycast!
    let mut blast_positions: HashSet<BlockPos> = HashSet::new();
    if destroy_blocks || is_flaming {
        for j in 0..16 {
            for k in 0..16 {
                for l in 0..16 {
                    if j == 0 || j == 15 || k == 0 || k == 15 || l == 0 || l == 15 {
                        let mut d0 = (j as f64) / 15.0 * 2.0 - 1.0;
                        let mut d1 = (k as f64) / 15.0 * 2.0 - 1.0;
                        let mut d2 = (l as f64) / 15.0 * 2.0 - 1.0;
                        let d3 = (d0 * d0 + d1 * d1 + d2 * d2).sqrt();
                        d0 /= d3;
                        d1 /= d3;
                        d2 /= d3;
                        let mut f = radius * (0.7 + world.rng.next_float() * 0.6);
                        let mut d4 = ex;
                        let mut d6 = ey;
                        let mut d8 = ez;

                        while f > 0.0 {
                            let block_pos = BlockPos::new(
                                d4.floor() as i32,
                                d6.floor() as i32,
                                d8.floor() as i32,
                            );
                            if (0..256).contains(&block_pos.y) {
                                let st = world.get_block_in_dim(dimension, block_pos);
                                let block_id = st >> 4;
                                if block_id != 0 {
                                    let mut res = block_blast_resistance(block_id);
                                    // Vanilla `EntityWitherSkull.java:43` + `EntityWither.canDestroyBlock`:
                                    // blue invulnerable skulls cap blast resistance at 0.8 (breaking Obsidian etc.)
                                    // except Bedrock/Barrier/EndPortal/EndPortalFrame/CommandBlock.
                                    if blue_wither_skull
                                        && !matches!(block_id, 7 | 119 | 120 | 137 | 166)
                                    {
                                        res = res.min(0.8);
                                    }
                                    f -= (res / 5.0 + 0.3) * 0.3;
                                }
                                if f > 0.0 {
                                    blast_positions.insert(block_pos);
                                }
                            }
                            d4 += d0 * 0.30000001192092896;
                            d6 += d1 * 0.30000001192092896;
                            d8 += d2 * 0.30000001192092896;
                            f -= 0.22500001;
                        }
                    }
                }
            }
        }
    }

    // Phase A applies all entity damage, including nested explosions, before
    // the outer crater can remove shielding blocks.
    let max_range = f64::from(radius) * 2.0;
    let origin = Vec3d::new(ex, ey, ez);
    let dragon_hits = dragon_blast_hits(world, dimension, origin, radius, exclude_mob_eid);
    let hits = collect_blast_hits(world, players, dimension, origin, radius, exclude_mob_eid);
    let mut player_impacts = HashMap::new();
    let mut velocity_updates = Vec::new();
    let mut mob_impacts = Vec::new();
    let mut tnt_impacts = Vec::new();
    let mut fb_impacts = Vec::new();
    let mut item_impacts = HashMap::new();
    let mut chain_impacts = Vec::new();
    for (target, hit) in hits {
        let delta = hit.knockback_velocity;
        let impulse = [delta.x, delta.y, delta.z];
        match target {
            BlastTarget::Player(conn) => {
                if let Some(packet) = hit.player_knockback_packet {
                    player_impacts.insert(conn, [packet.x as f32, packet.y as f32, packet.z as f32]);
                }
                let damage = scale_mob_damage(hit.raw_damage, world.config.difficulty);
                let (_, full_hit) = damage_player_ex(
                    conn, damage, DamageSourceKind::Explosion, "blew up",
                    false, world, players, next_entity_id,
                );
                let Some(p) = players.get(&conn) else { continue };
                if p.gamemode == 1 || p.is_dead {
                    continue;
                }
                let extra = world.player_extra.entry(conn).or_default();
                if full_hit && exclude_mob_eid.is_some() {
                    // A living exploder also triggers EntityLivingBase.knockBack.
                    // Its impulse is separate from the S27 explosion vector.
                    let (mut dx, mut dz) = (p.x - ex, p.z - ez);
                    let mut jitter = world.rng;
                    while dx * dx + dz * dz < 1.0e-4 {
                        dx = (jitter.next_double() - jitter.next_double()) * 0.01;
                        dz = (jitter.next_double() - jitter.next_double()) * 0.01;
                    }
                    let length = f64::from((dx * dx + dz * dz).sqrt() as f32);
                    let speed = f64::from(0.4f32);
                    extra.vx = extra.vx * 0.5 + dx / length * speed;
                    extra.vy = (extra.vy * 0.5 + speed).min(speed);
                    extra.vz = extra.vz * 0.5 + dz / length * speed;
                }
                extra.vx += delta.x;
                extra.vy += delta.y;
                extra.vz += delta.z;
                if full_hit {
                    velocity_updates.push((conn, p.entity_id));
                }
            }
            BlastTarget::Mob(id) => mob_impacts.push((id,hit.raw_damage,impulse)),
            BlastTarget::Tnt(id) => tnt_impacts.push((id,impulse)),
            BlastTarget::Falling(id) => fb_impacts.push((id,impulse)),
            BlastTarget::Item(id) => { item_impacts.insert(id,hit); }
            BlastTarget::Breakable(id) | BlastTarget::Vehicle(id) => {
                chain_impacts.push((id,hit,matches!(target, BlastTarget::Vehicle(_))));
            }
        }
    }

    // Apply exposure-attenuated explosion damage & DIRECT vanilla blast velocity (`Explosion.java:157-159`) to nearby ServerMobs!
    // Vanilla `EntityCreeper.java:178-181`: at most 1 mob head (`397:0/1/2/4`) drops per Charged Creeper explosion!
    for (eid, hit) in dragon_hits {
        if hit.entity_id == 0 {
            // EntityDragon.attackEntityFrom ignores direct blast damage, but
            // Explosion.doExplosionA still adds the impulse to its motion.
            if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == eid) {
                m.vx += hit.knockback_velocity.x;
                m.vy += hit.knockback_velocity.y;
                m.vz += hit.knockback_velocity.z;
            }
        } else {
            hit_dragon_part(
                eid,
                hit.entity_id as usize - 1,
                hit.raw_damage,
                DamageSourceKind::Explosion,
                None,
                0,
                world,
                players,
                next_entity_id,
            );
        }
    }
    let mut charged_head_used = false;
    for (meid, damage, kb) in mob_impacts {
        if damage > 0.0 {
            let eligible_for_head = charged_creeper
                && !charged_head_used
                && world
                    .mobs
                    .iter()
                    .find(|m| m.entity_id == meid)
                    .is_some_and(|m| matches!(m.mob_type, 50 | 51 | 54));
            if eligible_for_head {
                world.mob_extra.entry(meid).or_default().killed_by_charged_creeper = true;
            }
            let _ = damage_mob_by_id_with_source(
                meid,
                damage,
                [0.0, 0.0, 0.0],
                0.0,
                DamageSourceKind::Explosion,
                0,
                None,
                None,
                0,
                world,
                players,
                next_entity_id,
            );
            if eligible_for_head {
                let died = world
                    .mobs
                    .iter()
                    .find(|m| m.entity_id == meid)
                    .is_none_or(|m| m.hp <= 0.0);
                if died {
                    charged_head_used = true;
                } else if let Some(ex) = world.mob_extra.get_mut(&meid) {
                    ex.killed_by_charged_creeper = false;
                }
            }
        }
        if let Some(mob) = world.mobs.iter_mut().find(|m| m.entity_id == meid && m.hp > 0.0 && m.mob_type != 63) {
            mob.vx += kb[0];
            mob.vy += kb[1];
            mob.vz += kb[2];
        }
    }

    // Apply vanilla `Explosion.doExplosionA` blast knockback to already-primed TNTs (`TNT cannons` & chain scatter).
    for (teid, kb) in tnt_impacts {
        if let Some(tnt) = world.primed_tnts.iter_mut().find(|t| t.entity_id == teid) {
            tnt.vx += kb[0];
            tnt.vy += kb[1];
            tnt.vz += kb[2];
            broadcast_dim(
                players,
                dimension,
                &pkt_entity_velocity(teid, tnt.vx, tnt.vy, tnt.vz),
            );
        }
    }

    // Apply vanilla `Explosion.doExplosionA` blast knockback to active Falling Blocks (TNT sand cannons!).
    for (feid, kb) in fb_impacts {
        if let Some(fb) = world.falling_blocks.iter_mut().find(|f| f.entity_id == feid) {
            fb.vx += kb[0];
            fb.vy += kb[1];
            fb.vz += kb[2];
            broadcast_dim(
                players,
                dimension,
                &pkt_entity_velocity(feid, fb.vx, fb.vy, fb.vz),
            );
        }
    }

    // EntityItem has five health. Nether stars ignore explosion damage but
    // still receive the velocity change from Explosion.doExplosionA.
    if !item_impacts.is_empty() {
        let mut removed = Vec::new();
        world.dropped_items.retain_mut(|d| {
            let Some(hit) = item_impacts.get(&d.entity_id) else { return true };
            if d.stack.item_id != 399 {
                d.health = d.health.saturating_sub(hit.raw_damage as u8);
                if d.health == 0 {
                    world.dirty_chunks.insert(d.storage_chunk());
                    removed.push(d.entity_id);
                    return false;
                }
            }
            d.vx += hit.knockback_velocity.x;
            d.vy += hit.knockback_velocity.y;
            d.vz += hit.knockback_velocity.z;
            broadcast_dim(players, dimension, &pkt_entity_velocity(d.entity_id, d.vx, d.vy, d.vz));
            true
        });
        if !removed.is_empty() {
            for id in &removed {
                world.dropped_item_throwers.remove(id);
                world.no_despawn_items.remove(id);
            }
            broadcast_dim(players, dimension, &pkt_destroy_entities(&removed));
        }
    }

    for (id, hit, vehicle) in chain_impacts {
        damage_non_mob_entity_ex(id, None, hit.raw_damage, true, world, players, next_entity_id);
        if vehicle && let Some(v) = world.vehicles.iter_mut().find(|v| v.entity_id == id) {
            v.vx += hit.knockback_velocity.x;
            v.vy += hit.knockback_velocity.y;
            v.vz += hit.knockback_velocity.z;
            broadcast_dim(players, dimension, &pkt_entity_velocity(id, v.vx, v.vy, v.vz));
        }
    }

    // Break hanging ItemFrames & Paintings caught in the blast (exact `EntityItemFrame.java:44`:
    // explosions break even occupied frames, dropping both frame & displayed item!).
    let blast_frames: Vec<i32> = world
        .item_frames
        .iter()
        .filter(|f| {
            if f.dimension != dimension {
                return false;
            }
            let c = f.center_pos();
            (c[0] - ex).powi(2) + (c[1] - ey).powi(2) + (c[2] - ez).powi(2)
                <= max_range * max_range
        })
        .map(|f| f.entity_id)
        .collect();
    for feid in blast_frames {
        let _ = break_item_frame_by_id(feid, None, world, players, next_entity_id);
    }
    let blast_paintings: Vec<i32> = world
        .paintings
        .iter()
        .filter(|p| {
            if p.dimension != dimension {
                return false;
            }
            let c = p.center_pos();
            (c[0] - ex).powi(2) + (c[1] - ey).powi(2) + (c[2] - ez).powi(2)
                <= max_range * max_range
        })
        .map(|p| p.entity_id)
        .collect();
    for peid in blast_paintings {
        let _ = break_painting_by_id(peid, None, world, players, next_entity_id);
    }

    // 3. `Explosion.doExplosionB`: break affected non-air blocks, drop containers BEFORE clearing,
    //    drop crater blocks without fake diamond pickaxe respecting `doTileDrops`, ignite fire if `is_flaming`!
    let mut affected_offsets: Vec<(i8, i8, i8)> = Vec::new();
    let mut destroyed_blocks: Vec<BlockPos> = Vec::new();
    let mut chain_tnts: Vec<BlockPos> = Vec::new();
    let mut silverfish_eggs: Vec<BlockPos> = Vec::new();
    let mut dropped_blocks: Vec<(BlockPos, u16)> = Vec::new();
    let mut container_drops: Vec<(BlockPos, ItemStack)> = Vec::new();
    let mut dropped_banners: HashMap<BlockPos, BannerState> = HashMap::new();
    let dim_i8 = dimension as i8;

    if destroy_blocks {
        let drop_chance = 1.0 / radius.max(1.0);
        for &block_pos in &blast_positions {
            if !(0..256).contains(&block_pos.y) {
                continue;
            }
            let st = world.get_block_in_dim(dimension, block_pos);
            let block_id = st >> 4;
            if block_id == 0 {
                continue;
            }
            // Drop container inventories, flower pot items, and jukebox records BEFORE `set_block_in_dim` wipes them!
            let key = (dim_i8, block_pos);
            if let Some(tile_items) = world.tile_inventories.remove(&key) {
                for item in tile_items.into_iter().flatten() {
                    container_drops.push((block_pos, item));
                }
            }
            if let Some((pop_id, pop_dmg)) = world.flower_pots.remove(&key) {
                container_drops.push((block_pos, ItemStack::new(pop_id, 1, pop_dmg)));
            }
            if let Some(disc_id) = world.jukeboxes.remove(&key) {
                let rec_stack = world
                    .jukebox_record_items
                    .remove(&key)
                    .unwrap_or_else(|| ItemStack::new(disc_id, 1, 0));
                broadcast_effect_near(players, dimension, 1005, block_pos, 0);
                container_drops.push((block_pos, rec_stack));
            }
            if matches!(block_id, 176 | 177)
                && let Some(banner) = world.banners.remove(&key)
            {
                dropped_banners.insert(block_pos, banner);
            }

            world.set_block_in_dim(dimension, block_pos, block_states::AIR);
            destroyed_blocks.push(block_pos);
            let ox = block_pos.x - cx;
            let oy = block_pos.y - cy;
            let oz = block_pos.z - cz;
            if (-128..=127).contains(&ox) && (-128..=127).contains(&oy) && (-128..=127).contains(&oz)
            {
                affected_offsets.push((ox as i8, oy as i8, oz as i8));
            }
            if block_id == 46 {
                chain_tnts.push(block_pos);
            } else if block_id == 97 {
                // Exact vanilla `BlockSilverfish.dropBlockAsItemWithChance` (`BlockSilverfish.java:57-64`):
                // Monster Egg destroyed by explosion ALWAYS spawns a Silverfish when `doTileDrops` is true!
                if world.gamerules.do_tile_drops {
                    silverfish_eggs.push(block_pos);
                }
            } else if world.gamerules.do_tile_drops && world.rng.next_float() < drop_chance {
                dropped_blocks.push((block_pos, st));
            }
        }
    }

    // Vanilla `Explosion.doExplosionB` (`Explosion.java:149`): server emits `S29("random.explode", vol=4.0)`!
    let explode_pitch = (1.0 + (world.rng.next_float() - world.rng.next_float()) * 0.2) * 0.7;
    broadcast_sound_near(
        players,
        dimension,
        "random.explode",
        ex,
        ey,
        ez,
        4.0,
        explode_pitch,
    );

    // Broadcast per-player S27 Explosion (velocity knockback + affected block clear + client particles).
    for p in players.values() {
        if p.dimension != dimension
            || (p.x - ex).powi(2) + (p.y - ey).powi(2) + (p.z - ez).powi(2) >= 4096.0
        {
            continue;
        }
        let kb = player_impacts.get(&p.conn_id).copied().unwrap_or([0.0; 3]);
        p.send(pkt_explosion(
            ex as f32,
            ey as f32,
            ez as f32,
            radius,
            &affected_offsets,
            kb,
        ));
    }
    for &block_pos in &destroyed_blocks {
        broadcast_dim(players, dimension, &pkt_block_change(block_pos, block_states::AIR));
    }

    // `Explosion.java:192-200`: flaming explosions (Nether/End Bed, Ghast Fireball) ignite air above opaque full blocks (1/3 chance)!
    if is_flaming {
        for &block_pos in &blast_positions {
            if !(1..256).contains(&block_pos.y) {
                continue;
            }
            if (world.get_block_in_dim(dimension, block_pos) >> 4) == 0
                && valkyria_world::block_registry::block_props(
                    world.get_block_in_dim(dimension, BlockPos::new(block_pos.x, block_pos.y - 1, block_pos.z)),
                )
                .opaque
                && world.rng.next_int(3) == 0
            {
                let fire_st = 51 << 4;
                world.set_block_in_dim(dimension, block_pos, fire_st);
                broadcast_dim(players, dimension, &pkt_block_change(block_pos, fire_st));
                schedule_fire_update_in_dim(dimension, block_pos, world);
            }
        }
    }

    // Notify neighbors around crater blocks.
    for &block_pos in &destroyed_blocks {
        on_block_changed_in_dim(dimension, block_pos, world, players, next_entity_id);
    }

    // Chain-ignite any TNT blocks caught in the blast (fuse 10..30 ticks, NO `"game.tnt.primed"` sound per `BlockTNT.java:47-53`).
    for tpos in chain_tnts {
        let fuse = 10 + world.rng.next_int(20) as i16;
        spawn_primed_tnt_ex_in_dim(dimension, tpos, fuse, false, world, players, next_entity_id);
    }

    // Spawn Silverfish + explosion smoke from any Monster Egg (`97`) destroyed by explosion (`BlockSilverfish.java:57-64`).
    for spos in silverfish_eggs {
        spawn_silverfish_from_monster_egg_in_dim(dimension, spos, world, players, next_entity_id);
    }

    // Spawn container item drops via exact vanilla `InventoryHelper.dropInventoryItems` (`InventoryHelper.java:31-54`).
    for (block_pos, stack) in container_drops {
        spawn_inventory_helper_stack_in_dim(dimension, block_pos, stack, world, players, next_entity_id);
    }

    // Spawn crater block drops (vanilla `Explosion.doExplosionB` bypasses `canHarvestBlock` so Stone/Ores/Bricks drop!).
    for (block_pos, st) in dropped_blocks {
        let ctx = BlockLootContext::new(st >> 4, (st & 0x0F) as u8).with_explosion(true);
        let drops = compute_block_drops(&ctx, &mut world.rng);
        for d in drops.items {
            let stack = if d.item_id == 425 {
                banner_drop_item_stack(dropped_banners.get(&block_pos))
            } else {
                ItemStack::new(d.item_id, d.count, d.metadata)
            };
            spawn_dropped_item_at_in_dim(
                dimension,
                f64::from(block_pos.x) + 0.5,
                f64::from(block_pos.y) + 0.5,
                f64::from(block_pos.z) + 0.5,
                stack,
                10,
                world,
                players,
                next_entity_id,
            );
        }
    }

    // The tracker sends authoritative post-damage velocity after the blast packet.
    for (conn, eid) in velocity_updates {
        if let Some(extra) = world.player_extra.get(&conn) {
            broadcast_dim(players, dimension, &pkt_entity_velocity(eid, extra.vx, extra.vy, extra.vz));
        }
    }
}
