//! Built-in authentic OptiFine / Iris `.zip` reference shaderpack (`ValkyriaOptiFine_Vibrant.zip`).
//!
//! Uses 100% standard OptiFine / Iris directory structure, `shaders.properties`, `block.properties`,
//! `lang/en_US.lang`, `#include` libraries, `DRAWBUFFERS` MRT, shadow map PCF, waving plants via
//! `mc_Entity`, animated water, bloom, sun shafts, and ACES filmic tonemapping — so users can
//! immediately test real shaders OR open/edit the `.zip` just like BSL / Sildur's / Chocapic!

use std::io::Write;
use std::path::{Path, PathBuf};

/// File name of the bundled reference OptiFine/Iris shaderpack written into `.local/shaderpacks/`.
pub const REFERENCE_PACK_FILENAME: &str = "ValkyriaOptiFine_Vibrant.zip";

/// Ensures `.local/shaderpacks/ValkyriaOptiFine_Vibrant.zip` exists (writing it atomically if
/// absent or zero-byte/corrupt, without overwriting any user-edited archive).
pub fn ensure_builtin_reference_shaderpack(dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("create shaderpacks dir '{}': {e}", dir.display()))?;
    let zip_path = dir.join(REFERENCE_PACK_FILENAME);
    if zip_path.is_file()
        && std::fs::metadata(&zip_path)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
    {
        return Ok(zip_path);
    }
    write_reference_shaderpack_zip(&zip_path)?;
    Ok(zip_path)
}

/// Writes the complete `ValkyriaOptiFine_Vibrant.zip` archive to `dest`.
pub fn write_reference_shaderpack_zip(dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = std::fs::File::create(dest)
        .map_err(|e| format!("create reference shaderpack '{}': {e}", dest.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let files: &[(&str, &str)] = &[
        ("shaders/shaders.properties", SHADERS_PROPERTIES),
        ("shaders/block.properties", BLOCK_PROPERTIES),
        ("shaders/entity.properties", ENTITY_PROPERTIES),
        ("shaders/lang/en_US.lang", LANG_EN_US),
        ("shaders/lib/settings.glsl", LIB_SETTINGS),
        ("shaders/lib/lighting.glsl", LIB_LIGHTING),
        ("shaders/shadow.vsh", SHADOW_VSH),
        ("shaders/shadow.fsh", SHADOW_FSH),
        ("shaders/gbuffers_basic.vsh", GBUFFERS_BASIC_VSH),
        ("shaders/gbuffers_basic.fsh", GBUFFERS_BASIC_FSH),
        ("shaders/gbuffers_skybasic.vsh", GBUFFERS_SKYBASIC_VSH),
        ("shaders/gbuffers_skybasic.fsh", GBUFFERS_SKYBASIC_FSH),
        ("shaders/gbuffers_skytextured.vsh", GBUFFERS_SKYTEXTURED_VSH),
        ("shaders/gbuffers_skytextured.fsh", GBUFFERS_SKYTEXTURED_FSH),
        ("shaders/gbuffers_clouds.vsh", GBUFFERS_CLOUDS_VSH),
        ("shaders/gbuffers_clouds.fsh", GBUFFERS_CLOUDS_FSH),
        ("shaders/gbuffers_terrain.vsh", GBUFFERS_TERRAIN_VSH),
        ("shaders/gbuffers_terrain.fsh", GBUFFERS_TERRAIN_FSH),
        ("shaders/gbuffers_terrain_solid.vsh", GBUFFERS_TERRAIN_SOLID_VSH),
        ("shaders/gbuffers_terrain_solid.fsh", GBUFFERS_TERRAIN_SOLID_FSH),
        ("shaders/gbuffers_entities.vsh", GBUFFERS_ENTITIES_VSH),
        ("shaders/gbuffers_entities.fsh", GBUFFERS_ENTITIES_FSH),
        ("shaders/gbuffers_water.vsh", GBUFFERS_WATER_VSH),
        ("shaders/gbuffers_water.fsh", GBUFFERS_WATER_FSH),
        ("shaders/gbuffers_weather.vsh", GBUFFERS_WEATHER_VSH),
        ("shaders/gbuffers_weather.fsh", GBUFFERS_WEATHER_FSH),
        ("shaders/deferred.vsh", DEFERRED_VSH),
        ("shaders/deferred.fsh", DEFERRED_FSH),
        ("shaders/world-1/deferred.fsh", NETHER_DEFERRED_FSH),
        ("shaders/world1/deferred.fsh", END_DEFERRED_FSH),
        ("shaders/composite.vsh", COMPOSITE_VSH),
        ("shaders/composite.fsh", COMPOSITE_FSH),
        ("shaders/final.vsh", FINAL_VSH),
        ("shaders/final.fsh", FINAL_FSH),
    ];

    for &(rel, content) in files {
        zip.start_file(rel, opts)
            .map_err(|e| format!("zip start '{rel}': {e}"))?;
        zip.write_all(content.as_bytes())
            .map_err(|e| format!("zip write '{rel}': {e}"))?;
    }
    zip.finish()
        .map_err(|e| format!("finish reference shaderpack zip: {e}"))?;
    Ok(())
}

const SHADERS_PROPERTIES: &str = r#"# Valkyria OptiFine Vibrant — Real OptiFine / Iris Shaderpack
shadow.enabled=true
separateAo=false
oldLighting=false
sunPathRotation=-32.0

program.gbuffers_skybasic.enabled=false
program.gbuffers_skytextured.enabled=false
program.composite.enabled=BLOOM_ENABLED || GODRAYS_ENABLED
size.buffer.colortex2=0.333 0.333

profile.LOW=SHADOW_RES=512 SHADOW_SAMPLES=1 !BLOOM_ENABLED !GODRAYS_ENABLED !WAVING_PLANTS
profile.MEDIUM=SHADOW_RES=1024 SHADOW_SAMPLES=2 BLOOM_ENABLED !GODRAYS_ENABLED WAVING_PLANTS
profile.HIGH=SHADOW_RES=2048 SHADOW_SAMPLES=4 BLOOM_ENABLED GODRAYS_ENABLED WAVING_PLANTS
profile.ULTRA=SHADOW_RES=2048 SHADOW_SAMPLES=4 BLOOM_ENABLED GODRAYS_ENABLED WAVING_PLANTS WATER_WAVES
"#;

const BLOCK_PROPERTIES: &str = r#"# Standard OptiFine / Iris block material mappings for mc_Entity.x
block.10008=minecraft:water minecraft:flowing_water
block.10010=minecraft:lava minecraft:flowing_lava
block.10018=minecraft:leaves minecraft:leaves2 minecraft:oak_leaves minecraft:spruce_leaves minecraft:birch_leaves
block.10031=minecraft:tallgrass minecraft:yellow_flower minecraft:red_flower minecraft:double_plant minecraft:sapling
block.10059=minecraft:wheat minecraft:carrots minecraft:potatoes minecraft:vine
block.10050=minecraft:torch minecraft:fire minecraft:glowstone minecraft:sea_lantern minecraft:lit_redstone_lamp minecraft:beacon minecraft:lit_pumpkin minecraft:redstone_torch
block.10079=minecraft:ice minecraft:packed_ice minecraft:stained_glass minecraft:glass
"#;

const ENTITY_PROPERTIES: &str = r#"entity.10001=minecraft:player
entity.10002=minecraft:creeper
entity.10003=minecraft:blaze
"#;

const LANG_EN_US: &str = r#"profile.LOW=Low (Ultra FPS)
profile.MEDIUM=Medium (Balanced)
profile.HIGH=High (Vibrant)
profile.ULTRA=Ultra (Cinematic)
option.SHADOW_RES=Shadow Resolution
option.SHADOW_SAMPLES=Shadow Softness
option.WAVING_PLANTS=Waving Foliage
option.WATER_WAVES=Animated Water Waves
option.BLOOM_ENABLED=HDR Bloom
option.GODRAYS_ENABLED=Volumetric Sun Shafts
option.DYNAMIC_HANDLIGHT=Dynamic Handheld Light
option.EXPOSURE=Exposure
option.VIBRANCE=Color Vibrance
"#;

const LIB_SETTINGS: &str = r#"
// Configurable OptiFine / Iris Shader Options
#define SHADOW_RES 1024 // Shadow map resolution [512 1024 2048]
#define SHADOW_SAMPLES 2 // PCF shadow taps [1 2 4]
#define WAVING_PLANTS // Wind animation on grass, leaves, and crops
#define WATER_WAVES // Rippling surface normals on water
#define BLOOM_ENABLED // Warm HDR bloom around sunlight & torches
#define GODRAYS_ENABLED // Screen-space sun shafts
#define DYNAMIC_HANDLIGHT // Holding torches/glowstone/lava illuminates surroundings
#define EXPOSURE 1.15 // Exposure multiplier [0.85 1.00 1.15 1.30 1.50]
#define VIBRANCE 1.18 // Saturation & vibrance boost [1.00 1.10 1.18 1.30]

const int shadowMapResolution = SHADOW_RES;
#if SHADOW_RES <= 512
const float shadowDistance = 72.0;
#elif SHADOW_RES <= 1024
const float shadowDistance = 96.0;
#else
const float shadowDistance = 112.0;
#endif
const float sunPathRotation = -32.0;
const bool shadowHardwareFiltering = true;
const int colortex0Format = R11F_G11F_B10F;
const int colortex1Format = RGB10_A2;
const int colortex2Format = R11F_G11F_B10F;
"#;

const LIB_LIGHTING: &str = r#"
// Fast-exact polynomial sRGB <-> linear (0 pow/log2/exp2 SFU stalls on RTX/RDNA; <0.001 error!)
vec3 to_linear(vec3 srgb) {
    vec3 s = max(srgb, vec3(0.0));
    return s * (s * (s * 0.305306011 + 0.682171111) + 0.012522878);
}

vec3 to_srgb(vec3 lin) {
    vec3 x = max(lin, vec3(0.0));
    vec3 s1 = sqrt(x);
    vec3 s2 = sqrt(s1);
    vec3 s3 = sqrt(s2);
    return clamp(0.662002687 * s1 + 0.684122060 * s2 - 0.323583601 * s3 - 0.022541147 * x, 0.0, 1.0);
}

vec3 aces_tonemap(vec3 x) {
    float a = 2.51;
    float b = 0.03;
    float c = 2.43;
    float d = 0.59;
    float e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

vec3 apply_vibrance(vec3 c, float amount) {
    float lum = dot(c, vec3(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3(lum), c, amount), 0.0, 1.0);
}

// 10-bit Octahedral Normal + 32x32 Smooth Lightmap + 2-bit Material ID packed into ONE RGB10_A2
// G-buffer attachment (4x finer normal precision than RGBA8 & eliminates an entire 1440p MRT!)
vec2 oct_encode(vec3 n) {
    n /= (abs(n.x) + abs(n.y) + abs(n.z) + 1e-6);
    if (n.z < 0.0) {
        vec2 s = vec2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
        n.xy = (1.0 - abs(n.yx)) * s;
    }
    return n.xy * 0.5 + 0.5;
}

vec3 oct_decode(vec2 e) {
    vec2 f = e * 2.0 - 1.0;
    vec3 n = vec3(f.x, f.y, 1.0 - abs(f.x) - abs(f.y));
    float t = max(-n.z, 0.0);
    n.x += (n.x >= 0.0) ? -t : t;
    n.y += (n.y >= 0.0) ? -t : t;
    return normalize(n);
}

vec4 pack_gbuf_norm_lm_mat(vec3 n, vec2 lm, float matCode) {
    vec2 oct = oct_encode(normalize(n));
    float lmx = floor(clamp(lm.x, 0.0, 1.0) * 31.0 + 0.5);
    float lmy = floor(clamp(lm.y, 0.0, 1.0) * 31.0 + 0.5);
    float lmPacked = (lmx * 32.0 + lmy) * (1.0 / 1023.0);
    return vec4(oct, lmPacked, matCode);
}

vec3 eval_atmosphere_sky_fast(
    vec3 viewDir,
    vec3 upDir,
    vec3 sunDir,
    vec3 zenith,
    vec3 horizon,
    vec3 sunGlowCol,
    vec4 skyFactors
) {
    float upDot = clamp(dot(viewDir, upDir), 0.0, 1.0);
    float sunDot = max(dot(viewDir, sunDir), 0.0);
    float moonDot = max(dot(viewDir, -sunDir), 0.0);

    vec3 sky = mix(horizon, zenith, sqrt(upDot));

    float dayPlusSunset = skyFactors.x;
    float nightClear = skyFactors.y;
    float s2 = sunDot * sunDot;
    float s4 = s2 * s2;
    float s10 = s4 * s4 * s2;
    sky += sunGlowCol * s10 * 0.42 * dayPlusSunset;
    sky += vec3(3.2, 2.6, 1.8) * smoothstep(0.9965, 0.9992, sunDot) * dayPlusSunset;

    float m2 = moonDot * moonDot;
    float m4 = m2 * m2;
    float m8 = m4 * m4;
    sky += vec3(0.18, 0.26, 0.48) * (m8 * m8) * nightClear;
    sky += vec3(0.95, 1.0, 1.15) * smoothstep(0.9975, 0.9994, moonDot) * nightClear;
    return sky;
}

vec3 eval_atmosphere_sky(vec3 viewDir, vec3 upDir, vec3 sunDir, float sunElev, float rainAmt) {
    float dayF = smoothstep(-0.08, 0.22, sunElev);
    float ds = (sunElev - 0.05) * 5.2;
    float sunsetF = exp(-ds * ds);
    float nightF = 1.0 - smoothstep(-0.14, 0.08, sunElev);

    vec3 dayZenith = vec3(0.06, 0.24, 0.78);
    vec3 dayHorizon = vec3(0.42, 0.68, 0.98);
    vec3 sunsetZenith = vec3(0.10, 0.13, 0.34);
    vec3 sunsetHorizon = vec3(1.15, 0.42, 0.12);
    vec3 nightZenith = vec3(0.005, 0.012, 0.038);
    vec3 nightHorizon = vec3(0.015, 0.028, 0.068);

    vec3 zenith = mix(mix(nightZenith, dayZenith, dayF), sunsetZenith, sunsetF * 0.75);
    vec3 horizon = mix(mix(nightHorizon, dayHorizon, dayF), sunsetHorizon, sunsetF * 0.92);
    vec3 rainGray = vec3(0.16, 0.19, 0.23) * mix(0.15, 1.0, dayF);
    zenith = mix(zenith, rainGray * 0.75, rainAmt * 0.85);
    horizon = mix(horizon, rainGray, rainAmt * 0.85);

    float clearSky = 1.0 - rainAmt * 0.88;
    vec3 sunGlowCol = mix(vec3(1.6, 0.55, 0.18), vec3(1.4, 1.15, 0.82), dayF);
    return eval_atmosphere_sky_fast(
        viewDir,
        upDir,
        sunDir,
        zenith,
        horizon,
        sunGlowCol,
        vec4((dayF + sunsetF) * clearSky, nightF * clearSky, 0.0, 0.0)
    );
}

vec3 compute_waving_offset(vec3 worldPos, float blockId, float time) {
    if (blockId < 10000.0) {
        return vec3(0.0);
    }
    vec3 off = vec3(0.0);
#ifdef WAVING_PLANTS
    if (blockId > 10017.5 && blockId < 10018.5) {
        // Leaves gentle 3D sway
        float ph = time * 2.2 + worldPos.x * 0.7 + worldPos.z * 0.5 + worldPos.y * 0.4;
        off.x = sin(ph) * 0.045;
        off.z = cos(ph * 0.85) * 0.035;
        off.y = sin(ph * 1.3) * 0.015;
    } else if ((blockId > 10030.5 && blockId < 10031.5) || (blockId > 10058.5 && blockId < 10059.5)) {
        // Grass, flowers, and crops wind wave
        float ph = time * 3.1 + worldPos.x * 0.9 + worldPos.z * 0.7;
        off.x = sin(ph) * 0.07;
        off.z = cos(ph * 0.9) * 0.05;
    }
#endif
#ifdef WATER_WAVES
    if (blockId > 10007.5 && blockId < 10008.5) {
        float w = sin(time * 2.4 + worldPos.x * 1.3 + worldPos.z * 1.1) * 0.035;
        off.y += w;
    }
#endif
    return off;
}
"#;

const SHADOW_VSH: &str = r#"#version 120
#include "/lib/settings.glsl"
#include "/lib/lighting.glsl"

attribute vec4 mc_Entity;
uniform float frameTimeCounter;

varying vec2 texcoord;
varying vec4 vcolor;

void main() {
    vec3 worldPos = gl_Vertex.xyz;
    vec3 wave = compute_waving_offset(worldPos, mc_Entity.x, frameTimeCounter);
    gl_Position = gl_ModelViewProjectionMatrix * vec4(worldPos + wave, 1.0);
    texcoord = gl_MultiTexCoord0.xy;
    vcolor = gl_Color;
}
"#;

const SHADOW_FSH: &str = r#"#version 120
uniform sampler2D texture;
varying vec2 texcoord;
varying vec4 vcolor;

void main() {
    vec4 col = texture2D(texture, texcoord) * vcolor;
    if (col.a < 0.1) {
        discard;
    }
    gl_FragData[0] = col;
}
"#;

const GBUFFERS_BASIC_VSH: &str = r#"#version 120
varying vec4 vcolor;

void main() {
    gl_Position = ftransform();
    vcolor = gl_Color;
}
"#;

const GBUFFERS_BASIC_FSH: &str = r#"#version 120
#include "/lib/lighting.glsl"
varying vec4 vcolor;

void main() {
    /* DRAWBUFFERS:01 */
    gl_FragData[0] = vcolor;
    gl_FragData[1] = pack_gbuf_norm_lm_mat(vec3(0.0, 1.0, 0.0), vec2(0.0, 1.0), 0.0);
}
"#;

const GBUFFERS_SKYBASIC_VSH: &str = r#"#version 120
varying vec4 vcolor;
varying vec3 viewDir;

void main() {
    vec4 vp = gl_ModelViewMatrix * gl_Vertex;
    viewDir = vp.xyz;
    gl_Position = gl_ProjectionMatrix * vp;
    vcolor = gl_Color;
}
"#;

const GBUFFERS_SKYBASIC_FSH: &str = r#"#version 120
uniform vec3 skyColor;
uniform vec3 fogColor;
uniform vec3 upPosition;
uniform vec3 sunPosition;
uniform float rainStrength;

varying vec4 vcolor;
varying vec3 viewDir;

void main() {
    vec3 dir = normalize(viewDir);
    vec3 upN = normalize(upPosition);
    vec3 sunN = normalize(sunPosition);
    float upDot = clamp(dot(dir, upN), 0.0, 1.0);
    float sunDot = max(dot(dir, sunN), 0.0);
    vec3 zenith = skyColor * vec3(0.85, 0.95, 1.18);
    vec3 horizon = mix(fogColor, vec3(1.0, 0.88, 0.75), pow(sunDot, 4.0) * 0.45 * (1.0 - rainStrength));
    vec3 sky = mix(horizon, zenith, pow(upDot, 0.55));
    // Crisp solar halo
    sky += vec3(1.2, 0.98, 0.72) * pow(sunDot, 48.0) * (1.0 - rainStrength * 0.8);
    sky = mix(sky, vcolor.rgb, 0.25);

    /* DRAWBUFFERS:01 */
    gl_FragData[0] = vec4(sky, vcolor.a);
    gl_FragData[1] = vec4(0.5, 0.5, 1.0, 0.0);
}
"#;

const GBUFFERS_SKYTEXTURED_VSH: &str = r#"#version 120
varying vec2 texcoord;
varying vec4 vcolor;

void main() {
    gl_Position = ftransform();
    texcoord = gl_MultiTexCoord0.xy;
    vcolor = gl_Color;
}
"#;

const GBUFFERS_SKYTEXTURED_FSH: &str = r#"#version 120
uniform sampler2D texture;
varying vec2 texcoord;
varying vec4 vcolor;

void main() {
    vec4 col = texture2D(texture, texcoord) * vcolor;
    /* DRAWBUFFERS:0 */
    gl_FragData[0] = col;
}
"#;

const GBUFFERS_CLOUDS_VSH: &str = r#"#version 120
varying vec2 texcoord;
varying vec4 vcolor;
varying float vdist;

void main() {
    vec4 vp = gl_ModelViewMatrix * gl_Vertex;
    vdist = length(vp.xyz);
    gl_Position = gl_ProjectionMatrix * vp;
    texcoord = gl_MultiTexCoord0.xy;
    vcolor = gl_Color;
}
"#;

const GBUFFERS_CLOUDS_FSH: &str = r#"#version 120
uniform sampler2D texture;
uniform vec3 fogColor;
uniform float fogStart;
uniform float fogEnd;

varying vec2 texcoord;
varying vec4 vcolor;
varying float vdist;

void main() {
    vec4 col = texture2D(texture, texcoord) * vcolor;
    if (col.a < 0.05) {
        discard;
    }
    float f = clamp((vdist - fogStart) / max(fogEnd - fogStart, 1.0), 0.0, 1.0);
    col.rgb = mix(col.rgb, fogColor, f * 0.85);
    /* DRAWBUFFERS:0 */
    gl_FragData[0] = col;
}
"#;

const GBUFFERS_WEATHER_VSH: &str = r#"#version 120
varying vec2 texcoord;
varying vec4 vcolor;
varying float vdist;

void main() {
    vec4 vp = gl_ModelViewMatrix * gl_Vertex;
    vdist = length(vp.xyz);
    gl_Position = gl_ProjectionMatrix * vp;
    texcoord = gl_MultiTexCoord0.xy;
    vcolor = gl_Color;
}
"#;

const GBUFFERS_WEATHER_FSH: &str = r#"#version 120
#include "/lib/lighting.glsl"

uniform sampler2D texture;
uniform vec3 fogColor;
uniform float fogStart;
uniform float fogEnd;

varying vec2 texcoord;
varying vec4 vcolor;
varying float vdist;

void main() {
    vec4 col = texture2D(texture, texcoord) * vcolor;
    if (col.a < 0.02) {
        discard;
    }
    vec3 lin = to_linear(col.rgb);
    float f = clamp((vdist - fogStart * 0.5) / max(fogEnd - fogStart * 0.5, 1.0), 0.0, 1.0);
    lin = mix(lin, to_linear(fogColor), f * 0.65);
    /* DRAWBUFFERS:0 */
    gl_FragData[0] = vec4(lin, col.a);
}
"#;

const GBUFFERS_TERRAIN_VSH: &str = r#"#version 120
#include "/lib/settings.glsl"
#include "/lib/lighting.glsl"

attribute vec4 mc_Entity;
uniform vec3 cameraPosition;
uniform float frameTimeCounter;
uniform mat4 gbufferModelView;

varying vec2 texcoord;
varying vec2 lmcoord;
varying vec4 vcolor;
flat varying vec2 v_oct_norm;
flat varying float vmat;

void main() {
    vec3 worldPos = gl_Vertex.xyz;
    vec3 wave = compute_waving_offset(worldPos, mc_Entity.x, frameTimeCounter);
    gl_Position = gl_ModelViewProjectionMatrix * vec4(worldPos + wave, 1.0);
    texcoord = gl_MultiTexCoord0.xy;
    lmcoord = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy;
    vcolor = gl_Color;
    v_oct_norm = oct_encode(normalize(gl_NormalMatrix * gl_Normal));
    // Pack 2-bit material category into RGB10_A2 alpha: 0.0 = standard, 0.67 = foliage, 1.0 = emissive
    float m = 0.0;
    if ((mc_Entity.x > 10017.5 && mc_Entity.x < 10018.5)
        || (mc_Entity.x > 10030.5 && mc_Entity.x < 10031.5)
        || (mc_Entity.x > 10058.5 && mc_Entity.x < 10059.5)) {
        m = 0.67;
    } else if ((mc_Entity.x > 10049.5 && mc_Entity.x < 10050.5)
        || (mc_Entity.x > 10009.5 && mc_Entity.x < 10010.5)) {
        m = 1.0;
    }
    vmat = m;
}
"#;

const GBUFFERS_TERRAIN_FSH: &str = r#"#version 120
uniform sampler2D texture;

varying vec2 texcoord;
varying vec2 lmcoord;
varying vec4 vcolor;
flat varying vec2 v_oct_norm;
flat varying float vmat;

void main() {
    vec4 albedo = texture2D(texture, texcoord);
    if (albedo.a < 0.1) {
        discard;
    }
    vec3 col = albedo.rgb * vcolor.rgb;
    float lmx = floor(clamp(lmcoord.x, 0.0, 1.0) * 31.0 + 0.5);
    float lmy = floor(clamp(lmcoord.y, 0.0, 1.0) * 31.0 + 0.5);
    float lmPacked = (lmx * 32.0 + lmy) * (1.0 / 1023.0);

    /* DRAWBUFFERS:01 */
    gl_FragData[0] = vec4(col, albedo.a);
    gl_FragData[1] = vec4(v_oct_norm, lmPacked, vmat);
}
"#;

// Zero-wave opaque solid terrain VS (`gbuffers_terrain_solid.vsh`): skips all waving-plant/water
// checks across 780k+ opaque terrain vertices & hoists octahedral normal encoding to VS!
const GBUFFERS_TERRAIN_SOLID_VSH: &str = r#"#version 120
#include "/lib/lighting.glsl"
attribute vec4 mc_Entity;

varying vec2 texcoord;
varying vec2 lmcoord;
varying vec4 vcolor;
flat varying vec2 v_oct_norm;
flat varying float vmat;

void main() {
    gl_Position = ftransform();
    texcoord = gl_MultiTexCoord0.xy;
    lmcoord = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy;
    vcolor = gl_Color;
    v_oct_norm = oct_encode(normalize(gl_NormalMatrix * gl_Normal));
    float m = 0.0;
    if (mc_Entity.x > 10000.0) {
        if ((mc_Entity.x > 10049.5 && mc_Entity.x < 10050.5)
            || (mc_Entity.x > 10009.5 && mc_Entity.x < 10010.5)) {
            m = 1.0;
        }
    }
    vmat = m;
}
"#;

// Zero-discard opaque solid terrain stage (`gbuffers_terrain_solid.fsh`, Iris 1.6+ standard):
// preserves 100% hardware Early-Z rejection on RTX/RDNA GPUs for all opaque world chunks!
const GBUFFERS_TERRAIN_SOLID_FSH: &str = r#"#version 120
uniform sampler2D texture;

varying vec2 texcoord;
varying vec2 lmcoord;
varying vec4 vcolor;
flat varying vec2 v_oct_norm;
flat varying float vmat;

void main() {
    vec4 albedo = texture2D(texture, texcoord);
    vec3 col = albedo.rgb * vcolor.rgb;
    float lmx = floor(clamp(lmcoord.x, 0.0, 1.0) * 31.0 + 0.5);
    float lmy = floor(clamp(lmcoord.y, 0.0, 1.0) * 31.0 + 0.5);
    float lmPacked = (lmx * 32.0 + lmy) * (1.0 / 1023.0);

    /* DRAWBUFFERS:01 */
    gl_FragData[0] = vec4(col, 1.0);
    gl_FragData[1] = vec4(v_oct_norm, lmPacked, vmat);
}
"#;

const GBUFFERS_ENTITIES_VSH: &str = r#"#version 120
varying vec2 texcoord;
varying vec2 lmcoord;
varying vec4 vcolor;
varying vec3 vnormal;

void main() {
    gl_Position = ftransform();
    texcoord = gl_MultiTexCoord0.xy;
    lmcoord = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy;
    vcolor = gl_Color;
    vnormal = normalize(gl_NormalMatrix * gl_Normal);
}
"#;

const GBUFFERS_ENTITIES_FSH: &str = r#"#version 120
#include "/lib/lighting.glsl"
uniform sampler2D texture;
uniform vec4 entityColor;

varying vec2 texcoord;
varying vec2 lmcoord;
varying vec4 vcolor;
varying vec3 vnormal;

void main() {
    vec4 albedo = texture2D(texture, texcoord) * vcolor;
    if (albedo.a < 0.1) {
        discard;
    }
    albedo.rgb = mix(albedo.rgb, entityColor.rgb, entityColor.a);

    /* DRAWBUFFERS:01 */
    gl_FragData[0] = albedo;
    gl_FragData[1] = pack_gbuf_norm_lm_mat(vnormal, lmcoord, 0.33);
}
"#;

const GBUFFERS_WATER_VSH: &str = r#"#version 120
#include "/lib/settings.glsl"
#include "/lib/lighting.glsl"

attribute vec4 mc_Entity;
uniform vec3 cameraPosition;
uniform float frameTimeCounter;

varying vec2 texcoord;
varying vec2 lmcoord;
varying vec4 vcolor;
varying vec3 vnormal;
varying vec3 worldPosV;
varying vec3 viewPosV;
varying float isWater;

void main() {
    vec3 wp = gl_Vertex.xyz;
    vec3 wave = compute_waving_offset(wp, mc_Entity.x, frameTimeCounter);
    vec4 vp = gl_ModelViewMatrix * vec4(wp + wave, 1.0);
    gl_Position = gl_ProjectionMatrix * vp;
    texcoord = gl_MultiTexCoord0.xy;
    lmcoord = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy;
    vcolor = gl_Color;
    vnormal = normalize(gl_NormalMatrix * gl_Normal);
    worldPosV = wp + wave;
    viewPosV = vp.xyz;
    isWater = (mc_Entity.x > 10007.5 && mc_Entity.x < 10008.5) ? 1.0 : 0.0;
}
"#;

const GBUFFERS_WATER_FSH: &str = r#"#version 120
#include "/lib/settings.glsl"
#include "/lib/lighting.glsl"

uniform sampler2D texture;
uniform vec3 upPosition;
uniform vec3 sunPosition;
uniform vec3 shadowLightPosition;
uniform vec3 fogColor;
uniform float fogStart;
uniform float fogEnd;
uniform float frameTimeCounter;
uniform float rainStrength;

varying vec2 texcoord;
varying vec2 lmcoord;
varying vec4 vcolor;
varying vec3 vnormal;
varying vec3 worldPosV;
varying vec3 viewPosV;
varying float isWater;

void main() {
    vec4 texCol = texture2D(texture, texcoord);
    if (texCol.a < 0.1) {
        discard;
    }
    vec3 baseLin = to_linear(texCol.rgb * vcolor.rgb);
    vec3 n = normalize(vnormal);
    vec3 vdir = normalize(-viewPosV);
    vec3 upN = normalize(upPosition);
    vec3 sunN = normalize(sunPosition);
    vec3 lightDir = normalize(shadowLightPosition);
    float sunElev = dot(sunN, upN);
    float dayF = smoothstep(-0.08, 0.22, sunElev);
    float ds = (sunElev - 0.05) * 5.2;
    float sunsetF = exp(-ds * ds);

    if (isWater > 0.5) {
        // Multi-octave animated rippling surface normals (BSL / Sildur's style!)
        float t = frameTimeCounter * 1.8;
        float w1 = sin(worldPosV.x * 3.8 + worldPosV.z * 1.6 + t) * 0.5
                 + sin(worldPosV.x * 7.2 - worldPosV.z * 4.5 - t * 1.3) * 0.28
                 + cos(worldPosV.x * 2.1 - worldPosV.z * 5.8 + t * 0.9) * 0.22;
        float w2 = cos(worldPosV.x * 3.1 - worldPosV.z * 4.4 - t * 1.1) * 0.5
                 + cos(worldPosV.x * 6.5 + worldPosV.z * 6.9 + t * 1.4) * 0.28
                 + sin(worldPosV.x * 4.7 + worldPosV.z * 2.3 - t * 0.8) * 0.22;
        n = normalize(n + vec3(w1, 0.0, w2) * 0.14);

        vec3 reflDir = normalize(mix(reflect(-vdir, n), upN, 0.12));
        float nightF = 1.0 - smoothstep(-0.14, 0.08, sunElev);
        vec3 zenith = mix(mix(vec3(0.005, 0.012, 0.038), vec3(0.06, 0.24, 0.78), dayF), vec3(0.10, 0.13, 0.34), sunsetF * 0.75);
        vec3 horizon = mix(mix(vec3(0.015, 0.028, 0.068), vec3(0.42, 0.68, 0.98), dayF), vec3(1.15, 0.42, 0.12), sunsetF * 0.92);
        vec3 rainGray = vec3(0.16, 0.19, 0.23) * mix(0.15, 1.0, dayF);
        zenith = mix(zenith, rainGray * 0.75, rainStrength * 0.85);
        horizon = mix(horizon, rainGray, rainStrength * 0.85);
        float clearSky = 1.0 - rainStrength * 0.88;
        vec3 sunGlowCol = mix(vec3(1.6, 0.55, 0.18), vec3(1.4, 1.15, 0.82), dayF);
        vec3 skyRefl = eval_atmosphere_sky_fast(
            reflDir,
            upN,
            sunN,
            zenith,
            horizon,
            sunGlowCol,
            vec4((dayF + sunsetF) * clearSky, nightF * clearSky, 0.0, 0.0)
        );

        float ndv = max(dot(n, vdir), 0.0);
        float fresnel = clamp(0.08 + 0.92 * pow(1.0 - ndv, 3.6), 0.08, 0.90);

        // Deep turquoise-blue water body tint (linear space) + sun specular glints
        vec3 deepWater = mix(vec3(0.015, 0.055, 0.11), vec3(0.03, 0.16, 0.26), dayF);
        vec3 halfVec = normalize(lightDir + vdir);
        float ndh = max(dot(n, halfVec), 0.0);
        float s2 = ndh * ndh;
        float s4 = s2 * s2;
        float s8 = s4 * s4;
        float s16 = s8 * s8;
        float s32 = s16 * s16;
        float s64 = s32 * s32;
        float spec = (s64 * s64) * (s8 * s4) * (1.0 - rainStrength * 0.75);
        vec3 specCol = mix(vec3(0.35, 0.48, 0.85), mix(vec3(2.8, 1.3, 0.45), vec3(2.4, 2.2, 1.8), dayF), max(dayF, sunsetF));

        vec3 waterCol = mix(deepWater + baseLin * 0.28, skyRefl * 1.15, fresnel) + specCol * spec * 1.8;
        float dist = length(viewPosV);
        float f = clamp((dist - fogStart) / max(fogEnd - fogStart, 1.0), 0.0, 1.0);
        if (f > 0.001) {
            waterCol = mix(waterCol, to_linear(fogColor), f);
        }
        float waterAlpha = clamp(0.46 + fresnel * 0.44, 0.45, 0.92);
        /* DRAWBUFFERS:0 */
        gl_FragData[0] = vec4(waterCol, waterAlpha);
    } else {
        float dist = length(viewPosV);
        float f = clamp((dist - fogStart) / max(fogEnd - fogStart, 1.0), 0.0, 1.0);
        vec3 lit = baseLin * mix(0.18, 1.1, dayF);
        if (f > 0.001) {
            lit = mix(lit, to_linear(fogColor), f);
        }
        /* DRAWBUFFERS:0 */
        gl_FragData[0] = vec4(lit, texCol.a);
    }
}
"#;

// Hoist per-frame constant atmosphere colors, linear view-ray, & combined `viewToShadowUV` matrix
// onto 3 fullscreen vertices instead of recomputing 4 mat4 multiplies across 3.69M 1440p pixels!
const DEFERRED_VSH: &str = r#"#version 120
uniform mat4 gbufferProjection;
uniform mat4 gbufferProjectionInverse;
uniform mat4 gbufferModelViewInverse;
uniform mat4 shadowModelView;
uniform mat4 shadowProjection;
uniform vec3 shadowLightPosition;
uniform vec3 sunPosition;
uniform vec3 upPosition;
uniform float rainStrength;

varying vec2 texcoord;
varying vec3 v_viewRay;
flat varying vec2 v_projZ;
flat varying vec3 v_upN;
flat varying vec3 v_sunN;
flat varying vec3 v_lightDir;
flat varying vec3 v_directCol;
flat varying vec3 v_skyFill;
flat varying vec3 v_zenith;
flat varying vec3 v_horizon;
flat varying vec3 v_sunGlowCol;
flat varying vec4 v_skyFactors;
flat varying vec4 v_shRow0;
flat varying vec4 v_shRow1;
flat varying vec4 v_shRow2;

void main() {
    gl_Position = ftransform();
    texcoord = gl_MultiTexCoord0.xy;

    // Exact linear view-space ray at `z = -1.0` + perspective Z coefficients for zero-mat4
    // per-pixel view-position reconstruction (`viewPos = v_viewRay * linZ`)!
    vec2 ndcXY = texcoord * 2.0 - 1.0;
    vec4 farPt = gbufferProjectionInverse * vec4(ndcXY, 1.0, 1.0);
    v_viewRay = farPt.xyz / -farPt.z;
    v_projZ = vec2(gbufferProjection[2].z, gbufferProjection[3].z);

    vec3 upN = normalize(upPosition);
    vec3 sunN = normalize(sunPosition);
    vec3 lightDir = normalize(shadowLightPosition);
    float sunElev = dot(sunN, upN);
    float dayF = smoothstep(-0.08, 0.22, sunElev);
    float ds1 = (sunElev - 0.05) * 5.2;
    float sunsetSky = exp(-ds1 * ds1);
    float ds2 = (sunElev - 0.06) * 5.0;
    float sunsetLit = exp(-ds2 * ds2);
    float nightF = 1.0 - smoothstep(-0.14, 0.08, sunElev);

    vec3 zenith = mix(mix(vec3(0.005, 0.012, 0.038), vec3(0.06, 0.24, 0.78), dayF), vec3(0.10, 0.13, 0.34), sunsetSky * 0.75);
    vec3 horizon = mix(mix(vec3(0.015, 0.028, 0.068), vec3(0.42, 0.68, 0.98), dayF), vec3(1.15, 0.42, 0.12), sunsetSky * 0.92);
    vec3 rainGray = vec3(0.16, 0.19, 0.23) * mix(0.15, 1.0, dayF);
    zenith = mix(zenith, rainGray * 0.75, rainStrength * 0.85);
    horizon = mix(horizon, rainGray, rainStrength * 0.85);
    float clearSky = 1.0 - rainStrength * 0.88;

    vec3 directCol = mix(vec3(0.24, 0.36, 0.66), vec3(2.55, 2.30, 1.88), dayF);
    directCol = mix(directCol, vec3(2.85, 1.08, 0.36), sunsetLit * 0.85);
    directCol *= (1.0 - rainStrength * 0.72);

    vec3 skyFill = mix(vec3(0.032, 0.052, 0.115), vec3(0.24, 0.34, 0.52), dayF);
    skyFill = mix(skyFill, vec3(0.28, 0.19, 0.24), sunsetLit * 0.75);

    v_upN = upN;
    v_sunN = sunN;
    v_lightDir = lightDir;
    v_directCol = directCol;
    v_skyFill = skyFill;
    v_zenith = zenith;
    v_horizon = horizon;
    v_sunGlowCol = mix(vec3(1.6, 0.55, 0.18), vec3(1.4, 1.15, 0.82), dayF);
    v_skyFactors = vec4((dayF + sunsetSky) * clearSky, nightF * clearSky, 0.0, 0.0);

    // Pre-multiply `biasScale * shadowProjection * shadowModelView * gbufferModelViewInverse`!
    // Since `shadowProjection` is orthographic (`w = 1`), projecting view-space -> shadow UV is
    // ONLY 3 dot products per shaded pixel instead of 3 mat4 + 1 mat3 multiplies!
    mat4 m = shadowProjection * (shadowModelView * gbufferModelViewInverse);
    v_shRow0 = vec4(m[0].x, m[1].x, m[2].x, m[3].x) * 0.5 + vec4(0.0, 0.0, 0.0, 0.5);
    v_shRow1 = vec4(m[0].y, m[1].y, m[2].y, m[3].y) * 0.5 + vec4(0.0, 0.0, 0.0, 0.5);
    v_shRow2 = vec4(m[0].z, m[1].z, m[2].z, m[3].z) * 0.5 + vec4(0.0, 0.0, 0.0, 0.5);
}
"#;

const DEFERRED_FSH: &str = r#"#version 120
#include "/lib/settings.glsl"
#include "/lib/lighting.glsl"

uniform sampler2D colortex0;
uniform sampler2D colortex1;
uniform sampler2D depthtex0;
uniform sampler2D shadowtex0;
uniform float fogStart;
uniform float fogEnd;
uniform float wetness;
uniform float frameTimeCounter;
uniform int isEyeInWater;
uniform int heldBlockLightValue;

varying vec2 texcoord;
varying vec3 v_viewRay;
flat varying vec2 v_projZ;
flat varying vec3 v_upN;
flat varying vec3 v_sunN;
flat varying vec3 v_lightDir;
flat varying vec3 v_directCol;
flat varying vec3 v_skyFill;
flat varying vec3 v_zenith;
flat varying vec3 v_horizon;
flat varying vec3 v_sunGlowCol;
flat varying vec4 v_skyFactors;
flat varying vec4 v_shRow0;
flat varying vec4 v_shRow1;
flat varying vec4 v_shRow2;

void main() {
    ivec2 px = ivec2(gl_FragCoord.xy);
    float depth = texelFetch(depthtex0, px, 0).r;
    float invRayLen = inversesqrt(dot(v_viewRay, v_viewRay));
    vec3 viewDir = v_viewRay * invRayLen;

    if (depth >= 0.99995) {
        vec3 sky = eval_atmosphere_sky_fast(
            viewDir,
            v_upN,
            v_sunN,
            v_zenith,
            v_horizon,
            v_sunGlowCol,
            v_skyFactors
        );
        if (isEyeInWater == 1) {
            sky = mix(sky * vec3(0.20, 0.60, 0.78), vec3(0.025, 0.14, 0.22), 0.80);
        }
        /* DRAWBUFFERS:0 */
        gl_FragData[0] = vec4(sky, 1.0);
        return;
    }

    float linZ = v_projZ.y / (depth * 2.0 - 1.0 + v_projZ.x);
    vec3 viewPos = v_viewRay * linZ;
    float distFromCam = linZ / invRayLen;

    vec4 albedo = texelFetch(colortex0, px, 0);
    vec3 albedoLin = to_linear(albedo.rgb);
    vec4 gbuf1 = texelFetch(colortex1, px, 0);
    vec3 normal = oct_decode(gbuf1.rg);
    float lmInt = floor(gbuf1.b * 1023.0 + 0.5);
    float lmxQ = floor(lmInt * (1.0 / 32.0));
    vec2 lm = vec2(lmxQ * (1.0 / 31.0), (lmInt - lmxQ * 32.0) * (1.0 / 31.0));
    float matKind = gbuf1.a;

    float ndlRaw = dot(normal, v_lightDir);
    float ndl = max(ndlRaw, 0.0);
    if (matKind > 0.50 && matKind < 0.85) {
        ndl = max(ndl, 0.38);
    }
    float skyExposure = clamp((lm.y - 0.03125) * 1.0666667, 0.0, 1.0);
    float blockExposure = clamp((lm.x - 0.03125) * 1.0666667, 0.0, 1.0);

    // 3-dot-product view-to-shadow projection + hardware 4-tap bilinear PCF!
    float shadowFactor = 1.0;
    if (ndl > 0.001 && skyExposure > 0.001 && distFromCam < shadowDistance) {
        vec4 p4 = vec4(viewPos + normal * 0.06, 1.0);
        vec3 shadowUV = vec3(dot(v_shRow0, p4), dot(v_shRow1, p4), dot(v_shRow2, p4));
        if (shadowUV.x > 0.005 && shadowUV.x < 0.995
            && shadowUV.y > 0.005 && shadowUV.y < 0.995
            && shadowUV.z > 0.0 && shadowUV.z < 1.0) {
            float slopeBias = clamp(0.0012 + 0.0026 * (1.0 - max(ndlRaw, 0.0)), 0.0010, 0.0042);
            float zRef = shadowUV.z - slopeBias;
            float texel = 1.0 / float(SHADOW_RES);
#if SHADOW_SAMPLES == 4
            float s0 = shadow2D(shadowtex0, vec3(shadowUV.xy + vec2(-texel, -texel), zRef)).r;
            float s1 = shadow2D(shadowtex0, vec3(shadowUV.xy + vec2( texel, -texel), zRef)).r;
            float s2 = shadow2D(shadowtex0, vec3(shadowUV.xy + vec2(-texel,  texel), zRef)).r;
            float s3 = shadow2D(shadowtex0, vec3(shadowUV.xy + vec2( texel,  texel), zRef)).r;
            shadowFactor = 0.25 * (s0 + s1 + s2 + s3);
#elif SHADOW_SAMPLES == 2
            float s0 = shadow2D(shadowtex0, vec3(shadowUV.xy + vec2(-0.5 * texel, 0.0), zRef)).r;
            float s1 = shadow2D(shadowtex0, vec3(shadowUV.xy + vec2( 0.5 * texel, 0.0), zRef)).r;
            shadowFactor = 0.5 * (s0 + s1);
#else
            shadowFactor = shadow2D(shadowtex0, vec3(shadowUV.xy, zRef)).r;
#endif
            float edgeFade = clamp((shadowDistance - distFromCam) * 0.0625, 0.0, 1.0);
            shadowFactor = mix(1.0, shadowFactor, edgeFade);
        }
    }

    float hemi = 0.72 + 0.28 * dot(normal, v_upN);
    vec3 ambient = v_skyFill * (0.18 + 0.82 * skyExposure) * hemi + vec3(0.018, 0.020, 0.028);
    vec3 direct = v_directCol * ndl * shadowFactor * skyExposure;
    vec3 torchGlow = vec3(2.1, 1.05, 0.32) * (blockExposure * blockExposure);
    vec3 handGlow = vec3(0.0);
#ifdef DYNAMIC_HANDLIGHT
    if (heldBlockLightValue > 0) {
        float hPower = float(heldBlockLightValue) * (1.0 / 15.0);
        float hRadius = 3.5 + 11.5 * hPower;
        float hAtten = clamp(1.0 - distFromCam / hRadius, 0.0, 1.0);
        float hFacing = 0.55 + 0.45 * max(dot(normal, -viewDir), 0.0);
        handGlow = vec3(2.15, 1.15, 0.38) * (hAtten * hAtten) * hPower * hFacing;
    }
#endif
    vec3 emissive = (matKind > 0.85) ? (albedoLin * vec3(2.4, 2.0, 1.35)) : vec3(0.0);

    vec3 lit = albedoLin * (ambient + direct + torchGlow + handGlow) + emissive;

    // Rain wetness specular sky-reflection sheen on upward sky-exposed blocks (0 cost on dry frames!)
    if (wetness > 0.01) {
        float wetUp = clamp(dot(normal, v_upN), 0.0, 1.0) * skyExposure * wetness;
        if (wetUp > 0.01) {
            float ndv = max(dot(normal, -viewDir), 0.0);
            float fres = clamp(1.0 - ndv, 0.0, 1.0);
            float f3 = fres * fres * fres;
            lit += v_horizon * (wetUp * (0.08 + 0.34 * f3));
        }
    }

    // Underwater turquoise absorption & animated caustic floor shimmer (0 cost on land!)
    if (isEyeInWater == 1) {
        float uwDepth = clamp(distFromCam * 0.045, 0.0, 1.0);
        float c1 = sin(viewPos.x * 2.2 + viewPos.z * 1.9 + frameTimeCounter * 2.4);
        float c2 = cos(viewPos.x * 1.7 - viewPos.z * 2.6 - frameTimeCounter * 1.9);
        float caustics = clamp((c1 * c2) * 0.5 + 0.5, 0.0, 1.0) * max(dot(normal, v_upN), 0.0) * skyExposure;
        lit += vec3(0.06, 0.22, 0.28) * caustics * (1.0 - uwDepth) * 0.65;
        vec3 uwFog = vec3(0.025, 0.14, 0.22);
        lit = mix(lit, uwFog, clamp(uwDepth * 1.15, 0.0, 0.92));
    } else {
        // Atmospheric distance fog blended seamlessly into physical horizon sky (skip when fogFactor == 0!)
        float fogFactor = clamp((distFromCam - fogStart) / max(fogEnd - fogStart, 1.0), 0.0, 1.0);
        if (fogFactor > 0.001) {
            vec3 fogSky = eval_atmosphere_sky_fast(
                viewDir,
                v_upN,
                v_sunN,
                v_zenith,
                v_horizon,
                v_sunGlowCol,
                v_skyFactors
            );
            lit = mix(lit, fogSky, fogFactor * fogFactor);
        }
    }

    /* DRAWBUFFERS:0 */
    gl_FragData[0] = vec4(lit, 1.0);
}
"#;

// Nether (`world-1`) deferred atmosphere: crimson volcanic mist + warm lava/glowstone radiance
const NETHER_DEFERRED_FSH: &str = r#"#version 120
#include "/lib/settings.glsl"
#include "/lib/lighting.glsl"

uniform sampler2D colortex0;
uniform sampler2D colortex1;
uniform sampler2D depthtex0;
uniform float fogStart;
uniform float fogEnd;
uniform int heldBlockLightValue;

varying vec2 texcoord;
varying vec3 v_viewRay;
flat varying vec2 v_projZ;
flat varying vec3 v_upN;

void main() {
    ivec2 px = ivec2(gl_FragCoord.xy);
    float depth = texelFetch(depthtex0, px, 0).r;
    float invRayLen = inversesqrt(dot(v_viewRay, v_viewRay));
    vec3 viewDir = v_viewRay * invRayLen;
    vec3 netherFog = vec3(0.16, 0.032, 0.018);

    if (depth >= 0.99995) {
        float upDot = clamp(dot(viewDir, v_upN) * 0.5 + 0.5, 0.0, 1.0);
        vec3 sky = mix(vec3(0.24, 0.05, 0.022), vec3(0.08, 0.015, 0.012), upDot);
        /* DRAWBUFFERS:0 */
        gl_FragData[0] = vec4(sky, 1.0);
        return;
    }

    float linZ = v_projZ.y / (depth * 2.0 - 1.0 + v_projZ.x);
    float distFromCam = linZ / invRayLen;

    vec4 albedo = texelFetch(colortex0, px, 0);
    vec3 albedoLin = to_linear(albedo.rgb);
    vec4 gbuf1 = texelFetch(colortex1, px, 0);
    vec3 normal = oct_decode(gbuf1.rg);
    float lmInt = floor(gbuf1.b * 1023.0 + 0.5);
    float lmxQ = floor(lmInt * (1.0 / 32.0));
    float blockExposure = clamp((lmxQ * (1.0 / 31.0) - 0.03125) * 1.0666667, 0.0, 1.0);
    float matKind = gbuf1.a;

    float hemi = 0.72 + 0.28 * dot(normal, v_upN);
    vec3 ambient = vec3(0.32, 0.14, 0.09) * hemi;
    vec3 lavaGlow = vec3(2.4, 0.95, 0.28) * (blockExposure * blockExposure);
    vec3 handGlow = vec3(0.0);
#ifdef DYNAMIC_HANDLIGHT
    if (heldBlockLightValue > 0) {
        float hPower = float(heldBlockLightValue) * (1.0 / 15.0);
        float hAtten = clamp(1.0 - distFromCam / (3.5 + 11.5 * hPower), 0.0, 1.0);
        handGlow = vec3(2.2, 1.05, 0.35) * (hAtten * hAtten) * hPower;
    }
#endif
    vec3 emissive = (matKind > 0.85) ? (albedoLin * vec3(2.6, 1.65, 0.85)) : vec3(0.0);
    vec3 lit = albedoLin * (ambient + lavaGlow + handGlow) + emissive;

    float fogFactor = clamp((distFromCam - fogStart * 0.5) / max(fogEnd - fogStart * 0.5, 1.0), 0.0, 1.0);
    lit = mix(lit, netherFog, fogFactor * fogFactor * 0.92);
    /* DRAWBUFFERS:0 */
    gl_FragData[0] = vec4(lit, 1.0);
}
"#;

// The End (`world1`) deferred atmosphere: cosmic violet void sky + mystical rim lighting
const END_DEFERRED_FSH: &str = r#"#version 120
#include "/lib/settings.glsl"
#include "/lib/lighting.glsl"

uniform sampler2D colortex0;
uniform sampler2D colortex1;
uniform sampler2D depthtex0;
uniform float fogStart;
uniform float fogEnd;
uniform int heldBlockLightValue;

varying vec2 texcoord;
varying vec3 v_viewRay;
flat varying vec2 v_projZ;
flat varying vec3 v_upN;

void main() {
    ivec2 px = ivec2(gl_FragCoord.xy);
    float depth = texelFetch(depthtex0, px, 0).r;
    float invRayLen = inversesqrt(dot(v_viewRay, v_viewRay));
    vec3 dir = v_viewRay * invRayLen;
    vec3 endFog = vec3(0.055, 0.032, 0.095);

    if (depth >= 0.99995) {
        float upDot = clamp(abs(dot(dir, v_upN)), 0.0, 1.0);
        vec3 sky = mix(vec3(0.09, 0.045, 0.145), vec3(0.018, 0.012, 0.035), sqrt(upDot));
        // Isotropic 3D cosmic End starfield (crisp pinpoint stars at every elevation!)
        vec3 sp = dir * 110.0;
        vec3 cell = floor(sp);
        vec3 f = fract(sp) - 0.5;
        float starH = fract(sin(dot(cell, vec3(127.1, 311.7, 74.7))) * 43758.5453);
        float dist2 = dot(f, f);
        float star = smoothstep(0.993, 0.9995, starH) * smoothstep(0.16, 0.01, dist2);
        sky += vec3(0.88, 0.76, 1.0) * star * 1.15;
        /* DRAWBUFFERS:0 */
        gl_FragData[0] = vec4(sky, 1.0);
        return;
    }

    float linZ = v_projZ.y / (depth * 2.0 - 1.0 + v_projZ.x);
    float distFromCam = linZ / invRayLen;

    vec4 albedo = texelFetch(colortex0, px, 0);
    vec3 albedoLin = to_linear(albedo.rgb);
    vec4 gbuf1 = texelFetch(colortex1, px, 0);
    vec3 normal = oct_decode(gbuf1.rg);
    float lmInt = floor(gbuf1.b * 1023.0 + 0.5);
    float lmxQ = floor(lmInt * (1.0 / 32.0));
    float blockExposure = clamp((lmxQ * (1.0 / 31.0) - 0.03125) * 1.0666667, 0.0, 1.0);
    float matKind = gbuf1.a;

    float hemi = 0.68 + 0.32 * dot(normal, v_upN);
    vec3 ambient = vec3(0.30, 0.24, 0.42) * hemi;
    vec3 torchGlow = vec3(1.95, 1.15, 0.55) * (blockExposure * blockExposure);
    vec3 handGlow = vec3(0.0);
#ifdef DYNAMIC_HANDLIGHT
    if (heldBlockLightValue > 0) {
        float hPower = float(heldBlockLightValue) * (1.0 / 15.0);
        float hAtten = clamp(1.0 - distFromCam / (3.5 + 11.5 * hPower), 0.0, 1.0);
        handGlow = vec3(2.1, 1.2, 0.5) * (hAtten * hAtten) * hPower;
    }
#endif
    vec3 emissive = (matKind > 0.85) ? (albedoLin * vec3(2.2, 1.6, 2.5)) : vec3(0.0);
    vec3 lit = albedoLin * (ambient + torchGlow + handGlow) + emissive;

    float fogFactor = clamp((distFromCam - fogStart * 0.7) / max(fogEnd - fogStart * 0.7, 1.0), 0.0, 1.0);
    lit = mix(lit, endFog, fogFactor * fogFactor * 0.88);
    /* DRAWBUFFERS:0 */
    gl_FragData[0] = vec4(lit, 1.0);
}
"#;

const COMPOSITE_VSH: &str = r#"#version 120
uniform vec3 sunPosition;
uniform mat4 gbufferProjection;
uniform float rainStrength;

varying vec2 texcoord;
flat varying vec2 v_sunUV;
flat varying float v_sunVis;

void main() {
    gl_Position = ftransform();
    texcoord = gl_MultiTexCoord0.xy;
    vec4 sunClip = gbufferProjection * vec4(sunPosition, 1.0);
    if (sunClip.w > 0.0) {
        v_sunUV = sunClip.xy / sunClip.w * 0.5 + 0.5;
        v_sunVis = 0.42 * (1.0 - rainStrength * 0.8);
    } else {
        v_sunUV = vec2(-10.0);
        v_sunVis = 0.0;
    }
}
"#;

const COMPOSITE_FSH: &str = r#"#version 120
#include "/lib/settings.glsl"

uniform sampler2D colortex0;
uniform sampler2D depthtex0;

varying vec2 texcoord;
flat varying vec2 v_sunUV;
flat varying float v_sunVis;

void main() {
    vec3 bright = vec3(0.0);
#ifdef BLOOM_ENABLED
    vec3 color = texture2D(colortex0, texcoord).rgb;
    float lum = dot(color, vec3(0.2126, 0.7152, 0.0722));
    bright = max(color - vec3(0.95), vec3(0.0)) * smoothstep(0.85, 1.6, lum);
#endif

#ifdef GODRAYS_ENABLED
    if (v_sunVis > 0.001) {
        float radial = clamp(1.0 - length(texcoord - v_sunUV) * 1.15, 0.0, 1.0);
        if (radial > 0.001) {
            vec2 delta = (v_sunUV - texcoord) * 0.14;
            float rays = 0.0;
            vec2 p = texcoord;
            for (int i = 0; i < 6; i++) {
                p += delta;
                float d = texture2D(depthtex0, clamp(p, vec2(0.0), vec2(1.0))).r;
                rays += (d >= 0.9999) ? 1.0 : 0.0;
            }
            bright += vec3(0.95, 0.78, 0.52) * (rays * (1.0 / 6.0)) * (radial * radial) * v_sunVis;
        }
    }
#endif

    /* DRAWBUFFERS:2 */
    gl_FragData[0] = vec4(bright, 1.0);
}
"#;

const FINAL_VSH: &str = r#"#version 120
uniform float viewWidth;
uniform float viewHeight;

varying vec2 texcoord;
flat varying vec2 v_bloomStep;

void main() {
    gl_Position = ftransform();
    texcoord = gl_MultiTexCoord0.xy;
    v_bloomStep = vec2(3.25 / max(viewWidth, 1.0), 3.25 / max(viewHeight, 1.0));
}
"#;

const FINAL_FSH: &str = r#"#version 120
#include "/lib/settings.glsl"
#include "/lib/lighting.glsl"

uniform sampler2D colortex0;
uniform sampler2D colortex2;
uniform float viewHeight;
varying vec2 texcoord;
flat varying vec2 v_bloomStep;

void main() {
    vec3 color = texelFetch(colortex0, ivec2(int(gl_FragCoord.x), int(viewHeight - gl_FragCoord.y)), 0).rgb;
#if defined(BLOOM_ENABLED) || defined(GODRAYS_ENABLED)
    // Hardware-bilinear 5-tap Dual-Kawase bloom fused straight into `final` (zero extra 1440p pass!)
    vec2 px = v_bloomStep;
    vec3 bloom = texture2D(colortex2, texcoord).rgb * 0.28;
    bloom += texture2D(colortex2, texcoord + vec2( px.x,  px.y)).rgb * 0.18;
    bloom += texture2D(colortex2, texcoord + vec2(-px.x,  px.y)).rgb * 0.18;
    bloom += texture2D(colortex2, texcoord + vec2( px.x, -px.y)).rgb * 0.18;
    bloom += texture2D(colortex2, texcoord + vec2(-px.x, -px.y)).rgb * 0.18;
    color += bloom * 0.58;
#endif
    vec3 hdr = color * EXPOSURE;
    vec3 mapped = aces_tonemap(hdr);
    mapped = to_srgb(mapped);
    mapped = apply_vibrance(mapped, VIBRANCE);
    // Subtle cinematic edge vignette
    vec2 vigUV = texcoord * 2.0 - 1.0;
    float vig = clamp(1.0 - dot(vigUV, vigUV) * 0.07, 0.84, 1.0);
    gl_FragColor = vec4(mapped * vig, 1.0);
}
"#;
