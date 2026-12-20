//! Optional player cosmetics. The input quads already carry limb pose, UV mirroring
//! and visibility, so we never reconstruct an animation from world coordinates.
use crate::EntityVertex;
use glam::{Mat4, Vec2, Vec3};

fn quad(
    v: &mut Vec<EntityVertex>,
    ix: &mut Vec<u32>,
    points: [Vec3; 4],
    uv: [[f32; 2]; 4],
    color: [f32; 4],
) {
    let n = (points[1] - points[0])
        .cross(points[3] - points[0])
        .normalize_or_zero();
    if n == Vec3::ZERO {
        return;
    }
    let base = v.len() as u32;
    for (p, uv) in points.into_iter().zip(uv) {
        v.push(EntityVertex {
            pos: p.to_array(),
            normal: n.to_array(),
            uv,
            color,
        });
    }
    ix.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// One bit per texel, computed only when a new skin arrives. The same mask
/// serves both arm widths, mirrored UVs, the paper doll and posed world models.
pub struct SkinMask([u64; 64]);

impl SkinMask {
    pub fn from_rgba(rgba: &[u8]) -> Option<Self> {
        if rgba.len() != 64 * 64 * 4 {
            return None;
        }
        let mut rows = [0; 64];
        for (row, pixels) in rows.iter_mut().zip(rgba.chunks_exact(64 * 4)) {
            for (x, pixel) in pixels.chunks_exact(4).enumerate() {
                *row |= u64::from(pixel[3] >= 26) << x;
            }
        }
        Some(Self(rows))
    }

    /// The box builder emits axis-aligned UVs, with both axes reversible.
    fn face(&self, uv: Vec2, du: Vec2, dv: Vec2, w: i32, h: i32) -> [u32; 18] {
        let start = (uv.min(uv + du + dv) * 64.).round().as_uvec2();
        let mut mask = [0; 18];
        if start.x > 64 - w as u32 || start.y > 64 - h as u32 {
            return mask;
        }
        let visible = (1u32 << w) - 1;
        for y in 0..h as usize {
            let bits = ((self.0[start.y as usize + y] >> start.x) as u32) & visible;
            let row = if dv.y < 0. { h as usize - y } else { y + 1 };
            mask[row] = if du.x < 0. {
                bits.reverse_bits() >> (31 - w)
            } else {
                bits << 1
            };
        }
        mask
    }
}

pub fn extrude_skin(
    v: &mut Vec<EntityVertex>,
    ix: &mut Vec<u32>,
    first: usize,
    rgba: &[u8],
    depth: f32,
) {
    if depth > 0.
        && let Some(skin) = SkinMask::from_rgba(rgba)
    {
        extrude_mask(v, ix, first, &skin, depth);
    }
}

/// Close only exposed edges of alpha-tested wear faces.
pub fn extrude_mask(
    v: &mut Vec<EntityVertex>,
    ix: &mut Vec<u32>,
    first: usize,
    skin: &SkinMask,
    depth: f32,
) {
    if depth <= 0. || first >= v.len() {
        return;
    }
    let end = v.len();
    let depth = depth.clamp(0., 1.);
    for start in (first..end).step_by(24) {
        if start + 24 > end {
            break;
        }
        let head = v[start..start + 24].iter().all(|p| p.uv[1] <= 0.25);
        let inflate = if head { 0.5 } else { 0.25 };
        // Expand each box continuously at the seams. The outer shell remains
        // a single textured surface, including semi-transparent pixels.
        let center = (Vec3::from(v[start].pos) + Vec3::from(v[start + 7].pos)) * 0.5;
        let mut axes = [Vec3::ZERO; 3];
        for (i, axis) in axes.iter_mut().enumerate() {
            *axis = Vec3::from(v[start + i * 8].normal);
        }
        let base = Vec3::from(v[start].pos);
        let span = (Vec3::from(v[start + 1].pos) - base).length();
        let pixels = (v[start + 1].uv[0] - v[start].uv[0]).abs() * 64.;
        let unit = span / (pixels + 2. * inflate);
        let lift = unit * 0.52 * depth;
        let thickness = unit * (inflate + 0.52 * depth + 0.025);
        for vert in &mut v[start..start + 24] {
            let p = Vec3::from(vert.pos);
            let mut delta = Vec3::ZERO;
            for axis in axes {
                delta += axis * (p - center).dot(axis).signum() * lift;
            }
            vert.pos = (p + delta).to_array();
        }
        for i in (start..start + 24).step_by(4) {
            let [a, b, _, d] = [v[i], v[i + 1], v[i + 2], v[i + 3]];
            let uv = Vec2::from(a.uv);
            let du = Vec2::from(b.uv) - uv;
            let dv = Vec2::from(d.uv) - uv;
            let w = (du.length() * 64.).round() as i32;
            let h = (dv.length() * 64.).round() as i32;
            if w <= 0 || h <= 0 || w > 16 || h > 16 {
                continue;
            }
            let dx = du / w as f32;
            let dy = dv / h as f32;
            let origin = Vec3::from(a.pos);
            let u = (Vec3::from(b.pos) - origin) / w as f32;
            let t = (Vec3::from(d.pos) - origin) / h as f32;
            let inward = -Vec3::from(a.normal) * thickness;
            let sample = |x: i32, y: i32| uv + dx * (x as f32 + 0.5) + dy * (y as f32 + 0.5);
            let mask = skin.face(uv, du, dv, w, h);
            for y in 0..h {
                let row = mask[y as usize + 1];
                let mut edges =
                    row & !(mask[y as usize] & mask[y as usize + 2] & (row << 1) & (row >> 1));
                while edges != 0 {
                    let bit = edges.trailing_zeros();
                    edges &= edges - 1;
                    let x = bit as i32 - 1;
                    let pixel = sample(x, y).to_array();
                    let p = origin + u * x as f32 + t * y as f32;
                    let corners = [p, p + u, p + u + t, p + t];
                    let neighbors = [mask[y as usize], row >> 1, mask[y as usize + 2], row << 1];
                    for j in 0..4 {
                        if neighbors[j] & (1 << bit) != 0 {
                            continue;
                        }
                        let (l, r) = (corners[j], corners[(j + 1) % 4]);
                        quad(v, ix, [l, l + inward, r + inward, r], [pixel; 4], a.color);
                    }
                }
            }
        }
    }
}

/// A pinned chain of unit-length strips in the vanilla cape coordinate frame.
/// The traveling curvature grows toward the free hem. Thickness follows the bend.
pub(crate) fn cloth(
    transform: Mat4,
    sneak: bool,
    phase: f32,
    strength: f32,
    speed: f32,
    v: &mut Vec<EntityVertex>,
    ix: &mut Vec<u32>,
) {
    let mut spine = [Vec3::ZERO; 17];
    let mut normal = [Vec3::Z; 17];
    let gain = strength.clamp(0., 1.);
    let speed = speed.clamp(0., 1.);

    for i in 1..=16 {
        let f = (i as f32 - 0.5) / 16.;
        let wave = (phase * 4.2 - 5.7 * f).sin() + 0.28 * (phase * 6.2 - 11. * f).sin();
        let angle = gain * f * (0.14 + (0.30 + 0.38 * speed) * wave) - 0.25 * f * speed;
        let (s, c) = angle.sin_cos();
        spine[i] = spine[i - 1] + Vec3::new(0., c, -s);
        normal[i] = Vec3::new(0., s, c);
    }
    // The 202 quads share just 204 positions. Evaluate each side of the
    // fabric once per grid point, keeping the per-face normals and UV seams.
    let mut grid = [Vec3::ZERO; 204];
    let offset = if sneak { Vec3::Y * 2. } else { Vec3::ZERO };
    for i in 0..=16 {
        let f = i as f32 / 16.;
        for col in 0..6 {
            let x = col as f32 * 2. - 5.;
            let ripple = gain * f * f * 0.5 * (x * 0.64 + phase * 4. - 3. * f).sin();
            let origin = offset + spine[i] + Vec3::X * x;
            for side in 0..2 {
                let local = origin + normal[i] * (ripple - side as f32);
                grid[i * 12 + col * 2 + side] = transform.transform_point3(local / 16.);
            }
        }
    }
    static FACES: std::sync::OnceLock<Vec<CapeFace>> = std::sync::OnceLock::new();
    let faces = FACES.get_or_init(cape_faces);
    v.reserve(faces.len() * 4);
    ix.reserve(faces.len() * 6);
    for face in faces {
        quad(
            v,
            ix,
            face.corners.map(|i| grid[i as usize]),
            face.uv,
            [1.; 4],
        );
    }
}

struct CapeFace {
    corners: [u8; 4],
    uv: [[f32; 2]; 4],
}

fn cape_faces() -> Vec<CapeFace> {
    let mut template = Vec::with_capacity(24);
    crate::armor_layers::new_cape_box(false).append_mesh(
        Mat4::IDENTITY,
        1.,
        [1.; 4],
        &mut template,
        &mut Vec::with_capacity(36),
    );
    let mut faces = Vec::with_capacity(202);
    for face in template.chunks_exact(4) {
        let p = Vec3::from(face[0].pos);
        let u = Vec3::from(face[1].pos) - p;
        let t = Vec3::from(face[3].pos) - p;
        let uv = Vec2::from(face[0].uv);
        let du = Vec2::from(face[1].uv) - uv;
        let dt = Vec2::from(face[3].uv) - uv;
        let nx = if u.x.abs() > 1. { 5 } else { 1 };
        let ny = if t.y.abs() > 1. { 16 } else { 1 };
        for row in 0..ny {
            for col in 0..nx {
                let mut corners = [0u8; 4];
                let mut coords = [[0.; 2]; 4];
                for (j, (a, b)) in [(0, 0), (1, 0), (1, 1), (0, 1)].into_iter().enumerate() {
                    let x = (col + a) as f32 / nx as f32;
                    let y = (row + b) as f32 / ny as f32;
                    let q = p + x * u + y * t;
                    let i = q.y.round().clamp(0., 16.) as usize;
                    let col = ((q.x + 5.) * 0.5).round() as usize;
                    corners[j] = (i * 12 + col * 2 + (-q.z).round() as usize) as u8;
                    coords[j] = (uv + du * x + dt * y).to_array();
                }
                faces.push(CapeFace {
                    corners,
                    uv: coords,
                });
            }
        }
    }
    faces
}

/// A local-only violet chevron weave. Never overrides an account cape.
pub fn valk_cape() -> Vec<u8> {
    let mut pixels = vec![0; 64 * 32 * 4];
    for y in 0i32..18 {
        for x in 0i32..22 {
            let u = (x % 11) - 1_i32;
            let col = if u < 0 || y == 0 || y == 17 {
                [58, 42, 99, 255]
            } else if (y - (10 - (u * 2 - 9).abs()) / 2 - 5).abs() <= 1 {
                [224, 215, 255, 255]
            } else if y == 15 || u == 0 || u == 9 {
                [152, 112, 245, 255]
            } else {
                [40 + y as u8 * 3, 27 + y as u8, 76 + y as u8 * 6, 255]
            };
            let index = (y as usize * 64 + x as usize) * 4;
            pixels[index..index + 4].copy_from_slice(&col);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        armor_layers::{CapePhysicsState, build_wavy_cape_mesh},
        biped,
        mobs::player,
    };

    #[test]
    fn one_pixel_has_four_walls_and_neighbors_share_an_edge() {
        for (count, walls) in [(0, 0), (1, 4), (2, 6)] {
            let mut pixels = [0; 64 * 64 * 4];
            for x in 41..41 + count {
                pixels[(9 * 64 + x) * 4 + 3] = 255;
            }
            let (mut v, mut ix) = (vec![], vec![]);
            player::build_player_mesh(
                [0.; 3],
                &player::PlayerAnimState {
                    head_only: true,
                    ..Default::default()
                },
                &mut v,
                &mut ix,
            );
            let base = v[0].pos;
            extrude_skin(&mut v, &mut ix, 24, &pixels, 1.);
            assert_eq!(v[0].pos, base);
            assert_eq!(v.len(), 48 + walls * 4);
            assert_eq!(ix.len(), 72 + walls * 6);
            assert!(ix.iter().all(|&i| (i as usize) < v.len()));
            assert!(v[48..].iter().all(|p| Vec3::from(p.normal).is_normalized()));
        }
    }

    #[test]
    fn cloak_pins_at_shoulders_and_bends_at_hem() {
        let state = CapePhysicsState::at_position([0.; 3], 0.);
        let build = |age_in_ticks, strength| {
            let mut v = vec![];
            let mut ix = vec![];
            build_wavy_cape_mesh(
                [0.; 3],
                &biped::PlayerAnimState {
                    age_in_ticks,
                    ..Default::default()
                },
                &state,
                1.,
                strength,
                &mut v,
                &mut ix,
            );
            assert_eq!(ix.len(), v.len() / 4 * 6);
            v
        };
        assert_eq!(build(0., 0.).len(), 24);
        let a = build(0., 1.);
        let b = build(9., 1.);
        assert_eq!(a.len(), 202 * 4);
        assert_eq!(a[0].pos, b[0].pos);
        assert!(Vec3::from(a[63].pos).distance(Vec3::from(b[63].pos)) > 0.02);
        assert!(a.iter().all(|p| Vec3::from(p.normal).is_normalized()));
    }
}
