use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Cmd {
    name: &'static str,
    positionals: &'static [&'static str],
    options: &'static [(&'static str, &'static str)],
}

const COMMANDS: [Cmd; 5] = [
    Cmd {
        name: "chart",
        positionals: &["<metrics.json>", "<out-prefix>"],
        options: &[("--width", "978"), ("--format", "webp")],
    },
    Cmd {
        name: "render",
        positionals: &["<resolved.json>", "<out-prefix>"],
        options: &[
            ("--width", "800"),
            ("--dpr", "2"),
            ("--font-scale", "1"),
            ("--format", "webp"),
            ("--fast", "off"),
        ],
    },
    Cmd {
        name: "explain",
        positionals: &["<resolved.json>"],
        options: &[("--width", "800"), ("--dpr", "2"), ("--font-scale", "1")],
    },
    Cmd {
        name: "resolve",
        positionals: &["<spec.json>", "<resolved.json>"],
        options: &[],
    },
    Cmd {
        name: "preview",
        positionals: &["<input>"],
        options: &[
            ("--width", "800"),
            ("--dpr", "2"),
            ("--font-scale", "1"),
            ("--format", "webp"),
            ("--fast", "off"),
        ],
    },
];

const METRICS: &str = r#"{ "metrics": [{ "name": "Bundle", "unit": "kB", "before": 292.5, "after": 297.2, "lowerIsBetter": true }] }"#;
const MARKDOWN: &str = r#"{"kind":"markdown","body":{"html":"<p>Hello <strong>world</strong></p>","origin":"markdown-endpoint"}}"#;
const COMMENT: &str = r#"{"kind":"comment","page":"pull","author":{"login":"octocat","badges":["Owner"]},"createdAt":"2026-12-01T20:00:00Z","now":"2026-12-02T00:00:00Z","body":{"html":"<p>Hi</p>","origin":"posted"}}"#;
const SPEC: &str = r#"{"repo":"stickerdaniel/sosie-canary","body":"Hello"}"#;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("contract-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (file, text) in [
        ("metrics.json", METRICS),
        ("markdown.json", MARKDOWN),
        ("comment.json", COMMENT),
        ("spec.json", SPEC),
        ("bad.json", "{"),
    ] {
        fs::write(dir.join(file), text).unwrap();
    }
    dir
}

fn sosie(dir: &Path, args: &[&str]) -> Output {
    sosie_with_stdin(dir, args, None)
}

fn sosie_with_stdin(dir: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sosie"))
        .args(args)
        .current_dir(dir)
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run sosie");
    if let Some(text) = stdin {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn first_line(out: &Output) -> String {
    text(&out.stderr).lines().next().unwrap_or("").to_string()
}

fn input_for(cmd: &str) -> &'static str {
    match cmd {
        "chart" => "metrics.json",
        "resolve" | "preview" => "spec.json",
        _ => "markdown.json",
    }
}

fn args_with<'a>(cmd: &'a Cmd, input: &'a str, rest: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![cmd.name, input];
    if cmd.positionals.len() == 2 {
        args.push(if cmd.name == "resolve" {
            "out.json"
        } else {
            "out"
        });
    }
    args.extend(rest);
    args
}

fn fails(out: &Output, code: i32, line: &str, context: &str) {
    assert_eq!(
        out.status.code(),
        Some(code),
        "{context}: {}",
        text(&out.stderr)
    );
    assert_eq!(first_line(out), line, "{context}");
    assert_eq!(text(&out.stdout), "", "{context}: stdout");
}

#[test]
fn global_help_lists_every_command_and_version_prints_the_version() {
    let dir = scratch("global");
    for args in [&["--help"][..], &["-h"], &["help"]] {
        let out = sosie(&dir, args);
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        let help = text(&out.stdout);
        for cmd in &COMMANDS {
            assert!(
                help.lines().any(|l| l.trim_start().starts_with(cmd.name)),
                "{args:?} lists {}",
                cmd.name
            );
        }
        assert_eq!(text(&out.stderr), "");
    }
    for flag in ["--version", "-V"] {
        let out = sosie(&dir, &[flag]);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(
            text(&out.stdout),
            concat!("sosie ", env!("CARGO_PKG_VERSION"), "\n")
        );
    }
    fails(
        &sosie(&dir, &[]),
        2,
        "sosie: command: missing, one of chart, render, explain, resolve, preview, update",
        "no command",
    );
    fails(
        &sosie(&dir, &["bogus"]),
        2,
        "sosie: bogus: unknown command",
        "unknown command",
    );
}

#[test]
fn each_command_help_names_its_positionals_and_options_with_defaults() {
    let dir = scratch("help");
    for cmd in &COMMANDS {
        for args in [vec![cmd.name, "--help"], vec!["help", cmd.name]] {
            let out = sosie(&dir, &args);
            assert_eq!(out.status.code(), Some(0), "{args:?}");
            let help = text(&out.stdout);
            assert!(
                help.starts_with(&format!(
                    "Usage: sosie {} {}",
                    cmd.name,
                    cmd.positionals.join(" ")
                )),
                "{help}"
            );
            for (option, default) in cmd.options {
                let line = help
                    .lines()
                    .find(|l| l.trim_start().starts_with(option))
                    .unwrap_or_else(|| panic!("{} --help names {option}", cmd.name));
                assert!(
                    line.ends_with(&format!("default {default}")),
                    "{}: {line}",
                    cmd.name
                );
            }
            assert!(help.contains("Exit status: 0"), "{}", cmd.name);
        }
    }
}

#[test]
fn usage_errors_exit_2_with_the_subject_and_the_usage() {
    let dir = scratch("usage");
    for cmd in &COMMANDS {
        let input = input_for(cmd.name);
        let out = sosie(&dir, &args_with(cmd, input, &["--bogus"]));
        fails(&out, 2, "sosie: --bogus: unknown option", cmd.name);
        let lines: Vec<String> = text(&out.stderr).lines().map(str::to_string).collect();
        assert_eq!(lines[1], "", "{}", cmd.name);
        assert!(
            lines[2].starts_with(&format!("Usage: sosie {}", cmd.name)),
            "{}",
            lines[2]
        );

        let out = sosie(&dir, &[cmd.name]);
        fails(
            &out,
            2,
            &format!(
                "sosie: {}: needs {}",
                cmd.name,
                cmd.positionals.join(" and ")
            ),
            cmd.name,
        );
    }
    let out = sosie(&dir, &["render", "markdown.json", "out", "--format", "gif"]);
    fails(&out, 2, "sosie: --format: needs webp or png", "format");
    let out = sosie(&dir, &["explain", "markdown.json", "--dpr", "wide"]);
    fails(&out, 2, "sosie: --dpr: needs a number", "dpr");
    let out = sosie(&dir, &["render", "markdown.json", "out", "--fast"]);
    fails(&out, 2, "sosie: --fast: needs --format png", "fast webp");
    let out = sosie(&dir, &["render", "markdown.json", "out", "--fast=on"]);
    fails(&out, 2, "sosie: --fast: takes no value", "fast value");
    let out = sosie(&dir, &["chart", "metrics.json", "out", "--fast"]);
    fails(&out, 2, "sosie: --fast: unknown option", "chart fast");
}

#[test]
fn fast_png_holds_the_same_pixels_in_other_bytes() {
    let dir = scratch("fast");
    for (prefix, flags) in [("small", &[][..]), ("fast", &["--fast"][..])] {
        let mut args = vec!["render", "comment.json", prefix, "--format", "png"];
        args.extend(flags);
        let out = sosie(&dir, &args);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(
            text(&out.stdout),
            format!("{prefix}-light.png\n{prefix}-dark.png\n")
        );
    }
    for theme in ["light", "dark"] {
        let [small, fast] =
            ["small", "fast"].map(|p| fs::read(dir.join(format!("{p}-{theme}.png"))).unwrap());
        assert!(small != fast, "{theme}: --fast wrote the default bytes");
        let pixels = |bytes: &[u8]| {
            sosie_core::decode_image(bytes, &sosie_core::Limits::default())
                .unwrap()
                .premultiplied
        };
        assert!(pixels(&small) == pixels(&fast), "{theme}: pixels differ");
    }
}

#[test]
fn malformed_and_unknown_input_exit_2() {
    let dir = scratch("malformed");
    let eof = "EOF while parsing an object at line 1 column 1";
    for cmd in &COMMANDS {
        let out = sosie(&dir, &args_with(cmd, "bad.json", &[]));
        let reason = if cmd.name == "chart" {
            eof.to_string()
        } else {
            format!("json-syntax: {eof}")
        };
        fails(&out, 2, &format!("sosie: bad.json: {reason}"), cmd.name);
    }
    fs::write(dir.join("readme.json"), r#"{"kind":"readme"}"#).unwrap();
    for name in ["render", "explain"] {
        let cmd = COMMANDS.iter().find(|c| c.name == name).unwrap();
        let out = sosie(&dir, &args_with(cmd, "readme.json", &[]));
        fails(
            &out,
            2,
            r#"sosie: readme.json: unknown-kind: kind "readme" is not one of "markdown", "comment", "review", "review-comment""#,
            name,
        );
    }
    let out = sosie(&dir, &["render", "markdown.json", "out", "--dpr", "9"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(
        first_line(&out).starts_with("sosie: --dpr: "),
        "{}",
        first_line(&out)
    );
}

#[test]
fn an_unreadable_input_and_an_unwritable_output_exit_1() {
    let dir = scratch("io");
    for cmd in &COMMANDS {
        let out = sosie(&dir, &args_with(cmd, "missing.json", &[]));
        fails(
            &out,
            1,
            "sosie: missing.json: No such file or directory (os error 2)",
            cmd.name,
        );
    }
    fs::create_dir(dir.join("out-light.webp")).unwrap();
    for name in ["chart", "render"] {
        let cmd = COMMANDS.iter().find(|c| c.name == name).unwrap();
        let out = sosie(&dir, &args_with(cmd, input_for(name), &[]));
        fails(
            &out,
            1,
            "sosie: out-light.webp: exists and is not a regular file",
            name,
        );
    }
    fs::create_dir(dir.join("out.json")).unwrap();
    let out = sosie(&dir, &["resolve", "spec.json", "out.json"]);
    fails(
        &out,
        1,
        "sosie: out.json: exists and is not a regular file",
        "resolve",
    );
}

#[test]
fn explain_into_a_closed_stdout_exits_1() {
    let dir = scratch("closed");
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let out = Command::new(env!("CARGO_BIN_EXE_sosie"))
        .args(["explain", "markdown.json"])
        .current_dir(&dir)
        .stdout(writer)
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(
        first_line(&out).starts_with("sosie: stdout: "),
        "{}",
        first_line(&out)
    );
}

#[test]
fn stdout_holds_only_the_named_output() {
    let dir = scratch("stdout");
    for (input, prefix) in [("markdown.json", "md"), ("comment.json", "comment")] {
        let out = sosie(&dir, &["render", input, prefix]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(
            text(&out.stdout),
            format!("{prefix}-light.webp\n{prefix}-dark.webp\n")
        );
        let out = sosie(&dir, &["explain", input]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let mut keys: Vec<&str> = report
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            ["clippedLines", "kind", "resolve", "themes", "warnings"]
        );
        assert_eq!(report["resolve"], serde_json::Value::Null);
    }
    let out = sosie(&dir, &["chart", "metrics.json", "bars", "--format", "png"]);
    assert_eq!(text(&out.stdout), "bars-light.png\nbars-dark.png\n");
}

#[test]
fn stdin_gives_the_same_bytes_as_a_file() {
    let dir = scratch("stdin");
    for (cmd, input, text_in) in [
        ("render", "markdown.json", MARKDOWN),
        ("render", "comment.json", COMMENT),
        ("chart", "metrics.json", METRICS),
    ] {
        let from_file = sosie(&dir, &[cmd, input, "file"]);
        let from_stdin = sosie_with_stdin(&dir, &[cmd, "-", "stdin"], Some(text_in));
        assert_eq!(
            from_file.status.code(),
            Some(0),
            "{}",
            text(&from_file.stderr)
        );
        assert_eq!(
            from_stdin.status.code(),
            Some(0),
            "{}",
            text(&from_stdin.stderr)
        );
        for theme in ["light", "dark"] {
            assert!(
                fs::read(dir.join(format!("file-{theme}.webp"))).unwrap()
                    == fs::read(dir.join(format!("stdin-{theme}.webp"))).unwrap(),
                "{cmd} {input} {theme}"
            );
        }
    }
    let from_file = sosie(&dir, &["explain", "comment.json"]);
    let from_stdin = sosie_with_stdin(&dir, &["explain", "-"], Some(COMMENT));
    assert_eq!(from_file.stdout, from_stdin.stdout);
    fails(
        &sosie_with_stdin(&dir, &["resolve", "-", "-"], Some("{")),
        2,
        "sosie: stdin: json-syntax: EOF while parsing an object at line 1 column 1",
        "resolve stdin",
    );
}

#[test]
fn defaults_equal_the_stated_values() {
    let dir = scratch("defaults");
    for cmd in COMMANDS
        .iter()
        .filter(|c| !["resolve", "preview"].contains(&c.name))
    {
        let input = input_for(cmd.name);
        let stated: Vec<&str> = cmd
            .options
            .iter()
            .filter(|(_, d)| *d != "off")
            .flat_map(|(o, d)| [*o, *d])
            .collect();
        let plain = sosie(
            &dir,
            &[cmd.name, input, "plain"][..cmd.positionals.len() + 1],
        );
        let mut args = vec![cmd.name, input];
        if cmd.positionals.len() == 2 {
            args.push("stated");
        }
        args.extend(stated);
        let explicit = sosie(&dir, &args);
        assert_eq!(plain.status.code(), Some(0), "{}", text(&plain.stderr));
        assert_eq!(
            explicit.status.code(),
            Some(0),
            "{}",
            text(&explicit.stderr)
        );
        if cmd.positionals.len() == 1 {
            assert_eq!(plain.stdout, explicit.stdout, "{}", cmd.name);
            continue;
        }
        for theme in ["light", "dark"] {
            assert!(
                fs::read(dir.join(format!("plain-{theme}.webp"))).unwrap()
                    == fs::read(dir.join(format!("stated-{theme}.webp"))).unwrap(),
                "{} {theme}",
                cmd.name
            );
        }
    }
}

fn comment_with(fields: &[(&str, serde_json::Value)]) -> String {
    let mut v: serde_json::Value = serde_json::from_str(COMMENT).unwrap();
    for (field, value) in fields {
        let mut target = &mut v;
        let parts: Vec<&str> = field.split('.').collect();
        for part in &parts[..parts.len() - 1] {
            target = &mut target[*part];
        }
        target[parts[parts.len() - 1]] = value.clone();
    }
    v.to_string()
}

#[test]
fn chart_keeps_single_hyphen_positionals() {
    let dir = scratch("hyphen");
    let out = sosie(
        &dir,
        &["chart", "metrics.json", "-draft", "--format", "png"],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "-draft-light.png\n-draft-dark.png\n");
}

#[test]
fn comment_errors_name_their_code_first() {
    let dir = scratch("codes");
    fails(
        &sosie(&dir, &["render", "comment.json", "out", "--width", "199"]),
        2,
        "sosie: --width: width-out-of-range: width 199 px is outside 200 to 2000 px",
        "width",
    );
    fs::write(
        dir.join("avatar.json"),
        comment_with(&[
            ("page", "issue".into()),
            ("author.avatar", "bm90IGFuIGltYWdl".into()),
        ]),
    )
    .unwrap();
    fails(
        &sosie(&dir, &["explain", "avatar.json"]),
        2,
        "sosie: avatar.json: image-unsupported: the image is neither PNG nor JPEG",
        "avatar",
    );
    fs::write(
        dir.join("time.json"),
        comment_with(&[("createdAt", "2026-12-01T19:57:0\u{e9}Z".into())]),
    )
    .unwrap();
    fails(
        &sosie(&dir, &["explain", "time.json"]),
        2,
        "sosie: time.json: invalid-input: createdAt: \"2026-12-01T19:57:0\u{e9}Z\" is not a UTC time of the form 2026-12-01T19:57:33Z",
        "time",
    );
    fs::write(dir.join("big.json"), vec![b' '; (32 << 20) + 1]).unwrap();
    fails(
        &sosie(&dir, &["explain", "big.json"]),
        2,
        "sosie: big.json: input-too-large: more than 33554432 bytes",
        "size",
    );
}

#[test]
fn explain_reads_the_input_before_the_options_and_render_checks_the_options_first() {
    let dir = scratch("precedence");
    fs::write(
        dir.join("avatar.json"),
        comment_with(&[("page", "issue".into()), ("author.avatar", "!".into())]),
    )
    .unwrap();
    fs::write(
        dir.join("time.json"),
        comment_with(&[("createdAt", "bad".into())]),
    )
    .unwrap();
    for (args, first) in [
        (
            &["explain", "time.json", "--width", "abc"][..],
            "sosie: --width: needs a number",
        ),
        (
            &["explain", "time.json", "--dpr", "5"],
            "sosie: time.json: invalid-input: createdAt:",
        ),
        (
            &[
                "render",
                "comment.json",
                "out",
                "--width",
                "199",
                "--dpr",
                "5",
            ],
            "sosie: --width: width-out-of-range:",
        ),
        (
            &["explain", "avatar.json", "--width", "abc"],
            "sosie: avatar.json: invalid-input: author.avatar:",
        ),
        (
            &["render", "avatar.json", "out", "--width", "abc"],
            "sosie: --width: needs a number",
        ),
    ] {
        let out = sosie(&dir, args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert!(
            first_line(&out).starts_with(first),
            "{args:?}: {}",
            first_line(&out)
        );
        assert_eq!(text(&out.stdout), "", "{args:?}: stdout");
    }
    let images: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".webp") || name.ends_with(".png"))
        .collect();
    assert!(images.is_empty(), "{images:?}");
}

#[test]
fn khmer_thai_and_lao_render_without_diagnostics() {
    let dir = scratch("dictionary-scripts");
    let input = r#"{"kind":"markdown","body":{"origin":"markdown-endpoint","html":"<p>ភាសាខ្មែរ ภาษาไทย ພາສາລາວ</p>"}}"#;
    let out = sosie_with_stdin(
        &dir,
        &["render", "-", "out", "--format", "png"],
        Some(input),
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "");
}

#[test]
fn a_comment_renders_at_the_narrowest_page_width() {
    let dir = scratch("narrow");
    for page in ["issue", "pull"] {
        fs::write(
            dir.join("narrow.json"),
            comment_with(&[("page", page.into())]),
        )
        .unwrap();
        let out = sosie(
            &dir,
            &[
                "render",
                "narrow.json",
                "narrow",
                "--width",
                "200",
                "--allow-fallback",
            ],
        );
        assert_eq!(out.status.code(), Some(0), "{page}: {}", text(&out.stderr));
    }
}

#[test]
fn character_references_load_the_same_fonts_as_literal_text() {
    let dir = scratch("references");
    let body = |html: &str| {
        format!(r#"{{"kind":"markdown","body":{{"html":"{html}","origin":"markdown-endpoint"}}}}"#)
    };
    fs::write(
        dir.join("literal.json"),
        body("<p>\u{65e5}\u{672c} \u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{645}\u{631}\u{62d}\u{628}\u{627} \u{1f680}</p>"),
    )
    .unwrap();
    fs::write(
        dir.join("refs.json"),
        body("<p>&#x65e5;&#x672c; &#x5e9;&#x5dc;&#x5d5;&#x5dd; &#x645;&#x631;&#x62d;&#x628;&#x627; &#x1f680;</p>"),
    )
    .unwrap();
    for (input, prefix) in [("literal.json", "literal"), ("refs.json", "refs")] {
        let out = sosie(&dir, &["render", input, prefix, "--format", "png"]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    }
    for theme in ["light", "dark"] {
        assert!(
            fs::read(dir.join(format!("literal-{theme}.png"))).unwrap()
                == fs::read(dir.join(format!("refs-{theme}.png"))).unwrap(),
            "{theme}"
        );
    }
}

#[test]
fn update_takes_no_arguments_and_only_the_standalone_program_can_run_it() {
    let dir = scratch("update");
    let global = sosie(&dir, &["--help"]);
    assert!(text(&global.stdout)
        .lines()
        .any(|l| l.starts_with("  update ")));
    for args in [["update", "--help"], ["help", "update"], ["update", "-h"]] {
        let out = sosie(&dir, &args);
        assert!(out.status.success());
        assert!(text(&out.stdout).starts_with("Usage: sosie update\n\n"));
        assert!(out.stderr.is_empty());
    }
    fails(
        &sosie(&dir, &["update", "--latest"]),
        2,
        "sosie: --latest: unknown option",
        "update",
    );
    fails(
        &sosie(&dir, &["update", "draft.json"]),
        2,
        "sosie: update: takes no arguments",
        "update",
    );
    let out = sosie(&dir, &["update"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("installer"));
    let e = sosie_cli::run(["update".into()], &mut Vec::new()).unwrap_err();
    assert_eq!(e.exit_code(), 2);
    assert!(e.to_string().contains("standalone"));
}
