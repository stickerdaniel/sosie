use super::style::{self, Decl};
use crate::github::html::{Node, NodeId, Tree};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Element,
    Gaps,
    Inner,
    Nested,
    Root,
    Text,
}

pub(super) struct Unread {
    pub name: &'static str,
    scope: Scope,
    attribute: bool,
    idle: &'static [&'static str],
}

const fn styled(scope: Scope, name: &'static str) -> Unread {
    Unread {
        name,
        scope,
        attribute: false,
        idle: &[],
    }
}

const fn read(scope: Scope, name: &'static str, idle: &'static [&'static str]) -> Unread {
    Unread {
        name,
        scope,
        attribute: true,
        idle,
    }
}

use Scope::{Element, Gaps, Inner, Nested, Root, Text};

pub(super) const UNREAD: [Unread; 45] = [
    styled(Root, "background"),
    styled(Root, "background-image"),
    read(Text, "baseline-shift", &["baseline"]),
    styled(Root, "border"),
    styled(Root, "border-radius"),
    read(Element, "color-interpolation", &["srgb"]),
    styled(Inner, "d"),
    read(Text, "direction", &["ltr"]),
    styled(Text, "font"),
    styled(Text, "font-feature-settings"),
    styled(Text, "font-kerning"),
    styled(Text, "font-size-adjust"),
    read(Text, "font-stretch", &["100%"]),
    read(Text, "font-variant", &[]),
    styled(Text, "font-variant-caps"),
    styled(Text, "font-variant-ligatures"),
    styled(Text, "font-variant-numeric"),
    styled(Text, "font-variant-position"),
    styled(Text, "font-variation-settings"),
    read(Element, "image-rendering", &["optimizequality", "smooth"]),
    styled(Root, "margin"),
    styled(Element, "marker"),
    read(Element, "marker-end", &[]),
    read(Element, "marker-mid", &[]),
    read(Element, "marker-start", &[]),
    styled(Element, "mask-image"),
    Unread {
        idle: &["passthrough"],
        ..styled(Element, "mix-blend-mode")
    },
    styled(Element, "offset"),
    styled(Element, "offset-path"),
    styled(Element, "outline"),
    styled(Element, "outline-style"),
    read(Nested, "overflow", &["clip", "hidden", "scroll"]),
    styled(Root, "padding"),
    styled(Element, "rotate"),
    styled(Element, "scale"),
    read(Text, "text-decoration", &[]),
    styled(Text, "text-decoration-line"),
    styled(Text, "text-shadow"),
    styled(Text, "text-transform"),
    styled(Element, "translate"),
    read(Element, "vector-effect", &["non-scaling-size"]),
    styled(Gaps, "white-space"),
    read(Text, "word-spacing", &[]),
    read(Text, "writing-mode", &["horizontal-tb", "lr", "lr-tb"]),
    styled(Root, "zoom"),
];

const IDLE: [&str; 10] = [
    "auto",
    "inherit",
    "initial",
    "none",
    "normal",
    "nowrap",
    "revert",
    "revert-layer",
    "transparent",
    "unset",
];
const LENGTHS: [&str; 22] = [
    "cx",
    "cy",
    "dx",
    "dy",
    "height",
    "r",
    "rx",
    "ry",
    "startOffset",
    "textLength",
    "width",
    "x",
    "x1",
    "x2",
    "y",
    "y1",
    "y2",
    "font-size",
    "letter-spacing",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-width",
];
const UNITS: [&str; 13] = [
    "ch", "ex", "ic", "lh", "q", "rem", "rlh", "vb", "vh", "vi", "vmax", "vmin", "vw",
];
const FUNCTIONS: [&str; 5] = ["calc(", "clamp(", "max(", "min(", "var("];

impl Unread {
    fn changes(&self, value: &str) -> bool {
        let value = value.trim().to_ascii_lowercase();
        let zero = |v: &str| self.scope != Inner && style::length(v, 1.0, 1.0) == Some(0.0);
        let mut parts = value.split_ascii_whitespace();
        !self.idle.contains(&value.as_str()) && !parts.all(|v| zero(v) || IDLE.contains(&v))
    }
}

pub(super) fn property(name: &str) -> &str {
    let part = |of: &str| {
        name.strip_prefix(of)
            .is_some_and(|rest| rest.starts_with('-'))
    };
    let plain = ["collapse", "color", "image", "spacing", "width"];
    match name {
        _ if part("margin") => "margin",
        _ if part("padding") => "padding",
        _ if part("border") && name.ends_with("radius") => "border-radius",
        _ if part("border") && !plain.iter().any(|p| name.contains(p)) => "border",
        _ => name,
    }
}

pub(super) fn unit(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    let end = super::path::number_end(value.as_bytes());
    end > 0 && UNITS.contains(&&value[end..])
}

pub(super) fn function(value: &str) -> bool {
    FUNCTIONS.iter().any(|f| value.contains(f))
}

fn length(name: &str, value: &str) -> Option<&'static str> {
    let name = LENGTHS.into_iter().find(|g| *g == name)?;
    style::items(value).any(unit).then_some(name)
}

#[derive(Clone, Copy)]
struct Found {
    scope: Scope,
    names: [Option<&'static str>; 2],
}

pub(super) struct Sheet<'a> {
    pub tree: &'a Tree,
    pub root: NodeId,
    pub styles: &'a HashMap<NodeId, Vec<(u8, u32)>>,
    pub decls: &'a [Decl],
    pub faces: &'a HashSet<String>,
}

impl Sheet<'_> {
    pub fn left_out(&self, order: &[NodeId]) -> BTreeSet<&'static str> {
        let mut out = BTreeSet::new();
        let found: Vec<Found> = self
            .decls
            .iter()
            .map(|d| self.found(d.prop, &d.value))
            .collect();
        let mut texts: HashMap<NodeId, bool> = HashMap::new();
        for &id in order.iter().rev() {
            let children = self.tree.children(id).iter();
            let gaps = children.clone().filter_map(|k| texts.get(k)).copied();
            let mut below = gaps.reduce(|a, b| a | b);
            if matches!(self.tree.name(id), Some("text" | "textPath" | "tspan")) {
                let own = children.clone().any(|&k| match self.tree.node(k) {
                    Node::Text(t) => t.contains("  ") || t.starts_with([' ', '\n']),
                    _ => false,
                });
                below = Some(own | below.unwrap_or_default());
            }
            if let Some(gaps) = below {
                texts.insert(id, gaps);
            }
            self.element(id, below, &found, &mut out);
        }
        out
    }

    fn element(
        &self,
        id: NodeId,
        text: Option<bool>,
        found: &[Found],
        out: &mut BTreeSet<&'static str>,
    ) {
        let tag = self.tree.name(id).unwrap_or_default();
        let applies = |scope| match scope {
            Element => true,
            Gaps => text == Some(true),
            Inner => id != self.root,
            Nested => id != self.root && tag == "svg",
            Root => id == self.root,
            Text => text.is_some(),
        };
        let own = self.styles.get(&id).map_or(&[][..], Vec::as_slice);
        for &(_, i) in own {
            let Found { scope, names } = found[i as usize];
            out.extend(names.into_iter().flatten().filter(|_| applies(scope)));
        }
        let Node::Element { attrs, .. } = self.tree.node(id) else {
            return;
        };
        for (name, value) in attrs {
            out.extend(length(name, value));
            out.extend(attribute(tag, name, value, text == Some(true)));
            let Some(slot) = style::property(name) else {
                continue;
            };
            if own.iter().any(|o| o.0 == slot) {
                continue;
            }
            if style::unread(slot).is_none_or(|u| u.attribute) {
                let Found { scope, names } = self.found(slot, value);
                out.extend(names.into_iter().flatten().filter(|_| applies(scope)));
            }
        }
    }

    fn found(&self, slot: u8, value: &str) -> Found {
        if let Some(unread) = style::unread(slot) {
            return Found {
                scope: unread.scope,
                names: [unread.changes(value).then_some(unread.name), None],
            };
        }
        let name = style::name(slot);
        let animated = name.starts_with("animation");
        let function = || !animated && function(value);
        let lost = length(name, value)
            .or_else(|| (!style::COLORS.contains(&name) && function()).then_some(name))
            .filter(|name| !style::SIDES.contains(name));
        let families = name == "font-family" && !self.faces.is_empty();
        let own = families && value.split(',').any(|f| self.faces.contains(&family(f)));
        Found {
            scope: if families { Text } else { Element },
            names: [lost, own.then_some("@font-face")],
        }
    }
}

fn attribute(tag: &str, name: &str, value: &str, gaps: bool) -> Option<&'static str> {
    let text = matches!(tag, "text" | "tspan");
    match name {
        "textLength" if matches!(tag, "textPath" | "tspan") => Some("textLength"),
        "rotate" if text && value.contains(|c: char| ('1'..='9').contains(&c)) => Some("rotate"),
        "space" if value == "preserve" && gaps => Some("xml:space"),
        "systemLanguage" if !value.trim_start().starts_with("en") => Some("systemLanguage"),
        "requiredExtensions" if !value.trim().is_empty() => Some("requiredExtensions"),
        _ => None,
    }
}

const NEVER: [&str; 7] = [
    "print",
    "speech",
    "(prefers-reduced-motion:reduce)",
    "(prefers-contrast:more)",
    "(prefers-contrast:less)",
    "(forced-colors:active)",
    "(inverted-colors:inverted)",
];

const ALWAYS: &str = "(prefers-reduced-motion:no-preference)";

pub(super) enum Condition {
    Always,
    Never,
    Unread(&'static str),
}

pub(super) fn rule(prelude: &str) -> Condition {
    let name = prelude.split(['(', ' ', '\n', '\t', '\r']).next();
    let name = name.unwrap_or_default();
    let unread = match name.to_ascii_lowercase().as_str() {
        "@media" => {
            let query = |q: &str| -> String {
                let kept = q.chars().filter(|c| !c.is_ascii_whitespace());
                kept.collect::<String>().to_ascii_lowercase()
            };
            let never = |q: &str| NEVER.iter().any(|n| query(q).contains(n));
            let mut queries = prelude[name.len()..].split(',');
            if queries.clone().any(|q| query(q) == ALWAYS) {
                return Condition::Always;
            }
            (!queries.all(never)).then_some("@media")
        }
        "@supports" => Some("@supports"),
        "@layer" => Some("@layer"),
        "@container" => Some("@container"),
        "@scope" => Some("@scope"),
        _ => None,
    };
    unread.map_or(Condition::Never, Condition::Unread)
}

pub(super) fn embedded_face(css: &str) -> Option<String> {
    css.contains("data:").then_some(())?;
    let name = css.split(';').find_map(|d| {
        let (prop, value) = d.split_once(':')?;
        prop.trim()
            .eq_ignore_ascii_case("font-family")
            .then_some(value)
    })?;
    Some(family(name))
}

pub(super) fn family(s: &str) -> String {
    s.trim().trim_matches(['"', '\'']).to_ascii_lowercase()
}

const DYNAMIC: [&str; 7] = [
    "::", ":active", ":focus", ":hover", ":target", ":visited", ":link",
];

pub(super) fn subject(selector: &str) -> Option<&str> {
    let last = selector
        .trim()
        .rsplit(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
        .next()?;
    let dynamic = !selector.contains(":not(") && DYNAMIC.iter().any(|d| selector.contains(d));
    (!dynamic).then(|| last.split([':', '[']).next().unwrap_or_default())
}
