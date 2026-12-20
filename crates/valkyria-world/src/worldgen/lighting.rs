//! Initial chunk skylight, blocklight, and cross-chunk border light stitching.

use crate::{ChunkColumn, ChunkSection, SECTIONS_PER_CHUNK};

// ============================================================================
// 2. Column Skylight Initialization
// ============================================================================

/// Initializes accurate column skylight (plus fast intra-chunk horizontal spread under overhangs
/// and tree canopies) matching `Chunk.java::generateSkylightMap` and `lighting.rs`.
struct ChunkLightScratch {
    grid: Box<[u8; 16 * 16 * 256]>,
    buckets: [Vec<u32>; 16],
    emitters: Vec<(u32, u8)>,
}

impl Default for ChunkLightScratch {
    fn default() -> Self {
        Self {
            grid: Box::new([0u8; 16 * 16 * 256]),
            buckets: std::array::from_fn(|_| Vec::new()),
            emitters: Vec::with_capacity(64),
        }
    }
}

std::thread_local! {
    static CHUNK_LIGHT_SCRATCH: std::cell::RefCell<ChunkLightScratch> =
        std::cell::RefCell::new(ChunkLightScratch::default());
}

pub fn compute_chunk_skylight(chunk: &mut ChunkColumn) {
    if !chunk.has_sky {
        for sec in chunk.sections.iter_mut().flatten() {
            sec.sky_light.fill(0);
        }
        return;
    }

    // Track highest allocated section so empty air sections above the terrain stay `None`
    // (where `ChunkColumn::get_sky_light` already returns `15`).
    let mut top_sec_opt: Option<usize> = None;
    for sec_idx in (0..SECTIONS_PER_CHUNK).rev() {
        if chunk.sections[sec_idx].is_some() {
            top_sec_opt = Some(sec_idx);
            break;
        }
    }
    let Some(top_sec) = top_sec_opt else {
        return;
    };

    let max_y = (top_sec << 4) + 15;
    let total_voxels = (max_y + 1) << 8;

    CHUNK_LIGHT_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let ChunkLightScratch { grid, buckets, .. } = &mut *scratch;
        let sky_grid = &mut grid[..total_voxels];

        // Pass 1: Section-linear vertical sky exposure descending from `top_sec` down to `0`,
        // tracking per-column `(sky, seen_attenuator)`, live `lit_cols`, and per-Y-layer mixed flags.
        let mut col_sky = [15u8; 256];
        let mut col_atten = [false; 256];
        let mut lit_cols = 256usize;
        let mut atten_cols = 0usize;
        let mut layer_mixed = [false; 256];
        let mut min_lit_y = 0usize;
        let mut zero_lo_y = 0usize;
        let mut max_atten_y: Option<usize> = None;

        'sections: for sec_idx in (0..=top_sec).rev() {
            let base_y = sec_idx << 4;
            if let Some(sec) = &chunk.sections[sec_idx] {
                let states = &*sec.states;
                for ly in (0..16usize).rev() {
                    let y = base_y | ly;
                    let row_off = y << 8;
                    let s_off = ly << 8;
                    let row_states = &states[s_off..s_off + 256];
                    let row_sky = &mut sky_grid[row_off..row_off + 256];
                    if atten_cols == 0 && row_states.iter().fold(0u16, |a, &b| a | b) == 0 {
                        row_sky.fill(15);
                        continue;
                    }
                    let mut min_s = 15u8;
                    let mut max_s = 0u8;
                    for c in 0..256usize {
                        let op = crate::lighting::fast_effective_raw_opacity(row_states[c]);
                        let mut s = col_sky[c];
                        if !col_atten[c] {
                            if op != 0 {
                                col_atten[c] = true;
                                atten_cols += 1;
                                if max_atten_y.is_none() {
                                    max_atten_y = Some(y);
                                }
                                s = s.saturating_sub(op);
                                col_sky[c] = s;
                                if s == 0 {
                                    lit_cols -= 1;
                                }
                            }
                        } else if s > 0 {
                            if op >= 15 {
                                s = 0;
                                col_sky[c] = 0;
                                lit_cols -= 1;
                            } else {
                                s = s.saturating_sub(op.max(1));
                                col_sky[c] = s;
                                if s == 0 {
                                    lit_cols -= 1;
                                }
                            }
                        }
                        row_sky[c] = s;
                        if s < min_s {
                            min_s = s;
                        }
                        if s > max_s {
                            max_s = s;
                        }
                    }
                    if max_s > min_s + 1 {
                        layer_mixed[y] = true;
                    }
                    if lit_cols == 0 {
                        min_lit_y = y;
                        zero_lo_y = y.saturating_sub(15) & !15;
                        let zero_lo_off = zero_lo_y << 8;
                        if row_off > zero_lo_off {
                            sky_grid[zero_lo_off..row_off].fill(0);
                        }
                        break 'sections;
                    }
                }
            } else if atten_cols == 0 {
                // Entire empty air section above all attenuators -> uniform skylight 15!
                let start = base_y << 8;
                sky_grid[start..start + 4096].fill(15);
            } else {
                for ly in (0..16usize).rev() {
                    let y = base_y | ly;
                    let row_off = y << 8;
                    let row_sky = &mut sky_grid[row_off..row_off + 256];
                    let mut min_s = 15u8;
                    let mut max_s = 0u8;
                    for c in 0..256usize {
                        let mut s = col_sky[c];
                        if col_atten[c] && s > 0 {
                            s -= 1;
                            col_sky[c] = s;
                            if s == 0 {
                                lit_cols -= 1;
                            }
                        }
                        row_sky[c] = s;
                        if s < min_s {
                            min_s = s;
                        }
                        if s > max_s {
                            max_s = s;
                        }
                    }
                    if max_s > min_s + 1 {
                        layer_mixed[y] = true;
                    }
                    if lit_cols == 0 {
                        min_lit_y = y;
                        zero_lo_y = y.saturating_sub(15) & !15;
                        let zero_lo_off = zero_lo_y << 8;
                        if row_off > zero_lo_off {
                            sky_grid[zero_lo_off..row_off].fill(0);
                        }
                        break 'sections;
                    }
                }
            }
        }

        // Pass 2: Dial-ordered 16-bucket intra-chunk BFS (`15` down to `2`) so shadowed air beneath
        // tree canopies / overhangs smoothly receives horizontal skylight with zero re-expansions!
        for b in &mut buckets[2..=15] {
            b.clear();
        }
        let mut any_seeded = false;
        let seed_hi_y = max_atten_y.unwrap_or(0);
        for y in zero_lo_y..=seed_hi_y {
            if !layer_mixed[y] {
                continue;
            }
            let row_off = y << 8;
            for lz in 0..16usize {
                let z_off = row_off | (lz << 4);
                for lx in 0..16usize {
                    let idx = z_off | lx;
                    let s = sky_grid[idx];
                    if s <= 1 {
                        continue;
                    }
                    let thresh = s - 1;
                    let needs_spread = (lx > 0 && sky_grid[idx - 1] < thresh)
                        || (lx < 15 && sky_grid[idx + 1] < thresh)
                        || (lz > 0 && sky_grid[idx - 16] < thresh)
                        || (lz < 15 && sky_grid[idx + 16] < thresh);
                    if needs_spread {
                        buckets[s as usize].push(idx as u32);
                        any_seeded = true;
                    }
                }
            }
        }

        if any_seeded {
            let max_y_u32 = max_y as u32;
            for level in (2..=15usize).rev() {
                let cur = level as u8;
                let mut cursor = 0usize;
                while cursor < buckets[level].len() {
                    let idx = buckets[level][cursor] as usize;
                    cursor += 1;
                    if sky_grid[idx] != cur {
                        continue;
                    }
                    let lx = idx & 15;
                    let lz = (idx >> 4) & 15;
                    let y = idx >> 8;
                    let same_sec = chunk.sections[y >> 4].as_ref().map(|s| &*s.states);

                    // Horizontal 4 neighbors share `same_sec` -> skip redundant section array lookups!
                    let mut try_horiz = |n_idx: usize| {
                        let n_op = match same_sec {
                            Some(states) => crate::lighting::fast_effective_raw_opacity(states[n_idx & 4095]),
                            None => 0,
                        };
                        if n_op >= 15 {
                            return;
                        }
                        let propagated = cur.saturating_sub(n_op.max(1));
                        if propagated > sky_grid[n_idx] {
                            sky_grid[n_idx] = propagated;
                            if y < min_lit_y {
                                min_lit_y = y;
                            }
                            if propagated > 1 {
                                buckets[propagated as usize].push(n_idx as u32);
                            }
                        }
                    };
                    if lx > 0 {
                        try_horiz(idx - 1);
                    }
                    if lx < 15 {
                        try_horiz(idx + 1);
                    }
                    if lz > 0 {
                        try_horiz(idx - 16);
                    }
                    if lz < 15 {
                        try_horiz(idx + 16);
                    }

                    // Vertical 2 neighbors may cross a 16-block section boundary.
                    let mut try_vert = |n_idx: usize| {
                        let ny = n_idx >> 8;
                        let n_op = match chunk.sections[ny >> 4].as_ref() {
                            Some(sec) => crate::lighting::fast_effective_raw_opacity(sec.states[n_idx & 4095]),
                            None => 0,
                        };
                        if n_op >= 15 {
                            return;
                        }
                        let propagated = cur.saturating_sub(n_op.max(1));
                        if propagated > sky_grid[n_idx] {
                            sky_grid[n_idx] = propagated;
                            if ny < min_lit_y {
                                min_lit_y = ny;
                            }
                            if propagated > 1 {
                                buckets[propagated as usize].push(n_idx as u32);
                            }
                        }
                    };
                    if y > 0 {
                        try_vert(idx - 256);
                    }
                    if (y as u32) < max_y_u32 {
                        try_vert(idx + 256);
                    }
                }
            }
        }

        // Pass 3: Pack 2 sky-light nibbles per byte directly into chunk sections!
        // Underground sections strictly below `min_lit_y` are 100% zero -> instant SIMD memset;
        // sky sections strictly above `max_atten_y` are 100% 15 -> instant `0xFF` memset!
        let min_lit_sec = min_lit_y >> 4;
        let max_atten_sec = max_atten_y.map(|y| y >> 4);
        for sec_idx in 0..=top_sec {
            if sec_idx < min_lit_sec {
                if let Some(sec) = &mut chunk.sections[sec_idx] {
                    sec.sky_light.fill(0);
                    sec.dirty = true;
                }
                continue;
            }
            if max_atten_sec.is_none_or(|mas| sec_idx > mas) {
                if let Some(sec) = &mut chunk.sections[sec_idx] {
                    sec.sky_light.fill(0xFF);
                    sec.dirty = true;
                }
                continue;
            }
            let start = sec_idx << 12;
            let sec_sky = &sky_grid[start..start + 4096];
            if chunk.sections[sec_idx].is_none() {
                if sec_sky.iter().all(|&v| v == 15) {
                    continue;
                }
                chunk.sections[sec_idx] = Some(ChunkSection::new_empty());
            }
            if let Some(sec) = &mut chunk.sections[sec_idx] {
                let dst = &mut *sec.sky_light;
                for i in 0..2048usize {
                    let lo = sec_sky[i << 1] & 0x0F;
                    let hi = sec_sky[(i << 1) | 1] & 0x0F;
                    dst[i] = lo | (hi << 4);
                }
                sec.dirty = true;
            }
        }
    });
}

/// Propagates initial intra-chunk block light from every emissive block in `col` (lava, torches,
/// glowstone, fire, sea lanterns, beacons, lit pumpkins, end portal frames, etc.) using exact
/// vanilla 1.8.9 light attenuation (`block_props(state).light_emission` and `block_light_opacity`).
///
/// Fast zero-allocation early-out when a chunk contains no emissive blocks.
pub fn compute_chunk_blocklight(chunk: &mut ChunkColumn) {
    // Compile-time proof that block IDs 0..10 (Air, Stone, Grass, Dirt, Cobble, Planks, Sapling,
    // Bedrock, Water) have zero light emission so 16-voxel SIMD `vpmaxuw` can skip ~92% of voxels!
    const MIN_EMISSIVE_STATE: u16 = 10 << 4;
    const _: () = {
        let mut id = 0u16;
        while id < 10 {
            assert!(crate::lighting::fast_light_emission(id << 4) == 0);
            id += 1;
        }
    };

    CHUNK_LIGHT_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let ChunkLightScratch {
            grid,
            buckets,
            emitters,
        } = &mut *scratch;
        emitters.clear();
        let mut min_emit_y = 255usize;
        let mut max_emit_y = 0usize;

        for sec_idx in 0..SECTIONS_PER_CHUNK {
            let Some(sec) = &chunk.sections[sec_idx] else {
                continue;
            };
            if sec.non_air_count == 0 {
                continue;
            }
            let sec_base = sec_idx << 12;
            let states = &*sec.states;
            for (chunk_i, chunk16) in states.chunks_exact(16).enumerate() {
                if chunk16.iter().fold(0u16, |a, &b| a.max(b)) < MIN_EMISSIVE_STATE {
                    continue;
                }
                let base = chunk_i << 4;
                for (k, &state) in chunk16.iter().enumerate() {
                    if state >= MIN_EMISSIVE_STATE {
                        let em = crate::lighting::fast_light_emission(state);
                        if em > 0 {
                            let g_idx = sec_base | (base + k);
                            let y = g_idx >> 8;
                            emitters.push((g_idx as u32, em));
                            if y < min_emit_y {
                                min_emit_y = y;
                            }
                            if y > max_emit_y {
                                max_emit_y = y;
                            }
                        }
                    }
                }
            }
        }

        if emitters.is_empty() {
            return;
        }

        let min_y = min_emit_y.saturating_sub(15) & !15;
        let max_y = (max_emit_y + 15).min(255);
        let min_voxel = min_y << 8;
        let total_voxels = (max_y + 1) << 8;
        let light_grid = &mut grid[..total_voxels];
        light_grid[min_voxel..total_voxels].fill(0);
        for b in &mut buckets[2..=15] {
            b.clear();
        }

        for &(g_idx, em) in emitters.iter() {
            let idx = g_idx as usize;
            if em > light_grid[idx] {
                light_grid[idx] = em;
                if em > 1 {
                    buckets[em as usize].push(g_idx);
                }
            }
        }

        let min_y_u32 = min_y as u32;
        let max_y_u32 = max_y as u32;
        for level in (2..=15usize).rev() {
            let lvl = level as u8;
            let mut cursor = 0usize;
            while cursor < buckets[level].len() {
                let idx = buckets[level][cursor] as usize;
                cursor += 1;
                if light_grid[idx] != lvl {
                    continue;
                }
                let lx = idx & 15;
                let lz = (idx >> 4) & 15;
                let y = idx >> 8;
                let same_sec = chunk.sections[y >> 4].as_ref().map(|s| &*s.states);

                let mut try_horiz = |n_idx: usize| {
                    let eff_op = match same_sec {
                        Some(states) => crate::lighting::fast_effective_raw_opacity(states[n_idx & 4095]),
                        None => 0,
                    };
                    if eff_op >= 15 {
                        return;
                    }
                    let propagated = lvl.saturating_sub(eff_op.max(1));
                    if propagated > light_grid[n_idx] {
                        light_grid[n_idx] = propagated;
                        if propagated > 1 {
                            buckets[propagated as usize].push(n_idx as u32);
                        }
                    }
                };
                if lx > 0 {
                    try_horiz(idx - 1);
                }
                if lx < 15 {
                    try_horiz(idx + 1);
                }
                if lz > 0 {
                    try_horiz(idx - 16);
                }
                if lz < 15 {
                    try_horiz(idx + 16);
                }

                let mut try_vert = |n_idx: usize| {
                    let ny = n_idx >> 8;
                    let eff_op = match chunk.sections[ny >> 4].as_ref() {
                        Some(sec) => crate::lighting::fast_effective_raw_opacity(sec.states[n_idx & 4095]),
                        None => 0,
                    };
                    if eff_op >= 15 {
                        return;
                    }
                    let propagated = lvl.saturating_sub(eff_op.max(1));
                    if propagated > light_grid[n_idx] {
                        light_grid[n_idx] = propagated;
                        if propagated > 1 {
                            buckets[propagated as usize].push(n_idx as u32);
                        }
                    }
                };
                if (y as u32) > min_y_u32 {
                    try_vert(idx - 256);
                }
                if (y as u32) < max_y_u32 {
                    try_vert(idx + 256);
                }
            }
        }

        let bot_sec = min_y >> 4;
        let top_sec = max_y >> 4;
        for sec_idx in bot_sec..=top_sec {
            let start = sec_idx << 12;
            let end = (start + 4096).min(total_voxels);
            let sec_blk = &light_grid[start..end];
            if !sec_blk.iter().any(|&v| v > 0) {
                continue;
            }
            if chunk.sections[sec_idx].is_none() {
                let sec = chunk.new_section_with_sky_visibility(sec_idx);
                chunk.sections[sec_idx] = Some(sec);
            }
            if let Some(sec) = &mut chunk.sections[sec_idx] {
                let dst = &mut *sec.block_light;
                let pair_count = sec_blk.len() >> 1;
                for i in 0..pair_count {
                    let lo = sec_blk[i << 1];
                    let hi = sec_blk[(i << 1) | 1];
                    if (lo | hi) != 0 {
                        let cur = dst[i];
                        let n_lo = if lo != 0 { lo & 0x0F } else { cur & 0x0F };
                        let n_hi = if hi != 0 { hi & 0x0F } else { cur >> 4 };
                        dst[i] = n_lo | (n_hi << 4);
                    }
                }
                sec.dirty = true;
            }
        }
    });
}

/// Specialized single-channel (`IS_SKY = true` skylight, `IS_SKY = false` blocklight) inward
/// border light propagation from `[North (-Z), South (+Z), West (-X), East (+X)]`.
fn propagate_border_channel<const IS_SKY: bool>(
    chunk: &mut ChunkColumn,
    neighbors: [Option<&ChunkColumn>; 4],
    scan_top_sec: usize,
    chan_max_y: usize,
    buckets: &mut [Vec<u32>; 16],
) -> bool {
    if IS_SKY && !chunk.has_sky {
        return false;
    }

    let mut any_changed = false;
    let mut max_seed_lvl = 0usize;

    for b in &mut buckets[2..=15] {
        b.clear();
    }

    // Pass 1: section-linear border seed scan with compile-time channel specialization,
    // 8-byte SWAR row skips (`nb_row == col_row` / `(nb_row & 0xEEEE...) == 0`), and hoisted
    // section slice references for zero Option/branch overhead in the inner loop.
    for (dir_idx, nb_opt) in neighbors.iter().enumerate() {
        let Some(nb) = nb_opt else { continue };
        if IS_SKY && !nb.has_sky {
            continue;
        }
        for sec_idx in 0..=scan_top_sec {
            let nb_sec_opt = nb.sections[sec_idx].as_ref();
            if !IS_SKY && nb_sec_opt.is_none() {
                continue;
            }
            let base_y = sec_idx << 4;
            let col_sec_present = chunk.sections[sec_idx].is_some();
            if IS_SKY && nb_sec_opt.is_none() && !col_sec_present {
                // Compute per-column sky fallback once for the whole 16-voxel vertical strip!
                for i in 0..16usize {
                    let (cx, cz, nx, nz) = match dir_idx {
                        0 => (i, 0, i, 15),
                        1 => (i, 15, i, 0),
                        2 => (0, i, 15, i),
                        _ => (15, i, 0, i),
                    };
                    let nb_light = nb.get_sky_light(nx, base_y, nz);
                    if nb_light <= 1 {
                        continue;
                    }
                    let prop = nb_light - 1;
                    let cur = chunk.get_sky_light(cx, base_y, cz);
                    if prop > cur {
                        if chunk.sections[sec_idx].is_none() {
                            let section = chunk.new_section_with_sky_visibility(sec_idx);
                            chunk.sections[sec_idx] = Some(section);
                        }
                        let section = chunk.sections[sec_idx].as_mut().unwrap();
                        for ly in 0..16usize {
                            section.set_sky_light(cx, ly, cz, prop);
                            any_changed = true;
                            if prop > 1 {
                                let y = base_y | ly;
                                buckets[prop as usize]
                                    .push(((y << 8) | (cz << 4) | cx) as u32);
                                if (prop as usize) > max_seed_lvl {
                                    max_seed_lvl = prop as usize;
                                }
                            }
                        }
                    }
                }
                continue;
            }

            // Fast path when BOTH neighbor and center sections are allocated (95%+ of sections!):
            // zero per-voxel `Option` matches, direct nibble slice reads, and SWAR row rejection!
            if let (Some(nsec), Some(csec)) = (nb_sec_opt, chunk.sections[sec_idx].as_mut()) {
                let nb_arr = if IS_SKY {
                    &nsec.sky_light
                } else {
                    &nsec.block_light
                };
                let col_arr = if IS_SKY {
                    &mut csec.sky_light
                } else {
                    &mut csec.block_light
                };
                if dir_idx < 2 {
                    let (cz, nz) = if dir_idx == 0 {
                        (0usize, 15usize)
                    } else {
                        (15usize, 0usize)
                    };
                    let cz_off = cz << 4;
                    let nz_off = nz << 4;
                    for ly in 0..16usize {
                        let y_off = ly << 8;
                        let n_row_byte = (y_off | nz_off) >> 1;
                        let c_row_byte = (y_off | cz_off) >> 1;
                        let nb_row = u64::from_ne_bytes(
                            nb_arr[n_row_byte..n_row_byte + 8].try_into().unwrap(),
                        );
                        // If every nibble in `nb_row` is <= 1 (`0` or `1`), no voxel can seed!
                        if (nb_row & 0xEEEE_EEEE_EEEE_EEEEu64) == 0 {
                            continue;
                        }
                        let col_row = u64::from_ne_bytes(
                            col_arr[c_row_byte..c_row_byte + 8].try_into().unwrap(),
                        );
                        // If `col_row == nb_row` (all-15 sky, equal gradients, etc.) or `col_row == u64::MAX`,
                        // `nb_light - 1 < cur` for every nibble in the row!
                        if col_row == nb_row || col_row == u64::MAX {
                            continue;
                        }
                        let y = base_y | ly;
                        for b in 0..8usize {
                            let nb_byte = nb_arr[n_row_byte + b];
                            if (nb_byte & 0xEE) == 0 {
                                continue;
                            }
                            let c_byte = col_arr[c_row_byte + b];
                            if c_byte == nb_byte || c_byte == 0xFF {
                                continue;
                            }
                            let mut out_byte = c_byte;
                            // Low nibble (`cx = b * 2`)
                            let nb_lo = nb_byte & 0x0F;
                            if nb_lo > 1 {
                                let cur_lo = c_byte & 0x0F;
                                if cur_lo < nb_lo - 1 {
                                    let cx = b << 1;
                                    let st = csec.states[y_off | cz_off | cx];
                                    let op = if st == 0 {
                                        0
                                    } else {
                                        crate::lighting::fast_effective_raw_opacity(st)
                                    };
                                    if op < 15 {
                                        let prop = nb_lo.saturating_sub(op.max(1));
                                        if prop > cur_lo {
                                            out_byte = (out_byte & 0xF0) | prop;
                                            any_changed = true;
                                            if prop > 1 {
                                                buckets[prop as usize]
                                                    .push(((y << 8) | cz_off | cx) as u32);
                                                if (prop as usize) > max_seed_lvl {
                                                    max_seed_lvl = prop as usize;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            // High nibble (`cx = b * 2 + 1`)
                            let nb_hi = nb_byte >> 4;
                            if nb_hi > 1 {
                                let cur_hi = c_byte >> 4;
                                if cur_hi < nb_hi - 1 {
                                    let cx = (b << 1) | 1;
                                    let st = csec.states[y_off | cz_off | cx];
                                    let op = if st == 0 {
                                        0
                                    } else {
                                        crate::lighting::fast_effective_raw_opacity(st)
                                    };
                                    if op < 15 {
                                        let prop = nb_hi.saturating_sub(op.max(1));
                                        if prop > cur_hi {
                                            out_byte = (out_byte & 0x0F) | (prop << 4);
                                            any_changed = true;
                                            if prop > 1 {
                                                buckets[prop as usize]
                                                    .push(((y << 8) | cz_off | cx) as u32);
                                                if (prop as usize) > max_seed_lvl {
                                                    max_seed_lvl = prop as usize;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if out_byte != c_byte {
                                col_arr[c_row_byte + b] = out_byte;
                            }
                        }
                    }
                } else {
                    // West (`dir=2`: cx=0 low nibble, nx=15 high nibble) or East (`dir=3`: cx=15 high, nx=0 low)
                    let is_west = dir_idx == 2;
                    let cx = if is_west { 0usize } else { 15usize };
                    let c_half = cx >> 1;
                    let n_half = (15 - cx) >> 1;
                    for ly in 0..16usize {
                        let y_off = ly << 8;
                        let y = base_y | ly;
                        let y_byte = y_off >> 1;
                        for cz in 0..16usize {
                            let row_byte = y_byte + (cz << 3);
                            let nb_light = if is_west {
                                nb_arr[row_byte + n_half] >> 4
                            } else {
                                nb_arr[row_byte + n_half] & 0x0F
                            };
                            if nb_light <= 1 {
                                continue;
                            }
                            let c_byte = col_arr[row_byte + c_half];
                            let cur = if is_west { c_byte & 0x0F } else { c_byte >> 4 };
                            if cur >= nb_light - 1 {
                                continue;
                            }
                            let st = csec.states[y_off | (cz << 4) | cx];
                            let op = if st == 0 {
                                0
                            } else {
                                crate::lighting::fast_effective_raw_opacity(st)
                            };
                            if op >= 15 {
                                continue;
                            }
                            let prop = nb_light.saturating_sub(op.max(1));
                            if prop > cur {
                                col_arr[row_byte + c_half] = if is_west {
                                    (c_byte & 0xF0) | prop
                                } else {
                                    (c_byte & 0x0F) | (prop << 4)
                                };
                                any_changed = true;
                                if prop > 1 {
                                    buckets[prop as usize]
                                        .push(((y << 8) | (cz << 4) | cx) as u32);
                                    if (prop as usize) > max_seed_lvl {
                                        max_seed_lvl = prop as usize;
                                    }
                                }
                            }
                        }
                    }
                }
                continue;
            }

            // General fallback when exactly one of `nb_sec_opt` / `chunk.sections[sec_idx]` is `None`.
            for ly in 0..16usize {
                let y = base_y | ly;
                let y_off = ly << 8;
                if dir_idx < 2 {
                    let (cz, nz) = if dir_idx == 0 { (0usize, 15usize) } else { (15usize, 0usize) };
                    if !IS_SKY
                        && let Some(nsec) = nb_sec_opt
                    {
                        let n_row = (y_off | (nz << 4)) >> 1;
                        let nb_row = u64::from_ne_bytes(
                            nsec.block_light[n_row..n_row + 8].try_into().unwrap(),
                        );
                        if (nb_row & 0xEEEE_EEEE_EEEE_EEEEu64) == 0 {
                            continue;
                        }
                    } else if IS_SKY
                        && let Some(csec) = &chunk.sections[sec_idx]
                    {
                        let c_row = (y_off | (cz << 4)) >> 1;
                        let col_row = u64::from_ne_bytes(
                            csec.sky_light[c_row..c_row + 8].try_into().unwrap(),
                        );
                        if col_row == u64::MAX {
                            continue;
                        }
                    }
                }
                for i in 0..16usize {
                    let (cx, cz, nx, nz) = match dir_idx {
                        0 => (i, 0, i, 15),
                        1 => (i, 15, i, 0),
                        2 => (0, i, 15, i),
                        _ => (15, i, 0, i),
                    };
                    let nb_light = match nb_sec_opt {
                        Some(nsec) => {
                            if IS_SKY {
                                nsec.get_sky_light(nx, ly, nz)
                            } else {
                                nsec.get_block_light(nx, ly, nz)
                            }
                        }
                        None => nb.get_sky_light(nx, y, nz),
                    };
                    if nb_light <= 1 {
                        continue;
                    }
                    let max_possible = nb_light - 1;
                    let cur = match &chunk.sections[sec_idx] {
                        Some(csec) => {
                            if IS_SKY {
                                csec.get_sky_light(cx, ly, cz)
                            } else {
                                csec.get_block_light(cx, ly, cz)
                            }
                        }
                        None => {
                            if IS_SKY {
                                chunk.get_sky_light(cx, y, cz)
                            } else {
                                0
                            }
                        }
                    };
                    if cur >= max_possible {
                        continue;
                    }
                    let op = match &chunk.sections[sec_idx] {
                        Some(csec) => {
                            let block_state = csec.states[y_off | (cz << 4) | cx];
                            if block_state == 0 {
                                0
                            } else {
                                crate::lighting::fast_effective_raw_opacity(block_state)
                            }
                        }
                        None => 0,
                    };
                    if op >= 15 {
                        continue;
                    }
                    let prop = nb_light.saturating_sub(op.max(1));
                    if prop > cur {
                        if chunk.sections[sec_idx].is_none() {
                            let section = chunk.new_section_with_sky_visibility(sec_idx);
                            chunk.sections[sec_idx] = Some(section);
                        }
                        let csec = chunk.sections[sec_idx].as_mut().unwrap();
                        if IS_SKY {
                            csec.set_sky_light(cx, ly, cz, prop);
                        } else {
                            csec.set_block_light(cx, ly, cz, prop);
                        }
                        any_changed = true;
                        if prop > 1 {
                            buckets[prop as usize]
                                .push(((y << 8) | (cz << 4) | cx) as u32);
                            if (prop as usize) > max_seed_lvl {
                                max_seed_lvl = prop as usize;
                            }
                        }
                    }
                }
            }
        }
    }

    if !any_changed || max_seed_lvl < 2 {
        return any_changed;
    }

    // Pass 2: Dial's bucketed BFS with `cur >= max_prop` pre-rejection (skips state/opacity reads!)
    // and section-hoisted horizontal neighbor probes.
    for level in (2..=max_seed_lvl).rev() {
        let lvl = level as u8;
        let max_prop = lvl - 1;
        let mut cursor = 0usize;
        while cursor < buckets[level].len() {
            let packed = buckets[level][cursor] as usize;
            cursor += 1;
            let lx = packed & 15;
            let lz = (packed >> 4) & 15;
            let y = packed >> 8;
            let sec_idx = y >> 4;
            let ly = y & 15;
            let cur = match &chunk.sections[sec_idx] {
                Some(sec) => {
                    if IS_SKY {
                        sec.get_sky_light(lx, ly, lz)
                    } else {
                        sec.get_block_light(lx, ly, lz)
                    }
                }
                None => {
                    if IS_SKY {
                        chunk.get_sky_light(lx, y, lz)
                    } else {
                        0
                    }
                }
            };
            if cur != lvl {
                continue;
            }
            // Fast horizontal 4-neighbor pass on the already-known `sec_idx`!
            if let Some(sec) = chunk.sections[sec_idx].as_mut() {
                let y_off = ly << 8;
                let mut try_horiz = |nx: usize, nz: usize| {
                    let n_cur = if IS_SKY {
                        sec.get_sky_light(nx, ly, nz)
                    } else {
                        sec.get_block_light(nx, ly, nz)
                    };
                    if n_cur >= max_prop {
                        return;
                    }
                    let st = sec.states[y_off | (nz << 4) | nx];
                    let n_op = if st == 0 {
                        0
                    } else {
                        crate::lighting::fast_effective_raw_opacity(st)
                    };
                    if n_op >= 15 {
                        return;
                    }
                    let prop = lvl.saturating_sub(n_op.max(1));
                    if prop > n_cur {
                        if IS_SKY {
                            sec.set_sky_light(nx, ly, nz, prop);
                        } else {
                            sec.set_block_light(nx, ly, nz, prop);
                        }
                        if prop > 1 {
                            buckets[prop as usize].push(((y << 8) | (nz << 4) | nx) as u32);
                        }
                    }
                };
                if lx > 0 {
                    try_horiz(lx - 1, lz);
                }
                if lx < 15 {
                    try_horiz(lx + 1, lz);
                }
                if lz > 0 {
                    try_horiz(lx, lz - 1);
                }
                if lz < 15 {
                    try_horiz(lx, lz + 1);
                }
            }
            let mut try_vert = |ny: usize| {
                let n_sec_idx = ny >> 4;
                let n_ly = ny & 15;
                let n_cur = match &chunk.sections[n_sec_idx] {
                    Some(section) => {
                        if IS_SKY {
                            section.get_sky_light(lx, n_ly, lz)
                        } else {
                            section.get_block_light(lx, n_ly, lz)
                        }
                    }
                    None => {
                        if IS_SKY {
                            chunk.get_sky_light(lx, ny, lz)
                        } else {
                            0
                        }
                    }
                };
                if n_cur >= max_prop {
                    return;
                }
                let n_op = match &chunk.sections[n_sec_idx] {
                    Some(section) => {
                        let st = section.states[(n_ly << 8) | (lz << 4) | lx];
                        if st == 0 {
                            0
                        } else {
                            crate::lighting::fast_effective_raw_opacity(st)
                        }
                    }
                    None => 0,
                };
                if n_op >= 15 {
                    return;
                }
                let prop = lvl.saturating_sub(n_op.max(1));
                if prop > n_cur {
                    if chunk.sections[n_sec_idx].is_none() {
                        let section = chunk.new_section_with_sky_visibility(n_sec_idx);
                        chunk.sections[n_sec_idx] = Some(section);
                    }
                    let section = chunk.sections[n_sec_idx].as_mut().unwrap();
                    if IS_SKY {
                        section.set_sky_light(lx, n_ly, lz, prop);
                    } else {
                        section.set_block_light(lx, n_ly, lz, prop);
                    }
                    if prop > 1 {
                        buckets[prop as usize].push(((ny << 8) | (lz << 4) | lx) as u32);
                    }
                }
            };
            if y > 0 {
                try_vert(y - 1);
            }
            if y < chan_max_y {
                try_vert(y + 1);
            }
        }
    }

    any_changed
}

/// Propagates skylight and blocklight inward across the 4 horizontal chunk borders of `center`
/// from its cardinal neighbors `[North (-Z), South (+Z), West (-X), East (+X)]`, eliminating
/// vertical shadow and torch-light seams between independently generated chunks.
///
/// Returns `true` if any skylight or blocklight voxel in `center` was increased.
pub fn propagate_chunk_border_light(
    center: &mut ChunkColumn,
    neighbors: [Option<&ChunkColumn>; 4],
) -> bool {
    if neighbors.iter().all(Option::is_none) {
        return false;
    }

    let mut top_sec: Option<usize> = None;
    let mut center_top_sec: Option<usize> = None;
    for sec_idx in (0..SECTIONS_PER_CHUNK).rev() {
        let has_center = center.sections[sec_idx].is_some();
        if has_center && center_top_sec.is_none() {
            center_top_sec = Some(sec_idx);
        }
        if top_sec.is_none()
            && (has_center || neighbors.iter().flatten().any(|n| n.sections[sec_idx].is_some()))
        {
            top_sec = Some(sec_idx);
        }
    }
    let Some(top_sec) = top_sec else {
        return false;
    };
    let max_y = ((top_sec << 4) + 15).min(255);
    let max_y_sky = center_top_sec.map(|s| ((s << 4) + 15).min(255));

    CHUNK_LIGHT_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let buckets = &mut scratch.buckets;

        let sky_changed = match center_top_sec {
            Some(cts) => propagate_border_channel::<true>(
                center,
                neighbors,
                cts,
                max_y_sky.unwrap_or(0),
                buckets,
            ),
            None => false,
        };
        let blk_changed = propagate_border_channel::<false>(
            center,
            neighbors,
            top_sec,
            max_y,
            buckets,
        );
        if sky_changed || blk_changed {
            center.dirty = true;
            true
        } else {
            false
        }
    })
}
