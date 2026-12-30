use sosie_core::github::Instant;
use sosie_resolve::model::{CommentSurface, Html, MarkdownSurface, Note, Origin};
use sosie_resolve::{
    resolve, Accept, Answer, Clock, Fetch, FetchError, Method, NoCache, PageKind, Rate, Request,
    ResolveError, Resolved, Response, Spec,
};
use std::cell::RefCell;
use std::path::PathBuf;

const API: &str = "https://api.github.com";
const CANARY: &str = "stickerdaniel/sosie-canary";
const AVATAR: &str = "https://avatars.githubusercontent.com/u/63877413?v=4&size=48";
const AVATAR_FILE: &str =
    "avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png";
const SUGGESTION: &str = "```suggestion\n    format!(\"Hi, {name}!\")\n```";
const RUST: &str = "```rust\nfn main() {}\n```";

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/github")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn ok(name: &str) -> Response {
    Response {
        status: 200,
        body: fixture(name),
        rate: Rate::default(),
    }
}

fn status(status: u16, name: &str) -> Response {
    Response {
        status,
        body: fixture(name),
        rate: Rate::default(),
    }
}

fn rendered(body: &str) -> Response {
    Response {
        status: 200,
        body: body.as_bytes().to_vec(),
        rate: Rate::default(),
    }
}

const LOST_RUST: &str = r#"<pre lang="rust" class="notranslate"><code class="notranslate">fn f7c2a97adc2() {}
</code></pre>"#;

fn lost_rust() -> Response {
    rendered(LOST_RUST)
}

fn markdown_request(text: &str, context: &str) -> Request {
    Request {
        method: Method::Post,
        url: format!("{API}/markdown"),
        body: Some(
            serde_json::json!({ "text": text, "mode": "gfm", "context": context })
                .to_string()
                .into_bytes(),
        ),
        accept: Accept::Json,
    }
}

fn get(url: impl Into<String>) -> Request {
    let url = url.into();
    Request {
        method: Method::Get,
        accept: if url.starts_with(API) {
            Accept::Json
        } else {
            Accept::Any
        },
        url,
        body: None,
    }
}

struct Recorded {
    answers: RefCell<Vec<(Request, Response)>>,
    batches: RefCell<Vec<Vec<Request>>>,
    opened_after: RefCell<Vec<usize>>,
}

impl Recorded {
    fn new(answers: Vec<(Request, Response)>) -> Self {
        Recorded {
            answers: RefCell::new(answers),
            batches: RefCell::new(Vec::new()),
            opened_after: RefCell::new(Vec::new()),
        }
    }

    fn batches(&self) -> Vec<Vec<(Method, String)>> {
        self.batches
            .borrow()
            .iter()
            .map(|batch| batch.iter().map(|r| (r.method, r.url.clone())).collect())
            .collect()
    }

    fn seen(&self) -> Vec<(Method, String)> {
        self.batches().concat()
    }

    fn answer(&self, request: &Request) -> Result<Response, FetchError> {
        let mut answers = self.answers.borrow_mut();
        let i = answers
            .iter()
            .position(|(r, _)| r == request)
            .unwrap_or_else(|| panic!("no recorded answer for {request:?}"));
        Ok(answers.remove(i).1)
    }
}

impl Fetch for Recorded {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.batches.borrow_mut().push(vec![request.clone()]);
        self.answer(request)
    }

    fn fetch_all(&self, requests: &[Request]) -> Vec<Result<Response, FetchError>> {
        self.batches.borrow_mut().push(requests.to_vec());
        requests.iter().map(|r| self.answer(r)).collect()
    }

    fn open_avatars(&self) {
        self.opened_after
            .borrow_mut()
            .push(self.batches.borrow().len());
    }
}

struct TimesOut<'a> {
    urls: &'a [String],
    rest: Recorded,
}

impl Fetch for TimesOut<'_> {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        if self.urls.contains(&request.url) {
            return Err(timeout(&request.url));
        }
        self.rest.fetch(request)
    }
}

fn timeout(url: &str) -> FetchError {
    FetchError {
        code: "fetch-timeout",
        reason: url.to_string(),
    }
}

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Instant {
        Instant::parse("2026-12-02T00:00:00Z").unwrap()
    }

    fn millis(&self) -> u64 {
        0
    }
}

fn spec(json: serde_json::Value) -> Spec {
    Spec::parse(json.to_string().as_bytes()).unwrap_or_else(|e| panic!("{e}"))
}

fn comment(resolved: Resolved) -> CommentSurface {
    match resolved {
        Resolved::Comment(c) => c,
        other => panic!("not a comment: {other:?}"),
    }
}

fn warnings(resolved: &Resolved) -> Vec<String> {
    resolved
        .cost()
        .map(|c| {
            c.warnings
                .iter()
                .map(|w| w.code.as_str().to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn draft(issue: Option<u64>) -> (Spec, Vec<(Request, Response)>) {
    let mut json = serde_json::json!({ "repo": CANARY, "body": RUST });
    let mut answers = vec![(markdown_request(RUST, CANARY), ok("api/markdown-rust.html"))];
    let Some(n) = issue else {
        answers.push((get(format!("{API}/repos/{CANARY}")), ok("api/repo.json")));
        return (spec(json), answers);
    };
    json["issue"] = n.into();
    json["preview"] = serde_json::json!({ "login": "stickerdaniel" });
    answers.extend([
        (
            get(format!("{API}/repos/{CANARY}/issues/{n}")),
            ok(&format!("api/issue-{n}.json")),
        ),
        (
            get(format!("{API}/users/stickerdaniel")),
            ok("api/user-stickerdaniel.json"),
        ),
        (get(AVATAR), ok(AVATAR_FILE)),
    ]);
    (spec(json), answers)
}

#[test]
fn a_draft_sends_every_request_it_can_name_in_its_first_batch() {
    let repo = (Method::Get, format!("{API}/repos/{CANARY}"));
    let issue = |n| (Method::Get, format!("{API}/repos/{CANARY}/issues/{n}"));
    let user = (Method::Get, format!("{API}/users/stickerdaniel"));
    let avatar = (Method::Get, AVATAR.to_string());
    let markdown = (Method::Post, format!("{API}/markdown"));
    for (number, calls, batches) in [
        (None, 2, vec![vec![repo, markdown.clone()]]),
        (
            Some(10),
            3,
            vec![vec![issue(10), user.clone(), markdown.clone()]],
        ),
        (
            Some(3),
            4,
            vec![vec![issue(3), user, markdown], vec![avatar]],
        ),
    ] {
        let (spec, answers) = draft(number);
        let fetch = Recorded::new(answers);
        let resolved =
            resolve(&spec, &fetch, &NoCache, &FixedClock).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fetch.batches(), batches, "{number:?}");
        assert_eq!(resolved.cost().map(|c| c.calls), Some(calls), "{number:?}");
    }
}

#[test]
fn a_draft_on_a_page_opens_the_avatar_host_before_its_first_batch() {
    for (number, opened_after) in [(None, vec![]), (Some(10), vec![0]), (Some(3), vec![0])] {
        let (spec, answers) = draft(number);
        let fetch = Recorded::new(answers);
        resolve(&spec, &fetch, &NoCache, &FixedClock).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(*fetch.opened_after.borrow(), opened_after, "{number:?}");
    }
}

#[test]
fn of_several_failed_requests_the_earliest_read_names_the_error() {
    let markdown = format!("{API}/markdown");
    let repo = vec![format!("{API}/repos/{CANARY}"), markdown.clone()];
    let issue = vec![
        format!("{API}/repos/{CANARY}/issues/3"),
        format!("{API}/users/stickerdaniel"),
        AVATAR.to_string(),
        markdown,
    ];
    for (number, order) in [(None, repo), (Some(3), issue)] {
        for first in 0..order.len() {
            let (spec, answers) = draft(number);
            let fetch = TimesOut {
                urls: &order[first..],
                rest: Recorded::new(answers),
            };
            let err = resolve(&spec, &fetch, &NoCache, &FixedClock).unwrap_err();
            assert_eq!(err, ResolveError::Fetch(timeout(&order[first])));
        }
    }
}

#[test]
fn an_issue_comment_resolves_with_the_avatar_badges_and_rendered_body() {
    let fetch = Recorded::new(vec![
        (
            get(format!("{API}/repos/{CANARY}/issues/3")),
            ok("api/issue-3.json"),
        ),
        (
            get(format!("{API}/users/stickerdaniel")),
            ok("api/user-stickerdaniel.json"),
        ),
        (get(AVATAR), ok(AVATAR_FILE)),
        (
            markdown_request(SUGGESTION, CANARY),
            ok("api/markdown-suggestion.html"),
        ),
    ]);
    let resolved = resolve(
        &spec(serde_json::json!({
            "repo": CANARY,
            "issue": 3,
            "body": SUGGESTION,
            "preview": {
                "login": "stickerdaniel",
                "author_association": "OWNER",
                "created_at": "2026-12-01T20:00:00Z"
            }
        })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(warnings(&resolved), Vec::<String>::new());
    let c = comment(resolved);
    assert_eq!(c.page, PageKind::Issue);
    assert_eq!(c.author.login, "stickerdaniel");
    assert_eq!(c.author.badges, ["Owner", "Author"]);
    assert_eq!(c.author.avatar_bytes().unwrap(), Some(fixture(AVATAR_FILE)));
    assert_eq!(c.created_at, "2026-12-01T20:00:00Z");
    assert_eq!(c.now, "2026-12-02T00:00:00Z");
    assert_eq!(
        c.body,
        Html {
            html: String::from_utf8(fixture("api/markdown-suggestion.html")).unwrap(),
            origin: Origin::MarkdownEndpoint,
        }
    );
    assert_eq!(
        c.resolve.map(|r| (r.calls, r.context)),
        Some((4, CANARY.to_string()))
    );
}

#[test]
fn the_suggestion_only_body_of_comment_4675469026_needs_no_repeat() {
    let fetch = Recorded::new(vec![
        (
            get(format!("{API}/repos/{CANARY}/issues/10")),
            ok("api/issue-10.json"),
        ),
        (
            get(format!("{API}/users/stickerdaniel")),
            ok("api/user-stickerdaniel.json"),
        ),
        (
            markdown_request(SUGGESTION, CANARY),
            ok("api/markdown-suggestion.html"),
        ),
    ]);
    let resolved = resolve(
        &spec(serde_json::json!({
            "repo": CANARY, "issue": 10, "body": SUGGESTION,
            "preview": { "login": "stickerdaniel", "author_association": "OWNER" }
        })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(warnings(&resolved), Vec::<String>::new());
    let c = comment(resolved);
    assert_eq!(c.page, PageKind::Pull);
    assert_eq!(c.author.avatar, None);
    assert_eq!(
        fetch.seen(),
        [
            (Method::Get, format!("{API}/repos/{CANARY}/issues/10")),
            (Method::Get, format!("{API}/users/stickerdaniel")),
            (Method::Post, format!("{API}/markdown")),
        ]
    );
}

fn markdown_only(answers: Vec<Response>) -> (Resolved, usize) {
    let mut recorded = vec![(get(format!("{API}/repos/{CANARY}")), ok("api/repo.json"))];
    recorded.extend(
        answers
            .into_iter()
            .map(|a| (markdown_request(RUST, CANARY), a)),
    );
    let fetch = Recorded::new(recorded);
    let resolved = resolve(
        &spec(serde_json::json!({ "repo": CANARY, "body": RUST })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let posts = fetch
        .seen()
        .iter()
        .filter(|(m, _)| *m == Method::Post)
        .count();
    (resolved, posts)
}

#[test]
fn a_body_that_lost_its_highlighting_is_rendered_once_more() {
    let (resolved, posts) = markdown_only(vec![lost_rust(), ok("api/markdown-rust.html")]);
    assert_eq!(posts, 2);
    assert_eq!(warnings(&resolved), Vec::<String>::new());
    match resolved {
        Resolved::Markdown(MarkdownSurface { body, .. }) => {
            assert_eq!(body.html.as_bytes(), fixture("api/markdown-rust.html"))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_second_loss_keeps_the_body_and_warns_highlight_unavailable() {
    let (resolved, posts) = markdown_only(vec![lost_rust(), lost_rust()]);
    assert_eq!(posts, 2);
    assert_eq!(
        resolved.cost().map(|c| c.warnings.clone()),
        Some(vec![Note {
            code: sosie_core::github::WarningCode::HighlightUnavailable,
            element: "pre".to_string(),
        }])
    );
}

#[test]
fn a_highlighted_first_answer_is_not_repeated() {
    let (resolved, posts) = markdown_only(vec![ok("api/markdown-rust.html")]);
    assert_eq!(posts, 1);
    assert_eq!(warnings(&resolved), Vec::<String>::new());
}

#[test]
fn a_missing_issue_fails_with_its_404() {
    let fetch = Recorded::new(vec![
        (
            get(format!("{API}/repos/{CANARY}/issues/999999")),
            status(404, "api/issue-999999.404.json"),
        ),
        (
            get(format!("{API}/users/stickerdaniel")),
            ok("api/user-stickerdaniel.json"),
        ),
        (
            markdown_request("Hi", CANARY),
            rendered("<p dir=\"auto\">Hi</p>"),
        ),
    ]);
    let err = resolve(
        &spec(serde_json::json!({ "repo": CANARY, "issue": 999999, "body": "Hi", "preview": { "login": "stickerdaniel" } })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ResolveError::Answered {
            answer: Answer::NotFoundOrPrivate,
            url: format!("{API}/repos/{CANARY}/issues/999999"),
        }
    );
    assert!(!err.is_input());
    assert_eq!(fetch.seen().len(), 3);
}

#[test]
fn a_missing_context_repository_fails_although_the_body_renders() {
    let missing = "stickerdaniel/sosie-canary-missing-zz";
    let fetch = Recorded::new(vec![
        (
            get(format!("{API}/repos/{missing}")),
            status(404, "api/repo-missing.404.json"),
        ),
        (markdown_request("Hello", missing), rendered("<p>Hello</p>")),
    ]);
    let err = resolve(
        &spec(serde_json::json!({ "repo": missing, "body": "Hello" })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_err();
    assert_eq!(err.code(), "not-found-or-private");
    assert_eq!(
        err.to_string(),
        format!("not-found-or-private: GitHub answered HTTP 404 for {API}/repos/{missing}: private, deleted or missing")
    );
    assert_eq!(fetch.seen().len(), 2);
}

#[test]
fn without_token_or_login_the_author_is_unknown() {
    let fetch = Recorded::new(vec![
        (
            get(format!("{API}/repos/{CANARY}/issues/3")),
            ok("api/issue-3.json"),
        ),
        (get(format!("{API}/user")), status(401, "api/user.401.json")),
        (
            markdown_request("Hi", CANARY),
            rendered("<p dir=\"auto\">Hi</p>"),
        ),
    ]);
    let err = resolve(
        &spec(serde_json::json!({ "repo": CANARY, "issue": 3, "body": "Hi" })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_err();
    assert_eq!(err, ResolveError::LoginRequired);
    assert!(err.is_input());
}

#[test]
fn a_spec_is_checked_before_any_request() {
    for (json, code) in [
        (r#"{"repo":"no-slash","body":"x"}"#, "invalid-input"),
        (r#"{"repo":"a/b","body":"x","issue":0}"#, "invalid-input"),
        (r#"{"repo":"a/b","body":"x","extra":1}"#, "unknown-field"),
        (
            r#"{"repo":"a/b","body":"x","preview":{"now":"yesterday"}}"#,
            "invalid-input",
        ),
        (
            r#"{"repo":"a/b","body":"x","preview":{"login":"../x"}}"#,
            "invalid-input",
        ),
        (r#"{"repo":"a/b""#, "json-syntax"),
    ] {
        let err = Spec::parse(json.as_bytes()).unwrap_err();
        assert_eq!(err.code(), code, "{json}: {err}");
    }
}

fn pull_comment(login: &str, user: &str, body: &str, markdown: Response) -> Resolved {
    let segment = login.replace('[', "%5B").replace(']', "%5D");
    let fetch = Recorded::new(vec![
        (
            get(format!("{API}/repos/{CANARY}/issues/10")),
            ok("api/issue-10.json"),
        ),
        (get(format!("{API}/users/{segment}")), ok(user)),
        (markdown_request(body, CANARY), markdown),
    ]);
    resolve(
        &spec(serde_json::json!({
            "repo": CANARY, "issue": 10, "body": body,
            "preview": { "login": login }
        })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn without_author_association_only_the_author_badge_is_drawn() {
    let resolved = pull_comment(
        "stickerdaniel",
        "api/user-stickerdaniel.json",
        SUGGESTION,
        ok("api/markdown-suggestion.html"),
    );
    assert_eq!(warnings(&resolved), ["author-association-unknown"]);
    assert_eq!(comment(resolved).author.badges, ["Author"]);
}

#[test]
fn a_bot_login_resolves_with_the_bot_badge() {
    let resolved = pull_comment(
        "dependabot[bot]",
        "api/user-dependabot-bot.json",
        SUGGESTION,
        ok("api/markdown-suggestion.html"),
    );
    let c = comment(resolved);
    assert_eq!(c.author.login, "dependabot[bot]");
    assert_eq!(c.author.badges, ["Bot"]);
}

fn markdown_body(body: &str, answers: Vec<Response>) -> (Resolved, usize) {
    let mut recorded = vec![(get(format!("{API}/repos/{CANARY}")), ok("api/repo.json"))];
    recorded.extend(
        answers
            .into_iter()
            .map(|a| (markdown_request(body, CANARY), a)),
    );
    let fetch = Recorded::new(recorded);
    let resolved = resolve(
        &spec(serde_json::json!({ "repo": CANARY, "body": body })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let posts = fetch
        .seen()
        .iter()
        .filter(|(m, _)| *m == Method::Post)
        .count();
    (resolved, posts)
}

#[test]
fn code_without_colours_keeps_the_first_answer() {
    let shell = r#"<div class="highlight highlight-source-shell" dir="auto"><pre class="notranslate">npm install foo</pre></div>"#;
    let (resolved, posts) = markdown_body("```sh\nnpm install foo\n```", vec![rendered(shell)]);
    assert_eq!(posts, 1);
    assert_eq!(warnings(&resolved), Vec::<String>::new());
}

#[test]
fn a_language_github_never_colours_keeps_the_first_answer() {
    for lang in [
        "log",
        "math",
        "mermaid",
        "none",
        "output",
        "plain",
        "plaintext",
        "release-note",
        "release-notes",
        "suggestion",
        "terminal",
        "text",
        "TEXT",
    ] {
        let html = format!(
            r#"<pre lang="{lang}" class="notranslate"><code class="notranslate">hi
</code></pre>"#
        );
        let (resolved, posts) =
            markdown_body(&format!("```{lang}\nhi\n```"), vec![rendered(&html)]);
        assert_eq!(posts, 1, "{lang}");
        assert_eq!(warnings(&resolved), Vec::<String>::new(), "{lang}");
    }
}

#[test]
fn prose_that_shows_a_pre_tag_is_no_lost_highlighting() {
    let html =
        r#"<p dir="auto">He wrote <code class="notranslate">&lt;pre lang="rust"&gt;</code></p>"#;
    let (resolved, posts) = markdown_body("He wrote `<pre lang=\"rust\">`", vec![rendered(html)]);
    assert_eq!(posts, 1);
    assert_eq!(warnings(&resolved), Vec::<String>::new());
}

#[test]
fn one_lost_block_beside_a_coloured_one_is_rendered_once_more() {
    let coloured = String::from_utf8(fixture("api/markdown-rust.html")).unwrap();
    let (resolved, posts) = markdown_body(
        "two blocks",
        vec![
            rendered(&format!("{coloured}\n{LOST_RUST}")),
            rendered(&format!("{coloured}\n{coloured}")),
        ],
    );
    assert_eq!(posts, 2);
    assert_eq!(warnings(&resolved), Vec::<String>::new());
}

#[test]
fn an_answer_above_the_render_limits_fails_before_any_output() {
    let html = format!("<p>{}</p>", "x".repeat(1 << 20));
    let fetch = Recorded::new(vec![
        (get(format!("{API}/repos/{CANARY}")), ok("api/repo.json")),
        (
            markdown_request("x", CANARY),
            Response {
                status: 200,
                body: html.into_bytes(),
                rate: Rate::default(),
            },
        ),
    ]);
    let err = resolve(
        &spec(serde_json::json!({ "repo": CANARY, "body": "x" })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_err();
    assert_eq!(err.code(), "html-too-large");
    assert!(err.is_input());

    let fetch = Recorded::new(vec![
        (
            get(format!("{API}/repos/{CANARY}/issues/3")),
            ok("api/issue-3.json"),
        ),
        (
            get(format!("{API}/users/stickerdaniel")),
            ok("api/user-stickerdaniel.json"),
        ),
        (
            get(AVATAR),
            Response {
                status: 200,
                body: vec![0; (5 << 20) + 1],
                rate: Rate::default(),
            },
        ),
        (
            markdown_request("x", CANARY),
            rendered("<p dir=\"auto\">x</p>"),
        ),
    ]);
    let err = resolve(
        &spec(serde_json::json!({
            "repo": CANARY, "issue": 3, "body": "x",
            "preview": { "login": "stickerdaniel" }
        })),
        &fetch,
        &NoCache,
        &FixedClock,
    )
    .unwrap_err();
    assert_eq!(err.code(), "image-too-large");
}
