// SMAA 1x, preset High: a port of SMAA.hlsl of https://github.com/iryoku/smaa.
// Copyright (C) 2013 Jorge Jimenez, Jose I. Echevarria, Belen Masia, Fernando Navarro
// and Diego Gutierrez. MIT licence: see smaa/LICENSE.txt of this crate.
//
// Edge pass: t0 is the picture. Weight pass: t0 the edges, t1 AreaTex, t2 SearchTex.
// Blend pass: t0 the picture, t1 the weights.

const THRESHOLD: f32 = 0.1;
const MAX_SEARCH_STEPS: f32 = 16.0;
const MAX_SEARCH_STEPS_DIAG: f32 = 8.0;
const CORNER_ROUNDING_NORM: f32 = 0.25;
const LOCAL_CONTRAST_ADAPTATION_FACTOR: f32 = 2.0;
const AREATEX_MAX_DISTANCE: f32 = 16.0;
const AREATEX_MAX_DISTANCE_DIAG: f32 = 20.0;
const AREATEX_PIXEL_SIZE: vec2<f32> = vec2<f32>(1.0 / 160.0, 1.0 / 560.0);
const SEARCHTEX_SIZE: vec2<f32> = vec2<f32>(66.0, 33.0);
const SEARCHTEX_PACKED_SIZE: vec2<f32> = vec2<f32>(64.0, 16.0);

fn luma_at(uv: vec2<f32>) -> f32 {
    let c = textureSampleLevel(t0, nearest, uv, 0.0).rgb;
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn smaa_edges(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let m = post.metrics;
    let uv = pos.xy * m.xy;
    let l = luma_at(uv);
    let l_left = luma_at(uv + vec2<f32>(-m.x, 0.0));
    let l_top = luma_at(uv + vec2<f32>(0.0, -m.y));
    let delta = abs(l - vec2<f32>(l_left, l_top));
    var edges = step(vec2<f32>(THRESHOLD), delta);
    if dot(edges, vec2<f32>(1.0)) == 0.0 {
        discard;
    }
    let l_right = luma_at(uv + vec2<f32>(m.x, 0.0));
    let l_bottom = luma_at(uv + vec2<f32>(0.0, m.y));
    var max_delta = max(delta, abs(l - vec2<f32>(l_right, l_bottom)));
    let l_left_left = luma_at(uv + vec2<f32>(-2.0 * m.x, 0.0));
    let l_top_top = luma_at(uv + vec2<f32>(0.0, -2.0 * m.y));
    max_delta = max(max_delta, abs(vec2<f32>(l_left, l_top) - vec2<f32>(l_left_left, l_top_top)));
    let final_delta = max(max_delta.x, max_delta.y);
    edges *= step(vec2<f32>(final_delta), LOCAL_CONTRAST_ADAPTATION_FACTOR * delta);
    return vec4<f32>(edges, 0.0, 0.0);
}

fn edge_at(uv: vec2<f32>) -> vec2<f32> {
    return textureSampleLevel(t0, filtered, uv, 0.0).rg;
}

fn decode_diag(e: vec4<f32>) -> vec4<f32> {
    var r = e;
    r.x = e.x * abs(5.0 * e.x - 5.0 * 0.75);
    r.z = e.z * abs(5.0 * e.z - 5.0 * 0.75);
    return round(r);
}

fn search_diag1(uv: vec2<f32>, dir: vec2<f32>, e: ptr<function, vec2<f32>>) -> vec2<f32> {
    var coord = vec4<f32>(uv, -1.0, 1.0);
    let t = vec3<f32>(post.metrics.xy, 1.0);
    while coord.z < MAX_SEARCH_STEPS_DIAG - 1.0 && coord.w > 0.9 {
        coord = vec4<f32>(t * vec3<f32>(dir, 1.0) + coord.xyz, coord.w);
        *e = edge_at(coord.xy);
        coord.w = dot(*e, vec2<f32>(0.5));
    }
    return coord.zw;
}

fn search_diag2(uv: vec2<f32>, dir: vec2<f32>, e: ptr<function, vec2<f32>>) -> vec2<f32> {
    var coord = vec4<f32>(uv, -1.0, 1.0);
    coord.x += 0.25 * post.metrics.x;
    let t = vec3<f32>(post.metrics.xy, 1.0);
    while coord.z < MAX_SEARCH_STEPS_DIAG - 1.0 && coord.w > 0.9 {
        coord = vec4<f32>(t * vec3<f32>(dir, 1.0) + coord.xyz, coord.w);
        *e = decode_diag(vec4<f32>(edge_at(coord.xy), 0.0, 0.0)).xy;
        coord.w = dot(*e, vec2<f32>(0.5));
    }
    return coord.zw;
}

fn area_diag(dist: vec2<f32>, e: vec2<f32>) -> vec2<f32> {
    var uv = AREATEX_MAX_DISTANCE_DIAG * e + dist;
    uv = AREATEX_PIXEL_SIZE * uv + 0.5 * AREATEX_PIXEL_SIZE;
    uv.x += 0.5;
    return textureSampleLevel(t1, filtered, uv, 0.0).rg;
}

fn diag_weights(uv: vec2<f32>, e: vec2<f32>) -> vec2<f32> {
    let m = post.metrics;
    var weights = vec2<f32>(0.0);
    var d = vec4<f32>(0.0);
    var end = vec2<f32>(0.0);
    if e.x > 0.0 {
        let found = search_diag1(uv, vec2<f32>(-1.0, 1.0), &end);
        d.x = found.x + f32(end.y > 0.9);
        d.z = found.y;
    }
    let found = search_diag1(uv, vec2<f32>(1.0, -1.0), &end);
    d.y = found.x;
    d.w = found.y;
    if d.x + d.y > 2.0 {
        let coords = vec4<f32>(-d.x + 0.25, d.x, d.y, -d.y - 0.25) * m.xyxy + uv.xyxy;
        let c1 = textureSampleLevel(t0, filtered, coords.xy, 0.0, vec2<i32>(-1, 0)).rg;
        let c2 = textureSampleLevel(t0, filtered, coords.zw, 0.0, vec2<i32>(1, 0)).rg;
        let decoded = decode_diag(vec4<f32>(c1, c2));
        let c = decoded.yxwz;
        var cc = 2.0 * c.xz + c.yw;
        cc = select(cc, vec2<f32>(0.0), d.zw >= vec2<f32>(0.9));
        weights += area_diag(d.xy, cc);
    }

    let found2 = search_diag2(uv, vec2<f32>(-1.0, -1.0), &end);
    d.x = found2.x;
    d.z = found2.y;
    if textureSampleLevel(t0, filtered, uv, 0.0, vec2<i32>(1, 0)).r > 0.0 {
        let found3 = search_diag2(uv, vec2<f32>(1.0, 1.0), &end);
        d.y = found3.x + f32(end.y > 0.9);
        d.w = found3.y;
    } else {
        d.y = 0.0;
        d.w = 0.0;
    }
    if d.x + d.y > 2.0 {
        let coords = vec4<f32>(-d.x, -d.x, d.y, d.y) * m.xyxy + uv.xyxy;
        let cx = textureSampleLevel(t0, filtered, coords.xy, 0.0, vec2<i32>(-1, 0)).g;
        let cy = textureSampleLevel(t0, filtered, coords.xy, 0.0, vec2<i32>(0, -1)).r;
        let czw = textureSampleLevel(t0, filtered, coords.zw, 0.0, vec2<i32>(1, 0)).gr;
        var cc = 2.0 * vec2<f32>(cx, czw.x) + vec2<f32>(cy, czw.y);
        cc = select(cc, vec2<f32>(0.0), d.zw >= vec2<f32>(0.9));
        weights += area_diag(d.xy, cc).yx;
    }
    return weights;
}

fn search_length(e: vec2<f32>, offset: f32) -> f32 {
    var scale = SEARCHTEX_SIZE * vec2<f32>(0.5, -1.0);
    var bias = SEARCHTEX_SIZE * vec2<f32>(offset, 1.0);
    scale += vec2<f32>(-1.0, 1.0);
    bias += vec2<f32>(0.5, -0.5);
    scale /= SEARCHTEX_PACKED_SIZE;
    bias /= SEARCHTEX_PACKED_SIZE;
    return textureSampleLevel(t2, filtered, scale * e + bias, 0.0).r;
}

fn search_x_left(start: vec2<f32>, end: f32) -> f32 {
    var uv = start;
    var e = vec2<f32>(0.0, 1.0);
    while uv.x > end && e.y > 0.8281 && e.x == 0.0 {
        e = edge_at(uv);
        uv -= vec2<f32>(2.0, 0.0) * post.metrics.xy;
    }
    let offset = -(255.0 / 127.0) * search_length(e, 0.0) + 3.25;
    return post.metrics.x * offset + uv.x;
}

fn search_x_right(start: vec2<f32>, end: f32) -> f32 {
    var uv = start;
    var e = vec2<f32>(0.0, 1.0);
    while uv.x < end && e.y > 0.8281 && e.x == 0.0 {
        e = edge_at(uv);
        uv += vec2<f32>(2.0, 0.0) * post.metrics.xy;
    }
    let offset = -(255.0 / 127.0) * search_length(e, 0.5) + 3.25;
    return -post.metrics.x * offset + uv.x;
}

fn search_y_up(start: vec2<f32>, end: f32) -> f32 {
    var uv = start;
    var e = vec2<f32>(1.0, 0.0);
    while uv.y > end && e.x > 0.8281 && e.y == 0.0 {
        e = edge_at(uv);
        uv -= vec2<f32>(0.0, 2.0) * post.metrics.xy;
    }
    let offset = -(255.0 / 127.0) * search_length(e.yx, 0.0) + 3.25;
    return post.metrics.y * offset + uv.y;
}

fn search_y_down(start: vec2<f32>, end: f32) -> f32 {
    var uv = start;
    var e = vec2<f32>(1.0, 0.0);
    while uv.y < end && e.x > 0.8281 && e.y == 0.0 {
        e = edge_at(uv);
        uv += vec2<f32>(0.0, 2.0) * post.metrics.xy;
    }
    let offset = -(255.0 / 127.0) * search_length(e.yx, 0.5) + 3.25;
    return -post.metrics.y * offset + uv.y;
}

fn area(dist: vec2<f32>, e1: f32, e2: f32) -> vec2<f32> {
    var uv = AREATEX_MAX_DISTANCE * round(4.0 * vec2<f32>(e1, e2)) + dist;
    uv = AREATEX_PIXEL_SIZE * uv + 0.5 * AREATEX_PIXEL_SIZE;
    return textureSampleLevel(t1, filtered, uv, 0.0).rg;
}

fn rounding(d: vec2<f32>) -> vec2<f32> {
    let left_right = step(d.xy, d.yx);
    return (1.0 - CORNER_ROUNDING_NORM) * left_right / (left_right.x + left_right.y);
}

fn corner_h(weights: vec2<f32>, uv: vec4<f32>, d: vec2<f32>) -> vec2<f32> {
    let r = rounding(d);
    var factor = vec2<f32>(1.0);
    factor.x -= r.x * textureSampleLevel(t0, filtered, uv.xy, 0.0, vec2<i32>(0, 1)).r;
    factor.x -= r.y * textureSampleLevel(t0, filtered, uv.zw, 0.0, vec2<i32>(1, 1)).r;
    factor.y -= r.x * textureSampleLevel(t0, filtered, uv.xy, 0.0, vec2<i32>(0, -2)).r;
    factor.y -= r.y * textureSampleLevel(t0, filtered, uv.zw, 0.0, vec2<i32>(1, -2)).r;
    return weights * saturate(factor);
}

fn corner_v(weights: vec2<f32>, uv: vec4<f32>, d: vec2<f32>) -> vec2<f32> {
    let r = rounding(d);
    var factor = vec2<f32>(1.0);
    factor.x -= r.x * textureSampleLevel(t0, filtered, uv.xy, 0.0, vec2<i32>(1, 0)).g;
    factor.x -= r.y * textureSampleLevel(t0, filtered, uv.zw, 0.0, vec2<i32>(1, 1)).g;
    factor.y -= r.x * textureSampleLevel(t0, filtered, uv.xy, 0.0, vec2<i32>(-2, 0)).g;
    factor.y -= r.y * textureSampleLevel(t0, filtered, uv.zw, 0.0, vec2<i32>(-2, 1)).g;
    return weights * saturate(factor);
}

@fragment
fn smaa_weights(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let m = post.metrics;
    let uv = pos.xy * m.xy;
    let pix = pos.xy;
    let off0 = m.xyxy * vec4<f32>(-0.25, -0.125, 1.25, -0.125) + uv.xyxy;
    let off1 = m.xyxy * vec4<f32>(-0.125, -0.25, -0.125, 1.25) + uv.xyxy;
    let off2 = m.xxyy * vec4<f32>(-2.0, 2.0, -2.0, 2.0) * MAX_SEARCH_STEPS
        + vec4<f32>(off0.xz, off1.yw);

    var weights = vec4<f32>(0.0);
    var e = edge_at(uv);
    if e.y > 0.0 {
        // Diagonals come first: a pixel with a diagonal has no line.
        let diag = diag_weights(uv, e);
        weights = vec4<f32>(diag, 0.0, 0.0);
        if diag.x == -diag.y {
            let left = search_x_left(off0.xy, off2.x);
            let e1 = textureSampleLevel(t0, filtered, vec2<f32>(left, off1.y), 0.0).r;
            let right = search_x_right(off0.zw, off2.y);
            let d = abs(round(m.zz * vec2<f32>(left, right) - pix.xx));
            let e2 = textureSampleLevel(t0, filtered, vec2<f32>(right, off1.y), 0.0, vec2<i32>(1, 0)).r;
            var w = area(sqrt(d), e1, e2);
            w = corner_h(w, vec4<f32>(left, uv.y, right, uv.y), d);
            weights = vec4<f32>(w, 0.0, 0.0);
        } else {
            e.x = 0.0;
        }
    }
    if e.x > 0.0 {
        let top = search_y_up(off1.xy, off2.z);
        let e1 = textureSampleLevel(t0, filtered, vec2<f32>(off0.x, top), 0.0).g;
        let bottom = search_y_down(off1.zw, off2.w);
        let d = abs(round(m.ww * vec2<f32>(top, bottom) - pix.yy));
        let e2 = textureSampleLevel(t0, filtered, vec2<f32>(off0.x, bottom), 0.0, vec2<i32>(0, 1)).g;
        var w = area(sqrt(d), e1, e2);
        w = corner_v(w, vec4<f32>(uv.x, top, uv.x, bottom), d);
        weights = vec4<f32>(weights.xy, w);
    }
    return weights;
}

@fragment
fn smaa_blend(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let m = post.metrics;
    let uv = pos.xy * m.xy;
    let off = m.xyxy * vec4<f32>(1.0, 0.0, 0.0, 1.0) + uv.xyxy;
    let here = textureSampleLevel(t1, filtered, uv, 0.0);
    // Right, top, left and bottom.
    let a = vec4<f32>(
        textureSampleLevel(t1, filtered, off.xy, 0.0).a,
        textureSampleLevel(t1, filtered, off.zw, 0.0).g,
        here.z,
        here.x,
    );
    if dot(a, vec4<f32>(1.0)) < 1e-5 {
        return textureSampleLevel(t0, filtered, uv, 0.0);
    }
    let h = max(a.x, a.z) > max(a.y, a.w);
    var offset = vec4<f32>(0.0, a.y, 0.0, a.w);
    var weight = a.yw;
    if h {
        offset = vec4<f32>(a.x, 0.0, a.z, 0.0);
        weight = a.xz;
    }
    weight /= dot(weight, vec2<f32>(1.0));
    let coords = offset * vec4<f32>(m.xy, -m.xy) + uv.xyxy;
    let colour = weight.x * textureSampleLevel(t0, filtered, coords.xy, 0.0)
        + weight.y * textureSampleLevel(t0, filtered, coords.zw, 0.0);
    return vec4<f32>(colour.rgb, 1.0);
}
