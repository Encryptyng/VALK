//! MapGenMineshaft and StructureMineshaftPieces. The game tests every
//! candidate chunk and builds each mine depth first from its dirt room.
use super::StructureInventory;
use super::geometry::{Exit, MapSeed, height_offset, intersects, translate_y};
use super::placement::{Placement, roll_book};
use super::{Box3, ChunkColumn, OverworldGenerator, WorldGenRng, blocks, gen_blocks::*};
use crate::loot_tables::{LootTableKind, MineshaftCart};
use MineshaftPieceKind::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::worldgen) enum MineshaftPieceKind {
    DirtRoom,
    Corridor,
    Crossing,
    Stairs,
}

#[derive(Debug, Clone, Copy)]
pub(in crate::worldgen) struct MineshaftPiece {
    pub(in crate::worldgen) kind: MineshaftPieceKind,
    pub(in crate::worldgen) dir: u8,
    pub(in crate::worldgen) length: i32,
    pub(in crate::worldgen) bounds: Box3,
    pub(super) spiders: bool,
    rails: bool,
    #[cfg(test)]
    depth: i32,
    spawner_placed: bool,
}

#[derive(Debug, Clone)]
pub(in crate::worldgen) struct MineshaftLayout {
    pub(in crate::worldgen) pieces: Vec<MineshaftPiece>,
    pub(in crate::worldgen) bounds: Box3,
    entrances: Vec<Box3>,
}

impl MineshaftLayout {
    fn new(map: MapSeed, cx: i32, cz: i32, sea: i32) -> Option<Self> {
        let mut rng = map.start(cx, cz);
        if rng.next_f64() >= 0.004 || rng.next_int(80) >= cx.abs().max(cz.abs()) {
            return None;
        }
        let (x, z) = (cx * 16 + 2, cz * 16 + 2);
        let b = Box3::new(
            x,
            50,
            z,
            x + 7 + rng.next_int(6),
            54 + rng.next_int(6),
            z + 7 + rng.next_int(6),
        );
        let room = MineshaftPiece {
            kind: DirtRoom,
            dir: 4,
            length: 0,
            bounds: b,
            spiders: false,
            rails: false,
            #[cfg(test)]
            depth: 0,
            spawner_placed: false,
        };
        let mut layout = Self {
            pieces: vec![room],
            bounds: b,
            entrances: Vec::new(),
        };
        for dir in [0, 2, 3, 1] {
            let width = if dir & 1 == 0 {
                b.x1 - b.x0 + 1
            } else {
                b.z1 - b.z0 + 1
            };
            let mut u = 0;
            while u < width {
                u += rng.next_int(width);
                if u + 3 > width {
                    break;
                }
                let exit = Exit::normal(b, dir, u, rng.next_int((b.y1 - b.y0 - 3).max(1)) + 1);
                if let Some(mut entrance) = layout.add(&mut rng, exit, 0) {
                    match dir {
                        0 => {
                            entrance.z0 = b.z0;
                            entrance.z1 = b.z0 + 1;
                        }
                        2 => {
                            entrance.z0 = b.z1 - 1;
                            entrance.z1 = b.z1;
                        }
                        3 => {
                            entrance.x0 = b.x0;
                            entrance.x1 = b.x0 + 1;
                        }
                        _ => {
                            entrance.x0 = b.x1 - 1;
                            entrance.x1 = b.x1;
                        }
                    }
                    layout.entrances.push(entrance);
                }
                u += 4;
            }
        }
        let dy = height_offset(layout.bounds, &mut rng, sea);
        translate_y(&mut layout.bounds, dy);
        for p in &mut layout.pieces {
            translate_y(&mut p.bounds, dy);
        }
        for b in &mut layout.entrances {
            translate_y(b, dy);
        }
        Some(layout)
    }

    fn add(&mut self, rng: &mut WorldGenRng, exit: Exit, parent: i32) -> Option<Box3> {
        let room = self.pieces[0].bounds;
        if parent > 8 || (exit.x - room.x0).abs() > 80 || (exit.z - room.z0).abs() > 80 {
            return None;
        }
        let fits = |b: Box3| self.pieces.iter().all(|p| !intersects(p.bounds, b));
        let (kind, b) = match rng.next_int(100) {
            80.. => {
                let high = if rng.next_int(4) == 0 { 7 } else { 3 };
                (Crossing, exit.bounds([-1, 0, 0], [5, high, 5]))
            }
            70..=79 => (Stairs, exit.bounds([0, -5, 0], [3, 8, 9])),
            _ => {
                let sections = 2 + rng.next_int(3);
                let b = (1..=sections)
                    .rev()
                    .map(|n| exit.bounds([0, 0, 0], [3, 3, 5 * n]))
                    .find(|&b| fits(b))?;
                (Corridor, b)
            }
        };
        if kind != Corridor && !fits(b) {
            return None;
        }
        let rails = kind == Corridor && rng.next_int(3) == 0;
        let spiders = kind == Corridor && !rails && rng.next_int(23) == 0;
        let depth = parent + 1;
        let dir = exit.dir;
        let length = if dir & 1 == 0 {
            b.z1 - b.z0 + 1
        } else {
            b.x1 - b.x0 + 1
        };
        self.pieces.push(MineshaftPiece {
            kind,
            bounds: b,
            dir,
            length,
            #[cfg(test)]
            depth,
            rails,
            spiders,
            spawner_placed: false,
        });
        self.bounds = self.bounds.union(&b);
        match kind {
            Stairs => {
                self.add(rng, Exit::normal(b, dir, 0, 0), depth);
            }
            Crossing => {
                // Cross's lower exits are attempted N,S,W,E, except the way in.
                for side in [0, 2, 3, 1] {
                    if side != (dir ^ 2) {
                        self.add(rng, Exit::normal(b, side, 1, 0), depth);
                    }
                }
                if b.y1 - b.y0 > 2 {
                    for side in [0, 3, 1, 2] {
                        if rng.next_bool() {
                            self.add(rng, Exit::normal(b, side, 1, 4), depth);
                        }
                    }
                }
            }
            Corridor => {
                let turn = rng.next_int(4);
                let dy = rng.next_int(3) - 1;
                let next = if turn <= 1 {
                    Exit::normal(b, dir, 0, dy)
                } else {
                    let along = if matches!(dir, 0 | 3) { 0 } else { length - 4 };
                    Exit::side(b, dir, turn == 3, dy, along)
                };
                self.add(rng, next, depth);
                if depth < 8 {
                    for along in (3..length - 3).step_by(5) {
                        let branch = rng.next_int(5);
                        if branch < 2 {
                            self.add(rng, Exit::side(b, dir, branch == 1, 0, along), depth + 1);
                        }
                    }
                }
            }
            DirtRoom => unreachable!(),
        }
        Some(b)
    }

    fn origin(&self) -> [i32; 3] {
        let b = self.pieces[0].bounds;
        [b.x0, b.y0, b.z0]
    }

    /// MapGenStructure iterates HashMap<Long, StructureStart> by bucket.
    /// Fresh local scans use the initial 16 buckets. Entries in one bucket
    /// retain insertion order, including distinct keys with identical hashes.
    fn generation_order(&self, first: Option<(i32, i32)>) -> (u32, i32, i32, i32, i32) {
        let [x, _, z] = self.origin();
        let (cx, cz) = (x >> 4, z >> 4);
        let hash = (cx ^ cz) as u32;
        let bucket = (hash ^ (hash >> 16)) & 15;
        // The terrain provider scans rows (Z, then X). A start is first
        // visible eight chunks before its origin, bounded by the initial
        // provider column. MapGenBase scans X then Z inside that column.
        // Streaming without an explicit region uses the same unbounded
        // row order, independent of which worker happened to visit first.
        let (left, top) = first.unwrap_or((i32::MIN, i32::MIN));
        (bucket, (cz - 8).max(top), (cx - 8).max(left), cx, cz)
    }

    /// The server keeps spawnerPlaced between population calls. A whole
    /// support triple in an earlier row guarantees the spawner was already
    /// attempted, even if that population region is outside this column.
    fn restore_spawners(&mut self, p: &mut Placement<'_>, first: Option<(i32, i32)>) {
        let here = ((p.clip.z0 - 8) >> 4, (p.clip.x0 - 8) >> 4);
        for piece in &mut self.pieces {
            if !piece.spiders || piece.spawner_placed || !intersects(piece.bounds, p.clip) {
                continue;
            }
            let at = |w| super::geometry::world_pos(piece.bounds, piece.dir, 1, 0, w);
            let earlier = |[x, _, z]: [i32; 3]| {
                let (cx, cz) = ((x - 8) >> 4, (z - 8) >> 4);
                (cz, cx) < here && first.is_none_or(|(x0, z0)| cx >= x0 && cz >= z0)
            };
            piece.spawner_placed = (2..piece.length).step_by(5).any(|w| {
                let candidates = [at(w - 1), at(w), at(w + 1)];
                let mut covered = true;
                for pos in candidates {
                    if !earlier(pos) {
                        covered = false;
                        continue;
                    }
                    if p.previous_block(pos) == Some(MOB_SPAWNER) {
                        return true;
                    }
                }
                covered
            });
        }
    }

    pub(super) fn draw(&mut self, p: &mut Placement<'_>) {
        for i in 0..self.pieces.len() {
            let piece = self.pieces[i];
            let b = piece.bounds;
            let dir = if matches!(piece.kind, DirtRoom | Crossing) {
                4
            } else {
                piece.dir
            };
            if !p.begin(b, dir) || p.liquid() {
                continue;
            }
            match piece.kind {
                Stairs => {
                    p.fill([0, 5, 0, 2, 7, 1], AIR);
                    p.fill([0, 0, 7, 2, 2, 8], AIR);
                    for i in 0..5 {
                        p.fill([0, 5 - i - i32::from(i < 4), 2 + i, 2, 7 - i, 2 + i], AIR);
                    }
                }
                DirtRoom => self.dirt_room(p, b),
                Crossing => Self::cross(p, b),
                Corridor => Self::corridor(p, &mut self.pieces[i]),
            }
        }
    }

    fn dirt_room(&self, p: &mut Placement<'_>, b: Box3) {
        let width = (b.x1 - b.x0 + 1) as f32;
        let height = (b.y1 - b.y0 - 3) as f32;
        let length = (b.z1 - b.z0 + 1) as f32;
        let cx = b.x0 as f32 + width * 0.5;
        let cz = b.z0 as f32 + length * 0.5;
        for x in b.x0..=b.x1 {
            for z in b.z0..=b.z1 {
                if p.get(x, b.y0, z) != AIR {
                    p.set(x, b.y0, z, DIRT);
                }
                for y in b.y0 + 4..=b.y1 {
                    let dx = (x as f32 - cx) / (width * 0.5);
                    let dy = (y - b.y0 - 4) as f32 / height;
                    let dz = (z as f32 - cz) / (length * 0.5);
                    if dx * dx + dy * dy + dz * dz <= 1.05 {
                        p.set(x, y, z, AIR);
                    }
                }
            }
        }
        p.fill([b.x0, b.y0 + 1, b.z0, b.x1, b.y0 + 3, b.z1], AIR);
        for e in &self.entrances {
            p.fill([e.x0, e.y1 - 2, e.z0, e.x1, e.y1, e.z1], AIR);
        }
    }

    fn cross(p: &mut Placement<'_>, b: Box3) {
        for y in (b.y0..=b.y1).step_by(4) {
            p.fill([b.x0 + 1, y, b.z0, b.x1 - 1, y + 2, b.z1], AIR);
            p.fill([b.x0, y, b.z0 + 1, b.x1, y + 2, b.z1 - 1], AIR);
        }
        if b.y1 - b.y0 > 2 {
            p.fill(
                [b.x0 + 1, b.y0 + 3, b.z0 + 1, b.x1 - 1, b.y0 + 3, b.z1 - 1],
                AIR,
            );
        }
        for x in [b.x0 + 1, b.x1 - 1] {
            for z in [b.z0 + 1, b.z1 - 1] {
                p.fill([x, b.y0, z, x, b.y1, z], OAK_PLANKS);
            }
        }
        for x in b.x0..=b.x1 {
            for z in b.z0..=b.z1 {
                if p.get(x, b.y0 - 1, z) == AIR {
                    p.set(x, b.y0 - 1, z, OAK_PLANKS);
                }
            }
        }
    }

    fn corridor(p: &mut Placement<'_>, piece: &mut MineshaftPiece) {
        let end = piece.length - 1;
        p.fill([0, 0, 0, 2, 1, end], AIR);
        p.chance_fill([0, 2, 0, 2, 2, end], 0.8, AIR);
        if piece.spiders {
            p.chance_fill([0, 0, 0, 2, 1, end], 0.6, COBWEB);
        }
        for z in (2..=end).step_by(5) {
            for x in [0, 2] {
                p.fill([x, 0, z, x, 1, z], OAK_FENCE);
            }
            if p.rng.next_int(4) == 0 {
                p.set(0, 2, z, OAK_PLANKS);
                p.set(2, 2, z, OAK_PLANKS);
            } else {
                p.fill([0, 2, z, 2, 2, z], OAK_PLANKS);
            }
            for (dz, chance) in [(-1, 0.1), (1, 0.1), (-2, 0.05), (2, 0.05)] {
                for x in [0, 2] {
                    if p.rng.next_f32() < chance {
                        p.set(x, 2, z + dz, COBWEB);
                    }
                }
            }
            for dz in [-1, 1] {
                // In 1.8.9 getStateFromMeta(EnumFacing.UP.getIndex()) is meta 1.
                if p.rng.next_f32() < 0.05 {
                    p.mine_torch(1, 2, z + dz);
                }
            }
            for (x, w) in [(2, z - 1), (0, z + 1)] {
                if p.rng.next_int(100) != 0 {
                    continue;
                }
                let book_seed = (p.rng.raw_state() ^ 0x5deece66d) as i64;
                roll_book(&mut p.rng);
                let rolls = 3 + p.rng.next_int(4);
                if p.contains(x, 0, w) && p.get(x, 0, w) == AIR {
                    let orientation = u16::from(p.rng.next_bool()) ^ u16::from(piece.dir & 1);
                    p.mine_rail(x, 0, w, RAIL_NS | orientation);
                    p.record_inventory(
                        p.world(x, 0, w),
                        LootTableKind::Mineshaft,
                        rolls,
                        book_seed,
                    );
                }
            }
            if piece.spiders && !piece.spawner_placed {
                let w = z - 1 + p.rng.next_int(3);
                if p.contains(1, 0, w) {
                    p.set(1, 0, w, MOB_SPAWNER);
                    piece.spawner_placed = true;
                }
            }
        }
        for x in 0..=2 {
            for z in 0..=end {
                if p.get(x, -1, z) == AIR {
                    p.set(x, -1, z, OAK_PLANKS);
                }
            }
        }
        if piece.rails {
            for z in 0..=end {
                if blocks::is_opaque(p.get(1, -1, z)) && p.rng.next_f32() < 0.7 {
                    p.mine_rail(1, 0, z, if piece.dir & 1 == 0 { RAIL_NS } else { RAIL_EW });
                }
            }
        }
    }
}

impl OverworldGenerator {
    #[cfg(test)]
    pub(in crate::worldgen) fn build_mineshaft_layout(
        &self,
        cx: i32,
        cz: i32,
    ) -> Option<MineshaftLayout> {
        MineshaftLayout::new(
            MapSeed::new(self.seed),
            cx,
            cz,
            self.settings.sea_level as i32,
        )
    }

    /// The furthest permitted entrance is 80 blocks from the room and
    /// corridors extend up to another 19. Include the 8-block populate offset.
    fn nearby_mineshafts(&self, cx: i32, cz: i32) -> impl Iterator<Item = MineshaftLayout> {
        let map = MapSeed::new(self.seed);
        let sea = self.settings.sea_level as i32;
        (cx - 7..=cx + 7).flat_map(move |x| {
            (cz - 7..=cz + 7).filter_map(move |z| MineshaftLayout::new(map, x, z, sea))
        })
    }

    /// Anchor of a mine intersecting the requested column. Prefer the local
    /// dirt room when several independent mines share a chunk.
    pub fn mineshaft_origin(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        self.nearby_mineshafts(cx, cz)
            .filter(|m| m.bounds.overlaps_chunk(cx, cz))
            .map(|m| m.origin())
            .min_by_key(|&[x, _, z]| ((x >> 4) - cx).abs() + ((z >> 4) - cz).abs())
    }

    pub(super) fn mine_piece_at(&self, x: i32, y: i32, z: i32, spider: bool) -> bool {
        self.nearby_mineshafts(x >> 4, z >> 4).any(|m| {
            m.bounds.contains(x, y, z)
                && m.pieces
                    .iter()
                    .any(|p| (!spider || p.spiders) && p.bounds.contains(x, y, z))
        })
    }

    pub(in crate::worldgen) fn draw_mine_window(
        &self,
        px: i32,
        pz: i32,
        columns: &mut [ChunkColumn; 4],
        rng: &mut WorldGenRng,
        containers: &mut Vec<StructureInventory>,
        first: Option<(i32, i32)>,
    ) {
        let (x, z) = (px * 16 + 8, pz * 16 + 8);
        let clip = Box3::new(x, 1, z, x + 15, 255, z + 15);
        let mut layouts: Vec<_> = self
            .nearby_mineshafts(px, pz)
            .filter(|m| intersects(m.bounds, clip))
            .collect();
        if layouts.is_empty() {
            return;
        }
        layouts.sort_by_key(|m| m.generation_order(first));
        containers.extend(Placement::render_window(
            px,
            pz,
            columns,
            rng,
            first,
            &mut |nx, nz| self.before_population(nx, nz).copy_without_light(),
            |p| {
                for layout in &mut layouts {
                    layout.restore_spawners(p, first);
                    layout.draw(p);
                }
            },
        ));
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn draw_mineshafts(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
        rngs: &mut [WorldGenRng; 4],
        containers: &mut Vec<StructureInventory>,
    ) -> bool {
        let area = Box3::new(cx * 16 - 8, 1, cz * 16 - 8, cx * 16 + 23, 255, cz * 16 + 23);
        let mut layouts: Vec<_> = self
            .nearby_mineshafts(cx, cz)
            .filter(|m| intersects(m.bounds, area))
            .collect();
        if layouts.is_empty() {
            return false;
        }
        layouts.sort_by_key(|m| m.generation_order(None));
        let generated = layouts.iter().any(|m| m.bounds.overlaps_chunk(cx, cz));
        // Every mine touching a region sees previous mines' block edits,
        // including the three neighboring storage columns across +8 seams.
        containers.extend(Placement::render(
            rngs,
            chunk,
            area,
            &mut |nx, nz| self.generate_raw_chunk(nx, nz),
            |p| {
                for layout in &mut layouts {
                    if intersects(layout.bounds, p.clip) {
                        layout.restore_spawners(p, None);
                        layout.draw(p);
                    }
                }
            },
        ));
        generated
    }

    /// Return the generated carts without replaying terrain and structure placement.
    pub fn mineshaft_chest_minecarts(&self, cx: i32, cz: i32) -> Vec<MineshaftCart> {
        if !self.map_features || !self.settings.use_mineshafts {
            return Vec::new();
        }
        self.structure_containers(cx, cz)
            .iter()
            .filter(|c| c.kind == LootTableKind::Mineshaft)
            .map(|c| MineshaftCart {
                rail: c.position,
                items: c.items.clone(),
                book_seed: c.book_seed,
            })
            .collect()
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn generate_mineshafts_with_rng(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
        rngs: &mut [WorldGenRng; 4],
    ) -> bool {
        self.draw_mineshafts(cx, cz, chunk, rngs, &mut Vec::new())
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn generate_mineshafts(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
    ) -> bool {
        self.generate_mineshafts_with_rng(
            cx,
            cz,
            chunk,
            &mut MapSeed::new(self.seed).windows(cx, cz),
        )
    }
}

#[cfg(test)]
mod parity;
