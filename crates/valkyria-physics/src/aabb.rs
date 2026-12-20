//! Exact Minecraft 1.8.9 `net.minecraft.util.AxisAlignedBB`.

/// Axis-aligned bounding box matching vanilla 1.8.9 `AxisAlignedBB` bit-for-bit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

/// Vanilla-style type alias for [`Aabb`].
pub type AxisAlignedBB = Aabb;

impl Aabb {
    /// Constructs an AABB, ordering min/max on each axis just like
    /// `new AxisAlignedBB(x1, y1, z1, x2, y2, z2)` in vanilla 1.8.9.
    #[inline]
    pub fn new(x1: f64, y1: f64, z1: f64, x2: f64, y2: f64, z2: f64) -> Self {
        Self {
            min_x: x1.min(x2),
            min_y: y1.min(y2),
            min_z: z1.min(z2),
            max_x: x1.max(x2),
            max_y: y1.max(y2),
            max_z: z1.max(z2),
        }
    }

    /// Constructs an AABB directly from already-ordered bounds.
    #[inline]
    pub const fn from_raw(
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

    /// Full unit-cube AABB for a block at `(x, y, z)`.
    #[inline]
    pub fn unit_block(x: i32, y: i32, z: i32) -> Self {
        let fx = x as f64;
        let fy = y as f64;
        let fz = z as f64;
        Self::from_raw(fx, fy, fz, fx + 1.0, fy + 1.0, fz + 1.0)
    }

    /// Standard 1.8.9 player AABB at `(x, y, z)` using exact `f32` width/height widening
    /// (`width = 0.6F`, `half = 0.6F / 2.0F`, `height = 1.8F`), matching `Entity.setPosition`.
    #[inline]
    pub fn for_entity(x: f64, y: f64, z: f64, width: f32, height: f32) -> Self {
        let half_w = (width / 2.0_f32) as f64;
        let h = height as f64;
        Self::new(x - half_w, y, z - half_w, x + half_w, y + h, z + half_w)
    }

    /// Vanilla `AxisAlignedBB.addCoord(double x, double y, double z)`.
    ///
    /// Extends the box along the sign of each coordinate delta.
    #[inline]
    pub fn add_coord(self, x: f64, y: f64, z: f64) -> Self {
        let mut min_x = self.min_x;
        let mut min_y = self.min_y;
        let mut min_z = self.min_z;
        let mut max_x = self.max_x;
        let mut max_y = self.max_y;
        let mut max_z = self.max_z;

        if x < 0.0 {
            min_x += x;
        } else if x > 0.0 {
            max_x += x;
        }

        if y < 0.0 {
            min_y += y;
        } else if y > 0.0 {
            max_y += y;
        }

        if z < 0.0 {
            min_z += z;
        } else if z > 0.0 {
            max_z += z;
        }

        Self::new(min_x, min_y, min_z, max_x, max_y, max_z)
    }

    /// Vanilla `AxisAlignedBB.expand(double x, double y, double z)`.
    ///
    /// Note: negative arguments contract the box; `Self::new` normalizes min/max
    /// identically to Java's `new AxisAlignedBB(...)`.
    #[inline]
    pub fn expand(self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min_x - x,
            self.min_y - y,
            self.min_z - z,
            self.max_x + x,
            self.max_y + y,
            self.max_z + z,
        )
    }

    /// Vanilla `AxisAlignedBB.contract(double x, double y, double z)`.
    #[inline]
    pub fn contract(self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min_x + x,
            self.min_y + y,
            self.min_z + z,
            self.max_x - x,
            self.max_y - y,
            self.max_z - z,
        )
    }

    /// Vanilla `AxisAlignedBB.union(AxisAlignedBB other)`.
    #[inline]
    pub fn union(self, other: Self) -> Self {
        Self::new(
            self.min_x.min(other.min_x),
            self.min_y.min(other.min_y),
            self.min_z.min(other.min_z),
            self.max_x.max(other.max_x),
            self.max_y.max(other.max_y),
            self.max_z.max(other.max_z),
        )
    }

    /// Vanilla `AxisAlignedBB.offset(double x, double y, double z)`.
    #[inline]
    pub fn offset(self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min_x + x,
            self.min_y + y,
            self.min_z + z,
            self.max_x + x,
            self.max_y + y,
            self.max_z + z,
        )
    }

    /// Vanilla `AxisAlignedBB.calculateXOffset(AxisAlignedBB other, double offsetX)`.
    ///
    /// `self` is the stationary obstacle (block) AABB and `other` is the moving entity AABB.
    #[inline]
    pub fn calculate_x_offset(&self, other: &Self, mut offset_x: f64) -> f64 {
        if !(other.max_y <= self.min_y)
            && !(other.min_y >= self.max_y)
            && !(other.max_z <= self.min_z)
            && !(other.min_z >= self.max_z)
        {
            if offset_x > 0.0 && other.max_x <= self.min_x {
                let d = self.min_x - other.max_x;
                if d < offset_x {
                    offset_x = d;
                }
            } else if offset_x < 0.0 && other.min_x >= self.max_x {
                let d = self.max_x - other.min_x;
                if d > offset_x {
                    offset_x = d;
                }
            }
            offset_x
        } else {
            offset_x
        }
    }

    /// Vanilla `AxisAlignedBB.calculateYOffset(AxisAlignedBB other, double offsetY)`.
    ///
    /// `self` is the stationary obstacle (block) AABB and `other` is the moving entity AABB.
    #[inline]
    pub fn calculate_y_offset(&self, other: &Self, mut offset_y: f64) -> f64 {
        if !(other.max_x <= self.min_x)
            && !(other.min_x >= self.max_x)
            && !(other.max_z <= self.min_z)
            && !(other.min_z >= self.max_z)
        {
            if offset_y > 0.0 && other.max_y <= self.min_y {
                let d = self.min_y - other.max_y;
                if d < offset_y {
                    offset_y = d;
                }
            } else if offset_y < 0.0 && other.min_y >= self.max_y {
                let d = self.max_y - other.min_y;
                if d > offset_y {
                    offset_y = d;
                }
            }
            offset_y
        } else {
            offset_y
        }
    }

    /// Vanilla `AxisAlignedBB.calculateZOffset(AxisAlignedBB other, double offsetZ)`.
    ///
    /// `self` is the stationary obstacle (block) AABB and `other` is the moving entity AABB.
    #[inline]
    pub fn calculate_z_offset(&self, other: &Self, mut offset_z: f64) -> f64 {
        if !(other.max_x <= self.min_x)
            && !(other.min_x >= self.max_x)
            && !(other.max_y <= self.min_y)
            && !(other.min_y >= self.max_y)
        {
            if offset_z > 0.0 && other.max_z <= self.min_z {
                let d = self.min_z - other.max_z;
                if d < offset_z {
                    offset_z = d;
                }
            } else if offset_z < 0.0 && other.min_z >= self.max_z {
                let d = self.max_z - other.min_z;
                if d > offset_z {
                    offset_z = d;
                }
            }
            offset_z
        } else {
            offset_z
        }
    }

    /// Vanilla `AxisAlignedBB.intersectsWith(AxisAlignedBB other)`.
    ///
    /// Strictly overlapping (touching faces do NOT intersect).
    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        if other.max_x <= self.min_x || other.min_x >= self.max_x {
            false
        } else if other.max_y <= self.min_y || other.min_y >= self.max_y {
            false
        } else {
            !(other.max_z <= self.min_z) && !(other.min_z >= self.max_z)
        }
    }

    /// Vanilla `AxisAlignedBB.hasNaN()`.
    #[inline]
    pub fn has_nan(&self) -> bool {
        self.min_x.is_nan()
            || self.min_y.is_nan()
            || self.min_z.is_nan()
            || self.max_x.is_nan()
            || self.max_y.is_nan()
            || self.max_z.is_nan()
    }
}

impl From<valkyria_core::Aabb> for Aabb {
    #[inline]
    fn from(v: valkyria_core::Aabb) -> Self {
        Self::new(v.min_x, v.min_y, v.min_z, v.max_x, v.max_y, v.max_z)
    }
}

impl From<Aabb> for valkyria_core::Aabb {
    #[inline]
    fn from(v: Aabb) -> Self {
        valkyria_core::Aabb::new(v.min_x, v.min_y, v.min_z, v.max_x, v.max_y, v.max_z)
    }
}
