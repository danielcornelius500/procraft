// A layer's paint bent by a grid (canvas/layer_effects.rs): what lies outside the grid as it is, then the
// grid's triangles, each with the part of the paint that goes there. Premultiplied.

struct Grid {
    // canvas pixels to where in the grid they were (0..1 within it): x is (a x + c y + e), y (b x + d y + f)
    turn: vec4<f32>,
    // (e, f, unused, unused)
    move_by: vec4<f32>,
    // (the canvas's width, height, unused, unused)
    size: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(1) @binding(0) var<uniform> u: Grid;

@vertex
fn vs_rest(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_rest(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let at = u.turn.xy * pos.x + u.turn.zw * pos.y + u.move_by.xy;
    if (all(at >= vec2<f32>(0.0)) && all(at <= vec2<f32>(1.0))) {
        return vec4<f32>(0.0);
    }
    return textureLoad(source, vec2<i32>(pos.xy), 0);
}

struct Corner {
    @builtin(position) at: vec4<f32>,
    // (canvas pixels)
    @location(0) source: vec2<f32>,
}

@vertex
fn vs(@location(0) corner: vec4<f32>) -> Corner {
    var out: Corner;
    out.at = vec4<f32>(corner.x / u.size.x * 2.0 - 1.0, 1.0 - corner.y / u.size.y * 2.0, 0.0, 1.0);
    out.source = corner.zw;
    return out;
}

@fragment
fn fs(in: Corner) -> @location(0) vec4<f32> {
    let dx = dpdx(in.source);
    let dy = dpdy(in.source);
    // looked at in more places where it is made smaller
    let across = clamp(i32(ceil(length(dx) - 0.2)), 1, 6);
    let down = clamp(i32(ceil(length(dy) - 0.2)), 1, 6);
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < down; y++) {
        for (var x = 0; x < across; x++) {
            let at = (vec2<f32>(f32(x), f32(y)) + 0.5) / vec2<f32>(f32(across), f32(down)) - 0.5;
            let p = in.source + dx * at.x + dy * at.y;
            // (past the canvas there is nothing)
            if (all(p > vec2<f32>(0.0)) && all(p < u.size.xy)) {
                sum += textureSampleLevel(source, smooth_sampler, p / u.size.xy, 0.0);
            }
        }
    }
    return sum / f32(across * down);
}
