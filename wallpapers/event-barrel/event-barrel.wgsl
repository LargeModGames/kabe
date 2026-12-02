// Event Display: Barrel. The cross-section of a barrel detector with one held collision, drawn
// as a fine technical plate: hairline tracks, a quiet bar code of deposits, two marked tracks.

const PI = 3.14159265;
const TAU = 6.28318531;

// Radii in detector units: 1.0 is 0.47 of the height of a landscape screen (0.42 of the width
// of a portrait one), so the outer marks keep clear of a taskbar while the view turns.
const R_TRACK_START = 0.035;
const R_CAL_IN = 0.55;
const R_CAL_OUT = 0.59;
const BAR_MAX = 0.09;
const R_MU_IN = 0.765;
const R_MU_OUT = 0.85;
const MU_THICK = 0.03;
const R_EXIT = 0.90;
const R_DETECTOR = 0.98;

const N_CELLS = 120.0;
const N_CHAMBERS = 12.0;
const N_JET_TRACKS = 14u;
const N_SOFT = 9u;
const N_TRACKS = N_JET_TRACKS + N_SOFT;

// Weight carries rank, in line widths: the many tracks are hairlines that end in a dot, the
// marked few are heavier and end in an open ring, so rank holds when accent and ink are close.
const HAIR_WIDTH = 1.0;
const HAIR_DOT = 1.4;
const MARKED_WIDTH = 1.6;
const MARKED_RING = 4.0;
const MARKED_RING_WIDTH = 1.2;

// A registration reticle: a short cross with arms of this half length in a small ring.
const RETICLE_ARM = 0.022;
const RETICLE_RING = 0.011;

// The change to the next event takes this part of its quarter hour (108 s).
const CHANGE = 0.12;
// The new event is drawn out behind a front with a soft edge of this width.
const GROW_SOFT = 0.10;

// The plan of one event: two jets with their axes, fan widths and the number of tracks in
// the first one, and the two accent directions in the wider gap between the jets.
struct Event {
    jets: vec2<f32>,
    widths: vec2<f32>,
    marked: vec2<f32>,
    split: u32,
}

// One charged track: it leaves the vertex at angle phi and bends with the signed curvature
// k (small for a fast particle), from r_start out to the layer r_end.
struct Track {
    phi: f32,
    k: f32,
    r_start: f32,
    r_end: f32,
    alpha: f32,
    energy: f32,
}

fn hash(x: u32) -> u32 {
    let v = x * 747796405u + 2891336453u;
    let w = ((v >> ((v >> 28u) + 4u)) ^ v) * 277803737u;
    return (w >> 22u) ^ w;
}

// Byte n of h as a number in (0, 1).
fn byte01(h: u32, n: u32) -> f32 {
    return (f32((h >> (8u * n)) & 255u) + 0.5) / 256.0;
}

fn wrap_angle(a: f32) -> f32 {
    return a - TAU * round(a / TAU);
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

fn rotate(v: vec2<f32>, a: f32) -> vec2<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec2<f32>(c * v.x + s * v.y, -s * v.x + c * v.y);
}

// Signed distance to the circle through the origin with tangent dir and curvature k.
fn arc_distance(p: vec2<f32>, dir: vec2<f32>, k: f32) -> f32 {
    let nrm = vec2<f32>(-dir.y, dir.x);
    let e = k * dot(p, p) - 2.0 * dot(p, nrm);
    return e / (1.0 + sqrt(max(1.0 + k * e, 0.0)));
}

// The angle where that circle crosses the radius r.
fn arc_angle(phi: f32, k: f32, r: f32) -> f32 {
    return phi + asin(clamp(0.5 * k * r, -1.0, 1.0));
}

fn polar(a: f32, r: f32) -> vec2<f32> {
    return r * vec2<f32>(cos(a), sin(a));
}

// How far the drawing of an event has come: 1 inside the front, 0 outside it.
fn reach(front: f32, r: f32) -> f32 {
    return 1.0 - smoothstep(front - GROW_SOFT, front, r);
}

// The tracker layers where a track can end: four strip layers and four outer layers.
fn layer_radius(i: u32) -> f32 {
    if (i < 4u) {
        return 0.16 + 0.05 * f32(i);
    }
    return 0.37 + 0.06 * f32(i - 4u);
}

// The last layer that lies inside the radius r.
fn layer_below(r: f32) -> u32 {
    if (r >= 0.37) {
        return min(4u + u32((r - 0.37) / 0.06), 7u);
    }
    return u32(clamp((r - 0.16) / 0.05, 0.0, 3.0));
}

// Distance to a ring of short tilted modules (the shingled silicon layers).
fn shingles(r: f32, ang: f32, r0: f32, n: f32) -> f32 {
    let sector = TAU / n;
    let s0 = round(ang / sector);
    let half = 0.43 * sector * r0;
    // Each module is tilted a little, so its ends overlap the next one like roof tiles.
    let dir = vec2<f32>(sin(0.1), cos(0.1));
    var d = 1e9;
    for (var j = -1; j <= 1; j++) {
        let la = ang - (s0 + f32(j)) * sector;
        let q = r * vec2<f32>(cos(la), sin(la)) - vec2<f32>(r0, 0.0);
        let t = clamp(dot(q, dir), -half, half);
        d = min(d, length(q - dir * t));
    }
    return d;
}

// The sector of a polygon station that holds the angle a.
fn chamber_sector(a: f32, offset: f32) -> f32 {
    let s = round((a - offset) * N_CHAMBERS / TAU);
    return s - N_CHAMBERS * floor(s / N_CHAMBERS);
}

// Signed distance to the straight chamber of a polygon station near the angle ang.
fn chamber_distance(r: f32, ang: f32, apothem: f32, offset: f32) -> f32 {
    let sector = TAU / N_CHAMBERS;
    let la = ang - offset - sector * round((ang - offset) / sector);
    let q = vec2<f32>(r * cos(la) - apothem, r * sin(la));
    let b = vec2<f32>(0.5 * MU_THICK, 0.93 * apothem * tan(PI / N_CHAMBERS));
    let dd = abs(q) - b;
    return length(max(dd, vec2<f32>(0.0))) + min(max(dd.x, dd.y), 0.0);
}

// The plan of the event with this seed. Each event has its own balance between the jets,
// from two even jets to a full jet with a thin recoil, and the two accent tracks always
// leave at a clear angle to each other.
fn make_event(seed: u32) -> Event {
    let h = hash(seed);
    var ev: Event;
    let jet_a = TAU * byte01(h, 0u);
    let gap = PI * (0.65 + 0.3 * byte01(h, 1u));
    ev.jets = vec2<f32>(jet_a, jet_a + gap);
    ev.split = 5u + u32(5.0 * byte01(h, 3u));
    ev.widths = vec2<f32>(0.45, 0.45) + 0.3 * vec2<f32>(f32(ev.split), f32(N_JET_TRACKS - ev.split)) / 9.0;
    let middle = ev.jets.y + 0.5 * (TAU - gap);
    let spread = PI * (0.21 + 0.06 * byte01(h, 2u));
    ev.marked = vec2<f32>(middle - spread, middle + spread);
    return ev;
}

fn track_hash(seed: u32, i: u32) -> u32 {
    return hash(seed ^ (i * 2654435769u));
}

// How much a track bends: jet tracks are stiff, soft tracks curl.
fn track_curl(h1: u32, i: u32) -> f32 {
    if (i < N_JET_TRACKS) {
        let b = byte01(h1, 1u);
        return 0.2 + 2.4 * b * b;
    }
    return 2.4 + 6.0 * byte01(h1, 2u);
}

// The layer where a track ends. It needs only the first hash, so a pixel can skip a track
// that ends before it with little work.
fn track_end(h1: u32, i: u32) -> f32 {
    var want = u32(7.99 * byte01(h1, 3u));
    if (i < N_JET_TRACKS) {
        // Most jet tracks reach the calorimeter.
        want = select(u32(7.0 * byte01(h1, 2u)), 7u, byte01(h1, 3u) < 0.7);
    }
    // A curling track ends before it turns back toward the vertex.
    return layer_radius(min(want, layer_below(1.8 / track_curl(h1, i))));
}

fn make_track(h1: u32, i: u32, ev: Event, r_end: f32) -> Track {
    let h2 = hash(h1);
    let curl = track_curl(h1, i);
    var t: Track;
    t.k = select(-curl, curl, byte01(h2, 3u) > 0.5);
    t.r_start = R_TRACK_START + 0.04 * byte01(h2, 2u);
    t.r_end = r_end;
    t.energy = max(1.3 - 0.35 * curl, 0.0);
    if (i < N_JET_TRACKS) {
        // A jet: stiff tracks fanned evenly around its axis.
        let first = i < ev.split;
        let count = select(N_JET_TRACKS - ev.split, ev.split, first);
        let index = select(i - ev.split, i, first);
        let x = 2.0 * (f32(index) + byte01(h1, 0u)) / f32(count) - 1.0;
        t.phi = select(ev.jets.y, ev.jets.x, first) + select(ev.widths.y, ev.widths.x, first) * x;
        t.alpha = 0.50 - 0.06 * curl;
    } else {
        // A soft track: it curls and ends early, anywhere around the vertex.
        t.phi = TAU * f32(h1 & 65535u) / 65536.0;
        t.alpha = 0.32;
    }
    return t;
}

// The hairline tracks of one event, each ending in a dot on its last layer.
fn track_ink(p: vec2<f32>, r: f32, ang: f32, seed: u32, ev: Event, scale: f32, lw: f32, front: f32) -> f32 {
    var ink = 0.0;
    let dot_r = HAIR_DOT * lw;
    // How near a pixel must be to a track to get ink from it, in detector units.
    let near = (dot_r + 1.0) / scale;
    for (var i = 0u; i < N_TRACKS; i++) {
        let h1 = track_hash(seed, i);
        let r_end = track_end(h1, i);
        // Most tracks end close to the vertex, so most pixels skip them here.
        if (r > r_end + near) {
            continue;
        }
        let t = make_track(h1, i, ev, r_end);
        // Out to the radius of the pixel, the track turns away from phi by at most this angle,
        // so a pixel further around skips it before the costly part.
        let turn = asin(min(0.5 * abs(t.k) * (min(r, r_end) + near), 1.0)) + near / max(r, R_TRACK_START);
        if (abs(wrap_angle(ang - t.phi)) > turn) {
            continue;
        }
        let dir = vec2<f32>(cos(t.phi), sin(t.phi));
        let along = side(dot(p, dir) * scale) * side((t.r_end - r) * scale)
            * smoothstep(t.r_start, t.r_start + 0.10, r);
        ink = max(ink, t.alpha * along * reach(front, r) * stroke(arc_distance(p, dir, t.k) * scale, HAIR_WIDTH * lw));

        // The last measured point, on the layer where the track ends.
        if (abs(r - t.r_end) * scale < dot_r + 1.0) {
            let dot_d = length(p - polar(arc_angle(t.phi, t.k, t.r_end), t.r_end)) * scale;
            ink = max(ink, (t.alpha + 0.12) * reach(front, t.r_end) * side(dot_r - dot_d));
        }
    }
    return ink;
}

// The bar code of the calorimeter: one short radial bar per cell, as long as the energy
// that the tracks and the neutral particles leave in it.
fn bar_ink(r: f32, ang: f32, seed: u32, ev: Event, scale: f32, lw: f32, front: f32) -> f32 {
    let cell = TAU / N_CELLS;
    let ci = floor(ang / cell);
    let cell_mid = (ci + 0.5) * cell;
    var energy = 0.0;
    for (var i = 0u; i < N_TRACKS; i++) {
        let h1 = track_hash(seed, i);
        let r_end = track_end(h1, i);
        if (r_end < R_CAL_IN) {
            continue;
        }
        let t = make_track(h1, i, ev, r_end);
        let da = wrap_angle(cell_mid - arc_angle(t.phi, t.k, t.r_end)) / cell;
        energy += t.energy * exp(-0.5 * da * da);
    }

    // Neutral deposits: no track points at them.
    let hc = hash(seed ^ (u32(ci + N_CELLS) * 2246822519u));
    let da = wrap_angle(cell_mid - ev.jets.x);
    let db = wrap_angle(cell_mid - ev.jets.y);
    energy += byte01(hc, 0u) * (exp(-30.0 * da * da) + exp(-30.0 * db * db));
    energy += 0.9 * pow(byte01(hc, 1u), 10.0);

    // No bar where it would be a speck.
    let bar_len = BAR_MAX * (1.0 - exp(-0.8 * energy));
    let bar_d = abs(ang - cell_mid) * r * scale;
    let r0 = R_CAL_OUT + 0.008;
    let bar = stroke(bar_d, 1.2 * lw) * side((r - r0) * scale) * side((r0 + bar_len - r) * scale);
    return 0.38 * bar * step(0.006, bar_len) * reach(front, r);
}

// The two accent tracks cross everything and end in an open ring outside the stations.
// Returns (accent ink, inner chamber lit, outer chamber lit).
fn marked_ink(p: vec2<f32>, r: f32, seed: u32, ev: Event, scale: f32, lw: f32, front: f32, sectors: vec2<f32>) -> vec3<f32> {
    var acc = 0.0;
    var lit = vec2<f32>(0.0);
    let ring_r = MARKED_RING * lw;
    for (var j = 0u; j < 2u; j++) {
        let h = hash(seed + 101u * (j + 1u));
        let phi = select(ev.marked.y, ev.marked.x, j == 0u);
        let k = select(-1.0, 1.0, byte01(h, 0u) > 0.5) * (0.12 + 0.3 * byte01(h, 1u));
        let dir = vec2<f32>(cos(phi), sin(phi));
        // The line stops at the edge of the end ring, so the ring stays open.
        let along = side(dot(p, dir) * scale) * side((R_EXIT - r) * scale - ring_r)
            * smoothstep(R_TRACK_START, R_TRACK_START + 0.10, r);
        acc = max(acc, along * reach(front, r) * stroke(arc_distance(p, dir, k) * scale, MARKED_WIDTH * lw));
        if (abs(r - R_EXIT) * scale < ring_r + 2.0 * lw) {
            let ring_d = length(p - polar(arc_angle(phi, k, R_EXIT), R_EXIT)) * scale;
            acc = max(acc, reach(front, R_EXIT) * stroke(ring_d - ring_r, MARKED_RING_WIDTH * lw));
        }

        // The chambers that the track crosses light up when the track reaches them.
        if (r > R_MU_IN - 2.0 * MU_THICK) {
            let hits = vec2<f32>(
                chamber_sector(arc_angle(phi, k, R_MU_IN), 0.0),
                chamber_sector(arc_angle(phi, k, R_MU_OUT), PI / N_CHAMBERS),
            );
            let on = select(vec2<f32>(0.0), vec2<f32>(1.0), abs(sectors - hits) < vec2<f32>(0.5));
            lit = max(lit, on * vec2<f32>(reach(front, R_MU_IN), reach(front, R_MU_OUT)));
        }
    }
    return vec3<f32>(acc, lit);
}

// The ink of one event at p, drawn out to the radius front.
// Returns (foreground ink, accent ink, inner chamber lit, outer chamber lit).
fn event_ink(p: vec2<f32>, r: f32, ang: f32, seed: u32, scale: f32, lw: f32, front: f32, sectors: vec2<f32>) -> vec4<f32> {
    let ev = make_event(seed);
    var ink = 0.0;
    if (r < R_CAL_IN + 3.0 * lw / scale) {
        ink = track_ink(p, r, ang, seed, ev, scale, lw, front);
    }
    if (r > R_CAL_OUT && r < R_CAL_OUT + BAR_MAX + 0.02) {
        ink = max(ink, bar_ink(r, ang, seed, ev, scale, lw, front));
    }
    let marked = marked_ink(p, r, seed, ev, scale, lw, front, sectors);
    return vec4<f32>(ink, marked);
}

// The fixed parts of the detector, from the pixel layers out to the muon stations.
fn detector(r: f32, ang: f32, scale: f32, lw: f32, lit: vec2<f32>) -> f32 {
    var ink = 0.0;
    let rp = r * scale;

    // Pixel layers.
    ink = max(ink, 0.20 * stroke((r - 0.045) * scale, lw));
    ink = max(ink, 0.18 * stroke((r - 0.070) * scale, lw));
    ink = max(ink, 0.16 * stroke((r - 0.095) * scale, lw));

    // Shingled strip layers, measured only near their radius.
    for (var i = 0u; i < 4u; i++) {
        let r0 = layer_radius(i);
        if (abs(r - r0) < 0.02) {
            ink = max(ink, (0.22 - 0.015 * f32(i)) * stroke(shingles(r, ang, r0, 22.0 + 7.0 * f32(i)) * scale, lw));
        }
    }

    // Outer tracker layers with fine ticks inside the last one.
    ink = max(ink, 0.12 * stroke((r - 0.37) * scale, lw));
    ink = max(ink, 0.12 * stroke((r - 0.43) * scale, lw));
    ink = max(ink, 0.16 * stroke((r - 0.49) * scale, lw));
    let tick_cell = TAU / 72.0;
    let ta = ang / tick_cell;
    let ti = round(ta);
    let tick_len = select(0.010, 0.022, abs(ti - 6.0 * round(ti / 6.0)) < 0.5);
    let tick = stroke(abs(ta - ti) * tick_cell * rp, lw) * side((r - 0.49 + tick_len) * scale) * side((0.49 - r) * scale);
    ink = max(ink, 0.20 * tick);

    // Calorimeter: two walls and a ladder of cells, the rungs only where they have room.
    let cell = TAU / N_CELLS;
    let ca = ang / cell;
    let in_cal = side((r - R_CAL_IN) * scale) * side((R_CAL_OUT - r) * scale);
    let rung = smoothstep(3.0, 6.0, cell * R_CAL_IN * scale) * stroke(abs(ca - round(ca)) * cell * rp, lw) * in_cal;
    ink = max(ink, 0.18 * stroke((r - R_CAL_IN) * scale, lw));
    ink = max(ink, 0.26 * stroke((r - R_CAL_OUT) * scale, lw));
    ink = max(ink, 0.10 * rung);

    // Muon stations: two staggered polygons of straight chambers, faint until a track lights them.
    if (r > R_MU_IN - 2.0 * MU_THICK) {
        let ch_in = chamber_distance(r, ang, R_MU_IN, 0.0);
        let ch_out = chamber_distance(r, ang, R_MU_OUT, PI / N_CHAMBERS);
        ink = max(ink, mix(0.10, 0.36, lit.x) * stroke(ch_in * scale, lw));
        ink = max(ink, mix(0.07, 0.30, lit.y) * stroke(ch_out * scale, lw));
    }
    return ink;
}

// Coverage of a reticle centred at m = 0 (m in detector units).
fn reticle(m: vec2<f32>, scale: f32, lw: f32) -> f32 {
    let a = abs(m);
    let arm = side((RETICLE_ARM - max(a.x, a.y)) * scale);
    return max(stroke(min(a.x, a.y) * scale, lw) * arm, stroke((length(m) - RETICLE_RING) * scale, lw));
}

// Sheet furniture fixed to the screen: a cross on the beam point, axis ticks, and registration
// marks at three corners of the frame with half size frame around the detector.
fn furniture(s: vec2<f32>, frame: vec2<f32>, scale: f32, lw: f32) -> f32 {
    let a = abs(s);
    let near_axis = min(a.x, a.y) * scale;
    let along = max(a.x, a.y);
    let cross = 0.42 * stroke(near_axis, lw) * side((along - 0.006) * scale) * side((0.021 - along) * scale);
    let ticks = 0.24 * stroke(near_axis, lw) * side((along - 0.915) * scale) * side((0.965 - along) * scale);
    // The top left corner stays empty: Windows puts its first desktop icons there.
    let marked_corner = select(1.0, 0.0, s.x < 0.0 && s.y < 0.0);
    return max(max(cross, ticks), 0.24 * marked_corner * reticle(a - frame, scale, lw));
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
    let unit = min(res.y, 0.9 * res.x);
    // The beam point sits at a third of the width, so the other side stays empty.
    var centre = vec2<f32>(max(0.34 * res.x, 0.56 * unit), 0.5 * res.y);
    if (res.x < res.y) {
        centre = vec2<f32>(0.5 * res.x, 0.36 * res.y);
    }
    let scale = 0.47 * unit;
    let lw = line_width(res.y);
    let s = (frag_coord - centre) / scale;

    // The slow hand: one turn of the whole view in the hour.
    let hour = fract(hourly(1.0) * kabe.time / 3600.0);
    let p = rotate(s, TAU * hour);
    let r = length(p);

    // The registration frame is a square around the detector, narrowed where needed so the
    // left marks keep out of the leftmost tenth of the screen, where desktop icons sit.
    let frame = vec2<f32>(min(0.93, (centre.x - 0.1 * res.x) / scale - 2.0 * RETICLE_ARM), 0.93);
    var ink = furniture(s, frame, scale, lw);
    var accent_ink = 0.0;
    if (r < R_DETECTOR) {
        let ang = atan2(p.y, p.x);
        let sectors = vec2<f32>(chamber_sector(ang, 0.0), chamber_sector(ang, PI / N_CHAMBERS));

        // The programme: four events an hour (K = 4), the offset puts 10 s well inside a held
        // event. At each change the new event is drawn out from the vertex while the old one
        // fades as a whole, so every track always starts at the vertex and ends in its mark.
        let programme = 4.0 * hour + 0.3;
        let current = u32(programme);
        let change = fract(programme) / CHANGE;
        let drawn = R_DETECTOR + GROW_SOFT;
        let front = mix(0.0, drawn, smoothstep(0.0, 1.0, change));
        let appear = smoothstep(0.0, 0.4, change);
        let fade = 1.0 - smoothstep(0.15, 0.75, change);

        // A pixel well past the front gets nothing from the new event yet: its furthest marks,
        // the end rings and the lit corners of the stations, lie less than 0.15 outside.
        var ev = vec4<f32>(0.0);
        if (r < front + 0.15) {
            ev = appear * event_ink(p, r, ang, hash(current % 4u + 17u), scale, lw, front, sectors);
        }
        if (fade > 0.0) {
            let old = event_ink(p, r, ang, hash((current + 3u) % 4u + 17u), scale, lw, drawn, sectors);
            ev = max(ev, fade * old);
        }
        ink = max(max(ink, ev.x), detector(r, ang, scale, lw, ev.zw));
        accent_ink = ev.y;
    }

    // Faint ink reads weaker on light paper than on a dark ground, so a light theme gets a little more.
    if (luminance(background) > luminance(foreground)) {
        ink = min(1.3 * ink, 1.0);
    }
    let col = mix(mix(background, foreground, ink), accent, 0.8 * accent_ink);
    return vec4<f32>(col, 1.0);
}
