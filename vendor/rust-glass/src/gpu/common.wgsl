// Shared by every pipeline. Coordinates are physical pixels, y down.

struct Globals {
    size: vec2f,        // visible size
    tex_size: vec2f,    // padded texture size
    light: vec2f,       // unit vector pointing towards the light
    time: f32,
    ppp: f32,           // physical pixels per point
    quality: f32,       // 0 full, 1 reduced, 2 low
};

struct Mask {
    rect: vec4f,
    radius: vec2f,
    power: f32,
    invert: f32,
    feather: vec4f,     // left, top, right, bottom
    parent: u32,        // combined with this mask, 0 for none
    corners: u32,       // see corner_share
    lean: u32,          // of a card, see card_of
    size: f32,          // 0: no card
};

@group(0) @binding(0) var<uniform> G: Globals;
@group(0) @binding(1) var<storage, read> masks: array<Mask>;
@group(0) @binding(2) var samp: sampler;

// What a fragment does to the scene: `color` is added, premultiplied, after
// `cover` of what was there is taken away. Glass takes away more than its
// alpha, because the light it lets through is already part of its color.
struct Drawn {
    color: vec4f,
    cover: f32,
};

// How much of the radius the corner of the quadrant of `p` keeps. `corners`
// holds one byte per corner, top left to bottom left, with how much smaller
// that corner is.
fn corner_share(p: vec2f, corners: u32) -> f32 {
    let k = vec4f(1.0) - unpack4x8unorm(corners);
    let right = p.x >= 0.0;
    return select(select(k.x, k.y, right), select(k.w, k.z, right), p.y >= 0.0);
}

// Signed distance and outward normal of a rounded rectangle with continuous
// curvature corners (a superellipse of exponent `n`). x = distance, yz = normal.
fn sd_squircle(p: vec2f, half: vec2f, r_in: vec2f, n: f32, corners: u32) -> vec3f {
    let r = max(min(r_in * corner_share(p, corners), half), vec2f(0.001));
    let s = select(vec2f(-1.0), vec2f(1.0), p >= vec2f(0.0));
    let q = abs(p) - (half - r);
    if (q.x > 0.0 && q.y > 0.0) {
        let u = q / r;
        let l = pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
        let k = pow(l, 1.0 - n);
        let g = vec2f(pow(u.x, n - 1.0), pow(u.y, n - 1.0)) * k / r;
        let gl = max(length(g), 1e-5);
        return vec3f((l - 1.0) / gl, s * g / gl);
    }
    let e = q - r;
    if (e.x > e.y) {
        return vec3f(e.x, s.x, 0.0);
    }
    return vec3f(e.y, 0.0, s.y);
}

// Coverage of a pixel at signed distance `d`. Slightly wider than one pixel,
// which hides the stair steps of nearly straight edges.
fn edge_aa(d: f32) -> f32 {
    return smoothstep(0.72, -0.72, d);
}

// Coverage of one mask, without the masks it is combined with.
fn one_mask(index: u32, p: vec2f) -> f32 {
    let m = masks[index - 1u];
    let c = (m.rect.xy + m.rect.zw) * 0.5;
    let h = (m.rect.zw - m.rect.xy) * 0.5;
    let d = sd_squircle(p - c, h, m.radius, m.power, m.corners).x;
    var a = edge_aa(d);
    if (m.invert > 0.5) {
        a = 1.0 - a;
    }
    let f = m.feather;
    if (f.x > 0.0) { a *= smoothstep(0.0, 1.0, (p.x - m.rect.x) / f.x); }
    if (f.y > 0.0) { a *= smoothstep(0.0, 1.0, (p.y - m.rect.y) / f.y); }
    if (f.z > 0.0) { a *= smoothstep(0.0, 1.0, (m.rect.z - p.x) / f.z); }
    if (f.w > 0.0) { a *= smoothstep(0.0, 1.0, (m.rect.w - p.y) / f.w); }
    return a;
}

// A card leans in perspective. Everything on it is laid out as if it did not:
// a point of the card is where it would be then, a point of the screen where
// it is seen. Seen from the middle of the card, in halves of its size, a point
// n is at n * size / (1 + dot(lean, n)).
struct Card {
    center: vec2f,
    half: vec2f,
    lean: vec2f,
    size: f32,          // 0: there is none
};

// The card that what has mask `index` is on.
fn card_of(index: u32) -> Card {
    var i = index;
    while (i != 0u) {
        let m = masks[i - 1u];
        if (m.size > 0.0) {
            let half = max((m.rect.zw - m.rect.xy) * 0.5, vec2f(1e-3));
            return Card((m.rect.xy + m.rect.zw) * 0.5, half, unpack2x16snorm(m.lean) / 8.0, m.size);
        }
        i = m.parent;
    }
    return Card(vec2f(0.0), vec2f(1.0), vec2f(0.0), 0.0);
}

fn depth_on(card: Card, p: vec2f) -> f32 {
    return max(1.0 + dot(card.lean, (p - card.center) / card.half), 0.1);
}

fn seen_from(card: Card, p: vec2f) -> vec2f {
    if (card.size == 0.0) {
        return p;
    }
    return card.center + (p - card.center) * card.size / depth_on(card, p);
}

fn point_on(card: Card, seen: vec2f) -> vec2f {
    if (card.size == 0.0) {
        return seen;
    }
    let u = (seen - card.center) / card.half;
    return card.center + u / max(card.size - dot(card.lean, u), 0.1) * card.half;
}

// Coverage of a mask and every mask it is combined with. A mask is always
// added after its parent, so the chain ends. `p` is on the card, if there is
// one; what is around the card is as it is seen.
fn mask_coverage(index: u32, on: vec2f) -> f32 {
    var a = 1.0;
    var i = index;
    var p = on;
    while (i != 0u && a > 0.0) {
        if (masks[i - 1u].size > 0.0) {
            p = seen_from(card_of(i), p);
        } else {
            a *= one_mask(i, p);
        }
        i = masks[i - 1u].parent;
    }
    return a;
}

fn clip_coverage(clip: vec4f, p: vec2f) -> f32 {
    if (p.x < clip.x || p.y < clip.y || p.x > clip.z || p.y > clip.w) {
        return 0.0;
    }
    return 1.0;
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.299, 0.587, 0.114));
}

fn quad_corner(vi: u32) -> vec2f {
    return vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u));
}

fn to_ndc(p: vec2f) -> vec4f {
    let q = p / G.tex_size * 2.0 - 1.0;
    return vec4f(q.x, -q.y, 0.0, 1.0);
}
