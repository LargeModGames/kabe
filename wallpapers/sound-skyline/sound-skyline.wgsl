// Sound: Skyline. The spectrum of the sound the computer plays as a row of solid bars that
// stand on the lower edge, from the bass on the left to the treble on the right. With no
// sound the bars lie flat.

// The part of the spectrum row that the bars show: 45 Hz to 14 kHz.
const LOW: f32 = 0.117;
const HIGH: f32 = 0.948;

fn spectrum(u: f32) -> f32 {
    return textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, vec2<f32>(u, 0.25), 0.0).r;
}

// The height of bar `index` of `count`, from 0 to 1: the mean of its part of the spectrum.
// The loudest part of the music sits near 0.7 in the row, and a quiet part is pressed down,
// so the picture has peaks and valleys.
fn level(index: f32, count: f32) -> f32 {
    let step = (HIGH - LOW) / count;
    let first = LOW + index * step;
    var sum = 0.0;
    for (var i = 0; i < 4; i++) {
        sum += spectrum(first + (f32(i) + 0.5) * 0.25 * step);
    }
    return pow(clamp(0.25 * sum / 0.74, 0.0, 1.0), 1.5);
}

// Coverage of the inside of an edge at the signed distance d in pixels.
fn inside(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    // The bars keep to the part of the picture that no bar of the system covers, so they
    // stand on a taskbar and not behind it.
    let size = kabe.area.zw - kabe.area.xy;
    let p = frag_coord - kabe.area.xy;
    let unit = min(size.y, size.x / 1.2);
    let span = size.x - 0.08 * unit;
    // A bar and its gap are 3 percent of the height wide, so a wider screen has more bars.
    // Both are a whole number of pixels, so every bar has the same sharp edges.
    let count = clamp(round(span / (0.030 * unit)), 16.0, 128.0);
    let pitch = max(floor(span / count), 2.0);
    let width = max(round(0.62 * pitch), 1.0);
    let left = floor(0.5 * (size.x - count * pitch) + 0.5 * (pitch - width));
    let index = floor((p.x - left) / pitch);
    var col = background;
    if (index >= 0.0 && index < count) {
        // On a tall screen the bars take more of the width than of the height.
        let most = min(0.5 * size.y, 0.75 * size.x);
        let h = level(index, count);
        // A bar at rest is a low block.
        let top = max(most * h, max(2.0, round(0.004 * unit)));
        let along = p.x - left - index * pitch;
        let up = size.y - p.y;
        let cover = inside(-along) * inside(along - width) * inside(up - top);
        // The upper half of the range is in the accent, so only a loud bar reaches it.
        let ink = mix(foreground, accent, smoothstep(0.42, 0.9, up / most));
        // The row is faint while it rests.
        let strength = mix(0.4, 0.94, smoothstep(0.0, 0.05, h));
        col = mix(col, ink, strength * cover);
    }
    return vec4<f32>(col, 1.0);
}
