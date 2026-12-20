//! MapGenStronghold.Start and StructureStrongholdPieces. Selector state is
//! local to a single attempt so parallel chunk generation cannot leak weights.
use super::geometry::{Exit, MapSeed, height_offset, intersects, translate_y, world_pos};
use super::{Box3, OverworldGenerator, WorldGenRng};
use crate::loot_tables::LootTableKind;
use StrongholdPieceKind::*;

#[cfg(test)]
mod parity;
mod rooms;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::worldgen) enum StrongholdPieceKind {
    Start,
    SpiralStairs,
    StraightCorridor,
    LeftTurn,
    StairsDown,
    RoomCrossing,
    Crossing,
    ChestCorridor,
    Prison,
    Library,
    EndPortalRoom,
    ShortCorridor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Door {
    Opening,
    Wood,
    Grates,
    Iron,
}

#[derive(Debug, Clone, Copy)]
pub(in crate::worldgen) struct StrongholdPiece {
    pub(in crate::worldgen) kind: StrongholdPieceKind,
    pub(in crate::worldgen) dir: u8,
    depth: i32,
    door: Door,
    variant: u8,
    pub(in crate::worldgen) bounds: Box3,
}

impl StrongholdPiece {
    pub(in crate::worldgen) fn world(&self, u: i32, v: i32, w: i32) -> [i32; 3] {
        world_pos(self.bounds, self.dir, u, v, w)
    }

    fn tall(&self) -> bool {
        self.bounds.y1 - self.bounds.y0 >= 6
    }
}

#[derive(Debug, Clone)]
pub(in crate::worldgen) struct StrongholdLayout {
    pub(in crate::worldgen) pieces: Vec<StrongholdPiece>,
    pub(in crate::worldgen) portal_center: [i32; 3],
    pub(in crate::worldgen) chests: Vec<([i32; 3], LootTableKind)>,
    pub(in crate::worldgen) bounds: Box3,
}

// kind, selection weight, limit (0 = unlimited), minimum depth.
// RightTurn inherits the *static* LeftTurn factory in 1.8.9, yielding
// LeftTurn instances. The two weights remain distinct for the repeat check.
const POOL: [(StrongholdPieceKind, i32, u8, i32); 11] = [
    (StraightCorridor, 40, 0, 0),
    (Prison, 5, 5, 0),
    (LeftTurn, 20, 0, 0),
    (LeftTurn, 20, 0, 0),
    (RoomCrossing, 10, 6, 0),
    (StairsDown, 5, 5, 0),
    (SpiralStairs, 5, 5, 0),
    (Crossing, 5, 4, 0),
    (ChestCorridor, 5, 4, 0),
    (Library, 10, 2, 5),
    (EndPortalRoom, 20, 1, 6),
];

struct Builder<'a> {
    rng: &'a mut WorldGenRng,
    pieces: Vec<StrongholdPiece>,
    pending: Vec<usize>,
    counts: [u8; POOL.len()],
    last: Option<usize>,
}

impl Builder<'_> {
    fn make(
        &mut self,
        kind: StrongholdPieceKind,
        exit: Exit,
        depth: i32,
    ) -> Option<StrongholdPiece> {
        let (offset, size) = match kind {
            StraightCorridor | ChestCorridor => ([-1, -1, 0], [5, 5, 7]),
            Prison => ([-1, -1, 0], [9, 5, 11]),
            LeftTurn => ([-1, -1, 0], [5, 5, 5]),
            RoomCrossing => ([-4, -1, 0], [11, 7, 11]),
            StairsDown => ([-1, -7, 0], [5, 11, 8]),
            SpiralStairs => ([-1, -7, 0], [5, 11, 5]),
            Crossing => ([-4, -3, 0], [10, 9, 11]),
            Library => ([-4, -1, 0], [14, 11, 15]),
            EndPortalRoom => ([-4, -1, 0], [11, 8, 16]),
            Start | ShortCorridor => unreachable!(),
        };
        let fits = |b: Box3| b.y0 > 10 && self.pieces.iter().all(|p| !intersects(p.bounds, b));
        let mut bounds = exit.bounds(offset, size);
        if !fits(bounds) {
            if kind != Library {
                return None;
            }
            bounds.y1 = bounds.y0 + 5;
            if !fits(bounds) {
                return None;
            }
        }
        let door = if kind == EndPortalRoom {
            Door::Opening
        } else {
            match self.rng.next_int(5) {
                2 => Door::Wood,
                3 => Door::Grates,
                4 => Door::Iron,
                _ => Door::Opening,
            }
        };
        let variant = match kind {
            StraightCorridor => {
                u8::from(self.rng.next_int(2) == 0) | (u8::from(self.rng.next_int(2) == 0) << 1)
            }
            RoomCrossing => self.rng.next_int(5) as u8,
            Crossing => {
                u8::from(self.rng.next_bool())
                    | (u8::from(self.rng.next_bool()) << 1)
                    | (u8::from(self.rng.next_bool()) << 2)
                    | (u8::from(self.rng.next_int(3) > 0) << 3)
            }
            _ => 0,
        };
        Some(StrongholdPiece {
            kind,
            dir: exit.dir,
            depth,
            door,
            variant,
            bounds,
        })
    }

    fn select(&mut self, exit: Exit, depth: i32) -> Option<StrongholdPiece> {
        if depth == 1 {
            // The start staircase forces a five-way crossing without spending its limit.
            return self.make(Crossing, exit, depth);
        }
        let mut total = 0;
        let mut limited = false;
        for (i, &(_, weight, limit, _)) in POOL.iter().enumerate() {
            if limit == 0 || self.counts[i] < limit {
                total += weight;
                limited |= limit != 0;
            }
        }
        if !limited {
            return None;
        }
        for _ in 0..5 {
            let mut draw = self.rng.next_int(total);
            for (i, &(kind, weight, limit, min_depth)) in POOL.iter().enumerate() {
                if limit != 0 && self.counts[i] >= limit {
                    continue;
                }
                draw -= weight;
                if draw >= 0 {
                    continue;
                }
                if depth < min_depth || self.last == Some(i) {
                    break;
                }
                // Failed geometry falls through to the next weight, without rerolling.
                if let Some(piece) = self.make(kind, exit, depth) {
                    if limit != 0 {
                        self.counts[i] += 1;
                    }
                    self.last = Some(i);
                    return Some(piece);
                }
            }
        }
        // Corridor.func_175869_a checks the first collision, including a
        // zero-length probe. It may terminate in an existing boundary wall.
        let corridor = |len| exit.bounds([-1, -1, 0], [5, 5, len]);
        let probe = corridor(4);
        let hit = self
            .pieces
            .iter()
            .find(|p| intersects(p.bounds, probe))?
            .bounds;
        if hit.y0 != probe.y0 || probe.y0 <= 1 {
            return None;
        }
        let len = (1..=3)
            .rev()
            .find(|len| !intersects(hit, corridor(*len - 1)))?;
        Some(StrongholdPiece {
            kind: ShortCorridor,
            dir: exit.dir,
            depth,
            door: Door::Opening,
            variant: 0,
            bounds: corridor(len),
        })
    }

    fn add(&mut self, exit: Exit, depth: i32) {
        let origin = self.pieces[0].bounds;
        if depth > 50 || (exit.x - origin.x0).abs() > 112 || (exit.z - origin.z0).abs() > 112 {
            return;
        }
        if let Some(piece) = self.select(exit, depth + 1) {
            self.pending.push(self.pieces.len());
            self.pieces.push(piece);
        }
    }

    fn expand(&mut self, index: usize) {
        let p = self.pieces[index];
        let normal = |u| Exit::normal(p.bounds, p.dir, u, 1);
        let side = |positive, up, along| Exit::side(p.bounds, p.dir, positive, up, along);
        match p.kind {
            Start | SpiralStairs | StairsDown | Prison | ChestCorridor => {
                self.add(normal(1), p.depth)
            }
            StraightCorridor => {
                self.add(normal(1), p.depth);
                if p.variant & 1 != 0 {
                    self.add(side(false, 1, 2), p.depth);
                }
                if p.variant & 2 != 0 {
                    self.add(side(true, 1, 2), p.depth);
                }
            }
            LeftTurn => self.add(side(p.dir >= 2, 1, 1), p.depth),
            RoomCrossing => {
                self.add(normal(4), p.depth);
                self.add(side(false, 1, 4), p.depth);
                self.add(side(true, 1, 4), p.depth);
            }
            Crossing => {
                let low = if matches!(p.dir, 0 | 3) { 5 } else { 3 };
                self.add(normal(5), p.depth);
                if p.variant & 1 != 0 {
                    self.add(side(false, low, 1), p.depth);
                }
                if p.variant & 2 != 0 {
                    self.add(side(false, 8 - low, 7), p.depth);
                }
                if p.variant & 4 != 0 {
                    self.add(side(true, low, 1), p.depth);
                }
                if p.variant & 8 != 0 {
                    self.add(side(true, 8 - low, 7), p.depth);
                }
            }
            EndPortalRoom | Library | ShortCorridor => {}
        }
    }

    fn attempt(rng: &mut WorldGenRng, x: i32, z: i32, sea: i32) -> Option<StrongholdLayout> {
        let first = StrongholdPiece {
            kind: Start,
            dir: rng.next_int(4) as u8,
            depth: 0,
            door: Door::Opening,
            variant: 0,
            bounds: Box3::new(x, 64, z, x + 4, 74, z + 4),
        };
        let mut builder = Builder {
            rng,
            pieces: vec![first],
            pending: Vec::new(),
            counts: [0; POOL.len()],
            last: None,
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
            .fold(first.bounds, |b, p| b.union(&p.bounds));
        // Even a failed attempt consumes markAvailableHeight's draw.
        let dy = height_offset(bounds, builder.rng, sea);
        translate_y(&mut bounds, dy);
        let mut portal = None;
        let mut chests = Vec::new();
        for p in &mut builder.pieces {
            translate_y(&mut p.bounds, dy);
            match p.kind {
                EndPortalRoom => portal = Some(p.world(5, 3, 10)),
                Library => {
                    chests.push((p.world(3, 3, 5), LootTableKind::StrongholdLibrary));
                    if p.tall() {
                        chests.push((p.world(12, 8, 1), LootTableKind::StrongholdLibrary));
                    }
                }
                ChestCorridor => chests.push((p.world(3, 2, 3), LootTableKind::StrongholdCorridor)),
                RoomCrossing if p.variant == 2 => {
                    chests.push((p.world(3, 4, 8), LootTableKind::StrongholdCrossing))
                }
                _ => {}
            }
        }
        Some(StrongholdLayout {
            pieces: builder.pieces,
            bounds,
            portal_center: portal?,
            chests,
        })
    }
}

impl OverworldGenerator {
    /// Y of the initial spiral staircase floor after markAvailableHeight.
    pub fn stronghold_base_y_for(&self, index: usize) -> i32 {
        self.build_stronghold_layout(index).pieces[0].bounds.y0
    }

    /// Controls generation in provideChunk and recreateStructures. Java's
    /// direct stronghold lookup still runs recursiveGenerate at the query.
    pub fn stronghold_generation_enabled(&self) -> bool {
        self.map_features && self.settings.use_strongholds
    }

    /// Stairs2.getBoundingBoxCenter delegates to the portal room in a fresh
    /// start. StructureBoundingBox.getCenter counts both ends of each axis.
    pub fn stronghold_eye_target(&self, index: usize) -> [i32; 3] {
        let layout = self.build_stronghold_layout(index);
        let b = layout
            .pieces
            .iter()
            .find(|p| p.kind == EndPortalRoom)
            .expect("MapGenStronghold always retries until a portal room exists")
            .bounds;
        [
            b.x0 + (b.x1 - b.x0 + 1) / 2,
            b.y0 + (b.y1 - b.y0 + 1) / 2,
            b.z0 + (b.z1 - b.z0 + 1) / 2,
        ]
    }

    /// The frame plane at local (5,3,10), two blocks above the lava.
    pub fn stronghold_portal_room_origin(&self, index: usize) -> [i32; 3] {
        self.build_stronghold_layout(index).portal_center
    }

    pub fn stronghold_chests(&self, index: usize) -> Vec<([i32; 3], LootTableKind)> {
        self.build_stronghold_layout(index).chests
    }

    pub(in crate::worldgen) fn build_stronghold_layout(&self, index: usize) -> StrongholdLayout {
        let (x, z) = self.strongholds[index % 3];
        let mut rng = MapSeed::new(self.seed).start(x >> 4, z >> 4);
        loop {
            if let Some(layout) =
                Builder::attempt(&mut rng, x - 6, z - 6, self.settings.sea_level as i32)
            {
                return layout;
            }
        }
    }
}
