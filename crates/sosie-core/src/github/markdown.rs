use super::checkbox;
use super::code::{self, CodeRow, RowKind, Suggestion};
use super::grid::{self, Edge, Grid, Span, Spot};
use super::html::{self, Node, NodeId, Tree};
use super::markup::{self, Expect, Length, Marks, Root};
use super::media::{self, Fetched, Media, Size};
use super::octicon;
use super::rules::{self, Alert, DiffPalette, Palette};
use super::skip_ink;
use super::time::{relative_label, Instant};
use super::warning::WarningCode;
use crate::chart::Theme;
use crate::color::Rgba;
use crate::display::{Corner, DisplayList, Item, Radii, Rect, Shape};
use crate::fonts::{FamilyList, Fonts};
use crate::limits::{LimitError, Limits, MAX_ATOM_PX};
use crate::paint::{
    css_color, decode_image, inked_baselines, is_svg, media_info, mip_size, Bitmap, ImageError,
    Intrinsic, MediaInfo, Place, Svg, SVG_BYTE_WORK,
};
use crate::text::{
    layout_with_text_nodes, line_ascent, Advances, BoxAlign, BoxLabel, Direction, Inline,
    InlineBackground, InlineBox, LayoutError, Offset, OverflowWrap, Paragraph, PlacedBox, Segment,
    TextLayout, TextStyle, WhiteSpace, WordBreak,
};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Posted,
    MarkdownEndpoint,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Issue,
    PullRequest,
    PullRequestDescription,
    File,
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
    pub surface: Surface,
    pub media: Media,
    pub linked: bool,
    pub now: Option<Instant>,
}

impl Options {
    pub(super) fn canvas(
        &self,
        fonts: &Fonts,
        width: f32,
        height: f32,
    ) -> Result<Option<(u32, u32)>, LimitError> {
        if fonts.is_preflight() {
            self.limits.dpr(self.dpr)?;
            return Ok(None);
        }
        let (w, h, _) = self.limits.output(width, height, self.dpr)?;
        Ok(Some((w, h)))
    }

    pub fn new(width: f32, theme: Theme) -> Options {
        Options {
            width,
            dpr: 2.0,
            font_scale: 1.0,
            page_y: 0.0,
            theme,
            limits: Limits::default(),
            origin: Origin::Posted,
            surface: Surface::Issue,
            media: Media::default(),
            linked: false,
            now: None,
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
    pub code: WarningCode,
    pub element: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dispatch {
    Drawn,
    Consumed { parent: String },
    Fallback(WarningCode),
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub element: String,
    pub dispatch: Dispatch,
    pub losses: Vec<WarningCode>,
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

pub(crate) fn line_boxes(laid: &TextLayout, x: f32) -> Vec<LineBox> {
    laid.lines
        .iter()
        .map(|l| {
            let (generated, authored): (Vec<&Segment>, Vec<&Segment>) = l
                .segments
                .iter()
                .partition(|s| laid.generated.binary_search(&s.inline).is_ok());
            let labeled = |b: &PlacedBox| laid.labels.iter().find(|k| k.inline == b.inline);
            let start = l.range.start;
            let mut text = String::new();
            for (i, c) in laid.line_text(l).char_indices() {
                let i = start + i;
                if let Some(b) = l.boxes.iter().find(|b| b.at == i) {
                    text.extend(labeled(b).map(|k| k.text.as_str()));
                } else if !generated.iter().any(|s| (s.start..s.end).contains(&i)) {
                    text.push(c);
                }
            }
            let framed = |inset: f32| {
                let boxes = l.boxes.iter();
                boxes.filter_map(move |b| {
                    let inset = inset * labeled(b)?.inset;
                    Some((b.x + inset, b.x + b.width - inset))
                })
            };
            let extent = |segments: &[&Segment], inset: f32| {
                let segments = segments.iter().map(|s| (s.x0, s.x1));
                segments
                    .chain(framed(inset))
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), (x0, x1)| {
                        (a.min(x0), b.max(x1))
                    })
            };
            let (left, right) = extent(&authored, 1.0);
            let (outer_left, outer_right) = extent(&generated, 0.0);
            let hidden = (left - outer_left).max(0.0) + (outer_right - right).max(0.0);
            LineBox {
                text,
                x: if left.is_finite() { x + left } else { x },
                width: l.ink_width - if left.is_finite() { hidden } else { 0.0 },
            }
        })
        .filter(|l| !l.text.trim_end_matches(['\n', '\r']).is_empty())
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLines {
    pub tag: &'static str,
    pub lines: Vec<LineBox>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Checkbox {
    pub rect: Rect,
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Geometry {
    pub blocks: Vec<BlockBox>,
    pub texts: Vec<TextLines>,
    pub checkboxes: Vec<Checkbox>,
    pub images: Vec<Rect>,
    pub copy_buttons: Vec<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub list: DisplayList,
    pub report: Report,
    pub geometry: Geometry,
    pub outcomes: Vec<Outcome>,
    pub media: MediaSpent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaSpent {
    pub retained: u64,
    pub decoded: u64,
    pub work: u64,
}

impl MediaSpent {
    fn decoding(&self, vector: bool) -> u64 {
        if vector {
            self.work
        } else {
            self.decoded
        }
    }

    fn decoding_mut(&mut self, vector: bool) -> &mut u64 {
        if vector {
            &mut self.work
        } else {
            &mut self.decoded
        }
    }
}

pub fn render_markdown(
    fonts: &Fonts,
    body_html: &str,
    opts: &Options,
) -> Result<Rendered, MarkdownError> {
    render_markdown_with(fonts, body_html, opts, &[])
}

pub fn render_markdown_with(
    fonts: &Fonts,
    body_html: &str,
    opts: &Options,
    suggestions: &[Suggestion],
) -> Result<Rendered, MarkdownError> {
    let limits = &opts.limits;
    limits.html(body_html)?;
    for row in suggestions.iter().flat_map(|s| &s.rows) {
        limits.html(&row.html)?;
    }
    limits.surface(opts.width, opts.font_scale)?;
    limits.page_y(opts.page_y)?;
    opts.canvas(fonts, opts.width, 1.0)?;
    let tree = html::parse(body_html, limits.max_nesting)?;
    let (pal, diff) = match opts.theme {
        Theme::Light => (&rules::LIGHT, &rules::DIFF_LIGHT),
        Theme::Dark => (&rules::DARK, &rules::DIFF_DARK),
    };
    let lift = (opts.page_y * opts.dpr).round() / opts.dpr;
    let marks = Marks::new(&tree);
    let mut engine = Engine {
        around_block: around_block(&tree, &marks),
        diff,
        suggestions,
        next_suggestion: 0,
        max_depth: limits.max_nesting,
        fonts,
        tree: &tree,
        marks,
        pal,
        width: opts.width,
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
        covered: 0,
        table_clip_right: None,
        geometry: Geometry::default(),
        waiting: Vec::new(),
        markers: Vec::new(),
        endpoint: opts.origin == Origin::MarkdownEndpoint,
        outcomes: vec![None; tree.node_count()],
        theme: opts.theme,
        surface: opts.surface,
        now: opts.now,
        task_handles: opts.surface == Surface::PullRequestDescription
            && tree
                .elements()
                .filter(|&id| tree.has_class(id, "task-list-item-checkbox"))
                .nth(1)
                .is_some(),
        media: &opts.media,
        limits,
        spent: MediaSpent::default(),
        headers: HashMap::new(),
        drawn: HashMap::new(),
        uses: media::uses(&tree),
        reservations: Reservations::default(),
        hidden: false,
        grid_slots: grid::MAX_SLOTS,
    };
    for row in suggestions.iter().flat_map(|s| &s.rows) {
        let found = markup::check(&row.html, Root::Row, limits.max_nesting)?;
        engine.warnings.extend(found);
    }
    let root = Ctx::root(pal, engine.em(rules::BASE_SIZE), engine.root_em());
    let origin = opts.page_y - lift;
    let mut flow = Flow::new(origin);
    engine.children(Tree::ROOT, &root, 0.0, opts.width, &mut flow, Edges::Root)?;
    let end = (flow.y + flow.margin).max(flow.float_bottom);
    engine.resolve_waiting(end);
    let outcomes = engine.settle();
    for b in &mut engine.geometry.blocks {
        b.rect.y -= origin;
    }
    for c in &mut engine.geometry.checkboxes {
        c.rect.y -= origin;
    }
    let geometry = &mut engine.geometry;
    for r in geometry.images.iter_mut().chain(&mut geometry.copy_buttons) {
        r.y -= origin;
    }
    let height = (end - origin).max(1.0 / opts.dpr);
    let canvas = opts.canvas(fonts, opts.width, height)?;
    if engine.covered > 0 {
        engine.warn_clipped("clipboard-copy");
    }
    let mut warnings = std::mem::take(&mut engine.warnings).into_iter().collect();
    engine.geometry.blocks.retain(|b| b.tag != ALERT_TAG);
    let geometry = std::mem::take(&mut engine.geometry);
    let clipped_lines = engine.clipped;
    let media = engine.spent;
    let mut list = DisplayList::new(opts.width, height, pal.background);
    list.items = engine.merge();
    report_notdef(&mut warnings, &list.items, fonts, opts.dpr, canvas);
    Ok(Rendered {
        list,
        report: Report {
            width: opts.width,
            height,
            warnings,
            clipped_lines,
        },
        geometry,
        outcomes,
        media,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Font {
    Sans,
    Mono,
    Emoji,
}

#[derive(Clone, Copy)]
enum LineHeight {
    Factor(f32),
    Px(f32),
}

#[derive(Clone)]
struct Ctx {
    font: Font,
    size: f32,
    em: f32,
    line_height: LineHeight,
    weight: u16,
    italic: bool,
    color: Rgba,
    ws: WhiteSpace,
    tab: u32,
    background: Option<InlineBackground>,
    decorations: Decorations,
    offset: Offset,
    lists: Vec<ListKind>,
    in_task_label: bool,
    in_heading: bool,
    syntax: Vec<&'static str>,
    block: &'static str,
    avail: f32,
    align: Align,
    cell: Option<CellPass>,
}

#[derive(Clone, Copy, PartialEq)]
enum ListKind {
    Ordered,
    Unordered,
}

impl Ctx {
    fn root(pal: &Palette, size: f32, em: f32) -> Ctx {
        Ctx {
            font: Font::Sans,
            size,
            em,
            line_height: LineHeight::Factor(rules::BASE_LINE_HEIGHT),
            weight: 400,
            italic: false,
            color: pal.fg,
            ws: WhiteSpace::Normal,
            tab: 8,
            background: None,
            decorations: Decorations::default(),
            offset: Offset::default(),
            lists: Vec::new(),
            in_task_label: false,
            in_heading: false,
            syntax: Vec::new(),
            block: "div",
            avail: f32::INFINITY,
            align: Align::Left,
            cell: None,
        }
    }

    fn line_px(&self) -> f32 {
        match self.line_height {
            LineHeight::Factor(f) => floor64(round64(self.size) * f),
            LineHeight::Px(px) => px,
        }
    }
}

#[derive(Clone, Copy)]
struct Line {
    color: Rgba,
    size: f32,
    ascent: f32,
}

#[derive(Clone, Copy, Default)]
struct Decorations {
    underline: Option<Underline>,
    underline_size: f32,
    underline_relative: f32,
    inserted: Option<Underline>,
    inserted_size: f32,
    inserted_relative: f32,
    strike: Option<Line>,
    code_strike: Option<Line>,
    dotted_border: Option<Rgba>,
}

impl Decorations {
    fn resize(&mut self, line: Line, relative: f32) {
        self.underline_size = line.size;
        self.underline_relative = relative;
        self.inserted_size = line.size;
        self.inserted_relative = relative;
        for own in [&mut self.strike, &mut self.code_strike] {
            *own = own.map(|own| Line {
                color: own.color,
                ..line
            });
        }
    }
}

#[derive(Clone, Copy)]
struct Deco {
    decorations: Decorations,
    offset: Offset,
}

const BROKEN_IMAGE_ICON: f32 = 16.0;

#[derive(Clone, Copy)]
enum Source {
    Raster(NodeId, Size),
    Vector(NodeId),
}

struct Picture {
    at: usize,
    bitmap: Arc<Bitmap>,
    source: Option<Source>,
    frame: Frame,
    cell: Option<CellPicture>,
}

enum Ornament {
    Icon(Vec<&'static str>, Rgba),
    Dot(Rgba),
    Pill(Box<Pill>),
    Caret(Rgba),
}

struct CellPicture {
    id: NodeId,
    natural: Intrinsic,
    em: f32,
    fill: bool,
}

#[derive(Clone, Copy, Default)]
struct Frame {
    radius: f32,
    background: Option<Rgba>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Drawn,
    Broken,
    Absent,
}

#[derive(Default)]
struct Para {
    inlines: Vec<Inline>,
    pending_text: Option<usize>,
    text_before_empty_code: Vec<usize>,
    deco: Vec<Deco>,
    checks: Vec<(usize, bool)>,
    images: Vec<Picture>,
    ornaments: Vec<(usize, Ornament)>,
    keys: Vec<Key>,
    generated: Vec<usize>,
}

struct Pill {
    para: Para,
    laid: TextLayout,
    frame: Rect,
    radius: f32,
    look: PillLook,
}

struct PillLook {
    text: Rgba,
    fill: Rgba,
    border: Rgba,
}

struct Key {
    at: usize,
    framed: bool,
    para: Para,
    ctx: Ctx,
    natural: (TextLayout, f32),
    least: f32,
}

impl Para {
    fn is_blank(&self) -> bool {
        self.inlines.iter().all(|i| match i {
            Inline::Text { text, style } => {
                style.white_space.collapses()
                    && text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
            }
            Inline::Box(_) => false,
        })
    }

    fn ends_in_a_word(&self) -> bool {
        let word = self.inlines.iter().rev().find_map(|i| match i {
            Inline::Text { text, .. } => text.chars().next_back().map(|c| !c.is_ascii_whitespace()),
            Inline::Box(_) => Some(true),
        });
        word.unwrap_or(false)
    }
}

#[derive(Clone, Copy)]
enum CellPass {
    Headers,
    Validate { table_width: f32 },
    Measure { column: f32 },
    Paint { column: f32 },
}

struct Flow {
    y: f32,
    margin: f32,
    float_bottom: f32,
}

impl Flow {
    fn new(y: f32) -> Self {
        Self {
            y,
            margin: 0.0,
            float_bottom: y,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Edges {
    Root,
    Top,
    Quote,
    List,
    Wrapper,
    Bullet,
    Plain,
}

struct Spec {
    tag: &'static str,
    margin_top: f32,
    margin_bottom: f32,
    padding: [f32; 4],
    border_top: Option<(f32, Rgba)>,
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
            border_top: None,
            border_left: None,
            border_bottom: None,
            background: None,
            min_height: 0.0,
            marker: None,
        }
    }
}

struct Marker {
    item: usize,
    ascent: f32,
    kind: ListKind,
    depth: usize,
    number: i64,
    x: f32,
    color: Rgba,
    size: f32,
    weight: u16,
    italic: bool,
}

struct Engine<'a> {
    diff: &'a DiffPalette,
    suggestions: &'a [Suggestion],
    next_suggestion: usize,
    max_depth: usize,
    fonts: &'a Fonts,
    tree: &'a Tree,
    marks: Marks<'a>,
    pal: &'a Palette,
    width: f32,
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
    covered: usize,
    table_clip_right: Option<f32>,
    geometry: Geometry,
    waiting: Vec<usize>,
    markers: Vec<Marker>,
    endpoint: bool,
    outcomes: Vec<Option<Dispatch>>,
    theme: Theme,
    surface: Surface,
    now: Option<Instant>,
    task_handles: bool,
    media: &'a Media,
    limits: &'a Limits,
    spent: MediaSpent,
    headers: HashMap<&'a str, Result<Natural, Failed>>,
    drawn: HashMap<(&'a str, Size), Option<Arc<Bitmap>>>,
    uses: HashMap<String, usize>,
    around_block: HashSet<NodeId>,
    reservations: Reservations<'a>,
    hidden: bool,
    grid_slots: usize,
}

struct Piece {
    id: NodeId,
    style: Option<Rc<Ctx>>,
    prev: Option<NodeId>,
}

#[derive(Default)]
struct Reservations<'a> {
    pictures: HashSet<(&'a str, Size)>,
    bytes: MediaSpent,
}

struct Resolution {
    level: Size,
    kept: Size,
    cost: u64,
    vector: bool,
}

impl Resolution {
    fn retained(&self) -> u64 {
        area(self.kept) * 4
    }
}

fn area((width, height): Size) -> u64 {
    u64::from(width) * u64::from(height)
}

#[derive(Clone, Copy)]
enum Natural {
    Raster(MediaInfo),
    Vector(Intrinsic),
}

impl Natural {
    fn intrinsic(self) -> Intrinsic {
        match self {
            Natural::Raster(MediaInfo {
                natural: (w, h), ..
            }) => Intrinsic {
                width: Some(w as f32),
                height: Some(h as f32),
                ratio: Some((f64::from(w), f64::from(h))),
            },
            Natural::Vector(v) => v,
        }
    }
}

#[derive(Clone, Copy)]
enum Failed {
    Broken,
    Absent,
}

impl From<ImageError> for Failed {
    fn from(e: ImageError) -> Failed {
        match e {
            ImageError::Limit(_) => Failed::Absent,
            ImageError::Unsupported | ImageError::Corrupt(_) => Failed::Broken,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Base {
    Plain,
    Mixed,
    Ordered,
}

struct Level {
    row: f32,
    right: f32,
    depth: usize,
    nested: Option<(ListKind, i64)>,
}

pub(crate) struct SyntaxLook {
    pub color: Rgba,
    pub weight: Option<u16>,
    pub italic: bool,
    pub background: Option<Rgba>,
}

#[derive(Clone, Copy)]
pub(crate) struct Underline {
    pub color: Rgba,
    pub auto: bool,
}

impl Underline {
    pub(crate) fn gap(self, size: f32, scale: f32) -> f32 {
        if self.auto {
            (size / 20.0).ceil().max(1.0)
        } else {
            (rules::UNDERLINE_OFFSET * scale).round()
        }
    }
}

const INK_SKIP_INSET: f32 = 0.5;
const INK_SKIP_MAX_DILATION: f32 = 13.0;

pub(crate) fn underline_pieces(
    fonts: &Fonts,
    line: &crate::text::Line,
    inline: usize,
    x: f32,
    (x0, x1): (f32, f32),
    (offset, thickness): (f32, f32),
    dpr: f32,
) -> Vec<(f32, f32)> {
    let device = |v: f32| (v * dpr + 0.5).floor() / dpr;
    let band = (offset + INK_SKIP_INSET, offset + thickness - INK_SKIP_INSET);
    let dilation = thickness.min(INK_SKIP_MAX_DILATION);
    let mut holes: Vec<(f32, f32)> = line
        .glyphs(inline)
        .filter(|&(.., c)| skip_ink::skips_ink(c))
        .filter_map(|(face, size, g, _)| {
            let band = (band.0 - g.y, band.1 - g.y);
            let (a, b) = crate::paint::intercept(fonts, face, g.id, size, band)?;
            Some((
                device(x + g.x + a - dilation),
                device(x + g.x + b + dilation),
            ))
        })
        .collect();
    holes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut pieces = Vec::new();
    let mut from = x0;
    for (a, b) in holes {
        if a > from && from < x1 {
            pieces.push((from, a.min(x1)));
        }
        from = from.max(b);
    }
    if from < x1 {
        pieces.push((from, x1));
    }
    pieces
}

pub(crate) fn line_thickness(size: f32) -> f32 {
    (size / 10.0).floor().max(1.0)
}

pub(crate) fn syntax_class(pal: &Palette, class: &str) -> &'static str {
    match class {
        "pl-s1" => "pl-s1",
        "pl-pse" => "pl-pse",
        _ => pal
            .syntax
            .iter()
            .find(|s| s.class == class)
            .map_or("pl-other", |s| s.class),
    }
}

pub(crate) fn effective_class<'a>(stack: &[&'a str]) -> (&'a str, bool) {
    let Some((&last, outer)) = stack.split_last() else {
        return ("", false);
    };
    let inside_string = outer.contains(&"pl-s");
    let inside_escape = outer
        .iter()
        .position(|&s| s == "pl-s")
        .is_some_and(|i| outer[i..].contains(&"pl-pse"));
    let inside_regexp = outer.contains(&"pl-sr");
    let inside_heading = outer.contains(&"pl-mh");
    let (class, bold) = match last {
        "pl-v" if inside_string => ("pl-c1", false),
        "pl-en" if inside_heading => ("pl-mh", false),
        "pl-s1" if inside_escape => ("pl-s", false),
        "pl-s1" if inside_string => ("pl-smi", false),
        "pl-cce" if inside_regexp => ("pl-sr", true),
        other => (other, false),
    };
    (class, bold || inside_heading)
}

pub(crate) fn syntax_look(pal: &Palette, stack: &[&str]) -> Option<SyntaxLook> {
    let (rule, bold) = (1..=stack.len()).rev().find_map(|end| {
        let (class, bold) = effective_class(&stack[..end]);
        let rule = pal.syntax.iter().find(|s| s.class == class)?;
        Some((rule, bold))
    })?;
    Some(SyntaxLook {
        color: rule.color,
        weight: if bold {
            Some(700)
        } else {
            (rule.weight != 400).then_some(rule.weight)
        },
        italic: rule.italic,
        background: rule.background,
    })
}

pub(crate) fn syntax_underline(pal: &Palette, stack: &[&str]) -> Option<Underline> {
    (1..=stack.len()).rev().find_map(|end| {
        let (class, _) = effective_class(&stack[..end]);
        let rule = pal.syntax.iter().find(|s| s.class == class)?;
        rule.underline.then_some(Underline {
            color: rule.color,
            auto: true,
        })
    })
}

pub(crate) struct CodeInlines {
    pub inlines: Vec<Inline>,
    pub underlines: Vec<Option<Underline>>,
}

pub(crate) fn merge_marks(items: &mut Vec<Item>, start: usize) {
    let tail: Vec<Item> = items.drain(start..).collect();
    for item in tail {
        if let (
            Some(Item::TextBackground {
                x1: prev_x1,
                baseline: prev_baseline,
                radii: prev_radii,
                color: prev_color,
                ..
            }),
            Item::TextBackground {
                x0,
                x1,
                baseline,
                radii,
                color,
                ..
            },
        ) = (items.last_mut(), &item)
        {
            let square =
                [prev_radii.tr, prev_radii.br, radii.tl, radii.bl] == [Corner::default(); 4];
            if square
                && prev_color == color
                && prev_baseline == baseline
                && (*prev_x1 - x0).abs() <= 1.0 / 64.0
            {
                *prev_x1 = *x1;
                (prev_radii.tr, prev_radii.br) = (radii.tr, radii.br);
                continue;
            }
        }
        items.push(item);
    }
}

pub(crate) fn code_inlines(
    pal: &Palette,
    html: &str,
    base: &TextStyle,
    word: Rgba,
    radius: f32,
    max_depth: usize,
) -> Result<CodeInlines, LimitError> {
    let runs = code::runs(html, max_depth)?;
    let mut out = Vec::new();
    let mut underlines = Vec::new();
    for run in runs {
        let mut style = base.clone();
        let stack: Vec<&str> = run.syntax.iter().map(|c| syntax_class(pal, c)).collect();
        underlines.push(syntax_underline(pal, &stack));
        if let Some(look) = syntax_look(pal, &stack) {
            style.color = look.color;
            if let Some(w) = look.weight {
                style.weight = w;
            }
            style.italic |= look.italic;
            style.background = look.background.map(|color| InlineBackground {
                padding_x: 0.0,
                padding_y: 0.0,
                radius: 0.0,
                color,
            });
        }
        if run.mark {
            style.color = base.color;
            style.background = Some(InlineBackground {
                padding_x: 0.0,
                padding_y: 0.0,
                radius,
                color: word,
            });
        }
        out.push(Inline::Text {
            text: run.text,
            style,
        });
    }
    if out.is_empty() {
        out.push(Inline::Text {
            text: String::new(),
            style: base.clone(),
        });
        underlines.push(None);
    }
    Ok(CodeInlines {
        inlines: out,
        underlines,
    })
}

const KEYWORD_BORDER: f32 = 1.0;
const SCRIPT_SIZE: f32 = 0.75;
const SUB_BOTTOM: f32 = 0.25;
const SUP_TOP: f32 = 0.5;
const FOOTNOTES_SIZE: f32 = 12.0;
const QUOTE_BORDER_EM: f32 = 0.25;
const TERM_MARGIN: f32 = 16.0;
const TERM_WEIGHT: u16 = 600;
const DEFINITION_MARGIN: f32 = 16.0;
const DEFINITION_PADDING_X: f32 = 16.0;
const FOOTNOTES_BORDER: f32 = 1.0;
const UNBOUNDED: f32 = 1.0e6;
const MAX_CELL_WIDTH: f32 = 33_554_431.0;
const EXACT_DPRS: [f32; 3] = [1.0, 2.0, 4.0];
const FOOTNOTES_INDENT: f32 = 16.0;
const SUGGESTION_MARGIN: f32 = 8.0;
const SUGGESTION_HEADER_SIZE: f32 = 12.0;
const SUGGESTION_HEADER_LINE: f32 = 15.0;
const SUGGESTION_HEADER_PADDING: f32 = 8.0;
const SUGGESTION_CODE_SIZE: f32 = 12.0;
const SUGGESTION_CODE_LINE: f32 = 18.0;
const SUGGESTION_TAB: u32 = 8;
const SUGGESTION_NUMBER_WIDTH: f32 = 50.0;
const SUGGESTION_CODE_PADDING: [f32; 4] = [4.0, 8.0, 4.0, 22.0];
const SUGGESTION_NUMBER_PADDING_RIGHT: f32 = 8.0;
const SUGGESTION_MARKER_X: f32 = 8.0;
const SUGGESTION_RADIUS: f32 = 6.0;
const SUGGESTION_MARK_RADIUS: f32 = 0.2 * SUGGESTION_CODE_SIZE;
const PERMALINK_MARGIN: f32 = 8.0;
const PERMALINK_SIZE: f32 = 12.0;
const PERMALINK_LINE_HEIGHT: f32 = 1.25;
const PERMALINK_HEADER_PADDING: [f32; 2] = [8.0, 16.0];
const PERMALINK_RADIUS: f32 = 6.0;
const PERMALINK_CODE_LINE: f32 = 20.0;
const PERMALINK_CODE_HEIGHT: f32 = 240.0;
const PERMALINK_CELL_PADDING: f32 = 16.0;
const PERMALINK_NUMBER_WIDTH: f32 = 50.0;
const PERMALINK_SHA_SIZE: f64 = 0.9;
const PERMALINK_TAB: u32 = 8;

const TASK_MIXED_INDENT: f32 = 5.0;
const TASK_BULLET_INDENT: f32 = 36.0;
const TASK_NUMBER_INDENT: f32 = 32.0;
const REORDER_TASK_OVERHANG: f32 = 15.0;
const REORDER_HANDLE_HEIGHT: f32 = 24.0;
const REORDER_TASK_PADDING: [f32; 4] = [2.0, 15.0, 2.0, 42.0];
const REORDER_ITEM_INDENT: f32 = 24.0;

const ALERT_TAG: &str = "div.markdown-alert";
const ALERT_PADDING: [f32; 4] = [8.0, 16.0, 8.0, 16.0];
const ALERT_MARGIN: f32 = 16.0;
const ALERT_TITLE_WEIGHT: u16 = 500;
const ALERT_TITLE_LINE_HEIGHT: f32 = 1.0;
const ALERT_ICON: f32 = 16.0;
const ALERT_ICON_GAP: f32 = 8.0;
const OCTICON_BOX: f32 = 16.0;
const STATE_ICON_GAP: f32 = 4.0;

const KEY_SIZE: f32 = 11.0;
const KEY_LINE: f32 = 10.0;
const KEY_PADDING: f32 = 4.0;
const VIDEO_WIDTH: f32 = 300.0;
const VIDEO_HEIGHT: f32 = 200.0;
const VIDEO_BORDER: f32 = 1.0;
const VIDEO_RADIUS: f32 = 6.0;
const VIDEO_TITLE_PADDING_X: f32 = 16.0;
const VIDEO_TITLE_PADDING_Y: f32 = 8.0;
const VIDEO_NAME_MARGIN: f32 = 4.0;
const VIDEO_CARET: f32 = 4.0;
const VIDEO_SHADE: [f32; 14] = [
    51.0, 49.0, 46.0, 42.0, 37.0, 31.0, 25.0, 19.0, 13.0, 9.0, 5.0, 2.0, 1.0, 0.0,
];
const VIDEO_SHADE_TOP: f32 = 96.0;
const VIDEO_SHADE_STEP: f32 = 8.0;
const VIDEO_SHADE_STRIPS: usize = 4;
const VIDEO_PLAY: [[f32; 2]; 3] = [[20.67, 146.17], [29.83, 152.0], [20.67, 157.83]];
const VIDEO_MENU: [f32; 3] = [147.0, 152.0, 157.0];
const VIDEO_MENU_RADIUS: f32 = 1.67;
const VIDEO_MENU_RIGHT: f32 = 24.0;
const VIDEO_TRACK_MARGIN: f32 = 16.0;
const VIDEO_TRACK_TOP: f32 = 176.0;
const VIDEO_TRACK_HEIGHT: f32 = 4.0;
const VIDEO_TRACK_ALPHA: u8 = 77;
const VIDEO_TIME_X: f32 = 48.0;
const VIDEO_TIME_BASELINE: f32 = 156.0;
const VIDEO_TIME_ROOM: f32 = 240.0;
const MAIL_QUOTE_BORDER: f32 = 4.0;
const MAIL_QUOTE_PADDING: f32 = 16.0;
const MAIL_QUOTE_MARGIN: f32 = 16.0;
const FOLD_SIZE: f32 = 12.0;
const FOLD_LINE: f32 = 6.0;
const FOLD_HEIGHT: f32 = 12.0;
const FOLD_PADDING: f32 = 8.0;
const FOLD_RADIUS: f32 = 1.0;
const PILL_SIZE: f32 = 0.85;
const PILL_WEIGHT: u16 = 500;
const PILL_LINE: f32 = 18.0;
const PILL_BORDER: f32 = 1.0;
const PILL_RADIUS: f32 = 2.0;
const PILL_PADDING_X: f32 = 0.5;
const PILL_PADDING_Y: f32 = 0.12;
const PILL_LIGHT_THRESHOLD: f64 = 0.453;
const PILL_BORDER_THRESHOLD: f64 = 0.96;
const PILL_BORDER_DARKER: f64 = 25.0;
const PILL_DARK_THRESHOLD: f64 = 0.6;
const PILL_DARK_FILL: f64 = 0.18;
const PILL_DARK_BORDER: f64 = 0.3;
const DOT_SIDE: f32 = 8.0;
const DOT_GAP: f32 = 4.0;
const DOT_BORDER: f32 = 1.0;
const KEY_BORDER: f32 = 1.0;
const KEY_RADIUS: f32 = 6.0;
const KEY_DEPTH: usize = 2;
const LONGEST_FILE_NAME: usize = 64;

const FILE_SIZE: f32 = 16.0;
const FILE_QUOTE_BORDER: f32 = 4.0;
const FILE_COPY_BUTTON: f32 = 28.0;
const FILE_COPY_ICON: Rect = Rect {
    x: 4.0,
    y: 6.0,
    w: 16.0,
    h: 16.0,
};

const COPY_BUTTON: [f32; 2] = [34.0, 35.0];
const COPY_BUTTON_MARGIN: f32 = 8.0;
const COPY_BUTTON_BORDER: f32 = 1.0;
const COPY_BUTTON_RADIUS: f32 = 6.0;
const COPY_BUTTON_ICON_INSET: f32 = 9.0;

const MUTED: &str = "var(--bgcolor-muted)";

const DEFAULT_SUMMARY: &str = "Details";
const DISCLOSURE_SIDE: f32 = 0.66;
const DISCLOSURE_GAP: f32 = 0.4;
const DISCLOSURE_CLOSED: [[f32; 2]; 3] = [[0.0, 0.0], [0.86, 0.5], [0.0, 1.0]];
const DISCLOSURE_OPEN: [[f32; 2]; 3] = [[0.0, 0.07], [0.5, 0.93], [1.0, 0.07]];

fn dots(frame: Rect, side: f32, right: f32) -> impl Iterator<Item = Rect> {
    let period = 2.0 * side;
    let last = frame.w - side;
    let second = (frame.w.rem_euclid(period) + side).max(period - 1.0);
    let end = last.min(right - frame.x);
    let between = ((end - second) / period).ceil().max(0.0) as usize;
    std::iter::once(0.0)
        .chain((0..between).map(move |i| second + i as f32 * period))
        .chain(std::iter::once(last))
        .map(move |x| Rect {
            x: frame.x + x,
            y: frame.y + frame.h - side,
            w: side,
            h: side,
        })
}

fn floor64(v: f32) -> f32 {
    (v * 64.0).floor() / 64.0
}

fn round64(v: f32) -> f32 {
    (v * 64.0).round() / 64.0
}

impl<'a> Engine<'a> {
    fn snap(&self, y: f32) -> f32 {
        (y + self.lift + 0.5).floor() - self.lift
    }

    fn snapped(&self, r: Rect) -> Rect {
        r.snapped(|v| self.snap(v))
    }

    fn em(&self, px: f32) -> f32 {
        px * self.root_em() * self.scale
    }

    fn root_em(&self) -> f32 {
        match self.surface {
            Surface::File => FILE_SIZE / rules::BASE_SIZE,
            _ => 1.0,
        }
    }

    fn heading_anchor(&self, id: NodeId, parent: NodeId) -> bool {
        self.tree.has_class(id, "anchor") && self.tree.has_class(parent, "markdown-heading")
    }

    fn is_block(&self, id: NodeId) -> bool {
        self.tree.name(id).is_some_and(markup::is_block)
            || self.is_block_link(id)
            || self.is_display_formula(id)
    }

    fn is_display_formula(&self, id: NodeId) -> bool {
        self.marks.key(id) == markup::DISPLAY_FORMULA
    }

    fn is_block_link(&self, id: NodeId) -> bool {
        let block = |&k: &NodeId| {
            let name = self.tree.name(k);
            matches!(name, Some("blockquote" | "div" | "p" | "pre"))
        };
        self.tree.name(id) == Some("a")
            && self.holds_block(id)
            && self.tree.children(id).iter().any(block)
    }

    fn holds_code_block(&self, id: NodeId) -> bool {
        let snippet = |&k: &NodeId| self.tree.has_class(k, "snippet-clipboard-content");
        let code = |&k: &NodeId| self.tree.name(k) == Some("pre");
        self.tree.children(id).iter().any(code) || self.descendants(id).iter().any(snippet)
    }

    fn warn(&mut self, id: NodeId, code: WarningCode) {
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
        self.warnings.insert(Warning { code, element });
    }

    fn record(&mut self, id: NodeId, dispatch: Dispatch) {
        if let Some(slot @ None) = self.outcomes.get_mut(id) {
            *slot = Some(dispatch);
        }
    }

    fn descendants(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = self.tree.children(id).to_vec();
        while let Some(k) = stack.pop() {
            if self.tree.name(k).is_some() {
                out.push(k);
                stack.extend(self.tree.children(k));
            }
        }
        out
    }

    fn consume(&mut self, id: NodeId, parent: NodeId) {
        let parent = self.marks.key(parent).to_string();
        for k in std::iter::once(id).chain(self.descendants(id)) {
            self.record(
                k,
                Dispatch::Consumed {
                    parent: parent.clone(),
                },
            );
        }
    }

    fn flatten(&mut self, id: NodeId, code: WarningCode) {
        self.warn(id, code);
        self.record(id, Dispatch::Fallback(code));
        for k in self.descendants(id) {
            if !self.tree.name(k).is_some_and(markup::drawn_tag) {
                self.warn(k, code);
            }
            self.record(k, Dispatch::Fallback(code));
        }
    }

    fn settle(&mut self) -> Vec<Outcome> {
        let tree = self.tree;
        let mut out = Vec::new();
        for id in tree.elements() {
            let mut dispatch = match self.outcomes[id].take() {
                Some(Dispatch::Hidden) => {
                    out.push(Outcome {
                        element: self.marks.key(id).to_string(),
                        dispatch: Dispatch::Hidden,
                        losses: Vec::new(),
                    });
                    continue;
                }
                Some(d) => d,
                None => {
                    self.warn(id, WarningCode::UnknownElement);
                    Dispatch::Fallback(WarningCode::UnknownElement)
                }
            };
            let decision = markup::decision(&self.marks, id, Root::Markdown);
            if let (Some(Expect::Fallback(code)), Dispatch::Drawn) = (decision.expect, &dispatch) {
                self.warn(id, code);
                dispatch = Dispatch::Fallback(code);
            }
            let losses = decision.losses.iter().map(|w| w.code).collect();
            self.warnings.extend(decision.losses);
            out.push(Outcome {
                element: decision.key,
                dispatch,
                losses,
            });
        }
        out
    }

    fn resolve(&mut self, flow: &mut Flow) -> f32 {
        let top = flow.y + flow.margin;
        flow.y = top;
        flow.margin = 0.0;
        self.resolve_waiting(top);
        top
    }

    fn resolve_line(&mut self, flow: &mut Flow, laid: &TextLayout) -> f32 {
        self.resolve_baseline(flow, laid.lines.first().map_or(0.0, |l| l.baseline))
    }

    fn resolve_baseline(&mut self, flow: &mut Flow, baseline: f32) -> f32 {
        let lack = |m: &Marker| m.ascent - baseline;
        let drop = self.markers.iter().map(lack).fold(0.0, f32::max);
        if let Some(item) = self.markers.last().map(|m| m.item).filter(|_| drop > 0.0) {
            let top = flow.y + flow.margin;
            for i in self.waiting.extract_if(.., |i| *i <= item) {
                self.geometry.blocks[i].rect.y = top;
            }
            flow.margin += drop;
        }
        self.resolve(flow)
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
        let ctx = &Ctx {
            avail: w,
            ..ctx.clone()
        };
        let mut kids: Vec<NodeId> = self.tree.children(id).to_vec();
        if self.tree.name(id) == Some("details") {
            let summary = self.tree.summary(id);
            kids.retain(|&k| Some(k) != summary);
            self.summary(id, summary, ctx, x, w, flow)?;
            if self.tree.attr(id, "open").is_none() {
                self.resolve(flow);
                if matches!(ctx.cell, Some(CellPass::Measure { .. })) {
                    return Ok(());
                }
                return self.hidden(id, &kids, ctx, x, w, flow.y);
            }
        }
        self.flow(id, &kids, ctx, x, w, flow, edges)
    }

    #[allow(clippy::too_many_arguments)]
    fn flow(
        &mut self,
        id: NodeId,
        kids: &[NodeId],
        ctx: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        edges: Edges,
    ) -> Result<(), MarkdownError> {
        let elements: Vec<NodeId> = kids
            .iter()
            .copied()
            .filter(|&k| matches!(self.tree.node(k), Node::Element { .. }))
            .collect();
        let first = elements.first().copied();
        let last = elements.last().copied();
        let mut number = self
            .tree
            .attr(id, "start")
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(1);
        let mut pieces = Vec::new();
        self.pieces(kids, None, ctx, &mut pieces);
        let mut para = Para::default();
        for Piece { id: k, style, prev } in pieces {
            let inner = style.as_deref().unwrap_or(ctx);
            if self.heading_anchor(k, id) || self.tree.has_class(k, "zeroclipboard-container") {
                self.consume(k, id);
                continue;
            }
            if self.marks.key(k) == markup::MAIL_REPLY {
                for e in std::iter::once(k).chain(self.descendants(k)) {
                    self.record(e, Dispatch::Hidden);
                }
                continue;
            }
            if self.is_block(k) {
                self.paragraph(std::mem::take(&mut para), ctx, x, w, flow)?;
                let zero_top = match edges {
                    Edges::Root | Edges::Top | Edges::Quote => Some(k) == first,
                    Edges::Bullet => self.tree.name(k) == Some("p"),
                    _ => false,
                };
                let zero_bottom =
                    matches!(edges, Edges::Root | Edges::Quote | Edges::Wrapper) && Some(k) == last;
                let margins = (zero_top, zero_bottom);
                let shift = inner.offset.relative - ctx.offset.relative;
                let placed = style.as_deref().map(|style| Ctx {
                    offset: ctx.offset,
                    ..style.clone()
                });
                let own = placed.as_ref().unwrap_or(ctx);
                flow.y += shift;
                self.block(k, own, x, w, flow, margins, (prev, number))?;
                flow.y -= shift;
                if self.tree.name(k) == Some("li") {
                    number = number.saturating_add(1);
                }
            } else {
                self.inline(k, inner, &mut para);
            }
        }
        self.paragraph(para, ctx, x, w, flow)
    }

    fn holds_block(&self, id: NodeId) -> bool {
        self.around_block.contains(&id)
    }

    fn pieces(
        &mut self,
        kids: &[NodeId],
        style: Option<&Rc<Ctx>>,
        ctx: &Ctx,
        out: &mut Vec<Piece>,
    ) {
        let mut prev = None;
        for &id in kids {
            if self.holds_block(id) && !self.is_block(id) {
                self.record(id, Dispatch::Drawn);
                let parent = style.map_or(ctx, |c| c);
                let name = self.tree.name(id).unwrap_or_default();
                let inner = self.inline_style(id, name, parent);
                let inner = Rc::new(inner.unwrap_or_else(|| parent.clone()));
                let tree = self.tree;
                self.pieces(tree.children(id), Some(&inner), ctx, out);
            } else {
                let style = style.cloned();
                out.push(Piece { id, style, prev });
            }
            if self.tree.name(id).is_some() {
                prev = Some(id);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn block(
        &mut self,
        id: NodeId,
        parent: &Ctx,
        mut x: f32,
        mut w: f32,
        flow: &mut Flow,
        (zero_top, zero_bottom): (bool, bool),
        (prev, number): (Option<NodeId>, i64),
    ) -> Result<(), MarkdownError> {
        let name = self.tree.name(id).unwrap_or("div");
        let s = self.scale;
        let zero_bottom = zero_bottom && !self.keeps_margin(id);
        let reorder = self.surface == Surface::PullRequestDescription;
        let mut ctx = parent.clone();
        ctx.align = self.text_align(id).unwrap_or(ctx.align);
        self.resize_decorations(&mut ctx);
        let mut spec = Spec::new("div");
        let mut edges = Edges::Plain;
        let in_list = !parent.lists.is_empty();
        if parent.cell.is_some() && !self.cell_block(id) {
            self.fallback(id, &ctx, x, w, flow)?;
            if zero_bottom {
                flow.margin = 0.0;
            }
            return Ok(());
        }
        let in_footnotes = self.within(id, "section");
        if in_footnotes && name == "ul" {
            self.warn(id, WarningCode::UnsupportedElement);
            self.record(id, Dispatch::Fallback(WarningCode::UnsupportedElement));
        }
        match name {
            "p" => {
                let alert = self.tree.parent(id).and_then(|p| self.alert(p));
                if let Some(alert) =
                    alert.filter(|_| self.tree.has_class(id, "markdown-alert-title"))
                {
                    return self.alert_title(id, &ctx, x, w, flow, zero_bottom, alert);
                }
                spec.tag = "p";
                spec.margin_bottom = rules::PARAGRAPH_MARGIN * s;
                if self.parent_name(id) == Some("li") {
                    spec.margin_top = rules::LIST_PARAGRAPH_MARGIN_TOP * s;
                }
            }
            "h2" if in_footnotes && self.tree.has_class(id, "sr-only") => {
                self.consume(id, self.tree.parent(id).unwrap_or(Tree::ROOT));
                return Ok(());
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = (name.as_bytes()[1] - b'1') as usize;
                let r = &rules::HEADINGS[level];
                spec.tag = HEADING_TAGS[level];
                spec.margin_top = rules::HEADING_MARGIN_TOP * s;
                spec.margin_bottom = r.margin_bottom * s;
                ctx = self.heading_ctx(level, &ctx);
                spec.padding[2] = floor64((r.padding_bottom_em * f64::from(ctx.size)) as f32);
                if r.border_bottom > 0.0 {
                    spec.border_bottom = Some((r.border_bottom * s, self.pal.heading_border));
                }
                self.resize_decorations(&mut ctx);
            }
            "ul" | "ol"
                if self.surface == Surface::Issue
                    && self.tree.has_class(id, "contains-task-list") =>
            {
                return self.task_list(id, &ctx, x, w, flow, zero_bottom);
            }
            "ul" | "ol" => {
                spec.tag = if name == "ul" { "ul" } else { "ol" };
                if !reorder {
                    spec.padding[3] = if in_footnotes {
                        FOOTNOTES_INDENT * s
                    } else {
                        floor64(rules::LIST_INDENT * s * parent.em)
                    };
                }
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
                let task = self.is_task(id);
                if let Some(prev) = prev.filter(|&p| self.tree.name(p) == Some("li")) {
                    let tasks = task && self.is_task(prev);
                    spec.margin_top = match (tasks, reorder) {
                        (true, true) => 0.0,
                        (true, false) => rules::TASK_NATIVE_GAP * s,
                        (false, _) => floor64(rules::LIST_ITEM_GAP * ctx.size),
                    };
                }
                match (reorder, task) {
                    (true, true) => {
                        x -= REORDER_TASK_OVERHANG * s;
                        w += 2.0 * REORDER_TASK_OVERHANG * s;
                        spec.padding = REORDER_TASK_PADDING.map(|v| v * s);
                        ctx.line_height = LineHeight::Factor(rules::BASE_LINE_HEIGHT);
                    }
                    (true, false) => {
                        x += REORDER_ITEM_INDENT * s;
                        w -= REORDER_ITEM_INDENT * s;
                    }
                    (false, _) => {}
                }
            }
            "blockquote" => {
                spec.tag = "blockquote";
                spec.margin_bottom = rules::QUOTE_MARGIN * s;
                spec.padding[1] = floor64(rules::QUOTE_PADDING_X * s * parent.em);
                spec.padding[3] = floor64(rules::QUOTE_PADDING_X * s * parent.em);
                spec.border_left = Some((self.quote_border(parent), self.pal.quote_border));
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
            "pre"
                if self.endpoint
                    && self.surface != Surface::File
                    && self.tree.attr(id, "lang") == Some("suggestion") =>
            {
                if let Some(sug) = self.suggestions.get(self.next_suggestion) {
                    self.next_suggestion += 1;
                    for k in std::iter::once(id).chain(self.descendants(id)) {
                        self.record(k, Dispatch::Drawn);
                    }
                    return self.suggestion(&sug.rows, &ctx, x, w, flow, (zero_top, zero_bottom));
                }
                self.warn(id, WarningCode::SuggestionUnresolved);
                self.record(id, Dispatch::Fallback(WarningCode::SuggestionUnresolved));
                return self.pre(id, &ctx, x, w, flow, Pre::Bare { zero_bottom });
            }
            "div" if self.tree.has_class(id, "Box") => {
                let outer = self.tree.parent(id) == Some(Tree::ROOT);
                let edges = (outer && zero_top, outer && zero_bottom);
                return self.permalink(id, &ctx, x, w, flow, edges);
            }
            "div" if self.tree.has_class(id, "js-suggested-changes-blob") => {
                self.record(id, Dispatch::Drawn);
                let parent = self.marks.key(id).to_string();
                for k in self.descendants(id) {
                    self.record(
                        k,
                        Dispatch::Consumed {
                            parent: parent.clone(),
                        },
                    );
                }
                let sug = code::parse_blob(self.tree, id);
                return self.suggestion(&sug.rows, &ctx, x, w, flow, (zero_top, zero_bottom));
            }
            "pre" => {
                let kind = self.pre_kind(id, zero_bottom);
                return self.pre(id, &ctx, x, w, flow, kind);
            }
            "div" if self.tree.has_class(id, "markdown-alert") => {
                let Some(alert) = self.alert(id) else {
                    return self.fallback(id, &ctx, x, w, flow);
                };
                spec.tag = ALERT_TAG;
                spec.margin_bottom = ALERT_MARGIN * s;
                spec.padding = ALERT_PADDING.map(|v| v * s);
                spec.border_left = Some((self.quote_border(parent), alert.border));
                edges = Edges::Quote;
            }
            "div" if self.tree.has_class(id, "email-fragment") => {
                ctx.ws = WhiteSpace::PreWrap;
            }
            "div"
                if ["email-quoted-reply", "email-signature-reply"]
                    .iter()
                    .any(|class| self.tree.has_class(id, class)) =>
            {
                ctx.ws = WhiteSpace::PreWrap;
                ctx.color = self.pal.muted;
                spec.margin_top = MAIL_QUOTE_MARGIN * s;
                spec.margin_bottom = MAIL_QUOTE_MARGIN * s;
                spec.padding[1] = MAIL_QUOTE_PADDING * s;
                spec.padding[3] = MAIL_QUOTE_PADDING * s;
                spec.border_left = Some((MAIL_QUOTE_BORDER * s, self.pal.quote_border));
            }
            "div" if self.tree.has_class(id, "highlight") => {
                spec.tag = "div";
                spec.margin_bottom = rules::HIGHLIGHT_MARGIN * s;
            }
            "div" if self.tree.has_class(id, "snippet-clipboard-content") => {
                for &k in self.tree.children(id) {
                    if self.tree.name(k) == Some("pre") {
                        self.record(id, Dispatch::Drawn);
                        return self.pre(k, &ctx, x, w, flow, Pre::Wrapped { zero_bottom });
                    }
                }
                return self.fallback(id, &ctx, x, w, flow);
            }
            "div" if self.tree.has_class(id, "markdown-heading") => {
                self.record(id, Dispatch::Drawn);
                let first = zero_top && self.tree.parent(id) == Some(Tree::ROOT);
                let edges = if first { Edges::Top } else { Edges::Plain };
                return self.children(id, &ctx, x, w, flow, edges);
            }
            "math-renderer" => {
                self.flatten(id, WarningCode::UnsupportedElement);
                let mut text = Para::default();
                self.text(&self.tree.text_content(id), &ctx, &mut text);
                return self.paragraph(text, &ctx, x, w, flow);
            }
            "markdown-accessiblity-table" => {
                self.record(id, Dispatch::Drawn);
                return self.children(id, &ctx, x, w, flow, Edges::Plain);
            }
            "details" if self.video_parts(id).is_some() => {
                return self.video(id, &ctx, x, w, flow, zero_bottom);
            }
            "details" => {
                spec.tag = "details";
                spec.margin_bottom = rules::PARAGRAPH_MARGIN * s;
            }
            "dl" => {
                spec.tag = "dl";
                spec.margin_bottom = rules::PARAGRAPH_MARGIN * s;
            }
            "dt" => {
                spec.tag = "dt";
                if !prev.is_some_and(|p| self.tree.name(p) == Some("dt")) {
                    spec.margin_top = TERM_MARGIN * s;
                }
                ctx.italic = true;
                ctx.weight = TERM_WEIGHT;
            }
            "dd" => {
                spec.tag = "dd";
                spec.margin_bottom = DEFINITION_MARGIN * s;
                spec.padding[1] = DEFINITION_PADDING_X * s;
                spec.padding[3] = DEFINITION_PADDING_X * s;
            }
            "section" if self.tree.has_class(id, "footnotes") => {
                spec.tag = "section";
                spec.border_top = Some((FOOTNOTES_BORDER * s, self.pal.table_border));
                ctx.size = FOOTNOTES_SIZE * s;
                ctx.color = self.pal.muted;
            }
            "table" => return self.table(id, &ctx, x, w, flow, zero_bottom),
            "div" if self.is_plain_div(id) => {
                if self.surface == Surface::Issue && self.parent_name(id).is_none() {
                    edges = Edges::Wrapper;
                }
            }
            "a" => {
                ctx = self.inline_style(id, name, &ctx).unwrap_or(ctx);
                if !self.holds_code_block(id) {
                    let (least, most) = self.flow_widths(id, &ctx)?;
                    let own = w.min(least.max(most));
                    x += parent.align.shift(w - own);
                    w = own;
                }
                self.record(id, Dispatch::Drawn);
                return self.children(id, &ctx, x, w, flow, Edges::Plain);
            }
            _ => {
                return self.fallback(id, &ctx, x, w, flow);
            }
        }
        self.record(id, Dispatch::Drawn);
        if zero_top {
            spec.margin_top = 0.0;
        }
        if zero_bottom {
            spec.margin_bottom = 0.0;
        }
        let marker = (name == "li" && !self.is_task(id)).then(|| Marker {
            item: self.geometry.blocks.len(),
            ascent: line_ascent(self.fonts, &self.style(&ctx), self.dpr),
            kind: *parent.lists.last().unwrap_or(&ListKind::Unordered),
            depth: parent.lists.len(),
            number,
            x,
            color: ctx.color,
            size: ctx.size,
            weight: ctx.weight,
            italic: ctx.italic,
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

    fn heading_ctx(&self, level: usize, parent: &Ctx) -> Ctx {
        let r = &rules::HEADINGS[level];
        Ctx {
            size: r.size * self.scale * parent.em,
            em: r.size / rules::BASE_SIZE * parent.em,
            in_heading: true,
            line_height: LineHeight::Factor(r.line_height / r.size),
            weight: r.weight,
            color: if level == 5 {
                self.pal.h6
            } else {
                parent.color
            },
            ..parent.clone()
        }
    }

    fn cell_block(&self, id: NodeId) -> bool {
        match self.tree.name(id) {
            Some(name) if HEADING_TAGS.contains(&name) => true,
            Some("p" | "pre" | "details") => true,
            Some("li") => matches!(self.parent_name(id), Some("ul" | "ol")),
            Some("ul" | "ol") if self.is_task_list(id) => self.flat_tasks(id),
            Some("ul" | "ol") => true,
            Some("div") => {
                self.code_wrapper(id)
                    || self.is_plain_div(id)
                    || self.tree.has_class(id, "markdown-heading")
            }
            Some("a") => true,
            _ => false,
        }
    }

    fn is_plain_div(&self, id: NodeId) -> bool {
        self.tree.name(id) == Some("div") && self.tree.attr(id, "class").is_none()
    }

    fn text_align(&self, id: NodeId) -> Option<Align> {
        self.tree
            .name(id)
            .filter(|n| ["p", "div", "kbd"].contains(n) || HEADING_TAGS.contains(n))?;
        match self.tree.attr(id, "align")?.to_ascii_lowercase().as_str() {
            "left" => Some(Align::Left),
            "center" | "middle" => Some(Align::Center),
            "right" => Some(Align::Right),
            _ => None,
        }
    }

    fn code_wrapper(&self, id: NodeId) -> bool {
        self.tree.has_class(id, "highlight") || self.tree.has_class(id, "snippet-clipboard-content")
    }

    fn flat_tasks(&self, id: NodeId) -> bool {
        self.tree.name(id) == Some("ul")
            && self.elements(id).into_iter().all(|li| {
                self.is_task(li)
                    && self.checkbox_of(li).is_some()
                    && !self.elements(li).into_iter().any(|k| self.is_block(k))
            })
    }

    fn alert(&self, id: NodeId) -> Option<&'a Alert> {
        if !self.tree.has_class(id, "markdown-alert") {
            return None;
        }
        self.pal
            .alerts
            .iter()
            .find(|a| self.tree.has_class(id, a.class))
    }

    #[allow(clippy::too_many_arguments)]
    fn alert_title(
        &mut self,
        id: NodeId,
        parent: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        zero_bottom: bool,
        alert: &Alert,
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        let mut ctx = parent.clone();
        ctx.color = alert.title;
        ctx.weight = ALERT_TITLE_WEIGHT;
        ctx.line_height = LineHeight::Factor(ALERT_TITLE_LINE_HEIGHT);
        ctx.block = "p";
        self.record(id, Dispatch::Drawn);
        let mut para = Para::default();
        for &k in self.tree.children(id) {
            if self.tree.name(k) == Some("svg") {
                self.consume(k, id);
            } else {
                self.inline(k, &ctx, &mut para);
            }
        }
        let icon = ALERT_ICON * s;
        let text_x = (ALERT_ICON + ALERT_ICON_GAP) * s;
        let laid = self.lay(&para, &ctx, (w - text_x).max(0.0), OverflowWrap::Anywhere)?;
        let top = self.resolve(flow);
        let index = self.open_box("p", x, w, top);
        let height = laid.height.max(icon);
        let polygons = octicon::polygons(
            alert.icon,
            icon / OCTICON_BOX,
            x,
            self.snap(top + (height - icon) / 2.0),
            self.dpr,
        );
        self.items.push(Item::Polygons {
            polygons,
            color: alert.title,
        });
        let text_top = top + (height - laid.height) / 2.0;
        self.marker_at(&laid, text_top, &ctx);
        self.paint(&laid, &para, x + text_x, text_top);
        self.record_lines("p", &laid, x + text_x);
        self.geometry.blocks[index].rect.h = height;
        flow.y = top + height;
        flow.margin = if zero_bottom {
            0.0
        } else {
            rules::PARAGRAPH_MARGIN * s
        };
        Ok(())
    }

    fn summary_content(
        &mut self,
        summary: Option<NodeId>,
        parent: &Ctx,
        w: f32,
    ) -> Result<(Para, Vec<InlineHeading>, Vec<NodeId>), MarkdownError> {
        let ctx = Ctx {
            block: "summary",
            ..parent.clone()
        };
        let side = floor64(DISCLOSURE_SIDE * ctx.size);
        let mut para = Para::default();
        para.inlines.push(Inline::Box(InlineBox {
            width: 0.0,
            height: 0.0,
            margin_left: 0.0,
            margin_right: side + floor64(DISCLOSURE_GAP * ctx.size),
            margin_bottom: 0.0,
            rise: 0.0,
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: Offset::default(),
        });
        let mut headings = Vec::new();
        let mut below = Vec::new();
        match summary {
            Some(id) => {
                self.record(id, Dispatch::Drawn);
                let mut kids = Vec::new();
                for &k in self.tree.children(id) {
                    if !below.is_empty() || self.tree.name(k) == Some("p") {
                        below.push(k);
                    } else if self.tree.has_class(k, "markdown-heading") {
                        self.record(k, Dispatch::Drawn);
                        kids.extend(self.tree.children(k).iter().map(|&c| (c, k)));
                    } else {
                        kids.push((k, id));
                    }
                }
                for (k, parent) in kids {
                    if self.heading_anchor(k, parent) {
                        self.consume(k, parent);
                        continue;
                    }
                    match self
                        .tree
                        .name(k)
                        .and_then(|n| HEADING_TAGS.iter().position(|&h| h == n))
                    {
                        Some(level) => {
                            headings.push(self.inline_heading(k, level, &ctx, w, &mut para)?)
                        }
                        None => self.inline(k, &ctx, &mut para),
                    }
                }
            }
            None => self.text(DEFAULT_SUMMARY, &ctx, &mut para),
        }
        for inline in &mut para.inlines[1..] {
            match inline {
                Inline::Text { text, style } if style.white_space.collapses() => {
                    *text = text.trim_start_matches([' ', '\t', '\n', '\r']).to_string();
                    if !text.is_empty() {
                        break;
                    }
                }
                _ => break,
            }
        }
        Ok((para, headings, below))
    }

    fn summary(
        &mut self,
        details: NodeId,
        summary: Option<NodeId>,
        ctx: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
    ) -> Result<(), MarkdownError> {
        let (para, headings, below) = self.summary_content(summary, ctx, w)?;
        let mut laid = self.lay(&para, ctx, w, OverflowWrap::Anywhere)?;
        align_lines(&mut laid, ctx.align, w);
        let top = self.resolve(flow);
        let index = self.open_box("summary", x, w, top);
        self.marker_at(&laid, top, ctx);
        self.paint(&laid, &para, x, top);
        if let Some(line) = laid.lines.first() {
            let shape = if self.tree.attr(details, "open").is_some() {
                DISCLOSURE_OPEN
            } else {
                DISCLOSURE_CLOSED
            };
            let baseline = self.snap(top + line.top) + line.baseline - line.top;
            let side = floor64(DISCLOSURE_SIDE * ctx.size);
            let marker_x = x + line.boxes.first().map_or(0.0, |b| b.x);
            self.items.push(Item::Polygons {
                polygons: vec![shape
                    .iter()
                    .map(|[u, v]| [marker_x + u * side, baseline - side + v * side])
                    .collect()],
                color: ctx.color,
            });
        }
        self.record_lines("summary", &laid, x);
        for mut heading in headings {
            let Some(placed) = laid
                .lines
                .iter()
                .flat_map(|l| &l.boxes)
                .find(|b| b.inline == heading.at)
            else {
                continue;
            };
            let (hx, hy) = (x + placed.x, top + placed.y + heading.margin_top);
            let index = self.open_box(heading.tag, hx, placed.width, hy);
            align_lines(&mut heading.laid, ctx.align, placed.width);
            self.paint(&heading.laid, &heading.para, hx, hy);
            self.record_lines("summary", &heading.laid, hx);
            self.geometry.blocks[index].rect.h = heading.laid.height;
        }
        flow.y = top + laid.height;
        self.flow(
            summary.unwrap_or(details),
            &below,
            ctx,
            x,
            w,
            flow,
            Edges::Plain,
        )?;
        self.geometry.blocks[index].rect.h = flow.y - top;
        Ok(())
    }

    fn inline_heading(
        &mut self,
        id: NodeId,
        level: usize,
        parent: &Ctx,
        w: f32,
        para: &mut Para,
    ) -> Result<InlineHeading, MarkdownError> {
        self.record(id, Dispatch::Drawn);
        let s = self.scale;
        let r = &rules::HEADINGS[level];
        let ctx = Ctx {
            block: HEADING_TAGS[level],
            size: r.size * s * parent.em,
            em: r.size / rules::BASE_SIZE * parent.em,
            in_heading: true,
            line_height: LineHeight::Factor(r.line_height / r.size),
            weight: r.weight,
            color: if level == 5 {
                self.pal.h6
            } else {
                parent.color
            },
            ..parent.clone()
        };
        let mut inner = Para::default();
        for &k in self.tree.children(id) {
            self.inline(k, &ctx, &mut inner);
        }
        let laid = self.lay(&inner, &ctx, w, OverflowWrap::Anywhere)?;
        let width =
            widest(&self.lay_filling(&inner, &ctx, UNBOUNDED, OverflowWrap::Normal, 0.0)?).min(w);
        let below = laid.height - laid.lines.last().map_or(laid.height, |l| l.baseline);
        let margin_top = rules::HEADING_MARGIN_TOP * s;
        let at = para.inlines.len();
        para.inlines.push(Inline::Box(InlineBox {
            width,
            height: margin_top + laid.height,
            margin_left: 0.0,
            margin_right: 0.0,
            margin_bottom: r.margin_bottom * s,
            rise: -below,
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: Offset::default(),
        });
        Ok(InlineHeading {
            at,
            tag: HEADING_TAGS[level],
            margin_top,
            laid,
            para: inner,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn hidden(
        &mut self,
        details: NodeId,
        kids: &[NodeId],
        ctx: &Ctx,
        x: f32,
        w: f32,
        top: f32,
    ) -> Result<(), MarkdownError> {
        for &k in kids {
            for e in std::iter::once(k).chain(self.descendants(k)) {
                self.record(e, Dispatch::Hidden);
            }
        }
        let items = self.items.len();
        let under = self.under.len();
        let checkboxes = self.geometry.checkboxes.len();
        let copy_buttons = self.geometry.copy_buttons.len();
        let warnings = self.warnings.clone();
        let (clipped, covered) = (self.clipped, self.covered);
        let markers = std::mem::take(&mut self.markers);
        let waiting = std::mem::take(&mut self.waiting);
        let hidden = std::mem::replace(&mut self.hidden, true);
        let mut flow = Flow::new(top);
        let result = self.flow(details, kids, ctx, x, w, &mut flow, Edges::Plain);
        self.resolve_waiting(flow.y + flow.margin);
        self.hidden = hidden;
        self.waiting = waiting;
        self.markers = markers;
        (self.clipped, self.covered) = (clipped, covered);
        self.warnings = warnings;
        self.geometry.checkboxes.truncate(checkboxes);
        self.geometry.copy_buttons.truncate(copy_buttons);
        self.under.truncate(under);
        self.items.truncate(items);
        result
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

    fn wait_box(&mut self, tag: &'static str, x: f32, w: f32) -> usize {
        let index = self.open_box(tag, x, w, f32::NAN);
        self.waiting.push(index);
        index
    }

    fn close_box(&mut self, index: usize, flow: &Flow) {
        self.waiting.retain(|&i| i != index);
        let rect = &mut self.geometry.blocks[index].rect;
        if rect.y.is_nan() {
            rect.y = flow.y + flow.margin;
        } else {
            rect.h = flow.y - rect.y;
        }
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
        let bt = spec.border_top.map_or(0.0, |b| b.0);
        let bl = spec.border_left.map_or(0.0, |b| b.0);
        let bb = spec.border_bottom.map_or(0.0, |b| b.0);
        let top_edge = pt + bt > 0.0 || spec.min_height > 0.0;
        let top = if top_edge {
            let t = if spec.tag == "hr" {
                let top = self.resolve_baseline(flow, 0.0);
                self.marker_on_baseline(ctx, top);
                top
            } else {
                self.resolve(flow)
            };
            self.geometry.blocks[index].rect.y = t;
            flow.y += pt + bt;
            if self.task_handles && self.is_task(id) {
                flow.float_bottom = flow
                    .float_bottom
                    .max(flow.y + REORDER_HANDLE_HEIGHT * self.scale);
            }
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
        let (top, bottom) = if top.is_nan() && !bottom_edge {
            let t = flow.y + flow.margin;
            (t, t)
        } else if bottom_edge || top.is_nan() {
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
        if let Some((width, color)) = spec.border_top {
            under.push(Item::Fill {
                shape: Shape {
                    rect: Rect { h: width, ..rect },
                    radii: Radii::default(),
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
        self.flatten(id, WarningCode::UnsupportedElement);
        let text = self.tree.text_content(id);
        let mut para = Para::default();
        self.text(&text, ctx, &mut para);
        self.paragraph(para, ctx, x, w, flow)?;
        flow.margin = flow.margin.max(rules::PARAGRAPH_MARGIN * self.scale);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn pre(
        &mut self,
        id: NodeId,
        parent: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        kind: Pre,
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        self.record(id, Dispatch::Drawn);
        let top = self.resolve(flow);
        let index = self.open_box("pre", x, w, top);
        let paint_at = self.items.len();
        let pad = rules::PRE_PADDING * s;
        let (ctx, para) = self.pre_text(id, parent);
        let inner = (w - 2.0 * pad).max(0.0);
        let mut laid = self.lay(&para, &ctx, inner, OverflowWrap::Normal)?;
        let button_w = self.file_button(kind);
        let beside = button_w > 0.0;
        let text_w = if beside {
            let widest = laid.lines.iter().fold(0.0_f32, |w, l| w.max(l.advance));
            widest.min((inner - button_w).max(0.0))
        } else {
            inner
        };
        align_lines(&mut laid, ctx.align, text_w);
        let text_height = laid.height;
        let min_height = match kind {
            Pre::Highlighted => rules::PRE_MIN_HEIGHT * s,
            Pre::Wrapped { .. } | Pre::Bare { .. } => button_w,
        };
        let height = (text_height + 2.0 * pad).max(min_height);
        let rect = Rect {
            x,
            y: top,
            w,
            h: height,
        };
        let shown = Rect {
            w: (rect.w - button_w).max(0.0),
            ..rect
        };
        let limit = shown.x + shown.w;
        let clipped = laid
            .lines
            .iter()
            .filter(|l| l.segments.iter().any(|g| x + pad + g.x1 > limit + 0.01))
            .count();
        self.marker_at(&laid, top + pad, &ctx);
        self.items.push(Item::ClipText { rect: Some(shown) });
        let start = self.items.len();
        self.paint(&laid, &para, x + pad, top + pad);
        let text = start..self.items.len();
        if clipped > 0 {
            for item in &mut self.items[start..] {
                *item = clip_fill(item.clone(), shown);
            }
        }
        self.items.push(Item::ClipText { rect: None });
        self.record_lines("pre", &laid, x + pad);
        self.underlay(
            paint_at,
            vec![Item::Fill {
                shape: Shape {
                    rect: self.snapped(rect),
                    radii: if beside {
                        Radii::default()
                    } else {
                        Radii::all(rules::PRE_RADIUS * s)
                    },
                },
                color: self.pal.bg_muted,
            }],
        );
        if beside {
            self.file_copy_button(rect);
        } else if !matches!(kind, Pre::Bare { .. }) {
            let mut button = self.copy_button(rect);
            let mut right = limit;
            if let Some(edge) = self.table_clip_right {
                right = right.min(edge);
                button.w = button.w.min(edge - button.x);
            }
            let inked = if self.fonts.is_preflight() {
                Vec::new()
            } else {
                inked_baselines(self.fonts, &self.items[text], self.dpr, button)
            };
            for line in &laid.lines {
                let y = top + pad + line.top;
                if inked.iter().any(|b| (y..y + line.height).contains(b)) {
                    self.covered += 1;
                    let counted = line.segments.iter().any(|g| x + pad + g.x1 > right + 0.01);
                    self.clipped += usize::from(!counted);
                }
            }
        }
        if clipped > 0 {
            self.clipped += clipped;
            self.warn_clipped("pre");
        }
        self.geometry.blocks[index].rect.h = height;
        let margin = rules::PARAGRAPH_MARGIN * s;
        (flow.y, flow.margin) = match kind {
            Pre::Highlighted => (top + height, 0.0),
            Pre::Wrapped { .. } if !beside => (top + height + margin, 0.0),
            Pre::Wrapped { zero_bottom } | Pre::Bare { zero_bottom } => {
                (top + height, if zero_bottom { 0.0 } else { margin })
            }
        };
        Ok(())
    }

    fn file_copy_button(&mut self, block: Rect) {
        let s = self.scale;
        let side = FILE_COPY_BUTTON * s;
        let margin = COPY_BUTTON_MARGIN * s;
        let button = Rect {
            x: block.x + block.w - margin - side,
            y: block.y + margin,
            w: side,
            h: side,
        };
        self.geometry.copy_buttons.push(button);
        let icon = self.snapped(Rect {
            x: button.x + FILE_COPY_ICON.x * s,
            y: button.y + FILE_COPY_ICON.y * s,
            w: FILE_COPY_ICON.w * s,
            h: FILE_COPY_ICON.h * s,
        });
        self.items.push(Item::Polygons {
            polygons: octicon::polygons(octicon::COPY, s, icon.x, icon.y, self.dpr),
            color: self.pal.muted,
        });
    }

    fn copy_button(&mut self, block: Rect) -> Rect {
        let s = self.scale;
        let [w, h] = COPY_BUTTON.map(|v| v * s);
        let margin = COPY_BUTTON_MARGIN * s;
        let button = Rect {
            x: block.x + block.w - margin - w,
            y: block.y + margin,
            w,
            h,
        };
        self.geometry.copy_buttons.push(button);
        let rect = self.snapped(button);
        let left = self.snapped(block).x.max(rect.x);
        let shown = Rect {
            x: left,
            w: rect.x + rect.w - left,
            ..rect
        };
        self.items.push(Item::ClipText { rect: Some(shown) });
        let border = COPY_BUTTON_BORDER * s;
        let radius = COPY_BUTTON_RADIUS * s;
        let shape = Shape {
            rect,
            radii: Radii::all(radius),
        };
        self.items.push(Item::Fill {
            shape: shape.under_border(border, self.pal.button_border),
            color: self.pal.button,
        });
        self.items.push(Item::Border {
            shape,
            width: border,
            color: self.pal.button_border,
        });
        let inset = COPY_BUTTON_ICON_INSET * s;
        self.items.push(Item::Polygons {
            polygons: octicon::polygons(octicon::COPY, s, rect.x + inset, rect.y + inset, self.dpr),
            color: self.pal.muted,
        });
        self.items.push(Item::ClipText { rect: None });
        shown
    }

    fn pre_kind(&self, id: NodeId, zero_bottom: bool) -> Pre {
        let within = |class| {
            let parent = self.tree.parent(id);
            parent.is_some_and(|p| self.tree.has_class(p, class))
        };
        if within("highlight") {
            return Pre::Highlighted;
        }
        let names = |&k: &NodeId| self.tree.name(k);
        let only_code = || {
            let children = self.tree.children(id).iter();
            children.filter_map(names).eq(["code"])
        };
        if within("snippet-clipboard-content") || (self.endpoint && only_code()) {
            Pre::Wrapped { zero_bottom }
        } else {
            Pre::Bare { zero_bottom }
        }
    }

    fn keeps_margin(&self, id: NodeId) -> bool {
        self.surface == Surface::File
            && self.tree.parent(id) != Some(Tree::ROOT)
            && (self.tree.has_class(id, "highlight")
                || self.tree.has_class(id, "snippet-clipboard-content")
                || (self.tree.name(id) == Some("pre")
                    && matches!(self.pre_kind(id, false), Pre::Wrapped { .. })))
    }

    fn file_button(&self, kind: Pre) -> f32 {
        if self.surface == Surface::File && !matches!(kind, Pre::Bare { .. }) {
            (FILE_COPY_BUTTON + 2.0 * COPY_BUTTON_MARGIN) * self.scale
        } else {
            0.0
        }
    }

    fn pre_text(&mut self, id: NodeId, parent: &Ctx) -> (Ctx, Para) {
        let mut ctx = parent.clone();
        ctx.font = Font::Mono;
        ctx.size = rules::PRE_SIZE * parent.size;
        ctx.line_height = LineHeight::Factor(rules::PRE_LINE_HEIGHT);
        ctx.ws = WhiteSpace::Pre;
        ctx.tab = rules::PRE_TAB;
        ctx.color = self.pal.fg;
        ctx.syntax.clear();
        ctx.block = "pre";
        let mut para = Para::default();
        for &k in self.tree.children(id) {
            self.inline_pre(k, &ctx, &mut para);
        }
        (ctx, para)
    }

    fn warn_clipped(&mut self, element: &str) {
        self.warnings.insert(Warning {
            code: WarningCode::OverflowClipped,
            element: element.to_string(),
        });
    }

    fn grid(&mut self, table: NodeId, rows: &[(NodeId, bool)]) -> Grid {
        let tree = self.tree;
        let span = |cell: NodeId, name: &str| tree.attr(cell, name).and_then(markup::count);
        let cells = |row: NodeId| -> Vec<Span> {
            tree.children(row)
                .iter()
                .filter(|&&c| matches!(tree.name(c), Some("td" | "th")))
                .map(|&c| Span {
                    columns: span(c, "colspan").unwrap_or(1),
                    rows: match span(c, "rowspan") {
                        Some(0) => None,
                        rows => Some(rows.unwrap_or(1)),
                    },
                })
                .collect()
        };
        let sections: Vec<Vec<Vec<Span>>> = rows
            .chunk_by(|a, b| tree.parent(a.0) == tree.parent(b.0))
            .map(|section| section.iter().map(|&(row, _)| cells(row)).collect())
            .collect();
        let grid = Grid::new(&sections, self.grid_slots).unwrap_or_else(|| {
            self.warn(table, WarningCode::UnsupportedElement);
            Grid::plain(sections.iter().flatten().map(Vec::len))
        });
        self.grid_slots -= grid.size();
        grid
    }

    fn table_rows(&mut self, id: NodeId) -> Vec<(NodeId, bool)> {
        let mut rows = Vec::new();
        for &k in self.tree.children(id) {
            match self.tree.name(k) {
                Some("thead" | "tbody" | "tfoot") => {
                    self.record(k, Dispatch::Drawn);
                    let mut nth = 0;
                    for &r in self.tree.children(k) {
                        match self.tree.name(r) {
                            Some("tr") => {
                                nth += 1;
                                self.record(r, Dispatch::Drawn);
                                rows.push((r, nth % 2 == 0));
                            }
                            Some(_) => {
                                nth += 1;
                                self.flatten(r, WarningCode::UnsupportedElement);
                            }
                            None => {}
                        }
                    }
                }
                Some("tr") => {
                    self.record(k, Dispatch::Drawn);
                    rows.push((k, false));
                }
                Some(_) => self.flatten(k, WarningCode::UnsupportedElement),
                None => {}
            }
        }
        rows
    }

    fn cell_para(&mut self, id: NodeId, ctx: &Ctx) -> Para {
        let mut para = Para::default();
        for &k in self.tree.children(id) {
            self.inline(k, ctx, &mut para);
        }
        para
    }

    fn para_width(&self, para: &Para, ctx: &Ctx, width: f32) -> Result<f32, MarkdownError> {
        Ok(widest(&self.lay_filling(
            para,
            ctx,
            width,
            OverflowWrap::Normal,
            0.0,
        )?))
    }

    fn para_widths(&self, para: &Para, ctx: &Ctx) -> Result<(f32, f32), MarkdownError> {
        Ok((
            self.para_width(para, ctx, 0.0)?,
            self.para_width(para, ctx, UNBOUNDED)?,
        ))
    }

    fn summary_widths(
        &mut self,
        summary: Option<NodeId>,
        ctx: &Ctx,
    ) -> Result<(f32, f32), MarkdownError> {
        let (mut title, headings, below) = self.summary_content(summary, ctx, UNBOUNDED)?;
        let max = self.para_width(&title, ctx, UNBOUNDED)?;
        for heading in headings {
            if let Inline::Box(b) = &mut title.inlines[heading.at] {
                b.width = self.para_width(&heading.para, ctx, 0.0)?;
            }
        }
        let least = self.para_width(&title, ctx, 0.0)?;
        let (lo, hi) = self.kids_widths(&below, ctx)?;
        Ok((least.max(lo), max.max(hi)))
    }

    fn flow_widths(&mut self, id: NodeId, ctx: &Ctx) -> Result<(f32, f32), MarkdownError> {
        let s = self.scale;
        let mut out = (0.0_f32, 0.0_f32);
        let mut summary = None;
        if let Some((title, _)) = self.video_parts(id) {
            let title = self.video_title(title, ctx);
            let (least, most) = self.para_widths(&title, ctx)?;
            let frame = 2.0 * VIDEO_BORDER * s;
            let around = 2.0 * VIDEO_TITLE_PADDING_X * s + frame;
            return Ok((least + around, (most + around).max(VIDEO_WIDTH * s + frame)));
        }
        if self.tree.name(id) == Some("details") {
            summary = self.tree.summary(id);
            out = self.summary_widths(summary, ctx)?;
            if self.tree.attr(id, "open").is_none() {
                return Ok(out);
            }
        }
        let mut kids = self.tree.children(id).to_vec();
        kids.retain(|&k| Some(k) != summary && !self.heading_anchor(k, id));
        let (lo, hi) = self.kids_widths(&kids, ctx)?;
        Ok((out.0.max(lo), out.1.max(hi)))
    }

    fn kids_widths(&mut self, kids: &[NodeId], ctx: &Ctx) -> Result<(f32, f32), MarkdownError> {
        let s = self.scale;
        let reorder = self.surface == Surface::PullRequestDescription;
        let mut out = (0.0_f32, 0.0_f32);
        let mut pieces = Vec::new();
        self.pieces(kids, None, ctx, &mut pieces);
        let mut para = Para::default();
        for Piece { id: k, style, .. } in pieces {
            let inner = style.as_deref().unwrap_or(ctx);
            if self.tree.has_class(k, "zeroclipboard-container") {
                continue;
            }
            if !self.is_block(k) {
                self.inline(k, inner, &mut para);
                continue;
            }
            let run = std::mem::take(&mut para);
            let mut widths = vec![if run.is_blank() {
                (0.0, 0.0)
            } else {
                self.para_widths(&run, ctx)?
            }];
            let quote = ctx.cell.is_none() && self.tree.name(k) == Some("blockquote");
            let block = self.tree.name(k).filter(|_| self.cell_block(k) || quote);
            let measure_tasks =
                self.surface == Surface::Issue && block == Some("ul") && self.is_task_list(k);
            let indent = match block {
                Some("ul" | "ol") if !reorder && !measure_tasks => {
                    floor64(rules::LIST_INDENT * s * ctx.em)
                }
                Some("li") if reorder && self.is_task(k) => {
                    (REORDER_TASK_PADDING[3] + REORDER_TASK_PADDING[1]
                        - 2.0 * REORDER_TASK_OVERHANG)
                        * s
                }
                Some("li") if reorder => REORDER_ITEM_INDENT * s,
                Some("blockquote") => {
                    let padding = floor64(rules::QUOTE_PADDING_X * s * ctx.em);
                    2.0 * padding + self.quote_border(ctx)
                }
                _ => 0.0,
            };
            widths.push(match block {
                Some("ul") if measure_tasks => self.task_widths(k, inner)?,
                Some("pre") => {
                    let w = self.pre_width(k, inner)?;
                    (w, w)
                }
                Some(name) => match HEADING_TAGS.iter().position(|tag| *tag == name) {
                    Some(level) => self.flow_widths(k, &self.heading_ctx(level, inner))?,
                    None => self.flow_widths(k, inner)?,
                },
                None if ctx.cell.is_none() => (0.0, f32::INFINITY),
                None => {
                    let mut text = Para::default();
                    let t = self.tree.text_content(k);
                    self.text(&t, inner, &mut text);
                    self.para_widths(&text, ctx)?
                }
            });
            widths[1].0 += indent;
            widths[1].1 += indent;
            for (lo, hi) in widths {
                out = (out.0.max(lo), out.1.max(hi));
            }
        }
        if !para.is_blank() {
            let (lo, hi) = self.para_widths(&para, ctx)?;
            out = (out.0.max(lo), out.1.max(hi));
        }
        Ok(out)
    }

    fn task_widths(&mut self, id: NodeId, ctx: &Ctx) -> Result<(f32, f32), MarkdownError> {
        let row = (rules::TASK_ROW_SHIFT
            + rules::TASK_HANDLE
            + rules::TASK_HANDLE_GAP
            + rules::TASK_CHECKBOX
            + rules::TASK_TEXT_GAP
            - rules::TASK_ROW_OVERHANG
            + rules::TASK_ACTIONS
            + rules::TASK_ACTIONS_GAP)
            * self.scale;
        let mut c = ctx.clone();
        c.line_height = LineHeight::Px(rules::TASK_TEXT_LINE_HEIGHT * self.scale);
        let mut out = (0.0_f32, 0.0_f32);
        for li in self.elements(id) {
            let para = self.task_text(li, &c);
            let (lo, hi) = self.para_widths(&para, &c)?;
            out = (out.0.max(lo + row), out.1.max(hi + row));
        }
        Ok(out)
    }

    fn pre_width(&mut self, id: NodeId, parent: &Ctx) -> Result<f32, MarkdownError> {
        let (ctx, para) = self.pre_text(id, parent);
        let laid = self.lay(&para, &ctx, UNBOUNDED, OverflowWrap::Normal)?;
        let text = laid.lines.iter().map(|l| l.advance).fold(0.0_f32, f32::max);
        let button = self.file_button(self.pre_kind(id, false));
        Ok(text + 2.0 * rules::PRE_PADDING * self.scale + button)
    }

    fn cell_blocks(
        &mut self,
        id: NodeId,
        ctx: &Ctx,
        x: f32,
        w: f32,
        y: f32,
    ) -> Result<f32, MarkdownError> {
        let outer = std::mem::take(&mut self.markers);
        let first = self.geometry.blocks.len();
        let mut flow = Flow::new(y);
        let edges = if ctx.block == "th" {
            Edges::Plain
        } else {
            Edges::Wrapper
        };
        let laid = self.children(id, ctx, x, w, &mut flow, edges);
        self.markers = outer;
        let end = self.geometry.blocks[first..]
            .iter()
            .map(|b| b.rect.y + b.rect.h)
            .fold((flow.y + flow.margin).max(flow.float_bottom), f32::max);
        laid.map(|()| end - y)
    }

    fn mark(&self) -> Mark {
        Mark {
            items: self.items.len(),
            under: self.under.len(),
            blocks: self.geometry.blocks.len(),
            texts: self.geometry.texts.len(),
            checkboxes: self.geometry.checkboxes.len(),
            images: self.geometry.images.len(),
            copy_buttons: self.geometry.copy_buttons.len(),
            waiting: self.waiting.len(),
            clipped: self.clipped,
            covered: self.covered,
            next_suggestion: self.next_suggestion,
        }
    }

    fn rewind(&mut self, m: Mark) {
        self.items.truncate(m.items);
        self.under.truncate(m.under);
        self.geometry.blocks.truncate(m.blocks);
        self.geometry.texts.truncate(m.texts);
        self.geometry.checkboxes.truncate(m.checkboxes);
        self.geometry.images.truncate(m.images);
        self.geometry.copy_buttons.truncate(m.copy_buttons);
        self.waiting.truncate(m.waiting);
        self.clipped = m.clipped;
        self.covered = m.covered;
        self.next_suggestion = m.next_suggestion;
    }

    fn cell_align(&self, id: NodeId, header: bool) -> Align {
        let declared = self
            .tree
            .attr(id, "style")
            .and_then(|style| {
                markup::declarations(style)
                    .into_iter()
                    .find_map(|(prop, value)| (prop == "text-align").then_some(value))
            })
            .or_else(|| {
                self.tree
                    .attr(id, "align")
                    .map(|v| v.trim().to_ascii_lowercase())
            });
        match declared.as_deref() {
            Some("center") => Align::Center,
            Some("right" | "end") => Align::Right,
            Some("left" | "start" | "justify") => Align::Left,
            _ if header => Align::Center,
            _ => Align::Left,
        }
    }

    fn cell_context(&self, id: NodeId, parent: &Ctx, pass: CellPass) -> Ctx {
        let header = self.tree.name(id) == Some("th");
        let mut ctx = parent.clone();
        ctx.block = if header { "th" } else { "td" };
        ctx.cell = Some(pass);
        if header {
            ctx.weight = rules::TABLE_HEADER_WEIGHT;
        }
        ctx.align = self.cell_align(id, header);
        if self.tree.attr(id, "nowrap").is_some() {
            ctx.ws = WhiteSpace::NoWrap;
        }
        ctx
    }

    fn cell_rise(&self, id: NodeId) -> f32 {
        let place = self.tree.attr(id, "valign");
        match place.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("top") => 0.0,
            Some("bottom") => 1.0,
            _ => 0.5,
        }
    }

    fn cell_column(&self, id: NodeId, (min, max): (f32, f32), frame: i64) -> Column {
        let min = units(min) + frame;
        let (max, fixed, percent) = match self.dimension(id, "width") {
            Some(Length::Px(v)) if v > 0.0 => {
                (units((v * self.scale).min(MAX_CELL_WIDTH)), true, None)
            }
            Some(Length::Percent(v)) if v > 0.0 => (units(max) + frame, false, Some(v.min(100.0))),
            _ => (units(max) + frame, false, None),
        };
        Column {
            min,
            max: max.max(min),
            fixed,
            percent,
        }
    }

    fn cell_widths(
        &mut self,
        rows: &[(NodeId, bool)],
        parent: &Ctx,
        pass: CellPass,
        frame: i64,
    ) -> Result<Vec<Vec<Column>>, MarkdownError> {
        let tree = self.tree;
        let mut out = Vec::with_capacity(rows.len());
        for &(row, _) in rows {
            let mut cells = Vec::new();
            for &id in tree.children(row) {
                if matches!(tree.name(id), Some("td" | "th")) {
                    let ctx = self.cell_context(id, parent, pass);
                    let widths = self.flow_widths(id, &ctx)?;
                    cells.push(self.cell_column(id, widths, frame));
                }
            }
            out.push(cells);
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn table(
        &mut self,
        id: NodeId,
        parent: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        zero_bottom: bool,
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        let pad_y = rules::TABLE_CELL_PADDING_Y * s;
        let pad_x = rules::TABLE_CELL_PADDING_X * s;
        let border = rules::TABLE_BORDER * s;
        self.record(id, Dispatch::Drawn);
        let source = self.table_rows(id);
        let nodes = self.descendants(id);
        let frame = units(2.0 * pad_x + border);
        let outer = units(border);
        let avail = (w * 64.0).floor() as i64;
        let inside = |width: i64| ((width - frame) as f32 / 64.0).max(0.0);
        let grid = self.grid(id, &source);
        let room = |widths: &[i64], spot: &Spot| {
            let spanned = widths.get(spot.column..spot.column + spot.columns);
            spanned.map(|w| inside(w.iter().sum()))
        };
        let mut planned: Vec<i64> = Vec::new();
        let images = nodes.iter().filter(|&&k| self.tree.name(k) == Some("img"));
        let (shrinking, rigid): (Vec<NodeId>, Vec<NodeId>) =
            images.partition(|&&k| self.shrinks(k) && !self.is_rigid(k));
        if !shrinking.is_empty() {
            let plan = |cells: Vec<Vec<Column>>| table_columns(&grid, &cells, avail - outer);
            planned = plan(self.cell_widths(&source, parent, CellPass::Headers, frame)?);
            if planned.iter().any(|&width| inside(width) > w) && !rigid.is_empty() {
                let pass = CellPass::Validate { table_width: w };
                planned = plan(self.cell_widths(&source, parent, pass, frame)?);
                self.reservations = Reservations::default();
            }
        }
        let mut rows: Vec<Row> = Vec::new();
        for ((row, stripe), spots) in source.into_iter().zip(&grid.spots) {
            let mut cells = Vec::new();
            for &c in self.tree.children(row) {
                match self.tree.name(c) {
                    Some("th" | "td") => {}
                    Some(_) => {
                        self.flatten(c, WarningCode::UnsupportedElement);
                        continue;
                    }
                    None => continue,
                }
                self.record(c, Dispatch::Drawn);
                let spot = spots[cells.len()];
                let column = room(&planned, &spot).unwrap_or(w);
                let ctx = self.cell_context(c, parent, CellPass::Paint { column });
                let holds = |&k: &NodeId| self.is_block(k) || self.holds_block(k);
                let blocks = self.tree.children(c).iter().any(holds);
                let (content, widths) = if blocks {
                    (Content::Blocks(c), self.flow_widths(c, &ctx)?)
                } else {
                    let para = self.cell_para(c, &ctx);
                    let widths = self.para_widths(&para, &ctx)?;
                    (Content::Text(para), widths)
                };
                cells.push(Cell {
                    spot,
                    size: self.cell_column(c, widths, frame),
                    rise: self.cell_rise(c),
                    tag: ctx.block,
                    ctx,
                    content,
                });
            }
            rows.push(Row { stripe, cells });
        }
        let cells: Vec<Vec<Column>> = rows
            .iter()
            .map(|r| r.cells.iter().map(|c| c.size).collect())
            .collect();
        let widths = table_columns(&grid, &cells, avail - outer);
        let columns = widths.len();
        for row in &mut rows {
            for cell in &mut row.cells {
                let column = room(&widths, &cell.spot).unwrap_or(w);
                if room(&planned, &cell.spot).is_some_and(|width| column > width) {
                    cell.ctx.cell = Some(CellPass::Paint { column });
                    if let Content::Text(para) = &mut cell.content {
                        self.sharpen(para, column);
                    }
                }
            }
        }
        let inner: i64 = widths.iter().sum();
        let table_w = (inner + outer) as f32 / 64.0;
        let block_w = table_w.min(w);
        let centered = self
            .tree
            .attr(id, "align")
            .is_some_and(|a| a.eq_ignore_ascii_case("center"));
        let align = if centered {
            Align::Center
        } else {
            parent.align
        };
        let x = x + align.shift(w - block_w);
        let mut top = self.resolve(flow);
        let index = self.open_box("table", x, block_w, top);
        let paint_at = self.items.len();
        let mut lefts = Vec::with_capacity(columns + 1);
        let mut at = 0_i64;
        lefts.push(x);
        for &c in &widths {
            at += c;
            lefts.push(x + at as f32 / 64.0);
        }
        let mut y = top + border / 2.0;
        let mut row_tops = vec![top];
        let mut texts = Vec::new();
        let mut row_boxes = Vec::new();
        let mut laid_rows = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut laid_cells = Vec::new();
            for cell in &row.cells {
                let cw = room(&widths, &cell.spot).unwrap_or(w);
                let cx = lefts[cell.spot.column] + border + pad_x;
                let (placed, h) = match &cell.content {
                    Content::Text(para) => {
                        let mut laid = self.lay(para, &cell.ctx, cw, OverflowWrap::Anywhere)?;
                        align_lines(&mut laid, cell.ctx.align, cw);
                        let h = if laid.lines.is_empty() {
                            0.0
                        } else {
                            laid.height
                        };
                        (Placed::Text(laid, para), h)
                    }
                    &Content::Blocks(id) => {
                        let mark = self.mark();
                        let column = match cell.ctx.cell {
                            Some(CellPass::Paint { column }) => column,
                            _ => w,
                        };
                        let ctx = Ctx {
                            cell: Some(CellPass::Measure { column }),
                            ..cell.ctx.clone()
                        };
                        let h = self.cell_blocks(id, &ctx, cx, cw, 0.0)?;
                        self.rewind(mark);
                        (Placed::Blocks(id, cw), h)
                    }
                };
                laid_cells.push((placed, cx, h, cell));
            }
            laid_rows.push(laid_cells);
        }
        let around = 2.0 * pad_y + border;
        let heights = if grid.is_plain() {
            let content = |row: &Vec<(_, f32, f32, &Cell)>| row.iter().fold(0.0, |a, c| c.2.max(a));
            laid_rows.iter().map(|r| content(r) + around).collect()
        } else {
            let boxes =
                |row: &Vec<(_, f32, f32, &Cell)>| row.iter().map(|c| c.2 + around).collect();
            grid.heights(&laid_rows.iter().map(boxes).collect::<Vec<_>>())
        };
        for (at, (laid_cells, row)) in laid_rows.into_iter().zip(&rows).enumerate() {
            row_boxes.push((y, heights[at], row.stripe));
            for (placed, cx, h, cell) in laid_cells {
                let content = match cell.spot.rows {
                    1 => heights[at],
                    n => heights[at..at + n].iter().sum(),
                } - around;
                let cy = y + border / 2.0 + pad_y + floor64((content - h) * cell.rise);
                texts.push((placed, cx, cy));
            }
            y += heights[at];
            row_tops.push(y - border / 2.0);
        }
        let drop = match row_boxes.first() {
            Some(&(ry, rh, _)) if !self.markers.is_empty() => {
                let ascent = self.markers.iter().map(|m| m.ascent).fold(0.0, f32::max);
                top + ascent - (ry + rh - pad_y - border / 2.0)
            }
            _ => 0.0,
        };
        if drop > 0.0 {
            top += drop;
            y += drop;
            row_tops.iter_mut().for_each(|t| *t += drop);
            row_boxes.iter_mut().for_each(|b| b.0 += drop);
            texts.iter_mut().for_each(|t| t.2 += drop);
            self.geometry.blocks[index].rect.y = top;
        }
        let height = y + border / 2.0 - top;
        let mut under = Vec::new();
        let ground = |rect: Rect, stripe: bool| Item::Fill {
            shape: Shape {
                rect: self.snapped(rect),
                radii: Radii::default(),
            },
            color: if stripe {
                self.pal.table_stripe
            } else {
                self.pal.background
            },
        };
        if grid.is_plain() {
            for &(ry, rh, stripe) in &row_boxes {
                let row = Rect {
                    x: x + border / 2.0,
                    y: ry,
                    w: table_w - border,
                    h: rh,
                };
                under.push(ground(row, stripe));
            }
        } else {
            for spot in grid.spots.iter().flatten() {
                let (left, ry) = (lefts[spot.column], row_tops[spot.row]);
                let cell = Rect {
                    x: left + border / 2.0,
                    y: ry + border / 2.0,
                    w: lefts[spot.column + spot.columns] - left,
                    h: row_tops[spot.row + spot.rows] - ry,
                };
                under.push(ground(cell, rows[spot.row].stripe));
            }
            let (faint, solid): (Vec<Edge>, Vec<Edge>) =
                grid.across().into_iter().partition(|e| e.faint);
            let (faint_color, color) = (self.pal.heading_border, self.pal.table_border);
            for e in faint {
                let y = row_tops[e.at];
                let from = (lefts[e.from], y);
                under.push(self.grid_line(from, (lefts[e.to], y), e.at > 0, faint_color));
            }
            for e in solid {
                let y = row_tops[e.at];
                under.push(self.grid_line((lefts[e.from], y), (lefts[e.to], y), true, color));
            }
            for e in grid.down() {
                let (from, to) = (row_tops[e.from], row_tops[e.to]);
                under.push(self.grid_line((lefts[e.at], from), (lefts[e.at], to), true, color));
            }
        }
        if !rows.is_empty() && grid.is_plain() {
            let color = self.pal.table_border;
            let (last_x, last_y) = (lefts[lefts.len() - 1], row_tops[row_tops.len() - 1]);
            for &ry in &row_tops {
                under.push(self.grid_line((x, ry), (last_x, ry), true, color));
            }
            for &lx in &lefts {
                under.push(self.grid_line((lx, top), (lx, last_y), true, color));
            }
        }
        let clip = (inner + outer > avail).then_some(self.snapped(Rect {
            x,
            y: top,
            w,
            h: height,
        }));
        if let Some(c) = clip {
            under = under.into_iter().map(|i| clip_fill(i, c)).collect();
        }
        if let Some(&(ry, rh, _)) = row_boxes.first() {
            if !self.markers.is_empty() {
                self.marker_on_baseline(parent, ry + rh - pad_y - border / 2.0);
            }
        }
        let start = self.items.len();
        let nested = self.under.len();
        if let Some(c) = clip {
            self.items.push(Item::ClipText { rect: Some(c) });
        }
        let cells: Vec<&Cell> = rows.iter().flat_map(|r| &r.cells).collect();
        self.table_clip_right = clip.map(|c| c.x + c.w);
        for ((placed, cx, cy), cell) in texts.into_iter().zip(cells) {
            match placed {
                Placed::Text(laid, para) => {
                    self.paint(&laid, para, cx, cy);
                    self.record_lines(cell.tag, &laid, cx);
                }
                Placed::Blocks(id, cw) => {
                    self.cell_blocks(id, &cell.ctx, cx, cw, cy)?;
                }
            }
        }
        self.table_clip_right = None;
        if let Some(c) = clip {
            for item in &mut self.items[start + 1..] {
                if let Item::ClipText { rect } = item {
                    *rect = Some(rect.map_or(c, |r| overlap(r, c)));
                }
            }
            self.items.push(Item::ClipText { rect: None });
            for item in &mut self.items[start..] {
                *item = clip_fill(item.clone(), c);
            }
            for entry in &mut self.under[nested..] {
                entry.2 = clip_fill(entry.2.clone(), c);
            }
            self.warn_clipped("table");
        }
        self.underlay(paint_at, under);
        self.geometry.blocks[index].rect.h = height;
        flow.y = top + height;
        flow.margin = if zero_bottom {
            0.0
        } else {
            rules::TABLE_MARGIN * s
        };
        Ok(())
    }

    fn marker_on_baseline(&mut self, ctx: &Ctx, baseline: f32) {
        for m in std::mem::take(&mut self.markers) {
            self.draw_marker(m, baseline, self.snap(baseline), ctx);
        }
    }

    fn grid_line(&self, from: (f32, f32), to: (f32, f32), joined: bool, color: Rgba) -> Item {
        let border = (rules::TABLE_BORDER * self.scale).round().max(1.0);
        let half = if joined { 0.0 } else { border / 2.0 };
        let between = self.snapped(Rect {
            x: from.0,
            y: from.1,
            w: to.0 - from.0 + half,
            h: to.1 - from.1,
        });
        let end = if joined { border } else { 0.0 };
        Item::Fill {
            shape: Shape {
                rect: Rect {
                    w: between.w + if between.h > 0.0 { border } else { end },
                    h: between.h + border,
                    ..between
                },
                radii: Radii::default(),
            },
            color,
        }
    }

    fn code_para(&self, row: &CodeRow, ctx: &Ctx, word: Rgba) -> Result<Para, LimitError> {
        let base = self.style(ctx);
        let CodeInlines {
            inlines,
            underlines,
        } = code_inlines(
            self.pal,
            &row.html,
            &base,
            word,
            SUGGESTION_MARK_RADIUS * self.scale,
            self.max_depth,
        )?;
        let deco = underlines
            .into_iter()
            .map(|underline| Deco {
                decorations: Decorations {
                    underline,
                    underline_size: base.size,
                    ..Decorations::default()
                },
                offset: Offset::default(),
            })
            .collect();
        Ok(Para {
            inlines,
            deco,
            ..Para::default()
        })
    }

    fn suggestion(
        &mut self,
        rows: &[CodeRow],
        parent: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        (zero_top, zero_bottom): (bool, bool),
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        if !zero_top {
            flow.margin = flow.margin.max(SUGGESTION_MARGIN * s);
        }
        let top = self.resolve(flow);
        let index = self.open_box("suggestion", x, w, top);
        let paint_at = self.items.len();
        let mut under = Vec::new();
        let mut head = parent.clone();
        head.font = Font::Sans;
        head.size = SUGGESTION_HEADER_SIZE * s;
        head.line_height = LineHeight::Factor(SUGGESTION_HEADER_LINE / SUGGESTION_HEADER_SIZE);
        head.weight = 400;
        head.italic = false;
        head.color = self.diff.muted;
        head.ws = WhiteSpace::Normal;
        head.syntax.clear();
        head.background = None;
        head.block = "div";
        let mut label = Para::default();
        self.text("Suggested change", &head, &mut label);
        let pad = SUGGESTION_HEADER_PADDING * s;
        let laid = self.lay(
            &label,
            &head,
            (w - 2.0 - 2.0 * pad).max(0.0),
            OverflowWrap::Anywhere,
        )?;
        self.paint(&laid, &label, x + 1.0 + pad, top + 1.0 + pad);
        let header_h = laid.height + 2.0 * pad;
        let mut y = top + 1.0 + header_h;
        under.push(Item::Fill {
            shape: Shape {
                rect: self.snapped(Rect {
                    x: x + 1.0,
                    y,
                    w: w - 2.0,
                    h: 1.0,
                }),
                radii: Radii::default(),
            },
            color: self.diff.border,
        });
        y += 1.0;
        let mut ctx = parent.clone();
        ctx.font = Font::Mono;
        ctx.size = SUGGESTION_CODE_SIZE * s;
        ctx.line_height = LineHeight::Factor(SUGGESTION_CODE_LINE / SUGGESTION_CODE_SIZE);
        ctx.weight = 400;
        ctx.italic = false;
        ctx.color = self.diff.fg;
        ctx.ws = WhiteSpace::PreWrap;
        ctx.tab = SUGGESTION_TAB;
        ctx.syntax.clear();
        ctx.background = None;
        ctx.decorations = Decorations::default();
        ctx.block = "td";
        let num_w = SUGGESTION_NUMBER_WIDTH * s;
        let [cpt, cpr, cpb, cpl] = SUGGESTION_CODE_PADDING.map(|v| v * s);
        let npr = SUGGESTION_NUMBER_PADDING_RIGHT * s;
        let inner_x = x + 1.0;
        let inner_w = w - 2.0;
        let code_x = inner_x + num_w;
        let code_w = (inner_w - num_w).max(0.0);
        for (k, row) in rows.iter().enumerate() {
            let (line_bg, num_bg, word, marker) = match row.kind {
                RowKind::Deletion => (
                    self.diff.deletion_line,
                    self.diff.deletion_num,
                    self.diff.deletion_word,
                    "-",
                ),
                _ => (
                    self.diff.addition_line,
                    self.diff.addition_num,
                    self.diff.addition_word,
                    "+",
                ),
            };
            let para = self.code_para(row, &ctx, word)?;
            let laid = self.lay(
                &para,
                &ctx,
                (code_w - cpl - cpr).max(0.0),
                OverflowWrap::Anywhere,
            )?;
            let text_h = laid.height.max(ctx.line_px());
            let row_h = cpt + text_h + cpb;
            let odd = (k % 2 == 0).then_some((inner_x, inner_w, self.pal.background));
            let cells = [(inner_x, num_w, num_bg), (code_x, code_w, line_bg)];
            for (x, w, color) in odd.into_iter().chain(cells) {
                under.push(Item::Fill {
                    shape: Shape {
                        rect: self.snapped(Rect { x, y, w, h: row_h }),
                        radii: Radii::default(),
                    },
                    color,
                });
            }
            if let Some(n) = row.number {
                let mut num = Para::default();
                self.text(&n.to_string(), &ctx, &mut num);
                let nl = self.lay(&num, &ctx, num_w, OverflowWrap::Normal)?;
                let nw = nl.lines.first().map_or(0.0, |l| l.advance);
                self.paint(&nl, &num, code_x - npr - nw, y + cpt);
            }
            let mut mark = Para::default();
            self.text(marker, &ctx, &mut mark);
            let ml = self.lay(&mark, &ctx, cpl, OverflowWrap::Normal)?;
            self.paint(&ml, &mark, code_x + SUGGESTION_MARKER_X * s, y + cpt);
            self.items.push(Item::ClipText {
                rect: Some(Rect {
                    x: code_x,
                    y,
                    w: code_w,
                    h: row_h,
                }),
            });
            self.paint_with(&laid, &para, code_x + cpl, y + cpt, true);
            self.items.push(Item::ClipText { rect: None });
            self.record_lines("td", &laid, code_x + cpl);
            y += row_h;
        }
        let height = y + 1.0 - top;
        let rect = Rect {
            x,
            y: top,
            w,
            h: height,
        };
        let border = Item::Border {
            shape: Shape {
                rect: self.snapped(rect),
                radii: Radii::all(SUGGESTION_RADIUS * s),
            },
            width: 1.0,
            color: self.diff.border,
        };
        under.insert(0, border);
        self.underlay(paint_at, under);
        self.geometry.blocks[index].rect.h = height;
        flow.y = top + height;
        flow.margin = if zero_bottom {
            0.0
        } else {
            SUGGESTION_MARGIN * s
        };
        Ok(())
    }

    fn child_with_class(&self, id: NodeId, class: &str) -> Option<NodeId> {
        self.tree
            .children(id)
            .iter()
            .copied()
            .find(|&k| self.tree.has_class(k, class))
    }

    fn permalink(
        &mut self,
        id: NodeId,
        parent: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        (zero_top, zero_bottom): (bool, bool),
    ) -> Result<(), MarkdownError> {
        let header = self.child_with_class(id, "Box-header");
        let body = self.child_with_class(id, "Box-body");
        let (Some(header), Some(body)) = (header, body) else {
            return self.fallback(id, parent, x, w, flow);
        };
        let lines: Vec<NodeId> = self
            .tree
            .children(header)
            .iter()
            .copied()
            .filter(|&k| self.tree.name(k) == Some("p"))
            .collect();
        let rows = code::parse_blob(self.tree, body).rows;
        if lines.is_empty() || rows.is_empty() {
            return self.fallback(id, parent, x, w, flow);
        }
        let s = self.scale;
        if !zero_top {
            flow.margin = flow.margin.max(PERMALINK_MARGIN * s);
        }
        let top = self.resolve(flow);
        let index = self.open_box("div.Box", x, w, top);
        let paint_at = self.items.len();
        self.record(id, Dispatch::Drawn);
        let mut head = parent.clone();
        head.font = Font::Sans;
        head.size = PERMALINK_SIZE * s;
        head.line_height = LineHeight::Factor(PERMALINK_LINE_HEIGHT);
        head.weight = 400;
        head.italic = false;
        head.color = self.pal.fg;
        head.ws = WhiteSpace::Normal;
        head.syntax.clear();
        head.background = None;
        head.decorations = Decorations::default();
        head.offset = Offset::default();
        head.block = "p";
        let [pad_y, pad_x] = PERMALINK_HEADER_PADDING.map(|v| v * s);
        let text_x = x + 1.0 + pad_x;
        let text_w = (w - 2.0 - 2.0 * pad_x).max(0.0);
        let mut y = top + 1.0 + pad_y;
        for p in lines {
            self.record(p, Dispatch::Drawn);
            let mut c = head.clone();
            if self.tree.has_class(p, "text-bold") {
                c.weight = rules::STRONG_WEIGHT;
            }
            if self.tree.has_class(p, "color-fg-muted") {
                c.color = self.pal.muted;
            }
            let mut para = Para::default();
            for &k in self.tree.children(p) {
                self.inline(k, &c, &mut para);
            }
            let laid = self.lay(&para, &c, text_w, OverflowWrap::Anywhere)?;
            self.marker_at(&laid, y, &c);
            self.paint(&laid, &para, text_x, y);
            self.record_lines("p", &laid, text_x);
            y += laid.height;
        }
        let header_h = y + pad_y + 1.0 - top;
        let mut under = vec![
            Item::Fill {
                shape: Shape {
                    rect: self.snapped(Rect {
                        x,
                        y: top,
                        w,
                        h: header_h,
                    }),
                    radii: Radii::corners(PERMALINK_RADIUS * s, PERMALINK_RADIUS * s, 0.0, 0.0),
                },
                color: self.pal.bg_muted,
            },
            Item::Fill {
                shape: Shape {
                    rect: self.snapped(Rect {
                        x,
                        y: top + header_h - 1.0,
                        w,
                        h: 1.0,
                    }),
                    radii: Radii::default(),
                },
                color: self.diff.border,
            },
        ];
        let mut code = parent.clone();
        code.font = Font::Mono;
        code.size = PERMALINK_SIZE * s;
        code.line_height = LineHeight::Factor(PERMALINK_CODE_LINE / PERMALINK_SIZE);
        code.weight = 400;
        code.italic = false;
        code.color = self.pal.fg;
        code.ws = WhiteSpace::Pre;
        code.tab = PERMALINK_TAB;
        code.syntax.clear();
        code.background = None;
        code.decorations = Decorations::default();
        code.offset = Offset::default();
        code.block = "td";
        let mut numbers = Vec::new();
        for row in &rows {
            let mut num = Para::default();
            if let Some(n) = row.number {
                let mut c = code.clone();
                c.color = self.pal.muted;
                self.text(&n.to_string(), &c, &mut num);
            }
            let laid = self.lay(&num, &code, f32::MAX, OverflowWrap::Normal)?;
            numbers.push((num, laid));
        }
        let cell = PERMALINK_CELL_PADDING * s;
        let widest = numbers
            .iter()
            .filter_map(|(_, l)| l.lines.first().map(|l| l.advance))
            .fold(0.0, f32::max);
        let num_w = (PERMALINK_NUMBER_WIDTH * s).max(widest + 2.0 * cell);
        let inner_w = (w - 2.0).max(0.0);
        let code_x = x + 1.0 + num_w + cell;
        let (room, wrap) = match self.surface {
            Surface::PullRequestDescription => {
                code.ws = WhiteSpace::PreWrap;
                let room = inner_w - num_w - 2.0 * cell;
                (room.max(0.0), OverflowWrap::Anywhere)
            }
            _ => (f32::MAX, OverflowWrap::Normal),
        };
        let most = PERMALINK_CODE_HEIGHT * s - 1.0;
        let mut tall = 0.0;
        let mut shown = Vec::new();
        for row in &rows {
            if tall >= most {
                break;
            }
            let para = self.code_para(row, &code, self.pal.fg)?;
            let laid = self.lay(&para, &code, room, wrap)?;
            let height = laid.height.max(code.line_px());
            shown.push((para, laid, tall));
            tall += height;
        }
        let table = Rect {
            x: x + 1.0,
            y: top + header_h,
            w: inner_w,
            h: tall.min(most),
        };
        let end = table.y + table.h;
        let limit = table.x + table.w;
        let mut clipped = rows.len() - shown.len();
        for ((para, laid, down), (num, nl)) in shown.into_iter().zip(numbers) {
            let y = table.y + down;
            let nw = nl.lines.first().map_or(0.0, |l| l.advance);
            self.paint(&nl, &num, table.x + num_w - cell - nw, y);
            self.record_lines("td.blob-num", &nl, table.x + num_w - cell - nw);
            let wide = laid
                .lines
                .iter()
                .any(|l| l.segments.iter().any(|g| code_x + g.x1 > limit + 0.01));
            if wide || down + laid.height > PERMALINK_CODE_HEIGHT * s + 0.01 {
                clipped += 1;
            }
            self.items.push(Item::ClipText { rect: Some(table) });
            let start = self.items.len();
            self.paint_with(&laid, &para, code_x, y, true);
            for item in &mut self.items[start..] {
                *item = clip_fill(item.clone(), table);
            }
            self.items.push(Item::ClipText { rect: None });
            self.record_lines("td", &laid, code_x);
        }
        let flush = self.surface == Surface::Issue && self.tree.parent(id) == Some(Tree::ROOT);
        let height = if flush {
            let bottom = Radii::corners(0.0, 0.0, PERMALINK_RADIUS * s, PERMALINK_RADIUS * s);
            for (h, color) in [
                (table.h + 1.0, self.diff.border),
                (table.h, self.pal.background),
            ] {
                under.push(Item::Fill {
                    shape: Shape {
                        rect: self.snapped(Rect { h, ..table }),
                        radii: bottom,
                    },
                    color,
                });
            }
            end + 2.0 - top
        } else {
            end + 1.0 - top
        };
        under.push(Item::Border {
            shape: Shape {
                rect: self.snapped(Rect {
                    x,
                    y: top,
                    w,
                    h: height,
                }),
                radii: Radii::all(PERMALINK_RADIUS * s),
            },
            width: 1.0,
            color: self.diff.border,
        });
        self.underlay(paint_at, under);
        let key = self.marks.key(id).to_string();
        for k in self.descendants(id) {
            let drawn = ["blob-num", "blob-code-inner"]
                .iter()
                .any(|c| self.tree.has_class(k, c));
            self.record(
                k,
                if drawn {
                    Dispatch::Drawn
                } else {
                    Dispatch::Consumed {
                        parent: key.clone(),
                    }
                },
            );
        }
        if clipped > 0 {
            self.clipped += clipped;
            self.warn_clipped("table");
        }
        self.geometry.blocks[index].rect.h = height;
        flow.y = top + height;
        flow.margin = if zero_bottom {
            0.0
        } else {
            PERMALINK_MARGIN * s
        };
        Ok(())
    }

    fn inline_pre(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) {
        match self.tree.node(id) {
            Node::Text(t) => {
                let t = t.clone();
                self.text(&t, ctx, para);
            }
            Node::Element { .. } => {
                if matches!(self.tree.name(id), Some("span" | "code")) {
                    self.record(id, Dispatch::Drawn);
                } else {
                    self.warn(id, WarningCode::UnsupportedElement);
                    self.record(id, Dispatch::Fallback(WarningCode::UnsupportedElement));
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
        syntax_class(self.pal, class)
    }

    fn apply_syntax(&self, c: &mut Ctx) {
        if let Some(look) = syntax_look(self.pal, &c.syntax) {
            c.color = look.color;
            if let Some(w) = look.weight {
                c.weight = w;
            }
            if look.italic {
                c.italic = true;
            }
            c.background = look.background.map(|color| InlineBackground {
                padding_x: 0.0,
                padding_y: 0.0,
                radius: 0.0,
                color,
            });
        }
        if let Some(underline) = syntax_underline(self.pal, &c.syntax) {
            c.decorations.underline = Some(underline);
            c.decorations.underline_size = c.size;
        }
    }

    fn text(&mut self, t: &str, ctx: &Ctx, para: &mut Para) {
        para.inlines.push(Inline::Text {
            text: t.to_string(),
            style: self.style(ctx),
        });
        para.deco.push(Deco {
            decorations: ctx.decorations,
            offset: ctx.offset,
        });
    }

    fn line(&self, ctx: &Ctx) -> Line {
        let style = self.style(ctx);
        let face = self
            .fonts
            .expect(self.fonts.primary(&style.family, ctx.weight, ctx.italic));
        Line {
            color: ctx.color,
            size: ctx.size,
            ascent: face.rounded_metrics(ctx.size, self.dpr > 1.0).0,
        }
    }

    fn resize_decorations(&self, ctx: &mut Ctx) {
        let line = self.line(ctx);
        ctx.decorations.resize(line, ctx.offset.relative);
    }

    fn half_x(&self, ctx: &Ctx) -> f32 {
        let style = self.style(ctx);
        let face = self
            .fonts
            .expect(self.fonts.primary(&style.family, ctx.weight, ctx.italic));
        (face.x_height * ctx.size / face.upem * 32.0).round() / 64.0
    }

    fn aligned(&self, img: NodeId, ctx: &Ctx) -> InlineBox {
        let attr = |name| self.tree.attr(img, name);
        let (align, rise) = match (attr("valign"), attr("align")) {
            (Some("top"), _) | (None, Some("top")) => (BoxAlign::LineTop, 0.0),
            (None, Some("middle")) => (BoxAlign::Middle, 0.0),
            (Some("middle"), _) | (None, Some("absmiddle" | "center")) => {
                (BoxAlign::Middle, self.half_x(ctx))
            }
            _ => (BoxAlign::Bottom, 0.0),
        };
        InlineBox {
            align,
            rise,
            ..InlineBox::default()
        }
    }

    fn within(&self, id: NodeId, tag: &str) -> bool {
        std::iter::successors(self.tree.parent(id), |&p| self.tree.parent(p))
            .any(|p| self.tree.name(p) == Some(tag))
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
            vertical_align: ctx.offset.aligned,
            inline_block: ctx.font == Font::Emoji,
        }
    }

    fn inline(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) {
        match self.tree.node(id) {
            Node::Text(t) => {
                para.pending_text = Some(para.inlines.len());
                self.text(t, ctx, para);
            }
            Node::Element { name, .. } => {
                self.inline_element(id, name, ctx, para);
                para.pending_text = None;
            }
            _ => {}
        }
    }

    fn inline_element(&mut self, id: NodeId, name: &str, ctx: &Ctx, para: &mut Para) {
        let styled = self.inline_style(id, name, ctx);
        let has_style = styled.is_some();
        let mut c = styled.unwrap_or_else(|| ctx.clone());
        if matches!(
            name,
            "strong"
                | "b"
                | "em"
                | "i"
                | "del"
                | "s"
                | "strike"
                | "ins"
                | "samp"
                | "var"
                | "code"
                | "tt"
                | "a"
                | "g-emoji"
                | "br"
                | "span"
                | "sub"
                | "sup"
        ) {
            self.record(id, Dispatch::Drawn);
        }
        match name {
            "code" | "tt" => {
                let (size, padding_x, padding_y) = if ctx.in_heading {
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
                c.offset.boxed = false;
                c.ws = WhiteSpace::BreakSpaces;
                c.tab = rules::CODE_TAB;
                c.background = Some(InlineBackground {
                    padding_x: c.size * padding_x,
                    padding_y: c.size * padding_y,
                    radius: rules::CODE_RADIUS * self.scale,
                    color: self.pal.code_background,
                });
                let t = self.tree.text_content(id);
                let last = self.tree.children(id).last().copied();
                let dot = last
                    .filter(|_| !t.is_empty())
                    .and_then(|k| Some((k, self.dot_color(k)?)));
                for k in self.descendants(id) {
                    let drawn = dot.is_some_and(|(d, _)| d == k) || !self.is_dot(k);
                    if self.tree.name(k) == Some("span") && drawn {
                        self.record(k, Dispatch::Drawn);
                    } else {
                        self.warn(k, WarningCode::UnsupportedElement);
                        self.record(k, Dispatch::Fallback(WarningCode::UnsupportedElement));
                    }
                }
                if name == "code"
                    && matches!(self.parent_name(id), Some("del" | "s" | "strike"))
                    && self.within(id, "del")
                {
                    c.decorations.code_strike = Some(self.line(&c));
                }
                if let Some(index) = para
                    .pending_text
                    .filter(|&i| t.is_empty() && i + 1 == para.inlines.len())
                {
                    para.text_before_empty_code.push(index);
                }
                self.text(&t, &c, para);
                if let Some((_, color)) = dot {
                    self.dot(color, ctx, para);
                }
                return;
            }
            "a" if self.pill(id, ctx, para) => return,
            "tool-tip" if self.tree.attr(id, "popover").is_some() => {
                self.consume(id, self.tree.parent(id).unwrap_or(Tree::ROOT));
                return;
            }
            "br" => {
                let mut b = ctx.clone();
                b.ws = WhiteSpace::Pre;
                b.background = None;
                self.text("\n", &b, para);
                return;
            }
            "span" if self.fold(id, ctx, para) => return,
            "svg" if self.is_state_icon(id) => {
                self.state_icon(id, ctx, para);
                return;
            }
            "relative-time" => {
                let date = self.tree.attr(id, "datetime").map(Instant::parse);
                let label = match (date, self.now) {
                    (Some(Ok(date)), Some(now)) => {
                        self.record(id, Dispatch::Drawn);
                        c.ws = WhiteSpace::Pre;
                        relative_label(date, now)
                    }
                    _ => {
                        self.flatten(id, WarningCode::UnsupportedElement);
                        self.tree.text_content(id)
                    }
                };
                self.text(&label, &c, para);
                return;
            }
            "kbd" if self.key(id, ctx, para) => return,
            "math-renderer" if self.formula(id, ctx, para) => return,
            "input" if self.surface != Surface::Issue && self.is_checkbox(id) => {
                self.record(id, Dispatch::Drawn);
                let side = rules::TASK_NATIVE_CHECKBOX * self.scale;
                let margin_bottom = floor64(rules::TASK_NATIVE_MARGIN_BOTTOM * ctx.size);
                let shift = (side + margin_bottom) / 2.0 - self.half_x(ctx);
                para.checks
                    .push((para.inlines.len(), self.tree.attr(id, "checked").is_some()));
                para.inlines.push(Inline::Box(InlineBox {
                    width: side,
                    height: side,
                    margin_left: rules::TASK_NATIVE_MARGIN_LEFT * ctx.size,
                    margin_right: rules::TASK_NATIVE_MARGIN_RIGHT * ctx.size,
                    margin_bottom,
                    rise: margin_bottom - shift,
                    ..InlineBox::default()
                }));
                para.deco.push(Deco {
                    decorations: Decorations::default(),
                    offset: ctx.offset,
                });
                return;
            }
            "img" => {
                let shown = self.image(id, ctx, para);
                if shown != Shown::Drawn {
                    self.flatten(id, WarningCode::MissingMedia);
                    if shown == Shown::Broken {
                        self.icon(&c, para);
                    }
                    let t = self.tree.text_content(id);
                    self.text(&t, &c, para);
                }
                return;
            }
            "themed-picture" | "picture" => {
                let img = self
                    .descendants(id)
                    .into_iter()
                    .rev()
                    .find(|&k| self.tree.name(k) == Some("img"));
                let shown = img.map_or(Shown::Absent, |img| self.image(img, ctx, para));
                if shown != Shown::Drawn {
                    self.flatten(id, WarningCode::MissingMedia);
                    if shown == Shown::Broken {
                        self.icon(&c, para);
                    }
                    let t = self.tree.text_content(id);
                    if !t.is_empty() {
                        self.text(&t, &c, para);
                    }
                    return;
                }
                if !matches!(
                    ctx.cell,
                    Some(CellPass::Headers | CellPass::Validate { .. })
                ) {
                    for k in self.descendants(id) {
                        self.record(k, Dispatch::Drawn);
                    }
                    self.record(id, Dispatch::Drawn);
                }
                return;
            }
            _ if has_style => {}
            _ => {
                let media = matches!(name, "img" | "picture");
                self.flatten(
                    id,
                    if media {
                        WarningCode::MissingMedia
                    } else {
                        WarningCode::UnsupportedElement
                    },
                );
                let t = self.tree.text_content(id);
                if !t.is_empty() || !self.tree.children(id).is_empty() {
                    self.text(&t, &c, para);
                }
                return;
            }
        }
        let reference = name == "a" && self.tree.attr(id, "data-footnote-ref").is_some();
        if reference {
            self.generated("[", &c, para);
        }
        self.phrase(id, &c, para);
        if reference {
            self.generated("]", &c, para);
        }
    }

    fn inline_style(&self, id: NodeId, name: &str, ctx: &Ctx) -> Option<Ctx> {
        let mut c = ctx.clone();
        match name {
            "strong" | "b" => c.weight = rules::STRONG_WEIGHT,
            "em" | "i" | "var" => c.italic = true,
            "samp" => {
                c.font = Font::Mono;
                c.size = ctx.size * rules::CODE_SIZE;
                c.em = ctx.em * rules::CODE_SIZE;
            }
            "del" | "s" | "strike" => c.decorations.strike = Some(self.line(ctx)),
            "ins" => {
                c.decorations.inserted = Some(Underline {
                    color: ctx.color,
                    auto: ctx.decorations.underline.is_none(),
                });
                c.decorations.inserted_size = ctx.size;
                c.decorations.inserted_relative = ctx.offset.relative;
            }
            "a" => {
                if self.tree.attr(id, "href").is_some() {
                    c.color = self.pal.accent;
                }
                let mentions = ["user-mention", "team-mention"];
                if mentions.iter().any(|class| self.tree.has_class(id, class)) {
                    c.color = self.pal.fg;
                    c.weight = rules::MENTION_WEIGHT;
                    c.ws = WhiteSpace::NoWrap;
                }
                if self.tree.has_class(id, "commit-link") {
                    c.weight = 400;
                }
                if self.tree.has_class(id, "commit-tease-sha") {
                    c.color = self.pal.fg;
                    c.font = Font::Mono;
                    c.size = (f64::from(ctx.size) * PERMALINK_SHA_SIZE) as f32;
                }
                c.decorations.underline = Some(Underline {
                    color: c.color,
                    auto: false,
                });
                c.decorations.underline_size = c.size;
                c.decorations.underline_relative = ctx.offset.relative;
            }
            "g-emoji" => {
                c.font = Font::Emoji;
                c.italic = false;
                c.size = ctx.size * rules::EMOJI_SIZE;
                c.line_height = LineHeight::Factor(1.0);
                c.offset.aligned =
                    ctx.offset.aligned + floor64(-rules::EMOJI_VERTICAL_ALIGN * c.size);
                c.decorations = Decorations::default();
            }
            "span" => {
                if self.tree.has_class(id, "issue-keyword") {
                    c.decorations.dotted_border = Some(self.pal.table_border);
                }
                if self.surface != Surface::Issue {
                    if self.tree.has_class(id, "reference") {
                        c.weight = rules::STRONG_WEIGHT;
                    }
                    if self.tree.has_class(id, "issue-shorthand") {
                        c.weight = 400;
                        c.color = self.pal.muted;
                    }
                }
            }
            "sub" | "sup" => {
                c.size = ctx.size * SCRIPT_SIZE;
                c.em = ctx.em * SCRIPT_SIZE;
                c.line_height = LineHeight::Factor(0.0);
                c.offset.relative += if name == "sub" {
                    floor64(SUB_BOTTOM * c.size)
                } else {
                    -floor64(SUP_TOP * c.size)
                };
            }
            _ => return None,
        }
        c.offset.boxed |= self.has_box(id, name);
        Some(c)
    }

    fn has_box(&self, id: NodeId, name: &str) -> bool {
        matches!(name, "sub" | "sup")
            || self.tree.has_class(id, "issue-keyword")
            || self.tree.children(id).iter().any(|&k| {
                matches!(
                    self.tree.name(k),
                    Some("img" | "kbd" | "g-emoji" | "code" | "tt" | "samp" | "sub" | "sup")
                )
            })
    }

    fn phrase(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) {
        for &k in self.tree.children(id) {
            if self.is_block(k) {
                self.flatten(k, WarningCode::UnsupportedElement);
                let t = self.tree.text_content(k);
                self.text(&t, ctx, para);
            } else {
                self.inline(k, ctx, para);
            }
        }
    }

    fn video_parts(&self, id: NodeId) -> Option<(NodeId, Option<NodeId>)> {
        if self.marks.key(id) != markup::VIDEO {
            return None;
        }
        let named = |name| {
            let kids = self.tree.children(id).iter().copied();
            kids.into_iter().find(|&k| self.tree.name(k) == Some(name))
        };
        Some((named("summary")?, named("video")))
    }

    fn video_title(&mut self, title: NodeId, ctx: &Ctx) -> Para {
        let s = self.scale;
        let style = self.style(ctx);
        let face = self.fonts.primary(&style.family, ctx.weight, ctx.italic);
        let (_, descent) = self
            .fonts
            .expect(face)
            .rounded_metrics(ctx.size, self.dpr > 1.0);
        let mut para = Para::default();
        let place = |para: &mut Para, ornament: Ornament, b: InlineBox| {
            para.ornaments.push((para.inlines.len(), ornament));
            para.inlines.push(Inline::Box(b));
            para.deco.push(Deco {
                decorations: Decorations::default(),
                offset: ctx.offset,
            });
        };
        let icon = Ornament::Icon(vec![octicon::DEVICE_CAMERA_VIDEO], ctx.color);
        place(
            &mut para,
            icon,
            InlineBox {
                width: OCTICON_BOX * s,
                height: OCTICON_BOX * s,
                rise: -descent,
                ..InlineBox::default()
            },
        );
        self.text(" ", ctx, &mut para);
        let named = Ctx {
            background: Some(InlineBackground {
                padding_x: VIDEO_NAME_MARGIN * s,
                padding_y: 0.0,
                radius: 0.0,
                color: Rgba::TRANSPARENT,
            }),
            ..ctx.clone()
        };
        let kids = self.tree.children(title);
        let name = kids.iter().find(|&&k| self.tree.name(k) == Some("span"));
        let name = name.map_or_else(String::new, |&k| self.tree.text_content(k));
        self.text(&name, &named, &mut para);
        self.text(" ", ctx, &mut para);
        place(
            &mut para,
            Ornament::Caret(ctx.color),
            InlineBox {
                width: 2.0 * VIDEO_CARET * s,
                height: VIDEO_CARET * s,
                align: BoxAlign::Middle,
                rise: self.half_x(ctx),
                ..InlineBox::default()
            },
        );
        para
    }

    fn video(
        &mut self,
        id: NodeId,
        ctx: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        zero_bottom: bool,
    ) -> Result<(), MarkdownError> {
        let Some((title, video)) = self.video_parts(id) else {
            return self.fallback(id, ctx, x, w, flow);
        };
        let s = self.scale;
        let border = VIDEO_BORDER * s;
        let (pad_x, pad_y) = (VIDEO_TITLE_PADDING_X * s, VIDEO_TITLE_PADDING_Y * s);
        let (inner_x, inner_w) = (x + border, (w - 2.0 * border).max(0.0));
        let top = self.resolve(flow);
        let index = self.open_box("details", x, w, top);
        self.record(id, Dispatch::Drawn);
        self.consume(title, id);
        let frame_at = self.items.len();
        let para = self.video_title(title, ctx);
        let room = (inner_w - 2.0 * pad_x).max(0.0);
        let mut laid = self.lay(&para, ctx, room, OverflowWrap::Anywhere)?;
        align_lines(&mut laid, ctx.align, room);
        let (text_x, text_y) = (inner_x + pad_x, top + border + pad_y);
        self.marker_at(&laid, text_y, ctx);
        self.paint(&laid, &para, text_x, text_y);
        self.record_lines("summary", &laid, text_x);
        let mut y = text_y + laid.height + pad_y;
        if self.tree.attr(id, "open").is_some() {
            let area = Rect {
                x: inner_x,
                y,
                w: inner_w.min(VIDEO_WIDTH * s),
                h: VIDEO_HEIGHT * s,
            };
            let code = WarningCode::MissingMedia;
            let element = "video".to_string();
            self.warnings.insert(Warning { code, element });
            if let Some(video) = video {
                self.record(video, Dispatch::Fallback(code));
            }
            self.video_area(area, ctx)?;
            y += area.h;
        } else if let Some(video) = video {
            self.record(video, Dispatch::Hidden);
        }
        let height = y + border - top;
        let shape = Shape {
            rect: self.snapped(Rect {
                x,
                y: top,
                w,
                h: height,
            }),
            radii: Radii::all(VIDEO_RADIUS * s),
        };
        self.items.insert(
            frame_at,
            Item::Border {
                shape,
                width: border.floor().max(1.0),
                color: self.pal.table_border,
            },
        );
        self.geometry.blocks[index].rect.h = height;
        flow.y = top + height;
        flow.margin = if zero_bottom {
            0.0
        } else {
            rules::PARAGRAPH_MARGIN * s
        };
        Ok(())
    }

    fn video_area(&mut self, area: Rect, ctx: &Ctx) -> Result<(), MarkdownError> {
        let s = self.scale;
        let rect = self.snapped(area);
        let radius = VIDEO_RADIUS * s;
        let clip = Shape {
            rect,
            radii: Radii::corners(0.0, 0.0, radius, radius),
        };
        let gray = |v: f32| {
            let v = v.round() as u8;
            Rgba {
                r: v,
                g: v,
                b: v,
                a: 255,
            }
        };
        self.items.push(Item::Fill {
            shape: clip,
            color: gray(VIDEO_SHADE[0]),
        });
        let step = VIDEO_SHADE_STEP / VIDEO_SHADE_STRIPS as f32;
        for (i, pair) in VIDEO_SHADE.windows(2).enumerate() {
            for j in 0..VIDEO_SHADE_STRIPS {
                let at = VIDEO_SHADE_TOP + VIDEO_SHADE_STEP * i as f32 + step * j as f32;
                let part = (j as f32 + 0.5) / VIDEO_SHADE_STRIPS as f32;
                let strip = Shape {
                    rect: Rect {
                        y: rect.y + at * s,
                        h: step * s,
                        ..rect
                    },
                    radii: Radii::default(),
                };
                self.items.push(Item::ClippedFill {
                    shape: strip,
                    clip,
                    color: gray(pair[0] + (pair[1] - pair[0]) * part),
                });
            }
        }
        let line = Shape {
            rect: Rect {
                h: (VIDEO_BORDER * s).floor().max(1.0),
                ..rect
            },
            radii: Radii::default(),
        };
        self.items.push(Item::Fill {
            shape: line,
            color: self.pal.table_border,
        });
        let point = |[px, py]: [f32; 2]| [rect.x + px * s, rect.y + py * s];
        self.items.push(Item::Polygons {
            polygons: vec![VIDEO_PLAY.map(point).to_vec()],
            color: Rgba::WHITE,
        });
        let round = |r: Rect| Shape {
            rect: r,
            radii: Radii::all(r.h / 2.0),
        };
        for middle in VIDEO_MENU {
            let side = 2.0 * VIDEO_MENU_RADIUS * s;
            let dot = Rect {
                x: rect.x + rect.w - VIDEO_MENU_RIGHT * s - side / 2.0,
                y: rect.y + middle * s - side / 2.0,
                w: side,
                h: side,
            };
            self.items.push(Item::Fill {
                shape: round(dot),
                color: Rgba::WHITE,
            });
        }
        let track = Rect {
            x: rect.x + VIDEO_TRACK_MARGIN * s,
            y: rect.y + VIDEO_TRACK_TOP * s,
            w: (rect.w - 2.0 * VIDEO_TRACK_MARGIN * s).max(0.0),
            h: VIDEO_TRACK_HEIGHT * s,
        };
        self.items.push(Item::Fill {
            shape: round(track),
            color: Rgba {
                a: VIDEO_TRACK_ALPHA,
                ..Rgba::WHITE
            },
        });
        if rect.w >= VIDEO_TIME_ROOM * s {
            let root = Ctx::root(self.pal, rules::BASE_SIZE * s, 1.0);
            let time = Ctx {
                color: Rgba::WHITE,
                block: ctx.block,
                ..root
            };
            let mut para = Para::default();
            self.text("0:00", &time, &mut para);
            let laid = self.lay(&para, &time, UNBOUNDED, OverflowWrap::Normal)?;
            let baseline = laid.lines.first().map_or(0.0, |l| l.baseline);
            let y = area.y + VIDEO_TIME_BASELINE * s - baseline;
            self.paint(&laid, &para, area.x + VIDEO_TIME_X * s, y);
        }
        Ok(())
    }

    fn pill_look(&self, id: NodeId) -> Option<PillLook> {
        let style = markup::declarations(self.tree.attr(id, "style")?);
        let value = |name: &str| -> Option<f64> {
            let (_, v) = style.iter().find(|(p, _)| p == name)?;
            v.parse().ok()
        };
        let [r, g, b] = [
            value("--label-r")?,
            value("--label-g")?,
            value("--label-b")?,
        ];
        let [h, s, l] = [
            value("--label-h")?,
            value("--label-s")?,
            value("--label-l")?,
        ];
        let hsl =
            |h: f64, s: f64, l: f64, a: f64| css_color(&format!("hsla({h}, {s}%, {l}%, {a})"));
        let fill = |a: f64| css_color(&format!("rgba({r}, {g}, {b}, {a})"));
        let lightness = (r * 0.2126 + g * 0.7152 + b * 0.0722) / 255.0;
        if self.theme == Theme::Dark {
            let lighter = l + ((PILL_DARK_THRESHOLD - lightness) * 100.0).max(0.0);
            return Some(PillLook {
                text: hsl(h, s, lighter, 1.0)?,
                fill: fill(PILL_DARK_FILL)?,
                border: hsl(h, s, lighter, PILL_DARK_BORDER)?,
            });
        }
        let light_text = lightness <= PILL_LIGHT_THRESHOLD;
        let border = ((lightness - PILL_BORDER_THRESHOLD) * 100.0).clamp(0.0, 1.0);
        Some(PillLook {
            text: hsl(0.0, 0.0, if light_text { 100.0 } else { 0.0 }, 1.0)?,
            fill: fill(1.0)?,
            border: hsl(h, s, l - PILL_BORDER_DARKER, border)?,
        })
    }

    fn fold(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) -> bool {
        if self.marks.key(id) != markup::MAIL_FOLD {
            return false;
        }
        let &[link] = self.elements(id).as_slice() else {
            return false;
        };
        if self.tree.name(link) != Some("a") || !self.elements(link).is_empty() {
            return false;
        }
        let s = self.scale;
        let inside = Ctx {
            size: FOLD_SIZE * s,
            line_height: LineHeight::Px(FOLD_LINE * s),
            weight: rules::STRONG_WEIGHT,
            ws: WhiteSpace::NoWrap,
            ..ctx.clone()
        };
        let mut dots = Para::default();
        self.phrase(link, &inside, &mut dots);
        let Ok(laid) = self.lay(&dots, &inside, UNBOUNDED, OverflowWrap::Normal) else {
            return false;
        };
        let advance = laid.lines.first().map_or(0.0, |line| line.advance);
        self.record(link, Dispatch::Drawn);
        let frame = Rect {
            x: -FOLD_PADDING * s,
            y: 0.0,
            w: advance + 2.0 * FOLD_PADDING * s,
            h: FOLD_HEIGHT * s,
        };
        para.inlines.push(Inline::Box(InlineBox {
            width: frame.w,
            height: frame.h,
            align: BoxAlign::Middle,
            rise: self.half_x(ctx),
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: ctx.offset,
        });
        let pill = Ornament::Pill(Box::new(Pill {
            para: dots,
            laid,
            frame,
            radius: FOLD_RADIUS * s,
            look: PillLook {
                text: ctx.color,
                fill: self.pal.code_background,
                border: Rgba::TRANSPARENT,
            },
        }));
        para.ornaments.push((para.inlines.len() - 1, pill));
        true
    }

    fn pill(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) -> bool {
        if self.marks.key(id) != markup::LABEL {
            return false;
        }
        let Some(look) = self.pill_look(id) else {
            return false;
        };
        let s = self.scale;
        let inside = Ctx {
            size: ctx.size * PILL_SIZE,
            line_height: LineHeight::Px(PILL_LINE * s),
            weight: PILL_WEIGHT,
            color: look.text,
            ws: WhiteSpace::NoWrap,
            background: None,
            offset: Offset::default(),
            decorations: Decorations {
                underline: Some(Underline {
                    color: look.text,
                    auto: false,
                }),
                ..Decorations::default()
            },
            ..ctx.clone()
        };
        let mut label = Para::default();
        if para.ends_in_a_word() {
            label.inlines.push(Inline::Box(InlineBox::default()));
            label.deco.push(Deco {
                decorations: Decorations::default(),
                offset: Offset::default(),
            });
        }
        self.phrase(id, &inside, &mut label);
        let Ok(mut laid) = self.lay(&label, &inside, UNBOUNDED, OverflowWrap::Normal) else {
            return false;
        };
        let Some(line) = laid.lines.first() else {
            return false;
        };
        let (baseline, advance) = (line.baseline, line.advance);
        let style = self.style(&inside);
        let face = self
            .fonts
            .primary(&style.family, inside.weight, inside.italic);
        let metrics = self
            .fonts
            .expect(face)
            .rounded_metrics(inside.size, self.dpr > 1.0);
        let (ascent, descent) = metrics;
        let border = PILL_BORDER * s;
        let [pad_x, pad_y] = [PILL_PADDING_X, PILL_PADDING_Y].map(|em| floor64(em * inside.size));
        let above = ascent + pad_y + border;
        laid.put_in_box(above);
        let frame = Rect {
            x: -(pad_x + border),
            y: baseline - above,
            w: advance + 2.0 * (pad_x + border),
            h: above + descent + pad_y + border,
        };
        let below = laid.height - baseline;
        self.record(id, Dispatch::Drawn);
        para.inlines.push(Inline::Box(InlineBox {
            width: frame.w,
            height: laid.height,
            rise: -below,
            breaks_like_letter: true,
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: ctx.offset,
        });
        let pill = Ornament::Pill(Box::new(Pill {
            para: label,
            laid,
            frame,
            radius: PILL_RADIUS * inside.size,
            look,
        }));
        para.ornaments.push((para.inlines.len() - 1, pill));
        true
    }

    fn paint_pill(&mut self, pill: &Pill, x: f32, y: f32) {
        let rect = self.snapped(Rect {
            x,
            y: y + pill.frame.y,
            ..pill.frame
        });
        let shape = Shape {
            rect,
            radii: Radii::all(pill.radius.min(rect.w / 2.0).min(rect.h / 2.0)),
        };
        self.items.push(Item::Fill {
            shape,
            color: pill.look.fill,
        });
        if pill.look.border.a > 0 {
            self.items.push(Item::Border {
                shape,
                width: (PILL_BORDER * self.scale).floor().max(1.0),
                color: pill.look.border,
            });
        }
        self.paint(&pill.laid, &pill.para, x - pill.frame.x, y);
    }

    fn is_dot(&self, id: NodeId) -> bool {
        self.marks.key(id) == markup::DOT
    }

    fn dot_color(&self, id: NodeId) -> Option<Rgba> {
        let style = self.tree.attr(id, "style").filter(|_| self.is_dot(id))?;
        let color = markup::declarations(style)
            .into_iter()
            .find(|(p, _)| p == "background-color");
        css_color(&color?.1)
    }

    fn dot(&self, color: Rgba, ctx: &Ctx, para: &mut Para) {
        para.ornaments
            .push((para.inlines.len(), Ornament::Dot(color)));
        para.inlines.push(Inline::Box(InlineBox {
            width: DOT_SIDE * self.scale,
            height: DOT_SIDE * self.scale,
            margin_left: DOT_GAP * self.scale,
            ends_background: true,
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: ctx.offset,
        });
    }

    fn paint_ornament(&mut self, ornament: &Ornament, at: Rect) {
        let rect = self.snapped(at);
        match ornament {
            Ornament::Pill(pill) => self.paint_pill(pill, at.x, at.y),
            Ornament::Caret(color) => self.items.push(Item::Polygons {
                polygons: vec![vec![
                    [rect.x, rect.y],
                    [rect.x + rect.w, rect.y],
                    [rect.x + rect.w / 2.0, rect.y + rect.h],
                ]],
                color: *color,
            }),
            Ornament::Icon(paths, color) => {
                self.items.extend(paths.iter().map(|d| Item::Polygons {
                    polygons: octicon::polygons(d, rect.w / OCTICON_BOX, rect.x, rect.y, self.dpr),
                    color: *color,
                }));
            }
            Ornament::Dot(color) => {
                let shape = Shape {
                    rect,
                    radii: Radii::all(DOT_SIDE * self.scale / 2.0),
                };
                self.items.extend([
                    Item::Fill {
                        shape,
                        color: *color,
                    },
                    Item::Border {
                        shape,
                        width: (DOT_BORDER * self.scale).floor().max(1.0),
                        color: self.pal.heading_border,
                    },
                ]);
            }
        }
    }

    fn key(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) -> bool {
        let around = std::iter::successors(self.tree.parent(id), |&p| self.tree.parent(p));
        if around.filter(|&p| self.tree.name(p) == Some("kbd")).count() >= KEY_DEPTH {
            return false;
        }
        let inside = Ctx {
            font: Font::Mono,
            size: KEY_SIZE * self.scale,
            line_height: LineHeight::Px(KEY_LINE * self.scale),
            weight: 400,
            italic: false,
            color: self.pal.fg,
            background: None,
            decorations: Decorations::default(),
            offset: Offset::default(),
            avail: (ctx.avail - 2.0 * self.key_inset()).max(0.0),
            align: self.text_align(id).unwrap_or(ctx.align),
            ..ctx.clone()
        };
        let mut label = Para::default();
        self.phrase(id, &inside, &mut label);
        let Ok((least, width)) = self.para_widths(&label, &inside) else {
            return false;
        };
        let Ok(mut natural) = self.lay(&label, &inside, width, OverflowWrap::Normal) else {
            return false;
        };
        align_lines(&mut natural, inside.align, width);
        self.record(id, Dispatch::Drawn);
        para.keys.push(Key {
            at: para.inlines.len(),
            framed: true,
            para: label,
            ctx: inside,
            natural: (natural, width),
            least,
        });
        para.inlines.push(Inline::Box(InlineBox {
            align: BoxAlign::Middle,
            rise: self.half_x(ctx),
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: ctx.offset,
        });
        true
    }

    fn key_inset(&self) -> f32 {
        (KEY_PADDING + KEY_BORDER) * self.scale
    }

    fn inset(&self, key: &Key) -> f32 {
        if key.framed {
            self.key_inset()
        } else {
            0.0
        }
    }

    fn formula(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) -> bool {
        let inside = Ctx {
            background: None,
            decorations: Decorations::default(),
            offset: Offset::default(),
            ..ctx.clone()
        };
        let mut label = Para::default();
        self.text(&self.tree.text_content(id), &inside, &mut label);
        let Ok((least, width)) = self.para_widths(&label, &inside) else {
            return false;
        };
        let Ok(natural) = self.lay(&label, &inside, width, OverflowWrap::Normal) else {
            return false;
        };
        if natural.lines.is_empty() {
            return false;
        }
        self.flatten(id, WarningCode::UnsupportedElement);
        para.keys.push(Key {
            at: para.inlines.len(),
            framed: false,
            para: label,
            ctx: inside,
            natural: (natural, width),
            least,
        });
        para.inlines.push(Inline::Box(InlineBox {
            holds_text: true,
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: ctx.offset,
        });
        true
    }

    fn key_label<'k>(
        &self,
        key: &'k Key,
        room: f32,
        wrap: OverflowWrap,
    ) -> Result<(Cow<'k, TextLayout>, f32), MarkdownError> {
        let (natural, width) = &key.natural;
        let room = match wrap {
            OverflowWrap::Normal => room.max(key.least),
            OverflowWrap::Anywhere => room.max(0.0),
        };
        if *width <= room {
            return Ok((Cow::Borrowed(natural), *width));
        }
        let mut laid = self.lay(&key.para, &key.ctx, room, wrap)?;
        align_lines(&mut laid, key.ctx.align, room);
        Ok((Cow::Owned(laid), room))
    }

    fn paint_key(&mut self, key: &Key, b: &PlacedBox, x: f32, y: f32) {
        if !key.framed {
            if let Ok((label, _)) = self.key_label(key, b.width, OverflowWrap::Anywhere) {
                self.paint(&label, &key.para, x, y);
            }
            return;
        }
        let frame = self.snapped(Rect {
            x,
            y,
            w: b.width,
            h: b.height,
        });
        let line = (KEY_BORDER * self.scale).floor().max(1.0);
        let radius = KEY_RADIUS * self.scale;
        let outer = Shape {
            rect: frame,
            radii: Radii::all(radius),
        };
        let inner = Shape {
            rect: Rect {
                x: frame.x + line,
                y: frame.y + line,
                w: frame.w - 2.0 * line,
                h: frame.h - 2.0 * line,
            },
            radii: Radii::all(radius - line),
        };
        let (background, color) = (self.pal.bg_muted, self.pal.heading_border);
        self.items.extend([
            Item::Fill {
                shape: outer,
                color: background,
            },
            Item::Fill {
                shape: inner,
                color,
            },
            Item::ClippedFill {
                shape: Shape {
                    rect: Rect {
                        y: inner.rect.y - line,
                        ..inner.rect
                    },
                    ..inner
                },
                clip: inner,
                color: background,
            },
            Item::Border {
                shape: outer,
                width: line,
                color,
            },
        ]);
        let inset = self.key_inset();
        if let Ok((label, _)) = self.key_label(key, b.width - 2.0 * inset, OverflowWrap::Anywhere) {
            self.paint(&label, &key.para, x + inset, y + inset);
        }
    }

    fn generated(&mut self, t: &str, ctx: &Ctx, para: &mut Para) {
        para.generated.push(para.inlines.len());
        self.text(t, ctx, para);
    }

    fn source(&self, img: NodeId) -> Option<&'a str> {
        let tree = self.tree;
        let want = match self.theme {
            Theme::Light => "(prefers-color-scheme: light)",
            Theme::Dark => "(prefers-color-scheme: dark)",
        };
        tree.parent(img)
            .filter(|&p| tree.name(p) == Some("picture"))
            .and_then(|p| {
                tree.children(p).iter().copied().find(|&k| {
                    tree.name(k) == Some("source")
                        && tree.attr(k, "media").map(str::trim) == Some(want)
                })
            })
            .and_then(|k| tree.attr(k, "srcset"))
            .and_then(|s| s.split_ascii_whitespace().next())
            .or_else(|| tree.attr(img, "src"))
    }

    fn image_size(&self, id: NodeId, avail: f32, natural: Intrinsic, em: f32) -> (f32, f32) {
        let placed = self.image_box(id, avail, natural, em, Align::Left);
        (placed.width, placed.height)
    }

    fn image_box(
        &self,
        id: NodeId,
        avail: f32,
        natural: Intrinsic,
        em: f32,
        align: Align,
    ) -> InlineBox {
        let Some(player) = self.player(id) else {
            let (width, height) = self.sized(id, self.dimension(id, "width"), avail, natural, em);
            return InlineBox {
                width,
                height,
                ..InlineBox::default()
            };
        };
        let style = self
            .styled(id, "width")
            .and_then(|v| markup::css_length(&v));
        let room = match player {
            Some(Length::Px(v)) => floor64(v * self.scale),
            Some(Length::Percent(v)) if avail.is_finite() => floor64(avail * v / 100.0),
            _ => {
                let own = style.filter(|width| !matches!(width, Length::Percent(_)));
                self.sized(id, own, f32::INFINITY, natural, em).0
            }
        };
        let room = room.min(avail);
        let share = style.unwrap_or(Length::Percent(100.0));
        let (width, height) = self.sized(id, Some(share), room, natural, em);
        let beside = (room - width).max(0.0);
        let margin_left = match align {
            Align::Left => 0.0,
            Align::Center => floor64(beside / 2.0),
            Align::Right => beside,
        };
        InlineBox {
            width,
            height,
            margin_left,
            margin_right: beside - margin_left,
            ..InlineBox::default()
        }
    }

    fn sized(
        &self,
        id: NodeId,
        width: Option<Length>,
        avail: f32,
        natural: Intrinsic,
        em: f32,
    ) -> (f32, f32) {
        let style = markup::declarations(self.tree.attr(id, "style").unwrap_or_default());
        let decl = |prop: &str| {
            style
                .iter()
                .find(|(p, _)| p == prop)
                .map(|(_, v)| v.as_str())
        };
        let max_height = decl("max-height")
            .and_then(|v| v.strip_suffix("px"))
            .and_then(|v| v.trim().parse::<f32>().ok())
            .map(|v| v * self.scale);
        let (nw, nh) = natural.size(avail);
        let declared = decl("aspect-ratio").and_then(markup::ratio);
        let ratio = declared.or(natural.ratio);
        let own = |length: f32| round64(length * self.scale);
        let share = |length: f32, to: f64, from: f64| {
            ((f64::from(length) * to / from * 64.0).floor() / 64.0) as f32
        };
        let wide = |h: f32| ratio.map_or(own(nw), |(across, down)| share(h, across, down));
        let tall = |w: f32| ratio.map_or(own(nh), |(across, down)| share(w, down, across));
        let width = match width {
            Some(Length::Px(v)) => Some(floor64(v * self.scale)),
            Some(Length::Percent(v)) if avail.is_finite() => Some(floor64(avail * v / 100.0)),
            Some(Length::Em(v)) => Some(floor64(v * em)),
            _ => None,
        };
        let height = match self.dimension(id, "height") {
            Some(Length::Px(v)) => Some(floor64(v * self.scale)),
            Some(Length::Em(v)) => Some(floor64(v * em)),
            _ => None,
        };
        let mut w = match (width, height, natural.width, natural.height) {
            (Some(w), ..) => w,
            (None, Some(h), ..) => wide(h),
            (None, None, None, Some(_)) => wide(own(nh)),
            (None, None, None, None) if ratio.is_some() => avail,
            _ => own(nw),
        };
        if self.shrinks(id) {
            w = w.min(avail);
        }
        let mut h = height.unwrap_or_else(|| tall(w));
        if width.is_none() && height.is_none() && ratio.is_some() {
            w = wide(h);
        }
        if let Some(m) = max_height.filter(|&m| h > m) {
            h = floor64(m);
            if width.is_none() && ratio.is_some() {
                w = wide(h);
            }
        }
        (w, h)
    }

    fn dimension(&self, id: NodeId, name: &str) -> Option<Length> {
        match self.styled(id, name) {
            Some(value) => markup::css_length(&value),
            None => self.tree.attr(id, name).and_then(markup::length),
        }
    }

    fn styled(&self, id: NodeId, name: &str) -> Option<String> {
        let style = markup::declarations(self.tree.attr(id, "style").unwrap_or_default());
        let mut named = style.into_iter().filter(|(prop, _)| prop == name);
        named.next().map(|(_, value)| value)
    }

    fn player(&self, img: NodeId) -> Option<Option<Length>> {
        self.tree.attr(img, "data-animated-image")?;
        Some(self.tree.attr(img, "width").and_then(markup::player_width))
    }

    fn is_rigid(&self, img: NodeId) -> bool {
        matches!(self.player(img), Some(Some(Length::Px(_))))
    }

    fn is_share(&self, img: NodeId) -> bool {
        let width = self
            .player(img)
            .unwrap_or_else(|| self.dimension(img, "width"));
        matches!(width, Some(Length::Percent(_)))
    }

    fn shrinks(&self, img: NodeId) -> bool {
        let style = self.tree.attr(img, "style").unwrap_or_default();
        let limited = |(prop, value): (String, String)| prop == "max-width" && value == "100%";
        self.parent_name(img) == Some("picture")
            || markup::declarations(style).into_iter().any(limited)
    }

    fn broken(&self, id: NodeId) -> Shown {
        let sized = |name| self.tree.attr(id, name).is_some() || self.dimension(id, name).is_some();
        if sized("width") || sized("height") {
            Shown::Absent
        } else {
            Shown::Broken
        }
    }

    fn icon(&mut self, ctx: &Ctx, para: &mut Para) {
        static ICON: OnceLock<Arc<Bitmap>> = OnceLock::new();
        let bitmap = ICON.get_or_init(|| {
            let png = include_bytes!("../../../../assets/chromium/broken-image.png");
            Arc::new(decode_image(png, &Limits::default()).expect("the broken-image icon decodes"))
        });
        let side = BROKEN_IMAGE_ICON * self.scale;
        let style = self.style(ctx);
        let face = self
            .fonts
            .expect(self.fonts.primary(&style.family, ctx.weight, ctx.italic));
        let (ascent, descent) = face.rounded_metrics(ctx.size, self.dpr > 1.0);
        let above = ascent + ((ctx.line_px() - ascent - descent) / 2.0).floor();
        para.images.push(Picture {
            at: para.inlines.len(),
            bitmap: bitmap.clone(),
            source: None,
            frame: Frame::default(),
            cell: None,
        });
        para.inlines.push(Inline::Box(InlineBox {
            width: side,
            height: side,
            rise: above - side,
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: ctx.offset,
        });
    }

    fn is_state_icon(&self, id: NodeId) -> bool {
        self.tree
            .parent(id)
            .is_some_and(|p| self.tree.has_class(p, "reference"))
    }

    fn state_icon(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) {
        self.consume(id, self.tree.parent(id).unwrap_or(Tree::ROOT));
        let alert = |class: &str| {
            let found = self.pal.alerts.iter().find(|a| a.class == class);
            found.map_or(ctx.color, |a| a.title)
        };
        let color = if self.tree.has_class(id, "fgColor-open") {
            alert("markdown-alert-tip")
        } else if self.tree.has_class(id, "fgColor-done") {
            alert("markdown-alert-important")
        } else if self.tree.has_class(id, "fgColor-closed") {
            alert("markdown-alert-caution")
        } else {
            self.pal.muted
        };
        let paths = self
            .descendants(id)
            .into_iter()
            .filter_map(|p| self.tree.attr(p, "d"))
            .filter_map(|d| octicon::IN_BODIES.into_iter().find(|&known| known == d))
            .collect();
        let style = self.style(ctx);
        let face = self
            .fonts
            .expect(self.fonts.primary(&style.family, ctx.weight, ctx.italic));
        let (_, descent) = face.rounded_metrics(ctx.size, self.dpr > 1.0);
        let side = OCTICON_BOX * self.scale;
        let icon = Ornament::Icon(paths, color);
        para.ornaments.push((para.inlines.len(), icon));
        para.inlines.push(Inline::Box(InlineBox {
            width: side,
            height: side,
            margin_right: STATE_ICON_GAP * self.scale,
            rise: -descent,
            glued: self.surface != Surface::Issue,
            ..InlineBox::default()
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: ctx.offset,
        });
    }

    fn charge(&mut self, vector: bool, cost: u64) -> Result<(), Failed> {
        let max = self.limits.max_decoding(vector) - self.reservations.bytes.decoding(vector);
        let spent = self.spent.decoding(vector).saturating_add(cost);
        if spent > max {
            return Err(Failed::Absent);
        }
        *self.spent.decoding_mut(vector) = spent;
        Ok(())
    }

    fn file_name(&self, img: NodeId, url: &'a str) -> &'a str {
        let own = self.tree.attr(img, "src") == Some(url);
        let canonical = self.tree.attr(img, "data-canonical-src");
        let named = canonical.filter(|_| own).unwrap_or(url);
        let path = named.split(['?', '#']).next().unwrap_or(named);
        let name = path.rsplit('/').next().unwrap_or(path);
        match name.len() {
            1..=LONGEST_FILE_NAME => name,
            _ => "svg",
        }
    }

    fn header(&mut self, id: NodeId, url: &'a str, bytes: &[u8]) -> Result<Natural, Failed> {
        if !is_svg(bytes) {
            return Ok(Natural::Raster(media_info(bytes, self.limits)?));
        }
        self.charge(true, bytes.len() as u64 * SVG_BYTE_WORK)?;
        let left = self.work_left();
        let mut work = left;
        let natural = Svg::measure(self.fonts, bytes, &self.limits.media(), &mut work);
        self.spent.work += left - work;
        if let Err(ImageError::Corrupt(reason)) = &natural {
            let found = format!("{}: {reason}", self.file_name(id, url));
            self.warnings.insert(Warning {
                code: WarningCode::InvalidSvg,
                element: found.replace(char::is_control, "\u{fffd}"),
            });
        }
        Ok(Natural::Vector(natural?))
    }

    fn work_left(&self) -> u64 {
        (self.limits.max_media_work - self.reservations.bytes.work).saturating_sub(self.spent.work)
    }

    fn vector(&mut self, url: &str, size: (f32, f32), target: Size) -> Option<Arc<Bitmap>> {
        let place = Place {
            size,
            target,
            limits: self.limits.media(),
            work: self.work_left(),
            dark: self.theme == Theme::Dark,
        };
        let drawing = self.media.vector(url, self.fonts, place);
        self.spent.work += drawing.outcome.spent;
        self.warnings
            .extend(drawing.outcome.missing.into_iter().map(|prop| Warning {
                code: WarningCode::UnsupportedElement,
                element: format!("svg[{prop}]"),
            }));
        drawing.bitmap
    }

    fn hold(&mut self, bytes: u64) -> bool {
        let max = self.limits.max_media_retained - self.reservations.bytes.retained;
        let fits = self.spent.retained + bytes <= max;
        self.spent.retained += if fits { bytes } else { 0 };
        fits
    }

    fn retain(&mut self, at: (&'a str, Size), bitmap: Option<Arc<Bitmap>>) -> Option<Arc<Bitmap>> {
        let kept = bitmap.filter(|b| self.hold(b.premultiplied.len() as u64));
        self.drawn.insert(at, kept.clone());
        kept
    }

    fn redraw(&mut self, id: NodeId, size: (f32, f32), target: Size) -> Option<Arc<Bitmap>> {
        let url = self.source(id)?;
        let at = (url, target);
        if let Some(known) = self.drawn.get(&at) {
            return known.clone();
        }
        let cost = self.limits.media().image_size(target.0, target.1).ok()?;
        self.charge(true, cost).ok()?;
        let drawn = self.vector(url, size, target);
        self.retain(at, drawn)
    }

    fn frame(&self, id: NodeId) -> Frame {
        let style = markup::declarations(self.tree.attr(id, "style").unwrap_or_default());
        let decl = |prop: &str| {
            style
                .iter()
                .find(|(p, _)| p == prop)
                .map(|(_, v)| v.as_str())
        };
        Frame {
            radius: decl("border-radius")
                .and_then(|v| v.strip_suffix("px"))
                .and_then(|v| v.trim().parse::<f32>().ok())
                .map_or(0.0, |r| r * self.scale),
            background: (decl("background-color") == Some(MUTED)).then_some(self.pal.bg_muted),
        }
    }

    fn reserve(&self, para: &mut Para, room: InlineBox, cell: Option<CellPicture>) {
        para.images.push(Picture {
            at: para.inlines.len(),
            bitmap: Arc::default(),
            source: None,
            frame: Frame::default(),
            cell,
        });
        para.inlines.push(Inline::Box(room));
    }

    fn resolution(
        &self,
        url: &str,
        found: Natural,
        (w, h): (f32, f32),
    ) -> Result<Resolution, Failed> {
        let nearest = ((w * self.dpr).round() as u32, (h * self.dpr).round() as u32);
        let snapped = self.device_size(w, h);
        let (level, cost) = match found {
            Natural::Raster(info) => (mip_size(info.size, nearest), info.cost),
            Natural::Vector(_) => {
                let target = if area(snapped) > 0 { snapped } else { nearest };
                let cost = self.limits.media().image_size(target.0, target.1);
                (target, cost.map_err(|_| Failed::Absent)?)
            }
        };
        Ok(Resolution {
            level,
            kept: self.kept(url, level, snapped),
            cost,
            vector: matches!(found, Natural::Vector(_)),
        })
    }

    fn to_device(&self, rect: Rect) -> Size {
        let device = |v: f32| (v * self.dpr).round() as u32;
        (device(rect.w), device(rect.h))
    }

    fn device_size(&self, w: f32, h: f32) -> Size {
        let at_top = self.snapped(Rect {
            x: 0.0,
            y: 0.0,
            w,
            h,
        });
        self.to_device(at_top)
    }

    fn kept(&self, url: &str, level: Size, target: Size) -> Size {
        let smaller = (1..area(level)).contains(&area(target));
        let once = self.uses.get(media::key(url)) == Some(&1);
        if smaller && once && EXACT_DPRS.contains(&self.dpr) {
            target
        } else {
            level
        }
    }

    fn load(
        &mut self,
        url: &'a str,
        found: Natural,
        size: (f32, f32),
    ) -> Result<Arc<Bitmap>, Failed> {
        let resolution = self.resolution(url, found, size)?;
        let at = (url, resolution.level);
        if let Some(known) = self.drawn.get(&at) {
            return known.clone().ok_or(Failed::Absent);
        }
        self.charge(resolution.vector, resolution.cost)?;
        if resolution.vector {
            let drawn = self.vector(url, size, resolution.level);
            return self.retain(at, drawn).ok_or(Failed::Absent);
        }
        if !self.hold(resolution.retained()) {
            self.drawn.insert(at, None);
            return Err(Failed::Absent);
        }
        let (level, kept) = (resolution.level, resolution.kept);
        let checked = self.media.check(url, level, kept, self.limits);
        if let Err(e) = checked {
            let error = Failed::from(e);
            self.headers.insert(url, Err(error));
            return Err(error);
        }
        let later = Arc::default();
        self.drawn.insert(at, Some(Arc::clone(&later)));
        Ok(later)
    }

    fn sharpen(&mut self, para: &mut Para, column: f32) {
        for picture in &mut para.images {
            let Some(cell) = &picture.cell else { continue };
            let Some(url) = self.source(cell.id) else {
                continue;
            };
            let Some(&Ok(found @ Natural::Raster(_))) = self.headers.get(url) else {
                continue;
            };
            let size = self.image_size(cell.id, column, cell.natural, cell.em);
            let finer = self.resolution(url, found, size);
            if let (Ok(finer), Ok(_)) = (finer, self.load(url, found, size)) {
                picture.source = Some(Source::Raster(cell.id, finer.level));
            }
        }
    }

    fn image(&mut self, id: NodeId, ctx: &Ctx, para: &mut Para) -> Shown {
        if self.hidden {
            return Shown::Absent;
        }
        let media = self.media;
        let Some(url) = self.source(id) else {
            return Shown::Absent;
        };
        let bytes = match media.get(url) {
            Some(Fetched::Loaded(bytes)) => bytes,
            Some(Fetched::Broken) => return self.broken(id),
            None => return Shown::Absent,
        };
        let header = match self.headers.get(url) {
            Some(&known) => known,
            None => {
                let found = self.header(id, url, bytes);
                self.headers.insert(url, found);
                found
            }
        };
        let found = match header {
            Ok(found) => found,
            Err(Failed::Broken) => return self.broken(id),
            Err(Failed::Absent) => return Shown::Absent,
        };
        let natural = found.intrinsic();
        let capped = ctx.cell.is_some() && self.shrinks(id);
        let avail = if capped { f32::INFINITY } else { ctx.avail };
        let emoji = self.tree.has_class(id, "emoji");
        let room = if emoji {
            InlineBox {
                width: floor64(ctx.size),
                height: floor64(ctx.size),
                ..InlineBox::default()
            }
        } else {
            self.image_box(id, avail, natural, ctx.size, ctx.align)
        };
        let (w, h) = (room.width, room.height);
        let cell = (capped && !self.is_rigid(id)).then_some(CellPicture {
            id,
            natural,
            em: ctx.size,
            fill: !w.is_finite(),
        });
        if cell.as_ref().is_some_and(|c| c.fill) {
            if !matches!(
                ctx.cell,
                Some(CellPass::Headers | CellPass::Validate { .. })
            ) {
                self.record(id, Dispatch::Drawn);
                para.images.push(Picture {
                    at: para.inlines.len(),
                    bitmap: Arc::default(),
                    source: Some(Source::Vector(id)),
                    frame: self.frame(id),
                    cell,
                });
                para.deco.push(Deco {
                    decorations: Decorations::default(),
                    offset: ctx.offset,
                });
            }
            para.inlines.push(Inline::Box(self.aligned(id, ctx)));
            return Shown::Drawn;
        }
        let across = room.margin_left + w + room.margin_right;
        if !(across * self.dpr <= MAX_ATOM_PX && h * self.dpr <= MAX_ATOM_PX) {
            return Shown::Absent;
        }
        let size = match ctx.cell {
            Some(CellPass::Headers) => {
                self.reserve(para, room, cell);
                return Shown::Drawn;
            }
            Some(
                CellPass::Validate {
                    table_width: column,
                }
                | CellPass::Measure { column }
                | CellPass::Paint { column },
            ) if cell.is_some() => self.image_size(id, column, natural, ctx.size),
            _ => (w, h),
        };
        if matches!(ctx.cell, Some(CellPass::Validate { .. })) {
            let Ok(level) = self.resolution(url, found, size) else {
                return Shown::Absent;
            };
            let at = (url, level.level);
            let retained = level.retained();
            let vector = level.vector;
            let reserved = &mut self.reservations;
            if cell.is_some() {
                if !self.drawn.contains_key(&at)
                    && self.spent.decoding(vector) + reserved.bytes.decoding(vector) + level.cost
                        <= self.limits.max_decoding(vector)
                    && self.spent.retained + reserved.bytes.retained + retained
                        <= self.limits.max_media_retained
                    && reserved.pictures.insert(at)
                {
                    *reserved.bytes.decoding_mut(vector) += level.cost;
                    reserved.bytes.retained += retained;
                }
                self.reserve(para, room, cell);
                return Shown::Drawn;
            }
            if reserved.pictures.remove(&at) {
                *reserved.bytes.decoding_mut(vector) -= level.cost;
                reserved.bytes.retained -= retained;
            }
        }
        let bitmap = match self.load(url, found, size) {
            Ok(bitmap) => bitmap,
            Err(Failed::Broken) => return self.broken(id),
            Err(Failed::Absent) => return Shown::Absent,
        };
        let source = match found {
            Natural::Vector(_) => Some(Source::Vector(id)),
            Natural::Raster(_) => {
                let resolution = self.resolution(url, found, size).ok();
                resolution.map(|r| Source::Raster(id, r.level))
            }
        };
        self.record(id, Dispatch::Drawn);
        if let Natural::Raster(info) = found {
            let lost = info.unread_profile.then(|| Warning {
                code: WarningCode::UnsupportedElement,
                element: "img[color-profile]".to_string(),
            });
            self.warnings.extend(lost);
        }
        let placed = if emoji {
            let style = self.style(ctx);
            let face = self
                .fonts
                .expect(self.fonts.primary(&style.family, ctx.weight, ctx.italic));
            InlineBox {
                rise: face.rounded_metrics(ctx.size, self.dpr > 1.0).0 - h,
                ..InlineBox::default()
            }
        } else {
            self.aligned(id, ctx)
        };
        para.images.push(Picture {
            at: para.inlines.len(),
            bitmap,
            source,
            frame: self.frame(id),
            cell,
        });
        para.inlines.push(Inline::Box(InlineBox {
            align: placed.align,
            rise: placed.rise,
            ..room
        }));
        para.deco.push(Deco {
            decorations: Decorations::default(),
            offset: ctx.offset,
        });
        Shown::Drawn
    }

    fn lay(
        &self,
        para: &Para,
        ctx: &Ctx,
        width: f32,
        wrap: OverflowWrap,
    ) -> Result<TextLayout, MarkdownError> {
        self.lay_filling(para, ctx, width, wrap, width)
    }

    fn lay_filling(
        &self,
        para: &Para,
        ctx: &Ctx,
        width: f32,
        wrap: OverflowWrap,
        fill: f32,
    ) -> Result<TextLayout, MarkdownError> {
        let strut = self.style(&Ctx {
            background: None,
            ..ctx.clone()
        });
        let p = Paragraph {
            width,
            strut,
            overflow_wrap: wrap,
            word_break: WordBreak::Normal,
            direction: Direction::Ltr,
            dpr: self.dpr,
            advances: Advances::FreeType,
        };
        let mut inlines = Cow::Borrowed(para.inlines.as_slice());
        for picture in &para.images {
            let Some(cell) = &picture.cell else { continue };
            let Inline::Box(mut b) = inlines[picture.at] else {
                continue;
            };
            let share = width < UNBOUNDED && self.is_share(cell.id);
            if cell.fill || share || b.margin_left + b.width + b.margin_right > width {
                let avail = if cell.fill { fill } else { width };
                let room = self.image_box(cell.id, avail, cell.natural, cell.em, ctx.align);
                b = InlineBox {
                    align: b.align,
                    rise: b.rise,
                    ..room
                };
                inlines.to_mut()[picture.at] = Inline::Box(b);
            }
        }
        for key in &para.keys {
            let Inline::Box(mut b) = inlines[key.at] else {
                continue;
            };
            let inset = self.inset(key);
            let (label, room) = self.key_label(key, width - 2.0 * inset, wrap)?;
            (b.width, b.height) = (room + 2.0 * inset, label.height + 2.0 * inset);
            if let Some(last) = label.lines.last().filter(|_| !key.framed) {
                b.rise = last.baseline - label.height;
            }
            inlines.to_mut()[key.at] = Inline::Box(b);
        }
        let mut laid =
            layout_with_text_nodes(self.fonts, &p, &inlines, &para.text_before_empty_code)?;
        laid.generated.clone_from(&para.generated);
        laid.labels.extend(para.keys.iter().map(|key| {
            let lines = line_boxes(&key.natural.0, 0.0);
            BoxLabel {
                inline: key.at,
                inset: self.inset(key),
                text: lines.into_iter().map(|l| l.text).collect(),
            }
        }));
        laid.labels
            .extend(para.ornaments.iter().filter_map(|(at, ornament)| {
                let Ornament::Pill(pill) = ornament else {
                    return None;
                };
                let lines = line_boxes(&pill.laid, 0.0);
                Some(BoxLabel {
                    inline: *at,
                    inset: -pill.frame.x,
                    text: lines.into_iter().map(|l| l.text).collect(),
                })
            }));
        Ok(laid)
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
        let mut laid = self.lay(&para, ctx, w, OverflowWrap::Anywhere)?;
        if laid.lines.is_empty() {
            return Ok(());
        }
        align_lines(&mut laid, ctx.align, w);
        let top = self.resolve_line(flow, &laid);
        self.marker_at(&laid, top, ctx);
        self.paint(&laid, &para, x, top);
        self.record_lines(ctx.block, &laid, x);
        flow.y = top + laid.height;
        Ok(())
    }

    fn record_lines(&mut self, tag: &'static str, laid: &TextLayout, x: f32) {
        if let Some(right) = self.table_clip_right {
            self.clipped += laid
                .lines
                .iter()
                .filter(|l| l.segments.iter().any(|g| x + g.x1 > right + 0.01))
                .count();
        }
        let lines = line_boxes(laid, x);
        if !lines.is_empty() {
            self.geometry.texts.push(TextLines { tag, lines });
        }
    }

    fn paint(&mut self, laid: &TextLayout, para: &Para, x: f32, y: f32) {
        self.paint_with(laid, para, x, y, false);
    }

    fn paint_with(&mut self, laid: &TextLayout, para: &Para, x: f32, y: f32, marks: bool) {
        let offset = |i: usize| para.deco.get(i).map(|d| d.offset).unwrap_or_default();
        for line in &laid.lines {
            let mut list = DisplayList::new(0.0, 0.0, Rgba::TRANSPARENT);
            line.paint_backgrounds(&mut list, x, y, &offset);
            if marks {
                merge_marks(&mut list.items, 0);
            }
            let backgrounds = list.items.len();
            line.paint_glyphs(&mut list, x, y, &offset, Some(&|v| self.snap(v)));
            let snapped = |item: Item| item.snapped(|v| self.snap(v));
            let glyphs = list.items.split_off(backgrounds);
            let behind = list.items.into_iter().map(snapped);
            let painted = behind
                .chain(self.underlines(line, para, x, y))
                .chain(glyphs.into_iter().map(snapped));
            let painted: Vec<Item> = painted.collect();
            self.items.extend(painted);
            for placed in &line.boxes {
                let relative = para
                    .deco
                    .get(placed.inline)
                    .map_or(0.0, |d| d.offset.relative);
                let b = PlacedBox {
                    y: placed.y + relative,
                    ..*placed
                };
                if let Some(picture) = para.images.iter().find(|p| p.at == b.inline) {
                    self.geometry.images.push(Rect {
                        x: x + b.x,
                        y: y + b.y,
                        w: b.width,
                        h: b.height,
                    });
                    let rect = self.snapped(Rect {
                        x: x + b.x,
                        y: y + b.y,
                        w: b.width,
                        h: b.height,
                    });
                    let shape = Shape {
                        rect,
                        radii: Radii::all(picture.frame.radius),
                    };
                    if let Some(color) = picture.frame.background {
                        self.items.push(Item::Fill { shape, color });
                    }
                    let target = self.to_device(rect);
                    let bitmap = match picture.source {
                        Some(Source::Raster(id, level)) => self.source(id).and_then(|url| {
                            let kept = self.kept(url, level, target);
                            self.media.raster(url, level, kept, self.limits).ok()
                        }),
                        Some(Source::Vector(id))
                            if target.0 > 0
                                && target.1 > 0
                                && target != (picture.bitmap.width, picture.bitmap.height) =>
                        {
                            let drawn = self.redraw(id, (b.width, b.height), target);
                            if drawn.is_none() && picture.bitmap.width == 0 {
                                self.warn(id, WarningCode::MissingMedia);
                            }
                            drawn
                        }
                        _ => None,
                    }
                    .unwrap_or_else(|| picture.bitmap.clone());
                    self.items.push(Item::Image {
                        rect,
                        clip: shape,
                        bitmap,
                    });
                    continue;
                }
                if let Some(key) = para.keys.iter().find(|k| k.at == b.inline) {
                    self.paint_key(key, &b, x + b.x, y + b.y);
                    continue;
                }
                if let Some((_, ornament)) = para.ornaments.iter().find(|(at, _)| *at == b.inline) {
                    let rect = Rect {
                        x: x + b.x,
                        y: y + b.y,
                        w: b.width,
                        h: b.height,
                    };
                    self.paint_ornament(ornament, rect);
                    continue;
                }
                let Some(&(_, checked)) = para.checks.iter().find(|c| c.0 == b.inline) else {
                    continue;
                };
                let rect = Rect {
                    x: x + b.x,
                    y: y + b.y,
                    w: b.width,
                    h: b.height,
                };
                let painted = Rect {
                    x: rect.x.round(),
                    y: self.snap(rect.y),
                    ..rect
                };
                self.items
                    .extend(checkbox::native(painted, checked, self.theme));
                self.geometry.checkboxes.push(Checkbox { rect, checked });
            }
            for seg in &line.segments {
                let Some(d) = para.deco.get(seg.inline) else {
                    continue;
                };
                let baseline = y + line.baseline + d.offset.relative;
                let parent = d.offset.parent(seg.parent);
                let Decorations {
                    strike,
                    code_strike,
                    dotted_border,
                    ..
                } = d.decorations;
                if strike.is_none() && code_strike.is_none() && dotted_border.is_none() {
                    continue;
                }
                let Inline::Text { style, .. } = &para.inlines[seg.inline] else {
                    continue;
                };
                let face = self.fonts.face(seg.face);
                let Some(face) = face else { continue };
                let (ascent, descent) = face.rounded_metrics(style.size, self.dpr > 1.0);
                if let Some(color) = dotted_border {
                    let side = (KEYWORD_BORDER * self.scale).floor().max(1.0);
                    let frame = self.snapped(Rect {
                        x: x + seg.x0,
                        y: baseline - ascent,
                        w: seg.x1 - seg.x0,
                        h: ascent + descent + side,
                    });
                    self.items
                        .extend(dots(frame, side, self.width).map(|rect| Item::Fill {
                            shape: Shape {
                                rect,
                                radii: Radii::default(),
                            },
                            color,
                        }));
                }
                let mut fill = |l: Line, top: f32| {
                    self.items.push(Item::Fill {
                        shape: Shape {
                            rect: Rect {
                                x: x + seg.x0,
                                y: top,
                                w: seg.x1 - seg.x0,
                                h: line_thickness(l.size),
                            },
                            radii: Radii::default(),
                        },
                        color: l.color,
                    });
                };
                let text_top_page = (baseline + parent + self.lift + 0.5).floor() - parent - ascent;
                for l in [strike, code_strike].into_iter().flatten() {
                    let offset = 2.0 * l.ascent / 3.0 - (l.size / 10.0).max(1.0) / 2.0;
                    fill(l, (text_top_page + offset + 0.5).floor() - self.lift);
                }
            }
        }
    }

    fn underlines(&self, line: &crate::text::Line, para: &Para, x: f32, y: f32) -> Vec<Item> {
        let mut out = Vec::new();
        for seg in &line.segments {
            let (Some(d), Some(Inline::Text { .. })) =
                (para.deco.get(seg.inline), para.inlines.get(seg.inline))
            else {
                continue;
            };
            let Decorations {
                underline,
                underline_size,
                underline_relative,
                inserted,
                inserted_size,
                inserted_relative,
                ..
            } = d.decorations;
            let parent = d.offset.parent(seg.parent);
            let baseline = y + line.baseline + d.offset.relative;
            let glyphs = self.snap(baseline + parent) - parent;
            for (u, size, relative) in [
                (inserted, inserted_size, inserted_relative),
                (underline, underline_size, underline_relative),
            ] {
                let Some(u) = u else { continue };
                let at = y + line.baseline + relative + u.gap(size, self.scale);
                for (a, b) in underline_pieces(
                    self.fonts,
                    line,
                    seg.inline,
                    x,
                    (x + seg.x0, x + seg.x1),
                    (at - glyphs, size / 10.0),
                    self.dpr,
                ) {
                    out.push(Item::Fill {
                        shape: Shape {
                            rect: Rect {
                                x: a,
                                y: self.snap(at),
                                w: b - a,
                                h: line_thickness(size),
                            },
                            radii: Radii::default(),
                        },
                        color: u.color,
                    });
                }
            }
        }
        out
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
                decorations: Decorations::default(),
                offset: Offset::default(),
            }],
            ..Para::default()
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
                c.weight = m.weight;
                c.italic = m.italic;
                c.font = Font::Sans;
                c.ws = WhiteSpace::Pre;
                c.background = None;
                let para = Para {
                    inlines: vec![Inline::Text {
                        text: label,
                        style: self.style(&c),
                    }],
                    deco: vec![Deco {
                        decorations: Decorations::default(),
                        offset: Offset::default(),
                    }],
                    ..Para::default()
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

    fn elements(&self, id: NodeId) -> Vec<NodeId> {
        self.tree
            .children(id)
            .iter()
            .copied()
            .filter(|&k| self.tree.name(k).is_some())
            .collect()
    }

    fn quote_border(&self, parent: &Ctx) -> f32 {
        let px = if parent.in_heading || parent.em != self.root_em() {
            (QUOTE_BORDER_EM * rules::BASE_SIZE * parent.em).floor()
        } else if self.surface == Surface::File {
            FILE_QUOTE_BORDER
        } else {
            rules::QUOTE_BORDER
        };
        px * self.scale
    }

    fn is_task(&self, id: NodeId) -> bool {
        self.tree.name(id) == Some("li") && self.tree.has_class(id, "task-list-item")
    }

    fn is_list(&self, id: NodeId) -> bool {
        matches!(self.tree.name(id), Some("ul" | "ol"))
    }

    fn is_task_list(&self, id: NodeId) -> bool {
        self.is_list(id) && self.tree.has_class(id, "contains-task-list")
    }

    fn is_checkbox(&self, id: NodeId) -> bool {
        let first = |p: NodeId| self.elements(p).first() == Some(&id);
        self.tree.name(id) == Some("input")
            && self.tree.has_class(id, "task-list-item-checkbox")
            && self.tree.attr(id, "type") == Some("checkbox")
            && self.tree.parent(id).is_some_and(|p| {
                first(p)
                    && (self.is_task(p)
                        || (self.tree.name(p) == Some("p")
                            && self.tree.parent(p).is_some_and(|li| {
                                self.is_task(li) && self.elements(li).first() == Some(&p)
                            })))
            })
    }

    fn checkbox_of(&self, li: NodeId) -> Option<NodeId> {
        let first = *self.elements(li).first()?;
        if self.is_checkbox(first) {
            return Some(first);
        }
        let inner = *self.elements(first).first()?;
        self.is_checkbox(inner).then_some(inner)
    }

    #[allow(clippy::too_many_arguments)]
    fn task_list(
        &mut self,
        id: NodeId,
        parent: &Ctx,
        x: f32,
        w: f32,
        flow: &mut Flow,
        zero_bottom: bool,
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        let ordered = self.tree.name(id) == Some("ol");
        let items = self.elements(id);
        let base = if ordered {
            Base::Ordered
        } else if items.iter().any(|&li| !self.is_task(li)) {
            Base::Mixed
        } else {
            Base::Plain
        };
        let indent = match base {
            Base::Plain => 0.0,
            Base::Mixed => TASK_MIXED_INDENT * s + rules::LIST_INDENT * s,
            Base::Ordered => rules::LIST_INDENT * s,
        };
        let first_gap = if items.first().is_some_and(|&li| self.is_task(li)) {
            rules::TASK_ROW_GAP * s
        } else {
            rules::TASK_CONTAINER_TOP * s
        };
        flow.margin = flow.margin.max(first_gap);
        let tag = if ordered { "ol" } else { "ul" };
        let index = self.wait_box(tag, x, w);
        self.record(id, Dispatch::Drawn);
        let mut ctx = parent.clone();
        ctx.lists.push(if ordered {
            ListKind::Ordered
        } else {
            ListKind::Unordered
        });
        let level = Level {
            row: x + indent + rules::TASK_ROW_SHIFT * s,
            right: x
                + w
                + (rules::TASK_ROW_OVERHANG - rules::TASK_ACTIONS - rules::TASK_ACTIONS_GAP) * s,
            depth: 0,
            nested: None,
        };
        let mut prev_li = None;
        for li in items {
            self.task_item(li, &ctx, &level, base, x + w, flow, &mut prev_li)?;
        }
        self.close_box(index, flow);
        if !zero_bottom && parent.lists.is_empty() {
            flow.margin = flow.margin.max(rules::LIST_MARGIN * s);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn task_item(
        &mut self,
        li: NodeId,
        ctx: &Ctx,
        level: &Level,
        base: Base,
        edge: f32,
        outer: &mut Flow,
        prev_li: &mut Option<bool>,
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        self.record(li, Dispatch::Drawn);
        let mut nested = self.elements(li);
        nested.retain(|&k| self.is_list(k));
        let Some(input) = self.checkbox_of(li) else {
            return self.task_bullet(li, ctx, level, (base, edge), outer, prev_li, nested);
        };
        if ctx.in_task_label {
            nested.retain(|&k| self.is_task_list(k));
        }
        let as_li =
            !ctx.in_task_label && (level.depth > 0 || base == Base::Mixed || !nested.is_empty());
        let gap = match *prev_li {
            None => 0.0,
            Some(true) if as_li => floor64(rules::LIST_ITEM_GAP * ctx.size),
            Some(_) => rules::TASK_ROW_GAP * s,
        };
        *prev_li = Some(as_li);
        outer.margin = outer.margin.max(gap);
        let top = self.resolve(outer);
        let markers = std::mem::take(&mut self.markers);
        let pull = if base == Base::Mixed && level.depth == 0 {
            rules::LIST_INDENT * s
        } else {
            0.0
        };
        let check_x = level.row - pull + (rules::TASK_HANDLE + rules::TASK_HANDLE_GAP) * s;
        let text_x = check_x + (rules::TASK_CHECKBOX + rules::TASK_TEXT_GAP) * s;
        let width = (level.right - text_x).max(0.0);
        self.record(
            input,
            if ctx.in_task_label {
                Dispatch::Hidden
            } else {
                Dispatch::Drawn
            },
        );
        let mut c = ctx.clone();
        c.in_task_label = true;
        c.line_height = LineHeight::Px(rules::TASK_TEXT_LINE_HEIGHT * s);
        let pad = rules::TASK_TEXT_PADDING * s;
        let row = self.open_box("task", check_x, level.right - check_x, top);
        let nested_row = level.row - pull
            + (rules::TASK_NESTED_INDENT + rules::LIST_INDENT + rules::TASK_ROW_SHIFT) * s;
        let inner = (nested_row, level.depth + 1);
        let mut text_y = top + pad;
        let loose = self.tree.parent(input) != Some(li);
        if loose
            || self
                .elements(li)
                .into_iter()
                .any(|k| self.is_task_block(k) || ctx.in_task_label && self.is_list(k))
        {
            let mut flow = Flow::new(text_y);
            let mut run = c.clone();
            run.block = "task";
            let mut para = Para::default();
            for k in self.tree.children(li).to_vec() {
                if !self.is_block(k) {
                    if self.is_checkbox(k) {
                        self.record(k, Dispatch::Drawn);
                    } else {
                        self.inline(k, &run, &mut para);
                    }
                    continue;
                }
                self.task_run(std::mem::take(&mut para), &run, (text_x, width), &mut flow)?;
                if self.is_task_block(k) || self.is_list(k) && !nested.contains(&k) {
                    self.block(k, &c, text_x, width, &mut flow, (false, false), (None, 1))?;
                    continue;
                }
                if nested.contains(&k) {
                    if ctx.in_task_label {
                        let gap = rules::TASK_ROW_GAP * s;
                        flow.margin = flow.margin.max(pad + gap);
                        flow.y = self.resolve(&mut flow) - gap;
                        self.task_nested(&[k], ctx, inner, (base, edge), &mut flow)?;
                        flow.y -= pad;
                    }
                    continue;
                }
                if self.tree.name(k) != Some("p") {
                    self.flatten(k, WarningCode::UnsupportedElement);
                    let mut text = Para::default();
                    let t = self.tree.text_content(k);
                    self.text(&t, &run, &mut text);
                    self.task_run(text, &run, (text_x, width), &mut flow)?;
                    continue;
                }
                self.record(k, Dispatch::Drawn);
                c.block = "p";
                let para = self.task_text(k, &c);
                let mut laid = self.lay(&para, &c, width, OverflowWrap::Anywhere)?;
                align_lines(&mut laid, self.text_align(k).unwrap_or(c.align), width);
                let top = if laid.height == 0.0 {
                    flow.y + flow.margin
                } else {
                    self.resolve(&mut flow)
                };
                let at = self.open_box("p", text_x, width, top);
                self.geometry.blocks[at].rect.h = laid.height;
                self.paint(&laid, &para, text_x, top);
                self.record_lines("p", &laid, text_x);
                if laid.height > 0.0 {
                    flow.y = top + laid.height;
                }
                flow.margin = flow.margin.max(rules::PARAGRAPH_MARGIN * s);
            }
            self.task_run(para, &run, (text_x, width), &mut flow)?;
            text_y = flow.y + flow.margin;
        } else {
            c.block = "task";
            let para = self.task_text(li, &c);
            let mut laid = self.lay(&para, &c, width, OverflowWrap::Anywhere)?;
            align_lines(&mut laid, c.align, width);
            self.paint(&laid, &para, text_x, text_y);
            self.record_lines("task", &laid, text_x);
            text_y += laid.height;
        }
        let height = (text_y + pad - top).max(rules::TASK_ACTIONS * s);
        self.geometry.blocks[row].rect.h = height;
        outer.y = top + height;
        for m in markers {
            self.draw_marker(m, outer.y, self.snap(outer.y), ctx);
        }
        if ctx.in_task_label {
            return Ok(());
        }
        let side = rules::TASK_CHECKBOX * s;
        let at = (check_x, top + rules::TASK_CHECKBOX_TOP * s);
        let rect = Rect {
            x: at.0.round(),
            y: self.snap(at.1),
            w: side,
            h: side,
        };
        let checked = self.tree.attr(input, "checked").is_some();
        let snap = |v| self.snap(v);
        let drawn = checkbox::primer(rect, at, snap, checked, self.pal, self.dpr);
        self.items.extend(drawn);
        self.geometry.checkboxes.push(Checkbox { rect, checked });
        self.task_nested(&nested, ctx, inner, (base, edge), outer)
    }

    fn task_nested(
        &mut self,
        lists: &[NodeId],
        ctx: &Ctx,
        (row, depth): (f32, usize),
        (base, edge): (Base, f32),
        flow: &mut Flow,
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        let mut inner = Level {
            row,
            right: edge + (rules::TASK_ROW_OVERHANG - rules::TASK_ACTIONS) * s,
            depth,
            nested: None,
        };
        let mut items = Vec::new();
        for &list in lists {
            self.record(list, Dispatch::Drawn);
            let kind = match self.tree.name(list) {
                Some("ol") => ListKind::Ordered,
                _ => ListKind::Unordered,
            };
            items.extend(self.elements(list).into_iter().map(|li| (kind, li)));
        }
        if items.first().is_some_and(|&(_, li)| self.is_task(li)) {
            flow.margin = flow.margin.max(rules::TASK_ROW_GAP * s);
        }
        let mut prev = None;
        for (number, (kind, li)) in (1..).zip(items) {
            inner.nested = (!ctx.in_task_label).then_some((kind, number));
            self.task_item(li, ctx, &inner, base, edge, flow, &mut prev)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn task_bullet(
        &mut self,
        li: NodeId,
        ctx: &Ctx,
        level: &Level,
        (base, edge): (Base, f32),
        flow: &mut Flow,
        prev_li: &mut Option<bool>,
        nested: Vec<NodeId>,
    ) -> Result<(), MarkdownError> {
        let s = self.scale;
        if *prev_li == Some(true) {
            flow.margin = flow.margin.max(floor64(rules::LIST_ITEM_GAP * ctx.size));
        }
        *prev_li = Some(true);
        let (kind, number) = level.nested.unwrap_or((ListKind::Unordered, 0));
        let indent = match level.nested {
            None => 0.0,
            Some((ListKind::Unordered, _)) => TASK_BULLET_INDENT,
            Some((ListKind::Ordered, _)) => TASK_NUMBER_INDENT,
        };
        let x = level.row + (indent - rules::TASK_ROW_SHIFT) * s;
        let right = edge + rules::TASK_ROW_OVERHANG * s;
        let width = (right - rules::TASK_BULLET_END * s - x).max(0.0);
        let c = Ctx {
            block: "li",
            avail: width,
            ..ctx.clone()
        };
        let end = if level.nested.is_some() { right } else { edge };
        let at = self.wait_box("li", x, end - x);
        let pending = self.markers.len();
        self.markers.push(Marker {
            item: at,
            ascent: line_ascent(self.fonts, &self.style(&c), self.dpr),
            kind,
            depth: level.depth + 1,
            number,
            x,
            color: c.color,
            size: c.size,
            weight: c.weight,
            italic: c.italic,
        });
        let mut kids = self.tree.children(li).to_vec();
        kids.retain(|&k| !self.is_list(k));
        self.flow(li, &kids, &c, x, width, flow, Edges::Bullet)?;
        let inner = (x + rules::TASK_ROW_SHIFT * s, level.depth + 1);
        self.task_nested(&nested, ctx, inner, (base, edge), flow)?;
        if self.markers.len() > pending {
            let margin = flow.margin;
            self.strut(at, &c, width, flow)?;
            self.markers.truncate(pending);
            flow.margin = margin;
        }
        self.close_box(at, flow);
        Ok(())
    }

    fn is_task_block(&self, id: NodeId) -> bool {
        match self.tree.name(id) {
            Some("div") => {
                self.is_plain_div(id)
                    || ["Box", "highlight", "snippet-clipboard-content"]
                        .iter()
                        .any(|class| self.tree.has_class(id, class))
            }
            Some(name) => {
                HEADING_TAGS.contains(&name)
                    || matches!(
                        name,
                        "blockquote" | "details" | "hr" | "markdown-accessiblity-table" | "pre"
                    )
                    || self.is_display_formula(id)
            }
            None => false,
        }
    }

    fn task_run(
        &mut self,
        para: Para,
        ctx: &Ctx,
        (x, width): (f32, f32),
        flow: &mut Flow,
    ) -> Result<(), MarkdownError> {
        if para.is_blank() {
            return Ok(());
        }
        let mut laid = self.lay(&para, ctx, width, OverflowWrap::Anywhere)?;
        align_lines(&mut laid, ctx.align, width);
        let top = self.resolve(flow);
        self.paint(&laid, &para, x, top);
        self.record_lines("task", &laid, x);
        flow.y = top + laid.height;
        Ok(())
    }

    fn task_text(&mut self, node: NodeId, ctx: &Ctx) -> Para {
        let mut para = Para::default();
        for &k in self.tree.children(node) {
            if self.is_checkbox(k) {
                self.record(k, Dispatch::Drawn);
            } else if self.is_list(k) || self.tree.name(k) == Some("p") {
                continue;
            } else if self.is_block(k) {
                self.flatten(k, WarningCode::UnsupportedElement);
                let t = self.tree.text_content(k);
                self.text(&t, ctx, &mut para);
            } else {
                self.inline(k, ctx, &mut para);
            }
        }
        para
    }

    fn fonts_primary(&self, font: Font, ctx: &Ctx) -> u16 {
        let style = self.style(&Ctx {
            font,
            ..ctx.clone()
        });
        self.fonts.primary(&style.family, 400, false)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    fn shift(self, free: f32) -> f32 {
        match self {
            Align::Left => 0.0,
            Align::Center => floor64((free / 2.0).max(0.0)),
            Align::Right => free.max(0.0),
        }
    }
}

fn around_block(tree: &Tree, marks: &Marks) -> HashSet<NodeId> {
    let mut out = HashSet::new();
    let block = |&id: &NodeId| tree.name(id).is_some_and(markup::is_block);
    let placed = |&id: &NodeId| markup::flow_parent(marks, id).is_some();
    for id in tree.elements().filter(block).filter(placed) {
        let inline = |&p: &NodeId| markup::is_around_block(tree, p);
        let mut around = tree.parent(id).filter(inline);
        while let Some(p) = around.filter(|&p| out.insert(p)) {
            around = tree.parent(p).filter(inline);
        }
    }
    out
}

fn align_lines(laid: &mut TextLayout, align: Align, w: f32) {
    for i in 0..laid.lines.len() {
        let dx = align.shift(w - laid.lines[i].advance);
        if dx != 0.0 {
            laid.shift_line(i, dx);
        }
    }
}

enum Content {
    Text(Para),
    Blocks(NodeId),
}

struct Cell {
    spot: Spot,
    size: Column,
    rise: f32,
    tag: &'static str,
    ctx: Ctx,
    content: Content,
}

enum Placed<'c> {
    Text(TextLayout, &'c Para),
    Blocks(NodeId, f32),
}

struct Mark {
    items: usize,
    under: usize,
    blocks: usize,
    texts: usize,
    checkboxes: usize,
    images: usize,
    copy_buttons: usize,
    waiting: usize,
    clipped: usize,
    covered: usize,
    next_suggestion: usize,
}

struct Row {
    stripe: bool,
    cells: Vec<Cell>,
}

fn units(v: f32) -> i64 {
    (v * 64.0).ceil() as i64
}

#[derive(Clone, Copy, Default)]
struct Column {
    min: i64,
    max: i64,
    fixed: bool,
    percent: Option<f32>,
}

impl Column {
    fn cover(&mut self, cell: &Column) {
        self.min = self.min.max(cell.min);
        self.max = match (self.fixed, cell.fixed) {
            (true, false) => self.max.max(cell.min),
            (false, true) => self.min.max(cell.max),
            _ => self.max.max(cell.max),
        };
        self.fixed |= cell.fixed;
        if cell.percent > self.percent {
            self.percent = cell.percent;
        }
    }

    fn stages(&self, target: i64) -> [i64; 4] {
        let (min, max) = (self.min, self.max);
        match (self.percent, self.fixed) {
            (Some(p), _) => {
                let share = min.max((p * (target as f32 / 64.0) / 100.0 * 64.0) as i64);
                [min, share, share, share]
            }
            (None, true) => [min, min, max, max],
            (None, false) => [min, min, min, max],
        }
    }

    fn grows_at(&self, stage: usize) -> bool {
        let own = match (self.percent, self.fixed) {
            (Some(_), _) => 1,
            (None, true) => 2,
            (None, false) => 3,
        };
        own == stage
    }
}

fn table_columns(grid: &Grid, rows: &[Vec<Column>], target: i64) -> Vec<i64> {
    let mut columns = vec![Column::default(); grid.columns];
    let mut wide = Vec::new();
    for (spot, cell) in grid.spots.iter().flatten().zip(rows.iter().flatten()) {
        if spot.columns == 1 {
            columns[spot.column].cover(cell);
        } else {
            wide.push((spot, cell));
        }
    }
    wide.sort_by_key(|(spot, _)| (spot.columns, spot.column));
    for (spot, cell) in wide {
        spread(&mut columns[spot.column..spot.column + spot.columns], cell);
    }
    let mut left = 100.0;
    for percent in columns.iter_mut().filter_map(|c| c.percent.as_mut()) {
        *percent = percent.min(left);
        left -= *percent;
    }
    column_widths(&columns, target)
}

fn spread(columns: &mut [Column], cell: &Column) {
    if let Some(percent) = cell.percent {
        let left = percent - columns.iter().filter_map(|c| c.percent).sum::<f32>();
        let free = columns.iter().filter(|c| c.percent.is_none());
        let (count, max) = free.fold((0, 0), |(n, max), c| (n + 1, max + c.max));
        for column in columns.iter_mut().filter(|c| c.percent.is_none()) {
            let share = match max {
                0 => 1.0 / count as f32,
                _ => column.max as f32 / max as f32,
            };
            column.percent = (left > 0.0).then_some(left * share);
        }
    }
    let least = distribute(columns, cell.min, true);
    for (column, width) in columns.iter_mut().zip(least) {
        column.min = column.min.max(width);
    }
    let most = distribute(columns, cell.max, cell.fixed);
    for (column, width) in columns.iter_mut().zip(most) {
        column.max = column.max.max(column.min).max(width);
    }
}

fn column_widths(columns: &[Column], avail: i64) -> Vec<i64> {
    let sum = |f: fn(&Column) -> i64| columns.iter().map(f).sum::<i64>();
    let target = avail.min(sum(|c| c.max)).max(sum(|c| c.min));
    distribute(columns, target, true)
}

fn distribute(columns: &[Column], target: i64, grow_fixed: bool) -> Vec<i64> {
    let target = target.max(columns.iter().map(|c| c.min).sum());
    let stages: Vec<[i64; 4]> = columns.iter().map(|c| c.stages(target)).collect();
    let total = |stage: usize| stages.iter().map(|s| s[stage]).sum::<i64>();
    let reached = (0..4).find(|&stage| total(stage) >= target);
    let (from, kind) = match reached {
        Some(0) => return stages.iter().map(|s| s[0]).collect(),
        Some(stage) => (stage - 1, stage),
        None => {
            let kind = (1..4)
                .rev()
                .filter(|&k| k != 2 || grow_fixed)
                .find(|&k| columns.iter().any(|c| c.grows_at(k)));
            match kind {
                Some(kind) => (3, kind),
                None => return stages.iter().map(|s| s[3]).collect(),
            }
        }
    };
    let weights: Vec<f64> = columns
        .iter()
        .zip(&stages)
        .map(|(c, s)| match (c.grows_at(kind), reached, c.percent) {
            (false, ..) => 0.0,
            (_, Some(stage), _) => (s[stage] - s[from]) as f64,
            (_, None, Some(p)) => f64::from(p),
            (_, None, None) => c.max as f64,
        })
        .collect();
    let extra = target - total(from);
    let all: f64 = weights.iter().sum();
    let growing = columns.iter().filter(|c| c.grows_at(kind)).count() as i64;
    let mut out: Vec<i64> = stages
        .iter()
        .zip(&weights)
        .zip(columns)
        .map(|((s, w), c)| match all > 0.0 {
            true => s[from] + (extra as f64 * w / all) as i64,
            false => s[from] + if c.grows_at(kind) { extra / growing } else { 0 },
        })
        .collect();
    let rest = target - out.iter().sum::<i64>();
    if let Some(last) = columns.iter().rposition(|c| c.grows_at(kind)) {
        out[last] += rest;
    }
    out
}

fn overlap(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Rect {
        x,
        y,
        w: ((a.x + a.w).min(b.x + b.w) - x).max(0.0),
        h: ((a.y + a.h).min(b.y + b.h) - y).max(0.0),
    }
}

fn clip_fill(item: Item, clip: Rect) -> Item {
    match item {
        Item::Fill { shape, color } => Item::ClippedFill {
            shape,
            clip: Shape {
                rect: clip,
                radii: Radii::default(),
            },
            color,
        },
        other => other,
    }
}

fn widest(laid: &TextLayout) -> f32 {
    laid.lines.iter().map(|l| l.least).fold(0.0, f32::max)
}

struct InlineHeading {
    at: usize,
    tag: &'static str,
    margin_top: f32,
    laid: TextLayout,
    para: Para,
}

#[derive(Clone, Copy)]
enum Pre {
    Highlighted,
    Wrapped { zero_bottom: bool },
    Bare { zero_bottom: bool },
}

const HEADING_TAGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];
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

const APPLE_LOGO: char = '\u{F8FF}';

pub(crate) fn report_notdef(
    warnings: &mut Vec<Warning>,
    items: &[Item],
    fonts: &Fonts,
    dpr: f32,
    canvas: Option<(u32, u32)>,
) {
    use icu_properties::props::{GeneralCategory, Script};
    use icu_properties::{CodePointMapData, PropertyNamesLong};
    let Some(canvas) = canvas else { return };
    let category = CodePointMapData::<GeneralCategory>::new();
    let script = CodePointMapData::<Script>::new();
    let names = PropertyNamesLong::<Script>::new();
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for c in crate::paint::visible_notdef(fonts, items, dpr, canvas) {
        let boxed_on_github = match category.get(c) {
            GeneralCategory::Unassigned => true,
            GeneralCategory::PrivateUse => c != APPLE_LOGO,
            _ => false,
        };
        if boxed_on_github {
            continue;
        }
        *counts
            .entry(names.get(script.get(c)).unwrap_or("Unknown"))
            .or_default() += 1;
    }
    warnings.retain(|w| w.code != WarningCode::GlyphMissing);
    warnings.extend(counts.into_iter().map(|(name, n)| Warning {
        code: WarningCode::GlyphMissing,
        element: format!(
            "{}, {n} character{}",
            name.replace('_', " "),
            if n == 1 { "" } else { "s" }
        ),
    }));
    warnings.sort();
    warnings.dedup();
}
