// Survey Sheet: Massif. An alpine massif on a three-plate survey sheet: contours on the earth,
// hachures on the rock, scree stipple below the walls, and a tarn with its stream on the
// water plate. No line moves: only the light turns, once in the hour.

const PI: f32 = 3.14159265;
const CONTOUR: f32 = 0.025;       // contour interval, in height units
const GRATICULE_STEP: f32 = 0.25; // from one graticule cross to the next, in map units

fn hash_u(c: vec2<i32>) -> u32 {
    var x = bitcast<u32>(c.x) * 0x8da6b343u + bitcast<u32>(c.y) * 0xd8163841u;
    x = (x ^ (x >> 16u)) * 0x7feb352du;
    x = (x ^ (x >> 15u)) * 0x846ca68bu;
    return x ^ (x >> 16u);
}

fn hash1(c: vec2<i32>) -> f32 {
    return f32(hash_u(c) >> 8u) / 16777216.0;
}

// A unit gradient from the two halves of one hash, with no sin or cos.
fn grad2(c: vec2<i32>) -> vec2<f32> {
    let h = hash_u(c);
    return normalize(vec2<f32>(f32(h & 0xffffu), f32(h >> 16u)) - 32767.5);
}

fn gnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let c = vec2<i32>(i);
    let a = dot(grad2(c), f);
    let b = dot(grad2(c + vec2<i32>(1, 0)), f - vec2<f32>(1.0, 0.0));
    let d = dot(grad2(c + vec2<i32>(0, 1)), f - vec2<f32>(0.0, 1.0));
    let e = dot(grad2(c + vec2<i32>(1, 1)), f - vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(d, e, u.x), u.y) * 1.4;
}

// Gradient noise along a line; seed picks one of many lines.
fn noise1(x: f32, seed: i32) -> f32 {
    let i = floor(x);
    let f = x - i;
    let c = i32(i);
    let a = (2.0 * hash1(vec2<i32>(c, seed)) - 1.0) * f;
    let b = (2.0 * hash1(vec2<i32>(c + 1, seed)) - 1.0) * (f - 1.0);
    return 2.0 * mix(a, b, f * f * (3.0 - 2.0 * f));
}

// The skeleton of the massif: each crest is a straight piece from xy to zw, with y to the
// south. The main ridge (0 to 7) climbs from the south-west to the summit, crosses a col and
// the east peak, and falls away to the east. Spurs (8 to 15) leave it to both sides, each of
// its own length, so the outline has no mirrored pair. Pieces 8 and 9 are the north wall of
// the cirque that holds the tarn.
const CRESTS: i32 = 16;  // the length of CREST_LINE and CREST_HEIGHT
const SUMMIT = vec2<f32>(0.36, -0.06);
const CREST_LINE = array<vec4<f32>, 16>(
    vec4<f32>(0.06, 0.27, 0.16, 0.14),
    vec4<f32>(0.16, 0.14, 0.25, 0.02),
    vec4<f32>(0.25, 0.02, 0.36, -0.06),
    vec4<f32>(0.36, -0.06, 0.50, -0.11),
    vec4<f32>(0.50, -0.11, 0.63, -0.06),
    vec4<f32>(0.63, -0.06, 0.80, -0.10),
    vec4<f32>(0.80, -0.10, 1.00, -0.03),
    vec4<f32>(1.00, -0.03, 1.50, 0.12),
    vec4<f32>(0.36, -0.06, 0.33, -0.21),
    vec4<f32>(0.33, -0.21, 0.26, -0.29),
    vec4<f32>(0.63, -0.06, 0.75, -0.34),
    vec4<f32>(1.00, -0.03, 1.13, 0.22),
    vec4<f32>(0.36, -0.06, 0.47, 0.17),
    vec4<f32>(0.63, -0.06, 0.61, 0.10),
    vec4<f32>(0.80, -0.10, 0.90, 0.14),
    vec4<f32>(0.50, -0.11, 0.52, -0.22));
// The height of each crest at its two ends.
const CREST_HEIGHT = array<vec2<f32>, 16>(
    vec2<f32>(0.10, 0.50),
    vec2<f32>(0.50, 0.80),
    vec2<f32>(0.80, 1.00),
    vec2<f32>(1.00, 0.80),
    vec2<f32>(0.80, 0.92),
    vec2<f32>(0.92, 0.74),
    vec2<f32>(0.74, 0.56),
    vec2<f32>(0.56, 0.26),
    vec2<f32>(1.00, 0.70),
    vec2<f32>(0.70, 0.46),
    vec2<f32>(0.92, 0.20),
    vec2<f32>(0.56, 0.14),
    vec2<f32>(1.00, 0.28),
    vec2<f32>(0.92, 0.48),
    vec2<f32>(0.74, 0.38),
    vec2<f32>(0.80, 0.50));

// The plinth of the range: its middle (xy) and its half size (zw).
const PLINTH = vec4<f32>(0.66, 0.0, 0.65, 0.3);

// The height of a flank at a distance from its crest: a steep wall on a wide foot. Only a
// high crest has a wall; a low one is a rounded ridge of earth. The wall falls four times
// faster than the foot, so one exp gives both.
const WALL: f32 = 0.55;
const FOOT_REACH: f32 = 0.20;

fn wall_part(crest: f32) -> f32 {
    return WALL * smoothstep(0.3, 0.7, crest);
}

fn flank(d: f32, crest: f32) -> f32 {
    let foot = exp(-d / FOOT_REACH);
    let wall = foot * foot * foot * foot;
    let w = wall_part(crest);
    return crest * (w * wall + (1.0 - w) * foot);
}

fn flank_slope(d: f32, crest: f32) -> f32 {
    let foot = exp(-d / FOOT_REACH);
    let wall = foot * foot * foot * foot;
    let w = wall_part(crest);
    return crest * (4.0 * w * wall + (1.0 - w) * foot) / FOOT_REACH;
}

// The cirque has a flat floor with a tarn in it. The floor is a shallow bowl that the ground
// takes where it is lower, and a low moraine rings the water on the valley side.
const TARN = vec2<f32>(0.27, -0.15);
const TARN_FLOOR: f32 = 0.32;
const LAKE: f32 = 0.35;            // the level of the water
const TARN_LINING: f32 = 0.0075;  // the depth from one lining line to the next

// The bowl is longer toward the outlet in the west, and its floor is a little uneven.
fn cirque_floor(p: vec2<f32>) -> f32 {
    let d = (p - TARN) * vec2<f32>(select(1.0, 0.7, p.x < TARN.x), 1.5);
    return TARN_FLOOR + 15.0 * dot(d, d) + 0.012 * gnoise(p * 18.0 + vec2<f32>(5.0, 9.0));
}

// The stream leaves the tarn to the west: its line as y of x. The meander grows in smoothly
// from the outlet, so the line has no corner.
const OUTLET_X: f32 = 0.21;

fn stream_y(x: f32) -> f32 {
    let run = max(OUTLET_X - x, 0.0);
    let free = smoothstep(0.0, 0.25, run);
    return TARN.y + 0.25 * run * run / (run + 0.2) + free * (0.035 * sin(x * 6.0 + 2.0) + 0.012 * sin(x * 15.0));
}

fn stream_dist(p: vec2<f32>) -> f32 {
    let e = 0.004;
    let dy = (stream_y(p.x + e) - stream_y(p.x - e)) / (2.0 * e);
    return (p.y - stream_y(p.x)) / sqrt(1.0 + dy * dy);
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let x = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - 0.25 * k * x * x;
}

// The massif is drawn in a bent copy of the sheet, so no crest is ruler straight. The bend is
// zero at the summit, which keeps the survey point on its peak.
fn bent(p: vec2<f32>) -> vec2<f32> {
    let t = p - SUMMIT;
    let pin = 1.0 - exp(-dot(t, t) / 0.0025);
    let wide = vec2<f32>(gnoise(p * 4.0 + vec2<f32>(11.0, 4.0)), gnoise(p * 4.0 + vec2<f32>(-6.0, 15.0)));
    let fine = vec2<f32>(gnoise(p * 9.0 + vec2<f32>(3.0, -8.0)), gnoise(p * 9.0 + vec2<f32>(17.0, 2.0)));
    return p + pin * (0.035 * wide + 0.012 * fine);
}

struct Ground {
    h: f32,       // height
    bare: f32,    // height without the ribs of the flanks
    rock: f32,    // height of the massif alone, without the land round it
    sep: f32,     // how far the highest flank stands above the next one
    lake: f32,    // depth of the water, below 0 on land
    steep: f32,   // slope of the bare flanks, without their ribs, so it is smooth
    stream: f32,  // signed distance from the line of the stream
}

// Two flanks join in a rounded hollow, not in a fold: the massif is a smooth maximum of its
// flanks. Its width grows with their height, so the plain far away keeps its shape.
const JOIN: f32 = 0.12;

// p is the place on the sheet, m the same place in the bent copy.
fn ground(p: vec2<f32>, m: vec2<f32>) -> Ground {
    var out: Ground;
    var first = 0.0;
    var second = 0.0;
    var massif = 0.0;
    var bare = 0.0;
    for (var i = 0; i < CRESTS; i++) {
        let a = CREST_LINE[i].xy;
        let ab = CREST_LINE[i].zw - a;
        let am = m - a;
        let len = length(ab);
        let along = dot(am, ab) / len;
        let t = clamp(along / len, 0.0, 1.0);
        let dist = length(am - ab * t);
        let crest = mix(CREST_HEIGHT[i].x, CREST_HEIGHT[i].y, t);
        // A flank is never higher than this bound. One that is too low here to join the
        // blend, and to be one of the two highest, changes nothing: it is left out.
        if 1.26 * crest * exp(-dist / FOOT_REACH) <= min(second, 0.87 * massif) {
            continue;
        }
        // Ribs and couloirs run down the flank, across its crest, and on round its ends.
        let rib = noise1(along * 20.0, i) * smoothstep(0.0, 0.03, dist) * exp(-dist / 0.10);
        let smooth_flank = flank(dist, crest);
        let hi = smooth_flank * (1.0 + 0.25 * rib);
        // The share of this flank in the blend; the first one starts it.
        let k = JOIN * max(massif, hi);
        let x = select(1.0, clamp(0.5 + 0.5 * (hi - massif) / max(k, 1e-6), 0.0, 1.0), i > 0);
        massif = mix(massif, hi, x) + k * x * (1.0 - x);
        bare = mix(bare, smooth_flank, x) + k * x * (1.0 - x);
        out.steep = mix(out.steep, flank_slope(dist, crest), x);
        second = max(second, min(first, hi));
        first = max(first, hi);
    }
    out.sep = first - second;
    out.rock = massif;

    // The land round the massif: a gentle fall to the west, and a broad plinth under the range,
    // so the low contours run round the whole massif and not round each spur.
    let base = (p - PLINTH.xy) / PLINTH.zw;
    var h = massif + 0.10 + 0.16 * p.x + 0.2 * exp(-dot(base, base))
        + 0.08 * gnoise(p * 1.0 + vec2<f32>(3.7, 1.3))
        + 0.03 * gnoise(p * 2.4 + vec2<f32>(-4.1, 7.9));
    let bowl = cirque_floor(p);
    h = smin(h, bowl, 0.04);
    // The moraine: next to the water no ground lies below its level.
    h = max(h, LAKE + 0.004 - 2.0 * max(bowl - LAKE - 0.004, 0.0));
    out.lake = LAKE - bowl;

    // The stream cuts its bed down to a line that falls evenly from the lake, and a small notch
    // under it, so each contour bends upstream where it crosses the water.
    let run = OUTLET_X - p.x;
    let bed = LAKE - 0.005 - 0.24 * run;
    let sd = stream_dist(p);
    let over = h - bed;
    let cut = 0.5 * (over + sqrt(over * over + 0.0004));
    let leave = smoothstep(-0.03, 0.05, run);
    h -= leave * (cut * exp(-sd * sd / 0.006) + 0.015 * exp(-sd * sd / 0.002));
    out.stream = sd;

    out.h = h;
    out.bare = h + bare - massif;
    return out;
}

// Coverage of a line of the given width at the given distance from its axis, in pixels.
fn stroke(dist: f32, width: f32) -> f32 {
    let w = max(width, 1.0);
    return min(width, 1.0) * clamp(0.5 * w + 0.5 - dist, 0.0, 1.0);
}

// Rock hachures hang in rows from the contours. A stroke starts on the contour above the pixel
// and runs down the fall line of the pixel, a wedge that thins toward its foot. Its head is a
// point of a jittered grid that lies near that contour, so the strokes stand at uneven places
// along the row, as a hand draws them, and no cell edge shows.
const HACHURE_STEP: f32 = 4.5;  // the mean distance of two strokes in a row, in thousandths of a unit
const ROW_DEPTH: f32 = 16.0;    // the least depth of a row, in thousandths of a unit

// One row. below is the distance in pixels of the pixel under the row's contour, reach the
// length of its strokes in pixels, and keep the share of its strokes that it draws.
fn hachure_row(px: vec2<f32>, up: vec2<f32>, below: f32, reach: f32, keep: f32, shade: f32, spacing: f32, lu: f32) -> f32 {
    let root = (px + up * below) / spacing;
    let across = vec2<f32>(-up.y, up.x);
    let width = lu * mix(0.9, 1.8, shade * shade) * mix(1.0, 0.3, clamp(below / reach, 0.0, 1.0));
    let start = clamp(below - 0.5 * lu + 0.5, 0.0, 1.0);
    let base = floor(root);
    var ink = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let cell = base + vec2<f32>(f32(i), f32(j));
            let id = vec2<i32>(cell);
            let head = (cell + vec2<f32>(hash1(id), hash1(id + vec2<i32>(57, 91))) - root) * spacing;
            // A point starts a stroke in this row only when it lies near the row's contour.
            let near = clamp(0.5 * spacing + 0.5 - abs(dot(head, up)), 0.0, 1.0);
            let drawn = step(hash1(id + vec2<i32>(13, 201)), keep);
            let len = reach * (0.75 + 0.25 * hash1(id + vec2<i32>(23, 7)));
            let ends = clamp(len - below + 0.5, 0.0, 1.0);
            ink = max(ink, stroke(abs(dot(head, across)), width) * near * drawn * ends);
        }
    }
    return ink * start;
}

// The rows sit on every contour, or on every second, fourth, ... one where the contours
// crowd, so a row is one to two ROW_DEPTH deep. Between two steps the rows that will drop
// out thin away, and the strokes of the rows that stay grow to fill their place. A flank in
// the shade gets more, longer and wider strokes. A small picture gets shallower rows and
// closer strokes, so a narrow wall still holds whole ones; scale is a thousandth of a unit.
fn hachures(px: vec2<f32>, up: vec2<f32>, h: f32, gp: f32, shade: f32, scale: f32, lu: f32) -> f32 {
    let spacing = HACHURE_STEP * max(scale, 0.8);
    let lod = max(log2(ROW_DEPTH * max(scale, 0.45) * gp / CONTOUR), 0.0);
    let thin = fract(lod);
    let rows = CONTOUR * exp2(floor(lod));
    let fill = mix(0.45, 0.95, shade);
    let keep = mix(0.2, 1.0, shade);
    let vc = h / (2.0 * rows);
    let below_c = (ceil(vc) - vc) * 2.0 * rows / gp;
    var ink = hachure_row(px, up, below_c, mix(rows, 2.0 * rows, thin) / gp * fill, keep, shade, spacing, lu);
    let vf = h / rows;
    let top = ceil(vf);
    // The rows between two of the coarser step, while they last.
    if fract(0.5 * top) > 0.25 {
        let below_f = (top - vf) * rows / gp;
        ink = max(ink, hachure_row(px, up, below_f, rows / gp * fill, keep * (1.0 - thin), shade, spacing, lu));
    }
    return ink;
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
    // One map unit in pixels, and the middle of the view. A tall screen sees a narrower strip
    // that is moved east, so the massif stays the subject of the sheet.
    let narrow = 1.0 - smoothstep(0.56, 1.6, res.x / res.y);
    let unit = min(res.y, res.x / mix(1.6, 1.15, narrow));
    let view = vec2<f32>(mix(0.1, 0.45, narrow), 0.0);
    let q = frag_coord - 0.5 * res;
    let p = q / unit + view;
    // One line width in pixels.
    let lu = max(1.0, unit / 1000.0);

    let m = bent(p);
    let gr = ground(p, m);
    let h = gr.h;
    let g = vec2<f32>(dpdxFine(h), dpdyFine(h));
    let gp = max(length(g), 1e-6);
    let up = g / gp;
    let slope = gp * unit;
    // The hachures are laid out on the ground without its ribs, so a stroke runs straight
    // and whole; the ribs still show in their weight, through the light.
    let gb = vec2<f32>(dpdxFine(gr.bare), dpdyFine(gr.bare));
    let gb_len = max(length(gb), 1e-6);

    // The light turns once in the hour. A flank that faces away from it gets more ink; flat
    // ground has no flank and stays in between.
    let ang = -0.75 * PI + 2.0 * PI * fract(hourly(1.0) * kabe.time / 3600.0);
    let light = vec2<f32>(cos(ang), sin(ang));
    let shade = 0.5 + 0.5 * dot(up, light) * smoothstep(0.4, 3.0, slope);

    // The tarn, with the distance from its shore in pixels.
    let depth = gr.lake;
    let depth_step = max(length(vec2<f32>(dpdx(depth), dpdy(depth))), 1e-6);
    let shore_px = depth / depth_step;
    let wet = clamp(shore_px + 0.5, 0.0, 1.0);
    // A small gap is left where a contour meets the water plate.
    let dry = clamp(-shore_px - lu, 0.0, 1.0);

    // The plates: steep high ground is rock and carries hachures, the rest is earth with
    // contours. The rock runs down its walls to their foot, and its edge is broken, so the
    // walls stand as outcrops over their scree and no ring of contours draws the outline. The
    // edge is sharp, as the edge of a plate is, so no line fades out across it.
    let outcrop = 1.0 + 0.4 * gnoise(p * 9.0 + vec2<f32>(-2.0, 6.0));
    let on_rock = (gr.steep * outcrop - 2.0) / 0.4;
    let rock = clamp(on_rock / max(fwidth(on_rock), 1e-6) + 0.5, 0.0, 1.0) * (1.0 - wet);
    let earth = 1.0 - rock;

    // Earth plate: contours, every fifth one an index line. Where the plain contours crowd closer
    // than a few pixels (a small screen), only the index lines stay.
    let v = h / CONTOUR;
    let gap = CONTOUR / gp;
    let d1 = abs(fract(v - 0.5) - 0.5) * gap;
    let thin = stroke(d1, lu * (0.8 + 0.5 * shade)) * 0.38 * smoothstep(2.5, 5.0, gap);
    let d5 = abs(fract(v / 5.0 - 0.5) - 0.5) * gap * 5.0;
    let index = stroke(d5, lu * (1.3 + 0.8 * shade)) * 0.52;
    let lines = max(thin, index);
    var ink = lines * earth * dry;

    // Rock plate: hachures. A crest has no line of its own: it is where the strokes of two
    // flanks part. A stroke prints a little lighter than an index line and is never wider.
    if rock > 0.0 {
        ink = max(ink, hachures(p * unit, gb / gb_len, gr.bare, gb_len, shade, unit / 1000.0, lu) * rock * 0.5);
    }

    // Scree: stipple below the walls, in fans under the gullies. A fan is where the two flanks
    // stand near the same height; that is measured against their height, so it widens downhill.
    let cs = 4.5 * lu;
    let cell = vec2<i32>(floor(frag_coord / cs));
    let jit = vec2<f32>(hash1(cell), hash1(cell + vec2<i32>(91, 17)));
    let grain_mid = (vec2<f32>(cell) + 0.22 + 0.56 * jit) * cs;
    let foot = smoothstep(0.9, 1.5, gr.steep) * earth * smoothstep(0.15, 0.22, gr.rock);
    let fan = 1.0 - smoothstep(0.0, 0.05, gr.sep / max(gr.rock, 0.05));
    let scree = foot * fan;
    let has_grain = step(hash1(cell + vec2<i32>(5, 143)), 0.6 * scree);
    ink = max(ink, clamp(0.8 * lu + 0.5 - length(frag_coord - grain_mid), 0.0, 1.0) * has_grain * 0.6 * (1.0 - wet));

    // The survey point on the summit: a small triangle with a dot.
    let t = (p - SUMMIT) * unit;
    let tri = max(t.y, max(0.866 * t.x - 0.5 * t.y, -0.866 * t.x - 0.5 * t.y)) - 3.6 * lu;
    let point = max(stroke(abs(tri), lu), clamp(1.2 * lu + 0.5 - length(t), 0.0, 1.0));
    ink = max(ink * smoothstep(1.0, 3.0, tri), point * 0.75);

    // Furniture: graticule crosses over the sheet and ticks on its edge.
    let gq = (fract(p / GRATICULE_STEP) - 0.5) * GRATICULE_STEP * unit;
    let ag = abs(gq);
    let arm = 5.0 * lu;
    let mark = max(
        stroke(ag.x, lu) * clamp(arm + 0.5 - ag.y, 0.0, 1.0),
        stroke(ag.y, lu) * clamp(arm + 0.5 - ag.x, 0.0, 1.0));
    let edge = 0.5 * res - abs(q);
    let tick = max(
        stroke(ag.x, lu) * clamp(9.0 * lu + 0.5 - edge.y, 0.0, 1.0),
        stroke(ag.y, lu) * clamp(9.0 * lu + 0.5 - edge.x, 0.0, 1.0));
    ink = max(ink, max(mark, tick) * 0.5);

    // Water plate: the shore of the tarn, two lining lines that open toward its middle, and
    // the stream. The linings need room, so a small sheet keeps only the shore. The second
    // motion: a slow swell in the width of the linings (K = 6).
    let lined = step(540.0, unit);
    let ring = clamp(round(depth / TARN_LINING), 1.0, 2.0);
    let swell = 0.5 + 0.5 * cos(2.0 * PI * (fract(hourly(6.0) * kabe.time / 3600.0) - ring / 3.0));
    let lining = stroke(abs(depth - ring * TARN_LINING) / depth_step, lu * mix(0.6, 1.0, swell)) * step(lu, shore_px) * lined;
    var water = max(stroke(abs(shore_px), 1.5 * lu), 0.8 * lining);
    let run = OUTLET_X - p.x;
    let brook = stroke(abs(gr.stream) * unit, lu * mix(0.9, 1.6, clamp(run, 0.0, 1.0))) * step(0.0, run) * (1.0 - wet);
    water = max(water, 0.9 * brook);

    // Dark ink on light paper reads weaker than light ink on dark paper, so it prints fuller.
    let lum = vec3<f32>(0.2126, 0.7152, 0.0722);
    let full = 1.0 + 0.5 * smoothstep(-0.1, 0.1, dot(background - foreground, lum));
    var col = mix(background, foreground, min(ink * full, 1.0));
    col = mix(col, accent, min(water * full, 1.0));
    let dith = (hash1(vec2<i32>(frag_coord)) - 0.5) / 255.0;
    return vec4<f32>(col + dith, 1.0);
}
