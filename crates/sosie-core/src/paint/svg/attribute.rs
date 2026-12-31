use super::selector::past_name;
use super::transform::Unusable;
use super::xml;
use std::cell::Cell;

#[derive(Clone, Copy)]
enum Test {
    Present,
    Equal,
    Word,
    Language,
    Start,
    End,
    Part,
}

pub(super) struct Attribute {
    name: String,
    any_space: bool,
    test: Test,
    value: String,
    folds: bool,
}

impl Attribute {
    pub fn read(s: &str) -> Result<Attribute, Unusable> {
        let s = s.trim();
        let (any_space, own) = match s.strip_prefix("*|") {
            Some(own) => (true, own),
            None => (false, s.strip_prefix('|').unwrap_or(s)),
        };
        let (name, rest) = ident(own)?;
        if rest.starts_with('|') && !rest.starts_with("|=") {
            let has_space = own.len() == s.len() && past_name(&rest[1..]).is_some();
            return Err(match has_space {
                true => Unusable::Unsupported,
                false => Unusable::Invalid,
            });
        }
        let mut found = Attribute {
            name,
            any_space,
            test: Test::Present,
            value: String::new(),
            folds: false,
        };
        let rest = rest.trim_start();
        if rest.is_empty() {
            return Ok(found);
        }
        let (test, rest) = match rest.split_at_checked(1).ok_or(Unusable::Invalid)? {
            ("=", rest) => (Test::Equal, rest),
            (kind, rest) => {
                let test = match kind {
                    "~" => Test::Word,
                    "|" => Test::Language,
                    "^" => Test::Start,
                    "$" => Test::End,
                    "*" => Test::Part,
                    _ => return Err(Unusable::Invalid),
                };
                (test, rest.strip_prefix('=').ok_or(Unusable::Invalid)?)
            }
        };
        let rest = rest.trim_start();
        let (value, rest) = match rest.strip_prefix(['"', '\'']) {
            Some(inner) => string(inner, rest.as_bytes()[0])?,
            None => ident(rest)?,
        };
        (found.test, found.value) = (test, value);
        found.folds = match rest.trim_start() {
            "" => false,
            "i" | "I" => true,
            _ => return Err(Unusable::Invalid),
        };
        if found.folds {
            found.value.make_ascii_lowercase();
        }
        Ok(found)
    }

    pub fn matches(&self, attrs: &[(String, String)], left: &Cell<u64>) -> bool {
        if !spend(left, attrs.len() + self.name.len()) {
            return false;
        }
        let end = attrs.iter().position(|(name, _)| name == xml::SPACES);
        let own = match self.any_space {
            true => attrs,
            false => &attrs[..end.unwrap_or(attrs.len())],
        };
        own.iter().any(|(name, value)| {
            let local = name.rsplit_once(':').map_or(&name[..], |(_, local)| local);
            local == self.name && self.holds(value, left)
        })
    }

    fn holds(&self, value: &str, left: &Cell<u64>) -> bool {
        let bytes = match self.test {
            Test::Present => return true,
            Test::Equal | Test::Language => self.value.len(),
            _ if self.value.is_empty() => return false,
            Test::Word | Test::Part => value.len(),
            Test::Start | Test::End => self.value.len(),
        };
        if value.len() < self.value.len() || !spend(left, bytes) {
            return false;
        }
        let same = |part: &str| match self.folds {
            true => part.eq_ignore_ascii_case(&self.value),
            false => part == self.value,
        };
        let len = self.value.len();
        let starts = || value.get(..len).is_some_and(same);
        match self.test {
            Test::Present => true,
            Test::Equal => same(value),
            Test::Word => value.split_ascii_whitespace().any(same),
            Test::Language => starts() && matches!(value.as_bytes().get(len), None | Some(b'-')),
            Test::Start => starts(),
            Test::End => value.get(value.len() - len..).is_some_and(same),
            Test::Part if self.folds => value.to_ascii_lowercase().contains(&self.value),
            Test::Part => value.contains(&self.value),
        }
    }
}

fn spend(left: &Cell<u64>, bytes: usize) -> bool {
    let rest = left.get().checked_sub(bytes as u64);
    left.set(rest.unwrap_or(0));
    rest.is_some()
}

fn ident(s: &str) -> Result<(String, &str), Unusable> {
    let rest = past_name(s).ok_or(Unusable::Invalid)?;
    Ok((unescaped(&s[..s.len() - rest.len()]), rest))
}

fn string(s: &str, quote: u8) -> Result<(String, &str), Unusable> {
    let mut at = 0;
    while let Some(&byte) = s.as_bytes().get(at) {
        match byte {
            b'\\' => at += 2,
            b'\n' | b'\r' | b'\x0c' => break,
            _ if byte == quote => return Ok((unescaped(&s[..at]), &s[at + 1..])),
            _ => at += 1,
        }
    }
    Err(Unusable::Invalid)
}

fn unescaped(s: &str) -> String {
    let mut parts = s.split('\\');
    let mut out = parts.next().unwrap_or_default().to_string();
    while let Some(part) = parts.next() {
        let digits = part.bytes().take(6).take_while(u8::is_ascii_hexdigit);
        let (code, rest) = part.split_at(digits.count());
        if let Ok(code) = u32::from_str_radix(code, 16) {
            let known = char::from_u32(code).filter(|&c| c != '\0');
            out.push(known.unwrap_or(char::REPLACEMENT_CHARACTER));
            let space = |rest| str::strip_prefix(rest, |c: char| c.is_ascii_whitespace());
            out += rest.strip_prefix("\r\n").or(space(rest)).unwrap_or(rest);
        } else if part.is_empty() {
            out.extend(parts.next().map(|next| format!("\\{next}")));
        } else {
            out += part.trim_start_matches(['\n', '\r', '\x0c']);
        }
    }
    out
}
