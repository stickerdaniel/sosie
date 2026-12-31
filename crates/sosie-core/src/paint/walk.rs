use super::curve::{self, dot6, from_line, shift, snap, Figure, Part};
use super::glyph;
use std::ops::Range;
use tiny_skia::FillRule;

const ONE: i64 = 1 << 16;
const QUARTER: i64 = ONE >> 2;
const MOST: i64 = i32::MAX as i64;
const NEVER: i64 = i64::MAX >> 8;
const MAX_SHIFT: u32 = 6;
const TABLE: i64 = 1024;
const FAR: f32 = 1e9;

fn floor(v: i64) -> i64 {
    v >> 16
}

fn ceil(v: i64) -> i64 {
    (v + ONE - 1) >> 16
}

fn mul(a: i64, b: i64) -> i64 {
    (a * b) >> 16
}

fn dot8(v: f32) -> i64 {
    (v * 256.0) as i64
}

fn inverse(v: i64) -> i64 {
    if v == 0 {
        0
    } else {
        (1 << 22) / v
    }
}

fn exact_div(a: i64, b: i64) -> i64 {
    ((a << 16) / b).clamp(-MOST, MOST)
}

fn quick_div(a: i64, b: i64) -> i64 {
    if (8..TABLE).contains(&b.abs()) && a.abs() < 1 << 12 {
        (a * inverse(b)) >> 6
    } else {
        exact_div(a, b)
    }
}

#[derive(Clone, Copy)]
struct Edge {
    x: i64,
    dx: i64,
    upper_x: i64,
    y: i64,
    upper: i64,
    lower: i64,
    dy: i64,
    winding: i32,
    bend: Bend,
}

#[derive(Clone, Copy)]
enum Bend {
    Line,
    Quad(Steps),
    Cubic(Steps),
}

#[derive(Clone, Copy)]
struct Steps {
    left: u32,
    shift: u32,
    down: u32,
    at: [i64; 2],
    d: [i64; 2],
    dd: [i64; 2],
    ddd: [i64; 2],
    last: [i64; 2],
    snapped: [i64; 2],
}

impl Edge {
    fn new(winding: i32, bend: Bend) -> Edge {
        Edge {
            x: 0,
            dx: 0,
            upper_x: 0,
            y: 0,
            upper: 0,
            lower: 0,
            dy: 0,
            winding,
            bend,
        }
    }

    fn line([a, b]: [(f32, f32); 2]) -> Option<Edge> {
        let point = |p: (f32, f32)| [dot8(p.0) << 8, snap(dot8(p.1) << 8)];
        let (mut a, mut b, mut winding) = (point(a), point(b), 1);
        if a[1] > b[1] {
            (a, b, winding) = (b, a, -1);
        }
        let dy = dot6(b[1] - a[1]);
        if dy == 0 {
            return None;
        }
        let dx = dot6(b[0] - a[0]);
        let slope = quick_div(dx, dy);
        let mut edge = Edge::new(winding, Bend::Line);
        edge.set(a, b[1], slope);
        edge.dy = match slope.abs() {
            _ if dx == 0 || slope == 0 => MOST,
            v if v < TABLE => inverse(v),
            _ => quick_div(dy, dx).abs(),
        };
        Some(edge)
    }

    fn quad(p: [(f32, f32); 3]) -> Option<Edge> {
        let [mut a, b, mut c] = p.map(|p| [dot8(p.0), dot8(p.1)]);
        let mut winding = 1;
        if a[1] > c[1] {
            (a, c, winding) = (c, a, -1);
        }
        if (a[1] + 32) >> 6 == (c[1] + 32) >> 6 {
            return None;
        }
        let bend = [0, 1].map(|k| (2 * b[k] - a[k] - c[k]) >> 2);
        let shift = shift(bend[0], bend[1]).clamp(1, MAX_SHIFT);
        let second = [0, 1].map(|k| (a[k] - 2 * b[k] + c[k]) << 9);
        let at = [a[0] << 8, snap(a[1] << 8)];
        let steps = Steps {
            left: 1 << shift,
            shift: shift - 1,
            down: 0,
            at,
            d: [0, 1].map(|k| (((b[k] - a[k]) << 10) + (second[k] >> shift)) >> 2),
            dd: second.map(|v| (v >> (shift - 1)) >> 2),
            ddd: [0; 2],
            last: [c[0] << 8, snap(c[1] << 8)],
            snapped: at,
        };
        let mut edge = Edge::new(winding, Bend::Quad(steps));
        edge.advance().then_some(edge)
    }

    fn cubic(p: [(f32, f32); 4]) -> Option<Edge> {
        let [mut a, mut b, mut c, mut e] = p.map(|p| [dot8(p.0), dot8(p.1)]);
        let mut winding = 1;
        if a[1] > e[1] {
            (a, b, c, e, winding) = (e, c, b, a, -1);
        }
        if (a[1] + 32) >> 6 == (e[1] + 32) >> 6 {
            return None;
        }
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
        let at = [a[0] << 8, snap(a[1] << 8)];
        let steps = Steps {
            left: 1 << shift,
            shift,
            down,
            at,
            d: [0, 1].map(|k| (first[k] + (second[k] >> shift) + (third[k] >> (2 * shift))) >> 2),
            dd: [0, 1].map(|k| (2 * second[k] + ((3 * third[k]) >> (shift - 1))) >> 2),
            ddd: third.map(|v| ((3 * v) >> (shift - 1)) >> 2),
            last: [e[0] << 8, snap(e[1] << 8)],
            snapped: at,
        };
        let mut edge = Edge::new(winding, Bend::Cubic(steps));
        edge.advance().then_some(edge)
    }

    fn set(&mut self, a: [i64; 2], lower: i64, slope: i64) {
        self.x = a[0];
        self.dx = slope;
        self.upper_x = a[0];
        self.y = a[1];
        self.upper = a[1];
        self.lower = lower;
    }

    fn piece(&mut self, mut a: [i64; 2], mut b: [i64; 2], slope: i64) -> bool {
        if a[1] > b[1] {
            (a, b) = (b, a);
            self.winding = -self.winding;
        }
        let (dx, dy) = (dot6(b[0] - a[0]), dot6(b[1] - a[1]));
        if dy == 0 {
            return false;
        }
        self.set(a, b[1], slope);
        self.dy = match dot6(slope).abs() {
            _ if dx == 0 || slope == 0 => MOST,
            v if v < TABLE => inverse(v),
            _ => quick_div(dy, dx).abs(),
        };
        true
    }

    fn advance(&mut self) -> bool {
        match self.bend {
            Bend::Line => false,
            Bend::Quad(mut s) => {
                let done = self.quad_step(&mut s);
                self.bend = Bend::Quad(s);
                done
            }
            Bend::Cubic(mut s) => {
                let done = self.cubic_step(&mut s);
                self.bend = Bend::Cubic(s);
                done
            }
        }
    }

    fn quad_step(&mut self, s: &mut Steps) -> bool {
        let slope = |to: [i64; 2], from: [i64; 2]| {
            let dy = dot6(to[1] - from[1]);
            (dy != 0).then(|| quick_div(dot6(to[0] - from[0]), dy))
        };
        while s.left > 0 {
            s.left -= 1;
            let (mut next, mut end) = (s.last, s.last);
            let mut lean = slope(next, s.snapped);
            if s.left > 0 {
                let step = s.d.map(|v| v >> s.shift);
                next = [s.at[0] + step[0], s.at[1] + step[1]];
                if step[1].abs() >= 2 * ONE && s.d[1].abs() << 6 > s.d[0].abs() {
                    lean = slope(next, s.snapped);
                    let y = s.last[1].min((next[1] + ONE / 2) >> 16 << 16);
                    end = [next[0] - mul(lean.unwrap_or(MOST), next[1] - y), y];
                } else {
                    end = [next[0], s.last[1].min(snap(next[1]))];
                    lean = slope(end, s.snapped);
                }
                s.d = [s.d[0] + s.dd[0], s.d[1] + s.dd[1]];
            }
            let done = lean.is_some_and(|lean| self.piece(s.snapped, end, lean));
            s.at = next;
            if done || s.left == 0 {
                s.snapped = end;
                return done;
            }
        }
        false
    }

    fn cubic_step(&mut self, s: &mut Steps) -> bool {
        while s.left > 0 {
            s.left -= 1;
            let mut next = s.last;
            if s.left > 0 {
                next = [0, 1].map(|k| s.at[k] + (s.d[k] >> s.down));
                s.d = [0, 1].map(|k| s.d[k] + (s.dd[k] >> s.shift));
                s.dd = [0, 1].map(|k| s.dd[k] + s.ddd[k]);
            }
            next[1] = next[1].max(s.at[1]);
            let mut y = snap(next[1]);
            if s.last[1] < y {
                y = s.last[1];
                s.left = 0;
            }
            let dy = dot6(y - s.snapped[1]);
            let lean = if dy == 0 {
                MOST
            } else {
                exact_div(dot6(next[0] - s.at[0]), dy)
            };
            let done = self.piece([s.at[0], s.snapped[1]], [next[0], y], lean);
            s.at = next;
            s.snapped[1] = y;
            if done {
                return true;
            }
        }
        false
    }

    fn hold(&mut self) {
        let (x, y) = (self.x, self.y);
        match &mut self.bend {
            Bend::Line => {}
            Bend::Quad(s) => s.snapped = [x, y],
            Bend::Cubic(s) => {
                s.at[0] = x;
                s.snapped[1] = y;
            }
        }
    }

    fn curved(&self) -> bool {
        match &self.bend {
            Bend::Line => false,
            Bend::Quad(s) | Bend::Cubic(s) => s.left > 0,
        }
    }

    fn go(&mut self, y: i64) {
        if y == self.y + ONE {
            self.x += self.dx;
        } else if y != self.y {
            self.x = self.upper_x + mul(self.dx, y - self.upper);
        }
        self.y = y;
    }

    fn step(&mut self, y: i64, shift: u32) {
        self.y = y;
        self.x += self.dx >> shift;
    }

    fn smooth(&self, next: &Edge) -> bool {
        match &self.bend {
            Bend::Cubic(s) if s.left > 0 => {
                s.d[0].abs() >> 1 >= s.dd[0].abs() >> s.shift
                    && s.d[1].abs() >> 1 >= s.dd[1].abs() >> s.shift
                    && (s.d[1] - (s.dd[1] >> s.shift)) >> s.down >= ONE
            }
            Bend::Quad(s) if s.left > 0 => {
                s.d[0].abs() >> 1 >= s.dd[0].abs()
                    && s.d[1].abs() >> 1 >= s.dd[1].abs()
                    && (s.d[1] - s.dd[1]) >> s.shift >= ONE
            }
            _ => (next.dx - self.dx).abs() <= ONE && next.lower - next.upper >= ONE,
        }
    }

    fn upright(&self) -> bool {
        self.dx == 0 && matches!(self.bend, Bend::Line)
    }
}

fn add_line(edges: &mut Vec<Edge>, p: [(f32, f32); 2]) {
    let Some(edge) = Edge::line(p) else {
        return;
    };
    let near = |a: i64, b: i64| (a - b).abs() < 0x100;
    let last = edges
        .last_mut()
        .filter(|last| edge.upright() && last.upright() && last.x == edge.x);
    let Some(last) = last else {
        edges.push(edge);
        return;
    };
    if edge.winding == last.winding {
        if edge.lower == last.upper {
            last.upper = edge.upper;
            last.y = last.upper;
        } else if near(edge.upper, last.lower) {
            last.lower = edge.lower;
        } else {
            edges.push(edge);
        }
    } else if near(edge.upper, last.upper) {
        if near(edge.lower, last.lower) {
            edges.pop();
        } else if edge.lower < last.lower {
            last.upper = edge.lower;
            last.y = last.upper;
        } else {
            last.upper = last.lower;
            last.y = last.upper;
            last.lower = edge.lower;
            last.winding = edge.winding;
        }
    } else if near(edge.lower, last.lower) {
        if edge.upper > last.upper {
            last.lower = edge.upper;
        } else {
            last.lower = last.upper;
            last.upper = edge.upper;
            last.y = last.upper;
            last.winding = edge.winding;
        }
    } else {
        edges.push(edge);
    }
}

pub(super) type Pairs = Vec<(u32, u8)>;

type Emit<'a> = &'a mut dyn FnMut(Range<i64>, usize, &[u8]);

struct Sheet<'a> {
    out: Vec<u8>,
    emit: Option<Emit<'a>>,
    pairs: Option<Pairs>,
    left: i64,
    top: i64,
    w: usize,
    shown: Range<i64>,
    same: Range<i64>,
    drawn: Range<usize>,
    masked: bool,
    row: Vec<u8>,
    y: i64,
    used: Range<usize>,
    alphas: Vec<u8>,
    side: Vec<u8>,
}

fn over(a: u8, b: u8) -> u8 {
    let (a, b) = (u32::from(a), u32::from(b));
    (b + (a * (255 - b) + 127) / 255) as u8
}

const NOTHING: Range<usize> = usize::MAX..0;

fn wider(range: &mut Range<usize>, more: Range<usize>) {
    *range = range.start.min(more.start)..range.end.max(more.end);
}

impl<'a> Sheet<'a> {
    fn new(area: &Area, rows: u32, pairs: Option<Pairs>, emit: Option<Emit<'a>>) -> Sheet<'a> {
        Sheet {
            out: vec![0; area.w as usize * rows as usize],
            emit,
            pairs,
            left: area.left,
            top: area.top,
            w: area.w as usize,
            shown: area.top..area.top + i64::from(area.h),
            same: area.top..area.top,
            drawn: NOTHING,
            masked: false,
            row: vec![0; area.w as usize],
            y: area.top,
            used: NOTHING,
            alphas: Vec::new(),
            side: Vec::new(),
        }
    }

    fn start(&mut self, rows: Range<i64>) -> Option<i64> {
        let rows = rows.start.max(self.shown.start)..rows.end.min(self.shown.end);
        if rows.is_empty() {
            return None;
        }
        if self.emit.is_some() && rows.start != self.top {
            self.send();
            self.top = rows.start;
        }
        self.same = rows;
        Some(self.same.start)
    }

    fn finish(&mut self) {
        let later = self.same.start + 1..self.same.end;
        if later.is_empty() || self.emit.is_some() {
            return;
        }
        self.flush();
        let from = (self.same.start - self.top) as usize * self.w;
        for y in later {
            let to = (y - self.top) as usize * self.w;
            self.out.copy_within(from..from + self.w, to);
        }
    }

    fn send(&mut self) {
        self.flush();
        let drawn = std::mem::replace(&mut self.drawn, NOTHING);
        if let Some(emit) = self.emit.as_mut().filter(|_| !drawn.is_empty()) {
            emit(self.same.clone(), drawn.start, &self.out[drawn.clone()]);
            self.out[drawn].fill(0);
        }
    }

    fn at(&self, x: i64, y: i64) -> Option<usize> {
        let (x, y) = (x - self.left, y - self.top);
        let h = self.out.len() / self.w;
        ((0..self.w as i64).contains(&x) && (0..h as i64).contains(&y))
            .then(|| y as usize * self.w + x as usize)
    }

    fn flush(&mut self) {
        let used = std::mem::replace(&mut self.used, NOTHING);
        if !used.is_empty() {
            wider(&mut self.drawn, used.clone());
            let start = (self.y - self.top) as usize * self.w;
            for x in used {
                let a = glyph::run_alpha(std::mem::take(&mut self.row[x]));
                if a != 0 {
                    let out = &mut self.out[start + x];
                    *out = over(*out, a);
                }
            }
        }
    }

    fn add(&mut self, x: i64, y: i64, a: u8) {
        let Some(i) = self.at(x, y) else {
            return;
        };
        let x = (x - self.left) as usize;
        if self.masked {
            wider(&mut self.drawn, x..x + 1);
            self.out[i] = self.out[i].saturating_add(a);
            return;
        }
        if y != self.y {
            self.flush();
            self.y = y;
        }
        wider(&mut self.used, x..x + 1);
        self.row[x] = self.row[x].saturating_add(a);
    }

    fn put(&mut self, x: i64, y: i64, a: u8) {
        if let Some(i) = self.at(x, y) {
            let x = (x - self.left) as usize;
            wider(&mut self.drawn, x..x + 1);
            self.out[i] = if self.masked { a } else { over(self.out[i], a) };
        }
    }

    fn span(&mut self, x: i64, y: i64, len: i64, a: u8, real: bool) {
        let end = (x + len).min(self.left + self.w as i64);
        let x = x.max(self.left);
        if real && a == 255 && x < end {
            if let Some(i) = self.at(x, y) {
                wider(
                    &mut self.drawn,
                    (x - self.left) as usize..(end - self.left) as usize,
                );
                self.out[i..i + (end - x) as usize].fill(255);
            }
            return;
        }
        for x in x..end {
            if real {
                self.put(x, y, a);
            } else {
                self.add(x, y, a);
            }
        }
    }

    fn one(&mut self, x: i64, y: i64, a: u8, full: u8, real: bool) {
        if full == 255 && real {
            self.put(x, y, a);
        } else {
            self.add(x, y, partial(a, full));
        }
    }

    fn some(&mut self, x: i64, y: i64, a: u8, full: u8, real: bool) {
        if full == 255 && real && !self.masked {
            self.put(x, y, a);
        } else {
            self.add(x, y, a);
        }
    }

    fn pair(&mut self, x: i64, y: i64, alphas: [u8; 2], full: u8, real: bool) {
        let direct = full == 255 && real && !self.masked;
        for (x, a) in (x..).zip(alphas) {
            let at = self.at(x, y);
            let room = self.out.len() / 8;
            match self.pairs.as_mut().filter(|p| direct && p.len() < room) {
                Some(pairs) => pairs.extend(at.filter(|_| a > 0).map(|i| (i as u32, a))),
                None => self.some(x, y, a, full, real),
            }
        }
    }

    fn row(&mut self, y: i64, t: Trapezoid, full: u8, real: bool) {
        let Trapezoid {
            mut ul,
            mut ur,
            mut ll,
            mut lr,
            ldy,
            rdy,
        } = t;
        if ul > ur {
            return;
        }
        if ll > lr {
            let (a, b) = (ul.min(ll).max(ur.min(lr)), ul.max(ll).min(ur.max(lr)));
            ll = (a + b) / 2;
            lr = ll;
        }
        if ul == ur && ll == lr {
            return;
        }
        if ul > ll {
            (ul, ll) = (ll, ul);
        }
        if ur > lr {
            (ur, lr) = (lr, ur);
        }
        let (left, right) = (ceil(ll) << 16, floor(ur) << 16);
        if left > right {
            self.slope(y, [ul, ur, ll, lr], [ldy, rdy], full, real);
            return;
        }
        if ul < left {
            match ceil(left - ul) {
                1 => {
                    let a = flat(left - ul, left - ll);
                    self.one(floor(ul), y, a, full, real);
                }
                2 => {
                    let first = left - ONE - ul;
                    let second = ll - ul - first;
                    let b = full.wrapping_sub(triangle(second, ldy));
                    self.pair(floor(ul), y, [triangle(first, ldy), b], full, real);
                }
                _ => self.slope(y, [ul, left, ll, left], [ldy, MOST], full, real),
            }
        }
        if left < right {
            let real = full == 255 && real && !self.masked;
            self.span(floor(left), y, floor(right - left), full, real);
        }
        if lr > right {
            match ceil(lr - right) {
                1 => {
                    let a = flat(ur - right, lr - right);
                    self.one(floor(right), y, a, full, real);
                }
                2 => {
                    let first = right + ONE - ur;
                    let second = lr - ur - first;
                    let a = full.wrapping_sub(triangle(first, rdy));
                    self.pair(floor(right), y, [a, triangle(second, rdy)], full, real);
                }
                _ => self.slope(y, [right, ur, right, lr], [MOST, rdy], full, real),
            }
        }
    }

    fn slope(&mut self, y: i64, sides: [i64; 4], [ldy, rdy]: [i64; 2], full: u8, real: bool) {
        let [ul, ur, ll, lr] = sides;
        let (left, right) = (floor(ul), ceil(lr));
        let len = (right - left) as usize;
        if len == 1 {
            self.one(left, y, flat(ur - ul, lr - ll), full, real);
            return;
        }
        let mut alphas = std::mem::take(&mut self.alphas);
        let mut side = std::mem::take(&mut self.side);
        alphas.clear();
        alphas.resize(len, full);
        if floor(ul) + 2 == ceil(ll) {
            let first = (floor(ul) << 16) + ONE - ul;
            let second = ll - ul - first;
            let a = full.wrapping_sub(triangle(first, ldy));
            alphas[0] = alphas[0].saturating_sub(a);
            alphas[1] = alphas[1].saturating_sub(triangle(second, ldy));
        } else {
            let from = floor(ul) << 16;
            below(&mut side, ul - from, ll - from, ldy, full);
            for (a, s) in alphas.iter_mut().zip(&side) {
                *a = a.saturating_sub(*s);
            }
        }
        if floor(ur) + 2 == ceil(lr) {
            let first = (floor(ur) << 16) + ONE - ur;
            let second = lr - ur - first;
            let b = full.wrapping_sub(triangle(second, rdy));
            alphas[len - 2] = alphas[len - 2].saturating_sub(triangle(first, rdy));
            alphas[len - 1] = alphas[len - 1].saturating_sub(b);
        } else {
            let from = floor(ur) << 16;
            above(&mut side, ur - from, lr - from, rdy, full);
            let skip = (floor(ur) - left) as usize;
            for (a, s) in alphas[skip..].iter_mut().zip(&side) {
                *a = a.saturating_sub(*s);
            }
        }
        for (x, a) in (left..).zip(&alphas) {
            self.some(x, y, *a, full, real);
        }
        (self.alphas, self.side) = (alphas, side);
    }
}

#[derive(Clone, Copy)]
struct Trapezoid {
    ul: i64,
    ur: i64,
    ll: i64,
    lr: i64,
    ldy: i64,
    rdy: i64,
}

fn flat(a: i64, b: i64) -> u8 {
    ((a + b) >> 9).min(255) as u8
}

fn triangle(a: i64, b: i64) -> u8 {
    (((a >> 11) * (a >> 11) * (b >> 11)) >> 8) as u8
}

fn partial(a: u8, full: u8) -> u8 {
    ((u32::from(a) * u32::from(full)) >> 8) as u8
}

fn height(v: i64) -> u8 {
    ((255 * v + ONE / 2) >> 16) as u8
}

fn above(out: &mut Vec<u8>, l: i64, r: i64, dy: i64, full: u8) {
    let end = ceil(r) as usize;
    out.clear();
    out.resize(end, 0);
    match end {
        0 => {}
        1 => out[0] = partial((((1 << 17) - l - r) >> 9) as u8, full),
        _ => {
            let first = ONE - l;
            let last = r - ((end as i64 - 1) << 16);
            let high = mul(first, dy);
            out[0] = (mul(first, high) >> 9) as u8;
            let mut a = (high + (dy >> 1)).min(MOST);
            for v in &mut out[1..end - 1] {
                *v = (a >> 8) as u8;
                a = (a + dy).min(MOST);
            }
            out[end - 1] = full.wrapping_sub(triangle(last, dy));
        }
    }
}

fn below(out: &mut Vec<u8>, l: i64, r: i64, dy: i64, full: u8) {
    let end = ceil(r) as usize;
    out.clear();
    out.resize(end, 0);
    match end {
        0 => {}
        1 => out[0] = partial(flat(l, r), full),
        _ => {
            let first = ONE - l;
            let last = r - ((end as i64 - 1) << 16);
            let high = mul(last, dy);
            out[end - 1] = (mul(last, high) >> 9) as u8;
            let mut a = (high + (dy >> 1)).min(MOST);
            for v in out[1..end - 1].iter_mut().rev() {
                *v = (a >> 8) as u8;
                a = (a + dy).min(MOST);
            }
            out[0] = full.wrapping_sub(triangle(first, dy));
        }
    }
}

pub(super) struct Area {
    pub left: i64,
    pub top: i64,
    pub w: u32,
    pub h: u32,
}

pub(super) fn round_out(path: &Figure) -> [i64; 4] {
    let b = path.bounds();
    let (left, top) = (b.left().floor(), b.top().floor());
    let (right, bottom) = (b.right().ceil(), b.bottom().ceil());
    [left, top, right, bottom].map(|v| v.clamp(-FAR, FAR) as i64)
}

pub(super) fn cover(
    path: &Figure,
    rule: FillRule,
    area: &Area,
    clip: curve::Sides,
    runs: bool,
    apart: bool,
) -> (Vec<u8>, Pairs) {
    let mut sheet = Sheet::new(area, area.h, apart.then(Vec::new), None);
    draw(&mut sheet, path, rule, clip, runs);
    (sheet.out, sheet.pairs.unwrap_or_default())
}

pub(super) fn scan(
    path: &Figure,
    rule: FillRule,
    area: &Area,
    clip: curve::Sides,
    mut emit: impl FnMut(Range<i64>, usize, &[u8]),
) {
    let mut sheet = Sheet::new(area, 1, None, Some(&mut emit));
    draw(&mut sheet, path, rule, clip, false);
    sheet.send();
}

fn draw(sheet: &mut Sheet, path: &Figure, rule: FillRule, clip: curve::Sides, runs: bool) {
    let [from, top, to, bottom] = round_out(path);
    sheet.masked = !runs && glyph::fits_mask((to - from) as u32, (bottom - top) as u32);
    let convex = path.is_convex();
    let mut edges = Vec::new();
    curve::parts(path, clip, !convex, |part| match part {
        Part::Line(p) => add_line(&mut edges, p),
        Part::Quad(p) => edges.extend(Edge::quad(p)),
        Part::Cubic(p) => edges.extend(Edge::cubic(p)),
    });
    if edges.is_empty() {
        return;
    }
    edges.sort_by_key(|e| (e.upper, e.x, e.dx));
    let rows = (sheet.shown.start, sheet.shown.end);
    let mut sides = [clip[0] as i64, clip[2] as i64];
    if sheet.masked {
        sides = [sides[0].max(from), sides[1].min(to)];
    }
    let sides = sides.map(|v| v << 16);
    if convex && edges.len() >= 2 {
        walk_convex(&mut edges, sheet, rows, sides);
    } else {
        let skip = path.is_dense(rows.1 - rows.0);
        let odd = rule == FillRule::EvenOdd;
        walk(&mut edges, sheet, rows, sides, odd, runs, skip);
    }
    sheet.flush();
}

fn smooth(edges: &[Edge], left: usize, right: usize, next: usize, stop: i64) -> bool {
    let shown = |i: usize| edges.get(i).filter(|e| e.upper < stop << 16);
    let (l, r) = (&edges[left], &edges[right]);
    let Some(mut a) = shown(next) else {
        return false;
    };
    if l.lower + ONE < r.lower {
        return l.smooth(a);
    }
    if l.lower > r.lower + ONE {
        return r.smooth(a);
    }
    let Some(mut b) = shown(next + 1) else {
        return false;
    };
    if b.upper_x < a.upper_x {
        (a, b) = (b, a);
    }
    l.smooth(a) && r.smooth(b)
}

fn walk_convex(edges: &mut [Edge], sheet: &mut Sheet, (_, stop): (i64, i64), [from, to]: [i64; 2]) {
    let (mut left, mut right, mut next) = (0, 1, 2);
    let mut y = edges[0].upper.max(edges[1].upper);
    loop {
        for side in [&mut left, &mut right] {
            while edges[*side].lower <= y {
                if !edges[*side].advance() {
                    if edges.get(next).is_none_or(|e| floor(e.upper) >= stop) {
                        return;
                    }
                    *side = next;
                    next += 1;
                }
            }
        }
        if floor(y) >= stop {
            return;
        }
        edges[left].go(y);
        edges[right].go(y);
        let order = |e: &Edge| (e.x, e.dx);
        if order(&edges[left]) > order(&edges[right]) {
            (left, right) = (right, left);
        }
        let mut bottom = edges[left].lower.min(edges[right].lower);
        if smooth(edges, left, right, next, stop) {
            bottom = ceil(bottom) << 16;
        }
        bottom = bottom.min(stop << 16);
        let (l, r) = (edges[left], edges[right]);
        let (mut a, mut b) = (l.x.max(from), r.x.min(to));
        if l.dx == 0 && r.dx == 0 {
            upright(sheet, y, bottom, a, b);
        } else {
            const HALF: i64 = ONE >> 5;
            const KEEP: i64 = !((ONE >> 4) - 1);
            a += HALF;
            b += HALF;
            let mut rows = ceil(bottom) - floor(y);
            let mut at = y;
            while rows > 0 {
                let last = rows == 1;
                let end = if last { bottom } else { (floor(at) + 1) << 16 };
                let high = end - at;
                let (mut c, mut d) = if high == ONE && !last {
                    (a + l.dx, b + r.dx)
                } else {
                    (a + mul(l.dx, high), b + mul(r.dx, high))
                };
                if last {
                    c = c.max(from + HALF);
                    d = d.min(to + HALF);
                }
                let t = Trapezoid {
                    ul: a & KEEP,
                    ur: b & KEEP,
                    ll: c & KEEP,
                    lr: d & KEEP,
                    ldy: l.dy,
                    rdy: r.dy,
                };
                if let Some(row) = sheet.start(floor(at)..floor(at) + 1) {
                    sheet.row(row, t, height(high), true);
                }
                (a, b, at) = (c, d, end);
                rows -= 1;
            }
            a -= HALF;
            b -= HALF;
        }
        y = bottom;
        edges[left].x = a;
        edges[right].x = b;
        edges[left].y = y;
        edges[right].y = y;
    }
}

fn upright(sheet: &mut Sheet, y: i64, bottom: i64, left: i64, right: i64) {
    let (a, b) = (ceil(left), floor(right));
    let (before, after) = ((a << 16) - left, right - (b << 16));
    let (top, end) = (ceil(y), floor(bottom));
    let (mut high, mut low) = ((top << 16) - y, bottom - (end << 16));
    if top > end {
        high -= ONE - low;
        low = 0;
    }
    let mut line = |rows: Range<i64>, part: i64, real: bool| {
        let Some(y) = sheet.start(rows) else {
            return;
        };
        let of = |v: i64| height(if real { v } else { mul(part, v) });
        if b >= a {
            for (x, side) in [(a - 1, before), (b, after)] {
                if side > 0 && real {
                    sheet.put(x, y, of(side));
                } else if side > 0 {
                    sheet.add(x, y, of(side));
                }
            }
            sheet.span(a, y, b - a, height(part), real);
        } else if right > left {
            if real {
                sheet.put(a - 1, y, of(right - left));
            } else {
                sheet.add(a - 1, y, of(right - left));
            }
        }
        sheet.finish();
    };
    if high > 0 {
        line(top - 1..top, high, false);
    }
    line(top..end, ONE, true);
    if low > 0 {
        line(end..end + 1, low, false);
    }
}

fn later(y: i64, now: i64, next: &mut i64) {
    if y > now && y < *next {
        *next = y;
    }
}

fn crosses(a: &Edge, b: &Edge) -> bool {
    a.x + a.dx > b.x + b.dx
}

#[allow(clippy::too_many_arguments)]
fn walk(
    edges: &mut [Edge],
    sheet: &mut Sheet,
    (start, stop): (i64, i64),
    [from, to]: [i64; 2],
    odd: bool,
    runs: bool,
    skip: bool,
) {
    let mut y = edges[0].upper.max(start << 16);
    let mut soon = NEVER;
    let mut active: Vec<usize> = Vec::new();
    let mut kept: Vec<usize> = Vec::new();
    let mut next = 0;
    while next < edges.len() && edges[next].upper <= y {
        edges[next].go(y);
        later(edges[next].lower, y, &mut soon);
        active.push(next);
        next += 1;
    }
    if let Some(e) = edges.get(next) {
        later(e.upper, y, &mut soon);
    }
    loop {
        let mut end = soon.min((floor(y) + 1) << 16);
        let next_stop = std::mem::replace(&mut soon, NEVER);
        let mut shift = 0;
        if (end - y) & QUARTER != 0 {
            shift = 2;
            end = y + QUARTER;
        } else if (end - y) & (ONE >> 1) != 0 {
            shift = 1;
        }
        let still = |i: &usize| edges[*i].upright();
        let whole = floor(next_stop.min(stop << 16)) << 16;
        if y & (ONE - 1) == 0 && whole > end && active.iter().all(still) {
            end = whole;
        }
        let full = height((end - y).min(ONE));
        let row = sheet.start(floor(y)..ceil(end));
        let mut winding = 0;
        let mut inside = false;
        let mut most = from;
        let mut before = floor(from);
        let (mut left, mut left_dy, mut opened) = (from, 0, None::<usize>);
        kept.clear();
        let mut sorted = true;
        for k in 0..active.len() {
            let i = active[k];
            winding += edges[i].winding;
            let was = inside;
            inside = if odd { winding & 1 != 0 } else { winding != 0 };
            if was && !inside {
                let right = edges[i].x.min(to);
                edges[i].step(end, shift);
                let l = opened.map_or(from, |l| edges[l].x);
                let e = edges[i];
                let t = Trapezoid {
                    ul: left,
                    ur: right,
                    ll: l.max(from),
                    lr: e.x.min(to),
                    ldy: left_dy,
                    rdy: e.dy,
                };
                let close = before > floor(left)
                    || before > floor(l)
                    || active.get(k + 1).is_some_and(|n| {
                        let n = &edges[*n];
                        e.x + ONE >= n.x - n.dx.abs()
                    });
                if let Some(row) = row {
                    sheet.row(row, t, full, !(runs || close));
                }
                before = ceil(right.max(e.x));
            } else {
                if inside && !was {
                    left = edges[i].x.max(from);
                    left_dy = edges[i].dy;
                    opened = Some(i);
                }
                edges[i].step(end, shift);
            }
            while edges[i].lower <= end && edges[i].curved() {
                edges[i].hold();
                if !edges[i].advance() {
                    break;
                }
            }
            if edges[i].lower <= end {
                continue;
            }
            later(edges[i].lower, end, &mut soon);
            let x = edges[i].x;
            let mut place = kept.len();
            if x >= most {
                most = x;
            } else if skip {
                sorted = false;
            } else {
                place = kept.partition_point(|k| edges[*k].x <= x);
            }
            kept.insert(place, i);
            if !skip && place > 0 && crosses(&edges[kept[place - 1]], &edges[i]) {
                soon = end + QUARTER;
            }
        }
        if !sorted {
            kept.sort_by_key(|k| edges[*k].x);
        }
        if inside {
            let l = opened.map_or(from, |l| edges[l].x);
            let t = Trapezoid {
                ul: left,
                ur: to,
                ll: l.max(from),
                lr: to,
                ldy: left_dy,
                rdy: 0,
            };
            if let Some(row) = row {
                sheet.row(row, t, full, !runs);
            }
        }
        if row.is_some() {
            sheet.finish();
        }
        std::mem::swap(&mut active, &mut kept);
        y = end;
        if y >= stop << 16 {
            return;
        }
        let new = next;
        while next < edges.len() && edges[next].upper <= y {
            next += 1;
        }
        insert(edges, &mut active, &mut kept, new..next, y, &mut soon);
        if let Some(e) = edges.get(next) {
            later(e.upper, y, &mut soon);
        }
        if active.is_empty() && next == edges.len() {
            return;
        }
    }
}

fn insert(
    edges: &[Edge],
    active: &mut Vec<usize>,
    merged: &mut Vec<usize>,
    new: std::ops::Range<usize>,
    y: i64,
    soon: &mut i64,
) {
    let Some(first) = edges[new.clone()].first().map(|e| e.x) else {
        return;
    };
    let place = active.partition_point(|i| edges[*i].x <= first);
    let sorted = place == active.len();
    merged.clear();
    let mut rest = active.iter().copied().peekable();
    merged.extend(rest.by_ref().take(place));
    for i in new {
        let e = &edges[i];
        while let Some(before) = rest.next_if(|k| edges[*k].x < e.x) {
            merged.push(before);
        }
        let after = rest.peek().copied().unwrap_or(i + 1);
        let meets = merged.last().is_some_and(|k| crosses(&edges[*k], e))
            || !sorted && edges.get(after).is_some_and(|n| crosses(e, n));
        if meets {
            *soon = y + QUARTER;
        }
        later(e.lower, y, soon);
        merged.push(i);
    }
    merged.extend(rest);
    std::mem::swap(active, merged);
}
