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

struct LineVertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) dist: f32,
};

@vertex
fn vs_main(in: LineVertexIn) -> LineVertexOut {
    var out: LineVertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.color = in.color;
    out.dist = length(in.pos - camera.camera_pos.xyz);
    return out;
}

/// Far-plane sky/void/starfield vertex entry (`z = 0.99999994 * w`) rendered AFTER opaque
/// terrain & entities with `CompareOp::LESS_OR_EQUAL` so Early-Z/Hi-Z rejects all occluded sky pixels.
@vertex
fn vs_sky_far(in: LineVertexIn) -> LineVertexOut {
    var out: LineVertexOut;
    let cp = camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.clip_pos = vec4<f32>(cp.x, cp.y, cp.w * 0.99999994, cp.w);
    out.color = in.color;
    out.dist = length(in.pos - camera.camera_pos.xyz);
    return out;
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

@fragment
fn fs_main(in: LineVertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(apply_inline_grade(in.color.rgb), in.color.a);
}

/// Dynamic additive starfield fragment entry (linear grade without bias for SrcAlpha, One).
@fragment
fn fs_star_dyn(in: LineVertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(apply_inline_grade_linear(in.color.rgb), in.color.a);
}

/// Static GPU-resident starfield fragment entry multiplying uniform star brightness (`camera.fog_color`).
@fragment
fn fs_star(in: LineVertexOut) -> @location(0) vec4<f32> {
    let c = in.color * camera.fog_color;
    return vec4<f32>(apply_inline_grade_linear(c.rgb), c.a);
}

@fragment
fn fs_fogged(in: LineVertexOut) -> @location(0) vec4<f32> {
    var fog_factor: f32;
    if (camera.fog_color.w > 0.0) {
        fog_factor = clamp(1.0 - exp(-camera.fog_color.w * in.dist), 0.0, 1.0);
    } else {
        let fog_span = max(camera.fog_params.y - camera.fog_params.x, 1.0);
        fog_factor = clamp((in.dist - camera.fog_params.x) / fog_span, 0.0, 1.0);
    }
    let fogged_rgb = apply_inline_grade(mix(in.color.rgb, camera.fog_color.rgb, fog_factor));
    return vec4<f32>(fogged_rgb, in.color.a);
}
