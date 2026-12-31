use serde_json::{json, Value};
use sosie_core::github::{Options, WarningCode};
use sosie_core::{Fonts, Pack, Theme};
use sosie_resolve::model::{BodyPage, Image, MarkdownSurface, Origin};
use sosie_resolve::{
    draw, resolve_file, resolve_file_draft, Accept, FileDraft, FileTarget, Method, NoCache, Rate,
    Repo, RepoPath, ResolveError, Resolved, MAX_FILE_BYTES,
};

mod common;
use common::recorded::*;

const MARKDOWN: &str = "https://api.github.com/markdown";
const CARD: &str = "c99f7efe6f3babb7552a6772e514452b678d3f82d9f49230e0940802e92817b5";
const DARK: &str = "2f3b2a07352d367f282dec854dace5d9ee7fc5c5aa8b87efe1148dbdb61df6ca";
const LIGHT: &str = "0c6b8616615afade534f212217e88d35f47b29233cb5713904c211e67441df0f";
const REMOTE_CARDS: [&str; 4] = [
    "https://camo.githubusercontent.com/43116f9e4a4d0fc816f8b58d4e9bd82513e27214aa3eebc89446f194b8120289/68747470733a2f2f737469636b657264616e69656c2e6769746875622e696f2f736f7369652d63616e6172792f6d656469612f636172642e706e67",
    "https://raw.githubusercontent.com/stickerdaniel/sosie-canary/main/media/card.png",
    "https://github.com/stickerdaniel/sosie-canary/raw/main/media/card.png",
    "https://avatars.githubusercontent.com/u/63877413?v=4",
];
const DRAWN_BY_A_SCRIPT: [(&str, &[&str]); 6] = [
    ("enriched.md", &["geojson", "mermaid", "stl", "topojson"]),
    ("front/broken.md", &["front matter"]),
    ("front/crlf.md", &["front matter"]),
    ("front/mapping.md", &["front matter"]),
    ("front/spaces.md", &["front matter"]),
    ("math.md", &["math"]),
];
const DRAWN_APART: [&str; 3] = ["attachments.md", "footnotes.md", "pictures.md"];
const MATH_WITHOUT_A_WARNING: [&str; 3] = ["$x $", "<p>$x$</p>", "\\$x$"];

fn drafts() -> Value {
    json("tests/fixtures/github/files/drafts.json")
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_else(|| panic!("no {key}"))
}

fn draft(path: &str, reference: Option<&str>, text: &str) -> FileDraft {
    FileDraft {
        repo: Repo::parse(CANARY).unwrap(),
        path: RepoPath::parse(path).unwrap(),
        reference: reference.map(str::to_string),
        text: text.to_string(),
    }
}

fn resolve(draft: &FileDraft, fetch: &Answers) -> Result<MarkdownSurface, ResolveError> {
    match resolve_file_draft(draft, &|_| None, fetch, &NoCache, &FixedClock)? {
        Resolved::Markdown(m) => Ok(m),
        other => panic!("not markdown: {other:?}"),
    }
}

fn answering(html: &str) -> Answers {
    Answers::new([
        (REPO, named(CANARY)),
        (MARKDOWN, ok(html.as_bytes().to_vec())),
    ])
}

fn warned(surface: &MarkdownSurface) -> Vec<(WarningCode, &str)> {
    let warnings = &surface.resolve.as_ref().unwrap().warnings;
    warnings
        .iter()
        .map(|w| (w.code, w.element.as_str()))
        .collect()
}

fn unsupported<'a>(elements: &[&'a str]) -> Vec<(WarningCode, &'a str)> {
    elements
        .iter()
        .map(|e| (WarningCode::UnsupportedElement, *e))
        .collect()
}

fn all_fonts() -> Fonts {
    let mut fonts = Fonts::new();
    for asset in Pack::LAZY.into_iter().filter_map(Pack::asset) {
        fonts.register(read(asset)).unwrap();
    }
    fonts
}

#[test]
fn a_draft_draws_like_the_same_file_after_its_push() {
    let recorded_drafts = drafts();
    let sha = text(&recorded_drafts, "sha");
    let fonts = all_fonts();
    let image = |name: &str| ok(recorded(&format!("files/media/{name}.png")));
    for (name, file) in recorded_drafts["files"].as_object().unwrap() {
        let known = |n: &str| DRAWN_BY_A_SCRIPT.iter().any(|(known, _)| *known == n);
        if known(name) || DRAWN_APART.contains(&name.as_str()) {
            continue;
        }
        let path = format!("{}{name}", text(&recorded_drafts, "folder"));
        let page = format!("{REPO}/contents/{path}?ref={sha}");
        let mut fetch = answering(text(file, "markdown"));
        let answer = text(file, "answer").as_bytes().to_vec();
        fetch.known.insert(page, ok(answer));
        for (at, stored) in [("card", CARD), ("theme-dark", DARK), ("theme-light", LIGHT)] {
            let url = format!("{REPO}/contents/media/{at}.png?ref={sha}");
            fetch.known.insert(url, image(stored));
        }
        for url in REMOTE_CARDS {
            fetch.known.insert(url.to_string(), image(CARD));
        }
        let drafted = resolve(&draft(&path, Some(sha), text(file, "source")), &fetch).unwrap();
        let uncoloured = [(WarningCode::HighlightUnavailable, "pre")];
        let unknown_language = usize::from(name == "code.md");
        assert_eq!(warned(&drafted), uncoloured[..unknown_language], "{name}");
        assert!(
            drafted
                .media
                .values()
                .all(|i| matches!(i, Image::Loaded { .. })),
            "{name}"
        );
        let link = format!("https://github.com/{CANARY}/blob/{sha}/{path}");
        let target = FileTarget::parse(&link, None).unwrap().unwrap();
        let pushed = resolve_file(&target, &fetch, &NoCache, &FixedClock).unwrap();
        let drafted = Resolved::Markdown(drafted);
        for theme in [Theme::Light, Theme::Dark] {
            let opts = Options::new(838.0, theme);
            let [drafted, pushed] =
                [&drafted, &pushed].map(|r| draw::layout(r, &fonts, &opts).unwrap());
            assert!(drafted.list == pushed.list, "{name}: {theme:?}");
            assert_eq!(
                drafted.report.warnings, pushed.report.warnings,
                "{name}: {theme:?}"
            );
        }
    }
}

#[test]
fn an_image_on_the_disk_comes_first_and_sends_no_request() {
    let html = r#"<p><img src="a%20b.png"><img src="/big.png"><img src="c.png"><img src="https://example.com/d.png"></p>"#;
    let on_disk = |path: &RepoPath| match path.to_string().as_str() {
        "docs/a b.png" => Some(b"disk".to_vec()),
        "big.png" => Some(b"version https://git-lfs.github.com/spec/v1\n".to_vec()),
        "docs/c.png" => None,
        other => panic!("asked for {other}"),
    };
    let pushed = format!("{REPO}/contents/docs/c.png");
    let mut fetch = answering(html);
    fetch.known.insert(pushed.clone(), ok(b"pushed".to_vec()));
    fetch.known.get_mut(REPO).unwrap().rate = Rate {
        remaining: Some(1),
        reset: Some(NOW + 60),
        ..Rate::default()
    };
    let draft = draft("docs/README.md", None, "Hi\n");
    let drawn = resolve_file_draft(&draft, &on_disk, &fetch, &NoCache, &FixedClock).unwrap();
    let loaded = |bytes: &str| Image::Loaded {
        bytes: bytes.to_string(),
    };
    let images = drawn.images();
    assert_eq!(images["a%20b.png"], loaded("ZGlzaw=="));
    assert_eq!(images["/big.png"], Image::Unfetched);
    assert_eq!(images["c.png"], loaded("cHVzaGVk"));
    assert_eq!(images["https://example.com/d.png"], Image::Unfetched);
    let seen: Vec<String> = fetch.seen.borrow().iter().map(|r| r.url.clone()).collect();
    assert_eq!(seen, [REPO, MARKDOWN, &pushed]);
}

#[test]
fn a_draft_asks_for_the_repository_its_markdown_and_its_own_images() {
    let html = r#"<p><img src="a%20b.png"><img src="../../secret.png"><img src="%2e%2e/%2e%2e/user"><img src="/x/y.png?raw=true"></p>"#;
    for (reference, query) in [(None, ""), (Some("feature/x&y"), "?ref=feature%2Fx%26y")] {
        let fetch = answering(html);
        let surface = resolve(&draft("docs/README.md", reference, "Hi\n"), &fetch).unwrap();
        let seen: Vec<_> = fetch
            .seen
            .borrow()
            .iter()
            .map(|r| (r.method, r.url.clone(), r.accept))
            .collect();
        assert_eq!(
            seen,
            [
                (Method::Get, REPO.to_string(), Accept::Json),
                (Method::Post, MARKDOWN.to_string(), Accept::Json),
                (
                    Method::Get,
                    format!("{REPO}/contents/docs/a%20b.png{query}"),
                    Accept::Raw
                ),
                (
                    Method::Get,
                    format!("{REPO}/contents/x/y.png{query}"),
                    Accept::Raw
                ),
            ]
        );
        let sent: Value =
            serde_json::from_slice(fetch.seen.borrow()[1].body.as_ref().unwrap()).unwrap();
        assert_eq!(
            sent,
            json!({ "text": "Hi\n", "mode": "markdown", "context": CANARY })
        );
        assert_eq!(surface.page, Some(BodyPage::File));
        assert_eq!(surface.body.origin, Origin::MarkdownEndpoint);
        assert_eq!(surface.media["../../secret.png"], Image::Unfetched);
        assert_eq!(surface.media["a%20b.png"], Image::Broken);
    }
}

#[test]
fn a_draft_names_what_the_page_draws_with_a_script_or_a_table() {
    let recorded_drafts = drafts();
    for (name, lost) in DRAWN_BY_A_SCRIPT {
        let file = &recorded_drafts["files"][name];
        let fetch = answering(text(file, "markdown"));
        let surface = resolve(&draft(name, None, text(file, "source")), &fetch).unwrap();
        assert_eq!(warned(&surface), unsupported(lost), "{name}");
        assert_eq!(fetch.seen.borrow().len(), 2, "{name}");
    }

    let file = &recorded_drafts["files"]["footnotes.md"];
    let fetch = answering(text(file, "markdown"));
    let surface = resolve(&draft("a.md", None, text(file, "source")), &fetch).unwrap();
    let opts = Options::new(838.0, Theme::Light);
    let drawn = draw::layout(&Resolved::Markdown(surface), &all_fonts(), &opts).unwrap();
    assert!(drawn.report.warnings.iter().any(|w| w.element == "section"));
}

#[test]
fn a_size_that_fits_two_images_is_named() {
    let image =
        |style: &str| format!(r#"<img src="https://example.com/a.png" alt="A" style="{style}">"#);
    let answered = image("max-width: 100%;").repeat(2);
    for (first, second, lost) in [
        ("width: 2em", "width: 3em", true),
        ("width: 2em", "width: 2em", false),
    ] {
        let text = format!("{}\n\nText {}\n", image(first), image(second));
        let surface = resolve(&draft("a.md", None, &text), &answering(&answered)).unwrap();
        let sized = surface
            .body
            .html
            .matches("width: 2em; max-width: 100%;")
            .count();
        assert_eq!(sized, if lost { 0 } else { 2 });
        assert_eq!(
            warned(&surface),
            unsupported(&["image size"][..usize::from(lost)])
        );
    }
}

#[test]
fn a_bare_attachment_link_is_a_missing_video() {
    let video = "https://github.com/user-attachments/assets/b1f1b7e4-0000-4000-8000-000000000000";
    for (html, lost) in [
        (format!(r#"<p><a href="{video}">{video}</a></p>"#), true),
        (format!(r#"<p><a href="{video}">the video</a></p>"#), false),
        (
            r#"<p><a href="https://github.com/o/r">https://github.com/o/r</a></p>"#.to_string(),
            false,
        ),
    ] {
        let surface = resolve(&draft("a.md", None, "x"), &answering(&html)).unwrap();
        let want = [(WarningCode::MissingMedia, "video")];
        assert_eq!(warned(&surface), want[..usize::from(lost)], "{html}");
    }
}

#[test]
fn math_gives_its_warning_where_github_typesets_it() {
    for case in drafts()["math"].as_array().unwrap() {
        let source = text(case, "source");
        let typeset = case["math"].as_bool().unwrap();
        let surface = resolve(&draft("a.md", None, source), &answering("<p>x</p>")).unwrap();
        let known_miss = MATH_WITHOUT_A_WARNING.contains(&source);
        assert!(typeset || !known_miss, "{source:?}");
        let want: &[&str] = if typeset && !known_miss {
            &["math"]
        } else {
            &[]
        };
        assert_eq!(warned(&surface), unsupported(want), "{source:?}");
    }
}

#[test]
fn a_text_over_githubs_limit_is_refused_before_any_request() {
    for (text, refused) in [
        ("x".repeat(MAX_FILE_BYTES), false),
        ("x".repeat(MAX_FILE_BYTES + 1), true),
        ("\u{e9}".repeat(200_000), true),
    ] {
        let fetch = answering("<p>x</p>");
        let resolved = resolve(&draft("a.md", None, &text), &fetch);
        assert_eq!(fetch.seen.borrow().is_empty(), refused);
        let Err(e) = resolved else {
            assert!(!refused);
            continue;
        };
        assert_eq!((e.code(), e.is_input()), ("file-too-large", true));
        assert!(e.to_string().contains("400000 bytes"), "{e}");
    }
}

#[test]
fn a_text_that_github_refuses_for_its_size_is_a_wrong_input() {
    let refusal = r#"{"message":"This API renders Markdown text up to 400 KB in size. The requested text is too large to render via the API.","errors":[{"resource":"Markdown","field":"data","code":"too_large"}],"documentation_url":"https://docs.github.com/rest/markdown/markdown#render-a-markdown-document","status":"403"}"#;
    let mut fetch = answering("");
    let refusal = answer(403, refusal.as_bytes().to_vec(), Rate::default());
    fetch.known.insert(MARKDOWN.to_string(), refusal);
    let e = resolve(&draft("a.md", None, "a\n"), &fetch).unwrap_err();
    assert_eq!((e.code(), e.is_input()), ("file-too-large", true));
    assert!(e.to_string().contains("refuses the text of 2 bytes"), "{e}");
}

#[test]
fn a_draft_in_a_renamed_repository_takes_its_images_from_the_new_name() {
    let mut fetch = answering(r#"<p><img src="b.png"></p>"#);
    fetch
        .known
        .insert(REPO.to_string(), named("stickerdaniel/moved"));
    let surface = resolve(&draft("docs/a.md", Some("main"), "x"), &fetch).unwrap();
    assert_eq!(
        fetch.seen.borrow()[2].url,
        "https://api.github.com/repos/stickerdaniel/moved/contents/docs/b.png?ref=main"
    );
    assert_eq!(
        warned(&surface),
        [(WarningCode::RepositoryRenamed, "stickerdaniel/moved")]
    );
}

#[test]
fn too_few_calls_left_stop_the_draft_before_its_images() {
    let html = r#"<p><img src="a.png"><img src="b.png"></p>"#;
    for (remaining, calls) in [(1, 2), (2, 4)] {
        let mut fetch = answering(html);
        fetch.known.get_mut(REPO).unwrap().rate = Rate {
            remaining: Some(remaining),
            reset: Some(NOW + 60),
            ..Rate::default()
        };
        let resolved = resolve(&draft("a.md", None, "x"), &fetch);
        assert_eq!(fetch.seen.borrow().len(), calls, "{remaining}");
        assert_eq!(
            resolved.err().map(|e| e.code()),
            (calls == 2).then_some("rate-limited"),
            "{remaining}"
        );
    }
}
