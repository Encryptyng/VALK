// 2D UI, HUD & Alpha-Masked Vanilla 1.8.9 Enchantment Glint Shader (`RenderItem.renderEffect`).
//
// Single-draw-call pipeline:
// - Screen pixel coordinates (origin top-left, +X right, +Y down) -> NDC
// - Solid colored quad when `uv.x < 0.0`
// - Bitmap font / UI atlas textured quad when `uv.x >= 0.0` and `color.a >= 0.0`
// - Alpha-masked vanilla 1.8.9 enchantment glint overlay when `uv.x >= 0.0` and `color.a < 0.0`
//   (masks strictly by bound item/block atlas alpha `sampled.a >= 0.1`, then composites dual-pass
//   scrolling `enchanted_item_glint.png` matching `RenderItem.java:141-168`)

struct UiUniforms {
    screen_size: vec2<f32>,
    _pad: vec2<f32>, // _pad.x = elapsed_secs
};

@group(0) @binding(0)
var<uniform> u_ui: UiUniforms;

@group(0) @binding(1)
var t_atlas: texture_2d<f32>;

@group(0) @binding(2)
var s_atlas: sampler;

@group(0) @binding(3)
var t_glint: texture_2d<f32>;

@group(0) @binding(4)
var s_glint: sampler;

struct VertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;

    let inv_size = vec2<f32>(1.0, 1.0) / max(u_ui.screen_size, vec2<f32>(1.0, 1.0));
    let ndc_x = in.pos.x * inv_size.x * 2.0 - 1.0;
    let ndc_y = 1.0 - in.pos.y * inv_size.y * 2.0;

    out.clip_position = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Evaluate screen-space UV derivatives in uniform control flow for WGSL/Naga validity.
    let uv_fw = fwidth(in.uv);

    // Solid & SDF procedural UI quads (`uv.x < 0.0`) — ZERO texture fetches!
    if (in.uv.x < 0.0) {
        // Fast path: standard axis-aligned solid colored quad (`SOLID_UV = [-1.0, -1.0]`).
        if (in.uv.x > -5.0) {
            return vec4<f32>(in.color.rgb * in.color.a, in.color.a);
        }
        let px_step = max(max(uv_fw.x, uv_fw.y), 0.0005);
        var cov = 0.0;
        if (in.uv.x > -15.0) {
            // Band 1: anti-aliased filled circle / rounded-rect corner (center -10, -10).
            let p = in.uv + vec2<f32>(10.0, 10.0);
            let d_px = (length(p) - 1.0) / px_step;
            cov = clamp(0.5 - d_px, 0.0, 1.0);
        } else if (in.uv.x > -25.0) {
            // Band 2: crisp 1.25px anti-aliased circle ring / rounded border corner (center -20, -20).
            let p = in.uv + vec2<f32>(20.0, 20.0);
            let d_px = (length(p) - 1.0) / px_step;
            let outer = clamp(0.5 - d_px, 0.0, 1.0);
            let inner = clamp(0.5 + d_px + 1.25, 0.0, 1.0);
            cov = outer * inner;
        } else if (in.uv.x > -35.0) {
            // Band 3: crisp 2.0px anti-aliased circle ring / selection border corner (center -30, -30).
            let p = in.uv + vec2<f32>(30.0, 30.0);
            let d_px = (length(p) - 1.0) / px_step;
            let outer = clamp(0.5 - d_px, 0.0, 1.0);
            let inner = clamp(0.5 + d_px + 2.0, 0.0, 1.0);
            cov = outer * inner;
        } else {
            // Band 4: smooth cubic radial soft drop-shadow corner (center -40, -40).
            let p = in.uv + vec2<f32>(40.0, 40.0);
            let t = clamp(1.0 - length(p), 0.0, 1.0);
            cov = t * t * t;
        }
        if (cov <= 0.002) {
            discard;
        }
        let a = in.color.a * cov;
        return vec4<f32>(in.color.rgb * a, a);
    }

    // Standard textured UI / font / item quad — single mip-0 fetch (`textureSampleLevel` is valid
    // inside non-uniform control flow under WGSL/Naga uniformity rules, and UI textures are mip-0).
    let clamped_uv = clamp(in.uv, vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0));
    let sampled = textureSampleLevel(t_atlas, s_atlas, clamped_uv, 0.0);

    // Alpha-masked vanilla 1.8.9 enchantment glint overlay (`color.a < 0.0`):
    // NEVER draw a purple rectangle over transparent slot pixels!
    // Glint textures are ONLY sampled for enchanted item pixels (`< 0.1%` of UI pixels).
    // Outputs `vec4(glow, 0.0)` under `PREMULTIPLIED_ALPHA_BLENDING` (`One, OneMinusSrcAlpha`)
    // giving exact additive `dst + p0^2 + p1^2` matching vanilla `glBlendFunc(GL_SRC_COLOR, GL_ONE)`!
    if (in.color.a < 0.0) {
        if (sampled.a < 0.1) {
            discard;
        }
        // Exact vanilla 1.8.9 RenderItem.renderEffect (RenderItem.java:149-160):
        //   Pass 0: S(8) * T(+(ms % 3000) / 3000 / 8, 0) * Rz(-50 deg)
        //   Pass 1: S(8) * T(-(ms % 4873) / 4873 / 8, 0) * Rz(+10 deg)
        let time = u_ui._pad.x;
        let uv8 = clamped_uv * 8.0;

        // Pass 0: -50 deg (cos = 0.64278761, sin = -0.76604444), scroll +fract(time / 3.0)
        let c0 = 0.64278761;
        let s0 = -0.76604444;
        let glint_uv0 = vec2<f32>(
            c0 * uv8.x - s0 * uv8.y + fract(time / 3.0),
            s0 * uv8.x + c0 * uv8.y,
        );

        // Pass 1: +10 deg (cos = 0.98480775, sin = 0.17364818), scroll -fract(time / 4.873)
        let c1 = 0.98480775;
        let s1 = 0.17364818;
        let glint_uv1 = vec2<f32>(
            c1 * uv8.x - s1 * uv8.y - fract(time / 4.873),
            s1 * uv8.x + c1 * uv8.y,
        );

        let g0 = textureSampleLevel(t_glint, s_glint, glint_uv0, 0.0).rgb;
        let g1 = textureSampleLevel(t_glint, s_glint, glint_uv1, 0.0).rgb;
        let strength = clamp(-in.color.a, 0.0, 1.0);
        var tint = in.color.rgb;
        if u_ui._pad.y > 0.0 {
            let rgb = u32(u_ui._pad.y) - 1u;
            tint = vec3<f32>(vec3<u32>(rgb >> 16u, (rgb >> 8u) & 255u, rgb & 255u)) / 255.0;
        }
        let p0 = g0 * tint;
        let p1 = g1 * tint;
        let glow = (p0 * p0 + p1 * p1) * strength * sampled.a;
        if (max(glow.r, max(glow.g, glow.b)) <= 0.002) {
            discard;
        }
        return vec4<f32>(glow, 0.0);
    }

    // Standard textured UI / item / font quad — premultiplied alpha output.
    let out_color = sampled * in.color;
    if (out_color.a <= 0.004) {
        discard;
    }
    return vec4<f32>(out_color.rgb * out_color.a, out_color.a);
}
