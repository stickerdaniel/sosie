use super::style::{number, opacity};
use crate::color::Rgba;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Color {
    pub srgb: [f32; 3],
    pub alpha: f32,
    pub legacy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Read {
    Color(Color),
    Unsupported,
    Invalid,
}

impl Read {
    pub fn color(self) -> Option<Color> {
        match self {
            Read::Color(c) => Some(c),
            Read::Unsupported | Read::Invalid => None,
        }
    }
}

impl From<Rgba> for Color {
    fn from(c: Rgba) -> Color {
        Color {
            srgb: [c.r, c.g, c.b].map(|v| v as f32 / 255.0),
            alpha: c.a as f32 / 255.0,
            legacy: true,
        }
    }
}

impl From<Color> for Rgba {
    fn from(c: Color) -> Rgba {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let [r, g, b] = c.srgb.map(byte);
        Rgba {
            r,
            g,
            b,
            a: byte(c.alpha),
        }
    }
}

impl Color {
    pub fn oklab(self) -> [f64; 3] {
        let linear = self.srgb.map(|v| to_linear(f64::from(v)));
        multiply(
            &LMS_TO_OKLAB,
            multiply(&SRGB_TO_LMS, linear).map(libm::cbrt),
        )
    }

    pub fn from_oklab(lab: [f64; 3], alpha: f32) -> Color {
        let lms = multiply(&OKLAB_TO_LMS, lab).map(|v| v * v * v);
        modern(multiply(&LMS_TO_SRGB, lms).map(from_linear), alpha)
    }
}

fn modern(srgb: [f64; 3], alpha: f32) -> Color {
    Color {
        srgb: srgb.map(|v| v as f32),
        alpha,
        legacy: false,
    }
}

type Matrix = [[f64; 3]; 3];

const XYZ_TO_SRGB: Matrix = [
    [3.2409699419045226, -1.537383177570094, -0.4986107602930034],
    [-0.9692436362808796, 1.8759675015077202, 0.04155505740717559],
    [
        0.05563007969699366,
        -0.20397695888897652,
        1.0569715142428786,
    ],
];
const P3_TO_XYZ: Matrix = [
    [0.4865709486482162, 0.26566769316909306, 0.1982172852343625],
    [0.2289745640697488, 0.6917385218365064, 0.079286914093745],
    [0.0, 0.04511338185890264, 1.043944368900976],
];
const REC2020_TO_XYZ: Matrix = [
    [0.6369580483012914, 0.14461690358620832, 0.1688809751641721],
    [0.2627002120112671, 0.6779980715188708, 0.05930171646986196],
    [0.0, 0.028072693049087428, 1.060985057710791],
];
const D50_TO_D65: Matrix = [
    [
        0.9554734527042182,
        -0.023098536874261423,
        0.0632593086610217,
    ],
    [
        -0.028369706963208136,
        1.0099954580058226,
        0.021041398966943008,
    ],
    [
        0.012314001688319899,
        -0.020507696433477912,
        1.3303659366080753,
    ],
];
const D50_WHITE: [f64; 3] = [0.3457 / 0.3585, 1.0, (1.0 - 0.3457 - 0.3585) / 0.3585];
const SRGB_TO_LMS: Matrix = [
    [0.4122214708, 0.5363325363, 0.0514459929],
    [0.2119034982, 0.6806995451, 0.1073969566],
    [0.0883024619, 0.2817188376, 0.6299787005],
];
const LMS_TO_SRGB: Matrix = [
    [4.0767416621, -3.3077115913, 0.2309699292],
    [-1.2684380046, 2.6097574011, -0.3413193965],
    [-0.0041960863, -0.7034186147, 1.707614701],
];
const LMS_TO_OKLAB: Matrix = [
    [0.2104542553, 0.793617785, -0.0040720468],
    [1.9779984951, -2.428592205, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.808675766],
];
const OKLAB_TO_LMS: Matrix = [
    [1.0, 0.3963377774, 0.2158037573],
    [1.0, -0.1055613458, -0.0638541728],
    [1.0, -0.0894841775, -1.291485548],
];

fn multiply(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

fn mirrored(v: f64, curve: impl Fn(f64) -> f64) -> f64 {
    curve(v.abs()).copysign(v)
}

fn to_linear(v: f64) -> f64 {
    mirrored(v, |v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            libm::pow((v + 0.055) / 1.055, 2.4)
        }
    })
}

fn from_linear(v: f64) -> f64 {
    mirrored(v, |v| {
        if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * libm::pow(v, 1.0 / 2.4) - 0.055
        }
    })
}

fn rec2020_to_linear(v: f64) -> f64 {
    const A: f64 = 1.09929682680944;
    const B: f64 = 0.018053968510807;
    mirrored(v, |v| {
        if v < B * 4.5 {
            v / 4.5
        } else {
            libm::pow((v + A - 1.0) / A, 1.0 / 0.45)
        }
    })
}

fn from_xyz(xyz: [f64; 3]) -> [f64; 3] {
    multiply(&XYZ_TO_SRGB, xyz).map(from_linear)
}

fn from_lab([l, a, b]: [f64; 3]) -> [f64; 3] {
    const E: f64 = 216.0 / 24389.0;
    const K: f64 = 24389.0 / 27.0;
    let y = (l + 16.0) / 116.0;
    let [x, y, z] = [a / 500.0 + y, y, y - b / 200.0].map(|f| {
        let cube = f * f * f;
        if cube > E {
            cube
        } else {
            (116.0 * f - 16.0) / K
        }
    });
    let [wx, wy, wz] = D50_WHITE;
    from_xyz(multiply(&D50_TO_D65, [x * wx, y * wy, z * wz]))
}

fn polar([l, chroma, hue]: [f64; 3]) -> [f64; 3] {
    let (sin, cos) = libm::sincos(hue.to_radians());
    let chroma = chroma.max(0.0);
    [l, chroma * cos, chroma * sin]
}

fn from_hsl(hue: f64, s: f64, l: f64) -> [f64; 3] {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + hue.rem_euclid(360.0) / 30.0) % 12.0;
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

struct Arguments<'a> {
    parts: Vec<&'a str>,
    alpha: f32,
    commas: bool,
}

fn arguments(s: &str) -> Option<Arguments<'_>> {
    let commas = s.contains(',');
    let (mut parts, alpha) = if commas {
        let mut parts: Vec<&str> = s.split(',').map(str::trim).collect();
        let alpha = (parts.len() == 4).then(|| parts.remove(3));
        (parts, alpha)
    } else {
        let (channels, alpha) = s.split_once('/').map_or((s, None), |(channels, alpha)| {
            (channels, Some(alpha.trim()))
        });
        (channels.split_ascii_whitespace().collect(), alpha)
    };
    parts.retain(|p| !p.is_empty());
    let alpha = match alpha {
        None => 1.0,
        Some("none") if !commas => 0.0,
        Some(v) => opacity(v)?,
    };
    Some(Arguments {
        parts,
        alpha,
        commas,
    })
}

fn channel(s: &str, whole: f64) -> Option<f64> {
    match s.strip_suffix('%') {
        _ if s == "none" => Some(0.0),
        Some(p) => Some(f64::from(number(p)?) / 100.0 * whole),
        None => number(s).map(f64::from),
    }
}

fn hue(s: &str) -> Option<f64> {
    let units = [
        ("deg", 1.0),
        ("grad", 0.9),
        ("rad", 180.0 / std::f64::consts::PI),
        ("turn", 360.0),
        ("", 1.0),
    ];
    if s == "none" {
        return Some(0.0);
    }
    let (value, scale) = units
        .iter()
        .find_map(|(unit, scale)| s.strip_suffix(unit).map(|v| (v, scale)))?;
    Some(f64::from(number(value)?) * scale)
}

const UNSUPPORTED: [&str; 5] = ["color-mix", "contrast-color", "env", "light-dark", "var"];
const UNSUPPORTED_SPACES: [&str; 5] = ["a98-rgb", "prophoto-rgb", "xyz", "xyz-d50", "xyz-d65"];
const SYSTEM: [&str; 19] = [
    "accentcolor",
    "accentcolortext",
    "activetext",
    "buttonborder",
    "buttonface",
    "buttontext",
    "canvas",
    "canvastext",
    "field",
    "fieldtext",
    "graytext",
    "highlight",
    "highlighttext",
    "linktext",
    "mark",
    "marktext",
    "selecteditem",
    "selecteditemtext",
    "visitedtext",
];

fn function(name: &str, body: &str) -> Read {
    let unread = body.trim_start().starts_with("from ") || body.contains('(');
    if UNSUPPORTED.contains(&name) {
        return Read::Unsupported;
    }
    let read = match name {
        "rgb" | "rgba" => rgb(body),
        "hsl" | "hsla" | "hwb" => cylinder(name, body),
        "lab" | "lch" | "oklab" | "oklch" => lab(name, body),
        "color" => {
            let (space, body) = body.trim().split_once(' ').unwrap_or_default();
            if UNSUPPORTED_SPACES.contains(&space) {
                return Read::Unsupported;
            }
            predefined(space, body)
        }
        _ => return Read::Invalid,
    };
    match read {
        Some(color) => Read::Color(color),
        None if unread => Read::Unsupported,
        None => Read::Invalid,
    }
}

fn rgb(body: &str) -> Option<Color> {
    let args = arguments(body)?;
    let [r, g, b] = args.parts[..] else {
        return None;
    };
    let percents = [r, g, b].iter().filter(|p| p.ends_with('%')).count();
    if args.commas && (percents % 3 != 0 || [r, g, b].contains(&"none")) {
        return None;
    }
    let byte = |p: &str| -> Option<u8> {
        let v = match p.strip_suffix('%') {
            _ if p == "none" => 0.0,
            Some(n) => number(n)? * 2.55,
            None => number(p)?,
        };
        Some(v.round().clamp(0.0, 255.0) as u8)
    };
    Some(Color::from(Rgba {
        r: byte(r)?,
        g: byte(g)?,
        b: byte(b)?,
        a: (args.alpha * 255.0).round() as u8,
    }))
}

fn cylinder(name: &str, body: &str) -> Option<Color> {
    let args = arguments(body)?;
    let [h, a, b] = args.parts[..] else {
        return None;
    };
    let percents = a.ends_with('%') && b.ends_with('%');
    if args.commas && (name == "hwb" || h == "none" || !percents) {
        return None;
    }
    let part = |p: &str| channel(p, 100.0).map(|v| (v / 100.0).clamp(0.0, 1.0));
    let (h, a, b) = (hue(h)?, part(a)?, part(b)?);
    let srgb = match name {
        "hwb" if a + b >= 1.0 => [a / (a + b); 3],
        "hwb" => from_hsl(h, 1.0, 0.5).map(|v| v * (1.0 - a - b) + a),
        _ => from_hsl(h, a, b),
    };
    Some(Color {
        legacy: true,
        ..modern(srgb, args.alpha)
    })
}

fn lab(name: &str, body: &str) -> Option<Color> {
    let args = arguments(body)?;
    let [l, a, b] = args.parts[..] else {
        return None;
    };
    if args.commas {
        return None;
    }
    let ok = name.starts_with("ok");
    let (top, side, chroma) = if ok {
        (1.0, 0.4, 0.4)
    } else {
        (100.0, 125.0, 150.0)
    };
    let l = channel(l, top)?.clamp(0.0, top);
    let lab = if name.ends_with("lch") {
        polar([l, channel(a, chroma)?, hue(b)?])
    } else {
        [l, channel(a, side)?, channel(b, side)?]
    };
    Some(if ok {
        Color::from_oklab(lab, args.alpha)
    } else {
        modern(from_lab(lab), args.alpha)
    })
}

fn predefined(space: &str, body: &str) -> Option<Color> {
    let args = arguments(body)?;
    let [r, g, b] = args.parts[..] else {
        return None;
    };
    if args.commas {
        return None;
    }
    let rgb = [channel(r, 1.0)?, channel(g, 1.0)?, channel(b, 1.0)?];
    let srgb = match space {
        "srgb" => rgb,
        "srgb-linear" => rgb.map(from_linear),
        "display-p3" => from_xyz(multiply(&P3_TO_XYZ, rgb.map(to_linear))),
        "rec2020" => from_xyz(multiply(&REC2020_TO_XYZ, rgb.map(rec2020_to_linear))),
        _ => return None,
    };
    Some(modern(srgb, args.alpha))
}

pub(crate) fn css(s: &str) -> Option<Rgba> {
    read(s).color().map(Rgba::from)
}

pub(super) fn read(s: &str) -> Read {
    let lower = s.trim().to_ascii_lowercase();
    if let Some((name, body)) = lower.strip_suffix(')').and_then(|s| s.split_once('(')) {
        return function(name, body);
    }
    if SYSTEM.contains(&lower.as_str()) {
        return Read::Unsupported;
    }
    let found = match lower.strip_prefix('#') {
        Some(hex) => hexadecimal(hex),
        None if lower == "transparent" => Some(Rgba::TRANSPARENT),
        None => NAMED
            .binary_search_by(|(n, _)| n.cmp(&lower.as_str()))
            .ok()
            .map(|i| Rgba::hex(NAMED[i].1)),
    };
    found.map_or(Read::Invalid, |c| Read::Color(c.into()))
}

fn hexadecimal(hex: &str) -> Option<Rgba> {
    if hex.len() == 4 && hex.is_ascii() {
        let d = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|v| v * 17);
        return Some(Rgba {
            r: d(0)?,
            g: d(1)?,
            b: d(2)?,
            a: d(3)?,
        });
    }
    Rgba::parse_hex(&format!("#{hex}"))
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
    fn color_names_are_sorted_for_the_binary_search() {
        assert!(NAMED.is_sorted_by(|a, b| a.0 < b.0));
    }
}
