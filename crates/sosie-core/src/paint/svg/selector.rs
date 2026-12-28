use super::style::Rule;
use super::unread;
use crate::github::html::NodeId;
use std::collections::{HashMap, HashSet};

pub(super) struct Element<'a> {
    pub tag: &'a str,
    pub id: Option<&'a str>,
    pub classes: HashSet<&'a str>,
    pub root: bool,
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
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    root: bool,
    specificity: u32,
}

impl Compound {
    fn matches(&self, element: &Element) -> bool {
        let class = |c: &String| element.classes.contains(c.as_str());
        (element.root || !self.root)
            && self.tag.as_deref().is_none_or(|t| t == element.tag)
            && self.id.as_deref().is_none_or(|i| Some(i) == element.id)
            && self.classes.iter().all(class)
    }
}

pub(super) struct Selector {
    steps: Box<[Compound]>,
    pub specificity: u32,
    pub unread: Option<&'static str>,
}

impl Selector {
    pub fn read(s: &str) -> Option<Selector> {
        let s = s.trim();
        let (steps, unread) = match steps(s)? {
            Some(steps) => (steps, None),
            None => {
                let subject = compound(unread::subject(s)?, Link::First)?;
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
        self.steps.iter().map(|step| 1 + step.classes.len()).sum()
    }
}

fn stronger(own: u32, more: u32) -> u32 {
    let part = |most: u32| ((own & most) + (more & most)).min(most);
    part(0xff) + part(0xff00) + part(0xff_0000)
}

fn steps(s: &str) -> Option<Option<Vec<Compound>>> {
    let mut steps = Vec::new();
    let (mut rest, mut link) = (s, Link::First);
    loop {
        let joint = |c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~');
        let (own, after) = rest.split_at(rest.find(joint).unwrap_or(rest.len()));
        (!own.is_empty()).then_some(())?;
        let Some(step) = compound(own, link) else {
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

fn compound(s: &str, link: Link) -> Option<Compound> {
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
        tag: (!tag.is_empty() && tag != "*").then(|| tag.to_string()),
        id: None,
        classes: Vec::new(),
        root,
        specificity: u32::from(!tag.is_empty() && tag != "*") + (u32::from(root) << 8),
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

#[derive(Default)]
pub(super) struct Matcher(HashMap<NodeId, Vec<u8>>);

impl Matcher {
    pub fn rules<'r>(
        &mut self,
        rules: &'r [Rule],
        id: NodeId,
        parent: Option<NodeId>,
        element: &Element,
    ) -> Vec<&'r Rule> {
        let around = parent.and_then(|parent| self.0.get_mut(&parent));
        let mut own = Vec::new();
        let mut matched = Vec::new();
        for rule in rules {
            for step in &rule.selector.steps {
                let before = around.as_ref().zip(own.len().checked_sub(1));
                let near = before.map_or(0, |(around, at)| around[at]);
                own.push(step.link.holds(near) && step.matches(element));
            }
            if own.pop() == Some(true) {
                matched.push(rule);
            }
        }
        if own.is_empty() {
            return matched;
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
        self.0.insert(id, seen);
        matched
    }
}
