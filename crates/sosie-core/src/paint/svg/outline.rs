use crate::paint::curve::{convex, Figure};
use crate::paint::glyph::upright_sides;
use crate::paint::shapes::Conic;
use tiny_skia::{Path, PathBuilder, PathSegment, Point, Rect, Transform};

pub(super) const NEAR: f32 = 1.0 / 4096.0;

#[derive(Clone, Copy)]
pub(super) enum Piece {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Conic(Point, Point, f32),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Move,
    Line,
    Quad,
    Conic,
    Cubic,
    Close,
}

#[derive(Clone, Default)]
pub(super) struct Outline {
    kinds: Vec<Kind>,
    points: Vec<Point>,
    weights: Vec<f32>,
    start: Point,
    round: bool,
}

impl From<&Path> for Outline {
    fn from(path: &Path) -> Outline {
        let mut out = Outline::default();
        for segment in path.segments() {
            out.add(match segment {
                PathSegment::MoveTo(p) => Piece::Move(p),
                PathSegment::LineTo(p) => Piece::Line(p),
                PathSegment::QuadTo(a, p) => Piece::Quad(a, p),
                PathSegment::CubicTo(a, b, p) => Piece::Cubic(a, b, p),
                PathSegment::Close => Piece::Close,
            });
        }
        out
    }
}

impl Outline {
    pub fn add(&mut self, piece: Piece) {
        let after = self.kinds.last();
        let shut = matches!(after, None | Some(Kind::Close));
        match piece {
            Piece::Move(p) => {
                self.start = p;
                if after == Some(&Kind::Move) {
                    self.set_last(p);
                    return;
                }
            }
            Piece::Close if shut => return,
            _ if shut => self.push(Kind::Move, &[self.start]),
            _ => {}
        }
        match piece {
            Piece::Move(p) => self.push(Kind::Move, &[p]),
            Piece::Line(p) => self.push(Kind::Line, &[p]),
            Piece::Quad(a, p) => self.push(Kind::Quad, &[a, p]),
            Piece::Conic(a, p, weight) => {
                self.push(Kind::Conic, &[a, p]);
                self.weights.push(weight);
            }
            Piece::Cubic(a, b, p) => self.push(Kind::Cubic, &[a, b, p]),
            Piece::Close => self.push(Kind::Close, &[]),
        }
    }

    fn push(&mut self, kind: Kind, points: &[Point]) {
        self.round = false;
        self.kinds.push(kind);
        self.points.extend_from_slice(points);
    }

    pub fn move_to(&mut self, p: Point) {
        self.add(Piece::Move(p));
    }

    pub fn line_to(&mut self, p: Point) {
        self.add(Piece::Line(p));
    }

    pub fn close(&mut self) {
        self.add(Piece::Close);
    }

    pub fn len(&self) -> usize {
        self.kinds.len()
    }

    pub fn mark(&self) -> usize {
        self.points.len()
    }

    pub fn since(&self, mark: usize) -> &[Point] {
        self.points.get(mark..).unwrap_or_default()
    }

    pub fn is_shut(&self) -> bool {
        matches!(self.kinds.last(), None | Some(Kind::Close))
    }

    pub fn pieces(&self) -> impl Iterator<Item = Piece> + '_ {
        let mut points = self.points.iter().copied();
        let mut weights = self.weights.iter().copied();
        self.kinds.iter().map_while(move |kind| {
            let mut next = || points.next();
            Some(match kind {
                Kind::Move => Piece::Move(next()?),
                Kind::Line => Piece::Line(next()?),
                Kind::Quad => Piece::Quad(next()?, next()?),
                Kind::Conic => Piece::Conic(next()?, next()?, weights.next()?),
                Kind::Cubic => Piece::Cubic(next()?, next()?, next()?),
                Kind::Close => Piece::Close,
            })
        })
    }

    pub fn first(&self) -> Option<Point> {
        self.points.first().copied()
    }

    pub fn last(&self) -> Option<Point> {
        match self.kinds.last()? {
            Kind::Close => Some(self.start),
            _ => self.points.last().copied(),
        }
    }

    pub fn set_last(&mut self, to: Point) {
        if !self.closed() {
            if let Some(last) = self.points.last_mut() {
                *last = to;
            }
        }
    }

    pub fn append(&mut self, other: &Outline) {
        for piece in other.pieces() {
            self.add(piece);
        }
    }

    pub fn back_along(&mut self, other: &Outline) {
        let mut points = other.points.iter().rev().copied().skip(1);
        let mut weights = other.weights.iter().rev().copied();
        for kind in other.kinds.iter().rev() {
            let mut next = || points.next().unwrap_or_default();
            self.add(match kind {
                Kind::Line => Piece::Line(next()),
                Kind::Quad => Piece::Quad(next(), next()),
                Kind::Conic => Piece::Conic(next(), next(), weights.next().unwrap_or(1.0)),
                Kind::Cubic => Piece::Cubic(next(), next(), next()),
                Kind::Move | Kind::Close => continue,
            });
        }
    }

    pub fn round(self) -> Option<Outline> {
        let out = self.drawn()?;
        Some(Outline { round: true, ..out })
    }

    pub fn drawn(self) -> Option<Outline> {
        (self.kinds.len() > 1 && self.bounds().is_some()).then_some(self)
    }

    pub fn still(&self, from: usize) -> bool {
        self.points[from..].windows(2).all(|p| p[0] == p[1])
    }

    pub fn dot(&self) -> bool {
        self.kinds == [Kind::Move, Kind::Line] && self.still(0)
    }

    pub fn is_round(&self) -> bool {
        self.round
    }

    pub fn is_segment(&self) -> bool {
        self.kinds == [Kind::Move, Kind::Line]
    }

    pub fn upright_rect(&self) -> Option<Rect> {
        let sides = self.kinds.strip_prefix(&[Kind::Move])?;
        let sides = sides.strip_suffix(&[Kind::Close]).unwrap_or(sides);
        if sides.iter().any(|kind| *kind != Kind::Line) {
            return None;
        }
        let [l, t, r, b] = upright_sides(&self.points, self.closed())?;
        Rect::from_ltrb(l, t, r, b)
    }

    pub fn bounds(&self) -> Option<Rect> {
        Rect::from_points(&self.points)
    }

    pub fn tight_box(&self) -> Option<Rect> {
        let mut out = PathBuilder::new();
        for (piece, curve) in self.steps() {
            if let Some(curve @ Curve::Conic(points, w)) = curve {
                for t in conic_ends(points, w) {
                    let at = curve.at(t).0;
                    out.line_to(at.x, at.y);
                }
                out.line_to(points[2].x, points[2].y);
            } else {
                push(&mut out, piece);
            }
        }
        let tight = out.finish().and_then(|p| p.compute_tight_bounds());
        tight.or_else(|| self.bounds())
    }

    pub fn steps(&self) -> impl Iterator<Item = (Piece, Option<Curve>)> + '_ {
        let (mut start, mut at) = (Point::zero(), Point::zero());
        self.pieces().map(move |piece| {
            let from = at;
            let curve = match piece {
                Piece::Move(p) => {
                    (start, at) = (p, p);
                    return (piece, None);
                }
                Piece::Line(p) => Curve::Line([from, p]),
                Piece::Quad(a, p) => Curve::Quad([from, a, p]),
                Piece::Conic(a, p, w) => Curve::Conic([from, a, p], w),
                Piece::Cubic(a, b, p) => Curve::Cubic([from, a, b, p]),
                Piece::Close => Curve::Line([from, start]),
            };
            at = curve.end();
            (piece, Some(curve))
        })
    }

    pub fn curves(&self) -> impl Iterator<Item = Curve> + '_ {
        self.steps().filter_map(|(_, curve)| curve)
    }

    pub fn contours(&self) -> impl Iterator<Item = Outline> + '_ {
        let mut pieces = self.pieces().peekable();
        std::iter::from_fn(move || {
            let mut out = Outline::default();
            out.add(pieces.next()?);
            while let Some(piece) = pieces.next_if(|piece| !matches!(piece, Piece::Move(_))) {
                out.add(piece);
            }
            Some(out)
        })
    }

    pub fn closed(&self) -> bool {
        self.kinds.last() == Some(&Kind::Close)
    }

    pub fn transform(mut self, to: Transform) -> Outline {
        to.map_points(&mut self.points);
        to.map_point(&mut self.start);
        self.round &= !to.has_skew();
        self
    }

    fn convex(&self, points: &[Point]) -> bool {
        let shape = self.kinds.strip_suffix(&[Kind::Move]);
        let (kinds, points) = match shape {
            Some(kinds) => (kinds, &points[..points.len() - 1]),
            None => (&self.kinds[..], points),
        };
        !kinds.iter().skip(1).any(|kind| *kind == Kind::Move) && convex(points)
    }

    pub fn is_convex(&self) -> bool {
        self.round || self.convex(&self.points)
    }

    pub fn is_clockwise(&self) -> bool {
        let next = self.points.iter().cycle().skip(1);
        let sides = self.points.iter().zip(next);
        let area: f64 = sides.map(|(a, b)| wedge(*a, *b)).sum();
        area > 0.0
    }

    pub fn filled(&self, to: Transform) -> Option<Figure> {
        self.placed(to, self.is_convex())
    }

    pub fn path(&self, to: Transform) -> Option<Figure> {
        self.placed(to, true)
    }

    fn placed(&self, to: Transform, convex: bool) -> Option<Figure> {
        let at = |mut p: Point| {
            to.map_point(&mut p);
            p
        };
        let mut out = PathBuilder::with_capacity(self.kinds.len(), self.points.len());
        for (piece, curve) in self.steps() {
            if let Some(Curve::Conic(points, weight)) = curve {
                let points = points.map(at).map(|p| (p.x, p.y));
                Conic { points, weight }.fill(&mut out);
            } else {
                push(&mut out, piece.map(at));
            }
        }
        let mut points = self.points.clone();
        to.map_points(&mut points);
        let kept = self.round && !to.has_skew();
        let convex = convex && (kept || self.convex(&points));
        Figure::curved(out.finish()?, convex, &points)
    }
}

impl Piece {
    fn map(self, at: impl Fn(Point) -> Point) -> Piece {
        match self {
            Piece::Move(p) => Piece::Move(at(p)),
            Piece::Line(p) => Piece::Line(at(p)),
            Piece::Quad(a, p) => Piece::Quad(at(a), at(p)),
            Piece::Conic(a, p, w) => Piece::Conic(at(a), at(p), w),
            Piece::Cubic(a, b, p) => Piece::Cubic(at(a), at(b), at(p)),
            Piece::Close => Piece::Close,
        }
    }
}

fn push(out: &mut PathBuilder, piece: Piece) {
    match piece {
        Piece::Move(p) => out.move_to(p.x, p.y),
        Piece::Line(p) => out.line_to(p.x, p.y),
        Piece::Quad(a, p) | Piece::Conic(a, p, _) => out.quad_to(a.x, a.y, p.x, p.y),
        Piece::Cubic(a, b, p) => out.cubic_to(a.x, a.y, b.x, b.y, p.x, p.y),
        Piece::Close => out.close(),
    }
}

pub(super) fn wedge(a: Point, b: Point) -> f64 {
    f64::from(a.x) * f64::from(b.y) - f64::from(a.y) * f64::from(b.x)
}

fn conic_ends([a, b, c]: [Point; 3], w: f32) -> impl Iterator<Item = f32> {
    let ends = |a: f32, b: f32, c: f32| {
        let (whole, first) = (c - a, w * (b - a));
        roots(w * whole - whole, whole - 2.0 * first, first)
    };
    ends(a.x, b.x, c.x).into_iter().chain(ends(a.y, b.y, c.y))
}

pub(super) fn roots(a: f32, b: f32, c: f32) -> Vec<f32> {
    let share = |of: f32, whole: f32| {
        let (of, whole) = if of < 0.0 { (-of, -whole) } else { (of, whole) };
        let t = of / whole;
        (whole != 0.0 && of != 0.0 && of < whole && t > 0.0).then_some(t)
    };
    if a == 0.0 {
        return share(-c, b).into_iter().collect();
    }
    let square = f64::from(b) * f64::from(b) - 4.0 * f64::from(a) * f64::from(c);
    let root = square.sqrt() as f32;
    if !root.is_finite() {
        return Vec::new();
    }
    let q = if b < 0.0 { -(b - root) } else { -(b + root) } / 2.0;
    let mut found: Vec<f32> = share(q, a).into_iter().chain(share(c, q)).collect();
    found.sort_by(f32::total_cmp);
    found.dedup();
    found
}

#[derive(Clone, Copy)]
pub(super) enum Curve {
    Line([Point; 2]),
    Quad([Point; 3]),
    Conic([Point; 3], f32),
    Cubic([Point; 4]),
}

pub(super) fn between(a: Point, b: Point, t: f32) -> Point {
    Point::from_xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

pub(super) fn times(p: Point, k: f32) -> Point {
    Point::from_xy(p.x * k, p.y * k)
}

fn down(p: Point, w: f32) -> Point {
    Point::from_xy(p.x / w, p.y / w)
}

fn square([a, b, c]: [Point; 3], t: f32) -> Point {
    times(times(a, t) + b, t) + c
}

struct Ratio {
    over: [Point; 3],
    under: [f32; 3],
}

impl Ratio {
    fn new([a, b, c]: [Point; 3], w: f32) -> Ratio {
        let b = times(b, w);
        let under = 2.0 * (w - 1.0);
        Ratio {
            over: [c - (b + b) + a, times(b - a, 2.0), a],
            under: [-under, under, 1.0],
        }
    }

    fn at(&self, t: f32) -> (Point, f32) {
        let [a, b, c] = self.under;
        (square(self.over, t), (a * t + b) * t + c)
    }
}

impl Curve {
    pub fn start(&self) -> Point {
        match *self {
            Curve::Line([a, _]) => a,
            Curve::Quad([a, ..]) | Curve::Conic([a, ..], _) => a,
            Curve::Cubic([a, ..]) => a,
        }
    }

    pub fn end(&self) -> Point {
        match *self {
            Curve::Line([_, b]) => b,
            Curve::Quad([.., c]) | Curve::Conic([.., c], _) => c,
            Curve::Cubic([.., d]) => d,
        }
    }

    pub fn at(&self, t: f32) -> (Point, Point) {
        let flat = |a: Point, b: Point, c: Point| (t == 0.0 && a == b) || (t == 1.0 && b == c);
        match *self {
            Curve::Line([a, b]) => (between(a, b, t), b - a),
            Curve::Quad([a, b, c]) => {
                let first = b - a;
                let at = square([c - (b + b) + a, first + first, a], t);
                let along = times(c - b - first, t) + first;
                (at, if flat(a, b, c) { c - a } else { along + along })
            }
            Curve::Conic([a, b, c], w) => {
                let (over, under) = Ratio::new([a, b, c], w).at(t);
                let (whole, first) = (c - a, times(b - a, w));
                let along = [times(whole, w) - whole, whole - first - first, first];
                let along = if flat(a, b, c) {
                    whole
                } else {
                    square(along, t)
                };
                (down(over, under), along)
            }
            Curve::Cubic([a, b, c, d]) => {
                let third = d + times(b - c, 3.0) - a;
                let second = c - (b + b) + a;
                let at = times(square([third, times(second, 3.0), times(b - a, 3.0)], t), t) + a;
                let along = if t == 0.0 && a == b {
                    c - a
                } else if t == 1.0 && c == d {
                    d - b
                } else {
                    return (at, square([third, second + second, b - a], t));
                };
                (at, if along.is_zero() { d - a } else { along })
            }
        }
    }

    pub fn turned(self) -> Curve {
        match self {
            Curve::Line([a, b]) => Curve::Line([b, a]),
            Curve::Quad([a, b, c]) => Curve::Quad([c, b, a]),
            Curve::Conic([a, b, c], w) => Curve::Conic([c, b, a], w),
            Curve::Cubic([a, b, c, d]) => Curve::Cubic([d, c, b, a]),
        }
    }

    pub fn knot(&self) -> Option<f32> {
        let t = match *self {
            Curve::Line(_) => None,
            Curve::Quad([a, b, c]) | Curve::Conic([a, b, c], _) => {
                let (first, bend) = (b - a, a - b - b + c);
                let sharp = first.dot(c - b) < 0.0;
                sharp.then(|| -first.dot(bend) / bend.dot(bend))
            }
            Curve::Cubic([a, b, c, d]) => {
                let inside = |a: f32, b: f32, c: f32| (a - b) * (c - b) <= 0.0;
                let within = |p: Point| inside(a.x, p.x, d.x) && inside(a.y, p.y, d.y);
                let (first, bend) = (b - a, c - b - (b - a));
                let whole = d - a + times(b - c, 3.0);
                let (p, q, r) = (wedge(bend, whole), wedge(first, whole), wedge(first, bend));
                let (middle, gap) = (-q / (2.0 * p), (q * q - 4.0 * p * r) / (4.0 * p * p));
                let ends = |half: f64| [middle - half, middle + half];
                let holds = |t: &f64| (0.0..=1.0).contains(t);
                let t = if within(b) && within(c) {
                    None
                } else if p == 0.0 {
                    Some(-r / q)
                } else if gap < 0.0 {
                    let own = ends((-3.0 * gap).sqrt()).iter().all(holds);
                    own.then_some(middle)
                } else {
                    let turns = ends(gap.sqrt());
                    match turns.map(|t| holds(&t)) {
                        [true, true] => Some(middle),
                        [true, false] => Some(turns[0]),
                        [false, true] => Some(turns[1]),
                        [false, false] => None,
                    }
                };
                t.map(|t| t as f32)
            }
        };
        t.filter(|t| 0.0 < *t && *t < 1.0)
    }

    pub fn part(&self, from: f32, to: f32) -> Option<Piece> {
        let whole = from == 0.0 && to == 1.0;
        Some(match *self {
            Curve::Line([a, b]) => Piece::Line(if to == 1.0 { b } else { between(a, b, to) }),
            Curve::Quad(p) => {
                let [_, a, b] = if whole { p } else { cut(p, from, to) };
                Piece::Quad(a, b)
            }
            Curve::Cubic(p) => {
                let [_, a, b, c] = if whole { p } else { cut(p, from, to) };
                Piece::Cubic(a, b, c)
            }
            Curve::Conic(p, w) => {
                let ([_, a, b], w) = if whole {
                    (p, w)
                } else {
                    cut_conic(p, w, from, to)?
                };
                Piece::Conic(a, b, w)
            }
        })
    }
}

pub(super) fn split<const N: usize>(p: [Point; N], t: f32) -> [[Point; N]; 2] {
    let (mut start, mut end, mut row) = (p, p, p);
    for k in 0..N {
        start[k] = row[0];
        end[N - 1 - k] = row[N - 1 - k];
        for i in 0..N - 1 - k {
            row[i] = between(row[i], row[i + 1], t);
        }
    }
    [start, end]
}

fn cut<const N: usize>(p: [Point; N], from: f32, to: f32) -> [Point; N] {
    let (rest, to) = if from == 0.0 {
        (p, to)
    } else {
        (split(p, from)[1], (to - from) / (1.0 - from))
    };
    if to == 1.0 {
        rest
    } else {
        split(rest, to)[0]
    }
}

fn cut_conic(p: [Point; 3], w: f32, from: f32, to: f32) -> Option<([Point; 3], f32)> {
    let finite = |(p, w): ([Point; 3], f32)| {
        (p.iter().all(Point::is_finite) && w.is_finite()).then_some((p, w))
    };
    let [a, b, c] = p;
    if from == 0.0 || to == 1.0 {
        let t = if from == 0.0 { to } else { from };
        let b = times(b, w);
        let ((ab, abw), (bc, bcw)) = (
            (between(a, b, t), 1.0 + (w - 1.0) * t),
            (between(b, c, t), w + (1.0 - w) * t),
        );
        let (mid, midw) = (between(ab, bc, t), abw + (bcw - abw) * t);
        let mid = down(mid, midw);
        return finite(if from == 0.0 {
            ([a, down(ab, abw), mid], abw / midw.sqrt())
        } else {
            ([mid, down(bc, bcw), c], bcw / midw.sqrt())
        });
    }
    let ratio = Ratio::new(p, w);
    let [(a, aw), (d, dw), (c, cw)] = [from, (from + to) / 2.0, to].map(|t| ratio.at(t));
    let b = d + d - times(a + c, 0.5);
    let bw = dw + dw - (aw + cw) * 0.5;
    finite((
        [down(a, aw), down(b, bw), down(c, cw)],
        bw / (aw * cw).sqrt(),
    ))
}
