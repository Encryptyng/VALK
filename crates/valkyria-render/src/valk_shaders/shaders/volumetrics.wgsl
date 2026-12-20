// Native Valk Next-Gen Vulkan Shaderpack — Pass 3: Half-Res Volumetric Clouds & Sun Shafts
// 100% clean-room original WGSL compute shader (`@workgroup_size(8, 8, 1)`).
//
// Outputs half-res `RGBA16F`:
//   rgb = pre-multiplied cloud & volumetric godray radiance (linear HDR)
//   a   = cloud transmittance (`1.0` = clear, `0.0` = fully opaque cloud)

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
@group(1) @binding(0) var depth_tex: texture_depth_2d;
@group(1) @binding(1) var static_shadow: texture_depth_2d;
@group(1) @binding(2) var vol_prev: texture_2d<f32>;
@group(1) @binding(3) var vol_out: texture_storage_2d<rgba16float, write>;
@group(1) @binding(4) var lin_samp: sampler;
@group(1) @binding(5) var shadow_samp: sampler_comparison;

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += vec3<f32>(dot(p3, p3.yzx + vec3<f32>(33.33)));
    return fract((p3.x + p3.y) * p3.z);
}

fn value_noise_2d(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

fn fbm2(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < 4; i++) {
        v += a * value_noise_2d(p);
        p = p * 2.03 + vec2<f32>(17.3, 31.7);
        a *= 0.5;
    }
    return v;
}

fn ign(px: vec2<f32>, frame: u32) -> f32 {
    let p = px + vec2<f32>(5.588238 * f32(frame & 63u));
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

fn hg_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 0.001);
    return (1.0 - g2) / (4.0 * 3.14159265 * denom * sqrt(denom));
}

// Crisp 3D blocky-fluffy Reimagined cloud coverage field in XZ (smoothly rounded voxel grid!)
fn eval_cloud_field(xz: vec2<f32>, style: u32, rain: f32) -> f32 {
    if (style == 1u) {
        // Rounded-voxel Reimagined grid: crisp square Minecraft cloud islands with smooth soft corners
        // (zero harsh step slicing when raymarched from any elevation angle!).
        let cell_sz = 22.0;
        let g = xz / cell_sz;
        let i = floor(g);
        let f = fract(g);
        // Tight S-curve on cell coords preserves crisp blocky 90-degree edges while staying C1-smooth!
        let s = smoothstep(vec2<f32>(0.18), vec2<f32>(0.82), f);
        let n00 = value_noise_2d(i * 0.24) * 0.68 + value_noise_2d(i * 0.53 + vec2<f32>(7.1, 13.4)) * 0.32;
        let n10 = value_noise_2d((i + vec2<f32>(1.0, 0.0)) * 0.24) * 0.68 + value_noise_2d((i + vec2<f32>(1.0, 0.0)) * 0.53 + vec2<f32>(7.1, 13.4)) * 0.32;
        let n01 = value_noise_2d((i + vec2<f32>(0.0, 1.0)) * 0.24) * 0.68 + value_noise_2d((i + vec2<f32>(0.0, 1.0)) * 0.53 + vec2<f32>(7.1, 13.4)) * 0.32;
        let n11 = value_noise_2d((i + vec2<f32>(1.0, 1.0)) * 0.24) * 0.68 + value_noise_2d((i + vec2<f32>(1.0, 1.0)) * 0.53 + vec2<f32>(7.1, 13.4)) * 0.32;
        let macro_c = mix(mix(n00, n10, s.x), mix(n01, n11, s.x), s.y);
        let threshold = mix(0.55, 0.32, rain);
        return smoothstep(threshold - 0.06, threshold + 0.09, macro_c);
    }
    let n = fbm2(xz * 0.0055);
    let threshold = mix(0.52, 0.30, rain);
    return smoothstep(threshold, threshold + 0.28, n);
}

fn eval_cloud_density(wp: vec3<f32>, style: u32, rain: f32, t: f32) -> f32 {
    let y_base = 188.0;
    let y_top = select(201.0, 218.0, style == 2u);
    let h = (wp.y - y_base) / (y_top - y_base);
    if (h <= 0.0 || h >= 1.0) {
        return 0.0;
    }
    let xz = wp.xz + vec2<f32>(t * 2.2, t * 0.45);
    let base_cov = eval_cloud_field(xz, style, rain);
    if (base_cov <= 0.002) {
        return 0.0;
    }
    if (style == 1u) {
        // 2-tier extruded Reimagined cloud slab: flat architectural bottom + plush raised center crown!
        let tier_h = mix(0.52, 0.96, base_cov);
        let v_bot = smoothstep(0.0, 0.14, h);
        let v_top = 1.0 - smoothstep(tier_h - 0.16, tier_h + 0.04, h);
        return base_cov * v_bot * v_top * 1.45;
    }
    let v_profile = smoothstep(0.0, 0.18, h) * (1.0 - smoothstep(0.45, 1.0, h));
    let puff = value_noise_2d(xz * 0.025 + vec2<f32>(h * 2.5, -h * 1.7));
    return clamp(base_cov * v_profile * (0.68 + 0.48 * puff), 0.0, 1.0) * 0.95;
}

fn world_pos_from_depth(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let h = u.inv_unjittered_vp * ndc;
    return h.xyz / h.w;
}

@compute @workgroup_size(8, 8, 1)
fn cs_volumetrics(@builtin(global_invocation_id) gid: vec3<u32>) {
    let hw = u32(u.half_params.x);
    let hh = u32(u.half_params.y);
    if (gid.x >= hw || gid.y >= hh) {
        return;
    }

    let uv = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) * u.half_params.zw;
    let full_px = min(
        vec2<i32>(gid.xy * 2u),
        vec2<i32>(i32(u.screen_params.x) - 1, i32(u.screen_params.y) - 1),
    );
    // Max depth across 2x2 quad prevents foreground objects from erasing sky/cloud glow at edges
    let d00 = textureLoad(depth_tex, full_px, 0);
    let d10 = textureLoad(depth_tex, min(full_px + vec2<i32>(1, 0), vec2<i32>(i32(u.screen_params.x) - 1, i32(u.screen_params.y) - 1)), 0);
    let d01 = textureLoad(depth_tex, min(full_px + vec2<i32>(0, 1), vec2<i32>(i32(u.screen_params.x) - 1, i32(u.screen_params.y) - 1)), 0);
    let d11 = textureLoad(depth_tex, min(full_px + vec2<i32>(1, 1), vec2<i32>(i32(u.screen_params.x) - 1, i32(u.screen_params.y) - 1)), 0);
    let scene_depth = max(max(d00, d10), max(d01, d11));
    let is_sky = scene_depth >= 0.99995;

    let far_world = world_pos_from_depth(uv, select(scene_depth, 0.999, is_sky));
    let ray_vec = far_world - u.camera_pos.xyz;
    let scene_dist = select(length(ray_vec), 1800.0, is_sky);
    let ray_dir = normalize(ray_vec);

    let dim = u.flags0.y;
    let jitter = ign(vec2<f32>(gid.xy), u.flags0.x);

    var accum_rgb = vec3<f32>(0.0);
    var cloud_trans = 1.0;

    if (dim == 0u) {
        let rain = u.sun_color.w;
        let day_f = u.moon_dir.w;
        let sunset_f = u.shadow_dir.w;
        let cloud_style = u.flags0.w & 3u;
        let cloud_qual = clamp((u.flags0.w >> 2u) & 3u, 1u, 3u);
        let t = u.camera_pos.w;

        // 1. 3D Volumetric Blocky-Fluffy Layered Clouds (tight step spacing -> zero slice banding!)
        if (cloud_style != 0u && abs(ray_dir.y) > 0.025) {
            let y_base = 188.0;
            let y_top = select(201.0, 218.0, cloud_style == 2u);
            let t_a = (y_base - u.camera_pos.y) / ray_dir.y;
            let t_b = (y_top - u.camera_pos.y) / ray_dir.y;
            let t_enter = max(min(t_a, t_b), 0.0);
            let t_exit = min(max(t_a, t_b), min(scene_dist, 1350.0));

            if (t_exit > t_enter && t_enter < 1200.0) {
                let steps = select(select(6u, 9u, cloud_qual == 2u), 13u, cloud_qual >= 3u);
                let span = min(t_exit - t_enter, 95.0);
                let dt = span / f32(steps);
                let sun_d = u.shadow_dir.xyz;
                let cos_sun = dot(ray_dir, sun_d);
                let silver = hg_phase(cos_sun, 0.58) * 1.35 + hg_phase(cos_sun, -0.15) * 0.30;

                // Artistic Reimagined cloud palette: warm sunlit ivory-gold rims, cool periwinkle undersides!
                let sun_tint = mix(vec3<f32>(0.24, 0.34, 0.56), vec3<f32>(1.28, 1.15, 0.98), day_f);
                let sunset_tint = vec3<f32>(1.78, 0.68, 0.30);
                let cloud_sun_col = mix(mix(sun_tint, sunset_tint, sunset_f * 0.90), vec3<f32>(0.42, 0.46, 0.52), rain * 0.84);
                let cloud_amb_col = mix(
                    mix(vec3<f32>(0.024, 0.040, 0.088), vec3<f32>(0.36, 0.50, 0.76), day_f),
                    vec3<f32>(0.34, 0.20, 0.32),
                    sunset_f * 0.72,
                ) * mix(1.0, 0.65, rain);

                for (var i = 0u; i < steps; i++) {
                    if (cloud_trans < 0.04) {
                        break;
                    }
                    let dist = t_enter + (f32(i) + jitter) * dt;
                    let p = u.camera_pos.xyz + ray_dir * dist;
                    let dens = eval_cloud_density(p, cloud_style, rain, t);
                    if (dens > 0.006) {
                        let s_dens = eval_cloud_density(p + sun_d * 11.0, cloud_style, rain, t);
                        let beer = exp(-s_dens * 2.1);
                        let h_frac = clamp((p.y - y_base) / (y_top - y_base), 0.0, 1.0);
                        let powder = 0.60 + 0.40 * h_frac;
                        let lit = cloud_sun_col * beer * (0.72 + silver * 0.60) * powder
                                + cloud_amb_col * mix(0.55, 1.05, h_frac);

                        let hor_fade = clamp(exp(-max(dist - 280.0, 0.0) * 0.0020), 0.0, 1.0);
                        let step_alpha = 1.0 - exp(-dens * dt * 0.16);
                        let eff_a = step_alpha * hor_fade;
                        accum_rgb += lit * eff_a * cloud_trans;
                        cloud_trans *= (1.0 - eff_a);
                    }
                }
            }
        }

        // 2. Volumetric Sun Shafts / Godrays (shadow-map raymarched, IGN dithered)
        let vol_enabled = (u.flags0.z & 16u) != 0u;
        if (vol_enabled && u.flags1.x == 0u && day_f > 0.05) {
            let sdist = u.shadow_params.z;
            let march_max = min(scene_dist, sdist * 0.88);
            if (march_max > 2.0) {
                let vsteps = select(6u, 8u, cloud_qual >= 3u);
                let cos_s = dot(ray_dir, u.sun_dir.xyz);
                let phase = hg_phase(cos_s, 0.68) * 1.65 + 0.12;
                let rain_damp = 1.0 - rain * 0.72;
                let shaft_strength = mix(0.065, 0.19, sunset_f) * day_f * rain_damp;
                var shaft_acc = 0.0;
                for (var s = 0u; s < vsteps; s++) {
                    // Quadratic distribution puts denser samples near camera where shafts are crispest
                    let u0 = (f32(s) + jitter) / f32(vsteps);
                    let u1 = (f32(s) + 1.0) / f32(vsteps);
                    let t_s = march_max * (u0 * u0);
                    let d_len = march_max * (u1 * u1 - (f32(s) / f32(vsteps)) * (f32(s) / f32(vsteps)));
                    let wp = u.camera_pos.xyz + ray_dir * t_s;
                    let sc = u.shadow_vp * vec4<f32>(wp, 1.0);
                    let s_ndc = sc.xyz / sc.w;
                    let s_uv = vec2<f32>(s_ndc.x * 0.5 + 0.5, 0.5 - s_ndc.y * 0.5);
                    var lit_s = 1.0;
                    if (s_uv.x > 0.01 && s_uv.x < 0.99 && s_uv.y > 0.01 && s_uv.y < 0.99 && s_ndc.z > 0.0 && s_ndc.z < 1.0) {
                        lit_s = textureSampleCompareLevel(static_shadow, shadow_samp, s_uv, s_ndc.z - 0.0015);
                    }
                    // Height fog falls off softly above Y=140
                    let h_dens = exp(-max(wp.y - 64.0, 0.0) * 0.018);
                    shaft_acc += lit_s * h_dens * (d_len / max(sdist, 1.0));
                }
                let shaft_col = mix(u.sun_color.rgb, u.sky_horizon.rgb, 0.35) * shaft_acc * phase * shaft_strength;
                accum_rgb += shaft_col;
            }
        }
    }

    var result = vec4<f32>(accum_rgb, cloud_trans);

    // Temporal accumulation of half-res volumetrics with border fade & disagreement clamp (zero ghosting!)
    if (u.flags1.w != 0u) {
        let reproj_pos = select(far_world, u.camera_pos.xyz + ray_dir * 450.0, is_sky);
        let prev_clip = u.prev_view_proj * vec4<f32>(reproj_pos, 1.0);
        if (prev_clip.w > 0.001) {
            let p_ndc = prev_clip.xyz / prev_clip.w;
            let p_uv = vec2<f32>(p_ndc.x * 0.5 + 0.5, 0.5 - p_ndc.y * 0.5);
            let border = min(min(p_uv.x, 1.0 - p_uv.x), min(p_uv.y, 1.0 - p_uv.y));
            if (border > 0.01) {
                let hist = textureSampleLevel(vol_prev, lin_samp, p_uv, 0.0);
                let edge_w = smoothstep(0.01, 0.09, border);
                let diff = length(hist.rgb - result.rgb) + abs(hist.a - result.a) * 1.5;
                let agree = 1.0 - smoothstep(0.08, 0.45, diff);
                let blend = select(0.48, 0.72, is_sky) * edge_w * agree;
                result = mix(result, hist, blend);
            }
        }
    }

    textureStore(vol_out, vec2<i32>(gid.xy), result);
}
