use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoPath(Vec<String>);

impl RepoPath {
    pub fn parse(path: &str) -> Option<RepoPath> {
        let mut out = Vec::new();
        for segment in path.split('/') {
            match segment {
                "" | "." => {}
                ".." => return None,
                s if s.contains(['\\', '\0']) || s.contains(char::is_control) => return None,
                s => out.push(s.to_string()),
            }
        }
        (!out.is_empty()).then_some(RepoPath(out))
    }

    pub fn resolve(&self, relative: &str) -> Option<RepoPath> {
        let path = relative.split(['?', '#']).next()?;
        if path.starts_with("//") {
            return None;
        }
        let path = percent_decoded(path).filter(|p| !p.is_empty())?;
        let folder = &self.0[..self.0.len() - 1];
        let mut out = if path.starts_with('/') {
            Vec::new()
        } else {
            folder.to_vec()
        };
        for segment in path.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    out.pop()?;
                }
                s => out.push(s.to_string()),
            }
        }
        RepoPath::parse(&out.join("/"))
    }

    pub fn has_folder(&self) -> bool {
        self.0.len() > 1
    }

    pub fn encoded(&self) -> String {
        self.0
            .iter()
            .map(|s| percent_encoded(s))
            .collect::<Vec<_>>()
            .join("/")
    }
}

impl fmt::Display for RepoPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join("/"))
    }
}

pub(crate) fn percent_encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(path: &str) -> Option<String> {
        RepoPath::parse(path).map(|p| p.encoded())
    }

    #[test]
    fn a_path_keeps_its_segments_and_encodes_each_of_them() {
        for (path, encoded) in [
            ("README.md", "README.md"),
            ("/docs/./guide//a.md", "docs/guide/a.md"),
            ("docs/a b#1?.md", "docs/a%20b%231%3F.md"),
            ("docs/核实.md", "docs/%E6%A0%B8%E5%AE%9E.md"),
            ("docs/%2e%2e/a.md", "docs/%252e%252e/a.md"),
            ("...", "..."),
        ] {
            assert_eq!(parsed(path).as_deref(), Some(encoded), "{path}");
        }
    }

    #[test]
    fn a_path_never_climbs_and_never_holds_a_second_separator() {
        for path in [
            "", "/", "..", "../a", "a/../b", "a/..", "a\\..\\b", "a\nb", "a\0b",
        ] {
            assert_eq!(parsed(path), None, "{path:?}");
        }
    }

    #[test]
    fn a_relative_address_resolves_in_the_folder_of_the_file() {
        let file = RepoPath::parse("docs/guide/a.md").unwrap();
        for (relative, want) in [
            ("b.png", Some("docs/guide/b.png")),
            ("./b.png?raw=true#x", Some("docs/guide/b.png")),
            ("../b.png", Some("docs/b.png")),
            ("../../b.png", Some("b.png")),
            ("/b.png", Some("b.png")),
            (
                "a%20b/%E6%A0%B8.png",
                Some("docs/guide/a%20b/%E6%A0%B8.png"),
            ),
            ("a%2Fb.png", Some("docs/guide/a/b.png")),
            ("%252e%252e/b.png", Some("docs/guide/%252e%252e/b.png")),
            ("//example.com/b.png", None),
            ("../../../b.png", None),
            ("/../b.png", None),
            (
                "%2e%2e/%2E%2e/%2e%2e/octocat/Hello-World/contents/README",
                None,
            ),
            ("..%2f..%2f..%2fuser", None),
            ("a/..%2f..%2f..%2f..%2fuser", None),
            ("..\\..\\..\\user", None),
            ("%5c..%5cuser", None),
            ("a%0ab.png", None),
            ("a%ff.png", None),
            ("a%2.png", None),
            ("", None),
            ("..", Some("docs")),
        ] {
            let got = file.resolve(relative).map(|p| p.encoded());
            assert_eq!(got.as_deref(), want, "{relative}");
        }
    }
}
