// GPU-Instanced Minecraft 1.8.9 Enchanted Dropped Block Glint Overlay (`RenderItem.renderEffect`).
//
// Uses `@invariant @builtin(position)` identical to `dropped_block.wgsl` with `CompareOp::EQUAL`
// and additive dual-pass scrolling glint (`enchanted_item_glint.png`).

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

struct GlintUniform {
    uv_matrix_0: mat4x4<f32>,
    uv_matrix_1: mat4x4<f32>,
    tint_color: vec4<f32>,
    params: vec4<f32>,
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

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var glint_tex: texture_2d<f32>;

@group(1) @binding(1)
var glint_sampler: sampler;

@group(2) @binding(0)
var<uniform> glint: GlintUniform;

@group(3) @binding(0)
var<storage, read> instances: array<GpuDroppedBlockInstance>;

@group(3) @binding(1)
var<storage, read> uv_sets: array<GpuDroppedBlockUvSet>;

struct GlintVertexOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv0: vec2<f32>,
    @location(1) uv1: vec2<f32>,
    @location(2) alpha: f32,
    @location(3) dist: f32,
};

const CLUSTER_OFFSETS: array<vec3<f32>, 5> = array<vec3<f32>, 5>(
    vec3<f32>(0.0, 0.0, 0.0),
    vec3<f32>(0.07211214304, 0.02491743676, -0.01848757267),
    vec3<f32>(-0.002575761173, 0.07685644925, 0.1363935024),
    vec3<f32>(-0.02669012733, -0.08350791782, 0.06762894988),
    vec3<f32>(-0.08549709618, 0.05365375057, 0.0770919621),
);

const FACE_CORNER_SIGNS: array<vec3<f32>, 24> = array<vec3<f32>, 24>(
    vec3<f32>(-1.0,  1.0, -1.0),
    vec3<f32>(-1.0,  1.0,  1.0),
    vec3<f32>( 1.0,  1.0,  1.0),
    vec3<f32>( 1.0,  1.0, -1.0),
    vec3<f32>(-1.0, -1.0,  1.0),
    vec3<f32>(-1.0, -1.0, -1.0),
    vec3<f32>( 1.0, -1.0, -1.0),
    vec3<f32>( 1.0, -1.0,  1.0),
    vec3<f32>(-1.0,  1.0,  1.0),
    vec3<f32>(-1.0, -1.0,  1.0),
    vec3<f32>( 1.0, -1.0,  1.0),
    vec3<f32>( 1.0,  1.0,  1.0),
    vec3<f32>( 1.0,  1.0, -1.0),
    vec3<f32>( 1.0, -1.0, -1.0),
    vec3<f32>(-1.0, -1.0, -1.0),
    vec3<f32>(-1.0,  1.0, -1.0),
    vec3<f32>( 1.0,  1.0,  1.0),
    vec3<f32>( 1.0, -1.0,  1.0),
    vec3<f32>( 1.0, -1.0, -1.0),
    vec3<f32>( 1.0,  1.0, -1.0),
    vec3<f32>(-1.0,  1.0, -1.0),
    vec3<f32>(-1.0, -1.0, -1.0),
    vec3<f32>(-1.0, -1.0,  1.0),
    vec3<f32>(-1.0,  1.0,  1.0),
);

const QUAD_TRI_ORDER: array<u32, 6> = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> GlintVertexOut {
    let inst = instances[iid];
    let uv_idx = inst.meta_packed & 0xFFFFu;
    let cluster_idx = min((inst.meta_packed >> 24u) & 0x7u, 4u);
    let uv_set = uv_sets[uv_idx];

    let face = vid / 6u;
    let q_slot = QUAD_TRI_ORDER[vid % 6u];
    let sign = FACE_CORNER_SIGNS[face * 4u + q_slot];

    let elem_local = uv_set.center_pad.xyz + sign * uv_set.half_pad.xyz;
    // Bit 31 stores X pitch in place of the fixed world drop scale; bit 30 enables GPU bob/spin.
    let tipped = (inst.meta_packed & 0x80000000u) != 0u;
    let gpu_anim = (inst.meta_packed & 0x40000000u) != 0u;
    var p_pre = CLUSTER_OFFSETS[cluster_idx] + elem_local * select(inst.scale, 0.25, tipped || gpu_anim);
    if tipped {
        let sx = sin(inst.scale);
        let cx = cos(inst.scale);
        let pitch = mat2x2<f32>(cx, sx, -sx, cx);
        p_pre = vec3<f32>(p_pre.x, pitch * p_pre.yz);
    }

    var base_pos = inst.pos_rot.xyz;
    var rot_y = inst.pos_rot.w;
    if gpu_anim {
        let age_t = inst.scale + camera.render_params.w;
        let hover = inst.pos_rot.w;
        let bob = sin(age_t * 0.1 + hover) * 0.1 + 0.1;
        base_pos.y = base_pos.y + bob + 0.25;
        rot_y = age_t * 0.05 + hover;
    }
    let sin_y = sin(rot_y);
    let cos_y = cos(rot_y);
    let world_pos = base_pos + vec3<f32>(
        p_pre.x * cos_y + p_pre.z * sin_y,
        p_pre.y,
        -p_pre.x * sin_y + p_pre.z * cos_y,
    );

    let rect = uv_set.face_uvs[face];
    let uv_u = select(rect.x, rect.z, q_slot == 2u || q_slot == 3u);
    let uv_v = select(rect.y, rect.w, q_slot == 1u || q_slot == 2u);

    let tint_packed = select(inst.side_tint_rgba8, inst.top_tint_rgba8, face == 0u);
    let base_uv = vec4<f32>(uv_u, uv_v, 0.0, 1.0);

    var out: GlintVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.uv0 = (glint.uv_matrix_0 * base_uv).xy;
    out.uv1 = (glint.uv_matrix_1 * base_uv).xy;
    out.alpha = f32((tint_packed >> 24u) & 0xFFu) * (1.0 / 255.0);
    out.dist = length(world_pos - camera.camera_pos.xyz);
    return out;
}

@fragment
fn fs_main(in: GlintVertexOut) -> @location(0) vec4<f32> {
    let s0 = textureSample(glint_tex, glint_sampler, in.uv0).rgb * glint.tint_color.rgb;
    let s1 = textureSample(glint_tex, glint_sampler, in.uv1).rgb * glint.tint_color.rgb;

    if (in.alpha < 0.01) {
        discard;
    }

    let mode = glint.params.w;
    let w0 = select(0.0, 1.0, mode < 1.5);
    let w1 = select(0.0, 1.0, mode < 0.5 || mode >= 1.5);

    var glow = (s0 * s0 * w0 + s1 * s1 * w1) * glint.params.x * in.alpha;

    if (glint.params.z > 0.5) {
        let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
        let fog_factor = clamp((in.dist - camera.fog_params.x) / fog_span, 0.0, 1.0);
        glow = glow * (1.0 - fog_factor);
    }

    if (camera.render_params.z > 0.0) {
        glow = max(
            vec3<f32>(dot(glow, camera.grade_r.xyz), dot(glow, camera.grade_g.xyz), dot(glow, camera.grade_b.xyz)),
            vec3<f32>(0.0),
        );
    }

    return vec4<f32>(glow, 1.0);
}
