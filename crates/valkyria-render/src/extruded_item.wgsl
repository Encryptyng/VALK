// GPU-Instanced Minecraft 1.8.9 Extruded 2D Item Renderer (Third-Person Held + Dropped Flat Items).
//
// Draws hundreds of held swords/tools/bows/potions and dropped 2D item stacks in ONE instanced
// `draw_indexed` call per unique item sprite using a persistent static local-space mesh buffer +
// 96-byte per-instance SSBO — matching `CachedExtrudedSpriteMesh::append_transformed` + `entity.wgsl`
// 100% 1-to-1!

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
var atlas_tex: texture_2d<f32>;

@group(1) @binding(1)
var atlas_sampler: sampler;

@group(2) @binding(0)
var lightmap_tex: texture_2d<f32>;

@group(2) @binding(1)
var lightmap_sampler: sampler;

@group(3) @binding(0)
var<storage, read> instances: array<GpuExtrudedItemInstance>;

struct ExtrudedVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal_layer: u32,
};

struct ExtrudedVertexOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    // Only `uv_fog` needs perspective interpolation; face shading/tint/lightmap are flat-folded!
    @location(0) uv_fog: vec3<f32>,
    @location(1) @interpolate(flat) color_shaded: vec3<f32>,
};

@vertex
fn vs_main(
    in: ExtrudedVertexIn,
    @builtin(instance_index) iid: u32,
) -> ExtrudedVertexOut {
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

    // Exact cofactor basis matching `CachedExtrudedSpriteMesh::append_transformed` (including reflections).
    let raw_nx = cross(c1, c2);
    let raw_ny = cross(c2, c0);
    let raw_nz = cross(c0, c1);
    let lx = dot(raw_nx, raw_nx);
    let ly = dot(raw_ny, raw_ny);
    let lz = dot(raw_nz, raw_nz);
    let nx = select(vec3<f32>(0.0), raw_nx * inverseSqrt(lx), lx > 1e-12);
    let ny = select(vec3<f32>(0.0), raw_ny * inverseSqrt(ly), ly > 1e-12);
    let nz = select(vec3<f32>(0.0), raw_nz * inverseSqrt(lz), lz > 1e-12);

    let ncode = in.normal_layer & 0xFFu;
    var wn = nx;
    if (ncode == 1u) {
        wn = -nx;
    } else if (ncode == 2u) {
        wn = ny;
    } else if (ncode == 3u) {
        wn = -ny;
    } else if (ncode == 4u) {
        wn = nz;
    } else if (ncode == 5u) {
        wn = -nz;
    }

    let is_ov = (in.normal_layer >> 8u) != 0u;
    let color = select(inst.base_color, inst.overlay_color, is_ov);
    let shade = mc_entity_shade(wn);
    let bl = clamp(i32(inst.light_meta.x + 0.5), 0, 15);
    let sl = clamp(i32(inst.light_meta.y + 0.5), 0, 15);
    let lm = textureLoad(lightmap_tex, vec2<i32>(bl, sl), 0).rgb;
    let dist = length(world_pos - camera.camera_pos.xyz);
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    let fog_val = select(
        (dist - camera.fog_params.x) / fog_span,
        dist,
        camera.fog_color.w > 0.0,
    );

    var out: ExtrudedVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.uv_fog = vec3<f32>(in.uv, fog_val);
    out.color_shaded = color.rgb * shade * lm;
    return out;
}

fn mc_entity_shade(normal: vec3<f32>) -> f32 {
    let len_sq = dot(normal, normal);
    if (len_sq < 1e-8) {
        return 1.0;
    }
    let n = normal * inverseSqrt(len_sq);
    let l0 = vec3<f32>(0.16169041, 0.80845207, -0.56591645);
    let l1 = vec3<f32>(-0.16169041, 0.80845207, 0.56591645);
    return clamp(0.4 + 0.6 * max(dot(n, l0), 0.0) + 0.6 * max(dot(n, l1), 0.0), 0.0, 1.0);
}

fn compute_fog_factor(fog_val: f32) -> f32 {
    if (camera.fog_color.w > 0.0) {
        return clamp(1.0 - exp(-camera.fog_color.w * fog_val), 0.0, 1.0);
    }
    return clamp(fog_val, 0.0, 1.0);
}

fn apply_inline_grade(rgb: vec3<f32>) -> vec3<f32> {
    if (camera.render_params.z > 0.0) {
        let v = vec4<f32>(rgb, 1.0);
        return clamp(
            vec3<f32>(dot(v, camera.grade_r), dot(v, camera.grade_g), dot(v, camera.grade_b)),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
    }
    return rgb;
}

@fragment
fn fs_main(in: ExtrudedVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv_fog.xy);
    if (texel.a < 0.1) {
        discard;
    }
    let lit = texel.rgb * in.color_shaded;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_fog_factor(in.uv_fog.z)));
    return vec4<f32>(final_rgb, 1.0);
}
