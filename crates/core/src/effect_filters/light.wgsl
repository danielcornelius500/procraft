// Exposure, contrast and gamma, one after another: a layer's effect.

// The centred value (-1..1) as 0..1, 0.5 in the middle.
fn fl_half(value: f32) -> f32 {
    return clamp((value + 1.0) * 0.5, 0.0, 1.0);
}

// The colour adjustments' value v (0..1, 0.5 none) eased: gentle about the middle, steep at the ends.
fn fl_ease(v: f32) -> f32 {
    if (v < 0.5) {
        return 0.5 * sqrt(2.0 * v);
    }
    let t = 2.0 * v - 1.0;
    return 0.5 + 0.5 * t * t;
}

fn exposed(colour: vec4<f32>) -> vec4<f32> {
    let u = fl_ease(fl_half(v.exposure));
    let k = select(2.0 * u, 0.5 + u, u < 0.5);
    return vec4<f32>(colour.rgb * k, colour.a);
}

fn contrasted(colour: vec4<f32>) -> vec4<f32> {
    let u = fl_ease(fl_half(v.contrast));
    let k = select(2.0 * u, 0.5 + u, u < 0.5);
    return vec4<f32>(0.5 + (colour.rgb - 0.5) * k, colour.a);
}

fn bent(colour: vec4<f32>) -> vec4<f32> {
    let u = fl_ease(fl_half(v.gamma));
    let k = select(0.75, 1.5, u < 0.5);
    let g = 1.0 + k * (1.0 - 2.0 * u);
    return vec4<f32>(pow(max(colour.rgb, vec3<f32>(0.0)), vec3<f32>(g)), colour.a);
}

fn held(c: vec4<f32>) -> vec4<f32> {
    return clamp(c, vec4<f32>(0.0), vec4<f32>(1.0));
}

fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
    return bent(held(contrasted(held(exposed(colour)))));
}
