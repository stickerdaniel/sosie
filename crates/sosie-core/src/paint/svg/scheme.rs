use super::color::{self, Read};
use super::condition::{after, holds, holds_after_a_type, settle};
use super::moment;
use std::cell::Cell;
use std::rc::Rc;

const CALL: &str = "light-dark(";
const MAX_DEPTH: usize = 16;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tone {
    #[default]
    Unstated,
    Light,
    Dark,
    Both,
}

impl Tone {
    pub fn read(value: &str) -> Option<Tone> {
        let value = value.to_ascii_lowercase();
        let mut words: Vec<&str> = value.split_ascii_whitespace().collect();
        if words == ["normal"] {
            return Some(Tone::Unstated);
        }
        match words[..] {
            [_, .., "only"] => _ = words.pop(),
            ["only", _, ..] => _ = words.remove(0),
            _ => {}
        }
        let reserved = [
            "default",
            "inherit",
            "initial",
            "none",
            "normal",
            "only",
            "revert",
            "revert-layer",
            "unset",
        ];
        let named = |word: &&str| moment::identifier(word) && !reserved.contains(word);
        if words.is_empty() || !words.iter().all(named) {
            return None;
        }
        Some(match (words.contains(&"light"), words.contains(&"dark")) {
            (true, true) => Tone::Both,
            (false, true) => Tone::Dark,
            _ => Tone::Light,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Tone::Unstated => "normal",
            Tone::Light => "light",
            Tone::Dark => "dark",
            Tone::Both => "light dark",
        }
    }

    pub fn of(value: &str, above: Tone) -> Tone {
        if value.eq_ignore_ascii_case("initial") {
            return Tone::Unstated;
        }
        Tone::read(value).unwrap_or(above)
    }
}

fn call(value: &str) -> Option<usize> {
    let inside = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    let bytes = value.as_bytes();
    let starts = |at: &usize| {
        at.checked_sub(1)
            .is_none_or(|before| !inside(bytes[before]))
    };
    let mut windows = bytes.windows(CALL.len()).enumerate();
    windows
        .find(|(at, own)| own.eq_ignore_ascii_case(CALL.as_bytes()) && starts(at))
        .map(|(at, _)| at)
}

pub(super) fn varies(value: &str) -> bool {
    call(value).is_some()
}

pub(super) fn chosen(value: &str, dark: bool) -> Option<String> {
    choose(value, dark, MAX_DEPTH)
}

fn choose(value: &str, dark: bool, depth: usize) -> Option<String> {
    let depth = depth.checked_sub(1)?;
    let (mut out, mut rest) = (String::new(), value);
    while let Some(at) = call(rest) {
        let body = &rest[at + CALL.len()..];
        let end = moment::closing(body);
        let mut parts = moment::items(&body[..end]);
        let (Some(light), Some(other), None) = (parts.next(), parts.next(), parts.next()) else {
            return None;
        };
        let read = |part: &str| {
            let part = choose(part, dark, depth)?;
            let current = part.eq_ignore_ascii_case("currentcolor");
            (current || color::read(&part) != Read::Invalid).then_some(part)
        };
        let (light, other) = (read(light)?, read(other)?);
        out += &rest[..at];
        out += if dark { &other } else { &light };
        rest = body.get(end + 1..).unwrap_or_default();
    }
    Some(out + rest)
}

#[derive(Default)]
pub(crate) struct Scheme {
    dark: bool,
    read: Cell<bool>,
}

impl Scheme {
    pub fn new(dark: bool) -> Scheme {
        Scheme {
            dark,
            read: Cell::new(false),
        }
    }

    pub fn is_read(&self) -> bool {
        self.read.get()
    }

    fn is_dark(&self) -> bool {
        self.read.set(true);
        self.dark
    }

    pub(super) fn darkens(&self, tone: Tone) -> bool {
        tone == Tone::Dark || tone == Tone::Both && self.is_dark()
    }

    pub(super) fn inside(self: &Rc<Scheme>, tone: Tone) -> Rc<Scheme> {
        match tone {
            Tone::Unstated | Tone::Both => Rc::clone(self),
            Tone::Light | Tone::Dark => Rc::new(Scheme::new(tone == Tone::Dark)),
        }
    }

    pub fn matches(&self, queries: &str) -> Option<bool> {
        if queries.trim().is_empty() {
            return Some(true);
        }
        let held: Vec<_> = queries.split(',').map(|q| self.query(q.trim())).collect();
        settle(&held, true)
    }

    fn query(&self, query: &str) -> Option<bool> {
        let leaf = |name: &str, inner: &str| match name {
            "" => self.feature(inner),
            _ => None,
        };
        let (negated, typed) = match (after(query, "not"), after(query, "only")) {
            (Some(rest), _) => (true, rest),
            (_, Some(rest)) => (false, rest),
            _ => (false, query),
        };
        if typed.starts_with('(') {
            return holds(query, &leaf);
        }
        let end = typed.find(|c: char| c.is_ascii_whitespace());
        let (name, rest) = typed.split_at(end.unwrap_or(typed.len()));
        let shown = ["all", "screen"]
            .iter()
            .any(|t| name.eq_ignore_ascii_case(t));
        let held = match (shown, rest.trim()) {
            (false, _) => Some(false),
            (_, "") => Some(true),
            (_, rest) => {
                after(rest, "and").map_or(Some(false), |rest| holds_after_a_type(rest, &leaf))
            }
        };
        held.map(|held| held != negated)
    }

    fn feature(&self, feature: &str) -> Option<bool> {
        let feature = feature.to_ascii_lowercase();
        let (name, value) = match feature.split_once(':') {
            Some((name, value)) => (name.trim(), value.trim()),
            None => (feature.as_str(), ""),
        };
        match (name, value) {
            ("prefers-color-scheme", "") => Some(true),
            ("prefers-color-scheme", "dark") => Some(self.is_dark()),
            ("prefers-color-scheme", "light") => Some(!self.is_dark()),
            ("prefers-reduced-motion" | "prefers-contrast", "no-preference") => Some(true),
            ("prefers-reduced-motion", "" | "reduce") => Some(false),
            ("prefers-contrast", "" | "more" | "less") => Some(false),
            ("forced-colors", "none") => Some(true),
            ("forced-colors", "" | "active") => Some(false),
            ("inverted-colors", "" | "inverted") => Some(false),
            _ => None,
        }
    }
}
