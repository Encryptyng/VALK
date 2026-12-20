//! Paths shared by the Overworld and Nether cave generators and the ravine pass.
//! The source chunk RNG places tunnel origins. Each tunnel and branch then runs
//! from an independent seed, so moving a draw between the two changes the world.

mod excavation;
#[cfg(test)]
mod tests;

use super::noise::WorldGenRng;
use crate::ChunkColumn;
use excavation::Section;
use valkyria_core::jmath;
use std::f32::consts::{FRAC_PI_2, PI};

const RANGE: i32 = 8;
const MAX_DISTANCE: i32 = RANGE * 16 - 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Dimension {
    Overworld,
    Nether,
}

pub(super) type SurfaceTops = [Option<u16>; 256];

struct Target<'a> {
    tops: &'a SurfaceTops,
    chunk: &'a mut ChunkColumn,
    x: i32,
    z: i32,
}

/// Iterate the 17x17 source chunks in the same order as MapGenBase.
fn visit_sources(seed: i64, chunk_x: i32, chunk_z: i32, mut visit: impl FnMut(i32, i32, &mut WorldGenRng)) {
    let mut rng = WorldGenRng::new(seed);
    let x_multiplier = rng.next_long();
    let z_multiplier = rng.next_long();
    for x in (chunk_x - RANGE)..=(chunk_x + RANGE) {
        for z in (chunk_z - RANGE)..=(chunk_z + RANGE) {
            let local_seed = i64::from(x).wrapping_mul(x_multiplier) ^ i64::from(z).wrapping_mul(z_multiplier) ^ seed;
            rng.set_seed(local_seed);
            visit(x, z, &mut rng);
        }
    }
}

pub(super) fn caves(seed: i64, x: i32, z: i32, chunk: &mut ChunkColumn, dimension: Dimension, tops: &SurfaceTops) {
    let mut target = Target { chunk, x, z, tops };
    let (max_count, chance) = match dimension {
        Dimension::Overworld => (15, 7),
        Dimension::Nether => (10, 5),
    };
    visit_sources(seed, x, z, |source_x, source_z, rng| {
        let first = rng.next_int(max_count) + 1;
        let second = rng.next_int(first) + 1;
        let count = rng.next_int(second);
        if rng.next_int(chance) != 0 {
            return;
        }

        for _ in 0..count {
            let x = source_x * 16 + rng.next_int(16);
            let y = match dimension {
                Dimension::Overworld => {
                    let bound = rng.next_int(120) + 8;
                    rng.next_int(bound)
                }
                Dimension::Nether => rng.next_int(128),
            };
            let z = source_z * 16 + rng.next_int(16);
            let origin = [x as f64, y as f64, z as f64];

            let mut tunnels = 1;
            if rng.next_int(4) == 0 {
                let room_seed = rng.next_long();
                let radius = 1.0 + rng.next_f32() * 6.0;
                target.tunnel(dimension, room_seed, Path::new(origin, 0.0, 0.0), radius, Tunnel::Room);
                tunnels += rng.next_int(4);
            }

            for _ in 0..tunnels {
                let path = Path::random(origin, rng);
                let mut radius = rng.next_f32() * 2.0 + rng.next_f32();
                match dimension {
                    Dimension::Nether => radius *= 2.0,
                    Dimension::Overworld if rng.next_int(10) == 0 => {
                        radius *= rng.next_f32() * rng.next_f32() * 3.0 + 1.0;
                    }
                    Dimension::Overworld => {}
                }
                target.tunnel(dimension, rng.next_long(), path, radius, Tunnel::Main);
            }
        }
    });
}

pub(super) fn ravines(seed: i64, x: i32, z: i32, chunk: &mut ChunkColumn, tops: &SurfaceTops) {
    let mut target = Target { chunk, x, z, tops };
    visit_sources(seed, x, z, |source_x, source_z, rng| {
        if rng.next_int(50) != 0 {
            return;
        }
        let x = source_x * 16 + rng.next_int(16);
        let y_bound = rng.next_int(40) + 8;
        let y = rng.next_int(y_bound) + 20;
        let z = source_z * 16 + rng.next_int(16);
        let path = Path::random([x as f64, y as f64, z as f64], rng);
        let width = (rng.next_f32() * 2.0 + rng.next_f32()) * 2.0;
        target.ravine(rng.next_long(), path, width);
    });
}

struct Path {
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    yaw_delta: f32,
    pitch_delta: f32,
}

impl Path {
    fn new([x, y, z]: [f64; 3], yaw: f32, pitch: f32) -> Self {
        Self {
            x,
            y,
            z,
            yaw,
            pitch,
            yaw_delta: 0.0,
            pitch_delta: 0.0,
        }
    }

    fn random(origin: [f64; 3], rng: &mut WorldGenRng) -> Self {
        let yaw = rng.next_f32() * PI * 2.0;
        let pitch = (rng.next_f32() - 0.5) * 2.0 / 8.0;
        Self::new(origin, yaw, pitch)
    }

    // The direction and random walk are f32. Only the position is accumulated in f64.
    fn advance(&mut self, rng: &mut WorldGenRng, bend: &Bend) {
        let cos_pitch = jmath::cos(self.pitch);
        self.x += (jmath::cos(self.yaw) * cos_pitch) as f64;
        self.y += jmath::sin(self.pitch) as f64;
        self.z += (jmath::sin(self.yaw) * cos_pitch) as f64;
        self.pitch *= bend.pitch_decay;
        self.pitch += self.pitch_delta * bend.turn;
        self.yaw += self.yaw_delta * bend.turn;
        self.pitch_delta *= bend.pitch_delta_decay;
        self.yaw_delta *= bend.yaw_delta_decay;
        self.pitch_delta += (rng.next_f32() - rng.next_f32()) * rng.next_f32() * 2.0;
        self.yaw_delta += (rng.next_f32() - rng.next_f32()) * rng.next_f32() * 4.0;
    }
}

struct Bend {
    pitch_decay: f32,
    turn: f32,
    pitch_delta_decay: f32,
    yaw_delta_decay: f32,
}

enum Tunnel {
    Main,
    Room,
    Branch { start: i32, end: i32 },
}

fn radius_at(step: i32, length: i32, width: f32) -> f64 {
    1.5 + (jmath::sin(step as f32 * PI / length as f32) * width) as f64
}

fn path_length(rng: &mut WorldGenRng) -> i32 {
    MAX_DISTANCE - rng.next_int(MAX_DISTANCE / 4)
}

impl Target<'_> {
    #[inline]
    fn cannot_ever_reach(&self, path: &Path, max_steps: i32, max_radius: f64) -> bool {
        let box_half = 16.0 + max_radius * 2.0 + 0.5;
        let dx = ((path.x - (self.x * 16 + 8) as f64).abs() - box_half).max(0.0);
        let dz = ((path.z - (self.z * 16 + 8) as f64).abs() - box_half).max(0.0);
        let max_travel = (max_steps as f64) * 1.002;
        dx * dx + dz * dz > max_travel * max_travel
    }

    fn tunnel(&mut self, dimension: Dimension, seed: i64, mut path: Path, width: f32, kind: Tunnel) {
        let room = matches!(kind, Tunnel::Room);
        let max_radius = 1.5 + f64::from(width.max(1.0));
        let max_steps_bound = match kind {
            Tunnel::Room => MAX_DISTANCE - MAX_DISTANCE / 2,
            Tunnel::Main => MAX_DISTANCE,
            Tunnel::Branch { start, end } => end - start,
        };
        if self.cannot_ever_reach(&path, max_steps_bound, max_radius) {
            return;
        }
        let mut rng = WorldGenRng::new(seed);
        let (start, length, vertical_scale) = match kind {
            Tunnel::Room => {
                let length = path_length(&mut rng);
                (length / 2, length, 0.5)
            }
            Tunnel::Main => (
                0,
                path_length(&mut rng),
                if dimension == Dimension::Nether { 0.5 } else { 1.0 },
            ),
            // Nether branches are round even though their parent is flattened.
            Tunnel::Branch { start, end } => (start, end, 1.0),
        };
        if self.cannot_ever_reach(&path, length - start, max_radius) {
            return;
        }
        let branch_step = rng.next_int(length / 2) + length / 4;
        let bend = Bend {
            pitch_decay: if rng.next_int(6) == 0 { 0.92 } else { 0.7 },
            turn: 0.1,
            pitch_delta_decay: 0.9,
            yaw_delta_decay: 0.75,
        };

        for step in start..length {
            path.advance(&mut rng, &bend);

            if !room && step == branch_step && width > 1.0 {
                for yaw in [path.yaw - FRAC_PI_2, path.yaw + FRAC_PI_2] {
                    let branch_seed = rng.next_long();
                    let branch_width = rng.next_f32() * 0.5 + 0.5;
                    let branch = Path::new([path.x, path.y, path.z], yaw, path.pitch / 3.0);
                    self.tunnel(
                        dimension,
                        branch_seed,
                        branch,
                        branch_width,
                        Tunnel::Branch {
                            start: step,
                            end: length,
                        },
                    );
                }
                return;
            }

            if room || rng.next_int(4) != 0 {
                if self.out_of_reach(&path, length - step, width) {
                    return;
                }
                let radius = radius_at(step, length, width);
                let carved = self.excavate(&path, radius, radius * vertical_scale, Section::Cave(dimension));
                if room && carved {
                    break;
                }
            }
        }
    }

    fn ravine(&mut self, seed: i64, mut path: Path, width: f32) {
        let max_radius = 1.5 + f64::from(width);
        if self.cannot_ever_reach(&path, MAX_DISTANCE, max_radius) {
            return;
        }
        let mut rng = WorldGenRng::new(seed);
        let length = path_length(&mut rng);
        if self.cannot_ever_reach(&path, length, max_radius) {
            return;
        }
        let bend = Bend {
            pitch_decay: 0.7,
            turn: 0.05,
            pitch_delta_decay: 0.8,
            yaw_delta_decay: 0.5,
        };

        // Ledges stay fixed at each height along the full ravine.
        let mut ledges = [1.0f32; 256];
        let mut ledge = 1.0f32;
        for (i, slot) in ledges.iter_mut().enumerate() {
            if i == 0 || rng.next_int(3) == 0 {
                ledge = 1.0 + rng.next_f32() * rng.next_f32();
            }
            *slot = ledge * ledge;
        }

        for step in 0..length {
            let h_mul = (rng.next_f32() as f64) * 0.25 + 0.75;
            let v_mul = (rng.next_f32() as f64) * 0.25 + 0.75;
            path.advance(&mut rng, &bend);
            if rng.next_int(4) != 0 {
                if self.out_of_reach(&path, length - step, width) {
                    return;
                }
                let radius = radius_at(step, length, width);
                let horizontal = radius * h_mul;
                let vertical = radius * 3.0 * v_mul;
                self.excavate(&path, horizontal, vertical, Section::Ravine(&ledges));
            }
        }
    }

    fn out_of_reach(&self, path: &Path, remaining: i32, width: f32) -> bool {
        let dx = path.x - (self.x * 16 + 8) as f64;
        let dz = path.z - (self.z * 16 + 8) as f64;
        let remaining = remaining as f64;
        let bound = (width + 18.0) as f64;
        dx * dx + dz * dz - remaining * remaining > bound * bound
    }
}
