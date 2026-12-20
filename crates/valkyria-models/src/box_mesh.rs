//! Exact Minecraft 1.8.9 `ModelBox` UV unwrapping and `ModelRenderer` pivot transforms.
//!
//! Geometry follows `net.minecraft.client.model.ModelBox`,
//! `net.minecraft.client.model.TexturedQuad`, and `net.minecraft.client.model.ModelRenderer`
//! from Minecraft 1.8.9, where model-local coordinates are specified in pixels with `+Y`
//! pointing down and `1 pixel = 1 / 16 = 0.0625` blocks.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

/// Scale factor converting Minecraft model pixels into world blocks (`1.0 / 16.0`).
pub const MODEL_SCALE: f32 = 1.0 / 16.0;

/// Default player skin sheet width in pixels (Minecraft 1.8+ 64x64 skin format).
pub const SKIN_TEX_WIDTH: f32 = 64.0;

/// Default player skin sheet height in pixels (Minecraft 1.8+ 64x64 skin format).
pub const SKIN_TEX_HEIGHT: f32 = 64.0;

/// Number of vertices generated per cuboid box (`6 faces * 4 vertices`).
pub const BOX_VERTEX_COUNT: usize = 24;

/// Number of triangle indices generated per cuboid box (`6 faces * 6 indices`).
pub const BOX_INDEX_COUNT: usize = 36;

/// GPU-ready vertex emitted for entity model meshes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct EntityVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

/// Flag bit 0 in [`GpuEntityBoxInstance::uv_d`] high 16 bits: mirrors X winding & normal sign.
pub const GPU_ENTITY_BOX_FLAG_MIRROR: u32 = 1 << 0;
/// Flag bit 1 in [`GpuEntityBoxInstance::uv_d`] high 16 bits: forces fullbright lightmap `[1, 1, 1]`.
pub const GPU_ENTITY_BOX_FLAG_FULLBRIGHT: u32 = 1 << 1;
/// Flag bit 2 in [`GpuEntityBoxInstance::uv_d`] high 16 bits: disables world fog.
pub const GPU_ENTITY_BOX_FLAG_NO_FOG: u32 = 1 << 2;
/// Flag bit 3 in [`GpuEntityBoxInstance::uv_d`] high 16 bits: disables directional `mc_entity_shade`.
pub const GPU_ENTITY_BOX_FLAG_UNSHADED: u32 = 1 << 3;

/// Compact 64-byte (exact 1 CPU/GPU cache line!) GPU-instanced `ModelBox` descriptor read
/// directly by `entity_box.wgsl` via `@builtin(vertex_index)` (`0..36`) and
/// `@builtin(instance_index)` (`0..N`).
///
/// Replaces `24 × 48B = 1,152 bytes` of CPU-built vertices + `36 × 4B = 144 bytes` of indices
/// (`1,296 bytes/box`) with a single `64-byte` storage element (`20.25×` smaller, zero vertex/index
/// buffers, one single `draw(0..36, 0..N)` call for hundreds of players, armor pieces, and stands!).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuEntityBoxInstance {
    pub row0: [f32; 4],
    pub row1: [f32; 4],
    pub row2: [f32; 4],
    /// `tex_u(8) | tex_v(8)<<8 | dx(8)<<16 | dy(8)<<24` on the `64×64` normalized array sheet.
    pub uv_pos_size: u32,
    /// `dz(8) | flags(4)<<8 | bl(4)<<12 | sl(4)<<16 | tex_layer(12)<<20`.
    pub meta_packed: u32,
    /// Packed RGBA8 UNORM vertex tint (`r | (g << 8) | (b << 16) | (a << 24)`).
    pub color_rgba8: u32,
    /// Packed RGBA8 UNORM hit/hurt overlay (`[1, 0, 0, 0.3]` for vanilla hurt flash).
    pub overlay_rgba8: u32,
}

impl GpuEntityBoxInstance {
    /// Extracts the 12-bit texture layer (or high-bit-tagged remote skin lookup index).
    #[inline]
    #[must_use]
    pub const fn tex_layer(&self) -> u32 {
        self.meta_packed >> 20
    }

    /// Replaces the 12-bit texture layer in `meta_packed` without disturbing `dz/flags/light`.
    #[inline]
    pub fn set_tex_layer(&mut self, layer: u32) {
        self.meta_packed = (self.meta_packed & 0x000F_FFFF) | ((layer & 0x0FFF) << 20);
    }
}

/// Packs normalized RGBA `[0.0..=1.0]` floats into a little-endian `u32` (`r | g<<8 | b<<16 | a<<24`).
#[inline]
#[must_use]
pub fn pack_rgba8_unorm(c: [f32; 4]) -> u32 {
    let r = (c[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let g = (c[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let b = (c[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let a = (c[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    r | (g << 8) | (b << 16) | (a << 24)
}

/// Exact 24-bit (`< 1e-6`) inline `sin_cos` on `f32` using `f64` quadrant reduction to `[-π/4, π/4]`
/// and degree-9/8 Horner polynomials (eliminates slow Windows GNU `libm` `sinf`/`cosf` PLT calls
/// across 2,000+ per-frame limb transforms, mobs, armor stands, and dropped items).
#[inline]
#[must_use]
pub(crate) fn fast_sin_cos_f32(x: f32) -> (f32, f32) {
    let xd = f64::from(x);
    let q = (xd * core::f64::consts::FRAC_2_PI).round();
    let r = (xd - q * core::f64::consts::FRAC_PI_2) as f32;
    let r2 = r * r;
    let s = r
        * (1.0
            + r2 * (-1.0 / 6.0
                + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0)))));
    let c = 1.0 + r2 * (-0.5 + r2 * (1.0 / 24.0 + r2 * (-1.0 / 720.0 + r2 * (1.0 / 40_320.0))));
    match (q as i64) & 3 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// Exact 24-bit (`< 1e-6`) inline `sin` on `f32` (zero `libm` `sinf` PLT overhead).
#[inline]
#[must_use]
pub(crate) fn fast_sin_f32(x: f32) -> f32 {
    let xd = f64::from(x);
    let q = (xd * core::f64::consts::FRAC_2_PI).round();
    let r = (xd - q * core::f64::consts::FRAC_PI_2) as f32;
    let r2 = r * r;
    match (q as i64) & 3 {
        0 => {
            r * (1.0
                + r2 * (-1.0 / 6.0
                    + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0)))))
        }
        1 => 1.0 + r2 * (-0.5 + r2 * (1.0 / 24.0 + r2 * (-1.0 / 720.0 + r2 * (1.0 / 40_320.0)))),
        2 => {
            -(r * (1.0
                + r2 * (-1.0 / 6.0
                    + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0))))))
        }
        _ => -(1.0 + r2 * (-0.5 + r2 * (1.0 / 24.0 + r2 * (-1.0 / 720.0 + r2 * (1.0 / 40_320.0))))),
    }
}

/// Exact 24-bit (`< 1e-6`) inline `cos` on `f32` (zero `libm` `cosf` PLT overhead).
#[inline]
#[must_use]
pub(crate) fn fast_cos_f32(x: f32) -> f32 {
    let xd = f64::from(x);
    let q = (xd * core::f64::consts::FRAC_2_PI).round();
    let r = (xd - q * core::f64::consts::FRAC_PI_2) as f32;
    let r2 = r * r;
    match (q as i64) & 3 {
        0 => 1.0 + r2 * (-0.5 + r2 * (1.0 / 24.0 + r2 * (-1.0 / 720.0 + r2 * (1.0 / 40_320.0)))),
        1 => {
            -(r * (1.0
                + r2 * (-1.0 / 6.0
                    + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0))))))
        }
        2 => -(1.0 + r2 * (-0.5 + r2 * (1.0 / 24.0 + r2 * (-1.0 / 720.0 + r2 * (1.0 / 40_320.0))))),
        _ => {
            r * (1.0
                + r2 * (-1.0 / 6.0
                    + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0)))))
        }
    }
}

#[inline]
#[must_use]
pub(crate) fn fast_rot_x(angle: f32) -> Mat4 {
    let (s, c) = fast_sin_cos_f32(angle);
    Mat4::from_cols(
        glam::Vec4::X,
        glam::Vec4::new(0.0, c, s, 0.0),
        glam::Vec4::new(0.0, -s, c, 0.0),
        glam::Vec4::W,
    )
}

#[inline]
#[must_use]
pub(crate) fn fast_rot_y(angle: f32) -> Mat4 {
    let (s, c) = fast_sin_cos_f32(angle);
    Mat4::from_cols(
        glam::Vec4::new(c, 0.0, -s, 0.0),
        glam::Vec4::Y,
        glam::Vec4::new(s, 0.0, c, 0.0),
        glam::Vec4::W,
    )
}

#[inline]
#[must_use]
pub(crate) fn fast_rot_z(angle: f32) -> Mat4 {
    let (s, c) = fast_sin_cos_f32(angle);
    Mat4::from_cols(
        glam::Vec4::new(c, s, 0.0, 0.0),
        glam::Vec4::new(-s, c, 0.0, 0.0),
        glam::Vec4::Z,
        glam::Vec4::W,
    )
}

/// Exact vanilla 1.8.9 `RendererLivingEntity.rotateCorpse` (`Dinnerbone` / `Grumm`) world matrix:
/// translates `(0, height + 0.1, 0)` and rotates 180° around the entity's local forward axis
/// through `pos` (`det = +1`, preserving outward CCW winding and normals).
#[inline]
#[must_use]
pub fn upside_down_world_matrix(pos: [f32; 3], height: f32, body_yaw_deg: f32) -> Mat4 {
    let theta = (180.0 - body_yaw_deg).to_radians();
    let (ux, uz) = fast_sin_cos_f32(theta);
    let rot = Mat4::from_cols_array(&[
        2.0 * ux * ux - 1.0,
        0.0,
        2.0 * ux * uz,
        0.0,
        0.0,
        -1.0,
        0.0,
        0.0,
        2.0 * ux * uz,
        0.0,
        2.0 * uz * uz - 1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]);
    let p = Vec3::from(pos);
    Mat4::from_translation(p + Vec3::new(0.0, height + 0.1, 0.0))
        * rot
        * Mat4::from_translation(-p)
}

/// A single Minecraft 1.8.9 cuboid model part combining `ModelRenderer` pivot/rotation state
/// with `ModelBox` geometry and 64x64 UV unwrapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelBoxPart {
    /// UV sheet origin X in pixels.
    pub tex_u: u32,
    /// UV sheet origin Y in pixels.
    pub tex_v: u32,
    /// Texture sheet width in pixels (default `64.0`).
    pub tex_width: f32,
    /// Texture sheet height in pixels (default `64.0`).
    pub tex_height: f32,
    /// Box local origin `[x, y, z]` in model pixels relative to `pivot`.
    pub origin: [f32; 3],
    /// Box integer dimensions `[dx, dy, dz]` in model pixels.
    pub size: [u32; 3],
    /// Uniform expansion (`delta`) in model pixels (e.g. `0.5` for headwear).
    pub inflate: f32,
    /// Rotation point `[x, y, z]` in model pixels.
    pub pivot: [f32; 3],
    /// Rotation angle around the X axis in radians.
    pub rotate_x: f32,
    /// Rotation angle around the Y axis in radians.
    pub rotate_y: f32,
    /// Rotation angle around the Z axis in radians.
    pub rotate_z: f32,
    /// Mirrors the box along local X and flips quad winding (matching `ModelBox.mirror`).
    pub mirror: bool,
}

impl ModelBoxPart {
    /// Creates a new `ModelBoxPart` on a 64x64 skin texture sheet with zeroed rotations.
    #[must_use]
    pub const fn new(
        tex_u: u32,
        tex_v: u32,
        origin: [f32; 3],
        size: [u32; 3],
        inflate: f32,
        pivot: [f32; 3],
    ) -> Self {
        Self {
            tex_u,
            tex_v,
            tex_width: SKIN_TEX_WIDTH,
            tex_height: SKIN_TEX_HEIGHT,
            origin,
            size,
            inflate,
            pivot,
            rotate_x: 0.0,
            rotate_y: 0.0,
            rotate_z: 0.0,
            mirror: false,
        }
    }

    /// Overrides the texture sheet dimensions (in pixels).
    #[must_use]
    pub const fn with_texture_size(mut self, width: f32, height: f32) -> Self {
        self.tex_width = width;
        self.tex_height = height;
        self
    }

    /// Sets whether the cuboid is mirrored along X (matching `ModelRenderer.mirror`).
    #[must_use]
    pub const fn with_mirror(mut self, mirror: bool) -> Self {
        self.mirror = mirror;
        self
    }

    /// Copies rotation angles and pivot point from another part (`ModelBase.copyModelAngles`).
    pub fn copy_angles_from(&mut self, other: &Self) {
        self.rotate_x = other.rotate_x;
        self.rotate_y = other.rotate_y;
        self.rotate_z = other.rotate_z;
        self.pivot = other.pivot;
    }

    /// Returns the exact `ModelRenderer.java` local transform matrix:
    /// `T(pivot * scale) * R_z(rotate_z) * R_y(rotate_y) * R_x(rotate_x)`.
    #[inline]
    #[must_use]
    pub fn local_transform(&self, scale: f32) -> Mat4 {
        self.world_matrix(Mat4::IDENTITY, scale)
    }

    /// Appends this box's 6 textured faces (24 vertices, 36 CCW triangle indices) transformed
    /// by `parent_transform * self.local_transform(scale)`, using this part's `tex_width` and
    /// `tex_height`.
    pub fn append_mesh(
        &self,
        parent_transform: Mat4,
        scale: f32,
        color: [f32; 4],
        vertices: &mut Vec<EntityVertex>,
        indices: &mut Vec<u32>,
    ) {
        self.append_mesh_with_tex_size(
            parent_transform,
            scale,
            self.tex_width,
            self.tex_height,
            color,
            vertices,
            indices,
        );
    }

    /// Appends this box's 6 textured faces (24 vertices, 36 CCW triangle indices) transformed
    /// by `parent_transform * self.local_transform(scale)`, normalizing UVs against `(tex_w, tex_h)`.
    #[allow(clippy::too_many_arguments)]
    pub fn append_mesh_with_tex_size(
        &self,
        parent_transform: Mat4,
        scale: f32,
        tex_w: f32,
        tex_h: f32,
        color: [f32; 4],
        vertices: &mut Vec<EntityVertex>,
        indices: &mut Vec<u32>,
    ) {
        let world_mat = self.world_matrix(parent_transform, scale);

        let dx = self.size[0] as f32;
        let dy = self.size[1] as f32;
        let dz = self.size[2] as f32;

        let mut x1 = self.origin[0] - self.inflate;
        let y1 = self.origin[1] - self.inflate;
        let z1 = self.origin[2] - self.inflate;
        let mut x2 = self.origin[0] + dx + self.inflate;
        let y2 = self.origin[1] + dy + self.inflate;
        let z2 = self.origin[2] + dz + self.inflate;

        if self.mirror {
            core::mem::swap(&mut x1, &mut x2);
        }

        // Transform the 8 cuboid corners ONCE (3× fewer Mat4 transforms than per-quad corners).
        let sx1 = x1 * scale;
        let sy1 = y1 * scale;
        let sz1 = z1 * scale;
        let sx2 = x2 * scale;
        let sy2 = y2 * scale;
        let sz2 = z2 * scale;
        let wv = [
            world_mat.transform_point3(Vec3::new(sx1, sy1, sz1)), // 0: var30
            world_mat.transform_point3(Vec3::new(sx2, sy1, sz1)), // 1: var16
            world_mat.transform_point3(Vec3::new(sx2, sy2, sz1)), // 2: var17
            world_mat.transform_point3(Vec3::new(sx1, sy2, sz1)), // 3: var18
            world_mat.transform_point3(Vec3::new(sx1, sy1, sz2)), // 4: var19
            world_mat.transform_point3(Vec3::new(sx2, sy1, sz2)), // 5: var20
            world_mat.transform_point3(Vec3::new(sx2, sy2, sz2)), // 6: var21
            world_mat.transform_point3(Vec3::new(sx1, sy2, sz2)), // 7: var22
        ];

        let u = self.tex_u as f32;
        let tv = self.tex_v as f32;
        let inv_tw = 1.0 / tex_w;
        let inv_th = 1.0 / tex_h;

        // Exact 6 quads and UV rectangles from ModelBox.java lines 60-101 (grouped in opposite pairs).
        let quads: [([usize; 4], (f32, f32, f32, f32)); 6] = [
            ([5, 1, 2, 6], (u + dz + dx, tv + dz, u + dz + dx + dz, tv + dz + dy)),
            ([0, 4, 7, 3], (u, tv + dz, u + dz, tv + dz + dy)),
            ([5, 4, 0, 1], (u + dz, tv, u + dz + dx, tv + dz)),
            ([2, 3, 7, 6], (u + dz + dx, tv + dz, u + dz + dx + dx, tv)),
            ([1, 0, 3, 2], (u + dz, tv + dz, u + dz + dx, tv + dz + dy)),
            (
                [4, 5, 6, 7],
                (u + dz + dx + dz, tv + dz, u + dz + dx + dz + dx, tv + dz + dy),
            ),
        ];

        vertices.reserve(BOX_VERTEX_COUNT);
        indices.reserve(BOX_INDEX_COUNT);

        let mut pair_normal = Vec3::ZERO;
        for (face_i, (corner_indices, (u1, v1, u2, v2))) in quads.into_iter().enumerate() {
            let nu1 = u1 * inv_tw;
            let nv1 = v1 * inv_th;
            let nu2 = u2 * inv_tw;
            let nv2 = v2 * inv_th;
            let mut quad_verts = [
                (wv[corner_indices[0]], [nu2, nv1]),
                (wv[corner_indices[1]], [nu1, nv1]),
                (wv[corner_indices[2]], [nu1, nv2]),
                (wv[corner_indices[3]], [nu2, nv2]),
            ];

            if self.mirror {
                quad_verts.reverse();
            }

            // Opposite parallelepiped faces share exact negated unit normals (3 cross+sqrt instead of 6).
            let normal = if (face_i & 1) == 0 {
                let edge1 = quad_verts[1].0 - quad_verts[0].0;
                let edge2 = quad_verts[2].0 - quad_verts[0].0;
                pair_normal = edge1.cross(edge2).normalize_or_zero();
                pair_normal.to_array()
            } else {
                (-pair_normal).to_array()
            };

            let base = vertices.len() as u32;
            vertices.extend_from_slice(&[
                EntityVertex {
                    pos: quad_verts[0].0.to_array(),
                    uv: quad_verts[0].1,
                    normal,
                    color,
                },
                EntityVertex {
                    pos: quad_verts[1].0.to_array(),
                    uv: quad_verts[1].1,
                    normal,
                    color,
                },
                EntityVertex {
                    pos: quad_verts[2].0.to_array(),
                    uv: quad_verts[2].1,
                    normal,
                    color,
                },
                EntityVertex {
                    pos: quad_verts[3].0.to_array(),
                    uv: quad_verts[3].1,
                    normal,
                    color,
                },
            ]);
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    /// Computes `parent_transform * T(pivot*scale) * Rz(rz) * Ry(ry) * Rx(rx)` directly in
    /// registers without constructing or mutating a `ModelBoxPart` on the stack!
    #[inline]
    #[must_use]
    pub fn world_matrix_from_pose(
        parent_transform: Mat4,
        scale: f32,
        pivot: [f32; 3],
        rotate_x: f32,
        rotate_y: f32,
        rotate_z: f32,
    ) -> Mat4 {
        let mut x = parent_transform.x_axis;
        let mut y = parent_transform.y_axis;
        let mut z = parent_transform.z_axis;
        let mut w = parent_transform.w_axis;
        let px = pivot[0] * scale;
        let py = pivot[1] * scale;
        let pz = pivot[2] * scale;
        if px != 0.0 {
            w += x * px;
        }
        if py != 0.0 {
            w += y * py;
        }
        if pz != 0.0 {
            w += z * pz;
        }
        if rotate_z != 0.0 {
            let (s, c) = fast_sin_cos_f32(rotate_z);
            let nx = x * c + y * s;
            let ny = y * c - x * s;
            x = nx;
            y = ny;
        }
        if rotate_y != 0.0 {
            let (s, c) = fast_sin_cos_f32(rotate_y);
            let nx = x * c - z * s;
            let nz = x * s + z * c;
            x = nx;
            z = nz;
        }
        if rotate_x != 0.0 {
            let (s, c) = fast_sin_cos_f32(rotate_x);
            let ny = y * c + z * s;
            let nz = z * c - y * s;
            y = ny;
            z = nz;
        }
        Mat4::from_cols(x, y, z, w)
    }

    /// Computes `parent_transform * self.local_transform(scale)` directly via column operations
    /// (`T(pivot*scale) * Rz * Ry * Rx`) with zero temporary `Mat4` allocations (~8× fewer FLOPs).
    #[inline]
    #[must_use]
    pub fn world_matrix(&self, parent_transform: Mat4, scale: f32) -> Mat4 {
        Self::world_matrix_from_pose(
            parent_transform,
            scale,
            self.pivot,
            self.rotate_x,
            self.rotate_y,
            self.rotate_z,
        )
    }

    /// Encodes this cuboid into a single 80-byte [`GpuEntityBoxInstance`] from an already-computed
    /// limb `world_mat = self.world_matrix(parent_transform, scale)`, using 6 Vec4 FMAs instead of
    /// full 4×4 matrix multiplies (so shared-pivot outer layers like `headwear`/`body_wear`/armor
    /// overlays compute `sin/cos` and limb transforms only ONCE!).
    #[allow(clippy::too_many_arguments)]
    #[inline]
    #[must_use]
    pub fn to_gpu_instance_from_world_mat(
        &self,
        world_mat: Mat4,
        scale: f32,
        tex_w: u16,
        tex_h: u16,
        color_rgba8: u32,
        overlay_rgba8: u32,
        bl: u8,
        sl: u8,
        extra_flags: u16,
        tex_layer: u32,
    ) -> GpuEntityBoxInstance {
        let dx = self.size[0] as f32;
        let dy = self.size[1] as f32;
        let dz = self.size[2] as f32;

        let mut x1 = self.origin[0] - self.inflate;
        let y1 = self.origin[1] - self.inflate;
        let z1 = self.origin[2] - self.inflate;
        let mut x2 = self.origin[0] + dx + self.inflate;
        let y2 = self.origin[1] + dy + self.inflate;
        let z2 = self.origin[2] + dz + self.inflate;

        let mut flags = extra_flags as u32;
        if self.mirror {
            core::mem::swap(&mut x1, &mut x2);
            flags |= GPU_ENTITY_BOX_FLAG_MIRROR;
        }

        let ox = x1 * scale;
        let oy = y1 * scale;
        let oz = z1 * scale;
        let sx = (x2 - x1) * scale;
        let sy = (y2 - y1) * scale;
        let sz = (z2 - z1) * scale;

        let c0 = world_mat.x_axis * sx;
        let c1 = world_mat.y_axis * sy;
        let c2 = world_mat.z_axis * sz;
        let c3 = world_mat.w_axis
            + world_mat.x_axis * ox
            + world_mat.y_axis * oy
            + world_mat.z_axis * oz;

        let _ = (tex_w, tex_h);
        GpuEntityBoxInstance {
            row0: [c0.x, c1.x, c2.x, c3.x],
            row1: [c0.y, c1.y, c2.y, c3.y],
            row2: [c0.z, c1.z, c2.z, c3.z],
            uv_pos_size: (self.tex_u & 0xFF)
                | ((self.tex_v & 0xFF) << 8)
                | ((self.size[0] & 0xFF) << 16)
                | ((self.size[1] & 0xFF) << 24),
            meta_packed: (self.size[2] & 0xFF)
                | ((flags & 0xF) << 8)
                | (((bl as u32) & 0xF) << 12)
                | (((sl as u32) & 0xF) << 16)
                | ((tex_layer & 0x0FFF) << 20),
            color_rgba8,
            overlay_rgba8,
        }
    }

    /// Encodes this cuboid into a single 80-byte [`GpuEntityBoxInstance`] matching
    /// [`Self::append_mesh_with_tex_size`] 100% 1-to-1 in vertex positions, UVs, mirror winding,
    /// and outward normals when evaluated by `entity_box.wgsl`.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    #[must_use]
    pub fn to_gpu_instance(
        &self,
        parent_transform: Mat4,
        scale: f32,
        tex_w: u16,
        tex_h: u16,
        color_rgba8: u32,
        overlay_rgba8: u32,
        bl: u8,
        sl: u8,
        extra_flags: u16,
        tex_layer: u32,
    ) -> GpuEntityBoxInstance {
        let world_mat = self.world_matrix(parent_transform, scale);
        self.to_gpu_instance_from_world_mat(
            world_mat,
            scale,
            tex_w,
            tex_h,
            color_rgba8,
            overlay_rgba8,
            bl,
            sl,
            extra_flags,
            tex_layer,
        )
    }
}
