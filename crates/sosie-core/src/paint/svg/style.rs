use crate::color::Rgba;
use std::collections::HashSet;
use tiny_skia::{FillRule, LineCap, LineJoin, Transform};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Paint {
    None,
    Color(Rgba),
    Current,
    Server(String, Option<Rgba>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Debug)]
pub(super) struct Style {
    pub fill: Paint,
    pub fill_opacity: f32,
    pub fill_rule: FillRule,
    pub stroke: Paint,
    pub stroke_opacity: f32,
    pub stroke_width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter: f32,
    pub dash: Vec<f32>,
    pub dash_offset: f32,
    pub color: Rgba,
    pub visible: bool,
    pub clip_rule: FillRule,
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub anchor: Anchor,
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
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter: 4.0,
            dash: Vec::new(),
            dash_offset: 0.0,
            color: Rgba::BLACK,
            visible: true,
            clip_rule: FillRule::Winding,
            family: String::new(),
            size: 16.0,
            weight: 400,
            italic: false,
            anchor: Anchor::Start,
            crisp: false,
            geometric: false,
        }
    }
}

impl Style {
    pub fn cascade<'v>(&self, value: impl Fn(&str) -> Option<&'v str>) -> Style {
        let mut s = self.clone();
        if let Some(c) = value("color").and_then(color) {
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
        if let Some(v) = value("font-size").and_then(|v| length(v, self.size, self.size)) {
            s.size = v.max(0.0);
        }
        if let Some(v) = value("stroke-width").and_then(|v| length(v, s.size, 0.0)) {
            s.stroke_width = v.max(0.0);
        }
        if let Some(v) = value("stroke-miterlimit").and_then(number) {
            s.miter = v.max(1.0);
        }
        if let Some(v) = value("stroke-dashoffset").and_then(|v| length(v, s.size, 0.0)) {
            s.dash_offset = v;
        }
        if let Some(v) = value("stroke-dasharray") {
            s.dash = numbers(v)
                .filter(|d| d.iter().all(|&x| x >= 0.0))
                .unwrap_or_default();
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
        if let Some(f) = value("font-family") {
            s.family = f.to_string();
        }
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
}

pub(super) const PROPERTIES: [&str; 29] = [
    "clip-path",
    "clip-rule",
    "color",
    "display",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "mask",
    "mask-type",
    "opacity",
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
    "visibility",
];

pub(super) type Decl = (u8, String);

pub(super) fn property(name: &str) -> Option<u8> {
    PROPERTIES.iter().position(|p| *p == name).map(|k| k as u8)
}

pub(super) fn declarations(css: &str, out: &mut Vec<Decl>) {
    let start = out.len();
    for d in css.split(';') {
        let Some((prop, value)) = d.split_once(':') else {
            continue;
        };
        let Some(k) = property(&prop.trim().to_ascii_lowercase()) else {
            continue;
        };
        let value = value.trim();
        let value = value.strip_suffix("!important").unwrap_or(value).trim();
        match out[start..].iter_mut().find(|(p, _)| *p == k) {
            Some(slot) => slot.1 = value.to_string(),
            None => out.push((k, value.to_string())),
        }
    }
}

pub(super) struct Selector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    pub specificity: u32,
}

impl Selector {
    pub fn matches(&self, tag: &str, id: Option<&str>, classes: &HashSet<&str>) -> bool {
        self.tag.as_deref().is_none_or(|t| t == tag)
            && self.id.as_deref().is_none_or(|i| Some(i) == id)
            && self.classes.iter().all(|c| classes.contains(c.as_str()))
    }

    pub fn cost(&self) -> usize {
        1 + self.classes.len()
    }
}

fn selector(s: &str) -> Option<Selector> {
    let s = s.trim();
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
        specificity: u32::from(!tag.is_empty() && tag != "*"),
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

pub(super) type Rule = (Selector, usize, std::ops::Range<usize>);

pub(super) fn sheet(css: &str, out: &mut Vec<Rule>, decls: &mut Vec<Decl>) {
    let mut text = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        text.push_str(&rest[..at]);
        rest = rest[at + 2..]
            .find("*/")
            .map_or("", |end| &rest[at + 2 + end + 2..]);
    }
    text.push_str(rest);
    let mut rest = text.as_str();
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
        if !prelude.starts_with('@') {
            let start = decls.len();
            declarations(&rest[open + 1..close], decls);
            for s in prelude.split(',').filter_map(selector) {
                let order = out.len();
                out.push((s, order, start..decls.len()));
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
    let unit = match &s[split..] {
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
        "currentColor" | "currentcolor" => Some(Paint::Current),
        v if v.starts_with("url(") => {
            let (id, fallback) = url(v)?;
            Some(Paint::Server(id.to_string(), color(fallback)))
        }
        v => color(v).map(Paint::Color),
    }
}

pub(super) fn color(s: &str) -> Option<Rgba> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.is_ascii() {
            return None;
        }
        if hex.len() == 4 {
            let d = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|v| v * 17);
            return Some(Rgba {
                r: d(0)?,
                g: d(1)?,
                b: d(2)?,
                a: d(3)?,
            });
        }
        return Rgba::parse_hex(s);
    }
    let lower = s.to_ascii_lowercase();
    if let Some(args) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|a| a.strip_suffix(')'))
    {
        let parts: Vec<&str> = args
            .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        let channel = |p: &str| -> Option<u8> {
            let v = match p.strip_suffix('%') {
                Some(n) => number(n)? * 2.55,
                None => number(p)?,
            };
            Some(v.round().clamp(0.0, 255.0) as u8)
        };
        let a = match parts.get(3) {
            Some(p) => (opacity(p)? * 255.0).round() as u8,
            None => 255,
        };
        if !(3..=4).contains(&parts.len()) {
            return None;
        }
        return Some(Rgba {
            r: channel(parts[0])?,
            g: channel(parts[1])?,
            b: channel(parts[2])?,
            a,
        });
    }
    if lower == "transparent" {
        return Some(Rgba::TRANSPARENT);
    }
    NAMED
        .binary_search_by(|(n, _)| n.cmp(&lower.as_str()))
        .ok()
        .map(|i| Rgba::hex(NAMED[i].1))
}

pub(super) fn transform(s: &str) -> Transform {
    let mut t = Transform::identity();
    let mut rest = s.trim();
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let args = numbers(&rest[open + 1..open + close]).unwrap_or_default();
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
            ("skewX", 1) => Some(Transform::from_skew(libm::tanf(radians(args[0])), 0.0)),
            ("skewY", 1) => Some(Transform::from_skew(0.0, libm::tanf(radians(args[0])))),
            _ => None,
        };
        match step {
            Some(step) => t = t.pre_concat(step),
            None => return Transform::identity(),
        }
        rest = &rest[open + close + 1..];
    }
    t
}

fn radians(deg: f32) -> f32 {
    deg * std::f32::consts::PI / 180.0
}

fn rotate(deg: f32) -> Transform {
    let (sin, cos) = libm::sincosf(radians(deg));
    Transform::from_row(cos, sin, -sin, cos, 0.0, 0.0)
}

static NAMED: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_colors_are_sorted_for_the_binary_search() {
        assert!(NAMED.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(color("rebeccapurple"), Some(Rgba::hex(0x663399)));
        assert_eq!(color("#4c1"), Some(Rgba::hex(0x44cc11)));
        assert_eq!(color("rgb(10, 20, 30)"), Some(Rgba::rgb(10, 20, 30)));
    }

    #[test]
    fn lengths_take_units_and_exponents() {
        assert_eq!(length("1e2", 16.0, 0.0), Some(100.0));
        assert_eq!(length("2em", 11.0, 0.0), Some(22.0));
        assert_eq!(length("50%", 16.0, 300.0), Some(150.0));
        assert_eq!(length("3furlongs", 16.0, 0.0), None);
    }
}
