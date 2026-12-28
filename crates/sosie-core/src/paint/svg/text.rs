use super::canvas::{scan_cost, Canvas, Clip, Cover, Region, Solid};
use super::draw::{premul, Done, Renderer};
use super::path;
use super::style::{self, Anchor, Baseline, Paint, Style};
use super::track::Track;
use crate::fonts::{
    effective_size, fake_bold, Around, Face, FaceId, FamilyList, ScriptFace, Synthetic, EMBEDDED,
};
use crate::github::html::{Node, NodeId};
use crate::paint::emoji::{self, Sprite};
use crate::paint::{glyph, ImageError};
use crate::shape::{shape_with, Ligatures, ShapedGlyph};
use crate::text::Advances;
use crate::Rgba;
use crate::{linebreak, script};
use std::rc::Rc;
use tiny_skia::{Path, PathBuilder, Rect, Transform};

const NAME_WORK: u64 = 1 << 3;
const RUN_WORK: u64 = 1 << 16;
const CHAR_WORK: u64 = 1 << 12;
const RULE_WORK: u64 = 1 << 6;
const GLYPH_WORK: u64 = 1 << 18;
const PLACE_WORK: u64 = 1 << 8;
const POINT_WORK: u64 = 1 << 6;
const EMOJI_WORK: u64 = 1 << 14;
const EMOJI_PIXEL_WORK: u64 = 4;
const OUTLINE_WORK: u64 = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Key {
    face: FaceId,
    glyph: u32,
    size: u32,
    stretch: u32,
    shift: u32,
    bold: bool,
}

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

pub(super) struct Laid {
    glyphs: Vec<Placed>,
    styles: Vec<Style>,
    stretch: f32,
    zoom: f32,
    pub bbox: Option<Rect>,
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

    fn shown(&self) -> impl Iterator<Item = &Placed> {
        self.glyphs.iter().filter(|g| !g.hidden)
    }

    fn groups(&self) -> Vec<Vec<&Placed>> {
        let mut out = vec![Vec::new(); self.styles.len()];
        for g in self.shown() {
            out[g.style].push(g);
        }
        out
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
    paths: Vec<(NodeId, usize)>,
    chars: Vec<Ch>,
}

#[derive(Clone, Copy, Default)]
struct Rise {
    letters: f32,
    line: f32,
    ascent: f32,
}

#[derive(Default)]
struct Line {
    pen: f32,
    shift: f32,
    ends: Option<(f32, f32)>,
}

impl Line {
    fn add(&mut self, width: f32) {
        if width != 0.0 {
            let start = self.pen + self.shift;
            let (min, max) = self.ends.unwrap_or((start, start));
            self.ends = Some((min.min(start), max.max(start + width)));
            self.pen += width;
        }
    }

    fn width(&self) -> f32 {
        self.ends.map_or(0.0, |(min, max)| max - min)
    }
}

struct Chunk {
    from: usize,
    start: f32,
    gaps: usize,
    anchor: Anchor,
}

struct Part {
    from: usize,
    at: usize,
    y: f32,
    ascent: f32,
}

struct Ch {
    c: char,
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
    fn starts_part(&self, before: &Ch) -> bool {
        let own = [self.x, self.y, self.dx, self.dy];
        self.node != before.node || own.iter().any(Option::is_some)
    }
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

    fn gather(&self, id: NodeId, level: Level, text: &mut Gathered) {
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
                        if c == ' ' && text.chars.last().is_none_or(|l| l.c == ' ') {
                            continue;
                        }
                        text.chars.push(Ch {
                            c,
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
                    let style = text.styles[level.style].cascade(|p| svg.value(k, p));
                    text.styles.push(style);
                    let mut inner = Level {
                        style: text.styles.len() - 1,
                        inner: level.path.is_some() && (level.inner || name == "tspan"),
                        ..level
                    };
                    if name == "textPath" {
                        inner.path = Some(text.paths.len());
                        text.paths.push((k, inner.style));
                    }
                    self.gather(k, inner, text);
                }
                _ => {}
            }
        }
        if matches!(tag, "a" | "textPath") {
            return;
        }
        let size = text.styles[level.style].size;
        let list = |name: &str, axis: u8| -> Vec<f32> {
            let (w, h) = self.viewport;
            let base = if axis == 0 { w } else { h };
            self.attr(id, name)
                .map(|v| {
                    v.split(|c: char| c == ',' || c.is_ascii_whitespace())
                        .filter(|p| !p.is_empty())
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
        }
    }

    pub(super) fn layout(
        &mut self,
        id: NodeId,
        style: &Style,
        zoom: f32,
    ) -> Result<Laid, ImageError> {
        let mut text = Gathered {
            styles: vec![style.clone()],
            ..Gathered::default()
        };
        self.gather(id, Level::default(), &mut text);
        let Gathered {
            styles,
            paths,
            mut chars,
        } = text;
        while chars.last().is_some_and(|c| c.c == ' ') {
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
        let text: String = chars.iter().map(|ch| ch.c).collect();
        let scripts = script::resolve(&text);
        self.fonts.want(&text, &scripts);
        let mut selected = Vec::with_capacity(chars.len());
        let mut rises = vec![Rise::default(); styles.len()];
        let mut previous = None;
        let mut stack: Option<(usize, Rc<FamilyList>, FaceId, Vec<FaceId>)> = None;
        for bounds in linebreak::grapheme_boundaries(&text).windows(2) {
            let start = bounds[0];
            let cluster = &text[start..bounds[1]];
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
                self.fonts.select(
                    *primary,
                    families,
                    st.weight,
                    st.italic,
                    cluster,
                    Around {
                        script: ScriptFace::of(code).map(ScriptFace::family),
                        previous: previous.unwrap_or(*primary),
                    },
                )
            };
            previous = own.is_none().then_some(face).or(previous);
            for (offset, _) in cluster.char_indices() {
                selected.push((start + offset, face, code));
            }
        }
        let mut glyphs = Vec::new();
        let mut owner = Vec::new();
        let mut shaped: Vec<ShapedGlyph> = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let ch = &chars[i];
            let st = &styles[ch.style];
            let (start, face, code) = selected[i];
            let mut j = i + 1;
            while j < chars.len() {
                let n = &chars[j];
                let next = &styles[n.style];
                let same = next.size == st.size && next.spacing == st.spacing;
                let apart = n.chunk || (zoom != 1.0 && n.node != ch.node);
                if !same || apart || (selected[j].1, selected[j].2) != (face, code) {
                    break;
                }
                j += 1;
            }
            let end = selected.get(j).map_or(text.len(), |s| s.0);
            shaped.clear();
            if face >= EMBEDDED {
                let rules = u64::from(self.face(face).layout_rules) * RULE_WORK;
                let length = (j - i) as u64;
                self.budget
                    .spend(RUN_WORK + rules + length * (CHAR_WORK + rules))?;
            }
            shape_with(
                self.face(face),
                &text[start..end],
                st.size * zoom,
                Advances::FreeType,
                false,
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
            for (n, g) in shaped.iter().enumerate() {
                let next = shaped.get(n + 1).map(|next| next.cluster);
                let ends = next != Some(g.cluster);
                let k = selected[i..j]
                    .partition_point(|&(b, _, _)| b <= start + g.cluster as usize)
                    .saturating_sub(1);
                glyphs.push(Placed {
                    face,
                    glyph: g.id,
                    x: g.dx,
                    y: -g.dy / zoom,
                    adv: g.adv + if ends { st.spacing * zoom } else { 0.0 },
                    style: chars[i + k].style,
                    hidden: false,
                    turn: None,
                });
                owner.push(i + k);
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
        let mut chunks = Vec::new();
        let mut gaps = Vec::with_capacity(glyphs.len());
        let mut parts = Vec::new();
        let (mut from, mut width, mut pen_y, mut moved) = (0.0f32, 0.0f32, 0.0f32, 0);
        let (mut line, mut placed) = (Line::default(), 0);
        for n in 0..glyphs.len() {
            for at in moved..=owner[n] {
                let ch = &chars[at];
                let split = spread || ch.path.is_some();
                if at > 0 && !split && !ch.starts_part(&chars[at - 1]) {
                    continue;
                }
                let whole = on_grid(width, f32::ceil);
                if n > 0 {
                    glyphs[n - 1].adv += whole - width;
                }
                let dx = ch.dx.unwrap_or(0.0) * zoom;
                from = ch.x.map_or(from + whole, |x| x * zoom) + dx;
                line.add(whole);
                if ch.x.is_some() {
                    line.shift = 0.0;
                    placed = at;
                }
                line.shift += dx;
                pen_y = ch.y.unwrap_or(pen_y) + ch.dy.unwrap_or(0.0);
                let after = at > 0 && ch.path.is_none() && chars[at - 1].path.is_some();
                if ch.chunk || after {
                    chunks.push(Chunk {
                        from: n,
                        start: from,
                        gaps: at - placed,
                        anchor: styles[ch.style].anchor,
                    });
                }
                parts.push(Part {
                    from: n,
                    at,
                    y: pen_y + rises[ch.style].line,
                    ascent: rises[ch.style].ascent,
                });
                width = 0.0;
            }
            moved = moved.max(owner[n] + 1);
            gaps.push(owner[n].saturating_sub(placed));
            let g = &mut glyphs[n];
            g.x += from + width;
            g.y += pen_y + rises[g.style].letters;
            width += g.adv;
        }
        if let Some(last) = glyphs.last_mut() {
            let whole = on_grid(width, f32::ceil);
            last.adv += whole - width;
            line.add(whole);
        }
        let (mut stretch, mut gap) = (1.0, 0.0);
        if let Some(length) = length.filter(|_| !glyphs.is_empty()) {
            if stretches {
                let (min, max) = extent(&glyphs);
                if max > min {
                    stretch = length / (max - min);
                    if chunks.len() > 1 || !paths.is_empty() {
                        self.missing.insert("lengthAdjust");
                    }
                }
                for g in &mut glyphs {
                    g.x = min + (g.x - min) * stretch;
                    g.adv *= stretch;
                }
            } else if chars.len() > 1 {
                gap = (length - line.width()) / (chars.len() - 1) as f32;
                for (g, own) in glyphs.iter_mut().zip(gaps) {
                    g.x += own as f32 * gap;
                }
            }
        }
        for (n, chunk) in chunks.iter().enumerate() {
            let to = chunks.get(n + 1).map_or(glyphs.len(), |next| next.from);
            let part = &mut glyphs[chunk.from..to];
            if part.is_empty() {
                continue;
            }
            let (min, max) = extent(part);
            let k = match chunk.anchor {
                Anchor::Start => 0.0,
                Anchor::Middle => 0.5,
                Anchor::End => 1.0,
            };
            let start = chunk.start + chunk.gaps as f32 * gap;
            let origin = start - (max - min) * k;
            for g in part {
                g.x += origin - min;
            }
        }
        self.follow(&mut glyphs, &parts, &chars, (&paths, &styles), zoom)?;
        for (n, part) in parts.iter().enumerate() {
            let to = parts.get(n + 1).map_or(glyphs.len(), |next| next.from);
            let part = &mut glyphs[part.from..to];
            let first = part.first().filter(|g| g.turn.is_none());
            let cut = first.map_or(0.0, |g| on_grid(g.x, f32::trunc) - g.x);
            for g in part {
                g.x = (g.x + cut) / zoom;
                g.adv /= zoom;
            }
        }
        let bbox = glyphs.iter().fold(None, |acc: Option<Rect>, g| {
            let f = self.face(g.face);
            let size = styles[g.style].size;
            let (a, d) = (f.ascent * size / f.upem, f.descent * size / f.upem);
            let r = Rect::from_ltrb(g.x, g.y - a, g.x + g.adv.max(0.0), g.y + d);
            let r = match g.turn {
                Some(turn) => r.and_then(|r| r.transform(turn)),
                None => r,
            };
            match (acc, r) {
                (Some(a), Some(r)) => Rect::from_ltrb(
                    a.left().min(r.left()),
                    a.top().min(r.top()),
                    a.right().max(r.right()),
                    a.bottom().max(r.bottom()),
                ),
                (a, r) => a.or(r),
            }
        });
        Ok(Laid {
            glyphs,
            styles,
            stretch,
            zoom,
            bbox,
        })
    }

    fn track(&mut self, id: NodeId, size: f32) -> Result<Option<(Track, f32)>, ImageError> {
        let target = self.href(id);
        let Some(target) = target.filter(|&t| self.svg.tree.name(t) == Some("path")) else {
            return Ok(None);
        };
        self.charge(target)?;
        let path = self.attr(target, "d").and_then(path::conics);
        let moves = self.svg.value(target, "transform").is_some();
        let own = if moves {
            let style = self.style_above(target)?;
            self.own_transform(target, &style)?.0
        } else {
            Transform::identity()
        };
        let path = path.and_then(|(path, weights)| Some((path.transform(own)?, weights)));
        let Some((path, weights)) = path else {
            return Ok(None);
        };
        let track = Track::new(&path, &weights, self.budget)?;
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
        glyphs: &mut [Placed],
        parts: &[Part],
        chars: &[Ch],
        (paths, styles): (&[(NodeId, usize)], &[Style]),
        zoom: f32,
    ) -> Done {
        if paths.is_empty() {
            return Ok(());
        }
        let wide = |part: &[Placed]| part.iter().map(|g| g.adv).sum::<f32>();
        let last = parts.iter().rfind(|part| part.from < glyphs.len());
        let last = last.map_or((0.0, 0.0), |part| {
            let own = &glyphs[part.from..];
            (own[0].x + wide(own), part.y)
        });
        let (mut inside, mut track, mut moved) = (None, None, None);
        for (n, part) in parts.iter().enumerate() {
            let to = parts.get(n + 1).map_or(glyphs.len(), |next| next.from);
            let own = &mut glyphs[part.from..to];
            let Some(x) = own.first().map(|g| g.x) else {
                continue;
            };
            let ch = &chars[part.at];
            if let Some(path) = ch.path {
                if inside != ch.path {
                    let (id, style) = paths[path];
                    drop(track.take());
                    track = self.track(id, styles[style].size)?;
                }
                let half = wide(own) / 2.0;
                let place = track.as_ref().map(|(track, start): &(Track, f32)| {
                    let middle = (x + half) / zoom + start;
                    track.at(middle)
                });
                for g in own {
                    g.hidden = place.flatten().is_none();
                    let Some(place) = place else {
                        continue;
                    };
                    let (point, angle) = place.unwrap_or_default();
                    if angle == 0.0 {
                        g.x += point.x * zoom - half - x;
                        g.y += point.y;
                    } else {
                        let turn = Transform::from_translate(point.x, point.y);
                        g.turn = Some(turn.pre_concat(Transform::from_rotate(angle)));
                        let (left, top) = (point.x * zoom, point.y * zoom - part.ascent);
                        g.x += on_grid(left, f32::trunc) - left - x - half;
                        g.y += (on_grid(top, f32::trunc) - top) / zoom;
                    }
                }
            } else {
                if inside.is_some() {
                    let end = track.as_ref().map(|(track, _)| track.end());
                    let (end, y) = end.map_or(last, |end| (end.x * zoom, end.y));
                    moved = Some((end - x, y - part.y));
                }
                moved = moved.filter(|_| !ch.chunk);
                if let Some((x, y)) = moved {
                    for g in own {
                        g.x += x;
                        g.y += y;
                    }
                }
            }
            inside = ch.path;
        }
        Ok(())
    }

    fn glyph_path(&mut self, laid: &Laid, glyphs: &[&Placed]) -> Result<Option<Path>, ImageError> {
        let mut pb = PathBuilder::new();
        let mut bytes = 0;
        for g in glyphs {
            let f = self.face(g.face);
            let style = &laid.styles[g.style];
            let size = effective_size(style.size);
            let path = if f.is_embedded() {
                if style.italic {
                    self.missing.insert("@font-face");
                }
                self.own_outline(f, g.glyph, (size, 1.0), style.weight >= 600)?
            } else {
                let synthetic = Synthetic::of(g.face);
                if synthetic.is_bold() {
                    self.budget.spend(OUTLINE_WORK)?;
                }
                glyph::outline_path(f, synthetic, g.glyph, size)
            };
            let moved = Transform::from_translate(g.x / laid.stretch, g.y);
            let moved = g.turn.map_or(moved, |turn| turn.pre_concat(moved));
            if let Some(p) = path.and_then(|p| p.transform(moved)) {
                bytes += p.len() + std::mem::size_of_val(p.points());
                self.budget.spend(p.len() as u64)?;
                self.budget.check_bytes(bytes as u64)?;
                pb.push_path(&p);
            }
        }
        Ok(pb.finish())
    }

    pub(super) fn outline(
        &mut self,
        id: NodeId,
        style: &Style,
        ctm: Transform,
        canvas: &Canvas,
    ) -> Result<(Option<Path>, Vec<Cover>), ImageError> {
        let laid = self.layout(id, style, self.zoom(style))?;
        let (pictures, letters) = self.split(laid.shown());
        let path = self.glyph_path(&laid, &letters)?;
        let wide = Transform::from_scale(laid.stretch, 1.0);
        let mut covers = Vec::new();
        for g in pictures {
            let sprite = self.picture(&laid, g, ctm)?;
            if let Some((region, alpha)) = sprite.and_then(|s| canvas.cover(&s)) {
                self.budget.hold(alpha.len() as u64)?;
                covers.push((region, alpha));
            }
        }
        Ok((path.and_then(|p| p.transform(wide)), covers))
    }

    fn split<'g>(
        &self,
        glyphs: impl Iterator<Item = &'g Placed>,
    ) -> (Vec<&'g Placed>, Vec<&'g Placed>) {
        glyphs.partition(|g| self.face(g.face).is_emoji())
    }

    fn paint_stretched(
        &mut self,
        path: &Path,
        style: &Style,
        (stretch, ctm): (f32, Transform),
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        if stretch == 1.0 {
            return self.paint_path(path.into(), style, ctm, canvas, clip);
        }
        let wide = Transform::from_scale(stretch, 1.0);
        if let Some(path) = path.clone().transform(wide) {
            let fill = Style {
                stroke: Paint::None,
                ..style.clone()
            };
            self.paint_path((&path).into(), &fill, ctm, canvas, clip)?;
        }
        let stroke = Style {
            fill: Paint::None,
            ..style.clone()
        };
        self.paint_path(path.into(), &stroke, ctm.pre_concat(wide), canvas, clip)
    }

    pub(super) fn text(
        &mut self,
        id: NodeId,
        style: &Style,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let laid = self.layout(id, style, self.zoom(style))?;
        self.glyphs(&laid, ctm, canvas, clip)
    }

    fn alpha(&self, paint: &Paint, opacity: f32, current: Rgba) -> u32 {
        let of = |color: Rgba| premul(color, opacity)[3];
        match paint {
            Paint::None => 0,
            Paint::Color(color) => of(*color),
            Paint::Current => of(current),
            Paint::Server(key, _) if self.svg.ids.contains_key(&**key) => {
                (opacity * 255.0).round() as u32
            }
            Paint::Server(_, fallback) => fallback.map_or(0, of),
        }
    }

    fn picture(
        &mut self,
        laid: &Laid,
        g: &Placed,
        ctm: Transform,
    ) -> Result<Option<Sprite>, ImageError> {
        let style = &laid.styles[g.style];
        let size = effective_size(style.size);
        let lean = if style.italic { -0.25 } else { 0.0 };
        let at = ctm
            .pre_concat(g.turn.unwrap_or_default())
            .pre_translate(g.x, g.y)
            .pre_scale(laid.stretch, 1.0);
        let [sx, ky, kx, sy] =
            [at.sx, at.ky, at.kx, at.sy].map(|v| relaxed(v / laid.zoom) * laid.zoom * size);
        let to = Transform::from_row(sx, ky, kx, sy, at.tx, at.ty)
            .pre_concat(Transform::from_skew(lean, 0.0));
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
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        let upright = ctm.kx.abs() < 1e-6 && ctm.ky.abs() < 1e-6;
        let groups = laid.groups();
        for (st, glyphs) in laid.styles.iter().zip(&groups) {
            let strokes = st.stroke != Paint::None && st.stroke_width > 0.0;
            let inked = st.visible && (strokes || st.fill != Paint::None);
            if !inked || glyphs.is_empty() {
                continue;
            }
            let (pictures, letters) = self.split(glyphs.iter().copied());
            let glyphs = &letters;
            let stroke = if strokes { &st.stroke } else { &Paint::None };
            for (paint, opacity) in [(&st.fill, st.fill_opacity), (stroke, st.stroke_opacity)] {
                let alpha = self.alpha(paint, opacity, st.color);
                for g in pictures.iter().filter(|_| alpha > 0) {
                    if let Some(sprite) = self.picture(laid, g, ctm)? {
                        canvas.stamp(&sprite, alpha, clip);
                    }
                }
            }
            let solid = match st.fill {
                Paint::Color(c) => Some(c),
                Paint::Current => Some(st.color),
                _ => None,
            };
            let scale = |v: f32| {
                if st.geometric {
                    relaxed(v)
                } else {
                    v
                }
            };
            let (sx, sy) = (scale(ctm.sx * laid.stretch), scale(ctm.sy));
            let size_dev = (effective_size(st.size) * sy * 64.0).floor() / 64.0;
            let Some(color) = solid
                .filter(|_| upright && sx > 0.0 && size_dev > 0.0 && size_dev <= glyph::MAX_SIZE)
            else {
                if let Some(p) = self.glyph_path(laid, glyphs)? {
                    let st = Style {
                        crisp: false,
                        ..st.clone()
                    };
                    self.paint_stretched(&p, &st, (laid.stretch, ctm), canvas, clip)?;
                }
                continue;
            };
            let src = Solid(premul(color, st.fill_opacity));
            let lut = glyph::gamma_table(color);
            let (turned, straight): (Vec<&Placed>, Vec<&Placed>) =
                glyphs.iter().partition(|g| g.turn.is_some());
            if let Some(p) = self.glyph_path(laid, &turned)? {
                let st = Style {
                    stroke: Paint::None,
                    crisp: false,
                    ..st.clone()
                };
                self.paint_path((&p).into(), &st, ctm, canvas, clip)?;
            }
            for g in straight {
                let f = self.face(g.face);
                let xq = glyph::quantize(ctm.sx * g.x + ctm.tx);
                let yq = (ctm.sy * g.y + ctm.ty).round();
                let scale = (size_dev, sy, sx / sy);
                let own;
                let shared;
                let b: &glyph::Bitmap = if f.is_embedded() {
                    if st.italic {
                        self.missing.insert("@font-face");
                    }
                    own = self.own_glyph(f, g.glyph, scale, xq, st.weight >= 600)?;
                    match &own {
                        Some(bitmap) => bitmap,
                        None => continue,
                    }
                } else {
                    let synthetic = Synthetic::of(g.face);
                    if synthetic.is_bold() {
                        self.budget.spend(OUTLINE_WORK)?;
                    }
                    shared = glyph::bitmap(f, synthetic, g.glyph, size_dev, sy, sx / sy, xq);
                    match &shared {
                        Some(bitmap) => bitmap,
                        None => continue,
                    }
                };
                self.budget.spend(u64::from(b.w) * u64::from(b.h))?;
                let r = Region {
                    left: (xq.floor() as i64).saturating_add(i64::from(b.left)),
                    top: (yq as i64).saturating_add(i64::from(b.top)),
                    w: b.w,
                    h: b.h,
                };
                canvas.blend(&r, &b.data, |c| u32::from(lut[c as usize]), clip, &src);
            }
            if strokes {
                if let Some(p) = self.glyph_path(laid, glyphs)? {
                    let st = Style {
                        fill: Paint::None,
                        crisp: false,
                        ..st.clone()
                    };
                    self.paint_stretched(&p, &st, (laid.stretch, ctm), canvas, clip)?;
                }
            }
        }
        Ok(())
    }
}

impl Renderer<'_> {
    fn own_outline(
        &mut self,
        face: &Face,
        glyph: u32,
        (size, scale): (f32, f32),
        bold: bool,
    ) -> Result<Option<Path>, ImageError> {
        if size.is_nan() || size <= 0.0 {
            return Ok(None);
        }
        self.budget.spend(GLYPH_WORK)?;
        let held = size.min(glyph::MAX_SIZE);
        let Some(mut path) = glyph::drawn(face, glyph, held) else {
            return Ok(None);
        };
        self.budget.spend(path.len() as u64 * POINT_WORK)?;
        if bold {
            let width = fake_bold(size / scale);
            let Some(thick) = glyph::thickened(path, width, held, scale * held / size) else {
                return Ok(None);
            };
            self.budget.spend(thick.len() as u64 * POINT_WORK)?;
            path = thick;
        }
        let whole = Transform::from_scale(size / held, size / held);
        Ok(glyph::flattened(&path).and_then(|path| path.transform(whole)))
    }

    fn own_glyph(
        &mut self,
        face: &Face,
        glyph: u32,
        scale: (f32, f32, f32),
        x: f32,
        bold: bool,
    ) -> Result<Option<Rc<glyph::Bitmap>>, ImageError> {
        let key = Key {
            face: face.id,
            glyph,
            size: scale.0.to_bits(),
            stretch: scale.2.to_bits(),
            shift: (x - x.floor()).to_bits(),
            bold,
        };
        if let Some(known) = self.own_glyphs.get(&key) {
            return Ok(known.clone());
        }
        let (size, dpr, stretch) = scale;
        let path = self.own_outline(face, glyph, (size, dpr), bold)?;
        if let Some(path) = &path {
            let area = path.bounds().width() * stretch * path.bounds().height();
            self.budget
                .spend(area as u64 + scan_cost(path, path.bounds().height() as u32))?;
        }
        let drawn = path.and_then(|path| glyph::stamp(&path, stretch, x));
        let drawn = drawn.map(Rc::new);
        if let Some(bitmap) = &drawn {
            self.budget.hold(bitmap.data.len() as u64)?;
        }
        self.own_glyphs.insert(key, drawn.clone());
        Ok(drawn)
    }
}

fn extent(glyphs: &[Placed]) -> (f32, f32) {
    glyphs
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), g| {
            (lo.min(g.x), hi.max(g.x + g.adv))
        })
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
        let svg = format!("<svg><path id='p' {path}/><text id='t' {attrs}>{body}</text></svg>");
        let limits = Limits::default();
        let mut work = u64::MAX;
        let svg = Svg::parse(svg.as_bytes(), &limits, &mut work, MOMENT).unwrap();
        let (fonts, mut missing) = (Fonts::new(), BTreeSet::new());
        let mut budget = Budget {
            work,
            bytes: u64::MAX,
            nodes: 9,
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
