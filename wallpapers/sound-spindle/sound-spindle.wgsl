// Sound: Spindle. The spectrum of the sound the computer plays as bars with round ends
// that grow up and down from the middle line, with the bass in the middle and the treble
// at both sides. With no sound the bars are a row of dots.

// The part of the spectrum row that the bars show: 45 Hz to 14 kHz.
const LOW: f32 = 0.117;
const HIGH: f32 = 0.948;

fn spectrum(u: f32) -> f32 {
    return textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, vec2<f32>(u, 0.25), 0.0).r;
}

// The length of bar `index` of `count`, from 0 to 1: the mean of its part of the spectrum.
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
    // The bars keep to the part of the picture that no bar of the system covers.
    let size = kabe.area.zw - kabe.area.xy;
    let q = frag_coord - kabe.area.xy - 0.5 * size;
    let unit = min(size.y, size.x / 1.2);
    let half = 0.5 * size.x - 0.04 * unit;
    // A bar and its gap are 2.1 percent of the height wide, so a wider screen has more bars.
    // The step from bar to bar is a whole number of pixels, so every bar looks the same.
    let wanted = max(round(0.021 * unit), 2.0);
    let count = clamp(floor(half / wanted), 12.0, 96.0);
    let pitch = min(wanted, max(floor(half / count), 2.0));
    let x = abs(q.x) / pitch;
    let index = floor(x);
    var col = background;
    if (index < count) {
        let most = 0.36 * unit;
        let h = level(index, count);
        let radius = max(0.27 * pitch, 1.0);
        let beyond = max(abs(q.y) - most * h, 0.0);
        let d = length(vec2<f32>((x - index - 0.5) * pitch, beyond)) - radius;
        // A bar is in the foreground near the middle line and in the accent toward its ends.
        let ink = mix(foreground, accent, smoothstep(0.12, 0.7, abs(q.y) / most));
        // The row is faint while it rests.
        let strength = mix(0.4, 0.94, smoothstep(0.0, 0.05, h));
        col = mix(col, ink, strength * inside(d));
    }
    return vec4<f32>(col, 1.0);
}
