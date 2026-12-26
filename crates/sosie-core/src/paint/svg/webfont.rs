use super::draw::base64;
use crate::fonts::{Face, FaceId, EMBEDDED};

pub(super) const MAX_FONTS: usize = (FaceId::MAX - EMBEDDED) as usize + 1;
const MAX_BYTES: usize = 1 << 20;
const MAX_SOURCES: usize = 4;
pub(super) const WORK: u64 = 1 << 22;

pub(super) fn load(rule: &str, index: usize) -> Option<Face> {
    let mut sources = Vec::new();
    let mut plain = String::new();
    let mut rest = rule;
    while let Some((before, after)) = rest.split_once("url(") {
        let (source, after) = after.split_once(')')?;
        sources.push(source.trim().trim_matches(['"', '\'']));
        plain.push_str(before);
        rest = after;
    }
    plain.push_str(rest);
    let regular = plain.split(';').all(|declaration| {
        let Some((name, value)) = declaration.split_once(':') else {
            return declaration.trim().is_empty();
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "font-family" | "src" | "font-display" => true,
            "font-weight" => matches!(value.trim(), "normal" | "400"),
            "font-style" | "font-stretch" => value.trim() == "normal",
            _ => false,
        }
    });
    regular.then_some(())?;
    let bytes = sources.into_iter().take(MAX_SOURCES).find_map(font)?;
    Face::embedded(EMBEDDED + index as FaceId, bytes)
}

fn font(source: &str) -> Option<Vec<u8>> {
    let (kind, payload) = source.strip_prefix("data:")?.split_once(',')?;
    let fits = payload.len() / 4 * 3 <= MAX_BYTES;
    (fits && kind.ends_with(";base64")).then_some(())?;
    let bytes = base64(payload)?;
    match bytes.first_chunk::<4>()? {
        b"wOFF" => unpacked(&bytes),
        b"OTTO" | b"true" | [0, 1, 0, 0] => Some(bytes),
        _ => None,
    }
}

fn unpacked(woff: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(u32::from_be_bytes(*woff.get(at..)?.first_chunk()?) as usize);
    let count = number(12)? >> 16;
    let entries = (0..count).map(|i| {
        let at = 44 + 20 * i;
        let tag = woff.get(at..at + 4)?;
        let (from, packed, len) = (number(at + 4)?, number(at + 8)?, number(at + 12)?);
        let data = woff.get(from..from.checked_add(packed)?)?;
        (packed <= len).then_some((tag, data, len))
    });
    let entries: Vec<(&[u8], &[u8], usize)> = entries.collect::<Option<_>>()?;
    let head = 12 + 16 * count;
    let size = entries.iter().try_fold(head, |size, (_, _, len)| {
        size.checked_add(len.checked_next_multiple_of(4)?)
    });
    let size = size.filter(|size| *size <= MAX_BYTES)?;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(woff.get(4..8)?);
    out.extend_from_slice(&(count as u16).to_be_bytes());
    out.resize(12, 0);
    let mut from = head;
    for (tag, _, len) in &entries {
        out.extend_from_slice(tag);
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(from as u32).to_be_bytes());
        out.extend_from_slice(&(*len as u32).to_be_bytes());
        from += len.next_multiple_of(4);
    }
    for (_, data, len) in entries {
        if data.len() == len {
            out.extend_from_slice(data);
        } else {
            let table = fdeflate::decompress_to_vec_bounded(data, len).ok()?;
            (table.len() == len).then_some(())?;
            out.extend_from_slice(&table);
        }
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(out)
}
