// Native Valk Next-Gen Vulkan Shaderpack — Pass 6: Dual-Kawase Firefly-Safe Compute Bloom
// 100% clean-room original WGSL compute shaders (`@workgroup_size(8, 8, 1)`).

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var lin_samp: sampler;
@group(0) @binding(3) var add_tex: texture_2d<f32>;

fn soft_threshold(c: vec3<f32>) -> vec3<f32> {
    // Clamp extreme fireflies first so specular sparks never strobe bloom!
    let clamped = min(c, vec3<f32>(10.0));
    let br = max(clamped.r, max(clamped.g, clamped.b));
    let threshold = 1.08;
    let knee = 0.55;
    let soft = clamp(br - threshold + knee, 0.0, 2.0 * knee);
    let soft_c = (soft * soft) / (4.0 * knee + 1e-5);
    let contrib = max(soft_c, br - threshold) / max(br, 1e-5);
    return clamped * max(contrib, 0.0);
}

fn karis_weight(c: vec3<f32>) -> f32 {
    let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return 1.0 / (1.0 + l);
}

// Prefilter downsample (`hdr_lit` -> `bloom_mips[0]`) with Karis anti-firefly average
@compute @workgroup_size(8, 8, 1)
fn cs_prefilter(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dim = textureDimensions(dst_tex);
    if (gid.x >= dst_dim.x || gid.y >= dst_dim.y) {
        return;
    }
    let uv = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) / vec2<f32>(dst_dim);
    let texel = vec2<f32>(1.0) / vec2<f32>(textureDimensions(src_tex));
    let c0 = soft_threshold(textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>(-texel.x, -texel.y), 0.0).rgb);
    let c1 = soft_threshold(textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( texel.x, -texel.y), 0.0).rgb);
    let c2 = soft_threshold(textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>(-texel.x,  texel.y), 0.0).rgb);
    let c3 = soft_threshold(textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( texel.x,  texel.y), 0.0).rgb);
    let c4 = soft_threshold(textureSampleLevel(src_tex, lin_samp, uv, 0.0).rgb);

    let w0 = karis_weight(c0);
    let w1 = karis_weight(c1);
    let w2 = karis_weight(c2);
    let w3 = karis_weight(c3);
    let w4 = karis_weight(c4) * 2.0;
    let sum = (c0 * w0 + c1 * w1 + c2 * w2 + c3 * w3 + c4 * w4) / max(w0 + w1 + w2 + w3 + w4, 1e-4);
    textureStore(dst_tex, vec2<i32>(gid.xy), vec4<f32>(sum, 1.0));
}

// Dual-Kawase 5-tap downsample (`bloom_mips[i]` -> `bloom_mips[i+1]`)
@compute @workgroup_size(8, 8, 1)
fn cs_downsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dim = textureDimensions(dst_tex);
    if (gid.x >= dst_dim.x || gid.y >= dst_dim.y) {
        return;
    }
    let uv = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) / vec2<f32>(dst_dim);
    let texel = vec2<f32>(1.0) / vec2<f32>(textureDimensions(src_tex));
    var sum = textureSampleLevel(src_tex, lin_samp, uv, 0.0).rgb * 4.0;
    sum += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>(-texel.x, -texel.y), 0.0).rgb;
    sum += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( texel.x, -texel.y), 0.0).rgb;
    sum += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>(-texel.x,  texel.y), 0.0).rgb;
    sum += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( texel.x,  texel.y), 0.0).rgb;
    textureStore(dst_tex, vec2<i32>(gid.xy), vec4<f32>(sum * 0.125, 1.0));
}

// Smooth 9-tap tent upsample (`src_tex` low-res + `add_tex` high-res -> `dst_tex`)
@compute @workgroup_size(8, 8, 1)
fn cs_upsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dim = textureDimensions(dst_tex);
    if (gid.x >= dst_dim.x || gid.y >= dst_dim.y) {
        return;
    }
    let uv = (vec2<f32>(gid.xy) + vec2<f32>(0.5)) / vec2<f32>(dst_dim);
    let d = vec2<f32>(1.25) / vec2<f32>(textureDimensions(src_tex));
    var up = textureSampleLevel(src_tex, lin_samp, uv, 0.0).rgb * 4.0;
    up += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( d.x,  0.0), 0.0).rgb * 2.0;
    up += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>(-d.x,  0.0), 0.0).rgb * 2.0;
    up += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( 0.0,  d.y), 0.0).rgb * 2.0;
    up += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( 0.0, -d.y), 0.0).rgb * 2.0;
    up += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( d.x,  d.y), 0.0).rgb;
    up += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>(-d.x,  d.y), 0.0).rgb;
    up += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>( d.x, -d.y), 0.0).rgb;
    up += textureSampleLevel(src_tex, lin_samp, uv + vec2<f32>(-d.x, -d.y), 0.0).rgb;
    let base = textureLoad(add_tex, vec2<i32>(gid.xy), 0).rgb;
    textureStore(dst_tex, vec2<i32>(gid.xy), vec4<f32>(base + up * (1.0 / 16.0) * 0.72, 1.0));
}
