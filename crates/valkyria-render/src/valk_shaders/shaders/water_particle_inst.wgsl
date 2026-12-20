// Native Valk Next-Gen Vulkan Shaderpack — GPU-Instanced Particle Translucent Pass
// Shares `@group(2)` (`particle_inst_dsl`) directly with `VkFastRenderer` (zero copies).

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

struct ParticleGlobals {
    cam_right_t: vec4<f32>,
    cam_up_pad: vec4<f32>,
};

struct GpuParticleInstance {
    prev_pos_scale0: vec4<f32>,
    pos_scale1: vec4<f32>,
    uv_rect: vec4<f32>,
    color0: vec4<f32>,
    extra: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: ValkUniforms;
@group(1) @binding(0) var main_tex: texture_2d<f32>;
@group(1) @binding(1) var main_samp: sampler;
@group(2) @binding(0) var<uniform> p_globals: ParticleGlobals;
@group(2) @binding(1) var<storage, read> particles: array<GpuParticleInstance>;

struct ParticleInstOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) dist: f32,
};

@vertex
fn vs_particle_inst(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> ParticleInstOut {
    var out: ParticleInstOut;
    let inst = particles[iid];
    let t = clamp(p_globals.cam_right_t.w, 0.0, 1.0);
    let mode = inst.extra.y;

    var sx = -1.0;
    var sy = -1.0;
    if (vid == 1u) {
        sx = 1.0; sy = -1.0;
    } else if (vid == 2u || vid == 4u) {
        sx = 1.0; sy = 1.0;
    } else if (vid == 5u) {
        sx = -1.0; sy = 1.0;
    }

    var uv_rect = inst.uv_rect;
    var wp: vec3<f32>;
    if (mode > 1.5) {
        let frame = u32(((inst.uv_rect.x + t) * 15.0) / max(inst.uv_rect.y, 1.0));
        if (frame > 15u) {
            out.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
            out.uv = vec2<f32>(0.0);
            out.color = vec4<f32>(0.0);
            out.dist = 0.0;
            return out;
        }
        let u0 = f32(frame % 4u) * 0.25;
        let v0 = f32(frame / 4u) * 0.25;
        uv_rect = vec4<f32>(u0, v0, u0 + 0.24975, v0 + 0.24975);
        let c = mix(inst.prev_pos_scale0.xyz, inst.pos_scale1.xyz, t);
        let hs = mix(inst.prev_pos_scale0.w, inst.pos_scale1.w, t);
        wp = c + p_globals.cam_right_t.xyz * (sx * hs) + p_globals.cam_up_pad.xyz * (sy * hs);
    } else if (mode > 0.5) {
        let p = inst.pos_scale1.xyz;
        wp = vec3<f32>(p.x + sx * 0.125, p.y + 0.005, p.z - sy * 0.125);
    } else {
        let c = mix(inst.prev_pos_scale0.xyz, inst.pos_scale1.xyz, t);
        let hs = mix(inst.prev_pos_scale0.w, inst.pos_scale1.w, t);
        wp = c + p_globals.cam_right_t.xyz * (sx * hs) + p_globals.cam_up_pad.xyz * (sy * hs);
    }

    let u_c = select(uv_rect.x, uv_rect.z, sx > 0.0);
    let v_c = select(uv_rect.w, uv_rect.y, sy > 0.0);
    let alpha = mix(inst.color0.a, inst.extra.x, t);

    out.clip_pos = u.view_proj * vec4<f32>(wp, 1.0);
    out.uv = vec2<f32>(u_c, v_c);
    out.color = vec4<f32>(inst.color0.rgb, alpha);
    out.dist = length(wp - u.camera_pos.xyz);
    return out;
}

@fragment
fn fs_particle_inst(in: ParticleInstOut) -> @location(0) vec4<f32> {
    let texel = textureSample(main_tex, main_samp, in.uv);
    let a = texel.a * in.color.a;
    if (a < 0.015) {
        discard;
    }
    let albedo_lin = pow(max(texel.rgb * in.color.rgb, vec3<f32>(0.001)), vec3<f32>(2.2));
    let lit = albedo_lin * (u.sun_color.rgb * 0.52 + u.ambient_color.rgb + vec3<f32>(0.12));
    let fog_f = clamp(smoothstep(u.clip_fog.z * 0.55, u.clip_fog.w * 1.02, in.dist), 0.0, 0.92);
    let out_col = mix(lit, u.fog_color.rgb, fog_f);
    return vec4<f32>(max(out_col, vec3<f32>(0.0)), a);
}
