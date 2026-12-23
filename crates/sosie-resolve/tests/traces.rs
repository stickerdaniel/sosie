use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Map, Value};
use sosie_core::github::Instant;
use sosie_core::{Limits, Pack};
use sosie_resolve::media::{redact, redact_html};
use sosie_resolve::{
    resolve_any, resolve_url, Accept, Answer, AnySpec, Clock, Fetch, FetchError, Method, NoCache,
    Rate, Request, ResolveError, Resolved, Response, Target,
};
use std::cell::RefCell;
use std::path::PathBuf;

mod common;
use common::{canary, recorded};

const CALL_BYTES: usize = 1_118_481;
const _: () = assert!(30 * CALL_BYTES == 33_554_430 && 30 * CALL_BYTES <= 32 << 20);
const REPEAT_SPEC: &str = "crates/sosie-web/tests/traces/repeat.spec.json";
const REVIEW_SPEC: &str = "examples/review/spec.json";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn traces() -> PathBuf {
    repo_root().join("crates/sosie-web/tests/traces")
}

struct Recording<'a> {
    inner: &'a dyn Fetch,
    log: RefCell<Vec<(Request, Response)>>,
}

impl<'a> Recording<'a> {
    fn new(inner: &'a dyn Fetch) -> Self {
        Recording {
            inner,
            log: RefCell::new(Vec::new()),
        }
    }
}

impl Fetch for Recording<'_> {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        let response = self.inner.fetch(request)?;
        self.log
            .borrow_mut()
            .push((request.clone(), response.clone()));
        Ok(response)
    }
}

fn method(m: Method) -> &'static str {
    match m {
        Method::Get => "GET",
        Method::Post => "POST",
    }
}

fn headers(rate: Rate) -> Value {
    let mut map = Map::new();
    for (name, value) in [
        ("Retry-After", rate.retry_after),
        ("X-RateLimit-Remaining", rate.remaining),
        ("X-RateLimit-Reset", rate.reset),
    ] {
        if let Some(v) = value {
            map.insert(name.to_string(), json!(v.to_string()));
        }
    }
    Value::Object(map)
}

fn body(bytes: &[u8]) -> Value {
    match std::str::from_utf8(bytes) {
        Ok(text) => json!({ "text": redact_html(text) }),
        Err(_) => json!({ "base64": STANDARD.encode(bytes) }),
    }
}

fn exchange(request: &Request, response: &Response) -> Value {
    json!({
        "method": method(request.method),
        "url": redact(&request.url),
        "accept": request.accept.media_type(),
        "requestBody": request.body.as_deref().map(|b| String::from_utf8(b.to_vec()).unwrap()),
        "status": response.status,
        "headers": headers(response.rate),
        "body": body(&response.body),
    })
}

fn fields(error: &ResolveError, now_ms: i64) -> String {
    let mut out = format!("{{\"code\":{}", json!(error.code()));
    if let ResolveError::Answered { answer, .. } = error {
        if let Some(wait) = answer.wait_seconds() {
            out += &format!(",\"waitSeconds\":{wait}");
            if let Answer::RateLimited { remaining, .. } = answer {
                out += &format!(",\"remaining\":{remaining}");
            }
            out += &format!(",\"reset\":{}", now_ms / 1000 + wait as i64);
        }
    }
    out + "}"
}

struct Trace {
    input: Value,
    now: i64,
    exchanges: Vec<Value>,
    outcome: Result<String, String>,
}

impl Trace {
    fn of(
        input: Value,
        now: Instant,
        log: &RefCell<Vec<(Request, Response)>>,
        result: Result<Resolved, ResolveError>,
    ) -> Trace {
        let now = now.unix_ms();
        Trace {
            input,
            now,
            exchanges: log.borrow().iter().map(|(q, a)| exchange(q, a)).collect(),
            outcome: result.map(|r| r.to_json()).map_err(|e| fields(&e, now)),
        }
    }

    fn calls(&self) -> usize {
        self.exchanges.len()
    }

    fn output(&self) -> Value {
        serde_json::from_str(self.outcome.as_ref().unwrap()).unwrap()
    }

    fn check(&self, name: &str) {
        self.check_in(&traces(), name)
    }

    fn check_in(&self, dir: &std::path::Path, name: &str) {
        let traces = || dir.to_path_buf();
        let file = json!({ "input": self.input, "now": self.now, "exchanges": self.exchanges });
        let (suffix, other, out) = match &self.outcome {
            Ok(json) => ("resolved", "error", json),
            Err(json) => ("error", "resolved", json),
        };
        let trace = traces().join(format!("{name}.json"));
        let expected = traces().join(format!("{name}.{suffix}.json"));
        if std::env::var_os("SOSIE_WRITE_TRACES").is_some() {
            std::fs::create_dir_all(traces()).unwrap();
            let mut text = serde_json::to_string_pretty(&file).unwrap();
            text.push('\n');
            std::fs::write(&trace, text).unwrap();
            std::fs::write(&expected, out).unwrap();
            let _ = std::fs::remove_file(traces().join(format!("{name}.{other}.json")));
            return;
        }
        let read = |path: &PathBuf| {
            std::fs::read(path).unwrap_or_else(|e| {
                panic!("{}: {e}; SOSIE_WRITE_TRACES=1 writes it", path.display())
            })
        };
        let recorded: Value = serde_json::from_slice(&read(&trace)).unwrap();
        assert!(
            recorded == file,
            "{name}: the exchanges differ from {}",
            trace.display()
        );
        assert_eq!(
            String::from_utf8(read(&expected)).unwrap(),
            *out,
            "{name}: the output differs from {}",
            expected.display()
        );
        assert!(
            !traces().join(format!("{name}.{other}.json")).exists(),
            "{name}: stale {other} file"
        );
    }
}

fn link_trace(link: &str, fetch: &dyn Fetch, clock: &dyn Clock) -> Trace {
    let recording = Recording::new(fetch);
    let result = Target::parse(link).and_then(|t| resolve_url(&t, &recording, &NoCache, clock));
    Trace::of(json!({ "link": link }), clock.now(), &recording.log, result)
}

fn recorded_trace(link: &str, fetch: &recorded::Recorded) -> Trace {
    link_trace(link, fetch, &recorded::FixedClock)
}

fn canary_trace(link: &str, fetch: &canary::Canary) -> Trace {
    link_trace(link, fetch, &canary::FixedClock)
}

fn spec_trace(path: &str, fetch: &dyn Fetch, clock: &dyn Clock) -> Trace {
    let bytes = std::fs::read(repo_root().join(path)).unwrap();
    let recording = Recording::new(fetch);
    let result =
        AnySpec::parse(&bytes).and_then(|spec| resolve_any(&spec, &recording, &NoCache, clock));
    Trace::of(json!({ "spec": path }), clock.now(), &recording.log, result)
}

fn issue_link(n: u64) -> String {
    format!("https://github.com/{}/issues/{n}", recorded::CANARY)
}

#[test]
fn issue_and_pull_comment_description_and_reply_traces_match_their_files() {
    use recorded::*;
    let t = recorded_trace(
        &format!("{}#issuecomment-{ISSUE_COMMENT}", issue_link(3)),
        &Recorded::new(canary_comment(ISSUE_COMMENT, 3)),
    );
    let accepts: Vec<&str> = t
        .exchanges
        .iter()
        .map(|e| e["accept"].as_str().unwrap())
        .collect();
    assert_eq!(
        accepts,
        [
            "application/vnd.github.html+json",
            "application/vnd.github.html+json",
            "*/*"
        ]
    );
    t.check("issue-comment");

    let t = recorded_trace(
        &format!("https://github.com/{CANARY}/pull/10#issuecomment-{PULL_COMMENT}"),
        &Recorded::new(canary_comment(PULL_COMMENT, 10)),
    );
    assert_eq!(t.calls(), 2);
    let comment: Value =
        serde_json::from_str(t.exchanges[0]["body"]["text"].as_str().unwrap()).unwrap();
    let m34 = json("tests/fixtures/github/markdown/m34-rust.json");
    assert_eq!(comment["body_html"], m34["bodyHtml"]);
    assert_eq!(t.output()["page"], "pull");
    t.check("pull-comment");

    let t = recorded_trace(
        &issue_link(3),
        &Recorded::new(vec![(
            get(issue_url(CANARY, 3), Accept::Html),
            ok(recorded("links/issue-3.json")),
        )]),
    );
    assert_eq!(t.calls(), 1);
    t.check("description");

    let t = recorded_trace(
        &format!("https://github.com/{CANARY}/pull/14#discussion_r{REVIEW_COMMENT}"),
        &reply(),
    );
    assert_eq!(t.calls(), 1);
    assert_eq!(
        t.outcome,
        Err("{\"code\":\"reply-unsupported\"}".to_string())
    );
    t.check("reply");
}

const EMOJI_COMMENT: u64 = 7323788103;

fn check_text(name: &str, text: &str) {
    let path = traces().join(format!("{name}.text.txt"));
    if std::env::var_os("SOSIE_WRITE_TRACES").is_some() {
        std::fs::write(&path, text).unwrap();
        return;
    }
    let recorded = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; SOSIE_WRITE_TRACES=1 writes it", path.display()));
    assert_eq!(
        recorded,
        text,
        "{name}: the text differs from {}",
        path.display()
    );
}

#[test]
fn the_emoji_comment_trace_needs_only_the_emoji_pack() {
    use recorded::*;
    let t = recorded_trace(
        &format!("{}#issuecomment-{EMOJI_COMMENT}", issue_link(3)),
        &Recorded::new(canary_comment(EMOJI_COMMENT, 3)),
    );
    t.check("issue-comment-emoji");
    let resolved = Resolved::parse(t.outcome.as_ref().unwrap().as_bytes()).unwrap();
    let text = sosie_resolve::draw::text(&resolved, &Limits::web()).unwrap();
    assert!(text.contains('\u{1f600}'), "{text}");
    assert_eq!(Pack::needed_by(&text), vec![Pack::Emoji]);
    check_text("issue-comment-emoji", &text);
}

fn limited(remaining: u64) -> Rate {
    Rate {
        remaining: Some(remaining),
        reset: None,
        retry_after: None,
    }
}

#[test]
fn review_comment_traces_match_their_files() {
    use canary::*;
    let all = fixtures();
    let across = comment_id(&fixture("r1-across-deleted"));
    let canary = Canary::new(Spans::Always);
    *canary.file_pages.borrow_mut() = Some(padded(7, 1050));
    let t = canary_trace(&link_of(across), &canary);
    assert_eq!(t.calls(), CAP);
    assert!(!t
        .outcome
        .as_ref()
        .unwrap()
        .contains("highlight-unavailable"));
    t.check("review-comment-cap");

    let canary = Canary::new(Spans::Always);
    let id = comment_id(&fixture("s1-file-one"));
    canary.edit_comment(id, |c| {
        c["start_line"] = json!(1);
        c["start_side"] = json!("LEFT");
    });
    let t = canary_trace(&link_of(id), &canary);
    let out = t.output();
    assert_eq!(out["thread"]["rows"], json!([]));
    assert!(out["thread"].get("range").is_none_or(Value::is_null));
    t.check("review-comment-file");

    let discussion = canary_trace(&link_of(across), &Canary::new(Spans::Always));
    let t = canary_trace(
        &format!("https://github.com/{CANARY}/pull/14/files#r{across}"),
        &Canary::new(Spans::Always),
    );
    assert_eq!(t.outcome, discussion.outcome);
    t.check("review-comment-files-link");

    let one_side = all
        .iter()
        .find(|f| resolved(&f.key).resolve.unwrap().calls == 7)
        .unwrap();
    let canary = Canary::new(Spans::Always);
    *canary.file_pages.borrow_mut() = Some(padded(7, 1250));
    let t = canary_trace(&link_of(comment_id(one_side)), &canary);
    assert_eq!(t.calls(), CAP);
    assert!(t.exchanges.iter().any(|e| e["url"]
        .as_str()
        .unwrap()
        .ends_with("/pulls/14/files?per_page=100&page=13")));
    assert!(!t
        .outcome
        .as_ref()
        .unwrap()
        .contains("highlight-unavailable"));
    t.check("review-comment-pages");

    let canary = Canary::new(Spans::LostOnce);
    *canary.file_pages.borrow_mut() = Some(padded(7, 1050));
    let t = canary_trace(&link_of(across), &canary);
    assert_eq!(t.calls(), CAP);
    assert!(t.output()["resolve"]["warnings"]
        .as_array()
        .unwrap()
        .contains(&json!({ "code": "highlight-unavailable", "element": "pre" })));
    t.check("review-comment-no-spans");

    let one_line = comment_id(&fixture("r1-one-line"));
    let canary = Canary::new(Spans::Always);
    *canary.file_pages.borrow_mut() = Some(padded(7, 2000));
    let t = canary_trace(&link_of(one_line), &canary);
    assert_eq!(t.calls(), 18);
    assert_eq!(
        t.outcome,
        Err("{\"code\":\"request-budget-exceeded\"}".to_string())
    );
    t.check("review-comment-reservation");

    let canary = Canary::new(Spans::Always);
    canary.rate.set(limited(3));
    let t = canary_trace(&link_of(one_line), &canary);
    assert_eq!(t.calls(), 1);
    assert!(t
        .outcome
        .as_ref()
        .unwrap_err()
        .starts_with("{\"code\":\"rate-limited\",\"waitSeconds\":3600,\"remaining\":3,"));
    t.check("review-comment-remaining-3");
}

#[test]
fn task_review_traces_match_their_files() {
    use canary::*;
    let clock = CorpusClock(&PULL_18);
    let thread = fixtures_of(&PULL_18)
        .into_iter()
        .find(|f| f.key == "t1-task-thread")
        .unwrap();
    for (name, link) in [
        (
            "review-comment-tasks",
            link_in(&PULL_18, comment_id(&thread)),
        ),
        ("review-tasks", review_link_in(&PULL_18, TASK_REVIEW)),
    ] {
        let t = link_trace(&link, &Canary::of(&PULL_18, Spans::Always), &clock);
        assert!(t.outcome.is_ok(), "{name}: {:?}", t.outcome);
        t.check(name);
    }
}

#[test]
fn review_traces_match_their_files() {
    use canary::*;
    let mut calls = Vec::new();
    for id in CANARY_REVIEWS {
        let t = canary_trace(&review_link(id), &Canary::new(Spans::Always));
        assert!(t.outcome.is_ok(), "{id}: {:?}", t.outcome);
        calls.push(t.calls());
        t.check(&format!("review-{id}"));
    }
    assert_eq!(calls, [20, 19, 26, 24, 18]);

    let t = canary_trace(&review_link(MIXED), &Canary::new(Spans::Always));
    assert!(t.outcome.is_ok(), "{:?}", t.outcome);
    assert!(t.calls() <= REVIEW_CAP);
    t.check("review-mixed");

    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "");
    canary.add_comments(SYNTHETIC, 9_000_000_000, 25);
    let t = canary_trace(&review_link(SYNTHETIC), &canary);
    assert_eq!(t.calls(), REVIEW_CAP);
    assert!(t
        .outcome
        .as_ref()
        .unwrap()
        .contains("highlight-unavailable"));
    t.check("review-25");

    let budget = Err("{\"code\":\"request-budget-exceeded\"}".to_string());
    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "");
    canary.add_comments(SYNTHETIC, 9_000_000_000, 26);
    let t = canary_trace(&review_link(SYNTHETIC), &canary);
    assert_eq!((t.calls(), &t.outcome), (2, &budget));
    t.check("review-26");

    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "");
    let page = canary.add_comments(SYNTHETIC, 9_000_000_000, 100);
    *canary.comment_pages.borrow_mut() = Some(vec![json!(page), json!([])]);
    let t = canary_trace(&review_link(SYNTHETIC), &canary);
    assert_eq!((t.calls(), &t.outcome), (2, &budget));
    t.check("review-page-100");

    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "");
    canary.add_comments(SYNTHETIC, 9_000_000_000, 25);
    *canary.file_pages.borrow_mut() = Some(padded(7, 150));
    let t = canary_trace(&review_link(SYNTHETIC), &canary);
    assert_eq!((t.calls(), &t.outcome), (4, &budget));
    t.check("review-outgrows");

    let canary = Canary::new(Spans::Always);
    canary.rate.set(limited(2));
    let t = canary_trace(&review_link(MIXED), &canary);
    assert_eq!(t.calls(), 1);
    assert!(t
        .outcome
        .as_ref()
        .unwrap_err()
        .starts_with("{\"code\":\"rate-limited\",\"waitSeconds\":3600,\"remaining\":2,"));
    t.check("review-remaining-2");
}

struct Fixed(Instant);

impl Clock for Fixed {
    fn now(&self) -> Instant {
        self.0
    }

    fn millis(&self) -> u64 {
        0
    }
}

struct Strict(RefCell<Vec<(Request, Response)>>);

impl Fetch for Strict {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        let mut queue = self.0.borrow_mut();
        match queue.first() {
            Some((want, _)) if want == request => Ok(queue.remove(0).1),
            _ => Err(FetchError {
                code: "unrecorded",
                reason: format!("{request:?}"),
            }),
        }
    }
}

const REPEAT_CODE: &str = "```rust\nfn main() {}\n```";
const REPEAT_REPO: &str = "stickerdaniel/sosie-canary";

fn markdown_post() -> Request {
    Request {
        method: Method::Post,
        url: format!("{}/markdown", recorded::API),
        body: Some(
            json!({ "text": REPEAT_CODE, "mode": "gfm", "context": REPEAT_REPO })
                .to_string()
                .into_bytes(),
        ),
        accept: Accept::Json,
    }
}

#[test]
fn the_repeat_trace_answers_one_request_twice_and_matches_its_file() {
    let lost = "<pre lang=\"rust\" class=\"notranslate\"><code class=\"notranslate\">fn main() {}\n</code></pre>";
    let spans = "<div class=\"highlight highlight-source-rust\"><pre><span class=\"pl-k\">fn</span> <span class=\"pl-en\">main</span>() {}</pre></div>";
    let strict = Strict(RefCell::new(vec![
        (
            recorded::get(
                format!("{}/repos/{REPEAT_REPO}", recorded::API),
                Accept::Json,
            ),
            recorded::ok(br#"{"full_name":"stickerdaniel/sosie-canary"}"#.to_vec()),
        ),
        (markdown_post(), recorded::ok(lost.as_bytes().to_vec())),
        (markdown_post(), recorded::ok(spans.as_bytes().to_vec())),
    ]));
    let spec = json!({ "repo": REPEAT_REPO, "body": REPEAT_CODE });
    let path = repo_root().join(REPEAT_SPEC);
    let text = format!("{}\n", serde_json::to_string_pretty(&spec).unwrap());
    if std::env::var_os("SOSIE_WRITE_TRACES").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    let t = spec_trace(
        REPEAT_SPEC,
        &strict,
        &Fixed(Instant::parse(recorded::CLOCK).unwrap()),
    );
    assert_eq!(t.calls(), 3);
    assert_eq!(t.exchanges[1]["requestBody"], t.exchanges[2]["requestBody"]);
    assert!(t.outcome.as_ref().unwrap().contains("pl-k"));
    t.check("repeat");
}

#[test]
fn the_calls_trace_holds_thirty_answers_within_the_link_total() {
    let answer = |i: usize| {
        json!({
            "method": "GET",
            "url": format!("{}/sosie-replay/{i}", recorded::API),
            "accept": Accept::Json.media_type(),
            "requestBody": null,
            "status": 200,
            "headers": {},
            "body": { "filler": CALL_BYTES },
        })
    };
    let t = Trace {
        input: json!({ "calls": 30 }),
        now: Instant::parse(recorded::CLOCK).unwrap().unix_ms(),
        exchanges: (1..=30).map(answer).collect(),
        outcome: Ok(format!("{{\"calls\":30,\"bytes\":{}}}", 30 * CALL_BYTES)),
    };
    t.check("calls-30");
}

#[test]
#[ignore = "records review-spec from live GitHub with 12 anonymous calls"]
fn record_the_review_spec_trace_from_live_github() {
    let net = sosie_resolve_net::Net::new(None, Vec::new());
    let t = spec_trace(
        REVIEW_SPEC,
        &net,
        &Fixed(Instant::parse("2026-12-04T00:00:00Z").unwrap()),
    );
    assert!(t.outcome.is_ok(), "{:?}", t.outcome);
    assert_eq!(t.calls(), 12);
    let posts: std::collections::BTreeSet<&str> = t
        .exchanges
        .iter()
        .filter(|e| e["method"] == "POST")
        .map(|e| e["requestBody"].as_str().unwrap())
        .collect();
    assert_eq!(posts.len(), 5);
    t.check("review-spec");
}

fn replay(path: &std::path::Path) -> (Strict, Fixed) {
    replay_file(&serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap())
}

fn replay_file(file: &Value) -> (Strict, Fixed) {
    let queue = file["exchanges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let request = Request {
                method: if e["method"] == "POST" {
                    Method::Post
                } else {
                    Method::Get
                },
                url: e["url"].as_str().unwrap().to_string(),
                body: e["requestBody"].as_str().map(|b| b.as_bytes().to_vec()),
                accept: [Accept::Json, Accept::Html, Accept::Any]
                    .into_iter()
                    .find(|a| a.media_type() == e["accept"])
                    .unwrap(),
            };
            let header = |name: &str| e["headers"][name].as_str().and_then(Rate::header);
            let body = match (&e["body"]["text"], &e["body"]["base64"]) {
                (Value::String(t), _) => t.as_bytes().to_vec(),
                (_, Value::String(b)) => STANDARD.decode(b).unwrap(),
                _ => panic!("body"),
            };
            let response = Response {
                status: e["status"].as_u64().unwrap() as u16,
                body,
                rate: Rate {
                    remaining: header("X-RateLimit-Remaining"),
                    reset: header("X-RateLimit-Reset"),
                    retry_after: header("Retry-After"),
                },
            };
            (request, response)
        })
        .collect();
    let now = Instant::from_unix_ms(file["now"].as_i64().unwrap());
    (Strict(RefCell::new(queue)), Fixed(now))
}

#[test]
fn the_review_spec_trace_replays_to_its_file() {
    let (fetch, clock) = replay(&traces().join("review-spec.json"));
    let t = spec_trace(REVIEW_SPEC, &fetch, &clock);
    assert_eq!(t.calls(), 12);
    t.check("review-spec");
}

const OUTDATED: [(&str, &str, bool); 14] = [
    (
        "a-review",
        "https://github.com/vercel/next.js/pull/103084#pullrequestreview-6257903771",
        true,
    ),
    (
        "b-resolved",
        "https://github.com/renovatebot/osv-offline/pull/2084#pullrequestreview-5857280660",
        true,
    ),
    (
        "b-mixed",
        "https://github.com/cli/cli/pull/15223#pullrequestreview-6176322161",
        true,
    ),
    (
        "b-comment",
        "https://github.com/cli/cli/pull/15223#discussion_r4786947379",
        true,
    ),
    (
        "current-moved",
        "https://github.com/astral-sh/uv/pull/23641#discussion_r4859465367",
        true,
    ),
    (
        "b-resolved-anonymous",
        "https://github.com/renovatebot/osv-offline/pull/2084#pullrequestreview-5857280660",
        false,
    ),
    (
        "head-resolved",
        "https://github.com/astral-sh/uv/pull/23657#pullrequestreview-6266234567",
        true,
    ),
    (
        "head-resolved-comment",
        "https://github.com/astral-sh/uv/pull/23657#discussion_r4861182569",
        true,
    ),
    (
        "head-replies",
        "https://github.com/vercel/next.js/pull/103129#pullrequestreview-6267860873",
        true,
    ),
    (
        "head-replies-anonymous",
        "https://github.com/vercel/next.js/pull/103129#pullrequestreview-6267860873",
        false,
    ),
    (
        "head-moved-down",
        "https://github.com/cli/cli/pull/15223#discussion_r4790118764",
        true,
    ),
    (
        "head-moved-up",
        "https://github.com/astral-sh/uv/pull/20192#discussion_r4806440700",
        true,
    ),
    (
        "head-same-line",
        "https://github.com/cli/cli/pull/15111#discussion_r4637568826",
        true,
    ),
    (
        "head-same-line-added",
        "https://github.com/astral-sh/uv/pull/23643#discussion_r4859490143",
        true,
    ),
];

fn outdated_dir() -> PathBuf {
    repo_root().join("tests/fixtures/github/links/outdated")
}

#[test]
#[ignore = "records the outdated review links from live GitHub; needs GH_TOKEN for the thread states"]
fn record_the_outdated_review_links_from_live_github() {
    let clock = Fixed(Instant::parse("2026-12-10T00:00:00Z").unwrap());
    let only = std::env::var("SOSIE_RECORD").ok();
    for (name, link, token) in OUTDATED {
        if only
            .as_deref()
            .is_some_and(|o| !o.split(',').any(|n| n == name))
        {
            continue;
        }
        let token = token.then(|| std::env::var("GH_TOKEN").ok()).flatten();
        let net = sosie_resolve_net::Net::new(token, Vec::new());
        let t = link_trace(link, &net, &clock);
        assert!(t.outcome.is_ok(), "{name}: {:?}", t.outcome);
        t.check_in(&outdated_dir(), name);
    }
}

#[test]
fn outdated_review_links_replay_to_their_files() {
    for (name, link, _) in OUTDATED {
        let (fetch, clock) = replay(&outdated_dir().join(format!("{name}.json")));
        let t = link_trace(link, &fetch, &clock);
        assert!(t.outcome.is_ok(), "{name}: {:?}", t.outcome);
        t.check_in(&outdated_dir(), name);
    }
}

#[test]
fn head_threads_show_the_state_and_comments_github_shows() {
    let measured: Value = serde_json::from_slice(
        &std::fs::read(repo_root().join("tests/fixtures/github/head-threads.json")).unwrap(),
    )
    .unwrap();
    for case in measured["cases"].as_array().unwrap() {
        let link = case["link"].as_str().unwrap();
        let (name, ..) = OUTDATED
            .iter()
            .find(|(_, l, token)| *l == link && *token)
            .unwrap();
        let (fetch, clock) = replay(&outdated_dir().join(format!("{name}.json")));
        let out = link_trace(link, &fetch, &clock).output();
        let threads = out["threads"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![out["thread"].clone()]);
        let thread = threads.iter().find(|t| t["path"] == case["path"]).unwrap();
        let collapsed = thread["collapsed"] == true;
        let comments = if collapsed {
            0
        } else {
            1 + thread["replies"].as_array().map_or(0, Vec::len)
        };
        let label = case["label"].as_str().map(str::to_lowercase);
        assert_eq!(
            (thread["label"].as_str(), collapsed, comments as u64),
            (
                label.as_deref(),
                case["collapsed"].as_bool().unwrap(),
                case["comments"].as_u64().unwrap()
            ),
            "{name} at {} {}",
            case["width"],
            case["theme"]
        );
    }
}

#[test]
fn head_threads_written_on_an_older_commit_show_the_rows_github_shows() {
    let measured: Value = serde_json::from_slice(
        &std::fs::read(repo_root().join("tests/fixtures/github/head-hunks.json")).unwrap(),
    )
    .unwrap();
    for case in measured["cases"].as_array().unwrap() {
        let link = case["link"].as_str().unwrap();
        let (name, ..) = OUTDATED.iter().find(|(_, l, _)| *l == link).unwrap();
        let (fetch, clock) = replay(&outdated_dir().join(format!("{name}.json")));
        let thread = link_trace(link, &fetch, &clock).output()["thread"].clone();
        let rows: Vec<Value> = thread["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| json!([r["left"], r["right"], r["kind"]]))
            .collect();
        let suggestion: Vec<Value> = thread["suggestions"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|s| s.as_array().unwrap().iter().map(|r| r["number"].clone()))
            .collect();
        assert_eq!(
            (json!(rows), json!(suggestion)),
            (case["rows"].clone(), case["suggestion"].clone()),
            "{name} at {} {}",
            case["width"],
            case["theme"]
        );
    }
}

#[test]
fn a_recorded_exchange_keeps_no_signed_query() {
    let signed =
        "https://private-user-images.githubusercontent.com/1/2-a.png?jwt=eyJ.record.synthetic";
    let answer = json!({ "body_html": format!("<p><img src=\"{signed}\" alt=\"a\"></p>") });
    let recorded = exchange(
        &Request {
            method: Method::Get,
            url: signed.to_string(),
            body: None,
            accept: Accept::Json,
        },
        &Response {
            status: 200,
            body: answer.to_string().into_bytes(),
            rate: Rate::default(),
        },
    );
    let text = serde_json::to_string_pretty(&recorded).unwrap();
    assert!(!text.contains("eyJ"), "{text}");
    let replayed: Value = serde_json::from_str(recorded["body"]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        replayed["body_html"],
        "<p><img src=\"https://private-user-images.githubusercontent.com/1/2-a.png\" alt=\"a\"></p>"
    );
}

#[test]
fn thread_comments_carry_the_edit_marker_graphql_reports() {
    let (_, link, _) = OUTDATED
        .iter()
        .find(|(n, ..)| *n == "head-replies")
        .unwrap();
    let path = outdated_dir().join("head-replies.json");
    let mut file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let unedited = r#"{"databaseId":4862538318,"lastEditedAt":null}"#;
    let edited = r#"{"databaseId":4862538318,"lastEditedAt":"2026-12-09T19:50:00Z"}"#;
    let graphql = file["exchanges"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|e| e["url"] == "https://api.github.com/graphql")
        .unwrap();
    let text = graphql["body"]["text"].as_str().unwrap();
    assert!(text.contains(unedited));
    graphql["body"]["text"] = Value::String(text.replace(unedited, edited));
    let flags = |file: &Value| {
        let (fetch, clock) = replay_file(file);
        let out = link_trace(link, &fetch, &clock).output();
        out["threads"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                let replies = t["replies"].as_array().into_iter().flatten();
                (
                    t["edited"] == true,
                    replies.map(|r| r["edited"] == true).collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(flags(&file), vec![(true, vec![true])]);
    let (_, link, _) = OUTDATED
        .iter()
        .find(|(n, ..)| *n == "head-replies-anonymous")
        .unwrap();
    let (fetch, clock) = replay(&outdated_dir().join("head-replies-anonymous.json"));
    let anonymous = link_trace(link, &fetch, &clock).output();
    assert!(!anonymous.to_string().contains(r#""edited":true"#));
}
