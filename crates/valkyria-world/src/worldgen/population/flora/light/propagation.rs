//! World.checkLightFor(SKY) while neighboring chunks are loaded.
//! Allocate the work arrays only when a mushroom actually needs a light probe.
use super::*;

const STRIDE: usize = 32 * 32;
const CELLS: usize = 256 * STRIDE;
const HORIZONTAL: [i32; 4] = [-32, 1, 32, -1];
const REMOVE: [i32; 6] = [-1024, 1024, -32, 32, -1, 1];
const SPREAD: [i32; 6] = [-1, 1, -1024, 1024, -32, 32];
const LIMIT: usize = 32768;

#[inline]
fn adjacent(index: usize, delta: i32) -> Option<usize> {
    let next = index.wrapping_add_signed(delta as isize);
    if next >= CELLS
        || (delta.abs() == 1 && (next ^ index) & !31 != 0)
        || (delta.abs() == 32 && (next ^ index) & !(STRIDE - 1) != 0)
    {
        None
    } else {
        Some(next)
    }
}

#[inline]
fn distance(i: usize, j: usize) -> usize {
    (i & 31).abs_diff(j & 31)
        + ((i >> 5) & 31).abs_diff((j >> 5) & 31)
        + (i >> 10).abs_diff(j >> 10)
}

#[inline]
fn part(column: usize) -> usize {
    ((column >> 4) & 1) | ((column >> 8) & 2)
}

#[inline]
fn bit(index: usize) -> u64 {
    1u64 << (16 * part(index) + (index >> 14))
}

pub(super) struct Light {
    sky: Box<[u8]>,
    opacity: Box<[u8]>,
    height: [usize; STRIDE],
    loaded: [bool; STRIDE],
    present: u64,
    queue: Vec<u32>,
}

impl Light {
    pub(super) fn replay(patch: &Patch<'_>) -> Box<Self> {
        let mut light = Self {
            sky: vec![0; CELLS].into_boxed_slice(),
            opacity: vec![0; CELLS].into_boxed_slice(),
            height: [0; STRIDE],
            loaded: std::array::from_fn(|i| {
                patch.area_loaded((i & 31) as i32, (i >> 5) as i32, 17)
            }),
            present: 0,
            queue: Vec::new(),
        };
        for (i, input) in patch.input.iter().enumerate() {
            let origin = 16 * (i & 1) + 512 * (i >> 1);
            for (s, section) in input.chunk.sections.iter().enumerate() {
                let Some(section) = section else { continue };
                light.present |= 1u64 << (s + i * 16);
                for (j, &state) in section.states.iter().enumerate() {
                    let k = origin + (s << 14) + ((j >> 8) << 10) + ((j & 240) << 1) + (j & 15);
                    light.opacity[k] = block_props(state).light_opacity.min(15);
                }
            }
        }
        // The input already contains the earlier windows' blocks. Restore
        // their original opacity, then replay each edit once in time order.
        for event in patch.sky_history.preceding().rev() {
            let index = event as usize & (CELLS - 1);
            light.opacity[index] = (event >> 24) as u8 & 15;
            if event & CREATED != 0 {
                light.present &= !bit(index);
            }
        }
        for i in 0..4 {
            light.rebuild(i);
        }
        for event in patch
            .sky_history
            .preceding()
            .chain(patch.sky_history.updates.iter().copied())
        {
            light.edit(event);
        }
        Box::new(light)
    }

    pub(super) fn edit(&mut self, event: u32) {
        let index = (event as usize) & (CELLS - 1);
        let col = index & (STRIDE - 1);
        let y = index >> 10;
        let opacity = ((event >> 18) & 15) as u8;
        let old = self.opacity[index];
        if event & CREATED != 0 {
            self.present |= bit(index);
        }
        self.opacity[index] = opacity;
        if event & REBUILD != 0 {
            self.rebuild(part(index));
        } else if opacity != old {
            if opacity > 0 && y >= self.height[col] {
                self.relight(col, y + 1);
            } else if opacity == 0 && y + 1 == self.height[col] {
                self.relight(col, y);
            }
        }
        if (old != opacity || event & EMITTER != 0) && self.loaded[col] {
            self.check(index);
        }
    }

    fn rebuild(&mut self, sector: usize) {
        let origin = 16 * (sector & 1) + 512 * (sector >> 1);
        for z in 0..16 {
            for x in 0..16 {
                let col = origin + (z << 5) + x;
                let mut h = 256;
                while h > 0 && self.opacity[col + (h - 1) * STRIDE] == 0 {
                    h -= 1;
                }
                self.height[col] = h;
                let mut sky = 15u8;
                for y in (1..256).rev() {
                    let i = col + y * STRIDE;
                    let level = self.opacity[i];
                    sky = sky.saturating_sub(if sky == 15 { level } else { level.max(1) });
                    if sky == 0 {
                        break;
                    }
                    if self.present & bit(i) != 0 {
                        self.sky[i] = sky;
                    }
                }
            }
        }
    }

    fn relight(&mut self, col: usize, start: usize) {
        let old = self.height[col] & 255;
        let mut new = old.max(start);
        while new > 0 && self.opacity[col + (new - 1) * STRIDE] == 0 {
            new -= 1;
        }
        if new == old {
            return;
        }
        let (lo, hi) = (new.min(old), new.max(old));
        // markBlocksDirtyVertical uses the previous height before the
        // new value is committed to the chunk height map.
        if self.loaded[col] {
            for y in lo..=hi.min(255) {
                self.check(col + y * STRIDE);
            }
        }
        self.height[col] = new;
        for y in lo..hi {
            let i = col + y * STRIDE;
            if self.present & bit(i) != 0 {
                self.sky[i] = if new < old { 15 } else { 0 };
            }
        }
        let mut sky = 15u8;
        for y in (0..new).rev() {
            let i = col + y * STRIDE;
            sky = sky.saturating_sub(self.opacity[i].max(1));
            if self.present & bit(i) != 0 {
                self.sky[i] = sky;
            }
            if sky == 0 {
                break;
            }
        }
        for delta in HORIZONTAL.into_iter().chain([0]) {
            if let Some(neighbor) = adjacent(col, delta)
                && neighbor < STRIDE
                && self.loaded[neighbor]
            {
                for y in lo..hi {
                    self.check(neighbor + y * STRIDE);
                }
            }
        }
    }

    #[inline]
    pub(super) fn read(&self, i: usize) -> u8 {
        if self.present & bit(i) == 0 {
            if i >> 10 >= self.height[i & (STRIDE - 1)] {
                15
            } else {
                0
            }
        } else {
            self.sky[i]
        }
    }

    #[inline]
    fn raw(&self, i: usize) -> u8 {
        if i >> 10 >= self.height[i & (STRIDE - 1)] {
            return 15;
        }
        let cost = self.opacity[i].max(1);
        if cost >= 15 {
            return 0;
        }
        let mut best = 0;
        for delta in REMOVE {
            if let Some(j) = adjacent(i, delta) {
                best = best.max(self.read(j));
                if best == 15 {
                    break;
                }
            }
        }
        best.saturating_sub(cost)
    }

    fn check(&mut self, start: usize) {
        let old = self.read(start);
        let new = self.raw(start);
        if old == new {
            return;
        }
        self.queue.clear();
        self.queue.push(start as u32 | (u32::from(old) << 18));
        if old > new {
            let mut cursor = 0;
            while cursor < self.queue.len() {
                let entry = self.queue[cursor];
                cursor += 1;
                let i = (entry as usize) & (CELLS - 1);
                let value = (entry >> 18) as u8;
                if self.read(i) != value {
                    continue;
                }
                self.sky[i] = 0;
                if value == 0 || distance(i, start) >= 17 {
                    continue;
                }
                for delta in REMOVE {
                    let Some(j) = adjacent(i, delta) else {
                        continue;
                    };
                    let Some(level) = value.checked_sub(self.opacity[j].max(1)) else {
                        continue;
                    };
                    if self.read(j) == level && self.queue.len() < LIMIT {
                        self.queue.push(j as u32 | (u32::from(level) << 18));
                    }
                }
            }
        }
        let mut cursor = 0;
        while cursor < self.queue.len() {
            let i = (self.queue[cursor] as usize) & (CELLS - 1);
            cursor += 1;
            let old = self.read(i);
            let new = self.raw(i);
            if old == new {
                continue;
            }
            if self.present & bit(i) == 0 {
                self.present |= bit(i);
                self.rebuild(part(i));
            }
            self.sky[i] = new;
            if new <= old || distance(i, start) >= 17 || self.queue.len() >= LIMIT - 6 {
                continue;
            }
            for delta in SPREAD {
                if let Some(j) = adjacent(i, delta)
                    && self.read(j) < new
                {
                    self.queue.push(j as u32);
                }
            }
        }
    }
}
