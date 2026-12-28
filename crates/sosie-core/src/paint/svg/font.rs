use super::style::{length, number};
use super::{path, unread};

const SYSTEM: [&str; 9] = [
    "-webkit-control",
    "-webkit-mini-control",
    "-webkit-small-control",
    "caption",
    "icon",
    "menu",
    "message-box",
    "small-caption",
    "status-bar",
];
const WIDE: [&str; 5] = ["inherit", "initial", "revert", "revert-layer", "unset"];
const SIZES: [&str; 10] = [
    "larger",
    "large",
    "medium",
    "small",
    "smaller",
    "x-large",
    "x-small",
    "xx-large",
    "xx-small",
    "xxx-large",
];
const GENERIC: [&str; 7] = [
    "cursive",
    "fantasy",
    "math",
    "monospace",
    "sans-serif",
    "serif",
    "system-ui",
];
const STRETCHES: [&str; 8] = [
    "condensed",
    "expanded",
    "extra-condensed",
    "extra-expanded",
    "semi-condensed",
    "semi-expanded",
    "ultra-condensed",
    "ultra-expanded",
];

pub(super) enum Font<'v> {
    System,
    Parts([(&'static str, &'v str); 6]),
}

fn word(s: &str) -> (&str, &str) {
    let mut depth = 0usize;
    let ends = |c: char| match c {
        '(' => {
            depth += 1;
            false
        }
        ')' => {
            depth = depth.saturating_sub(1);
            false
        }
        _ => depth == 0 && (matches!(c, '/' | '"' | '\'') || c.is_ascii_whitespace()),
    };
    let (word, rest) = s.split_at(s.find(ends).unwrap_or(s.len()));
    (word, rest.trim_start())
}

fn known(names: &[&'static str], word: &str) -> Option<&'static str> {
    let same = |name: &&&str| name.eq_ignore_ascii_case(word);
    names.iter().find(same).copied()
}

fn angle(word: &str) -> bool {
    let end = path::number_end(word.as_bytes());
    let units = ["deg", "grad", "rad", "turn"];
    end > 0 && known(&units, &word[end..]).is_some()
}

fn measure(word: &str) -> bool {
    let known = length(word, 1.0, 1.0).is_some_and(|v| v >= 0.0);
    let positive = !word.starts_with('-');
    unread::function(&word.to_ascii_lowercase()) || known || positive && unread::unit(word)
}

fn size(word: &str) -> bool {
    let unit = path::number_end(word.as_bytes()) < word.len();
    let zero = number(word) == Some(0.0);
    known(&SIZES, word).is_some() || (unit || zero) && measure(word)
}

fn names(list: &str) -> bool {
    let part =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '\\') || !c.is_ascii();
    let ident = |word: &str| {
        let first = word.trim_start_matches('-').chars().next();
        word.chars().all(part) && first.is_some_and(|c| !c.is_ascii_digit())
    };
    let mut open = None;
    let comma = |c: char| {
        match (open, c) {
            (None, '"' | '\'') => open = Some(c),
            (Some(quote), _) if quote == c => open = None,
            _ => {}
        }
        open.is_none() && c == ','
    };
    list.split(comma).map(str::trim).all(|name| {
        let quoted = ['"', '\''].iter().any(|&quote| {
            let inner = name.strip_prefix(quote).and_then(|n| n.strip_suffix(quote));
            inner.is_some_and(|inner| !inner.contains(quote))
        });
        let mut words = name.split_ascii_whitespace();
        let wide = known(&WIDE, name).is_some() || name.eq_ignore_ascii_case("default");
        let first = words.clone().next().unwrap_or_default();
        let generic = known(&GENERIC, first).is_some() && first != name;
        quoted || !name.is_empty() && !wide && !generic && words.all(ident)
    })
}

pub(super) fn read(value: &str) -> Option<Font<'_>> {
    if let Some(wide) = known(&WIDE, value) {
        let part = |name, first| (name, if wide == "initial" { first } else { "unset" });
        return Some(Font::Parts([
            part("font-family", "initial"),
            part("font-size", "medium"),
            part("font-stretch", "normal"),
            part("font-style", "normal"),
            part("font-variant", "normal"),
            part("font-weight", "normal"),
        ]));
    }
    if known(&SYSTEM, value).is_some() {
        return Some(Font::System);
    }
    let (mut style, mut variant, mut weight, mut stretch) = (None, None, None, None);
    let mut rest = value;
    for _ in 0..4 {
        let (first, after) = word(rest);
        let numeric = || number(first).is_some_and(|v| (1.0..=1000.0).contains(&v));
        if known(&["normal"], first).is_some() {
        } else if let (None, Some(name)) = (style, known(&["italic", "oblique"], first)) {
            style = Some(name);
            let (turn, behind) = word(after);
            if name == "oblique" && angle(turn) {
                rest = behind;
                continue;
            }
        } else if let (None, Some(name)) = (variant, known(&["small-caps"], first)) {
            variant = Some(name);
        } else if let (None, Some(name)) = (weight, known(&["bold", "bolder", "lighter"], first)) {
            weight = Some(name);
        } else if weight.is_none() && numeric() {
            weight = Some(first);
        } else if let (None, Some(name)) = (stretch, known(&STRETCHES, first)) {
            stretch = Some(name);
        } else {
            break;
        }
        rest = after;
    }
    let (own_size, mut family) = word(rest);
    if let Some(after) = family.strip_prefix('/') {
        let (line, behind) = word(after.trim_start());
        (known(&["normal"], line).is_some() || measure(line)).then_some(())?;
        family = behind;
    }
    (size(own_size) && names(family)).then_some(Font::Parts([
        ("font-family", family),
        ("font-size", own_size),
        ("font-stretch", stretch.unwrap_or("normal")),
        ("font-style", style.unwrap_or("normal")),
        ("font-variant", variant.unwrap_or("normal")),
        ("font-weight", weight.unwrap_or("normal")),
    ]))
}
