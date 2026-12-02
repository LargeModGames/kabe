// Colour Fields: Drift. Large soft folds of accent light drape like silk across the plain
// background, with a crest of foreground light on the strongest ones. The upper left stays quiet.

const TAU: f32 = 6.2831853;
// The place in the noise that the picture shows. This one drapes well at 10 s.
const SEED: vec2<f32> = vec2<f32>(37.0, 7.6);
// Where the light starts and where it is full, as parts of the way from the upper left
// corner to the lower right one.
const QUIET: f32 = 0.47;
const FULL: f32 = 0.91;

// An integer hash (lowbias32): the same bits on every GPU.
fn hash(x: u32) -> u32 {
    var h = x;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return h ^ (h >> 16u);
}

// The share of one lattice corner. The four bytes of its hash are two gradients, so one
// lookup gives two noise values that do not follow each other.
fn corner(cell: vec2<i32>, offset: vec2<f32>) -> vec2<f32> {
    let c = vec2<u32>(cell);
    let h = hash(c.x + 0x9e3779b9u * c.y);
    let bytes = vec4<u32>(h, h >> 8u, h >> 16u, h >> 24u) & vec4<u32>(255u);
    let g = vec4<f32>(bytes) / 127.5 - 1.0;
    return vec2<f32>(dot(g.xy, offset), dot(g.zw, offset));
}

// Simplex noise with two values. It sums three corners of a triangle lattice, so it is
// cheaper than a square lattice and shows no rows or columns. The factor 0.6 makes its
// swells as large as those of a square lattice with cells of one unit.
fn noise2(p: vec2<f32>) -> vec2<f32> {
    let skew = 0.36602540;
    let unskew = 0.21132487;
    let x = 0.6 * p;
    let i = floor(x + (x.x + x.y) * skew);
    let a = x - i + (i.x + i.y) * unskew;
    let middle = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), a.x > a.y);
    let b = a - middle + unskew;
    let c = a - 1.0 + 2.0 * unskew;
    let h = max(0.5 - vec3<f32>(dot(a, a), dot(b, b), dot(c, c)), vec3<f32>(0.0));
    let w = h * h * h * h;
    let cell = vec2<i32>(i);
    let first = w.x * corner(cell, a);
    let second = w.y * corner(cell + vec2<i32>(middle), b);
    let third = w.z * corner(cell + vec2<i32>(1, 1), c);
    // The sum of the three corners stays under about 0.01; this brings it to about -1 to 1.
    return 100.0 * (first + second + third);
}

// Two octaves of noise2. The second one is turned, so the lattices do not line up.
fn fbm2(p: vec2<f32>) -> vec2<f32> {
    let turn = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    return noise2(p) + 0.30 * noise2(turn * p * 1.9 + 7.3);
}

// A point on the unit circle. The phase is a part of one turn.
fn circle(phase: f32) -> vec2<f32> {
    let a = TAU * phase;
    return vec2<f32>(cos(a), sin(a));
}

// A soft round mass, 1 at its centre.
fn lobe(p: vec2<f32>, centre: vec2<f32>, radius: f32) -> f32 {
    let d = (p - centre) / radius;
    return exp(-dot(d, d));
}

// How many times a hand turns in the hour: its own count times the speed of the manifest,
// rounded to a whole number. A whole number of turns keeps the picture at 3600 s the same as
// at 0 s. A speed below 1 counts as 1. The comments in this file give each count and each
// time for speed 1.
fn hourly(count: f32) -> f32 {
    return round(count * max(1.0, f32(speed)));
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let res = kabe.resolution;
    // One unit is the height of a 16:9 screen of the same area, so a tall or a wide screen
    // shows folds of the same size.
    let unit = 0.75 * sqrt(res.x * res.y);
    let p = (frag_coord - 0.5 * res) / unit;
    let half = 0.5 * res / unit;

    // The clock. The slow hand turns once in the hour and carries the whole field round a
    // circle. The two warps sway 5 and 11 times in the hour, so the picture at 3600 s is
    // the one at 0 s.
    let hand = circle(fract(hourly(1.0) * kabe.time / 3600.0));
    let sway = circle(fract(hourly(5.0) * kabe.time / 3600.0));
    let ripple = circle(fract(hourly(11.0) * kabe.time / 3600.0));
    let n = p + SEED + 0.35 * hand;

    // Two steps of warp: the second one is read in the space that the first one bent, so
    // the folds drape and turn like cloth. f.x shapes the folds, f.y places the crest. The
    // first warp has one octave only: a second one there changes almost nothing.
    let w1 = noise2(n * 0.85 + 0.30 * sway);
    let w2 = fbm2(n * 0.90 + 0.55 * w1 + vec2<f32>(1.7, 9.2) + 0.22 * ripple);
    let f = fbm2(n * 0.72 + 0.74 * w2);

    // Two masses on the lit side gather the folds into a body. They circle with the hand.
    let s = p + 0.18 * w1 + 0.14 * w2;
    let mass = lobe(s, half * vec2<f32>(0.50, 0.50) + 0.06 * hand, 0.50)
        + 0.8 * lobe(s, half * vec2<f32>(0.20, -0.65) - 0.06 * hand, 0.38);

    // The light grows along the diagonal from the upper left corner, so that side stays
    // quiet on every screen shape. Its edge bends a little with the warps.
    let along = dot(p + half, half) / (2.0 * dot(half, half));
    let room = smoothstep(QUIET, FULL, along + 0.05 * w1.x + 0.03 * w2.y);

    // The wide ramp keeps every fold soft; the masses lift it where the body is.
    let fold = smoothstep(-0.95, 1.45, f.x + 0.38 * (min(mass, 1.0) - 0.40));
    let glow = room * fold * sqrt(fold);

    // The foreground is a crest on the strongest folds, where f.y is high: pale on a dark
    // ground, deep on a light one.
    let crest = room * smoothstep(0.35, 0.85, fold) * smoothstep(-0.4, 0.9, f.y);

    // On a dark ground the colours mix as light (in linear values), so the folds glow. On a
    // light ground they mix as paint (in display values), so the colour stays clean.
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let dark = smoothstep(-0.15, 0.15, dot(foreground - background, luma));
    let g = vec3<f32>(mix(1.0, 2.2, dark));
    let ground = pow(background, g);
    let light = pow(accent, g);
    let ink = pow(foreground, g);
    var lin = mix(ground, light, mix(0.80, 0.52, dark) * glow);
    lin = mix(lin, ink, mix(0.35, 0.52, dark) * crest);
    var col = pow(lin, 1.0 / g);

    // A static dither of one step, so the slow gradients do not band on 8-bit output.
    let d = hash(u32(frag_coord.x) + 0x9e3779b9u * u32(frag_coord.y));
    let tri = f32(d & 0xffffu) + f32(d >> 16u);
    col = col + (tri / 65535.0 - 1.0) / 255.0;
    return vec4<f32>(col, 1.0);
}
