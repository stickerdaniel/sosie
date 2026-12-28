use super::canvas::Budget;
use super::outline::{between, roots, times, Curve, Outline, Piece, NEAR};
use super::path;
use crate::paint::ImageError;
use std::f32::consts::{FRAC_1_SQRT_2, PI};
use tiny_skia::{LineCap, LineJoin, Point, Rect, Stroke};

const PART_WORK: u64 = 1 << 7;
const DEEPEST_SPLIT: usize = 15;
const DEEPEST_CUBIC: usize = 24;
const DEEPEST_QUAD: usize = 33;

pub(super) fn stroke(
    line: &Outline,
    stroke: &Stroke,
    scale: f32,
    budget: &mut Budget,
) -> Result<Option<Outline>, ImageError> {
    let radius = stroke.width * 0.5;
    let plain = stroke.line_join == LineJoin::Miter && stroke.miter_limit <= 1.0;
    let join = if plain {
        LineJoin::Bevel
    } else {
        stroke.line_join
    };
    if let Some(rect) = line.upright_rect().filter(|_| line.closed()) {
        return Ok(around(&rect, radius, join, stroke.miter_limit));
    }
    let mut pen = Pen {
        radius,
        scale,
        slack: 1.0 / (scale * 4.0),
        sharpest: 1.0 / stroke.miter_limit,
        cap: stroke.line_cap,
        join,
        budget,
        sides: [Outline::default(), Outline::default()],
        cusps: Outline::default(),
        contour: 0,
        stage: Stage::Shut,
        depth: 0,
    };
    let mut straight = false;
    let mut later = line.steps().enumerate().peekable();
    for (i, (piece, curve)) in line.steps().enumerate() {
        if let Piece::Move(p) = piece {
            pen.move_to(p);
        }
        let shuts = matches!(piece, Piece::Close);
        if let Some(curve) = curve.filter(|curve| !shuts || !curve.still()) {
            while later
                .next_if(|(k, next)| *k <= i || skipped(next))
                .is_some()
            {}
            let more = later.peek().is_some_and(|(_, next)| drawn(next));
            pen.follow(&curve, more)?;
            straight = matches!(curve, Curve::Line(_));
        }
        if shuts {
            if pen.cap != LineCap::Butt && pen.still() {
                if let Stage::Start(at) = pen.stage {
                    pen.line_to(at, false);
                }
                straight = true;
            } else {
                pen.finish(true, straight);
            }
        }
    }
    pen.finish(false, straight);
    let [outer, _] = pen.sides;
    Ok(outer.drawn())
}

fn drawn((_, curve): &(Piece, Option<Curve>)) -> bool {
    curve.is_some_and(|curve| !curve.still())
}

fn skipped(step: &(Piece, Option<Curve>)) -> bool {
    !matches!(step.0, Piece::Move(_) | Piece::Close) && !drawn(step)
}

fn around(rect: &Rect, radius: f32, join: LineJoin, miter: f32) -> Option<Outline> {
    let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let (left, top, right, bottom) = (l - radius, t - radius, r + radius, b + radius);
    let size = (right - left, bottom - top);
    let mut out = match join {
        LineJoin::Round => path::rect((left, top, size.0, size.1), (radius, radius))?,
        LineJoin::Miter | LineJoin::MiterClip if miter >= std::f32::consts::SQRT_2 => {
            path::poly(&[left, top, right, top, right, bottom, left, bottom], true)?
        }
        _ => {
            let above = [l, top, r, top, right, t, right, b];
            let below = [r, bottom, l, bottom, left, b, left, t];
            path::poly(&[above, below].concat(), true)?
        }
    };
    if 2.0 * radius < rect.width().min(rect.height()) {
        let (left, top, right, bottom) = (l + radius, t + radius, r - radius, b - radius);
        let inner = [left, top, left, bottom, right, bottom, right, top];
        out.append(&path::poly(&inner, true)?);
    }
    Some(out)
}

#[derive(Clone, Copy)]
struct Normal {
    unit: Point,
    full: Point,
}

#[derive(Clone, Copy)]
struct Run {
    start: Point,
    first: Normal,
    at: Point,
    last: Normal,
    straight: bool,
}

#[derive(Clone, Copy)]
enum Stage {
    Shut,
    Start(Point),
    Open(Run),
}

#[derive(Clone, Copy)]
struct Ray {
    t: f32,
    at: Point,
    along: Point,
}

enum Fit {
    Quad(Point),
    Line { back: bool },
    Split,
}

struct Pen<'b> {
    radius: f32,
    scale: f32,
    slack: f32,
    sharpest: f32,
    cap: LineCap,
    join: LineJoin,
    budget: &'b mut Budget,
    sides: [Outline; 2],
    cusps: Outline,
    contour: usize,
    stage: Stage,
    depth: usize,
}

fn left_of(p: Point) -> Point {
    Point::from_xy(p.y, -p.x)
}

fn ahead_of(normal: Point) -> Point {
    Point::from_xy(-normal.y, normal.x)
}

fn degenerate(v: Point) -> bool {
    let mut v = v;
    !v.normalize()
}

fn apart(a: Point, b: Point) -> f32 {
    let d = a - b;
    d.dot(d)
}

fn within(a: Point, b: Point, reach: f32) -> bool {
    apart(a, b) <= reach * reach
}

fn off_ray(p: Point, from: Point, along: Point, hit: impl Fn(f32) -> Point) -> f32 {
    let t = along.dot(p - from) / along.dot(along);
    apart(
        if (0.0..=1.0).contains(&t) {
            hit(t)
        } else {
            from
        },
        p,
    )
}

fn off_line(p: Point, a: Point, b: Point) -> f32 {
    off_ray(p, a, b - a, |t| times(a, 1.0 - t) + times(b, t))
}

fn off_tangent(p: Point, from: Point, along: Point) -> f32 {
    off_ray(p, from, along, |t| from + times(along, t))
}

impl Curve {
    pub fn still(&self) -> bool {
        let a = self.start();
        match *self {
            Curve::Line([_, b]) => a == b,
            Curve::Quad([_, b, c]) | Curve::Conic([_, b, c], _) => a == b && a == c,
            Curve::Cubic([_, b, c, d]) => a == b && a == c && a == d,
        }
    }

    fn deepest(&self, met: bool) -> usize {
        match self {
            Curve::Cubic(_) if !met => DEEPEST_SPLIT,
            Curve::Cubic(_) => DEEPEST_CUBIC,
            _ => DEEPEST_QUAD,
        }
    }

    fn along(&self, t: f32) -> (Point, Point) {
        let (at, along) = self.at(t);
        if !along.is_zero() {
            return (at, along);
        }
        let Curve::Cubic([a, b, c, d]) = *self else {
            return (at, self.end() - self.start());
        };
        let near = |t: f32| t.abs() <= NEAR;
        let along = if near(t) {
            [c - a, d - a]
        } else if near(1.0 - t) {
            [d - b, d - a]
        } else {
            let (ab, bc, cd) = (between(a, b, t), between(b, c, t), between(c, d, t));
            let (abc, bcd) = (between(ab, bc, t), between(bc, cd, t));
            let mid = between(abc, bcd, t);
            let nearer = [mid - abc, mid - ab, mid - a];
            let found = nearer.into_iter().find(|v| !v.is_zero());
            return (at, found.unwrap_or_default());
        };
        (
            at,
            if along[0].is_zero() {
                along[1]
            } else {
                along[0]
            },
        )
    }
}

fn in_line(p: &[Point], slop: f32) -> bool {
    let (mut most, mut ends) = (-1.0, (0, 0));
    for i in 0..p.len() - 1 {
        for j in i + 1..p.len() {
            let d = p[j] - p[i];
            let far = d.x.abs().max(d.y.abs());
            if most < far {
                (most, ends) = (far, (i, j));
            }
        }
    }
    let slop = most * most * slop;
    let inner = (0..p.len()).filter(|k| *k != ends.0 && *k != ends.1);
    let mut off = inner.map(|k| off_line(p[k], p[ends.0], p[ends.1]));
    off.all(|off| off <= slop)
}

fn sharpest_quad([a, b, c]: [Point; 3]) -> f32 {
    let (first, second) = (b - a, a - b - b + c);
    let (of, whole) = (-first.dot(second), second.dot(second));
    if of <= 0.0 {
        0.0
    } else if of >= whole {
        1.0
    } else {
        of / whole
    }
}

fn sharpest_cubic([a, b, c, d]: [Point; 4]) -> Vec<f32> {
    let shares = |[p, q, r, s]: [f32; 4]| {
        let (a, b, c) = (q - p, r - 2.0 * q + p, s + 3.0 * (q - r) - p);
        [c * c, 3.0 * b * c, 2.0 * b * b + c * a, a * b]
    };
    let (x, y) = (shares([a.x, b.x, c.x, d.x]), shares([a.y, b.y, c.y, d.y]));
    let k: [f32; 4] = std::array::from_fn(|i| x[i] + y[i]);
    if k[0].abs() <= NEAR {
        return roots(k[1], k[2], k[3]);
    }
    let whole = 1.0 / k[0];
    let (a, b, c) = (k[1] * whole, k[2] * whole, k[3] * whole);
    let q = (a * a - b * 3.0) / 9.0;
    let r = (2.0 * a * a * a - 9.0 * a * b + 27.0 * c) / 54.0;
    let (cube, third) = (q * q * q, a / 3.0);
    let gap = r * r - cube;
    if gap < 0.0 {
        let theta = libm::acosf((r / cube.sqrt()).clamp(-1.0, 1.0));
        let reach = -2.0 * q.sqrt();
        let turns = [0.0, 2.0 * PI, -2.0 * PI];
        let root = |turn| (reach * libm::cosf((theta + turn) / 3.0) - third).clamp(0.0, 1.0);
        let mut found = turns.map(root).to_vec();
        found.sort_by(f32::total_cmp);
        found.dedup();
        return found;
    }
    let mut root = libm::powf(r.abs() + gap.sqrt(), 0.333_333_3);
    if r > 0.0 {
        root = -root;
    }
    if root != 0.0 {
        root += q / root;
    }
    vec![(root - third).clamp(0.0, 1.0)]
}

fn bends([a, b, c, d]: [Point; 4]) -> Vec<f32> {
    let (first, second) = (b - a, c - times(b, 2.0) + a);
    let third = d + times(b - c, 3.0) - a;
    roots(second.cross(third), first.cross(third), first.cross(second))
}

fn cusp(p: [Point; 4]) -> Option<f32> {
    let [a, b, c, d] = p;
    let same_side = |[p, q]: [Point; 2], [r, s]: [Point; 2]| {
        let line = s - r;
        line.cross(p - r) * line.cross(q - r) >= 0.0
    };
    if a == b || c == d || same_side([a, b], [c, d]) || same_side([c, d], [a, b]) {
        return None;
    }
    let least = (apart(b, a) + apart(c, b) + apart(d, c)) * 1e-8;
    let inside = |t: &f32| *t > 0.0 && *t < 1.0;
    let slow = |t: &f32| {
        let along = Curve::Cubic(p).at(*t).1;
        along.dot(along) < least
    };
    let mut found = sharpest_cubic(p).into_iter();
    found.find(|t| inside(t) && slow(t))
}

fn sharp(a: Point, b: Point, c: Point) -> bool {
    let (one, other) = (b - a, b - c);
    let longest = one.dot(one).max(other.dot(other));
    let (mut short, long) = if one.dot(one) > other.dot(other) {
        (other, one)
    } else {
        (one, other)
    };
    short.set_length(longest) && short.dot(long) > 0.0
}

impl Pen<'_> {
    fn normal(&self, along: Point) -> Option<Normal> {
        let mut unit = along;
        unit.normalize().then(|| {
            let unit = left_of(unit);
            Normal {
                unit,
                full: times(unit, self.radius),
            }
        })
    }

    fn at(&self) -> Point {
        match self.stage {
            Stage::Shut => Point::zero(),
            Stage::Start(p) => p,
            Stage::Open(run) => run.at,
        }
    }

    fn still(&self) -> bool {
        match self.stage {
            Stage::Start(_) => true,
            _ => self.sides[1].still(0) && self.sides[0].still(self.contour),
        }
    }

    fn move_to(&mut self, to: Point) {
        self.finish(false, false);
        self.stage = Stage::Start(to);
    }

    fn enter(&mut self, toward: Point, straight: bool) -> Option<Run> {
        let from = self.at();
        let normal = match self.normal(times(toward - from, self.scale)) {
            None if self.cap == LineCap::Butt => return None,
            None => Normal {
                unit: Point::from_xy(1.0, 0.0),
                full: Point::from_xy(self.radius, 0.0),
            },
            Some(normal) => normal,
        };
        let run = if let Stage::Open(run) = self.stage {
            self.turn(&run, normal.unit, straight, self.join);
            Run {
                last: normal,
                ..run
            }
        } else {
            self.sides[0].move_to(from + normal.full);
            self.sides[1].move_to(from - normal.full);
            Run {
                start: from,
                first: normal,
                at: from,
                last: normal,
                straight,
            }
        };
        Some(Run { straight, ..run })
    }

    fn line_to(&mut self, to: Point, leads_on: bool) {
        let gap = to - self.at();
        let near = NEAR * self.slack;
        let teeny = gap.x.abs() <= near && gap.y.abs() <= near;
        let begun = matches!(self.stage, Stage::Open(_));
        if teeny && (self.cap == LineCap::Butt || begun || leads_on) {
            return;
        }
        if let Some(run) = self.enter(to, true) {
            self.sides[0].line_to(to + run.last.full);
            self.sides[1].line_to(to - run.last.full);
            self.stage = Stage::Open(Run { at: to, ..run });
        }
    }

    fn lines(&mut self, points: &[Point]) {
        let join = self.join;
        for p in points {
            self.line_to(*p, false);
            self.join = LineJoin::Round;
        }
        self.join = join;
    }

    fn follow(&mut self, curve: &Curve, leads_on: bool) -> Result<(), ImageError> {
        let end = curve.end();
        let inside = |t: &f32| *t > 0.0 && *t < 1.0;
        let (toward, back) = match *curve {
            Curve::Line(_) => {
                self.line_to(end, leads_on);
                return Ok(());
            }
            Curve::Quad(p) | Curve::Conic(p, _) => {
                let [a, b, c] = p;
                if degenerate(b - a) || degenerate(c - b) {
                    self.line_to(end, false);
                    return Ok(());
                }
                if in_line(&p, 0.000005) {
                    let t = sharpest_quad(p);
                    let conic = matches!(curve, Curve::Conic(..));
                    let turn = (t > 0.0 && (conic || t < 1.0)).then(|| curve.at(t).0);
                    let points: Vec<Point> = turn.into_iter().chain([end]).collect();
                    self.lines(&points);
                    return Ok(());
                }
                (b, c - b)
            }
            Curve::Cubic(p) => {
                let [a, b, c, d] = p;
                let flat = [b - a, c - b, d - c].map(degenerate);
                if flat.iter().filter(|flat| **flat).count() > 1 {
                    self.line_to(end, false);
                    return Ok(());
                }
                if in_line(&p, 0.00001) {
                    let turns = sharpest_cubic(p).into_iter().filter(inside);
                    let turns = turns.map(|t| curve.at(t).0).filter(|p| *p != a && *p != d);
                    let points: Vec<Point> = turns.chain([end]).collect();
                    self.lines(&points);
                    return Ok(());
                }
                let last = if flat[2] { d - b } else { d - c };
                (if flat[0] { c } else { b }, last)
            }
        };
        let Some(run) = self.enter(toward, false) else {
            self.line_to(end, false);
            return Ok(());
        };
        let spans = match *curve {
            Curve::Cubic(p) => bends(p),
            _ => Vec::new(),
        };
        let mut from = 0.0;
        for to in spans.into_iter().chain([1.0]) {
            for side in [0, 1] {
                let ends = [from, to].map(|t| self.ray(curve, side, t));
                let mut met = !matches!(curve, Curve::Cubic(_));
                self.offset(curve, side, ends, &mut met)?;
            }
            from = to;
        }
        if let Curve::Cubic(p) = *curve {
            if let Some(t) = cusp(p) {
                let at = curve.at(t).0;
                let dot = path::ellipse((at.x, at.y), (self.radius, self.radius));
                self.cusps.append(&dot.unwrap_or_default());
            }
        }
        let scale = if matches!(curve, Curve::Cubic(_)) {
            1.0
        } else {
            self.scale
        };
        let last = self.normal(times(back, scale)).unwrap_or(run.last);
        self.stage = Stage::Open(Run {
            at: end,
            last,
            ..run
        });
        Ok(())
    }

    fn ray(&self, curve: &Curve, side: usize, t: f32) -> Ray {
        let (at, mut along) = curve.along(t);
        if !along.set_length(self.radius) {
            along = Point::from_xy(self.radius, 0.0);
        }
        let out = left_of(along);
        Ray {
            t,
            at: if side == 0 { at + out } else { at - out },
            along,
        }
    }

    fn meet(&self, from: &Ray, to: &Ray) -> Fit {
        let whole = from.along.cross(to.along);
        let back = from.along.dot(to.along) < 0.0;
        if whole == 0.0 || !whole.is_finite() {
            return Fit::Line { back };
        }
        let gap = from.at - to.at;
        let (a, b) = (to.along.cross(gap), from.along.cross(gap));
        if (a >= 0.0) == (b >= 0.0) {
            let one = off_tangent(from.at, to.at, to.along);
            let other = off_tangent(to.at, from.at, from.along);
            return if one.max(other) <= self.slack * self.slack {
                Fit::Line { back: false }
            } else {
                Fit::Split
            };
        }
        let share = a / whole;
        if share > share - 1.0 {
            Fit::Quad(from.at + times(from.along, share))
        } else {
            Fit::Line { back }
        }
    }

    fn fit(&self, curve: &Curve, side: usize, [from, to]: &[Ray; 2]) -> Fit {
        let Fit::Quad(bend) = self.meet(from, to) else {
            return self.meet(from, to);
        };
        let quad = [from.at, bend, to.at];
        let mid = (from.t + to.t) * 0.5;
        let near = self.ray(curve, side, mid).at;
        let drawn = Curve::Quad(quad);
        let fits =
            within(near, drawn.at(0.5).0, self.slack) || self.crosses(curve, mid, near, quad);
        if fits && !sharp(from.at, bend, to.at) {
            Fit::Quad(bend)
        } else {
            Fit::Split
        }
    }

    fn crosses(&self, curve: &Curve, mid: f32, near: Point, quad: [Point; 3]) -> bool {
        let slack = self.slack;
        let beside = |of: fn(&Point) -> f32| {
            let (least, most) = quad
                .iter()
                .map(of)
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(least, most), v| {
                    (least.min(v), most.max(v))
                });
            of(&near) + slack >= least && of(&near) - slack <= most
        };
        if !beside(|p| p.x) || !beside(|p| p.y) {
            return false;
        }
        let ray = curve.along(mid).0 - near;
        let [a, b, c] = quad.map(|p| ray.cross(p - near));
        let found = roots(a + c - 2.0 * b, 2.0 * (b - a), a);
        let [t] = found[..] else {
            return false;
        };
        let reach = slack * (1.0 - (t - 0.5).abs() * 2.0);
        within(near, Curve::Quad(quad).at(t).0, reach)
    }

    fn offset(
        &mut self,
        curve: &Curve,
        side: usize,
        ends: [Ray; 2],
        met: &mut bool,
    ) -> Result<bool, ImageError> {
        self.budget.spend(PART_WORK)?;
        let cubic = matches!(curve, Curve::Cubic(_));
        let [from, to] = ends;
        let mid = (from.t + to.t) * 0.5;
        if !*met {
            let fit = self.meet(&from, &to);
            let flat = match fit {
                Fit::Quad(_) => {
                    *met = true;
                    false
                }
                Fit::Line { .. } => true,
                Fit::Split => within(from.at, to.at, self.slack),
            };
            if flat {
                let middle = self.ray(curve, side, mid).at;
                if off_line(middle, from.at, to.at) < self.slack * self.slack {
                    self.sides[side].line_to(to.at);
                    return Ok(true);
                }
            }
        }
        if *met {
            match self.fit(curve, side, &ends) {
                Fit::Quad(bend) => {
                    self.sides[side].add(Piece::Quad(bend, to.at));
                    return Ok(true);
                }
                Fit::Line { back } if !cubic || !back => {
                    self.sides[side].line_to(to.at);
                    return Ok(true);
                }
                _ => {}
            }
        }
        if cubic && !to.at.is_finite() {
            return Ok(false);
        }
        self.depth += 1;
        if self.depth > curve.deepest(*met) {
            self.sides[side].line_to(to.at);
            return Ok(true);
        }
        let middle = self.ray(curve, side, mid);
        for half in [[from, middle], [middle, to]] {
            let own = (half[0].t + half[1].t) * 0.5;
            if cubic && !(half[0].t < own && own < half[1].t) {
                self.sides[side].line_to(to.at);
                break;
            }
            if !self.offset(curve, side, half, met)? {
                return Ok(false);
            }
        }
        self.depth -= 1;
        Ok(true)
    }

    fn turn(&mut self, run: &Run, to: Point, straight: bool, join: LineJoin) {
        let (pivot, from) = (run.at, run.last.unit);
        let dot = from.dot(to);
        let near = |v: f32| v.abs() <= NEAR;
        let blunt = join == LineJoin::Bevel;
        if !blunt && dot >= 0.0 && near(1.0 - dot) {
            return;
        }
        let clockwise = from.x * to.y > from.y * to.x;
        let half_turn = !blunt && dot < 0.0 && near(1.0 + dot);
        let [outer, inner] = &mut self.sides;
        let miter = matches!(join, LineJoin::Miter | LineJoin::MiterClip);
        let (outer, inner, from, to) = if clockwise || (miter && half_turn) {
            (outer, inner, from, to)
        } else {
            (inner, outer, -from, -to)
        };
        let after = times(to, self.radius);
        if join == LineJoin::Round {
            let arcs = arcs(from, to, clockwise);
            if arcs.is_empty() {
                return;
            }
            for (bend, end, weight) in arcs {
                let [bend, end] = [bend, end].map(|p| times(p, self.radius) + pivot);
                outer.add(Piece::Conic(bend, end, weight));
            }
        } else {
            let mid = if !miter || half_turn {
                None
            } else if dot == 0.0 && self.sharpest <= FRAC_1_SQRT_2 {
                Some(times(from + to, self.radius))
            } else {
                let sine = ((1.0 + dot) * 0.5).sqrt();
                let mut mid = if dot >= 0.0 {
                    from + to
                } else if clockwise {
                    Point::from_xy(to.y - from.y, from.x - to.x)
                } else {
                    Point::from_xy(from.y - to.y, to.x - from.x)
                };
                (sine >= self.sharpest).then(|| {
                    mid.set_length(self.radius / sine);
                    mid
                })
            };
            match mid {
                Some(mid) if run.straight => outer.set_last(pivot + mid),
                Some(mid) => outer.line_to(pivot + mid),
                None => {}
            }
            if mid.is_none() || !straight {
                outer.line_to(pivot + after);
            }
        }
        inner.line_to(pivot);
        inner.line_to(pivot - after);
    }

    fn cap(&mut self, pivot: Point, normal: Point, stop: Point, straight: bool) {
        let ahead = ahead_of(normal);
        let outer = &mut self.sides[0];
        match self.cap {
            LineCap::Butt => outer.line_to(stop),
            LineCap::Round => {
                let tip = pivot + ahead;
                outer.add(Piece::Conic(tip + normal, tip, FRAC_1_SQRT_2));
                outer.add(Piece::Conic(tip - normal, stop, FRAC_1_SQRT_2));
            }
            LineCap::Square => {
                let corners = [pivot + normal + ahead, pivot - normal + ahead];
                if straight {
                    outer.set_last(corners[0]);
                    outer.line_to(corners[1]);
                } else {
                    for p in corners.into_iter().chain([stop]) {
                        outer.line_to(p);
                    }
                }
            }
        }
    }

    fn finish(&mut self, close: bool, straight: bool) {
        if let Stage::Open(run) = self.stage {
            if close {
                self.turn(&run, run.first.unit, straight, self.join);
                self.sides[0].close();
            }
            let inner = std::mem::take(&mut self.sides[1]);
            let stop = inner.last().unwrap_or_default();
            if close {
                self.sides[0].move_to(stop);
                self.sides[0].back_along(&inner);
            } else {
                self.cap(run.at, run.last.full, stop, straight);
                self.sides[0].back_along(&inner);
                let first = run.start + run.first.full;
                self.cap(run.start, -run.first.full, first, run.straight);
            }
            self.sides[0].close();
            let cusps = std::mem::take(&mut self.cusps);
            self.sides[0].append(&cusps);
        }
        self.contour = self.sides[0].mark();
        self.stage = Stage::Shut;
    }
}

fn arcs(from: Point, to: Point, clockwise: bool) -> Vec<(Point, Point, f32)> {
    const CORNERS: [(f32, f32); 8] = [
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
        (-1.0, 1.0),
        (-1.0, 0.0),
        (-1.0, -1.0),
        (0.0, -1.0),
        (1.0, -1.0),
    ];
    let way = if clockwise { 1.0 } else { -1.0 };
    let (x, y) = (from.dot(to), from.cross(to));
    if y.abs() <= NEAR && x > 0.0 && y * way >= 0.0 {
        return Vec::new();
    }
    let y = y * way;
    let quarters = if y == 0.0 {
        2
    } else if x == 0.0 {
        if y > 0.0 {
            1
        } else {
            3
        }
    } else {
        2 * usize::from(y < 0.0) + usize::from((x < 0.0) != (y < 0.0))
    };
    let corner = |k: usize| Point::from(CORNERS[k % 8]);
    let mut out: Vec<(Point, Point, f32)> = (0..quarters)
        .map(|k| (corner(2 * k + 1), corner(2 * k + 2), FRAC_1_SQRT_2))
        .collect();
    let (last, end) = (corner(2 * quarters), Point::from_xy(x, y));
    let dot = last.dot(end);
    if dot < 1.0 {
        let half = ((1.0 + dot) / 2.0).sqrt();
        let mut bend = last + end;
        bend.set_length(1.0 / half);
        let gap = last - bend;
        if gap.x.abs() > NEAR || gap.y.abs() > NEAR {
            out.push((bend, end, half));
        }
    }
    let (down, across) = (times(from, way), from);
    let turned = |p: Point| {
        Point::from_xy(
            across.x * p.x + -down.y * p.y,
            across.y * p.x + down.x * p.y,
        )
    };
    out.into_iter()
        .map(|(bend, end, w)| (turned(bend), turned(end), w))
        .collect()
}
