use std::borrow::Cow;

fn step(css: &[u8], at: usize, open: &mut Vec<u8>) -> usize {
    match css[at] {
        b'\\' => return at + 2,
        quote @ (b'"' | b'\'') => return past(css, at + 1, quote, open),
        b'(' if is_url(css, at) => return past(css, at + 1, b')', open),
        b'(' => open.push(b')'),
        b'[' => open.push(b']'),
        b'{' => open.push(b'}'),
        close if open.last() == Some(&close) => _ = open.pop(),
        _ => {}
    }
    at + 1
}

fn past(css: &[u8], mut at: usize, end: u8, open: &mut Vec<u8>) -> usize {
    while let Some(&byte) = css.get(at) {
        match byte {
            b'\\' => at += 2,
            b'\n' | b'\r' | b'\x0c' if end != b')' => return at,
            _ if byte == end => return at + 1,
            _ => at += 1,
        }
    }
    open.push(end);
    at
}

fn in_word(byte: &u8) -> bool {
    byte.is_ascii_alphanumeric() || !byte.is_ascii() || b"-_".contains(byte)
}

fn word_goes_on(css: &[u8]) -> bool {
    css.last().is_some_and(|b| in_word(b) || b"#@".contains(b))
}

fn is_url(css: &[u8], open: usize) -> bool {
    let Some((before, name)) = css[..open].split_last_chunk::<3>() else {
        return false;
    };
    let mut value = css[open + 1..].iter().filter(|b| !b.is_ascii_whitespace());
    name.eq_ignore_ascii_case(b"url")
        && !word_goes_on(before)
        && !matches!(value.next(), Some(b'"' | b'\''))
}

pub(super) fn closed(css: &str) -> Cow<'_, str> {
    let bytes = css.as_bytes();
    let (mut out, mut from, mut at, mut open) = (String::new(), 0, 0, Vec::new());
    while at < bytes.len() {
        if bytes[at..].starts_with(b"/*") {
            out.push_str(&css[from..at]);
            let end = css[at + 2..].find("*/");
            at = end.map_or(bytes.len(), |end| at + 2 + end + 2);
            from = at;
            let apart = |byte: &u8| in_word(byte) || b"(%".contains(byte);
            if word_goes_on(out.as_bytes()) && bytes.get(at).is_some_and(apart) {
                out.push(' ');
            }
        } else {
            at = step(bytes, at, &mut open);
        }
    }
    if from == 0 && open.is_empty() {
        return Cow::Borrowed(css);
    }
    out.push_str(&css[from..]);
    out.extend(open.into_iter().rev().map(char::from));
    Cow::Owned(out)
}

pub(super) fn until(css: &str, ends: &[u8]) -> usize {
    let bytes = css.as_bytes();
    let (mut at, mut open) = (0, Vec::new());
    while at < bytes.len() && !(open.is_empty() && ends.contains(&bytes[at])) {
        at = step(bytes, at, &mut open);
    }
    at.min(bytes.len())
}

fn block(css: &str) -> Option<(&str, &str)> {
    let inner = css.strip_prefix('{')?;
    let (body, after) = inner.split_at(until(inner, b"}"));
    Some((body, after.strip_prefix('}').unwrap_or_default()))
}

pub(super) fn rules(css: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = css;
    std::iter::from_fn(move || loop {
        rest = rest.trim_start();
        let ends: &[u8] = if rest.starts_with('@') { b"{;" } else { b"{" };
        let (prelude, after) = rest.split_at(until(rest, ends));
        if let Some((body, after)) = block(after) {
            rest = after;
            return Some((prelude.trim_end(), body));
        }
        rest = after.strip_prefix(';')?;
    })
}

pub(super) fn list(css: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(css);
    std::iter::from_fn(move || {
        let css = rest?;
        let (own, after) = css.split_at(until(css, b","));
        rest = after.strip_prefix(',');
        Some(own.trim())
    })
}

pub(super) fn items(css: &str, nested: bool) -> impl Iterator<Item = &str> {
    parts(css, nested).filter_map(|(item, body)| body.is_none().then_some(item))
}

fn is_custom(item: &str) -> bool {
    let in_name = |c: char| !c.is_ascii() || in_word(&(c as u8)) || c == '\\';
    let name = item.strip_prefix("--");
    name.is_some_and(|rest| {
        rest.trim_start_matches(in_name)
            .trim_start()
            .starts_with(':')
    })
}

pub(super) fn parts(css: &str, nested: bool) -> impl Iterator<Item = (&str, Option<&str>)> {
    let mut rest = css;
    std::iter::from_fn(move || {
        rest = rest.trim_start_matches(|c: char| c == ';' || c.is_ascii_whitespace());
        (!rest.is_empty()).then_some(())?;
        let blocks = rest.starts_with('@') || nested && !is_custom(rest);
        let ends: &[u8] = if blocks { b"{;" } else { b";" };
        let (item, after) = rest.split_at(until(rest, ends));
        let block = block(after);
        rest = block.map_or(after, |(_, after)| after);
        Some((item.trim_end(), block.map(|(body, _)| body)))
    })
}
