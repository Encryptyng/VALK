//! WorldGenBigTree. A large oak takes one nextLong from the decorator,
//! then uses its private Random for all foliage nodes.
use super::*;
use gen_blocks::{OAK_LEAVES, OAK_LOG, OAK_LOG_X, OAK_LOG_Z};

type Pos = [i32; 3];

struct Node {
    center: Pos,
    anchor_y: i32,
}

fn line(from: Pos, to: Pos) -> impl Iterator<Item = Pos> {
    let delta: [i32; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let steps = delta[0].abs().max(delta[1].abs()).max(delta[2].abs());
    let slope = delta.map(|d| d as f32 / steps.max(1) as f32);
    (0..=steps).map(move |step| {
        std::array::from_fn(|i| from[i] + (0.5 + step as f32 * slope[i]).floor() as i32)
    })
}

fn layer_radius(height: i32, layer: i32) -> Option<f32> {
    if (layer as f32) < height as f32 * 0.3 {
        return None;
    }
    let half = height as f32 / 2.0;
    let d = half - layer as f32;
    Some((half * half - d * d).max(0.0).sqrt() * 0.5)
}

impl Patch<'_> {
    fn oak_obstruction(&self, from: Pos, to: Pos) -> Option<i32> {
        if from == to {
            return None;
        }
        line(from, to)
            .position(|[x, y, z]| !tree_clearance(self.get(x, y, z)))
            .map(|i| i as i32)
    }

    fn oak_limb(&mut self, from: Pos, to: Pos) {
        for [x, y, z] in line(from, to) {
            let (dx, dz) = ((x - from[0]).abs(), (z - from[2]).abs());
            let state = if dx == 0 && dz == 0 {
                OAK_LOG
            } else if dx >= dz {
                OAK_LOG_X
            } else {
                OAK_LOG_Z
            };
            self.forest_write(x, y, z, state);
        }
    }

    fn oak_tuft(&mut self, [x, y, z]: Pos) {
        // func_175904_e sets leafDistanceLimit to five before every attempt.
        for layer in 0..5 {
            let radius: i32 = if layer == 0 || layer == 4 { 2 } else { 3 };
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let u = 2 * dx.abs() + 1;
                    let v = 2 * dz.abs() + 1;
                    if u * u + v * v <= 4 * radius * radius
                        && air_or_leaves(self.get(x + dx, y + layer, z + dz))
                    {
                        self.forest_write(x + dx, y + layer, z + dz, OAK_LEAVES);
                    }
                }
            }
        }
    }

    pub(super) fn big_oak(
        &mut self,
        stream: &mut WorldGenRng,
        x: i32,
        y: i32,
        z: i32,
        limit: &mut i32,
    ) {
        let mut rng = WorldGenRng::new(stream.next_long());
        if *limit == 0 {
            *limit = 5 + rng.next_int(12);
        }
        if !matches!(self.get(x, y - 1, z) >> 4, 2 | 3 | 60) {
            return;
        }
        if let Some(distance) = self.oak_obstruction([x, y, z], [x, y + *limit - 1, z]) {
            if distance < 6 {
                return;
            }
            *limit = distance;
        }
        let h = *limit;
        let trunk = (f64::from(h) * 0.618) as i32;
        let count = (1.382 + (f64::from(h) / 13.0).powi(2)) as i32;
        let top = y + trunk;
        let mut nodes = vec![Node {
            center: [x, y + h - 5, z],
            anchor_y: top,
        }];
        for layer in (0..=h - 5).rev() {
            let Some(width) = layer_radius(h, layer) else {
                continue;
            };
            for _ in 0..count {
                let r = f64::from(width) * (f64::from(rng.next_f32()) + 0.328);
                let angle = f64::from(rng.next_f32() * 2.0) * std::f64::consts::PI;
                let dx = (r * angle.sin() + 0.5).floor() as i32;
                let dz = (r * angle.cos() + 0.5).floor() as i32;
                let cy = y + layer - 1;
                let center = [x + dx, cy, z + dz];
                if self
                    .oak_obstruction(center, [x + dx, cy + 5, z + dz])
                    .is_some()
                {
                    continue;
                }
                let projected = f64::from(cy) - f64::from(dx * dx + dz * dz).sqrt() * 0.381;
                let anchor_y = top.min(projected as i32);
                if self.oak_obstruction([x, anchor_y, z], center).is_none() {
                    nodes.push(Node { center, anchor_y });
                }
            }
        }
        // Every node is selected against the original terrain. Foliage is
        // placed before limbs, allowing their writes to set CHECK_DECAY.
        for node in &nodes {
            self.oak_tuft(node.center);
        }
        self.oak_limb([x, y, z], [x, top, z]);
        for node in nodes {
            let from = [x, node.anchor_y, z];
            if from != node.center && f64::from(node.anchor_y - y) >= f64::from(h) * 0.2 {
                self.oak_limb(from, node.center);
            }
        }
    }
}
