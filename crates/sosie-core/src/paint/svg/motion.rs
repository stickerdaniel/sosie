use super::outline::Outline;
use super::path;
use super::transform::{self, Unusable};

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
    let (rule, text) = inner.split_at(inner.find(['"', '\''])?);
    let rule = rule.trim().to_ascii_lowercase();
    let ruled = match rule.strip_suffix(',') {
        Some(rule) => matches!(rule.trim_end(), "evenodd" | "nonzero"),
        None => rule.is_empty(),
    };
    let text = text.trim_end();
    let mark = text.chars().next()?;
    let data = text[1..].strip_suffix(mark)?;
    (ruled && !data.contains(mark)).then_some(data)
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
            None => degrees.replace(transform::angle(word)?),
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
