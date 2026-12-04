// TAA with no motion vectors: the shader draws at a moving point inside each pixel, and
// the frames are blended. The history is held to the colours around the pixel, so a
// change shows at once. t0 is the picture, t1 the history of the last frame.

struct Taa {
    @location(0) colour: vec4<f32>,
    @location(1) history: vec4<f32>,
}

@fragment
fn taa(@builtin(position) pos: vec4<f32>) -> Taa {
    let size = vec2<i32>(post.metrics.zw);
    let p = vec2<i32>(pos.xy);
    let current = textureLoad(t0, p, 0).rgb;
    var low = current;
    var high = current;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let at = clamp(p + vec2<i32>(x, y), vec2<i32>(0), size - 1);
            let near = textureLoad(t0, at, 0).rgb;
            low = min(low, near);
            high = max(high, near);
        }
    }
    let history = clamp(textureLoad(t1, p, 0).rgb, low, high);
    var blended = mix(history, current, 0.1);
    if post.reset.x > 0.5 {
        blended = current;
    }
    return Taa(vec4<f32>(blended, 1.0), vec4<f32>(blended, 1.0));
}
