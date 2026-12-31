// Black and white, then browned as an old print: a layer's effect.

// sRGB to linear light and back.
fn fl_lin(c: vec3<f32>) -> vec3<f32> {
    let k = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(pow((k + 0.055) / 1.055, vec3<f32>(2.4)), k / 12.92, k <= vec3<f32>(0.04045));
}

fn fl_enc(c: vec3<f32>) -> vec3<f32> {
    let k = max(c, vec3<f32>(0.0));
    return select(1.055 * pow(k, vec3<f32>(1.0 / 2.4)) - 0.055, k * 12.92, k <= vec3<f32>(0.0031308));
}

fn greyed(colour: vec4<f32>) -> vec4<f32> {
    let c = colour.rgb;
    // a grey as light as the colour is, or toward its brightest or darkest channel
    let y = dot(fl_lin(c), vec3<f32>(0.2126729, 0.7151522, 0.0721750));
    let grey = fl_enc(vec3<f32>(y)).r;
    let hi = max(c.r, max(c.g, c.b));
    let lo = min(c.r, min(c.g, c.b));
    let toward = select(lo, hi, v.tone > 0.0);
    return vec4<f32>(vec3<f32>(mix(grey, toward, abs(v.tone))), colour.a);
}

fn browned(colour: vec4<f32>) -> vec4<f32> {
    let c = colour.rgb;
    let s = min(vec3<f32>(
        dot(c, vec3<f32>(0.393, 0.769, 0.189)),
        dot(c, vec3<f32>(0.349, 0.686, 0.168)),
        dot(c, vec3<f32>(0.272, 0.534, 0.131)),
    ), vec3<f32>(1.0));
    return vec4<f32>(mix(c, s, v.sepia), colour.a);
}

fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
    return browned(greyed(colour));
}
