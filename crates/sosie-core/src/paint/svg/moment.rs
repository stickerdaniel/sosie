use super::blend;
use super::color::{self, Color, Read};
use super::length::{self, Scale};
use super::path::number_end;
use super::style::{self, Decl, SLOTS};
use super::syntax;
use super::transform::{self, Length, Operation};
use super::vars::{Scope, Vars};
use crate::color::Rgba;
use crate::github::html::{Node, NodeId, Tree};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

pub(crate) const MOMENT: f64 = 8.5;
pub(super) const MAX_UNITS: usize = 1 << 19;
const UNIT_WORK: u64 = 64;
const ELEMENT_UNITS: usize = 256;
const ENTRY_UNITS: usize = 64;
const OPERATION_UNITS: usize = 8;
const READ_UNITS: usize = 8;

const LONGHANDS: [&str; 8] = [
    "animation-name",
    "animation-delay",
    "animation-direction",
    "animation-duration",
    "animation-fill-mode",
    "animation-iteration-count",
    "animation-play-state",
    "animation-timing-function",
];
const INITIAL: [&str; 8] = ["none", "0s", "normal", "0s", "none", "1", "running", "ease"];
const NAME: usize = 0;
const DELAY: usize = 1;
const DIRECTION: usize = 2;
const DURATION: usize = 3;
const FILL: usize = 4;
const COUNT: usize = 5;
const STATE: usize = 6;
const EASING: usize = 7;
const RESERVED: [&str; 7] = [
    "none",
    "default",
    "inherit",
    "initial",
    "revert",
    "revert-layer",
    "unset",
];
const ANIMATED: [&str; 7] = [
    "fill",
    "fill-opacity",
    "font-size",
    "offset-distance",
    "opacity",
    "stroke-dashoffset",
    "transform",
];

struct Frame {
    at: f64,
    decls: Range<usize>,
}

pub(super) struct Keyframes {
    frames: Vec<Frame>,
    props: BTreeSet<u8>,
    units: usize,
    lost: bool,
    unread: Option<&'static str>,
    prefixed: bool,
}

#[derive(Default)]
pub(super) struct Rules {
    named: HashMap<String, Keyframes>,
    units: usize,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.named.is_empty()
    }
}

pub(super) fn identifier(s: &str) -> bool {
    let mut rest = s.trim_start_matches('-').chars();
    let start = |c: char| c.is_ascii_alphabetic() || matches!(c, '_' | '\\') || !c.is_ascii();
    let part = |c: char| start(c) || c.is_ascii_digit() || c == '-';
    (s.starts_with("--") || rest.next().is_some_and(start)) && rest.all(part)
}

pub(super) fn keyframes_name(prelude: &str) -> Option<(&str, bool)> {
    let (rule, name) = prelude.split_once(|c: char| c.is_ascii_whitespace())?;
    let name = name.trim();
    let free = !one_of(name, &RESERVED);
    match rule.to_ascii_lowercase().as_str() {
        "@keyframes" if free => Some((name, false)),
        "@-webkit-keyframes" if free => Some((name, true)),
        _ => None,
    }
}

pub(super) fn keyframes(
    (name, prefixed): (&str, bool),
    body: &str,
    unread: Option<&'static str>,
    decls: &mut Vec<Decl>,
    rules: &mut Rules,
) {
    if prefixed && rules.named.get(name).is_some_and(|known| !known.prefixed) {
        return;
    }
    let mut out = Keyframes {
        frames: Vec::new(),
        props: BTreeSet::new(),
        units: 0,
        lost: false,
        unread,
        prefixed,
    };
    for (offsets, body) in syntax::rules(body) {
        let plain = syntax::items(body, false).filter(|d| !d.contains(['!', '{']));
        let plain: Vec<&str> = plain.collect();
        let body = &plain.join(";");
        let start = decls.len();
        style::declarations(syntax::items(body, true), style::Origin::Sheet, decls);
        let own = start..decls.len();
        out.lost |= decls[own.clone()].iter().any(|d| d.missing) || unknown(body);
        for prop in decls[own.clone()].iter().map(|d| d.prop) {
            match style::name(prop) {
                name if name == LONGHANDS[EASING] => {}
                name if ANIMATED.contains(&name) => _ = out.props.insert(prop),
                _ => out.lost = true,
            }
        }
        let units = 1 + decls[own.clone()]
            .iter()
            .map(|d| d.value.len())
            .sum::<usize>();
        for at in offsets.split(',').filter_map(offset) {
            rules.units += units + READ_UNITS * (1 + own.len());
            if rules.units > MAX_UNITS {
                out.unread = Some("animation");
                break;
            }
            out.units += units;
            out.frames.push(Frame {
                at,
                decls: own.clone(),
            });
        }
        if rules.units > MAX_UNITS {
            break;
        }
    }
    out.frames.sort_by(|a, b| a.at.total_cmp(&b.at));
    rules.named.insert(name.to_string(), out);
}

fn offset(s: &str) -> Option<f64> {
    let s = s.trim().to_ascii_lowercase();
    match s.as_str() {
        "from" => Some(0.0),
        "to" => Some(1.0),
        _ => {
            let at = number(s.strip_suffix('%')?)? / 100.0;
            (0.0..=1.0).contains(&at).then_some(at)
        }
    }
}

fn unknown(body: &str) -> bool {
    let names = syntax::items(body, false).filter_map(|d| d.split_once(':'));
    let names: HashSet<String> = names
        .map(|(name, _)| name.trim().to_ascii_lowercase())
        .collect();
    names.iter().any(|name| {
        let plain = ["-webkit-", "-moz-", "-ms-", "-o-"]
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix));
        match plain {
            Some(plain) => !names.contains(plain),
            None => style::property(name).is_none(),
        }
    })
}

pub(super) fn split(s: &str, by: fn(char) -> bool) -> impl Iterator<Item = &str> {
    let mut rest = Some(s);
    std::iter::from_fn(move || {
        let s = rest.take()?;
        let mut depth = 0i32;
        for (i, c) in s.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                c if depth == 0 && by(c) => {
                    rest = Some(&s[i + c.len_utf8()..]);
                    return Some(s[..i].trim());
                }
                _ => {}
            }
        }
        Some(s.trim())
    })
}

pub(super) fn closing(s: &str) -> usize {
    let mut depth = 0usize;
    let end = s.bytes().position(|b| match b {
        b'(' => {
            depth += 1;
            false
        }
        b')' if depth == 0 => true,
        b')' => {
            depth -= 1;
            false
        }
        _ => false,
    });
    end.unwrap_or(s.len())
}

pub(super) fn items(list: &str) -> impl Iterator<Item = &str> {
    split(list, |c| c == ',')
}

pub(super) fn words(s: &str) -> impl Iterator<Item = &str> {
    split(s, |c| c.is_ascii_whitespace()).filter(|word| !word.is_empty())
}

fn number(s: &str) -> Option<f64> {
    let whole = !s.is_empty() && number_end(s.as_bytes()) == s.len();
    let value = whole.then(|| s.parse::<f64>().ok())?;
    value.filter(|v| v.is_finite())
}

fn seconds(s: &str) -> Option<f64> {
    let (value, unit) = s.split_at(number_end(s.as_bytes()));
    let scale = match unit {
        "s" | "S" => 1.0,
        _ if unit.eq_ignore_ascii_case("ms") => 1000.0,
        _ => return None,
    };
    number(value).map(|v| v / scale)
}

fn one_of(s: &str, all: &[&str]) -> bool {
    all.iter().any(|v| v.eq_ignore_ascii_case(s))
}

fn fits(slot: usize, v: &str) -> bool {
    match slot {
        NAME => identifier(v),
        DELAY => seconds(v).is_some(),
        DIRECTION => one_of(v, &["normal", "reverse", "alternate", "alternate-reverse"]),
        DURATION => seconds(v).is_some_and(|v| v >= 0.0),
        FILL => one_of(v, &["none", "forwards", "backwards", "both"]),
        COUNT => one_of(v, &["infinite"]) || number(v).is_some_and(|v| v >= 0.0),
        STATE => one_of(v, &["running", "paused"]),
        _ => timing(v).is_some(),
    }
}

fn entry(s: &str) -> Option<[Option<&str>; 8]> {
    let order = [DURATION, EASING, DELAY, COUNT, DIRECTION, FILL, STATE, NAME];
    let mut own = [None; 8];
    for part in words(s) {
        let slot = order
            .into_iter()
            .find(|&k| own[k].is_none() && fits(k, part))?;
        own[slot] = Some(part);
    }
    own.iter().any(Option::is_some).then_some(own)
}

fn unread(v: &str) -> bool {
    let known = |f: &str| f.ends_with("cubic-bezier") || f.ends_with("steps");
    let functions = v.match_indices('(').any(|(i, _)| !known(&v[..i]));
    functions || one_of(v, &RESERVED[1..])
}

pub(super) fn valid(prop: &str, value: &str) -> bool {
    let slot = LONGHANDS.iter().position(|p| *p == prop);
    match slot {
        Some(slot) => unread(value) || items(value).all(|v| fits(slot, v)),
        None if prop == "animation" => unread(value) || items(value).all(|v| entry(v).is_some()),
        None => true,
    }
}

fn shorthand(value: &str) -> Option<[Vec<&str>; 8]> {
    let mut lists: [Vec<&str>; 8] = Default::default();
    for own in items(value).map(entry) {
        for ((list, own), initial) in lists.iter_mut().zip(own?).zip(INITIAL) {
            list.push(own.unwrap_or(initial));
        }
    }
    Some(lists)
}

#[derive(Clone, Copy)]
enum Timing {
    Cubic([f64; 4]),
    Steps { count: f64, first: f64, jumps: f64 },
}

fn timing(s: &str) -> Option<Timing> {
    let steps = |count: f64, first: f64, jumps: f64| Timing::Steps {
        count,
        first,
        jumps,
    };
    let Some(call) = s.strip_suffix(')') else {
        let named = [
            ("linear", Timing::Cubic([0.0, 0.0, 1.0, 1.0])),
            ("ease", Timing::Cubic([0.25, 0.1, 0.25, 1.0])),
            ("ease-in", Timing::Cubic([0.42, 0.0, 1.0, 1.0])),
            ("ease-out", Timing::Cubic([0.0, 0.0, 0.58, 1.0])),
            ("ease-in-out", Timing::Cubic([0.42, 0.0, 0.58, 1.0])),
            ("step-start", steps(1.0, 1.0, 1.0)),
            ("step-end", steps(1.0, 0.0, 1.0)),
        ];
        let own = named.iter().find(|(name, _)| name.eq_ignore_ascii_case(s));
        return own.map(|&(_, timing)| timing);
    };
    let call = call.to_ascii_lowercase();
    let (name, args) = call.split_once('(')?;
    let args: Vec<&str> = args.split(',').map(str::trim).collect();
    Some(match (name, args.as_slice()) {
        ("cubic-bezier", [x1, y1, x2, y2]) => {
            let points = [number(x1)?, number(y1)?, number(x2)?, number(y2)?];
            let inside = |x: f64| (0.0..=1.0).contains(&x);
            (inside(points[0]) && inside(points[2])).then_some(Timing::Cubic(points))?
        }
        ("steps", [count, at @ ..]) if at.len() < 2 => {
            let n = number(count).filter(|n| *n >= 1.0 && n.fract() == 0.0)?;
            match at.first().copied().unwrap_or("end") {
                "end" | "jump-end" => steps(n, 0.0, n),
                "start" | "jump-start" => steps(n, 1.0, n),
                "jump-none" if n > 1.0 => steps(n, 0.0, n - 1.0),
                "jump-both" => steps(n, 1.0, n + 1.0),
                _ => return None,
            }
        }
        _ => return None,
    })
}

impl Timing {
    fn at(self, x: f64, before: bool) -> f64 {
        match self {
            Timing::Steps {
                count,
                first,
                jumps,
            } => {
                let step = x * count;
                let less = f64::from(u8::from(before && step.fract() == 0.0));
                ((step.floor() + first - less) / jumps).clamp(0.0, 1.0)
            }
            Timing::Cubic([x1, y1, x2, y2]) => {
                if (x1, x2) == (y1, y2) {
                    return x;
                }
                let curve = |a: f64, b: f64, t: f64| {
                    let c = 3.0 * a;
                    let b = 3.0 * (b - a) - c;
                    ((1.0 - c - b) * t + b) * t * t + c * t
                };
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..50 {
                    let mid = (low + high) / 2.0;
                    if curve(x1, x2, mid) < x {
                        low = mid;
                    } else {
                        high = mid;
                    }
                }
                curve(y1, y2, (low + high) / 2.0)
            }
        }
    }
}

struct Run {
    delay: f64,
    direction: String,
    duration: f64,
    fill: String,
    count: f64,
    paused: bool,
    timing: Timing,
}

impl Run {
    fn read(lists: &[Vec<&str>; 8], i: usize) -> Option<Run> {
        let get = |k: usize| Some(lists[k][i % lists[k].len()]).filter(|v| fits(k, v));
        Some(Run {
            delay: seconds(get(DELAY)?)?,
            direction: get(DIRECTION)?.to_ascii_lowercase(),
            duration: seconds(get(DURATION)?)?,
            fill: get(FILL)?.to_ascii_lowercase(),
            count: number(get(COUNT)?).unwrap_or(f64::INFINITY),
            paused: get(STATE)?.eq_ignore_ascii_case("paused"),
            timing: timing(get(EASING)?)?,
        })
    }

    fn progress(&self, now: f64) -> Option<(f64, bool)> {
        let local = if self.paused { 0.0 } else { now } - self.delay;
        let active = match self.duration {
            0.0 => 0.0,
            duration => duration * self.count,
        };
        let after = local >= active;
        let overall = if local < 0.0 {
            matches!(self.fill.as_str(), "backwards" | "both").then_some(0.0)?
        } else if after {
            matches!(self.fill.as_str(), "forwards" | "both").then_some(self.count)?
        } else {
            local / self.duration
        };
        let whole = overall.floor();
        let (turn, part) = if after && overall > 0.0 && whole == overall {
            (whole - 1.0, 1.0)
        } else if whole.is_finite() {
            (whole, overall - whole)
        } else {
            (whole, 0.0)
        };
        let odd = turn % 2.0 == 1.0;
        let back = match self.direction.as_str() {
            "reverse" => true,
            "alternate" => odd,
            "alternate-reverse" => !odd && turn.is_finite(),
            _ => false,
        };
        Some((if back { 1.0 - part } else { part }, local < 0.0))
    }
}

#[derive(Clone)]
enum Value {
    Color(Color),
    Length(Length),
    Number(f64),
    Paint(String),
    Transform(Vec<Operation>),
}

impl Value {
    fn read(prop: &str, s: &str) -> Option<Value> {
        let s = s.trim();
        match prop {
            "fill" => match color::read(s) {
                Read::Color(c) => c.legacy.then_some(Value::Color(c)),
                _ if s == "none" || style::url(s).is_some() => Some(Value::Paint(s.to_string())),
                _ => None,
            },
            "fill-opacity" | "opacity" => match s.strip_suffix('%') {
                Some(v) => number(v).map(|v| Value::Number(v / 100.0)),
                None => number(s).map(Value::Number),
            },
            "offset-distance" => transform::distance(s, &Scale::FIXED)
                .ok()
                .map(Value::Length),
            "transform" => transform::css(s).ok().map(Value::Transform),
            _ => {
                let own = length::read(s, &Scale::FIXED).ok()?;
                own.length.px().map(Value::Number)
            }
        }
    }

    fn mix(self, to: Value, t: f64) -> Option<Value> {
        let blend = |a: f64, b: f64| a + (b - a) * t;
        Some(match (self, to) {
            (Value::Length(a), Value::Length(b)) => Value::Length(a.mix(b, t)?),
            (Value::Number(a), Value::Number(b)) => Value::Number(blend(a, b)),
            (Value::Transform(a), Value::Transform(b)) => {
                Value::Transform(blend::lists(&a, &b, t)?)
            }
            (Value::Color(a), Value::Color(b)) => {
                let alpha = blend(a.alpha.into(), b.alpha.into()).clamp(0.0, 1.0) as f32;
                let srgb = std::array::from_fn(|k| {
                    let light = blend((a.srgb[k] * a.alpha).into(), (b.srgb[k] * b.alpha).into());
                    if alpha > 0.0 {
                        light as f32 / alpha
                    } else {
                        0.0
                    }
                });
                Value::Color(Color {
                    srgb,
                    alpha,
                    legacy: true,
                })
            }
            (from, to) => {
                if t < 0.5 {
                    from
                } else {
                    to
                }
            }
        })
    }

    fn units(&self) -> usize {
        match self {
            Value::Color(_) | Value::Length(_) | Value::Number(_) => 1,
            Value::Paint(v) => v.len(),
            Value::Transform(v) => v.len() * OPERATION_UNITS,
        }
    }

    fn write(&self, prop: &str) -> String {
        match self {
            Value::Color(c) => {
                let Rgba { r, g, b, .. } = Rgba::from(*c);
                format!("rgba({r},{g},{b},{})", c.alpha)
            }
            Value::Length(v) => v.to_string(),
            Value::Number(v) if prop == "font-size" => v.max(0.0).to_string(),
            Value::Number(v) => v.to_string(),
            Value::Paint(v) => v.clone(),
            Value::Transform(v) => transform::write(v),
        }
    }
}

pub(super) struct Place<'a, 's> {
    pub tree: &'a Tree,
    pub styles: &'a HashMap<NodeId, Vec<(u8, u32)>>,
    pub decls: &'a [Decl],
    pub slots: &'a [u32; SLOTS],
    pub id: NodeId,
    pub moves: bool,
    pub vars: &'a Vars,
    pub scope: Option<&'a Rc<Scope<'s>>>,
    pub dark: bool,
}

impl<'a> Place<'a, '_> {
    fn declared(&self, prop: &str) -> Option<&'a str> {
        let slot = self.slots[usize::from(style::property(prop)?)];
        self.decls.get(slot as usize).map(|d| d.value.as_str())
    }

    fn value(&self, prop: &str) -> Option<&'a str> {
        let attribute = || self.tree.attr(self.id, prop);
        self.declared(prop).or_else(attribute)
    }
}

pub(super) enum Stop {
    Limit,
    Unread,
}

#[derive(Default)]
pub(super) struct Found {
    pub values: Vec<(u8, String)>,
    pub missing: BTreeSet<&'static str>,
}

pub(super) struct Clock {
    now: f64,
    units: usize,
}

impl Clock {
    pub fn new(now: f64) -> Clock {
        Clock {
            now,
            units: MAX_UNITS,
        }
    }

    pub fn work(&self) -> u64 {
        (MAX_UNITS - self.units) as u64 * UNIT_WORK
    }

    pub fn now(&self) -> f64 {
        self.now
    }

    pub fn take(&mut self, units: usize) -> Result<(), Stop> {
        let left = self.units.checked_sub(units);
        self.units = left.unwrap_or(0);
        left.map(|_| ()).ok_or(Stop::Limit)
    }

    pub fn values(&mut self, rules: &Rules, place: &Place) -> Found {
        let lost = || BTreeSet::from(["animation"]);
        self.element(rules, place).unwrap_or_else(|_| Found {
            values: Vec::new(),
            missing: lost(),
        })
    }

    fn element(&mut self, rules: &Rules, place: &Place) -> Result<Found, Stop> {
        let own = LONGHANDS.map(|p| place.declared(p));
        let short = place.declared("animation");
        let bytes = own.iter().chain([&short]).flatten().map(|v| v.len());
        self.take(ELEMENT_UNITS + bytes.sum::<usize>())?;
        let mut lists = match short {
            Some(v) => {
                self.take(ENTRY_UNITS * (1 + v.matches(',').count()))?;
                shorthand(v).ok_or(Stop::Unread)?
            }
            None => INITIAL.map(|v| vec![v]),
        };
        for (list, own) in lists.iter_mut().zip(own) {
            if let Some(v) = own {
                *list = items(v).collect();
            }
        }
        let other = |prop: &str, usual: &str| place.declared(prop).is_some_and(|v| v != usual);
        let lost = other("animation-composition", "replace") || other("animation-timeline", "auto");
        let held = ANIMATED.iter().filter_map(|p| place.value(p));
        let held = ENTRY_UNITS + held.map(str::len).sum::<usize>();
        let mut missing = BTreeSet::new();
        let mut faded = false;
        let mut out: Vec<(u8, Value)> = Vec::new();
        for (i, name) in lists[NAME].iter().enumerate() {
            let Some(rule) = rules.named.get(*name) else {
                continue;
            };
            self.take(held + rule.units)?;
            let run = Run::read(&lists, i);
            let at = run.as_ref().map(|run| run.progress(self.now));
            if at == Some(None) && !lost {
                continue;
            }
            let (Some(run), Some(Some((x, before))), None, false) = (run, at, rule.unread, lost)
            else {
                missing.insert(rule.unread.unwrap_or("animation"));
                faded |= rule
                    .props
                    .iter()
                    .any(|&prop| style::name(prop) == "opacity");
                continue;
            };
            if rule.lost {
                missing.insert("animation");
            }
            for &prop in &rule.props {
                let placed = ["offset-distance", "transform"].contains(&style::name(prop));
                let moved = !placed || place.moves;
                let held = out.iter().find(|(p, _)| *p == prop).map(|(_, v)| v);
                self.take(held.map_or(0, Value::units))?;
                let held = held.cloned();
                let step = Step {
                    rule,
                    prop,
                    x,
                    before,
                    timing: run.timing,
                };
                match self.value(&step, held, place) {
                    Ok(value) if moved => {
                        out.retain(|(p, _)| *p != prop);
                        out.push((prop, value));
                    }
                    Err(Stop::Limit) => return Err(Stop::Limit),
                    _ => {
                        missing.insert("animation");
                        faded |= style::name(prop) == "opacity";
                    }
                }
            }
        }
        let values: Vec<(u8, String)> = out
            .into_iter()
            .map(|(prop, value)| (prop, value.write(style::name(prop))))
            .collect();
        let shown = values.iter().find(|(p, _)| style::name(*p) == "opacity");
        let shown = shown.map(|(_, v)| v.as_str()).or(place.value("opacity"));
        if !faded && shown.and_then(style::opacity) == Some(0.0) {
            missing.clear();
        }
        Ok(Found { values, missing })
    }

    fn value(&mut self, step: &Step, held: Option<Value>, place: &Place) -> Result<Value, Stop> {
        let prop = style::name(step.prop);
        let easing = style::property(LONGHANDS[EASING]);
        let find = |f: &Frame, p: u8| {
            let mut decls = place.decls[f.decls.clone()].iter();
            decls.find(|d| d.prop == p).map(|d| d.value.as_str())
        };
        let own = |f: &Frame| easing.and_then(|p| find(f, p));
        let mut from: Option<(f64, &str, Option<&str>)> = None;
        let mut to: Option<(f64, &str)> = None;
        for f in &step.rule.frames {
            let Some(v) = find(f, step.prop) else {
                continue;
            };
            if f.at <= step.x && !(f.at >= 1.0 && from.is_some_and(|from| from.0 < 1.0)) {
                from = Some((f.at, v, own(f)));
            } else if to.is_none_or(|to| to.0 == f.at) {
                to = Some((f.at, v));
            }
        }
        let read = |v: &str| {
            let v = place.vars.fill(v, place.scope, || place.dark).ok();
            v.and_then(|v| Value::read(prop, &v)).ok_or(Stop::Unread)
        };
        let start = match (from, to) {
            (Some(from), None) if from.0 >= 1.0 => return read(from.1),
            (Some(_), Some(_)) => None,
            _ => Some(self.start(prop, held, place)?),
        };
        let first = step.rule.frames.iter().filter(|f| f.at == 0.0);
        let (a, first, easing) = match from {
            Some((at, v, easing)) => (at, read(v)?, easing),
            None => (
                0.0,
                start.clone().ok_or(Stop::Unread)?,
                first.filter_map(own).next_back(),
            ),
        };
        let (b, last) = match to {
            Some((at, v)) => (at, read(v)?),
            None => (1.0, start.ok_or(Stop::Unread)?),
        };
        let timing = match easing {
            Some(v) => timing(v).ok_or(Stop::Unread)?,
            None => step.timing,
        };
        let t = timing.at((step.x - a) / (b - a), step.before);
        first.mix(last, t).ok_or(Stop::Unread)
    }

    fn start(&mut self, prop: &str, held: Option<Value>, place: &Place) -> Result<Value, Stop> {
        if let Some(value) = held {
            return Ok(value);
        }
        let read = |v: &str| match Value::read(prop, v) {
            Some(Value::Number(v)) if prop.ends_with("opacity") => {
                Ok(Value::Number(v.clamp(0.0, 1.0)))
            }
            value => value.ok_or(Stop::Unread),
        };
        if let Some(v) = place.declared(prop) {
            return read(v);
        }
        if let Some(v) = place.tree.attr(place.id, prop) {
            return match prop {
                "transform" => Ok(Value::Transform(transform::attribute(v))),
                _ => read(v),
            };
        }
        match prop {
            "offset-distance" => return Ok(Value::Length(Length::default())),
            "transform" => return Ok(Value::Transform(Vec::new())),
            _ => {}
        }
        if prop != "opacity" && self.above(prop, place)?.is_some() {
            return Err(Stop::Unread);
        }
        Ok(match prop {
            "fill" => Value::Color(Rgba::BLACK.into()),
            "font-size" => {
                let family = match place.value("font-family") {
                    Some(own) => Some(own),
                    None => self.above("font-family", place)?,
                };
                Value::Number(style::medium(family).into())
            }
            "stroke-dashoffset" => Value::Number(0.0),
            _ => Value::Number(1.0),
        })
    }

    fn above<'a>(&mut self, prop: &str, place: &Place<'a, '_>) -> Result<Option<&'a str>, Stop> {
        let key = style::property(prop);
        let mut at = place.tree.parent(place.id);
        while let Some(id) = at {
            let Node::Element { attrs, .. } = place.tree.node(id) else {
                break;
            };
            self.take(1 + attrs.len())?;
            let styles = place.styles.get(&id).into_iter().flatten();
            let own = styles.clone().find(|(p, _)| Some(*p) == key);
            let own = own.map(|&(_, i)| place.decls[i as usize].value.as_str());
            if let Some(v) = own.or_else(|| place.tree.attr(id, prop)) {
                return Ok(Some(v));
            }
            at = place.tree.parent(id);
        }
        Ok(None)
    }
}

struct Step<'a> {
    rule: &'a Keyframes,
    prop: u8,
    x: f64,
    before: bool,
    timing: Timing,
}

#[cfg(test)]
mod tests {
    use super::super::Svg;
    use super::*;
    use crate::limits::Limits;

    const TURNED: [f64; 2] = [0.92388, 0.382683];
    const TO: &str = "animation:k 34s linear infinite";
    const HALF: &str = "@keyframes k{from{opacity:.2}to{opacity:.8}}";

    fn parsed(css: &str, body: &str) -> Svg {
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='200' height='100'><style>{css}</style>{body}</svg>");
        let mut work = u64::MAX;
        Svg::parse(
            svg.as_bytes(),
            &Limits::default(),
            &mut work,
            MOMENT,
            &Rc::default(),
        )
        .unwrap()
    }

    fn found(svg: &Svg, prop: &str) -> Vec<f64> {
        let value = svg.value(svg.ids["e"], prop).unwrap_or("1");
        match Value::read(prop, value) {
            Some(Value::Color(c)) => {
                let Rgba { r, g, b, .. } = c.into();
                vec![r.into(), g.into(), b.into(), c.alpha.into()]
            }
            Some(Value::Transform(t)) => {
                let m =
                    tiny_skia::Transform::from(transform::matrix(&t, (200.0, 100.0), (0.0, 0.0)));
                [m.sx, m.ky, m.kx, m.sy, m.tx, m.ty].map(f64::from).to_vec()
            }
            Some(Value::Number(v)) => vec![v],
            _ => panic!("{prop}: {value}"),
        }
    }

    fn near(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.001)
    }

    #[test]
    fn a_missing_keyframe_has_the_value_that_chromium_takes() {
        let [cos, sin] = TURNED;
        let half = 0.5f64.sqrt();
        for (own, attrs, prop, to, want) in [
            ("", "", "opacity", "0", vec![0.75]),
            ("opacity:1.5;", "", "opacity", "0", vec![0.75]),
            ("", "opacity='-1'", "opacity", "1", vec![0.25]),
            ("", "", "fill-opacity", "0", vec![0.75]),
            ("", "", "stroke-dashoffset", "-24", vec![-6.0]),
            (
                "",
                "stroke-dashoffset='100'",
                "stroke-dashoffset",
                "0",
                vec![75.0],
            ),
            ("", "", "font-size", "32px", vec![20.0]),
            (
                "font-family:monospace;",
                "",
                "font-size",
                "32px",
                vec![17.75],
            ),
            (
                "",
                "font-family='monospace'",
                "font-size",
                "32px",
                vec![17.75],
            ),
            (
                "font-family:Consolas,monospace;",
                "",
                "font-size",
                "32px",
                vec![20.0],
            ),
            ("", "", "fill", "#fff", vec![64.0, 64.0, 64.0, 1.0]),
            (
                "fill:transparent;",
                "",
                "fill",
                "#fff",
                vec![255.0, 255.0, 255.0, 0.25],
            ),
            (
                "",
                "",
                "transform",
                "rotate(90deg)",
                vec![cos, sin, -sin, cos, 0.0, 0.0],
            ),
            (
                "",
                "",
                "transform",
                "scale(2)",
                vec![1.25, 0.0, 0.0, 1.25, 0.0, 0.0],
            ),
            (
                "",
                "transform='translate(20 10)'",
                "transform",
                "translate(40px,0)",
                vec![1.0, 0.0, 0.0, 1.0, 25.0, 7.5],
            ),
            (
                "",
                "transform='translate(20-10)'",
                "transform",
                "translate(40px,0)",
                vec![1.0, 0.0, 0.0, 1.0, 25.0, -7.5],
            ),
            (
                "",
                "transform='translate(20 10)rotate(20 9)'",
                "transform",
                "translate(40px,0)",
                vec![1.0, 0.0, 0.0, 1.0, 10.0, 0.0],
            ),
            (
                "",
                "transform='rotate(30)'",
                "transform",
                "rotate(90deg)",
                vec![half, half, -half, half, 0.0, 0.0],
            ),
        ] {
            let css = format!("@keyframes k{{to{{{prop}:{to}}}}}#e{{{own}{TO}}}");
            let svg = parsed(&css, &format!("<text id='e' {attrs}>a</text>"));
            let value = found(&svg, prop);
            assert!(near(&value, &want), "{css} {attrs}: {value:?}");
            assert!(svg.missing.is_empty(), "{css}: {:?}", svg.missing);
        }
        let css = format!("@keyframes k{{to{{font-size:32px}}}}#e{{{TO}}}");
        let svg = parsed(&css, "<g font-family='monospace'><text id='e'>a</text></g>");
        assert_eq!(found(&svg, "font-size"), [17.75]);
    }

    #[test]
    fn keyframes_mix_as_in_chromium() {
        for (prop, frames, want) in [
            ("opacity", "from{opacity:0}to{opacity:3}", vec![0.75]),
            ("opacity", "from{opacity:0%}to{opacity:80%}", vec![0.2]),
            ("opacity", "50%{opacity:0}", vec![0.5]),
            (
                "opacity",
                "0%{opacity:0}0%{opacity:.4}100%{opacity:1}",
                vec![0.55],
            ),
            ("opacity", "0%,50%{opacity:.2}25%,to{opacity:.8}", vec![0.8]),
            (
                "opacity",
                "0%{animation-timing-function:step-end}to{opacity:0}",
                vec![1.0],
            ),
            (
                "opacity",
                "0%{opacity:0;animation-timing-function:ease-in}50%{opacity:1}to{opacity:0}",
                vec![0.315357],
            ),
            (
                "opacity",
                "from,to{opacity:.4;opacity:.2!important}",
                vec![0.4],
            ),
            (
                "transform",
                "from{transform:none}to{transform:translateX(20px) scale(2)}",
                vec![1.25, 0.0, 0.0, 1.25, 5.0, 0.0],
            ),
            (
                "transform",
                "from{transform:translate(10px,0)}to{transform:translate(30px,0) scale(2)}",
                vec![1.25, 0.0, 0.0, 1.25, 15.0, 0.0],
            ),
            (
                "transform",
                "from{transform:translateX(10px)}to{transform:translateY(10px)}",
                vec![1.0, 0.0, 0.0, 1.0, 7.5, 2.5],
            ),
            (
                "transform",
                "from{transform:translate(0,0)}to{transform:translate(-50%,20px)}",
                vec![1.0, 0.0, 0.0, 1.0, -25.0, 5.0],
            ),
        ] {
            let css = format!("@keyframes k{{{frames}}}#e{{{TO}}}");
            let svg = parsed(&css, "<rect id='e'/>");
            let value = found(&svg, prop);
            assert!(near(&value, &want), "{frames}: {value:?}");
        }
    }

    #[test]
    fn steps_and_directions_end_as_in_chromium() {
        let frames = "@keyframes k{from{opacity:0}to{opacity:1}}";
        for (steps, direction, count, after, before) in [
            ("step-start", "reverse", 1, 1.0, 1.0),
            ("step-start", "normal", 1, 1.0, 0.0),
            ("step-end", "reverse", 1, 0.0, 0.0),
            ("step-end", "normal", 1, 1.0, 0.0),
            ("steps(4,start)", "reverse", 1, 0.25, 1.0),
            ("steps(4,start)", "alternate", 2, 0.25, 0.0),
            ("steps(4,start)", "alternate-reverse", 1, 0.25, 1.0),
            ("steps(4,end)", "reverse", 1, 0.0, 0.75),
            ("steps(4,end)", "alternate", 1, 1.0, 0.0),
            ("steps(3,jump-both)", "reverse", 1, 0.25, 0.75),
            ("steps(3,jump-both)", "alternate", 2, 0.25, 0.0),
            ("steps(4,jump-none)", "reverse", 1, 0.0, 1.0),
            ("steps(4,jump-none)", "normal", 1, 1.0, 0.0),
        ] {
            for (delay, want) in [("0s", after), ("20s", before)] {
                let run = format!("k 1s {steps} {delay} {count} {direction} both");
                let svg = parsed(&format!("{frames}#e{{animation:{run}}}"), "<rect id='e'/>");
                assert_eq!(found(&svg, "opacity"), [want], "{run}");
            }
        }
    }

    #[test]
    fn an_animation_runs_as_long_as_in_chromium() {
        for (run, want) in [
            ("k 1s linear 0s 0 normal both", 0.2),
            ("k 1s linear 0s 99999999999 normal both", 0.5),
            ("k 0s linear 0s infinite normal both", 0.8),
            ("k 2s linear 0s 1.5 alternate both", 0.5),
            ("k 1s linear", 1.0),
            ("k 1s linear 20s", 1.0),
            ("k 34s linear 1s infinite paused both", 0.2),
            ("k 34s linear 1s infinite paused", 1.0),
            ("k 10s linear -5s infinite paused", 0.5),
            ("3s linear k 2s infinite", 0.3),
            ("k 17000MS LINEAR INFINITE", 0.5),
            ("k 34s cubic-bezier( .1 , .2 , .3 , .4 ) infinite", 0.394853),
        ] {
            let svg = parsed(&format!("{HALF}#e{{animation:{run}}}"), "<rect id='e'/>");
            let value = found(&svg, "opacity");
            assert!(near(&value, &[want]), "{run}: {value:?}");
        }
    }

    #[test]
    fn rules_and_names_count_as_in_chromium() {
        let run = "animation:k 17s linear infinite";
        for (css, want) in [
            (format!("{HALF}rect{{animation-delay:3s}}#e{{{run}}}"), 0.5),
            (format!("{HALF}rect{{{run}}}#e{{animation-delay:3s}}"), 0.394118),
            (format!("{HALF}#e{{animation-delay:3s;{run}}}"), 0.5),
            (format!("{HALF}#e{{{run};animation-delay:3s}}"), 0.394118),
            (format!("{HALF}#e{{animation:k 1s;animation-delay:3s;{run}}}"), 0.5),
            (format!("{HALF}#e{{{run};animation:none}}"), 1.0),
            (format!("{HALF}#e{{{run};animation:k 9 infinite}}"), 0.5),
            (format!("{HALF}#e{{{run};animation:k 9s,,m 9s}}"), 0.5),
            (format!("{HALF}#e{{{run};animation:k m 9s}}"), 0.5),
            (format!("{HALF}#e{{{run};animation-duration:-9s}}"), 0.5),
            (format!("{HALF}#e{{{run};animation-timing-function:steps(0)}}"), 0.5),
            (format!("{HALF}#e{{animation:\"k\" 17s linear infinite}}"), 1.0),
            (format!("{HALF}#e{{animation:K 17s linear infinite}}"), 1.0),
            (format!("@keyframes \"k\"{{to{{opacity:0}}}}#e{{{run}}}"), 1.0),
            (format!("@keyframes k{{to{{opacity:0}}}}{HALF}#e{{{run}}}"), 0.5),
            (
                format!("{HALF}@-webkit-keyframes k{{to{{opacity:.2}}}}#e{{{run}}}"),
                0.5,
            ),
            (
                format!("@media (prefers-reduced-motion: no-preference){{{HALF}#e{{{run}}}}}"),
                0.5,
            ),
            (
                format!("{HALF}@media (prefers-reduced-motion:reduce){{#e{{animation:none}}}}#e{{{run}}}"),
                0.5,
            ),
            (
                "@keyframes linear{to{opacity:.2}}#e{animation:17s linear linear infinite}"
                    .to_string(),
                0.6,
            ),
            (
                format!("{HALF}@keyframes m{{to{{opacity:0}}}}#e{{{run},m 34s linear infinite}}"),
                0.375,
            ),
        ] {
            let svg = parsed(&css, "<rect id='e'/>");
            let value = found(&svg, "opacity");
            assert!(near(&value, &[want]), "{css}: {value:?}");
            assert!(svg.missing.is_empty(), "{css}: {:?}", svg.missing);
        }
    }

    #[test]
    fn an_animation_that_sosie_cannot_draw_leaves_the_value_and_a_warning() {
        let run = "animation:k 17s linear infinite";
        for (css, body) in [
            (
                "@keyframes k{to{opacity:var(--a)}}".to_string(),
                "<rect id='e'/>",
            ),
            (
                "@keyframes k{to{fill:currentColor}}".to_string(),
                "<rect id='e'/>",
            ),
            (
                "@keyframes k{to{fill:oklch(.6 .2 30)}}".to_string(),
                "<rect id='e'/>",
            ),
            (
                "@keyframes k{to{fill:red}}".to_string(),
                "<g fill='blue'><rect id='e'/></g>",
            ),
            (
                "@keyframes k{to{font-size:2em}}".to_string(),
                "<text id='e'>a</text>",
            ),
            (
                "@keyframes k{to{stroke-width:9}}".to_string(),
                "<rect id='e'/>",
            ),
            (
                "@keyframes k{from{transform:translate(min(9px,50%))}to{transform:translate(max(9px,50%))}}".to_string(),
                "<rect id='e'/>",
            ),
            (
                "@keyframes k{to{transform:translate3d(9px,0,0)}}".to_string(),
                "<rect id='e'/>",
            ),
            (
                "@keyframes k{to{transform:rotate(9deg)}}".to_string(),
                "<pattern id='e'/>",
            ),
            (
                format!("{HALF}#e{{animation-composition:add}}"),
                "<rect id='e'/>",
            ),
            (
                format!(
                    "{HALF}#e{{animation-name:{}}}",
                    "a,".repeat(MAX_UNITS / 2) + "k"
                ),
                "<rect id='e'/>",
            ),
            (
                format!(
                    "{HALF}#e{{animation:{} 9s}}",
                    "a,".repeat(MAX_UNITS / ENTRY_UNITS) + "k"
                ),
                "<rect id='e'/>",
            ),
        ] {
            let svg = parsed(&format!("rect,text,pattern{{{run}}}{css}"), body);
            let name = &css[..css.len().min(80)];
            assert_eq!(svg.missing, BTreeSet::from(["animation"]), "{name}");
            for prop in ["fill", "font-size", "opacity", "transform"] {
                assert_eq!(svg.declared(svg.ids["e"], prop), None, "{name}");
            }
        }
        let css =
            format!("{HALF}@keyframes m{{to{{stroke-width:9}}}}#e{{opacity:0;animation:m 9s}}");
        assert!(parsed(&css, "<rect id='e'/>").missing.is_empty());
        let css = "@keyframes k{to{opacity:var(--a)}}#e{opacity:0;animation:k 9s infinite}";
        assert!(!parsed(css, "<rect id='e'/>").missing.is_empty());
    }

    #[test]
    fn an_image_that_uses_up_the_work_leaves_none_for_the_next() {
        let svg =
            format!("<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'><style>{HALF}#e{{{TO}}}</style><g id='e'/></svg>");
        let parse = |work: &mut u64| {
            let svg = Svg::parse(
                svg.as_bytes(),
                &Limits::default(),
                work,
                MOMENT,
                &Rc::default(),
            );
            svg.is_ok()
        };
        let mut left = u64::MAX;
        assert!(parse(&mut left));
        let mut left = u64::MAX - left - 1;
        assert!(!parse(&mut left));
        assert_eq!(left, 0);
    }

    #[test]
    fn a_long_value_of_another_animation_counts_each_time() {
        let list = "scale(2)".repeat(16_000);
        let css = |n: usize| {
            let more = ",k 9s infinite".repeat(n);
            format!("@keyframes a{{from,to{{transform:{list}}}}}@keyframes k{{50%{{transform:none}}}}#e{{animation:a 9s infinite{more}}}")
        };
        for (n, lost) in [(1, false), (9, true)] {
            let svg = parsed(&css(n), "<rect id='e'/>");
            assert_eq!(svg.missing.contains("animation"), lost, "{n}");
        }
    }

    #[test]
    fn keyframes_past_the_limit_are_not_read() {
        let frames = |n: usize| "0%{opacity:0}".repeat(n);
        for (before, read) in [(1_000, true), (40_000, false)] {
            let css = format!("@keyframes a{{{}}}{HALF}#e{{{TO}}}", frames(before));
            let svg = parsed(&css, "<rect id='e'/>");
            assert_eq!(svg.declared(svg.ids["e"], "opacity").is_some(), read);
            assert_eq!(svg.missing.contains("animation"), !read);
        }
    }

    #[test]
    fn animations_past_the_limit_leave_the_values_without_them() {
        let list = "scale(1.5)".repeat(500);
        let frames = format!("@keyframes k{{from,to{{transform:{list};opacity:.5}}}}");
        let rects = "<rect/>".repeat(60);
        let svg = parsed(&format!("{frames}rect{{animation:k 9s infinite}}"), &rects);
        let rects = svg.tree.children(svg.root).iter().skip(1).copied();
        let shown: Vec<bool> = rects
            .map(|id| svg.declared(id, "opacity").is_some())
            .collect();
        let drawn = shown.iter().filter(|shown| **shown).count();
        assert!((40..60).contains(&drawn), "{drawn}");
        assert!(shown.is_sorted_by(|a, b| a >= b));
        assert_eq!(svg.missing, BTreeSet::from(["animation"]));
    }
}
