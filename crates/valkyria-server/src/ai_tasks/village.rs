use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::MOB_ID_VILLAGER;

use crate::*;
// ============================================================================
// 5. Vanilla `VillageCollection` & `Village` (1-to-1 `VillageCollection.java`)
// ============================================================================

#[derive(Debug, Clone)]
pub(crate) struct VillageDoorInfo {
    pub(crate) pos: BlockPos,
    /// Direction pointing from the door toward the sheltered ("inside") side.
    pub(crate) inside_dx: i32,
    pub(crate) inside_dz: i32,
    pub(crate) last_seen_tick: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct VanillaVillage {
    pub(crate) dimension: i32,
    pub(crate) center: BlockPos,
    pub(crate) radius: i32,
    pub(crate) doors: Vec<VillageDoorInfo>,
    pub(crate) villager_count: usize,
    pub(crate) golem_count: usize,
    /// Last attacker of a villager inside this village (`(target, tick_counter)`), used by `DefendVillage`.
    pub(crate) aggressor: Option<(VanillaAiTarget, u64)>,
    /// Per-player reputation (`-30..=10`; `<= -15` makes village Iron Golems hostile!).
    pub(crate) player_reputation: HashMap<String, i32>,
    /// Tick counter until which villager breeding is suspended (`Village.endMatingSeason`, 3600 ticks).
    pub(crate) no_mating_ticks: u64,
}

impl VanillaVillage {
    pub(crate) fn recompute_bounds(&mut self) {
        if self.doors.is_empty() {
            self.radius = 32;
            return;
        }
        let n = self.doors.len() as i64;
        let sx: i64 = self.doors.iter().map(|d| i64::from(d.pos.x)).sum();
        let sy: i64 = self.doors.iter().map(|d| i64::from(d.pos.y)).sum();
        let sz: i64 = self.doors.iter().map(|d| i64::from(d.pos.z)).sum();
        self.center = BlockPos::new((sx / n) as i32, (sy / n) as i32, (sz / n) as i32);
        let mut max_d2 = 0i32;
        for d in &self.doors {
            let dx = d.pos.x - self.center.x;
            let dy = d.pos.y - self.center.y;
            let dz = d.pos.z - self.center.z;
            max_d2 = max_d2.max(dx * dx + dy * dy + dz * dz);
        }
        self.radius = (f64::from(max_d2).sqrt().ceil() as i32).max(32);
    }

    /// Exact vanilla 1.8.9 village population cap: `floor(doors * 0.35)`.
    #[inline]
    pub(crate) fn max_villagers(&self) -> usize {
        ((self.doors.len() as f32) * 0.35) as usize
    }

    /// Vanilla `Village.isMatingSeason()` (`Village.java:264-266`): mating allowed when
    /// `no_mating_ticks == 0 || cur_tick >= no_mating_ticks`.
    #[inline]
    pub(crate) fn is_mating_season(&self, cur_tick: u64) -> bool {
        self.no_mating_ticks == 0 || cur_tick >= self.no_mating_ticks
    }

    /// Find the sheltered indoor tile behind the nearest valid door in this village (`VillageDoorInfo.java:31`: offset by 2).
    pub(crate) fn nearest_indoor_pos(&self, from: BlockPos) -> Option<BlockPos> {
        self.doors
            .iter()
            .min_by_key(|d| {
                let dx = d.pos.x - from.x;
                let dy = d.pos.y - from.y;
                let dz = d.pos.z - from.z;
                dx * dx + dy * dy + dz * dz
            })
            .map(|d| BlockPos::new(d.pos.x + d.inside_dx * 2, d.pos.y, d.pos.z + d.inside_dz * 2))
    }
}

/// Exact vanilla `VillageCollection`: tracks wooden house doors, village centers,
/// Villager breeding (`0.35 * doors`), and village Iron Golem spawning (`>= 10` villagers & `>= 21` doors)!
#[derive(Debug, Clone, Default)]
pub(crate) struct VanillaVillageCollection {
    pub(crate) villages: Vec<VanillaVillage>,
    pub(crate) tick_counter: u64,
}

impl VanillaVillageCollection {
    /// Exact vanilla 5-block sky-visibility asymmetry check along the door's own `BlockDoor.getFacing` axis
    /// (`VillageCollection.java:162-184` — NEVER checks the perpendicular axis!).
    fn check_door_inside_dir(world: &mut ServerWorld, dimension: i32, pos: BlockPos) -> Option<(i32, i32)> {
        let block_state = world.get_block_in_dim(dimension, pos);
        let block_id = block_state >> 4;
        if !matches!(block_id, 64 | 193..=197) || (block_state & 8) != 0 {
            return None;
        }
        // `BlockDoor.getFacing` lower-half facing bits `meta & 3`: 0=EAST(+X), 1=SOUTH(+Z), 2=WEST(-X), 3=NORTH(-Z).
        let (ax, az) = match block_state & 3 {
            0 => (1i32, 0i32),
            1 => (0, 1),
            2 => (-1, 0),
            _ => (0, -1),
        };
        let mut front_sky = 0i32;
        let mut back_sky = 0i32;
        for step in 1..=5 {
            if is_open_sky_at(world, dimension, pos.x + ax * step, pos.y, pos.z + az * step) {
                front_sky += 1;
            }
            if is_open_sky_at(world, dimension, pos.x - ax * step, pos.y, pos.z - az * step) {
                back_sky += 1;
            }
        }
        if front_sky != back_sky {
            // Inside = the side with FEWER open-sky blocks (roofed side)!
            if front_sky < back_sky {
                Some((ax, az))
            } else {
                Some((-ax, -az))
            }
        } else {
            None
        }
    }

    pub(crate) fn add_or_refresh_door(&mut self, dimension: i32, pos: BlockPos, inside_dx: i32, inside_dz: i32) {
        let tick = self.tick_counter;
        // Check if door already belongs to a village
        for v in &mut self.villages {
            if v.dimension != dimension {
                continue;
            }
            if let Some(d) = v.doors.iter_mut().find(|d| d.pos == pos) {
                d.inside_dx = inside_dx;
                d.inside_dz = inside_dz;
                d.last_seen_tick = tick;
                return;
            }
        }
        // Attach to nearest village within `radius + 32`
        let best_idx = self
            .villages
            .iter()
            .enumerate()
            .filter(|(_, v)| v.dimension == dimension)
            .filter_map(|(idx, v)| {
                let dx = v.center.x - pos.x;
                let dy = v.center.y - pos.y;
                let dz = v.center.z - pos.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                let max_r = v.radius + 32;
                (d2 <= max_r * max_r).then_some((d2, idx))
            })
            .min_by_key(|&(d2, _)| d2)
            .map(|(_, idx)| idx);

        let info = VillageDoorInfo {
            pos,
            inside_dx,
            inside_dz,
            last_seen_tick: tick,
        };
        if let Some(idx) = best_idx {
            self.villages[idx].doors.push(info);
            self.villages[idx].recompute_bounds();
        } else {
            let mut v = VanillaVillage {
                dimension: dimension,
                center: pos,
                radius: 32,
                doors: vec![info],
                villager_count: 0,
                golem_count: 0,
                aggressor: None,
                player_reputation: HashMap::new(),
                no_mating_ticks: 0,
            };
            v.recompute_bounds();
            self.villages.push(v);
        }
    }

    /// Record an aggressor against a villager in the nearest village (`Village.addOrRenewAgressor`).
    pub(crate) fn record_aggressor(&mut self, dimension: i32, pos: BlockPos, target: VanillaAiTarget) {
        let tick = self.tick_counter;
        if let Some(v) = self
            .villages
            .iter_mut()
            .filter(|v| v.dimension == dimension && !v.doors.is_empty())
            .filter_map(|v| {
                let dx = v.center.x - pos.x;
                let dy = v.center.y - pos.y;
                let dz = v.center.z - pos.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                let lim = v.radius + 32;
                (d2 <= lim * lim).then_some((d2, v))
            })
            .min_by_key(|&(d2, _)| d2)
            .map(|(_, v)| v)
        {
            v.aggressor = Some((target, tick));
        }
    }

    /// Modify a player's reputation in the nearest village (`-30..=10`, `Village.setReputationForPlayer`).
    pub(crate) fn modify_player_reputation(
        &mut self,
        dimension: i32,
        pos: BlockPos,
        player_name: &str,
        delta: i32,
    ) {
        if let Some(v) = self
            .villages
            .iter_mut()
            .filter(|v| v.dimension == dimension && !v.doors.is_empty())
            .filter_map(|v| {
                let dx = v.center.x - pos.x;
                let dy = v.center.y - pos.y;
                let dz = v.center.z - pos.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                let lim = v.radius + 32;
                (d2 <= lim * lim).then_some((d2, v))
            })
            .min_by_key(|&(d2, _)| d2)
            .map(|(_, v)| v)
        {
            let rep = v.player_reputation.entry(player_name.to_string()).or_insert(0);
            *rep = (*rep + delta).clamp(-30, 10);
        }
    }

    /// Suspend villager mating for 3600 ticks (`Village.endMatingSeason`, `EntityVillager.java:504-508`).
    pub(crate) fn end_mating_season(&mut self, dimension: i32, pos: BlockPos) {
        let until = self.tick_counter.saturating_add(3600);
        if let Some(v) = self
            .villages
            .iter_mut()
            .filter(|v| v.dimension == dimension && !v.doors.is_empty())
            .filter_map(|v| {
                let dx = v.center.x - pos.x;
                let dy = v.center.y - pos.y;
                let dz = v.center.z - pos.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                let lim = v.radius + 32;
                (d2 <= lim * lim).then_some((d2, v))
            })
            .min_by_key(|&(d2, _)| d2)
            .map(|(_, v)| v)
        {
            v.no_mating_ticks = until;
        }
    }

    /// Find nearest village to `(dim, pos)` within `max_extra_dist` beyond its radius.
    pub(crate) fn nearest_village(&self, dimension: i32, pos: BlockPos, max_extra_dist: i32) -> Option<&VanillaVillage> {
        self.villages
            .iter()
            .filter(|v| v.dimension == dimension && !v.doors.is_empty())
            .filter_map(|v| {
                let dx = v.center.x - pos.x;
                let dy = v.center.y - pos.y;
                let dz = v.center.z - pos.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                let lim = v.radius + max_extra_dist;
                (d2 <= lim * lim).then_some((d2, v))
            })
            .min_by_key(|&(d2, _)| d2)
            .map(|(_, v)| v)
    }

    /// Periodic village tick (runs every 20 ticks): scans doors around Villagers, prunes broken doors,
    /// updates villager/golem counts, triggers vanilla Villager breeding & Village Iron Golem spawning!
    pub(crate) fn tick(
        &mut self,
        world: &mut ServerWorld,
        players: &HashMap<u64, ConnectedPlayer>,
        next_entity_id: &mut i32,
    ) {
        self.tick_counter = self.tick_counter.saturating_add(1);
        if !self.tick_counter.is_multiple_of(20) {
            return;
        }

        // Snapshot villager & golem positions
        let villagers: Vec<(i32, i32, f64, f64, f64, bool)> = world
            .mobs
            .iter()
            .filter(|m| m.mob_type == MOB_ID_VILLAGER && m.hp > 0.0)
            .map(|m| (m.entity_id, m.dimension, m.x, m.y, m.z, m.is_baby))
            .collect();
        if villagers.is_empty() && self.villages.is_empty() {
            return;
        }
        let golems: Vec<(i32, f64, f64, f64)> = world
            .mobs
            .iter()
            .filter(|m| m.mob_type == 99 && m.hp > 0.0)
            .map(|m| (m.dimension, m.x, m.y, m.z))
            .collect();

        // Scan ±16 XZ / ±4 Y around up to 4 villagers per second (rotates via tick_counter)
        let vlen = villagers.len();
        if vlen > 0 {
            let start = ((self.tick_counter / 20) as usize * 4) % vlen;
            let count = vlen.min(4);
            for offset in 0..count {
                let (_, vdim, vx, vy, vz, _) = villagers[(start + offset) % vlen];
                let vbx = vx.floor() as i32;
                let vby = vy.floor() as i32;
                let vbz = vz.floor() as i32;
                for dx in -16..=16 {
                    let bx = vbx + dx;
                    for dz in -16..=16 {
                        let bz = vbz + dz;
                        if !is_chunk_loaded_in_dim(world, vdim, bx >> 4, bz >> 4) {
                            continue;
                        }
                        for dy in -4..=4 {
                            let by = vby + dy;
                            if !(1..254).contains(&by) {
                                continue;
                            }
                            let block_pos = BlockPos::new(bx, by, bz);
                            let block_state = world.get_block_in_dim(vdim, block_pos);
                            if matches!(block_state >> 4, 64 | 193..=197) && (block_state & 8) == 0
                                && let Some((idx, idz)) = Self::check_door_inside_dir(world, vdim, block_pos)
                            {
                                self.add_or_refresh_door(vdim, block_pos, idx, idz);
                            }
                        }
                    }
                }
            }
        }

        // Prune broken/stale doors (> 1200 ticks = 60s) and update villager/golem counts
        let cur_tick = self.tick_counter;
        let mut spawn_golems: Vec<(i32, f64, f64, f64)> = Vec::new();
        let mut spawn_baby_villagers: Vec<(i32, f64, f64, f64)> = Vec::new();

        for v in &mut self.villages {
            let vdim = v.dimension;
            if let Some((_, seen_tick)) = v.aggressor
                && cur_tick.saturating_sub(seen_tick) > 300
            {
                v.aggressor = None;
            }
            v.doors.retain(|d| {
                if cur_tick.saturating_sub(d.last_seen_tick) > 1200 {
                    return false;
                }
                let block_state = world.get_block_in_dim(vdim, d.pos);
                matches!(block_state >> 4, 64 | 193..=197) && (block_state & 8) == 0
            });
            v.recompute_bounds();
            if v.doors.is_empty() {
                continue;
            }
            let r = f64::from(v.radius);
            let cx = f64::from(v.center.x) + 0.5;
            let cy = f64::from(v.center.y);
            let cz = f64::from(v.center.z) + 0.5;
            // Exact vanilla `Village.updateNumVillagers` / `updateNumIronGolems` (`Village.java:107-140`):
            // bounding box `center ± (radius, 4, radius)` and clears `playerReputation` when `numVillagers == 0`!
            v.villager_count = villagers
                .iter()
                .filter(|&&(_, dim, x, y, z, _)| {
                    dim == vdim
                        && (x - cx).abs() <= r
                        && (z - cz).abs() <= r
                        && (y - cy).abs() <= 4.0
                })
                .count();
            if v.villager_count == 0 {
                v.player_reputation.clear();
            }
            v.golem_count = golems
                .iter()
                .filter(|&&(dim, x, y, z)| {
                    dim == vdim
                        && (x - cx).abs() <= r
                        && (z - cz).abs() <= r
                        && (y - cy).abs() <= 4.0
                })
                .count();

            // Exact vanilla Iron Golem village spawn (`Village.java:63-105`):
            // >=10 villagers, >20 doors, 1 golem per 10 villagers, solid top surface below + clear `2x4x2` non-normal-cube volume!
            if v.villager_count >= 10
                && v.doors.len() > 20
                && v.golem_count < v.villager_count / 10
                && world.rng.next_int(350) == 0
            {
                for _ in 0..10 {
                    let gx = v.center.x + (world.rng.next_int(16) as i32 - 8);
                    let gy = (v.center.y + (world.rng.next_int(6) as i32 - 3)).clamp(2, 250);
                    let gz = v.center.z + (world.rng.next_int(16) as i32 - 8);
                    let dx_c = gx - v.center.x;
                    let dy_c = gy - v.center.y;
                    let dz_c = gz - v.center.z;
                    if dx_c * dx_c + dy_c * dy_c + dz_c * dz_c >= v.radius * v.radius {
                        continue;
                    }
                    let below = BlockPos::new(gx, gy - 1, gz);
                    if !is_solid_support_block(world.get_block_in_dim(vdim, below)) {
                        continue;
                    }
                    let mut clear = true;
                    'golem_vol: for ix in (gx - 1)..(gx + 1) {
                        for iy in gy..(gy + 4) {
                            for iz in (gz - 1)..(gz + 1) {
                                if is_solid_support_block(
                                    world.get_block_in_dim(vdim, BlockPos::new(ix, iy, iz)),
                                ) {
                                    clear = false;
                                    break 'golem_vol;
                                }
                            }
                        }
                    }
                    if clear {
                        spawn_golems.push((vdim, f64::from(gx), f64::from(gy), f64::from(gz)));
                        break;
                    }
                }
            }

            // Exact vanilla Villager breeding (`EntityAIVillagerMate`, `EntityVillager.java:608-680`):
            // requires `isMatingSeason()`, `villager_count < floor(doors * 0.35)`, AND both adults willing!
            if v.is_mating_season(cur_tick) && v.villager_count < v.max_villagers() && world.rng.next_int(25) == 0 {
                let adults: Vec<(i32, f64, f64, f64)> = villagers
                    .iter()
                    .filter(|&&(eid, dim, x, y, z, baby)| {
                        dim == vdim
                            && !baby
                            && (x - cx).abs() <= r
                            && (z - cz).abs() <= r
                            && (y - cy).abs() <= 9.0
                            && world
                                .mob_extra
                                .get(&eid)
                                .is_some_and(|e| e.villager_willing_to_mate)
                    })
                    .map(|&(eid, _, x, y, z, _)| (eid, x, y, z))
                    .collect();
                'pair: for i in 0..adults.len() {
                    for j in (i + 1)..adults.len() {
                        let dx = adults[i].1 - adults[j].1;
                        let dy = adults[i].2 - adults[j].2;
                        let dz = adults[i].3 - adults[j].3;
                        if dx * dx + dy * dy + dz * dz <= 16.0 {
                            world.mob_extra.entry(adults[i].0).or_default().villager_willing_to_mate = false;
                            world.mob_extra.entry(adults[j].0).or_default().villager_willing_to_mate = false;
                            let mx = (adults[i].1 + adults[j].1) * 0.5;
                            let my = adults[i].2.max(adults[j].2);
                            let mz = (adults[i].3 + adults[j].3) * 0.5;
                            spawn_baby_villagers.push((vdim, mx, my, mz));
                            break 'pair;
                        }
                    }
                }
            }
        }
        self.villages.retain(|v| !v.doors.is_empty());

        for (dim, gx, gy, gz) in spawn_golems {
            let _ = spawn_server_mob_in_dim(99, dim, gx, gy, gz, world, players, next_entity_id);
        }
        for (dim, bx, by, bz) in spawn_baby_villagers {
            if let Some(eid) = spawn_server_mob_in_dim(MOB_ID_VILLAGER, dim, bx, by, bz, world, players, next_entity_id) {
                if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == eid) {
                    m.is_baby = true;
                    m.growth_ticks = -24_000;
                }
                broadcast_dim(players, dim, &pkt_entity_metadata_age(eid, -1));
                broadcast_dim(
                    players,
                    dim,
                    &pkt_particles(34, false, bx as f32, (by + 1.5) as f32, bz as f32, 0.4, 0.4, 0.4, 0.0, 5, &[]),
                );
            }
        }
    }
}
