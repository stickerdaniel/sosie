use serde_json::Value;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{render_markdown, Options, Surface, WarningCode};
use sosie_core::{Fonts, Pack, Theme};
use sosie_resolve::model::{BodyPage, Image, MarkdownSurface, Origin};
use sosie_resolve::{
    draw, resolve_file, Accept, Fetch, FetchError, FileTarget, Method, NoCache, Rate, Request,
    ResolveError, Resolved, Response,
};
use std::cell::RefCell;
use std::collections::BTreeMap;

mod common;
use common::recorded::*;

const SHA: &str = "c5d51b3c5583dbbae8b5184bd62d7bc6a3cc7240";
const LFS_POINTER: &[u8] =
    b"version https://git-lfs.github.com/spec/v1\noid sha256:cb54\nsize 1144422\n";

struct Answers {
    known: BTreeMap<String, Response>,
    seen: RefCell<Vec<Request>>,
}

impl Answers {
    fn new<const N: usize>(known: [(&str, Response); N]) -> Answers {
        Answers {
            known: known.map(|(url, r)| (url.to_string(), r)).into(),
            seen: RefCell::default(),
        }
    }

    fn file(html: &str) -> Answers {
        Answers::new([(REPO, named(CANARY)), (FILE, ok(answer_with(html)))])
    }

    fn addresses(&self) -> Vec<String> {
        let seen = self.seen.borrow();
        assert!(seen.iter().all(|r| r.method == Method::Get), "{seen:?}");
        seen.iter().map(|r| r.url.clone()).collect()
    }
}

impl Fetch for Answers {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.seen.borrow_mut().push(request.clone());
        let missing = || answer(404, b"{}".to_vec(), Rate::default());
        Ok(self
            .known
            .get(&request.url)
            .cloned()
            .unwrap_or_else(missing))
    }
}

const REPO: &str = "https://api.github.com/repos/stickerdaniel/sosie-canary";
const LINK: &str = "https://github.com/stickerdaniel/sosie-canary/blob/main/docs/guide/a.md";
const FILE: &str =
    "https://api.github.com/repos/stickerdaniel/sosie-canary/contents/docs/guide/a.md?ref=main";

fn named(repo: &str) -> Response {
    ok(format!(r#"{{"full_name":"{repo}"}}"#).into_bytes())
}

fn answer_with(html: &str) -> Vec<u8> {
    format!(
        r#"<div id="file" class="md" data-path="docs/guide/a.md"><article class="markdown-body entry-content container-lg" itemprop="text">{html}</article></div>"#
    )
    .into_bytes()
}

fn target(link: &str, reference: Option<&str>) -> Result<FileTarget, ResolveError> {
    FileTarget::parse(link, reference).unwrap_or_else(|| panic!("{link} names no file"))
}

fn resolve(link: &str, fetch: &Answers) -> Result<MarkdownSurface, ResolveError> {
    match resolve_file(&target(link, None)?, fetch, &NoCache, &FixedClock)? {
        Resolved::Markdown(m) => Ok(m),
        other => panic!("not markdown: {other:?}"),
    }
}

fn record(name: &str) -> Value {
    json(&format!("tests/fixtures/github/files/{name}.json"))
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_else(|| panic!("no {key}"))
}

fn recorded_file(name: &str, images: &[(&str, &str)]) -> (Value, Answers, String) {
    let file = record(name);
    let path = text(&file, "path").to_string();
    let mut fetch = Answers::new([
        (REPO, named(CANARY)),
        (
            &format!("{REPO}/contents/{path}?ref={SHA}"),
            ok(text(&file, "answer").as_bytes().to_vec()),
        ),
    ]);
    for (at, source) in images {
        let stored = text(&file["media"], source);
        if stored != "broken" {
            let bytes = recorded(&format!("files/media/{stored}"));
            let url = format!("{REPO}/contents/{at}?ref={SHA}");
            fetch.known.insert(url, ok(bytes));
        }
    }
    let link = format!("https://github.com/{CANARY}/blob/{SHA}/{path}");
    (file, fetch, link)
}

const GUIDE: [(&str, &str); 6] = [
    ("files/docs/media/badge.svg", "media/badge.svg"),
    ("media/card.png", "../../media/card.png"),
    ("media/wide.png", "/media/wide.png"),
    ("files/docs/media/%E5%9B%BE.png", "media/%E5%9B%BE.png"),
    (
        "files/docs/media/theme%20dark.png",
        "media/theme%20dark.png",
    ),
    (
        "files/docs/media/theme%20light.png",
        "media/theme%20light.png",
    ),
];

#[test]
fn a_file_link_asks_for_the_repository_the_file_and_its_own_images() {
    let (file, fetch, link) = recorded_file("files-docs-guide.md", &GUIDE);
    let resolved = resolve(&link, &fetch).unwrap();
    let mut want = vec![
        (REPO.to_string(), Accept::Json),
        (
            format!("{REPO}/contents/files/docs/guide.md?ref={SHA}"),
            Accept::Html,
        ),
    ];
    want.extend(GUIDE.map(|(at, _)| (format!("{REPO}/contents/{at}?ref={SHA}"), Accept::Raw)));
    fetch.addresses();
    let seen: Vec<_> = fetch
        .seen
        .borrow()
        .iter()
        .map(|r| (r.url.clone(), r.accept))
        .collect();
    assert_eq!(seen, want);
    assert_eq!(resolved.page, Some(BodyPage::File));
    assert_eq!(resolved.body.origin, Origin::Posted);
    assert!(resolved
        .body
        .html
        .contains(r#"class="issue-link js-issue-link""#));
    assert_eq!(
        text(&file, "answer")
            .split_once(&resolved.body.html)
            .map(|(_, end)| end),
        Some("</article></div>")
    );
    let cost = resolved.resolve.unwrap();
    assert_eq!((cost.calls, cost.context.as_str()), (2, CANARY));
    assert_eq!(cost.warnings, []);
    assert!(resolved
        .media
        .values()
        .all(|i| matches!(i, Image::Loaded { .. })));
}

fn attributes(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tag in html
        .split('<')
        .filter(|t| t.starts_with("img ") || t.starts_with("source "))
    {
        let name = if tag.starts_with("img ") {
            " src=\""
        } else {
            " srcset=\""
        };
        let (_, value) = tag.split_once(name).unwrap();
        out.push(value.split(['"', '?']).next().unwrap().to_string());
    }
    out
}

#[test]
fn a_recorded_file_draws_like_the_html_of_its_page() {
    let mut fonts = Fonts::new();
    for asset in Pack::LAZY.into_iter().filter_map(Pack::asset) {
        fonts.register(read(asset)).unwrap();
    }
    let root = [("media/card.png", "../../media/card.png")];
    for (name, images) in [
        ("files-docs-guide.md", &GUIDE[..]),
        ("files-CHANGELOG.md", &[]),
        ("files-markdown-README.markdown", &root),
    ] {
        let (file, fetch, link) = recorded_file(name, images);
        let resolved = Resolved::Markdown(resolve(&link, &fetch).unwrap());
        let (_, page) = text(&file, "page").split_once('>').unwrap();
        let page = page.trim_end().strip_suffix("</article>").unwrap();
        let media = attributes(page)
            .into_iter()
            .zip(attributes(text(&file, "answer")))
            .map(|(shown, source)| {
                let bytes = recorded(&format!("files/media/{}", text(&file["media"], &source)));
                (shown, Fetched::Loaded(bytes.into()))
            });
        for theme in [Theme::Light, Theme::Dark] {
            let opts = Options::new(702.0, theme);
            let drawn = draw::layout(&resolved, &fonts, &opts).unwrap();
            let on_page = Options {
                surface: Surface::File,
                media: Media::new(media.clone()),
                ..opts
            };
            let direct = render_markdown(&fonts, page, &on_page).unwrap();
            assert!(drawn.list == direct.list, "{name}: {theme:?}");
            assert_eq!(drawn.report, direct.report, "{name}: {theme:?}");
        }
    }
}

#[test]
fn a_symbolic_link_draws_its_target_and_finds_images_beside_the_link() {
    let images = [
        ("media/card.png", "../../media/card.png"),
        ("media/wide.png", "/media/wide.png"),
    ];
    let (_, fetch, link) = recorded_file("files-guide.md", &images);
    let resolved = resolve(&link, &fetch).unwrap();
    assert!(resolved.body.html.contains("Last heading"));
    assert_eq!(resolved.media["media/badge.svg"], Image::Broken);
    assert_eq!(resolved.media["../../media/card.png"], Image::Unfetched);
}

#[test]
fn a_file_link_holds_a_repository_a_ref_and_a_path() {
    for (link, reference, want) in [
        (
            "https://github.com/o/r/blob/main/README.md",
            None,
            ("main", "README.md"),
        ),
        (
            "http://www.GitHub.com/o/r/blob/v1.0/docs/a.md?plain=1#L3",
            None,
            ("v1.0", "docs/a.md"),
        ),
        (
            "https://github.com/o/r/blob/main/docs/a%20b/%E5%9B%BE.md",
            None,
            ("main", "docs/a b/图.md"),
        ),
        (
            "https://github.com/o/r/blob/feature/x/docs/a.md",
            None,
            ("feature", "x/docs/a.md"),
        ),
        (
            "https://github.com/o/r/blob/feature/x/docs/a.md",
            Some("feature/x"),
            ("feature/x", "docs/a.md"),
        ),
        (
            "https://github.com/o/r/blob/a%26b%23c/a.md",
            Some("a&b#c"),
            ("a&b#c", "a.md"),
        ),
        (
            "https://github.com/o/r/blob/refs/heads/main/docs/a.md",
            None,
            ("refs/heads/main", "docs/a.md"),
        ),
        (
            "https://github.com/o/r/blob/refs/tags/v1.0/a.md",
            None,
            ("refs/tags/v1.0", "a.md"),
        ),
        (
            "https://github.com/o/r/blob/refs/heads/feature/x/a.md",
            Some("feature/x"),
            ("refs/heads/feature/x", "a.md"),
        ),
        (
            "https://github.com/o/r/blob/refs/heads/feature/x/a.md",
            Some("refs/heads/feature/x"),
            ("refs/heads/feature/x", "a.md"),
        ),
        (
            "https://github.com/o/r/blob/refs/a.md",
            None,
            ("refs", "a.md"),
        ),
        (
            "https://github.com/o/r/blob/main/%252e%252e/a.md",
            None,
            ("main", "%2e%2e/a.md"),
        ),
    ] {
        let found = target(link, reference).unwrap();
        assert_eq!(
            (found.reference.as_str(), found.path.to_string().as_str()),
            want,
            "{link}"
        );
        assert_eq!(found.repo.to_string(), "o/r", "{link}");
    }
    for link in [
        "https://github.com/o/r/issues/3",
        "https://github.com/o/r/tree/main/docs",
        "https://github.com/o/r",
        "https://github.com.evil.example/o/r/blob/main/README.md",
        "https://user@github.com/o/r/blob/main/README.md",
        "https://github.com/../r/blob/main/README.md",
    ] {
        assert_eq!(FileTarget::parse(link, None), None, "{link}");
    }
}

#[test]
fn the_ref_is_one_value_of_the_query() {
    let link = "https://github.com/stickerdaniel/sosie-canary/blob/a%26ref=b%23c/x/a.md";
    let fetch = Answers::new([(REPO, named(CANARY))]);
    let target = target(link, Some("a&ref=b#c/x")).unwrap();
    resolve_file(&target, &fetch, &NoCache, &FixedClock).unwrap_err();
    assert_eq!(
        fetch.addresses()[1],
        format!("{REPO}/contents/a.md?ref=a%26ref%3Db%23c%2Fx")
    );
}

#[test]
fn a_link_that_climbs_is_refused_before_any_request() {
    for path in [
        "../../user/repos",
        "%2e%2e/%2e%2e/%2E%2E/octocat/Hello-World/contents/README",
        "docs/..%2f..%2f..%2f..%2fuser",
        "docs/%2e%2e/a.md",
        "docs%5c..%5c..%5ca.md",
        "docs/..\\..\\a.md",
        "docs/a%00.md",
        "docs/a%0a.md",
        "",
    ] {
        let link = format!("https://github.com/{CANARY}/blob/main/{path}");
        let refused = target(&link, None).unwrap_err();
        assert_eq!(refused.code(), "url-unsupported", "{link}");
        assert!(refused.is_input(), "{link}");
    }
    for reference in ["", "dev", "main/docs/a.md"] {
        let link = format!("https://github.com/{CANARY}/blob/main/docs/a.md");
        let refused = target(&link, Some(reference)).unwrap_err();
        assert_eq!(refused.code(), "url-unsupported", "{reference:?}");
    }
}

const RAW_CARD: &str =
    "https://raw.githubusercontent.com/stickerdaniel/sosie-canary/main/media/card.png";
const GITHUB_CARD: &str = "https://github.com/stickerdaniel/sosie-canary/raw/main/media/card.png";

#[test]
fn an_image_address_reaches_an_image_host_or_a_file_of_the_same_repository() {
    let contents = |path: &str| Some(format!("{REPO}/contents/{path}?ref=main"));
    for (address, asked) in [
        ("b.png", contents("docs/guide/b.png")),
        ("../b.png?raw=true#x", contents("docs/b.png")),
        (
            "%252e%252e/%252e%252e/user",
            contents("docs/guide/%252e%252e/%252e%252e/user"),
        ),
        ("/user", contents("user")),
        ("b.png?ref=other&amp;x=/../", contents("docs/guide/b.png")),
        ("../../../user", None),
        (
            "%2e%2e/%2e%2e/%2e%2e/%2E%2E/octocat/Hello-World/contents/README",
            None,
        ),
        ("..%2f..%2f..%2fuser", None),
        ("/%2e%2e/%2e%2e/user", None),
        ("%5c..%5c..%5cuser", None),
        ("//api.github.com/user", None),
        ("https://api.github.com/user", None),
        ("HTTPS://api.github.com/user", None),
        (" https://api.github.com/user", None),
        ("https:api.github.com/user", None),
        (RAW_CARD, Some(RAW_CARD.to_string())),
        (GITHUB_CARD, Some(GITHUB_CARD.to_string())),
        (
            "https://github.com/stickerdaniel/sosie-canary/blob/main/media/card.png",
            None,
        ),
        ("data:image/png;base64,AAAA", None),
        ("", None),
    ] {
        for html in [
            format!(r#"<p><img src="{address}" alt="x"></p>"#),
            format!(
                r#"<picture><source media="(prefers-color-scheme: dark)" srcset="{address}"><img alt="x"></picture>"#
            ),
        ] {
            let fetch = Answers::file(&html);
            resolve(LINK, &fetch).unwrap();
            let mut want = vec![REPO.to_string(), FILE.to_string()];
            want.extend(asked.clone());
            assert_eq!(fetch.addresses(), want, "{html}");
        }
    }
}

#[test]
fn an_own_image_is_broken_only_when_github_has_no_such_file() {
    let image = format!("{REPO}/contents/docs/guide/b.png?ref=main");
    let png = recorded(
        "files/media/c99f7efe6f3babb7552a6772e514452b678d3f82d9f49230e0940802e92817b5.png",
    );
    for (status, body, want) in [
        (200, png.clone(), None),
        (404, b"{}".to_vec(), Some(Image::Broken)),
        (403, b"{}".to_vec(), Some(Image::Unfetched)),
        (429, b"{}".to_vec(), Some(Image::Unfetched)),
        (502, b"{}".to_vec(), Some(Image::Unfetched)),
        (200, LFS_POINTER.to_vec(), Some(Image::Unfetched)),
    ] {
        let mut fetch = Answers::file(r#"<p><img src="b.png" alt="x"></p>"#);
        fetch
            .known
            .insert(image.clone(), answer(status, body, Rate::default()));
        let found = resolve(LINK, &fetch)
            .unwrap()
            .media
            .remove("b.png")
            .unwrap();
        match want {
            Some(want) => assert_eq!(found, want, "{status}"),
            None => assert!(matches!(found, Image::Loaded { .. }), "{status}"),
        }
    }
}

#[test]
fn a_folder_and_a_source_file_are_refused() {
    for name in ["files-docs", "files-source.rs"] {
        let (_, fetch, link) = recorded_file(name, &[]);
        let refused = resolve(&link, &fetch).unwrap_err();
        assert_eq!(refused.code(), "url-unsupported", "{name}: {refused}");
        assert!(refused.is_input(), "{name}");
        assert_eq!(fetch.addresses().len(), 2, "{name}");
    }
}

#[test]
fn a_missing_file_names_the_ref_and_the_option_for_one_with_a_slash() {
    let hint = "; --ref names a branch or tag with a slash";
    for (path, reference, name, at, hinted) in [
        ("feature/x/a.md", None, "x/a.md", "feature", true),
        (
            "feature/x/a.md",
            Some("feature/x"),
            "a.md",
            "feature/x",
            false,
        ),
        ("main/a.md", None, "a.md", "main", false),
        (
            "refs/heads/feature/x/a.md",
            None,
            "x/a.md",
            "refs/heads/feature",
            true,
        ),
    ] {
        let link = format!("https://github.com/{CANARY}/blob/{path}");
        let fetch = Answers::new([(REPO, named(CANARY))]);
        let target = target(&link, reference).unwrap();
        let missing = resolve_file(&target, &fetch, &NoCache, &FixedClock).unwrap_err();
        assert_eq!(
            missing.to_string(),
            format!(
                "not-found-or-private: {CANARY} has no {name} at the ref {at}{}",
                if hinted { hint } else { "" }
            )
        );
        assert!(!missing.is_input(), "{path}");
    }
}

#[test]
fn a_file_over_githubs_limit_is_no_missing_right() {
    let too_large = r#"{"message":"Either the raw or object media type must be used for this endpoint for blobs between 1-100 MB. The raw type will return the file contents, and the JSON type will return the file's metadata. Please try again with a valid media type.","errors":[{"resource":"Blob","field":"data","code":"too_large"}],"documentation_url":"https://docs.github.com/rest/repos/contents#get-repository-content","status":"403"}"#;
    for (body, code, input) in [
        (too_large, "file-too-large", true),
        ("{}", "forbidden", false),
    ] {
        let refusal = answer(403, body.as_bytes().to_vec(), Rate::default());
        let fetch = Answers::new([(REPO, named(CANARY)), (FILE, refusal)]);
        let refused = resolve(LINK, &fetch).unwrap_err();
        assert_eq!((refused.code(), refused.is_input()), (code, input));
        assert_eq!(refused.to_string().contains("larger than 1 MB"), input);
    }
}

#[test]
fn a_file_holds_at_most_1_mib_of_html() {
    let code = |bytes| {
        let fetch = Answers::file(&"x".repeat(bytes));
        resolve(LINK, &fetch).err().map(|e| e.code())
    };
    assert_eq!(code(1 << 20), None);
    assert_eq!(code((1 << 20) + 1), Some("html-too-large"));
}

#[test]
fn too_few_calls_left_stop_the_file_before_its_images() {
    let html = r#"<p><img src="a.png"><img src="b.png"><img src="https://camo.githubusercontent.com/1/2"></p>"#;
    let left = |remaining| Rate {
        remaining: Some(remaining),
        reset: Some(NOW + 60),
        ..Rate::default()
    };
    for (after_repo, after_file, calls) in [(0, 0, 1), (1, 0, 2), (2, 1, 2), (3, 2, 5)] {
        let mut fetch = Answers::file(html);
        fetch.known.get_mut(REPO).unwrap().rate = left(after_repo);
        fetch.known.get_mut(FILE).unwrap().rate = left(after_file);
        let resolved = resolve(LINK, &fetch);
        assert_eq!(fetch.addresses().len(), calls, "{after_repo} {after_file}");
        assert_eq!(
            resolved.err().map(|e| e.code()),
            (calls < 5).then_some("rate-limited"),
            "{after_repo} {after_file}"
        );
    }
}

#[test]
fn a_renamed_repository_is_asked_under_its_new_name() {
    let moved =
        "https://api.github.com/repos/stickerdaniel/moved/contents/docs/guide/a.md?ref=main";
    let image =
        "https://api.github.com/repos/stickerdaniel/moved/contents/docs/guide/b.png?ref=main";
    let fetch = Answers::new([
        (REPO, named("stickerdaniel/moved")),
        (moved, ok(answer_with(r#"<p><img src="b.png"></p>"#))),
    ]);
    let cost = resolve(LINK, &fetch).unwrap().resolve.unwrap();
    assert_eq!(fetch.addresses(), [REPO, moved, image]);
    assert_eq!(cost.context, "stickerdaniel/moved");
    let warned: Vec<_> = cost
        .warnings
        .iter()
        .map(|w| (w.code, w.element.as_str()))
        .collect();
    assert_eq!(
        warned,
        [(WarningCode::RepositoryRenamed, "stickerdaniel/moved")]
    );
}
