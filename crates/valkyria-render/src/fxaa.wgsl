// World-Only FXAA 3.11 Console (Loop-Free 5+4-Tap, Zero Warp Divergence, Voxel-Tuned).
// Runs strictly on the 3D world framebuffer BEFORE Pass 4b (3D Nametags), Pass 5 (First-Person Hand),
// and Pass 6 (2D HUD / Crosshair / Menus / Overlay) so UI & text remain 100% razor-sharp native pixels.
// Shared verbatim between VkFast (via naga SPIR-V) and wgpu for bit-for-bit identical output.

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // low 17 bits = blur mode/radius, bit 17 = has_grade, bit 18 = has_tone
    @location(1) @interpolate(flat) mode_flags: u32,
    @location(2) @interpolate(flat) grade_r: vec4<f32>,
    @location(3) @interpolate(flat) grade_g: vec4<f32>,
    @location(4) @interpolate(flat) grade_b: vec4<f32>,
    // (vibrance, exp2(exposure), highlights, shadows)
    @location(5) @interpolate(flat) tone_a: vec4<f32>,
    @location(6) @interpolate(flat) tone_gamma_inv: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) blur_packed: u32) -> VsOut {
    let u = select(0.0, 2.0, (vid & 3u) == 1u);
    let v = select(0.0, 2.0, (vid & 3u) == 2u);
    let settings = blur_packed >> 17u;
    let tone = vid >> 2u;
    var flags = blur_packed & 131071u;
    var gr = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    var gg = vec4<f32>(0.0, 1.0, 0.0, 0.0);
    var gb = vec4<f32>(0.0, 0.0, 1.0, 0.0);
    if settings != 0u {
        flags |= (1u << 17u);
        let sat = f32(settings & 31u) * 0.1;
        let contrast = 1.0 + (f32((settings >> 5u) & 31u) - 15.0) * 0.05;
        let warmth = (f32((settings >> 10u) & 31u) - 15.0) * 0.012;
        let inv_sat = 1.0 - sat;
        let sr = contrast * (1.0 + warmth);
        let sg = contrast;
        let sb = contrast * (1.0 - warmth);
        let base_bias = 0.5 * (1.0 - contrast);
        let lr = inv_sat * 0.299;
        let lg = inv_sat * 0.587;
        let lb = inv_sat * 0.114;
        gr = vec4<f32>(sr * (sat + lr), sr * lg, sr * lb, base_bias * (1.0 + warmth));
        gg = vec4<f32>(sg * lr, sg * (sat + lg), sg * lb, base_bias);
        gb = vec4<f32>(sb * lr, sb * lg, sb * (sat + lb), base_bias * (1.0 - warmth));
    }
    var tone_a = vec4<f32>(0.0, 1.0, 0.0, 0.0);
    var tone_gamma_inv = 1.0;
    if tone != 0u {
        flags |= (1u << 18u);
        let gamma = (f32(tone & 31u) - 10.0) * 0.07;
        let vibrance = (f32((tone >> 5u) & 31u) - 10.0) * 0.08;
        let exposure = (f32((tone >> 10u) & 31u) - 10.0) * 0.1;
        let highlights = (f32((tone >> 15u) & 31u) - 10.0) * 0.025;
        let shadows = (f32((tone >> 20u) & 31u) - 10.0) * 0.025;
        tone_a = vec4<f32>(vibrance, exp2(exposure), highlights, shadows);
        tone_gamma_inv = exp2(-gamma);
    }
    return VsOut(
        vec4<f32>(u * 2.0 - 1.0, 1.0 - v * 2.0, 0.0, 1.0),
        vec2<f32>(u, v),
        flags,
        gr,
        gg,
        gb,
        tone_a,
        tone_gamma_inv,
    );
}

fn luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.299, 0.587, 0.114));
}

// Applies pre-unpacked tone curve and 3×4 affine color grade with zero per-pixel bit shifts or exp2().
fn grade(source: vec3<f32>, in: VsOut) -> vec4<f32> {
    var rgb = source;
    if (in.mode_flags & (1u << 18u)) != 0u {
        let y = luma(source);
        let chroma = max(max(rgb.r, rgb.b), rgb.g) - min(min(rgb.r, rgb.b), rgb.g);
        rgb = mix(vec3<f32>(y), rgb, 1.0 + in.tone_a.x * (1.0 - chroma));
        rgb = rgb * in.tone_a.y + in.tone_a.z * y * y + in.tone_a.w * (1.0 - y) * (1.0 - y);
        rgb = pow(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(in.tone_gamma_inv));
    }
    if (in.mode_flags & (1u << 17u)) == 0u {
        return vec4<f32>(rgb, 1.0);
    }
    let v = vec4<f32>(rgb, 1.0);
    let corrected = vec3<f32>(dot(v, in.grade_r), dot(v, in.grade_g), dot(v, in.grade_b));
    return vec4<f32>(clamp(corrected, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(src_tex, 0));
    let inv_res = vec2<f32>(1.0) / max(dims, vec2<f32>(1.0));
    let half_px = inv_res * 0.5;
    let uv = in.uv;
    let blur = in.mode_flags & 131071u;
    if blur == 65536u {
        return grade(textureSampleLevel(src_tex, src_samp, uv, 0.0).rgb, in);
    }
    if blur > 65535u {
        // Loop-free, zero-exp() 9-tap dual-ring Gaussian (center + 4 inner diagonals + 4 outer
        // cardinals): cuts texture fetches from 25 -> 9 (2.78x less VRAM bandwidth) while keeping
        // smooth frosted-glass softness and exact VkFast == wgpu parity.
        let s = inv_res * f32(blur & 255u) * 0.5;
        let d1 = vec2<f32>(s.x * 0.85, s.y * 0.85);
        let d2 = vec2<f32>(s.x * 0.85, -s.y * 0.85);
        let o_x = vec2<f32>(s.x * 1.85, 0.0);
        let o_y = vec2<f32>(0.0, s.y * 1.85);
        var rgb = textureSampleLevel(src_tex, src_samp, uv, 0.0).rgb * 0.18;
        rgb += (
            textureSampleLevel(src_tex, src_samp, uv + d1, 0.0).rgb
            + textureSampleLevel(src_tex, src_samp, uv - d1, 0.0).rgb
            + textureSampleLevel(src_tex, src_samp, uv + d2, 0.0).rgb
            + textureSampleLevel(src_tex, src_samp, uv - d2, 0.0).rgb
        ) * 0.125;
        rgb += (
            textureSampleLevel(src_tex, src_samp, uv + o_x, 0.0).rgb
            + textureSampleLevel(src_tex, src_samp, uv - o_x, 0.0).rgb
            + textureSampleLevel(src_tex, src_samp, uv + o_y, 0.0).rgb
            + textureSampleLevel(src_tex, src_samp, uv - o_y, 0.0).rgb
        ) * 0.08;
        return grade(rgb, in);
    }
    if blur != 0u {
        let delta = vec2<f32>(f32(blur & 255u) - 128.0, f32(blur >> 8u) - 128.0);
        var rgb = vec3<f32>(0.0);
        for (var i = -5; i <= 5; i++) {
            rgb += textureSampleLevel(src_tex, src_samp, uv + inv_res * delta * (f32(i) * 0.1), 0.0).rgb;
        }
        return grade(rgb / 11.0, in);
    }

    // 5-tap FXAA 3.11 Console probe: center + 4 half-pixel diagonal bilinear taps.
    let rgb_m = textureSampleLevel(src_tex, src_samp, uv, 0.0).rgb;
    let luma_m = luma(rgb_m);
    let luma_nw = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>(-half_px.x, -half_px.y), 0.0).rgb);
    let luma_ne = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>( half_px.x, -half_px.y), 0.0).rgb);
    let luma_sw = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>(-half_px.x,  half_px.y), 0.0).rgb);
    let luma_se = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>( half_px.x,  half_px.y), 0.0).rgb);

    let luma_min = min(luma_m, min(min(luma_nw, luma_ne), min(luma_sw, luma_se)));
    let luma_max = max(luma_m, max(max(luma_nw, luma_ne), max(luma_sw, luma_se)));
    let luma_range = luma_max - luma_min;

    // Voxel-tuned early exit: skip flat interior pixels cleanly with zero texture softening.
    if luma_range < max(0.05, luma_max * 0.125) {
        return grade(rgb_m, in);
    }

    // Loop-free FXAA Console tangent direction (biased `ne` breaks exact 45-deg ties cleanly).
    let luma_ne_b = luma_ne + (1.0 / 384.0);
    let dir_raw = vec2<f32>(
        -((luma_nw + luma_ne_b) - (luma_sw + luma_se)),
         ((luma_nw + luma_sw) - (luma_ne_b + luma_se)),
    );
    let dir_reduce = max((luma_nw + luma_ne + luma_sw + luma_se) * (0.25 * 0.125), 1.0 / 128.0);
    let rcp_dir_min = 1.0 / (min(abs(dir_raw.x), abs(dir_raw.y)) + dir_reduce);
    let dir = clamp(dir_raw * rcp_dir_min, vec2<f32>(-2.0), vec2<f32>(2.0)) * inv_res;

    // 2 inner taps (always valid) + 2 outer taps (clamped to local `[luma_min, luma_max]`).
    let rgb_a = 0.5 * (
        textureSampleLevel(src_tex, src_samp, uv + dir * (1.0 / 3.0 - 0.5), 0.0).rgb
        + textureSampleLevel(src_tex, src_samp, uv + dir * (2.0 / 3.0 - 0.5), 0.0).rgb
    );
    let rgb_b = rgb_a * 0.5 + 0.25 * (
        textureSampleLevel(src_tex, src_samp, uv - dir * 0.5, 0.0).rgb
        + textureSampleLevel(src_tex, src_samp, uv + dir * 0.5, 0.0).rgb
    );
    let luma_b = luma(rgb_b);
    let out_rgb = select(rgb_b, rgb_a, luma_b < luma_min || luma_b > luma_max);
    return grade(out_rgb, in);
}
