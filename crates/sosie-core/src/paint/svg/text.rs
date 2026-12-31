use super::canvas::{Canvas, Clip, Cover, Region};
use super::draw::{premul, Done, Held, Item, Renderer};
use super::outline::Outline;
use super::style::{self, Anchor, Baseline, Embedding, Paint, Style};
use super::track::Track;
use super::transform::{Length, Space};
use super::{path, pen};
use crate::fonts::{
    effective_size, emoji_prefix, fake_bold, Around, Face, FaceId, FamilyList, Run, Synthetic,
    EMBEDDED,
};
use crate::github::html::{Node, NodeId};
use crate::paint::curve::Figure;
use crate::paint::emoji::{self, Sprite};
use crate::paint::{glyph, ImageError};
use crate::punctuation::{Forms, Sign};
use crate::shape::{shape_with, Excerpt, Ligatures, ShapedGlyph};
use crate::text::{resolved_levels, visual_order, Advances};
use crate::Rgba;
use crate::{linebreak, script};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use tiny_skia::{FillRule, Path, Rect, Stroke, Transform};
use unicode_bidi::{BidiInfo, Level as BidiLevel};

const NAME_WORK: u64 = 1 << 3;
const MARK_WORK: u64 = 1 << 6;
const LETTER_WORK: u64 = 1 << 10;
const SPAN_WORK: u64 = 1 << 12;
const RUN_WORK: u64 = 1 << 16;
const CHAR_WORK: u64 = 1 << 12;
const LONGEST_RUN: usize = 1 << 10;
const RULE_WORK: u64 = 1 << 6;
const GLYPH_WORK: u64 = 1 << 18;
const PLACE_WORK: u64 = 1 << 9;
const POINT_WORK: u64 = 1 << 6;
const EMOJI_WORK: u64 = 1 << 14;
const EMOJI_PIXEL_WORK: u64 = 4;
const OUTLINE_WORK: u64 = 4096;
const LARGEST_MASK: f32 = 256.0;
const CANONICAL: f32 = 64.0;
const LARGEST_KEPT: f32 = 512.0;
const MASK_BYTES: u64 = 128;
const MASKS_KEPT: u64 = 1 << 23;
const FARTHEST: f32 = 1e6;

const FIRST_RTL: char = '\u{590}';

const GRAY: Rgba = Rgba::rgb(127, 128, 127);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Key {
    face: FaceId,
    glyph: u32,
    size: u32,
}

impl Key {
    fn new(face: &Face, glyph: u32, size: f32) -> Key {
        Key {
            face: face.id,
            glyph,
            size: size.to_bits(),
        }
    }
}

#[derive(PartialEq, Eq, Hash)]
struct MaskKey {
    outline: Key,
    place: [u32; 7],
    bold: bool,
    stroke: Option<[u32; 4]>,
}

#[derive(Default)]
pub(super) struct Masks {
    known: HashMap<MaskKey, Option<Rc<Cover>>>,
    bytes: u64,
}

struct Pen<'s> {
    size: f32,
    drawn: f32,
    bold: bool,
    stroke: Option<&'s Style>,
    zoom: f32,
}

struct Letter {
    region: Region,
    alpha: Rc<Cover>,
    masked: bool,
}

impl Letter {
    fn new(cover: Cover, masked: bool) -> Letter {
        Letter {
            region: cover.0,
            alpha: Rc::new(cover),
            masked,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Placed {
    face: FaceId,
    glyph: u32,
    x: f32,
    y: f32,
    adv: f32,
    style: usize,
    hidden: bool,
    turn: Option<Transform>,
}

struct Span {
    id: NodeId,
    parent: usize,
    end: usize,
}

struct Piece {
    span: usize,
    glyphs: Range<usize>,
}

struct Coat<'l> {
    alpha: u32,
    lut: &'static [u8; 256],
    source: Option<Held>,
    stroke: Option<&'l Style>,
}

#[derive(Clone, Copy)]
pub(super) struct Letters<'l> {
    pub laid: &'l Laid,
    pieces: &'l [Piece],
    span: usize,
}

pub(super) struct Laid {
    glyphs: Vec<Placed>,
    styles: Vec<Style>,
    spans: Vec<Span>,
    pieces: Vec<Piece>,
    stretch: f32,
    zoom: f32,
    heights: Vec<(f32, f32)>,
    frame: OnceCell<Option<Rect>>,
}

impl Laid {
    pub fn width(&self) -> f32 {
        let (from, to) = extent(&self.glyphs);
        (to - from).max(0.0)
    }

    pub fn shift(&mut self, x: f32, y: f32) {
        for glyph in &mut self.glyphs {
            glyph.x += x;
            glyph.y += y;
        }
    }

    fn place(&self, g: &Placed, ctm: Transform) -> (Transform, f32) {
        let at = ctm
            .pre_concat(g.turn.unwrap_or_default())
            .pre_translate(g.x, g.y)
            .pre_scale(self.stretch, 1.0);
        let [sx, ky, kx, sy] =
            [at.sx, at.ky, at.kx, at.sy].map(|v| relaxed(v / self.zoom) * self.zoom);
        let size = effective_size(self.styles[g.style].size * self.zoom) / self.zoom;
        (Transform::from_row(sx, ky, kx, sy, at.tx, at.ty), size)
    }

    fn shown(&self) -> impl Iterator<Item = &Placed> {
        self.glyphs.iter().filter(|g| !g.hidden)
    }
}

#[derive(Clone, Copy, Default)]
struct Level {
    style: usize,
    path: Option<usize>,
    inner: bool,
}

#[derive(Default)]
struct Gathered {
    styles: Vec<Style>,
    spans: Vec<Span>,
    paths: Vec<(NodeId, usize)>,
    chars: Vec<Ch>,
}

#[derive(Clone, Copy, Default)]
struct Rise {
    letters: f32,
    line: f32,
    ascent: f32,
    descent: f32,
}

#[derive(Clone, Copy, Default)]
struct Depth {
    own: u8,
    before: u8,
}

struct Part {
    at: usize,
    depth: Depth,
    glyphs: Range<usize>,
    css: f32,
    width: f32,
    x: f32,
    y: f32,
    line: f32,
    turn: Option<Transform>,
    hidden: bool,
}

#[derive(Clone, Copy)]
struct Spot {
    part: usize,
    x: f32,
    y: f32,
    stretched: f32,
    chunk: bool,
}

struct Ch {
    c: char,
    kept: bool,
    node: NodeId,
    style: usize,
    path: Option<usize>,
    inner: bool,
    chunk: bool,
    x: Option<f32>,
    y: Option<f32>,
    dx: Option<f32>,
    dy: Option<f32>,
}

impl Ch {
    fn moves(&self) -> bool {
        [self.x, self.y, self.dx, self.dy]
            .iter()
            .any(Option::is_some)
    }
}

impl Embedding {
    fn marks(self, rtl: bool) -> [&'static str; 2] {
        let way = |ltr, right| if rtl { right } else { ltr };
        match self {
            Embedding::Normal => ["", ""],
            Embedding::Embed => [way("\u{202a}", "\u{202b}"), "\u{202c}"],
            Embedding::Override => [way("\u{202d}", "\u{202e}"), "\u{202c}"],
            Embedding::Isolate => [way("\u{2066}", "\u{2067}"), "\u{2069}"],
            Embedding::IsolateOverride => [
                way("\u{2068}\u{202d}", "\u{2068}\u{202e}"),
                "\u{202c}\u{2069}",
            ],
            Embedding::Plaintext => ["\u{2068}", "\u{2069}"],
        }
    }
}

fn sides(path: &Path, slant: f32) -> [f32; 4] {
    let mut sides = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in path.points() {
        let at = [p.x - slant * p.y, p.y];
        for k in 0..2 {
            sides[k] = sides[k].min(at[k]);
            sides[k + 2] = sides[k + 2].max(at[k]);
        }
    }
    sides
}

fn relaxed(v: f32) -> f32 {
    (v * 1024.0).round() / 1024.0
}

fn on_grid(v: f32, round: fn(f32) -> f32) -> f32 {
    round(v * 64.0) / 64.0
}

impl<'a> Renderer<'a> {
    fn face(&self, id: FaceId) -> &'a Face {
        match id.checked_sub(EMBEDDED) {
            Some(own) => &self.svg.fonts[usize::from(own)].1,
            None => self.fonts.expect(id),
        }
    }

    fn gather(&mut self, id: NodeId, level: Level, text: &mut Gathered) -> Done {
        let svg = self.svg;
        let start = text.chars.len();
        let tag = svg.tree.name(id).unwrap_or_default();
        let above = svg.tree.parent(id).and_then(|up| svg.tree.name(up));
        for &k in svg.tree.children(id) {
            match svg.tree.node(k) {
                Node::Text(t) => {
                    for c in t.chars() {
                        let c = if matches!(c, '\n' | '\r' | '\t') {
                            ' '
                        } else {
                            c
                        };
                        let kept = text.styles[level.style].gaps;
                        let joins = |last: &Ch| last.c == ' ' && !last.kept;
                        if c == ' ' && !kept && text.chars.last().is_none_or(joins) {
                            continue;
                        }
                        self.budget.spend(LETTER_WORK)?;
                        text.chars.push(Ch {
                            c,
                            kept,
                            node: k,
                            style: level.style,
                            path: level.path,
                            inner: level.inner,
                            chunk: false,
                            x: None,
                            y: None,
                            dx: None,
                            dy: None,
                        });
                    }
                }
                Node::Element { name, .. }
                    if svg.value(k, "display") != Some("none")
                        && match name.as_str() {
                            "a" | "tspan" => true,
                            "textPath" => match tag {
                                "a" => above == Some("text"),
                                _ => tag == "text",
                            },
                            _ => false,
                        } =>
                {
                    self.budget.spend(SPAN_WORK)?;
                    let style = text.styles[level.style].cascade(|p| svg.value(k, p));
                    text.styles.push(style);
                    text.spans.push(Span {
                        id: k,
                        parent: level.style,
                        end: 0,
                    });
                    let mut inner = Level {
                        style: text.styles.len() - 1,
                        inner: level.path.is_some() && (level.inner || name == "tspan"),
                        ..level
                    };
                    if name == "textPath" {
                        inner.path = Some(text.paths.len());
                        text.paths.push((k, inner.style));
                    }
                    self.gather(k, inner, text)?;
                    text.spans[inner.style].end = text.styles.len();
                }
                _ => {}
            }
        }
        if matches!(tag, "a" | "textPath") {
            return Ok(());
        }
        let size = text.styles[level.style].size;
        let count = text.chars.len() - start;
        let list = |name: &str, axis: u8| -> Vec<f32> {
            let (w, h) = self.viewport;
            let base = if axis == 0 { w } else { h };
            self.attr(id, name)
                .map(|v| {
                    v.split(|c: char| c == ',' || c.is_ascii_whitespace())
                        .filter(|p| !p.is_empty())
                        .take(count)
                        .map_while(|p| style::length(p, size, base))
                        .collect()
                })
                .unwrap_or_default()
        };
        let slots = &mut text.chars[start..];
        for (ch, v) in slots.iter_mut().zip(list("x", 0)) {
            ch.x.get_or_insert(v);
            ch.chunk |= !ch.inner || level.path.is_some();
        }
        for (ch, v) in slots.iter_mut().zip(list("y", 1)) {
            ch.chunk |= !ch.inner;
            if ch.path.is_none() {
                ch.y.get_or_insert(v);
            }
        }
        for (ch, v) in slots.iter_mut().zip(list("dx", 0)) {
            ch.dx.get_or_insert(v);
        }
        for (ch, v) in slots.iter_mut().zip(list("dy", 1)) {
            ch.dy.get_or_insert(v);
        }
        Ok(())
    }

    fn rise(&self, face: FaceId, style: &Style, line: Option<Baseline>, zoom: f32) -> Rise {
        let (face, size) = (self.face(face), style.size * zoom);
        let (ascent, descent) = face.rounded_metrics(size, false);
        let half_x = face.x_height * size / face.upem / 2.0;
        let above = |baseline| match baseline {
            Baseline::Auto | Baseline::Alphabetic => 0.0,
            Baseline::Central => (ascent - descent) / 2.0,
            Baseline::Hanging => ascent - on_grid(ascent / 5.0, f32::round),
            Baseline::Mathematical => ascent / 2.0,
            Baseline::Middle => ascent - on_grid(ascent - half_x, f32::round),
            Baseline::Over => ascent,
            Baseline::Under => -descent,
        };
        let (own, flow) = (above(style.baseline), above(style.dominant));
        let rise = line.map_or(own, |line| {
            let line = above(line);
            let shown = match style.dominant {
                Baseline::Auto => line,
                _ => flow,
            };
            shown - line + (own - flow + line + 0.5).floor()
        });
        Rise {
            letters: rise / zoom,
            line: (rise - flow) / zoom,
            ascent,
            descent,
        }
    }

    fn levels(
        &mut self,
        chars: &[Ch],
        spans: &[Span],
        styles: &[Style],
    ) -> Result<Vec<Depth>, ImageError> {
        let plain = |s: &Style| !s.rtl && s.embedding == Embedding::Normal;
        if styles.iter().all(plain) && chars.iter().all(|ch| ch.c < FIRST_RTL) {
            return Ok(vec![Depth::default(); chars.len()]);
        }
        let marks: Vec<_> = styles.iter().map(|s| s.embedding.marks(s.rtl)).collect();
        let mut outer = vec![0; styles.len()];
        for span in 1..styles.len() {
            let parent = spans[span].parent;
            let own = parent > 0 && !marks[parent][0].is_empty();
            outer[span] = if own { parent } else { outer[parent] };
        }
        let whole = match styles[0].embedding {
            Embedding::Override | Embedding::IsolateOverride => Embedding::Override,
            _ => Embedding::Normal,
        };
        let whole = whole.marks(styles[0].rtl);
        let apart = chars.iter().skip(1).any(|ch| ch.chunk);
        let isolate = match apart {
            true => Embedding::Isolate.marks(styles[0].rtl),
            false => ["", ""],
        };
        let mut text = String::new();
        let mut at = Vec::with_capacity(chars.len());
        let (mut open, mut path) = (Vec::<usize>::new(), Vec::new());
        let mut inside = usize::MAX;
        for ch in chars {
            let from = text.len();
            if ch.style != inside || ch.chunk {
                path.clear();
                let mut span = ch.style;
                while span > 0 {
                    if !marks[span][0].is_empty() {
                        path.push(span);
                    }
                    span = outer[span];
                }
                path.push(0);
                path.reverse();
                let shared = open.iter().zip(&path).take_while(|(a, b)| a == b);
                let kept = if ch.chunk { 0 } else { shared.count() };
                self.budget
                    .spend((open.len() + path.len()) as u64 * MARK_WORK)?;
                for &span in open[kept..].iter().rev() {
                    if span == 0 {
                        text += whole[1];
                        text += isolate[1];
                    } else {
                        text += marks[span][1];
                    }
                }
                for &span in &path[kept..] {
                    if span == 0 {
                        text += isolate[0];
                        text += whole[0];
                    } else {
                        text += marks[span][0];
                    }
                }
                std::mem::swap(&mut open, &mut path);
                inside = ch.style;
            }
            at.push((from, text.len()));
            text.push(ch.c);
        }
        let base = match (styles[0].embedding, styles[0].rtl) {
            (Embedding::Plaintext, _) => None,
            (_, true) => Some(BidiLevel::rtl()),
            (_, false) => Some(BidiLevel::ltr()),
        };
        self.budget.spend(text.len() as u64 * MARK_WORK)?;
        let levels = resolved_levels(&BidiInfo::new(&text, base));
        let depths = at.into_iter().map(|(from, at)| Depth {
            own: levels[at].number(),
            before: levels[from..=at]
                .iter()
                .map(BidiLevel::number)
                .min()
                .unwrap_or(0),
        });
        Ok(depths.collect())
    }

    pub(super) fn layout(
        &mut self,
        id: NodeId,
        style: &Style,
        zoom: f32,
    ) -> Result<Laid, ImageError> {
        let own = self.svg.value(id, "white-space").and_then(style::gaps);
        let mut text = Gathered {
            styles: vec![Style {
                gaps: own.unwrap_or_default(),
                ..style.clone()
            }],
            spans: vec![Span {
                id,
                parent: 0,
                end: 0,
            }],
            ..Gathered::default()
        };
        self.gather(id, Level::default(), &mut text)?;
        text.spans[0].end = text.styles.len();
        let Gathered {
            styles,
            spans,
            paths,
            mut chars,
        } = text;
        while chars.last().is_some_and(|c| c.c == ' ' && !c.kept) {
            chars.pop();
        }
        let mut inside = None;
        for (i, ch) in chars.iter_mut().enumerate() {
            if i == 0 || (ch.path.is_some() && ch.path != inside) {
                ch.x.get_or_insert(0.0);
                ch.y.get_or_insert(0.0);
                ch.chunk = true;
            }
            inside = ch.path;
        }
        let levels = self.levels(&chars, &spans, &styles)?;
        let text: String = chars.iter().map(|ch| ch.c).collect();
        let scripts = script::resolve(&text);
        self.fonts.want(&text, &scripts);
        let mut selected = Vec::with_capacity(chars.len());
        let mut rises = vec![Rise::default(); styles.len()];
        let mut previous = None;
        let mut stack: Option<(usize, Rc<FamilyList>, FaceId, Vec<FaceId>)> = None;
        let bounds = linebreak::grapheme_boundaries(&text);
        let mut run_end = 0;
        let mut run = Run::default();
        for (at, pair) in bounds.windows(2).enumerate() {
            let start = pair[0];
            let cluster = &text[start..pair[1]];
            let index = chars[selected.len()].style;
            let st = &styles[index];
            if !matches!(stack, Some((i, ..)) if i == index) {
                let families = Rc::clone(&st.family);
                let primary = self.fonts.primary(&families, st.weight, st.italic);
                let mut own = Vec::new();
                if !self.svg.fonts.is_empty() {
                    self.budget.spend(st.names.len() as u64 * NAME_WORK)?;
                    own = self.svg.embedded(&st.names);
                }
                let first = own.first().copied().unwrap_or(primary);
                let line = (index > 0).then_some(styles[0].dominant);
                rises[index] = self.rise(first, st, line, zoom);
                stack = Some((index, families, primary, own));
            }
            let (_, families, primary, own) = stack.as_ref().unwrap();
            let code = scripts[start];
            let covers = |&id: &FaceId| cluster.chars().all(|c| self.face(id).covers_text(c));
            let own = own.iter().copied().find(covers);
            let face = if let Some(own) = own {
                own
            } else if cluster == " " {
                *primary
            } else {
                if start >= run_end {
                    let from = selected.len();
                    let mut k = from;
                    let mut last = index;
                    let clusters = bounds[at..].windows(2).take_while(|w| {
                        let (ch, cluster) = (&chars[k], &text[w[0]..w[1]]);
                        let ends = ch.chunk || emoji_prefix(cluster).is_some();
                        let same = (ch.style == last
                            || styles[ch.style].has_font_of(&styles[last]))
                            && levels[k].own == levels[from].own
                            && scripts[w[0]] == code
                            && (k == from || !ends);
                        k += cluster.chars().count();
                        last = ch.style;
                        same
                    });
                    run_end = clusters.last().map_or(start, |w| w[1]);
                    run = self.fonts.run(&text[start..run_end]);
                }
                self.fonts.select(
                    *primary,
                    families,
                    st.weight,
                    st.italic,
                    cluster,
                    Around {
                        run,
                        previous: previous.unwrap_or(*primary),
                    },
                )
            };
            let drawn = self.face(face);
            if st.weight > 500 && drawn.forms().is_some() && families.names(drawn) {
                self.missing.insert("font-weight");
            }
            previous = own.is_none().then_some(face).or(previous);
            for (offset, _) in cluster.char_indices() {
                selected.push((start + offset, face, code));
            }
        }
        let forms = |&(_, face, _): &(usize, FaceId, u16)| self.face(face).forms();
        let forms: Vec<Option<Forms>> = selected.iter().map(forms).collect();
        let closes_up = |k: usize| {
            let Some(forms) = forms[k] else {
                return (false, false);
            };
            let sign = |k: usize| {
                let sign = |ch: &Ch| Sign::of(ch.c.encode_utf8(&mut [0; 4]), forms);
                chars.get(k).map_or(Sign::Other, sign)
            };
            let near = |k: usize| chars.get(k).is_some_and(|ch| !ch.chunk);
            let lead = k > 0 && near(k) && sign(k).closes_up_to(sign(k - 1));
            let tail = near(k + 1) && sign(k).closes_up_before(sign(k + 1));
            if levels[k].own % 2 == 1 && sign(k).mirrors() {
                (tail, lead)
            } else {
                (lead, tail)
            }
        };
        let mut letters = Vec::new();
        let mut owner = Vec::new();
        let mut shaped: Vec<ShapedGlyph> = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let ch = &chars[i];
            let st = &styles[ch.style];
            let (start, face, code) = selected[i];
            let rtl = levels[i].own % 2 == 1;
            let spacing = if script::is_cursive(code) {
                0.0
            } else {
                st.spacing * zoom
            };
            let most = if face >= EMBEDDED {
                i + LONGEST_RUN
            } else {
                chars.len()
            };
            let mut j = i + 1;
            while j < chars.len().min(most) {
                let n = &chars[j];
                let next = &styles[n.style];
                let same = next.size == st.size && next.spacing == st.spacing;
                let same = same && levels[j].own == levels[i].own;
                let apart = n.chunk || (zoom != 1.0 && n.node != ch.node);
                if !same || apart || (selected[j].1, selected[j].2) != (face, code) {
                    break;
                }
                j += 1;
            }
            let end = selected.get(j).map_or(text.len(), |s| s.0);
            let joins = |at: usize| chars.get(at).is_some_and(|ch| !ch.chunk);
            let before = if joins(i) { &text[..start] } else { "" };
            let after = if joins(j) { &text[end..] } else { "" };
            shaped.clear();
            if face >= EMBEDDED {
                let rules = u64::from(self.face(face).layout_rules) * RULE_WORK;
                let length = (j - i) as u64;
                self.budget
                    .spend(RUN_WORK + rules + length * (CHAR_WORK + rules))?;
            }
            shape_with(
                self.face(face),
                Excerpt {
                    before,
                    text: &text[start..end],
                    after,
                },
                st.size * zoom,
                Advances::FreeType,
                rtl,
                if st.spacing == 0.0 {
                    Ligatures::Common
                } else {
                    Ligatures::Off
                },
                script::hb_script(code),
                &mut shaped,
            );
            if face >= EMBEDDED {
                self.budget.spend(shaped.len() as u64 * PLACE_WORK)?;
            }
            let from = letters.len();
            for (n, g) in shaped.iter().enumerate() {
                let next = shaped.get(n + 1).map(|next| next.cluster);
                let ends = next != Some(g.cluster);
                let k = selected[i..j]
                    .partition_point(|&(b, _, _)| b <= start + g.cluster as usize)
                    .saturating_sub(1);
                let half = st.size * zoom / 2.0;
                let (lead, tail) = closes_up(i + k);
                let lead = if lead { half } else { 0.0 };
                let tail = if tail { half } else { 0.0 };
                letters.push(Placed {
                    face,
                    glyph: g.id,
                    x: g.dx - lead,
                    y: -g.dy / zoom,
                    adv: g.adv - lead - tail + if ends { spacing } else { 0.0 },
                    style: chars[i + k].style,
                    hidden: false,
                    turn: None,
                });
                owner.push(i + k);
            }
            if rtl {
                letters[from..].reverse();
                owner[from..].reverse();
            }
            i = j;
        }
        let length = self
            .attr(id, "textLength")
            .and_then(|v| style::length(v, style.size, self.viewport.0))
            .map(|l| l * zoom)
            .filter(|&l| l > 0.0);
        let stretches = self.attr(id, "lengthAdjust") == Some("spacingAndGlyphs");
        let spread = length.is_some() && !stretches;
        let mut starts = vec![false; chars.len()];
        for &at in &owner {
            starts[at] = true;
        }
        let mut parts: Vec<Part> = Vec::new();
        let mut spots = Vec::with_capacity(chars.len());
        let mut split = false;
        for (at, ch) in chars.iter().enumerate() {
            split |= spread || ch.path.is_some() || ch.moves();
            let other = |last: &Ch| last.node != ch.node || levels[at].own != levels[at - 1].own;
            let apart = at == 0 || other(&chars[at - 1]);
            if apart || (starts[at] && split) {
                parts.push(Part {
                    at,
                    depth: levels[at],
                    glyphs: 0..0,
                    css: 0.0,
                    width: 0.0,
                    x: 0.0,
                    y: 0.0,
                    line: 0.0,
                    turn: None,
                    hidden: false,
                });
            }
            split &= !(apart || starts[at]);
            spots.push(Spot {
                part: parts.len() - 1,
                x: 0.0,
                y: 0.0,
                stretched: 0.0,
                chunk: ch.chunk,
            });
        }
        let depths = parts
            .iter()
            .flat_map(|part| [part.depth.before, part.depth.own]);
        let order = visual_order(&depths.collect::<Vec<_>>());
        let order: Vec<usize> = order
            .iter()
            .filter(|&n| n % 2 == 1)
            .map(|n| n / 2)
            .collect();
        let mut glyphs: Vec<Placed> = Vec::with_capacity(letters.len());
        let mut css = 0.0;
        for &n in &order {
            let next = parts.get(n + 1).map_or(chars.len(), |next| next.at);
            let part = &mut parts[n];
            let own = |at: usize| owner.partition_point(|&k| k < at);
            let own = &letters[own(part.at)..own(next)];
            let from = glyphs.len();
            if part.depth.own % 2 == 1 {
                glyphs.extend(own.iter().rev());
            } else {
                glyphs.extend(own);
            }
            let mut width = 0.0;
            for g in &mut glyphs[from..] {
                g.x += width;
                width += g.adv;
            }
            let whole = on_grid(width, f32::ceil);
            if let Some(last) = glyphs[from..].last_mut() {
                last.adv += whole - width;
            }
            (part.css, part.width) = (css, whole);
            part.glyphs = from..glyphs.len();
            css += whole;
        }
        let (mut shift, mut pen) = (0.0, 0.0);
        for (spot, ch) in spots.iter_mut().zip(&chars) {
            if ch.x.is_some() {
                shift = 0.0;
            }
            shift += ch.dx.unwrap_or(0.0);
            pen = ch.y.unwrap_or(pen) + ch.dy.unwrap_or(0.0);
            spot.x = parts[spot.part].css + shift * zoom;
            spot.y = pen;
        }
        let mut stretch = 1.0;
        if let Some(length) = length.filter(|_| !glyphs.is_empty()) {
            let (min, max) = reach(&spots, 0, &parts);
            if stretches {
                if max > min {
                    stretch = length / (max - min);
                    let chunks = chars.iter().filter(|ch| ch.chunk);
                    if chunks.count() > 1 || !paths.is_empty() {
                        self.missing.insert("lengthAdjust");
                    }
                    for spot in &mut spots {
                        let x = min + (spot.x - min) * stretch;
                        spot.stretched = x - spot.x;
                        spot.x = x;
                    }
                    for part in &mut parts {
                        part.width *= stretch;
                    }
                }
            } else if parts.len() > 1 {
                let gap = (length - (max - min)) / (parts.len() - 1) as f32;
                let mut shift = 0.0;
                for &n in &order {
                    let next = parts.get(n + 1).map_or(chars.len(), |next| next.at);
                    for (k, spot) in spots[parts[n].at..next].iter_mut().enumerate() {
                        spot.x += shift;
                        spot.stretched = shift;
                        if k == 0 {
                            shift += gap;
                        }
                    }
                }
            }
        }
        let (mut shift, mut carried) = (0.0, false);
        for (at, (spot, ch)) in spots.iter_mut().zip(&chars).enumerate() {
            let part = &parts[spot.part];
            if let Some(x) = ch.x {
                shift = x * zoom - part.css - spot.stretched;
            }
            spot.x += shift;
            let chunk = spot.chunk || carried;
            spot.chunk = chunk && part.at == at;
            carried = chunk && !spot.chunk;
        }
        let mut from = 0;
        while from < chars.len() {
            let path = chars[from].path;
            let own = chars[from + 1..].iter().zip(&spots[from + 1..]);
            let own =
                own.take_while(|(ch, spot)| !spot.chunk && (path.is_none() || ch.path == path));
            let to = from + 1 + own.count();
            let own = &mut spots[from..to];
            let (min, max) = reach(own, from, &parts);
            let st = &styles[chars[from].style];
            let origin = match (st.anchor, st.rtl) {
                (Anchor::Start, false) | (Anchor::End, true) => min,
                (Anchor::Start, true) | (Anchor::End, false) => max,
                (Anchor::Middle, _) => (min + max) / 2.0,
            };
            let shift = own[0].x - origin;
            for spot in own {
                spot.x += shift;
            }
            from = to;
        }
        for part in &mut parts {
            let (spot, rise) = (&spots[part.at], rises[chars[part.at].style]);
            (part.x, part.y) = (spot.x, spot.y + rise.letters);
            part.line = spot.y + rise.line;
        }
        self.follow(&mut parts, &spots, &chars, (&paths, &styles, &rises), zoom)?;
        let mut pieces = Vec::with_capacity(parts.len());
        for part in order.iter().map(|&n| &parts[n]) {
            let span = chars[part.at].style;
            let (mut x, mut y) = (part.x, part.y);
            if part.turn.is_none() {
                x += (on_grid(x, f32::trunc) - x) * stretch;
                let top = y * zoom - rises[span].ascent;
                y += (on_grid(top, f32::trunc) - top) / zoom;
            }
            for g in &mut glyphs[part.glyphs.clone()] {
                g.x = (x + g.x * stretch) / zoom;
                g.y += y;
                g.adv *= stretch / zoom;
                g.turn = part.turn;
                g.hidden = part.hidden;
            }
            if !part.glyphs.is_empty() {
                pieces.push(Piece {
                    span,
                    glyphs: part.glyphs.clone(),
                });
            }
        }
        Ok(Laid {
            glyphs,
            styles,
            spans,
            pieces,
            stretch,
            zoom,
            heights: rises.iter().map(|r| (r.ascent, r.descent)).collect(),
            frame: OnceCell::new(),
        })
    }

    fn track(&mut self, id: NodeId, size: f32) -> Result<Option<(Track, f32)>, ImageError> {
        let target = self.href(id);
        let Some(target) = target.filter(|&t| self.svg.tree.name(t) == Some("path")) else {
            return Ok(None);
        };
        self.charge(target)?;
        let path = self.attr(target, "d").and_then(path::parse);
        let on_line = self.svg.declared(target, "offset-path").is_some();
        let moves = on_line || self.svg.value(target, "transform").is_some();
        let own = if moves {
            let style = self.style_above(target)?;
            self.own_transform(target, &style)?.0.into()
        } else {
            Transform::identity()
        };
        let Some(path) = path else {
            return Ok(None);
        };
        let track = Track::new(&path.transform(own), 1.0, self.budget)?;
        let own = self.path_length(target);
        let start = self.attr(id, "startOffset");
        let start = start.and_then(|v| style::length(v, size, own.unwrap_or(track.length)));
        let scale = match own {
            Some(own) if track.length > 0.0 => (track.length / own).min(f32::MAX),
            _ => 1.0,
        };
        Ok(Some((track, start.unwrap_or(0.0) * scale)))
    }

    fn follow(
        &mut self,
        parts: &mut [Part],
        spots: &[Spot],
        chars: &[Ch],
        (paths, styles, rises): (&[(NodeId, usize)], &[Style], &[Rise]),
        zoom: f32,
    ) -> Done {
        if paths.is_empty() {
            return Ok(());
        }
        let last = parts.last();
        let last = last.map_or((0.0, 0.0), |part| (part.x + part.width, part.line));
        let (mut inside, mut track, mut moved) = (None, None, None);
        for part in parts {
            let ch = &chars[part.at];
            if let Some(path) = ch.path {
                if inside != ch.path {
                    let (id, style) = paths[path];
                    drop(track.take());
                    track = self.track(id, styles[style].size)?;
                }
                let half = part.width / 2.0;
                let place = track.as_ref().map(|(track, start): &(Track, f32)| {
                    let middle = (part.x + half) / zoom + start;
                    track.at(middle)
                });
                part.hidden = place.flatten().is_none();
                if let Some(place) = place {
                    let (point, angle) = place.unwrap_or_default();
                    if angle == 0.0 {
                        part.x = point.x * zoom - half;
                        part.y += point.y;
                    } else {
                        let turn = Transform::from_translate(point.x, point.y);
                        part.turn = Some(turn.pre_concat(Transform::from_rotate(angle)));
                        let ascent = rises[ch.style].ascent;
                        let (left, top) = (point.x * zoom, point.y * zoom - ascent);
                        part.x = on_grid(left, f32::trunc) - left - half;
                        part.y += (on_grid(top, f32::trunc) - top) / zoom;
                    }
                }
            } else {
                if inside.is_some() {
                    let end = track.as_ref().map(|(track, _)| track.end());
                    let (end, y) = end.map_or(last, |end| (end.x * zoom, end.y));
                    moved = Some((end - part.x, y - part.line));
                }
                moved = moved.filter(|_| !spots[part.at].chunk);
                if let Some((x, y)) = moved {
                    part.x += x;
                    part.y += y;
                }
            }
            inside = ch.path;
        }
        Ok(())
    }

    fn letter(
        &mut self,
        laid: &Laid,
        g: &Placed,
        ctm: Transform,
        stroke: Option<&Style>,
        canvas: &Canvas,
    ) -> Result<Option<Letter>, ImageError> {
        let (face, style) = (self.face(g.face), &laid.styles[g.style]);
        let bold = if face.is_embedded() {
            if style.italic {
                self.missing.insert("@font-face");
            }
            style.weight >= 600
        } else {
            Synthetic::of(g.face).is_bold()
        };
        let (mut at, size) = laid.place(g, ctm);
        let across = at.sx.hypot(at.ky);
        let down = (at.sx / across * at.sy - at.ky / across * at.kx).abs();
        let masked = across.max(at.kx.hypot(at.sy)) * size <= LARGEST_MASK;
        let drawn = if masked { size * down } else { CANONICAL };
        if !(size > 0.0 && drawn > 0.0) {
            return Ok(None);
        }
        let pen = Pen {
            size,
            drawn,
            bold,
            stroke,
            zoom: laid.zoom,
        };
        if !masked {
            let Some(path) = self.outline(g, &pen, at)? else {
                return Ok(None);
            };
            let cover = canvas.stencil(&path, FillRule::Winding, None, self.budget)?;
            return Ok(cover.map(|cover| Letter::new(cover, false)));
        }
        let near = |v: f32| v.abs() <= FARTHEST;
        if !near(at.tx) || !near(at.ty) {
            return Ok(None);
        }
        let snap = |v: f32, whole: bool| match whole {
            true => (v + 0.5).floor(),
            false => glyph::quantize(v),
        };
        let (x, y) = (snap(at.tx, at.sx == 0.0), snap(at.ty, at.ky == 0.0));
        let (left, top) = (x.floor(), y.floor());
        (at.tx, at.ty) = (x - left, y - top);
        let key = stroke.is_none_or(|s| s.dash.is_empty()).then(|| MaskKey {
            outline: Key::new(face, g.glyph, size),
            place: [at.sx, at.ky, at.kx, at.sy, at.tx, at.ty, laid.zoom].map(f32::to_bits),
            bold,
            stroke: stroke.map(|s| {
                let width = s.stroke_width.of(self.diagonal());
                let [width, miter] = [width, s.miter].map(f32::to_bits);
                [width, miter, s.cap as u32, s.join as u32]
            }),
        });
        let known = key.as_ref().and_then(|key| self.masks.known.get(key));
        let mask = if let Some(mask) = known {
            mask.clone()
        } else {
            let path = self.outline(g, &pen, at)?;
            if let Some(path) = path.as_ref().filter(|p| !Canvas::holds(p, LARGEST_KEPT)) {
                let path = Path::clone(path).transform(Transform::from_translate(left, top));
                let Some(path) = path else { return Ok(None) };
                let cover = canvas.stencil(&path.into(), FillRule::Winding, None, self.budget)?;
                return Ok(cover.map(|cover| Letter::new(cover, true)));
            }
            let mask = match path {
                Some(path) => Canvas::mask(path, self.budget)?.map(Rc::new),
                None => None,
            };
            if let Some(key) = key {
                self.keep(key, mask.clone());
            }
            mask
        };
        let Some(alpha) = mask else { return Ok(None) };
        let region = alpha.0.moved(left as i64, top as i64);
        self.budget.spend(canvas.whole().shared(&region).area())?;
        Ok(Some(Letter {
            region,
            alpha,
            masked,
        }))
    }

    fn keep(&mut self, key: MaskKey, mask: Option<Rc<Cover>>) {
        let bytes = MASK_BYTES + mask.as_ref().map_or(0, |mask| mask.1.len() as u64);
        if self.masks.bytes + bytes > MASKS_KEPT {
            self.budget.release(self.masks.bytes);
            self.masks = Masks::default();
        }
        if self.budget.hold(bytes).is_ok() {
            self.masks.bytes += bytes;
            self.masks.known.insert(key, mask);
        }
    }

    fn outline(
        &mut self,
        g: &Placed,
        pen: &Pen,
        at: Transform,
    ) -> Result<Option<Figure>, ImageError> {
        let &Pen { size, drawn, .. } = pen;
        let face = self.face(g.face);
        let Some(path) = self.drawn(face, g.glyph, drawn)? else {
            return Ok(None);
        };
        self.budget.spend(path.len() as u64 * POINT_WORK)?;
        let slant = if face.is_embedded() {
            0.0
        } else {
            Synthetic::of(g.face).slant()
        };
        let lean = Transform::from_skew(-slant, 0.0);
        if !pen.bold && pen.stroke.is_none() {
            let [sx, ky, kx, sy] = [at.sx, at.ky, at.kx, at.sy].map(|v| v * size / drawn);
            let device = Transform::from_row(sx, ky, kx, sy, at.tx, at.ty);
            let path = Path::clone(&path).transform(device.pre_concat(lean));
            return Ok(path.map(Figure::from));
        }
        let user = Transform::from_scale(size / drawn, size / drawn).pre_concat(lean);
        let Some(path) = Path::clone(&path).transform(user) else {
            return Ok(None);
        };
        let extra = if pen.bold {
            fake_bold(size * pen.zoom) / pen.zoom
        } else {
            0.0
        };
        let path = if let Some(stroke) = pen.stroke {
            let width = stroke.stroke_width.of(self.diagonal()) + extra;
            let stroke = Style {
                stroke_width: Length::new(width.into(), false),
                ..stroke.clone()
            };
            let outline = self.stroke(&Outline::from(&path), &stroke, pen.zoom)?;
            return Ok(outline.and_then(|outline| outline.path(at)));
        } else {
            self.budget.spend(OUTLINE_WORK)?;
            let stroke = Stroke {
                width: extra,
                ..Stroke::default()
            };
            let line = Outline::from(&path);
            let outline = pen::stroke(&line, &stroke, pen.zoom, self.budget)?;
            let outline = outline.and_then(|outline| outline.path(Transform::identity()));
            outline.and_then(|outline| glyph::with_outline(&path, &outline))
        };
        Ok(path.and_then(|p| p.transform(at)).map(Figure::from))
    }

    pub(super) fn frame(&mut self, laid: &Laid) -> Result<Option<Rect>, ImageError> {
        if let Some(known) = laid.frame.get() {
            return Ok(*known);
        }
        let mut all: Option<Rect> = None;
        for g in &laid.glyphs {
            let (ascent, descent) = laid.heights[g.style];
            let mut sides = [0.0, -ascent, g.adv.max(0.0) * laid.zoom, descent];
            if let Some(ink) = self.ink(laid, g)? {
                let [left, top, right, bottom] = ink;
                sides = [
                    sides[0].min(left * laid.stretch),
                    sides[1].min(top),
                    sides[2].max(right * laid.stretch),
                    sides[3].max(bottom),
                ];
            }
            let [left, top, right, bottom] = sides.map(|v| v / laid.zoom);
            let r = Rect::from_ltrb(g.x + left, g.y + top, g.x + right, g.y + bottom);
            let r = match g.turn {
                Some(turn) => r.and_then(|r| r.transform(turn)),
                None => r,
            };
            all = match (all, r) {
                (Some(a), Some(r)) => Rect::from_ltrb(
                    a.left().min(r.left()),
                    a.top().min(r.top()),
                    a.right().max(r.right()),
                    a.bottom().max(r.bottom()),
                ),
                (a, r) => a.or(r),
            };
        }
        Ok(*laid.frame.get_or_init(|| all))
    }

    fn ink(&mut self, laid: &Laid, g: &Placed) -> Result<Option<[f32; 4]>, ImageError> {
        let face = self.face(g.face);
        if face.is_emoji() {
            return Ok(Some([0.0, 0.0, (g.adv * laid.zoom).ceil(), 0.0]));
        }
        let style = &laid.styles[g.style];
        let size = effective_size(style.size * laid.zoom);
        let own = (!face.is_embedded()).then(|| Synthetic::of(g.face));
        let bold = own.map_or(style.weight >= 600, |own| own.is_bold());
        let slant = own.map_or(0.0, |own| own.slant());
        let extra = if bold { fake_bold(size) / 2.0 } else { 0.0 };
        let sides = match self.inks.get(&(g.face, g.glyph)) {
            Some(known) => *known,
            None => {
                let path = self.drawn(face, g.glyph, CANONICAL)?;
                let sides = path.map(|path| sides(&path, slant));
                *self.inks.entry((g.face, g.glyph)).or_insert(sides)
            }
        };
        let Some(sides) = sides else {
            return Ok(None);
        };
        let [left, top, right, bottom] = sides.map(|v| v * size / CANONICAL);
        let wider = [left - extra, top - extra, right + extra, bottom + extra];
        let [left, top, right, bottom] = wider.map(|v| (v * 64.0).round() / 64.0);
        Ok(Some([
            left.floor(),
            top.floor(),
            right.ceil(),
            bottom.ceil(),
        ]))
    }

    fn drawn(
        &mut self,
        face: &Face,
        glyph: u32,
        size: f32,
    ) -> Result<Option<Rc<Path>>, ImageError> {
        let key = Key::new(face, glyph, size);
        if let Some(known) = self.outlines.get(&key) {
            return Ok(known.clone());
        }
        if face.is_embedded() {
            self.budget.spend(GLYPH_WORK)?;
        }
        let path = glyph::drawn_or_box(face, glyph, size).map(Rc::new);
        if let Some(path) = &path {
            self.budget.spend(path.len() as u64 * POINT_WORK)?;
            self.budget
                .hold((path.len() + std::mem::size_of_val(path.points())) as u64)?;
        }
        self.outlines.insert(key, path.clone());
        Ok(path)
    }

    pub(super) fn covers(
        &mut self,
        id: NodeId,
        style: &Style,
        ctm: Transform,
        canvas: &Canvas,
    ) -> Result<Vec<Cover>, ImageError> {
        let laid = self.layout(id, style, self.zoom(style))?;
        let (pictures, letters) = self.split(laid.shown());
        let mut covers = Vec::new();
        for g in letters {
            let letter = self.letter(&laid, g, ctm, None, canvas)?;
            let cover = letter.and_then(|l| Some((canvas.crop(&l.region, &l.alpha.1)?, l.masked)));
            if let Some((mut cover, masked)) = cover {
                let lut = glyph::gamma_table(Rgba::BLACK);
                for c in cover.1.iter_mut().filter(|_| masked) {
                    *c = lut[usize::from(*c)];
                }
                self.budget.hold(cover.1.len() as u64)?;
                covers.push(cover);
            }
        }
        for g in pictures {
            let sprite = self.picture(&laid, g, ctm)?;
            if let Some(cover) = sprite.and_then(|s| canvas.cover(&s)) {
                self.budget.hold(cover.1.len() as u64)?;
                covers.push(cover);
            }
        }
        Ok(covers)
    }

    fn split<'g>(
        &self,
        glyphs: impl Iterator<Item = &'g Placed>,
    ) -> (Vec<&'g Placed>, Vec<&'g Placed>) {
        glyphs.partition(|g| self.face(g.face).is_emoji())
    }

    pub(super) fn text(
        &mut self,
        id: NodeId,
        style: &Style,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let laid = self.layout(id, style, self.zoom(style))?;
        self.glyphs(&laid, space, canvas, clip)
    }

    fn tint(&self, paint: &Paint, current: Rgba) -> Rgba {
        let (key, plain) = paint.parts();
        let id = key.and_then(|key| self.svg.ids.get(key)).copied();
        let stops = match id.and_then(|id| Some((id, self.svg.tree.name(id)?))) {
            Some((id, "linearGradient" | "radialGradient")) => self.stops(id, current),
            Some((_, "pattern")) => Vec::new(),
            _ => return plain.color(current).unwrap_or(Rgba::TRANSPARENT),
        };
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
            return GRAY;
        };
        let before = Some(first).filter(|(offset, _)| *offset > 0.0);
        let after = Some(last).filter(|(offset, _)| *offset < 1.0);
        let colors = stops.iter().chain(before).chain(after);
        let (sum, count) = colors.fold(([0; 3], 0), |([r, g, b], n), (_, color)| {
            let c = Rgba::from(*color);
            let sum = [r + u32::from(c.r), g + u32::from(c.g), b + u32::from(c.b)];
            (sum, n + 1)
        });
        let [r, g, b] = sum.map(|v| ((v + count / 2) / count) as u8);
        Rgba::rgb(r, g, b)
    }

    fn picture(
        &mut self,
        laid: &Laid,
        g: &Placed,
        ctm: Transform,
    ) -> Result<Option<Sprite>, ImageError> {
        let style = &laid.styles[g.style];
        let lean = if style.italic { -0.25 } else { 0.0 };
        let (at, size) = laid.place(g, ctm);
        let at = at.pre_scale(size, size);
        let to = at.pre_concat(Transform::from_skew(lean, 0.0));
        let Transform { sx, ky, kx, sy, .. } = at;
        let (across, down) = (sx.abs() + kx.abs(), ky.abs() + sy.abs());
        if across.max(down) > emoji::LARGEST {
            self.missing.insert("emoji");
            return Ok(None);
        }
        let pixels = (2.0 * across * down) as u64;
        self.budget.spend(EMOJI_WORK + EMOJI_PIXEL_WORK * pixels)?;
        self.budget.check_bytes(4 * pixels)?;
        Ok(emoji::placed(self.face(g.face), g.glyph, to))
    }

    pub(super) fn glyphs(
        &mut self,
        laid: &Laid,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let letters = Letters {
            laid,
            pieces: &laid.pieces,
            span: 0,
        };
        self.letters(letters, space, canvas, clip)
    }

    pub(super) fn letters(
        &mut self,
        letters: Letters,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let Letters { laid, pieces, span } = letters;
        let ctm = space.rounded();
        let mut coats = None;
        let mut rest = pieces;
        while let Some(first) = rest.first() {
            if first.span == span {
                let own = match &coats {
                    Some(own) => own,
                    None => coats.insert(self.coats(laid, span, ctm)?),
                };
                for coat in own {
                    let glyphs = &laid.glyphs[first.glyphs.clone()];
                    self.paint_letters(laid, glyphs, coat, ctm, canvas, clip)?;
                }
                rest = &rest[1..];
                continue;
            }
            let mut next = first.span;
            while laid.spans[next].parent != span {
                next = laid.spans[next].parent;
            }
            let inside = next..laid.spans[next].end;
            let count = rest.iter().take_while(|p| inside.contains(&p.span)).count();
            let (pieces, after) = rest.split_at(count);
            rest = after;
            let part = Item {
                id: laid.spans[next].id,
                tag: "tspan",
                style: &laid.styles[next],
                letters: Some(Letters {
                    laid,
                    pieces,
                    span: next,
                }),
            };
            self.enter()?;
            self.effects(part, space, canvas, clip, None)?;
            self.level -= 1;
        }
        let sources = coats.into_iter().flatten().filter_map(|coat| coat.source);
        for (_, bytes) in sources {
            self.budget.release(bytes);
        }
        Ok(())
    }

    fn coats<'l>(
        &mut self,
        laid: &'l Laid,
        span: usize,
        ctm: Transform,
    ) -> Result<Vec<Coat<'l>>, ImageError> {
        let st = &laid.styles[span];
        let fill = (&st.fill, st.fill_opacity, None);
        let stroke = (&st.stroke, st.stroke_opacity, Some(st));
        let order = if st.stroke_first {
            [stroke, fill]
        } else {
            [fill, stroke]
        };
        let mut coats = Vec::new();
        for (paint, opacity, stroke) in order {
            let empty = stroke.is_some_and(|st| st.stroke_width.of(self.diagonal()) <= 0.0);
            if !st.visible || empty || *paint == Paint::None {
                continue;
            }
            self.charge_paint(paint)?;
            let bbox = match paint {
                Paint::Server(..) => self.frame(laid)?,
                _ => Rect::from_xywh(0.0, 0.0, 1.0, 1.0),
            };
            let Some(bbox) = bbox else {
                continue;
            };
            let tint = self.tint(paint, st.color);
            coats.push(Coat {
                alpha: u32::from(premul(tint, opacity)[3]),
                lut: glyph::gamma_table(tint),
                source: self.painted(paint, opacity, bbox, ctm, st.color)?,
                stroke,
            });
        }
        Ok(coats)
    }

    fn paint_letters(
        &mut self,
        laid: &Laid,
        glyphs: &[Placed],
        coat: &Coat,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        for g in glyphs.iter().filter(|g| !g.hidden) {
            if self.face(g.face).is_emoji() {
                if coat.alpha > 0 {
                    if let Some(sprite) = self.picture(laid, g, ctm)? {
                        canvas.stamp(&sprite, coat.alpha, clip);
                    }
                }
                continue;
            }
            let Some((source, _)) = &coat.source else {
                continue;
            };
            if let Some(letter) = self.letter(laid, g, ctm, coat.stroke, canvas)? {
                let shape = |c: u32| {
                    if letter.masked {
                        u32::from(coat.lut[c as usize])
                    } else {
                        c
                    }
                };
                canvas.blend(
                    &letter.region,
                    &letter.alpha.1,
                    shape,
                    clip,
                    source.as_ref(),
                );
            }
        }
        Ok(())
    }
}

fn extent(glyphs: &[Placed]) -> (f32, f32) {
    ends(glyphs.iter().map(|g| (g.x, g.adv)))
}

fn reach(spots: &[Spot], from: usize, parts: &[Part]) -> (f32, f32) {
    ends(spots.iter().zip(from..).map(|(spot, at)| {
        let part = &parts[spot.part];
        (spot.x, if part.at == at { part.width } else { 0.0 })
    }))
}

fn ends(boxes: impl Iterator<Item = (f32, f32)>) -> (f32, f32) {
    boxes.fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(lo, hi), (x, width)| (lo.min(x), hi.max(x + width)),
    )
}

#[cfg(test)]
mod tests {
    use super::super::moment::MOMENT;
    use super::super::Svg;
    use super::*;
    use crate::fonts::Fonts;
    use crate::limits::Limits;
    use crate::paint::svg::canvas::Budget;
    use std::collections::BTreeSet;

    const LINE: &str = "d='M10 40H190'";

    fn laid(path: &str, attrs: &str, body: &str) -> Laid {
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg'><path id='p' {path}/><text id='t' {attrs}>{body}</text></svg>");
        let limits = Limits::default();
        let mut work = u64::MAX;
        let svg = Svg::parse(svg.as_bytes(), &limits, &mut work, MOMENT, &Rc::default()).unwrap();
        let (fonts, mut missing) = (Fonts::new(), BTreeSet::new());
        let mut budget = Budget {
            work,
            bytes: u64::MAX,
            nodes: 9,
            looks: (0, 0),
            joins: 0,
        };
        let mut renderer = Renderer::new(&svg, &fonts, &limits, &mut budget, &mut missing, 0);
        renderer.viewport = (200.0, 100.0);
        let id = svg.ids["t"];
        let style = renderer.style_above(id).unwrap();
        let laid = renderer.layout(id, &style, 1.0).unwrap();
        assert!(missing.is_empty(), "{body}: {missing:?}");
        laid
    }

    #[test]
    fn a_letter_on_a_path_is_where_chromium_has_it() {
        for (path, attrs, body, letter, want) in [
            (
                LINE,
                "",
                "<textPath href='#p'>WAVE</textPath>",
                1,
                [24.25, 40.0, 0.0],
            ),
            (
                "d='M10 20L90 80'",
                "",
                "<textPath href='#p'>WAVE</textPath>",
                2,
                [29.07, 34.31, 36.87],
            ),
            (
                "d='M10 60Q100 0 190 60'",
                "",
                "<textPath href='#p'>one two</textPath>",
                5,
                [43.96, 41.5, -20.38],
            ),
            (
                "d='M10 60C30 0 90 0 100 60S170 120 190 60'",
                "",
                "<textPath href='#p'>one two three four</textPath>",
                13,
                [88.13, 30.34, 54.96],
            ),
            (
                "d='M50 60a40 40 0 1 1 80 0a40 40 0 1 1 -80 0'",
                "",
                "<textPath href='#p'>one two three four</textPath>",
                17,
                [129.17, 68.77, 107.35],
            ),
            (
                "d='M40 20h20v30h-20z'",
                "",
                "<textPath href='#p'>one two</textPath>",
                6,
                [58.86, 50.0, 180.0],
            ),
            (
                "d='M10 20H40M80 90H190'",
                "",
                "<textPath href='#p'>one two</textPath>",
                4,
                [82.78, 90.0, 0.0],
            ),
            (
                "d='M150 40H20'",
                "",
                "<textPath href='#p'>one</textPath>",
                1,
                [140.31, 40.0, 180.0],
            ),
            (
                "d='M10 20L90 80' transform='rotate(20)'",
                "",
                "<textPath href='#p'>one</textPath>",
                1,
                [7.85, 30.33, 56.87],
            ),
            (
                LINE,
                "",
                "<textPath href='#p' startOffset='30'>one</textPath>",
                0,
                [40.0, 40.0, 0.0],
            ),
            (
                LINE,
                "",
                "<textPath href='#p' startOffset='50%'>one</textPath>",
                0,
                [100.0, 40.0, 0.0],
            ),
            (
                "d='M10 40H190' pathLength='10'",
                "",
                "<textPath href='#p' startOffset='5'>one</textPath>",
                0,
                [100.0, 40.0, 0.0],
            ),
            (
                "d='M10 40H190' pathLength='10'",
                "",
                "<textPath href='#p' startOffset='25%'>one</textPath>",
                0,
                [55.0, 40.0, 0.0],
            ),
            (
                LINE,
                "",
                "<textPath href='#p' startOffset='50%' text-anchor='middle'>one</textPath>",
                0,
                [85.7, 40.0, 0.0],
            ),
            (
                LINE,
                "",
                "one <textPath href='#p'>two</textPath>",
                4,
                [10.0, 40.0, 0.0],
            ),
            (
                LINE,
                "",
                "one <textPath href='#p'>two</textPath> three",
                8,
                [194.16, 40.0, 0.0],
            ),
            (
                LINE,
                "",
                "<textPath href='#p'>two<tspan dy='-9'>x</tspan></textPath>",
                3,
                [37.73, 31.0, 0.0],
            ),
            (
                "d='M10 20L90 80'",
                "",
                "<textPath href='#p'>two<tspan dy='-9'>x</tspan></textPath>",
                3,
                [37.59, 29.44, 36.87],
            ),
            (
                LINE,
                "",
                "<textPath href='#p'>two<tspan x='70' y='9'>x</tspan></textPath> on",
                5,
                [194.16, 40.0, 0.0],
            ),
            (
                LINE,
                "",
                "<textPath href='#p' x='30' dx='30'>two</textPath>",
                0,
                [10.0, 40.0, 0.0],
            ),
            (
                "d='M10 20L90 80'",
                "",
                "<textPath href='#p'>one</textPath> <tspan dy='6'>two</tspan>",
                4,
                [94.17, 86.0, 0.0],
            ),
            (
                LINE,
                "",
                "<textPath href='#p'>one</textPath> <tspan x='6' y='90'>two</tspan>",
                4,
                [6.0, 90.0, 0.0],
            ),
            (
                LINE,
                "",
                "one<textPath href='#q'>two</textPath> three",
                7,
                [76.38, 0.0, 0.0],
            ),
            (
                LINE,
                "",
                "<a><textPath href='#p'>one</textPath></a>",
                1,
                [19.69, 40.0, 0.0],
            ),
            (
                LINE,
                "",
                "<tspan><textPath href='#p'>one</textPath></tspan>two",
                1,
                [5.77, 0.0, 0.0],
            ),
            (
                LINE,
                "",
                "<tspan><a><textPath href='#p'>one</textPath></a></tspan>two",
                1,
                [5.77, 0.0, 0.0],
            ),
            (
                LINE,
                "x='50%' text-anchor='middle'",
                "<textPath href='#p'>one</textPath>",
                0,
                [95.7, 40.0, 0.0],
            ),
            (
                LINE,
                "x='70 9' y='30'",
                "<textPath href='#p'>one</textPath>",
                1,
                [19.0, 40.0, 0.0],
            ),
            (
                LINE,
                "x='70 9 80'",
                "<textPath href='#p'><tspan>one</tspan></textPath>",
                1,
                [80.0, 40.0, 0.0],
            ),
            (
                LINE,
                "textLength='150'",
                "<textPath href='#p'>one</textPath>",
                2,
                [150.97, 40.0, 0.0],
            ),
            (
                LINE,
                "textLength='150'",
                "one <textPath href='#p'>two</textPath>",
                6,
                [58.08, 40.0, 0.0],
            ),
            (
                LINE,
                "text-anchor='end' y='20'",
                "one<textPath href='#q'>two</textPath> three",
                7,
                [32.2, 0.0, 0.0],
            ),
            (LINE, "", "one <a x='60'>two</a>", 4, [32.77, 0.0, 0.0]),
            (
                LINE,
                "x='90' text-anchor='middle'",
                "<textPath href='#p'>o<tspan y='9 9'>ne</tspan></textPath>",
                1,
                [95.38, 40.0, 0.0],
            ),
            (
                LINE,
                "x='90' y='9 9' text-anchor='middle'",
                "<textPath href='#p'>one</textPath>",
                1,
                [100.23, 40.0, 0.0],
            ),
            (
                LINE,
                "textLength='150' dx='20' x='0 40'",
                "<textPath href='#p'>one</textPath>",
                2,
                [124.89, 40.0, 0.0],
            ),
            (
                "d='M10 90a90 80 0 0 1 180 0'",
                "",
                "<textPath href='#p'>one two three</textPath>",
                10,
                [49.63, 23.64, -28.99],
            ),
        ] {
            let laid = laid(path, attrs, body);
            let g = &laid.glyphs[letter];
            let turn = g.turn.unwrap_or_default();
            let mut start = tiny_skia::Point::from_xy(g.x, g.y);
            turn.map_point(&mut start);
            let angle = turn.ky.atan2(turn.sx).to_degrees();
            for (own, want) in [start.x, start.y, angle].into_iter().zip::<[f32; 3]>(want) {
                assert!(
                    (own - want).abs() % 360.0 < 0.06,
                    "{path} {attrs} {body}: {own} {want}"
                );
            }
        }
    }

    #[test]
    fn only_a_letter_with_its_middle_on_the_path_is_drawn() {
        for (path, attrs, body, want) in [
            (
                "d='M10 40h40'",
                "",
                "<textPath href='#p'>one two</textPath>",
                5,
            ),
            (
                "d='M10 40h40'",
                "x='-20'",
                "<textPath href='#p'>one two</textPath>",
                5,
            ),
            (
                "d='M10 40h0'",
                "",
                "<textPath href='#p'>one two</textPath>",
                0,
            ),
            (LINE, "", "<textPath href='#q'>one</textPath> two", 4),
            (LINE, "", "<textPath href='#t'>one</textPath> two", 4),
        ] {
            assert_eq!(
                laid(path, attrs, body).shown().count(),
                want,
                "{path} {body}"
            );
        }
    }
}
