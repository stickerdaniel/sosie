use serde_json::Value;
use sosie_core::github::comment::badges;
use sosie_core::github::{render_comment, Comment, Instant, Options, Origin as CoreOrigin, Page};
use sosie_core::{rasterize, Fonts, Limits, Rect, Theme};
use sosie_resolve::model::{CommentSurface, Html, MarkdownSurface, Origin};
use sosie_resolve::{
    draw, resolve, resolve_url, Accept, Answer, Clock, Fetch, FetchError, Item, Method, NoCache,
    PageKind, Rate, Repo, Request, ResolveError, Resolved, Response, Spec, Target,
};
use std::cell::RefCell;
use std::num::NonZeroU64;
use std::path::PathBuf;

const API: &str = "https://api.github.com";
const CANARY: &str = "stickerdaniel/sosie-canary";
const CLOCK: &str = "2026-12-02T00:00:00Z";
const NOW: u64 = 1_796_169_600;
const AVATAR: &str = "https://avatars.githubusercontent.com/u/63877413?u=2e7697d3e83360e057d55dab2eef43cbd7b0cc15&v=4&size=48";
const AVATAR_FILE: &str =
    "avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png";
const ISSUE_COMMENT: u64 = 7323763965;
const PULL_COMMENT: u64 = 7323950088;
const REVIEW_COMMENT: u64 = 4767159577;
const VARIANTS: [&str; 4] = ["light-390", "light-800", "dark-390", "dark-800"];
const BLOCK_EDGE: f32 = 0.5;
const SURFACE_HEIGHT: f32 = 1.0;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> Vec<u8> {
    let path = root().join(rel);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn json(rel: &str) -> Value {
    serde_json::from_slice(&read(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn recorded(name: &str) -> Vec<u8> {
    read(&format!("tests/fixtures/github/{name}"))
}

fn answer(status: u16, body: Vec<u8>, rate: Rate) -> Response {
    Response { status, body, rate }
}

fn ok(body: Vec<u8>) -> Response {
    answer(200, body, Rate::default())
}

fn get(url: impl Into<String>, accept: Accept) -> Request {
    Request {
        method: Method::Get,
        url: url.into(),
        body: None,
        accept,
    }
}

fn comment_url(repo: &str, id: u64) -> String {
    format!("{API}/repos/{repo}/issues/comments/{id}")
}

fn issue_url(repo: &str, n: u64) -> String {
    format!("{API}/repos/{repo}/issues/{n}")
}

struct Recorded {
    answers: RefCell<Vec<(Request, Response)>>,
    seen: RefCell<Vec<Request>>,
}

impl Recorded {
    fn new(answers: Vec<(Request, Response)>) -> Self {
        Recorded {
            answers: RefCell::new(answers),
            seen: RefCell::new(Vec::new()),
        }
    }

    fn calls(&self) -> usize {
        self.seen.borrow().len()
    }
}

impl Fetch for Recorded {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.seen.borrow_mut().push(request.clone());
        let mut answers = self.answers.borrow_mut();
        let i = answers
            .iter()
            .position(|(r, _)| r == request)
            .ok_or_else(|| FetchError {
                code: "unrecorded",
                reason: format!("{request:?}"),
            })?;
        Ok(answers.remove(i).1)
    }
}

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Instant {
        Instant::parse(CLOCK).unwrap()
    }

    fn millis(&self) -> u64 {
        0
    }
}

fn link(url: &str, fetch: &Recorded) -> Result<Resolved, ResolveError> {
    resolve_url(&Target::parse(url)?, fetch, &NoCache, &FixedClock)
}

fn canary_comment(id: u64, issue: u64) -> Vec<(Request, Response)> {
    let mut answers = vec![
        (
            get(comment_url(CANARY, id), Accept::Html),
            ok(recorded(&format!("links/comment-{id}.json"))),
        ),
        (
            get(issue_url(CANARY, issue), Accept::Html),
            ok(recorded(&format!("links/issue-{issue}.json"))),
        ),
    ];
    if issue != 10 {
        answers.push((get(AVATAR, Accept::Any), ok(recorded(AVATAR_FILE))));
    }
    answers
}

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
            assert_eq!(fetch.calls(), if issue == 10 { 2 } else { 3 }, "{key}");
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
                    page: match cap["kind"].as_str().unwrap() {
                        "issue" => Page::Issue,
                        _ => Page::Pull,
                    },
                    login: "stickerdaniel",
                    avatar: avatar.as_deref(),
                    created_at: Instant::parse(fixture["createdAt"].as_str().unwrap()).unwrap(),
                    now,
                    badges: &labels,
                    body_html: html,
                },
                &opts,
            )
            .unwrap();
            let drawn = draw::layout(&resolved, &fonts, &opts).unwrap();
            let at = format!("{variant}/{key}");
            assert_eq!(drawn.list, gated.list, "{at}");
            assert_eq!(drawn.report, gated.report, "{at}");
            assert_eq!(
                rasterize(&fonts, &drawn.list, 2.0, &limits).unwrap().rgba,
                rasterize(&fonts, &gated.list, 2.0, &limits).unwrap().rgba,
                "{at}"
            );
            assert!(drawn.report.warnings.is_empty(), "{at}");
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
    assert_eq!(checked, 160);
}

#[test]
fn a_description_link_resolves_to_the_posted_body_in_one_call() {
    for (n, page) in [(3, "issues"), (4, "issues"), (5, "issues"), (10, "pull")] {
        let answer = recorded(&format!("links/issue-{n}.json"));
        let html = serde_json::from_slice::<Value>(&answer).unwrap()["body_html"]
            .as_str()
            .unwrap()
            .to_string();
        let fetch = Recorded::new(vec![(get(issue_url(CANARY, n), Accept::Html), ok(answer))]);
        let resolved = link(&format!("https://github.com/{CANARY}/{page}/{n}"), &fetch)
            .unwrap_or_else(|e| panic!("{e}"));
        let Resolved::Markdown(MarkdownSurface { body, resolve }) = resolved else {
            panic!("not markdown")
        };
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

fn reply() -> Recorded {
    let mut body: Value = serde_json::from_slice(&recorded(&format!(
        "links/review-comment-{REVIEW_COMMENT}.json"
    )))
    .unwrap();
    body["in_reply_to_id"] = 4767159000u64.into();
    Recorded::new(vec![(
        get(
            format!("{API}/repos/{CANARY}/pulls/comments/{REVIEW_COMMENT}"),
            Accept::Json,
        ),
        ok(serde_json::to_vec(&body).unwrap()),
    )])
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
