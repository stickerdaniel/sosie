use super::{html, octicon};
use std::collections::HashMap;
use std::ops::Range;

struct Alert {
    title: &'static str,
    class: &'static str,
    icon: &'static str,
    path: &'static str,
}

static ALERTS: [Alert; 5] = [
    Alert {
        title: "Note",
        class: "markdown-alert-note",
        icon: "octicon-info",
        path: octicon::INFO,
    },
    Alert {
        title: "Tip",
        class: "markdown-alert-tip",
        icon: "octicon-light-bulb",
        path: octicon::LIGHT_BULB,
    },
    Alert {
        title: "Important",
        class: "markdown-alert-important",
        icon: "octicon-report",
        path: octicon::REPORT,
    },
    Alert {
        title: "Warning",
        class: "markdown-alert-warning",
        icon: "octicon-alert",
        path: octicon::ALERT,
    },
    Alert {
        title: "Caution",
        class: "markdown-alert-caution",
        icon: "octicon-stop",
        path: octicon::STOP,
    },
];
const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];
const DEFAULT_SUMMARY: &str = "<summary>Details</summary>";
const TABLE_PARENT: &str = "markdown-accessiblity-table";
const PICTURE_END: &str = "</picture>";
const REMOTE_IMAGES: &str = ".githubusercontent.com";
const ATTACHMENTS: &str = "https://github.com/user-attachments/assets/";
const CAPPED: &str = "max-width: 100%;";
const MAX_IMAGE_DEPTH: usize = 512;
const TORN: [(bool, &str); 6] = [
    (true, "picture"),
    (true, "themed-picture"),
    (true, "a"),
    (false, "a"),
    (false, "img"),
    (true, "a"),
];

impl Alert {
    fn head(&self) -> String {
        let Alert {
            title,
            class,
            icon,
            path,
        } = self;
        format!(
            "<div class=\"markdown-alert {class}\"><p class=\"markdown-alert-title\"><svg class=\"octicon {icon} mr-2\" viewBox=\"0 0 16 16\" version=\"1.1\" width=\"16\" height=\"16\" aria-hidden=\"true\"><path d=\"{path}\"></path></svg>{title}</p>"
        )
    }
}

struct Tag<'a> {
    name: &'a str,
    closes: bool,
    text: &'a str,
    at: Range<usize>,
}

fn tag_length(html: &str) -> Option<usize> {
    let mut quote = None;
    let mut before = 0;
    for (i, b) in html.bytes().enumerate() {
        match quote {
            Some(open) if open == b => quote = None,
            Some(_) => {}
            None if b == b'>' => return Some(i + 1),
            None if before == b'=' && matches!(b, b'"' | b'\'') => quote = Some(b),
            None => {}
        }
        before = b;
    }
    None
}

fn tags(html: &str) -> Vec<Tag<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = html[at..].find('<').map(|i| at + i) {
        let rest = &html[start + 1..];
        let named = rest.strip_prefix('/').unwrap_or(rest);
        if !named.starts_with(|c: char| c.is_ascii_alphabetic()) {
            at = start + 1;
            continue;
        }
        let Some(length) = tag_length(&html[start..]) else {
            break;
        };
        let end = named
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .unwrap_or(named.len());
        at = start + length;
        found.push(Tag {
            name: &named[..end],
            closes: rest.starts_with('/'),
            text: &html[start..at],
            at: start..at,
        });
    }
    found
}

impl<'a> Tag<'a> {
    fn attributes(&self) -> impl Iterator<Item = (&'a str, &'a str, Range<usize>)> {
        let text = self.text;
        let mut at = 1 + self.name.len();
        std::iter::from_fn(move || {
            let from = at;
            let key = at + text[at..].find(|c: char| !c.is_ascii_whitespace() && c != '/')?;
            let end =
                key + text[key..].find(|c: char| c.is_ascii_whitespace() || "=>".contains(c))?;
            if end == key {
                return None;
            }
            let quote = text[end..]
                .strip_prefix('=')
                .and_then(|value| value.chars().next())
                .filter(|c| "\"'".contains(*c));
            let (value, next) = match quote {
                Some(quote) => {
                    let start = end + 2;
                    let close = start + text[start..].find(quote)?;
                    (&text[start..close], close + 1)
                }
                None => ("", end),
            };
            at = next;
            Some((&text[key..end], value, from..next))
        })
    }

    fn attribute(&self, name: &str) -> Option<&'a str> {
        self.attributes()
            .find(|(key, ..)| *key == name)
            .map(|(_, value, _)| value)
    }

    fn with_style(&self, style: &str) -> String {
        let text = self.text;
        match self.attributes().find(|(key, ..)| *key == "style") {
            Some((.., at)) => format!("{}{style}{}", &text[..at.start], &text[at.end..]),
            None => text.to_string(),
        }
    }

    fn image(&self, in_picture: bool, author: &str) -> String {
        if in_picture {
            return match author {
                "" => self.with_style(""),
                author => self.with_style(&format!(" style=\"{}\"", escape(author))),
            };
        }
        let answered = self.attribute("style").unwrap_or_default();
        let size = Size::read(author);
        let kept = if size.height.is_some() {
            CAPPED
        } else {
            answered
        };
        let corners = self.round_corners();
        if size == Size::default() && corners.is_none() {
            return self.text.to_string();
        }
        self.with_style(&format!(
            " style=\"{}{kept}{}",
            size.css(),
            corners.as_deref().unwrap_or("\"")
        ))
    }

    fn round_corners(&self) -> Option<String> {
        let number = |name| {
            self.attribute(name)
                .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        };
        let (width, height) = (number("width")?, number("height")?);
        let source = self.attribute("src")?;
        let host = source.strip_prefix("https://")?.split('/').next()?;
        let hosted = host.ends_with(REMOTE_IMAGES) || source.starts_with(ATTACHMENTS);
        self.attribute("style")?;
        hosted.then(|| {
            format!(
                "; aspect-ratio: {width} / {height}; background-color: var(--bgColor-muted); border-radius: 6px\" class=\"js-gh-image-fallback\""
            )
        })
    }
}

fn escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;")
}

#[derive(Default, PartialEq)]
struct Size<'a> {
    width: Option<&'a str>,
    height: Option<&'a str>,
}

impl<'a> Size<'a> {
    fn read(style: &'a str) -> Size<'a> {
        let mut size = Size::default();
        for (name, value) in style.split(';').filter_map(|d| d.split_once(':')) {
            let value = Some(value.trim()).filter(|v| is_length(v));
            match name.trim().to_ascii_lowercase().as_str() {
                "width" => size.width = value,
                "height" => size.height = value,
                _ => {}
            }
        }
        size
    }

    fn css(&self) -> String {
        [("width", self.width), ("height", self.height)]
            .into_iter()
            .filter_map(|(name, value)| Some(format!("{name}: {}; ", value?)))
            .collect()
    }
}

fn is_length(value: &str) -> bool {
    let value = value
        .strip_suffix("!important")
        .map_or(value, str::trim_end);
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let (whole, rest) = value.split_at(digits(value));
    let unit = match rest.strip_prefix('.') {
        Some(rest) if digits(rest) > 0 => &rest[digits(rest)..],
        Some(_) => return false,
        None => rest,
    };
    !whole.is_empty()
        && !whole.starts_with('0')
        && (unit == "%" || !unit.is_empty() && unit.bytes().all(|b| b.is_ascii_alphabetic()))
}

type Key = (Option<String>, Option<String>);

fn images(html: &str) -> Vec<(Key, String)> {
    let Ok(tree) = html::parse(html, MAX_IMAGE_DEPTH) else {
        return Vec::new();
    };
    let of = |id, name| tree.attr(id, name).map(str::to_string);
    tree.elements()
        .filter(|&id| tree.name(id) == Some("img"))
        .map(|id| {
            let address = of(id, "data-canonical-src").or_else(|| of(id, "src"));
            let key = (address, of(id, "alt"));
            (key, of(id, "style").unwrap_or_default())
        })
        .collect()
}

struct Author {
    in_picture: Option<String>,
    elsewhere: Option<String>,
}

impl Author {
    fn common(styles: &[String]) -> Author {
        let first = styles.first().map(String::as_str).unwrap_or_default();
        let size = Size::read(first);
        let same = |yes: bool| yes.then(|| first.to_string());
        Author {
            in_picture: same(styles.iter().all(|style| style == first)),
            elsewhere: same(styles.iter().all(|style| Size::read(style) == size)),
        }
    }
}

struct Authors {
    images: HashMap<Key, Author>,
    lost: bool,
}

impl Authors {
    fn read<'a>(raw: impl Iterator<Item = &'a str>, answer: &[Tag<'_>]) -> Authors {
        let mut styles: HashMap<Key, Vec<String>> = HashMap::new();
        for (key, style) in raw.flat_map(images) {
            styles.entry(key).or_default().push(style);
        }
        styles.retain(|_, styles| styles.iter().any(|s| !s.trim().is_empty()));
        let mut answered: HashMap<Key, usize> = HashMap::new();
        if !styles.is_empty() {
            for tag in answer.iter().filter(|t| !t.closes && t.name == "img") {
                for (key, _) in images(tag.text) {
                    *answered.entry(key).or_default() += 1;
                }
            }
        }
        let mut lost = false;
        let mut images = HashMap::new();
        for (key, mut styles) in styles {
            let Some(count) = answered.get(&key) else {
                lost |= styles.iter().any(|s| Size::read(s) != Size::default());
                continue;
            };
            if *count != styles.len() {
                styles.push(String::new());
            }
            images.insert(key, Author::common(&styles));
        }
        Authors { images, lost }
    }

    fn draw(&mut self, tag: &Tag<'_>, in_picture: bool) -> String {
        let key = match self.images.is_empty() {
            true => None,
            false => images(tag.text).pop().map(|(key, _)| key),
        };
        let Some(author) = key.and_then(|key| self.images.get(&key)) else {
            return tag.image(in_picture, "");
        };
        let style = match in_picture {
            true => &author.in_picture,
            false => &author.elsewhere,
        };
        self.lost |= style.is_none();
        tag.image(in_picture, style.as_deref().unwrap_or_default())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct FilePage {
    pub html: String,
    pub lost_image_size: bool,
}

struct Marker {
    alert: &'static Alert,
    content: usize,
    in_paragraph: bool,
}

impl Marker {
    fn read(html: &str, at: usize) -> Option<Marker> {
        let rest = html[at..].trim_start().strip_prefix("<p>")?;
        let rest = rest.trim_start().strip_prefix("[!")?;
        let (alert, rest) = ALERTS.iter().find_map(|alert| {
            let word = rest.get(..alert.title.len())?;
            let rest = rest[word.len()..].strip_prefix(']')?;
            word.eq_ignore_ascii_case(alert.title)
                .then_some((alert, rest))
        })?;
        let rest = rest.trim_start_matches([' ', '\t']);
        let rest = rest.strip_prefix("<br>").unwrap_or(rest);
        let (rest, in_paragraph) = match rest.strip_prefix('\n') {
            Some(rest) => (rest, true),
            None => (rest.strip_prefix("</p>")?, false),
        };
        Some(Marker {
            alert,
            content: html.len() - rest.len(),
            in_paragraph,
        })
    }

    fn has_content(&self, html: &str, end: usize) -> bool {
        let content = html[self.content..end].trim_start();
        let after = content.strip_prefix("</p>").unwrap_or(content);
        !after.trim_start().is_empty()
    }
}

struct Open<'a> {
    name: &'a str,
    at: Range<usize>,
    has_summary: bool,
    marker: Option<Marker>,
}

fn torn_image<'t, 'a>(tags: &'t [Tag<'a>]) -> Option<(&'t Tag<'a>, usize, Range<usize>)> {
    let tags = tags.get(..TORN.len())?;
    let same = tags
        .iter()
        .zip(TORN)
        .all(|(tag, (closes, name))| tag.closes == closes && tag.name == name);
    let joined = tags
        .windows(2)
        .all(|pair| pair[0].at.end == pair[1].at.start);
    let [.., link_end, link, image, end] = tags else {
        return None;
    };
    let own = link.attribute("href").is_some() && link.attribute("href") == image.attribute("src");
    (same && joined && own).then_some((image, link_end.at.start, link.at.start..end.at.end))
}

fn spaces_after_pictures(source: &str) -> Vec<bool> {
    source
        .split(PICTURE_END)
        .skip(1)
        .map(|rest| {
            let link_end = rest.trim_start();
            link_end.len() < rest.len() && link_end.starts_with("</a>")
        })
        .collect()
}

pub fn from_markdown<'a>(
    answer: &str,
    source: &str,
    raw_html: impl Iterator<Item = &'a str>,
) -> FilePage {
    let tags = tags(answer);
    let mut authors = Authors::read(raw_html, &tags);
    let spaces = spaces_after_pictures(source);
    let pictures = tags.iter().filter(|t| t.closes && t.name == "picture");
    let known = pictures.count() == spaces.len();
    let mut spaces = spaces.into_iter().map(|space| space && known);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut open: Vec<Open<'_>> = Vec::new();
    let mut moved = 0..0;
    for (i, tag) in tags.iter().enumerate() {
        if moved.contains(&tag.at.start) {
            continue;
        }
        if tag.closes {
            if open.last().is_none_or(|o| o.name != tag.name) {
                continue;
            }
            let Some(closed) = open.pop() else {
                continue;
            };
            let in_picture = open.last().is_some_and(|o| o.name == "picture");
            match tag.name {
                "a" if in_picture => edits.push((tag.at.clone(), String::new())),
                "picture" => {
                    let space = spaces.next().unwrap_or_default();
                    if let Some((image, link_end, torn)) = torn_image(&tags[i..]) {
                        let start = tag.at.start;
                        edits.push((start..start, authors.draw(image, true)));
                        if space {
                            edits.push((link_end..link_end, " ".to_string()));
                        }
                        edits.push((torn.clone(), String::new()));
                        moved = torn;
                    }
                }
                "details" if !closed.has_summary => {
                    let end = closed.at.end;
                    edits.push((end..end, DEFAULT_SUMMARY.to_string()));
                }
                "table" if open.iter().all(|o| o.name != "table") => {
                    let start = answer[closed.at.clone()].to_string();
                    edits.push((closed.at, format!("<{TABLE_PARENT}>{start}")));
                    edits.push((tag.at.clone(), format!("{}</{TABLE_PARENT}>", tag.text)));
                }
                "blockquote" => {
                    let marker = closed.marker;
                    if let Some(marker) = marker.filter(|m| m.has_content(answer, tag.at.start)) {
                        let mut head = marker.alert.head();
                        if marker.in_paragraph {
                            head.push_str("<p>");
                        }
                        edits.push((closed.at.start..marker.content, head));
                        edits.push((tag.at.clone(), "</div>".to_string()));
                    }
                }
                _ => {}
            }
            continue;
        }
        let in_picture = match open.as_slice() {
            [.., outer, link] if link.name == "a" => outer.name == "picture",
            [.., parent] => parent.name == "picture",
            [] => false,
        };
        match tag.name {
            "a" if in_picture => edits.push((tag.at.clone(), String::new())),
            "img" => edits.push((tag.at.clone(), authors.draw(tag, in_picture))),
            "summary" => {
                if let Some(parent) = open.last_mut() {
                    parent.has_summary = true;
                }
            }
            _ => {}
        }
        if !VOID.contains(&tag.name) && !tag.text.ends_with("/>") {
            let quote = open.is_empty() && tag.name == "blockquote";
            open.push(Open {
                name: tag.name,
                at: tag.at.clone(),
                has_summary: false,
                marker: quote.then(|| Marker::read(answer, tag.at.end)).flatten(),
            });
        }
    }
    edits.sort_by_key(|(at, _)| (at.start, at.end));
    let mut out = String::with_capacity(answer.len());
    let mut done = 0;
    for (at, text) in edits {
        out.push_str(&answer[done..at.start]);
        out.push_str(&text);
        done = at.end;
    }
    out.push_str(&answer[done..]);
    FilePage {
        html: out,
        lost_image_size: authors.lost,
    }
}
