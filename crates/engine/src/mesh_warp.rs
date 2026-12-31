//! A layer's paint bent by a grid of points laid over it, as an effect of the layer's: what is in each of its
//! cells goes where the cell's corners are dragged to. The paint itself stays as it is, so the points can be
//! dragged on at any time after.

use crate::document::LayerFilter;
use crate::geom::{Affine, Vec2};

/// The effect a layer keeps one as.
pub const EFFECT: &str = "effect.warp";
/// The most cells across, and down.
pub const MOST_CELLS: usize = 15;

#[derive(Clone, Debug, PartialEq)]
pub struct MeshWarp {
    pub columns: usize,
    pub rows: usize,
    /// Bent evenly through its points, else straight from each to the next.
    pub smooth: bool,
    /// Where the grid lay as nothing was bent: the unit square's place on the canvas.
    pub over: Affine,
    /// Where its points are, row by row: a column's and a row's more than there are cells.
    points: Vec<Vec2>,
}

impl MeshWarp {
    /// Laid over the box from `lo` to `hi`, bending nothing yet.
    pub fn over_box(lo: Vec2, hi: Vec2, columns: usize, rows: usize) -> MeshWarp {
        let size = Vec2::new((hi.x - lo.x).max(1.0), (hi.y - lo.y).max(1.0));
        let over = Affine { a: size.x, b: 0.0, c: 0.0, d: size.y, e: lo.x, f: lo.y };
        let (columns, rows) = (columns.clamp(1, MOST_CELLS), rows.clamp(1, MOST_CELLS));
        let mut m = MeshWarp { columns, rows, smooth: true, over, points: Vec::new() };
        m.reset();
        m
    }

    /// Every point back where it bends nothing.
    pub fn reset(&mut self) {
        let (across, down) = (self.columns as f32, self.rows as f32);
        let at = |i: usize, j: usize| self.over.apply(Vec2::new(i as f32 / across, j as f32 / down));
        self.points =
            (0..=self.rows).flat_map(|j| (0..=self.columns).map(move |i| (i, j))).map(|(i, j)| at(i, j)).collect();
    }

    pub fn points(&self) -> &[Vec2] {
        &self.points
    }

    pub fn bring(&mut self, i: usize, to: Vec2) {
        if let Some(p) = self.points.get_mut(i).filter(|_| to.is_finite()) {
            *p = to;
        }
    }

    /// Point (`i`, `j`); past the grid's side, as far on again as the last two are apart.
    fn place(&self, i: isize, j: isize) -> Vec2 {
        let (across, down) = (self.columns as isize, self.rows as isize);
        if i < 0 || i > across {
            let (edge, next) = if i < 0 { (0, 1) } else { (across, across - 1) };
            return self.place(edge, j) * 2.0 - self.place(next, j);
        }
        if j < 0 || j > down {
            let (edge, next) = if j < 0 { (0, 1) } else { (down, down - 1) };
            return self.place(i, edge) * 2.0 - self.place(i, next);
        }
        usize::try_from(j * (across + 1) + i).ok().and_then(|k| self.points.get(k)).copied().unwrap_or_default()
    }

    /// Where (`u`, `v`) of what the grid lay over (each 0..1) goes.
    pub fn at(&self, u: f32, v: f32) -> Vec2 {
        let along = |t: f32, cells: usize| {
            let t = t.clamp(0.0, 1.0) * cells as f32;
            let i = (t.floor() as usize).min(cells - 1);
            (i as isize, t - i as f32)
        };
        let ((i, s), (j, t)) = (along(u, self.columns.max(1)), along(v, self.rows.max(1)));
        if !self.smooth {
            let row = |j: isize| self.place(i, j).lerp(self.place(i + 1, j), s);
            return row(j).lerp(row(j + 1), t);
        }
        // (a curve through its points, as Catmull and Rom have it)
        let through = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            [-t3 + 2.0 * t2 - t, 3.0 * t3 - 5.0 * t2 + 2.0, -3.0 * t3 + 4.0 * t2 + t, t3 - t2].map(|k| k / 2.0)
        };
        let sum = |weights: [f32; 4], of: &dyn Fn(isize) -> Vec2| {
            (-1..).zip(weights).fold(Vec2::ZERO, |sum, (k, w)| sum + of(k) * w)
        };
        sum(through(t), &|b| sum(through(s), &|a| self.place(i + a, j + b)))
    }

    /// The grid with so many cells, bent as it is now.
    pub fn divide(&mut self, columns: usize, rows: usize) {
        let (columns, rows) = (columns.clamp(1, MOST_CELLS), rows.clamp(1, MOST_CELLS));
        if (columns, rows) == (self.columns, self.rows) {
            return;
        }
        let points = (0..=rows)
            .flat_map(|j| (0..=columns).map(move |i| (i as f32 / columns as f32, j as f32 / rows as f32)))
            .map(|(u, v)| self.at(u, v))
            .collect();
        (self.columns, self.rows, self.points) = (columns, rows, points);
    }

    /// How finely each cell is drawn.
    fn steps(&self) -> usize {
        (96 / self.columns.max(self.rows).max(1)).clamp(6, 32)
    }

    /// What it draws, as triangles: each corner where it goes on the canvas, and where what is there comes
    /// from.
    pub fn triangles(&self) -> Vec<[f32; 4]> {
        let n = self.steps();
        let (across, down) = (self.columns * n, self.rows * n);
        let corners: Vec<[f32; 4]> = (0..=down)
            .flat_map(|j| (0..=across).map(move |i| (i as f32 / across as f32, j as f32 / down as f32)))
            .map(|(u, v)| {
                let (to, from) = (self.at(u, v), self.over.apply(Vec2::new(u, v)));
                [to.x, to.y, from.x, from.y]
            })
            .collect();
        let corner = |i: usize, j: usize| corners.get(j * (across + 1) + i).copied().unwrap_or_default();
        let mut out = Vec::with_capacity(across * down * 6);
        for j in 0..down {
            for i in 0..across {
                let (a, b, c, d) = (corner(i, j), corner(i + 1, j), corner(i + 1, j + 1), corner(i, j + 1));
                out.extend([a, b, c, a, c, d]);
            }
        }
        out
    }

    /// Its lines, across then down, each through so many points.
    pub fn lines(&self) -> Vec<Vec<Vec2>> {
        let n = if self.smooth { 10 } else { 1 };
        let line = |across: bool, k: usize| {
            let (cells, others) = if across { (self.columns, self.rows) } else { (self.rows, self.columns) };
            let side = k as f32 / others as f32;
            (0..=cells * n)
                .map(|s| {
                    let t = s as f32 / (cells * n) as f32;
                    if across { self.at(t, side) } else { self.at(side, t) }
                })
                .collect()
        };
        (0..=self.rows).map(|k| line(true, k)).chain((0..=self.columns).map(|k| line(false, k))).collect()
    }

    /// Where of what it lay over (0..1 each way) `p` shows; none off it.
    pub fn locate(&self, p: Vec2) -> Option<(f32, f32)> {
        const N: usize = 6;
        let (across, down) = (self.columns * N, self.rows * N);
        let grid = |i: usize, j: usize| Vec2::new(i as f32 / across as f32, j as f32 / down as f32);
        let mut found = None;
        for (i, j) in (0..down).flat_map(|j| (0..across).map(move |i| (i, j))) {
            for corners in [[(0, 0), (1, 0), (1, 1)], [(0, 0), (1, 1), (0, 1)]] {
                let [a, b, c] = corners.map(|(x, y)| grid(i + x, j + y));
                let [pa, pb, pc] = [a, b, c].map(|q| self.at(q.x, q.y));
                let whole = (pb - pa).cross(pc - pa);
                if whole.abs() < 1e-6 {
                    continue;
                }
                let (s, t) = ((p - pa).cross(pc - pa) / whole, (pb - pa).cross(p - pa) / whole);
                if s >= -1e-4 && t >= -1e-4 && s + t <= 1.0001 {
                    // (the last: it is drawn over the others)
                    let q = a + (b - a) * s + (c - a) * t;
                    found = Some((q.x, q.y));
                }
            }
        }
        found
    }

    /// Bent by `by` where (`u`, `v`) goes: the points about it moved, the nearer the more.
    pub fn pull(&mut self, (u, v): (f32, f32), by: Vec2) {
        let (x, y) = (u * self.columns as f32, v * self.rows as f32);
        let near: Vec<(usize, f32)> = (0..self.points.len())
            .filter_map(|k| {
                let (i, j) = ((k % (self.columns + 1)) as f32, (k / (self.columns + 1)) as f32);
                let far = ((i - x) * (i - x) + (j - y) * (j - y)).sqrt() / 1.6;
                (far < 1.0).then_some((k, (1.0 - far * far) * (1.0 - far * far)))
            })
            .collect();
        let was = self.at(u, v);
        let mut moved = self.clone();
        near.iter().for_each(|(k, w)| moved.points.iter_mut().skip(*k).take(1).for_each(|p| *p = *p + by * *w));
        // (as much as brings what is held where it is dragged)
        let went = moved.at(u, v) - was;
        let k = went.dot(by) / by.dot(by).max(1e-9);
        if k > 1e-3 {
            near.iter()
                .for_each(|(i, w)| self.points.iter_mut().skip(*i).take(1).for_each(|p| *p = *p + by * (*w / k)));
        }
    }

    /// Kept as `filter`'s values.
    pub fn keep(&self, filter: &mut LayerFilter) {
        for (key, v) in [
            ("columns", self.columns as f32),
            ("rows", self.rows as f32),
            ("smooth", if self.smooth { 1.0 } else { 0.0 }),
        ] {
            filter.set(key, v);
        }
        let m = self.over;
        filter.set_table("over", &[m.a, m.b, m.c, m.d, m.e, m.f]);
        filter.set_table("points", &self.points.iter().flat_map(|p| [p.x, p.y]).collect::<Vec<_>>());
    }

    pub fn filter(&self) -> LayerFilter {
        let mut filter = LayerFilter::new(EFFECT, []);
        self.keep(&mut filter);
        filter
    }

    /// The one `filter` keeps, if it is one.
    pub fn kept(filter: &LayerFilter) -> Option<MeshWarp> {
        if filter.filter != EFFECT {
            return None;
        }
        let cells = |key: &str| (filter.value(key).unwrap_or(1.0).max(1.0) as usize).min(MOST_CELLS);
        let &[a, b, c, d, e, f] = filter.table("over")? else { return None };
        let (columns, rows) = (cells("columns"), cells("rows"));
        let points: Vec<Vec2> =
            filter.table("points")?.as_chunks::<2>().0.iter().map(|[x, y]| Vec2::new(*x, *y)).collect();
        let over = Affine { a, b, c, d, e, f };
        let whole = points.len() == (columns + 1) * (rows + 1) && over.determinant().abs() > 1e-6;
        whole.then(|| MeshWarp { columns, rows, smooth: filter.value("smooth").unwrap_or(1.0) >= 0.5, over, points })
    }

    /// Carried with its layer's paint by `m`.
    pub fn carried(&self, m: Affine) -> MeshWarp {
        MeshWarp { over: self.over.then(m), points: self.points.iter().map(|p| m.apply(*p)).collect(), ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec2, b: Vec2) -> bool {
        a.distance(b) < 0.02
    }

    #[test]
    fn a_grid_laid_bends_nothing_and_goes_through_its_points() {
        let (lo, hi) = (Vec2::new(10.0, 20.0), Vec2::new(110.0, 80.0));
        let mut m = MeshWarp::over_box(lo, hi, 4, 3);
        assert!(m.triangles().iter().all(|[x, y, u, v]| (x - u).abs() < 0.01 && (y - v).abs() < 0.01));
        assert_eq!(m.points().len(), 20);
        m.bring(6, Vec2::new(50.0, 50.0));
        for smooth in [true, false] {
            m.smooth = smooth;
            assert!(near(m.at(0.25, 1.0 / 3.0), Vec2::new(50.0, 50.0)));
            assert!(near(m.at(1.0, 1.0), hi) && near(m.at(0.0, 0.0), lo));
        }
        let back = MeshWarp::kept(&m.filter()).unwrap();
        assert_eq!(back, m);
        m.reset();
        assert!(near(m.at(0.25, 1.0 / 3.0), Vec2::new(35.0, 40.0)));
        // the most cells still fit what an effect keeps
        m.divide(MOST_CELLS, 99);
        assert_eq!(MeshWarp::kept(&m.filter()), Some(m));
    }

    #[test]
    fn more_cells_keep_the_bend_and_what_is_held_follows() {
        let mut m = MeshWarp::over_box(Vec2::ZERO, Vec2::new(100.0, 100.0), 2, 2);
        m.bring(4, Vec2::new(70.0, 60.0));
        let was = m.at(0.5, 0.5);
        m.divide(4, 4);
        assert!(near(m.at(0.5, 0.5), was) && m.points().len() == 25);
        let held = m.locate(Vec2::new(30.0, 40.0)).unwrap();
        assert!(
            near(m.at(held.0, held.1), Vec2::new(30.0, 40.0))
                || m.at(held.0, held.1).distance(Vec2::new(30.0, 40.0)) < 1.0
        );
        let from = m.at(held.0, held.1);
        m.pull(held, Vec2::new(12.0, -5.0));
        assert!(near(m.at(held.0, held.1), from + Vec2::new(12.0, -5.0)));
        assert_eq!(m.locate(Vec2::new(-50.0, 0.0)), None);
        let turned = m.carried(Affine::rotate(0.5));
        assert!(near(turned.at(0.3, 0.7), Affine::rotate(0.5).apply(m.at(0.3, 0.7))));
    }
}
