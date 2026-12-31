mod common;

use common::root;
use cpu_time::ThreadTime;
use serde_json::Value;
use sosie_core::github::file_page::from_markdown;
use std::time::Duration;

const APART: [&str; 8] = [
    "enriched.md",
    "footnotes.md",
    "front/broken.md",
    "front/crlf.md",
    "front/mapping.md",
    "front/spaces.md",
    "math.md",
    "sizes.md",
];

fn unsigned(address: &str) -> String {
    let signed = address.strip_prefix("https://private-user-images.githubusercontent.com/");
    let id = signed.and_then(|path| path.split_once('-')?.1.split('.').next());
    match id {
        Some(id) => format!("https://github.com/user-attachments/assets/{id}"),
        None => address.to_string(),
    }
}

fn attributes(tag: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = tag;
    while let Some((name, value)) = rest.split_once("=\"") {
        let (value, after) = value.split_once('"').unwrap();
        let name = name.rsplit(' ').next().unwrap();
        if ["src", "alt", "width", "height", "style", "class", "href"].contains(&name) {
            found.push(format!("{name}={}", unsigned(value)));
        }
        rest = after;
    }
    found.sort();
    found
}

fn skeleton(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in html.split('<').skip(1) {
        let (tag, text) = part.split_once('>').unwrap();
        let name = tag.split(' ').next().unwrap();
        match name {
            "div" if tag.contains("\"markdown-alert ") => {
                out.push(format!("alert {:?}", attributes(tag)));
            }
            "p" if tag.contains("markdown-alert-title") => out.push("alert title".to_string()),
            "path" if out.last().is_some_and(|t| t == "alert title") => {
                out.push(tag.to_string());
            }
            "summary" => out.push(format!("summary {text}")),
            "a" | "img" => out.push(format!("{name} {:?}", attributes(tag))),
            "blockquote"
            | "/blockquote"
            | "/a"
            | "picture"
            | "/picture"
            | "table"
            | "/table"
            | "markdown-accessiblity-table"
            | "/markdown-accessiblity-table" => out.push(name.to_string()),
            _ => {}
        }
    }
    out
}

fn page(answer: &str, source: &str) -> String {
    from_markdown(answer, source, std::iter::empty()).html
}

#[test]
fn the_answer_gets_the_alerts_titles_and_pictures_of_the_page() {
    let path = root().join("tests/fixtures/github/files/drafts.json");
    let drafts: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut alerts = 0;
    for (name, file) in drafts["files"].as_object().unwrap() {
        if APART.contains(&name.as_str()) {
            continue;
        }
        let pushed = skeleton(file["answer"].as_str().unwrap());
        let draft = skeleton(&page(
            file["markdown"].as_str().unwrap(),
            file["source"].as_str().unwrap(),
        ));
        assert_eq!(draft, pushed, "{name}");
        alerts += pushed.iter().filter(|t| *t == "alert title").count();
    }
    assert!(alerts > 20, "{alerts} alerts");
}

#[test]
fn a_panel_without_a_title_gets_one_before_its_table() {
    assert_eq!(
        page("<details><table></table></details>", ""),
        "<details><summary>Details</summary><markdown-accessiblity-table><table></table></markdown-accessiblity-table></details>"
    );
}

#[test]
fn a_linked_picture_keeps_the_space_of_its_own_text() {
    let answer = "<a href=\"x\"><themed-picture><picture></picture></themed-picture></a><a href=\"y\"><img src=\"y\"></a>";
    for (source, space) in [
        ("<a><picture></picture>\n</a>", " "),
        ("<a><picture></picture></a>", ""),
        ("<a><picture></picture> text</a>", ""),
        ("`</picture> </a>` <a><picture></picture></a>", ""),
    ] {
        assert_eq!(
            page(answer, source),
            format!("<a href=\"x\"><themed-picture><picture><img src=\"y\"></picture></themed-picture>{space}</a>"),
            "{source}"
        );
    }
}

#[test]
fn an_answer_without_the_six_cases_stays_as_it_is() {
    for html in [
        "",
        "<",
        "a < b",
        "<p>a",
        "</p>",
        "<blockquote><p>[!NOTE]\ntext</p>",
        "<blockquote><p>[!NOTE",
        "<blockquote>\n<p>[!N\u{f6}TE]\ntext</p>\n</blockquote>",
        "<blockquote>\n<p>text [!NOTE]</p>\n</blockquote>",
        "<img src=\"https://camo.githubusercontent.com/1/2\" width=\"1",
        "<img alt=\"width=&quot;1&quot; > height\" src=\"https://camo.githubusercontent.com/1/2\" width=\"1\" style=\"a\">",
        "<img src=\"https://githubusercontent.com.example.com/1\" width=\"1\" height=\"1\" style=\"a\">",
        "<img src=\"https://example.com/.githubusercontent.com\" width=\"1\" height=\"1\" style=\"a\">",
        "<img src=\"https://github.com/user-attachments/files/1\" width=\"1\" height=\"1\" style=\"a\">",
        "<details><summary>Title</summary></details>",
        "<a href=\"x\"><picture></picture></a><a href=\"y\"><img src=\"z\" style=\"a\"></a>",
    ] {
        assert_eq!(page(html, ""), html);
    }
}

fn size(answered: &str, sources: &[&str]) -> (String, bool) {
    let page = from_markdown(answered, "", sources.iter().copied());
    (page.html, page.lost_image_size)
}

#[test]
fn an_image_takes_the_size_that_its_author_gave_the_same_address_and_text() {
    let answer = r#"<img src="https://camo.githubusercontent.com/1" data-canonical-src="https://example.com/?a=1&amp;b=2" alt="&lt;b&gt;" style="max-width: 100%;">"#;
    let sized = answer.replace("style=\"", "style=\"width: 2em; ");
    for (source, page, lost) in [
        (
            "<IMG alt='<b>' src=https://example.com/?a=1&b=2 STYLE=width:2em>",
            sized.as_str(),
            false,
        ),
        (
            r#"<img alt="&lt;b&gt;" src="https://example.com/?a=1&amp;b=2" style="width: 2em">"#,
            &sized,
            false,
        ),
        (
            r#"<img alt="b" src="https://example.com/?a=1&amp;b=2" style="width: 2em">"#,
            answer,
            true,
        ),
        (
            r#"<img alt="&lt;b&gt;" src="https://example.com/" style="width: 2em">"#,
            answer,
            true,
        ),
        (
            r#"<img alt="other" src="https://example.com/" style="width: auto">"#,
            answer,
            false,
        ),
        (
            r#"<!-- <img alt="other" src="https://example.com/" style="width: 2em"> -->"#,
            answer,
            false,
        ),
    ] {
        assert_eq!(
            size(answer, &[source]),
            (page.to_string(), lost),
            "{source}"
        );
    }
}

#[test]
fn equal_images_with_two_sizes_keep_the_answer_and_are_named() {
    let answer = r#"<img src="a.png" alt="A" style="max-width: 100%;">"#;
    let sized = answer.replace("style=\"", "style=\"width: 9px; ");
    let source = |style: &str| format!(r#"<img src="a.png" alt="A" style="{style}">"#);
    let twice = answer.repeat(2);
    for (styles, page, lost) in [
        (vec!["width: 9px", "width:9px;"], sized.repeat(2), false),
        (vec!["width: 9px", "width: 8px"], twice.clone(), true),
        (vec!["width: 9px", ""], twice.clone(), true),
        (vec!["width: 9px"], twice.clone(), true),
        (vec!["", ""], twice.clone(), false),
        (vec!["color: red"], twice, false),
    ] {
        let sources: Vec<String> = styles.iter().map(|s| source(s)).collect();
        let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
        assert_eq!(
            size(&answer.repeat(2), &sources),
            (page, lost),
            "{styles:?}"
        );
    }
}

#[test]
fn equal_images_in_pictures_need_equal_styles() {
    let answer = r#"<picture><img src="a.png" alt="A" style="max-width: 100%;"></picture>"#;
    let source = |style: &str| format!(r#"<img src="a.png" alt="A" style="{style}">"#);
    let page = |style: &str| {
        answer
            .replace(r#" style="max-width: 100%;""#, style)
            .repeat(2)
    };
    for (first, second, style, lost) in [
        ("width: 9px", "width: 9px", r#" style="width: 9px""#, false),
        ("width: auto", "width: 0.5em", "", true),
    ] {
        let drawn = size(&answer.repeat(2), &[&source(first), &source(second)]);
        assert_eq!(drawn, (page(style), lost), "{first}");
    }
}

#[test]
fn ten_thousand_equal_images_are_compared_once() {
    let answer = r#"<img src="a.png" alt="A" style="max-width: 100%;">"#;
    let count = 10_000;
    let sources = |style: &dyn Fn(usize) -> String| -> Vec<String> {
        (1..=count)
            .map(|n| format!(r#"<img src="a.png" alt="A" style="{}">"#, style(n)))
            .collect()
    };
    let cost = |sources: Vec<String>| {
        let answer = answer.repeat(count);
        let start = ThreadTime::now();
        let page = from_markdown(&answer, "", sources.iter().map(String::as_str));
        (start.elapsed(), page)
    };
    for (style, lost) in [
        (
            &(|_| "width: 5px".to_string()) as &dyn Fn(usize) -> String,
            false,
        ),
        (&|n| format!("width: 5px; color: c{n}"), false),
        (&|n| format!("width: {n}px"), true),
    ] {
        let (time, page) = cost(sources(style));
        let sized = page.html.matches("width: 5px; ").count();
        assert_eq!(
            (sized, page.lost_image_size),
            (if lost { 0 } else { count }, lost)
        );
        assert!(time < Duration::from_secs(5), "{time:?}");
    }
}
