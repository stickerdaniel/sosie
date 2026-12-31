use super::color::{self, Read};
use super::font::{self, Font};
use super::scheme::Scheme;
use super::selector::Selector;
use super::transform::{self, Length, Matrix, Unusable};
use super::unread::{self, Condition, UNREAD};
use super::{moment, motion, vars, webfont};
use crate::color::Rgba;
use crate::fonts::FamilyList;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::LazyLock;
use tiny_skia::{FillRule, LineCap, LineJoin};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Paint {
    None,
    Color(Rgba),
    Current,
    Server(Rc<str>, Box<Paint>),
}

impl Paint {
    pub fn parts(&self) -> (Option<&str>, &Paint) {
        match self {
            Paint::Server(key, fallback) => (Some(key), fallback),
            plain => (None, plain),
        }
    }

    pub fn color(&self, current: Rgba) -> Option<Rgba> {
        match self {
            Paint::Color(color) => Some(*color),
            Paint::Current => Some(current),
            Paint::None | Paint::Server(..) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Embedding {
    Normal,
    Embed,
    Override,
    Isolate,
    IsolateOverride,
    Plaintext,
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
    pub stroke_width: Length,
    pub stroke_first: bool,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter: f32,
    pub dash: Rc<[Length]>,
    pub dash_offset: Length,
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
    pub rtl: bool,
    pub embedding: Embedding,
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
            stroke_width: THIN,
            stroke_first: false,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter: 4.0,
            dash: Rc::default(),
            dash_offset: Length::default(),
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
            rtl: false,
            embedding: Embedding::Normal,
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
            let normal = ["normal", "initial"]
                .iter()
                .any(|n| v.eq_ignore_ascii_case(n));
            let length = length(v, s.size, 0.0).filter(|_| !v.ends_with('%'));
            s.spacing = length.unwrap_or(if normal { 0.0 } else { s.spacing });
        }
        if let Some(v) = value("stroke-width").and_then(|v| stroke_width(v, s.size)) {
            s.stroke_width = v;
        }
        if let Some(first) = value("paint-order").and_then(stroke_first) {
            s.stroke_first = first;
        }
        if let Some(v) = value("stroke-miterlimit").and_then(number) {
            s.miter = v.max(1.0);
        }
        if let Some(v) = value("stroke-dashoffset").and_then(|v| dash_offset(v, s.size)) {
            s.dash_offset = v;
        }
        if let Some(v) = value("stroke-dasharray").and_then(|v| dashes(v, s.size)) {
            s.dash = v.into();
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
            Some("bolder") => match s.weight {
                0..350 => 400,
                350..550 => 700,
                550..900 => 900,
                same => same,
            },
            Some("lighter") => match s.weight {
                0..100 => s.weight,
                100..550 => 100,
                550..750 => 400,
                _ => 700,
            },
            Some(v) => number(v)
                .filter(|w| (1.0..=1000.0).contains(w))
                .map_or(s.weight, |w| w as u16),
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
        s.rtl = match value("direction") {
            Some("rtl") => true,
            Some("ltr" | "initial") => false,
            _ => s.rtl,
        };
        s.embedding = match value("unicode-bidi") {
            Some("embed") => Embedding::Embed,
            Some("bidi-override") => Embedding::Override,
            Some("isolate") => Embedding::Isolate,
            Some("isolate-override") => Embedding::IsolateOverride,
            Some("plaintext") => Embedding::Plaintext,
            Some("inherit") => s.embedding,
            _ => Embedding::Normal,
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

const PROPERTIES: [&str; 66] = [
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
    "direction",
    "display",
    "dominant-baseline",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "flood-opacity",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "height",
    "letter-spacing",
    "mask",
    "mask-type",
    "offset-anchor",
    "offset-distance",
    "offset-path",
    "offset-rotate",
    "opacity",
    "overflow",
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
    "unicode-bidi",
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
    pub important: bool,
}

impl Decl {
    pub fn new(prop: u8, value: String) -> Decl {
        Decl {
            prop,
            value,
            missing: false,
            open: false,
            important: false,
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
    let sheet = ["animation", "offset", "transform"];
    let sheet = sheet.iter().any(|group| name.starts_with(group));
    let sheet = sheet || SIDES.contains(&name) || name == "background-color";
    let read = PROPERTIES.contains(&name) && !sheet;
    property(name).filter(|_| read)
}

static LONGHANDS: LazyLock<Vec<Vec<u8>>> = LazyLock::new(|| {
    let slots = 0..SLOTS as u8;
    let parts = |short: &str| {
        let part = |k: &u8| name(*k).strip_prefix(short);
        let parts = slots
            .clone()
            .filter(|k| part(k).is_some_and(|rest| rest.starts_with('-')));
        parts.collect()
    };
    let own = slots.clone().map(|slot| match name(slot) {
        short @ ("animation" | "font") => parts(short),
        _ => Vec::new(),
    });
    own.collect()
});

pub(super) fn longhands(slot: u8) -> &'static [u8] {
    &LONGHANDS[usize::from(slot)]
}

pub(super) fn unread(slot: u8) -> Option<&'static unread::Unread> {
    UNREAD.get(usize::from(slot).checked_sub(PROPERTIES.len())?)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Origin {
    Attribute,
    Sheet,
}

pub(super) fn importance(value: &str) -> (&str, bool) {
    let value = value.trim();
    let mark = |(_, word): &(&str, &str)| word.trim().eq_ignore_ascii_case("important");
    match value.rsplit_once('!').filter(mark) {
        Some((value, _)) => (value.trim(), true),
        None => (value, false),
    }
}

pub(super) fn declarations(css: &str, origin: Origin, out: &mut Vec<Decl>) {
    let start = out.len();
    for d in css.split(';') {
        let Some((prop, value)) = d.split_once(':') else {
            continue;
        };
        let (value, important) = importance(value);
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
        let open = vars::has(value);
        let support = match name(k) {
            "font" if !open && font::read(value).is_none() => Support::Invalid,
            name => support(name, value, origin),
        };
        if support != Support::Invalid && !longhands(k).is_empty() {
            let later = out.split_off(start).into_iter();
            let stays = |d: &Decl| d.important && !important || !longhands(k).contains(&d.prop);
            out.extend(later.filter(stays));
        }
        let decl = Decl {
            missing: support == Support::Missing,
            open,
            important,
            ..Decl::new(k, value.to_string())
        };
        match out[start..].iter_mut().find(|d| d.prop == k) {
            _ if support == Support::Invalid => {}
            Some(slot) if slot.important && !important => {}
            Some(slot) if decl.missing => slot.missing = true,
            Some(slot) => *slot = decl,
            None => out.push(decl),
        }
    }
}

pub(super) fn font_parts(font: usize, out: &mut Vec<Decl>) -> Range<usize> {
    let start = out.len();
    let important = out[font].important;
    let value = std::mem::take(&mut out[font].value);
    if let Some(Font::Parts(parts)) = font::read(&value) {
        out.extend(parts.into_iter().filter_map(|(name, value)| {
            property(name).map(|k| Decl {
                important,
                ..Decl::new(k, value.to_string())
            })
        }));
    } else {
        out[font].value = value;
    }
    start..out.len()
}

pub(super) fn unset(slot: u8, out: &mut Vec<Decl>) {
    match name(slot) {
        "font" => declaration(slot, "unset", Origin::Attribute, out),
        _ => out.push(Decl::new(slot, "unset".to_string())),
    }
}

pub(super) fn declaration(slot: u8, value: &str, origin: Origin, out: &mut Vec<Decl>) {
    let start = out.len();
    let name = match name(slot) {
        "background-color" => "background",
        name => name,
    };
    declarations(&format!("{name}:{value}"), origin, out);
    if name == "font" && out.len() > start {
        font_parts(start, out);
    }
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
    pub vars: Vec<(String, String, bool)>,
    pub faces: HashSet<String>,
    pub fonts: Vec<(String, String)>,
    pub keyframes: moment::Rules,
}

pub(super) fn sheet(css: &str, unread: Option<&'static str>, scheme: &Scheme, out: &mut Sheet) {
    let mut text = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        text.push_str(&rest[..at]);
        rest = rest[at + 2..]
            .find("*/")
            .map_or("", |end| &rest[at + 2 + end + 2..]);
    }
    text.push_str(rest);
    blocks(&text, unread, 0, scheme, out);
}

fn blocks(css: &str, unread: Option<&'static str>, level: usize, scheme: &Scheme, out: &mut Sheet) {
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
            let inner = match unread::rule(prelude, scheme) {
                Condition::Always => Some(unread),
                Condition::Never => None,
                Condition::Unread(rule) => Some(Some(rule)),
            };
            if let Some(unread) = inner.filter(|_| level < MAX_RULE_DEPTH) {
                blocks(body, unread, level + 1, scheme, out);
            }
        } else {
            let (start, first) = (out.decls.len(), out.vars.len());
            declarations(body, Origin::Sheet, &mut out.decls);
            let own = vars::declared(body);
            out.vars.extend(
                own.map(|(name, value, first)| (name.to_string(), value.to_string(), first)),
            );
            for mut selector in prelude.split(',').filter_map(Selector::read) {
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
    let s = s.trim();
    let dotted = s.split(['e', 'E']).any(|part| part.ends_with('.'));
    s.parse::<f32>().ok().filter(|v| !dotted && v.is_finite())
}

pub(super) fn opacity(s: &str) -> Option<f32> {
    let s = s.trim();
    let v = match s.strip_suffix('%') {
        Some(p) => number(p)? / 100.0,
        None => number(s)?,
    };
    Some(v.clamp(0.0, 1.0))
}

const THIN: Length = Length::new(1.0, false);

fn stroke_width(s: &str, em: f32) -> Option<Length> {
    match s {
        "initial" => Some(THIN),
        _ => size(s, em),
    }
}

fn dash_offset(s: &str, em: f32) -> Option<Length> {
    match s {
        "initial" => Some(Length::default()),
        _ => measure(s, em),
    }
}

fn dashes(s: &str, em: f32) -> Option<Vec<Length>> {
    let mut dashes = Vec::new();
    if s == "initial" || s.eq_ignore_ascii_case("none") {
        return Some(dashes);
    }
    let mut rest = s.trim_start();
    loop {
        let number = super::path::number_end(rest.as_bytes());
        let unit = &rest[number..];
        let end = match unit.starts_with('%') {
            true => 1,
            false => unit
                .find(|c: char| !c.is_alphanumeric())
                .unwrap_or(unit.len()),
        };
        let (dash, after) = rest.split_at(number + end);
        dashes.push(size(dash, em)?);
        rest = after.trim_start();
        if rest.is_empty() {
            return Some(dashes);
        }
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
}

fn size(s: &str, em: f32) -> Option<Length> {
    measure(s, em).filter(|v| v.of(1.0) >= 0.0)
}

fn measure(s: &str, em: f32) -> Option<Length> {
    let value = length(s, em, 100.0)?;
    Some(Length::new(value.into(), s.trim_end().ends_with('%')))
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
    items(s).map(super::path::number).collect()
}

pub(super) fn items(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|p| !p.is_empty())
}

fn rule(s: &str) -> Option<FillRule> {
    match s {
        "nonzero" => Some(FillRule::Winding),
        "evenodd" => Some(FillRule::EvenOdd),
        _ => None,
    }
}

pub(super) fn url(s: &str) -> Option<(&str, &str)> {
    let (target, rest) = target(s)?;
    Some((target.strip_prefix('#')?, rest))
}

fn target(s: &str) -> Option<(&str, &str)> {
    let (name, s) = s.trim().split_at_checked(4)?;
    name.eq_ignore_ascii_case("url(").then_some(())?;
    let s = s.trim_start();
    let (target, rest) = match s.strip_prefix(['"', '\'']) {
        Some(quoted) => quoted.split_once(&s[..1])?,
        None => {
            let (target, _) = s.split_once(')')?;
            let target = target.trim_end();
            let broken = |c: char| c.is_ascii_whitespace() || "\"'(".contains(c);
            (!target.contains(broken)).then_some(())?;
            s.split_at(target.len())
        }
    };
    let rest = rest.trim_start().strip_prefix(')')?;
    Some((target, rest.trim()))
}

fn paint(s: &str) -> Option<Paint> {
    let Some((target, rest)) = target(s) else {
        return plain(s);
    };
    let rest = match rest {
        "" => Paint::None,
        rest => plain(rest)?,
    };
    Some(match target.strip_prefix('#') {
        Some(id) => Paint::Server(id.into(), Box::new(rest)),
        None => rest,
    })
}

fn plain(s: &str) -> Option<Paint> {
    match s.trim() {
        v if v.eq_ignore_ascii_case("none") => Some(Paint::None),
        v if v.eq_ignore_ascii_case("currentcolor") => Some(Paint::Current),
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
    let color = match target(&value) {
        Some((_, "")) => return Support::Drawn,
        Some((_, fallback)) => fallback,
        None => value.as_str(),
    };
    let usable = |unusable: Option<Unusable>| match unusable {
        None => Support::Drawn,
        Some(Unusable::Invalid) => Support::Invalid,
        Some(Unusable::Unsupported) => Support::Missing,
    };
    match prop {
        "offset-anchor" if value == "auto" => return Support::Drawn,
        "offset-anchor" => return usable(motion::anchor(&value).err()),
        "offset-distance" => return usable(transform::distance(&value).err()),
        "offset-path" => return usable(motion::line(&value).err()),
        "offset-rotate" => return usable(motion::turn(&value).err()),
        "transform" => return usable(transform::css(&value).err()),
        "transform-origin" => return usable(transform::origin(&value, false).err()),
        _ if SIDES.contains(&prop) => return side(prop, &value, origin),
        "stroke-dasharray" => return lengths(dashes(&value, 1.0).is_some(), &value),
        "stroke-dashoffset" => return lengths(dash_offset(&value, 1.0).is_some(), &value),
        "stroke-width" => return lengths(stroke_width(&value, 1.0).is_some(), &value),
        "font-size" => return lengths(font_size(&value, origin), &value),
        "letter-spacing" => return lengths(spaced(&value, origin), &value),
        _ if prop.starts_with("animation") => {
            let valid = moment::valid(prop, &value);
            return if valid {
                Support::Drawn
            } else {
                Support::Invalid
            };
        }
        "overflow" => {
            return match overflow(&value) {
                Some(_) => Support::Drawn,
                None => Support::Invalid,
            }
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

pub(super) enum Overflow {
    Cut,
    Inherited,
    Native,
    Whole,
}

pub(super) fn overflow(value: &str) -> Option<Overflow> {
    let one_of = |word: &str, set: &[&str]| set.iter().any(|w| word.eq_ignore_ascii_case(w));
    let cut = |word| one_of(word, &["clip", "hidden", "scroll"]);
    let known = |word| cut(word) || one_of(word, &["auto", "overlay", "visible"]);
    let mut words = value.split_ascii_whitespace();
    let (across, down) = (words.next()?, words.next());
    match down {
        _ if words.next().is_some() => None,
        None if one_of(across, &["inherit"]) => Some(Overflow::Inherited),
        None if one_of(across, &["revert", "revert-layer"]) => Some(Overflow::Native),
        None if one_of(across, &["initial", "unset"]) => Some(Overflow::Whole),
        _ if !known(across) || !down.is_none_or(known) => None,
        _ if cut(across) => Some(Overflow::Cut),
        _ => Some(Overflow::Whole),
    }
}

fn font_size(value: &str, origin: Origin) -> bool {
    let size = |v: f32| v >= 0.0 && measured(value, origin);
    SIZE_KEYWORDS.iter().any(|k| k.0 == value)
        || matches!(value, "initial" | "larger" | "math" | "smaller")
        || length(value, 1.0, 1.0).is_some_and(size)
}

fn spaced(value: &str, origin: Origin) -> bool {
    let space = |_| !value.ends_with('%') && measured(value, origin);
    matches!(value, "initial" | "normal") || length(value, 1.0, 1.0).is_some_and(space)
}

fn measured(value: &str, origin: Origin) -> bool {
    let end = super::path::number_end(value.as_bytes());
    origin == Origin::Attribute || end < value.len() || number(value) == Some(0.0)
}

pub(super) fn supports(name: &str, value: &str) -> Option<bool> {
    let (name, value) = (name.to_ascii_lowercase(), value.trim());
    if name.starts_with("--") {
        return Some(true);
    }
    if value.is_empty() {
        return Some(false);
    }
    property(&name).filter(|slot| usize::from(*slot) < PROPERTIES.len())?;
    let (value, _) = importance(value);
    if vars::has(value) {
        return Some(vars::valid(value));
    }
    let whole = ["inherit", "initial", "revert", "revert-layer", "unset"];
    if whole.iter().any(|word| value.eq_ignore_ascii_case(word)) {
        return Some(true);
    }
    let read = COLORS.contains(&name.as_str())
        || SIDES.contains(&name.as_str())
        || ["animation", "offset", "stroke-dash", "transform"]
            .iter()
            .any(|group| name.starts_with(group))
        || name == "stroke-width";
    match name.as_str() {
        "fill-opacity" | "opacity" | "stop-opacity" | "stroke-opacity" => {
            let known = opacity(value).is_some();
            (known || !unread::function(value)).then_some(known)
        }
        _ if read => match support(&name, value, Origin::Sheet) {
            Support::Drawn => Some(true),
            Support::Missing => None,
            Support::Invalid => Some(false),
        },
        _ => None,
    }
}

fn lengths(known: bool, value: &str) -> Support {
    let unread = unread::function(value) || items(value).any(unread::unit);
    match known || value != "currentcolor" && KEYWORDS.contains(&value) {
        true => Support::Drawn,
        false if unread => Support::Missing,
        false => Support::Invalid,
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
    let positive = size || radius || prop == "r";
    let valid = |v: f32| (v >= 0.0 || !positive) && (!size || measured(value, origin));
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

pub(super) fn transform(s: &str) -> Matrix {
    let mut t = Matrix::default();
    let valid = super::path::functions(s, |name, args| {
        let a = |i: usize| args.get(i).copied();
        let step = match (name, args.len()) {
            ("matrix", 6) => Matrix::from_row([0, 1, 2, 3, 4, 5].map(|i| args[i].into())),
            ("translate", 1 | 2) => Matrix::translate(args[0], a(1).unwrap_or(0.0)),
            ("scale", 1 | 2) => Matrix::scale(args[0], a(1).unwrap_or(args[0])),
            ("rotate", 1) => Matrix::rotate(args[0].into()),
            ("rotate", 3) => Matrix::rotate(args[0].into()).around((args[1], args[2])),
            ("skewX", 1) => Matrix::skew_x(args[0].into()),
            ("skewY", 1) => Matrix::skew_y(args[0].into()),
            _ => return None,
        };
        t = t.pre_concat(step);
        Some(())
    });
    valid.map_or_else(Matrix::default, |()| t)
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
