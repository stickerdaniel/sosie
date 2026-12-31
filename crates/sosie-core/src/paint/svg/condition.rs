use super::syntax;

const MAX_DEPTH: usize = 16;

type Leaf<'l> = &'l dyn Fn(&str, &str) -> Option<bool>;

const JOINS: &[&str] = &["and", "or"];

pub(super) fn holds(condition: &str, leaf: Leaf) -> Option<bool> {
    test(condition, JOINS, 0, leaf)
}

pub(super) fn holds_after_a_type(condition: &str, leaf: Leaf) -> Option<bool> {
    test(condition, &JOINS[..1], 0, leaf)
}

fn test(condition: &str, joins: &[&str], depth: usize, leaf: Leaf) -> Option<bool> {
    if depth > MAX_DEPTH {
        return None;
    }
    let condition = condition.trim();
    if let Some(rest) = after(condition, "not") {
        return match term(rest, depth, leaf) {
            Some((held, "")) => held.map(|held| !held),
            _ => Some(false),
        };
    }
    let Some((first, mut rest)) = term(condition, depth, leaf) else {
        return Some(false);
    };
    let mut parts = vec![first];
    let join = joins.iter().find(|join| after(rest, join).is_some());
    while let Some((held, next)) = join.and_then(|join| term(after(rest, join)?, depth, leaf)) {
        parts.push(held);
        rest = next;
    }
    match rest {
        "" => settle(&parts, join == Some(&"or")),
        _ => Some(false),
    }
}

pub(super) fn settle(parts: &[Option<bool>], decisive: bool) -> Option<bool> {
    if parts.contains(&Some(decisive)) {
        return Some(decisive);
    }
    (!parts.contains(&None)).then_some(!decisive)
}

pub(super) fn after<'s>(s: &'s str, word: &str) -> Option<&'s str> {
    let (head, rest) = s.split_at_checked(word.len())?;
    let apart = rest.starts_with(|c: char| c.is_ascii_whitespace());
    (head.eq_ignore_ascii_case(word) && apart).then(|| rest.trim_start())
}

fn term<'s>(s: &'s str, depth: usize, leaf: Leaf) -> Option<(Option<bool>, &'s str)> {
    let (name, inner) = s.split_once('(')?;
    if name.contains(|c: char| c.is_ascii_whitespace()) {
        return None;
    }
    let (held, after) = inner.split_at(syntax::until(inner, b")"));
    let held = match name.is_empty() && is_group(held.trim()) {
        true => test(held, JOINS, depth + 1, leaf),
        false => leaf(name, held.trim()),
    };
    Some((held, after.strip_prefix(')')?.trim_start()))
}

fn is_group(inner: &str) -> bool {
    inner.starts_with('(')
        || after(inner, "not").is_some()
        || !inner.contains(':') && inner.contains('(')
}
