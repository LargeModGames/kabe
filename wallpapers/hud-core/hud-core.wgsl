// Head-Up Display: Core. A ring instrument around a clock: the seconds as sixty ticks, the
// minute and the hour as arcs, the playing track as one more arc, and slow guard rings.
// The clock, the date and the track are text lines of the manifest.

const TAU = 6.28318531;

// Radii in instrument units: 1.0 is 0.47 of the shorter side of the screen, so the outer
// marks keep clear of a taskbar. The text lines have their size from the same side.
const R_CORE = 0.43;
const R_SEC_IN = 0.455;
const R_SEC_OUT = 0.485;
const R_SEC_NOW = 0.505;
const R_MINUTE = 0.54;
const R_HOUR = 0.575;
const R_TRACK = 0.66;
const R_GUARD_A = 0.745;
const R_GUARD_B = 0.785;
const R_SCALE_IN = 0.885;
const R_SCALE_OUT = 0.91;
const R_SCALE_LONG = 0.93;
const R_RIM = 0.985;

// The bar of the playing track under its text lines, in parts of the picture.
const BAR_LEFT = 0.032;
const BAR_RIGHT = 0.26;
const BAR_Y = 0.953;

// Box-filtered coverage of a line of width w at distance d (both in pixels).
fn stroke(d: f32, w: f32) -> f32 {
    let a = abs(d);
    return clamp(min(a + 0.5, 0.5 * w) - max(a - 0.5, -0.5 * w), 0.0, 1.0);
}

// Coverage of the side of an edge where d is positive (d in pixels).
fn side(d: f32) -> f32 {
    return clamp(d + 0.5, 0.0, 1.0);
}

// A polar point: the radius in units, the angle in turns clockwise from the top, and the
// size of a pixel in units.
struct Polar {
    r: f32,
    a: f32,
    px: f32,
}

// A full ring of width w pixels.
fn ring(p: Polar, radius: f32, w: f32) -> f32 {
    return stroke((p.r - radius) / p.px, w);
}

// The part of a ring from the top clockwise to `part` turns.
fn arc(p: Polar, radius: f32, w: f32, part: f32) -> f32 {
    let along = (part - p.a) * TAU * radius / p.px;
    return ring(p, radius, w) * side(along) * step(0.0005, part);
}

// n radial ticks of width w pixels between two radii. Returns the coverage.
fn ticks(p: Polar, n: f32, r_in: f32, r_out: f32, w: f32) -> f32 {
    let off = abs(fract(p.a * n + 0.5) - 0.5) / n;
    let across = off * TAU * p.r / p.px;
    return stroke(across, w) * side((p.r - r_in) / p.px) * side((r_out - p.r) / p.px);
}

// A ring of n dashes that is turned by `turn` turns. Each dash fills `fill` of its place.
fn dashes(p: Polar, radius: f32, w: f32, n: f32, fill: f32, turn: f32) -> f32 {
    let place = abs(fract((p.a + turn) * n) - 0.5);
    let along = (0.5 * fill - place) / n * TAU * radius / p.px;
    return ring(p, radius, w) * side(along);
}

// A soft light around a ring, for the lines that carry a value.
fn glow(p: Polar, radius: f32) -> f32 {
    let d = abs(p.r - radius) / p.px;
    return 0.16 * exp(-d / 7.0);
}

// How many times a ring turns in the hour: its own count times the speed of the manifest,
// rounded to a whole number. A whole number of turns keeps the picture at 3600 s the same as
// at 0 s. A speed below 1 counts as 1.
fn turns(count: f32) -> f32 {
    return round(count * max(1.0, f32(speed)));
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    // The part of the picture that no bar of the system covers, such as the taskbar. The
    // instrument, the corners and the text all stand in it.
    let lo = kabe.area.xy;
    let hi = kabe.area.zw;
    let free = hi - lo;
    let unit = 0.47 * min(free.y, free.x);
    let v = (frag_coord - 0.5 * (lo + hi)) / unit;
    let p = Polar(length(v), fract(atan2(v.x, -v.y) / TAU + 1.0), 1.0 / unit);
    let hour_turn = kabe.time / 3600.0;

    // Ink of the foreground and of the accent, each from 0 to 1.
    var ink = 0.0;
    var lit = 0.0;

    // The clock. The seconds fill their ring tick by tick, and the tick of this second
    // stands out.
    let seconds = kabe.date.w;
    let second = floor(seconds % 60.0);
    let index = floor(p.a * 60.0 + 0.5) % 60.0;
    let passed = step(index, second);
    ink += ticks(p, 60.0, R_SEC_IN, R_SEC_OUT, 1.4) * mix(0.22, 0.9, passed);
    lit += ticks(p, 60.0, R_SEC_OUT, R_SEC_NOW, 1.8) * f32(index == second);
    ink += 0.5 * ring(p, R_CORE, 1.0);

    let minute = (seconds % 3600.0) / 3600.0;
    let hour = (seconds % 43200.0) / 43200.0;
    ink += 0.16 * ring(p, R_MINUTE, 1.0) + 0.16 * ring(p, R_HOUR, 1.0);
    ink += arc(p, R_MINUTE, 2.4, minute);
    lit += arc(p, R_HOUR, 2.4, hour) + glow(p, R_HOUR) * side((hour - p.a) * TAU * p.r / p.px);

    // The playing track: its ring is there while a player has a track, and bright while
    // the player plays.
    let has_track = kabe.media.w;
    let level = has_track * mix(0.45, 1.0, kabe.media.z);
    let done = clamp(kabe.media.x / max(kabe.media.y, 1.0), 0.0, 1.0) * step(0.5, kabe.media.y);
    ink += 0.2 * has_track * ring(p, R_TRACK, 1.0);
    lit += level * arc(p, R_TRACK, 3.0, done);
    lit += level * glow(p, R_TRACK) * side((done - p.a) * TAU * p.r / p.px);

    // Two guard rings of dashes that turn against each other, and the fixed scale.
    ink += 0.55 * dashes(p, R_GUARD_A, 1.6, 3.0, 0.62, hour_turn * turns(1.0));
    ink += 0.35 * dashes(p, R_GUARD_B, 4.0, 48.0, 0.45, -hour_turn * turns(2.0));
    lit += 0.8 * dashes(p, R_GUARD_B, 1.2, 4.0, 0.2, -hour_turn * turns(3.0));
    ink += 0.4 * ticks(p, 120.0, R_SCALE_IN, R_SCALE_OUT, 1.0);
    ink += 0.7 * ticks(p, 12.0, R_SCALE_IN, R_SCALE_LONG, 1.4);
    ink += 0.28 * dashes(p, R_RIM, 1.0, 4.0, 0.8, 0.125);

    // A faint grid of dots outside the instrument.
    let cell = 0.11;
    let dot = length((fract(v / cell + 0.5) - 0.5) * cell) / p.px;
    ink += 0.2 * side(1.1 - dot) * side((p.r - 1.06) / p.px);

    // The corner marks of the free part: two short lines at each corner.
    let inset = 0.02 * free.y;
    let arm = 0.035 * free.y;
    let q = min(frag_coord - lo, hi - frag_coord) - inset;
    let corner = max(
        stroke(q.x, 1.2) * side(q.y) * side(arm - q.y),
        stroke(q.y, 1.2) * side(q.x) * side(arm - q.x),
    );
    ink += 0.6 * corner;

    // The bar of the playing track under its text lines.
    let uv = (frag_coord - lo) / free;
    let in_bar = side((uv.x - BAR_LEFT) * free.x) * side((BAR_RIGHT - uv.x) * free.x);
    let bar_d = (uv.y - BAR_Y) * free.y;
    let bar_done = side((mix(BAR_LEFT, BAR_RIGHT, done) - uv.x) * free.x);
    ink += 0.3 * has_track * in_bar * stroke(bar_d, 1.0);
    lit += level * in_bar * bar_done * stroke(bar_d, 2.4);

    var colour = mix(background, foreground, clamp(ink, 0.0, 1.0));
    colour = mix(colour, accent, clamp(lit, 0.0, 1.0));
    return vec4<f32>(colour, 1.0);
}
