// This start of a wallpaper is free of copyright (CC0 1.0). Your wallpaper can have the
// licence that you want.

// kabe calls main_image for each pixel. frag_coord is the pixel, counted from the top left.
// kabe.time is the time in seconds, and it starts again at 0 after an hour. The values of
// the manifest (background, accent, speed) are constants here.

const TAU = 6.28318531;

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let uv = frag_coord / kabe.resolution;
    // A whole number of turns in the hour: no jump when the time starts again.
    let turn = kabe.time / 3600.0 * round(10.0 * max(1.0, f32(speed)));
    let wave = 0.5 + 0.5 * sin(TAU * (uv.x + turn));
    let colour = mix(background, accent, 0.35 * wave * uv.y);
    return vec4<f32>(colour, 1.0);
}
