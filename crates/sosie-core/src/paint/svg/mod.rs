mod canvas;
mod color;
mod draw;
mod filter;
mod foreign;
mod moment;
mod noise;
mod path;
mod style;
mod text;
mod timed;
mod transform;
mod unread;
mod webfont;

pub(crate) use color::css as css_color;

use super::images::{Bitmap, ImageError};
use crate::fonts::{Face, FaceId, FamilyList, Fonts, EMBEDDED};
use crate::github::html::{self, Node, NodeId, Tree};
use crate::limits::{LimitError, Limits};
pub(super) use path::parse as path;
use std::collections::{BTreeSet, HashMap, HashSet};

pub(crate) const MAX_ELEMENTS: usize = 100_000;
pub(crate) const MAX_WORK: u64 = 1 << 28;
pub(crate) const MAX_VISITS: u64 = 1 << 17;
const MAX_IMAGE_DEPTH: usize = 2;
const MAX_CASCADE: usize = 1 << 20;
pub(crate) const BYTE_WORK: u64 = 16;

pub(crate) struct Svg {
    tree: Tree,
    root: NodeId,
    ids: HashMap<String, NodeId>,
    decls: Vec<style::Decl>,
    styles: HashMap<NodeId, Vec<(u8, u32)>>,
    weights: HashMap<NodeId, u64>,
    missing: BTreeSet<&'static str>,
    styled: bool,
    fonts: Vec<(String, Face)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Intrinsic {
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub ratio: Option<(f64, f64)>,
}

impl Intrinsic {
    pub fn size(&self, avail: f32) -> (f32, f32) {
        let ratio = self.ratio.map(|(w, h)| (w / h) as f32);
        match (self.width, self.height, ratio) {
            (Some(w), Some(h), _) => (w, h),
            (Some(w), None, Some(r)) => (w, w / r),
            (None, Some(h), Some(r)) => (h * r, h),
            (Some(w), None, None) => (w, 150.0),
            (None, Some(h), None) => (300.0, h),
            (None, None, Some(r)) => (avail, avail / r),
            (None, None, None) => (300.0, 150.0),
        }
    }
}

pub(crate) fn is_svg(bytes: &[u8]) -> bool {
    svg_start(bytes).is_some()
}

fn svg_start(bytes: &[u8]) -> Option<&[u8]> {
    let mut rest = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    loop {
        rest = rest.trim_ascii_start();
        let end = |close: &[u8]| {
            rest.windows(close.len())
                .position(|w| w == close)
                .map(|i| i + close.len())
        };
        let skip = if rest.starts_with(b"<?") {
            end(b"?>")
        } else if rest.starts_with(b"<!--") {
            end(b"-->")
        } else if rest.starts_with(b"<!") {
            end(b">")
        } else {
            return (rest.len() > 4
                && rest[..4].eq_ignore_ascii_case(b"<svg")
                && matches!(rest[4], b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r'))
            .then_some(rest);
        };
        rest = &rest[skip?..];
    }
}

fn document(bytes: &[u8], limits: &Limits, work: &mut u64) -> Result<(Tree, NodeId), ImageError> {
    limits.image_bytes(bytes.len())?;
    let text = String::from_utf8_lossy(svg_start(bytes).ok_or(ImageError::Unsupported)?);
    *work = work
        .checked_sub(html::comparisons(&text))
        .ok_or(LimitError::SvgWork)?;
    let tree = html::build(&text, limits.max_nesting)?;
    let root = tree
        .children(Tree::ROOT)
        .iter()
        .copied()
        .find(|&k| tree.name(k).is_some())
        .filter(|&k| tree.name(k) == Some("svg"))
        .ok_or(ImageError::Unsupported)?;
    Ok((tree, root))
}

const STILL: [&str; 3] = ["linearGradient", "pattern", "radialGradient"];

fn view_box(tree: &Tree, id: NodeId) -> Option<[f32; 4]> {
    let v = style::numbers(tree.attr(id, "viewBox")?)?;
    (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| [v[0], v[1], v[2], v[3]])
}

fn intrinsic(tree: &Tree, root: NodeId) -> Intrinsic {
    let size = |name: &str| {
        tree.attr(root, name)
            .filter(|v| !v.trim().ends_with('%'))
            .and_then(|v| style::length(v, 16.0, 0.0))
            .filter(|v| *v >= 0.0)
    };
    let (width, height) = (size("width"), size("height"));
    let stretched = tree
        .attr(root, "preserveAspectRatio")
        .and_then(|v| v.split_ascii_whitespace().next())
        == Some("none");
    let ratio = match (width, height, view_box(tree, root)) {
        (Some(w), Some(h), _) if w > 0.0 && h > 0.0 => Some((f64::from(w), f64::from(h))),
        (_, _, Some(vb)) if !stretched => Some((f64::from(vb[2]), f64::from(vb[3]))),
        _ => None,
    };
    Intrinsic {
        width,
        height,
        ratio,
    }
}

impl Svg {
    pub fn measure(bytes: &[u8], limits: &Limits, work: &mut u64) -> Result<Intrinsic, ImageError> {
        limits.image_bytes(bytes.len())?;
        let tag = svg_start(bytes).ok_or(ImageError::Unsupported)?;
        let mut quote = None;
        let end = tag
            .iter()
            .position(|&b| {
                match quote {
                    Some(q) if q == b => quote = None,
                    None if matches!(b, b'\'' | b'"') => quote = Some(b),
                    None if b == b'>' => return true,
                    _ => {}
                }
                false
            })
            .ok_or(ImageError::Unsupported)?;
        let (tree, root) = document(&tag[..=end], limits, work)?;
        Ok(intrinsic(&tree, root))
    }

    pub fn parse(
        bytes: &[u8],
        limits: &Limits,
        work: &mut u64,
        now: f64,
    ) -> Result<Svg, ImageError> {
        let (mut tree, root) = document(bytes, limits, work)?;
        let mut ids = HashMap::new();
        let mut sheet = style::Sheet::default();
        let mut count = 0usize;
        let mut stack = vec![root];
        let mut order = Vec::new();
        let mut timed = Vec::new();
        while let Some(id) = stack.pop() {
            if !matches!(tree.node(id), Node::Element { .. }) {
                continue;
            }
            count += 1;
            if count > MAX_ELEMENTS {
                return Err(ImageError::Limit(LimitError::SvgWork));
            }
            if let Some(key) = tree.attr(id, "id") {
                ids.entry(key.to_string()).or_insert(id);
            }
            if tree.name(id) == Some("style") {
                let css: String = tree
                    .children(id)
                    .iter()
                    .filter_map(|&k| match tree.node(k) {
                        Node::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                style::sheet(&css, &mut sheet);
            }
            if tree.name(id).is_some_and(timed::is_timed) {
                timed.push(id);
            }
            order.push(id);
            stack.extend(tree.children(id).iter().rev());
        }
        let style::Sheet {
            rules,
            mut decls,
            mut faces,
            fonts: font_rules,
            keyframes,
        } = sheet;
        let mut clock = moment::Clock::new(now);
        let targets = timed::apply(&mut tree, root, &timed, &mut clock);
        let styled = !rules.is_empty();
        let cost: usize = rules.iter().map(|(sel, _, _)| sel.cost()).sum();
        if order.len().saturating_mul(cost) > MAX_CASCADE {
            return Err(ImageError::Limit(LimitError::SvgWork));
        }
        let mut fonts = Vec::new();
        for (name, rule) in font_rules {
            *work = work
                .checked_sub(webfont::WORK)
                .ok_or(ImageError::Limit(LimitError::SvgWork))?;
            match webfont::load(&rule, fonts.len()) {
                Some(face) => fonts.push((name, face)),
                None => _ = faces.insert(name),
            }
        }
        let mut styles = HashMap::new();
        let mut missing = BTreeSet::new();
        for &id in &order {
            let tag = tree.name(id).unwrap_or_default();
            if tag == "textPath" {
                missing.insert("textPath");
            }
            let key = tree.attr(id, "id");
            let classes: HashSet<&str> = tree
                .attr(id, "class")
                .unwrap_or_default()
                .split_ascii_whitespace()
                .collect();
            let mut matched: Vec<&style::Rule> = rules
                .iter()
                .filter(|(sel, _, _)| sel.matches(tag, key, &classes))
                .collect();
            matched.retain(|(sel, _, range)| {
                missing.extend(sel.unread.filter(|_| !range.is_empty()));
                sel.unread.is_none()
            });
            let inline = tree.attr(id, "style");
            let target = targets.get(&id);
            if matched.is_empty() && inline.is_none() && target.is_none() {
                missing.extend(style::missing_colors(|p| tree.attr(id, p)));
                continue;
            }
            matched.sort_by_key(|(sel, order, _)| (sel.specificity, *order));
            let mut slots = [u32::MAX; style::SLOTS];
            let mut take = |range: std::ops::Range<usize>, decls: &[style::Decl]| {
                for i in range {
                    let prop = decls[i].prop;
                    for longhand in style::longhands(prop) {
                        slots[longhand as usize] = u32::MAX;
                    }
                    slots[prop as usize] = i as u32;
                }
            };
            for (_, _, range) in matched {
                take(range.clone(), &decls);
            }
            if let Some(css) = inline {
                let start = decls.len();
                style::declarations(css, &mut decls);
                take(start..decls.len(), &decls);
            }
            let faded = target.and_then(|t| t.opacity.clone());
            if let Some((value, prop)) = faded.zip(style::property("opacity")) {
                slots[prop as usize] = decls.len() as u32;
                decls.push(style::Decl {
                    prop,
                    value,
                    missing: false,
                });
            }
            let has = |slots: &[u32; style::SLOTS], prop: &str| {
                style::property(prop).is_some_and(|k| slots[k as usize] != u32::MAX)
            };
            let moves = id != root && !STILL.contains(&tag);
            if has(&slots, "transform") && !moves {
                missing.insert("transform");
            }
            let runs = has(&slots, "animation") || has(&slots, "animation-name");
            if runs && !keyframes.is_empty() {
                let place = moment::Place {
                    tree: &tree,
                    styles: &styles,
                    decls: &decls,
                    slots: &slots,
                    id,
                    moves,
                };
                let found = clock.values(&keyframes, &place);
                missing.extend(found.missing);
                for (prop, value) in found.values {
                    slots[prop as usize] = decls.len() as u32;
                    decls.push(style::Decl {
                        prop,
                        value,
                        missing: false,
                    });
                }
            }
            if let Some(target) = target.filter(|t| t.lost) {
                let slot = style::property("opacity").map(|p| slots[p as usize]);
                let own = slot
                    .and_then(|i| decls.get(i as usize))
                    .map(|d| d.value.as_str());
                let opacity = own.or(tree.attr(id, "opacity")).and_then(style::opacity);
                if target.faded || opacity != Some(0.0) {
                    missing.insert("animation");
                }
            }
            let moved = has(&slots, "transform") || tree.attr(id, "transform").is_some();
            let own: Vec<(u8, u32)> = (0u8..).zip(slots).filter(|&(_, i)| i != u32::MAX).collect();
            let lost = own.iter().filter(|(_, i)| decls[*i as usize].missing);
            let lost = lost.map(|&(k, _)| style::name(k));
            missing.extend(lost.filter(|&name| match name {
                "background-color" => id == root,
                "transform-box" | "transform-origin" => moved,
                _ => true,
            }));
            missing.extend(style::missing_colors(|p| {
                let styled = style::property(p).is_some_and(|k| own.iter().any(|o| o.0 == k));
                tree.attr(id, p).filter(|_| !styled)
            }));
            styles.insert(id, own);
        }
        let left = work.checked_sub(clock.work());
        *work = left.unwrap_or(0);
        left.ok_or(LimitError::SvgWork)?;
        let sheet = unread::Sheet {
            tree: &tree,
            root,
            styles: &styles,
            decls: &decls,
            faces: &faces,
        };
        missing.append(&mut sheet.left_out(&order));
        let mut totals: HashMap<NodeId, u64> = HashMap::new();
        let mut weights = HashMap::new();
        for &id in order.iter().rev() {
            let attrs: u64 = match tree.node(id) {
                Node::Element { attrs, .. } => {
                    let bytes = attrs.iter().map(|(k, v)| 1 + k.len() + v.len());
                    bytes.sum::<usize>() as u64
                }
                _ => 0,
            };
            let styled = styles.get(&id).into_iter().flatten();
            let rules: u64 = styled
                .map(|&(_, i): &(u8, u32)| decls[i as usize].value.len() as u64)
                .sum();
            let own = attrs + rules;
            let count = tree.children(id).len() as u64;
            let (mut text, mut below) = (0u64, 0u64);
            for &k in tree.children(id) {
                match tree.node(k) {
                    Node::Text(t) => text += t.len() as u64,
                    _ => below += totals.get(&k).copied().unwrap_or(0),
                }
            }
            let total = 1 + own + text + count + below;
            totals.insert(id, total);
            let deep = matches!(
                tree.name(id),
                Some(
                    "clipPath"
                        | "filter"
                        | "foreignObject"
                        | "linearGradient"
                        | "radialGradient"
                        | "text"
                )
            );
            weights.insert(id, if deep { total } else { total - below });
        }
        Ok(Svg {
            tree,
            root,
            ids,
            decls,
            styles,
            weights,
            missing,
            styled,
            fonts,
        })
    }

    fn embedded(&self, names: &str) -> Vec<FaceId> {
        let mut found = Vec::new();
        for name in names.split(',') {
            let key = unread::family(name);
            match self.fonts.iter().rposition(|(family, _)| *family == key) {
                Some(i) if found.contains(&(EMBEDDED + i as FaceId)) => {}
                Some(i) => found.push(EMBEDDED + i as FaceId),
                None if FamilyList::parse(name).families().is_empty() => {}
                None => break,
            }
        }
        found
    }

    fn declared(&self, id: NodeId, prop: &str) -> Option<&str> {
        let key = style::property(prop)?;
        let (_, i) = self.styles.get(&id)?.iter().find(|(p, _)| *p == key)?;
        Some(self.decls[*i as usize].value.trim())
    }

    fn value(&self, id: NodeId, prop: &str) -> Option<&str> {
        let key = style::property(prop);
        debug_assert!(key.is_some(), "{prop} is missing from style::PROPERTIES");
        key.and_then(|k| self.styles.get(&id)?.iter().find(|(p, _)| *p == k))
            .map(|&(_, i)| self.decls[i as usize].value.as_str())
            .or_else(|| self.tree.attr(id, prop))
            .map(str::trim)
    }

    fn weight(&self, id: NodeId) -> u64 {
        BYTE_WORK * self.weights.get(&id).copied().unwrap_or(1)
    }

    fn view_box(&self, id: NodeId) -> Option<[f32; 4]> {
        view_box(&self.tree, id)
    }

    fn frame(&self, size: (f32, f32)) -> ([f32; 4], &str) {
        if let Some(view) = self.view_box(self.root) {
            let ratio = self.tree.attr(self.root, "preserveAspectRatio");
            return (view, ratio.unwrap_or(""));
        }
        let Intrinsic { width, height, .. } = self.intrinsic();
        let empty = width == Some(0.0) || height == Some(0.0);
        let side = |own: Option<f32>, frame| own.filter(|_| !empty).unwrap_or(frame);
        (
            [0.0, 0.0, side(width, size.0), side(height, size.1)],
            "none",
        )
    }

    pub fn intrinsic(&self) -> Intrinsic {
        intrinsic(&self.tree, self.root)
    }
}

pub(crate) fn render(
    fonts: &Fonts,
    bytes: &[u8],
    size: (f32, f32),
    target: (u32, u32),
    limits: &Limits,
    work: &mut u64,
    missing: &mut BTreeSet<&'static str>,
) -> Result<Bitmap, ImageError> {
    let parse = bytes.len() as u64 * BYTE_WORK;
    *work = work
        .checked_sub(parse)
        .ok_or(ImageError::Limit(LimitError::SvgWork))?;
    let svg = Svg::parse(bytes, limits, work, moment::MOMENT)?;
    let (width, height) = target;
    limits.image_size(width, height)?;
    let allowance = (*work).min(MAX_WORK);
    let mut budget = canvas::Budget {
        work: allowance,
        bytes: limits.max_decoded_bytes,
        nodes: MAX_VISITS,
    };
    let mut canvas = canvas::Canvas::reserve(width, height, &mut budget)?;
    let scale = tiny_skia::Transform::from_scale(width as f32 / size.0, height as f32 / size.1);
    let drawn = draw::Renderer::new(&svg, fonts, limits, &mut budget, missing, 0).document(
        scale,
        size,
        &mut canvas,
    );
    *work -= allowance - budget.work;
    drawn?;
    Ok(Bitmap {
        width,
        height,
        premultiplied: canvas.px,
    })
}
