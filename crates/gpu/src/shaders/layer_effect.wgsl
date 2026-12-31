// A layer's own effects (canvas/layer_effects.rs): each pass reads what the layer shows so far, or a
// pass before it, and writes one texture. Everything premultiplied. Past the canvas's edge, the edge.

struct Effect {
    // the effect's colour (straight) and how strong it is
    colour: vec4<f32>,
    // (offset x, y, size, unused), canvas pixels; see `outlines` for several of those
    shape: vec4<f32>,
    // (the canvas's width, height; unused but by `outlines`)
    size: vec4<f32>,
    // (1 down the canvas, 0 across it; 1 for what is inside the paint, 0 about it; unused; unused)
    way: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;
@group(0) @binding(2) var other: texture_2d<f32>;
@group(1) @binding(0) var<uniform> u: Effect;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

fn within(p: vec2<i32>) -> vec2<i32> {
    return clamp(p, vec2<i32>(0), vec2<i32>(u.size.xy) - vec2<i32>(1));
}

// `source` at `at`, between its pixels; past the canvas's edge, the edge.
fn between(at: vec2<f32>) -> vec4<f32> {
    let to = clamp(at, vec2<f32>(0.5), u.size.xy - vec2<f32>(0.5));
    return textureSampleLevel(source, smoothly, to / vec2<f32>(textureDimensions(source)), 0.0);
}

fn step_way() -> vec2<i32> {
    return select(vec2<i32>(1, 0), vec2<i32>(0, 1), u.way.x > 0.5);
}

// A Gaussian blur one way, as far as the size each way.
@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let size = clamp(u.shape.z, 0.0, 256.0);
    let reach = i32(ceil(size));
    let along = vec2<f32>(step_way());
    var sum = textureLoad(source, p, 0);
    var weights = 1.0;
    let k = -0.5 * 6.25 / max(size * size, 1e-4);
    // (two pixels in one read, between them by how much each counts)
    for (var i = 1; i <= reach; i += 2) {
        let a = exp(k * f32(i * i));
        let b = select(0.0, exp(k * f32((i + 1) * (i + 1))), i < reach);
        let w = a + b;
        let far = along * (f32(i) + b / max(w, 1e-20));
        sum += (between(pos.xy + far) + between(pos.xy - far)) * w;
        weights += 2.0 * w;
    }
    return sum / weights;
}

// How covered a pixel is, or how clear of paint where the inside is measured.
fn covered(c: vec4<f32>) -> f32 {
    return select(c.a, 1.0 - c.a, u.way.y > 0.5);
}

const FAINTEST: f32 = 0.1;

// Across: how far along its row the nearest covered pixel is, and how covered that is.
@fragment
fn fs_near(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let reach = i32(ceil(clamp(u.shape.z, 0.0, 200.0))) + 1;
    let here = covered(textureLoad(source, p, 0));
    if (here >= 0.999) {
        return vec4<f32>(0.0, 1.0, 0.0, 1.0);
    }
    var best = 1.0e6;
    var found = vec2<f32>(1.0, 0.0);
    if (here > FAINTEST) {
        best = -here;
        found = vec2<f32>(0.0, here);
    }
    for (var i = 1; i <= reach; i++) {
        if (f32(i) - 1.0 >= best) {
            break;
        }
        let a = covered(textureLoad(source, within(p + vec2<i32>(i, 0)), 0));
        let b = covered(textureLoad(source, within(p - vec2<i32>(i, 0)), 0));
        let c = max(a, b);
        if (c > FAINTEST && f32(i) - c < best) {
            best = f32(i) - c;
            found = vec2<f32>(f32(i) / 255.0, c);
        }
    }
    return vec4<f32>(found, 0.0, 1.0);
}

fn over(top: vec4<f32>, below: vec4<f32>) -> vec4<f32> {
    return top + below * (1.0 - top.a);
}

// How much of a line under the paint shows at p, where the paint is `a` there: all of it about the
// paint and under its edge, none under thin paint further in, which the line would be seen through.
fn at_edge(p: vec2<i32>, a: f32) -> f32 {
    if (a <= FAINTEST || a >= 0.999) {
        return 1.0;
    }
    var depth = 4.0;
    for (var y = -3; y <= 3; y++) {
        for (var x = -3; x <= 3; x++) {
            if (textureLoad(source, within(p + vec2<i32>(x, y)), 0).a <= FAINTEST) {
                depth = min(depth, length(vec2<f32>(f32(x), f32(y))));
            }
        }
    }
    return 1.0 - clamp((depth - 1.5) / 1.5, 0.0, 1.0);
}

// Down, on `other` made by fs_near: how far the paint's edge is, and the outline that makes.
@fragment
fn fs_outline(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let was = textureLoad(source, p, 0);
    let width = clamp(u.shape.z, 0.0, 200.0);
    let reach = i32(ceil(width)) + 1;
    var near = 1.0e6;
    for (var i = -reach; i <= reach; i++) {
        let found = textureLoad(other, within(p + vec2<i32>(0, i)), 0).rg;
        if (found.g > 0.0) {
            near = min(near, length(vec2<f32>(round(found.r * 255.0), f32(i))) - found.g + 0.5);
        }
    }
    let cover = clamp(width - near + 0.5, 0.0, 1.0) * u.colour.a;
    let line = vec4<f32>(u.colour.rgb, 1.0) * cover;
    if (u.way.y > 0.5) {
        return over(line * was.a, was) * vec4<f32>(1.0, 1.0, 1.0, 0.0) + vec4<f32>(0.0, 0.0, 0.0, was.a);
    }
    return over(was, line * at_edge(p, was.a));
}

// Outlines one round another: `shape` is how far the first is from the paint, how far apart they are, how
// wide the first is and how many there are; `size`.zw how wide each is beside the one before, and how much
// they fade; `way`.xzw the last one's colour. `near` is how far the paint's edge is.
fn outlines(p: vec2<i32>, near: f32) -> vec4<f32> {
    let was = textureLoad(source, p, 0);
    let count = clamp(i32(u.shape.w + 0.5), 1, 20);
    let last = vec3<f32>(u.way.x, u.way.zw);
    var begins = u.shape.x;
    var width = u.shape.z;
    var line = vec4<f32>(0.0);
    for (var i = 0; i < count; i++) {
        if (begins > near + 1.0) {
            break;
        }
        let to = begins + width;
        // (the first, against the paint, goes on under its edge)
        let before = select(clamp(begins - near + 0.5, 0.0, 1.0), 0.0, begins <= 0.0);
        let along = f32(i) / f32(max(count - 1, 1));
        let shows = u.colour.a * (1.0 - u.size.w * f32(i) / f32(count));
        let cover = max(clamp(to - near + 0.5, 0.0, 1.0) - before, 0.0) * shows;
        line += vec4<f32>(mix(u.colour.rgb, last, along), 1.0) * cover;
        begins = to + u.shape.y;
        width *= u.size.z;
    }
    line = min(line, vec4<f32>(1.0));
    if (u.way.y > 0.5) {
        return vec4<f32>(over(line * was.a, was).rgb, was.a);
    }
    return over(was, line * at_edge(p, was.a));
}

// Outlines not far begins the paint, on `other` made by fs_near.
@fragment
fn fs_outlines(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    var reach = u.shape.x;
    var width = u.shape.z;
    for (var i = 0; i < clamp(i32(u.shape.w + 0.5), 1, 20); i++) {
        reach += width + u.shape.y;
        width *= u.size.z;
    }
    let rows = i32(ceil(clamp(reach, 0.0, 200.0))) + 1;
    var near = 1.0e6;
    for (var i = -rows; i <= rows; i++) {
        let found = textureLoad(other, within(p + vec2<i32>(0, i)), 0).rg;
        if (found.g > 0.0) {
            near = min(near, length(vec2<f32>(round(found.r * 255.0), f32(i))) - found.g + 0.5);
        }
    }
    return outlines(p, near);
}

// Outlines far from the paint: each pixel is told of the nearest covered one by those a stride away, the
// stride halved each time, so that how far it is hardly matters. A pixel's place in four bytes.
fn put_place(p: vec2<i32>) -> vec4<f32> {
    return vec4<f32>(f32(p.x & 255), f32(p.x >> 8u), f32(p.y & 255), f32(p.y >> 8u)) / 255.0;
}

fn place_at(p: vec2<i32>) -> vec2<i32> {
    let b = vec4<i32>(round(textureLoad(other, p, 0) * 255.0));
    return vec2<i32>(b.x + b.y * 256, b.z + b.w * 256);
}

// How far the covered pixel `to` is from `p`; far off where it is none (what was left where nothing is
// drawn now can say anything).
fn far_off(p: vec2<i32>, to: vec2<i32>) -> f32 {
    if (any(to >= vec2<i32>(u.size.xy))) {
        return 1.0e6;
    }
    let a = covered(textureLoad(source, to, 0));
    return select(1.0e6, length(vec2<f32>(p - to)) - a, a > FAINTEST);
}

@fragment
fn fs_places(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    return select(vec4<f32>(1.0), put_place(p), covered(textureLoad(source, p, 0)) > FAINTEST);
}

@fragment
fn fs_spread(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let stride = i32(u.shape.z);
    var best = 1.0e6;
    var found = vec4<f32>(1.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = p + vec2<i32>(x, y) * stride;
            if (any(q < vec2<i32>(0)) || any(q >= vec2<i32>(u.size.xy))) {
                continue;
            }
            let to = place_at(q);
            let far = far_off(p, to);
            if (far < best) {
                best = far;
                found = put_place(to);
            }
        }
    }
    return found;
}

@fragment
fn fs_outlines_far(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    return outlines(p, far_off(p, place_at(p)) + 0.5);
}

// A shadow or a glow, of `other`, the paint blurred: under the paint, or over it within its edges.
@fragment
fn fs_cast(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let was = textureLoad(source, p, 0);
    let a = textureLoad(other, within(p - vec2<i32>(round(u.shape.xy))), 0).a;
    if (u.way.y > 0.5) {
        let k = clamp((1.0 - a) * u.colour.a * u.way.z, 0.0, 1.0);
        return vec4<f32>(mix(was.rgb, u.colour.rgb * was.a, k), was.a);
    }
    let k = clamp(a * u.way.z, 0.0, 1.0) * u.colour.a;
    return over(was, vec4<f32>(u.colour.rgb, 1.0) * k);
}

// One colour over the paint, its shape kept.
@fragment
fn fs_colour(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let was = textureLoad(source, vec2<i32>(pos.xy), 0);
    return vec4<f32>(mix(was.rgb, u.colour.rgb * was.a, u.colour.a), was.a);
}

// Entry i of 2048 of a gradient's colours in `other`: eight rows of their upper bytes, eight of their
// lower; 0..255.
fn along_gradient(i: i32) -> vec4<f32> {
    let at = vec2<i32>(i % 256, i / 256);
    let upper = round(textureLoad(other, at, 0) * 255.0);
    let lower = round(textureLoad(other, at + vec2<i32>(0, 8), 0) * 255.0);
    return upper + lower / 256.0;
}

// A gradient from colour.xy to colour.zw (canvas pixels), of the kind shape.x and with the ends shape.y
// (gradient_fill.rs has the same sums): behind the paint, or (shape.z) in its place, as covered as it is.
@fragment
fn fs_gradient_fill(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let was = textureLoad(source, vec2<i32>(pos.xy), 0);
    let d = u.colour.zw - u.colour.xy;
    let q = pos.xy - u.colour.xy;
    let long = max(dot(d, d), 1e-6);
    let on = dot(q, d) / long;
    let off = (q.x * d.y - q.y * d.x) / long;
    let kind = i32(u.shape.x + 0.5);
    var t = on;
    if (kind == 1) {
        t = length(vec2<f32>(on, off));
    } else if (kind == 2) {
        t = abs(on);
    } else if (kind == 3) {
        t = 0.0;
        if (abs(on) + abs(off) > 1e-9) {
            t = fract(atan2(-off, on) / 6.2831853 + 1.0);
        }
    } else if (kind == 4) {
        t = abs(on) + abs(off);
    }
    let ends = i32(u.shape.y + 0.5);
    if (ends == 1) {
        t = fract(t);
    } else if (ends == 2) {
        t = 1.0 - abs(t - 2.0 * floor(t / 2.0) - 1.0);
    }
    let at = clamp(t, 0.0, 1.0) * 2047.0;
    let i = min(i32(at), 2046);
    let made = mix(along_gradient(i), along_gradient(i + 1), at - f32(i));
    // (a little noise before it is cut to 8 bits, the same for each channel: no bands)
    let p = floor(pos.xy) % vec2<f32>(4096.0);
    let noise = fract(52.982918 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715)))) * 0.998;
    let fill = floor(made + noise) / 255.0;
    if (u.shape.z > 0.5) {
        return vec4<f32>(fill.rgb * was.a + was.rgb * (1.0 - fill.a), was.a);
    }
    return over(was, fill);
}

// What an effect beside the clipped layers made (`source`), with what those made of the layer without it
// (`other`) over it: that where it is as covered, and what is about it only where it isn't.
@fragment
fn fs_aside(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let made = textureLoad(source, p, 0);
    let clipped = textureLoad(other, p, 0);
    let more = max(made.a - clipped.a, 0.0) / max(made.a, 1e-6);
    return clipped + made * more;
}
