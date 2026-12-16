use sosie_cli::{Error, Status};
use sosie_core::github::Instant;
use sosie_resolve::{Clock, Fetch, FetchError, Method, Rate, Request, Response};
use std::io::{self, Write};
use std::{env, ffi::OsString, fs, path::Path, process::Command};

const VERSION: &str = match option_env!("SOSIE_TEST_VERSION") {
    Some(version) => version,
    None => "9.10.0",
};
const PRIOR: bool = option_env!("SOSIE_TEST_VERSION").is_some();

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

pub fn run(args: Vec<OsString>, stdout: &mut impl Write) -> Result<Status, Error> {
    if args == ["--version"] {
        if env::var_os("SOSIE_TEST_ROOT").is_none() {
            for key in [
                "GH_TOKEN",
                "GITHUB_TOKEN",
                "BASH_ENV",
                "ENV",
                "CURL_HOME",
                "HTTPS_PROXY",
            ] {
                assert!(env::var_os(key).is_none(), "inherited {key}");
            }
        }
        writeln!(stdout, "sosie {VERSION}").unwrap();
        if option_env!("SOSIE_TEST_FAIL").is_some() {
            stdout.flush().unwrap();
            std::process::exit(1);
        }
        return Ok(Status::Done);
    }
    if let (true, Some(command @ ("resolve" | "render"))) =
        (PRIOR, args.first().and_then(|arg| arg.to_str()))
    {
        return Err(Error::Failure {
            subject: command.into(),
            reason: format!("prior fixture image {VERSION}"),
        });
    }
    sosie_cli::run_with(args, &mut io::stdin().lock(), stdout, &Recorded, &Recorded)
}

pub fn local_releases(cmd: &mut Command) {
    let port: u16 = env::var("SOSIE_TEST_PORT").unwrap().parse().unwrap();
    cmd.env(
        "SOSIE_RELEASES_URL",
        format!("http://127.0.0.1:{port}/releases"),
    );
}

pub fn rename(from: impl AsRef<Path>, to: &Path) -> io::Result<()> {
    let from = from.as_ref();
    let fault = env::var("SOSIE_TEST_FAULT").unwrap_or_default();
    if (from.ends_with(Path::new("latest").join(super::EXE)) && !fault.is_empty())
        || (to.ends_with(super::EXE) && fault == "restore")
        || (from.ends_with("original") && fault == "rollback")
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    fs::rename(from, to)
}

pub fn installation(
    root: io::Result<std::path::PathBuf>,
    version: &'static str,
) -> (io::Result<std::path::PathBuf>, &'static str) {
    match env::var_os("SOSIE_TEST_ROOT") {
        Some(path) => (Ok(path.into()), VERSION),
        None => (root, version),
    }
}
