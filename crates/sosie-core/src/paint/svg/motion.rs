use super::length::Scale;
use super::moment;
use super::outline::Outline;
use super::path;
use super::transform::{self, Origin, Unusable};

const UNREAD: [&str; 16] = [
    "border-box",
    "circle",
    "content-box",
    "ellipse",
    "fill-box",
    "inherit",
    "inset",
    "padding-box",
    "polygon",
    "ray",
    "rect",
    "shape",
    "stroke-box",
    "url",
    "view-box",
    "xywh",
];

pub(super) fn line(value: &str) -> Result<Option<Outline>, Unusable> {
    let (name, rest) = value.split_at(value.find('(').unwrap_or(value.len()));
    let name = name.trim().to_ascii_lowercase();
    match name.as_str() {
        "initial" | "none" | "revert" | "revert-layer" | "unset" if rest.is_empty() => Ok(None),
        "path" => {
            let end = rest.rfind(')').ok_or(Unusable::Invalid)?;
            if !rest[end + 1..].trim().is_empty() {
                return Err(Unusable::Unsupported);
            }
            let data = quoted(&rest[1..end]).ok_or(Unusable::Invalid)?;
            path::whole(data).map(Some).ok_or(Unusable::Invalid)
        }
        name if name.split_ascii_whitespace().any(|n| UNREAD.contains(&n)) => {
            Err(Unusable::Unsupported)
        }
        _ => Err(Unusable::Invalid),
    }
}

fn quoted(inner: &str) -> Option<&str> {
    let text = inner.trim();
    let mark = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let data = text[1..].strip_suffix(mark)?;
    (!data.is_empty() && !data.contains(mark)).then_some(data)
}

pub(super) fn anchor(value: &str, scale: &Scale) -> Result<Option<Origin>, Unusable> {
    match moment::words(value).count() {
        3 => Err(Unusable::Invalid),
        4 => Err(Unusable::Unsupported),
        _ => transform::place(value, false, scale),
    }
}

#[derive(Clone, Copy)]
pub(super) struct Turn {
    pub follows: bool,
    pub degrees: f64,
}

impl Default for Turn {
    fn default() -> Turn {
        Turn {
            follows: true,
            degrees: 0.0,
        }
    }
}

pub(super) fn turn(value: &str) -> Result<Turn, Unusable> {
    let value = value.to_ascii_lowercase();
    match value.as_str() {
        "initial" | "revert" | "revert-layer" | "unset" => return Ok(Turn::default()),
        v if v == "inherit" || v.contains('(') => return Err(Unusable::Unsupported),
        _ => {}
    }
    let (mut follows, mut degrees) = (None, None);
    for word in value.split_ascii_whitespace() {
        let half = match word {
            "auto" => Some(0.0),
            "reverse" => Some(180.0),
            _ => None,
        };
        let seen = match half {
            Some(half) => follows.replace(half),
            None if word.ends_with(char::is_alphabetic) => degrees.replace(transform::angle(word)?),
            None => return Err(Unusable::Invalid),
        };
        if seen.is_some() {
            return Err(Unusable::Invalid);
        }
    }
    if follows.or(degrees).is_none() {
        return Err(Unusable::Invalid);
    }
    Ok(Turn {
        follows: follows.is_some(),
        degrees: follows.unwrap_or_default() + degrees.unwrap_or_default(),
    })
}
