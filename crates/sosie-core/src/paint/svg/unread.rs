use super::condition;
use super::length::{self, Scale};
use super::motion;
use super::scheme::Scheme;
use super::style::{self, Decl};
use super::syntax;
use super::transform::{self, Unusable};
use crate::github::html::{Node, NodeId, Tree};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Element,
    Inner,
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

use Scope::{Element, Inner, Root, Text};

pub(super) const UNREAD: [Unread; 37] = [
    styled(Root, "background"),
    styled(Root, "background-image"),
    read(Text, "baseline-shift", &["baseline"]),
    styled(Root, "border"),
    styled(Root, "border-radius"),
    read(Element, "color-interpolation", &["srgb"]),
    styled(Inner, "d"),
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
    styled(Element, "mask-image"),
    Unread {
        idle: &["passthrough"],
        ..styled(Element, "mix-blend-mode")
    },
    styled(Element, "offset"),
    styled(Element, "outline"),
    styled(Element, "outline-style"),
    styled(Root, "padding"),
    styled(Element, "rotate"),
    styled(Element, "scale"),
    read(Text, "text-decoration", &[]),
    styled(Text, "text-decoration-line"),
    styled(Text, "text-shadow"),
    styled(Text, "text-transform"),
    styled(Element, "translate"),
    read(Element, "vector-effect", &["non-scaling-size"]),
    read(Text, "word-spacing", &[]),
    read(Text, "writing-mode", &["horizontal-tb", "lr", "lr-tb"]),
    Unread {
        idle: &["1", "100%"],
        ..styled(Root, "zoom")
    },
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
const DIGITS: [&str; 2] = ["lining-nums", "tabular-nums"];
pub(super) const LENGTHS: [&str; 25] = [
    "cx",
    "cy",
    "dx",
    "dy",
    "fr",
    "fx",
    "fy",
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
const FUNCTIONS: [&str; 7] = ["abs(", "calc(", "clamp(", "env(", "max(", "min(", "var("];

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

pub(super) fn is_css(attribute: &str) -> bool {
    let unread = UNREAD.iter().any(|u| u.attribute && u.name == attribute);
    let read = LENGTHS.contains(&attribute) || style::presentation(attribute).is_some();
    attribute == "style" || unread || read
}

pub(super) fn function(value: &str) -> bool {
    FUNCTIONS.iter().any(|f| value.contains(f))
}

fn lost<T>(read: Result<T, Unusable>) -> bool {
    matches!(read, Err(Unusable::Unsupported))
}

pub(super) fn length(name: &str, value: &str) -> Option<&'static str> {
    let name = LENGTHS.into_iter().find(|g| *g == name)?;
    let scale = match name.starts_with("stroke") {
        true => Scale::ANY,
        false => Scale::SIDE,
    };
    let unread = |value: &str| lost(length::read(value, &scale));
    let lost = match name {
        "stroke-dasharray" => lost(style::dashes(value, &scale)),
        _ => unread(value) || style::items(value).any(unread),
    };
    lost.then_some(name)
}

pub(super) fn settled(name: &'static str, value: &str) -> Option<&'static str> {
    match name {
        "transform" => lost(transform::list(value, &Scale::FIXED)).then_some(name),
        "transform-origin" => lost(transform::place(value, true, &Scale::FIXED)).then_some(name),
        "offset-anchor" => lost(motion::anchor(value, &Scale::FIXED)).then_some(name),
        "offset-distance" => lost(transform::distance(value, &Scale::FIXED)).then_some(name),
        _ => length(name, value),
    }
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
    pub own_fonts: bool,
    pub has_ratio: bool,
}

impl Sheet<'_> {
    pub fn left_out(&self, order: &[NodeId]) -> BTreeSet<&'static str> {
        let mut out = BTreeSet::new();
        let found: Vec<Found> = self
            .decls
            .iter()
            .map(|d| self.found(d.prop, &d.value))
            .collect();
        let mut texts: HashSet<NodeId> = HashSet::new();
        for &id in order.iter().rev() {
            let own = matches!(self.tree.name(id), Some("text" | "textPath" | "tspan"));
            let text = own || self.tree.children(id).iter().any(|k| texts.contains(k));
            if text {
                texts.insert(id);
            }
            self.element(id, text, &found, &mut out);
        }
        out
    }

    fn element(&self, id: NodeId, text: bool, found: &[Found], out: &mut BTreeSet<&'static str>) {
        let tag = self.tree.name(id).unwrap_or_default();
        let applies = |scope| match scope {
            Element => true,
            Inner => id != self.root,
            Root => id == self.root,
            Text => text,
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
            out.extend(attribute(tag, name, value));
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

    fn is_idle(&self, name: &str, value: &str) -> bool {
        let digits = |v: &str| DIGITS.iter().any(|d| v.eq_ignore_ascii_case(d));
        match name {
            "font-variant" | "font-variant-numeric" => {
                !self.own_fonts && value.split_ascii_whitespace().all(digits)
            }
            "zoom" => self.has_ratio,
            _ => false,
        }
    }

    fn found(&self, slot: u8, value: &str) -> Found {
        if let Some(unread) = style::unread(slot) {
            let changes = unread.changes(value) && !self.is_idle(unread.name, value);
            return Found {
                scope: unread.scope,
                names: [changes.then_some(unread.name), None],
            };
        }
        let name = style::name(slot);
        let read = match name {
            "clip-path" | "line-height" | "transform" => true,
            "transform-origin" => !lost(transform::place(value, true, &Scale::ANY)),
            _ if name.starts_with("offset-") => true,
            _ if style::SIDES.contains(&name) || style::COLORS.contains(&name) => true,
            _ if style::OPACITIES.contains(&name) => !lost(style::alpha(value)),
            _ if LENGTHS.contains(&name) => length(name, value).is_none(),
            "white-space" => IDLE.contains(&value) || style::gaps(value).is_some(),
            _ => name.starts_with("animation") || !function(value),
        };
        let lost = (!read).then_some(name);
        let families = name == "font-family" && !self.faces.is_empty();
        let own = families && value.split(',').any(|f| self.faces.contains(&family(f)));
        Found {
            scope: match families || name == "white-space" {
                true => Text,
                false => Element,
            },
            names: [lost, own.then_some("@font-face")],
        }
    }
}

fn attribute(tag: &str, name: &str, value: &str) -> Option<&'static str> {
    let text = matches!(tag, "text" | "tspan");
    match name {
        "textLength" if matches!(tag, "textPath" | "tspan") => Some("textLength"),
        "rotate" if text && value.contains(|c: char| ('1'..='9').contains(&c)) => Some("rotate"),
        "systemLanguage" if !value.trim_start().starts_with("en") => Some("systemLanguage"),
        "requiredExtensions" if !value.trim().is_empty() => Some("requiredExtensions"),
        _ => None,
    }
}

pub(super) enum Condition {
    Always,
    Never,
    Unread(&'static str),
}

pub(super) fn rule(prelude: &str, scheme: &Scheme) -> Condition {
    let name = prelude.split(['(', ' ', '\n', '\t', '\r']).next();
    let name = name.unwrap_or_default();
    let unread = match name.to_ascii_lowercase().as_str() {
        "@media" => match scheme.matches(&prelude[name.len()..]) {
            Some(true) => return Condition::Always,
            Some(false) => return Condition::Never,
            None => Some("@media"),
        },
        "@supports" => match condition::holds(&prelude[name.len()..], &supported) {
            Some(true) => return Condition::Always,
            Some(false) => return Condition::Never,
            None => Some("@supports"),
        },
        "@layer" => Some("@layer"),
        "@container" => Some("@container"),
        "@scope" => Some("@scope"),
        _ => None,
    };
    unread.map_or(Condition::Never, Condition::Unread)
}

fn supported(function: &str, inner: &str) -> Option<bool> {
    match function.to_ascii_lowercase().as_str() {
        "" => {
            let (name, value) = inner.split_once(':').unwrap_or_default();
            style::supports(name.trim(), value)
        }
        "font-format" | "font-tech" | "selector" => None,
        _ => Some(false),
    }
}

pub(super) fn embedded_face(css: &str) -> Option<String> {
    css.contains("data:").then_some(())?;
    let name = syntax::items(css, false).find_map(|d| {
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

const DYNAMIC: [&str; 16] = [
    "::-webkit-",
    "::after",
    "::backdrop",
    "::before",
    "::file-selector-button",
    "::first-letter",
    "::first-line",
    "::marker",
    "::placeholder",
    "::selection",
    ":active",
    ":focus",
    ":hover",
    ":link",
    ":target",
    ":visited",
];

pub(super) fn subject(selector: &str) -> Option<&str> {
    let last = selector
        .trim()
        .rsplit(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
        .next()?;
    let dynamic = !selector.contains(":not(") && DYNAMIC.iter().any(|d| selector.contains(d));
    (!dynamic).then(|| last.split([':', '[']).next().unwrap_or_default())
}
