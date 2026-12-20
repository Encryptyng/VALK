// Native Valk Next-Gen Vulkan Shaderpack — GPU-Instanced Dropped 3D Block Shader
// Shares `@group(2)` (`dropped_block_ssbo_dsl`) directly with `VkFastRenderer` (zero copies).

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

struct GpuDroppedBlockInstance {
    pos_rot: vec4<f32>,
    side_tint_rgba8: u32,
    top_tint_rgba8: u32,
    meta_packed: u32,
    scale: f32,
};

struct GpuDroppedBlockUvSet {
    face_uvs: array<vec4<f32>, 6>,
    center_pad: vec4<f32>,
    half_pad: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: ValkUniforms;
@group(1) @binding(0) var main_tex: texture_2d<f32>;
@group(1) @binding(1) var main_samp: sampler;
@group(2) @binding(0) var<storage, read> instances: array<GpuDroppedBlockInstance>;
@group(2) @binding(1) var<storage, read> uv_sets: array<GpuDroppedBlockUvSet>;

const CLUSTER_OFFSETS: array<vec3<f32>, 5> = array<vec3<f32>, 5>(
    vec3<f32>(0.0, 0.0, 0.0),
    vec3<f32>(0.07211214304, 0.02491743676, -0.01848757267),
    vec3<f32>(-0.002575761173, 0.07685644925, 0.1363935024),
    vec3<f32>(-0.02669012733, -0.08350791782, 0.06762894988),
    vec3<f32>(-0.08549709618, 0.05365375057, 0.0770919621),
);

const FACE_CORNER_SIGNS: array<vec3<f32>, 24> = array<vec3<f32>, 24>(
    vec3<f32>(-1.0,  1.0, -1.0), vec3<f32>(-1.0,  1.0,  1.0), vec3<f32>( 1.0,  1.0,  1.0), vec3<f32>( 1.0,  1.0, -1.0),
    vec3<f32>(-1.0, -1.0,  1.0), vec3<f32>(-1.0, -1.0, -1.0), vec3<f32>( 1.0, -1.0, -1.0), vec3<f32>( 1.0, -1.0,  1.0),
    vec3<f32>(-1.0,  1.0,  1.0), vec3<f32>(-1.0, -1.0,  1.0), vec3<f32>( 1.0, -1.0,  1.0), vec3<f32>( 1.0,  1.0,  1.0),
    vec3<f32>( 1.0,  1.0, -1.0), vec3<f32>( 1.0, -1.0, -1.0), vec3<f32>(-1.0, -1.0, -1.0), vec3<f32>(-1.0,  1.0, -1.0),
    vec3<f32>( 1.0,  1.0,  1.0), vec3<f32>( 1.0, -1.0,  1.0), vec3<f32>( 1.0, -1.0, -1.0), vec3<f32>( 1.0,  1.0, -1.0),
    vec3<f32>(-1.0,  1.0, -1.0), vec3<f32>(-1.0, -1.0, -1.0), vec3<f32>(-1.0, -1.0,  1.0), vec3<f32>(-1.0,  1.0,  1.0),
);

const FACE_NORMALS: array<vec3<f32>, 6> = array<vec3<f32>, 6>(
    vec3<f32>( 0.0,  1.0,  0.0),
    vec3<f32>( 0.0, -1.0,  0.0),
    vec3<f32>( 0.0,  0.0,  1.0),
    vec3<f32>( 0.0,  0.0, -1.0),
    vec3<f32>( 1.0,  0.0,  0.0),
    vec3<f32>(-1.0,  0.0,  0.0),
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

struct DroppedOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) lm: vec2<f32>,
};

struct GbufOut {
    @location(0) rt0: vec4<f32>,
    @location(1) rt1: vec4<f32>,
};

fn eval_dropped(vid: u32, iid: u32) -> DroppedOut {
    let inst = instances[iid];
    let uv_idx = inst.meta_packed & 0xFFFFu;
    let bl = f32((inst.meta_packed >> 16u) & 0xFu) / 15.0;
    let sl = f32((inst.meta_packed >> 20u) & 0xFu) / 15.0;
    let cluster_idx = min((inst.meta_packed >> 24u) & 0x7u, 4u);
    let uv_set = uv_sets[uv_idx];

    let face = vid / 6u;
    let q_slot = QUAD_TRI_ORDER[vid % 6u];
    let sign = FACE_CORNER_SIGNS[face * 4u + q_slot];
    let elem_local = uv_set.center_pad.xyz + sign * uv_set.half_pad.xyz;
    let tipped = (inst.meta_packed & 0x80000000u) != 0u;
    let gpu_anim = (inst.meta_packed & 0x40000000u) != 0u;
    var p_pre = CLUSTER_OFFSETS[cluster_idx] + elem_local * select(inst.scale, 0.25, tipped || gpu_anim);
    var n0 = FACE_NORMALS[face];
    if (tipped) {
        let sx = sin(inst.scale);
        let cx = cos(inst.scale);
        let pitch = mat2x2<f32>(cx, sx, -sx, cx);
        p_pre = vec3<f32>(p_pre.x, pitch * p_pre.yz);
        n0 = vec3<f32>(n0.x, pitch * n0.yz);
    }
    var base_pos = inst.pos_rot.xyz;
    var rot_y = inst.pos_rot.w;
    if (gpu_anim) {
        let age_t = inst.scale + u.jitter_anim.z;
        let hover = inst.pos_rot.w;
        let bob = sin(age_t * 0.1 + hover) * 0.1 + 0.1;
        base_pos.y = base_pos.y + bob + 0.25;
        rot_y = age_t * 0.05 + hover;
    }
    let sy = sin(rot_y);
    let cy = cos(rot_y);
    let wp = base_pos + vec3<f32>(p_pre.x * cy + p_pre.z * sy, p_pre.y, -p_pre.x * sy + p_pre.z * cy);
    let wn = vec3<f32>(n0.x * cy + n0.z * sy, n0.y, -n0.x * sy + n0.z * cy);

    let rect = uv_set.face_uvs[face];
    let uv = vec2<f32>(
        select(rect.x, rect.z, q_slot == 2u || q_slot == 3u),
        select(rect.y, rect.w, q_slot == 1u || q_slot == 2u),
    );
    let tint = unpack_rgba8(select(inst.side_tint_rgba8, inst.top_tint_rgba8, face == 0u));

    var out: DroppedOut;
    out.clip_pos = vec4<f32>(wp, 1.0);
    out.uv = uv;
    out.color = tint;
    out.normal = wn;
    out.lm = vec2<f32>(bl, sl);
    return out;
}

@vertex
fn vs_gbuf(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> DroppedOut {
    var d = eval_dropped(vid, iid);
    d.clip_pos = u.view_proj * d.clip_pos;
    return d;
}

@vertex
fn vs_shadow(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> DroppedOut {
    var d = eval_dropped(vid, iid);
    d.clip_pos = u.shadow_vp * d.clip_pos;
    return d;
}

@fragment
fn fs_gbuf(in: DroppedOut) -> GbufOut {
    let texel = textureSample(main_tex, main_samp, in.uv);
    if (texel.a < 0.15) {
        discard;
    }
    var out: GbufOut;
    out.rt0 = vec4<f32>(clamp(texel.rgb * in.color.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 32.0 / 255.0);
    out.rt1 = vec4<f32>(encode_oct_normal(in.normal), in.lm.x, in.lm.y);
    return out;
}

@fragment
fn fs_shadow(in: DroppedOut) {
    let a = textureSample(main_tex, main_samp, in.uv).a;
    if (a < 0.25) {
        discard;
    }
}
