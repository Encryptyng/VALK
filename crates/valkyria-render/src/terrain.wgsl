struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>, // xyz = camera world pos, w = entity sky lightmap V
    fog_params: vec4<f32>, // x = fog_start, y = fog_end, z = sun_brightness, w = entity block lightmap U
    fog_color: vec4<f32>,  // rgb = dynamic 1.8.9 sky/horizon fog color, w = GL_EXP density (> 0 enables exponential fog)
    grade_r: vec4<f32>,
    grade_g: vec4<f32>,
    grade_b: vec4<f32>,
    render_params: vec4<f32>,
    world_params: vec4<f32>, // x = world_min_section_y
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

struct TerrainVertexIn {
    // Compact 16-byte GPU terrain vertex:
    //   pos_light.xyz = section/column-local quantized position (`Uint16x4` zero-extended to `u32`)
    //   pos_light.w   = `(block_light_240 & 0xFF) | ((sky_light_240 & 0xFF) << 8)` (lossless 0..=240)
    @location(0) pos_light: vec4<u32>,
    @location(1) uv: vec2<f32>,
    // Terrain: rgb = biome/block tint * directional shade * AO (NO baked noon lightmap);
    //          a   = packed normal (3b) | mc_Entity block class (5b).
    @location(2) color_shade: vec4<f32>,
};

struct CrackVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color_shade: vec4<f32>,
    @location(3) light_uv: vec2<f32>,
};

struct ParticleVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    // Particle: rgb = particle tint * brightness; a = vertex alpha.
    @location(2) color_shade: vec4<f32>,
};

struct TerrainVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    // Packed 6-float interpolator layout (lightmap evaluated once per vertex instead of per pixel!):
    @location(0) uv: vec2<f32>,
    @location(1) color_fog: vec4<f32>,
};

struct ParticleVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color_shade: vec4<f32>,
    @location(2) dist: f32,
};

@vertex
fn vs_main(in: TerrainVertexIn, @builtin(instance_index) inst: u32) -> TerrainVertexOut {
    var out: TerrainVertexOut;
    let dx = i32(inst & 0x7FFu) - 1024;
    let dz = i32((inst >> 11u) & 0x7FFu) - 1024;
    let y_mode = (inst >> 22u) & 0x1Fu;
    let cam_cx = floor(camera.camera_pos.x * 0.0625);
    let cam_cz = floor(camera.camera_pos.z * 0.0625);
    let wx = (cam_cx + f32(dx)) * 16.0 + f32(in.pos_light.x) * (1.0 / 2048.0) - 2.0;
    let wz = (cam_cz + f32(dz)) * 16.0 + f32(in.pos_light.z) * (1.0 / 2048.0) - 2.0;
    let wy = select(
        (f32(y_mode) + camera.world_params.x) * 16.0 + f32(in.pos_light.y) * (1.0 / 2048.0) - 2.0,
        f32(in.pos_light.y) * (1.0 / 128.0) - 68.0,
        y_mode == 31u,
    );
    let world_pos = vec3<f32>(wx, wy, wz);
    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    // Exact lossless 0..=240 lightmap decode directly to texel centers `(L / 16 + 0.5) / 16`,
    // folded into vertex color to eliminate per-pixel lightmap texture fetches across terrain & water.
    let bl = f32(in.pos_light.w & 0xFFu);
    let sl = f32((in.pos_light.w >> 8u) & 0xFFu);
    let light_uv = vec2<f32>(bl, sl) * (1.0 / 256.0) + vec2<f32>(0.03125);
    let dyn_lm = textureSampleLevel(lightmap_tex, lightmap_sampler, light_uv, 0.0).rgb;
    out.uv = in.uv;
    // Linear fog `(dist - fog_start) / fog_span` is affine in `dist`, eliminating a per-fragment
    // subtraction, `max`, and FP32 division across all 3.69M pixels at 1440p!
    let dist = length(world_pos - camera.camera_pos.xyz);
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    let fog_val = select(
        (dist - camera.fog_params.x) / fog_span,
        dist,
        camera.fog_color.w > 0.0,
    );
    out.color_fog = vec4<f32>(in.color_shade.rgb * dyn_lm, fog_val);
    return out;
}

@vertex
fn vs_crack(in: CrackVertexIn) -> TerrainVertexOut {
    var out: TerrainVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    let dist = length(in.pos - camera.camera_pos.xyz);
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    let fog_val = select(
        (dist - camera.fog_params.x) / fog_span,
        dist,
        camera.fog_color.w > 0.0,
    );
    out.color_fog = vec4<f32>(in.color_shade.rgb, fog_val);
    return out;
}

@vertex
fn vs_particle(in: ParticleVertexIn) -> ParticleVertexOut {
    var out: ParticleVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    out.color_shade = in.color_shade;
    out.dist = length(in.pos - camera.camera_pos.xyz);
    return out;
}

fn compute_terrain_fog_factor(fog_val: f32) -> f32 {
    if (camera.fog_color.w > 0.0) {
        return clamp(1.0 - exp(-camera.fog_color.w * fog_val), 0.0, 1.0);
    }
    return clamp(fog_val, 0.0, 1.0);
}

fn compute_particle_fog_factor(dist: f32) -> f32 {
    // Exact vanilla 1.8.9 GL_EXP fog when camera.fog_color.w > 0 (Water 0.1/0.01, Lava 2.0)
    if (camera.fog_color.w > 0.0) {
        return clamp(1.0 - exp(-camera.fog_color.w * dist), 0.0, 1.0);
    }
    // Dynamic 1.8.9 day/night linear distance fog smoothly scaling with render distance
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

fn apply_terrain_fog(lit: vec3<f32>, fog_val: f32) -> vec3<f32> {
    return apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_terrain_fog_factor(fog_val)));
}

/// Solid terrain pass (`RenderLayer::Solid`): NO alpha discard so Fast Leaves render solid opaque.
@fragment
fn fs_solid(in: TerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    let lit = texel.rgb * in.color_fog.rgb;
    let final_rgb = apply_terrain_fog(lit, in.color_fog.w);

    return vec4<f32>(final_rgb, 1.0);
}

/// Branchless linear-fog fast path for `VkFastRenderer` when above water/lava (`fog_color.w == 0`).
@fragment
fn fs_solid_linear(in: TerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    let lit = texel.rgb * in.color_fog.rgb;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.color_fog.w, 0.0, 1.0)));

    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_main(in: TerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    // Exact vanilla 1.8.9 GL_ALPHA_TEST 0.1F cutout threshold (leaves, grass, flowers, vines)
    if (texel.a < 0.1) {
        discard;
    }

    let lit = texel.rgb * in.color_fog.rgb;
    let final_rgb = apply_terrain_fog(lit, in.color_fog.w);

    return vec4<f32>(final_rgb, 1.0);
}

/// Branchless linear-fog cutout fast path for `VkFastRenderer` when above water/lava (`fog_color.w == 0`).
@fragment
fn fs_cutout_linear(in: TerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    if (texel.a < 0.1) {
        discard;
    }

    let lit = texel.rgb * in.color_fog.rgb;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.color_fog.w, 0.0, 1.0)));

    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_translucent(in: TerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    // Exact vanilla 1.8.9 `EntityRenderer.java:1161` `GlStateManager.alphaFunc(GL_GREATER, 0.1F)`
    // before `EnumWorldBlockLayer.TRANSLUCENT` (all vanilla water/ice/slime/stained glass/portal
    // non-zero alpha texels are >= 102/255 = 0.40).
    if (texel.a < 0.1) {
        discard;
    }

    let lit = texel.rgb * in.color_fog.rgb;
    let final_rgb = apply_terrain_fog(lit, in.color_fog.w);

    return vec4<f32>(final_rgb, texel.a);
}

/// Branchless linear-fog translucent fast path for `VkFastRenderer` when above water/lava (`fog_color.w == 0`).
@fragment
fn fs_translucent_linear(in: TerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    if (texel.a < 0.1) {
        discard;
    }

    let lit = texel.rgb * in.color_fog.rgb;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, clamp(in.color_fog.w, 0.0, 1.0)));

    return vec4<f32>(final_rgb, texel.a);
}

@fragment
fn fs_particle(in: ParticleVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    let alpha = texel.a * in.color_shade.a;
    if (alpha < 0.01) {
        discard;
    }

    // Per-particle world lightmap RGB (and fullbright [1, 1, 1] for flame/lava/portal/enchant/fireworks)
    // is baked directly into `ParticleVertex.color_shade.rgb` on the CPU.
    let lit = texel.rgb * in.color_shade.rgb;
    let final_rgb = apply_inline_grade(mix(lit, camera.fog_color.rgb, compute_particle_fog_factor(in.dist)));

    return vec4<f32>(final_rgb, alpha);
}

@fragment
fn fs_crack(in: TerrainVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    if (texel.a < 0.1) {
        discard;
    }
    // Multiplicative vanilla 1.8.9 crack overlay (DstColor, SrcColor): 0.5 is identity, so fog
    // attenuates crack contrast smoothly toward 0.5 at distance.
    let fog_factor = compute_terrain_fog_factor(in.color_fog.w);
    let fogged_rgb = mix(texel.rgb, vec3<f32>(0.5), fog_factor);
    return vec4<f32>(fogged_rgb, texel.a);
}
