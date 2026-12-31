use super::markdown::{
    line_thickness, render_markdown, report_notdef, underline_pieces, Geometry, MarkdownError,
    Options, Report, Surface, Underline, Warning,
};
use super::octicon;
use super::reactions::{self, ReactionGeometry, Reactions};
use super::rules;
use super::time::{micro_label, relative_label, Instant};
use super::warning::WarningCode;
use crate::chart::Theme;
use crate::color::Rgba;
use crate::display::{DisplayList, Item, Radii, Rect, Shape};
use crate::fonts::{FamilyList, Fonts};
use crate::limits::{LimitError, Limits};
use crate::paint::{decode_image, Bitmap, ImageError};
use crate::text::{
    layout, Advances, Direction, Inline, InlineBox, Offset, OverflowWrap, Paragraph, TextLayout,
    TextStyle, WhiteSpace, WordBreak,
};
use std::fmt;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Issue,
    Pull,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment<'a> {
    pub page: Page,
    pub login: &'a str,
    pub avatar: Option<&'a [u8]>,
    pub created_at: Instant,
    pub now: Instant,
    pub badges: &'a [String],
    pub app: Option<&'a str>,
    pub body_html: &'a str,
    pub reactions: Reactions,
    pub edited: bool,
    pub editor: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CommentError {
    Markdown(MarkdownError),
    Avatar(ImageError),
    Limit(LimitError),
}

impl CommentError {
    pub fn code(&self) -> &'static str {
        match self {
            CommentError::Markdown(e) => e.code(),
            CommentError::Avatar(e) => e.code(),
            CommentError::Limit(e) => e.code(),
        }
    }
}

impl fmt::Display for CommentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommentError::Markdown(e) => write!(f, "{e}"),
            CommentError::Avatar(e) => write!(f, "{e}"),
            CommentError::Limit(e) => write!(f, "{}: {e}", e.code()),
        }
    }
}

impl std::error::Error for CommentError {}

impl From<MarkdownError> for CommentError {
    fn from(e: MarkdownError) -> Self {
        CommentError::Markdown(e)
    }
}

impl From<LimitError> for CommentError {
    fn from(e: LimitError) -> Self {
        CommentError::Limit(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Avatar,
    Author,
    Action,
    Time,
    Edited,
    Badge,
    Control,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub role: Role,
    pub rect: Rect,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommentGeometry {
    pub header: Rect,
    pub body: Rect,
    pub parts: Vec<Part>,
    pub markdown: Geometry,
    pub reactions: Option<ReactionGeometry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub list: DisplayList,
    pub report: Report,
    pub geometry: CommentGeometry,
}

pub(crate) struct Chrome {
    pub(crate) page: Rgba,
    pub(crate) header: Rgba,
    pub(crate) border: Rgba,
    pub(crate) fg: Rgba,
    pub(crate) button_fg: Rgba,
    pub(crate) muted: Rgba,
    pub(crate) label_border_issue: Rgba,
    pub(crate) avatar_ring: Rgba,
    pub(crate) avatar_background: Rgba,
    pub(crate) placeholder: Rgba,
    pub(crate) accent: Rgba,
    pub(crate) accent_border: Rgba,
}

pub(crate) const LIGHT: Chrome = Chrome {
    page: Rgba::hex(0xffffff),
    header: Rgba::hex(0xf6f8fa),
    border: Rgba::hex(0xd1d9e0),
    fg: Rgba::hex(0x1f2328),
    button_fg: Rgba::hex(0x25292e),
    muted: Rgba::hex(0x59636e),
    label_border_issue: Rgba {
        r: 209,
        g: 217,
        b: 224,
        a: 179,
    },
    avatar_ring: Rgba {
        r: 31,
        g: 35,
        b: 40,
        a: 38,
    },
    avatar_background: Rgba::hex(0xffffff),
    placeholder: Rgba::hex(0xeff2f5),
    accent: Rgba::hex(0x0969da),
    accent_border: Rgba::hex(0x0969da),
};

pub(crate) const DARK: Chrome = Chrome {
    page: Rgba::hex(0x0d1117),
    header: Rgba::hex(0x151b23),
    border: Rgba::hex(0x3d444d),
    fg: Rgba::hex(0xf0f6fc),
    button_fg: Rgba::hex(0xf0f6fc),
    muted: Rgba::hex(0x9198a1),
    label_border_issue: Rgba {
        r: 61,
        g: 68,
        b: 77,
        a: 179,
    },
    avatar_ring: Rgba {
        r: 255,
        g: 255,
        b: 255,
        a: 38,
    },
    avatar_background: Rgba {
        r: 255,
        g: 255,
        b: 255,
        a: 26,
    },
    placeholder: Rgba::hex(0x262c36),
    accent: Rgba::hex(0x4493f8),
    accent_border: Rgba::hex(0x1f6feb),
};

pub(crate) const SMALL: f32 = 544.0;
pub(crate) const MEDIUM: f32 = 768.0;
const LARGE: f32 = 1012.0;
const RADIUS: f32 = 6.0;
const BODY_INSET: f32 = 16.0;
const ISSUE_TIME_GAP: f32 = 230.0 / 64.0;
const ISSUE_LINE: f32 = 19.25;
const ISSUE_SMALL_LINE: f32 = 16.5;
const ISSUE_SMALL_CONTENT: f32 = 17.0;
const ISSUE_SMALL_RISE: f32 = -1.0;
const ISSUE_PAD: f32 = 4.0;
const ISSUE_PAD_LEFT: f32 = 8.0;
const ISSUE_AVATAR: f32 = 24.0;
const ISSUE_AVATAR_GAP: f32 = 8.0;
const ISSUE_BOT_GAP: f32 = 4.0;
const ISSUE_EDITS_MARGIN: f32 = 8.0;
const ISSUE_GROUP_MARGIN: f32 = 4.0;
const ISSUE_LABEL_GAP: f32 = 8.0;
const ISSUE_CONTROL: f32 = 28.0;
const EDIT_LINE: f32 = 19.5;
const EDIT_LEFT: f32 = 9.0;
const EDIT_CARET_GAP: f32 = 4.0;
const EDIT_RIGHT: f32 = 5.0;
const PULL_ROW: f32 = 21.0;
const PULL_GAP: f32 = 4.0;
pub(crate) const LABEL_HEIGHT: f32 = 20.0;
const LABEL_PADDING: f32 = 6.0;
const NARROW_PAD: f32 = 16.0;

pub fn box_width(page: Page, viewport: f32) -> f32 {
    if viewport < MEDIUM {
        return viewport - 2.0 * NARROW_PAD;
    }
    match page {
        Page::Issue => viewport - 48.0 - 264.0,
        Page::Pull => viewport - 48.0 - 280.0 - 56.0,
    }
}

pub(crate) fn outline(rect: Rect, color: Rgba) -> Item {
    Item::Border {
        shape: Shape {
            rect: Rect {
                x: rect.x - 1.0,
                y: rect.y - 1.0,
                w: rect.w + 2.0,
                h: rect.h + 2.0,
            },
            radii: Radii::all(RADIUS + 1.0),
        },
        width: 1.0,
        color,
    }
}

pub(crate) fn ceil64(v: f32) -> f32 {
    (v * 64.0).ceil() / 64.0
}

pub(crate) struct Painter<'a> {
    pub(crate) fonts: &'a Fonts,
    pub(crate) dpr: f32,
    pub(crate) lift: f32,
    pub(crate) origin: f32,
    pub(crate) sans: FamilyList,
    pub(crate) items: Vec<Item>,
    pub(crate) parts: Vec<Part>,
}

pub(crate) struct Text {
    pub(crate) laid: TextLayout,
    pub(crate) width: f32,
}

impl Painter<'_> {
    pub(crate) fn snap(&self, y: f32) -> f32 {
        (y + self.lift + 0.5).floor() - self.lift
    }

    pub(crate) fn rect(&self, r: Rect) -> Rect {
        let (x0, x1) = (r.x.round(), (r.x + r.w).round());
        let y0 = self.snap(r.y + self.origin);
        let y1 = self.snap(r.y + r.h + self.origin);
        Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }

    pub(crate) fn border(&mut self, r: Rect, radii: Radii, color: Rgba) {
        let rect = self.rect(r);
        self.items.push(Item::Border {
            shape: Shape { rect, radii },
            width: 1.0,
            color,
        });
    }

    pub(crate) fn style(&self, size: f32, line: f32, weight: u16, color: Rgba) -> TextStyle {
        TextStyle {
            family: self.sans.clone(),
            size,
            line_height: line,
            weight,
            italic: false,
            color,
            white_space: WhiteSpace::Normal,
            tab_size: 8,
            background: None,
            vertical_align: 0.0,
            inline_block: false,
        }
    }

    pub(crate) fn text(
        &self,
        s: &str,
        strut: TextStyle,
        style: TextStyle,
    ) -> Result<Text, CommentError> {
        let para = Paragraph {
            width: 100_000.0,
            strut,
            overflow_wrap: OverflowWrap::Normal,
            word_break: WordBreak::Normal,
            direction: Direction::Ltr,
            dpr: self.dpr,
            advances: Advances::FreeType,
        };
        let laid = layout(
            self.fonts,
            &para,
            &[Inline::Text {
                text: s.to_string(),
                style,
            }],
        )
        .map_err(MarkdownError::from)?;
        let width = ceil64(laid.lines.first().map_or(0.0, |l| l.advance));
        Ok(Text { laid, width })
    }

    pub(crate) fn paint_text(
        &mut self,
        t: &Text,
        x: f32,
        top: f32,
        underline: Option<(f32, Rgba)>,
    ) {
        let mut list = DisplayList::new(0.0, 0.0, Rgba::TRANSPARENT);
        let y = top + self.origin;
        t.laid
            .paint_snapped(&mut list, x, y, |_| Offset::default(), |v| self.snap(v));
        self.items.extend(list.items);
        if let Some((size, color)) = underline {
            let u = Underline { color, auto: false };
            self.paint_underlines(t, x, top, size, &[Some(u)], f32::INFINITY);
        }
    }

    pub(crate) fn paint_underlines(
        &mut self,
        t: &Text,
        x: f32,
        top: f32,
        size: f32,
        underlines: &[Option<Underline>],
        right: f32,
    ) {
        let y = top + self.origin;
        for line in &t.laid.lines {
            let baseline = y + line.baseline;
            for seg in &line.segments {
                let Some(&Some(u)) = underlines.get(seg.inline) else {
                    continue;
                };
                let (x0, x1) = (x + seg.x0, (x + seg.x1).min(right));
                if x0 >= right {
                    continue;
                }
                let origin = self.snap(baseline + seg.parent) - seg.parent;
                let top = self.snap(origin + u.gap(size, 1.0));
                let thickness = line_thickness(size);
                for (a, b) in underline_pieces(
                    self.fonts,
                    line,
                    seg.inline,
                    x,
                    (x0, x1),
                    (u.gap(size, 1.0) + baseline - origin, size / 10.0),
                    self.dpr,
                ) {
                    self.items.push(Item::Fill {
                        shape: Shape {
                            rect: Rect {
                                x: a,
                                y: top,
                                w: b - a,
                                h: thickness,
                            },
                            radii: Radii::default(),
                        },
                        color: u.color,
                    });
                }
            }
        }
    }

    pub(crate) fn avatar(
        &mut self,
        rect: Rect,
        radii: Radii,
        bitmap: Option<Arc<Bitmap>>,
        background: Rgba,
        chrome: &Chrome,
    ) {
        let oval = Shape {
            rect: self.rect(rect),
            radii,
        };
        self.items
            .push(oval.shadow(1.0, chrome.avatar_ring, background));
        self.items.push(match bitmap {
            Some(bitmap) => Item::Image {
                rect: oval.rect,
                clip: oval,
                bitmap,
            },
            None => Item::Fill {
                shape: oval,
                color: chrome.placeholder,
            },
        });
        self.part(Role::Avatar, rect, "");
    }

    pub(crate) fn part(&mut self, role: Role, rect: Rect, text: &str) {
        self.parts.push(Part {
            role,
            rect,
            text: text.to_string(),
        });
    }
}

pub(crate) fn lay(
    p: &Painter<'_>,
    inlines: &[Inline],
    strut: TextStyle,
    width: f32,
    wrap: OverflowWrap,
    word_break: WordBreak,
) -> Result<Text, CommentError> {
    let para = Paragraph {
        width,
        strut,
        overflow_wrap: wrap,
        word_break,
        direction: Direction::Ltr,
        dpr: p.dpr,
        advances: Advances::FreeType,
    };
    let laid = layout(p.fonts, &para, inlines).map_err(MarkdownError::from)?;
    let width = ceil64(laid.lines.iter().map(|l| l.advance).fold(0.0, f32::max));
    Ok(Text { laid, width })
}

const BOT: &str = "Bot";
const APP_AVATAR_RADIUS: f32 = 6.0;
pub(crate) const NAME_LINE: f32 = 21.0;
pub(crate) const NAME_CONTENT: f32 = 19.0;

pub(crate) fn side_badges(badges: &[String]) -> Vec<String> {
    badges.iter().filter(|b| *b != BOT).cloned().collect()
}

pub(crate) struct Byname {
    name: String,
    bot: Option<Labels>,
}

impl Byname {
    pub(crate) fn new(
        p: &Painter<'_>,
        login: &str,
        badges: &[String],
        chrome: &Chrome,
    ) -> Result<Self, CommentError> {
        let bot = badges.iter().any(|b| b == BOT);
        let name = match bot {
            true => login.strip_suffix("[bot]").unwrap_or(login),
            false => login,
        };
        Ok(Byname {
            name: name.to_string(),
            bot: match bot {
                true => Some(Labels::new(p, &[BOT.to_string()], chrome.muted, 18.0)?),
                false => None,
            },
        })
    }

    pub(crate) fn avatar_radius(&self, side: f32) -> f32 {
        match self.bot {
            Some(_) => APP_AVATAR_RADIUS,
            None => side / 2.0,
        }
    }

    pub(crate) fn inlines(&self, bold: TextStyle) -> Vec<Inline> {
        let mut out = vec![Inline::Text {
            text: self.name.clone(),
            style: bold.clone(),
        }];
        if let Some(label) = &self.bot {
            let baseline = label.texts[0]
                .laid
                .lines
                .first()
                .map_or(0.0, |l| l.baseline);
            out.push(Inline::Text {
                text: " ".to_string(),
                style: bold,
            });
            out.push(Inline::Box(InlineBox {
                width: label.widths[0],
                height: LABEL_HEIGHT,
                rise: 1.0 + baseline - LABEL_HEIGHT,
                ..InlineBox::default()
            }));
        }
        out
    }

    pub(crate) fn lay(
        &self,
        p: &Painter<'_>,
        chrome: &Chrome,
        weight: u16,
        width: f32,
    ) -> Result<Text, CommentError> {
        lay(
            p,
            &self.inlines(p.style(14.0, NAME_LINE, weight, chrome.fg)),
            p.style(14.0, NAME_LINE, 400, chrome.muted),
            width,
            OverflowWrap::Anywhere,
            WordBreak::Normal,
        )
    }

    pub(crate) fn paint(&self, p: &mut Painter<'_>, t: &Text, x: f32, top: f32, chrome: &Chrome) {
        p.paint_text(t, x, top, None);
        let end = self.name.len();
        for l in &t.laid.lines {
            let name = || l.segments.iter().filter(|s| s.inline == 0);
            let (Some(x0), Some(x1)) = (
                name().map(|s| s.x0).reduce(f32::min),
                name().map(|s| s.x1).reduce(f32::max),
            ) else {
                continue;
            };
            p.part(
                Role::Author,
                Rect {
                    x: x + x0,
                    y: top + l.top + (NAME_LINE - NAME_CONTENT) / 2.0,
                    w: ceil64(x1 - x0),
                    h: NAME_CONTENT,
                },
                &t.laid.text[l.range.start.min(end)..l.range.end.min(end)],
            );
        }
        let Some(label) = &self.bot else {
            return;
        };
        let placed = t
            .laid
            .lines
            .iter()
            .flat_map(|l| &l.boxes)
            .find(|b| b.inline == 2);
        if let Some(b) = placed {
            label.paint(p, &[BOT.to_string()], &[x + b.x], top + b.y, chrome.border);
        }
    }
}

const CARET: f32 = 16.0;

struct LastEdited {
    text: Text,
    width: f32,
}

impl LastEdited {
    fn new(p: &Painter<'_>, chrome: &Chrome, editor: &str) -> Result<Self, CommentError> {
        let muted = p.style(12.0, EDIT_LINE, 500, chrome.muted);
        let text = lay(
            p,
            &[
                Inline::Text {
                    text: "Last edited by ".to_string(),
                    style: muted.clone(),
                },
                Inline::Text {
                    text: editor.to_string(),
                    style: p.style(12.0, EDIT_LINE, 600, chrome.muted),
                },
            ],
            muted,
            f32::INFINITY,
            OverflowWrap::Normal,
            WordBreak::Normal,
        )?;
        let width = EDIT_LEFT + text.width + EDIT_CARET_GAP + CARET + EDIT_RIGHT;
        Ok(LastEdited { text, width })
    }

    fn paint(&self, p: &mut Painter<'_>, x: f32, clip: (f32, f32), chrome: &Chrome) {
        let top = 1.0 + ISSUE_PAD;
        if clip.1 <= clip.0 {
            return;
        }
        let clipped = clip.0 > x + 0.01;
        if clipped {
            p.items.push(Item::ClipText {
                rect: Some(Rect {
                    x: clip.0,
                    y: top + p.origin,
                    w: clip.1 - clip.0,
                    h: ISSUE_CONTROL,
                }),
            });
        }
        p.paint_text(
            &self.text,
            x + EDIT_LEFT,
            top + (ISSUE_CONTROL - EDIT_LINE) / 2.0,
            None,
        );
        if clipped {
            p.items.push(Item::ClipText { rect: None });
        }
        let caret = x + EDIT_LEFT + self.text.width + EDIT_CARET_GAP;
        let cx = (caret * p.dpr).round() / p.dpr;
        let cy = p.snap(top + (ISSUE_CONTROL - CARET) / 2.0 + p.origin);
        let polygons: Vec<_> = octicon::polygons(octicon::TRIANGLE_DOWN, 1.0, cx, cy, p.dpr)
            .iter()
            .map(|polygon| half_plane(&half_plane(polygon, clip.0, 1.0), clip.1, -1.0))
            .filter(|polygon| polygon.len() >= 3)
            .collect();
        if !polygons.is_empty() {
            p.items.push(Item::Polygons {
                polygons,
                color: chrome.muted,
            });
        }
        p.part(
            Role::Edited,
            Rect {
                x,
                y: top,
                w: self.width,
                h: ISSUE_CONTROL,
            },
            &self.text.laid.text,
        );
    }
}

fn half_plane(points: &[[f32; 2]], at: f32, side: f32) -> Vec<[f32; 2]> {
    let inside = |p: [f32; 2]| side * (p[0] - at) >= 0.0;
    let mut out = Vec::with_capacity(points.len() + 2);
    for (i, &b) in points.iter().enumerate() {
        let a = points[(i + points.len() - 1) % points.len()];
        if inside(a) != inside(b) {
            let t = (at - a[0]) / (b[0] - a[0]);
            out.push([at, a[1] + t * (b[1] - a[1])]);
        }
        if inside(b) {
            out.push(b);
        }
    }
    out
}

pub(crate) const ICON: f32 = 16.0;

pub(crate) fn icon(p: &mut Painter<'_>, d: &str, x: f32, y: f32, color: Rgba) {
    let polygons = octicon::polygons(d, 1.0, x, p.snap(y + p.origin), p.dpr);
    p.items.push(Item::Polygons { polygons, color });
}

const VIA_EMAIL: &str = "via email";

fn from_mail(body_html: &str) -> bool {
    body_html.contains("<div class=\"email-")
}

pub(crate) struct Edited(Text);

impl Edited {
    pub(crate) fn new(p: &Painter<'_>, chrome: &Chrome) -> Result<Self, CommentError> {
        let muted = p.style(14.0, NAME_LINE, 400, chrome.muted);
        let face = p.fonts.expect(p.fonts.primary(&muted.family, 400, false));
        let half_x = (face.x_height * 14.0 / face.upem * 32.0).round() / 64.0;
        let text = |s: &str| Inline::Text {
            text: s.to_string(),
            style: muted.clone(),
        };
        let inlines = [
            text("\u{2022}"),
            text(" "),
            text("edited "),
            Inline::Box(InlineBox {
                width: CARET,
                height: CARET,
                rise: half_x - CARET / 2.0,
                ..InlineBox::default()
            }),
        ];
        let laid = lay(
            p,
            &inlines,
            muted,
            f32::INFINITY,
            OverflowWrap::Normal,
            WordBreak::Normal,
        )?;
        Ok(Edited(laid))
    }

    pub(crate) fn width(&self) -> f32 {
        self.0.width
    }

    pub(crate) fn paint(&self, p: &mut Painter<'_>, x: f32, top: f32, chrome: &Chrome) {
        p.paint_text(&self.0, x, top, None);
        let Some(caret) = self.0.laid.lines.iter().flat_map(|l| &l.boxes).next() else {
            return;
        };
        let cx = ((x + caret.x) * p.dpr).round() / p.dpr;
        let cy = p.snap(top + caret.y + p.origin);
        p.items.push(Item::Polygons {
            polygons: octicon::polygons(octicon::TRIANGLE_DOWN, 1.0, cx, cy, p.dpr),
            color: chrome.muted,
        });
        p.part(
            Role::Edited,
            Rect {
                x,
                y: top,
                w: self.0.width,
                h: NAME_LINE,
            },
            "\u{2022} edited",
        );
    }
}

pub(crate) struct Labels {
    pub(crate) texts: Vec<Text>,
    pub(crate) widths: Vec<f32>,
}

impl Labels {
    pub(crate) fn new(
        p: &Painter<'_>,
        badges: &[String],
        color: Rgba,
        line: f32,
    ) -> Result<Self, CommentError> {
        let style = p.style(12.0, line, 500, color);
        let texts = badges
            .iter()
            .map(|b| p.text(b, style.clone(), style.clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let widths = texts
            .iter()
            .map(|t| t.width + 2.0 * LABEL_PADDING + 2.0)
            .collect();
        Ok(Labels { texts, widths })
    }

    pub(crate) fn paint(
        &self,
        p: &mut Painter<'_>,
        badges: &[String],
        xs: &[f32],
        top: f32,
        border: Rgba,
    ) {
        for (((t, w), x), name) in self.texts.iter().zip(&self.widths).zip(xs).zip(badges) {
            let rect = Rect {
                x: *x,
                y: top,
                w: *w,
                h: LABEL_HEIGHT,
            };
            p.border(rect, Radii::all(LABEL_HEIGHT / 2.0), border);
            let line = t.laid.lines.first().map_or(0.0, |l| l.height);
            let text_top = top + 1.0 + ((LABEL_HEIGHT - 2.0 - line) / 2.0).floor();
            p.paint_text(t, x + 1.0 + LABEL_PADDING, text_top, None);
            p.part(Role::Badge, rect, name);
        }
    }
}

pub fn render_comment(
    fonts: &Fonts,
    comment: &Comment<'_>,
    opts: &Options,
) -> Result<Rendered, CommentError> {
    let limits = &opts.limits;
    limits.page_y(opts.page_y)?;
    limits.html(comment.body_html)?;
    let viewport = opts.width;
    limits.surface(viewport, opts.font_scale)?;
    let width = box_width(comment.page, viewport);
    let chrome = match opts.theme {
        Theme::Light => &LIGHT,
        Theme::Dark => &DARK,
    };
    let avatar = match comment.avatar {
        Some(bytes) => Some(Arc::new(
            decode_image(bytes, limits).map_err(CommentError::Avatar)?,
        )),
        None => None,
    };
    let lift = (opts.page_y * opts.dpr).round() / opts.dpr;
    let mut p = Painter {
        fonts,
        dpr: opts.dpr,
        lift,
        origin: opts.page_y - lift,
        sans: FamilyList::parse(rules::SANS),
        items: Vec::new(),
        parts: Vec::new(),
    };
    let mut warnings = Vec::new();
    let header = match comment.page {
        Page::Issue => issue_header(&mut p, comment, chrome, width, viewport, avatar.clone())?,
        Page::Pull => {
            if viewport >= LARGE {
                warnings.push(Warning {
                    code: WarningCode::AvatarColumnUnsupported,
                    element: "timeline-comment".to_string(),
                });
            }
            pull_header(&mut p, comment, chrome, width, viewport)?
        }
    };
    if comment.edited && comment.editor.is_none() && comment.page == Page::Issue {
        warnings.push(Warning {
            code: WarningCode::HeaderSpecialUnsupported,
            element: "edit-history".to_string(),
        });
    }
    if avatar.is_none() && comment.page == Page::Issue {
        warnings.push(Warning {
            code: WarningCode::AvatarMissing,
            element: "img".to_string(),
        });
    }
    let body_top = header.y + header.h + BODY_INSET;
    let body_width = width - 2.0 - 2.0 * BODY_INSET;
    let md = render_markdown(
        fonts,
        comment.body_html,
        &Options {
            width: body_width,
            limits: Limits {
                min_width: body_width.min(opts.limits.min_width),
                ..opts.limits
            },
            surface: match comment.page {
                Page::Issue => Surface::Issue,
                Page::Pull => Surface::PullRequest,
            },
            now: Some(comment.now),
            ..opts.clone()
        },
    )?;
    let md_bottom = body_top + md.report.height;
    let row_x = 1.0 + BODY_INSET;
    let reaction_row = match comment.page {
        Page::Issue => reactions::primer_bar(
            &mut p,
            opts.theme,
            &comment.reactions,
            row_x,
            md_bottom + reactions::BAR_GAP,
            body_width,
        )?,
        Page::Pull => reactions::rails_row(
            &mut p,
            opts.theme,
            &comment.reactions,
            row_x,
            md_bottom + BODY_INSET,
            width - 2.0 - BODY_INSET,
        )?,
    };
    let after = match (comment.page, &reaction_row) {
        (Page::Issue, row) => {
            reactions::BAR_GAP + row.as_ref().map_or(0.0, |r| r.row.h) + BODY_INSET
        }
        (Page::Pull, None) => BODY_INSET,
        (Page::Pull, Some(r)) => BODY_INSET + r.row.h + reactions::ROW_BOTTOM,
    };
    let height = md_bottom + after + 1.0;
    let inset = if opts.linked { 1.0 } else { 0.0 };
    let canvas = opts.canvas(fonts, width + 2.0 * inset, height + 2.0 * inset)?;
    let mut items = Vec::with_capacity(p.items.len() + md.list.items.len() + 4);
    let frame = Rect {
        x: 0.0,
        y: 0.0,
        w: width,
        h: height,
    };
    let outer = p.rect(frame);
    let head = p.rect(Rect {
        x: 1.0,
        y: 1.0,
        w: width - 2.0,
        h: header.h,
    });
    items.push(Item::Fill {
        shape: Shape {
            rect: head,
            radii: Radii::corners(RADIUS, RADIUS, 0.0, 0.0),
        },
        color: chrome.header,
    });
    items.push(Item::Fill {
        shape: Shape {
            rect: p.rect(Rect {
                x: 1.0,
                y: header.h,
                w: width - 2.0,
                h: 1.0,
            }),
            radii: Radii::default(),
        },
        color: chrome.border,
    });
    items.push(Item::Border {
        shape: Shape {
            rect: outer,
            radii: Radii::all(RADIUS),
        },
        width: 1.0,
        color: if opts.linked && comment.page == Page::Pull {
            chrome.accent_border
        } else {
            chrome.border
        },
    });
    if opts.linked {
        items.push(outline(outer, chrome.accent));
    }
    items.append(&mut p.items);
    for mut item in md.list.items {
        item.translate(1.0 + BODY_INSET, body_top);
        items.push(item);
    }
    if opts.linked {
        for item in &mut items {
            item.translate(inset, inset);
        }
    }
    let (width, height) = (width + 2.0 * inset, height + 2.0 * inset);
    let mut list = DisplayList::new(width, height, chrome.page);
    list.items = items;
    warnings.extend(md.report.warnings);
    report_notdef(&mut warnings, &list.items, fonts, opts.dpr, canvas);
    let body = Rect {
        x: 1.0 + BODY_INSET + inset,
        y: body_top + inset,
        w: body_width,
        h: md.report.height,
    };
    Ok(Rendered {
        list,
        report: Report {
            width,
            height,
            warnings,
            clipped_lines: md.report.clipped_lines,
        },
        geometry: CommentGeometry {
            header: Rect {
                x: 1.0 + inset,
                y: 1.0 + inset,
                w: width - 2.0 - 2.0 * inset,
                h: header.h,
            },
            body,
            parts: p
                .parts
                .into_iter()
                .map(|part| Part {
                    rect: part.rect.moved(inset, inset),
                    ..part
                })
                .collect(),
            markdown: md.geometry,
            reactions: reaction_row.map(|r| r.moved(inset, inset)),
        },
    })
}

fn issue_header(
    p: &mut Painter<'_>,
    c: &Comment<'_>,
    chrome: &Chrome,
    width: f32,
    viewport: f32,
    avatar: Option<Arc<Bitmap>>,
) -> Result<Rect, CommentError> {
    let wide = viewport >= MEDIUM;
    let (size, line, rise) = match wide {
        true => (14.0, ISSUE_LINE, 0.0),
        false => (12.0, ISSUE_SMALL_LINE, ISSUE_SMALL_RISE),
    };
    let bot = c.badges.iter().any(|b| b == BOT);
    let login = match bot {
        true => c.login.strip_suffix("[bot]").unwrap_or(c.login),
        false => c.login,
    };
    let strut = p.style(14.0, ISSUE_LINE, 400, chrome.fg);
    let name_inlines = [Inline::Text {
        text: login.to_string(),
        style: p.style(14.0, ISSUE_LINE, 500, chrome.fg),
    }];
    let lay_name = |p: &Painter<'_>, w: f32| {
        lay(
            p,
            &name_inlines,
            strut.clone(),
            w,
            OverflowWrap::Anywhere,
            WordBreak::Normal,
        )
    };
    let mut name = lay_name(p, f32::INFINITY)?;
    let bot_label = match bot {
        true => Some(Labels::new(p, &[BOT.to_string()], chrome.muted, 12.0)?),
        false => None,
    };
    let bot_w = bot_label
        .as_ref()
        .map_or(0.0, |l| ISSUE_BOT_GAP + l.widths[0]);
    let title_max = name.width + bot_w;

    let label = micro_label(c.created_at, c.now);
    let muted = p.style(size, line, 400, chrome.muted);
    let mut footer_inlines = vec![Inline::Text {
        text: label.clone(),
        style: TextStyle {
            white_space: WhiteSpace::Pre,
            ..muted.clone()
        },
    }];
    if let Some(app) = c.app {
        footer_inlines.push(Inline::Text {
            text: " \u{2013} with ".to_string(),
            style: muted.clone(),
        });
        footer_inlines.push(Inline::Text {
            text: app.to_string(),
            style: p.style(size, line, 400, chrome.accent),
        });
    }
    let via = footer_inlines.len();
    if from_mail(c.body_html) {
        footer_inlines.push(Inline::Text {
            text: format!(" {VIA_EMAIL}"),
            style: muted.clone(),
        });
    }
    let lay_footer = |p: &Painter<'_>, w: f32| {
        lay(
            p,
            &footer_inlines,
            muted.clone(),
            w,
            OverflowWrap::Anywhere,
            WordBreak::Normal,
        )
    };
    let mut footer = lay_footer(p, f32::INFINITY)?;

    let side = side_badges(c.badges);
    let labels = Labels::new(p, &side, chrome.muted, 12.0)?;
    let group = match side.is_empty() {
        true => 0.0,
        false => {
            labels.widths.iter().sum::<f32>()
                + ISSUE_LABEL_GAP * (side.len() - 1) as f32
                + 2.0 * ISSUE_GROUP_MARGIN
        }
    };
    let last_edited = match (c.edited, c.editor) {
        (true, Some(editor)) => Some(LastEdited::new(p, chrome, editor)?),
        _ => None,
    };
    let edit_w = last_edited.as_ref().map_or(0.0, |e| e.width);
    let right = ISSUE_EDITS_MARGIN + edit_w + group + ISSUE_CONTROL;
    let inner = width - 2.0 - ISSUE_PAD_LEFT - ISSUE_PAD;
    let lead = ISSUE_AVATAR + ISSUE_AVATAR_GAP;
    let basis = title_max + ISSUE_TIME_GAP + footer.width;
    let (avatar_w, left_w) = if viewport < SMALL {
        (ISSUE_AVATAR, ((inner - lead) / 2.0).max(0.0))
    } else if !wide {
        let avatar = (inner - ISSUE_AVATAR_GAP - right).clamp(0.0, ISSUE_AVATAR);
        (avatar, (inner - avatar - ISSUE_AVATAR_GAP - right).max(0.0))
    } else {
        let over = lead + basis + right - inner;
        match over > 0.0 {
            true => {
                let keep = (1.0 - over / (ISSUE_AVATAR + basis)).max(0.0);
                (ISSUE_AVATAR * keep, basis * keep)
            }
            false => (ISSUE_AVATAR, basis),
        }
    };

    let title_w = title_max.min(left_w);
    let name_w = title_w - bot_w;
    let mut author_w = name_w;
    if name_w < name.width {
        author_w = name_w.max(lay_name(p, 1.0)?.width);
        name = lay_name(p, author_w)?;
    }
    let name_h = name.laid.height;
    let title_h = match bot {
        true => name_h.max(LABEL_HEIGHT),
        false => name_h,
    };
    let lx = ISSUE_PAD_LEFT + avatar_w + ISSUE_AVATAR_GAP;
    let top = ISSUE_PAD + ISSUE_PAD;
    let name_top = top + (title_h - name_h) / 2.0;
    let (fx, ftop, rows) = match basis <= left_w + 0.01 {
        true => {
            let baseline = |t: &Text| t.laid.lines.first().map_or(0.0, |l| l.baseline);
            let ftop = name_top + baseline(&name) - baseline(&footer);
            (
                lx + title_w + ISSUE_TIME_GAP,
                ftop,
                title_h.max(ftop - top + footer.laid.height),
            )
        }
        false => {
            if left_w < footer.width {
                footer = lay_footer(p, left_w.max(1.0))?;
            }
            (lx, top + title_h, title_h + footer.laid.height)
        }
    };
    let content = (rows + 2.0 * ISSUE_PAD).max(ISSUE_CONTROL);
    let header_h = content + 2.0 * ISSUE_PAD + 1.0;

    let at = |x: f32, y: f32| (1.0 + x, 1.0 + y);
    let (ax, ay) = at(ISSUE_PAD_LEFT, ISSUE_PAD + (content - ISSUE_AVATAR) / 2.0);
    let avatar_rect = Rect {
        x: ax,
        y: ay,
        w: avatar_w,
        h: ISSUE_AVATAR,
    };
    let radii = Radii::ellipse(avatar_w / 2.0, ISSUE_AVATAR / 2.0);
    p.avatar(avatar_rect, radii, avatar, Rgba::TRANSPARENT, chrome);

    let (nx, ny) = at(lx, name_top);
    let clipped = author_w > name_w;
    if clipped {
        p.items.push(Item::ClipText {
            rect: Some(Rect {
                x: nx,
                y: ny + p.origin,
                w: name_w.max(0.0),
                h: name_h,
            }),
        });
    }
    p.paint_text(&name, nx, ny, None);
    if clipped {
        p.items.push(Item::ClipText { rect: None });
    }
    p.part(
        Role::Author,
        Rect {
            x: nx,
            y: ny,
            w: author_w,
            h: name_h,
        },
        login,
    );
    if let Some(l) = &bot_label {
        let (bx, by) = at(
            lx + title_w - l.widths[0],
            top + (title_h - LABEL_HEIGHT) / 2.0,
        );
        l.paint(p, &[BOT.to_string()], &[bx], by, chrome.label_border_issue);
    }

    let (fx, fy) = at(fx, ftop);
    p.paint_text(&footer, fx, fy, None);
    let line = |color| Some(Underline { color, auto: false });
    p.paint_underlines(
        &footer,
        fx,
        fy,
        size,
        &[line(chrome.muted), None, line(chrome.accent)],
        f32::INFINITY,
    );
    let content_h = match wide {
        true => NAME_CONTENT,
        false => ISSUE_SMALL_CONTENT,
    };
    let span = |inlines: &[usize]| {
        let segs: Vec<_> = footer
            .laid
            .lines
            .iter()
            .flat_map(|l| l.segments.iter().map(move |s| (l.top, s)))
            .filter(|(_, s)| inlines.contains(&s.inline))
            .collect();
        let x0 = segs.iter().map(|(_, s)| s.x0).reduce(f32::min)?;
        let x1 = segs.iter().map(|(_, s)| s.x1).reduce(f32::max)?;
        let top = segs.first()?.0;
        let bottom = segs.last()?.0;
        Some(Rect {
            x: fx + x0,
            y: fy + top + rise,
            w: x1 - x0,
            h: bottom - top + content_h,
        })
    };
    if let Some(rect) = span(&[0]) {
        p.part(Role::Time, rect, &label);
    }
    if let (Some(app), Some(rect)) = (c.app, span(&[1, 2])) {
        p.part(Role::Action, rect, &format!("\u{2013} with {app}"));
    }
    if let Some(rect) = span(&[via]) {
        p.part(Role::Action, rect, VIA_EMAIL);
    }

    let end = match viewport < SMALL {
        true => width - 1.0 - ISSUE_PAD,
        false => (width - 1.0 - ISSUE_PAD).max(1.0 + lx + left_w + right),
    };
    let control = Rect {
        x: end - ISSUE_CONTROL,
        y: 1.0 + ISSUE_PAD,
        w: ISSUE_CONTROL,
        h: ISSUE_CONTROL,
    };
    p.part(Role::Control, control, "");
    let mut xs = Vec::with_capacity(labels.widths.len());
    let mut x = control.x - ISSUE_GROUP_MARGIN - (group - 2.0 * ISSUE_GROUP_MARGIN).max(0.0);
    for w in &labels.widths {
        xs.push(x);
        x += w + ISSUE_LABEL_GAP;
    }
    let label_top = control.y + (ISSUE_CONTROL - LABEL_HEIGHT) / 2.0;
    labels.paint(p, &side, &xs, label_top, chrome.label_border_issue);
    if let Some(e) = &last_edited {
        let end = control.x - group;
        let start = 1.0 + lx + left_w + ISSUE_EDITS_MARGIN;
        e.paint(p, end - e.width, (start, end), chrome);
    }
    Ok(Rect {
        x: 1.0,
        y: 1.0,
        w: width - 2.0,
        h: header_h,
    })
}

#[derive(Clone, Copy)]
enum Slot<'a> {
    Start,
    Name,
    Action,
    Time,
    Mail,
    MailIcon,
    Edited(&'a Edited),
}

pub(crate) fn flex_wrap<T: Copy>(
    items: &[(T, f32, f32)],
    width: f32,
    gap: f32,
) -> (Vec<(T, f32, f32)>, f32) {
    let mut rows: Vec<Vec<(T, f32, f32)>> = Vec::new();
    let mut used = 0.0;
    for &item in items {
        match rows.last_mut() {
            Some(row) if used + gap + item.1 <= width => {
                used += gap + item.1;
                row.push(item);
            }
            _ => {
                used = item.1;
                rows.push(vec![item]);
            }
        }
    }
    let mut placed = Vec::with_capacity(items.len());
    let mut top = 0.0;
    for row in &rows {
        let h = row.iter().map(|i| i.2).fold(0.0, f32::max);
        let mut x = 0.0;
        for &(item, w, item_h) in row {
            placed.push((item, x, top + (h - item_h) / 2.0));
            x += w + gap;
        }
        top += h + gap;
    }
    (placed, (top - gap).max(0.0))
}

fn pull_header(
    p: &mut Painter<'_>,
    c: &Comment<'_>,
    chrome: &Chrome,
    width: f32,
    viewport: f32,
) -> Result<Rect, CommentError> {
    let line = PULL_ROW;
    let label_text = relative_label(c.created_at, c.now);
    let name = Byname::new(p, c.login, c.badges, chrome)?;
    let mut signed = name.lay(p, chrome, rules::STRONG_WEIGHT, f32::INFINITY)?;
    let action = p.text(
        "commented",
        p.style(14.0, line, 400, chrome.muted),
        p.style(14.0, line, 400, chrome.muted),
    )?;
    let time = p.text(
        &label_text,
        p.style(14.0, line, 400, chrome.muted),
        p.style(14.0, line, 400, chrome.muted),
    )?;
    let mail = p.text(
        VIA_EMAIL,
        p.style(14.0, line, 400, chrome.muted),
        p.style(14.0, line, 400, chrome.muted),
    )?;
    let badges = match viewport < SMALL {
        true => Vec::new(),
        false => side_badges(c.badges),
    };
    let labels = Labels::new(p, &badges, chrome.muted, 18.0)?;
    let badge_width: f32 = labels.widths.iter().map(|w| w + 4.0).sum();
    let control = Rect {
        x: width - 41.0,
        y: 1.0,
        w: 24.0,
        h: 37.0,
    };
    let right = 16.0 + badge_width + 8.0 + control.w;
    let h3_x = 17.0;
    let h3_w = width - 2.0 - 2.0 * 16.0 - right;
    let edited = match c.edited {
        true => Some(Edited::new(p, chrome)?),
        false => None,
    };
    let full = signed.width;
    if full > h3_w {
        signed = name.lay(p, chrome, rules::STRONG_WEIGHT, h3_w.max(1.0))?;
    }
    let mut items = Vec::with_capacity(7);
    if viewport < MEDIUM {
        items.push((Slot::Start, 0.0, 0.0));
    }
    items.push((Slot::Name, full, signed.laid.height));
    items.push((Slot::Action, action.width, line));
    items.push((Slot::Time, time.width, line));
    if from_mail(c.body_html) {
        items.push((Slot::Mail, mail.width, line));
        items.push((Slot::MailIcon, ICON, ICON));
    }
    if let Some(e) = &edited {
        items.push((Slot::Edited(e), e.width(), line));
    }
    let (placed, content_h) = flex_wrap(&items, h3_w, PULL_GAP);
    let h3_h = content_h + 2.0 * 8.0;
    let inner = h3_h.max(control.h);
    for (slot, x, y) in placed {
        let (x, y) = (h3_x + x, 1.0 + 8.0 + y);
        let (t, role, text) = match slot {
            Slot::Start => continue,
            Slot::Name => {
                name.paint(p, &signed, x, y, chrome);
                continue;
            }
            Slot::Edited(e) => {
                e.paint(p, x, y, chrome);
                continue;
            }
            Slot::MailIcon => {
                icon(p, octicon::MAIL, x, y, chrome.muted);
                continue;
            }
            Slot::Action => (&action, Role::Action, "commented"),
            Slot::Mail => (&mail, Role::Action, VIA_EMAIL),
            Slot::Time => (&time, Role::Time, label_text.as_str()),
        };
        let underline = (role == Role::Time).then_some((14.0, chrome.muted));
        p.paint_text(t, x, y, underline);
        p.part(
            role,
            Rect {
                x,
                y: y + (NAME_LINE - NAME_CONTENT) / 2.0,
                w: t.width,
                h: NAME_CONTENT,
            },
            text,
        );
    }
    p.part(Role::Control, control, "");
    let mut xs = Vec::with_capacity(labels.widths.len());
    let mut at = control.x - 8.0 - badge_width;
    for w in &labels.widths {
        at += 4.0;
        xs.push(at);
        at += w;
    }
    let row_top = 1.0 + ((control.h - line) / 2.0).floor();
    labels.paint(p, &badges, &xs, row_top + 1.0, chrome.border);
    Ok(Rect {
        x: 1.0,
        y: 1.0,
        w: width - 2.0,
        h: inner + 1.0,
    })
}

pub fn badges(association: &str, bot: bool, author: bool) -> Vec<String> {
    let mut out = Vec::new();
    if bot {
        out.push("Bot".to_string());
    }
    let label = match association {
        "OWNER" => Some("Owner"),
        "MEMBER" => Some("Member"),
        "COLLABORATOR" => Some("Collaborator"),
        "CONTRIBUTOR" => Some("Contributor"),
        _ => None,
    };
    out.extend(label.map(str::to_string));
    if author {
        out.push("Author".to_string());
    }
    out
}
