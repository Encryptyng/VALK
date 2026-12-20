// Native Valk Next-Gen Vulkan Shaderpack — Pass 1: Split Cached Shadow Depth Pass
// 100% clean-room original WGSL targeting universal Vulkan 1.1+.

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

struct ShadowOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

fn decode_terrain_world_pos(pos_light: vec4<u32>, inst: u32) -> vec3<f32> {
    let dx = i32(inst & 0x7FFu) - 1024;
    let dz = i32((inst >> 11u) & 0x7FFu) - 1024;
    let y_mode = (inst >> 22u) & 0x1Fu;
    let raw_min_sy = (u.flags0.w >> 16u) & 0xFFu;
    let min_sec_y = select(i32(raw_min_sy), i32(raw_min_sy) - 256, raw_min_sy >= 128u);
    let cam_cx = floor(u.camera_pos.x * 0.0625);
    let cam_cz = floor(u.camera_pos.z * 0.0625);
    let wx = (cam_cx + f32(dx)) * 16.0 + f32(pos_light.x) * (1.0 / 2048.0) - 2.0;
    let wz = (cam_cz + f32(dz)) * 16.0 + f32(pos_light.z) * (1.0 / 2048.0) - 2.0;
    let wy = select(
        f32(i32(y_mode) + min_sec_y) * 16.0 + f32(pos_light.y) * (1.0 / 2048.0) - 2.0,
        f32(pos_light.y) * (1.0 / 128.0) - 68.0,
        y_mode == 31u,
    );
    return vec3<f32>(wx, wy, wz);
}

// Solid terrain shadow VS: zero alpha test, pure depth-only hardware speed!
@vertex
fn vs_terrain_solid(in: TerrainVertexIn, @builtin(instance_index) inst: u32) -> @builtin(position) vec4<f32> {
    let wp = decode_terrain_world_pos(in.pos_light, inst);
    return u.shadow_vp * vec4<f32>(wp, 1.0);
}

// Cutout terrain shadow VS (leaves, fences, tall grass, flowers, iron bars)
@vertex
fn vs_terrain_cutout(in: TerrainVertexIn, @builtin(instance_index) inst: u32) -> ShadowOut {
    var out: ShadowOut;
    let wp = decode_terrain_world_pos(in.pos_light, inst);
    out.clip_pos = u.shadow_vp * vec4<f32>(wp, 1.0);
    out.uv = in.uv;
    return out;
}

@vertex
fn vs_entity(in: EntityVertexIn) -> ShadowOut {
    var out: ShadowOut;
    out.clip_pos = u.shadow_vp * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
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

@vertex
fn vs_box(@builtin(vertex_index) vid: u32, in: BoxInstIn) -> ShadowOut {
    let face = vid / 6u;
    let tri_i = vid % 6u;
    let flags = (in.packed.y >> 8u) & 0xFu;
    let mirrored = (flags & 1u) != 0u;
    var q_slot = QUAD_TRI_ORDER[tri_i];
    if (mirrored) {
        q_slot = 3u - q_slot;
    }
    let q = FACE_QUADS[face];
    let corner_idx = select(
        select(q.x, q.y, q_slot == 1u),
        select(q.z, q.w, q_slot == 3u),
        q_slot >= 2u,
    );
    let lp = vec4<f32>(CUBE_CORNERS[corner_idx], 1.0);
    let wp = vec3<f32>(dot(in.row0, lp), dot(in.row1, lp), dot(in.row2, lp));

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

    var out: ShadowOut;
    out.clip_pos = u.shadow_vp * vec4<f32>(wp, 1.0);
    out.uv = uv;
    return out;
}

@vertex
fn vs_extruded(in: ExtrudedIn) -> ShadowOut {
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
    var out: ShadowOut;
    out.clip_pos = u.shadow_vp * vec4<f32>(wp, 1.0);
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_cutout(in: ShadowOut) {
    let a = textureSample(main_tex, main_samp, in.uv).a;
    if (a < 0.25) {
        discard;
    }
}
