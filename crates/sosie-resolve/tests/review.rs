use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use sosie_core::github::code::{posted_suggestions, text_of, RowKind as CoreKind};
use sosie_core::github::Instant;
use sosie_resolve::model::{ReviewCommentSurface, RowKind, Side, Thread};
use sosie_resolve::{
    resolve_any, AnySpec, Clock, Fetch, FetchError, Method, NoCache, Rate, Request, ResolveError,
    Resolved, Response,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

const API: &str = "https://api.github.com";
const CANARY: &str = "stickerdaniel/sosie-canary";
const AVATAR: &str = "https://avatars.githubusercontent.com/u/63877413?v=4&size=48";
const COPILOT_AVATAR: &str = "https://avatars.githubusercontent.com/in/946600?v=4&size=48";
const AVATAR_FILE: &str =
    "avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png";
const DEPTH: usize = 128;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/github")
}

fn read(name: &str) -> Vec<u8> {
    let path = root().join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn json_file(name: &str) -> Value {
    serde_json::from_slice(&read(name)).unwrap()
}

struct Fixture {
    key: String,
    spec: Value,
    comment: Value,
    markdown: String,
    review: Option<(String, u64)>,
    reason: Option<String>,
}

fn fixtures() -> Vec<Fixture> {
    let mut out: Vec<Fixture> = std::fs::read_dir(root().join("review"))
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            let v = name
                .strip_suffix(".json")
                .filter(|n| *n != "pull")
                .map(|_| json_file(&format!("review/{name}")))?;
            let comment = v.get("comment").filter(|c| c.is_object())?.clone();
            Some(Fixture {
                key: v["key"].as_str()?.to_string(),
                spec: v["spec"].clone(),
                markdown: v["markdownHtml"].as_str()?.to_string(),
                review: v["review"]["key"]
                    .as_str()
                    .zip(v["review"]["id"].as_u64())
                    .map(|(k, id)| (k.to_string(), id)),
                reason: v["reason"].as_str().map(str::to_string),
                comment,
            })
        })
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Spans {
    Always,
    LostOnce,
    Lost,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn keyword(line: &str) -> String {
    let start = line.find(|c: char| c.is_ascii_alphabetic());
    let Some(start) = start else {
        return escape(line);
    };
    let end = line[start..]
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map_or(line.len(), |e| start + e);
    format!(
        "{}<span class=\"pl-k\">{}</span>{}",
        escape(&line[..start]),
        escape(&line[start..end]),
        escape(&line[end..])
    )
}

fn recorded_highlight() -> HashMap<String, String> {
    let blocks: Vec<Value> = serde_json::from_slice(&read("review/api/highlight.json")).unwrap();
    blocks
        .into_iter()
        .map(|b| {
            let field = |k: &str| b[k].as_str().unwrap().to_string();
            (field("markdown"), field("html"))
        })
        .collect()
}

fn record_block(markdown: &str) {
    use std::io::Write;
    let Some(path) = std::env::var_os("SOSIE_RECORD_HIGHLIGHT") else {
        return;
    };
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    file.write_all(format!("{}\n", json!({ "markdown": markdown })).as_bytes())
        .unwrap();
}

fn highlight(
    text: &str,
    spans: bool,
    recorded: &HashMap<String, String>,
    misses: &Cell<usize>,
) -> String {
    let mut blocks = Vec::new();
    let mut lines = text.split('\n');
    while let Some(line) = lines.next() {
        let ticks = line.len() - line.trim_start_matches('`').len();
        if ticks < 3 {
            continue;
        }
        let info = &line[ticks..];
        let close = "`".repeat(ticks);
        let raw: Vec<&str> = lines.by_ref().take_while(|l| *l != close).collect();
        let markdown = format!("{close}{info}\n{}\n{close}", raw.join("\n"));
        if spans && !markdown.contains("fn sentinel()") {
            if let Some(html) = recorded.get(&markdown) {
                blocks.push(html.clone());
                continue;
            }
            misses.set(misses.get() + 1);
            record_block(&markdown);
        }
        let body: Vec<String> = raw
            .iter()
            .map(|l| if spans { keyword(l) } else { escape(l) })
            .collect();
        blocks.push(format!(
            "<div class=\"highlight highlight-source-{info}\" dir=\"auto\"><pre class=\"notranslate\">{}</pre></div>",
            body.join("\n")
        ));
    }
    blocks.join("\n")
}

struct Canary {
    head: String,
    base: String,
    spans: Spans,
    recorded: HashMap<String, String>,
    misses: Cell<usize>,
    answers: Cell<usize>,
    bodies: HashMap<String, String>,
    contents: RefCell<HashMap<(String, String), String>>,
    seen: RefCell<Vec<(Method, String)>>,
}

impl Canary {
    fn new(spans: Spans) -> Canary {
        let pull = json_file("review/pull.json");
        let bodies = fixtures()
            .into_iter()
            .map(|f| (f.spec["body"].as_str().unwrap().to_string(), f.markdown))
            .collect();
        Canary {
            head: pull["head"].as_str().unwrap().to_string(),
            base: pull["mergeBase"].as_str().unwrap().to_string(),
            spans,
            recorded: recorded_highlight(),
            misses: Cell::new(0),
            answers: Cell::new(0),
            bodies,
            contents: RefCell::new(HashMap::new()),
            seen: RefCell::new(Vec::new()),
        }
    }

    fn replace_content(&self, path: &str, sha: &str, text: String) {
        self.contents
            .borrow_mut()
            .insert((path.to_string(), sha.to_string()), text);
    }

    fn content(&self, path: &str, sha: &str) -> Vec<u8> {
        if let Some(text) = self
            .contents
            .borrow()
            .get(&(path.to_string(), sha.to_string()))
        {
            return json!({ "encoding": "base64", "content": STANDARD.encode(text) })
                .to_string()
                .into_bytes();
        }
        let side = if sha == self.head { "head" } else { "base" };
        assert!(sha == self.head || sha == self.base, "unknown ref {sha}");
        read(&format!(
            "review/api/content-{side}-{}.json",
            path.replace('/', "_")
        ))
    }
}

impl Fetch for Canary {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.seen
            .borrow_mut()
            .push((request.method, request.url.clone()));
        let ok = |body: Vec<u8>| {
            Ok(Response {
                status: 200,
                body,
                rate: Rate::default(),
            })
        };
        let repo = format!("{API}/repos/{CANARY}");
        let url = request.url.as_str();
        if request.method == Method::Post {
            let sent: Value = serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
            let text = sent["text"].as_str().unwrap();
            if text.contains("fn sentinel()") {
                let n = self.answers.get();
                self.answers.set(n + 1);
                let spans = match self.spans {
                    Spans::Always => true,
                    Spans::LostOnce => n % 2 == 1,
                    Spans::Lost => false,
                };
                return ok(highlight(text, spans, &self.recorded, &self.misses).into_bytes());
            }
            let html = self
                .bodies
                .get(text)
                .cloned()
                .unwrap_or_else(|| format!("<p>{}</p>", escape(text)));
            return ok(html.into_bytes());
        }
        if url == format!("{repo}/pulls/14") {
            return ok(read("review/api/pull-14.json"));
        }
        if url == format!("{repo}/pulls/14/files?per_page=100&page=1") {
            return ok(read("review/api/pull-14-files.json"));
        }
        if url == format!("{repo}/compare/{}...{}", self.base, self.head) {
            return ok(read("review/api/compare.json"));
        }
        if url == format!("{API}/users/stickerdaniel") {
            return ok(read("api/user-stickerdaniel.json"));
        }
        if url == format!("{API}/users/copilot-pull-request-reviewer%5Bbot%5D") {
            return ok(read("api/user-copilot.json"));
        }
        if url == AVATAR || url == COPILOT_AVATAR {
            return ok(read(AVATAR_FILE));
        }
        if let Some(rest) = url.strip_prefix(&format!("{repo}/contents/")) {
            let (path, sha) = rest.split_once("?ref=").unwrap();
            return ok(self.content(path, sha));
        }
        panic!("no recorded answer for {url}")
    }
}

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Instant {
        Instant::parse("2026-12-02T12:00:00Z").unwrap()
    }

    fn millis(&self) -> u64 {
        0
    }
}

fn single_spec(f: &Fixture, commit: &str) -> Value {
    let c = &f.comment;
    let mut spec = json!({
        "repo": CANARY,
        "pr": 14,
        "commit_id": commit,
        "path": c["path"],
        "body": f.spec["body"],
        "preview": {
            "login": "stickerdaniel",
            "author_association": "OWNER",
            "created_at": c["created_at"],
            "now": "2026-12-02T12:00:00Z"
        }
    });
    if c["subject_type"] == "file" {
        spec["subject_type"] = json!("file");
    } else {
        for k in ["line", "side", "start_line", "start_side"] {
            if !c[k].is_null() {
                spec[k] = c[k].clone();
            }
        }
    }
    spec
}

fn resolve_single(canary: &Canary, spec: &Value) -> Result<ReviewCommentSurface, ResolveError> {
    let spec = AnySpec::parse(spec.to_string().as_bytes())?;
    match resolve_any(&spec, canary, &NoCache, &FixedClock)? {
        Resolved::ReviewComment(c) => Ok(c),
        other => panic!("not a review comment: {}", other.kind()),
    }
}

fn warnings(c: &ReviewCommentSurface) -> Vec<(String, String)> {
    c.resolve
        .as_ref()
        .map(|r| {
            r.warnings
                .iter()
                .map(|w| (w.code.clone(), w.element.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn text(html: &str) -> String {
    text_of(html, DEPTH).unwrap()
}

fn fixture(key: &str) -> Fixture {
    fixtures().into_iter().find(|f| f.key == key).unwrap()
}

fn rows_hold_spans(t: &Thread) -> bool {
    t.rows.iter().any(|r| r.html.contains("pl-"))
}

fn right_rows_hold_spans(t: &Thread) -> bool {
    t.rows
        .iter()
        .filter(|r| r.right.is_some())
        .any(|r| r.html.contains("pl-"))
}

#[test]
fn every_thread_draws_the_rows_of_its_diff_hunk() {
    let canary = Canary::new(Spans::Always);
    let all = fixtures();
    assert!(all.len() >= 40, "{} fixtures", all.len());
    for f in &all {
        let c = resolve_single(&canary, &single_spec(f, &canary.head))
            .unwrap_or_else(|e| panic!("{}: {e}", f.key));
        let rows = &c.thread.rows;
        if f.comment["subject_type"] == "file" {
            assert!(rows.is_empty(), "{}", f.key);
            continue;
        }
        let hunk = f.comment["diff_hunk"].as_str().unwrap();
        let mut lines: Vec<&str> = hunk.split('\n').collect();
        let header = lines.remove(0);
        lines.retain(|l| !l.starts_with('\\'));
        let body: Vec<String> = lines
            .iter()
            .map(|l| l.get(1..).unwrap_or("").trim_end_matches('\r').to_string())
            .collect();
        let drawn: Vec<String> = rows
            .iter()
            .filter(|r| r.kind != RowKind::Hunk)
            .map(|r| text(&r.html))
            .collect();
        assert_eq!(drawn[..], body[body.len() - drawn.len()..], "{}", f.key);
        let ranged = !f.comment["start_line"].is_null();
        assert_eq!(c.thread.range.is_some(), ranged, "{}", f.key);
        if !ranged {
            assert_eq!(drawn.len(), body.len().min(4), "{}", f.key);
            let has_header = rows.first().map(|r| r.kind) == Some(RowKind::Hunk);
            assert_eq!(has_header, body.len() < 4, "{}", f.key);
            if has_header {
                assert_eq!(text(&rows[0].html), header, "{}", f.key);
            }
        }
        let last = rows.last().unwrap();
        let line = f.comment["line"].as_u64().unwrap() as u32;
        let number = match f.comment["side"].as_str() {
            Some("LEFT") => last.left,
            _ => last.right,
        };
        assert_eq!(number, Some(line), "{}", f.key);
    }
}

#[test]
fn endpoint_suggestion_rows_equal_the_posted_rows() {
    let canary = Canary::new(Spans::Always);
    let mut compared = 0;
    for f in fixtures() {
        let posted = posted_suggestions(f.comment["body_html"].as_str().unwrap(), DEPTH).unwrap();
        let c = resolve_single(&canary, &single_spec(&f, &canary.head)).unwrap();
        let ours = &c.thread.suggestions;
        assert_eq!(ours.len(), posted.len(), "{}", f.key);
        for (a, b) in ours.iter().zip(&posted) {
            let a: Vec<(bool, Option<u32>, String)> = a
                .iter()
                .map(|r| (r.kind == RowKind::Deletion, r.number, text(&r.html)))
                .collect();
            let b: Vec<(bool, Option<u32>, String)> = b
                .rows
                .iter()
                .map(|r| (r.kind == CoreKind::Deletion, r.number, text(&r.html)))
                .collect();
            assert_eq!(a, b, "{}", f.key);
            compared += 1;
        }
    }
    assert!(compared >= 40, "{compared} suggestion boxes");
}

#[test]
fn a_sentinel_without_spans_is_asked_again_once() {
    let f = fixture("r1-one-line");
    let again = Canary::new(Spans::LostOnce);
    let c = resolve_single(&again, &single_spec(&f, &again.head)).unwrap();
    assert!(rows_hold_spans(&c.thread));
    assert!(!warnings(&c).iter().any(|w| w.0 == "highlight-unavailable"));
    assert_eq!(again.answers.get(), 2);

    let lost = Canary::new(Spans::Lost);
    let c = resolve_single(&lost, &single_spec(&f, &lost.head)).unwrap();
    assert!(!rows_hold_spans(&c.thread));
    assert!(warnings(&c).iter().any(|w| w.0 == "highlight-unavailable"));
    assert_eq!(lost.answers.get(), 2);
}

fn head_text(path: &str) -> String {
    let original = json_file(&format!(
        "review/api/content-head-{}.json",
        path.replace('/', "_")
    ));
    let packed: String = original["content"]
        .as_str()
        .unwrap()
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    String::from_utf8(STANDARD.decode(packed).unwrap()).unwrap()
}

#[test]
fn a_crlf_file_side_resolves_like_its_lf_copy() {
    let f = fixture("r1-multi-line");
    let path = f.comment["path"].as_str().unwrap().to_string();
    let lf = Canary::new(Spans::Always);
    let want = resolve_single(&lf, &single_spec(&f, &lf.head)).unwrap();
    let crlf = Canary::new(Spans::Always);
    let head = crlf.head.clone();
    crlf.replace_content(&path, &head, head_text(&path).replace('\n', "\r\n"));
    let got = resolve_single(&crlf, &single_spec(&f, &head)).unwrap();
    assert_eq!(crlf.misses.get(), 0);
    assert_eq!(
        Resolved::ReviewComment(got).to_json(),
        Resolved::ReviewComment(want).to_json()
    );
}

#[test]
fn a_file_side_that_fails_the_guard_or_the_limit_stays_plain() {
    let f = fixture("r1-one-line");
    let path = f.comment["path"].as_str().unwrap().to_string();
    let canary = Canary::new(Spans::Always);
    let c = resolve_single(&canary, &single_spec(&f, &canary.head)).unwrap();
    assert!(right_rows_hold_spans(&c.thread));

    let moved = Canary::new(Spans::Always);
    let head = moved.head.clone();
    let text = head_text(&path);
    moved.replace_content(&path, &head, format!("// shifted\n{text}"));
    let c = resolve_single(&moved, &single_spec(&f, &head)).unwrap();
    assert!(!right_rows_hold_spans(&c.thread));
    assert!(warnings(&c).contains(&("highlight-unavailable".to_string(), format!("{path} RIGHT"))));

    let big = Canary::new(Spans::Always);
    big.replace_content(&path, &head, format!("{text}{}", "// pad\n".repeat(40_000)));
    let c = resolve_single(&big, &single_spec(&f, &head)).unwrap();
    assert!(!right_rows_hold_spans(&c.thread));
    assert!(warnings(&c).contains(&("highlight-unavailable".to_string(), format!("{path} RIGHT"))));
}

#[test]
fn a_moved_head_is_refused() {
    let f = fixture("r1-one-line");
    let canary = Canary::new(Spans::Always);
    let err = resolve_single(&canary, &single_spec(&f, &"a".repeat(40))).unwrap_err();
    assert_eq!(err.code(), "stale-commit");
    assert!(err.to_string().contains(&canary.head), "{err}");
}

#[test]
fn a_review_resolves_every_comment_into_a_thread() {
    let canary = Canary::new(Spans::Always);
    let picked = ["r1-one-line", "r1-multi-line", "r1-across-deleted"].map(fixture);
    let comments: Vec<Value> = picked
        .iter()
        .map(|f| {
            let mut c = single_spec(f, &canary.head);
            let obj = c.as_object_mut().unwrap();
            for k in ["repo", "pr", "commit_id", "preview", "subject_type"] {
                obj.remove(k);
            }
            c
        })
        .collect();
    let spec = json!({
        "repo": CANARY,
        "pr": 14,
        "commit_id": canary.head,
        "event": "COMMENT",
        "body": "Three suggestions.",
        "comments": comments,
        "preview": { "login": "stickerdaniel", "author_association": "OWNER" }
    });
    let spec = AnySpec::parse(spec.to_string().as_bytes()).unwrap();
    let Resolved::Review(r) = resolve_any(&spec, &canary, &NoCache, &FixedClock).unwrap() else {
        panic!("review expected")
    };
    assert_eq!(r.threads.len(), 3);
    assert!(r.reviewer_is_author);
    assert_eq!(r.author.badges, ["Owner", "Author"]);
    assert_eq!(r.body.unwrap().html, "<p>Three suggestions.</p>");
    assert_eq!(
        r.threads[1].range.map(|g| (g.start, g.end)),
        Some((Side::Right, Side::Right))
    );
}

#[test]
fn the_copilot_reviewer_gets_an_unlabelled_header_and_a_warning() {
    let canary = Canary::new(Spans::Always);
    let review = |login: &str| {
        let spec = json!({
            "repo": CANARY,
            "pr": 14,
            "commit_id": canary.head,
            "event": "COMMENT",
            "body": "One review.",
            "comments": [],
            "preview": { "login": login, "author_association": "CONTRIBUTOR" }
        });
        let spec = AnySpec::parse(spec.to_string().as_bytes()).unwrap();
        let Resolved::Review(r) = resolve_any(&spec, &canary, &NoCache, &FixedClock).unwrap()
        else {
            panic!("review expected")
        };
        let special = r.resolve.is_some_and(|c| {
            c.warnings
                .iter()
                .any(|n| n.code == "header-special-unsupported")
        });
        (r.author.badges, special)
    };
    assert_eq!(
        review("copilot-pull-request-reviewer[bot]"),
        (Vec::<String>::new(), true)
    );
    assert_eq!(
        review("stickerdaniel"),
        (vec!["Contributor".to_string(), "Author".to_string()], false)
    );
}

#[test]
fn specs_name_what_github_would_refuse() {
    let base = json!({
        "repo": CANARY,
        "pr": 14,
        "commit_id": "a".repeat(40),
        "body": "",
        "comments": []
    });
    let code = |v: Value| AnySpec::parse(v.to_string().as_bytes()).unwrap_err().code();
    assert_eq!(code(base.clone()), "pending-review-unsupported");
    let mut empty = base.clone();
    empty["event"] = json!("");
    assert_eq!(code(empty), "pending-review-unsupported");
    let mut file = base.clone();
    file["event"] = json!("COMMENT");
    file["comments"] = json!([{ "path": "a", "body": "b", "subject_type": "file" }]);
    assert_eq!(code(file), "unknown-field");
    let reply = json!({
        "repo": CANARY, "pr": 14, "commit_id": "a".repeat(40),
        "path": "a", "body": "b", "line": 1, "in_reply_to": 5
    });
    assert_eq!(code(reply), "reply-unsupported");
    let filed = json!({
        "repo": CANARY, "pr": 14, "commit_id": "a".repeat(40),
        "path": "a", "body": "b", "line": 1, "subject_type": "file"
    });
    assert_eq!(code(filed), "invalid-input");
}

fn review_spec(canary: &Canary, review: &Value, picked: &[Fixture]) -> Value {
    let id = review["id"].as_u64().unwrap();
    let comments: Vec<Value> = picked
        .iter()
        .map(|f| {
            let mut c = single_spec(f, &canary.head);
            let obj = c.as_object_mut().unwrap();
            for k in ["repo", "pr", "commit_id", "preview"] {
                obj.remove(k);
            }
            c
        })
        .collect();
    assert!(!comments.is_empty(), "review {id} has no fixture comments");
    json!({
        "repo": CANARY,
        "pr": 14,
        "commit_id": canary.head,
        "event": "COMMENT",
        "body": review["body"],
        "comments": comments,
        "preview": {
            "login": "stickerdaniel",
            "author_association": "OWNER",
            "created_at": review["submitted_at"],
            "now": "2026-12-02T12:00:00Z"
        }
    })
}

#[test]
fn resolved_fixtures_equal_a_fresh_resolve() {
    let canary = Canary::new(Spans::Always);
    let mut fresh: Vec<(String, Value)> = Vec::new();
    for f in fixtures() {
        let c = resolve_single(&canary, &single_spec(&f, &canary.head))
            .unwrap_or_else(|e| panic!("{}: {e}", f.key));
        let value = serde_json::from_str(&Resolved::ReviewComment(c).to_json()).unwrap();
        fresh.push((f.key.clone(), value));
    }
    let pull = json_file("review/pull.json");
    for r in pull["reviews"].as_array().unwrap() {
        let id = r["id"].as_u64().unwrap();
        let mut picked: Vec<Fixture> = fixtures()
            .into_iter()
            .filter(|f| {
                f.review
                    .as_ref()
                    .is_some_and(|(k, rid)| k.starts_with("rv-") && *rid == id)
            })
            .collect();
        if picked.is_empty() {
            continue;
        }
        picked.sort_by_key(|f| f.comment["id"].as_u64());
        let spec = review_spec(&canary, r, &picked);
        let spec = AnySpec::parse(spec.to_string().as_bytes()).unwrap();
        let resolved = resolve_any(&spec, &canary, &NoCache, &FixedClock)
            .unwrap_or_else(|e| panic!("review {id}: {e}"));
        fresh.push((
            format!("review-{id}"),
            serde_json::from_str(&resolved.to_json()).unwrap(),
        ));
    }
    assert!(fresh.len() >= 53, "{} resolved fixtures", fresh.len());
    let dir = root().join("review/resolved");
    let bless = std::env::var_os("SOSIE_BLESS").is_some();
    if bless {
        std::fs::create_dir_all(&dir).unwrap();
    }
    let mut stale = Vec::new();
    for (key, value) in &fresh {
        let path = dir.join(format!("{key}.json"));
        let text = format!("{}\n", serde_json::to_string_pretty(value).unwrap());
        if bless {
            std::fs::write(&path, &text).unwrap();
        } else if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            stale.push(key.clone());
        }
    }
    if std::env::var_os("SOSIE_RECORD_HIGHLIGHT").is_none() {
        assert_eq!(
            canary.misses.get(),
            0,
            "highlight blocks without a recorded answer"
        );
    }
    assert!(
        stale.is_empty(),
        "resolved fixtures differ from a fresh resolve: {stale:?}"
    );
}

#[test]
fn only_fallback_fixtures_warn_of_their_approximation() {
    let canary = Canary::new(Spans::Always);
    let mut warned = 0;
    for f in fixtures() {
        let c = resolve_single(&canary, &single_spec(&f, &canary.head))
            .unwrap_or_else(|e| panic!("{}: {e}", f.key));
        let codes: Vec<String> = warnings(&c)
            .into_iter()
            .map(|w| w.0)
            .filter(|code| code.ends_with("-approximate"))
            .collect();
        assert_eq!(
            codes,
            f.reason.iter().cloned().collect::<Vec<_>>(),
            "{}",
            f.key
        );
        warned += codes.len();
    }
    assert!(warned >= 3, "{warned} approximation warnings");
}

fn char_classes(runs: impl IntoIterator<Item = (String, Vec<String>)>) -> Vec<(char, Vec<String>)> {
    runs.into_iter()
        .flat_map(|(text, classes)| {
            let mut c: Vec<String> = classes.into_iter().filter(|c| c != "x").collect();
            c.sort();
            c.dedup();
            text.chars()
                .map(move |ch| (ch, c.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn each_suggested_line_takes_the_classes_of_its_own_block() {
    let canary = Canary::new(Spans::Always);
    let f = fixture("r2-u22-template");
    let c = resolve_single(&canary, &single_spec(&f, &canary.head)).unwrap();
    let page: Value = serde_json::from_slice(
        &std::fs::read(root().join("../../golden/page/review/light-800/r2-u22-template.json"))
            .unwrap(),
    )
    .unwrap();
    let page_rows = page["threads"][0]["comments"][0]["suggestions"][0]["rows"]
        .as_array()
        .unwrap();
    let ours = &c.thread.suggestions[0];
    assert_eq!(ours.len(), page_rows.len());
    for (row, want) in ours.iter().zip(page_rows) {
        let got = char_classes(
            sosie_core::github::code::runs(&row.html, 128)
                .unwrap()
                .into_iter()
                .map(|r| (r.text, r.syntax)),
        );
        let want = char_classes(want["runs"].as_array().unwrap().iter().map(|r| {
            let classes = r["classes"].as_array().unwrap();
            (
                r["text"].as_str().unwrap().to_string(),
                classes
                    .iter()
                    .map(|c| c.as_str().unwrap().to_string())
                    .collect(),
            )
        }));
        assert_eq!(got, want, "row {}", row.html);
    }
}
