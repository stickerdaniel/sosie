use serde_json::Value;
use sosie_core::github::{render_markdown, Options, Origin as CoreOrigin, Surface};
use sosie_core::{Fonts, Theme};
use sosie_resolve::model::{Html, MarkdownSurface, Origin};
use sosie_resolve::{draw, PageKind, Resolved};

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
        (Some(PageKind::Issue), Surface::Issue),
        (Some(PageKind::Pull), Surface::PullRequestDescription),
        (None, Surface::Issue),
    ] {
        let resolved = Resolved::Markdown(MarkdownSurface {
            page,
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
