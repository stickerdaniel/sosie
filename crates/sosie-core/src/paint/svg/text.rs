use super::canvas::{scan_cost, Canvas, Clip, Region, Solid};
use super::draw::{premul, Done, Renderer};
use super::style::{self, Anchor, Baseline, Paint, Style};
use crate::fonts::{
    effective_size, fake_bold, Around, Face, FaceId, FamilyList, ScriptFace, Synthetic, EMBEDDED,
};
use crate::github::html::{Node, NodeId};
use crate::paint::{glyph, ImageError};
use crate::shape::{shape_with, Ligatures, ShapedGlyph};
use crate::text::Advances;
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
}

pub(super) struct Laid {
    glyphs: Vec<Placed>,
    styles: Vec<Style>,
    stretch: f32,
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

    fn groups(&self) -> Vec<Vec<&Placed>> {
        let mut out = vec![Vec::new(); self.styles.len()];
        for g in &self.glyphs {
            out[g.style].push(g);
        }
        out
    }
}

struct Ch {
    c: char,
    node: NodeId,
    style: usize,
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

    fn gather(&self, id: NodeId, at: usize, styles: &mut Vec<Style>, chars: &mut Vec<Ch>) {
        let svg = self.svg;
        let start = chars.len();
        for &k in svg.tree.children(id) {
            match svg.tree.node(k) {
                Node::Text(t) => {
                    for c in t.chars() {
                        let c = if matches!(c, '\n' | '\r' | '\t') {
                            ' '
                        } else {
                            c
                        };
                        if c == ' ' && chars.last().is_none_or(|l| l.c == ' ') {
                            continue;
                        }
                        chars.push(Ch {
                            c,
                            node: k,
                            style: at,
                            x: None,
                            y: None,
                            dx: None,
                            dy: None,
                        });
                    }
                }
                Node::Element { name, .. }
                    if matches!(name.as_str(), "tspan" | "a")
                        && svg.value(k, "display") != Some("none") =>
                {
                    let s = styles[at].cascade(|p| svg.value(k, p));
                    styles.push(s);
                    let inner = styles.len() - 1;
                    self.gather(k, inner, styles, chars);
                }
                _ => {}
            }
        }
        let size = styles[at].size;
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
        let slots = &mut chars[start..];
        for (ch, v) in slots.iter_mut().zip(list("x", 0)) {
            ch.x.get_or_insert(v);
        }
        for (ch, v) in slots.iter_mut().zip(list("y", 1)) {
            ch.y.get_or_insert(v);
        }
        for (ch, v) in slots.iter_mut().zip(list("dx", 0)) {
            ch.dx.get_or_insert(v);
        }
        for (ch, v) in slots.iter_mut().zip(list("dy", 1)) {
            ch.dy.get_or_insert(v);
        }
    }

    fn rise(&self, face: FaceId, style: &Style, line: Option<Baseline>, zoom: f32) -> f32 {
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
        let own = above(style.baseline);
        let rise = line.map_or(own, |line| {
            let (line, flow) = (above(line), above(style.dominant));
            let shown = match style.dominant {
                Baseline::Auto => line,
                _ => flow,
            };
            shown - line + (own - flow + line + 0.5).floor()
        });
        rise / zoom
    }

    pub(super) fn layout(
        &mut self,
        id: NodeId,
        style: &Style,
        zoom: f32,
    ) -> Result<Laid, ImageError> {
        let mut styles = vec![style.clone()];
        let mut chars = Vec::new();
        self.gather(id, 0, &mut styles, &mut chars);
        while chars.last().is_some_and(|c| c.c == ' ') {
            chars.pop();
        }
        if let Some(first) = chars.first_mut() {
            first.x.get_or_insert(0.0);
            first.y.get_or_insert(0.0);
        }
        let text: String = chars.iter().map(|ch| ch.c).collect();
        let scripts = script::resolve(&text);
        self.fonts.want(&text, &scripts);
        let mut selected = Vec::with_capacity(chars.len());
        let mut rises = vec![0.0; styles.len()];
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
                let apart = n.x.is_some() || n.y.is_some() || (zoom != 1.0 && n.node != ch.node);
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
        let mut chunks: Vec<(usize, f32, Anchor)> = Vec::new();
        let mut parts = Vec::new();
        let (mut from, mut width, mut pen_y, mut moved) = (0.0f32, 0.0f32, 0.0f32, 0);
        for n in 0..glyphs.len() {
            for at in moved..=owner[n] {
                let ch = &chars[at];
                if at > 0 && !spread && !ch.starts_part(&chars[at - 1]) {
                    continue;
                }
                let whole = on_grid(width, f32::ceil);
                if n > 0 {
                    glyphs[n - 1].adv += whole - width;
                }
                from = ch.x.map_or(from + whole, |x| x * zoom) + ch.dx.unwrap_or(0.0) * zoom;
                pen_y = ch.y.unwrap_or(pen_y) + ch.dy.unwrap_or(0.0);
                if ch.x.is_some() || ch.y.is_some() {
                    chunks.push((n, from, styles[ch.style].anchor));
                }
                parts.push(n);
                width = 0.0;
            }
            moved = moved.max(owner[n] + 1);
            let g = &mut glyphs[n];
            g.x += from + width;
            g.y += pen_y + rises[g.style];
            width += g.adv;
        }
        if let Some(last) = glyphs.last_mut() {
            last.adv += on_grid(width, f32::ceil) - width;
        }
        let mut stretch = 1.0;
        if let Some(length) = length.filter(|_| !glyphs.is_empty()) {
            let (min, max) = extent(&glyphs);
            if stretches {
                if max > min {
                    stretch = length / (max - min);
                    if chunks.len() > 1 {
                        self.missing.insert("lengthAdjust");
                    }
                }
                for g in &mut glyphs {
                    g.x = min + (g.x - min) * stretch;
                    g.adv *= stretch;
                }
            } else if chars.len() > 1 {
                let step = (length - (max - min)) / (chars.len() - 1) as f32;
                for (g, &k) in glyphs.iter_mut().zip(&owner) {
                    g.x += k as f32 * step;
                }
            }
        }
        for (n, &(from, start, anchor)) in chunks.iter().enumerate() {
            let to = chunks.get(n + 1).map_or(glyphs.len(), |c| c.0);
            let part = &mut glyphs[from..to];
            if part.is_empty() {
                continue;
            }
            let (min, max) = extent(part);
            let k = match anchor {
                Anchor::Start => 0.0,
                Anchor::Middle => 0.5,
                Anchor::End => 1.0,
            };
            let origin = start - (max - min) * k;
            for g in part {
                g.x += origin - min;
            }
        }
        for (n, &from) in parts.iter().enumerate() {
            let to = parts.get(n + 1).copied().unwrap_or(glyphs.len());
            let part = &mut glyphs[from..to];
            let cut = part.first().map_or(0.0, |g| on_grid(g.x, f32::trunc) - g.x);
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
            bbox,
        })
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
    ) -> Result<Option<Path>, ImageError> {
        let laid = self.layout(id, style, self.zoom(style))?;
        let glyphs: Vec<&Placed> = laid.glyphs.iter().collect();
        let path = self.glyph_path(&laid, &glyphs)?;
        let wide = Transform::from_scale(laid.stretch, 1.0);
        Ok(path.and_then(|p| p.transform(wide)))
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
            return self.paint_path(path, style, ctm, canvas, clip);
        }
        let wide = Transform::from_scale(stretch, 1.0);
        if let Some(path) = path.clone().transform(wide) {
            let fill = Style {
                stroke: Paint::None,
                ..style.clone()
            };
            self.paint_path(&path, &fill, ctm, canvas, clip)?;
        }
        let stroke = Style {
            fill: Paint::None,
            ..style.clone()
        };
        self.paint_path(path, &stroke, ctm.pre_concat(wide), canvas, clip)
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
            if !st.visible || glyphs.is_empty() {
                continue;
            }
            let solid = match st.fill {
                Paint::Color(c) => Some(c),
                Paint::Current => Some(st.color),
                _ => None,
            };
            let scale = |v: f32| {
                if st.geometric {
                    (v * 1024.0).round() / 1024.0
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
            for g in glyphs {
                let f = self.face(g.face);
                if f.is_emoji() {
                    self.missing.insert("emoji");
                    continue;
                }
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
            if st.stroke != Paint::None && st.stroke_width > 0.0 {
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
