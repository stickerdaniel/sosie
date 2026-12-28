use super::color::{self, Read};
use super::transform::{self, Unusable};
use super::unread::{self, Condition, UNREAD};
use super::{moment, vars, webfont};
use crate::color::Rgba;
use crate::fonts::FamilyList;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use tiny_skia::{FillRule, LineCap, LineJoin, Transform};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Paint {
    None,
    Color(Rgba),
    Current,
    Server(Rc<str>, Option<Rgba>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Baseline {
    Auto,
    Alphabetic,
    Central,
    Hanging,
    Mathematical,
    Middle,
    Over,
    Under,
}

impl Baseline {
    pub fn dominant(v: &str) -> Option<Self> {
        Some(match v {
            "auto" | "initial" => Baseline::Auto,
            "alphabetic" | "use-script" => Baseline::Alphabetic,
            "central" => Baseline::Central,
            "hanging" => Baseline::Hanging,
            "mathematical" => Baseline::Mathematical,
            "middle" => Baseline::Middle,
            "text-before-edge" => Baseline::Over,
            "ideographic" | "text-after-edge" => Baseline::Under,
            _ => return None,
        })
    }

    pub fn alignment(v: &str) -> Option<Self> {
        match v {
            "before-edge" => Some(Baseline::Over),
            "after-edge" => Some(Baseline::Under),
            "auto" | "initial" | "use-script" => None,
            _ => Baseline::dominant(v),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Basis {
    Keyword(usize),
    Relative,
    Absolute,
}

const MEDIUM: usize = 3;
const SIZE_KEYWORDS: [(&str, f32, f32); 8] = [
    ("xx-small", 9.0, 9.0),
    ("x-small", 10.0, 10.0),
    ("small", 13.0, 12.0),
    ("medium", 16.0, 13.0),
    ("large", 18.0, 16.0),
    ("x-large", 24.0, 20.0),
    ("xx-large", 32.0, 26.0),
    ("xxx-large", 48.0, 39.0),
];
const MONO_SCALE: f32 = 13.0 / 16.0;

fn mono(family: &str) -> bool {
    family.eq_ignore_ascii_case("monospace")
}

pub(super) fn medium(family: Option<&str>) -> f32 {
    let (_, usual, narrow) = SIZE_KEYWORDS[MEDIUM];
    if family.is_some_and(|f| mono(f.trim())) {
        narrow
    } else {
        usual
    }
}

#[derive(Clone, Debug)]
pub(super) struct Style {
    pub fill: Paint,
    pub fill_opacity: f32,
    pub fill_rule: FillRule,
    pub stroke: Paint,
    pub stroke_opacity: f32,
    pub stroke_width: f32,
    pub stroke_first: bool,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter: f32,
    pub dash: Rc<[f32]>,
    pub dash_offset: f32,
    pub color: Rgba,
    pub visible: bool,
    pub clip_rule: FillRule,
    pub family: Rc<FamilyList>,
    pub names: Rc<str>,
    pub mono: bool,
    pub size: f32,
    pub basis: Basis,
    pub weight: u16,
    pub spacing: f32,
    pub italic: bool,
    pub anchor: Anchor,
    pub dominant: Baseline,
    pub baseline: Baseline,
    pub crisp: bool,
    pub geometric: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            fill: Paint::Color(Rgba::BLACK),
            fill_opacity: 1.0,
            fill_rule: FillRule::Winding,
            stroke: Paint::None,
            stroke_opacity: 1.0,
            stroke_width: 1.0,
            stroke_first: false,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter: 4.0,
            dash: Rc::default(),
            dash_offset: 0.0,
            color: Rgba::BLACK,
            visible: true,
            clip_rule: FillRule::Winding,
            family: Rc::new(FamilyList::parse("")),
            names: "".into(),
            mono: false,
            size: 16.0,
            basis: Basis::Keyword(MEDIUM),
            weight: 400,
            spacing: 0.0,
            italic: false,
            anchor: Anchor::Start,
            dominant: Baseline::Auto,
            baseline: Baseline::Auto,
            crisp: false,
            geometric: false,
        }
    }
}

impl Style {
    pub fn cascade<'v>(&self, value: impl Fn(&str) -> Option<&'v str>) -> Style {
        let mut s = self.clone();
        if let Some(c) = value("color").and_then(color::css) {
            s.color = c;
        }
        if let Some(p) = value("fill").and_then(paint) {
            s.fill = p;
        }
        if let Some(p) = value("stroke").and_then(paint) {
            s.stroke = p;
        }
        if let Some(v) = value("fill-opacity").and_then(opacity) {
            s.fill_opacity = v;
        }
        if let Some(v) = value("stroke-opacity").and_then(opacity) {
            s.stroke_opacity = v;
        }
        if let Some(r) = value("fill-rule").and_then(rule) {
            s.fill_rule = r;
        }
        if let Some(r) = value("clip-rule").and_then(rule) {
            s.clip_rule = r;
        }
        let kept = |f: &&str| matches!(*f, "inherit" | "unset");
        if let Some(f) = value("font-family").filter(|f| !kept(f)) {
            s.family = Rc::new(FamilyList::parse(f));
            s.names = f.into();
            s.mono = mono(f);
        }
        if let Some((size, basis)) = value("font-size").and_then(|v| self.font_size(v)) {
            (s.size, s.basis) = (size, basis);
        }
        s.size = match s.basis {
            Basis::Keyword(k) if s.mono => SIZE_KEYWORDS[k].2,
            Basis::Keyword(k) => SIZE_KEYWORDS[k].1,
            Basis::Relative if s.mono && !self.mono => s.size * MONO_SCALE,
            Basis::Relative if self.mono && !s.mono => s.size / MONO_SCALE,
            _ => s.size,
        };
        if let Some(v) = value("letter-spacing") {
            let normal = matches!(v, "normal" | "initial");
            let length = length(v, s.size, 0.0).filter(|_| !v.ends_with('%'));
            s.spacing = length.unwrap_or(if normal { 0.0 } else { s.spacing });
        }
        if let Some(v) = value("stroke-width").and_then(|v| length(v, s.size, 0.0)) {
            s.stroke_width = v.max(0.0);
        }
        if let Some(first) = value("paint-order").and_then(stroke_first) {
            s.stroke_first = first;
        }
        if let Some(v) = value("stroke-miterlimit").and_then(number) {
            s.miter = v.max(1.0);
        }
        if let Some(v) = value("stroke-dashoffset").and_then(|v| length(v, s.size, 0.0)) {
            s.dash_offset = v;
        }
        if let Some(v) = value("stroke-dasharray").filter(|v| !kept(v)) {
            s.dash = numbers(v)
                .filter(|d| d.iter().all(|&x| x >= 0.0))
                .unwrap_or_default()
                .into();
        }
        s.cap = match value("stroke-linecap") {
            Some("round") => LineCap::Round,
            Some("square") => LineCap::Square,
            Some("butt") => LineCap::Butt,
            _ => s.cap,
        };
        s.join = match value("stroke-linejoin") {
            Some("round") => LineJoin::Round,
            Some("bevel") => LineJoin::Bevel,
            Some("miter") => LineJoin::Miter,
            _ => s.join,
        };
        s.visible = match value("visibility") {
            Some("hidden" | "collapse") => false,
            Some("visible") => true,
            _ => s.visible,
        };
        s.weight = match value("font-weight") {
            Some("normal") => 400,
            Some("bold") => 700,
            Some("bolder") => {
                if s.weight < 600 {
                    700
                } else {
                    900
                }
            }
            Some("lighter") => {
                if s.weight > 500 {
                    400
                } else {
                    100
                }
            }
            Some(v) => v
                .parse::<u16>()
                .ok()
                .filter(|w| (1..=1000).contains(w))
                .unwrap_or(s.weight),
            None => s.weight,
        };
        s.italic = match value("font-style") {
            Some("italic" | "oblique") => true,
            Some("normal") => false,
            _ => s.italic,
        };
        s.anchor = match value("text-anchor") {
            Some("middle") => Anchor::Middle,
            Some("end") => Anchor::End,
            Some("start") => Anchor::Start,
            _ => s.anchor,
        };
        if let Some(b) = value("dominant-baseline").and_then(Baseline::dominant) {
            s.dominant = b;
        }
        let own = value("alignment-baseline").and_then(Baseline::alignment);
        s.baseline = own.unwrap_or(s.dominant);
        s.crisp = match value("shape-rendering") {
            Some("crispEdges" | "optimizeSpeed") => true,
            Some("auto" | "geometricPrecision") => false,
            _ => s.crisp,
        };
        s.geometric = match value("text-rendering") {
            Some("geometricPrecision") => true,
            Some("auto" | "optimizeSpeed" | "optimizeLegibility") => false,
            _ => s.geometric,
        };
        s
    }

    fn font_size(&self, v: &str) -> Option<(f32, Basis)> {
        let v = v.to_ascii_lowercase();
        let name = if v == "initial" { "medium" } else { &v };
        if let Some(k) = SIZE_KEYWORDS.iter().position(|s| s.0 == name) {
            return Some((self.size, Basis::Keyword(k)));
        }
        let inherited = match self.basis {
            Basis::Absolute => Basis::Absolute,
            _ => Basis::Relative,
        };
        match name {
            "smaller" => return Some((self.size / 1.2, inherited)),
            "larger" => return Some((self.size * 1.2, inherited)),
            _ => {}
        }
        let size = length(&v, self.size, self.size).filter(|size| *size >= 0.0)?;
        let relative = ["em", "ex", "%"].iter().any(|unit| v.ends_with(unit));
        Some((size, if relative { inherited } else { Basis::Absolute }))
    }
}

fn stroke_first(v: &str) -> Option<bool> {
    let names: Vec<&str> = v.split_ascii_whitespace().collect();
    let place = |name: &str| names.iter().position(|n| n.eq_ignore_ascii_case(name));
    if let ([_], Some(_)) = (&names[..], place("normal")) {
        return Some(false);
    }
    let [fill, stroke, markers] = ["fill", "stroke", "markers"].map(place);
    let known = [fill, stroke, markers].into_iter().flatten().count();
    let first = stroke.is_some_and(|stroke| fill.is_none_or(|fill| stroke < fill));
    (known > 0 && known == names.len()).then_some(first)
}

const PROPERTIES: [&str; 58] = [
    "alignment-baseline",
    "animation",
    "animation-composition",
    "animation-delay",
    "animation-direction",
    "animation-duration",
    "animation-fill-mode",
    "animation-iteration-count",
    "animation-name",
    "animation-play-state",
    "animation-timeline",
    "animation-timing-function",
    "background-color",
    "clip-path",
    "clip-rule",
    "color",
    "color-interpolation-filters",
    "cx",
    "cy",
    "display",
    "dominant-baseline",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "height",
    "letter-spacing",
    "mask",
    "mask-type",
    "opacity",
    "paint-order",
    "r",
    "rx",
    "ry",
    "shape-rendering",
    "stop-color",
    "stop-opacity",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "text-anchor",
    "text-rendering",
    "transform",
    "transform-box",
    "transform-origin",
    "visibility",
    "width",
    "x",
    "y",
];

pub(super) const SIDES: [&str; 9] = ["cx", "cy", "height", "r", "rx", "ry", "width", "x", "y"];

pub(super) fn sides(tag: &str) -> &'static [&'static str] {
    match tag {
        "circle" => &["cx", "cy", "r"],
        "ellipse" => &["cx", "cy", "rx", "ry"],
        "foreignObject" | "image" => &["height", "width", "x", "y"],
        "rect" => &["height", "rx", "ry", "width", "x", "y"],
        "svg" => &["height", "width"],
        "use" => &["x", "y"],
        _ => &[],
    }
}

pub(super) const SLOTS: usize = PROPERTIES.len() + UNREAD.len();

pub(super) struct Decl {
    pub prop: u8,
    pub value: String,
    pub missing: bool,
    pub open: bool,
}

impl Decl {
    pub fn new(prop: u8, value: String) -> Decl {
        Decl {
            prop,
            value,
            missing: false,
            open: false,
        }
    }
}

pub(super) fn property(name: &str) -> Option<u8> {
    let name = unread::property(name);
    let unread = || UNREAD.iter().position(|u| u.name == name);
    let read = PROPERTIES.iter().position(|p| *p == name);
    let slot = read.or_else(|| unread().map(|k| PROPERTIES.len() + k));
    slot.map(|k| k as u8)
}

pub(super) fn name(slot: u8) -> &'static str {
    let slot = usize::from(slot);
    match slot.checked_sub(PROPERTIES.len()) {
        Some(k) => UNREAD[k].name,
        None => PROPERTIES[slot],
    }
}

pub(super) fn presentation(name: &str) -> Option<u8> {
    let sheet = name.starts_with("animation") || name.starts_with("transform");
    let sheet = sheet || SIDES.contains(&name) || name == "background-color";
    let read = PROPERTIES.contains(&name) && !sheet;
    property(name).filter(|_| read)
}

pub(super) fn longhands(slot: u8) -> Range<u8> {
    let start = slot + 1;
    let after = PROPERTIES.iter().skip(start.into());
    let own = after.take_while(|p| p.starts_with("animation-")).count();
    let short = PROPERTIES.get(usize::from(slot)) == Some(&"animation");
    start..start + if short { own as u8 } else { 0 }
}

pub(super) fn unread(slot: u8) -> Option<&'static unread::Unread> {
    UNREAD.get(usize::from(slot).checked_sub(PROPERTIES.len())?)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Origin {
    Attribute,
    Sheet,
}

pub(super) fn declarations(css: &str, origin: Origin, out: &mut Vec<Decl>) {
    let start = out.len();
    for d in css.split(';') {
        let Some((prop, value)) = d.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let value = value.strip_suffix("!important").unwrap_or(value).trim();
        let prop = prop.trim().to_ascii_lowercase();
        let (prop, value) = match prop.as_str() {
            "background" => background(value),
            prop => (prop, value),
        };
        let Some(k) = property(prop) else {
            continue;
        };
        let value = match (name(k), value) {
            ("stroke", "initial") => "none",
            ("color" | "fill" | "stop-color", "initial") => "black",
            _ => value,
        };
        let support = support(name(k), value, origin);
        if support != Support::Invalid && !longhands(k).is_empty() {
            let later = out.split_off(start).into_iter();
            out.extend(later.filter(|d| !longhands(k).contains(&d.prop)));
        }
        let decl = Decl {
            missing: support == Support::Missing,
            open: vars::has(value),
            ..Decl::new(k, value.to_string())
        };
        match out[start..].iter_mut().find(|d| d.prop == k) {
            _ if support == Support::Invalid => {}
            Some(slot) if decl.missing => slot.missing = true,
            Some(slot) => *slot = decl,
            None => out.push(decl),
        }
    }
}

pub(super) fn declaration(slot: u8, value: &str, origin: Origin, out: &mut Vec<Decl>) {
    let name = match name(slot) {
        "background-color" => "background",
        name => name,
    };
    declarations(&format!("{name}:{value}"), origin, out);
}

fn background(value: &str) -> (&'static str, &str) {
    if value.eq_ignore_ascii_case("none") {
        return ("background-color", "transparent");
    }
    let current = value.eq_ignore_ascii_case("currentcolor");
    match color::read(value) {
        Read::Invalid if !current => ("background", value),
        _ => ("background-color", value),
    }
}

pub(super) struct Selector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    root: bool,
    pub specificity: u32,
    pub unread: Option<&'static str>,
}

impl Selector {
    pub fn matches(
        &self,
        tag: &str,
        id: Option<&str>,
        classes: &HashSet<&str>,
        root: bool,
    ) -> bool {
        (root || !self.root)
            && self.tag.as_deref().is_none_or(|t| t == tag)
            && self.id.as_deref().is_none_or(|i| Some(i) == id)
            && self.classes.iter().all(|c| classes.contains(c.as_str()))
    }

    pub fn cost(&self) -> usize {
        1 + self.classes.len()
    }
}

fn selector(s: &str) -> Option<Selector> {
    let s = s.trim();
    simple(s).or_else(|| {
        Some(Selector {
            unread: Some("selector"),
            ..simple(unread::subject(s)?)?
        })
    })
}

fn simple(s: &str) -> Option<Selector> {
    let (before, after) = s.split_once(":root").unwrap_or((s, ""));
    let root = before.len() + after.len() < s.len();
    if !after.is_empty() && !after.starts_with(['.', '#']) {
        return None;
    }
    let s = &[before, after].concat();
    let start = s.find(['.', '#']).unwrap_or(s.len());
    let tag = &s[..start];
    if !tag
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '*')
    {
        return None;
    }
    let mut sel = Selector {
        tag: (!tag.is_empty() && tag != "*").then(|| tag.to_string()),
        id: None,
        classes: Vec::new(),
        root,
        specificity: u32::from(!tag.is_empty() && tag != "*") + (u32::from(root) << 8),
        unread: None,
    };
    let mut rest = &s[start..];
    while let Some(kind) = rest.chars().next() {
        let body = &rest[1..];
        let end = body.find(['.', '#']).unwrap_or(body.len());
        let name = &body[..end];
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return None;
        }
        if kind == '#' {
            sel.id = Some(name.to_string());
            sel.specificity += 1 << 16;
        } else {
            sel.classes.push(name.to_string());
            sel.specificity += 1 << 8;
        }
        rest = &body[end..];
    }
    Some(sel)
}

pub(super) struct Rule {
    pub selector: Selector,
    pub order: usize,
    pub decls: Range<usize>,
    pub vars: Range<usize>,
}

const MAX_RULE_DEPTH: usize = 4;

#[derive(Default)]
pub(super) struct Sheet {
    pub rules: Vec<Rule>,
    pub decls: Vec<Decl>,
    pub vars: Vec<(String, String)>,
    pub faces: HashSet<String>,
    pub fonts: Vec<(String, String)>,
    pub keyframes: moment::Rules,
}

pub(super) fn sheet(css: &str, out: &mut Sheet) {
    let mut text = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        text.push_str(&rest[..at]);
        rest = rest[at + 2..]
            .find("*/")
            .map_or("", |end| &rest[at + 2 + end + 2..]);
    }
    text.push_str(rest);
    blocks(&text, None, 0, out);
}

fn blocks(css: &str, unread: Option<&'static str>, level: usize, out: &mut Sheet) {
    let mut rest = css;
    while let Some(open) = rest.find('{') {
        let prelude = rest[..open].trim();
        let mut depth = 0usize;
        let mut close = None;
        for (i, c) in rest[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else { break };
        let body = &rest[open + 1..close];
        if prelude.starts_with("@font-face") {
            match unread::embedded_face(body) {
                Some(name) if out.fonts.len() < webfont::MAX_FONTS => {
                    out.fonts.push((name, body.to_string()));
                }
                name => out.faces.extend(name),
            }
        } else if let Some(name) = moment::keyframes_name(prelude) {
            moment::keyframes(name, body, unread, &mut out.decls, &mut out.keyframes);
        } else if prelude.starts_with('@') {
            let inner = match unread::rule(prelude) {
                Condition::Always => Some(unread),
                Condition::Never => None,
                Condition::Unread(rule) => Some(Some(rule)),
            };
            if let Some(unread) = inner.filter(|_| level < MAX_RULE_DEPTH) {
                blocks(body, unread, level + 1, out);
            }
        } else {
            let (start, first) = (out.decls.len(), out.vars.len());
            declarations(body, Origin::Sheet, &mut out.decls);
            let own = vars::declared(body);
            out.vars
                .extend(own.map(|(name, value)| (name.to_string(), value.to_string())));
            for mut selector in prelude.split(',').filter_map(selector) {
                selector.unread = unread.or(selector.unread);
                out.rules.push(Rule {
                    selector,
                    order: out.rules.len(),
                    decls: start..out.decls.len(),
                    vars: first..out.vars.len(),
                });
            }
        }
        rest = &rest[close + 1..];
    }
}

pub(super) fn number(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

pub(super) fn opacity(s: &str) -> Option<f32> {
    let s = s.trim();
    let v = match s.strip_suffix('%') {
        Some(p) => number(p)? / 100.0,
        None => number(s)?,
    };
    Some(v.clamp(0.0, 1.0))
}

pub(super) fn length(s: &str, em: f32, percent_of: f32) -> Option<f32> {
    let s = s.trim();
    let split = super::path::number_end(s.as_bytes());
    let v = number(&s[..split])?;
    let unit = match s[split..].to_ascii_lowercase().as_str() {
        "" | "px" => 1.0,
        "%" => percent_of / 100.0,
        "em" => em,
        "ex" => em / 2.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    };
    Some(v * unit)
}

pub(super) fn numbers(s: &str) -> Option<Vec<f32>> {
    s.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|p| !p.is_empty())
        .map(number)
        .collect()
}

fn rule(s: &str) -> Option<FillRule> {
    match s {
        "nonzero" => Some(FillRule::Winding),
        "evenodd" => Some(FillRule::EvenOdd),
        _ => None,
    }
}

pub(super) fn url(s: &str) -> Option<(&str, &str)> {
    let s = s.trim().strip_prefix("url(")?;
    let close = s.find(')')?;
    let id = s[..close]
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .strip_prefix('#')?;
    Some((id, s[close + 1..].trim()))
}

fn paint(s: &str) -> Option<Paint> {
    match s.trim() {
        "none" => Some(Paint::None),
        v if v.eq_ignore_ascii_case("currentcolor") => Some(Paint::Current),
        v if v.starts_with("url(") => {
            let (id, fallback) = url(v)?;
            Some(Paint::Server(id.into(), color::css(fallback)))
        }
        v => color::css(v).map(Paint::Color),
    }
}

pub(super) const COLORS: [&str; 5] = ["background-color", "color", "fill", "stop-color", "stroke"];
const PAINTS: [&str; 3] = ["context-fill", "context-stroke", "none"];
const KEYWORDS: [&str; 5] = ["currentcolor", "inherit", "revert", "revert-layer", "unset"];

#[derive(PartialEq)]
enum Support {
    Drawn,
    Missing,
    Invalid,
}

fn support(prop: &str, value: &str, origin: Origin) -> Support {
    if vars::has(value) {
        return if vars::valid(value) {
            Support::Drawn
        } else {
            Support::Invalid
        };
    }
    let value = value.to_ascii_lowercase();
    let paint = PAINTS.contains(&value.as_str()) || value.starts_with("url(");
    if paint && matches!(prop, "background-color" | "color" | "stop-color") {
        return Support::Invalid;
    }
    let color = match value.strip_prefix("url(").and_then(|v| v.split_once(')')) {
        Some((_, fallback)) if fallback.trim().is_empty() => return Support::Drawn,
        Some((_, fallback)) => fallback.trim(),
        None => value.as_str(),
    };
    let usable = |unusable: Option<Unusable>| match unusable {
        None => Support::Drawn,
        Some(Unusable::Invalid) => Support::Invalid,
        Some(Unusable::Unsupported) => Support::Missing,
    };
    match prop {
        "transform" => return usable(transform::css(&value).err()),
        "transform-origin" => return usable(transform::origin(&value, false).err()),
        _ if SIDES.contains(&prop) => return side(prop, &value, origin),
        _ if prop.starts_with("animation") => {
            let valid = moment::valid(prop, &value);
            return if valid {
                Support::Drawn
            } else {
                Support::Invalid
            };
        }
        "transform-box" => {
            return match value.as_str() {
                "fill-box" | "view-box" | "initial" | "unset" => Support::Drawn,
                "border-box" | "content-box" | "stroke-box" => Support::Missing,
                _ => Support::Invalid,
            }
        }
        _ => {}
    }
    let keyword = KEYWORDS.contains(&color) || PAINTS.contains(&color);
    if !COLORS.contains(&prop) || keyword {
        return Support::Drawn;
    }
    match color::read(color) {
        Read::Color(_) => Support::Drawn,
        Read::Unsupported => Support::Missing,
        Read::Invalid => Support::Invalid,
    }
}

fn side(prop: &str, value: &str, origin: Origin) -> Support {
    let size = matches!(prop, "height" | "width");
    let radius = matches!(prop, "rx" | "ry");
    let keyword = match value {
        "auto" => Some(size || radius),
        "initial" | "revert" | "revert-layer" | "unset" => Some(true),
        _ => None,
    };
    let unread = match value {
        "inherit" => true,
        "-webkit-fill-available" | "fit-content" | "max-content" | "min-content" | "stretch" => {
            size
        }
        _ => unread::function(value) || unread::unit(value),
    };
    let plain = !size || origin == Origin::Attribute;
    let positive = size || radius || prop == "r";
    let split = super::path::number_end(value.as_bytes());
    let valid = |v: f32| (v >= 0.0 || !positive) && (plain || v == 0.0 || split < value.len());
    let known = length(value, 1.0, 100.0).is_some_and(valid);
    match keyword {
        Some(true) => Support::Drawn,
        None if unread => Support::Missing,
        None if known => Support::Drawn,
        _ => Support::Invalid,
    }
}

pub(super) fn missing_colors<'v>(
    value: impl Fn(&str) -> Option<&'v str>,
) -> impl Iterator<Item = &'static str> {
    let missing = move |prop: &&str| {
        value(prop).is_some_and(|v| support(prop, v.trim(), Origin::Attribute) == Support::Missing)
    };
    COLORS.into_iter().filter(missing)
}

pub(super) fn functions(s: &str) -> impl Iterator<Item = (&str, Vec<f32>)> {
    let mut rest = s.trim();
    std::iter::from_fn(move || {
        let open = rest.find('(')?;
        let name = rest[..open].trim_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        let close = open + rest[open..].find(')')?;
        let args = numbers(&rest[open + 1..close]).unwrap_or_default();
        rest = &rest[close + 1..];
        Some((name, args))
    })
}

pub(super) fn transform(s: &str) -> Transform {
    let mut t = Transform::identity();
    for (name, args) in functions(s) {
        let a = |i: usize| args.get(i).copied();
        let step = match (name, args.len()) {
            ("matrix", 6) => Some(Transform::from_row(
                args[0], args[1], args[2], args[3], args[4], args[5],
            )),
            ("translate", 1 | 2) => Some(Transform::from_translate(args[0], a(1).unwrap_or(0.0))),
            ("scale", 1 | 2) => Some(Transform::from_scale(args[0], a(1).unwrap_or(args[0]))),
            ("rotate", 1) => Some(rotate(args[0])),
            ("rotate", 3) => Some(
                Transform::from_translate(args[1], args[2])
                    .pre_concat(rotate(args[0]))
                    .pre_concat(Transform::from_translate(-args[1], -args[2])),
            ),
            ("skewX", 1) => Some(Transform::from_skew(slope(args[0]), 0.0)),
            ("skewY", 1) => Some(Transform::from_skew(0.0, slope(args[0]))),
            _ => None,
        };
        match step {
            Some(step) => t = t.pre_concat(step),
            None => return Transform::identity(),
        }
    }
    t
}

fn radians(deg: f32) -> f32 {
    deg * std::f32::consts::PI / 180.0
}

pub(super) fn slope(deg: f32) -> f32 {
    libm::tanf(radians(deg))
}

pub(super) fn rotate(deg: f32) -> Transform {
    let quarters = (deg / 90.0).round();
    let (sin, cos) = libm::sincosf(radians(deg - quarters * 90.0));
    let (sin, cos) = match quarters.rem_euclid(4.0) as u8 {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    };
    Transform::from_row(cos, sin, -sin, cos, 0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_take_units_and_exponents() {
        assert_eq!(length("1e2", 16.0, 0.0), Some(100.0));
        assert_eq!(length("2em", 11.0, 0.0), Some(22.0));
        assert_eq!(length("50%", 16.0, 300.0), Some(150.0));
        assert_eq!(length("3furlongs", 16.0, 0.0), None);
    }
}
