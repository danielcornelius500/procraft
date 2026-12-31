//! Gradients laid across the canvas from one point to another: straight, round, and the rest.
//! Every pixel's colour is worked out from where it is, finer than the 8 bits it is kept in and
//! rounded with a little noise, so a long gradient shows no bands.

use crate::document::LayerFilter;
use crate::geom::Vec2;

/// The effect a layer keeps one as.
pub const EFFECT: &str = "effect.gradient_fill";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Linear,
    Radial,
    /// Linear, the same both ways from the first point.
    Reflected,
    /// Round the first point, from the way to the second.
    Angle,
    Diamond,
}

/// What is past the last point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    Hold,
    Repeat,
    Mirror,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub position: f32,
    /// sRGB, 0..1.
    pub colour: [f32; 3],
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub kind: Kind,
    pub from: Vec2,
    pub to: Vec2,
    pub stops: Vec<Stop>,
    pub ends: Ends,
    pub reversed: bool,
    /// Colours mixed as the eye sees them (none going grey half way), else as their values.
    pub vivid: bool,
    pub opacity: f32,
}

const STEPS: usize = 2048;

fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn encoded(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// sRGB as Oklab (Björn Ottosson's), and back.
fn to_lab(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_lab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let p = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let q = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let r = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * p - 3.307_711_6 * q + 0.230_969_94 * r,
        -1.268_438 * p + 2.609_757_4 * q - 0.341_319_38 * r,
        -0.0041960863 * p - 0.703_418_6 * q + 1.707_614_7 * r,
    ]
    .map(|c| encoded(c.clamp(0.0, 1.0)))
}

impl Gradient {
    /// Kept as `filter`'s values: over what is painted alone (`inside`, in the paint's shape), or behind
    /// it across the whole canvas.
    pub fn keep(&self, inside: bool, filter: &mut LayerFilter) {
        let flag = |on: bool| if on { 1.0 } else { 0.0 };
        for (key, v) in [
            ("kind", self.kind as u8 as f32),
            ("ends", self.ends as u8 as f32),
            ("from_x", self.from.x),
            ("from_y", self.from.y),
            ("to_x", self.to.x),
            ("to_y", self.to.y),
            ("reversed", flag(self.reversed)),
            ("vivid", flag(self.vivid)),
            ("strength", self.opacity),
            ("inside", flag(inside)),
        ] {
            filter.set(key, v);
        }
        let most = crate::document::MOST_TABLE_NUMBERS / 5;
        let stops: Vec<f32> = self
            .stops
            .iter()
            .take(most)
            .flat_map(|s| [s.position, s.colour[0], s.colour[1], s.colour[2], s.opacity])
            .collect();
        filter.set_table("stops", &stops);
    }

    /// The gradient `filter` keeps, and whether it is over what is painted alone; none if it is something
    /// else.
    pub fn kept(filter: &LayerFilter) -> Option<(Gradient, bool)> {
        if filter.filter != EFFECT {
            return None;
        }
        let v = |key: &str| filter.value(key).unwrap_or(0.0);
        let kinds = [Kind::Linear, Kind::Radial, Kind::Reflected, Kind::Angle, Kind::Diamond];
        let ends = [Ends::Hold, Ends::Repeat, Ends::Mirror];
        let stops = filter.table("stops").unwrap_or_default().as_chunks::<5>().0;
        let gradient = Gradient {
            kind: kinds.get(v("kind").max(0.0) as usize).copied().unwrap_or(Kind::Linear),
            from: Vec2::new(v("from_x"), v("from_y")),
            to: Vec2::new(v("to_x"), v("to_y")),
            stops: stops
                .iter()
                .map(|&[position, r, g, b, opacity]| Stop { position, colour: [r, g, b], opacity })
                .collect(),
            ends: ends.get(v("ends").max(0.0) as usize).copied().unwrap_or(Ends::Hold),
            reversed: v("reversed") >= 0.5,
            vivid: v("vivid") >= 0.5,
            opacity: filter.value("strength").unwrap_or(1.0),
        };
        Some((gradient, v("inside") >= 0.5))
    }

    /// Its colours along it for the GPU, premultiplied RGBA in 16 bits a channel: eight rows of 256 of
    /// their upper bytes, then as many of their lower.
    pub fn table(&self) -> Vec<u8> {
        let ramp = self.ramp();
        let at = |i: usize| ramp.get(i * STEPS / (STEPS - 1)).copied().unwrap_or_default();
        let whole: Vec<u16> = (0..STEPS).flat_map(at).map(|v| (v * 256.0).round() as u16).collect();
        let upper = whole.iter().map(|v| (v >> 8) as u8);
        upper.chain(whole.iter().map(|v| (v & 0xFF) as u8)).collect()
    }

    /// Its colours along it, premultiplied, 0..255.
    fn ramp(&self) -> Vec<[f32; 4]> {
        let mut stops = self.stops.clone();
        stops.retain(|s| s.position.is_finite());
        stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        let mixed: Vec<(f32, [f32; 3], f32)> = stops
            .iter()
            .map(|s| {
                let colour = s.colour.map(|c| c.clamp(0.0, 1.0));
                (s.position, if self.vivid { to_lab(colour) } else { colour }, s.opacity.clamp(0.0, 1.0))
            })
            .collect();
        let opacity = self.opacity.clamp(0.0, 1.0);
        (0..=STEPS)
            .map(|i| {
                let t = i as f32 / STEPS as f32;
                let t = if self.reversed { 1.0 - t } else { t };
                let after = mixed.iter().position(|s| s.0 >= t);
                let (colour, a) = match (after, mixed.last()) {
                    (Some(0), _) => mixed.first().map_or(([0.0; 3], 0.0), |s| (s.1, s.2)),
                    (Some(k), _) => match (mixed.get(k - 1), mixed.get(k)) {
                        (Some(p), Some(q)) => {
                            let k = (t - p.0) / (q.0 - p.0).max(1e-6);
                            let a = p.2 + (q.2 - p.2) * k;
                            // (mixed by how much of each shows: a clear stop lends no colour)
                            let k = if a > 0.0 { q.2 * k / a } else { k };
                            let mut c = p.1;
                            for (c, q) in c.iter_mut().zip(q.1) {
                                *c += (q - *c) * k;
                            }
                            (c, a)
                        }
                        _ => ([0.0; 3], 0.0),
                    },
                    (None, last) => last.map_or(([0.0; 3], 0.0), |s| (s.1, s.2)),
                };
                let [r, g, b] = if self.vivid { from_lab(colour) } else { colour };
                let a = a * opacity * 255.0;
                [r * a, g * a, b * a, a]
            })
            .collect()
    }

    /// How far along it `p` is, before its ends are seen to.
    fn along(&self, p: Vec2) -> f32 {
        let (d, q) = (self.to - self.from, p - self.from);
        let long = (d.x * d.x + d.y * d.y).max(1e-6);
        let on = (q.x * d.x + q.y * d.y) / long;
        let off = (q.x * d.y - q.y * d.x) / long;
        match self.kind {
            Kind::Linear => on,
            Kind::Reflected => on.abs(),
            Kind::Radial => (on * on + off * off).sqrt(),
            Kind::Diamond => on.abs() + off.abs(),
            Kind::Angle => (-off).atan2(on).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU,
        }
    }

    /// The part of it from `from` (canvas pixels), `width` pixels wide at `scale` pixels a canvas
    /// pixel, into `out` (premultiplied RGBA8, as many rows as it holds), on every core.
    pub fn draw(&self, from: Vec2, scale: f32, width: u32, out: &mut [[u8; 4]]) {
        let ramp = self.ramp();
        let step = 1.0 / scale.max(1e-6);
        crate::selection::by_bands(out, width as usize, |first, rows| {
            for (y, row) in (first..).zip(rows.chunks_mut((width as usize).max(1))) {
                for (x, px) in row.iter_mut().enumerate() {
                    let t = self.along(from + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * step);
                    let t = match self.ends {
                        Ends::Hold => t.clamp(0.0, 1.0),
                        Ends::Repeat => t.rem_euclid(1.0),
                        Ends::Mirror => 1.0 - (t.rem_euclid(2.0) - 1.0).abs(),
                    };
                    let at = t * STEPS as f32;
                    let k = (at as usize).min(STEPS - 1);
                    let (Some(a), Some(b)) = (ramp.get(k), ramp.get(k + 1)) else { continue };
                    let f = at - k as f32;
                    // the same noise for each channel, so none goes past its alpha
                    let noise = noise(x as u32, y as u32);
                    for ((c, a), b) in px.iter_mut().zip(a).zip(b) {
                        *c = (a + (b - a) * f + noise) as u8;
                    }
                }
            }
        });
    }
}

/// 0..1 for pixel (`x`, `y`), as if at random (interleaved gradient noise): added before a value is
/// cut to a whole number, it rounds it either way in proportion.
fn noise(x: u32, y: u32) -> f32 {
    let v = 0.067_110_56 * (x % 4096) as f32 + 0.005_837_15 * (y % 4096) as f32;
    (52.982_918 * v.fract()).fract() * 0.998
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(position: f32, colour: [f32; 3], opacity: f32) -> Stop {
        Stop { position, colour, opacity }
    }

    fn gradient(kind: Kind) -> Gradient {
        Gradient {
            kind,
            from: Vec2::new(0.0, 0.0),
            to: Vec2::new(100.0, 0.0),
            stops: vec![stop(0.0, [0.0; 3], 1.0), stop(1.0, [1.0; 3], 1.0)],
            ends: Ends::Hold,
            reversed: false,
            vivid: false,
            opacity: 1.0,
        }
    }

    fn at(g: &Gradient, x: f32, y: f32) -> [u8; 4] {
        let mut px = [[0u8; 4]];
        g.draw(Vec2::new(x - 0.5, y - 0.5), 1.0, 1, &mut px);
        px[0]
    }

    #[test]
    fn each_kind_goes_from_its_first_point_to_its_second() {
        for kind in [Kind::Linear, Kind::Radial, Kind::Reflected, Kind::Diamond] {
            let g = gradient(kind);
            assert!(at(&g, 0.0, 0.0)[0] <= 1 && at(&g, 100.0, 0.0)[0] >= 254, "{kind:?}");
            assert!(at(&g, 50.0, 0.0)[0].abs_diff(128) <= 1, "{kind:?}");
        }
        assert!(at(&gradient(Kind::Linear), -50.0, 0.0)[0] <= 1);
        assert!(at(&gradient(Kind::Reflected), -50.0, 0.0)[0].abs_diff(128) <= 1);
        assert!(at(&gradient(Kind::Radial), 0.0, 50.0)[0].abs_diff(128) <= 1);
        // a quarter of the way round, clockwise
        assert!(at(&gradient(Kind::Angle), 0.0, 60.0)[0].abs_diff(64) <= 1);
        let mut g = gradient(Kind::Linear);
        g.ends = Ends::Repeat;
        assert!(at(&g, 125.0, 0.0)[0].abs_diff(64) <= 1);
        g.ends = Ends::Mirror;
        assert!(at(&g, 125.0, 0.0)[0].abs_diff(191) <= 1);
        g.reversed = true;
        assert!(at(&g, 0.0, 0.0)[0] >= 254);
    }

    #[test]
    fn a_clear_stop_lends_no_colour_and_no_channel_passes_its_alpha() {
        let mut g = gradient(Kind::Linear);
        g.stops = vec![stop(0.0, [1.0, 0.0, 0.0], 1.0), stop(1.0, [0.0, 0.0, 1.0], 0.0)];
        for x in 0..100 {
            let [r, green, b, a] = at(&g, x as f32, 0.0);
            assert!(r <= a && green <= a && b <= a);
            assert!(b <= 1 && r >= a.saturating_sub(1), "still red as it goes clear: {r} {b} {a}");
        }
    }

    /// A long gradient between near colours steps by one at a time, mixed at each step, not in bands.
    #[test]
    fn a_long_gradient_has_no_bands() {
        let mut g = gradient(Kind::Linear);
        g.to = Vec2::new(4000.0, 0.0);
        g.stops = vec![stop(0.0, [0.40; 3], 1.0), stop(1.0, [0.42; 3], 1.0)];
        let mut px = vec![[0u8; 4]; 4000];
        g.draw(Vec2::new(0.0, 0.0), 1.0, 4000, &mut px);
        let changes = px.windows(2).filter(|w| w[0][0] != w[1][0]).count();
        assert!(changes > 1000, "{changes}");
        let mean = px[1900..2100].iter().map(|p| f32::from(p[0])).sum::<f32>() / 200.0;
        assert!((mean - 0.41 * 255.0).abs() < 0.15, "{mean}");
    }

    #[test]
    fn vivid_keeps_the_colour_between_and_its_ends_exactly() {
        let mut g = gradient(Kind::Linear);
        g.stops = vec![stop(0.0, [0.0, 0.0, 1.0], 1.0), stop(1.0, [1.0, 1.0, 0.0], 1.0)];
        let grey = at(&g, 50.0, 0.0);
        g.vivid = true;
        let between = at(&g, 50.0, 0.0);
        let spread = |c: [u8; 4]| c[..3].iter().max().unwrap() - c[..3].iter().min().unwrap();
        assert!(spread(between) > spread(grey) + 20, "{between:?} from {grey:?}");
        for (x, c) in [(0.0, [0, 0, 255]), (100.0, [255, 255, 0])] {
            let got = at(&g, x, 0.0);
            assert!(got.iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 2), "{got:?}");
        }
    }
}
