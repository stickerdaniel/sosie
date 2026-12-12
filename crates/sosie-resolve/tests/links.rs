use serde_json::Value;
use sosie_core::github::comment::badges;
use sosie_core::github::{render_comment, Comment, Instant, Options, Origin as CoreOrigin, Page};
use sosie_core::{rasterize, Fonts, Limits, Rect, Theme};
use sosie_resolve::model::{CommentSurface, Html, MarkdownSurface, Origin};
use sosie_resolve::{
    draw, resolve, resolve_url, Accept, Answer, Fetch, FetchError, Item, Method, NoCache, PageKind,
    Rate, Repo, Request, ResolveError, Resolved, Response, Spec, Target,
};
use std::num::NonZeroU64;

mod common;
use common::recorded::*;

const VARIANTS: [&str; 4] = ["light-390", "light-800", "dark-390", "dark-800"];
const BLOCK_EDGE: f32 = 0.5;
const SURFACE_HEIGHT: f32 = 1.0;

fn comment(resolved: Resolved) -> CommentSurface {
    match resolved {
        Resolved::Comment(c) => c,
        other => panic!("not a comment: {other:?}"),
    }
}

fn fonts() -> Fonts {
    let mut fonts = Fonts::new();
    for f in [
        "NotoColorEmoji.ttf",
        "NotoSansCJK-Regular.ttc",
        "NotoSansArabic-Regular.ttf",
        "NotoSansHebrew-Regular.ttf",
        "LiberationMono-Italic.ttf",
        "LiberationMono-BoldItalic.ttf",
    ] {
        fonts
            .register(read(&format!("assets/fonts/{f}")))
            .unwrap_or_else(|e| panic!("{f}: {e}"));
    }
    fonts
}

fn rect(v: &Value) -> Rect {
    let n = |k: &str| v[k].as_f64().unwrap() as f32;
    Rect {
        x: n("x"),
        y: n("y"),
        w: n("w"),
        h: n("h"),
    }
}

fn edges_near(a: Rect, b: Rect) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() <= BLOCK_EDGE;
    near(a.x, b.x) && near(a.y, b.y) && near(a.x + a.w, b.x + b.w) && near(a.y + a.h, b.y + b.h)
}

fn captures(variant: &str) -> Vec<Value> {
    let dir = root().join("tests/golden/page/comment").join(variant);
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
        .iter()
        .map(|n| json(&format!("tests/golden/page/comment/{variant}/{n}")))
        .collect()
}

#[test]
fn each_canary_comment_resolves_by_link_to_its_posted_html_and_gated_render() {
    let fonts = fonts();
    let limits = Limits::default();
    let now = Instant::parse(CLOCK).unwrap();
    let mut checked = 0;
    for variant in VARIANTS {
        for cap in captures(variant) {
            let key = cap["key"].as_str().unwrap();
            let fixture = json(&format!("tests/fixtures/github/markdown/{key}.json"));
            let id = fixture["id"].as_u64().unwrap();
            let issue = fixture["page"]["number"].as_u64().unwrap();
            let fetch = Recorded::new(canary_comment(id, issue));
            let resolved =
                link(fixture["url"].as_str().unwrap(), &fetch).unwrap_or_else(|e| panic!("{e}"));
            let c = comment(resolved.clone());
            let html = fixture["bodyHtml"].as_str().unwrap();
            let avatar = cap["avatar"]
                .as_str()
                .map(|sha| recorded(&format!("avatars/{sha}.png")));
            let labels = badges("OWNER", false, true);
            assert_eq!(
                (&c.body.html, c.body.origin),
                (&html.to_string(), Origin::Posted),
                "{key}"
            );
            assert_eq!(c.author.login, "stickerdaniel", "{key}");
            assert_eq!(c.author.badges, labels, "{key}");
            assert_eq!(c.author.avatar_bytes().unwrap(), avatar, "{key}");
            assert_eq!(
                c.created_at,
                fixture["createdAt"].as_str().unwrap(),
                "{key}"
            );
            assert_eq!(c.now, CLOCK, "{key}");
            assert!(c.linked, "{key}");
            let pull = fixture["page"]["kind"] == "pull";
            assert_eq!(fetch.calls(), if pull { 2 } else { 3 }, "{key}");
            let cost = c.resolve.as_ref().unwrap();
            assert_eq!(
                (cost.calls as usize, cost.origin, cost.context.as_str()),
                (fetch.calls(), Origin::Posted, CANARY),
                "{key}"
            );
            assert!(cost.warnings.is_empty(), "{key}: {:?}", cost.warnings);

            let theme = if variant.starts_with("light") {
                Theme::Light
            } else {
                Theme::Dark
            };
            let frame = rect(&cap["frame"]);
            let opts = Options {
                page_y: frame.y.rem_euclid(1.0),
                origin: CoreOrigin::Posted,
                ..Options::new(cap["viewport"].as_f64().unwrap() as f32, theme)
            };
            let gated = render_comment(
                &fonts,
                &Comment {
                    editor: None,
                    reactions: Default::default(),
                    page: match cap["kind"].as_str().unwrap() {
                        "issue" => Page::Issue,
                        _ => Page::Pull,
                    },
                    login: "stickerdaniel",
                    avatar: avatar.as_deref(),
                    created_at: Instant::parse(fixture["createdAt"].as_str().unwrap()).unwrap(),
                    now,
                    badges: &labels,
                    app: None,
                    body_html: html,
                    edited: false,
                },
                &opts,
            )
            .unwrap();
            let unlinked = Resolved::Comment(CommentSurface {
                linked: false,
                ..c.clone()
            });
            let drawn = draw::layout(&unlinked, &fonts, &opts).unwrap();
            let at = format!("{variant}/{key}");
            assert_eq!(drawn.list, gated.list, "{at}");
            assert_eq!(drawn.report, gated.report, "{at}");
            assert_eq!(
                rasterize(&fonts, &drawn.list, 2.0, &limits).unwrap().rgba,
                rasterize(&fonts, &gated.list, 2.0, &limits).unwrap().rgba,
                "{at}"
            );
            assert!(
                drawn.report.warnings.iter().all(
                    |w| w.code.as_str() == "overflow-clipped" && drawn.report.clipped_lines > 0
                ),
                "{at}: {:?}",
                drawn.report.warnings
            );
            assert!((drawn.report.width - frame.w).abs() <= BLOCK_EDGE, "{at}");
            assert!(
                (drawn.report.height - frame.h).abs() <= SURFACE_HEIGHT,
                "{at}"
            );
            let g = &gated.geometry;
            assert!(edges_near(g.header, rect(&cap["header"])), "{at}: header");
            assert!(edges_near(g.body, rect(&cap["body"])), "{at}: body");
            let blocks = cap["blocks"].as_array().unwrap();
            assert_eq!(g.markdown.blocks.len(), blocks.len(), "{at}: blocks");
            for (ours, theirs) in g.markdown.blocks.iter().zip(blocks) {
                assert_eq!(ours.tag, theirs["tag"].as_str().unwrap(), "{at}");
                assert!(edges_near(ours.rect, rect(theirs)), "{at}: {}", ours.tag);
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 216);
}

#[test]
fn a_description_link_resolves_to_the_posted_body_in_one_call() {
    for (n, page) in [
        (3, "issues"),
        (4, "issues"),
        (5, "issues"),
        (10, "pull"),
        (16, "issues"),
        (17, "pull"),
    ] {
        let answer = recorded(&format!("links/issue-{n}.json"));
        let html = serde_json::from_slice::<Value>(&answer).unwrap()["body_html"]
            .as_str()
            .unwrap()
            .to_string();
        let fetch = Recorded::new(vec![(get(issue_url(CANARY, n), Accept::Html), ok(answer))]);
        let resolved = link(&format!("https://github.com/{CANARY}/{page}/{n}"), &fetch)
            .unwrap_or_else(|e| panic!("{e}"));
        let Resolved::Markdown(MarkdownSurface {
            body,
            resolve,
            page: kind,
            ..
        }) = resolved
        else {
            panic!("not markdown")
        };
        let want = if page == "pull" {
            PageKind::Pull
        } else {
            PageKind::Issue
        };
        assert_eq!(kind, Some(want), "{n}");
        assert_eq!(
            body,
            Html {
                html,
                origin: Origin::Posted
            }
        );
        assert_eq!(resolve.map(|r| r.calls), Some(1));
    }
}

fn target(repo: &str, number: u64, item: Item) -> Target {
    let (owner, name) = repo.split_once('/').unwrap();
    Target {
        repo: Repo::new(owner, name).unwrap(),
        number: NonZeroU64::new(number).unwrap(),
        item,
    }
}

fn nz(n: u64) -> NonZeroU64 {
    NonZeroU64::new(n).unwrap()
}

#[test]
fn links_normalize_to_one_target() {
    let comment = target(CANARY, 3, Item::Comment(nz(ISSUE_COMMENT)));
    for url in [
        "https://github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965",
        "  https://github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965\n",
        "HTTPS://GitHub.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965",
        "http://www.github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965",
        "github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965",
        "https://github.com/stickerdaniel/sosie-canary/issues/3/#issuecomment-7323763965",
        "https://github.com/stickerdaniel/sosie-canary/issues/3?notification_referrer_id=x#issuecomment-7323763965",
        "https://github.com/stickerdaniel/sosie%2Dcanary/issues/%33#issuecomment%2D7323763965",
    ] {
        assert_eq!(Target::parse(url), Ok(comment.clone()), "{url}");
    }
    for (url, want) in [
        (
            "https://github.com/stickerdaniel/sosie-canary/pull/10",
            target(CANARY, 10, Item::Description),
        ),
        (
            "https://github.com/stickerdaniel/sosie-canary/issues/3#",
            target(CANARY, 3, Item::Description),
        ),
        (
            "https://github.com/stickerdaniel/sosie-canary/pull/10#issuecomment-7323950088",
            target(CANARY, 10, Item::Comment(nz(PULL_COMMENT))),
        ),
        (
            "https://github.com/stickerdaniel/sosie-canary/pull/14#discussion_r4767159577",
            target(CANARY, 14, Item::ReviewComment(nz(REVIEW_COMMENT))),
        ),
        (
            "https://github.com/stickerdaniel/sosie-canary/pull/14/files#r4767159577",
            target(CANARY, 14, Item::ReviewComment(nz(REVIEW_COMMENT))),
        ),
        (
            "https://github.com/stickerdaniel/sosie-canary/pull/14#pullrequestreview-6151527002",
            target(CANARY, 14, Item::Review(nz(6151527002))),
        ),
    ] {
        assert_eq!(Target::parse(url), Ok(want), "{url}");
    }
    for url in [
        "",
        "https://gitlab.com/stickerdaniel/sosie-canary/issues/3",
        "https://github.com.evil.example/stickerdaniel/sosie-canary/issues/3",
        "https://user@github.com/stickerdaniel/sosie-canary/issues/3",
        "https://github.com:8443/stickerdaniel/sosie-canary/issues/3",
        "ftp://github.com/stickerdaniel/sosie-canary/issues/3",
        "https://github.com/stickerdaniel/sosie-canary",
        "https://github.com/stickerdaniel/sosie-canary/blob/main/README.md",
        "https://github.com/stickerdaniel/sosie-canary/commit/25b3584#commitcomment-1",
        "https://github.com/stickerdaniel/sosie-canary/discussions/1",
        "https://github.com/stickerdaniel/sosie-canary/issues/0",
        "https://github.com/stickerdaniel/sosie-canary/issues/3x",
        "https://github.com/stickerdaniel/sosie-canary/issues/-3",
        "https://github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-",
        "https://github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-0",
        "https://github.com/stickerdaniel/sosie-canary/issues/3#event-123",
        "https://github.com/stickerdaniel/sosie-canary/issues/3#discussion_r1",
        "https://github.com/stickerdaniel/sosie-canary/issues/14#pullrequestreview-6151527002",
        "https://github.com/stickerdaniel/sosie-canary/pull/14#pullrequestreview-",
        "https://github.com/stickerdaniel/sosie-canary/pull/14/files#pullrequestreview-6151527002",
        "https://github.com/stickerdaniel/sosie-canary/pull/14/files",
        "https://github.com/stickerdaniel/sosie-canary/pull/14/commits#r1",
        "https://github.com/stickerdaniel/sosie%2Fcanary/issues/3",
        "https://github.com/stickerdaniel/../issues/3",
        "https://github.com/stickerdaniel/sosie%ZZcanary/issues/3",
        "https://github.com//sosie-canary/issues/3",
    ] {
        let err = Target::parse(url).unwrap_err();
        assert_eq!(err.code(), "url-unsupported", "{url}");
        assert!(err.is_input(), "{url}");
    }
}

#[test]
fn a_percent_encoded_link_resolves_like_the_plain_one() {
    let plain = link(
        &format!("https://github.com/{CANARY}/issues/3#issuecomment-{ISSUE_COMMENT}"),
        &Recorded::new(canary_comment(ISSUE_COMMENT, 3)),
    )
    .unwrap();
    let encoded = link(
        &format!("https://github.com/stickerdaniel/sosie%2dcanary/issues/%33#issuecomment-{ISSUE_COMMENT}"),
        &Recorded::new(canary_comment(ISSUE_COMMENT, 3)),
    )
    .unwrap();
    assert_eq!(encoded, plain);
}

#[test]
fn a_comment_of_another_issue_refuses_with_link_mismatch() {
    let fetch = Recorded::new(canary_comment(ISSUE_COMMENT, 3));
    let err = link(
        &format!("https://github.com/{CANARY}/issues/4#issuecomment-{ISSUE_COMMENT}"),
        &fetch,
    )
    .unwrap_err();
    assert_eq!(err.code(), "link-mismatch", "{err}");
    assert!(err.is_input());
    assert_eq!(fetch.calls(), 1);

    let fetch = Recorded::new(vec![(
        get(issue_url(CANARY, 4), Accept::Html),
        ok(recorded("links/issue-3.json")),
    )]);
    let err = link(&format!("https://github.com/{CANARY}/issues/4"), &fetch).unwrap_err();
    assert_eq!(err.code(), "link-mismatch", "{err}");
}

fn under(repo: &str) -> Vec<(Request, Response)> {
    let mut answers = canary_comment(ISSUE_COMMENT, 3);
    answers[0].0 = get(comment_url(repo, ISSUE_COMMENT), Accept::Html);
    answers[1].0 = get(issue_url(repo, 3), Accept::Html);
    answers
}

fn edited(answer: &mut Response, edit: impl FnOnce(&mut Value)) {
    let mut body: Value = serde_json::from_slice(&answer.body).unwrap();
    edit(&mut body);
    answer.body = serde_json::to_vec(&body).unwrap();
}

#[test]
fn a_renamed_repository_resolves_under_its_canonical_name() {
    let old = "StickerDaniel/sosie-canary-old";
    let fetch = Recorded::new(under(old));
    let c = comment(
        link(
            &format!("https://github.com/{old}/issues/3#issuecomment-{ISSUE_COMMENT}"),
            &fetch,
        )
        .unwrap_or_else(|e| panic!("{e}")),
    );
    let cost = c.resolve.unwrap();
    assert_eq!(cost.context, CANARY);
    assert_eq!(
        cost.warnings
            .iter()
            .map(|w| (w.code.as_str(), w.element.as_str()))
            .collect::<Vec<_>>(),
        [("repository-renamed", CANARY)]
    );

    let other_case = comment(
        link(
            &format!("https://github.com/StickerDaniel/Sosie-Canary/issues/3#issuecomment-{ISSUE_COMMENT}"),
            &Recorded::new(under("StickerDaniel/Sosie-Canary")),
        )
        .unwrap(),
    );
    assert!(other_case.resolve.unwrap().warnings.is_empty());
}

#[test]
fn a_comment_of_another_repository_refuses_unless_the_linked_issue_agrees() {
    let other = "octocat/Hello-World";
    let mut answers = under(other);
    edited(&mut answers[1].1, |issue| {
        issue["url"] = issue_url(other, 3).into();
    });
    let fetch = Recorded::new(answers);
    let err = link(
        &format!("https://github.com/{other}/issues/3#issuecomment-{ISSUE_COMMENT}"),
        &fetch,
    )
    .unwrap_err();
    assert_eq!(err.code(), "link-mismatch", "{err}");
    assert_eq!(fetch.calls(), 2);
}

#[test]
fn an_answer_without_body_html_is_no_posted_body() {
    let mut answers = canary_comment(PULL_COMMENT, 10);
    edited(&mut answers[0].1, |c| {
        c.as_object_mut().unwrap().remove("body_html");
    });
    let err = link(
        &format!("https://github.com/{CANARY}/pull/10#issuecomment-{PULL_COMMENT}"),
        &Recorded::new(answers),
    )
    .unwrap_err();
    assert_eq!(err.code(), "github-answer", "{err}");

    let mut issue = ok(recorded("links/issue-10.json"));
    edited(&mut issue, |i| {
        i.as_object_mut().unwrap().remove("body_html");
    });
    let fetch = Recorded::new(vec![(get(issue_url(CANARY, 10), Accept::Html), issue)]);
    let err = link(&format!("https://github.com/{CANARY}/pull/10"), &fetch).unwrap_err();
    assert_eq!(err.code(), "github-answer", "{err}");

    let mut issue = ok(recorded("links/issue-10.json"));
    edited(&mut issue, |i| i["body_html"] = Value::Null);
    let fetch = Recorded::new(vec![(get(issue_url(CANARY, 10), Accept::Html), issue)]);
    let Resolved::Markdown(m) =
        link(&format!("https://github.com/{CANARY}/pull/10"), &fetch).unwrap()
    else {
        panic!("not markdown")
    };
    assert_eq!(m.body.html, "");
}

#[test]
fn a_deleted_issue_author_leaves_the_comment_without_the_author_badge() {
    let mut answers = canary_comment(ISSUE_COMMENT, 3);
    edited(&mut answers[1].1, |issue| issue["user"] = Value::Null);
    let c = comment(
        link(
            &format!("https://github.com/{CANARY}/issues/3#issuecomment-{ISSUE_COMMENT}"),
            &Recorded::new(answers),
        )
        .unwrap_or_else(|e| panic!("{e}")),
    );
    assert_eq!(c.author.login, "stickerdaniel");
    assert_eq!(c.author.badges, ["Owner"]);
}

#[test]
fn a_comment_posted_through_an_app_resolves_with_the_app_name() {
    let url = format!("https://github.com/{CANARY}/issues/3#issuecomment-{ISSUE_COMMENT}");
    let plain = comment(link(&url, &Recorded::new(canary_comment(ISSUE_COMMENT, 3))).unwrap());
    assert_eq!(plain.app, None);
    let mut answers = canary_comment(ISSUE_COMMENT, 3);
    edited(&mut answers[0].1, |c| {
        c["performed_via_github_app"] =
            serde_json::json!({ "slug": "github-actions", "name": "GitHub Actions" });
    });
    let c = comment(link(&url, &Recorded::new(answers)).unwrap_or_else(|e| panic!("{e}")));
    assert_eq!(c.app.as_deref(), Some("GitHub Actions"));
}

#[test]
fn a_link_requests_nothing_outside_the_github_api_and_avatar_hosts() {
    let mut answers = canary_comment(ISSUE_COMMENT, 3);
    edited(&mut answers[0].1, |c| {
        c["user"]["avatar_url"] =
            "https://avatars.githubusercontent.com.evil.example/u/1?v=4".into();
    });
    let fetch = Recorded::new(answers);
    let err = link(
        &format!("https://github.com/{CANARY}/issues/3#issuecomment-{ISSUE_COMMENT}"),
        &fetch,
    )
    .unwrap_err();
    assert_eq!(err.code(), "fetch-refused", "{err}");
    assert_eq!(fetch.calls(), 2);
}

#[test]
fn a_deleted_author_resolves_as_ghost_without_avatar() {
    let mut answers = canary_comment(ISSUE_COMMENT, 3);
    let mut body: Value = serde_json::from_slice(&answers[0].1.body).unwrap();
    body["user"] = Value::Null;
    body["author_association"] = "NONE".into();
    answers[0].1.body = serde_json::to_vec(&body).unwrap();
    answers.pop();
    let fetch = Recorded::new(answers);
    let c = comment(
        link(
            &format!("https://github.com/{CANARY}/issues/3#issuecomment-{ISSUE_COMMENT}"),
            &fetch,
        )
        .unwrap_or_else(|e| panic!("{e}")),
    );
    assert_eq!(c.author.login, "ghost");
    assert_eq!(c.author.avatar, None);
    assert!(c.author.badges.is_empty());
    assert_eq!(c.page, PageKind::Issue);
    assert_eq!(fetch.calls(), 2);
}

#[test]
fn replies_and_review_links_off_the_pull_page_are_refused() {
    let url = format!("https://github.com/{CANARY}/pull/14#discussion_r{REVIEW_COMMENT}");
    let fetch = reply();
    let err = link(&url, &fetch).unwrap_err();
    assert_eq!(err.code(), "reply-unsupported", "{err}");
    assert!(err.is_input());
    assert_eq!(fetch.calls(), 1);

    let fetch = reply();
    let err = link(
        &format!("https://github.com/{CANARY}/pull/15#discussion_r{REVIEW_COMMENT}"),
        &fetch,
    )
    .unwrap_err();
    assert_eq!(err.code(), "link-mismatch", "{err}");

    let fetch = Recorded::new(Vec::new());
    let err = link(
        &format!("https://github.com/{CANARY}/issues/14#pullrequestreview-6151527002"),
        &fetch,
    )
    .unwrap_err();
    assert_eq!(err.code(), "url-unsupported");
    assert_eq!(fetch.calls(), 0);
}

#[test]
fn a_comment_request_without_the_html_media_type_gets_no_answer() {
    let mut answers = canary_comment(PULL_COMMENT, 10);
    answers[0].0.accept = Accept::Json;
    let err = link(
        &format!("https://github.com/{CANARY}/pull/10#issuecomment-{PULL_COMMENT}"),
        &Recorded::new(answers),
    )
    .unwrap_err();
    assert_eq!(err.code(), "unrecorded");
}

fn limited(status: u16, rate: Rate, message: &str) -> Response {
    let body = if message.is_empty() {
        Vec::new()
    } else {
        serde_json::json!({ "message": message, "documentation_url": "https://docs.github.com/rest/using-the-rest-api/rate-limits-for-the-rest-api" })
            .to_string()
            .into_bytes()
    };
    answer(status, body, rate)
}

fn rate(remaining: Option<u64>, reset: Option<u64>, retry_after: Option<u64>) -> Rate {
    Rate {
        remaining,
        reset,
        retry_after,
    }
}

const PRIMARY: &str = "API rate limit exceeded for 203.0.113.7. (But here's the good news: Authenticated requests get a higher rate limit. Check out the documentation for more details.)";
const SECONDARY: &str = "You have exceeded a secondary rate limit. Please wait a few minutes before you try again. If you reach out to GitHub Support for help, please include the request ID DE52:AE42A:39BD7B:5C2FC0:6B1230F9.";
const PERMISSION: &str = "Resource not accessible by integration";

fn answers() -> Vec<(&'static str, Response, Option<Answer>)> {
    use Answer::*;
    vec![
        (
            "403 with Retry-After",
            limited(403, rate(Some(12), None, Some(30)), SECONDARY),
            Some(RateLimitedSecondary { wait_seconds: 30 }),
        ),
        (
            "429 with Retry-After",
            limited(429, rate(None, None, Some(5)), ""),
            Some(RateLimitedSecondary { wait_seconds: 5 }),
        ),
        (
            "403 with Retry-After and remaining 0",
            limited(403, rate(Some(0), Some(NOW + 900), Some(45)), PRIMARY),
            Some(RateLimitedSecondary { wait_seconds: 45 }),
        ),
        (
            "403 with remaining 0",
            limited(403, rate(Some(0), Some(NOW + 1200), None), PRIMARY),
            Some(RateLimited {
                remaining: 0,
                wait_seconds: 1200,
            }),
        ),
        (
            "429 with remaining 0 and a malformed reset",
            limited(429, rate(Some(0), None, None), PRIMARY),
            Some(RateLimited {
                remaining: 0,
                wait_seconds: 3600,
            }),
        ),
        (
            "403 with remaining 0 and a past reset",
            limited(403, rate(Some(0), Some(NOW - 5), None), PRIMARY),
            Some(RateLimited {
                remaining: 0,
                wait_seconds: 0,
            }),
        ),
        (
            "403 naming the secondary rate limit",
            limited(403, rate(Some(40), Some(NOW + 60), None), SECONDARY),
            Some(RateLimitedSecondary { wait_seconds: 60 }),
        ),
        (
            "403 naming the secondary rate limit with remaining 0",
            limited(403, rate(Some(0), Some(NOW + 1380), None), SECONDARY),
            Some(RateLimitedSecondary { wait_seconds: 1380 }),
        ),
        (
            "429 naming the secondary rate limit with remaining 0 and no reset",
            limited(429, rate(Some(0), None, None), SECONDARY),
            Some(RateLimitedSecondary { wait_seconds: 60 }),
        ),
        (
            "429 without headers",
            limited(429, Rate::default(), "Too many requests"),
            Some(RateLimitedSecondary { wait_seconds: 60 }),
        ),
        (
            "429 with remaining above 0 and no Retry-After",
            limited(
                429,
                rate(Some(17), Some(NOW + 60), None),
                "Too many requests",
            ),
            Some(RateLimitedSecondary { wait_seconds: 60 }),
        ),
        (
            "429 with an empty body",
            limited(429, Rate::default(), ""),
            Some(RateLimitedSecondary { wait_seconds: 60 }),
        ),
        (
            "403 without permission",
            limited(403, rate(Some(58), Some(NOW + 60), None), PERMISSION),
            Some(Forbidden),
        ),
        (
            "404",
            answer(
                404,
                recorded("api/issue-999999.404.json"),
                rate(Some(57), None, None),
            ),
            Some(NotFoundOrPrivate),
        ),
        ("500", limited(500, Rate::default(), "Server Error"), None),
    ]
}

#[test]
fn link_answers_are_classified_in_order() {
    let url = comment_url(CANARY, ISSUE_COMMENT);
    for (case, response, want) in answers() {
        let fetch = Recorded::new(vec![(get(url.clone(), Accept::Html), response)]);
        let err = link(
            &format!("https://github.com/{CANARY}/issues/3#issuecomment-{ISSUE_COMMENT}"),
            &fetch,
        )
        .unwrap_err();
        match want {
            Some(answer) => {
                assert_eq!(
                    err,
                    ResolveError::Answered {
                        answer,
                        url: url.clone()
                    },
                    "{case}"
                );
                assert_eq!(err.code(), answer.code(), "{case}");
                assert!(err.to_string().starts_with(answer.code()), "{case}");
            }
            None => assert_eq!(err.code(), "github-status", "{case}"),
        }
        assert!(!err.is_input(), "{case}");
    }
}

#[test]
fn spec_input_keeps_github_status_for_the_same_answers() {
    let url = issue_url(CANARY, 3);
    for (case, response, _) in answers() {
        let status = response.status;
        let fetch = Recorded::new(vec![(get(url.clone(), Accept::Json), response)]);
        let spec = Spec::parse(
            serde_json::json!({ "repo": CANARY, "issue": 3, "body": "Hi", "preview": { "login": "stickerdaniel" } })
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        let err = resolve(&spec, &fetch, &NoCache, &FixedClock).unwrap_err();
        assert_eq!(
            err,
            ResolveError::Status {
                status,
                url: url.clone()
            },
            "{case}"
        );
        assert_eq!(
            err.to_string(),
            format!("github-status: GitHub answered HTTP {status} for {url}"),
            "{case}"
        );
    }
}

#[test]
fn an_exhausted_quota_after_the_first_answer_stops_before_the_issue() {
    let mut answers = canary_comment(ISSUE_COMMENT, 3);
    answers[0].1.rate = rate(Some(0), Some(NOW + 300), None);
    let fetch = Recorded::new(answers);
    let err = link(
        &format!("https://github.com/{CANARY}/issues/3#issuecomment-{ISSUE_COMMENT}"),
        &fetch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ResolveError::Answered {
            answer: Answer::RateLimited {
                remaining: 0,
                wait_seconds: 300
            },
            url: comment_url(CANARY, ISSUE_COMMENT),
        }
    );
    assert_eq!(fetch.calls(), 1);
}

#[test]
fn a_review_with_a_body_and_no_comments_draws_on_an_older_commit() {
    for edited_at in [Value::Null, Value::from("2026-11-12T08:00:00Z")] {
        a_review_body_draws_on_an_older_commit(edited_at);
    }
}

fn a_review_body_draws_on_an_older_commit(edited_at: Value) {
    let (repo, pull, review) = ("renovatebot/osv-offline", 2084, 5857493846u64);
    let file = |name: &str| recorded(&format!("links/osv-offline/{name}"));
    let answer: Value = serde_json::from_slice(&file(&format!("review-{review}.json"))).unwrap();
    let head: Value = serde_json::from_slice(&file(&format!("pull-{pull}.json"))).unwrap();
    assert_ne!(answer["commit_id"], head["head"]["sha"]);
    let markdown = Request {
        method: Method::Post,
        url: format!("{API}/markdown"),
        body: Some(
            serde_json::json!({ "text": answer["body"], "mode": "gfm", "context": repo })
                .to_string()
                .into_bytes(),
        ),
        accept: Accept::Json,
    };
    let html = file(&format!("review-{review}.html"));
    let mut reactions: Value =
        serde_json::from_slice(&file(&format!("review-{review}-reactions.json"))).unwrap();
    reactions["data"]["node"]["lastEditedAt"] = edited_at.clone();
    let edited_answer = serde_json::to_vec(&reactions).unwrap();
    let fetch = Recorded::new(vec![
        (
            get(
                format!("{API}/repos/{repo}/pulls/{pull}/reviews/{review}"),
                Accept::Json,
            ),
            ok(file(&format!("review-{review}.json"))),
        ),
        (
            get(
                format!("{API}/repos/{repo}/pulls/{pull}/comments?per_page=100&page=1"),
                Accept::Json,
            ),
            ok(file(&format!("pull-{pull}-comments.json"))),
        ),
        (
            get(format!("{API}/repos/{repo}/pulls/{pull}"), Accept::Json),
            ok(file(&format!("pull-{pull}.json"))),
        ),
        (
            get(
                format!("{}&size=48", answer["user"]["avatar_url"].as_str().unwrap()),
                Accept::Any,
            ),
            ok(recorded(AVATAR_FILE)),
        ),
        (markdown, ok(html.clone())),
        (
            Request {
                method: Method::Post,
                url: format!("{API}/graphql"),
                body: Some(
                    serde_json::json!({
                        "query": "query($id:ID!){node(id:$id){...on PullRequestReview{lastEditedAt reactionGroups{content reactors{totalCount}}}}}",
                        "variables": { "id": answer["node_id"] },
                    })
                    .to_string()
                    .into_bytes(),
                ),
                accept: Accept::Json,
            },
            ok(edited_answer.clone()),
        ),
    ]);
    let resolved = link(
        &format!("https://github.com/{repo}/pull/{pull}#pullrequestreview-{review}"),
        &fetch,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fetch.calls(), 6);
    let Resolved::Review(surface) = &resolved else {
        panic!("not a review: {}", resolved.kind());
    };
    assert!(surface.threads.is_empty());
    assert_eq!(surface.edited, !edited_at.is_null());
    assert_eq!(surface.author.login, "jamietanna");
    assert_eq!(
        surface.body.as_ref().map(|b| b.html.as_bytes()),
        Some(&html[..])
    );
    let drawn = draw::layout(&resolved, &fonts(), &Options::new(800.0, Theme::Light)).unwrap();
    assert!(
        drawn.report.warnings.is_empty(),
        "{:?}",
        drawn.report.warnings
    );
}

struct Scan<'a> {
    pm: &'a sosie_core::Pixmap,
    ring: &'a Value,
}

impl Scan<'_> {
    fn px(&self, x: usize, y: usize) -> Value {
        let i = (y * self.pm.width as usize + x) * 4;
        let p = &self.pm.rgba[i..i + 3];
        serde_json::json!(p)
    }

    fn ring(&self, x: usize, y: usize) -> bool {
        self.px(x, y) == *self.ring
    }

    fn runs(&self, x: usize, mut y: usize, n: usize) -> Value {
        let mut out: Vec<(Value, u32)> = Vec::new();
        loop {
            let c = self.px(x, y);
            if let Some((_, count)) = out.last_mut().filter(|(last, _)| *last == c) {
                *count += 1;
            } else if out.len() == n {
                break;
            } else {
                out.push((c, 1));
            }
            y += 1;
        }
        serde_json::json!(out)
    }

    fn reactions(&self, thread: bool) -> Value {
        let (w, h) = (self.pm.width as usize, self.pm.height as usize);
        let top = (0..h).find(|&y| self.ring(w / 2, y)).expect("no ring");
        let left = (0..w)
            .find(|&x| self.ring(x, top + 80))
            .expect("no left ring");
        let (dx, above) = if thread { (69, 24) } else { (38, 40) };
        let x = left + 2 * dx;
        let bottom = (top + 4..h)
            .find(|&y| self.ring(x, y))
            .expect("no lower ring");
        let mut out: Vec<(Value, u32)> = Vec::new();
        for y in bottom - above..bottom + 4 {
            let c = self.px(x, y);
            match out.last_mut() {
                Some((last, count)) if *last == c => *count += 1,
                _ => out.push((c, 1)),
            }
        }
        serde_json::json!(out)
    }

    fn edges(&self, thread: bool) -> Value {
        let (w, h) = (self.pm.width as usize, self.pm.height as usize);
        let mid = w / 2;
        let top = (0..h).find(|&y| self.ring(mid, y)).expect("no ring");
        let y = top + 80;
        let left = (0..w).find(|&x| self.ring(x, y)).expect("no left ring");
        let right = (0..w)
            .rev()
            .find(|&x| self.ring(x, y))
            .expect("no right ring");
        let run = |f: &dyn Fn(usize) -> Value| Value::Array((0..6).map(f).collect());
        let mut edges = serde_json::json!({
            "top": run(&|i| self.px(mid, top + i)),
            "left": run(&|i| self.px(left + i, y)),
            "right": run(&|i| self.px(right - i, y)),
        });
        if thread {
            let x = right - 16;
            let bottom = (top + 4..h)
                .find(|&y| self.ring(x, y))
                .expect("no lower ring");
            edges["bottom"] = run(&|i| self.px(x, bottom - 2 + i));
            edges["avatar"] = serde_json::json!({
                "top": self.runs(left + 51, top, 2),
                "bottom": self.runs(left + 51, bottom - 4, 3),
            });
        }
        edges
    }
}

#[test]
fn a_link_outlines_its_target_like_github() {
    let fonts = fonts();
    let limits = Limits::default();
    let github = json("tests/fixtures/github/outline.json");
    let description = Resolved::parse(&read(github["description"]["resolved"].as_str().unwrap()));
    assert!(
        matches!(description, Ok(Resolved::Markdown(_))),
        "a description link resolves to a body without outline"
    );
    for (name, case) in github["cases"].as_object().unwrap() {
        let resolved = Resolved::parse(&read(case["resolved"].as_str().unwrap())).unwrap();
        for (variant, want) in case["variants"].as_object().unwrap() {
            let (theme, width) = variant.split_once('-').unwrap();
            let theme = if theme == "light" {
                Theme::Light
            } else {
                Theme::Dark
            };
            let opts = Options::new(width.parse().unwrap(), theme);
            let drawn = draw::layout(&resolved, &fonts, &opts).unwrap();
            let at = format!("{name} {variant}");
            assert_eq!(
                drawn.report.width,
                want["width"].as_f64().unwrap() as f32,
                "{at}: surface width"
            );
            let pm = rasterize(&fonts, &drawn.list, 2.0, &limits).unwrap();
            let scan = Scan {
                pm: &pm,
                ring: &want["ring"],
            };
            let mut edges = want["edges"].clone();
            if let Some(avatar) = want.get("avatar") {
                edges["avatar"] = avatar.clone();
            }
            let thread = name == "review-comment";
            assert_eq!(scan.edges(thread), edges, "{at}");
            if let Some(want) = want.get("reactions") {
                assert_eq!(&scan.reactions(thread), want, "{at}: reaction row");
            }
        }
    }
}

#[test]
fn a_comment_link_carries_the_edit_marker_github_shows() {
    let cases = [
        ("cli/cli", 15223, 7382373673, true),
        ("rust-lang/rust", 167387, 7588016731, false),
    ];
    for (repo, issue, id, edited) in cases {
        let file = |name: &str| recorded(&format!("links/edited/{name}.json"));
        let fetch = Recorded::new(vec![
            (
                get(comment_url(repo, id), Accept::Html),
                ok(file(&format!("comment-{id}"))),
            ),
            (
                get(issue_url(repo, issue), Accept::Html),
                ok(file(&format!("issue-{}-{issue}", repo.replace('/', "-")))),
            ),
        ]);
        let link = format!("https://github.com/{repo}/pull/{issue}#issuecomment-{id}");
        let c = comment(link_resolved(&link, &fetch));
        assert_eq!(c.edited, edited, "{link}");
        assert_eq!(fetch.calls(), 2, "{link}");
    }
    let canary = Recorded::new(canary_comment(ISSUE_COMMENT, 3));
    let link = format!("https://github.com/{CANARY}/issues/3#issuecomment-{ISSUE_COMMENT}");
    assert!(!comment(link_resolved(&link, &canary)).edited);
}

struct Stalling<'a> {
    fetch: &'a Recorded,
    graphql: bool,
}

impl Fetch for Stalling<'_> {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        if self.graphql && request.url == format!("{API}/graphql") {
            self.fetch.seen.borrow_mut().push(request.clone());
            return Err(FetchError {
                code: "fetch-timeout",
                reason: format!("{} answered nothing within 10 s", request.url),
            });
        }
        self.fetch.fetch(request)
    }
}

#[test]
fn an_edited_issue_comment_names_its_editor_when_graphql_answers() {
    let (repo, issue, id) = ("cli/cli", 12172, 3562556145u64);
    let file = |name: &str| recorded(&format!("links/edited/{name}.json"));
    let posted: Value = serde_json::from_slice(&file(&format!("comment-{id}"))).unwrap();
    let editor = Request {
        method: Method::Post,
        url: format!("{API}/graphql"),
        body: Some(
            serde_json::json!({
                "query": "query($id:ID!){node(id:$id){...on IssueComment{editor{login}}}}",
                "variables": { "id": posted["node_id"] },
            })
            .to_string()
            .into_bytes(),
        ),
        accept: Accept::Json,
    };
    let refused = answer(
        401,
        br#"{"message":"Requires authentication"}"#.to_vec(),
        Rate::default(),
    );
    for (reply, want) in [
        (Some(ok(file(&format!("editor-{id}")))), Some("babakks")),
        (Some(refused), None),
        (None, None),
    ] {
        let stalls = reply.is_none();
        let fetch = Recorded::new(vec![
            (
                get(comment_url(repo, id), Accept::Html),
                ok(file(&format!("comment-{id}"))),
            ),
            (
                get(issue_url(repo, issue), Accept::Html),
                ok(file(&format!("issue-cli-cli-{issue}"))),
            ),
            (
                get(
                    format!("{}&size=48", posted["user"]["avatar_url"].as_str().unwrap()),
                    Accept::Any,
                ),
                ok(recorded(AVATAR_FILE)),
            ),
        ]);
        if let Some(reply) = reply {
            fetch.answers.borrow_mut().push((editor.clone(), reply));
        }
        let link = format!("https://github.com/{repo}/issues/{issue}#issuecomment-{id}");
        let stalling = Stalling {
            fetch: &fetch,
            graphql: stalls,
        };
        let c = comment(
            resolve_url(
                &Target::parse(&link).unwrap(),
                &stalling,
                &NoCache,
                &FixedClock,
            )
            .unwrap_or_else(|e| panic!("{link}: {e}")),
        );
        assert!(c.edited, "{link}");
        assert_eq!(c.editor.as_deref(), want, "{link}");
        assert_eq!(fetch.calls(), 4, "{link}");
    }
}

fn link_resolved(url: &str, fetch: &Recorded) -> Resolved {
    link(url, fetch).unwrap_or_else(|e| panic!("{url}: {e}"))
}
