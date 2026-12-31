use super::basic::{self, Around};
use super::bounds::Bounds;
use super::canvas::{
    self, over_dithered, rect_path, Budget, Canvas, Clip, Cover, Frame, Region, Solid, Source,
};
use super::color::{self, Color};
use super::combine;
use super::length::{self, Scale};
use super::marker::{self, Orient, Vertex};
use super::mix::Tone;
use super::outline::Outline;
use super::picture::Place;
use super::scheme::Scheme;
use super::sight::Sight;
use super::style::{self, Overflow, Paint, Style};
use super::text::{self, Laid, Letters};
use super::track::{self, Track};
use super::transform::{Length, Matrix, Operation, Origin, Space};
use super::{layer, motion, path, pen, transform, Svg, MAX_IMAGE_DEPTH};
use crate::color::Rgba;
use crate::fonts::{FaceId, Fonts};
use crate::github::html::NodeId;
use crate::limits::{LimitError, Limits};
use crate::paint::curve::Figure;
use crate::paint::images;
use crate::paint::{glyph, ImageError};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use tiny_skia::{FillRule, LineCap, LineJoin, Path, Point, Rect, Stroke, Transform};

const MAX_USE_DEPTH: usize = 8;
const MAX_TILE: f32 = 4e6;
const MAX_HREF_DEPTH: usize = 8;

pub(super) const UNRENDERED: [&str; 15] = [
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

const MOVED: [&str; 5] = ["a", "g", "svg", "switch", "use"];

const EFFECTS: [(&str, &str); 3] = [
    ("clip-path", "clipPath"),
    ("mask", "mask"),
    ("filter", "filter"),
];

const SHAPES: [&str; 7] = [
    "circle", "ellipse", "line", "path", "polygon", "polyline", "rect",
];

pub(super) type Done = Result<(), ImageError>;
pub type Held = (Box<dyn Source>, u64);
type Window = (Option<[f32; 4]>, Matrix, (f32, f32));

pub(super) struct Renderer<'a> {
    pub svg: &'a Svg,
    pub fonts: &'a Fonts,
    limits: &'a Limits,
    pub budget: &'a mut Budget,
    pub missing: &'a mut BTreeSet<&'static str>,
    depth: usize,
    pub level: usize,
    tiled: bool,
    pub uses: Vec<NodeId>,
    pub viewport: (f32, f32),
    pub space: Matrix,
    sight: Option<Sight>,
    home: Home,
    homes: HashMap<NodeId, Home>,
    pub outlines: HashMap<text::Key, Option<Rc<Path>>>,
    pub inks: HashMap<(FaceId, u32), Option<[f32; 4]>>,
    pub masks: text::Masks,
    clips: Vec<NodeId>,
    masked: HashMap<NodeId, bool>,
    joined: HashMap<NodeId, JoinedClip>,
    styles: HashMap<NodeId, Rc<Style>>,
    boxes: HashMap<NodeId, Option<Sight>>,
    pub lent: Option<[Paint; 2]>,
    marking: Vec<NodeId>,
}

type Home = ((f32, f32), Matrix);

struct ClipPart {
    id: NodeId,
    style: Style,
    own: Matrix,
    at: Transform,
    users: Vec<(NodeId, Style, Transform)>,
}

enum ClipLines {
    Empty,
    Apart,
    Joined(ClipGroup),
}

struct ClipGroup {
    lines: Vec<ClipLine>,
    space: Transform,
}

struct JoinedClip {
    spaces: Vec<Transform>,
    shape: Option<Rc<combine::Shape>>,
}

struct ClipLine {
    line: Outline,
    rule: FillRule,
    frame: Option<Rect>,
    stroked: bool,
}

pub(super) fn premul(c: Rgba, opacity: f32) -> [u8; 4] {
    let a = (c.a as f32 * opacity).round().clamp(0.0, 255.0) as u32;
    let p = |v: u8| ((v as u32 * a + 127) / 255) as u8;
    [p(c.r), p(c.g), p(c.b), a as u8]
}

pub(super) struct Align {
    pub x: f32,
    pub y: f32,
    pub slice: bool,
}

impl Align {
    pub fn read(par: &str) -> Option<Align> {
        let mut parts = par.split_ascii_whitespace();
        let align = parts.next().unwrap_or("xMidYMid");
        let share = |key: Option<&str>| match key {
            Some("Min") => 0.0,
            Some("Max") => 1.0,
            _ => 0.5,
        };
        (align != "none").then(|| Align {
            x: share(align.get(1..4)),
            y: share(align.get(5..8)),
            slice: parts.next() == Some("slice"),
        })
    }
}

pub(super) fn view_box(vb: [f32; 4], par: &str, w: f32, h: f32) -> Matrix {
    let ([x, y, across, down], w, h) = (vb.map(f64::from), f64::from(w), f64::from(h));
    let (sx, sy) = (w / across, h / down);
    let Some(align) = Align::read(par) else {
        return Matrix::from_row([sx, 0.0, 0.0, sy, -x * sx, -y * sy]);
    };
    let s = if align.slice { sx.max(sy) } else { sx.min(sy) };
    let tx = (w - across * s) * f64::from(align.x) - x * s;
    let ty = (h - down * s) * f64::from(align.y) - y * s;
    Matrix::from_row([s, 0.0, 0.0, s, tx, ty])
}

pub(super) fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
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

#[derive(Clone, Copy)]
pub(super) struct Item<'i> {
    pub id: NodeId,
    pub tag: &'i str,
    pub style: &'i Style,
    pub letters: Option<Letters<'i>>,
}

#[derive(PartialEq)]
enum Found {
    Drawn,
    Broken,
    Missing,
}

impl Found {
    fn without(error: ImageError) -> Found {
        match error {
            ImageError::Limit(_) => Found::Missing,
            ImageError::Unsupported | ImageError::Corrupt(_) => Found::Broken,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Shape<'p> {
    line: &'p Outline,
    tag: &'p str,
    framed: bool,
}

impl Shape<'_> {
    fn frame(&self, style: &Style, w: f32, ctm: Transform) -> Option<Frame> {
        let straight = (ctm.kx, ctm.ky) == (0.0, 0.0) || (ctm.sx, ctm.sy) == (0.0, 0.0);
        let sharp = style.join == LineJoin::Miter && style.miter >= std::f32::consts::SQRT_2;
        let plain = straight && sharp && style.dash.is_empty() && !style.crisp;
        let own = (plain && self.framed).then(|| self.line.bounds())?;
        let r = mapped(own?, ctm)?;
        let width = (w * (ctm.sx + ctm.kx).abs(), w * (ctm.sy + ctm.ky).abs());
        Some(Frame::line(&r, width))
    }
}

fn whole_units(r: Rect) -> Option<Rect> {
    let (left, top) = (r.left().floor(), r.top().floor());
    Rect::from_ltrb(left, top, r.right().ceil(), r.bottom().ceil())
}

pub(super) fn mapped(r: Rect, t: Transform) -> Option<Rect> {
    rect_path(r).transform(t).map(|p| p.bounds())
}

const MOST_JOINED_SHAPES: usize = 42;
const BROKEN_IMAGE: &[u8] = include_bytes!("../../../../../assets/chromium/broken-svg-image.png");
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

impl Gradient {
    fn shade(&self, x: f32, y: f32) -> [f32; 4] {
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
        let a = (c[3] * self.opacity).clamp(0.0, 1.0);
        [c[0] * a, c[1] * a, c[2] * a, a]
    }
}

impl Source for Gradient {
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        self.shade(x, y).map(|v| v * 255.0)
    }

    fn over(&self, dst: &mut [u8; 4], x: f32, y: f32, c: u32) {
        over_dithered(dst, self.shade(x, y), (x as u32, y as u32), c);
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
        let (w, h) = (self.drawn.w, self.drawn.h);
        let texels = self.drawn.px.as_chunks::<4>().0;
        let texel = |x: u32, y: u32| texels[y as usize * w as usize + x as usize];
        let (column, row) = (|x| repeated(x, w), |y| repeated(y, h));
        let whole = |v: f32| v == v.trunc();
        let at_texels = !self.inv.has_scale() && !self.inv.has_skew();
        let color = if at_texels && whole(self.inv.tx) && whole(self.inv.ty) {
            texel(column(p.x), row(p.y)).map(f32::from)
        } else {
            images::bilinear(texel, (column, p.x), (row, p.y))
        };
        color.map(|v| v * self.opacity)
    }
}

fn repeated(v: f32, side: u32) -> u32 {
    let length = side as f32;
    let tiles = images::floor(v * (1.0 / length));
    ((v - tiles * length) as u32).min(side - 1)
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
            tiled: false,
            uses: Vec::new(),
            viewport: super::DEFAULT_SIZE,
            space: Matrix::default(),
            sight: None,
            home: Default::default(),
            homes: HashMap::new(),
            outlines: HashMap::new(),
            inks: HashMap::new(),
            masks: text::Masks::default(),
            clips: Vec::new(),
            masked: HashMap::new(),
            joined: HashMap::new(),
            styles: HashMap::new(),
            boxes: HashMap::new(),
            lent: None,
            marking: Vec::new(),
        }
    }

    pub fn refers(&self, id: NodeId, prop: &str) -> bool {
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

    pub fn refer(&self, id: NodeId, prop: &str, want: &str) -> Option<NodeId> {
        let (key, _) = self.svg.value(id, prop).and_then(style::url)?;
        let found = self.svg.ids.get(key).copied();
        found.filter(|&found| self.svg.tree.name(found) == Some(want))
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

    pub fn enter(&mut self) -> Done {
        if self.level >= self.limits.max_nesting {
            return Err(ImageError::Limit(LimitError::SvgWork));
        }
        self.level += 1;
        Ok(())
    }

    pub fn attr(&self, id: NodeId, name: &str) -> Option<&'a str> {
        self.svg.tree.attr(id, name)
    }

    pub fn diagonal(&self) -> f32 {
        let (w, h) = self.viewport;
        ((w * w + h * h) / 2.0).sqrt()
    }

    pub fn len(&self, id: NodeId, name: &str, axis: u8, em: f32) -> Option<f32> {
        let (w, h) = self.viewport;
        let base = match axis {
            0 => w,
            1 => h,
            _ => self.diagonal(),
        };
        let own = self.svg.declared(id, name);
        style::length(own.or_else(|| self.attr(id, name))?, em, base)
    }

    fn stated(&self, id: NodeId, name: &str, axis: u8, em: f32) -> Option<f32> {
        let side = self.len(id, name, axis, em);
        let styled = self.svg.declared(id, name);
        if side.is_none() && styled.is_none() && self.attr(id, name).is_some() {
            return Some(0.0);
        }
        let computed = styled.is_some_and(length::is_function);
        let side = side.map(|side| if computed { side.max(0.0) } else { side });
        side.filter(|side| *side >= 0.0)
    }

    pub fn document(&mut self, base: Space, size: (f32, f32), canvas: &mut Canvas) -> Done {
        let root = self.svg.root;
        let (vb, par) = self.svg.frame(size);
        self.viewport = (vb[2], vb[3]);
        if let Some(whole) = Rect::from_xywh(0.0, 0.0, canvas.w as f32, canvas.h as f32) {
            self.ground(root, &rect_path(whole), canvas, None)?;
        }
        let inside = view_box(vb, par, size.0, size.1);
        self.space = inside;
        self.home = (self.viewport, self.space);
        self.sight = Some(Sight::new([0.0, 0.0, size.0, size.1]));
        self.outer(base, size, inside, canvas, None)
    }

    fn outer(
        &mut self,
        mut space: Space,
        size: (f32, f32),
        inside: Matrix,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let root = self.svg.root;
        let mut window = None;
        if let Some((operations, origin)) = self.stated_transform(root) {
            let area = Bounds {
                size: transform::laid_out(size),
                ..Bounds::default()
            };
            let origin = transform::point(origin.unwrap_or(transform::CENTER), area);
            let own = transform::matrix(&operations, area.size, origin);
            space = space.pre_concat(own).settled();
            self.space = own.pre_concat(self.space);
            self.home.1 = self.space;
            self.sight = None;
            let (w, h) = transform::whole(size);
            if let Some(frame) = Rect::from_xywh(0.0, 0.0, w, h) {
                window = Some(canvas.joined_window(frame, space.rounded(), clip, self.budget)?);
            }
        }
        let space = space.pre_concat(transform::snap(size)).pre_concat(inside);
        let clip = window.as_ref().or(clip);
        self.node(root, &Style::default(), space, canvas, clip)?;
        if let Some(window) = window {
            self.budget.free(window);
        }
        Ok(())
    }

    fn ground(
        &mut self,
        root: NodeId,
        area: &Figure,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Result<bool, ImageError> {
        let svg = self.svg;
        let Some(value) = svg.declared(root, "background-color") else {
            return Ok(false);
        };
        let current = value.eq_ignore_ascii_case("currentcolor");
        let color = match color::read(value).color() {
            Some(color) => color.into(),
            None if current => Style::default().cascade(|p| svg.value(root, p)).color,
            None => return Ok(false),
        };
        if color.a == 0 {
            return Ok(false);
        }
        let source = Solid::new(color, 1.0);
        match glyph::upright_rect(area) {
            Some(sides) => canvas.frame(&Frame::full(sides), clip, &source, self.budget)?,
            None => canvas.fill(area, FillRule::Winding, false, clip, &source, self.budget)?,
        }
        Ok(true)
    }

    pub fn node(
        &mut self,
        id: NodeId,
        parent: &Style,
        ctm: Space,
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
        if UNRENDERED.contains(&tag) || (tag == "svg" && svg.has_empty_view(id)) {
            return Ok(());
        }
        self.enter()?;
        let style = self.styled(id, parent)?;
        let own = self.own_transform(id, &style)?.0;
        let own = own.pre_concat(self.offset(id, &style));
        let mut ctm = ctm.pre_concat(own);
        let saved = (self.viewport, self.space, self.sight);
        self.space = self.space.pre_concat(own);
        let mut window = None;
        let mut faded = None;
        if tag == "svg" && id != svg.root {
            let Some((frame, inside, viewport)) = self.window(id, &style)? else {
                self.level -= 1;
                return Ok(());
            };
            let content = ctm.pre_concat(inside).settled();
            let replaced = EFFECTS
                .iter()
                .any(|(prop, server)| self.refer(id, prop, server).is_some());
            let back = Transform::from(inside).invert().filter(|_| !replaced);
            let cut = back
                .and(frame)
                .map(|frame| Sight::new(frame).inside(inside));
            let frame = back
                .zip(frame.and_then(|[x, y, w, h]| Rect::from_xywh(x, y, w, h)))
                .and_then(|(back, frame)| mapped(frame, back));
            if let Some(frame) = frame {
                if self.opacity(id) < 1.0 {
                    faded = Some(frame);
                } else {
                    let space = content.rounded();
                    window = Some(canvas.joined_window(frame, space, clip, self.budget)?);
                }
            }
            ctm = content;
            self.space = self.space.pre_concat(inside);
            self.viewport = viewport;
            if let Some(cut) = cut {
                self.narrow(cut);
            }
        }
        let clip = window.as_ref().or(clip);
        let item = Item {
            id,
            tag,
            style: &style,
            letters: None,
        };
        self.effects(item, ctm, canvas, clip, faded)?;
        if let Some(window) = window {
            self.budget.free(window);
        }
        (self.viewport, self.space, self.sight) = saved;
        self.level -= 1;
        Ok(())
    }

    fn opacity(&self, id: NodeId) -> f32 {
        let stated = self.svg.value(id, "opacity");
        stated.and_then(style::opacity).unwrap_or(1.0)
    }

    fn narrow(&mut self, cut: Sight) {
        let cut = cut.mapped(self.space.into());
        self.sight = self.sight.map(|sight| sight.shared(cut));
    }

    fn unseen(&self, area: Option<Sight>) -> bool {
        let Some(sight) = self.sight else {
            return false;
        };
        let space = self.space.into();
        area.is_some_and(|area| area.whole().mapped(space).shared(sight).is_empty())
    }

    fn drawn_box(&self, line: &Outline, tag: &str, style: &Style) -> Option<Sight> {
        let area = Sight::from(line.tight_box()?);
        Some(area.grown(self.edge(Some(line), tag, style)))
    }

    fn edge(&self, line: Option<&Outline>, tag: &str, style: &Style) -> f32 {
        let width = style.stroke_width.of(self.diagonal());
        if style.stroke == Paint::None || width <= 0.0 {
            return 0.0;
        }
        let square = match style.cap {
            LineCap::Square => std::f32::consts::SQRT_2,
            _ => 1.0,
        };
        let share = match tag {
            "rect" | "circle" | "ellipse" => 1.0,
            "text" => 2.0,
            _ if line.is_some_and(Outline::is_segment) => square,
            _ if style.join != LineJoin::Miter => square,
            _ if style.miter < square => square,
            _ => style.miter.max(1.0),
        };
        width / 2.0 * share
    }

    fn clip_box(
        &mut self,
        clip: NodeId,
        bbox: Option<Bounds>,
    ) -> Result<Option<Sight>, ImageError> {
        let base = self.style_above(clip)?;
        let own = self.own_transform(clip, &base)?.0;
        let Some(space) = self.units_space(clip, "clipPathUnits", own, bbox) else {
            return Ok(None);
        };
        let area = match self.boxes.get(&clip) {
            Some(area) => *area,
            None => {
                let mut area = Some(Sight::default());
                for part in self.clip_parts(clip, &base, Transform::identity())? {
                    let tag = self.svg.tree.name(part.id).unwrap_or_default();
                    let line = self.geometry(part.id, tag, &part.style, true);
                    let drawn = line.and_then(|line| self.drawn_box(&line, tag, &part.style));
                    let drawn = drawn.map(|drawn| drawn.mapped(part.own.into()));
                    area = match (area, drawn) {
                        (Some(area), Some(drawn)) if area.is_empty() => Some(drawn),
                        (Some(area), Some(drawn)) => Some(area.joined(drawn)),
                        (_, None) if tag == "text" => None,
                        (area, _) => area,
                    };
                }
                self.boxes.insert(clip, area);
                area
            }
        };
        Ok(area.map(|area| area.mapped(space)))
    }

    pub fn zoom(&self, text: &Style) -> f32 {
        let Matrix([sx, ky, kx, sy, ..]) = self.space;
        let squares = [sx, ky, kx, sy].map(|v| v * v);
        let zoom = (squares.iter().sum::<f64>() / 2.0).sqrt() as f32;
        if text.geometric || zoom == 0.0 {
            1.0
        } else {
            zoom
        }
    }

    fn motion(&mut self, id: NodeId) -> Result<Option<(Point, f64)>, ImageError> {
        let svg = self.svg;
        let read = |prop: &str| svg.declared(id, prop);
        let Some(data) = read("offset-path") else {
            return Ok(None);
        };
        self.budget.spend(data.len() as u64)?;
        let Ok(Some(line)) = motion::line(data) else {
            return Ok(None);
        };
        let track = Track::new(&line, 1.0, self.budget)?;
        let distance =
            read("offset-distance").and_then(|v| transform::distance(v, &Scale::FIXED).ok());
        let distance = distance.unwrap_or_default().of(track.length);
        let distance = if line.closed() && track.length > 0.0 {
            distance.rem_euclid(track.length)
        } else {
            distance.clamp(0.0, track.length)
        };
        let turn = read("offset-rotate").and_then(|v| motion::turn(v).ok());
        let turn = turn.unwrap_or_default();
        let (point, along) = track.at(distance).unwrap_or_default();
        let along = if turn.follows { along.into() } else { 0.0 };
        Ok(Some((point, turn.degrees + along)))
    }

    pub fn own_transform(
        &mut self,
        id: NodeId,
        style: &Style,
    ) -> Result<(Matrix, Option<Option<Bounds>>), ImageError> {
        let svg = self.svg;
        if id == svg.root {
            return Ok(Default::default());
        }
        let track = self.motion(id)?;
        let alone = track.map(|_| (Vec::new(), self.stated_origin(id)));
        let Some((mut operations, origin)) = self.stated_transform(id).or(alone) else {
            return Ok(Default::default());
        };
        let filled = svg.declared(id, "transform-box") == Some("fill-box");
        let mut known = None;
        let mut area = Bounds {
            at: (0.0, 0.0),
            size: self.viewport,
        };
        if filled && svg.tree.name(id) == Some("svg") {
            self.missing.insert("transform-box");
        } else if filled {
            let outer = self.space;
            let own = transform::matrix(&operations, (0.0, 0.0), (0.0, 0.0));
            self.space = outer.pre_concat(own);
            let inner = self.bounds(id, style, Around::Fill)?;
            self.space = outer;
            known = Some(inner);
            area = inner.unwrap_or_default();
        }
        let origin = transform::point(origin.unwrap_or_default(), area);
        if let Some((point, degrees)) = track {
            let anchor = svg.declared(id, "offset-anchor");
            let anchor = anchor.and_then(|v| motion::anchor(v, &Scale::FIXED).ok().flatten());
            let anchor = anchor.map_or(origin, |anchor| transform::point(anchor, area));
            let by = |x: f32, y: f32| {
                let [x, y] = [x, y].map(|v| Length::new(v.into(), false));
                Operation::Translate([x, y])
            };
            let placed = [
                by(point.x - origin.0, point.y - origin.1),
                Operation::Rotate(degrees),
                by(origin.0 - anchor.0, origin.1 - anchor.1),
            ];
            operations.splice(..0, placed);
        }
        let own = transform::matrix(&operations, area.size, origin);
        Ok((own, known))
    }

    fn stated_transform(&self, id: NodeId) -> Option<(Vec<Operation>, Option<Origin>)> {
        let svg = self.svg;
        let operations = match svg.declared(id, "transform") {
            Some(v) => transform::css(v).unwrap_or_default(),
            None => transform::attribute(self.attr(id, "transform")?),
        };
        Some((operations, self.stated_origin(id)))
    }

    fn stated_origin(&self, id: NodeId) -> Option<Origin> {
        let origin = match self.svg.declared(id, "transform-origin") {
            Some(v) => transform::origin(v, false),
            None => transform::origin(self.attr(id, "transform-origin")?, true),
        };
        origin.ok().flatten()
    }

    pub fn offset(&self, id: NodeId, style: &Style) -> Matrix {
        if self.svg.tree.name(id) != Some("use") {
            return Matrix::default();
        }
        let (x, y) = self.corner(id, style.size);
        Matrix::translate(x, y)
    }

    pub fn corner(&self, id: NodeId, size: f32) -> (f32, f32) {
        let at = |name: &str, axis: u8| self.len(id, name, axis, size).unwrap_or(0.0);
        (at("x", 0), at("y", 1))
    }

    fn cuts(&mut self, id: NodeId) -> Result<bool, ImageError> {
        let svg = self.svg;
        let mut at = id;
        loop {
            match svg.value(at, "overflow").and_then(style::overflow) {
                Some(Overflow::Cut) => return Ok(true),
                Some(Overflow::Whole) => return Ok(false),
                Some(Overflow::Inherited) => {}
                Some(Overflow::Native) | None => {
                    let native = matches!(svg.tree.name(at), Some("marker" | "svg"));
                    return Ok(at != svg.root && native);
                }
            }
            let Some(above) = svg.tree.parent(at) else {
                return Ok(false);
            };
            self.budget.spend(svg.weight(above))?;
            at = above;
        }
    }

    pub fn window(&mut self, id: NodeId, style: &Style) -> Result<Option<Window>, ImageError> {
        let cuts = self.cuts(id)?;
        let at = |name: &str, axis: u8| self.len(id, name, axis, style.size);
        let place = |name: &str, percent: f32| {
            let own = self.attr(id, name);
            own.and_then(|v| style::length(v, style.size, percent))
        };
        let x = place("x", self.viewport.0).unwrap_or(0.0);
        let y = place("y", self.viewport.1).unwrap_or(0.0);
        let w = at("width", 0).unwrap_or(self.viewport.0);
        let h = at("height", 1).unwrap_or(self.viewport.1);
        let frame = Rect::from_xywh(x, y, w, h).filter(|_| w > 0.0 && h > 0.0);
        let frame = frame.map(|_| [x, y, w, h]);
        let view = self.svg.view_box(id).unwrap_or([0.0, 0.0, w, h]);
        let corner = Matrix::translate(x, y);
        let inside = if frame.is_some() {
            let par = self.attr(id, "preserveAspectRatio").unwrap_or("");
            corner.pre_concat(view_box(view, par, w, h))
        } else if !cuts && w >= 0.0 && h >= 0.0 {
            corner
        } else {
            return Ok(None);
        };
        Ok(Some((frame.filter(|_| cuts), inside, (view[2], view[3]))))
    }

    pub fn effects(
        &mut self,
        item: Item,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
        cut: Option<Rect>,
    ) -> Done {
        let Item {
            id,
            tag,
            style,
            letters,
        } = item;
        let svg = self.svg;
        let ctm = space.rounded();
        let opacity = self.opacity(id);
        if opacity <= 0.0 {
            return Ok(());
        }
        let [clip_ref, mask_ref, filter_ref] =
            EFFECTS.map(|(prop, server)| self.refer(id, prop, server));
        for used in [clip_ref, mask_ref, filter_ref].into_iter().flatten() {
            self.budget.spend(svg.weight(used))?;
        }
        let bbox = if clip_ref.is_some() || mask_ref.is_some() || filter_ref.is_some() {
            match letters {
                Some(letters) => self.frame(letters.laid)?.map(Bounds::from),
                None => self.bbox(id, style)?,
            }
        } else {
            None
        };
        let basic = self.basic(id, style, letters.map(|own| own.laid))?;
        let cut_out = clip_ref.is_some() || basic.is_some();
        let own = match basic {
            Some((line, rule)) => {
                let frame = line.as_ref().and_then(Outline::tight_box);
                self.narrow(frame.map_or(Sight::default(), Sight::from));
                let line = line.unwrap_or_default();
                Some(self.line_clip(&line, rule, frame, ctm, canvas, clip)?)
            }
            None => self.clip(id, ctm, bbox, canvas, clip)?,
        };
        let clip = own.as_ref().or(clip);
        if let Some(clip) = clip_ref.filter(|_| own.is_some() && self.sight.is_some()) {
            let area = self.at_home(clip, |this| this.clip_box(clip, bbox))?;
            if let Some(area) = area {
                self.narrow(area);
            }
        }
        let mut filter = match filter_ref {
            Some(f) => self.at_home(f, |this| this.filter(f, bbox, space, (1.0, 1.0)))?,
            None => None,
        };
        for (prop, drawn) in [
            ("clip-path", cut_out),
            ("filter", filter.is_some()),
            ("mask", mask_ref.is_some()),
        ] {
            if !drawn && self.refers(id, prop) {
                self.missing.insert(prop);
            }
        }
        let marked = self.marks(tag, style).iter().any(Option::is_some);
        let one_paint = SHAPES.contains(&tag)
            && !marked
            && (style.fill == Paint::None || style.stroke == Paint::None);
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
        let item = Item { style, ..item };
        let direct = match clip_ref.filter(|_| !one_paint) {
            Some(clip) => !self.clips_as_mask(clip)?,
            None => true,
        };
        if opacity >= 1.0 && mask_ref.is_none() && filter.is_none() && direct {
            let space = if own.is_some() {
                space.settled()
            } else {
                space
            };
            self.content(item, space, canvas, clip)?;
            if let Some(own) = own {
                self.budget.free(own);
            }
            return Ok(());
        }
        let lone = SHAPES.contains(&tag) || tag == "image";
        self.sight = self.sight.filter(|_| lone && !marked && filter.is_none());
        let region = match mask_ref {
            Some(mask) => self.mask_region(mask, bbox, style.size)?,
            None => None,
        };
        let whole = canvas.whole();
        let shown = clip.map_or(whole, |clip| clip.region.shared(&whole));
        let shown = cut.map_or(shown, |cut| layer::pixels(cut, ctm).shared(&shown));
        let extent = match letters {
            None => self.extent(id, tag, style),
            Some(_) => None,
        };
        let drawn = extent.as_ref().map(|extent| extent.joined(None));
        let source = match filter.as_mut().zip(filter_ref) {
            Some((filter, f)) => {
                let mut at = filter.source(shown, drawn);
                if let Some(share) = filter.share_of(at, shown) {
                    let smaller = self.at_home(f, |this| this.filter(f, bbox, space, share))?;
                    if let Some(smaller) = smaller {
                        *filter = smaller;
                        at = filter.source(shown, drawn);
                    }
                }
                Some(at)
            }
            None => None,
        };
        let inside = filter.as_ref().map_or(space.settled(), |f| f.space);
        let pixels =
            |area: Option<Rect>| area.map_or(Region::default(), |area| layer::pixels(area, ctm));
        let mut frame = None;
        let (shown, at) = match (source, extent) {
            (Some(at), _) => (shown, at),
            (None, Some(extent)) if mask_ref.is_some() || !extent.folds() => {
                frame = extent.joined(region.and_then(layer::enclosing));
                let shown = pixels(frame).shared(&shown);
                (shown, shown)
            }
            _ => (shown, shown),
        };
        let masked_away = mask_ref.is_some() && region.is_none();
        if masked_away || shown.area() == 0 || at.area() == 0 {
            let nothing = Clip::hold(Region::default(), Vec::new(), self.budget)?;
            self.content(item, space.settled(), canvas, Some(&nothing))?;
        } else {
            self.budget.spend(at.area())?;
            let layer = Canvas::reserve(at.w, at.h, self.budget)?;
            let mut layer = layer.of_tile(self.tiled);
            let inside = inside.within(&at);
            let edge = region.and_then(layer::enclosing);
            let edge = edge.filter(|_| !cut_out && filter.is_none());
            layer.within_edge(edge, inside.rounded());
            let sides = match frame.filter(|_| mask_ref.is_some()) {
                Some(frame) => layer.soft_sides(frame, inside.rounded(), self.budget)?,
                None => None,
            };
            layer.end_at(sides.as_ref());
            let window = match cut {
                Some(cut) => Some(layer.joined_window(cut, inside.rounded(), None, self.budget)?),
                None => None,
            };
            self.content(item, inside, &mut layer, window.as_ref())?;
            if let Some(window) = window {
                self.budget.free(window);
            }
            layer.end_at(None);
            let (at, mut tone) = match &filter {
                Some(filter) => {
                    let (at, tone) = self.filtered(filter, &mut layer, (at, shown), drawn)?;
                    let plain = tone.is_plain() && !filter.is_turned();
                    (at, (!plain).then_some(tone))
                }
                None => (at, None),
            };
            let alpha = (opacity * 255.0).round() as u32;
            let layered = mask_ref.is_some() || alpha < 255;
            let turned = filter.as_ref().and_then(|f| f.turned);
            let cut = clip.is_some() || turned.is_some();
            if let Some(kept) = tone.take_if(|_| layered || cut) {
                kept.settle(&mut layer);
                tone = (!layered).then(Tone::default);
            }
            if let Some(turned) = turned {
                let cut = canvas.window(turned, ctm, None, self.budget)?;
                layer.multiply(&cut, &at);
                self.budget.free(cut);
            }
            if let Some((m, region)) = mask_ref.zip(region) {
                let alpha = self.mask(m, region, space.settled(), bbox, &shown)?;
                layer.multiply(&alpha, &at);
                self.budget.free(alpha);
            }
            if let Some(sides) = sides {
                layer.fade(&sides);
                self.budget.free(sides);
            }
            if let Some(clip) = clip {
                layer.multiply(clip, &at);
            }
            canvas.composite(&layer, &at, alpha, tone.as_ref());
            canvas.shown(clip);
            self.budget.release(layer.bytes());
        }
        if let Some(own) = own {
            self.budget.free(own);
        }
        Ok(())
    }

    fn content(
        &mut self,
        item: Item,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let Item {
            id,
            tag,
            style,
            letters,
        } = item;
        if let Some(letters) = letters {
            return self.letters(letters, space, canvas, clip);
        }
        let svg = self.svg;
        let ctm = space.rounded();
        match tag {
            "g" | "a" | "svg" => {
                for &k in svg.tree.children(id) {
                    self.node(k, style, space, canvas, clip)?;
                }
                Ok(())
            }
            "switch" => match self.first(id) {
                Some(k) => self.node(k, style, space, canvas, clip),
                None => Ok(()),
            },
            "use" => {
                let Some(target) = self.used(id) else {
                    return Ok(());
                };
                if svg.tree.name(target) == Some("symbol") {
                    self.missing.insert("symbol");
                }
                self.uses.push(target);
                let outer = self.lend(style);
                let done = self.node(target, style, space, canvas, clip);
                self.lent = outer;
                self.uses.pop();
                done
            }
            "text" => self.text(id, style, space, canvas, clip),
            "foreignObject" => self.foreign(id, style, space, canvas, clip),
            "image" => self.image(id, style, space, canvas, clip),
            _ => {
                let marks = self.marks(tag, style);
                let Some(line) = self.geometry(id, tag, style, false) else {
                    let none = Outline::default();
                    return self.markers(item, &none, marks, space, canvas, clip);
                };
                let scale = self.dash_scale(id, &line, style)?;
                let side = self.diagonal();
                let scaled = |l: Length, k: f32| Length::new((l.of(side) * k).into(), false);
                let scaled = scale.map(|k| Style {
                    dash: style.dash.iter().map(|d| scaled(*d, k)).collect(),
                    dash_offset: scaled(style.dash_offset, k),
                    ..style.clone()
                });
                let (rx, ry) = self.radii(id, tag, style).unwrap_or_default();
                let shape = Shape {
                    line: &line,
                    tag,
                    framed: tag == "rect" && rx <= 0.0 && ry <= 0.0,
                };
                let drawn = scaled.as_ref().unwrap_or(style);
                if marks.iter().all(Option::is_none) {
                    return self.paint_path(shape, drawn, ctm, canvas, clip);
                }
                let only = |stroke: bool| match stroke {
                    true => Style {
                        fill: Paint::None,
                        ..drawn.clone()
                    },
                    false => Style {
                        stroke: Paint::None,
                        ..drawn.clone()
                    },
                };
                let paints = [only(style.stroke_first), only(!style.stroke_first)];
                for (k, paint) in paints.iter().enumerate() {
                    if style.marks_at == k {
                        self.markers(item, &line, marks, space, canvas, clip)?;
                    }
                    self.paint_path(shape, paint, ctm, canvas, clip)?;
                }
                if style.marks_at == paints.len() {
                    self.markers(item, &line, marks, space, canvas, clip)?;
                }
                Ok(())
            }
        }
    }

    pub fn styled(&mut self, id: NodeId, parent: &Style) -> Result<Style, ImageError> {
        let svg = self.svg;
        let mut style = parent.cascade(|p| svg.value(id, p));
        self.borrow(id, &mut style);
        let keys = style.marks.iter().flatten();
        self.budget.spend(keys.map(|key| key.len() as u64).sum())?;
        Ok(style)
    }

    fn borrow(&mut self, id: NodeId, style: &mut Style) {
        for (prop, own) in [("fill", &mut style.fill), ("stroke", &mut style.stroke)] {
            let (from, name) = match self.svg.value(id, prop) {
                Some("context-fill") => (0, "context-fill"),
                Some("context-stroke") => (1, "context-stroke"),
                _ => continue,
            };
            let lent = self.lent.as_ref().map(|lent| lent[from].clone());
            *own = lent.unwrap_or(Paint::None);
            if matches!(own, Paint::Server(..)) {
                self.missing.insert(name);
            }
        }
    }

    pub fn lend(&mut self, style: &Style) -> Option<[Paint; 2]> {
        let lent = [style.fill.clone(), style.stroke.clone()];
        self.lent.replace(lent)
    }

    pub fn marks(&self, tag: &str, style: &Style) -> [Option<NodeId>; 3] {
        if !style.visible || !matches!(tag, "line" | "path" | "polygon" | "polyline") {
            return [None; 3];
        }
        let svg = self.svg;
        let marker = |id: &NodeId| {
            svg.tree.name(*id) == Some("marker")
                && !self.marking.contains(id)
                && !svg.has_empty_view(*id)
        };
        let found = |key: &Option<Rc<str>>| svg.ids.get(&**key.as_ref()?).copied();
        [0, 1, 2].map(|place| found(&style.marks[place]).filter(marker))
    }

    fn markers(
        &mut self,
        Item { id, style, .. }: Item,
        line: &Outline,
        marks: [Option<NodeId>; 3],
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        if marks.iter().all(Option::is_none) {
            return Ok(());
        }
        let steps = match self.svg.tree.name(id) {
            Some("path") => path::steps(self.attr(id, "d").unwrap_or_default()),
            _ => marker::straight(line),
        };
        self.budget.spend(steps.len() as u64)?;
        let width = style.stroke_width.of(self.diagonal());
        let outer = self.lend(style);
        for vertex in marker::vertices(&steps) {
            if let Some(marker) = marks[vertex.place] {
                self.marker(marker, &vertex, width, space, canvas, clip)?;
            }
        }
        self.lent = outer;
        Ok(())
    }

    fn marker(
        &mut self,
        id: NodeId,
        vertex: &Vertex,
        width: f32,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let svg = self.svg;
        self.charge(id)?;
        self.enter()?;
        let mut style = self.style_above(id)?;
        self.borrow(id, &mut style);
        let cuts = self.cuts(id)?;
        let home = self.home_of(id)?.0;
        let user = (self.viewport, self.space, self.sight);
        self.viewport = home;
        let side = |name, axis, initial| {
            let own = self.attr(id, name);
            let own = own.and_then(|_| self.len(id, name, axis, style.size));
            own.unwrap_or(initial)
        };
        let (w, h) = (side("markerWidth", 0, 3.0), side("markerHeight", 1, 3.0));
        let anchor = (side("refX", 0, 0.0), side("refY", 1, 0.0));
        if w > 0.0 && h > 0.0 {
            let par = self.attr(id, "preserveAspectRatio").unwrap_or("");
            let view = svg.view_box(id);
            let inside = view.map_or(Matrix::default(), |view| view_box(view, par, w, h));
            let [a, b, c, d, e, f] = inside.row();
            let (x, y) = (f64::from(anchor.0), f64::from(anchor.1));
            let anchor = (a * x + c * y + e, b * x + d * y + f);
            let orient = Orient::read(self.attr(id, "orient").unwrap_or("0"));
            let scale = match self.attr(id, "markerUnits") {
                Some("userSpaceOnUse") => 1.0,
                _ => width,
            };
            let place = Matrix::translate(vertex.at.x, vertex.at.y)
                .pre_concat(Matrix::rotate(orient.of(vertex)))
                .pre_concat(Matrix::scale(scale, scale))
                .pre_concat(Matrix::from_row([1.0, 0.0, 0.0, 1.0, -anchor.0, -anchor.1]));
            if scale > 0.0 {
                let placed = space.pre_concat(place);
                let frame = Rect::from_xywh(0.0, 0.0, w, h).filter(|_| cuts);
                let window = match frame {
                    Some(frame) => {
                        let at = placed.rounded();
                        Some(canvas.hard_window(frame, at, clip, self.budget)?)
                    }
                    None => None,
                };
                let content = placed.pre_concat(inside).settled();
                self.space = self.space.pre_concat(place).pre_concat(inside);
                self.sight = None;
                self.marking.push(id);
                let item = Item {
                    id,
                    tag: "g",
                    style: &style,
                    letters: None,
                };
                self.effects(item, content, canvas, window.as_ref().or(clip), None)?;
                self.marking.pop();
                if let Some(window) = window {
                    self.budget.free(window);
                }
            }
        }
        (self.viewport, self.space, self.sight) = user;
        self.level -= 1;
        Ok(())
    }

    pub fn used(&self, id: NodeId) -> Option<NodeId> {
        let target = self.href(id)?;
        let fresh = self.uses.len() < MAX_USE_DEPTH && !self.uses.contains(&target);
        fresh.then_some(target)
    }

    pub fn first(&self, id: NodeId) -> Option<NodeId> {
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
            shape.line.tight_box()
        } else {
            shape.line.bounds()
        };
        let Some(bbox) = bbox else {
            return Ok(());
        };
        self.charge_paint(&style.fill)?;
        self.charge_paint(&style.stroke)?;
        if self.sight.is_some() && self.unseen(self.drawn_box(shape.line, shape.tag, style)) {
            return Ok(());
        }
        if style.stroke_first {
            self.paint_line(&shape, style, bbox, ctm, canvas, clip)?;
        }
        let paint = self.painted(&style.fill, style.fill_opacity, bbox, ctm, style.color)?;
        if let Some((src, bytes)) = paint {
            let dev = shape.line.filled(ctm);
            let exact = shape.framed && !style.crisp;
            let sides = dev
                .as_ref()
                .filter(|_| exact)
                .and_then(|dev| glyph::upright_rect(dev));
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
        let width = style.stroke_width.of(self.diagonal());
        if width <= 0.0 {
            return Ok(());
        }
        let p = shape.line;
        let stroke = self.painted(&style.stroke, style.stroke_opacity, bbox, ctm, style.color)?;
        if let Some((src, bytes)) = stroke {
            let detail = tiny_skia::PathStroker::compute_resolution_scale(&ctm);
            let wide = [(ctm.sx, ctm.ky), (ctm.kx, ctm.sy)].map(|(x, y)| {
                let (x, y) = (width * x.abs(), width * y.abs());
                x.max(y) + x.min(y) / 2.0
            });
            if let Some(frame) = shape.frame(style, width, ctm) {
                canvas.frame(&frame, clip, src.as_ref(), self.budget)?;
            } else if !style.crisp && wide.iter().all(|w| *w <= 1.0) {
                if let Some(dashed) = self.dashed(p, style, detail)? {
                    let dev = dashed.transform(ctm);
                    let share = ((wide[0] + wide[1]) / 2.0 * 256.0) as u32;
                    canvas.hairline(&dev, style.cap, share, clip, src.as_ref(), self.budget)?;
                }
            } else if let Some(dev) = self
                .stroke(p, style, detail)?
                .and_then(|line| line.path(ctm))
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
        let server = match paint {
            Paint::Server(key, _) => self.svg.ids.get(&**key).copied(),
            _ => None,
        };
        let Some(server) = server else {
            let source = self.source(paint, opacity, bbox, ctm, current);
            return Ok(source.map(|source| (source, 0)));
        };
        self.at_home(server, |this| {
            if let Some(tile) = this.tile(paint, opacity, bbox, ctm)? {
                let bytes = tile.drawn.bytes();
                return Ok(Some((Box::new(tile) as Box<dyn Source>, bytes)));
            }
            let source = this.source(paint, opacity, bbox, ctm, current);
            Ok(source.map(|source| (source, 0)))
        })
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
        line: &Outline,
        style: &Style,
    ) -> Result<Option<f32>, ImageError> {
        if style.dash.is_empty() || style.stroke == Paint::None {
            return Ok(None);
        }
        let Some(own) = self.path_length(id) else {
            return Ok(None);
        };
        self.budget.spend(style.dash.len() as u64)?;
        Ok(Some(Track::new(line, 1.0, self.budget)?.length / own))
    }

    fn dashed(
        &mut self,
        line: &Outline,
        style: &Style,
        detail: f32,
    ) -> Result<Option<Outline>, ImageError> {
        if style.dash.is_empty() {
            return Ok(Some(line.clone()));
        }
        self.budget.spend(style.dash.len() as u64)?;
        let twice = 1 + style.dash.len() % 2;
        let side = self.diagonal();
        let dash = style.dash.iter().map(|d| d.of(side));
        let dash = dash.collect::<Vec<_>>().repeat(twice);
        track::dashed(
            line,
            (&dash, style.dash_offset.of(side)),
            detail,
            self.budget,
        )
    }

    pub fn stroke(
        &mut self,
        line: &Outline,
        style: &Style,
        detail: f32,
    ) -> Result<Option<Outline>, ImageError> {
        let Some(dashed) = self.dashed(line, style, detail)? else {
            return Ok(None);
        };
        pen::stroke(&dashed, &self.pen(style), detail, self.budget)
    }

    fn pen(&self, style: &Style) -> Stroke {
        Stroke {
            width: style.stroke_width.of(self.diagonal()),
            miter_limit: style.miter,
            line_cap: style.cap,
            line_join: style.join,
            dash: None,
        }
    }

    fn radii(&self, id: NodeId, tag: &str, style: &Style) -> Option<(f32, f32)> {
        let radius = |name: &str, axis: u8| self.stated(id, name, axis, style.size);
        match tag {
            "ellipse" | "rect" => Some(match (radius("rx", 0), radius("ry", 1)) {
                (Some(x), Some(y)) => (x, y),
                (Some(x), None) => (x, x),
                (None, Some(y)) => (y, y),
                (None, None) => (0.0, 0.0),
            }),
            "circle" => self.len(id, "r", 2, style.size).map(|r| (r, r)),
            _ => None,
        }
    }

    pub fn geometry(&self, id: NodeId, tag: &str, style: &Style, clips: bool) -> Option<Outline> {
        let l = |name: &str, axis: u8| self.len(id, name, axis, style.size);
        match tag {
            "rect" => {
                let (w, h) = (l("width", 0)?, l("height", 1)?);
                let (rx, ry) = self.radii(id, tag, style)?;
                let (x, y) = (l("x", 0).unwrap_or(0.0), l("y", 1).unwrap_or(0.0));
                path::rect((x, y, w, h), (rx, ry))
            }
            "circle" | "ellipse" => {
                let (rx, ry) = self.radii(id, tag, style)?;
                (rx > 0.0 && ry > 0.0).then_some(())?;
                let (cx, cy) = (l("cx", 0).unwrap_or(0.0), l("cy", 1).unwrap_or(0.0));
                if clips {
                    path::ellipse((cx, cy), (rx, ry))
                } else {
                    let (l, t) = (cx - rx, cy - ry);
                    path::oval([l, t, l + rx * 2.0, t + ry * 2.0], 0)
                }
            }
            "line" => {
                let v = |n: &str, axis: u8| l(n, axis).unwrap_or(0.0);
                path::poly(&[v("x1", 0), v("y1", 1), v("x2", 0), v("y2", 1)], false)
            }
            "polyline" | "polygon" => {
                path::poly(&path::points(self.attr(id, "points")?), tag == "polygon")
            }
            "path" => path::parse(self.attr(id, "d")?),
            _ => None,
        }
    }

    fn part(
        &mut self,
        id: NodeId,
        parent: &Style,
        frame: Around,
    ) -> Result<Option<Bounds>, ImageError> {
        let svg = self.svg;
        let Some(tag) = svg.tree.name(id).filter(|t| !UNRENDERED.contains(t)) else {
            return Ok(None);
        };
        self.charge(id)?;
        if svg.value(id, "display") == Some("none") {
            return Ok(None);
        }
        let style = parent.cascade(|p| svg.value(id, p));
        let (own, known) = self.own_transform(id, &style)?;
        let mut own = own.pre_concat(self.offset(id, &style));
        let saved = (self.viewport, self.space);
        if tag == "svg" && id != svg.root {
            let Some((_, inside, viewport)) = self.window(id, &style)? else {
                return Ok(None);
            };
            own = own.pre_concat(inside);
            self.viewport = viewport;
        }
        self.space = self.space.pre_concat(own);
        let b = match known.filter(|_| frame == Around::Fill) {
            Some(b) => b,
            None => self.bounds(id, &style, frame)?,
        };
        (self.viewport, self.space) = saved;
        Ok(b.and_then(|b| b.mapped(own)))
    }

    pub fn bbox(&mut self, id: NodeId, style: &Style) -> Result<Option<Bounds>, ImageError> {
        let bounds = self.bounds(id, style, Around::Fill)?;
        Ok(bounds.filter(|b| b.rect().is_some()))
    }

    fn bounds(
        &mut self,
        id: NodeId,
        style: &Style,
        frame: Around,
    ) -> Result<Option<Bounds>, ImageError> {
        let svg = self.svg;
        let Some(tag) = svg.tree.name(id) else {
            return Ok(None);
        };
        self.enter()?;
        let edge = match frame {
            Around::Fill => 0.0,
            Around::Stroke => self.edge(None, tag, style),
        };
        let b = match tag {
            "g" | "a" | "clipPath" | "marker" | "svg" => {
                let mut acc: Option<Bounds> = None;
                for &k in svg.tree.children(id) {
                    acc = match (acc, self.part(k, style, frame)?) {
                        (Some(a), Some(b)) => Some(a.joined(b)),
                        (a, b) => a.or(b),
                    };
                }
                acc
            }
            "switch" => match self.first(id) {
                Some(k) => self.part(k, style, frame)?,
                None => None,
            },
            "use" => match self.used(id) {
                Some(r) => {
                    self.uses.push(r);
                    let b = self.part(r, style, frame)?;
                    self.uses.pop();
                    b
                }
                _ => None,
            },
            "text" => {
                let laid = self.layout(id, style, self.zoom(style))?;
                let area = self.frame(&laid)?.map(Bounds::from);
                area.map(|area| area.grown(edge))
            }
            "image" => {
                let at = self.corner(id, style.size);
                let area = self.picture_size(id, style)?;
                let area = area.map(|size| Bounds { at, size });
                area.filter(|b| b.rect().is_some())
            }
            "rect" | "foreignObject" => (|| {
                let size = (
                    self.len(id, "width", 0, style.size)?,
                    self.len(id, "height", 1, style.size)?,
                );
                let at = self.corner(id, style.size);
                let shown = tag != "rect" || size.0 > 0.0 && size.1 > 0.0;
                let area = Some(Bounds { at, size }).filter(|b| shown && b.rect().is_some())?;
                Some(area.grown(if tag == "rect" { edge } else { 0.0 }))
            })(),
            "circle" | "ellipse" => (|| {
                let (rx, ry) = self.radii(id, tag, style)?;
                (rx > 0.0 && ry > 0.0).then_some(())?;
                let center = |name, axis| self.len(id, name, axis, style.size).unwrap_or(0.0);
                let area = Bounds {
                    at: (center("cx", 0) - rx, center("cy", 1) - ry),
                    size: (rx * 2.0, ry * 2.0),
                };
                Some(area.grown(edge))
            })(),
            _ => {
                let line = self.geometry(id, tag, style, false);
                let ink = match &line {
                    Some(line) if edge > 0.0 => {
                        pen::stroke(line, &self.pen(style), 1.0, self.budget)?
                    }
                    _ => None,
                };
                let area = ink.or(line).and_then(|line| line.tight_box());
                area.map(Bounds::from)
            }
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
        let solid = |c: Rgba| -> Option<Box<dyn Source>> { Some(Box::new(Solid::new(c, opacity))) };
        let (key, plain) = paint.parts();
        let fallback = || plain.color(current).and_then(solid);
        let Some(&id) = key.and_then(|key| self.svg.ids.get(key)) else {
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
            let read = |v: &str| match user {
                true => style::length(v, 16.0, base),
                false => fraction(v),
            };
            let own = self.inherited(id, name).and_then(read);
            own.or_else(|| read(default)).unwrap_or(0.0)
        };
        let mut space = ctm;
        if !user {
            space = space.pre_concat(Bounds::from(bbox).units().into());
        }
        if let Some(t) = self.inherited(id, "gradientTransform") {
            space = space.pre_concat(style::transform(t).into());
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
            let r = coord("r", "50%", self.diagonal());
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
            opacity: (opacity * 255.0).round() / 255.0,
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
        let moved = attr("patternTransform").map(|t| style::transform(t).into());
        let space = ctm
            .pre_concat(moved.unwrap_or_default())
            .pre_concat(Transform::from_translate(x, y));
        let axis = |x: f32, y: f32| (x * x + y * y).sqrt();
        let (sx, sy) = (axis(space.sx, space.ky), axis(space.kx, space.sy));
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
        let viewed = chain.iter().copied().find(|&p| svg.states_view(p));
        if viewed.is_some_and(|p| svg.has_empty_view(p)) {
            return Ok(None);
        }
        let view = viewed.and_then(|p| svg.view_box(p));
        let inner = match view {
            Some(view) => view_box(view, attr("preserveAspectRatio").unwrap_or(""), w, h).into(),
            None if attr("patternContentUnits") == Some("objectBoundingBox") => {
                Transform::from_scale(bbox.width(), bbox.height())
            }
            None => Transform::identity(),
        };
        let drawn = Canvas::reserve(tw as u32, th as u32, self.budget)?;
        let mut drawn = drawn.of_tile(true);
        self.budget.spend(drawn.bytes())?;
        self.enter()?;
        self.uses.push(content);
        let tiled = std::mem::replace(&mut self.tiled, true);
        let base = self.style_above(content)?;
        self.at_home(content, |this| {
            if let Some([_, _, vw, vh]) = view {
                this.viewport = (vw, vh);
            }
            let inside = scale.pre_concat(inner).into();
            let mut children = svg.tree.children(content).iter();
            children.try_for_each(|&k| this.node(k, &base, inside, &mut drawn, None))
        })?;
        self.tiled = tiled;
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
        let mut style = Rc::new(Style::default());
        let mut above = Vec::new();
        let mut next = svg.tree.parent(id);
        while let Some(parent) = next {
            if let Some(known) = self.styles.get(&parent) {
                style = known.clone();
                break;
            }
            above.push(parent);
            next = svg.tree.parent(parent);
        }
        for parent in above.into_iter().rev() {
            self.budget.spend(svg.weight(parent))?;
            style = Rc::new(style.cascade(|p| svg.value(parent, p)));
            self.styles.insert(parent, style.clone());
        }
        Ok(style.cascade(|p| svg.value(id, p)))
    }

    fn at_home<T>(
        &mut self,
        id: NodeId,
        draw: impl FnOnce(&mut Self) -> Result<T, ImageError>,
    ) -> Result<T, ImageError> {
        let home = self.home_of(id)?;
        let user = (self.viewport, self.space, self.sight);
        (self.viewport, self.space, self.sight) = (home.0, home.1, None);
        let done = draw(self);
        (self.viewport, self.space, self.sight) = user;
        done
    }

    fn home_of(&mut self, id: NodeId) -> Result<Home, ImageError> {
        let svg = self.svg;
        let above = |id| svg.tree.parent(id).filter(|id| *id != svg.root);
        let mut home = self.home;
        let mut path = Vec::new();
        let mut next = above(id);
        while let Some(parent) = next {
            if let Some(known) = self.homes.get(&parent) {
                home = *known;
                break;
            }
            path.push(parent);
            next = above(parent);
        }
        let user = (self.viewport, self.space);
        (self.viewport, self.space) = home;
        for id in path.into_iter().rev() {
            self.budget.spend(svg.weight(id))?;
            let tag = svg.tree.name(id).unwrap_or_default();
            if MOVED.contains(&tag) {
                let style = self.style_above(id)?;
                let own = self.own_transform(id, &style)?.0;
                self.space = self.space.pre_concat(own);
                let window = (tag == "svg").then(|| self.window(id, &style));
                if let Some((_, inside, viewport)) = window.transpose()?.flatten() {
                    self.space = self.space.pre_concat(inside);
                    self.viewport = viewport;
                }
            }
            self.homes.insert(id, (self.viewport, self.space));
        }
        let home = (self.viewport, self.space);
        (self.viewport, self.space) = user;
        Ok(home)
    }

    fn units_space(
        &self,
        id: NodeId,
        name: &str,
        own: Matrix,
        bbox: Option<Bounds>,
    ) -> Option<Transform> {
        if self.attr(id, name) != Some("objectBoundingBox") {
            return Some(own.into());
        }
        let bbox = bbox.filter(|b| !b.is_flat())?;
        Some(own.pre_concat(bbox.units()).into())
    }

    fn clip<'c>(
        &mut self,
        id: NodeId,
        ctm: Transform,
        bbox: Option<Bounds>,
        canvas: &Canvas,
        outer: Option<&'c Clip<'c>>,
    ) -> Result<Option<Clip<'c>>, ImageError> {
        let clip = self.refer(id, "clip-path", "clipPath");
        let Some(clip) = clip.filter(|clip| !self.clips.contains(clip)) else {
            return Ok(None);
        };
        self.enter()?;
        self.clips.push(clip);
        let cut = self.at_home(clip, |this| {
            this.clip_path(clip, id, ctm, bbox, canvas, outer)
        })?;
        self.clips.pop();
        self.level -= 1;
        Ok(Some(cut))
    }

    fn cut(&mut self, shape: Cover, cuts: &[&Clip]) -> Result<Option<Cover>, ImageError> {
        if cuts.is_empty() {
            return Ok(Some(shape));
        }
        self.budget.release(shape.1.len() as u64);
        let mut shape = Clip::hold(shape.0, shape.1, self.budget)?;
        for cut in cuts {
            shape = shape.within(Some(cut), self.budget)?;
        }
        let left = shape.region.area() > 0;
        Ok(left.then_some((shape.region, shape.alpha)))
    }

    fn clips_as_mask(&mut self, clip: NodeId) -> Result<bool, ImageError> {
        if let Some(&masks) = self.masked.get(&clip) {
            return Ok(masks);
        }
        let masks = self.needs_mask(clip)?;
        self.masked.insert(clip, masks);
        Ok(masks)
    }

    fn needs_mask(&mut self, clip: NodeId) -> Result<bool, ImageError> {
        let svg = self.svg;
        let mut next = Some(clip);
        for _ in 0..MAX_HREF_DEPTH {
            let Some(clip) = next else { break };
            let base = self.style_above(clip)?;
            let parts = self.clip_parts(clip, &base, Transform::identity())?;
            let masks =
                |part: &ClipPart| !part.users.is_empty() || svg.tree.name(part.id) == Some("text");
            if parts.len() > MOST_JOINED_SHAPES || parts.iter().any(masks) {
                return Ok(true);
            }
            next = self.refer(clip, "clip-path", "clipPath");
        }
        Ok(false)
    }

    fn uncut(&mut self, id: NodeId) {
        let basic = self.svg.value(id, "clip-path").and_then(basic::find);
        if basic.is_some() {
            self.missing.insert("clip-path");
        }
    }

    fn clip_parts(
        &mut self,
        id: NodeId,
        base: &Style,
        space: Transform,
    ) -> Result<Vec<ClipPart>, ImageError> {
        let svg = self.svg;
        let clips = |tag: &str| tag == "text" || SHAPES.contains(&tag);
        let shown = |id: NodeId| svg.value(id, "display") != Some("none");
        let mut parts = Vec::new();
        self.uncut(id);
        for &k in svg.tree.children(id) {
            let Some(tag) = svg.tree.name(k) else {
                continue;
            };
            self.charge(k)?;
            if !shown(k) || !(clips(tag) || tag == "use") {
                continue;
            }
            self.uncut(k);
            let mut id = k;
            let mut style = base.cascade(|p| svg.value(k, p));
            let mut inside = self.own_transform(k, &style)?.0;
            let mut users = Vec::new();
            if tag == "use" {
                let target = self.href(k).filter(|id| shown(*id));
                let Some(target) = target.filter(|id| svg.tree.name(*id).is_some_and(clips)) else {
                    continue;
                };
                self.charge(target)?;
                let (x, y) = self.corner(k, style.size);
                inside = inside.pre_concat(Matrix::translate(x, y));
                let own = style.cascade(|p| svg.value(target, p));
                if self.refer(k, "clip-path", "clipPath").is_some() {
                    users.push((k, style, space.pre_concat(inside.into())));
                }
                inside = inside.pre_concat(self.own_transform(target, &own)?.0);
                (id, style) = (target, own);
                self.uncut(id);
            }
            if !style.visible {
                continue;
            }
            let at = space.pre_concat(inside.into());
            if self.refer(id, "clip-path", "clipPath").is_some() {
                users.push((id, style.clone(), at));
            }
            parts.push(ClipPart {
                id,
                style,
                own: inside,
                at,
                users,
            });
        }
        Ok(parts)
    }

    fn joined_paths(
        &mut self,
        id: NodeId,
        bbox: Option<Bounds>,
    ) -> Result<Option<Vec<ClipGroup>>, ImageError> {
        let svg = self.svg;
        let mut seen = HashSet::new();
        let mut groups = Vec::new();
        let mut next = Some(id);
        while let Some(id) = next {
            seen.insert(id);
            self.budget.spend(svg.weight(id))?;
            match self.at_home(id, |this| this.clip_lines(id, bbox))? {
                ClipLines::Empty => {
                    let nothing = ClipGroup {
                        lines: Vec::new(),
                        space: Transform::identity(),
                    };
                    return Ok(Some(vec![nothing]));
                }
                ClipLines::Apart => return Ok(None),
                ClipLines::Joined(group) => groups.push(group),
            }
            next = self
                .refer(id, "clip-path", "clipPath")
                .filter(|id| !seen.contains(id) && !self.clips.contains(id));
        }
        Ok(Some(groups))
    }

    fn clip_lines(&mut self, id: NodeId, bbox: Option<Bounds>) -> Result<ClipLines, ImageError> {
        let base = self.style_above(id)?;
        let own = self.own_transform(id, &base)?.0;
        let Some(space) = self.units_space(id, "clipPathUnits", own, bbox) else {
            return Ok(ClipLines::Empty);
        };
        let parts = self.clip_parts(id, &base, space)?;
        if parts.len() > MOST_JOINED_SHAPES {
            return Ok(ClipLines::Apart);
        }
        let mut lines = Vec::new();
        for part in parts {
            let tag = self.svg.tree.name(part.id).unwrap_or_default();
            if tag == "text" || !part.users.is_empty() {
                return Ok(ClipLines::Apart);
            }
            if let Some(line) = self.geometry(part.id, tag, &part.style, true) {
                let own = part.own.into();
                lines.push(ClipLine {
                    frame: line.tight_box().and_then(|frame| mapped(frame, own)),
                    line: line.transform(own),
                    rule: part.style.clip_rule,
                    stroked: part.style.stroke != Paint::None,
                });
            }
        }
        Ok(ClipLines::Joined(ClipGroup { lines, space }))
    }

    fn joined_clip<'c>(
        &mut self,
        id: NodeId,
        groups: Vec<ClipGroup>,
        ctm: Transform,
        canvas: &Canvas,
        outer: Option<&'c Clip<'c>>,
    ) -> Result<Option<Clip<'c>>, ImageError> {
        let around = |group: &ClipGroup| {
            let frames = group.lines.iter().map(|line| line.frame);
            mapped(frames.fold(None, union)?, group.space)
        };
        let stroked = groups.iter().any(|g| g.lines.iter().any(|l| l.stroked));
        let frames = groups.iter().map(around).collect::<Option<Vec<_>>>();
        let frame = frames.filter(|_| !stroked).and_then(|frames| {
            let mut frames = frames.into_iter();
            let first = frames.next()?;
            frames.try_fold(first, canvas::shared)
        });
        let shapes = |group: ClipGroup| {
            let lines = group.lines.into_iter();
            (lines.map(|l| (l.line, l.rule)).collect(), group.space)
        };
        let spaces: Vec<Transform> = groups.iter().map(|group| group.space).collect();
        let known = self.joined.get(&id).filter(|clip| clip.spaces == spaces);
        let shape = match known {
            Some(clip) => clip.shape.clone(),
            None => {
                let groups = groups.into_iter().map(shapes).collect();
                let shape = combine::combined(groups, self.budget).map(Rc::new);
                let clip = JoinedClip {
                    spaces,
                    shape: shape.clone(),
                };
                self.joined.insert(id, clip);
                shape
            }
        };
        let Some((line, rule)) = shape.as_deref() else {
            return Ok(None);
        };
        self.line_clip(line, *rule, frame, ctm, canvas, outer)
            .map(Some)
    }

    fn line_clip<'c>(
        &mut self,
        line: &Outline,
        rule: FillRule,
        frame: Option<Rect>,
        ctm: Transform,
        canvas: &Canvas,
        outer: Option<&'c Clip<'c>>,
    ) -> Result<Clip<'c>, ImageError> {
        if let Some(frame) = line.upright_rect() {
            return canvas.joined_window(frame, ctm, outer, self.budget);
        }
        let Some(path) = line.path(ctm) else {
            return Clip::hold(Region::default(), Vec::new(), self.budget);
        };
        let frame = frame.and_then(whole_units);
        let area = canvas.limited(canvas.whole());
        let area = frame.map_or(area, |frame| canvas.framed(frame, ctm));
        let round = line.bounds().filter(|_| line.is_round());
        if let Some(outer) = outer.filter(|o| round.is_some_and(|round| o.holds(round, ctm))) {
            let clip = area.path_clip(&path, rule, Some(outer), self.budget)?;
            return clip.within(Some(outer), self.budget);
        }
        let clip = area.path_clip(&path, rule, outer, self.budget)?;
        match frame.filter(|_| round.is_none()) {
            Some(frame) => canvas.boxed(clip, frame, ctm, outer, self.budget),
            None => clip.apart_in(outer, self.budget),
        }
    }

    fn basic(
        &mut self,
        id: NodeId,
        style: &Style,
        letters: Option<&Laid>,
    ) -> Result<Option<(Option<Outline>, FillRule)>, ImageError> {
        let svg = self.svg;
        let basic = svg.value(id, "clip-path").and_then(basic::find);
        let Some(basic) = basic.filter(|_| id != svg.root) else {
            return Ok(None);
        };
        let area = match letters {
            Some(laid) => self.frame(laid)?.map(Bounds::from),
            None => self.bounds(id, style, basic.frame)?,
        };
        let reading = basic::Reading {
            em: style.size,
            attribute: svg.declared(id, "clip-path").is_none(),
        };
        Ok(basic.line(&reading, area.unwrap_or_default()).ok())
    }

    fn clip_around_cut_shapes<'c>(
        &mut self,
        id: NodeId,
        ctm: Transform,
        canvas: &Canvas,
    ) -> Result<Option<Clip<'c>>, ImageError> {
        let above = self.refer(id, "clip-path", "clipPath");
        let Some(above) = above.filter(|above| !self.clips.contains(above)) else {
            return Ok(None);
        };
        let base = self.style_above(id)?;
        let bbox = self.bbox(id, &base)?;
        if let Some(groups) = self.joined_paths(above, bbox)? {
            if let Some(clip) = self.joined_clip(above, groups, ctm, canvas, None)? {
                return Ok(Some(clip));
            }
        }
        let base = self.style_above(above)?;
        let own = self.own_transform(above, &base)?.0;
        let space = self.units_space(above, "clipPathUnits", own, bbox);
        let area = self.bbox(above, &base)?.and_then(|b| b.rect());
        let area = area
            .zip(space)
            .and_then(|(area, space)| mapped(area, space));
        match area.and_then(whole_units) {
            Some(frame) => canvas.window(frame, ctm, None, self.budget).map(Some),
            None => Clip::hold(Region::default(), Vec::new(), self.budget).map(Some),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn clip_path<'c>(
        &mut self,
        id: NodeId,
        user: NodeId,
        ctm: Transform,
        bbox: Option<Bounds>,
        canvas: &Canvas,
        outer: Option<&'c Clip<'c>>,
    ) -> Result<Clip<'c>, ImageError> {
        let nothing = Region::default();
        let svg = self.svg;
        self.budget.spend(svg.weight(id))?;
        let above = self.refer(id, "clip-path", "clipPath");
        let above = above.filter(|above| !self.clips.contains(above));
        let shapes = svg.tree.children(id).iter();
        let mut shapes = shapes.filter(|k| svg.tree.name(**k).is_some());
        let mut as_path = false;
        if self.budget.joins > 0 && (above.is_some() || shapes.nth(1).is_some()) {
            let groups = self.joined_paths(id, bbox)?;
            as_path = above.is_some() && groups.is_some();
            let groups = groups.filter(|groups| groups.len() > 1 || groups[0].lines.len() > 1);
            if let Some(groups) = groups {
                if let Some(clip) = self.joined_clip(id, groups, ctm, canvas, outer)? {
                    return Ok(clip);
                }
            }
        }
        let base = self.style_above(id)?;
        let own = self.own_transform(id, &base)?.0;
        let Some(space) = self.units_space(id, "clipPathUnits", own, bbox) else {
            return Clip::hold(nothing, Vec::new(), self.budget);
        };
        let parts = self.clip_parts(id, &base, space)?;
        let cut = parts.iter().any(|part| !part.users.is_empty());
        let nested = cut || above.is_some();
        if let Some(above) = above.filter(|_| !as_path) {
            as_path = self.joined_paths(above, bbox)?.is_some();
        }
        let shared = |region: Region, clip: Option<&Clip>| match clip {
            Some(clip) => region.shared(&clip.region),
            None => region,
        };
        let bare = canvas.limited(canvas.whole());
        let above = self.clip(id, ctm, bbox, &bare, None)?;
        let limit = above.as_ref().filter(|_| as_path);
        let shown = shared(shared(canvas.whole(), outer), limit);
        let around = if cut {
            let at = ctm.pre_concat(space);
            self.clip_around_cut_shapes(id, at, &canvas.limited(shown))?
        } else {
            None
        };
        let mut shapes: Vec<Cover> = Vec::new();
        let mut frames = Vec::new();
        let mut last = None;
        let mut drawn = parts.iter().filter(|part| {
            let tag = svg.tree.name(part.id).unwrap_or_default();
            tag == "text" || self.geometry(part.id, tag, &part.style, true).is_some()
        });
        let lone = !nested && (parts.len() == 1 || drawn.nth(1).is_none());
        for part in parts {
            let Some(tag) = svg.tree.name(part.id) else {
                continue;
            };
            let mut own = Vec::new();
            let around = around.as_ref().filter(|_| !part.users.is_empty());
            let mut within = shared(shown, around);
            for (user, style, at) in part.users {
                let bbox = self.bbox(user, &style)?;
                let at = ctm.pre_concat(at);
                let clip = self.clip(user, at, bbox, &canvas.limited(within), None)?;
                within = shared(within, clip.as_ref());
                own.extend(clip);
            }
            let cuts: Vec<&Clip> = own.iter().chain(around).collect();
            if tag == "text" {
                let at = ctm.pre_concat(part.at);
                let home = self.space;
                self.space = home.pre_concat(part.own);
                for letter in self.covers(part.id, &part.style, at, canvas)? {
                    shapes.extend(self.cut(letter, &cuts)?);
                }
                self.space = home;
                frames.push(None);
            } else if let Some(line) = self.geometry(part.id, tag, &part.style, true) {
                let stroked = part.style.stroke != Paint::None;
                let frame = line.tight_box().filter(|_| !stroked);
                let moved = part.own.into();
                let frame = frame.and_then(|frame| mapped(mapped(frame, moved)?, space));
                let line = line.transform(moved).transform(space);
                if let Some(dev) = line.filled(ctm) {
                    let own = frame.filter(|_| lone);
                    let area = canvas.limited(within);
                    let area = match own.and_then(whole_units) {
                        Some(frame) => area.framed(frame, ctm),
                        None => area,
                    };
                    frames.push(frame);
                    last = Some(line);
                    let rule = part.style.clip_rule;
                    let shape = area.coverage(&dev, rule, false, None, self.budget)?;
                    if let Some(shape) = shape {
                        self.budget.hold(shape.1.len() as u64)?;
                        shapes.extend(self.cut(shape, &cuts)?);
                    }
                }
            }
            own.into_iter().for_each(|cut| self.budget.free(cut));
        }
        let lone = last.filter(|_| lone);
        if let Some(frame) = lone.as_ref().and_then(Outline::upright_rect) {
            for (_, alpha) in shapes {
                self.budget.release(alpha.len() as u64);
            }
            return canvas.joined_window(frame, ctm, outer, self.budget);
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
        around.into_iter().for_each(|clip| self.budget.free(clip));
        let mut clip = Clip::hold(whole, alpha, self.budget)?.of_path();
        if let Some(above) = above {
            clip = clip.within(Some(&above), self.budget)?;
            self.budget.free(above);
        }
        if nested && svg.tree.name(user) == Some("clipPath") {
            return clip.apart_in(outer, self.budget);
        }
        let round = lone.filter(Outline::is_round);
        let round = round.and_then(|line| line.bounds());
        if round.is_some_and(|round| outer.is_some_and(|outer| outer.holds(round, ctm))) {
            return clip.within(outer, self.budget);
        }
        let frames = match round {
            Some(_) => None,
            None => frames.into_iter().collect::<Option<Vec<_>>>(),
        };
        let frame = frames.and_then(|frames| frames.into_iter().map(Some).fold(None, union));
        let Some(frame) = frame.and_then(whole_units) else {
            return clip.apart_in(outer, self.budget);
        };
        canvas.boxed(clip, frame, ctm, outer, self.budget)
    }

    pub(super) fn mask_region(
        &mut self,
        mask: NodeId,
        bbox: Option<Bounds>,
        size: f32,
    ) -> Result<Option<Rect>, ImageError> {
        self.at_home(mask, |this| {
            Ok(this.user_region(mask, "maskUnits", bbox, size))
        })
    }

    pub(super) fn user_region(
        &self,
        id: NodeId,
        units: &str,
        bbox: Option<Bounds>,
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
        if user {
            return Some(r);
        }
        let bbox = bbox.filter(|b| !b.is_flat())?;
        mapped(r, bbox.units().into())
    }

    fn mask(
        &mut self,
        id: NodeId,
        region: Rect,
        space: Space,
        bbox: Option<Bounds>,
        shown: &Region,
    ) -> Result<Clip<'static>, ImageError> {
        let unit = Matrix::default();
        let Some(units) = self.units_space(id, "maskContentUnits", unit, bbox) else {
            return Clip::hold(Region::default(), Vec::new(), self.budget);
        };
        let outer = space.within(shown);
        let window = shown.sharp_window(region, outer.rounded(), self.budget)?;
        let at = window.region;
        self.budget.spend(at.area())?;
        let layer = Canvas::reserve(at.w, at.h, self.budget)?;
        let mut layer = layer.of_tile(self.tiled);
        let svg = self.svg;
        let base = self.style_above(id)?;
        let inside = outer.within(&at).placed(units);
        self.at_home(id, |this| {
            let mut children = svg.tree.children(id).iter();
            children.try_for_each(|&k| this.node(k, &base, inside, &mut layer, None))
        })?;
        layer.multiply(&window, &at);
        self.budget.free(window);
        let alpha = if svg.value(id, "mask-type") == Some("alpha") {
            layer.px.as_chunks::<4>().0.iter().map(|p| p[3]).collect()
        } else {
            layer.luminance()
        };
        let at = at.moved(shown.left, shown.top);
        let out = Clip::hold(at, alpha, self.budget)?;
        self.budget.release(layer.bytes());
        Ok(out)
    }

    fn image(
        &mut self,
        id: NodeId,
        style: &Style,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        if !style.visible {
            return Ok(());
        }
        let href = self.attr(id, "href").unwrap_or_default().trim();
        if !is_absolute(href) {
            return Ok(());
        }
        let payload = self.payload(id);
        let (x, y) = self.corner(id, style.size);
        let sides = self.picture_sides(id, style);
        let par = self.attr(id, "preserveAspectRatio").unwrap_or("");
        let capacity = payload.as_ref().map_or(0, |p| p.data.len() as u64);
        self.budget.hold(capacity)?;
        let bytes = payload.as_ref().and_then(Payload::unpacked);
        let bytes = bytes.unwrap_or_default();
        let mut found = Found::Missing;
        if let Some((w, h)) = self.sized(sides, &bytes) {
            let frame = [x, y, w, h];
            if self.unseen(Some(Sight::new(frame))) {
                self.budget.release(capacity);
                return Ok(());
            }
            let scheme = self.svg.scheme_at(id);
            found = self.embedded((&bytes, &scheme), frame, par, space, canvas, clip)?;
            if found == Found::Broken && !par.trim_start().starts_with("none") {
                self.embedded(
                    (BROKEN_IMAGE, &Rc::default()),
                    frame,
                    par,
                    space,
                    canvas,
                    clip,
                )?;
            }
        }
        if found != Found::Drawn && in_url(href).is_some() {
            self.missing.insert("image");
        }
        if found == Found::Drawn {
            canvas.shown(clip);
        }
        self.budget.release(capacity);
        Ok(())
    }

    fn payload(&self, id: NodeId) -> Option<Payload<'a>> {
        let (meta, data) = in_url(self.attr(id, "href")?.trim())?.split_once(',')?;
        let kind = meta.split(';').next().unwrap_or_default().trim();
        Some(Payload {
            data,
            coded: meta.ends_with(";base64"),
            vector: kind.eq_ignore_ascii_case("image/svg+xml"),
        })
    }

    fn picture_sides(&self, id: NodeId, style: &Style) -> [Option<f32>; 2] {
        [("width", 0), ("height", 1)].map(|(name, axis)| self.stated(id, name, axis, style.size))
    }

    fn sized(&mut self, sides: [Option<f32>; 2], bytes: &[u8]) -> Option<(f32, f32)> {
        if let [Some(w), Some(h)] = sides {
            return Some((w, h));
        }
        let media = self.limits.media();
        let ((nw, nh), in_ratio) = if super::is_svg(bytes) {
            let own = Svg::measure(self.fonts, bytes, &media, &mut self.budget.work).ok()?;
            (own.size_in(super::DEFAULT_SIZE), own.ratio.is_some())
        } else {
            let (w, h) = images::media_info(bytes, &media).ok()?.natural;
            ((w as f32, h as f32), true)
        };
        let in_ratio = in_ratio && nw > 0.0 && nh > 0.0;
        Some(match sides {
            [Some(w), _] => (w, if in_ratio { w * nh / nw } else { nh }),
            [_, Some(h)] => (if in_ratio { h * nw / nh } else { nw }, h),
            _ => (nw, nh),
        })
    }

    fn picture_size(
        &mut self,
        id: NodeId,
        style: &Style,
    ) -> Result<Option<(f32, f32)>, ImageError> {
        let sides = self.picture_sides(id, style);
        if let [Some(w), Some(h)] = sides {
            return Ok(Some((w, h)));
        }
        let Some(payload) = self.payload(id) else {
            return Ok(None);
        };
        let weight = payload.data.len() as u64;
        self.budget.spend(weight)?;
        self.budget.hold(weight)?;
        let size = payload
            .unpacked()
            .and_then(|bytes| self.sized(sides, &bytes));
        self.budget.release(weight);
        Ok(size)
    }

    fn embedded(
        &mut self,
        (bytes, scheme): (&[u8], &Rc<Scheme>),
        [x, y, w, h]: [f32; 4],
        par: &str,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Result<Found, ImageError> {
        let Some(frame) = Rect::from_xywh(x, y, w, h) else {
            return Ok(Found::Drawn);
        };
        let ctm = space.rounded();
        let Some(shown) = rect_path(frame).transform(ctm) else {
            return Ok(Found::Drawn);
        };
        let media = self.limits.media();
        if super::is_svg(bytes) {
            if self.depth + 1 > MAX_IMAGE_DEPTH {
                return Ok(Found::Missing);
            }
            let weight = bytes.len() as u64;
            self.budget.spend(weight * super::BYTE_WORK)?;
            self.budget.hold(weight)?;
            let mut inner = match Svg::parse(bytes, &media, &mut self.budget.work, 0.0, scheme) {
                Ok(inner) => inner,
                Err(error) => {
                    self.budget.release(weight);
                    return Ok(Found::without(error));
                }
            };
            let size = match par.trim_start().starts_with("none") {
                true => inner.intrinsic().size_in((w, h)),
                false => (w, h),
            };
            if size.0.round() < 1.0 || size.1.round() < 1.0 {
                self.budget.release(weight);
                return Ok(Found::Drawn);
            }
            let (iw, ih) = transform::laid_out(size);
            inner.settle(self.fonts, size, &mut self.budget.work)?;
            let (vb, par) = inner.frame((iw, ih));
            let Some(around) = whole_units(frame) else {
                self.budget.release(weight);
                return Ok(Found::Drawn);
            };
            let hard = canvas.hard_window(around, ctm, clip, self.budget)?;
            let window = canvas.window(frame, ctm, Some(&hard), self.budget)?;
            let space = Space::of_image(space, [x, y, w, h], size);
            let inside = view_box(vb, par, iw, ih);
            let mut nested = Renderer::new(
                &inner,
                self.fonts,
                self.limits,
                self.budget,
                self.missing,
                self.depth + 1,
            );
            nested.viewport = (vb[2], vb[3]);
            nested.space = inside;
            nested.home = (nested.viewport, nested.space);
            nested.level = self.level;
            nested.tiled = self.tiled;
            let filled = nested.ground(inner.root, &shown, canvas, Some(&window))?;
            let again = match filled {
                true => Some(canvas.window(frame, ctm, Some(&window), nested.budget)?),
                false => None,
            };
            let within = again.as_ref().unwrap_or(&window);
            nested.outer(space, size, inside, canvas, Some(within))?;
            if let Some(again) = again {
                self.budget.free(again);
            }
            self.budget.free(window);
            self.budget.free(hard);
            self.budget.release(weight);
            return Ok(Found::Drawn);
        }
        let info = match images::media_info(bytes, &media) {
            Ok(info) => info,
            Err(_) if images::may_have_pixels(bytes) => return Ok(Found::Missing),
            Err(error) => return Ok(Found::without(error)),
        };
        let cost = info.cost;
        self.budget.spend(cost + info.profile_work)?;
        self.budget.hold(cost)?;
        let align = Align::read(par);
        let Some(place) = Place::new(align, &info, [x, y, w, h], ctm, self.tiled) else {
            self.budget.release(cost);
            return Ok(Found::Drawn);
        };
        let Ok(level) = images::decode_part(bytes, place.part, place.detail, &media) else {
            self.budget.release(cost);
            return Ok(Found::Missing);
        };
        if let Some(shown) = rect_path(place.onto).transform(ctm) {
            let frame = glyph::upright_rect(&shown).map(Frame::full);
            let pixels = frame.as_ref().map(|frame| canvas.pixels(frame));
            if self.tiled || frame.is_none() {
                self.budget.spend(canvas.reach(&shown).area())?;
            }
            let picture = place.picture(level, pixels);
            if let Some(frame) = frame {
                canvas.frame(&frame, clip, picture.as_ref(), self.budget)?;
            } else {
                let rule = FillRule::Winding;
                canvas.fill(&shown, rule, false, clip, picture.as_ref(), self.budget)?;
            }
        }
        self.budget.release(cost);
        Ok(Found::Drawn)
    }
}

fn is_absolute(url: &str) -> bool {
    let scheme = url.split_once(':').map_or("", |(scheme, _)| scheme);
    let named = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
    url.starts_with('#')
        || scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(named)
}

fn fraction(s: &str) -> Option<f32> {
    style::length(s, 16.0, 1.0)
}

fn in_url(url: &str) -> Option<&str> {
    let scheme = url.get(..5)?;
    scheme.eq_ignore_ascii_case("data:").then(|| &url[5..])
}

struct Payload<'a> {
    data: &'a str,
    coded: bool,
    vector: bool,
}

impl Payload<'_> {
    fn unpacked(&self) -> Option<Vec<u8>> {
        let bytes = match self.coded {
            true => base64(self.data)?,
            false => percent(self.data),
        };
        (super::is_svg(&bytes) == self.vector).then_some(bytes)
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
