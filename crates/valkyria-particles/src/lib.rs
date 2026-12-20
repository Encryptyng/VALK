//! Vanilla Minecraft 1.8.9 particle simulation, billboard mesh generation,
//! and Overworld sky/day-night color math.

pub mod particles;
pub mod sky;
pub mod sky_mesh;
pub mod vanilla_particles;

pub use particles::{
    GpuParticleInstance, MAX_PARTICLES, Particle, ParticleKind, ParticlePool, ParticleVertex,
};
pub use sky::{
    FogDimension, FogInput, FogMedium, FogMode, FogParams, SkyColors, TICKS_PER_DAY,
    calc_sunrise_sunset_colors, calculate_celestial_angle, compute_fog_params, compute_sky_189,
    compute_sky_189_interpolated, compute_sky_189_with_view_and_temp,
};
