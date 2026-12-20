// Title world only. The UI is composited after this pass at native resolution.
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_clamp: sampler;
@group(1) @binding(0) var depth: texture_depth_2d;

struct Vertex {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) id: u32) -> Vertex {
    let uv = vec2<f32>(select(0., 2., id == 1u), select(0., 2., id == 2u));
    return Vertex(vec4<f32>(uv * vec2<f32>(2., -2.) + vec2<f32>(-1., 1.), 0., 1.), uv);
}

// The menu uses the renderer's 0.05 near plane and 512-block minimum far plane.
fn distance_at(p: vec2<i32>) -> f32 {
    let z = textureLoad(depth, p, 0);
    return 0.05 / max(1.0 - z * (1.0 - 0.05 / 512.0), 0.00009);
}

@fragment
fn fs_main(in: Vertex) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene, 0));
    let inv_dims = vec2<f32>(1.0) / dims;
    let px = in.uv * dims;
    let center = textureSampleLevel(scene, linear_clamp, in.uv, 0.).rgb;
    let dist = distance_at(vec2<i32>(px));
    if dist <= 10.0 {
        return vec4<f32>(center, 1.);
    }

    // Two concentric rings; the near ring keeps masonry readable at middle distances.
    let radius = (1.05 * smoothstep(10., 32., dist) + 1.65 * smoothstep(38., 96., dist))
        * clamp(dims.y / 720., 0.75, 2.5);
    let max_px = dims - vec2<f32>(0.5);
    var taps = array<vec2<f32>, 12>(
        vec2<f32>(0.43, 0.), vec2<f32>(-0.43, 0.), vec2<f32>(0., 0.43), vec2<f32>(0., -0.43),
        vec2<f32>(0.924, 0.383), vec2<f32>(0.383, 0.924),
        vec2<f32>(-0.924, 0.383), vec2<f32>(-0.383, 0.924),
        vec2<f32>(0.924, -0.383), vec2<f32>(0.383, -0.924),
        vec2<f32>(-0.924, -0.383), vec2<f32>(-0.383, -0.924)
    );
    var sum = center * 2.;
    var total = 2.;
    for (var i = 0u; i < 12u; i++) {
        let q = clamp(px + taps[i] * radius, vec2<f32>(0.5), max_px);
        // Reject foreground taps to keep the player's outline free of halos.
        let w = select(1., 1.75, i < 4u) * smoothstep(9., 14., distance_at(vec2<i32>(q)));
        sum += textureSampleLevel(scene, linear_clamp, q * inv_dims, 0.).rgb * w;
        total += w;
    }
    return vec4<f32>(sum / total, 1.);
}
