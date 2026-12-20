// Native Valk Next-Gen Vulkan Shaderpack — Pass 5: Crystal Water, Ice, Glass & Particles
// 100% clean-room original WGSL targeting universal Vulkan 1.1+.
//
// Renders translucent terrain (crystal depth-tinted turquoise water with animated ripples,
// projected underwater caustics, Fresnel sky+clouds+SSR reflections & sun sparkle; glossy ice;
// stained glass), translucent entities, GPU-instanced particles, and weather directly over `hdr_lit`.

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
@group(1) @binding(0) var main_tex: texture_2d<f32>;
@group(1) @binding(1) var main_samp: sampler;
@group(2) @binding(0) var depth_opaque: texture_depth_2d;
@group(2) @binding(1) var prev_hdr: texture_2d<f32>;
@group(2) @binding(2) var lin_samp: sampler;

struct TerrainVertexIn {
    @location(0) pos_light: vec4<u32>,
    @location(1) uv: vec2<f32>,
    @location(2) color_shade: vec4<f32>,
};

struct EntityVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) color: vec4<f32>,
};

struct ParticleVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct BoxInstIn {
    @location(0) row0: vec4<f32>,
    @location(1) row1: vec4<f32>,
    @location(2) row2: vec4<f32>,
    @location(3) packed: vec4<u32>,
};

struct WaterVertOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world_pos: vec3<f32>,
    @location(3) normal: vec3<f32>,
    @location(4) lm: vec2<f32>,
    @location(5) @interpolate(flat) cls: u32,
};

const CLS_WATER: u32 = 1u;
const CLS_PORTAL: u32 = 15u;
const CLS_ICE: u32 = 16u;
const CLS_GLASS: u32 = 17u;
const CLS_STAINED_GLASS: u32 = 18u;
const CLS_PARTICLE: u32 = 63u;

const FACE_NORMALS: array<vec3<f32>, 8> = array<vec3<f32>, 8>(
    vec3<f32>( 0.0,  1.0,  0.0),
    vec3<f32>( 0.0, -1.0,  0.0),
    vec3<f32>( 0.0,  0.0, -1.0),
    vec3<f32>( 0.0,  0.0,  1.0),
    vec3<f32>(-1.0,  0.0,  0.0),
    vec3<f32>( 1.0,  0.0,  0.0),
    vec3<f32>( 0.0,  1.0,  0.0),
    vec3<f32>( 0.0,  1.0,  0.0),
);

@vertex
fn vs_terrain_trans(in: TerrainVertexIn, @builtin(instance_index) inst: u32) -> WaterVertOut {
    let dx = i32(inst & 0x7FFu) - 1024;
    let dz = i32((inst >> 11u) & 0x7FFu) - 1024;
    let y_mode = (inst >> 22u) & 0x1Fu;
    let raw_min_sy = (u.flags0.w >> 16u) & 0xFFu;
    let min_sec_y = select(i32(raw_min_sy), i32(raw_min_sy) - 256, raw_min_sy >= 128u);
    let cam_cx = floor(u.camera_pos.x * 0.0625);
    let cam_cz = floor(u.camera_pos.z * 0.0625);
    let wx = (cam_cx + f32(dx)) * 16.0 + f32(in.pos_light.x) * (1.0 / 2048.0) - 2.0;
    let wz = (cam_cz + f32(dz)) * 16.0 + f32(in.pos_light.z) * (1.0 / 2048.0) - 2.0;
    let wy = select(
        f32(i32(y_mode) + min_sec_y) * 16.0 + f32(in.pos_light.y) * (1.0 / 2048.0) - 2.0,
        f32(in.pos_light.y) * (1.0 / 128.0) - 68.0,
        y_mode == 31u,
    );
    let vmeta = u32(round(in.color_shade.a * 255.0));
    let nidx = vmeta & 7u;
    let cls = (vmeta >> 3u) & 31u;
    let bl = clamp(f32(in.pos_light.w & 0xFFu) * (1.0 / 240.0), 0.0, 1.0);
    let sl = clamp(f32((in.pos_light.w >> 8u) & 0xFFu) * (1.0 / 240.0), 0.0, 1.0);

    var wp = vec3<f32>(wx, wy, wz);
    // Subtle organic surface wave motion on water vertices
    if (cls == CLS_WATER && nidx == 0u) {
        let t = u.camera_pos.w;
        wp.y += (sin(wx * 1.3 + t * 2.1) + cos(wz * 1.5 - t * 1.8)) * 0.014;
    }

    var out: WaterVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    out.uv = in.uv;
    out.color = vec4<f32>(in.color_shade.rgb, 1.0);
    out.world_pos = wp;
    out.normal = FACE_NORMALS[nidx];
    out.lm = vec2<f32>(bl, sl);
    out.cls = cls;
    return out;
}

@vertex
fn vs_entity_trans(in: EntityVertexIn) -> WaterVertOut {
    var out: WaterVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.world_pos = in.pos;
    let nlen = dot(in.normal, in.normal);
    out.normal = select(vec3<f32>(0.0, 1.0, 0.0), in.normal * inverseSqrt(nlen), nlen > 1e-8);
    out.lm = vec2<f32>(0.25, 0.90);
    out.cls = CLS_PARTICLE;
    return out;
}

@vertex
fn vs_particle(in: ParticleVertexIn) -> WaterVertOut {
    var out: WaterVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.world_pos = in.pos;
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    out.lm = vec2<f32>(0.35, 0.92);
    out.cls = CLS_PARTICLE;
    return out;
}

const CUBE_CORNERS: array<vec3<f32>, 8> = array<vec3<f32>, 8>(
    vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(1.0, 1.0, 0.0), vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 1.0), vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(0.0, 1.0, 1.0),
);
const FACE_QUADS: array<vec4<u32>, 6> = array<vec4<u32>, 6>(
    vec4<u32>(5u, 1u, 2u, 6u), vec4<u32>(0u, 4u, 7u, 3u), vec4<u32>(5u, 4u, 0u, 1u),
    vec4<u32>(2u, 3u, 7u, 6u), vec4<u32>(1u, 0u, 3u, 2u), vec4<u32>(4u, 5u, 6u, 7u),
);
const QUAD_TRI_ORDER: array<u32, 6> = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);

fn unpack_rgba8(p: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(p & 0xFFu), f32((p >> 8u) & 0xFFu), f32((p >> 16u) & 0xFFu), f32((p >> 24u) & 0xFFu),
    ) * (1.0 / 255.0);
}

@vertex
fn vs_box_trans(@builtin(vertex_index) vid: u32, in: BoxInstIn) -> WaterVertOut {
    let face = vid / 6u;
    let tri_i = vid % 6u;
    let flags = (in.packed.y >> 8u) & 0xFu;
    let mirrored = (flags & 1u) != 0u;
    var q_slot = QUAD_TRI_ORDER[tri_i];
    if (mirrored) { q_slot = 3u - q_slot; }
    let q = FACE_QUADS[face];
    let c0 = CUBE_CORNERS[q.x];
    let c1 = CUBE_CORNERS[q.y];
    let c2 = CUBE_CORNERS[q.z];
    let corner_idx = select(select(q.x, q.y, q_slot == 1u), select(q.z, q.w, q_slot == 3u), q_slot >= 2u);
    let lp = vec4<f32>(CUBE_CORNERS[corner_idx], 1.0);
    let wp = vec3<f32>(dot(in.row0, lp), dot(in.row1, lp), dot(in.row2, lp));

    let e1l = c1 - c0;
    let e2l = c2 - c0;
    let e1w = vec3<f32>(dot(in.row0.xyz, e1l), dot(in.row1.xyz, e1l), dot(in.row2.xyz, e1l));
    let e2w = vec3<f32>(dot(in.row0.xyz, e2l), dot(in.row1.xyz, e2l), dot(in.row2.xyz, e2l));
    let raw_n = cross(e1w, e2w) * select(1.0, -1.0, mirrored);
    let n = select(vec3<f32>(0.0, 1.0, 0.0), normalize(raw_n), dot(raw_n, raw_n) > 1e-12);

    let tu = f32(in.packed.x & 0xFFu);
    let tv = f32((in.packed.x >> 8u) & 0xFFu);
    let dx = f32((in.packed.x >> 16u) & 0xFFu);
    let dy = f32((in.packed.x >> 24u) & 0xFFu);
    let dz = f32(in.packed.y & 0xFFu);
    var u1 = tu; var v1 = tv; var u2 = tu; var v2 = tv;
    if (face == 0u) { u1 = tu + dz + dx; v1 = tv + dz; u2 = u1 + dz; v2 = v1 + dy; }
    else if (face == 1u) { u1 = tu; v1 = tv + dz; u2 = tu + dz; v2 = v1 + dy; }
    else if (face == 2u) { u1 = tu + dz; v1 = tv; u2 = u1 + dx; v2 = tv + dz; }
    else if (face == 3u) { u1 = tu + dz + dx; v1 = tv + dz; u2 = u1 + dx; v2 = tv; }
    else if (face == 4u) { u1 = tu + dz; v1 = tv + dz; u2 = u1 + dx; v2 = v1 + dy; }
    else { u1 = tu + dz + dx + dz; v1 = tv + dz; u2 = u1 + dx; v2 = v1 + dy; }
    let uv = vec2<f32>(
        select(u1, u2, q_slot == 0u || q_slot == 3u) * 0.015625,
        select(v1, v2, q_slot == 2u || q_slot == 3u) * 0.015625,
    );
    let bl = f32((in.packed.y >> 12u) & 0xFu) / 15.0;
    let sl = f32((in.packed.y >> 16u) & 0xFu) / 15.0;

    var out: WaterVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    out.uv = uv;
    out.color = unpack_rgba8(in.packed.z);
    out.world_pos = wp;
    out.normal = n;
    out.lm = vec2<f32>(bl, sl);
    out.cls = CLS_PARTICLE;
    return out;
}

fn world_pos_from_depth(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let h = u.inv_view_proj * ndc;
    return h.xyz / h.w;
}

fn eval_refl_sky(rdir: vec3<f32>) -> vec3<f32> {
    let up = max(rdir.y, 0.0);
    let h_t = pow(1.0 - up, 3.2);
    var sky = mix(u.sky_zenith.rgb, u.sky_horizon.rgb, h_t);
    let cos_s = max(dot(rdir, u.sun_dir.xyz), 0.0);
    let sun_vis = smoothstep(-0.12, 0.08, u.sun_dir.y) * (1.0 - u.sun_color.w * 0.88);
    sky += mix(vec3<f32>(1.15, 0.88, 0.56), vec3<f32>(1.65, 0.55, 0.18), u.shadow_dir.w)
        * (pow(cos_s, 8.0) * 0.35 + pow(cos_s, 64.0) * 1.1) * sun_vis;
    // Soft procedural cloud band in reflection for rich sky mirror look
    if (rdir.y > 0.04 && u.flags0.y == 0u && (u.flags0.w & 3u) != 0u) {
        let p = rdir.xz / (rdir.y + 0.15) * 1.8 + vec2<f32>(u.camera_pos.w * 0.015, 0.0);
        let c = sin(p.x * 2.3 + cos(p.y * 1.9)) * cos(p.y * 2.1 - sin(p.x * 1.7));
        let cm = smoothstep(0.32, 0.78, c * 0.5 + 0.5) * smoothstep(0.04, 0.25, rdir.y);
        let cloud_c = mix(vec3<f32>(0.15, 0.20, 0.32), vec3<f32>(1.15, 1.12, 1.06), u.moon_dir.w);
        sky = mix(sky, cloud_c, cm * 0.42);
    }
    return sky;
}

// Multi-octave analytic water wave normal perturbation (crisp ripples at all distances!)
fn water_wave_normal(xz: vec2<f32>, base_n: vec3<f32>, t: f32, dist: f32) -> vec3<f32> {
    let fade = 1.0 - smoothstep(28.0, 120.0, dist);
    if (fade <= 0.01 || abs(base_n.y) < 0.5) {
        return base_n;
    }
    let p1 = xz * 2.3 + vec2<f32>(t * 1.35, t * 0.85);
    let p2 = xz * 4.7 + vec2<f32>(-t * 1.75, t * 1.25);
    let p3 = xz * 9.1 + vec2<f32>(t * 2.4, -t * 1.95);
    let dx = cos(p1.x + sin(p1.y * 0.8)) * 0.055
           + cos(p2.x * 0.9 - p2.y * 0.6) * 0.035
           + cos(p3.x + p3.y) * 0.018;
    let dz = cos(p1.y - sin(p1.x * 0.7)) * 0.055
           + sin(p2.y * 0.85 + p2.x * 0.55) * 0.035
           - sin(p3.y - p3.x) * 0.018;
    return normalize(vec3<f32>(-dx * fade, 1.0, -dz * fade));
}

// Projected animated underwater caustic network on submerged sand & stone!
fn eval_caustics(bed_xz: vec2<f32>, t: f32) -> f32 {
    let a = bed_xz * 2.1 + vec2<f32>(t * 0.65, t * 0.42);
    let b = bed_xz * 2.85 + vec2<f32>(-t * 0.52, t * 0.71);
    let w1 = abs(sin(a.x + sin(a.y * 1.3)) + cos(a.y + cos(a.x * 1.2)));
    let w2 = abs(sin(b.x * 1.1 - cos(b.y)) + cos(b.y * 1.2 + sin(b.x)));
    let c = pow(clamp(1.0 - min(w1, w2) * 0.55, 0.0, 1.0), 4.0);
    return c;
}

// Fast 6-step adaptive Screen-Space Reflection raymarch against `depth_opaque` reading `prev_hdr`!
fn trace_water_ssr(wp: vec3<f32>, rdir: vec3<f32>, fresnel: f32) -> vec4<f32> {
    if (u.flags1.z == 0u || ((u.flags0.w >> 4u) & 3u) < 2u || fresnel < 0.07) {
        return vec4<f32>(0.0);
    }
    let max_px = vec2<i32>(i32(u.screen_params.x) - 1, i32(u.screen_params.y) - 1);
    var step_len = 0.85;
    var ray_p = wp + rdir * 0.30;
    for (var i = 0u; i < 6u; i++) {
        ray_p += rdir * step_len;
        step_len *= 1.55;
        let c = u.unjittered_vp * vec4<f32>(ray_p, 1.0);
        if (c.w <= 0.05) {
            break;
        }
        let ndc = c.xyz / c.w;
        let suv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
        if (suv.x < 0.01 || suv.x > 0.99 || suv.y < 0.01 || suv.y > 0.99 || ndc.z <= 0.0 || ndc.z >= 1.0) {
            break;
        }
        let spx = clamp(vec2<i32>(suv * u.screen_params.xy), vec2<i32>(0), max_px);
        let sd = textureLoad(depth_opaque, spx, 0);
        if (sd < 0.9999 && ndc.z > sd && (ndc.z - sd) < 0.018) {
            // Reproject hit point into previous frame HDR history
            let pc = u.prev_view_proj * vec4<f32>(ray_p, 1.0);
            if (pc.w > 0.05) {
                let pndc = pc.xyz / pc.w;
                let puv = vec2<f32>(pndc.x * 0.5 + 0.5, 0.5 - pndc.y * 0.5);
                if (puv.x > 0.01 && puv.x < 0.99 && puv.y > 0.01 && puv.y < 0.99) {
                    let hit_col = textureSampleLevel(prev_hdr, lin_samp, puv, 0.0).rgb;
                    let edge = smoothstep(0.01, 0.12, min(min(puv.x, 1.0 - puv.x), min(puv.y, 1.0 - puv.y)));
                    return vec4<f32>(hit_col, edge * 0.88);
                }
            }
            break;
        }
    }
    return vec4<f32>(0.0);
}

// Fullbright effects are emitted light. Fog can attenuate it but must never
// add a constant color across the quad. Black samples contribute exactly zero.
@fragment
fn fs_additive(in: WaterVertOut) -> @location(0) vec4<f32> {
    let texel = textureSample(main_tex, main_samp, in.uv);
    let dist = distance(u.camera_pos.xyz, in.world_pos);
    let visibility = 1.0 - smoothstep(u.clip_fog.z * 0.55, u.clip_fog.w * 1.02, dist);
    let emission = max(texel.rgb * in.color.rgb, vec3<f32>(0.0));
    return vec4<f32>(emission * visibility, 0.0);
}

@fragment
fn fs_water(in: WaterVertOut) -> @location(0) vec4<f32> {
    let texel = textureSample(main_tex, main_samp, in.uv);
    let view_vec = u.camera_pos.xyz - in.world_pos;
    let dist = length(view_vec);
    let view_dir = view_vec / max(dist, 1e-4);
    let dim = u.flags0.y;
    let day_f = u.moon_dir.w;
    let rain = u.sun_color.w;

    // 1. Crystal-Clear Reimagined Water!
    if (in.cls == CLS_WATER) {
        let px = clamp(
            vec2<i32>(in.clip_pos.xy),
            vec2<i32>(0),
            vec2<i32>(i32(u.screen_params.x) - 1, i32(u.screen_params.y) - 1),
        );
        let screen_uv = in.clip_pos.xy * u.screen_params.zw;
        let bed_depth = textureLoad(depth_opaque, px, 0);
        var water_thickness = 6.0;
        var bed_pos = in.world_pos - vec3<f32>(0.0, 4.0, 0.0);
        if (bed_depth < 0.99995) {
            bed_pos = world_pos_from_depth(screen_uv, bed_depth);
            water_thickness = max(length(bed_pos - in.world_pos), 0.08);
        }

        let wn = water_wave_normal(in.world_pos.xz, in.normal, u.camera_pos.w, dist);
        let ndotv = clamp(dot(wn, view_dir), 0.001, 1.0);
        let fresnel = clamp(0.03 + 0.97 * pow(1.0 - ndotv, 4.4), 0.03, 0.94);

        // Crystal shallow turquoise -> deep sapphire ocean gradient (dimension-aware!)
        let depth_t = 1.0 - exp(-water_thickness * 0.22);
        var shallow_col = vec3<f32>(0.065, 0.38, 0.42) * (0.24 + 0.82 * day_f);
        var deep_col = vec3<f32>(0.010, 0.085, 0.18) * (0.20 + 0.76 * day_f);
        if (dim == 1u) {
            shallow_col = vec3<f32>(0.24, 0.09, 0.05);
            deep_col = vec3<f32>(0.10, 0.03, 0.018);
        } else if (dim == 2u) {
            shallow_col = vec3<f32>(0.07, 0.08, 0.22);
            deep_col = vec3<f32>(0.025, 0.02, 0.085);
        }
        let water_body = mix(shallow_col, deep_col, depth_t) * mix(1.0, 0.58, rain * 0.7) * max(in.lm.y, 0.14);

        // Delicate projected animated underwater caustics in sunlit shallows!
        var caustic_glow = vec3<f32>(0.0);
        if ((u.flags0.z & 32u) != 0u && dim == 0u && day_f > 0.05 && in.lm.y > 0.25 && water_thickness < 12.0) {
            let sun_shift = u.sun_dir.xz * (water_thickness / max(u.sun_dir.y, 0.28)) * 0.32;
            let c_pat = eval_caustics(bed_pos.xz + sun_shift, u.camera_pos.w);
            let c_atten = exp(-water_thickness * 0.26) * smoothstep(0.08, 0.42, water_thickness);
            caustic_glow = u.sun_color.rgb * vec3<f32>(0.36, 0.82, 0.86) * c_pat * c_atten * 0.30 * (1.0 - rain * 0.85);
        }

        // Sky + Cloud + optional Screen-Space Reflection + crisp Sun Specular Sparkle!
        let refl_mode = (u.flags0.w >> 4u) & 3u;
        var refl_col = eval_refl_sky(reflect(-view_dir, wn)) * max(in.lm.y, 0.15);
        if (refl_mode >= 2u) {
            let ssr = trace_water_ssr(in.world_pos, reflect(-view_dir, wn), fresnel);
            refl_col = mix(refl_col, ssr.rgb, ssr.a);
        }
        if (refl_mode == 0u) {
            refl_col *= 0.35;
        }

        let h_vec = normalize(u.shadow_dir.xyz + view_dir);
        let ndoth = max(dot(wn, h_vec), 0.0);
        let sun_spec = u.sun_color.rgb * (pow(ndoth, 190.0) * 3.6 + pow(ndoth, 28.0) * 0.28)
                     * smoothstep(0.2, 0.8, in.lm.y) * (1.0 - rain * 0.85);

        // Warm blocklight reflection on water near torches/lanterns
        let bl_glow = vec3<f32>(1.1, 0.62, 0.25) * pow(in.lm.x, 2.5) * 0.75;

        let base_alpha = clamp(mix(0.22, 0.86, depth_t), 0.20, 0.88);
        let final_alpha = clamp(mix(base_alpha, 0.94, fresnel * 0.82), 0.22, 0.96);
        var out_col = mix(water_body + caustic_glow + bl_glow, refl_col, fresnel * 0.88) + sun_spec;

        // Aerial distance fog blend matching `lighting.wgsl`
        let fog_f = smoothstep(u.clip_fog.z * 0.55, u.clip_fog.w * 1.02, dist);
        let ray_d = -view_dir;
        let fog_sky = eval_refl_sky(vec3<f32>(ray_d.x, max(ray_d.y, 0.02), ray_d.z));
        out_col = mix(out_col, fog_sky, clamp(fog_f, 0.0, 0.94));
        return vec4<f32>(max(out_col, vec3<f32>(0.0)), final_alpha);
    }

    // 2. Stained Glass, Ice, Nether Portal, Translucent Entities & Particles
    let alpha = texel.a * in.color.a;
    if (alpha < 0.015) {
        discard;
    }
    let albedo_lin = pow(max(texel.rgb * in.color.rgb, vec3<f32>(0.001)), vec3<f32>(2.2));

    if (in.cls == CLS_PORTAL) {
        return vec4<f32>(albedo_lin * vec3<f32>(2.4, 0.85, 3.1), clamp(alpha * 0.85, 0.2, 0.9));
    }

    let ndotl = max(dot(in.normal, u.shadow_dir.xyz), 0.0) * 0.75 + 0.25;
    let sky_l = pow(in.lm.y, 1.3);
    let direct = u.sun_color.rgb * ndotl * sky_l * 0.65;
    let amb = u.ambient_color.rgb * sky_l + vec3<f32>(0.02, 0.025, 0.035);
    let bl = vec3<f32>(1.15, 0.65, 0.25) * pow(in.lm.x, 2.3) * 1.5;
    var lit = albedo_lin * (direct + amb + bl);

    if (in.cls == CLS_ICE || in.cls == CLS_GLASS || in.cls == CLS_STAINED_GLASS) {
        let ndotv = clamp(dot(in.normal, view_dir), 0.01, 1.0);
        let fres = 0.06 + 0.94 * pow(1.0 - ndotv, 4.5);
        let refl = eval_refl_sky(reflect(-view_dir, in.normal)) * sky_l;
        let h_vec = normalize(u.shadow_dir.xyz + view_dir);
        let spec = u.sun_color.rgb * pow(max(dot(in.normal, h_vec), 0.0), 80.0) * 1.1 * sky_l;
        lit = mix(lit, refl, fres * 0.55) + spec;
    }

    let fog_f = clamp(smoothstep(u.clip_fog.z * 0.55, u.clip_fog.w * 1.02, dist), 0.0, 0.92);
    lit = mix(lit, u.fog_color.rgb, fog_f);
    return vec4<f32>(max(lit, vec3<f32>(0.0)), alpha);
}
