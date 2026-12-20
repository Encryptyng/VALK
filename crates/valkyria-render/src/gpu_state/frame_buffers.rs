//! Dynamic GPU geometry buffers grouped by render pass. Capacities below are
//! initial allocations; DynamicBuffer grows each side independently.

use super::{
    DrawIndexedIndirectArgs, EntityVertex, GpuNametagVertex, LineVertex, ParticleVertex, TerrainVertex, UiVertex,
};
use crate::gpu_buffers::DynamicBuffer;

pub(super) struct MeshBuffers {
    pub(super) vertices: DynamicBuffer,
    pub(super) indices: DynamicBuffer,
}

impl MeshBuffers {
    fn new<V>(device: &wgpu::Device, vertices: usize, indices: usize, labels: [&'static str; 2]) -> Self {
        Self::from_bytes(device, vertices * size_of::<V>(), indices * size_of::<u32>(), labels)
    }

    fn from_bytes(device: &wgpu::Device, vertex_bytes: usize, index_bytes: usize, labels: [&'static str; 2]) -> Self {
        Self {
            vertices: DynamicBuffer::new(device, vertex_bytes, wgpu::BufferUsages::VERTEX, labels[0]),
            indices: DynamicBuffer::new(device, index_bytes, wgpu::BufferUsages::INDEX, labels[1]),
        }
    }

    #[inline]
    pub(super) fn write<V: bytemuck::Pod>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        vertices: &[V],
        indices: &[u32],
    ) {
        self.vertices.write(device, queue, bytemuck::cast_slice(vertices));
        self.indices.write(device, queue, bytemuck::cast_slice(indices));
    }
}

pub(super) struct FrameBuffers {
    // Terrain, selection and debug lines
    pub(super) indirect: DynamicBuffer,
    pub(super) crack: MeshBuffers,
    pub(super) world_border: MeshBuffers,
    pub(super) debug_lines: DynamicBuffer,

    // Sky and weather
    pub(super) sky_backdrop: MeshBuffers,
    pub(super) sky_void: MeshBuffers,
    pub(super) sky_world: MeshBuffers,
    pub(super) starfield: MeshBuffers,
    pub(super) sun: MeshBuffers,
    pub(super) moon: MeshBuffers,
    pub(super) cloud: MeshBuffers,
    pub(super) weather: MeshBuffers,
    pub(super) snow: MeshBuffers,
    pub(super) end_sky: MeshBuffers,

    // Entities and particles
    pub(super) entity: MeshBuffers,
    pub(super) extra_entity: MeshBuffers,
    pub(super) lit_entity: MeshBuffers,
    pub(super) retained_lit: MeshBuffers,
    pub(super) extruded_mesh: MeshBuffers,
    pub(super) shadow: MeshBuffers,
    pub(super) particle: MeshBuffers,
    pub(super) particle_sheet: MeshBuffers,
    pub(super) particle_item: MeshBuffers,
    pub(super) particle_explosion: MeshBuffers,
    pub(super) particle_footstep: MeshBuffers,

    // First person
    pub(super) fp: MeshBuffers,
    pub(super) fp_extra: MeshBuffers,
    pub(super) fp_overlay: MeshBuffers,

    // Independent HUD layers, inventory previews and cursor tooltips
    pub(super) nametag: MeshBuffers,
    pub(super) pre_hud: MeshBuffers,
    pub(super) hud_static: MeshBuffers,
    pub(super) ui: MeshBuffers,
    pub(super) paper_doll: MeshBuffers,
    pub(super) gui_book: MeshBuffers,
    pub(super) post_doll: MeshBuffers,
}

impl FrameBuffers {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        Self {
            // Terrain, selection and debug lines
            indirect: DynamicBuffer::new(
                device,
                4096 * size_of::<DrawIndexedIndirectArgs>(),
                wgpu::BufferUsages::INDIRECT,
                "terrain-indirect-buf",
            ),
            crack: MeshBuffers::new::<TerrainVertex>(device, 4 * 24, 4 * 36, ["crack-vbuf", "crack-ibuf"]),
            world_border: MeshBuffers::new::<ParticleVertex>(
                device,
                256,
                384,
                ["world-border-vbuf", "world-border-ibuf"],
            ),
            debug_lines: DynamicBuffer::new(
                device,
                512 * size_of::<LineVertex>(),
                wgpu::BufferUsages::VERTEX,
                "debug-line-vbuf",
            ),

            // Sky and weather
            sky_backdrop: MeshBuffers::new::<LineVertex>(
                device,
                1024,
                1536,
                ["sky-backdrop-vbuf", "sky-backdrop-ibuf"],
            ),
            sky_void: MeshBuffers::new::<LineVertex>(device, 256, 512, ["sky-void-vbuf", "sky-void-ibuf"]),
            sky_world: MeshBuffers::new::<LineVertex>(device, 2048, 3072, ["sky-world-vbuf", "sky-world-ibuf"]),
            starfield: MeshBuffers::new::<LineVertex>(device, 1024, 1536, ["starfield-vbuf", "starfield-ibuf"]),
            sun: MeshBuffers::new::<ParticleVertex>(device, 8, 12, ["sun-vbuf", "sun-ibuf"]),
            moon: MeshBuffers::new::<ParticleVertex>(device, 8, 12, ["moon-vbuf", "moon-ibuf"]),
            cloud: MeshBuffers::new::<ParticleVertex>(device, 4096, 6144, ["cloud-vbuf", "cloud-ibuf"]),
            weather: MeshBuffers::new::<ParticleVertex>(device, 512, 768, ["weather-vbuf", "weather-ibuf"]),
            snow: MeshBuffers::new::<ParticleVertex>(device, 512, 768, ["snow-vbuf", "snow-ibuf"]),
            end_sky: MeshBuffers::new::<ParticleVertex>(device, 32, 48, ["end-sky-vbuf", "end-sky-ibuf"]),

            // Entities and particles
            entity: MeshBuffers::new::<EntityVertex>(device, 16 * 168, 16 * 252, ["entity-vbuf", "entity-ibuf"]),
            extra_entity: MeshBuffers::new::<EntityVertex>(
                device,
                1024,
                1536,
                ["extra-entity-vbuf", "extra-entity-ibuf"],
            ),
            lit_entity: MeshBuffers::new::<EntityVertex>(device, 1024, 1536, ["lit-entity-vbuf", "lit-entity-ibuf"]),
            retained_lit: MeshBuffers::new::<EntityVertex>(
                device,
                4096,
                6144,
                ["retained-lit-entity-vbuf", "retained-lit-entity-ibuf"],
            ),
            extruded_mesh: MeshBuffers::from_bytes(
                device,
                64 * 1024,
                32 * 1024,
                ["extruded-mesh-vbuf", "extruded-mesh-ibuf"],
            ),
            shadow: MeshBuffers::new::<ParticleVertex>(
                device,
                128 * 4,
                128 * 6,
                ["entity-shadow-vbuf", "entity-shadow-ibuf"],
            ),
            particle: MeshBuffers::new::<ParticleVertex>(device, 256 * 4, 256 * 6, ["particle-vbuf", "particle-ibuf"]),
            particle_sheet: MeshBuffers::new::<ParticleVertex>(
                device,
                256 * 4,
                256 * 6,
                ["particle-sheet-vbuf", "particle-sheet-ibuf"],
            ),
            particle_item: MeshBuffers::new::<ParticleVertex>(
                device,
                128 * 4,
                128 * 6,
                ["particle-item-vbuf", "particle-item-ibuf"],
            ),
            particle_explosion: MeshBuffers::new::<ParticleVertex>(
                device,
                64 * 4,
                64 * 6,
                ["particle-explosion-vbuf", "particle-explosion-ibuf"],
            ),
            particle_footstep: MeshBuffers::new::<ParticleVertex>(
                device,
                64 * 4,
                64 * 6,
                ["particle-footstep-vbuf", "particle-footstep-ibuf"],
            ),

            // First person
            fp: MeshBuffers::new::<EntityVertex>(device, 48, 72, ["fp-arm-vbuf", "fp-arm-ibuf"]),
            fp_extra: MeshBuffers::new::<EntityVertex>(device, 128, 192, ["fp-extra-vbuf", "fp-extra-ibuf"]),
            fp_overlay: MeshBuffers::new::<EntityVertex>(device, 16, 24, ["fp-overlay-vbuf", "fp-overlay-ibuf"]),

            // Independent HUD layers, inventory previews and cursor tooltips
            nametag: MeshBuffers::new::<GpuNametagVertex>(device, 2048, 3072, ["nametag-vbuf", "nametag-ibuf"]),
            pre_hud: MeshBuffers::new::<UiVertex>(device, 64, 96, ["pre-hud-vbuf", "pre-hud-ibuf"]),
            hud_static: MeshBuffers::new::<UiVertex>(device, 2048, 3072, ["hud-static-vbuf", "hud-static-ibuf"]),
            ui: MeshBuffers::new::<UiVertex>(device, 2048, 3072, ["ui-vbuf", "ui-ibuf"]),
            paper_doll: MeshBuffers::new::<EntityVertex>(device, 512, 768, ["paper-doll-vbuf", "paper-doll-ibuf"]),
            gui_book: MeshBuffers::new::<EntityVertex>(device, 256, 384, ["gui-book-vbuf", "gui-book-ibuf"]),
            post_doll: MeshBuffers::new::<UiVertex>(device, 512, 768, ["post-doll-vbuf", "post-doll-ibuf"]),
        }
    }
}
