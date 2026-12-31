// Adapted from xeet (github.com/rauchg/xeet) at 095ba15, Apache-2.0; changes are listed in NOTICE.

use super::curve::{self, Figure};
use super::svg;
use crate::display::{Corner, Radii, Rect, Shape};
use std::f32::consts::FRAC_1_SQRT_2;
use tiny_skia::{Path, PathBuilder, PathSegment, Rect as SkRect, Transform};

const CONIC_TOLERANCE: f32 = 0.25;
const MAX_LEVEL: u32 = 5;

pub(crate) fn scale_radii(w: f32, h: f32, r: Radii) -> Radii {
    let r = r.map(|v| v.max(0.0));
    let f = [
        (r.tl.x + r.tr.x, w),
        (r.bl.x + r.br.x, w),
        (r.tl.y + r.bl.y, h),
        (r.tr.y + r.br.y, h),
    ]
    .into_iter()
    .filter(|&(sum, len)| sum > len && sum > 0.0)
    .fold(1.0_f32, |f, (sum, len)| f.min(len / sum));
    r.map(|v| v * f)
}

#[derive(Clone, Copy, PartialEq)]
enum Contour {
    Filled,
    Ring,
    Stroked,
}

pub(super) fn path(shape: &Shape) -> Option<Figure> {
    contour(shape, Contour::Filled)
}

fn contour(shape: &Shape, kind: Contour) -> Option<Figure> {
    let rect = shape.rect;
    if !rect.w.is_finite() || !rect.h.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    round_rect(rect, scale_radii(rect.w, rect.h, shape.radii), kind)
}

pub(super) fn ring(outer: &Shape, inner: &Shape) -> Option<Figure> {
    let width = inner.rect.x - outer.rect.x;
    let Radii { tl, tr, br, bl } = outer.radii;
    let stroked = [tl, tr, br, bl]
        .iter()
        .all(|c| c.x == c.y && (c.x == 0.0 || c.x >= width));
    let kind = if stroked {
        Contour::Stroked
    } else {
        Contour::Ring
    };
    if stroked && outer.radii != Radii::default() && outer.rect.w > width && outer.rect.h > width {
        let r = outer.rect;
        let half = width * 0.5;
        let fitted = scale_radii(r.w, r.h, outer.radii);
        let sides = [r.x + half, r.y + half, r.x + r.w - half, r.y + r.h - half];
        let radii = [fitted.tl, fitted.tr, fitted.br, fitted.bl].map(|c| (c.x - half).max(0.0));
        return svg::border(sides, radii, width);
    }
    let mut p = PathBuilder::new();
    let outer = contour(outer, kind)?;
    p.push_path(&outer);
    if let Some(inner) = contour(inner, kind) {
        p.push_path(&inner);
    }
    p.finish().map(Figure::from)
}

fn round(c: Corner) -> bool {
    c.x > 0.0 && c.y > 0.0
}

fn square(c: Corner) -> Corner {
    if round(c) {
        c
    } else {
        Corner::default()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Conic {
    pub points: [(f32, f32); 3],
    pub weight: f32,
}

impl Conic {
    fn miss(&self) -> f32 {
        let [a, b, c] = self.points;
        let less = self.weight - 1.0;
        let bend = less / (4.0 * (2.0 + less));
        let x = bend * (a.0 - 2.0 * b.0 + c.0);
        let y = bend * (a.1 - 2.0 * b.1 + c.1);
        (x * x + y * y).sqrt()
    }

    fn halves(self) -> [Conic; 2] {
        let ([a, b, c], w) = (self.points, self.weight);
        let k = 1.0 / (1.0 + w);
        let bent = (b.0 * w, b.1 * w);
        let sum = |a: (f32, f32), b: (f32, f32)| (a.0 + b.0, a.1 + b.1);
        let times = |a: (f32, f32), k: f32| (a.0 * k, a.1 * k);
        let mut left = times(sum(a, bent), k);
        let mut right = times(sum(bent, c), k);
        let mut middle = times(times(sum(sum(a, times(bent, 2.0)), c), k), 0.5);
        if between(a.1, b.1, c.1) {
            if !between(a.1, middle.1, c.1) {
                let first = (middle.1 - a.1).abs() < (middle.1 - c.1).abs();
                middle.1 = if first { a.1 } else { c.1 };
            }
            if !between(a.1, left.1, middle.1) {
                left.1 = a.1;
            }
            if !between(middle.1, right.1, c.1) {
                right.1 = c.1;
            }
        }
        let weight = (0.5 + w * 0.5).sqrt();
        [[a, left, middle], [middle, right, c]].map(|points| Conic { points, weight })
    }

    pub fn quads(self) -> Vec<[(f32, f32); 2]> {
        let mut miss = self.miss();
        let mut parts = vec![self];
        while miss > CONIC_TOLERANCE && parts.len() < 1 << MAX_LEVEL {
            miss *= 0.25;
            parts = parts.into_iter().flat_map(Conic::halves).collect();
        }
        let ends = |part: Conic| [part.points[1], part.points[2]];
        parts.into_iter().map(ends).collect()
    }

    pub fn fill(self, p: &mut PathBuilder) {
        for [bend, end] in self.quads() {
            p.quad_to(bend.0, bend.1, end.0, end.1);
        }
    }

    fn stroke(self, p: &mut PathBuilder, level: u32) {
        if level == 0 || self.miss() <= CONIC_TOLERANCE {
            let [_, bend, end] = self.points;
            p.quad_to(bend.0, bend.1, end.0, end.1);
        } else {
            for half in self.halves() {
                half.stroke(p, level - 1);
            }
        }
    }
}

fn between(from: f32, at: f32, to: f32) -> bool {
    (from - at) * (to - at) <= 0.0
}

pub(crate) fn scale_rect(r: Rect, dpr: f32) -> Rect {
    Rect {
        x: r.x * dpr,
        y: r.y * dpr,
        w: r.w * dpr,
        h: r.h * dpr,
    }
}

pub(crate) fn icon(d: &str, place: Transform, dpr: f32) -> Vec<Vec<[f32; 2]>> {
    let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
    let place = place.post_scale(dpr, dpr);
    let path = svg::icon(d, place);
    let lines = path.and_then(|p| curve::flatten(&p));
    for segment in lines.iter().flat_map(Path::segments) {
        match segment {
            PathSegment::MoveTo(p) => out.push(vec![[p.x / dpr, p.y / dpr]]),
            PathSegment::LineTo(p) => {
                if let Some(contour) = out.last_mut() {
                    contour.push([p.x / dpr, p.y / dpr]);
                }
            }
            _ => {}
        }
    }
    out
}

pub(super) fn polygons(polygons: &[Vec<[f32; 2]>], dpr: f32) -> Option<Figure> {
    let mut p = PathBuilder::new();
    for points in polygons.iter().filter(|points| points.len() >= 3) {
        let mut device = points.iter().map(|&[x, y]| (x * dpr, y * dpr));
        let (x, y) = device.next()?;
        p.move_to(x, y);
        for (x, y) in device {
            p.line_to(x, y);
        }
        p.close();
    }
    p.finish().map(Figure::from)
}

pub(super) fn rect_path(r: Rect) -> Option<Figure> {
    SkRect::from_xywh(r.x, r.y, r.w, r.h).map(|r| PathBuilder::from_rect(r).into())
}

fn round_rect(r: Rect, radii: Radii, kind: Contour) -> Option<Figure> {
    let radii = Radii {
        tl: square(radii.tl),
        tr: square(radii.tr),
        br: square(radii.br),
        bl: square(radii.bl),
    };
    if radii == Radii::default() {
        return rect_path(r);
    }
    let (l, t, rr, b) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let Radii { tl, tr, br, bl } = radii;
    let mut p = PathBuilder::new();
    p.move_to(l + tl.x, t);
    for [from, corner, to] in [
        [(rr - tr.x, t), (rr, t), (rr, t + tr.y)],
        [(rr, b - br.y), (rr, b), (rr - br.x, b)],
        [(l + bl.x, b), (l, b), (l, b - bl.y)],
        [(l, t + tl.y), (l, t), (l + tl.x, t)],
    ] {
        p.line_to(from.0, from.1);
        if from != to {
            let arc = Conic {
                points: [from, corner, to],
                weight: FRAC_1_SQRT_2,
            };
            match kind {
                Contour::Stroked => arc.stroke(&mut p, MAX_LEVEL),
                _ => arc.fill(&mut p),
            }
        }
    }
    p.close();
    Some(Figure::new(p.finish()?, kind == Contour::Filled))
}
