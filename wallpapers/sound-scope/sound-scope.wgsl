// Sound: Scope. The waveform of the sound the computer plays as the trace of an oscilloscope
// with a phosphor screen: one glowing line from edge to edge over a dotted middle line. With
// no sound the trace is a faint level line.

// A full swing of the wave, as a part of the height of the picture.
const REACH: f32 = 0.33;

// The waveform at u, from -1 to 1. Three taps over five samples take away the finest
// ripple, as the amplifier of a tube does, so the trace is one clean line.
fn wave(u: f32) -> f32 {
    let texel = 1.0 / 512.0;
    let at = vec2<f32>(clamp(u, 2.0 * texel, 1.0 - 2.0 * texel), 0.75);
    let side = vec2<f32>(1.2 * texel, 0.0);
    let a = textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, at - side, 0.0).r;
    let b = textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, at, 0.0).r;
    let c = textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, at + side, 0.0).r;
    return 2.0 * (0.3125 * (a + c) + 0.375 * b) - 1.0;
}

// The waveform with all but its slow swing taken away, for the halo: the mean of the ten
// samples around u. The taps are one sample apart, so each sample has the same weight.
fn swing(u: f32) -> f32 {
    let texel = 1.0 / 512.0;
    let at = vec2<f32>(clamp(u, 5.0 * texel, 1.0 - 5.0 * texel), 0.75);
    var sum = 0.0;
    for (var i = -4; i <= 4; i++) {
        let aside = vec2<f32>(f32(i) * texel, 0.0);
        sum += textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, at + aside, 0.0).r;
    }
    return 2.0 * sum / 9.0 - 1.0;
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
// wave is `reach` pixels. `lw` is the width of a line and `soft` the size of the glow.
fn beam(p: vec2<f32>, width: f32, centre: f32, reach: f32, lw: f32, soft: f32) -> vec2<f32> {
    let u = p.x / width;
    // Far above and below the trace there is no light to work out.
    if (u < 0.0 || u > 1.0 || abs(p.y - centre) > reach + 80.0 * soft) {
        return vec2<f32>(0.0);
    }
    let du = 1.0 / width;
    let before = centre - reach * wave(u - du);
    let here = centre - reach * wave(u);
    let after = centre - reach * wave(u + du);
    let at = vec2<f32>(0.0, p.y);
    let d = min(
        to_segment(at, vec2<f32>(-1.0, before), vec2<f32>(0.0, here)),
        to_segment(at, vec2<f32>(0.0, here), vec2<f32>(1.0, after)),
    );
    // A beam that moves fast up or down is fainter, as on a real tube.
    let slope = 0.5 * (after - before);
    let slow = pow(1.0 / sqrt(1.0 + slope * slope), 0.55);
    let near = d / (2.6 * max(soft, lw));
    // The wide halo lies above and below the slow swing of the wave.
    let far = abs(p.y - centre + reach * swing(u));
    let glow = 0.62 * mix(1.0, slow, 0.5) * exp(-near * near) + 0.24 * exp(-far / (13.0 * soft));
    return vec2<f32>(slow * inside(d - 0.9 * lw), glow);
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    // The scope keeps to the part of the picture that no bar of the system covers.
    let size = kabe.area.zw - kabe.area.xy;
    let p = frag_coord - kabe.area.xy;
    let unit = min(size.y, size.x / 1.2);
    let lw = 1.25 * max(1.0, pow(kabe.resolution.y / 1080.0, 0.7));
    // The glow grows with the picture, a little slower than it.
    let soft = 1.25 * max(pow(unit / 720.0, 0.8), 0.3);
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let dark = smoothstep(-0.15, 0.15, dot(foreground - background, luma));

    // The middle line: a dot at every fiftieth of the height.
    let gap = 0.02 * unit;
    let to_dot = length(vec2<f32>((fract(p.x / gap) - 0.5) * gap, p.y - 0.5 * size.y));
    let dots = 0.3 * inside(to_dot - 0.72 * lw);

    // The beam is turned down while there is no sound.
    let on = mix(0.5, 1.0, smoothstep(0.0, 0.25, kabe.audio_att.w));
    let light = on * beam(p, size.x, 0.5 * size.y, REACH * unit, lw, soft);

    // On a dark ground the beam mixes as light (in linear values), so it glows. On a light
    // ground it mixes as paint (in display values), so the colour stays clean.
    let g = vec3<f32>(mix(1.0, 2.2, dark));
    let pale = pow(foreground, g);
    let hot = pow(accent, g);
    var lin = mix(pow(background, g), pale, dots * mix(1.3, 1.0, dark));
    lin = mix(lin, hot, min(light.y * mix(0.55, 1.0, dark), 1.0));
    lin = mix(lin, mix(hot, pale, 0.55), light.x);
    var col = pow(lin, 1.0 / g);

    // A static dither of one step, so the halo does not band on 8-bit output.
    let h = hash(u32(frag_coord.x) + 0x9e3779b9u * u32(frag_coord.y));
    let tri = f32(h & 0xffffu) + f32(h >> 16u);
    col = col + (tri / 65535.0 - 1.0) / 255.0;
    return vec4<f32>(col, 1.0);
}
