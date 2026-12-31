use serde_json::Value;
use sosie_core::github::Instant;
use sosie_resolve::{
    resolve_url, Accept, Clock, Fetch, FetchError, Method, NoCache, Rate, Request, ResolveError,
    Resolved, Response, Target,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const API: &str = "https://api.github.com";
pub const CANARY: &str = "stickerdaniel/sosie-canary";
pub const CLOCK: &str = "2026-12-02T00:00:00Z";
pub const NOW: u64 = 1_796_169_600;
pub const AVATAR: &str = "https://avatars.githubusercontent.com/u/63877413?u=2e7697d3e83360e057d55dab2eef43cbd7b0cc15&v=4&size=48";
pub const AVATAR_FILE: &str =
    "avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png";
pub const ISSUE_COMMENT: u64 = 7323763965;
pub const PULL_COMMENT: u64 = 7323950088;
pub const REVIEW_COMMENT: u64 = 4767159577;

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn read(rel: &str) -> Vec<u8> {
    let path = root().join(rel);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn json(rel: &str) -> Value {
    serde_json::from_slice(&read(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

pub fn recorded(name: &str) -> Vec<u8> {
    read(&format!("tests/fixtures/github/{name}"))
}

pub fn answer(status: u16, body: Vec<u8>, rate: Rate) -> Response {
    Response { status, body, rate }
}

pub fn ok(body: Vec<u8>) -> Response {
    answer(200, body, Rate::default())
}

pub fn get(url: impl Into<String>, accept: Accept) -> Request {
    Request {
        method: Method::Get,
        url: url.into(),
        body: None,
        accept,
    }
}

pub fn comment_url(repo: &str, id: u64) -> String {
    format!("{API}/repos/{repo}/issues/comments/{id}")
}

pub fn issue_url(repo: &str, n: u64) -> String {
    format!("{API}/repos/{repo}/issues/{n}")
}

pub const REPO: &str = "https://api.github.com/repos/stickerdaniel/sosie-canary";

pub fn named(repo: &str) -> Response {
    ok(format!(r#"{{"full_name":"{repo}"}}"#).into_bytes())
}

pub struct Answers {
    pub known: BTreeMap<String, Response>,
    pub seen: RefCell<Vec<Request>>,
}

impl Answers {
    pub fn new<const N: usize>(known: [(&str, Response); N]) -> Answers {
        Answers {
            known: known.map(|(url, r)| (url.to_string(), r)).into(),
            seen: RefCell::default(),
        }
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

pub struct Recorded {
    pub answers: RefCell<Vec<(Request, Response)>>,
    pub seen: RefCell<Vec<Request>>,
}

impl Recorded {
    pub fn new(answers: Vec<(Request, Response)>) -> Self {
        Recorded {
            answers: RefCell::new(answers),
            seen: RefCell::new(Vec::new()),
        }
    }

    pub fn calls(&self) -> usize {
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

pub struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Instant {
        Instant::parse(CLOCK).unwrap()
    }

    fn millis(&self) -> u64 {
        0
    }
}

pub fn link(url: &str, fetch: &Recorded) -> Result<Resolved, ResolveError> {
    resolve_url(&Target::parse(url)?, fetch, &NoCache, &FixedClock)
}

pub fn canary_comment(id: u64, issue: u64) -> Vec<(Request, Response)> {
    let page = recorded(&format!("links/issue-{issue}.json"));
    let pull = serde_json::from_slice::<Value>(&page)
        .unwrap()
        .get("pull_request")
        .is_some();
    let mut answers = vec![
        (
            get(comment_url(CANARY, id), Accept::Html),
            ok(recorded(&format!("links/comment-{id}.json"))),
        ),
        (get(issue_url(CANARY, issue), Accept::Html), ok(page)),
    ];
    if !pull {
        answers.push((get(AVATAR, Accept::Any), ok(recorded(AVATAR_FILE))));
    }
    answers
}

pub fn reply() -> Recorded {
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
