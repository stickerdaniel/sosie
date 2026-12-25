use tiny_skia::{Path, PathBuilder, PathSegment};

type Point = (f32, f32);
type Fixed = [i64; 2];

const ONE: i64 = 1 << 16;
const MAX_SHIFT: u32 = 6;

fn dot8(p: Point) -> Fixed {
    [p.0, p.1].map(|v| (v * 256.0).floor() as i64)
}

fn snap(y: i64) -> i64 {
    (y + (ONE >> 3)) >> 14 << 14
}

fn dot6(v: i64) -> i64 {
    v >> 10
}

fn shift(dx: i64, dy: i64) -> u32 {
    let (dx, dy) = (dx.abs(), dy.abs());
    let distance = dx.max(dy) + dx.min(dy) / 2;
    (u64::BITS - (((distance + 16) >> 5) as u64).leading_zeros()) >> 1
}

fn slope(from: Fixed, to: Fixed) -> Option<i64> {
    let dy = dot6(to[1] - from[1]);
    (dy != 0).then(|| (dot6(to[0] - from[0]) << 16) / dy)
}

pub(super) fn flatten(path: &Path, convex: bool) -> Option<Path> {
    let carry = !convex;
    let mut out = PathBuilder::new();
    let mut last = (0.0, 0.0);
    let row = |y: f32| (y * 4.0 + 0.5).floor() / 4.0;
    for segment in path.segments() {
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

pub(super) fn convex(path: &Path) -> bool {
    let contours = path
        .segments()
        .filter(|s| matches!(s, PathSegment::MoveTo(_)));
    let mut p: Vec<Point> = path.points().iter().map(|p| (p.x, p.y)).collect();
    p.dedup();
    if contours.count() != 1 || p.len() < 3 {
        return false;
    }
    let turns = |sides: &[Point], axis: fn(&Point) -> f32| {
        let signs: Vec<bool> = sides
            .iter()
            .map(axis)
            .filter(|v| *v != 0.0)
            .map(|v| v > 0.0)
            .collect();
        signs.windows(2).filter(|s| s[0] != s[1]).count()
    };
    let side = |a: Point, b: Point| (b.0 - a.0, b.1 - a.1);
    let mut sides: Vec<Point> = p.windows(2).map(|w| side(w[0], w[1])).collect();
    sides.push(side(p[p.len() - 1], p[0]));
    sides.retain(|s| *s != (0.0, 0.0));
    let mut bends = (0..sides.len()).map(|i| {
        let (a, b) = (sides[i], sides[(i + 1) % sides.len()]);
        a.0 * b.1 - a.1 * b.0
    });
    let one_way = bends.clone().all(|v| v >= 0.0) || bends.all(|v| v <= 0.0);
    one_way && turns(&sides, |s| s.0) <= 2 && turns(&sides, |s| s.1) <= 2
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

fn from_line(a: i64, b: i64, c: i64, d: i64) -> i64 {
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
