use super::color::{self, Read};
use super::font::{self, Font};
use super::length::{self, Scale};
use super::scheme::{self, Scheme, Tone};
use super::selector::{self, Above, Selector};
use super::transform::{self, Length, Matrix, Unusable};
use super::unread::{self, Condition, UNREAD};
use super::{moment, motion, syntax, vars, webfont};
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
    pub marks: [Option<Rc<str>>; 3],
    pub marks_at: usize,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter: f32,
    pub dash: Rc<[Length]>,
    pub dash_offset: Length,
    pub color: Rgba,
    pub gaps: bool,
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
            marks: Default::default(),
            marks_at: 2,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter: 4.0,
            dash: Rc::default(),
            dash_offset: Length::default(),
            color: Rgba::BLACK,
            gaps: false,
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
    pub fn has_font_of(&self, other: &Style) -> bool {
        (self.size, self.weight, self.italic, self.spacing)
            == (other.size, other.weight, other.italic, other.spacing)
            && self.names == other.names
    }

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
        let scale = Scale::of(s.size);
        if let Some(v) = value("stroke-width").and_then(|v| stroke_width(v, &scale).ok()) {
            s.stroke_width = v;
        }
        if let Some((first, marks_at)) = value("paint-order").and_then(paint_order) {
            (s.stroke_first, s.marks_at) = (first, marks_at);
        }
        for (mark, name) in s.marks.iter_mut().zip(MARKS) {
            if let Some(own) = value(name).and_then(marked) {
                *mark = own.map(Rc::from);
            }
        }
        if let Some(v) = value("stroke-miterlimit").and_then(number) {
            s.miter = v.max(1.0);
        }
        if let Some(v) = value("stroke-dashoffset").and_then(|v| dash_offset(v, &scale).ok()) {
            s.dash_offset = v;
        }
        if let Some(v) = value("stroke-dasharray").and_then(|v| dashes(v, &scale).ok()) {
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
        s.gaps = value("white-space").and_then(gaps).unwrap_or(s.gaps);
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
        let size = length(&v, self.size, self.size)?;
        let size = if length::is_function(&v) {
            size.max(0.0)
        } else {
            size
        };
        (size >= 0.0).then_some(())?;
        let relative = v.ends_with("em") || v.ends_with('%');
        Some((size, if relative { inherited } else { Basis::Absolute }))
    }
}

const MARKS: [&str; 3] = ["marker-start", "marker-mid", "marker-end"];

fn marked(v: &str) -> Option<Option<&str>> {
    if ["none", "initial"]
        .iter()
        .any(|k| v.eq_ignore_ascii_case(k))
    {
        return Some(None);
    }
    let (target, rest) = target(v)?;
    rest.is_empty().then(|| target.strip_prefix('#'))
}

fn paint_order(v: &str) -> Option<(bool, usize)> {
    let names: Vec<&str> = v.split_ascii_whitespace().collect();
    let place = |name: &str| names.iter().position(|n| n.eq_ignore_ascii_case(name));
    if let ([_], Some(_)) = (&names[..], place("normal")) {
        return Some((false, 2));
    }
    let [fill, stroke, markers] = ["fill", "stroke", "markers"].map(place);
    let known = [fill, stroke, markers].into_iter().flatten().count();
    let first = stroke.is_some_and(|stroke| fill.is_none_or(|fill| stroke < fill));
    let marks_at = markers.unwrap_or(2);
    (known > 0 && known == names.len()).then_some((first, marks_at))
}

const PROPERTIES: [&str; 73] = [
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
    "color-scheme",
    "cx",
    "cy",
    "direction",
    "display",
    "dominant-baseline",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "flood-color",
    "flood-opacity",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "marker-end",
    "marker-mid",
    "marker-start",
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
    "white-space",
    "width",
    "x",
    "y",
];

const LENGTHS: [&str; 5] = [
    "font-size",
    "letter-spacing",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-width",
];
pub(super) const OPACITIES: [&str; 5] = [
    "fill-opacity",
    "flood-opacity",
    "opacity",
    "stop-opacity",
    "stroke-opacity",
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

pub(super) fn presents(name: &str, value: &str) -> bool {
    name != "letter-spacing" || !length::is_function(value)
}

pub(super) fn presentation(name: &str) -> Option<u8> {
    let sheet = ["animation", "offset", "transform"];
    let sheet = sheet.iter().any(|group| name.starts_with(group));
    let sheet = sheet || SIDES.contains(&name);
    let sheet = sheet || matches!(name, "background-color" | "color-scheme" | "line-height");
    let read = PROPERTIES.contains(&name) && !sheet;
    property(name).filter(|_| read)
}

static LONGHANDS: LazyLock<Vec<Vec<u8>>> = LazyLock::new(|| {
    let slots = 0..SLOTS as u8;
    let parts = |short: &str| {
        let part = |k: &u8| match name(*k) {
            "line-height" => short == "font",
            own => own
                .strip_prefix(short)
                .is_some_and(|rest| rest.starts_with('-')),
        };
        let parts = slots.clone().filter(part);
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

pub(super) fn declarations<'a>(
    items: impl Iterator<Item = &'a str>,
    origin: Origin,
    out: &mut Vec<Decl>,
) {
    let start = out.len();
    for d in items {
        let Some((prop, value)) = d.split_once(':') else {
            continue;
        };
        let (value, important) = importance(value);
        let prop = prop.trim().to_ascii_lowercase();
        let (names, value) = match prop.as_str() {
            "background" => {
                let (name, value) = background(value);
                (vec![name], value)
            }
            "marker" => (MARKS.to_vec(), value),
            prop => (vec![prop], value),
        };
        for k in names.into_iter().filter_map(property) {
            declared(k, value, important, origin, start, out);
        }
    }
}

fn declared(
    k: u8,
    value: &str,
    important: bool,
    origin: Origin,
    start: usize,
    out: &mut Vec<Decl>,
) {
    let value = match (name(k), value) {
        ("stroke", "initial") => "none",
        ("color", "initial") => FIRST_COLOR,
        ("color-scheme", _) => Tone::read(value).map_or(value, |tone| tone.name()),
        ("fill" | "flood-color" | "stop-color", "initial") => "black",
        _ => value,
    };
    let open = vars::varies(value);
    let support = match name(k) {
        "font" if !open && font::read(value).is_none() => Support::Invalid,
        name => support(name, value, origin),
    };
    if support != Support::Invalid && !longhands(k).is_empty() {
        let later = out.split_off(start).into_iter();
        let stays = |d: &Decl| d.important && !important || !longhands(k).contains(&d.prop);
        out.extend(later.filter(stays));
    }
    let share = OPACITIES.contains(&name(k)) && length::is_function(value);
    let share = share.then(|| alpha(value).ok()).flatten();
    let decl = Decl {
        missing: support == Support::Missing,
        open,
        important,
        ..Decl::new(k, share.map_or(value.to_string(), |v| v.to_string()))
    };
    match out[start..].iter_mut().find(|d| d.prop == k) {
        _ if support == Support::Invalid => {}
        Some(slot) if slot.important && !important => {}
        Some(slot) if decl.missing => slot.missing = true,
        Some(slot) => *slot = decl,
        None => out.push(decl),
    }
}

pub(super) fn font_parts(font: usize, out: &mut Vec<Decl>) -> Range<usize> {
    let start = out.len();
    let important = out[font].important;
    let value = std::mem::take(&mut out[font].value);
    if let Some(Font::Parts(parts)) = font::read(&value) {
        out.extend(font::PARTS.iter().zip(parts).filter_map(|(name, value)| {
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
    let own = format!("{name}:{value}");
    declarations(syntax::items(&own, origin == Origin::Sheet), origin, out);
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

const MAX_RULE_DEPTH: usize = 8;

#[derive(Default)]
pub(super) struct Sheet {
    pub rules: Vec<Rule>,
    pub decls: Vec<Decl>,
    pub vars: Vec<(String, String, bool)>,
    pub faces: HashSet<String>,
    pub fonts: Vec<(String, String)>,
    pub keyframes: moment::Rules,
    cost: usize,
    most: usize,
}

pub(super) fn sheet(css: &str, unread: Option<&'static str>, scheme: &Scheme, out: &mut Sheet) {
    blocks(&syntax::closed(css), unread, 0, scheme, out);
}

fn blocks(css: &str, unread: Option<&'static str>, level: usize, scheme: &Scheme, out: &mut Sheet) {
    for (prelude, body) in syntax::rules(css) {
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
            let inner = condition(prelude, unread, scheme);
            if let Some(unread) = inner.filter(|_| level < MAX_RULE_DEPTH) {
                blocks(body, unread, level + 1, scheme, out);
            }
        } else {
            let own = out.select(prelude, &Above::default(), unread);
            nested(body, &own, true, unread, level, scheme, out);
        }
    }
}

fn condition(
    prelude: &str,
    unread: Option<&'static str>,
    scheme: &Scheme,
) -> Option<Option<&'static str>> {
    match unread::rule(prelude, scheme) {
        Condition::Always => Some(unread),
        Condition::Never => None,
        Condition::Unread(rule) => Some(Some(rule)),
    }
}

fn nested(
    css: &str,
    above: &Above,
    own: bool,
    unread: Option<&'static str>,
    level: usize,
    scheme: &Scheme,
    out: &mut Sheet,
) {
    if above.rules.is_empty() || level > MAX_RULE_DEPTH {
        return;
    }
    let mut own = own;
    let mut items = Vec::new();
    for (item, body) in syntax::parts(css, true) {
        let Some(body) = body else {
            items.push(item);
            continue;
        };
        out.declare(&items, above, std::mem::take(&mut own), unread);
        items.clear();
        if item.starts_with('@') {
            if let Some(unread) = condition(item, unread, scheme) {
                nested(body, above, false, unread, level + 1, scheme, out);
            }
        } else {
            let inner = out.select(item, above, unread);
            nested(body, &inner, true, unread, level + 1, scheme, out);
        }
    }
    out.declare(&items, above, own, unread);
}

impl Sheet {
    pub fn within(most: usize) -> Sheet {
        Sheet {
            most,
            ..Sheet::default()
        }
    }

    pub fn is_full(&self) -> bool {
        self.cost > self.most
    }

    fn add(&mut self, selector: Selector, decls: Range<usize>, vars: Range<usize>) {
        self.cost = self.cost.saturating_add(selector.cost());
        if !self.is_full() {
            self.rules.push(Rule {
                selector,
                order: self.rules.len(),
                decls,
                vars,
            });
        }
    }

    fn select(&mut self, prelude: &str, above: &Above, unread: Option<&'static str>) -> Above {
        let start = self.rules.len();
        let nested = !above.rules.is_empty();
        let valid = syntax::list(prelude).all(|s| selector::is_valid(s, nested));
        let list = syntax::list(prelude).filter(|_| valid);
        for mut selector in list.filter_map(|s| Selector::read(s, above)) {
            selector.unread = unread.or(selector.unread);
            self.add(selector, 0..0, 0..0);
        }
        Above::of(&self.rules, start)
    }

    fn declare(&mut self, items: &[&str], above: &Above, own: bool, unread: Option<&'static str>) {
        let (decls, vars) = (self.decls.len(), self.vars.len());
        declarations(items.iter().copied(), Origin::Sheet, &mut self.decls);
        let held = vars::declared(items.iter().copied());
        self.vars
            .extend(held.map(|(name, value, first)| (name.to_string(), value.to_string(), first)));
        let (decls, vars) = (decls..self.decls.len(), vars..self.vars.len());
        if decls.is_empty() && vars.is_empty() {
            return;
        }
        for at in above.rules.clone() {
            if self.is_full() {
                return;
            }
            let (decls, vars) = (decls.clone(), vars.clone());
            let rule = &mut self.rules[at];
            if own {
                (rule.decls, rule.vars) = (decls, vars);
            } else {
                let mut selector = rule.selector.clone();
                selector.unread = unread.or(selector.unread);
                self.add(selector, decls, vars);
            }
        }
    }
}

pub(super) fn number(s: &str) -> Option<f32> {
    let s = s.trim();
    let dotted = s.split(['e', 'E']).any(|part| part.ends_with('.'));
    s.parse::<f32>().ok().filter(|v| !dotted && v.is_finite())
}

pub(super) fn alpha(s: &str) -> Result<f64, Unusable> {
    let own = length::read(s, &Scale::ANY)?;
    match own.length.px() {
        Some(v) if own.is_number => Ok(v),
        _ if own.is_percent => Ok(f64::from(own.length.of(1.0))),
        _ => Err(Unusable::Invalid),
    }
}

pub(super) fn opacity(s: &str) -> Option<f32> {
    alpha(s).ok().map(|v| v.clamp(0.0, 1.0) as f32)
}

pub(super) fn portion(s: &str) -> Option<f32> {
    let s = s.trim();
    let v = match s.strip_suffix('%') {
        Some(p) => number(p)? / 100.0,
        None => number(s)?,
    };
    Some(v.clamp(0.0, 1.0))
}

const WHOLE: [&str; 5] = ["inherit", "initial", "revert", "revert-layer", "unset"];
const THIN: Length = Length::new(1.0, false);

fn stroke_width(s: &str, scale: &Scale) -> Result<Length, Unusable> {
    match s {
        "initial" => Ok(THIN),
        _ => length::read(s, scale)?.size(),
    }
}

fn dash_offset(s: &str, scale: &Scale) -> Result<Length, Unusable> {
    match s {
        "initial" => Ok(Length::default()),
        _ => length::read(s, scale).map(|own| own.length),
    }
}

pub(super) fn dashes(s: &str, scale: &Scale) -> Result<Vec<Length>, Unusable> {
    let mut dashes = Vec::new();
    if s == "initial" || s.eq_ignore_ascii_case("none") {
        return Ok(dashes);
    }
    let mut rest = s.trim_start();
    loop {
        let (dash, after) = rest.split_at(length::end(rest));
        dashes.push(length::read(dash, scale)?.size()?);
        rest = after.trim_start();
        if rest.is_empty() {
            return Ok(dashes);
        }
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
}

pub(super) fn length(s: &str, em: f32, percent_of: f32) -> Option<f32> {
    let scale = Scale {
        side: length::is_function(s).then_some(percent_of.into()),
        ..Scale::of(em)
    };
    let own = length::read(s, &scale).ok()?;
    Some(own.length.of(percent_of)).filter(|v| v.is_finite())
}

pub(super) fn numbers(s: &str) -> Option<Vec<f32>> {
    items(s).map(super::path::number).collect()
}

pub(super) fn items(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|p| !p.is_empty())
}

pub(super) fn gaps(s: &str) -> Option<bool> {
    match s.to_ascii_lowercase().as_str() {
        "break-spaces" | "pre" | "pre-wrap" => Some(true),
        "initial" | "normal" | "nowrap" | "pre-line" => Some(false),
        _ => None,
    }
}

pub(super) fn rule(s: &str) -> Option<FillRule> {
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

pub(super) const COLORS: [&str; 6] = [
    "background-color",
    "color",
    "fill",
    "flood-color",
    "stop-color",
    "stroke",
];
pub(super) const FIRST_COLOR: &str = "light-dark(black, white)";
const PAINTS: [&str; 3] = ["context-fill", "context-stroke", "none"];
const KEYWORDS: [&str; 5] = ["currentcolor", "inherit", "revert", "revert-layer", "unset"];

#[derive(PartialEq)]
enum Support {
    Drawn,
    Missing,
    Invalid,
}

fn usable<T>(read: Result<T, Unusable>) -> Support {
    match read {
        Ok(_) => Support::Drawn,
        Err(Unusable::Invalid) => Support::Invalid,
        Err(Unusable::Unsupported) => Support::Missing,
    }
}

fn support(prop: &str, value: &str, origin: Origin) -> Support {
    if vars::has(value) {
        return if vars::valid(value) {
            Support::Drawn
        } else {
            Support::Invalid
        };
    }
    if prop == "color-scheme" {
        let mut keywords = KEYWORDS[1..].iter().chain(&["initial"]);
        let keyword = keywords.any(|k| value.eq_ignore_ascii_case(k));
        return match keyword || Tone::read(value).is_some() {
            true => Support::Drawn,
            false => Support::Invalid,
        };
    }
    if scheme::varies(value) {
        let whole = scheme::chosen(value, false).map(|own| support(prop, &own, origin));
        return match whole.unwrap_or(Support::Invalid) {
            Support::Invalid => Support::Invalid,
            _ => Support::Drawn,
        };
    }
    let value = value.to_ascii_lowercase();
    let paint = PAINTS.contains(&value.as_str()) || value.starts_with("url(");
    if paint
        && matches!(
            prop,
            "background-color" | "color" | "flood-color" | "stop-color"
        )
    {
        return Support::Invalid;
    }
    let color = match target(&value) {
        Some((_, "")) => return Support::Drawn,
        Some((_, fallback)) => fallback,
        None => value.as_str(),
    };
    match prop {
        "offset-anchor" if value == "auto" => return Support::Drawn,
        "offset-anchor" => return usable(motion::anchor(&value, &Scale::ANY)),
        "offset-distance" => return usable(transform::distance(&value, &Scale::ANY)),
        "offset-path" => return usable(motion::line(&value)),
        "offset-rotate" => return usable(motion::turn(&value)),
        "transform" => return usable(transform::list(&value, &Scale::ANY)),
        "transform-origin" => return usable(transform::place(&value, false, &Scale::ANY)),
        _ if OPACITIES.contains(&prop) && !WHOLE.contains(&value.as_str()) => {
            return usable(alpha(&value));
        }
        _ if SIDES.contains(&prop) => return side(prop, &value, origin),
        _ if LENGTHS.contains(&prop) => return usable(measured(prop, &value, origin)),
        _ if prop.starts_with("animation") => {
            let valid = moment::valid(prop, &value);
            return if valid {
                Support::Drawn
            } else {
                Support::Invalid
            };
        }
        _ if MARKS.contains(&prop) => {
            return match marked(&value).is_some() || KEYWORDS[1..].contains(&value.as_str()) {
                true => Support::Drawn,
                false => Support::Invalid,
            }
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

fn has_unit(own: &length::Read, origin: Origin) -> Result<(), Unusable> {
    let plain = origin == Origin::Attribute || own.length == Length::default();
    match !own.is_number || plain && !own.is_function {
        true => Ok(()),
        false => Err(Unusable::Invalid),
    }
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
    if WHOLE.iter().any(|word| value.eq_ignore_ascii_case(word)) {
        return Some(true);
    }
    let read = COLORS.contains(&name.as_str())
        || OPACITIES.contains(&name.as_str())
        || SIDES.contains(&name.as_str())
        || ["animation", "offset", "stroke-dash", "transform"]
            .iter()
            .any(|group| name.starts_with(group))
        || name == "stroke-width";
    match support(&name, value, Origin::Sheet) {
        _ if !read => None,
        Support::Drawn => Some(true),
        Support::Missing => None,
        Support::Invalid => Some(false),
    }
}

fn measured(prop: &str, value: &str, origin: Origin) -> Result<(), Unusable> {
    let word = match prop {
        "font-size" => {
            SIZE_KEYWORDS.iter().any(|k| k.0 == value)
                || matches!(value, "initial" | "larger" | "math" | "smaller")
        }
        "letter-spacing" => matches!(value, "initial" | "normal"),
        _ => false,
    };
    if word || value != "currentcolor" && KEYWORDS.contains(&value) {
        return Ok(());
    }
    match prop {
        "stroke-dasharray" => dashes(value, &Scale::ANY).map(drop),
        "stroke-dashoffset" => dash_offset(value, &Scale::ANY).map(drop),
        "stroke-width" => stroke_width(value, &Scale::ANY).map(drop),
        "font-size" => {
            let own = length::read(value, &Scale::SIDE)?;
            own.size()?;
            has_unit(&own, origin)
        }
        _ => {
            let own = length::read(value, &Scale::ANY)?;
            own.length.px().ok_or(Unusable::Invalid)?;
            has_unit(&own, origin)
        }
    }
}

fn side(prop: &str, value: &str, origin: Origin) -> Support {
    let size = matches!(prop, "height" | "width");
    let radius = matches!(prop, "rx" | "ry");
    match value {
        "auto" if size || radius => return Support::Drawn,
        "initial" | "revert" | "revert-layer" | "unset" => return Support::Drawn,
        "inherit" => return Support::Missing,
        "-webkit-fill-available" | "fit-content" | "max-content" | "min-content" | "stretch"
            if size =>
        {
            return Support::Missing;
        }
        _ => {}
    }
    let read = length::read(value, &Scale::SIDE).and_then(|own| {
        if size || radius || prop == "r" {
            own.size()?;
        }
        if size {
            has_unit(&own, origin)?;
        }
        Ok(())
    });
    usable(read)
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
