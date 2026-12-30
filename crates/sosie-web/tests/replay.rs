use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::Value;
use sosie_core::github::Instant;
use sosie_resolve::{
    resolve_any, resolve_url, Accept, AnySpec, Clock, Fetch, FetchError, Method, NoCache, Rate,
    Request, Response, Target,
};
use sosie_web::replay::{Input, Refusal, Replay, Step};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn traces() -> PathBuf {
    root().join("crates/sosie-web/tests/traces")
}

struct Trace {
    name: String,
    input: Value,
    now: u64,
    exchanges: Vec<(Request, Response)>,
    expected: String,
}

fn body(v: &Value) -> Vec<u8> {
    match (&v["text"], &v["base64"], &v["filler"]) {
        (Value::String(t), _, _) => t.as_bytes().to_vec(),
        (_, Value::String(b), _) => STANDARD.decode(b).unwrap(),
        (_, _, Value::Number(n)) => {
            let n = n.as_u64().unwrap() as usize;
            format!("\"{}\"", "x".repeat(n - 2)).into_bytes()
        }
        _ => panic!("unknown body {v}"),
    }
}

fn exchange(e: &Value) -> (Request, Response) {
    let header = |name: &str| e["headers"][name].as_str().and_then(Rate::header);
    (
        Request {
            method: match e["method"].as_str().unwrap() {
                "GET" => Method::Get,
                "POST" => Method::Post,
                other => panic!("method {other}"),
            },
            url: e["url"].as_str().unwrap().to_string(),
            body: e["requestBody"].as_str().map(|b| b.as_bytes().to_vec()),
            accept: [Accept::Json, Accept::Html, Accept::Any]
                .into_iter()
                .find(|a| a.media_type() == e["accept"])
                .unwrap(),
        },
        Response {
            status: e["status"].as_u64().unwrap() as u16,
            body: body(&e["body"]),
            rate: Rate {
                remaining: header("X-RateLimit-Remaining"),
                reset: header("X-RateLimit-Reset"),
                retry_after: header("Retry-After"),
            },
        },
    )
}

fn load(path: &Path) -> Trace {
    let name = path
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_suffix(".json")
        .unwrap()
        .to_string();
    let file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let expected = ["resolved", "error"]
        .iter()
        .find_map(|kind| std::fs::read_to_string(traces().join(format!("{name}.{kind}.json"))).ok())
        .unwrap_or_else(|| panic!("{name}: no resolved or error file"));
    Trace {
        input: file["input"].clone(),
        now: file["now"].as_u64().unwrap(),
        exchanges: file["exchanges"]
            .as_array()
            .unwrap()
            .iter()
            .map(exchange)
            .collect(),
        expected,
        name,
    }
}

fn all() -> Vec<Trace> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(traces())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_str().unwrap();
            n.ends_with(".json") && n.split('.').count() == 2
        })
        .collect();
    names.sort();
    names.iter().map(|p| load(p)).collect()
}

struct Strict(RefCell<Vec<(Request, Response)>>);

impl Fetch for Strict {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        if refused(request) {
            return Err(FetchError {
                code: "fetch-refused",
                reason: "POST is outside the allowlist".to_string(),
            });
        }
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

fn refused(request: &Request) -> bool {
    request.method == Method::Post && request.url.ends_with("/graphql")
}

struct Fixed(u64);

impl Clock for Fixed {
    fn now(&self) -> Instant {
        Instant::from_unix_ms(self.0 as i64)
    }

    fn millis(&self) -> u64 {
        0
    }
}

fn spec_bytes(t: &Trace) -> Vec<u8> {
    std::fs::read(root().join(t.input["spec"].as_str().unwrap())).unwrap()
}

fn oracle(t: &Trace) -> Option<String> {
    let fetch = Strict(RefCell::new(t.exchanges.clone()));
    let clock = Fixed(t.now);
    let result = if let Some(link) = t.input["link"].as_str() {
        Target::parse(link).and_then(|target| resolve_url(&target, &fetch, &NoCache, &clock))
    } else if t.input["spec"].is_string() {
        AnySpec::parse(&spec_bytes(t)).and_then(|spec| resolve_any(&spec, &fetch, &NoCache, &clock))
    } else {
        return None;
    };
    assert!(fetch.0.borrow().is_empty(), "{}: unread exchanges", t.name);
    Some(match result {
        Ok(resolved) => resolved.to_json(),
        Err(e) => Refusal::of(&e, t.now).fields_json(),
    })
}

fn replay(t: &Trace) -> Replay {
    if let Some(link) = t.input["link"].as_str() {
        Replay::link(link, t.now).unwrap()
    } else if t.input["spec"].is_string() {
        Replay::spec(&spec_bytes(t), t.now).unwrap()
    } else {
        Replay::new(
            Input::Calls(t.input["calls"].as_u64().unwrap() as u32),
            t.now,
        )
    }
}

fn replayed(t: &Trace) -> (Vec<Request>, String) {
    let mut replay = replay(t);
    let mut sent = Vec::new();
    let out = loop {
        match replay.step() {
            Ok(Step::Need(request)) if refused(&request) => {
                replay
                    .fail("fetch-refused", "POST is outside the allowlist".into(), 0)
                    .unwrap();
            }
            Ok(Step::Need(request)) => {
                let Some((_, response)) = t.exchanges.get(sent.len()) else {
                    panic!("{}: request past the trace: {request:?}", t.name)
                };
                sent.push(request);
                replay.answer(response.clone(), 0).unwrap();
            }
            Ok(Step::Done(json)) => break json,
            Err(refusal) => break refusal.fields_json(),
        }
    };
    (sent, out)
}

#[test]
fn every_trace_replays_its_requests_in_order_to_the_output_of_its_native_oracle() {
    let traces = all();
    assert_eq!(traces.len(), 28);
    for t in &traces {
        if let Some(native) = oracle(t) {
            assert_eq!(native, t.expected, "{}: native oracle", t.name);
        }
        let (sent, out) = replayed(t);
        let want: Vec<&Request> = t.exchanges.iter().map(|(q, _)| q).collect();
        assert_eq!(sent.iter().collect::<Vec<_>>(), want, "{}", t.name);
        assert_eq!(out, t.expected, "{}: replay", t.name);
    }
}

#[test]
fn a_failure_ends_the_link_with_its_code_and_unknown_codes_become_fetch_failed() {
    for (code, want) in [
        ("fetch-timeout", "fetch-timeout"),
        ("response-too-large", "response-too-large"),
        ("budget-exceeded", "budget-exceeded"),
        ("fetch-refused", "fetch-refused"),
        ("TypeError", "fetch-failed"),
    ] {
        let mut r = Replay::link("https://github.com/o/r/issues/1", 0).unwrap();
        assert!(matches!(r.step(), Ok(Step::Need(_))));
        r.fail(code, "it failed".to_string(), 5).unwrap();
        let refusal = r.step().err().unwrap();
        assert_eq!(refusal.code, want);
        assert_eq!(
            (refusal.wait_seconds, refusal.remaining, refusal.reset),
            (None, None, None)
        );
    }
}

#[test]
fn an_answer_without_an_open_request_is_refused() {
    let mut r = Replay::new(Input::Calls(1), 0);
    let ok = Response {
        status: 200,
        body: b"{}".to_vec(),
        rate: Rate::default(),
    };
    assert_eq!(r.answer(ok.clone(), 0).unwrap_err().code, "replay-order");
    assert!(matches!(r.step(), Ok(Step::Need(_))));
    assert!(matches!(r.step(), Ok(Step::Need(_))));
    r.answer(ok.clone(), 0).unwrap();
    assert_eq!(r.answer(ok, 0).unwrap_err().code, "replay-order");
}

#[test]
fn resolve_ms_is_the_ms_of_the_last_answer() {
    let t = all()
        .into_iter()
        .find(|t| t.name == "issue-comment")
        .unwrap();
    let mut r = replay(&t);
    let mut i = 0;
    let out = loop {
        match r.step().unwrap() {
            Step::Need(_) => {
                r.answer(t.exchanges[i].1.clone(), 50 * (i as u64 + 1))
                    .unwrap();
                i += 1;
            }
            Step::Done(json) => break json,
        }
    };
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["resolve"]["ms"], 150);
}

#[test]
fn a_rate_limited_refusal_carries_the_wait_the_remaining_calls_and_the_reset() {
    let t = all()
        .into_iter()
        .find(|t| t.name == "review-comment-remaining-3")
        .unwrap();
    let (_, out) = replayed(&t);
    let reset = t.now / 1000 + 3600;
    assert_eq!(
        out,
        format!(
            "{{\"code\":\"rate-limited\",\"waitSeconds\":3600,\"remaining\":3,\"reset\":{reset}}}"
        )
    );
}

#[test]
fn the_browser_requests_no_image_of_a_linked_comment_and_shows_no_signature() {
    let mut t = all()
        .into_iter()
        .find(|t| t.name == "issue-comment")
        .unwrap();
    let signed =
        "https://private-user-images.githubusercontent.com/1/2-a.png?jwt=eyJ.synthetic.token";
    let attachment =
        "https://github.com/user-attachments/assets/c36722df-b112-4b14-80e3-cd91ded8331b";
    let image = format!(
        r#"<p><a href="{signed}"><img src="{signed}" alt="a"></a><picture><img src="{attachment}" alt="b"></picture></p>"#
    );
    let mut injected = 0;
    for (_, response) in &mut t.exchanges {
        let Ok(mut v) = serde_json::from_slice::<Value>(&response.body) else {
            continue;
        };
        if let Some(Value::String(html)) = v.get_mut("body_html") {
            html.push_str(&image);
            response.body = serde_json::to_vec(&v).unwrap();
            injected += 1;
        }
    }
    assert!(injected >= 1);
    let (sent, out) = replayed(&t);
    assert_eq!(sent.len(), t.exchanges.len(), "no image request");
    assert!(!out.contains("eyJ.synthetic.token"), "{out}");
    assert!(out.contains("https://private-user-images.githubusercontent.com/1/2-a.png"));
    assert!(out.contains(attachment));
}

fn outdated(name: &str) -> (String, u64, Vec<(Request, Response)>, Value) {
    let dir = root().join("tests/fixtures/github/links/outdated");
    let file: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{name}.json"))).unwrap()).unwrap();
    let resolved: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{name}.resolved.json"))).unwrap())
            .unwrap();
    (
        file["input"]["link"].as_str().unwrap().to_string(),
        file["now"].as_u64().unwrap(),
        file["exchanges"]
            .as_array()
            .unwrap()
            .iter()
            .map(exchange)
            .collect(),
        resolved,
    )
}

#[test]
fn a_thread_state_lookup_the_browser_refuses_draws_open_threads_with_the_warning() {
    for name in [
        "a-review",
        "b-comment",
        "b-resolved-anonymous",
        "head-replies",
        "head-replies-anonymous",
    ] {
        let (link, now, exchanges, native) = outdated(name);
        let mut r = Replay::link(&link, now).unwrap();
        let mut tape = exchanges.iter();
        let out = loop {
            match r.step() {
                Ok(Step::Need(request)) => {
                    let (want, response) = tape.next().unwrap();
                    assert_eq!(&request, want, "{name}");
                    if request.url.ends_with("/graphql") {
                        r.fail("fetch-refused", "POST is outside the allowlist".into(), 0)
                            .unwrap();
                    } else {
                        r.answer(response.clone(), 0).unwrap();
                    }
                }
                Ok(Step::Done(json)) => break serde_json::from_str::<Value>(&json).unwrap(),
                Err(refusal) => panic!("{name}: {}", refusal.fields_json()),
            }
        };
        assert!(tape.next().is_none(), "{name}");
        let warned: Vec<&str> = out["resolve"]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|w| w["code"] == "thread-state-unknown")
            .map(|w| w["element"].as_str().unwrap())
            .collect();
        let threads = out["threads"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![out["thread"].clone()]);
        let mut paths: Vec<&str> = threads
            .iter()
            .map(|t| t["path"].as_str().unwrap())
            .collect();
        paths.dedup();
        assert_eq!(warned, paths, "{name}");
        assert!(
            threads.iter().all(|t| t.get("collapsed").is_none()),
            "{name}"
        );
        if name.ends_with("-anonymous") {
            let mut sent = native.clone();
            sent["resolve"]["calls"] = (native["resolve"]["calls"].as_u64().unwrap() - 1).into();
            assert_eq!(out, sent, "{name}");
        } else {
            let mut native = native.clone();
            for t in native["threads"].as_array_mut().into_iter().flatten() {
                t.as_object_mut().unwrap().remove("edited");
            }
            assert_eq!(out["threads"], native["threads"], "{name}");
            assert_eq!(out["thread"], native["thread"], "{name}");
        }
    }
}

#[test]
fn every_outdated_link_replays_to_its_native_output() {
    for name in [
        "a-review",
        "b-resolved",
        "b-mixed",
        "b-comment",
        "b-resolved-anonymous",
        "current-moved",
        "head-resolved",
        "head-resolved-comment",
        "head-replies",
        "head-replies-anonymous",
        "head-moved-down",
        "head-moved-up",
        "head-same-line",
        "head-same-line-added",
    ] {
        let (link, now, exchanges, native) = outdated(name);
        let mut r = Replay::link(&link, now).unwrap();
        let mut tape = exchanges.iter();
        let out = loop {
            match r.step() {
                Ok(Step::Need(request)) => {
                    let (want, response) = tape.next().unwrap();
                    assert_eq!(&request, want, "{name}");
                    r.answer(response.clone(), 0).unwrap();
                }
                Ok(Step::Done(json)) => break serde_json::from_str::<Value>(&json).unwrap(),
                Err(refusal) => panic!("{name}: {}", refusal.fields_json()),
            }
        };
        assert!(tape.next().is_none(), "{name}");
        assert_eq!(out, native, "{name}");
    }
}
