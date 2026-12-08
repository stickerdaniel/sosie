mod common;

use common::{all_fonts, json};
use serde::Deserialize;
use sosie_core::github::markdown::Options;
use sosie_core::github::render_markdown;
use sosie_core::{rasterize, Fonts, Limits, Theme};
use std::collections::BTreeMap;

const ROWS: &str = "tests/golden/synthetic/rows";
const WIDTH_TOLERANCE: f32 = 1.0 / 64.0;

#[derive(Deserialize)]
struct Cases {
    bodies: BTreeMap<String, String>,
    phases: BTreeMap<String, Vec<f32>>,
    scales: Vec<f32>,
}

#[derive(Deserialize)]
struct Captured {
    scale: f32,
    dpr: f32,
    page_y: f32,
    body: String,
    rows: [usize; 2],
    width: f32,
}

struct Rendered {
    ink_rows: Option<[usize; 2]>,
    width: Option<f32>,
}

fn render(fonts: &Fonts, html: &str, c: &Captured) -> Rendered {
    let opts = Options {
        dpr: c.dpr,
        font_scale: c.scale,
        page_y: c.page_y,
        ..Options::new(400.0, Theme::Light)
    };
    let out = render_markdown(fonts, html, &opts).unwrap();
    let px = rasterize(fonts, &out.list, c.dpr, &Limits::default()).unwrap();
    let w = px.width as usize;
    let inked = |&y: &usize| {
        px.rgba[y * w * 4..(y + 1) * w * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] != 0 && p[..3] != [255, 255, 255])
    };
    let mut rows = (0..px.height as usize).filter(inked);
    let ink_rows = rows
        .next()
        .map(|first| [first, rows.next_back().unwrap_or(first)]);
    let width = match &out.geometry.texts[..] {
        [t] => match &t.lines[..] {
            [line] => Some(line.width),
            _ => None,
        },
        _ => None,
    };
    Rendered { ink_rows, width }
}

#[test]
fn text_has_chromiums_ink_rows_and_width_at_every_font_scale_and_dpr() {
    let fonts = all_fonts();
    let cases: Cases = json(&format!("{ROWS}/cases.json"));
    let captured: Vec<Captured> = json(&format!("{ROWS}/chrome.json"));
    let mut declared = Vec::new();
    for s in &cases.scales {
        for (dpr, ys) in &cases.phases {
            for y in ys {
                for b in cases.bodies.keys() {
                    declared.push(format!("{b} {s} {dpr} {y}"));
                }
            }
        }
    }
    let mut got: Vec<String> = captured
        .iter()
        .map(|c| format!("{} {} {} {}", c.body, c.scale, c.dpr, c.page_y))
        .collect();
    declared.sort();
    got.sort();
    assert!(got == declared, "the capture differs from cases.json");
    let wrong: Vec<String> = captured
        .iter()
        .filter_map(|c| {
            let ours = render(&fonts, &cases.bodies[&c.body], c);
            let width_ok = ours
                .width
                .is_some_and(|w| (w - c.width).abs() <= WIDTH_TOLERANCE);
            (ours.ink_rows != Some(c.rows) || !width_ok).then(|| {
                format!(
                    "{} at scale {} dpr {} page y {}: rows {:?} width {:?}, Chromium rows {:?} width {}",
                    c.body, c.scale, c.dpr, c.page_y, ours.ink_rows, ours.width, c.rows, c.width
                )
            })
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        captured.len(),
        wrong.join("\n")
    );
}

#[test]
fn font_sizes_in_one_hundredth_of_a_px_paint_the_same_pixels() {
    let fonts = all_fonts();
    let html = r#"<p dir="auto">Strike text here, quick brown fox</p>"#;
    for dpr in [1.0, 2.0, 3.0] {
        let paint = |font_scale: f32| {
            let opts = Options {
                dpr,
                font_scale,
                ..Options::new(400.0, Theme::Light)
            };
            let out = render_markdown(&fonts, html, &opts).unwrap();
            rasterize(&fonts, &out.list, dpr, &Limits::default())
                .unwrap()
                .rgba
        };
        assert!(
            paint(8.5386 / 14.0) == paint(8.5301 / 14.0),
            "8.5386 and 8.5301 px differ at dpr {dpr}"
        );
    }
}

const STRIKE: &str = "tests/golden/synthetic/strike";
const STRONG_LEVELS: i32 = 64;
const STRONG_PIXELS: usize = 3;

#[derive(Deserialize)]
struct StrikeCases {
    bodies: BTreeMap<String, String>,
    tags: Vec<String>,
    phases: BTreeMap<String, Vec<f32>>,
    scales: Vec<f32>,
}

#[derive(Deserialize)]
struct StrikeCaptured {
    scale: f32,
    dpr: f32,
    page_y: f32,
    body: String,
    tag: String,
    strong: Vec<usize>,
}

fn strong_rows(fonts: &Fonts, body: &str, c: &StrikeCaptured) -> Vec<usize> {
    let opts = Options {
        dpr: c.dpr,
        font_scale: c.scale,
        page_y: c.page_y,
        ..Options::new(400.0, Theme::Light)
    };
    let paint = |tag: &str| {
        let out = render_markdown(fonts, &body.replace("TAG", tag), &opts).unwrap();
        rasterize(fonts, &out.list, c.dpr, &Limits::default()).unwrap()
    };
    let (plain, struck) = (paint("span"), paint(&c.tag));
    let w = plain.width as usize;
    let rows = plain.height.min(struck.height) as usize;
    (0..rows)
        .filter(|&y| {
            let span = y * w * 4..(y + 1) * w * 4;
            plain.rgba[span.clone()]
                .as_chunks::<4>()
                .0
                .iter()
                .zip(struck.rgba[span].as_chunks::<4>().0)
                .filter(|(a, b)| (0..3).any(|k| (a[k] as i32 - b[k] as i32).abs() > STRONG_LEVELS))
                .count()
                >= STRONG_PIXELS
        })
        .collect()
}

#[test]
fn line_through_rows_match_chromium_over_text_and_inline_code_at_every_font_scale_and_dpr() {
    let fonts = all_fonts();
    let cases: StrikeCases = json(&format!("{STRIKE}/cases.json"));
    let captured: Vec<StrikeCaptured> = json(&format!("{STRIKE}/chrome.json"));
    let mut declared = Vec::new();
    for s in &cases.scales {
        for (dpr, ys) in &cases.phases {
            for y in ys {
                for b in cases.bodies.keys() {
                    for t in &cases.tags {
                        declared.push(format!("{b} {t} {s} {dpr} {y}"));
                    }
                }
            }
        }
    }
    let mut got: Vec<String> = captured
        .iter()
        .map(|c| format!("{} {} {} {} {}", c.body, c.tag, c.scale, c.dpr, c.page_y))
        .collect();
    declared.sort();
    got.sort();
    assert!(got == declared, "the capture differs from cases.json");
    let wrong: Vec<String> = captured
        .iter()
        .filter_map(|c| {
            let ours = strong_rows(&fonts, &cases.bodies[&c.body], c);
            (ours != c.strong).then(|| {
                format!(
                    "{} {} at scale {} dpr {} page y {}: rows {:?}, Chromium {:?}",
                    c.tag, c.body, c.scale, c.dpr, c.page_y, ours, c.strong
                )
            })
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        captured.len(),
        wrong.join("\n")
    );
}
