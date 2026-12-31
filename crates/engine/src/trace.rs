//! Painted lines found again as lines: thinned to their middles, followed from end to end, each place as
//! wide as the paint is there.

use crate::geom::Vec2;

/// Paint this opaque is part of a line.
const PAINTED: u8 = 110;
/// The most lines found in a picture.
const MOST: usize = 4000;

/// A line found: places along its middle, each with how far the paint goes either side, and its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Traced {
    pub points: Vec<(Vec2, f32)>,
    pub colour: [f32; 3],
}

struct Picture {
    w: i32,
    h: i32,
    on: Vec<bool>,
}

impl Picture {
    fn at(&self, x: i32, y: i32) -> bool {
        (0..self.w).contains(&x) && (0..self.h).contains(&y) && self.on.get((y * self.w + x) as usize) == Some(&true)
    }

    /// The eight round (`x`, `y`), from the one above it clockwise.
    fn round(&self, x: i32, y: i32) -> [bool; 8] {
        ROUND.map(|(dx, dy)| self.at(x + dx, y + dy))
    }
}

const ROUND: [(i32, i32); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];

/// How far each painted pixel is from the nearest bare one (chamfered: within a few percent).
fn depths(p: &Picture) -> Vec<f32> {
    let (w, h) = (p.w, p.h);
    let mut d: Vec<f32> = p.on.iter().map(|on| if *on { 1e9 } else { 0.0 }).collect();
    let near = |d: &[f32], x: i32, y: i32| {
        if (0..w).contains(&x) && (0..h).contains(&y) {
            d.get((y * w + x) as usize).copied().unwrap_or(0.0)
        } else {
            0.0
        }
    };
    let ways = [(-1, 0, 0.955), (0, -1, 0.955), (-1, -1, 1.369), (1, -1, 1.369)];
    for y in 0..h {
        for x in 0..w {
            let v = ways.iter().fold(near(&d, x, y), |v, (dx, dy, c)| v.min(near(&d, x + dx, y + dy) + c));
            if let Some(slot) = d.get_mut((y * w + x) as usize) {
                *slot = v;
            }
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let v = ways.iter().fold(near(&d, x, y), |v, (dx, dy, c)| v.min(near(&d, x - dx, y - dy) + c));
            if let Some(slot) = d.get_mut((y * w + x) as usize) {
                *slot = v;
            }
        }
    }
    d
}

/// Thins what is painted to lines a pixel wide down its middle (Zhang and Suen's), only what is at an edge
/// looked at each time round.
fn thin(p: &mut Picture) {
    let edge = |p: &Picture, x: i32, y: i32| p.at(x, y) && p.round(x, y).contains(&false);
    let mut edges: Vec<(i32, i32)> =
        (0..p.h).flat_map(|y| (0..p.w).map(move |x| (x, y))).filter(|(x, y)| edge(p, *x, *y)).collect();
    loop {
        let mut gone = Vec::new();
        for second in [false, true] {
            let mut off = Vec::new();
            for &(x, y) in &edges {
                if !p.at(x, y) {
                    continue;
                }
                let n = p.round(x, y);
                let count = n.iter().filter(|v| **v).count();
                let turns = n.iter().zip(n.iter().cycle().skip(1)).filter(|(a, b)| !**a && **b).count();
                let [up, _, right, _, down, _, left, _] = n;
                let faces = if second {
                    !(up && right && left) && !(up && down && left)
                } else {
                    !(up && right && down) && !(right && down && left)
                };
                if (2..=6).contains(&count) && turns == 1 && faces {
                    off.push((x, y));
                }
            }
            for &(x, y) in &off {
                if let Some(v) = p.on.get_mut((y * p.w + x) as usize) {
                    *v = false;
                }
            }
            gone.extend(off);
        }
        if gone.is_empty() {
            return;
        }
        let mut next: Vec<(i32, i32)> = edges.iter().copied().filter(|(x, y)| p.at(*x, *y)).collect();
        for (x, y) in gone {
            next.extend(ROUND.iter().map(|(dx, dy)| (x + dx, y + dy)).filter(|(x, y)| p.at(*x, *y)));
        }
        next.sort_unstable();
        next.dedup();
        edges = next;
    }
}

type Place = (i32, i32);
/// A stretch, by number, and which end of it.
type End = (usize, usize);

/// A stretch between two places where lines end or meet (`ends`, by number; none for one that closes on
/// itself).
struct Stretch {
    path: Vec<Place>,
    ends: Option<[usize; 2]>,
}

/// The ways on from a pixel of a thinned line: straight ones, and those round a corner only where no
/// straight ones lead there.
fn beside(p: &Picture, (x, y): Place) -> impl Iterator<Item = Place> {
    let way = move |(dx, dy): Place| {
        let round = dx != 0 && dy != 0 && (p.at(x + dx, y) || p.at(x, y + dy));
        (p.at(x + dx, y + dy) && !round).then_some((x + dx, y + dy))
    };
    let ways = [(0, -1), (1, 0), (0, 1), (-1, 0), (1, -1), (1, 1), (-1, 1), (-1, -1)].map(way);
    ways.into_iter().flatten()
}

/// The thinned picture taken apart: where lines end or meet, each its middle, and the stretches between.
fn stretches(p: &Picture) -> (Vec<Vec2>, Vec<Stretch>) {
    let index = |(x, y): Place| (y * p.w + x) as usize;
    let on: Vec<Place> = (0..p.h).flat_map(|y| (0..p.w).map(move |x| (x, y))).filter(|q| p.at(q.0, q.1)).collect();
    const NONE: usize = usize::MAX;
    const SEEN: usize = usize::MAX - 1;
    // whose each pixel is: a meeting's or an end's, a stretch's once walked, or no one's yet
    let mut whose = vec![NONE; p.on.len()];
    let of = |whose: &[usize], q: Place| whose.get(index(q)).copied().unwrap_or(SEEN);
    let put = |whose: &mut Vec<usize>, q: Place, to: usize| {
        if let Some(w) = whose.get_mut(index(q)) {
            *w = to;
        }
    };
    let meets = |q: Place| beside(p, q).count() > 2;
    let mut middles: Vec<Vec2> = Vec::new();
    let mut nodes: Vec<Vec<Place>> = Vec::new();
    for &q in &on {
        let ways = beside(p, q).count();
        if ways == 2 || of(&whose, q) != NONE {
            continue;
        }
        let me = nodes.len();
        let mut mine = vec![q];
        put(&mut whose, q, me);
        let mut k = 0;
        while ways > 2 && k < mine.len() {
            let Some(&(x, y)) = mine.get(k) else { break };
            k += 1;
            for (dx, dy) in ROUND {
                let to = (x + dx, y + dy);
                if p.at(to.0, to.1) && of(&whose, to) == NONE && meets(to) {
                    put(&mut whose, to, me);
                    mine.push(to);
                }
            }
        }
        let sum = mine.iter().fold(Vec2::ZERO, |s, q| s + Vec2::new(q.0 as f32, q.1 as f32));
        middles.push(sum * (1.0 / mine.len() as f32));
        nodes.push(mine);
    }
    let mut found: Vec<Stretch> = Vec::new();
    let mut joined: std::collections::HashSet<(Place, Place)> = std::collections::HashSet::new();
    let mut walk = |whose: &mut Vec<usize>, from: Place, to: Place| -> Option<Vec<Place>> {
        let mut path = vec![from];
        let (mut last, mut now) = (from, to);
        loop {
            path.push(now);
            match of(whose, now) {
                NONE => {}
                SEEN => return None,
                // another meeting straight off: once, whichever way it is come to
                _ => return (path.len() > 2 || joined.insert((from.min(now), from.max(now)))).then_some(path),
            }
            put(whose, now, SEEN);
            let next = beside(p, now).find(|q| *q != last)?;
            if of(whose, next) == SEEN {
                // round to where it began
                path.push(next);
                return Some(path);
            }
            (last, now) = (now, next);
        }
    };
    for (me, mine) in nodes.iter().enumerate() {
        for &q in mine {
            for to in beside(p, q) {
                if of(&whose, to) == me || of(&whose, to) == SEEN {
                    continue;
                }
                if let Some(path) = walk(&mut whose, q, to) {
                    let end = path.last().map_or(me, |q| of(&whose, *q));
                    found.push(Stretch { path, ends: Some([me, end]) });
                }
            }
        }
    }
    for &q in &on {
        if of(&whose, q) != NONE {
            continue;
        }
        put(&mut whose, q, SEEN);
        let Some(to) = beside(p, q).next() else { continue };
        if let Some(path) = walk(&mut whose, q, to) {
            found.push(Stretch { path, ends: None });
        }
    }
    (middles, found)
}

/// The lines painted in `rgba` (premultiplied, `width` wide): those that cross two, each going on the way
/// it went.
pub fn lines(rgba: &[[u8; 4]], width: u32) -> Vec<Traced> {
    let w = width as i32;
    let h = (rgba.len() / width.max(1) as usize) as i32;
    let mut p = Picture { w, h, on: rgba.iter().map(|px| px[3] >= PAINTED).collect() };
    let depth = depths(&p);
    thin(&mut p);
    // (to the paint's edge, short of the bare pixel's middle, and less what a brush's soft edge adds)
    let deep = |x: i32, y: i32| {
        let d = depth.get((y * w + x) as usize).copied().unwrap_or(1.0);
        (d * 1.047 - 0.7).max(d * 0.55).max(0.4)
    };
    let (middles, mut found) = stretches(&p);
    drop(p);
    let thick = |s: &Stretch| {
        let mut all: Vec<f32> = s.path.iter().map(|q| deep(q.0, q.1)).collect();
        all.sort_by(f32::total_cmp);
        all.get(all.len() / 2).copied().unwrap_or(1.0)
    };
    let most = |s: &Stretch| s.path.iter().map(|q| deep(q.0, q.1)).fold(0.0, f32::max);
    let count = |found: &[Stretch]| {
        let mut ways = vec![0usize; middles.len()];
        for end in found.iter().filter_map(|s| s.ends).flatten() {
            if let Some(n) = ways.get_mut(end) {
                *n += 1;
            }
        }
        ways
    };
    // what only sticks out as far as the line is thick is its edge, not a line
    let ways = count(&found);
    let at = |ways: &[usize], end: usize| ways.get(end).copied().unwrap_or(0);
    found.retain(|s| {
        s.ends.is_none_or(|[a, b]| {
            let free = (at(&ways, a) < 2) != (at(&ways, b) < 2);
            !free || s.path.len() as f32 > most(s) * 1.4 + 1.0
        })
    });
    // two lines across each other meet twice, a little apart: once
    let ways = count(&found);
    let mut same: Vec<usize> = (0..middles.len()).collect();
    fn first(same: &[usize], mut i: usize) -> usize {
        while let Some(&up) = same.get(i).filter(|up| **up != i) {
            i = up;
        }
        i
    }
    found.retain(|s| {
        let Some([a, b]) = s.ends else { return true };
        let short = a != b && at(&ways, a) > 2 && at(&ways, b) > 2 && (s.path.len() as f32) < most(s) * 2.2 + 1.0;
        if short {
            let (a, b) = (first(&same, a), first(&same, b));
            if let Some(up) = same.get_mut(a) {
                *up = b;
            }
        }
        !short
    });
    let mut meeting: Vec<(Vec2, f32)> = vec![(Vec2::ZERO, 0.0); middles.len()];
    for (i, m) in middles.iter().enumerate() {
        if let Some(to) = meeting.get_mut(first(&same, i)) {
            *to = (to.0 + *m, to.1 + 1.0);
        }
    }
    let middle = |i: usize| meeting.get(i).map_or(Vec2::ZERO, |(sum, n)| *sum * (1.0 / n.max(1.0)));
    // at each meeting, those that go on straightest across it are one line; only two there are always
    let mut ends: Vec<Vec<End>> = vec![Vec::new(); middles.len()];
    for (i, s) in found.iter().enumerate() {
        for (k, end) in s.ends.into_iter().flatten().enumerate() {
            if let Some(list) = ends.get_mut(first(&same, end)) {
                list.push((i, k));
            }
        }
    }
    let far = |q: &Place, from: Vec2| Vec2::new(q.0 as f32, q.1 as f32).distance(from);
    let way = |i: usize, k: usize, from: Vec2| -> Vec2 {
        let Some(s) = found.get(i) else { return Vec2::ZERO };
        let clear = thick(s) * 1.5;
        let path: Vec<Place> = if k == 0 { s.path.clone() } else { s.path.iter().rev().copied().collect() };
        let a = path.iter().position(|q| far(q, from) > clear).unwrap_or(0);
        let b = (a + (clear as usize * 2).max(12)).min(path.len() - 1);
        let (Some(a), Some(b)) = (path.get(a), path.get(b)) else { return Vec2::ZERO };
        let on = Vec2::new((b.0 - a.0) as f32, (b.1 - a.1) as f32);
        on.normalized_or((Vec2::new(b.0 as f32, b.1 as f32) - from).normalized_or(Vec2::ZERO))
    };
    // which end each end goes on to
    let mut goes: std::collections::HashMap<End, End> = std::collections::HashMap::new();
    let mut only_two: Vec<bool> = vec![false; middles.len()];
    for (n, list) in ends.iter().enumerate() {
        if let [a, b] = list.as_slice() {
            goes.extend([(*a, *b), (*b, *a)]);
            if let Some(two) = only_two.get_mut(n) {
                *two = true;
            }
            continue;
        }
        let ways: Vec<(End, Vec2)> = list.iter().map(|e| (*e, way(e.0, e.1, middle(n)))).collect();
        let mut pairs: Vec<(f32, End, End)> = Vec::new();
        for (i, a) in ways.iter().enumerate() {
            pairs.extend(ways.iter().skip(i + 1).map(|b| (-a.1.dot(b.1), a.0, b.0)));
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (straight, a, b) in pairs {
            if straight > 0.55 && !goes.contains_key(&a) && !goes.contains_key(&b) {
                goes.extend([(a, b), (b, a)]);
            }
        }
    }
    // each line from an end of its own on through those that go on from it; then those that close
    let mut used = vec![false; found.len()];
    let mut out: Vec<Vec<Place>> = Vec::new();
    let begins = |goes: &std::collections::HashMap<End, End>, i: usize| (0..2).find(|k| !goes.contains_key(&(i, *k)));
    let order: Vec<End> = (0..found.len())
        .filter_map(|i| begins(&goes, i).map(|k| (i, k)))
        .chain((0..found.len()).map(|i| (i, 0)))
        .collect();
    for (mut i, mut k) in order {
        if used.get(i) != Some(&false) {
            continue;
        }
        let mut line: Vec<Place> = Vec::new();
        let start = (i, k);
        while let Some(s) = found.get(i) {
            if let Some(u) = used.get_mut(i) {
                *u = true;
            }
            let mut path = s.path.clone();
            if k == 1 {
                path.reverse();
            }
            let node = |k: usize| s.ends.and_then(|e| e.get(k).copied()).map(|n| first(&same, n));
            // a line across others goes straight on there, not to where they pull its middle
            let clear = thick(s) * 1.6;
            for end in [k, 1 - k] {
                let Some(n) = node(end) else { continue };
                let crosses = goes.contains_key(&(i, end)) && only_two.get(n) == Some(&false);
                if crosses {
                    if end == k {
                        let from = path.iter().position(|q| far(q, middle(n)) > clear).unwrap_or(path.len() / 2);
                        path.drain(..from);
                    } else {
                        let to = path.iter().rposition(|q| far(q, middle(n)) > clear).unwrap_or(path.len() / 2);
                        path.truncate(to + 1);
                    }
                }
            }
            line.extend(path);
            match goes.get(&(i, 1 - k)).copied() {
                Some((next, end)) if (next, end) == start => {
                    // round to where it began
                    line.extend(line.first().copied());
                    break;
                }
                Some((next, end)) if used.get(next) == Some(&false) => (i, k) = (next, end),
                _ => break,
            }
        }
        out.push(line);
    }
    out.sort_by_key(|path| std::cmp::Reverse(path.len()));
    out.truncate(MOST);
    out.iter().filter(|path| path.len() > 1).map(|path| traced(path, rgba, w, &deep)).collect()
}

fn traced(path: &[(i32, i32)], rgba: &[[u8; 4]], w: i32, deep: &dyn Fn(i32, i32) -> f32) -> Traced {
    let last = path.len() - 1;
    let mean = |i: usize, r: usize| {
        let r = r.min(i).min(last - i);
        let of = path.get(i - r..=i + r).unwrap_or_default();
        let sum = of.iter().fold((0.0, 0.0, 0.0), |s, (x, y)| (s.0 + *x as f32, s.1 + *y as f32, s.2 + deep(*x, *y)));
        let n = of.len().max(1) as f32;
        (Vec2::new(sum.0 / n + 0.5, sum.1 / n + 0.5), sum.2 / n)
    };
    let mut points: Vec<(Vec2, f32)> = (0..path.len()).map(|i| mean(i, 3)).collect();
    // thinning stops short of a line's ends by about how thick it is there
    let whole = path.first() == path.last();
    if !whole && points.len() > 6 {
        for end in [false, true] {
            if end {
                points.reverse();
            }
            if let (Some(&(a, _)), Some(&(b, r))) = (points.first(), points.get(5)) {
                let way = (a - b).normalized_or(Vec2::ZERO);
                let bare = |p: Vec2| {
                    let at = (p.y as i32 * w + p.x as i32) as usize;
                    p.x < 0.0 || p.y < 0.0 || p.x >= w as f32 || rgba.get(at).is_none_or(|px| px[3] < PAINTED)
                };
                let room = (0..(r * 2.0) as usize).find(|k| bare(a + way * *k as f32)).unwrap_or(0) as f32;
                // (its round end goes past where it is laid to by half its width)
                let more = room - r;
                if more > 0.5 {
                    points.insert(0, (a + way * more, r));
                }
            }
            if end {
                points.reverse();
            }
        }
    }
    let mut colour = [0.0f32; 4];
    for (x, y) in path {
        if let Some(px) = rgba.get((y * w + x) as usize) {
            colour.iter_mut().zip(px).for_each(|(c, v)| *c += f32::from(*v));
        }
    }
    let [r, g, b, a] = colour;
    Traced { points, colour: [r, g, b].map(|c| (c / a.max(1.0)).clamp(0.0, 1.0)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn painted(w: usize, h: usize, on: impl Fn(f32, f32) -> bool) -> Vec<[u8; 4]> {
        let at = |i: usize| ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        (0..w * h).map(|i| if on(at(i).0, at(i).1) { [200, 40, 0, 255] } else { [0; 4] }).collect()
    }

    #[test]
    fn a_painted_line_is_one_line_down_its_middle_as_wide_as_it_is() {
        let px = painted(200, 100, |x, y| {
            let t = (x - 20.0) / 160.0;
            (0.0..=1.0).contains(&t) && (y - 50.0 - 15.0 * (t * 6.0).sin()).abs() < 6.0
        });
        let found = lines(&px, 200);
        assert_eq!(found.len(), 1, "{}", found.len());
        let line = &found[0];
        assert!(line.points.len() > 120);
        for (p, r) in line.points.iter().skip(12).rev().skip(12) {
            let t = (p.x - 20.0) / 160.0;
            assert!((p.y - 50.0 - 15.0 * (t * 6.0).sin()).abs() < 1.6, "{p:?}");
            assert!((4.0..7.0).contains(r), "{r}");
        }
        assert!((line.colour[0] - 200.0 / 255.0).abs() < 0.01 && line.colour[2] < 0.01);
    }

    #[test]
    fn a_line_with_a_corner_crossed_aslant_and_one_ending_on_it_are_three() {
        let near = |x: f32, y: f32, a: (f32, f32), b: (f32, f32)| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            (x - a.0 - dx * t).hypot(y - a.1 - dy * t) < 6.0
        };
        let px = painted(400, 400, |x, y| {
            near(x, y, (50.0, 50.0), (290.0, 230.0))
                || near(x, y, (290.0, 230.0), (170.0, 380.0))
                || near(x, y, (50.0, 380.0), (360.0, 70.0))
                || near(x, y, (110.0, 95.0), (60.0, 200.0))
        });
        let mut found = lines(&px, 400);
        assert_eq!(found.len(), 3, "{:?}", found.iter().map(|l| (l.points[0].0, l.points.len())).collect::<Vec<_>>());
        found.sort_by_key(|l| l.points.len());
        let long = |l: &Traced| l.points.windows(2).map(|w| w[0].0.distance(w[1].0)).sum::<f32>();
        assert!((long(&found[0]) - 116.0).abs() < 20.0, "{}", long(&found[0]));
        let mut others = [long(&found[1]), long(&found[2])];
        others.sort_by(f32::total_cmp);
        assert!((others[0] - 438.0).abs() < 40.0 && (others[1] - 492.0).abs() < 40.0, "{others:?}");
    }

    #[test]
    fn a_line_goes_on_over_one_it_crosses_close_by_its_corner() {
        let near = |x: f32, y: f32, a: (f32, f32), b: (f32, f32), r: f32| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            // (its edge as rough as stamps laid apart leave it)
            let rough = 1.0 + 0.09 * (t * dx.hypot(dy) * 1.3).sin();
            (x - a.0 - dx * t).hypot(y - a.1 - dy * t) < r * rough
        };
        for (r, size) in [(3.0, 1.0), (6.0, 1.0), (7.0, 1.0), (6.0, 1.5), (2.0, 0.7)] {
            let px = painted(500, 500, |x, y| {
                let (x, y) = (x / size, y / size);
                near(x, y, (10.0, 10.0), (246.0, 187.0), r / size)
                    || near(x, y, (246.0, 187.0), (132.0, 300.0), r / size)
                    || near(x, y, (10.0, 330.0), (326.0, 44.0), r / size)
                    || near(x, y, (110.0, 85.0), (50.0, 182.0), r / size)
            });
            let found = lines(&px, 500);
            let ends: Vec<_> = found.iter().map(|l| (l.points.first(), l.points.last(), l.points.len())).collect();
            assert_eq!(found.len(), 3, "{r} {size}: {ends:?}");
        }
    }

    #[test]
    fn two_lines_that_cross_are_two_and_a_ring_is_one() {
        let px = painted(200, 200, |x, y| {
            (y - 100.0).abs() < 4.0 && (20.0..180.0).contains(&x)
                || (x - 100.0).abs() < 4.0 && (20.0..180.0).contains(&y)
        });
        let found = lines(&px, 200);
        assert_eq!(found.len(), 2, "{:?}", found.iter().map(|l| l.points.len()).collect::<Vec<_>>());
        assert!(found.iter().all(|l| l.points.len() > 140));
        let ring = painted(200, 200, |x, y| ((x - 100.0).hypot(y - 100.0) - 60.0).abs() < 4.0);
        let found = lines(&ring, 200);
        assert_eq!(found.len(), 1);
        assert!(found[0].points.len() > 250 && lines(&[[0; 4]; 100], 10).is_empty());
    }
}
