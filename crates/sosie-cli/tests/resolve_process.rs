use sosie_core::github::Instant;
use sosie_resolve::{Accept, Clock, Fetch, FetchError, Method, Rate, Request, Response};
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Output, Stdio};

const API: &str = "https://api.github.com";
const CHILD: &str = "SOSIE_RECORDED_CHILD";
const SPEC: &str = r#"{"repo":"stickerdaniel/sosie-canary","body":"```rust\nfn main() {}\n```"}"#;
const LINK: &str = "https://github.com/stickerdaniel/sosie-canary/pull/10#issuecomment-7323950088";

fn fixture(rel: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/github")
        .join(rel);
    fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

struct Recorded;

impl Fetch for Recorded {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        let body = match (request.method, request.url.as_str()) {
            (Method::Get, u) if u == format!("{API}/repos/stickerdaniel/sosie-canary") => {
                fixture("api/repo.json")
            }
            (Method::Post, u) if u == format!("{API}/markdown") => {
                fixture("api/markdown-rust.html")
            }
            (Method::Get, u)
                if request.accept == Accept::Html
                    && u == format!(
                        "{API}/repos/stickerdaniel/sosie-canary/issues/comments/7323950088"
                    ) =>
            {
                fixture("links/comment-7323950088.json")
            }
            (Method::Get, u)
                if request.accept == Accept::Html
                    && u == format!("{API}/repos/stickerdaniel/sosie-canary/issues/10") =>
            {
                fixture("links/issue-10.json")
            }
            other => panic!("no recorded answer for {other:?}"),
        };
        Ok(Response {
            status: 200,
            body,
            rate: Rate::default(),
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

fn child() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    sosie_cli::exit(sosie_cli::run_with(
        args,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &Recorded,
        &Fixed,
    ))
}

fn sosie(args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(args)
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty(), "{args:?}: stderr {:?}", out.stderr);
    out
}

fn main() -> ExitCode {
    if std::env::var_os(CHILD).is_some() {
        return child();
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("resolve-process");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let spec = dir.join("spec.json");
    fs::write(&spec, SPEC).unwrap();
    let target = dir.join("resolved.json");
    let (spec, target) = (spec.to_str().unwrap(), target.to_str().unwrap());

    let to_file = sosie(&["resolve", spec, target], b"");
    assert_eq!(to_file.stdout, format!("{target}\n").into_bytes());
    let written = fs::read(target).unwrap();
    assert_eq!(sosie(&["resolve", spec, "-"], b"").stdout, written);
    assert_eq!(
        sosie(&["resolve", "-", "-"], SPEC.as_bytes()).stdout,
        written
    );

    let resolved: serde_json::Value = serde_json::from_slice(&written).unwrap();
    assert_eq!(resolved["kind"], "markdown");
    assert_eq!(
        resolved["body"]["html"].as_str().unwrap().as_bytes(),
        fixture("api/markdown-rust.html")
    );
    assert_eq!(resolved["resolve"]["calls"], 2);

    let linked: serde_json::Value =
        serde_json::from_slice(&sosie(&["resolve", LINK, "-"], b"").stdout).unwrap();
    let posted: serde_json::Value =
        serde_json::from_slice(&fixture("markdown/m34-rust.json")).unwrap();
    assert_eq!(linked["kind"], "comment");
    assert_eq!(linked["page"], "pull");
    assert_eq!(linked["body"]["html"], posted["bodyHtml"]);
    assert_eq!(linked["body"]["origin"], "posted");
    assert_eq!(linked["resolve"]["calls"], 2);
    println!("resolve_process: file, stdout, stdin and link runs exit 0 with the expected bytes");
    ExitCode::SUCCESS
}
