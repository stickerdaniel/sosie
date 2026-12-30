use super::condition::{after, holds, holds_after_a_type, settle};
use std::cell::Cell;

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
