mod common;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use common::gates::{
    BLOCK_EDGE, BUDGET_B, CAPTURE_LIMIT, MASKED_SHARE, SLACK, STRICT_TOLERANCE, SURFACE_HEIGHT,
    TOLERANCE,
};
use common::{all_fonts, decode_png, json, root, write_report};
use serde::Deserialize;
use serde_json::{json, Value};
use sosie_core::github::code::{runs, CodeRow, RowKind, Suggestion};
use sosie_core::github::review::{
    render_review, render_thread, DiffRow, Event, Person, Review, Side, Thread,
};
use sosie_core::github::{Instant, Options, Origin};
use sosie_core::{rasterize, Limits, Rect, Theme};
use std::collections::BTreeMap;
use std::path::PathBuf;

const DPR: f32 = 2.0;
const DEPTH: usize = 128;
const VARIANTS: [&str; 4] = ["light-390", "light-800", "dark-390", "dark-800"];
const LAUNCH: [&str; 3] = ["r1-one-line", "r1-multi-line", "r1-across-deleted"];
const MIN_THREADS: usize = 40;
const MIN_REVIEWS: usize = 3;
const MIN_WRAPPED: usize = 10;

#[derive(Deserialize, Clone, Copy, Debug)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Deserialize, Debug)]
struct RunIn {
    text: String,
    classes: Vec<String>,
}

#[derive(Deserialize)]
struct RowIn {
    #[serde(flatten)]
    rect: Area,
    runs: Vec<RunIn>,
    #[serde(default)]
    lines: u32,
}

#[derive(Deserialize)]
struct SuggestionIn {
    rows: Vec<RowIn>,
}

#[derive(Deserialize)]
struct CommentIn {
    h3: Area,
    body: Area,
    suggestions: Vec<SuggestionIn>,
}

#[derive(Deserialize)]
struct ThreadIn {
    #[serde(flatten)]
    rect: Area,
    header: Area,
    label: Option<Area>,
    rows: Vec<RowIn>,
    comments: Vec<CommentIn>,
}

#[derive(Deserialize)]
struct SummaryIn {
    body: Option<Area>,
}

#[derive(Deserialize)]
struct MaskIn {
    #[serde(flatten)]
    rect: Area,
}

#[derive(Deserialize)]
struct Capture {
    key: String,
    kind: String,
    viewport: f32,
    frame: Area,
    threads: Vec<ThreadIn>,
    summary: Option<SummaryIn>,
    masks: Vec<MaskIn>,
}

#[derive(Deserialize)]
struct AuthorIn {
    login: String,
    avatar: Option<String>,
    badges: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiffRowIn {
    kind: String,
    left: Option<u32>,
    right: Option<u32>,
    html: String,
}

#[derive(Deserialize)]
struct SuggestionRowIn {
    kind: String,
    number: Option<u32>,
    html: String,
}

#[derive(Deserialize)]
struct RangeIn {
    start: String,
    end: String,
}

#[derive(Deserialize)]
struct HtmlIn {
    html: String,
}

#[derive(Deserialize)]
struct ResolvedThread {
    path: String,
    #[serde(default)]
    rows: Vec<DiffRowIn>,
    range: Option<RangeIn>,
    body: HtmlIn,
    #[serde(default)]
    suggestions: Vec<Vec<SuggestionRowIn>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resolved {
    author: AuthorIn,
    created_at: String,
    now: String,
    thread: Option<ResolvedThread>,
    #[serde(default)]
    threads: Vec<ResolvedThread>,
    reviewer_is_author: Option<bool>,
}

struct Owned {
    path: String,
    rows: Vec<DiffRow>,
    range: Option<(Side, Side)>,
    endpoint_body: String,
    posted_body: String,
    suggestions: Vec<Suggestion>,
}

fn kind(k: &str) -> RowKind {
    match k {
        "addition" => RowKind::Addition,
        "deletion" => RowKind::Deletion,
        "hunk" => RowKind::Hunk,
        _ => RowKind::Context,
    }
}

fn side(s: &str) -> Side {
    if s == "LEFT" {
        Side::Left
    } else {
        Side::Right
    }
}

fn owned(t: ResolvedThread, posted_body: String) -> Owned {
    Owned {
        path: t.path,
        rows: t
            .rows
            .into_iter()
            .map(|r| DiffRow {
                kind: kind(&r.kind),
                left: r.left,
                right: r.right,
                html: r.html,
            })
            .collect(),
        range: t.range.map(|g| (side(&g.start), side(&g.end))),
        endpoint_body: t.body.html,
        posted_body,
        suggestions: t
            .suggestions
            .into_iter()
            .map(|s| Suggestion {
                rows: s
                    .into_iter()
                    .map(|r| CodeRow {
                        kind: kind(&r.kind),
                        number: r.number,
                        other: None,
                        html: r.html,
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn thread<'a>(o: &'a Owned, origin: Origin) -> Thread<'a> {
    let endpoint = origin == Origin::MarkdownEndpoint;
    Thread {
        path: &o.path,
        rows: &o.rows,
        range: o.range,
        body_html: if endpoint {
            &o.endpoint_body
        } else {
            &o.posted_body
        },
        suggestions: if endpoint { &o.suggestions } else { &[] },
    }
}

fn captures(variant: &str) -> Vec<Capture> {
    let dir = root().join("tests/golden/page/review").join(variant);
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

fn fixture(key: &str) -> Value {
    json(&format!("tests/fixtures/github/review/{key}.json"))
}

fn posted_body(key: &str) -> String {
    fixture(key)["comment"]["body_html"]
        .as_str()
        .unwrap_or_else(|| panic!("{key}: no body_html"))
        .to_string()
}

fn suite(key: &str) -> String {
    fixture(key)["suite"]
        .as_str()
        .unwrap_or("parity")
        .to_string()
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
        .join("page-review");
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

fn near(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn edges_near(a: Rect, b: Area) -> bool {
    near(a.x, b.x, BLOCK_EDGE)
        && near(a.y, b.y, BLOCK_EDGE)
        && near(a.x + a.w, b.x + b.w, BLOCK_EDGE)
        && near(a.y + a.h, b.y + b.h, BLOCK_EDGE)
}

fn rows_near(a: Rect, b: Area) -> bool {
    near(a.y, b.y, BLOCK_EDGE) && near(a.h, b.h, BLOCK_EDGE)
}

fn chars_of(runs_in: &[(String, Vec<String>, bool)]) -> Vec<(char, String, bool)> {
    runs_in
        .iter()
        .flat_map(|(text, classes, mark)| {
            let mut c = classes.clone();
            c.sort();
            c.dedup();
            let c = c.join(" ");
            text.chars().map(move |ch| (ch, c.clone(), *mark))
        })
        .collect()
}

fn page_chars(r: &RowIn) -> Vec<(char, String, bool)> {
    chars_of(
        &r.runs
            .iter()
            .map(|run| {
                (
                    run.text.clone(),
                    run.classes
                        .iter()
                        .filter(|c| c.starts_with("pl-"))
                        .cloned()
                        .collect(),
                    run.classes.iter().any(|c| c == "x"),
                )
            })
            .collect::<Vec<_>>(),
    )
}

fn our_chars(html: &str) -> Vec<(char, String, bool)> {
    chars_of(
        &runs(html, DEPTH)
            .unwrap_or_default()
            .into_iter()
            .map(|r| (r.text, r.syntax, r.mark))
            .collect::<Vec<_>>(),
    )
}

#[derive(Default)]
struct Classes {
    rows: usize,
    syntax: usize,
    marks: usize,
    first: Vec<String>,
}

impl Classes {
    fn compare(&mut self, key: &str, page: &RowIn, ours: &str) {
        self.rows += 1;
        let a = page_chars(page);
        let b = our_chars(ours);
        let syntax = a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.0 == y.0 && x.1 == y.1);
        let marks = a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.0 == y.0 && x.2 == y.2);
        if syntax {
            self.syntax += 1;
        } else if self.first.len() < 40 {
            let text: String = a.iter().map(|c| c.0).collect();
            self.first
                .push(format!("{key}: syntax differs in {text:?}"));
        }
        if marks {
            self.marks += 1;
        }
    }
}

#[derive(Default)]
struct Pool {
    diff: u64,
    strict: u64,
    pixels: u64,
    worst: f64,
    worst_case: String,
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

struct Case {
    key: String,
    kind: String,
    suite: String,
    resolved: Resolved,
    threads: Vec<Owned>,
    review_body: Option<String>,
    avatar: Option<Vec<u8>>,
}

fn case(cap: &Capture) -> Case {
    let resolved: Resolved = json(&format!(
        "tests/fixtures/github/review/resolved/{}.json",
        cap.key
    ));
    let pull = fixture("pull");
    let (threads, review_body, suite) = if cap.kind == "review" {
        let id: u64 = cap.key.trim_start_matches("review-").parse().unwrap();
        let review = pull["reviews"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"].as_u64() == Some(id))
            .unwrap();
        let mut keys: Vec<(u64, String)> =
            std::fs::read_dir(root().join("tests/fixtures/github/review"))
                .unwrap()
                .filter_map(|e| {
                    let name = e.ok()?.file_name().into_string().ok()?;
                    let key = name.strip_suffix(".json")?.to_string();
                    if key == "pull" {
                        return None;
                    }
                    let f = fixture(&key);
                    (f["review"]["id"].as_u64() == Some(id))
                        .then(|| (f["comment"]["id"].as_u64().unwrap(), key))
                })
                .collect();
        keys.sort();
        let body = review["body_html"].as_str().filter(|b| !b.is_empty());
        let mut resolved_threads = resolved_threads(&cap.key);
        assert_eq!(resolved_threads.len(), keys.len(), "{}", cap.key);
        let threads = keys
            .iter()
            .map(|(_, k)| owned(resolved_threads.remove(0), posted_body(k)))
            .collect();
        (threads, body.map(str::to_string), "parity".to_string())
    } else {
        let t = resolved_thread(&cap.key);
        (vec![owned(t, posted_body(&cap.key))], None, suite(&cap.key))
    };
    let avatar = resolved
        .author
        .avatar
        .as_deref()
        .map(|a| STANDARD.decode(a).unwrap());
    Case {
        key: cap.key.clone(),
        kind: cap.kind.clone(),
        suite,
        resolved,
        threads,
        review_body,
        avatar,
    }
}

fn resolved_threads(key: &str) -> Vec<ResolvedThread> {
    json::<Resolved>(&format!("tests/fixtures/github/review/resolved/{key}.json")).threads
}

fn resolved_thread(key: &str) -> ResolvedThread {
    json::<Resolved>(&format!("tests/fixtures/github/review/resolved/{key}.json"))
        .thread
        .unwrap_or_else(|| panic!("{key}: no thread"))
}

#[test]
fn review_suite_holds_the_launch_classes_and_enough_captures() {
    let caps = captures("light-800");
    let threads = caps
        .iter()
        .filter(|c| c.kind == "thread" && suite(&c.key) == "parity")
        .count();
    let wrapped = captures("light-390")
        .iter()
        .filter(|c| c.kind == "thread" && suite(&c.key) == "parity")
        .filter(|c| {
            c.threads
                .iter()
                .flat_map(|t| &t.comments)
                .flat_map(|g| &g.suggestions)
                .flat_map(|s| &s.rows)
                .any(|r| r.lines > 1)
        })
        .count();
    assert!(
        wrapped >= MIN_WRAPPED,
        "{wrapped} parity threads with a wrapped suggestion row"
    );
    let reviews = caps.iter().filter(|c| c.kind == "review").count();
    assert!(threads >= MIN_THREADS, "{threads} threads");
    assert!(reviews >= MIN_REVIEWS, "{reviews} whole reviews");
    for variant in VARIANTS {
        let keys: Vec<String> = captures(variant).into_iter().map(|c| c.key).collect();
        for key in LAUNCH {
            assert!(keys.iter().any(|k| k == key), "{variant}: {key} missing");
            assert_eq!(suite(key), "parity", "{key}");
        }
    }
}

#[test]
fn review_pages_within_the_gates() {
    let Some(dir) = bundle() else {
        println!("review page gates skipped: no bundle at target/goldens");
        return;
    };
    let dump = std::env::var_os("SOSIE_DUMP").map(PathBuf::from);
    let fonts = all_fonts();
    let limits = Limits::default();
    let mut pools: BTreeMap<String, Pool> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();
    let mut fallback: Vec<String> = Vec::new();
    let mut seen: Vec<(String, f64)> = Vec::new();
    let mut classes = Classes::default();
    for variant in VARIANTS {
        for cap in captures(variant) {
            let c = case(&cap);
            let masked: f32 = cap.masks.iter().map(|m| m.rect.w * m.rect.h).sum();
            if masked > MASKED_SHARE * cap.frame.w * cap.frame.h {
                failures.push(format!("{variant}/{}: masks cover {masked} px", c.key));
            }
            let created_at = Instant::parse(&c.resolved.created_at).unwrap();
            let now = Instant::parse(&c.resolved.now).unwrap();
            let person = Person {
                login: &c.resolved.author.login,
                avatar: c.avatar.as_deref(),
                badges: &c.resolved.author.badges,
            };
            let compared = if c.kind == "thread" && c.suite == "parity" {
                c.threads.len()
            } else {
                0
            };
            for (t, page) in c.threads.iter().zip(&cap.threads).take(compared) {
                for (ours, row) in t.rows.iter().zip(&page.rows) {
                    classes.compare(&format!("{variant}/{}", c.key), row, &ours.html);
                }
                let page_rows = page
                    .comments
                    .iter()
                    .flat_map(|g| &g.suggestions)
                    .flat_map(|s| &s.rows);
                let our_rows = t.suggestions.iter().flat_map(|s| &s.rows);
                for (ours, row) in our_rows.zip(page_rows) {
                    classes.compare(&format!("{variant}/{} suggestion", c.key), row, &ours.html);
                }
            }
            for (origin, dialect) in [
                ("posted", Origin::Posted),
                ("markdown-endpoint", Origin::MarkdownEndpoint),
            ] {
                let key = format!("{origin}/{variant}/{}", c.key);
                let threads: Vec<Thread<'_>> =
                    c.threads.iter().map(|t| thread(t, dialect)).collect();
                let opts = Options {
                    page_y: cap.frame.y.rem_euclid(1.0),
                    origin: dialect,
                    ..Options::new(cap.viewport, theme(variant))
                };
                let out = if c.kind == "review" {
                    let review = Review {
                        event: Event::Comment,
                        reviewer_is_author: c.resolved.reviewer_is_author.unwrap_or(true),
                        author: person,
                        created_at,
                        now,
                        body_html: c.review_body.as_deref(),
                        threads: &threads,
                    };
                    render_review(&fonts, &review, &opts)
                } else {
                    render_thread(&fonts, &person, created_at, now, &threads[0], &opts)
                }
                .unwrap_or_else(|e| panic!("{key}: {e}"));
                let mut geometry = Vec::new();
                if !near(out.report.width, cap.frame.w, BLOCK_EDGE) {
                    geometry.push(format!(
                        "width {} against {}",
                        out.report.width, cap.frame.w
                    ));
                }
                if !near(out.report.height, cap.frame.h, SURFACE_HEIGHT) {
                    geometry.push(format!(
                        "height {} against {}",
                        out.report.height, cap.frame.h
                    ));
                }
                let g = &out.geometry;
                if let (Some(ours), Some(page)) =
                    (g.summary, cap.summary.as_ref().and_then(|s| s.body))
                {
                    if !edges_near(ours, page) {
                        geometry.push(format!("summary {ours:?} against {page:?}"));
                    }
                }
                if g.threads.len() != cap.threads.len() {
                    geometry.push(format!(
                        "{} threads against {}",
                        g.threads.len(),
                        cap.threads.len()
                    ));
                }
                for (i, (ours, page)) in g.threads.iter().zip(&cap.threads).enumerate() {
                    let checks = [
                        ("thread", ours.rect, Some(page.rect)),
                        ("header", ours.header, Some(page.header)),
                        (
                            "comment header",
                            ours.comment_header,
                            page.comments.first().map(|c| c.h3),
                        ),
                        ("body", ours.body, page.comments.first().map(|c| c.body)),
                    ];
                    for (name, a, b) in checks {
                        let Some(b) = b else { continue };
                        if !edges_near(a, b) {
                            geometry.push(format!("thread {i} {name} {a:?} against {b:?}"));
                        }
                    }
                    match (ours.label, page.label) {
                        (Some(a), Some(b)) if !edges_near(a, b) => {
                            geometry.push(format!("thread {i} label {a:?} against {b:?}"));
                        }
                        (Some(_), None) | (None, Some(_)) => {
                            geometry.push(format!("thread {i} label presence differs"));
                        }
                        _ => {}
                    }
                    if ours.rows.len() != page.rows.len() {
                        geometry.push(format!(
                            "thread {i}: {} rows against {}",
                            ours.rows.len(),
                            page.rows.len()
                        ));
                    } else {
                        for (a, b) in ours.rows.iter().zip(&page.rows) {
                            if !rows_near(*a, b.rect) {
                                geometry.push(format!("thread {i} row {a:?} against {:?}", b.rect));
                            }
                        }
                    }
                }
                let png = std::fs::read(dir.join(variant).join(format!("{}.png", c.key)))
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
                if let Some(d) = &dump {
                    let out_dir = d.join(origin).join(variant);
                    std::fs::create_dir_all(&out_dir).expect("dump dir");
                    std::fs::write(out_dir.join(format!("{}.png", c.key)), pm.to_png())
                        .expect("dump");
                }
                if c.suite != "parity" {
                    fallback.push(format!("{key}: {:.4} %", 100.0 * ratio));
                    continue;
                }
                failures.extend(geometry.into_iter().map(|g| format!("{key}: {g}")));
                seen.push((key.clone(), ratio));
                let pool = pools
                    .entry(format!(
                        "{origin}/{}/{}",
                        c.kind,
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
            }
        }
    }
    let report: BTreeMap<&String, Value> = pools
        .iter()
        .map(|(k, p)| (k, json!({ "pixels": p.pixels, "gate": p.diff as f64 / p.pixels.max(1) as f64, "strict": p.strict as f64 / p.pixels.max(1) as f64, "worst": p.worst, "worstCase": p.worst_case })))
        .collect();
    let mut sorted = seen.clone();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
    write_report(
        "review.json",
        &json!({ "budget": BUDGET_B, "captureLimit": CAPTURE_LIMIT, "captures": seen.len(), "pools": report, "classes": { "rows": classes.rows, "syntax": classes.syntax, "marks": classes.marks, "first": classes.first }, "worst": sorted.iter().take(20).map(|(k, r)| json!({"case": k, "gate": r})).collect::<Vec<_>>(), "fallback": fallback, "failures": failures }),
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
    println!(
        "classes: {} rows, {} with equal pl-* classes, {} with equal word marks",
        classes.rows, classes.syntax, classes.marks
    );
    for line in &classes.first {
        println!("  {line}");
    }
    for (k, r) in sorted.iter().take(20) {
        println!("  {k}: {:.4} %", 100.0 * r);
    }
    for f in failures.iter().take(60) {
        println!("  failure {f}");
    }
    let over: Vec<String> = seen
        .iter()
        .filter(|(_, r)| *r > CAPTURE_LIMIT)
        .map(|(k, r)| format!("{k}: {:.4} %", 100.0 * r))
        .collect();
    assert!(seen.len() >= 2 * MIN_THREADS * VARIANTS.len());
    assert_eq!(
        classes.syntax, classes.rows,
        "rows whose pl-* classes differ from the page"
    );
    assert!(failures.is_empty(), "{} geometry failures", failures.len());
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
