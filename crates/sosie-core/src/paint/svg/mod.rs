mod basic;
mod blend;
mod bounds;
mod canvas;
mod color;
mod combine;
mod condition;
mod cost;
mod draw;
mod filter;
mod font;
mod foreign;
mod gradient;
mod graph;
mod hair;
mod layer;
mod length;
mod marker;
mod mix;
mod moment;
mod motion;
mod noise;
mod outline;
mod path;
mod pen;
mod picture;
mod scheme;
mod selector;
mod sight;
mod sine;
mod style;
mod syntax;
mod tangent;
mod text;
mod timed;
mod track;
mod transform;
mod units;
mod unread;
mod vars;
mod webfont;
mod xml;

pub(crate) use color::css as css_color;

use self::length::Scale;
use self::scheme::{Scheme, Tone};
use self::selector::{Element, Matcher};
use self::transform::Space;
use super::curve::Figure;
use super::images::{Bitmap, ImageError};
use crate::fonts::{Face, FaceId, FamilyList, Fonts, EMBEDDED};
use crate::github::html::{Node, NodeId, Tree};
use crate::limits::{LimitError, Limits};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;
use tiny_skia::Transform;

const IMPORTANCE: [bool; 2] = [false, true];
const DEFAULT_SIZE: (f32, f32) = (300.0, 150.0);
pub(crate) const MAX_ELEMENTS: usize = 100_000;
pub(crate) const MAX_WORK: u64 = 1 << 28;
pub(crate) const MAX_VISITS: u64 = 1 << 17;
pub(crate) const LOOK_SHARE: u64 = 8;
const JOIN_SHARE: u64 = 8;
const MAX_IMAGE_DEPTH: usize = 2;
const WIDEST_EMPTY: f32 = 8.0 * f32::EPSILON;
const MAX_CASCADE: usize = 1 << 20;
pub(crate) const BYTE_WORK: u64 = 16;

pub(super) fn icon(d: &str, place: Transform) -> Option<Figure> {
    path::parse(d)?.filled(place)
}

pub(super) fn border(
    [l, t, r, b]: [f32; 4],
    [tl, tr, br, bl]: [f32; 4],
    width: f32,
) -> Option<Figure> {
    use outline::{Outline, Piece};
    let at = tiny_skia::Point::from_xy;
    let mut line = Outline::default();
    line.move_to(at(l, b - bl));
    for (from, corner, to) in [
        ((l, t + tl), (l, t), (l + tl, t)),
        ((r - tr, t), (r, t), (r, t + tr)),
        ((r, b - br), (r, b), (r - br, b)),
        ((l + bl, b), (l, b), (l, b - bl)),
    ] {
        line.line_to(at(from.0, from.1));
        line.add(Piece::Conic(
            at(corner.0, corner.1),
            at(to.0, to.1),
            std::f32::consts::FRAC_1_SQRT_2,
        ));
    }
    line.close();
    let mut budget = canvas::Budget {
        work: MAX_WORK,
        bytes: 0,
        nodes: 0,
        looks: (0, 0),
        joins: 0,
    };
    let stroke = tiny_skia::Stroke {
        width,
        ..Default::default()
    };
    pen::stroke(&line, &stroke, 1.0, &mut budget)
        .ok()??
        .path(Transform::identity())
}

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
    scheme: Rc<Scheme>,
    tones: HashMap<NodeId, Tone>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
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
            (Some(w), None, None) => (w, DEFAULT_SIZE.1),
            (None, Some(h), None) => (DEFAULT_SIZE.0, h),
            (None, None, Some(r)) => (avail, avail / r),
            (None, None, None) => DEFAULT_SIZE,
        }
    }

    pub fn size_in(&self, (w, h): (f32, f32)) -> (f32, f32) {
        let ratio = self.ratio.map(|(w, h)| (w / h) as f32);
        match (self.width, self.height, ratio) {
            (Some(own), None, None) => (own, h),
            (None, Some(own), None) => (w, own),
            (None, None, None) => (w, h),
            (None, None, Some(r)) if h * r <= w => (h * r, h),
            _ => self.size(w),
        }
    }
}

pub(crate) fn is_svg(bytes: &[u8]) -> bool {
    xml::is_svg(bytes)
}

const STILL: [&str; 3] = ["linearGradient", "pattern", "radialGradient"];

fn stated_view(tree: &Tree, id: NodeId) -> Option<[f32; 4]> {
    let view = path::four(tree.attr(id, "viewBox")?)?;
    (view[2] >= 0.0 && view[3] >= 0.0).then_some(view)
}

fn is_empty(view: &[f32; 4]) -> bool {
    view[2].min(view[3]) <= WIDEST_EMPTY
}

fn view_box(tree: &Tree, id: NodeId) -> Option<[f32; 4]> {
    stated_view(tree, id).filter(|view| !is_empty(view))
}

fn side(tree: &Tree, root: NodeId, name: &str, frame: Option<f32>) -> Option<f32> {
    let own = tree.attr(root, name)?;
    let length = length::read(own, &Scale::of(16.0)).ok()?.size().ok()?;
    let share = length.is_share() || own.trim().ends_with('%');
    let side = match frame {
        Some(frame) => length.of(frame),
        None if share => return None,
        None => length.of(length.of(0.0)),
    };
    Some(side).filter(|side| side.is_finite())
}

fn intrinsic(tree: &Tree, root: NodeId) -> Intrinsic {
    let [width, height] = ["width", "height"].map(|name| side(tree, root, name, None));
    let stretched = tree
        .attr(root, "preserveAspectRatio")
        .and_then(|v| v.split_ascii_whitespace().next())
        == Some("none");
    if stretched && (width.is_none() || height.is_none()) {
        return Intrinsic::default();
    }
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
    pub fn measure(
        fonts: &Fonts,
        bytes: &[u8],
        limits: &Limits,
        work: &mut u64,
    ) -> Result<Intrinsic, ImageError> {
        let tag = xml::parse(bytes, limits, work, |document| Ok(xml::tag(document)))?;
        let mut sides = ["width", "height"].into_iter();
        if !sides.any(|side| tag.attr(Tree::ROOT, side).is_some_and(length::has_relative)) {
            return Ok(intrinsic(&tag, Tree::ROOT));
        }
        let scheme = Rc::new(Scheme::new(false));
        let mut svg = Svg::parse(bytes, limits, work, moment::MOMENT, &scheme)?;
        svg.settle(fonts, (0.0, 0.0), work)?;
        Ok(svg.intrinsic())
    }

    pub fn parse(
        bytes: &[u8],
        limits: &Limits,
        work: &mut u64,
        now: f64,
        scheme: &Rc<Scheme>,
    ) -> Result<Svg, ImageError> {
        let (mut tree, root) = xml::parse(bytes, limits, work, |found| xml::tree(found, limits))?;
        let mut ids = HashMap::new();
        let mut sheets = Vec::new();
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
            if matches!(tree.name(id), Some("style" | "html:style")) {
                let css: String = tree
                    .children(id)
                    .iter()
                    .filter_map(|&k| match tree.node(k) {
                        Node::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                let media = tree.attr(id, "media").unwrap_or_default();
                let held = scheme.matches(media);
                if held != Some(false) {
                    let unread = held.is_none().then_some("@media");
                    sheets.push((css, unread));
                }
            }
            if tree.name(id).is_some_and(timed::is_timed) {
                timed.push(id);
            }
            order.push(id);
            stack.extend(tree.children(id).iter().rev());
        }
        let mut sheet = style::Sheet::within(MAX_CASCADE / order.len().max(1));
        for (css, unread) in sheets {
            style::sheet(&css, unread, scheme, &mut sheet);
        }
        if sheet.is_full() {
            return Err(ImageError::Limit(LimitError::SvgWork));
        }
        let style::Sheet {
            rules,
            mut decls,
            vars: custom,
            mut faces,
            fonts: font_rules,
            keyframes,
            ..
        } = sheet;
        let mut clock = moment::Clock::new(now);
        let targets = timed::apply(&mut tree, root, &ids, &timed, &mut clock);
        let styled = !rules.is_empty();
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
        let mut matcher = Matcher::default();
        let mut styles = HashMap::new();
        let mut missing = BTreeSet::new();
        let vars = vars::Vars::new();
        let mut scopes: HashMap<NodeId, Rc<vars::Scope>> = HashMap::new();
        let mut tones: HashMap<NodeId, Tone> = HashMap::new();
        let font = style::property("font").unwrap_or_default();
        let scheme_slot = style::property("color-scheme").unwrap_or_default();
        let color_slot = style::property("color").unwrap_or_default();
        let mut font_parts = HashMap::new();
        for &id in &order {
            let tag = tree.name(id).unwrap_or_default();
            let element = Element {
                tag,
                id: tree.attr(id, "id"),
                classes: tree
                    .attr(id, "class")
                    .unwrap_or_default()
                    .split_ascii_whitespace()
                    .collect(),
                root: id == root,
            };
            let mut matched = matcher.rules(&rules, id, tree.parent(id), &element);
            matched.retain(|r| {
                let empty = r.decls.is_empty() && r.vars.is_empty();
                missing.extend(r.selector.unread.filter(|_| !empty));
                r.selector.unread.is_none()
            });
            matched.sort_by_key(|r| (r.selector.specificity, r.order));
            let inline = tree.attr(id, "style");
            let target = targets.get(&id);
            let above = tree.parent(id).and_then(|parent| scopes.get(&parent));
            let sheet = matched.iter().flat_map(|r| &custom[r.vars.clone()]);
            let sheet = sheet.map(|(name, value, first)| (name.as_str(), value.as_str(), *first));
            let own = sheet.chain(
                inline
                    .into_iter()
                    .flat_map(|css| vars::declared(syntax::items(css, false))),
            );
            let scope = vars.scope(above, own);
            if let Some(scope) = &scope {
                scopes.insert(id, Rc::clone(scope));
            }
            let open: Vec<(u8, &str)> = match tree.node(id) {
                Node::Element { attrs, .. } => attrs
                    .iter()
                    .filter(|(_, value)| vars::varies(value) && vars::valid(value))
                    .filter_map(|(name, value)| Some((style::presentation(name)?, value.as_str())))
                    .collect(),
                _ => Vec::new(),
            };
            let above = tree.parent(id).and_then(|parent| tones.get(&parent));
            let mut tone = above.copied().unwrap_or_default();
            if tone != Tone::Unstated {
                tones.insert(id, tone);
            }
            if matched.is_empty() && inline.is_none() && target.is_none() && open.is_empty() {
                missing.extend(style::missing_colors(|p| tree.attr(id, p)));
                continue;
            }
            let mut slots = [u32::MAX; style::SLOTS];
            let mut take = |range: Range<usize>, important: bool, decls: &[style::Decl]| {
                for i in range.filter(|i| decls[*i].important == important) {
                    let prop = decls[i].prop;
                    for &longhand in style::longhands(prop) {
                        slots[longhand as usize] = u32::MAX;
                    }
                    slots[prop as usize] = i as u32;
                }
            };
            let first = decls.len();
            if let Some(css) = inline {
                style::declarations(
                    syntax::items(css, false),
                    style::Origin::Attribute,
                    &mut decls,
                );
            }
            for important in IMPORTANCE {
                for rule in &matched {
                    take(rule.decls.clone(), important, &decls);
                }
                take(first..decls.len(), important, &decls);
            }
            let wins = |slot: u32, decls: &[style::Decl]| {
                decls.get(slot as usize).is_some_and(|d| d.important)
            };
            let faded = target.and_then(|t| t.opacity.clone());
            let faded = faded.zip(style::property("opacity"));
            let faded = faded.filter(|(_, prop)| !wins(slots[*prop as usize], &decls));
            if let Some((value, prop)) = faded {
                slots[prop as usize] = decls.len() as u32;
                decls.push(style::Decl::new(prop, value));
            }
            let place = |slots: &mut [u32], prop, range: Range<usize>, decls: &[style::Decl]| {
                for i in range {
                    let slot = &mut slots[decls[i].prop as usize];
                    let later = style::longhands(prop).contains(&decls[i].prop);
                    if !later || *slot == u32::MAX {
                        *slot = i as u32;
                    }
                }
            };
            for prop in [scheme_slot, font].into_iter().chain(0..style::SLOTS as u8) {
                if prop == font {
                    if let Some(own) = decls.get(slots[scheme_slot as usize] as usize) {
                        tone = Tone::of(&own.value, tone);
                        tones.insert(id, tone);
                    }
                    let color = &mut slots[color_slot as usize];
                    let unset = *color == u32::MAX && tree.attr(id, "color").is_none();
                    if id == root && unset && matches!(tone, Tone::Dark | Tone::Both) {
                        *color = decls.len() as u32;
                        decls.push(style::Decl {
                            open: true,
                            ..style::Decl::new(color_slot, style::FIRST_COLOR.to_string())
                        });
                    }
                }
                let slot = slots[prop as usize];
                let own = decls.get(slot as usize).map(|d| (d.open, d.value.as_str()));
                let value = match own {
                    Some((true, value)) => value,
                    None => match open.iter().find(|(p, _)| *p == prop) {
                        Some((_, value)) => value,
                        None => continue,
                    },
                    Some(_) if prop == font => {
                        let parts = font_parts
                            .entry(slot)
                            .or_insert_with(|| style::font_parts(slot as usize, &mut decls));
                        place(&mut slots, prop, parts.clone(), &decls);
                        continue;
                    }
                    _ => continue,
                };
                let value = vars.fill(value, scope.as_ref(), || scheme.darkens(tone));
                let value = value.map(Cow::into_owned);
                let important = wins(slot, &decls);
                slots[prop as usize] = u32::MAX;
                if value == Err(vars::Lost::Limit) {
                    missing.insert(style::name(prop));
                    continue;
                }
                let start = decls.len();
                if let Ok(value) = &value {
                    let origin = if (slot as usize) < first {
                        style::Origin::Sheet
                    } else {
                        style::Origin::Attribute
                    };
                    style::declaration(prop, value, origin, &mut decls);
                }
                if decls.len() == start {
                    style::unset(prop, &mut decls);
                }
                for decl in &mut decls[start..] {
                    decl.important = important;
                }
                place(&mut slots, prop, start..decls.len(), &decls);
            }
            let has = |slots: &[u32; style::SLOTS], prop: &str| {
                style::property(prop).is_some_and(|k| slots[k as usize] != u32::MAX)
            };
            let moves = !STILL.contains(&tag);
            for (prop, drawn) in [("offset-path", moves && id != root), ("transform", moves)] {
                if has(&slots, prop) && !drawn {
                    missing.insert(prop);
                }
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
                    vars: &vars,
                    scope: scope.as_ref(),
                    dark: tone == Tone::Dark,
                };
                let found = clock.values(&keyframes, &place);
                missing.extend(found.missing);
                let free = |(prop, _): &(u8, String)| !wins(slots[*prop as usize], &decls);
                let values: Vec<_> = found.values.into_iter().filter(free).collect();
                for (prop, value) in values {
                    slots[prop as usize] = decls.len() as u32;
                    decls.push(style::Decl::new(prop, value));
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
            let on_line = has(&slots, "offset-path");
            let moved = on_line || has(&slots, "transform") || tree.attr(id, "transform").is_some();
            let mut own: Vec<(u8, u32)> =
                (0u8..).zip(slots).filter(|&(_, i)| i != u32::MAX).collect();
            let sides = if id == root { &[] } else { style::sides(tag) };
            let lost = own.iter().filter(|(_, i)| decls[*i as usize].missing);
            let lost = lost.map(|&(k, _)| style::name(k));
            missing.extend(lost.filter(|&name| match name {
                "background-color" => id == root,
                "offset-anchor" | "offset-distance" | "offset-rotate" => on_line,
                "transform-box" | "transform-origin" => moved,
                _ if style::SIDES.contains(&name) => sides.contains(&name),
                _ => true,
            }));
            missing.extend(style::missing_colors(|p| {
                let styled = style::property(p).is_some_and(|k| own.iter().any(|o| o.0 == k));
                tree.attr(id, p).filter(|_| !styled)
            }));
            own.retain(|&(k, i)| {
                !decls[i as usize].missing || !style::SIDES.contains(&style::name(k))
            });
            styles.insert(id, own);
        }
        let tone = |id: &NodeId| tones.get(id).copied().unwrap_or_default();
        let copied = |&id: &NodeId| {
            let href = tree
                .attr(id, "href")
                .and_then(|href| href.strip_prefix('#'));
            let source = href.and_then(|key| ids.get(key));
            tree.name(id) == Some("use") && source.is_some_and(|source| tone(source) != tone(&id))
        };
        if !tones.is_empty() && order.iter().any(copied) {
            missing.insert("color-scheme");
        }
        let left = work.checked_sub(clock.work() + vars.work());
        *work = left.unwrap_or(0);
        left.ok_or(LimitError::SvgWork)?;
        let sheet = unread::Sheet {
            tree: &tree,
            root,
            styles: &styles,
            decls: &decls,
            faces: &faces,
            own_fonts: !fonts.is_empty(),
            has_ratio: intrinsic(&tree, root).ratio.is_some(),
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
            scheme: Rc::clone(scheme),
            tones,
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
        let own = self.styles.get(&id)?;
        let key = style::property(prop)?;
        let (_, i) = own.iter().find(|(p, _)| *p == key)?;
        Some(self.decls[*i as usize].value.trim())
    }

    fn value(&self, id: NodeId, prop: &str) -> Option<&str> {
        let key = style::property(prop);
        debug_assert!(key.is_some(), "{prop} is missing from style::PROPERTIES");
        key.and_then(|k| self.styles.get(&id)?.iter().find(|(p, _)| *p == k))
            .map(|&(_, i)| self.decls[i as usize].value.as_str())
            .or_else(|| {
                if prop == "white-space" {
                    return self.gaps(id);
                }
                self.tree
                    .attr(id, prop)
                    .filter(|v| style::presents(prop, v))
            })
            .map(str::trim)
    }

    fn gaps(&self, id: NodeId) -> Option<&str> {
        let kept = self.tree.attr(id, "xml:space")? == "preserve";
        let text = matches!(self.tree.name(id), Some("text" | "textPath" | "tspan"));
        text.then_some(if kept { "pre" } else { "nowrap" })
    }

    fn scheme_at(&self, id: NodeId) -> Rc<Scheme> {
        self.scheme
            .inside(self.tones.get(&id).copied().unwrap_or_default())
    }

    fn weight(&self, id: NodeId) -> u64 {
        BYTE_WORK * self.weights.get(&id).copied().unwrap_or(1)
    }

    fn view_box(&self, id: NodeId) -> Option<[f32; 4]> {
        view_box(&self.tree, id)
    }

    fn states_view(&self, id: NodeId) -> bool {
        stated_view(&self.tree, id).is_some()
    }

    fn has_empty_view(&self, id: NodeId) -> bool {
        stated_view(&self.tree, id).is_some_and(|view| is_empty(&view))
    }

    fn frame(&self, size: (f32, f32)) -> ([f32; 4], &str) {
        if let Some(view) = self.view_box(self.root) {
            let ratio = self.tree.attr(self.root, "preserveAspectRatio");
            return (view, ratio.unwrap_or(""));
        }
        let own = |name, frame| side(&self.tree, self.root, name, Some(frame)).unwrap_or(frame);
        let (width, height) = (own("width", size.0), own("height", size.1));
        let (width, height) = match width == 0.0 || height == 0.0 {
            true => size,
            false => (width, height),
        };
        ([0.0, 0.0, width, height], "none")
    }

    pub fn intrinsic(&self) -> Intrinsic {
        intrinsic(&self.tree, self.root)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub size: (f32, f32),
    pub target: (u32, u32),
    pub limits: Limits,
    pub work: u64,
    pub dark: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Outcome {
    pub missing: BTreeSet<&'static str>,
    pub spent: u64,
    pub themed: bool,
}

pub(crate) fn render(fonts: &Fonts, bytes: &[u8], place: &Place) -> (Option<Bitmap>, Outcome) {
    let scheme = Rc::new(Scheme::new(place.dark));
    let mut work = place.work;
    let mut missing = BTreeSet::new();
    let bitmap = bitmap(fonts, bytes, place, &scheme, &mut work, &mut missing);
    let outcome = Outcome {
        missing,
        spent: place.work - work,
        themed: scheme.is_read(),
    };
    (bitmap.ok(), outcome)
}

fn bitmap(
    fonts: &Fonts,
    bytes: &[u8],
    place: &Place,
    scheme: &Rc<Scheme>,
    work: &mut u64,
    missing: &mut BTreeSet<&'static str>,
) -> Result<Bitmap, ImageError> {
    let limits = &place.limits;
    let parse = bytes.len() as u64 * BYTE_WORK;
    *work = work
        .checked_sub(parse)
        .ok_or(ImageError::Limit(LimitError::SvgWork))?;
    let mut svg = Svg::parse(bytes, limits, work, moment::MOMENT, scheme)?;
    let (width, height) = place.target;
    limits.image_size(width, height)?;
    svg.settle(fonts, place.size, work)?;
    let allowance = (*work).min(MAX_WORK);
    let mut budget = canvas::Budget {
        work: allowance,
        bytes: limits.max_decoded_bytes,
        nodes: MAX_VISITS,
        looks: (allowance / LOOK_SHARE, MAX_VISITS / LOOK_SHARE),
        joins: allowance / JOIN_SHARE,
    };
    let mut canvas = canvas::Canvas::reserve(width, height, &mut budget)?.of_page();
    let whole = [0.0, 0.0, width as f32, height as f32];
    let space = Space::of_image(Transform::identity().into(), whole, place.size);
    let drawn = draw::Renderer::new(&svg, fonts, limits, &mut budget, missing, 0).document(
        space,
        place.size,
        &mut canvas,
    );
    let looked = allowance / LOOK_SHARE - budget.looks.0;
    let joined = allowance / JOIN_SHARE - budget.joins;
    *work = work.saturating_sub(allowance - budget.work + looked + joined);
    drawn?;
    Ok(Bitmap {
        width,
        height,
        premultiplied: canvas.px,
        ..Bitmap::default()
    })
}
