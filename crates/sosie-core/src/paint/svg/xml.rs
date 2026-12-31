use super::{cost, syntax, unread};
use crate::github::html::{self, Node, NodeId, Tree};
use crate::limits::{LimitError, Limits};
use crate::paint::images::ImageError;
use roxmltree::{Document, Error, ParsingOptions};
use std::borrow::Cow;

const SVG: &str = "http://www.w3.org/2000/svg";
const XHTML: &str = "http://www.w3.org/1999/xhtml";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const LONGEST_REASON: usize = 120;

pub(super) fn is_svg(bytes: &[u8]) -> bool {
    match bytes {
        [0xff, 0xfe, ..] | [0xfe, 0xff, ..] => {
            text(bytes).is_ok_and(|text| root(text.as_bytes()).is_some())
        }
        _ => root(bytes).is_some(),
    }
}

fn root(bytes: &[u8]) -> Option<usize> {
    let mut rest = bytes;
    loop {
        rest = rest.trim_ascii_start();
        let end = |close: &[u8]| {
            let found = rest.windows(close.len()).position(|w| w == close);
            found.map(|at| at + close.len())
        };
        let skip = match rest {
            [0xef, 0xbb, 0xbf, ..] => Some(3),
            [b'<', b'?', ..] => end(b"?>"),
            [b'<', b'!', b'-', b'-', ..] => end(b"-->"),
            [b'<', b'!', ..] => doctype(rest),
            _ => break,
        };
        rest = &rest[skip?..];
    }
    let name = rest.strip_prefix(b"<")?;
    let end = name
        .iter()
        .position(|&b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>'))?;
    let local = name[..end].rsplit(|&b| b == b':').next()?;
    local
        .eq_ignore_ascii_case(b"svg")
        .then_some(bytes.len() - rest.len())
}

fn doctype(rest: &[u8]) -> Option<usize> {
    let (mut at, mut inside) = (2, false);
    loop {
        let close: &[u8] = match rest.get(at)? {
            b'"' => b"\"",
            b'\'' => b"'",
            b'<' if rest[at..].starts_with(b"<!--") => b"-->",
            b'<' if rest[at..].starts_with(b"<?") => b"?>",
            b'[' | b']' => {
                inside = rest[at] == b'[';
                b""
            }
            b'>' if !inside => return Some(at + 1),
            _ => b"",
        };
        at += 1;
        if !close.is_empty() {
            let found = rest[at..].windows(close.len()).position(|w| w == close);
            at += found? + close.len();
        }
    }
}

fn text(bytes: &[u8]) -> Result<Cow<'_, str>, ImageError> {
    let wide = |pairs: &[u8], unit: fn([u8; 2]) -> u16| {
        let (pairs, rest) = pairs.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|&pair| unit(pair)).collect();
        let text = String::from_utf16(&units).ok().filter(|_| rest.is_empty());
        text.map(Cow::Owned)
            .ok_or_else(|| ImageError::Corrupt("the text is not UTF-16".to_string()))
    };
    match bytes {
        [0xff, 0xfe, pairs @ ..] => wide(pairs, u16::from_le_bytes),
        [0xfe, 0xff, pairs @ ..] => wide(pairs, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => narrow(rest),
        _ => narrow(bytes),
    }
}

fn narrow(bytes: &[u8]) -> Result<Cow<'_, str>, ImageError> {
    std::str::from_utf8(bytes).map(Cow::Borrowed).map_err(|e| {
        let before = String::from_utf8_lossy(&bytes[..e.valid_up_to()]);
        let row = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        ImageError::Corrupt(format!("a byte that is not UTF-8 at {row}:{column}"))
    })
}

fn spaced(text: Cow<'_, str>) -> Cow<'_, str> {
    let after = text.strip_prefix("<?xml");
    match after.and_then(|rest| rest.strip_prefix(['\t', '\n', '\r'])) {
        Some(rest) => Cow::Owned(format!("<?xml {rest}")),
        None => text,
    }
}

pub(super) fn parse<T>(
    bytes: &[u8],
    limits: &Limits,
    work: &mut u64,
    read: impl FnOnce(&Document) -> Result<T, ImageError>,
) -> Result<T, ImageError> {
    limits.image_bytes(bytes.len())?;
    let text = spaced(text(bytes)?);
    let cost = cost::of(&text).ok_or(LimitError::SvgWork)?;
    limits.image_bytes(cost.bytes.try_into().unwrap_or(usize::MAX))?;
    *work = work.checked_sub(cost.work).ok_or(LimitError::SvgWork)?;
    let options = ParsingOptions {
        allow_dtd: true,
        entity_resolver: Some(&|_, _| Ok(Some(""))),
        nodes_limit: html::MAX_NODES as u32,
    };
    let document = Document::parse_with_options(&text, options).map_err(reason)?;
    if let Some(reason) = declared(&text).or_else(|| misnamed(&document)) {
        return Err(ImageError::Corrupt(shortened(&reason)));
    }
    let root = document.root_element().tag_name();
    let missing = match (root.name(), root.namespace()) {
        ("svg", Some(SVG)) => return read(&document),
        ("svg", _) => format!("the root element has no xmlns=\"{SVG}\""),
        (name, _) => format!("the root element is <{name}>, not <svg>"),
    };
    Err(ImageError::Corrupt(missing))
}

fn declared(text: &str) -> Option<String> {
    let (inside, _) = text.strip_prefix("<?xml ")?.split_once("?>")?;
    let parts: Vec<&str> = inside.split(['"', '\'']).collect();
    parts.as_chunks::<2>().0.iter().find_map(|&[name, value]| {
        let name = name.trim().trim_end_matches('=').trim_end();
        let digits = |v: &str| v.bytes().all(|b| b.is_ascii_digit());
        let letters = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
        let known = match name {
            "version" => value.strip_prefix("1.").is_some_and(digits),
            "encoding" => {
                value.starts_with(|c: char| c.is_ascii_alphabetic()) && value.bytes().all(letters)
            }
            "standalone" => matches!(value, "no" | "yes"),
            _ => true,
        };
        (!known).then(|| format!("the XML declaration has {name}=\"{value}\""))
    })
}

fn misnamed(document: &Document) -> Option<String> {
    let text = document.input_text();
    let mut elements = document.descendants().filter(roxmltree::Node::is_element);
    elements.find_map(|node| {
        let element = node.range().start + 1;
        let attributes = node.attributes().map(|a| a.range_qname().start);
        let mut names = std::iter::once(element).chain(attributes);
        if let Some(at) = names.find(|&at| text[at..].starts_with(':')) {
            let ends = |c: char| c.is_ascii_whitespace() || matches!(c, '=' | '/' | '>');
            let name = text[at..].split(ends).next().unwrap_or_default();
            let place = document.text_pos_at(at);
            return Some(format!("the name '{name}' at {place} starts with a colon"));
        }
        let mut bound = node.namespaces();
        let prefix = bound.find_map(|space| space.name().filter(|_| space.uri().is_empty()))?;
        let place = document.text_pos_at(element - 1);
        Some(format!("xmlns:{prefix}=\"\" in the element at {place}"))
    })
}

pub(super) fn tag(document: &Document) -> Tree {
    Tree::of(vec![(None, read(document.root_element()))])
}

pub(super) const SPACES: &str = "xmlns:";

pub(super) fn tree(document: &Document, limits: &Limits) -> Result<(Tree, NodeId), ImageError> {
    let mut depths = vec![0; document.descendants().count()];
    let mut nodes = Vec::with_capacity(depths.len());
    for node in document.descendants() {
        let parent = node.parent().map(|parent| parent.id().get_usize());
        let depth = parent.map_or(0, |parent| depths[parent]) + usize::from(node.is_element());
        if depth > limits.max_nesting {
            let max = limits.max_nesting;
            return Err(LimitError::Nesting { depth, max }.into());
        }
        depths[node.id().get_usize()] = depth;
        nodes.push((parent, read(node)));
    }
    Ok((Tree::of(nodes), document.root_element().id().get_usize()))
}

fn read(node: roxmltree::Node) -> Node {
    if node.is_text() {
        return Node::Text(node.text().unwrap_or_default().to_string());
    }
    if node.is_root() {
        return Node::Root;
    }
    if !node.is_element() {
        return Node::Other;
    }
    let local = node.tag_name().name();
    let name = match node.tag_name().namespace() {
        Some(SVG) => local.to_string(),
        Some(XHTML) => format!("html:{local}"),
        _ => format!("other:{local}"),
    };
    let name_of = |a: &roxmltree::Attribute| match (a.namespace(), a.name()) {
        (None, name) | (Some(XLINK), name @ "href") | (Some(XML), name @ "lang") => {
            name.to_string()
        }
        (Some(XML), "space") => "xml:space".to_string(),
        (_, name) => format!("other:{name}"),
    };
    let mut attrs: Vec<_> = node.attributes().collect();
    attrs.sort_by_key(|a| a.namespace().is_some());
    let own = attrs.partition_point(|a| a.namespace().is_none());
    let read = |a: &roxmltree::Attribute| {
        let name = name_of(a);
        let value = match unread::is_css(&name) {
            true => syntax::closed(a.value()).into_owned(),
            false => a.value().to_string(),
        };
        (name, value)
    };
    let mark = (own < attrs.len()).then(|| (SPACES.to_string(), String::new()));
    let (own, other) = attrs.split_at(own);
    let attrs = own.iter().map(read).chain(mark);
    let attrs = attrs.chain(other.iter().map(read)).collect();
    Node::Element { name, attrs }
}

fn reason(error: Error) -> ImageError {
    match error {
        Error::NodesLimitReached => LimitError::Elements.into(),
        Error::AttributesLimitReached | Error::NamespacesLimitReached => LimitError::SvgWork.into(),
        _ => ImageError::Corrupt(shortened(&error.to_string())),
    }
}

fn shortened(reason: &str) -> String {
    let place = reason.rsplit_once(" at ").map_or("", |(_, place)| place);
    match reason.char_indices().nth(LONGEST_REASON) {
        Some((end, _)) => format!("{}… at {place}", &reason[..end]),
        None => reason.to_string(),
    }
}
