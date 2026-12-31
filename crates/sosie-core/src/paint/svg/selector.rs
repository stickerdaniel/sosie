use super::attribute::Attribute;
use super::style::Rule;
use super::transform::Unusable;
use super::{syntax, unread};
use crate::github::html::NodeId;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

pub(super) struct Element<'a> {
    pub tag: &'a str,
    pub id: Option<&'a str>,
    pub classes: HashSet<&'a str>,
    pub root: bool,
    pub attrs: &'a [(String, String)],
}

const OWN: u8 = 1;
const ABOVE: u8 = 2;
const LAST_CHILD: u8 = 4;
const ANY_CHILD: u8 = 8;

#[derive(Clone, Copy)]
enum Link {
    First,
    Below,
    Child,
    Next,
    After,
}

impl Link {
    fn holds(self, around: u8) -> bool {
        match self {
            Link::First => true,
            Link::Below => around & ABOVE != 0,
            Link::Child => around & OWN != 0,
            Link::Next => around & LAST_CHILD != 0,
            Link::After => around & ANY_CHILD != 0,
        }
    }
}

struct Compound {
    link: Link,
    above: Range<usize>,
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    attributes: Vec<Attribute>,
    root: bool,
    specificity: u32,
}

impl Compound {
    fn matches(&self, element: &Element, matched: &[bool], left: &Cell<u64>) -> bool {
        let class = |c: &String| element.classes.contains(c.as_str());
        (self.above.is_empty() || matched[self.above.clone()].contains(&true))
            && (element.root || !self.root)
            && self.tag.as_deref().is_none_or(|t| t == element.tag)
            && self.id.as_deref().is_none_or(|i| Some(i) == element.id)
            && self.classes.iter().all(class)
            && self
                .attributes
                .iter()
                .all(|a| a.matches(element.attrs, left))
    }
}

#[derive(Default)]
pub(super) struct Above {
    pub rules: Range<usize>,
    specificity: u32,
    unread: Option<&'static str>,
}

impl Above {
    pub fn of(rules: &[Rule], start: usize) -> Above {
        let own = || rules[start..].iter().map(|rule| &rule.selector);
        Above {
            rules: start..rules.len(),
            specificity: own().map(|s| s.specificity).max().unwrap_or_default(),
            unread: own().find_map(|s| s.unread),
        }
    }
}

#[derive(Clone)]
pub(super) struct Selector {
    steps: Rc<[Compound]>,
    pub specificity: u32,
    pub unread: Option<&'static str>,
}

impl Selector {
    pub fn read(s: &str, above: &Above) -> Option<Selector> {
        let relative =
            s.trim_start().starts_with(['>', '+', '~']) || syntax::until(s, b"&") == s.len();
        let s = match relative && !above.rules.is_empty() {
            true => &format!("& {}", s.trim()),
            false => s.trim(),
        };
        let (steps, unread) = match steps(s, above)? {
            Some(steps) => (steps, above.unread),
            None => {
                let subject = compound(unread::subject(s)?, Link::First, above)?;
                (vec![subject], Some("selector"))
            }
        };
        Some(Selector {
            specificity: steps.iter().map(|step| step.specificity).fold(0, stronger),
            steps: steps.into(),
            unread,
        })
    }

    pub fn cost(&self) -> usize {
        let step =
            |step: &Compound| 1 + step.classes.len() + step.attributes.len() + step.above.len();
        self.steps.iter().map(step).fold(0, usize::saturating_add)
    }
}

pub(super) fn is_valid(selector: &str, nested: bool) -> bool {
    let joined = |s| str::strip_prefix(s, ['>', '+', '~']).map(str::trim_start);
    let mut rest = joined(selector).filter(|_| nested).unwrap_or(selector);
    while let Some(after) = past_compound(rest) {
        let next = after.trim_start();
        rest = match joined(next) {
            _ if next.is_empty() => return true,
            Some(next) => next,
            None if next.len() < after.len() => next,
            None => return false,
        };
    }
    false
}

fn past_compound(s: &str) -> Option<&str> {
    let mut rest = past_type(s).unwrap_or(s);
    if let Some(after) = rest.strip_prefix('|') {
        rest = past_type(after)?;
    }
    while let Some(kind @ ('&' | '.' | '#' | ':' | '[')) = rest.chars().next() {
        let after = &rest[1..];
        rest = match kind {
            '&' => after,
            '[' => {
                let inner = &after[..syntax::until(after, b"]")];
                let invalid = matches!(Attribute::read(inner), Err(Unusable::Invalid));
                (!invalid).then(|| past(after, b"]"))?
            }
            ':' => {
                let after = past_name(after.strip_prefix(':').unwrap_or(after))?;
                let inner = after.strip_prefix('(');
                inner.map_or(after, |inner| past(inner, b")"))
            }
            _ => past_name(after)?,
        };
    }
    (rest.len() < s.len()).then_some(rest)
}

fn past_type(s: &str) -> Option<&str> {
    s.strip_prefix('*').or_else(|| past_name(s))
}

pub(super) fn past_name(s: &str) -> Option<&str> {
    let in_name = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c) || !c.is_ascii();
    let at_start = |c: char| in_name(c) && !c.is_ascii_digit() && c != '-' || c == '\\';
    let first = s.strip_prefix('-').unwrap_or(s);
    (s.starts_with("--") || first.starts_with(at_start)).then_some(())?;
    let mut rest = s.trim_start_matches(in_name);
    while let Some(escape) = rest.strip_prefix('\\') {
        let digits = escape.bytes().take(6).take_while(u8::is_ascii_hexdigit);
        let digits = digits.count();
        let after = &escape[digits..];
        let ends = |c: char| digits == 0 || c.is_ascii_whitespace();
        rest = after.strip_prefix(ends).unwrap_or(after);
        rest = rest.trim_start_matches(in_name);
    }
    Some(rest)
}

fn past<'a>(s: &'a str, end: &[u8]) -> &'a str {
    s.get(syntax::until(s, end) + 1..).unwrap_or_default()
}

fn stronger(own: u32, more: u32) -> u32 {
    let part = |most: u32| ((own & most) + (more & most)).min(most);
    part(0xff) + part(0xff00) + part(0xff_0000)
}

const JOINTS: &[u8] = b" \t\n\r\x0c>+~";

pub(super) fn last_part(s: &str) -> &str {
    let joint = |c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~');
    let mut last = s.trim_matches(joint);
    loop {
        let after = last[syntax::until(last, JOINTS)..].trim_start_matches(joint);
        if after.is_empty() {
            return last;
        }
        last = after;
    }
}

fn steps(s: &str, above: &Above) -> Option<Option<Vec<Compound>>> {
    let mut steps = Vec::new();
    let (mut rest, mut link) = (s, Link::First);
    loop {
        let (own, after) = rest.split_at(syntax::until(rest, JOINTS));
        (!own.is_empty()).then_some(())?;
        let Some(step) = compound(own, link, above) else {
            return Some(None);
        };
        steps.push(step);
        let after = after.trim_start();
        link = match after.chars().next() {
            None => return Some(Some(steps)),
            Some('>') => Link::Child,
            Some('+') => Link::Next,
            Some('~') => Link::After,
            Some(_) => Link::Below,
        };
        rest = match link {
            Link::Below => after,
            _ => after[1..].trim_start(),
        };
    }
}

fn compound(s: &str, link: Link, above: &Above) -> Option<Compound> {
    let (mut plain, mut attributes, mut rest) = (String::new(), Vec::new(), s);
    while let Some((before, after)) = rest.split_once('[') {
        let (inner, after) = after.split_at(syntax::until(after, b"]"));
        attributes.push(Attribute::read(inner).ok()?);
        plain += before;
        rest = after.strip_prefix(']').unwrap_or_default();
    }
    plain += rest;
    let mut parts = plain.split('&');
    let first = parts.next()?.to_string();
    let more = |part: &str| part.is_empty() || part.starts_with(['.', '#', ':']);
    let nested = parts.clone().count();
    parts.clone().all(more).then_some(())?;
    let s = &parts.fold(first, |s, part| s + part);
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
    let mut own = Compound {
        link,
        above: if nested > 0 {
            above.rules.clone()
        } else {
            0..0
        },
        tag: (!tag.is_empty() && tag != "*").then(|| tag.to_string()),
        id: None,
        classes: Vec::new(),
        attributes,
        root: root || nested > 0 && above.rules.is_empty(),
        specificity: u32::from(!tag.is_empty() && tag != "*") + (u32::from(root) << 8),
    };
    for _ in &own.attributes {
        own.specificity = stronger(own.specificity, 1 << 8);
    }
    for _ in 0..nested {
        own.specificity = stronger(own.specificity, above.specificity);
    }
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
            own.id = Some(name.to_string());
            own.specificity = stronger(own.specificity, 1 << 16);
        } else {
            own.classes.push(name.to_string());
            own.specificity = stronger(own.specificity, 1 << 8);
        }
        rest = &body[end..];
    }
    Some(own)
}

pub(super) struct Matcher {
    seen: HashMap<NodeId, Vec<u8>>,
    left: Cell<u64>,
}

impl Matcher {
    pub fn within(work: u64) -> Matcher {
        Matcher {
            seen: HashMap::new(),
            left: Cell::new(work),
        }
    }

    pub fn left(&self) -> u64 {
        self.left.get()
    }

    pub fn rules<'r>(
        &mut self,
        rules: &'r [Rule],
        id: NodeId,
        parent: Option<NodeId>,
        element: &Element,
    ) -> Option<Vec<&'r Rule>> {
        let around = parent.and_then(|parent| self.seen.get_mut(&parent));
        let mut own = Vec::new();
        let mut matched = Vec::new();
        let mut hits = Vec::with_capacity(rules.len());
        for rule in rules {
            for step in rule.selector.steps.iter() {
                let before = around.as_ref().zip(own.len().checked_sub(1));
                let near = before.map_or(0, |(around, at)| around[at]);
                own.push(step.link.holds(near) && step.matches(element, &hits, &self.left));
            }
            let hit = own.pop() == Some(true);
            hits.push(hit);
            if hit {
                matched.push(rule);
            }
        }
        if self.left.get() == 0 {
            return None;
        }
        if own.is_empty() {
            return Some(matched);
        }
        let mut seen: Vec<u8> = own
            .iter()
            .map(|&own| u8::from(own) * (OWN | ABOVE))
            .collect();
        for (at, around) in around.into_iter().flatten().enumerate() {
            seen[at] |= *around & ABOVE;
            *around &= !LAST_CHILD;
            *around |= u8::from(own[at]) * (LAST_CHILD | ANY_CHILD);
        }
        self.seen.insert(id, seen);
        Some(matched)
    }
}
