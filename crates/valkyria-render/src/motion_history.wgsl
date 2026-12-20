// Both backends use MAX blending against the live world color. The resulting
// attachment is displayed now and becomes the previous image next frame.
@group(0) @binding(0) var history: texture_2d<f32>;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) retention: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32, @builtin(instance_index) weight: u32) -> Vertex {
    let uv = vec2<f32>(select(0., 2., i == 1u), select(0., 2., i == 2u));
    return Vertex(vec4<f32>(uv * 2. - 1., 0., 1.), f32(weight) / 65535.);
}

@fragment
fn fs_main(in: Vertex) -> @location(0) vec4<f32> {
    let previous = textureLoad(history, vec2<i32>(in.position.xy), 0).rgb;
    if in.retention == 1.0 {
        return vec4<f32>(previous, 1.0);
    }
    // An 8-bit channel must lose at least one code value or near-black pixels
    // can round back to themselves forever. MAX restores any brighter live value.
    let faded = min(previous * in.retention, previous - vec3<f32>(1.0 / 255.0));
    return vec4<f32>(max(faded, vec3<f32>(0.0)), 1.0);
}

// A pure copy needs neither the filter branches nor the tone conversion.
@fragment
fn fs_copy(in: Vertex) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(history, vec2<i32>(in.position.xy), 0).rgb, 1.);
}
