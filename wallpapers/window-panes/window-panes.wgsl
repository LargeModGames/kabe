// Window Light: Six Panes. Low sun through a tall six-pane window grazes a bare plaster
// wall above a skirting. The window is in the side wall, out of the picture on the left.

const TAU: f32 = 6.2831853;

// The window, measured in the side wall: depth is the distance from this wall, height is
// above the floor. The unit is the height of a landscape picture.
const WINDOW_NEAR: f32 = 0.1;
const WINDOW_FAR: f32 = 0.36;
const WINDOW_SILL: f32 = 0.18;
const WINDOW_TOP: f32 = 0.93;
const BAR: f32 = 0.009; // half thickness of a glazing bar

// The inside corner lies this far beyond the left edge of the picture.
const CORNER: f32 = 0.05;

// The skirting: its height, how far its face stands out from the wall, and the height of
// the rounded moulding on its top that brings the face out.
const SKIRTING_TOP: f32 = 0.1;
const SKIRTING_DEPTH: f32 = 0.008;
const MOULDING: f32 = 0.035;

// Half width of a penumbra for each unit that the light has travelled. The way is counted
// from the near jamb, so the near end of the patch stays crisp.
const SOFTNESS: f32 = 0.04;

// The step between shade and sun, as a change of brightness on the screen. A light theme
// gets a smaller step, so its wall stays close to the theme background.
const TONE_STEP: f32 = 0.11;
const TONE_STEP_LIGHT: f32 = 0.06;

// A phase that turns k times in the hour at speed 1, and more often at a higher speed of the
// manifest. The count is rounded to a whole number, so nothing jumps at the wrap. A speed
// below 1 counts as 1. The comments in this file give each count and each time for speed 1.
fn phase(k: f32) -> f32 {
    let count = round(k * max(1.0, f32(speed)));
    return TAU * fract(count * kabe.time / 3600.0);
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash21(i), hash21(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash21(i + vec2<f32>(0.0, 1.0)), hash21(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

// Light through an opening from a to b, with a penumbra of half width w.
fn opening(t: f32, a: f32, b: f32, w: f32) -> f32 {
    return smoothstep(a - w, a + w, t) - smoothstep(b - w, b + w, t);
}

// The share of the sun that reaches the point (x, y), where x is measured from the inside
// corner and the surface there stands `standoff` out from the wall. `edge` is the half width
// of the crispest penumbra, the one at the near jamb.
fn window_light(x: f32, y: f32, standoff: f32, reach: f32, drop: f32, cloud: f32, edge: f32) -> f32 {
    // Follow the sun ray back to the window. Each unit of depth puts the light `reach`
    // further along the wall and `drop` lower.
    let depth = x / reach + standoff;
    let height = y + drop * x / reach;

    let travel = max(depth - WINDOW_NEAR, 0.0) * sqrt(1.0 + reach * reach + drop * drop);
    let soft = SOFTNESS * travel * (1.0 + 0.3 * cloud);
    // The light grazes the wall, so a penumbra is stretched along its way: the shadows of
    // the level bars lie along the way and stay sharp, the upright edges blur by
    // sqrt(1 + reach^2). Both widths are then measured along the axes of the window.
    let slope = drop / reach;
    let soft_depth = (edge + soft * sqrt(1.0 + reach * reach)) / reach;
    let soft_height = (edge + soft) * sqrt(1.0 + slope * slope);

    let glass = opening(depth, WINDOW_NEAR, WINDOW_FAR, soft_depth)
        * opening(height, WINDOW_SILL, WINDOW_TOP, soft_height);

    // One upright bar and two level bars make six panes. The level bars sit one sixth of
    // the height above and below the middle, so one fold finds both.
    let middle_depth = 0.5 * (WINDOW_NEAR + WINDOW_FAR);
    let upright = opening(depth, middle_depth - BAR, middle_depth + BAR, soft_depth);
    let from_middle = abs(height - 0.5 * (WINDOW_SILL + WINDOW_TOP));
    let level_at = (WINDOW_TOP - WINDOW_SILL) / 6.0;
    let level = opening(from_middle, level_at - BAR, level_at + BAR, soft_height);
    // The bars are one frame: where they cross, the larger cover counts. A product of the
    // two would put a darker knot on every crossing.
    return glass * (1.0 - max(upright, level));
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let res = kabe.resolution;
    // On a narrow screen the unit is smaller than the height, so the whole patch fits.
    let unit = min(res.y, res.x / 1.3);
    let px = 1.0 / unit;
    let x = frag_coord.x / unit + CORNER;
    let y = (res.y - frag_coord.y) / unit;

    // The slow hand: the sun moves once in the hour, so the patch travels and shears.
    let hour = phase(1.0);
    let reach = 3.3 - 0.3 * cos(hour + 1.3);
    let drop = 1.5 + 0.2 * sin(hour + 1.3);

    // Thin cloud takes some contrast away and gives it back, over minutes.
    let veil = 0.5 + 0.5 * (0.6 * sin(phase(7.0) + 4.4) + 0.4 * sin(phase(11.0) + 4.0));
    let cloud = smoothstep(0.3, 1.0, veil);

    // Even the near edge is a penumbra of a pixel or two, a little wider on a tall screen.
    let edge = px * (0.5 + res.y / 1080.0);

    // The skirting face stands out from the wall, so the light lands on it a little nearer
    // the window: the upright edges of the patch bend toward the window over the moulding.
    let skirting = smoothstep(SKIRTING_TOP + px, SKIRTING_TOP - px, y);
    let standoff = SKIRTING_DEPTH * smoothstep(SKIRTING_TOP, SKIRTING_TOP - MOULDING, y);
    let light = window_light(x, y, standoff, reach, drop, cloud, edge) * (1.0 - 0.4 * cloud);

    // Tone on one scale from 0 (shade) to 1 (sun). The skirting face is a little lighter
    // than the wall, so the floor line reads across the whole picture.
    var tone = light + 0.1 * skirting * (1.0 - light);

    // Plaster. A grain cell is a fixed share of the height, so every size shows the same
    // wall. Cells smaller than a pixel would only be noise, so the grain fades out there.
    let cell = res.y / 520.0;
    let grain_gain = smoothstep(0.7, 1.5, cell);
    let g = frag_coord / cell;
    let grain = value_noise(g);
    // Grazing light shows the relief: the side of a grain that faces the window is lit.
    let relief = grain - value_noise(g - vec2<f32>(0.56, 0.22));
    tone += grain_gain * (0.15 * (grain - 0.5) + 0.26 * relief * light);
    // Large, faint unevenness of the wall.
    tone += 0.035 * (value_noise(g * 0.0065) - 0.5);

    // The tone rule: the wall is the background moved toward the foreground by a share of
    // one step. On a dark theme the share grows with the sun, on a light theme with the
    // shade, so the sun is always the lighter side. The step is sized by the contrast of
    // the theme, so a pale foreground and a strong one give the same change on the screen.
    let contrast = luma(foreground) - luma(background);
    let tone_step = select(TONE_STEP_LIGHT, TONE_STEP, contrast > 0.0);
    let step_share = tone_step / max(abs(contrast), 0.35);
    let share = step_share * select(1.0 - tone, tone, contrast > 0.0);
    var colour = mix(background, foreground, share);
    // The accent is the colour of the sun: a trace, and only in the light.
    colour = mix(colour, accent, 0.035 * light);

    // Static dither by pixel, so the wide penumbras do not band.
    let dither = hash21(frag_coord + vec2<f32>(91.7, 13.3)) + hash21(frag_coord + vec2<f32>(7.1, 59.9)) - 1.0;
    return vec4<f32>(colour + dither / 255.0, 1.0);
}
