mod common;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use common::gates::{
    BLOCK_EDGE, BUDGET_B, CAPTURE_LIMIT, LINE_WIDTH, MASKED_SHARE, SLACK, STRICT_TOLERANCE,
    SURFACE_HEIGHT, TOLERANCE,
};
use common::{all_fonts, decode_png, json, root, write_report};
use serde::Deserialize;
use serde_json::{json, Value};
use sosie_core::github::code::{runs, CodeRow, RowKind, Suggestion};
use sosie_core::github::review::{
    render_review, render_thread, DiffRow, Event, Person, Review, Side, Thread,
};
use sosie_core::github::{Geometry, Instant, LineBox, Options, Origin};
use sosie_core::{rasterize, DisplayList, Item, Limits, Radii, Rect, Rgba, Theme};
use std::collections::BTreeMap;
use std::path::PathBuf;

const DPR: f32 = 2.0;
const DEPTH: usize = 128;
const VARIANTS: [&str; 4] = ["light-390", "light-800", "dark-390", "dark-800"];
const LAUNCH: [&str; 3] = ["r1-one-line", "r1-multi-line", "r1-across-deleted"];
const MIN_THREADS: usize = 40;
const MIN_REVIEWS: usize = 3;
const MIN_WRAPPED: usize = 10;
const MIN_CORNERS: usize = 5_000;
const MARK_HEIGHT: f32 = 17.0;
const COLOR_TOLERANCE: u8 = 2;
const MIN_BOXES: usize = 1_000;
const BOX_RADIUS: f32 = 6.0;
const BOX_TOLERANCE: u8 = 16;
const STRONG: u8 = 32;
const STRAY: usize = 16;
const BADGE_STRAY: usize = 60;
const BUTTON: &str = "View reviewed changes";
const BADGES: [f32; 3] = [160.0, 44.0, 37.0];
const MARKER: [f32; 2] = [100.0, 20.0];
const ARROW: f32 = 14.0;
const ICON: f32 = 16.0;
const PAST_RADIUS: [i32; 4] = [8, 11, 14, 20];
const CORPORA: [&str; 2] = ["review", "review-tasks"];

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
    #[serde(default, rename = "textLines")]
    text_lines: Vec<LineIn>,
}

#[derive(Deserialize)]
struct SuggestionIn {
    rows: Vec<RowIn>,
}

#[derive(Deserialize)]
struct BlockIn {
    tag: String,
    #[serde(flatten)]
    rect: Area,
}

#[derive(Deserialize)]
struct LineIn {
    text: String,
    w: f32,
}

#[derive(Deserialize)]
struct TextIn {
    tag: String,
    lines: Vec<LineIn>,
}

#[derive(Deserialize)]
struct TaskIn {
    checked: bool,
    #[serde(flatten)]
    rect: Area,
}

#[derive(Deserialize)]
struct MarkdownIn {
    blocks: Vec<BlockIn>,
    texts: Vec<TextIn>,
    #[serde(default)]
    tasks: Vec<TaskIn>,
}

#[derive(Deserialize)]
struct CommentIn {
    h3: Area,
    body: Area,
    suggestions: Vec<SuggestionIn>,
    markdown: MarkdownIn,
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
    #[serde(rename = "box")]
    frame: Option<Area>,
    markdown: Option<MarkdownIn>,
    badge: Area,
}

#[derive(Deserialize)]
struct MaskIn {
    #[serde(flatten)]
    rect: Area,
}

#[derive(Deserialize)]
struct Capture {
    #[serde(skip)]
    corpus: &'static str,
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
struct NoteIn {
    code: String,
}

#[derive(Deserialize)]
struct CostIn {
    warnings: Vec<NoteIn>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resolved {
    resolve: Option<CostIn>,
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
        reactions: Default::default(),
        path: &o.path,
        rows: &o.rows,
        range: o.range,
        label: None,
        collapsed: false,
        body_html: if endpoint {
            &o.endpoint_body
        } else {
            &o.posted_body
        },
        suggestions: if endpoint { &o.suggestions } else { &[] },
        replies: &[],
        edited: false,
    }
}

fn captures(variant: &str) -> Vec<Capture> {
    CORPORA
        .into_iter()
        .flat_map(|corpus| captures_of(corpus, variant))
        .collect()
}

fn captures_of(corpus: &'static str, variant: &str) -> Vec<Capture> {
    let dir = root().join("tests/golden/page").join(corpus).join(variant);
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
            Capture {
                corpus,
                ..json(rel.to_str().expect("utf-8 path"))
            }
        })
        .collect()
}

fn fixture(corpus: &str, key: &str) -> Value {
    json(&format!("tests/fixtures/github/{corpus}/{key}.json"))
}

fn posted_body(corpus: &str, key: &str) -> String {
    fixture(corpus, key)["comment"]["body_html"]
        .as_str()
        .unwrap_or_else(|| panic!("{key}: no body_html"))
        .to_string()
}

fn suite(corpus: &str, key: &str) -> String {
    fixture(corpus, key)["suite"]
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
    if CORPORA
        .iter()
        .all(|c| dir.with_file_name(format!("page-{c}")).is_dir())
    {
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

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn markdown_gates(name: &str, ours: &Geometry, page: &MarkdownIn, out: &mut Vec<String>) {
    if ours.checkboxes.len() != page.tasks.len() {
        out.push(format!(
            "{name}: {} checkboxes against {}",
            ours.checkboxes.len(),
            page.tasks.len()
        ));
    }
    for (a, b) in ours.checkboxes.iter().zip(&page.tasks) {
        if a.checked != b.checked || !edges_near(a.rect, b.rect) {
            out.push(format!(
                "{name}: checkbox {} {:?} against {} {:?}",
                a.checked, a.rect, b.checked, b.rect
            ));
        }
    }
    if ours.blocks.len() != page.blocks.len() {
        out.push(format!(
            "{name}: {} blocks against {}",
            ours.blocks.len(),
            page.blocks.len()
        ));
    } else {
        for (a, b) in ours.blocks.iter().zip(&page.blocks) {
            if a.tag != b.tag || !edges_near(a.rect, b.rect) {
                out.push(format!(
                    "{name}: block {} {:?} against {} {:?}",
                    a.tag, a.rect, b.tag, b.rect
                ));
            }
        }
    }
    let texts: Vec<_> = ours.texts.iter().filter(|t| !t.lines.is_empty()).collect();
    if texts.len() != page.texts.len() {
        out.push(format!(
            "{name}: {} text blocks against {}",
            texts.len(),
            page.texts.len()
        ));
        return;
    }
    for (a, b) in texts.iter().zip(&page.texts) {
        let ours: Vec<String> = a.lines.iter().map(|l| normalize(&l.text)).collect();
        let chrome: Vec<String> = b.lines.iter().map(|l| normalize(&l.text)).collect();
        if a.tag != b.tag || ours != chrome {
            out.push(format!(
                "{name}: {} lines {ours:?} against {} {chrome:?}",
                a.tag, b.tag
            ));
            continue;
        }
        for (l, m) in a.lines.iter().zip(&b.lines) {
            if !near(l.width, m.w, LINE_WIDTH) {
                out.push(format!(
                    "{name}: line {:?} width {} against {}",
                    m.text, l.width, m.w
                ));
            }
        }
    }
}

fn row_line_gates(thread: usize, ours: &[LineBox], page: &[LineIn], out: &mut Vec<String>) {
    let a: Vec<String> = ours.iter().map(|l| normalize(&l.text)).collect();
    let b: Vec<String> = page.iter().map(|l| normalize(&l.text)).collect();
    if a != b {
        out.push(format!(
            "thread {thread}: diff row lines {a:?} against {b:?}"
        ));
        return;
    }
    for (l, m) in ours.iter().zip(page) {
        if !near(l.width, m.w, LINE_WIDTH) {
            out.push(format!(
                "thread {thread}: diff line {:?} width {} against {}",
                m.text, l.width, m.w
            ));
        }
    }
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
        } else if self.first.len() < 40 {
            let text: String = a.iter().map(|c| c.0).collect();
            self.first.push(format!("{key}: marks differ in {text:?}"));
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

struct Measured<'a> {
    corpus: &'a str,
    origin: &'a str,
    kind: &'a str,
    variant: &'a str,
    key: &'a str,
    gate: u64,
    strict: u64,
    pixels: u64,
}

fn pool_in(pools: &mut BTreeMap<String, Pool>, m: Measured) {
    let theme = &m.variant[..m.variant.find('-').unwrap_or(0)];
    let pool = pools
        .entry(format!("{}/{}/{}/{theme}", m.corpus, m.origin, m.kind))
        .or_default();
    let ratio = m.gate as f64 / m.pixels.max(1) as f64;
    pool.diff += m.gate;
    pool.strict += m.strict;
    pool.pixels += m.pixels;
    if ratio > pool.worst {
        pool.worst = ratio;
        pool.worst_case = m.key.to_string();
    }
}

fn above_budget(pools: &BTreeMap<String, Pool>) -> Vec<String> {
    pools
        .iter()
        .filter(|(_, p)| p.diff as f64 / p.pixels.max(1) as f64 > BUDGET_B)
        .map(|(k, p)| {
            format!(
                "{k}: {:.4} %",
                100.0 * p.diff as f64 / p.pixels.max(1) as f64
            )
        })
        .collect()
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

fn mark_boxes(list: &DisplayList, dark: bool) -> Vec<[i32; 4]> {
    let words = match dark {
        true => [
            Rgba {
                r: 46,
                g: 160,
                b: 67,
                a: 102,
            },
            Rgba {
                r: 248,
                g: 81,
                b: 73,
                a: 102,
            },
        ],
        false => [
            Rgba {
                r: 172,
                g: 238,
                b: 187,
                a: 255,
            },
            Rgba {
                r: 255,
                g: 206,
                b: 203,
                a: 255,
            },
        ],
    };
    let mut clip: Option<Rect> = None;
    let mut boxes = Vec::new();
    for item in &list.items {
        let [x0, y0, x1, y1] = match item {
            Item::ClipText { rect } => {
                clip = *rect;
                continue;
            }
            Item::Fill { shape, color } if words.contains(color) && shape.rect.h < MARK_HEIGHT => {
                let r = shape.rect;
                [r.x, r.y, r.x + r.w, r.y + r.h].map(|v| (v * DPR).round())
            }
            _ => continue,
        };
        let right = clip.map_or(x1, |c| x1.min(((c.x + c.w) * DPR).round()));
        if x0 < right {
            boxes.push([x0, y0, right, y1].map(|v| v as i32));
        }
    }
    boxes
}

fn pixel(rgba: &[u8], w: u32, x: i32, y: i32) -> [u8; 3] {
    let at = ((y * w as i32 + x) * 4) as usize;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

fn is_square(
    rgba: &[u8],
    w: u32,
    mark: [u8; 3],
    corner: (i32, i32),
    inward: (i32, i32),
) -> Option<bool> {
    let on = |x: i32, y: i32| {
        let p = pixel(rgba, w, x, y);
        p.iter()
            .zip(mark)
            .all(|(a, b)| a.abs_diff(b) <= COLOR_TOLERANCE)
    };
    let (sx, sy) = inward;
    let edge = |x: i32, y: i32, along: (i32, i32), out: (i32, i32)| {
        PAST_RADIUS.iter().any(|d| {
            let (x, y) = (x + d * along.0, y + d * along.1);
            on(x, y) && !on(x + out.0, y + out.1)
        })
    };
    let (x, y) = corner;
    (edge(x, y, (sx, 0), (0, -sy)) && edge(x, y, (0, sy), (-sx, 0))).then(|| on(x, y))
}

#[derive(Default)]
struct Corners {
    same: usize,
    wrong: Vec<String>,
    unmatched: Vec<String>,
}

fn compare_corners(ours: &[u8], theirs: &[u8], w: u32, marks: &[[i32; 4]]) -> Corners {
    let mut out = Corners::default();
    for &[x0, y0, x1, y1] in marks {
        for (corner, inward) in [
            ((x0, y0), (1, 1)),
            ((x1 - 1, y0), (-1, 1)),
            ((x0, y1 - 1), (1, -1)),
            ((x1 - 1, y1 - 1), (-1, -1)),
        ] {
            let mark = pixel(ours, w, corner.0 + PAST_RADIUS[0] * inward.0, corner.1);
            let [a, b] = [ours, theirs].map(|p| is_square(p, w, mark, corner, inward));
            match (a, b) {
                (Some(a), Some(b)) if a == b => out.same += 1,
                (Some(a), Some(_)) => out.wrong.push(format!(
                    "mark corner at {corner:?} is {}, GitHub draws the other shape",
                    if a { "square" } else { "round" }
                )),
                _ => out.unmatched.push(format!("{corner:?} {a:?} {b:?}")),
            }
        }
    }
    out
}

fn rounded_boxes(list: &DisplayList) -> Vec<[i32; 4]> {
    list.items
        .iter()
        .filter_map(|item| match item {
            Item::Border { shape, .. } if shape.radii == Radii::all(BOX_RADIUS) => {
                let r = shape.rect;
                Some([r.x, r.y, r.x + r.w, r.y + r.h].map(|v| (v * DPR).round() as i32))
            }
            _ => None,
        })
        .collect()
}

fn wrong_bottom_corners(ours: &[u8], theirs: &[u8], w: u32, boxes: &[[i32; 4]]) -> Vec<String> {
    let side = (BOX_RADIUS * DPR) as i32;
    let mut wrong = Vec::new();
    for &[x0, _, x1, y1] in boxes {
        for left in [x0, x1 - side] {
            let off = (y1 - side..y1)
                .flat_map(|y| (left..left + side).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let [a, b] = [ours, theirs].map(|p| pixel(p, w, x, y));
                    [0, 1, 2].map(|c| a[c].abs_diff(b[c]))
                })
                .max()
                .unwrap_or(0);
            if off > BOX_TOLERANCE {
                wrong.push(format!(
                    "box corner at ({left}, {y1}) is {off} levels off GitHub's"
                ));
            }
        }
    }
    wrong
}

fn ink(rgba: &[u8], w: u32, part: Rect) -> [u8; 3] {
    let device = |v: f32| (v * DPR).round() as i32;
    let page = pixel(rgba, w, device(part.x), device(part.y));
    let contrast = |p: &[u8; 3]| p.iter().zip(page).map(|(a, b)| a.abs_diff(b) as u32).sum();
    (device(part.y)..device(part.y + part.h))
        .flat_map(|y| (device(part.x)..device(part.x + part.w)).map(move |x| (x, y)))
        .map(|(x, y)| pixel(rgba, w, x, y))
        .max_by_key(|p| -> u32 { contrast(p) })
        .unwrap()
}

fn pixels_off(ours: &[u8], theirs: &[u8], w: u32, part: Rect, level: u8) -> usize {
    let device = |v: f32| (v * DPR).round() as i32;
    let near =
        |x: i32, y: i32| (y - 1..=y + 1).flat_map(move |y| (x - 1..=x + 1).map(move |x| (x, y)));
    (device(part.y)..device(part.y + part.h))
        .flat_map(|y| (device(part.x)..device(part.x + part.w)).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let a = pixel(ours, w, x, y);
            !near(x, y).any(|(x, y)| {
                let b = pixel(theirs, w, x, y);
                a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= level)
            })
        })
        .count()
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
    let corpus = cap.corpus;
    let resolved: Resolved = json(&format!(
        "tests/fixtures/github/{corpus}/resolved/{}.json",
        cap.key
    ));
    let pull = fixture(corpus, "pull");
    let (threads, review_body, suite) = if cap.kind == "review" {
        let id: u64 = cap.key.trim_start_matches("review-").parse().unwrap();
        let review = pull["reviews"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"].as_u64() == Some(id))
            .unwrap();
        let mut keys: Vec<(u64, String)> =
            std::fs::read_dir(root().join("tests/fixtures/github").join(corpus))
                .unwrap()
                .filter_map(|e| {
                    let name = e.ok()?.file_name().into_string().ok()?;
                    let key = name.strip_suffix(".json")?.to_string();
                    if key == "pull" {
                        return None;
                    }
                    let f = fixture(corpus, &key);
                    (f["review"]["id"].as_u64() == Some(id))
                        .then(|| (f["comment"]["id"].as_u64().unwrap(), key))
                })
                .collect();
        keys.sort();
        let body = review["body_html"].as_str().filter(|b| !b.is_empty());
        let mut resolved_threads = resolved_threads(corpus, &cap.key);
        assert_eq!(resolved_threads.len(), keys.len(), "{}", cap.key);
        let threads = keys
            .iter()
            .map(|(_, k)| owned(resolved_threads.remove(0), posted_body(corpus, k)))
            .collect();
        let suite = if keys.iter().all(|(_, k)| suite(corpus, k) == "parity") {
            "parity"
        } else {
            "fallback"
        };
        (threads, body.map(str::to_string), suite.to_string())
    } else {
        let t = resolved_thread(corpus, &cap.key);
        (
            vec![owned(t, posted_body(corpus, &cap.key))],
            None,
            suite(corpus, &cap.key),
        )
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

fn resolved_threads(corpus: &str, key: &str) -> Vec<ResolvedThread> {
    json::<Resolved>(&format!(
        "tests/fixtures/github/{corpus}/resolved/{key}.json"
    ))
    .threads
}

fn resolved_thread(corpus: &str, key: &str) -> ResolvedThread {
    json::<Resolved>(&format!(
        "tests/fixtures/github/{corpus}/resolved/{key}.json"
    ))
    .thread
    .unwrap_or_else(|| panic!("{key}: no thread"))
}

#[test]
fn review_suite_holds_the_launch_classes_and_enough_captures() {
    let caps = captures_of("review", "light-800");
    let threads = caps
        .iter()
        .filter(|c| c.kind == "thread" && suite(c.corpus, &c.key) == "parity")
        .count();
    let wrapped = captures_of("review", "light-390")
        .iter()
        .filter(|c| c.kind == "thread" && suite(c.corpus, &c.key) == "parity")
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
    let reviews = caps
        .iter()
        .filter(|c| c.kind == "review" && case(c).suite == "parity")
        .count();
    assert!(threads >= MIN_THREADS, "{threads} threads");
    assert!(reviews >= MIN_REVIEWS, "{reviews} whole reviews");
    for variant in VARIANTS {
        let keys: Vec<String> = captures_of("review", variant)
            .into_iter()
            .map(|c| c.key)
            .collect();
        for key in LAUNCH {
            assert!(keys.iter().any(|k| k == key), "{variant}: {key} missing");
            assert_eq!(suite("review", key), "parity", "{key}");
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
    let mut pr14 = 0;
    let mut corners = 0;
    let mut boxes = 0;
    let mut unmatched = Vec::new();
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
            let compared = if c.suite == "parity" {
                c.threads.len()
            } else {
                0
            };
            for (t, page) in c.threads.iter().zip(&cap.threads).take(compared) {
                if t.rows.len() != page.rows.len() {
                    failures.push(format!(
                        "{variant}/{}: {} diff rows against {}",
                        c.key,
                        t.rows.len(),
                        page.rows.len()
                    ));
                }
                for (ours, row) in t.rows.iter().zip(&page.rows) {
                    classes.compare(&format!("{variant}/{}", c.key), row, &ours.html);
                }
                let page_rows: Vec<&RowIn> = page
                    .comments
                    .iter()
                    .flat_map(|g| &g.suggestions)
                    .flat_map(|s| &s.rows)
                    .collect();
                let our_rows: Vec<&CodeRow> = t.suggestions.iter().flat_map(|s| &s.rows).collect();
                if our_rows.len() != page_rows.len() {
                    failures.push(format!(
                        "{variant}/{}: {} suggested rows against {}",
                        c.key,
                        our_rows.len(),
                        page_rows.len()
                    ));
                }
                for (ours, row) in our_rows.into_iter().zip(page_rows) {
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
                        reactions: Default::default(),
                        event: Event::Comment,
                        reviewer_is_author: c.resolved.reviewer_is_author.unwrap_or(true),
                        author: person,
                        created_at,
                        now,
                        body_html: c.review_body.as_deref(),
                        threads: &threads,
                        edited: false,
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
                match (
                    &g.body,
                    cap.summary.as_ref().and_then(|s| s.markdown.as_ref()),
                ) {
                    (Some(ours), Some(page)) => {
                        markdown_gates("review body", &ours.markdown, page, &mut geometry)
                    }
                    (None, None) => {}
                    _ => geometry.push("review body presence differs".to_string()),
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
                    if let Some(comment) = page.comments.first() {
                        markdown_gates(
                            &format!("thread {i} body"),
                            &ours.markdown,
                            &comment.markdown,
                            &mut geometry,
                        );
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
                        for (lines, b) in ours.row_lines.iter().zip(&page.rows) {
                            row_line_gates(i, lines, &b.text_lines, &mut geometry);
                        }
                    }
                }
                let png = std::fs::read(
                    dir.with_file_name(format!("page-{}", cap.corpus))
                        .join(variant)
                        .join(format!("{}.png", c.key)),
                )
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
                    if c.kind == "thread" {
                        let reason = fixture(cap.corpus, &c.key)["reason"]
                            .as_str()
                            .unwrap_or("")
                            .to_string();
                        let warned = c
                            .resolved
                            .resolve
                            .iter()
                            .flat_map(|r| &r.warnings)
                            .any(|w| w.code.as_str() == reason);
                        if !warned {
                            failures.push(format!(
                                "{key}: no warning {reason:?} in the resolved thread"
                            ));
                        }
                    }
                    continue;
                }
                let marks = mark_boxes(&list, variant.starts_with("dark"));
                let shapes = compare_corners(&pm.rgba, &expected, w, &marks);
                corners += shapes.same;
                geometry.extend(shapes.wrong);
                let rounded = rounded_boxes(&list);
                boxes += rounded.len();
                geometry.extend(wrong_bottom_corners(&pm.rgba, &expected, w, &rounded));
                let markers = g.threads.iter().flat_map(|t| &t.rows).map(|r| Rect {
                    x: r.x + MARKER[0],
                    w: MARKER[1],
                    ..*r
                });
                let arrows = g.threads.iter().map(|t| Rect {
                    x: t.header.x + ARROW,
                    y: t.header.y + ARROW,
                    w: ICON,
                    h: ICON,
                });
                for part in markers.chain(arrows) {
                    let off = pixels_off(&pm.rgba, &expected, w, part, STRONG);
                    if off > 0 {
                        geometry.push(format!("{off} strong pixels in the part at {part:?}"));
                    }
                }
                if let Some(b) = cap.summary.as_ref().and_then(|s| s.frame) {
                    let badges = Rect {
                        x: b.x + b.w - BADGES[0],
                        y: b.y,
                        w: BADGES[0] - BADGES[1],
                        h: BADGES[2],
                    };
                    let off = pixels_off(&pm.rgba, &expected, w, badges, STRONG);
                    if off > STRAY {
                        geometry.push(format!("{off} strong pixels in the review's badges"));
                    }
                }
                if let Some(b) = cap.summary.as_ref().map(|s| s.badge) {
                    let badge = Rect {
                        x: b.x,
                        y: b.y,
                        w: b.w,
                        h: b.h,
                    };
                    let off = pixels_off(&pm.rgba, &expected, w, badge, TOLERANCE);
                    if off > BADGE_STRAY {
                        geometry.push(format!("{off} pixels off in the review's icon"));
                    }
                }
                if let Some(line) = g.summary {
                    let off = pixels_off(&pm.rgba, &expected, w, line, STRONG);
                    if off > STRAY {
                        geometry.push(format!("{off} strong pixels in the summary line"));
                    }
                }
                for button in g.parts.iter().filter(|p| p.text == BUTTON) {
                    let (ours, page) = (
                        ink(&pm.rgba, w, button.rect),
                        ink(&expected, w, button.rect),
                    );
                    if ours != page {
                        geometry.push(format!("button text {ours:?} against {page:?}"));
                    }
                }
                unmatched.extend(shapes.unmatched.into_iter().map(|m| format!("{key}: {m}")));
                failures.extend(geometry.into_iter().map(|g| format!("{key}: {g}")));
                seen.push((key.clone(), ratio));
                if cap.corpus == "review" {
                    pr14 += 1;
                }
                pool_in(
                    &mut pools,
                    Measured {
                        corpus: cap.corpus,
                        origin,
                        kind: &c.kind,
                        variant,
                        key: &key,
                        gate,
                        strict,
                        pixels,
                    },
                );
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
    println!("word mark corners: {corners}, rounded boxes: {boxes}");
    for m in &unmatched {
        println!("  no corner {m}");
    }
    assert!(corners >= MIN_CORNERS, "{corners} word mark corners");
    assert!(boxes >= MIN_BOXES, "{boxes} rounded boxes");
    assert_eq!(unmatched.len(), 0, "word mark corners without a match");
    assert!(pr14 >= 2 * MIN_THREADS * VARIANTS.len());
    assert_eq!(
        classes.syntax, classes.rows,
        "rows whose pl-* classes differ from the page"
    );
    assert_eq!(
        classes.marks, classes.rows,
        "rows whose word marks differ from the page"
    );
    assert!(failures.is_empty(), "{} geometry failures", failures.len());
    assert!(
        over.is_empty(),
        "captures above {:.1} %: {over:#?}",
        100.0 * CAPTURE_LIMIT
    );
    let above = above_budget(&pools);
    assert!(above.is_empty(), "pools above budget B: {above:#?}");
}

#[test]
fn a_pull_request_14_pool_above_budget_fails_whatever_pull_request_18_adds() {
    let mut pools = BTreeMap::new();
    let over = (BUDGET_B * 1.01 * 1_000_000.0) as u64;
    let under = (BUDGET_B * 0.5 * 1_000_000.0) as u64;
    for (corpus, gate) in [
        ("review", over),
        ("review-tasks", under),
        ("review-tasks", under),
    ] {
        pool_in(
            &mut pools,
            Measured {
                corpus,
                origin: "posted",
                kind: "review",
                variant: "dark-800",
                key: corpus,
                gate,
                strict: gate,
                pixels: 1_000_000,
            },
        );
    }
    let above = above_budget(&pools);
    assert_eq!(above.len(), 1, "{above:?}");
    assert!(
        above[0].starts_with("review/posted/review/dark"),
        "{above:?}"
    );
}
