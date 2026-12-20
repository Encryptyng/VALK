//! Short-range visibility bake for Nightfall. Only the loading worker needs
//! the voxel mask. The retained GPU mesh holds diffuse RGB and light response.
use super::model;
use glam::{Vec3, vec3};
use valkyria_models::EntityVertex;

#[derive(Clone, Copy)]
pub(super) struct Flame {
    pub gain: f32,
    pub sway: f32,
    pub village: [f32; 2],
}
impl Flame {
    pub fn at(t: f32) -> Self {
        let sway =
            0.59 * (t * 2.39).sin() + 0.27 * (t * 4.73 + 1.6).sin() + 0.14 * (t * 8.15).sin();
        Self {
            gain: 1.
                + 0.118 * (t * 3.4).sin()
                + 0.052 * (t * 7.37).sin()
                + 0.031 * (t * 12.23 + 0.6).sin(),
            sway,
            village: [
                1. + 0.083 * (t * 2.38).sin() + 0.035 * (t * 5.77).cos(),
                1. + 0.088 * (t * 3.07 + 0.91).sin() + 0.03 * (t * 6.82).cos(),
            ],
        }
    }
    pub fn offset(self) -> Vec3 {
        SWING * self.sway
    }
    pub fn uniforms(self) -> [f32; 4] {
        [
            self.gain,
            self.sway * self.gain,
            self.village[0],
            self.village[1],
        ]
    }
    pub fn distant(self, pos: Vec3) -> f32 {
        self.village[0] + (self.village[1] - self.village[0]) * zone(pos)
    }
}
const SWING: Vec3 = vec3(0.012, 0.036, -0.036);
pub(super) fn zone(pos: Vec3) -> f32 {
    ((pos.x * 0.147 + pos.z * 0.069).rem_euclid(2.) - 1.).abs()
}

// Fixed memory, cell size one skin texel or smaller. Store just surfaces,
// including cutouts rather than the bounding boxes of leaves and flowers.
const W: usize = 160;
const H: usize = 96;
const D: usize = 128;
pub(super) struct Visibility {
    cells: Vec<u8>,
    origin: Vec3,
    lamp: Vec3,
    budget: usize,
    scale: f32,
    fast: bool,
}
impl Visibility {
    pub fn new(lamp: Vec3, player: Option<(Vec3, f32)>, fast: bool) -> Self {
        let scale = if fast { 24. } else { 40. };
        let mut mask = Self {
            cells: vec![0; W * H * D],
            origin: lamp - vec3(2.94, 0.62, 1.58),
            lamp,
            budget: 550_000,
            scale,
            fast,
        };
        // Same articulated mesh as the visible player, in the resting pose.
        if let Some((seat, yaw)) = player {
            let player = model::seated(seat, yaw, 0., false, 0, lamp);
            mask.add_quads(&player.verts, None, 255);
        }
        mask
    }
    fn grid(&self, p: Vec3) -> Vec3 {
        (p - self.origin) * self.scale
    }
    fn index(p: Vec3) -> Option<usize> {
        if p.x >= 0. && p.x < W as f32 && p.y >= 0. && p.y < H as f32 && p.z >= 0. && p.z < D as f32
        {
            Some(p.x as usize + W * (p.z as usize + D * p.y as usize))
        } else {
            None
        }
    }
    pub fn add_quads(&mut self, verts: &[EntityVertex], rgba: Option<&[u8]>, opacity: u8) {
        for q in verts.chunks_exact(4) {
            let a = self.grid(q[0].pos.into());
            let b = self.grid(q[1].pos.into());
            let c = self.grid(q[3].pos.into());
            let d = b + c - a;
            let lo = a.min(b).min(c).min(d);
            let hi = a.max(b).max(c).max(d);
            if lo.x >= W as f32 || lo.y >= H as f32 || lo.z >= D as f32 || hi.min_element() < 0. {
                continue;
            }
            let dx = b - a;
            let dy = c - a;
            let count = |v: Vec3| (v.length() * 1.23).ceil().clamp(1., 192.) as usize;
            let (w, h) = (count(dx), count(dy));
            if (w + 1) * (h + 1) > self.budget {
                continue;
            }
            self.budget -= (w + 1) * (h + 1);
            for j in 0..=h {
                let v = j as f32 / h as f32;
                let start = a + dy * v;
                for i in 0..=w {
                    let u = i as f32 / w as f32;
                    let Some(idx) = Self::index(start + dx * u) else {
                        continue;
                    };
                    if let Some(buf) = rgba {
                        let texel = |k: usize| {
                            let s = q[0].uv[k];
                            ((s + (q[1].uv[k] - s) * u + (q[3].uv[k] - s) * v) * 256.)
                                .clamp(0., 255.) as usize
                        };
                        if buf[(texel(0) + texel(1) * 256) * 4 + 3] < 64 {
                            continue;
                        }
                    }
                    self.cells[idx] = self.cells[idx].max(opacity);
                }
            }
        }
    }
    fn ray(&self, start: Vec3, delta: Vec3) -> f32 {
        let mut p = self.grid(start);
        let len = (delta.abs().max_element() * self.scale * 1.12)
            .ceil()
            .max(1.);
        let step = delta * (self.scale / len);
        let mut blocked = 0u8;
        for _ in 0..(len as usize).min(180) {
            let Some(i) = Self::index(p) else { break };
            blocked = blocked.max(self.cells[i]);
            if blocked == 255 {
                return 0.;
            }
            p += step;
        }
        1. - blocked as f32 / 255.
    }
    // Ambient contact occlusion and light from two extremes of the same
    // flame. Interpolating the two amplitudes moves the penumbra for free.
    pub fn shade(
        &self,
        v: &mut EntityVertex,
        p: Vec3,
        n: Vec3,
        base: Vec3,
        tint: Vec3,
        plane: bool,
    ) {
        let delta = self.lamp - p;
        let r2 = delta.length_squared();
        if r2 > 7.5 {
            v.color = (base * tint).extend(0.).to_array();
            v.normal = [0.; 3];
            return;
        }
        let start = p + n * (1.16 / self.scale);
        let axis = if n.y.abs() > 0.8 { Vec3::X } else { Vec3::Y };
        let u = n.cross(axis).normalize_or_zero();
        let w = n.cross(u);
        let mut ao = 1.;
        if !plane {
            for tangent in [u, -u, w, -w] {
                ao -= 0.128 * (1. - self.ray(start, tangent * 0.107 + n * 0.04));
            }
        }
        let to_moon = vec3(-0.022, 0.283, -1.);
        let moon = self.ray(start, to_moon * 1.76);
        let shade = ao * (0.59 + 0.41 * moon);
        let response = |offset: Vec3| {
            let dir = delta + offset;
            let facing = n.dot(dir.normalize_or_zero());
            let direct = if plane { facing.abs() } else { facing.max(0.) };
            let mut vis = self.ray(start, dir - (start - p));
            if !self.fast && (vis < 1. || direct > 0.02) {
                let spread = vec3(0.014, 0.063, 0.059);
                vis = (vis * 2.
                    + self.ray(start, dir + spread - (start - p))
                    + self.ray(start, dir - spread - (start - p)))
                    * 0.25;
            }
            // Indirect bounce remains visible in full shadow.
            (0.122 * ao + (0.178 + 0.76 * direct) * vis) / (0.335 + dir.length_squared() * 2.02)
        };
        let lo = response(-SWING);
        let hi = response(SWING);
        let warmth = vec3(1.71, 0.746, 0.224) * (lo + hi) * 0.5 * tint;
        let slope = ((hi - lo) / (hi + lo).max(0.001)).clamp(-0.63, 0.63);
        v.color = (base * shade * tint + warmth).extend(slope).to_array();
        v.normal = warmth.to_array();
    }
}

// Smooth only the baked coefficients, preserving the original tile, UVs and hard
// face boundaries. Weight the slope by intensity to avoid dark-edge flashes.
pub(super) fn soften(grid: &mut [EntityVertex], width: usize) {
    if grid.len() < 12 {
        return;
    }
    let copy = grid.to_vec();
    for (i, v) in grid.iter_mut().enumerate() {
        let x = i % width;
        let mut energy = Vec3::ZERO;
        let mut steady = Vec3::ZERO;
        let mut shift = 0.;
        let mut sum = 0.;
        for j in [i.wrapping_sub(width), i, i + width] {
            if j >= copy.len() {
                continue;
            }
            for k in j - usize::from(x > 0)..=j + usize::from(x + 1 < width) {
                let w = if k == i {
                    4.
                } else if j == i || k == j {
                    2.
                } else {
                    1.
                };
                let q = &copy[k];
                let rgb = Vec3::from_array(q.normal);
                steady += Vec3::from_slice(&q.color) * w;
                energy += rgb * w;
                shift += q.color[3] * rgb.x * w;
                sum += w;
            }
        }
        v.normal = (energy / sum).to_array();
        v.color = (steady / sum)
            .extend(shift / energy.x.max(0.0001))
            .to_array();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn vertex() -> EntityVertex {
        EntityVertex {
            pos: [0.; 3],
            uv: [0.; 2],
            normal: [0.; 3],
            color: [1.; 4],
        }
    }
    #[test]
    fn caster_blocks_lamp_but_clear_texels_pass_light() {
        for fast in [false, true] {
            let mut mask = Visibility::new(Vec3::ZERO, None, fast);
            let mut quad = [vertex(); 4];
            for (v, (y, z)) in
                quad.iter_mut()
                    .zip([(-0.31, -0.35), (-0.31, 0.35), (0.31, 0.35), (0.31, -0.35)])
            {
                v.pos = [-0.45, y, z];
            }
            let probe = |mask: &Visibility| {
                let mut v = vertex();
                mask.shade(&mut v, -Vec3::X, Vec3::X, Vec3::ZERO, Vec3::ONE, false);
                v.normal[0]
            };
            let initial = probe(&mask);
            mask.add_quads(&quad, Some(&vec![0; 256 * 256 * 4]), 255);
            assert_eq!(initial, probe(&mask));
            mask.add_quads(&quad, None, 255);
            assert!(probe(&mask) < initial * 0.25);
        }
    }
    #[test]
    fn animation_is_bounded_and_filter_preserves_flat_light() {
        for i in 0..1800 {
            let f = Flame::at(i as f32 / 60.);
            let [gain, swing, a, b] = f.uniforms();
            assert!(gain - swing.abs() * 0.63 > 0.);
            assert!((0.86..1.14).contains(&a) && (0.86..1.14).contains(&b));
        }
        let mut v = vertex();
        v.normal = [0.6, 0.3, 0.2];
        v.color[3] = -0.15;
        let mut grid = [v; 20];
        soften(&mut grid, 5);
        assert!(
            grid.iter()
                .all(|q| (q.color[3] + 0.15).abs() < 0.0001 && (q.normal[0] - 0.6).abs() < 0.0001)
        );
    }
}
