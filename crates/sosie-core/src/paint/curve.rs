use std::ops::Deref;
use tiny_skia::{Path, PathBuilder, PathSegment, Rect, Transform};

pub(super) type Point = (f32, f32);
type Fixed = [i64; 2];
pub(super) type Sides = [f32; 4];

const ONE: i64 = 1 << 16;
const MAX_SHIFT: u32 = 6;

fn dot8(p: Point) -> Fixed {
    [p.0, p.1].map(|v| (v * 256.0).floor() as i64)
}

pub(super) fn snap(y: i64) -> i64 {
    (y + (ONE >> 3)) >> 14 << 14
}

pub(super) fn dot6(v: i64) -> i64 {
    v >> 10
}

pub(super) fn shift(dx: i64, dy: i64) -> u32 {
    let (dx, dy) = (dx.abs(), dy.abs());
    let distance = dx.max(dy) + dx.min(dy) / 2;
    (u64::BITS - (((distance + 16) >> 5) as u64).leading_zeros()) >> 1
}

fn slope(from: Fixed, to: Fixed) -> Option<i64> {
    let dy = dot6(to[1] - from[1]);
    (dy != 0).then(|| (dot6(to[0] - from[0]) << 16) / dy)
}

fn row(y: f32) -> f32 {
    (y * 4.0 + 0.5).floor() / 4.0
}

pub(super) fn flatten(figure: &Figure) -> Option<Path> {
    let carry = !figure.convex;
    let mut out = PathBuilder::new();
    let mut last = (0.0, 0.0);
    for segment in figure.segments() {
        let at = |p: tiny_skia::Point| (p.x, p.y);
        match segment {
            PathSegment::MoveTo(p) => {
                out.move_to(p.x, row(p.y));
                last = at(p);
            }
            PathSegment::LineTo(p) => {
                out.line_to(p.x, row(p.y));
                last = at(p);
            }
            PathSegment::QuadTo(c, p) => {
                for part in chop_quad([last, at(c), at(p)]) {
                    lines(&mut out, part, |p| quad_steps(p, carry));
                }
                last = at(p);
            }
            PathSegment::CubicTo(a, b, p) => {
                for part in chop_cubic([last, at(a), at(b), at(p)]) {
                    lines(&mut out, part, |p| cubic_steps(p, carry));
                }
                last = at(p);
            }
            PathSegment::Close => out.close(),
        }
    }
    out.finish()
}

pub(super) enum Part {
    Line([Point; 2]),
    Quad([Point; 3]),
    Cubic([Point; 4]),
}

impl From<[Point; 2]> for Part {
    fn from(p: [Point; 2]) -> Part {
        Part::Line(p)
    }
}

impl From<[Point; 3]> for Part {
    fn from(p: [Point; 3]) -> Part {
        Part::Quad(p)
    }
}

impl From<[Point; 4]> for Part {
    fn from(p: [Point; 4]) -> Part {
        Part::Cubic(p)
    }
}

pub(super) fn parts(path: &Figure, sides: Sides, cull: bool, mut emit: impl FnMut(Part)) {
    let b = path.bounds();
    let [left, top, right, bottom] = sides;
    let whole = b.left() >= left && b.top() >= top && b.right() <= right && b.bottom() <= bottom;
    let (mut first, mut last) = ((0.0, 0.0), (0.0, 0.0));
    let mut each = |part: Part| {
        if whole {
            emit(part);
        } else {
            pieces(part, sides, cull, &mut emit);
        }
    };
    for segment in path.segments().chain([PathSegment::Close]) {
        let at = |p: tiny_skia::Point| (p.x, p.y);
        match segment {
            PathSegment::MoveTo(p) => {
                each(Part::Line([last, first]));
                (first, last) = (at(p), at(p));
            }
            PathSegment::LineTo(p) => {
                each(Part::Line([last, at(p)]));
                last = at(p);
            }
            PathSegment::QuadTo(c, p) => {
                for part in chop_quad([last, at(c), at(p)]) {
                    each(Part::Quad(part));
                }
                last = at(p);
            }
            PathSegment::CubicTo(a, b, p) => {
                for part in chop_cubic([last, at(a), at(b), at(p)]) {
                    each(Part::Cubic(part));
                }
                last = at(p);
            }
            PathSegment::Close => {
                each(Part::Line([last, first]));
                last = first;
            }
        }
    }
}

fn pieces(part: Part, sides: Sides, cull: bool, emit: &mut impl FnMut(Part)) {
    match part {
        Part::Line(p) => trim(p, sides, cull, emit),
        Part::Quad(p) => {
            for part in chop_quad(p.map(turned)) {
                trim(part.map(turned), sides, cull, emit);
            }
        }
        Part::Cubic(p) => {
            for part in chop_cubic(p.map(turned)) {
                trim(part.map(turned), sides, cull, emit);
            }
        }
    }
}

fn headed<const N: usize>(mut p: [Point; N], back: bool) -> Part
where
    Part: From<[Point; N]>,
{
    if back {
        p.reverse();
    }
    p.into()
}

fn trim<const N: usize>(
    mut part: [Point; N],
    [left, top, right, bottom]: Sides,
    cull: bool,
    emit: &mut impl FnMut(Part),
) where
    Part: From<[Point; N]>,
{
    let up = part[0].1 > part[N - 1].1;
    if up {
        part.reverse();
    }
    if part[N - 1].1 <= top || part[0].1 >= bottom {
        return;
    }
    if part[0].1 < top {
        part = split(part, reach(part.map(|p| p.1), top)).1;
        part[0].1 = top;
        part[1].1 = part[1].1.max(top);
    }
    if part[N - 1].1 > bottom {
        part = split(part, reach(part.map(|p| p.1), bottom)).0;
        part[N - 1].1 = bottom;
        part[N - 2].1 = part[N - 2].1.min(bottom);
    }
    let back = part[0].0 > part[N - 1].0;
    if back {
        part.reverse();
    }
    let turn = up != back;
    let side = |x: f32, p: &[Point; N]| headed::<2>([(x, p[0].1), (x, p[N - 1].1)], turn);
    if part[N - 1].0 <= left {
        emit(side(left, &part));
        return;
    }
    if part[0].0 >= right {
        if !cull {
            emit(side(right, &part));
        }
        return;
    }
    if part[0].0 < left {
        let (before, mut inside) = split(part, reach(part.map(|p| p.0), left));
        inside[0].0 = left;
        inside[1].0 = inside[1].0.max(left);
        emit(side(left, &before));
        part = inside;
    }
    if part[N - 1].0 > right {
        let (mut inside, after) = split(part, reach(part.map(|p| p.0), right));
        inside[N - 1].0 = right;
        inside[N - 2].0 = inside[N - 2].0.min(right);
        if !cull {
            emit(side(right, &after));
        }
        part = inside;
    }
    emit(headed(part, turn));
}

pub(super) fn turned((x, y): Point) -> Point {
    (y, x)
}

pub(super) fn split<const N: usize>(p: [Point; N], t: f32) -> ([Point; N], [Point; N]) {
    let (mut start, mut end, mut row) = (p, p, p);
    for k in 0..N {
        start[k] = row[0];
        end[N - 1 - k] = row[N - 1 - k];
        for i in 0..N - 1 - k {
            row[i] = mix(row[i], row[i + 1], t);
        }
    }
    (start, end)
}

fn reach<const N: usize>(p: [f32; N], to: f32) -> f32 {
    let p = p.map(f64::from);
    let up = p[N - 1] > p[0];
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let t = (low + high) / 2.0;
        let mut row = p;
        for k in 1..N {
            for i in 0..N - k {
                row[i] += (row[i + 1] - row[i]) * t;
            }
        }
        if (row[0] < f64::from(to)) == up {
            low = t;
        } else {
            high = t;
        }
    }
    low as f32
}

fn lines<const N: usize>(
    out: &mut PathBuilder,
    mut part: [Point; N],
    steps: impl Fn([Point; N]) -> Vec<Fixed>,
) {
    let up = part[0].1 > part[N - 1].1;
    if up {
        part.reverse();
    }
    let mut points = steps(part);
    if up {
        points.reverse();
    }
    for [x, y] in points {
        out.line_to(x as f32 / ONE as f32, y as f32 / ONE as f32);
    }
}

pub(super) struct Figure {
    path: Path,
    convex: bool,
    points: usize,
    bounds: Rect,
}

impl Figure {
    pub fn new(path: Path, convex: bool) -> Figure {
        Figure {
            points: path.points().len(),
            bounds: path.bounds(),
            path,
            convex,
        }
    }

    pub fn curved(path: Path, convex: bool, points: &[tiny_skia::Point]) -> Option<Figure> {
        Some(Figure {
            path,
            convex,
            points: points.len(),
            bounds: Rect::from_points(points)?,
        })
    }

    pub fn is_convex(&self) -> bool {
        self.convex
    }

    pub fn corners(&self) -> Option<Vec<[f64; 2]>> {
        let curved = |s| matches!(s, PathSegment::QuadTo(..) | PathSegment::CubicTo(..));
        let straight = self.convex && !self.path.segments().any(curved);
        straight.then(|| {
            let points = self.path.points().iter();
            points.map(|p| [p.x.into(), p.y.into()]).collect()
        })
    }

    pub fn is_dense(&self, rows: i64) -> bool {
        self.points as i64 > rows * 2
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn transform(self, to: Transform) -> Option<Figure> {
        self.path.transform(to).map(Figure::from)
    }

    pub fn moved(self, x: f32, y: f32) -> Option<Figure> {
        let to = Transform::from_translate(x, y);
        let (points, bounds) = (self.points, self.bounds.transform(to)?);
        let moved = self.transform(to)?;
        Some(Figure {
            points,
            bounds,
            ..moved
        })
    }
}

impl From<Path> for Figure {
    fn from(path: Path) -> Figure {
        let mut later = path.segments().skip(1);
        let convex = !later.any(|s| matches!(s, PathSegment::MoveTo(_))) && convex(path.points());
        Figure::new(path, convex)
    }
}

impl Deref for Figure {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

pub(super) fn polygon(corners: &[[f64; 2]]) -> Option<Figure> {
    let mut path = PathBuilder::new();
    let mut points = corners.iter().map(|p| p.map(|v| v as f32));
    let [x, y] = points.next()?;
    path.move_to(x, y);
    points.for_each(|[x, y]| path.line_to(x, y));
    path.close();
    path.finish().map(Figure::from)
}

pub(super) fn cut(mut all: Vec<[f64; 2]>, by: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let cross = |[a, b]: [[f64; 2]; 2], p: [f64; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    let next = by.iter().cycle().skip(1);
    let sides = || by.iter().zip(next.clone()).map(|(&a, &b)| [a, b]);
    let area: f64 = sides().map(|[a, b]| cross([by[0], a], b)).sum();
    let mut kept = Vec::new();
    for side in sides() {
        let inside = |p| cross(side, p) * area.signum();
        let Some(mut p) = all.last().copied() else {
            break;
        };
        let mut from = inside(p);
        for &q in &all {
            let to = inside(q);
            if from * to < 0.0 {
                let share = from / (from - to);
                kept.push([0, 1].map(|i| p[i] + (q[i] - p[i]) * share));
            }
            if to >= 0.0 {
                kept.push(q);
            }
            (p, from) = (q, to);
        }
        std::mem::swap(&mut all, &mut kept);
        kept.clear();
    }
    all
}

pub(super) fn convex(points: &[tiny_skia::Point]) -> bool {
    let next = points.iter().cycle().skip(1);
    let sides = points.iter().zip(next).map(|(a, b)| *b - *a);
    let sides: Vec<_> = sides.filter(|side| !side.is_zero()).collect();
    let flips = |axis: fn(&tiny_skia::Point) -> f32| {
        let pairs = sides.windows(2);
        pairs
            .filter(|p| (axis(&p[0]) < 0.0) != (axis(&p[1]) < 0.0))
            .count()
    };
    if points.len() > 3 && (flips(|side| side.x) > 2 || flips(|side| side.y) > 2) {
        return false;
    }
    let Some(mut last) = sides.first() else {
        return true;
    };
    let (mut right, mut turns) = (None, 0);
    for side in sides.iter().cycle().skip(1).take(sides.len()) {
        let cross = last.x * side.y - last.y * side.x;
        if cross == 0.0 {
            if last.x * side.x + last.y * side.y >= 0.0 {
                continue;
            }
            turns += 1;
        } else if !cross.is_finite() || *right.get_or_insert(cross > 0.0) != (cross > 0.0) {
            return false;
        }
        if turns > 2 {
            return false;
        }
        last = side;
    }
    true
}

fn quad_steps(p: [Point; 3], carry: bool) -> Vec<Fixed> {
    let [a, b, c] = p.map(dot8);
    let bend = [0, 1].map(|k| (2 * b[k] - a[k] - c[k]) >> 2);
    let shift = shift(bend[0], bend[1]).clamp(1, MAX_SHIFT);
    let second = [0, 1].map(|k| (a[k] - 2 * b[k] + c[k]) << 9);
    let mut d = [0, 1].map(|k| (((b[k] - a[k]) << 10) + (second[k] >> shift)) >> 2);
    let dd = second.map(|v| (v >> (shift - 1)) >> 2);
    let last = [c[0] << 8, snap(c[1] << 8)];
    let mut at = [a[0] << 8, snap(a[1] << 8)];
    let mut end = at;
    let mut out = vec![end];
    for left in (0..1 << shift).rev() {
        let mut next = last;
        let snapped = if left == 0 {
            last
        } else {
            let step = d.map(|v| v >> (shift - 1));
            next = [at[0] + step[0], at[1] + step[1]];
            let steep = step[1].abs() >= 2 * ONE && d[1].abs() << 6 > d[0].abs();
            d = [d[0] + dd[0], d[1] + dd[1]];
            if steep {
                let y = last[1].min((next[1] + ONE / 2) >> 16 << 16);
                let along = slope(end, next).map_or(0, |s| (s * (next[1] - y)) >> 16);
                [next[0] - along, y]
            } else {
                [next[0], last[1].min(snap(next[1]))]
            }
        };
        if let Some(s) = slope(end, snapped) {
            end = if carry {
                [end[0] + ((s * (snapped[1] - end[1])) >> 16), snapped[1]]
            } else {
                snapped
            };
            out.push(end);
        }
        at = next;
    }
    out.push(last);
    out
}

pub(super) fn from_line(a: i64, b: i64, c: i64, d: i64) -> i64 {
    let one = ((a * 8 - b * 15 + 6 * c + d) * 19) >> 9;
    let two = ((a + 6 * b - c * 15 + d * 8) * 19) >> 9;
    one.abs().max(two.abs())
}

fn cubic_steps(p: [Point; 4], carry: bool) -> Vec<Fixed> {
    let [a, b, c, e] = p.map(dot8);
    let bend = [0, 1].map(|k| from_line(a[k], b[k], c[k], e[k]));
    let shift = (shift(bend[0], bend[1]) + 1).min(MAX_SHIFT);
    let (up, down) = if shift < 4 {
        (10 - shift, 0)
    } else {
        (6, shift - 4)
    };
    let first = [0, 1].map(|k| (3 * (b[k] - a[k])) << up);
    let second = [0, 1].map(|k| (3 * (a[k] - 2 * b[k] + c[k])) << up);
    let third = [0, 1].map(|k| (e[k] + 3 * (b[k] - c[k]) - a[k]) << up);
    let mut d = [0, 1].map(|k| (first[k] + (second[k] >> shift) + (third[k] >> (2 * shift))) >> 2);
    let mut dd = [0, 1].map(|k| (2 * second[k] + ((3 * third[k]) >> (shift - 1))) >> 2);
    let ddd = third.map(|v| ((3 * v) >> (shift - 1)) >> 2);
    let last = [e[0] << 8, snap(e[1] << 8)];
    let mut at = [a[0] << 8, snap(a[1] << 8)];
    let mut row = at[1];
    let mut out = vec![at];
    for left in (0..1 << shift).rev() {
        let mut next = last;
        if left > 0 {
            next = [0, 1].map(|k| at[k] + (d[k] >> down));
            d = [0, 1].map(|k| d[k] + (dd[k] >> shift));
            dd = [0, 1].map(|k| dd[k] + ddd[k]);
        }
        next[1] = next[1].max(at[1]);
        let y = snap(next[1]);
        let line = [next[0], y.min(last[1])];
        if let Some(s) = slope([at[0], row], line).filter(|_| carry) {
            next[0] = at[0] + ((s * (line[1] - row)) >> 16);
        }
        row = line[1];
        out.push([next[0], row]);
        if y > last[1] {
            break;
        }
        at = next;
    }
    out.push(last);
    out
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn chop_quad(p: [Point; 3]) -> Vec<[Point; 3]> {
    let [a, mut b, c] = p;
    let (ab, bc) = (a.1 - b.1, b.1 - c.1);
    let turns = if ab < 0.0 { bc > 0.0 } else { bc < 0.0 } && ab != 0.0 && bc != 0.0;
    if !turns {
        return vec![p];
    }
    let t = ab / (ab - bc);
    if !(t > 0.0 && t < 1.0) {
        b.1 = if ab.abs() < bc.abs() { a.1 } else { c.1 };
        return vec![[a, b, c]];
    }
    let (left, right) = (mix(a, b, t), mix(b, c, t));
    let top = mix(left, right, t);
    vec![[a, (left.0, top.1), top], [top, (right.0, top.1), c]]
}

fn chop_cubic(p: [Point; 4]) -> Vec<[Point; 4]> {
    let [a, b, c, d] = p.map(|p| f64::from(p.1));
    let (qa, qb, qc) = (d - a + 3.0 * (b - c), 2.0 * (a - 2.0 * b + c), b - a);
    let mut turns: Vec<f64> = if qa == 0.0 {
        vec![-qc / qb]
    } else {
        let root = (qb * qb - 4.0 * qa * qc).sqrt();
        let q = -0.5 * (qb + root.copysign(qb));
        vec![q / qa, qc / q]
    };
    turns.retain(|t| *t > 0.0 && *t < 1.0);
    turns.sort_by(f64::total_cmp);
    turns.dedup();
    let mut out = Vec::with_capacity(3);
    let (mut rest, mut from) = (p, 0.0);
    for t in turns {
        let at = ((t - from) / (1.0 - from)) as f32;
        let [a, b, c, d] = rest;
        let (ab, bc, cd) = (mix(a, b, at), mix(b, c, at), mix(c, d, at));
        let (left, right) = (mix(ab, bc, at), mix(bc, cd, at));
        let top = mix(left, right, at);
        out.push([a, ab, (left.0, top.1), top]);
        rest = [top, (right.0, top.1), cd, d];
        from = t;
    }
    out.push(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_across_the_sides_of_a_box_has_all_its_points_in_the_box() {
        let bow = [(20.0, 30.0), (110.0, 40.0), (20.0, 50.0)];
        let wave = [(20.0, 30.0), (110.0, 40.0), (-50.0, 44.0), (20.0, 50.0)];
        let corner = [(95.0, 35.0), (40.0, 90.0), (30.0, 20.0)];
        let ways: [fn(Point) -> Point; 4] = [
            |p| p,
            |(x, y)| (80.0 - x, y),
            |(x, y)| (y, x),
            |(x, y)| (y, 80.0 - x),
        ];
        for way in ways {
            let ([a, b, c], [d, e, f, g]) = (bow.map(way), wave.map(way));
            let mut path = PathBuilder::new();
            path.move_to(a.0, a.1);
            path.quad_to(b.0, b.1, c.0, c.1);
            let [h, i, j] = corner.map(way);
            path.move_to(h.0, h.1);
            path.line_to(i.0, i.1);
            path.line_to(j.0, j.1);
            path.move_to(d.0, d.1);
            path.cubic_to(e.0, e.1, f.0, f.1, g.0, g.1);
            let path = Figure::from(path.finish().unwrap());
            for convex in [false, true] {
                parts(&path, [10.0, 10.0, 60.0, 60.0], !convex, |part| {
                    let points = match part {
                        Part::Line(p) => p.to_vec(),
                        Part::Quad(p) => p.to_vec(),
                        Part::Cubic(p) => p.to_vec(),
                    };
                    let mut sides = points.iter().flat_map(|p| [p.0, p.1]);
                    assert!(sides.all(|v| (10.0..=60.0).contains(&v)), "{points:?}");
                });
            }
        }
    }
}
