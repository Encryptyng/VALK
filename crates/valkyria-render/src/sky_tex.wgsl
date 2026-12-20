struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    fog_params: vec4<f32>,
    fog_color: vec4<f32>,
    grade_r: vec4<f32>,
    grade_g: vec4<f32>,
    grade_b: vec4<f32>,
    render_params: vec4<f32>,
    world_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var sky_tex: texture_2d<f32>;

@group(1) @binding(1)
var sky_sampler: sampler;

struct SkyVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct SkyVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) dist: f32,
    @location(3) ray: vec3<f32>,
};

@vertex
fn vs_main(in: SkyVertexIn) -> SkyVertexOut {
    var out: SkyVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.ray = in.pos - camera.camera_pos.xyz;
    out.dist = length(out.ray);
    return out;
}

/// Far-plane celestial/End-sky vertex entry (`z = 0.99999994 * w`) rendered AFTER opaque
/// terrain & entities with `CompareOp::LESS_OR_EQUAL` so Early-Z/Hi-Z rejects occluded sky pixels.
@vertex
fn vs_sky_far(in: SkyVertexIn) -> SkyVertexOut {
    var out: SkyVertexOut;
    let cp = camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.clip_pos = vec4<f32>(cp.x, cp.y, cp.w * 0.99999994, cp.w);
    out.uv = in.uv;
    out.color = in.color;
    out.ray = in.pos - camera.camera_pos.xyz;
    out.dist = length(out.ray);
    return out;
}

fn compute_fog_factor(dist: f32) -> f32 {
    if (camera.fog_color.w > 0.0) {
        return clamp(1.0 - exp(-camera.fog_color.w * dist), 0.0, 1.0);
    }
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    return clamp((dist - camera.fog_params.x) / fog_span, 0.0, 1.0);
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

fn apply_inline_grade_linear(rgb: vec3<f32>) -> vec3<f32> {
    if (camera.render_params.z > 0.0) {
        return max(
            vec3<f32>(dot(rgb, camera.grade_r.xyz), dot(rgb, camera.grade_g.xyz), dot(rgb, camera.grade_b.xyz)),
            vec3<f32>(0.0),
        );
    }
    return rgb;
}

@fragment
fn fs_main(in: SkyVertexOut) -> @location(0) vec4<f32> {
    // Alpha > 1 marks a panorama. RGB carries cos(yaw), sin(yaw), exposure.
    if in.color.a > 1.5 {
        let d = normalize(in.ray);
        let x = d.x * in.color.x - d.z * in.color.y;
        let z = d.z * in.color.x + d.x * in.color.y;
        let v = 0.5 - asin(clamp(d.y, -1.0, 1.0)) / 3.14159265;
        let edge = 0.5 / f32(textureDimensions(sky_tex).y);
        let uv = vec2<f32>(0.5 - atan2(x,z) / 6.28318531, clamp(v,edge,1.0-edge));
        return vec4<f32>(apply_inline_grade(textureSampleLevel(sky_tex,sky_sampler,uv,0.0).rgb * in.color.z), 1.0);
    }
    let texel = textureSampleLevel(sky_tex, sky_sampler, in.uv, 0.0);
    let out_col = texel * in.color;
    if (out_col.a < 0.01) {
        discard;
    }
    return vec4<f32>(apply_inline_grade(out_col.rgb), out_col.a);
}

/// Fogged world-space textured pass for 3D clouds (`clouds.png`), rain (`rain.png`), and snow (`snow.png`).
@fragment
fn fs_world_fogged(in: SkyVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(sky_tex, sky_sampler, in.uv);
    let out_col = texel * in.color;
    if (out_col.a < 0.01) {
        discard;
    }
    let fog_factor = compute_fog_factor(in.dist);
    let fogged_rgb = apply_inline_grade(mix(out_col.rgb, camera.fog_color.rgb, fog_factor));
    return vec4<f32>(fogged_rgb, out_col.a);
}

/// GPU-cached 3D cloud pass multiplying time-of-day/rain RGB tint `[camera_pos.w, fog_params.z, fog_params.w]`
/// so the cloud mesh stays resident on GPU across thousands of frames without CPU rebuilding.
@fragment
fn fs_clouds_fogged(in: SkyVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(sky_tex, sky_sampler, in.uv);
    let tint = vec3<f32>(camera.camera_pos.w, camera.fog_params.z, camera.fog_params.w);
    let out_col = vec4<f32>(texel.rgb * in.color.rgb * tint, texel.a * in.color.a);
    if (out_col.a < 0.01) {
        discard;
    }
    let fog_factor = compute_fog_factor(in.dist);
    let fogged_rgb = apply_inline_grade(mix(out_col.rgb, camera.fog_color.rgb, fog_factor));
    return vec4<f32>(fogged_rgb, out_col.a);
}

/// Additive WorldBorder forcefield pass (`forcefield.png`, `GL_SRC_ALPHA, GL_ONE`) with distance fog attenuation.
@fragment
fn fs_world_border(in: SkyVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(sky_tex, sky_sampler, in.uv);
    let out_col = texel * in.color;
    if (out_col.a < 0.1) {
        discard;
    }
    let fog_factor = compute_fog_factor(in.dist);
    return vec4<f32>(apply_inline_grade_linear(out_col.rgb * (1.0 - fog_factor)), out_col.a);
}

/// Additive celestial pass for sun.png / moon_phases.png (black background adds 0 under SrcAlpha, One)
@fragment
fn fs_celestial(in: SkyVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(sky_tex, sky_sampler, in.uv);
    return vec4<f32>(apply_inline_grade_linear(texel.rgb * in.color.rgb), in.color.a);
}

struct PanoramaFullscreenOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

/// Fullscreen triangle covering `[0, 1] x [0, 1]` UV for vanilla `GuiMainMenu` panorama blur & present.
@vertex
fn vs_panorama_fullscreen(@builtin(vertex_index) vid: u32) -> PanoramaFullscreenOut {
    var pos = vec2<f32>(-1.0, -1.0);
    var uv = vec2<f32>(0.0, 1.0);
    if (vid == 1u) {
        pos = vec2<f32>(3.0, -1.0);
        uv = vec2<f32>(2.0, 1.0);
    } else if (vid == 2u) {
        pos = vec2<f32>(-1.0, 3.0);
        uv = vec2<f32>(0.0, -1.0);
    }
    var out: PanoramaFullscreenOut;
    out.clip_pos = vec4<f32>(pos, 0.0, 1.0);
    out.uv = uv;
    return out;
}

/// Exact vanilla 1.8.9 `GuiMainMenu.rotateAndBlurSkybox` 3-tap linear blur (`(-1, 0, +1) / 256`).
@fragment
fn fs_panorama_blur(in: PanoramaFullscreenOut) -> @location(0) vec4<f32> {
    let step = camera.fog_params.xy;
    let c0 = textureSample(sky_tex, sky_sampler, in.uv - step);
    let c1 = textureSample(sky_tex, sky_sampler, in.uv);
    let c2 = textureSample(sky_tex, sky_sampler, in.uv + step);
    return vec4<f32>((c0.rgb + c1.rgb + c2.rgb) / 3.0, 1.0);
}

/// Exact vanilla 1.8.9 `GuiMainMenu.renderSkybox` fullscreen aspect-crop composite
/// (`f = 120 / max(w, h)`, `half_u = w * f / 256`, `half_v = h * f / 256`).
@fragment
fn fs_panorama_present(in: PanoramaFullscreenOut) -> @location(0) vec4<f32> {
    let crop_uv = vec2<f32>(
        0.5 + (in.uv.x - 0.5) * 2.0 * camera.fog_params.x,
        0.5 + (in.uv.y - 0.5) * 2.0 * camera.fog_params.y,
    );
    return vec4<f32>(textureSample(sky_tex, sky_sampler, crop_uv).rgb, 1.0);
}
