use super::canvas::{Canvas, Clip, Region, Solid};
use super::draw::{premul, Done, Renderer};
use super::style::{self, Anchor, Paint, Style};
use crate::fonts::{effective_size, Around, FaceId, ScriptFace, Synthetic};
use crate::github::html::{Node, NodeId};
use crate::paint::{glyph, ImageError};
use crate::shape::{shape_with, Ligatures, ShapedGlyph};
use crate::text::Advances;
use crate::{linebreak, script};
use std::rc::Rc;
use tiny_skia::{Path, PathBuilder, Rect, Transform};

const OUTLINE_WORK: u64 = 4096;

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
    style: usize,
    x: Option<f32>,
    y: Option<f32>,
    dx: Option<f32>,
    dy: Option<f32>,
}

impl Renderer<'_> {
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

    pub(super) fn layout(&self, id: NodeId, style: &Style) -> Laid {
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
        let mut previous = None;
        let mut stack = None;
        for bounds in linebreak::grapheme_boundaries(&text).windows(2) {
            let start = bounds[0];
            let cluster = &text[start..bounds[1]];
            let index = chars[selected.len()].style;
            let st = &styles[index];
            if !matches!(stack, Some((i, _, _)) if i == index) {
                let families = Rc::clone(&st.family);
                let primary = self.fonts.primary(&families, st.weight, st.italic);
                stack = Some((index, families, primary));
            }
            let (_, families, primary) = stack.as_ref().unwrap();
            let code = scripts[start];
            let face = if cluster == " " {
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
            previous = Some(face);
            for (offset, _) in cluster.char_indices() {
                selected.push((start + offset, face, code));
            }
        }
        let mut glyphs = Vec::new();
        let mut owner = Vec::new();
        let mut chunks: Vec<(usize, f32, Anchor)> = Vec::new();
        let (mut pen_x, mut pen_y) = (0.0f32, 0.0f32);
        let mut shaped: Vec<ShapedGlyph> = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let ch = &chars[i];
            if ch.x.is_some() || ch.y.is_some() {
                pen_x = ch.x.unwrap_or(pen_x);
                pen_y = ch.y.unwrap_or(pen_y);
                let start = pen_x + ch.dx.unwrap_or(0.0);
                chunks.push((glyphs.len(), start, styles[ch.style].anchor));
            }
            let st = &styles[ch.style];
            let (start, face, code) = selected[i];
            let mut j = i + 1;
            while j < chars.len() {
                let n = &chars[j];
                let next = &styles[n.style];
                let same = next.size == st.size && next.spacing == st.spacing;
                let moves = n.x.is_some() || n.y.is_some();
                if !same || moves || (selected[j].1, selected[j].2) != (face, code) {
                    break;
                }
                j += 1;
            }
            let end = selected.get(j).map_or(text.len(), |s| s.0);
            shaped.clear();
            shape_with(
                self.fonts.expect(face),
                &text[start..end],
                st.size,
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
            let mut moved = i;
            for (n, g) in shaped.iter().enumerate() {
                let next = shaped.get(n + 1).map(|next| next.cluster);
                let ends = next != Some(g.cluster);
                let adv = g.adv + if ends { st.spacing } else { 0.0 };
                let k = selected[i..j]
                    .partition_point(|&(b, _, _)| b <= start + g.cluster as usize)
                    .saturating_sub(1);
                for ch in &chars[moved.min(i + k + 1)..=i + k] {
                    pen_x += ch.dx.unwrap_or(0.0);
                    pen_y += ch.dy.unwrap_or(0.0);
                }
                moved = moved.max(i + k + 1);
                glyphs.push(Placed {
                    face,
                    glyph: g.id,
                    x: pen_x + g.dx,
                    y: pen_y - g.dy,
                    adv,
                    style: chars[i + k].style,
                });
                owner.push(i + k);
                pen_x += adv;
            }
            i = j;
        }
        if let Some(length) = self
            .attr(id, "textLength")
            .and_then(|v| style::length(v, style.size, self.viewport.0))
            .filter(|&l| l >= 0.0 && chars.len() > 1 && !glyphs.is_empty())
        {
            let (min, max) = extent(&glyphs);
            let step = (length - (max - min)) / (chars.len() - 1) as f32;
            for (g, &k) in glyphs.iter_mut().zip(&owner) {
                g.x += k as f32 * step;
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
            let shift = (origin * 64.0).trunc() / 64.0 - min;
            for g in part {
                g.x += shift;
            }
        }
        let bbox = glyphs.iter().fold(None, |acc: Option<Rect>, g| {
            let f = self.fonts.expect(g.face);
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
        Laid {
            glyphs,
            styles,
            bbox,
        }
    }

    fn glyph_path(&mut self, laid: &Laid, glyphs: &[&Placed]) -> Result<Option<Path>, ImageError> {
        let mut pb = PathBuilder::new();
        let mut bytes = 0;
        for g in glyphs {
            let style = Synthetic::of(g.face);
            let size = effective_size(laid.styles[g.style].size);
            if style.is_bold() {
                self.budget.spend(OUTLINE_WORK)?;
            }
            if let Some(p) = glyph::outline_path(self.fonts.expect(g.face), style, g.glyph, size)
                .and_then(|p| p.transform(Transform::from_translate(g.x, g.y)))
            {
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
        let laid = self.layout(id, style);
        let glyphs: Vec<&Placed> = laid.glyphs.iter().collect();
        self.glyph_path(&laid, &glyphs)
    }

    pub(super) fn text(
        &mut self,
        id: NodeId,
        style: &Style,
        ctm: Transform,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        self.glyphs(&self.layout(id, style), ctm, canvas, clip)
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
            let (sx, sy) = (scale(ctm.sx), scale(ctm.sy));
            let size_dev = (effective_size(st.size) * sy * 64.0).floor() / 64.0;
            let Some(color) = solid
                .filter(|_| upright && sx > 0.0 && size_dev > 0.0 && size_dev <= glyph::MAX_SIZE)
            else {
                if let Some(p) = self.glyph_path(laid, glyphs)? {
                    let st = Style {
                        crisp: false,
                        ..st.clone()
                    };
                    self.paint_path(&p, &st, ctm, canvas, clip)?;
                }
                continue;
            };
            let src = Solid(premul(color, st.fill_opacity));
            let lut = glyph::gamma_table(color);
            for g in glyphs {
                let f = self.fonts.expect(g.face);
                if f.is_emoji() {
                    self.missing.insert("emoji");
                    continue;
                }
                let style = Synthetic::of(g.face);
                if style.is_bold() {
                    self.budget.spend(OUTLINE_WORK)?;
                }
                let xq = glyph::quantize(ctm.sx * g.x + ctm.tx);
                let yq = (ctm.sy * g.y + ctm.ty).round();
                let Some(b) = glyph::bitmap(f, style, g.glyph, size_dev, sy, sx / sy, xq) else {
                    continue;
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
                    self.paint_path(&p, &st, ctm, canvas, clip)?;
                }
            }
        }
        Ok(())
    }
}

fn extent(glyphs: &[Placed]) -> (f32, f32) {
    glyphs
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), g| {
            (lo.min(g.x), hi.max(g.x + g.adv))
        })
}
