use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(rel: &str) -> Value {
    let path = root().join("tests/fixtures/github").join(rel);
    serde_json::from_slice(&fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fallback-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(dir: &Path, args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sosie"))
        .args(args)
        .current_dir(dir)
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run sosie");
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn markdown(html: &str) -> Value {
    json!({ "kind": "markdown", "body": { "html": html, "origin": "markdown-endpoint" } })
}

fn inline_math() -> String {
    fixture("markdown/f07-math-inline.json")["bodyHtml"]
        .as_str()
        .unwrap()
        .to_string()
}

fn write(dir: &Path, name: &str, value: &Value) {
    fs::write(dir.join(name), serde_json::to_vec(value).unwrap()).unwrap();
}

fn render(dir: &Path, input: &Value, extra: &[&str]) -> Output {
    write(dir, "in.json", input);
    let mut args = vec!["render", "in.json", "out"];
    args.extend(extra);
    run(dir, &args, b"")
}

fn explain(dir: &Path, input: &Value) -> Vec<Value> {
    write(dir, "explain.json", input);
    let out = run(dir, &["explain", "explain.json"], b"");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    report["warnings"].as_array().unwrap().clone()
}

fn record(code: &str, element: &str, impact: &str, origin: &str) -> Value {
    json!({ "code": code, "element": element, "impact": impact, "origin": origin })
}

fn stored(records: Vec<Value>) -> Vec<Value> {
    records
        .into_iter()
        .filter(|r| r["origin"] == "resolve")
        .collect()
}

fn losses(records: &[Value]) -> Vec<String> {
    records
        .iter()
        .filter(|r| r["impact"] == "loss")
        .map(|r| {
            format!(
                "{}: {}",
                r["code"].as_str().unwrap(),
                r["element"].as_str().unwrap()
            )
        })
        .collect()
}

#[test]
fn render_exits_3_with_both_images_when_content_was_simplified() {
    let dir = scratch("status");
    let clean = render(
        &dir,
        &markdown("<p dir=\"auto\">Hello <strong>world</strong></p>"),
        &[],
    );
    assert_eq!(clean.status.code(), Some(0), "{}", text(&clean.stderr));
    assert_eq!(text(&clean.stderr), "");

    let lossy = markdown(&inline_math());
    for format in ["png", "webp"] {
        let out = render(&dir, &lossy, &["--format", format]);
        assert_eq!(
            out.status.code(),
            Some(3),
            "{format}: {}",
            text(&out.stderr)
        );
        assert_eq!(
            text(&out.stdout),
            format!("out-light.{format}\nout-dark.{format}\n")
        );
        assert!(
            text(&out.stderr)
                .contains("sosie: warning: unsupported-element: math-renderer (loss, render)\n"),
            "{}",
            text(&out.stderr)
        );
        for theme in ["light", "dark"] {
            let bytes = fs::read(dir.join(format!("out-{theme}.{format}"))).unwrap();
            if format == "png" {
                sosie_core::decode_image(&bytes, &sosie_core::Limits::default())
                    .unwrap_or_else(|e| panic!("{theme}: {e}"));
            } else {
                assert!(
                    bytes.len() > 30 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
                    "{theme}: not a WebP file"
                );
                let size = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
                assert_eq!(size + 8, bytes.len(), "{theme}: RIFF size");
            }
        }
    }

    let piped = run(
        &dir,
        &["render", "-", "piped"],
        &serde_json::to_vec(&lossy).unwrap(),
    );
    assert_eq!(piped.status.code(), Some(3), "{}", text(&piped.stderr));
    assert_eq!(text(&piped.stdout), "piped-light.webp\npiped-dark.webp\n");

    let allowed = render(&dir, &lossy, &["--allow-fallback"]);
    assert_eq!(allowed.status.code(), Some(0), "{}", text(&allowed.stderr));
    assert!(text(&allowed.stderr).contains("unsupported-element: math-renderer (loss, render)"));
}

#[test]
fn render_counts_only_missing_characters_visible_at_the_clip_edge() {
    let dir = scratch("clipped-glyphs");
    for (width, prefix, text_at_edge, expected) in [
        ("373", 50, "ක", None),
        ("374", 50, "කා", Some("Sinhala, 1 character")),
        ("378", 50, "කා", Some("Sinhala, 1 character")),
        ("388", 50, "කා", Some("Sinhala, 2 characters")),
        ("454", 61, "කා", Some("Sinhala, 1 character")),
        ("388", 50, "ก้", None),
        ("373", 50, "&#x1FAEA;", None),
        ("374", 50, "&#x1FAEA;", Some("Common, 1 character")),
        ("388", 50, "🙂\u{200d}🫪", None),
        ("389", 50, "🙂\u{200d}🫪", Some("Common, 1 character")),
        ("374", 50, "🙂", None),
        ("388", 50, "🚲&#x20D0;", None),
        ("389", 50, "🚲&#x20D0;", Some("Inherited, 1 character")),
        ("416", 50, " שלום 🚲&#x20D0; שלום ", None),
        (
            "417",
            50,
            " שלום 🚲&#x20D0; שלום ",
            Some("Inherited, 1 character"),
        ),
        ("416", 50, " שלום 🚲&#x20D0;&#x20D1; שלום ", None),
        (
            "389",
            50,
            "🚲&#x20D0;&#x20D1;",
            Some("Inherited, 1 character"),
        ),
        (
            "396",
            50,
            "🚲&#x20D0;&#x20D1;",
            Some("Inherited, 2 characters"),
        ),
    ] {
        let line = format!(
            "<pre>{}{text_at_edge}{}</pre>",
            "a".repeat(prefix),
            "a".repeat(50)
        );
        let out = render(
            &dir,
            &markdown(&line),
            &["--width", width, "--format", "png"],
        );
        let stderr = text(&out.stderr);
        let status = if expected.is_some() { 3 } else { 0 };
        assert_eq!(out.status.code(), Some(status), "{width}: {stderr}");
        assert!(
            stderr.contains("overflow-clipped: pre"),
            "{width}: {stderr}"
        );
        let missing = stderr
            .lines()
            .filter(|line| line.contains("glyph-missing"))
            .collect::<Vec<_>>();
        let warning =
            expected.map(|s| format!("sosie: warning: glyph-missing: {s} (loss, render)"));
        assert_eq!(missing, warning.as_slice(), "{width}");
    }
}

#[test]
fn render_and_explain_label_only_the_glyph_counts_that_differ_by_theme() {
    let dir = scratch("themed-glyphs");
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
    let mut input = markdown(
        r#"<p>ක</p><themed-picture><picture><source media="(prefers-color-scheme: dark)" srcset="https://example.com/d.png"><img src="https://example.com/l.png" alt="ක"></picture></themed-picture>"#,
    );
    input["media"] = json!({
        "https://example.com/l.png": {"state":"loaded", "bytes":png},
        "https://example.com/d.png": {"state":"unfetched"}
    });
    for (input, expected) in [
        (
            input,
            &["dark: Sinhala, 2 characters", "light: Sinhala, 1 character"][..],
        ),
        (markdown("<p>&#x1FAEA;</p>"), &["Common, 1 character"][..]),
        (
            markdown("<p>🚲&#x20D0;</p>"),
            &["Inherited, 1 character"][..],
        ),
    ] {
        let out = render(&dir, &input, &["--format", "png"]);
        assert_eq!(out.status.code(), Some(3));
        let stderr = text(&out.stderr);
        let warnings: Vec<_> = stderr
            .lines()
            .filter(|line| line.contains("glyph-missing"))
            .collect();
        let records: Vec<_> = explain(&dir, &input)
            .into_iter()
            .filter(|w| w["code"] == "glyph-missing")
            .collect();
        assert_eq!(warnings.len(), expected.len(), "{stderr}");
        assert_eq!(records.len(), expected.len());
        for element in expected {
            let line = format!("sosie: warning: glyph-missing: {element} (loss, render)");
            assert!(warnings.contains(&line.as_str()), "{stderr}");
            assert!(
                records.contains(&record("glyph-missing", element, "loss", "render")),
                "{records:?}"
            );
        }
    }
}

fn tall(light: usize, dark: usize) -> Value {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
    let loaded = json!({ "state": "loaded", "bytes": png });
    let missing = json!({ "state": "unfetched" });
    let picture = |theme: &str, words: usize| {
        format!(
            r#"<themed-picture><picture><source media="(prefers-color-scheme: dark)" srcset="https://example.com/{theme}-dark.png"><img src="https://example.com/{theme}-light.png" alt="{}"></picture></themed-picture>"#,
            "tall ".repeat(words)
        )
    };
    let mut input = markdown(&format!(
        "<p>{}{}</p>",
        picture("light", light),
        picture("dark", dark)
    ));
    input["media"] = json!({
        "https://example.com/light-light.png": missing,
        "https://example.com/light-dark.png": loaded,
        "https://example.com/dark-light.png": loaded,
        "https://example.com/dark-dark.png": missing
    });
    input
}

fn png_height(dir: &Path, theme: &str) -> u32 {
    let png = fs::read(dir.join(format!("out-{theme}.png"))).unwrap();
    u32::from_be_bytes(png[20..24].try_into().unwrap())
}

const NARROW: [&str; 4] = ["--width", "200", "--dpr", "1"];

#[test]
fn a_picture_that_loads_in_one_theme_gives_each_image_its_own_height() {
    let dir = scratch("themed-height");
    for (light, dark) in [(60, 1), (1, 60)] {
        let input = tall(light, dark);
        let args = [&NARROW[..], &["--format", "png"]].concat();
        assert_eq!(render(&dir, &input, &args).status.code(), Some(3));
        let out = run(&dir, &[&["explain", "in.json"][..], &NARROW].concat(), b"");
        let themes = serde_json::from_slice::<Value>(&out.stdout).unwrap()["themes"].take();
        let height = |theme: &str| {
            let height = png_height(&dir, theme);
            assert_eq!(themes[theme]["pixels"][1].as_f64(), Some(f64::from(height)));
            height
        };
        assert_eq!(height("light") > height("dark"), light > dark);
        assert_ne!(height("light"), height("dark"));
    }
}

#[test]
fn of_two_failed_themes_the_error_is_the_first_of_drawing_target_and_encoding() {
    let dir = scratch("themed-errors");
    fs::create_dir(dir.join("taken-dark.webp")).unwrap();
    let drawing = |px: u32| {
        format!("sosie: in.json: output-too-large: output height {px} px exceeds 32768 px; no --dpr fits\n")
    };
    let encoding = |theme: &str| {
        format!("sosie: out-{theme}.webp: WebP allows at most 16383 px per side, the pixmap is 200 by 31500 px; PNG has no such limit\n")
    };
    let taken = "sosie: taken-dark.webp: exists and is not a regular file\n".to_string();
    let webp = &["--format", "webp"][..];
    for (light, dark, prefix, format, code, error) in [
        (13_000, 14_000, "taken", webp, 2, drawing(34_125)),
        (12_000, 13_000, "taken", &[], 2, drawing(34_125)),
        (12_000, 12_000, "taken", webp, 1, taken.clone()),
        (12_000, 12_000, "taken", &[], 1, taken),
        (12_000, 12_000, "out", webp, 1, encoding("light")),
        (1, 12_000, "out", webp, 1, encoding("dark")),
    ] {
        write(&dir, "in.json", &tall(light, dark));
        let args = [&["render", "in.json", prefix][..], &NARROW, format].concat();
        let out = run(&dir, &args, b"");
        assert_eq!(text(&out.stderr), error, "{light} and {dark} words");
        assert_eq!(out.status.code(), Some(code), "{light} and {dark} words");
        assert_eq!(text(&out.stdout), "");
        assert_eq!(names(&dir), ["in.json", "taken-dark.webp"]);
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn five_pictures(light: &str, dark: &str) -> Value {
    let picture = r#"<p><themed-picture><picture><source media="(prefers-color-scheme: dark)" srcset="https://example.com/dark.png"><img src="https://example.com/light.png" alt=""></picture></themed-picture></p>"#;
    let mut input = markdown(&picture.repeat(5));
    input["media"] = json!({
        "https://example.com/light.png": { "state": "loaded", "bytes": light },
        "https://example.com/dark.png": { "state": "loaded", "bytes": dark },
    });
    input
}

const PNG_3500_PX_TALL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAA2sAQAAAADzO5rUAAAAHklEQVR42u3BgQAAAADDoPlTH+ECVQEAAAAAAADPABtYAAHAt98RAAAAAElFTkSuQmCC";
const PNG_10_PX_TALL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAAKAQAAAABdqQnnAAAAC0lEQVR42mNgwAQAABQAAe5aaQkAAAAASUVORK5CYII=";

#[test]
fn a_too_tall_image_names_the_device_pixel_ratio_that_fits_both_themes() {
    let dir = scratch("tall-dpr");
    write(&dir, "in.json", &tall(9_000, 11_000));
    let run_at = |command: &str, dpr: &str| {
        let mut args = vec![command, "in.json"];
        args.extend((command == "render").then_some("out"));
        args.extend(["--width", "200", "--dpr", dpr]);
        run(&dir, &args, b"")
    };
    let mut hints = Vec::new();
    for command in ["render", "explain"] {
        let out = run_at(command, "4");
        assert_eq!(out.status.code(), Some(2));
        let error = text(&out.stderr);
        let (_, hint) = error.trim_end().split_once(" px; --dpr ").unwrap();
        hints.push(hint.strip_suffix(" fits").unwrap().parse::<f32>().unwrap());
    }
    assert_eq!(hints[0], hints[1]);
    let status = |dpr: f32| run_at("render", &dpr.to_string()).status.code();
    assert_eq!(status(hints[0]), Some(3));
    assert_eq!(status(hints[0] + 0.1), Some(2));
}

#[test]
fn both_images_are_png_when_one_is_too_tall_for_webp() {
    let (tall, short) = (PNG_3500_PX_TALL, PNG_10_PX_TALL);
    for (case, light, dark) in [("light", tall, short), ("dark", short, tall)] {
        let dir = scratch(&format!("tall-{case}"));
        for old in ["light.webp", "dark.webp", "light.png"] {
            fs::write(dir.join(format!("out-{old}")), "old").unwrap();
        }
        let out = render(&dir, &five_pictures(light, dark), &NARROW);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "out-light.png\nout-dark.png\n");
        assert_eq!(
            names(&dir),
            ["in.json", "out-dark.png", "out-light.png"],
            "{case}"
        );
        let [light, dark] = ["light", "dark"].map(|theme| png_height(&dir, theme));
        assert_eq!(light > dark, case == "light");
        assert_eq!(
            text(&out.stderr),
            format!(
                "sosie: warning: too-tall-for-webp: the image is {} px tall and WebP allows at most 16383 px, so both images are PNG\n",
                light.max(dark)
            )
        );
    }
}

#[test]
fn a_named_format_is_the_format_of_the_files() {
    let dir = scratch("tall-named");
    let old = |theme: &str| dir.join(format!("out-{theme}.webp"));
    for theme in ["light", "dark"] {
        fs::write(old(theme), "old").unwrap();
    }
    let input = five_pictures(PNG_10_PX_TALL, PNG_3500_PX_TALL);
    let webp = render(&dir, &input, &[&NARROW[..], &["--format", "webp"]].concat());
    assert_eq!(webp.status.code(), Some(1));
    assert!(text(&webp.stderr).starts_with("sosie: out-dark.webp: WebP allows at most 16383 px"));
    assert_eq!(text(&webp.stdout), "");
    assert_eq!(names(&dir), ["in.json", "out-dark.webp", "out-light.webp"]);

    let png = render(&dir, &input, &[&NARROW[..], &["--format", "png"]].concat());
    assert_eq!(png.status.code(), Some(0));
    assert_eq!(text(&png.stderr), "");
    for theme in ["light", "dark"] {
        assert_eq!(fs::read(old(theme)).unwrap(), b"old");
    }
}

#[test]
fn a_path_that_is_no_file_stops_the_change_to_png() {
    for taken in ["out-dark.webp", "out-light.png"] {
        let dir = scratch(&format!("tall-{taken}"));
        fs::create_dir(dir.join(taken)).unwrap();
        fs::write(dir.join("out-light.webp"), "old").unwrap();
        let before = names(&dir);
        let input = five_pictures(PNG_3500_PX_TALL, PNG_3500_PX_TALL);
        let out = render(&dir, &input, &NARROW);
        assert_eq!(out.status.code(), Some(1), "{taken}");
        assert_eq!(
            text(&out.stderr),
            format!("sosie: {taken}: exists and is not a regular file\n")
        );
        let after: Vec<_> = names(&dir).into_iter().filter(|n| n != "in.json").collect();
        assert_eq!(after, before);
        assert_eq!(fs::read(dir.join("out-light.webp")).unwrap(), b"old");
    }
}

#[test]
fn legacy_inline_tags_render_with_status_0() {
    let dir = scratch("legacy");
    for key in [
        "l01-b",
        "l02-i",
        "l03-s",
        "l04-strike",
        "l05-tt",
        "l06-tt-heading",
        "l07-mixed",
        "l08-link-in-b",
        "l11-italic-code",
        "l12-bold-italic-code",
    ] {
        let html = fixture(&format!("markdown/{key}.json"))["bodyHtml"]
            .as_str()
            .unwrap()
            .to_string();
        let out = render(&dir, &markdown(&html), &[]);
        assert_eq!(out.status.code(), Some(0), "{key}: {}", text(&out.stderr));
        assert_eq!(text(&out.stderr), "", "{key}");
    }
}

#[test]
fn render_draws_code_in_emphasis_italic() {
    let dir = scratch("italic-code");
    let image = |inner: &str| {
        let html = format!(r#"<p dir="auto">{inner}</p>"#);
        let out = render(&dir, &markdown(&html), &[]);
        assert_eq!(out.status.code(), Some(0), "{html}: {}", text(&out.stderr));
        fs::read(dir.join("out-light.webp")).unwrap()
    };
    let code = r#"<code class="notranslate">fn main()</code>"#;
    for (italic, upright) in [
        (format!("<em>{code}</em>"), code.to_string()),
        (
            format!("<em><strong>{code}</strong></em>"),
            format!("<strong>{code}</strong>"),
        ),
        (format!("<var>{code}</var>"), code.to_string()),
        ("<em><samp>ok</samp></em>".into(), "<samp>ok</samp>".into()),
    ] {
        assert_ne!(image(&italic), image(&upright), "{italic}");
    }
}

#[test]
fn a_set_e_script_can_handle_status_3() {
    let dir = scratch("set-e");
    write(&dir, "in.json", &markdown(&inline_math()));
    let script = r#"set -e
status=0
"$SOSIE" render in.json out || status=$?
if [ "$status" -eq 3 ]; then echo simplified; else exit 1; fi
"#;
    let out = Command::new("sh")
        .arg("-c")
        .arg(script)
        .env("SOSIE", env!("CARGO_BIN_EXE_sosie"))
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "out-light.webp\nout-dark.webp\nsimplified\n"
    );
}

#[test]
fn unreviewed_attributes_and_right_to_left_text_are_red_in_every_report() {
    let dir = scratch("attributes");
    for (html, expected) in [
        ("<p>display <strong>none</strong></p>", vec![]),
        ("<p dir=\"auto\">12 345</p>", vec![]),
        (
            "<p style=\"display:none\">hidden</p>",
            vec!["unknown-element: p[style]"],
        ),
        ("<p dir=\"foo\">text</p>", vec!["unknown-element: p[dir]"]),
        (
            "<p dir=\"auto\"><span dir=\"ltr\">&#x0661;</span>-&#x0662;</p>",
            vec!["unknown-element: span[dir]"],
        ),
        (
            "<p><bdi>x</bdi></p>",
            vec!["unknown-element: bdi", "unsupported-element: bdi"],
        ),
        (
            "<p dir=\"auto\">\u{645}\u{631}\u{62d}\u{628}\u{627}</p>",
            vec!["rtl-unsupported: p"],
        ),
    ] {
        let input = markdown(html);
        let out = render(&dir, &input, &[]);
        let code = if expected.is_empty() { 0 } else { 3 };
        assert_eq!(
            out.status.code(),
            Some(code),
            "{html}: {}",
            text(&out.stderr)
        );
        assert_eq!(losses(&explain(&dir, &input)), expected, "{html}");
    }
}

fn review_comment() -> Value {
    let mut v = fixture("review/resolved/r3-multi-line-py.json");
    v["resolve"]["warnings"] = json!([]);
    v
}

#[test]
fn rows_given_straight_to_render_are_classified() {
    let dir = scratch("rows");
    let clean = review_comment();
    let out = render(&dir, &clean, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(losses(&explain(&dir, &clean)), Vec::<String>::new());

    let row = clean["thread"]["rows"][0]["html"]
        .as_str()
        .unwrap()
        .to_string();
    let suggested = clean["thread"]["suggestions"][0][0]["html"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(row.contains("pl-s1") && suggested.contains("pl-s1"));
    let wrapped = |html: &str| format!("<div class=\"newthing\">{html}</div>");
    let renamed = |html: &str| html.replacen("pl-s1", "pl-zz", 1);
    for (name, pointer, html, element) in [
        (
            "diff wrapper",
            "/thread/rows/0/html",
            wrapped(&row),
            "div.newthing",
        ),
        (
            "diff class",
            "/thread/rows/0/html",
            renamed(&row),
            "span.pl-zz",
        ),
        (
            "suggestion wrapper",
            "/thread/suggestions/0/0/html",
            wrapped(&suggested),
            "div.newthing",
        ),
        (
            "suggestion class",
            "/thread/suggestions/0/0/html",
            renamed(&suggested),
            "span.pl-zz",
        ),
    ] {
        let mut input = clean.clone();
        *input.pointer_mut(pointer).unwrap() = Value::String(html);
        let out = render(&dir, &input, &[]);
        assert_eq!(out.status.code(), Some(3), "{name}: {}", text(&out.stderr));
        let records = explain(&dir, &input);
        assert!(
            records.contains(&record("unknown-element", element, "loss", "render")),
            "{name}: {records:?}"
        );
    }
}

#[test]
fn a_stored_resolver_loss_makes_render_exit_3() {
    let dir = scratch("notes");
    let mut input = review_comment();
    input["resolve"]["warnings"] = json!([{ "code": "highlight-unavailable", "element": "pre" }]);
    let out = render(&dir, &input, &[]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("sosie: warning: highlight-unavailable: pre (loss, resolve)\n")
    );
    let records = explain(&dir, &input);
    assert_eq!(losses(&records), ["highlight-unavailable: pre"]);
    assert_eq!(
        stored(records),
        [record("highlight-unavailable", "pre", "loss", "resolve")]
    );
}

#[test]
fn info_notes_round_trip_with_their_impact() {
    let dir = scratch("info");
    let codes = [
        "review-size-unverified",
        "write-unverified",
        "review-comment-own-review",
        "repository-renamed",
    ];
    let mut input = review_comment();
    input["resolve"]["warnings"] = codes
        .iter()
        .map(|c| json!({ "code": c, "element": "review" }))
        .collect();
    let out = render(&dir, &input, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let mut expected: Vec<Value> = codes
        .iter()
        .map(|c| record(c, "review", "info", "resolve"))
        .collect();
    expected.sort_by_key(|r| r["code"].as_str().unwrap().to_string());
    assert_eq!(stored(explain(&dir, &input)), expected);
    for code in codes {
        assert!(
            text(&out.stderr)
                .contains(&format!("sosie: warning: {code}: review (info, resolve)\n")),
            "{}",
            text(&out.stderr)
        );
    }

    input["resolve"]["warnings"] = json!([{ "code": "content-vanished", "element": "p" }]);
    let unknown = render(&dir, &input, &[]);
    assert_eq!(unknown.status.code(), Some(2), "{}", text(&unknown.stderr));
    assert!(
        text(&unknown.stderr).contains("unknown warning code"),
        "{}",
        text(&unknown.stderr)
    );
}

#[test]
fn every_recorded_resolved_fixture_parses() {
    let dir = scratch("recorded");
    let folder = root().join("tests/fixtures/github/review/resolved");
    let mut seen = 0;
    for entry in fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        let input: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let records = explain(&dir, &input);
        for r in &records {
            let keys: Vec<&str> = r.as_object().unwrap().keys().map(String::as_str).collect();
            assert_eq!(
                keys,
                ["code", "element", "impact", "origin"],
                "{}",
                path.display()
            );
        }
        for note in input["resolve"]["warnings"].as_array().unwrap() {
            let keys: Vec<&str> = note
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(keys, ["code", "element"], "{}", path.display());
        }
        seen += 1;
    }
    assert!(seen >= 50, "{seen} resolved fixtures");
}

#[test]
fn one_warning_from_both_origins_is_listed_twice() {
    let dir = scratch("origins");
    let mut input = review_comment();
    input["thread"]["body"]["html"] = Value::String(inline_math());
    input["resolve"]["warnings"] =
        json!([{ "code": "unsupported-element", "element": "math-renderer" }]);
    let records = explain(&dir, &input);
    for origin in ["resolve", "render"] {
        assert_eq!(
            records
                .iter()
                .filter(|r| **r == record("unsupported-element", "math-renderer", "loss", origin))
                .count(),
            1,
            "{origin}: {records:?}"
        );
    }
    let out = render(&dir, &input, &[]);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(
        text(&out.stderr)
            .lines()
            .filter(|l| l.starts_with("sosie: warning: unsupported-element: math-renderer (loss, "))
            .count(),
        2,
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn an_image_only_body_loads_the_pack_of_its_alt_text() {
    let dir = scratch("alt");
    let link = |inner: &str| {
        format!(
            "<p dir=\"auto\"><a target=\"_blank\" rel=\"noopener noreferrer nofollow\" href=\"https://example.com/a.png\">{inner}</a></p>"
        )
    };
    let words = "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{8aac}\u{660e}";
    let image = link(&format!(
        "<img src=\"https://example.com/a.png\" alt=\"{words}\" style=\"max-width: 100%;\">"
    ));
    let out = render(&dir, &markdown(&image), &["--format", "png"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stderr),
        "sosie: warning: missing-media: img (loss, render)\n"
    );
    fs::rename(dir.join("out-light.png"), dir.join("image-light.png")).unwrap();
    let written = render(&dir, &markdown(&link(words)), &["--format", "png"]);
    assert_eq!(written.status.code(), Some(0), "{}", text(&written.stderr));
    let pixels = |name: &str| {
        sosie_core::decode_image(
            &fs::read(dir.join(name)).unwrap(),
            &sosie_core::Limits::default(),
        )
        .unwrap()
        .premultiplied
    };
    assert!(
        pixels("image-light.png") == pixels("out-light.png"),
        "the alt text draws other pixels than the same text"
    );
}

#[test]
fn a_review_close_to_the_height_limit_gets_every_font_it_needs() {
    let dir = scratch("height-limit");
    let mut review = fixture("review/resolved/r1-context.json");
    let body = |html: String| json!({ "html": html, "origin": "markdown-endpoint" });
    let input = json!({
        "kind": "review",
        "event": "COMMENT",
        "author": review["author"].take(),
        "reviewerIsAuthor": true,
        "createdAt": "2026-12-02T09:11:47Z",
        "now": "2026-12-02T12:00:00Z",
        "body": body(format!("<p>{}</p>", "ا".repeat(14_200))),
        "threads": [{
            "path": "a.rs",
            "range": { "start": "RIGHT", "end": "RIGHT" },
            "rows": [{ "kind": "context", "left": 1, "right": 1, "html": "a" }],
            "body": body("<p>日本</p>".to_string()),
        }],
    });
    write(&dir, "in.json", &input);
    let args = ["explain", "in.json", "--width", "200", "--dpr", "4"];
    let out = run(&dir, &args, b"");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let height = report["themes"]["light"]["pixels"][1].as_f64().unwrap();
    assert!((32_000.0..=32_768.0).contains(&height), "{height}");
    let warnings = report["warnings"].as_array().unwrap();
    let missing = warnings.iter().find(|w| w["code"] == "glyph-missing");
    assert_eq!(missing, None);
}
