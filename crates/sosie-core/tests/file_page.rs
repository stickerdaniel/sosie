mod common;

use common::root;
use serde_json::Value;
use sosie_core::github::file_page::from_markdown;

const DRAWN_BY_A_SCRIPT: [&str; 7] = [
    "enriched.md",
    "footnotes.md",
    "front/broken.md",
    "front/crlf.md",
    "front/mapping.md",
    "front/spaces.md",
    "math.md",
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

#[test]
fn the_answer_gets_the_alerts_titles_and_pictures_of_the_page() {
    let path = root().join("tests/fixtures/github/files/drafts.json");
    let drafts: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut alerts = 0;
    for (name, file) in drafts["files"].as_object().unwrap() {
        if DRAWN_BY_A_SCRIPT.contains(&name.as_str()) {
            continue;
        }
        let page = skeleton(file["answer"].as_str().unwrap());
        let draft = skeleton(&from_markdown(
            file["markdown"].as_str().unwrap(),
            file["source"].as_str().unwrap(),
        ));
        assert_eq!(draft, page, "{name}");
        alerts += page.iter().filter(|t| *t == "alert title").count();
    }
    assert!(alerts > 20, "{alerts} alerts");
}

#[test]
fn a_panel_without_a_title_gets_one_before_its_table() {
    assert_eq!(
        from_markdown("<details><table></table></details>", ""),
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
            from_markdown(answer, source),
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
        assert_eq!(from_markdown(html, ""), html);
    }
}
