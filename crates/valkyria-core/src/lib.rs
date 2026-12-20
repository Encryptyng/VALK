//! Core types and exact Minecraft 1.8.9 math parity (`MathHelper`).

pub mod biomes;
pub mod entities;
pub mod game_paths;
pub mod gpu;
pub mod jmath;
pub mod rng;
pub mod sound;
pub mod storage;

pub use rng::{JavaLcg, JavaRandom, SimplexNoise2d};
pub use sound::SoundCategory;

/// Integer block coordinates in world space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// Pack into Minecraft 1.8.9 64-bit Position wire format:
    /// x: 26 bits, y: 12 bits, z: 26 bits.
    #[inline]
    pub const fn to_long_189(self) -> i64 {
        let x = (self.x as i64) & 0x3FF_FFFF;
        let y = (self.y as i64) & 0xFFF;
        let z = (self.z as i64) & 0x3FF_FFFF;
        (x << 38) | (y << 26) | z
    }

    /// Unpack from Minecraft 1.8.9 64-bit Position wire format.
    #[inline]
    pub const fn from_long_189(val: i64) -> Self {
        let x = (val >> 38) as i32;
        let y = ((val << 26) >> 52) as i32;
        let z = ((val << 38) >> 38) as i32;
        Self { x, y, z }
    }

    #[inline]
    pub const fn chunk_pos(self) -> ChunkPos {
        ChunkPos {
            x: self.x >> 4,
            z: self.z >> 4,
        }
    }

    #[inline]
    pub fn from_doubles(x: f64, y: f64, z: f64) -> Self {
        Self {
            x: x.floor() as i32,
            y: y.floor() as i32,
            z: z.floor() as i32,
        }
    }

    #[inline]
    pub const fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.z + dz)
    }

    #[inline]
    pub const fn west(self) -> Self {
        self.offset(-1, 0, 0)
    }

    #[inline]
    pub const fn east(self) -> Self {
        self.offset(1, 0, 0)
    }

    #[inline]
    pub const fn up(self) -> Self {
        self.offset(0, 1, 0)
    }

    #[inline]
    pub const fn down(self) -> Self {
        self.offset(0, -1, 0)
    }

    #[inline]
    pub const fn north(self) -> Self {
        self.offset(0, 0, -1)
    }

    #[inline]
    pub const fn south(self) -> Self {
        self.offset(0, 0, 1)
    }
}

/// 3D double-precision position/vector matching vanilla 1.8.9 `net.minecraft.util.Vec3`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3d {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3d {
    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn add(self, dx: f64, dy: f64, dz: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.z + dz)
    }

    #[inline]
    pub fn square_distance_to(self, other: Self) -> f64 {
        let dx = other.x - self.x;
        let dy = other.y - self.y;
        let dz = other.z - self.z;
        dx * dx + dy * dy + dz * dz
    }

    #[inline]
    pub fn distance_to(self, other: Self) -> f64 {
        self.square_distance_to(other).sqrt()
    }
}

/// Chunk column coordinates (16x16 blocks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }
}

/// Cardinal directions matching 1.8.9 `EnumFacing` order:
/// Down(0), Up(1), North(2), South(3), West(4), East(5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Face {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl Face {
    pub const ALL: [Face; 6] = [
        Face::Down,
        Face::Up,
        Face::North,
        Face::South,
        Face::West,
        Face::East,
    ];

    #[inline]
    pub const fn normal(self) -> [i32; 3] {
        match self {
            Face::Down => [0, -1, 0],
            Face::Up => [0, 1, 0],
            Face::North => [0, 0, -1],
            Face::South => [0, 0, 1],
            Face::West => [-1, 0, 0],
            Face::East => [1, 0, 0],
        }
    }
}

/// Axis-aligned bounding box using `f64` (matching vanilla 1.8.9 `AxisAlignedBB`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

impl Aabb {
    pub const fn new(
        min_x: f64,
        min_y: f64,
        min_z: f64,
        max_x: f64,
        max_y: f64,
        max_z: f64,
    ) -> Self {
        Self {
            min_x,
            min_y,
            min_z,
            max_x,
            max_y,
            max_z,
        }
    }

    /// Standard 1.8.9 standing player AABB centered on (x, z) with feet at y:
    /// width = 0.6 (half = 0.3), height = 1.8.
    #[inline]
    pub fn player_standing(x: f64, y: f64, z: f64) -> Self {
        Self::new(x - 0.3, y, z - 0.3, x + 0.3, y + 1.8, z + 0.3)
    }

    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        other.max_x > self.min_x
            && other.min_x < self.max_x
            && other.max_y > self.min_y
            && other.min_y < self.max_y
            && other.max_z > self.min_z
            && other.min_z < self.max_z
    }

    #[inline]
    pub fn offset(self, dx: f64, dy: f64, dz: f64) -> Self {
        Self::new(
            self.min_x + dx,
            self.min_y + dy,
            self.min_z + dz,
            self.max_x + dx,
            self.max_y + dy,
            self.max_z + dz,
        )
    }
}

/// Exact vanilla 1.8.9 `ChatAllowedCharacters.isAllowedCharacter` (`ChatAllowedCharacters.java:6-8`):
/// rejects section sign `§` (`0xA7`), ASCII control chars `< 0x20`, and DEL (`0x7F`).
#[inline]
#[must_use]
pub const fn is_chat_allowed_char(c: char) -> bool {
    c != '§' && (c as u32) >= 0x20 && (c as u32) != 0x7F
}

/// Exact vanilla 1.8.9 `ChatAllowedCharacters.filterAllowedCharacters`.
#[must_use]
pub fn filter_chat_allowed_chars(s: &str) -> String {
    s.chars().filter(|&c| is_chat_allowed_char(c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_pos_189_roundtrip() {
        for pos in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(12345, 64, -98765),
            BlockPos::new(-30_000_000, 255, 30_000_000),
            BlockPos::new(-1, -1, -1),
        ] {
            let packed = pos.to_long_189();
            assert_eq!(BlockPos::from_long_189(packed), pos);
        }
    }
}
