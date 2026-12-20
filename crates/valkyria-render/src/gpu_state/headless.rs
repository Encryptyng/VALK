//! Offscreen render targets and RGBA readback entry points for headless regression tests and screenshots.

use valkyria_assets::BlockAtlas;

use crate::camera::Camera;
use crate::glint_and_fb_capture::LightmapParams;
use crate::types::{FrameExtras, RenderStats};

use super::GpuState;

impl GpuState {
    pub(crate) fn create_offscreen_color(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> (wgpu::Texture, wgpu::TextureView, ash::vk::Image, ash::vk::ImageView) {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("headless-offscreen-color"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let vk_img = crate::vk_fast::extract_vk_image(&tex);
        let vk_view = crate::vk_fast::extract_vk_image_view(&view);
        (tex, view, vk_img, vk_view)
    }

    pub(crate) fn render_to_rgba(
        &mut self,
        camera: &Camera,
        frame_extras: &FrameExtras,
        atlas: &BlockAtlas,
        lightmap_override: Option<LightmapParams>,
        entity_light_uv: [f32; 2],
        crack_bounds: &[([f32; 6], u8)],
    ) -> Result<(RenderStats, Vec<u8>), String> {
        let (stats, rgba) = self.render_inner(
            camera,
            frame_extras,
            atlas,
            lightmap_override,
            entity_light_uv,
            crack_bounds,
            None,
            true,
            false,
        );
        rgba.map(|buf| (stats, buf))
            .ok_or_else(|| "offscreen framebuffer readback returned None".to_string())
    }

    pub(crate) fn render_to_rgba_vk_fast(
        &mut self,
        camera: &Camera,
        frame_extras: &FrameExtras,
        atlas: &BlockAtlas,
        lightmap_override: Option<LightmapParams>,
        entity_light_uv: [f32; 2],
        crack_bounds: &[([f32; 6], u8)],
    ) -> Result<(RenderStats, Vec<u8>), String> {
        let (stats, rgba) = self.render_inner(
            camera,
            frame_extras,
            atlas,
            lightmap_override,
            entity_light_uv,
            crack_bounds,
            None,
            true,
            true,
        );
        rgba.map(|buf| (stats, buf))
            .ok_or_else(|| "vk_fast offscreen framebuffer readback returned None".to_string())
    }

    pub(crate) fn render_offscreen_vk_fast(
        &mut self,
        camera: &Camera,
        frame_extras: &FrameExtras,
        atlas: &BlockAtlas,
        lightmap_override: Option<LightmapParams>,
        entity_light_uv: [f32; 2],
        crack_bounds: &[([f32; 6], u8)],
    ) -> RenderStats {
        self.render_inner(
            camera,
            frame_extras,
            atlas,
            lightmap_override,
            entity_light_uv,
            crack_bounds,
            None,
            false,
            true,
        )
        .0
    }
}
