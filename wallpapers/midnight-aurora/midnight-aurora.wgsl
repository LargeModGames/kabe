// Midnight Aurora. Three curtains of northern light over two dark ridges, under stars.
// The playing track and its lyrics are text lines of the manifest.

const TAU = 6.28318530718;

// The highest that the far and the near ridge reach: their base and the most of their noise.
const FAR_TOP = 0.423;
const NEAR_TOP = 0.278;

// How many times the light moves through its loop in the hour: its own count times the
// speed of the manifest, rounded to a whole number. A speed below 1 counts as 1.
fn turns(count: f32) -> f32 {
    return round(count * max(1.0, f32(speed)));
}

// A colour turned by `angle` radians around the grey axis: a turn of its hue.
fn turn_hue(colour: vec3<f32>, angle: f32) -> vec3<f32> {
    let k = vec3<f32>(0.57735027);
    let c = cos(angle);
    return max(colour * c + cross(k, colour) * sin(angle) + k * dot(k, colour) * (1.0 - c), vec3<f32>(0.0));
}

// A lattice hash using only integer arithmetic keeps adjacent cells consistent.
fn hash(p: vec2<f32>) -> f32 {
    let v = bitcast<vec2<u32>>(vec2<i32>(p));
    var h = v.x * 1597334677u ^ v.y * 3812015801u;
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) / 16777216.0;
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash(i + vec2<f32>(0.0, 1.0)),
            hash(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var q = p;
    var sum = 0.0;
    var amp = 0.5;
    for (var i = 0; i < 5; i++) {
        sum += noise(q) * amp;
        q = q * 2.03 + vec2<f32>(13.7, 8.3);
        amp *= 0.5;
    }
    return sum;
}

fn aurora(uv: vec2<f32>, phase: f32, offset: f32) -> vec3<f32> {
    let x = uv.x;
    let wave = 0.29 + 0.10 * sin(x * 3.2 + phase + offset)
        + 0.045 * sin(x * 8.0 - phase + offset);
    let detail = fbm(vec2<f32>(x * 7.0 + offset, sin(phase + offset) * 0.8));
    let d = uv.y - wave - detail * 0.12;
    let core = exp(-abs(d) * 48.0);
    let glow = exp(-abs(d) * 9.0);
    // Below its lower edge the curtain is dark, so its strands are not worked out there.
    var curtain = 0.0;
    if (d > -0.02) {
        let bend = x + 0.014 * sin(d * 10.0 + phase + offset);
        let strands = pow(fbm(vec2<f32>(bend * 42.0 + offset,
            uv.y * 1.5 + cos(phase) * 0.6)), 1.4);
        curtain = exp(-max(d, 0.0) * 12.0)
            * smoothstep(-0.02, 0.025, d) * strands;
    }
    // The accent, and two turns of its hue: with the green of the manifest, a blue and a violet.
    let cool = turn_hue(accent, 1.0) * 0.75;
    let violet = turn_hue(accent, 2.2) * 0.75;
    let hue = mix(accent, cool, 0.5 + 0.5 * sin(x * 2.0 + offset));
    return hue * (core * 0.24 + curtain * 1.65) + violet * glow * 0.14;
}

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let uv = vec2<f32>((frag_coord.x - kabe.resolution.x * 0.5)
        / kabe.resolution.y, 1.0 - frag_coord.y / kabe.resolution.y);
    let phase = kabe.time * TAU * turns(10.0) / 3600.0;
    let cool = turn_hue(accent, 1.0) * 0.75;

    // The lines of the two ridges. A ridge is never higher than FAR_TOP or NEAR_TOP, so
    // the sky above reads no ridge.
    let aa = 1.0 / kabe.resolution.y;
    var far = 0.0;
    if (uv.y < FAR_TOP + aa) {
        far = 0.19 + fbm(vec2<f32>(uv.x * 4.5, 12.0)) * 0.24;
    }
    var near = 0.0;
    if (uv.y < NEAR_TOP + aa) {
        near = 0.055 + fbm(vec2<f32>(uv.x * 6.5 + 8.0, 31.0)) * 0.23;
    }

    // The sky is the costly part: a ridge that covers it fully draws none of it.
    var color = vec3<f32>(0.0);
    if (uv.y > max(far, near) - aa) {
        color = mix(mix(background, cool, 0.1), background, uv.y);
        color += cool * 0.05 * exp(-pow(abs(uv.y - 0.27) * 5.0, 2.0));

        let star_uv = uv * 180.0;
        let random = hash(floor(star_uv));
        let star = (1.0 - smoothstep(0.025, 0.16,
            length(fract(star_uv) - 0.5))) * step(0.975, random);
        let twinkle = 0.65 + 0.35 * sin(phase * 3.0 + random * 100.0);
        color += foreground * 0.9 * star * twinkle;

        color += aurora(uv, phase, 0.0);
        color += aurora(uv + vec2<f32>(0.0, -0.13), -phase, 2.4) * 0.65;
        color += aurora(uv + vec2<f32>(0.0, -0.24), phase, 5.7) * 0.35;
    }

    color = mix(color, background + 0.025 * foreground + 0.04 * cool,
        1.0 - smoothstep(far - aa, far + aa, uv.y));
    color = mix(color, background,
        1.0 - smoothstep(near - aa, near + aa, uv.y));
    color *= 1.0 - 0.32 * smoothstep(0.25, 1.3,
        length(uv - vec2<f32>(0.0, 0.5)));
    return vec4<f32>(color, 1.0);
}
