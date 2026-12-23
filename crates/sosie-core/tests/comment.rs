mod common;

use common::gates::{
    BLOCK_EDGE, BUDGET_B, CAPTURE_LIMIT, COPY_BUTTON_PAINT, LINE_WIDTH, MASKED_SHARE, SLACK,
    STRICT_TOLERANCE, SURFACE_HEIGHT, TOLERANCE,
};
use common::{all_fonts, decode_png, json, outside, root, write_report};
use serde::Deserialize;
use serde_json::json;
use sosie_core::github::comment::{badges, box_width, Role};
use sosie_core::github::{render_comment, Comment, Instant, Options, Origin, Page};
use sosie_core::{rasterize, Limits, Theme};
use std::collections::BTreeMap;
use std::path::PathBuf;

const DPR: f32 = 2.0;
const VARIANTS: [&str; 4] = ["light-390", "light-800", "dark-390", "dark-800"];
const MIN_COMMENTS: usize = 30;
const MIN_PULL_COMMENTS: usize = 8;
const COPY_BUTTONS: usize = 2 * 28;
const PAGES: [&str; 8] = [
    "https://github.com/stickerdaniel/sosie-canary/issues/3",
    "https://github.com/stickerdaniel/sosie-canary/issues/4",
    "https://github.com/stickerdaniel/sosie-canary/issues/5",
    "https://github.com/stickerdaniel/sosie-canary/pull/10",
    "https://github.com/stickerdaniel/sosie-canary/issues/16",
    "https://github.com/stickerdaniel/sosie-canary/pull/17",
    "https://github.com/stickerdaniel/sosie-canary/issues/19",
    "https://github.com/stickerdaniel/sosie-canary/pull/20",
];
const LOGIN: &str = "stickerdaniel";

#[derive(Deserialize)]
struct FixturePage {
    url: String,
}

#[derive(Deserialize)]
struct Fixture {
    key: String,
    suite: String,
    surface: Option<String>,
    page: FixturePage,
    #[serde(rename = "createdAt")]
    created_at: String,
    #[serde(rename = "bodyHtml")]
    body_html: String,
    #[serde(rename = "markdownHtml")]
    markdown_html: String,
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
    lines: Vec<Line>,
}

#[derive(Deserialize)]
struct Part {
    role: String,
    #[serde(flatten)]
    rect: Rect,
    text: String,
}

#[derive(Deserialize)]
struct TaskBox {
    checked: bool,
    #[serde(flatten)]
    rect: Rect,
}

#[derive(Deserialize)]
struct Mask {
    sel: String,
    #[serde(flatten)]
    rect: Rect,
}

#[derive(Deserialize)]
struct Capture {
    key: String,
    viewport: f32,
    kind: String,
    clock: String,
    avatar: Option<String>,
    frame: Rect,
    header: Rect,
    body: Rect,
    blocks: Vec<Block>,
    texts: Vec<Text>,
    #[serde(default)]
    tasks: Vec<TaskBox>,
    parts: Vec<Part>,
    masks: Vec<Mask>,
    label: String,
}

fn captures(variant: &str) -> Vec<Capture> {
    let dir = root().join("tests/golden/page/comment").join(variant);
    let mut names: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    names.sort();
    names
        .iter()
        .map(|p| {
            let rel = p.strip_prefix(root()).expect("capture under root");
            json(rel.to_str().expect("utf-8 path"))
        })
        .collect()
}

fn fixture(key: &str) -> Fixture {
    json(&format!("tests/fixtures/github/markdown/{key}.json"))
}

fn listed() -> Vec<String> {
    let dir = root().join("tests/fixtures/github/markdown");
    let mut keys: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| fixture(p.file_stem().and_then(|s| s.to_str()).expect("utf-8 key")))
        .filter(|f| {
            f.suite == "parity"
                && f.surface.as_deref() != Some("description")
                && PAGES.contains(&f.page.url.as_str())
        })
        .map(|f| f.key)
        .collect();
    keys.sort();
    keys
}

fn avatar(sha: &str) -> Vec<u8> {
    let dir = root().join("tests/fixtures/github/avatars");
    for ext in ["png", "jpg"] {
        if let Ok(b) = std::fs::read(dir.join(format!("{sha}.{ext}"))) {
            return b;
        }
    }
    panic!("avatar {sha} missing in {}", dir.display())
}

fn theme(variant: &str) -> Theme {
    if variant.starts_with("light") {
        Theme::Light
    } else {
        Theme::Dark
    }
}

fn page(kind: &str) -> Page {
    match kind {
        "issue" => Page::Issue,
        "pull" => Page::Pull,
        other => panic!("page kind {other}"),
    }
}

fn bundle() -> Option<PathBuf> {
    let dir = std::env::var_os("SOSIE_GOLDENS")
        .map_or_else(|| root().join("target/goldens"), PathBuf::from)
        .join("page-comment");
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

fn masked_diff(
    ours: &[u8],
    theirs: &[u8],
    w: u32,
    h: u32,
    mask: &[bool],
    tol: u8,
    slack: i32,
) -> (u64, u64) {
    let mut diff = 0;
    let mut counted = 0;
    for y in 0..h {
        for x in 0..w {
            let p = (y * w + x) as usize;
            if mask[p] {
                continue;
            }
            counted += 1;
            let i = p * 4;
            let mut ok = false;
            'n: for dy in -slack..=slack {
                for dx in -slack..=slack {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx as u32 >= w || ny as u32 >= h {
                        continue;
                    }
                    let j = ((ny as u32 * w + nx as u32) * 4) as usize;
                    if (0..4).all(|k| ours[i + k].abs_diff(theirs[j + k]) <= tol) {
                        ok = true;
                        break 'n;
                    }
                }
            }
            if !ok {
                diff += 1;
            }
        }
    }
    (diff, counted)
}

#[derive(Default)]
struct Pool {
    diff: u64,
    strict: u64,
    pixels: u64,
    worst: f64,
    worst_case: String,
}

fn near(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn edges_near(a: sosie_core::Rect, b: Rect) -> bool {
    near(a.x, b.x, BLOCK_EDGE)
        && near(a.y, b.y, BLOCK_EDGE)
        && near(a.x + a.w, b.x + b.w, BLOCK_EDGE)
        && near(a.y + a.h, b.y + b.h, BLOCK_EDGE)
}

fn role(r: Role) -> &'static str {
    match r {
        Role::Avatar => "avatar",
        Role::Author => "author",
        Role::Action => "action",
        Role::Time => "time",
        Role::Edited => "edited",
        Role::Badge => "badge",
        Role::Control => "control",
    }
}

#[test]
fn comment_pages_are_the_pages_the_capture_lists() {
    let src = String::from_utf8(common::read("tools/oracle/comments.mjs")).expect("utf-8");
    let block = &src[src.find("const PAGES = [").expect("PAGES")..];
    let block = &block[..block.find("];").expect("end of PAGES")];
    let urls: Vec<&str> = block
        .split('"')
        .filter(|s| s.starts_with("https://"))
        .collect();
    assert_eq!(urls, PAGES);
}

#[test]
fn comment_captures_are_the_listed_fixtures() {
    for variant in VARIANTS {
        let keys: Vec<String> = captures(variant).into_iter().map(|c| c.key).collect();
        assert_eq!(keys, listed(), "{variant}");
    }
}

#[test]
fn comment_suite_holds_enough_issue_and_pull_comments() {
    let caps = captures("light-800");
    assert!(caps.len() >= MIN_COMMENTS, "{} comments", caps.len());
    let pull = caps.iter().filter(|c| c.kind == "pull").count();
    assert!(pull >= MIN_PULL_COMMENTS, "{pull} pull request comments");
    for c in &caps {
        assert_eq!(fixture(&c.key).suite, "parity", "{}", c.key);
    }
}

#[test]
fn box_width_follows_the_page_layout() {
    for variant in VARIANTS {
        for cap in captures(variant) {
            assert_eq!(
                box_width(page(&cap.kind), cap.viewport),
                cap.frame.w,
                "{variant}/{}",
                cap.key
            );
        }
    }
}

#[test]
fn page_comments_within_the_gates() {
    let Some(dir) = bundle() else {
        println!("comment page gates skipped: no bundle at target/goldens");
        return;
    };
    let dump = std::env::var_os("SOSIE_DUMP").map(PathBuf::from);
    let fonts = all_fonts();
    let limits = Limits::default();
    let mut pools: BTreeMap<String, Pool> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();
    let mut captures_seen = Vec::new();
    let mut button_paint: Vec<(String, f64)> = Vec::new();
    for variant in VARIANTS {
        for cap in captures(variant) {
            let f = fixture(&cap.key);
            let now = Instant::parse(&cap.clock).unwrap();
            let kind = page(&cap.kind);
            let avatar_bytes = cap.avatar.as_deref().map(avatar);
            let labels = badges("OWNER", false, true);
            let masked: f32 = cap.masks.iter().map(|m| m.rect.w * m.rect.h).sum();
            if masked > MASKED_SHARE * cap.frame.w * cap.frame.h {
                failures.push(format!("{variant}/{}: masks cover {masked} px", cap.key));
            }
            for (origin, html, dialect) in [
                ("posted", &f.body_html, Origin::Posted),
                (
                    "markdown-endpoint",
                    &f.markdown_html,
                    Origin::MarkdownEndpoint,
                ),
            ] {
                let key = format!("{origin}/{variant}/{}", cap.key);
                let comment = Comment {
                    editor: None,
                    reactions: Default::default(),
                    page: kind,
                    login: LOGIN,
                    avatar: avatar_bytes.as_deref(),
                    created_at: Instant::parse(&f.created_at).unwrap(),
                    now,
                    badges: &labels,
                    app: None,
                    body_html: html,
                    edited: false,
                };
                let opts = Options {
                    page_y: cap.frame.y.rem_euclid(1.0),
                    origin: dialect,
                    ..Options::new(cap.viewport, theme(variant))
                };
                let out = render_comment(&fonts, &comment, &opts)
                    .unwrap_or_else(|e| panic!("{key}: {e}"));
                let unexpected: Vec<_> = out
                    .report
                    .warnings
                    .iter()
                    .filter(|w| {
                        w.code.as_str() != "overflow-clipped" || out.report.clipped_lines == 0
                    })
                    .collect();
                if !unexpected.is_empty() {
                    failures.push(format!("{key}: warnings {unexpected:?}"));
                }
                if !near(out.report.width, cap.frame.w, BLOCK_EDGE) {
                    failures.push(format!(
                        "{key}: width {} against {}",
                        out.report.width, cap.frame.w
                    ));
                }
                if !near(out.report.height, cap.frame.h, SURFACE_HEIGHT) {
                    failures.push(format!(
                        "{key}: height {} against {}",
                        out.report.height, cap.frame.h
                    ));
                }
                let g = &out.geometry;
                if !edges_near(g.header, cap.header) {
                    failures.push(format!(
                        "{key}: header {:?} against {:?}",
                        g.header, cap.header
                    ));
                }
                if !edges_near(g.body, cap.body) {
                    failures.push(format!("{key}: body {:?} against {:?}", g.body, cap.body));
                }
                if cap.label != out_label(&out.geometry.parts) {
                    failures.push(format!(
                        "{key}: time label {:?} against {:?}",
                        out_label(&out.geometry.parts),
                        cap.label
                    ));
                }
                for want in &cap.parts {
                    let got = g
                        .parts
                        .iter()
                        .filter(|p| role(p.role) == want.role)
                        .find(|p| want.role != "badge" || p.text == want.text);
                    let Some(got) = got else {
                        failures.push(format!("{key}: no {} part {:?}", want.role, want.text));
                        continue;
                    };
                    let ok = match want.role.as_str() {
                        "author" | "time" => {
                            near(got.rect.x, want.rect.x, BLOCK_EDGE)
                                && near(got.rect.w, want.rect.w, LINE_WIDTH)
                                && normalize(&got.text) == normalize(&want.text)
                        }
                        _ => edges_near(got.rect, want.rect),
                    };
                    if !ok {
                        failures.push(format!(
                            "{key}: {} {:?} {:?} against {:?} {:?}",
                            want.role, got.text, got.rect, want.text, want.rect
                        ));
                    }
                }
                let md = &g.markdown;
                if md.checkboxes.len() != cap.tasks.len() {
                    failures.push(format!(
                        "{key}: {} checkboxes against {}",
                        md.checkboxes.len(),
                        cap.tasks.len()
                    ));
                }
                for (a, b) in md.checkboxes.iter().zip(&cap.tasks) {
                    if a.checked != b.checked || !edges_near(a.rect, b.rect) {
                        failures.push(format!(
                            "{key}: checkbox {} {:?} against {} {:?}",
                            a.checked, a.rect, b.checked, b.rect
                        ));
                    }
                }
                let copies: Vec<&Rect> = cap
                    .masks
                    .iter()
                    .filter(|m| m.sel == "clipboard-copy")
                    .map(|m| &m.rect)
                    .collect();
                if md.copy_buttons.len() != copies.len() {
                    failures.push(format!(
                        "{key}: {} copy buttons against {}",
                        md.copy_buttons.len(),
                        copies.len()
                    ));
                }
                if md.blocks.len() != cap.blocks.len() {
                    failures.push(format!(
                        "{key}: {} blocks against {}",
                        md.blocks.len(),
                        cap.blocks.len()
                    ));
                } else {
                    for (a, b) in md.blocks.iter().zip(&cap.blocks) {
                        if a.tag != b.tag || !edges_near(a.rect, b.rect) {
                            failures.push(format!(
                                "{key}: block {} {:?} against {} {:?}",
                                a.tag, a.rect, b.tag, b.rect
                            ));
                        }
                    }
                }
                if md.texts.len() != cap.texts.len() {
                    failures.push(format!(
                        "{key}: {} text blocks against {}",
                        md.texts.len(),
                        cap.texts.len()
                    ));
                } else {
                    for (a, b) in md.texts.iter().zip(&cap.texts) {
                        let ours: Vec<String> =
                            a.lines.iter().map(|l| normalize(&l.text)).collect();
                        let chrome: Vec<String> =
                            b.lines.iter().map(|l| normalize(&l.text)).collect();
                        if ours != chrome {
                            failures.push(format!("{key}: lines {ours:?} against {chrome:?}"));
                            continue;
                        }
                        for (l, m) in a.lines.iter().zip(&b.lines) {
                            if !near(l.width, m.w, LINE_WIDTH) {
                                failures.push(format!(
                                    "{key}: line {:?} at {} width {} against {} {}",
                                    m.text, l.x, l.width, m.x, m.w
                                ));
                            }
                        }
                    }
                }
                let png = std::fs::read(dir.join(variant).join(format!("{}.png", cap.key)))
                    .unwrap_or_else(|e| panic!("{key}: {e}"));
                let (w, h, expected) = decode_png(&png);
                let mut list = out.list.clone();
                list.width = w as f32 / DPR;
                list.height = h as f32 / DPR;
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
                let (gate, pixels) =
                    masked_diff(&pm.rgba, &expected, w, h, &mask, TOLERANCE, SLACK);
                let (strict, _) =
                    masked_diff(&pm.rgba, &expected, w, h, &mask, STRICT_TOLERANCE, 0);
                let ratio = gate as f64 / pixels.max(1) as f64;
                captures_seen.push((key.clone(), ratio));
                for (i, r) in copies.iter().enumerate() {
                    let outside = outside([r.x, r.y, r.w, r.h], DPR, w, h);
                    let (diff, area) =
                        masked_diff(&pm.rgba, &expected, w, h, &outside, TOLERANCE, 0);
                    button_paint.push((format!("{key}#{i}"), diff as f64 / area.max(1) as f64));
                }
                let pool = pools
                    .entry(format!(
                        "{origin}/comment/{}",
                        &variant[..variant.find('-').unwrap_or(0)]
                    ))
                    .or_default();
                pool.diff += gate;
                pool.strict += strict;
                pool.pixels += pixels;
                if ratio > pool.worst {
                    pool.worst = ratio;
                    pool.worst_case = key.clone();
                }
                if let Some(d) = &dump {
                    let out_dir = d.join(origin).join(variant);
                    std::fs::create_dir_all(&out_dir).expect("dump dir");
                    std::fs::write(out_dir.join(format!("{}.png", cap.key)), pm.to_png())
                        .expect("dump");
                }
            }
        }
    }
    let report: BTreeMap<&String, serde_json::Value> = pools
        .iter()
        .map(|(k, p)| (k, json!({ "pixels": p.pixels, "gate": p.diff as f64 / p.pixels.max(1) as f64, "strict": p.strict as f64 / p.pixels.max(1) as f64, "worst": p.worst, "worstCase": p.worst_case })))
        .collect();
    let over: Vec<String> = captures_seen
        .iter()
        .filter(|(_, r)| *r > CAPTURE_LIMIT)
        .map(|(k, r)| format!("{k}: {:.4} %", 100.0 * r))
        .collect();
    let mut sorted = captures_seen.clone();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
    write_report(
        "comment.json",
        &json!({ "budget": BUDGET_B, "captureLimit": CAPTURE_LIMIT, "captures": captures_seen.len(), "pools": report, "worst": sorted.iter().take(15).map(|(k, r)| json!({"case": k, "gate": r})).collect::<Vec<_>>(), "failures": failures }),
    );
    for (k, p) in &pools {
        println!(
            "{k:36} gate {:.4} % strict {:.4} % worst {:.4} % ({})",
            100.0 * p.diff as f64 / p.pixels.max(1) as f64,
            100.0 * p.strict as f64 / p.pixels.max(1) as f64,
            100.0 * p.worst,
            p.worst_case
        );
    }
    for (k, r) in sorted.iter().take(10) {
        println!("  {k}: {:.4} %", 100.0 * r);
    }
    println!(
        "copy button paint: {} buttons, worst {:?}",
        button_paint.len(),
        button_paint.iter().max_by(|a, b| a.1.total_cmp(&b.1))
    );
    assert_eq!(button_paint.len(), COPY_BUTTONS);
    let misdrawn: Vec<&(String, f64)> = button_paint
        .iter()
        .filter(|(_, share)| *share > COPY_BUTTON_PAINT)
        .collect();
    assert!(
        misdrawn.is_empty(),
        "copy buttons above {COPY_BUTTON_PAINT}: {misdrawn:#?}"
    );
    assert!(captures_seen.len() >= 2 * MIN_COMMENTS * VARIANTS.len());
    assert!(
        failures.is_empty(),
        "{} geometry failures: {failures:#?}",
        failures.len()
    );
    assert!(
        over.is_empty(),
        "captures above {:.1} %: {over:#?}",
        100.0 * CAPTURE_LIMIT
    );
    let above: Vec<String> = pools
        .iter()
        .filter(|(_, p)| p.diff as f64 / p.pixels.max(1) as f64 > BUDGET_B)
        .map(|(k, p)| {
            format!(
                "{k}: {:.4} %",
                100.0 * p.diff as f64 / p.pixels.max(1) as f64
            )
        })
        .collect();
    assert!(above.is_empty(), "pools above budget B: {above:#?}");
}

fn out_label(parts: &[sosie_core::github::Part]) -> String {
    parts
        .iter()
        .find(|p| p.role == Role::Time)
        .map_or_else(String::new, |p| p.text.clone())
}

#[test]
fn png_is_no_larger_than_png_balanced_on_the_page_renders() {
    let fonts = all_fonts();
    let limits = Limits::default();
    let mut pixmaps = Vec::new();
    for variant in VARIANTS {
        for cap in captures(variant) {
            let f = fixture(&cap.key);
            let now = Instant::parse(&cap.clock).unwrap();
            let avatar_bytes = cap.avatar.as_deref().map(avatar);
            let labels = badges("OWNER", false, true);
            for (origin, html, dialect) in [
                ("posted", &f.body_html, Origin::Posted),
                (
                    "markdown-endpoint",
                    &f.markdown_html,
                    Origin::MarkdownEndpoint,
                ),
            ] {
                let key = format!("{origin}/{variant}/{}", cap.key);
                let comment = Comment {
                    editor: None,
                    reactions: Default::default(),
                    page: page(&cap.kind),
                    login: LOGIN,
                    avatar: avatar_bytes.as_deref(),
                    created_at: Instant::parse(&f.created_at).unwrap(),
                    now,
                    badges: &labels,
                    app: None,
                    body_html: html,
                    edited: false,
                };
                let opts = Options {
                    page_y: cap.frame.y.rem_euclid(1.0),
                    origin: dialect,
                    ..Options::new(cap.viewport, theme(variant))
                };
                let out = render_comment(&fonts, &comment, &opts).unwrap();
                pixmaps.push((key, rasterize(&fonts, &out.list, DPR, &limits).unwrap()));
            }
        }
    }
    assert_eq!(pixmaps.len(), listed().len() * VARIANTS.len() * 2);
    common::assert_png_no_larger_than_png_crate("pages", &pixmaps);
}

#[test]
fn boxes_are_as_wide_as_github_draws_them_around_the_544_and_768_px_steps() {
    use sosie_core::github::review::{render_review, render_thread, Event, Person, Review, Thread};
    let fonts = all_fonts();
    let at = |s: &str| Instant::parse(s).unwrap();
    let badges: Vec<String> = Vec::new();
    let person = || Person {
        login: "octo",
        avatar: None,
        badges: &badges,
    };
    let threads = [Thread {
        reactions: Default::default(),
        path: "src/lib.rs",
        rows: &[],
        range: None,
        label: None,
        collapsed: false,
        body_html: "<p>Body.</p>",
        suggestions: &[],
        replies: &[],
        edited: false,
    }];
    let review = Review {
        event: Event::Comment,
        reviewer_is_author: false,
        author: person(),
        created_at: at("2026-12-10T00:00:00Z"),
        now: at("2026-12-11T00:00:00Z"),
        body_html: Some("<p>Body.</p>"),
        threads: &threads,
        reactions: Default::default(),
        edited: false,
    };
    let measured: serde_json::Value = json("tests/fixtures/github/box-widths.json");
    let mut off = Vec::new();
    for row in measured["rows"].as_array().unwrap() {
        let width = row["width"].as_f64().unwrap() as f32;
        let surface = row["surface"].as_str().unwrap();
        let opts = Options::new(width, Theme::Light);
        let whole = render_review(&fonts, &review, &opts).unwrap().geometry;
        let drawn = match surface {
            "review" => vec![whole.body.unwrap().rect.w],
            "review-thread" => {
                let alone = render_thread(
                    &fonts,
                    &person(),
                    review.created_at,
                    review.now,
                    &threads[0],
                    &opts,
                )
                .unwrap();
                vec![whole.threads[0].rect.w, alone.geometry.threads[0].rect.w]
            }
            kind => {
                let comment = Comment {
                    page: page(kind),
                    login: "octo",
                    avatar: None,
                    created_at: review.created_at,
                    now: review.now,
                    badges: &badges,
                    app: None,
                    body_html: "<p>Body.</p>",
                    reactions: Default::default(),
                    edited: false,
                    editor: None,
                };
                vec![
                    render_comment(&fonts, &comment, &opts)
                        .unwrap()
                        .geometry
                        .header
                        .w
                        + 2.0,
                ]
            }
        };
        let want = row["w"].as_f64().unwrap() as f32;
        off.extend(
            drawn
                .into_iter()
                .filter(|w| (w - want).abs() > 0.5)
                .map(|w| format!("{surface} at {width} px: sosie {w}, GitHub {want}")),
        );
    }
    assert!(off.is_empty(), "{off:#?}");
}
