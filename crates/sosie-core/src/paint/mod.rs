// Adapted from xeet (github.com/rauchg/xeet) at 095ba15, Apache-2.0; changes are listed in NOTICE.

mod arrived;
mod curve;
mod emoji;
mod encode;
mod glyph;
mod images;
mod png_stream;
mod profile;
mod rows;
mod sampler;
mod shapes;
mod suspended;
mod svg;
mod thirds;
mod turn;
mod walk;

pub(crate) use svg::css_color;

use crate::color::Rgba;
use crate::display::{DisplayList, GlyphPos, Item, Radii, Rect, Shape};
use crate::fonts::{FaceId, Fonts, Synthetic};
use crate::limits::{LimitError, Limits};
use curve::Figure;
pub use encode::{encode, encode_png, EncodeError, Format, WEBP_MAX_SIDE};
pub(crate) use glyph::intercept;
pub use images::{decode as decode_image, decode_media, media_cost, mip, Bitmap, ImageError};
pub(crate) use images::{decode_scaled, media_info, mip_size, MediaInfo};
use sampler::{Tap, Upright};
use std::fmt;
use std::ops::Range;
pub(crate) use svg::{
    is_svg, render as render_svg, Intrinsic, Outcome, Place, Svg, BYTE_WORK as SVG_BYTE_WORK,
    LOOK_SHARE as SVG_LOOK_SHARE,
};
use tiny_skia::FillRule;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub pictures: bool,
}

const LARGEST_ICON: f32 = 32.0;

fn is_picture(item: &Item) -> bool {
    matches!(item, Item::Image { rect, .. } if rect.w.max(rect.h) > LARGEST_ICON)
}

impl Pixmap {
    pub fn pixel(&self, x: u32, y: u32) -> Option<Rgba> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let p = &self.rgba[i..i + 4];
        Some(Rgba {
            r: p[0],
            g: p[1],
            b: p[2],
            a: p[3],
        })
    }

    pub fn to_png(&self) -> Vec<u8> {
        encode_png(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RenderError {
    Limit(LimitError),
    TranslucentBackground,
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::Limit(e) => e.fmt(f),
            RenderError::TranslucentBackground => {
                write!(f, "the surface background must be opaque")
            }
        }
    }
}

impl std::error::Error for RenderError {}

impl From<LimitError> for RenderError {
    fn from(e: LimitError) -> Self {
        RenderError::Limit(e)
    }
}

pub fn rasterize(
    fonts: &Fonts,
    list: &DisplayList,
    dpr: f32,
    limits: &Limits,
) -> Result<Pixmap, RenderError> {
    let (width, height, bytes) = limits.output(list.width, list.height, dpr)?;
    let bg = list.background;
    if bg.a != 255 {
        return Err(RenderError::TranslucentBackground);
    }
    let mut rgba = vec![0u8; bytes];
    for px in rgba.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[bg.r, bg.g, bg.b, 255]);
    }
    let mut r = Renderer {
        pm: Pixmap {
            width,
            height,
            rgba,
            pictures: list.items.iter().any(is_picture),
        },
        dpr,
        fonts,
        clip: Clip::new((width, height), None, dpr),
    };
    for item in &list.items {
        r.item(item);
    }
    Ok(r.pm)
}

pub fn rasterize_png(
    fonts: &Fonts,
    list: &DisplayList,
    dpr: f32,
    limits: &Limits,
) -> Result<Vec<u8>, RenderError> {
    rasterize(fonts, list, dpr, limits).map(|p| encode_png(&p))
}

const OUTSIDE: f32 = 256.0;

struct Region {
    left: f32,
    top: f32,
    w: u32,
    h: u32,
}

impl Region {
    fn area(&self) -> walk::Area {
        walk::Area {
            left: self.left as i64,
            top: self.top as i64,
            w: self.w,
            h: self.h,
        }
    }
}

struct Renderer<'a> {
    pm: Pixmap,
    dpr: f32,
    fonts: &'a Fonts,
    clip: Clip,
}

#[derive(Clone, Copy)]
struct Clip([i64; 4]);

impl Clip {
    fn new((width, height): (u32, u32), rect: Option<Rect>, d: f32) -> Self {
        let (w, h) = (i64::from(width), i64::from(height));
        Self(match rect {
            None => [0, 0, w, h],
            Some(r) => [
                ((r.x * d).round() as i64).max(0),
                ((r.y * d).round() as i64).max(0),
                (((r.x + r.w) * d).round() as i64).min(w),
                (((r.y + r.h) * d).round() as i64).min(h),
            ],
        })
    }

    fn visible(
        self,
        left: i64,
        w: u32,
        top: i64,
        h: u32,
    ) -> (std::ops::Range<i64>, std::ops::Range<i64>) {
        let [x0, y0, x1, y1] = self.0;
        (
            visible(left - x0, w, x1 - x0),
            visible(top - y0, h, y1 - y0),
        )
    }

    fn emoji_visible(
        self,
        (face, style): (&crate::fonts::Face, Synthetic),
        size: f32,
        dpr: f32,
        (base_x, base_y): (f32, f32),
        g: &GlyphPos,
        advance: f32,
    ) -> bool {
        let x = base_x + g.x * dpr;
        let y = base_y + g.y * dpr;
        if let Some(s) = emoji::sprite((face, style), g.id, size * dpr, x, y) {
            let (xs, mut ys) = self.visible(s.left as i64, s.w, s.top as i64, s.h);
            return ys.any(|row| {
                xs.clone()
                    .any(|col| s.data[(row * i64::from(s.w) + col) as usize * 4 + 3] != 0)
            });
        }
        let [left, top, right, bottom] = self.0;
        let (ascent, descent) = face.rounded_metrics(size, dpr > 1.0);
        let x = glyph::quantize(x);
        let y = y.round();
        x.max(left as f32) < (x + advance * dpr).min(right as f32)
            && (y - ascent * dpr).max(top as f32) < (y + descent * dpr).min(bottom as f32)
    }

    #[allow(clippy::too_many_arguments)]
    fn shows(
        self,
        (face, style): (&crate::fonts::Face, Synthetic),
        size: f32,
        dpr: f32,
        (base_x, base_y): (f32, f32),
        g: &GlyphPos,
        advance: f32,
        color: Rgba,
    ) -> bool {
        if face.is_emoji() {
            return self.emoji_visible((face, style), size, dpr, (base_x, base_y), g, advance);
        }
        positioned_glyph((face, style), floor64(size * dpr), base_x, base_y, dpr, g)
            .is_some_and(|(b, left, top)| self.has_ink(&b, left, top, color))
    }

    fn has_ink(self, b: &glyph::Bitmap, left: i64, top: i64, color: Rgba) -> bool {
        let (xs, mut ys) = self.visible(left, b.w, top, b.h);
        let lut = glyph::gamma_table(color);
        !xs.is_empty()
            && ys.any(|y| {
                xs.clone().any(|x| {
                    let raw = b.data[(y * i64::from(b.w) + x) as usize];
                    FillInk::new(color, lut[raw as usize]).under < 256
                })
            })
    }
}

struct FillInk {
    source: [u32; 3],
    under: u32,
}

impl FillInk {
    fn new(color: Rgba, coverage: u8) -> FillInk {
        let alpha = u32::from(color.a);
        let share = u32::from(coverage) + 1;
        FillInk {
            source: [color.r, color.g, color.b]
                .map(|v| ((u32::from(v) * alpha + 127) / 255 * share) >> 8),
            under: 256 - ((alpha * share) >> 8),
        }
    }

    fn over(&self, pixel: &mut [u8; 4]) {
        for (d, s) in pixel.iter_mut().zip(self.source) {
            *d = (s + ((u32::from(*d) * self.under) >> 8)) as u8;
        }
    }
}

fn positioned_glyph(
    (face, style): (&crate::fonts::Face, Synthetic),
    size: f32,
    base_x: f32,
    base_y: f32,
    dpr: f32,
    g: &GlyphPos,
) -> Option<(std::sync::Arc<glyph::Bitmap>, i64, i64)> {
    if size > glyph::MAX_SIZE || !g.x.is_finite() || !g.y.is_finite() {
        return None;
    }
    let xq = glyph::quantize(base_x + g.x * dpr);
    let yq = (base_y + g.y * dpr).round();
    let b = glyph::bitmap(face, style, g.id, size, dpr, 1.0, xq)?;
    let left = (xq.floor() as i64).saturating_add(b.left as i64);
    let top = (yq as i64).saturating_add(b.top as i64);
    Some((b, left, top))
}

pub(crate) fn visible_notdef(
    fonts: &Fonts,
    items: &[Item],
    dpr: f32,
    canvas: (u32, u32),
) -> Vec<char> {
    let mut clip = Clip::new(canvas, None, dpr);
    let mut drawn = Vec::new();
    for item in items {
        match item {
            Item::ClipText { rect } => clip = Clip::new(canvas, *rect, dpr),
            Item::Glyphs {
                face,
                size,
                color,
                x,
                baseline,
                glyphs,
                notdef,
            } if !notdef.is_empty() && color.a != 0 => {
                let face = (fonts.expect(*face), Synthetic::of(*face));
                let base = (x * dpr, (baseline * dpr).round());
                for group in notdef.chunk_by(|a, b| a.glyph == b.glyph) {
                    let n = group[0];
                    let g = &glyphs[n.glyph];
                    if clip.shows(face, *size, dpr, base, g, n.advance, *color) {
                        drawn.extend(group.iter().map(|n| n.ch));
                    }
                }
            }
            _ => {}
        }
    }
    drawn
}

pub(crate) fn inked_baselines(fonts: &Fonts, items: &[Item], dpr: f32, area: Rect) -> Vec<f32> {
    let clip = Clip::new((u32::MAX, u32::MAX), Some(area), dpr);
    items
        .iter()
        .filter_map(|item| match item {
            Item::Glyphs {
                face,
                size,
                color,
                x,
                baseline,
                glyphs,
                ..
            } if (area.y - size..area.y + area.h + 2.0 * size).contains(baseline) => {
                let face = (fonts.expect(*face), Synthetic::of(*face));
                let base = (x * dpr, (baseline * dpr).round());
                glyphs
                    .iter()
                    .any(|g| clip.shows(face, *size, dpr, base, g, 0.0, *color))
                    .then_some(*baseline)
            }
            _ => None,
        })
        .collect()
}

pub(crate) fn floor64(v: f32) -> f32 {
    (v * 64.0).floor() / 64.0
}

fn scale_shape(s: &Shape, dpr: f32) -> Shape {
    Shape {
        rect: shapes::scale_rect(s.rect, dpr),
        radii: s.radii.map(|v| v * dpr),
    }
}

impl Renderer<'_> {
    fn item(&mut self, item: &Item) {
        match item {
            Item::Fill { shape, color } => {
                if let Some(p) = shapes::path(&scale_shape(shape, self.dpr)) {
                    self.fill(&p, *color, FillRule::Winding);
                }
            }
            Item::ClippedFill { shape, clip, color } => {
                let d = self.dpr;
                if let (Some(p), Some(c)) = (
                    shapes::path(&scale_shape(shape, d)),
                    shapes::path(&scale_shape(clip, d)),
                ) {
                    self.clipped_fill(&p, &c, FillRule::Winding, *color, |_, _, c| c);
                }
            }
            Item::Border {
                shape,
                width,
                color,
            } => self.border(shape, *width, *color),
            Item::Ring {
                outer,
                inner,
                color,
            } => {
                let [outer, inner] =
                    [outer, inner].map(|s| shapes::path(&scale_shape(s, self.dpr)));
                match (outer, inner) {
                    (Some(outer), Some(inner)) => {
                        let outside = |_, _, c| 255 - c;
                        self.clipped_fill(&outer, &inner, FillRule::Winding, *color, outside);
                    }
                    (Some(outer), None) => self.fill(&outer, *color, FillRule::Winding),
                    _ => {}
                }
            }
            Item::OpenLeftBorder {
                rect,
                right_radius,
                clip,
                width,
                color,
            } => self.open_left_border(*rect, *right_radius, clip, *width, *color),
            Item::Icon { path, place, color } => {
                if let Some(p) = svg::icon(path, place.post_scale(self.dpr, self.dpr)) {
                    self.fill(&p, *color, FillRule::Winding);
                }
            }
            Item::Polygons { polygons, color } => {
                if let Some(p) = shapes::polygons(polygons, self.dpr) {
                    self.fill(&p, *color, FillRule::Winding);
                }
            }
            Item::Hatch {
                shape,
                clip,
                color,
                stripe,
                period,
            } => self.hatch(shape, clip, *color, *stripe, *period),
            Item::Glyphs {
                face,
                size,
                color,
                x,
                baseline,
                glyphs,
                ..
            } => self.glyphs(*face, *size, *color, *x, *baseline, glyphs),
            Item::ClipText { rect } => {
                self.clip = Clip::new((self.pm.width, self.pm.height), *rect, self.dpr);
            }
            Item::TextBackground {
                x0,
                x1,
                baseline,
                ascent,
                descent,
                padding_y,
                radii,
                color,
            } => {
                let d = self.dpr;
                let base = (baseline * d).round();
                let pad = floor64(padding_y * d);
                let (l, r) = ((x0 * d).round(), (x1 * d).round());
                let (t, b) = (
                    (base - ascent * d - pad).ceil(),
                    (base + descent * d + pad).floor(),
                );
                let shape = Shape {
                    rect: Rect {
                        x: l,
                        y: t,
                        w: r - l,
                        h: b - t,
                    },
                    radii: radii.map(|v| v * d),
                };
                if let Some(p) = shapes::path(&shape) {
                    self.fill(&p, *color, FillRule::Winding);
                }
            }
            Item::Image { rect, clip, bitmap } => self.image(*rect, clip, bitmap),
        }
    }

    fn image(&mut self, rect: Rect, clip: &Shape, bitmap: &Bitmap) {
        let d = self.dpr;
        let dev = shapes::scale_rect(rect, d);
        if !(dev.w > 0.0 && dev.h > 0.0) || bitmap.width == 0 || bitmap.height == 0 {
            return;
        }
        let Some(clip) = shapes::path(&scale_shape(clip, d)) else {
            return;
        };
        let Some(r) = self.region(&clip) else {
            return;
        };
        let cov = self.cover(&clip, FillRule::Winding, &r);
        let onto = [dev.x - r.left, dev.y - r.top, dev.w, dev.h];
        let picture = Upright::new(bitmap, onto, (r.w, r.h));
        let (xs, ys) = self.clip.visible(r.left as i64, r.w, r.top as i64, r.h);
        let shown = |pixels: &Range<i64>, tap: &Tap| pixels.contains(&i64::from(tap.pixel));
        for ty in picture.down.iter().filter(|tap| shown(&ys, tap)) {
            for tx in picture.across.iter().filter(|tap| shown(&xs, tap)) {
                let c = u32::from(cov[(ty.pixel * r.w + tx.pixel) as usize]);
                if c == 0 {
                    continue;
                }
                let src = picture.texel(*tx, *ty).map(u32::from);
                let hidden = 0xffff - src[3] * (c + 1);
                let behind = (hidden + (hidden >> 8)) >> 8;
                let x = r.left as i64 + i64::from(tx.pixel);
                let y = r.top as i64 + i64::from(ty.pixel);
                let i = ((y * i64::from(self.pm.width) + x) * 4) as usize;
                for (dst, src) in self.pm.rgba[i..i + 3].iter_mut().zip(src) {
                    *dst = ((src * (c + 1) + u32::from(*dst) * behind) >> 8).min(255) as u8;
                }
            }
        }
    }

    fn border(&mut self, shape: &Shape, width: f32, color: Rgba) {
        if !width.is_finite() || width <= 0.0 {
            return;
        }
        let outer = scale_shape(shape, self.dpr);
        let bw = width * self.dpr;
        let rect = outer.rect;
        let fitted = shapes::scale_radii(rect.w, rect.h, outer.radii);
        let inner = Shape {
            rect: Rect {
                x: rect.x + bw,
                y: rect.y + bw,
                w: rect.w - 2.0 * bw,
                h: rect.h - 2.0 * bw,
            },
            radii: fitted.map(|v| (v - bw).max(0.0)),
        };
        if let Some(ring) = shapes::ring(&outer, &inner) {
            self.fill(&ring, color, FillRule::EvenOdd);
        }
    }

    fn open_left_border(
        &mut self,
        rect: Rect,
        right_radius: f32,
        clip: &Shape,
        width: f32,
        color: Rgba,
    ) {
        if !width.is_finite() || width <= 0.0 {
            return;
        }
        let d = self.dpr;
        let bw = width * d;
        let r = right_radius * d;
        let rect = shapes::scale_rect(rect, d);
        let radii = shapes::scale_radii(rect.w, rect.h, Radii::corners(0.0, r, r, 0.0));
        let inner = Shape {
            rect: Rect {
                y: rect.y + bw,
                w: rect.w - bw,
                h: rect.h - 2.0 * bw,
                ..rect
            },
            radii: radii.map(|v| (v - bw).max(0.0)),
        };
        let (Some(ring), Some(c)) = (
            shapes::ring(&Shape { rect, radii }, &inner),
            shapes::path(&scale_shape(clip, d)),
        ) else {
            return;
        };
        self.clipped_fill(&ring, &c, FillRule::EvenOdd, color, |_, _, c| c);
    }

    fn hatch(&mut self, shape: &Shape, clip: &Shape, color: Rgba, stripe: f32, period: f32) {
        let valid = |v: f32| v.is_finite() && v > 0.0;
        if !valid(stripe) || !valid(period) {
            return;
        }
        let d = self.dpr;
        let (Some(p), Some(c)) = (
            shapes::path(&scale_shape(shape, d)),
            shapes::path(&scale_shape(clip, d)),
        ) else {
            return;
        };
        let (x0, y0) = (shape.rect.x * d, shape.rect.y * d);
        self.clipped_fill(&p, &c, FillRule::Winding, color, |x, y, c| {
            let along = (x + 0.5 - x0 + (y + 0.5 - y0)) / d * std::f32::consts::FRAC_1_SQRT_2;
            if along - (along / period).floor() * period < stripe {
                c
            } else {
                0
            }
        });
    }

    fn region(&self, path: &Figure) -> Option<Region> {
        let b = path.bounds();
        let visible = b.right() > 0.0
            && b.bottom() > 0.0
            && b.left() < self.pm.width as f32
            && b.top() < self.pm.height as f32;
        if !visible {
            return None;
        }
        let [near_x, near_y, far_x, far_y] = self.reach();
        let left = b.left().floor().max(near_x);
        let top = b.top().floor().max(near_y);
        let w = (b.right().ceil().min(far_x) - left).max(0.0) as u32;
        let h = (b.bottom().ceil().min(far_y) - top).max(0.0) as u32;
        (w > 0 && h > 0).then_some(Region { left, top, w, h })
    }

    fn fill(&mut self, path: &Figure, color: Rgba, rule: FillRule) {
        if color.a == 0 {
            return;
        }
        let Some(r) = self.region(path) else {
            return;
        };
        let area = r.area();
        let reach = self.reach();
        let (xs, ys) = self.clip.visible(area.left, area.w, area.top, area.h);
        let width = self.pm.width as usize;
        let (pixels, _) = self.pm.rgba.as_chunks_mut::<4>();
        let mut runs = Vec::new();
        walk::scan(path, rule, &area, reach, |rows, from, covers| {
            runs.clear();
            let mut start = from as i64;
            for run in covers.chunk_by(|a, b| a == b) {
                let end = start + run.len() as i64;
                let shown = start.max(xs.start)..end.min(xs.end);
                if run[0] != 0 && !shown.is_empty() {
                    let place = |x: i64| (area.left + x) as usize;
                    runs.push((place(shown.start)..place(shown.end), run[0]));
                }
                start = end;
            }
            let rows = rows.start.max(area.top + ys.start)..rows.end.min(area.top + ys.end);
            for y in rows {
                let row = &mut pixels[y as usize * width..][..width];
                for (run, raw) in &runs {
                    let run = &mut row[run.clone()];
                    if *raw == 255 && color.a == 255 {
                        run.fill([color.r, color.g, color.b, 255]);
                        continue;
                    }
                    let ink = FillInk::new(color, *raw);
                    for px in run {
                        ink.over(px);
                    }
                }
            }
        });
    }

    fn cover(&self, path: &Figure, rule: FillRule, r: &Region) -> Vec<u8> {
        walk::cover(path, rule, &r.area(), self.reach(), false, false).0
    }

    fn reach(&self) -> [f32; 4] {
        let (w, h) = (self.pm.width as f32, self.pm.height as f32);
        [-OUTSIDE, -OUTSIDE, w + OUTSIDE, h + OUTSIDE]
    }

    fn clipped_fill(
        &mut self,
        path: &Figure,
        clip: &Figure,
        rule: FillRule,
        color: Rgba,
        share: impl Fn(f32, f32, u8) -> u8,
    ) {
        if color.a == 0 {
            return;
        }
        let Some(r) = self.region(path) else {
            return;
        };
        let mut cov = self.cover(path, rule, &r);
        let clip = self.cover(clip, FillRule::Winding, &r);
        for (i, (a, b)) in cov.iter_mut().zip(clip).enumerate() {
            let (x, y) = ((i as u32 % r.w) as f32, (i as u32 / r.w) as f32);
            let b = share(r.left + x, r.top + y, b);
            *a = ((*a as u32 * b as u32 + 127) / 255) as u8;
        }
        self.blit(
            &cov,
            (r.w, r.h),
            (r.left as i64, r.top as i64),
            |raw, px| FillInk::new(color, raw).over(px),
        );
    }

    fn glyphs(
        &mut self,
        face: FaceId,
        size: f32,
        color: Rgba,
        x: f32,
        baseline: f32,
        glyphs: &[GlyphPos],
    ) {
        if !size.is_finite()
            || size <= 0.0
            || !x.is_finite()
            || !baseline.is_finite()
            || color.a == 0
        {
            return;
        }
        let Some(f) = self.fonts.face(face) else {
            return;
        };
        let d = self.dpr;
        let base_x = x * d;
        let base_y = (baseline * d).round();
        let style = Synthetic::of(face);
        if f.is_emoji() {
            let size_dev = size * d;
            for g in glyphs {
                let (x, y) = (base_x + g.x * d, base_y + g.y * d);
                if let Some(s) = emoji::sprite((f, style), g.id, size_dev, x, y) {
                    self.blit_premul(&s.data, s.w, s.h, s.left as i64, s.top as i64);
                }
            }
            return;
        }
        let size_dev = floor64(size * d);
        let lut = glyph::gamma_table(color);
        for g in glyphs {
            let Some((b, left, top)) = positioned_glyph((f, style), size_dev, base_x, base_y, d, g)
            else {
                continue;
            };
            self.blit(&b.data, (b.w, b.h), (left, top), |raw, px| {
                FillInk::new(color, lut[raw as usize]).over(px);
            });
        }
    }

    fn blit(
        &mut self,
        coverage: &[u8],
        (w, h): (u32, u32),
        (left, top): (i64, i64),
        ink: impl Fn(u8, &mut [u8; 4]),
    ) {
        let (xs, ys) = self.clip.visible(left, w, top, h);
        let pw = self.pm.width as i64;
        let (pixels, _) = self.pm.rgba.as_chunks_mut::<4>();
        for y in ys {
            for x in xs.clone() {
                let raw = coverage[(y * i64::from(w) + x) as usize];
                if raw != 0 {
                    ink(raw, &mut pixels[((top + y) * pw + left + x) as usize]);
                }
            }
        }
    }

    fn blit_premul(&mut self, src: &[u8], w: u32, h: u32, left: i64, top: i64) {
        let pw = self.pm.width as i64;
        let (xs, ys) = self.clip.visible(left, w, top, h);
        for y in ys {
            let py = top + y;
            for x in xs.clone() {
                let px = left + x;
                let s = ((y * w as i64 + x) * 4) as usize;
                let a = src[s + 3] as u32;
                if a == 0 {
                    continue;
                }
                let i = ((py * pw + px) * 4) as usize;
                let inv = 256 - a;
                for k in 0..3 {
                    let d = self.pm.rgba[i + k] as u32;
                    self.pm.rgba[i + k] = (src[s + k] as u32 + ((d * inv) >> 8)).min(255) as u8;
                }
            }
        }
    }
}

fn visible(origin: i64, len: u32, extent: i64) -> std::ops::Range<i64> {
    let start = origin.saturating_neg().clamp(0, len as i64);
    let end = extent.saturating_sub(origin).clamp(0, len as i64);
    start..end.max(start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::Notdef;
    use crate::fonts::FamilyList;
    use skrifa::MetadataProvider;

    #[test]
    fn a_missing_character_shows_only_where_its_ink_is_in_the_clip() {
        let fonts = Fonts::new();
        let face = fonts.primary(&FamilyList::parse("Noto Sans"), 400, false);
        let ring = fonts.expect(face).font_ref().charmap().map('O').unwrap();
        let shown = |x: f32| {
            let clip = Rect {
                x,
                y: 24.0,
                w: 4.0,
                h: 4.0,
            };
            let letter = Item::Glyphs {
                face,
                size: 40.0,
                color: Rgba::BLACK,
                x: 10.0,
                baseline: 40.0,
                glyphs: vec![GlyphPos {
                    id: ring.to_u32(),
                    x: 0.0,
                    y: 0.0,
                }],
                notdef: vec![Notdef {
                    ch: 'O',
                    glyph: 0,
                    advance: 31.0,
                }],
            };
            let items = [Item::ClipText { rect: Some(clip) }, letter];
            visible_notdef(&fonts, &items, 1.0, (60, 60))
        };
        assert_eq!(shown(12.0), ['O']);
        assert!(shown(24.0).is_empty());
    }
}
