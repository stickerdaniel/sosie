use sosie_core::github::code::{posted_suggestions, RowKind};
use sosie_core::github::comment::badges;
use sosie_core::github::review::{render_review, DiffRow, Event, Person, Review, Thread};
use sosie_core::github::{Instant as At, Options, Origin};
use sosie_core::{encode_png, rasterize, Fonts, Theme};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const WIDTH: f32 = 800.0;
const DPR: f32 = 2.0;
const RUNS: usize = 100;
const COLD_RUNS: usize = 10;
const THREADS: [&str; 3] = ["r1-one-line", "r1-multi-line", "r1-across-deleted"];
const AVATAR: &str = "avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png";

fn fixture(rel: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/github")
        .join(rel);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

struct Input {
    path: String,
    rows: Vec<DiffRow>,
    body: String,
}

fn input(key: &str) -> Input {
    let v: serde_json::Value = serde_json::from_slice(&fixture(&format!("review/{key}.json")))
        .unwrap_or_else(|e| panic!("{key}: {e}"));
    let c = &v["comment"];
    let hunk = c["diff_hunk"].as_str().unwrap_or_default();
    let lines: Vec<&str> = hunk
        .split('\n')
        .skip(1)
        .filter(|l| !l.starts_with('\\'))
        .collect();
    let rows = lines[lines.len().saturating_sub(4)..]
        .iter()
        .map(|l| {
            let kind = match l.as_bytes().first() {
                Some(b'+') => RowKind::Addition,
                Some(b'-') => RowKind::Deletion,
                _ => RowKind::Context,
            };
            DiffRow {
                kind,
                left: (kind != RowKind::Addition).then_some(1),
                right: (kind != RowKind::Deletion).then_some(1),
                html: escape(l.get(1..).unwrap_or("")),
            }
        })
        .collect();
    Input {
        path: c["path"].as_str().unwrap_or_default().to_string(),
        rows,
        body: c["body_html"].as_str().unwrap_or_default().to_string(),
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn p(mut v: Vec<Duration>, q: usize) -> f64 {
    v.sort();
    ms(v[v.len() * q / 100])
}

fn budget(path: &str) -> f64 {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let v: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    v["review"]["warmP50Ms"]
        .as_f64()
        .unwrap_or_else(|| panic!("{path}: no review.warmP50Ms"))
}

fn main() -> ExitCode {
    let inputs: Vec<Input> = THREADS.iter().map(|k| input(k)).collect();
    assert!(inputs
        .iter()
        .all(|i| posted_suggestions(&i.body, 128).is_ok_and(|s| !s.is_empty())));
    let threads: Vec<Thread<'_>> = inputs
        .iter()
        .map(|i| Thread {
            reactions: Default::default(),
            path: &i.path,
            rows: &i.rows,
            range: None,
            label: None,
            collapsed: false,
            body_html: &i.body,
            suggestions: &[],
            replies: &[],
            edited: false,
        })
        .collect();
    let avatar = fixture(AVATAR);
    let labels = badges("OWNER", false, true);
    let review = Review {
        reactions: Default::default(),
        event: Event::Comment,
        reviewer_is_author: true,
        author: Person {
            login: "stickerdaniel",
            avatar: Some(&avatar),
            badges: &labels,
        },
        created_at: At::parse("2026-12-01T20:00:00Z").unwrap_or_else(|e| panic!("{e}")),
        now: At::parse("2026-12-02T00:00:00Z").unwrap_or_else(|e| panic!("{e}")),
        body_html: Some("<p>Three suggestions on the parser.</p>"),
        threads: &threads,
        edited: false,
    };
    let opts = Options {
        origin: Origin::Posted,
        ..Options::new(WIDTH, Theme::Light)
    };
    let limits = &opts.limits;
    let mut cold = Vec::new();
    for _ in 0..COLD_RUNS {
        let t = Instant::now();
        let fonts = Fonts::new();
        let out = render_review(&fonts, &review, &opts).unwrap_or_else(|e| panic!("{e}"));
        let pm = rasterize(&fonts, &out.list, DPR, limits).unwrap_or_else(|e| panic!("{e}"));
        let _ = encode_png(&pm);
        cold.push(t.elapsed());
    }
    let fonts = Fonts::new();
    let mut warm = Vec::new();
    let mut size = (0, 0, 0);
    for _ in 0..RUNS {
        let t = Instant::now();
        let out = render_review(&fonts, &review, &opts).unwrap_or_else(|e| panic!("{e}"));
        let pm = rasterize(&fonts, &out.list, DPR, limits).unwrap_or_else(|e| panic!("{e}"));
        let png = encode_png(&pm);
        warm.push(t.elapsed());
        size = (pm.width, pm.height, png.len());
    }
    println!(
        "review: 3 threads with suggestions and a body at {WIDTH} px, dpr {DPR}, {} by {} px PNG of {} bytes",
        size.0, size.1, size.2
    );
    println!(
        "cold over {COLD_RUNS} runs: p50 {:.3} ms, p95 {:.3} ms",
        p(cold.clone(), 50),
        p(cold, 95)
    );
    let p50 = p(warm.clone(), 50);
    println!(
        "warm total (layout, raster, PNG): p50 {p50:.3} ms, p95 {:.3} ms",
        p(warm, 95)
    );
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, path] = args.as_slice() {
        if flag == "--check" {
            let limit = budget(path);
            if p50 > limit {
                eprintln!(
                    "review: warm total p50 {p50:.3} ms exceeds the budget of {limit} ms in {path}"
                );
                return ExitCode::FAILURE;
            }
            println!("review: warm total p50 {p50:.3} ms within the budget of {limit} ms");
        }
    }
    ExitCode::SUCCESS
}
