use super::html::{self, Node, NodeId, Tree};
use super::rules::{self, Palette};
use crate::chart::Theme;
use crate::color::Rgba;
use crate::display::{DisplayList, Item, Radii, Rect, Shape};
use crate::fonts::{FamilyList, Fonts};
use crate::limits::{LimitError, Limits};
use crate::text::{
    layout, Advances, Direction, Inline, InlineBackground, LayoutError, OverflowWrap, Paragraph,
    TextLayout, TextStyle, WhiteSpace,
};
use std::collections::BTreeSet;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Posted,
    MarkdownEndpoint,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub width: f32,
    pub dpr: f32,
    pub font_scale: f32,
    pub page_y: f32,
    pub theme: Theme,
    pub limits: Limits,
    pub origin: Origin,
}

impl Options {
    pub fn new(width: f32, theme: Theme) -> Options {
        Options {
            width,
            dpr: 2.0,
            font_scale: 1.0,
            page_y: 0.0,
            theme,
            limits: Limits::default(),
            origin: Origin::Posted,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarkdownError {
    Limit(LimitError),
    Layout(LayoutError),
}

impl MarkdownError {
    pub fn code(&self) -> &'static str {
        match self {
            MarkdownError::Limit(e) => e.code(),
            MarkdownError::Layout(_) => "font-size-out-of-range",
        }
    }
}

impl fmt::Display for MarkdownError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MarkdownError::Limit(e) => write!(f, "{}: {e}", e.code()),
            MarkdownError::Layout(e) => write!(f, "{}: {e}", self.code()),
        }
    }
}

impl std::error::Error for MarkdownError {}

impl From<LimitError> for MarkdownError {
    fn from(e: LimitError) -> Self {
        MarkdownError::Limit(e)
    }
}

impl From<LayoutError> for MarkdownError {
    fn from(e: LayoutError) -> Self {
        MarkdownError::Layout(e)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Warning {
    pub code: &'static str,
    pub element: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub width: f32,
    pub height: f32,
    pub warnings: Vec<Warning>,
    pub clipped_lines: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockBox {
    pub tag: &'static str,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineBox {
    pub text: String,
    pub x: f32,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLines {
    pub tag: &'static str,
    pub lines: Vec<LineBox>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Geometry {
    pub blocks: Vec<BlockBox>,
    pub texts: Vec<TextLines>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub list: DisplayList,
    pub report: Report,
    pub geometry: Geometry,
}

pub fn render_markdown(
    fonts: &Fonts,
    body_html: &str,
    opts: &Options,
) -> Result<Rendered, MarkdownError> {
    let limits = &opts.limits;
    limits.html(body_html)?;
    limits.surface(opts.width, opts.font_scale)?;
    limits.page_y(opts.page_y)?;
    limits.output(opts.width, 1.0, opts.dpr)?;
    let tree = html::parse(body_html, limits.max_nesting).map_err(|depth| LimitError::Nesting {
        depth,
        max: limits.max_nesting,
    })?;
    let pal = match opts.theme {
        Theme::Light => &rules::LIGHT,
        Theme::Dark => &rules::DARK,
    };
    let lift = (opts.page_y * opts.dpr).round() / opts.dpr;
    let mut engine = Engine {
        fonts,
        tree: &tree,
        pal,
        scale: opts.font_scale,
        dpr: opts.dpr,
        lift,
        sans: FamilyList::parse(rules::SANS),
        mono: FamilyList::parse(rules::MONO),
        emoji: FamilyList::parse(rules::EMOJI_FAMILY),
        items: Vec::new(),
        under: Vec::new(),
        batches: 0,
        warnings: BTreeSet::new(),
        clipped: 0,
        geometry: Geometry::default(),
        waiting: Vec::new(),
        markers: Vec::new(),
        endpoint: opts.origin == Origin::MarkdownEndpoint,
    };
    let root = Ctx::root(pal, opts.font_scale);
    let origin = opts.page_y - lift;
    let mut flow = Flow {
        y: origin,
        margin: 0.0,
    };
    engine.children(Tree::ROOT, &root, 0.0, opts.width, &mut flow, Edges::Root)?;
    let end = flow.y + flow.margin;
    engine.resolve_waiting(end);
    for b in &mut engine.geometry.blocks {
        b.rect.y -= origin;
    }
    let height = (end - origin).max(1.0 / opts.dpr);
    limits.output(opts.width, height, opts.dpr)?;
    let warnings = std::mem::take(&mut engine.warnings).into_iter().collect();
    let geometry = std::mem::take(&mut engine.geometry);
    let clipped_lines = engine.clipped;
    let mut list = DisplayList::new(opts.width, height, pal.background);
    list.items = engine.merge();
    Ok(Rendered {
        list,
        report: Report {
            width: opts.width,
            height,
            warnings,
            clipped_lines,
        },
        geometry,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Font {
    Sans,
    Mono,
    Emoji,
}

#[derive(Clone)]
struct Ctx {
    font: Font,
    size: f32,
    line_height: f32,
    weight: u16,
    italic: bool,
    color: Rgba,
    ws: WhiteSpace,
    tab: u32,
    background: Option<InlineBackground>,
    underline: bool,
    strike: bool,
    shift: f32,
    lists: Vec<ListKind>,
    syntax: Vec<&'static str>,
    block: &'static str,
}

#[derive(Clone, Copy, PartialEq)]
enum ListKind {
    Ordered,
    Unordered,
}

impl Ctx {
    fn root(pal: &Palette, scale: f32) -> Ctx {
        let size = rules::BASE_SIZE * scale;
        Ctx {
            font: Font::Sans,
            size,
            line_height: rules::BASE_LINE_HEIGHT,
            weight: 400,
            italic: false,
            color: pal.fg,
            ws: WhiteSpace::Normal,
            tab: 8,
            background: None,
            underline: false,
            strike: false,
            shift: 0.0,
            lists: Vec::new(),
            syntax: Vec::new(),
            block: "div",
        }
    }

    fn line_px(&self) -> f32 {
        floor64(self.size * self.line_height)
    }
}

#[derive(Clone, Copy)]
struct Deco {
    underline: bool,
    strike: bool,
    shift: f32,
}

#[derive(Default)]
struct Para {
    inlines: Vec<Inline>,
    deco: Vec<Deco>,
}

impl Para {
    fn is_blank(&self) -> bool {
        self.inlines.iter().all(|i| match i {
            Inline::Text { text, style } => {
                style.white_space == WhiteSpace::Normal
                    && text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
            }
            Inline::Box(_) => false,
        })
    }
}

struct Flow {
    y: f32,
    margin: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Edges {
    Root,
    Quote,
    List,
    Plain,
}

struct Spec {
    tag: &'static str,
    margin_top: f32,
    margin_bottom: f32,
    padding: [f32; 4],
    border_left: Option<(f32, Rgba)>,
    border_bottom: Option<(f32, Rgba)>,
    background: Option<(Rgba, f32)>,
    min_height: f32,
    marker: Option<usize>,
}

impl Spec {
    fn new(tag: &'static str) -> Spec {
        Spec {
            tag,
            margin_top: 0.0,
            margin_bottom: 0.0,
            padding: [0.0; 4],
            border_left: None,
            border_bottom: None,
            background: None,
            min_height: 0.0,
            marker: None,
        }
    }
}

struct Marker {
    kind: ListKind,
    depth: usize,
    number: i64,
    x: f32,
    color: Rgba,
    size: f32,
}

struct Engine<'a> {
    fonts: &'a Fonts,
    tree: &'a Tree,
    pal: &'a Palette,
    scale: f32,
    dpr: f32,
    lift: f32,
    sans: FamilyList,
    mono: FamilyList,
    emoji: FamilyList,
    items: Vec<Item>,
    under: Vec<(usize, usize, Item)>,
    batches: usize,
    warnings: BTreeSet<Warning>,
    clipped: usize,
    geometry: Geometry,
    waiting: Vec<usize>,
    markers: Vec<Marker>,
    endpoint: bool,
}

const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "details",
    "dialog",
    "dd",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
    "markdown-accessiblity-table",
];

fn floor64(v: f32) -> f32 {
    (v * 64.0).floor() / 64.0
}

impl<'a> Engine<'a> {
    fn snap(&self, y: f32) -> f32 {
        (y + self.lift + 0.5).floor() - self.lift
    }

    fn snapped(&self, r: Rect) -> Rect {
        let (x, y) = (r.x.round(), self.snap(r.y));
        Rect {
            x,
            y,
            w: (r.x + r.w).round() - x,
            h: self.snap(r.y + r.h) - y,
        }
    }

    fn is_block(&self, id: NodeId) -> bool {
        self.tree.name(id).is_some_and(|n| BLOCKS.contains(&n))
    }

    fn warn(&mut self, id: NodeId) {
        let name = self.tree.name(id).unwrap_or("#text");
        let class = self
            .tree
            .attr(id, "class")
            .and_then(|c| c.split_ascii_whitespace().next())
            .filter(|_| name == "div" || name == "section");
        let element = match class {
            Some(c) => format!("{name}.{c}"),
            None => name.to_string(),
        };
        self.warnings.insert(Warning {
            code: "unsupported-element",
            element,
        });
    }

    fn resolve(&mut self, flow: &mut Flow) -> f32 {
        let top = flow.y + flow.margin;
        flow.y = top;
        flow.margin = 0.0;
        self.resolve_waiting(top);
        top
    }

    fn resolve_waiting(&mut self, top: f32) {
        for i in self.waiting.drain(..) {
            self.geometry.blocks[i].rect.y = top;
        }
    }

    fn children(
        &mut self,
        id: NodeId,
        ctx: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        edges: Edges,
    ) -> Result<(), MarkdownError> {
        let kids: Vec<NodeId> = self.tree.children(id).to_vec();
        let elements: Vec<NodeId> = kids
            .iter()
            .copied()
            .filter(|&k| matches!(self.tree.node(k), Node::Element { .. }))
            .collect();
        let first = elements.first().copied();
        let last = elements.last().copied();
        let mut prev_li = false;
        let mut number = self
            .tree
            .attr(id, "start")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(1);
        let mut para = Para::default();
        for &k in &kids {
            if self.tree.has_class(k, "zeroclipboard-container") {
                continue;
            }
            if self.is_block(k) {
                self.paragraph(std::mem::take(&mut para), ctx, x, w, flow)?;
                let zero_top = matches!(edges, Edges::Root | Edges::Quote) && Some(k) == first;
                let zero_bottom = matches!(edges, Edges::Root | Edges::Quote) && Some(k) == last;
                let is_li = self.tree.name(k) == Some("li");
                self.block(
                    k,
                    ctx,
                    x,
                    w,
                    flow,
                    (zero_top, zero_bottom),
                    (is_li && prev_li, number),
                )?;
                if is_li {
                    number = number.saturating_add(1);
                }
                prev_li = is_li;
            } else {
                self.inline(k, ctx, &mut para);
            }
        }
        self.paragraph(para, ctx, x, w, flow)
    }

    #[allow(clippy::too_many_arguments)]
    fn block(
        &mut self,
        id: NodeId,
        parent: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        (zero_top, zero_bottom): (bool, bool),
        (after_li, number): (bool, i64),
    ) -> Result<(), MarkdownError> {
        let name = self.tree.name(id).unwrap_or("div");
        let s = self.scale;
        let mut ctx = parent.clone();
        let mut spec = Spec::new("div");
        let mut edges = Edges::Plain;
        let in_list = !parent.lists.is_empty();
        match name {
            "p" => {
                spec.tag = "p";
                spec.margin_bottom = rules::PARAGRAPH_MARGIN * s;
                if self.parent_name(id) == Some("li") {
                    spec.margin_top = rules::LIST_PARAGRAPH_MARGIN_TOP * s;
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = (name.as_bytes()[1] - b'1') as usize;
                let r = &rules::HEADINGS[level];
                spec.tag = HEADING_TAGS[level];
                spec.margin_top = rules::HEADING_MARGIN_TOP * s;
                spec.margin_bottom = r.margin_bottom * s;
                spec.padding[2] = r.padding_bottom * s;
                if r.border_bottom > 0.0 {
                    spec.border_bottom = Some((r.border_bottom * s, self.pal.heading_border));
                }
                ctx.size = r.size * s;
                ctx.line_height = r.line_height / r.size;
                ctx.weight = r.weight;
                if level == 5 {
                    ctx.color = self.pal.h6;
                }
            }
            "ul" | "ol" => {
                spec.tag = if name == "ul" { "ul" } else { "ol" };
                spec.padding[3] = rules::LIST_INDENT * s;
                if !in_list {
                    spec.margin_bottom = rules::LIST_MARGIN * s;
                }
                ctx.lists.push(if name == "ul" {
                    ListKind::Unordered
                } else {
                    ListKind::Ordered
                });
                edges = Edges::List;
            }
            "li" => {
                spec.tag = "li";
                if after_li {
                    spec.margin_top = rules::LIST_ITEM_GAP * ctx.size;
                }
            }
            "blockquote" => {
                spec.tag = "blockquote";
                spec.margin_bottom = rules::QUOTE_MARGIN * s;
                spec.padding[1] = rules::QUOTE_PADDING_X * s;
                spec.padding[3] = rules::QUOTE_PADDING_X * s;
                spec.border_left = Some((rules::QUOTE_BORDER * s, self.pal.quote_border));
                ctx.color = self.pal.muted;
                edges = Edges::Quote;
            }
            "hr" => {
                spec.tag = "hr";
                spec.margin_top = rules::HR_MARGIN * s;
                spec.margin_bottom = rules::HR_MARGIN * s;
                spec.background = Some((self.pal.hr, 0.0));
                spec.min_height = rules::HR_HEIGHT * s;
            }
            "pre" => {
                let own = !self
                    .tree
                    .parent(id)
                    .is_some_and(|p| self.tree.has_class(p, "highlight"));
                let wrapped_when_posted = own && self.endpoint;
                return self.pre(
                    id,
                    &ctx,
                    x,
                    w,
                    flow,
                    zero_bottom && !wrapped_when_posted,
                    own,
                );
            }
            "div" if self.tree.has_class(id, "highlight") => {
                spec.tag = "div";
                spec.margin_bottom = rules::HIGHLIGHT_MARGIN * s;
            }
            "div" if self.tree.has_class(id, "snippet-clipboard-content") => {
                for &k in self.tree.children(id) {
                    if self.tree.name(k) == Some("pre") {
                        return self.pre(k, &ctx, x, w, flow, false, true);
                    }
                }
                self.warn(id);
                return self.fallback(id, &ctx, x, w, flow);
            }
            _ => {
                self.warn(id);
                return self.fallback(id, &ctx, x, w, flow);
            }
        }
        if zero_top {
            spec.margin_top = 0.0;
        }
        if zero_bottom {
            spec.margin_bottom = 0.0;
        }
        let marker = (name == "li").then(|| Marker {
            kind: *parent.lists.last().unwrap_or(&ListKind::Unordered),
            depth: parent.lists.len(),
            number,
            x,
            color: ctx.color,
            size: ctx.size,
        });
        let pending = self.markers.len();
        if let Some(m) = marker {
            spec.marker = Some(pending);
            self.markers.push(m);
        }
        ctx.block = spec.tag;
        self.boxed(id, &ctx, x, w, flow, spec, edges)?;
        self.markers.truncate(pending);
        Ok(())
    }

    fn parent_name(&self, id: NodeId) -> Option<&'a str> {
        self.tree.parent(id).and_then(|p| self.tree.name(p))
    }

    fn underlay(&mut self, at: usize, items: Vec<Item>) {
        self.batches += 1;
        let batch = self.batches;
        self.under.extend(items.into_iter().map(|i| (at, batch, i)));
    }

    fn merge(self) -> Vec<Item> {
        let mut under = self.under;
        under.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let mut out = Vec::with_capacity(self.items.len() + under.len());
        let mut pending = under.into_iter().peekable();
        for (i, item) in self.items.into_iter().enumerate() {
            while let Some((_, _, u)) = pending.next_if(|(at, _, _)| *at <= i) {
                out.push(u);
            }
            out.push(item);
        }
        out.extend(pending.map(|(_, _, u)| u));
        out
    }

    fn open_box(&mut self, tag: &'static str, x: f32, w: f32, y: f32) -> usize {
        self.geometry.blocks.push(BlockBox {
            tag,
            rect: Rect { x, y, w, h: 0.0 },
        });
        self.geometry.blocks.len() - 1
    }

    #[allow(clippy::too_many_arguments)]
    fn boxed(
        &mut self,
        id: NodeId,
        ctx: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        spec: Spec,
        edges: Edges,
    ) -> Result<(), MarkdownError> {
        flow.margin = flow.margin.max(spec.margin_top);
        let index = self.open_box(spec.tag, x, w, f32::NAN);
        let paint_at = self.items.len();
        let [pt, pr, pb, pl] = spec.padding;
        let bl = spec.border_left.map_or(0.0, |b| b.0);
        let bb = spec.border_bottom.map_or(0.0, |b| b.0);
        let top_edge = pt > 0.0 || spec.min_height > 0.0;
        let top = if top_edge {
            let t = self.resolve(flow);
            self.geometry.blocks[index].rect.y = t;
            flow.y += pt;
            Some(t)
        } else {
            self.waiting.push(index);
            None
        };
        if spec.min_height > 0.0 {
            flow.y += spec.min_height;
        } else {
            self.children(id, ctx, x + bl + pl, w - bl - pl - pr, flow, edges)?;
        }
        if spec.marker.is_some_and(|i| self.markers.len() > i) {
            self.strut(index, ctx, w - bl - pl - pr, flow)?;
        }
        let top = top.unwrap_or_else(|| self.geometry.blocks[index].rect.y);
        let bottom_edge = pb > 0.0 || bb > 0.0;
        let (top, bottom) = if bottom_edge || top.is_nan() {
            let t = if top.is_nan() {
                self.resolve(flow)
            } else {
                flow.y += flow.margin;
                flow.margin = 0.0;
                top
            };
            flow.y += pb + bb;
            (t, flow.y)
        } else {
            (top, flow.y)
        };
        flow.margin = flow.margin.max(spec.margin_bottom);
        self.waiting.retain(|&i| i != index);
        self.geometry.blocks[index].rect.y = top;
        self.geometry.blocks[index].rect.h = bottom - top;
        let rect = self.snapped(Rect {
            x,
            y: top,
            w,
            h: bottom - top,
        });
        let mut under = Vec::new();
        if let Some((color, radius)) = spec.background {
            under.push(Item::Fill {
                shape: Shape {
                    rect,
                    radii: Radii::all(radius),
                },
                color,
            });
        }
        if let Some((width, color)) = spec.border_left {
            under.push(Item::Fill {
                shape: Shape {
                    rect: Rect { w: width, ..rect },
                    radii: Radii::default(),
                },
                color,
            });
        }
        if let Some((width, color)) = spec.border_bottom {
            under.push(Item::Fill {
                shape: Shape {
                    rect: Rect {
                        y: rect.y + rect.h - width,
                        h: width,
                        ..rect
                    },
                    radii: Radii::default(),
                },
                color,
            });
        }
        self.underlay(paint_at, under);
        Ok(())
    }

    fn fallback(
        &mut self,
        id: NodeId,
        ctx: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
    ) -> Result<(), MarkdownError> {
        self.note_unsupported(id);
        let text = self.tree.text_content(id);
        let mut para = Para::default();
        self.text(&text, ctx, &mut para);
        self.paragraph(para, ctx, x, w, flow)?;
        flow.margin = flow.margin.max(rules::PARAGRAPH_MARGIN * self.scale);
        Ok(())
    }

    fn note_unsupported(&mut self, id: NodeId) {
        let mut stack: Vec<NodeId> = self.tree.children(id).to_vec();
        while let Some(k) = stack.pop() {
            if let Some(name) = self.tree.name(k) {
                if !SUPPORTED_INLINE.contains(&name) && !SUPPORTED_BLOCK.contains(&name) {
                    self.warn(k);
                }
                stack.extend(self.tree.children(k));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pre(
        &mut self,
        id: NodeId,
        parent: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        zero_bottom: bool,
        own_margin: bool,
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        let mut ctx = parent.clone();
        ctx.font = Font::Mono;
        ctx.size = rules::PRE_SIZE * parent.size;
        ctx.line_height = rules::PRE_LINE_HEIGHT;
        ctx.ws = WhiteSpace::Pre;
        ctx.tab = rules::PRE_TAB;
        ctx.color = self.pal.fg;
        ctx.syntax.clear();
        let margin_bottom = if own_margin && !zero_bottom {
            rules::PARAGRAPH_MARGIN * s
        } else {
            0.0
        };
        let top = self.resolve(flow);
        let index = self.open_box("pre", x, w, top);
        let paint_at = self.items.len();
        let pad = rules::PRE_PADDING * s;
        ctx.block = "pre";
        let mut para = Para::default();
        for &k in self.tree.children(id) {
            self.inline_pre(k, &ctx, &mut para);
        }
        if let Some(Inline::Text { text, .. }) = para.inlines.last_mut() {
            if text.ends_with('\n') {
                text.pop();
            }
        }
        let laid = self.lay(&para, &ctx, (w - 2.0 * pad).max(0.0), OverflowWrap::Normal)?;
        let text_height = laid.height;
        let height = (text_height + 2.0 * pad).max(rules::PRE_MIN_HEIGHT * s);
        let rect = Rect {
            x,
            y: top,
            w,
            h: height,
        };
        let limit = rect.x + rect.w;
        self.clipped += laid
            .lines
            .iter()
            .filter(|l| l.segments.iter().any(|g| x + pad + g.x1 > limit + 0.01))
            .count();
        self.marker_at(&laid, top + pad, &ctx);
        self.items.push(Item::ClipText { rect: Some(rect) });
        self.paint(&laid, &para, x + pad, top + pad);
        self.items.push(Item::ClipText { rect: None });
        self.record_lines("pre", &laid, x + pad);
        self.underlay(
            paint_at,
            vec![Item::Fill {
                shape: Shape {
                    rect: self.snapped(rect),
                    radii: Radii::all(rules::PRE_RADIUS * s),
                },
                color: self.pal.pre_background,
            }],
        );
        self.geometry.blocks[index].rect.h = height;
        flow.y = top + height;
        flow.margin = margin_bottom;
        Ok(())
    }

    fn inline_pre(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) {
        match self.tree.node(id) {
            Node::Text(t) => {
                let t = t.clone();
                self.text(&t, ctx, para);
            }
            Node::Element { .. } => {
                if !matches!(self.tree.name(id), Some("span" | "code")) {
                    self.warn(id);
                }
                let mut c = ctx.clone();
                if let Some(class) = self.tree.attr(id, "class") {
                    for cl in class.split_ascii_whitespace() {
                        if cl.starts_with("pl-") {
                            c.syntax.push(self.syntax_name(cl));
                        }
                    }
                }
                self.apply_syntax(&mut c);
                for &k in self.tree.children(id) {
                    self.inline_pre(k, &c, para);
                }
            }
            _ => {}
        }
    }

    fn syntax_name(&self, class: &str) -> &'static str {
        match class {
            "pl-s1" => "pl-s1",
            "pl-pse" => "pl-pse",
            _ => self
                .pal
                .syntax
                .iter()
                .find(|s| s.class == class)
                .map_or("pl-other", |s| s.class),
        }
    }

    fn apply_syntax(&self, c: &mut Ctx) {
        let Some(&last) = c.syntax.last() else {
            return;
        };
        let outer = &c.syntax[..c.syntax.len() - 1];
        let inside_string = outer.contains(&"pl-s");
        let inside_escape = outer
            .iter()
            .position(|&s| s == "pl-s")
            .is_some_and(|i| outer[i..].contains(&"pl-pse"));
        let inside_regexp = outer.contains(&"pl-sr");
        let class = match last {
            "pl-v" if inside_string => "pl-c1",
            "pl-s1" if inside_escape => "pl-s",
            "pl-s1" if inside_string => "pl-smi",
            "pl-cce" if inside_regexp => "pl-sr",
            other => other,
        };
        if let Some(rule) = self.pal.syntax.iter().find(|s| s.class == class) {
            c.color = rule.color;
            if rule.weight != 400 {
                c.weight = rule.weight;
            }
            if rule.italic {
                c.italic = true;
            }
            c.background = rule.background.map(|color| InlineBackground {
                padding_x: 0.0,
                padding_y: 0.0,
                radius: 0.0,
                color,
            });
        }
        if last == "pl-cce" && inside_regexp {
            c.weight = 700;
        }
    }

    fn text(&mut self, t: &str, ctx: &Ctx, para: &mut Para) {
        para.inlines.push(Inline::Text {
            text: t.to_string(),
            style: self.style(ctx),
        });
        para.deco.push(Deco {
            underline: ctx.underline,
            strike: ctx.strike,
            shift: ctx.shift,
        });
    }

    fn style(&self, ctx: &Ctx) -> TextStyle {
        TextStyle {
            family: match ctx.font {
                Font::Sans => self.sans.clone(),
                Font::Mono => self.mono.clone(),
                Font::Emoji => self.emoji.clone(),
            },
            size: ctx.size,
            line_height: ctx.line_px(),
            weight: ctx.weight,
            italic: ctx.italic,
            color: ctx.color,
            white_space: ctx.ws,
            tab_size: ctx.tab,
            background: ctx.background,
        }
    }

    fn inline(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) {
        let name = match self.tree.node(id) {
            Node::Text(t) => {
                let t = t.clone();
                self.text(&t, ctx, para);
                return;
            }
            Node::Element { name, .. } => name.as_str(),
            _ => return,
        };
        let mut c = ctx.clone();
        match name {
            "strong" | "b" => c.weight = rules::STRONG_WEIGHT,
            "em" | "i" => c.italic = true,
            "del" | "s" | "strike" => c.strike = true,
            "code" | "tt" => {
                let (size, padding_x, padding_y) = if HEADING_TAGS.contains(&ctx.block) {
                    (
                        rules::HEADING_CODE_SIZE,
                        rules::HEADING_CODE_PADDING_X,
                        rules::HEADING_CODE_PADDING_Y,
                    )
                } else {
                    (
                        rules::CODE_SIZE,
                        rules::CODE_PADDING_X,
                        rules::CODE_PADDING_Y,
                    )
                };
                c.font = Font::Mono;
                c.size = ctx.size * size;
                c.ws = WhiteSpace::BreakSpaces;
                c.tab = rules::CODE_TAB;
                c.background = Some(InlineBackground {
                    padding_x: c.size * padding_x,
                    padding_y: c.size * padding_y,
                    radius: rules::CODE_RADIUS * self.scale,
                    color: self.pal.code_background,
                });
                let mut stack = self.tree.children(id).to_vec();
                while let Some(k) = stack.pop() {
                    if self.tree.name(k).is_some_and(|n| n != "span") {
                        self.warn(k);
                    }
                    stack.extend(self.tree.children(k));
                }
                let t = self.tree.text_content(id);
                self.text(&t, &c, para);
                return;
            }
            "a" => {
                c.underline = true;
                c.color = self.pal.accent;
                if self.tree.has_class(id, "user-mention") {
                    c.color = ctx.color;
                    c.weight = rules::MENTION_WEIGHT;
                }
            }
            "g-emoji" => {
                c.font = Font::Emoji;
                c.size = ctx.size * rules::EMOJI_SIZE;
                c.line_height = 1.0;
                c.shift = ctx.shift - rules::EMOJI_VERTICAL_ALIGN * c.size;
            }
            "br" => {
                let mut b = ctx.clone();
                b.ws = WhiteSpace::Pre;
                b.background = None;
                self.text("\n", &b, para);
                return;
            }
            "span" => {}
            _ => {
                self.warn(id);
                if self.tree.children(id).is_empty() {
                    return;
                }
                let t = self.tree.text_content(id);
                self.note_unsupported(id);
                self.text(&t, &c, para);
                return;
            }
        }
        for &k in self.tree.children(id) {
            if self.is_block(k) {
                self.warn(k);
                self.note_unsupported(k);
                let t = self.tree.text_content(k);
                self.text(&t, &c, para);
            } else {
                self.inline(k, &c, para);
            }
        }
    }

    fn lay(
        &self,
        para: &Para,
        ctx: &Ctx,
        width: f32,
        wrap: OverflowWrap,
    ) -> Result<TextLayout, MarkdownError> {
        let strut = self.style(&Ctx {
            background: None,
            ..ctx.clone()
        });
        let p = Paragraph {
            width,
            strut,
            overflow_wrap: wrap,
            direction: Direction::Ltr,
            dpr: self.dpr,
            advances: Advances::FreeType,
        };
        Ok(layout(self.fonts, &p, &para.inlines)?)
    }

    fn paragraph(
        &mut self,
        para: Para,
        ctx: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
    ) -> Result<(), MarkdownError> {
        if para.inlines.is_empty() || para.is_blank() {
            return Ok(());
        }
        let laid = self.lay(&para, ctx, w, OverflowWrap::Anywhere)?;
        if laid.lines.is_empty() {
            return Ok(());
        }
        let top = self.resolve(flow);
        self.marker_at(&laid, top, ctx);
        self.paint(&laid, &para, x, top);
        self.record_lines(ctx.block, &laid, x);
        flow.y = top + laid.height;
        Ok(())
    }

    fn record_lines(&mut self, tag: &'static str, laid: &TextLayout, x: f32) {
        self.geometry.texts.push(TextLines {
            tag,
            lines: laid
                .lines
                .iter()
                .filter(|l| !laid.line_text(l).trim_end_matches(['\n', '\r']).is_empty())
                .map(|l| {
                    let a = l
                        .segments
                        .iter()
                        .map(|s| s.x0)
                        .fold(f32::INFINITY, f32::min);
                    LineBox {
                        text: laid.line_text(l).to_string(),
                        x: if a.is_finite() { x + a } else { x },
                        width: l.ink_width,
                    }
                })
                .collect(),
        });
    }

    fn paint(&mut self, laid: &TextLayout, para: &Para, x: f32, y: f32) {
        let mut list = DisplayList::new(0.0, 0.0, Rgba::TRANSPARENT);
        laid.paint_snapped(
            &mut list,
            x,
            y,
            |i| para.deco.get(i).map_or(0.0, |d| d.shift),
            |v| self.snap(v),
        );
        for item in list.items {
            let item = match item {
                Item::TextBackground {
                    x0,
                    x1,
                    baseline,
                    ascent,
                    descent,
                    padding_y,
                    radius,
                    color,
                } => {
                    let pad = floor64(padding_y);
                    let top = baseline - ascent - pad;
                    Item::Fill {
                        shape: Shape {
                            rect: self.snapped(Rect {
                                x: x0,
                                y: top,
                                w: x1 - x0,
                                h: baseline + descent + pad - top,
                            }),
                            radii: Radii::all(radius),
                        },
                        color,
                    }
                }
                other => other,
            };
            self.items.push(item);
        }
        for line in &laid.lines {
            let baseline = y + line.baseline;
            for seg in &line.segments {
                let Some(d) = para.deco.get(seg.inline) else {
                    continue;
                };
                if !(d.underline || d.strike) {
                    continue;
                }
                let Inline::Text { style, .. } = &para.inlines[seg.inline] else {
                    continue;
                };
                let face = self.fonts.face(seg.face);
                let Some(face) = face else { continue };
                let size = style.size;
                let thickness = size / 10.0;
                let height = thickness.floor().max(1.0);
                let ascent = face.rounded_metrics(size, self.dpr > 1.0).0;
                let origin = self.snap(baseline + seg.parent) - seg.parent;
                let text_top = origin - ascent;
                let underline = ascent + (rules::UNDERLINE_OFFSET * self.scale).round();
                let mut line = |offset: f32| {
                    let top = self.snap(text_top + offset);
                    self.items.push(Item::Fill {
                        shape: Shape {
                            rect: Rect {
                                x: x + seg.x0,
                                y: top,
                                w: seg.x1 - seg.x0,
                                h: height,
                            },
                            radii: Radii::default(),
                        },
                        color: style.color,
                    });
                };
                if d.underline {
                    line(underline);
                }
                if d.strike {
                    line(2.0 * ascent / 3.0 - thickness / 2.0);
                }
            }
        }
    }

    fn strut(
        &mut self,
        index: usize,
        ctx: &Ctx,
        w: f32,
        flow: &mut Flow,
    ) -> Result<(), MarkdownError> {
        let mut c = ctx.clone();
        c.ws = WhiteSpace::Pre;
        c.background = None;
        let para = Para {
            inlines: vec![Inline::Text {
                text: " ".to_string(),
                style: self.style(&c),
            }],
            deco: vec![Deco {
                underline: false,
                strike: false,
                shift: 0.0,
            }],
        };
        let laid = self.lay(&para, &c, w, OverflowWrap::Anywhere)?;
        let resolved = self.geometry.blocks[index].rect.y;
        let top = if resolved.is_nan() {
            self.resolve(flow)
        } else {
            resolved
        };
        self.marker_at(&laid, top, &c);
        flow.y = flow.y.max(top + laid.height);
        Ok(())
    }

    fn marker_at(&mut self, laid: &TextLayout, top: f32, ctx: &Ctx) {
        let Some(line) = laid.lines.first() else {
            return;
        };
        let baseline = top + line.baseline;
        let snapped = self.snap(top + line.top) + line.baseline - line.top;
        for m in std::mem::take(&mut self.markers) {
            self.draw_marker(m, baseline, snapped, ctx);
        }
    }

    fn draw_marker(&mut self, m: Marker, baseline: f32, snapped: f32, ctx: &Ctx) {
        let content_x = m.x;
        match m.kind {
            ListKind::Unordered => {
                let face = self.fonts.face(self.fonts_primary(Font::Sans, ctx));
                let Some(face) = face else { return };
                let ascent = face.rounded_metrics(m.size, self.dpr > 1.0).0 as i32;
                let offset = ascent * 2 / 3;
                let bullet = ((offset + 1) / 2) as f32;
                let rect = self.snapped(Rect {
                    x: content_x - (offset + 7) as f32,
                    y: snapped - ascent as f32 + (3 * (ascent - offset) / 2) as f32,
                    w: bullet,
                    h: bullet,
                });
                let item = match m.depth {
                    0 | 1 => Item::Fill {
                        shape: Shape {
                            rect,
                            radii: Radii::all(rect.w / 2.0),
                        },
                        color: m.color,
                    },
                    2 => Item::Border {
                        shape: Shape {
                            rect: Rect {
                                x: rect.x - 0.5,
                                y: rect.y - 0.5,
                                w: rect.w + 1.0,
                                h: rect.h + 1.0,
                            },
                            radii: Radii::all((rect.w + 1.0) / 2.0),
                        },
                        width: 1.0,
                        color: m.color,
                    },
                    _ => Item::Fill {
                        shape: Shape {
                            rect,
                            radii: Radii::default(),
                        },
                        color: m.color,
                    },
                };
                self.items.push(item);
            }
            ListKind::Ordered => {
                let label = match m.depth {
                    0 | 1 => format!("{}. ", m.number),
                    2 => format!("{}. ", roman(m.number)),
                    _ => format!("{}. ", alpha(m.number)),
                };
                let mut c = ctx.clone();
                c.size = m.size;
                c.color = m.color;
                c.weight = 400;
                c.italic = false;
                c.font = Font::Sans;
                c.ws = WhiteSpace::Pre;
                c.background = None;
                let para = Para {
                    inlines: vec![Inline::Text {
                        text: label,
                        style: self.style(&c),
                    }],
                    deco: vec![Deco {
                        underline: false,
                        strike: false,
                        shift: 0.0,
                    }],
                };
                if let Ok(text) = self.lay(&para, &c, 10_000.0, OverflowWrap::Normal) {
                    if let Some(l) = text.lines.first() {
                        let width = l.advance;
                        let lx = content_x - width;
                        let ly = baseline - l.baseline;
                        self.paint(&text, &para, lx, ly);
                    }
                }
            }
        }
    }

    fn fonts_primary(&self, font: Font, ctx: &Ctx) -> u16 {
        let style = self.style(&Ctx {
            font,
            ..ctx.clone()
        });
        self.fonts.primary(&style.family, 400, false)
    }
}

const HEADING_TAGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];
const SUPPORTED_INLINE: &[&str] = &[
    "strong", "b", "em", "i", "del", "s", "strike", "code", "tt", "a", "g-emoji", "br", "span",
];
const SUPPORTED_BLOCK: &[&str] = &[
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "li",
    "blockquote",
    "hr",
    "pre",
];

fn roman(n: i64) -> String {
    if !(1..4000).contains(&n) {
        return n.to_string();
    }
    let table = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut n = n;
    let mut out = String::new();
    for (v, s) in table {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    out
}

fn alpha(n: i64) -> String {
    if n < 1 {
        return n.to_string();
    }
    let mut n = n;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}
