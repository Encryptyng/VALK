//! Small outdoor tree, gifts and eave lights. The solid geometry is retained between frames.
use super::{LOG, PINE, SNOW, sprite, state, valley};
use glam::{Vec3, vec3};
use valkyria_models::EntityVertex;
use valkyria_render::{
    EntityBatchTexture, FrameExtras, LitEntityBatch, RetainedLitDraw, RetainedLitEntityPack,
};
use valkyria_world::ClientWorld;
use std::sync::{Arc, LazyLock};

const X: i32 = 19;
const Z: i32 = -25;
const BASE: i32 = 63;
const TIERS: [(i32, i32, i32); 5] = [(2, 5, 6), (5, 4, 9), (8, 3, 12), (11, 2, 14), (13, 1, 15)];
const GOLD: Vec3 = vec3(1., 0.73, 0.16);
const RUBY: Vec3 = vec3(0.88, 0.095, 0.045);
const AQUA: Vec3 = vec3(0.27, 0.71, 0.64);
const LIGHTS: [Vec3; 5] = [GOLD, RUBY, GOLD, AQUA, vec3(1., 0.88, 0.55)];

fn radius(layer: i32) -> i32 {
    TIERS
        .iter()
        .filter(|&&(bottom, _, top)| (bottom..=top).contains(&layer))
        .map(|&(bottom, r, top)| (r - (layer - bottom) * r / (top - bottom + 1)).max(1))
        .max()
        .unwrap_or(0)
}

pub(super) fn plant(world: &mut ClientWorld) {
    for x in -1..=1 {
        for z in -1..=1 {
            for y in 0..=4 {
                world.set_block(X + x, BASE + y, Z + z, LOG);
            }
        }
    }
    // A hollow, scalloped crown. Close the exposed undersides on each setback.
    for layer in 2..=15 {
        let r = radius(layer);
        let above = radius(layer + 1);
        let inner = (r - 2).min(radius(layer - 1)).min(above).max(0);
        for x in -r..=r {
            for z in -r..=r {
                let d = x * x + z * z;
                if d > r * r + r || d < inner.pow(2) {
                    continue;
                }
                let y = BASE + layer;
                world.set_block(X + x, y, Z + z, PINE);
                if d > above.pow(2) + above && super::noise(x + layer, z) % 5 != 0 {
                    world.set_block(X + x, y + 1, Z + z, state(78, 0));
                }
            }
        }
    }
    world.set_block(X, BASE + 16, Z, SNOW);
}

struct Decorations {
    mesh: RetainedLitEntityPack,
    bulbs: Vec<(Vec3, Vec3)>,
    star: Vec3,
}

static TREE: LazyLock<Decorations> = LazyLock::new(build);

pub(super) fn glow_count() -> usize {
    TREE.bulbs.len() + 1
}

#[derive(Default)]
struct Mesh {
    verts: Vec<EntityVertex>,
    indices: Vec<u32>,
}

impl Mesh {
    fn block(&mut self, center: Vec3, size: Vec3, tint: Vec3) {
        let half = size * 0.5;
        // Solid trim is also visible from the second camera in the launcher.
        for (face, u, v, shade) in [
            (Vec3::Z, Vec3::X, Vec3::Y, 1.),
            (Vec3::X, -Vec3::Z, Vec3::Y, 0.72),
            (-Vec3::X, Vec3::Z, Vec3::Y, 0.86),
            (-Vec3::Z, -Vec3::X, Vec3::Y, 0.65),
            (Vec3::Y, Vec3::X, -Vec3::Z, 1.14),
            (-Vec3::Y, Vec3::X, Vec3::Z, 0.55),
        ] {
            let start = self.verts.len() as u32;
            for (a, b) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                self.verts.push(EntityVertex {
                    pos: (center + half * (face + u * a + v * b)).to_array(),
                    normal: face.to_array(),
                    uv: [0.5; 2],
                    color: (tint * shade).extend(1.).to_array(),
                });
            }
            self.indices
                .extend([start, start + 1, start + 2, start, start + 2, start + 3]);
        }
    }

    fn gift(&mut self, at: Vec3, size: f32, wrap: Vec3, ribbon: Vec3) {
        let center = at + Vec3::Y * (size * 0.5);
        self.block(center, Vec3::splat(size), wrap);
        self.block(
            center + Vec3::Y * (0.39 * size),
            vec3(1.05, 0.2, 1.05) * size,
            wrap * 1.1,
        );
        self.block(center, vec3(1.07, 1.03, 0.16) * size, ribbon);
        self.block(center, vec3(0.16, 1.04, 1.07) * size, ribbon);
        for side in [-1., 1.] {
            self.block(
                center + vec3(0.14 * side, 0.6, 0.) * size,
                vec3(0.2, 0.16, 0.18) * size,
                ribbon,
            );
        }
    }
}

fn build() -> Decorations {
    let mut mesh = Mesh::default();
    let mut bulbs = Vec::new();
    let origin = vec3(X as f32 + 0.5, BASE as f32, Z as f32 + 0.5);
    // The camera sees the front half of each garland. The wire hangs
    // in shallow arcs; baubles and bulbs sit just outside the snowy tips.
    for (tier, &(bottom, r, _)) in TIERS.iter().enumerate() {
        let radius = r as f32 + 0.87;
        let steps = (radius * 9.).ceil() as usize;
        let swags = (r / 3).max(2) as f32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let (sin, cos) = (-1.10 + t * 3.23).sin_cos();
            let radial = vec3(sin, 0., cos);
            let sag = (t * swags * std::f32::consts::TAU).cos();
            let at = origin + radial * radius + Vec3::Y * (bottom as f32 + 0.46 + sag * 0.35);
            mesh.block(at, vec3(0.38, 0.072, 0.38), GOLD * 0.35);
            if i % 3 == 0 {
                let color = LIGHTS[(i / 3 + tier * 2) % LIGHTS.len()];
                let bulb = at + radial * 0.19 - Vec3::Y * 0.18;
                mesh.block(bulb, Vec3::splat(0.26), color.lerp(Vec3::ONE, 0.35));
                bulbs.push((bulb + radial * 0.4, color));
            }
            if i % 10 == 5 && r >= 4 {
                let tint = [RUBY, GOLD, AQUA, RUBY][(tier + i / 10) % 4];
                let bauble = at - Vec3::Y * 0.72;
                mesh.block(bauble + Vec3::Y * 0.38, vec3(0.1, 0.48, 0.1), GOLD);
                mesh.block(bauble, Vec3::splat(0.53), tint);
                mesh.block(
                    bauble + vec3(-0.1, 0.11, 0.28),
                    Vec3::splat(0.09),
                    Vec3::ONE,
                );
            }
        }
    }

    // Timber posts end at the base of each framed lantern.
    let iron = vec3(0.10, 0.07, 0.085);
    let bronze = vec3(0.40, 0.19, 0.065);
    for &(x, y, z) in super::frost::POSTS {
        let c = vec3(x as f32 + 0.5, y as f32 + 2., z as f32 + 0.5);
        for (h, w, thick, tint) in [
            (0.01, 1.14, 0.14, iron),
            (0.14, 0.87, 0.14, bronze),
            (1.05, 1.12, 0.14, iron),
            (1.19, 0.86, 0.16, bronze),
            (1.32, 0.64, 0.14, vec3(0.65, 0.71, 0.87)),
        ] {
            mesh.block(c + Vec3::Y * h, vec3(w, thick, w), tint);
        }
        mesh.block(
            c + Vec3::Y * 0.594,
            vec3(0.68, 0.82, 0.68),
            vec3(1., 0.59, 0.14),
        );
        for a in [-1., 1.] {
            for b in [-1., 1.] {
                mesh.block(
                    c + vec3(a * 0.35, 0.59, b * 0.35),
                    vec3(0.086, 0.83, 0.086),
                    iron,
                );
            }
            mesh.block(
                c + vec3(0., 0.57, a * 0.35),
                vec3(0.25, 0.45, 0.022),
                vec3(1., 0.89, 0.51),
            );
            mesh.block(
                c + vec3(a * 0.35, 0.57, 0.),
                vec3(0.022, 0.45, 0.25),
                vec3(1., 0.89, 0.51),
            );
        }
    }
    // Warm white fairy lights pinned to the timber fascia.
    for (x0, x1, z, y) in [
        (-18, -10, -28, 71),
        (-10, -2, -28, 71),
        (0, 5, -22, 69),
        (5, 8, -22, 69),
    ] {
        let steps = (x1 - x0) * 6;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let wire = vec3(
                x0 as f32 + 0.5 + i as f32 / 6.,
                y as f32 + 0.48 - 3.4 * t * (1. - t),
                z as f32 + 0.08,
            );
            mesh.block(wire, vec3(0.18, 0.055, 0.055), vec3(0.23, 0.13, 0.055));
            if i % 5 == 1 {
                let b = wire - Vec3::Y * 0.13;
                let color = vec3(1., 0.46, 0.09);
                mesh.block(b, Vec3::splat(0.17), vec3(1., 0.9, 0.53));
                bulbs.push((b + Vec3::Z * 0.15, color));
            }
        }
    }
    // Thin muntins and berry boxes stand proud of the full glass blocks.
    let wood = vec3(0.15, 0.077, 0.055);
    for (x, y) in [(-13.5, 66.), (-5.5, 66.), (-9.5, 73.)] {
        let sill = vec3(x, y, -29.89);
        for i in [-1.5, 1.5] {
            mesh.block(sill + vec3(i, 2., 0.), vec3(0.15, 4., 0.19), wood);
        }
        mesh.block(sill + vec3(0., 2.55, 0.), vec3(5., 0.16, 0.2), wood);
        mesh.block(sill + vec3(0., -0.18, 0.45), vec3(5.2, 0.38, 0.96), wood);
        for i in 0..15 {
            let at = sill + vec3(i as f32 * 0.32 - 2.24, 0.095, 0.73);
            mesh.block(at, vec3(0.38, 0.34, 0.55), vec3(0.04, 0.17, 0.105));
            if i % 4 == 0 {
                mesh.block(at + vec3(0., 0.10, 0.26), Vec3::splat(0.18), RUBY);
            }
            if i % 4 != 0 {
                mesh.block(
                    at + Vec3::Y * 0.2,
                    vec3(0.33, 0.09, 0.57),
                    vec3(0.66, 0.69, 0.85),
                );
            }
        }
    }
    // A wreath around the loft lamp and a little ribbon below it.
    for i in 0..20 {
        let (s, c) = (i as f32 * std::f32::consts::TAU / 20.).sin_cos();
        let pos = vec3(-9.5 + s, 78.55 + c, -28.85);
        mesh.block(pos, Vec3::splat(0.4), vec3(0.045, 0.22, 0.115));
        if i % 3 == 0 {
            mesh.block(pos + Vec3::Z * 0.23, Vec3::splat(0.15), RUBY);
        }
    }
    for i in [-1., 1.] {
        mesh.block(
            vec3(-9.5 + i * 0.25, 77.54, -28.52),
            vec3(0.46, 0.36, 0.20),
            RUBY,
        );
    }
    // Tiny warm bulbs follow both slopes of the front gable.
    for side in [-1., 1.] {
        for i in 0..=17 {
            let k = i as f32 * 0.51;
            let bulb = vec3(-9.5 + side * k, 80.9 - k, -27.91);
            mesh.block(bulb, Vec3::splat(0.15), vec3(1., 0.82, 0.42));
            bulbs.push((bulb + Vec3::Z * 0.1, vec3(1., 0.44, 0.11)));
        }
        for i in 0..13 {
            let tip = vec3(-0.2 + i as f32 * 0.72, 68.98, -21.95);
            let len = 0.15 + (i as f32 * 2.7).sin().abs() * 0.49;
            mesh.block(
                tip - Vec3::Y * len * 0.5,
                vec3(0.085, len, 0.1),
                vec3(0.47, 0.61, 0.8),
            );
        }
    }
    let star = origin + Vec3::Y * 17.8;
    mesh.block(star - Vec3::Y * 0.7, vec3(0.12, 1.5, 0.12), GOLD);
    for (row, pixels) in [
        "....*....",
        "....*....",
        "...***...",
        "*********",
        ".*******.",
        "..*****..",
        "..**.**..",
        ".*.....*.",
    ]
    .iter()
    .enumerate()
    {
        for (col, pixel) in pixels.bytes().enumerate() {
            if pixel == b'*' {
                let offset = vec3(col as f32 - 4., 3.5 - row as f32, 0.);
                let color = if offset.length() < 2.2 {
                    vec3(1., 1., 0.62)
                } else {
                    GOLD
                };
                mesh.block(star + offset * 0.29, vec3(0.30, 0.30, 0.34), color);
            }
        }
    }

    for (x, z, size, color, ribbon) in [
        (-1.1, 1.52, 0.82, RUBY, GOLD),
        (-0.12, 1.88, 0.58, AQUA, Vec3::ONE),
        (1.42, 0.91, 0.73, vec3(0.42, 0.25, 0.82), GOLD),
        (1.03, 1.88, 0.48, GOLD, RUBY),
    ] {
        mesh.gift(
            origin + vec3(x * 1.6, 0., z * 2.45),
            size * 1.85,
            color,
            ribbon,
        );
        mesh.gift(
            origin + vec3(3. + x * 1.6, 0., z * 2.45 + 2.4),
            size * 1.1,
            ribbon,
            color,
        );
    }
    let draw = RetainedLitDraw {
        texture: EntityBatchTexture::CachedPlayerSkin(valley::GLOW),
        block_light: 15,
        sky_light: 15,
        translucent: false,
        additive: false,
        fullbright: true,
        unshaded: true,
        first_index: 0,
        index_count: mesh.indices.len() as u32,
        vertex_offset: 0,
    };
    Decorations {
        mesh: RetainedLitEntityPack {
            version: u64::from_be_bytes(*b"FrostXms"),
            verts: Arc::new(mesh.verts),
            indices: Arc::new(mesh.indices),
            draws: Arc::new(vec![draw]),
        },
        bulbs,
        star,
    }
}

pub(super) fn draw(frame: &mut FrameExtras, glow: &mut LitEntityBatch, time: f32) {
    let tree = &*TREE;
    frame.retained_lit_entities = Some(tree.mesh.clone());
    valley::quad(
        &mut frame.shadow_verts,
        &mut frame.shadow_indices,
        vec3(X as f32 + 0.5, BASE as f32 + 0.012, Z as f32 + 1.),
        Vec3::X * 5.,
        Vec3::Z * 5.,
        [1., 1.],
        0.42,
    );
    for (x, y, z, w, d) in [
        (-9., 64.02, -29., 11., 6.),
        (3., 63.02, -22., 9., 4.),
        (-5., 63.02, -13., 4., 5.),
        (15., 65.02, 6., 5., 4.),
    ] {
        valley::quad(
            &mut frame.shadow_verts,
            &mut frame.shadow_indices,
            vec3(x, y, z),
            Vec3::X * w,
            Vec3::Z * d,
            [1., 1.],
            0.44,
        );
    }
    sprite(
        glow,
        tree.star + vec3(0.43, 0., 0.79),
        Vec3::X * 3.5,
        -Vec3::Y * 3.5,
        [0.66, 0.41, 0.08, 1.],
        true,
    );
    for (i, &(position, color)) in tree.bulbs.iter().enumerate() {
        let intensity = 0.53 + 0.24 * (time * 2.7 + i as f32 * 1.71).sin();
        sprite(
            glow,
            position,
            Vec3::X * 0.91,
            -Vec3::Y * 0.97,
            (color * intensity).extend(1.).to_array(),
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lights_twinkle_without_rebuilding_the_cabin_decorations() {
        let scene = |t| {
            let mut frame = FrameExtras::default();
            let mut glow = LitEntityBatch::opaque(
                EntityBatchTexture::CachedPlayerSkin(valley::GLOW),
                Vec::new(),
                Vec::new(),
                15,
                15,
            );
            draw(&mut frame, &mut glow, t);
            assert_eq!(glow.verts.len(), glow_count() * 4);
            let pack = frame.retained_lit_entities.unwrap();
            (pack.verts, glow)
        };
        let (tree, x) = scene(0.);
        let (next, y) = scene(1.);
        assert!(Arc::ptr_eq(&tree, &next));
        assert_eq!(x.verts.last().unwrap().pos, y.verts.last().unwrap().pos);
        assert_ne!(x.verts.last().unwrap().color, y.verts.last().unwrap().color);
    }
}
