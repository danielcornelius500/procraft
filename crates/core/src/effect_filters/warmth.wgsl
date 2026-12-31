// Temperature, tint and vibrance, one after another: a layer's effect.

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

// sRGB to linear light and back.
fn fl_lin(c: vec3<f32>) -> vec3<f32> {
    let k = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(pow((k + 0.055) / 1.055, vec3<f32>(2.4)), k / 12.92, k <= vec3<f32>(0.04045));
}

fn fl_enc(c: vec3<f32>) -> vec3<f32> {
    let k = max(c, vec3<f32>(0.0));
    return select(1.055 * pow(k, vec3<f32>(1.0 / 2.4)) - 0.055, k * 12.92, k <= vec3<f32>(0.0031308));
}

fn fl_f(t: f32) -> f32 {
    return select(t / 0.12841855 + 4.0 / 29.0, pow(max(t, 0.0), 1.0 / 3.0), t > 0.008856452);
}

fn fl_finv(t: f32) -> f32 {
    return select(0.12841855 * (t - 4.0 / 29.0), t * t * t, t > 6.0 / 29.0);
}

// sRGB to CIE L*a*b* (D65) and back.
fn fl_lab(c: vec3<f32>) -> vec3<f32> {
    let l = fl_lin(c);
    let x = dot(l, vec3<f32>(0.4124564, 0.3575761, 0.1804375)) / 0.95047;
    let y = dot(l, vec3<f32>(0.2126729, 0.7151522, 0.0721750));
    let z = dot(l, vec3<f32>(0.0193339, 0.1191920, 0.9503041)) / 1.08883;
    let fx = fl_f(x);
    let fy = fl_f(y);
    let fz = fl_f(z);
    return vec3<f32>(116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz));
}

fn fl_rgb(lab: vec3<f32>) -> vec3<f32> {
    let fy = (lab.x + 16.0) / 116.0;
    let fx = fy + lab.y / 500.0;
    let fz = fy - lab.z / 200.0;
    let x = fl_finv(fx) * 0.95047;
    let y = fl_finv(fy);
    let z = fl_finv(fz) * 1.08883;
    let l = vec3<f32>(
        3.2404542 * x - 1.5371385 * y - 0.4985314 * z,
        -0.9692660 * x + 1.8760108 * y + 0.0415560 * z,
        0.0556434 * x - 0.2040259 * y + 1.0572252 * z,
    );
    return clamp(fl_enc(l), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn warmed(colour: vec4<f32>) -> vec4<f32> {
    let u = fl_ease(fl_half(v.temperature));
    let hi = max(colour.r, max(colour.g, colour.b));
    // black, and colours with a channel full, stay as they are
    if (hi <= 0.0 || hi >= 1.0) {
        return colour;
    }
    // warmer toward yellow, cooler toward blue: 25 of b* each way, its lightness kept
    var lab = fl_lab(colour.rgb);
    lab.z += (u - 0.5) * 50.0;
    return vec4<f32>(fl_rgb(lab), colour.a);
}

fn tinted(colour: vec4<f32>) -> vec4<f32> {
    let u = fl_ease(fl_half(v.tint));
    let hi = max(colour.r, max(colour.g, colour.b));
    if (hi <= 0.0 || hi >= 1.0) {
        return colour;
    }
    // toward magenta, or green: 25 of a* each way
    var lab = fl_lab(colour.rgb);
    lab.y += (u - 0.5) * 50.0;
    return vec4<f32>(fl_rgb(lab), colour.a);
}

fn livened(colour: vec4<f32>) -> vec4<f32> {
    let f = 2.0 * (fl_ease(fl_half(v.vibrance)) - 0.5);
    let c = colour.rgb;
    let hi = max(c.r, max(c.g, c.b));
    let lo = min(c.r, min(c.g, c.b));
    let sat = select(0.0, (hi - lo) / hi, hi > 0.0);
    let grey = dot(c, vec3<f32>(0.33, 0.34, 0.33));
    // the duller a colour, the more it moves: away from its grey, or toward it
    let amount = abs(f) * (1.0 - sat);
    let away = c + (c - grey) * amount;
    let toward = mix(c, vec3<f32>(grey), amount);
    return vec4<f32>(select(toward, away, f > 0.0), colour.a);
}

fn held(c: vec4<f32>) -> vec4<f32> {
    return clamp(c, vec4<f32>(0.0), vec4<f32>(1.0));
}

fn pixel(colour: vec4<f32>, at: vec2<f32>) -> vec4<f32> {
    var c = colour;
    // (none of either, and the colour isn't taken through L*a*b* and back)
    if (v.temperature != 0.0) {
        c = warmed(c);
    }
    if (v.tint != 0.0) {
        c = tinted(c);
    }
    return held(livened(c));
}
