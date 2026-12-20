//! 1.8.9 StructureBoundingBox and StructureComponent primitives.
//! Horizontal directions follow Plane.HORIZONTAL.facings() (N,E,S,W). The
//! indices in structure NBT and End Portal frames instead start at South.
use super::{Box3, WorldGenRng};

/// MapGenBase.generate seeds each candidate independently, including negative
/// chunks. MapGenStructure.recursiveGenerate consumes one int before canSpawn.
#[derive(Clone, Copy)]
pub(in crate::worldgen) struct MapSeed {
    seed: i64,
    mx: i64,
    mz: i64,
}

impl MapSeed {
    pub(in crate::worldgen) fn new(seed: i64) -> Self {
        let mut rng = WorldGenRng::new(seed);
        Self {
            seed,
            mx: rng.next_long(),
            mz: rng.next_long(),
        }
    }

    pub(in crate::worldgen) fn at(self, x: i32, z: i32) -> WorldGenRng {
        WorldGenRng::new(
            self.mx.wrapping_mul(x as i64) ^ self.mz.wrapping_mul(z as i64) ^ self.seed,
        )
    }

    pub(in crate::worldgen) fn start(self, x: i32, z: i32) -> WorldGenRng {
        let mut rng = self.at(x, z);
        rng.next_i32();
        rng
    }

    pub(in crate::worldgen) fn windows(self, cx: i32, cz: i32) -> [WorldGenRng; 4] {
        std::array::from_fn(|i| self.population(cx - 1 + (i as i32 & 1), cz - 1 + (i as i32 >> 1)))
    }

    pub(in crate::worldgen) fn population(self, x: i32, z: i32) -> WorldGenRng {
        let mx = self.mx / 2 * 2 + 1;
        let mz = self.mz / 2 * 2 + 1;
        WorldGenRng::new(
            mx.wrapping_mul(x as i64)
                .wrapping_add(mz.wrapping_mul(z as i64))
                ^ self.seed,
        )
    }
}

pub(in crate::worldgen) fn world_pos(b: Box3, dir: u8, u: i32, v: i32, w: i32) -> [i32; 3] {
    match dir {
        0 => [b.x0 + u, b.y0 + v, b.z1 - w],
        1 => [b.x0 + w, b.y0 + v, b.z0 + u],
        2 => [b.x0 + u, b.y0 + v, b.z0 + w],
        3 => [b.x1 - w, b.y0 + v, b.z0 + u],
        _ => [u, v, w], // null coordBaseMode (mineshaft rooms and crossings)
    }
}

pub(in crate::worldgen) fn intersects(a: Box3, b: Box3) -> bool {
    a.x0 <= b.x1 && a.x1 >= b.x0 && a.z0 <= b.z1 && a.z1 >= b.z0 && a.y0 <= b.y1 && a.y1 >= b.y0
}

pub(in crate::worldgen) fn translate_y(b: &mut Box3, dy: i32) {
    b.y0 += dy;
    b.y1 += dy;
}

/// StructureStart.markAvailableHeight(world, rand, 10).
pub(super) fn height_offset(b: Box3, rng: &mut WorldGenRng, sea: i32) -> i32 {
    let mut top = b.y1 - b.y0 + 2;
    if top < sea - 10 {
        top += rng.next_int(sea - 10 - top);
    }
    top - b.y1
}

#[derive(Clone, Copy)]
pub(in crate::worldgen) struct Exit {
    pub(in crate::worldgen) x: i32,
    pub(in crate::worldgen) y: i32,
    pub(in crate::worldgen) z: i32,
    pub(in crate::worldgen) dir: u8,
}

impl Exit {
    pub(in crate::worldgen) fn normal(b: Box3, dir: u8, cross: i32, up: i32) -> Self {
        let (x, z) = match dir {
            0 => (b.x0 + cross, b.z0 - 1),
            1 => (b.x1 + 1, b.z0 + cross),
            2 => (b.x0 + cross, b.z1 + 1),
            _ => (b.x0 - 1, b.z0 + cross),
        };
        Self {
            x,
            y: b.y0 + up,
            z,
            dir,
        }
    }

    pub(in crate::worldgen) fn side(b: Box3, dir: u8, positive: bool, up: i32, along: i32) -> Self {
        let side = match (dir & 1, positive) {
            (0, false) => 3,
            (0, true) => 1,
            (_, false) => 0,
            (_, true) => 2,
        };
        Self::normal(b, side, along, up)
    }

    /// getComponentToAddBoundingBox for the local template offset and size.
    pub(in crate::worldgen) fn bounds(
        self,
        [du, dv, dw]: [i32; 3],
        [width, height, len]: [i32; 3],
    ) -> Box3 {
        let Self { x, y, z, dir } = self;
        let (x0, z0, x1, z1) = match dir {
            0 => (x + du, z + dw - len + 1, x + du + width - 1, z + dw),
            1 => (x + dw, z + du, x + dw + len - 1, z + du + width - 1),
            2 => (x + du, z + dw, x + du + width - 1, z + dw + len - 1),
            _ => (x + dw - len + 1, z + du, x + dw, z + du + width - 1),
        };
        Box3::new(x0, y + dv, z0, x1, y + dv + height - 1, z1)
    }
}

/// Axis-aligned world bounds of a local box. StructureComponent reverses
/// its forward axis for north/west but the cross axis always increases.
pub(in crate::worldgen) fn world_box(b: Box3, dir: u8, [x0, y0, z0, x1, y1, z1]: [i32; 6]) -> Box3 {
    let [x, y, z] = world_pos(b, dir, x0, y0, z0);
    let [u, v, w] = world_pos(b, dir, x1, y1, z1);
    Box3::new(x.min(u), y, z.min(w), x.max(u), v, z.max(w))
}
