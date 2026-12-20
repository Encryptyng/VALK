// Native Valk Next-Gen Vulkan Shaderpack — Pass 2: Ultra-Compact 2-RT G-Buffer
// 100% clean-room original WGSL targeting universal Vulkan 1.1+.
//
// Targets (64 bits/px total, zero STORAGE flag -> full hardware DCC!):
//   RT0 (RGBA8_UNORM): rgb = sRGB albedo * biome tint * vanilla AO, a = block_class(5b) | flags(3b)
//   RT1 (RGBA8_UNORM): rg  = octahedral world unit normal (16-bit), b = block_light, a = sky_light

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

struct BoxInstIn {
    @location(0) row0: vec4<f32>,
    @location(1) row1: vec4<f32>,
    @location(2) row2: vec4<f32>,
    @location(3) packed: vec4<u32>,
};

struct ExtrudedIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal_layer: u32,
    @location(3) col0_tx: vec4<f32>,
    @location(4) col1_ty: vec4<f32>,
    @location(5) col2_tz: vec4<f32>,
    @location(6) base_color: vec4<f32>,
    @location(7) overlay_color: vec4<f32>,
    @location(8) light_meta: vec4<f32>,
};

struct LineVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct GbufVertOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) lm: vec2<f32>,
    @location(4) @interpolate(flat) mat_byte: u32,
};

struct GbufOut {
    @location(0) rt0: vec4<f32>,
    @location(1) rt1: vec4<f32>,
};

// Block classes matching `shaderpack::block_class`
const CLS_LEAVES: u32 = 3u;
const CLS_TALL_GRASS: u32 = 4u;
const CLS_FLOWERS: u32 = 5u;
const CLS_CROPS: u32 = 6u;
const CLS_VINES: u32 = 7u;
const CLS_LILYPAD: u32 = 8u;
const CLS_TORCH: u32 = 9u;
const CLS_FIRE: u32 = 10u;
const CLS_SAPLING: u32 = 27u;
const CLS_DOUBLE_PLANT: u32 = 28u;
const CLS_REDSTONE_TORCH: u32 = 29u;

const FLAG_ENTITY: u32 = 32u;
const FLAG_FOLIAGE_SSS: u32 = 64u;
const FLAG_UNSHADED: u32 = 128u;

const FACE_NORMALS: array<vec3<f32>, 8> = array<vec3<f32>, 8>(
    vec3<f32>( 0.0,  1.0,  0.0), // 0: +Y
    vec3<f32>( 0.0, -1.0,  0.0), // 1: -Y
    vec3<f32>( 0.0,  0.0, -1.0), // 2: -Z
    vec3<f32>( 0.0,  0.0,  1.0), // 3: +Z
    vec3<f32>(-1.0,  0.0,  0.0), // 4: -X
    vec3<f32>( 1.0,  0.0,  0.0), // 5: +X
    vec3<f32>( 0.0,  1.0,  0.0), // 6: diag -> up
    vec3<f32>( 0.0,  1.0,  0.0), // 7: fallback -> up
);

const VANILLA_FACE_SHADE: array<f32, 8> = array<f32, 8>(
    1.0, 0.5, 0.8, 0.8, 0.6, 0.6, 1.0, 1.0,
);

fn encode_oct_normal(n_in: vec3<f32>) -> vec2<f32> {
    let n = normalize(n_in + vec3<f32>(0.0, 1e-6, 0.0));
    let inv_l1 = 1.0 / (abs(n.x) + abs(n.y) + abs(n.z));
    var p = n.xy * inv_l1;
    if (n.z < 0.0) {
        let sx = select(-1.0, 1.0, p.x >= 0.0);
        let sy = select(-1.0, 1.0, p.y >= 0.0);
        p = vec2<f32>((1.0 - abs(p.y)) * sx, (1.0 - abs(p.x)) * sy);
    }
    return clamp(p * 0.5 + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
}

fn is_cross_plant(cls: u32) -> bool {
    return cls == CLS_TALL_GRASS || cls == CLS_FLOWERS || cls == CLS_CROPS
        || cls == CLS_SAPLING || cls == CLS_DOUBLE_PLANT || cls == CLS_TORCH
        || cls == CLS_FIRE || cls == CLS_REDSTONE_TORCH || cls == CLS_VINES;
}

fn is_foliage(cls: u32) -> bool {
    return cls == CLS_LEAVES || cls == CLS_TALL_GRASS || cls == CLS_FLOWERS
        || cls == CLS_CROPS || cls == CLS_VINES || cls == CLS_LILYPAD
        || cls == CLS_SAPLING || cls == CLS_DOUBLE_PLANT;
}

fn compute_wind_offset(wp: vec3<f32>, cls: u32, sky_light: f32) -> vec3<f32> {
    if ((u.flags0.z & 1u) == 0u) {
        return vec3<f32>(0.0);
    }
    let t = u.camera_pos.w;
    let wind_boost = 1.0 + u.sun_color.w * 1.45; // Stronger breeze during rain!
    let sky_att = clamp(sky_light * 1.25, 0.15, 1.0);

    if (cls == CLS_LEAVES) {
        let ph = wp.x * 0.72 + wp.y * 0.55 + wp.z * 0.68;
        let gust = sin(t * 1.65 + ph) * 0.65 + sin(t * 3.15 + ph * 1.7) * 0.35;
        let gust_z = cos(t * 1.42 + ph * 1.2) * 0.6 + sin(t * 2.75 + wp.x * 1.1) * 0.4;
        let amp = 0.026 * wind_boost * sky_att;
        return vec3<f32>(gust * amp, sin(t * 2.3 + ph) * amp * 0.45, gust_z * amp);
    }
    if (cls == CLS_TALL_GRASS || cls == CLS_FLOWERS || cls == CLS_CROPS || cls == CLS_SAPLING || cls == CLS_DOUBLE_PLANT) {
        // Anchor bottom vertices on block floor so stalks bend smoothly from the soil!
        let frac_y = fract(wp.y);
        let top_weight = clamp(frac_y * 1.35, 0.0, 1.0);
        let ph = wp.x * 0.95 + wp.z * 0.85;
        let sway_x = (sin(t * 2.1 + ph) * 0.7 + sin(t * 4.4 + ph * 1.9) * 0.3);
        let sway_z = (cos(t * 1.85 + ph * 1.15) * 0.65 + sin(t * 3.7 + wp.z * 1.4) * 0.35);
        let amp = 0.055 * wind_boost * sky_att * top_weight;
        return vec3<f32>(sway_x * amp, 0.0, sway_z * amp);
    }
    if (cls == CLS_VINES) {
        let ph = wp.x * 0.8 + wp.y * 0.9 + wp.z * 0.8;
        let amp = 0.032 * wind_boost * sky_att;
        return vec3<f32>(sin(t * 1.9 + ph) * amp, 0.0, cos(t * 1.6 + ph) * amp);
    }
    if (cls == CLS_LILYPAD) {
        let bob = sin(t * 2.2 + wp.x * 1.3 + wp.z * 1.1) * 0.015;
        return vec3<f32>(0.0, bob, 0.0);
    }
    return vec3<f32>(0.0);
}

@vertex
fn vs_terrain(in: TerrainVertexIn, @builtin(instance_index) inst: u32) -> GbufVertOut {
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
    wp += compute_wind_offset(wp, cls, sl);

    let cross_plant = is_cross_plant(cls);
    var n = FACE_NORMALS[nidx];
    if (cross_plant) {
        n = vec3<f32>(0.0, 1.0, 0.0);
    }

    // Remove vanilla baked directional face shade on solid/cubic faces while keeping pure biome tint & AO!
    var tint_ao = in.color_shade.rgb;
    if (!cross_plant) {
        let fshade = VANILLA_FACE_SHADE[nidx];
        let unshaded = min(tint_ao / max(fshade, 0.25), vec3<f32>(1.0));
        // Keep ~15% subtle Minecraft directional contrast + full real sunlight in lighting.wgsl
        tint_ao = mix(tint_ao, unshaded, 0.88);
    }

    var mat = cls;
    if (is_foliage(cls)) {
        mat |= FLAG_FOLIAGE_SSS;
    }

    var out: GbufVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    out.uv = in.uv;
    out.color = vec4<f32>(tint_ao, 1.0);
    out.normal = n;
    out.lm = vec2<f32>(bl, sl);
    out.mat_byte = mat;
    return out;
}

@vertex
fn vs_entity(in: EntityVertexIn) -> GbufVertOut {
    var out: GbufVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    let nlen = dot(in.normal, in.normal);
    out.normal = select(vec3<f32>(0.0, 1.0, 0.0), in.normal * inverseSqrt(nlen), nlen > 1e-8);
    // CPU entities encode approximate skylight via vertex brightness; provide smooth default outdoor/indoor light
    out.lm = vec2<f32>(0.25, 0.92);
    out.mat_byte = FLAG_ENTITY;
    return out;
}

const CUBE_CORNERS: array<vec3<f32>, 8> = array<vec3<f32>, 8>(
    vec3<f32>(0.0, 0.0, 0.0),
    vec3<f32>(1.0, 0.0, 0.0),
    vec3<f32>(1.0, 1.0, 0.0),
    vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, 0.0, 1.0),
    vec3<f32>(1.0, 0.0, 1.0),
    vec3<f32>(1.0, 1.0, 1.0),
    vec3<f32>(0.0, 1.0, 1.0),
);

const FACE_QUADS: array<vec4<u32>, 6> = array<vec4<u32>, 6>(
    vec4<u32>(5u, 1u, 2u, 6u),
    vec4<u32>(0u, 4u, 7u, 3u),
    vec4<u32>(5u, 4u, 0u, 1u),
    vec4<u32>(2u, 3u, 7u, 6u),
    vec4<u32>(1u, 0u, 3u, 2u),
    vec4<u32>(4u, 5u, 6u, 7u),
);

const QUAD_TRI_ORDER: array<u32, 6> = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);

fn unpack_rgba8(p: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(p & 0xFFu),
        f32((p >> 8u) & 0xFFu),
        f32((p >> 16u) & 0xFFu),
        f32((p >> 24u) & 0xFFu),
    ) * (1.0 / 255.0);
}

@vertex
fn vs_box(@builtin(vertex_index) vid: u32, in: BoxInstIn) -> GbufVertOut {
    let face = vid / 6u;
    let tri_i = vid % 6u;
    let flags = (in.packed.y >> 8u) & 0xFu;
    let mirrored = (flags & 1u) != 0u;
    var q_slot = QUAD_TRI_ORDER[tri_i];
    if (mirrored) {
        q_slot = 3u - q_slot;
    }
    let q = FACE_QUADS[face];
    let c0 = CUBE_CORNERS[q.x];
    let c1 = CUBE_CORNERS[q.y];
    let c2 = CUBE_CORNERS[q.z];
    let corner_idx = select(
        select(q.x, q.y, q_slot == 1u),
        select(q.z, q.w, q_slot == 3u),
        q_slot >= 2u,
    );
    let lp = vec4<f32>(CUBE_CORNERS[corner_idx], 1.0);
    let wp = vec3<f32>(dot(in.row0, lp), dot(in.row1, lp), dot(in.row2, lp));

    let e1l = c1 - c0;
    let e2l = c2 - c0;
    let e1w = vec3<f32>(dot(in.row0.xyz, e1l), dot(in.row1.xyz, e1l), dot(in.row2.xyz, e1l));
    let e2w = vec3<f32>(dot(in.row0.xyz, e2l), dot(in.row1.xyz, e2l), dot(in.row2.xyz, e2l));
    let raw_n = cross(e1w, e2w) * select(1.0, -1.0, mirrored);
    let nlen = dot(raw_n, raw_n);
    let n = select(vec3<f32>(0.0, 1.0, 0.0), raw_n * inverseSqrt(nlen), nlen > 1e-12);

    let tu = f32(in.packed.x & 0xFFu);
    let tv = f32((in.packed.x >> 8u) & 0xFFu);
    let dx = f32((in.packed.x >> 16u) & 0xFFu);
    let dy = f32((in.packed.x >> 24u) & 0xFFu);
    let dz = f32(in.packed.y & 0xFFu);
    var u1 = tu;
    var v1 = tv;
    var u2 = tu;
    var v2 = tv;
    if (face == 0u) {
        u1 = tu + dz + dx; v1 = tv + dz; u2 = u1 + dz; v2 = v1 + dy;
    } else if (face == 1u) {
        u1 = tu; v1 = tv + dz; u2 = tu + dz; v2 = v1 + dy;
    } else if (face == 2u) {
        u1 = tu + dz; v1 = tv; u2 = u1 + dx; v2 = tv + dz;
    } else if (face == 3u) {
        u1 = tu + dz + dx; v1 = tv + dz; u2 = u1 + dx; v2 = tv;
    } else if (face == 4u) {
        u1 = tu + dz; v1 = tv + dz; u2 = u1 + dx; v2 = v1 + dy;
    } else {
        u1 = tu + dz + dx + dz; v1 = tv + dz; u2 = u1 + dx; v2 = v1 + dy;
    }
    let uv = vec2<f32>(
        select(u1, u2, q_slot == 0u || q_slot == 3u) * 0.015625,
        select(v1, v2, q_slot == 2u || q_slot == 3u) * 0.015625,
    );

    let bl = f32((in.packed.y >> 12u) & 0xFu) / 15.0;
    let sl = f32((in.packed.y >> 16u) & 0xFu) / 15.0;
    let fullbright = (flags & 2u) != 0u;
    let base_col = unpack_rgba8(in.packed.z);
    let ov_col = unpack_rgba8(in.packed.w);
    let col = vec4<f32>(mix(base_col.rgb, ov_col.rgb, ov_col.a), base_col.a);

    var out: GbufVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    out.uv = uv;
    out.color = col;
    out.normal = n;
    out.lm = select(vec2<f32>(bl, sl), vec2<f32>(1.0, 1.0), fullbright);
    out.mat_byte = select(FLAG_ENTITY, 11u | FLAG_ENTITY, fullbright);
    return out;
}

@vertex
fn vs_extruded(in: ExtrudedIn) -> GbufVertOut {
    var c0 = in.col0_tx.xyz;
    var c1 = in.col1_ty.xyz;
    var c2 = in.col2_tz.xyz;
    var c3 = vec3<f32>(in.col0_tx.w, in.col1_ty.w, in.col2_tz.w);
    if (in.light_meta.z > 0.5) {
        let age_t = in.col1_ty.x + u.jitter_anim.z;
        let hover = in.col0_tx.w;
        let bob = sin(age_t * 0.1 + hover) * 0.1 + 0.1;
        let rot_y = age_t * 0.05 + hover;
        let sy = sin(rot_y);
        let cy = cos(rot_y);
        let s = in.col1_ty.z;
        let z_off = in.col1_ty.y;
        c0 = vec3<f32>(cy * s, 0.0, -sy * s);
        c1 = vec3<f32>(0.0, s, 0.0);
        c2 = vec3<f32>(sy * s, 0.0, cy * s);
        c3 = vec3<f32>(in.col0_tx.x + sy * z_off, in.col0_tx.y + bob + 0.25, in.col0_tx.z + cy * z_off);
    }
    let wp = c0 * in.pos.x + c1 * in.pos.y + c2 * in.pos.z + c3;
    let raw_nx = cross(c1, c2);
    let raw_ny = cross(c2, c0);
    let raw_nz = cross(c0, c1);
    let nx = select(vec3<f32>(1.0, 0.0, 0.0), normalize(raw_nx), dot(raw_nx, raw_nx) > 1e-12);
    let ny = select(vec3<f32>(0.0, 1.0, 0.0), normalize(raw_ny), dot(raw_ny, raw_ny) > 1e-12);
    let nz = select(vec3<f32>(0.0, 0.0, 1.0), normalize(raw_nz), dot(raw_nz, raw_nz) > 1e-12);
    let ncode = in.normal_layer & 0xFFu;
    var wn = nx;
    if (ncode == 1u) { wn = -nx; }
    else if (ncode == 2u) { wn = ny; }
    else if (ncode == 3u) { wn = -ny; }
    else if (ncode == 4u) { wn = nz; }
    else if (ncode == 5u) { wn = -nz; }

    let is_ov = (in.normal_layer >> 8u) != 0u;
    let col = select(in.base_color, in.overlay_color, is_ov);
    let bl = clamp(in.light_meta.x / 15.0, 0.0, 1.0);
    let sl = clamp(in.light_meta.y / 15.0, 0.0, 1.0);

    var out: GbufVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    out.uv = in.uv;
    out.color = col;
    out.normal = wn;
    out.lm = vec2<f32>(bl, sl);
    out.mat_byte = FLAG_ENTITY;
    return out;
}

@vertex
fn vs_line(in: LineVertexIn) -> GbufVertOut {
    var out: GbufVertOut;
    out.clip_pos = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = vec2<f32>(0.0);
    out.color = in.color;
    out.normal = vec3<f32>(0.0, 1.0, 0.0);
    out.lm = vec2<f32>(1.0, 1.0);
    out.mat_byte = FLAG_UNSHADED;
    return out;
}

@fragment
fn fs_solid(in: GbufVertOut) -> GbufOut {
    let texel = textureSample(main_tex, main_samp, in.uv);
    let rgb = clamp(texel.rgb * in.color.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    var out: GbufOut;
    out.rt0 = vec4<f32>(rgb, f32(in.mat_byte) * (1.0 / 255.0));
    out.rt1 = vec4<f32>(encode_oct_normal(in.normal), in.lm.x, in.lm.y);
    return out;
}

@fragment
fn fs_cutout(in: GbufVertOut) -> GbufOut {
    let texel = textureSample(main_tex, main_samp, in.uv);
    if (texel.a < 0.15) {
        discard;
    }
    var rgb = texel.rgb * in.color.rgb;
    if (u.entity_tint.a > 0.001) {
        rgb = mix(rgb, u.entity_tint.rgb, u.entity_tint.a);
    }
    var out: GbufOut;
    out.rt0 = vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), f32(in.mat_byte) * (1.0 / 255.0));
    out.rt1 = vec4<f32>(encode_oct_normal(in.normal), in.lm.x, in.lm.y);
    return out;
}

@fragment
fn fs_line(in: GbufVertOut) -> GbufOut {
    var out: GbufOut;
    out.rt0 = vec4<f32>(clamp(in.color.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), f32(FLAG_UNSHADED) * (1.0 / 255.0));
    out.rt1 = vec4<f32>(0.5, 0.5, 1.0, 1.0);
    return out;
}
