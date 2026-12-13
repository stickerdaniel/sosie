#![forbid(unsafe_code)]

#[path = "../../src/main.rs"]
mod standalone;

use sosie_core::github::Instant;
use sosie_resolve::{Clock, Fetch, FetchError, Method, Rate, Request, Response};
use std::process::{Command, ExitCode};

struct Recorded;

impl Fetch for Recorded {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        let body = match (request.method, request.url.as_str()) {
            (Method::Get, "https://api.github.com/repos/stickerdaniel/sosie-canary") => {
                include_bytes!("../../../../tests/fixtures/github/api/repo.json").to_vec()
            }
            (Method::Post, "https://api.github.com/markdown") => {
                include_bytes!("../../../../tests/fixtures/github/api/markdown-rust.html").to_vec()
            }
            other => panic!("unexpected network request: {other:?}"),
        };
        Ok(Response {
            status: 200,
            body,
            rate: Rate::default(),
        })
    }
}

impl Clock for Recorded {
    fn now(&self) -> Instant {
        Instant::parse("2026-12-02T00:00:00Z").unwrap()
    }
    fn millis(&self) -> u64 {
        0
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args == ["--version"] {
        if std::env::var_os("SOSIE_INSTALL_DIR").is_some() {
            for key in [
                "GH_TOKEN",
                "GITHUB_TOKEN",
                "BASH_ENV",
                "ENV",
                "CURL_HOME",
                "HTTPS_PROXY",
            ] {
                assert!(std::env::var_os(key).is_none(), "inherited {key}");
            }
        }
        println!(
            "sosie {}",
            option_env!("SOSIE_TEST_VERSION").unwrap_or("9.10.0")
        );
        return if option_env!("SOSIE_TEST_FAIL").is_some() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        };
    }
    if std::env::var_os("SOSIE_TEST_ROOT").is_some() {
        if args.first().is_some_and(|arg| arg == "resolve") {
            return sosie_cli::exit(sosie_cli::run_with(
                args,
                &mut std::io::stdin().lock(),
                &mut std::io::stdout().lock(),
                &Recorded,
                &Recorded,
            ));
        }
        return standalone::main();
    }
    let python = if cfg!(windows) { "python" } else { "python3" };
    let status = Command::new(python)
        .arg("tests/update/verify.py")
        .arg(std::env::current_exe().unwrap())
        .arg(env!("CARGO_BIN_EXE_sosie"))
        .arg(env!("CARGO_TARGET_TMPDIR"))
        .env("CARGO", env!("CARGO"))
        .status()
        .unwrap();
    assert!(status.success());
    ExitCode::SUCCESS
}
