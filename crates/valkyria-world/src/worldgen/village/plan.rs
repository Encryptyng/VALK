//! Horizontal village planning. Keep the two random streams distinct:
//! World.setRandomSeed chooses a chunk, MapGenBase.generate seeds the start.
//! Road and building boxes all intersect Y=74, so their XZ projections suffice.
use super::{OverworldGenerator, WorldGenRng, biomes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VillagePieceKind {
    Start,
    Path,
    Torch,
    House4Garden,
    Church,
    House1,
    WoodHut,
    Hall,
    Field1,
    Field2,
    House2,
    House3,
}
use VillagePieceKind::*;

#[derive(Debug, Clone, Copy)]
pub struct VillagePiece {
    pub kind: VillagePieceKind,
    pub x0: i32,
    pub z0: i32,
    pub x1: i32,
    pub z1: i32,
    /// EnumFacing horizontal index (south, west, north, east).
    pub facing: u8,
    pub depth: i32,
    pub terrace: bool,
    pub tall: bool,
    pub table: u8,
    pub crops: [u16; 4],
}

impl VillagePiece {
    fn new(kind: VillagePieceKind, x: i32, z: i32, facing: u8, depth: i32, path_len: i32) -> Self {
        let (w, h) = match kind {
            Start => (6, 6),
            Path => (3, path_len),
            Torch => (3, 2),
            House4Garden => (5, 5),
            Church => (5, 9),
            House1 => (9, 6),
            WoodHut => (4, 5),
            Hall => (9, 11),
            Field1 => (13, 9),
            Field2 => (7, 9),
            House2 => (10, 7),
            House3 => (9, 12),
        };
        // StructureBoundingBox.getComponentToAddBoundingBox. The well has
        // a fixed box independent of its randomly selected orientation.
        let (x0, z0, x1, z1) = match if kind == Start { 0 } else { facing } {
            0 => (x, z, x + w - 1, z + h - 1),
            1 => (x - h + 1, z, x, z + w - 1),
            2 => (x, z - h + 1, x + w - 1, z),
            _ => (x, z, x + h - 1, z + w - 1),
        };
        Self {
            kind,
            x0,
            z0,
            x1,
            z1,
            facing,
            depth,
            terrace: false,
            tall: false,
            table: 0,
            crops: [0; 4],
        }
    }
    fn length(self) -> i32 {
        (self.x1 - self.x0).max(self.z1 - self.z0) + 1
    }
    pub(super) fn overlaps(self, x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
        self.x0 <= x1 && self.x1 >= x0 && self.z0 <= z1 && self.z1 >= z0
    }
    fn choose_variant(&mut self, r: &mut WorldGenRng) {
        match self.kind {
            House4Garden => self.terrace = r.next_bool(),
            WoodHut => {
                self.tall = r.next_bool();
                self.table = r.next_int(3) as u8;
            }
            Field1 | Field2 => {
                let n = if self.kind == Field1 { 4 } else { 2 };
                for crop in &mut self.crops[..n] {
                    *crop = match r.next_int(5) {
                        0 => 141,
                        1 => 142,
                        _ => 59,
                    };
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
pub struct VillagePlan {
    pub start_chunk: [i32; 2],
    pub desert: bool,
    pub pieces: Vec<VillagePiece>,
}

impl VillagePlan {
    pub fn sizeable(&self) -> bool {
        self.pieces
            .iter()
            .filter(|p| p.kind != Path)
            .take(3)
            .count()
            == 3
    }
}

struct Weight {
    kind: VillagePieceKind,
    weight: i32,
    left: i32,
}

struct Builder {
    pieces: Vec<VillagePiece>,
    paths: Vec<usize>,
    weights: Vec<Weight>,
    previous: Option<VillagePieceKind>,
    random: WorldGenRng,
    // Prefix sums on the generation grid make each viability check O(1).
    bad: Vec<u16>,
    origin: [i32; 2],
}
const SIDE: usize = 80;
fn allowed(id: u8) -> bool {
    matches!(id, biomes::PLAINS | biomes::DESERT | biomes::SAVANNA)
}

impl OverworldGenerator {
    /// MapGenVillage checks the generation layer at 1:4, not the zoomed
    /// grass colour biome. A valid candidate can still fail isSizeableStructure.
    pub fn village_plan(&self, gx: i32, gz: i32) -> Option<VillagePlan> {
        let (cx, cz) = self.village_candidate_chunk(gx, gz);
        let x = cx * 16 + 2;
        let z = cz * 16 + 2;
        let mut sample = [0u8; 1];
        self.biome_layers
            .fill_biomes_for_generation(cx * 4 + 2, cz * 4 + 2, 1, 1, &mut sample);
        if !allowed(sample[0]) {
            return None;
        }
        let desert = matches!(
            self.select_biome(x, z),
            biomes::DESERT | biomes::DESERT_HILLS
        );
        let origin = [(x >> 2) - 40, (z >> 2) - 40];
        let biomes = self
            .biome_layers
            .get_biomes_for_generation(origin[0], origin[1], SIDE, SIDE);
        let mut bad = vec![0u16; (SIDE + 1) * (SIDE + 1)];
        for j in 0..SIDE {
            let mut row = 0;
            for i in 0..SIDE {
                row += u16::from(!allowed(biomes[j * SIDE + i]));
                bad[(j + 1) * (SIDE + 1) + i + 1] = bad[j * (SIDE + 1) + i + 1] + row;
            }
        }
        let mut random = WorldGenRng::new(self.seed);
        let mx = random.next_long();
        let mz = random.next_long();
        random.set_seed((cx as i64).wrapping_mul(mx) ^ (cz as i64).wrapping_mul(mz) ^ self.seed);
        random.next_i32(); // MapGenStructure.recursiveGenerate
        // StructureVillagePieces.getStructureVillageWeightedPieceList (size 0).
        let mut weights = Vec::with_capacity(9);
        for (kind, weight, min, max) in [
            (House4Garden, 4, 2, 4),
            (Church, 20, 0, 1),
            (House1, 20, 0, 2),
            (WoodHut, 3, 2, 5),
            (Hall, 15, 0, 2),
            (Field1, 3, 1, 4),
            (Field2, 3, 2, 4),
            (House2, 15, 0, 1),
            (House3, 8, 0, 3),
        ] {
            let left = min + random.next_int(max - min + 1);
            if left > 0 {
                weights.push(Weight { kind, weight, left });
            }
        }
        let well = VillagePiece::new(Start, x, z, [2, 3, 0, 1][random.next_int(4) as usize], 0, 0);
        let mut b = Builder {
            pieces: vec![well],
            paths: Vec::new(),
            weights,
            previous: None,
            random,
            bad,
            origin,
        };
        b.path(x - 1, z + 1, 1, 0);
        b.path(x + 6, z + 1, 3, 0);
        b.path(x + 1, z - 1, 2, 0);
        b.path(x + 1, z + 6, 0, 0);
        while !b.paths.is_empty() {
            // ArrayList.remove(index) shifts the rest; swap_remove changes future rolls.
            let i = b.random.next_int(b.paths.len() as i32) as usize;
            let index = b.paths.remove(i);
            b.extend(b.pieces[index]);
        }
        // All non-road components inherit StructureComponent.buildComponent's no-op.
        Some(VillagePlan {
            start_chunk: [cx, cz],
            desert,
            pieces: b.pieces,
        })
    }

    /// Placement candidate before the biome and minimum building checks.
    pub fn village_candidate_chunk(&self, gx: i32, gz: i32) -> (i32, i32) {
        let (x, z) = Self::village_candidate_xz_for_seed(self.seed, gx, gz);
        (x >> 4, z >> 4)
    }
}

impl Builder {
    fn viable(&self, piece: VillagePiece) -> bool {
        // WorldChunkManager.areBiomesViable. Java centre division truncates
        // toward zero, while the subsequent shift must floor negatives.
        let x = (piece.x0 + piece.x1) / 2;
        let z = (piece.z0 + piece.z1) / 2;
        let r = (piece.length() - 1) / 2 + 4;
        let x0 = (((x - r) >> 2) - self.origin[0]) as usize;
        let x1 = (((x + r) >> 2) - self.origin[0] + 1) as usize;
        let z0 = (((z - r) >> 2) - self.origin[1]) as usize;
        let z1 = (((z + r) >> 2) - self.origin[1] + 1) as usize;
        let at = |x: usize, z: usize| self.bad[z * (SIDE + 1) + x];
        at(x0, z0) + at(x1, z1) == at(x1, z0) + at(x0, z1)
    }
    fn free(&self, p: VillagePiece) -> bool {
        !self
            .pieces
            .iter()
            .any(|q| q.overlaps(p.x0, p.z0, p.x1, p.z1))
    }
    fn inside(&self, x: i32, z: i32) -> bool {
        let start = self.pieces[0];
        x.abs_diff(start.x0) <= 112 && z.abs_diff(start.z0) <= 112
    }
    fn path(&mut self, x: i32, z: i32, facing: u8, depth: i32) {
        if depth > 3 || !self.inside(x, z) {
            return;
        }
        let mut length = (self.random.next_int(3) + 3) * 7;
        while length >= 7 {
            let p = VillagePiece::new(Path, x, z, facing, depth, length);
            if self.free(p) {
                if self.viable(p) {
                    self.paths.push(self.pieces.len());
                    self.pieces.push(p);
                }
                return;
            }
            length -= 7;
        }
    }
    fn roll(&mut self, x: i32, z: i32, facing: u8, depth: i32) -> Option<VillagePiece> {
        let total = self.weights.iter().map(|w| w.weight).sum();
        if total <= 0 {
            return None;
        }
        for _ in 0..5 {
            let mut ticket = self.random.next_int(total);
            for i in 0..self.weights.len() {
                let w = &self.weights[i];
                ticket -= w.weight;
                if ticket >= 0 {
                    continue;
                }
                if self.previous == Some(w.kind) && self.weights.len() > 1 {
                    break;
                }
                let mut piece = VillagePiece::new(w.kind, x, z, facing, depth, 0);
                if !self.free(piece) {
                    continue;
                }
                piece.choose_variant(&mut self.random);
                self.previous = Some(piece.kind);
                self.weights[i].left -= 1;
                if self.weights[i].left == 0 {
                    self.weights.remove(i);
                }
                return Some(piece);
            }
        }
        let lamp = VillagePiece::new(Torch, x, z, facing, depth, 0);
        self.free(lamp).then_some(lamp)
    }
    fn extend(&mut self, path: VillagePiece) {
        let mut attached = false;
        for side in 0..2 {
            let mut step = self.random.next_int(5);
            while step < path.length() - 8 {
                let (x, z, facing) = match (path.facing & 1, side) {
                    (0, 0) => (path.x0 - 1, path.z0 + step, 1),
                    (0, 1) => (path.x1 + 1, path.z0 + step, 3),
                    (1, 0) => (path.x0 + step, path.z0 - 1, 2),
                    _ => (path.x0 + step, path.z1 + 1, 0),
                };
                // The weighted budget and variant draws are consumed even
                // when the later biome check rejects the candidate.
                if self.inside(x, z)
                    && path.depth <= 50
                    && let Some(piece) = self.roll(x, z, facing, path.depth + 1)
                    && self.viable(piece)
                {
                    self.pieces.push(piece);
                    step += piece.length();
                    attached = true;
                }
                step += 2 + self.random.next_int(5);
            }
        }
        if !attached {
            return;
        }
        for side in 0..2 {
            if self.random.next_int(3) == 0 {
                continue;
            }
            if path.facing & 1 == 0 {
                let z = if path.facing == 2 {
                    path.z0
                } else {
                    path.z1 - 2
                };
                if side == 0 {
                    self.path(path.x0 - 1, z, 1, path.depth);
                } else {
                    self.path(path.x1 + 1, z, 3, path.depth);
                }
            } else {
                let x = if path.facing == 1 {
                    path.x0
                } else {
                    path.x1 - 2
                };
                if side == 0 {
                    self.path(x, path.z0 - 1, 2, path.depth);
                } else {
                    self.path(x, path.z1 + 1, 0, path.depth);
                }
            }
        }
    }
}
