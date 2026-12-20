//! Vanilla 1.8.9 particle pool, 20 TPS physics, and camera-facing billboard mesh builder.
//!
//! Physics and visual parameters match the decompiled 1.8.9 client:
//! - `EntityFX` (base gravity `0.04`, drag `0.98`, billboard half-size `0.1 * scale`)
//! - `EntityDiggingFX` (4x4x4 sub-grid debris, 1/4x1/4 random sub-UV crop, `0.6 * tint`)
//! - `EntityCrit2FX` (PvP crit & Sharpness magic crit burst, drag `0.70`, gravity `0.02`,
//!   color fade `g *= 0.96, b *= 0.90`, pop-in scale)
//! - `EffectRenderer` (4000-particle cap with oldest-first eviction)

use std::collections::VecDeque;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

/// Maximum number of active particles in a [`ParticlePool`] (vanilla 1.8.9 `EffectRenderer` limit).
pub const MAX_PARTICLES: usize = 4000;

/// Vanilla 1.8.9 base gravity per tick for `EntityDiggingFX` / `EntityFX` (`0.04 * 1.0`).
pub const VANILLA_BLOCK_GRAVITY: f32 = 0.04;

/// Vanilla 1.8.9 per-tick velocity damping (`0.9800000190734863` in `EntityFX.onUpdate`).
pub const VANILLA_DRAG: f32 = 0.98;

/// GPU-ready billboard vertex emitted by [`ParticlePool::build_billboard_mesh`].
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct ParticleVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Compact 80-byte GPU-instanced particle descriptor expanded into camera-facing
/// billboards (or flat XZ footsteps / animated 4×4 explosion sprites) directly in the
/// vertex shader.
///
/// Built ONLY on 20 TPS particle/world ticks (versioned) instead of rebuilding thousands
/// of CPU billboard quads at 10,000+ FPS!
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct GpuParticleInstance {
    /// `xyz = prev_pos`, `w = half_size(t = 0.0)`
    pub prev_pos_scale0: [f32; 4],
    /// `xyz = pos`, `w = half_size(t = 1.0)`
    pub pos_scale1: [f32; 4],
    /// Standard/Footstep: `[u_min, v_min, u_max, v_max]`.
    /// ExplosionLarge (`extra.y == 2.0`): `[age_f32, max_age_f32, 0.0, 0.0]`.
    pub uv_rect: [f32; 4],
    /// `rgb = color * tint * light`, `a = alpha(t = 0.0)`
    pub color0: [f32; 4],
    /// `x = alpha(t = 1.0)`, `y = mode (0.0 = billboard, 1.0 = flat XZ footstep, 2.0 = explosion 4x4)`, `z/w = 0.0`
    pub extra: [f32; 4],
}

/// Supported 1.8.9 particle archetypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParticleKind {
    BlockCrack,
    Crit,
    MagicCrit,
    Smoke,
    Flame,
    Heart,
    WaterSplash,
    Portal,
    Explosion,
}

impl ParticleKind {
    /// Returns `true` if this particle samples the block terrain atlas (`EntityDiggingFX` layer 1)
    /// rather than `textures/particle/particles.png` (layer 0).
    #[inline]
    pub const fn uses_terrain_atlas(self) -> bool {
        matches!(self, Self::BlockCrack)
    }

    /// Default `[u_min, v_min, u_max, v_max]` tile in the 16x16 vanilla `particles.png` atlas.
    #[inline]
    pub const fn default_atlas_uv(self) -> [f32; 4] {
        match self {
            Self::BlockCrack => [0.0, 0.0, 1.0, 1.0],
            Self::Crit => atlas_tile_16(65),
            Self::MagicCrit => atlas_tile_16(66),
            Self::Smoke => atlas_tile_16(7),
            Self::Flame => atlas_tile_16(48),
            Self::Heart => atlas_tile_16(80),
            // `EntitySplashFX` calls `nextTextureIndexX()` after `EntityRainFX`'s `19 + rand(4)` -> `20..=23`.
            Self::WaterSplash => atlas_tile_16(20),
            Self::Portal => atlas_tile_16(0),
            Self::Explosion => atlas_tile_16(7),
        }
    }

    /// Default per-tick gravity, drag, and initial scale for generic spawns matching `Entity*FX.java`.
    #[inline]
    const fn default_physics(self) -> (f32, f32, f32) {
        match self {
            Self::BlockCrack => (VANILLA_BLOCK_GRAVITY, VANILLA_DRAG, 0.75),
            Self::Crit | Self::MagicCrit => (0.02, 0.70, 1.0),
            Self::Smoke => (-0.004, 0.96, 1.0),
            Self::Flame => (0.0, 0.96, 0.8),
            Self::Heart => (0.0, 0.86, 1.5),
            Self::WaterSplash => (VANILLA_BLOCK_GRAVITY, VANILLA_DRAG, 0.8),
            Self::Portal => (0.0, 1.0, 0.6),
            Self::Explosion => (-0.004, 0.90, 1.5),
        }
    }
}

/// Converts a 1.8.9 `particleTextureIndex` (`0..256`) into `[u_min, v_min, u_max, v_max]`
/// using exact vanilla `EntityFX.renderParticle` `0.0624375` (`1/16 - 0.0000625`) tile span
/// to prevent texel bleeding across adjacent sprites in `particles.png`.
#[inline]
const fn atlas_tile_16(index: u32) -> [f32; 4] {
    let idx = index & 0xFF;
    let tx = (idx % 16) as f32;
    let ty = (idx / 16) as f32;
    let inv = 1.0 / 16.0;
    let u0 = tx * inv;
    let v0 = ty * inv;
    [u0, v0, u0 + 0.0624375, v0 + 0.0624375]
}

/// Single live particle inside a [`ParticlePool`].
#[derive(Debug, Clone, Copy)]
pub struct Particle {
    pub kind: ParticleKind,
    pub pos: [f32; 3],
    pub prev_pos: [f32; 3],
    pub vel: [f32; 3],
    /// `[u_min, v_min, u_max, v_max]` UV rectangle in the particle's atlas.
    pub uv_rect: [f32; 4],
    pub color: [f32; 4],
    pub scale: f32,
    pub gravity: f32,
    pub drag: f32,
    pub age: u32,
    pub max_age: u32,
}

impl Particle {
    /// Advances this particle by one 20 TPS tick. Returns `true` if still alive.
    #[inline]
    fn tick(&mut self) -> bool {
        self.prev_pos = self.pos;
        self.age = self.age.saturating_add(1);
        if self.age >= self.max_age {
            return false;
        }

        match self.kind {
            // Exact `EntityCrit2FX.onUpdate`: move -> color shift -> drag (0.7) -> gravity (0.02).
            ParticleKind::Crit | ParticleKind::MagicCrit => {
                self.pos[0] += self.vel[0];
                self.pos[1] += self.vel[1];
                self.pos[2] += self.vel[2];
                self.color[1] *= 0.96;
                self.color[2] *= 0.90;
                self.vel[0] *= self.drag;
                self.vel[1] *= self.drag;
                self.vel[2] *= self.drag;
                self.vel[1] -= self.gravity;
            }
            // Exact `EntityFX.onUpdate`: gravity (0.04) -> move -> drag (0.98).
            _ => {
                self.vel[1] -= self.gravity;
                self.pos[0] += self.vel[0];
                self.pos[1] += self.vel[1];
                self.pos[2] += self.vel[2];
                self.vel[0] *= self.drag;
                self.vel[1] *= self.drag;
                self.vel[2] *= self.drag;
            }
        }

        true
    }

    /// Computes interpolated billboard half-extent (`0.1 * effective_scale`).
    #[inline]
    fn render_half_size(&self, partial_ticks: f32) -> f32 {
        let mut scale = self.scale;
        if matches!(self.kind, ParticleKind::Crit | ParticleKind::MagicCrit) {
            let denom = self.max_age.max(1) as f32;
            let pop_in = ((self.age as f32 + partial_ticks) / denom * 32.0).clamp(0.0, 1.0);
            scale *= pop_in;
        }
        0.1 * scale
    }
}

/// Fixed-capacity pool of up to [`MAX_PARTICLES`] (4000) active 1.8.9 particles.
#[derive(Debug, Clone)]
pub struct ParticlePool {
    particles: VecDeque<Particle>,
    rng_state: u64,
    version: u64,
    /// Per-emitter density for normal criticals, magic criticals, spells and debris.
    pub spawn_percent: [u8;4],
    spawn_remainder: [u8;4],
}

impl Default for ParticlePool {
    fn default() -> Self {
        Self::new()
    }
}

impl ParticlePool {
    /// Creates an empty particle pool with a default deterministic PRNG seed.
    pub fn new() -> Self {
        Self::with_seed(0x9E37_79B9_7F4A_7C15)
    }

    /// Creates an empty particle pool with a custom non-zero PRNG seed.
    pub fn with_seed(seed: u64) -> Self {
        let state = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Self {
            particles: VecDeque::with_capacity(256),
            rng_state: state,
            version: 1,
            spawn_percent:[100;4],
            spawn_remainder:[0;4],
        }
    }

    /// Monotonic revision bumped whenever particles spawn, tick, or clear.
    #[inline]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Number of currently active particles.
    #[inline]
    pub fn len(&self) -> usize {
        self.particles.len()
    }

    /// Returns `true` if no particles are active.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Removes all active particles.
    #[inline]
    pub fn clear(&mut self) {
        if !self.particles.is_empty() {
            self.particles.clear();
            self.version = self.version.wrapping_add(1).max(1);
        }
    }

    /// Iterates over all active particles from oldest to newest.
    #[inline]
    pub fn particles(&self) -> impl Iterator<Item = &Particle> {
        self.particles.iter()
    }

    /// Spawns vanilla 1.8.9 block-break debris across a full 4x4x4 sub-grid (`64` particles,
    /// matching `EffectRenderer.addBlockDestroyEffects` lines 307-321) with random 1/4x1/4
    /// sub-UV crops, `0.6 * tint` shading, and vanilla `gravity = 0.04`.
    ///
    /// - `pos`: minimum corner of the broken block (`[x, y, z]`)
    /// - `tile_uv`: `[u_min, v_min, u_max, v_max]` of the block's texture in the terrain atlas
    /// - `tint`: RGB biome/block tint multiplier in `[0.0, 1.0]`
    pub fn spawn_block_break(&mut self, pos: [f32; 3], tile_uv: [f32; 4], tint: [f32; 3]) {
        const GRID: usize = 4;
        let color = [0.6 * tint[0], 0.6 * tint[1], 0.6 * tint[2], 1.0];

        // Full 4x4x4 = 64 debris particles (`EffectRenderer.java:307-321`).
        for ix in 0..GRID {
            for iy in 0..GRID {
                for iz in 0..GRID {
                    let ox = (ix as f32 + 0.5) / GRID as f32;
                    let oy = (iy as f32 + 0.5) / GRID as f32;
                    let oz = (iz as f32 + 0.5) / GRID as f32;
                    let px = pos[0] + ox;
                    let py = pos[1] + oy;
                    let pz = pos[2] + oz;

                    let vel = self.vanilla_entity_fx_velocity(ox - 0.5, oy - 0.5, oz - 0.5);
                    let uv_rect = self.random_sub_uv_crop(tile_uv);
                    let scale = self.next_f32() * 0.5 + 0.5; // `EntityFX` scale / 2.0
                    let max_age = ((4.0 / (self.next_f32() * 0.9 + 0.1)) as u32).max(1);

                    self.push_particle(Particle {
                        kind: ParticleKind::BlockCrack,
                        pos: [px, py, pz],
                        prev_pos: [px, py, pz],
                        vel,
                        uv_rect,
                        color,
                        scale,
                        gravity: VANILLA_BLOCK_GRAVITY,
                        drag: VANILLA_DRAG,
                        age: 0,
                        max_age,
                    });
                }
            }
        }
    }

    /// Spawns 2–3 mining sparks on the struck block face (`EffectRenderer.addBlockHitEffects`).
    ///
    /// - `pos`: minimum corner of the struck block (`[x, y, z]`)
    /// - `face_normal`: outward unit normal of the hit face (e.g. `[0.0, 1.0, 0.0]` for top face)
    /// - `tile_uv`: `[u_min, v_min, u_max, v_max]` of the block's texture in the terrain atlas
    /// - `tint`: RGB biome/block tint multiplier in `[0.0, 1.0]`
    pub fn spawn_block_hit(
        &mut self,
        pos: [f32; 3],
        face_normal: [f32; 3],
        tile_uv: [f32; 4],
        tint: [f32; 3],
    ) {
        let count = 2 + (self.next_u64() % 2) as usize; // 2 or 3 mining sparks
        let n = Vec3::from(face_normal).normalize_or(Vec3::Y);
        let color = [0.6 * tint[0], 0.6 * tint[1], 0.6 * tint[2], 1.0];
        let margin = 0.1_f32;

        for _ in 0..count {
            let mut p = [
                pos[0] + margin + self.next_f32() * (1.0 - 2.0 * margin),
                pos[1] + margin + self.next_f32() * (1.0 - 2.0 * margin),
                pos[2] + margin + self.next_f32() * (1.0 - 2.0 * margin),
            ];

            // Snap along dominant face axis just outside the hit face (`EffectRenderer.java:342-364`).
            if n.x.abs() > 0.5 {
                p[0] = pos[0] + if n.x > 0.0 { 1.0 + margin } else { -margin };
            }
            if n.y.abs() > 0.5 {
                p[1] = pos[1] + if n.y > 0.0 { 1.0 + margin } else { -margin };
            }
            if n.z.abs() > 0.5 {
                p[2] = pos[2] + if n.z > 0.0 { 1.0 + margin } else { -margin };
            }

            // `EntityDiggingFX(..., 0, 0, 0).multiplyVelocity(0.2).multipleParticleScaleBy(0.6)`
            let base_vel = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
            let vel = [
                base_vel[0] * 0.2 + n.x * 0.04,
                (base_vel[1] - 0.1) * 0.2 + 0.1 + n.y * 0.04,
                base_vel[2] * 0.2 + n.z * 0.04,
            ];
            let uv_rect = self.random_sub_uv_crop(tile_uv);
            let scale = (self.next_f32() * 0.5 + 0.5) * 0.6;
            let max_age = ((4.0 / (self.next_f32() * 0.9 + 0.1)) as u32).max(1);

            self.push_particle(Particle {
                kind: ParticleKind::BlockCrack,
                pos: p,
                prev_pos: p,
                vel,
                uv_rect,
                color,
                scale,
                gravity: VANILLA_BLOCK_GRAVITY,
                drag: VANILLA_DRAG,
                age: 0,
                max_age,
            });
        }
    }

    /// Spawns 12 PvP critical hit (`magic = false`) or Sharpness enchanted hit (`magic = true`)
    /// particles around `pos` (`EntityCrit2FX`).
    pub fn spawn_crit_burst(&mut self, pos: [f32; 3], magic: bool) {
        const CRIT_COUNT: usize = 12;
        let kind = if magic {
            ParticleKind::MagicCrit
        } else {
            ParticleKind::Crit
        };
        let uv_rect = kind.default_atlas_uv();

        for _ in 0..CRIT_COUNT {
            let px = pos[0] + (self.next_f32() * 2.0 - 1.0) * 0.25;
            let py = pos[1] + (self.next_f32() * 2.0 - 1.0) * 0.35;
            let pz = pos[2] + (self.next_f32() * 2.0 - 1.0) * 0.25;

            let dx = self.next_f32() * 2.0 - 1.0;
            let dy = self.next_f32() * 2.0 - 1.0;
            let dz = self.next_f32() * 2.0 - 1.0;

            let base_vel = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
            let vel = [
                base_vel[0] * 0.1 + dx * 0.4,
                base_vel[1] * 0.1 + dy * 0.4,
                base_vel[2] * 0.1 + dz * 0.4,
            ];

            let c = self.next_f32() * 0.3 + 0.6;
            let color = if magic {
                [c * 0.3, c * 0.8, c, 1.0]
            } else {
                [c, c, c, 1.0]
            };

            let scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
            let max_age = ((6.0 / (self.next_f32() * 0.8 + 0.6)) as u32).max(1);

            self.push_particle(Particle {
                kind,
                pos: [px, py, pz],
                prev_pos: [px, py, pz],
                vel,
                uv_rect,
                color,
                scale,
                gravity: 0.02,
                drag: 0.70,
                age: 0,
                max_age,
            });
        }
    }

    /// Spawns vanilla 1.8.9 PvP critical hit (`magic = false`) or Sharpness enchanted hit
    /// (`magic = true`) particles distributed across an entity's actual `(width, height)`
    /// bounding box anchored at `center_bottom = [pos_x, min_y, pos_z]`, matching
    /// `EntityParticleEmitter.onUpdate` (`EntityParticleEmitter.java:28-38`) and `EntityCrit2FX`.
    pub fn spawn_crit_burst_box(
        &mut self,
        center_bottom: [f32; 3],
        width: f32,
        height: f32,
        magic: bool,
    ) {
        const CRIT_COUNT: usize = 16;
        let w = width.max(0.1);
        let h = height.max(0.1);
        let kind = if magic {
            ParticleKind::MagicCrit
        } else {
            ParticleKind::Crit
        };
        let uv_rect = kind.default_atlas_uv();

        let mut spawned = 0;
        let mut attempts = 0;
        while spawned < CRIT_COUNT && attempts < CRIT_COUNT * 8 {
            attempts += 1;
            let dx = self.next_f32() * 2.0 - 1.0;
            let dy = self.next_f32() * 2.0 - 1.0;
            let dz = self.next_f32() * 2.0 - 1.0;
            if dx * dx + dy * dy + dz * dz > 1.0 {
                continue;
            }

            // Exact `EntityParticleEmitter.java:33-36`:
            // x = posX + dx * width / 4, y = minY + height / 2 + dy * height / 4, z = posZ + dz * width / 4
            let px = center_bottom[0] + dx * (w * 0.25);
            let py = center_bottom[1] + h * 0.5 + dy * (h * 0.25);
            let pz = center_bottom[2] + dz * (w * 0.25);

            let base_vel = self.vanilla_entity_fx_velocity(0.0, 0.0, 0.0);
            let vel = [
                base_vel[0] * 0.1 + dx * 0.4,
                base_vel[1] * 0.1 + (dy + 0.2) * 0.4,
                base_vel[2] * 0.1 + dz * 0.4,
            ];

            let c = self.next_f32() * 0.3 + 0.6;
            let color = if magic {
                [c * 0.3, c * 0.8, c, 1.0]
            } else {
                [c, c, c, 1.0]
            };

            let scale = (self.next_f32() * 0.5 + 0.5) * 2.0 * 0.75;
            let max_age = ((6.0 / (self.next_f32() * 0.8 + 0.6)) as u32).max(1);

            self.push_particle(Particle {
                kind,
                pos: [px, py, pz],
                prev_pos: [px, py, pz],
                vel,
                uv_rect,
                color,
                scale,
                gravity: 0.02,
                drag: 0.70,
                age: 0,
                max_age,
            });
            spawned += 1;
        }
    }

    /// Spawns a single particle with explicit kind, position, velocity, RGBA color, and lifetime in ticks.
    pub fn spawn_generic(
        &mut self,
        kind: ParticleKind,
        pos: [f32; 3],
        vel: [f32; 3],
        color: [f32; 4],
        max_age: u32,
    ) {
        let (gravity, drag, scale) = kind.default_physics();
        self.push_particle(Particle {
            kind,
            pos,
            prev_pos: pos,
            vel,
            uv_rect: kind.default_atlas_uv(),
            color,
            scale,
            gravity,
            drag,
            age: 0,
            max_age,
        });
    }

    /// Advances all active particles by one 20 TPS tick (gravity, drag, age expiry).
    pub fn tick(&mut self) {
        if !self.particles.is_empty() {
            self.particles.retain_mut(Particle::tick);
            self.version = self.version.wrapping_add(1).max(1);
        }
    }

    /// Appends camera-facing billboard quads for all active particles into `verts` and `indices`.
    ///
    /// Each particle emits 4 [`ParticleVertex`] entries and 6 `u32` triangle indices in CCW
    /// front-facing order (assuming `cam_right × cam_up` points toward the camera).
    /// Positions are linearly interpolated between `prev_pos` and `pos` using `partial_ticks`.
    pub fn build_billboard_mesh(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        self.build_billboard_mesh_filtered(cam_right, cam_up, partial_ticks, verts, indices, |_| {
            true
        });
    }

    /// Appends camera-facing billboard quads ONLY for terrain-atlas particles
    /// (`ParticleKind::BlockCrack` — block-break and mining hit debris).
    ///
    /// Bind the terrain block atlas (`atlas_bg`) when drawing the resulting geometry.
    pub fn build_terrain_billboard_mesh(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        self.build_terrain_billboard_mesh_lit(
            cam_right,
            cam_up,
            partial_ticks,
            |_, _, _| [1.0, 1.0, 1.0],
            verts,
            indices,
        );
    }

    /// Lit variant of [`Self::build_terrain_billboard_mesh`], multiplying each vertex's RGB by
    /// `sample_light_rgb(px.floor() as i32, py.floor() as i32, pz.floor() as i32)`.
    pub fn build_terrain_billboard_mesh_lit<FLight>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        mut sample_light_rgb: FLight,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) where
        FLight: FnMut(i32, i32, i32) -> [f32; 3],
    {
        self.build_billboard_mesh_filtered_lit(
            cam_right,
            cam_up,
            partial_ticks,
            verts,
            indices,
            |p| p.kind.uses_terrain_atlas(),
            |p| {
                sample_light_rgb(
                    p.pos[0].floor() as i32,
                    p.pos[1].floor() as i32,
                    p.pos[2].floor() as i32,
                )
            },
        );
    }

    /// Appends camera-facing billboard quads ONLY for `particles.png` sprite-sheet particles
    /// (`Crit`, `MagicCrit`, `Smoke`, `Flame`, `Heart`, `WaterSplash`, `Portal`, `Explosion`).
    ///
    /// Bind `textures/particle/particles.png` when drawing the resulting geometry so
    /// `Crit`/`MagicCrit` are never drawn with the block terrain atlas.
    pub fn build_sheet_billboard_mesh(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        self.build_sheet_billboard_mesh_lit(
            cam_right,
            cam_up,
            partial_ticks,
            |_, _, _| [1.0, 1.0, 1.0],
            verts,
            indices,
        );
    }

    /// Lightmap-aware variant of [`Self::build_sheet_billboard_mesh`], multiplying each particle's
    /// RGB by `light_rgb_at(px, py, pz)` (keeping emissive `Flame` and `Portal` particles at
    /// `[1.0, 1.0, 1.0]`, matching vanilla 1.8.9 `getBrightnessForRender`) so `Crit` / `MagicCrit`
    /// bursts darken properly in caves.
    pub fn build_sheet_billboard_mesh_lit(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        mut light_rgb_at: impl FnMut(f32, f32, f32) -> [f32; 3],
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
    ) {
        self.build_billboard_mesh_filtered_lit(
            cam_right,
            cam_up,
            partial_ticks,
            verts,
            indices,
            |p| !p.kind.uses_terrain_atlas(),
            |p| {
                if matches!(p.kind, ParticleKind::Flame | ParticleKind::Portal) {
                    [1.0, 1.0, 1.0]
                } else {
                    light_rgb_at(p.pos[0], p.pos[1], p.pos[2])
                }
            },
        );
    }

    /// Single-pass lit billboard builder that routes both terrain-atlas (`BlockCrack`) and
    /// `particles.png` sheet particles into their respective buffers in ONE iteration over
    /// `self.particles` (zero duplicate scans or cache re-init).
    #[allow(clippy::too_many_arguments)]
    pub fn build_both_layers_lit<FLight>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        mut sample_light_rgb: FLight,
        terrain_verts: &mut Vec<ParticleVertex>,
        terrain_indices: &mut Vec<u32>,
        sheet_verts: &mut Vec<ParticleVertex>,
        sheet_indices: &mut Vec<u32>,
    ) where
        FLight: FnMut(i32, i32, i32) -> [f32; 3],
    {
        if self.particles.is_empty() {
            return;
        }
        let n = self.particles.len();
        if self.particles[0].kind.uses_terrain_atlas() {
            terrain_verts.reserve(n * 4);
            terrain_indices.reserve(n * 6);
        } else {
            sheet_verts.reserve(n * 4);
            sheet_indices.reserve(n * 6);
        }
        let t = partial_ticks.clamp(0.0, 1.0);
        let [rx_u, ry_u, rz_u] = cam_right;
        let [ux_u, uy_u, uz_u] = cam_up;
        let mut last_blk = [i32::MIN; 3];
        let mut last_light = [1.0f32; 3];
        let (slice_a, slice_b) = self.particles.as_slices();

        for slice in [slice_a, slice_b] {
            for p in slice {
                let is_terrain = p.kind.uses_terrain_atlas();
                let (verts, indices) = if is_terrain {
                    (&mut *terrain_verts, &mut *terrain_indices)
                } else {
                    (&mut *sheet_verts, &mut *sheet_indices)
                };
                let cx = p.prev_pos[0] + (p.pos[0] - p.prev_pos[0]) * t;
                let cy = p.prev_pos[1] + (p.pos[1] - p.prev_pos[1]) * t;
                let cz = p.prev_pos[2] + (p.pos[2] - p.prev_pos[2]) * t;
                let half = if is_terrain {
                    p.scale * 0.1
                } else {
                    p.render_half_size(t)
                };
                let rx = rx_u * half;
                let ry = ry_u * half;
                let rz = rz_u * half;
                let ux = ux_u * half;
                let uy = uy_u * half;
                let uz = uz_u * half;

                let light = if !is_terrain
                    && matches!(p.kind, ParticleKind::Flame | ParticleKind::Portal)
                {
                    [1.0, 1.0, 1.0]
                } else {
                    let bx = p.pos[0].floor() as i32;
                    let by = p.pos[1].floor() as i32;
                    let bz = p.pos[2].floor() as i32;
                    if [bx, by, bz] == last_blk {
                        last_light
                    } else {
                        let l = sample_light_rgb(bx, by, bz);
                        last_blk = [bx, by, bz];
                        last_light = l;
                        l
                    }
                };
                let color = [
                    p.color[0] * light[0],
                    p.color[1] * light[1],
                    p.color[2] * light[2],
                    p.color[3],
                ];
                let [u_min, v_min, u_max, v_max] = p.uv_rect;
                let base = verts.len() as u32;
                verts.extend_from_slice(&[
                    ParticleVertex {
                        pos: [cx - rx - ux, cy - ry - uy, cz - rz - uz],
                        uv: [u_min, v_max],
                        color,
                    },
                    ParticleVertex {
                        pos: [cx + rx - ux, cy + ry - uy, cz + rz - uz],
                        uv: [u_max, v_max],
                        color,
                    },
                    ParticleVertex {
                        pos: [cx + rx + ux, cy + ry + uy, cz + rz + uz],
                        uv: [u_max, v_min],
                        color,
                    },
                    ParticleVertex {
                        pos: [cx - rx + ux, cy - ry + uy, cz - rz + uz],
                        uv: [u_min, v_min],
                        color,
                    },
                ]);
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
    }

    /// Camera-independent, sub-tick-independent GPU-instanced particle builder (20 TPS cached).
    pub fn build_both_layers_gpu_instances<FLight>(
        &self,
        mut sample_light_rgb: FLight,
        terrain_out: &mut Vec<GpuParticleInstance>,
        sheet_out: &mut Vec<GpuParticleInstance>,
    ) where
        FLight: FnMut(i32, i32, i32) -> [f32; 3],
    {
        if self.particles.is_empty() {
            return;
        }
        let n = self.particles.len();
        if self.particles[0].kind.uses_terrain_atlas() {
            terrain_out.reserve(n);
        } else {
            sheet_out.reserve(n);
        }
        let mut last_blk = [i32::MIN; 3];
        let mut last_light = [1.0f32; 3];
        let (slice_a, slice_b) = self.particles.as_slices();
        for slice in [slice_a, slice_b] {
            for p in slice {
                let is_terrain = p.kind.uses_terrain_atlas();
                let (h0, h1) = if is_terrain {
                    let h = p.scale * 0.1;
                    (h, h)
                } else {
                    (p.render_half_size(0.0), p.render_half_size(1.0))
                };
                let light = if !is_terrain
                    && matches!(p.kind, ParticleKind::Flame | ParticleKind::Portal)
                {
                    [1.0, 1.0, 1.0]
                } else {
                    let bx = p.pos[0].floor() as i32;
                    let by = p.pos[1].floor() as i32;
                    let bz = p.pos[2].floor() as i32;
                    if [bx, by, bz] == last_blk {
                        last_light
                    } else {
                        let l = sample_light_rgb(bx, by, bz);
                        last_blk = [bx, by, bz];
                        last_light = l;
                        l
                    }
                };
                let inst = GpuParticleInstance {
                    prev_pos_scale0: [p.prev_pos[0], p.prev_pos[1], p.prev_pos[2], h0],
                    pos_scale1: [p.pos[0], p.pos[1], p.pos[2], h1],
                    uv_rect: p.uv_rect,
                    color0: [
                        p.color[0] * light[0],
                        p.color[1] * light[1],
                        p.color[2] * light[2],
                        p.color[3],
                    ],
                    extra: [p.color[3], 0.0, 0.0, 0.0],
                };
                if is_terrain {
                    terrain_out.push(inst);
                } else {
                    sheet_out.push(inst);
                }
            }
        }
    }

    /// Appends camera-facing billboard quads for particles matching `predicate`.
    ///
    /// Useful for separating terrain-atlas particles (`ParticleKind::BlockCrack`) from
    /// `particles.png` particles into distinct draw calls.
    pub fn build_billboard_mesh_filtered<F>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
        predicate: F,
    ) where
        F: FnMut(&Particle) -> bool,
    {
        self.build_billboard_mesh_filtered_lit(
            cam_right,
            cam_up,
            partial_ticks,
            verts,
            indices,
            predicate,
            |_| [1.0, 1.0, 1.0],
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn build_billboard_mesh_filtered_lit<FPred, FLight>(
        &self,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        partial_ticks: f32,
        verts: &mut Vec<ParticleVertex>,
        indices: &mut Vec<u32>,
        mut predicate: FPred,
        mut sample_light: FLight,
    ) where
        FPred: FnMut(&Particle) -> bool,
        FLight: FnMut(&Particle) -> [f32; 3],
    {
        let t = partial_ticks.clamp(0.0, 1.0);
        let right = Vec3::from(cam_right);
        let up = Vec3::from(cam_up);

        verts.reserve(self.particles.len() * 4);
        indices.reserve(self.particles.len() * 6);

        for p in &self.particles {
            if !predicate(p) {
                continue;
            }

            let center = Vec3::from(p.prev_pos).lerp(Vec3::from(p.pos), t);
            let half = p.render_half_size(t);
            let r = right * half;
            let u = up * half;

            let light = sample_light(p);
            let color = [
                p.color[0] * light[0],
                p.color[1] * light[1],
                p.color[2] * light[2],
                p.color[3],
            ];

            let [u_min, v_min, u_max, v_max] = p.uv_rect;
            let base = verts.len() as u32;

            // CCW quad: bottom-left -> bottom-right -> top-right -> top-left.
            verts.extend_from_slice(&[
                ParticleVertex {
                    pos: (center - r - u).to_array(),
                    uv: [u_min, v_max],
                    color,
                },
                ParticleVertex {
                    pos: (center + r - u).to_array(),
                    uv: [u_max, v_max],
                    color,
                },
                ParticleVertex {
                    pos: (center + r + u).to_array(),
                    uv: [u_max, v_min],
                    color,
                },
                ParticleVertex {
                    pos: (center - r + u).to_array(),
                    uv: [u_min, v_min],
                    color,
                },
            ]);

            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    #[inline]
    fn push_particle(&mut self, particle: Particle) {
        if let Some(i)=match particle.kind {
            ParticleKind::Crit=>Some(0),ParticleKind::MagicCrit=>Some(1),
            k if k.uses_terrain_atlas()=>Some(3),_=>None,
        } {
            self.spawn_remainder[i]+=self.spawn_percent[i].min(100);
            if self.spawn_remainder[i]<100 {return;}
            self.spawn_remainder[i]-=100;
        }
        if self.particles.len() >= MAX_PARTICLES {
            self.particles.pop_front();
        }
        self.particles.push_back(particle);
        self.version = self.version.wrapping_add(1).max(1);
    }

    /// Replicates `EntityFX(world, x, y, z, mx, my, mz)` velocity randomization.
    #[inline]
    fn vanilla_entity_fx_velocity(&mut self, mx: f32, my: f32, mz: f32) -> [f32; 3] {
        let vx = mx + (self.next_f32() * 2.0 - 1.0) * 0.4;
        let vy = my + (self.next_f32() * 2.0 - 1.0) * 0.4;
        let vz = mz + (self.next_f32() * 2.0 - 1.0) * 0.4;
        let speed = (self.next_f32() + self.next_f32() + 1.0) * 0.15;
        let len = (vx * vx + vy * vy + vz * vz).sqrt().max(1e-6);
        let scale = speed * 0.4 / len;
        [vx * scale, vy * scale + 0.1, vz * scale]
    }

    /// Replicates `EntityDiggingFX` random 1/4x1/4 sub-UV crop (`jitter in [0, 3)`).
    #[inline]
    fn random_sub_uv_crop(&mut self, tile_uv: [f32; 4]) -> [f32; 4] {
        let jx = self.next_f32() * 3.0;
        let jy = self.next_f32() * 3.0;
        let u_span = tile_uv[2] - tile_uv[0];
        let v_span = tile_uv[3] - tile_uv[1];
        [
            tile_uv[0] + u_span * (jx / 4.0),
            tile_uv[1] + v_span * (jy / 4.0),
            tile_uv[0] + u_span * ((jx + 1.0) / 4.0),
            tile_uv[1] + v_span * ((jy + 1.0) / 4.0),
        ]
    }

    /// Fast xorshift64* generator.
    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform `f32` in `[0.0, 1.0)`.
    #[inline]
    fn next_f32(&mut self) -> f32 {
        // Use top 24 bits for exact IEEE-754 f32 mantissa precision.
        ((self.next_u64() >> 40) as f32) * (1.0 / ((1u32 << 24) as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_vertex_pod_layout() {
        assert_eq!(std::mem::size_of::<ParticleVertex>(), 36);
        let v = ParticleVertex {
            pos: [1.0, 2.0, 3.0],
            uv: [0.25, 0.75],
            color: [1.0, 0.5, 0.25, 1.0],
        };
        let bytes = bytemuck::bytes_of(&v);
        assert_eq!(bytes.len(), 36);
    }

    #[test]
    fn block_break_spawns_subgrid_with_sub_uv_crops_and_vanilla_gravity() {
        let mut pool = ParticlePool::with_seed(42);
        let tile_uv = [0.25, 0.50, 0.50, 0.75];
        let tint = [0.5, 1.0, 0.5];
        pool.spawn_block_break([10.0, 64.0, -5.0], tile_uv, tint);

        assert_eq!(
            pool.len(),
            64,
            "expected full 4x4x4 = 64 debris particles, got {}",
            pool.len()
        );

        let expected_u_width = (tile_uv[2] - tile_uv[0]) * 0.25;
        let expected_v_height = (tile_uv[3] - tile_uv[1]) * 0.25;

        for p in pool.particles() {
            assert_eq!(p.kind, ParticleKind::BlockCrack);
            assert!((p.gravity - 0.04).abs() < 1e-6);
            assert!((p.drag - 0.98).abs() < 1e-6);
            // Position must lie inside the broken block volume.
            assert!(p.pos[0] > 10.0 && p.pos[0] < 11.0);
            assert!(p.pos[1] > 64.0 && p.pos[1] < 65.0);
            assert!(p.pos[2] > -5.0 && p.pos[2] < -4.0);
            // Sub-UV crop must lie strictly within tile_uv and be 1/4 x 1/4 of the tile.
            assert!(p.uv_rect[0] >= tile_uv[0] - 1e-6);
            assert!(p.uv_rect[1] >= tile_uv[1] - 1e-6);
            assert!(p.uv_rect[2] <= tile_uv[2] + 1e-6);
            assert!(p.uv_rect[3] <= tile_uv[3] + 1e-6);
            assert!(((p.uv_rect[2] - p.uv_rect[0]) - expected_u_width).abs() < 1e-5);
            assert!(((p.uv_rect[3] - p.uv_rect[1]) - expected_v_height).abs() < 1e-5);
            // Vanilla 0.6 * tint shading.
            assert!((p.color[0] - 0.3).abs() < 1e-6);
            assert!((p.color[1] - 0.6).abs() < 1e-6);
            assert!((p.color[2] - 0.3).abs() < 1e-6);
            assert!((p.color[3] - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn block_hit_spawns_two_to_three_sparks_on_face() {
        let mut pool = ParticlePool::with_seed(7);
        let tile_uv = [0.0, 0.0, 0.0625, 0.0625];
        pool.spawn_block_hit([4.0, 64.0, 8.0], [0.0, 1.0, 0.0], tile_uv, [1.0, 1.0, 1.0]);

        assert!(
            (2..=3).contains(&pool.len()),
            "expected 2..=3 hit sparks, got {}",
            pool.len()
        );
        for p in pool.particles() {
            assert_eq!(p.kind, ParticleKind::BlockCrack);
            // Top face (+Y) sparks spawn at y = 64 + 1.1 = 65.1.
            assert!((p.pos[1] - 65.1).abs() < 1e-5);
            assert!((p.gravity - 0.04).abs() < 1e-6);
        }
    }

    #[test]
    fn crit_burst_spawns_twelve_normal_and_magic_particles() {
        let mut pool = ParticlePool::with_seed(99);
        pool.spawn_crit_burst([0.0, 70.0, 0.0], false);
        assert_eq!(pool.len(), 12);
        assert!(pool.particles().all(|p| p.kind == ParticleKind::Crit));

        pool.clear();
        pool.spawn_crit_burst([0.0, 70.0, 0.0], true);
        assert_eq!(pool.len(), 12);
        for p in pool.particles() {
            assert_eq!(p.kind, ParticleKind::MagicCrit);
            // Sharpness crit tint has blue > green > red.
            assert!(p.color[2] > p.color[1]);
            assert!(p.color[1] > p.color[0]);
        }
    }

    #[test]
    fn tick_applies_gravity_drag_and_expires_particles() {
        let mut pool = ParticlePool::with_seed(1);
        pool.spawn_generic(
            ParticleKind::BlockCrack,
            [0.0, 10.0, 0.0],
            [1.0, 0.5, 0.0],
            [1.0, 1.0, 1.0, 1.0],
            5,
        );
        assert_eq!(pool.len(), 1);

        // Tick 1: vy = 0.5 - 0.04 = 0.46; pos = (1.0, 10.46, 0.0); vel *= 0.98.
        pool.tick();
        assert_eq!(pool.len(), 1);
        let p = pool.particles().next().unwrap();
        assert_eq!(p.age, 1);
        assert!((p.prev_pos[1] - 10.0).abs() < 1e-6);
        assert!((p.pos[0] - 1.0).abs() < 1e-6);
        assert!((p.pos[1] - 10.46).abs() < 1e-5);
        assert!((p.vel[0] - 0.98).abs() < 1e-5);
        assert!((p.vel[1] - 0.46 * 0.98).abs() < 1e-5);

        // Ticks 2..4: still alive; tick 5: age reaches max_age (5) -> expired.
        pool.tick();
        pool.tick();
        pool.tick();
        assert_eq!(pool.len(), 1);
        pool.tick();
        assert!(pool.is_empty());
    }

    #[test]
    fn block_break_particles_all_expire_within_vanilla_max_age() {
        let mut pool = ParticlePool::with_seed(1234);
        pool.spawn_block_break([0.0, 64.0, 0.0], [0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 1.0]);
        assert!(!pool.is_empty());

        // Vanilla EntityFX max_age <= 40 ticks.
        for _ in 0..45 {
            pool.tick();
        }
        assert!(pool.is_empty());
    }

    #[test]
    fn pool_enforces_4000_particle_cap_evicting_oldest() {
        let mut pool = ParticlePool::with_seed(5);
        for i in 0..(MAX_PARTICLES + 250) {
            pool.spawn_generic(
                ParticleKind::Smoke,
                [i as f32, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [1.0, 1.0, 1.0, 1.0],
                100,
            );
        }
        assert_eq!(pool.len(), MAX_PARTICLES);
        // Oldest 250 particles should have been evicted.
        let oldest = pool.particles().next().unwrap();
        assert!((oldest.pos[0] - 250.0).abs() < 1e-5);
    }

    #[test]
    fn billboard_mesh_generates_interpolated_camera_facing_quads() {
        let mut pool = ParticlePool::with_seed(3);
        pool.spawn_generic(
            ParticleKind::Flame,
            [0.0, 10.0, 0.0],
            [2.0, 0.0, 0.0],
            [1.0, 0.6, 0.1, 1.0],
            20,
        );
        // After 1 tick (Flame has gravity 0.0): prev_pos = (0, 10, 0), pos = (2, 10, 0).
        pool.tick();

        let mut verts = Vec::new();
        let mut indices = Vec::new();
        let cam_right = [1.0, 0.0, 0.0];
        let cam_up = [0.0, 1.0, 0.0];
        pool.build_billboard_mesh(cam_right, cam_up, 0.5, &mut verts, &mut indices);

        assert_eq!(verts.len(), 4);
        assert_eq!(indices, vec![0, 1, 2, 0, 2, 3]);

        // Center at partial_ticks = 0.5 should be (1.0, 10.0, 0.0).
        let avg_pos = verts
            .iter()
            .fold(Vec3::ZERO, |acc, v| acc + Vec3::from(v.pos))
            / 4.0;
        assert!((avg_pos - Vec3::new(1.0, 10.0, 0.0)).length() < 1e-5);

        // Verify CCW normal points along +Z (= cam_right x cam_up).
        let v0 = Vec3::from(verts[0].pos);
        let v1 = Vec3::from(verts[1].pos);
        let v2 = Vec3::from(verts[2].pos);
        let normal = (v1 - v0).cross(v2 - v0).normalize();
        assert!((normal - Vec3::Z).length() < 1e-5);

        // Verify quad width = 2 * (0.1 * scale) = 0.16 (Flame default scale = 0.8).
        let width = (v1 - v0).length();
        assert!((width - 0.16).abs() < 1e-5);
    }

    #[test]
    fn billboard_mesh_appends_multiple_particles_with_valid_indices() {
        let mut pool = ParticlePool::with_seed(11);
        pool.spawn_block_break([0.0, 0.0, 0.0], [0.0, 0.0, 0.25, 0.25], [1.0, 1.0, 1.0]);
        let count = pool.len();

        let mut verts = Vec::new();
        let mut indices = Vec::new();
        pool.build_billboard_mesh([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 1.0, &mut verts, &mut indices);

        assert_eq!(verts.len(), count * 4);
        assert_eq!(indices.len(), count * 6);
        assert!(indices.iter().all(|&idx| (idx as usize) < verts.len()));
    }

    #[test]
    fn crit_ticks_apply_color_fade_and_layer_filtering() {
        let mut pool = ParticlePool::with_seed(21);
        pool.spawn_generic(
            ParticleKind::Crit,
            [0.0, 5.0, 0.0],
            [1.0, 0.5, 0.0],
            [0.8, 0.8, 0.8, 1.0],
            10,
        );
        pool.spawn_generic(
            ParticleKind::BlockCrack,
            [2.0, 5.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0, 1.0],
            10,
        );

        pool.tick();
        let crit = pool
            .particles()
            .find(|p| p.kind == ParticleKind::Crit)
            .unwrap();
        assert!((crit.color[1] - 0.8 * 0.96).abs() < 1e-5);
        assert!((crit.color[2] - 0.8 * 0.90).abs() < 1e-5);
        assert!((crit.vel[0] - 0.70).abs() < 1e-5);
        assert!((crit.vel[1] - (0.5 * 0.70 - 0.02)).abs() < 1e-5);

        let mut terrain_verts = Vec::new();
        let mut terrain_indices = Vec::new();
        pool.build_billboard_mesh_filtered(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            1.0,
            &mut terrain_verts,
            &mut terrain_indices,
            |p| p.kind.uses_terrain_atlas(),
        );
        assert_eq!(terrain_verts.len(), 4);
        assert_eq!(terrain_indices.len(), 6);
    }

    #[test]
    fn particle_kind_physics_and_atlas_tiles_match_vanilla_189() {
        assert_eq!(ParticleKind::WaterSplash.default_atlas_uv(), atlas_tile_16(20));
        let mut pool = ParticlePool::with_seed(55);
        pool.spawn_generic(ParticleKind::Smoke, [0.0; 3], [0.0; 3], [1.0; 4], 10);
        pool.spawn_generic(ParticleKind::Flame, [0.0; 3], [0.0; 3], [1.0; 4], 10);
        pool.spawn_generic(ParticleKind::Heart, [0.0; 3], [0.0; 3], [1.0; 4], 10);
        pool.spawn_generic(ParticleKind::Explosion, [0.0; 3], [0.0; 3], [1.0; 4], 10);

        let smoke = pool.particles().find(|p| p.kind == ParticleKind::Smoke).unwrap();
        let flame = pool.particles().find(|p| p.kind == ParticleKind::Flame).unwrap();
        let heart = pool.particles().find(|p| p.kind == ParticleKind::Heart).unwrap();
        let explode = pool.particles().find(|p| p.kind == ParticleKind::Explosion).unwrap();
        assert!((smoke.drag - 0.96).abs() < 1e-6);
        assert!((flame.drag - 0.96).abs() < 1e-6);
        assert!((heart.drag - 0.86).abs() < 1e-6);
        assert!((explode.drag - 0.90).abs() < 1e-6);
    }

    #[test]
    fn terrain_and_sheet_billboard_meshes_strictly_separate_atlases() {
        let mut pool = ParticlePool::with_seed(77);
        pool.spawn_block_break([0.0, 64.0, 0.0], [0.25, 0.25, 0.5, 0.5], [1.0, 1.0, 1.0]);
        pool.spawn_crit_burst([1.0, 65.0, 1.0], false);
        pool.spawn_crit_burst([2.0, 65.0, 1.0], true);

        let mut terrain_v = Vec::new();
        let mut terrain_i = Vec::new();
        pool.build_terrain_billboard_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            1.0,
            &mut terrain_v,
            &mut terrain_i,
        );
        // Only the 64 BlockCrack particles are emitted to the terrain mesh.
        assert_eq!(terrain_v.len(), 64 * 4);
        assert_eq!(terrain_i.len(), 64 * 6);
        for v in &terrain_v {
            assert!((0.25 - 1e-6..=0.5 + 1e-6).contains(&v.uv[0]));
            assert!((0.25 - 1e-6..=0.5 + 1e-6).contains(&v.uv[1]));
        }

        let mut sheet_v = Vec::new();
        let mut sheet_i = Vec::new();
        pool.build_sheet_billboard_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            1.0,
            &mut sheet_v,
            &mut sheet_i,
        );
        // Only the 24 Crit + MagicCrit particles are emitted to the particles.png sheet mesh.
        assert_eq!(sheet_v.len(), 24 * 4);
        assert_eq!(sheet_i.len(), 24 * 6);
    }

    #[test]
    fn spawn_crit_burst_box_distributes_particles_within_entity_bounding_box() {
        let mut pool = ParticlePool::with_seed(88);
        // Chicken-sized entity: width = 0.4, height = 0.7, feet at y = 64.0.
        let base = [10.0, 64.0, -5.0];
        pool.spawn_crit_burst_box(base, 0.4, 0.7, false);
        assert_eq!(pool.len(), 16);
        for p in pool.particles() {
            assert_eq!(p.kind, ParticleKind::Crit);
            assert!((p.pos[0] - base[0]).abs() <= 0.4 * 0.25 + 1e-5);
            assert!(p.pos[1] >= base[1] + 0.7 * 0.25 - 1e-5 && p.pos[1] <= base[1] + 0.7 * 0.75 + 1e-5);
            assert!((p.pos[2] - base[2]).abs() <= 0.4 * 0.25 + 1e-5);
        }

        // Enderman-sized entity: width = 0.6, height = 2.9, feet at y = 64.0 (center at 65.45).
        pool.clear();
        pool.spawn_crit_burst_box(base, 0.6, 2.9, true);
        assert_eq!(pool.len(), 16);
        let mean_y = pool.particles().map(|p| p.pos[1]).sum::<f32>() / pool.len() as f32;
        assert!(
            mean_y > 65.0 && mean_y < 66.0,
            "enderman crit burst should center around y + 1.45, got mean_y={mean_y}"
        );
        for p in pool.particles() {
            assert_eq!(p.kind, ParticleKind::MagicCrit);
            assert!(p.pos[1] >= base[1] && p.pos[1] <= base[1] + 2.9);
        }
    }

    #[test]
    fn terrain_billboard_mesh_lit_multiplies_vertex_rgb_by_world_light() {
        let mut pool = ParticlePool::with_seed(91);
        pool.spawn_generic(
            ParticleKind::BlockCrack,
            [3.2, 64.8, -1.4],
            [0.0; 3],
            [0.6, 0.8, 1.0, 1.0],
            10,
        );
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        let mut sampled = None;
        pool.build_terrain_billboard_mesh_lit(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            |bx, by, bz| {
                sampled = Some((bx, by, bz));
                [0.5, 0.25, 0.1]
            },
            &mut verts,
            &mut indices,
        );
        assert_eq!(sampled, Some((3, 64, -2)));
        assert_eq!(verts.len(), 4);
        assert_eq!(indices.len(), 6);
        for v in &verts {
            assert!((v.color[0] - 0.3).abs() < 1e-6);
            assert!((v.color[1] - 0.2).abs() < 1e-6);
            assert!((v.color[2] - 0.1).abs() < 1e-6);
            assert!((v.color[3] - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn sheet_billboard_mesh_lit_darkens_crits_and_uses_vanilla_00624375_uv_span() {
        // Exact vanilla `EntityFX.java:132-134` 0.0624375 tile span (`1/16 - 0.0000625`).
        let crit_uv = ParticleKind::Crit.default_atlas_uv();
        let magic_uv = ParticleKind::MagicCrit.default_atlas_uv();
        assert!((crit_uv[0] - 1.0 / 16.0).abs() < 1e-7);
        assert!((crit_uv[1] - 4.0 / 16.0).abs() < 1e-7);
        assert!(((crit_uv[2] - crit_uv[0]) - 0.0624375).abs() < 1e-7);
        assert!(((crit_uv[3] - crit_uv[1]) - 0.0624375).abs() < 1e-7);
        assert!(((magic_uv[2] - magic_uv[0]) - 0.0624375).abs() < 1e-7);
        assert!(((magic_uv[3] - magic_uv[1]) - 0.0624375).abs() < 1e-7);

        let mut pool = ParticlePool::with_seed(92);
        pool.spawn_generic(
            ParticleKind::Crit,
            [2.5, 12.25, -4.75],
            [0.0; 3],
            [0.8, 0.8, 0.8, 1.0],
            10,
        );
        pool.spawn_generic(
            ParticleKind::Flame,
            [3.5, 12.25, -4.75],
            [0.0; 3],
            [1.0, 1.0, 1.0, 1.0],
            10,
        );

        let mut lit_v = Vec::new();
        let mut lit_i = Vec::new();
        let mut sampled = None;
        pool.build_sheet_billboard_mesh_lit(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            |x, y, z| {
                sampled = Some((x, y, z));
                [0.25, 0.5, 0.75]
            },
            &mut lit_v,
            &mut lit_i,
        );
        assert_eq!(sampled, Some((2.5, 12.25, -4.75)));
        assert_eq!(lit_v.len(), 8);
        assert_eq!(lit_i.len(), 12);
        // Crit (first quad) darkened by cave lightmap RGB.
        for v in &lit_v[0..4] {
            assert!((v.color[0] - 0.8 * 0.25).abs() < 1e-6);
            assert!((v.color[1] - 0.8 * 0.5).abs() < 1e-6);
            assert!((v.color[2] - 0.8 * 0.75).abs() < 1e-6);
            assert!((v.color[3] - 1.0).abs() < 1e-6);
        }
        // Flame (second quad) stays fullbright emissive.
        for v in &lit_v[4..8] {
            assert!((v.color[0] - 1.0).abs() < 1e-6);
            assert!((v.color[1] - 1.0).abs() < 1e-6);
            assert!((v.color[2] - 1.0).abs() < 1e-6);
        }

        // Unlit wrapper forwards `[1.0, 1.0, 1.0]`.
        let mut unlit_v = Vec::new();
        let mut unlit_i = Vec::new();
        pool.build_sheet_billboard_mesh(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
            &mut unlit_v,
            &mut unlit_i,
        );
        assert_eq!(unlit_v.len(), 8);
        assert!((unlit_v[0].color[0] - 0.8).abs() < 1e-6);
    }
}
