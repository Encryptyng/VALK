struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>, // xyz = camera world pos, w = default entity sky lightmap V
    fog_params: vec4<f32>, // x = fog_start, y = fog_end, z = sun_brightness, w = default entity block lightmap U
    fog_color: vec4<f32>,  // rgb = dynamic 1.8.9 sky/horizon fog color, w = GL_EXP density (> 0 enables exponential fog)
    grade_r: vec4<f32>,
    grade_g: vec4<f32>,
    grade_b: vec4<f32>,
    render_params: vec4<f32>,
    world_params: vec4<f32>,
};

struct EntityLightUniform {
    // x = block lightmap U (0..1), y = sky lightmap V (0..1),
    // z = packed bitmask float: bit 0 (1.0) = fullbright (bypasses lightmap),
    //     bit 1 (2.0) = no_fog (skips distance/exp fog, e.g. Beacon beam),
    // w = shading mode (0 normal, 1 unshaded, 2 Studio lake, 3 Nightfall scenery)
    params: vec4<f32>,
    // Vanilla GL_INTERPOLATE damage/flash overlay: rgb = overlay color, a = blend weight (0 = none)
    overlay_color: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var entity_tex: texture_2d<f32>;

@group(1) @binding(1)
var entity_sampler: sampler;

@group(2) @binding(0)
var lightmap_tex: texture_2d<f32>;

@group(2) @binding(1)
var lightmap_sampler: sampler;

@group(3) @binding(0)
var<uniform> entity_light: EntityLightUniform;

struct EntityVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) color: vec4<f32>,
};

struct EntityVertexOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) dist: f32,
};

@vertex
fn vs_main(in: EntityVertexIn) -> EntityVertexOut {
    var out: EntityVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    out.normal = in.normal;
    out.color = in.color;
    if (entity_light.params.w > 2.5) {
        // Nightfall stores the light at rest in RGB and its response in the
        // unused normal field. Nearby vertices weight two flame positions,
        // distant vertices blend two independent village light cycles.
        let pulse = entity_light.overlay_color;
        let w = in.color.a;
        let gain = select(pulse.x + w * pulse.y, mix(pulse.z, pulse.w, w - 1.0), w >= 1.0);
        out.color = vec4<f32>(in.color.rgb + in.normal * (gain - 1.0), 1.0);
    }
    out.dist = length(in.pos - camera.camera_pos.xyz);
    return out;
}

/// Exact vanilla 1.8.9 OpenGL 2-light `RenderHelper.enableStandardItemLighting()`:
/// `l0 = normalize(0.2, 1.0, -0.7)`, `l1 = normalize(-0.2, 1.0, 0.7)`,
/// `ambient = 0.4`, `diffuse0 = diffuse1 = 0.6`.
fn mc_entity_shade(normal: vec3<f32>) -> f32 {
    let len_sq = dot(normal, normal);
    if (len_sq < 1e-8) {
        return 1.0;
    }
    let n = normal * inverseSqrt(len_sq);
    let l0 = normalize(vec3<f32>(0.2, 1.0, -0.7));
    let l1 = normalize(vec3<f32>(-0.2, 1.0, 0.7));
    return clamp(0.4 + 0.6 * max(dot(n, l0), 0.0) + 0.6 * max(dot(n, l1), 0.0), 0.0, 1.0);
}

fn compute_fog_factor(dist: f32) -> f32 {
    if (camera.fog_color.w > 0.0) {
        return clamp(1.0 - exp(-camera.fog_color.w * dist), 0.0, 1.0);
    }
    let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
    return clamp((dist - camera.fog_params.x) / fog_span, 0.0, 1.0);
}

fn apply_fog(lit: vec3<f32>, dist: f32) -> vec3<f32> {
    return mix(lit, camera.fog_color.rgb, compute_fog_factor(dist));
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

fn apply_inline_grade_linear(rgb: vec3<f32>) -> vec3<f32> {
    if (camera.render_params.z > 0.0) {
        return max(
            vec3<f32>(dot(rgb, camera.grade_r.xyz), dot(rgb, camera.grade_g.xyz), dot(rgb, camera.grade_b.xyz)),
            vec3<f32>(0.0),
        );
    }
    return rgb;
}

fn entity_light_flags() -> u32 {
    return u32(max(entity_light.params.z, 0.0) + 0.5);
}

fn is_entity_fullbright() -> bool {
    return (entity_light_flags() & 1u) != 0u;
}

fn is_entity_no_fog() -> bool {
    return (entity_light_flags() & 2u) != 0u;
}

fn resolve_entity_lightmap() -> vec3<f32> {
    let has_per_entity = entity_light.params.x > 0.001 || entity_light.params.y > 0.001;
    let fallback_u = select(camera.fog_params.w, 0.5 / 16.0, camera.fog_params.w <= 0.001);
    let fallback_v = select(camera.camera_pos.w, 15.5 / 16.0, camera.camera_pos.w <= 0.001);
    let lm_u = select(fallback_u, entity_light.params.x, has_per_entity);
    let lm_v = select(fallback_v, entity_light.params.y, has_per_entity);
    let sampled = textureSample(lightmap_tex, lightmap_sampler, vec2<f32>(lm_u, lm_v)).rgb;
    return select(sampled, vec3<f32>(1.0), is_entity_fullbright());
}

// The static shore is rendered from a mirrored eye once at scene load.
// RGB stores reflected radiance. Alpha holds independent, tileable wave noise.
fn lake_noise(p: vec2<f32>) -> f32 {
    return textureSampleLevel(entity_tex, entity_sampler, p / vec2<f32>(1024.0, 256.0), 0.0).a - 0.5;
}
fn lake_color(in: EntityVertexOut) -> vec3<f32> {
    let p = in.uv;
    let t = in.normal.z;
    let z = max(camera.camera_pos.z - p.y, 0.1);
    let slope = vec2<f32>(p.x - camera.camera_pos.x, in.normal.x) / z;
    let deep = smoothstep(4.0, 27.0, z);
    let a = lake_noise(p * vec2<f32>(1.23, 4.1) + vec2<f32>(0.31, 0.65) * t);
    let b = lake_noise(p * vec2<f32>(3.2, 10.1) + vec2<f32>(-0.64, 1.23) * t + a * 0.73);
    let c = lake_noise(p * vec2<f32>(7.1, 21.3) - vec2<f32>(0.5, 1.88) * t + vec2<f32>(b,a)) * (1.0-deep);
    let tilt = vec2<f32>(a * 0.038 - b * 0.029 + c * 0.027, a * 0.109 + b * 0.171 + c * 0.143);
    let ray = slope + tilt * (1.0 - 0.86 * deep) * 0.72;
    let coord = clamp(vec2<f32>(0.5 + ray.x * 0.3125, ray.y * 1.25), vec2<f32>(0.003), vec2<f32>(0.997));
    let offset = vec2<f32>(0.0007, 0.004) * (0.4 + deep);
    var reflection = textureSampleLevel(entity_tex, entity_sampler, coord, 0.0).rgb;
    if (in.normal.y < 0.5) {
        reflection = reflection * 0.5
            + textureSampleLevel(entity_tex, entity_sampler, coord + offset, 0.0).rgb * 0.25
            + textureSampleLevel(entity_tex, entity_sampler, coord - offset, 0.0).rgb * 0.25;
    }
    // Warm lamps shimmer in the lake without pulsing the reflected sky.
    reflection *= 1.0 + in.color.z * smoothstep(0.0, 0.32, reflection.r - reflection.b);
    let moon = ray - in.color.xy;
    let glint = exp(-dot(moon, moon) * 1120.0);
    let haze = exp(-dot(moon, moon) * 62.0);
    let fresnel = 0.44 + 0.48 * pow(max(0.0, 1.0 - slope.y), 3.0);
    let surface = vec3<f32>(0.008, 0.041, 0.084) * (1.0 + a * 0.66);
    return surface + reflection * vec3<f32>(0.95, 0.91, 1.14) * fresnel
        + vec3<f32>(0.62, 0.89, 1.0) * (glint * 0.76 + haze * 0.13);
}

@fragment
fn fs_main(in: EntityVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(entity_tex, entity_sampler, in.uv);
    let lm = resolve_entity_lightmap();
    if (entity_light.params.w > 2.5) {
        if (texel.a < 0.1) { discard; }
        let lit = texel.rgb * in.color.rgb;
        return vec4<f32>(apply_inline_grade(apply_fog(lit, in.dist)), 1.0);
    }
    if (entity_light.params.w > 1.5) {
        return vec4<f32>(apply_inline_grade(lake_color(in)), 1.0);
    }
    if (texel.a < 0.1) {
        discard;
    }

    let shade = select(mc_entity_shade(in.normal), 1.0, entity_light.params.w > 0.5);
    let lit_base = texel.rgb * in.color.rgb * shade * lm;
    // Exact vanilla 1.8.9 `RendererLivingEntity.setBrightness`: GL_TEXTURE2 overlay interpolates
    // AFTER lightmap (GL_TEXTURE1) so Creeper white flashes & hurt red flashes stay bright in caves.
    let lit = mix(lit_base, entity_light.overlay_color.rgb, clamp(entity_light.overlay_color.a, 0.0, 1.0));
    let final_rgb = apply_inline_grade(select(apply_fog(lit, in.dist), lit, is_entity_no_fog()));
    return vec4<f32>(final_rgb, 1.0);
}

@fragment
fn fs_translucent(in: EntityVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(entity_tex, entity_sampler, in.uv);
    let lm = resolve_entity_lightmap();
    let alpha = texel.a * in.color.a;
    if (alpha < 0.01) {
        discard;
    }

    let shade = select(mc_entity_shade(in.normal), 1.0, entity_light.params.w > 0.5);
    let lit_base = texel.rgb * in.color.rgb * shade * lm;
    let lit = mix(lit_base, entity_light.overlay_color.rgb, clamp(entity_light.overlay_color.a, 0.0, 1.0));
    let final_rgb = apply_inline_grade(select(apply_fog(lit, in.dist), lit, is_entity_no_fog()));
    return vec4<f32>(final_rgb, alpha);
}

/// Additive entity overlay pass (`GL_ONE, GL_ONE`, `depth_write = false`, NO alpha discard)
/// for glowing Spider/Enderman/EnderDragon eyes and charged Creeper/Wither armor.
/// Vanilla 1.8.9 (`LayerSpiderEyes`, `LayerEndermanEyes`, `LayerCreeperCharge`, `LayerWitherAura`):
/// `shouldCombineTextures() == false`, so hurt/flash `overlay_color` is NEVER applied here
/// (prevents transparent black shell pixels from flashing solid red/white).
@fragment
fn fs_additive(in: EntityVertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(entity_tex, entity_sampler, in.uv);
    let lm = resolve_entity_lightmap();
    let shade = select(mc_entity_shade(in.normal), 1.0, entity_light.params.w > 0.5);
    let lit = texel.rgb * in.color.rgb * shade * lm;
    let fog_factor = select(compute_fog_factor(in.dist), 0.0, is_entity_no_fog());
    return vec4<f32>(apply_inline_grade_linear(lit * (1.0 - fog_factor)), texel.a * in.color.a);
}

/// Pass 3b TESR / entity block-breaking crack overlay (`RenderGlobal.preRenderDamagedBlocks`,
/// `TileEntityChestRenderer` / `TileEntityEnderChestRenderer` / `TileEntitySignRenderer` /
/// `TileEntitySkullRenderer`):
/// - `entity_light.params` = `[uv_scale_u, uv_scale_v, uv_offset_u, uv_offset_v]`
///   matching OpenGL `GlStateManager.scale(su, sv, 1.0); GlStateManager.translate(0.0625, 0.0625, 0.0625)`.
/// - `entity_light.overlay_color` = `[tile.u0, tile.v0, tile.u1, tile.v1]` of `destroy_stage_{0..9}`
///   inside `block_atlas`.
/// - Multiplicative blend (`DstColor, SrcColor`): `0.5` is identity, so distance fog attenuates
///   crack contrast smoothly toward `0.5` matching `terrain.wgsl::fs_crack`.
@fragment
fn fs_crack_entity(in: EntityVertexOut) -> @location(0) vec4<f32> {
    let tiled_uv = fract((in.uv + entity_light.params.zw) * entity_light.params.xy);
    let safe_uv = clamp(tiled_uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let atlas_uv = mix(entity_light.overlay_color.xy, entity_light.overlay_color.zw, safe_uv);
    let texel = textureSampleLevel(entity_tex, entity_sampler, atlas_uv, 0.0);
    if (texel.a < 0.1) {
        discard;
    }
    let fog_factor = compute_fog_factor(in.dist);
    let fogged_rgb = mix(texel.rgb, vec3<f32>(0.5), fog_factor);
    return vec4<f32>(fogged_rgb, texel.a);
}
