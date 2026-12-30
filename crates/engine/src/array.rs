//! What is painted repeated: along a line, in a grid, round a point, each copy a step on from the
//! one before it, or scattered. Where each copy goes is worked out here, and the copies drawn.

use crate::geom::{Affine, IRect, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Line,
    Grid,
    Radial,
    /// Each copy moved, turned and sized from the one before it.
    Step,
    Scatter,
}

/// The most copies there are of anything, itself with them.
pub const MOST: u32 = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Array {
    pub kind: Kind,
    /// How many there are, the first with them; a grid's columns and rows.
    pub count: u32,
    pub columns: u32,
    pub rows: u32,
    /// From one to the next (canvas pixels): a grid's across and down.
    pub step: Vec2,
    /// What a radial array goes round, and how much of the way (1 all of it).
    pub centre: Vec2,
    pub sweep: f32,
    /// Copies turned as they go round.
    pub turns: bool,
    /// Each turned from the one before it (radians), and how big it is beside it.
    pub turn: f32,
    pub size: f32,
    /// How much of the last copy's paint has faded away, 0..1.
    pub fade: f32,
    /// How far copies are scattered either way, how unalike their turns and sizes are (0..1), and
    /// which scattering it is.
    pub spread: Vec2,
    pub unalike: f32,
    pub seed: u32,
}

/// 0..1, the same each time for the same numbers.
fn chance(seed: u32, n: u32) -> f32 {
    let mut v = seed.wrapping_mul(0x9E37_79B9) ^ n.wrapping_mul(0x85EB_CA6B).wrapping_add(0x27D4_EB2F);
    v ^= v >> 15;
    v = v.wrapping_mul(0x2C1B_3C6D);
    v ^= v >> 12;
    v = v.wrapping_mul(0x297A_2D39);
    v ^= v >> 15;
    (v >> 8) as f32 / 16_777_216.0
}

impl Array {
    /// Where each copy of what is about `middle` goes, and how much of its paint shows; the first
    /// where it is.
    pub fn copies(&self, middle: Vec2) -> Vec<(Affine, f32)> {
        let count = match self.kind {
            Kind::Grid => self.columns.clamp(1, 60).saturating_mul(self.rows.clamp(1, 60)),
            _ => self.count,
        }
        .clamp(1, MOST);
        let about = |turn: f32, size: f32, to: Vec2| {
            Affine::translate(middle * -1.0)
                .then(Affine::scale(size.clamp(0.01, 100.0)))
                .then(Affine::rotate(turn))
                .then(Affine::translate(to))
        };
        let faded = |i: u32| 1.0 - self.fade.clamp(0.0, 1.0) * i as f32 / count.saturating_sub(1).max(1) as f32;
        let mut out = Vec::with_capacity(count as usize);
        let (mut at, mut turn, mut size) = (middle, 0.0f32, 1.0f32);
        for i in 0..count {
            let place = match self.kind {
                _ if i == 0 => Affine::IDENTITY,
                Kind::Line => Affine::translate(self.step * i as f32),
                Kind::Grid => {
                    let columns = self.columns.clamp(1, 60);
                    let (x, y) = ((i % columns) as f32, (i / columns) as f32);
                    Affine::translate(Vec2::new(self.step.x * x, self.step.y * y))
                }
                Kind::Radial => {
                    // all the way round, the last stops one short of the first
                    let whole = self.sweep >= 0.999;
                    let parts = if whole { count } else { count - 1 }.max(1);
                    let round = std::f32::consts::TAU * self.sweep.clamp(0.0, 1.0) * i as f32 / parts as f32;
                    let way = middle - self.centre;
                    let (sin, cos) = round.sin_cos();
                    let to = self.centre + Vec2::new(way.x * cos - way.y * sin, way.x * sin + way.y * cos);
                    about(if self.turns { round } else { 0.0 }, 1.0, to)
                }
                Kind::Step => {
                    // the way on turns and shrinks with the copies: a spiral
                    let (sin, cos) = turn.sin_cos();
                    let on = Vec2::new(self.step.x * cos - self.step.y * sin, self.step.x * sin + self.step.y * cos);
                    at = at + on * size;
                    turn += self.turn;
                    size *= self.size.clamp(0.1, 10.0);
                    about(turn, size, at)
                }
                Kind::Scatter => {
                    let c = |k: u32| chance(self.seed, i * 4 + k) * 2.0 - 1.0;
                    let unalike = self.unalike.clamp(0.0, 1.0);
                    let to = middle + Vec2::new(self.spread.x * c(0), self.spread.y * c(1));
                    about(c(2) * std::f32::consts::PI * unalike, 1.0 + c(3) * 0.7 * unalike, to)
                }
            };
            out.push((place, faded(i)));
        }
        out
    }
}

fn corners(rect: IRect, m: Affine) -> [Vec2; 4] {
    let (x0, y0, x1, y1) = (rect.x0 as f32, rect.y0 as f32, rect.x1 as f32, rect.y1 as f32);
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| m.apply(Vec2::new(x, y)))
}

/// What `copies` of what lies in `rect` reach, within `most`.
pub fn reach(rect: IRect, copies: &[(Affine, f32)], most: IRect) -> IRect {
    let n = |v: f32| if v.is_finite() { v.clamp(-1e9, 1e9) as i32 } else { 0 };
    let mut all = IRect::EMPTY;
    for (m, _) in copies {
        let c = corners(rect, *m);
        let (lo, hi) = c.iter().fold((c[0], c[0]), |(lo, hi), p| {
            (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
        });
        let there = IRect::new(n(lo.x.floor()), n(lo.y.floor()), n(hi.x.ceil()), n(hi.y.ceil())).intersect(most);
        if !there.is_empty() {
            all = if all.is_empty() { there } else { all.union(there) };
        }
    }
    all
}

/// `copies` of `pixels` (what lies in `rect`, premultiplied RGBA8), each over the ones before it, on
/// `out` (what lies in `region`), on every core. One only moved by whole pixels is its very pixels.
pub fn draw(out: &mut [[u8; 4]], region: IRect, pixels: &[[u8; 4]], rect: IRect, copies: &[(Affine, f32)]) {
    let (w, h) = (rect.width() as i32, rect.height() as i32);
    let across = region.width() as usize;
    let placed: Vec<(Affine, Affine, f32, IRect)> = copies
        .iter()
        .filter_map(|(m, shows)| {
            let there = reach(rect, &[(*m, 1.0)], region);
            let small = |v: f32| (v - v.round()).abs() < 0.02;
            let moved = (m.a - 1.0).abs() + m.b.abs() + m.c.abs() + (m.d - 1.0).abs() < 1e-6;
            let m =
                if moved && small(m.e) && small(m.f) { Affine { e: m.e.round(), f: m.f.round(), ..*m } } else { *m };
            Some((m, m.inverse()?, shows.clamp(0.0, 1.0), there)).filter(|p| !p.3.is_empty())
        })
        .collect();
    let read = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= w || y >= h {
            return [0.0; 4];
        }
        pixels.get(y as usize * w as usize + x as usize).map_or([0.0; 4], |p| p.map(f32::from))
    };
    crate::selection::by_bands(out, across, |first, rows| {
        for (_, back, shows, there) in &placed {
            // looked at in two by two where it is made much smaller
            let looks: &[(f32, f32)] = if back.a.hypot(back.b) > 1.6 {
                &[(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)]
            } else {
                &[(0.5, 0.5)]
            };
            for (k, row) in rows.chunks_mut(across.max(1)).enumerate() {
                let y = region.y0 + (first + k) as i32;
                if y < there.y0 || y >= there.y1 {
                    continue;
                }
                for x in there.x0..there.x1 {
                    let mut sum = [0.0f32; 4];
                    for (lx, ly) in looks {
                        let p = back.apply(Vec2::new(x as f32 + lx, y as f32 + ly));
                        let (px, py) = (p.x - rect.x0 as f32 - 0.5, p.y - rect.y0 as f32 - 0.5);
                        if px <= -1.0 || py <= -1.0 || px >= w as f32 || py >= h as f32 {
                            continue;
                        }
                        let (ix, iy) = (px.floor(), py.floor());
                        let (fx, fy) = (px - ix, py - iy);
                        let (ix, iy) = (ix as i32, iy as i32);
                        for (dx, dy, share) in [
                            (0, 0, (1.0 - fx) * (1.0 - fy)),
                            (1, 0, fx * (1.0 - fy)),
                            (0, 1, (1.0 - fx) * fy),
                            (1, 1, fx * fy),
                        ] {
                            if share > 0.0 {
                                for (s, v) in sum.iter_mut().zip(read(ix + dx, iy + dy)) {
                                    *s += v * share;
                                }
                            }
                        }
                    }
                    let k = shows / looks.len() as f32;
                    let over = sum.map(|v| v * k);
                    if over[3] <= 0.0 {
                        continue;
                    }
                    let Some(px) = row.get_mut((x - region.x0) as usize) else { continue };
                    let left = 1.0 - over[3] / 255.0;
                    for (c, v) in px.iter_mut().zip(over) {
                        *c = (v + f32::from(*c) * left).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    });
}

/// `out` (what lies in `region` of a canvas `whole`) made what `pixels` (what lies in `rect`) are
/// carried there by `m`: wherever `m` carries some part of the canvas, clear or not.
pub fn replace(out: &mut [[u8; 4]], region: IRect, pixels: &[[u8; 4]], rect: IRect, m: Affine, whole: IRect) {
    let Some(back) = m.inverse() else { return };
    let mut new = vec![[0u8; 4]; out.len()];
    draw(&mut new, region, pixels, rect, &[(m, 1.0)]);
    let across = region.width().max(1) as usize;
    for (k, (px, new)) in out.iter_mut().zip(new).enumerate() {
        let (x, y) = (region.x0 as f32 + (k % across) as f32 + 0.5, region.y0 as f32 + (k / across) as f32 + 0.5);
        let p = back.apply(Vec2::new(x, y));
        if p.x > whole.x0 as f32 && p.y > whole.y0 as f32 && p.x < whole.x1 as f32 && p.y < whole.y1 as f32 {
            *px = new;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn array(kind: Kind) -> Array {
        Array {
            kind,
            count: 4,
            columns: 3,
            rows: 2,
            step: Vec2::new(10.0, 6.0),
            centre: Vec2::new(50.0, 50.0),
            sweep: 1.0,
            turns: true,
            turn: 0.0,
            size: 1.0,
            fade: 0.0,
            spread: Vec2::new(30.0, 20.0),
            unalike: 0.5,
            seed: 1,
        }
    }

    #[test]
    fn each_kind_puts_its_copies_where_it_should() {
        let middle = Vec2::new(50.0, 20.0);
        let at = |a: &Array| -> Vec<Vec2> { a.copies(middle).iter().map(|(m, _)| m.apply(middle)).collect() };
        let near = |a: Vec2, x: f32, y: f32| assert!(a.distance(Vec2::new(x, y)) < 0.01, "{a:?} {x} {y}");
        let line = at(&array(Kind::Line));
        near(line[3], 80.0, 38.0);
        let grid = at(&array(Kind::Grid));
        assert_eq!(grid.len(), 6);
        near(grid[2], 70.0, 20.0);
        near(grid[5], 70.0, 26.0);
        let round = at(&array(Kind::Radial));
        near(round[1], 80.0, 50.0);
        near(round[2], 50.0, 80.0);
        let half = at(&Array { sweep: 0.5, ..array(Kind::Radial) });
        near(half[3], 50.0, 80.0);
        // a step with a quarter turn comes round to where it began
        let spiral =
            Array { count: 5, turn: std::f32::consts::FRAC_PI_2, step: Vec2::new(10.0, 0.0), ..array(Kind::Step) };
        near(at(&spiral)[4], 50.0, 20.0);
        let scatter = at(&array(Kind::Scatter));
        assert!(scatter.iter().all(|p| (p.x - 50.0).abs() <= 30.0 && (p.y - 20.0).abs() <= 20.0));
        assert_eq!(scatter, at(&array(Kind::Scatter)), "the same each time");
        for kind in [Kind::Line, Kind::Grid, Kind::Radial, Kind::Step, Kind::Scatter] {
            near(at(&array(kind))[0], 50.0, 20.0);
        }
    }

    #[test]
    fn a_copy_moved_by_whole_pixels_is_the_same_pixels_and_a_turned_one_keeps_its_paint() {
        let rect = IRect::new(4, 4, 12, 12);
        let pixels: Vec<[u8; 4]> = (0..64u8).map(|i| [i, 0, 0, 255]).collect();
        let region = IRect::new(0, 0, 64, 64);
        let mut out = vec![[0u8; 4]; 64 * 64];
        let step = Array { step: Vec2::new(20.0, 0.0), count: 3, ..array(Kind::Line) };
        draw(&mut out, region, &pixels, rect, &step.copies(Vec2::new(8.0, 8.0)));
        for i in 0..3 {
            assert_eq!(out[5 * 64 + 5 + 20 * i], pixels[9]);
        }
        assert_eq!(out[5 * 64 + 13], [0; 4]);
        let mut out = vec![[0u8; 4]; 64 * 64];
        let turned = Affine::translate(Vec2::new(-8.0, -8.0))
            .then(Affine::rotate(0.5))
            .then(Affine::translate(Vec2::new(32.0, 32.0)));
        draw(&mut out, region, &pixels, rect, &[(turned, 0.5)]);
        let paint: f32 = out.iter().map(|p| f32::from(p[3])).sum::<f32>() / 255.0;
        assert!((paint - 32.0).abs() < 1.0, "{paint}");
    }
}
