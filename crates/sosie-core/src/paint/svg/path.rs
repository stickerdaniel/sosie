use super::super::shapes::{Conic, KAPPA};
use super::canvas::Budget;
use crate::limits::LimitError;
use crate::paint::ImageError;
use tiny_skia::{Path, PathBuilder, PathSegment, Point, Rect, Stroke, Transform};

pub(super) fn number_end(s: &[u8]) -> usize {
    let mut i = 0;
    if matches!(s.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let start = *i;
        while s.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i > start
    };
    let mut any = digits(&mut i);
    if s.get(i) == Some(&b'.') {
        i += 1;
        any |= digits(&mut i);
    }
    if !any {
        return 0;
    }
    if matches!(s.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(s.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        if digits(&mut j) {
            i = j;
        }
    }
    i
}

struct Scanner<'a> {
    s: &'a [u8],
    at: usize,
}

impl Scanner<'_> {
    fn skip(&mut self) {
        while self
            .s
            .get(self.at)
            .is_some_and(|c| c.is_ascii_whitespace() || *c == b',')
        {
            self.at += 1;
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.skip();
        let n = number_end(&self.s[self.at..]);
        let v = std::str::from_utf8(&self.s[self.at..self.at + n])
            .ok()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())?;
        self.at += n;
        Some(v)
    }

    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let f = match self.s.get(self.at)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.at += 1;
        Some(f)
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.at)?;
        c.is_ascii_alphabetic().then(|| {
            self.at += 1;
            c
        })
    }
}

pub(super) type Weights = Vec<(usize, f32)>;

enum Arcs<'a> {
    Cubics,
    Conics(&'a mut Weights),
    Quads(Transform),
}

pub(in crate::paint) fn parse(d: &str, grid: Option<Transform>) -> Option<Path> {
    read(d, grid.map_or(Arcs::Cubics, Arcs::Quads))
}

pub(super) fn conics(d: &str) -> Option<(Path, Weights)> {
    let mut weights = Vec::new();
    let path = read(d, Arcs::Conics(&mut weights))?;
    Some((path, weights))
}

fn read(d: &str, mut arcs: Arcs) -> Option<Path> {
    let mut sc = Scanner {
        s: d.as_bytes(),
        at: 0,
    };
    let mut pb = PathBuilder::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    let mut last_ctrl: Option<(f32, f32)> = None;
    let mut last_quad: Option<(f32, f32)> = None;
    let mut cmd = sc.command()?;
    if !matches!(cmd, b'M' | b'm') {
        return None;
    }
    loop {
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        let ok = (|| -> Option<()> {
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    let (nx, ny) = (sc.number()? + ox, sc.number()? + oy);
                    pb.move_to(nx, ny);
                    (x, y, sx, sy) = (nx, ny, nx, ny);
                    cmd = if rel { b'l' } else { b'L' };
                    last_ctrl = None;
                    last_quad = None;
                    return Some(());
                }
                b'L' => {
                    (x, y) = (sc.number()? + ox, sc.number()? + oy);
                    pb.line_to(x, y);
                }
                b'H' => {
                    x = sc.number()? + ox;
                    pb.line_to(x, y);
                }
                b'V' => {
                    y = sc.number()? + oy;
                    pb.line_to(x, y);
                }
                b'C' | b'S' => {
                    let (x1, y1) = if cmd.eq_ignore_ascii_case(&b'C') {
                        (sc.number()? + ox, sc.number()? + oy)
                    } else {
                        last_ctrl.map_or((x, y), |(cx, cy)| (2.0 * x - cx, 2.0 * y - cy))
                    };
                    let (x2, y2) = (sc.number()? + ox, sc.number()? + oy);
                    let (nx, ny) = (sc.number()? + ox, sc.number()? + oy);
                    pb.cubic_to(x1, y1, x2, y2, nx, ny);
                    (x, y) = (nx, ny);
                    last_ctrl = Some((x2, y2));
                    last_quad = None;
                    return Some(());
                }
                b'Q' | b'T' => {
                    let (x1, y1) = if cmd.eq_ignore_ascii_case(&b'Q') {
                        (sc.number()? + ox, sc.number()? + oy)
                    } else {
                        last_quad.map_or((x, y), |(cx, cy)| (2.0 * x - cx, 2.0 * y - cy))
                    };
                    let (nx, ny) = (sc.number()? + ox, sc.number()? + oy);
                    pb.quad_to(x1, y1, nx, ny);
                    (x, y) = (nx, ny);
                    last_quad = Some((x1, y1));
                    last_ctrl = None;
                    return Some(());
                }
                b'A' => {
                    let (rx, ry, rot) = (sc.number()?, sc.number()?, sc.number()?);
                    let (large, sweep) = (sc.flag()?, sc.flag()?);
                    let (nx, ny) = (sc.number()? + ox, sc.number()? + oy);
                    arc(
                        &mut pb,
                        (x, y),
                        (rx, ry, rot),
                        (large, sweep),
                        (nx, ny),
                        &mut arcs,
                    );
                    (x, y) = (nx, ny);
                }
                b'Z' => {
                    pb.close();
                    (x, y) = (sx, sy);
                }
                _ => return None,
            }
            last_ctrl = None;
            last_quad = None;
            Some(())
        })();
        if ok.is_none() {
            break;
        }
        if cmd.eq_ignore_ascii_case(&b'Z') {
            match sc.command() {
                Some(c) => cmd = c,
                None => break,
            }
            continue;
        }
        sc.skip();
        match sc.s.get(sc.at) {
            None => break,
            Some(c) if c.is_ascii_alphabetic() => cmd = sc.command()?,
            Some(_) => {}
        }
    }
    pb.finish()
}

pub(super) fn mix(from: &str, to: &str, blend: impl Fn(f32, f32) -> f32) -> Option<String> {
    if from == to {
        return Some(from.to_string());
    }
    let [mut a, mut b] = [from, to].map(|d| Scanner {
        s: d.as_bytes(),
        at: 0,
    });
    let mut out = String::new();
    loop {
        match (a.command(), b.command()) {
            (Some(c), Some(d)) if c == d && !c.eq_ignore_ascii_case(&b'A') => out.push(c.into()),
            (None, None) if a.at == a.s.len() && b.at == b.s.len() => return Some(out),
            (None, None) => out += &format!(" {}", blend(a.number()?, b.number()?)),
            _ => return None,
        }
    }
}

fn arc(
    pb: &mut PathBuilder,
    (x1, y1): (f32, f32),
    (rx, ry, rotation): (f32, f32, f32),
    (large, sweep): (bool, bool),
    (x2, y2): (f32, f32),
    arcs: &mut Arcs,
) {
    let (mut rx, mut ry) = (f64::from(rx.abs()), f64::from(ry.abs()));
    if (x1 == x2 && y1 == y2) || rx == 0.0 || ry == 0.0 {
        pb.line_to(x2, y2);
        return;
    }
    let (x1, y1, x2, y2) = (f64::from(x1), f64::from(y1), f64::from(x2), f64::from(y2));
    let phi = f64::from(rotation) * std::f64::consts::PI / 180.0;
    let (sin, cos) = libm::sincos(phi);
    let (dx, dy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
    let (x1p, y1p) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = (num / den).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let (cxp, cyp) = (coef * rx * y1p / ry, -coef * ry * x1p / rx);
    let (cx, cy) = (
        cos * cxp - sin * cyp + (x1 + x2) / 2.0,
        sin * cxp + cos * cyp + (y1 + y2) / 2.0,
    );
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| {
        let a = libm::atan2(ux * vy - uy * vx, ux * vx + uy * vy);
        if a.is_finite() {
            a
        } else {
            0.0
        }
    };
    let (ux, uy) = ((x1p - cxp) / rx, (y1p - cyp) / ry);
    let (vx, vy) = ((-x1p - cxp) / rx, (-y1p - cyp) / ry);
    let theta = angle(1.0, 0.0, ux, uy);
    let mut delta = angle(ux, uy, vx, vy);
    if !sweep && delta > 0.0 {
        delta -= std::f64::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f64::consts::TAU;
    }
    let most = match arcs {
        Arcs::Cubics => std::f64::consts::FRAC_PI_2,
        Arcs::Conics(_) | Arcs::Quads(_) => 2.0 * std::f64::consts::FRAC_PI_3,
    };
    let segments = (delta.abs() / most).ceil().max(1.0) as usize;
    let step = delta / segments as f64;
    let k = 4.0 / 3.0 * libm::tan(step / 4.0);
    let point = |t: f64| {
        let (s, c) = libm::sincos(t);
        (rx * c, ry * s)
    };
    let map = |(px, py): (f64, f64)| {
        (
            (cos * px - sin * py + cx) as f32,
            (sin * px + cos * py + cy) as f32,
        )
    };
    let mut t = theta;
    if !matches!(arcs, Arcs::Cubics) {
        let (weight, reach) = (libm::cos(step / 2.0) as f32, libm::tan(step / 2.0));
        let mut from = (x1 as f32, y1 as f32);
        for i in 0..segments {
            t += step;
            let ((x, y), (s, c)) = (point(t), libm::sincos(t));
            let to = if i + 1 == segments {
                (x2 as f32, y2 as f32)
            } else {
                map((x, y))
            };
            let corner = map((x + reach * rx * s, y - reach * ry * c));
            let points = [from, corner, to];
            match arcs {
                Arcs::Quads(grid) => Conic { points, weight }.fill(pb, *grid),
                Arcs::Conics(weights) => {
                    pb.quad_to(corner.0, corner.1, to.0, to.1);
                    weights.push((pb.len() - 1, weight));
                }
                Arcs::Cubics => {}
            }
            from = to;
        }
        return;
    }
    for i in 0..segments {
        let (p0, p1) = (point(t), point(t + step));
        let (s0, c0) = libm::sincos(t);
        let (s1, c1) = libm::sincos(t + step);
        let (d0, d1) = ((-rx * s0, ry * c0), (-rx * s1, ry * c1));
        let c1 = map((p0.0 + k * d0.0, p0.1 + k * d0.1));
        let c2 = map((p1.0 - k * d1.0, p1.1 - k * d1.1));
        let end = if i + 1 == segments {
            (x2 as f32, y2 as f32)
        } else {
            map(p1)
        };
        pb.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1);
        t += step;
    }
}

pub(super) fn rect(
    (x, y, w, h): (f32, f32, f32, f32),
    (rx, ry): (f32, f32),
    grid: Option<Transform>,
) -> Option<Path> {
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
    if rx <= 0.0 || ry <= 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    let (r, b) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + rx, y);
    pb.line_to(r - rx, y);
    quarter(&mut pb, [(r - rx, y), (r, y), (r, y + ry)], grid);
    pb.line_to(r, b - ry);
    quarter(&mut pb, [(r, b - ry), (r, b), (r - rx, b)], grid);
    pb.line_to(x + rx, b);
    quarter(&mut pb, [(x + rx, b), (x, b), (x, b - ry)], grid);
    pb.line_to(x, y + ry);
    quarter(&mut pb, [(x, y + ry), (x, y), (x + rx, y)], grid);
    pb.close();
    pb.finish()
}

fn quarter(pb: &mut PathBuilder, points: [(f32, f32); 3], grid: Option<Transform>) {
    if let Some(grid) = grid {
        let weight = std::f32::consts::FRAC_1_SQRT_2;
        return Conic { points, weight }.fill(pb, grid);
    }
    let [from, corner, to] = points;
    let toward = |p: (f32, f32)| {
        let along = |a: f32, b: f32| a + (b - a) * KAPPA;
        (along(p.0, corner.0), along(p.1, corner.1))
    };
    let (a, b) = (toward(from), toward(to));
    pb.cubic_to(a.0, a.1, b.0, b.1, to.0, to.1);
}

pub(super) fn ellipse(
    (cx, cy): (f32, f32),
    (rx, ry): (f32, f32),
    grid: Option<Transform>,
) -> Option<Path> {
    let (l, t, r, b) = (cx - rx, cy - ry, cx + rx, cy + ry);
    let mut pb = PathBuilder::new();
    pb.move_to(r, cy);
    quarter(&mut pb, [(r, cy), (r, b), (cx, b)], grid);
    quarter(&mut pb, [(cx, b), (l, b), (l, cy)], grid);
    quarter(&mut pb, [(l, cy), (l, t), (cx, t)], grid);
    quarter(&mut pb, [(cx, t), (r, t), (r, cy)], grid);
    pb.close();
    pb.finish()
}

pub(super) fn poly(points: &[f32], close: bool) -> Option<Path> {
    let (pairs, _) = points.as_chunks::<2>();
    let (first, rest) = pairs.split_first()?;
    let mut pb = PathBuilder::new();
    pb.move_to(first[0], first[1]);
    for [x, y] in rest {
        pb.line_to(*x, *y);
    }
    if close {
        pb.close();
    }
    pb.finish()
}

pub(super) const CHORD_ERROR: f32 = 0.5;
const SMALLEST_STEP: f32 = 1.0 / (1 << 20) as f32;
const CHORD_WORK: u64 = 1 << 7;

pub(super) fn tight_box(p: &Path) -> Rect {
    p.compute_tight_bounds().unwrap_or_else(|| p.bounds())
}

pub(super) fn length(
    p: &Path,
    (rx, ry): (f32, f32),
    scale: f32,
    budget: &mut Budget,
) -> Result<f32, ImageError> {
    let error = CHORD_ERROR / scale;
    let b = p.bounds();
    let (rx, ry) = (rx.min(b.width() / 2.0), ry.min(b.height() / 2.0));
    let mut sum = 0.0;
    let mut add = |length, _| sum += length;
    if rx > 0.0 && ry > 0.0 {
        let corner = [(rx, 0.0), (rx, ry), (0.0, ry)].map(Point::from);
        Curve::Conic(corner, std::f32::consts::FRAC_1_SQRT_2).chords(error, budget, &mut add)?;
        let sides = b.width() - 2.0 * rx + b.height() - 2.0 * ry;
        return Ok(4.0 * sum + 2.0 * sides);
    }
    for curve in curves(p, &[]) {
        curve.chords(error, budget, &mut add)?;
    }
    Ok(sum)
}

pub(super) enum Curve {
    Line([Point; 2]),
    Quad([Point; 3]),
    Conic([Point; 3], f32),
    Cubic([Point; 4]),
}

pub(super) fn curves<'p>(
    p: &'p Path,
    weights: &'p [(usize, f32)],
) -> impl Iterator<Item = Curve> + 'p {
    let (mut start, mut at) = (Point::zero(), Point::zero());
    let mut weights = weights.iter().peekable();
    p.segments().enumerate().filter_map(move |(i, segment)| {
        let weight = weights.next_if(|(own, _)| *own == i).map(|(_, w)| *w);
        let (curve, end) = match segment {
            PathSegment::MoveTo(to) => {
                start = to;
                (None, to)
            }
            PathSegment::LineTo(to) => (Some(Curve::Line([at, to])), to),
            PathSegment::QuadTo(a, to) => {
                let points = [at, a, to];
                let conic = weight.map(|w| Curve::Conic(points, w));
                (conic.or(Some(Curve::Quad(points))), to)
            }
            PathSegment::CubicTo(a, b, to) => (Some(Curve::Cubic([at, a, b, to])), to),
            PathSegment::Close => (Some(Curve::Line([at, start])), start),
        };
        at = end;
        curve
    })
}

impl Curve {
    pub fn chords(
        &self,
        error: f32,
        budget: &mut Budget,
        each: &mut dyn FnMut(f32, f32),
    ) -> Result<(), ImageError> {
        match *self {
            Curve::Line([a, b]) => {
                each(a.distance(b), 1.0);
                Ok(())
            }
            Curve::Quad(points) => quad_chords(points, (0.0, 1.0), error, budget, each),
            Curve::Conic([a, b, c], w) => {
                let ends = [(0.0, a), (1.0, c)];
                conic_chords(([a, b, c], w), ends, error, budget, each)
            }
            Curve::Cubic(points) => cubic_chords(points, (0.0, 1.0), error, budget, each),
        }
    }

    pub fn at(&self, t: f32) -> (Point, Point) {
        match *self {
            Curve::Line([a, b]) => (between(a, b, t), b - a),
            Curve::Quad([a, b, c]) => {
                let (ab, bc) = (between(a, b, t), between(b, c, t));
                let along = if ab == bc { c - a } else { bc - ab };
                (between(ab, bc, t), along)
            }
            Curve::Conic([a, b, c], w) => {
                let along = |a: f32, b: f32, c: f32| {
                    let (whole, first) = (c - a, w * (b - a));
                    (whole * (w - 1.0) * t + whole - 2.0 * first) * t + first
                };
                let along = Point::from_xy(along(a.x, b.x, c.x), along(a.y, b.y, c.y));
                (conic([a, b, c], w, t), along)
            }
            Curve::Cubic([a, b, c, d]) => {
                let (ab, bc, cd) = (between(a, b, t), between(b, c, t), between(c, d, t));
                let (abc, bcd) = (between(ab, bc, t), between(bc, cd, t));
                let along = [bcd - abc, c - a, d - b, d - a];
                let along = along.into_iter().find(|v| *v != Point::zero());
                (between(abc, bcd, t), along.unwrap_or_default())
            }
        }
    }
}

fn between(a: Point, b: Point, t: f32) -> Point {
    Point::from_xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn apart(a: Point, b: Point) -> f32 {
    (a.x - b.x).abs().max((a.y - b.y).abs())
}

fn conic([a, b, c]: [Point; 3], w: f32, t: f32) -> Point {
    let (i, j, k) = ((1.0 - t) * (1.0 - t), 2.0 * w * t * (1.0 - t), t * t);
    let share = |a: f32, b: f32, c: f32| (a * i + b * j + c * k) / (i + j + k);
    Point::from_xy(share(a.x, b.x, c.x), share(a.y, b.y, c.y))
}

fn conic_chords(
    (points, w): ([Point; 3], f32),
    [(from, a), (to, b)]: [(f32, Point); 2],
    error: f32,
    budget: &mut Budget,
    each: &mut dyn FnMut(f32, f32),
) -> Result<(), ImageError> {
    budget.spend(CHORD_WORK)?;
    let half = (from + to) / 2.0;
    let middle = conic(points, w, half);
    if to - from < SMALLEST_STEP || apart(middle, between(a, b, 0.5)) <= error {
        each(a.distance(b), to);
        return Ok(());
    }
    let (left, right) = ([(from, a), (half, middle)], [(half, middle), (to, b)]);
    conic_chords((points, w), left, error, budget, each)?;
    conic_chords((points, w), right, error, budget, each)
}

fn quad_chords(
    [a, b, c]: [Point; 3],
    (from, step): (f32, f32),
    error: f32,
    budget: &mut Budget,
    each: &mut dyn FnMut(f32, f32),
) -> Result<(), ImageError> {
    budget.spend(CHORD_WORK)?;
    let off = |a: f32, b: f32, c: f32| (b * 0.5 - (a + c) * 0.5 * 0.5).abs() > error;
    if step < SMALLEST_STEP || !(off(a.x, b.x, c.x) || off(a.y, b.y, c.y)) {
        each(a.distance(c), from + step);
        return Ok(());
    }
    let (ab, bc) = (between(a, b, 0.5), between(b, c, 0.5));
    let mid = between(ab, bc, 0.5);
    let half = step / 2.0;
    quad_chords([a, ab, mid], (from, half), error, budget, each)?;
    quad_chords([mid, bc, c], (from + half, half), error, budget, each)
}

fn cubic_chords(
    [a, b, c, d]: [Point; 4],
    (from, step): (f32, f32),
    error: f32,
    budget: &mut Budget,
    each: &mut dyn FnMut(f32, f32),
) -> Result<(), ImageError> {
    budget.spend(CHORD_WORK)?;
    let off = |p: Point, t: f32| apart(p, between(a, d, t)) > error;
    if step < SMALLEST_STEP || !(off(b, 1.0 / 3.0) || off(c, 2.0 / 3.0)) {
        each(a.distance(d), from + step);
        return Ok(());
    }
    let (ab, bc, cd) = (between(a, b, 0.5), between(b, c, 0.5), between(c, d, 0.5));
    let (abc, bcd) = (between(ab, bc, 0.5), between(bc, cd, 0.5));
    let mid = between(abc, bcd, 0.5);
    let half = step / 2.0;
    cubic_chords([a, ab, abc, mid], (from, half), error, budget, each)?;
    cubic_chords([mid, bcd, cd, d], (from + half, half), error, budget, each)
}

const PART_WORK: u64 = 1 << 7;
const FLOAT_STEPS: f32 = (1 << 24) as f32;
const LONGEST_SIDE: f32 = (1 << 22) as f32;
const SMALLEST_SHARE: f32 = 1.0 / 4096.0;

pub(super) fn stroke(
    p: &Path,
    pen: &Stroke,
    scale: f32,
    budget: &mut Budget,
) -> Result<Option<Path>, ImageError> {
    let mut at = Point::zero();
    for segment in p.segments() {
        let from = at;
        let mut curve = PathBuilder::new();
        curve.move_to(from.x, from.y);
        let rough = match segment {
            PathSegment::MoveTo(to) | PathSegment::LineTo(to) => {
                at = to;
                continue;
            }
            PathSegment::Close => continue,
            PathSegment::QuadTo(a, to) => {
                at = to;
                curve.quad_to(a.x, a.y, to.x, to.y);
                0.0
            }
            PathSegment::CubicTo(a, b, to) => {
                at = to;
                curve.cubic_to(a.x, a.y, b.x, b.y, to.x, to.y);
                rough_share([from, a, b, to], pen.width, scale)
            }
        };
        if ((rough * FLOAT_STEPS) as u64).saturating_mul(PART_WORK) > budget.work {
            return Err(ImageError::Limit(LimitError::SvgWork));
        }
        let outline = curve.finish().and_then(|c| c.stroke(pen, scale));
        let work = outline.map_or(0, |o| o.len() as u64) * PART_WORK;
        if work > budget.work {
            budget.work = 0;
        }
        budget.spend(work)?;
    }
    Ok(p.stroke(pen, scale))
}

fn rough_share([a, b, c, d]: [Point; 4], width: f32, scale: f32) -> f32 {
    let sides = [b - a, c - b, d - c];
    let longest = sides.iter().map(|s| s.length()).fold(0.0, f32::max);
    if longest == 0.0 {
        return 0.0;
    }
    if longest * scale > LONGEST_SIDE {
        return 1.0;
    }
    slow_share(sides, longest * width * scale / FLOAT_STEPS, 1.0)
}

fn slow_share([a, b, c]: [Point; 3], limit: f32, share: f32) -> f32 {
    let gap = |a: f32, b: f32, c: f32| a.min(b).min(c).max(-a.max(b).max(c)).max(0.0);
    if gap(a.x, b.x, c.x).hypot(gap(a.y, b.y, c.y)) > limit {
        return 0.0;
    }
    if share <= SMALLEST_SHARE || [a, b, c].iter().all(|v| v.length() <= limit) {
        return share;
    }
    let (ab, bc) = (between(a, b, 0.5), between(b, c, 0.5));
    let mid = between(ab, bc, 0.5);
    slow_share([a, ab, mid], limit, share / 2.0) + slow_share([mid, bc, c], limit, share / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(d: &str) -> [f32; 4] {
        let b = parse(d, None).unwrap().bounds();
        [b.left(), b.top(), b.right(), b.bottom()]
    }

    #[test]
    fn path_data_follows_relative_implicit_and_packed_numbers() {
        assert_eq!(bounds("M0 0h46.939v20H0z"), [0.0, 0.0, 46.939, 20.0]);
        assert_eq!(bounds("m1,1l2-.5.5.5"), [1.0, 0.5, 3.5, 1.0]);
        assert_eq!(bounds("M0 0 10 10"), [0.0, 0.0, 10.0, 10.0]);
        assert_eq!(bounds("M0 0L10 0L10 10 L oops"), [0.0, 0.0, 10.0, 10.0]);
    }

    #[test]
    fn a_curve_above_the_budget_leaves_no_work() {
        let pen = Stroke::default();
        let curve = parse("M3 1c0 0 0 0 0 0C9 4 6 0 0 8", None).unwrap();
        let after = |work: u64| {
            let mut budget = Budget {
                work,
                bytes: 0,
                nodes: 0,
            };
            let drawn = stroke(&curve, &pen, 1.0, &mut budget);
            (drawn.is_ok(), budget.work)
        };
        assert_eq!(after(PART_WORK), (false, 0));
        let (drawn, left) = after(100 * PART_WORK);
        assert!(drawn && left > 0 && left < 100 * PART_WORK, "{left}");
    }

    #[test]
    fn an_arc_with_packed_flags_reaches_its_end_point() {
        let b = bounds("M0 10a10 10 0 0010 10");
        assert!(
            (b[2] - 10.0).abs() < 1e-4 && (b[3] - 20.0).abs() < 1e-4,
            "{b:?}"
        );
        let half = bounds("M0 0A5 5 0 0 1 10 0");
        assert!((half[1] + 5.0).abs() < 1e-3, "{half:?}");
    }
}
