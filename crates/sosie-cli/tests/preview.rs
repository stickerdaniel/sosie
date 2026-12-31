use serde_json::{json, Value};
use sosie_core::github::Instant;
use sosie_resolve::{Clock, Fetch, FetchError, Method, Rate, Request, Response, MAX_SPEC_BYTES};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const API: &str = "https://api.github.com";
const CANARY: &str = "stickerdaniel/sosie-canary";
const AVATAR: &str = "https://avatars.githubusercontent.com/u/63877413?v=4&size=48";
const AVATAR_FILE: &str =
    "avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png";
const BODY: &str = "Say \"hi\" to C:\\temp\\ and `\\n`, then **ship** it.\n";
const COMMENT_LINK: &str =
    "https://github.com/stickerdaniel/sosie-canary/issues/3#issuecomment-7323763965";
const REVIEW_COMMENT_LINK: &str =
    "https://github.com/stickerdaniel/sosie-canary/pull/14#discussion_r4767170773";
const CHILD: &str = "SOSIE_PREVIEW_CHILD";
const TRACE: &str = "SOSIE_PREVIEW_TRACE";
const SEEN: &str = "SOSIE_PREVIEW_SEEN";
const STATUS: &str = "SOSIE_PREVIEW_STATUS";
const DEFAULT_NOW: i64 = 1_796_169_600_000;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(rel: &str) -> Vec<u8> {
    let path = root().join("tests/fixtures/github").join(rel);
    fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn trace(name: &str) -> String {
    let path = root().join(format!("crates/sosie-web/tests/traces/{name}.json"));
    path.to_str().unwrap().to_string()
}

fn base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for c in text.bytes().filter(|&c| c != b'=') {
        acc = acc << 6 | ALPHABET.iter().position(|&a| a == c).unwrap() as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn method(m: Method) -> &'static str {
    match m {
        Method::Get => "GET",
        Method::Post => "POST",
    }
}

fn answer(status: u16, body: Vec<u8>) -> Response {
    Response {
        status,
        body,
        rate: Rate::default(),
    }
}

fn route(request: &Request) -> Result<Response, FetchError> {
    let url = request.url.as_str();
    let file = match request.method {
        Method::Get if url == format!("{API}/repos/{CANARY}") => "api/repo.json",
        Method::Get if url == format!("{API}/repos/{CANARY}/issues/3") => "api/issue-3.json",
        Method::Get if url == format!("{API}/users/stickerdaniel") => "api/user-stickerdaniel.json",
        Method::Get if url == format!("{API}/user") => {
            return Ok(answer(401, fixture("api/user.401.json")))
        }
        Method::Get if url == AVATAR => AVATAR_FILE,
        Method::Post if url == format!("{API}/markdown") => "api/markdown-rust.html",
        Method::Post if url == format!("{API}/graphql") => {
            return Err(FetchError {
                code: "fetch-refused",
                reason: "GraphQL needs a token".to_string(),
            })
        }
        _ => panic!("no recorded answer for {request:?}"),
    };
    Ok(answer(200, fixture(file)))
}

fn replay(
    exchanges: &Value,
    request: &Request,
    body: Option<&str>,
) -> Result<Response, FetchError> {
    let Some(found) = exchanges.as_array().unwrap().iter().find(|e| {
        e["method"] == method(request.method)
            && e["url"] == request.url.as_str()
            && e["accept"] == request.accept.media_type()
            && e["requestBody"].as_str() == body
    }) else {
        return route(request);
    };
    let header = |name: &str| found["headers"][name].as_str().and_then(Rate::header);
    Ok(Response {
        status: found["status"].as_u64().unwrap() as u16,
        body: match found["body"]["text"].as_str() {
            Some(text) => text.as_bytes().to_vec(),
            None => base64(found["body"]["base64"].as_str().unwrap()),
        },
        rate: Rate {
            remaining: header("X-RateLimit-Remaining"),
            reset: header("X-RateLimit-Reset"),
            retry_after: header("Retry-After"),
        },
    })
}

struct Canned {
    exchanges: Option<Value>,
    status: Option<u16>,
    seen: PathBuf,
}

impl Fetch for Canned {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        let body = request
            .body
            .as_deref()
            .map(|b| String::from_utf8(b.to_vec()).unwrap());
        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.seen)
            .unwrap();
        let line = json!({ "method": method(request.method), "url": request.url, "body": body });
        writeln!(log, "{line}").unwrap();
        match (self.status, &self.exchanges) {
            (Some(status), _) => Ok(answer(status, br#"{"message":"Forbidden"}"#.to_vec())),
            (None, Some(exchanges)) => replay(exchanges, request, body.as_deref()),
            (None, None) => route(request),
        }
    }
}

struct Fixed(i64);

impl Clock for Fixed {
    fn now(&self) -> Instant {
        Instant::from_unix_ms(self.0)
    }

    fn millis(&self) -> u64 {
        0
    }
}

fn child() -> ExitCode {
    let recorded = std::env::var_os(TRACE)
        .map(|path| serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap());
    let now = recorded
        .as_ref()
        .map_or(DEFAULT_NOW, |t| t["now"].as_i64().unwrap());
    let fetch = Canned {
        exchanges: recorded.map(|t| t["exchanges"].clone()),
        status: std::env::var(STATUS).ok().map(|s| s.parse().unwrap()),
        seen: std::env::var_os(SEEN).unwrap().into(),
    };
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    sosie_cli::exit(sosie_cli::run_with(
        args,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &fetch,
        &Fixed(now),
    ))
}

struct Run {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
    seen: Vec<Value>,
}

impl Run {
    fn first_line(&self) -> &str {
        self.stderr.lines().next().unwrap_or("")
    }

    fn printed(&self) -> Vec<PathBuf> {
        String::from_utf8(self.stdout.clone())
            .unwrap()
            .lines()
            .map(PathBuf::from)
            .collect()
    }

    fn markdown_texts(&self) -> Vec<String> {
        self.seen
            .iter()
            .filter(|r| r["method"] == "POST")
            .map(|r| {
                let sent: Value = serde_json::from_str(r["body"].as_str().unwrap()).unwrap();
                sent["text"].as_str().unwrap().to_string()
            })
            .collect()
    }
}

struct Case {
    root: PathBuf,
}

impl Case {
    fn new(name: &str) -> Case {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("preview")
            .join(name);
        let _ = fs::remove_dir_all(&root);
        for dir in ["cwd", "tmp", "in"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        Case { root }
    }

    fn cwd(&self) -> PathBuf {
        self.root.join("cwd")
    }

    fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    fn file(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.root.join("in").join(name);
        fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_string()
    }

    fn run(&self, args: &[&str], stdin: &[u8], env: &[(&str, &str)]) -> Run {
        let seen = self.root.join("seen.jsonl");
        let _ = fs::remove_file(&seen);
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(args)
            .current_dir(self.cwd())
            .env(CHILD, "1")
            .env(SEEN, &seen)
            .env_remove(TRACE)
            .env_remove(STATUS);
        for var in ["TMPDIR", "TMP", "TEMP"] {
            command.env(var, self.tmp());
        }
        for (name, value) in env {
            command.env(name, value);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        let out = child.wait_with_output().unwrap();
        Run {
            code: out.status.code(),
            stdout: out.stdout,
            stderr: String::from_utf8(out.stderr).unwrap(),
            seen: fs::read_to_string(&seen)
                .unwrap_or_default()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect(),
        }
    }

    fn pipeline(&self, input: &str, env: &[(&str, &str)], flags: &[&str]) -> (Run, Run) {
        let resolved = self.run(&["resolve", input, "-"], b"", env);
        assert_eq!(
            resolved.code,
            Some(0),
            "resolve {input}: {}",
            resolved.stderr
        );
        let mut args = vec!["render", "-", "piped"];
        args.extend(flags);
        let rendered = self.run(&args, &resolved.stdout, &[]);
        (resolved, rendered)
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn same_path(printed: &Path, expected: &Path) {
    assert!(printed.is_absolute(), "{} is relative", printed.display());
    assert_eq!(
        fs::canonicalize(printed).unwrap(),
        fs::canonicalize(expected).unwrap()
    );
}

fn assert_parity(label: &str, case: &Case, resolved: &Run, rendered: &Run, preview: &Run) {
    assert_eq!(preview.code, rendered.code, "{label}: {}", preview.stderr);
    assert_eq!(preview.stderr, rendered.stderr, "{label}: stderr");
    let lines: Vec<&str> = preview.stderr.lines().collect();
    let mut unique = lines.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), lines.len(), "{label}: a warning repeats");
    assert_eq!(preview.seen, resolved.seen, "{label}: requests");
    let printed = preview.printed();
    assert_eq!(printed.len(), 2, "{label}: {printed:?}");
    for (theme, path) in ["light", "dark"].iter().zip(&printed) {
        assert!(path.is_absolute(), "{label}: {}", path.display());
        let piped = case.cwd().join(format!("piped-{theme}.webp"));
        assert!(
            fs::read(path).unwrap() == fs::read(piped).unwrap(),
            "{label}: {theme} image differs"
        );
    }
}

fn comment_matches_resolve_and_render() {
    let case = Case::new("comment");
    let body = case.file("body.md", BODY.as_bytes());
    let loss = "sosie: warning: author-association-unknown: badge (loss, resolve)";
    for association in [None, Some("MEMBER")] {
        let mut spec = json!({ "repo": CANARY, "issue": 3, "body": BODY, "preview": { "login": "stickerdaniel" } });
        let mut args = vec![
            "preview",
            &body,
            "--repo",
            CANARY,
            "--issue",
            "3",
            "--login",
            "stickerdaniel",
        ];
        if let Some(role) = association {
            spec["preview"]["author_association"] = role.into();
            args.extend(["--author-association", role]);
        }
        let spec = case.file("spec.json", spec.to_string().as_bytes());
        for fallback in [&[][..], &["--allow-fallback"]] {
            let label = format!("comment {association:?} {fallback:?}");
            let (resolved, rendered) = case.pipeline(&spec, &[], fallback);
            let preview = case.run(&[&args[..], fallback].concat(), b"", &[]);
            assert_parity(&label, &case, &resolved, &rendered, &preview);
            assert_eq!(preview.markdown_texts(), [BODY], "{label}");
            let simplified = association.is_none() && fallback.is_empty();
            assert_eq!(
                preview.code,
                Some(if simplified { 3 } else { 0 }),
                "{label}"
            );
            let warned = preview.stderr.lines().filter(|l| *l == loss).count();
            assert_eq!(warned, usize::from(association.is_none()), "{label}");
        }
    }
}

fn other_inputs_match_resolve_and_render() {
    let case = Case::new("inputs");
    let body = case.file("body.md", BODY.as_bytes());
    let bare = case.file(
        "bare.json",
        json!({ "repo": CANARY, "body": BODY })
            .to_string()
            .as_bytes(),
    );
    let (resolved, rendered) = case.pipeline(&bare, &[], &[]);
    for (input, stdin) in [(body.as_str(), &b""[..]), ("-", BODY.as_bytes())] {
        let preview = case.run(&["preview", input, "--repo", CANARY], stdin, &[]);
        assert_parity(
            &format!("bare {input}"),
            &case,
            &resolved,
            &rendered,
            &preview,
        );
        assert_eq!(preview.code, Some(0), "{}", preview.stderr);
        assert_eq!(preview.stderr, "");
        assert_eq!(preview.markdown_texts(), [BODY]);
    }

    let review: Value =
        serde_json::from_slice(&fs::read(root().join("examples/review/spec.json")).unwrap())
            .unwrap();
    let mut single = review["comments"][0].clone();
    for field in ["repo", "pr", "commit_id", "preview"] {
        single[field] = review[field].clone();
    }
    let review = case.file("review.json", review.to_string().as_bytes());
    let single = case.file("single.json", single.to_string().as_bytes());
    for (label, input, recorded) in [
        ("review", review.as_str(), "review-spec"),
        ("review comment", single.as_str(), "review-spec"),
        ("comment link", COMMENT_LINK, "issue-comment"),
        (
            "review comment link",
            REVIEW_COMMENT_LINK,
            "review-comment-file",
        ),
    ] {
        let env = [(TRACE, trace(recorded))];
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (resolved, rendered) = case.pipeline(input, &env, &[]);
        let preview = case.run(&["preview", input], b"", &env);
        assert_parity(label, &case, &resolved, &rendered, &preview);
    }
}

fn wrong_input_exits_2_before_any_fetch() {
    let case = Case::new("refusals");
    let body = case.file("body.md", BODY.as_bytes());
    let latin1 = case.file("latin1.md", b"caf\xe9\n");
    let spec = case.file(
        "spec.json",
        json!({ "repo": CANARY, "body": BODY })
            .to_string()
            .as_bytes(),
    );
    let latin1_line = format!("sosie: {latin1}: invalid-input: the Markdown body is not UTF-8");
    let large = case.file("large.md", &[b'a'; 400_000]);
    let large_line = format!(
        "sosie: {large}: file-too-large: the text of 400000 bytes exceeds the 399999 bytes that GitHub's Markdown API reads"
    );
    let no_repo =
        format!("sosie: {body}: invalid-input: repo \"canary\" is not of the form owner/name");
    let climbs =
        "sosie: --file: needs a path in the repository without .., backslash and control character";
    let in_file = ["preview", &body, "--repo", CANARY, "--file", "docs/a.md"];
    for (args, first) in [
        (
            vec![
                "preview",
                &body,
                "--repo",
                CANARY,
                "--issue",
                "3",
                "--author-association",
                "owner",
            ],
            "sosie: --author-association: needs OWNER, MEMBER, COLLABORATOR, CONTRIBUTOR or NONE",
        ),
        (
            vec!["preview", &spec, "--issue", "3"],
            "sosie: --issue: needs --repo",
        ),
        (
            vec!["preview", &spec, "--login", "octocat"],
            "sosie: --login: needs --repo",
        ),
        (
            vec!["preview", &spec, "--author-association", "MEMBER"],
            "sosie: --author-association: needs --repo",
        ),
        (
            vec!["preview", &spec, "--ref", "dev"],
            "sosie: --ref: needs a link to a file",
        ),
        (
            vec!["preview", COMMENT_LINK, "--ref", "dev"],
            "sosie: --ref: needs a link to a file",
        ),
        (
            vec!["preview", &body, "--repo", CANARY, "--ref", "dev"],
            "sosie: --ref: needs --file or a link to a file",
        ),
        (
            vec!["preview", &body, "--repo", CANARY, "--local-image", "a.png"],
            "sosie: --local-image: needs --file",
        ),
        (
            vec![
                "preview",
                &body,
                "--repo",
                CANARY,
                "--file",
                "a.md",
                "--local-image",
                "none.png",
            ],
            "sosie: \"none.png\": is no file",
        ),
        (
            vec!["preview", &body, "--file", "README.md"],
            "sosie: --file: needs --repo",
        ),
        (
            vec!["preview", COMMENT_LINK, "--file", "README.md"],
            "sosie: --file: needs --repo",
        ),
        (
            [&in_file[..], &["--issue", "3"]].concat(),
            "sosie: --issue: draws a comment, and --file draws a file",
        ),
        (
            [&in_file[..], &["--login", "octocat"]].concat(),
            "sosie: --login: draws a comment, and --file draws a file",
        ),
        (
            [&in_file[..], &["--author-association", "MEMBER"]].concat(),
            "sosie: --author-association: draws a comment, and --file draws a file",
        ),
        (
            [&in_file[..], &["--ref", ""]].concat(),
            "sosie: --ref: needs a branch, a tag or a commit",
        ),
        (
            [&in_file[..], &["--file", "docs/../../a.md"]].concat(),
            climbs,
        ),
        ([&in_file[..], &["--file", "docs\\a.md"]].concat(), climbs),
        ([&in_file[..], &["--file", ""]].concat(), climbs),
        (
            vec!["preview", &latin1, "--repo", CANARY, "--file", "a.md"],
            latin1_line.as_str(),
        ),
        (
            vec!["preview", &body, "--repo", "canary", "--file", "a.md"],
            no_repo.as_str(),
        ),
        (
            vec!["preview", &large, "--repo", CANARY, "--file", "a.md"],
            large_line.as_str(),
        ),
        (
            vec!["resolve", &spec, "-", "--ref", "dev"],
            "sosie: --ref: needs a link to a file",
        ),
        (
            vec!["preview", &latin1, "--repo", CANARY],
            latin1_line.as_str(),
        ),
        (
            vec![
                "preview", &body, "--repo", CANARY, "--issue", "3", "--dpr", "5",
            ],
            "sosie: --dpr: dpr-out-of-range: dpr 5 is outside 1 to 4",
        ),
        (
            vec!["preview", &spec, "--width", "199"],
            "sosie: --width: width-out-of-range: width 199 px is outside 200 to 2000 px",
        ),
        (
            vec!["preview", &spec, "--font-scale", "3"],
            "sosie: --font-scale: font-scale-out-of-range: font scale 3 is outside 0.5 to 2",
        ),
    ] {
        let run = case.run(&args, b"", &[]);
        assert_eq!(run.code, Some(2), "{args:?}: {}", run.stderr);
        assert_eq!(run.first_line(), first, "{args:?}");
        assert!(run.seen.is_empty(), "{args:?}: {:?}", run.seen);
        assert!(run.stdout.is_empty(), "{args:?}");
        assert!(names(&case.tmp()).is_empty(), "{args:?}");
    }
}

fn the_size_limit_equals_the_spec_path() {
    let case = Case::new("size");
    let head = "\"Quoted\" and \\back\\slashed\\ ";
    let spec_of = |body: &str| json!({ "repo": CANARY, "body": body }).to_string();
    let pad = MAX_SPEC_BYTES - spec_of(&format!("{head}\n")).len();
    for extra in [0, 1] {
        let body = format!("{head}{}\n", "a".repeat(pad + extra));
        let spec = spec_of(&body);
        assert_eq!(spec.len(), MAX_SPEC_BYTES + extra);
        let body = case.file("body.md", body.as_bytes());
        let spec = case.file("spec.json", spec.as_bytes());
        let resolved = case.run(&["resolve", &spec, "-"], b"", &[]);
        let preview = case.run(
            &["preview", &body, "--repo", CANARY, "--out", "big"],
            b"",
            &[],
        );
        if extra == 0 {
            assert_eq!(resolved.code, Some(0), "{}", resolved.stderr);
            assert_eq!(preview.code, Some(0), "{}", preview.stderr);
            continue;
        }
        for run in [&resolved, &preview] {
            assert_eq!(run.code, Some(2), "{}", run.stderr);
            assert!(
                run.first_line().contains(": input-too-large: "),
                "{}",
                run.stderr
            );
            assert!(run.seen.is_empty());
        }
    }
}

fn each_run_reserves_a_new_private_directory() {
    let case = Case::new("auto");
    let body = case.file("body.md", BODY.as_bytes());
    let args = [
        "preview",
        &body,
        "--repo",
        CANARY,
        "--issue",
        "3",
        "--login",
        "stickerdaniel",
        "--author-association",
        "MEMBER",
    ];
    let wrote = |run: &Run, dir: &Path| {
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        let printed = run.printed();
        assert_eq!(printed.len(), 2);
        for (theme, path) in ["light", "dark"].iter().zip(&printed) {
            same_path(path, &dir.join(format!("draft-{theme}.webp")));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "{}: mode {mode:o}", dir.display());
        }
    };
    for n in [1, 2] {
        wrote(
            &case.run(&args, b"", &[]),
            &case.tmp().join(format!("sosie-preview-{n}")),
        );
    }
    assert!(names(&case.cwd()).is_empty(), "{:?}", names(&case.cwd()));
    assert_eq!(names(&case.tmp()), ["sosie-preview-1", "sosie-preview-2"]);

    let failed = case.run(&args, b"", &[(STATUS, "403")]);
    assert_eq!(failed.code, Some(1), "{}", failed.stderr);
    assert!(
        failed.first_line().contains("HTTP 403"),
        "{}",
        failed.stderr
    );
    assert!(!failed.seen.is_empty());
    assert_eq!(names(&case.tmp()), ["sosie-preview-1", "sosie-preview-2"]);

    let taken = Case::new("taken");
    fs::write(taken.tmp().join("sosie-preview-1"), "a file").unwrap();
    fs::create_dir(taken.tmp().join("sosie-preview-2")).unwrap();
    fs::write(taken.tmp().join("sosie-preview-2").join("kept"), "").unwrap();
    wrote(
        &taken.run(&args, b"", &[]),
        &taken.tmp().join("sosie-preview-3"),
    );
    assert_eq!(
        fs::read(taken.tmp().join("sosie-preview-1")).unwrap(),
        b"a file"
    );
    assert_eq!(names(&taken.tmp().join("sosie-preview-2")), ["kept"]);
}

fn a_tokenless_comment_asks_for_login_and_leaves_no_directory() {
    let case = Case::new("login");
    let body = case.file("body.md", BODY.as_bytes());
    let run = case.run(
        &["preview", &body, "--repo", CANARY, "--issue", "3"],
        b"",
        &[],
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    assert_eq!(
        run.first_line(),
        format!(
            "sosie: {body}: login-required: set GH_TOKEN or --login to name the comment's author"
        )
    );
    assert!(names(&case.tmp()).is_empty(), "{:?}", names(&case.tmp()));
}

fn out_writes_like_render() {
    let case = Case::new("out");
    let body = case.file("body.md", BODY.as_bytes());
    let spec = case.file(
        "spec.json",
        json!({ "repo": CANARY, "body": BODY })
            .to_string()
            .as_bytes(),
    );
    let (resolved, rendered) = case.pipeline(&spec, &[], &[]);
    assert_eq!(rendered.code, Some(0), "{}", rendered.stderr);
    for _ in 0..2 {
        let run = case.run(
            &["preview", &body, "--repo", CANARY, "--out", "draft"],
            b"",
            &[],
        );
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        let printed = run.printed();
        assert_eq!(printed.len(), 2);
        for (theme, path) in ["light", "dark"].iter().zip(&printed) {
            same_path(path, &case.cwd().join(format!("draft-{theme}.webp")));
            assert!(
                fs::read(path).unwrap()
                    == fs::read(case.cwd().join(format!("piped-{theme}.webp"))).unwrap(),
                "{theme}"
            );
        }
    }
    fs::create_dir(case.cwd().join("dir-light.webp")).unwrap();
    let preview = case.run(
        &["preview", &body, "--repo", CANARY, "--out", "dir"],
        b"",
        &[],
    );
    let render = case.run(&["render", "-", "dir"], &resolved.stdout, &[]);
    for run in [&preview, &render] {
        assert_eq!(run.code, Some(1), "{}", run.stderr);
        assert!(
            run.first_line()
                .ends_with("dir-light.webp: exists and is not a regular file"),
            "{}",
            run.stderr
        );
    }
    assert!(names(&case.tmp()).is_empty(), "{:?}", names(&case.tmp()));
}

fn png_width(path: &Path) -> u32 {
    let bytes = fs::read(path).unwrap();
    u32::from_be_bytes(bytes[16..20].try_into().unwrap())
}

fn a_file_draft_is_838_px_wide_without_a_width() {
    let case = Case::new("file");
    let body = case.file("body.md", BODY.as_bytes());
    let base = ["--repo", CANARY, "--file", "docs/a.md", "--format", "png"];
    for (input, stdin, flags, width) in [
        (body.as_str(), &b""[..], &[][..], 1676),
        ("-", BODY.as_bytes(), &["--ref", "dev"], 1676),
        (&body, b"", &["--width", "500"], 1000),
    ] {
        let run = case.run(
            &[&["preview", input][..], &base, flags].concat(),
            stdin,
            &[],
        );
        assert_eq!(run.code, Some(0), "{flags:?}: {}", run.stderr);
        assert_eq!(run.stderr, "", "{flags:?}");
        for path in run.printed() {
            assert_eq!(png_width(&path), width, "{flags:?}");
        }
        let asked: Vec<_> = run
            .seen
            .iter()
            .map(|r| (r["method"].as_str().unwrap(), r["url"].as_str().unwrap()))
            .collect();
        let repo = format!("{API}/repos/{CANARY}");
        let markdown = format!("{API}/markdown");
        assert_eq!(asked, [("GET", repo.as_str()), ("POST", &markdown)]);
        let sent: Value = serde_json::from_str(run.seen[1]["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            sent,
            json!({ "text": BODY, "mode": "markdown", "context": CANARY })
        );
    }
}

fn a_file_draft_draws_the_images_of_the_disk() {
    let case = Case::new("local");
    let sent = json!({ "text": BODY, "mode": "markdown", "context": CANARY });
    let pushed = format!("{API}/repos/{CANARY}/contents/docs/img/a.png?ref=dev");
    let trace = json!({ "now": DEFAULT_NOW, "exchanges": [{
        "method": "POST",
        "url": format!("{API}/markdown"),
        "accept": "application/vnd.github+json",
        "requestBody": sent.to_string(),
        "status": 200,
        "headers": {},
        "body": { "text": "<p><a target=\"_blank\" rel=\"noopener noreferrer\" href=\"img/a.png\"><img src=\"img/a.png\" alt=\"A\" style=\"max-width: 100%;\"></a></p>" },
    }, {
        "method": "GET",
        "url": pushed,
        "accept": "application/vnd.github.raw+json",
        "status": 404,
        "headers": {},
        "body": { "text": "{}" },
    }] });
    let trace = case.file("trace.json", trace.to_string().as_bytes());
    let body = case.file("body.md", BODY.as_bytes());
    let tree = case.root.join("in");
    let image = tree.join("docs/img/a.png");
    fs::create_dir_all(image.parent().unwrap()).unwrap();
    let card = "media/c99f7efe6f3babb7552a6772e514452b678d3f82d9f49230e0940802e92817b5.png";
    fs::write(&image, fixture(card)).unwrap();
    let remote = format!("https://github.com/{CANARY}.git");
    for args in [
        &["init", "-q"][..],
        &["remote", "add", "origin", &remote],
        &["add", "docs/img/a.png"],
    ] {
        let git = Command::new("git").current_dir(&tree).args(args).status();
        assert!(git.unwrap().success(), "{args:?}");
    }
    let image = image.to_str().unwrap();
    let run = |input: &str, flags: &[&str]| {
        let base = ["preview", input, "--repo", CANARY, "--file", "docs/a.md"];
        case.run(
            &[&base, flags].concat(),
            BODY.as_bytes(),
            &[(TRACE, &trace)],
        )
    };
    for (input, flags) in [
        (body.as_str(), &[][..]),
        (&body, &["--ref", "dev", "--local-image", image]),
        ("-", &["--local-image", image]),
    ] {
        let run = run(input, flags);
        assert_eq!(run.code, Some(0), "{flags:?}: {}", run.stderr);
        assert_eq!(
            run.stderr, "sosie: local image: \"docs/img/a.png\"\n",
            "{flags:?}"
        );
        assert_eq!(run.seen.len(), 2, "{flags:?}");
    }
    let run = run(&body, &["--ref", "dev"]);
    assert!(!run.stderr.contains("local"), "{}", run.stderr);
    assert_eq!(run.seen.len(), 3);
    assert_eq!(run.seen[2]["url"], pushed.as_str());
}

fn a_linked_file_is_as_wide_as_its_draft() {
    let case = Case::new("link");
    let file: Value = serde_json::from_slice(&fixture("files/files-CHANGELOG.md.json")).unwrap();
    let recorded = json!({ "now": DEFAULT_NOW, "exchanges": [{
        "method": "GET",
        "url": format!("{API}/repos/{CANARY}/contents/files/CHANGELOG.md?ref=main"),
        "accept": "application/vnd.github.html+json",
        "requestBody": null,
        "status": 200,
        "headers": {},
        "body": { "text": file["answer"] },
    }] });
    let file_trace = case.file("trace.json", recorded.to_string().as_bytes());
    let file_link = format!("https://github.com/{CANARY}/blob/main/files/CHANGELOG.md");
    let comment_trace = trace("issue-comment");
    for (link, recorded, flags, width) in [
        (file_link.as_str(), &file_trace, &[][..], 1676),
        (&file_link, &file_trace, &["--width", "800"], 1600),
        (COMMENT_LINK, &comment_trace, &[], 980),
    ] {
        let run = case.run(
            &[&["preview", link, "--format", "png"][..], flags].concat(),
            b"",
            &[(TRACE, recorded)],
        );
        assert_eq!(run.code, Some(0), "{link} {flags:?}: {}", run.stderr);
        for path in run.printed() {
            assert_eq!(png_width(&path), width, "{link} {flags:?}");
        }
    }
}

fn defaults_equal_the_stated_values() {
    let case = Case::new("defaults");
    let body = case.file("body.md", BODY.as_bytes());
    let base = ["preview", &body, "--repo", CANARY, "--out"];
    let stated = [
        "--width",
        "800",
        "--dpr",
        "2",
        "--font-scale",
        "1",
        "--format",
        "webp",
    ];
    for (prefix, flags) in [("plain", &[][..]), ("stated", &stated[..])] {
        let run = case.run(&[&base[..], &[prefix], flags].concat(), b"", &[]);
        assert_eq!(run.code, Some(0), "{prefix}: {}", run.stderr);
    }
    for theme in ["light", "dark"] {
        assert!(
            fs::read(case.cwd().join(format!("plain-{theme}.webp"))).unwrap()
                == fs::read(case.cwd().join(format!("stated-{theme}.webp"))).unwrap(),
            "{theme}"
        );
    }
}

fn a_draft_too_tall_for_webp_is_png_where_the_old_webp_was() {
    let case = Case::new("tall");
    let body = case.file("body.md", BODY.as_bytes());
    let args = |out: &'static [&str]| [&["preview", &body, "--repo", CANARY][..], out].concat();
    let short = case.run(&args(&["--out", "draft"]), b"", &[]);
    assert_eq!(names(&case.cwd()), ["draft-dark.webp", "draft-light.webp"]);
    let sent = short.seen.iter().find(|r| r["method"] == "POST").unwrap();
    let trace = json!({ "now": DEFAULT_NOW, "exchanges": [{
        "method": "POST",
        "url": sent["url"],
        "accept": "application/vnd.github+json",
        "requestBody": sent["body"],
        "status": 200,
        "headers": {},
        "body": { "text": "<p>tall</p>".repeat(400) },
    }] });
    let trace = case.file("trace.json", trace.to_string().as_bytes());
    let auto = case.tmp().join("sosie-preview-1");
    for (out, dir) in [(&["--out", "draft"][..], case.cwd()), (&[], auto)] {
        let run = case.run(&args(out), b"", &[(TRACE, &trace)]);
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert!(
            run.first_line()
                .starts_with("sosie: warning: too-tall-for-webp: "),
            "{}",
            run.stderr
        );
        assert_eq!(names(&dir), ["draft-dark.png", "draft-light.png"]);
        let printed = run.printed();
        assert_eq!(printed.len(), 2);
        for (theme, path) in ["light", "dark"].iter().zip(&printed) {
            same_path(path, &dir.join(format!("draft-{theme}.png")));
        }
    }
}

fn main() -> ExitCode {
    if std::env::var_os(CHILD).is_some() {
        return child();
    }
    let tests: [(&str, fn()); 12] = [
        ("comment", comment_matches_resolve_and_render),
        ("inputs", other_inputs_match_resolve_and_render),
        ("refusals", wrong_input_exits_2_before_any_fetch),
        ("size", the_size_limit_equals_the_spec_path),
        ("auto", each_run_reserves_a_new_private_directory),
        (
            "login",
            a_tokenless_comment_asks_for_login_and_leaves_no_directory,
        ),
        ("out", out_writes_like_render),
        ("file", a_file_draft_is_838_px_wide_without_a_width),
        ("local", a_file_draft_draws_the_images_of_the_disk),
        ("link", a_linked_file_is_as_wide_as_its_draft),
        ("defaults", defaults_equal_the_stated_values),
        (
            "tall",
            a_draft_too_tall_for_webp_is_png_where_the_old_webp_was,
        ),
    ];
    let only = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    for (name, test) in tests {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            test();
            println!("preview: {name} ok");
        }
    }
    ExitCode::SUCCESS
}
