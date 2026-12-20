//! MapGenNetherBridge.Start and StructureNetherBridgePieces. The region RNG
//! remains positioned immediately after canSpawnStructureAtCoords succeeds.
use super::{ChunkColumn, NetherGenerator, WorldGenRng};
use crate::worldgen::overworld_structures::geometry::{Exit, MapSeed, intersects, translate_y};
use crate::worldgen::overworld_structures::placement::Placement;
use crate::worldgen::village::Box3;
use NetherPieceKind::*;

#[cfg(test)]
mod parity;
mod rooms;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::worldgen) enum NetherPieceKind {
    Start,
    Straight,
    Crossing3,
    Crossing,
    Stairs,
    Throne,
    Entrance,
    Corridor5,
    Crossing2,
    Corridor2,
    Corridor,
    Corridor3,
    Corridor4,
    NetherStalkRoom,
    End,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::worldgen) struct NetherPiece {
    pub(in crate::worldgen) kind: NetherPieceKind,
    pub(in crate::worldgen) dir: u8,
    pub(in crate::worldgen) bounds: Box3,
    depth: i32,
    chest: bool,
    fill_seed: i32,
}

#[derive(Clone, Debug)]
pub(in crate::worldgen) struct NetherFortressLayout {
    pub(in crate::worldgen) pieces: Vec<NetherPiece>,
    pub(in crate::worldgen) bounds: Box3,
}

// kind, chance weight, maximum instances (0 = unlimited), may repeat.
const POOL: [(NetherPieceKind, i32, u8, bool); 13] = [
    (Straight, 30, 0, true),
    (Crossing3, 10, 4, false),
    (Crossing, 10, 4, false),
    (Stairs, 10, 3, false),
    (Throne, 5, 2, false),
    (Entrance, 5, 1, false),
    (Corridor5, 25, 0, true),
    (Crossing2, 15, 5, false),
    (Corridor2, 5, 10, false),
    (Corridor, 5, 10, false),
    (Corridor3, 10, 3, true),
    (Corridor4, 7, 2, false),
    (NetherStalkRoom, 5, 2, false),
];

struct Builder {
    pieces: Vec<NetherPiece>,
    pending: Vec<usize>,
    counts: [u8; POOL.len()],
    last: Option<usize>,
    rng: WorldGenRng,
}

impl Builder {
    fn make(&mut self, kind: NetherPieceKind, exit: Exit, depth: i32) -> Option<NetherPiece> {
        let (offset, size) = match kind {
            Straight => ([-1, -3, 0], [5, 10, 19]),
            Crossing3 => ([-8, -3, 0], [19, 10, 19]),
            Crossing => ([-2, 0, 0], [7, 9, 7]),
            Stairs => ([-2, 0, 0], [7, 11, 7]),
            Throne => ([-2, 0, 0], [7, 8, 9]),
            Entrance | NetherStalkRoom => ([-5, -3, 0], [13, 14, 13]),
            Corridor | Corridor2 | Corridor5 | Crossing2 => ([-1, 0, 0], [5, 7, 5]),
            Corridor3 => ([-1, -7, 0], [5, 14, 10]),
            Corridor4 => ([-3, 0, 0], [9, 7, 9]),
            End => ([-1, -3, 0], [5, 10, 8]),
            Start => unreachable!(),
        };
        let bounds = exit.bounds(offset, size);
        if bounds.y0 <= 10 || self.pieces.iter().any(|p| intersects(p.bounds, bounds)) {
            return None;
        }
        let chest = matches!(kind, Corridor | Corridor2) && self.rng.next_int(3) == 0;
        let fill_seed = if kind == End { self.rng.next_i32() } else { 0 };
        Some(NetherPiece {
            kind,
            dir: exit.dir,
            depth,
            bounds,
            chest,
            fill_seed,
        })
    }

    fn select(&mut self, exit: Exit, depth: i32, indoor: bool) -> Option<NetherPiece> {
        let pool = if indoor { 6..POOL.len() } else { 0..6 };
        let mut total = 0;
        let mut limited = false;
        for i in pool.clone() {
            let (_, weight, limit, _) = POOL[i];
            if limit == 0 || self.counts[i] < limit {
                total += weight;
                limited |= limit != 0;
            }
        }
        if limited && depth <= 30 {
            for _ in 0..5 {
                let mut draw = self.rng.next_int(total);
                for i in pool.clone() {
                    let (kind, weight, limit, repeat) = POOL[i];
                    if limit != 0 && self.counts[i] >= limit {
                        continue;
                    }
                    draw -= weight;
                    if draw >= 0 {
                        continue;
                    }
                    if self.last == Some(i) && !repeat {
                        break;
                    }
                    if let Some(piece) = self.make(kind, exit, depth) {
                        if limit != 0 {
                            self.counts[i] += 1;
                        }
                        self.last = Some(i);
                        return Some(piece);
                    }
                }
            }
        }
        self.make(End, exit, depth)
    }

    fn add(&mut self, exit: Exit, depth: i32, indoor: bool) {
        let start = self.pieces[0].bounds;
        if (exit.x - start.x0).abs() > 112 || (exit.z - start.z0).abs() > 112 {
            // The out-of-range factory still consumes an end seed on success,
            // but its return value is not added to the component list.
            self.make(End, exit, depth);
        } else if let Some(piece) = self.select(exit, depth + 1, indoor) {
            self.pending.push(self.pieces.len());
            self.pieces.push(piece);
        }
    }

    fn expand(&mut self, index: usize) {
        let p = self.pieces[index];
        let normal = |cross, up| Exit::normal(p.bounds, p.dir, cross, up);
        let side = |positive, up, along| Exit::side(p.bounds, p.dir, positive, up, along);
        let d = p.depth;
        match p.kind {
            Start | Crossing3 | Crossing | Crossing2 => {
                let (off, up, indoor) = match p.kind {
                    Crossing => (2, 0, false),
                    Crossing2 => (1, 0, true),
                    _ => (8, 3, false),
                };
                self.add(normal(off, up), d, indoor);
                self.add(side(false, up, off), d, indoor);
                self.add(side(true, up, off), d, indoor);
            }
            Straight => self.add(normal(1, 3), d, false),
            Stairs => self.add(side(true, 6, 2), d, false),
            Entrance | NetherStalkRoom => {
                self.add(normal(5, 3), d, true);
                if p.kind == NetherStalkRoom {
                    self.add(normal(5, 11), d, true);
                }
            }
            Corridor | Corridor2 => self.add(side(p.kind == Corridor2, 0, 1), d, true),
            Corridor3 | Corridor5 => self.add(normal(1, 0), d, true),
            Corridor4 => {
                let along = if matches!(p.dir, 0 | 3) { 5 } else { 1 };
                for positive in [false, true] {
                    let indoor = self.rng.next_int(8) > 0;
                    self.add(side(positive, 0, along), d, indoor);
                }
            }
            Throne | End => {}
        }
    }
}

impl NetherFortressLayout {
    fn build(mut rng: WorldGenRng, cx: i32, cz: i32) -> Self {
        let (x, z) = (cx * 16 + 2, cz * 16 + 2);
        let start = NetherPiece {
            kind: Start,
            dir: rng.next_int(4) as u8,
            depth: 0,
            bounds: Box3::new(x, 64, z, x + 18, 73, z + 18),
            chest: false,
            fill_seed: 0,
        };
        let mut builder = Builder {
            pieces: vec![start],
            pending: Vec::new(),
            counts: [0; POOL.len()],
            last: None,
            rng,
        };
        builder.expand(0);
        while !builder.pending.is_empty() {
            let slot = builder.rng.next_int(builder.pending.len() as i32) as usize;
            let index = builder.pending.remove(slot);
            builder.expand(index);
        }
        let mut bounds = builder
            .pieces
            .iter()
            .fold(start.bounds, |b, p| b.union(&p.bounds));
        let span = 23 - (bounds.y1 - bounds.y0 + 1);
        let dy =
            48 + if span > 1 {
                builder.rng.next_int(span)
            } else {
                0
            } - bounds.y0;
        translate_y(&mut bounds, dy);
        for p in &mut builder.pieces {
            translate_y(&mut p.bounds, dy);
        }
        Self {
            pieces: builder.pieces,
            bounds,
        }
    }

    fn anchor(&self) -> [i32; 3] {
        let b = self.pieces[0].bounds;
        [b.x0 + 9, b.y0 + 4, b.z0 + 9]
    }

    pub(in crate::worldgen) fn draw(&self, p: &mut Placement<'_>) {
        for &piece in &self.pieces {
            if p.begin(piece.bounds, piece.dir) {
                piece.draw(p);
            }
        }
    }
}

impl NetherGenerator {
    fn fortress_candidate(&self, rx: i32, rz: i32) -> Option<(i32, i32, WorldGenRng)> {
        let mut rng = WorldGenRng::new(i64::from(rx ^ (rz << 4)) ^ self.seed);
        rng.next_i32();
        if rng.next_int(3) != 0 {
            return None;
        }
        let cx = (rx << 4) + 4 + rng.next_int(8);
        let cz = (rz << 4) + 4 + rng.next_int(8);
        Some((cx, cz, rng))
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn fortress_layout(
        &self,
        cx: i32,
        cz: i32,
    ) -> Option<NetherFortressLayout> {
        let (sx, sz, rng) = self.fortress_candidate(cx >> 4, cz >> 4)?;
        ((sx, sz) == (cx, cz)).then(|| NetherFortressLayout::build(rng, cx, cz))
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn nether_fortress_in_cell(
        &self,
        rx: i32,
        rz: i32,
    ) -> Option<[i32; 3]> {
        let (x, z, rng) = self.fortress_candidate(rx, rz)?;
        Some(NetherFortressLayout::build(rng, x, z).anchor())
    }

    fn nearby_fortresses(&self, cx: i32, cz: i32) -> impl Iterator<Item = NetherFortressLayout> {
        let (rx, rz) = (cx >> 4, cz >> 4);
        (rx - 1..=rx + 1).flat_map(move |x| {
            (rz - 1..=rz + 1).filter_map(move |z| {
                let (sx, sz, rng) = self.fortress_candidate(x, z)?;
                if (cx - sx).abs() > 9 || (cz - sz).abs() > 9 {
                    return None;
                }
                let layout = NetherFortressLayout::build(rng, sx, sz);
                layout.bounds.overlaps_chunk(cx, cz).then_some(layout)
            })
        })
    }

    pub fn nether_fortress_origin(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        self.nearby_fortresses(cx, cz)
            .map(|layout| layout.anchor())
            .min_by_key(|&[x, _, z]| ((x >> 4) - cx).abs() + ((z >> 4) - cz).abs())
    }

    pub fn is_in_nether_fortress(&self, x: i32, y: i32, z: i32) -> bool {
        self.nearby_fortresses(x >> 4, z >> 4)
            .any(|layout| layout.pieces.iter().any(|p| p.bounds.contains(x, y, z)))
    }

    pub fn nether_fortress_chest_loot(
        &self,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<Vec<crate::loot_tables::LootItem>> {
        let (cx, cz) = (x >> 4, z >> 4);
        let mut raw = self.generate_raw_chunk(cx, cz);
        self.generate_nether_bridges(cx, cz, &mut raw)
            .into_iter()
            .find(|c| c.position == [x, y, z])
            .map(|c| c.items)
    }

    pub(super) fn generate_nether_bridges(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
    ) -> Vec<crate::worldgen::overworld_structures::StructureInventory> {
        let mut generated = Vec::new();
        let mut rngs = MapSeed::new(self.seed).windows(cx, cz);
        for layout in self.nearby_fortresses(cx, cz) {
            generated.extend(Placement::render(
                &mut rngs,
                chunk,
                layout.bounds,
                &mut |x, z| self.generate_raw_chunk(x, z),
                |p| layout.draw(p),
            ));
        }
        generated
    }
}
