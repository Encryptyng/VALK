// GPU-Instanced Minecraft 1.8.9 `ModelBox` Entity Renderer (`Texture2DArray` + Zero Vertex/Index Buffer).
//
// Renders hundreds of Players (with up to 480 live custom skins!), Worn Armor, and Armor Stands in
// ONE SINGLE `draw(0..36, 0..N)` call — matching `box_mesh.rs` + `entity.wgsl` 100% 1-to-1!

struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>, // xyz = camera world pos, w = default entity sky lightmap V
    fog_params: vec4<f32>, // x = fog_start, y = fog_end, z = sun_brightness, w = default entity block lightmap U
    fog_color: vec4<f32>,  // rgb = dynamic 1.8.9 sky/horizon fog color, w = GL_EXP density
    grade_r: vec4<f32>,
    grade_g: vec4<f32>,
    grade_b: vec4<f32>,
    render_params: vec4<f32>,
    world_params: vec4<f32>,
};

struct GpuEntityBoxInstance {
    row0: vec4<f32>,
    row1: vec4<f32>,
    row2: vec4<f32>,
    uv_pos_size: u32,   // tex_u(8) | tex_v(8)<<8 | dx(8)<<16 | dy(8)<<24
    meta_packed: u32,   // dz(8) | flags(4)<<8 | bl(4)<<12 | sl(4)<<16 | tex_layer(12)<<20
    color_rgba8: u32,
    overlay_rgba8: u32,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var skin_array: texture_2d_array<f32>;

@group(1) @binding(1)
var skin_sampler: sampler;

@group(2) @binding(0)
var lightmap_tex: texture_2d<f32>;

@group(2) @binding(1)
var lightmap_sampler: sampler;

@group(3) @binding(0)
var<storage, read> boxes: array<GpuEntityBoxInstance>;

struct BoxVertexOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    // Only `uv_fog` needs perspective interpolation; all face lighting/tint/overlay/lightmap
    // attributes are flat-folded in VS, cutting rasterizer interpolation & FS texture fetches!
    @location(0) uv_fog: vec3<f32>,
    @location(1) @interpolate(flat) color_shaded: vec4<f32>,
    @location(2) @interpolate(flat) overlay_color: vec4<f32>,
    @location(3) @interpolate(flat) flags_layer: vec2<u32>,
};

// Exact 8 unit-cube corners matching `ModelBox.java` vertexPositions[0..8]:
const CUBE_CORNERS: array<vec3<f32>, 8> = array<vec3<f32>, 8>(
    vec3<f32>(0.0, 0.0, 0.0), // 0
    vec3<f32>(1.0, 0.0, 0.0), // 1
    vec3<f32>(1.0, 1.0, 0.0), // 2
    vec3<f32>(0.0, 1.0, 0.0), // 3
    vec3<f32>(0.0, 0.0, 1.0), // 4
    vec3<f32>(1.0, 0.0, 1.0), // 5
    vec3<f32>(1.0, 1.0, 1.0), // 6
    vec3<f32>(0.0, 1.0, 1.0), // 7
);

// Exact 6 quads from `box_mesh.rs:209-219` (4 corner indices per face):
const FACE_QUADS: array<vec4<u32>, 6> = array<vec4<u32>, 6>(
    vec4<u32>(5u, 1u, 2u, 6u), // 0: +X
    vec4<u32>(0u, 4u, 7u, 3u), // 1: -X
    vec4<u32>(5u, 4u, 0u, 1u), // 2: -Y (top in world space)
    vec4<u32>(2u, 3u, 7u, 6u), // 3: +Y (bottom in world space)
    vec4<u32>(1u, 0u, 3u, 2u), // 4: -Z (front)
    vec4<u32>(4u, 5u, 6u, 7u), // 5: +Z (back)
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
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> BoxVertexOut {
    let b = boxes[iid];
    let face = vid / 6u;
    let tri_i = vid % 6u;
    let flags = (b.meta_packed >> 8u) & 0xFu;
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
    let local_p = vec4<f32>(CUBE_CORNERS[corner_idx], 1.0);
    let world_pos = vec3<f32>(
        dot(b.row0, local_p),
        dot(b.row1, local_p),
        dot(b.row2, local_p),
    );

    // Exact outward unit normal matching `box_mesh.rs:249-251` for both mirrored & non-mirrored boxes.
    let e1_local = c1 - c0;
    let e2_local = c2 - c0;
    let e1_w = vec3<f32>(dot(b.row0.xyz, e1_local), dot(b.row1.xyz, e1_local), dot(b.row2.xyz, e1_local));
    let e2_w = vec3<f32>(dot(b.row0.xyz, e2_local), dot(b.row1.xyz, e2_local), dot(b.row2.xyz, e2_local));
    let raw_n = cross(e1_w, e2_w) * select(1.0, -1.0, mirrored);
    let n_len_sq = dot(raw_n, raw_n);
    let normal = select(vec3<f32>(0.0), raw_n * inverseSqrt(n_len_sq), n_len_sq > 1e-12);

    // Exact `ModelBox.java:60-101` UV rectangle for `face` on 64×64 normalized array layer.
    let u = f32(b.uv_pos_size & 0xFFu);
    let tv = f32((b.uv_pos_size >> 8u) & 0xFFu);
    let dx = f32((b.uv_pos_size >> 16u) & 0xFFu);
    let dy = f32((b.uv_pos_size >> 24u) & 0xFFu);
    let dz = f32(b.meta_packed & 0xFFu);
    const INV_64: f32 = 0.015625;

    var u1 = u;
    var v1 = tv;
    var u2 = u;
    var v2 = tv;
    if (face == 0u) {
        u1 = u + dz + dx;
        v1 = tv + dz;
        u2 = u1 + dz;
        v2 = v1 + dy;
    } else if (face == 1u) {
        u1 = u;
        v1 = tv + dz;
        u2 = u + dz;
        v2 = v1 + dy;
    } else if (face == 2u) {
        u1 = u + dz;
        v1 = tv;
        u2 = u1 + dx;
        v2 = tv + dz;
    } else if (face == 3u) {
        u1 = u + dz + dx;
        v1 = tv + dz;
        u2 = u1 + dx;
        v2 = tv;
    } else if (face == 4u) {
        u1 = u + dz;
        v1 = tv + dz;
        u2 = u1 + dx;
        v2 = v1 + dy;
    } else {
        u1 = u + dz + dx + dz;
        v1 = tv + dz;
        u2 = u1 + dx;
        v2 = v1 + dy;
    }

    // Exact `TexturedQuad.java`: q0=(u2,v1), q1=(u1,v1), q2=(u1,v2), q3=(u2,v2).
    let uv_u = select(u1, u2, q_slot == 0u || q_slot == 3u) * INV_64;
    let uv_v = select(v1, v2, q_slot == 2u || q_slot == 3u) * INV_64;

    let bl = i32((b.meta_packed >> 12u) & 0xFu);
    let sl = i32((b.meta_packed >> 16u) & 0xFu);
    let tex_layer = b.meta_packed >> 20u;
    let sampled_lm = textureLoad(lightmap_tex, vec2<i32>(bl, sl), 0).rgb;
    let lm = select(sampled_lm, vec3<f32>(1.0), (flags & 2u) != 0u);

    let color = unpack4x8unorm(b.color_rgba8);
    let shade = select(
        select(1.0, mc_entity_shade_unit(normal), n_len_sq > 1e-12),
        1.0,
        (flags & 8u) != 0u,
    );
    let dist = length(world_pos - camera.camera_pos.xyz);
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    let fog_val = select(
        (dist - camera.fog_params.x) / fog_span,
        dist,
        camera.fog_color.w > 0.0,
    );

    var out: BoxVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.uv_fog = vec3<f32>(uv_u, uv_v, fog_val);
    out.color_shaded = vec4<f32>(color.rgb * shade * lm, color.a);
    out.overlay_color = unpack4x8unorm(b.overlay_rgba8);
    out.flags_layer = vec2<u32>(flags, tex_layer);
    return out;
}

fn mc_entity_shade_unit(n: vec3<f32>) -> f32 {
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

fn apply_fog(lit: vec3<f32>, fog_val: f32) -> vec3<f32> {
    return mix(lit, camera.fog_color.rgb, compute_fog_factor(fog_val));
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
fn fs_opaque(in: BoxVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(skin_array, skin_sampler, in.uv_fog.xy, i32(in.flags_layer.y));
    if (texel.a < 0.1) {
        discard;
    }
    let flags = in.flags_layer.x;
    let lit_base = texel.rgb * in.color_shaded.rgb;
    let lit = mix(lit_base, in.overlay_color.rgb, clamp(in.overlay_color.a, 0.0, 1.0));
    let final_rgb = apply_inline_grade(select(apply_fog(lit, in.uv_fog.z), lit, (flags & 4u) != 0u));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_translucent(in: BoxVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(skin_array, skin_sampler, in.uv_fog.xy, i32(in.flags_layer.y));
    let alpha = texel.a * in.color_shaded.a;
    if (alpha < 0.01) {
        discard;
    }
    let flags = in.flags_layer.x;
    let lit_base = texel.rgb * in.color_shaded.rgb;
    let lit = mix(lit_base, in.overlay_color.rgb, clamp(in.overlay_color.a, 0.0, 1.0));
    let final_rgb = apply_inline_grade(select(apply_fog(lit, in.uv_fog.z), lit, (flags & 4u) != 0u));
    return vec4<f32>(final_rgb, alpha);
}
