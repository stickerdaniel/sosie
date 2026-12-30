use std::collections::HashSet;

const MOST_ENTITIES: u64 = 1 << 10;
const MOST_NESTED: u64 = 1 << 8;
const BINDING: u64 = 4;
const DECLARATION: u64 = 1 << 9;
const COMPARED: u64 = 16;
const CHARACTERS: [&str; 6] = ["#", "amp;", "apos;", "gt;", "lt;", "quot;"];

pub(super) struct Cost {
    pub bytes: u64,
    pub work: u64,
}

pub(super) fn of(text: &str) -> Option<Cost> {
    let entities = Entities::of(text)?;
    let tags = Tags::of(text, &entities);
    let used = entities.used_by(text);
    let bytes = (text.len() as u64).saturating_add(used.saturating_mul(entities.longest));
    let copies = if entities.markup { 1 + used } else { 1 };
    let pairs = tags
        .alike
        .saturating_mul(tags.longest_space / COMPARED)
        .saturating_add(tags.pairs)
        .saturating_mul(copies);
    let bindings = (tags.names.saturating_mul(copies * BINDING))
        .saturating_add(bytes / COMPARED)
        .saturating_mul(tags.spaces.len() as u64)
        .saturating_add(tags.declared * DECLARATION);
    let work = bytes
        .saturating_sub(text.len() as u64)
        .saturating_add(used.saturating_mul(entities.count + entities.heads / COMPARED))
        .saturating_add(pairs)
        .saturating_add(bindings);
    Some(Cost { bytes, work })
}

fn references(text: &str) -> u64 {
    let after = text.split('&').skip(1);
    let named = after.filter(|rest| !CHARACTERS.iter().any(|&known| rest.starts_with(known)));
    named.count() as u64
}

#[derive(Default)]
struct Entities {
    count: u64,
    longest: u64,
    heads: u64,
    markup: bool,
    nested: bool,
}

impl Entities {
    fn of(text: &str) -> Option<Entities> {
        let mut entities = Entities::default();
        let mut read = 0;
        for (at, _) in text.match_indices("<!ENTITY") {
            let rest = &text[at..];
            let Some(open) = rest.find(['"', '\'']) else {
                break;
            };
            let (quote, inside) = rest[open..].split_at(1);
            let value = inside.split(quote).next().unwrap_or_default();
            read += open + value.len();
            entities.heads += open as u64;
            entities.count += 1;
            if entities.count > MOST_ENTITIES || read > 2 * text.len() {
                return None;
            }
            entities.longest = entities.longest.max(value.len() as u64);
            entities.markup |= value.contains('<');
            entities.nested |= references(value) > 0;
        }
        Some(entities)
    }

    fn used_by(&self, text: &str) -> u64 {
        let each = if self.nested { MOST_NESTED } else { 1 };
        match self.count {
            0 => 0,
            _ => references(text) * each,
        }
    }
}

#[derive(Default)]
struct Tags<'t> {
    names: u64,
    pairs: u64,
    alike: u64,
    declared: u64,
    longest_space: u64,
    spaces: HashSet<&'t str>,
}

impl<'t> Tags<'t> {
    fn of(text: &'t str, entities: &Entities) -> Tags<'t> {
        let mut tags = Tags::default();
        for tag in text.split('<').skip(1) {
            let (mut count, mut length, mut prefixed) = (0, 0, 0);
            let mut rest = tag;
            while let Some(open) = rest.find(['"', '\'', '>']) {
                let (before, after) = rest.split_at(open);
                let (quote, inside) = after.split_at(1);
                if quote == ">" {
                    break;
                }
                let value = inside.split(quote).next().unwrap_or_default();
                rest = inside.get(value.len() + 1..).unwrap_or_default();
                let name = before.trim_end_matches(|c: char| c == '=' || c.is_ascii_whitespace());
                let name = name.rsplit(|c: char| c.is_ascii_whitespace()).next();
                let name = name.unwrap_or_default();
                count += 1;
                length += name.len() as u64;
                if name == "xmlns" || name.starts_with("xmlns:") {
                    let more = entities.used_by(value).saturating_mul(entities.longest);
                    let long = more.saturating_add(value.len() as u64);
                    tags.longest_space = tags.longest_space.max(long);
                    tags.declared += 1;
                    tags.spaces.insert(name);
                } else if name.contains(':') {
                    prefixed += 1;
                }
            }
            tags.names += 1 + count;
            tags.pairs = tags
                .pairs
                .saturating_add(count * (count + length / COMPARED));
            tags.alike = tags.alike.saturating_add(prefixed * prefixed);
        }
        tags
    }
}
