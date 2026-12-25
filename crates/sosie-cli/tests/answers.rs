use serde_json::{json, Value};
use sosie_core::github::Instant;
use sosie_resolve::{
    Clock, Fetch, FetchError, FileTarget, NoCache, Rate, Request, Response, Target,
};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;

const API: &str = "https://api.github.com";
const CANARY: &str = "stickerdaniel/sosie-canary";
const NOW: u64 = 1_796_169_600;
const SPEC: &str = r#"{"repo":"stickerdaniel/sosie-canary","issue":3,"body":"Hi","preview":{"login":"stickerdaniel"}}"#;
const LINK: &str = "https://github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965";

struct Answering(u16, Rate, &'static str);

impl Fetch for Answering {
    fn fetch(&self, _: &Request) -> Result<Response, FetchError> {
        Ok(Response {
            status: self.0,
            body: format!(r#"{{"message":"{}"}}"#, self.2).into_bytes(),
            rate: self.1,
        })
    }
}

struct Fixed;

impl Clock for Fixed {
    fn now(&self) -> Instant {
        Instant::parse("2026-12-02T00:00:00Z").unwrap()
    }

    fn millis(&self) -> u64 {
        0
    }
}

fn run(source: &str, stdin: &str, fetch: &dyn Fetch) -> (u8, String) {
    let args = ["resolve", source, "-"].map(OsString::from);
    let err = sosie_cli::run_with(args, &mut stdin.as_bytes(), &mut Vec::new(), fetch, &Fixed)
        .unwrap_err();
    (err.exit_code(), err.to_string())
}

#[test]
fn spec_and_link_input_answer_the_same_github_status_side_by_side() {
    let rate = |remaining, reset, retry_after| Rate {
        remaining,
        reset,
        retry_after,
    };
    let issue = format!("{API}/repos/{CANARY}/issues/3");
    let comment = format!("{API}/repos/{CANARY}/issues/comments/7323763965");
    for (status, headers, message, link) in [
        (
            404,
            rate(Some(57), None, None),
            "Not Found",
            format!("not-found-or-private: GitHub answered HTTP 404 for {comment}: private, deleted or missing"),
        ),
        (
            403,
            rate(Some(57), None, None),
            "Resource not accessible by integration",
            format!("forbidden: GitHub answered HTTP 403 for {comment}"),
        ),
        (
            403,
            rate(Some(0), Some(NOW + 1200), None),
            "API rate limit exceeded for 203.0.113.7.",
            format!("rate-limited: GitHub allows 0 more API calls from this address before its limit resets in 1200 s, too few for {comment}; GH_TOKEN raises the limit"),
        ),
        (
            403,
            rate(Some(57), None, Some(30)),
            "You have exceeded a secondary rate limit.",
            format!("rate-limited-secondary: GitHub's secondary rate limit refused {comment}; retry in 30 s"),
        ),
        (
            429,
            Rate::default(),
            "Too many requests",
            format!("rate-limited-secondary: GitHub's secondary rate limit refused {comment}; retry in 60 s"),
        ),
    ] {
        let fetch = Answering(status, headers, message);
        assert_eq!(
            run("-", SPEC, &fetch),
            (
                1,
                format!("sosie: stdin: github-status: GitHub answered HTTP {status} for {issue}")
            ),
            "spec {status} {message}"
        );
        assert_eq!(
            run(LINK, "", &fetch),
            (1, format!("sosie: {LINK}: {link}")),
            "link {status} {message}"
        );
    }
}

#[test]
fn an_unsupported_link_is_an_input_error_before_any_request() {
    struct Never;
    impl Fetch for Never {
        fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
            panic!("no request expected: {request:?}")
        }
    }
    for link in [
        "https://github.com/stickerdaniel/sosie-canary/issues/14#pullrequestreview-6151527002",
        "HTTPS://GitHub.com/stickerdaniel/sosie-canary/issues/14#pullrequestreview-6151527002",
        "https://github.com/stickerdaniel/sosie-canary/blob/main/%2e%2e/%2e%2e/%2e%2e/user",
        "https://github.com/stickerdaniel/sosie-canary/tree/main/docs",
    ] {
        let args = ["resolve", link, "-"].map(OsString::from);
        let err =
            sosie_cli::run_with(args, &mut &b""[..], &mut Vec::new(), &Never, &Fixed).unwrap_err();
        assert_eq!(err.exit_code(), 2);
        assert!(
            err.to_string()
                .starts_with(&format!("sosie: {link}: url-unsupported: ")),
            "{err}"
        );
    }
}

#[test]
fn a_file_link_writes_the_library_json_of_the_named_ref() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/github/files");
    let file = std::fs::read(root.join("files-CHANGELOG.md.json")).unwrap();
    let file: Value = serde_json::from_slice(&file).unwrap();
    let repo = format!("{API}/repos/{CANARY}");
    let fetch = Reviewed(HashMap::from([
        (
            repo.clone(),
            json!({ "full_name": CANARY }).to_string().into_bytes(),
        ),
        (
            format!("{repo}/contents/files/CHANGELOG.md?ref=fixtures%2Ffiles"),
            file["answer"].as_str().unwrap().as_bytes().to_vec(),
        ),
    ]));
    let link = format!("https://github.com/{CANARY}/blob/fixtures/files/files/CHANGELOG.md");
    let args = ["resolve", &link, "-", "--ref", "fixtures/files"].map(OsString::from);
    let mut stdout = Vec::new();
    sosie_cli::run_with(args, &mut &b""[..], &mut stdout, &fetch, &Fixed).unwrap();
    let target = FileTarget::parse(&link, Some("fixtures/files"))
        .unwrap()
        .unwrap();
    let library = sosie_resolve::resolve_file(&target, &fetch, &NoCache, &Fixed).unwrap();
    assert_eq!(String::from_utf8(stdout).unwrap(), library.to_json());
    let parsed: Value = serde_json::from_str(&library.to_json()).unwrap();
    assert_eq!(
        (&parsed["kind"], &parsed["page"]),
        (&json!("markdown"), &json!("file"))
    );
}

const REVIEW: u64 = 6147757898;

struct Reviewed(HashMap<String, Vec<u8>>);

impl Reviewed {
    fn new(state: &str) -> Reviewed {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/github");
        let read = |name: &str| std::fs::read(root.join(name)).unwrap();
        let mut review: Value =
            serde_json::from_slice(&read(&format!("links/review-{REVIEW}.json"))).unwrap();
        review["state"] = json!(state);
        let pulls = format!("{API}/repos/{CANARY}/pulls/14");
        Reviewed(HashMap::from([
            (format!("{pulls}/reviews/{REVIEW}"), serde_json::to_vec(&review).unwrap()),
            (format!("{pulls}/comments?per_page=100&page=1"), b"[]".to_vec()),
            (pulls.clone(), read("review/api/pull-14.json")),
            (format!("{pulls}/files?per_page=100&page=1"), b"[]".to_vec()),
            (
                "https://avatars.githubusercontent.com/u/63877413?u=2e7697d3e83360e057d55dab2eef43cbd7b0cc15&v=4&size=48".to_string(),
                read("avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png"),
            ),
        ]))
    }
}

impl Fetch for Reviewed {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        let (status, body) = match self.0.get(&request.url) {
            Some(body) => (200, body.clone()),
            None => (404, br#"{"message":"Not Found"}"#.to_vec()),
        };
        Ok(Response {
            status,
            body,
            rate: Rate::default(),
        })
    }
}

#[test]
fn a_review_link_writes_the_library_json_and_exits_with_its_error_class() {
    let link = format!("https://github.com/{CANARY}/pull/14#pullrequestreview-{REVIEW}");
    let fetch = Reviewed::new("COMMENTED");
    let args = ["resolve", link.as_str(), "-"].map(OsString::from);
    let mut stdout = Vec::new();
    sosie_cli::run_with(args, &mut &b""[..], &mut stdout, &fetch, &Fixed).unwrap();
    let library =
        sosie_resolve::resolve_url(&Target::parse(&link).unwrap(), &fetch, &NoCache, &Fixed)
            .unwrap()
            .to_json();
    assert_eq!(String::from_utf8(stdout).unwrap(), library);
    let parsed: Value = serde_json::from_str(&library).unwrap();
    assert_eq!(parsed["kind"], "review");

    let (code, message) = run(&link, "", &Reviewed::new("DISMISSED"));
    assert_eq!(code, 2);
    assert!(
        message.starts_with(&format!("sosie: {link}: url-unsupported: ")),
        "{message}"
    );

    let missing = format!("https://github.com/{CANARY}/pull/14#pullrequestreview-1");
    let (code, message) = run(&missing, "", &Reviewed::new("COMMENTED"));
    assert_eq!(code, 1);
    assert!(
        message.starts_with(&format!("sosie: {missing}: not-found-or-private: ")),
        "{message}"
    );
}
