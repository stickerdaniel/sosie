mod common;

use common::{all_fonts, json};
use serde_json::Value;
use sosie_core::github::review::{render_review, render_thread, Event, Person, Review, Thread};
use sosie_core::github::{render_comment, Comment, Instant, Options, Page, Part, Role};
use sosie_core::{DisplayList, Fonts, Item, Rect, Rgba, Theme};

const FIXTURE: &str = "tests/fixtures/github/edited.json";
const TOLERANCE: f32 = 0.5;
const CARET_INK: (f32, f32) = (4.427, 7.0);
const BODY: &str = "<p>Body.</p>";
const YESTERDAY: &str = "2026-12-10T00:00:00Z";
const ONE_ROW: f32 = 40.0;

fn rect(v: &Value) -> Rect {
    let f = |k: &str| v[k].as_f64().unwrap() as f32;
    Rect {
        x: f("x"),
        y: f("y"),
        w: f("w"),
        h: f("h"),
    }
}

fn rgb(css: &str) -> Rgba {
    let n: Vec<u8> = css
        .trim_start_matches("rgb(")
        .trim_end_matches(')')
        .split(", ")
        .map(|v| v.parse().unwrap())
        .collect();
    Rgba {
        r: n[0],
        g: n[1],
        b: n[2],
        a: 255,
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= TOLERANCE
}

fn inside(r: Rect, x: f32, y: f32) -> bool {
    x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
}

struct Drawn {
    parts: Vec<Part>,
    list: DisplayList,
    origin: (f32, f32),
}

fn draw(fonts: &Fonts, case: &Value, page: &Value, edited: bool) -> Drawn {
    let surface = case["surface"].as_str().unwrap();
    let login = case["login"].as_str().unwrap();
    let badges: Vec<String> = case["labels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap().to_string())
        .collect();
    let now = Instant::parse(page["clock"].as_str().unwrap()).unwrap();
    let created = Instant::parse(YESTERDAY).unwrap();
    let theme = match case["theme"].as_str().unwrap() {
        "dark" => Theme::Dark,
        _ => Theme::Light,
    };
    let opts = Options::new(case["width"].as_f64().unwrap() as f32, theme);
    let person = Person {
        login,
        avatar: None,
        badges: &badges,
    };
    match surface {
        "thread" => {
            let thread = Thread {
                reactions: Default::default(),
                path: "src/lib.rs",
                rows: &[],
                range: None,
                label: None,
                collapsed: false,
                body_html: BODY,
                suggestions: &[],
                replies: &[],
                edited,
            };
            let out = render_thread(fonts, &person, created, now, &thread, &opts).unwrap();
            let head = out.geometry.threads[0].comment_header;
            Drawn {
                parts: out.geometry.parts,
                list: out.list,
                origin: (head.x, head.y),
            }
        }
        "review" => {
            let review = Review {
                reactions: Default::default(),
                event: Event::Comment,
                reviewer_is_author: false,
                author: person,
                created_at: created,
                now,
                body_html: Some(BODY),
                threads: &[],
                edited,
            };
            let out = render_review(fonts, &review, &opts).unwrap();
            let head = out.geometry.body.as_ref().unwrap().header;
            Drawn {
                parts: out.geometry.parts,
                list: out.list,
                origin: (head.x + 16.0, head.y),
            }
        }
        _ => {
            let comment = Comment {
                page: Page::Pull,
                login,
                avatar: None,
                created_at: created,
                now,
                badges: &badges,
                app: None,
                body_html: BODY,
                reactions: Default::default(),
                edited,
            };
            let out = render_comment(fonts, &comment, &opts).unwrap();
            let head = out.geometry.header;
            Drawn {
                parts: out.geometry.parts,
                list: out.list,
                origin: (head.x + 16.0, head.y),
            }
        }
    }
}

fn caret_ink(list: &DisplayList, within: Rect) -> Option<(f32, f32, Rgba)> {
    list.items.iter().find_map(|item| match item {
        Item::Polygons { polygons, color } => {
            let points: Vec<&[f32; 2]> = polygons.iter().flatten().collect();
            let x = points.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
            let y = points.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
            inside(within, x, y).then_some((x, y, *color))
        }
        _ => None,
    })
}

#[test]
fn the_edited_marker_sits_and_looks_where_github_draws_it() {
    let fonts = all_fonts();
    let page: Value = json(FIXTURE);
    let mut failures = Vec::new();
    let modeled =
        |c: &&Value| c["surface"] != "review" || c["h3"]["h"].as_f64().unwrap() as f32 <= ONE_ROW;
    for case in page["cases"].as_array().unwrap().iter().filter(modeled) {
        let name = format!(
            "{} {} {} {} {:?}",
            case["surface"].as_str().unwrap(),
            case["width"],
            case["theme"].as_str().unwrap(),
            case["login"].as_str().unwrap(),
            case["labels"]
        );
        let d = draw(&fonts, case, &page, true);
        let Some(part) = d.parts.iter().find(|p| p.role == Role::Edited) else {
            failures.push(format!("{name}: no edited marker"));
            continue;
        };
        let got = Rect {
            x: part.rect.x - d.origin.0,
            y: part.rect.y - d.origin.1,
            ..part.rect
        };
        let want = rect(&case["edited"]);
        let time = d.parts.iter().find(|p| p.role == Role::Time);
        if let (Some(t), Some(text)) = (time, case["time"]["text"].as_str()) {
            assert_eq!(t.text, text, "{name}");
        }
        if !(near(got.x, want.x)
            && near(got.y, want.y)
            && near(got.w, want.w)
            && near(got.h, want.h))
        {
            failures.push(format!("{name}: marker at {got:?}, GitHub {want:?}"));
        }
        let muted = rgb(case["word"]["color"].as_str().unwrap());
        assert_eq!(rgb(case["caret"]["fill"].as_str().unwrap()), muted);
        assert_eq!(rgb(case["bullet"]["color"].as_str().unwrap()), muted);
        assert_eq!(case["word"]["decoration"], "none");
        assert_eq!(case["caret"]["verticalAlign"], "middle");
        match caret_ink(&d.list, part.rect) {
            Some((x, y, color)) => {
                let caret = rect(&case["caret"]);
                let (gx, gy) = (caret.x + CARET_INK.0, caret.y + CARET_INK.1);
                let (sx, sy) = (x - d.origin.0, y - d.origin.1);
                if !(near(sx, gx) && near(sy, gy) && color == muted) {
                    failures.push(format!(
                        "{name}: caret ink at ({sx}, {sy}) in {color:?}, GitHub ({gx}, {gy}) in {muted:?}"
                    ));
                }
            }
            None => failures.push(format!("{name}: no caret")),
        }
        for item in &d.list.items {
            match item {
                Item::Glyphs {
                    color, x, baseline, ..
                } if inside(part.rect, *x, *baseline) && *color != muted => failures.push(format!(
                    "{name}: marker text in {color:?}, GitHub {muted:?}"
                )),
                Item::Fill { shape, .. }
                    if inside(part.rect, shape.rect.x, shape.rect.y)
                        && inside(part.rect, shape.rect.x + shape.rect.w, shape.rect.y) =>
                {
                    failures.push(format!("{name}: marker has a line at {:?}", shape.rect))
                }
                _ => {}
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_comment_without_edits_draws_no_marker() {
    let fonts = all_fonts();
    let page: Value = json(FIXTURE);
    let polygons = |d: &Drawn| {
        d.list
            .items
            .iter()
            .filter(|i| matches!(i, Item::Polygons { .. }))
            .count()
    };
    for case in page["cases"].as_array().unwrap() {
        let plain = draw(&fonts, case, &page, false);
        let edited = draw(&fonts, case, &page, true);
        assert!(plain.parts.iter().all(|p| p.role != Role::Edited));
        assert_eq!(polygons(&plain) + 1, polygons(&edited));
    }
}
