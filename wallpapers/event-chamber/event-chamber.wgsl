// Event Display: Bubble Chamber. Faint beam lanes cross the plate, and in its right part one knot
// of activity: a star of curved tracks, electron spirals, a V decay and delta-ray hooks. A
// programme of six events through the hour draws them out, holds them and fades them.

const TAU = 6.28318531;

const LANES = 14u;            // beam lanes in the bundle
const LANE_GAP = 0.042;       // mean distance between two lanes, in plate units
const BEAM_ANGLE = -0.06;     // slant of the beam in radians
const BEAM_BEND = 0.035;      // curvature of the fast beam particles
const FAINT_LANE = 0.065;
const STRONG_LANE = 0.14;

const EVENTS = 6u;            // events in the programme of one hour
const MINUTE = 1.0 / 60.0;    // one minute as a share of the hour
const FADE = 3.0 * MINUTE;    // an event fades out over the last minutes of its life
const MARK_IN = 0.5 * MINUTE; // an end mark fades in after its track has arrived
// Each event stays a little longer than half an hour, so the next event of its kind grows while
// it fades and every moment shows one star, one pair of spirals and one V.
const LIFE = 0.5 + 2.0 * MINUTE;
const START = 0.09;           // shifts the programme so the still at 10 s holds three whole events
const MARGIN = 0.02;          // room around a track for its line and end mark, in plate units

// The places of the events in the frame of the knot (x along the beam, y down). Events 0 and 3
// are stars on a beam lane (only their x counts), 1 and 4 pairs of spirals, 2 and 5 V decays.
// Two events of one kind are on the plate together only while one fades, so they sit apart.
const STAR_LANE = array<u32, 2>(7u, 6u);
const EVENT_AT = array<vec2<f32>, 6>(
    vec2<f32>(-0.24, 0.0), vec2<f32>(0.14, -0.04), vec2<f32>(-0.12, -0.21),
    vec2<f32>(-0.2, 0.0), vec2<f32>(0.12, 0.28), vec2<f32>(-0.1, 0.2),
);
const EVENT_ANGLE = array<f32, 6>(0.0, -0.25, 0.0, 0.0, -0.15, 0.1);

// The tracks of a star: direction, curvature and length. The fast ones are long gentle arcs,
// the slow ones short and tight.
const STAR_TRACKS = 12u;
const STAR_ANGLE = array<f32, 12>(0.04, -0.12, 0.13, 0.22, -0.32, 0.45, -0.52, 0.66, -0.7, 0.9, -1.25, 2.3);
const STAR_CURL = array<f32, 12>(0.6, 0.9, 1.1, 1.4, 2.2, 3.0, 3.5, 4.5, 5.0, 7.0, 9.0, 12.0);
const STAR_LENGTH = array<f32, 12>(0.58, 0.5, 0.46, 0.42, 0.34, 0.28, 0.26, 0.22, 0.2, 0.15, 0.11, 0.05);

// Delta rays: small electron hooks on the beam lanes inside the knot.
const HOOK_CELL = 0.075;      // one possible hook per this length of a lane
const HOOK_LIFE = 0.6;        // share of the hour that one hook stays

// Integer hash of the PCG kind.
fn hashu(x: u32) -> u32 {
    let v = x * 747796405u + 2891336453u;
    let w = ((v >> ((v >> 28u) + 4u)) ^ v) * 277803737u;
    return (w >> 22u) ^ w;
}

// A fixed number in [0, 1) for the pair (a, b).
fn rnd(a: u32, b: u32) -> f32 {
    return f32(hashu(hashu(a) ^ (b * 2654435769u)) >> 8u) / 16777216.0;
}

fn rotate(v: vec2<f32>, a: f32) -> vec2<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec2<f32>(c * v.x - s * v.y, s * v.x + c * v.y);
}

fn heading(a: f32) -> vec2<f32> {
    return vec2<f32>(cos(a), sin(a));
}

// Box-filtered coverage of a line of width w at distance d (both in pixels).
fn stroke(d: f32, w: f32) -> f32 {
    let a = abs(d);
    return clamp(min(a + 0.5, 0.5 * w) - max(a - 0.5, -0.5 * w), 0.0, 1.0);
}

// Coverage of the side d > 0 of an edge (d in pixels).
fn side(d: f32) -> f32 {
    return clamp(d + 0.5, 0.0, 1.0);
}

// Lines get wider on a tall screen, but slower than the picture, so they stay fine.
fn line_width(height: f32) -> f32 {
    return max(1.0, pow(height / 1080.0, 0.7));
}

// The pen of a track that starts at t0 and takes `duration`: x is the share drawn (it slows
// down near the end), y is the strength of the end mark, which fades in only after the end.
fn pen(tau: f32, t0: f32, duration: f32) -> vec2<f32> {
    let x = clamp((tau - t0) / duration, 0.0, 1.0);
    let mark = clamp((tau - t0 - duration) / MARK_IN, 0.0, 1.0);
    return vec2<f32>(x * (2.0 - x), mark);
}

// The filled dot at the end of a hairline track.
fn end_dot(q: vec2<f32>, tip: vec2<f32>, lw: f32, unit_px: f32) -> f32 {
    return side(1.4 * lw - length(q - tip) * unit_px);
}

// The open ring at the end of the marked track, so its rank holds when accent and foreground
// are close.
fn end_ring(q: vec2<f32>, tip: vec2<f32>, lw: f32, unit_px: f32) -> f32 {
    return stroke(length(q - tip) * unit_px - 4.0 * lw, 1.2 * lw);
}

// Signed distance to the circle that leaves the origin along dir with curvature k.
fn arc_distance(q: vec2<f32>, dir: vec2<f32>, k: f32) -> f32 {
    let nrm = vec2<f32>(-dir.y, dir.x);
    let e = k * dot(q, q) - 2.0 * dot(q, nrm);
    return e / (1.0 + sqrt(max(1.0 + k * e, 0.0)));
}

// Arc length from the origin to the point of that circle nearest to q.
fn arc_length(q: vec2<f32>, dir: vec2<f32>, k: f32) -> f32 {
    let nrm = vec2<f32>(-dir.y, dir.x);
    return atan2(k * dot(q, dir), 1.0 - k * dot(q, nrm)) / k;
}

fn arc_point(dir: vec2<f32>, k: f32, s: f32) -> vec2<f32> {
    let nrm = vec2<f32>(-dir.y, dir.x);
    return (sin(k * s) * dir + (1.0 - cos(k * s)) * nrm) / k;
}

// A hairline arc from the origin, drawn as far as its pen, with its end dot. The arc turns by
// less than half a circle, so a box along dir holds it and a pixel outside skips the rest.
fn arc_track(q: vec2<f32>, dir: vec2<f32>, k: f32, len: f32, drawn: vec2<f32>, alpha: f32, lw: f32, unit_px: f32) -> f32 {
    let along = dot(q, dir);
    let across = abs(dot(q, vec2<f32>(-dir.y, dir.x)));
    let sagitta = min(0.5 * len * len * abs(k), 2.0 / abs(k));
    if (drawn.x <= 0.0 || along < -MARGIN || along > len + MARGIN || across > sagitta + MARGIN) {
        return 0.0;
    }
    let s = arc_length(q, dir, k);
    let line = stroke(arc_distance(q, dir, k) * unit_px, lw) * side(s * unit_px) * side((len * drawn.x - s) * unit_px);
    let dot_ink = drawn.y * end_dot(q, arc_point(dir, k, len), lw, unit_px);
    return max(alpha * line, (alpha + 0.12) * dot_ink);
}

// An electron spiral that leaves the origin at angle and curls to the side `hand` (+1 or -1):
// its radius shrinks by the share exp(-pitch) for each radian it turns.
struct Spiral {
    centre: vec2<f32>,
    phi0: f32,
    hand: f32,
    r0: f32,
    pitch: f32,
    turn: f32,
}

// The spiral stops after `turns` turns, or earlier where its turns would come closer than
// `spacing` (plate units), so a small picture never shows moire. The first three quarters of a
// turn have no neighbour turn and are always drawn.
fn make_spiral(angle: f32, hand: f32, r0: f32, pitch: f32, turns: f32, spacing: f32) -> Spiral {
    let dir = heading(angle);
    let centre = r0 * hand * vec2<f32>(-dir.y, dir.x);
    let r_min = spacing / (exp(TAU * pitch) - 1.0);
    let turn = min(turns * TAU, max(0.75 * TAU, log(r0 / r_min) / pitch));
    // The origin seen from the centre lies a quarter turn back from the direction of leaving.
    return Spiral(centre, angle - hand * 0.25 * TAU, hand, r0, pitch, turn);
}

fn spiral_point(sp: Spiral, theta: f32) -> vec2<f32> {
    let a = sp.phi0 + sp.hand * theta;
    return sp.centre + sp.r0 * exp(-sp.pitch * theta) * vec2<f32>(cos(a), sin(a));
}

// Coverage of the spiral up to the angle theta_max. Only the two turns on either side of the
// radius of q can be nearest, so only they are tested.
fn spiral_line(q: vec2<f32>, sp: Spiral, theta_max: f32, w: f32, unit_px: f32) -> f32 {
    let v = q - sp.centre;
    if (theta_max <= 0.0 || any(abs(v) > vec2<f32>(sp.r0 + MARGIN))) {
        return 0.0;
    }
    let delta = fract(sp.hand * (atan2(v.y, v.x) - sp.phi0) / TAU) * TAU;
    let n = floor((log(sp.r0 / max(length(v), 1e-5)) / sp.pitch - delta) / TAU);
    var d = 1e9;
    for (var j = 0; j < 2; j++) {
        let theta = clamp(delta + TAU * (n + f32(j)), 0.0, theta_max);
        d = min(d, length(q - spiral_point(sp, theta)));
    }
    return stroke(d * unit_px, w);
}

// A hairline spiral drawn as far as its pen, with its end dot.
fn spiral_track(q: vec2<f32>, sp: Spiral, drawn: vec2<f32>, alpha: f32, lw: f32, unit_px: f32) -> f32 {
    let line = spiral_line(q, sp, sp.turn * drawn.x, lw, unit_px);
    var dot_ink = 0.0;
    if (drawn.y > 0.0) {
        dot_ink = drawn.y * end_dot(q, spiral_point(sp, sp.turn), lw, unit_px);
    }
    return max(alpha * line, (alpha + 0.12) * dot_ink);
}

// The spacing in plate units that keeps the turns of a line of width w apart.
fn turn_spacing(w: f32, unit_px: f32) -> f32 {
    return (3.0 * w + 1.5) / unit_px;
}

// A star: the beam particle hits a proton at the origin, and charged tracks of both signs
// leave forward, with a slow electron that spirals and a short recoil that leaves backward.
fn star_ink(i: u32, l: vec2<f32>, tau: f32, lw: f32, unit_px: f32) -> f32 {
    var ink = 0.0;
    for (var j = 0u; j < STAR_TRACKS; j++) {
        let b = i * 64u + j;
        let dir = heading(STAR_ANGLE[j] + 0.1 * (rnd(b, 1u) - 0.5));
        let charge = select(-1.0, 1.0, rnd(b, 2u) > 0.5);
        let curl = STAR_CURL[j] * (0.8 + 0.4 * rnd(b, 3u));
        let len = STAR_LENGTH[j] * (0.85 + 0.3 * rnd(b, 4u));
        let drawn = pen(tau, 0.25 * f32(j) * MINUTE, 1.5 * MINUTE);
        // Faster tracks ionise less, but stay a little stronger than the slow ones here.
        let alpha = max(0.5 - 0.02 * curl, 0.32);
        ink = max(ink, arc_track(l, dir, charge * curl, len, drawn, alpha, lw, unit_px));
    }
    let slow = make_spiral(-2.0, -1.0, 0.032 + 0.008 * rnd(i, 5u), 0.1, 2.2, turn_spacing(lw, unit_px));
    return max(ink, spiral_track(l, slow, pen(tau, 0.8 * MINUTE, 2.0 * MINUTE), 0.36, lw, unit_px));
}

// A photon, unseen, turns into an electron and a positron that curl apart. The electron keeps
// most of the energy and draws the large spiral in the accent: the hero of the plate.
// Returns the foreground ink in x and the accent ink in y.
fn pair_ink(i: u32, l: vec2<f32>, angle: f32, tau: f32, lw: f32, unit_px: f32) -> vec2<f32> {
    let wide = 1.6 * lw;
    let hero = make_spiral(angle, -1.0, 0.11 + 0.025 * rnd(i, 6u), 0.07, 3.6, turn_spacing(wide, unit_px));
    let drawn = pen(tau, 0.5 * MINUTE, 3.0 * MINUTE);
    // The line stops at the edge of the end ring, so the ring stays open.
    let r_end = hero.r0 * exp(-hero.pitch * hero.turn);
    let stop = hero.turn - 4.0 * lw / (unit_px * r_end);
    let tip = spiral_point(hero, hero.turn);
    let accent_ink = max(spiral_line(l, hero, min(hero.turn * drawn.x, stop), wide, unit_px), drawn.y * end_ring(l, tip, lw, unit_px));

    let partner = make_spiral(angle + 0.12, 1.0, 0.04 + 0.015 * rnd(i, 7u), 0.1, 1.6, turn_spacing(lw, unit_px));
    let fg = spiral_track(l, partner, pen(tau, 0.5 * MINUTE, 2.0 * MINUTE), 0.42, lw, unit_px);
    return vec2<f32>(fg, accent_ink);
}

// A V: a neutral particle flew unseen and decayed into a stiff positive arm and a softer
// negative one, which curve away from each other. A slow electron curls near by.
fn vee_ink(i: u32, l: vec2<f32>, angle: f32, tau: f32, lw: f32, unit_px: f32) -> f32 {
    let open = 0.14 + 0.08 * rnd(i, 8u);
    let drawn = pen(tau, 0.0, 1.5 * MINUTE);
    let stiff = arc_track(l, heading(angle + open), 2.2 + 1.0 * rnd(i, 9u), 0.22 + 0.04 * rnd(i, 10u), drawn, 0.46, lw, unit_px);
    let soft = arc_track(l, heading(angle - open), -5.5 - 1.5 * rnd(i, 11u), 0.14 + 0.03 * rnd(i, 12u), drawn, 0.42, lw, unit_px);
    let at = rotate(vec2<f32>(0.06, 0.07), 0.3 * rnd(i, 13u));
    let curl = make_spiral(-0.4, -1.0, 0.018 + 0.006 * rnd(i, 14u), 0.12, 2.0, turn_spacing(lw, unit_px));
    let electron = spiral_track(l - at, curl, pen(tau, 1.0 * MINUTE, 1.5 * MINUTE), 0.36, lw, unit_px);
    return max(max(stiff, soft), electron);
}

// The height of lane i in the frame of the knot. The lanes are spaced a little unevenly.
fn lane_y(i: u32) -> f32 {
    return (f32(i) - 0.5 * f32(LANES - 1u) + 0.5 * (rnd(i, 90u) - 0.5)) * LANE_GAP;
}

// The lane that passes nearest to k, in the frame of the knot.
fn nearest_lane(k: vec2<f32>) -> i32 {
    let height = -arc_distance(k, vec2<f32>(1.0, 0.0), BEAM_BEND);
    return i32(round(height / LANE_GAP + 0.5 * f32(LANES - 1u)));
}

// The beam: near-parallel copies of one gentle arc, the faintest ink on the plate. Most lanes
// are very faint and every fifth a step stronger. A lane stops where its particle made a star
// (cut), and a few lanes come into view only part way across. x0 is the left edge of the
// screen in the frame of the knot. Only the nearest lane and its two neighbours can reach k.
fn beams(k: vec2<f32>, x0: f32, width: f32, cut: array<f32, LANES>, cut_at: array<f32, LANES>, lw: f32, unit_px: f32) -> f32 {
    let nearest = nearest_lane(k);
    var ink = 0.0;
    for (var n = max(nearest - 1, 0); n <= min(nearest + 1, i32(LANES) - 1); n++) {
        let i = u32(n);
        let line = stroke(arc_distance(k - vec2<f32>(0.0, lane_y(i)), vec2<f32>(1.0, 0.0), BEAM_BEND) * unit_px, 0.9 * lw);
        if (line > 0.0) {
            let stop = cut[i] * side((k.x - cut_at[i]) * unit_px);
            // A late lane comes into view between 5% and 30% of the width.
            let first = select(-1.0, 0.05 + 0.25 * rnd(i, 93u), rnd(i, 92u) < 0.3);
            let enter = smoothstep(first, first + 0.25, (k.x - x0) / width);
            let weight = select(FAINT_LANE, STRONG_LANE, i % 5u == 2u);
            ink = max(ink, weight * (1.0 - stop) * enter * line);
        }
    }
    return ink;
}

// Delta rays: a beam particle knocks electrons out of the liquid, and each one curls off its
// lane in a small hook, all the same way. They gather in the knot, and each hook has its own
// time in the hour, so some come and some go while the rest hold.
fn hooks(k: vec2<f32>, hour: f32, cut: array<f32, LANES>, cut_at: array<f32, LANES>, lw: f32, unit_px: f32) -> f32 {
    let nearest = nearest_lane(k);
    let cell = i32(round(k.x / HOOK_CELL));
    let spacing = turn_spacing(lw, unit_px);
    var ink = 0.0;
    for (var n = max(nearest - 1, 0); n <= min(nearest + 1, i32(LANES) - 1); n++) {
        for (var c = cell - 1; c <= cell + 1; c++) {
            let site = u32(n) * 128u + u32(c + 64);
            let x = (f32(c) + 0.4 * (rnd(site, 1u) - 0.5)) * HOOK_CELL;
            let foot = vec2<f32>(0.0, lane_y(u32(n))) + arc_point(vec2<f32>(1.0, 0.0), BEAM_BEND, x);
            let share = 0.55 * (1.0 - smoothstep(0.6, 1.0, length((foot - vec2<f32>(-0.04, 0.0)) / 0.3)));
            let tau = fract(hour + rnd(site, 2u));
            let r0 = 0.009 + 0.009 * rnd(site, 3u);
            if (rnd(site, 4u) >= share || tau > HOOK_LIFE || any(abs(k - foot) > vec2<f32>(2.0 * r0 + MARGIN))) {
                continue;
            }
            let sp = make_spiral(BEAM_BEND * x + 0.5 + 0.5 * rnd(site, 5u), -1.0, r0, 0.3, 0.5 + 0.25 * rnd(site, 6u), spacing);
            let fade = 1.0 - smoothstep(HOOK_LIFE - FADE, HOOK_LIFE, tau);
            let gone = cut[n] * step(cut_at[n], x);
            ink = max(ink, fade * (1.0 - gone) * spiral_track(k - foot, sp, pen(tau, 0.0, MINUTE), 0.24, lw, unit_px));
        }
    }
    return ink;
}

// Sheet furniture fixed to the screen: registration marks at the corners of the frame around
// the knot and short ticks on the middle of its sides. f is the pixel offset from the centre of
// the frame, and half is half the size of the frame, both in pixels.
fn furniture(f: vec2<f32>, half: vec2<f32>, scale: f32, lw: f32) -> f32 {
    let a = abs(f);
    let tick_x = stroke(a.y, lw) * side(a.x - half.x + 0.015 * scale) * side(half.x + 0.035 * scale - a.x);
    let tick_y = stroke(a.x, lw) * side(a.y - half.y + 0.015 * scale) * side(half.y + 0.035 * scale - a.y);
    let m = a - half;
    let arm = side(0.022 * scale - max(abs(m.x), abs(m.y)));
    let mark = max(stroke(min(abs(m.x), abs(m.y)), lw) * arm, stroke(length(m) - 0.011 * scale, lw));
    return 0.24 * max(max(tick_x, tick_y), mark);
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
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
    // Pixels in one plate unit: the plate is one unit high, or a little less on a tall screen.
    let unit_px = min(res.y, 0.8 * res.x);
    let lw = line_width(res.y);
    let plate = res / unit_px;

    // The knot sits in the right part of the plate; the left part stays quiet for icons.
    var centre = vec2<f32>(min(0.775 * plate.x, plate.x - 0.4), 0.5 * plate.y);
    if (res.x < res.y) {
        centre.y = 0.42 * plate.y;
    }

    // The only clock: one phase that runs from 0 to 1 in the hour. The plate drifts a few
    // pixels with it.
    let hour = fract(hourly(1.0) * kabe.time / 3600.0);
    let p = frag_coord / unit_px - 0.004 * heading(TAU * hour);
    // The frame of the knot: x along the beam, y down.
    let k = rotate(p - centre, -BEAM_ANGLE);

    var ink = vec2<f32>(0.0);
    var cut = array<f32, LANES>();
    var cut_at = array<f32, LANES>();
    let in_knot = all(abs(k - vec2<f32>(0.1, 0.0)) < vec2<f32>(0.62, 0.48));
    for (var i = 0u; i < EVENTS; i++) {
        let tau = fract(hour - f32(i) / f32(EVENTS) + START);
        if (tau > LIFE) {
            continue;
        }
        let fade = 1.0 - smoothstep(LIFE - FADE, LIFE, tau);
        var origin = EVENT_AT[i];
        if (i % 3u == 0u) {
            // A star sits on its lane, and the beam particle stops there as the star grows.
            let lane = STAR_LANE[i / 3u];
            origin = vec2<f32>(0.0, lane_y(lane)) + arc_point(vec2<f32>(1.0, 0.0), BEAM_BEND, origin.x);
            cut[lane] = fade * pen(tau, 0.0, MINUTE).x;
            cut_at[lane] = origin.x;
        }
        if (!in_knot) {
            continue;
        }
        let l = k - origin;
        if (i % 3u == 0u) {
            if (all(l > vec2<f32>(-0.1, -0.42)) && all(l < vec2<f32>(0.7, 0.42))) {
                ink.x = max(ink.x, fade * star_ink(i, l, tau, lw, unit_px));
            }
        } else if (all(abs(l) < vec2<f32>(0.36))) {
            if (i % 3u == 1u) {
                ink = max(ink, fade * pair_ink(i, l, EVENT_ANGLE[i], tau, lw, unit_px));
            } else {
                ink.x = max(ink.x, fade * vee_ink(i, l, EVENT_ANGLE[i], tau, lw, unit_px));
            }
        }
    }

    let x0 = rotate(-centre, -BEAM_ANGLE).x;
    ink.x = max(ink.x, beams(k, x0, plate.x, cut, cut_at, lw, unit_px));
    if (in_knot) {
        ink.x = max(ink.x, hooks(k, hour, cut, cut_at, lw, unit_px));
    }

    // The frame is as tall as the frame of Event Display: Barrel, so the two plates match.
    let scale = 0.47 * unit_px;
    let half = vec2<f32>(min(0.437, plate.x - centre.x - 0.065), 0.437) * unit_px;
    ink.x = max(ink.x, furniture(frag_coord - centre * unit_px, half, scale, lw));

    // Faint ink reads weaker on light paper than on a dark ground, so a light theme gets a little more.
    if (luminance(background) > luminance(foreground)) {
        ink.x = min(1.3 * ink.x, 1.0);
    }
    let col = mix(mix(background, foreground, ink.x), accent, 0.8 * ink.y);
    return vec4<f32>(col, 1.0);
}
