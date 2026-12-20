//! Server-side EntityDragon (protocol 47). The order matters: a tick steers
//! with the old target, accelerates toward the new one and bites with the old head.
use std::collections::HashMap;
use std::f32::consts::PI;

use valkyria_core::{
    JavaRandom,
    jmath::{cos, sin},
};
use valkyria_entities::dragon::{BODY, DragonHistory, PART_COUNT, WING_1, WING_2};
use valkyria_entities::raycast::{is_vec_inside, look_dir_from_yaw_pitch, ray_aabb_intersect};
use valkyria_nbt::combat_and_enchants::DamageSourceKind;
use valkyria_physics::{
    Aabb,
    projectiles_and_items::mc_atan2,
    vehicles::{wrap_angle_to_180_double, wrap_angle_to_180_float},
};

use crate::*;

type Players = HashMap<u64, ConnectedPlayer>;

pub(crate) use valkyria_entities::dragon::HEAD as DRAGON_HEAD;
pub(crate) const DRAGON_PARTS: i32 = PART_COUNT as i32;

#[derive(Debug, Clone)]
pub(crate) struct DragonState {
    pub(crate) rng: JavaRandom,
    pub(crate) target: [f64; 3],
    pub(crate) target_player: Option<u64>,
    pub(crate) turn: f32,
    pub(crate) slowed: bool,
    pub(crate) force_new_target: bool,
    pub(crate) no_ai: bool,
    /// onDeathUpdate runs before the crystal link can deal lethal damage.
    pub(super) alive_at_tick_start: bool,
    pub(crate) sound_time: i32,
    pub(crate) history: DragonHistory,
    bounds: Option<Aabb>,
    pub(crate) parts: [Aabb; PART_COUNT],
}

fn radians(degrees: f32) -> f32 {
    degrees * PI / 180.0
}

fn dot([x, y, z]: [f64; 3], [u, v, w]: [f64; 3]) -> f64 {
    x * u + y * v + z * w
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    // Vec3.normalize widens the float result of MathHelper.sqrt_double.
    let len = f64::from(dot(v, v).sqrt() as f32);
    if len < 1e-4 {
        [0.0; 3]
    } else {
        v.map(|c| c / len)
    }
}

// fdlibm log reduction for the open unit interval used by Random.nextGaussian.
// The host's ln differs from StrictMath.log by an ulp on some inputs, enough
// to change the random walk. Two 53-bit draws cannot yield a subnormal radius.
fn log_radius(radius_sq: f64) -> f64 {
    debug_assert!(radius_sq.is_normal() && (0.0..1.0).contains(&radius_sq));
    const LN2_HI: f64 = 6.931471803691238e-1;
    const LN2_LO: f64 = 1.9082149292705877e-10;
    let bits = radius_sq.to_bits();
    let mantissa = bits & ((1u64 << 52) - 1);
    let top = mantissa >> 32;
    let halve = u64::from(top >= 0x6a09c);
    let k = (bits >> 52) as f64 + halve as f64 - 1023.0;
    let f = f64::from_bits(mantissa | ((1023 - halve) << 52)) - 1.0;
    let correction = if top == 0 || top >= 0xffffe {
        f * f * (0.5 - (1.0 / 3.0) * f) - k * LN2_LO
    } else {
        let s = f / (2.0 + f);
        let z = s * s;
        let w = z * z;
        // The odd and even terms are evaluated separately to preserve rounding.
        let odd = z
            * (0.6666666666666735
                + w * (0.2857142874366239 + w * (0.1818357216161805 + w * 0.14798198605116586)));
        let even = w * (0.3999999999940942 + w * (0.22222198432149784 + w * 0.15313837699209373));
        let poly = odd + even;
        if (0x6147a..=0x6b851).contains(&top) {
            let half_sq = 0.5 * f * f;
            half_sq - (s * (half_sq + poly) + k * LN2_LO)
        } else {
            s * (f - poly) - k * LN2_LO
        }
    };
    k * LN2_HI - (correction - f)
}

fn gaussian_pair(rng: &mut JavaRandom) -> [f64; 2] {
    loop {
        let x = 2.0 * rng.next_double() - 1.0;
        let z = 2.0 * rng.next_double() - 1.0;
        let radius_sq = x * x + z * z;
        if radius_sq > 0.0 && radius_sq < 1.0 {
            let scale = (-2.0 * log_radius(radius_sq) / radius_sq).sqrt();
            return [x * scale, z * scale];
        }
    }
}

pub(crate) fn dragon_part_damage(part: usize, amount: f32) -> f32 {
    if part == DRAGON_HEAD {
        amount
    } else {
        amount * 0.25 + 1.0
    }
}

/// EntityDragonPart accepts the impact even if the source cannot take HP or
/// the dragon is in its resistance window. In either case it changes course.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hit_dragon_part(
    eid: i32,
    part: usize,
    amount: f32,
    source: DamageSourceKind,
    attacker: Option<u64>,
    looting: u8,
    world: &mut ServerWorld,
    players: &Players,
    next_eid: &mut i32,
) -> bool {
    let Some(mob) = world
        .mobs
        .iter_mut()
        .find(|m| m.entity_id == eid && m.hp > 0.0)
    else {
        return false;
    };
    let Some(dragon) = mob.dragon.as_mut() else {
        return false;
    };
    dragon.react_to_hit(mob.x, mob.y, mob.z, mob.yaw);
    if attacker.is_some() || source == DamageSourceKind::Explosion {
        damage_mob_by_id_with_source(
            eid,
            dragon_part_damage(part, amount),
            [0.0; 3],
            0.0,
            source,
            0,
            attacker,
            None,
            looting,
            world,
            players,
            next_eid,
        );
    }
    true
}

impl DragonState {
    pub(crate) fn for_mob(
        mob_type: u8,
        world_seed: i64,
        eid: i32,
        no_ai: bool,
    ) -> Option<Box<Self>> {
        if mob_type != 63 {
            return None;
        }
        // Entity.rand is independent of World.rand. Keep server replays reproducible
        // without sharing the stream used for terrain, drops or other entities.
        let seed = world_seed ^ i64::from(eid).wrapping_mul(0x5851_f42d_4c95_7f2d);
        let min = -f64::from(0.3f32);
        let parts = [6.0, 8.0, 4.0, 4.0, 4.0, 4.0, 4.0]
            .map(|size| Aabb::from_raw(min, 0.0, min, min + size, size, min + size));
        Some(Box::new(Self {
            rng: JavaRandom::new(seed),
            target: [0.0, 100.0, 0.0],
            target_player: None,
            turn: 0.0,
            slowed: false,
            force_new_target: false,
            no_ai,
            alive_at_tick_start: true,
            sound_time: 0,
            history: DragonHistory::default(),
            bounds: None,
            parts,
        }))
    }

    pub(crate) fn sound_pitch(&mut self) -> f32 {
        (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0
    }

    pub(crate) fn part_location(&self, part: usize) -> [f64; 3] {
        let b = self.parts[part];
        [
            (b.min_x + b.max_x) * 0.5,
            b.min_y,
            (b.min_z + b.max_z) * 0.5,
        ]
    }

    /// Hit the closest face on the swept segment. Projectiles use a 0.3F
    /// border. A player's cursor uses 0.1F and may start inside the box.
    pub(crate) fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        projectile: bool,
    ) -> Option<(usize, f64, [f64; 3])> {
        let border = f64::from(if projectile { 0.3f32 } else { 0.1f32 });
        let mut best = None;
        for (index, b) in self.parts.iter().enumerate() {
            let bounds = b.expand(border, border, border).into();
            let point = if !projectile && is_vec_inside(&bounds, start) {
                start
            } else if let Some(point) = ray_aabb_intersect(start, end, &bounds) {
                point
            } else {
                continue;
            };
            let delta = [
                point[0] - start[0],
                point[1] - start[1],
                point[2] - start[2],
            ];
            let d2 = dot(delta, delta);
            if best.is_none_or(|(_, old, _)| d2 < old || old == 0.0) {
                best = Some((index, d2, point));
            }
        }
        best
    }

    pub(crate) fn melee_part(
        &self,
        parent_id: i32,
        packet_id: i32,
        eye: [f64; 3],
        yaw: f32,
        pitch: f32,
    ) -> Option<usize> {
        let offset = packet_id.checked_sub(parent_id)?;
        if (1..=DRAGON_PARTS).contains(&offset) {
            // Protocol 47 creates part IDs immediately following the parent.
            Some((offset - 1) as usize)
        } else if offset == 0 {
            // Some clients report the parent. Resolve the actual part under
            // the cursor instead of making the whole 16x8 box attackable.
            let [dx, dy, dz] = look_dir_from_yaw_pitch(yaw, pitch);
            let end = [eye[0] + dx * 6.0, eye[1] + dy * 6.0, eye[2] + dz * 6.0];
            self.trace(eye, end, false).map(|(index, _, _)| index)
        } else {
            None
        }
    }

    pub(crate) fn react_to_hit(&mut self, x: f64, y: f64, z: f64, yaw: f32) {
        let angle = radians(yaw);
        self.target = [
            x + f64::from(sin(angle) * 5.0) + f64::from(self.rng.next_float() - 0.5) * 2.0,
            y + f64::from(self.rng.next_float() * 3.0) + 1.0,
            z - f64::from(cos(angle) * 5.0) + f64::from(self.rng.next_float() - 0.5) * 2.0,
        ];
        self.target_player = None;
    }

    fn set_new_target(&mut self, mob: &ServerMob, players: &[AiPlayerSnap]) {
        self.force_new_target = false;
        if self.rng.next_int(2) == 0 {
            let mut candidates: Vec<_> = players
                .iter()
                .filter(|p| p.dim == mob.dimension && p.gamemode != 3)
                .map(|p| p.conn_id)
                .collect();
            // The vanilla player list is ordered by join, unlike HashMap iteration.
            candidates.sort_unstable();
            if !candidates.is_empty() {
                let index = self.rng.next_int(candidates.len() as i32) as usize;
                self.target_player = Some(candidates[index]);
                return;
            }
        }
        loop {
            let y = f64::from(70.0 + self.rng.next_float() * 50.0);
            let x = f64::from(self.rng.next_float() * 120.0 - 60.0);
            let z = f64::from(self.rng.next_float() * 120.0 - 60.0);
            let delta = [mob.x - x, mob.y - y, mob.z - z];
            if dot(delta, delta) > 100.0 {
                self.target = [x, y, z];
                self.target_player = None;
                return;
            }
        }
    }

    fn steer(&mut self, mob: &mut ServerMob, players: &[AiPlayerSnap], bounds: Aabb) {
        let [dx, dy, dz] = [
            self.target[0] - mob.x,
            self.target[1] - mob.y,
            self.target[2] - mob.z,
        ];
        let distance_sq = dx * dx + dy * dy + dz * dz;
        if let Some(id) = self.target_player {
            if let Some(p) = players
                .iter()
                .find(|p| p.conn_id == id && p.dim == mob.dimension)
            {
                let horizontal = ((p.x - mob.x).powi(2) + (p.z - mob.z).powi(2)).sqrt();
                let offset = (f64::from(0.4f32) + horizontal / 80.0 - 1.0).min(10.0);
                self.target = [p.x, p.y + offset, p.z];
            } else {
                self.force_new_target = true;
            }
        } else {
            let [jx, jz] = gaussian_pair(&mut self.rng);
            self.target[0] += jx * 2.0;
            self.target[2] += jz * 2.0;
        }
        // noClip bypasses the normal block collision flags in Entity.moveEntity.
        if self.force_new_target || !(100.0..=22500.0).contains(&distance_sq) {
            self.set_new_target(mob, players);
        }

        let horizontal = f64::from((dx * dx + dz * dz).sqrt() as f32);
        // Keep a dragon summoned exactly at (0,100,0) finite on its first tick.
        let slope = if horizontal == 0.0 && dy == 0.0 {
            0.0
        } else {
            dy / horizontal
        };
        let limit = f64::from(0.6f32);
        mob.vy += slope.clamp(-limit, limit) * f64::from(0.1f32);
        let desired = 180.0 - mc_atan2(dx, dz) * 180.0 / f64::from(PI);
        let yaw_delta = wrap_angle_to_180_double(desired - f64::from(mob.yaw)).clamp(-50.0, 50.0);
        let direction = normalize([
            self.target[0] - mob.x,
            self.target[1] - mob.y,
            self.target[2] - mob.z,
        ]);
        let angle = radians(mob.yaw);
        let forward = normalize([f64::from(sin(angle)), mob.vy, -f64::from(cos(angle))]);
        let alignment = ((dot(forward, direction) as f32 + 0.5) / 1.5).max(0.0);
        let horizontal_speed = (mob.vx * mob.vx + mob.vz * mob.vz).sqrt();
        let speed_f = horizontal_speed as f32 + 1.0;
        let speed_d = (horizontal_speed + 1.0).min(40.0);
        self.turn = (f64::from(self.turn * 0.8)
            + yaw_delta * (f64::from(0.7f32) / speed_d / f64::from(speed_f)))
            as f32;
        mob.yaw += self.turn * 0.1;
        mob.head_yaw = mob.yaw;

        // Entity.moveFlying(0,-1,acceleration) uses the new yaw.
        let blend = (2.0 / (speed_d + 1.0)) as f32;
        let acceleration = 0.06 * (alignment * blend + (1.0 - blend));
        let angle = radians(mob.yaw);
        mob.vx += f64::from(acceleration * sin(angle));
        mob.vz -= f64::from(acceleration * cos(angle));

        // noClip offsets the existing bounding box, then resets position to its
        // center. Reconstructing the box every tick loses precision over time.
        let factor = if self.slowed { f64::from(0.8f32) } else { 1.0 };
        let moved = bounds.offset(mob.vx * factor, mob.vy * factor, mob.vz * factor);
        self.bounds = Some(moved);
        mob.x = (moved.min_x + moved.max_x) * 0.5;
        mob.y = moved.min_y;
        mob.z = (moved.min_z + moved.max_z) * 0.5;
        mob.on_ground = false;
        let velocity = normalize([mob.vx, mob.vy, mob.vz]);
        let drag = 0.8 + 0.15 * ((dot(velocity, forward) as f32 + 1.0) * 0.5);
        mob.vx *= f64::from(drag);
        mob.vz *= f64::from(drag);
        mob.vy *= f64::from(0.91f32);
    }

    pub(crate) fn bounds(&self, mob: &ServerMob) -> Aabb {
        if let Some(b) = self.bounds
            && (b.min_x + b.max_x) * 0.5 == mob.x
            && b.min_y == mob.y
            && (b.min_z + b.max_z) * 0.5 == mob.z
        {
            return b;
        }
        Aabb::for_entity(mob.x, mob.y, mob.z, 16.0, 8.0)
    }

    fn update_crystal(
        &mut self,
        mob: &mut ServerMob,
        bounds: Aabb,
        world: &mut ServerWorld,
        players: &Players,
    ) {
        let extra = world.mob_extra.entry(mob.entity_id).or_default();
        let max_hp = effective_mob_max_hp(mob, Some(extra));
        if extra.active_crystal_eid.is_some() && mob.age_ticks.is_multiple_of(10) && mob.hp < max_hp
        {
            mob.hp = (mob.hp + 1.0).min(max_hp);
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_metadata_health(mob.entity_id, mob.hp),
            );
        }
        // The current link remains valid until a rescan, even after leaving the box.
        if self.rng.next_int(10) == 0 {
            let search = bounds.expand(32.0, 32.0, 32.0);
            let mut distance = f64::MAX;
            extra.active_crystal_eid = None;
            for c in &world.ender_crystals {
                if c.dimension != mob.dimension
                    || !search.intersects(&Aabb::for_entity(c.x, c.y, c.z, 2.0, 2.0))
                {
                    continue;
                }
                let delta = [c.x - mob.x, c.y - mob.y, c.z - mob.z];
                let d2 = dot(delta, delta);
                if d2 < distance {
                    distance = d2;
                    extra.active_crystal_eid = Some(c.entity_id);
                }
            }
        }
    }

    fn break_blocks(
        &mut self,
        bounds: Aabb,
        dim: i32,
        world: &mut ServerWorld,
        players: &Players,
        effects: &mut DragonEffects,
    ) -> bool {
        let mut slowed = false;
        let mut removed = false;
        for x in bounds.min_x.floor() as i32..=bounds.max_x.floor() as i32 {
            for y in (bounds.min_y.floor() as i32).max(0)..=(bounds.max_y.floor() as i32).min(255) {
                for z in bounds.min_z.floor() as i32..=bounds.max_z.floor() as i32 {
                    let pos = BlockPos::new(x, y, z);
                    let block = world.get_block_in_dim(dim, pos) >> 4;
                    if block == 0 {
                        continue;
                    }
                    if !world.gamerules.mob_griefing || matches!(block, 7 | 49 | 121 | 137 | 166) {
                        slowed = true;
                    } else if world
                        .set_block_in_dim(dim, pos, block_states::AIR)
                        .is_some()
                    {
                        broadcast_dim(players, dim, &pkt_block_change(pos, block_states::AIR));
                        effects.removed_blocks.push((dim, pos));
                        removed = true;
                    }
                }
            }
        }
        if removed {
            let x = bounds.min_x + (bounds.max_x - bounds.min_x) * f64::from(self.rng.next_float());
            let y = bounds.min_y + (bounds.max_y - bounds.min_y) * f64::from(self.rng.next_float());
            let z = bounds.min_z + (bounds.max_z - bounds.min_z) * f64::from(self.rng.next_float());
            broadcast_dim(
                players,
                dim,
                &pkt_particles(
                    1,
                    false,
                    x as f32,
                    y as f32,
                    z as f32,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1,
                    &[],
                ),
            );
        }
        slowed
    }

    fn gather_contacts(
        &self,
        mob: &ServerMob,
        old_head: Aabb,
        targets: &[AiPlayerSnap],
        others: &[AiMobSnap],
        world: &ServerWorld,
        effects: &mut DragonEffects,
    ) {
        let head = old_head.expand(1.0, 1.0, 1.0);
        let body = self.parts[BODY];
        let wings =
            [WING_1, WING_2].map(|i| self.parts[i].expand(4.0, 2.0, 4.0).offset(0.0, -2.0, 0.0));
        let mut check = |target, x: f64, z: f64, hitbox| {
            let bite = head.intersects(&hitbox);
            let dx = x - (body.min_x + body.max_x) * 0.5;
            let dz = z - (body.min_z + body.max_z) * 0.5;
            let dist_sq = dx * dx + dz * dz;
            let mut push = [0.0; 3];
            for wing in wings {
                if wing.intersects(&hitbox) {
                    // Avoid sending NaN velocity when centered exactly on the body.
                    if dist_sq > 0.0 {
                        push[0] += dx / dist_sq * 4.0;
                        push[2] += dz / dist_sq * 4.0;
                    }
                    push[1] += f64::from(0.2f32);
                }
            }
            if bite || push[1] != 0.0 {
                effects.contacts.push(DragonContact {
                    source: mob.entity_id,
                    target,
                    push,
                    bite,
                    direction: [x - mob.x, z - mob.z],
                });
            }
        };
        for p in targets {
            if p.dim == mob.dimension && !p.is_dead && p.gamemode != 3 {
                check(
                    VanillaAiTarget::Player(p.conn_id),
                    p.x,
                    p.z,
                    Aabb::for_entity(p.x, p.y, p.z, 0.6, 1.8),
                );
            }
        }
        for other in others {
            if other.dim != mob.dimension || other.entity_id == mob.entity_id {
                continue;
            }
            let (w, h) = mob_hitbox_size_for_mob(
                other.mob_type,
                other.is_baby,
                world.mob_extra.get(&other.entity_id),
            );
            check(
                VanillaAiTarget::Mob(other.entity_id),
                other.x,
                other.z,
                Aabb::for_entity(other.x, other.y, other.z, w as f32, h as f32),
            );
        }
    }
}

/// EntityLivingBase decrements the hurt timers before EntityLiving rolls its
/// ambient sound. A destroyed healing crystal then hits the head, using the
/// regular server damage path while the mobs are still available by ID.
pub(crate) fn prepare_dragon_ticks(world: &mut ServerWorld, players: &Players, next_eid: &mut i32) {
    let mut broken = Vec::new();
    for mob in &mut world.mobs {
        let Some(dragon) = mob.dragon.as_mut() else {
            continue;
        };
        mob.age_ticks = mob.age_ticks.saturating_add(1);
        mob.hurt_ticks = mob.hurt_ticks.saturating_sub(1);
        mob.recently_hit_ticks = mob.recently_hit_ticks.saturating_sub(1);
        dragon.alive_at_tick_start = mob.hp > 0.0 && mob.dragon_death_ticks == 0;
        if !dragon.alive_at_tick_start {
            continue;
        }
        let roll = dragon.rng.next_int(1000);
        if roll < dragon.sound_time {
            dragon.sound_time = -80;
            broadcast_sound_near(
                players,
                mob.dimension,
                "mob.enderdragon.growl",
                mob.x,
                mob.y,
                mob.z,
                5.0,
                dragon.sound_pitch(),
            );
        } else {
            dragon.sound_time += 1;
        }
        if let Some(extra) = world.mob_extra.get_mut(&mob.entity_id)
            && let Some(id) = extra.active_crystal_eid
            && !world
                .ender_crystals
                .iter()
                .any(|c| c.entity_id == id && c.dimension == mob.dimension)
        {
            extra.active_crystal_eid = None;
            broken.push(mob.entity_id);
        }
    }
    for id in broken {
        hit_dragon_part(
            id,
            DRAGON_HEAD,
            10.0,
            DamageSourceKind::Explosion,
            None,
            0,
            world,
            players,
            next_eid,
        );
    }
}

pub(crate) fn dragon_flight(
    mob: &mut ServerMob,
    targets: &[AiPlayerSnap],
    others: &[AiMobSnap],
    world: &mut ServerWorld,
    players: &Players,
    effects: &mut DragonEffects,
) {
    let mut dragon = mob.dragon.take().expect("EntityDragon flight state");
    let bounds = dragon.bounds(mob);
    dragon.update_crystal(mob, bounds, world, players);
    mob.yaw = wrap_angle_to_180_float(mob.yaw);
    if !dragon.no_ai {
        dragon.history.remember_pose(mob.yaw, mob.y);
        dragon.steer(mob, targets, bounds);
        let old_head = dragon.parts[DRAGON_HEAD];
        dragon.parts = dragon
            .history
            .hitboxes([mob.x, mob.y, mob.z], mob.yaw, dragon.turn, mob.hp <= 0.0)
            .map(Aabb::from);
        if mob.hurt_ticks == 0 {
            dragon.gather_contacts(mob, old_head, targets, others, world, effects);
        }
        // Both boxes must be processed, including when the head is obstructed.
        dragon.slowed =
            dragon.break_blocks(
                dragon.parts[DRAGON_HEAD],
                mob.dimension,
                world,
                players,
                effects,
            ) | dragon.break_blocks(dragon.parts[BODY], mob.dimension, world, players, effects);
    }
    mob.dragon = Some(dragon);
}

#[derive(Default)]
pub(crate) struct DragonEffects {
    pub(crate) contacts: Vec<DragonContact>,
    pub(crate) removed_blocks: Vec<(i32, BlockPos)>,
}

pub(crate) struct DragonContact {
    source: i32,
    pub(crate) target: VanillaAiTarget,
    pub(crate) push: [f64; 3],
    pub(crate) bite: bool,
    direction: [f64; 2],
}

impl DragonEffects {
    /// Apply both wing impulses before head damage. The normal damage handlers
    /// retain armor, hurt resistance, death, difficulty and Thorns semantics.
    pub(crate) fn apply(self, world: &mut ServerWorld, players: &mut Players, next_eid: &mut i32) {
        for c in self.contacts {
            let [dx, dz] = c.direction;
            let len = f64::from((dx * dx + dz * dz).sqrt() as f32).max(0.01);
            let strength = f64::from(0.4f32);
            let kb = [dx / len * strength, strength, dz / len * strength];
            match c.target {
                VanillaAiTarget::Player(conn) => {
                    let extra = world.player_extra.entry(conn).or_default();
                    let mut velocity = [
                        extra.vx + c.push[0],
                        extra.vy + c.push[1],
                        extra.vz + c.push[2],
                    ];
                    let mut changed = c.push[1] > 0.0;
                    if c.bite {
                        let amount = scale_mob_damage(10.0, world.config.difficulty);
                        let (hit, hurt) = damage_player_ex(
                            conn,
                            amount,
                            DamageSourceKind::Melee,
                            "was slain by Ender Dragon",
                            false,
                            world,
                            players,
                            next_eid,
                        );
                        if hit {
                            world
                                .player_last_hurt_by_mob
                                .insert(conn, (VanillaAiTarget::Mob(c.source), 100));
                            if hurt {
                                velocity = [
                                    velocity[0] * 0.5 + kb[0],
                                    (velocity[1] * 0.5 + strength).min(strength),
                                    velocity[2] * 0.5 + kb[2],
                                ];
                                changed = true;
                            }
                        }
                        apply_player_thorns(conn, Some(c.source), None, world, players, next_eid);
                    }
                    if changed
                        && let Some(p) = players.get(&conn)
                        && !p.is_dead
                    {
                        let extra = world.player_extra.entry(conn).or_default();
                        [extra.vx, extra.vy, extra.vz] = velocity;
                        p.send(pkt_entity_velocity(
                            p.entity_id,
                            velocity[0],
                            velocity[1],
                            velocity[2],
                        ));
                    }
                }
                VanillaAiTarget::Mob(eid) => {
                    if let Some(m) = world
                        .mobs
                        .iter_mut()
                        .find(|m| m.entity_id == eid && m.hp > 0.0)
                    {
                        m.vx += c.push[0];
                        m.vy += c.push[1];
                        m.vz += c.push[2];
                        if c.bite {
                            let extra = world.mob_extra.entry(eid).or_default();
                            extra.last_attacker_mob_eid = Some(c.source);
                            extra.last_attacker_mob_type = Some(63);
                            damage_mob_by_id_with_source(
                                eid,
                                10.0,
                                kb,
                                0.0,
                                DamageSourceKind::Melee,
                                0,
                                None,
                                Some(c.source),
                                0,
                                world,
                                players,
                                next_eid,
                            );
                        }
                    }
                }
            }
        }
        for (dim, pos) in self.removed_blocks {
            on_block_changed_in_dim(dim, pos, world, players, next_eid);
        }
    }
}
