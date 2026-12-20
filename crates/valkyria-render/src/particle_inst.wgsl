// GPU-Instanced Particle Billboard Shader (20 TPS Retained SSBO, Zero Per-Frame CPU Rebuild).
//
// Uses only 3 descriptor sets (`@group(0)` camera, `@group(1)` sprite atlas, `@group(2)` globals +
// retained `GpuParticleInstance` SSBO) so it stays strictly within WebGPU/Vulkan's universal
// 4-bind-group baseline while requiring ZERO per-frame vertex uploads between 20 TPS ticks.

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

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var atlas_tex: texture_2d<f32>;

@group(1) @binding(1)
var atlas_sampler: sampler;

struct ParticleGlobals {
    // xyz = camera right basis, w = clamped partial_ticks in [0, 1]
    cam_right_t: vec4<f32>,
    // xyz = camera up basis, w = unused
    cam_up_pad: vec4<f32>,
};

struct GpuParticleInstance {
    prev_pos_scale0: vec4<f32>,
    pos_scale1: vec4<f32>,
    uv_rect: vec4<f32>,
    color0: vec4<f32>,
    extra: vec4<f32>,
};

@group(2) @binding(0)
var<uniform> p_globals: ParticleGlobals;

@group(2) @binding(1)
var<storage, read> particles: array<GpuParticleInstance>;

struct ParticleInstOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color_shade: vec4<f32>,
    @location(2) dist: f32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> ParticleInstOut {
    var out: ParticleInstOut;
    let inst = particles[iid];
    let t = clamp(p_globals.cam_right_t.w, 0.0, 1.0);
    let mode = inst.extra.y;

    // 2 triangles covering CCW quad: (0,1,2), (0,2,3)
    // v0: (-1,-1) [u_min, v_max], v1: (+1,-1) [u_max, v_max],
    // v2: (+1,+1) [u_max, v_min], v3: (-1,+1) [u_min, v_min]
    var sx: f32 = -1.0;
    var sy: f32 = -1.0;
    if (vid == 1u) {
        sx = 1.0;
        sy = -1.0;
    } else if (vid == 2u || vid == 4u) {
        sx = 1.0;
        sy = 1.0;
    } else if (vid == 5u) {
        sx = -1.0;
        sy = 1.0;
    }

    var uv_rect = inst.uv_rect;
    var world_pos: vec3<f32>;

    if (mode > 1.5) {
        // ExplosionLarge: animated 4x4 explosion.png sprite frame
        let frame = u32(((inst.uv_rect.x + t) * 15.0) / max(inst.uv_rect.y, 1.0));
        if (frame > 15u) {
            out.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
            out.uv = vec2<f32>(0.0, 0.0);
            out.color_shade = vec4<f32>(0.0);
            out.dist = 0.0;
            return out;
        }
        let u0 = f32(frame % 4u) * 0.25;
        let v0 = f32(frame / 4u) * 0.25;
        uv_rect = vec4<f32>(u0, v0, u0 + 0.24975, v0 + 0.24975);
        let center = mix(inst.prev_pos_scale0.xyz, inst.pos_scale1.xyz, t);
        let half_sz = mix(inst.prev_pos_scale0.w, inst.pos_scale1.w, t);
        world_pos = center
            + p_globals.cam_right_t.xyz * (sx * half_sz)
            + p_globals.cam_up_pad.xyz * (sy * half_sz);
    } else if (mode > 0.5) {
        // Footstep: flat XZ ground-aligned decal at y + 0.005
        let p = inst.pos_scale1.xyz;
        world_pos = vec3<f32>(p.x + sx * 0.125, p.y + 0.005, p.z - sy * 0.125);
    } else {
        // Standard camera-facing billboard
        let center = mix(inst.prev_pos_scale0.xyz, inst.pos_scale1.xyz, t);
        let half_sz = mix(inst.prev_pos_scale0.w, inst.pos_scale1.w, t);
        world_pos = center
            + p_globals.cam_right_t.xyz * (sx * half_sz)
            + p_globals.cam_up_pad.xyz * (sy * half_sz);
    }

    let u = select(uv_rect.x, uv_rect.z, sx > 0.0);
    let v = select(uv_rect.w, uv_rect.y, sy > 0.0);
    let alpha = mix(inst.color0.a, inst.extra.x, t);

    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.uv = vec2<f32>(u, v);
    out.color_shade = vec4<f32>(inst.color0.rgb, alpha);
    out.dist = length(world_pos - camera.camera_pos.xyz);
    return out;
}

fn compute_particle_fog_factor(dist: f32) -> f32 {
    if (camera.fog_color.w > 0.0) {
        return clamp(1.0 - exp(-camera.fog_color.w * dist), 0.0, 1.0);
    }
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    return clamp((dist - camera.fog_params.x) / fog_span, 0.0, 1.0);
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
fn fs_main(in: ParticleInstOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    let alpha = texel.a * in.color_shade.a;
    if (alpha < 0.01) {
        discard;
    }
    let lit = texel.rgb * in.color_shade.rgb;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_particle_fog_factor(in.dist)));
    return vec4<f32>(final_rgb, alpha);
}
