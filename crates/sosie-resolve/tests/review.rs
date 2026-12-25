use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use sosie_core::github::code::{posted_suggestions, text_of, RowKind as CoreKind};
use sosie_core::github::WarningCode;
use sosie_resolve::model::{
    Event, Note, ReviewCommentSurface, ReviewSurface, RowKind, Side, Thread, ThreadLabel,
};
use sosie_resolve::{
    resolve_any, resolve_url, Accept, AnySpec, Fetch, FetchError, Method, NoCache, Rate, Request,
    ResolveError, Resolved, Response, Target,
};
use std::cell::RefCell;

mod common;
use common::canary::*;

fn single_spec(f: &Fixture, commit: &str) -> Value {
    let c = &f.comment;
    let mut spec = json!({
        "repo": CANARY,
        "pr": f.corpus.pull,
        "commit_id": commit,
        "path": c["path"],
        "body": f.spec["body"],
        "preview": {
            "login": "stickerdaniel",
            "author_association": "OWNER",
            "created_at": c["created_at"],
            "now": f.corpus.clock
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
    match resolve_any(&spec, canary, &NoCache, &CorpusClock(canary.corpus))? {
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
                .map(|w| (w.code.as_str().to_string(), w.element.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn text(html: &str) -> String {
    text_of(html, DEPTH).unwrap()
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

fn enlarge(canary: &mut Canary, path: &str, bytes: usize) -> usize {
    let text = head_text(path);
    let code = text.trim_matches('\n');
    let (markdown, html) = canary
        .recorded
        .iter()
        .find(|(markdown, _)| markdown.contains(&format!("\n{code}\n")))
        .map(|(markdown, html)| (markdown.clone(), html.clone()))
        .unwrap();
    let start = html.find("<pre").unwrap();
    let start = start + html[start..].find('>').unwrap() + 1;
    let end = html.rfind("</pre>").unwrap();
    let times = bytes / (end - start) + 1;
    let repeat = |part: &str| vec![part; times].join("\n");
    let html = format!(
        "{}{}{}",
        &html[..start],
        repeat(&html[start..end]),
        &html[end..]
    );
    let size = html.len();
    canary
        .recorded
        .insert(markdown.replace(code, &repeat(code)), html);
    let head = canary.head.clone();
    canary.replace_content(path, &head, repeat(code));
    size
}

fn large_canary(spans: Spans, sizes: [usize; 3]) -> (Canary, Vec<Fixture>, usize) {
    let mut canary = Canary::new(spans);
    let picked = ["r5-multi-line", "r5-one-line", "r3-one-line-py"].map(fixture);
    let html = picked
        .iter()
        .zip(sizes)
        .map(|(f, bytes)| enlarge(&mut canary, f.comment["path"].as_str().unwrap(), bytes))
        .sum();
    (canary, picked.into(), html)
}

fn drafted(canary: &Canary, picked: &[Fixture]) -> Result<ReviewSurface, ResolveError> {
    let review = json!({ "id": 1, "body": "", "submitted_at": PULL_14.clock });
    let spec = review_spec(canary, &review, picked);
    let spec = AnySpec::parse(spec.to_string().as_bytes()).unwrap();
    match resolve_any(&spec, canary, &NoCache, &FixedClock)? {
        Resolved::Review(r) => Ok(r),
        other => panic!("not a review: {}", other.kind()),
    }
}

#[test]
fn comments_on_large_files_draw_like_one_review_for_each_file() {
    let apart: Vec<Thread> = ["r5-multi-line", "r5-one-line", "r3-one-line-py"]
        .map(fixture)
        .chunks(1)
        .flat_map(|one| drafted(&Canary::new(Spans::Always), one).unwrap().threads)
        .collect();
    for (spans, answers) in [(Spans::Always, 1), (Spans::LostOnce, 2)] {
        let (canary, picked, html) = large_canary(spans, [400 << 10; 3]);
        assert!(html > 1 << 20, "{html}");
        let together = drafted(&canary, &picked).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(canary.answers.get(), answers);
        assert_eq!(canary.misses.get(), 0);
        assert!(together.threads.iter().all(right_rows_hold_spans));
        assert_eq!(review_notes(&together, "highlight-unavailable").len(), 0);
        assert_eq!(together.threads, apart);
    }
}

#[test]
fn a_file_with_too_much_html_of_its_own_fails_with_its_path() {
    let (canary, picked, _) = large_canary(Spans::Always, [100 << 10, 1 << 20, 100 << 10]);
    let err = drafted(&canary, &picked).unwrap_err();
    assert_eq!(err.code(), "html-too-large");
    assert!(err.is_input());
    assert!(err.to_string().contains("src/client.ts"), "{err}");
    assert_eq!(canary.answers.get(), 1);
}

struct Rounds {
    github: Canary,
    failing: Vec<usize>,
    sizes: RefCell<Vec<usize>>,
}

impl Fetch for Rounds {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.fetch_all(std::slice::from_ref(request)).remove(0)
    }

    fn fetch_all(&self, round: &[Request]) -> Vec<Result<Response, FetchError>> {
        let before: usize = self.sizes.borrow().iter().sum();
        if !round.is_empty() {
            self.sizes.borrow_mut().push(round.len());
        }
        let answer = |(i, request)| match before + i {
            n if self.failing.contains(&n) => Ok(Response {
                status: 500 + n as u16,
                body: Vec::new(),
                rate: Rate::default(),
            }),
            _ => self.github.fetch(request),
        };
        round.iter().enumerate().map(answer).collect()
    }
}

fn rounds(failing: &[usize]) -> Rounds {
    Rounds {
        github: Canary::new(Spans::Always),
        failing: failing.to_vec(),
        sizes: RefCell::default(),
    }
}

fn in_rounds(spec: &AnySpec, failing: &[usize]) -> (Vec<usize>, Result<Resolved, ResolveError>) {
    let fetch = rounds(failing);
    let resolved = resolve_any(spec, &fetch, &NoCache, &FixedClock);
    (fetch.sizes.into_inner(), resolved)
}

fn round_specs() -> [(AnySpec, Vec<usize>); 4] {
    let head = Canary::new(Spans::Always).head;
    let example = include_str!("../../../examples/review/spec.json");
    let example: Value = serde_json::from_str(example).unwrap();
    let mut summary = example.clone();
    summary["comments"] = json!([]);
    [
        (example, vec![1, 1, 1, 2, 5, 2]),
        (summary, vec![1, 1, 1, 2]),
        (
            single_spec(&fixture("r1-across-deleted"), &head),
            vec![1, 1, 1, 2, 3, 1],
        ),
        (
            single_spec(&fixture("s1-file-one"), &head),
            vec![1, 1, 3, 1],
        ),
    ]
    .map(|(spec, rounds)| (AnySpec::parse(spec.to_string().as_bytes()).unwrap(), rounds))
}

#[test]
fn a_review_spec_sends_each_request_with_the_others_it_can_name_by_then() {
    for (spec, rounds) in round_specs() {
        let (sizes, resolved) = in_rounds(&spec, &[]);
        assert_eq!(sizes, rounds);
        let calls = match resolved.unwrap() {
            Resolved::Review(r) => r.resolve.unwrap().calls,
            Resolved::ReviewComment(c) => c.resolve.unwrap().calls,
            other => panic!("not a review: {}", other.kind()),
        };
        assert_eq!(calls as usize, rounds.iter().sum::<usize>());
    }
}

#[test]
fn a_review_link_and_a_review_comment_link_send_one_request_at_a_time() {
    let comment = link_of(comment_id(&fixture("r1-across-deleted")));
    for link in [comment, review_link(6147756268)] {
        let fetch = rounds(&[]);
        resolve_url(
            &Target::parse(&link).unwrap(),
            &fetch,
            &NoCache,
            &FixedClock,
        )
        .unwrap();
        let sizes = fetch.sizes.into_inner();
        assert!(sizes.len() > 9, "{link}: {sizes:?}");
        assert!(sizes.iter().all(|&n| n == 1), "{link}: {sizes:?}");
    }
}

#[test]
fn a_failed_request_of_a_review_names_the_error_and_no_round_follows_it() {
    for (spec, rounds) in round_specs() {
        let total: usize = rounds.iter().sum();
        for first in 0..total {
            for second in first..total {
                let (sizes, resolved) = in_rounds(&spec, &[first, second]);
                let status = match resolved.unwrap_err() {
                    ResolveError::Status { status, .. } => status as usize,
                    other => panic!("{other}"),
                };
                assert_eq!(status, 500 + first, "{first} and {second} failed");
                let before: usize = sizes[..sizes.len() - 1].iter().sum();
                assert!(before <= first, "{first} failed, sent {sizes:?}");
                assert_eq!(sizes, rounds[..sizes.len()]);
            }
        }
    }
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
                .any(|n| n.code.as_str() == "header-special-unsupported")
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
        "pr": canary.corpus.pull,
        "commit_id": canary.head,
        "event": "COMMENT",
        "body": review["body"],
        "comments": comments,
        "preview": {
            "login": "stickerdaniel",
            "author_association": "OWNER",
            "created_at": review["submitted_at"],
            "now": canary.corpus.clock
        }
    })
}

#[test]
fn resolved_fixtures_equal_a_fresh_resolve() {
    assert!(fresh_resolve(&PULL_14) >= 53);
}

#[test]
fn resolved_task_fixtures_equal_a_fresh_resolve() {
    assert_eq!(fresh_resolve(&PULL_18), 3);
}

fn fresh_resolve(corpus: &'static Corpus) -> usize {
    let canary = Canary::of(corpus, Spans::Always);
    let mut fresh: Vec<(String, Value)> = Vec::new();
    for f in fixtures_of(corpus) {
        let c = resolve_single(&canary, &single_spec(&f, &canary.head))
            .unwrap_or_else(|e| panic!("{}: {e}", f.key));
        let value = serde_json::from_str(&Resolved::ReviewComment(c).to_json()).unwrap();
        fresh.push((f.key.clone(), value));
    }
    let pull = json_file(&format!("{}/pull.json", corpus.dir));
    for r in pull["reviews"].as_array().unwrap() {
        let id = r["id"].as_u64().unwrap();
        let mut picked: Vec<Fixture> = fixtures_of(corpus)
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
        let resolved = resolve_any(&spec, &canary, &NoCache, &CorpusClock(corpus))
            .unwrap_or_else(|e| panic!("review {id}: {e}"));
        fresh.push((
            format!("review-{id}"),
            serde_json::from_str(&resolved.to_json()).unwrap(),
        ));
    }
    let dir = root().join(corpus.dir).join("resolved");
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
    fresh.len()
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

fn by_link(canary: &Canary, link: &str) -> Result<ReviewCommentSurface, ResolveError> {
    match resolve_url(
        &Target::parse(link)?,
        canary,
        &NoCache,
        &CorpusClock(canary.corpus),
    )? {
        Resolved::ReviewComment(c) => Ok(c),
        other => panic!("not a review comment: {}", other.kind()),
    }
}

const DRAFT_ONLY: [&str; 2] = ["review-comment-own-review", "write-unverified"];

#[test]
fn each_canary_review_comment_resolves_by_link_to_its_resolved_thread() {
    let (count, most) = comments_by_link(&PULL_14);
    assert_eq!(count, 54);
    assert_eq!(most, 10);
}

#[test]
fn each_task_review_comment_resolves_by_link_to_its_resolved_thread() {
    assert_eq!(comments_by_link(&PULL_18).0, 2);
}

fn comments_by_link(corpus: &'static Corpus) -> (usize, usize) {
    let mut most = 0;
    let all = fixtures_of(corpus);
    for f in &all {
        let canary = Canary::of(corpus, Spans::Always);
        let id = comment_id(f);
        let got =
            by_link(&canary, &link_in(corpus, id)).unwrap_or_else(|e| panic!("{}: {e}", f.key));
        let want = resolved_in(corpus, &f.key);
        assert_eq!(got.thread, want.thread, "{}", f.key);
        assert_eq!(
            (&got.author, &got.created_at, &got.now),
            (&want.author, &want.created_at, &want.now),
            "{}",
            f.key
        );
        let (cost, recorded) = (got.resolve.unwrap(), want.resolve.unwrap());
        let unknown = Note {
            code: WarningCode::ThreadStateUnknown,
            element: want.thread.path.clone(),
        };
        let mut drafted: Vec<_> = std::iter::once(unknown)
            .chain(
                recorded
                    .warnings
                    .into_iter()
                    .filter(|w| !DRAFT_ONLY.contains(&w.code.as_str())),
            )
            .collect();
        drafted.sort();
        assert_eq!(cost.warnings, drafted, "{}", f.key);
        assert_eq!(cost.calls, recorded.calls + 1, "{}", f.key);
        assert_eq!(cost.calls as usize, canary.calls(), "{}", f.key);
        assert_eq!(cost.context, CANARY, "{}", f.key);
        assert_eq!(
            canary.seen.borrow()[0],
            (
                Method::Get,
                format!("{API}/repos/{CANARY}/pulls/comments/{id}"),
                Accept::Json
            ),
            "{}",
            f.key
        );
        most = most.max(canary.calls());
    }
    (all.len(), most)
}

#[test]
fn a_files_link_resolves_like_the_discussion_link() {
    let f = fixture("r1-across-deleted");
    let id = comment_id(&f);
    let discussion = by_link(&Canary::new(Spans::Always), &link_of(id)).unwrap();
    let files = by_link(
        &Canary::new(Spans::Always),
        &format!("https://github.com/{CANARY}/pull/14/files#r{id}"),
    )
    .unwrap();
    assert_eq!(files, discussion);
}

#[test]
fn a_file_comment_drops_the_line_github_reports_for_it() {
    for key in ["s1-file-one", "s2-file-three", "s3-file-plain"] {
        let canary = Canary::new(Spans::Always);
        let id = comment_id(&fixture(key));
        let answer = canary.comments.borrow()[&id].clone();
        assert_eq!(
            (
                &answer["subject_type"],
                &answer["line"],
                &answer["position"]
            ),
            (&json!("file"), &json!(1), &json!(1)),
            "{key}"
        );
        canary.edit_comment(id, |c| {
            c["start_line"] = json!(1);
            c["start_side"] = json!("LEFT");
        });
        let c = by_link(&canary, &link_of(id)).unwrap_or_else(|e| panic!("{key}: {e}"));
        assert!(c.thread.rows.is_empty(), "{key}");
        assert_eq!(c.thread.range, None, "{key}");
        assert_eq!(c.thread, resolved(key).thread, "{key}");
    }
}

#[test]
fn a_malformed_review_comment_answer_fails_after_one_call() {
    let line = comment_id(&fixture("r1-one-line"));
    let file = comment_id(&fixture("s1-file-one"));
    type Edit = fn(&mut Value);
    let edits: [(&str, u64, Edit); 6] = [
        ("line 0", line, |c| c["line"] = json!(0)),
        ("start_line 0", line, |c| c["start_line"] = json!(0)),
        ("unknown side", line, |c| c["side"] = json!("MIDDLE")),
        ("unknown subject", file, |c| {
            c["subject_type"] = json!("hunk")
        }),
        ("short commit", file, |c| c["commit_id"] = json!("ef60730")),
        ("no path", file, |c| {
            c.as_object_mut().unwrap().remove("path");
        }),
    ];
    for (case, id, edit) in edits {
        let canary = Canary::new(Spans::Always);
        canary.edit_comment(id, edit);
        let err = by_link(&canary, &link_of(id)).unwrap_err();
        assert_eq!(err.code(), "github-answer", "{case}: {err}");
        assert!(!err.is_input(), "{case}");
        assert_eq!(canary.calls(), 1, "{case}");
    }
}

fn threads_answer(states: &[(u64, bool, bool)]) -> Value {
    let nodes: Vec<Value> = states
        .iter()
        .map(|&(id, resolved, collapsed)| {
            json!({
                "isResolved": resolved,
                "isCollapsed": collapsed,
                "comments": { "nodes": [{ "databaseId": id }] },
            })
        })
        .collect();
    json!({ "data": { "repository": { "pullRequest": { "reviewThreads": {
        "pageInfo": { "hasNextPage": false, "endCursor": null },
        "nodes": nodes,
    } } } } })
}

#[test]
fn a_comment_outside_the_current_head_draws_from_its_original_commit() {
    let f = fixture("r1-one-line");
    let id = comment_id(&f);
    type Edit = fn(&Canary, u64);
    let cases: [(&str, Edit); 4] = [
        ("an older commit", |c, id| {
            let older = c.base.clone();
            c.edit_comment(id, |c| c["commit_id"] = json!(older));
        }),
        ("a force-pushed head", |c, _| {
            c.pull.borrow_mut()["head"]["sha"] = json!("1".repeat(40))
        }),
        ("a null position", |c, id| {
            c.edit_comment(id, |c| c["position"] = Value::Null)
        }),
        ("a line that left the diff", |c, id| {
            c.edit_comment(id, |c| {
                c["position"] = Value::Null;
                c["line"] = Value::Null;
            })
        }),
    ];
    for (case, edit) in cases {
        let canary = Canary::new(Spans::Always);
        edit(&canary, id);
        let got = by_link(&canary, &link_of(id)).unwrap_or_else(|e| panic!("{case}: {e}"));
        let want = resolved(&f.key).thread;
        let left = case == "a line that left the diff";
        let mut want = Thread {
            label: left.then_some(ThreadLabel::Outdated),
            ..want
        };
        if left {
            for row in want.suggestions.iter_mut().flatten() {
                row.number = None;
            }
        }
        assert_eq!(got.thread, want, "{case}");
        assert_eq!(
            notes(&got, "thread-state-unknown"),
            [f.comment["path"].as_str().unwrap()],
            "{case}"
        );
        assert!(canary.sent(&format!("{API}/graphql")), "{case}");
        assert!(
            !canary.sent(&format!(
                "{API}/repos/{CANARY}/pulls/14/files?per_page=100&page=1"
            )),
            "{case}"
        );
    }

    let canary = Canary::new(Spans::Always);
    canary.edit_comment(id, |c| c["line"] = json!(900));
    let err = by_link(&canary, &link_of(id)).unwrap_err();
    assert_eq!(err.code(), "review-outdated", "{err}");
    assert!(err.is_input());
    assert_eq!(canary.calls(), 4);
}

#[test]
fn a_linked_resolved_thread_stays_open_with_its_label_and_replies() {
    let f = fixture("r1-one-line");
    let id = comment_id(&f);
    let canary = Canary::new(Spans::Always);
    canary.pull.borrow_mut()["head"]["sha"] = json!("1".repeat(40));
    *canary.threads.borrow_mut() = Some(threads_answer(&[(id, true, true)]));
    let mut reply = canary.comments.borrow()[&id].clone();
    reply["id"] = json!(id + 1);
    reply["in_reply_to_id"] = json!(id);
    reply["pull_request_review_id"] = json!(1u64);
    reply["body"] = json!("Fixed.");
    reply["user"]["login"] = json!("octocat");
    reply["author_association"] = json!("CONTRIBUTOR");
    canary.comments.borrow_mut().insert(id + 1, reply);
    let got = by_link(&canary, &link_of(id)).unwrap_or_else(|e| panic!("{e}"));
    let want = resolved(&f.key).thread;
    assert_eq!(got.thread.label, Some(ThreadLabel::Resolved));
    assert!(!got.thread.collapsed);
    assert_eq!(
        (&got.thread.rows, &got.thread.body),
        (&want.rows, &want.body)
    );
    let replies: Vec<_> = got
        .thread
        .replies
        .iter()
        .map(|r| {
            (
                r.author.login.as_str(),
                r.author.badges.clone(),
                r.body.html.as_str(),
            )
        })
        .collect();
    assert_eq!(
        replies,
        [("octocat", vec!["Contributor".to_string()], "<p>Fixed.</p>")]
    );
    assert!(got.thread.replies[0].author.avatar.is_some());
    assert!(notes(&got, "thread-state-unknown").is_empty());
}

#[test]
fn a_comment_on_a_renamed_or_deleted_file_reads_the_old_side() {
    let f = fixture("r1-across-deleted");
    let path = f.comment["path"].as_str().unwrap().to_string();
    let canary = Canary::new(Spans::Always);
    let mut files: Vec<Value> =
        serde_json::from_slice(&read("review/api/pull-14-files.json")).unwrap();
    let entry = files.iter_mut().find(|e| e["filename"] == path).unwrap();
    entry["status"] = json!("renamed");
    entry["previous_filename"] = json!("src/old.rs");
    *canary.file_pages.borrow_mut() = Some(vec![json!(files)]);
    let base = base_text(&path);
    let merge_base = canary.base.clone();
    canary.replace_content("src/old.rs", &merge_base, base);
    let c = by_link(&canary, &link_of(comment_id(&f))).unwrap();
    assert_eq!(c.thread, resolved(&f.key).thread);
    assert!(canary.sent(&format!(
        "{API}/repos/{CANARY}/contents/src/old.rs?ref={merge_base}"
    )));

    let canary = Canary::new(Spans::Always);
    let id = comment_id(&f);
    let removed = "data/lines.txt";
    let old = base_text(removed);
    let old: Vec<&str> = old.lines().collect();
    let patch = format!(
        "@@ -1,{} +0,0 @@\n{}",
        old.len(),
        old.iter()
            .map(|l| format!("-{l}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let mut files: Vec<Value> =
        serde_json::from_slice(&read("review/api/pull-14-files.json")).unwrap();
    let entry = files.iter_mut().find(|e| e["filename"] == removed).unwrap();
    entry["status"] = json!("removed");
    entry["patch"] = json!(patch);
    *canary.file_pages.borrow_mut() = Some(vec![json!(files)]);
    canary.edit_comment(id, |c| {
        c["path"] = json!(removed);
        c["side"] = json!("LEFT");
        c["line"] = json!(2);
        c["start_line"] = Value::Null;
        c["start_side"] = Value::Null;
        c["body"] = json!("Why delete this?");
    });
    let c = by_link(&canary, &link_of(id)).unwrap_or_else(|e| panic!("{e}"));
    let rows: Vec<(RowKind, Option<u32>, String)> = c
        .thread
        .rows
        .iter()
        .map(|r| (r.kind, r.left, text(&r.html)))
        .collect();
    assert_eq!(
        rows,
        [
            (
                RowKind::Hunk,
                None,
                patch.lines().next().unwrap().to_string()
            ),
            (RowKind::Deletion, Some(1), old[0].to_string()),
            (RowKind::Deletion, Some(2), old[1].to_string())
        ]
    );
}

fn base_text(path: &str) -> String {
    let original = json_file(&format!(
        "review/api/content-base-{}.json",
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
fn a_reply_link_is_refused_after_one_call() {
    let canary = Canary::new(Spans::Always);
    let f = fixture("r1-one-line");
    let id = comment_id(&f);
    canary.edit_comment(id, |c| c["in_reply_to_id"] = json!(4767159000u64));
    let err = by_link(&canary, &link_of(id)).unwrap_err();
    assert_eq!(err.code(), "reply-unsupported", "{err}");
    assert_eq!(canary.calls(), 1);
}

#[test]
fn too_few_calls_left_after_the_first_answer_is_rate_limited() {
    let id = comment_id(&fixture("r1-one-line"));
    for (remaining, code) in [(3, Some("rate-limited")), (4, None)] {
        let canary = Canary::new(Spans::Always);
        canary.rate.set(Rate {
            remaining: Some(remaining),
            reset: None,
            retry_after: None,
        });
        match (by_link(&canary, &link_of(id)), code) {
            (Err(e), Some(code)) => {
                assert_eq!(e.code(), code, "{e}");
                assert_eq!(canary.calls(), 1);
            }
            (Ok(_), None) => assert_eq!(canary.calls(), 10),
            (other, _) => panic!("remaining {remaining}: {:?}", other.map(|_| ())),
        }
    }
    let renamed = format!("https://github.com/{OLD_NAME}/pull/14#discussion_r{id}");
    for (remaining, calls) in [(4, 1), (5, 11)] {
        let canary = Canary::new(Spans::Always);
        canary
            .repos
            .borrow_mut()
            .insert(OLD_NAME.to_string(), json_file("api/repo.json"));
        canary.rate.set(Rate {
            remaining: Some(remaining),
            reset: None,
            retry_after: None,
        });
        let result = by_link(&canary, &renamed);
        assert_eq!(
            result.err().map(|e| e.code()),
            (remaining == 4).then_some("rate-limited"),
            "remaining {remaining}"
        );
        assert_eq!(canary.calls(), calls, "remaining {remaining}");
    }
}

fn notes(c: &ReviewCommentSurface, code: &str) -> Vec<String> {
    warnings(c)
        .into_iter()
        .filter(|w| w.0 == code)
        .map(|w| w.1)
        .collect()
}

#[test]
fn pages_of_changed_files_stay_inside_the_cap() {
    let one_side = fixtures()
        .into_iter()
        .find(|f| resolved(&f.key).resolve.unwrap().calls == 7)
        .unwrap();
    let canary = Canary::new(Spans::Always);
    *canary.file_pages.borrow_mut() = Some(padded(7, 1250));
    let c = by_link(&canary, &link_of(comment_id(&one_side))).unwrap();
    assert_eq!(canary.calls(), CAP, "{}", one_side.key);
    assert!(canary.sent(&format!(
        "{API}/repos/{CANARY}/pulls/14/files?per_page=100&page=13"
    )));
    assert_eq!(c.thread, resolved(&one_side.key).thread, "{}", one_side.key);
    assert!(notes(&c, "highlight-unavailable").is_empty());

    let two_sides = fixture("r1-across-deleted");
    let path = two_sides.comment["path"].as_str().unwrap();
    let canary = Canary::new(Spans::Always);
    *canary.file_pages.borrow_mut() = Some(padded(7, 1150));
    let c = by_link(&canary, &link_of(comment_id(&two_sides))).unwrap();
    assert!(canary.sent(&format!(
        "{API}/repos/{CANARY}/pulls/14/files?per_page=100&page=12"
    )));
    assert_eq!(canary.calls(), 17);
    assert!(!rows_hold_spans(&c.thread));
    assert_eq!(
        notes(&c, "highlight-unavailable"),
        [
            "pre".to_string(),
            format!("{path} LEFT"),
            format!("{path} RIGHT")
        ]
    );
    let plain: Vec<String> = c.thread.rows.iter().map(|r| text(&r.html)).collect();
    let want: Vec<String> = resolved(&two_sides.key)
        .thread
        .rows
        .iter()
        .map(|r| text(&r.html))
        .collect();
    assert_eq!(plain, want);
    assert_eq!(c.thread.body, resolved(&two_sides.key).thread.body);
}

#[test]
fn a_page_past_the_reservation_is_refused_before_it_is_sent() {
    let f = fixture("r1-one-line");
    let canary = Canary::new(Spans::Always);
    *canary.file_pages.borrow_mut() = Some(padded(7, 2000));
    let err = by_link(&canary, &link_of(comment_id(&f))).unwrap_err();
    assert_eq!(err.code(), "request-budget-exceeded", "{err}");
    assert!(err.is_input());
    assert_eq!(canary.calls(), 18);
    let page = |n: usize| format!("{API}/repos/{CANARY}/pulls/14/files?per_page=100&page={n}");
    assert!(canary.sent(&page(15)));
    assert!(!canary.sent(&page(16)));
    assert!(err.to_string().contains(&page(16)), "{err}");
}

#[test]
fn a_lost_sentinel_at_the_cap_keeps_the_plain_rows() {
    let f = fixture("r1-across-deleted");
    let canary = Canary::new(Spans::LostOnce);
    *canary.file_pages.borrow_mut() = Some(padded(7, 1050));
    let c = by_link(&canary, &link_of(comment_id(&f))).unwrap();
    assert_eq!(canary.calls(), CAP);
    assert_eq!(canary.answers.get(), 1);
    assert!(!rows_hold_spans(&c.thread));
    assert_eq!(notes(&c, "highlight-unavailable"), ["pre"]);

    let small = fixtures()
        .into_iter()
        .find(|f| resolved(&f.key).resolve.unwrap().calls == 7)
        .unwrap();
    let canary = Canary::new(Spans::LostOnce);
    let c = by_link(&canary, &link_of(comment_id(&small))).unwrap();
    assert_eq!(canary.answers.get(), 2);
    assert_eq!(canary.calls(), 9);
    assert_eq!(c.thread, resolved(&small.key).thread);
}

const OLD_NAME: &str = "StickerDaniel/sosie-canary-old";

#[test]
fn a_renamed_repository_resolves_under_its_canonical_name() {
    let f = fixture("r1-across-deleted");
    let id = comment_id(&f);
    let canary = Canary::new(Spans::Always);
    canary
        .repos
        .borrow_mut()
        .insert(OLD_NAME.to_string(), json_file("api/repo.json"));
    let c = by_link(
        &canary,
        &format!("https://github.com/{OLD_NAME}/pull/14#discussion_r{id}"),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(canary.sent(&format!("{API}/repos/{OLD_NAME}")));
    assert_eq!(canary.calls(), 11);
    let cost = c.resolve.clone().unwrap();
    assert_eq!(cost.context, CANARY);
    assert!(warnings(&c).contains(&("repository-renamed".to_string(), CANARY.to_string())));
    assert_eq!(
        c.thread
            .rows
            .iter()
            .map(|r| text(&r.html))
            .collect::<Vec<_>>(),
        resolved(&f.key)
            .thread
            .rows
            .iter()
            .map(|r| text(&r.html))
            .collect::<Vec<_>>()
    );

    let canary = Canary::new(Spans::Always);
    let c = by_link(
        &canary,
        &format!("https://github.com/StickerDaniel/Sosie-Canary/pull/14#discussion_r{id}"),
    )
    .unwrap();
    assert_eq!(canary.calls(), 10);
    assert!(warnings(&c).iter().all(|w| w.0 != "repository-renamed"));
}

#[test]
fn a_comment_of_another_repository_with_the_same_number_is_a_link_mismatch() {
    let other = "octocat/Hello-World";
    let id = comment_id(&fixture("r1-one-line"));
    let canary = Canary::new(Spans::Always);
    let mut repo = json_file("api/repo.json");
    repo["full_name"] = json!(other);
    canary.repos.borrow_mut().insert(other.to_string(), repo);
    let err = by_link(
        &canary,
        &format!("https://github.com/{other}/pull/14#discussion_r{id}"),
    )
    .unwrap_err();
    assert_eq!(err.code(), "link-mismatch", "{err}");
    assert!(err.is_input());
    assert_eq!(canary.calls(), 2);

    let canary = Canary::new(Spans::Always);
    let err = by_link(
        &canary,
        &format!("https://github.com/{CANARY}/pull/15#discussion_r{id}"),
    )
    .unwrap_err();
    assert_eq!(err.code(), "link-mismatch", "{err}");
    assert_eq!(canary.calls(), 1);
}

#[test]
fn a_lost_body_at_the_cap_is_not_asked_again() {
    let f = fixture("r4-fenced-body");
    let body = f.spec["body"].as_str().unwrap().to_string();
    let lost = r#"<p dir="auto">Consider a constant:</p>
<pre lang="ts" class="notranslate"><code class="notranslate">const TIMEOUT_MS = 10_000;
</code></pre>"#;
    let mut canary = Canary::new(Spans::Always);
    canary.bodies.insert(body.clone(), lost.to_string());
    *canary.file_pages.borrow_mut() = Some(padded(7, 1050));
    let c = by_link(&canary, &link_of(comment_id(&f))).unwrap();
    assert_eq!(canary.calls(), CAP);
    assert_eq!(notes(&c, "highlight-unavailable"), ["pre"]);
    let markdown = |seen: &[(Method, String, Accept)]| {
        seen.iter()
            .filter(|(m, url, _)| *m == Method::Post && url.ends_with("/markdown"))
            .count()
    };
    assert_eq!(markdown(&canary.seen.borrow()), 2);

    let mut spec = Canary::new(Spans::Always);
    spec.bodies.insert(body, lost.to_string());
    resolve_single(&spec, &single_spec(&f, &spec.head)).unwrap();
    assert_eq!(markdown(&spec.seen.borrow()), 3);
}

fn by_review_link(canary: &Canary, link: &str) -> Result<ReviewSurface, ResolveError> {
    match resolve_url(
        &Target::parse(link)?,
        canary,
        &NoCache,
        &CorpusClock(canary.corpus),
    )? {
        Resolved::Review(r) => Ok(r),
        other => panic!("not a review: {}", other.kind()),
    }
}

fn resolved_review(corpus: &Corpus, id: u64) -> ReviewSurface {
    match Resolved::parse(&read(&format!("{}/resolved/review-{id}.json", corpus.dir))).unwrap() {
        Resolved::Review(r) => r,
        other => panic!("not a review: {}", other.kind()),
    }
}

fn review_notes(r: &ReviewSurface, code: &str) -> Vec<String> {
    r.resolve
        .iter()
        .flat_map(|c| &c.warnings)
        .filter(|w| w.code.as_str() == code)
        .map(|w| w.element.clone())
        .collect()
}

fn pull_url() -> String {
    format!("{API}/repos/{CANARY}/pulls/14")
}

fn refused_review(canary: &Canary, id: u64) -> ResolveError {
    let err = by_review_link(canary, &review_link(id)).unwrap_err();
    assert!(canary.calls() <= REVIEW_CAP, "{err}");
    err
}

#[test]
fn each_canary_review_resolves_by_link_to_its_resolved_fixture() {
    assert_eq!(
        reviews_by_link(&PULL_14, &CANARY_REVIEWS),
        [20, 19, 26, 24, 18]
    );
}

#[test]
fn the_task_review_resolves_by_link_to_its_resolved_fixture() {
    assert_eq!(reviews_by_link(&PULL_18, &[TASK_REVIEW]), [9]);
}

fn reviews_by_link(corpus: &'static Corpus, ids: &[u64]) -> Vec<u32> {
    let n = corpus.pull;
    let mut calls = Vec::new();
    for &id in ids {
        let canary = Canary::of(corpus, Spans::Always);
        let got = by_review_link(&canary, &review_link_in(corpus, id))
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        let want = resolved_review(corpus, id);
        assert_eq!(got.threads, want.threads, "{id}");
        assert_eq!(got.event, want.event, "{id}");
        assert_eq!(got.body, want.body, "{id}");
        assert_eq!(got.author, want.author, "{id}");
        assert_eq!(got.reviewer_is_author, want.reviewer_is_author, "{id}");
        assert_eq!(
            (&got.created_at, &got.now),
            (&want.created_at, &want.now),
            "{id}"
        );
        let (cost, recorded) = (got.resolve.unwrap(), want.resolve.unwrap());
        let mut posted: Vec<_> = recorded
            .warnings
            .into_iter()
            .filter(|w| w.code.as_str() != "write-unverified")
            .chain(want.body.as_ref().map(|_| Note {
                code: WarningCode::ReactionsUnknown,
                element: "review".to_string(),
            }))
            .chain(want.threads.iter().map(|t| Note {
                code: WarningCode::ThreadStateUnknown,
                element: t.path.clone(),
            }))
            .collect();
        posted.sort();
        posted.dedup();
        assert_eq!(cost.warnings, posted, "{id}");
        assert_eq!(cost.calls, recorded.calls + 1, "{id}");
        assert_eq!(cost.calls as usize, canary.calls(), "{id}");
        assert_eq!(cost.context, CANARY, "{id}");
        let seen = canary.seen.borrow();
        assert_eq!(
            seen[..2],
            [
                (
                    Method::Get,
                    format!("{API}/repos/{CANARY}/pulls/{n}/reviews/{id}"),
                    Accept::Json
                ),
                (
                    Method::Get,
                    format!("{API}/repos/{CANARY}/pulls/{n}/comments?per_page=100&page=1"),
                    Accept::Json
                ),
            ],
            "{id}"
        );
        assert!(seen.iter().all(|(_, u, _)| !u.contains("/users/")), "{id}");
        calls.push(cost.calls);
    }
    calls
}

#[test]
fn a_review_with_a_file_comment_and_a_line_comment_draws_both_threads() {
    let canary = Canary::new(Spans::Always);
    let list = canary.comment_list(1);
    let mine: Vec<&Value> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["pull_request_review_id"] == json!(MIXED))
        .collect();
    assert_eq!(
        mine.iter()
            .map(|c| (c["subject_type"].as_str(), c["position"].as_u64()))
            .collect::<Vec<_>>(),
        [(Some("file"), Some(1)), (Some("line"), Some(3))]
    );
    let r = by_review_link(&canary, &review_link(MIXED)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r.threads.len(), 2);
    let (file, line) = (&r.threads[0], &r.threads[1]);
    assert_eq!(file.path, "data/lines.txt");
    assert!(file.rows.is_empty());
    assert_eq!(file.range, None);
    assert_eq!(file.body.html, "<p>The whole file reads well.</p>");
    let rows: Vec<(RowKind, Option<u32>, String)> = line
        .rows
        .iter()
        .map(|r| (r.kind, r.right, text(&r.html)))
        .collect();
    assert_eq!(
        rows,
        [
            (RowKind::Hunk, None, "@@ -1,4 +1,4 @@".to_string()),
            (RowKind::Context, Some(1), "alpha".to_string()),
            (RowKind::Deletion, None, "beta".to_string()),
            (RowKind::Addition, Some(2), "beta two".to_string()),
        ]
    );
    assert_eq!(
        r.body.unwrap().html,
        "<p>Review fixtures, part 6: a file comment next to a line comment.</p>"
    );
    assert_eq!(r.event, Event::Comment);
    assert!(canary.calls() <= REVIEW_CAP);
}

#[test]
fn a_full_first_page_of_the_review_s_comments_ends_the_link_after_two_requests() {
    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "");
    let page = canary.add_comments(SYNTHETIC, 9_000_000_000, 100);
    *canary.comment_pages.borrow_mut() = Some(vec![json!(page), json!([])]);
    let err = refused_review(&canary, SYNTHETIC);
    assert_eq!(err.code(), "request-budget-exceeded", "{err}");
    assert!(err.is_input());
    assert_eq!(canary.calls(), 2);
    assert!(!canary.sent(&pull_url()));
}

#[test]
fn the_budget_check_before_the_pull_request_counts_one_body_call_per_comment() {
    for (count, body) in [(26, ""), (25, "A body.")] {
        let canary = Canary::new(Spans::Always);
        canary.new_review(SYNTHETIC, body);
        canary.add_comments(SYNTHETIC, 9_000_000_000, count);
        let err = refused_review(&canary, SYNTHETIC);
        assert_eq!(err.code(), "request-budget-exceeded", "{count}: {err}");
        assert_eq!(canary.calls(), 2, "{count}");
        assert!(!canary.sent(&pull_url()), "{count}");
        assert!(err.to_string().contains(&pull_url()), "{err}");
    }
}

#[test]
fn twenty_five_comments_fit_the_cap_and_drop_highlighting() {
    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "");
    canary.add_comments(SYNTHETIC, 9_000_000_000, 25);
    let r = by_review_link(&canary, &review_link(SYNTHETIC)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(canary.calls(), REVIEW_CAP);
    assert_eq!(r.resolve.as_ref().unwrap().calls as usize, REVIEW_CAP);
    assert_eq!(r.threads.len(), 25);
    assert!(r.threads.iter().all(|t| !rows_hold_spans(t)));
    let path = r.threads[0].path.clone();
    assert_eq!(
        review_notes(&r, "highlight-unavailable"),
        [format!("{path} LEFT"), format!("{path} RIGHT")]
    );
    let plain: Vec<String> = r.threads[0].rows.iter().map(|r| text(&r.html)).collect();
    let want: Vec<String> = resolved("r5-one-line")
        .thread
        .rows
        .iter()
        .map(|r| text(&r.html))
        .collect();
    assert_eq!(plain, want);
}

#[test]
fn a_review_that_passes_the_check_and_still_outgrows_the_cap_returns_nothing() {
    let run = || {
        let canary = Canary::new(Spans::Always);
        canary.new_review(SYNTHETIC, "");
        canary.add_comments(SYNTHETIC, 9_000_000_000, 25);
        *canary.file_pages.borrow_mut() = Some(padded(7, 150));
        let err = refused_review(&canary, SYNTHETIC);
        let page2 = format!("{API}/repos/{CANARY}/pulls/14/files?per_page=100&page=2");
        assert!(canary.sent(&pull_url()));
        assert!(!canary.sent(&page2));
        assert!(err.to_string().contains(&page2), "{err}");
        (err.to_string(), canary.calls())
    };
    let first = run();
    assert!(
        first.0.starts_with("request-budget-exceeded: "),
        "{}",
        first.0
    );
    assert_eq!(first.1, 4);
    assert_eq!(run(), first);
}

#[test]
fn the_second_comment_failing_placement_names_its_own_id_and_code() {
    let canary = Canary::new(Spans::Always);
    let (first, second) = (4796317830u64, 4796318036u64);
    canary.edit_comment(second, |c| c["line"] = json!(900));
    let err = refused_review(&canary, MIXED);
    assert_eq!(err.code(), "review-outdated", "{err}");
    let message = err.to_string();
    assert!(message.contains(&format!("comment {second} ")), "{message}");
    assert!(message.contains("(line-outside-diff)"), "{message}");
    assert!(!message.contains(&first.to_string()), "{message}");
}

#[test]
fn a_moved_head_draws_each_review_from_its_original_commit() {
    for &id in &CANARY_REVIEWS {
        let canary = Canary::new(Spans::Always);
        canary.pull.borrow_mut()["head"]["sha"] = json!("1".repeat(40));
        let got = by_review_link(&canary, &review_link(id)).unwrap_or_else(|e| panic!("{id}: {e}"));
        let want = resolved_review(&PULL_14, id);
        assert_eq!(got.threads, want.threads, "{id}");
        let mut paths: Vec<String> = want.threads.iter().map(|t| t.path.clone()).collect();
        paths.sort();
        paths.dedup();
        assert_eq!(review_notes(&got, "thread-state-unknown"), paths, "{id}");
        assert!(
            !canary.sent(&format!(
                "{API}/repos/{CANARY}/pulls/14/files?per_page=100&page=1"
            )),
            "{id}"
        );
    }

    let canary = Canary::new(Spans::Always);
    canary.pull.borrow_mut()["head"]["sha"] = json!("1".repeat(40));
    let ids: Vec<u64> = serde_json::from_slice::<Vec<Value>>(&read("links/pull-14-comments.json"))
        .unwrap()
        .into_iter()
        .filter(|c| c["pull_request_review_id"] == json!(MIXED))
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    let states: Vec<_> = ids.iter().map(|&c| (c, c == ids[0], c == ids[0])).collect();
    *canary.threads.borrow_mut() = Some(threads_answer(&states));
    let got = by_review_link(&canary, &review_link(MIXED)).unwrap_or_else(|e| panic!("{e}"));
    let want = by_review_link(&Canary::new(Spans::Always), &review_link(MIXED)).unwrap();
    assert_eq!(got.threads[0].path, want.threads[0].path);
    assert_eq!(
        (
            got.threads[0].label,
            got.threads[0].collapsed,
            got.threads[0].rows.len()
        ),
        (Some(ThreadLabel::Resolved), true, 0)
    );
    assert_eq!(got.threads[1..], want.threads[1..]);
    assert!(review_notes(&got, "thread-state-unknown").is_empty());
}

#[test]
fn an_empty_review_on_an_older_commit_names_the_review() {
    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "");
    let base = canary.base.clone();
    canary.edit_review(SYNTHETIC, |r| r["commit_id"] = json!(base));
    let err = refused_review(&canary, SYNTHETIC);
    assert_eq!(err.code(), "review-outdated", "{err}");
    let message = err.to_string();
    assert!(
        message.contains(&format!("review {SYNTHETIC} ")),
        "{message}"
    );
    assert!(!message.contains("comment"), "{message}");
}

#[test]
fn a_posted_review_with_a_body_and_no_comments_draws_on_an_older_commit() {
    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "A body.");
    let base = canary.base.clone();
    canary.edit_review(SYNTHETIC, |r| r["commit_id"] = json!(base));
    let r = by_review_link(&canary, &review_link(SYNTHETIC)).unwrap_or_else(|e| panic!("{e}"));
    assert!(r.threads.is_empty());
    assert_eq!(r.body.unwrap().html, "<p>A body.</p>");
    assert!(!canary.sent(&format!(
        "{API}/repos/{CANARY}/pulls/14/files?per_page=100&page=1"
    )));

    let spec = json!({
        "repo": CANARY,
        "pr": 14,
        "commit_id": base,
        "event": "COMMENT",
        "body": "A body.",
        "comments": [],
        "preview": { "login": "stickerdaniel", "author_association": "OWNER" }
    });
    let spec = AnySpec::parse(spec.to_string().as_bytes()).unwrap();
    let err = resolve_any(&spec, &canary, &NoCache, &FixedClock).unwrap_err();
    assert_eq!(err.code(), "stale-commit", "{err}");
}

#[test]
fn a_posted_review_with_a_blank_body_on_an_older_commit_stays_outdated() {
    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, " \t\n ");
    let base = canary.base.clone();
    canary.edit_review(SYNTHETIC, |r| r["commit_id"] = json!(base));
    let err = by_review_link(&canary, &review_link(SYNTHETIC)).unwrap_err();
    assert_eq!(err.code(), "review-outdated", "{err}");
}

#[test]
fn a_posted_review_with_a_body_on_the_head_still_checks_the_changed_files() {
    let canary = Canary::new(Spans::Always);
    canary.new_review(SYNTHETIC, "A body.");
    let r = by_review_link(&canary, &review_link(SYNTHETIC)).unwrap_or_else(|e| panic!("{e}"));
    assert!(r.threads.is_empty());
    assert!(canary.sent(&format!(
        "{API}/repos/{CANARY}/pulls/14/files?per_page=100&page=1"
    )));
}

#[test]
fn an_outdated_comment_names_its_exact_id() {
    let review = 6151527002u64;
    let id = comment_id(&fixture("r5-multi-line"));
    let canary = Canary::new(Spans::Always);
    canary.edit_comment(id, |c| {
        c["line"] = json!(900);
        c["start_line"] = Value::Null;
        c["start_side"] = Value::Null;
    });
    let err = refused_review(&canary, review);
    assert_eq!(err.code(), "review-outdated", "{err}");
    let message = err.to_string();
    assert!(message.contains(&format!("comment {id} ")), "{message}");
    assert!(message.contains("(line-outside-diff)"), "{message}");
    assert_eq!(canary.calls(), 4);
}

#[test]
fn a_reply_or_a_dismissed_review_is_refused() {
    let canary = Canary::new(Spans::Always);
    let id = comment_id(&fixture("r5-one-line"));
    canary.edit_comment(id, |c| c["in_reply_to_id"] = json!(4767159000u64));
    let err = refused_review(&canary, 6151527002);
    assert_eq!(err.code(), "reply-unsupported", "{err}");
    assert!(err.to_string().contains(&id.to_string()), "{err}");
    assert_eq!(canary.calls(), 2);

    type Edit = fn(&mut Value);
    let pending: [(&str, Edit); 3] = [
        ("DISMISSED", |_| {}),
        ("PENDING", |r| {
            r.as_object_mut().unwrap().remove("submitted_at");
        }),
        ("PENDING", |r| r["submitted_at"] = Value::Null),
    ];
    for (state, edit) in pending {
        let canary = Canary::new(Spans::Always);
        canary.edit_review(6151527002, |r| {
            r["state"] = json!(state);
            edit(r);
        });
        let err = refused_review(&canary, 6151527002);
        assert_eq!(err.code(), "url-unsupported", "{state}: {err}");
        assert!(err.to_string().contains(state), "{err}");
        assert_eq!(canary.calls(), 1, "{state}");
    }
    for (state, event) in [
        ("APPROVED", Event::Approve),
        ("CHANGES_REQUESTED", Event::RequestChanges),
    ] {
        let canary = Canary::new(Spans::Always);
        canary.edit_review(MIXED, |r| r["state"] = json!(state));
        let r = by_review_link(&canary, &review_link(MIXED)).unwrap();
        assert_eq!(r.event, event, "{state}");
    }
}

#[test]
fn a_review_of_another_repository_or_a_renamed_one() {
    let other = "octocat/Hello-World";
    let canary = Canary::new(Spans::Always);
    let mut repo = json_file("api/repo.json");
    repo["full_name"] = json!(other);
    canary.repos.borrow_mut().insert(other.to_string(), repo);
    let err = by_review_link(
        &canary,
        &format!("https://github.com/{other}/pull/14#pullrequestreview-{MIXED}"),
    )
    .unwrap_err();
    assert_eq!(err.code(), "link-mismatch", "{err}");
    assert_eq!(canary.calls(), 2);

    let canary = Canary::new(Spans::Always);
    let err = by_review_link(
        &canary,
        &format!("https://github.com/{CANARY}/pull/15#pullrequestreview-{MIXED}"),
    )
    .unwrap_err();
    assert_eq!(err.code(), "link-mismatch", "{err}");
    assert_eq!(canary.calls(), 1);

    let canary = Canary::new(Spans::Always);
    canary
        .repos
        .borrow_mut()
        .insert(OLD_NAME.to_string(), json_file("api/repo.json"));
    let r = by_review_link(
        &canary,
        &format!("https://github.com/{OLD_NAME}/pull/14#pullrequestreview-6151527002"),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(review_notes(&r, "repository-renamed"), [CANARY]);
    assert_eq!(r.threads, resolved_review(&PULL_14, 6151527002).threads);
    assert_eq!(r.resolve.unwrap().calls, 19);
}

#[test]
fn github_answers_on_the_review_classify_before_the_next_request() {
    let url = format!("{API}/repos/{CANARY}/pulls/14/reviews/{MIXED}");
    let canary = Canary::new(Spans::Always);
    let err = refused_review(&canary, SYNTHETIC);
    assert_eq!(err.code(), "not-found-or-private", "{err}");
    assert_eq!(canary.calls(), 1);

    let canary = Canary::new(Spans::Always);
    let limited = Rate {
        remaining: Some(0),
        reset: None,
        retry_after: None,
    };
    canary
        .statuses
        .borrow_mut()
        .insert(url.clone(), (403, limited));
    let err = refused_review(&canary, MIXED);
    assert_eq!(err.code(), "rate-limited", "{err}");
    assert_eq!(canary.calls(), 1);

    for (remaining, refused) in [(2, true), (3, false)] {
        let canary = Canary::new(Spans::Always);
        canary.rate.set(Rate {
            remaining: Some(remaining),
            reset: None,
            retry_after: None,
        });
        let result = by_review_link(&canary, &review_link(MIXED));
        assert_eq!(
            result.as_ref().err().map(|e| e.code()),
            refused.then_some("rate-limited"),
            "remaining {remaining}"
        );
        if refused {
            assert_eq!(canary.calls(), 1);
        }
    }
}

#[test]
fn a_ghost_review_reserves_no_avatar_call() {
    for (count, refused) in [(26, false), (27, true)] {
        let canary = Canary::new(Spans::Always);
        canary.new_review(SYNTHETIC, "");
        canary.edit_review(SYNTHETIC, |r| r["user"] = Value::Null);
        canary.add_comments(SYNTHETIC, 9_000_000_000, count);
        let result = by_review_link(&canary, &review_link(SYNTHETIC));
        assert!(canary.calls() <= REVIEW_CAP, "{count}");
        if refused {
            let err = result.unwrap_err();
            assert_eq!(err.code(), "request-budget-exceeded", "{err}");
            assert_eq!(canary.calls(), 2);
            continue;
        }
        let r = result.unwrap_or_else(|e| panic!("{count}: {e}"));
        assert_eq!(canary.calls(), REVIEW_CAP);
        assert_eq!(
            (r.author.login.as_str(), &r.author.avatar),
            ("ghost", &None)
        );
        assert_eq!(r.threads.len(), count as usize);
        let json = Resolved::Review(r).to_json();
        assert!(Resolved::parse(json.as_bytes()).is_ok(), "{json}");
    }
}

#[test]
fn unreviewed_markup_in_the_highlighter_answer_becomes_a_loss_note() {
    let f = fixture("r3-multi-line-py");
    let wrapped = |html: &str| {
        html.replace(
            "<pre class=\"notranslate\">",
            "<pre class=\"notranslate\"><div class=\"newthing\">",
        )
        .replace("</pre>", "</div></pre>")
    };
    let renamed = |html: &str| html.replace("pl-c1", "pl-zz");
    let sibling = |html: &str| format!("{html}\n<p dir=\"auto\"><kbd>Copy</kbd></p>");
    for (name, edit, element) in [
        (
            "wrapper",
            &wrapped as &dyn Fn(&str) -> String,
            "div.newthing",
        ),
        ("class", &renamed, "span.pl-zz"),
        ("sibling", &sibling, "p in #root"),
    ] {
        let mut canary = Canary::new(Spans::Always);
        for html in canary.recorded.values_mut() {
            *html = edit(html);
        }
        let c = resolve_single(&canary, &single_spec(&f, &canary.head)).unwrap();
        let rows = c.thread.rows.iter().map(|r| &r.html);
        let suggested = c.thread.suggestions.iter().flatten().map(|r| &r.html);
        for html in rows.chain(suggested) {
            assert!(!html.contains("<div"), "{name}: {html}");
        }
        assert!(
            notes(&c, "unknown-element").iter().any(|e| e == element),
            "{name}: {:?}",
            warnings(&c)
        );
    }
}

#[test]
fn a_copilot_code_review_comment_warns_that_its_page_parts_are_missing() {
    let f = fixture("r1-one-line");
    let id = comment_id(&f);
    let path = f.comment["path"].as_str().unwrap();
    let canary = |copilot: bool| {
        let canary = Canary::new(Spans::Always);
        canary.edit_comment(id, |c| {
            assert_eq!(c["is_copilot_code_review"], json!(false));
            c["is_copilot_code_review"] = json!(copilot);
        });
        canary
    };
    let review = canary(false).comments.borrow()[&id]["pull_request_review_id"]
        .as_u64()
        .unwrap();
    for (copilot, want) in [(false, vec![]), (true, vec![path.to_string()])] {
        let c = by_link(&canary(copilot), &link_of(id)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(notes(&c, "copilot-suggestion-unsupported"), want, "comment");
        let r = by_review_link(&canary(copilot), &review_link(review))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            review_notes(&r, "copilot-suggestion-unsupported"),
            want,
            "review"
        );
    }
}
