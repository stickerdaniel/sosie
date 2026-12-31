use super::canvas::Budget;
use super::outline::{Outline, Piece};
use crate::paint::curve::{split, turned, Point, Sides};
use crate::paint::shapes::Conic;
use crate::paint::ImageError;
use std::f32::consts::PI;
use tiny_skia::LineCap;

const HALF: i64 = 1 << 15;
const LONGEST: i64 = 511 << 6;
const MAX_QUAD_SHIFT: u32 = 5;
const MAX_CUBIC_SHIFT: u32 = 9;

type Done = Result<(), ImageError>;

pub(super) struct Window {
    pub sides: Sides,
    pub step_work: u64,
}

pub(super) struct Dot {
    pub at: (i64, i64),
    pub alpha: u32,
    pub paired: bool,
}

pub(super) fn trace(
    path: &Outline,
    cap: LineCap,
    window: &Window,
    budget: &mut Budget,
    mut dot: impl FnMut(Dot),
) -> Done {
    budget.spend(path.len() as u64)?;
    let [left, top, right, bottom] = window.sides;
    let reach = [left - 1.0, top - 1.0, right + 1.0, bottom + 1.0];
    let mut line = |p: [Point; 2]| {
        budget.spend(1)?;
        cut(p, reach).map_or(Ok(()), |p| walk(p.map(dot6), window, budget, &mut dot))
    };
    let (mut first, mut last) = ((0.0, 0.0), (0.0, 0.0));
    let mut opens = false;
    let mut pieces = path.pieces().peekable();
    while let Some(piece) = pieces.next() {
        let next = pieces.peek();
        let ends = matches!(next, None | Some(Piece::Move(_) | Piece::Close));
        let at = |p: tiny_skia::Point| (p.x, p.y);
        let start = match piece {
            Piece::Move(p) => {
                (first, last, opens) = (at(p), at(p), true);
                continue;
            }
            Piece::Line(p) => {
                let p = capped([last, at(p)], cap, opens, ends);
                line(p)?;
                last = p[1];
                p[0]
            }
            Piece::Quad(a, p) => {
                let p = capped([last, at(a), at(p)], cap, opens, ends);
                if seen(&p, reach) {
                    quad(p, &mut line)?;
                }
                last = p[2];
                p[0]
            }
            Piece::Conic(a, p, weight) => {
                let points = capped([last, at(a), at(p)], cap, opens, ends);
                if seen(&points, reach) {
                    let mut from = points[0];
                    for [a, p] in (Conic { points, weight }).quads() {
                        quad([from, a, p], &mut line)?;
                        from = p;
                    }
                }
                last = points[2];
                points[0]
            }
            Piece::Cubic(a, b, p) => {
                let p = capped([last, at(a), at(b), at(p)], cap, opens, ends);
                if seen(&p, reach) {
                    cubic(p, &mut line)?;
                }
                last = p[3];
                p[0]
            }
            Piece::Close => {
                line(capped([last, first], cap, opens, opens && ends))?;
                last = first;
                first
            }
        };
        if opens {
            first = start;
        }
        opens = false;
    }
    Ok(())
}

fn dot6((x, y): Point) -> [i64; 2] {
    [x, y].map(|v| (v * 64.0) as i64)
}

fn capped<const N: usize>(mut p: [Point; N], cap: LineCap, opens: bool, ends: bool) -> [Point; N] {
    let out = match cap {
        LineCap::Butt => return p,
        LineCap::Round => PI / 8.0,
        LineCap::Square => 0.5,
    };
    if opens {
        extend(&mut p, out);
    }
    if ends {
        p.reverse();
        extend(&mut p, -out);
        p.reverse();
    }
    p
}

fn extend<const N: usize>(p: &mut [Point; N], out: f32) {
    let start = p[0];
    let next = p.iter().position(|q| *q != start);
    let along = next.map_or((f64::from(out), 0.0), |next| {
        let (x, y) = (start.0 - p[next].0, start.1 - p[next].1);
        let (x, y) = (f64::from(x), f64::from(y));
        let scale = f64::from(out.abs()) / (x * x + y * y).sqrt();
        (x * scale, y * scale)
    });
    for q in &mut p[..next.unwrap_or(1)] {
        *q = (q.0 + along.0 as f32, q.1 + along.1 as f32);
    }
}

fn seen(p: &[Point], [left, top, right, bottom]: Sides) -> bool {
    p.iter().any(|p| p.0 > left)
        && p.iter().any(|p| p.0 < right)
        && p.iter().any(|p| p.1 > top)
        && p.iter().any(|p| p.1 < bottom)
}

fn quad(p: [Point; 3], line: impl FnMut([Point; 2]) -> Done) -> Done {
    let [a, b, c] = p.map(|p| [p.0, p.1]);
    let far = [0, 1].map(|k| ((a[k] + c[k]) * 0.5 - b[k]).abs().ceil() as u32);
    let far = far[0].max(far[1]).saturating_add(far[0].min(far[1]) / 2);
    let shift = ((33 - far.leading_zeros()) >> 1).min(MAX_QUAD_SHIFT);
    let bend = [0, 1].map(|k| (a[k], 2.0 * (b[k] - a[k]), a[k] - 2.0 * b[k] + c[k]));
    let at = |t: f32| bend.map(|(c, b, a)| (a * t + b) * t + c);
    curve((p[0], p[2]), shift, at, line)
}

fn cubic(p: [Point; 4], mut line: impl FnMut([Point; 2]) -> Done) -> Done {
    let mut rest = p;
    let mut from = 0.0;
    for t in if tame(&p) { Vec::new() } else { bends(&p) } {
        let (part, after) = split(rest, ((t - from) / (1.0 - from)) as f32);
        smooth(part, &mut line)?;
        (rest, from) = (after, t);
    }
    smooth(rest, line)
}

fn tame(p: &[Point; 4]) -> bool {
    let wide = |a: Point, at: Point, b: Point| {
        (a.0 - at.0) * (b.0 - at.0) + (a.1 - at.1) * (b.1 - at.1) >= 0.0
    };
    wide(p[1], p[0], p[3])
        && wide(p[2], p[0], p[3])
        && wide(p[1], p[3], p[0])
        && wide(p[2], p[3], p[0])
}

fn bends(p: &[Point; 4]) -> Vec<f64> {
    let mut sum = [0.0; 4];
    for p in [p.map(|p| p.0), p.map(|p| p.1)] {
        let [p0, p1, p2, p3] = p.map(f64::from);
        let (a, b, c) = (p1 - p0, p2 - 2.0 * p1 + p0, p3 + 3.0 * (p1 - p2) - p0);
        let own = [c * c, 3.0 * b * c, 2.0 * b * b + c * a, a * b];
        sum = [0, 1, 2, 3].map(|k| sum[k] + own[k]);
    }
    let [a, b, c, d] = sum;
    let at = |t: f64| ((a * t + b) * t + c) * t + d;
    let root = (b * b - 3.0 * a * c).sqrt();
    let turns = [(-b - root) / (3.0 * a), (-b + root) / (3.0 * a)];
    let turns = turns.into_iter().filter(|t| *t > 0.0 && *t < 1.0);
    let ends: Vec<f64> = [0.0].into_iter().chain(turns).chain([1.0]).collect();
    let within = ends.windows(2).filter(|e| at(e[0]) * at(e[1]) < 0.0);
    within
        .map(|e| {
            let (mut low, mut high) = (e[0], e[1]);
            for _ in 0..40 {
                let t = (low + high) / 2.0;
                if at(low) * at(t) > 0.0 {
                    low = t;
                } else {
                    high = t;
                }
            }
            low
        })
        .collect()
}

fn smooth(p: [Point; 4], line: impl FnMut([Point; 2]) -> Done) -> Done {
    let [a, b, c, d] = p.map(|p| [p.0, p.1]);
    let third = |near: f32, far: f32| 1.0 / 3.0 * far + 2.0 / 3.0 * near;
    let far = [0, 1].map(|k| {
        let (one, two) = (b[k] - third(a[k], d[k]), c[k] - third(d[k], a[k]));
        one.abs().max(two.abs())
    });
    let far = far[0].max(far[1]);
    let fits = |shift: &u32| far < (1 << (2 * shift)) as f32 / 8.0;
    let shift = (0..MAX_CUBIC_SHIFT).find(fits).unwrap_or(MAX_CUBIC_SHIFT);
    let bend = [0, 1].map(|k| {
        let two = 3.0 * (c[k] - 2.0 * b[k] + a[k]);
        (
            a[k],
            3.0 * (b[k] - a[k]),
            two,
            d[k] + 3.0 * (b[k] - c[k]) - a[k],
        )
    });
    let at = |t: f32| bend.map(|(d, c, b, a)| ((a * t + b) * t + c) * t + d);
    curve((p[0], p[3]), shift, at, line)
}

fn curve(
    (from, to): (Point, Point),
    shift: u32,
    at: impl Fn(f32) -> [f32; 2],
    mut line: impl FnMut([Point; 2]) -> Done,
) -> Done {
    let step = 1.0 / (1 << shift) as f32;
    let mut last = from;
    for k in 1..1 << shift {
        let [x, y] = at(k as f32 * step);
        line([last, (x, y)])?;
        last = (x, y);
    }
    line([last, to])
}

fn cut(line: [Point; 2], [left, top, right, bottom]: Sides) -> Option<[Point; 2]> {
    let finite = line.iter().all(|p| p.0.is_finite() && p.1.is_finite());
    let line = finite.then(|| cut_rows(line, top, bottom))??;
    Some(cut_rows(line.map(turned), left, right)?.map(turned))
}

fn cut_rows(line: [Point; 2], top: f32, bottom: f32) -> Option<[Point; 2]> {
    let [a, b] = line.map(|p| (f64::from(p.0), f64::from(p.1)));
    if a.1.max(b.1) <= f64::from(top) || a.1.min(b.1) >= f64::from(bottom) {
        return None;
    }
    Some(line.map(|p| {
        let y = p.1.clamp(top, bottom);
        if y == p.1 {
            return p;
        }
        let x = a.0 + (f64::from(y) - a.1) * (b.0 - a.0) / (b.1 - a.1);
        (x.clamp(a.0.min(b.0), a.0.max(b.0)) as f32, y)
    }))
}

fn walk(
    [a, b]: [[i64; 2]; 2],
    window: &Window,
    budget: &mut Budget,
    dot: &mut impl FnMut(Dot),
) -> Done {
    let far = [0, 1].map(|k| (b[k] - a[k]).abs());
    if far[0].max(far[1]) > LONGEST {
        let half = [0, 1].map(|k| (a[k] >> 1) + (b[k] >> 1));
        walk([a, half], window, budget, dot)?;
        return walk([half, b], window, budget, dot);
    }
    if far == [0, 0] {
        return Ok(());
    }
    let along = usize::from(far[0] <= far[1]);
    let across = 1 - along;
    let (a, b) = if a[along] > b[along] { (b, a) } else { (a, b) };
    let (from, to) = (a[along], b[along]);
    let (first, last) = (from >> 6, (to + 63) >> 6);
    let slope = ((b[across] - a[across]) << 16) / (to - from);
    let start = (a[across] << 10) + ((slope * (32 - (from & 63)) + 32) >> 6);
    let sides = window.sides.map(|v| v as i64);
    let shown = first.max(sides[along])..last.min(sides[along + 2]);
    budget.spend(window.step_work * (shown.end - shown.start).max(0) as u64)?;
    let ends = [shown.start, shown.end - 1].map(|u| start + slope * (u - first));
    let above = ((ends[0].min(ends[1]) - HALF) >> 16) - 1;
    let below = -((-ends[0].max(ends[1]) - HALF) >> 16) + 1;
    let paired = far[across] > 0 && sides[across] <= above && below <= sides[across + 2];
    for u in shown {
        let v = start + slope * (u - first) + HALF;
        let long = to.min((u + 1) << 6) - from.max(u << 6);
        let near = (v >> 8) & 255;
        for (v, share) in [((v >> 16) - 1, 255 - near), (v >> 16, near)] {
            let [x, y] = if along == 0 { [u, v] } else { [v, u] };
            let shown = (sides[across]..sides[across + 2]).contains(&v);
            let alpha = (share * long) >> 6;
            if shown && (alpha > 0 || paired) {
                dot(Dot {
                    at: (x, y),
                    alpha: alpha as u32,
                    paired,
                });
            }
        }
    }
    Ok(())
}
