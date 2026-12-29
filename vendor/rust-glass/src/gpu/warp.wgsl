// The finished picture, bent along the way of the pointer. Drawn over the
// plain copy, only where the trail is. See `trail.rs`.

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var s: sampler;

struct Warp {
    // 1: a dent in an LCD, 2: hot air, 3: wind.
    kind: f32,
    count: f32,
    // Pixels.
    radius: f32,
    ppp: f32,
    size: vec2f,
    time: f32,
    pad: f32,
    // Position, strength, and more than 1 if it goes on from the one before.
    // Wind has in it how much of its line is seen, too: 1 + that, or -that.
    points: array<vec4f, 96>,
};
@group(1) @binding(0) var<uniform> w: Warp;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let c = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(c * 2.0 - 1.0, 0.0, 1.0);
}

struct Field {
    // 0 to 1, and which way it rises, per radius.
    height: f32,
    slope: vec2f,
};

// The parts of the way as one ridge: a high power of each lets the highest
// one count, without an edge between them.
fn field(p: vec2f) -> Field {
    var sum = 0.0;
    var slope = vec2f(0.0);
    let n = u32(w.count);
    for (var i = 0u; i < n; i++) {
        let b = w.points[i];
        var a = b;
        if b.w > 0.5 {
            a = w.points[i - 1u];
        }
        let way = b.xy - a.xy;
        let t = clamp(dot(p - a.xy, way) / max(dot(way, way), 0.001), 0.0, 1.0);
        let d = (p - a.xy - way * t) / w.radius;
        let h = mix(a.z, b.z, t) * exp(-2.0 * dot(d, d));
        let h2 = h * h;
        let h4 = h2 * h2;
        sum += h4 * h4;
        slope -= h4 * h4 * 4.0 * d;
    }
    if sum < 1e-24 {
        return Field(0.0, vec2f(0.0));
    }
    let height = pow(sum, 0.125);
    return Field(height, height * slope / sum);
}

fn hash(p: vec2f) -> f32 {
    let q = fract(p * vec2f(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let top = mix(hash(i), hash(i + vec2f(1.0, 0.0)), u.x);
    let low = mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), u.x);
    return mix(top, low, u.y) * 2.0 - 1.0;
}

// How much of the line of the wind is seen at a point.
fn seen(link: f32) -> f32 {
    return select(-link, link - 1.0, link > 0.5);
}

// How white the line is here, and how near it is.
fn line(p: vec2f) -> vec2f {
    var white = 0.0;
    var near = 0.0;
    let n = u32(w.count);
    for (var i = 1u; i < n; i++) {
        let b = w.points[i];
        let a = w.points[i - 1u];
        if b.w < 0.5 {
            continue;
        }
        let way = b.xy - a.xy;
        let t = clamp(dot(p - a.xy, way) / max(dot(way, way), 0.001), 0.0, 1.0);
        let d = length(p - a.xy - way * t);
        let s = mix(seen(a.w), seen(b.w), t);
        let half = (0.25 + 0.65 * s) * w.ppp;
        white = max(white, s * clamp(half + 0.5 - d, 0.0, 1.0));
        near = max(near, s * exp(-d / (3.2 * w.ppp)));
    }
    return vec2f(white, near);
}

fn at(p: vec2f) -> vec4f {
    let q = clamp(p, vec2f(0.5), w.size - 0.5);
    return textureSampleLevel(src, s, q / vec2f(textureDimensions(src)), 0.0);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = pos.xy;
    let f = field(p);
    var c: vec4f;
    if w.kind < 1.5 {
        // Pressed in: all moves towards the way, each color a little
        // differently, and the liquid shows rings where it gets thinner.
        let bend = -f.slope * 8.5 * w.ppp;
        c = at(p + bend);
        c.r = at(p + bend * 0.72).r;
        c.b = at(p + bend * 1.28).b;
        let ring = cos(6.2832 * (f.height * 1.7 + vec3f(0.0, 0.33, 0.67)));
        let edge = smoothstep(0.04, 0.35, f.height);
        let light = c.rgb * (1.0 - 0.16 * f.height + 0.13 * edge * ring) + 0.022 * edge * ring * c.a;
        c = vec4f(clamp(light, vec3f(0.0), vec3f(1.0)), c.a);
    } else if w.kind > 2.5 {
        // The air is drawn along and ripples a little.
        let ripple = vec2f(noise(p / (17.0 * w.ppp) + w.time * 1.9), noise(p / (17.0 * w.ppp) - w.time * 1.7 + 41.0));
        c = at(p - f.slope * 2.3 * w.ppp + ripple * f.height * 1.2 * w.ppp);
        // Darker beside it, to be seen on light glass, too.
        let l = line(p);
        c = vec4f(c.rgb * (1.0 - 0.14 * l.y), c.a);
        c = mix(c, vec4f(1.0), clamp(l.x * 0.92 + l.y * 0.10, 0.0, 1.0));
    } else {
        // Two sizes of air, the small one faster.
        let q = p / (25.0 * w.ppp);
        let up = vec2f(0.0, w.time);
        let a = vec2f(noise(q + up * 3.5), noise(q + up * 3.1 + 41.0));
        let b = vec2f(noise(q * 1.9 + up * 6.0 + 13.0), noise(q * 1.9 + up * 5.4 + 71.0));
        let bend = (a + b * 0.35) * f.height * 6.5 * w.ppp;
        c = at(p + bend);
        let glow = f.height * f.height * (0.8 + 0.2 * a.x);
        c = vec4f(min(c.rgb * (1.0 + glow * 0.12) + glow * vec3f(0.115, 0.038, 0.004) * c.a, vec3f(1.0)), c.a);
    }
    let n = (fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715)))) - 0.5) / 255.0;
    return c + n;
}
