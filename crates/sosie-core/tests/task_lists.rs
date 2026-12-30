mod common;

use common::gates::{BLOCK_EDGE, TOLERANCE};
use common::{all_fonts, decode_png, json, root};
use serde::Deserialize;
use serde_json::Value;
use sosie_core::github::markup::{self, Root};
use sosie_core::github::{render_markdown, Checkbox, Impact, Options, Origin, Surface};
use sosie_core::{rasterize, Limits, Theme};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const DEPTH: usize = 128;
const DPR: f32 = 2.0;
const VARIANTS: [&str; 4] = ["light-390", "light-800", "dark-390", "dark-800"];
const REVIEW_CORPORA: [&str; 2] = ["review", "review-tasks"];
const TASK_LIST: &str = "contains-task-list";
const SURFACES: [&str; 6] = [
    "comment/issue",
    "comment/pull",
    "description/issue",
    "description/pull",
    "review/review",
    "review/thread",
];
const INVENTORY: &[(&str, &[&str])] = &[
    ("f03-task-list", &["markdown/issue"]),
    ("k00-task-issue-body", &["description/issue"]),
    ("k01-task-tight", &["comment/issue", "markdown/issue"]),
    ("k02-task-nested", &["comment/issue", "markdown/issue"]),
    ("k03-task-mixed", &["comment/issue", "markdown/issue"]),
    ("k04-task-ordered", &["comment/issue", "markdown/issue"]),
    ("k05-task-loose", &["comment/issue", "markdown/issue"]),
    ("k06-task-formatted", &["comment/issue", "markdown/issue"]),
    ("k07-task-under-plain", &["comment/issue", "markdown/issue"]),
    ("k10-task-pull-body", &["description/pull"]),
    ("k11-task-tight-pull", &["comment/pull", "markdown/pull"]),
    ("k12-task-nested-pull", &["comment/pull", "markdown/pull"]),
    ("k13-task-mixed-pull", &["comment/pull", "markdown/pull"]),
    ("k14-task-ordered-pull", &["comment/pull", "markdown/pull"]),
    ("k15-task-loose-pull", &["comment/pull", "markdown/pull"]),
    (
        "k16-task-formatted-pull",
        &["comment/pull", "markdown/pull"],
    ),
    (
        "k17-task-under-plain-pull",
        &["comment/pull", "markdown/pull"],
    ),
    ("k20-task-mixed-pull-body", &["description/pull"]),
    ("review-6199623565", &["review/review"]),
    ("t1-task-thread", &["review/thread"]),
    ("t2-task-loose", &["review/thread"]),
];
const SURFACE_VALUES: [Surface; 3] = [
    Surface::Issue,
    Surface::PullRequest,
    Surface::PullRequestDescription,
];
const ISSUE_PAIR: (&str, &str) = ("k00-task-issue-body", "k01-task-tight");
const PULL_PAIR: (&str, &str) = ("k10-task-pull-body", "k11-task-tight-pull");
const COMMENT_ROW: Row = Row {
    x: 28.0,
    w: -28.0,
    pad: 0.0,
    gap: 4.0,
};
const DESCRIPTION_ROW: Row = Row {
    x: -15.0,
    w: 30.0,
    pad: 4.0,
    gap: 0.0,
};
const CHECKBOX: &str = r#"<input type="checkbox" id="" disabled="" class="task-list-item-checkbox" aria-label="Incomplete task">"#;

#[derive(Deserialize)]
struct Page {
    kind: String,
}

#[derive(Deserialize)]
struct Fixture {
    key: String,
    page: Page,
    surface: Option<String>,
    #[serde(rename = "bodyHtml")]
    body_html: String,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Deserialize, Debug)]
struct TaskBox {
    checked: bool,
    #[serde(flatten)]
    rect: Area,
}

#[derive(Deserialize)]
struct CapturedBlock {
    tag: String,
    #[serde(flatten)]
    rect: Area,
}

#[derive(Deserialize)]
struct MarkdownCapture {
    tasks: Vec<TaskBox>,
    blocks: Vec<CapturedBlock>,
    #[serde(rename = "box")]
    frame: Area,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    x: f32,
    w: f32,
    pad: f32,
    gap: f32,
}

fn names(dir: &str) -> Vec<String> {
    let path = root().join(dir);
    let mut out: Vec<String> = std::fs::read_dir(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .map(|e| {
            e.expect("dir entry")
                .file_name()
                .into_string()
                .expect("utf-8")
        })
        .filter_map(|n| n.strip_suffix(".json").map(str::to_string))
        .collect();
    out.sort();
    out
}

fn markdown_fixtures() -> Vec<Fixture> {
    names("tests/fixtures/github/markdown")
        .iter()
        .map(|k| json(&format!("tests/fixtures/github/markdown/{k}.json")))
        .collect()
}

fn captured(dir: &str, key: &str) -> bool {
    VARIANTS.iter().all(|v| {
        root()
            .join(format!("tests/golden/page/{dir}/{v}/{key}.json"))
            .is_file()
    })
}

fn review_kind(corpus: &str, key: &str) -> Option<String> {
    let path = format!("tests/golden/page/{corpus}/light-800/{key}.json");
    root()
        .join(&path)
        .is_file()
        .then(|| json::<Value>(&path)["kind"].as_str().unwrap().to_string())
}

#[test]
fn every_task_list_fixture_is_captured_on_each_surface_it_was_posted_to() {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in markdown_fixtures()
        .into_iter()
        .filter(|f| f.body_html.contains(TASK_LIST))
    {
        let surfaces = found.entry(f.key.clone()).or_default();
        let place = if f.surface.as_deref() == Some("description") {
            "description"
        } else {
            "markdown"
        };
        if captured("markdown", &f.key) {
            surfaces.insert(format!("{place}/{}", f.page.kind));
        }
        if captured("comment", &f.key) {
            surfaces.insert(format!("comment/{}", f.page.kind));
        }
    }
    for corpus in REVIEW_CORPORA {
        let dir = format!("tests/fixtures/github/{corpus}");
        for key in names(&dir) {
            let v: Value = json(&format!("{dir}/{key}.json"));
            if key == "pull" {
                for r in v["reviews"].as_array().unwrap() {
                    if r["body_html"].as_str().unwrap().contains(TASK_LIST) {
                        let key = format!("review-{}", r["id"]);
                        let surfaces = found.entry(key.clone()).or_default();
                        if captured(corpus, &key) {
                            surfaces
                                .insert(format!("review/{}", review_kind(corpus, &key).unwrap()));
                        }
                    }
                }
            } else if v["comment"]["body_html"]
                .as_str()
                .is_some_and(|b| b.contains(TASK_LIST))
            {
                let surfaces = found.entry(key.clone()).or_default();
                if captured(corpus, &key) {
                    surfaces.insert(format!("review/{}", review_kind(corpus, &key).unwrap()));
                }
            }
        }
    }
    let want: BTreeMap<String, BTreeSet<String>> = INVENTORY
        .iter()
        .map(|(k, s)| (k.to_string(), s.iter().map(|s| s.to_string()).collect()))
        .collect();
    assert_eq!(found, want);
    let covered: BTreeSet<&str> = INVENTORY
        .iter()
        .flat_map(|(_, s)| s.iter().copied())
        .collect();
    for surface in SURFACES {
        assert!(
            covered.contains(surface),
            "no task list fixture on {surface}"
        );
    }
}

fn capture(variant: &str, key: &str) -> MarkdownCapture {
    json(&format!("tests/golden/page/markdown/{variant}/{key}.json"))
}

fn steps(boxes: &[TaskBox]) -> Vec<f32> {
    boxes
        .windows(2)
        .map(|w| w[1].rect.y - w[0].rect.y)
        .collect()
}

fn rows<'b>(blocks: impl IntoIterator<Item = (&'b str, Area)>) -> Vec<(Area, Area)> {
    let mut list = None;
    let mut out = Vec::new();
    for (tag, rect) in blocks {
        match tag {
            "ul" => list = Some(rect),
            "li" => out.push((list.expect("li inside a list"), rect)),
            _ => {}
        }
    }
    out
}

fn shape(description: &[(Area, Area)], comment: &[(Area, Area)], row: Row) -> Vec<String> {
    let mut off = Vec::new();
    for (i, ((list, li), (_, theirs))) in description.iter().zip(comment).enumerate() {
        let want = [
            ("x", li.x - list.x, row.x),
            ("w", li.w - list.w, row.w),
            ("h", li.h - theirs.h, row.pad),
        ];
        for (name, got, want) in want {
            if (got - want).abs() > BLOCK_EDGE {
                off.push(format!("row {i} {name} {got} want {want}"));
            }
        }
    }
    for (i, w) in description.windows(2).enumerate() {
        let gap = w[1].1.y - (w[0].1.y + w[0].1.h);
        if (gap - row.gap).abs() > BLOCK_EDGE {
            off.push(format!("gap {i} {gap} want {}", row.gap));
        }
    }
    off
}

fn drawn(key: &str, surface: Surface, width: f32, theme: Theme) -> Vec<(Area, Area)> {
    let out = render_markdown(
        &all_fonts(),
        &body(key),
        &Options {
            surface,
            ..Options::new(width, theme)
        },
    )
    .unwrap();
    let area = |r: sosie_core::Rect| Area {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    };
    rows(out.geometry.blocks.iter().map(|b| (b.tag, area(b.rect))))
}

#[test]
fn a_pull_request_description_widens_its_task_rows_past_the_comment_indent() {
    let (description, comment) = PULL_PAIR;
    for variant in VARIANTS {
        let (d, c) = (capture(variant, description), capture(variant, comment));
        let captured =
            |cap: &MarkdownCapture| rows(cap.blocks.iter().map(|b| (b.tag.as_str(), b.rect)));
        let (d_rows, c_rows) = (captured(&d), captured(&c));
        assert_eq!(d_rows.len(), 3, "{variant}");
        assert_eq!(
            shape(&d_rows, &c_rows, DESCRIPTION_ROW),
            Vec::<String>::new(),
            "{variant}: github.com"
        );
        assert_eq!(
            shape(&c_rows, &c_rows, COMMENT_ROW),
            Vec::<String>::new(),
            "{variant}: github.com"
        );
        let theme = if variant.starts_with("dark") {
            Theme::Dark
        } else {
            Theme::Light
        };
        let ours = drawn(
            description,
            Surface::PullRequestDescription,
            d.frame.w,
            theme,
        );
        let base = drawn(comment, Surface::PullRequest, c.frame.w, theme);
        assert_eq!(ours.len(), 3, "{variant}");
        assert_eq!(
            shape(&ours, &base, DESCRIPTION_ROW),
            Vec::<String>::new(),
            "{variant}: sosie"
        );
        assert_eq!(
            shape(&base, &base, COMMENT_ROW),
            Vec::<String>::new(),
            "{variant}: sosie"
        );
    }
}

#[test]
fn an_issue_description_draws_its_checkboxes_like_a_comment_on_the_same_page() {
    let (description, comment) = ISSUE_PAIR;
    for variant in VARIANTS {
        let (d, c) = (
            capture(variant, description).tasks,
            capture(variant, comment).tasks,
        );
        let name = format!("{variant}: {description} against {comment}");
        assert_eq!(d.len(), c.len(), "{name}");
        assert!(!d.is_empty(), "{name}");
        for (a, b) in d.iter().zip(&c) {
            assert_eq!(a.checked, b.checked, "{name}");
            assert_eq!(
                (a.rect.x, a.rect.w, a.rect.h),
                (b.rect.x, b.rect.w, b.rect.h),
                "{name}"
            );
        }
        assert_eq!(steps(&d), steps(&c), "{name}");
    }
}

fn bundle() -> Option<PathBuf> {
    let dir = std::env::var_os("SOSIE_GOLDENS")
        .map_or_else(|| root().join("target/goldens"), PathBuf::from)
        .join("page-markdown");
    dir.is_dir().then_some(dir)
}

fn device_pixels(png: &[u8], r: Area) -> Vec<u8> {
    let (w, _, rgba) = decode_png(png);
    let (x0, y0) = ((r.x * DPR).floor() as u32, (r.y * DPR).floor() as u32);
    let (x1, y1) = (
        ((r.x + r.w) * DPR).ceil() as u32,
        ((r.y + r.h) * DPR).ceil() as u32,
    );
    (y0..y1)
        .flat_map(|y| {
            (x0..x1).flat_map(move |x| (0..4).map(move |k| ((y * w + x) * 4 + k) as usize))
        })
        .map(|i| rgba[i])
        .collect()
}

#[test]
fn an_issue_description_paints_its_checkboxes_like_a_comment_on_the_same_page() {
    let Some(dir) = bundle() else {
        println!("checkbox paint comparison skipped: no bundle at target/goldens");
        return;
    };
    let (description, comment) = ISSUE_PAIR;
    for variant in VARIANTS {
        let png = |key: &str| read_png(&dir.join(variant).join(format!("{key}.png")));
        let (dp, cp) = (png(description), png(comment));
        let (d, c) = (
            capture(variant, description).tasks,
            capture(variant, comment).tasks,
        );
        for (a, b) in d.iter().zip(&c) {
            let (ours, theirs) = (device_pixels(&dp, a.rect), device_pixels(&cp, b.rect));
            assert_eq!(ours.len(), theirs.len(), "{variant}: {description}");
            let off = ours
                .iter()
                .zip(&theirs)
                .filter(|(p, q)| p.abs_diff(**q) > TOLERANCE)
                .count();
            assert_eq!(
                off, 0,
                "{variant}: {description} against {comment} at {:?}",
                a.rect
            );
        }
    }
}

#[derive(Deserialize)]
struct TickPages {
    width: f32,
    html: String,
    pages: Vec<TickPage>,
}

#[derive(Deserialize)]
struct TickPage {
    #[serde(rename = "pageY")]
    page_y: f32,
    ticks: Vec<[usize; 4]>,
}

#[test]
fn a_tick_sits_where_github_draws_it_at_every_page_height() {
    let fonts = all_fonts();
    let fixture: TickPages = json("tests/fixtures/github/task-ticks.json");
    let mut wrong = Vec::new();
    for page in &fixture.pages {
        let opts = Options {
            page_y: page.page_y,
            ..Options::new(fixture.width, Theme::Light)
        };
        let out = render_markdown(&fonts, &fixture.html, &opts).unwrap();
        let image = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
        let light = |x: usize, y: usize| image.rgba[(y * image.width as usize + x) * 4] > 130;
        let checked = out.geometry.checkboxes.iter().filter(|c| c.checked);
        let ticks: Vec<[usize; 4]> = checked
            .map(|c| {
                let [x, y] = [c.rect.x, c.rect.y].map(|v| (v * DPR).round() as usize);
                (y + 4..y + 26)
                    .flat_map(|y| (x + 4..x + 24).map(move |x| (x, y)))
                    .filter(|&(x, y)| light(x, y))
                    .map(|(x, y)| [x, y, x, y])
                    .reduce(|a, b| {
                        [
                            a[0].min(b[0]),
                            a[1].min(b[1]),
                            a[2].max(b[2]),
                            a[3].max(b[3]),
                        ]
                    })
                    .expect("a tick in the checkbox")
            })
            .collect();
        if ticks != page.ticks {
            wrong.push((page.page_y, ticks, &page.ticks));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

fn read_png(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn body(key: &str) -> String {
    json::<Fixture>(&format!("tests/fixtures/github/markdown/{key}.json")).body_html
}

fn render(html: &str, surface: Surface) -> sosie_core::github::Rendered {
    let opts = Options {
        surface,
        ..Options::new(454.0, Theme::Light)
    };
    render_markdown(&all_fonts(), html, &opts).unwrap()
}

fn sizes(boxes: &[Checkbox]) -> Vec<(f32, f32, bool)> {
    boxes
        .iter()
        .map(|c| (c.rect.w, c.rect.h, c.checked))
        .collect()
}

#[test]
fn issue_pages_draw_primer_rows_and_pull_request_pages_draw_native_checkboxes() {
    let html = body("k01-task-tight");
    let issue = render(&html, Surface::Issue);
    let pull = render(&html, Surface::PullRequest);
    assert_eq!(
        sizes(&issue.geometry.checkboxes),
        [(14.0, 14.0, true), (14.0, 14.0, false), (14.0, 14.0, false)]
    );
    assert_eq!(
        sizes(&pull.geometry.checkboxes),
        [(13.0, 13.0, true), (13.0, 13.0, false), (13.0, 13.0, false)]
    );
    let tags = |r: &sosie_core::github::Rendered| -> Vec<&str> {
        r.geometry.blocks.iter().map(|b| b.tag).collect()
    };
    assert_eq!(tags(&issue), ["ul", "task", "task", "task"]);
    assert_eq!(tags(&pull), ["ul", "li", "li", "li"]);
    for out in [&issue, &pull] {
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    }
    assert_eq!(Options::new(454.0, Theme::Light).surface, Surface::Issue);
}

fn losses(html: &str, surface: Surface) -> Vec<String> {
    render(html, surface)
        .report
        .warnings
        .iter()
        .filter(|w| w.code.impact() == Impact::Loss)
        .map(|w| format!("{} {}", w.code, w.element))
        .collect()
}

fn task_list(items: &str) -> String {
    format!(r#"<ul class="contains-task-list">{items}</ul>"#)
}

#[test]
fn a_task_keeps_its_checkbox_and_shows_the_panel_body_only_when_open() {
    let fonts = all_fonts();
    for (surface, top, height, line) in [
        (Surface::Issue, 26.0, 66.0, 20.0),
        (Surface::PullRequest, 21.0, 58.0, 21.0),
        (Surface::PullRequestDescription, 23.0, 62.0, 21.0),
    ] {
        let opts = Options {
            origin: Origin::MarkdownEndpoint,
            surface,
            ..Options::new(324.0, Theme::Light)
        };
        let draw = |open: &str, body: &str| {
            let html = task_list(&format!(
                r#"<li class="task-list-item">{CHECKBOX} Task
<details{open}><summary>Task title</summary><p>{body}</p></details>
</li>"#
            ));
            render_markdown(&fonts, &html, &opts).unwrap()
        };
        let closed = draw("", "Hidden task body");
        let open = draw(" open", "Hidden task body");
        assert!(
            closed.list == draw("", "").list,
            "{surface:?} leaked the body"
        );
        assert!(
            open.list != draw(" open", "Other text").list,
            "{surface:?} hid the body"
        );
        assert_eq!(closed.geometry.checkboxes.len(), 1);
        assert_eq!(closed.geometry.checkboxes, open.geometry.checkboxes);
        for (out, h) in [(&closed, height), (&open, height + line)] {
            assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
            assert_eq!(out.report.height, h);
            let summary = out
                .geometry
                .blocks
                .iter()
                .find(|b| b.tag == "summary")
                .unwrap();
            assert_eq!((summary.rect.y, summary.rect.h), (top, line));
        }
    }
}

#[test]
fn an_issue_task_panel_shows_the_nested_label_without_its_checkbox() {
    let fonts = all_fonts();
    let nested = task_list(&format!(
        r#"<li class="task-list-item">{CHECKBOX} Nested</li>"#
    ));
    let html = task_list(&format!(
        r#"<li class="task-list-item"><p>{CHECKBOX} Task</p>
<details open><summary>Outer</summary>{nested}</details></li>
<li class="task-list-item"><p>{CHECKBOX} Next</p></li>"#
    ));
    let opts = Options::new(324.0, Theme::Light);
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    let boxes = &out.geometry.checkboxes;
    assert_eq!(boxes.len(), 2);
    assert_eq!((boxes[0].rect.y, boxes[1].rect.y), (9.0, 121.0));
    let draw = |body: &str| render_markdown(&fonts, body, &opts).unwrap().list;
    assert_ne!(out.list, draw(&html.replace("Nested", "Other")));
    let checked = html.replace("> Nested", " checked> Nested");
    assert_eq!(out.list, draw(&checked));
    for surface in [Surface::PullRequest, Surface::PullRequestDescription] {
        let out = render(&checked, surface);
        assert_eq!(out.geometry.checkboxes.len(), 3);
        assert!(out.geometry.checkboxes[1].checked);
    }
}

#[test]
fn a_list_inside_a_task_panel_stays_before_the_following_summary() {
    let grandchild = task_list(&format!(
        r#"<li class="task-list-item">{CHECKBOX} Grandchild</li>"#
    ));
    let inner = task_list(&format!(
        r#"<li class="task-list-item"><p>{CHECKBOX} Inner task</p>{grandchild}
<details open><summary>Panel</summary>Body</details></li>
<li class="task-list-item"><p>{CHECKBOX} Inner next</p></li>"#
    ));
    let html = task_list(&format!(
        r#"<li class="task-list-item"><p>{CHECKBOX} Task</p>
<details open><summary>Outer</summary>{inner}</details></li>
<li class="task-list-item"><p>{CHECKBOX} Next</p></li>"#
    ));
    let opts = Options::new(324.0, Theme::Light);
    let out = render_markdown(&all_fonts(), &html, &opts).unwrap();
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    let labels: Vec<_> = out
        .geometry
        .texts
        .iter()
        .flat_map(|t| &t.lines)
        .map(|l| l.text.trim())
        .filter(|t| matches!(*t, "Grandchild" | "Panel" | "Body"))
        .collect();
    assert_eq!(labels, ["Grandchild", "Panel", "Body"]);
    let summaries: Vec<_> = out
        .geometry
        .blocks
        .iter()
        .filter(|b| b.tag == "summary")
        .map(|b| b.rect.y)
        .collect();
    assert_eq!(summaries, [42.0, 128.0]);
    assert_eq!(out.report.height, 300.0);
}

#[test]
fn a_quoted_panel_in_a_task_hides_only_its_closed_body() {
    let fonts = all_fonts();
    let opts = Options::new(324.0, Theme::Light);
    let draw = |open: &str, body: &str| {
        let html = task_list(&format!(
            r#"<li class="task-list-item"><p>{CHECKBOX} Task</p>
<blockquote><p>Quote</p><details{open}><summary>Panel</summary>{body}</details></blockquote>
</li><li class="task-list-item"><p>{CHECKBOX} Next</p></li>"#
        ));
        render_markdown(&fonts, &html, &opts).unwrap()
    };
    let closed = draw("", "Hidden");
    let open = draw(" open", "Visible");
    assert_eq!(closed.list, draw("", "Other text").list);
    assert_ne!(open.list, draw(" open", "Other text").list);
    for (out, height) in [(closed, 56.0), (open, 76.0)] {
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
        assert_eq!(out.geometry.checkboxes.len(), 2);
        let quote = out
            .geometry
            .blocks
            .iter()
            .find(|b| b.tag == "blockquote")
            .unwrap();
        assert_eq!((quote.rect.y, quote.rect.h), (42.0, height));
    }
}

#[test]
fn task_list_markup_outside_githubs_shapes_is_a_loss() {
    let clean = [
        task_list(&format!(r#"<li class="task-list-item">{CHECKBOX} a</li>"#)),
        task_list(&format!(
            r#"<li class="task-list-item"><p dir="auto">{CHECKBOX} a</p><p dir="auto">b</p></li>"#
        )),
        task_list(&format!(
            r#"<li class="task-list-item">{CHECKBOX} <strong>Deploy</strong></li>"#
        )),
        task_list(&format!(
            r#"<li class="task-list-item"><p dir="auto">{CHECKBOX} <em>Deploy</em> now</p></li>"#
        )),
        body("k06-task-formatted"),
        body("k16-task-formatted-pull"),
        body("k07-task-under-plain"),
    ];
    for html in &clean {
        for surface in SURFACE_VALUES {
            assert!(
                losses(html, surface).is_empty(),
                "{html}: {:?}",
                losses(html, surface)
            );
        }
        assert!(
            markup::check(html, Root::Markdown, DEPTH)
                .unwrap()
                .is_empty(),
            "{html}"
        );
        let replayed: Vec<_> = markup::signatures(html, Root::Markdown, DEPTH)
            .unwrap()
            .iter()
            .flat_map(|s| markup::decide(&s.to_string().parse().unwrap()).losses)
            .collect();
        assert!(replayed.is_empty(), "{html}: {replayed:?} on replay");
    }
    let mutants = [
        task_list(&format!(r#"<li class="task-list-item">a {CHECKBOX}</li>"#)),
        task_list(&format!(
            r#"<li class="task-list-item">{CHECKBOX} a {CHECKBOX}</li>"#
        )),
        task_list(&format!(
            r#"<li class="task-list-item"><p dir="auto">a</p><p dir="auto">{CHECKBOX} b</p></li>"#
        )),
        format!(r#"<ul><li class="task-list-item">{CHECKBOX} a</li></ul>"#),
        task_list(&format!(
            r#"<li class="task-list-item">{} a</li>"#,
            CHECKBOX.replace("checkbox\"", "text\"")
        )),
        format!(r#"<p dir="auto">{CHECKBOX} a</p>"#),
        task_list(&format!(
            r#"<li class="task-list-item"><strong>a</strong> {CHECKBOX}</li>"#
        )),
        task_list(&format!(
            r#"<li class="task-list-item">{CHECKBOX} <strong>a</strong> {CHECKBOX}</li>"#
        )),
        task_list(&format!(
            r#"<li class="task-list-item"><strong>{CHECKBOX} a</strong></li>"#
        )),
        task_list(&format!(r#"<li class="task-list-item">{CHECKBOX}</li>"#)),
    ];
    for html in &mutants {
        let at_runtime = markup::check(html, Root::Markdown, DEPTH).unwrap();
        assert!(
            at_runtime.iter().any(|w| w.code.impact() == Impact::Loss),
            "{html}: {at_runtime:?}"
        );
        let replayed = markup::signatures(html, Root::Markdown, DEPTH)
            .unwrap()
            .iter()
            .map(|s| markup::decide(&s.to_string().parse().unwrap()))
            .any(|d| !d.losses.is_empty());
        assert!(replayed, "{html}: clean on replay");
        for surface in SURFACE_VALUES {
            assert!(
                !losses(html, surface).is_empty(),
                "{html}: no loss on {surface:?}"
            );
        }
    }
}

#[test]
fn the_native_checkbox_stays_out_of_the_text_records() {
    let out = render(&body("k11-task-tight-pull"), Surface::PullRequest);
    let lines: Vec<&str> = out
        .geometry
        .texts
        .iter()
        .flat_map(|t| &t.lines)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(lines[0].trim(), "seed the fixtures");
    assert!(lines.iter().all(|l| !l.contains('\u{FFFC}')), "{lines:?}");
    let literal = render("<p dir=\"auto\">a\u{FFFC}b</p>", Surface::PullRequest);
    assert_eq!(literal.geometry.texts[0].lines[0].text, "a\u{FFFC}b");
    let wrapped = render(
        &task_list(&format!(
            r#"<li class="task-list-item">{CHECKBOX} {}</li>"#,
            "word ".repeat(40)
        )),
        Surface::PullRequest,
    );
    let first = &wrapped.geometry.texts[0].lines[0];
    let checkbox = wrapped.geometry.checkboxes[0].rect;
    assert!(
        first.text.trim_start().starts_with("word"),
        "{:?}",
        first.text
    );
    assert!(
        first.x >= checkbox.x + checkbox.w - BLOCK_EDGE,
        "text at {} starts left of the checkbox edge {}",
        first.x,
        checkbox.x + checkbox.w
    );
}

#[test]
fn a_pull_request_description_indents_plain_items_24_px_and_its_lists_not_at_all() {
    let html = format!(
        r#"<ul class="contains-task-list"><li class="task-list-item">{CHECKBOX} a</li><li>b</li></ul><ol><li>c</li></ol>"#
    );
    let blocks = |surface| {
        render(&html, surface)
            .geometry
            .blocks
            .iter()
            .map(|b| (b.tag, b.rect.x, b.rect.w))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        blocks(Surface::PullRequestDescription),
        [
            ("ul", 0.0, 454.0),
            ("li", -15.0, 484.0),
            ("li", 24.0, 430.0),
            ("ol", 0.0, 454.0),
            ("li", 24.0, 430.0),
        ]
    );
    assert_eq!(
        blocks(Surface::PullRequest),
        [
            ("ul", 0.0, 454.0),
            ("li", 28.0, 426.0),
            ("li", 28.0, 426.0),
            ("ol", 0.0, 454.0),
            ("li", 28.0, 426.0),
        ]
    );
}

#[test]
fn a_pull_request_description_keeps_githubs_item_gaps_in_mixed_and_plain_lists() {
    const KEY: &str = "k20-task-mixed-pull-body";
    const GAP: f32 = 3.5;
    for variant in VARIANTS {
        let cap = capture(variant, KEY);
        let theme = if variant.starts_with("dark") {
            Theme::Dark
        } else {
            Theme::Light
        };
        let ours = drawn(KEY, Surface::PullRequestDescription, cap.frame.w, theme);
        let theirs = rows(cap.blocks.iter().map(|b| (b.tag.as_str(), b.rect)));
        assert_eq!(ours.len(), 5, "{variant}");
        assert_eq!(theirs.len(), 5, "{variant}");
        let gaps = |r: &[(Area, Area)]| -> Vec<f32> {
            r.windows(2)
                .filter(|w| w[0].0.y == w[1].0.y)
                .map(|w| w[1].1.y - (w[0].1.y + w[0].1.h))
                .collect()
        };
        for (name, r) in [("github.com", &theirs), ("sosie", &ours)] {
            let g = gaps(r);
            assert_eq!(g.len(), 3, "{variant} {name}");
            assert!(
                g.iter().all(|g| (g - GAP).abs() <= BLOCK_EDGE),
                "{variant} {name}: gaps {g:?}"
            );
        }
        for (i, ((ol, o), (tl, t))) in ours.iter().zip(&theirs).enumerate() {
            let edges = [
                (o.x - ol.x, t.x - tl.x),
                (o.y - ol.y, t.y - tl.y),
                (o.w, t.w),
                (o.h, t.h),
            ];
            assert!(
                edges.iter().all(|(a, b)| (a - b).abs() <= BLOCK_EDGE),
                "{variant} item {i}: {edges:?}"
            );
        }
    }
}
