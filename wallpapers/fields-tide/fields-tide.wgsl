// Long, nearly level veils of light across the lower part of the picture, like a sea in a
// long exposure. The background is the ground, accent and foreground are the lights in it.

const TAU: f32 = 6.2831853;
// Where in its hour the picture starts.
const START: f32 = 1.0 / 6.0;
// The place in the noise that the picture shows.
const SEED: vec2<f32> = vec2<f32>(13.7, 4.1);

fn hash22(p: vec2<f32>) -> vec2<f32> {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yz) * q.zy);
}

fn gnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = dot(hash22(i) * 2.0 - 1.0, f);
    let b = dot(hash22(i + vec2<f32>(1.0, 0.0)) * 2.0 - 1.0, f - vec2<f32>(1.0, 0.0));
    let c = dot(hash22(i + vec2<f32>(0.0, 1.0)) * 2.0 - 1.0, f - vec2<f32>(0.0, 1.0));
    let d = dot(hash22(i + vec2<f32>(1.0, 1.0)) * 2.0 - 1.0, f - vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// One octave of smooth noise, about -1 to 1. The veils are broad, so one is enough.
fn field(p: vec2<f32>) -> f32 {
    return 2.9 * gnoise(p);
}

// A point on a circle that closes k times in the hour at speed 1, and more often at a higher
// speed of the manifest. The count is rounded to a whole number, so the picture at 3600 s is
// the picture at 0 s. A speed below 1 counts as 1. The comments in this file give each count
// and each time for speed 1.
fn orbit(k: f32, shift: f32) -> vec2<f32> {
    let count = round(k * max(1.0, f32(speed)));
    let a = TAU * (fract(count * kabe.time / 3600.0) + count * START) + shift;
    return vec2<f32>(cos(a), sin(a));
}

struct Veil {
    // The bright band just below the upper limit.
    crest: f32,
    // The crest and a thin rest of light that stays below it.
    body: f32,
}

// How far a point lies below the upper limit of one veil. The limit is a level line that
// bends over long waves. The sway moves the veil along it, so the veils slide past each other.
fn depth_below(s: vec2<f32>, y: f32, swell: f32, row: f32, sway: vec2<f32>) -> f32 {
    let bend = field(vec2<f32>(0.55 * s.x, row + 0.5 * s.y) + vec2<f32>(0.20, 0.08) * sway);
    return y - swell * bend;
}

// One veil of light from its depth below the upper limit: it rises softly at the limit and
// thins out with depth.
fn veil(depth: f32, soft: f32, reach: f32) -> Veil {
    let rise = smoothstep(-soft, soft, depth);
    // The depth with a round start, so the veil has no crease along its limit.
    let below = 0.5 * (depth + sqrt(depth * depth + soft * soft));
    let crest = rise * exp(-below / reach);
    return Veil(crest, mix(rise, crest, 0.93));
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let res = kabe.resolution;
    // The height from the bottom, 1 at the top of a wide screen. On a tall screen the veils
    // keep closer to the bottom, so they stay long and thin.
    let height = (res.y - frag_coord.y) / sqrt(res.y * min(res.x, res.y));
    // The short side is the unit, so a tall screen still sees the veils bend.
    let p = (frag_coord - 0.5 * res) / min(res.x, res.y);
    let n = p + SEED;

    // The slow hand: one warp of the whole picture that folds once in the hour.
    let w = vec2<f32>(
        field(n * vec2<f32>(0.65, 0.9) + vec2<f32>(3.1, 1.7) + 0.40 * orbit(1.0, 0.0)),
        field(n * vec2<f32>(0.65, 0.9) + vec2<f32>(8.4, 5.2) + 0.40 * orbit(1.0, 1.9)));
    let s = n + vec2<f32>(0.30, 0.10) * w;

    // The tide: all veils rise and fall a little, once in the hour. The warp lifts them in places.
    let tide = 0.02 * orbit(1.0, 2.4).y;
    let y = 1.0 - height + tide + 0.05 * w.y;

    // The upper limit of a veil is tighter in some places along its length and looser in others.
    let soft_x = smoothstep(-0.8, 0.8, w.x);
    let soft_y = smoothstep(-0.8, 0.8, w.y);
    let v1 = veil(depth_below(s, y - 0.58, 0.14, 2.3, orbit(5.0, 0.0)), 0.13, 0.10);
    let v2 = veil(depth_below(s, y - 0.68, 0.09, 7.9, orbit(7.0, 2.1)), mix(0.035, 0.10, soft_x), 0.10);
    let v3 = veil(depth_below(s, y - 0.79, 0.09, 13.1, orbit(5.0, 4.0)), mix(0.10, 0.035, soft_y), 0.10);
    let v4 = veil(depth_below(s, y - 0.91, 0.09, 19.6, orbit(7.0, 5.3)), mix(0.11, 0.06, soft_x), 0.14);

    // Each veil is strong in some places along its length and fades out in others.
    let a1 = 0.08 + 0.27 * smoothstep(-0.7, 0.7, w.x);
    let a2 = 0.28 + 0.55 * smoothstep(-0.7, 0.7, -w.y);
    let a3 = 0.30 + 0.55 * smoothstep(-0.7, 0.7, -w.x);
    let a4 = 0.34 + 0.50 * smoothstep(-0.7, 0.7, w.y);
    // The veils add like light: each one covers part of what is left.
    let glow = 1.0 - (1.0 - a1 * v1.body) * (1.0 - a2 * v2.body)
        * (1.0 - a3 * v3.body) * (1.0 - a4 * v4.body);

    // The second light lies in the crests of the two middle veils, most where they meet.
    let pale = smoothstep(0.10, 1.0, a2 * v2.crest + a3 * v3.crest);

    // Light adds on a dark ground, colour soaks into a light one.
    let lum = vec3<f32>(0.2126, 0.7152, 0.0722);
    let dark = smoothstep(-0.15, 0.15, dot(foreground - background, lum));
    let g = vec3<f32>(mix(1.0, 2.2, dark));
    var lin = mix(pow(background, g), pow(accent, g), mix(0.85, 0.44, dark) * glow);
    lin = mix(lin, pow(foreground, g), mix(0.20, 0.30, dark) * pale);
    var col = pow(lin, 1.0 / g);

    // A still grain, so the soft fields show no steps on an 8-bit screen.
    let d = hash22(frag_coord + 0.5);
    col = col + (d.x + d.y - 1.0) / 255.0;
    return vec4<f32>(col, 1.0);
}
