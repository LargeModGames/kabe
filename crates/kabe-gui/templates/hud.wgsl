// This start of a wallpaper is free of copyright (CC0 1.0). Your wallpaper can have the
// licence that you want.

// A quiet ground for a head-up display: a thin ring around the centre and an arc that
// turns. The clock and the date are text lines of the manifest.

const TAU = 6.28318531;

// The coverage of a line of width w at distance d, both in pixels.
fn stroke(d: f32, w: f32) -> f32 {
    return clamp(0.5 * w + 0.5 - abs(d), 0.0, 1.0);
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    // The part of the picture that no bar of the system covers, such as the taskbar.
    let lo = kabe.area.xy;
    let hi = kabe.area.zw;
    let unit = 0.5 * min(hi.x - lo.x, hi.y - lo.y);
    let v = frag_coord - 0.5 * (lo + hi);
    let r = length(v);
    // A whole number of turns in the hour: no jump when the time starts again.
    let turn = kabe.time / 3600.0 * round(12.0 * max(1.0, f32(speed)));
    let angle = fract(atan2(v.x, -v.y) / TAU + 1.0 - turn);
    let ring = stroke(r - 0.62 * unit, 1.0);
    let arc = stroke(r - 0.68 * unit, 2.0) * step(angle, 0.25);
    let colour = mix(mix(background, foreground, 0.35 * ring), accent, arc);
    return vec4<f32>(colour, 1.0);
}
