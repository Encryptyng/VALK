// Native Valk Next-Gen Vulkan Shaderpack — Pass 8: Final Bloom Composite & AgX Filmic Tonemap
// 100% clean-room original WGSL drawn directly onto the swapchain/offscreen render pass
// right before 3D nametags, first-person arm, and crisp 1:1 vanilla 2D HUD!

struct ValkUniforms {
    view_proj: mat4x4<f32>,
    unjittered_vp: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    inv_unjittered_vp: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    shadow_vp: mat4x4<f32>,
    camera_pos: vec4<f32>,
    prev_camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    moon_dir: vec4<f32>,
    shadow_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    ambient_color: vec4<f32>,
    fog_color: vec4<f32>,
    screen_params: vec4<f32>,
    half_params: vec4<f32>,
    clip_fog: vec4<f32>,
    shadow_params: vec4<f32>,
    jitter_anim: vec4<f32>,
    flags0: vec4<u32>,
    flags1: vec4<u32>,
    entity_tint: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: ValkUniforms;
@group(1) @binding(0) var scene_tex: texture_2d<f32>;
@group(1) @binding(1) var bloom_tex: texture_2d<f32>;
@group(1) @binding(2) var lin_samp: sampler;

struct FinalOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_final(@builtin(vertex_index) vid: u32) -> FinalOut {
    // Fullscreen triangle covering NDC [-1, +1] under negative-height viewport:
    // clip y = +1 -> screen top (uv.y = 0), clip y = -1 -> screen bottom (uv.y = 1)!
    let pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let p = pos[vid];
    var out: FinalOut;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

// Clean-room AgX-inspired inset filmic tonemapper:
// Preserves vivid emerald greens, azure skies, and fiery golden sunsets without hue-skewing!
fn agx_filmic_tonemap(x_in: vec3<f32>) -> vec3<f32> {
    let inset = mat3x3<f32>(
        vec3<f32>(0.84247906, 0.04232824, 0.04237565),
        vec3<f32>(0.07843360, 0.87846864, 0.07843360),
        vec3<f32>(0.07922375, 0.07916613, 0.87914297),
    );
    let outset = mat3x3<f32>(
        vec3<f32>( 1.19687900, -0.05289685, -0.05297163),
        vec3<f32>(-0.09802088,  1.15190313, -0.09804345),
        vec3<f32>(-0.09902974, -0.09896118,  1.15107367),
    );
    let v = max(inset * max(x_in, vec3<f32>(0.0)), vec3<f32>(1e-5));
    // Smooth shoulder + crisp midtone S-curve
    let num = v * (2.42 * v + 0.08);
    let den = v * (2.34 * v + 0.62) + 0.11;
    let mapped = clamp(num / den, vec3<f32>(0.0), vec3<f32>(1.0));
    return clamp(outset * mapped, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_final(in: FinalOut) -> @location(0) vec4<f32> {
    var col = textureSampleLevel(scene_tex, lin_samp, in.uv, 0.0).rgb;

    if ((u.flags0.z & 64u) != 0u) {
        let bloom = textureSampleLevel(bloom_tex, lin_samp, in.uv, 0.0).rgb;
        col += bloom * 0.088;
    }

    // Exposure control (default 1.0 -> balanced Reimagined brightness)
    col *= u.sky_horizon.w * 1.06;

    // Warm Reimagined filmic tonemap
    col = agx_filmic_tonemap(col);

    // Subtle artistic saturation & vibrance polish (keeps foliage & sky crisp without oversaturating)
    let lum = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
    let sat_boost = select(1.12, 1.06, u.flags0.y == 1u);
    col = clamp(mix(vec3<f32>(lum), col, sat_boost), vec3<f32>(0.0), vec3<f32>(1.0));

    // Gentle vignette (very subtle, stronger underwater)
    let d_center = in.uv - vec2<f32>(0.5);
    let vig_str = select(0.10, 0.32, u.flags1.x != 0u);
    col *= clamp(1.0 - dot(d_center, d_center) * vig_str, 0.72, 1.0);

    // Encode to crisp sRGB display space
    let srgb = pow(max(col, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(srgb, 1.0);
}
