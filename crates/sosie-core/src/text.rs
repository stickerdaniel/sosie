// Adapted from xeet (github.com/rauchg/xeet) at 095ba15, Apache-2.0; changes are listed in NOTICE.
// collapse adapts InlineItemsBuilder from Chromium 141.0.7390.37, inline_items_builder.cc.
// Copyright 2016 The Chromium Authors. BSD-3-Clause; the notice is in NOTICE.

use crate::color::Rgba;
use crate::display::{DisplayList, GlyphPos, Item, Notdef, Radii};
use crate::fonts::{
    effective_size, is_default_ignorable, Around, FaceId, Family, FamilyList, Fonts, Run as FontRun,
};
use crate::{linebreak, script, shape};
use std::ops::Range;
use unicode_bidi::{BidiClass, BidiInfo, Level};

mod breaker;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WhiteSpace {
    Normal,
    NoWrap,
    Pre,
    PreWrap,
    BreakSpaces,
}

impl WhiteSpace {
    pub(crate) fn collapses(self) -> bool {
        matches!(self, WhiteSpace::Normal | WhiteSpace::NoWrap)
    }

    fn wraps(self) -> bool {
        !matches!(self, WhiteSpace::NoWrap | WhiteSpace::Pre)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OverflowWrap {
    Normal,
    Anywhere,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WordBreak {
    Normal,
    BreakAll,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    Ltr,
    Rtl,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InlineBackground {
    pub padding_x: f32,
    pub padding_y: f32,
    pub radius: f32,
    pub color: Rgba,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub family: FamilyList,
    pub size: f32,
    pub line_height: f32,
    pub weight: u16,
    pub italic: bool,
    pub color: Rgba,
    pub white_space: WhiteSpace,
    pub tab_size: u32,
    pub background: Option<InlineBackground>,
    pub vertical_align: f32,
    pub inline_block: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum BoxAlign {
    #[default]
    Bottom,
    Middle,
    LineTop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InlineBox {
    pub width: f32,
    pub height: f32,
    pub margin_left: f32,
    pub margin_right: f32,
    pub margin_bottom: f32,
    pub rise: f32,
    pub align: BoxAlign,
    pub glued: bool,
    pub ends_background: bool,
    pub breaks_like_letter: bool,
    pub holds_text: bool,
}

impl InlineBox {
    fn raised(&self) -> f32 {
        match self.align {
            BoxAlign::Bottom | BoxAlign::LineTop => self.rise,
            BoxAlign::Middle => self.rise - floor64(self.height / 2.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text { text: String, style: TextStyle },
    Box(InlineBox),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paragraph {
    pub width: f32,
    pub strut: TextStyle,
    pub overflow_wrap: OverflowWrap,
    pub word_break: WordBreak,
    pub direction: Direction,
    pub dpr: f32,
    pub advances: Advances,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advances {
    Exact,
    FreeType,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedBox {
    pub inline: usize,
    pub at: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Run {
    inline: usize,
    parent: f32,
    face: FaceId,
    size: f32,
    color: Rgba,
    glyphs: Vec<GlyphPos>,
    chars: Vec<char>,
    notdef: Vec<Notdef>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Background {
    x0: f32,
    x1: f32,
    ascent: f32,
    descent: f32,
    padding_y: f32,
    radii: Radii,
    color: Rgba,
    inline: usize,
}

impl Background {
    fn join(&mut self, next: Background) {
        let (left, right) = if next.x0 < self.x0 {
            (next.radii, self.radii)
        } else {
            (self.radii, next.radii)
        };
        self.radii = Radii {
            tr: right.tr,
            br: right.br,
            ..left
        };
        self.x0 = self.x0.min(next.x0);
        self.x1 = self.x1.max(next.x1);
    }

    fn fitted_radii(&self) -> Radii {
        let one_line = (self.radii.tl.x > 0.0) == (self.radii.tr.x > 0.0);
        let width = (self.x1 - self.x0).floor();
        self.radii.map(|r| if one_line { r } else { r.min(width) })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub inline: usize,
    pub start: usize,
    pub end: usize,
    pub parent: f32,
    pub face: FaceId,
    pub x0: f32,
    pub x1: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub range: Range<usize>,
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
    pub ink_width: f32,
    pub advance: f32,
    pub(crate) least: f32,
    pub boxes: Vec<PlacedBox>,
    pub segments: Vec<Segment>,
    runs: Vec<Run>,
    backgrounds: Vec<Background>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offset {
    pub relative: f32,
    pub aligned: f32,
    pub boxed: bool,
}

impl Offset {
    pub(crate) fn parent(&self, line: f32) -> f32 {
        if self.boxed {
            0.0
        } else {
            line
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLayout {
    pub text: String,
    pub lines: Vec<Line>,
    pub height: f32,
    pub generated: Vec<usize>,
    pub labels: Vec<BoxLabel>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoxLabel {
    pub inline: usize,
    pub inset: f32,
    pub text: String,
}

impl Line {
    pub fn glyphs(
        &self,
        inline: usize,
    ) -> impl Iterator<Item = (FaceId, f32, &GlyphPos, char)> + '_ {
        self.runs
            .iter()
            .filter(move |r| r.inline == inline)
            .flat_map(|r| {
                r.glyphs
                    .iter()
                    .zip(&r.chars)
                    .map(move |(g, &c)| (r.face, r.size, g, c))
            })
    }
}

impl TextLayout {
    pub fn line_text(&self, line: &Line) -> &str {
        &self.text[line.range.clone()]
    }

    pub fn shift_line(&mut self, index: usize, dx: f32) {
        let Some(line) = self.lines.get_mut(index) else {
            return;
        };
        for s in &mut line.segments {
            s.x0 += dx;
            s.x1 += dx;
        }
        for b in &mut line.boxes {
            b.x += dx;
        }
        for b in &mut line.backgrounds {
            b.x0 += dx;
            b.x1 += dx;
        }
        for g in line.runs.iter_mut().flat_map(|r| &mut r.glyphs) {
            g.x += dx;
        }
    }

    pub(crate) fn put_in_box(&mut self, above_baseline: f32) {
        for line in &mut self.lines {
            for r in &mut line.runs {
                r.parent = -above_baseline;
            }
            for s in &mut line.segments {
                s.parent = -above_baseline;
            }
        }
    }

    pub fn paint(&self, list: &mut DisplayList, x: f32, y: f32) {
        self.emit(list, x, y, |_| Offset::default(), None);
    }

    pub fn paint_snapped(
        &self,
        list: &mut DisplayList,
        x: f32,
        y: f32,
        offset: impl Fn(usize) -> Offset,
        snap: impl Fn(f32) -> f32,
    ) {
        self.emit(list, x, y, offset, Some(&snap));
    }

    fn emit(
        &self,
        list: &mut DisplayList,
        x: f32,
        y: f32,
        offset: impl Fn(usize) -> Offset,
        snap: Option<&dyn Fn(f32) -> f32>,
    ) {
        for line in &self.lines {
            line.paint_backgrounds(list, x, y, &offset);
            line.paint_glyphs(list, x, y, &offset, snap);
        }
    }
}

impl Line {
    pub(crate) fn paint_backgrounds(
        &self,
        list: &mut DisplayList,
        x: f32,
        y: f32,
        offset: &impl Fn(usize) -> Offset,
    ) {
        for b in &self.backgrounds {
            list.push(Item::TextBackground {
                x0: x + b.x0,
                x1: x + b.x1,
                baseline: y + self.baseline + offset(b.inline).relative,
                ascent: b.ascent,
                descent: b.descent,
                padding_y: b.padding_y,
                radii: b.fitted_radii(),
                color: b.color,
            });
        }
    }

    pub(crate) fn paint_glyphs(
        &self,
        list: &mut DisplayList,
        x: f32,
        y: f32,
        offset: &impl Fn(usize) -> Offset,
        snap: Option<&dyn Fn(f32) -> f32>,
    ) {
        for r in &self.runs {
            let offset = offset(r.inline);
            let baseline = y + self.baseline + offset.relative + offset.aligned;
            let parent = offset.parent(r.parent);
            list.push(Item::Glyphs {
                face: r.face,
                size: r.size,
                color: r.color,
                x,
                baseline: snap.map_or(baseline, |snap| {
                    let top = baseline + parent;
                    snap(top) - parent
                }),
                glyphs: r.glyphs.clone(),
                notdef: r.notdef.clone(),
            });
        }
    }
}

fn is_mark(ch: char) -> bool {
    use icu_properties::props::{GeneralCategory, GeneralCategoryGroup};
    use icu_properties::CodePointMapData;
    GeneralCategoryGroup::Mark.contains(CodePointMapData::<GeneralCategory>::new().get(ch))
}

const OBJECT: char = '\u{fffc}';
const LETTER: char = 'x';
const ZWSP: char = '\u{200b}';
const RESHAPES_PER_LINE: usize = 4;

#[derive(Clone)]
struct Style {
    family: FamilyList,
    primary: FaceId,
    weight: u16,
    italic: bool,
    size: f32,
    line_height: f32,
    color: Rgba,
    ws: WhiteSpace,
    pad: f32,
    empty: bool,
    text_node: bool,
    tab: u32,
    background: Option<InlineBackground>,
    vertical_align: f32,
    inline_block: bool,
    atom: Option<(usize, InlineBox)>,
}

fn keycap_split(cluster: &str, spans: &[usize], styles: &[Style]) -> Option<usize> {
    use icu_properties::{props::EmojiModifier, CodePointSetData};
    let (prefix, _) = cluster.split_once('\u{20e3}')?;
    if let Some(modifiers) = prefix
        .strip_prefix(|c| matches!(c, '0'..='9' | '#' | '*'))
        .and_then(|tail| tail.strip_prefix('\u{fe0e}'))
    {
        let set = CodePointSetData::new::<EmojiModifier>();
        if !modifiers.is_empty() && modifiers.chars().all(|c| set.contains(c)) {
            return Some(prefix.len() - modifiers.len());
        }
    }
    let before = &styles[*spans[..prefix.len()].last()?];
    let mark = &styles[spans[prefix.len()]];
    let separate =
        before.primary != mark.primary || before.italic != mark.italic || before.size != mark.size;
    (separate && crate::fonts::emoji_prefix(cluster).is_none()).then_some(prefix.len())
}

fn cluster_cuts(cluster: &str, scripts: &[u16], spans: &[usize], styles: &[Style]) -> Vec<usize> {
    if let Some(cut) = keycap_split(cluster, spans, styles) {
        return vec![cut];
    }
    let cuts = crate::fonts::emoji_cuts(cluster);
    let scripts = crate::fonts::script_cuts(cluster, scripts);
    let Some(&first) = cuts.first() else {
        return scripts.collect();
    };
    let styled = |&(at, c): &(usize, char)| {
        at > first && !is_default_ignorable(c) && spans[at] != spans[at - 1]
    };
    let marks = cluster.char_indices().filter(|(_, c)| is_mark(*c));
    let mut all: Vec<usize> = marks
        .filter(styled)
        .map(|(at, _)| at)
        .chain(cuts)
        .chain(scripts)
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

fn clamp_trim(a: f32, (lead, tail): &mut (f32, f32)) -> f32 {
    let room = a.max(0.0);
    if *lead + *tail > room {
        let scale = room / (*lead + *tail);
        *lead *= scale;
        *tail *= scale;
    }
    (a - *lead - *tail).max(0.0)
}

struct Remeasure {
    t: usize,
    skip: Option<usize>,
    reshapes: usize,
    width: f32,
    raw: Vec<f32>,
    safe: Vec<bool>,
    pens: Vec<Pen>,
}

fn ceil64(w: f32) -> f32 {
    (w * 64.0).ceil() / 64.0
}

fn floor64(w: f32) -> f32 {
    (w * 64.0).floor() / 64.0
}

fn fits(width: f32, avail: f32) -> bool {
    ceil64(width) <= avail + 1.0 / 64.0
}

struct G {
    start: usize,
    end: usize,
    span: usize,
    face: FaceId,
    level: u8,
    script: u16,
    continues_grapheme: bool,
    space: bool,
    tab: bool,
    nl: bool,
    cr: bool,
    hang: bool,
    atom: bool,
    pad_before: f32,
    pad_after: f32,
    gap_before: f32,
}

#[derive(Clone, Copy)]
struct Pen {
    ls: usize,
    k: usize,
    gap: f32,
    total: f32,
    item: f32,
    tab: f32,
}

impl Pen {
    fn new(ls: usize, gap: f32) -> Self {
        Pen {
            ls,
            k: ls,
            gap,
            total: 0.0,
            item: 0.0,
            tab: 0.0,
        }
    }

    fn width(&self) -> f32 {
        self.total + ceil64(self.item)
    }
}

struct Para<'a> {
    fonts: &'a Fonts,
    text: String,
    styles: Vec<Style>,
    g: Vec<G>,
    adv: Vec<f32>,
    at: Vec<f64>,
    item_break: Vec<bool>,
    shape_break: Vec<bool>,
    strut_ws: WhiteSpace,
    anywhere: bool,
    word_break: WordBreak,
    avail: f32,
    rtl_base: bool,
    strut: (f32, f32),
    tab_space: f32,
    subpixel: bool,
    advances: Advances,
}

fn space_width(fonts: &Fonts, face: FaceId, size: f32, advances: Advances) -> f32 {
    let mut gl = Vec::new();
    shape::shape(
        fonts.expect(face),
        " ".into(),
        size,
        advances,
        false,
        None,
        &mut gl,
    );
    gl.iter().map(|g| g.adv).sum()
}

fn half_leading(
    fonts: &Fonts,
    face: FaceId,
    size: f32,
    line_height: f32,
    subpixel: bool,
) -> (f32, f32) {
    let (asc, desc) = fonts.expect(face).rounded_metrics(size, subpixel);
    let half = ((line_height - (asc + desc)) * 32.0).trunc() / 64.0;
    let above = asc + half.floor();
    (above, line_height - above)
}

pub(crate) fn line_ascent(fonts: &Fonts, s: &TextStyle, dpr: f32) -> f32 {
    let face = fonts.primary(&s.family, s.weight, s.italic);
    half_leading(fonts, face, s.size, s.line_height, dpr > 1.0).0
}

fn resolve(fonts: &Fonts, s: &TextStyle) -> Style {
    Style {
        family: s.family.clone(),
        primary: fonts.primary(&s.family, s.weight, s.italic),
        weight: s.weight,
        italic: s.italic,
        size: s.size,
        line_height: s.line_height,
        color: s.color,
        ws: s.white_space,
        pad: s.background.map_or(0.0, |b| floor64(b.padding_x)),
        empty: false,
        text_node: false,
        tab: s.tab_size,
        background: s.background,
        vertical_align: s.vertical_align,
        inline_block: s.inline_block,
        atom: None,
    }
}

#[derive(Clone, Copy)]
enum End {
    Start,
    Kept,
    Collapsible { newline: bool, space: bool },
    Removed { newline: bool, span: usize },
}

struct Collapsed {
    text: String,
    span_of: Vec<usize>,
    opportunity: Option<usize>,
}

impl Collapsed {
    fn push(&mut self, c: char, span: usize) {
        self.text.push(c);
        self.span_of.extend(std::iter::repeat_n(span, c.len_utf8()));
    }

    fn remove_space(&mut self, newline: bool) -> End {
        self.text.pop();
        let span = self.span_of.pop().unwrap_or_default();
        End::Removed { newline, span }
    }

    fn restore(&mut self, last: End) -> End {
        match last {
            End::Removed { newline, span } => {
                self.push(' ', span);
                End::Collapsible {
                    newline,
                    space: true,
                }
            }
            _ => last,
        }
    }

    fn removes_newline(&self, before_space: bool, next: Option<char>) -> bool {
        let mut end = self.text.len();
        if before_space {
            end -= self.text.chars().next_back().map_or(0, char::len_utf8);
        }
        self.text[..end].ends_with(ZWSP) || self.opportunity == Some(end) || next == Some(ZWSP)
    }

    fn preserved(&mut self, t: &str, span: usize, wraps: bool) -> End {
        let mut leading = wraps && matches!(self.text.chars().next_back(), None | Some('\n'));
        let mut run = false;
        let mut last = End::Kept;
        for c in t.chars() {
            if run && c != ' ' {
                self.opportunity = Some(self.text.len());
                run = false;
            }
            run |= leading && c == ' ';
            leading = wraps && c == '\n';
            self.push(c, span);
            last = if c == '\n' {
                End::Collapsible {
                    newline: false,
                    space: false,
                }
            } else {
                End::Kept
            };
        }
        if run {
            self.opportunity = Some(self.text.len());
        }
        last
    }

    fn normal(&mut self, t: &str, span: usize, last: End) -> End {
        let cs: Vec<char> = t.chars().collect();
        let run_end = |i: usize| i + cs[i..].iter().take_while(|&&c| is_collapsible(c)).count();
        let mut end = last;
        let mut i = 0;
        if cs.first().is_some_and(|&c| is_collapsible(c)) {
            let e = run_end(0);
            let mut newline = cs[..e].contains(&'\n');
            let next = cs.get(e).copied();
            if let End::Collapsible {
                newline: last_newline,
                space: true,
            } = last
            {
                if (newline || last_newline) && self.removes_newline(true, next) {
                    end = self.remove_space(last_newline);
                    newline = false;
                }
            }
            let insert =
                matches!(last, End::Kept) && !(newline && self.removes_newline(false, next));
            if insert {
                self.push(' ', span);
                end = End::Collapsible {
                    newline,
                    space: true,
                };
            }
            i = e;
        } else if let (
            Some(&c),
            End::Collapsible {
                newline: true,
                space: true,
            },
        ) = (cs.first(), last)
        {
            if self.removes_newline(true, Some(c)) {
                self.remove_space(true);
            }
        }
        while i < cs.len() {
            if !is_collapsible(cs[i]) {
                self.push(cs[i], span);
                end = End::Kept;
                i += 1;
                continue;
            }
            let e = run_end(i);
            let newline = cs[i..e].contains(&'\n');
            if newline && self.removes_newline(false, cs.get(e).copied()) {
                end = End::Kept;
            } else {
                self.push(' ', span);
                end = End::Collapsible {
                    newline,
                    space: true,
                };
            }
            i = e;
        }
        end
    }
}

fn is_collapsible(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn collapse(
    inlines: &[Inline],
    strut: &TextStyle,
    fonts: &Fonts,
) -> (String, Vec<usize>, Vec<Style>) {
    let mut out = Collapsed {
        text: String::new(),
        span_of: Vec::new(),
        opportunity: None,
    };
    let mut styles = Vec::new();
    let mut last = End::Start;
    for (i, inline) in inlines.iter().enumerate() {
        let idx = styles.len();
        match inline {
            Inline::Text { text: t, style } => {
                styles.push(resolve(fonts, style));
                if t.is_empty() {
                    continue;
                }
                last = out.restore(last);
                if style.white_space.collapses() {
                    last = out.normal(t, idx, last);
                    continue;
                }
                let wraps = matches!(
                    style.white_space,
                    WhiteSpace::PreWrap | WhiteSpace::BreakSpaces
                );
                last = out.preserved(t, idx, wraps);
            }
            Inline::Box(b) => {
                let around = styles.last().filter(|_| b.ends_background).cloned();
                let mut st = around.unwrap_or_else(|| Style {
                    background: None,
                    pad: 0.0,
                    ..resolve(fonts, strut)
                });
                st.atom = Some((i, *b));
                styles.push(st);
                out.restore(last);
                out.push(if b.breaks_like_letter { LETTER } else { OBJECT }, idx);
                last = End::Kept;
            }
        }
    }
    if let End::Collapsible { space: true, .. } = last {
        out.remove_space(false);
    }
    let Collapsed {
        text, mut span_of, ..
    } = out;
    span_of.push(styles.len().saturating_sub(1));
    (text, span_of, styles)
}

impl Style {
    fn ends_background(&self) -> bool {
        self.atom.is_some_and(|(_, b)| b.ends_background)
    }

    fn breaks_like_letter(&self) -> bool {
        self.atom.is_some_and(|(_, b)| b.breaks_like_letter)
    }

    fn holds_text(&self) -> bool {
        self.atom.is_some_and(|(_, b)| b.holds_text)
    }
}

fn closing_pad(styles: &[Style], span: usize) -> f32 {
    let continued = styles.get(span + 1).is_some_and(Style::ends_background);
    if continued {
        0.0
    } else {
        styles[span].pad
    }
}

fn joined(styles: &[Style], a: usize, b: usize) -> bool {
    let (first, second) = (a.min(b), a.max(b));
    first == second
        || second == first + 1 && styles[second].ends_background()
        || styles[a].pad == 0.0 && styles[a].background == styles[b].background
}

impl<'a> Para<'a> {
    fn new(fonts: &'a Fonts, para: &Paragraph, inlines: &[Inline]) -> Self {
        let (text, span_of, mut styles) = collapse(inlines, &para.strut, fonts);
        let mut span_ranges = vec![(usize::MAX, 0usize); styles.len()];
        for (b, &s) in span_of.iter().enumerate().take(text.len()) {
            span_ranges[s].0 = span_ranges[s].0.min(b);
            span_ranges[s].1 = span_ranges[s].1.max(b + 1);
        }
        let base = match para.direction {
            Direction::Ltr => Some(Level::ltr()),
            Direction::Rtl => Some(Level::rtl()),
            Direction::Auto => None,
        };
        let bidi = BidiInfo::new(&text, base);
        let rtl_base = bidi
            .paragraphs
            .first()
            .map_or(para.direction == Direction::Rtl, |p| p.level.is_rtl());
        let mut levels = resolved_levels(&bidi);
        carriage_return_levels(&text, &span_of, &mut levels);
        let scripts = script::resolve(&text);
        fonts.want(&text, &scripts);
        let mut gbs = linebreak::grapheme_boundaries(&text);
        gbs.extend(
            text.match_indices("\r\n")
                .map(|(i, _)| i + 1)
                .filter(|&i| span_of[i - 1] != span_of[i]),
        );
        gbs.sort_unstable();
        let mut parts = Vec::with_capacity(gbs.len());
        for w in gbs.windows(2) {
            let mut from = w[0];
            let spans = &span_of[w[0]..w[1]];
            for cut in cluster_cuts(&text[w[0]..w[1]], &scripts[w[0]..w[1]], spans, &styles) {
                parts.push((from, w[0] + cut, from != w[0]));
                from = w[0] + cut;
            }
            parts.push((from, w[1], from != w[0]));
        }
        let ends_run = |i: usize| {
            let (at, before) = (parts[i].0, parts[i - 1].0);
            let (st, prev) = (&styles[span_of[at]], &styles[span_of[before]]);
            scripts[at] != scripts[before]
                || levels[at] != levels[before]
                || span_of[at] != span_of[before]
                    && ((st.primary, st.size, st.weight, st.italic)
                        != (prev.primary, prev.size, prev.weight, prev.italic)
                        || st.family != prev.family)
        };
        let stands_alone = |&(a, b, _): &(usize, usize, bool)| {
            matches!(&text[a..b], "\t" | "\n" | "\r\n")
                || crate::fonts::emoji_prefix(&text[a..b]).is_some()
        };
        let mut run_end = 0;
        let mut run = FontRun::default();
        let mut g = Vec::new();
        for (i, &(a, b, continues_grapheme)) in parts.iter().enumerate() {
            let c = &text[a..b];
            if continues_grapheme {
                fonts.want(c, &scripts[a..b]);
            }
            let span = span_of[a];
            let st = &styles[span];
            let space = c == " ";
            let tab = c == "\t";
            let nl = c == "\n" || c == "\r\n";
            let cr = c == "\r" || c == "\u{c}" && !st.ws.collapses();
            let separator = matches!(c, "\u{2028}" | "\u{2029}");
            let atom = st.atom.is_some();
            let hang = match st.ws {
                WhiteSpace::Normal | WhiteSpace::NoWrap => space,
                WhiteSpace::PreWrap => space || tab,
                _ => false,
            };
            let (ss, se) = span_ranges[span];
            let opens = !st.ends_background();
            let mut part = G {
                start: a,
                end: b,
                continues_grapheme,
                span,
                face: if space || tab || nl || cr || atom || separator {
                    st.primary
                } else {
                    if i >= run_end {
                        let ends = |&k: &usize| ends_run(k) || stands_alone(&parts[k]);
                        run_end = (i + 1..parts.len()).find(ends).unwrap_or(parts.len());
                        run = fonts.run(&text[a..parts[run_end - 1].1]);
                    }
                    fonts.select(
                        st.primary,
                        &st.family,
                        st.weight,
                        st.italic,
                        c,
                        Around {
                            run,
                            previous: g.last().map_or(st.primary, |prev: &G| prev.face),
                        },
                    )
                },
                level: levels[a].number(),
                script: scripts[a],
                space,
                tab,
                nl,
                cr,
                hang,
                atom,
                pad_before: if a == ss && opens { st.pad } else { 0.0 },
                pad_after: if b == se {
                    closing_pad(&styles, span)
                } else {
                    0.0
                },
                gap_before: 0.0,
            };
            let emoji = fonts.expect(part.face);
            let prefix = std::cell::LazyCell::new(|| crate::fonts::emoji_prefix(c));
            if emoji.is_emoji() || b > se && prefix.is_some() {
                let emoji_end = prefix.unwrap_or(c).len();
                let text_face = |st: &Style| {
                    if st.primary == emoji.id {
                        fonts.primary(&FamilyList::default(), st.weight, st.italic)
                    } else {
                        st.primary
                    }
                };
                for (offset, ch) in c.char_indices() {
                    let span = span_of[a + offset];
                    let st = &styles[span];
                    let padded_joiner = ch == '\u{200d}'
                        && st.pad > 0.0
                        && span_ranges[span] == (a + offset, a + offset + ch.len_utf8());
                    if offset < emoji_end
                        && !padded_joiner
                        && (is_default_ignorable(ch) || is_mark(ch))
                    {
                        continue;
                    }
                    let face = if offset >= emoji_end || padded_joiner || !emoji.is_emoji() {
                        st.primary
                    } else if emoji.covers(ch) {
                        crate::fonts::styled(emoji.id, st.weight, st.italic)
                    } else {
                        text_face(st)
                    };
                    let prev = &styles[part.span];
                    let boundary = part.span != span
                        && (prev.pad > 0.0
                            || st.pad > 0.0
                            || prev.primary != st.primary
                            || prev.size != st.size);
                    if offset > 0 && (part.face != face || boundary) {
                        g.push(G {
                            end: a + offset,
                            pad_after: if boundary { prev.pad } else { 0.0 },
                            ..part
                        });
                        part.start = a + offset;
                        part.pad_before = if boundary { st.pad } else { 0.0 };
                        if boundary {
                            part.span = span;
                            part.pad_after = if b == span_ranges[span].1 {
                                closing_pad(&styles, span)
                            } else {
                                0.0
                            };
                        }
                        part.continues_grapheme = true;
                    }
                    part.face = face;
                }
            }
            g.push(part);
        }
        let n = g.len();
        for (span, st) in styles.iter_mut().enumerate() {
            st.empty = span_ranges[span].0 == usize::MAX;
            if st.empty && st.pad > 0.0 {
                let k = g.partition_point(|x| x.span < span);
                if let Some(next) = g.get_mut(k) {
                    next.gap_before += 2.0 * st.pad;
                }
            }
        }
        let mut item_break = vec![false; n];
        let mut shape_break = vec![false; n];
        for i in 1..n {
            let (p, q) = (&g[i - 1], &g[i]);
            let hard = p.level != q.level || p.tab || q.tab || p.nl || q.nl || p.cr || q.cr;
            item_break[i] = hard && !(p.tab && q.tab && p.level == q.level) || p.span != q.span;
            shape_break[i] = hard
                || q.continues_grapheme
                || p.atom
                || q.atom
                || p.face != q.face
                || p.script != q.script
                || p.pad_after > 0.0
                || q.pad_before > 0.0
                || q.gap_before > 0.0
                || styles[p.span].size != styles[q.span].size;
        }
        let mut k = 0;
        while k < n {
            let span = g[k].span;
            let leads = matches!(
                styles[span].ws,
                WhiteSpace::PreWrap | WhiteSpace::BreakSpaces
            ) && g[k].space
                && (k == 0 || g[k - 1].nl);
            if !leads {
                k += 1;
                continue;
            }
            k = (k..n)
                .find(|&e| !g[e].space || g[e].span != span)
                .unwrap_or(n);
            if k < n {
                item_break[k] = true;
                shape_break[k] = true;
            }
        }
        let strut_style = resolve(fonts, &para.strut);
        let subpixel = para.dpr > 1.0;
        let strut = half_leading(
            fonts,
            strut_style.primary,
            para.strut.size,
            para.strut.line_height,
            subpixel,
        );
        let mut p = Para {
            fonts,
            text,
            styles,
            g,
            adv: Vec::new(),
            at: Vec::new(),
            item_break,
            shape_break,
            strut_ws: para.strut.white_space,
            anywhere: para.overflow_wrap == OverflowWrap::Anywhere,
            word_break: para.word_break,
            avail: para.width,
            rtl_base,
            strut,
            tab_space: space_width(fonts, strut_style.primary, para.strut.size, para.advances),
            subpixel,
            advances: para.advances,
        };
        p.adv = p.shape_range(0, n).0;
        p.at = p.item_positions();
        p
    }

    fn items(&self, ls: usize, le: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut s = ls;
        for i in ls + 1..le {
            if self.shape_break[i] {
                out.push((s, i));
                s = i;
            }
        }
        if s < le {
            out.push((s, le));
        }
        out
    }

    fn shape_into(&self, a: usize, b: usize, glyphs: &mut Vec<shape::ShapedGlyph>) {
        let first = &self.g[a];
        let st = &self.styles[first.span];
        let mut end = self.g[b - 1].end;
        if self.g.get(b).is_some_and(|g| g.continues_grapheme) {
            let sub = &self.text[first.start..end];
            end = first.start + sub.trim_end_matches('\u{200d}').len();
        }
        glyphs.clear();
        shape::shape(
            self.fonts.expect(first.face),
            shape::Excerpt::of(&self.text, first.start..end),
            st.size,
            self.advances,
            first.level % 2 == 1,
            script::hb_script(first.script),
            glyphs,
        );
    }

    fn trimmed_advance(&self, k: usize, a: f32, trim: &mut (f32, f32)) -> f32 {
        if self.g[k].atom {
            a
        } else {
            clamp_trim(a, trim)
        }
    }

    fn shape_range(&self, ls: usize, le: usize) -> (Vec<f32>, Vec<(f32, f32)>) {
        let mut adv = self.raw_range(ls, le, None);
        let mut trims = self.han_trim(ls, le);
        for (k, (a, trim)) in adv.iter_mut().zip(&mut trims).enumerate() {
            *a = self.trimmed_advance(ls + k, *a, trim);
        }
        (adv, trims)
    }

    fn raw_range(&self, ls: usize, le: usize, mut safe: Option<&mut Vec<bool>>) -> Vec<f32> {
        let mut adv = vec![0.0f32; le - ls];
        if let Some(safe) = safe.as_deref_mut() {
            *safe = vec![true; le - ls + 1];
        }
        let mut glyphs = Vec::new();
        for (a, b) in self.items(ls, le) {
            let first = &self.g[a];
            if first.tab || first.nl || first.cr {
                continue;
            }
            if let Some((_, bx)) = self.styles[first.span].atom {
                adv[a - ls] = bx.width + bx.margin_left + bx.margin_right;
                continue;
            }
            let (ta, tb) = (first.start, self.g[b - 1].end);
            self.shape_into(a, b, &mut glyphs);
            if let Some(safe) = safe.as_deref_mut() {
                let mut starts: Vec<(usize, bool)> = glyphs
                    .iter()
                    .map(|gl| (gl.cluster as usize, gl.unsafe_to_break))
                    .collect();
                starts.sort_unstable_by_key(|&(c, _)| c);
                starts.dedup_by(|next, kept| {
                    let same = next.0 == kept.0;
                    if same {
                        kept.1 |= next.1;
                    }
                    same
                });
                let guessed = script::hb_script(first.script).is_none();
                for k in a + 1..b {
                    let at = self.g[k].start - ta;
                    let clean = starts
                        .binary_search_by_key(&at, |&(c, _)| c)
                        .is_ok_and(|i| !starts[i].1);
                    safe[k - ls] = clean && !guessed;
                }
            }
            let mut clusters: Vec<(usize, f32)> = Vec::new();
            let mut push = |gl: &shape::ShapedGlyph| match clusters.last_mut() {
                Some((c, sum)) if *c == gl.cluster as usize => *sum += gl.adv,
                _ => clusters.push((gl.cluster as usize, gl.adv)),
            };
            if first.level % 2 == 1 {
                glyphs.iter().rev().for_each(&mut push);
            } else {
                glyphs.iter().for_each(&mut push);
            }
            let bounds: Vec<usize> = (a..=b)
                .map(|k| {
                    if k == b {
                        tb - ta
                    } else {
                        self.g[k].start - ta
                    }
                })
                .collect();
            let m = b - a;
            for ci in 0..clusters.len() {
                let (c, sum) = clusters[ci];
                let next = clusters.get(ci + 1).map_or(tb - ta, |p| p.0);
                let g0 = bounds.partition_point(|&o| o < c).min(m - 1);
                let g1 = bounds.partition_point(|&o| o < next).max(g0 + 1).min(m);
                let share = sum / (g1 - g0) as f32;
                for k in g0..g1 {
                    adv[a - ls + k] += share;
                }
            }
        }
        adv
    }

    fn is_cjk(&self, k: usize) -> bool {
        let g = &self.g[k];
        !g.atom && self.fonts.expect(g.face).family() == Family::NotoSansCjk
    }

    fn last_trim(&self, ls: usize, k: usize) -> (f32, f32) {
        let from = k.saturating_sub(1).max(ls);
        self.han_trim(from, k + 1)[k - from]
    }

    fn han_trim(&self, ls: usize, le: usize) -> Vec<(f32, f32)> {
        #[derive(PartialEq, Clone, Copy)]
        enum K {
            Open,
            Close,
            Dot,
            Middle,
            Other,
        }
        let kind = |k: usize| -> K {
            if !self.is_cjk(k) {
                return K::Other;
            }
            let g = &self.g[k];
            match &self.text[g.start..g.end] {
                "「" | "『" | "（" | "【" | "〔" | "〈" | "《" | "［" | "｛" | "〘" | "〖" => {
                    K::Open
                }
                "」" | "』" | "）" | "】" | "〕" | "〉" | "》" | "］" | "｝" | "〙" | "〗" => {
                    K::Close
                }
                "、" | "。" | "，" | "．" => K::Dot,
                "・" | "：" | "；" => K::Middle,
                _ => K::Other,
            }
        };
        let mut trim = vec![(0.0f32, 0.0f32); le.saturating_sub(ls)];
        for k in ls + 1..le {
            let (a, b) = (kind(k - 1), kind(k));
            let half = |k: usize| effective_size(self.styles[self.g[k].span].size) / 2.0;
            if b == K::Open && a != K::Other {
                trim[k - ls].0 += half(k);
            } else if matches!(a, K::Close | K::Dot) && matches!(b, K::Close | K::Dot | K::Middle) {
                trim[k - 1 - ls].1 += half(k - 1);
            }
        }
        for k in ls..le {
            if self.g[k].level % 2 == 1 && matches!(kind(k), K::Open | K::Close) {
                let (lead, tail) = trim[k - ls];
                trim[k - ls] = (tail, lead);
            }
        }
        trim
    }

    fn tab_advance(&self, span: usize, x: f32) -> f32 {
        let sw = self.tab_space;
        let tw = sw * self.styles[span].tab as f32;
        if !(tw > 0.0 && tw.is_finite() && x.is_finite()) {
            return 0.0;
        }
        let mut d = tw - x.rem_euclid(tw);
        if d < sw / 2.0 {
            d += tw;
        }
        d
    }

    fn step(&self, pen: &mut Pen, adv: &[f32]) -> (f32, f32) {
        let ls = pen.ls;
        self.step_by(pen, |k| adv[k - ls])
    }

    fn step_by(&self, pen: &mut Pen, adv: impl Fn(usize) -> f32) -> (f32, f32) {
        let k = pen.k;
        if k > pen.ls && self.item_break[k] {
            pen.total += ceil64(pen.item);
            pen.item = 0.0;
        }
        let g = &self.g[k];
        let gap = if k == pen.ls { pen.gap } else { g.gap_before };
        if gap > 0.0 {
            pen.total += ceil64(pen.item) + gap;
            pen.item = 0.0;
        }
        if g.pad_before > 0.0 {
            pen.total += ceil64(pen.item) + g.pad_before;
            pen.item = 0.0;
        }
        let a = if g.tab {
            let x = pen.total + pen.item;
            let run =
                |j: usize| self.g[j].tab && self.g[j].span == g.span && self.g[j].level == g.level;
            if k == pen.ls || !run(k - 1) {
                pen.tab = x;
            }
            let rtl = g.level % 2 == 1;
            let edge = if rtl {
                !self.g.get(k + 1).is_some_and(|_| run(k + 1))
            } else {
                k == 0 || !run(k - 1)
            };
            self.tab_advance(g.span, if edge { pen.tab } else { 0.0 })
        } else {
            adv(k)
        };
        let x0 = pen.total + pen.item;
        pen.item += a;
        let x1 = pen.total + pen.item;
        if g.pad_after > 0.0 {
            pen.total += ceil64(pen.item) + g.pad_after;
            pen.item = 0.0;
        }
        pen.k += 1;
        (x0, x1)
    }

    fn walk(&self, ls: usize, t: usize, adv: &[f32]) -> (f32, Vec<(f32, f32)>) {
        let mut pen = Pen::new(ls, self.g.get(ls).map_or(0.0, |g| g.gap_before));
        let pos = (ls..t).map(|_| self.step(&mut pen, adv)).collect();
        (pen.width(), pos)
    }

    fn item_positions(&self) -> Vec<f64> {
        let mut at = 0.0;
        let starts = self.adv.iter().zip(&self.item_break);
        starts
            .map(|(&a, &first)| {
                let from = if first { 0.0 } else { at };
                at = from + f64::from(a);
                from
            })
            .collect()
    }

    fn cut_item(&self, ls: usize, t: usize, adv: &[f32]) -> f32 {
        if ls >= t || self.at[ls] == 0.0 || self.g[ls].level % 2 == 1 {
            return 0.0;
        }
        let end = (ls + 1..t).find(|&k| self.item_break[k]).unwrap_or(t);
        let edge = |v: f64| ((v * 64.0).ceil() / 64.0) as f32;
        let cut = edge(self.at[end - 1] + f64::from(self.adv[end - 1])) - edge(self.at[ls]);
        cut - ceil64(adv[..end - ls].iter().sum())
    }

    fn close_items(&self, breaks: &[breaker::Break], lines: &mut [Line]) {
        let mut item_end = self.g.len();
        let mut k = item_end;
        for (b, line) in breaks.iter().zip(lines).rev() {
            while k > b.start {
                if self.item_break.get(k) == Some(&true) {
                    item_end = k;
                }
                k -= 1;
            }
            let opens = self.g.get(b.start).is_none_or(|g| g.pad_before > 0.0);
            let closes = self.g.get(item_end).is_none_or(|g| !g.space)
                && breaks.binary_search_by_key(&item_end, |o| o.end).is_ok();
            if b.end < item_end && !opens && closes {
                line.least += self.g[item_end - 1].pad_after;
            }
        }
    }

    fn trail(&self, ls: usize, mut le: usize) -> usize {
        while le > ls && self.g[le - 1].hang {
            le -= 1;
        }
        le
    }

    fn end_trim(&self, t: usize) -> f32 {
        if t == 0 || !self.is_cjk(t - 1) {
            return 0.0;
        }
        let g = &self.g[t - 1];
        match &self.text[g.start..g.end] {
            "」" | "』" | "）" | "】" | "〕" | "〉" | "》" | "］" | "｝" | "〙" | "〗" => {
                effective_size(self.styles[g.span].size) / 2.0
            }
            _ => 0.0,
        }
    }

    fn remeasure(
        &self,
        start: Pen,
        le: usize,
        skip: Option<usize>,
        memo: &mut Option<Remeasure>,
    ) -> f32 {
        let ls = start.ls;
        let t = self.trail(ls, le);
        if t == ls {
            return 0.0;
        }
        let skip = skip.filter(|&k| k < t);
        if let Some(r) = memo.as_ref().filter(|r| {
            r.skip == skip
                && t <= r.t
                && (t == r.t || r.safe[t - ls] || r.reshapes >= RESHAPES_PER_LINE)
        }) {
            if t == r.t {
                return self.trimmed_width(r.width, ls, t, le);
            }
            let k = t - 1;
            let mut trim = self.last_trim(ls, k);
            let a = self.trimmed_advance(k, r.raw[k - ls], &mut trim);
            let mut pen = r.pens[k - ls];
            self.step_by(&mut pen, |_| a);
            return self.trimmed_width(pen.width(), ls, t, le);
        }
        let mut safe = Vec::new();
        let mut raw = self.raw_range(ls, t, Some(&mut safe));
        if let Some(k) = skip {
            raw[k - ls] = 0.0;
        }
        let mut trims = self.han_trim(ls, t);
        let adv: Vec<f32> = raw
            .iter()
            .zip(&mut trims)
            .enumerate()
            .map(|(i, (&a, trim))| self.trimmed_advance(ls + i, a, trim))
            .collect();
        let mut pen = start;
        let mut pens = Vec::with_capacity(t - ls + 1);
        pens.push(pen);
        for _ in ls..t {
            self.step(&mut pen, &adv);
            pens.push(pen);
        }
        let width = pen.width();
        let reshapes = memo.as_ref().map_or(0, |r| r.reshapes + 1);
        *memo = Some(Remeasure {
            t,
            skip,
            reshapes,
            width,
            raw,
            safe,
            pens,
        });
        self.trimmed_width(width, ls, t, le)
    }

    fn line_end_trim(&self, ls: usize, t: usize, le: usize) -> f32 {
        if t > ls && t == le && le < self.g.len() && !self.item_break[le] {
            self.end_trim(t)
        } else {
            0.0
        }
    }

    fn trimmed_width(&self, w: f32, ls: usize, t: usize, le: usize) -> f32 {
        if w > self.avail {
            w - self.line_end_trim(ls, t, le)
        } else {
            w
        }
    }

    fn place_gaps(&mut self, breaks: &[breaker::Break]) {
        for b in breaks {
            let ls = b.start;
            let Some(first) = self.g.get(ls) else {
                continue;
            };
            if first.gap_before == 0.0 {
                continue;
            }
            let lo = ls.checked_sub(1).map_or(0, |k| self.g[k].span + 1);
            let gap = (lo..first.span)
                .filter(|s| b.spans.binary_search(s).is_ok())
                .map(|s| 2.0 * self.styles[s].pad)
                .sum();
            self.g[ls].gap_before = gap;
        }
    }

    fn line(&self, b: &breaker::Break, top: f32) -> Line {
        let (ls, le, spans) = (b.start, b.end, &b.spans);
        let padded = |g: &G| g.nl && g.pad_before + g.pad_after > 0.0;
        let trail = self.trail(ls, le);
        let t = if b.forced && self.g.get(le).is_some_and(padded) {
            le + 1
        } else {
            trail
        };
        let skip = b.skip.filter(|&k| k < t);
        let (mut adv, mut trims) = self.shape_range(ls, t);
        let normal = |k: usize| self.styles[self.g[k].span].ws.collapses();
        let hidden = (trail..t).filter(|&k| self.g[k].hang && normal(k));
        for k in (skip.into_iter())
            .chain(b.collapsed.iter().copied())
            .chain(hidden)
        {
            if (ls..t).contains(&k) {
                adv[k - ls] = 0.0;
            }
        }
        let (full, mut pos) = self.walk(ls, t, &adv);
        let hang_pad: f32 = (t..le)
            .filter(|&k| {
                t > ls
                    && self.g[k].span == self.g[t - 1].span
                    && self.styles[self.g[k].span].ws.collapses()
            })
            .map(|k| self.g[k].pad_after)
            .sum();
        let full = full + hang_pad;
        let base = u8::from(self.rtl_base);
        let kept = |k: usize| {
            normal(k) && self.g[k].span == self.g[t - 1].span && !b.collapsed.contains(&k)
        };
        let hang_run = hang_pad > 0.0
            && ((t..le).any(|k| !normal(k)) && (t..le).any(kept)
                || self.g[t - 1].level != base
                    && ((t..le).any(|k| self.g[k].cr)
                        || b.forced
                            && self.g.get(le).is_some_and(|g| {
                                g.nl && self.text[g.start..g.end].starts_with('\r')
                            }))
                    && (t..le)
                        .any(|k| kept(k) && self.g[k].pad_after > 0.0 && self.g[k].level == base));
        let trim = if full > self.avail {
            self.line_end_trim(ls, t, le)
        } else {
            0.0
        };
        if let Some(p) = pos.last_mut() {
            p.1 -= trim;
        }
        let mut vpos = self.visual(ls, t, le, (hang_pad, hang_run), (skip, &b.collapsed), &pos);
        let hanging = |k: usize| {
            let st = &self.styles[self.g[k].span];
            st.ws == WhiteSpace::PreWrap && st.background.is_some()
        };
        let drawn = if !self.rtl_base && (t..le).any(hanging) {
            let adv = [adv.as_slice(), &self.shape_range(t, le).0].concat();
            vpos.extend_from_slice(&self.walk(ls, le, &adv).1[t - ls..]);
            le
        } else {
            t
        };
        let ink: Vec<usize> = (ls..t)
            .filter(|&k| {
                let g = &self.g[k];
                let drawn = !g.atom || self.styles[g.span].holds_text();
                drawn && !g.space && !g.tab && !g.nl && !g.cr
            })
            .collect();
        let ink_width = match (ink.first(), ink.last()) {
            (Some(&a), Some(&b)) => pos[b - ls].1 - pos[a - ls].0,
            _ => 0.0,
        };
        let shift = if self.rtl_base {
            self.avail - (full - trim)
        } else {
            0.0
        };
        let (mut above, mut below) = self.strut;
        let mut prev = None;
        let mut tallest = 0.0f32;
        let graphemes = (ls..le).map(|k| self.g[k].span);
        for span in graphemes.chain(spans.iter().copied()) {
            if prev == Some(span) {
                continue;
            }
            prev = Some(span);
            let st = &self.styles[span];
            let (a, b) = match st.atom {
                Some((_, bx)) if bx.align == BoxAlign::LineTop => {
                    tallest = tallest.max(bx.height + bx.margin_bottom);
                    continue;
                }
                Some((_, bx)) => {
                    let rise = bx.raised();
                    (bx.height + rise, (bx.margin_bottom - rise).max(0.0))
                }
                None => {
                    let (above, below) = half_leading(
                        self.fonts,
                        st.primary,
                        st.size,
                        st.line_height,
                        self.subpixel && !st.family.families().is_empty(),
                    );
                    (above - st.vertical_align, below + st.vertical_align)
                }
            };
            above = above.max(a);
            below = below.max(b);
        }
        below = below.max(tallest - above);
        if let Some(last) = trims.last_mut() {
            if self.g[t - 1].level % 2 == 1 {
                last.0 += trim;
            } else {
                last.1 += trim;
            }
        }
        let parent = |span: usize| {
            let st = &self.styles[span];
            if st.vertical_align != 0.0 {
                return 0.0;
            }
            st.background.map_or(-above, |bg| {
                let face = self.fonts.expect(st.primary);
                -(face.rounded_metrics(st.size, self.subpixel).0 + floor64(bg.padding_y))
            })
        };
        let mut runs = Vec::new();
        let mut boxes = Vec::new();
        let mut glyphs = Vec::new();
        let items = self.items(ls, t).into_iter().flat_map(|(a, b)| match skip {
            Some(k) if (a..b).contains(&k) => [(a, k), (k + 1, b)],
            _ => [(a, b), (b, b)],
        });
        for (a, b) in items.filter(|(a, b)| a < b) {
            let first = &self.g[a];
            if first.tab || first.nl || first.cr {
                continue;
            }
            let st = &self.styles[first.span];
            if let Some((inline, bx)) = st.atom {
                boxes.push(PlacedBox {
                    inline,
                    at: first.start,
                    x: shift + vpos[a - ls].0 + bx.margin_left,
                    y: match bx.align {
                        BoxAlign::LineTop => top,
                        _ => top + above - bx.raised() - bx.height,
                    },
                    width: bx.width,
                    height: bx.height,
                });
                continue;
            }
            self.shape_into(a, b, &mut glyphs);
            let origin = first.start;
            let end = self.g[b - 1].end - origin;
            let mut anchors: Vec<usize> = glyphs.iter().map(|g| g.cluster as usize).collect();
            anchors.sort_unstable();
            anchors.dedup();
            let index = |at: usize| a + self.g[a..b].partition_point(|g| g.start - origin < at);
            let graphemes = |cluster: u32| {
                let c = cluster as usize;
                let next = anchors[anchors.partition_point(|&x| x <= c)..]
                    .first()
                    .copied()
                    .unwrap_or(end);
                let first = (index(c + 1) - 1).max(a);
                first..index(next).max(first + 1)
            };
            let mut i = 0;
            while i < glyphs.len() {
                let span = self.g[graphemes(glyphs[i].cluster).start].span;
                let mut j = i;
                let mut start = f32::INFINITY;
                while j < glyphs.len() {
                    let ks = graphemes(glyphs[j].cluster);
                    if self.g[ks.start].span != span {
                        break;
                    }
                    if j == i || glyphs[j - 1].cluster != glyphs[j].cluster {
                        for k in ks {
                            start = start.min(vpos[k - ls].0);
                        }
                    }
                    j += 1;
                }
                let face = self.fonts.expect(first.face);
                let mut notdef = Vec::new();
                let mut last = None;
                let mut cluster_start = i;
                let mut x = shift + start;
                let mut out = Vec::with_capacity(j - i);
                let mut chars = Vec::with_capacity(j - i);
                let mut after = 0.0;
                for g in i..j {
                    let gl = &glyphs[g];
                    if g == 0 || glyphs[g - 1].cluster != gl.cluster {
                        cluster_start = g;
                        let before;
                        (before, after) = graphemes(gl.cluster).fold((0.0, 0.0), |(b, a), k| {
                            (b + trims[k - ls].0, a + trims[k - ls].1)
                        });
                        x -= before;
                    }
                    out.push(GlyphPos {
                        id: gl.id,
                        x: x + gl.dx,
                        y: -gl.dy,
                    });
                    chars.extend(self.text[origin + gl.cluster as usize..].chars().next());
                    if gl.id == 0 && last != Some(gl.cluster) {
                        last = Some(gl.cluster);
                        let c = gl.cluster as usize;
                        let next = anchors[anchors.partition_point(|&a| a <= c)..]
                            .first()
                            .copied()
                            .unwrap_or(end);
                        let cluster =
                            (cluster_start..j).take_while(|&k| glyphs[k].cluster == gl.cluster);
                        let emoji = face.is_emoji().then(|| {
                            cluster
                                .clone()
                                .find(|&k| glyphs[k].id != 0 && face.has_bitmap(glyphs[k].id))
                                .unwrap_or(cluster_start)
                        });
                        let mut missing = cluster.filter(|&k| glyphs[k].id == 0);
                        let mut glyph = g;
                        let mut chars = self.text[origin + c..origin + next].chars();
                        while let Some(ch) = if first.level % 2 == 1 {
                            chars.next_back()
                        } else {
                            chars.next()
                        } {
                            if !face.covers(ch) && !is_default_ignorable(ch) {
                                glyph = missing.next().unwrap_or(glyph);
                                let anchor = emoji.filter(|_| is_mark(ch)).unwrap_or(glyph);
                                notdef.push(Notdef {
                                    ch,
                                    glyph: anchor - i,
                                    advance: glyphs[anchor].adv,
                                });
                            }
                        }
                    }
                    x += gl.adv;
                    if glyphs.get(g + 1).is_none_or(|h| h.cluster != gl.cluster) {
                        x -= after;
                    }
                }
                runs.push(Run {
                    inline: span,
                    parent: parent(span),
                    face: first.face,
                    size: effective_size(st.size),
                    color: self.styles[span].color,
                    glyphs: out,
                    chars,
                    notdef,
                });
                i = j;
            }
        }
        let mut backgrounds = Vec::new();
        let mut paint_background = |inline: usize, x0: f32, x1: f32, left: bool, right: bool| {
            let st = &self.styles[inline];
            if let Some(bg) = st.background {
                let face = self.fonts.expect(st.primary);
                let (ascent, descent) = face.rounded_metrics(st.size, self.subpixel);
                let r = |round: bool| if round { bg.radius } else { 0.0 };
                backgrounds.push(Background {
                    x0: shift + x0,
                    x1: shift + x1,
                    ascent,
                    descent,
                    padding_y: bg.padding_y,
                    radii: Radii::corners(r(left), r(right), r(right), r(left)),
                    color: bg.color,
                    inline,
                });
            }
        };
        let mut empty = spans
            .iter()
            .copied()
            .filter(|&s| self.styles[s].empty && self.styles[s].pad > 0.0)
            .peekable();
        let mut segments = Vec::new();
        let mut k = ls;
        while k < drawn {
            let first = &self.g[k];
            let span = first.span;
            let mut gap = first.gap_before;
            while let Some(i) = empty.next_if(|&i| i < span) {
                let st = &self.styles[i];
                let width = 2.0 * st.pad;
                let (left, right) = vpos[k - ls];
                let x = if first.level % 2 == 1 {
                    ceil64(right) + first.pad_before + gap - width
                } else {
                    left - first.pad_before - gap
                };
                paint_background(i, x, x + width, true, true);
                gap -= width;
            }
            let s = k;
            while k < drawn && self.g[k].span == span {
                k += 1;
            }
            let st = &self.styles[span];
            let shown = s..k.min(t);
            let inked = shown
                .clone()
                .filter(|&j| !(self.g[j].nl || self.g[j].cr || self.g[j].atom));
            let (x0, x1) = inked.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), j| {
                (a.min(vpos[j - ls].0), b.max(vpos[j - ls].1))
            });
            if x0 < x1 {
                segments.push(Segment {
                    inline: span,
                    start: shown
                        .clone()
                        .map(|j| self.g[j].start)
                        .min()
                        .unwrap_or_default(),
                    end: shown.map(|j| self.g[j].end).max().unwrap_or_default(),
                    parent: parent(span),
                    face: st.primary,
                    x0: shift + x0,
                    x1: shift + x1,
                });
            }
            if st.background.is_some() {
                let x0 = (s..k).map(|j| vpos[j - ls].0).fold(f32::INFINITY, f32::min)
                    - self.g[s].pad_before;
                let text_end = (s..k)
                    .map(|j| vpos[j - ls].1)
                    .fold(f32::NEG_INFINITY, f32::max);
                let x1 = ceil64(text_end) + self.g[k - 1].pad_after;
                let joined = |other: usize| joined(&self.styles, span, other);
                let opens = s == 0 || !joined(self.g[s - 1].span);
                let end = k + usize::from(b.forced && k == le);
                let closes = self.g.get(end).is_none_or(|g| !joined(g.span));
                let (left, right) = if self.rtl_base {
                    (closes, opens)
                } else {
                    (opens, closes)
                };
                paint_background(span, x0, x1, left, right);
            }
        }
        let mut advance = full;
        for i in empty {
            let st = &self.styles[i];
            let width = 2.0 * st.pad;
            let x = if self.rtl_base {
                full - advance - width
            } else {
                advance - trim
            };
            paint_background(i, x, x + width, true, true);
            advance += width;
        }
        let mut whole: Vec<Background> = Vec::with_capacity(backgrounds.len());
        for next in backgrounds {
            let ends = self.styles[next.inline].ends_background();
            match whole
                .last_mut()
                .filter(|b| ends && b.inline + 1 == next.inline)
            {
                Some(open) => open.join(next),
                None => whole.push(next),
            }
        }
        let range = if le > ls {
            self.g[ls].start..self.g[le - 1].end
        } else {
            let at = self.g.get(ls).map_or(self.text.len(), |g| g.start);
            at..at
        };
        Line {
            range,
            top,
            height: above + below,
            baseline: top + above,
            ink_width,
            advance,
            least: advance + self.cut_item(ls, t, &adv),
            boxes,
            segments,
            runs,
            backgrounds: whole,
        }
    }

    fn visual(
        &self,
        ls: usize,
        t: usize,
        le: usize,
        (hang_pad, hang_run): (f32, bool),
        (skip, collapsed): (Option<usize>, &[usize]),
        pos: &[(f32, f32)],
    ) -> Vec<(f32, f32)> {
        if !self.rtl_base && (ls..t).all(|k| self.g[k].level.is_multiple_of(2)) {
            return pos.to_vec();
        }
        let mut groups: Vec<(usize, usize)> = Vec::new();
        for k in ls..t {
            if k == ls || self.item_break[k] {
                groups.push((k, k + 1));
            } else if let Some(g) = groups.last_mut() {
                g.1 = k + 1;
            }
        }
        let base = u8::from(self.rtl_base);
        let tail = (ls..le)
            .rev()
            .take_while(|&k| self.g[k].cr)
            .last()
            .unwrap_or(t);
        let mut levels: Vec<u8> = groups
            .iter()
            .map(|&(a, _)| if a >= tail { base } else { self.g[a].level })
            .collect();
        if let Some(gi) = groups
            .iter()
            .position(|&(a, b)| Some(a) == skip && b == a + 1)
        {
            if let Some(&next) = levels.get(gi + 1) {
                levels[gi] = next;
                for j in (0..gi).rev().take_while(|&j| self.g[groups[j].0].cr) {
                    levels[j] = next;
                }
            }
        }
        for gi in 1..groups.len() {
            let (a, b) = groups[gi];
            if b == a + 1
                && collapsed.contains(&a)
                && self.g[groups[gi - 1].0].span == self.g[a].span
            {
                levels[gi] = levels[gi - 1];
            }
        }
        let hang = if hang_run {
            levels.push(base);
            groups.len()
        } else {
            groups.len().saturating_sub(1)
        };
        let mut vpos = pos.to_vec();
        let mut cursor = 0.0f32;
        let order = visual_order(&levels);
        let span = |gi: usize| self.g[groups.get(gi).map_or(t - 1, |g| g.0)].span;
        for run in order.chunk_by(|&x, &y| span(x) == span(y)) {
            let groups_of = || run.iter().filter_map(|&gi| groups.get(gi));
            let start: f32 = groups_of().map(|&(a, _)| self.g[a].pad_before).sum();
            let end: f32 = groups_of()
                .map(|&(_, b)| self.g[b - 1].pad_after)
                .sum::<f32>()
                + if run.contains(&hang) { hang_pad } else { 0.0 };
            let (pad_left, pad_right) = if self.rtl_base {
                (end, start)
            } else {
                (start, end)
            };
            cursor += pad_left;
            for &gi in run {
                let Some(&(a, b)) = groups.get(gi) else {
                    continue;
                };
                let odd = levels[gi] % 2 == 1;
                if !odd {
                    cursor += self.g[a].gap_before;
                }
                let left = pos[a - ls].0;
                let right = pos[b - 1 - ls].1;
                for k in a..b {
                    let (x0, x1) = pos[k - ls];
                    vpos[k - ls] = if odd {
                        (cursor + (right - x1), cursor + (right - x0))
                    } else {
                        (cursor + (x0 - left), cursor + (x1 - left))
                    };
                }
                cursor += ceil64(right - left);
                if odd {
                    cursor += self.g[a].gap_before;
                }
            }
            cursor += pad_right;
        }
        vpos
    }
}

pub(crate) fn resolved_levels(bidi: &BidiInfo) -> Vec<Level> {
    let mut levels = line_levels(bidi);
    boundary_neutral_levels(bidi, &mut levels);
    levels
}

fn line_levels(bidi: &BidiInfo) -> Vec<Level> {
    use BidiClass::{B, BN, FSI, LRE, LRI, LRO, PDF, PDI, RLE, RLI, RLO, S, WS};
    let mut levels = bidi.levels.clone();
    for para in &bidi.paragraphs {
        let range = para.range.clone();
        let mut reset_from = Some(range.start);
        let mut prev = para.level;
        for (offset, c) in bidi.text[range.clone()].char_indices() {
            let i = range.start + offset;
            let end = i + c.len_utf8();
            match bidi.original_classes[i] {
                B | S => {
                    levels[reset_from.unwrap_or(i)..end].fill(para.level);
                    reset_from = None;
                }
                WS | FSI | LRI | RLI | PDI => {
                    reset_from.get_or_insert(i);
                }
                RLE | LRE | RLO | LRO | PDF | BN => {
                    reset_from.get_or_insert(i);
                    levels[i..end].fill(prev);
                }
                _ => reset_from = None,
            }
            prev = levels[i];
        }
        if let Some(from) = reset_from {
            levels[from..range.end].fill(para.level);
        }
    }
    levels
}

fn boundary_neutral_levels(bidi: &BidiInfo, levels: &mut [Level]) {
    let mut next = None;
    for (i, _) in bidi.text.char_indices().rev() {
        match bidi.original_classes[i] {
            BidiClass::BN => {
                if let Some(level) = next {
                    levels[i] = level;
                }
            }
            BidiClass::B | BidiClass::S => next = None,
            _ => next = Some(levels[i]),
        }
    }
}

fn carriage_return_levels(text: &str, span_of: &[usize], levels: &mut [Level]) {
    let mut next = None;
    let mut found = Vec::new();
    for (i, c) in text.char_indices().rev() {
        if c == '\r' {
            found.push((i, next));
        } else {
            next = Some((i, c));
        }
    }
    for (i, next) in found.into_iter().rev() {
        let inner = next
            .filter(|&(k, c)| c != '\n' && span_of[k] == span_of[i])
            .map(|(k, _)| k);
        let before = text[..i]
            .char_indices()
            .next_back()
            .filter(|&(_, c)| c != '\n')
            .map(|(j, _)| j);
        let own = before.filter(|&j| span_of[j] == span_of[i]);
        if let Some(j) = inner.or(own).or(next.map(|(k, _)| k)).or(before) {
            levels[i] = levels[j];
        }
    }
}

pub(crate) fn visual_order(levels: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let Some(&max) = levels.iter().max() else {
        return order;
    };
    let min_odd = levels
        .iter()
        .copied()
        .filter(|l| l % 2 == 1)
        .min()
        .unwrap_or(max + 1);
    let mut lvl = max;
    while lvl >= min_odd && lvl > 0 {
        let mut i = 0;
        while i < order.len() {
            if levels[order[i]] >= lvl {
                let s = i;
                while i < order.len() && levels[order[i]] >= lvl {
                    i += 1;
                }
                order[s..i].reverse();
            } else {
                i += 1;
            }
        }
        lvl -= 1;
    }
    order
}

pub const MIN_FONT_SIZE: f32 = 0.0;
pub const MAX_FONT_SIZE: f32 = 256.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayoutError {
    FontSize { size: f32, min: f32, max: f32 },
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayoutError::FontSize { size, min, max } => {
                write!(f, "font size {size} px is outside {min} to {max} px")
            }
        }
    }
}

impl std::error::Error for LayoutError {}

fn check_size(size: f32) -> Result<(), LayoutError> {
    if (MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&size) {
        Ok(())
    } else {
        Err(LayoutError::FontSize {
            size,
            min: MIN_FONT_SIZE,
            max: MAX_FONT_SIZE,
        })
    }
}

pub fn layout(
    fonts: &Fonts,
    para: &Paragraph,
    inlines: &[Inline],
) -> Result<TextLayout, LayoutError> {
    layout_with_text_nodes(fonts, para, inlines, &[])
}

pub(crate) fn layout_with_text_nodes(
    fonts: &Fonts,
    para: &Paragraph,
    inlines: &[Inline],
    text_nodes: &[usize],
) -> Result<TextLayout, LayoutError> {
    check_size(para.strut.size)?;
    for inline in inlines {
        if let Inline::Text { style, .. } = inline {
            check_size(style.size)?;
        }
    }
    let mut p = Para::new(fonts, para, inlines);
    for &i in text_nodes {
        p.styles[i].text_node = true;
    }
    let mut lines = Vec::new();
    let mut top = 0.0f32;
    let breaks = breaker::Breaker::new(&p).run();
    p.place_gaps(&breaks);
    for b in &breaks {
        let line = p.line(b, top);
        top += line.height;
        lines.push(line);
    }
    p.close_items(&breaks, &mut lines);
    Ok(TextLayout {
        text: p.text,
        lines,
        height: top,
        generated: Vec::new(),
        labels: Vec::new(),
    })
}
