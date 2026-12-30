use super::canvas::Budget;
use super::outline::{wedge, Curve, Outline, Piece};
use tiny_skia::{FillRule, Point, Rect, Transform};

const CHORDS: u8 = 16;
const MAX_ARCS: usize = 2000;
const NEAR: f32 = 2e-6;
const BESIDE: f32 = 5e-6;

pub(super) type Shape = (Outline, FillRule);

#[derive(Clone, Copy, PartialEq)]
enum Join {
    Union,
    Sum,
    Intersection,
}

struct Arc {
    curve: Curve,
    hull: Hull,
    chords: Vec<Chord>,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    cuts: Vec<(f64, Point)>,
}

#[derive(Clone, Copy)]
struct Chord {
    times: [f32; 2],
    ends: [Point; 2],
}

struct Member {
    rule: FillRule,
    winding: i32,
    arcs: std::ops::Range<usize>,
}

struct Hull {
    points: [[f64; 3]; 4],
    degree: u8,
}

#[derive(Clone, Copy)]
struct Part {
    curve: Curve,
    times: [f64; 2],
    ends: [Point; 2],
    middle: Point,
    filled: bool,
}

pub(super) fn combined(groups: Vec<(Vec<Shape>, Transform)>, budget: &mut Budget) -> Option<Shape> {
    let mut shared: Option<Shape> = None;
    for (mut group, space) in groups {
        let (line, rule) = match group.len() {
            1 => group.pop()?,
            _ => united(group, budget)?,
        };
        let own = (line.transform(space), rule);
        shared = Some(match shared {
            Some(before) => overlay(&[before, own], Join::Intersection, budget)?,
            None => own,
        });
    }
    shared
}

fn united(mut shapes: Vec<Shape>, budget: &mut Budget) -> Option<Shape> {
    let boxes: Vec<_> = shapes.iter().map(|(line, _)| line.bounds()).collect();
    let apart = |i: usize| {
        let own = boxes[i];
        let mut before = boxes[..i].iter().flatten();
        !before.any(|other| own.is_some_and(|own| own.intersect(other).is_some()))
    };
    let mut lines = shapes.iter().enumerate();
    if !lines.all(|(i, (line, _))| line.is_convex() || apart(i)) {
        return overlay(&shapes, Join::Union, budget);
    }
    for shape in &mut shapes {
        if !shape.0.is_convex() {
            *shape = overlay(std::slice::from_ref(shape), Join::Union, budget)?;
        }
    }
    overlay(&shapes, Join::Sum, budget)
}

fn overlay(shapes: &[Shape], join: Join, budget: &mut Budget) -> Option<Shape> {
    let mut arcs = Vec::new();
    let mut members = Vec::new();
    let mut contours = Vec::new();
    for (line, rule) in shapes {
        let from = arcs.len();
        let lone = line.is_convex() || line.contours().nth(1).is_none();
        let turned = if join == Join::Sum {
            turned_contours(line, lone, budget)?
        } else {
            Vec::new()
        };
        for (i, contour) in line.contours().enumerate() {
            let start = arcs.len();
            arcs.extend(arcs_of(&contour, turned.get(i) == Some(&true))?);
            if arcs.len() > MAX_ARCS {
                return None;
            }
            contours.extend(contour.bounds().map(|bounds| (bounds, start..arcs.len())));
        }
        members.push(Member {
            rule: *rule,
            winding: if lone { 1 } else { -1 },
            arcs: from..arcs.len(),
        });
    }
    let far = contours.iter().flat_map(|(b, _)| {
        let ends = [b.left(), b.top(), b.right(), b.bottom()];
        ends.map(f32::abs)
    });
    let size = far.fold(0.0, f32::max);
    let chords: usize = arcs.iter().map(|arc| arc.chords.len()).sum();
    budget.join((arcs.len() * chords) as u64)?;
    cross(&mut arcs, size * NEAR, chords, budget)?;
    let count: usize = arcs.iter().map(|arc| arc.cuts.len() + 1).sum();
    budget.join((count * count) as u64)?;
    let shown = |at: Point| {
        let mut members = members.iter();
        let holds = |member: &Member| member.holds(&arcs[member.arcs.clone()], at);
        match join {
            Join::Union => members.any(holds),
            Join::Sum => members.filter(|m| holds(m)).map(|m| m.winding).sum::<i32>() != 0,
            Join::Intersection => members.all(holds),
        }
    };
    let corner = |bounds: &Rect| (bounds.top(), bounds.left());
    contours.sort_by(|(a, _), (b, _)| {
        let ((top, left), (other, beside)) = (corner(a), corner(b));
        top.total_cmp(&other).then(left.total_cmp(&beside))
    });
    let ordered = contours.iter().flat_map(|(_, own)| &arcs[own.clone()]);
    let mut kept: Vec<Part> = Vec::new();
    for mut part in ordered.flat_map(Arc::parts) {
        let along = part
            .curve
            .at(((part.times[0] + part.times[1]) / 2.0) as f32)
            .1;
        let k = (size * BESIDE).min(part.ends[0].distance(part.ends[1]) / 4.0) / along.length();
        let beside = Point::from_xy(-along.y * k, along.x * k);
        part.filled = shown(part.middle + beside);
        let edge = part.filled != shown(part.middle - beside);
        let twin = |other: &Part| other.is_twin(&part, size * BESIDE);
        if edge && !kept.iter().any(twin) {
            kept.push(part);
        }
    }
    let line = chained(kept, size * NEAR * 4.0);
    line.map(|line| (line, FillRule::EvenOdd))
}

fn turned_contours(line: &Outline, lone: bool, budget: &mut Budget) -> Option<Vec<bool>> {
    let contours: Vec<Outline> = line.contours().collect();
    if lone {
        return Some(contours.iter().map(Outline::is_clockwise).collect());
    }
    let arcs = contours.iter().map(|contour| arcs_of(contour, false));
    let arcs = arcs.collect::<Option<Vec<_>>>()?;
    let count: usize = arcs.iter().map(Vec::len).sum();
    budget.join((contours.len() * count) as u64)?;
    let turned = contours.iter().enumerate().map(|(i, contour)| {
        let at = contour.first().unwrap_or_default();
        let others = arcs.iter().enumerate().filter(|(j, _)| i != *j);
        let around: i32 = others.map(|(_, arcs)| winding(arcs, at)).sum();
        contour.is_clockwise() == (around & 1 != 0)
    });
    Some(turned.collect())
}

fn arcs_of(contour: &Outline, back: bool) -> Option<Vec<Arc>> {
    let mut line = Outline::default();
    for curve in contour.curves() {
        if line.len() == 0 {
            line.move_to(curve.start());
        }
        let knot = curve.knot();
        line.add(curve.part(0.0, knot.unwrap_or(1.0))?);
        if let Some(knot) = knot {
            line.add(curve.part(knot, 1.0)?);
        }
    }
    let mut curves: Vec<Curve> = line.curves().collect();
    if contour.closed() {
        curves.pop();
    }
    let ends = curves.first().zip(curves.last());
    let Some(ends) = ends.map(|(first, last)| [last.end(), first.start()]) else {
        return Some(Vec::new());
    };
    if back {
        curves.reverse();
    }
    curves.push(Curve::Line(ends));
    let curves = curves.into_iter();
    let arcs = curves.filter_map(|curve| Arc::new(if back { curve.turned() } else { curve }));
    Some(arcs.collect())
}

impl Arc {
    fn new(curve: Curve) -> Option<Arc> {
        let straight = matches!(curve, Curve::Line(_));
        if straight && curve.start() == curve.end() {
            return None;
        }
        let steps = if straight { 1 } else { CHORDS };
        let mut times = vec![0.0];
        for step in 0..steps {
            let ends = [step, step + 1].map(|k| f32::from(k) / f32::from(steps));
            times.extend(turn(&curve, ends).filter(|t| ends[0] < *t && *t < ends[1]));
            times.push(ends[1]);
        }
        let at = |t: f32| match t {
            0.0 => curve.start(),
            1.0 => curve.end(),
            _ => curve.at(t).0,
        };
        let chords: Vec<Chord> = times
            .windows(2)
            .map(|t| Chord {
                times: [t[0], t[1]],
                ends: [at(t[0]), at(t[1])],
            })
            .collect();
        let reach = |of: fn(Point) -> f32| {
            let ends = chords.iter().flat_map(|chord| chord.ends).map(of);
            ends.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)))
        };
        let ((left, right), (top, bottom)) = (reach(|p| p.x), reach(|p| p.y));
        Some(Arc {
            hull: Hull::new(&curve),
            curve,
            chords,
            left,
            top,
            right,
            bottom,
            cuts: Vec::new(),
        })
    }

    fn cut(&mut self, t: f64, at: Point, near: f32) {
        let ends = [self.curve.start(), self.curve.end()];
        if t > 0.0 && t < 1.0 && ends.iter().all(|end| at.distance(*end) > near) {
            self.cuts.push((t, at));
        }
    }

    fn rest(&self, other: &Arc, near: f32) -> impl Iterator<Item = (f64, Point)> {
        let line = match self.curve {
            Curve::Line(line) => Some(line),
            _ => None,
        };
        let ends = [other.curve.start(), other.curve.end()];
        line.into_iter().flat_map(move |[a, b]| {
            let (along, length) = (b - a, f64::from(b.distance(a)));
            let on = move |p: &Point| wedge(*p - a, along).abs() <= f64::from(near) * length;
            let share = move |p: Point| f64::from((p - a).dot(along)) / (length * length);
            ends.into_iter().filter(on).map(move |p| (share(p), p))
        })
    }

    fn parts(&self) -> impl Iterator<Item = Part> + '_ {
        let from = [(0.0, self.curve.start())].into_iter();
        let to = self.cuts.iter().copied().chain([(1.0, self.curve.end())]);
        let from = from.chain(self.cuts.iter().copied());
        from.zip(to).map(move |((from, start), (to, end))| Part {
            curve: self.curve,
            times: [from, to],
            ends: [start, end],
            middle: rounded(self.hull.at((from + to) / 2.0).0),
            filled: false,
        })
    }
}

fn rounded([x, y]: [f64; 2]) -> Point {
    Point::from_xy(x as f32, y as f32)
}

impl Hull {
    fn new(curve: &Curve) -> Hull {
        let own = |p: Point, w: f32| {
            let w = f64::from(w);
            [f64::from(p.x) * w, f64::from(p.y) * w, w]
        };
        let (points, degree) = match *curve {
            Curve::Line([a, b]) => ([own(a, 1.0), own(b, 1.0), [0.0; 3], [0.0; 3]], 1),
            Curve::Quad([a, b, c]) => ([own(a, 1.0), own(b, 1.0), own(c, 1.0), [0.0; 3]], 2),
            Curve::Conic([a, b, c], w) => ([own(a, 1.0), own(b, w), own(c, 1.0), [0.0; 3]], 2),
            Curve::Cubic(points) => (points.map(|p| own(p, 1.0)), 3),
        };
        Hull { points, degree }
    }

    fn mixed(&self, times: [f64; 3]) -> [f64; 3] {
        let (mut row, degree) = (self.points, usize::from(self.degree));
        for (k, t) in times[..degree].iter().enumerate() {
            for i in 0..degree - k {
                row[i] = [0, 1, 2].map(|n| row[i][n] + (row[i + 1][n] - row[i][n]) * t);
            }
        }
        row[0]
    }

    fn at(&self, t: f64) -> ([f64; 2], [f64; 2]) {
        let [x, y, w] = self.mixed([t; 3]);
        let [from, to] = [0.0, 1.0].map(|end| self.mixed([end, t, t]));
        let [across, down, under] = [0, 1, 2].map(|n| (to[n] - from[n]) * f64::from(self.degree));
        let at = [x / w, y / w];
        let along = [(across - at[0] * under) / w, (down - at[1] * under) / w];
        (at, along)
    }

    fn part(&self, [from, to]: [f64; 2], end: Point) -> Option<Piece> {
        let point = |[x, y, w]: [f64; 3]| rounded([x / w, y / w]);
        let middle = self.mixed([from, to, to]);
        let piece = match self.degree {
            1 => Piece::Line(end),
            2 => {
                let [a, c] = [from, to].map(|t| self.mixed([t; 3])[2]);
                let weight = (middle[2] / (a * c).sqrt()) as f32;
                match weight {
                    1.0 => Piece::Quad(point(middle), end),
                    _ => Piece::Conic(point(middle), end, weight),
                }
            }
            _ => Piece::Cubic(point(self.mixed([from, from, to])), point(middle), end),
        };
        let whole = [middle[0] / middle[2], middle[1] / middle[2]];
        whole.iter().all(|v| v.is_finite()).then_some(piece)
    }
}

fn turn(curve: &Curve, [mut from, mut to]: [f32; 2]) -> impl Iterator<Item = f32> {
    let down = |t: f32| curve.at(t).1.y > 0.0;
    let start = down(from);
    let turns = start != down(to);
    for _ in 0..if turns { 24 } else { 0 } {
        let t = (from + to) / 2.0;
        *(if down(t) == start { &mut from } else { &mut to }) = t;
    }
    turns.then_some(to).into_iter()
}

fn cross(arcs: &mut [Arc], near: f32, chords: usize, budget: &mut Budget) -> Option<()> {
    let mut order: Vec<usize> = (0..arcs.len()).collect();
    order.sort_by(|a, b| arcs[*a].top.total_cmp(&arcs[*b].top));
    for (k, &i) in order.iter().enumerate() {
        let below = |j: &&usize| arcs[**j].top <= arcs[i].bottom + near;
        let others: Vec<usize> = order[k + 1..].iter().take_while(below).copied().collect();
        for j in others {
            let (a, b) = (&arcs[i], &arcs[j]);
            let slack = near + (a.right - a.left + b.right - b.left) / 8.0;
            if a.right + slack < b.left || b.right + slack < a.left {
                continue;
            }
            budget.join((a.chords.len() * b.chords.len()) as u64)?;
            let hulls = [&a.hull, &b.hull];
            let mut found = Vec::new();
            for p in &a.chords {
                let met = b.chords.iter().filter(|q| p.meets(q, near));
                found.extend(met.filter_map(|q| p.crossing(q, hulls, near)));
            }
            budget.join((found.len() * chords) as u64)?;
            let ends = [a, b].map(|arc| [arc.curve.start(), arc.curve.end()]);
            let rests: [Vec<_>; 2] = [a.rest(b, near).collect(), b.rest(a, near).collect()];
            for ([s, t], at) in found {
                let end = ends.iter().flatten().find(|end| at.distance(**end) <= near);
                let at = *end.unwrap_or(&at);
                arcs[i].cut(s, at, near);
                arcs[j].cut(t, at, near);
            }
            for (k, rests) in [i, j].into_iter().zip(rests) {
                for (t, at) in rests {
                    arcs[k].cut(t, at, near);
                }
            }
        }
    }
    for arc in arcs {
        arc.cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        arc.cuts.dedup_by(|a, b| a.1.distance(b.1) <= near);
    }
    Some(())
}

impl Chord {
    fn meets(&self, other: &Chord, near: f32) -> bool {
        let apart = |[a, b]: [f32; 2], [c, d]: [f32; 2]| {
            let near = near + ((a - b).abs() + (c - d).abs()) / 8.0;
            a.min(b) > c.max(d) + near || c.min(d) > a.max(b) + near
        };
        let (own, others) = (self.ends, other.ends);
        !apart(own.map(|p| p.x), others.map(|p| p.x))
            && !apart(own.map(|p| p.y), others.map(|p| p.y))
    }

    fn crossing(&self, other: &Chord, hulls: [&Hull; 2], near: f32) -> Option<([f64; 2], Point)> {
        let straight = hulls.iter().all(|hull| hull.degree == 1);
        let ([a, b], [c, d]) = (self.ends, other.ends);
        let (own, others) = (b - a, d - c);
        let area = wedge(own, others);
        if area.abs() <= 1e-6 * f64::from(own.length()) * f64::from(others.length()) {
            return None;
        }
        let shares = [wedge(c - a, others) / area, wedge(c - a, own) / area];
        let slack = if straight { 1e-6 } else { 0.25 };
        if shares.iter().any(|s| !(-slack..=1.0 + slack).contains(s)) {
            return None;
        }
        let place = |share: f64, times: [f32; 2]| {
            let [from, to] = times.map(f64::from);
            from + (to - from) * share
        };
        let mut times = [place(shares[0], self.times), place(shares[1], other.times)];
        let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
        for _ in 0..if straight { 0 } else { 8 } {
            let [(p, along), (q, across)] = [0, 1].map(|k| hulls[k].at(times[k]));
            let gap = [q[0] - p[0], q[1] - p[1]];
            let area = cross(along, across);
            if area == 0.0 {
                return None;
            }
            let steps = [cross(gap, across) / area, cross(gap, along) / area];
            for (t, step) in times.iter_mut().zip(steps) {
                *t = (*t + step).clamp(0.0, 1.0);
            }
            if steps.iter().all(|step| step.abs() < 1e-14) {
                break;
            }
        }
        let [p, q] = [0, 1].map(|k| rounded(hulls[k].at(times[k]).0));
        (p.distance(q) <= near).then_some((times, p))
    }
}

fn winding(arcs: &[Arc], at: Point) -> i32 {
    let rows = arcs
        .iter()
        .filter(|arc| arc.top <= at.y && at.y <= arc.bottom);
    let mut winding = 0;
    for arc in rows {
        for chord in &arc.chords {
            let [a, b] = chord.ends.map(|p| p.y > at.y);
            if a != b && chord.is_right_of(&arc.curve, at) {
                winding += if b { 1 } else { -1 };
            }
        }
    }
    winding
}

impl Member {
    fn holds(&self, arcs: &[Arc], at: Point) -> bool {
        let winding = winding(arcs, at);
        match self.rule {
            FillRule::Winding => winding != 0,
            FillRule::EvenOdd => winding & 1 != 0,
        }
    }
}

impl Chord {
    fn is_right_of(&self, curve: &Curve, at: Point) -> bool {
        let [a, b] = self.ends;
        let bulge = (a.x - b.x).abs() + (a.y - b.y).abs();
        if a.x.min(b.x) - bulge > at.x {
            return true;
        }
        if a.x.max(b.x) + bulge < at.x {
            return false;
        }
        if let Curve::Line(_) = curve {
            let side = wedge(b - a, at - a);
            return (side < 0.0) != (b.y > a.y);
        }
        let [mut from, mut to] = self.times;
        for _ in 0..24 {
            let t = (from + to) / 2.0;
            let above = (curve.at(t).0.y > at.y) == (a.y > at.y);
            *(if above { &mut from } else { &mut to }) = t;
        }
        curve.at(to).0.x > at.x
    }
}

impl Part {
    fn is_twin(&self, other: &Part, near: f32) -> bool {
        let same = |a: Point, b: Point| a.distance(b) <= near;
        let ([a, b], [c, d]) = (self.ends, other.ends);
        let ends = (same(a, c) && same(b, d)) || (same(a, d) && same(b, c));
        ends && same(self.middle, other.middle)
    }

    fn way(&self, at: usize) -> [f64; 2] {
        let step = (self.times[1] - self.times[0]) / 1000.0;
        let from = [self.times[0], self.times[1] - step][at];
        let hull = Hull::new(&self.curve);
        let [a, b] = [from, from + step].map(|t| hull.at(t).0);
        [b[0] - a[0], b[1] - a[1]]
    }

    fn turned(self) -> Part {
        let ([from, to], [a, b]) = (self.times, self.ends);
        Part {
            times: [to, from],
            ends: [b, a],
            filled: !self.filled,
            ..self
        }
    }
}

fn chained(mut parts: Vec<Part>, near: f32) -> Option<Outline> {
    parts.reverse();
    let mut out = Outline::default();
    while let Some(first) = parts.pop() {
        let mut part = first.turned();
        let start = part.ends[0];
        out.move_to(start);
        let mut before = None;
        loop {
            let end = part.ends[1];
            match (Hull::new(&part.curve).part(part.times, end)?, before) {
                (Piece::Line(_), Some(way)) if wedge(way, end - part.ends[0]) == 0.0 => {
                    out.set_last(end);
                }
                (Piece::Line(_), _) => out.line_to(end),
                (piece, _) => out.add(piece),
            }
            before = matches!(part.curve, Curve::Line(_)).then(|| end - part.ends[0]);
            if end.distance(start) <= near {
                break;
            }
            let [x, y] = part.way(1);
            let turn = |next: &Part| {
                let [a, b] = next.way(0);
                let bend = libm::atan2(x * b - y * a, x * a + y * b);
                let bend = if part.filled { bend } else { -bend };
                (next.filled != part.filled, bend)
            };
            let ways = parts.iter().enumerate().rev();
            let ways = ways.flat_map(|(k, way)| [(k, *way), (k, way.turned())]);
            let ways = ways.filter(|(_, next)| next.ends[0].distance(end) <= near);
            let ways = ways.map(|(k, next)| (turn(&next), k, next));
            let (_, k, next) = ways
                .min_by(|((a, bend), ..), ((b, other), ..)| a.cmp(b).then(bend.total_cmp(other)))?;
            parts.remove(k);
            part = next;
        }
        out.close();
    }
    Some(out)
}
