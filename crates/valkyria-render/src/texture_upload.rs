//! GPU texture upload, mipmap generation, atlas array construction, and resource-pack texture resolution.

use std::collections::HashMap;

use valkyria_assets::{
    BlockAtlas, RgbaTexture, TextureMcmeta, VanillaGuiTextures, VanillaMobTextures,
    VanillaScreenTextures,
    extra_textures::BiomeColormaps,
};
use valkyria_mesher::BakedBlockCache;
use valkyria_models::MobTextureKey;

use crate::gpu_buffers::TexBindGroup;
use crate::mesher::{self, AtlasArrayLut, BiomeColormapBuffers};
use crate::types::{ExtraEntityTexture, RenderResources};
use crate::ui_batcher::mob_texture_key_name;
use crate::vk_fast;

pub(crate) fn upload_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &RgbaTexture,
    label: &str,
) -> wgpu::TextureView {
    upload_rgba_texture_with_handle(device, queue, tex, label).1
}

/// Exact vanilla 1.8.9 `TextureUtil.blendColors` / `blendColorComponent` (`TextureUtil.java:81-130`):
/// blends RGB & alpha in linearized gamma-2.2 space (`(c / 255)^2.2 -> average -> ^(1 / 2.2)`),
/// skipping fully transparent texels (`a == 0`) and discarding low blended alpha `< 96` (`-> 0`)
/// whenever any texel in the 2×2 block is transparent so distant foliage/leaves stay crisp.
pub(crate) fn downsample_rgba_2x2(src_w: u32, src_h: u32, src: &[u8]) -> (u32, u32, Vec<u8>) {
    let dst_w = (src_w / 2).max(1);
    let dst_h = (src_h / 2).max(1);
    let mut dst = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

    let mut gamma_lut = [0.0f64; 256];
    for (i, slot) in gamma_lut.iter_mut().enumerate() {
        *slot = (i as f64 / 255.0).powf(2.2);
    }
    pub(crate) const INV_GAMMA: f64 = 1.0 / 2.2;

    for y in 0..dst_h {
        let sy0 = (y * 2).min(src_h - 1);
        let sy1 = (sy0 + 1).min(src_h - 1);
        for x in 0..dst_w {
            let sx0 = (x * 2).min(src_w - 1);
            let sx1 = (sx0 + 1).min(src_w - 1);
            let coords = [(sx0, sy0), (sx1, sy0), (sx0, sy1), (sx1, sy1)];

            let mut any_transparent = false;
            for &(sx, sy) in &coords {
                let i = ((sy * src_w + sx) * 4) as usize;
                if src[i + 3] == 0 {
                    any_transparent = true;
                    break;
                }
            }

            let mut r_lin = 0.0f64;
            let mut g_lin = 0.0f64;
            let mut b_lin = 0.0f64;
            let mut a_lin = 0.0f64;
            let mut rgb_count = 0u32;

            for &(sx, sy) in &coords {
                let i = ((sy * src_w + sx) * 4) as usize;
                let a = src[i + 3];
                if !any_transparent || a != 0 {
                    r_lin += gamma_lut[src[i] as usize];
                    g_lin += gamma_lut[src[i + 1] as usize];
                    b_lin += gamma_lut[src[i + 2] as usize];
                    a_lin += gamma_lut[a as usize];
                    rgb_count += 1;
                }
            }

            // Divide RGB by opaque texel count so partially transparent foliage/leaves keep full
            // true color brightness across mip levels (preventing distant trees from turning dark),
            // while alpha averages across all 4 texels to preserve cutout coverage.
            let inv_rgb = if rgb_count > 0 {
                1.0 / f64::from(rgb_count)
            } else {
                0.0
            };
            let r_out = ((r_lin * inv_rgb).powf(INV_GAMMA) * 255.0).clamp(0.0, 255.0) as u8;
            let g_out = ((g_lin * inv_rgb).powf(INV_GAMMA) * 255.0).clamp(0.0, 255.0) as u8;
            let b_out = ((b_lin * inv_rgb).powf(INV_GAMMA) * 255.0).clamp(0.0, 255.0) as u8;
            let mut a_out = ((a_lin * 0.25).powf(INV_GAMMA) * 255.0).clamp(0.0, 255.0) as u8;
            if any_transparent && a_out < 96 {
                a_out = 0;
            }

            let di = ((y * dst_w + x) * 4) as usize;
            dst[di] = r_out;
            dst[di + 1] = g_out;
            dst[di + 2] = b_out;
            dst[di + 3] = a_out;
        }
    }

    (dst_w, dst_h, dst)
}

/// Generate a clean 2x2 alpha-weighted box-filter mipmap chain (`mip_levels` total including level 0).
pub(crate) fn generate_rgba_mipmaps(
    base_w: u32,
    base_h: u32,
    base_rgba: &[u8],
    requested_levels: u32,
) -> Vec<(u32, u32, Vec<u8>)> {
    let max_dim = base_w.max(base_h).max(1);
    let max_levels = 32 - max_dim.leading_zeros();
    let levels = requested_levels.clamp(1, max_levels);

    let expected = (base_w as usize) * (base_h as usize) * 4;
    let mut chain = Vec::with_capacity(levels as usize);
    chain.push((base_w, base_h, base_rgba[..expected].to_vec()));

    for _ in 1..levels {
        let (pw, ph, ref prev) = chain[chain.len() - 1];
        chain.push(downsample_rgba_2x2(pw, ph, prev));
    }
    chain
}

/// Fill RGB of fully transparent texels (`a == 0`) with the average RGB of neighboring opaque
/// texels (keeping `a == 0` untouched) so linear & 16× anisotropic filtering on `Texture2DArray`
/// cutout tiles (Fancy Leaves, grass overlays) never pulls black fringes from `(0,0,0,0)` holes.
pub(crate) fn bleed_transparent_tile_rgb(w: u32, h: u32, rgba: &mut [u8]) {
    let w_u = w as usize;
    let h_u = h as usize;
    if w_u == 0 || h_u == 0 || rgba.len() < w_u * h_u * 4 {
        return;
    }
    let mut any_transparent = false;
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut opaque_n = 0u64;
    for px in rgba.chunks_exact(4) {
        if px[3] == 0 {
            any_transparent = true;
        } else {
            sum_r += u64::from(px[0]);
            sum_g += u64::from(px[1]);
            sum_b += u64::from(px[2]);
            opaque_n += 1;
        }
    }
    if !any_transparent || opaque_n == 0 {
        return;
    }
    let avg_r = (sum_r / opaque_n) as u8;
    let avg_g = (sum_g / opaque_n) as u8;
    let avg_b = (sum_b / opaque_n) as u8;
    let orig = rgba.to_vec();
    for y in 0..h_u {
        for x in 0..w_u {
            let idx = (y * w_u + x) * 4;
            if orig[idx + 3] != 0 {
                continue;
            }
            let mut nr = 0u32;
            let mut ng = 0u32;
            let mut nb = 0u32;
            let mut nc = 0u32;
            for dy in [-1isize, 0, 1] {
                let ny = (y as isize + dy).rem_euclid(h_u as isize) as usize;
                for dx in [-1isize, 0, 1] {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = (x as isize + dx).rem_euclid(w_u as isize) as usize;
                    let nidx = (ny * w_u + nx) * 4;
                    if orig[nidx + 3] != 0 {
                        nr += u32::from(orig[nidx]);
                        ng += u32::from(orig[nidx + 1]);
                        nb += u32::from(orig[nidx + 2]);
                        nc += 1;
                    }
                }
            }
            if nc > 0 {
                rgba[idx] = (nr / nc) as u8;
                rgba[idx + 1] = (ng / nc) as u8;
                rgba[idx + 2] = (nb / nc) as u8;
            } else {
                rgba[idx] = avg_r;
                rgba[idx + 1] = avg_g;
                rgba[idx + 2] = avg_b;
            }
        }
    }
}

/// Generates a clean linear-alpha-mask mipmap chain for single-pass composited `grass_side`
/// (`texel.a` = `0..255` biome-tint overlay weight; RGB averages smoothly in gamma-2.2 across
/// all 4 texels without discarding low-alpha mip edges, keeping distant grass rims lush and smooth).
pub(crate) fn generate_composited_mask_mipmaps(
    base_w: u32,
    base_h: u32,
    base_rgba: &[u8],
    requested_levels: u32,
) -> Vec<(u32, u32, Vec<u8>)> {
    let max_dim = base_w.max(base_h).max(1);
    let max_levels = 32 - max_dim.leading_zeros();
    let levels = requested_levels.clamp(1, max_levels);
    let expected = (base_w as usize) * (base_h as usize) * 4;
    let mut chain = Vec::with_capacity(levels as usize);
    chain.push((base_w, base_h, base_rgba[..expected].to_vec()));
    let mut gamma_lut = [0.0f64; 256];
    for (i, slot) in gamma_lut.iter_mut().enumerate() {
        *slot = (i as f64 / 255.0).powf(2.2);
    }
    pub(crate) const INV_GAMMA: f64 = 1.0 / 2.2;
    for _ in 1..levels {
        let (pw, ph, ref prev) = chain[chain.len() - 1];
        let dw = (pw / 2).max(1);
        let dh = (ph / 2).max(1);
        let mut dst = vec![0u8; (dw as usize) * (dh as usize) * 4];
        for y in 0..dh {
            let sy0 = (y * 2).min(ph - 1);
            let sy1 = (sy0 + 1).min(ph - 1);
            for x in 0..dw {
                let sx0 = (x * 2).min(pw - 1);
                let sx1 = (sx0 + 1).min(pw - 1);
                let mut r_l = 0.0f64;
                let mut g_l = 0.0f64;
                let mut b_l = 0.0f64;
                let mut a_sum = 0u32;
                for &(sx, sy) in &[(sx0, sy0), (sx1, sy0), (sx0, sy1), (sx1, sy1)] {
                    let i = ((sy * pw + sx) * 4) as usize;
                    r_l += gamma_lut[prev[i] as usize];
                    g_l += gamma_lut[prev[i + 1] as usize];
                    b_l += gamma_lut[prev[i + 2] as usize];
                    a_sum += u32::from(prev[i + 3]);
                }
                let di = ((y * dw + x) * 4) as usize;
                dst[di] = ((r_l * 0.25).powf(INV_GAMMA) * 255.0).clamp(0.0, 255.0) as u8;
                dst[di + 1] = ((g_l * 0.25).powf(INV_GAMMA) * 255.0).clamp(0.0, 255.0) as u8;
                dst[di + 2] = ((b_l * 0.25).powf(INV_GAMMA) * 255.0).clamp(0.0, 255.0) as u8;
                dst[di + 3] = ((a_sum + 2) / 4).min(255) as u8;
            }
        }
        chain.push((dw, dh, dst));
    }
    chain
}

pub(crate) fn build_block_atlas_array_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    block_atlas: &BlockAtlas,
    requested_mips: u32,
    array_bgl: &wgpu::BindGroupLayout,
    mipmap_repeat_sampler: &wgpu::Sampler,
) -> (wgpu::Texture, TexBindGroup, TexBindGroup, AtlasArrayLut, u32) {
    let max_array_layers = device.limits().max_texture_array_layers as usize;
    mesher::set_max_atlas_array_layers(max_array_layers);
    let lut = AtlasArrayLut::from_atlas_with_max_layers(block_atlas, max_array_layers);
    let (ts, layers, mip_levels) = if lut.tile_size == 0 || lut.layer_count == 0 {
        (1u32, 1u32, 1u32)
    } else {
        let max_mip_for_tile = (lut.tile_size.trailing_zeros() + 1).max(1);
        (
            lut.tile_size,
            lut.layer_count,
            requested_mips.clamp(1, max_mip_for_tile),
        )
    };
    let gpu_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mc-189-block-atlas-array"),
        size: wgpu::Extent3d {
            width: ts,
            height: ts,
            depth_or_array_layers: layers,
        },
        mip_level_count: mip_levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    if lut.tile_size > 0 && lut.layer_count > 0 {
        let ts_u = ts as usize;
        let atlas_stride = (block_atlas.width as usize) * 4;
        let row_bytes = ts_u * 4;
        let mut tile_rgba = vec![0u8; ts_u * row_bytes];
        for (layer_idx, &(ox, oy)) in lut.layer_rects_px.iter().enumerate() {
            let ox_u = ox as usize;
            let oy_u = oy as usize;
            if ox_u + ts_u <= block_atlas.width as usize
                && oy_u + ts_u <= block_atlas.height as usize
            {
                for y in 0..ts_u {
                    let src_off = (oy_u + y) * atlas_stride + ox_u * 4;
                    let dst_off = y * row_bytes;
                    tile_rgba[dst_off..dst_off + row_bytes]
                        .copy_from_slice(&block_atlas.rgba[src_off..src_off + row_bytes]);
                }
            }
            let chain = if let Some((gs_layer, (ov_x, ov_y))) = lut.grass_side_composited
                && layer_idx == gs_layer as usize
            {
                let ov_xu = ov_x as usize;
                let ov_yu = ov_y as usize;
                for y in 0..ts_u {
                    let ov_row = (ov_yu + y) * atlas_stride + ov_xu * 4;
                    let dst_row = y * row_bytes;
                    for x in 0..ts_u {
                        let di = dst_row + x * 4;
                        let oi = ov_row + x * 4;
                        if block_atlas.rgba[oi + 3] >= 128 {
                            tile_rgba[di] = block_atlas.rgba[oi];
                            tile_rgba[di + 1] = block_atlas.rgba[oi + 1];
                            tile_rgba[di + 2] = block_atlas.rgba[oi + 2];
                            tile_rgba[di + 3] = 255;
                        } else {
                            tile_rgba[di + 3] = 0;
                        }
                    }
                }
                generate_composited_mask_mipmaps(ts, ts, &tile_rgba, mip_levels)
            } else {
                let mut c = generate_rgba_mipmaps(ts, ts, &tile_rgba, mip_levels);
                for (mw, mh, data) in &mut c {
                    bleed_transparent_tile_rgb(*mw, *mh, data);
                }
                c
            };
            for (level, (mw, mh, data)) in chain.iter().enumerate() {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &gpu_tex,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: layer_idx as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * *mw),
                        rows_per_image: Some(*mh),
                    },
                    wgpu::Extent3d {
                        width: *mw,
                        height: *mh,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
    } else {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }

    let view_mipped = gpu_tex.create_view(&wgpu::TextureViewDescriptor {
        label: Some("mc-189-block-atlas-array-mipped"),
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        base_mip_level: 0,
        mip_level_count: Some(mip_levels),
        base_array_layer: 0,
        array_layer_count: Some(layers),
        ..Default::default()
    });
    let bg = TexBindGroup::new(
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas-array-bg"),
            layout: array_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view_mipped),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(mipmap_repeat_sampler),
                },
            ],
        }),
        &view_mipped,
        vk_fast::VkSamplerKind::AtlasMipmapRepeat,
    );
    // Vanilla `EnumWorldBlockLayer.CUTOUT_MIPPED`: Fancy Leaves & grass side overlays use the
    // full mipmap chain + 16× anisotropic filtering so distant forests never sparkle or thrash L1!
    let cutout_bg = TexBindGroup::new(
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas-array-cutout-mipped-bg"),
            layout: array_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view_mipped),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(mipmap_repeat_sampler),
                },
            ],
        }),
        &view_mipped,
        vk_fast::VkSamplerKind::AtlasMipmapRepeat,
    );
    (gpu_tex, bg, cutout_bg, lut, mip_levels)
}

pub(crate) fn upload_rgba_texture_with_mipmaps(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &RgbaTexture,
    requested_mips: u32,
    label: &str,
) -> (wgpu::Texture, wgpu::TextureView, u32) {
    let valid = tex.width > 0
        && tex.height > 0
        && tex.rgba.len() >= (tex.width as usize).saturating_mul(tex.height as usize) * 4;
    let fallback;
    let (width, height, pixels): (u32, u32, &[u8]) = if valid {
        (tex.width, tex.height, &tex.rgba)
    } else {
        fallback = valkyria_assets::vanilla_missing_texture();
        (fallback.width, fallback.height, &fallback.rgba)
    };
    let chain = generate_rgba_mipmaps(width, height, pixels, requested_mips);
    let mip_level_count = chain.len() as u32;

    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let gpu_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (mw, mh, data)) in chain.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu_tex,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * *mw),
                rows_per_image: Some(*mh),
            },
            wgpu::Extent3d {
                width: *mw,
                height: *mh,
                depth_or_array_layers: 1,
            },
        );
    }
    let view = gpu_tex.create_view(&wgpu::TextureViewDescriptor::default());
    (gpu_tex, view, mip_level_count)
}

pub(crate) fn upload_rgba_texture_with_handle(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &RgbaTexture,
    label: &str,
) -> (wgpu::Texture, wgpu::TextureView) {
    let valid = tex.width > 0
        && tex.height > 0
        && tex.rgba.len() >= (tex.width as usize).saturating_mul(tex.height as usize) * 4;
    let fallback;
    let (width, height, pixels): (u32, u32, &[u8]) = if valid {
        (tex.width, tex.height, &tex.rgba)
    } else {
        fallback = valkyria_assets::vanilla_missing_texture();
        (fallback.width, fallback.height, &fallback.rgba)
    };
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let gpu_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pixels[..(width as usize * height as usize * 4)],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * width),
            rows_per_image: Some(height),
        },
        size,
    );
    let view = gpu_tex.create_view(&wgpu::TextureViewDescriptor::default());
    (gpu_tex, view)
}

/// Intentional 1×1 opaque white texture used ONLY for untextured `ScreenTexture::Solid` color quads.
pub(crate) fn white_1x1() -> RgbaTexture {
    RgbaTexture {
        width: 1,
        height: 1,
        rgba: vec![255, 255, 255, 255],
    }
}

/// Reusable GPU sampler variant selected from a vanilla 1.8.9 `.png.mcmeta` `"texture"` section
/// (`TextureMetadataSection`: `blur` -> linear vs nearest, `clamp` -> clamp-to-edge vs repeat).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextureSamplerKind {
    NearestRepeat,
    NearestClamp,
    LinearRepeat,
    LinearClamp,
}

#[inline]
pub(crate) const fn sampler_kind_for_mcmeta(mcmeta: &TextureMcmeta) -> TextureSamplerKind {
    match (mcmeta.blur, mcmeta.clamp) {
        (false, false) => TextureSamplerKind::NearestRepeat,
        (false, true) => TextureSamplerKind::NearestClamp,
        (true, false) => TextureSamplerKind::LinearRepeat,
        (true, true) => TextureSamplerKind::LinearClamp,
    }
}

#[inline]
pub(crate) fn select_sampler_for_mcmeta<'a>(
    mcmeta: &TextureMcmeta,
    nearest_repeat: &'a wgpu::Sampler,
    nearest_clamp: &'a wgpu::Sampler,
    linear_repeat: &'a wgpu::Sampler,
    linear_clamp: &'a wgpu::Sampler,
) -> &'a wgpu::Sampler {
    match sampler_kind_for_mcmeta(mcmeta) {
        TextureSamplerKind::NearestRepeat => nearest_repeat,
        TextureSamplerKind::NearestClamp => nearest_clamp,
        TextureSamplerKind::LinearRepeat => linear_repeat,
        TextureSamplerKind::LinearClamp => linear_clamp,
    }
}

/// Initialize the dynamic custom player skin texture from `skin_steve` at its native dimensions
/// (supporting vanilla 64×64, legacy 64×32, and HD 128×128+ resource-pack skins), falling back
/// ONLY to vanilla's canonical missing texture if empty or invalid (never a synthetic solid fill).
pub(crate) fn resolve_custom_skin_init(skin_steve: &RgbaTexture) -> RgbaTexture {
    let expected = (skin_steve.width as usize)
        .saturating_mul(skin_steve.height as usize)
        .saturating_mul(4);
    if skin_steve.width > 0 && skin_steve.height > 0 && expected > 0 && skin_steve.rgba.len() >= expected
    {
        RgbaTexture {
            width: skin_steve.width,
            height: skin_steve.height,
            rgba: skin_steve.rgba[..expected].to_vec(),
        }
    } else {
        valkyria_assets::vanilla_missing_texture()
    }
}

/// Transparent 64×32 `[0, 0, 0, 0]` RGBA texture for the uninitialized custom cape slot
/// (never a synthetic solid crimson fallback).
pub(crate) fn transparent_cape_64x32() -> RgbaTexture {
    RgbaTexture {
        width: 64,
        height: 32,
        rgba: vec![0u8; 64 * 32 * 4],
    }
}

/// Convert active-pack [`BiomeColormaps`] (`256×256` grass + foliage RGBA) into mesher
/// [`BiomeColormapBuffers`], returning `None` if either colormap is missing or malformed.
pub fn biome_colormaps_to_buffers(cm: &BiomeColormaps) -> Option<BiomeColormapBuffers> {
    if cm.grass.width == 256
        && cm.grass.height == 256
        && cm.grass.rgba.len() == 256 * 256 * 4
        && cm.foliage.width == 256
        && cm.foliage.height == 256
        && cm.foliage.rgba.len() == 256 * 256 * 4
    {
        Some(BiomeColormapBuffers {
            grass_rgba: cm.grass.rgba.clone(),
            foliage_rgba: cm.foliage.rgba.clone(),
        })
    } else {
        None
    }
}

/// Resolve startup grass/foliage colormaps from active resource pack [`RenderResources`] first,
/// falling back to vanilla `client.zip` only when `resources.biome_colormaps` was not supplied.
pub(crate) fn resolve_startup_biome_colormaps(resources: &RenderResources) -> Option<BiomeColormapBuffers> {
    resources
        .biome_colormaps
        .as_ref()
        .and_then(biome_colormaps_to_buffers)
        .or_else(load_vanilla_biome_colormaps)
}

/// Sync all active-pack font metric tables (2D ASCII, 2D SGA, 3D Sign ASCII, and 65536-byte
/// `glyph_sizes.bin`) from a [`RenderResources`] bundle.
pub(crate) fn sync_font_metrics_from_resources(resources: &RenderResources) {
    if let Some(widths) = resources.ascii_char_widths.as_ref() {
        valkyria_ui::quad::set_ascii_glyph_advances(widths);
        valkyria_models::set_sign_ascii_glyph_advances(widths);
    }
    if let Some(misc) = resources.misc_hud_textures.as_ref() {
        valkyria_ui::quad::set_sga_glyph_advances(&misc.sga_glyph_advances);
    }
    if let Some(uni) = resources.unicode_font.as_ref() {
        if uni.glyph_sizes.len() >= 65_536 {
            let table = uni.glyph_sizes_array();
            valkyria_ui::quad::set_glyph_sizes(&table);
        } else if !uni.glyph_sizes.is_empty() {
            valkyria_ui::quad::set_unicode_glyph_sizes(&uni.glyph_sizes);
        }
    }
}

/// Sync all active-pack font metric tables (2D ASCII, 2D SGA, 3D Sign ASCII, and 65536-byte
/// `glyph_sizes.bin`) from a [`valkyria_assets::reload_snapshot::ResourceReloadSnapshot`].
pub fn sync_font_metrics_from_snapshot(
    snapshot: &valkyria_assets::reload_snapshot::ResourceReloadSnapshot,
) {
    valkyria_ui::quad::set_ascii_glyph_advances(&snapshot.ascii_char_widths);
    valkyria_ui::quad::set_sga_glyph_advances(&snapshot.sga_glyph_advances);
    valkyria_models::set_sign_ascii_glyph_advances(&snapshot.ascii_char_widths);
    if snapshot.unicode_glyph_sizes.len() >= 65_536 {
        let mut table = [0u8; 65_536];
        table.copy_from_slice(&snapshot.unicode_glyph_sizes[..65_536]);
        valkyria_ui::quad::set_glyph_sizes(&table);
    } else if !snapshot.unicode_glyph_sizes.is_empty() {
        valkyria_ui::quad::set_unicode_glyph_sizes(&snapshot.unicode_glyph_sizes);
    }
}

/// Crop a single named RGBA sub-texture (e.g. `"tnt_side"`) at its native stitched rectangle out of
/// a packed [`BlockAtlas`] so entity passes can bind it directly with `0..1` UVs (supports mixed-res packs).
pub(crate) fn extract_block_atlas_tile_rgba(atlas: &BlockAtlas, tile_name: &str) -> Option<RgbaTexture> {
    let (ox, oy, tw, th) = atlas.tile_rect_px(tile_name)?;
    if tw == 0 || th == 0 || ox + tw > atlas.width || oy + th > atlas.height {
        return None;
    }
    let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
    for row in 0..th {
        let start = (((oy + row) * atlas.width + ox) * 4) as usize;
        let end = start + (tw * 4) as usize;
        if end > atlas.rgba.len() {
            return None;
        }
        rgba.extend_from_slice(&atlas.rgba[start..end]);
    }
    Some(RgbaTexture {
        width: tw,
        height: th,
        rgba,
    })
}

/// Best-effort lookup of a vanilla 1.8.9 client archive path on disk.
pub(crate) fn find_vanilla_archive_path() -> Option<std::path::PathBuf> {
    if let Some(paths) = valkyria_core::game_paths::configured() {
        return paths.jar.is_file().then(|| paths.jar.clone());
    }
    let mut candidates = vec![
        std::path::PathBuf::from("client.zip"),
        std::path::PathBuf::from("1.8.9.jar"),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip"),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../1.8.9.jar"),
    ];
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("client.zip"));
        candidates.push(dir.join("1.8.9.jar"));
    }
    candidates.into_iter().find(|p| p.exists())
}

/// Best-effort lookup of a vanilla 1.8.9 client archive on disk so dedicated entity/environment
/// textures (`armorstand/wood.png`, `experience_orb.png`, `endercrystal.png`, `end_sky.png`, etc.)
/// load directly from the official jar even when callers pass minimal [`RenderResources`].
pub(crate) fn try_open_vanilla_archive() -> Option<valkyria_assets::VanillaAssets> {
    let path = find_vanilla_archive_path()?;
    valkyria_assets::VanillaAssets::open(&path).ok()
}

/// Build a unified 12-domain [`valkyria_assets::reload_snapshot::ResourceReloadSnapshot`],
/// matching [`RenderResources`], and optional [`BiomeColormapBuffers`] from vanilla
/// `client.zip`/`1.8.9.jar` overlaid with `pack_paths` (highest priority first).
pub(crate) fn reload_resource_snapshot_from_packs(
    pack_paths: &[std::path::PathBuf],
    active_lang: &str,
    mipmap_levels: u32,
) -> Option<(
    valkyria_assets::reload_snapshot::ResourceReloadSnapshot,
    RenderResources,
    Option<BiomeColormapBuffers>,
)> {
    let Some(base_path) = find_vanilla_archive_path() else {
        log::warn!("Resource pack hot-reload skipped: vanilla client.zip/1.8.9.jar not found");
        return None;
    };
    let valid_packs: Vec<std::path::PathBuf> = pack_paths
        .iter()
        .filter(|p| {
            if p.exists() {
                true
            } else {
                log::warn!("Skipping missing resource pack {:?}", p);
                false
            }
        })
        .cloned()
        .collect();
    let assets_dir = valkyria_core::game_paths::paths().assets.as_path();
    let assets_opt = if assets_dir.exists() {
        Some(assets_dir)
    } else {
        None
    };
    let base = match valkyria_assets::resource_packs::ResourcePackSource::open(&base_path) {
        Ok(b) => b,
        Err(e) => {
            log::warn!("Unified resource pack reload failed opening base jar: {e}");
            return None;
        }
    };
    let mut overlays = Vec::with_capacity(valid_packs.len());
    for pack_path in &valid_packs {
        match valkyria_assets::resource_packs::ResourcePackSource::open(pack_path) {
            Ok(source) => overlays.push(source),
            Err(e) => {
                log::warn!("Skipping unreadable resource pack {:?}: {e}", pack_path);
            }
        }
    }
    let stack = valkyria_assets::resource_packs::ResourcePackStack::with_overlays(base, overlays);
    let snapshot = match valkyria_assets::reload_snapshot::build_resource_reload_snapshot_from_stack(
        &stack,
        &base_path,
        assets_opt,
        active_lang,
        mipmap_levels,
    ) {
        Ok(s) => s,
        Err(e) => {
            log::warn!("Unified resource pack reload failed: {e}");
            return None;
        }
    };
    let mut baked_models = BakedBlockCache::new();
    let baked_count = baked_models.preload_common_from_stack(&stack);
    let colormaps = match (&snapshot.biome_grass_rgba, &snapshot.biome_foliage_rgba) {
        (Some(g), Some(f)) if g.len() == 256 * 256 * 4 && f.len() == 256 * 256 * 4 => {
            Some(BiomeColormapBuffers {
                grass_rgba: g.clone(),
                foliage_rgba: f.clone(),
            })
        }
        _ => None,
    };
    let render_res = RenderResources::from_reload_snapshot(&snapshot, Some(baked_models));
    log::info!(
        "Hot-reloaded all 12 resource domains ({} active overlays): blocks {}x{} ({} tiles, mip {}), items {}x{} ({} tiles), {} block icons, {} flipbooks, {} baked JSON models",
        snapshot.active_pack_names.len(),
        snapshot.block_atlas.width,
        snapshot.block_atlas.height,
        snapshot.block_atlas.tiles.len(),
        snapshot.block_effective_mipmaps,
        snapshot.item_atlas.width,
        snapshot.item_atlas.height,
        snapshot.item_atlas.tiles.len(),
        snapshot.block_icon_atlas.uvs.len(),
        snapshot.flipbooks.len(),
        baked_count,
    );
    Some((snapshot, render_res, colormaps))
}

#[cfg(test)]
pub(crate) fn rebuild_atlases_from_resource_packs(
    pack_paths: &[std::path::PathBuf],
) -> Option<(BlockAtlas, BlockAtlas, Option<BiomeColormapBuffers>)> {
    let (snapshot, _, colormaps) = reload_resource_snapshot_from_packs(pack_paths, "en_US", 4)?;
    Some((
        (*snapshot.block_atlas).clone(),
        (*snapshot.item_atlas).clone(),
        colormaps,
    ))
}

pub(crate) fn load_vanilla_biome_colormaps() -> Option<BiomeColormapBuffers> {
    let mut archive = try_open_vanilla_archive()?;
    let grass = archive
        .load_rgba_texture("assets/minecraft/textures/colormap/grass.png")
        .ok()?;
    let foliage = archive
        .load_rgba_texture("assets/minecraft/textures/colormap/foliage.png")
        .ok()?;
    if grass.width == 256
        && grass.height == 256
        && grass.rgba.len() == 256 * 256 * 4
        && foliage.width == 256
        && foliage.height == 256
        && foliage.rgba.len() == 256 * 256 * 4
    {
        Some(BiomeColormapBuffers {
            grass_rgba: grass.rgba,
            foliage_rgba: foliage.rgba,
        })
    } else {
        None
    }
}

/// Load a texture from an open archive or synthesize a distinct deterministic fallback texture
/// (never falling back to `steve.png`!).
pub(crate) fn load_archive_or_fallback(
    archive: &mut Option<valkyria_assets::VanillaAssets>,
    path: &str,
    w: u32,
    h: u32,
    tint: [u8; 4],
) -> RgbaTexture {
    if let Some(assets) = archive.as_mut()
        && let Ok(tex) = assets.load_rgba_texture(path)
        && tex.width > 0
        && tex.height > 0
        && !tex.rgba.is_empty()
    {
        return tex;
    }
    valkyria_assets::extra_textures::generate_fallback_texture(w, h, tint)
}

/// Convert vanilla `vignette.png` (black center = 0 -> white edges = 255, opaque alpha = 255)
/// into a `[255, 255, 255, luminance]` alpha mask so `ui_pipeline` alpha blending renders BOTH
/// cave darkness (`[0, 0, 0, a]`) AND red world-border warning (`[1, 0, 0, warn]`) cleanly on
/// startup AND after resource-pack hot-reloads.
pub(crate) fn vignette_luminance_to_alpha(src: &RgbaTexture) -> RgbaTexture {
    let mut out = src.clone();
    for px in out.rgba.chunks_exact_mut(4) {
        let lum = ((px[0] as u16 + px[1] as u16 + px[2] as u16) / 3) as u8;
        px[0] = 255;
        px[1] = 255;
        px[2] = 255;
        px[3] = lum;
    }
    out
}

/// Resize (nearest-neighbor) or copy `src` into exact `(dst_w, dst_h)` RGBA8 dimensions so fixed-size
/// dynamic GPU slots (`filled_map_tex` 128×128, `dynamic_banner_tex` 64×64) can initialize directly
/// from real vanilla/resource-pack `map_background.png` (e.g. 140×140) and `banner_base.png`.
pub(crate) fn fit_rgba_to_size(src: &RgbaTexture, dst_w: u32, dst_h: u32) -> RgbaTexture {
    let expected_dst = (dst_w as usize) * (dst_h as usize) * 4;
    if src.width == dst_w && src.height == dst_h && src.rgba.len() == expected_dst {
        return src.clone();
    }
    if src.width == 0
        || src.height == 0
        || src.rgba.len() < (src.width as usize) * (src.height as usize) * 4
    {
        return valkyria_assets::vanilla_missing_texture();
    }
    let mut rgba = vec![0u8; expected_dst];
    for dy in 0..dst_h {
        let sy = ((dy as u64 * src.height as u64) / dst_h as u64).min(src.height as u64 - 1) as usize;
        for dx in 0..dst_w {
            let sx = ((dx as u64 * src.width as u64) / dst_w as u64).min(src.width as u64 - 1) as usize;
            let s_off = (sy * src.width as usize + sx) * 4;
            let d_off = (dy as usize * dst_w as usize + dx as usize) * 4;
            rgba[d_off..d_off + 4].copy_from_slice(&src.rgba[s_off..s_off + 4]);
        }
    }
    RgbaTexture {
        width: dst_w,
        height: dst_h,
        rgba,
    }
}

/// Resolve the dedicated texture for a non-atlas [`ExtraEntityTexture`] without EVER falling back
/// to `steve.png`.
pub(crate) fn resolve_extra_entity_texture(
    kind: ExtraEntityTexture,
    resources: &RenderResources,
    archive: &mut Option<valkyria_assets::VanillaAssets>,
) -> RgbaTexture {
    if let Some(ref extra) = resources.extra_entity_assets {
        let from_bundle = match kind {
            ExtraEntityTexture::Paintings => Some(&extra.special_world.paintings),
            ExtraEntityTexture::ArmorLeather1 => Some(&extra.armor.leather_layer_1),
            ExtraEntityTexture::ArmorLeather2 => Some(&extra.armor.leather_layer_2),
            ExtraEntityTexture::ArmorLeather1Overlay => Some(&extra.armor.leather_layer_1_overlay),
            ExtraEntityTexture::ArmorLeather2Overlay => Some(&extra.armor.leather_layer_2_overlay),
            ExtraEntityTexture::ArmorChain1 => Some(&extra.armor.chainmail_layer_1),
            ExtraEntityTexture::ArmorChain2 => Some(&extra.armor.chainmail_layer_2),
            ExtraEntityTexture::ArmorIron1 => Some(&extra.armor.iron_layer_1),
            ExtraEntityTexture::ArmorIron2 => Some(&extra.armor.iron_layer_2),
            ExtraEntityTexture::ArmorDiamond1 => Some(&extra.armor.diamond_layer_1),
            ExtraEntityTexture::ArmorDiamond2 => Some(&extra.armor.diamond_layer_2),
            ExtraEntityTexture::ArmorGold1 => Some(&extra.armor.gold_layer_1),
            ExtraEntityTexture::ArmorGold2 => Some(&extra.armor.gold_layer_2),
            ExtraEntityTexture::EnchantingBook => Some(&extra.special_world.enchanting_table_book),
            ExtraEntityTexture::BeaconBeam => Some(&extra.special_world.beacon_beam),
            ExtraEntityTexture::ChestEnder => Some(&extra.special_world.chest_ender),
            ExtraEntityTexture::DoubleChest => Some(&extra.special_world.chest_normal_double),
            ExtraEntityTexture::TrappedChest => Some(&extra.special_world.chest_trapped),
            ExtraEntityTexture::TrappedDoubleChest => {
                Some(&extra.special_world.chest_trapped_double)
            }
            ExtraEntityTexture::MapBackground | ExtraEntityTexture::FilledMap => {
                Some(&extra.special_world.map_background)
            }
            ExtraEntityTexture::MapIcons => Some(&extra.special_world.map_icons),
            ExtraEntityTexture::DynamicBanner => Some(&extra.special_world.banner_base),
            ExtraEntityTexture::ArmorStand => extra.entity_variants.get("armorstand_wood"),
            ExtraEntityTexture::WitherSkeleton | ExtraEntityTexture::SkullWitherSkeleton => {
                extra.entity_variants.get("wither_skeleton")
            }
            ExtraEntityTexture::ZombieVillager => extra.entity_variants.get("zombie_villager"),
            ExtraEntityTexture::PigSaddle => extra.entity_variants.get("pig_saddle"),
            ExtraEntityTexture::SpiderEyes => extra.entity_variants.get("spider_eyes"),
            ExtraEntityTexture::EndermanEyes => extra.entity_variants.get("enderman_eyes"),
            ExtraEntityTexture::EnderDragonEyes => extra.entity_variants.get("dragon_eyes"),
            ExtraEntityTexture::WitherArmor => extra.entity_variants.get("wither_armor"),
            ExtraEntityTexture::WitherInvulnerable => {
                extra.entity_variants.get("wither_invulnerable")
            }
            ExtraEntityTexture::LeadKnot => extra.entity_variants.get("lead_knot"),
            ExtraEntityTexture::Alex => extra.entity_variants.get("alex"),
            ExtraEntityTexture::EndPortal => extra.entity_variants.get("end_portal"),
            ExtraEntityTexture::EndCrystal => extra.entity_variants.get("endercrystal"),
            ExtraEntityTexture::ExperienceOrb => extra.entity_variants.get("experience_orb"),
            ExtraEntityTexture::VillagerFarmer => extra.entity_variants.get("villager_farmer"),
            ExtraEntityTexture::VillagerLibrarian => {
                extra.entity_variants.get("villager_librarian")
            }
            ExtraEntityTexture::VillagerPriest => extra.entity_variants.get("villager_priest"),
            ExtraEntityTexture::VillagerSmith => extra.entity_variants.get("villager_smith"),
            ExtraEntityTexture::VillagerButcher => extra.entity_variants.get("villager_butcher"),
            ExtraEntityTexture::CatBlack => extra.entity_variants.get("cat_black"),
            ExtraEntityTexture::CatRed => extra.entity_variants.get("cat_red"),
            ExtraEntityTexture::CatSiamese => extra.entity_variants.get("cat_siamese"),
            ExtraEntityTexture::RabbitWhite => extra.entity_variants.get("rabbit_white"),
            ExtraEntityTexture::RabbitBlack => extra.entity_variants.get("rabbit_black"),
            ExtraEntityTexture::RabbitGold => extra.entity_variants.get("rabbit_gold"),
            ExtraEntityTexture::RabbitSalt => extra.entity_variants.get("rabbit_salt"),
            ExtraEntityTexture::RabbitWhiteSplotched => {
                extra.entity_variants.get("rabbit_white_splotched")
            }
            ExtraEntityTexture::RabbitToast => extra.entity_variants.get("rabbit_toast"),
            ExtraEntityTexture::RabbitCaerbannog => extra.entity_variants.get("rabbit_caerbannog"),
            ExtraEntityTexture::WolfTame => extra.entity_variants.get("wolf_tame"),
            ExtraEntityTexture::WolfAngry => extra.entity_variants.get("wolf_angry"),
            ExtraEntityTexture::GhastShooting => extra.entity_variants.get("ghast_shooting"),
            ExtraEntityTexture::GuardianElder => extra.entity_variants.get("guardian_elder"),
            ExtraEntityTexture::GuardianBeam => extra.entity_variants.get("guardian_beam"),
            ExtraEntityTexture::EndercrystalBeam => extra.entity_variants.get("endercrystal_beam"),
            ExtraEntityTexture::DragonExploding => extra.entity_variants.get("dragon_exploding"),
            ExtraEntityTexture::HorseWhite => extra.entity_variants.get("horse_white"),
            ExtraEntityTexture::HorseCreamy => extra.entity_variants.get("horse_creamy"),
            ExtraEntityTexture::HorseChestnut => extra.entity_variants.get("horse_chestnut"),
            ExtraEntityTexture::HorseBlack => extra.entity_variants.get("horse_black"),
            ExtraEntityTexture::HorseGray => extra.entity_variants.get("horse_gray"),
            ExtraEntityTexture::HorseDarkBrown => extra.entity_variants.get("horse_darkbrown"),
            ExtraEntityTexture::HorseDonkey => extra.entity_variants.get("donkey"),
            ExtraEntityTexture::HorseMule => extra.entity_variants.get("mule"),
            ExtraEntityTexture::HorseZombie => extra.entity_variants.get("horse_zombie"),
            ExtraEntityTexture::HorseSkeleton => extra.entity_variants.get("horse_skeleton"),
            ExtraEntityTexture::HorseMarkingsWhite => {
                extra.entity_variants.get("horse_markings_white")
            }
            ExtraEntityTexture::HorseMarkingsWhitefield => {
                extra.entity_variants.get("horse_markings_whitefield")
            }
            ExtraEntityTexture::HorseMarkingsWhitedots => {
                extra.entity_variants.get("horse_markings_whitedots")
            }
            ExtraEntityTexture::HorseMarkingsBlackdots => {
                extra.entity_variants.get("horse_markings_blackdots")
            }
            ExtraEntityTexture::HorseArmorIron => extra.entity_variants.get("horse_armor_iron"),
            ExtraEntityTexture::HorseArmorGold => extra.entity_variants.get("horse_armor_gold"),
            ExtraEntityTexture::HorseArmorDiamond => {
                extra.entity_variants.get("horse_armor_diamond")
            }
            ExtraEntityTexture::ChestChristmas => extra.entity_variants.get("chest_christmas"),
            ExtraEntityTexture::ChestChristmasDouble => {
                extra.entity_variants.get("chest_christmas_double")
            }
            _ => None,
        };
        if let Some(tex) = from_bundle {
            return tex.clone();
        }
    }

    if let Some(ref mv) = resources.mob_variants {
        let from_variants = match kind {
            ExtraEntityTexture::SheepFur => Some(&mv.sheep_fur),
            ExtraEntityTexture::CreeperArmor => Some(&mv.creeper_armor),
            ExtraEntityTexture::WolfCollar => Some(&mv.wolf_collar),
            ExtraEntityTexture::PigZombie => Some(&mv.zombie_pigman),
            ExtraEntityTexture::CaveSpider => Some(&mv.cave_spider),
            ExtraEntityTexture::Mooshroom => Some(&mv.mooshroom),
            ExtraEntityTexture::MagmaCube => Some(&mv.magma_cube),
            ExtraEntityTexture::Endermite => Some(&mv.endermite),
            _ => None,
        };
        if let Some(tex) = from_variants {
            return tex.clone();
        }
    }

    if kind == ExtraEntityTexture::EndPortalSky
        && let Some(ref env) = resources.environment_textures
    {
        return env.end_sky.clone();
    }

    match kind {
        ExtraEntityTexture::Tnt => {
            if let Some(cropped) = extract_block_atlas_tile_rgba(&resources.block_atlas, "tnt_side")
            {
                return cropped;
            }
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 16, 16, [215, 52, 40, 255])
        }
        ExtraEntityTexture::Arrow => {
            if let Some(ext) = resources.extended_mobs.as_ref() {
                return ext.arrow.clone();
            }
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 32, 32, [188, 152, 102, 255])
        }
        ExtraEntityTexture::ArmorStand => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [186, 152, 100, 255])
        }
        ExtraEntityTexture::ExperienceOrb => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [130, 255, 76, 255])
        }
        ExtraEntityTexture::EndCrystal => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [224, 110, 255, 255])
        }
        ExtraEntityTexture::Paintings => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 256, 256, [186, 134, 84, 255])
        }
        ExtraEntityTexture::EnchantingBook => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [172, 46, 46, 255])
        }
        ExtraEntityTexture::BeaconBeam => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 16, 16, [245, 252, 255, 255])
        }
        ExtraEntityTexture::ChestEnder => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [38, 62, 68, 255])
        }
        ExtraEntityTexture::ArmorLeather1 | ExtraEntityTexture::ArmorLeather2 => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [160, 101, 64, 255])
        }
        ExtraEntityTexture::ArmorLeather1Overlay | ExtraEntityTexture::ArmorLeather2Overlay => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [0, 0, 0, 0])
        }
        ExtraEntityTexture::ArmorChain1 | ExtraEntityTexture::ArmorChain2 => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [150, 154, 160, 255])
        }
        ExtraEntityTexture::ArmorIron1 | ExtraEntityTexture::ArmorIron2 => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [214, 214, 214, 255])
        }
        ExtraEntityTexture::ArmorDiamond1 | ExtraEntityTexture::ArmorDiamond2 => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [74, 237, 217, 255])
        }
        ExtraEntityTexture::ArmorGold1 | ExtraEntityTexture::ArmorGold2 => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [242, 214, 62, 255])
        }
        ExtraEntityTexture::FilledMap => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [214, 191, 146, 255])
        }
        ExtraEntityTexture::SignFont => resources.gui_textures.font_ascii.clone(),
        ExtraEntityTexture::DynamicBanner => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [240, 240, 240, 255])
        }
        ExtraEntityTexture::CustomPlayerSkin => {
            resolve_custom_skin_init(&resources.gui_textures.skin_steve)
        }
        ExtraEntityTexture::CustomCape => transparent_cape_64x32(),
        ExtraEntityTexture::Particles => {
            if let Some(p) = resources
                .particles_texture
                .as_ref()
                .or_else(|| resources.environment_textures.as_ref().map(|e| &e.particles))
            {
                p.clone()
            } else {
                load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [255, 255, 255, 255])
            }
        }
        ExtraEntityTexture::WitherInvulnerable => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [120, 180, 255, 255])
        }
        ExtraEntityTexture::PigSaddle => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [140, 84, 42, 255])
        }
        ExtraEntityTexture::SpiderEyes => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [220, 32, 32, 255])
        }
        ExtraEntityTexture::EndermanEyes => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [204, 0, 250, 255])
        }
        ExtraEntityTexture::EnderDragonEyes => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 256, 256, [224, 121, 250, 255])
        }
        ExtraEntityTexture::WitherArmor => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [130, 175, 220, 255])
        }
        ExtraEntityTexture::ZombieVillager => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [76, 122, 64, 255])
        }
        ExtraEntityTexture::SheepFur => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [238, 238, 238, 255])
        }
        ExtraEntityTexture::CreeperArmor => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [120, 180, 255, 255])
        }
        ExtraEntityTexture::WolfCollar => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [220, 48, 48, 255])
        }
        ExtraEntityTexture::PigZombie => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [196, 122, 122, 255])
        }
        ExtraEntityTexture::CaveSpider => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [24, 64, 72, 255])
        }
        ExtraEntityTexture::Mooshroom => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [164, 36, 32, 255])
        }
        ExtraEntityTexture::MagmaCube => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [72, 28, 18, 255])
        }
        ExtraEntityTexture::Endermite => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [44, 34, 58, 255])
        }
        ExtraEntityTexture::Alex => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [202, 158, 126, 255])
        }
        ExtraEntityTexture::DoubleChest => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 64, [168, 118, 56, 255])
        }
        ExtraEntityTexture::TrappedChest => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [168, 112, 52, 255])
        }
        ExtraEntityTexture::TrappedDoubleChest => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 64, [168, 112, 52, 255])
        }
        ExtraEntityTexture::EndPortal => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 256, 256, [18, 10, 32, 255])
        }
        ExtraEntityTexture::EndPortalSky => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [12, 10, 18, 255])
        }
        ExtraEntityTexture::LeadKnot => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 32, 32, [156, 120, 72, 255])
        }
        ExtraEntityTexture::MapBackground => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [214, 191, 146, 255])
        }
        ExtraEntityTexture::MapIcons => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 32, 32, [255, 255, 255, 255])
        }
        ExtraEntityTexture::WitherSkeleton => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [42, 42, 42, 255])
        }
        ExtraEntityTexture::VillagerFarmer
        | ExtraEntityTexture::VillagerLibrarian
        | ExtraEntityTexture::VillagerPriest
        | ExtraEntityTexture::VillagerSmith
        | ExtraEntityTexture::VillagerButcher => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [156, 118, 92, 255])
        }
        ExtraEntityTexture::CatBlack
        | ExtraEntityTexture::CatRed
        | ExtraEntityTexture::CatSiamese => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [190, 150, 96, 255])
        }
        ExtraEntityTexture::RabbitWhite
        | ExtraEntityTexture::RabbitBlack
        | ExtraEntityTexture::RabbitGold
        | ExtraEntityTexture::RabbitSalt
        | ExtraEntityTexture::RabbitWhiteSplotched
        | ExtraEntityTexture::RabbitToast
        | ExtraEntityTexture::RabbitCaerbannog => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [215, 200, 180, 255])
        }
        ExtraEntityTexture::WolfTame | ExtraEntityTexture::WolfAngry => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [210, 210, 210, 255])
        }
        ExtraEntityTexture::GhastShooting => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [242, 242, 242, 255])
        }
        ExtraEntityTexture::GuardianElder => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [188, 188, 178, 255])
        }
        ExtraEntityTexture::GuardianBeam | ExtraEntityTexture::EndercrystalBeam => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 32, 32, [220, 160, 255, 255])
        }
        ExtraEntityTexture::DragonExploding => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 256, 256, [210, 120, 255, 255])
        }
        ExtraEntityTexture::SkullSkeleton => {
            resolve_mob_skin_texture(MobTextureKey::Skeleton, resources, archive)
        }
        ExtraEntityTexture::SkullWitherSkeleton => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 32, [42, 42, 42, 255])
        }
        ExtraEntityTexture::SkullZombie => {
            resolve_mob_skin_texture(MobTextureKey::Zombie, resources, archive)
        }
        ExtraEntityTexture::SkullPlayer => {
            resolve_mob_skin_texture(MobTextureKey::Steve, resources, archive)
        }
        ExtraEntityTexture::SkullCreeper => {
            resolve_mob_skin_texture(MobTextureKey::Creeper, resources, archive)
        }
        ExtraEntityTexture::HorseBrown => {
            if let Some(ext) = resources.extended_mobs.as_ref() {
                return ext.horse.clone();
            }
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [139, 90, 43, 255])
        }
        ExtraEntityTexture::HorseWhite => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [238, 238, 238, 255])
        }
        ExtraEntityTexture::HorseCreamy => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [218, 186, 134, 255])
        }
        ExtraEntityTexture::HorseChestnut => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [164, 92, 54, 255])
        }
        ExtraEntityTexture::HorseBlack => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [44, 42, 46, 255])
        }
        ExtraEntityTexture::HorseGray => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [142, 144, 148, 255])
        }
        ExtraEntityTexture::HorseDarkBrown => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [86, 56, 36, 255])
        }
        ExtraEntityTexture::HorseDonkey | ExtraEntityTexture::HorseMule => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [126, 108, 94, 255])
        }
        ExtraEntityTexture::HorseZombie => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [74, 118, 62, 255])
        }
        ExtraEntityTexture::HorseSkeleton => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [212, 212, 206, 255])
        }
        ExtraEntityTexture::HorseMarkingsWhite
        | ExtraEntityTexture::HorseMarkingsWhitefield
        | ExtraEntityTexture::HorseMarkingsWhitedots => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [255, 255, 255, 0])
        }
        ExtraEntityTexture::HorseMarkingsBlackdots => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [28, 28, 28, 0])
        }
        ExtraEntityTexture::HorseArmorIron => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [212, 214, 218, 255])
        }
        ExtraEntityTexture::HorseArmorGold => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [242, 214, 62, 255])
        }
        ExtraEntityTexture::HorseArmorDiamond => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 128, 128, [74, 237, 217, 255])
        }
        ExtraEntityTexture::ChestNormal => {
            resolve_mob_skin_texture(MobTextureKey::ChestNormal, resources, archive)
        }
        ExtraEntityTexture::ChestChristmas => {
            load_archive_or_fallback(archive, kind.vanilla_asset_path(), 64, 64, [186, 42, 42, 255])
        }
        ExtraEntityTexture::ChestChristmasDouble => load_archive_or_fallback(
            archive,
            kind.vanilla_asset_path(),
            128,
            64,
            [186, 42, 42, 255],
        ),
        ExtraEntityTexture::BlockAtlas | ExtraEntityTexture::ItemAtlas => {
            valkyria_assets::vanilla_missing_texture()
        }
    }
}

/// Resolve a mob/object skin texture for [`MobTextureKey`] without EVER falling back non-Steve
/// entities (arrows, boats, minecarts, mobs, etc.) to `steve.png`.
pub(crate) fn resolve_mob_skin_texture(
    key: MobTextureKey,
    resources: &RenderResources,
    archive: &mut Option<valkyria_assets::VanillaAssets>,
) -> RgbaTexture {
    let name = mob_texture_key_name(key);
    if let Some(tex) = resources
        .mob_textures
        .get(name)
        .or_else(|| resources.extended_mobs.as_ref().and_then(|ext| ext.get(name)))
    {
        return tex.clone();
    }
    if key == MobTextureKey::Steve {
        return resources.gui_textures.skin_steve.clone();
    }
    let archive_path = valkyria_assets::VANILLA_MOB_SKIN_PATHS
        .iter()
        .chain(valkyria_assets::extra_textures::EXTENDED_MOB_SKIN_PATHS.iter())
        .find_map(|&(k, p)| (k == name).then_some(p));
    let (w, h) = key.texture_dimensions();
    if let Some(path) = archive_path {
        load_archive_or_fallback(archive, path, w as u32, h as u32, [196, 196, 196, 255])
    } else {
        valkyria_assets::extra_textures::generate_fallback_texture(
            w as u32,
            h as u32,
            [196, 196, 196, 255],
        )
    }
}

/// Load vanilla 1.8.9 Cyrillic bitmap font sheet (`assets/minecraft/textures/font/unicode_page_04.png`)
/// via `valkyria_assets::extra_textures::UnicodeFontAssets`, falling back gracefully if absent.
pub(crate) fn resolve_unicode_page_04_texture(
    archive: &mut Option<valkyria_assets::VanillaAssets>,
) -> RgbaTexture {
    if let Some(assets) = archive.as_mut() {
        return valkyria_assets::extra_textures::UnicodeFontAssets::load(assets).unicode_page_04;
    }
    valkyria_assets::extra_textures::generate_fallback_texture(256, 256, [255, 255, 255, 255])
}

pub(crate) fn fallback_gui_textures() -> VanillaGuiTextures {
    let missing = valkyria_assets::vanilla_missing_texture();
    VanillaGuiTextures {
        font_ascii: missing.clone(),
        gui_widgets: missing.clone(),
        gui_icons: missing.clone(),
        skin_steve: missing,
    }
}

pub(crate) fn fallback_render_resources(
    block_atlas: BlockAtlas,
    gui_textures: VanillaGuiTextures,
) -> RenderResources {
    let mut skins = HashMap::new();
    skins.insert("steve".to_owned(), gui_textures.skin_steve.clone());
    let missing = valkyria_assets::vanilla_missing_texture();
    let item_atlas = BlockAtlas {
        width: missing.width,
        height: missing.height,
        tile_size: missing.width,
        grid_cols: 1,
        rgba: missing.rgba.clone(),
        tiles: HashMap::new(),
    };
    RenderResources {
        block_atlas,
        item_atlas,
        block_icon_atlas: None,
        gui_textures,
        mob_textures: VanillaMobTextures { skins },
        extended_mobs: None,
        screen_textures: VanillaScreenTextures {
            inventory: missing.clone(),
            generic_54: missing.clone(),
            crafting_table: missing.clone(),
            furnace: missing.clone(),
            options_background: missing.clone(),
            title_minecraft: missing.clone(),
            creative_items: missing.clone(),
            creative_search: missing.clone(),
            creative_tabs: missing.clone(),
            creative_inventory: missing.clone(),
            anvil: missing.clone(),
            enchanting_table: missing.clone(),
            brewing_stand: missing.clone(),
            dispenser: missing.clone(),
            hopper: missing,
        },
        baked_models: None,
        particles_texture: None,
        environment_textures: None,
        extra_entity_assets: None,
        misc_hud_textures: None,
        mob_variants: None,
        unicode_font: None,
        biome_colormaps: None,
        glint_mcmeta: None,
        block_effective_mipmaps: 4,
        ascii_char_widths: None,
    }
}
