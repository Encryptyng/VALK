// GPU-Instanced Minecraft 1.8.9 Enchanted Extruded 2D Item Glint Overlay (`RenderItem.renderEffect`).
//
// Uses `@invariant @builtin(position)` identical to `extruded_item.wgsl` with `CompareOp::EQUAL`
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

struct GpuExtrudedItemInstance {
    col0_tx: vec4<f32>,
    col1_ty: vec4<f32>,
    col2_tz: vec4<f32>,
    base_color: vec4<f32>,
    overlay_color: vec4<f32>,
    light_meta: vec4<f32>,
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
var<storage, read> instances: array<GpuExtrudedItemInstance>;

struct ExtrudedVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal_layer: u32,
};

struct GlintVertexOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv0: vec2<f32>,
    @location(1) uv1: vec2<f32>,
    @location(2) alpha: f32,
    @location(3) dist: f32,
};

@vertex
fn vs_main(
    in: ExtrudedVertexIn,
    @builtin(instance_index) iid: u32,
) -> GlintVertexOut {
    let inst = instances[iid];
    var c0 = inst.col0_tx.xyz;
    var c1 = inst.col1_ty.xyz;
    var c2 = inst.col2_tz.xyz;
    var c3 = vec3<f32>(inst.col0_tx.w, inst.col1_ty.w, inst.col2_tz.w);
    if (inst.light_meta.z > 0.5) {
        let age_t = inst.col1_ty.x + camera.render_params.w;
        let hover = inst.col0_tx.w;
        let bob = sin(age_t * 0.1 + hover) * 0.1 + 0.1;
        let rot_y = age_t * 0.05 + hover;
        let sin_y = sin(rot_y);
        let cos_y = cos(rot_y);
        let s = inst.col1_ty.z;
        let z_off = inst.col1_ty.y;
        c0 = vec3<f32>(cos_y * s, 0.0, -sin_y * s);
        c1 = vec3<f32>(0.0, s, 0.0);
        c2 = vec3<f32>(sin_y * s, 0.0, cos_y * s);
        c3 = vec3<f32>(inst.col0_tx.x + sin_y * z_off, inst.col0_tx.y + bob + 0.25, inst.col0_tx.z + cos_y * z_off);
    }

    let world_pos = c0 * in.pos.x + c1 * in.pos.y + c2 * in.pos.z + c3;
    let is_ov = (in.normal_layer >> 8u) != 0u;
    let color = select(inst.base_color, inst.overlay_color, is_ov);
    let base_uv = vec4<f32>(in.uv, 0.0, 1.0);

    var out: GlintVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.uv0 = (glint.uv_matrix_0 * base_uv).xy;
    out.uv1 = (glint.uv_matrix_1 * base_uv).xy;
    out.alpha = color.a;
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
