// Adapted from xeet (github.com/rauchg/xeet) at 095ba15, Apache-2.0; changes are listed in NOTICE.

use super::curve::Figure;
use super::walk;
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

pub(crate) fn drawn_or_box(face: &Face, glyph: u32, size: f32) -> Option<Path> {
    let missing = glyph == 0 && !face.is_embedded();
    let empty = || missing.then(|| synthetic_notdef(&face.font_ref(), size))?;
    drawn(face, glyph, size).or_else(empty)
}

fn outline(face: &Face, style: Synthetic, glyph: u32, size: f32, scale: f32) -> Option<Path> {
    let empty = || (glyph == 0).then(|| synthetic_notdef(&face.font_ref(), size))?;
    contours(face, style, glyph, size, scale).or_else(empty)
}

fn drawn(face: &Face, glyph: u32, size: f32) -> Option<Path> {
    let mut raw = Raw::default();
    face.font_ref()
        .outline_glyphs()
        .get(skrifa::GlyphId::new(glyph))?
        .draw(
            DrawSettings::unhinted(Size::new(size), LocationRef::default()),
            &mut raw,
        )
        .ok()?;
    raw.finish()
}

fn contours(face: &Face, style: Synthetic, glyph: u32, size: f32, scale: f32) -> Option<Path> {
    let mut path = drawn(face, glyph, size)?;
    let (width, slant) = (style.outline(size / scale), style.slant());
    if slant != 0.0 {
        path = path.transform(Transform::from_row(1.0, 0.0, -slant, 1.0, 0.0, 0.0))?;
    }
    if width > 0.0 {
        let local = path.transform(Transform::from_scale(1.0 / scale, 1.0 / scale))?;
        path = embolden(&local, width, (MAX_SIZE * scale / size).min(1.0))?
            .transform(Transform::from_scale(scale, scale))?;
    }
    Some(path)
}

fn embolden(path: &Path, width: f32, resolution: f32) -> Option<Path> {
    let stroke = Stroke {
        width,
        ..Stroke::default()
    };
    with_outline(path, &path.stroke(&stroke, resolution)?)
}

pub(crate) fn with_outline(path: &Path, outline: &Path) -> Option<Path> {
    let mut out = PathBuilder::new();
    out.push_path(outline);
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

const INTERCEPT_SIZE: f32 = 64.0;

pub(crate) fn intercept(
    fonts: &Fonts,
    face: FaceId,
    glyph: u32,
    size: f32,
    band: (f32, f32),
) -> Option<(f32, f32)> {
    let scale = size / INTERCEPT_SIZE;
    let mut pen = Gap {
        band: (f64::from(band.0 / scale), f64::from(band.1 / scale)),
        start: [0.0; 2],
        last: [0.0; 2],
        gap: (f64::MAX, f64::MIN),
    };
    let style = Synthetic::of(face);
    for segment in contours(fonts.face(face)?, style, glyph, INTERCEPT_SIZE, 1.0)?.segments() {
        pen.add(segment);
    }
    let (left, right) = pen.gap;
    (left < right).then_some((left as f32 * scale, right as f32 * scale))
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

impl Gap {
    fn add(&mut self, segment: PathSegment) {
        let at = |p: Point| [f64::from(p.x), f64::from(p.y)];
        match segment {
            PathSegment::MoveTo(p) => {
                self.start = at(p);
                self.last = self.start;
            }
            PathSegment::LineTo(p) => self.line(at(p)),
            PathSegment::QuadTo(c, p) => self.quad([self.last, at(c), at(p)]),
            PathSegment::CubicTo(a, b, p) => self.cubic([self.last, at(a), at(b), at(p)]),
            PathSegment::Close => self.line(self.start),
        }
    }

    fn quad(&mut self, p: [[f64; 2]; 3]) {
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

    fn cubic(&mut self, p: [[f64; 2]; 4]) {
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

#[derive(Default)]
struct Raw {
    path: PathBuilder,
    open: bool,
}

impl Raw {
    fn finish(mut self) -> Option<Path> {
        self.close();
        self.path.finish()
    }
}

impl OutlinePen for Raw {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.path.move_to(x, -y);
        self.open = true;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x, -y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.path.quad_to(cx, -cy, x, -y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.path.cubic_to(cx0, -cy0, cx1, -cy1, x, -y);
    }
    fn close(&mut self) {
        if std::mem::take(&mut self.open) {
            self.path.close();
        }
    }
}

pub(super) fn upright_rect(path: &Path) -> Option<[f32; 4]> {
    let mut points = Vec::with_capacity(path.len());
    let mut shut = false;
    for segment in path.segments() {
        match segment {
            _ if shut => return None,
            PathSegment::MoveTo(p) if points.is_empty() => points.push(p),
            PathSegment::LineTo(p) => points.push(p),
            PathSegment::Close => shut = true,
            _ => return None,
        }
    }
    upright_sides(&points, shut)
}

pub(super) fn upright_sides(points: &[Point], shut: bool) -> Option<[f32; 4]> {
    let (&first, &last) = (points.first()?, points.last()?);
    let mut from = first;
    let mut ways: Vec<u8> = Vec::with_capacity(4);
    let mut corners = [first; 2];
    let closing = shut.then_some((first, true));
    for (to, closes) in points[1..].iter().map(|p| (*p, false)).chain(closing) {
        let (across, down) = (to.x - from.x, to.y - from.y);
        let way = match (across != 0.0, down != 0.0) {
            (false, false) => continue,
            (true, false) if across > 0.0 => 0,
            (true, false) => 2,
            (false, true) if down > 0.0 => 1,
            (false, true) => 3,
            (true, true) => return None,
        };
        if closes && ways.first() == Some(&way) {
            break;
        }
        if ways.last() != Some(&way) {
            let opposite = ways.len().checked_sub(2).map(|i| ways[i] ^ 2);
            if ways.len() == 4 || opposite.is_some_and(|opposite| opposite != way) {
                return None;
            }
            if ways.len() == 1 {
                corners[0] = from;
            }
            ways.push(way);
        }
        if ways.len() == 3 {
            corners[1] = to;
        }
        from = to;
    }
    let [a, b] = corners;
    let whole = ways.len() > 2 && (first.x == last.x || first.y == last.y);
    let sides = [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)];
    (whole && sides.iter().all(|v| v.is_finite())).then_some(sides)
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
    let plain = Synthetic::of(0);
    let [l, t, r, b] = upright_rect(&contours(face, plain, glyph, size, scale)?)?;
    let side = style.outline(size / scale) * scale / 2.0;
    Some([l - side, t - side, r + side, b + side])
}

const MASK_WIDTH: u32 = 32;
const MASK_BYTES: u32 = 1024;

pub(super) fn fits_mask(w: u32, h: u32) -> bool {
    w <= MASK_WIDTH && (w == 0 || h <= MASK_BYTES / w.next_multiple_of(4))
}

pub(super) fn run_alpha(a: u8) -> u8 {
    match a {
        0..8 => 0,
        248.. => 255,
        a => a,
    }
}

pub(super) fn fat_rect([left, top, right, bottom]: [f32; 4]) -> Option<Bitmap> {
    let (x0, y0, x1, y1) = (left.floor(), top.floor(), right.ceil(), bottom.ceil());
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    if w < 3 || h == 0 || !fits_mask(w, h) {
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
    let alpha = |coverage: f32| run_alpha((coverage * 255.0) as u8);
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
    cover(path, fx)
}

fn cover(path: Path, fx: f32) -> Option<Bitmap> {
    let bounds = path.bounds();
    let left = (bounds.left() + fx).floor();
    let top = bounds.top().floor();
    let w = ((bounds.right() + fx).ceil() - left).max(0.0) as u32;
    let h = (bounds.bottom().ceil() - top).max(0.0) as u32;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    let figure = Figure::from(path).moved(fx - left, -top)?;
    let area = walk::Area {
        left: 0,
        top: 0,
        w,
        h,
    };
    let sides = [0.0, 0.0, w as f32, h as f32];
    let (data, _) = walk::cover(&figure, FillRule::Winding, &area, sides, false, false);
    Some(Bitmap {
        w,
        h,
        left: left as i32,
        top: top as i32,
        data,
    })
}

pub(crate) fn gamma_table(color: Rgba) -> &'static [u8; 256] {
    let [r, g, b] = [color.r, color.g, color.b].map(|v| table_luminance(u32::from(v) >> 5));
    &GAMMA_TABLES[((r * 54 + g * 183 + b * 19) >> 13) as usize]
}

const fn table_luminance(table: u32) -> u32 {
    table << 5 | table << 2 | table >> 1
}

pub(crate) static GAMMA_TABLES: [[u8; 256]; 8] = [
    [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47,
        48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 66, 67, 68, 69,
        70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92,
        93, 94, 95, 96, 97, 98, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111,
        112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 121, 122, 123, 124, 125, 126, 127, 128,
        129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142, 142, 143, 144, 145,
        146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163,
        163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180,
        181, 182, 183, 184, 185, 186, 187, 187, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197,
        198, 199, 200, 201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215,
        216, 217, 218, 219, 220, 221, 222, 223, 224, 226, 227, 228, 229, 230, 231, 232, 233, 234,
        235, 236, 238, 239, 240, 241, 242, 243, 245, 246, 247, 249, 250, 251, 253, 255,
    ],
    [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
        26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48,
        49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 72,
        73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95,
        96, 97, 98, 99, 100, 101, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113,
        114, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131,
        132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149,
        150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167,
        168, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184,
        185, 186, 187, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202,
        203, 204, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219, 220,
        221, 222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238,
        239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 254, 255,
    ],
    [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
        26, 27, 28, 29, 30, 31, 32, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
        50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 65, 66, 67, 68, 69, 70, 71, 72, 73,
        74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96,
        97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115,
        116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133,
        134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151,
        152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169,
        170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 186,
        187, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204,
        205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 218, 219, 220, 221,
        222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239,
        240, 241, 242, 243, 244, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 254, 255,
    ],
    [
        0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 24, 25, 26,
        27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 43, 44, 45, 46, 47, 48, 49, 50,
        51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 66, 67, 68, 69, 70, 71, 72, 73, 74,
        75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97,
        98, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116,
        117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134,
        135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152,
        153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 166, 167, 168, 169,
        170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187,
        188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 199, 200, 201, 202, 203, 204,
        205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219, 219, 220, 221,
        222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 235, 236, 237, 238,
        239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 249, 249, 250, 251, 252, 253, 254, 255,
    ],
    [
        0, 1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20, 21, 22, 23, 24, 25, 26,
        27, 28, 29, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 45, 46, 47, 48, 49, 50, 51,
        52, 53, 54, 55, 56, 57, 58, 59, 60, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75,
        76, 77, 78, 79, 80, 81, 82, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99,
        100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117,
        118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135,
        136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153,
        154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171,
        172, 173, 174, 175, 176, 177, 178, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188,
        189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 200, 201, 202, 203, 204, 205,
        206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 215, 216, 217, 218, 219, 220, 221, 222,
        223, 224, 225, 226, 227, 228, 229, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239,
        240, 240, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 250, 251, 252, 253, 254, 255,
    ],
    [
        0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15, 16, 17, 18, 19, 21, 22, 23, 24, 25, 26, 27,
        28, 29, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52,
        54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 69, 70, 71, 72, 73, 74, 75, 76, 77,
        78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100,
        101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118,
        119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136,
        137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154,
        155, 156, 157, 158, 159, 160, 161, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171,
        172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 183, 184, 185, 186, 187, 188,
        189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 199, 200, 201, 202, 203, 204, 205,
        206, 207, 208, 209, 210, 211, 212, 212, 213, 214, 215, 216, 217, 218, 219, 220, 221, 222,
        223, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 233, 234, 235, 236, 237, 238,
        239, 240, 241, 242, 242, 243, 244, 245, 246, 247, 248, 249, 250, 251, 251, 252, 253, 254,
        255,
    ],
    [
        0, 1, 3, 4, 5, 6, 8, 9, 10, 11, 12, 14, 15, 16, 17, 18, 20, 21, 22, 23, 24, 26, 27, 28, 29,
        30, 31, 33, 34, 35, 36, 37, 38, 39, 41, 42, 43, 44, 45, 46, 47, 48, 50, 51, 52, 53, 54, 55,
        56, 57, 58, 59, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 75, 76, 77, 78, 79, 80,
        81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 99, 100, 101, 102, 103,
        104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121,
        122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 135, 136, 137, 138,
        139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156,
        157, 158, 159, 160, 161, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173,
        174, 175, 176, 177, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188, 189, 190,
        190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 201, 202, 203, 204, 205, 206,
        207, 208, 209, 210, 211, 211, 212, 213, 214, 215, 216, 217, 218, 219, 220, 220, 221, 222,
        223, 224, 225, 226, 227, 228, 229, 229, 230, 231, 232, 233, 234, 235, 236, 237, 237, 238,
        239, 240, 241, 242, 243, 244, 244, 245, 246, 247, 248, 249, 250, 251, 252, 252, 253, 254,
        255,
    ],
    [
        0, 2, 4, 6, 8, 9, 11, 12, 14, 15, 17, 18, 19, 21, 22, 23, 25, 26, 27, 29, 30, 31, 32, 34,
        35, 36, 37, 38, 40, 41, 42, 43, 44, 46, 47, 48, 49, 50, 51, 52, 54, 55, 56, 57, 58, 59, 60,
        61, 62, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 78, 79, 80, 81, 82, 83, 84, 85,
        86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106,
        107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124,
        125, 126, 127, 128, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141,
        142, 143, 144, 145, 146, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158,
        159, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 169, 170, 171, 172, 173, 174,
        175, 176, 177, 178, 179, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188, 188, 189, 190,
        191, 192, 193, 194, 195, 196, 196, 197, 198, 199, 200, 201, 202, 203, 203, 204, 205, 206,
        207, 208, 209, 210, 210, 211, 212, 213, 214, 215, 216, 217, 217, 218, 219, 220, 221, 222,
        223, 223, 224, 225, 226, 227, 228, 229, 229, 230, 231, 232, 233, 234, 235, 235, 236, 237,
        238, 239, 240, 241, 241, 242, 243, 244, 245, 246, 247, 247, 248, 249, 250, 251, 252, 252,
        253, 254, 255,
    ],
];

#[cfg(test)]
mod tests {
    use super::{gamma_table, table_luminance, GAMMA_TABLES};
    use crate::color::Rgba;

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
    fn embedded_gamma_tables_follow_skia_preblend_at_contrast_0_2_and_gamma_76_64ths() {
        for (i, table) in GAMMA_TABLES.iter().enumerate() {
            let lum = table_luminance(i as u32);
            assert_eq!(*table, correcting_lut(lum, 0.2, 76.0 / 64.0), "table {i}");
        }
    }

    #[test]
    fn a_color_has_the_table_of_its_rounded_channels() {
        let table = |r, g, b| {
            let table = gamma_table(Rgba { r, g, b, a: 255 });
            GAMMA_TABLES.iter().position(|t| std::ptr::eq(t, table))
        };
        assert_eq!(table(0x1f, 0x23, 0x28), Some(0));
        assert_eq!(table(0x1d, 0x4e, 0xd8), Some(2));
        assert_eq!(table(0x65, 0x6d, 0x76), Some(3));
        assert_eq!(table(0x79, 0xc0, 0xff), Some(6));
        assert_eq!(table(0xe0, 0xda, 0xcb), Some(7));
    }
}
