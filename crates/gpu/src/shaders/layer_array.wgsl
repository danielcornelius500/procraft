// One copy of a layer's paint, for the array effect (canvas/layer_effects.rs): the whole canvas's
// picture carried where the copy goes, laid over the copies before it. Premultiplied.

struct Canvas {
    // (its width, height, unused, unused)
    size: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(1) @binding(0) var<uniform> u: Canvas;

struct Corner {
    @builtin(position) at: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) shows: f32,
    // how far the paint goes by for a pixel across, and for one down (of the whole, 0..1)
    @location(2) @interpolate(flat) across: vec2<f32>,
    @location(3) @interpolate(flat) down: vec2<f32>,
}

@vertex
fn vs(
    @builtin(vertex_index) vi: u32,
    // where the copy goes: x is (a x + c y + e), y is (b x + d y + f), canvas pixels
    @location(0) turn: vec4<f32>,
    // (e, f, how much of it shows, unused)
    @location(1) move_by: vec4<f32>,
) -> Corner {
    let uv = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = uv * u.size.xy;
    let to = turn.xy * p.x + turn.zw * p.y + move_by.xy;
    var out: Corner;
    out.at = vec4<f32>(to.x / u.size.x * 2.0 - 1.0, 1.0 - to.y / u.size.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    out.shows = move_by.z;
    let whole = turn.x * turn.w - turn.y * turn.z;
    let over = select(1.0 / whole, 0.0, abs(whole) < 1e-12);
    out.across = vec2<f32>(turn.w, -turn.y) * over / u.size.xy;
    out.down = vec2<f32>(-turn.z, turn.x) * over / u.size.xy;
    return out;
}

@fragment
fn fs(in: Corner) -> @location(0) vec4<f32> {
    let dx = in.across;
    let dy = in.down;
    // looked at in more places where it is made smaller
    let shrunk = length(dx * u.size.xy);
    let n = clamp(i32(ceil(shrunk - 0.2)), 1, 6);
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < n; y++) {
        for (var x = 0; x < n; x++) {
            let at = (vec2<f32>(f32(x), f32(y)) + 0.5) / f32(n) - 0.5;
            sum += textureSampleLevel(source, smooth_sampler, in.uv + dx * at.x + dy * at.y, 0.0);
        }
    }
    return sum / f32(n * n) * in.shows;
}
