// GPU-Projected Retained 3D World Nametag Shader (`RendererLivingEntity.renderLivingLabel`).
//
// Glyph & plate vertices stay resident on the GPU in unscaled local font pixels centered at (0, 0).
// Every frame the CPU uploads only a compact `vec4<f32>` array of `[world_x, world_y, world_z, text_alpha]`
// anchors (zero per-frame glyph rebuilding, zero `§` parsing, zero vertex uploads on camera motion!).

struct UiUniforms {
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u_ui: UiUniforms;

@group(0) @binding(1)
var t_atlas: texture_2d<f32>;

@group(0) @binding(2)
var s_atlas: sampler;

@group(0) @binding(3)
var t_glint: texture_2d<f32>;

@group(0) @binding(4)
var s_glint: sampler;

struct NametagGlobals {
    view_proj: mat4x4<f32>,
    // x = 2.0 / display_w, y = 2.0 / display_h, z = 0.026666668 * (display_h * 0.5) / tan(fov/2), w = display_w
    screen_params: vec4<f32>,
    // x = display_h, y = 0.05 * gui_scale, z = 8.0 * gui_scale, w = 0.0
    scale_bounds: vec4<f32>,
};

@group(1) @binding(0)
var<uniform> tag_globals: NametagGlobals;

@group(1) @binding(1)
var<storage, read> tag_anchors: array<vec4<f32>>;

struct NametagVertexIn {
    @location(0) local_px: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) tag_index: u32,
};

struct NametagVertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: NametagVertexIn) -> NametagVertexOut {
    var out: NametagVertexOut;
    let anchor = tag_anchors[in.tag_index];
    if (anchor.w < 0.0) {
        out.clip_position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.uv = in.uv;
        out.color = vec4<f32>(0.0);
        return out;
    }

    let clip = tag_globals.view_proj * vec4<f32>(anchor.xyz, 1.0);
    if (clip.w <= 0.1) {
        out.clip_position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.uv = in.uv;
        out.color = vec4<f32>(0.0);
        return out;
    }

    let ndc = clip.xyz / clip.w;
    if (abs(ndc.x) > 1.35 || abs(ndc.y) > 1.35 || ndc.z < 0.0 || ndc.z > 1.0) {
        out.clip_position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.uv = in.uv;
        out.color = vec4<f32>(0.0);
        return out;
    }

    let eff_scale = clamp(
        tag_globals.screen_params.z / clip.w,
        tag_globals.scale_bounds.y,
        tag_globals.scale_bounds.z,
    );
    let sx = (ndc.x * 0.5 + 0.5) * tag_globals.screen_params.w + in.local_px.x * eff_scale;
    let sy = (0.5 - ndc.y * 0.5) * tag_globals.scale_bounds.x + in.local_px.y * eff_scale;

    let out_ndc_x = sx * tag_globals.screen_params.x - 1.0;
    let out_ndc_y = 1.0 - sy * tag_globals.screen_params.y;
    out.clip_position = vec4<f32>(out_ndc_x, out_ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    var col = in.color;
    if (in.uv.x >= 0.0) {
        col.a = col.a * anchor.w;
    }
    out.color = col;
    return out;
}

@fragment
fn fs_main(in: NametagVertexOut) -> @location(0) vec4<f32> {
    if (in.uv.x < 0.0) {
        if (in.color.a <= 0.004) {
            discard;
        }
        return vec4<f32>(in.color.rgb * in.color.a, in.color.a);
    }
    let clamped_uv = clamp(in.uv, vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0));
    let sampled = textureSampleLevel(t_atlas, s_atlas, clamped_uv, 0.0);
    let out_a = sampled.a * in.color.a;
    if (out_a <= 0.004) {
        discard;
    }
    let out_rgb = sampled.rgb * in.color.rgb;
    return vec4<f32>(out_rgb * out_a, out_a);
}
