//! Mushrooms consult Chunk.getLightSubtracted during tree generation, before
//! the final world lighting pass. In 1.8 each height change only relights part
//! of a column. The order of canopy writes can affect a mushroom below it.
use super::*;

mod propagation;
#[cfg(test)]
mod tests;

/// The same chronological edits can be observed by up to four later
/// windows. Share one allocation, without retaining their full light maps.
pub(in crate::worldgen::population) type LightEdits = Option<Arc<Vec<u32>>>;

#[derive(Default)]
pub(in crate::worldgen::population) struct SkyHistory {
    created: u64,
    updates: Vec<u32>,
    lateral: std::cell::OnceCell<Box<propagation::Light>>,
    // Previous row (northwest, north, northeast), then the western neighbor.
    pub(in crate::worldgen::population) previous: [LightEdits; 4],
}

impl SkyHistory {
    pub(in crate::worldgen::population) fn into_edits(self) -> LightEdits {
        (!self.updates.is_empty()).then(|| Arc::new(self.updates))
    }

    fn preceding(&self) -> impl DoubleEndedIterator<Item = u32> + '_ {
        self.previous
            .iter()
            .zip(PREVIOUS)
            .flat_map(|(window, (dx, dz))| {
                let updates = window.as_deref().map_or(&[][..], Vec::as_slice);
                updates.iter().filter_map(move |&event| {
                    let i = (event & 31) as i32 + dx;
                    let j = ((event >> 5) & 31) as i32 + dz;
                    if !(0..32).contains(&i) || !(0..32).contains(&j) {
                        return None;
                    }
                    Some((event & !1023) | i as u32 | ((j as u32) << 5))
                })
            })
    }
}

// Reuse the low 18 bits of Patch's block key. Four bits record opacity
// saturated at 15, followed by two Chunk.setBlockState event flags.
// The upper byte stores the input opacity and the new light emission.
const CREATED: u32 = 1 << 22;
const REBUILD: u32 = 1 << 23;
const EMITTER: u32 = 0xf000_0000;
const PART: u32 = 16 | (16 << 5);
const STEPS: [(i32, i32, i32); 6] = [
    (-1, 0, 0),
    (1, 0, 0),
    (0, 0, -1),
    (0, 0, 1),
    (0, -1, 0),
    (0, 1, 0),
];
const PREVIOUS: [(i32, i32); 4] = [(-16, -16), (0, -16), (16, -16), (-16, 0)];

impl Patch<'_> {
    /// Retain the changes temporarily, without allocating per-block light
    /// maps. Only an actual mushroom on eligible soil needs a replay.
    pub(in crate::worldgen::population) fn record_light_edit(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        state: u16,
    ) {
        if self.edits.is_empty() {
            self.sky_history.created = 0;
            self.sky_history.updates.clear();
            self.sky_history.lateral.take();
        }
        let part = ((x >> 4) + 2 * (z >> 4)) as usize;
        let section = (y >> 4) as usize;
        let bit = 1u64 << (part * 16 + section);
        let mut flags = 0;
        if state != AIR
            && self.sky_history.created & bit == 0
            && self.input[part].chunk.sections[section].is_none()
        {
            self.sky_history.created |= bit;
            flags = CREATED;
            // A section allocated below a higher obstruction starts dark.
            // At or above the old height Chunk.generateSkylightMap runs.
            if y >= self.height(x, z) {
                flags |= REBUILD;
            }
        }
        // Transparent plants enter air. A brown mushroom (39) is different:
        // its emitted light triggers both the sky and block light checks.
        if flags == 0 && matches!(state >> 4, 31 | 32 | 37 | 38 | 40 | 111 | 175) {
            return;
        }
        let props = block_props(state);
        let original =
            self.input[part]
                .chunk
                .get_block((x & 15) as usize, y as usize, (z & 15) as usize);
        flags |= u32::from(block_props(original).light_opacity.min(15)) << 24;
        flags |= u32::from(props.light_emission) << 28;
        let key = ((y << 10) | (z << 5) | x) as u32;
        let opacity = u32::from(props.light_opacity.min(15));
        if let Some(light) = self.sky_history.lateral.get_mut() {
            light.edit(key | (opacity << 18) | flags);
        }
        self.sky_history.updates.push(key | (opacity << 18) | flags);
    }

    pub(super) fn mushroom_shade(&self, x: i32, y: i32, z: i32) -> bool {
        let (u, w) = ((x & 15) as usize, (z & 15) as usize);
        let target = y as usize;
        if self.col(x, z).get_block_light(u, target, w) >= 13 {
            return false;
        }
        let part = ((x >> 4) + 2 * (z >> 4)) as usize;
        let base = &self.input[part].chunk;
        let mut present = base.sections[target >> 4].is_some();
        let mut opacity = [0u8; 256];
        for (i, section) in base.sections.iter().enumerate() {
            if let Some(section) = section {
                for h in 0..16 {
                    opacity[i * 16 + h] = block_props(section.get(u, h, w)).light_opacity.min(15);
                }
            }
        }
        let mut height = top(&opacity, 256);
        let mut sky = direct(&opacity, height, target).unwrap_or(0);
        let column = ((z << 5) | x) as u32;
        for &event in &self.sky_history.updates {
            if (event ^ column) & PART != 0 {
                continue;
            }
            let h = ((event >> 10) & 255) as usize;
            if event & CREATED != 0 && h >> 4 == target >> 4 {
                present = true;
                sky = 0;
            }
            let same = event & 1023 == column;
            let value = ((event >> 18) & 15) as u8;
            if same {
                opacity[h] = value;
            }
            if event & REBUILD != 0 {
                height = top(&opacity, 256);
                // generateSkylightMap only writes positive levels.
                if let Some(light) = direct(&opacity, height, target)
                    && light > 0
                {
                    sky = light;
                }
            } else if same && ((value > 0 && h >= height) || (value == 0 && h + 1 == height)) {
                let old = height & 255;
                let start = if value > 0 { h + 1 } else { h };
                let new = top(&opacity, old.max(start));
                if old == new {
                    continue;
                }
                height = new;
                if (new..old).contains(&target) {
                    sky = 15;
                } else if target < new {
                    // relightBlock clears a newly shadowed interval. The
                    // downward sweep stops once the light reaches zero.
                    if target >= old {
                        sky = 0;
                    }
                    if let Some(light) = direct(&opacity, new, target) {
                        sky = light;
                    }
                }
            }
        }
        // A missing section reports full sky light, even below a roof.
        if !present || sky >= 13 {
            return false;
        }
        if !self.area_loaded(x, z, 17) {
            return true;
        }
        if self.nearby_emitter(x, y, z) && self.has_light_update(x, y, z) {
            return false;
        }
        let field = self
            .sky_history
            .lateral
            .get_or_init(|| propagation::Light::replay(self));
        field.read(((y << 10) | (z << 5) | x) as usize) < 13
    }

    // Raw lava in a cave does not emit into the surrounding blocks until
    // World.checkLightFor reaches it from a change to an emitting block.
    fn has_light_update(&self, x: i32, y: i32, z: i32) -> bool {
        let changed = |updates: &[u32], dx: i32, dz: i32| {
            updates.iter().any(|&event| {
                if event & EMITTER == 0 {
                    return false;
                }
                let i = (event & 31) as i32 + dx;
                let j = ((event >> 5) & 31) as i32 + dz;
                let h = ((event >> 10) & 255) as i32;
                (x - i).abs() + (z - j).abs() + (y - h).abs() <= 17
                    && self.area_loaded(i, j, 17)
                    && self.block_light_reaches([i, h, j], [x, y, z], (event >> 28) as u8)
            })
        };
        changed(&self.sky_history.updates, 0, 0)
            || self
                .sky_history
                .previous
                .iter()
                .zip(PREVIOUS)
                .any(|(edits, (dx, dz))| {
                    edits
                        .as_ref()
                        .is_some_and(|updates| changed(updates, dx, dz))
                })
    }

    /// Walk the increasing half of World.checkLightFor(BLOCK). A static
    /// lava cell becomes a source when the update reaches it. An unrelated
    /// spring in an adjacent sealed cave cannot illuminate this one.
    fn block_light_reaches(&self, [sx, sy, sz]: [i32; 3], target: [i32; 3], power: u8) -> bool {
        let mut queue = VecDeque::from([([sx, sy, sz], power)]);
        let mut levels = vec![0u8; 35 * 32 * 32];
        while let Some(([x, y, z], level)) = queue.pop_front() {
            if [x, y, z] == target && level >= 13 {
                return true;
            }
            if (x - sx).abs() + (y - sy).abs() + (z - sz).abs() >= 17 {
                continue;
            }
            for (dx, dy, dz) in STEPS {
                let (i, h, j) = (x + dx, y + dy, z + dz);
                if !(0..32).contains(&i) || !(0..32).contains(&j) || !(0..256).contains(&h) {
                    continue;
                }
                let k = ((h - sy + 17) * 1024 + j * 32 + i) as usize;
                if levels[k] >= level {
                    continue;
                }
                let props = block_props(self.get(i, h, j));
                let cost = if props.light_emission > 0 && props.light_opacity >= 15 {
                    1
                } else {
                    props.light_opacity.max(1)
                };
                let next = level.saturating_sub(cost).max(props.light_emission);
                if next > levels[k] {
                    levels[k] = next;
                    queue.push_back(([i, h, j], next));
                }
            }
        }
        false
    }

    /// The maximum block light is 15. To prevent a mushroom at level 13,
    /// its source must be within two steps and the path transparent.
    fn nearby_emitter(&self, x: i32, y: i32, z: i32) -> bool {
        for (u, v, w) in STEPS {
            let (i, h, j) = (x + u, y + v, z + w);
            let props = block_props(self.get(i, h, j));
            if props.light_emission >= 14 {
                return true;
            }
            if props.light_opacity > 1 {
                continue;
            }
            if STEPS
                .iter()
                .any(|&(a, b, c)| block_props(self.get(i + a, h + b, j + c)).light_emission == 15)
            {
                return true;
            }
        }
        false
    }
}

fn top(opacity: &[u8; 256], mut height: usize) -> usize {
    while height > 0 && opacity[height - 1] == 0 {
        height -= 1;
    }
    height
}

/// None means the light sweep stopped above the queried block, preserving
/// its previous value. Air attenuates by one once direct sky has been lost.
fn direct(opacity: &[u8; 256], height: usize, target: usize) -> Option<u8> {
    let mut sky = 15u8;
    for h in (target..height).rev() {
        if sky == 0 {
            return None;
        }
        sky = sky.saturating_sub(opacity[h].max(1));
    }
    Some(sky)
}
