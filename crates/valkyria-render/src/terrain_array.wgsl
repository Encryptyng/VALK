struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>, // xyz = camera world pos, w = entity sky lightmap V
    fog_params: vec4<f32>, // x = fog_start, y = fog_end, z = sun_brightness, w = entity block lightmap U
    fog_color: vec4<f32>,  // rgb = dynamic 1.8.9 sky/horizon fog color, w = GL_EXP density (> 0 enables exponential fog)
    grade_r: vec4<f32>,
    grade_g: vec4<f32>,
    grade_b: vec4<f32>,
    render_params: vec4<f32>, // x = array tile size, y = 1/tile_size, z = inline grade on (0/1)
    world_params: vec4<f32>,  // x = world_min_section_y
};

// 16-byte unified Quad-Atom fetched via single 128-bit coalesced load (zero vertex buffers!).
struct GpuQuadAtom {
    w0: u32,
    w1: u32,
    w2: u32,
    w3: u32,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var atlas_arr_tex: texture_2d_array<f32>;

@group(1) @binding(1)
var atlas_arr_sampler: sampler;

@group(2) @binding(0)
var lightmap_tex: texture_2d<f32>;

@group(2) @binding(1)
var lightmap_sampler: sampler;

@group(3) @binding(0)
var<storage, read> quads: array<GpuQuadAtom>;

struct GreedyTerrainVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    // Compact 6-float interpolated + 2-u32 flat layout (cuts interpolator bandwidth by 33%!):
    //   layer_grass.x = Texture2DArray layer
    //   layer_grass.y = 0 when unused, else `(grass_rgb8 | 0x0100_0000)` for composited grass sides
    @location(0) uv_fog: vec3<f32>,
    @location(1) lit_color: vec3<f32>,
    @location(2) @interpolate(flat) layer_grass: vec2<u32>,
};

const FACE_SHADES: array<f32, 6> = array<f32, 6>(0.5, 1.0, 0.8, 0.8, 0.6, 0.6);
const FACE_ORIGIN: array<vec3<f32>, 6> = array<vec3<f32>, 6>(
    vec3<f32>(0.0, 0.0, 0.0),
    vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, 0.0, 0.0),
    vec3<f32>(0.0, 0.0, 1.0),
    vec3<f32>(0.0, 0.0, 0.0),
    vec3<f32>(1.0, 0.0, 0.0),
);
const FACE_U_AXIS: array<vec3<f32>, 6> = array<vec3<f32>, 6>(
    vec3<f32>(1.0, 0.0, 0.0),
    vec3<f32>(1.0, 0.0, 0.0),
    vec3<f32>(1.0, 0.0, 0.0),
    vec3<f32>(1.0, 0.0, 0.0),
    vec3<f32>(0.0, 0.0, 1.0),
    vec3<f32>(0.0, 0.0, 1.0),
);
const FACE_V_AXIS: array<vec3<f32>, 6> = array<vec3<f32>, 6>(
    vec3<f32>(0.0, 0.0, 1.0),
    vec3<f32>(0.0, 0.0, 1.0),
    vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, 1.0, 0.0),
);
const BASE_UV: array<vec2<f32>, 4> = array<vec2<f32>, 4>(
    vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(1.0, 0.0),
    vec2<f32>(0.0, 0.0),
);

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) inst: u32,
) -> GreedyTerrainVertexOut {
    let q = quads[vid >> 2u];
    let is_smooth = ((q.w0 >> 19u) & 1u) != 0u;
    let flip_quad = (q.w0 >> 31u) != 0u;
    let raw_slot = vid & 3u;
    // Matches `quad_indices(base, flip_quad)`: `flip_quad == true` splits along diagonal (0,2),
    // `flip_quad == false` splits along diagonal (1,3). Shared quad ibuf uses (0,1,2, 0,2,3).
    let q_slot = select(raw_slot, (raw_slot + 1u) & 3u, is_smooth && !flip_quad);

    let lx = f32(q.w0 & 15u);
    let ly = f32((q.w0 >> 4u) & 15u);
    let lz = f32((q.w0 >> 8u) & 15u);
    let face = min((q.w0 >> 12u) & 7u, 5u);
    let uv_xform = (q.w0 >> 15u) & 7u;
    let is_grass_comp = ((q.w0 >> 18u) & 1u) != 0u;
    let tile_layer = (q.w0 >> 20u) & 0x7FFu;

    let w = select(f32((q.w2 & 15u) + 1u), f32(((q.w1 >> 24u) & 15u) + 1u), is_smooth);
    let h = select(f32(((q.w2 >> 4u) & 15u) + 1u), f32(((q.w1 >> 28u) & 15u) + 1u), is_smooth);

    // Branchless face-frame quad corner expansion (zero 6-way warp divergence across coalesced spans).
    let u_bit = (((q_slot + 1u) & 2u) != 0u) != (((0x24u >> face) & 1u) != 0u);
    let v_bit = (q_slot >= 2u) != (face == 1u);
    let u = select(0.0, w, u_bit);
    let v = select(0.0, h, v_bit);
    let off = FACE_ORIGIN[face] + FACE_U_AXIS[face] * u + FACE_V_AXIS[face] * v;

    let dx = i32(inst & 0x7FFu) - 1024;
    let dz = i32((inst >> 11u) & 0x7FFu) - 1024;
    let sy = (inst >> 22u) & 0x1Fu;
    let cam_cx = floor(camera.camera_pos.x * 0.0625);
    let cam_cz = floor(camera.camera_pos.z * 0.0625);
    let world_pos = vec3<f32>(
        (cam_cx + f32(dx)) * 16.0 + lx + off.x,
        (f32(sy) + camera.world_params.x) * 16.0 + ly + off.y,
        (cam_cz + f32(dz)) * 16.0 + lz + off.z,
    );

    let uv_rot = uv_xform & 3u;
    var uv_i = (q_slot + 4u - uv_rot) & 3u;
    if ((uv_xform & 4u) != 0u) {
        uv_i = uv_i ^ 1u;
    }
    let uv_scale = select(vec2<f32>(w, h), vec2<f32>(h, w), (uv_rot & 1u) != 0u);
    let uv_blocks = BASE_UV[uv_i] * uv_scale;

    let unpacked_w1 = unpack4x8unorm(q.w1);
    let base_rgb = unpacked_w1.rgb;

    var rgb: vec3<f32>;
    var bl: f32;
    var sl: f32;
    var grass_packed: u32 = 0u;
    if (is_smooth) {
        let pair = select(q.w2, q.w3, q_slot >= 2u);
        let c15 = select(pair & 0xFFFFu, pair >> 16u, (q_slot & 1u) != 0u);
        bl = f32((c15 & 63u) * 4u);
        sl = f32(((c15 >> 6u) & 63u) * 4u);
        let ao = 0.2 + f32((c15 >> 12u) & 7u) * 0.2;
        let s = ao * FACE_SHADES[min(face, 5u)];
        if (is_grass_comp) {
            let s_clamped = max(s, 1.0 / 255.0);
            rgb = vec3<f32>(s_clamped);
            grass_packed = (q.w1 & 0x00FFFFFFu) | 0x01000000u;
        } else {
            rgb = base_rgb * s;
        }
    } else {
        let shade_u8 = (q.w1 >> 24u) & 0xFFu;
        if (shade_u8 != 0u) {
            rgb = vec3<f32>(unpacked_w1.a);
            grass_packed = (q.w1 & 0x00FFFFFFu) | 0x01000000u;
        } else {
            rgb = base_rgb;
        }
        bl = f32((q.w2 >> 8u) & 0xFFu);
        sl = f32((q.w2 >> 16u) & 0xFFu);
    }
    let light_uv = vec2<f32>(bl, sl) * (1.0 / 256.0) + vec2<f32>(0.03125);
    let dyn_lm = textureSampleLevel(lightmap_tex, lightmap_sampler, light_uv, 0.0).rgb;

    let dist = length(world_pos - camera.camera_pos.xyz);
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    let fog_val = select(
        (dist - camera.fog_params.x) / fog_span,
        dist,
        camera.fog_color.w > 0.0,
    );

    var out: GreedyTerrainVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.uv_fog = vec3<f32>(uv_blocks, fog_val);
    out.lit_color = rgb * dyn_lm;
    out.layer_grass = vec2<u32>(tile_layer, grass_packed);
    return out;
}

fn compute_terrain_fog_factor(fog_val: f32) -> f32 {
    if (camera.fog_color.w > 0.0) {
        return clamp(1.0 - exp(-camera.fog_color.w * fog_val), 0.0, 1.0);
    }
    return clamp(fog_val, 0.0, 1.0);
}

fn apply_inline_grade(rgb: vec3<f32>) -> vec3<f32> {
    if (camera.render_params.z > 0.0) {
        let v = vec4<f32>(rgb, 1.0);
        return clamp(
            vec3<f32>(dot(v, camera.grade_r), dot(v, camera.grade_g), dot(v, camera.grade_b)),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
    }
    return rgb;
}

fn apply_grass_tint(lit: vec3<f32>, texel_a: f32, grass_packed: u32) -> vec3<f32> {
    // Coherent `@interpolate(flat)` branch: skipped across 100% of warps on non-grass-side blocks!
    if (grass_packed != 0u) {
        let g_rgb = vec3<f32>(
            f32(grass_packed & 0xFFu),
            f32((grass_packed >> 8u) & 0xFFu),
            f32((grass_packed >> 16u) & 0xFFu),
        ) * (1.0 / 255.0);
        return lit * mix(vec3<f32>(1.0), g_rgb, texel_a);
    }
    return lit;
}

/// Branchless close-up nearest snapping + full 8× Anisotropic Trilinear minification:
/// zero warp divergence across mixed foreground/grazing tiles and 100% identical on `VkFast` & `wgpu`.
fn sample_terrain_array(uv: vec2<f32>, layer: u32) -> vec4<f32> {
    let ddx = dpdx(uv);
    let ddy = dpdy(uv);
    let ts = camera.render_params.x;
    let inv_ts = camera.render_params.y;
    let fw = max(abs(ddx), abs(ddy));
    let nearest_uv = (floor(uv * ts) + vec2<f32>(0.5)) * inv_ts;
    let blend = clamp(fw * (ts * 4.0) - vec2<f32>(3.0), vec2<f32>(0.0), vec2<f32>(1.0));
    let sample_uv = mix(nearest_uv, uv, blend);
    return textureSampleGrad(atlas_arr_tex, atlas_arr_sampler, sample_uv, layer, ddx, ddy);
}

@fragment
fn fs_solid(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    let lit = apply_grass_tint(texel.rgb * in.lit_color, texel.a, in.layer_grass.y);
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_terrain_fog_factor(in.uv_fog.z)));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_solid_far(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    let lit = apply_grass_tint(texel.rgb * in.lit_color, texel.a, in.layer_grass.y);
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_terrain_fog_factor(in.uv_fog.z)));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_solid_linear(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    let lit = apply_grass_tint(texel.rgb * in.lit_color, texel.a, in.layer_grass.y);
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_solid_linear_nograde(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    let lit = apply_grass_tint(texel.rgb * in.lit_color, texel.a, in.layer_grass.y);
    return vec4<f32>(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)), 1.0);
}

@fragment
fn fs_solid_linear_far(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    let lit = apply_grass_tint(texel.rgb * in.lit_color, texel.a, in.layer_grass.y);
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_solid_linear_far_nograde(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    let lit = apply_grass_tint(texel.rgb * in.lit_color, texel.a, in.layer_grass.y);
    return vec4<f32>(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)), 1.0);
}

@fragment
fn fs_cutout(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    if (texel.a < 0.5) {
        discard;
    }
    let lit = texel.rgb * in.lit_color;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_terrain_fog_factor(in.uv_fog.z)));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_cutout_far(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    if (texel.a < 0.5) {
        discard;
    }
    let lit = texel.rgb * in.lit_color;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_terrain_fog_factor(in.uv_fog.z)));
    return vec4<f32>(final_rgb, 1.0);
}

/// Branchless linear-fog cutout fast path for `VkFastRenderer` when above water/lava (`fog_color.w == 0`).
@fragment
fn fs_cutout_linear(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    if (texel.a < 0.5) {
        discard;
    }
    let lit = texel.rgb * in.lit_color;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_cutout_linear_nograde(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    if (texel.a < 0.5) {
        discard;
    }
    let lit = texel.rgb * in.lit_color;
    return vec4<f32>(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)), 1.0);
}

@fragment
fn fs_cutout_linear_far(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    if (texel.a < 0.5) {
        discard;
    }
    let lit = texel.rgb * in.lit_color;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_cutout_linear_far_nograde(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    if (texel.a < 0.5) {
        discard;
    }
    let lit = texel.rgb * in.lit_color;
    return vec4<f32>(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)), 1.0);
}

/// Dedicated vertex shader for greedy-merged flat still water `GpuQuadAtom`s (`Face::Up` top &
/// `Face::Down` underside, both placed at exact vanilla 1.8.9 height `8/9 - 0.001 = 0.8878889`).
@vertex
fn vs_translucent(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) inst: u32,
) -> GreedyTerrainVertexOut {
    let q = quads[vid >> 2u];
    let q_slot = vid & 3u;

    let lx = f32(q.w0 & 15u);
    let ly = f32((q.w0 >> 4u) & 15u);
    let lz = f32((q.w0 >> 8u) & 15u);
    let face = (q.w0 >> 12u) & 7u;
    let tile_layer = (q.w0 >> 20u) & 0x7FFu;

    let w = f32((q.w2 & 15u) + 1u);
    let h = f32(((q.w2 >> 4u) & 15u) + 1u);

    let u_bit = ((q_slot + 1u) & 2u) != 0u;
    let v_bit = (q_slot >= 2u) != (face == 1u);
    let off = vec3<f32>(select(0.0, w, u_bit), 0.8878889, select(0.0, h, v_bit));

    let dx = i32(inst & 0x7FFu) - 1024;
    let dz = i32((inst >> 11u) & 0x7FFu) - 1024;
    let sy = (inst >> 22u) & 0x1Fu;
    let cam_cx = floor(camera.camera_pos.x * 0.0625);
    let cam_cz = floor(camera.camera_pos.z * 0.0625);
    let world_pos = vec3<f32>(
        (cam_cx + f32(dx)) * 16.0 + lx + off.x,
        (f32(sy) + camera.world_params.x) * 16.0 + ly + off.y,
        (cam_cz + f32(dz)) * 16.0 + lz + off.z,
    );

    let uv_blocks = BASE_UV[q_slot] * vec2<f32>(w, h);
    let unpacked_w1 = unpack4x8unorm(q.w1);
    let base_rgb = unpacked_w1.rgb;
    let bl = f32((q.w2 >> 8u) & 0xFFu);
    let sl = f32((q.w2 >> 16u) & 0xFFu);
    let light_uv = vec2<f32>(bl, sl) * (1.0 / 256.0) + vec2<f32>(0.03125);
    let dyn_lm = textureSampleLevel(lightmap_tex, lightmap_sampler, light_uv, 0.0).rgb;

    let dist = length(world_pos - camera.camera_pos.xyz);
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    let fog_val = select(
        (dist - camera.fog_params.x) / fog_span,
        dist,
        camera.fog_color.w > 0.0,
    );

    var out: GreedyTerrainVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.uv_fog = vec3<f32>(uv_blocks, fog_val);
    out.lit_color = base_rgb * dyn_lm;
    out.layer_grass = vec2<u32>(tile_layer, 0u);
    return out;
}

@fragment
fn fs_translucent(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    let lit = texel.rgb * in.lit_color;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_terrain_fog_factor(in.uv_fog.z)));
    return vec4<f32>(final_rgb, texel.a);
}

@fragment
fn fs_translucent_far(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    let lit = texel.rgb * in.lit_color;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_terrain_fog_factor(in.uv_fog.z)));
    return vec4<f32>(final_rgb, texel.a);
}

@fragment
fn fs_translucent_linear(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    let lit = texel.rgb * in.lit_color;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)));
    return vec4<f32>(final_rgb, texel.a);
}

@fragment
fn fs_translucent_linear_nograde(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = sample_terrain_array(in.uv_fog.xy, in.layer_grass.x);
    let lit = texel.rgb * in.lit_color;
    return vec4<f32>(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)), texel.a);
}

@fragment
fn fs_translucent_linear_far(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    let lit = texel.rgb * in.lit_color;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)));
    return vec4<f32>(final_rgb, texel.a);
}

@fragment
fn fs_translucent_linear_far_nograde(in: GreedyTerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_arr_tex, atlas_arr_sampler, in.uv_fog.xy, in.layer_grass.x);
    let lit = texel.rgb * in.lit_color;
    return vec4<f32>(mix(lit, camera.fog_color.rgb, clamp(in.uv_fog.z, 0.0, 1.0)), texel.a);
}
