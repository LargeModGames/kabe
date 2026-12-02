// Window Light: Leaf Light.
// A tree outside the window fills the sun patch on the wall with pools of light, images of the
// sun of many sizes and soft masses of leaf shade. The nearer a thing is to the wall, the
// crisper its shadow: the window frame is crisp, the branches far out are soft.

const TAU: f32 = 6.2831853;

// The step between shade and sun, as a change of brightness on the screen. On a light theme
// the sun is the background itself and the shade a smaller step below it.
const TONE_STEP: f32 = 0.085;
const TONE_STEP_LIGHT: f32 = 0.06;

// The window, measured in the side wall: depth from this wall and height, in picture heights.
const WINDOW_NEAR: f32 = 0.1;
const WINDOW_FAR: f32 = 0.62;
const WINDOW_SILL: f32 = 0.36;
const WINDOW_TOP: f32 = 1.0;

// An angle that makes k whole turns in the hour, so the picture at 3600 s is the picture at 0 s.
fn turn(k: f32) -> f32 {
    return TAU * fract(k * kabe.time / 3600.0);
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash23(p: vec2<f32>) -> vec3<f32> {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yxz + 33.33);
    return fract((p3.xxy + p3.yzz) * p3.zyx);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash21(i), hash21(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash21(i + vec2<f32>(0.0, 1.0)), hash21(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

// Gradient noise, about -0.6 to 0.6: its forms have one size and no direction.
fn gnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2<f32>(1.0, 0.0);
    let a = dot(2.0 * hash23(i).xy - 1.0, f);
    let b = dot(2.0 * hash23(i + e.xy).xy - 1.0, f - e.xy);
    let c = dot(2.0 * hash23(i + e.yx).xy - 1.0, f - e.yx);
    let d = dot(2.0 * hash23(i + e.xx).xy - 1.0, f - e.xx);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn plaster(p: vec2<f32>) -> f32 {
    return 0.6 * vnoise(p) + 0.4 * vnoise(p * 2.37 + vec2<f32>(17.0, 5.0));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

// Light through one opening from c0 to c1, seen through a penumbra of half width w.
fn opening(t: f32, c0: f32, c1: f32, w: f32) -> f32 {
    return smoothstep(c0 - w, c0 + w, t) - smoothstep(c1 - w, c1 + w, t);
}

// How open the tree is at a point of the window: above 0 is sky, below 0 leaves, and the
// lower the value, the denser the leaves. The tree thickens toward the top and the far side.
fn openness(t: vec2<f32>) -> f32 {
    return gnoise(t * 4.5) + 0.06 - 0.34 * (t.y - WINDOW_SILL) - 0.23 * (t.x - WINDOW_NEAR);
}

// Light from the small gaps of one layer of leaves, as the share of light that they let
// through. Each gap is a pinhole that throws an image of the sun of radius `sun`. A gap
// smaller than that gives a dim disc of exactly that size with a crisp edge; a wider gap
// gives a bright pool as wide as the gap, its edge blurred by the sun. Most gaps are small.
// No image reaches further than `cell` from its own cell, so 3 by 3 cells hold all of them.
fn gap_light(t: vec2<f32>, sun: f32, cell: f32, seed: f32, blur: f32) -> f32 {
    var shade = 1.0;
    let base = floor(t / cell);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let id = base + vec2<f32>(f32(i), f32(j));
            let rnd = hash23(id + seed);
            let home = (id + rnd.xy) * cell;
            // A gust runs through the tree as a wave, so gaps on one branch move together.
            let gust = dot(home, vec2<f32>(9.0, 5.0)) + seed;
            let centre = home + 0.003 * vec2<f32>(sin(turn(43.0) + gust), cos(turn(43.0) + 1.7 * gust));
            // Each gap lies at its own depth in the leaves and is open only in a band around
            // it, so gaps scatter through the shade instead of lining the edge of a mass. The
            // sway slides leaves over a gap and off again, so a disc fades slowly, never pops.
            let depth = 0.03 * sin(turn(43.0) + TAU * rnd.x) - openness(home);
            let open = 1.0 - smoothstep(0.05, 0.11, abs(depth - 0.36 * rnd.y));
            let gap = 2.0 * sun * rnd.z * rnd.z * rnd.z;
            let radius = max(gap, sun);
            let edge = (0.15 * sun + min(gap, sun)) * blur;
            let strength = open * mix(0.3, 1.0, smoothstep(0.0, sun, gap));
            let disc = 1.0 - smoothstep(radius - edge, radius + edge, distance(t, centre));
            shade *= 1.0 - strength * disc;
        }
    }
    return 1.0 - shade;
}

// The shadow of a far branch: a gently bent line from `start` along `dir` that thins toward
// its tip. It is far from the wall, so its penumbra is wider than the branch: a soft band.
fn branch(t: vec2<f32>, start: vec2<f32>, dir: vec2<f32>, len: f32, thick: f32, blur: f32) -> f32 {
    let d = t - start;
    let along = dot(d, dir);
    let across = dot(d, vec2<f32>(-dir.y, dir.x)) - 0.02 * sin(6.0 * along + 1.0);
    let half_width = thick * mix(1.0, 0.4, clamp(along / len, 0.0, 1.0));
    let w = 0.022 * blur;
    return opening(across, -half_width, half_width, w) * opening(along, 0.0, len, w);
}

// Light that passes the tree, 0 to 1, at a point of the window plane. The whole tree is
// worked out there, so its shadow shears and stretches along the light like the frame's.
// `blur` is 1 in clear sun and grows under thin cloud.
fn leaf_light(window: vec2<f32>, blur: f32) -> f32 {
    // As the sun moves, the tree slides across the window on a slow circle. The leaves also
    // sway by a few pixels.
    let hour = turn(1.0);
    let drift = vec2<f32>(0.05 * cos(hour + 5.4), 0.09 * sin(hour + 5.4));
    let sway = 0.003 * vec2<f32>(sin(turn(43.0)), sin(turn(43.0) + 1.9));
    let t = window - drift;

    // A limb and one of its twigs cross the window.
    let limb_start = vec2<f32>(0.0, 0.14);
    let limb_dir = normalize(vec2<f32>(1.0, 1.5));
    let limb = branch(t, limb_start, limb_dir, 1.3, 0.016, blur);
    let twig = branch(t, vec2<f32>(0.3, 0.59), normalize(vec2<f32>(1.0, -0.05)), 0.4, 0.009, blur);
    // The inner part of the limb is bare, so sky shows along it.
    let bare = branch(t, limb_start, limb_dir, 1.3, 0.06, 3.0);

    // Open sky between the masses: a large pool of light. Its lobed edge is as soft as a sun
    // image of the far leaves is wide.
    let q = t - sway;
    let open = openness(q) + 0.18 * bare + 0.3 * gnoise(q * 11.0 + vec2<f32>(3.1, 7.4))
        + 0.15 * gnoise(q * 25.0 + vec2<f32>(8.2, 1.3));
    let sky = smoothstep(-0.05 * blur, 0.05 * blur, open);

    // Two layers of leaves: the far one throws larger, softer images of the sun. An image
    // with its edge and sway reaches at most 3.7 suns, so each cell is a little wider.
    let far = gap_light(t, 0.017, 0.065, 0.0, blur);
    let near = gap_light(t + 0.5 * sway, 0.008, 0.032, 17.0, blur);
    let light = 1.0 - (1.0 - sky) * (1.0 - far) * (1.0 - near);
    return light * (1.0 - 0.85 * max(limb, twig));
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let res = kabe.resolution;
    // On a narrow screen the unit is smaller than the height, so the whole patch fits.
    let unit = min(res.y, res.x / 1.45);
    let px = 1.0 / unit;
    // Wall coordinates in picture heights: x from the inside corner, y up.
    let corner = 0.08 * res.x / unit;
    let x = frag_coord.x / unit - corner;
    let y = (res.y - frag_coord.y) / unit - 0.5 * (res.y / unit - 1.0);

    // The slow hand: the sun turns once in the hour, so the patch travels and its shear changes.
    let hour = turn(1.0);
    let reach = 1.8 - 0.2 * cos(hour + 1.3);
    let drop = 0.45 + 0.08 * sin(hour + 1.3);
    // Thin cloud lowers the contrast and widens every penumbra, then gives them back.
    let veil = 0.5 + 0.5 * (0.6 * sin(turn(7.0) + 4.4) + 0.4 * sin(turn(11.0) + 4.0));
    let cloud = smoothstep(0.3, 1.0, veil);
    let contrast = 1.0 - 0.45 * cloud;
    let blur = 1.0 + 0.35 * cloud;

    // Wall point to window plane: z is the depth along the side wall, yw the height in it.
    let z = x / reach;
    let yw = y + drop * z;

    let bar_z = 0.013;
    let bar_y = 0.018;

    // The frame is near the wall: its penumbra starts crisp and widens along the throw.
    let throw_len = max(x - 0.85 * reach * WINDOW_NEAR, 0.0);
    let w = 0.75 * px + 0.02 * throw_len * blur;
    let wz = 1.15 * w / reach;
    let wy = w * sqrt(1.0 + (drop / reach) * (drop / reach));

    // Four panes: one upright bar and one level bar above the middle.
    let zm = 0.5 * (WINDOW_NEAR + WINDOW_FAR);
    let ym = mix(WINDOW_SILL, WINDOW_TOP, 0.62);
    let whole = opening(z, WINDOW_NEAR, WINDOW_FAR, wz) * opening(yw, WINDOW_SILL, WINDOW_TOP, wy);
    let panes = (opening(z, WINDOW_NEAR, zm - 0.5 * bar_z, wz) + opening(z, zm + 0.5 * bar_z, WINDOW_FAR, wz))
        * (opening(yw, WINDOW_SILL, ym - 0.5 * bar_y, wy) + opening(yw, ym + 0.5 * bar_y, WINDOW_TOP, wy));

    // The tree is only worked out inside the patch, the one place its light can fall.
    var lit = 0.0;
    if (whole > 0.0) {
        lit = clamp(panes, 0.0, 1.0) * leaf_light(vec2<f32>(z, yw), blur);
    }
    let light = lit * contrast;

    // Tone on one scale from 0 (shade) to 1 (sun).
    var tone = light;
    // The inside corner: the side wall is a little deeper, and both walls darken into the crease.
    let side = 1.0 - smoothstep(-px, px, x);
    let crease = exp(-abs(x) / 0.03);
    tone -= 0.1 * side + 0.18 * crease;

    // Plaster: flat grain everywhere, relief where the grazing light falls.
    let g = frag_coord / max(1.0, res.y / 900.0);
    let h = plaster(g * 0.62);
    let relief = h - plaster(g * 0.62 - vec2<f32>(0.9, -0.35));
    let mottle = vnoise(g * 0.004) - 0.5;
    tone += 0.11 * (h - 0.5) + 0.05 * mottle + 0.56 * relief * light;

    // The tone rule: the wall is the background moved toward the foreground by a share of one
    // step. On a dark theme the share grows with the sun, on a light theme with the shade, so
    // the sun is always the lighter side. The step is sized by the contrast of the theme.
    let theme = luma(foreground) - luma(background);
    let step_share = select(TONE_STEP_LIGHT, TONE_STEP, theme > 0.0) / max(abs(theme), 0.35);
    var col = mix(background, foreground, step_share * select(1.0 - tone, tone, theme > 0.0));
    // The accent is only a trace in the colour of the light.
    col = mix(col, accent, 0.05 * light);

    // A static dither of one step, so the wide penumbras do not band on 8-bit output.
    let d = hash21(frag_coord + vec2<f32>(91.7, 13.3)) + hash21(frag_coord + vec2<f32>(7.1, 59.9)) - 1.0;
    return vec4<f32>(col + d / 255.0, 1.0);
}
