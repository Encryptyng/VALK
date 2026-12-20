// Native Valk Next-Gen Vulkan Shaderpack — Pass 4: Full-Res Compute Deferred Lighting + GTAO
// 100% clean-room original WGSL compute shader (`@workgroup_size(8, 8, 1)`).
//
// Combines:
//   - Physically-inspired Rayleigh/Mie sky, crisp Reimagined square sun + corona, moon, twinkling stars & aurora
//   - Normal-offset Vogel-disk IGN-rotated soft PCF shadows (cached static terrain + dynamic entities)
//   - 4-tap Horizon GTAO corner occlusion (halo-free depth falloff)
//   - Foliage Subsurface Scattering (SSS), warm golden inverse-square blocklight + torch flicker
//   - Material-driven emissives (torches, lava, glowstone, sea lanterns, portals, selective glowing ores)
//   - Rain wetness & reflective puddles, bilateral volumetric cloud/godray upsample, aerial distance fog
//   - Full Overworld / Nether / End dimensional atmospheres!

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
@group(1) @binding(0) var gbuf0: texture_2d<f32>;
@group(1) @binding(1) var gbuf1: texture_2d<f32>;
@group(1) @binding(2) var depth_tex: texture_depth_2d;
@group(1) @binding(3) var static_shadow: texture_depth_2d;
@group(1) @binding(4) var dyn_shadow: texture_depth_2d;
@group(1) @binding(5) var vol_tex: texture_2d<f32>;
@group(1) @binding(6) var hdr_out: texture_storage_2d<rgba16float, write>;
@group(1) @binding(7) var lin_samp: sampler;
@group(1) @binding(8) var shadow_samp: sampler_comparison;

// Block classes matching `shaderpack::block_class`
const CLS_LAVA: u32 = 2u;
const CLS_TORCH: u32 = 9u;
const CLS_FIRE: u32 = 10u;
const CLS_GLOWSTONE: u32 = 11u;
const CLS_SEA_LANTERN: u32 = 12u;
const CLS_REDSTONE_LAMP: u32 = 13u;
const CLS_BEACON: u32 = 14u;
const CLS_PORTAL: u32 = 15u;
const CLS_SNOW: u32 = 21u;
const CLS_METAL: u32 = 22u;
const CLS_ORE: u32 = 23u;
const CLS_REDSTONE_TORCH: u32 = 29u;
const CLS_JACK_O_LANTERN: u32 = 30u;
const CLS_EMISSIVE_OTHER: u32 = 31u;

fn decode_oct_normal(enc: vec2<f32>) -> vec3<f32> {
    var f = enc * 2.0 - 1.0;
    var n = vec3<f32>(f.x, f.y, 1.0 - abs(f.x) - abs(f.y));
    if (n.z < 0.0) {
        let sx = select(-1.0, 1.0, n.x >= 0.0);
        let sy = select(-1.0, 1.0, n.y >= 0.0);
        n = vec3<f32>((1.0 - abs(n.y)) * sx, (1.0 - abs(n.x)) * sy, n.z);
    }
    return normalize(n);
}

fn ign(px: vec2<f32>, frame: u32) -> f32 {
    let p = px + vec2<f32>(5.588238 * f32(frame & 63u));
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += vec3<f32>(dot(p3, p3.yzx + vec3<f32>(33.33)));
    return fract((p3.x + p3.y) * p3.z);
}

fn hash31(p_in: vec3<f32>) -> f32 {
    var p = fract(p_in * 0.1031);
    p += vec3<f32>(dot(p, p.yzx + vec3<f32>(33.33)));
    return fract((p.x + p.y) * p.z);
}

fn vnoise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash21(i), hash21(i + vec2<f32>(1.0, 0.0)), s.x),
        mix(hash21(i + vec2<f32>(0.0, 1.0)), hash21(i + vec2<f32>(1.0, 1.0)), s.x),
        s.y,
    );
}

fn world_pos_from_depth(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let h = u.inv_view_proj * ndc;
    return h.xyz / h.w;
}

fn linearize_depth(d: f32) -> f32 {
    let n = u.clip_fog.x;
    let f = u.clip_fog.y;
    return (n * f) / max(f - d * (f - n), 1e-4);
}

// Crisp procedural Overworld / Nether / End sky with Reimagined square sun, moon, stars, aurora!
fn eval_sky_radiance(ray_dir: vec3<f32>, include_celestials: bool) -> vec3<f32> {
    let dim = u.flags0.y;
    if (dim == 1u) {
        // Nether volcanic atmosphere
        let h = clamp(ray_dir.y * 0.5 + 0.5, 0.0, 1.0);
        return mix(u.sky_horizon.rgb, u.sky_zenith.rgb, pow(abs(ray_dir.y), 0.7)) * (0.85 + 0.25 * h);
    }
    if (dim == 2u) {
        // End cosmic indigo-violet nebula + crisp starfield
        let h = abs(ray_dir.y);
        var sky = mix(u.sky_horizon.rgb, u.sky_zenith.rgb, pow(h, 0.65));
        let neb_uv = ray_dir.xz / (abs(ray_dir.y) + 0.45);
        let neb = vnoise2(neb_uv * 2.4 + vec2<f32>(u.camera_pos.w * 0.015, 0.0))
                * vnoise2(neb_uv * 5.2 - vec2<f32>(0.0, u.camera_pos.w * 0.01));
        sky += vec3<f32>(0.13, 0.042, 0.25) * smoothstep(0.24, 0.74, neb) * (0.35 + 0.65 * (1.0 - h));
        if (include_celestials) {
            let cell = floor(ray_dir * 210.0);
            let st = hash31(cell);
            if (st > 0.9945) {
                let twinkle = 0.65 + 0.35 * sin(u.camera_pos.w * 2.5 + st * 400.0);
                sky += vec3<f32>(0.85, 0.72, 1.15) * twinkle * 1.4;
            }
        }
        return sky;
    }

    // Overworld Rayleigh + Mie sky
    let rain = u.sun_color.w;
    let day_f = u.moon_dir.w;
    let sunset_f = u.shadow_dir.w;
    let up = max(ray_dir.y, 0.0);
    let below = max(-ray_dir.y, 0.0);
    let horizon_t = pow(1.0 - up, 3.4);
    var sky = mix(u.sky_zenith.rgb, u.sky_horizon.rgb, horizon_t);
    // Gentle darkening below horizon
    sky = mix(sky, u.sky_horizon.rgb * 0.48, clamp(below * 2.4, 0.0, 1.0));

    // Directional solar horizon & Mie scattering halo
    let sun_d = u.sun_dir.xyz;
    let cos_sun = max(dot(ray_dir, sun_d), 0.0);
    let mie_wide = pow(cos_sun, 6.0) * 0.38;
    let mie_tight = pow(cos_sun, 42.0) * 0.85;
    let sun_vis_f = smoothstep(-0.14, 0.08, sun_d.y) * (1.0 - rain * 0.88);
    let halo_col = mix(vec3<f32>(1.15, 0.88, 0.56), vec3<f32>(1.65, 0.56, 0.18), sunset_f);
    sky += halo_col * (mie_wide + mie_tight) * sun_vis_f;

    if (include_celestials && ray_dir.y > -0.06) {
        let clear_sky = 1.0 - rain * 0.92;

        // Crisp Reimagined Square Sun Disc + Soft Golden Corona (zero black border ever!)
        if (sun_d.y > -0.10) {
            let up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(sun_d.y) > 0.97);
            let s_right = normalize(cross(up_ref, sun_d));
            let s_up = cross(sun_d, s_right);
            let proj_d = dot(ray_dir, sun_d);
            if (proj_d > 0.92) {
                let ox = abs(dot(ray_dir, s_right));
                let oy = abs(dot(ray_dir, s_up));
                let sq = max(ox, oy);
                let disc = 1.0 - smoothstep(0.042, 0.046, sq);
                let rim = (1.0 - smoothstep(0.040, 0.078, sq)) * 0.75;
                let sun_core_col = mix(vec3<f32>(8.2, 7.0, 5.2), vec3<f32>(9.2, 3.8, 1.25), sunset_f);
                let elev_fade = smoothstep(-0.08, 0.04, sun_d.y) * clear_sky;
                sky += sun_core_col * (disc * 1.25 + rim * 0.30) * elev_fade;
            }
        }

        // Crisp Square Moon + Subtle Silver Halo
        let moon_d = u.moon_dir.xyz;
        if (moon_d.y > -0.08) {
            let up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(moon_d.y) > 0.97);
            let m_right = normalize(cross(up_ref, moon_d));
            let m_up = cross(moon_d, m_right);
            let m_dot = dot(ray_dir, moon_d);
            if (m_dot > 0.94) {
                let mx = abs(dot(ray_dir, m_right));
                let my = abs(dot(ray_dir, m_up));
                let msq = max(mx, my);
                let m_disc = 1.0 - smoothstep(0.028, 0.032, msq);
                let menu_night = (u.flags0.w & 512u) != 0u;
                let m_glow = pow(max(m_dot, 0.0), select(120.0, 620.0, menu_night))
                    * select(0.55, 0.035, menu_night);
                let m_fade = smoothstep(-0.04, 0.06, moon_d.y) * (1.0 - day_f * 0.85) * clear_sky;
                sky += vec3<f32>(1.55, 1.82, 2.35) * (m_disc * select(1.3, 0.52, menu_night) + m_glow) * m_fade;
            }
        }

        // Night Starfield + Subtle Polar Aurora Ribbons
        let night_vis = clamp(1.0 - day_f * 1.6, 0.0, 1.0) * clear_sky * smoothstep(0.02, 0.25, ray_dir.y);
        if (night_vis > 0.01) {
            let star_cell = floor(ray_dir * 230.0);
            let sh = hash31(star_cell);
            if (sh > 0.994) {
                let twinkle = 0.6 + 0.4 * sin(u.camera_pos.w * 2.8 + sh * 500.0);
                let star_col = mix(vec3<f32>(0.78, 0.88, 1.15), vec3<f32>(1.15, 0.96, 0.78), fract(sh * 97.0));
                let star_b = smoothstep(0.994, 0.9995, sh) * 2.2 * twinkle;
                sky += star_col * star_b * night_vis;
            }
            // Soft northern-sky emerald-teal aurora band
            let au_uv = ray_dir.xz / (ray_dir.y + 0.35);
            let wave = sin(au_uv.x * 2.1 + u.camera_pos.w * 0.14 + vnoise2(au_uv * 1.5) * 2.8);
            let ribbon = smoothstep(0.76, 0.98, wave) * smoothstep(0.15, 0.45, ray_dir.y) * (1.0 - smoothstep(0.55, 0.88, ray_dir.y));
            let au_col = mix(vec3<f32>(0.08, 0.52, 0.44), vec3<f32>(0.24, 0.28, 0.72), clamp(ray_dir.y * 1.3, 0.0, 1.0));
            // The title menu's clear night keeps stars but has no aurora.
            if ((u.flags0.w & 512u) == 0u) {
                sky += au_col * ribbon * 0.22 * night_vis;
            }
        }
    }

    return sky;
}

// Vogel-disk IGN-rotated soft PCF shadows across static cached terrain + dynamic entities.
fn sample_soft_shadow(wp: vec3<f32>, normal: vec3<f32>, dist: f32, noise_v: f32, is_entity: bool) -> f32 {
    let sdist = u.shadow_params.z;
    let dist_fade = 1.0 - smoothstep(sdist * 0.78, sdist * 0.96, dist);
    if (dist_fade <= 0.001) {
        return 1.0;
    }

    let sdir = u.shadow_dir.xyz;
    let ndotl = max(dot(normal, sdir), 0.0);
    // Normal-offset eliminates shadow acne completely without detaching shadows from block corners!
    let texel_world = (2.0 * sdist) * u.shadow_params.y;
    let norm_off = texel_world * mix(1.55, 0.55, ndotl) * select(1.0, 1.35, is_entity);
    let biased_wp = wp + normal * norm_off + sdir * (texel_world * 0.45);
    let sc = u.shadow_vp * vec4<f32>(biased_wp, 1.0);
    let s_ndc = sc.xyz / sc.w;
    let s_uv = vec2<f32>(s_ndc.x * 0.5 + 0.5, 0.5 - s_ndc.y * 0.5);

    if (s_uv.x <= 0.004 || s_uv.x >= 0.996 || s_uv.y <= 0.004 || s_uv.y >= 0.996 || s_ndc.z <= 0.0 || s_ndc.z >= 1.0) {
        return 1.0;
    }

    let edge_fade = smoothstep(0.004, 0.04, min(min(s_uv.x, 1.0 - s_uv.x), min(s_uv.y, 1.0 - s_uv.y)));
    let taps = clamp(u32(u.shadow_params.w + 0.5), 4u, 12u);
    let base_angle = noise_v * 6.2831853;
    let radius = u.shadow_params.y * mix(2.3, 1.45, u.moon_dir.w * 0.4);
    let cmp_z = s_ndc.z - 0.00045;

    var vis = 0.0;
    for (var i = 0u; i < taps; i++) {
        let r = sqrt((f32(i) + 0.5) / f32(taps)) * radius;
        let ang = f32(i) * 2.3999632 + base_angle;
        let off = vec2<f32>(cos(ang), sin(ang)) * r;
        vis += textureSampleCompareLevel(static_shadow, shadow_samp, s_uv + off, cmp_z);
    }
    vis /= f32(taps);

    // Dynamic entity shadow map (512x512, only sampled when entities exist)
    if (u.flags1.y != 0u) {
        let d_rad = (1.0 / 512.0) * 1.4;
        var dyn_v = 0.0;
        for (var j = 0u; j < 4u; j++) {
            let ang = f32(j) * 1.5707963 + base_angle;
            let off = vec2<f32>(cos(ang), sin(ang)) * d_rad;
            dyn_v += textureSampleCompareLevel(dyn_shadow, shadow_samp, s_uv + off, cmp_z - 0.0006);
        }
        vis = min(vis, dyn_v * 0.25);
    }

    return mix(1.0, vis, dist_fade * edge_fade);
}

// Fast 4-tap Horizon GTAO (zero halos thanks to world-space distance falloff!).
fn compute_gtao(px: vec2<i32>, wp: vec3<f32>, normal: vec3<f32>, lin_z: f32, noise_v: f32) -> f32 {
    if ((u.flags0.z & 8u) == 0u || lin_z > 96.0) {
        return 1.0;
    }
    let max_px = vec2<i32>(i32(u.screen_params.x) - 1, i32(u.screen_params.y) - 1);
    let radius_px = clamp(24.0 / max(lin_z, 1.2), 2.5, 16.0);
    let base_a = noise_v * 3.14159265;
    var occ = 0.0;

    for (var i = 0u; i < 4u; i++) {
        let a = base_a + f32(i) * 1.5707963;
        let dir = vec2<f32>(cos(a), sin(a));
        let off = vec2<i32>(round(dir * radius_px));
        let spx = clamp(px + off, vec2<i32>(0), max_px);
        let sd = textureLoad(depth_tex, spx, 0);
        if (sd < 0.9999) {
            let suv = (vec2<f32>(spx) + vec2<f32>(0.5)) * u.screen_params.zw;
            let swp = world_pos_from_depth(suv, sd);
            let diff = swp - wp;
            let d2 = dot(diff, diff);
            if (d2 > 1e-4 && d2 < 2.8) {
                let inv_d = inverseSqrt(d2);
                let ndot = max(dot(normal, diff * inv_d) - 0.12, 0.0);
                let falloff = clamp(1.0 - d2 * 0.36, 0.0, 1.0);
                occ += ndot * falloff;
            }
        }
    }
    let dist_fade = 1.0 - smoothstep(64.0, 96.0, lin_z);
    return clamp(1.0 - occ * 0.20 * dist_fade, 0.44, 1.0);
}

// Material-driven emissive glow + selective glowing ore crystal highlights!
fn compute_emissive(albedo_lin: vec3<f32>, albedo_srgb: vec3<f32>, cls: u32, flicker: f32) -> vec3<f32> {
    if (cls == CLS_TORCH || cls == CLS_FIRE) {
        // Torch wood shaft has lower brightness; glowing yellow/orange flame tip pops brightly!
        let flame = smoothstep(0.32, 0.72, max(albedo_srgb.r, albedo_srgb.g));
        return albedo_lin * vec3<f32>(3.2, 2.0, 0.85) * flame * flicker;
    }
    if (cls == CLS_LAVA) {
        return albedo_lin * vec3<f32>(3.1, 1.35, 0.45) * (0.92 + 0.08 * flicker);
    }
    if (cls == CLS_GLOWSTONE || cls == CLS_REDSTONE_LAMP) {
        return albedo_lin * vec3<f32>(2.15, 1.65, 0.95);
    }
    if (cls == CLS_JACK_O_LANTERN) {
        let face_glow = smoothstep(0.55, 0.82, albedo_srgb.r * 0.6 + albedo_srgb.g * 0.4);
        return albedo_lin * vec3<f32>(2.4, 1.5, 0.55) * face_glow * flicker;
    }
    if (cls == CLS_SEA_LANTERN || cls == CLS_BEACON) {
        return albedo_lin * vec3<f32>(1.45, 2.15, 2.35);
    }
    if (cls == CLS_PORTAL) {
        return albedo_lin * vec3<f32>(2.1, 0.75, 2.8);
    }
    if (cls == CLS_REDSTONE_TORCH) {
        let red_tip = smoothstep(0.42, 0.75, albedo_srgb.r - albedo_srgb.g * 0.5);
        return vec3<f32>(2.8, 0.25, 0.14) * red_tip;
    }
    if (cls == CLS_EMISSIVE_OTHER) {
        let hot = smoothstep(0.45, 0.80, max(albedo_srgb.r, albedo_srgb.b));
        return albedo_lin * 1.45 * hot;
    }
    if (cls == CLS_ORE && (u.flags0.z & 2u) != 0u) {
        // Selective ore gem detection: stone pixels are neutral gray (low chroma), ore crystals
        // have crisp saturation (diamond/emerald/gold/redstone/lapis) or high brightness (iron/quartz)!
        let cmax = max(albedo_srgb.r, max(albedo_srgb.g, albedo_srgb.b));
        let cmin = min(albedo_srgb.r, min(albedo_srgb.g, albedo_srgb.b));
        let sat = cmax - cmin;
        let gem = smoothstep(0.11, 0.28, sat) + smoothstep(0.76, 0.90, cmax) * 0.45;
        return albedo_lin * clamp(gem, 0.0, 1.0) * 1.85;
    }
    return vec3<f32>(0.0);
}

@compute @workgroup_size(8, 8, 1)
fn cs_lighting(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(u.screen_params.x);
    let h = u32(u.screen_params.y);
    if (gid.x >= w || gid.y >= h) {
        return;
    }

    let px = vec2<i32>(gid.xy);
    let uv = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) * u.screen_params.zw;
    let depth = textureLoad(depth_tex, px, 0);
    let vol = textureSampleLevel(vol_tex, lin_samp, uv, 0.0);

    // 1. Sky Pixels (`depth >= 0.99998`): full-res crisp sky + sun/moon/stars + half-res clouds!
    if (depth >= 0.99998) {
        let wp_far = world_pos_from_depth(uv, 0.999);
        let ray_dir = normalize(wp_far - u.camera_pos.xyz);
        var sky = eval_sky_radiance(ray_dir, true);
        // Composite volumetric 3D clouds & atmospheric shafts cleanly over sky!
        sky = sky * vol.a + vol.rgb;
        // Underwater sky tint if eye is submerged
        if (u.flags1.x == 1u) {
            sky = mix(sky, vec3<f32>(0.04, 0.24, 0.34), 0.72);
        } else if (u.flags1.x == 2u) {
            sky = vec3<f32>(0.85, 0.22, 0.04);
        }
        textureStore(hdr_out, px, vec4<f32>(sky, 1.0));
        return;
    }

    // 2. Opaque Geometry Pixels
    let rt0 = textureLoad(gbuf0, px, 0);
    let rt1 = textureLoad(gbuf1, px, 0);
    let mat_byte = u32(round(rt0.a * 255.0));

    // Unshaded lines (block selection box & debug lines): crisp & unaffected by lighting/fog
    if ((mat_byte & 128u) != 0u) {
        let line_lin = pow(max(rt0.rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
        textureStore(hdr_out, px, vec4<f32>(line_lin, 1.0));
        return;
    }

    let cls = mat_byte & 31u;
    let is_entity = (mat_byte & 32u) != 0u;
    let is_foliage = (mat_byte & 64u) != 0u;
    let normal = decode_oct_normal(rt1.rg);
    let block_light = rt1.b;
    let sky_light = rt1.a;

    let wp = world_pos_from_depth(uv, depth);
    let view_vec = u.camera_pos.xyz - wp;
    let dist = length(view_vec);
    let view_dir = view_vec / max(dist, 1e-4);
    let lin_z = linearize_depth(depth);
    let noise_v = ign(vec2<f32>(gid.xy), u.flags0.x);

    var albedo_lin = pow(max(rt0.rgb, vec3<f32>(0.001)), vec3<f32>(2.2));
    let dim = u.flags0.y;
    let day_f = u.moon_dir.w;
    let rain = u.sun_color.w;
    let wetness = u.sky_zenith.w;

    // Rain puddles on upward-facing outdoor terrain (rich darker wet albedo + subtle glossy sky sheen!)
    var puddle = 0.0;
    if (dim == 0u && (u.flags0.z & 4u) != 0u && wetness > 0.02 && !is_entity && !is_foliage && normal.y > 0.85 && sky_light > 0.72) {
        let pn = vnoise2(wp.xz * 0.28) * 0.62 + vnoise2(wp.xz * 0.85 + vec2<f32>(4.2, 9.1)) * 0.38;
        let sky_open = smoothstep(0.72, 0.94, sky_light);
        puddle = smoothstep(0.60 - wetness * 0.12, 0.78 - wetness * 0.08, pn) * wetness * sky_open;
        albedo_lin *= mix(1.0, 0.76, puddle * 0.75 + wetness * sky_open * 0.14);
    }

    let gtao = compute_gtao(px, wp, normal, lin_z, noise_v);

    // Direct Sun / Moon lighting + Vogel-Disk Soft Shadows
    var direct = vec3<f32>(0.0);
    if (dim == 0u) {
        let ldir = u.shadow_dir.xyz;
        let ndotl = max(dot(normal, ldir), 0.0);
        let indoor_mask = smoothstep(0.06, 0.26, sky_light);
        var shadow_vis = 0.0;
        if (indoor_mask > 0.001 && (ndotl > 0.0 || is_foliage)) {
            shadow_vis = sample_soft_shadow(wp, normal, dist, noise_v, is_entity) * indoor_mask;
        }

        // Crisp sunlit diffuse + warm foliage subsurface scattering (leaves/grass glow when backlit!)
        var diff_term = ndotl;
        if (is_foliage) {
            let backlit = pow(max(dot(view_dir, -ldir), 0.0), 3.0) * 0.52;
            diff_term = max(ndotl, 0.28 + backlit);
        }
        direct = u.sun_color.rgb * diff_term * shadow_vis;

        // Subtle crisp Blinn-Phong specular on metals, snow, rain puddles, and entities
        let h_vec = normalize(ldir + view_dir);
        let ndoth = max(dot(normal, h_vec), 0.0);
        var spec_strength = 0.04;
        var spec_power = 28.0;
        if (cls == CLS_METAL) {
            spec_strength = 0.42;
            spec_power = 48.0;
        } else if (cls == CLS_SNOW) {
            spec_strength = 0.18;
            spec_power = 20.0;
        } else if (puddle > 0.05) {
            spec_strength = mix(0.08, 0.65, puddle);
            spec_power = mix(32.0, 96.0, puddle);
        }
        let spec = pow(ndoth, spec_power) * spec_strength * shadow_vis * max(ndotl, 0.0);
        direct += u.sun_color.rgb * spec;
    } else if (dim == 1u) {
        // Nether directional lava-horizon glow
        let ndotl = max(dot(normal, normalize(vec3<f32>(0.3, 0.6, 0.2))), 0.0) * 0.5 + 0.5;
        direct = u.sun_color.rgb * ndotl * 0.45;
    } else {
        // End ethereal directional rim lighting
        let ldir = normalize(vec3<f32>(0.45, 0.72, -0.52));
        let ndotl = max(dot(normal, ldir), 0.0) * 0.65 + 0.35;
        direct = u.sun_color.rgb * ndotl * 0.65;
    }

    // Cool Sky Hemisphere Ambient + Warm Sunlit Ground Bounce + Cave Minimum
    let hemi = normal.y * 0.5 + 0.5;
    let sky_curve = pow(sky_light, 1.35);
    let sky_fill = u.ambient_color.rgb * mix(0.48, 1.18, hemi) * sky_curve;
    let bounce_col = u.sun_color.rgb * vec3<f32>(0.075, 0.070, 0.055) * (1.0 - hemi) * sky_curve * day_f * (1.0 - rain * 0.7);
    let nv = u.ambient_color.w;
    let cave_floor = mix(vec3<f32>(0.016, 0.020, 0.028), vec3<f32>(0.38, 0.42, 0.48), nv);
    let ambient = (sky_fill + bounce_col + cave_floor) * gtao;

    // Cozy Warm Amber-Gold Blocklight (Torches, Lanterns, Lava, Glowstone!)
    let bl_pow = pow(block_light, 2.25) * 1.75 + pow(block_light, 5.2) * 1.25;
    let bl_tint = mix(vec3<f32>(1.15, 0.52, 0.16), vec3<f32>(1.28, 0.84, 0.44), block_light);
    let block_lit = bl_tint * bl_pow * u.jitter_anim.w * mix(0.65, 1.0, gtao);

    // Combine diffuse + ambient + blocklight + material emissives!
    let emissive = compute_emissive(albedo_lin, rt0.rgb, cls, u.jitter_anim.w);
    var lit = albedo_lin * (direct + ambient + block_lit) + emissive;

    // Glossy sky reflections in rain puddles (Schlick Fresnel with subtle raindrop ripple!)
    if (puddle > 0.02) {
        let rip = (vnoise2(wp.xz * 5.0 + vec2<f32>(u.camera_pos.w * 2.2, -u.camera_pos.w * 1.7)) - 0.5) * 0.08;
        let pn_refl = normalize(normal + vec3<f32>(rip, 0.0, -rip));
        let refl_dir = reflect(-view_dir, pn_refl);
        let refl_sky = eval_sky_radiance(refl_dir, false);
        let ndotv = max(dot(pn_refl, view_dir), 0.0);
        let fres = 0.04 + 0.96 * pow(1.0 - ndotv, 4.2);
        lit = mix(lit, refl_sky * 1.05, clamp(puddle * fres * 0.62, 0.0, 0.48));
    }

    // Distance Aerial Perspective Fog + Volumetric Sun Shafts
    let fog_start = u.clip_fog.z;
    let fog_end = u.clip_fog.w;
    var fog_f = 0.0;
    if (u.flags1.x == 1u) {
        // Underwater crystal turquoise absorption fog
        fog_f = 1.0 - exp(-dist * 0.055);
        let uw_col = mix(vec3<f32>(0.02, 0.16, 0.24), vec3<f32>(0.05, 0.30, 0.40), day_f);
        lit = mix(lit, uw_col, clamp(fog_f, 0.0, 0.96));
    } else if (u.flags1.x == 2u) {
        fog_f = 1.0 - exp(-dist * 0.45);
        lit = mix(lit, vec3<f32>(0.85, 0.22, 0.04), clamp(fog_f, 0.0, 0.98));
    } else if (dim == 1u) {
        fog_f = clamp(1.0 - exp(-dist * 0.011), 0.0, 0.88);
        lit = mix(lit, u.fog_color.rgb, fog_f);
    } else if (dim == 2u) {
        fog_f = smoothstep(fog_start * 0.45, fog_end * 1.05, dist) * 0.82;
        lit = mix(lit, u.fog_color.rgb, fog_f);
    } else {
        // Overworld smooth atmospheric horizon blend (hides chunk borders effortlessly!)
        let lin_fog = smoothstep(fog_start * 0.55, fog_end * 1.02, dist);
        let aerial = (1.0 - exp(-dist * mix(0.0014, 0.0055, rain))) * 0.42;
        fog_f = clamp(max(lin_fog, aerial), 0.0, 0.94);
        let ray_dir = -view_dir;
        let fog_sky = eval_sky_radiance(vec3<f32>(ray_dir.x, max(ray_dir.y, 0.02), ray_dir.z), false);
        lit = mix(lit, fog_sky, fog_f);
        // Add shadow-mapped volumetric sun shafts (strictly suppress half-res cloud bleed on silhouettes)
        let shaft_mask = step(0.985, vol.a);
        lit += vol.rgb * shaft_mask;
    }

    textureStore(hdr_out, px, vec4<f32>(max(lit, vec3<f32>(0.0)), 1.0));
}
