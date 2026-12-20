//! Structure starts share a single population Random. All writes for a
//! window precede its lakes and decoration, and can see prior windows.
use super::*;

impl Patch<'_> {
    pub(super) fn structures(&mut self, rng: &mut WorldGenRng) -> bool {
        if !self.g.map_features {
            return false;
        }
        let pos = self.input[0].chunk.pos;
        let (px, pz) = (pos.x, pos.z);
        let mut cols = Box::new(std::array::from_fn::<_, 4, _>(|i| {
            self.input[i].copy_without_light()
        }));
        let settings = &self.g.settings;
        if settings.use_mineshafts {
            self.g
                .draw_mine_window(px, pz, &mut cols, rng, &mut self.containers, self.first);
        }
        let village = settings.use_villages && self.village(px, pz, &mut cols, rng);
        if settings.use_strongholds {
            self.g
                .draw_stronghold_window(px, pz, &mut cols, rng, &mut self.containers, self.first);
        }
        if settings.use_temples {
            self.g
                .draw_scattered_window(px, pz, &mut cols, rng, &mut self.containers, self.first);
        }
        if settings.use_monuments {
            self.g
                .draw_monument_window(px, pz, &mut cols, rng, self.first);
        }

        for (i, c) in cols.iter().enumerate() {
            let (dx, dz) = ((i & 1) * 16, (i >> 1) * 16);
            // A rail can update a neighbouring rail beyond the window clip.
            for sy in 0..16 {
                let old = self.input[i].chunk.sections[sy].as_ref();
                let new = c.sections[sy].as_ref();
                if old.map(|s| &s.states) == new.map(|s| &s.states) {
                    continue;
                }
                for h in 0..16 {
                    let y = sy * 16 + h;
                    for z in 0..16 {
                        for x in 0..16 {
                            let state = c.get_block(x, y, z);
                            if state != self.input[i].chunk.get_block(x, y, z) {
                                self.forest_write(
                                    (dx + x) as i32,
                                    y as i32,
                                    (dz + z) as i32,
                                    state,
                                );
                            }
                        }
                    }
                }
            }
        }
        self.after_ores = Some(cols);
        village
    }

    fn village(
        &mut self,
        px: i32,
        pz: i32,
        cols: &mut [ChunkColumn; 4],
        rng: &mut WorldGenRng,
    ) -> bool {
        let start = *rng;
        let mut streams = [start; 4];
        if !self.g.draw_villages(px, pz, None, &mut streams, |_, _| {}) {
            return false;
        }
        *rng = streams[3];

        // A foundation stops at an existing plant. Render on the live
        // terrain, then commit only the 8x8 quadrant owned by this window.
        for (i, c) in cols.iter_mut().enumerate() {
            let mut work = self.input[i].copy_without_light();
            for (dst, src) in work.sections.iter_mut().zip(&c.sections) {
                if let Some(src) = src {
                    let dst = dst.get_or_insert_with(ChunkSection::new_empty);
                    dst.states.copy_from_slice(&src.states[..]);
                    dst.non_air_count = src.non_air_count;
                }
            }
            let (dx, dz) = (i & 1, i >> 1);
            let (u, w) = (8 - dx * 8, 8 - dz * 8);
            let mut slots: [Option<LootItem>; 27] = std::array::from_fn(|_| None);
            let mut chest = None;
            self.g.draw_villages(
                px + dx as i32,
                pz + dz as i32,
                Some(&mut work),
                &mut [start; 4],
                |pos, item| {
                    if ((pos[0] - 8) >> 4, (pos[2] - 8) >> 4) == (px, pz) {
                        let slot = item.slot as usize;
                        slots[slot] = Some(item);
                        chest = Some(pos);
                    }
                },
            );
            if let Some(position) = chest {
                self.containers.push(StructureInventory {
                    position,
                    kind: LootTableKind::VillageBlacksmith,
                    items: slots.into_iter().flatten().collect(),
                    book_seed: 0,
                });
            }
            for sy in 0..16 {
                if work.sections[sy].as_ref().map(|s| &s.states)
                    == c.sections[sy].as_ref().map(|s| &s.states)
                {
                    continue;
                }
                for y in sy * 16..sy * 16 + 16 {
                    for z in w..w + 8 {
                        for x in u..u + 8 {
                            let state = work.get_block(x, y, z);
                            if state != c.get_block(x, y, z) {
                                c.set_block(x, y, z, state);
                            }
                        }
                    }
                }
            }
        }
        true
    }
}

impl OverworldGenerator {
    pub(in crate::worldgen) fn structure_containers(
        &self,
        cx: i32,
        cz: i32,
    ) -> Vec<StructureInventory> {
        let mut loot = Vec::new();
        for pz in cz - 1..=cz {
            for px in cx - 1..=cx {
                let plan = self.feature_window(px, pz);
                loot.extend(
                    plan.containers
                        .iter()
                        .filter(|c| (c.position[0] >> 4, c.position[2] >> 4) == (cx, cz))
                        .cloned(),
                );
            }
        }
        loot
    }
}
