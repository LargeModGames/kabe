// Survey Sheet: Upland. A survey sheet of a gentle upland, printed in three plates: earth and
// rock in the ink of the foreground, one lake with its stream in the accent, on plain paper.

const TAU: f32 = 6.28318531;

const INTERVAL: f32 = 0.05;   // height between two contours
const LAKE: f32 = -0.33;      // level of the lake, half way between two contours
const GRATICULE: f32 = 0.5;   // distance of the graticule crosses, in map units
const GRATICULE_ORIGIN = vec2<f32>(0.25, 0.375);  // keeps the crosses off the summit and the lake

// The strength of each class of mark, as the step of brightness it shows on the paper.
const CONTOUR_INK: f32 = 0.20;
const INDEX_INK: f32 = 0.30;
const HACHURE_INK: f32 = 0.34;
const STIPPLE_INK: f32 = 0.30;
const TICK_INK: f32 = 0.26;
const SHEET_INK: f32 = 0.22;
const SHORE_INK: f32 = 0.36;
const LINING_INK: f32 = 0.20;

fn hash_u(c: vec2<i32>) -> u32 {
    var x = bitcast<u32>(c.x) * 0x8da6b343u + bitcast<u32>(c.y) * 0xd8163841u;
    x = (x ^ (x >> 16u)) * 0x7feb352du;
    x = (x ^ (x >> 15u)) * 0x846ca68bu;
    return x ^ (x >> 16u);
}

fn hash1(c: vec2<i32>) -> f32 {
    return f32(hash_u(c) >> 8u) / 16777216.0;
}

// Gradient noise with eight fixed corner directions, so it needs no sin or cos.
const DIRECTIONS = array<vec2<f32>, 8>(
    vec2<f32>(1.0, 0.0), vec2<f32>(0.7071, 0.7071), vec2<f32>(0.0, 1.0), vec2<f32>(-0.7071, 0.7071),
    vec2<f32>(-1.0, 0.0), vec2<f32>(-0.7071, -0.7071), vec2<f32>(0.0, -1.0), vec2<f32>(0.7071, -0.7071));

fn corner(c: vec2<i32>) -> vec2<f32> {
    return DIRECTIONS[hash_u(c) & 7u];
}

fn fade(f: f32) -> f32 {
    return f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
}

fn gnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let c = vec2<i32>(i);
    let a = dot(corner(c), f);
    let b = dot(corner(c + vec2<i32>(1, 0)), f - vec2<f32>(1.0, 0.0));
    let d = dot(corner(c + vec2<i32>(0, 1)), f - vec2<f32>(0.0, 1.0));
    let e = dot(corner(c + vec2<i32>(1, 1)), f - vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, fade(f.x)), mix(d, e, fade(f.x)), fade(f.y)) * 1.4;
}

// Gradient noise along a line, for the profiles of the ridge.
fn gnoise1(x: f32, row: i32) -> f32 {
    let i = floor(x);
    let f = x - i;
    let slope_a = hash1(vec2<i32>(i32(i), row)) * 2.0 - 1.0;
    let slope_b = hash1(vec2<i32>(i32(i) + 1, row)) * 2.0 - 1.0;
    return mix(slope_a * f, slope_b * (f - 1.0), fade(f)) * 2.0;
}

// The ridge: a long hill with a steep south-east flank. Its frame is the place along the
// axis and across it, positive on the steep flank.
const RIDGE_CENTER = vec2<f32>(0.60, -0.30);
const RIDGE_AXIS = vec2<f32>(0.8, -0.6);

fn ridge_frame(p: vec2<f32>) -> vec2<f32> {
    let m = p - RIDGE_CENTER;
    return vec2<f32>(dot(m, RIDGE_AXIS), dot(m, vec2<f32>(-RIDGE_AXIS.y, RIDGE_AXIS.x)));
}

// The crest rises and falls and the flanks swell along the axis only, so the fall lines
// stay close to square with it.
fn ridge_height(f: vec2<f32>) -> f32 {
    let crest = 1.0 + 0.22 * gnoise1(f.x * 4.0 + 0.4, 7);
    let swell = 1.0 + 0.25 * gnoise1(f.x * 7.0 + 0.4, -3);
    let a = f.x / 0.40;
    let b = f.y / (select(0.20, 0.13, f.y > 0.0) * swell);
    return 0.85 * crest * exp(-a * a - b * b);
}

// The knoll: the end of the spur south of the stream, with a steep west face on a wide arc.
// The face is nearly straight and the top runs out to the north, so no closed contour sits
// inside the arc of hachures. Its frame is the place along the arc (positive to the south)
// and the distance outside it, so the fall lines of the face run square to the arc.
const KNOLL_CENTER = vec2<f32>(0.20, 0.32);
const KNOLL_RADIUS: f32 = 0.5;

fn knoll_frame(p: vec2<f32>) -> vec2<f32> {
    let d = p - KNOLL_CENTER - vec2<f32>(KNOLL_RADIUS, 0.0);
    return vec2<f32>(KNOLL_RADIUS * atan2(d.y, -d.x), length(d) - KNOLL_RADIUS);
}

fn knoll_height(f: vec2<f32>) -> f32 {
    let a = f.x / 0.18;
    let b = f.y / select(0.12, 0.05, f.y > 0.0);
    return 0.08 * exp(-a * a - b * b);
}

// A patch of rock drawing: an oval in the place along its hill and the height. Its level
// leans with the ground along the hill. The value is positive inside.
struct Patch {
    along: f32,
    half_along: f32,
    level: f32,
    lean: f32,
    half_height: f32,
}

// The patches, the kettles, the summit and the floor of the stream were measured on this
// ground. Measure them again when ground() changes.
const RIDGE_ROCK = Patch(-0.08, 0.24, 0.58, 0.3, 0.28);
const RIDGE_BACK = Patch(-0.08, 0.16, 0.70, 0.1, 0.12);
const KNOLL_FACE = Patch(0.0, 0.10, 0.10, 0.0, 0.06);
const SUMMIT = vec2<f32>(0.523, -0.241);

fn patch_inside(along: f32, h: f32, zone: Patch) -> f32 {
    let a = (along - zone.along) / zone.half_along;
    let b = (h - zone.level - zone.lean * along) / zone.half_height;
    return 1.0 - a * a - b * b;
}

// How fast patch_inside changes along the hill at a fixed height.
fn patch_inside_rate(along: f32, h: f32, zone: Patch) -> f32 {
    let a = (along - zone.along) / zone.half_along;
    let b = (h - zone.level - zone.lean * along) / zone.half_height;
    return -2.0 * a / zone.half_along + 2.0 * b * zone.lean / zone.half_height;
}

// The kettles: closed hollows with a flat floor. xy is the middle, z the radius, w the
// depth. Each is as deep as its ground needs to hold one closed contour well down in the
// hollow, apart from the contours around it. The first one lies on the plain. The last one
// deepens a wide natural hollow south of the sheet, which only a tall screen shows.
const KETTLE_COUNT = 4;
const KETTLES = array<vec4<f32>, KETTLE_COUNT>(
    vec4<f32>(-0.600, 0.380, 0.046, 0.060),
    vec4<f32>(0.611, 0.167, 0.044, 0.045),
    vec4<f32>(0.463, 0.315, 0.040, 0.045),
    vec4<f32>(0.615, 0.637, 0.260, 0.025));

fn kettle_depth(p: vec2<f32>, k: vec4<f32>) -> f32 {
    let d = p - k.xy;
    let turn = atan2(d.y, d.x);
    let rim = k.z * (1.0 + 0.10 * sin(2.0 * turn + 9.0 * k.x) + 0.05 * sin(3.0 * turn + 5.0 * k.y));
    return k.w * smoothstep(1.0, 0.35, length(d) / rim);
}

const LAKE_CENTER = vec2<f32>(-0.42, 0.08);

// The stream runs from its spring at the foot of the ridge to the lake.
const STREAM_MOUTH: f32 = -0.30;
const STREAM_SPRING: f32 = 0.22;

fn stream_y(x: f32) -> f32 {
    return 0.07 + 0.035 * sin(x * 11.0 + 0.8) + 0.012 * sin(x * 27.0 + 2.0) - 0.12 * x;
}

fn stream_dist(p: vec2<f32>) -> f32 {
    let e = 0.004;
    let slope = (stream_y(p.x + e) - stream_y(p.x - e)) / (2.0 * e);
    return (p.y - stream_y(p.x)) / sqrt(1.0 + slope * slope);
}

// The height of the stream bed along x, falling to the lake.
fn stream_floor(x: f32) -> f32 {
    return 0.05 + 0.9 * x - 0.68 * x * x - 0.1 * smoothstep(-0.18, -0.32, x);
}

struct Ground {
    h: f32,
    ridge: vec2<f32>,
    knoll: vec2<f32>,
    basin: f32,
}

// The plain: flat land west and north of the stream, so the left and upper part of the
// sheet stay quiet behind icons. Its level lies between two contours, so only the lake and
// the kettle draw lines on it. 1 on the plain, 0 in the hills.
const PLAIN: f32 = -0.175;

fn plain_share(p: vec2<f32>) -> f32 {
    let west = smoothstep(-0.10, -0.40, p.x);
    // North of the stream the plain reaches east up to the back of the ridge, so on a tall
    // screen its edge follows the ridge and does not run straight up to the top.
    let beyond_ridge = smoothstep(-0.32, -0.75, ridge_frame(p).y);
    let open = 1.0 - (1.0 - smoothstep(0.32, 0.12, p.x)) * (1.0 - beyond_ridge);
    let north = smoothstep(-0.08, -0.28, p.y) * open;
    return 1.0 - (1.0 - west) * (1.0 - north);
}

fn ground(p: vec2<f32>) -> Ground {
    let wp = p + 0.05 * vec2<f32>(gnoise(p * 1.7 + vec2<f32>(11.0, 4.0)), gnoise(p * 1.7 + vec2<f32>(-6.0, 15.0)));
    let rolling = 0.22 * gnoise(p * 1.1)
        + 0.035 * gnoise(p * 2.5 + vec2<f32>(-4.1, 7.9))
        + 0.16 * p.x - 0.08 * p.y;
    let plain = PLAIN + 0.02 * gnoise(p * 0.8 + vec2<f32>(3.0, -2.0));
    var h = mix(rolling, plain, plain_share(wp));
    let ridge = ridge_frame(wp);
    h += ridge_height(ridge);
    let knoll = knoll_frame(wp);
    h += knoll_height(knoll);
    let l = wp - LAKE_CENTER;
    let lr = vec2<f32>(l.x * 0.95 + l.y * 0.31, -l.x * 0.31 + l.y * 0.95);
    // The basin has a short bank, so the contours around the lake keep close to the shore.
    let s = lr.x * lr.x / 0.07 + lr.y * lr.y / 0.022;
    let basin = exp(-s * s);
    h -= 0.42 * basin;
    for (var i = 0; i < KETTLE_COUNT; i++) {
        h -= kettle_depth(p, KETTLES[i]);
    }
    // Near the stream the ground takes the form of a V-shaped valley whose floor falls to the
    // lake, so each contour bends upstream where it crosses the water.
    let sd = stream_dist(p);
    let valley = stream_floor(p.x) + 1.2 * sqrt(sd * sd + 0.00004);
    let reach = exp(-sd * sd / 0.0036) * smoothstep(STREAM_MOUTH - 0.01, STREAM_MOUTH + 0.06, p.x) * smoothstep(STREAM_SPRING + 0.03, STREAM_SPRING - 0.05, p.x);
    h = mix(h, valley, reach);
    return Ground(h, ridge, knoll, basin);
}

// Coverage of a line of the given width in pixels at the given distance from its axis.
fn stroke(dist: f32, width: f32) -> f32 {
    let w = max(width, 1.0);
    return min(width, 1.0) * clamp(0.5 * w + 0.5 - dist, 0.0, 1.0);
}

// A pattern step in map units, doubled until it spans min_px pixels, so a small picture
// shows a thinned copy of the same pattern.
fn pattern_step(size: f32, min_px: f32, unit: f32) -> f32 {
    return size * exp2(max(0.0, ceil(log2(min_px / (size * unit)))));
}

// The rock patch under a pixel. along is the place along its hill, d_along its change for
// one pixel, and speed the change of along for one pixel along the contour.
struct Rock {
    found: bool,
    zone: Patch,
    along: f32,
    d_along: vec2<f32>,
    speed: f32,
}

// One patch on each flank of the ridge and one on the west face of the knoll.
fn rock_at(gr: Ground, uphill: vec2<f32>) -> Rock {
    // Derivatives first: they need every pixel of the quad.
    let d_ridge = vec2<f32>(dpdxFine(gr.ridge.x), dpdyFine(gr.ridge.x));
    let d_knoll = vec2<f32>(dpdxFine(gr.knoll.x), dpdyFine(gr.knoll.x));
    // The speed is set at the end, for every patch the same way.
    var rock = Rock(false, RIDGE_ROCK, 0.0, vec2<f32>(0.0), 0.0);
    let on_ridge = abs(gr.ridge.x + 0.08) < 0.4;
    if (on_ridge && gr.ridge.y > 0.0 && gr.ridge.y < 0.2) {
        rock = Rock(true, RIDGE_ROCK, gr.ridge.x, d_ridge, 0.0);
    } else if (on_ridge && gr.ridge.y <= 0.0 && gr.ridge.y > -0.3) {
        rock = Rock(true, RIDGE_BACK, gr.ridge.x, d_ridge, 0.0);
    } else if (abs(gr.knoll.x) < 0.2 && gr.knoll.y > 0.0 && gr.knoll.y < 0.15) {
        rock = Rock(true, KNOLL_FACE, gr.knoll.x, d_knoll, 0.0);
    }
    let across = vec2<f32>(-uphill.y, uphill.x);
    rock.speed = max(abs(dot(rock.d_along, across)), 0.3 * length(rock.d_along));
    return rock;
}

// Hachures in one patch: wedge strokes in rows, one row below each contour. A stroke runs
// down the fall line from its head on the contour; the heads are spaced along the hill.
// Every stroke inside the patch has its full length, so the rows end where the contours stop.
fn hachures(rock: Rock, v: f32, gap: f32, uphill: vec2<f32>, weight: f32, spacing: f32, longest: f32, lu: f32) -> f32 {
    if (!rock.found) {
        return 0.0;
    }
    let top = ceil(v);
    let below = (top - v) * gap;
    let head = rock.along + dot(rock.d_along, uphill * below);
    let row = i32(top);
    let stagger = 0.5 * f32(row & 1);
    let slot = floor(head / spacing - stagger);
    let id = vec2<i32>(i32(slot), row);
    let center = (slot + stagger + 0.5 + 0.3 * (hash1(id) - 0.5)) * spacing;
    let inside = patch_inside(center, (top - 0.5) * INTERVAL, rock.zone);
    let heavy = 0.4 + 0.6 * weight;
    let reach = min(mix(0.4, 0.95, heavy) * gap, longest) * (0.85 + 0.3 * hash1(id + vec2<i32>(7, 3)));
    // The head is at least one pixel wide, so a small picture keeps whole strokes.
    let width = max(lu * mix(0.5, 1.6, heavy), 1.0) * clamp(1.0 - below / reach, 0.0, 1.0);
    return stroke(abs(head - center) / rock.speed, width) * clamp(below - 0.3 * lu, 0.0, 1.0) * step(0.0, inside);
}

// Kettle ticks: short ticks from the closed contour of the nearest kettle, each down the
// fall line into the hollow. A tick starts at the contour just uphill of the pixel.
fn kettle_ticks(p: vec2<f32>, v: f32, gap: f32, uphill: vec2<f32>, unit: f32, lu: f32) -> f32 {
    var kettle = KETTLES[0];
    for (var i = 1; i < KETTLE_COUNT; i++) {
        let k = KETTLES[i];
        if (length(p - k.xy) / k.z < length(p - kettle.xy) / kettle.z) {
            kettle = k;
        }
    }
    let below = (ceil(v) - v) * gap;
    let head = p + uphill * below / unit - kettle.xy;
    let count = max(5.0, round(TAU * 0.6 * kettle.z / pattern_step(0.02, 6.0, unit)));
    let side = abs(fract(atan2(head.y, head.x) / TAU * count) - 0.5) / count * TAU * length(head) * unit;
    let from_middle = p - kettle.xy;
    let outward = smoothstep(0.1, 0.5, dot(uphill, from_middle) / max(length(from_middle), 1e-5));
    // Only the closed contour gets ticks: it lies well down in the hollow.
    let in_bowl = step(0.35 * kettle.w, kettle_depth(head + kettle.xy, kettle));
    let tick = max(4.5 * lu, 2.5);
    return stroke(side, max(0.9 * lu, 1.0)) * clamp(tick + 0.5 - below, 0.0, 1.0) * outward * in_bowl;
}

// Stipple: scree at the foot of the steep flank of the ridge and gravel where the stream
// meets the lake. One grain at most in each cell. The scree is densest at its lower edge,
// which is a clear line along the foot; it thins up the slope.
const SCREE_FOOT: f32 = 0.19;
const SCREE_DEPTH: f32 = 0.06;

fn gravel(p: vec2<f32>, gr: Ground, d_across: vec2<f32>, unit: f32, lu: f32) -> f32 {
    let cell_size = pattern_step(0.0055, 4.0, unit);
    let cell = vec2<i32>(floor(p / cell_size));
    let jitter = vec2<f32>(hash1(cell + vec2<i32>(3, 0)), hash1(cell + vec2<i32>(91, 17)));
    let center = (vec2<f32>(cell) + 0.22 + 0.56 * jitter) * cell_size;
    // The density is judged at the grain, so the lower edge never cuts a grain.
    let across = gr.ridge.y + dot(d_across, (center - p) * unit);
    let up = (SCREE_FOOT - across) / SCREE_DEPTH;
    let along = (gr.ridge.x + 0.1) / 0.17;
    let scree = step(0.0, up) * clamp(1.0 - up, 0.0, 1.0) * clamp(1.0 - along * along, 0.0, 1.0);
    let mouth = vec2<f32>(STREAM_MOUTH + 0.06, stream_y(STREAM_MOUTH + 0.06));
    let delta = smoothstep(0.08, 0.0, length(center - mouth)) * smoothstep(0.06, 0.0, gr.h - LAKE);
    let density = 0.45 * max(scree, delta);
    let grain = clamp(1.2 * lu + 0.5 - length(p - center) * unit, 0.0, 1.0);
    return grain * step(hash1(cell + vec2<i32>(5, 143)), density);
}

// Sheet furniture without text: graticule crosses and ticks where the graticule meets the
// top, bottom and right edge of the sheet. The left tenth, where the desktop puts its
// icons, gets none.
fn sheet_marks(p: vec2<f32>, frag_coord: vec2<f32>, res: vec2<f32>, unit: f32, lu: f32) -> f32 {
    let q = (p - GRATICULE_ORIGIN) / GRATICULE;
    let ag = abs((q - round(q)) * GRATICULE * unit);
    let meridian_x = (GRATICULE_ORIGIN.x + round(q.x) * GRATICULE) * unit + 0.5 * res.x;
    let arm = max(3.0, 0.0055 * unit);
    let crosses = max(
        stroke(ag.x, lu) * clamp(arm + 0.5 - ag.y, 0.0, 1.0),
        stroke(ag.y, lu) * clamp(arm + 0.5 - ag.x, 0.0, 1.0));
    let edge = vec2<f32>(res.x - frag_coord.x, 0.5 * res.y - abs(frag_coord.y - 0.5 * res.y));
    let edge_ticks = max(
        stroke(ag.x, lu) * clamp(2.0 * arm + 0.5 - edge.y, 0.0, 1.0),
        stroke(ag.y, lu) * clamp(2.0 * arm + 0.5 - edge.x, 0.0, 1.0));
    return max(crosses, edge_ticks) * step(0.1 * res.x, meridian_x);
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
    // One map unit in pixels. A tall screen gets a smaller unit, so the lake and the ridge stay on the sheet.
    let unit = min(res.y, res.x / 1.6);
    let p = (frag_coord - 0.5 * res) / unit;
    let lu = pow(max(unit / 1000.0, 1.0), 0.75);

    let gr = ground(p);
    let g = vec2<f32>(dpdxFine(gr.h), dpdyFine(gr.h));
    let d_across = vec2<f32>(dpdxFine(gr.ridge.y), dpdyFine(gr.ridge.y));
    let slope = max(length(g), 1e-7);
    let uphill = g / slope;
    let v = gr.h / INTERVAL;
    let gap = INTERVAL / slope;

    // Ink strength: each mark shows the same step of brightness in any theme.
    let lum = vec3<f32>(0.2126, 0.7152, 0.0722);
    let ink_gain = 1.0 / max(abs(dot(foreground - background, lum)), 0.1);
    let water_gain = 1.0 / max(abs(dot(accent - background, lum)), 0.1);

    // The weight hand turns once in the hour (K = 1). It starts on the steep south-east flank
    // of the ridge. The flank that faces it gets wider, stronger contours and hachures: on
    // light paper that ink reads as shade, on dark paper as light, so the relief reads in both.
    let angle = 0.93 + TAU * fract(hourly(1.0) * kabe.time / 3600.0);
    let hand = vec2<f32>(cos(angle), sin(angle));
    let weight = 0.5 - 0.5 * dot(uphill, hand);

    let rock = rock_at(gr, uphill);
    let hach_step = pattern_step(0.0055, 4.0, unit);
    let hach = hachures(rock, v, gap, uphill, weight, hach_step, 24.0 * lu, lu);

    // Contours. An intermediate contour stops a small register gap before the row of
    // hachures that hangs from it, judged at the level of that row; the index contours run
    // through.
    let row_level = (round(v) - 0.5) * INTERVAL;
    let cut = patch_inside(rock.along, row_level, rock.zone);
    let cut_px = cut / max(abs(patch_inside_rate(rock.along, row_level, rock.zone)) * rock.speed, 1e-6);
    let register_gap = 2.5 * lu + 0.5 * hach_step * unit;
    let open = select(1.0, clamp(-cut_px - register_gap + 0.5, 0.0, 1.0), rock.found);
    let d1 = abs(fract(v + 0.5) - 0.5) * gap;
    let d5 = abs(fract(v / 5.0 + 0.5) - 0.5) * 5.0 * gap;
    let contour = stroke(d1, lu * (0.7 + 0.6 * weight)) * open;
    let index = stroke(d5, lu * (1.2 + 0.8 * weight));
    var ink = contour * CONTOUR_INK * (0.75 + 0.5 * weight);
    ink = max(ink, index * INDEX_INK * (0.8 + 0.4 * weight));
    ink = max(ink, hach * HACHURE_INK);
    ink = max(ink, kettle_ticks(p, v, gap, uphill, unit, lu) * TICK_INK);

    // Stipple keeps a little paper around the lines it meets.
    let clear = clamp(min(d1, d5) - 2.5 * lu, 0.0, 1.0);
    ink = max(ink, gravel(p, gr, d_across, unit, lu) * clear * (1.0 - hach) * STIPPLE_INK);

    // The lake covers the land plates. Only the one basin holds water; other ground below
    // the level of the lake stays land.
    let in_basin = gr.basin > 0.25;
    let shore = (gr.h - LAKE) / slope;
    let land = select(1.0, clamp(shore + 0.5, 0.0, 1.0), in_basin);
    ink *= land;

    // Sheet furniture prints over the land and keeps a little paper around the survey point.
    let t = (p - SUMMIT) * unit;
    let tri = max(t.y, max(0.866 * t.x - 0.5 * t.y, -0.866 * t.x - 0.5 * t.y)) - max(3.0, 0.004 * unit);
    let point = max(stroke(abs(tri), lu), clamp(1.2 * lu + 0.5 - length(t), 0.0, 1.0));
    ink = max(ink * smoothstep(1.0, 3.0, tri), max(sheet_marks(p, frag_coord, res, unit, lu), point) * SHEET_INK);

    // Water plate: the shore line, two lining lines whose spacing opens toward the
    // middle, and the stream. Every line keeps a full pixel; the spacing makes the tone.
    let depth = max(LAKE - gr.h, 0.0);
    let lq = sqrt(depth / 0.004);
    let line_n = round(lq);
    let line_gap = 2.0 * sqrt(max(depth, 1e-5) * 0.004) / slope;
    // The only other motion: a faint swell of width that runs in through the lining lines (K = 6).
    let swell = 0.5 + 0.5 * cos(TAU * (fract(hourly(6.0) * kabe.time / 3600.0) - line_n / 5.0));
    let lining = stroke(abs(lq - line_n) * line_gap, max(0.8 * lu, 1.0) * (1.0 + 0.3 * swell))
        * step(0.5, line_n) * step(line_n, 2.0);
    let shore_line = stroke(abs(shore), max(lu, 1.0));
    var water = select(0.0, max(lining * LINING_INK, shore_line * SHORE_INK), in_basin);
    let downstream = clamp((STREAM_SPRING - p.x) / (STREAM_SPRING - STREAM_MOUTH), 0.0, 1.0);
    let stream = stroke(abs(stream_dist(p)) * unit, max(lu * mix(0.6, 1.3, sqrt(downstream)), 1.0))
        * step(p.x, STREAM_SPRING) * step(STREAM_MOUTH - 0.05, p.x) * land;
    water = max(water, stream * SHORE_INK);

    let col = mix(background, foreground, min(ink * ink_gain, 1.0));
    return vec4<f32>(mix(col, accent, min(water * water_gain, 1.0)), 1.0);
}
