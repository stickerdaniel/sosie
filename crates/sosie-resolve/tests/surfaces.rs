use serde_json::{json, Value};
use sosie_core::github::{render_markdown, Options, Origin as CoreOrigin, Surface};
use sosie_core::{Fonts, Theme};
use sosie_resolve::model::{Html, MarkdownSurface, Origin};
use sosie_resolve::{draw, BodyPage, Resolved};

mod common;
use common::recorded::read;

fn body(key: &str) -> String {
    let v: Value =
        serde_json::from_slice(&read(&format!("tests/fixtures/github/markdown/{key}.json")))
            .unwrap();
    v["markdownHtml"].as_str().unwrap().to_string()
}

#[test]
fn a_resolved_body_draws_the_task_list_of_its_page_like_the_direct_render() {
    let fonts = Fonts::new();
    let html = body("k01-task-tight");
    let opts = Options {
        origin: CoreOrigin::MarkdownEndpoint,
        ..Options::new(454.0, Theme::Light)
    };
    let mut lists = Vec::new();
    for (page, surface) in [
        (Some(BodyPage::Issue), Surface::Issue),
        (Some(BodyPage::Pull), Surface::PullRequestDescription),
        (Some(BodyPage::File), Surface::File),
        (None, Surface::Issue),
    ] {
        let resolved = Resolved::Markdown(MarkdownSurface {
            page,
            now: None,
            body: Html {
                html: html.clone(),
                origin: Origin::MarkdownEndpoint,
            },
            resolve: None,
            media: Default::default(),
        });
        let drawn = draw::layout(&resolved, &fonts, &opts).unwrap();
        let direct = render_markdown(
            &fonts,
            &html,
            &Options {
                surface,
                ..opts.clone()
            },
        )
        .unwrap();
        assert_eq!(drawn.list, direct.list, "{page:?}");
        assert_eq!(drawn.report, direct.report, "{page:?}");
        lists.push(drawn.list);
    }
    assert_ne!(lists[0], lists[1]);
    let parsed = Resolved::parse(
        br#"{"kind":"markdown","body":{"html":"<p>x</p>","origin":"markdown-endpoint"}}"#,
    )
    .unwrap();
    assert!(matches!(
        parsed,
        Resolved::Markdown(MarkdownSurface { page: None, .. })
    ));
}

#[test]
fn a_relative_time_reads_the_time_of_its_page() {
    let fonts = Fonts::new();
    let opts = Options::new(600.0, Theme::Light);
    let at = "2026-12-01T21:00:00Z";
    let author = json!({ "login": "octo" });
    let page = |kind: &str, now: Option<&str>, time: &str| {
        let html = json!({ "html": format!("<p>Ran {time}</p>"), "origin": "posted" });
        let reply = json!({ "author": author, "createdAt": at, "body": html });
        let thread = json!({ "path": "a.rs", "body": html, "replies": [reply] });
        let mut page = json!({ "kind": kind });
        let fields = match kind {
            "markdown" => json!({ "body": html }),
            "comment" => {
                json!({ "page": "issue", "author": author, "createdAt": at, "body": html })
            }
            "review" => json!({
                "event": "COMMENT",
                "author": author,
                "reviewerIsAuthor": false,
                "createdAt": at,
                "body": html,
                "threads": [thread],
            }),
            _ => json!({ "author": author, "createdAt": at, "thread": thread }),
        };
        let page = page.as_object_mut().unwrap();
        page.extend(fields.as_object().unwrap().clone());
        page.extend(now.map(|now| ("now".to_string(), json!(now))));
        let resolved = Resolved::parse(json!(page).to_string().as_bytes()).unwrap();
        let drawn = draw::layout(&resolved, &fonts, &opts).unwrap();
        let elements = drawn.report.warnings.into_iter().map(|w| w.element);
        let unread = elements.filter(|e| e == "relative-time").count();
        (drawn.list, unread)
    };
    let time = format!(r#"<relative-time datetime="{at}">9pm</relative-time>"#);
    for kind in ["markdown", "comment", "review", "review-comment"] {
        let now = Some("2026-12-02T00:00:00Z");
        let (drawn, unread) = page(kind, now, &time);
        assert!(
            drawn == page(kind, now, "<span>3 hours ago</span>").0,
            "{kind}"
        );
        assert_eq!(unread, 0, "{kind}");
    }
    let (drawn, unread) = page("markdown", None, &time);
    assert!(drawn == page("markdown", None, "<span>9pm</span>").0);
    assert_eq!(unread, 1);
}
