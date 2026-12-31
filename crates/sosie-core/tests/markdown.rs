mod common;

use common::cost::assert_linear;
use common::gates::{
    BLOCK_EDGE, COPY_BUTTON_PAINT, LINE_WIDTH, MASKED_SHARE, STRICT_TOLERANCE, SURFACE_HEIGHT,
    TOLERANCE,
};
use common::pools::{count_off, Off, Pools};
use common::{all_fonts, decode_png, json, root};
use cpu_time::ThreadTime;
use serde::Deserialize;
use serde_json::json;
use sosie_core::github::markdown::{Options, Origin};
use sosie_core::github::markup::{self, Expect};
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{
    render_markdown, Dispatch, Impact, Instant, LineBox, MarkdownError, Surface, WarningCode,
};
use sosie_core::{
    rasterize, DisplayList, FaceId, Family, Fonts, Item, LimitError, Limits, Pixmap, Radii, Rgba,
    Shape, Theme,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

const DPR: f32 = 2.0;
const VARIANTS: [&str; 4] = ["light-390", "light-800", "dark-390", "dark-800"];
const PARITY_FIXTURES: usize = 121;
const FALLBACK_FIXTURES: usize = 3;
const CHECKBOX_PAINT: f64 = 0.05;
const MIN_CHECKBOXES: usize = 200;
const EMOJI_PAINT: f64 = 0.0;
const MIN_EMOJI: usize = 60;
const TABLE_PAINT: f64 = 0.001;
const MIN_TABLES: usize = 36;
const UNDERLINE_PAINT: f64 = 0.05;
const MIN_UNDERLINES: usize = 190;
const IMAGE_PAINT: f64 = 0.005;
const MIN_IMAGES: usize = 48;
const COPY_BUTTONS: usize = 68;
const STRIKE_LIMIT: f64 = 0.008;
const CAPTURE_EDGE: f32 = 1.0 / 128.0;
const SPACE: f32 = 3.640625;
const COLUMN_EDGE: f32 = 1.0 / 32.0;

#[derive(Deserialize)]
struct FixturePage {
    kind: String,
}

#[derive(Deserialize)]
struct Fixture {
    key: String,
    suite: String,
    element: Option<String>,
    surface: Option<String>,
    page: FixturePage,
    #[serde(rename = "bodyHtml")]
    body_html: String,
    #[serde(default)]
    media: BTreeMap<String, String>,
}

#[derive(Deserialize, Clone, Copy, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Deserialize)]
struct Block {
    tag: String,
    #[serde(flatten)]
    rect: Rect,
}

#[derive(Deserialize)]
struct Line {
    text: String,
    x: f32,
    w: f32,
}

#[derive(Deserialize)]
struct Text {
    tag: String,
    lines: Vec<Line>,
}

#[derive(Deserialize)]
struct Mask {
    sel: String,
    #[serde(flatten)]
    rect: Rect,
}

#[derive(Deserialize)]
struct TaskBox {
    checked: bool,
    #[serde(flatten)]
    rect: Rect,
}

impl Block {
    fn screen_reader_only(&self) -> bool {
        self.tag == "h2" && self.rect.w == 1.0
    }
}

#[derive(Deserialize)]
struct Capture {
    #[serde(rename = "box")]
    frame: Rect,
    blocks: Vec<Block>,
    texts: Vec<Text>,
    #[serde(default)]
    tasks: Vec<TaskBox>,
    #[serde(default)]
    images: Vec<Rect>,
    #[serde(rename = "maskRects")]
    masks: Vec<Mask>,
}

fn fixtures() -> Vec<Fixture> {
    let dir = root().join("tests/fixtures/github/markdown");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    names.sort();
    names
        .iter()
        .map(|p| {
            let rel = p.strip_prefix(root()).expect("fixture under root");
            json(rel.to_str().expect("utf-8 path"))
        })
        .collect()
}

impl Fixture {
    fn surface(&self) -> Surface {
        match (self.page.kind.as_str(), self.surface.as_deref()) {
            ("issue", _) => Surface::Issue,
            ("pull", Some("description")) => Surface::PullRequestDescription,
            ("pull", None) => Surface::PullRequest,
            (kind, surface) => panic!("{}: page {kind} surface {surface:?}", self.key),
        }
    }

    fn options(&self, width: f32, theme: Theme) -> Options {
        Options {
            surface: self.surface(),
            media: self.media(),
            ..Options::new(width, theme)
        }
    }

    fn media(&self) -> Media {
        pinned(&self.media)
    }
}

fn pinned(media: &BTreeMap<String, String>) -> Media {
    Media::new(media.iter().map(|(url, file)| {
        let fetched = match file.as_str() {
            "broken" => Fetched::Broken,
            _ => Fetched::Loaded(
                std::fs::read(root().join("tests/fixtures/github/media").join(file))
                    .unwrap_or_else(|e| panic!("{file}: {e}"))
                    .into(),
            ),
        };
        (url.clone(), fetched)
    }))
}

fn outside(r: &Rect, w: u32, h: u32) -> Vec<bool> {
    common::outside([r.x, r.y, r.w, r.h], DPR, w, h)
}

fn theme(variant: &str) -> Theme {
    if variant.starts_with("light") {
        Theme::Light
    } else {
        Theme::Dark
    }
}

fn bundle() -> Option<PathBuf> {
    let dir = std::env::var_os("SOSIE_GOLDENS")
        .map_or_else(|| root().join("target/goldens"), PathBuf::from)
        .join("page-markdown");
    if dir.is_dir() {
        return Some(dir);
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "pixel bundle missing at {}: run tools/fetch-goldens.sh",
        dir.display()
    );
    None
}

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn fixture_suites_hold_121_parity_and_3_fallback_bodies() {
    let all = fixtures();
    assert_eq!(
        all.iter().filter(|f| f.suite == "parity").count(),
        PARITY_FIXTURES
    );
    assert_eq!(
        all.iter().filter(|f| f.suite == "fallback").count(),
        FALLBACK_FIXTURES
    );
}

fn declared(element: &str) -> WarningCode {
    markup::entries()
        .find_map(|(selector, expect)| match expect {
            Expect::Fallback(code) | Expect::Conditional(code)
                if selector == element || selector.starts_with(&format!("{element}.")) =>
            {
                Some(code)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("the registry declares no fallback for {element}"))
}

#[test]
fn fallback_fixtures_report_exactly_their_declared_loss() {
    let fonts = all_fonts();
    for f in fixtures().iter().filter(|f| f.suite == "fallback") {
        let element = f
            .element
            .as_deref()
            .expect("fallback fixture names its element");
        let code = declared(element);
        let out = render_markdown(&fonts, &f.body_html, &f.options(454.0, Theme::Light))
            .unwrap_or_else(|e| panic!("{}: {e}", f.key));
        assert!(
            out.report
                .warnings
                .iter()
                .any(|w| w.code == code && w.element == element),
            "{}: warnings {:?} lack {code} {element}",
            f.key,
            out.report.warnings
        );
        let lost: BTreeSet<WarningCode> = out
            .report
            .warnings
            .iter()
            .map(|w| w.code)
            .filter(|c| c.impact() == Impact::Loss)
            .collect();
        assert_eq!(lost, BTreeSet::from([code]), "{}", f.key);
        assert!(
            out.report.height > 0.0 && out.report.height < 2_000.0,
            "{}",
            f.key
        );
        rasterize(&fonts, &out.list, DPR, &Limits::default())
            .unwrap_or_else(|e| panic!("{}: {e}", f.key));
    }
}

#[test]
fn parity_fixtures_render_without_warnings() {
    let fonts = all_fonts();
    for f in fixtures().iter().filter(|f| f.suite == "parity") {
        let out = render_markdown(&fonts, &f.body_html, &f.options(454.0, Theme::Light))
            .unwrap_or_else(|e| panic!("{}: {e}", f.key));
        let others: Vec<_> = out
            .report
            .warnings
            .iter()
            .filter(|w| w.code.as_str() != "overflow-clipped")
            .collect();
        assert!(others.is_empty(), "{}: {others:?}", f.key);
        assert_eq!(
            out.report.clipped_lines > 0,
            out.report
                .warnings
                .iter()
                .any(|w| w.code.as_str() == "overflow-clipped"),
            "{}: {} clipped lines, warnings {:?}",
            f.key,
            out.report.clipped_lines,
            out.report.warnings
        );
    }
}

#[test]
fn lines_with_inline_code_have_chromiums_line_height() {
    blocks_match_the_captures(&[
        "m07-inline-code",
        "l05-tt",
        "l12-bold-italic-code",
        "m32-pre-plain",
        "m33-pre-indented",
    ]);
}

#[test]
fn headings_have_chromiums_bottom_padding() {
    blocks_match_the_captures(&[
        "m13-h1",
        "m16-heading-wrap",
        "m57-bug-report",
        "m59-h-and-hr",
    ]);
}

fn measured<T>(found: &[T], tag: impl Fn(&T) -> &str) -> Vec<&T> {
    let unseen = |t: &&T| matches!(tag(t), "summary" | "dt" | "dd");
    found.iter().filter(|t| !unseen(t)).collect()
}

fn blocks_match_the_captures(keys: &[&str]) {
    let fonts = all_fonts();
    let all = fixtures();
    for &key in keys {
        let [f] = &all.iter().filter(|f| f.key == key).collect::<Vec<_>>()[..] else {
            panic!("{key}: not exactly one fixture");
        };
        for variant in ["light-390", "light-800"] {
            let cap: Capture = json(&format!("tests/golden/page/markdown/{variant}/{key}.json"));
            let opts = Options {
                page_y: cap.frame.y.rem_euclid(1.0),
                ..f.options(cap.frame.w, theme(variant))
            };
            let out = render_markdown(&fonts, &f.body_html, &opts).unwrap();
            let ours: Vec<(&str, f32, f32)> = measured(&out.geometry.blocks, |b| b.tag)
                .iter()
                .map(|b| (b.tag, b.rect.y, b.rect.h))
                .collect();
            let theirs: Vec<(&str, f32, f32)> = cap
                .blocks
                .iter()
                .map(|b| (b.tag.as_str(), b.rect.y, b.rect.h))
                .collect();
            let near = |a: f32, b: f32| (a - b).abs() <= CAPTURE_EDGE;
            assert!(
                ours.len() == theirs.len()
                    && ours
                        .iter()
                        .zip(&theirs)
                        .all(|(a, b)| a.0 == b.0 && near(a.1, b.1) && near(a.2, b.2))
                    && near(out.report.height, cap.frame.h),
                "{variant}/{key}: blocks {ours:?} height {} against {theirs:?} height {}",
                out.report.height,
                cap.frame.h
            );
        }
    }
}

const BROKEN_ICON: f32 = 16.0;
const BROKEN_PAINT: f64 = 0.02;

#[test]
fn the_broken_image_draws_chromium_s_icon_before_its_alt_text() {
    let Some(dir) = bundle() else {
        println!("broken image check skipped: no bundle at target/goldens");
        return;
    };
    let fonts = all_fonts();
    let f = fixtures()
        .into_iter()
        .find(|f| f.key == "f16-image-broken")
        .expect("the broken image fixture");
    for variant in VARIANTS {
        let key = format!("{variant}/{}", f.key);
        let cap: Capture = json(&format!("tests/golden/page/markdown/{key}.json"));
        let opts = Options {
            page_y: cap.frame.y.rem_euclid(1.0),
            ..f.options(cap.frame.w, theme(variant))
        };
        let out = render_markdown(&fonts, &f.body_html, &opts).unwrap();
        assert!(
            out.report
                .warnings
                .iter()
                .any(|w| w.code == WarningCode::MissingMedia && w.element == "img"),
            "{key}: {:?}",
            out.report.warnings
        );
        assert!(
            (out.report.height - cap.frame.h).abs() <= SURFACE_HEIGHT,
            "{key}"
        );
        let (box_, icon) = (cap.images[0], out.geometry.images[0]);
        let want = Rect {
            w: BROKEN_ICON,
            h: BROKEN_ICON,
            ..box_
        };
        let edges = [
            (icon.x, want.x),
            (icon.y, want.y),
            (icon.x + icon.w, want.x + want.w),
            (icon.y + icon.h, want.y + want.h),
        ];
        assert!(
            edges.iter().all(|(p, q)| (p - q).abs() <= BLOCK_EDGE),
            "{key}: icon {icon:?} against {want:?}"
        );
        let png = std::fs::read(dir.join(format!("{key}.png"))).unwrap();
        let (w, h, expected) = decode_png(&png);
        let mut list = out.list.clone();
        list.height = h as f32 / DPR;
        list.width = w as f32 / DPR;
        let pm = rasterize(&fonts, &list, DPR, &Limits::default()).unwrap();
        if let Some(d) = std::env::var_os("SOSIE_DUMP").map(PathBuf::from) {
            std::fs::create_dir_all(d.join(variant)).unwrap();
            std::fs::write(d.join(format!("{key}.png")), pm.to_png()).unwrap();
        }
        for (name, r) in [("icon", want), ("box", box_)] {
            let (diff, area) = count_off(&pm.rgba, &expected, &outside(&r, w, h), TOLERANCE);
            let share = diff as f64 / area.max(1) as f64;
            println!("{key}: {name} {share:.4}");
            assert!(share <= BROKEN_PAINT, "{key}: {name} {share}");
        }
    }
}

struct Paint {
    name: &'static str,
    limit: f64,
    shares: Vec<(String, f64)>,
}

impl Paint {
    fn new(name: &'static str, limit: f64) -> Paint {
        Paint {
            name,
            limit,
            shares: Vec::new(),
        }
    }

    fn add(&mut self, key: &str, (diff, area): (u64, u64)) {
        let share = diff as f64 / area.max(1) as f64;
        self.shares.push((key.to_string(), share));
    }

    fn check(&self, least: usize) {
        let Paint {
            name,
            limit,
            shares,
        } = self;
        let worst = shares.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        println!("{name} paint: {} boxes, worst {worst:?}", shares.len());
        assert!(shares.len() >= least, "{} {name} boxes", shares.len());
        let above: Vec<_> = shares.iter().filter(|(_, share)| share > limit).collect();
        assert!(above.is_empty(), "{name} boxes above {limit}: {above:#?}");
    }
}

#[test]
fn page_fixtures_within_the_gates() {
    let Some(dir) = bundle() else {
        println!("markdown page gates skipped: no bundle at target/goldens");
        return;
    };
    let dump = std::env::var_os("SOSIE_DUMP").map(PathBuf::from);
    let fonts = all_fonts();
    let limits = Limits::default();
    let mut pools = Pools::default();
    let mut failures: Vec<String> = Vec::new();
    let mut checkbox_paint = Paint::new("checkbox", CHECKBOX_PAINT);
    let mut emoji_paint = Paint::new("emoji", EMOJI_PAINT);
    let mut table_paint = Paint::new("table", TABLE_PAINT);
    let mut underline_paint = Paint::new("underline", UNDERLINE_PAINT);
    let mut image_paint = Paint::new("image", IMAGE_PAINT);
    let mut button_paint = Paint::new("copy button", COPY_BUTTON_PAINT);
    for f in fixtures().iter().filter(|f| f.suite == "parity") {
        for variant in VARIANTS {
            let key = format!("{variant}/{}", f.key);
            let cap: Capture = json(&format!("tests/golden/page/markdown/{key}.json"));
            let masked: f32 = cap.masks.iter().map(|m| m.rect.w * m.rect.h).sum();
            if masked > MASKED_SHARE * cap.frame.w * cap.frame.h {
                failures.push(format!(
                    "{key}: masks cover {masked} of {} px",
                    cap.frame.w * cap.frame.h
                ));
            }
            let opts = Options {
                page_y: cap.frame.y.rem_euclid(1.0),
                ..f.options(cap.frame.w, theme(variant))
            };
            let out = render_markdown(&fonts, &f.body_html, &opts)
                .unwrap_or_else(|e| panic!("{key}: {e}"));
            if (out.report.height - cap.frame.h).abs() > SURFACE_HEIGHT {
                failures.push(format!(
                    "{key}: height {} against {}",
                    out.report.height, cap.frame.h
                ));
            }
            let theirs: Vec<&Block> = cap
                .blocks
                .iter()
                .filter(|b| !b.screen_reader_only())
                .collect();
            let unseen = cap.blocks.len() - theirs.len();
            let ours = measured(&out.geometry.blocks, |b| b.tag);
            if theirs.len() != ours.len() {
                failures.push(format!(
                    "{key}: {} blocks against {}",
                    ours.len(),
                    theirs.len()
                ));
            } else {
                for (a, b) in ours.iter().zip(&theirs) {
                    let edges = [
                        (a.rect.x, b.rect.x),
                        (a.rect.y, b.rect.y),
                        (a.rect.x + a.rect.w, b.rect.x + b.rect.w),
                        (a.rect.y + a.rect.h, b.rect.y + b.rect.h),
                    ];
                    if a.tag != b.tag || edges.iter().any(|(p, q)| (p - q).abs() > BLOCK_EDGE) {
                        failures.push(format!(
                            "{key}: block {} {:?} against {} ({}, {}, {}, {})",
                            a.tag, a.rect, b.tag, b.rect.x, b.rect.y, b.rect.w, b.rect.h
                        ));
                    }
                }
            }
            let boxes = &out.geometry.checkboxes;
            if boxes.len() != cap.tasks.len() {
                failures.push(format!(
                    "{key}: {} checkboxes against {}",
                    boxes.len(),
                    cap.tasks.len()
                ));
            }
            for (a, b) in boxes.iter().zip(&cap.tasks) {
                let edges = [
                    (a.rect.x, b.rect.x),
                    (a.rect.y, b.rect.y),
                    (a.rect.x + a.rect.w, b.rect.x + b.rect.w),
                    (a.rect.y + a.rect.h, b.rect.y + b.rect.h),
                ];
                if a.checked != b.checked || edges.iter().any(|(p, q)| (p - q).abs() > BLOCK_EDGE) {
                    failures.push(format!(
                        "{key}: checkbox {} {:?} against {} ({}, {}, {}, {})",
                        a.checked, a.rect, b.checked, b.rect.x, b.rect.y, b.rect.w, b.rect.h
                    ));
                }
            }
            let images = &out.geometry.images;
            if images.len() != cap.images.len() {
                failures.push(format!(
                    "{key}: {} images against {}",
                    images.len(),
                    cap.images.len()
                ));
            }
            for (a, b) in images.iter().zip(&cap.images) {
                let edges = [
                    (a.x, b.x),
                    (a.y, b.y),
                    (a.x + a.w, b.x + b.w),
                    (a.y + a.h, b.y + b.h),
                ];
                if edges.iter().any(|(p, q)| (p - q).abs() > BLOCK_EDGE) {
                    failures.push(format!(
                        "{key}: image {a:?} against ({}, {}, {}, {})",
                        b.x, b.y, b.w, b.h
                    ));
                }
            }
            let buttons = &out.geometry.copy_buttons;
            let copies: Vec<&Rect> = cap
                .masks
                .iter()
                .filter(|m| m.sel == "clipboard-copy")
                .map(|m| &m.rect)
                .collect();
            if buttons.len() != copies.len() {
                failures.push(format!(
                    "{key}: {} copy buttons against {}",
                    buttons.len(),
                    copies.len()
                ));
            }
            for (a, b) in buttons.iter().zip(&copies) {
                let edges = [
                    (a.x, b.x),
                    (a.y, b.y),
                    (a.x + a.w, b.x + b.w),
                    (a.y + a.h, b.y + b.h),
                ];
                if edges.iter().any(|(p, q)| (p - q).abs() > BLOCK_EDGE) {
                    failures.push(format!("{key}: copy button {a:?} against {b:?}"));
                }
            }
            let texts = measured(&out.geometry.texts, |t| t.tag);
            let seen: Vec<&Text> = cap
                .texts
                .iter()
                .filter(|t| unseen == 0 || t.tag != "h2")
                .collect();
            if texts.len() != seen.len() {
                failures.push(format!(
                    "{key}: {} text blocks against {}",
                    texts.len(),
                    seen.len()
                ));
            } else {
                for (a, b) in texts.iter().zip(&seen) {
                    let ours: Vec<String> = a.lines.iter().map(|l| normalize(&l.text)).collect();
                    let chrome: Vec<String> = b.lines.iter().map(|l| normalize(&l.text)).collect();
                    if ours != chrome {
                        failures.push(format!("{key}: lines {ours:?} against {chrome:?}"));
                        continue;
                    }
                    for (l, m) in a.lines.iter().zip(&b.lines) {
                        if (l.width - m.w).abs() > LINE_WIDTH {
                            failures.push(format!(
                                "{key}: line {:?} width {} against {}",
                                m.text, l.width, m.w
                            ));
                        }
                        if matches!(b.tag.as_str(), "th" | "td") && (l.x - m.x).abs() > BLOCK_EDGE {
                            failures.push(format!(
                                "{key}: line {:?} x {} against {}",
                                m.text, l.x, m.x
                            ));
                        }
                    }
                }
            }
            let png = std::fs::read(dir.join(format!("{key}.png")))
                .unwrap_or_else(|e| panic!("{key}: {e}"));
            let (w, h, expected) = decode_png(&png);
            let mut list = out.list.clone();
            list.height = h as f32 / DPR;
            list.width = w as f32 / DPR;
            let pm =
                rasterize(&fonts, &list, DPR, &limits).unwrap_or_else(|e| panic!("{key}: {e}"));
            let mut mask = vec![false; (w * h) as usize];
            for m in &cap.masks {
                let (x0, y0) = (
                    (m.rect.x * DPR).floor().max(0.0) as u32,
                    (m.rect.y * DPR).floor().max(0.0) as u32,
                );
                let (x1, y1) = (
                    ((m.rect.x + m.rect.w) * DPR).ceil().min(w as f32) as u32,
                    ((m.rect.y + m.rect.h) * DPR).ceil().min(h as f32) as u32,
                );
                for y in y0..y1 {
                    for x in x0..x1 {
                        mask[(y * w + x) as usize] = true;
                    }
                }
            }
            let theme_name = &variant[..variant.find('-').unwrap_or(0)];
            let off = Off::between(&pm.rgba, &expected, &mask);
            pools.add("markdown", &format!("markdown/{theme_name}"), &key, off);
            let paint = |r: [f32; 4], tolerance| {
                let outside = common::outside(r, DPR, w, h);
                count_off(&pm.rgba, &expected, &outside, tolerance)
            };
            let area = |r: &Rect| [r.x, r.y, r.w, r.h];
            for t in &cap.tasks {
                checkbox_paint.add(&key, paint(area(&t.rect), STRICT_TOLERANCE));
            }
            for b in cap.blocks.iter().filter(|b| b.tag == "table") {
                table_paint.add(&key, paint(area(&b.rect), TOLERANCE));
            }
            let accent = match theme(variant) {
                Theme::Light => Rgba::rgb(9, 105, 218),
                Theme::Dark => Rgba::rgb(68, 147, 248),
            };
            for item in &list.items {
                match item {
                    Item::Fill { shape, color } if *color == accent && shape.rect.h <= 2.0 => {
                        let r = shape.rect;
                        underline_paint.add(&key, paint([r.x, r.y, r.w, r.h], TOLERANCE));
                    }
                    Item::Glyphs {
                        face,
                        size,
                        x,
                        baseline,
                        glyphs,
                        ..
                    } if fonts.face(*face).is_some_and(|f| f.is_emoji()) => {
                        for g in glyphs {
                            let r = [x + g.x, baseline - size, 1.25 * size, 1.25 * size];
                            emoji_paint.add(&key, paint(r, TOLERANCE));
                        }
                    }
                    _ => {}
                }
            }
            for r in &copies {
                button_paint.add(&key, paint(area(r), TOLERANCE));
            }
            for r in &cap.images {
                image_paint.add(&key, paint(area(r), TOLERANCE));
            }
            if let Some(d) = &dump {
                let out_dir = d.join(variant);
                std::fs::create_dir_all(&out_dir).expect("dump dir");
                std::fs::write(out_dir.join(format!("{}.png", f.key)), pm.to_png()).expect("dump");
            }
        }
    }
    pools.report("markdown.json", json!({ "failures": failures }));
    assert_eq!(pools.captures(), PARITY_FIXTURES * VARIANTS.len());
    checkbox_paint.check(MIN_CHECKBOXES);
    emoji_paint.check(MIN_EMOJI);
    table_paint.check(MIN_TABLES);
    underline_paint.check(MIN_UNDERLINES);
    button_paint.check(COPY_BUTTONS);
    image_paint.check(MIN_IMAGES);
    assert!(
        failures.is_empty(),
        "{} geometry failures: {failures:#?}",
        failures.len()
    );
    pools.check();
    pools.check_spec("Markdown pages");
}

#[derive(Deserialize)]
struct AlertColors {
    border: [u8; 3],
    title: [u8; 3],
}

#[derive(Deserialize)]
struct Alerts {
    #[serde(rename = "bodyHtml")]
    body_html: String,
    github: BTreeMap<String, BTreeMap<String, AlertColors>>,
}

#[test]
fn alerts_draw_border_icon_and_title_in_githubs_colors() {
    let fonts = all_fonts();
    let alerts: Alerts = json("tests/fixtures/github/alerts.json");
    for (variant, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        let out = render_markdown(&fonts, &alerts.body_html, &Options::new(800.0, theme))
            .unwrap_or_else(|e| panic!("{variant}: {e}"));
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
        let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).expect("rasterize");
        let count = |x0: f32, x1: f32, y0: f32, y1: f32, rgb: [u8; 3]| {
            let px = |v: f32| (v * DPR).round() as u32;
            (px(y0)..px(y1))
                .flat_map(|y| (px(x0)..px(x1)).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    let i = ((y * pm.width + x) * 4) as usize;
                    pm.rgba[i..i + 4] == [rgb[0], rgb[1], rgb[2], 255]
                })
                .count()
        };
        let mask = |x0: f32, y0: f32, rgb: [u8; 3]| -> Vec<bool> {
            let (x0, y0) = ((x0 * DPR) as u32, (y0 * DPR).round() as u32);
            let side = (16.0 * DPR) as u32;
            (y0..y0 + side)
                .flat_map(|y| (x0..x0 + side).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let i = ((y * pm.width + x) * 4) as usize;
                    pm.rgba[i..i + 3] == rgb
                })
                .collect()
        };
        let mut icons = std::collections::BTreeSet::new();
        let geo = &out.geometry;
        assert_eq!(geo.blocks.len(), geo.texts.len(), "one text per paragraph");
        for (kind, label) in [
            ("note", "Note"),
            ("tip", "Tip"),
            ("important", "Important"),
            ("warning", "Warning"),
            ("caution", "Caution"),
        ] {
            let want = &alerts.github[variant][kind];
            let i = geo
                .texts
                .iter()
                .position(|t| t.lines.len() == 1 && t.lines[0].text == label)
                .unwrap_or_else(|| panic!("{variant} {kind}: no title line"));
            let row = geo.blocks[i].rect;
            let line = &geo.texts[i].lines[0];
            let (top, bottom) = (row.y, row.y + row.h);
            let border = count(0.0, 3.0, top, bottom, want.border);
            assert_eq!(
                border,
                (3.0 * DPR * row.h * DPR) as usize,
                "{variant} {kind}: border pixels"
            );
            assert!(
                count(19.0, 35.0, top, bottom, want.title) > 20,
                "{variant} {kind}: no octicon in the title color"
            );
            icons.insert(mask(19.0, top, want.title));
            assert!(
                count(line.x, line.x + line.width, top, bottom, want.title) > 20,
                "{variant} {kind}: no title text in the title color"
            );
        }
        assert_eq!(icons.len(), 5, "{variant}: each kind has its own octicon");
        let note: Vec<String> = geo.texts[1]
            .lines
            .iter()
            .map(|l| normalize(&l.text))
            .collect();
        assert_eq!(
            note,
            [
                "Useful information that users should know.",
                "A second line after a soft break."
            ],
            "{variant}: the br inside the alert breaks the line"
        );
    }
}

#[derive(Deserialize)]
struct CommitLinks {
    cases: Vec<CommitLinkCase>,
}

#[derive(Deserialize)]
struct CommitLinkCase {
    key: String,
    #[serde(rename = "markdownHtml")]
    markdown_html: String,
    github: BTreeMap<String, CommitLinkPage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitLinkPage {
    body_width: f32,
    links: Vec<CommitLink>,
}

#[derive(Deserialize)]
struct CommitLink {
    text: String,
    a: CommitLinkStyle,
    tt: CommitShaStyle,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitLinkStyle {
    font_size: f32,
    font_weight: u16,
    color: [u8; 3],
    decoration: String,
    lines: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitShaStyle {
    font_size: f32,
    font_weight: u16,
    color: [u8; 3],
    background: [f32; 4],
    padding: [f32; 4],
    radius: f32,
    boxes: usize,
}

#[test]
fn commit_links_draw_like_github() {
    let fonts = all_fonts();
    let fixture: CommitLinks = json("tests/fixtures/github/commit-links.json");
    let rgba = |[r, g, b]: [u8; 3]| Rgba { r, g, b, a: 255 };
    let close = |a: f32, b: f32| (a - b).abs() < 0.01;
    let mut checked = 0;
    for case in &fixture.cases {
        for (variant, page) in &case.github {
            let at = format!("{} {variant}", case.key);
            let theme = if variant.starts_with("dark") {
                Theme::Dark
            } else {
                Theme::Light
            };
            let opts = Options {
                origin: Origin::MarkdownEndpoint,
                ..Options::new(page.body_width, theme)
            };
            let out = render_markdown(&fonts, &case.markdown_html, &opts)
                .unwrap_or_else(|e| panic!("{at}: {e}"));
            assert!(
                out.report.warnings.is_empty(),
                "{at}: {:?}",
                out.report.warnings
            );
            let lines: Vec<String> = out
                .geometry
                .texts
                .iter()
                .flat_map(|t| &t.lines)
                .map(|l| l.text.trim_end().to_string())
                .collect();
            let (a, tt) = (&page.links[0].a, &page.links[0].tt);
            let color = rgba(a.color);
            assert_eq!(rgba(tt.color), color, "{at}: tt color");
            assert_eq!(a.decoration, "underline", "{at}");
            let (mut sans, mut mono) = (0, 0);
            for item in &out.list.items {
                let Item::Glyphs {
                    face,
                    size,
                    color: c,
                    x,
                    baseline,
                    glyphs,
                    ..
                } = item
                else {
                    continue;
                };
                let (Some(first), Some(last)) = (glyphs.first(), glyphs.last()) else {
                    continue;
                };
                if *c != color {
                    continue;
                }
                let face = fonts.face(*face).expect("face");
                let want = if face.family() == Family::LiberationMono {
                    mono += glyphs.len();
                    (tt.font_size, tt.font_weight)
                } else {
                    sans += glyphs.len();
                    (a.font_size, a.font_weight)
                };
                assert!(close(*size, want.0), "{at}: size {size}, GitHub {}", want.0);
                assert_eq!(face.weight(), want.1, "{at}: weight at size {size}");
                let pieces: Vec<sosie_core::Rect> = out
                    .list
                    .items
                    .iter()
                    .filter_map(|u| match u {
                        Item::Fill { shape, color: uc }
                            if *uc == color
                                && shape.rect.y > *baseline
                                && shape.rect.y < baseline + size / 2.0 =>
                        {
                            Some(shape.rect)
                        }
                        _ => None,
                    })
                    .collect();
                let underlined = pieces.iter().any(|r| r.x <= x + first.x + 0.01)
                    && pieces.iter().any(|r| r.x + r.w >= x + last.x);
                assert!(underlined, "{at}: no underline at size {size}");
            }
            let (mut boxes, mut text, mut shas) = (0, 0, 0);
            for link in &page.links {
                let sha = link.text.rsplit('@').next().unwrap_or_default();
                text += link.text.chars().count() - sha.chars().count();
                shas += sha.chars().count();
                boxes += link.tt.boxes;
                let found = match link.a.lines.as_slice() {
                    [one] => lines.iter().any(|l| l.contains(one.as_str())),
                    [head, tail] => lines
                        .windows(2)
                        .any(|w| w[0].ends_with(head.as_str()) && w[1].starts_with(tail.as_str())),
                    other => panic!("{at}: {other:?}"),
                };
                assert!(
                    found,
                    "{at}: GitHub breaks {:?}, sosie {lines:?}",
                    link.a.lines
                );
            }
            assert_eq!((sans, mono), (text, shas), "{at}: link and sha glyphs");
            let [r, g, b, alpha] = tt.background;
            let background = Rgba {
                r: r as u8,
                g: g as u8,
                b: b as u8,
                a: (alpha * 255.0).round() as u8,
            };
            let drawn: Vec<_> = out
                .list
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Fill { shape, color } if *color == background => Some(*shape),
                    _ => None,
                })
                .collect();
            assert_eq!(drawn.len(), boxes, "{at}: tt boxes");
            for shape in drawn {
                let r = shape.rect;
                assert!(
                    close(shape.radii.tl.x, tt.radius) && close(shape.radii.tl.y, tt.radius),
                    "{at}: radius {:?}",
                    shape.radii
                );
                let (face, size, x, glyphs) = out
                    .list
                    .items
                    .iter()
                    .find_map(|item| match item {
                        Item::Glyphs {
                            face,
                            size,
                            x,
                            glyphs,
                            ..
                        } if glyphs
                            .first()
                            .is_some_and(|g| x + g.x > r.x && x + g.x < r.x + r.w) =>
                        {
                            Some((*face, *size, *x, glyphs))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{at}: no sha in {r:?}"));
                let pitch = (glyphs[glyphs.len() - 1].x - glyphs[0].x) / (glyphs.len() - 1) as f32;
                let left = x + glyphs[0].x - r.x;
                let right = r.x + r.w - (x + glyphs[glyphs.len() - 1].x + pitch);
                let (ascent, descent) = fonts.face(face).expect("face").rounded_metrics(size, true);
                let vertical = (r.h - ascent - descent) / 2.0;
                for (side, drawn, github) in [
                    ("left", left, tt.padding[3]),
                    ("right", right, tt.padding[1]),
                    ("vertical", vertical, tt.padding[0]),
                ] {
                    assert!(
                        (drawn - github).abs() <= 0.75,
                        "{at}: {side} padding {drawn}, GitHub {github}"
                    );
                }
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 16);
}

#[test]
fn content_wider_than_the_body_is_clipped_and_reported() {
    let fonts = all_fonts();
    let by_key = |key: &str| {
        fixtures()
            .into_iter()
            .find(|f| f.key == key)
            .unwrap_or_else(|| panic!("no fixture {key}"))
            .body_html
    };
    for (key, elements, width, clipped) in [
        ("t05-table-overflow", &["table"][..], 454.0, 7),
        ("t05-table-overflow", &[], 1_400.0, 0),
        ("m43-pre-long-line", &["clipboard-copy", "pre"], 454.0, 1),
        ("t03-table-results", &[], 454.0, 0),
    ] {
        let out = render_markdown(&fonts, &by_key(key), &Options::new(width, Theme::Light))
            .unwrap_or_else(|e| panic!("{key}: {e}"));
        let flagged: Vec<&str> = out
            .report
            .warnings
            .iter()
            .filter(|w| w.code.as_str() == "overflow-clipped")
            .map(|w| w.element.as_str())
            .collect();
        assert_eq!(flagged, elements, "{key} at {width}");
        assert_eq!(out.report.clipped_lines, clipped, "{key} at {width}");
        let table = out.geometry.blocks.iter().find(|b| b.tag == "table");
        if let Some(t) = table {
            assert!(
                t.rect.w <= width,
                "{key}: table {} wider than {width}",
                t.rect.w
            );
        }
    }
}

#[test]
fn a_wide_table_in_a_quote_paints_nothing_right_of_the_quote_content() {
    let fonts = all_fonts();
    let table = fixtures()
        .into_iter()
        .find(|f| f.key == "t05-table-overflow")
        .expect("t05 fixture")
        .body_html;
    let width = 454.0;
    for theme in [Theme::Light, Theme::Dark] {
        let html = format!("<blockquote>{table}</blockquote>");
        let out = render_markdown(&fonts, &html, &Options::new(width, theme)).expect("render");
        assert!(out.report.clipped_lines > 0);
        let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).expect("rasterize");
        let background = match theme {
            Theme::Light => [255, 255, 255, 255],
            Theme::Dark => [13, 17, 23, 255],
        };
        let edge = ((width - 14.0) * DPR) as u32;
        let leaked = (0..pm.height)
            .flat_map(|y| (edge..pm.width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let i = ((y * pm.width + x) * 4) as usize;
                pm.rgba[i..i + 4] != background[..]
            })
            .count();
        assert_eq!(leaked, 0, "{theme:?}: pixels right of the quote content");
    }
}

#[derive(Deserialize)]
struct MarkerCase {
    key: String,
    html: String,
    width: f32,
    dpr: f32,
    #[serde(rename = "markerRows")]
    marker_rows: [u32; 2],
    columns: Option<[u32; 2]>,
    #[serde(rename = "tableTop")]
    table_top: Option<f32>,
    #[serde(rename = "nextItem")]
    next_item: Option<f32>,
}

#[derive(Deserialize)]
struct MarkerCases {
    cases: Vec<MarkerCase>,
}

#[test]
fn a_list_marker_sits_on_the_first_table_row_baseline() {
    let fonts = all_fonts();
    let probe: MarkerCases = json("tests/fixtures/github/table-markers.json");
    for case in &probe.cases {
        let opts = Options {
            dpr: case.dpr,
            ..Options::new(case.width, Theme::Light)
        };
        let out = render_markdown(&fonts, &case.html, &opts)
            .unwrap_or_else(|e| panic!("{}: {e}", case.key));
        let top = |tag: &str, nth: usize| {
            out.geometry
                .blocks
                .iter()
                .filter(|b| b.tag == tag)
                .nth(nth)
                .map(|b| b.rect.y)
        };
        if let Some(want) = case.table_top {
            assert_eq!(top("table", 0), Some(want), "{}: table top", case.key);
        }
        if let Some(want) = case.next_item {
            assert_eq!(top("li", 1), Some(want), "{}: next item top", case.key);
        }
        let pm = rasterize(&fonts, &out.list, case.dpr, &Limits::default()).expect("rasterize");
        let [left, right] = case.columns.unwrap_or([0, (28.0 * case.dpr) as u32 - 2]);
        let marked = |y: &u32| {
            (left..right).any(|x| {
                let i = ((y * pm.width + x) * 4) as usize;
                pm.rgba[i..i + 3].iter().map(|&c| u32::from(c)).sum::<u32>() < 3 * 128
            })
        };
        let first = (0..pm.height).find(marked).expect("a marker");
        let last = (first..pm.height).take_while(marked).last().unwrap();
        assert_eq!([first, last], case.marker_rows, "{}: marker rows", case.key);
    }
}

#[derive(Deserialize)]
struct CellBox {
    tag: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    #[serde(rename = "textX")]
    text_x: Option<f32>,
}

#[derive(Deserialize)]
struct CellVariant {
    theme: String,
    width: f32,
    blocks: Vec<CellBox>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CellCase {
    key: String,
    html: String,
    endpoint_html: Option<String>,
    variants: [CellVariant; 4],
}

#[derive(Deserialize)]
struct CellCases {
    cases: Vec<CellCase>,
}

#[test]
fn a_table_below_a_cell_is_flattened_once() {
    let fonts = all_fonts();
    let nest = |depth: usize| {
        "<table><tbody><tr><td><ul><li>".repeat(depth)
            + "x"
            + &"</li></ul></td></tr></tbody></table>".repeat(depth)
    };
    for depth in [2, 18] {
        let out = render_markdown(&fonts, &nest(depth), &Options::new(454.0, Theme::Light))
            .expect("render");
        let text: String = out
            .geometry
            .texts
            .iter()
            .flat_map(|t| &t.lines)
            .map(|line| line.text.as_str())
            .collect();
        assert_eq!(text, "x", "depth {depth}");
        assert!(
            out.report
                .warnings
                .iter()
                .any(|w| w.code == WarningCode::UnsupportedElement && w.element == "table"),
            "depth {depth}: {:?}",
            out.report.warnings
        );
    }
}

#[test]
fn unsupported_blocks_in_cell_lists_keep_their_text_once() {
    let fonts = all_fonts();
    let opts = Options {
        origin: Origin::MarkdownEndpoint,
        ..Options::new(454.0, Theme::Light)
    };
    for (tag, item, expected) in [
        (
            "blockquote",
            "<p>Intro.</p><blockquote>\n<p>A quote within the list item.</p>\n</blockquote>",
            &["Intro.", "A quote within the list item."][..],
        ),
        ("hr", "<p>First item.</p><hr>", &["First item."][..]),
    ] {
        let html = format!(
            r#"<markdown-accessiblity-table><table role="table"><tbody><tr><td>
<ul><li>{item}</li><li>Final item.</li></ul>
</td><td>Neighbor</td></tr></tbody></table></markdown-accessiblity-table>"#
        );
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        let warnings: Vec<_> = out
            .report
            .warnings
            .iter()
            .map(|w| (w.code, w.element.as_str()))
            .collect();
        assert_eq!(warnings, [(WarningCode::UnsupportedElement, tag)]);
        let lines: Vec<_> = out
            .geometry
            .texts
            .iter()
            .flat_map(|t| &t.lines)
            .map(|l| l.text.trim())
            .collect();
        assert_eq!(
            lines,
            [expected, &["Final item.", "Neighbor"]].concat(),
            "{tag}"
        );
        assert!(!out.geometry.blocks.iter().any(|b| b.tag == tag));
    }
}

#[test]
fn details_in_table_cells_size_and_paint_only_visible_content() {
    let fonts = all_fonts();
    for origin in [Origin::MarkdownEndpoint, Origin::Posted] {
        let opts = Options {
            origin,
            ..Options::new(324.0, Theme::Light)
        };
        for (tag, height) in [("td", 35.0), ("th", 51.0)] {
            let render = |open: &str, body: &str| {
                let html = format!(
                    r#"<markdown-accessiblity-table><table role="table"><tbody><tr><{tag}><details{open}><summary>Cell title</summary>{body}</details></{tag}></tr></tbody></table></markdown-accessiblity-table>"#
                );
                let out = render_markdown(&fonts, &html, &opts).unwrap();
                assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
                out
            };
            let body = "<p>Hidden cell body</p>";
            let closed = render("", body);
            let open = render(" open", body);
            let table = closed.geometry.blocks[0].rect;
            assert_eq!(table.h, height);
            assert_eq!(closed.list, render("", "<p></p>").list);
            assert_eq!(open.geometry.blocks[0].rect.h, 72.0);
            assert_eq!(open.geometry.texts[1].lines[0].text, "Hidden cell body");
            let title_width = 14.828125 + closed.geometry.texts[0].lines[0].width;
            assert_eq!(table.w, 28.0 + (title_width * 64.0).ceil() / 64.0);
            for out in [&closed, &open] {
                let line = &out.geometry.texts[0].lines[0];
                assert_eq!(line.text, "Cell title");
                let marker = out
                    .list
                    .items
                    .iter()
                    .find_map(|item| match item {
                        Item::Polygons { polygons, .. } => Some(polygons[0][0][0]),
                        _ => None,
                    })
                    .unwrap();
                let space = out.geometry.blocks[0].rect.w - 28.0 - title_width;
                let offset = if tag == "th" {
                    (space * 32.0).floor() / 64.0
                } else {
                    0.0
                };
                assert_eq!(marker, 14.0 + offset);
                assert_eq!(line.x - marker, 14.828125);
            }
        }
    }
}

#[test]
fn wrapped_summary_headings_follow_the_cell_alignment() {
    let fonts = all_fonts();
    let opts = Options::new(324.0, Theme::Light);
    let title = "A summary heading long enough to wrap at the narrow width and at the wide width of the comment box";
    for (tag, align, expected) in [
        ("td", "", [14.0, 14.0, 14.0]),
        ("th", "", [17.21875, 35.796875, 69.578125]),
        ("td", " align=right", [20.4375, 57.59375, 125.171875]),
    ] {
        let html = format!(
            "<table><tr><{tag}{align}><details><summary><h4 dir=auto>{title}</h4></summary></details></{tag}></tr></table>"
        );
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        let lines = &out.geometry.texts[0].lines;
        assert_eq!(lines.len(), expected.len());
        for (line, x) in lines.iter().zip(expected) {
            assert!(
                (line.x - x).abs() < 1.0 / 64.0,
                "{tag}{align}: {} vs {x}",
                line.x
            );
        }
    }
}

#[test]
fn a_summary_heading_wraps_inside_a_cell_list() {
    let fonts = all_fonts();
    let html = "<table><tr><td><ul><li><details><summary><h3>Release notes for the next stable version</h3></summary>Hidden</details></li></ul></td></tr></table>";
    let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    let title = &out.geometry.texts[0];
    assert_eq!(title.tag, "summary");
    assert_eq!(title.lines.len(), 2);
    assert_eq!(title.lines[0].x, 42.0);
}

#[test]
fn only_table_headers_keep_the_last_blocks_bottom_margin() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    for (block, header, body) in [
        ("<p>Header</p>", 51.0, 35.0),
        ("<ul><li>First</li><li>Second</li></ul>", 75.5, 59.5),
    ] {
        for (tag, height) in [("th", header), ("td", body)] {
            let html = format!("<table><tr><{tag}>{block}</{tag}></tr></table>");
            let out = render_markdown(&fonts, &html, &opts).unwrap();
            assert!(out.report.warnings.is_empty(), "{html}");
            assert_eq!(out.geometry.blocks[0].rect.h, height, "{html}");
        }
    }
}

#[test]
fn a_loose_list_keeps_its_last_paragraph_margin_inside_the_cell() {
    let fonts = all_fonts();
    let html = "<table><tr><td><ul><li><p>First item.</p></li><li><p>Second item.</p></li>\
                </ul></td><td>Neighbor</td></tr></table>";
    for surface in [Surface::Issue, Surface::PullRequestDescription] {
        let opts = Options {
            surface,
            ..Options::new(454.0, Theme::Light)
        };
        let out = render_markdown(&fonts, html, &opts).unwrap();
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
        assert_eq!(out.geometry.blocks[0].rect.h, 104.0, "{surface:?}");
    }
}

fn cell_tasks(second: &str) -> String {
    format!(
        r#"<ul class="contains-task-list">
<li class="task-list-item"><input type="checkbox" disabled="" class="task-list-item-checkbox" checked=""> Compile</li>
<li class="task-list-item"><input type="checkbox" disabled="" class="task-list-item-checkbox"> {second}</li>
</ul>"#
    )
}

#[test]
fn a_mixed_task_cell_measures_only_its_fallback_text() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let render = |cell: &str| {
        let html = format!("<table><tr><td>{cell}</td><td>Neighbor</td></tr></table>");
        render_markdown(&fonts, &html, &opts).unwrap()
    };
    let tasks = cell_tasks(r#"<strong>Run</strong> <a href="https://example.com/"><img src="https://example.com/badge.png" alt="tests"></a>"#)
        .replacen("</li>", "</li>\n<li>ordinary</li>", 1);
    let out = render(&tasks);
    let plain = render("<p>Compile ordinary Run tests</p>");
    assert_eq!(out.geometry.blocks[0].rect, plain.geometry.blocks[0].rect);
    assert_eq!(out.geometry.texts[0].lines, plain.geometry.texts[0].lines);
    let warnings: Vec<_> = out
        .report
        .warnings
        .iter()
        .map(|w| (w.code, w.element.as_str()))
        .collect();
    assert_eq!(
        warnings,
        [
            (WarningCode::UnsupportedElement, "img"),
            (WarningCode::UnsupportedElement, "ul")
        ]
    );
    for tag in ["ul.contains-task-list", "strong", "a", "img"] {
        assert!(
            out.outcomes.iter().any(|o| o.element == tag
                && o.dispatch == Dispatch::Fallback(WarningCode::UnsupportedElement)),
            "{tag}"
        );
    }
}

#[test]
fn a_task_column_reserves_the_controls_on_each_surface() {
    let fonts = all_fonts();
    let html = format!(
        "<table><tr><td>{}</td></tr></table>",
        cell_tasks("Run tests")
    );
    for (surface, width, expected) in [
        (Surface::Issue, 454.0, (157.078125, 74.0)),
        (Surface::PullRequestDescription, 382.0, (115.921875, 65.0)),
        (Surface::PullRequestDescription, 324.0, (115.921875, 65.0)),
        (Surface::PullRequest, 382.0, (116.921875, 60.0)),
    ] {
        let opts = Options {
            surface,
            ..Options::new(width, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
        let table = out.geometry.blocks[0].rect;
        assert_eq!(
            (f64::from(table.w), table.h),
            expected,
            "{surface:?} at {width}"
        );
        assert_eq!(out.geometry.checkboxes.len(), 2);
    }
}

#[test]
fn task_handles_need_a_second_task_in_the_description_not_in_the_cell() {
    let fonts = all_fonts();
    let task = r#"<ul class="contains-task-list"><li class="task-list-item"><input type="checkbox" disabled="" class="task-list-item-checkbox"> Compile</li></ul>"#;
    let table = format!("<table><tr><td>{task}</td></tr></table>");
    let opts = Options {
        surface: Surface::PullRequestDescription,
        ..Options::new(382.0, Theme::Light)
    };
    for (html, height) in [(table.clone(), 39.0), (format!("{table}{task}"), 40.0)] {
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert_eq!(out.geometry.blocks[0].rect.h, height);
    }
}

#[test]
fn task_labels_align_to_the_right_edge_of_the_cell_before_the_actions() {
    let fonts = all_fonts();
    let tasks = cell_tasks("Run a substantially wider test in the terminal");
    let html = format!("<table><tr><td align=\"right\">{tasks}</td></tr>\
                        <tr><td>The longest plain text row keeps this cell wide, with spare space for checking task alignment.</td></tr></table>");
    for (surface, width, height, expected) in [
        (Surface::Issue, 454.0, 129.0, &[353.859375, 114.5][..]),
        (
            Surface::Issue,
            324.0,
            170.0,
            &[223.859375, 68.9375, 197.203125][..],
        ),
        (
            Surface::PullRequestDescription,
            382.0,
            120.0,
            &[310.21875, 70.859375][..],
        ),
        (
            Surface::PullRequestDescription,
            324.0,
            161.0,
            &[252.21875, 72.046875, 254.4375][..],
        ),
    ] {
        let opts = Options {
            surface,
            ..Options::new(width, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert_eq!(
            out.geometry.blocks[0].rect.h, height,
            "{surface:?} at {width}"
        );
        let starts: Vec<_> = out
            .geometry
            .texts
            .iter()
            .filter(|t| matches!(t.tag, "task" | "li"))
            .flat_map(|t| &t.lines)
            .map(|l| f64::from(l.x))
            .collect();
        assert_eq!(starts, expected, "width {width}");
    }
}

#[test]
fn a_table_counts_code_clipped_after_leading_spaces() {
    let fonts = all_fonts();
    let line = format!("{}clipped", " ".repeat(70));
    let pre = format!("<pre lang=\"text\" class=\"notranslate\"><code class=\"notranslate\">{line}\n</code></pre>");
    let posted = format!(
        r#"<div class="snippet-clipboard-content notranslate position-relative overflow-auto" data-snippet-clipboard-copy-content="{line}">{pre}</div>"#
    );
    for (origin, block) in [(Origin::MarkdownEndpoint, pre), (Origin::Posted, posted)] {
        let html = format!("<table><tr><td>{block}</td></tr></table>");
        let opts = Options {
            origin,
            ..Options::new(454.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        let warnings: Vec<_> = out
            .report
            .warnings
            .iter()
            .map(|w| (w.code, w.element.as_str()))
            .collect();
        assert_eq!(warnings, [(WarningCode::OverflowClipped, "table")]);
        assert_eq!(out.report.clipped_lines, 1, "{origin:?}");
    }
}

#[test]
fn blocks_inside_table_cells_take_chromiums_boxes() {
    let fonts = all_fonts();
    let probe: CellCases = json("tests/fixtures/github/table-cells.json");
    let mut wrong = Vec::new();
    for case in &probe.cases {
        for v in &case.variants {
            let theme = if v.theme == "dark" {
                Theme::Dark
            } else {
                Theme::Light
            };
            let opts = Options {
                dpr: 2.0,
                ..Options::new(v.width, theme)
            };
            let out = render_markdown(&fonts, &case.html, &opts).expect("render");
            let at = format!("{} {} {}", case.key, v.theme, v.width);
            if let Some(html) = &case.endpoint_html {
                let opts = Options {
                    origin: Origin::MarkdownEndpoint,
                    ..opts
                };
                let endpoint = render_markdown(&fonts, html, &opts).expect("render endpoint");
                assert_eq!(endpoint.geometry, out.geometry, "{at}: endpoint geometry");
                assert_eq!(
                    endpoint.report.warnings, out.report.warnings,
                    "{at}: warnings"
                );
            }
            let lost: Vec<_> = out
                .report
                .warnings
                .iter()
                .filter(|w| w.code != WarningCode::OverflowClipped)
                .collect();
            if !lost.is_empty() {
                wrong.push(format!("{at}: {lost:?}"));
            }
            let got: Vec<_> = out
                .geometry
                .blocks
                .iter()
                .filter(|b| v.blocks.iter().any(|c| c.tag == b.tag))
                .collect();
            let tags = |b: &[&str]| b.join(" ");
            assert_eq!(
                tags(&got.iter().map(|b| b.tag).collect::<Vec<_>>()),
                tags(&v.blocks.iter().map(|b| b.tag.as_str()).collect::<Vec<_>>()),
                "{at}: blocks"
            );
            let starts: Vec<f32> = out
                .geometry
                .texts
                .iter()
                .filter(|t| matches!(t.tag, "p" | "pre"))
                .map(|t| t.lines[0].x)
                .collect();
            let chromium: Vec<f32> = v.blocks.iter().filter_map(|b| b.text_x).collect();
            let off = starts.len() != chromium.len()
                || starts
                    .iter()
                    .zip(&chromium)
                    .any(|(s, c)| (s - c).abs() > 0.01);
            if off {
                wrong.push(format!("{at}: text at {starts:?}, Chromium {chromium:?}"));
            }
            for (g, c) in got.iter().zip(&v.blocks) {
                let r = g.rect;
                let off = [r.x - c.x, r.y - c.y, r.w - c.w, r.h - c.h];
                if off.iter().any(|d| d.abs() > 0.01) {
                    wrong.push(format!(
                        "{at}: {} at ({}, {}, {}, {}), Chromium ({}, {}, {}, {})",
                        c.tag, r.x, r.y, r.w, r.h, c.x, c.y, c.w, c.h
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[derive(Deserialize)]
struct HeadingCases {
    cases: Vec<HeadingCase>,
}

#[derive(Deserialize)]
struct HeadingCase {
    scale: f32,
    h1: f32,
    h2: f32,
}

#[test]
fn headings_resolve_their_padding_against_the_scaled_font_size() {
    let fonts = all_fonts();
    let probe: HeadingCases = json("tests/fixtures/github/heading-padding.json");
    for case in &probe.cases {
        let opts = Options {
            font_scale: case.scale,
            ..Options::new(800.0, Theme::Light)
        };
        let border = case.scale;
        for (tag, chromium) in [("h1", case.h1), ("h2", case.h2)] {
            let out = render_markdown(&fonts, &format!("<{tag}>Heading</{tag}>"), &opts).unwrap();
            let got = out.geometry.blocks[0].rect.h;
            let want = chromium - 1.0 + border;
            assert!(
                (got - want).abs() <= 1e-4,
                "{tag} at font scale {}: {got} against {want}",
                case.scale
            );
        }
    }
}

fn body() -> &'static str {
    "<p>text</p>"
}

#[test]
fn html_above_the_field_limit_fails_before_parsing() {
    let fonts = Fonts::new();
    let limits = Limits::default();
    let at = format!("<!--{}-->", "a".repeat(limits.max_html_bytes - 7));
    let got = render_markdown(&fonts, &at, &Options::new(454.0, Theme::Light)).map(|_| ());
    assert!(got.is_ok(), "{got:?}");
    let above = format!("{at} ");
    assert_eq!(
        render_markdown(&fonts, &above, &Options::new(454.0, Theme::Light)).map(|_| ()),
        Err(MarkdownError::Limit(LimitError::Html {
            bytes: limits.max_html_bytes + 1,
            max: limits.max_html_bytes
        }))
    );
}

#[test]
fn nesting_above_the_limit_fails() {
    let fonts = Fonts::new();
    let max = Limits::default().max_nesting;
    let nest = |n: usize| format!("{}x{}", "<blockquote>".repeat(n), "</blockquote>".repeat(n));
    let got = render_markdown(&fonts, &nest(max), &Options::new(454.0, Theme::Light)).map(|_| ());
    assert!(got.is_ok(), "{got:?}");
    assert_eq!(
        render_markdown(&fonts, &nest(max + 1), &Options::new(454.0, Theme::Light)).map(|_| ()),
        Err(MarkdownError::Limit(LimitError::Nesting {
            depth: max + 1,
            max
        }))
    );
}

#[test]
fn nesting_stops_the_parse_near_the_limit() {
    let fonts = Fonts::new();
    let max = Limits::default().max_nesting;
    for body in ["<div>".repeat(200_000), "<b><i><div></b>".repeat(20_000)] {
        let got = render_markdown(&fonts, &body, &Options::new(454.0, Theme::Light));
        let Err(MarkdownError::Limit(LimitError::Nesting { depth, .. })) = got else {
            panic!("{got:?}");
        };
        assert!(depth > max && depth < 2 * max, "{depth}");
    }
}

#[test]
fn a_byte_order_mark_never_joins_a_tag() {
    let fonts = Fonts::new();
    let body = format!("<p>{}<\u{feff}b zz>x</p>", "y ".repeat(254));
    assert_eq!(body.find('\u{feff}'), Some(512));
    let out = render_markdown(&fonts, &body, &Options::new(454.0, Theme::Light)).unwrap();
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
}

#[test]
fn attributes_above_the_limit_fail() {
    let fonts = Fonts::new();
    let render =
        |body: &str| render_markdown(&fonts, body, &Options::new(454.0, Theme::Light)).map(|_| ());
    let names = |n: usize| (0..n).map(|i| format!(" a{i}")).collect::<String>();
    let most = render(&format!("<p{}>x</p>", names(8_192)));
    assert!(most.is_ok(), "{most:?}");
    let over = names(8_193);
    for (name, body) in [
        ("one tag", format!("<p{over}>x</p>")),
        ("a tag without an end", format!("<p{over}")),
        ("an end tag", format!("<p>x</p{over}>")),
        (
            "after a tag in quotes",
            format!("<p x=\"<b y=\"{over}>x</p>"),
        ),
        (
            "after a tag in single quotes",
            format!("<p x='<b y='{over}>x</p>"),
        ),
        ("two tags", format!("<p{0}>x</p><p{0}>x</p>", names(6_000))),
    ] {
        let got = render(&body);
        assert!(
            matches!(
                got,
                Err(MarkdownError::Limit(LimitError::Attributes { .. }))
            ),
            "{name}: {got:?}"
        );
    }
}

#[test]
fn copies_of_open_tags_above_the_limit_fail() {
    let fonts = Fonts::new();
    let render =
        |body: &str| render_markdown(&fonts, body, &Options::new(454.0, Theme::Light)).map(|_| ());
    let open: String = (0..100).map(|i| format!("<b a{i}>")).collect();
    let plain = "<b><big><code><em><i><s><small><strike><strong><tt><u>".repeat(3);
    let names: String = (0..2_000).map(|i| format!(" a{i}")).collect();
    let value = "v".repeat(10_000);
    let few = render(&format!("<p>{open}</p>{}", "<p>x</p>".repeat(20)));
    assert!(few.is_ok(), "{few:?}");
    for (name, body) in [
        (
            "elements",
            format!("<p>{open}</p>{}", "<p>x</p>".repeat(100)),
        ),
        (
            "elements without attributes",
            format!("<p>{plain}</p>{}", "<p>x</p>".repeat(1_000)),
        ),
        (
            "attributes",
            format!("<p><b{names}></p>{}", "<p>x</p>".repeat(20)),
        ),
        (
            "a long value",
            format!("<p><b a={value}></p>{}", "<p>x</p>".repeat(20)),
        ),
        ("texts and comments", "x<!---->".repeat(131_072)),
    ] {
        let got = render(&body);
        assert!(
            matches!(got, Err(MarkdownError::Limit(LimitError::Elements))),
            "{name}: {got:?}"
        );
    }
}

fn warned(out: &sosie_core::github::markdown::Rendered) -> Vec<&str> {
    out.report
        .warnings
        .iter()
        .map(|w| w.element.as_str())
        .collect()
}

#[test]
fn inline_code_stays_one_box_around_its_children() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let plain = render_markdown(&fonts, "<p><code>abc</code></p>", &opts).unwrap();
    let span = render_markdown(&fonts, "<p><code>a<span>b</span>c</code></p>", &opts).unwrap();
    let strong =
        render_markdown(&fonts, "<p><code>a<strong>b</strong>c</code></p>", &opts).unwrap();
    assert_eq!(span.list, plain.list);
    assert!(warned(&span).is_empty(), "{:?}", warned(&span));
    assert_eq!(strong.list, plain.list);
    assert_eq!(warned(&strong), ["strong in code", "strong"]);
}

#[test]
fn legacy_inline_tags_draw_like_their_standard_twins() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let pixels = |body: &str| {
        let out = render_markdown(&fonts, body, &opts).unwrap();
        assert!(warned(&out).is_empty(), "{body}: {:?}", warned(&out));
        rasterize(&fonts, &out.list, DPR, &Limits::default())
            .unwrap()
            .rgba
    };
    let link = r#"<a href="https://example.com/a" rel="nofollow">link</a>"#;
    for (legacy, standard) in [
        ("<b>bold text</b>", "<strong>bold text</strong>"),
        ("<i>italic text</i>", "<em>italic text</em>"),
        ("<s>struck text</s>", "<del>struck text</del>"),
        ("<strike>struck text</strike>", "<del>struck text</del>"),
        ("<tt>mono text</tt>", "<code>mono text</code>"),
        (
            "<b>a <i>b <s>c</s></i></b> <i><tt>d</tt></i>",
            "<strong>a <em>b <del>c</del></em></strong> <em><code>d</code></em>",
        ),
        (
            &format!("<b>{link}</b> <i>{link}</i>"),
            &format!("<strong>{link}</strong> <em>{link}</em>"),
        ),
    ] {
        for block in ["p", "h3"] {
            let wrap = |inner: &str| {
                format!(r#"<{block} dir="auto">Text with {inner} after it.</{block}>"#)
            };
            assert!(
                pixels(&wrap(legacy)) == pixels(&wrap(standard)),
                "{block}: {legacy}"
            );
        }
    }
}

#[test]
fn decorations_stop_at_a_g_emoji() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let render = |inner: &str| {
        let body = format!(r#"<p dir="auto">{inner}</p>"#);
        let out = render_markdown(&fonts, &body, &opts).unwrap();
        assert!(warned(&out).is_empty(), "{body}: {:?}", warned(&out));
        out.list.items
    };
    let emoji = r#"<g-emoji class="g-emoji" alias="warning">⚠️</g-emoji>"#;
    let plain = format!("a{emoji}b");
    let fg = Rgba::hex(0x1f2328);
    let accent = Rgba::hex(0x0969da);
    for (inner, color) in [
        (format!("<del>a{emoji}b</del>"), fg),
        (
            format!(r#"<a href="https://example.com/docs" rel="nofollow">a{emoji}b</a>"#),
            accent,
        ),
    ] {
        let items = render(&inner);
        assert_eq!(
            glyph_layout(&items),
            glyph_layout(&render(&plain)),
            "{inner}"
        );
        let [left, right] = decoration_fills(&items, color)[..] else {
            panic!("{inner}: {:?}", decoration_fills(&items, color));
        };
        let emoji_x = glyph_xs(&items, |size| size > 14.0);
        let [start] = emoji_x[..] else {
            panic!("{inner}: emoji glyphs at {emoji_x:?}");
        };
        let after = glyph_xs(&items, |size| size == 14.0)
            .into_iter()
            .filter(|&x| x > start)
            .fold(f32::INFINITY, f32::min);
        assert!(
            left.y == right.y
                && (left.x + left.w - start).abs() <= 0.5
                && (right.x - after).abs() <= 0.5,
            "{inner}: decoration {left:?} and {right:?} around the emoji at {start} before {after}"
        );
    }
    let items = render("<del>a⚠️b</del>");
    let mut fills = decoration_fills(&items, fg);
    fills.sort_by(|a, b| a.x.total_cmp(&b.x));
    let xs = glyph_xs(&items, |_| true);
    let (first, last) = (
        xs.iter().copied().fold(f32::INFINITY, f32::min),
        xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    );
    let end = fills.last().map_or(f32::NEG_INFINITY, |f| f.x + f.w);
    assert!(
        fills.first().is_some_and(|f| f.x <= first + 0.5)
            && end > last
            && fills
                .windows(2)
                .all(|w| w[0].y == w[1].y && (w[0].x + w[0].w - w[1].x).abs() <= 0.01),
        "literal emoji: {fills:?} over glyphs from {first} to {last}"
    );
}

type GlyphRun = (sosie_core::FaceId, f32, f32, f32, Vec<sosie_core::GlyphPos>);

fn glyph_layout(items: &[Item]) -> Vec<GlyphRun> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Glyphs {
                face,
                size,
                x,
                baseline,
                glyphs,
                ..
            } => Some((*face, *size, *x, *baseline, glyphs.clone())),
            _ => None,
        })
        .collect()
}

fn decoration_fills(items: &[Item], want: Rgba) -> Vec<sosie_core::Rect> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Fill { shape, color }
                if *color == want && shape.rect.w > 0.0 && shape.rect.h > 0.0 =>
            {
                Some(shape.rect)
            }
            _ => None,
        })
        .collect()
}

fn glyph_xs(items: &[Item], size_ok: impl Fn(f32) -> bool) -> Vec<f32> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Glyphs {
                size, x, glyphs, ..
            } if size_ok(*size) => Some(glyphs.iter().map(move |g| x + g.x)),
            _ => None,
        })
        .flatten()
        .collect()
}

fn pixels_of(rgba: &[u8], want: [u8; 4]) -> usize {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .filter(|p| **p == want)
        .count()
}

fn border_color(theme: Theme) -> [u8; 4] {
    match theme {
        Theme::Light => [209, 217, 224, 255],
        Theme::Dark => [61, 68, 77, 255],
    }
}

#[test]
fn closing_keywords_take_every_border_pixel_of_their_captures() {
    let Some(dir) = bundle() else {
        println!("closing keyword captures skipped: no bundle at target/goldens");
        return;
    };
    let fonts = all_fonts();
    let key = "p01-closing-keywords";
    let all = fixtures();
    let f = all.iter().find(|f| f.key == key).expect("keyword fixture");
    for variant in VARIANTS {
        let cap: Capture = json(&format!("tests/golden/page/markdown/{variant}/{key}.json"));
        let opts = Options {
            page_y: cap.frame.y.rem_euclid(1.0),
            ..f.options(cap.frame.w, theme(variant))
        };
        let out = render_markdown(&fonts, &f.body_html, &opts).unwrap();
        let (w, h, expected) =
            decode_png(&std::fs::read(dir.join(format!("{variant}/{key}.png"))).unwrap());
        let mut list = out.list.clone();
        list.height = h as f32 / DPR;
        list.width = w as f32 / DPR;
        let pm = rasterize(&fonts, &list, DPR, &Limits::default()).unwrap();
        let border = |rgba: &[u8]| -> BTreeSet<(usize, usize)> {
            rgba.as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, p)| **p == border_color(theme(variant)))
                .map(|(i, _)| (i / w as usize, i % w as usize))
                .collect()
        };
        let (ours, github) = (border(&pm.rgba), border(&expected));
        assert!(!github.is_empty(), "{variant}: no border pixel on GitHub");
        assert!(
            ours == github,
            "{variant}: (row, column) of border pixels only on GitHub {:?}, only in sosie {:?}",
            github.difference(&ours).take(8).collect::<Vec<_>>(),
            ours.difference(&github).take(8).collect::<Vec<_>>()
        );
    }
}

#[derive(Deserialize)]
struct KeywordDots {
    width: f32,
    dpr: f32,
    #[serde(rename = "bodyHtml")]
    body_html: String,
    cases: Vec<KeywordScale>,
}

#[derive(Deserialize)]
struct KeywordScale {
    #[serde(rename = "fontScale")]
    font_scale: f32,
    rows: Vec<usize>,
    dots: String,
}

#[test]
fn closing_keyword_dots_match_chromium_at_other_font_scales() {
    let fonts = all_fonts();
    let fixture: KeywordDots = json("tests/fixtures/github/issue-keyword.json");
    let border = border_color(Theme::Light);
    for case in &fixture.cases {
        let opts = Options {
            dpr: fixture.dpr,
            font_scale: case.font_scale,
            ..Options::new(fixture.width, Theme::Light)
        };
        let out = render_markdown(&fonts, &fixture.body_html, &opts).unwrap();
        assert!(warned(&out).is_empty(), "{:?}", warned(&out));
        let pm = rasterize(&fonts, &out.list, fixture.dpr, &Limits::default()).unwrap();
        let rows: Vec<(usize, Vec<bool>)> = pm
            .rgba
            .chunks(pm.width as usize * 4)
            .map(|row| row.as_chunks::<4>().0.iter().map(|p| *p == border))
            .map(Iterator::collect)
            .enumerate()
            .filter(|(_, row): &(usize, Vec<bool>)| row.contains(&true))
            .collect();
        let dots: Vec<String> = rows[0]
            .1
            .chunk_by(|a, b| a == b)
            .scan(0, |x, run| {
                let from = *x;
                *x += run.len();
                Some((from, run))
            })
            .filter(|(_, run)| run[0])
            .map(|(from, run)| format!("{from}+{}", run.len()))
            .collect();
        let at = format!("font scale {}", case.font_scale);
        assert_eq!(dots.join(" "), case.dots, "{at}");
        assert_eq!(
            rows.iter().map(|(y, _)| *y).collect::<Vec<_>>(),
            case.rows,
            "{at}"
        );
    }
}

#[test]
fn a_keyword_wider_than_its_table_draws_only_the_dots_in_sight() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let [r, g, b, a] = border_color(Theme::Light);
    let border = Rgba { r, g, b, a };
    for (open, close) in [("", ""), ("<p>", "</p>")] {
        let dots = |letters: usize| {
            let word = "x".repeat(letters);
            let body = format!(
                r#"<table><tbody><tr><td>{open}<span class="issue-keyword">{word}</span>{close}</td></tr></tbody></table>"#
            );
            let out = render_markdown(&fonts, &body, &opts).unwrap();
            out.list
                .items
                .iter()
                .filter(|item| matches!(item, Item::ClippedFill { color, .. } if *color == border))
                .count()
        };
        let clipped = dots(100);
        assert!(clipped > 200, "{clipped} dots in a cell 440 px wide");
        assert!(dots(100_000).abs_diff(clipped) <= 1);
    }
}

#[derive(Deserialize)]
struct Script {
    #[serde(rename = "fontSize")]
    font_size: f32,
    rects: Vec<[f32; 4]>,
}

#[derive(Deserialize)]
struct Colored {
    x: f32,
    y: f32,
    color: [u8; 3],
}

impl Colored {
    fn rgba(&self) -> Rgba {
        let [r, g, b] = self.color;
        Rgba { r, g, b, a: 255 }
    }
}

#[derive(Deserialize)]
struct Filled {
    #[serde(flatten)]
    rect: Rect,
    color: [u8; 4],
}

#[derive(Deserialize)]
struct PlacedPage {
    width: f32,
    #[serde(rename = "pageY")]
    page_y: f32,
    height: f32,
    blocks: Vec<Block>,
    #[serde(default)]
    texts: Vec<Text>,
    #[serde(default)]
    images: Vec<Rect>,
    #[serde(default)]
    scripts: Vec<Script>,
    #[serde(default)]
    icons: Vec<Colored>,
    #[serde(default)]
    numbers: Vec<Colored>,
    #[serde(default)]
    times: Vec<String>,
    #[serde(default)]
    keys: Vec<Rect>,
    #[serde(default)]
    fills: Vec<Filled>,
    #[serde(default, rename = "inkTops")]
    ink_tops: Vec<usize>,
    #[serde(default, rename = "inkRows")]
    ink_rows: Vec<[usize; 2]>,
    #[serde(default)]
    lines: Vec<DrawnLines>,
    #[serde(default)]
    markers: Vec<Option<[usize; 4]>>,
}

#[derive(Deserialize)]
struct DrawnLines {
    color: [u8; 3],
    runs: Vec<[usize; 3]>,
}

#[derive(Deserialize)]
struct ScriptLines {
    underline: f32,
    strikes: Vec<f32>,
}

#[derive(Deserialize)]
struct PlacedCase {
    key: String,
    html: String,
    github: BTreeMap<String, PlacedPage>,
    lines: Option<ScriptLines>,
    #[serde(default)]
    losses: Vec<String>,
    #[serde(default)]
    media: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct PlacedCases {
    now: Option<String>,
    cases: Vec<PlacedCase>,
}

#[test]
fn scripts_and_footnotes_sit_where_github_draws_them() {
    sits_where_github_draws_it("scripts-footnotes");
}

#[test]
fn list_references_sit_where_github_draws_them() {
    sits_where_github_draws_it("list-references");
}

#[test]
fn a_description_is_as_high_after_a_task_list_as_on_github() {
    sits_where_github_draws_it("task-list-end");
}

#[test]
fn aligned_images_sit_where_github_draws_them() {
    sits_where_github_draws_it("aligned-images");
}

#[derive(Deserialize)]
struct AlignedCases {
    cases: Vec<AlignedCase>,
}

#[derive(Deserialize)]
struct AlignedCase {
    key: String,
    html: String,
    media: BTreeMap<String, String>,
    github: BTreeMap<String, AlignedPage>,
}

#[derive(Deserialize)]
struct AlignedPage {
    width: f32,
    starts: Vec<Line>,
}

#[test]
fn aligned_blocks_sit_where_github_draws_them() {
    sits_where_github_draws_it("aligned-blocks");
}

#[test]
fn aligned_lines_start_where_github_starts_them() {
    let fonts = all_fonts();
    let fixture: AlignedCases = json("tests/fixtures/github/aligned-blocks.json");
    let mut wrong = Vec::new();
    let mut checked = 0;
    for case in &fixture.cases {
        for (surface, page) in &case.github {
            let opts = Options {
                surface: match surface.split('-').next() {
                    Some("description") => Surface::PullRequestDescription,
                    Some("pull") => Surface::PullRequest,
                    _ => Surface::Issue,
                },
                media: pinned(&case.media),
                ..Options::new(page.width, Theme::Light)
            };
            let out = render_markdown(&fonts, &case.html, &opts).unwrap();
            let lines = out.geometry.texts.iter().flat_map(|t| &t.lines);
            let ink = |l: &LineBox| l.x + if l.text.starts_with(' ') { SPACE } else { 0.0 };
            let mut drawn: Vec<_> = lines
                .map(|l| (normalize(&l.text), ink(l), l.width))
                .collect();
            for line in &page.starts {
                checked += 1;
                let text = normalize(&line.text);
                let near = |(t, x, w): &(String, f32, f32)| {
                    *t == text && (x - line.x).abs() <= 0.05 && (w - line.w).abs() <= 0.05
                };
                match drawn.iter().position(near) {
                    Some(at) => drop(drawn.remove(at)),
                    None => wrong.push(format!(
                        "{} {surface}: {text:?} at {} px, {} px wide, among {:?}",
                        case.key,
                        line.x,
                        line.w,
                        drawn
                            .iter()
                            .filter(|(t, ..)| *t == text)
                            .collect::<Vec<_>>()
                    )),
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(checked > 500, "{checked}");
}

#[test]
fn text_directly_in_details_sits_where_github_draws_it() {
    sits_where_github_draws_it("details-text");
}

#[test]
fn blocks_in_inline_elements_sit_where_github_draws_them() {
    sits_where_github_draws_it("inline-blocks");
}

#[test]
fn math_sits_where_github_draws_it_before_load() {
    sits_where_github_draws_it("math-places");
}

#[test]
fn a_display_formula_in_a_task_has_a_line_of_its_own() {
    let fixture: PlacedCases = json("tests/fixtures/github/math-places.json");
    let case = fixture
        .cases
        .iter()
        .find(|c| c.key == "fence-task")
        .unwrap();
    let opts = Options::new(324.0, Theme::Light);
    let out = render_markdown(&all_fonts(), &case.html, &opts).unwrap();
    let lines = out.geometry.texts.iter().flat_map(|t| &t.lines);
    let lines: Vec<_> = lines.map(|l| l.text.trim().to_string()).collect();
    assert_eq!(lines, ["Ag", "$$x^2$$"]);
    assert_eq!(out.report.height, 50.0);
}

#[test]
fn a_formula_has_no_line_from_the_element_around_it() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let items = |body: &str| render_markdown(&fonts, body, &opts).unwrap().list.items;
    let math = r#"<math-renderer class="js-inline-math" style="display: inline-block" data-run-id="1">$x$</math-renderer>"#;
    for tag in ["del", "ins"] {
        let around = items(&format!("<p><{tag}>{math}</{tag}></p>"));
        assert_eq!(around, items(&format!("<p>{math}</p>")), "{tag}");
    }
}

#[test]
fn an_element_around_a_heading_looks_like_one_in_it() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let items = |body: &str| render_markdown(&fonts, body, &opts).unwrap().list.items;
    for (open, close) in [
        (r#"<a href="/license">"#, "</a>"),
        ("<del>", "</del>"),
        ("<ins>", "</ins>"),
        ("<em>", "</em>"),
    ] {
        for level in 1..=5 {
            let around = items(&format!("<p>a</p>{open}<h{level}>b</h{level}>{close}"));
            let inside = items(&format!("<p>a</p><h{level}>{open}b{close}</h{level}>"));
            assert_eq!(around, inside, "{open} h{level}");
        }
    }
}

#[test]
fn paragraphs_in_a_summary_sit_where_github_draws_them() {
    sits_where_github_draws_it("summary-paragraphs");
}

#[test]
fn a_cell_is_as_wide_as_the_paragraph_in_its_summary() {
    let fonts = all_fonts();
    let width = |cell: &str| {
        let html = format!("<table><tbody><tr><td>{cell}</td></tr></tbody></table>");
        let out = render_markdown(&fonts, &html, &Options::new(454.0, Theme::Light)).unwrap();
        let table = out.geometry.blocks.iter().find(|b| b.tag == "table");
        table.unwrap().rect.w
    };
    let words = "<p>A paragraph with a few words</p>";
    let panel = format!("<details><summary>{words}</summary></details>");
    assert_eq!(width(&panel), width(words));
}

#[test]
fn headings_in_cells_sit_where_github_draws_them() {
    sits_where_github_draws_it("cell-headings");
}

#[test]
fn images_in_cells_are_as_large_as_on_github() {
    sits_where_github_draws_it("cell-images");
}

#[test]
fn cells_with_sizes_sit_where_github_draws_them() {
    sits_where_github_draws_it("cell-attributes");
}

#[test]
fn columns_are_as_wide_as_on_github() {
    sits_where_github_draws_it("column-rounding");
}

#[test]
fn cells_over_several_columns_and_rows_sit_where_github_draws_them() {
    sits_where_github_draws_it("table-spans");
}

#[test]
fn only_the_edges_of_a_cell_have_a_line() {
    #[derive(Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }
    #[derive(Deserialize)]
    struct Case {
        key: String,
        html: String,
        media: BTreeMap<String, String>,
        github: BTreeMap<String, Page>,
    }
    #[derive(Deserialize)]
    struct Page {
        width: f32,
        cells: Vec<[f32; 4]>,
    }
    let fonts = all_fonts();
    let fixture: Cases = json("tests/fixtures/github/table-spans.json");
    let line = Rgba::hex(0xd1d9e0);
    for case in &fixture.cases {
        for (surface, page) in &case.github {
            let opts = Options {
                media: pinned(&case.media),
                ..Options::new(page.width, Theme::Light)
            };
            let out = render_markdown(&fonts, &case.html, &opts).unwrap();
            let end = page.width.round() as i32;
            let mut github = BTreeSet::new();
            for &[x, y, w, h] in &page.cells {
                let edge = |v: f32| (v - 0.5).round() as i32;
                let (left, right) = (edge(x), edge(x + w));
                let (top, bottom) = (edge(y), edge(y + h));
                let across = (left..=right).flat_map(|x| [(x, top), (x, bottom)]);
                let down = (top..=bottom).flat_map(|y| [(left, y), (right, y)]);
                github.extend(across.chain(down).filter(|&(x, _)| x < end));
            }
            let (mut drawn, mut faint) = (BTreeSet::new(), BTreeSet::new());
            for item in &out.list.items {
                let (Item::Fill { shape, color } | Item::ClippedFill { shape, color, .. }) = item
                else {
                    continue;
                };
                let r = shape.rect;
                let points = match *color {
                    c if c == line => &mut drawn,
                    c if c == (Rgba { a: 179, ..line }) => &mut faint,
                    _ => continue,
                };
                if r.w == 1.0 || r.h == 1.0 {
                    let columns = r.x as i32..((r.x + r.w) as i32).min(end);
                    let rows = || r.y as i32..(r.y + r.h) as i32;
                    points.extend(columns.flat_map(|x| rows().map(move |y| (x, y))));
                }
            }
            let only = |a: &BTreeSet<(i32, i32)>, b| a.difference(b).take(6).copied().collect();
            let (extra, lost): (Vec<_>, Vec<_>) = (only(&drawn, &github), only(&github, &drawn));
            assert!(
                extra.is_empty() && lost.is_empty(),
                "{} {surface}: only in sosie {extra:?}, only on GitHub {lost:?}",
                case.key
            );
            let shown = faint.difference(&drawn).filter(|&&(_, y)| y > 0);
            let rows = shown.fold(BTreeMap::new(), |mut rows, &(x, y)| {
                let (from, to) = rows.entry(y).or_insert((x, x));
                (*from, *to) = (x.min(*from), x.max(*to));
                rows
            });
            let missing: &[(i32, (i32, i32))] = match (case.key.as_str(), surface.as_str()) {
                ("missing cells", "issue-light-800") => &[(85, (37, 104)), (238, (72, 105))],
                ("gap in a stripe", "issue-light-800") => &[(221, (37, 71)), (255, (37, 71))],
                ("gaps between cells", "issue-light-800") => &[(187, (72, 104))],
                (_, "issue-light-800") => &[],
                _ => continue,
            };
            assert!(
                rows.iter()
                    .map(|(y, x)| (*y, *x))
                    .eq(missing.iter().copied()),
                "{} {rows:?}",
                case.key
            );
        }
    }
}

#[test]
fn all_tables_with_gaps_share_one_limit() {
    let fonts = all_fonts();
    let first = r#"<td rowspan="100"></td><td></td>"#.repeat(400);
    let table = format!(
        "<table><tbody><tr>{first}</tr>{}</tbody></table>",
        "<tr></tr>".repeat(99)
    );
    let opts = Options::new(800.0, Theme::Light);
    let refused = |count| {
        let drawn = render_markdown(&fonts, &table.repeat(count), &opts).unwrap();
        let warnings = drawn.report.warnings.into_iter();
        let lost = warnings.filter(|w| w.code == WarningCode::UnsupportedElement);
        lost.filter(|w| w.element == "table").count()
    };
    assert_eq!((refused(3), refused(4)), (0, 1));
}

#[test]
fn a_cell_width_grows_with_the_font_scale_and_stays_in_the_body() {
    let fonts = all_fonts();
    for (width, cells, font_scale, table) in [
        ("100", 1, 1.0, 101.0),
        ("100px", 1, 2.0, 202.0),
        ("99999999999999999999999999999999999999", 2, 1.0, 324.0),
    ] {
        let cell = format!(r#"<td width="{width}">Some words that need several lines</td>"#);
        let html = format!(
            "<table><tbody><tr>{}</tr></tbody></table>",
            cell.repeat(cells)
        );
        let opts = Options {
            font_scale,
            ..Options::new(324.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert_eq!(
            out.geometry.blocks[0].rect.w, table,
            "{width} at {font_scale}"
        );
    }
}

#[test]
fn definition_lists_sit_where_github_draws_them() {
    sits_where_github_draws_it("definition-lists");
}

#[test]
fn panels_in_headings_sit_where_github_draws_them() {
    sits_where_github_draws_it("heading-panels");
}

#[test]
fn a_list_number_has_the_face_of_the_text_around_its_list() {
    let fonts = all_fonts();
    let faces = |html: &str| -> BTreeSet<FaceId> {
        let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
        let faces = out.list.items.iter().filter_map(|item| match item {
            Item::Glyphs { face, .. } => Some(*face),
            _ => None,
        });
        faces.collect()
    };
    let list = "<ol><li>One</li></ol>";
    let panel = format!(r#"<h6><details open=""><summary>Panel</summary>{list}</details></h6>"#);
    let term = format!("<dl><dt>{list}</dt></dl>");
    assert_eq!(faces(&panel), faces("<p><strong>One</strong></p>"));
    assert_eq!(faces(&term), faces("<p><strong><em>One</em></strong></p>"));
    assert_eq!(faces("<ol><li><strong>One</strong></li></ol>").len(), 2);
}

#[test]
fn plain_spans_sit_where_github_draws_them() {
    sits_where_github_draws_it("plain-spans");
}

#[test]
fn a_quote_in_a_heading_has_its_border_at_every_font_scale() {
    let fonts = all_fonts();
    let quote = "<blockquote><p>Quote</p></blockquote>";
    let body = format!(r#"<h1><details open=""><summary>Panel</summary>{quote}</details></h1>"#);
    for percent in 50..=200u8 {
        let font_scale = f32::from(percent) / 100.0;
        let opts = Options {
            font_scale,
            ..Options::new(324.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &body, &opts).unwrap();
        let text = out.geometry.blocks.iter().find(|b| b.tag == "p").unwrap();
        let padding = 28.0 * font_scale;
        assert!(
            (text.rect.x - padding - 7.0 * font_scale).abs() <= 1.0 / 32.0,
            "{font_scale}: the text starts at {}",
            text.rect.x
        );
    }
}

#[test]
fn color_dots_sit_where_github_draws_them() {
    sits_where_github_draws_it("color-dots");
}

#[test]
fn a_color_dot_stands_in_the_background_of_its_code() {
    let fonts = all_fonts();
    let backgrounds = |dot: &str| -> Vec<Shape> {
        let body = format!("<p><code>#ffffff{dot}</code></p>");
        let out = render_markdown(&fonts, &body, &Options::new(324.0, Theme::Light)).unwrap();
        let fills = out.list.items.iter().filter_map(|item| match item {
            Item::Fill { shape, color } if color.a < 255 => Some(*shape),
            _ => None,
        });
        fills.collect()
    };
    let plain = backgrounds("");
    let dotted = backgrounds(
        r#"<span class="ml-1 d-inline-block border circle color-border-subtle" style="background-color: #ffffff; height: 8px; width: 8px;"></span>"#,
    );
    let [mut whole] = plain[..] else {
        panic!("{plain:?}");
    };
    whole.rect.w += 12.0;
    assert_eq!(dotted, [whole]);
}

#[test]
fn issue_labels_sit_where_github_draws_them() {
    sits_where_github_draws_it("issue-labels");
}

#[test]
fn the_tooltip_of_a_label_is_not_in_the_image() {
    let fonts = all_fonts();
    let html = r#"<p>The <a style="--label-r:152;--label-g:249;--label-b:240;--label-h:174;--label-s:88;--label-l:78;" class="IssueLabel hx_IssueLabel Label--inline">help wanted</a> <tool-tip popover="manual" class="sr-only position-absolute">Contributions welcome</tool-tip> label</p>"#;
    let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
    assert!(warned(&out).is_empty(), "{:?}", warned(&out));
    let lines = out.geometry.texts.iter().flat_map(|t| &t.lines);
    let shown: Vec<String> = lines.map(|l| normalize(&l.text)).collect();
    assert_eq!(shown, ["The help wanted label"]);
}

#[test]
fn the_lines_of_a_table_end_together() {
    let fonts = all_fonts();
    let row = r#"<tr><td><code class="notranslate">a_b</code></td><td>c</td></tr>"#;
    for rows in 1..=8 {
        for (page_y, font_scale) in [
            (0.0, 1.0),
            (0.25, 1.0),
            (0.453125, 1.0),
            (0.75, 1.0),
            (0.0, 1.1),
            (0.0, 1.2),
            (0.0, 1.3),
            (0.0, 1.4),
            (0.0, 1.5),
        ] {
            let html = format!(
                "<ul><li><table><thead><tr><th>One</th><th>Two{}</th></tr></thead><tbody>{}</tbody></table></li></ul>",
                "i".repeat(rows),
                row.repeat(rows)
            );
            let opts = Options {
                page_y,
                font_scale,
                ..Options::new(324.0, Theme::Light)
            };
            let out = render_markdown(&fonts, &html, &opts).unwrap();
            let lines = decoration_fills(&out.list.items, Rgba::hex(0xd1d9e0));
            let (down, across): (Vec<_>, Vec<_>) = lines.into_iter().partition(|r| r.h > r.w);
            assert_eq!((down.len(), across.len()), (3, rows + 2));
            let end = |all: &[sosie_core::Rect], edge: fn(&sosie_core::Rect) -> f32| {
                all.iter().map(edge).fold(0.0, f32::max)
            };
            for edge in [
                |r: &sosie_core::Rect| r.x + r.w,
                |r: &sosie_core::Rect| r.y + r.h,
            ] {
                assert_eq!(
                    end(&down, edge),
                    end(&across, edge),
                    "{rows} rows at page y {page_y} and scale {font_scale}"
                );
            }
        }
    }
}

#[test]
fn columns_with_code_are_as_wide_as_on_github() {
    sits_where_github_draws_it("code-columns");
}

#[test]
fn tasks_in_tasks_break_their_lines_where_github_breaks_them() {
    sits_where_github_draws_it("nested-tasks");
}

#[test]
fn items_between_tasks_sit_where_github_draws_them() {
    sits_where_github_draws_it("task-bullets");
}

#[test]
fn a_heading_in_a_list_item_sits_where_github_draws_it() {
    sits_where_github_draws_it("list-headings");
}

#[test]
fn a_rule_in_a_list_item_sits_where_github_draws_it() {
    sits_where_github_draws_it("list-rules");
}

#[test]
fn a_heading_with_an_emoji_is_as_high_as_on_github() {
    sits_where_github_draws_it("emoji-headings");
}

#[derive(Deserialize)]
struct EmojiRows {
    blocks: Vec<EmojiBlock>,
}

#[derive(Deserialize)]
struct EmojiBlock {
    tag: String,
    page_y: f32,
    split: u32,
    emoji: (i64, i64),
    text: (i64, i64),
}

#[test]
fn an_emoji_is_drawn_in_the_same_rows_as_on_github() {
    let fonts = all_fonts();
    let fixture: EmojiRows = json("tests/fixtures/github/emoji-rows.json");
    let mut wrong = Vec::new();
    for b in &fixture.blocks {
        let tag = &b.tag;
        let html = format!(r#"<{tag}><g-emoji alias="tada">🎉</g-emoji> HHHH</{tag}><p>x</p>"#);
        let opts = Options {
            page_y: b.page_y,
            ..Options::new(324.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
        let first = (b.page_y * DPR).round() as i64;
        let split = b.split * DPR as u32;
        let bottom = b.emoji.1.max(b.text.1) - first + 1;
        let rows = |xs: std::ops::Range<u32>| {
            let ink = |&y: &u32| {
                xs.clone().any(|x| {
                    let p = pm.pixel(x, y).unwrap();
                    765 - [p.r, p.g, p.b].map(i32::from).iter().sum::<i32>() > 120
                })
            };
            let mut rows = (0..bottom as u32 + 1)
                .filter(ink)
                .map(|y| i64::from(y) + first);
            let top = rows.next().unwrap();
            (top, rows.next_back().unwrap())
        };
        let drawn = (rows(0..split), rows(split + 4..pm.width));
        let github = ((b.emoji.0.max(first), b.emoji.1), b.text);
        if drawn != github {
            wrong.push(format!(
                "{tag} at {}: rows {drawn:?}, on GitHub {github:?}",
                b.page_y
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn an_emoji_in_italic_text_leans_like_on_github() {
    let fonts = all_fonts();
    let g = r#"<g-emoji class="g-emoji" alias="tada">🎉</g-emoji>"#;
    for (name, emoji) in [("italic", "🎉"), ("g-emoji", g)] {
        let html = format!("<p><em>italic {emoji} party</em> and {emoji}</p>");
        for (dpr, theme, shade) in [
            (1.0, Theme::Light, "light"),
            (1.0, Theme::Dark, "dark"),
            (2.0, Theme::Light, "light"),
            (2.0, Theme::Dark, "dark"),
        ] {
            let name = format!("{name}-{dpr}x-{shade}");
            let path = root().join(format!("tests/fixtures/emoji/{name}.png"));
            let (w, h, github) = decode_png(&std::fs::read(path).unwrap());
            let opts = Options {
                dpr,
                ..Options::new(324.0, theme)
            };
            let out = render_markdown(&fonts, &html, &opts).unwrap();
            let pm = rasterize(&fonts, &out.list, dpr, &Limits::default()).unwrap();
            assert_eq!((pm.width, pm.height), (w, h), "{name}");
            let most = (pm.rgba.as_chunks::<4>().0.iter())
                .zip(github.as_chunks::<4>().0)
                .flat_map(|(a, b)| (0..3).map(|k| a[k].abs_diff(b[k])))
                .max();
            assert!(most <= Some(10), "{name}: {most:?} levels");
        }
    }
}

#[derive(Deserialize)]
struct InlineBoxes {
    cases: Vec<InlineBoxCase>,
}

#[derive(Deserialize)]
struct InlineBoxCase {
    html: String,
    pages: Vec<InlineBoxPage>,
}

#[derive(Deserialize)]
struct InlineBoxPage {
    page_y: f32,
    words: Vec<InlineBoxWord>,
}

#[derive(Deserialize)]
struct InlineBoxWord {
    text: String,
    x: (u32, u32),
    rows: (u32, u32),
    lines: Vec<u32>,
}

#[test]
fn the_text_around_an_inline_element_is_in_the_same_rows_as_on_github() {
    let fonts = all_fonts();
    let fixture: InlineBoxes = json("tests/fixtures/github/inline-boxes.json");
    let mut wrong = Vec::new();
    for case in &fixture.cases {
        for page in &case.pages {
            let opts = Options {
                page_y: page.page_y,
                ..Options::new(324.0, Theme::Light)
            };
            let out = render_markdown(&fonts, &case.html, &opts).unwrap();
            let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
            for word in &page.words {
                let ink = |x: u32, y: u32| {
                    let p = pm.pixel(x, y).unwrap();
                    765 - [p.r, p.g, p.b].map(i32::from).iter().sum::<i32>() > 120
                };
                let columns = || word.x.0..word.x.1;
                let mut rows = (0..pm.height).filter(|&y| columns().any(|x| ink(x, y)));
                let top = rows.next().unwrap();
                let rows = (top, rows.next_back().unwrap_or(top));
                let lines = (0..pm.height).filter(|&y| columns().all(|x| ink(x, y)));
                let drawn = (rows, lines.collect::<Vec<_>>());
                let github = (word.rows, word.lines.clone());
                if drawn != github {
                    wrong.push(format!(
                        "{} in {} at {}: {drawn:?}, on GitHub {github:?}",
                        word.text, case.html, page.page_y
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_mention_stays_on_one_line_like_on_github() {
    sits_where_github_draws_it("mention-lines");
}

#[test]
fn a_line_breaks_beside_an_emoji_where_github_breaks_it() {
    sits_where_github_draws_it("emoji-breaks");
}

#[test]
fn an_h6_on_a_file_page_sits_where_github_draws_it() {
    sits_where_github_draws_it("file-h6");
}

#[test]
fn inserted_text_sits_where_github_draws_it() {
    sits_where_github_draws_it("inserted-text");
}

#[test]
fn an_emoji_covers_the_underline_of_its_link() {
    let fonts = all_fonts();
    let draw = |html: &str| {
        let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
        rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap()
    };
    for tag in ["h1", "h2"] {
        let plain = draw(&format!("<{tag}>\u{1f9f1}</{tag}>"));
        let link = "<a href=\"https://example.com/\">\u{1f9f1}</a>";
        let linked = draw(&format!("<{tag}>{link}</{tag}>"));
        let (w, h) = (plain.width as usize, plain.height as usize);
        let pixel = |of: &[u8], x: usize, y: usize| of[(y * w + x) * 4..][..4].to_vec();
        let paper = pixel(&plain.rgba, w - 1, 0);
        let inked = |x: usize, y: usize| pixel(&plain.rgba, x, y) != paper;
        let changed = |x: usize, y: usize| pixel(&plain.rgba, x, y) != pixel(&linked.rgba, x, y);
        let inside = |x: usize, y: usize| {
            (x - 1..=x + 1).all(|x| (y - 1..=y + 1).all(|y| y < h && inked(x, y)))
        };
        let line = (1..h).filter(|&y| (0..w).any(|x| !inked(x, y) && changed(x, y)));
        let covered: Vec<(usize, usize)> = line
            .flat_map(|y| (1..w - 1).map(move |x| (x, y)))
            .filter(|&(x, y)| inside(x, y))
            .collect();
        assert!(covered.len() >= 80, "{tag}: the line misses the emoji");
        let over: Vec<_> = covered.iter().filter(|&&(x, y)| changed(x, y)).collect();
        assert!(
            over.is_empty(),
            "{tag}: the line is over the emoji at {over:?}"
        );
    }
}

#[test]
fn the_text_below_a_nested_key_is_over_its_frame() {
    let fonts = all_fonts();
    let html = "<p><kbd>outer key with <kbd>an inner key that wraps</kbd> to more than one line of text here</kbd></p>";
    let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
    let image = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
    let rows: Vec<&[u8]> = image.rgba.chunks_exact(image.width as usize * 4).collect();
    let dark = |y: usize| {
        let below_the_frame = rows[y][208 * 4..310 * 4].as_chunks::<4>().0;
        below_the_frame.iter().filter(|px| px[1] < 110).count()
    };
    assert_eq!(
        [48, 49].map(dark),
        [5, 8],
        "dark px at the top of the second line in Chromium"
    );
}

#[test]
fn the_underline_of_linked_code_is_over_its_box() {
    let fonts = all_fonts();
    let html = "<p><a href=\"https://example.com/\"><code>nnn</code></a></p>";
    let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
    let image = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
    let blue = |row: &[u8]| {
        let pixels = row.as_chunks::<4>().0.iter();
        pixels.filter(|px| **px == [9, 105, 218, 255]).count()
    };
    let rows = image.rgba.chunks_exact(image.width as usize * 4);
    let longest = rows.map(blue).max().unwrap();
    assert!(longest >= 40, "the line has {longest} px in the link color");
}

#[test]
fn the_line_of_inserted_text_stays_straight_under_sub_and_sup() {
    let fonts = all_fonts();
    let html = "<p><ins>H<sub>2</sub>O and x<sup>2</sup></ins></p>";
    let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
    let [r, g, b] = [31, 35, 40];
    let lines = decoration_fills(&out.list.items, Rgba { r, g, b, a: 255 });
    assert!(lines.len() >= 4, "{lines:?}");
    assert!(lines.iter().all(|l| l.y == lines[0].y), "{lines:?}");
}

#[test]
fn mail_comments_sit_where_github_draws_them() {
    sits_where_github_draws_it("mail-comments");
}

#[test]
fn quotes_and_signatures_of_a_mail_have_the_muted_color() {
    let fonts = all_fonts();
    let html = [
        "email-fragment",
        "email-quoted-reply",
        "email-signature-reply",
    ]
    .map(|class| format!(r#"<div class="{class}">Text</div>"#))
    .concat();
    for (theme, text, muted) in [
        (Theme::Light, [31, 35, 40], [89, 99, 110]),
        (Theme::Dark, [240, 246, 252], [145, 152, 161]),
    ] {
        let out = render_markdown(&fonts, &html, &Options::new(324.0, theme)).unwrap();
        assert_eq!(
            text_colors(&out.list.items),
            [text, muted, muted],
            "{theme:?}"
        );
    }
}

fn text_colors(items: &[Item]) -> Vec<[u8; 3]> {
    let of_glyphs = |item: &Item| match item {
        Item::Glyphs { color, .. } => Some([color.r, color.g, color.b]),
        _ => None,
    };
    items.iter().filter_map(of_glyphs).collect()
}

#[test]
fn a_mention_in_muted_text_has_the_default_color() {
    let fonts = all_fonts();
    let mention =
        r#"<a class="user-mention notranslate" href="https://github.com/octocat">@octocat</a>"#;
    let muted_text = [
        format!("<blockquote><p>Thanks {mention}</p></blockquote>"),
        format!("<h6>Thanks {mention}</h6>"),
        format!(r#"<div class="email-quoted-reply">Thanks {mention}</div>"#),
    ];
    for (theme, text, muted) in [
        (Theme::Light, [31, 35, 40], [89, 99, 110]),
        (Theme::Dark, [240, 246, 252], [145, 152, 161]),
    ] {
        for html in &muted_text {
            let out = render_markdown(&fonts, html, &Options::new(324.0, theme)).unwrap();
            assert_eq!(
                text_colors(&out.list.items),
                [muted, text],
                "{theme:?} {html}"
            );
        }
    }
}

#[test]
fn nested_mail_toggles_with_too_large_text_fail_at_once() {
    let fonts = all_fonts();
    let toggles = r#"<span class="email-hidden-toggle"><b>"#.repeat(40);
    let html = format!("<p>{toggles}{}x</p>", "<g-emoji>".repeat(20));
    let error = render_markdown(&fonts, &html, &Options::new(324.0, Theme::Light)).unwrap_err();
    assert_eq!(error.code(), "font-size-out-of-range");
}

#[test]
fn blocks_in_task_items_sit_where_github_draws_them() {
    sits_where_github_draws_it("task-blocks");
}

#[test]
fn a_div_in_a_task_item_draws_its_blocks() {
    let fonts = all_fonts();
    let draw = |block: &str| {
        let html = format!(
            r#"<ul class="contains-task-list"><li class="task-list-item"><input type="checkbox" class="task-list-item-checkbox" disabled=""> a{block}</li></ul>"#
        );
        let out = render_markdown(&fonts, &html, &Options::new(324.0, Theme::Light)).unwrap();
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
        out.list.items
    };
    let quote = "<blockquote><p>b</p></blockquote>";
    assert_eq!(draw(&format!("<div>{quote}</div>")), draw(quote));
}

#[test]
fn sample_text_and_variables_sit_where_github_draws_them() {
    sits_where_github_draws_it("sample-text");
}

#[test]
fn accepted_parents_add_no_loss_and_draw_like_github() {
    sits_where_github_draws_it("accepted-parents");
}

#[test]
fn video_panels_sit_where_github_draws_them() {
    sits_where_github_draws_it("video-panels");
}

#[test]
fn a_video_panel_of_a_readme_sits_where_github_draws_it() {
    sits_where_github_draws_it("video-readme");
}

#[test]
fn the_time_in_a_video_panel_has_the_size_of_the_text() {
    let fonts = all_fonts();
    let fixture: PlacedCases = json("tests/fixtures/github/video-panels.json");
    let html = &fixture.cases[0].html;
    let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
    let time = out.list.items.iter().find_map(|item| match item {
        Item::Glyphs { size, color, .. } if *color == Rgba::WHITE => Some(*size),
        _ => None,
    });
    assert_eq!(time, Some(14.0));
}

fn cost_of_blocks(fonts: &Fonts, list: &str, block: &str) -> Duration {
    let html = format!("<{list}>{}</{list}>", block.repeat(20_000));
    let opts = Options {
        surface: Surface::PullRequest,
        limits: Limits {
            max_height_px: u32::MAX,
            max_pixels: u64::MAX,
            ..Limits::default()
        },
        ..Options::new(324.0, Theme::Light)
    };
    let start = ThreadTime::now();
    render_markdown(fonts, &html, &opts).unwrap();
    start.elapsed()
}

#[test]
fn many_tasks_cost_like_other_items() {
    let fonts = all_fonts();
    let task = r#"<li class="task-list-item"></li>"#;
    assert_linear(
        "a task list",
        || cost_of_blocks(&fonts, "ul", task),
        || cost_of_blocks(&fonts, "ul", "<li></li>"),
    );
}

#[test]
fn many_terms_cost_like_definitions() {
    let fonts = all_fonts();
    assert_linear(
        "a definition list",
        || cost_of_blocks(&fonts, "dl", "<dt></dt>"),
        || cost_of_blocks(&fonts, "dl", "<dd></dd>"),
    );
}

#[test]
fn elements_in_many_classes_cost_like_others() {
    let fonts = all_fonts();
    let names = |count: usize| (0..count).map(|n| format!("c{n} ")).collect::<String>();
    let same = "<b></b>".repeat(20_000);
    let syntax = (0..5_000)
        .map(|n| format!(r#"<span class="pl-k{n}"></span>"#))
        .collect::<String>();
    for (tag, depth, kids, names) in [
        ("div", 1, &same, names(120)),
        ("div", 1, &same, names(2_500)),
        ("span", 120, &syntax, "pl- ".repeat(128)),
        ("span", 1, &syntax, "pl- ".repeat(4_000)),
    ] {
        let cost = |names: &str| {
            let open = format!("<{tag} class=\"{names}\">").repeat(depth);
            let close = format!("</{tag}>").repeat(depth);
            let html = format!("{open}{kids}{close}");
            let opts = Options::new(324.0, Theme::Light);
            let start = ThreadTime::now();
            render_markdown(&fonts, &html, &opts).unwrap();
            start.elapsed()
        };
        assert_linear(
            &format!("{} bytes of classes on {depth} {tag}", names.len()),
            || cost(&names),
            || cost(""),
        );
    }
}

#[test]
fn an_element_around_a_block_in_a_cell_looks_like_one_in_it() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let items = |cell: &str| {
        let html = format!("<table><tbody><tr><td>{cell} beside</td></tr></tbody></table>");
        render_markdown(&fonts, &html, &opts).unwrap().list.items
    };
    for (tag, block) in [("em", "p"), ("del", "p"), ("strong", "p"), ("em", "h3")] {
        let around = items(&format!("<{tag}><{block}>a word</{block}></{tag}>"));
        let inside = items(&format!(
            "<div><{block}><{tag}>a word</{tag}></{block}></div>"
        ));
        assert_eq!(around, inside, "{block} in {tag}");
    }
}

#[test]
fn elements_next_to_a_heading_cost_like_others() {
    let fonts = all_fonts();
    let cost = |class: &str| {
        let kids = "<b></b>".repeat(40_000);
        let html = format!("<div class=\"{class}\"><span>{kids}<h2>A</h2></span></div>");
        let start = ThreadTime::now();
        render_markdown(&fonts, &html, &Options::new(324.0, Theme::Light)).unwrap();
        start.elapsed()
    };
    assert_linear("a heading block", || cost("markdown-heading"), || cost("a"));
}

#[test]
fn a_very_long_name_of_an_element_is_left_out_of_its_warning() {
    let warning = |html: &str| {
        let opts = Options::new(324.0, Theme::Light);
        let out = render_markdown(&all_fonts(), html, &opts).unwrap();
        out.report.warnings[0].element.clone()
    };
    let class = |length: usize| format!("<div class=\"{}\">A</div>", "x".repeat(length));
    let tag = |length: usize| format!("<{0}>A</{0}>", "x".repeat(length));
    assert_eq!(warning(&class(512)), format!("div.{}", "x".repeat(512)));
    assert_eq!(warning(&class(513)), "div.?");
    assert_eq!(warning(&tag(128)), "x".repeat(128));
    assert_eq!(warning(&tag(129)), "?");
}

#[test]
fn keys_sit_where_github_draws_them() {
    sits_where_github_draws_it("keys");
}

#[test]
fn the_text_of_a_key_is_aligned_like_on_github() {
    sits_where_github_draws_it("key-align");
}

#[test]
fn a_key_in_bold_text_keeps_its_regular_weight() {
    let fonts = all_fonts();
    let faces = |html: &str| -> BTreeSet<FaceId> {
        let out = render_markdown(&fonts, html, &Options::new(324.0, Theme::Light)).unwrap();
        let faces = out.list.items.iter().filter_map(|item| match item {
            Item::Glyphs { face, .. } => Some(*face),
            _ => None,
        });
        faces.collect()
    };
    let plain = faces("<p><kbd>Enter</kbd></p>");
    assert_eq!(faces("<p><strong><kbd>Enter</kbd></strong></p>"), plain);
    assert_ne!(faces("<p><kbd><strong>Enter</strong></kbd></p>"), plain);
}

#[test]
fn a_key_has_githubs_colors() {
    let fonts = all_fonts();
    let body = r#"<p dir="auto">Press <kbd>Ctrl</kbd></p>"#;
    for (theme, page, line, fill) in [
        (
            Theme::Light,
            [255, 255, 255],
            [220, 226, 232],
            [246, 248, 250],
        ),
        (Theme::Dark, [13, 17, 23], [49, 56, 64], [21, 27, 35]),
    ] {
        let out = render_markdown(&fonts, body, &Options::new(324.0, theme)).unwrap();
        let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).expect("rasterize");
        let column = |x: u32, rows: std::ops::Range<u32>| -> Vec<&[u8]> {
            let at = |y| ((y * pm.width + x) * 4) as usize;
            rows.map(|y| &pm.rgba[at(y)..at(y) + 3]).collect()
        };
        assert_eq!(column(94, 1..5), [page, line, line, fill], "{theme:?}");
        assert_eq!(
            column(94, 37..43),
            [fill, line, line, line, line, page],
            "{theme:?}"
        );
        let edge = [77, 78, 79, 80].map(|x| column(x, 22..23)[0]);
        assert_eq!(edge, [page, line, line, fill], "{theme:?}");
    }
}

#[test]
fn a_key_in_a_key_in_a_key_draws_its_text_and_warns() {
    let fonts = all_fonts();
    let nested = |depth: usize| {
        let body = format!(
            "<p>{}x{}</p>",
            "<kbd>".repeat(depth),
            "</kbd>".repeat(depth)
        );
        let out = render_markdown(&fonts, &body, &Options::new(324.0, Theme::Light)).unwrap();
        let frames = |item: &&Item| matches!(item, Item::Border { .. });
        (
            out.list.items.iter().filter(frames).count(),
            warned(&out).len(),
        )
    };
    assert_eq!([1, 2, 3, 60].map(nested), [(1, 0), (2, 0), (2, 1), (2, 1)]);
}

#[test]
fn relative_times_read_and_sit_as_on_github() {
    sits_where_github_draws_it("relative-times");
}

#[derive(Deserialize)]
struct SizedImages {
    media: BTreeMap<String, String>,
    cases: Vec<SizedCase>,
}

#[derive(Deserialize)]
struct SizedCase {
    key: String,
    html: String,
    github: BTreeMap<String, SizedPage>,
}

#[derive(Deserialize)]
struct SizedPage {
    width: f32,
    images: Vec<[f32; 2]>,
}

#[test]
fn images_take_their_width_and_height_like_on_github() {
    let fonts = all_fonts();
    let fixture: SizedImages = json("tests/fixtures/github/image-widths.json");
    let near = |a: f32, b: f32| (a - b).abs() <= COLUMN_EDGE;
    let mut wrong = Vec::new();
    let mut checked = 0;
    for case in &fixture.cases {
        for (surface, page) in &case.github {
            let at = format!("{} {surface}", case.key);
            let opts = Options {
                surface: match surface.starts_with("pull") {
                    true => Surface::PullRequest,
                    false => Surface::Issue,
                },
                media: pinned(&fixture.media),
                ..Options::new(page.width, Theme::Light)
            };
            let out = render_markdown(&fonts, &case.html, &opts).unwrap();
            let lost = warned(&out);
            assert!(lost.is_empty(), "{at}: {lost:?}");
            let images = &out.geometry.images;
            assert_eq!(images.len(), page.images.len(), "{at}");
            for (i, (a, &[w, h])) in images.iter().zip(&page.images).enumerate() {
                checked += 1;
                if !(near(a.w, w) && near(a.h, h)) {
                    wrong.push(format!("{at} {i}: {} x {} against {w} x {h}", a.w, a.h));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(checked, 3 * (2 * 48 + 15 + 2 * 65 + 8 + 13));
}

#[derive(Deserialize)]
struct MovingImages {
    media: BTreeMap<String, String>,
    cases: Vec<MovingCase>,
}

#[derive(Deserialize)]
struct MovingCase {
    key: String,
    html: String,
    surface: String,
    github: BTreeMap<String, Vec<[f32; 4]>>,
}

#[test]
fn animated_images_sit_where_github_plays_them() {
    let fonts = all_fonts();
    let fixture: MovingImages = json("tests/fixtures/github/animated-images.json");
    let mut wrong = Vec::new();
    for case in &fixture.cases {
        for (width, boxes) in &case.github {
            let at = format!("{} in {} at {width}", case.key, case.surface);
            let opts = Options {
                surface: match case.surface.as_str() {
                    "file" => Surface::File,
                    _ => Surface::Issue,
                },
                media: pinned(&fixture.media),
                ..Options::new(width.parse().unwrap(), Theme::Light)
            };
            let out = render_markdown(&fonts, &case.html, &opts).unwrap();
            let images = &out.geometry.images;
            assert_eq!(images.len(), boxes.len(), "{at}");
            for (a, b) in images.iter().zip(boxes) {
                let a = [a.x, a.y, a.w, a.h];
                if !a.iter().zip(b).all(|(a, b)| (a - b).abs() <= COLUMN_EDGE) {
                    wrong.push(format!("{at}: {a:?} against {b:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn luma(image: &Pixmap, x: usize, y: usize) -> i32 {
    let i = (y * image.width as usize + x) * 4;
    let [r, g, b] = [0, 1, 2].map(|k| i32::from(image.rgba[i + k]));
    (299 * r + 587 * g + 114 * b) / 1000
}

fn marker_ink(image: &Pixmap, item: Rect) -> Option<[usize; 4]> {
    let [left, right] = [item.x - 27.0, item.x - 1.0].map(|x| (x * DPR) as usize);
    let [top, bottom] = [item.y, item.y + item.h.max(21.0)].map(|y| (y * DPR) as usize);
    let plain = luma(image, left, top);
    let inked = |&(x, y): &(usize, usize)| (luma(image, x, y) - plain).abs() > 64;
    (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter(inked)
        .map(|(x, y)| [x, y, x, y])
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
}

fn ink_rows(image: &Pixmap) -> Vec<[usize; 2]> {
    let (width, height) = (image.width as usize, image.height as usize);
    let plain = luma(image, width - 1, 0);
    let inked = |&y: &usize| (0..width).any(|x| (luma(image, x, y) - plain).abs() > 64);
    let mut rows: Vec<[usize; 2]> = Vec::new();
    for y in (0..height).filter(inked) {
        match rows.last_mut() {
            Some(last) if last[1] + 1 == y => last[1] = y,
            _ => rows.push([y, y]),
        }
    }
    rows
}

fn ink_top(image: &Pixmap, fill: Rect, text: f32) -> usize {
    let left = (text * DPR) as usize;
    let right = ((2.0 * fill.x + fill.w - text) * DPR) as usize;
    let top = (fill.y * DPR).ceil() as usize + 4;
    let plain = luma(image, left, top);
    (top..image.height as usize)
        .find(|&y| (left..right).any(|x| (luma(image, x, y) - plain).abs() > 64))
        .expect("text in the fill")
}

fn line_columns(runs: &[[usize; 3]]) -> BTreeMap<usize, BTreeSet<usize>> {
    let mut rows: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for &[row, start, end] in runs {
        rows.entry(row).or_default().extend(start..end);
    }
    rows
}

fn line_runs(image: &Pixmap, color: [u8; 3]) -> Vec<[usize; 3]> {
    let (width, height) = (image.width as usize, image.height as usize);
    let hit = |x: usize, y: usize| {
        let pixel = &image.rgba[(y * width + x) * 4..][..3];
        pixel.iter().zip(&color).all(|(a, b)| a.abs_diff(*b) <= 2)
    };
    let runs = |y: usize, on: &dyn Fn(usize) -> bool| {
        let mut runs = Vec::new();
        let mut start = 0;
        for x in 0..=width {
            if x == width || !on(x) {
                if x > start {
                    runs.push([y, start, x]);
                }
                start = x + 1;
            }
        }
        runs
    };
    let line = |y: usize| {
        let both = |x: usize| hit(x, y) && hit(x, y + 1);
        let tops = runs(y, &|x| both(x) && !hit(x, y - 1));
        match tops.iter().any(|[_, start, end]| end - start >= 20) {
            true => runs(y, &both),
            false => Vec::new(),
        }
    };
    (1..height - 1).flat_map(line).collect()
}

fn longest_stretch(columns: &BTreeSet<usize>) -> usize {
    let mut longest = 0;
    let mut start = 0;
    for &x in columns {
        if x == 0 || !columns.contains(&(x - 1)) {
            start = x;
        }
        longest = longest.max(x + 1 - start);
    }
    longest
}

fn sits_where_github_draws_it(file: &str) {
    let fonts = all_fonts();
    let fixture: PlacedCases = json(&format!("tests/fixtures/github/{file}.json"));
    let near = |a: f32, b: f32| (a - b).abs() <= CAPTURE_EDGE;
    let now = fixture.now.map(|now| Instant::parse(&now).unwrap());
    for case in &fixture.cases {
        for (surface, page) in &case.github {
            let at = format!("{} {surface}", case.key);
            let opts = Options {
                page_y: page.page_y,
                surface: match surface.split('-').next() {
                    Some("description") => Surface::PullRequestDescription,
                    Some("pull") => Surface::PullRequest,
                    Some("file") => Surface::File,
                    _ => Surface::Issue,
                },
                media: pinned(&case.media),
                now,
                ..Options::new(
                    page.width,
                    if surface.contains("dark") {
                        Theme::Dark
                    } else {
                        Theme::Light
                    },
                )
            };
            let out = render_markdown(&fonts, &case.html, &opts).unwrap();
            let warnings = out.report.warnings.iter();
            let losses: Vec<_> = warnings
                .filter(|w| w.code.impact() == Impact::Loss)
                .map(|w| format!("{} {}", w.code, w.element))
                .collect();
            assert_eq!(losses, case.losses, "{at}");
            assert!(
                near(out.report.height, page.height),
                "{at}: height {} against {}",
                out.report.height,
                page.height
            );
            let blocks: Vec<&Block> = page
                .blocks
                .iter()
                .filter(|b| !b.screen_reader_only())
                .collect();
            let drawn = out.geometry.blocks.iter();
            let ours: Vec<_> = drawn.filter(|b| b.tag != "summary").collect();
            assert_eq!(ours.len(), blocks.len(), "{at}: blocks");
            for (a, b) in ours.iter().zip(&blocks) {
                assert!(
                    a.tag == b.tag
                        && near(a.rect.x, b.rect.x)
                        && near(a.rect.y, b.rect.y)
                        && near(a.rect.w, b.rect.w)
                        && near(a.rect.h, b.rect.h),
                    "{at}: {} {:?} against {} {:?}",
                    a.tag,
                    a.rect,
                    b.tag,
                    b.rect
                );
            }
            let drawn = out.geometry.texts.iter();
            let texts: Vec<_> = drawn
                .filter(|t| t.tag != "summary")
                .filter(|t| t.lines.iter().any(|l| !l.text.trim().is_empty()))
                .collect();
            if !page.texts.is_empty() {
                assert_eq!(texts.len(), page.texts.len(), "{at}: texts");
            }
            for (a, b) in texts.iter().zip(&page.texts) {
                let shown: Vec<String> = a.lines.iter().map(|l| normalize(&l.text)).collect();
                let github: Vec<String> = b.lines.iter().map(|l| normalize(&l.text)).collect();
                assert_eq!(shown, github, "{at}");
                for (l, m) in a.lines.iter().zip(&b.lines) {
                    let (ours, theirs) = match m.text.starts_with('\u{a0}') {
                        true => (l.x + l.width, m.x + m.w),
                        false => (l.width, m.w),
                    };
                    let spaced = m.text.starts_with([' ', '\u{a0}']);
                    assert!(
                        (ours - theirs).abs() <= LINE_WIDTH
                            && (spaced || (l.x - m.x).abs() <= LINE_WIDTH),
                        "{at}: {:?} is {} px wide at {}, on GitHub {} at {}",
                        m.text,
                        l.width,
                        l.x,
                        m.w,
                        m.x
                    );
                }
            }
            let lines = out.geometry.texts.iter().flat_map(|t| &t.lines);
            let read: String = lines.map(|l| normalize(&l.text) + "\n").collect();
            let mut rest = read.as_str();
            for time in &page.times {
                let (_, after) = rest
                    .split_once(time.as_str())
                    .unwrap_or_else(|| panic!("{at}: no {time:?} in {rest:?}"));
                rest = after;
            }
            let images = &out.geometry.images;
            assert_eq!(images.len(), page.images.len(), "{at}: images");
            for (a, b) in images.iter().zip(&page.images) {
                assert!(
                    near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h),
                    "{at}: image {a:?} against {b:?}"
                );
            }
            let lift = (page.page_y * DPR).round() / DPR;
            for script in &page.scripts {
                for [x, y, ..] in &script.rects {
                    let top = (y + page.page_y + 0.5).floor() - lift;
                    let found = out.list.items.iter().any(|item| match item {
                        Item::Glyphs {
                            face,
                            size,
                            x: origin,
                            baseline,
                            glyphs,
                            ..
                        } => {
                            let face = fonts.face(*face).expect("face");
                            let ascent = face.rounded_metrics(*size, true).0;
                            near(*size, script.font_size)
                                && near(baseline - ascent, top)
                                && glyphs
                                    .iter()
                                    .any(|g| (origin + g.x - x).abs() <= LINE_WIDTH)
                        }
                        _ => false,
                    });
                    assert!(
                        found,
                        "{at}: no {} px text at ({x}, {top})",
                        script.font_size
                    );
                }
            }
            let frames: Vec<sosie_core::Rect> = out
                .list
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Border { shape, .. } => Some(shape.rect),
                    _ => None,
                })
                .collect();
            for key in &page.keys {
                let row = |y: f32| (y + page.page_y + 0.5).floor() - lift;
                let (left, top) = (key.x.round(), row(key.y));
                let (right, bottom) = ((key.x + key.w).round(), row(key.y + key.h));
                let drawn = frames.iter().any(|f| {
                    near(f.x, left)
                        && near(f.y, top)
                        && near(f.x + f.w, right)
                        && near(f.y + f.h, bottom)
                });
                assert!(drawn, "{at}: no key at {key:?} in {frames:?}");
            }
            if !page.fills.is_empty() {
                let square = Radii::default();
                let round = out.list.items.iter().filter(|item| match item {
                    Item::Border { shape, .. } => shape.radii != square,
                    _ => false,
                });
                assert_eq!(round.count(), page.keys.len(), "{at}: round borders");
            }
            for fill in &page.fills {
                let [r, g, b, a] = fill.color;
                let wanted = Rgba { r, g, b, a };
                let row = |y: f32| (y + page.page_y + 0.5).floor() - lift;
                let rect = &fill.rect;
                let (left, right) = (rect.x.round(), (rect.x + rect.w).round());
                let (top, bottom) = (row(rect.y), row(rect.y + rect.h));
                let drawn = out.list.items.iter().any(|item| {
                    matches!(item, Item::Fill { shape, color } if *color == wanted
                        && near(shape.rect.x, left)
                        && near(shape.rect.y, top)
                        && near(shape.rect.x + shape.rect.w, right)
                        && near(shape.rect.y + shape.rect.h, bottom))
                });
                assert!(drawn, "{at}: no fill {wanted:?} at {rect:?}");
            }
            for icon in &page.icons {
                let (left, top) = (icon.x.round(), (icon.y + page.page_y + 0.5).floor() - lift);
                let inside = |[x, y]: [f32; 2]| {
                    (-0.01..=16.01).contains(&(x - left)) && (-0.01..=16.01).contains(&(y - top))
                };
                let drawn = out.list.items.iter().any(|item| match item {
                    Item::Polygons { polygons, color } => {
                        *color == icon.rgba() && polygons.iter().flatten().all(|&p| inside(p))
                    }
                    _ => false,
                });
                assert!(
                    drawn,
                    "{at}: no icon in {:?} at ({left}, {top})",
                    icon.color
                );
            }
            for number in &page.numbers {
                let drawn = out.list.items.iter().any(|item| match item {
                    Item::Glyphs {
                        color,
                        x,
                        baseline,
                        glyphs,
                        ..
                    } => {
                        *color == number.rgba()
                            && (0.0..19.0).contains(&(baseline - number.y))
                            && glyphs
                                .iter()
                                .any(|g| (x + g.x - number.x).abs() <= LINE_WIDTH)
                    }
                    _ => false,
                });
                assert!(
                    drawn,
                    "{at}: no number in {:?} at ({}, {})",
                    number.color, number.x, number.y
                );
            }
            if !page.ink_tops.is_empty() {
                let image = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
                let tops = page.fills.iter().zip(&page.numbers);
                let tops: Vec<usize> = tops.map(|(f, n)| ink_top(&image, f.rect, n.x)).collect();
                assert_eq!(tops, page.ink_tops, "{at}: first row of each text");
            }
            if !page.ink_rows.is_empty() {
                let image = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
                assert_eq!(ink_rows(&image), page.ink_rows, "{at}: rows with ink");
            }
            if !page.lines.is_empty() {
                let image = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
                for DrawnLines { color, runs } in &page.lines {
                    let drawn = line_columns(&line_runs(&image, *color));
                    let wanted = line_columns(runs);
                    assert!(
                        drawn.keys().eq(wanted.keys()),
                        "{at}: rows of lines in {color:?} at {:?} against {:?}",
                        drawn.keys(),
                        wanted.keys()
                    );
                    for (row, wanted) in &wanted {
                        let apart = &drawn[row] ^ wanted;
                        assert!(
                            longest_stretch(&apart) <= 2,
                            "{at}: columns {apart:?} of row {row} differ in {color:?}"
                        );
                    }
                }
            }
            if !page.markers.is_empty() {
                let image = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
                let items = blocks.iter().filter(|b| b.tag == "li");
                let markers: Vec<_> = items.map(|b| marker_ink(&image, b.rect)).collect();
                let same = |(a, b): (&Option<[usize; 4]>, &Option<[usize; 4]>)| match (a, b) {
                    (Some(a), Some(b)) => a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1),
                    _ => a == b,
                };
                assert!(
                    markers.len() == page.markers.len()
                        && markers.iter().zip(&page.markers).all(same),
                    "{at}: markers {markers:?} against {:?}",
                    page.markers
                );
            }
            if let Some(lines) = &case.lines {
                let rows = |color: Rgba| -> BTreeSet<u32> {
                    decoration_fills(&out.list.items, color)
                        .iter()
                        .map(|r| r.y as u32)
                        .collect()
                };
                let [fg, accent] =
                    [[31, 35, 40], [9, 105, 218]].map(|[r, g, b]| Rgba { r, g, b, a: 255 });
                assert_eq!(
                    rows(accent),
                    BTreeSet::from([lines.underline as u32]),
                    "{at}"
                );
                let strikes = lines.strikes.iter().map(|y| *y as u32).collect();
                assert_eq!(rows(fg), strikes, "{at}");
            }
        }
    }
}

#[test]
fn a_closing_keyword_draws_the_same_with_and_without_its_tooltip() {
    let fonts = all_fonts();
    let render = |attributes: &str| {
        let body = format!(r#"<p dir="auto"><span {attributes}>Fixes</span> a bug</p>"#);
        render_markdown(&fonts, &body, &Options::new(324.0, Theme::Light)).unwrap()
    };
    let plain = render(r#"class="issue-keyword""#);
    let tooltip = render(
        r#"class="issue-keyword tooltipped tooltipped-se" aria-label="This pull request closes issue #24.""#,
    );
    assert!(warned(&plain).is_empty(), "{:?}", warned(&plain));
    assert!(warned(&tooltip).is_empty(), "{:?}", warned(&tooltip));
    assert_eq!(plain.list, tooltip.list);
    let unreviewed = render(r#"class="tooltipped""#);
    assert_eq!(warned(&unreviewed), ["span.tooltipped"]);
}

#[test]
fn a_bulleted_list_in_a_footnote_is_a_loss() {
    let fonts = all_fonts();
    let body = r##"<section data-footnotes="" class="footnotes"><h2 id="footnote-label" class="sr-only" dir="auto">Footnotes</h2><ol dir="auto"><li id="user-content-fn-1"><p dir="auto">Note</p><ul dir="auto"><li>first</li></ul></li></ol></section>"##;
    let out = render_markdown(&fonts, body, &Options::new(324.0, Theme::Light)).unwrap();
    assert_eq!(warned(&out), ["ul"]);
}

#[test]
fn a_strike_line_keeps_its_color_over_a_link() {
    let fonts = all_fonts();
    for (theme, fg, accent) in [
        (Theme::Light, [31, 35, 40, 255], [9, 105, 218, 255]),
        (Theme::Dark, [240, 246, 252, 255], [68, 147, 248, 255]),
    ] {
        for tag in ["del", "s", "strike"] {
            let body = format!(
                r#"<p dir="auto"><{tag}><a href="https://example.com/docs" rel="nofollow">an external link</a></{tag}></p>"#
            );
            let out = render_markdown(&fonts, &body, &Options::new(454.0, theme)).unwrap();
            assert!(warned(&out).is_empty(), "{body}: {:?}", warned(&out));
            let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
            let count = |rgba: [u8; 4]| pixels_of(&pm.rgba, rgba);
            assert!(
                count(fg) > 100,
                "{theme:?} {tag}: no strike line in the text color"
            );
            assert!(
                count(accent) > 100,
                "{theme:?} {tag}: no link in the accent color"
            );
        }
    }
}

#[test]
fn an_a_without_href_is_underlined_in_the_color_around_it() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let items = |body: &str| render_markdown(&fonts, body, &opts).unwrap().list.items;
    let accent = Rgba::hex(0x0969da);
    for (around, open, close) in [
        (Rgba::hex(0x1f2328), "<h3>", "</h3>"),
        (Rgba::hex(0x59636e), "<blockquote><p>", "</p></blockquote>"),
    ] {
        let mut link = items(&format!(r#"{open}<a href="/license">License</a>{close}"#));
        for item in &mut link {
            match item {
                Item::Glyphs { color, .. } | Item::Fill { color, .. } if *color == accent => {
                    *color = around;
                }
                _ => {}
            }
        }
        let name = items(&format!(r#"{open}<a name="license">License</a>{close}"#));
        assert_eq!(name, link, "{open}");
    }
}

#[test]
fn del_adds_its_own_strike_line_on_inline_code() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let fg = |inner: &str| {
        let body = format!(r#"<p dir="auto">{inner}</p>"#);
        let out = render_markdown(&fonts, &body, &opts).unwrap();
        let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
        pixels_of(&pm.rgba, [31, 35, 40, 255])
    };
    for (del, s, own) in [
        (
            "<del>a <code>c d</code> b</del>",
            "<s>a <code>c d</code> b</s>",
            true,
        ),
        (
            "<del><s>a <code>c d</code></s></del>",
            "<s><s>a <code>c d</code></s></s>",
            true,
        ),
        (
            "<del>a <tt>c d</tt> b</del>",
            "<s>a <tt>c d</tt> b</s>",
            false,
        ),
        (
            "<del>a <em><code>c d</code></em></del>",
            "<s>a <em><code>c d</code></em></s>",
            false,
        ),
        (
            "<strike>a <code>c d</code> b</strike>",
            "<s>a <code>c d</code> b</s>",
            false,
        ),
    ] {
        let (with, without) = (fg(del), fg(s));
        assert_eq!(with > without + 50, own, "{del}: {with} against {without}");
    }
}

#[test]
fn strike_lines_over_links_and_code_match_their_captures() {
    let Some(dir) = bundle() else {
        println!("strike captures skipped: no bundle at target/goldens");
        return;
    };
    let fonts = all_fonts();
    let all = fixtures();
    for key in ["l09-strike-link", "l10-strike-code"] {
        let f = all.iter().find(|f| f.key == key).expect("strike fixture");
        for variant in VARIANTS {
            let cap: Capture = json(&format!("tests/golden/page/markdown/{variant}/{key}.json"));
            let opts = Options {
                page_y: cap.frame.y.rem_euclid(1.0),
                ..f.options(cap.frame.w, theme(variant))
            };
            let out = render_markdown(&fonts, &f.body_html, &opts).unwrap();
            let (w, h, expected) =
                decode_png(&std::fs::read(dir.join(format!("{variant}/{key}.png"))).unwrap());
            let mut list = out.list.clone();
            list.height = h as f32 / DPR;
            list.width = w as f32 / DPR;
            let pm = rasterize(&fonts, &list, DPR, &Limits::default()).unwrap();
            let mask = vec![false; (w * h) as usize];
            let (diff, pixels) = count_off(&pm.rgba, &expected, &mask, TOLERANCE);
            let ratio = diff as f64 / pixels as f64;
            println!("{variant}/{key}: {:.4} %", 100.0 * ratio);
            assert!(
                ratio <= STRIKE_LIMIT,
                "{variant}/{key}: {:.4} %",
                100.0 * ratio
            );
        }
    }
}

#[test]
fn code_in_emphasis_draws_in_the_italic_mono_faces() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let mono = |body: &str| -> BTreeSet<&'static str> {
        let out = render_markdown(&fonts, body, &opts).unwrap();
        out.list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Glyphs { face, .. } => fonts.face(*face).map(|f| f.file()),
                _ => None,
            })
            .filter(|file| file.starts_with("LiberationMono"))
            .collect()
    };
    for (body, want) in [
        (
            "<p><em><code>x</code></em></p>",
            "LiberationMono-Italic.ttf",
        ),
        ("<p><i><tt>x</tt></i></p>", "LiberationMono-Italic.ttf"),
        (
            "<p><em><strong><code>x</code></strong></em></p>",
            "LiberationMono-BoldItalic.ttf",
        ),
        (
            "<h3><em><code>x</code></em></h3>",
            "LiberationMono-BoldItalic.ttf",
        ),
        (
            r#"<div class="highlight highlight-text-restructuredtext"><pre>*<span class="pl-mi">x</span>*</pre></div>"#,
            "LiberationMono-Italic.ttf",
        ),
    ] {
        assert!(mono(body).contains(want), "{body}: {:?}", mono(body));
    }
    assert_eq!(
        mono("<p><code>x</code></p>"),
        BTreeSet::from(["LiberationMono-Regular.ttf"])
    );
}

#[test]
fn tt_with_element_children_stays_unknown() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let out = render_markdown(&fonts, r#"<p dir="auto"><tt><b>x</b></tt></p>"#, &opts).unwrap();
    assert!(
        out.report
            .warnings
            .iter()
            .any(|w| w.code == WarningCode::UnknownElement && w.element == "b in tt"),
        "{:?}",
        out.report.warnings
    );
}

#[test]
fn empty_inline_code_keeps_its_padding() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let width = |body: &str| {
        let out = render_markdown(&fonts, body, &opts).unwrap();
        out.geometry.texts[0].lines[0].width
    };
    let padding = width("<p>a<code></code>b</p>") - width("<p>ab</p>");
    assert!((padding - 9.5).abs() < 1.0 / 64.0, "{padding}");
}

#[test]
fn empty_inline_code_wraps_with_the_letter_before_it() {
    let fonts = all_fonts();
    let code = r#"<code class="notranslate"></code>"#;
    for (width, ending, second) in [
        (200.0, format!("a{code} b"), "a b"),
        (200.0, format!("א{code} ב"), "א ב"),
        (200.0, format!("<span>a</span>{code} b"), "b"),
        (200.0, format!("a {code}b"), "b"),
        (206.125, format!("a{code} b"), "a b"),
        (206.125 + 1.0 / 64.0, format!("a{code} b"), "b"),
    ] {
        let mut opts = Options::new(width, Theme::Light);
        opts.origin = Origin::MarkdownEndpoint;
        let body = format!("<p>ababababababababab אב גד {ending}</p>");
        let out = render_markdown(&fonts, &body, &opts).unwrap();
        let lines = &out.geometry.texts[0].lines;
        assert_eq!(lines.len(), 2, "{body} at {width}");
        assert_eq!(lines[1].text.trim(), second, "{body} at {width}");
    }
}

#[test]
fn empty_inline_code_wraps_across_opening_but_not_closing_tags() {
    let fonts = all_fonts();
    let mut opts = Options::new(200.0, Theme::Light);
    opts.origin = Origin::MarkdownEndpoint;
    for (ending, second) in [
        ("a<del><code></code></del> b", "a b"),
        ("<del>a</del><code></code> b", "b"),
        ("a<del><em><code></code></em></del> b", "a b"),
        ("<del>a</del><em><code></code></em> b", "b"),
    ] {
        let body = format!("<p>ababababababababab אב גד {ending}</p>");
        let out = render_markdown(&fonts, &body, &opts).unwrap();
        assert!(
            out.report.warnings.is_empty(),
            "{body}: {:?}",
            out.report.warnings
        );
        let lines = &out.geometry.texts[0].lines;
        assert_eq!(lines.len(), 2, "{body}");
        assert_eq!(lines[1].text.trim(), second, "{body}");
    }
}

#[test]
fn empty_inline_code_paints_the_same_background_as_zero_width_text() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let pixels = |body: &str| {
        let out = render_markdown(&fonts, body, &opts).unwrap();
        rasterize(&fonts, &out.list, DPR, &Limits::default())
            .unwrap()
            .rgba
    };
    for body in [
        r#"<p>Result 👩<code class="notranslate"></code>💻 after</p>"#,
        "<p><code></code></p>",
        "<p>a<code></code><code></code>b</p>",
        "<p>אב<code></code>גד</p>",
        "<p>edge<code></code><br><code></code>edge</p>",
    ] {
        let empty = pixels(body);
        assert!(pixels_of(&empty, [240, 241, 242, 255]) > 0, "{body}");
        assert!(
            empty == pixels(&body.replace("</code>", "\u{200b}</code>")),
            "{body}"
        );
    }
}

#[test]
fn unsupported_elements_inside_pre_and_flattened_blocks_warn() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    for body in [
        "<pre><code><bdi>x</bdi></code></pre>",
        "<p><strong><div><bdi>x</bdi></div></strong></p>",
    ] {
        let out = render_markdown(&fonts, body, &opts).unwrap();
        assert!(warned(&out).contains(&"bdi"), "{body}: {:?}", warned(&out));
    }
}

#[test]
fn a_heading_6_keeps_its_bottom_margin_before_a_paragraph() {
    let fonts = all_fonts();
    let out = render_markdown(
        &fonts,
        "<h6>Heading</h6><p>After</p>",
        &Options::new(454.0, Theme::Light),
    )
    .unwrap();
    let [h6, p] = &out.geometry.blocks[..] else {
        panic!("{:?}", out.geometry.blocks);
    };
    assert_eq!(p.rect.y - (h6.rect.y + h6.rect.h), 16.0);
}

#[test]
fn bullets_sit_where_chromium_puts_them() {
    let fonts = all_fonts();
    for (dpr, font_scale, want) in [
        (1.0, 1.0, [11.0, 8.0, 5.0]),
        (2.0, 1.0, [12.0, 8.0, 5.0]),
        (4.0, 1.0, [12.0, 8.0, 5.0]),
        (1.0, 0.5, [3.0, 4.0, 2.0]),
        (4.0, 2.0, [30.0, 17.0, 10.0]),
        (1.0, 1.1, [14.0, 10.0, 5.0]),
    ] {
        let opts = Options {
            dpr,
            font_scale,
            ..Options::new(400.0, Theme::Light)
        };
        let out = render_markdown(&fonts, "<ul><li>x</li></ul>", &opts).unwrap();
        let bullets: Vec<[f32; 3]> = out
            .list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Fill { shape, .. } => Some([shape.rect.x, shape.rect.y, shape.rect.w]),
                _ => None,
            })
            .collect();
        assert_eq!(bullets, [want], "dpr {dpr} font scale {font_scale}");
    }
}

#[test]
fn items_without_their_own_line_keep_their_markers() {
    let fonts = all_fonts();
    let opts = Options {
        dpr: 2.0,
        ..Options::new(400.0, Theme::Light)
    };
    let cases: [(&str, &[[f32; 3]]); 4] = [
        (
            "<ul><li></li><li>x</li></ul>",
            &[[12.0, 8.0, 5.0], [12.0, 33.0, 5.0]],
        ),
        (
            "<ul><li><ul><li>x</li></ul></li></ul>",
            &[[12.0, 8.0, 5.0], [39.5, 7.5, 6.0]],
        ),
        (
            "<p>a</p><ul><li><hr></li><li>x</li></ul>",
            &[[12.0, 53.0, 5.0], [12.0, 93.0, 5.0]],
        ),
        (
            "<p>a</p><ul><li><hr><ul><li></li></ul></li><li>x</li></ul>",
            &[[12.0, 53.0, 5.0], [39.5, 92.5, 6.0], [12.0, 118.0, 5.0]],
        ),
    ];
    for (body, want) in cases {
        let out = render_markdown(&fonts, body, &opts).unwrap();
        let markers: Vec<[f32; 3]> = out
            .list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Fill { shape, .. } | Item::Border { shape, .. } if shape.rect.w < 10.0 => {
                    Some([shape.rect.x, shape.rect.y, shape.rect.w])
                }
                _ => None,
            })
            .collect();
        assert_eq!(markers, want, "{body}");
    }
}

#[test]
fn the_largest_nesting_limit_parses_a_body() {
    let mut opts = Options::new(454.0, Theme::Light);
    opts.limits.max_nesting = usize::MAX;
    assert!(render_markdown(&Fonts::new(), "", &opts).is_ok());
}

#[test]
fn an_identifier_inside_a_string_takes_the_interpolation_color() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let render = |class: &str| {
        let body =
            format!(r#"<pre><span class="pl-s">"<span class="{class}">theme</span>"</span></pre>"#);
        render_markdown(&fonts, &body, &opts).unwrap().list
    };
    assert_eq!(render("pl-s1"), render("pl-smi"));
}

#[test]
fn an_identifier_inside_a_string_escape_keeps_the_string_color() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Light);
    let render = |class: &str| {
        let body = format!(
            r#"<pre><span class="pl-s"><span class="pl-pse"><span class="{class}">x</span></span></span></pre>"#
        );
        render_markdown(&fonts, &body, &opts).unwrap().list
    };
    assert_eq!(render("pl-s1"), render("pl-unknown"));
}

#[test]
fn width_outside_the_range_fails() {
    let fonts = Fonts::new();
    let l = Limits::default();
    for ok in [l.min_width, l.max_width] {
        assert!(
            render_markdown(&fonts, body(), &Options::new(ok, Theme::Light)).is_ok(),
            "{ok}"
        );
    }
    for bad in [l.min_width - 1.0, l.max_width + 1.0, f32::NAN] {
        let err = render_markdown(&fonts, body(), &Options::new(bad, Theme::Light)).map(|_| ());
        assert!(
            matches!(
                err,
                Err(MarkdownError::Limit(LimitError::SurfaceWidth { .. }))
            ),
            "{bad}: {err:?}"
        );
    }
}

#[test]
fn font_scale_outside_the_range_fails() {
    let fonts = Fonts::new();
    let l = Limits::default();
    for (scale, ok) in [
        (l.min_font_scale, true),
        (l.max_font_scale, true),
        (0.49, false),
        (2.01, false),
    ] {
        let opts = Options {
            font_scale: scale,
            ..Options::new(454.0, Theme::Light)
        };
        let got = render_markdown(&fonts, body(), &opts).map(|_| ());
        if ok {
            assert!(got.is_ok(), "{scale}: {got:?}");
        } else {
            assert!(
                matches!(got, Err(MarkdownError::Limit(LimitError::FontScale { .. }))),
                "{scale}: {got:?}"
            );
        }
    }
}

fn glyph_items(out: &sosie_core::github::Rendered) -> Vec<(f32, f32)> {
    out.list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs {
                x,
                baseline,
                glyphs,
                ..
            } => glyphs.first().map(|g| (x + g.x, *baseline)),
            _ => None,
        })
        .collect()
}

#[test]
fn glyph_rows_round_like_chromium() {
    let fonts = all_fonts();
    for (page_y, rows) in [
        (0.25, [29, 30]),
        (0.625, [31, 30]),
        (0.875, [30, 31]),
        (0.9375, [30, 31]),
    ] {
        let opts = Options {
            page_y,
            ..Options::new(454.0, Theme::Light)
        };
        let out = render_markdown(&fonts, "<p>l<code>l</code></p>", &opts).unwrap();
        let got: Vec<i64> = glyph_items(&out)
            .iter()
            .map(|(_, b)| (b * 2.0).round() as i64)
            .collect();
        assert_eq!(got, rows, "page y {page_y}");
    }
}

#[test]
fn inline_items_start_where_chromium_puts_them() {
    let fonts = all_fonts();
    let body = "<p>The old plan <del>used three passes</del> uses one pass</p>";
    let out = render_markdown(&fonts, body, &Options::new(454.0, Theme::Light)).unwrap();
    let starts: Vec<f32> = glyph_items(&out).iter().map(|(x, _)| x * 64.0).collect();
    assert_eq!(starts, [0.0, 5419.0, 13011.0]);
}

#[test]
fn page_y_outside_one_css_pixel_fails() {
    let fonts = Fonts::new();
    for (page_y, ok) in [
        (0.0, true),
        (0.99, true),
        (-0.01, false),
        (1.0, false),
        (f32::NAN, false),
    ] {
        let opts = Options {
            page_y,
            ..Options::new(454.0, Theme::Light)
        };
        let got = render_markdown(&fonts, body(), &opts).map(|_| ());
        assert_eq!(got.is_ok(), ok, "{page_y}: {got:?}");
    }
}

#[test]
fn dpr_outside_the_range_fails() {
    let fonts = Fonts::new();
    for (dpr, ok) in [(1.0, true), (4.0, true), (0.9, false), (4.1, false)] {
        let opts = Options {
            dpr,
            ..Options::new(454.0, Theme::Light)
        };
        let got = render_markdown(&fonts, body(), &opts).map(|_| ());
        assert_eq!(got.is_ok(), ok, "{dpr}: {got:?}");
    }
}

#[test]
fn output_above_the_pixel_limit_fails() {
    let fonts = Fonts::new();
    let tall = "<p>x</p>".repeat(1_000);
    let limits = Limits {
        max_height_px: 2_000,
        ..Limits::default()
    };
    let got = render_markdown(
        &fonts,
        &tall,
        &Options {
            limits,
            ..Options::new(454.0, Theme::Light)
        },
    )
    .map(|_| ());
    assert!(
        matches!(got, Err(MarkdownError::Limit(LimitError::Height { .. }))),
        "{got:?}"
    );
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Permalinks {
    cases: Vec<PermalinkCase>,
    tasks: Vec<PermalinkTask>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermalinkTask {
    key: String,
    body_html: String,
    github: BTreeMap<String, PermalinkTaskPage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermalinkTaskPage {
    body_width: f32,
    #[serde(rename = "box")]
    frame: PermalinkRect,
    height: f32,
    checkboxes: Vec<[f32; 2]>,
    texts: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermalinkCase {
    key: String,
    origin: String,
    body_html: String,
    github: BTreeMap<String, PermalinkPage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermalinkPage {
    body_width: f32,
    #[serde(rename = "box")]
    frame: PermalinkRect,
    border: [u8; 3],
    header: PermalinkHeader,
    file: PermalinkText,
    range: PermalinkRange,
    rows: Vec<PermalinkRow>,
    after: f32,
    bullet: Option<PermalinkBullet>,
}

#[derive(Deserialize)]
struct LongPermalinks {
    cases: Vec<LongPermalink>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LongPermalink {
    key: String,
    body_html: String,
    last_line: String,
    github: BTreeMap<String, LongPermalinkPage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LongPermalinkPage {
    body_width: f32,
    after: f32,
    height: f32,
}

#[derive(Deserialize)]
struct WrappedPermalinks {
    cases: Vec<WrappedPermalink>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WrappedPermalink {
    key: String,
    body_html: String,
    github: BTreeMap<String, WrappedPermalinkPage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WrappedPermalinkPage {
    body_width: f32,
    after: f32,
    height: f32,
    rows: Vec<Vec<(String, f32, f32)>>,
}

#[derive(Deserialize)]
struct PermalinkBullet {
    top: f32,
    bottom: f32,
}

#[derive(Deserialize)]
struct PermalinkRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Deserialize)]
struct PermalinkHeader {
    background: [u8; 3],
}

#[derive(Deserialize)]
struct PermalinkText {
    x: f32,
    color: [u8; 3],
    size: f32,
}

#[derive(Deserialize)]
struct PermalinkRange {
    text: String,
    color: [u8; 3],
    sha: PermalinkSha,
}

#[derive(Deserialize)]
struct PermalinkSha {
    color: [u8; 3],
    size: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermalinkRow {
    number_right: f32,
    number_color: [u8; 3],
    code_x: f32,
    code_color: [u8; 3],
}

#[test]
fn permalink_snippets_draw_like_github() {
    let fonts = all_fonts();
    let fixture: Permalinks = json("tests/fixtures/github/permalink-snippet.json");
    let rgba = |[r, g, b]: [u8; 3]| Rgba { r, g, b, a: 255 };
    let near = |a: f32, b: f32| (a - b).abs() <= 0.01;
    let mut checked = 0;
    for case in &fixture.cases {
        for (variant, page) in &case.github {
            let at = format!("{} {variant}", case.key);
            let theme = if variant.starts_with("dark") {
                Theme::Dark
            } else {
                Theme::Light
            };
            let opts = Options {
                origin: match case.origin.as_str() {
                    "posted" => Origin::Posted,
                    _ => Origin::MarkdownEndpoint,
                },
                ..Options::new(page.body_width, theme)
            };
            let out = render_markdown(&fonts, &case.body_html, &opts)
                .unwrap_or_else(|e| panic!("{at}: {e}"));
            let lost: Vec<_> = out
                .report
                .warnings
                .iter()
                .filter(|w| w.code.impact() == Impact::Loss)
                .collect();
            assert!(lost.is_empty(), "{at}: {lost:?}");
            let boxed = out
                .geometry
                .blocks
                .iter()
                .find(|b| b.tag == "div.Box")
                .unwrap_or_else(|| panic!("{at}: no snippet box"));
            let f = &page.frame;
            assert!(
                near(boxed.rect.x, f.x)
                    && near(boxed.rect.y, f.y)
                    && near(boxed.rect.w, f.w)
                    && near(boxed.rect.h, f.h),
                "{at}: sosie {:?}, GitHub {} {} {} {}",
                boxed.rect,
                f.x,
                f.y,
                f.w,
                f.h
            );
            let after = out
                .geometry
                .blocks
                .iter()
                .find(|b| b.tag == "p" && b.rect.h > 0.0 && b.rect.y > f.y)
                .unwrap_or_else(|| panic!("{at}: no paragraph after the snippet"));
            assert!(
                near(after.rect.y, page.after),
                "{at}: next paragraph at {}, GitHub {}",
                after.rect.y,
                page.after
            );
            let lines = |tag: &str| -> Vec<(String, f32, f32)> {
                out.geometry
                    .texts
                    .iter()
                    .filter(|t| t.tag == tag)
                    .flat_map(|t| &t.lines)
                    .map(|l| (l.text.trim().to_string(), l.x, l.x + l.width))
                    .collect()
            };
            let header = lines("p");
            let range = header
                .iter()
                .find(|l| l.0 == page.range.text)
                .unwrap_or_else(|| panic!("{at}: {header:?}"));
            assert!(near(range.1, page.file.x), "{at}: range at {}", range.1);
            let numbers = lines("td.blob-num");
            let code = lines("td");
            assert_eq!(numbers.len(), page.rows.len(), "{at}: line numbers");
            assert_eq!(code.len(), page.rows.len(), "{at}: code lines");
            for ((row, number), line) in page.rows.iter().zip(&numbers).zip(&code) {
                assert!(
                    near(number.2, row.number_right),
                    "{at}: number {} ends at {}, GitHub {}",
                    number.0,
                    number.2,
                    row.number_right
                );
                assert!(
                    near(line.1, row.code_x),
                    "{at}: code starts at {}, GitHub {}",
                    line.1,
                    row.code_x
                );
            }
            let glyphs: BTreeSet<([u8; 3], u32)> = out
                .list
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Glyphs { color, size, .. } => {
                        Some(([color.r, color.g, color.b], (size * 100.0).round() as u32))
                    }
                    _ => None,
                })
                .collect();
            let row = &page.rows[0];
            for (what, color, size) in [
                ("file link", page.file.color, page.file.size),
                ("range", page.range.color, page.file.size),
                ("sha", page.range.sha.color, page.range.sha.size),
                ("line number", row.number_color, page.file.size),
                ("code", row.code_color, page.file.size),
            ] {
                assert!(
                    glyphs.contains(&(color, (size * 100.0).round() as u32)),
                    "{at}: no {what} glyphs in {color:?} at {size} px"
                );
            }
            let fills = |c: [u8; 3]| {
                out.list.items.iter().any(|i| {
                    matches!(i, Item::Fill { color, .. } | Item::Border { color, .. } if *color == rgba(c))
                })
            };
            if let Some(bullet) = &page.bullet {
                let discs: Vec<f32> = out
                    .list
                    .items
                    .iter()
                    .filter_map(|i| match i {
                        Item::Fill { shape, .. }
                            if shape.rect.x + shape.rect.w <= f.x
                                && shape.radii.tl.x > 0.0
                                && shape.rect.w < 8.0 =>
                        {
                            Some(shape.rect.y + shape.rect.h / 2.0)
                        }
                        _ => None,
                    })
                    .collect();
                let want = (bullet.top + bullet.bottom) / 2.0;
                assert!(
                    matches!(discs[..], [y] if (y - want).abs() <= 1.0),
                    "{at}: bullet centers {discs:?}, GitHub {want}"
                );
            }
            assert!(fills(page.border), "{at}: border {:?}", page.border);
            assert!(
                fills(page.header.background),
                "{at}: header {:?}",
                page.header.background
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 8);
}

#[test]
fn a_long_permalink_snippet_ends_after_240_px_of_code() {
    let fonts = all_fonts();
    let fixture: LongPermalinks = json("tests/fixtures/github/permalink-long.json");
    let near = |a: f32, b: f32| (a - b).abs() <= 0.01;
    let mut clipped = BTreeMap::new();
    for case in &fixture.cases {
        for (surface, page) in &case.github {
            let at = format!("{} {surface}", case.key);
            let opts = Options {
                surface: match surface.as_str() {
                    "issue" => Surface::Issue,
                    _ => Surface::PullRequest,
                },
                ..Options::new(page.body_width, Theme::Light)
            };
            let out = render_markdown(&fonts, &case.body_html, &opts).unwrap();
            let after = out.geometry.blocks.iter().rfind(|b| b.tag == "p").unwrap();
            assert!(near(after.rect.y, page.after), "{at}: {:?}", after.rect);
            assert!(near(out.report.height, page.height), "{at}");
            let texts = out.geometry.texts.iter();
            let numbers: Vec<_> = texts.filter(|t| t.tag == "td.blob-num").collect();
            let last = &numbers.last().unwrap().lines[0].text;
            assert_eq!((numbers.len(), last), (12, &case.last_line), "{at}");
            clipped.insert(at, out.report.clipped_lines);
        }
    }
    for surface in ["issue", "pull"] {
        let of = |lines: &str| clipped[&format!("{lines}-lines {surface}")];
        assert_eq!(of("thirteen"), of("twelve") + 1, "{clipped:?}");
    }
}

#[test]
fn a_permalink_snippet_wraps_in_a_description_like_on_github() {
    let fonts = all_fonts();
    let fixture: WrappedPermalinks = json("tests/fixtures/github/permalink-wrap.json");
    let near = |a: f32, b: f32| (a - b).abs() <= 0.01;
    for case in &fixture.cases {
        for (viewport, page) in &case.github {
            let at = format!("{} {viewport}", case.key);
            let opts = Options {
                surface: Surface::PullRequestDescription,
                ..Options::new(page.body_width, Theme::Light)
            };
            let out = render_markdown(&fonts, &case.body_html, &opts).unwrap();
            let after = out.geometry.blocks.iter().rfind(|b| b.tag == "p").unwrap();
            assert!(near(after.rect.y, page.after), "{at}: {:?}", after.rect);
            assert!(near(out.report.height, page.height), "{at}");
            let texts = out.geometry.texts.iter().filter(|t| t.tag == "td");
            let rows: Vec<_> = texts
                .map(|t| t.lines.iter().filter(|l| !l.text.trim().is_empty()))
                .map(|lines| lines.collect::<Vec<_>>())
                .filter(|lines| !lines.is_empty())
                .collect();
            let cut = page.rows.iter().map(Vec::len).sum::<usize>() > 12;
            assert_eq!(out.report.clipped_lines > 0, cut, "{at}");
            assert!(cut || rows.len() == page.rows.len(), "{at}: rows");
            for (row, github) in rows.iter().zip(&page.rows) {
                let drawn: Vec<_> = row.iter().map(|l| normalize(&l.text)).collect();
                let expected: Vec<_> = github.iter().map(|l| normalize(&l.0)).collect();
                assert_eq!(drawn, expected, "{at}");
                for (line, (text, x, width)) in row.iter().zip(github) {
                    let indented = text.starts_with([' ', '\t']);
                    let placed = indented || (line.x - x).abs() <= LINE_WIDTH;
                    let wide = (line.width - width).abs() <= LINE_WIDTH;
                    assert!(placed && wide, "{at}: {line:?} against {x} {width}");
                }
            }
        }
    }
}

#[test]
fn permalink_snippets_in_task_items_draw_like_github() {
    let fonts = all_fonts();
    let fixture: Permalinks = json("tests/fixtures/github/permalink-snippet.json");
    let near = |a: f32, b: f32| (a - b).abs() <= 0.01;
    let mut wrong = Vec::new();
    let mut checked = 0;
    for task in &fixture.tasks {
        for (surface, page) in &task.github {
            let at = format!("{} {surface}", task.key);
            let opts = Options {
                origin: Origin::MarkdownEndpoint,
                surface: match surface.as_str() {
                    "issue" => Surface::Issue,
                    "pull" => Surface::PullRequest,
                    _ => Surface::PullRequestDescription,
                },
                ..Options::new(page.body_width, Theme::Light)
            };
            let out = render_markdown(&fonts, &task.body_html, &opts)
                .unwrap_or_else(|e| panic!("{at}: {e}"));
            checked += 1;
            let lost: Vec<_> = out
                .report
                .warnings
                .iter()
                .filter(|w| w.code.impact() == Impact::Loss)
                .map(|w| &w.element)
                .collect();
            if !lost.is_empty() {
                wrong.push(format!("{at}: lost {lost:?}"));
            }
            let f = &page.frame;
            let found = out.geometry.blocks.iter().find(|b| b.tag == "div.Box");
            if !found.is_some_and(|b| {
                near(b.rect.x, f.x)
                    && near(b.rect.y, f.y)
                    && near(b.rect.w, f.w)
                    && near(b.rect.h, f.h)
            }) {
                wrong.push(format!(
                    "{at}: box {:?}, GitHub {} {} {} {}",
                    found.map(|b| b.rect),
                    f.x,
                    f.y,
                    f.w,
                    f.h
                ));
            }
            if !near(out.report.height, page.height) {
                wrong.push(format!(
                    "{at}: height {}, GitHub {}",
                    out.report.height, page.height
                ));
            }
            let boxes: Vec<[f32; 2]> = out
                .geometry
                .checkboxes
                .iter()
                .map(|c| [c.rect.x, c.rect.y])
                .collect();
            let placed = boxes.len() == page.checkboxes.len()
                && boxes
                    .iter()
                    .zip(&page.checkboxes)
                    .all(|(a, b)| (a[0] - b[0]).abs() <= 0.5 && (a[1] - b[1]).abs() <= 0.5);
            if !placed {
                wrong.push(format!(
                    "{at}: checkboxes {boxes:?}, GitHub {:?}",
                    page.checkboxes
                ));
            }
            let words: Vec<&str> = out
                .geometry
                .texts
                .iter()
                .flat_map(|t| &t.lines)
                .flat_map(|l| l.text.split_whitespace())
                .collect();
            let missing: Vec<_> = page
                .texts
                .iter()
                .filter(|w| !words.contains(&w.as_str()))
                .collect();
            if !missing.is_empty() {
                wrong.push(format!("{at}: no text {missing:?}"));
            }
        }
    }
    assert_eq!(checked, 39);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_task_draws_the_blocks_after_its_permalink() {
    let fonts = all_fonts();
    let fixture: Permalinks = json("tests/fixtures/github/permalink-snippet.json");
    let tight = &fixture
        .tasks
        .iter()
        .find(|t| t.key == "tight-only")
        .unwrap()
        .body_html;
    let end = tight.rfind("</li>").unwrap();
    for (block, element, word) in [
        (
            "\n<pre lang=\"text\" class=\"notranslate\"><code class=\"notranslate\">CodeWord\n</code></pre>\n",
            "pre",
            "CodeWord",
        ),
        (
            "\n<ul dir=\"auto\">\n<li>NestedPlain</li>\n</ul>\n",
            "ul",
            "NestedPlain",
        ),
    ] {
        let body = format!("{}{block}{}", &tight[..end], &tight[end..]);
        let opts = Options {
            origin: Origin::MarkdownEndpoint,
            ..Options::new(324.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &body, &opts).unwrap();
        assert!(
            out.geometry.blocks.iter().any(|b| b.tag == "div.Box"),
            "{element}: no snippet box"
        );
        let words: Vec<&str> = out
            .geometry
            .texts
            .iter()
            .flat_map(|t| &t.lines)
            .flat_map(|l| l.text.split_whitespace())
            .collect();
        assert!(words.contains(&word), "{element}: no {word}, drew {words:?}");
        assert!(warned(&out).is_empty(), "{element}: {:?}", warned(&out));
    }
}

#[test]
fn a_permalink_snippet_keeps_its_space_in_a_quote() {
    let fonts = all_fonts();
    let fixture: Permalinks = json("tests/fixtures/github/permalink-snippet.json");
    let task = &fixture.tasks[0].body_html;
    let snippet = &task[task.find("<div class=\"Box ").unwrap()..task.rfind("</li>").unwrap()];
    let quoted = |inner: &str| format!("<blockquote>\n{inner}\n</blockquote>");
    let listed = |inner: &str| format!("<ul dir=\"auto\">\n<li>\n{inner}\n</li>\n</ul>");
    let alerts: Alerts = json("tests/fixtures/github/alerts.json");
    let (title, _) = alerts.body_html.split_once("</p>").unwrap();
    let noted = |inner: &str| format!("{title}</p>\n{inner}\n</div>");
    for (body, chromium) in [
        (snippet.to_string(), (0.0, 0.0)),
        (quoted(snippet), (8.0, 8.0)),
        (quoted(&quoted(snippet)), (8.0, 8.0)),
        (quoted(&listed(snippet)), (8.0, 8.0)),
        (listed(&quoted(snippet)), (8.0, 16.0)),
        (noted(snippet), (40.0, 16.0)),
        (noted(&quoted(snippet)), (40.0, 16.0)),
    ] {
        let out = render_markdown(&fonts, &body, &Options::new(324.0, Theme::Light)).unwrap();
        let mut blocks = out.geometry.blocks.iter();
        let found = blocks.find(|b| b.tag == "div.Box").unwrap().rect;
        let below = out.list.height - found.y - found.h;
        assert_eq!((found.y, below), chromium, "{body}");
    }
}

#[test]
fn a_permalink_snippet_paints_nothing_right_of_its_code_column() {
    let fonts = all_fonts();
    let fixture: Permalinks = json("tests/fixtures/github/permalink-snippet.json");
    let case = &fixture.cases[0];
    let html = format!("<blockquote>{}</blockquote>", case.body_html);
    let opts = Options {
        origin: Origin::Posted,
        ..Options::new(324.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    assert!(out.report.clipped_lines > 0);
    let snippet = out
        .geometry
        .blocks
        .iter()
        .find(|b| b.tag == "div.Box")
        .unwrap()
        .rect;
    let rows = 2.0 * 20.0;
    let bottom = snippet.y + snippet.h - 1.0;
    let corner = 6.0;
    let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
    let px = |v: f32| (v * DPR).round() as u32;
    let page = [255, 255, 255, 255];
    let border = [209, 217, 224, 255];
    let inked: Vec<(u32, u32)> = (px(bottom - rows)..px(bottom - corner))
        .flat_map(|y| (px(snippet.x + snippet.w - 1.0)..pm.width).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let i = ((y * pm.width + x) * 4) as usize;
            let want = if x < px(snippet.x + snippet.w) {
                border
            } else {
                page
            };
            pm.rgba[i..i + 4] != want
        })
        .collect();
    assert!(
        inked.is_empty(),
        "{} pixels right of the code: {:?}",
        inked.len(),
        &inked[..inked.len().min(8)]
    );
}

#[derive(Deserialize)]
struct Panels {
    cases: Vec<Panel>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Panel {
    key: String,
    body_html: String,
    github: BTreeMap<String, BTreeMap<String, PanelPage>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PanelPage {
    page_y: f32,
    body_width: f32,
    height: f32,
    blocks: Vec<Block>,
    summaries: Vec<PanelSummary>,
}

#[derive(Deserialize)]
struct PanelSummary {
    rect: Rect,
    color: [u8; 3],
    lines: Vec<Line>,
    marker: Ink,
}

#[derive(Deserialize, Debug, Clone, Copy)]
struct Ink {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    area: f32,
    cx: f32,
    cy: f32,
    rows: f32,
}

const INK_COLUMNS: f32 = 12.0;

fn bare(s: &str) -> String {
    s.split_whitespace().collect()
}
const INK_EDGE: f32 = 0.5;
const INK_AREA: f32 = 0.03;
const INK_CENTROID: f32 = 0.1;
const INK_COLOR: u8 = 3;

fn ink(
    rgba: &[u8],
    width: u32,
    at: (f32, f32),
    size: (f32, f32),
    color: [u8; 3],
) -> Option<(Ink, [u8; 3])> {
    let (x0, y0) = ((at.0 * DPR).round() as u32, (at.1 * DPR).round() as u32);
    let (w, h) = ((size.0 * DPR) as u32, (size.1 * DPR).round() as u32);
    let px = |x: u32, y: u32| {
        let i = (((y0 + y) * width + x0 + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let mut counts: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    for y in 0..h {
        for x in 0..w {
            *counts.entry(px(x, y)).or_default() += 1;
        }
    }
    let bg = counts
        .iter()
        .max_by_key(|(_, n)| **n)
        .map(|(c, _)| *c)
        .unwrap();
    let span: Vec<f32> = (0..3).map(|k| color[k] as f32 - bg[k] as f32).collect();
    let norm: f32 = span.iter().map(|v| v * v).sum();
    let (mut area, mut cx, mut cy) = (0.0, 0.0, 0.0);
    let mut bounds: Option<[u32; 4]> = None;
    let mut darkest = (0.0, bg);
    for y in 0..h {
        for x in 0..w {
            let p = px(x, y);
            let c = ((0..3)
                .map(|k| (p[k] as f32 - bg[k] as f32) * span[k])
                .sum::<f32>()
                / norm)
                .clamp(0.0, 1.0);
            if c > darkest.0 {
                darkest = (c, p);
            }
            if c <= 0.05 {
                continue;
            }
            area += c;
            cx += c * (x as f32 + 0.5);
            cy += c * (y as f32 + 0.5);
            let b = bounds.get_or_insert([x, y, x, y]);
            *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
    }
    let [bx0, by0, bx1, by1] = bounds?;
    Some((
        Ink {
            x: bx0 as f32 / DPR,
            y: by0 as f32 / DPR,
            w: (bx1 - bx0 + 1) as f32 / DPR,
            h: (by1 - by0 + 1) as f32 / DPR,
            area: area / DPR / DPR,
            cx: cx / area / DPR,
            cy: cy / area / DPR,
            rows: h as f32 / DPR,
        },
        darkest.1,
    ))
}

#[test]
fn details_panels_draw_like_github() {
    let checked = draws_like_github("tests/fixtures/github/details.json");
    assert!(checked >= 3 * 4 * 12, "{checked} summaries");
}

#[test]
fn heading_blocks_of_a_file_draw_like_github() {
    draws_like_github("tests/fixtures/github/file-headings.json");
}

#[test]
fn a_heading_block_of_the_markdown_endpoint_draws_like_the_one_of_the_page() {
    let fonts = all_fonts();
    let opts = Options::new(390.0, Theme::Light);
    let fixture: Panels = json("tests/fixtures/github/file-headings.json");
    for case in &fixture.cases {
        let mut endpoint = case.body_html.replace(r#" tabindex="-1""#, "");
        while let Some((before, icon)) =
            endpoint.split_once(r#"<svg data-component="Octicon" class="octicon octicon-link""#)
        {
            let (_, after) = icon.split_once("</svg>").unwrap();
            endpoint = format!(
                r#"{before}<span aria-hidden="true" class="octicon octicon-link"></span>{after}"#
            );
        }
        assert_ne!(endpoint, case.body_html, "{}", case.key);
        let page = render_markdown(&fonts, &case.body_html, &opts).unwrap();
        let endpoint = render_markdown(&fonts, &endpoint, &opts).unwrap();
        assert_eq!(endpoint.report, page.report, "{}", case.key);
        assert!(endpoint.list == page.list, "{}", case.key);
    }
}

fn draws_like_github(path: &str) -> usize {
    let fonts = all_fonts();
    let fixture: Panels = json(path);
    let limits = Limits::default();
    let mut checked = 0;
    let mut failures: Vec<String> = Vec::new();
    for case in &fixture.cases {
        for (surface, variants) in &case.github {
            for (variant, page) in variants {
                let at = format!("{} {surface} {variant}", case.key);
                let opts = Options {
                    surface: match surface.as_str() {
                        "issue" => Surface::Issue,
                        "pull" => Surface::PullRequest,
                        _ => Surface::PullRequestDescription,
                    },
                    page_y: page.page_y,
                    origin: Origin::MarkdownEndpoint,
                    ..Options::new(page.body_width, theme(variant))
                };
                let out = render_markdown(&fonts, &case.body_html, &opts)
                    .unwrap_or_else(|e| panic!("{at}: {e}"));
                if !out.report.warnings.is_empty() {
                    failures.push(format!("{at}: {:?}", out.report.warnings));
                }
                let near = |a: f32, b: f32| (a - b).abs() <= 1.0 / 64.0;
                if !near(out.report.height, page.height) {
                    failures.push(format!(
                        "{at}: height {} against {}",
                        out.report.height, page.height
                    ));
                }
                let ours: Vec<_> = out
                    .geometry
                    .blocks
                    .iter()
                    .filter(|b| b.tag != "td" && b.tag != "th")
                    .map(|b| (b.tag, b.rect.x, b.rect.y, b.rect.w, b.rect.h))
                    .collect();
                let theirs: Vec<_> = page
                    .blocks
                    .iter()
                    .map(|b| (b.tag.as_str(), b.rect.x, b.rect.y, b.rect.w, b.rect.h))
                    .collect();
                let same = ours.len() == theirs.len()
                    && ours.iter().zip(&theirs).all(|(a, b)| {
                        a.0 == b.0
                            && near(a.1, b.1)
                            && near(a.2, b.2)
                            && (a.0 == "table" || near(a.3, b.3))
                            && near(a.4, b.4)
                    });
                if !same {
                    failures.push(format!("{at}: blocks {ours:?} against {theirs:?}"));
                }
                let lines: Vec<_> = out
                    .geometry
                    .texts
                    .iter()
                    .filter(|t| t.tag == "summary")
                    .collect();
                let mut list = out.list.clone();
                list.height = list.height.ceil();
                let pm =
                    rasterize(&fonts, &list, DPR, &limits).unwrap_or_else(|e| panic!("{at}: {e}"));
                let lift = (page.page_y * DPR).round() / DPR;
                for s in &page.summaries {
                    let Some(text) = lines.iter().find(|t| {
                        t.lines.first().is_some_and(|l| {
                            s.lines
                                .first()
                                .is_some_and(|m| bare(&l.text) == bare(&m.text))
                        })
                    }) else {
                        failures.push(format!(
                            "{at}: no summary drawn as {:?}",
                            s.lines.first().map(|l| &l.text)
                        ));
                        continue;
                    };
                    let lined = text.lines.len() == s.lines.len()
                        && text.lines.iter().zip(&s.lines).all(|(l, m)| {
                            bare(&l.text) == bare(&m.text)
                                && !l.text.starts_with(char::is_whitespace)
                                && (l.x - m.x).abs() <= LINE_WIDTH
                                && (l.width - m.w).abs() <= LINE_WIDTH
                        });
                    if !lined {
                        let ours: Vec<_> =
                            text.lines.iter().map(|l| (&l.text, l.x, l.width)).collect();
                        let theirs: Vec<_> = s.lines.iter().map(|l| (&l.text, l.x, l.w)).collect();
                        failures.push(format!("{at}: summary lines {ours:?} against {theirs:?}"));
                    }
                    let top = s.rect.y + page.page_y - lift;
                    let Some((got, color)) = ink(
                        &pm.rgba,
                        pm.width,
                        (s.rect.x, top),
                        (INK_COLUMNS, s.marker.rows),
                        s.color,
                    ) else {
                        failures.push(format!("{at}: no marker ink"));
                        continue;
                    };
                    let want = s.marker;
                    let inked = [
                        (got.x, want.x),
                        (got.y, want.y),
                        (got.x + got.w, want.x + want.w),
                        (got.y + got.h, want.y + want.h),
                    ]
                    .iter()
                    .all(|(a, b)| (a - b).abs() <= INK_EDGE)
                        && (got.area - want.area).abs() <= INK_AREA * want.area
                        && (got.cx - want.cx).abs() <= INK_CENTROID
                        && (got.cy - want.cy).abs() <= INK_CENTROID
                        && (0..3).all(|k| color[k].abs_diff(s.color[k]) <= INK_COLOR);
                    if !inked {
                        failures.push(format!(
                            "{at}: marker ink {got:?} in {color:?} against {want:?} in {:?}",
                            s.color
                        ));
                    }
                    checked += 1;
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures: {failures:#?}",
        failures.len()
    );
    checked
}

#[test]
fn content_in_a_closed_panel_is_no_loss() {
    let fonts = all_fonts();
    let panel = |open: &str| {
        format!(
            r#"<details{open}><summary>Math</summary><p dir="auto"><math-renderer class="js-inline-math" style="display: inline-block" data-run-id="1">$x$</math-renderer> <a href="https://example.com/a.png"><img src="https://example.com/a.png" alt="a"></a></p></details>"#
        )
    };
    let lost = |html: &str| -> BTreeSet<(WarningCode, String)> {
        render_markdown(&fonts, html, &Options::new(454.0, Theme::Light))
            .unwrap()
            .report
            .warnings
            .into_iter()
            .filter(|w| w.code.impact() == Impact::Loss)
            .map(|w| (w.code, w.element))
            .collect()
    };
    assert_eq!(lost(&panel("")), BTreeSet::new());
    assert_eq!(
        lost(&panel(r#" open="""#)),
        BTreeSet::from([
            (WarningCode::UnsupportedElement, "math-renderer".to_string()),
            (WarningCode::MissingMedia, "img".to_string()),
        ])
    );
}

#[test]
fn a_closed_panel_paints_only_its_summary() {
    let fonts = all_fonts();
    let opts = Options::new(454.0, Theme::Dark);
    let paint = |content: &str| {
        render_markdown(
            &fonts,
            &format!("<details><summary>Release notes</summary>{content}</details>\n<p dir=\"auto\">After.</p>"),
            &opts,
        )
        .unwrap()
        .list
    };
    assert_eq!(
        paint("\n<p dir=\"auto\">Hidden <strong>text</strong>.</p>\n<blockquote>\n<p dir=\"auto\">Quoted.</p>\n</blockquote>\n"),
        paint("")
    );
}

#[test]
fn any_open_value_opens_the_panel_without_warnings() {
    let fonts = all_fonts();
    let panel = |open: &str| {
        render_markdown(
            &fonts,
            &format!(r#"<details{open}><summary>Keys</summary><p dir="auto">Shown.</p></details>"#),
            &Options::new(454.0, Theme::Light),
        )
        .unwrap()
    };
    let flag = panel(r#" open="""#);
    for open in [r#" open="open""#, r#" open="false""#] {
        let out = panel(open);
        assert!(
            out.report.warnings.is_empty(),
            "{open}: {:?}",
            out.report.warnings
        );
        assert_eq!(out.list, flag.list, "{open}");
    }
}

#[derive(Deserialize)]
struct CodeBlocks {
    cases: Vec<CodeBlockCase>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodeBlockCase {
    key: String,
    markdown_html: String,
    body_html: String,
    github: BTreeMap<String, BTreeMap<String, CodeBlockPage>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodeBlockPage {
    body_width: f32,
    page_y: f32,
    height: f32,
    blocks: Vec<Block>,
    buttons: Vec<Rect>,
}

#[test]
fn code_blocks_draw_like_the_posted_comment_from_either_origin() {
    let fonts = all_fonts();
    let fixture: CodeBlocks = json("tests/fixtures/github/code-blocks.json");
    let near = |a: f32, b: f32| (a - b).abs() <= CAPTURE_EDGE;
    let mut wrong = Vec::new();
    let mut checked = 0;
    for case in &fixture.cases {
        for (surface, pages) in &case.github {
            for (variant, page) in pages {
                for (origin, html) in [
                    (Origin::Posted, &case.body_html),
                    (Origin::MarkdownEndpoint, &case.markdown_html),
                ] {
                    let at = format!("{} {surface} {variant} {origin:?}", case.key);
                    let opts = Options {
                        origin,
                        page_y: page.page_y,
                        surface: match surface.as_str() {
                            "issue" => Surface::Issue,
                            "pull" => Surface::PullRequest,
                            _ => Surface::PullRequestDescription,
                        },
                        ..Options::new(page.body_width, theme(variant))
                    };
                    let out = render_markdown(&fonts, html, &opts)
                        .unwrap_or_else(|e| panic!("{at}: {e}"));
                    checked += 1;
                    let lost: Vec<_> = out
                        .report
                        .warnings
                        .iter()
                        .filter(|w| w.code.impact() == Impact::Loss)
                        .collect();
                    if !lost.is_empty() {
                        wrong.push(format!("{at}: {lost:?}"));
                    }
                    let buttons = &out.geometry.copy_buttons;
                    if buttons.len() != page.buttons.len()
                        || buttons.iter().zip(&page.buttons).any(|(a, b)| {
                            !(near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h))
                        })
                    {
                        wrong.push(format!(
                            "{at}: copy buttons {buttons:?} against {:?}",
                            page.buttons
                        ));
                    }
                    let ours: Vec<_> = out
                        .geometry
                        .blocks
                        .iter()
                        .map(|b| (b.tag, b.rect.x, b.rect.y, b.rect.w, b.rect.h))
                        .collect();
                    let same = ours.len() == page.blocks.len()
                        && ours.iter().zip(&page.blocks).all(|(a, b)| {
                            let r = b.rect;
                            a.0 == b.tag
                                && near(a.1, r.x)
                                && near(a.2, r.y)
                                && near(a.3, r.w)
                                && near(a.4, r.h)
                        });
                    if !same || !near(out.report.height, page.height) {
                        wrong.push(format!(
                            "{at}: height {} against {}, blocks {ours:?}",
                            out.report.height, page.height
                        ));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(checked, 24 * 3 * 4 * 2);
}

#[derive(Deserialize)]
struct FilePages {
    cases: BTreeMap<String, String>,
    pages: BTreeMap<String, BTreeMap<String, FilePage>>,
}

#[derive(Deserialize)]
struct FilePage {
    width: f32,
    height: f32,
    blocks: Vec<(String, f32, f32, f32, f32)>,
    buttons: Vec<(f32, f32, f32, f32)>,
    #[serde(default)]
    lines: Vec<(f32, f32)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileCase {
    #[serde(default)]
    key: String,
    #[serde(alias = "html")]
    body_html: String,
    markdown_html: Option<String>,
    #[serde(default)]
    media: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct FileCases {
    cases: Vec<FileCase>,
}

impl FilePages {
    fn bodies(&self, key: &str) -> (Vec<(Origin, String)>, Media) {
        let pair = |key: &str| json(&format!("tests/fixtures/github/markdown/{key}.json"));
        let own = self.cases.get(key).map(|html| FileCase {
            body_html: html.clone(),
            markdown_html: None,
            ..pair("i10-emoji-image")
        });
        let case = own.unwrap_or_else(|| match key.split_once('/') {
            None => pair(key),
            Some((fixture, case)) => {
                let fixture: FileCases = json(&format!("tests/fixtures/github/{fixture}.json"));
                let found = fixture.cases.into_iter().find(|c| c.key == case);
                found.expect(key)
            }
        });
        let mut bodies = vec![(Origin::Posted, case.body_html)];
        if key.starts_with("code-blocks/") {
            bodies.extend(case.markdown_html.map(|h| (Origin::MarkdownEndpoint, h)));
        }
        (bodies, pinned(&case.media))
    }
}

#[test]
fn a_repository_file_draws_like_its_page() {
    let fonts = all_fonts();
    let fixture: FilePages = json("tests/fixtures/github/file-page.json");
    let near = |a: f32, b: f32| (a - b).abs() <= CAPTURE_EDGE;
    let mut wrong = Vec::new();
    let mut checked = 0;
    for (key, widths) in &fixture.pages {
        let (bodies, media) = fixture.bodies(key);
        for (width, page) in widths {
            for (origin, html) in &bodies {
                let at = format!("{key} {width} {origin:?}");
                let opts = Options {
                    surface: Surface::File,
                    origin: *origin,
                    media: media.clone(),
                    ..Options::new(page.width, Theme::Light)
                };
                let out = render_markdown(&fonts, html, &opts).unwrap();
                checked += 1;
                let ours: Vec<_> = out
                    .geometry
                    .blocks
                    .iter()
                    .filter(|b| b.tag != "td" && b.tag != "th")
                    .map(|b| (b.tag, b.rect.x, b.rect.y, b.rect.w, b.rect.h))
                    .collect();
                let same = ours.len() == page.blocks.len()
                    && ours.iter().zip(&page.blocks).all(|(a, b)| {
                        a.0 == b.0
                            && near(a.1, b.1)
                            && near(a.2, b.2)
                            && near(a.3, b.3)
                            && near(a.4, b.4)
                    });
                if !same || !near(out.report.height, page.height) {
                    wrong.push(format!(
                        "{at}: height {} against {}\n  {ours:?}\n  {:?}",
                        out.report.height, page.height, page.blocks
                    ));
                }
                let buttons = &out.geometry.copy_buttons;
                if buttons.len() != page.buttons.len()
                    || buttons.iter().zip(&page.buttons).any(|(a, b)| {
                        !(near(a.x, b.0) && near(a.y, b.1) && near(a.w, b.2) && near(a.h, b.3))
                    })
                {
                    wrong.push(format!(
                        "{at}: copy buttons {buttons:?} against {:?}",
                        page.buttons
                    ));
                }
                if !page.lines.is_empty() {
                    let code = out.geometry.texts.iter().filter(|t| t.tag == "pre");
                    let lines: Vec<_> = code
                        .flat_map(|t| &t.lines)
                        .map(|l| (l.x, l.width))
                        .collect();
                    let same = lines.len() == page.lines.len()
                        && lines.iter().zip(&page.lines).all(|(a, b)| {
                            (a.0 - b.0).abs() <= LINE_WIDTH && (a.1 - b.1).abs() <= LINE_WIDTH
                        });
                    if !same {
                        wrong.push(format!("{at}: code {lines:?} against {:?}", page.lines));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!(checked, 382 + 48 + 16);
}

fn has_ink(list: &DisplayList, fonts: &Fonts, background: [u8; 4], area: [f32; 4]) -> bool {
    let pm = rasterize(fonts, list, DPR, &Limits::default()).unwrap();
    let [x, y, w, h] = area.map(|v| (v * DPR) as usize);
    let mut rows = pm.rgba.chunks_exact(pm.width as usize * 4).skip(y).take(h);
    rows.any(|row| {
        let pixels = &row.as_chunks::<4>().0[x..x + w];
        pixels.iter().any(|&p| p != background)
    })
}

#[test]
fn code_in_a_file_stops_before_the_copy_icon() {
    let fonts = all_fonts();
    let code = "x".repeat(60);
    for html in [
        format!(r#"<div class="highlight"><pre>{code}</pre></div>"#),
        format!(r#"<div class="snippet-clipboard-content"><pre><code>{code}</code></pre></div>"#),
    ] {
        let opts = Options {
            surface: Surface::File,
            ..Options::new(324.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        let warned: Vec<_> = out
            .report
            .warnings
            .iter()
            .map(|w| (w.code, w.element.as_str()))
            .collect();
        assert_eq!(warned, [(WarningCode::OverflowClipped, "pre")], "{html}");
        assert_eq!(out.report.clipped_lines, 1, "{html}");
        let ink = |area| has_ink(&out.list, &fonts, [246, 248, 250, 255], area);
        assert!(ink([270.0, 0.0, 10.0, 44.0]), "{html}");
        for edge in [
            [280.0, 0.0, 12.0, 44.0],
            [292.0, 0.0, 16.0, 14.0],
            [292.0, 30.0, 16.0, 14.0],
            [308.0, 0.0, 16.0, 44.0],
        ] {
            assert!(!ink(edge), "{edge:?}: {html}");
        }
        assert!(ink([292.0, 14.0, 16.0, 1.0]), "{html}");
        assert!(ink([292.0, 29.0, 16.0, 1.0]), "{html}");
    }
}

#[test]
fn a_copy_icon_of_a_file_stops_at_the_edge_of_its_table() {
    let fonts = all_fonts();
    let code = "x".repeat(27);
    let html = format!(
        r#"<blockquote><table><tbody><tr><td><div class="highlight"><pre>{code}</pre></div></td></tr></tbody></table></blockquote>"#
    );
    let opts = Options {
        surface: Surface::File,
        ..Options::new(324.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    let button = out.geometry.copy_buttons[0];
    let edge = 324.0 - 16.0;
    assert!(
        button.x + 4.0 < edge && edge < button.x + 20.0,
        "{button:?}"
    );
    let ink =
        |x, w, background| has_ink(&out.list, &fonts, background, [x, button.y + 6.0, w, 16.0]);
    assert!(ink(edge - 8.0, 8.0, [246, 248, 250, 255]));
    assert!(!ink(edge, 16.0, [255, 255, 255, 255]));
}

#[test]
fn code_under_the_copy_button_is_reported_once_per_line() {
    let fonts = all_fonts();
    let long = "x".repeat(40);
    let cases = [
        ("left of the button", "x".repeat(20), &[][..], 0),
        ("under the button", long.clone(), &["clipboard-copy"], 1),
        (
            "only spaces under it",
            format!("x{}", " ".repeat(39)),
            &[],
            0,
        ),
        (
            "two lines under it",
            format!("{long}\n{long}"),
            &["clipboard-copy"],
            2,
        ),
        ("below the button", format!("x\n\n{long}"), &[], 0),
        (
            "also past the edge",
            "x".repeat(120),
            &["clipboard-copy", "pre"],
            1,
        ),
    ];
    for (name, code, elements, lines) in cases {
        let pre = format!("<pre><code>{code}\n</code></pre>");
        let highlighted = format!(r#"<div class="highlight"><pre>{code}</pre></div>"#);
        for (html, elements, lines) in [
            (pre.clone(), elements, lines),
            (highlighted, elements, lines),
            (
                format!("<details><summary>More</summary>{pre}</details>"),
                &[],
                0,
            ),
        ] {
            let opts = Options {
                origin: Origin::MarkdownEndpoint,
                ..Options::new(324.0, Theme::Light)
            };
            let report = render_markdown(&fonts, &html, &opts).unwrap().report;
            let flagged: Vec<_> = report
                .warnings
                .iter()
                .map(|w| (w.code, w.element.as_str()))
                .collect();
            let want: Vec<_> = elements
                .iter()
                .map(|e| (WarningCode::OverflowClipped, *e))
                .collect();
            assert_eq!(flagged, want, "{name}: {html}");
            assert_eq!(report.clipped_lines, lines, "{name}: {html}");
        }
    }
}

#[test]
fn a_copy_button_stays_inside_its_block_and_table() {
    const STRIPE: [u8; 3] = [21, 27, 35];
    const BUTTON: [u8; 3] = [33, 40, 48];
    const PAGE: [u8; 3] = [13, 17, 23];
    let fonts = all_fonts();
    let fixture: CodeBlocks = json("tests/fixtures/github/code-blocks.json");
    for (key, body, edge, left, right) in [
        ("cell-narrow", 324.0, 87.0, STRIPE, BUTTON),
        ("cell", 290.0, 290.0, BUTTON, PAGE),
    ] {
        let case = fixture.cases.iter().find(|c| c.key == key).expect(key);
        let opts = Options::new(body, Theme::Dark);
        let out = render_markdown(&fonts, &case.body_html, &opts).unwrap();
        let button = out.geometry.copy_buttons[1];
        assert!(
            button.x < edge && edge < button.x + button.w,
            "{key}: {button:?} against {edge}"
        );
        let mut list = out.list;
        list.width = body + 40.0;
        let pm = rasterize(&fonts, &list, DPR, &Limits::default()).unwrap();
        let y = ((button.y + 4.0) * DPR) as usize;
        let pixel = |x: usize| &pm.rgba[(y * pm.width as usize + x) * 4..][..3];
        let x = (edge * DPR) as usize;
        assert_eq!((pixel(x - 1), pixel(x)), (&left[..], &right[..]), "{key}");
    }
}

#[test]
fn raw_pre_without_code_has_no_clipboard_margin() {
    let fonts = Fonts::new();
    let html = r#"<pre class="notranslate">unittest</pre>"#;
    for origin in [Origin::Posted, Origin::MarkdownEndpoint] {
        let opts = Options {
            origin,
            ..Options::new(454.0, Theme::Light)
        };
        let out = render_markdown(&fonts, html, &opts).unwrap();
        assert_eq!(out.report.height, 49.25, "{origin:?}");
    }
}

#[test]
fn only_a_sole_code_element_gets_the_clipboard_margin() {
    let fonts = Fonts::new();
    let render = |html, origin| {
        let opts = Options {
            origin,
            ..Options::new(454.0, Theme::Light)
        };
        render_markdown(&fonts, html, &opts).unwrap()
    };
    let mixed = "<pre><code>\n</code><p><code>x =<br>\n</code><br>\n</p></pre>";
    let posted = render(mixed, Origin::Posted);
    let preview = render(mixed, Origin::MarkdownEndpoint);
    assert_eq!(preview.report.height, posted.report.height);
    assert_eq!(preview.report.warnings, posted.report.warnings);
    assert!(warned(&preview).contains(&"p in pre"));

    let plain = "<pre><code>x</code>\n</pre>";
    let preview = render(plain, Origin::MarkdownEndpoint);
    assert_eq!(preview.report.height, 65.25);
}

#[test]
fn blank_code_lines_add_no_text_or_width() {
    let fonts = Fonts::new();
    let opts = Options::new(454.0, Theme::Light);
    let lines = |code: &str| {
        let html = format!("<pre><code>{code}</code></pre>");
        render_markdown(&fonts, &html, &opts)
            .unwrap()
            .geometry
            .texts
    };
    assert!(lines("\n").is_empty());
    assert!(lines("\n\n").is_empty());
    assert_eq!(lines("line\n\n"), lines("line\n"));
}
