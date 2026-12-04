// FXAA after the quality form of FXAA 3.11 by Timothy Lottes. t0 is the picture.

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn luma_at(uv: vec2<f32>) -> f32 {
    return luma(textureSampleLevel(t0, filtered, uv, 0.0).rgb);
}

fn luma_by(uv: vec2<f32>, x: f32, y: f32) -> f32 {
    return luma_at(uv + vec2<f32>(x, y) * post.metrics.xy);
}

@fragment
fn fxaa(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let rcp = post.metrics.xy;
    let uv = pos.xy * rcp;
    let colour = textureSampleLevel(t0, filtered, uv, 0.0);
    let luma_m = luma(colour.rgb);
    var luma_s = luma_by(uv, 0.0, 1.0);
    let luma_e = luma_by(uv, 1.0, 0.0);
    var luma_n = luma_by(uv, 0.0, -1.0);
    let luma_w = luma_by(uv, -1.0, 0.0);

    let range_max = max(max(luma_n, luma_w), max(luma_e, max(luma_s, luma_m)));
    let range_min = min(min(luma_n, luma_w), min(luma_e, min(luma_s, luma_m)));
    let range = range_max - range_min;
    if range < max(0.0312, range_max * 0.125) {
        return colour;
    }

    let luma_nw = luma_by(uv, -1.0, -1.0);
    let luma_se = luma_by(uv, 1.0, 1.0);
    let luma_ne = luma_by(uv, 1.0, -1.0);
    let luma_sw = luma_by(uv, -1.0, 1.0);

    let luma_ns = luma_n + luma_s;
    let luma_we = luma_w + luma_e;
    let luma_nese = luma_ne + luma_se;
    let luma_nwne = luma_nw + luma_ne;
    let luma_nwsw = luma_nw + luma_sw;
    let luma_swse = luma_sw + luma_se;
    let edge_horz = abs(-2.0 * luma_w + luma_nwsw) + abs(-2.0 * luma_m + luma_ns) * 2.0
        + abs(-2.0 * luma_e + luma_nese);
    let edge_vert = abs(-2.0 * luma_s + luma_swse) + abs(-2.0 * luma_m + luma_we) * 2.0
        + abs(-2.0 * luma_n + luma_nwne);
    let horz_span = edge_horz >= edge_vert;

    var length_sign = rcp.x;
    if horz_span {
        length_sign = rcp.y;
    } else {
        luma_n = luma_w;
        luma_s = luma_e;
    }
    let subpix_a = (luma_ns + luma_we) * 2.0 + luma_nwsw + luma_nese;
    let subpix_b = subpix_a / 12.0 - luma_m;
    let gradient_n = luma_n - luma_m;
    let gradient_s = luma_s - luma_m;
    var luma_nn = luma_n + luma_m;
    let luma_ss = luma_s + luma_m;
    let pair_n = abs(gradient_n) >= abs(gradient_s);
    let gradient = max(abs(gradient_n), abs(gradient_s));
    if pair_n {
        length_sign = -length_sign;
    }
    let subpix_c = saturate(abs(subpix_b) / range);

    // Walk along the edge to both of its ends.
    var pos_b = uv;
    var off_np = vec2<f32>(0.0, rcp.y);
    if horz_span {
        off_np = vec2<f32>(rcp.x, 0.0);
        pos_b.y += length_sign * 0.5;
    } else {
        pos_b.x += length_sign * 0.5;
    }
    var pos_n = pos_b - off_np;
    var pos_p = pos_b + off_np;
    if !pair_n {
        luma_nn = luma_ss;
    }
    let gradient_scaled = gradient * 0.25;
    let luma_mm = luma_m - luma_nn * 0.5;
    var end_n = luma_at(pos_n) - luma_nn * 0.5;
    var end_p = luma_at(pos_p) - luma_nn * 0.5;
    var done_n = abs(end_n) >= gradient_scaled;
    var done_p = abs(end_p) >= gradient_scaled;
    var steps = array<f32, 7>(1.5, 2.0, 2.0, 2.0, 2.0, 4.0, 8.0);
    for (var i = 0; i < 7; i++) {
        if done_n && done_p {
            break;
        }
        if !done_n {
            pos_n -= off_np * steps[i];
            end_n = luma_at(pos_n) - luma_nn * 0.5;
            done_n = abs(end_n) >= gradient_scaled;
        }
        if !done_p {
            pos_p += off_np * steps[i];
            end_p = luma_at(pos_p) - luma_nn * 0.5;
            done_p = abs(end_p) >= gradient_scaled;
        }
    }

    var dst_n = uv.y - pos_n.y;
    var dst_p = pos_p.y - uv.y;
    if horz_span {
        dst_n = uv.x - pos_n.x;
        dst_p = pos_p.x - uv.x;
    }
    let below = luma_mm < 0.0;
    let good_n = (end_n < 0.0) != below;
    let good_p = (end_p < 0.0) != below;
    let good = select(good_p, good_n, dst_n < dst_p);
    let offset = select(0.0, 0.5 - min(dst_n, dst_p) / (dst_n + dst_p), good);
    let subpix_f = (-2.0 * subpix_c + 3.0) * subpix_c * subpix_c;
    let shift = max(offset, subpix_f * subpix_f * 0.75) * length_sign;

    var at = uv;
    if horz_span {
        at.y += shift;
    } else {
        at.x += shift;
    }
    return vec4<f32>(textureSampleLevel(t0, filtered, at, 0.0).rgb, 1.0);
}
