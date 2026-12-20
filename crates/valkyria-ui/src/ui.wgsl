// 2D UI & PvP HUD shader for Project Valkyria.
//
// Single-draw-call pipeline:
// - Screen pixel coordinates (origin top-left, +X right, +Y down) -> NDC
// - Solid colored quad when `uv.x < 0.0`
// - Bitmap font / UI atlas textured quad when `uv.x >= 0.0`

struct UiUniforms {
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u_ui: UiUniforms;

@group(0) @binding(1)
var t_atlas: texture_2d<f32>;

@group(0) @binding(2)
var s_atlas: sampler;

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
    // Evaluate derivatives & texture sample unconditionally in uniform control flow so WGSL/Naga passes.
    let uv_fw = fwidth(in.uv);
    let sampled = textureSample(
        t_atlas,
        s_atlas,
        clamp(in.uv, vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0)),
    );

    if (in.uv.x < 0.0) {
        if (in.uv.x > -5.0) {
            if (in.color.a <= 0.004) {
                discard;
            }
            return in.color;
        }
        let px_step = max(max(uv_fw.x, uv_fw.y), 0.0005);
        var cov = 0.0;
        if (in.uv.x > -15.0) {
            let p = in.uv + vec2<f32>(10.0, 10.0);
            let d_px = (length(p) - 1.0) / px_step;
            cov = clamp(0.5 - d_px, 0.0, 1.0);
        } else if (in.uv.x > -25.0) {
            let p = in.uv + vec2<f32>(20.0, 20.0);
            let d_px = (length(p) - 1.0) / px_step;
            let outer = clamp(0.5 - d_px, 0.0, 1.0);
            let inner = clamp(0.5 + d_px + 1.25, 0.0, 1.0);
            cov = outer * inner;
        } else if (in.uv.x > -35.0) {
            let p = in.uv + vec2<f32>(30.0, 30.0);
            let d_px = (length(p) - 1.0) / px_step;
            let outer = clamp(0.5 - d_px, 0.0, 1.0);
            let inner = clamp(0.5 + d_px + 2.0, 0.0, 1.0);
            cov = outer * inner;
        } else {
            let p = in.uv + vec2<f32>(40.0, 40.0);
            let t = clamp(1.0 - length(p), 0.0, 1.0);
            cov = t * t * t;
        }
        let a = in.color.a * cov;
        if (a <= 0.004) {
            discard;
        }
        return vec4<f32>(in.color.rgb, a);
    }

    // Alpha-masked vanilla 1.8.9 enchantment glint (`color.a < 0.0`):
    // Mask strictly by item/block sprite alpha (`sampled.a >= 0.1`) so transparent
    // slot pixels are never filled with a purple rectangle.
    if (in.color.a < 0.0) {
        if (sampled.a < 0.1) {
            discard;
        }
        let strength = clamp(-in.color.a, 0.0, 1.0);
        let time = u_ui._pad.x;
        let uv8 = in.uv * 8.0;
        // Dual scrolling diagonal shimmer matching RenderItem.renderEffect angles (-50 deg / +10 deg).
        let w0 = 0.5 + 0.5 * sin((0.64278761 * uv8.x + 0.76604444 * uv8.y + fract(time / 3.0)) * 6.2831853);
        let w1 = 0.5 + 0.5 * sin((0.98480775 * uv8.x - 0.17364818 * uv8.y - fract(time / 4.873)) * 6.2831853);
        let shimmer = clamp((w0 * w0 + w1 * w1) * 0.55, 0.0, 1.0);
        let glint_alpha = shimmer * strength * sampled.a;
        if (glint_alpha <= 0.004) {
            discard;
        }
        return vec4<f32>(in.color.rgb * shimmer, glint_alpha);
    }

    let out_color = sampled * in.color;
    if (out_color.a <= 0.004) {
        discard;
    }
    return out_color;
}
