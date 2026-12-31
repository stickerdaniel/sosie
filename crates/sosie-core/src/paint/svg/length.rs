use super::path::number_end;
use super::transform::Unusable;
use std::fmt;

const MAX_DEPTH: usize = 100;
const MAX_TERMS: usize = 8;
const MAX_ARGS: usize = 256;
const LONGEST: f64 = 33_554_429.0;
const ABSOLUTE: [(&str, f64); 8] = [
    ("", 1.0),
    ("px", 1.0),
    ("pt", 96.0 / 72.0),
    ("pc", 16.0),
    ("in", 96.0),
    ("cm", 96.0 / 2.54),
    ("mm", 96.0 / 25.4),
    ("q", 96.0 / 101.6),
];
const FONT: [&str; 6] = ["cap", "ch", "em", "ex", "ic", "lh"];
const VIEW: [&str; 6] = ["b", "h", "i", "max", "min", "w"];
const UNREAD: [&str; 32] = [
    "acos",
    "anchor-size",
    "asin",
    "atan",
    "atan2",
    "attr",
    "calc-size",
    "container-progress",
    "cos",
    "e",
    "env",
    "exp",
    "hypot",
    "if",
    "infinity",
    "-infinity",
    "log",
    "media-progress",
    "mod",
    "nan",
    "pi",
    "pow",
    "progress",
    "random",
    "rem",
    "round",
    "sibling-count",
    "sibling-index",
    "sign",
    "sin",
    "sqrt",
    "tan",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Part {
    px: f64,
    percent: f64,
}

impl Part {
    fn map(self, f: impl Fn(f64) -> f64) -> Part {
        Part {
            px: f(self.px),
            percent: f(self.percent),
        }
    }

    fn plus(self, by: Part) -> Part {
        Part {
            px: self.px + by.px,
            percent: self.percent + by.percent,
        }
    }

    fn of(self, side: f32) -> f32 {
        let part = side * self.percent as f32 / 100.0;
        match (self.px, self.percent) {
            (px, 0.0) => px as f32,
            (0.0, _) => part,
            (px, _) => px as f32 + part,
        }
    }
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match (self.px, self.percent) {
            (px, 0.0) => write!(f, "{px}px"),
            (0.0, percent) => write!(f, "{percent}%"),
            (px, percent) => write!(f, "calc({px}px + {percent}%)"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Length {
    low: Option<Part>,
    mid: Part,
    high: Option<Part>,
}

impl From<Part> for Length {
    fn from(mid: Part) -> Length {
        Length {
            mid,
            ..Length::default()
        }
    }
}

impl fmt::Display for Length {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mid = self.mid;
        match (self.low, self.high) {
            (None, None) => write!(f, "{mid}"),
            (Some(low), None) => write!(f, "max({low},{mid})"),
            (None, Some(high)) => write!(f, "min({mid},{high})"),
            (Some(low), Some(high)) => write!(f, "clamp({low},{mid},{high})"),
        }
    }
}

impl Length {
    pub const fn new(value: f64, percent: bool) -> Length {
        let (px, percent) = if percent { (0.0, value) } else { (value, 0.0) };
        Length {
            low: None,
            mid: Part { px, percent },
            high: None,
        }
    }

    pub fn sum(px: f64, percent: f64) -> Length {
        Length::from(Part { px, percent })
    }

    pub fn is_straight(self) -> bool {
        self.linear().is_some()
    }

    pub fn of(self, side: f32) -> f32 {
        let mid = self.mid.of(side);
        let mid = self.high.map_or(mid, |high| mid.min(high.of(side)));
        self.low.map_or(mid, |low| mid.max(low.of(side)))
    }

    pub fn is_share(self) -> bool {
        self.linear()
            .is_some_and(|part| part.px == 0.0 && part.percent != 0.0)
    }

    pub fn px(self) -> Option<f64> {
        let part = self.linear().filter(|part| part.percent == 0.0);
        part.map(|part| part.px)
    }

    fn linear(self) -> Option<Part> {
        (self.low.is_none() && self.high.is_none()).then_some(self.mid)
    }

    fn map(self, f: impl Fn(Part) -> Part) -> Length {
        Length {
            low: self.low.map(&f),
            mid: f(self.mid),
            high: self.high.map(&f),
        }
    }

    fn scaled(self, by: f64) -> Option<Length> {
        let scaled = self.map(|part| part.map(|v| v * by));
        match by < 0.0 {
            true if self.low.is_some() && self.high.is_some() => None,
            true => Some(Length {
                low: scaled.high,
                high: scaled.low,
                ..scaled
            }),
            false => Some(scaled),
        }
    }

    fn plus(self, by: Length) -> Option<Length> {
        match (self.linear(), by.linear()) {
            (_, Some(part)) => Some(self.map(|own| own.plus(part))),
            (Some(part), None) => Some(by.map(|own| own.plus(part))),
            (None, None) => None,
        }
    }

    pub fn mix(self, to: Length, t: f64) -> Option<Length> {
        if let (Some(a), Some(b)) = (self.linear(), to.linear()) {
            let blend = |a: f64, b: f64| a + (b - a) * t;
            return Some(Length::from(Part {
                px: blend(a.px, b.px),
                percent: blend(a.percent, b.percent),
            }));
        }
        self.scaled(1.0 - t)?.plus(to.scaled(t)?)
    }

    pub fn at_least(self, low: Length) -> Option<Length> {
        if self.high.is_none() {
            return outermost(&[low, self], -1.0);
        }
        let low = match self.low {
            Some(own) => outermost(&[own.into(), low], -1.0)?,
            None => low,
        };
        let low = Some(low.linear()?);
        Some(Length { low, ..self })
    }

    fn is_finite(self) -> bool {
        (self.mid.px as f32).is_finite() && (self.mid.percent as f32).is_finite()
    }

    fn within_reach(self) -> Length {
        let near = |v: f64| match v.is_nan() {
            true => 0.0,
            false => v.clamp(-LONGEST, LONGEST),
        };
        self.map(|part| part.map(near))
    }
}

fn outermost(values: &[Length], sign: f64) -> Option<Length> {
    let wins =
        |a: Part, b: Part| sign * a.px <= sign * b.px && sign * a.percent <= sign * b.percent;
    let mut kept: Vec<Part> = Vec::new();
    for value in values {
        let (own, other) = match sign > 0.0 {
            true => (value.high, value.low),
            false => (value.low, value.high),
        };
        if other.is_some() || kept.len() > MAX_TERMS {
            return None;
        }
        for part in [Some(value.mid), own].into_iter().flatten() {
            if !kept.iter().any(|&k| wins(k, part)) {
                kept.retain(|&k| !wins(part, k));
                kept.push(part);
            }
        }
    }
    let (mid, bound) = match kept[..] {
        [mid] => (mid, None),
        [mid, bound] => (mid, Some(bound)),
        _ => return None,
    };
    let (low, high) = if sign > 0.0 {
        (None, bound)
    } else {
        (bound, None)
    };
    Some(Length { low, mid, high })
}

pub(super) struct Scale {
    pub em: Option<f64>,
    pub side: Option<f64>,
    pub other: Option<f64>,
}

impl Scale {
    pub const ANY: Scale = Scale {
        em: Some(1.0),
        side: None,
        other: Some(1.0),
    };
    pub const SIDE: Scale = Scale {
        side: Some(1.0),
        ..Scale::ANY
    };
    pub const FIXED: Scale = Scale {
        em: None,
        side: None,
        other: None,
    };

    pub fn of(em: f32) -> Scale {
        Scale {
            em: Some(em.into()),
            ..Scale::FIXED
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Read {
    pub length: Length,
    pub is_number: bool,
    pub is_percent: bool,
    pub is_function: bool,
}

impl Read {
    pub fn size(self) -> Result<Length, Unusable> {
        match self.is_function {
            true => {
                let size = self.length.at_least(Length::default());
                size.ok_or(Unusable::Unsupported)
            }
            false if self.length.of(1.0) < 0.0 => Err(Unusable::Invalid),
            false => Ok(self.length),
        }
    }
}

pub(super) fn is_function(s: &str) -> bool {
    number_end(s.trim_start().as_bytes()) == 0 && s.contains('(')
}

pub(super) fn has_relative(s: &str) -> bool {
    let mut rest = s;
    while !rest.is_empty() {
        let number = number_end(rest.as_bytes());
        let unit = unit_end(&rest[number..]);
        if number > 0 && is_relative(&rest[number..number + unit].to_ascii_lowercase()) {
            return true;
        }
        let first = rest.chars().next().map_or(0, char::len_utf8);
        rest = &rest[(number + unit).max(first)..];
    }
    false
}

pub(super) fn is_relative(unit: &str) -> bool {
    FONT.contains(&unit.strip_prefix('r').unwrap_or(unit)) || view(unit).is_some()
}

pub(super) fn view(unit: &str) -> Option<&str> {
    let own = || unit.strip_prefix(['d', 'l', 's']).unwrap_or(unit);
    let side = unit.strip_prefix("cq").or_else(|| own().strip_prefix('v'));
    side.filter(|side| VIEW.contains(side))
}

pub(super) fn end(s: &str) -> usize {
    let number = number_end(s.as_bytes());
    let name = number + unit_end(&s[number..]);
    match s[name..].strip_prefix('(') {
        Some(args) if number == 0 => closing(args).map_or(s.len(), |end| name + end + 2),
        _ => name,
    }
}

pub(super) fn closing(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    let ends = |c: char| match c {
        '(' => {
            depth += 1;
            false
        }
        ')' if depth > 0 => {
            depth -= 1;
            false
        }
        c => c == ')',
    };
    s.find(ends)
}

pub(super) fn unit_end(s: &str) -> usize {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii();
    match s.starts_with('%') {
        true => 1,
        false => s.find(|c| !part(c)).unwrap_or(s.len()),
    }
}

pub(super) fn read(s: &str, scale: &Scale) -> Result<Read, Unusable> {
    let s = s.trim().to_ascii_lowercase();
    if s.starts_with('(') {
        return Err(Unusable::Invalid);
    }
    if s.contains("/*") {
        return Err(Unusable::Unsupported);
    }
    let mut reader = Reader { rest: &s, scale };
    let value = reader.value(0)?;
    match reader.rest.trim_start() {
        "" if value.is_function || !value.length.is_finite() => Ok(Read {
            length: value.length.within_reach(),
            ..value
        }),
        "" => Ok(value),
        _ => Err(Unusable::Invalid),
    }
}

struct Reader<'s> {
    rest: &'s str,
    scale: &'s Scale,
}

impl<'s> Reader<'s> {
    fn spaces(&mut self) -> bool {
        let before = self.rest.len();
        self.rest = self.rest.trim_ascii_start();
        self.rest.len() < before
    }

    fn take(&mut self, len: usize) -> &'s str {
        let (taken, rest) = self.rest.split_at(len);
        self.rest = rest;
        taken
    }

    fn operator(&self, wanted: [char; 2]) -> Option<char> {
        let next = self.rest.trim_ascii_start().chars().next();
        next.filter(|c| wanted.contains(c))
    }

    fn closed(&mut self) -> Result<(), Unusable> {
        self.spaces();
        match self.rest.chars().next() {
            None => Ok(()),
            Some(')') => {
                self.take(1);
                Ok(())
            }
            _ => Err(Unusable::Invalid),
        }
    }

    fn sum(&mut self, depth: usize) -> Result<Read, Unusable> {
        if depth >= MAX_DEPTH {
            return Err(Unusable::Invalid);
        }
        let mut total = self.product(depth)?;
        while let Some(operator) = self.operator(['+', '-']) {
            let before = self.spaces();
            self.take(1);
            if !before || !self.spaces() {
                return Err(Unusable::Invalid);
            }
            let by = self.product(depth)?;
            if by.is_number != total.is_number {
                return Err(Unusable::Invalid);
            }
            let sign = if operator == '-' { -1.0 } else { 1.0 };
            let signed = by.length.scaled(sign);
            let length = signed.and_then(|by| total.length.plus(by));
            total.length = length.ok_or(Unusable::Unsupported)?;
            total.is_percent &= by.is_percent;
        }
        Ok(total)
    }

    fn product(&mut self, depth: usize) -> Result<Read, Unusable> {
        self.spaces();
        let mut total = self.value(depth)?;
        while let Some(operator) = self.operator(['*', '/']) {
            self.spaces();
            self.take(1);
            self.spaces();
            let by = self.value(depth)?;
            let (of, by) = match operator {
                '/' if !by.is_number => return Err(Unusable::Unsupported),
                '/' => (total, 1.0 / by.length.mid.px),
                _ if by.is_number => (total, by.length.mid.px),
                _ if total.is_number => (by, total.length.mid.px),
                _ => return Err(Unusable::Unsupported),
            };
            let length = of.length.scaled(by).ok_or(Unusable::Unsupported)?;
            total = Read { length, ..of };
        }
        Ok(total)
    }

    fn value(&mut self, depth: usize) -> Result<Read, Unusable> {
        let end = number_end(self.rest.as_bytes());
        if end > 0 {
            return self.literal(end);
        }
        let name = self.take(unit_end(self.rest));
        let is_function = self.rest.starts_with('(');
        if UNREAD.contains(&name) && (is_function || depth > 0) {
            return Err(Unusable::Unsupported);
        }
        if !is_function {
            return Err(Unusable::Invalid);
        }
        self.take(1);
        let mut args = Vec::new();
        loop {
            if args.len() == MAX_ARGS {
                return Err(Unusable::Unsupported);
            }
            args.push(self.sum(depth + 1)?);
            if self.operator([',', ',']).is_none() {
                break;
            }
            self.spaces();
            self.take(1);
        }
        self.closed()?;
        let is_number = args[0].is_number;
        if args.iter().any(|arg| arg.is_number != is_number) {
            return Err(Unusable::Invalid);
        }
        let is_percent = args.iter().all(|arg| arg.is_percent);
        let args: Vec<Length> = args.iter().map(|arg| arg.length).collect();
        let length = match (name, &args[..]) {
            ("" | "calc" | "-webkit-calc", &[own]) => Some(own),
            ("min", args) => outermost(args, 1.0),
            ("max", args) => outermost(args, -1.0),
            ("clamp", &[low, own, high]) => {
                outermost(&[own, high], 1.0).and_then(|own| own.at_least(low))
            }
            ("abs", &[own]) => own
                .scaled(-1.0)
                .and_then(|turned| outermost(&[own, turned], -1.0)),
            _ => return Err(Unusable::Invalid),
        };
        let length = length.ok_or(Unusable::Unsupported)?;
        Ok(Read {
            length,
            is_number,
            is_percent,
            is_function: true,
        })
    }

    fn literal(&mut self, end: usize) -> Result<Read, Unusable> {
        let number = self.take(end);
        if number.split('e').any(|part| part.ends_with('.')) {
            return Err(Unusable::Invalid);
        }
        let value: f64 = number.parse().map_err(|_| Unusable::Invalid)?;
        let unit = self.take(unit_end(self.rest));
        let px = |factor: Option<f64>| {
            let factor = factor.ok_or(Unusable::Unsupported)?;
            Ok(Length::new(value * factor, false))
        };
        let length = match unit {
            "%" => match self.scale.side {
                Some(side) => px(Some(side / 100.0)),
                None => Ok(Length::new(value, true)),
            },
            "em" => px(self.scale.em),
            unit if is_relative(unit) => px(self.scale.other),
            unit => match ABSOLUTE.iter().find(|(name, _)| *name == unit) {
                Some((_, factor)) => px(Some(*factor)),
                None => Err(Unusable::Invalid),
            },
        };
        Ok(Read {
            length: length?,
            is_number: unit.is_empty(),
            is_percent: unit == "%",
            is_function: false,
        })
    }
}
