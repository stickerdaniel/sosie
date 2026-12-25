// Adapted from xeet (github.com/rauchg/xeet) at 095ba15, Apache-2.0; changes are listed in NOTICE.

use super::coverage;
use crate::color::Rgba;
use crate::fonts::{Face, FaceId, Fonts, Synthetic};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::MetadataProvider as _;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::{FillRule, Path, PathBuilder, PathSegment, Point, Stroke, Transform};

#[derive(Debug)]
pub(crate) struct Bitmap {
    pub w: u32,
    pub h: u32,
    pub left: i32,
    pub top: i32,
    pub data: Vec<u8>,
}

impl Bitmap {
    fn bytes(&self) -> usize {
        self.data.len() + std::mem::size_of::<Bitmap>()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    face: u16,
    glyph: u32,
    size: u32,
    stretch: u32,
    style: Synthetic,
    outline: u32,
    fx: u8,
}

pub(crate) const MAX_SIZE: f32 = 1024.0;
const SUBPIXEL: f32 = 4.0;

pub(crate) fn quantize(v: f32) -> f32 {
    if v.is_finite() {
        (v * SUBPIXEL).round() / SUBPIXEL
    } else {
        v
    }
}

fn subpixel(v: f32) -> u8 {
    let f = v - v.floor();
    (f * SUBPIXEL).round() as u8 % SUBPIXEL as u8
}

const CACHE_BYTES: usize = 12 << 20;

struct Cache {
    map: HashMap<Key, Arc<Bitmap>>,
    bytes: usize,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(Cache {
            map: HashMap::new(),
            bytes: 0,
        })
    })
}

pub(crate) fn bitmap(
    face: &Face,
    style: Synthetic,
    glyph: u32,
    size: f32,
    scale: f32,
    stretch: f32,
    xq: f32,
) -> Option<Arc<Bitmap>> {
    if !size.is_finite() || size <= 0.0 || !xq.is_finite() || !stretch.is_finite() || stretch <= 0.0
    {
        return None;
    }
    let key = Key {
        face: face.id,
        glyph,
        size: (size * 64.0).round().clamp(1.0, u32::MAX as f32) as u32,
        stretch: (stretch * 65536.0).round().clamp(1.0, u32::MAX as f32) as u32,
        style,
        outline: (style.outline(size / scale) * scale * 65536.0).round() as u32,
        fx: subpixel(xq),
    };
    {
        let cache = cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = cache.map.get(&key) {
            return Some(b.clone());
        }
    }
    let bmp = Arc::new(rasterize(
        face,
        style,
        glyph,
        key.size as f32 / 64.0,
        scale,
        key.stretch as f32 / 65536.0,
        key.fx as f32 / SUBPIXEL,
    )?);
    let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
    if cache.bytes + bmp.bytes() > CACHE_BYTES {
        cache.map.clear();
        cache.bytes = 0;
    }
    cache.bytes += bmp.bytes();
    cache.map.insert(key, bmp.clone());
    Some(bmp)
}

pub(crate) fn outline_path(face: &Face, style: Synthetic, glyph: u32, size: f32) -> Option<Path> {
    outline(face, style, glyph, size, 1.0)
}

fn outline(face: &Face, style: Synthetic, glyph: u32, size: f32, scale: f32) -> Option<Path> {
    let mut pen = Pen::new();
    let drawn = draw(face, style, glyph, size, scale, &mut pen).and_then(|()| pen.finish());
    if drawn.is_some() {
        return drawn;
    }
    if glyph == 0 {
        return synthetic_notdef(&face.font_ref(), size);
    }
    None
}

fn draw(
    face: &Face,
    style: Synthetic,
    glyph: u32,
    size: f32,
    scale: f32,
    pen: &mut impl OutlinePen,
) -> Option<()> {
    let font = face.font_ref();
    let glyph = font.outline_glyphs().get(skrifa::GlyphId::new(glyph))?;
    let at = |size| DrawSettings::unhinted(Size::new(size), LocationRef::default());
    let (width, slant) = (style.outline(size / scale), style.slant());
    if width == 0.0 && slant == 0.0 {
        return glyph.draw(at(size), pen).ok().map(|_| ());
    }
    let mut raw = Pen {
        exact: true,
        ..Pen::new()
    };
    glyph.draw(at(size), &mut raw).ok()?;
    let local =
        Transform::from_row(1.0, 0.0, -slant, 1.0, 0.0, 0.0).post_scale(1.0 / scale, 1.0 / scale);
    let mut path = raw.finish()?.transform(local)?;
    if width > 0.0 {
        path = embolden(&path, width, (MAX_SIZE * scale / size).min(1.0))?;
    }
    for segment in path
        .transform(Transform::from_scale(scale, scale))?
        .segments()
    {
        match segment {
            PathSegment::MoveTo(p) => pen.move_to(p.x, -p.y),
            PathSegment::LineTo(p) => pen.line_to(p.x, -p.y),
            PathSegment::QuadTo(c, p) => pen.quad_to(c.x, -c.y, p.x, -p.y),
            PathSegment::CubicTo(a, b, p) => pen.curve_to(a.x, -a.y, b.x, -b.y, p.x, -p.y),
            PathSegment::Close => pen.close(),
        }
    }
    Some(())
}

fn embolden(path: &Path, width: f32, resolution: f32) -> Option<Path> {
    let stroke = Stroke {
        width,
        ..Stroke::default()
    };
    let mut out = PathBuilder::new();
    out.push_path(&path.stroke(&stroke, resolution)?);
    out.push_path(&clockwise(path)?);
    out.finish()
}

fn end(segment: &PathSegment) -> Point {
    match *segment {
        PathSegment::MoveTo(p)
        | PathSegment::LineTo(p)
        | PathSegment::QuadTo(_, p)
        | PathSegment::CubicTo(_, _, p) => p,
        PathSegment::Close => Point::zero(),
    }
}

fn clockwise(path: &Path) -> Option<Path> {
    let segments: Vec<PathSegment> = path
        .segments()
        .filter(|s| !matches!(s, PathSegment::Close))
        .collect();
    let contours = || segments.chunk_by(|_, next| !matches!(next, PathSegment::MoveTo(_)));
    let area: f32 = contours()
        .flat_map(|c| c.iter().zip(c.iter().cycle().skip(1)))
        .map(|(a, b)| (end(a), end(b)))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum();
    if area >= 0.0 {
        return Some(path.clone());
    }
    let mut out = PathBuilder::new();
    for contour in contours() {
        let last = end(contour.last()?);
        out.move_to(last.x, last.y);
        for pair in contour.windows(2).rev() {
            let to = end(&pair[0]);
            match pair[1] {
                PathSegment::QuadTo(c, _) => out.quad_to(c.x, c.y, to.x, to.y),
                PathSegment::CubicTo(a, b, _) => out.cubic_to(b.x, b.y, a.x, a.y, to.x, to.y),
                _ => out.line_to(to.x, to.y),
            }
        }
        out.close();
    }
    out.finish()
}

pub(crate) fn intercept(
    fonts: &Fonts,
    face: FaceId,
    glyph: u32,
    size: f32,
    band: (f32, f32),
) -> Option<(f32, f32)> {
    let mut pen = Gap {
        band: (f64::from(band.0), f64::from(band.1)),
        start: [0.0; 2],
        last: [0.0; 2],
        gap: (f64::MAX, f64::MIN),
    };
    let style = Synthetic::of(face);
    draw(fonts.face(face)?, style, glyph, size, 1.0, &mut pen)?;
    let (left, right) = pen.gap;
    (left < right).then_some((left as f32, right as f32))
}

struct Gap {
    band: (f64, f64),
    start: [f64; 2],
    last: [f64; 2],
    gap: (f64, f64),
}

impl Gap {
    fn expand(&mut self, x: f64) {
        self.gap = (self.gap.0.min(x), self.gap.1.max(x));
    }

    fn segment(&mut self, points: &[[f64; 2]], crossings: impl Fn(f64) -> Vec<f64>) {
        let (top, bottom) = self.band;
        let ys = points.iter().map(|p| p[1]);
        let low = ys.clone().fold(f64::MAX, f64::min);
        let high = ys.fold(f64::MIN, f64::max);
        if !(top <= high && low <= bottom) {
            return;
        }
        for x in crossings(top).into_iter().chain(crossings(bottom)) {
            self.expand(x);
        }
        for p in points {
            if top < p[1] && p[1] < bottom {
                self.expand(p[0]);
            }
        }
    }

    fn line(&mut self, to: [f64; 2]) {
        let from = std::mem::replace(&mut self.last, to);
        self.segment(&[from, to], |y| {
            let t = (y - from[1]) / (to[1] - from[1]);
            if (0.0..1.0).contains(&t) {
                vec![from[0] + t * (to[0] - from[0])]
            } else {
                Vec::new()
            }
        });
    }
}

fn unit_roots(coefficients: &[f64]) -> Vec<f64> {
    let eval = |t: f64| coefficients.iter().fold(0.0, |acc, c| acc * t + c);
    const STEPS: usize = 64;
    let mut roots = Vec::new();
    let mut a = 0.0;
    for i in 1..=STEPS {
        let b = i as f64 / STEPS as f64;
        let (fa, fb) = (eval(a), eval(b));
        if fa == 0.0 {
            roots.push(a);
        } else if fa * fb < 0.0 {
            let (mut lo, mut hi) = (a, b);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if (eval(lo) < 0.0) == (eval(mid) < 0.0) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            roots.push(0.5 * (lo + hi));
        }
        if i == STEPS && fb == 0.0 {
            roots.push(b);
        }
        a = b;
    }
    roots
}

impl OutlinePen for Gap {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = [f64::from(x), -f64::from(y)];
        self.last = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.line([f64::from(x), -f64::from(y)]);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let p = [
            self.last,
            [f64::from(cx), -f64::from(cy)],
            [f64::from(x), -f64::from(y)],
        ];
        self.last = p[2];
        let at = |t: f64, k: usize| {
            let u = 1.0 - t;
            u * u * p[0][k] + 2.0 * u * t * p[1][k] + t * t * p[2][k]
        };
        self.segment(&p, |y| {
            let a = p[0][1] - 2.0 * p[1][1] + p[2][1];
            let b = 2.0 * (p[1][1] - p[0][1]);
            unit_roots(&[a, b, p[0][1] - y])
                .into_iter()
                .map(|t| at(t, 0))
                .collect()
        });
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let p = [
            self.last,
            [f64::from(cx0), -f64::from(cy0)],
            [f64::from(cx1), -f64::from(cy1)],
            [f64::from(x), -f64::from(y)],
        ];
        self.last = p[3];
        let at = |t: f64, k: usize| {
            let u = 1.0 - t;
            u * u * u * p[0][k]
                + 3.0 * u * u * t * p[1][k]
                + 3.0 * u * t * t * p[2][k]
                + t * t * t * p[3][k]
        };
        self.segment(&p, |y| {
            let c = |k: usize| p[k][1];
            let a = -c(0) + 3.0 * c(1) - 3.0 * c(2) + c(3);
            let b = 3.0 * c(0) - 6.0 * c(1) + 3.0 * c(2);
            let d = -3.0 * c(0) + 3.0 * c(1);
            unit_roots(&[a, b, d, c(0) - y])
                .into_iter()
                .map(|t| at(t, 0))
                .collect()
        });
    }
    fn close(&mut self) {
        self.line(self.start);
    }
}

fn synthetic_notdef(font: &skrifa::FontRef<'_>, size: f32) -> Option<Path> {
    let adv = font
        .glyph_metrics(Size::new(size), LocationRef::default())
        .advance_width(skrifa::GlyphId::new(0))
        .unwrap_or(0.55 * size)
        .max(0.45 * size);
    let pad_x = (0.09 * adv).max(0.75);
    let x0 = pad_x;
    let x1 = (adv - pad_x).max(x0 + 2.0);
    let y0 = -0.71 * size;
    let y1 = -0.02 * size;
    let stroke = (0.065 * size).clamp(1.0, ((x1 - x0).min(y1 - y0) * 0.35).max(1.0));

    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y0);
    pb.line_to(x1, y1);
    pb.line_to(x0, y1);
    pb.close();
    let (ix0, iy0, ix1, iy1) = (x0 + stroke, y0 + stroke, x1 - stroke, y1 - stroke);
    if ix1 > ix0 && iy1 > iy0 {
        pb.move_to(ix0, iy0);
        pb.line_to(ix0, iy1);
        pb.line_to(ix1, iy1);
        pb.line_to(ix1, iy0);
        pb.close();
    }
    pb.finish()
}

struct Pen {
    p: PathBuilder,
    open: bool,
    any: bool,
    exact: bool,
}

const SNAP_Y: f32 = 4.0;
const FLATTEN_SHIFT_AA: i32 = 2;

fn snap_y(y: f32) -> f32 {
    (y * SNAP_Y + 0.5).floor() / SNAP_Y
}

fn fixed(v: f32) -> f32 {
    (v * 64.0).round() / 64.0
}

fn quad_shift(dx: i32, dy: i32) -> i32 {
    let (dx, dy) = (dx.abs(), dy.abs());
    let dist = if dx > dy {
        dx + (dy >> 1)
    } else {
        dy + (dx >> 1)
    };
    let dist = (dist + (1 << 4)) >> (3 + FLATTEN_SHIFT_AA);
    (32 - (dist as u32).leading_zeros() as i32) >> 1
}

impl Pen {
    fn new() -> Pen {
        Pen {
            p: PathBuilder::new(),
            open: false,
            any: false,
            exact: false,
        }
    }

    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        if self.exact {
            (fixed(x), -fixed(y))
        } else {
            (x, snap_y(-y))
        }
    }

    fn finish(mut self) -> Option<Path> {
        if self.open {
            self.p.close();
        }
        if !self.any {
            return None;
        }
        self.p.finish()
    }

    fn flat_quad(&mut self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32)) {
        let fd = |v: f32| (v * 256.0).round() as i32;
        let dx = (2 * fd(p1.0) - fd(p0.0) - fd(p2.0)) >> 2;
        let dy = (2 * fd(p1.1) - fd(p0.1) - fd(p2.1)) >> 2;
        let n = 1 << quad_shift(dx, dy).clamp(1, 6);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.p.line_to(
                u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
                snap_y(u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1),
            );
        }
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.open {
            self.p.close();
        }
        let (x, y) = self.at(x, y);
        self.p.move_to(x, y);
        self.open = true;
        self.any = true;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.p.line_to(x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        if self.exact {
            let ((cx, cy), (x, y)) = (self.at(cx, cy), self.at(x, y));
            self.p.quad_to(cx, cy, x, y);
            return;
        }
        let Some(p0) = self.p.last_point() else {
            return;
        };
        let (x0, y0, x1, y1, x2, y2) = (p0.x, p0.y, cx, -cy, x, -y);
        let den = y0 - 2.0 * y1 + y2;
        let t = if den != 0.0 { (y0 - y1) / den } else { -1.0 };
        if t > 0.0 && t < 1.0 {
            let lerp = |a: f32, b: f32| a + (b - a) * t;
            let (ax, ay) = (lerp(x0, x1), lerp(y0, y1));
            let (bx, by) = (lerp(x1, x2), lerp(y1, y2));
            let (mx, my) = (lerp(ax, bx), lerp(ay, by));
            self.flat_quad((x0, y0), (ax, my), (mx, my));
            self.flat_quad((mx, my), (bx, my), (x2, y2));
        } else {
            self.flat_quad((x0, y0), (x1, y1), (x2, y2));
        }
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        if self.exact {
            let (a, b, p) = (self.at(cx0, cy0), self.at(cx1, cy1), self.at(x, y));
            self.p.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1);
            return;
        }
        self.p.cubic_to(cx0, -cy0, cx1, -cy1, x, -y);
    }
    fn close(&mut self) {
        self.p.close();
        self.open = false;
    }
}

#[derive(Default)]
struct Corners {
    points: Vec<(f32, f32)>,
    contours: usize,
    curved: bool,
}

impl Corners {
    fn rect(mut self) -> Option<[f32; 4]> {
        if self.points.len() == 5 && self.points[0] == self.points[4] {
            self.points.pop();
        }
        let &[a, b, c, d] = self.points.as_slice() else {
            return None;
        };
        let upright = |a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)| {
            a.0 == b.0 && b.1 == c.1 && c.0 == d.0 && d.1 == a.1
        };
        let rect = [a.0.min(c.0), a.1.min(c.1), a.0.max(c.0), a.1.max(c.1)];
        (self.contours == 1 && !self.curved && (upright(a, b, c, d) || upright(b, c, d, a)))
            .then_some(rect)
    }
}

impl OutlinePen for Corners {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours += 1;
        self.points.push((x, -y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.points.push((x, -y));
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.curved = true;
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.curved = true;
    }
    fn close(&mut self) {}
}

fn rect_outline(
    face: &Face,
    style: Synthetic,
    glyph: u32,
    size: f32,
    scale: f32,
) -> Option<[f32; 4]> {
    if style.slant() != 0.0 {
        return None;
    }
    let mut corners = Corners::default();
    face.font_ref()
        .outline_glyphs()
        .get(skrifa::GlyphId::new(glyph))?
        .draw(
            DrawSettings::unhinted(Size::new(size), LocationRef::default()),
            &mut corners,
        )
        .ok()?;
    let [l, t, r, b] = corners.rect()?;
    let side = style.outline(size / scale) * scale / 2.0;
    Some([l - side, t - side, r + side, b + side])
}

const FAT_RECT: std::ops::RangeInclusive<u32> = 3..=32;
const FAT_RECT_BYTES: u32 = 1024;

fn fat_rect([left, top, right, bottom]: [f32; 4]) -> Option<Bitmap> {
    let (x0, y0, x1, y1) = (left.floor(), top.floor(), right.ceil(), bottom.ceil());
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    if !FAT_RECT.contains(&w) || h == 0 || h > FAT_RECT_BYTES / w.next_multiple_of(4) {
        return None;
    }
    let across = |x: u32| match x {
        0 => x0 + 1.0 - left,
        x if x == w - 1 => right - (x1 - 1.0),
        _ => 1.0,
    };
    let down = |y: u32| match y {
        _ if h == 1 => bottom - top,
        0 => y0 + 1.0 - top,
        y if y == h - 1 => bottom - (y1 - 1.0),
        _ => 1.0,
    };
    let alpha = |coverage: f32| match (coverage * 255.0) as u8 {
        0..8 => 0,
        248.. => 255,
        a => a,
    };
    Some(Bitmap {
        w,
        h,
        left: x0 as i32,
        top: y0 as i32,
        data: (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| alpha(across(x) * down(y)))
            .collect(),
    })
}

fn rasterize(
    face: &Face,
    style: Synthetic,
    glyph: u32,
    size: f32,
    scale: f32,
    stretch: f32,
    fx: f32,
) -> Option<Bitmap> {
    let rect = rect_outline(face, style, glyph, size, scale)
        .map(|[l, t, r, b]| [l * stretch + fx, t, r * stretch + fx, b]);
    if let Some(bitmap) = rect.and_then(fat_rect) {
        return Some(bitmap);
    }
    let path = outline(face, style, glyph, size, scale)?;
    let path = if stretch == 1.0 {
        path
    } else {
        path.transform(Transform::from_scale(stretch, 1.0))?
    };
    let bounds = path.bounds();
    let left = (bounds.left() + fx).floor();
    let top = bounds.top().floor();
    let w = ((bounds.right() + fx).ceil() - left).max(0.0) as u32;
    let h = (bounds.bottom().ceil() - top).max(0.0) as u32;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    let data = coverage::mask_small(&path, w, h, FillRule::Winding, left - fx, top)?;
    Some(Bitmap {
        w,
        h,
        left: left as i32,
        top: top as i32,
        data,
    })
}

pub(crate) fn gamma_table(color: Rgba) -> &'static [u8; 256] {
    let lum = (color.r as u32 * 54 + color.g as u32 * 183 + color.b as u32 * 19) >> 8;
    &GAMMA_TABLES[(lum >> 5) as usize]
}

pub(crate) static GAMMA_TABLES: [[u8; 256]; 8] = [
    [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 44, 45, 46,
        47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69,
        70, 71, 72, 73, 74, 75, 76, 77, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91,
        92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110,
        111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 122, 123, 124, 125, 126, 127,
        128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142, 142, 143, 144,
        145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162,
        162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179,
        180, 181, 182, 183, 184, 185, 186, 187, 188, 189, 189, 190, 191, 192, 193, 194, 195, 196,
        197, 198, 199, 200, 201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214,
        215, 216, 218, 219, 220, 221, 222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 233, 234,
        235, 236, 237, 238, 239, 241, 242, 243, 244, 246, 247, 248, 250, 251, 253, 255,
    ],
    [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 23, 24, 25,
        26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48,
        49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71,
        72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94,
        95, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113,
        114, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131,
        132, 133, 134, 134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148,
        149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166,
        167, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184,
        185, 186, 187, 188, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201,
        202, 203, 204, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219,
        220, 221, 222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237,
        238, 239, 240, 241, 243, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 254, 255,
    ],
    [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
        26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
        50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72,
        73, 74, 75, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96,
        97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115,
        116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133,
        134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151,
        152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169,
        169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186,
        187, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204,
        205, 206, 207, 208, 209, 210, 211, 211, 212, 213, 214, 215, 216, 217, 218, 219, 220, 221,
        222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239,
        240, 241, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 254, 255,
    ],
    [
        0, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 25, 26,
        27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 45, 46, 47, 48, 49, 50,
        51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 69, 70, 71, 72, 73, 74,
        75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97,
        98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 109, 110, 111, 112, 113, 114, 115, 116,
        117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134,
        135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152,
        153, 154, 155, 156, 157, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169,
        170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187,
        188, 189, 190, 191, 192, 193, 194, 195, 196, 196, 197, 198, 199, 200, 201, 202, 203, 204,
        205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 217, 218, 219, 220, 221,
        222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 234, 235, 236, 237, 238,
        239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 249, 249, 250, 251, 252, 253, 254, 255,
    ],
    [
        0, 1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20, 21, 22, 23, 24, 25, 26,
        27, 28, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 44, 45, 46, 47, 48, 49, 50, 51,
        52, 53, 54, 55, 56, 57, 58, 59, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75,
        76, 77, 78, 79, 80, 81, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99,
        100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117,
        118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135,
        136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153,
        154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171,
        172, 173, 174, 175, 176, 177, 178, 179, 180, 180, 181, 182, 183, 184, 185, 186, 187, 188,
        189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 200, 201, 202, 203, 204, 205,
        206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 216, 217, 218, 219, 220, 221, 222,
        223, 224, 225, 226, 227, 228, 229, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239,
        240, 240, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 250, 251, 252, 253, 254, 255,
    ],
    [
        0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 23, 24, 25, 26, 27,
        28, 30, 31, 32, 33, 34, 35, 36, 37, 38, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 51, 52, 53,
        54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77,
        78, 79, 80, 81, 82, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100,
        101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118,
        119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136,
        137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154,
        155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 168, 169, 170, 171,
        172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187, 187, 188,
        189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 202, 203, 204, 205,
        206, 207, 208, 209, 210, 211, 212, 213, 214, 214, 215, 216, 217, 218, 219, 220, 221, 222,
        223, 224, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 234, 235, 236, 237, 238,
        239, 240, 241, 242, 243, 243, 244, 245, 246, 247, 248, 249, 250, 251, 251, 252, 253, 254,
        255,
    ],
    [
        0, 1, 3, 4, 5, 6, 8, 9, 10, 11, 13, 14, 15, 16, 17, 19, 20, 21, 22, 24, 25, 26, 27, 28, 29,
        31, 32, 33, 34, 35, 36, 38, 39, 40, 41, 42, 43, 44, 46, 47, 48, 49, 50, 51, 52, 53, 54, 56,
        57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80,
        81, 82, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 102, 103,
        104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121,
        122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139,
        140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 152, 153, 154, 155, 156,
        157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 170, 171, 172, 173,
        174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 183, 184, 185, 186, 187, 188, 189, 190,
        191, 192, 193, 194, 195, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204, 205, 205, 206,
        207, 208, 209, 210, 211, 212, 213, 214, 214, 215, 216, 217, 218, 219, 220, 221, 222, 223,
        223, 224, 225, 226, 227, 228, 229, 230, 230, 231, 232, 233, 234, 235, 236, 237, 238, 238,
        239, 240, 241, 242, 243, 244, 245, 245, 246, 247, 248, 249, 250, 251, 252, 252, 253, 254,
        255,
    ],
    [
        0, 3, 4, 6, 8, 10, 11, 13, 14, 16, 17, 19, 20, 21, 23, 24, 25, 27, 28, 29, 31, 32, 33, 34,
        36, 37, 38, 39, 40, 42, 43, 44, 45, 46, 48, 49, 50, 51, 52, 53, 54, 56, 57, 58, 59, 60, 61,
        62, 63, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 80, 81, 82, 83, 84, 85, 86,
        87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107,
        108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125,
        126, 127, 128, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142,
        143, 144, 145, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 157, 158,
        159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 168, 169, 170, 171, 172, 173, 174, 175,
        176, 177, 177, 178, 179, 180, 181, 182, 183, 184, 185, 185, 186, 187, 188, 189, 190, 191,
        192, 193, 193, 194, 195, 196, 197, 198, 199, 200, 200, 201, 202, 203, 204, 205, 206, 207,
        207, 208, 209, 210, 211, 212, 213, 213, 214, 215, 216, 217, 218, 219, 219, 220, 221, 222,
        223, 224, 225, 225, 226, 227, 228, 229, 230, 231, 231, 232, 233, 234, 235, 236, 237, 237,
        238, 239, 240, 241, 242, 242, 243, 244, 245, 246, 247, 247, 248, 249, 250, 251, 252, 252,
        253, 254, 255,
    ],
];

#[cfg(test)]
mod tests {
    use super::GAMMA_TABLES;

    fn correcting_lut(src_i: u32, contrast: f32, gamma: f32) -> [u8; 256] {
        let to = |v: f32| v.powf(gamma);
        let from = |v: f32| v.powf(1.0 / gamma);
        let src = src_i as f32 / 255.0;
        let dst = 1.0 - src;
        let (lin_src, lin_dst) = (to(src), to(dst));
        let adj = contrast * lin_dst;
        let mut t = [0u8; 256];
        for (i, o) in t.iter_mut().enumerate() {
            let raw = i as f32 / 255.0;
            let srca = raw + (1.0 - raw) * adj * raw;
            let r = if (src - dst).abs() < 1.0 / 256.0 {
                srca
            } else {
                (from(lin_src * srca + (1.0 - srca) * lin_dst) - dst) / (src - dst)
            };
            *o = (255.0 * r).round().clamp(0.0, 255.0) as u8;
        }
        t
    }

    #[test]
    fn embedded_gamma_tables_follow_skia_preblend_at_contrast_0_2_and_gamma_1_2() {
        for (i, table) in GAMMA_TABLES.iter().enumerate() {
            let i = i as u32;
            let src_i = (i << 5) | (i << 2) | (i >> 1);
            assert_eq!(*table, correcting_lut(src_i, 0.2, 1.2), "table {i}");
        }
    }
}
