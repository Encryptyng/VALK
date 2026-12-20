//! Minecraft 1.8.9 world lighting BFS engine, weather state, and world border.
//!
//! References:
//! - `net.minecraft.world.World` (`checkLightFor`, `getRawLight`, `updateWeather`)
//! - `net.minecraft.world.chunk.Chunk` (`relightBlock`)
//! - `net.minecraft.world.border.WorldBorder`

use valkyria_core::ChunkPos;

use crate::{ChunkColumn, ClientWorld, block_props};

/// Vanilla Minecraft 1.8.9 default world border diameter (`6.0E7` blocks).
pub const DEFAULT_WORLD_BORDER_DIAMETER: f64 = 60_000_000.0;

/// Vanilla Minecraft 1.8.9 maximum horizontal world coordinate (`29_999_984`).
pub const MAX_WORLD_BORDER_RADIUS: f64 = 29_999_984.0;

/// Cardinal 6-neighbor offsets `(dx, dy, dz)`.
const CARDINAL_OFFSETS: [(i32, i32, i32); 6] = [
    (-1, 0, 0),
    (1, 0, 0),
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
];

/// Returns the Minecraft 1.8.9 light opacity (`0..=15`) of a block state from `BlockProps.light_opacity`.
///
/// - Opaque blocks, half slabs, stairs, farmland, TNT, and 8-layer snow return `15` (blocking all light).
/// - Water (`8`, `9`) and ice (`79`) return `3`.
/// - Leaves (`18`, `161`) and cobweb (`30`) return `1`.
/// - Air, glass, glowstone, sea lantern, torches, and other non-opaque blocks return `0`.
#[inline]
pub const fn block_light_opacity(state: u16) -> u8 {
    let op = block_props(state).light_opacity;
    if op > 15 { 15 } else { op }
}

/// 256-byte L1-resident compile-time LUT of `effective_raw_light_opacity` indexed by `block_id`
/// (`state >> 4`, clamped to `0..256`; unknown IDs `>= 198` map to `0` = air).
pub(crate) const EFFECTIVE_RAW_OPACITY_BY_ID: [u8; 256] = {
    let mut lut = [0u8; 256];
    let mut id = 0usize;
    while id < 256 {
        let p = block_props((id as u16) << 4);
        let op = if p.light_opacity > 15 { 15 } else { p.light_opacity };
        lut[id] = if op >= 15 && p.light_emission > 0 { 1 } else { op };
        id += 1;
    }
    lut
};

/// 256-byte L1-resident compile-time LUT of clamped `light_emission` (`0..=15`) indexed by `block_id`.
pub(crate) const LIGHT_EMISSION_BY_ID: [u8; 256] = {
    let mut lut = [0u8; 256];
    let mut id = 0usize;
    while id < 256 {
        let em = block_props((id as u16) << 4).light_emission;
        lut[id] = if em > 15 { 15 } else { em };
        id += 1;
    }
    lut
};

/// Fast O(1) effective raw light opacity lookup via L1-resident 256-byte LUT (matches
/// [`effective_raw_light_opacity`] bit-for-bit across all `0..=65535` block states).
#[inline(always)]
pub(crate) const fn fast_effective_raw_opacity(state: u16) -> u8 {
    let block_id = (state >> 4) as usize;
    if block_id < 256 {
        EFFECTIVE_RAW_OPACITY_BY_ID[block_id]
    } else {
        0
    }
}

/// Fast O(1) clamped light emission lookup via L1-resident 256-byte LUT.
#[inline(always)]
pub(crate) const fn fast_light_emission(state: u16) -> u8 {
    let block_id = (state >> 4) as usize;
    if block_id < 256 {
        LIGHT_EMISSION_BY_ID[block_id]
    } else {
        0
    }
}

/// Returns the effective raw light opacity (`0..=15`) matching vanilla `World.java::getRawLight`:
/// opaque light-emitting blocks (`opacity >= 15 && light_emission > 0`, e.g. Lit Furnace,
/// Glowstone, Lit Redstone Lamp, Jack o'Lantern) use effective opacity `1` instead of `15`.
#[inline]
pub const fn effective_raw_light_opacity(state: u16) -> u8 {
    fast_effective_raw_opacity(state)
}

/// Returns the per-step attenuation (`1..=15`) for block light entering `state`.
///
/// Matches `World.java::getRawLight`: light-emitting blocks (such as glowstone,
/// sea lantern, lit redstone lamp, lit furnace) use step opacity `1` rather than `15`
/// so their own emission is preserved and can propagate outward.
#[inline]
const fn block_light_step_opacity(state: u16) -> u8 {
    let op = effective_raw_light_opacity(state);
    if op < 1 { 1 } else { op }
}

#[derive(Default)]
struct LocalLightScratch {
    add_queue: Vec<(i32, i32, i32, u8)>,
    remove_queue: Vec<(i32, i32, i32, u8)>,
    emitter_seeds: Vec<(i32, i32, i32, u8)>,
    direct_seeds: Vec<(i32, i32, i32, u8)>,
    cleared_off_column: Vec<(i32, i32, i32)>,
    columns: Vec<(i32, i32)>,
}

std::thread_local! {
    static LOCAL_LIGHT_SCRATCH: std::cell::RefCell<LocalLightScratch> =
        std::cell::RefCell::new(LocalLightScratch::default());
}

/// Zero-HashMap 3×3 Starlight local chunk grid extracted temporarily from [`ClientWorld`]
/// for O(1) array-indexed light reads/writes and coalesced chunk-dirty marking.
///
/// Any single-edit 15-block light propagation (`±14` blocks from any voxel in the center chunk)
/// stays strictly within `±1` chunk (`3×3` = 9 slots, cutting chunk HashMap remove/reinsert churn
/// by 2.78× vs 5×5); rare multi-chunk spillover falls back seamlessly to `world.chunks`.
struct LocalLightGrid<'a> {
    world: &'a mut ClientWorld,
    min_cx: i32,
    min_cz: i32,
    cols: [Option<ChunkColumn>; 9],
    /// Bit `slot` (`0..9`) = chunk was directly mutated (needs `dirty = true`, `bump_version()`, `dirty_chunks`).
    mutated_mask: u32,
    /// Bit `slot` (`0..9`) = neighbor chunk borders a mutated voxel (needs `dirty = true`, `dirty_chunks`).
    border_dirty_mask: u32,
}

impl<'a> LocalLightGrid<'a> {
    fn new(world: &'a mut ClientWorld, center_cx: i32, center_cz: i32) -> Self {
        let min_cx = center_cx - 1;
        let min_cz = center_cz - 1;
        let mut cols: [Option<ChunkColumn>; 9] = std::array::from_fn(|_| None);
        for dz in 0..3i32 {
            for dx in 0..3i32 {
                let chunk_pos = ChunkPos::new(min_cx + dx, min_cz + dz);
                if let Some(chunk) = world.chunks.remove(&chunk_pos) {
                    cols[(dz * 3 + dx) as usize] = Some(chunk);
                }
            }
        }
        Self {
            world,
            min_cx,
            min_cz,
            cols,
            mutated_mask: 0,
            border_dirty_mask: 0,
        }
    }

    #[inline(always)]
    fn slot_of(&self, cx: i32, cz: i32) -> Option<usize> {
        let ox = (cx - self.min_cx) as u32;
        let oz = (cz - self.min_cz) as u32;
        if ox < 3 && oz < 3 {
            Some((oz * 3 + ox) as usize)
        } else {
            None
        }
    }

    #[inline(always)]
    fn get_col(&self, cx: i32, cz: i32) -> Option<&ChunkColumn> {
        if let Some(slot) = self.slot_of(cx, cz) {
            self.cols[slot].as_ref()
        } else {
            self.world.chunks.get(&ChunkPos::new(cx, cz))
        }
    }

    #[inline(always)]
    fn get_block(&self, wx: i32, wy: i32, wz: i32) -> u16 {
        if !(0..256).contains(&wy) {
            return crate::blocks::AIR;
        }
        match self.get_col(wx >> 4, wz >> 4) {
            Some(chunk) => chunk.get_block((wx & 15) as usize, wy as usize, (wz & 15) as usize),
            None => crate::blocks::AIR,
        }
    }

    #[inline(always)]
    fn get_block_light(&self, wx: i32, wy: i32, wz: i32) -> Option<u8> {
        if !(0..256).contains(&wy) {
            return None;
        }
        let chunk = self.get_col(wx >> 4, wz >> 4)?;
        Some(chunk.get_block_light((wx & 15) as usize, wy as usize, (wz & 15) as usize))
    }

    #[inline(always)]
    fn get_sky_light(&self, wx: i32, wy: i32, wz: i32) -> Option<u8> {
        if !(0..256).contains(&wy) {
            return None;
        }
        let chunk = self.get_col(wx >> 4, wz >> 4)?;
        Some(chunk.get_sky_light((wx & 15) as usize, wy as usize, (wz & 15) as usize))
    }

    #[inline(always)]
    fn mark_dirty_cell(&mut self, cx: i32, cz: i32, lx: usize, lz: usize) {
        let dx = if lx == 0 {
            -1
        } else if lx == 15 {
            1
        } else {
            0
        };
        let dz = if lz == 0 {
            -1
        } else if lz == 15 {
            1
        } else {
            0
        };
        if let Some(slot) = self.slot_of(cx, cz) {
            self.mutated_mask |= 1u32 << slot;
        } else {
            let chunk_pos = ChunkPos::new(cx, cz);
            if let Some(chunk) = self.world.chunks.get_mut(&chunk_pos) {
                chunk.dirty = true;
                chunk.bump_version();
                self.world.dirty_chunks.insert(chunk_pos);
                self.world.bump_content_version();
            }
        }
        if dx != 0 {
            self.mark_border_neighbor(cx + dx, cz);
        }
        if dz != 0 {
            self.mark_border_neighbor(cx, cz + dz);
        }
        if dx != 0 && dz != 0 {
            self.mark_border_neighbor(cx + dx, cz + dz);
        }
    }

    #[inline(always)]
    fn mark_border_neighbor(&mut self, nx: i32, nz: i32) {
        if let Some(slot) = self.slot_of(nx, nz) {
            self.border_dirty_mask |= 1u32 << slot;
        } else {
            let n = ChunkPos::new(nx, nz);
            if let Some(chunk) = self.world.chunks.get_mut(&n) {
                chunk.dirty = true;
                self.world.dirty_chunks.insert(n);
            }
        }
    }

    #[inline]
    fn set_block_light(&mut self, wx: i32, wy: i32, wz: i32, val: u8) -> bool {
        if !(0..256).contains(&wy) {
            return false;
        }
        let clamped = val.min(15);
        let cx = wx >> 4;
        let cz = wz >> 4;
        let lx = (wx & 15) as usize;
        let ly = (wy & 15) as usize;
        let lz = (wz & 15) as usize;
        let sec_idx = (wy >> 4) as usize;
        let col_opt = if let Some(slot) = self.slot_of(cx, cz) {
            self.cols[slot].as_mut()
        } else {
            self.world.chunks.get_mut(&ChunkPos::new(cx, cz))
        };
        let Some(chunk) = col_opt else {
            return false;
        };
        if chunk.sections[sec_idx].is_none() {
            if clamped == 0 {
                return false;
            }
            let section = chunk.new_section_with_sky_visibility(sec_idx);
            chunk.sections[sec_idx] = Some(section);
        }
        let section = chunk.sections[sec_idx].as_mut().expect("section initialized");
        if section.get_block_light(lx, ly, lz) == clamped {
            return false;
        }
        section.set_block_light(lx, ly, lz, clamped);
        self.mark_dirty_cell(cx, cz, lx, lz);
        true
    }

    #[inline]
    fn set_sky_light(&mut self, wx: i32, wy: i32, wz: i32, val: u8) -> bool {
        if !(0..256).contains(&wy) {
            return false;
        }
        let clamped = val.min(15);
        let cx = wx >> 4;
        let cz = wz >> 4;
        let lx = (wx & 15) as usize;
        let ly = (wy & 15) as usize;
        let lz = (wz & 15) as usize;
        let sec_idx = (wy >> 4) as usize;
        let col_opt = if let Some(slot) = self.slot_of(cx, cz) {
            self.cols[slot].as_mut()
        } else {
            self.world.chunks.get_mut(&ChunkPos::new(cx, cz))
        };
        let Some(chunk) = col_opt else {
            return false;
        };
        if chunk.sections[sec_idx].is_none() {
            let default_sky = chunk.get_sky_light(lx, wy as usize, lz);
            if clamped == default_sky {
                return false;
            }
            let section = chunk.new_section_with_sky_visibility(sec_idx);
            chunk.sections[sec_idx] = Some(section);
        }
        let section = chunk.sections[sec_idx].as_mut().expect("section initialized");
        if section.get_sky_light(lx, ly, lz) == clamped {
            return false;
        }
        section.set_sky_light(lx, ly, lz, clamped);
        self.mark_dirty_cell(cx, cz, lx, lz);
        true
    }

    fn compute_raw_block_light(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        let state = self.get_block(wx, wy, wz);
        let emission = fast_light_emission(state);
        if fast_effective_raw_opacity(state) >= 15 && emission == 0 {
            return 0;
        }
        let step = block_light_step_opacity(state);
        let mut best = emission;
        if best >= 14 {
            return best;
        }
        for (dx, dy, dz) in CARDINAL_OFFSETS {
            if let Some(n_light) = self.get_block_light(wx + dx, wy + dy, wz + dz) {
                let candidate = n_light.saturating_sub(step);
                if candidate > best {
                    best = candidate;
                }
            }
        }
        best
    }

    fn propagate_block_light_add(&mut self, add_queue: &mut Vec<(i32, i32, i32, u8)>) {
        let mut head = 0usize;
        while head < add_queue.len() {
            let (x, y, z, level) = add_queue[head];
            head += 1;
            let Some(cur) = self.get_block_light(x, y, z) else {
                continue;
            };
            if cur > level || cur <= 1 {
                continue;
            }
            for (dx, dy, dz) in CARDINAL_OFFSETS {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                let Some(n_cur) = self.get_block_light(nx, ny, nz) else {
                    continue;
                };
                let n_state = self.get_block(nx, ny, nz);
                if effective_raw_light_opacity(n_state) >= 15 {
                    continue;
                }
                let step = block_light_step_opacity(n_state);
                let propagated = cur.saturating_sub(step);
                if propagated > n_cur {
                    self.set_block_light(nx, ny, nz, propagated);
                    if propagated > 1 {
                        add_queue.push((nx, ny, nz, propagated));
                    }
                }
            }
        }
    }

    fn propagate_sky_light_add(&mut self, add_queue: &mut Vec<(i32, i32, i32, u8)>) {
        let mut head = 0usize;
        while head < add_queue.len() {
            let (x, y, z, level) = add_queue[head];
            head += 1;
            let Some(cur) = self.get_sky_light(x, y, z) else {
                continue;
            };
            if cur > level || cur == 0 {
                continue;
            }
            for (dx, dy, dz) in CARDINAL_OFFSETS {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                let Some(n_cur) = self.get_sky_light(nx, ny, nz) else {
                    continue;
                };
                let n_op = effective_raw_light_opacity(self.get_block(nx, ny, nz));
                if n_op >= 15 {
                    continue;
                }
                let propagated = if dy == -1 && cur == 15 && n_op == 0 {
                    15
                } else {
                    cur.saturating_sub(n_op.max(1))
                };
                if propagated > n_cur {
                    self.set_sky_light(nx, ny, nz, propagated);
                    if propagated > 1 || (propagated == 15 && dy == -1) {
                        add_queue.push((nx, ny, nz, propagated));
                    }
                }
            }
        }
    }

    fn compute_column_direct_sky(&self, wx: i32, wz: i32) -> [u8; 256] {
        let mut direct = [0u8; 256];
        let Some(chunk) = self.get_col(wx >> 4, wz >> 4) else {
            return direct;
        };
        if !chunk.has_sky {
            return direct;
        }
        let lx = (wx & 15) as usize;
        let lz = (wz & 15) as usize;
        let mut sky: u8 = 15;
        let mut seen_attenuator = false;
        for sec_idx in (0..16).rev() {
            let base_y = sec_idx << 4;
            if chunk.sections[sec_idx].is_none() && !seen_attenuator {
                direct[base_y..base_y + 16].fill(15);
                continue;
            }
            if sky == 0 {
                break;
            }
            for ly in (0..16).rev() {
                let y = base_y | ly;
                let state = match &chunk.sections[sec_idx] {
                    Some(sec) => sec.get(lx, ly, lz),
                    None => crate::blocks::AIR,
                };
                let op = effective_raw_light_opacity(state);
                if !seen_attenuator {
                    if op == 0 {
                        direct[y] = 15;
                    } else {
                        seen_attenuator = true;
                        sky = sky.saturating_sub(op);
                        direct[y] = sky;
                    }
                } else if op >= 15 {
                    sky = 0;
                    direct[y] = 0;
                } else {
                    sky = sky.saturating_sub(op.max(1));
                    direct[y] = sky;
                }
            }
        }
        direct
    }

    fn relight_block(&mut self, wx: i32, wy: i32, wz: i32) {
        let Some(old_light) = self.get_block_light(wx, wy, wz) else {
            return;
        };
        let state = self.get_block(wx, wy, wz);
        let new_emission = fast_light_emission(state);
        let raw_light = self.compute_raw_block_light(wx, wy, wz);

        LOCAL_LIGHT_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let LocalLightScratch {
                add_queue,
                remove_queue,
                emitter_seeds,
                ..
            } = &mut *scratch;
            add_queue.clear();

            if raw_light > old_light {
                self.set_block_light(wx, wy, wz, raw_light);
                add_queue.push((wx, wy, wz, raw_light));
                self.propagate_block_light_add(add_queue);
                return;
            }

            if raw_light < old_light {
                remove_queue.clear();
                emitter_seeds.clear();

                self.set_block_light(wx, wy, wz, 0);
                remove_queue.push((wx, wy, wz, old_light));
                if new_emission > 0 {
                    emitter_seeds.push((wx, wy, wz, new_emission));
                }

                let mut r_head = 0usize;
                while r_head < remove_queue.len() {
                    let (x, y, z, prev_level) = remove_queue[r_head];
                    r_head += 1;
                    for (dx, dy, dz) in CARDINAL_OFFSETS {
                        let nx = x + dx;
                        let ny = y + dy;
                        let nz = z + dz;
                        let Some(n_light) = self.get_block_light(nx, ny, nz) else {
                            continue;
                        };
                        if n_light == 0 {
                            continue;
                        }
                        let n_emission = fast_light_emission(self.get_block(nx, ny, nz));
                        if n_light < prev_level {
                            if n_emission > 0 && n_light == n_emission {
                                add_queue.push((nx, ny, nz, n_light));
                            } else {
                                self.set_block_light(nx, ny, nz, 0);
                                remove_queue.push((nx, ny, nz, n_light));
                                if n_emission > 0 {
                                    emitter_seeds.push((nx, ny, nz, n_emission));
                                }
                            }
                        } else {
                            add_queue.push((nx, ny, nz, n_light));
                        }
                    }
                }

                for &(ex, ey, ez, em) in emitter_seeds.iter() {
                    let cur = self.get_block_light(ex, ey, ez).unwrap_or(0);
                    if em > cur {
                        self.set_block_light(ex, ey, ez, em);
                    }
                    add_queue.push((ex, ey, ez, cur.max(em)));
                }

                self.propagate_block_light_add(add_queue);
            }
        });
    }

    fn relight_sky(&mut self, wx: i32, wy: i32, wz: i32) {
        if !(0..256).contains(&wy) {
            return;
        }
        let cx = wx >> 4;
        let cz = wz >> 4;
        let has_sky = match self.get_col(cx, cz) {
            Some(chunk) => chunk.has_sky,
            None => return,
        };
        if !has_sky {
            return;
        }

        let direct_sky = self.compute_column_direct_sky(wx, wz);

        LOCAL_LIGHT_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let LocalLightScratch {
                add_queue,
                remove_queue,
                direct_seeds,
                cleared_off_column,
                columns,
                ..
            } = &mut *scratch;
            remove_queue.clear();
            add_queue.clear();
            direct_seeds.clear();
            cleared_off_column.clear();
            columns.clear();

            let old_sky_at_edit = self.get_sky_light(wx, wy, wz).unwrap_or(0);
            let direct_above = if wy + 1 < 256 {
                direct_sky[(wy + 1) as usize]
            } else {
                15
            };
            let vertical_exposure_changed =
                direct_above > 0 || direct_sky[wy as usize] != old_sky_at_edit;
            if vertical_exposure_changed {
                for y in (0..=wy).rev() {
                    let sec_is_none = self
                        .get_col(cx, cz)
                        .is_some_and(|chunk| chunk.sections[(y >> 4) as usize].is_none());
                    let Some(old_sky) = self.get_sky_light(wx, y, wz) else {
                        continue;
                    };
                    let target_direct = direct_sky[y as usize];
                    if target_direct > old_sky {
                        self.set_sky_light(wx, y, wz, target_direct);
                        add_queue.push((wx, y, wz, target_direct));
                    } else if target_direct < old_sky {
                        if y < wy && direct_above == 0 {
                            break;
                        }
                        self.set_sky_light(wx, y, wz, 0);
                        let prev_sky = if sec_is_none {
                            old_sky.max(direct_above)
                        } else {
                            old_sky
                        };
                        remove_queue.push((wx, y, wz, prev_sky));
                        if target_direct > 0 {
                            direct_seeds.push((wx, y, wz, target_direct));
                        }
                    } else if sec_is_none
                        && y < wy
                        && direct_above > 0
                        && target_direct < direct_above
                    {
                        remove_queue.push((wx, y, wz, direct_above));
                        if target_direct > 0 {
                            direct_seeds.push((wx, y, wz, target_direct));
                        }
                    } else if y < wy
                        && old_sky == 0
                        && fast_effective_raw_opacity(self.get_block(wx, y, wz)) >= 15
                    {
                        break;
                    }
                }
            }

            let mut r_head = 0usize;
            while r_head < remove_queue.len() {
                let (x, y, z, prev_level) = remove_queue[r_head];
                r_head += 1;
                for (dx, dy, dz) in CARDINAL_OFFSETS {
                    let nx = x + dx;
                    let ny = y + dy;
                    let nz = z + dz;
                    let Some(n_sky) = self.get_sky_light(nx, ny, nz) else {
                        continue;
                    };
                    if n_sky == 0 {
                        continue;
                    }
                    if n_sky < prev_level {
                        self.set_sky_light(nx, ny, nz, 0);
                        remove_queue.push((nx, ny, nz, n_sky));
                        if nx != wx || nz != wz {
                            cleared_off_column.push((nx, ny, nz));
                        }
                    } else {
                        add_queue.push((nx, ny, nz, n_sky));
                    }
                }
            }

            if !cleared_off_column.is_empty() {
                columns.extend(cleared_off_column.iter().map(|&(vx, _, vz)| (vx, vz)));
                columns.sort_unstable();
                columns.dedup();
                for &(vx_c, vz_c) in columns.iter() {
                    let col_direct = self.compute_column_direct_sky(vx_c, vz_c);
                    for &(vx, vy, vz) in cleared_off_column.iter() {
                        if vx == vx_c && vz == vz_c && (0..256).contains(&vy) {
                            let direct_val = col_direct[vy as usize];
                            if direct_val > 0 {
                                direct_seeds.push((vx, vy, vz, direct_val));
                            }
                        }
                    }
                }
            }

            for &(sx, sy, sz, val) in direct_seeds.iter() {
                let cur = self.get_sky_light(sx, sy, sz).unwrap_or(0);
                if val > cur {
                    self.set_sky_light(sx, sy, sz, val);
                }
                add_queue.push((sx, sy, sz, cur.max(val)));
            }

            let origin_op = fast_effective_raw_opacity(self.get_block(wx, wy, wz));
            if origin_op < 15 {
                let cur_origin = self.get_sky_light(wx, wy, wz).unwrap_or(0);
                let mut best_from_neighbors = cur_origin;
                for (dx, dy, dz) in CARDINAL_OFFSETS {
                    if let Some(n_sky) = self.get_sky_light(wx + dx, wy + dy, wz + dz) {
                        let candidate = if dy == 1 && n_sky == 15 && origin_op == 0 {
                            15
                        } else {
                            n_sky.saturating_sub(origin_op.max(1))
                        };
                        if candidate > best_from_neighbors {
                            best_from_neighbors = candidate;
                        }
                    }
                }
                if best_from_neighbors > cur_origin {
                    self.set_sky_light(wx, wy, wz, best_from_neighbors);
                    add_queue.push((wx, wy, wz, best_from_neighbors));
                }
            }

            self.propagate_sky_light_add(add_queue);
        });
    }
}

impl Drop for LocalLightGrid<'_> {
    fn drop(&mut self) {
        let any_dirty = self.mutated_mask | self.border_dirty_mask;
        if self.mutated_mask != 0 {
            self.world.bump_content_version();
        }
        for slot in 0..9usize {
            if let Some(mut chunk) = self.cols[slot].take() {
                let bit = 1u32 << slot;
                let chunk_pos = chunk.pos;
                if (any_dirty & bit) != 0 {
                    chunk.dirty = true;
                    if (self.mutated_mask & bit) != 0 {
                        chunk.bump_version();
                    }
                    self.world.dirty_chunks.insert(chunk_pos);
                }
                self.world.chunks.insert(chunk_pos, chunk);
            }
        }
    }
}

/// Recomputes block light around a modified block at `(wx, wy, wz)` using two-phase Starlight
/// flat-grid BFS (zero HashMap lookups inside the 5×5 local chunk neighborhood).
#[cfg(test)]
fn relight_block_at(world: &mut ClientWorld, wx: i32, wy: i32, wz: i32) {
    if !(0..256).contains(&wy) {
        return;
    }
    let mut grid = LocalLightGrid::new(world, wx >> 4, wz >> 4);
    grid.relight_block(wx, wy, wz);
}

/// Recomputes vertical sky light column exposure and horizontal/vertical BFS propagation
/// after a block modification at `(wx, wy, wz)` using Starlight flat-grid BFS.
#[cfg(test)]
fn relight_sky_at(world: &mut ClientWorld, wx: i32, wy: i32, wz: i32) {
    if !(0..256).contains(&wy) {
        return;
    }
    let mut grid = LocalLightGrid::new(world, wx >> 4, wz >> 4);
    grid.relight_sky(wx, wy, wz);
}

/// Convenience helper updating both sky light and block light at `(wx, wy, wz)` inside a single
/// shared 5×5 [`LocalLightGrid`], matching `World.java::checkLight`.
pub fn relight_at(world: &mut ClientWorld, wx: i32, wy: i32, wz: i32) {
    if !(0..256).contains(&wy) {
        return;
    }
    let mut grid = LocalLightGrid::new(world, wx >> 4, wz >> 4);
    grid.relight_sky(wx, wy, wz);
    grid.relight_block(wx, wy, wz);
}

/// Client-side weather state matching `World.java` (`updateWeather`, `getRainStrength`,
/// `getThunderStrength`) and `S2BPacketChangeGameState`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WeatherState {
    pub raining: bool,
    pub thundering: bool,
    pub rain_strength: f32,
    pub prev_rain_strength: f32,
    pub thunder_strength: f32,
    pub prev_thunder_strength: f32,
}

impl WeatherState {
    /// Creates a clear weather state (`raining = false`, `thundering = false`, strengths `0.0`).
    pub const fn new() -> Self {
        Self {
            raining: false,
            thundering: false,
            rain_strength: 0.0,
            prev_rain_strength: 0.0,
            thunder_strength: 0.0,
            prev_thunder_strength: 0.0,
        }
    }

    /// Applies an `S2BPacketChangeGameState` update (`NetHandlerPlayClient.handleChangeGameState`).
    ///
    /// Handled reasons:
    /// - `1`: begin rain (`raining = true; rain_strength = 0.0; prev_rain_strength = 0.0`)
    /// - `2`: end rain (`raining = false; rain_strength = 1.0; prev_rain_strength = 1.0`)
    /// - `7`: set rain strength (`value` clamped to `0.0..=1.0`)
    /// - `8`: set thunder strength (`value` clamped to `0.0..=1.0`)
    pub fn apply_game_state(&mut self, reason: u8, value: f32) {
        match reason {
            1 => {
                self.raining = true;
                self.rain_strength = 0.0;
                self.prev_rain_strength = 0.0;
            }
            2 => {
                self.raining = false;
                self.rain_strength = 1.0;
                self.prev_rain_strength = 1.0;
            }
            7 => {
                let v = value.clamp(0.0, 1.0);
                self.prev_rain_strength = v;
                self.rain_strength = v;
            }
            8 => {
                let v = value.clamp(0.0, 1.0);
                self.prev_thunder_strength = v;
                self.thunder_strength = v;
            }
            _ => {}
        }
    }

    /// Advances weather by one 20 Hz game tick with the exact `±0.01` ramp from
    /// `World.java::updateWeather`.
    pub fn tick(&mut self) {
        self.prev_rain_strength = self.rain_strength;
        if self.raining {
            self.rain_strength = (self.rain_strength + 0.01).clamp(0.0, 1.0);
        } else {
            self.rain_strength = (self.rain_strength - 0.01).clamp(0.0, 1.0);
        }

        self.prev_thunder_strength = self.thunder_strength;
        if self.thundering {
            self.thunder_strength = (self.thunder_strength + 0.01).clamp(0.0, 1.0);
        } else {
            self.thunder_strength = (self.thunder_strength - 0.01).clamp(0.0, 1.0);
        }
    }

    /// Exact vanilla 1.8.9 `WorldClient.updateWeather()` (`WorldClient.java:214-216`):
    /// client weather is driven purely by server `S2BPacketChangeGameState(1, 2, 7, 8)` packets
    /// and MUST NOT ramp or decay `rain_strength`/`thunder_strength` locally (otherwise active
    /// thunderstorms sent via `S2B(8, 1.0)` decay to `0.0` in 5 seconds!).
    #[inline]
    pub fn tick_client(&mut self) {
        self.prev_rain_strength = self.rain_strength;
        self.prev_thunder_strength = self.thunder_strength;
    }

    /// Linearly interpolated rain strength for rendering at `partial_ticks` (`0.0..=1.0`),
    /// matching `World.java::getRainStrength`.
    #[inline]
    pub fn interpolated_rain(&self, partial_ticks: f32) -> f32 {
        let t = partial_ticks.clamp(0.0, 1.0);
        self.prev_rain_strength + (self.rain_strength - self.prev_rain_strength) * t
    }

    /// Linearly interpolated thunder strength multiplied by rain strength,
    /// matching `World.java::getThunderStrength`.
    #[inline]
    pub fn interpolated_thunder(&self, partial_ticks: f32) -> f32 {
        let t = partial_ticks.clamp(0.0, 1.0);
        let raw_thunder =
            self.prev_thunder_strength + (self.thunder_strength - self.prev_thunder_strength) * t;
        raw_thunder * self.interpolated_rain(t)
    }

    /// Returns `true` when rain strength exceeds vanilla's `0.2` threshold (`World.java::isRaining`).
    #[inline]
    pub fn is_raining(&self) -> bool {
        self.rain_strength > 0.2
    }

    /// Returns `true` when effective thunder strength exceeds vanilla's `0.9` threshold
    /// (`World.java::isThundering`).
    #[inline]
    pub fn is_thundering(&self) -> bool {
        self.interpolated_thunder(1.0) > 0.9
    }
}

/// World border motion status matching `net.minecraft.world.border.EnumBorderStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BorderStatus {
    Stationary,
    Growing,
    Shrinking,
}

/// Client world border matching `net.minecraft.world.border.WorldBorder`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldBorder {
    pub center_x: f64,
    pub center_z: f64,
    pub start_diameter: f64,
    pub end_diameter: f64,
    pub start_time_ms: u64,
    pub end_time_ms: u64,
    pub warning_time: i32,
    pub warning_blocks: i32,
}

impl Default for WorldBorder {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldBorder {
    /// Creates a stationary world border centered at `(0, 0)` with vanilla 1.8.9 defaults
    /// (`diameter = 60_000_000.0`, `warning_time = 15`, `warning_blocks = 5`).
    pub const fn new() -> Self {
        Self {
            center_x: 0.0,
            center_z: 0.0,
            start_diameter: DEFAULT_WORLD_BORDER_DIAMETER,
            end_diameter: DEFAULT_WORLD_BORDER_DIAMETER,
            start_time_ms: 0,
            end_time_ms: 0,
            warning_time: 15,
            warning_blocks: 5,
        }
    }

    /// Sets the world border center coordinates.
    #[inline]
    pub fn set_center(&mut self, x: f64, z: f64) {
        self.center_x = x;
        self.center_z = z;
    }

    /// Sets an immediate stationary border diameter.
    #[inline]
    pub fn set_size(&mut self, diameter: f64, now_ms: u64) {
        self.start_diameter = diameter;
        self.end_diameter = diameter;
        self.start_time_ms = now_ms;
        self.end_time_ms = now_ms;
    }

    /// Starts a timed linear diameter transition (`S44PacketWorldBorder::LERP_SIZE`).
    #[inline]
    pub fn lerp_size(
        &mut self,
        start_diameter: f64,
        end_diameter: f64,
        duration_ms: u64,
        now_ms: u64,
    ) {
        self.start_diameter = start_diameter;
        self.end_diameter = end_diameter;
        self.start_time_ms = now_ms;
        self.end_time_ms = now_ms.saturating_add(duration_ms);
    }

    /// Returns whether the border is currently stationary, growing, or shrinking at `now_ms`.
    #[inline]
    pub fn status(&self, now_ms: u64) -> BorderStatus {
        if self.end_time_ms <= self.start_time_ms
            || now_ms >= self.end_time_ms
            || (self.end_diameter - self.start_diameter).abs() == 0.0
        {
            BorderStatus::Stationary
        } else if self.end_diameter < self.start_diameter {
            BorderStatus::Shrinking
        } else {
            BorderStatus::Growing
        }
    }

    /// Computes the current interpolated border diameter at `now_ms`, matching
    /// `WorldBorder.java::getDiameter`.
    #[inline]
    pub fn current_diameter(&self, now_ms: u64) -> f64 {
        if self.start_diameter == self.end_diameter || self.end_time_ms <= self.start_time_ms {
            return self.end_diameter;
        }
        if now_ms <= self.start_time_ms {
            return self.start_diameter;
        }
        if now_ms >= self.end_time_ms {
            return self.end_diameter;
        }
        let elapsed = (now_ms - self.start_time_ms) as f64;
        let duration = (self.end_time_ms - self.start_time_ms) as f64;
        let t = (elapsed / duration).clamp(0.0, 1.0);
        self.start_diameter + (self.end_diameter - self.start_diameter) * t
    }

    /// Minimum X coordinate of the border at `now_ms`, clamped to `-29_999_984.0`.
    #[inline]
    pub fn min_x(&self, now_ms: u64) -> f64 {
        (self.center_x - self.current_diameter(now_ms) * 0.5).max(-MAX_WORLD_BORDER_RADIUS)
    }

    /// Maximum X coordinate of the border at `now_ms`, clamped to `+29_999_984.0`.
    #[inline]
    pub fn max_x(&self, now_ms: u64) -> f64 {
        (self.center_x + self.current_diameter(now_ms) * 0.5).min(MAX_WORLD_BORDER_RADIUS)
    }

    /// Minimum Z coordinate of the border at `now_ms`, clamped to `-29_999_984.0`.
    #[inline]
    pub fn min_z(&self, now_ms: u64) -> f64 {
        (self.center_z - self.current_diameter(now_ms) * 0.5).max(-MAX_WORLD_BORDER_RADIUS)
    }

    /// Maximum Z coordinate of the border at `now_ms`, clamped to `+29_999_984.0`.
    #[inline]
    pub fn max_z(&self, now_ms: u64) -> f64 {
        (self.center_z + self.current_diameter(now_ms) * 0.5).min(MAX_WORLD_BORDER_RADIUS)
    }

    /// Returns `true` if world coordinate `(x, z)` lies inside or on the border at `now_ms`.
    #[inline]
    pub fn contains(&self, x: f64, z: f64, now_ms: u64) -> bool {
        x >= self.min_x(now_ms)
            && x <= self.max_x(now_ms)
            && z >= self.min_z(now_ms)
            && z <= self.max_z(now_ms)
    }

    /// Signed distance from `(x, z)` to the closest border edge at `now_ms`, matching
    /// `WorldBorder.java::getClosestDistance`.
    ///
    /// Positive values indicate distance inside the border; `0.0` lies on an edge;
    /// negative values indicate distance outside the border.
    #[inline]
    pub fn distance_to_edge(&self, x: f64, z: f64, now_ms: u64) -> f64 {
        let dist_min_z = z - self.min_z(now_ms);
        let dist_max_z = self.max_z(now_ms) - z;
        let dist_min_x = x - self.min_x(now_ms);
        let dist_max_x = self.max_x(now_ms) - x;
        dist_min_x.min(dist_max_x).min(dist_min_z).min(dist_max_z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChunkColumn, blocks};

    const TORCH: u16 = 50 << 4;
    const REDSTONE_TORCH: u16 = 76 << 4;
    const ICE: u16 = 79 << 4;

    /// Helper creating a grid of empty loaded chunks `[-radius..=radius]` in both X and Z.
    fn world_with_chunks(radius: i32) -> ClientWorld {
        let mut world = ClientWorld::new();
        for cz in -radius..=radius {
            for cx in -radius..=radius {
                let cp = ChunkPos::new(cx, cz);
                world.chunks.insert(cp, ChunkColumn::new(cp));
            }
        }
        world
    }

    #[test]
    fn block_light_torch_placement_bfs_and_cross_chunk_dirty() {
        let mut world = world_with_chunks(1);
        world.take_dirty_chunks();

        // Place a torch near the chunk boundary (14, 64, 8) so light crosses into chunk (1, 0).
        world.set_block(14, 64, 8, TORCH);
        relight_block_at(&mut world, 14, 64, 8);

        assert_eq!(world.get_light(14, 64, 8).0, 14);
        assert_eq!(world.get_light(15, 64, 8).0, 13);
        assert_eq!(world.get_light(16, 64, 8).0, 12); // chunk (1, 0)
        assert_eq!(world.get_light(14, 64 + 13, 8).0, 1);
        assert_eq!(world.get_light(14, 64 + 14, 8).0, 0);
        // 3D Manhattan distance check: dx=3, dy=4, dz=2 -> dist=9 -> 14 - 9 = 5
        assert_eq!(world.get_light(14 + 3, 64 + 4, 8 - 2).0, 5);

        assert!(world.dirty_chunks.contains(&ChunkPos::new(0, 0)));
        assert!(world.dirty_chunks.contains(&ChunkPos::new(1, 0)));
    }

    #[test]
    fn block_light_glowstone_opaque_emitter_propagates_15() {
        let mut world = world_with_chunks(1);
        world.set_block(8, 64, 8, blocks::GLOWSTONE);
        relight_block_at(&mut world, 8, 64, 8);

        assert_eq!(world.get_light(8, 64, 8).0, 15);
        assert_eq!(world.get_light(9, 64, 8).0, 14);
        assert_eq!(world.get_light(8, 78, 8).0, 1);
        assert_eq!(world.get_light(8, 79, 8).0, 0);
    }

    #[test]
    fn block_light_removal_clears_single_torch_and_refills_from_neighbor_torch() {
        let mut world = world_with_chunks(1);

        // Place two torches 6 blocks apart: A at (5, 64, 8), B at (11, 64, 8).
        world.set_block(5, 64, 8, TORCH);
        relight_block_at(&mut world, 5, 64, 8);
        world.set_block(11, 64, 8, TORCH);
        relight_block_at(&mut world, 11, 64, 8);

        // Midpoint (8, 64, 8) is distance 3 from both -> 11.
        assert_eq!(world.get_light(8, 64, 8).0, 11);
        // At (5, 64, 8) torch A is 14; at (2, 64, 8) distance 3 from A -> 11.
        assert_eq!(world.get_light(2, 64, 8).0, 11);

        world.take_dirty_chunks();

        // Break torch A at (5, 64, 8): torch B at (11, 64, 8) must seamlessly re-fill!
        world.set_block(5, 64, 8, blocks::AIR);
        relight_block_at(&mut world, 5, 64, 8);

        // Torch B stays 14; (8, 64, 8) stays 11; (5, 64, 8) drops to 14 - 6 = 8; (2, 64, 8) drops to 14 - 9 = 5.
        assert_eq!(world.get_light(11, 64, 8).0, 14);
        assert_eq!(world.get_light(8, 64, 8).0, 11);
        assert_eq!(world.get_light(5, 64, 8).0, 8);
        assert_eq!(world.get_light(2, 64, 8).0, 5);
        assert_eq!(world.get_light(-3, 64, 8).0, 0); // dist 14 from B -> 0
        assert!(world.dirty_chunks.contains(&ChunkPos::new(0, 0)));

        // Now break torch B as well -> entire volume returns to 0.
        world.set_block(11, 64, 8, blocks::AIR);
        relight_block_at(&mut world, 11, 64, 8);
        for x in -5..=25 {
            assert_eq!(world.get_light(x, 64, 8).0, 0, "residual light at x={x}");
        }
    }

    #[test]
    fn block_light_removal_preserves_dimmer_embedded_emitter() {
        let mut world = world_with_chunks(1);

        // Place a redstone torch (emission 7) at (10, 64, 8) inside glowstone (15) radius at (8, 64, 8).
        world.set_block(10, 64, 8, REDSTONE_TORCH);
        relight_block_at(&mut world, 10, 64, 8);
        world.set_block(8, 64, 8, blocks::GLOWSTONE);
        relight_block_at(&mut world, 8, 64, 8);

        // Glowstone overpowers redstone torch at (10, 64, 8) -> 15 - 2 = 13.
        assert_eq!(world.get_light(10, 64, 8).0, 13);

        // Break glowstone: redstone torch must seamlessly re-seed its 7-level aura!
        world.set_block(8, 64, 8, blocks::AIR);
        relight_block_at(&mut world, 8, 64, 8);

        assert_eq!(world.get_light(10, 64, 8).0, 7);
        assert_eq!(world.get_light(9, 64, 8).0, 6);
        assert_eq!(world.get_light(8, 64, 8).0, 5);
        assert_eq!(world.get_light(16, 64, 8).0, 1);
        assert_eq!(world.get_light(17, 64, 8).0, 0);
    }

    #[test]
    fn block_light_opaque_wall_occludes_and_unblocks() {
        let mut world = world_with_chunks(1);

        // Build a 1-block-wide stone tunnel along X from x=2..=12 at y=64, z=8 with opaque walls around it.
        for x in 2..=12 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if dy != 0 || dz != 0 {
                        world.set_block(x, 64 + dy, 8 + dz, blocks::STONE);
                    }
                }
            }
        }
        // Cap ends so light can only travel inside the tunnel.
        world.set_block(1, 64, 8, blocks::STONE);
        world.set_block(13, 64, 8, blocks::STONE);

        // Place torch at x=3.
        world.set_block(3, 64, 8, TORCH);
        relight_block_at(&mut world, 3, 64, 8);
        assert_eq!(world.get_light(6, 64, 8).0, 11);
        assert_eq!(world.get_light(10, 64, 8).0, 7);

        // Seal the tunnel at x=6 with opaque stone -> everything at x >= 6 goes dark!
        world.set_block(6, 64, 8, blocks::STONE);
        relight_block_at(&mut world, 6, 64, 8);
        assert_eq!(world.get_light(5, 64, 8).0, 12);
        assert_eq!(world.get_light(6, 64, 8).0, 0);
        assert_eq!(world.get_light(7, 64, 8).0, 0);
        assert_eq!(world.get_light(10, 64, 8).0, 0);

        // Break the stone at x=6 -> light floods back through the tunnel!
        world.set_block(6, 64, 8, blocks::AIR);
        relight_block_at(&mut world, 6, 64, 8);
        assert_eq!(world.get_light(6, 64, 8).0, 11);
        assert_eq!(world.get_light(10, 64, 8).0, 7);
    }

    #[test]
    fn sky_light_column_shadowing_and_horizontal_bfs_under_roof() {
        let mut world = world_with_chunks(1);

        // Place a 7x7 opaque stone roof at y=70 covering x in [5..=11], z in [5..=11].
        for z in 5..=11 {
            for x in 5..=11 {
                world.set_block(x, 70, z, blocks::STONE);
                relight_sky_at(&mut world, x, 70, z);
            }
        }

        // Above the roof: direct sky 15.
        assert_eq!(world.get_light(8, 71, 8).1, 15);
        // Inside the stone roof itself: 0.
        assert_eq!(world.get_light(8, 70, 8).1, 0);

        // Immediately outside roof edge at (4, 69, 8) is direct sky 15.
        // Walking inward under the roof at y=69: x=5 -> 14, x=6 -> 13, x=7 -> 12, x=8 -> 11.
        assert_eq!(world.get_light(4, 69, 8).1, 15);
        assert_eq!(world.get_light(5, 69, 8).1, 14);
        assert_eq!(world.get_light(6, 69, 8).1, 13);
        assert_eq!(world.get_light(7, 69, 8).1, 12);
        assert_eq!(world.get_light(8, 69, 8).1, 11);

        // Punch a skylight hole at center (8, 70, 8) -> restores 15 straight down the column!
        world.take_dirty_chunks();
        world.set_block(8, 70, 8, blocks::AIR);
        relight_sky_at(&mut world, 8, 70, 8);

        assert_eq!(world.get_light(8, 70, 8).1, 15);
        assert_eq!(world.get_light(8, 69, 8).1, 15);
        assert_eq!(world.get_light(8, 60, 8).1, 15);
        assert_eq!(world.get_light(7, 69, 8).1, 14);
        assert!(world.dirty_chunks.contains(&ChunkPos::new(0, 0)));
    }

    #[test]
    fn sky_light_attenuates_through_water_ice_and_leaves_but_not_glass() {
        let mut world = world_with_chunks(1);

        // Surround a 1x1 test shaft at (8, y, 8) with opaque stone walls so horizontal sky light
        // cannot bypass the vertical medium.
        for y in 55..=75 {
            for &(dx, dz) in &[(-1, 0), (1, 0), (0, -1), (0, 1)] {
                world.set_block(8 + dx, y, 8 + dz, blocks::STONE);
                relight_sky_at(&mut world, 8 + dx, y, 8 + dz);
            }
        }
        // Floor at y=55.
        world.set_block(8, 55, 8, blocks::STONE);
        relight_sky_at(&mut world, 8, 55, 8);

        // Glass at y=74 does not attenuate skylight (opacity 0).
        world.set_block(8, 74, 8, blocks::GLASS);
        relight_sky_at(&mut world, 8, 74, 8);
        assert_eq!(world.get_light(8, 74, 8).1, 15);
        assert_eq!(world.get_light(8, 73, 8).1, 15);

        // Leaves at y=72 attenuate by 1 (15 -> 14).
        world.set_block(8, 72, 8, blocks::OAK_LEAVES);
        relight_sky_at(&mut world, 8, 72, 8);
        assert_eq!(world.get_light(8, 72, 8).1, 14);
        assert_eq!(world.get_light(8, 71, 8).1, 13);

        // Replace leaves with a 5-deep water column at y=68..=72: attenuates by 3 per block.
        world.set_block(8, 72, 8, blocks::AIR);
        relight_sky_at(&mut world, 8, 72, 8);
        for y in 68..=72 {
            world.set_block(8, y, 8, blocks::WATER);
            relight_sky_at(&mut world, 8, y, 8);
        }
        assert_eq!(world.get_light(8, 72, 8).1, 12);
        assert_eq!(world.get_light(8, 71, 8).1, 9);
        assert_eq!(world.get_light(8, 70, 8).1, 6);
        assert_eq!(world.get_light(8, 69, 8).1, 3);
        assert_eq!(world.get_light(8, 68, 8).1, 0);

        // Clear water and test ice at y=72: attenuates by 3 (15 -> 12).
        for y in 68..=72 {
            world.set_block(8, y, 8, blocks::AIR);
            relight_sky_at(&mut world, 8, y, 8);
        }
        world.set_block(8, 72, 8, ICE);
        relight_sky_at(&mut world, 8, 72, 8);
        assert_eq!(world.get_light(8, 72, 8).1, 12);
        assert_eq!(world.get_light(8, 71, 8).1, 11);
    }

    #[test]
    fn sky_light_enclosed_room_goes_completely_dark_and_doorway_admits_light() {
        let mut world = world_with_chunks(1);

        // Build a sealed 5x5x5 stone room: x,z in [6..=10], y in [60..=64] (interior 7..=9, y 61..=63).
        for y in 60..=64 {
            for z in 6..=10 {
                for x in 6..=10 {
                    let is_shell = x == 6 || x == 10 || z == 6 || z == 10 || y == 60 || y == 64;
                    if is_shell {
                        world.set_block(x, y, z, blocks::STONE);
                        relight_sky_at(&mut world, x, y, z);
                    }
                }
            }
        }

        // Completely sealed interior must be pitch dark (sky light 0).
        for y in 61..=63 {
            for z in 7..=9 {
                for x in 7..=9 {
                    assert_eq!(
                        world.get_light(x, y, z).1,
                        0,
                        "expected dark interior at ({x},{y},{z})"
                    );
                }
            }
        }

        // Open a horizontal doorway at (10, 62, 8) facing open sky at (11, 62, 8) (sky 15).
        world.set_block(10, 62, 8, blocks::AIR);
        relight_sky_at(&mut world, 10, 62, 8);

        assert_eq!(world.get_light(10, 62, 8).1, 14);
        assert_eq!(world.get_light(9, 62, 8).1, 13);
        assert_eq!(world.get_light(8, 62, 8).1, 12);
        assert_eq!(world.get_light(7, 62, 8).1, 11);

        // Close the doorway -> interior returns to 0.
        world.set_block(10, 62, 8, blocks::STONE);
        relight_sky_at(&mut world, 10, 62, 8);
        assert_eq!(world.get_light(10, 62, 8).1, 0);
        assert_eq!(world.get_light(9, 62, 8).1, 0);
        assert_eq!(world.get_light(8, 62, 8).1, 0);
    }

    #[test]
    fn block_light_attenuates_through_water_and_nether_has_no_sky() {
        let mut world = world_with_chunks(1);

        // 1x1 stone tunnel along X from x=2..=10 at y=64, z=8 with water at x=5.
        for x in 2..=10 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if dy != 0 || dz != 0 {
                        world.set_block(x, 64 + dy, 8 + dz, blocks::STONE);
                    }
                }
            }
        }
        world.set_block(1, 64, 8, blocks::STONE);
        world.set_block(11, 64, 8, blocks::STONE);
        world.set_block(5, 64, 8, blocks::WATER);

        // Torch at x=3 (14) -> x=4 air (13) -> x=5 water (13 - 3 = 10) -> x=6 air (9).
        world.set_block(3, 64, 8, TORCH);
        relight_block_at(&mut world, 3, 64, 8);
        assert_eq!(world.get_light(4, 64, 8).0, 13);
        assert_eq!(world.get_light(5, 64, 8).0, 10);
        assert_eq!(world.get_light(6, 64, 8).0, 9);

        // Nether chunk (`has_sky = false`) keeps sky light at 0 even after `relight_sky_at`.
        let mut nether = ClientWorld::new();
        let cp = ChunkPos::new(0, 0);
        let mut col = ChunkColumn::new(cp);
        col.has_sky = false;
        nether.chunks.insert(cp, col);
        nether.set_block(8, 64, 8, blocks::STONE);
        relight_sky_at(&mut nether, 8, 64, 8);
        assert_eq!(nether.get_light(8, 65, 8).1, 0);
        assert_eq!(nether.get_light(8, 64, 8).1, 0);
    }

    #[test]
    fn sky_light_cross_chunk_marks_both_chunks_dirty() {
        let mut world = world_with_chunks(1);
        world.take_dirty_chunks();

        // Place opaque block on the border x=15 (chunk 0,0) -> shadows border and dirties (0,0) and (1,0).
        world.set_block(15, 70, 8, blocks::STONE);
        relight_sky_at(&mut world, 15, 70, 8);

        assert_eq!(world.get_light(15, 70, 8).1, 0);
        assert_eq!(world.get_light(15, 69, 8).1, 14);
        assert!(world.dirty_chunks.contains(&ChunkPos::new(0, 0)));
        assert!(world.dirty_chunks.contains(&ChunkPos::new(1, 0)));
    }

    #[test]
    fn weather_state_game_state_and_tick_ramp() {
        let mut weather = WeatherState::new();
        assert!(!weather.raining);
        assert_eq!(weather.rain_strength, 0.0);
        assert_eq!(weather.interpolated_rain(0.5), 0.0);

        // Reason 1 = begin rain (S2B code 1 sets raining = true, rain_strength = 0.0).
        weather.apply_game_state(1, 0.0);
        assert!(weather.raining);
        assert_eq!(weather.rain_strength, 0.0);
        assert_eq!(weather.prev_rain_strength, 0.0);

        // Tick once: prev = 0.0, current = 0.01 -> half-tick interpolation = 0.005.
        weather.tick();
        assert!((weather.prev_rain_strength - 0.0).abs() < 1e-6);
        assert!((weather.rain_strength - 0.01).abs() < 1e-6);
        assert!((weather.interpolated_rain(0.5) - 0.005).abs() < 1e-6);

        // Tick 120 more times -> clamps cleanly at 1.0.
        for _ in 0..120 {
            weather.tick();
        }
        assert_eq!(weather.rain_strength, 1.0);
        assert!(weather.is_raining());

        // Independent thundering flag ramps thunder_strength by +0.01/-0.01.
        weather.thundering = true;
        for _ in 0..120 {
            weather.tick();
        }
        assert_eq!(weather.thunder_strength, 1.0);
        assert!(weather.is_thundering());

        // Reason 8 = explicit thunder strength override.
        weather.apply_game_state(8, 0.95);
        assert!((weather.thunder_strength - 0.95).abs() < 1e-6);
        assert!(weather.is_thundering());

        // Reason 2 = end rain (S2B code 2 sets raining = false, rain_strength = 1.0).
        weather.thundering = false;
        weather.apply_game_state(2, 0.0);
        assert!(!weather.raining);
        assert_eq!(weather.rain_strength, 1.0);
        weather.tick();
        assert!((weather.prev_rain_strength - 1.0).abs() < 1e-6);
        assert!((weather.rain_strength - 0.99).abs() < 1e-6);
        assert!((weather.interpolated_rain(0.25) - 0.9975).abs() < 1e-6);
        assert!((weather.thunder_strength - 0.94).abs() < 1e-6);

        // Tick 120 more times -> clamps cleanly at 0.0.
        for _ in 0..120 {
            weather.tick();
        }
        assert_eq!(weather.rain_strength, 0.0);
        assert_eq!(weather.thunder_strength, 0.0);
        assert!(!weather.is_raining());

        // Reason 7 = explicit rain strength override.
        weather.apply_game_state(7, 0.65);
        assert!((weather.rain_strength - 0.65).abs() < 1e-6);
        assert!((weather.prev_rain_strength - 0.65).abs() < 1e-6);
        assert!((weather.interpolated_rain(0.5) - 0.65).abs() < 1e-6);
    }

    #[test]
    fn world_border_lerp_bounds_contains_and_distance() {
        let mut border = WorldBorder::new();
        assert_eq!(border.current_diameter(0), DEFAULT_WORLD_BORDER_DIAMETER);
        assert_eq!(border.min_x(0), -MAX_WORLD_BORDER_RADIUS);
        assert_eq!(border.max_x(0), MAX_WORLD_BORDER_RADIUS);
        assert_eq!(border.warning_time, 15);
        assert_eq!(border.warning_blocks, 5);

        // Center at (100, -50), shrink from 200 to 100 over 10_000 ms starting at t = 1_000 ms.
        border.set_center(100.0, -50.0);
        border.lerp_size(200.0, 100.0, 10_000, 1_000);

        assert_eq!(border.status(5_000), BorderStatus::Shrinking);
        assert_eq!(border.status(11_000), BorderStatus::Stationary);

        // Before start -> start_diameter (200)
        assert!((border.current_diameter(500) - 200.0).abs() < 1e-9);
        // At start -> 200
        assert!((border.current_diameter(1_000) - 200.0).abs() < 1e-9);
        // At 25% -> 175
        assert!((border.current_diameter(3_500) - 175.0).abs() < 1e-9);
        // At 50% -> 150
        assert!((border.current_diameter(6_000) - 150.0).abs() < 1e-9);
        // At end & after -> 100
        assert!((border.current_diameter(11_000) - 100.0).abs() < 1e-9);
        assert!((border.current_diameter(20_000) - 100.0).abs() < 1e-9);

        // At midpoint (t = 6_000, diameter = 150, half = 75):
        // X in [25, 175], Z in [-125, 25].
        assert!((border.min_x(6_000) - 25.0).abs() < 1e-9);
        assert!((border.max_x(6_000) - 175.0).abs() < 1e-9);
        assert!((border.min_z(6_000) - -125.0).abs() < 1e-9);
        assert!((border.max_z(6_000) - 25.0).abs() < 1e-9);

        // Point (160, -50) is inside at t=6_000 (15 blocks from max_x=175),
        // but outside at t=11_000 (max_x=150 -> distance = -10).
        assert!(border.contains(160.0, -50.0, 6_000));
        assert!((border.distance_to_edge(160.0, -50.0, 6_000) - 15.0).abs() < 1e-9);
        assert!(!border.contains(160.0, -50.0, 11_000));
        assert!((border.distance_to_edge(160.0, -50.0, 11_000) - -10.0).abs() < 1e-9);

        // On edge -> contains is true and distance is 0.
        assert!(border.contains(25.0, -50.0, 6_000));
        assert!((border.distance_to_edge(25.0, -50.0, 6_000)).abs() < 1e-9);

        // Growing border check.
        border.lerp_size(100.0, 300.0, 4_000, 20_000);
        assert_eq!(border.status(22_000), BorderStatus::Growing);
        assert!((border.current_diameter(22_000) - 200.0).abs() < 1e-9);
    }

    #[test]
    fn slabs_stairs_farmland_block_light_and_corner_light_marks_diagonal_chunk_dirty() {
        // Slabs (44), stairs (53), farmland (60) all have light_opacity = 255 -> block_light_opacity == 15!
        assert_eq!(block_light_opacity(44 << 4), 15);
        assert_eq!(block_light_opacity(53 << 4), 15);
        assert_eq!(block_light_opacity(60 << 4), 15);
        assert_eq!(block_light_opacity((78 << 4) | 7), 0);

        let mut world = world_with_chunks(1);
        // Place slab roof at y=70 (section 4) -> None section 3 below must report sky light 0!
        world.set_block(8, 70, 8, 44 << 4);
        assert_eq!(world.get_light(8, 50, 8).1, 0);
        assert_eq!(world.get_light(9, 50, 8).1, 15);

        // Placing a torch at chunk corner (0, 64, 15) must dirty cardinal AND diagonal chunk (-1, 1)!
        world.take_dirty_chunks();
        world.set_block(0, 64, 15, TORCH);
        relight_block_at(&mut world, 0, 64, 15);
        assert!(world.dirty_chunks.contains(&ChunkPos::new(0, 0)));
        assert!(world.dirty_chunks.contains(&ChunkPos::new(-1, 0)));
        assert!(world.dirty_chunks.contains(&ChunkPos::new(0, 1)));
        assert!(world.dirty_chunks.contains(&ChunkPos::new(-1, 1)));
    }

    #[test]
    fn wave1b_opaque_block_next_to_sunlit_water_does_not_leave_dark_hole() {
        let mut world = world_with_chunks(1);
        // Place sunlit water at (8, 64, 8): direct sky light = 15 - 3 = 12.
        world.set_block(8, 64, 8, blocks::WATER);
        relight_sky_at(&mut world, 8, 64, 8);
        assert_eq!(world.get_light(8, 64, 8).1, 12);

        // Place opaque stone right next to it at (9, 64, 8) -> dark-removal BFS clears (8, 64, 8)
        // because 12 < 15, and MUST restore its direct vertical skylight back to 12!
        world.set_block(9, 64, 8, blocks::STONE);
        relight_sky_at(&mut world, 9, 64, 8);
        assert_eq!(world.get_light(9, 64, 8).1, 0);
        assert_eq!(world.get_light(8, 64, 8).1, 12, "sunlit water beside stone must keep sky=12");
    }

    #[test]
    fn wave10_floating_block_over_none_sections_has_no_pitch_black_shadow_shaft() {
        let mut world = world_with_chunks(1);
        // Flat stone terrain at y = 63 (section 3); sections 4 (y=64..79), 5 (y=80..95), 6 (y=96..111) are None!
        for z in 0..16 {
            for x in 0..16 {
                world.set_block(x, 63, z, blocks::STONE);
            }
        }
        {
            let col = world.chunks.get(&ChunkPos::new(0, 0)).unwrap();
            assert!(col.sections[4].is_none());
            assert!(col.sections[5].is_none());
            assert!(col.sections[6].is_none());
        }

        // 1. Single leaf (opacity=1), cobweb (opacity=1), or 1-block water (opacity=3) above None sections
        //    must NOT report total sky blockage (`0`) underneath!
        world.set_block(2, 100, 2, 18 << 4); // Oak leaves
        world.set_block(4, 100, 2, 30 << 4); // Cobweb
        world.set_block(6, 100, 2, blocks::WATER); // 1-block water
        {
            let col = world.chunks.get(&ChunkPos::new(0, 0)).unwrap();
            assert!(col.sections[5].is_none());
            assert!(!col.has_sky_occluder_above_section(2, 5, 2));
            assert!(!col.has_sky_occluder_above_section(4, 5, 2));
            assert!(!col.has_sky_occluder_above_section(6, 5, 2));
            assert_eq!(col.get_sky_light(2, 85, 2), 14);
            assert_eq!(col.get_sky_light(4, 85, 2), 14);
            assert_eq!(col.get_sky_light(6, 85, 2), 12);
        }

        // 2. Place a 1×1 floating stone skybridge at (8, 100, 8) above unallocated None sections 5 & 4,
        //    then relight: ZERO pitch-black shadow shaft below! Every air block y=64..=99 must be sky=14!
        world.set_block(8, 100, 8, blocks::STONE);
        relight_sky_at(&mut world, 8, 100, 8);
        assert_eq!(world.get_light(8, 100, 8).1, 0, "stone block itself has sky=0");
        assert_eq!(world.get_light(8, 101, 8).1, 15, "air above stone stays sky=15");
        for y in 64..=99 {
            assert_eq!(
                world.get_light(8, y, 8).1,
                14,
                "floating 1x1 block at y=100 must NOT leave pitch-black shadow shaft at y={y}"
            );
        }

        // Breaking the floating stone restores full sky=15 all the way down!
        world.set_block(8, 100, 8, blocks::AIR);
        relight_sky_at(&mut world, 8, 100, 8);
        for y in 64..=100 {
            assert_eq!(world.get_light(8, y, 8).1, 15, "y={y} must return to sky=15 after break");
        }
    }

    #[test]
    fn wave10_nether_end_no_sky_above_255_and_unloaded_plus_glowstone_skylight_passthrough() {
        // 1. `!has_sky` ChunkColumn returns 0 even at y >= 256, and `!has_sky` ClientWorld
        //    returns 0 sky light for y >= 256 and unloaded chunks.
        let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
        col.has_sky = false;
        assert_eq!(col.get_sky_light(0, 64, 0), 0);
        assert_eq!(col.get_sky_light(0, 255, 0), 0);
        assert_eq!(col.get_sky_light(0, 256, 0), 0);
        assert_eq!(col.get_sky_light(0, 300, 0), 0);

        let mut nether = ClientWorld::new();
        nether.set_has_sky(false);
        nether.chunks.insert(ChunkPos::new(0, 0), col);
        assert_eq!(nether.get_light(0, 256, 0), (0, 0));
        assert_eq!(nether.get_light(0, 300, 0), (0, 0));
        assert_eq!(nether.get_light(100, 64, 100), (0, 0), "unloaded Nether/End chunk must have sky=0");
        assert_eq!(nether.get_light(100, 260, 100), (0, 0));

        // 2. Opaque light emitters (`opacity >= 15 && emission > 0`, e.g. Glowstone `89`)
        //    pass skylight with effective opacity `1` (`World.java:1766-1771`) in both
        //    initial `compute_chunk_skylight` AND `propagate_chunk_border_light` AND `relight_sky_at`!
        let mut glow_col = ChunkColumn::new(ChunkPos::new(0, 0));
        for z in 0..16 {
            for x in 0..16 {
                glow_col.set_block(x, 70, z, blocks::GLOWSTONE);
            }
        }
        crate::worldgen::compute_chunk_skylight(&mut glow_col);
        assert_eq!(glow_col.get_sky_light(8, 71, 8), 15);
        assert_eq!(glow_col.get_sky_light(8, 70, 8), 14, "glowstone roof must pass skylight with opacity=1");
        assert_eq!(glow_col.get_sky_light(8, 69, 8), 13, "air below glowstone roof must receive sky=13");

        // Border skylight propagation through Glowstone on chunk edge (x = 0):
        let mut east_col = ChunkColumn::new(ChunkPos::new(1, 0));
        for z in 0..16 {
            for x in 0..16 {
                east_col.set_block(x, 70, z, blocks::STONE);
            }
        }
        east_col.set_block(0, 69, 8, blocks::GLOWSTONE);
        crate::worldgen::compute_chunk_skylight(&mut east_col);
        assert_eq!(east_col.get_sky_light(0, 69, 8), 0, "stone-roofed glowstone starts at sky=0 before border pass");

        let mut west_col = ChunkColumn::new(ChunkPos::new(0, 0));
        west_col.set_block(15, 68, 8, blocks::STONE);
        crate::worldgen::compute_chunk_skylight(&mut west_col);
        assert_eq!(west_col.get_sky_light(15, 69, 8), 15);

        assert!(crate::worldgen::propagate_chunk_border_light(
            &mut east_col,
            [None, None, Some(&west_col), None]
        ));
        assert_eq!(
            east_col.get_sky_light(0, 69, 8),
            14,
            "border skylight must propagate through Glowstone with opacity=1"
        );
        assert_eq!(east_col.get_sky_light(1, 69, 8), 13);
    }

    #[test]
    fn pass4_weather_tick_client_preserves_server_thunderstorm() {
        let mut w = WeatherState::new();
        w.apply_game_state(1, 0.0);
        w.apply_game_state(7, 1.0);
        w.apply_game_state(8, 1.0);
        for _ in 0..200 {
            w.tick_client();
        }
        assert_eq!(w.rain_strength, 1.0, "WorldClient must not decay server rain");
        assert_eq!(w.thunder_strength, 1.0, "WorldClient must not decay server thunder");
        assert!(w.is_thundering());
    }
}
