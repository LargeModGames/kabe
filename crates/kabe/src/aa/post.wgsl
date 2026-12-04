// The bindings of each pass after the shader. A pass reads the textures it needs.
struct Post {
    // 1 / width, 1 / height, width, height of the picture.
    metrics: vec4<f32>,
    // x is 1 when TAA has no history to blend.
    reset: vec4<f32>,
}

@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var t0: texture_2d<f32>;
@group(0) @binding(2) var t1: texture_2d<f32>;
@group(0) @binding(3) var t2: texture_2d<f32>;
@group(0) @binding(4) var filtered: sampler;
@group(0) @binding(5) var nearest: sampler;

@vertex
fn post_vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}
