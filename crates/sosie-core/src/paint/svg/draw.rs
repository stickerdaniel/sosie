use super::canvas::{Budget, Canvas, Clip, Cover, Frame, Region, Solid, Source};
use super::color::{self, Color};
use super::filter::Filter;
use super::style::{self, Paint, Style};
use super::{path, text, transform, Svg, MAX_IMAGE_DEPTH};
use crate::color::Rgba;
use crate::fonts::Fonts;
use crate::github::html::NodeId;
use crate::limits::{LimitError, Limits};
use crate::paint::images::{self, Bitmap};
use crate::paint::{glyph, ImageError};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use tiny_skia::{FillRule, LineJoin, Path, PathBuilder, Rect, Stroke, StrokeDash, Transform};

const MAX_USE_DEPTH: usize = 8;
const MAX_TILE: f32 = 4e6;
const MAX_HREF_DEPTH: usize = 8;
const DASH_WORK: u64 = 1 << 10;

const UNRENDERED: [&str; 15] = [
    "defs",
    "linearGradient",
    "radialGradient",
    "clipPath",
    "mask",
    "pattern",
    "filter",
    "marker",
    "symbol",
    "title",
    "desc",
    "metadata",
    "style",
    "script",
    "stop",
];

const SHAPES: [&str; 7] = [
    "circle", "ellipse", "line", "path", "polygon", "polyline", "rect",
];

pub(super) type Done = Result<(), ImageError>;
type Held = (Box<dyn Source>, u64);

pub(super) struct Renderer<'a> {
    pub svg: &'a Svg,
    pub fonts: &'a Fonts,
    limits: &'a Limits,
    pub budget: &'a mut Budget,
    pub missing: &'a mut BTreeSet<&'static str>,
    depth: usize,
    level: usize,
    uses: Vec<NodeId>,
    pub viewport: (f32, f32),
    space: Transform,
    pub outlines: HashMap<text::Key, Option<Rc<Path>>>,
    pub masks: text::Masks,
}

pub(super) fn premul(c: Rgba, opacity: f32) -> [u8; 4] {
    let a = (c.a as f32 * opacity).round().clamp(0.0, 255.0) as u32;
    let p = |v: u8| ((v as u32 * a + 127) / 255) as u8;
    [p(c.r), p(c.g), p(c.b), a as u8]
}

pub(super) fn view_box(vb: [f32; 4], par: &str, w: f32, h: f32) -> Transform {
    let (sx, sy) = (w / vb[2], h / vb[3]);
    let mut parts = par.split_ascii_whitespace();
    let align = parts.next().unwrap_or("xMidYMid");
    if align == "none" {
        return Transform::from_row(sx, 0.0, 0.0, sy, -vb[0] * sx, -vb[1] * sy);
    }
    let s = if parts.next() == Some("slice") {
        sx.max(sy)
    } else {
        sx.min(sy)
    };
    let free = |len: f32, inner: f32, key: &str| match key {
        "Min" => 0.0,
        "Max" => len - inner,
        _ => (len - inner) / 2.0,
    };
    let (ax, ay) = (
        align.get(1..4).unwrap_or("Mid"),
        align.get(5..8).unwrap_or("Mid"),
    );
    let tx = free(w, vb[2] * s, ax) - vb[0] * s;
    let ty = free(h, vb[3] * s, ay) - vb[1] * s;
    Transform::from_row(s, 0.0, 0.0, s, tx, ty)
}

fn rect_path(r: Rect) -> Path {
    PathBuilder::from_rect(r)
}

fn bbox_transform(b: Rect) -> Transform {
    Transform::from_row(b.width(), 0.0, 0.0, b.height(), b.x(), b.y())
}

fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (Some(a), Some(b)) => Rect::from_ltrb(
            a.left().min(b.left()),
            a.top().min(b.top()),
            a.right().max(b.right()),
            a.bottom().max(b.bottom()),
        ),
        (a, b) => a.or(b),
    }
}

pub(super) struct Shape<'p> {
    fill: &'p Path,
    line: &'p Path,
    framed: bool,
}

impl<'p> From<&'p Path> for Shape<'p> {
    fn from(p: &'p Path) -> Shape<'p> {
        Shape {
            fill: p,
            line: p,
            framed: false,
        }
    }
}

impl Shape<'_> {
    fn frame(&self, style: &Style, ctm: Transform) -> Option<Frame> {
        let straight = (ctm.kx, ctm.ky) == (0.0, 0.0) || (ctm.sx, ctm.sy) == (0.0, 0.0);
        let sharp = style.join == LineJoin::Miter && style.miter >= std::f32::consts::SQRT_2;
        let plain = straight && sharp && style.dash.is_empty() && !style.crisp;
        let r = (plain && self.framed).then(|| mapped(self.line.bounds(), ctm))??;
        let w = style.stroke_width;
        let width = (w * (ctm.sx + ctm.kx).abs(), w * (ctm.sy + ctm.ky).abs());
        Some(Frame::line(&r, width))
    }
}

fn mapped(r: Rect, t: Transform) -> Option<Rect> {
    rect_path(r).transform(t).map(|p| p.bounds())
}

const OKLAB_STEPS: usize = 256;
const OKLAB_WORK: u64 = 200 * OKLAB_STEPS as u64;

fn ramp(stops: &[(f32, Color)]) -> Vec<(f32, [f32; 4])> {
    let flat = |(offset, c): (f32, Color)| {
        let [r, g, b] = c.srgb.map(|v| v.clamp(0.0, 1.0));
        (offset, [r, g, b, c.alpha])
    };
    if stops.iter().all(|(_, c)| c.legacy) {
        return stops.iter().copied().map(flat).collect();
    }
    let between = |pair: &[(f32, Color)]| {
        let ((o0, c0), (o1, c1)) = (pair[0], pair[1]);
        let (a, b) = (c0.oklab(), c1.oklab());
        (0..OKLAB_STEPS).map(move |k| {
            let t = k as f32 / OKLAB_STEPS as f32;
            let lab = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * f64::from(t));
            let alpha = c0.alpha + (c1.alpha - c0.alpha) * t;
            (o0 + (o1 - o0) * t, Color::from_oklab(lab, alpha))
        })
    };
    let last = stops.last().copied();
    stops
        .windows(2)
        .flat_map(between)
        .chain(last)
        .map(flat)
        .collect()
}

struct Gradient {
    inv: Transform,
    radial: Option<[f32; 5]>,
    line: [f32; 4],
    stops: Vec<(f32, [f32; 4])>,
    spread: u8,
    opacity: f32,
}

impl Source for Gradient {
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let mut p = tiny_skia::Point::from_xy(x, y);
        self.inv.map_point(&mut p);
        let t = match self.radial {
            None => {
                let [x1, y1, x2, y2] = self.line;
                let (dx, dy) = (x2 - x1, y2 - y1);
                let len = dx * dx + dy * dy;
                if len > 0.0 {
                    ((p.x - x1) * dx + (p.y - y1) * dy) / len
                } else {
                    0.0
                }
            }
            Some([cx, cy, r, fx, fy]) => {
                let (cdx, cdy) = (cx - fx, cy - fy);
                let (pdx, pdy) = (p.x - fx, p.y - fy);
                let a = cdx * cdx + cdy * cdy - r * r;
                let b = pdx * cdx + pdy * cdy;
                let c = pdx * pdx + pdy * pdy;
                if a.abs() < 1e-6 {
                    if b != 0.0 {
                        c / (2.0 * b)
                    } else {
                        0.0
                    }
                } else {
                    (b - (b * b - a * c).max(0.0).sqrt()) / a
                }
            }
        };
        let t = match self.spread {
            1 => {
                let m = t.rem_euclid(2.0);
                if m > 1.0 {
                    2.0 - m
                } else {
                    m
                }
            }
            2 => t.rem_euclid(1.0),
            _ => t.clamp(0.0, 1.0),
        };
        let at = self.stops.partition_point(|(o, _)| *o <= t);
        let c = if at == 0 {
            self.stops[0].1
        } else if at == self.stops.len() {
            self.stops[at - 1].1
        } else {
            let ((o0, c0), (o1, c1)) = (self.stops[at - 1], self.stops[at]);
            let f = if o1 > o0 { (t - o0) / (o1 - o0) } else { 1.0 };
            std::array::from_fn(|k| c0[k] + (c1[k] - c0[k]) * f)
        };
        let a = (c[3] * self.opacity).clamp(0.0, 1.0) * 255.0;
        [c[0] * a, c[1] * a, c[2] * a, a]
    }
}

struct Picture<'b> {
    bitmap: &'b Bitmap,
    inv: Transform,
}

impl Source for Picture<'_> {
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let mut p = tiny_skia::Point::from_xy(x, y);
        self.inv.map_point(&mut p);
        images::sample(self.bitmap, p.x - 0.5, p.y - 0.5).map(|v| v as f32)
    }
}

struct Tile {
    drawn: Canvas,
    inv: Transform,
    opacity: f32,
}

impl Source for Tile {
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let mut p = tiny_skia::Point::from_xy(x, y);
        self.inv.map_point(&mut p);
        let (x, y) = (p.x - 0.5, p.y - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let (across, down) = (x - left, y - top);
        let texel = |x: i64, y: i64| {
            let x = x.rem_euclid(i64::from(self.drawn.w));
            let y = y.rem_euclid(i64::from(self.drawn.h));
            let at = (y * i64::from(self.drawn.w) + x) as usize * 4;
            [0, 1, 2, 3].map(|k| f32::from(self.drawn.px[at + k]))
        };
        let (left, top) = (left as i64, top as i64);
        let row = |y| {
            let (a, b) = (texel(left, y), texel(left + 1, y));
            [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * across)
        };
        let (a, b) = (row(top), row(top + 1));
        [0, 1, 2, 3].map(|k| (a[k] + (b[k] - a[k]) * down) * self.opacity)
    }
}

impl<'a> Renderer<'a> {
    pub fn new(
        svg: &'a Svg,
        fonts: &'a Fonts,
        limits: &'a Limits,
        budget: &'a mut Budget,
        missing: &'a mut BTreeSet<&'static str>,
        depth: usize,
    ) -> Renderer<'a> {
        missing.extend(&svg.missing);
        Renderer {
            svg,
            fonts,
            limits,
            budget,
            missing,
            depth,
            level: 0,
            uses: Vec::new(),
            viewport: (300.0, 150.0),
            space: Transform::identity(),
            outlines: HashMap::new(),
            masks: text::Masks::default(),
        }
    }

    fn refers(&self, id: NodeId, prop: &str) -> bool {
        self.svg
            .value(id, prop)
            .is_some_and(|v| match style::url(v) {
                Some((key, _)) => self.svg.ids.contains_key(key),
                None => v.contains('('),
            })
    }

    pub fn charge(&mut self, id: NodeId) -> Done {
        self.budget.visit()?;
        self.budget.spend(self.svg.weight(id))
    }

    fn gradient(&self, id: NodeId) -> Option<NodeId> {
        let tag = self.svg.tree.name(id)?;
        ["linearGradient", "radialGradient"]
            .contains(&tag)
            .then_some(id)
    }

    fn template(&self, id: NodeId) -> Option<NodeId> {
        self.gradient(self.href(id)?)
    }

    pub fn charge_paint(&mut self, paint: &Paint) -> Done {
        let Paint::Server(key, _) = paint else {
            return Ok(());
        };
        self.budget.spend(key.len() as u64)?;
        let server = self.svg.ids.get(&**key);
        let mut at = server.and_then(|&id| self.gradient(id));
        for _ in 0..MAX_HREF_DEPTH {
            let Some(g) = at else { break };
            self.budget.spend(self.svg.weight(g))?;
            let stops = self.svg.tree.children(g);
            let oklab = stops
                .iter()
                .filter_map(|&k| self.svg.value(k, "stop-color"))
                .filter_map(|v| color::read(v).color())
                .any(|c| !c.legacy);
            if oklab {
                self.budget.spend(stops.len() as u64 * OKLAB_WORK)?;
            }
            at = self.template(g);
        }
        Ok(())
    }

    fn enter(&mut self) -> Done {
        if self.level >= self.limits.max_nesting {
            return Err(ImageError::Limit(LimitError::SvgWork));
        }
        self.level += 1;
        Ok(())
    }

    pub fn attr(&self, id: NodeId, name: &str) -> Option<&'a str> {
        self.svg.tree.attr(id, name)
    }

    pub fn len(&self, id: NodeId, name: &str, axis: u8, em: f32) -> Option<f32> {
        let (w, h) = self.viewport;
        let base = match axis {
            0 => w,
            1 => h,
            _ => ((w * w + h * h) / 2.0).sqrt(),
        };
        let own = self.svg.declared(id, name);
        style::length(own.or_else(|| self.attr(id, name))?, em, base)
    }

    pub fn document(&mut self, base: Transform, size: (f32, f32), canvas: &mut Canvas) -> Done {
        let root = self.svg.root;
        let (vb, par) = self.svg.frame(size);
        self.viewport = (vb[2], vb[3]);
        if let Some(whole) = Rect::from_xywh(0.0, 0.0, canvas.w as f32, canvas.h as f32) {
            self.ground(root, whole, canvas, None)?;
        }
        self.space = view_box(vb, par, size.0, size.1);
        let ctm = base.pre_concat(self.space);
        self.node(root, &Style::default(), ctm, canvas, None)
    }

    fn ground(
        &mut self,
        root: NodeId,
        area: Rect,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let svg = self.svg;
        let Some(value) = svg.declared(root, "background-color") else {
            return Ok(());
        };
        let current = value.eq_ignore_ascii_case("currentcolor");
        let color = match color::read(value).color() {
            Some(color) => color.into(),
            None if current => Style::default().cascade(|p| svg.value(root, p)).color,
            None => return Ok(()),
        };
        let source = Solid(premul(color, 1.0));
        canvas.fill(
            &rect_path(area),
            FillRule::Winding,
            false,
            clip,
            &source,
            self.budget,
        )
    }

    pub fn node(
        &mut self,
        id: NodeId,
        parent: &Style,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let svg = self.svg;
        let Some(tag) = svg.tree.name(id) else {
            return Ok(());
        };
        self.charge(id)?;
        if svg.value(id, "display") == Some("none") {
            return Ok(());
        }
        if UNRENDERED.contains(&tag) {
            return Ok(());
        }
        self.enter()?;
        let style = parent.cascade(|p| svg.value(id, p));
        let (own, _) = self.own_transform(id, &style)?;
        let mut ctm = ctm.pre_concat(own);
        let saved = (self.viewport, self.space);
        self.space = self.space.pre_concat(own);
        let mut viewport_clip = None;
        if tag == "svg" && id != svg.root {
            let Some((frame, inside, viewport)) = self.window(id, &style) else {
                self.level -= 1;
                return Ok(());
            };
            if let Some(r) = rect_path(frame).transform(ctm) {
                viewport_clip = Some(canvas.clip(&r, FillRule::Winding, self.budget)?);
            }
            ctm = ctm.pre_concat(inside);
            self.space = self.space.pre_concat(inside);
            self.viewport = viewport;
        }
        self.effects(id, tag, &style, ctm, canvas, clip, viewport_clip)?;
        (self.viewport, self.space) = saved;
        self.level -= 1;
        Ok(())
    }

    pub fn zoom(&self, text: &Style) -> f32 {
        let Transform { sx, ky, kx, sy, .. } = self.space;
        let squares = [sx, ky, kx, sy].map(|v| f64::from(v) * f64::from(v));
        let zoom = (squares.iter().sum::<f64>() / 2.0).sqrt() as f32;
        if text.geometric || zoom == 0.0 {
            1.0
        } else {
            zoom
        }
    }

    pub fn own_transform(
        &mut self,
        id: NodeId,
        style: &Style,
    ) -> Result<(Transform, Option<Option<Rect>>), ImageError> {
        let svg = self.svg;
        if id == svg.root {
            return Ok(Default::default());
        }
        let css = svg.declared(id, "transform");
        let css = css.map(|v| transform::css(v).unwrap_or_default());
        let origin = match svg.declared(id, "transform-origin") {
            Some(v) => transform::origin(v, false).ok(),
            None => {
                let own = self.attr(id, "transform-origin");
                own.and_then(|v| transform::origin(v, true).ok())
            }
        };
        let attribute = self.attr(id, "transform").map(style::transform);
        let matrix = |size| match &css {
            Some(operations) => transform::matrix(operations, size),
            None => attribute.unwrap_or_default(),
        };
        if css.is_none() && attribute.is_none() {
            return Ok(Default::default());
        }
        let filled = svg.declared(id, "transform-box") == Some("fill-box");
        let mut known = None;
        let mut area = Rect::from_xywh(0.0, 0.0, self.viewport.0, self.viewport.1);
        if filled && svg.tree.name(id) == Some("svg") {
            self.missing.insert("transform-box");
        } else if filled {
            let outer = self.space;
            self.space = outer.pre_concat(matrix((0.0, 0.0)));
            let b = self.bbox(id, style)?;
            self.space = outer;
            known = Some(b);
            let (x, y) = match svg.tree.name(id) {
                Some("use") => self.corner(id, style.size),
                _ => (0.0, 0.0),
            };
            area = b.and_then(|b| mapped(b, Transform::from_translate(-x, -y)));
        }
        let area = area.or(Rect::from_xywh(0.0, 0.0, 0.0, 0.0));
        let Some(area) = area else {
            return Ok((matrix((0.0, 0.0)), known));
        };
        let own = matrix((area.width(), area.height()));
        let own = match origin {
            None if known.is_none() => own,
            _ => transform::around(own, transform::point(origin.unwrap_or_default(), area)),
        };
        Ok((own, known))
    }

    fn corner(&self, id: NodeId, size: f32) -> (f32, f32) {
        let at = |name: &str, axis: u8| self.len(id, name, axis, size).unwrap_or(0.0);
        (at("x", 0), at("y", 1))
    }

    fn window(&self, id: NodeId, style: &Style) -> Option<(Rect, Transform, (f32, f32))> {
        let at = |name: &str, axis: u8| self.len(id, name, axis, style.size);
        let place = |name: &str, percent: f32| {
            let own = self.attr(id, name);
            own.and_then(|v| style::length(v, style.size, percent))
        };
        let x = place("x", self.viewport.0).unwrap_or(0.0);
        let y = place("y", self.viewport.1).unwrap_or(0.0);
        let w = at("width", 0).unwrap_or(self.viewport.0);
        let h = at("height", 1).unwrap_or(self.viewport.1);
        let frame = Rect::from_xywh(x, y, w, h).filter(|_| w > 0.0 && h > 0.0)?;
        let view = self.svg.view_box(id).unwrap_or([0.0, 0.0, w, h]);
        let par = self.attr(id, "preserveAspectRatio").unwrap_or("");
        let inside = Transform::from_translate(x, y).pre_concat(view_box(view, par, w, h));
        Some((frame, inside, (view[2], view[3])))
    }

    #[allow(clippy::too_many_arguments)]
    fn effects(
        &mut self,
        id: NodeId,
        tag: &str,
        style: &Style,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
        mut own: Option<Clip>,
    ) -> Done {
        let svg = self.svg;
        let opacity = svg
            .value(id, "opacity")
            .and_then(style::opacity)
            .unwrap_or(1.0);
        if opacity <= 0.0 {
            if let Some(o) = own {
                self.budget.free(o);
            }
            return Ok(());
        }
        let refer = |prop: &str, want: &str| {
            svg.value(id, prop)
                .and_then(style::url)
                .and_then(|(key, _)| svg.ids.get(key).copied())
                .filter(|&r| svg.tree.name(r) == Some(want))
        };
        let (clip_ref, mask_ref, filter_ref) = (
            refer("clip-path", "clipPath"),
            refer("mask", "mask"),
            refer("filter", "filter"),
        );
        for used in [clip_ref, mask_ref, filter_ref].into_iter().flatten() {
            self.budget.spend(svg.weight(used))?;
        }
        let bbox = if clip_ref.is_some() || mask_ref.is_some() || filter_ref.is_some() {
            self.bbox(id, style)?
        } else {
            None
        };
        if let Some(c) = clip_ref {
            let shape = self.clip_path(c, style, ctm, bbox, canvas)?;
            own = Some(match own {
                Some(mut o) => {
                    o.intersect(&shape, self.budget)?;
                    self.budget.free(shape);
                    o
                }
                None => shape,
            });
        }
        let filter = match filter_ref {
            Some(f) => self.filter(f, bbox, ctm)?,
            None => None,
        };
        let idle = filter_ref.is_some_and(|f| self.keeps_colors(f));
        for (prop, drawn) in [
            ("clip-path", clip_ref.is_some()),
            ("filter", filter.is_some() || idle),
            ("mask", mask_ref.is_some()),
        ] {
            if !drawn && self.refers(id, prop) {
                self.missing.insert(prop);
            }
        }
        let one_paint =
            SHAPES.contains(&tag) && (style.fill == Paint::None || style.stroke == Paint::None);
        let faded = Style {
            fill_opacity: style.fill_opacity * opacity,
            stroke_opacity: style.stroke_opacity * opacity,
            ..style.clone()
        };
        let (style, opacity) = if one_paint && mask_ref.is_none() && filter.is_none() {
            (&faded, 1.0)
        } else {
            (style, opacity)
        };
        if opacity >= 1.0 && mask_ref.is_none() && filter.is_none() {
            let combined = match (clip, own) {
                (Some(outer), Some(mut o)) => {
                    o.intersect(outer, self.budget)?;
                    Some(o)
                }
                (None, o) => o,
                (Some(outer), None) => {
                    return self.content(id, tag, style, ctm, canvas, Some(outer))
                }
            };
            self.content(id, tag, style, ctm, canvas, combined.as_ref())?;
            if let Some(c) = combined {
                self.budget.free(c);
            }
            return Ok(());
        }
        self.budget
            .spend(u64::from(canvas.w) * u64::from(canvas.h))?;
        let margin = filter.as_ref().map_or(0, Filter::margin);
        let (w, h) = (canvas.w + 2 * margin, canvas.h + 2 * margin);
        let mut layer = Canvas::reserve(w, h, self.budget)?;
        let shifted = ctm.post_translate(margin as f32, margin as f32);
        self.content(id, tag, style, shifted, &mut layer, None)?;
        if let Some(filter) = &filter {
            self.filtered(filter, &mut layer)?;
        }
        if let Some(o) = own {
            layer.multiply(&o);
            self.budget.free(o);
        }
        if let Some(m) = mask_ref {
            let alpha = self.mask(m, style, ctm, bbox, canvas)?;
            layer.multiply(&alpha);
            self.budget.free(alpha);
        }
        if let Some(outer) = clip {
            layer.multiply(outer);
        }
        canvas.composite(&layer, (opacity * 255.0).round() as u32);
        self.budget.release(layer.bytes());
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn content(
        &mut self,
        id: NodeId,
        tag: &str,
        style: &Style,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let svg = self.svg;
        match tag {
            "g" | "a" | "svg" => {
                for &k in svg.tree.children(id) {
                    self.node(k, style, ctm, canvas, clip)?;
                }
                Ok(())
            }
            "switch" => match self.first(id) {
                Some(k) => self.node(k, style, ctm, canvas, clip),
                None => Ok(()),
            },
            "use" => {
                let Some(target) = self.href(id) else {
                    return Ok(());
                };
                if self.uses.len() >= MAX_USE_DEPTH || self.uses.contains(&target) {
                    return Ok(());
                }
                if svg.tree.name(target) == Some("symbol") {
                    self.missing.insert("symbol");
                }
                let (x, y) = self.corner(id, style.size);
                self.uses.push(target);
                let done = self.node(
                    target,
                    style,
                    ctm.pre_concat(Transform::from_translate(x, y)),
                    canvas,
                    clip,
                );
                self.uses.pop();
                done
            }
            "text" => self.text(id, style, ctm, canvas, clip),
            "foreignObject" => self.foreign(id, style, ctm, canvas, clip),
            "image" => self.image(id, style, ctm, canvas, clip),
            _ => {
                let Some(fill) = self.geometry(id, tag, style, Some(ctm)) else {
                    return Ok(());
                };
                let line = match style.stroke {
                    Paint::None => None,
                    _ => self.geometry(id, tag, style, None),
                };
                let line = line.as_ref().unwrap_or(&fill);
                let scale = self.dash_scale(id, tag, line, style)?;
                let scaled = scale.map(|k| Style {
                    dash: style.dash.iter().map(|d| d * k).collect(),
                    dash_offset: style.dash_offset * k,
                    ..style.clone()
                });
                let (rx, ry) = self.radii(id, tag, style).unwrap_or_default();
                let shape = Shape {
                    fill: &fill,
                    line,
                    framed: tag == "rect" && rx <= 0.0 && ry <= 0.0,
                };
                self.paint_path(shape, scaled.as_ref().unwrap_or(style), ctm, canvas, clip)
            }
        }
    }

    fn first(&self, id: NodeId) -> Option<NodeId> {
        let mut children = self.svg.tree.children(id).iter().copied();
        children.find(|&k| self.svg.tree.name(k).is_some())
    }

    pub fn href(&self, id: NodeId) -> Option<NodeId> {
        let key = self.attr(id, "href")?.trim().strip_prefix('#')?;
        self.svg.ids.get(key).copied()
    }

    pub fn paint_path(
        &mut self,
        shape: Shape,
        style: &Style,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        if !style.visible {
            return Ok(());
        }
        let boxed = [&style.fill, &style.stroke].map(|p| matches!(p, Paint::Server(..)));
        let bbox = if boxed.contains(&true) {
            path::tight_box(shape.line)
        } else {
            shape.line.bounds()
        };
        self.charge_paint(&style.fill)?;
        self.charge_paint(&style.stroke)?;
        if style.stroke_first {
            self.paint_line(&shape, style, bbox, ctm, canvas, clip)?;
        }
        let paint = self.painted(&style.fill, style.fill_opacity, bbox, ctm, style.color)?;
        if let Some((src, bytes)) = paint {
            let dev = shape.fill.clone().transform(ctm);
            let exact = shape.framed && !style.crisp;
            let sides = dev.as_ref().filter(|_| exact).and_then(glyph::upright_rect);
            if let Some(sides) = sides {
                canvas.frame(&Frame::full(sides), clip, src.as_ref(), self.budget)?;
            } else if let Some(dev) = dev {
                canvas.fill(
                    &dev,
                    style.fill_rule,
                    style.crisp,
                    clip,
                    src.as_ref(),
                    self.budget,
                )?;
            }
            self.budget.release(bytes);
        }
        if !style.stroke_first {
            self.paint_line(&shape, style, bbox, ctm, canvas, clip)?;
        }
        Ok(())
    }

    fn paint_line(
        &mut self,
        shape: &Shape,
        style: &Style,
        bbox: Rect,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        if style.stroke_width <= 0.0 {
            return Ok(());
        }
        let p = shape.line;
        let stroke = self.painted(&style.stroke, style.stroke_opacity, bbox, ctm, style.color)?;
        if let Some((src, bytes)) = stroke {
            let detail = tiny_skia::PathStroker::compute_resolution_scale(&ctm);
            let wide = [(ctm.sx, ctm.ky), (ctm.kx, ctm.sy)].map(|(x, y)| {
                let (x, y) = (style.stroke_width * x.abs(), style.stroke_width * y.abs());
                x.max(y) + x.min(y) / 2.0
            });
            if let Some(frame) = shape.frame(style, ctm) {
                canvas.frame(&frame, clip, src.as_ref(), self.budget)?;
            } else if !style.crisp && wide.iter().all(|w| *w <= 1.0) {
                let dashed = self.dashed(shape.fill, style, detail)?;
                if let Some(dev) = dashed.and_then(|d| d.transform(ctm)) {
                    let share = ((wide[0] + wide[1]) / 2.0 * 256.0) as u32;
                    let alpha = (255 * share) >> 8;
                    canvas.hairline(&dev, style.cap, alpha, clip, src.as_ref(), self.budget)?;
                }
            } else if let Some(dev) = self
                .stroke(p, style, detail)?
                .and_then(|p| p.transform(ctm))
            {
                canvas.fill(
                    &dev,
                    FillRule::Winding,
                    style.crisp,
                    clip,
                    src.as_ref(),
                    self.budget,
                )?;
            }
            self.budget.release(bytes);
        }
        Ok(())
    }

    pub fn painted(
        &mut self,
        paint: &Paint,
        opacity: f32,
        bbox: Rect,
        ctm: Transform,
        current: Rgba,
    ) -> Result<Option<Held>, ImageError> {
        if let Some(tile) = self.tile(paint, opacity, bbox, ctm)? {
            let bytes = tile.drawn.bytes();
            return Ok(Some((Box::new(tile), bytes)));
        }
        let source = self.source(paint, opacity, bbox, ctm, current);
        Ok(source.map(|source| (source, 0)))
    }

    pub fn path_length(&self, id: NodeId) -> Option<f32> {
        let own = self.attr(id, "pathLength").map(style::numbers)?;
        let own = match own.as_deref() {
            Some([own]) => *own,
            _ => 0.0,
        };
        Some(own).filter(|own| *own >= 0.0)
    }

    fn dash_scale(
        &mut self,
        id: NodeId,
        tag: &str,
        p: &Path,
        style: &Style,
    ) -> Result<Option<f32>, ImageError> {
        if style.dash.is_empty() || style.stroke == Paint::None {
            return Ok(None);
        }
        let Some(own) = self.path_length(id) else {
            return Ok(None);
        };
        let radii = self.radii(id, tag, style).unwrap_or_default();
        Ok(Some(path::length(p, radii, 1.0, self.budget)? / own))
    }

    fn dashed(&mut self, p: &Path, style: &Style, detail: f32) -> Result<Option<Path>, ImageError> {
        if style.dash.is_empty() {
            return Ok(Some(p.clone()));
        }
        self.budget.spend(dash_cost(p, &style.dash))?;
        path::length(p, (0.0, 0.0), detail, self.budget)?;
        let mut dash = style.dash.to_vec();
        if dash.len() % 2 == 1 {
            dash.extend_from_slice(&style.dash);
        }
        Ok(match StrokeDash::new(dash, style.dash_offset) {
            Some(d) => p.dash(&d, detail),
            None => Some(p.clone()),
        })
    }

    pub fn stroke(
        &mut self,
        p: &Path,
        style: &Style,
        detail: f32,
    ) -> Result<Option<Path>, ImageError> {
        let Some(dashed) = self.dashed(p, style, detail)? else {
            return Ok(None);
        };
        let stroke = Stroke {
            width: style.stroke_width,
            miter_limit: style.miter,
            line_cap: style.cap,
            line_join: style.join,
            dash: None,
        };
        path::stroke(&dashed, &stroke, detail, self.budget)
    }

    fn radii(&self, id: NodeId, tag: &str, style: &Style) -> Option<(f32, f32)> {
        let l = |name: &str, axis: u8| self.len(id, name, axis, style.size);
        match tag {
            "ellipse" | "rect" => Some(match (l("rx", 0), l("ry", 1)) {
                (Some(x), Some(y)) => (x, y),
                (Some(x), None) => (x, x),
                (None, Some(y)) => (y, y),
                (None, None) => (0.0, 0.0),
            }),
            "circle" => l("r", 2).map(|r| (r, r)),
            _ => None,
        }
    }

    pub fn geometry(
        &self,
        id: NodeId,
        tag: &str,
        style: &Style,
        grid: Option<Transform>,
    ) -> Option<Path> {
        let l = |name: &str, axis: u8| self.len(id, name, axis, style.size);
        match tag {
            "rect" => {
                let (w, h) = (l("width", 0)?, l("height", 1)?);
                let (rx, ry) = self.radii(id, tag, style)?;
                let (x, y) = (l("x", 0).unwrap_or(0.0), l("y", 1).unwrap_or(0.0));
                path::rect((x, y, w, h), (rx, ry), grid)
            }
            "circle" | "ellipse" => {
                let (rx, ry) = self.radii(id, tag, style)?;
                (rx > 0.0 && ry > 0.0).then_some(())?;
                let center = (l("cx", 0).unwrap_or(0.0), l("cy", 1).unwrap_or(0.0));
                path::ellipse(center, (rx, ry), grid)
            }
            "line" => {
                let v = |n: &str, axis: u8| l(n, axis).unwrap_or(0.0);
                path::poly(&[v("x1", 0), v("y1", 1), v("x2", 0), v("y2", 1)], false)
            }
            "polyline" | "polygon" => {
                path::poly(&style::numbers(self.attr(id, "points")?)?, tag == "polygon")
            }
            "path" => path::parse(self.attr(id, "d")?, grid),
            _ => None,
        }
    }

    fn part(&mut self, id: NodeId, parent: &Style) -> Result<Option<Rect>, ImageError> {
        let svg = self.svg;
        let Some(tag) = svg.tree.name(id).filter(|t| !UNRENDERED.contains(t)) else {
            return Ok(None);
        };
        self.charge(id)?;
        if svg.value(id, "display") == Some("none") {
            return Ok(None);
        }
        let style = parent.cascade(|p| svg.value(id, p));
        let (mut own, known) = self.own_transform(id, &style)?;
        let saved = (self.viewport, self.space);
        if tag == "svg" && id != svg.root {
            let Some((_, inside, viewport)) = self.window(id, &style) else {
                return Ok(None);
            };
            own = own.pre_concat(inside);
            self.viewport = viewport;
        }
        self.space = self.space.pre_concat(own);
        let b = match known {
            Some(b) => b,
            None => self.bbox(id, &style)?,
        };
        (self.viewport, self.space) = saved;
        Ok(b.and_then(|b| mapped(b, own)))
    }

    pub fn bbox(&mut self, id: NodeId, style: &Style) -> Result<Option<Rect>, ImageError> {
        let svg = self.svg;
        let Some(tag) = svg.tree.name(id) else {
            return Ok(None);
        };
        self.enter()?;
        let b = match tag {
            "g" | "a" | "clipPath" | "svg" => {
                let mut acc = None;
                for &k in svg.tree.children(id) {
                    acc = union(acc, self.part(k, style)?);
                }
                acc
            }
            "switch" => match self.first(id) {
                Some(k) => self.part(k, style)?,
                None => None,
            },
            "use" => match self.href(id) {
                Some(r) if self.uses.len() < MAX_USE_DEPTH && !self.uses.contains(&r) => {
                    let (x, y) = self.corner(id, style.size);
                    self.uses.push(r);
                    let b = self.part(r, style)?;
                    self.uses.pop();
                    b.and_then(|b| mapped(b, Transform::from_translate(x, y)))
                }
                _ => None,
            },
            "text" => self.layout(id, style, self.zoom(style))?.bbox,
            "image" | "foreignObject" => (|| {
                Rect::from_xywh(
                    self.len(id, "x", 0, style.size).unwrap_or(0.0),
                    self.len(id, "y", 1, style.size).unwrap_or(0.0),
                    self.len(id, "width", 0, style.size)?,
                    self.len(id, "height", 1, style.size)?,
                )
            })(),
            _ => (self.geometry(id, tag, style, None)).map(|p| path::tight_box(&p)),
        };
        self.level -= 1;
        Ok(b)
    }

    fn inherited(&self, id: NodeId, name: &str) -> Option<&'a str> {
        let mut at = id;
        for _ in 0..MAX_HREF_DEPTH {
            if let Some(v) = self.attr(at, name) {
                return Some(v);
            }
            at = self.template(at)?;
        }
        None
    }

    pub fn stops(&self, id: NodeId, current: Rgba) -> Vec<(f32, Color)> {
        let mut stops: Vec<(f32, Color)> = Vec::new();
        let mut at = Some(id);
        for _ in 0..MAX_HREF_DEPTH {
            let Some(g) = at else { break };
            for &k in self.svg.tree.children(g) {
                if self.svg.tree.name(k) != Some("stop") {
                    continue;
                }
                let offset = self
                    .attr(k, "offset")
                    .and_then(style::opacity)
                    .unwrap_or(0.0);
                let offset = stops.last().map_or(offset, |&(o, _)| offset.max(o));
                let color = match self.svg.value(k, "stop-color") {
                    Some("currentColor" | "currentcolor") => Some(current.into()),
                    Some(v) => color::read(v).color(),
                    None => None,
                }
                .unwrap_or(Rgba::BLACK.into());
                let alpha = self
                    .svg
                    .value(k, "stop-opacity")
                    .and_then(style::opacity)
                    .unwrap_or(1.0);
                let alpha = color.alpha * alpha;
                stops.push((offset, Color { alpha, ..color }));
            }
            if !stops.is_empty() {
                break;
            }
            at = self.template(g);
        }
        stops
    }

    fn source(
        &self,
        paint: &Paint,
        opacity: f32,
        bbox: Rect,
        ctm: Transform,
        current: Rgba,
    ) -> Option<Box<dyn Source>> {
        let solid =
            |c: Rgba| -> Option<Box<dyn Source>> { Some(Box::new(Solid(premul(c, opacity)))) };
        let (key, fallback) = match paint {
            Paint::None => return None,
            Paint::Color(c) => return solid(*c),
            Paint::Current => return solid(current),
            Paint::Server(key, fallback) => (key, fallback),
        };
        let fallback = || fallback.and_then(solid);
        let Some(&id) = self.svg.ids.get(&**key) else {
            return fallback();
        };
        let tag = self.svg.tree.name(id)?;
        let radial = match tag {
            "linearGradient" => false,
            "radialGradient" => true,
            _ => return fallback(),
        };
        let stops = self.stops(id, current);
        match stops.len() {
            0 => return None,
            1 => return solid(stops[0].1.into()),
            _ => {}
        }
        let user = self.inherited(id, "gradientUnits") == Some("userSpaceOnUse");
        if !user && (bbox.width() <= 0.0 || bbox.height() <= 0.0) {
            return None;
        }
        let (vw, vh) = self.viewport;
        let coord = |name: &str, default: &str, base: f32| -> f32 {
            let v = self.inherited(id, name).unwrap_or(default);
            if user {
                style::length(v, 16.0, base)
            } else {
                fraction(v)
            }
            .unwrap_or(0.0)
        };
        let diag = ((vw * vw + vh * vh) / 2.0).sqrt();
        let mut space = ctm;
        if !user {
            space = space.pre_concat(bbox_transform(bbox));
        }
        if let Some(t) = self.inherited(id, "gradientTransform") {
            space = space.pre_concat(style::transform(t));
        }
        let inv = space.invert()?;
        let spread = match self.inherited(id, "spreadMethod") {
            Some("reflect") => 1,
            Some("repeat") => 2,
            _ => 0,
        };
        let (line, radial) = if radial {
            let cx = coord("cx", "50%", vw);
            let cy = coord("cy", "50%", vh);
            let r = coord("r", "50%", diag);
            let fx = self
                .inherited(id, "fx")
                .map_or(cx, |_| coord("fx", "50%", vw));
            let fy = self
                .inherited(id, "fy")
                .map_or(cy, |_| coord("fy", "50%", vh));
            if r <= 0.0 {
                return solid(stops[stops.len() - 1].1.into());
            }
            ([0.0; 4], Some([cx, cy, r, fx, fy]))
        } else {
            (
                [
                    coord("x1", "0%", vw),
                    coord("y1", "0%", vh),
                    coord("x2", "100%", vw),
                    coord("y2", "0%", vh),
                ],
                None,
            )
        };
        Some(Box::new(Gradient {
            inv,
            radial,
            line,
            stops: ramp(&stops),
            spread,
            opacity,
        }))
    }

    fn tile(
        &mut self,
        paint: &Paint,
        opacity: f32,
        bbox: Rect,
        ctm: Transform,
    ) -> Result<Option<Tile>, ImageError> {
        let svg = self.svg;
        let Paint::Server(key, _) = paint else {
            return Ok(None);
        };
        let pattern = |id: &NodeId| svg.tree.name(*id) == Some("pattern");
        let Some(id) = svg.ids.get(&**key).copied().filter(pattern) else {
            return Ok(None);
        };
        let mut chain = Vec::new();
        let mut at = Some(id);
        while let Some(p) = at.filter(|p| chain.len() < MAX_HREF_DEPTH && !chain.contains(p)) {
            self.budget.spend(svg.weight(p))?;
            chain.push(p);
            at = self.href(p).filter(pattern);
        }
        let attr = |name: &str| chain.iter().find_map(|&p| svg.tree.attr(p, name));
        let elements = |id: &NodeId| {
            let children = svg.tree.children(*id).iter();
            children.copied().any(|k| svg.tree.name(k).is_some())
        };
        let Some(content) = chain.iter().copied().find(elements) else {
            return Ok(None);
        };
        if self.uses.len() >= MAX_USE_DEPTH || self.uses.contains(&content) {
            return Ok(None);
        }
        let user = attr("patternUnits") == Some("userSpaceOnUse");
        let (vw, vh) = self.viewport;
        let side = |name: &str, base: f32, box_base: f32| match attr(name) {
            None => 0.0,
            Some(v) if user => style::length(v, 16.0, base).unwrap_or(0.0),
            Some(v) => fraction(v).unwrap_or(0.0) * box_base,
        };
        let (w, h) = (
            side("width", vw, bbox.width()),
            side("height", vh, bbox.height()),
        );
        if !(w > 0.0 && h > 0.0) {
            return Ok(None);
        }
        let (mut x, mut y) = (side("x", vw, bbox.width()), side("y", vh, bbox.height()));
        if !user {
            (x, y) = (x + bbox.x(), y + bbox.y());
        }
        let moved = attr("patternTransform").map(style::transform);
        let space = ctm
            .pre_concat(moved.unwrap_or_default())
            .pre_concat(Transform::from_translate(x, y));
        let (sx, sy) = space.get_scale();
        let smaller = (MAX_TILE / (w * sx * h * sy)).sqrt().min(1.0);
        let device = |v: f32| (v * smaller).ceil().max(1.0);
        let (tw, th) = (device(w * sx), device(h * sy));
        let scale = Transform::from_scale(tw / w, th / h);
        let Some(inv) = space
            .pre_concat(Transform::from_scale(w / tw, h / th))
            .invert()
        else {
            return Ok(None);
        };
        let view = chain.iter().find_map(|&p| svg.view_box(p));
        let inner = match view {
            Some(view) => view_box(view, attr("preserveAspectRatio").unwrap_or(""), w, h),
            None if attr("patternContentUnits") == Some("objectBoundingBox") => {
                Transform::from_scale(bbox.width(), bbox.height())
            }
            None => Transform::identity(),
        };
        let mut drawn = Canvas::reserve(tw as u32, th as u32, self.budget)?;
        self.budget.spend(drawn.bytes())?;
        self.enter()?;
        self.uses.push(content);
        let saved = self.viewport;
        if let Some([_, _, vw, vh]) = view {
            self.viewport = (vw, vh);
        }
        let base = self.style_above(content)?;
        for &k in svg.tree.children(content) {
            self.node(k, &base, scale.pre_concat(inner), &mut drawn, None)?;
        }
        self.viewport = saved;
        self.uses.pop();
        self.level -= 1;
        Ok(Some(Tile {
            drawn,
            inv,
            opacity,
        }))
    }

    pub fn style_above(&mut self, id: NodeId) -> Result<Style, ImageError> {
        let svg = self.svg;
        let mut above = vec![id];
        while let Some(parent) = svg.tree.parent(above[above.len() - 1]) {
            self.budget.spend(svg.weight(parent))?;
            above.push(parent);
        }
        let style = above.iter().rev().fold(Style::default(), |style, &id| {
            style.cascade(|p| svg.value(id, p))
        });
        Ok(style)
    }

    fn units_space(
        &self,
        id: NodeId,
        name: &str,
        ctm: Transform,
        bbox: Option<Rect>,
    ) -> Option<Transform> {
        if self.attr(id, name) == Some("objectBoundingBox") {
            let b = bbox?;
            (b.width() > 0.0 && b.height() > 0.0).then(|| ctm.pre_concat(bbox_transform(b)))
        } else {
            Some(ctm)
        }
    }

    fn clip_path(
        &mut self,
        id: NodeId,
        parent: &Style,
        ctm: Transform,
        bbox: Option<Rect>,
        canvas: &Canvas,
    ) -> Result<Clip, ImageError> {
        let nothing = Region::default();
        let Some(mut space) = self.units_space(id, "clipPathUnits", ctm, bbox) else {
            return Clip::hold(nothing, Vec::new(), self.budget);
        };
        let mut shapes: Vec<Cover> = Vec::new();
        let svg = self.svg;
        let base = parent.cascade(|p| svg.value(id, p));
        space = space.pre_concat(self.own_transform(id, &base)?.0);
        for &k in svg.tree.children(id) {
            let Some(tag) = svg.tree.name(k) else {
                continue;
            };
            if svg.value(k, "display") == Some("none") {
                continue;
            }
            let own = base.cascade(|p| svg.value(k, p));
            let mut t = space.pre_concat(self.own_transform(k, &own)?.0);
            let target = if tag == "use" {
                let Some(r) = self.href(k) else { continue };
                let (x, y) = self.corner(k, base.size);
                t = t.pre_concat(Transform::from_translate(x, y));
                let own = base.cascade(|p| svg.value(r, p));
                t = t.pre_concat(self.own_transform(r, &own)?.0);
                r
            } else {
                k
            };
            self.charge(target)?;
            let s = base.cascade(|p| svg.value(target, p));
            if !s.visible {
                continue;
            }
            let Some(ttag) = svg.tree.name(target) else {
                continue;
            };
            if ttag == "text" {
                shapes.extend(self.covers(target, &s, t, canvas)?);
                continue;
            }
            let p = self.geometry(target, ttag, &s, Some(t));
            let Some(dev) = p.and_then(|p| p.transform(t)) else {
                continue;
            };
            if let Some(shape) = canvas.coverage(&dev, s.clip_rule, false, None, self.budget)? {
                self.budget.hold(shape.1.len() as u64)?;
                shapes.push(shape);
            }
        }
        let whole = shapes.iter().fold(nothing, |all, (r, _)| all.joined(r));
        self.budget.spend(whole.area())?;
        self.budget.check_bytes(whole.area())?;
        let mut alpha = vec![0u8; whole.area() as usize];
        for (r, cov) in shapes {
            let (left, top) = ((r.left - whole.left) as usize, (r.top - whole.top) as usize);
            for (y, row) in cov.chunks_exact(r.w as usize).enumerate() {
                let from = (top + y) * whole.w as usize + left;
                for (a, &b) in alpha[from..].iter_mut().zip(row) {
                    let (old, new) = (u32::from(*a), u32::from(b));
                    *a = (old + new - (old * new + 127) / 255) as u8;
                }
            }
            self.budget.release(cov.len() as u64);
        }
        Clip::hold(whole, alpha, self.budget)
    }

    pub(super) fn region(
        &self,
        id: NodeId,
        units: &str,
        ctm: Transform,
        bbox: Option<Rect>,
        size: f32,
    ) -> Option<Rect> {
        let user = self.attr(id, units) == Some("userSpaceOnUse");
        let (vw, vh) = self.viewport;
        let v = |name: &str, default: f32, base: f32| -> f32 {
            match self.attr(id, name) {
                Some(s) if user => style::length(s, size, base).unwrap_or(default * base),
                Some(s) => fraction(s).unwrap_or(default),
                None if user => default * base,
                None => default,
            }
        };
        let (bw, bh) = if user { (vw, vh) } else { (1.0, 1.0) };
        let r = Rect::from_xywh(
            v("x", -0.1, bw),
            v("y", -0.1, bh),
            v("width", 1.2, bw),
            v("height", 1.2, bh),
        )?;
        let space = if user {
            ctm
        } else {
            let b = bbox?;
            (b.width() > 0.0 && b.height() > 0.0).then_some(())?;
            ctm.pre_concat(bbox_transform(b))
        };
        mapped(r, space)
    }

    fn mask(
        &mut self,
        id: NodeId,
        parent: &Style,
        ctm: Transform,
        bbox: Option<Rect>,
        canvas: &Canvas,
    ) -> Result<Clip, ImageError> {
        let region = self.region(id, "maskUnits", ctm, bbox, parent.size);
        let space = self.units_space(id, "maskContentUnits", ctm, bbox);
        let (Some(region), Some(space)) = (region, space) else {
            return Clip::hold(Region::default(), Vec::new(), self.budget);
        };
        self.budget.spend(canvas.whole().area())?;
        let mut layer = Canvas::reserve(canvas.w, canvas.h, self.budget)?;
        let svg = self.svg;
        let base = Style::default().cascade(|p| svg.value(id, p));
        for &k in svg.tree.children(id) {
            self.node(k, &base, space, &mut layer, None)?;
        }
        let alpha = if svg.value(id, "mask-type") == Some("alpha") {
            layer.px.as_chunks::<4>().0.iter().map(|p| p[3]).collect()
        } else {
            layer.luminance()
        };
        let mut out = Clip::hold(canvas.whole(), alpha, self.budget)?;
        let keep = canvas.clip(&rect_path(region), FillRule::Winding, self.budget)?;
        out.intersect(&keep, self.budget)?;
        self.budget.free(keep);
        self.budget.release(layer.bytes());
        Ok(out)
    }

    fn keeps_colors(&self, filter: NodeId) -> bool {
        let tree = &self.svg.tree;
        let primitives = tree.children(filter).iter();
        let mut primitives = primitives.filter(|&&k| tree.name(k).is_some());
        primitives.all(|&k| {
            let values = self.attr(k, "values").and_then(style::numbers);
            let identity = (0..20).map(|i| f32::from(u8::from(i % 6 == 0)));
            tree.name(k) == Some("feColorMatrix")
                && matches!(self.attr(k, "type"), None | Some("matrix"))
                && values.is_none_or(|v| v.into_iter().eq(identity))
        })
    }

    fn image(
        &mut self,
        id: NodeId,
        style: &Style,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        if !style.visible {
            return Ok(());
        }
        let Some(data) = self
            .attr(id, "href")
            .and_then(|s| s.trim().strip_prefix("data:"))
        else {
            return Ok(());
        };
        let Some((meta, payload)) = data.split_once(',') else {
            return Ok(());
        };
        let (x, y) = self.corner(id, style.size);
        let (Some(w), Some(h)) = (
            self.len(id, "width", 0, style.size),
            self.len(id, "height", 1, style.size),
        ) else {
            self.missing.insert("image");
            return Ok(());
        };
        let Some(frame) = Rect::from_xywh(x, y, w, h) else {
            return Ok(());
        };
        let par = self.attr(id, "preserveAspectRatio").unwrap_or("");
        let capacity = payload.len() as u64;
        self.budget.hold(capacity)?;
        let bytes = if meta.ends_with(";base64") {
            base64(payload)
        } else {
            Some(percent(payload))
        };
        let drawn = match bytes {
            Some(bytes) => self.embedded(&bytes, frame, par, ctm, canvas, clip)?,
            None => false,
        };
        if !drawn {
            self.missing.insert("image");
        }
        self.budget.release(capacity);
        Ok(())
    }

    fn embedded(
        &mut self,
        bytes: &[u8],
        frame: Rect,
        par: &str,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Result<bool, ImageError> {
        let (x, y, w, h) = (frame.x(), frame.y(), frame.width(), frame.height());
        let Some(dev) = rect_path(frame).transform(ctm) else {
            return Ok(true);
        };
        let media = self.limits.media();
        if super::is_svg(bytes) {
            if self.depth + 1 > MAX_IMAGE_DEPTH {
                return Ok(false);
            }
            let weight = bytes.len() as u64;
            self.budget.spend(weight * super::BYTE_WORK)?;
            self.budget.hold(weight)?;
            let Ok(inner) = Svg::parse(bytes, &media, &mut self.budget.work, 0.0) else {
                self.budget.release(weight);
                return Ok(false);
            };
            let own = inner.intrinsic();
            let natural = own.ratio.is_some() && par.trim_start().starts_with("none");
            let size = Some(own.size(w)).filter(|size| natural && size.0 > 0.0 && size.1 > 0.0);
            let (iw, ih) = size.unwrap_or((w, h));
            let (vb, par) = inner.frame((iw, ih));
            let mut window = canvas.clip(&dev, FillRule::Winding, self.budget)?;
            if let Some(outer) = clip {
                window.intersect(outer, self.budget)?;
            }
            let t = ctm
                .pre_concat(Transform::from_row(w / iw, 0.0, 0.0, h / ih, x, y))
                .pre_concat(view_box(vb, par, iw, ih));
            let mut nested = Renderer::new(
                &inner,
                self.fonts,
                self.limits,
                self.budget,
                self.missing,
                self.depth + 1,
            );
            nested.viewport = (vb[2], vb[3]);
            nested.level = self.level;
            nested.ground(inner.root, dev.bounds(), canvas, Some(&window))?;
            nested.node(inner.root, &Style::default(), t, canvas, Some(&window))?;
            self.budget.free(window);
            self.budget.release(weight);
            return Ok(true);
        }
        let Ok(info) = images::media_info(bytes, &media) else {
            return Ok(false);
        };
        let cost = info.cost;
        self.budget.spend(cost + info.profile_work)?;
        self.budget.hold(cost)?;
        let Ok(bitmap) = images::decode_media(bytes, &media) else {
            self.budget.release(cost);
            return Ok(false);
        };
        let (bw, bh) = (bitmap.width as f32, bitmap.height as f32);
        let t = ctm
            .pre_concat(Transform::from_translate(x, y))
            .pre_concat(view_box([0.0, 0.0, bw, bh], par, w, h));
        let Some(inv) = t.invert() else {
            self.budget.release(cost);
            return Ok(true);
        };
        let pic = Picture {
            bitmap: &bitmap,
            inv,
        };
        let shown = Rect::from_xywh(0.0, 0.0, bw, bh).and_then(|r| rect_path(r).transform(t));
        let mut window = canvas.clip(&dev, FillRule::Winding, self.budget)?;
        if let Some(outer) = clip {
            window.intersect(outer, self.budget)?;
        }
        if let Some(shown) = shown {
            canvas.fill(
                &shown,
                FillRule::Winding,
                false,
                Some(&window),
                &pic,
                self.budget,
            )?;
        }
        self.budget.free(window);
        self.budget.release(cost);
        Ok(true)
    }
}

fn dash_cost(p: &Path, dash: &[f32]) -> u64 {
    let count = dash.len() as u64;
    let period: f32 = dash.iter().sum();
    if period.is_nan() || period <= 0.0 {
        return count;
    }
    let length: f32 = p
        .points()
        .windows(2)
        .map(|w| {
            let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
            (dx * dx + dy * dy).sqrt()
        })
        .sum();
    let dashes = length / period * dash.len() as f32;
    let dashes = if dashes.is_nan() {
        u64::MAX
    } else {
        dashes as u64
    };
    count.saturating_add(dashes).saturating_mul(DASH_WORK)
}

fn fraction(s: &str) -> Option<f32> {
    let s = s.trim();
    match s.strip_suffix('%') {
        Some(p) => style::number(p).map(|v| v / 100.0),
        None => style::number(s),
    }
}

fn percent(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(v) = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

pub(super) fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}
