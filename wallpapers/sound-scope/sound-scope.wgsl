// Sound: Scope. The waveform of the sound the computer plays as the trace of an oscilloscope
// with a phosphor screen: one glowing line from edge to edge over a dotted middle line. With
// no sound the trace is a faint level line with no glow.

// A full swing of the wave, as a part of the height of the picture.
const REACH: f32 = 0.33;
// The value of the waveform row that stands for no sound: the byte 128.
const ZERO: f32 = 128.0 / 255.0;

// The halo follows the waveform with all but its slow swing taken away: a mean of the
// thirteen samples around u, with the most weight in the middle. The taps are one sample
// apart, so the mean does not change with the place between two samples.
fn swing(u: f32) -> f32 {
    let texel = 1.0 / 512.0;
    let at = vec2<f32>(clamp(u, 7.0 * texel, 1.0 - 7.0 * texel), 0.75);
    var sum = 0.0;
    for (var i = -6; i <= 6; i++) {
        let weight = 0.5 + 0.5 * cos(3.14159265 * f32(i) / 7.0);
        let aside = vec2<f32>(f32(i) * texel, 0.0);
        sum += weight * textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, at + aside, 0.0).r;
    }
    return 2.0 * (sum / 7.0 - ZERO);
}

// The trace between four samples, a part f of the way from the second to the third: a
// smooth curve (a cubic B-spline) with no corner at a sample.
fn curve(a: f32, b: f32, c: f32, d: f32, f: f32) -> f32 {
    let f2 = f * f;
    let f3 = f2 * f;
    let g = 1.0 - f;
    return (g * g * g * a
        + (3.0 * f3 - 6.0 * f2 + 4.0) * b
        + (-3.0 * f3 + 3.0 * f2 + 3.0 * f + 1.0) * c
        + f3 * d) / 6.0;
}

// Coverage of the inside of an edge at the signed distance d in pixels.
fn inside(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}

fn to_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / dot(ab, ab), 0.0, 1.0);
    return length(p - a - t * ab);
}

// An integer hash (lowbias32): the same bits on every GPU.
fn hash(x: u32) -> u32 {
    var h = x;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return h ^ (h >> 16u);
}

// The beam at the pixel p: x is the sharp line and y the glow around it, both from 0 to 1.
// The trace runs over `width` pixels around the height `centre`, and a full swing of the
// wave is `reach` pixels. `lw` is the width of the line and `soft` the size of the glow.
fn beam(p: vec2<f32>, width: f32, centre: f32, reach: f32, lw: f32, soft: f32) -> vec2<f32> {
    let u = p.x / width;
    // Far above and below the trace there is no light to work out.
    if (u < 0.0 || u > 1.0 || abs(p.y - centre) > reach + 80.0 * soft) {
        return vec2<f32>(0.0);
    }
    // The eight samples around this column. Each one is mixed with its two neighbours,
    // which takes away the finest ripple, as the amplifier of a tube does.
    let place = u * 512.0 - 0.5;
    let first = i32(floor(place)) - 3;
    var raw: array<f32, 8>;
    for (var i = 0; i < 8; i++) {
        raw[i] = textureLoad(kabe_audio_texture, vec2<i32>(clamp(first + i, 0, 511), 1), 0).r;
    }
    var even: array<f32, 6>;
    for (var i = 0; i < 6; i++) {
        even[i] = 2.0 * (0.25 * raw[i] + 0.5 * raw[i + 1] + 0.25 * raw[i + 2] - ZERO);
    }
    // The height of the trace in this column and in the columns beside it.
    let step = 512.0 / width;
    var heights: array<f32, 3>;
    for (var i = 0; i < 3; i++) {
        let x = fract(place) + f32(i - 1) * step;
        let k = clamp(i32(floor(x)), -1, 1);
        let wave = curve(even[k + 1], even[k + 2], even[k + 3], even[k + 4], x - f32(k));
        heights[i] = centre - reach * wave;
    }
    let at = vec2<f32>(0.0, p.y);
    let d = min(
        to_segment(at, vec2<f32>(-1.0, heights[0]), vec2<f32>(0.0, heights[1])),
        to_segment(at, vec2<f32>(0.0, heights[1]), vec2<f32>(1.0, heights[2])),
    );
    // A beam that moves fast up or down is fainter, as on a real tube.
    let slope = 0.5 * (heights[2] - heights[0]);
    let slow = pow(1.0 / sqrt(1.0 + slope * slope), 0.55);
    let near = d / (2.6 * max(soft, lw));
    // The wide halo lies above and below the slow swing of the wave.
    let far = abs(p.y - centre + reach * swing(u));
    let glow = 0.62 * exp(-near * near) + 0.24 * exp(-far / (13.0 * soft));
    return vec2<f32>(slow * inside(d - 0.72 * lw), glow);
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    // The scope keeps to the part of the picture that no bar of the system covers.
    let size = kabe.area.zw - kabe.area.xy;
    let p = frag_coord - kabe.area.xy;
    let unit = min(size.y, size.x / 1.2);
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let dark = smoothstep(-0.15, 0.15, dot(foreground - background, luma));
    // A line on a light ground is paint and not light, so it is wider there.
    let lw = mix(1.7, 1.0, dark) * 1.25 * max(1.0, pow(kabe.resolution.y / 1080.0, 0.7));
    // The glow grows with the picture, a little slower than it.
    let soft = 1.25 * max(pow(unit / 720.0, 0.8), 0.3);
    let light = beam(p, size.x, 0.5 * size.y, REACH * unit, lw, soft);

    // With no sound the glow is off and the line is faint, like the bars at rest.
    let on = smoothstep(0.0, 0.25, kabe.audio_att.w);
    let line = light.x * mix(mix(0.4, 0.13, dark), 1.0, on);
    let glow = light.y * on;

    // The middle line: a row of dots, with no dot where the trace lies on it. At rest
    // the trace is the middle line, so the dots come with the sound.
    let gap = max(0.02 * unit, 10.0);
    let to_dot = length(vec2<f32>((fract(p.x / gap) - 0.5) * gap, p.y - 0.5 * size.y));
    let dots = 0.4 * on * inside(to_dot - gap / 14.0) * (1.0 - light.x);

    // On a dark ground the beam mixes as light (in linear values), so it glows. On a light
    // ground it mixes as paint (in display values), so the colour stays clean.
    let g = vec3<f32>(mix(1.0, 2.2, dark));
    let pale = pow(foreground, g);
    let hot = pow(accent, g);
    var lin = mix(pow(background, g), pale, dots * mix(1.3, 1.0, dark));
    lin = mix(lin, hot, min(glow * mix(0.85, 1.0, dark), 1.0));
    lin = mix(lin, mix(hot, pale, 0.55), line);
    var col = pow(lin, 1.0 / g);

    // A static dither of one step, so the halo does not band on 8-bit output.
    let h = hash(u32(frag_coord.x) + 0x9e3779b9u * u32(frag_coord.y));
    let tri = f32(h & 0xffffu) + f32(h >> 16u);
    col = col + (tri / 65535.0 - 1.0) / 255.0;
    return vec4<f32>(col, 1.0);
}
