mod bounds;
mod canvas;
mod color;
mod condition;
mod draw;
mod filter;
mod font;
mod foreign;
mod hair;
mod layer;
mod moment;
mod noise;
mod outline;
mod path;
mod pen;
mod picture;
mod scheme;
mod selector;
mod sine;
mod style;
mod tangent;
mod text;
mod timed;
mod track;
mod transform;
mod unread;
mod vars;
mod webfont;

pub(crate) use color::css as css_color;

use self::scheme::Scheme;
use self::selector::{Element, Matcher};
use self::transform::Space;
use super::curve::Figure;
use super::images::{Bitmap, ImageError};
use crate::fonts::{Face, FaceId, FamilyList, Fonts, EMBEDDED};
use crate::github::html::{self, Node, NodeId, Tree};
use crate::limits::{LimitError, Limits};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;
use tiny_skia::Transform;

const IMPORTANCE: [bool; 2] = [false, true];
pub(crate) const MAX_ELEMENTS: usize = 100_000;
pub(crate) const MAX_WORK: u64 = 1 << 28;
pub(crate) const MAX_VISITS: u64 = 1 << 17;
pub(crate) const LOOK_SHARE: u64 = 8;
const MAX_IMAGE_DEPTH: usize = 2;
const WIDEST_EMPTY: f32 = 8.0 * f32::EPSILON;
const MAX_CASCADE: usize = 1 << 20;
pub(crate) const BYTE_WORK: u64 = 16;

pub(super) fn icon(d: &str, place: Transform) -> Option<Figure> {
    path::parse(d)?.filled(place)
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
            (Some(w), None, None) => (w, 150.0),
            (None, Some(h), None) => (300.0, h),
            (None, None, Some(r)) => (avail, avail / r),
            (None, None, None) => (300.0, 150.0),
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
    let percent_of = match own.trim().ends_with('%') {
        true => frame?,
        false => 0.0,
    };
    style::length(own, 16.0, percent_of).filter(|v| *v >= 0.0)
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
        scheme: &Rc<Scheme>,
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
                let media = tree.attr(id, "media").unwrap_or_default();
                let held = scheme.matches(media);
                if held != Some(false) {
                    let unread = held.is_none().then_some("@media");
                    style::sheet(&css, unread, scheme, &mut sheet);
                }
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
            vars: custom,
            mut faces,
            fonts: font_rules,
            keyframes,
        } = sheet;
        let mut clock = moment::Clock::new(now);
        let targets = timed::apply(&mut tree, root, &ids, &timed, &mut clock);
        let styled = !rules.is_empty();
        let cost: usize = rules.iter().map(|rule| rule.selector.cost()).sum();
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
        let mut matcher = Matcher::default();
        let mut styles = HashMap::new();
        let mut missing = BTreeSet::new();
        let vars = vars::Vars::new();
        let mut scopes: HashMap<NodeId, Rc<vars::Scope>> = HashMap::new();
        let font = style::property("font").unwrap_or_default();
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
            let own = sheet.chain(inline.into_iter().flat_map(vars::declared));
            let scope = vars.scope(above, own);
            if let Some(scope) = &scope {
                scopes.insert(id, Rc::clone(scope));
            }
            let open: Vec<(u8, &str)> = match tree.node(id) {
                Node::Element { attrs, .. } => attrs
                    .iter()
                    .filter(|(_, value)| vars::has(value) && vars::valid(value))
                    .filter_map(|(name, value)| Some((style::presentation(name)?, value.as_str())))
                    .collect(),
                _ => Vec::new(),
            };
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
                style::declarations(css, style::Origin::Attribute, &mut decls);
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
            for prop in std::iter::once(font).chain(0..style::SLOTS as u8) {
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
                let value = vars.text(value, scope.as_ref());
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
                    vars: &vars,
                    scope: scope.as_ref(),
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
            let moved = has(&slots, "transform") || tree.attr(id, "transform").is_some();
            let mut own: Vec<(u8, u32)> =
                (0u8..).zip(slots).filter(|&(_, i)| i != u32::MAX).collect();
            let sides = if id == root { &[] } else { style::sides(tag) };
            let lost = own.iter().filter(|(_, i)| decls[*i as usize].missing);
            let lost = lost.map(|&(k, _)| style::name(k));
            missing.extend(lost.filter(|&name| match name {
                "background-color" => id == root,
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
        let left = work.checked_sub(clock.work() + vars.work());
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
            scheme: Rc::clone(scheme),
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
            .or_else(|| self.tree.attr(id, prop))
            .map(str::trim)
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
    let svg = Svg::parse(bytes, limits, work, moment::MOMENT, scheme)?;
    let (width, height) = place.target;
    limits.image_size(width, height)?;
    let allowance = (*work).min(MAX_WORK);
    let mut budget = canvas::Budget {
        work: allowance,
        bytes: limits.max_decoded_bytes,
        nodes: MAX_VISITS,
        looks: (allowance / LOOK_SHARE, MAX_VISITS / LOOK_SHARE),
    };
    let mut canvas = canvas::Canvas::reserve(width, height, &mut budget)?;
    let whole = [0.0, 0.0, width as f32, height as f32];
    let space = Space::of_image(Transform::identity().into(), whole, place.size);
    let drawn = draw::Renderer::new(&svg, fonts, limits, &mut budget, missing, 0).document(
        space,
        place.size,
        &mut canvas,
    );
    let looked = allowance / LOOK_SHARE - budget.looks.0;
    *work = work.saturating_sub(allowance - budget.work + looked);
    drawn?;
    Ok(Bitmap {
        width,
        height,
        premultiplied: canvas.px,
        ..Bitmap::default()
    })
}
