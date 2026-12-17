// Adapted from xeet (github.com/rauchg/xeet) at 095ba15, Apache-2.0; changes are listed in NOTICE.

use crate::display::{Corner, Radii, Rect, Shape};
use tiny_skia::{Path, PathBuilder, Rect as SkRect};

pub(crate) const KAPPA: f32 = 0.552_284_8;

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

pub(crate) fn path(shape: &Shape) -> Option<Path> {
    let rect = shape.rect;
    if !rect.w.is_finite() || !rect.h.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    round_rect(rect, scale_radii(rect.w, rect.h, shape.radii))
}

pub(crate) fn open_left_ring(r: Rect, tr: Corner, br: Corner, width: f32) -> Option<Path> {
    if !r.w.is_finite() || !r.h.is_finite() || r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let (l, t, rr, b) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let (it, ib, irr) = (t + width, b - width, rr - width);
    if irr <= l || ib <= it {
        return round_rect(
            r,
            Radii {
                tr,
                br,
                ..Radii::default()
            },
        );
    }
    let inset = |c: Corner| c.map(|v| (v - width).max(0.0));
    let (itr, ibr) = (inset(tr), inset(br));
    let mut p = PathBuilder::new();
    p.move_to(l, t);
    top_right(&mut p, rr, t, tr);
    bottom_right(&mut p, rr, b, br);
    p.line_to(l, b);
    p.line_to(l, ib);
    p.line_to(irr - ibr.x, ib);
    if round(ibr) {
        let (kx, ky) = (ibr.x * KAPPA, ibr.y * KAPPA);
        p.cubic_to(irr - ibr.x + kx, ib, irr, ib - ibr.y + ky, irr, ib - ibr.y);
    }
    p.line_to(irr, it + itr.y);
    if round(itr) {
        let (kx, ky) = (itr.x * KAPPA, itr.y * KAPPA);
        p.cubic_to(irr, it + itr.y - ky, irr - itr.x + kx, it, irr - itr.x, it);
    }
    p.line_to(l, it);
    p.close();
    p.finish()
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

fn top_right(p: &mut PathBuilder, rr: f32, t: f32, c: Corner) {
    p.line_to(rr - c.x, t);
    if round(c) {
        let (kx, ky) = (c.x * KAPPA, c.y * KAPPA);
        p.cubic_to(rr - c.x + kx, t, rr, t + c.y - ky, rr, t + c.y);
    }
}

fn bottom_right(p: &mut PathBuilder, rr: f32, b: f32, c: Corner) {
    p.line_to(rr, b - c.y);
    if round(c) {
        let (kx, ky) = (c.x * KAPPA, c.y * KAPPA);
        p.cubic_to(rr, b - c.y + ky, rr - c.x + kx, b, rr - c.x, b);
    }
}

pub(crate) fn scale_rect(r: Rect, dpr: f32) -> Rect {
    Rect {
        x: r.x * dpr,
        y: r.y * dpr,
        w: r.w * dpr,
        h: r.h * dpr,
    }
}

pub(crate) fn polygons(polygons: &[Vec<[f32; 2]>], dpr: f32) -> Option<Path> {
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
    p.finish()
}

pub(crate) fn rect_path(r: Rect) -> Option<Path> {
    SkRect::from_xywh(r.x, r.y, r.w, r.h).map(PathBuilder::from_rect)
}

fn round_rect(r: Rect, radii: Radii) -> Option<Path> {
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
    let (tl, bl) = (radii.tl, radii.bl);
    let mut p = PathBuilder::new();
    p.move_to(l + tl.x, t);
    top_right(&mut p, rr, t, radii.tr);
    bottom_right(&mut p, rr, b, radii.br);
    p.line_to(l + bl.x, b);
    if round(bl) {
        let (kx, ky) = (bl.x * KAPPA, bl.y * KAPPA);
        p.cubic_to(l + bl.x - kx, b, l, b - bl.y + ky, l, b - bl.y);
    }
    p.line_to(l, t + tl.y);
    if round(tl) {
        let (kx, ky) = (tl.x * KAPPA, tl.y * KAPPA);
        p.cubic_to(l, t + tl.y - ky, l + tl.x - kx, t, l + tl.x, t);
    }
    p.close();
    p.finish()
}
