use sosie_core::github::comment::badges;
use sosie_core::github::{self, render_comment, Comment, Options, Page};
use sosie_core::{encode, encode_png, rasterize, Fonts, Format, Theme};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const WIDTH: f32 = 800.0;
const DPR: f32 = 2.0;
const RUNS: usize = 200;
const COLD_RUNS: usize = 20;
const BODIES: [&str; 4] = [
    "m02-prose-wrap",
    "m07-inline-code",
    "m03-paragraphs",
    "m01-prose-short",
];
const AVATAR: &str = "avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png";

fn fixture(rel: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/github")
        .join(rel);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn body_html() -> String {
    BODIES
        .iter()
        .map(|key| {
            let v: serde_json::Value =
                serde_json::from_slice(&fixture(&format!("markdown/{key}.json")))
                    .unwrap_or_else(|e| panic!("{key}: {e}"));
            v["bodyHtml"].as_str().unwrap_or_default().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

struct Stats {
    p50: f64,
    p95: f64,
}

fn stats(mut v: Vec<Duration>) -> Stats {
    v.sort();
    Stats {
        p50: ms(v[v.len() / 2]),
        p95: ms(v[v.len() * 95 / 100]),
    }
}

fn budget(path: &str) -> f64 {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let v: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    v["comment"]["warmP50Ms"]
        .as_f64()
        .unwrap_or_else(|| panic!("{path}: no comment.warmP50Ms"))
}

fn main() -> ExitCode {
    let html = body_html();
    let avatar = fixture(AVATAR);
    let badges = badges("OWNER", false, true);
    let comment = Comment {
        editor: None,
        reactions: Default::default(),
        page: Page::Issue,
        login: "stickerdaniel",
        avatar: Some(&avatar),
        created_at: github::Instant::parse("2026-12-01T20:00:00Z")
            .unwrap_or_else(|e| panic!("{e}")),
        now: github::Instant::parse("2026-12-02T00:00:00Z").unwrap_or_else(|e| panic!("{e}")),
        badges: &badges,
        app: None,
        body_html: &html,
        edited: false,
    };
    let opts = Options::new(WIDTH, Theme::Light);
    let limits = &opts.limits;
    let cold_render = || {
        let fonts = Fonts::new();
        let out = render_comment(&fonts, &comment, &opts).unwrap_or_else(|e| panic!("{e}"));
        let pixmap = rasterize(&fonts, &out.list, DPR, limits).unwrap_or_else(|e| panic!("{e}"));
        let png = encode_png(&pixmap);
        (fonts, pixmap, png)
    };
    let mut cold = Vec::new();
    for _ in 0..COLD_RUNS {
        let t = Instant::now();
        let _ = cold_render();
        cold.push(t.elapsed());
    }
    let cold = stats(cold);
    let (fonts, pixmap, png) = cold_render();

    let fast_png = encode(&pixmap, Format::PngFast).unwrap_or_else(|e| panic!("{e}"));
    let (mut lay, mut ras, mut enc, mut drawn, mut all, mut webp, mut fast, mut fast_all) = (
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    for _ in 0..RUNS {
        let a = Instant::now();
        let o = render_comment(&fonts, &comment, &opts).unwrap_or_else(|e| panic!("{e}"));
        let b = Instant::now();
        let pm = rasterize(&fonts, &o.list, DPR, limits).unwrap_or_else(|e| panic!("{e}"));
        let c = Instant::now();
        let bytes = encode_png(&pm);
        let d = Instant::now();
        assert!(bytes == png, "PNG bytes differ between runs");
        let w = encode(&pm, Format::Webp).unwrap_or_else(|e| panic!("{e}"));
        let e = Instant::now();
        webp.push(e - d);
        assert!(!w.is_empty());
        let f = encode(&pm, Format::PngFast).unwrap_or_else(|e| panic!("{e}"));
        let g = Instant::now();
        assert!(f == fast_png, "fast PNG bytes differ between runs");
        fast.push(g - e);
        fast_all.push((c - a) + (g - e));
        lay.push(b - a);
        ras.push(c - b);
        enc.push(d - c);
        drawn.push(c - a);
        all.push(d - a);
    }
    let total = stats(all);
    println!(
        "comment: 10 body lines on the issue page at {WIDTH} px, dpr {DPR}, {} by {} px PNG of {} bytes",
        pixmap.width,
        pixmap.height,
        png.len()
    );
    println!(
        "cold (Fonts::new, layout, raster, PNG) over {COLD_RUNS} runs: p50 {:.3} ms, p95 {:.3} ms",
        cold.p50, cold.p95
    );
    for (name, v) in [
        ("layout", lay),
        ("raster", ras),
        ("render (layout, raster)", drawn),
        ("PNG encode", enc),
        ("PNG --fast encode", fast),
        ("WebP encode", webp),
    ] {
        let s = stats(v);
        println!("warm {name}: p50 {:.3} ms, p95 {:.3} ms", s.p50, s.p95);
    }
    println!(
        "warm total (layout, raster, PNG): p50 {:.3} ms, p95 {:.3} ms",
        total.p50, total.p95
    );
    let fast_total = stats(fast_all);
    println!(
        "warm total (layout, raster, PNG --fast): p50 {:.3} ms, p95 {:.3} ms, {} bytes",
        fast_total.p50,
        fast_total.p95,
        fast_png.len()
    );
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, path] = args.as_slice() {
        if flag == "--check" {
            let limit = budget(path);
            if total.p50 > limit {
                eprintln!(
                    "comment: warm total p50 {:.3} ms exceeds the budget of {limit} ms in {path}",
                    total.p50
                );
                return ExitCode::FAILURE;
            }
            println!(
                "comment: warm total p50 {:.3} ms within the budget of {limit} ms",
                total.p50
            );
        }
    }
    ExitCode::SUCCESS
}
