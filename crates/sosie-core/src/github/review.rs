use super::code::{RowKind, Suggestion};
use super::comment::{
    box_width, flex_wrap, lay, outline, side_badges, Byname, Chrome, CommentError, Edited, Labels,
    Page, Painter, Part, Role, Text, DARK, LABEL_HEIGHT, LIGHT, MEDIUM, NAME_CONTENT, SMALL,
};
use super::markdown::{
    code_inlines, line_boxes, merge_marks, render_markdown_with, report_notdef, snap_background,
    CodeInlines, Geometry, LineBox, MediaSpent, Options, Report, Underline, Warning,
};
use super::markup::{self, Root};
use super::octicon;
use super::reactions::{self, ReactionGeometry, Reactions};
use super::rules::{self, DiffPalette, Palette};
use super::soft_wrap;
use super::time::{relative_label, Instant};
use super::warning::WarningCode;
use crate::chart::Theme;
use crate::color::Rgba;
use crate::display::{DisplayList, Item, Radii, Rect, Shape};
use crate::fonts::{FamilyList, Fonts};
use crate::limits::LimitError;
use crate::paint::{decode_image, Bitmap};
use crate::text::{Inline, OverflowWrap, TextStyle, WhiteSpace, WordBreak};
use std::sync::Arc;

pub const VERIFIED_THREADS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Comment,
    Approve,
    RequestChanges,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: RowKind,
    pub left: Option<u32>,
    pub right: Option<u32>,
    pub html: String,
}

impl DiffRow {
    fn number(&self, side: Side) -> Option<u32> {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Person<'a> {
    pub login: &'a str,
    pub avatar: Option<&'a [u8]>,
    pub badges: &'a [String],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadLabel {
    Outdated,
    Resolved,
}

impl ThreadLabel {
    pub fn text(self) -> &'static str {
        match self {
            ThreadLabel::Outdated => "Outdated",
            ThreadLabel::Resolved => "Resolved",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply<'a> {
    pub author: Person<'a>,
    pub created_at: Instant,
    pub body_html: &'a str,
    pub reactions: Reactions,
    pub edited: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thread<'a> {
    pub path: &'a str,
    pub label: Option<ThreadLabel>,
    pub collapsed: bool,
    pub rows: &'a [DiffRow],
    pub range: Option<(Side, Side)>,
    pub body_html: &'a str,
    pub suggestions: &'a [Suggestion],
    pub replies: &'a [Reply<'a>],
    pub reactions: Reactions,
    pub edited: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Review<'a> {
    pub event: Event,
    pub reviewer_is_author: bool,
    pub author: Person<'a>,
    pub created_at: Instant,
    pub now: Instant,
    pub body_html: Option<&'a str>,
    pub threads: &'a [Thread<'a>],
    pub reactions: Reactions,
    pub edited: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThreadGeometry {
    pub rect: Rect,
    pub header: Rect,
    pub tag: Option<Rect>,
    pub label: Option<Rect>,
    pub rows: Vec<Rect>,
    pub row_lines: Vec<Vec<LineBox>>,
    pub comment_header: Rect,
    pub body: Rect,
    pub markdown: Geometry,
    pub reactions: Option<ReactionGeometry>,
    pub replies: Vec<ReplyGeometry>,
}

impl ThreadGeometry {
    fn moved(self, dx: f32) -> ThreadGeometry {
        let at = |r: Rect| r.moved(dx, 0.0);
        ThreadGeometry {
            rect: at(self.rect),
            header: at(self.header),
            tag: self.tag.map(at),
            label: self.label.map(at),
            rows: self.rows.into_iter().map(at).collect(),
            row_lines: self
                .row_lines
                .into_iter()
                .map(|line| {
                    line.into_iter()
                        .map(|b| LineBox { x: b.x + dx, ..b })
                        .collect()
                })
                .collect(),
            comment_header: at(self.comment_header),
            body: at(self.body),
            markdown: self.markdown,
            reactions: self.reactions.map(|r| r.moved(dx, 0.0)),
            replies: self
                .replies
                .into_iter()
                .map(|r| ReplyGeometry {
                    header: at(r.header),
                    body: at(r.body),
                    reactions: r.reactions.map(|g| g.moved(dx, 0.0)),
                    ..r
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplyGeometry {
    pub header: Rect,
    pub body: Rect,
    pub markdown: Geometry,
    pub reactions: Option<ReactionGeometry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BodyGeometry {
    pub rect: Rect,
    pub header: Rect,
    pub body: Rect,
    pub markdown: Geometry,
    pub reactions: Option<ReactionGeometry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewGeometry {
    pub summary: Option<Rect>,
    pub body: Option<BodyGeometry>,
    pub threads: Vec<ThreadGeometry>,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub list: DisplayList,
    pub report: Report,
    pub geometry: ReviewGeometry,
}

const RADIUS: f32 = 6.0;
const THREAD_INSET: f32 = 40.0;
const THREAD_GAP: f32 = 16.0;
const PATH_X: f32 = 45.0;
const LABEL_ROW: f32 = 35.0;
const ROW: f32 = 20.0;
const HUNK_ROW: f32 = 28.0;
const NUM_WIDTH: f32 = 50.0;
const NUM_PADDING: f32 = 10.0;
const CODE_PADDING: f32 = 22.0;
const CODE_PADDING_RIGHT: f32 = 10.0;
const ICON: f32 = 16.0;
const MARKER_X: f32 = 8.0;
const MARKER_TOP: f32 = 1.0;
const CODE_SIZE: f32 = 12.0;
const CODE_TAB: u32 = 4;
const MARK_RADIUS: f32 = 3.0;
const GROUP_X: f32 = 12.0;
const GROUP_RIGHT: f32 = 16.0;
const GROUP_TOP: f32 = 16.0;
const AVATAR: f32 = 24.0;
const AVATAR_GAP: f32 = 8.0;
const FLEX_GAP: f32 = 4.0;
const H3_PADDING: f32 = 8.0;
const BODY_X: f32 = 36.0;
const BODY_PADDING_TOP: f32 = 4.0;
const AFTER_BODY: f32 = 8.0 + 16.0;
const ACTIONS: f32 = 24.0;
const ACTIONS_GAP: f32 = 8.0;
const RIGHT_PADDING: f32 = 16.0;
const LINE: f32 = 21.0;
const AUTHOR_LINE: f32 = 19.0;
const TIMELINE_X: f32 = 16.0;
const BADGE: f32 = 32.0;
const BADGE_TOP: f32 = 16.0;
const BADGE_BORDER: f32 = 2.0;
const SUMMARY_X: f32 = 41.0;
const SUMMARY_TOP: f32 = 21.0;
const SUMMARY_BOTTOM: f32 = 16.0;
const BUTTON_HEIGHT: f32 = 28.0;
const BUTTON_LINE: f32 = 19.5;
const BUTTON_PADDING: f32 = 8.0;
const BUTTON_BORDER: f32 = 1.0;
const BUTTON_GAP: f32 = 16.0;
const BOX_TOP: f32 = 5.0;
const BOX_BOTTOM: f32 = 16.0;
const BOX_INSET: f32 = 16.0;
const BOX_HEADER: f32 = 37.0;
const CARET: f32 = 8.0;
const CARET_X: f32 = 17.0;
const TAG_GAP: f32 = 8.0;
const REPLY_GAP: f32 = 16.0;
const REPLY_TOP: f32 = 8.0;
const THREAD_LINE_X: f32 = 23.0;
const THREAD_LINE_TOP: f32 = 31.0;
const THREAD_LINE_W: f32 = 3.0;

struct Ctx<'a> {
    fonts: &'a Fonts,
    opts: &'a Options,
    chrome: &'static Chrome,
    diff: &'static DiffPalette,
    pal: &'static Palette,
    mono: FamilyList,
    viewport: f32,
    warnings: Vec<Warning>,
    clipped: usize,
    media: MediaSpent,
}

fn palettes(theme: Theme) -> (&'static Chrome, &'static DiffPalette, &'static Palette) {
    match theme {
        Theme::Light => (&LIGHT, &rules::DIFF_LIGHT, &rules::LIGHT),
        Theme::Dark => (&DARK, &rules::DIFF_DARK, &rules::DARK),
    }
}

fn painter<'a>(fonts: &'a Fonts, opts: &Options) -> Painter<'a> {
    let lift = (opts.page_y * opts.dpr).round() / opts.dpr;
    Painter {
        fonts,
        dpr: opts.dpr,
        lift,
        origin: opts.page_y - lift,
        sans: FamilyList::parse(rules::SANS),
        items: Vec::new(),
        parts: Vec::new(),
    }
}

fn fill(p: &mut Painter<'_>, r: Rect, radii: Radii, color: Rgba) {
    let rect = p.rect(r);
    p.items.push(Item::Fill {
        shape: Shape { rect, radii },
        color,
    });
}

fn icon(p: &mut Painter<'_>, d: &str, x: f32, y: f32, color: Rgba) {
    let polygons = octicon::polygons(d, 1.0, x, p.snap(y + p.origin));
    p.items.push(Item::Polygons { polygons, color });
}

fn arrow(p: &mut Painter<'_>, collapsed: bool, x: f32, y: f32, color: Rgba) {
    let y = p.snap(y + p.origin);
    let mut polygons = octicon::polygons(octicon::CHEVRON_RIGHT, 1.0, x, y);
    if !collapsed {
        let [cx, cy] = [x + ICON / 2.0, y + ICON / 2.0];
        for point in polygons.iter_mut().flatten() {
            *point = [cx + cy - point[1], cy - cx + point[0]];
        }
    }
    p.items.push(Item::Polygons { polygons, color });
}

fn avatar_image(
    p: &mut Painter<'_>,
    bitmap: Option<&Arc<Bitmap>>,
    chrome: &Chrome,
    radius: f32,
    x: f32,
    y: f32,
) {
    let r = Rect {
        x,
        y,
        w: AVATAR,
        h: AVATAR,
    };
    let snapped = p.rect(r);
    let circle = Shape {
        rect: snapped,
        radii: Radii::all(radius),
    };
    match bitmap {
        Some(bitmap) => p.items.push(Item::Image {
            rect: snapped,
            clip: circle,
            bitmap: bitmap.clone(),
        }),
        None => p.items.push(Item::Fill {
            shape: circle,
            color: chrome.placeholder,
        }),
    }
    p.items.push(Item::Border {
        shape: Shape {
            rect: Rect {
                x: snapped.x - 1.0,
                y: snapped.y - 1.0,
                w: snapped.w + 2.0,
                h: snapped.h + 2.0,
            },
            radii: Radii::all(radius + 1.0),
        },
        width: 1.0,
        color: chrome.avatar_ring,
    });
    p.part(Role::Avatar, r, "");
}

fn soft_wraps(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    let find = |table: &[(&str, bool)], key: &str| {
        table.iter().find(|(k, _)| *k == key).map(|&(_, wrap)| wrap)
    };
    find(&soft_wrap::FILENAMES, name)
        .or_else(|| {
            lower
                .match_indices('.')
                .find_map(|(i, _)| find(&soft_wrap::EXTENSIONS, &lower[i..]))
        })
        .unwrap_or(false)
}

fn styled(text: &str, style: TextStyle) -> Inline {
    Inline::Text {
        text: text.to_string(),
        style,
    }
}

#[derive(Clone, Copy)]
enum Head<'a> {
    Avatar,
    Author,
    Action,
    Edited(&'a Edited),
}

struct Byline {
    name: Byname,
    lines: Text,
    time: Text,
    time_at: (f32, usize),
}

fn name_action(
    p: &Painter<'_>,
    chrome: &Chrome,
    name: &Byname,
    action: &str,
    width: f32,
) -> Result<Text, CommentError> {
    let muted = p.style(14.0, LINE, 400, chrome.muted);
    let bold = p.style(14.0, LINE, rules::STRONG_WEIGHT, chrome.fg);
    let mut inlines = name.inlines(bold);
    inlines.push(styled(&format!(" {action}"), muted.clone()));
    lay(
        p,
        &inlines,
        muted,
        width,
        OverflowWrap::Anywhere,
        WordBreak::Normal,
    )
}

fn byline(
    p: &Painter<'_>,
    chrome: &Chrome,
    author: &Person<'_>,
    action: &str,
    time: &str,
    width: f32,
) -> Result<Byline, CommentError> {
    let name = Byname::new(p, author.login, author.badges, chrome)?;
    let lines = name_action(p, chrome, &name, action, width)?;
    let muted = p.style(14.0, LINE, 400, chrome.muted);
    let mut pre = muted.clone();
    pre.white_space = WhiteSpace::Pre;
    let space = p.text(" ", pre.clone(), pre)?.width;
    let time = p.text(time, muted.clone(), muted)?;
    let last = lines.laid.lines.len().saturating_sub(1);
    let end = lines.laid.lines.last().map_or(0.0, |l| l.advance);
    let time_at = if end + space + time.width <= width {
        (end + space, last)
    } else {
        (0.0, last + 1)
    };
    Ok(Byline {
        name,
        lines,
        time,
        time_at,
    })
}

impl Byline {
    fn time_top(&self) -> f32 {
        let laid = &self.lines.laid;
        laid.lines
            .get(self.time_at.1)
            .map_or(laid.height, |l| l.top)
    }

    fn height(&self) -> f32 {
        let laid = &self.lines.laid;
        match self.time_at.1 < laid.lines.len() {
            true => laid.height,
            false => laid.height + LINE,
        }
    }

    fn paint(&self, p: &mut Painter<'_>, chrome: &Chrome, x: f32, top: f32, label: &str) {
        self.name.paint(p, &self.lines, x, top, chrome);
        let tx = x + self.time_at.0;
        let ty = top + self.time_top();
        p.paint_text(&self.time, tx, ty, Some((14.0, chrome.muted)));
        p.part(
            Role::Time,
            Rect {
                x: tx,
                y: ty + (LINE - AUTHOR_LINE) / 2.0,
                w: self.time.width,
                h: AUTHOR_LINE,
            },
            label,
        );
    }
}

fn badge_width(labels: &Labels) -> f32 {
    labels.widths.iter().map(|w| w + FLEX_GAP).sum()
}

fn right_block(labels: &Labels) -> f32 {
    RIGHT_PADDING + badge_width(labels) + ACTIONS_GAP + ACTIONS
}

fn badge_row(
    p: &mut Painter<'_>,
    chrome: &Chrome,
    labels: &Labels,
    badges: &[String],
    right: f32,
    center: f32,
) {
    let control = Rect {
        x: right - ACTIONS,
        y: (center - LINE / 2.0).floor(),
        w: ACTIONS,
        h: LINE,
    };
    p.part(Role::Control, control, "");
    let mut xs = Vec::with_capacity(labels.widths.len());
    let mut at = control.x - ACTIONS_GAP - badge_width(labels);
    for w in &labels.widths {
        at += FLEX_GAP;
        xs.push(at);
        at += w;
    }
    labels.paint(
        p,
        badges,
        &xs,
        (center - LABEL_HEIGHT / 2.0).round(),
        chrome.border,
    );
}

fn under_fill(p: &Painter<'_>, under: &mut Vec<Item>, r: Rect, color: Rgba) {
    under.push(Item::Fill {
        shape: Shape {
            rect: p.rect(r),
            radii: Radii::default(),
        },
        color,
    });
}

impl Ctx<'_> {
    fn badges(&self, badges: &[String]) -> Vec<String> {
        match self.viewport < SMALL {
            true => Vec::new(),
            false => side_badges(badges),
        }
    }

    fn mono(&self, line: f32, color: Rgba) -> TextStyle {
        TextStyle {
            family: self.mono.clone(),
            size: CODE_SIZE,
            line_height: line,
            weight: 400,
            italic: false,
            color,
            white_space: WhiteSpace::Pre,
            tab_size: CODE_TAB,
            background: None,
        }
    }

    fn markdown(
        &mut self,
        html: &str,
        suggestions: &[Suggestion],
        width: f32,
        page_y: f32,
    ) -> Result<super::markdown::Rendered, CommentError> {
        let limits = &self.opts.limits;
        let md = render_markdown_with(
            self.fonts,
            html,
            &Options {
                width,
                page_y: page_y.rem_euclid(1.0),
                limits: crate::limits::Limits {
                    min_width: width.min(self.opts.limits.min_width),
                    max_media_retained: limits
                        .max_media_retained
                        .saturating_sub(self.media.retained),
                    max_media_decoded: limits.max_media_decoded.saturating_sub(self.media.decoded),
                    ..*limits
                },
                surface: super::markdown::Surface::PullRequest,
                ..self.opts.clone()
            },
            suggestions,
        )?;
        self.warnings.extend(md.report.warnings.iter().cloned());
        self.clipped += md.report.clipped_lines;
        self.media.retained += md.media.retained;
        self.media.decoded += md.media.decoded;
        Ok(md)
    }

    fn row_text(
        &self,
        p: &Painter<'_>,
        row: &DiffRow,
        wrap: Option<f32>,
    ) -> Result<(Text, Vec<Option<Underline>>), CommentError> {
        let (word, color) = match row.kind {
            RowKind::Addition => (self.diff.addition_word, self.diff.fg),
            RowKind::Deletion => (self.diff.deletion_word, self.diff.fg),
            RowKind::Hunk => (Rgba::TRANSPARENT, self.diff.hunk_fg),
            RowKind::Context => (Rgba::TRANSPARENT, self.diff.fg),
        };
        let mut base = self.mono(ROW, color);
        let (width, overflow) = match wrap {
            Some(w) if row.kind != RowKind::Hunk => {
                base.white_space = WhiteSpace::PreWrap;
                (w.max(1.0), OverflowWrap::Anywhere)
            }
            _ => (1_000_000.0, OverflowWrap::Normal),
        };
        let max = self.opts.limits.max_nesting;
        let CodeInlines {
            inlines,
            underlines,
        } = if row.kind == RowKind::Hunk {
            let text = super::code::text_of(&row.html, max)
                .map_err(|depth| LimitError::Nesting { depth, max })?;
            CodeInlines {
                inlines: vec![styled(&text, base.clone())],
                underlines: vec![None],
            }
        } else {
            code_inlines(self.pal, &row.html, &base, word, MARK_RADIUS, max)?
        };
        let text = lay(p, &inlines, base, width, overflow, WordBreak::Normal)?;
        Ok((text, underlines))
    }

    fn code_row(
        &mut self,
        p: &mut Painter<'_>,
        text: &Text,
        underlines: &[Option<Underline>],
        x: f32,
        top: f32,
        clip_right: f32,
    ) {
        let clipped = text
            .laid
            .lines
            .iter()
            .filter(|l| l.segments.iter().any(|g| x + g.x1 > clip_right + 0.01))
            .count();
        if clipped > 0 {
            self.clipped += clipped;
            self.warnings.push(Warning {
                code: WarningCode::OverflowClipped,
                element: "diff".to_string(),
            });
        }
        let clip = Rect {
            x,
            y: top + p.origin,
            w: (clip_right - x).max(0.0),
            h: text.laid.height.max(ROW),
        };
        p.items.push(Item::ClipText { rect: Some(clip) });
        let start = p.items.len();
        p.paint_text(text, x, top, None);
        merge_marks(&mut p.items, start);
        let row = p.items.split_off(start);
        let row = row
            .into_iter()
            .map(|item| snap_background(item, |v| p.snap(v)));
        let row: Vec<Item> = row.collect();
        p.items.extend(row);
        p.items.push(Item::ClipText { rect: None });
        p.paint_underlines(text, x, top, CODE_SIZE, underlines, clip_right);
    }

    #[allow(clippy::too_many_arguments)]
    fn thread(
        &mut self,
        p: &mut Painter<'_>,
        author: &Person<'_>,
        avatar: Option<&Arc<Bitmap>>,
        time: &str,
        now: Instant,
        t: &Thread<'_>,
        x0: f32,
        y0: f32,
        width: f32,
    ) -> Result<ThreadGeometry, CommentError> {
        let chrome = self.chrome;
        let diff = self.diff;
        let inner = width - 2.0;
        let start = p.items.len();
        let mut under = Vec::new();

        let path_style = TextStyle {
            white_space: WhiteSpace::Normal,
            ..self.mono(18.0, chrome.fg)
        };
        let path = lay(
            p,
            &[styled(t.path, path_style.clone())],
            path_style,
            (inner - PATH_X - 15.0).max(1.0),
            OverflowWrap::Anywhere,
            WordBreak::BreakAll,
        )?;
        let tag = t
            .label
            .map(|label| {
                let (color, border) = match label {
                    ThreadLabel::Outdated => (diff.attention, diff.attention_border),
                    ThreadLabel::Resolved => (chrome.muted, chrome.border),
                };
                let names = [label.text().to_string()];
                Labels::new(p, &names, color, 18.0).map(|labels| (labels, names, border))
            })
            .transpose()?;
        let path_h = path.laid.height;
        let (span_h, path_dy, tag_at) = match &tag {
            None => (path_h, 0.0, None),
            Some((labels, ..)) => {
                let span_w = inner - PATH_X - 7.0;
                let w = labels.widths[0];
                if path.laid.lines.len() <= 1 && path.width + TAG_GAP + w <= span_w {
                    let h = path_h.max(LABEL_HEIGHT);
                    let at = (path.width + TAG_GAP, (h - LABEL_HEIGHT) / 2.0);
                    (h, (h - path_h) / 2.0, Some(at))
                } else {
                    (path_h + LABEL_HEIGHT, 0.0, Some((0.0, path_h)))
                }
            }
        };
        let content = span_h.max(BUTTON_HEIGHT);
        let header_h = content + 16.0;
        let header = Rect {
            x: x0 + 1.0,
            y: y0 + 1.0,
            w: inner,
            h: header_h,
        };
        arrow(p, t.collapsed, x0 + 15.0, y0 + 15.0, chrome.muted);
        let span_top = y0 + 9.0 + (content - span_h) / 2.0;
        p.paint_text(&path, x0 + PATH_X, span_top + path_dy, None);
        let tag = match (tag, tag_at) {
            (Some((labels, names, border)), Some((dx, dy))) => {
                let x = x0 + PATH_X + dx;
                labels.paint(p, &names, &[x], span_top + dy, border);
                Some(Rect {
                    x,
                    y: span_top + dy,
                    w: labels.widths[0],
                    h: LABEL_HEIGHT,
                })
            }
            _ => None,
        };
        let mut y = y0 + 1.0 + header_h;

        if t.collapsed {
            let rect = Rect {
                x: x0,
                y: y0,
                w: width,
                h: header_h + 2.0,
            };
            self.frame(p, start, Vec::new(), rect, header, Radii::all(RADIUS - 1.0));
            return Ok(ThreadGeometry {
                rect,
                header,
                tag,
                label: None,
                rows: Vec::new(),
                row_lines: Vec::new(),
                comment_header: Rect::default(),
                body: Rect::default(),
                markdown: Geometry::default(),
                reactions: None,
                replies: Vec::new(),
            });
        }

        let mut label = None;
        if let (Some((start_side, end_side)), Some(first), Some(last)) =
            (t.range, t.rows.first(), t.rows.last())
        {
            let end = |row: &DiffRow, side: Side| -> (String, Rgba) {
                let n = row.number(side).unwrap_or(0);
                match row.kind {
                    RowKind::Addition => (format!("+{n}"), diff.success),
                    RowKind::Deletion => (format!("-{n}"), diff.danger),
                    _ => (n.to_string(), chrome.muted),
                }
            };
            let (a, ac) = end(first, start_side);
            let (b, bc) = end(last, end_side);
            let muted = p.style(12.0, 18.0, 400, chrome.muted);
            let text = lay(
                p,
                &[
                    styled("Comment on lines ", muted.clone()),
                    styled(&a, p.style(12.0, 18.0, 400, ac)),
                    styled(" to ", muted.clone()),
                    styled(&b, p.style(12.0, 18.0, 400, bc)),
                ],
                muted,
                (inner - 32.0).max(1.0),
                OverflowWrap::Normal,
                WordBreak::Normal,
            )?;
            let h = (text.laid.height + 17.0).max(LABEL_ROW);
            p.paint_text(&text, x0 + 17.0, y + 8.0, None);
            under_fill(
                p,
                &mut under,
                Rect {
                    x: x0 + 1.0,
                    y: y + h - 1.0,
                    w: inner,
                    h: 1.0,
                },
                chrome.border,
            );
            label = Some(Rect {
                x: x0 + 17.0,
                y: y + 8.0,
                w: text.width,
                h: text.laid.height,
            });
            y += h;
        }

        let mut row_rects = Vec::with_capacity(t.rows.len());
        let mut row_lines = Vec::with_capacity(t.rows.len());
        self.opts
            .canvas(self.fonts, width, y + min_rows_height(t.rows))?;
        if !t.rows.is_empty() {
            let muted_num = self.mono(ROW, diff.muted);
            let strong_num = self.mono(ROW, diff.fg);
            let code_x = x0 + 1.0 + 2.0 * NUM_WIDTH;
            let right = x0 + width - 1.0;
            let text_x = code_x + CODE_PADDING;
            let wrap = soft_wraps(t.path).then_some(right - text_x - CODE_PADDING_RIGHT);
            for row in t.rows {
                let max = self.opts.limits.max_nesting;
                let found = markup::check(&row.html, Root::Row, max)
                    .map_err(|depth| LimitError::Nesting { depth, max })?;
                self.warnings.extend(found);
                let (text, underlines) = self.row_text(p, row, wrap)?;
                let h = if row.kind == RowKind::Hunk {
                    HUNK_ROW
                } else {
                    text.laid.height.max(ROW)
                };
                let colors = match row.kind {
                    RowKind::Addition => Some((diff.addition_num, diff.addition_line)),
                    RowKind::Deletion => Some((diff.deletion_num, diff.deletion_line)),
                    RowKind::Hunk => Some((diff.hunk_num, diff.hunk_line)),
                    RowKind::Context => None,
                };
                if let Some((num_bg, line_bg)) = colors {
                    under_fill(
                        p,
                        &mut under,
                        Rect {
                            x: x0 + 1.0,
                            y,
                            w: 2.0 * NUM_WIDTH,
                            h,
                        },
                        num_bg,
                    );
                    under_fill(
                        p,
                        &mut under,
                        Rect {
                            x: code_x,
                            y,
                            w: (right - code_x).max(0.0),
                            h,
                        },
                        line_bg,
                    );
                }
                let text_top = if row.kind == RowKind::Hunk {
                    y + (h - ROW) / 2.0
                } else {
                    y
                };
                for (col, n) in [(0.0, row.left), (NUM_WIDTH, row.right)] {
                    let cell = x0 + 1.0 + col;
                    let number = match (row.kind, n) {
                        (RowKind::Hunk, _) => Some("...".to_string()),
                        (_, Some(n)) => Some(n.to_string()),
                        _ => None,
                    };
                    let Some(number) = number else { continue };
                    let num_style = match row.kind {
                        RowKind::Addition | RowKind::Deletion => &strong_num,
                        _ => &muted_num,
                    };
                    let num = p.text(&number, num_style.clone(), num_style.clone())?;
                    let nx = if row.kind == RowKind::Hunk {
                        cell + (NUM_WIDTH - num.width) / 2.0
                    } else {
                        cell + NUM_WIDTH - NUM_PADDING - num.width
                    };
                    p.paint_text(&num, nx, text_top, None);
                }
                let marker = match row.kind {
                    RowKind::Addition => Some("+"),
                    RowKind::Deletion => Some("-"),
                    _ => None,
                };
                if let Some(m) = marker {
                    let style = self.mono(ROW, diff.fg);
                    let mt = p.text(m, style.clone(), style)?;
                    p.paint_text(&mt, code_x + MARKER_X, text_top + MARKER_TOP, None);
                }
                self.code_row(p, &text, &underlines, text_x, text_top, right);
                row_lines.push(line_boxes(&text.laid, text_x));
                row_rects.push(Rect {
                    x: x0 + 1.0,
                    y,
                    w: inner,
                    h,
                });
                y += h;
            }
            under_fill(
                p,
                &mut under,
                Rect {
                    x: x0 + 1.0,
                    y,
                    w: inner,
                    h: 1.0,
                },
                chrome.border,
            );
            y += 1.0;
        }

        let root = self.group(
            p,
            author,
            avatar,
            time,
            t.edited,
            t.body_html,
            t.suggestions,
            &t.reactions,
            x0,
            y + GROUP_TOP,
            width,
        )?;
        let mut box_top = y;
        let mut end = root.end;
        let mut replies = Vec::with_capacity(t.replies.len());
        for r in t.replies {
            let next = end + REPLY_GAP;
            under_fill(
                p,
                &mut under,
                Rect {
                    x: x0 + 1.0 + THREAD_LINE_X,
                    y: box_top + THREAD_LINE_TOP,
                    w: THREAD_LINE_W,
                    h: next - box_top,
                },
                chrome.header,
            );
            let bitmap = decode(&self.opts.limits, r.author.avatar)?;
            if bitmap.is_none() {
                self.warnings.push(Warning {
                    code: WarningCode::AvatarMissing,
                    element: "img".to_string(),
                });
            }
            let g = self.group(
                p,
                &r.author,
                bitmap.as_ref(),
                &relative_label(r.created_at, now),
                r.edited,
                r.body_html,
                &[],
                &r.reactions,
                x0,
                next + REPLY_TOP,
                width,
            )?;
            box_top = next;
            end = g.end;
            replies.push(ReplyGeometry {
                header: g.header,
                body: g.body,
                markdown: g.markdown,
                reactions: g.reactions,
            });
        }
        let height = end + AFTER_BODY + 1.0 - y0;
        let rect = Rect {
            x: x0,
            y: y0,
            w: width,
            h: height,
        };
        let top_radii = Radii::corners(RADIUS - 1.0, RADIUS - 1.0, 0.0, 0.0);
        self.frame(p, start, under, rect, header, top_radii);
        Ok(ThreadGeometry {
            rect,
            header,
            tag,
            label,
            rows: row_rects,
            row_lines,
            comment_header: root.header,
            body: root.body,
            markdown: root.markdown,
            reactions: root.reactions,
            replies,
        })
    }

    fn frame(
        &self,
        p: &mut Painter<'_>,
        start: usize,
        under: Vec<Item>,
        rect: Rect,
        header: Rect,
        header_radii: Radii,
    ) {
        let chrome = self.chrome;
        let text: Vec<Item> = p.items.drain(start..).collect();
        p.items.push(Item::Fill {
            shape: Shape {
                rect: p.rect(rect),
                radii: Radii::all(RADIUS),
            },
            color: chrome.page,
        });
        p.items.push(Item::Fill {
            shape: Shape {
                rect: p.rect(header),
                radii: header_radii,
            },
            color: chrome.header,
        });
        p.items.extend(under);
        p.items.extend(text);
        p.border(rect, Radii::all(RADIUS), chrome.border);
    }

    #[allow(clippy::too_many_arguments)]
    fn group(
        &mut self,
        p: &mut Painter<'_>,
        author: &Person<'_>,
        avatar: Option<&Arc<Bitmap>>,
        time: &str,
        edited: bool,
        body_html: &str,
        suggestions: &[Suggestion],
        reactions: &Reactions,
        x0: f32,
        top: f32,
        width: f32,
    ) -> Result<Group, CommentError> {
        let chrome = self.chrome;
        let group_x = x0 + 1.0 + GROUP_X;
        let group_right = x0 + width - 1.0 - GROUP_RIGHT;
        let badges = self.badges(author.badges);
        let labels = Labels::new(p, &badges, chrome.fg, 18.0)?;
        let h3_w = (group_right - group_x - right_block(&labels)).max(0.0);
        let name = Byname::new(p, author.login, author.badges, chrome)?;
        let mut signed = name.lay(p, chrome, rules::STRONG_WEIGHT, f32::INFINITY)?;
        let muted = p.style(14.0, AUTHOR_LINE, 400, chrome.muted);
        let stamp = p.text(time, muted.clone(), muted)?;
        let edited = match edited {
            true => Some(Edited::new(p, chrome)?),
            false => None,
        };
        let items = 3 + usize::from(edited.is_some());
        let mut rows: Vec<f32> = Vec::new();
        let mut placed: Vec<(f32, usize)> = Vec::with_capacity(items);
        let mut cursor = f32::INFINITY;
        for k in 0..items {
            let (w, h) = match (k, &edited) {
                (0, _) => (AVATAR + AVATAR_GAP, AVATAR),
                (1, _) => (signed.width, signed.laid.height),
                (2, _) => (stamp.width, LINE),
                (_, e) => (e.as_ref().map_or(0.0, Edited::width), LINE),
            };
            let at = cursor + FLEX_GAP;
            match rows.last_mut() {
                Some(row) if at + w <= h3_w => {
                    *row = row.max(h);
                    placed.push((at, rows.len() - 1));
                    cursor = at + w;
                }
                _ => {
                    let (w, h) = match k == 1 && w > h3_w {
                        true => {
                            let fit = h3_w.max(1.0);
                            signed = name.lay(p, chrome, rules::STRONG_WEIGHT, fit)?;
                            (fit, signed.laid.height)
                        }
                        false => (w, h),
                    };
                    rows.push(h);
                    placed.push((0.0, rows.len() - 1));
                    cursor = w;
                }
            }
        }
        let mut row_tops = Vec::with_capacity(rows.len());
        let mut at = top + H3_PADDING;
        for h in &rows {
            row_tops.push(at);
            at += h + FLEX_GAP;
        }
        let h3_h = at - FLEX_GAP + H3_PADDING - top;
        let centered = |k: usize, h: f32| {
            let r = placed[k].1;
            row_tops[r] + (rows[r] - h) / 2.0
        };
        avatar_image(
            p,
            avatar,
            chrome,
            name.avatar_radius(AVATAR),
            group_x + placed[0].0,
            centered(0, AVATAR),
        );
        name.paint(
            p,
            &signed,
            group_x + placed[1].0,
            centered(1, signed.laid.height),
            chrome,
        );
        let time_at = Rect {
            x: group_x + placed[2].0,
            y: centered(2, LINE) + 1.0,
            w: stamp.width,
            h: AUTHOR_LINE,
        };
        p.paint_text(&stamp, time_at.x, time_at.y, Some((14.0, chrome.muted)));
        p.part(Role::Time, time_at, time);
        if let Some(e) = &edited {
            e.paint(p, group_x + placed[3].0, centered(3, LINE), chrome);
        }
        badge_row(p, chrome, &labels, &badges, group_right, top + h3_h / 2.0);

        let body_x = group_x + BODY_X;
        let body_w = (group_right - body_x).max(1.0);
        let body_top = top + h3_h + BODY_PADDING_TOP;
        let md = self.markdown(body_html, suggestions, body_w, self.opts.page_y + body_top)?;
        let body_h = md.report.height;
        for mut item in md.list.items {
            item.translate(body_x, body_top);
            p.items.push(item);
        }
        let row = reactions::rails_row(
            p,
            self.opts.theme,
            reactions,
            body_x,
            body_top + body_h + reactions::ROW_GAP,
            body_w,
        )?;
        Ok(Group {
            header: Rect {
                x: group_x,
                y: top,
                w: h3_w,
                h: h3_h,
            },
            body: Rect {
                x: body_x,
                y: body_top - BODY_PADDING_TOP,
                w: body_w,
                h: body_h + BODY_PADDING_TOP,
            },
            markdown: md.geometry,
            end: body_top + body_h + row.as_ref().map_or(0.0, |r| r.row.h),
            reactions: row,
        })
    }
}

struct Group {
    header: Rect,
    body: Rect,
    markdown: Geometry,
    end: f32,
    reactions: Option<ReactionGeometry>,
}

fn decode(
    limits: &crate::limits::Limits,
    bytes: Option<&[u8]>,
) -> Result<Option<Arc<Bitmap>>, CommentError> {
    bytes
        .map(|b| {
            decode_image(b, limits)
                .map(Arc::new)
                .map_err(CommentError::Avatar)
        })
        .transpose()
}

fn finish(
    ctx: Ctx<'_>,
    p: Painter<'_>,
    width: f32,
    height: f32,
    summary: Option<Rect>,
    body: Option<BodyGeometry>,
    threads: Vec<ThreadGeometry>,
) -> Result<Rendered, CommentError> {
    let canvas = ctx.opts.canvas(ctx.fonts, width, height)?;
    let mut warnings = ctx.warnings;
    let mut list = DisplayList::new(width, height, ctx.chrome.page);
    list.items = p.items;
    report_notdef(&mut warnings, &list.items, ctx.fonts, ctx.opts.dpr, canvas);
    Ok(Rendered {
        list,
        report: Report {
            width,
            height,
            warnings,
            clipped_lines: ctx.clipped,
        },
        geometry: ReviewGeometry {
            summary,
            body,
            threads,
            parts: p.parts,
        },
    })
}

fn context<'a>(fonts: &'a Fonts, opts: &'a Options) -> Result<Ctx<'a>, CommentError> {
    let limits = &opts.limits;
    limits.page_y(opts.page_y)?;
    limits.surface(opts.width, opts.font_scale)?;
    let (chrome, diff, pal) = palettes(opts.theme);
    Ok(Ctx {
        fonts,
        opts,
        chrome,
        diff,
        pal,
        mono: FamilyList::parse(rules::MONO),
        viewport: opts.width,
        warnings: Vec::new(),
        clipped: 0,
        media: MediaSpent::default(),
    })
}

fn min_rows_height(rows: &[DiffRow]) -> f32 {
    rows.iter()
        .map(|r| {
            if r.kind == RowKind::Hunk {
                HUNK_ROW
            } else {
                ROW
            }
        })
        .sum()
}

fn check_fields(opts: &Options, t: &Thread<'_>) -> Result<(), LimitError> {
    let rows = t.rows.iter().map(|r| r.html.as_str());
    let suggested = t
        .suggestions
        .iter()
        .flat_map(|s| &s.rows)
        .map(|r| r.html.as_str());
    std::iter::once(t.body_html)
        .chain(t.replies.iter().map(|r| r.body_html))
        .chain(rows)
        .chain(suggested)
        .try_for_each(|html| opts.limits.html(html))
}

pub fn thread_width(viewport: f32) -> f32 {
    box_width(Page::Pull, viewport) - THREAD_INSET
}

pub fn render_thread(
    fonts: &Fonts,
    author: &Person<'_>,
    created_at: Instant,
    now: Instant,
    thread: &Thread<'_>,
    opts: &Options,
) -> Result<Rendered, CommentError> {
    check_fields(opts, thread)?;
    let mut ctx = context(fonts, opts)?;
    let avatar = decode(&opts.limits, author.avatar)?;
    if avatar.is_none() && !thread.collapsed {
        ctx.warnings.push(Warning {
            code: WarningCode::AvatarMissing,
            element: "img".to_string(),
        });
    }
    let width = thread_width(opts.width);
    let mut p = painter(fonts, opts);
    let label = relative_label(created_at, now);
    let g = ctx.thread(
        &mut p,
        author,
        avatar.as_ref(),
        &label,
        now,
        thread,
        0.0,
        0.0,
        width,
    )?;
    if opts.linked && !thread.collapsed {
        let top = g.comment_header.y - GROUP_TOP;
        let bottom = g
            .replies
            .first()
            .map_or(g.rect.h - 1.0, |r| r.header.y - REPLY_TOP);
        let group = p.rect(Rect {
            x: 1.0,
            y: top,
            w: width - 2.0,
            h: bottom - top,
        });
        p.items.push(outline(group, ctx.chrome.accent));
    }
    let height = g.rect.h;
    finish(ctx, p, width, height, None, None, vec![g])
}

pub fn summary_action(event: Event, reviewer_is_author: bool) -> &'static str {
    match event {
        Event::Approve => "approved these changes",
        Event::RequestChanges => "requested changes",
        Event::Comment if reviewer_is_author => "commented",
        Event::Comment => "reviewed",
    }
}

pub fn render_review(
    fonts: &Fonts,
    review: &Review<'_>,
    opts: &Options,
) -> Result<Rendered, CommentError> {
    opts.limits.html(review.body_html.unwrap_or_default())?;
    for t in review.threads {
        check_fields(opts, t)?;
    }
    let mut ctx = context(fonts, opts)?;
    let chrome = ctx.chrome;
    let diff = ctx.diff;
    let avatar = decode(&opts.limits, review.author.avatar)?;
    let wide = opts.width >= MEDIUM;
    let body_html = review.body_html.filter(|b| !b.trim().is_empty());
    let draws_avatar =
        review.threads.iter().any(|t| !t.collapsed) || (body_html.is_some() && !wide);
    if avatar.is_none() && draws_avatar {
        ctx.warnings.push(Warning {
            code: WarningCode::AvatarMissing,
            element: "img".to_string(),
        });
    }
    if review.threads.len() > VERIFIED_THREADS {
        ctx.warnings.push(Warning {
            code: WarningCode::ReviewSizeUnverified,
            element: "review".to_string(),
        });
    }
    if review.event != Event::Comment {
        ctx.warnings.push(Warning {
            code: WarningCode::ReviewSummaryDerived,
            element: "TimelineItem".to_string(),
        });
    }
    let width = box_width(Page::Pull, opts.width);
    let mut p = painter(fonts, opts);
    let mut under = Vec::new();
    let label = relative_label(review.created_at, review.now);
    let action = summary_action(review.event, review.reviewer_is_author);

    let body_w = width - SUMMARY_X;
    let button_style = p.style(12.0, BUTTON_LINE, 500, chrome.button_fg);
    let button = p.text("View reviewed changes", button_style.clone(), button_style)?;
    let button_w = button.width + 2.0 * (BUTTON_PADDING + BUTTON_BORDER);
    let text_w = if wide {
        (body_w - BUTTON_GAP - button_w).max(1.0)
    } else {
        body_w
    };
    let line = byline(&p, chrome, &review.author, action, &label, text_w)?;
    let text_h = line.height();
    let (button_at, summary_h, text_top) = if wide {
        let h = text_h.max(BUTTON_HEIGHT);
        (
            (width - button_w, SUMMARY_TOP),
            h,
            SUMMARY_TOP + (h - text_h) / 2.0,
        )
    } else {
        (
            (SUMMARY_X, SUMMARY_TOP + text_h + 8.0),
            text_h + 8.0 + BUTTON_HEIGHT,
            SUMMARY_TOP,
        )
    };
    let (badge_bg, icon_color, path) = match review.event {
        Event::Comment => (diff.badge, chrome.muted, octicon::EYE),
        Event::Approve => (diff.success_emphasis, diff.on_emphasis, octicon::CHECK),
        Event::RequestChanges => (diff.danger_emphasis, diff.on_emphasis, octicon::FILE_DIFF),
    };
    let badge = Rect {
        x: 1.0,
        y: BADGE_TOP,
        w: BADGE,
        h: BADGE,
    };
    let inset = BADGE_BORDER / 2.0;
    let back = Rect {
        x: badge.x + inset,
        y: badge.y + inset,
        w: BADGE - BADGE_BORDER,
        h: BADGE - BADGE_BORDER,
    };
    fill(&mut p, back, Radii::all(BADGE / 2.0 - inset), badge_bg);
    p.items.push(Item::Border {
        shape: Shape {
            rect: p.rect(badge),
            radii: Radii::all(BADGE / 2.0),
        },
        width: BADGE_BORDER,
        color: ctx.pal.background,
    });
    icon(&mut p, path, badge.x + 8.0, badge.y + 8.0, icon_color);
    line.paint(&mut p, chrome, SUMMARY_X, text_top, &label);
    p.paint_text(
        &button,
        button_at.0 + BUTTON_BORDER + BUTTON_PADDING,
        button_at.1 + (BUTTON_HEIGHT - BUTTON_LINE) / 2.0,
        None,
    );
    p.part(
        Role::Control,
        Rect {
            x: button_at.0,
            y: button_at.1,
            w: button_w,
            h: BUTTON_HEIGHT,
        },
        "View reviewed changes",
    );
    let summary = Rect {
        x: SUMMARY_X,
        y: SUMMARY_TOP,
        w: body_w,
        h: summary_h,
    };
    let mut y = SUMMARY_TOP + summary_h + SUMMARY_BOTTOM;

    let body = match body_html {
        None => None,
        Some(html) => {
            let top = y + BOX_TOP;
            let h3_x = 1.0 + BOX_INSET;
            let badges = ctx.badges(review.author.badges);
            let labels = Labels::new(&p, &badges, chrome.muted, 18.0)?;
            let inner_right = width - 1.0 - BOX_INSET;
            let h3_w = (inner_right - h3_x - right_block(&labels)).max(1.0);
            let name = Byname::new(&p, review.author.login, review.author.badges, chrome)?;
            let mut author = name.lay(&p, chrome, rules::STRONG_WEIGHT, f32::INFINITY)?;
            let full = author.width;
            if full > h3_w {
                author = name.lay(&p, chrome, rules::STRONG_WEIGHT, h3_w)?;
            }
            let muted = p.style(14.0, LINE, 400, chrome.muted);
            let mut action = p.text("left a comment", muted.clone(), muted.clone())?;
            let action_full = action.width;
            if action_full > h3_w {
                action = lay(
                    &p,
                    &[styled("left a comment", muted.clone())],
                    muted,
                    h3_w,
                    OverflowWrap::Normal,
                    WordBreak::Normal,
                )?;
            }
            let edited = match review.edited {
                true => Some(Edited::new(&p, chrome)?),
                false => None,
            };
            let mut items = Vec::with_capacity(4);
            if !wide {
                items.push((Head::Avatar, AVATAR + AVATAR_GAP, AVATAR));
            }
            items.push((Head::Author, full, author.laid.height.max(LINE)));
            items.push((Head::Action, action_full, action.laid.height.max(LINE)));
            if let Some(e) = &edited {
                items.push((Head::Edited(e), e.width(), LINE));
            }
            let (placed, content_h) = flex_wrap(&items, h3_w, FLEX_GAP);
            let h3_h = 2.0 * H3_PADDING + content_h;
            let flex_top = top + 1.0 + H3_PADDING;
            for (head, x, y) in placed {
                let (x, y) = (h3_x + x, flex_top + y);
                match head {
                    Head::Avatar => avatar_image(
                        &mut p,
                        avatar.as_ref(),
                        chrome,
                        name.avatar_radius(AVATAR),
                        x,
                        y,
                    ),
                    Head::Author => name.paint(&mut p, &author, x, y, chrome),
                    Head::Action => {
                        p.paint_text(&action, x, y, None);
                        for l in &action.laid.lines {
                            p.part(
                                Role::Action,
                                Rect {
                                    x,
                                    y: y + l.top + (LINE - NAME_CONTENT) / 2.0,
                                    w: l.advance,
                                    h: NAME_CONTENT,
                                },
                                action.laid.text[l.range.clone()].trim(),
                            );
                        }
                    }
                    Head::Edited(e) => e.paint(&mut p, x, y, chrome),
                }
            }
            let header_h = h3_h.max(BOX_HEADER) + 1.0;
            badge_row(
                &mut p,
                chrome,
                &labels,
                &badges,
                inner_right,
                top + 1.0 + H3_PADDING + LINE / 2.0,
            );
            let header = Rect {
                x: 1.0,
                y: top + 1.0,
                w: width - 2.0,
                h: header_h,
            };
            let md_top = top + 1.0 + header_h + BOX_INSET;
            let md_w = width - 2.0 - 2.0 * BOX_INSET;
            let md = ctx.markdown(html, &[], md_w, opts.page_y + md_top)?;
            for mut item in md.list.items {
                item.translate(1.0 + BOX_INSET, md_top);
                p.items.push(item);
            }
            let row = reactions::rails_row(
                &mut p,
                opts.theme,
                &review.reactions,
                1.0 + BOX_INSET,
                md_top + md.report.height + BOX_INSET,
                width - 2.0 - BOX_INSET,
            )?;
            let row_h = row
                .as_ref()
                .map_or(0.0, |r| r.row.h + reactions::ROW_BOTTOM);
            let box_h = 1.0 + header_h + 2.0 * BOX_INSET + md.report.height + row_h + 1.0;
            let rect = Rect {
                x: 0.0,
                y: top,
                w: width,
                h: box_h,
            };
            under.push(Item::Fill {
                shape: Shape {
                    rect: p.rect(rect),
                    radii: Radii::all(RADIUS),
                },
                color: chrome.page,
            });
            under.push(Item::Fill {
                shape: Shape {
                    rect: p.rect(Rect {
                        h: header_h - 1.0,
                        ..header
                    }),
                    radii: Radii::corners(RADIUS - 1.0, RADIUS - 1.0, 0.0, 0.0),
                },
                color: chrome.header,
            });
            under_fill(
                &p,
                &mut under,
                Rect {
                    y: header.y + header_h - 1.0,
                    h: 1.0,
                    ..header
                },
                chrome.border,
            );
            let edge = if opts.linked {
                chrome.accent_border
            } else {
                chrome.border
            };
            under.push(Item::Border {
                shape: Shape {
                    rect: p.rect(rect),
                    radii: Radii::all(RADIUS),
                },
                width: 1.0,
                color: edge,
            });
            if opts.linked {
                under.push(outline(p.rect(rect), chrome.accent));
            }
            let base = p.snap(top + p.origin);
            under.push(Item::Polygons {
                polygons: vec![vec![
                    [CARET_X - CARET, base + 0.5],
                    [CARET_X, base - CARET],
                    [CARET_X + CARET, base + 0.5],
                ]],
                color: edge,
            });
            under.push(Item::Polygons {
                polygons: vec![vec![
                    [CARET_X - CARET + 1.5, base + 1.0],
                    [CARET_X, base - CARET + 1.5],
                    [CARET_X + CARET - 1.5, base + 1.0],
                ]],
                color: chrome.header,
            });
            y = top + box_h + BOX_BOTTOM;
            Some(BodyGeometry {
                rect,
                header,
                body: Rect {
                    x: 1.0 + BOX_INSET,
                    y: md_top,
                    w: md_w,
                    h: md.report.height,
                },
                markdown: md.geometry,
                reactions: row,
            })
        }
    };

    let mut threads = Vec::with_capacity(review.threads.len());
    let tw = width - THREAD_INSET;
    for t in review.threads {
        let g = ctx.thread(
            &mut p,
            &review.author,
            avatar.as_ref(),
            &label,
            review.now,
            t,
            THREAD_INSET,
            y,
            tw,
        )?;
        y += g.rect.h + THREAD_GAP;
        opts.canvas(fonts, width, y)?;
        threads.push(g);
    }
    let height = y;
    let mut items = vec![Item::Fill {
        shape: Shape {
            rect: p.rect(Rect {
                x: TIMELINE_X,
                y: 0.0,
                w: 2.0,
                h: height,
            }),
            radii: Radii::default(),
        },
        color: diff.line,
    }];
    items.append(&mut under);
    items.append(&mut p.items);
    p.items = items;
    if opts.linked && body.is_some() {
        for item in &mut p.items {
            item.translate(1.0, 0.0);
        }
        for part in &mut p.parts {
            part.rect = part.rect.moved(1.0, 0.0);
        }
        let summary = summary.moved(1.0, 0.0);
        let body = body.map(|b| BodyGeometry {
            rect: b.rect.moved(1.0, 0.0),
            header: b.header.moved(1.0, 0.0),
            body: b.body.moved(1.0, 0.0),
            reactions: b.reactions.map(|r| r.moved(1.0, 0.0)),
            ..b
        });
        let threads = threads.into_iter().map(|t| t.moved(1.0)).collect();
        return finish(ctx, p, width + 2.0, height, Some(summary), body, threads);
    }
    finish(ctx, p, width, height, Some(summary), body, threads)
}
