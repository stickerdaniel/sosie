mod common;

use common::{all_fonts, root};
use serde_json::Value;
use sosie_core::github::code::{CodeRow, RowKind, Suggestion};
use sosie_core::github::markdown::{render_markdown_with, Options};
use sosie_core::github::markup::{self, Decision, Root, Signature};
use sosie_core::github::{
    body_text, render_markdown, render_thread, Dispatch, Impact, Instant, Origin, Person, Thread,
    Warning, WarningCode,
};
use sosie_core::{
    rasterize, DisplayList, FaceId, Fonts, Item, Limits, Pixmap, Rect, Rgba, Shape, Theme,
};
use std::collections::BTreeSet;
use std::path::Path;

const DEPTH: usize = 128;
const OCTICON: &str = r#"<svg data-component="Octicon" class="octicon octicon-info mr-2" viewBox="0 0 16 16" version="1.1" width="16" height="16" aria-hidden="true"><path d="M0 8a8 8 0 1 1 16 0A8 8 0 0 1 0 8Zm8-6.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13ZM6.5 7.75A.75.75 0 0 1 7.25 7h1a.75.75 0 0 1 .75.75v2.75h.25a.75.75 0 0 1 0 1.5h-2a.75.75 0 0 1 0-1.5h.25v-2h-.25a.75.75 0 0 1-.75-.75ZM8 6a1 1 0 1 1 0-2 1 1 0 0 1 0 2Z"></path></svg>"#;
const TABLE: &str = "<table><thead><tr><th>a</th><th>b</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></tbody></table>";

fn opts() -> Options {
    Options::new(454.0, Theme::Light)
}

fn fixture(key: &str) -> Value {
    let path = root().join(format!("tests/fixtures/github/markdown/{key}.json"));
    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
}

fn warnings(html: &str) -> Vec<Warning> {
    render_markdown(&all_fonts(), html, &opts())
        .unwrap()
        .report
        .warnings
}

fn coded(warnings: &[Warning], code: WarningCode) -> Vec<String> {
    warnings
        .iter()
        .filter(|w| w.code == code)
        .map(|w| w.element.clone())
        .collect()
}

fn unknown(html: &str) -> Vec<String> {
    coded(&warnings(html), WarningCode::UnknownElement)
}

fn replayed(html: &str, root: Root) -> Vec<Decision> {
    let stored: Vec<String> = markup::signatures(html, root, DEPTH)
        .unwrap()
        .iter()
        .map(Signature::to_string)
        .collect();
    stored
        .iter()
        .map(|line| markup::decide(&line.parse::<Signature>().unwrap()))
        .collect()
}

fn red_on_replay(html: &str, root: Root, code: WarningCode) -> Vec<String> {
    let mut on_replay: Vec<String> = replayed(html, root)
        .iter()
        .flat_map(|d| &d.losses)
        .filter(|w| w.code == code)
        .map(|w| w.element.clone())
        .collect();
    on_replay.sort();
    on_replay.dedup();
    let at_runtime = coded(&markup::check(html, root, DEPTH).unwrap(), code);
    assert_eq!(on_replay, at_runtime, "{html}");
    on_replay
}

fn highlighted(spans: &str) -> String {
    format!(
        r#"<div class="highlight highlight-source-rust notranslate position-relative overflow-auto" dir="auto"><pre class="notranslate">{spans}</pre></div>"#
    )
}

fn alert(body: &str) -> String {
    format!(
        r#"<div class="markdown-alert markdown-alert-note" dir="auto"><p class="markdown-alert-title" dir="auto">{OCTICON}Note</p>{body}</div>"#
    )
}

fn row_and_suggestion_warnings(html: &str) -> [Vec<String>; 2] {
    row_and_suggestion(&all_fonts(), "src/lib.rs", html, Theme::Light, 800.0)
        .map(|(_, warnings)| coded(&warnings, WarningCode::UnknownElement))
}

fn row_and_suggestion(
    fonts: &Fonts,
    path: &str,
    html: &str,
    theme: Theme,
    width: f32,
) -> [(DisplayList, Vec<Warning>); 2] {
    let at = Instant::parse("2026-12-02T12:00:00Z").unwrap();
    let author = Person {
        login: "octo",
        avatar: None,
        badges: &[],
    };
    let rows = [sosie_core::github::DiffRow {
        kind: RowKind::Context,
        left: Some(1),
        right: Some(1),
        html: html.to_string(),
    }];
    let suggestions = [Suggestion {
        rows: vec![CodeRow {
            kind: RowKind::Addition,
            number: Some(1),
            other: None,
            html: html.to_string(),
        }],
    }];
    let endpoint = Options {
        origin: Origin::MarkdownEndpoint,
        ..Options::new(width, theme)
    };
    let diff = Thread {
        reactions: Default::default(),
        path,
        rows: &rows,
        range: None,
        label: None,
        collapsed: false,
        body_html: "<p>See.</p>",
        suggestions: &[],
        replies: &[],
        edited: false,
    };
    let suggested = Thread {
        reactions: Default::default(),
        path,
        rows: &[],
        range: None,
        label: None,
        collapsed: false,
        body_html: r#"<pre lang="suggestion" class="notranslate"><code>x</code></pre>"#,
        suggestions: &suggestions,
        replies: &[],
        edited: false,
    };
    [diff, suggested].map(|t| {
        let out = render_thread(fonts, &author, at, at, &t, &endpoint).unwrap();
        (out.list, out.report.warnings)
    })
}

fn mono_runs(fonts: &Fonts, items: &[Item]) -> BTreeSet<([u8; 3], &'static str)> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Glyphs { face, color, .. } => {
                Some(([color.r, color.g, color.b], fonts.face(*face)?.file()))
            }
            _ => None,
        })
        .filter(|(_, file)| file.starts_with("LiberationMono"))
        .collect()
}

#[test]
fn heading_token_stacks_draw_like_github() {
    let fonts = all_fonts();
    let measured: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/github/heading-stacks.json")).unwrap(),
    )
    .unwrap();
    let mut drawn = 0;
    for case in measured["stacks"].as_array().unwrap() {
        let stack: Vec<&str> = case["stack"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap())
            .collect();
        let text = case["text"]
            .as_str()
            .unwrap()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let spans = stack.iter().rev().fold(text, |inner, class| {
            format!(r#"<span class="{class}">{inner}</span>"#)
        });
        let block = format!(
            r#"<div class="highlight highlight-source-mdx notranslate position-relative overflow-auto" dir="auto"><pre class="notranslate">{spans}</pre></div>"#
        );
        let filled = ["light", "dark"]
            .iter()
            .any(|t| case[t].get("background").is_some());
        let reviewed = stack[0] == "pl-mh" && !filled;
        for (theme, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
            let look = &case[name];
            let channel = |i: usize| look["color"][i].as_u64().unwrap() as u8;
            let color = [channel(0), channel(1), channel(2)];
            let file = match look["weight"].as_u64().unwrap() {
                700 => "LiberationMono-Bold.ttf",
                _ => "LiberationMono-Regular.ttf",
            };
            for width in [390.0, 800.0] {
                let out = render_markdown(&fonts, &block, &Options::new(width, theme)).unwrap();
                let lost = coded(&out.report.warnings, WarningCode::UnknownElement);
                if !reviewed {
                    assert!(!lost.is_empty(), "{stack:?} {name}");
                    continue;
                }
                assert!(lost.is_empty(), "{stack:?} {name}: {lost:?}");
                assert_eq!(
                    mono_runs(&fonts, &out.list.items),
                    BTreeSet::from([(color, file)]),
                    "{stack:?} {name} {width}"
                );
                for (items, warnings) in
                    row_and_suggestion(&fonts, "src/lib.rs", &spans, theme, width)
                {
                    let lost = coded(&warnings, WarningCode::UnknownElement);
                    assert!(lost.is_empty(), "{stack:?} {name}: {lost:?}");
                    assert!(
                        mono_runs(&fonts, &items.items).contains(&(color, file)),
                        "{stack:?} {name} {width}"
                    );
                }
                drawn += 1;
            }
        }
    }
    assert_eq!(drawn, 4 * 15);
}

struct Underlined {
    top: f32,
    color: [u8; 3],
    shown: f32,
    pieces: Vec<(f32, f32)>,
}

fn is_underline(item: &Item, dpr: f32, thickness: f32) -> bool {
    matches!(item, Item::Fill { shape, .. } | Item::ClippedFill { shape, .. }
        if (shape.rect.h * dpr).round() == thickness)
}

fn underlines(
    items: &[Item],
    cells: &[(f32, f32, f32)],
    dpr: f32,
    (below, thickness): (f32, f32),
    hole: f32,
) -> Vec<Underlined> {
    let mut pieces: Vec<(f32, [u8; 3], f32, f32, f32)> = items
        .iter()
        .filter(|i| is_underline(i, dpr, thickness))
        .filter_map(|item| {
            let (shape, color, shown) = match item {
                Item::Fill { shape, color } => (shape, color, f32::INFINITY),
                Item::ClippedFill { shape, color, clip } => {
                    (shape, color, clip.rect.x + clip.rect.w)
                }
                _ => return None,
            };
            let r = shape.rect;
            let top = (r.y * dpr).round();
            cells
                .iter()
                .any(|&(x, advance, base)| {
                    top - base == below && x < r.x + r.w && x + advance > r.x
                })
                .then_some((r.y, [color.r, color.g, color.b], r.x, r.x + r.w, shown))
        })
        .collect();
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.total_cmp(&b.2)));
    let mut lines: Vec<Underlined> = Vec::new();
    for (top, color, x0, x1, shown) in pieces {
        match lines.last_mut() {
            Some(l)
                if l.top == top && l.color == color && x0 - l.pieces.last().unwrap().1 <= hole =>
            {
                l.pieces.push((x0, x1))
            }
            _ => lines.push(Underlined {
                top,
                color,
                shown,
                pieces: vec![(x0, x1)],
            }),
        }
    }
    lines
}

fn glyph_cells(items: &[Item], dpr: f32) -> Vec<(f32, f32, f32)> {
    let step = |face: &FaceId, size: f32| {
        items.iter().find_map(|item| match item {
            Item::Glyphs {
                face: f,
                size: s,
                glyphs,
                ..
            } if f == face && *s == size && glyphs.len() > 1 => Some(glyphs[1].x - glyphs[0].x),
            _ => None,
        })
    };
    items
        .iter()
        .flat_map(|item| match item {
            Item::Glyphs {
                face,
                size,
                x,
                baseline,
                glyphs,
                ..
            } => {
                let advance = step(face, *size).unwrap_or(0.0);
                let base = (baseline * dpr + 0.5).floor();
                glyphs
                    .iter()
                    .map(|g| (x + g.x, advance, base))
                    .collect::<Vec<_>>()
            }
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn corl_underlines_draw_like_github() {
    let fonts = all_fonts();
    let measured: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/github/corl-underline.json")).unwrap(),
    )
    .unwrap();
    let dpr = measured["dpr"].as_f64().unwrap() as f32;
    let mut checked = 0;
    let mut wrong = Vec::new();
    for case in measured["cases"].as_array().unwrap() {
        let key = case["key"].as_str().unwrap();
        for (variant, spans) in case["variants"].as_object().unwrap() {
            let at = format!("{key} {variant}");
            let (name, width) = variant.split_once('-').unwrap();
            let theme = if name == "dark" {
                Theme::Dark
            } else {
                Theme::Light
            };
            let width: f32 = width.parse().unwrap();
            let spans = spans.as_array().unwrap();
            let want: Vec<(&Value, [u8; 3])> = spans
                .iter()
                .flat_map(|s| {
                    let c = |i: usize| s["color"][i].as_u64().unwrap() as u8;
                    let color = [c(0), c(1), c(2)];
                    s["lines"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(move |l| (l, color))
                })
                .collect();
            let shown = want
                .iter()
                .find(|(l, _)| l.get("below").is_some())
                .unwrap()
                .0;
            let thickness = shown["thickness"].as_f64().unwrap() as f32;
            let (list, warnings) = match key {
                "markdown-block" => {
                    let out = render_markdown(
                        &fonts,
                        case["markdownHtml"].as_str().unwrap(),
                        &Options {
                            dpr,
                            origin: Origin::MarkdownEndpoint,
                            page_y: case["pageY"][variant].as_f64().unwrap() as f32,
                            ..Options::new(width, theme)
                        },
                    )
                    .unwrap();
                    (out.list, out.report.warnings)
                }
                _ => {
                    let path = case["path"].as_str().unwrap();
                    let html = case["rows"][0]["html"].as_str().unwrap();
                    let [row, suggestion] = row_and_suggestion(&fonts, path, html, theme, width);
                    if key == "diff-row" {
                        row
                    } else {
                        suggestion
                    }
                }
            };
            assert!(
                coded(&warnings, WarningCode::UnknownElement).is_empty(),
                "{at}"
            );
            let below = shown["below"].as_f64().unwrap() as f32;
            let cells = glyph_cells(&list.items, dpr);
            let advance = cells.iter().map(|c| c.1).fold(0.0, f32::max);
            let got = underlines(&list.items, &cells, dpr, (below, thickness), 3.0 * advance);
            assert_eq!(got.len(), want.len(), "{at}: underlined lines");
            for (line, (l, color)) in got.iter().zip(&want) {
                let text = l["text"].as_str().unwrap();
                let left = line.pieces[0].0;
                let Some(&(_, advance, _)) = cells.iter().find(|c| (c.0 - left).abs() < 0.01)
                else {
                    wrong.push(format!(
                        "{at} {text}: underline starts at {left}, off a glyph"
                    ));
                    continue;
                };
                let right = left + text.chars().count() as f32 * advance;
                let end = line.pieces.last().unwrap().1;
                if line.color != *color || end > right + 0.01 {
                    wrong.push(format!(
                        "{at} {text}: color {:?} ends at {end}, GitHub {color:?} ends at {right}",
                        line.color
                    ));
                }
                let Some(gaps) = l.get("inkGaps") else {
                    continue;
                };
                let gaps: Vec<(i64, i64)> = gaps
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|g| (g[0].as_i64().unwrap(), g[1].as_i64().unwrap()))
                    .collect();
                let origin = (left * dpr).round() as i64;
                let shown = ((line.shown * dpr).round() as i64 - origin)
                    .min(l["scan"][1].as_i64().unwrap());
                let scan = (l["scan"][0].as_i64().unwrap(), shown);
                if scan.1 <= scan.0 {
                    continue;
                }
                let gaps: Vec<(i64, i64)> = gaps
                    .into_iter()
                    .filter(|g| g.0 < shown)
                    .map(|g| (g.0, g.1.min(shown - g.0)))
                    .collect();
                let px = |x: f32| (x * dpr).round() as i64 - origin;
                let starts = line.pieces[1..].iter().map(|p| p.0).chain([right]);
                let runs: Vec<(i64, i64)> = line
                    .pieces
                    .iter()
                    .zip(starts)
                    .map(|(piece, next)| (px(piece.1), px(next).min(shown)))
                    .filter(|&(from, to)| scan.0 <= from && from < to)
                    .map(|(from, to)| (from, to - from))
                    .collect();
                if runs != gaps {
                    wrong.push(format!("{at} {text}: gaps {runs:?}, GitHub {gaps:?}"));
                }
                checked += 1;
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(checked, 42);
}

fn cuts(runs: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out: Vec<(i64, i64)> = Vec::new();
    for &(start, width) in runs {
        match out.last_mut() {
            Some(cut) if start - cut.1 <= 4 => cut.1 = start + width,
            _ => out.push((start, start + width)),
        }
    }
    out
}

fn gaps(fonts: &Fonts, kind: &str, text: &str, opts: &Options) -> Vec<(f32, f32)> {
    let dpr = opts.dpr;
    let html = match kind {
        "pre" => format!(
            r#"<div class="highlight highlight-text-md" dir="auto"><pre class="notranslate"><span class="pl-corl">{text}</span></pre></div>"#
        ),
        "h1" => format!(r#"<h1><a href="https://example.com/">{text}</a></h1>"#),
        "h4" => format!(r#"<h4><a href="https://example.com/">{text}</a></h4>"#),
        _ => format!(r#"<p><a href="https://example.com/">{text}</a></p>"#),
    };
    let thickness = if kind == "h1" { 4.0 } else { 2.0 };
    let list = render_markdown(fonts, &html, opts).unwrap().list;
    let cells = glyph_cells(&list.items, dpr);
    let line = |i: &Item| match i {
        Item::Fill { shape, .. } if (shape.rect.h * dpr).round() == thickness => Some(shape.rect),
        _ => None,
    };
    let below = list
        .items
        .iter()
        .filter_map(line)
        .find_map(|r| {
            let top = (r.y * dpr).round();
            cells
                .iter()
                .find(|&&(x, advance, _)| x < r.x + r.w && x + advance.max(1.0) > r.x)
                .map(|c| top - c.2)
        })
        .unwrap();
    let got = underlines(&list.items, &cells, dpr, (below, thickness), f32::INFINITY);
    assert_eq!(got.len(), 1, "{text}");
    let pieces = &got[0].pieces;
    let x0 = pieces[0].0;
    let end = match kind {
        "pre" => x0 + text.chars().count() as f32 * cells[0].1,
        _ => pieces.last().unwrap().1,
    };
    let starts = pieces[1..].iter().map(|p| p.0).chain([end]);
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (piece, next) in pieces.iter().zip(starts) {
        let [from, to] = [piece.1, next].map(|x| (x - x0) * dpr);
        match out.last_mut() {
            Some(gap) if gap.1.round() == from.round() => gap.1 = to,
            _ if from.round() < to.round() => out.push((from, to)),
            _ => {}
        }
    }
    if let Some(gap) = out.last_mut().filter(|gap| gap.1 == (end - x0) * dpr) {
        gap.1 = gap.1.ceil();
    }
    out
}

fn runs_of(holes: &Value) -> Vec<(i64, i64)> {
    let holes = holes.as_array().unwrap().iter();
    holes
        .map(|h| (h[0].as_i64().unwrap(), h[1].as_i64().unwrap()))
        .collect()
}

fn same_columns(gaps: &[(f32, f32)], chromium: &[(i64, i64)]) -> bool {
    let near = |edge: f32, px: i64| (edge - px as f32).abs() < 0.01;
    gaps.len() == chromium.len()
        && gaps
            .iter()
            .zip(chromium)
            .all(|(gap, c)| near(gap.0, c.0) && near(gap.1, c.0 + c.1))
}

#[test]
fn underlines_skip_ink_where_chromium_does() {
    let fonts = all_fonts();
    let measured: Value = common::json("tests/fixtures/github/skip-ink-exceptions.json");
    let opts = Options {
        dpr: measured["dpr"].as_f64().unwrap() as f32,
        origin: Origin::MarkdownEndpoint,
        ..Options::new(800.0, Theme::Light)
    };
    let mut wrong = Vec::new();
    for s in measured["samples"].as_array().unwrap() {
        let [kind, text] = ["kind", "text"].map(|k| s[k].as_str().unwrap());
        let drawn = gaps(&fonts, kind, text, &opts);
        let want = runs_of(&s["holes"]);
        if !same_columns(&drawn, &want) {
            wrong.push(format!("{text}: gaps {drawn:?}, Chromium {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn underlines_skip_ink_at_the_same_page_heights_as_in_chromium() {
    let fonts = all_fonts();
    let measured: Value = common::json("tests/fixtures/github/skip-ink-heights.json");
    let mut wrong = Vec::new();
    for case in measured["cases"].as_array().unwrap() {
        let [kind, text] = ["kind", "text"].map(|k| case[k].as_str().unwrap());
        for range in case["ranges"].as_array().unwrap() {
            let want = runs_of(&range["holes"]);
            let [from, to] = ["from", "to"].map(|k| range[k].as_u64().unwrap());
            for step in from..=to {
                let opts = Options {
                    dpr: 2.0,
                    page_y: step as f32 / 64.0,
                    origin: Origin::MarkdownEndpoint,
                    ..Options::new(800.0, Theme::Light)
                };
                let drawn = gaps(&fonts, kind, text, &opts);
                if !same_columns(&drawn, &want) {
                    wrong.push(format!(
                        "{kind} {text} at {step}/64 px: gaps {drawn:?}, Chromium {want:?}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn each_line_moves_the_skip_band_with_its_subpixel_top() {
    let fonts = all_fonts();
    let measured: Value = common::json("tests/fixtures/github/skip-ink-lines.json");
    let lines = measured["lines"].as_u64().unwrap() as usize;
    let mut wrong = Vec::new();
    for case in measured["cases"].as_array().unwrap() {
        let dpr = case["dpr"].as_f64().unwrap() as f32;
        let text = case["text"].as_str().unwrap();
        let kind = case["kind"].as_str().unwrap();
        let html = if kind == "pre" {
            let span = format!(r#"<span class="pl-corl">{text}</span>"#);
            format!(
                r#"<div class="highlight highlight-text-md" dir="auto"><pre class="notranslate">{}</pre></div>"#,
                vec![span; lines].join("\n")
            )
        } else {
            let link = format!(r#"<a href="https://example.com/">{text}</a>"#);
            format!("<h4>{}</h4><p>Below.</p>", vec![link; lines].join("<br>"))
        };
        let opts = Options {
            dpr,
            origin: Origin::MarkdownEndpoint,
            ..Options::new(800.0, Theme::Light)
        };
        let list = render_markdown(&fonts, &html, &opts).unwrap().list;
        let mut rows: Vec<(Rect, Rgba)> = Vec::new();
        let mut full = list.clone();
        full.items.retain(|i| match i {
            Item::Fill { shape, color } if shape.rect.h == 1.0 => {
                let r = shape.rect;
                match rows.iter_mut().find(|(row, _)| row.y == r.y) {
                    Some((row, _)) => {
                        let right = (row.x + row.w).max(r.x + r.w);
                        row.x = row.x.min(r.x);
                        row.w = right - row.x;
                    }
                    None => rows.push((r, *color)),
                }
                false
            }
            _ => true,
        });
        for &(rect, color) in &rows {
            full.items.push(Item::Fill {
                shape: Shape {
                    rect,
                    radii: Default::default(),
                },
                color,
            });
        }
        let limits = Limits::default();
        let on = rasterize(&fonts, &list, dpr, &limits).unwrap();
        let none = rasterize(&fonts, &full, dpr, &limits).unwrap();
        assert_eq!(rows.len(), lines, "{kind} at dpr {dpr}");
        for ((rect, _), want) in rows.iter().zip(case["lines"].as_array().unwrap()) {
            let left = (rect.x * dpr).round() as i64;
            let right = ((rect.x + rect.w) * dpr).round() as i64;
            let top = (rect.y * dpr).round() as u32;
            let runs = (top..top + dpr as u32)
                .map(|y| {
                    let mut runs: Vec<(i64, i64)> = Vec::new();
                    for x in left..right {
                        if on.pixel(x as u32, y) == none.pixel(x as u32, y) {
                            continue;
                        }
                        match runs.last_mut() {
                            Some(run) if run.0 + run.1 == x - left => run.1 += 1,
                            _ => runs.push((x - left, 1)),
                        }
                    }
                    runs
                })
                .max_by_key(|runs| runs.iter().map(|r| r.1).sum::<i64>())
                .unwrap();
            let chromium: Vec<(i64, i64)> = want["holes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| (h[0].as_i64().unwrap(), h[1].as_i64().unwrap()))
                .collect();
            let (got, chromium) = (cuts(&runs), cuts(&chromium));
            if got != chromium {
                wrong.push(format!(
                    "{kind} at dpr {dpr}, top {}: cuts {got:?}, Chromium {chromium:?}",
                    want["top"]
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_table_and_alert_fixtures_draw_every_element_without_loss() {
    let fonts = all_fonts();
    for key in ["f01-table", "t01-table-align", "f02-alert"] {
        let html = fixture(key)["bodyHtml"].as_str().unwrap().to_string();
        let out = render_markdown(&fonts, &html, &opts()).unwrap();
        let lost: Vec<_> = out
            .report
            .warnings
            .iter()
            .filter(|w| w.code.impact() == Impact::Loss)
            .collect();
        assert!(lost.is_empty(), "{key}: {lost:?}");
        for o in &out.outcomes {
            assert!(
                matches!(o.dispatch, Dispatch::Drawn | Dispatch::Consumed { .. })
                    && o.losses.is_empty(),
                "{key}: {o:?}"
            );
        }
    }
    let html = fixture("f02-alert")["bodyHtml"]
        .as_str()
        .unwrap()
        .to_string();
    let out = render_markdown(&fonts, &html, &opts()).unwrap();
    let svg = out
        .outcomes
        .iter()
        .find(|o| o.element == "svg.octicon")
        .unwrap();
    assert_eq!(
        svg.dispatch,
        Dispatch::Consumed {
            parent: "p.markdown-alert-title".to_string()
        }
    );
    assert!(out
        .list
        .items
        .iter()
        .any(|i| matches!(i, Item::Polygons { .. })));
}

#[test]
fn dispatch_and_review_are_independent_facts() {
    let fonts = all_fonts();
    let cases = [
        (
            r#"<p dir="auto"><a class="js-unreviewed-widget" href="/x">x</a></p>"#,
            "a",
            Dispatch::Drawn,
            vec![WarningCode::UnknownElement],
        ),
        (
            r#"<table><tbody><tr><td align="justify">x</td></tr></tbody></table>"#,
            "td",
            Dispatch::Drawn,
            vec![WarningCode::UnknownElement],
        ),
        (
            r#"<p dir="auto"><math-renderer class="js-inline-math" style="display: inline-block" data-run-id="1">$x$</math-renderer></p>"#,
            "math-renderer.js-inline-math",
            Dispatch::Fallback(WarningCode::UnsupportedElement),
            vec![],
        ),
        (
            r#"<details><summary>s</summary><p dir="auto"><math-renderer class="js-inline-math" style="display: inline-block" data-run-id="1">$x$</math-renderer> <x-widget>y</x-widget></p></details>"#,
            "x-widget",
            Dispatch::Hidden,
            vec![],
        ),
        (
            r#"<p dir="auto"><code class="notranslate">x</code></p>"#,
            "code",
            Dispatch::Drawn,
            vec![],
        ),
    ];
    for (html, element, dispatch, lost) in cases {
        let out = render_markdown(&fonts, html, &opts()).unwrap();
        let o = out.outcomes.iter().find(|o| o.element == element).unwrap();
        assert_eq!((&o.dispatch, &o.losses), (&dispatch, &lost), "{html}");
    }
}

#[test]
fn a_formula_is_known_where_github_puts_one() {
    let math = |kind: &str, display: &str| {
        format!(
            r#"<math-renderer class="js-{kind}-math" style="display: {display}" data-run-id="1">$x$</math-renderer>"#
        )
    };
    let (inline, display) = (math("inline", "inline-block"), math("display", "block"));
    let table = |cell: &str| format!("<table><tbody><tr>{cell}</tr></tbody></table>");
    let task = |body: &str| {
        format!(
            r#"<ul class="contains-task-list"><li class="task-list-item"><input type="checkbox" id="" disabled="" class="task-list-item-checkbox"> a {body}</li></ul>"#
        )
    };
    let within = |tag: &str| format!("<p dir=\"auto\">a <{tag}>{inline}</{tag}></p>");
    let mut bodies: Vec<String> = [
        "strong", "i", "del", "s", "strike", "ins", "sub", "sup", "kbd", "samp", "var", "span",
    ]
    .map(within)
    .to_vec();
    bodies.extend(["h1", "h2", "h3", "h4", "h5", "h6"].map(|h| format!("<{h}>{inline}</{h}>")));
    bodies.extend([
        format!("<ul><li>{inline}</li></ul>"),
        task(&inline),
        table(&format!("<th>{inline}</th><td>{inline}</td>")),
        format!("<details open=\"\"><summary>{inline}</summary>{inline}</details>"),
        display.clone(),
        format!("<p dir=\"auto\">{display}</p>"),
        format!("<ul><li>a\n{display}</li></ul>"),
        task(&display),
        format!("<blockquote>{display}</blockquote>"),
        format!(r#"<div dir="auto">{display}</div>"#),
        format!("<details open=\"\"><summary>a</summary>{display}</details>"),
        format!("<dl><dt>{display}</dt><dd>{display}</dd></dl>"),
    ]);
    for html in bodies {
        let warnings = warnings(&html);
        assert_eq!(
            coded(&warnings, WarningCode::UnknownElement),
            [""; 0],
            "{html}"
        );
        let lost = coded(&warnings, WarningCode::UnsupportedElement);
        assert_eq!(lost, ["math-renderer"], "{html}");
    }
}

#[test]
fn unreviewed_attributes_are_red_at_runtime_and_on_replay() {
    for html in [
        r#"<p style="display:none">x</p>"#,
        "<table><thead><tr><th scope=\"col\">a</th></tr></thead></table>",
        r#"<p dir="foo">x</p>"#,
        r#"<p dir="auto"><span dir="ltr">&#x0661;</span>-&#x0662;</p>"#,
        "<p><bdi>x</bdi></p>",
        r#"<table><tbody><tr><td style="text-align: right; color: red">x</td></tr></tbody></table>"#,
        r#"<table><tbody><tr><td style="text-align:right !important;text-align:left">x</td></tr></tbody></table>"#,
        r#"<table><tbody><tr><td align="justify" style="text-align:left">x</td></tr></tbody></table>"#,
        r#"<table><tbody><tr><td valign="baseline">x</td></tr></tbody></table>"#,
    ] {
        assert!(!unknown(html).is_empty(), "{html}");
        assert!(
            !red_on_replay(html, Root::Markdown, WarningCode::UnknownElement).is_empty(),
            "{html}"
        );
    }
    for key in ["f04-image", "f07-math-inline", "f08-math-block"] {
        let html = fixture(key)["bodyHtml"].as_str().unwrap().to_string();
        assert!(unknown(&html).is_empty(), "{key}: {:?}", unknown(&html));
    }
}

const RED_STACKS: [&str; 6] = [
    "pl-k pl-mb",
    "pl-mb pl-k",
    "pl-ii pl-k",
    "pl-k pl-ii",
    "pl-en pl-mh",
    "pl-sr pl-cce",
];

#[test]
fn lossy_token_stacks_are_red_in_every_code_path() {
    for stack in RED_STACKS.iter().copied().chain(["pl-newthing"]) {
        let flat = format!(r#"<span class="{stack}">tok</span>"#);
        let [row, suggested] = row_and_suggestion_warnings(&flat);
        assert!(!row.is_empty(), "diff row {stack}");
        assert!(!suggested.is_empty(), "suggestion row {stack}");
        assert!(
            !red_on_replay(&flat, Root::Row, WarningCode::UnknownElement).is_empty(),
            "{stack}"
        );
        let html = highlighted(&flat);
        assert!(!unknown(&html).is_empty(), "highlighter span {stack}");
        assert!(
            !red_on_replay(&html, Root::Markdown, WarningCode::UnknownElement).is_empty(),
            "{stack}"
        );
    }
    let nested = highlighted(r#"<span class="pl-k"><span class="pl-mb">tok</span></span>"#);
    assert!(!unknown(&nested).is_empty());
}

#[test]
fn reviewed_token_stacks_stay_clean_and_keep_their_look() {
    let fonts = all_fonts();
    let list = |spans: &str| {
        render_markdown(&fonts, &highlighted(spans), &opts())
            .unwrap()
            .list
    };
    for stack in [
        "pl-kos pl-mb",
        "pl-kos pl-ii",
        "pl-mb pl-kos",
        "pl-ii pl-kos",
        "pl-mh pl-en",
        "pl-s pl-cce",
        "pl-s pl-s1 pl-kos",
        "pl-s1 pl-kos",
        "pl-c1 pl-c1",
    ] {
        let flat = format!(r#"<span class="{stack}">tok</span>"#);
        assert_eq!(
            row_and_suggestion_warnings(&flat),
            [Vec::<String>::new(), Vec::new()],
            "{stack}"
        );
        assert!(unknown(&highlighted(&flat)).is_empty(), "{stack}");
        assert!(red_on_replay(&flat, Root::Row, WarningCode::UnknownElement).is_empty());
    }
    let span = |class: &str| format!(r#"<span class="{class}">tok</span>"#);
    assert_eq!(list(&span("pl-kos pl-mb")), list(&span("pl-mb")));
    assert_ne!(list(&span("pl-mb")), list(&span("pl-kos")));
    assert_eq!(list(&span("pl-kos pl-ii")), list(&span("pl-ii")));
    assert_ne!(list(&span("pl-ii")), list(&span("pl-kos")));
    assert_eq!(list(&span("pl-mb pl-kos")), list(&span("pl-mb")));
    assert_eq!(list(&span("pl-ii pl-kos")), list(&span("pl-ii")));
    assert_eq!(list(&span("pl-mh pl-en")), list(&span("pl-mh")));
    let repeated = markup::signatures(&span("pl-s pl-s pl-cce"), Root::Row, DEPTH).unwrap();
    let single = markup::signatures(&span("pl-s pl-cce"), Root::Row, DEPTH).unwrap();
    assert_eq!(repeated, single);
}

#[test]
fn a_token_without_a_color_keeps_the_color_around_it_in_diff_rows() {
    let fonts = all_fonts();
    for theme in [Theme::Light, Theme::Dark] {
        for (outer, plain) in [("pl-s", "pl-cce"), ("pl-c1", "pl-kos"), ("pl-mb", "pl-kos")] {
            let lists = |inner: &str| {
                let html =
                    format!(r#"<span class="{outer}">a<span class="{inner}">tok</span>b</span>"#);
                row_and_suggestion(&fonts, "src/lib.rs", &html, theme, 800.0).map(|(l, _)| l)
            };
            assert_eq!(lists(plain), lists(outer), "{plain} in {outer}");
            assert_ne!(lists(plain), lists("pl-k"), "{plain} in {outer}");
        }
    }
}

#[test]
fn a_block_that_resolves_right_to_left_is_red_and_others_stay_clean() {
    let arabic = "\u{0645}\u{0631}\u{062d}\u{0628}\u{0627}";
    let example: Value = serde_json::from_slice(
        &std::fs::read(root().join("examples/comment/resolved.json")).unwrap(),
    )
    .unwrap();
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    for html in [
        r#"<p dir="auto">An English paragraph.</p>"#.to_string(),
        format!(r#"<p dir="auto">Greetings in {arabic} and more.</p>"#),
        r#"<p dir="auto">1234 5678</p>"#.to_string(),
        format!("{arabic}!"),
        example["body"]["html"].as_str().unwrap().to_string(),
        fixture("f02-alert")["bodyHtml"]
            .as_str()
            .unwrap()
            .to_string(),
    ] {
        assert!(
            coded(&warnings(&html), WarningCode::RtlUnsupported).is_empty(),
            "{html}"
        );
        assert!(red_on_replay(&html, Root::Markdown, WarningCode::RtlUnsupported).is_empty());
        assert!(
            coded(
                &markup::check(&html, Root::Row, DEPTH).unwrap(),
                WarningCode::RtlUnsupported
            )
            .is_empty(),
            "{html}"
        );
    }
    for (html, elements) in [
        (format!(r#"<p dir="auto">{arabic} first</p>"#), vec!["p"]),
        (
            format!(r#"<p dir="auto"><strong>{arabic}</strong> first</p>"#),
            vec!["p"],
        ),
        (
            format!(r#"<p dir="auto"><bdi>English</bdi> {arabic}</p>"#),
            vec!["p"],
        ),
        (
            format!(r#"<blockquote dir="auto"><p dir="LTR">English</p>{arabic}</blockquote>"#),
            vec!["blockquote"],
        ),
        (alert(&format!(r#"<p dir="auto">{arabic}</p>"#)), vec!["p"]),
        (
            r#"<ul dir="rtl"><li><p dir="auto">1234</p></li></ul>"#.to_string(),
            vec!["li", "ul"],
        ),
        (
            format!(
                r#"<blockquote dir="auto"><p dir="auto">English first</p>{arabic}</blockquote>"#
            ),
            vec!["blockquote"],
        ),
    ] {
        let elements: Vec<String> = elements.into_iter().map(String::from).collect();
        assert_eq!(
            sorted(coded(&warnings(&html), WarningCode::RtlUnsupported)),
            elements,
            "{html}"
        );
        assert_eq!(
            sorted(coded(
                &markup::check(&html, Root::Markdown, DEPTH).unwrap(),
                WarningCode::RtlUnsupported
            )),
            elements,
            "{html}"
        );
        assert_eq!(
            sorted(red_on_replay(
                &html,
                Root::Markdown,
                WarningCode::RtlUnsupported
            )),
            elements,
            "{html}"
        );
    }
}

#[test]
fn the_last_text_align_declaration_wins_over_the_align_attribute() {
    let fonts = all_fonts();
    let cell = |attrs: &str| {
        let html = format!(
            "<table><tbody><tr><td>wide wide wide wide</td></tr><tr><td {attrs}>x</td></tr></tbody></table>"
        );
        render_markdown(&fonts, &html, &opts())
            .unwrap()
            .geometry
            .texts
    };
    let right = cell(r#"align="right""#);
    let left = cell(r#"align="left""#);
    assert_ne!(right, left);
    assert_eq!(cell(r#"style="text-align:left;text-align:right""#), right);
    assert_eq!(cell(r#"style="text-align:right;text-align:left""#), left);
    assert_eq!(cell(r#"align="left" style="text-align:right""#), right);
}

fn blob() -> String {
    let index: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/github/index.json")).unwrap(),
    )
    .unwrap();
    let mut found = Vec::new();
    collect(&index, &mut found);
    found
        .into_iter()
        .find(|h| {
            h.contains("js-suggested-changes-blob")
                && h.matches("<tr class=\"border-0\">").count() >= 2
        })
        .expect("a posted blob with two rows")
}

fn collect(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (k, x) in map {
                match x {
                    Value::String(s) if k == "body_html" => out.push(s.clone()),
                    _ => collect(x, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|x| collect(x, out)),
        _ => {}
    }
}

fn elements(html: &str) -> usize {
    markup::signatures(html, Root::Markdown, DEPTH)
        .unwrap()
        .len()
}

fn shape_red(html: &str) -> bool {
    unknown(html).iter().any(|e| e.ends_with("(shape)"))
        && red_on_replay(html, Root::Markdown, WarningCode::UnknownElement)
            .iter()
            .any(|e| e.ends_with("(shape)"))
}

#[test]
fn moved_children_of_a_consuming_parent_are_red_without_their_html() {
    let original = alert("");
    let swapped = original.replace(&format!("{OCTICON}Note"), &format!("Note{OCTICON}"));
    let spaced = original.replace(
        &format!(r#"dir="auto">{OCTICON}"#),
        &format!(r#"dir="auto"> {OCTICON}"#),
    );
    assert_eq!(elements(&swapped), elements(&original));
    assert!(unknown(&original).is_empty());
    assert!(unknown(&spaced).is_empty(), "{:?}", unknown(&spaced));
    assert!(shape_red(&swapped));

    let original = blob();
    let second = original
        .match_indices("<tr class=\"border-0\">")
        .nth(1)
        .unwrap()
        .0;
    let cell_start = second + original[second..].find("<td").unwrap();
    let cell_end = cell_start + original[cell_start..].find("</td>").unwrap() + "</td>".len();
    let cell = original[cell_start..cell_end].to_string();
    let mut moved = original.clone();
    moved.replace_range(cell_start..cell_end, "");
    let first_end = moved.find("</tr>").unwrap();
    moved.insert_str(first_end, &cell);
    let spaced = original.replacen(
        r#"<div class="js-apply-changes">"#,
        "<div class=\"js-apply-changes\">\n  ",
        1,
    );
    assert_eq!(elements(&moved), elements(&original));
    assert!(unknown(&original).is_empty(), "{:?}", unknown(&original));
    assert!(unknown(&spaced).is_empty());
    assert!(shape_red(&moved));
}

#[test]
fn a_new_visible_child_of_a_consuming_parent_is_red() {
    let copy = format!(
        r#"<div class="zeroclipboard-container"><clipboard-copy aria-label="Copy" class="ClipboardButton btn" value="x" role="button">{}</clipboard-copy>CHILD</div>"#,
        OCTICON.replace("octicon-info mr-2", "octicon-copy")
    );
    let wrapped = |child: &str| {
        format!(
            r#"<div class="highlight highlight-source-rust notranslate position-relative overflow-auto" dir="auto"><pre class="notranslate">x</pre>{}</div>"#,
            copy.replace("CHILD", child)
        )
    };
    assert!(
        unknown(&wrapped("")).is_empty(),
        "{:?}",
        unknown(&wrapped(""))
    );
    assert!(!unknown(&wrapped("<span>visible</span>")).is_empty());
    assert!(!unknown(&alert("").replace("Note</p>", "Note<em>x</em></p>")).is_empty());
    let mut square = alert("");
    let start = square.find(r#" d=""#).unwrap() + r#" d=""#.len();
    let end = start + square[start..].find('"').unwrap();
    square.replace_range(start..end, "M0 0H16V16H0Z");
    assert_eq!(unknown(&square), ["path[d]"], "{square}");
    assert_eq!(
        red_on_replay(&square, Root::Markdown, WarningCode::UnknownElement),
        ["path[d]"]
    );
    let blob = blob();
    let inside = blob.replacen(r#"<div class="f6"#, r#"<p>visible</p><div class="f6"#, 1);
    assert!(!unknown(&inside).is_empty());
}

#[test]
fn visible_text_that_the_blob_does_not_draw_is_red() {
    let attr = r#" data-line-number=""#;
    let numbered = |h: &str| {
        h.match_indices(attr)
            .any(|(i, _)| h[i + attr.len()..].starts_with(|c: char| c.is_ascii_digit()))
    };
    let index: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/github/index.json")).unwrap(),
    )
    .unwrap();
    let mut found = Vec::new();
    collect(&index, &mut found);
    let original = found
        .into_iter()
        .find(|h| h.contains("js-suggested-changes-blob") && numbered(h))
        .expect("a posted blob with a numbered cell");
    assert!(unknown(&original).is_empty(), "{:?}", unknown(&original));
    let start = original
        .match_indices(attr)
        .map(|(i, _)| i)
        .find(|&i| original[i + attr.len()..].starts_with(|c: char| c.is_ascii_digit()))
        .expect("a numbered cell");
    let end = start + attr.len() + original[start + attr.len()..].find('"').unwrap();
    let number = original[start + attr.len()..end].to_string();
    let closed = end + 1 + original[end + 1..].find("</td>").unwrap();
    let mut literal = original.clone();
    literal.replace_range(end + 1..closed, &format!(">{number}"));
    literal.replace_range(start..end + 1, "");
    let plural = original.replacen("Suggested change\n", "Suggested changes\n", 1);
    assert_ne!(plural, original);
    let spaced = original.replacen("Suggested change\n", "&nbsp;Suggested change\n", 1);
    for (name, html, element) in [
        ("number as text", literal, "td.blob-num(shape)"),
        ("plural label", plural, "div.flex-auto(shape)"),
        ("leading no-break space", spaced, "div.flex-auto(shape)"),
    ] {
        assert_eq!(unknown(&html), [element], "{name}");
        assert_eq!(
            red_on_replay(&html, Root::Markdown, WarningCode::UnknownElement),
            [element],
            "{name}"
        );
    }
}

#[test]
fn a_stored_shape_deeper_than_any_tree_is_red_on_replay() {
    let html = highlighted("x");
    let mut sig = markup::signatures(&html, Root::Markdown, DEPTH)
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    sig.shape = Some(format!("{}{}", "pre(".repeat(100_000), ")".repeat(100_000)));
    let stored: Signature = sig.to_string().parse().unwrap();
    assert_eq!(
        markup::decide(&stored)
            .losses
            .iter()
            .map(|w| w.element.as_str())
            .collect::<Vec<_>>(),
        ["div.highlight(shape)"]
    );
}

#[test]
fn a_tag_name_full_of_parentheses_stays_a_normal_result() {
    let html = format!(
        r#"<div class="highlight"><z{}>x</div>"#,
        "(".repeat(900_000)
    );
    let lost = unknown(&html);
    assert!(
        lost.contains(&"div.highlight(shape)".to_string()),
        "{lost:?}"
    );
    assert!(coded(
        &markup::check(&html, Root::Markdown, DEPTH).unwrap(),
        WarningCode::UnknownElement
    )
    .contains(&"div.highlight(shape)".to_string()));
}

#[test]
fn a_table_outside_the_pipe_table_shape_is_red() {
    assert!(unknown(TABLE).is_empty(), "{:?}", unknown(TABLE));
    for mutant in [
        TABLE.replace("</tbody>", "</tbody><tfoot><tr><td>5</td><td>6</td></tr></tfoot>"),
        TABLE.replace("<table>", "<table><caption>c</caption>"),
        TABLE.replace("<table>", "<table><colgroup><col></colgroup>"),
        "<table><tbody><tr><td>1</td><td>2</td></tr></tbody><thead><tr><th>a</th><th>b</th></tr></thead></table>".to_string(),
    ] {
        assert!(unknown(&mutant).contains(&"table(shape)".to_string()), "{mutant}: {:?}", unknown(&mutant));
        assert!(red_on_replay(&mutant, Root::Markdown, WarningCode::UnknownElement).contains(&"table(shape)".to_string()));
    }
}

#[test]
fn planted_unknown_markup_is_red_at_runtime() {
    for html in [
        r#"<p dir="auto"><span class="markdown-newthing">x</span></p>"#.to_string(),
        alert("").replace("markdown-alert-note", "markdown-alert-newkind"),
        r#"<pre data-newthing="x" class="notranslate"><code>x</code></pre>"#.to_string(),
        r#"<table><thead><tr><th style="text-align: justify">a</th></tr></thead></table>"#
            .to_string(),
        r#"<div class="markdown-newthing">x</div>"#.to_string(),
    ] {
        assert!(!unknown(&html).is_empty(), "{html}");
    }
    let [row, _] = row_and_suggestion_warnings(r#"<span class="pl-newthing">x</span>"#);
    assert!(!row.is_empty());
}

#[test]
fn an_image_draws_its_alt_text_and_reports_missing_media() {
    let html = r#"<p dir="auto"><a target="_blank" rel="noopener noreferrer nofollow" href="https://x.test/a.png"><img src="https://x.test/a.png" alt="octocat" style="max-width: 100%;"></a></p>"#;
    let out = render_markdown(&all_fonts(), html, &opts()).unwrap();
    assert!(out
        .geometry
        .texts
        .iter()
        .flat_map(|t| &t.lines)
        .any(|l| l.text.contains("octocat")));
    assert_eq!(
        coded(&out.report.warnings, WarningCode::MissingMedia),
        ["img"]
    );
    assert!(coded(&out.report.warnings, WarningCode::UnknownElement).is_empty());
    assert!(body_text(r#"<p><img alt="日本語"></p>"#, DEPTH).contains("日本語"));
}

fn html_fields(v: &Value, path: &str, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(map) => {
            for (k, x) in map {
                let here = format!("{path}/{k}");
                match x {
                    Value::String(s)
                        if ["bodyHtml", "markdownHtml", "body_html", "html"]
                            .contains(&k.as_str()) =>
                    {
                        out.push((here, s.clone()))
                    }
                    _ => html_fields(x, &here, out),
                }
            }
        }
        Value::Array(items) => {
            for x in items {
                html_fields(x, path, out);
            }
        }
        _ => {}
    }
}

fn json_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            json_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "json") {
            out.push(path);
        }
    }
}

#[test]
fn every_github_fixture_holds_only_reviewed_markup() {
    let fonts = all_fonts();
    let mut files = Vec::new();
    json_files(&root().join("tests/fixtures/github"), &mut files);
    files.sort();
    let mut checked = 0;
    let mut found = Vec::new();
    for file in files {
        let value: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let mut fields = Vec::new();
        html_fields(&value, "", &mut fields);
        for (path, html) in fields {
            checked += 1;
            let row = path.contains("/rows") || path.contains("/suggestions");
            let lost = if row {
                markup::check(&html, Root::Row, DEPTH).unwrap()
            } else {
                let origin = if path.ends_with("markdownHtml") {
                    Origin::MarkdownEndpoint
                } else {
                    Origin::Posted
                };
                let opts = Options {
                    origin,
                    ..Options::new(800.0, Theme::Light)
                };
                render_markdown_with(&fonts, &html, &opts, &[])
                    .unwrap()
                    .report
                    .warnings
            };
            for w in lost
                .into_iter()
                .filter(|w| w.code == WarningCode::UnknownElement)
            {
                found.push(format!("{}{path}: {}", file.display(), w.element));
            }
        }
    }
    assert!(checked > 1_000, "{checked} HTML fields");
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn corl_underlines_end_at_the_edge_of_an_overflowing_block() {
    let fonts = all_fonts();
    let measured: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/github/corl-underline.json")).unwrap(),
    )
    .unwrap();
    let dpr = 2.0;
    let out = render_markdown(
        &fonts,
        measured["cases"][0]["markdownHtml"].as_str().unwrap(),
        &Options {
            dpr,
            origin: Origin::MarkdownEndpoint,
            ..Options::new(390.0, Theme::Light)
        },
    )
    .unwrap();
    let underline = |item: &Item| {
        matches!(item, Item::Fill { shape, color } | Item::ClippedFill { shape, color, .. }
            if shape.rect.h == 1.0 && [color.r, color.g, color.b] == [10, 48, 105])
    };
    let mut bare = out.list.clone();
    bare.items.retain(|item| !underline(item));
    let limits = Limits::default();
    let drawn = rasterize(&fonts, &out.list, dpr, &limits).unwrap();
    let plain = rasterize(&fonts, &bare, dpr, &limits).unwrap();
    let blocks: Vec<Rect> = out
        .geometry
        .blocks
        .iter()
        .filter(|b| b.tag == "pre")
        .map(|b| b.rect)
        .collect();
    let overflowing = blocks.iter().filter(|block| {
        out.list.items.iter().any(|item| match item {
            Item::Fill { shape, .. } | Item::ClippedFill { shape, .. } if underline(item) => {
                shape.rect.y >= block.y && shape.rect.x + shape.rect.w > block.x + block.w
            }
            _ => false,
        })
    });
    let mut checked = 0;
    for block in overflowing {
        let rows = (block.y * dpr).round() as u32..((block.y + block.h) * dpr).round() as u32;
        let changed: Vec<u32> = rows
            .flat_map(|y| (0..drawn.width).map(move |x| (x, y)))
            .filter(|&(x, y)| drawn.pixel(x, y) != plain.pixel(x, y))
            .map(|(x, _)| x)
            .collect();
        assert_eq!(
            changed.iter().max().map(|x| x + 1),
            Some(((block.x + block.w) * dpr).round() as u32)
        );
        checked += 1;
    }
    assert!(checked > 0);
}

#[test]
fn metadata_that_github_draws_no_differently_adds_no_loss_and_no_ink() {
    let fonts = all_fonts();
    let measured: Value = serde_json::from_slice(
        &std::fs::read(root().join("tests/fixtures/github/harmless-markup.json")).unwrap(),
    )
    .unwrap();
    let mut failures = Vec::new();
    for case in measured["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        assert!(
            ["light", "dark"]
                .iter()
                .all(|t| case["github"][t]["samePixels"] == true),
            "{name}: GitHub draws the bare element differently"
        );
        let draw = |html: &str| render_markdown(&fonts, html, &opts()).unwrap();
        let (real, bare) = (
            draw(case["html"].as_str().unwrap()),
            draw(case["bare"].as_str().unwrap()),
        );
        let lost = coded(&real.report.warnings, WarningCode::UnknownElement);
        if !lost.is_empty() {
            failures.push(format!("{name}: unknown-element {lost:?}"));
        }
        if real.list != bare.list {
            failures.push(format!(
                "{name}: sosie draws it differently from {}",
                case["bareIs"]
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn a_code_block_with_a_language_and_no_colours_adds_no_loss() {
    for lang in ["rust", "log", "nolang"] {
        let html = format!(
            r#"<pre lang="{lang}" class="notranslate"><code class="notranslate">a</code></pre>"#
        );
        assert_eq!(unknown(&html), Vec::<String>::new(), "{lang}");
    }
}

#[test]
fn a_mermaid_diagram_stays_a_loss() {
    let html = r#"<section class="js-render-needs-enrichment render-needs-enrichment position-relative" data-type="mermaid" aria-label="mermaid rendered output container">
  <div class="js-render-enrichment-target" dir="auto">
    <div class="render-plaintext-hidden" dir="auto">
      <pre lang="mermaid" aria-label="Raw mermaid code" class="notranslate">graph TD
</pre>
    </div>
  </div>
</section>"#;
    assert_eq!(
        unknown(html),
        [
            "div.js-render-enrichment-target",
            "div.render-plaintext-hidden",
            "pre[aria-label]",
            "section.js-render-needs-enrichment",
        ]
    );
}

#[test]
fn a_plain_span_gives_only_inline_content_the_parent_around_it() {
    for (html, elements) in [
        (
            r#"<p><span><span><a href="https://example.com/">a</a></span> <strong>b</strong></span></p>"#,
            vec![],
        ),
        (
            r#"<p><span><span class="issue-keyword">Fixes</span> a bug</span></p>"#,
            vec![],
        ),
        ("<div><span>a</span> b</div>", vec![]),
        (
            r#"<ul class="contains-task-list"><li class="task-list-item"><span><input type="checkbox" class="task-list-item-checkbox" disabled=""></span> a</li></ul>"#,
            vec![
                "input.task-list-item-checkbox in span",
                "li.task-list-item(shape)",
            ],
        ),
        (
            r#"<p><code><span><a href="https://example.com/">a</a></span></code></p>"#,
            vec!["a in code"],
        ),
        (
            r#"<p><span class="border">a</span></p>"#,
            vec!["span.border"],
        ),
        (
            r#"<p><code>#fff<span class="ml-1 border circle" style="background-color: url(a); height: 8px; width: 8px"></span></code></p>"#,
            vec!["span.circle[style]"],
        ),
    ] {
        assert_eq!(unknown(html), elements, "{html}");
    }
}

#[test]
fn a_block_in_inline_elements_has_the_block_around_them_as_its_parent() {
    let heading = r#"<h1 dir="auto">a</h1>"#;
    for (html, elements) in [
        ("<span><p>a</p></span>".to_string(), vec![]),
        (
            "<ul><li><em><del><hr></del></em></li></ul>".to_string(),
            vec![],
        ),
        ("<h2><em><p>a</p></em></h2>".to_string(), vec!["p in em"]),
        ("<em><li>a</li></em>".to_string(), vec!["li in em"]),
        (
            format!(
                r#"<div class="markdown-heading"><a href="https://example.com/">{heading}</a></div>"#
            ),
            vec![],
        ),
        (
            format!(
                r#"<div class="markdown-heading"><a href="https://example.com/">b</a>{heading}</div>"#
            ),
            vec!["a in div.markdown-heading"],
        ),
    ] {
        assert_eq!(unknown(&html), elements, "{html}");
    }
}

#[test]
fn metadata_outside_the_measured_values_stays_a_loss() {
    for (html, element) in [
        (
            r#"<p><a href="https://example.com/" rel="ugc">a</a></p>"#,
            "a[rel]",
        ),
        (
            r#"<p><a href="https://example.com/" data-hovercard-type="team">a</a></p>"#,
            "a[data-hovercard-type]",
        ),
        (
            r#"<div class="highlight highlight-other notranslate position-relative overflow-auto"><pre class="notranslate">a</pre></div>"#,
            "div.highlight.highlight-other",
        ),
        (
            r#"<div class="highlight highlight-source- notranslate"><pre class="notranslate">a</pre></div>"#,
            "div.highlight.highlight-source-",
        ),
        (
            r#"<p class="highlight-source-js">a</p>"#,
            "p.highlight-source-js",
        ),
        (
            r#"<table align="left"><tbody><tr><td>a</td></tr></tbody></table>"#,
            "table[align]",
        ),
        (
            r#"<p><code dir="rtl" class="notranslate">a</code></p>"#,
            "code[dir]",
        ),
        (r#"<div type="button"><p>a</p></div>"#, "div[type]"),
    ] {
        assert_eq!(unknown(html), [element], "{html}");
    }
}

#[test]
fn a_code_block_of_every_github_language_has_no_warning() {
    let recorded = common::json::<Value>("tests/fixtures/github/code-languages.json");
    let classes = recorded["classes"].as_array().unwrap();
    assert_eq!(classes.len(), 693);
    for class in classes {
        let class = class.as_str().unwrap();
        let html = format!(
            r#"<div class="highlight {class} notranslate position-relative overflow-auto" dir="auto"><pre class="notranslate"><span class="pl-k">x</span></pre></div>"#
        );
        assert_eq!(warnings_without_packs(&html), [], "{class}");
    }
}

fn warnings_without_packs(html: &str) -> Vec<Warning> {
    render_markdown(&Fonts::new(), html, &opts())
        .unwrap()
        .report
        .warnings
}

#[test]
fn characters_github_draws_and_sosie_draws_as_boxes_are_a_loss_by_script() {
    let measured = common::json::<Value>("tests/fixtures/github/notdef.json");
    let primary = measured["primary"].as_str().unwrap();
    let notdef_box = &measured["box"];
    for s in measured["samples"].as_array().unwrap() {
        let text = s["text"].as_str().unwrap();
        let faces = s["macos"].as_array().unwrap();
        let github_boxes = faces
            .iter()
            .all(|f| f.as_str().unwrap().starts_with(primary))
            && s["macosInk"] == notdef_box["ink"]
            && s["macosWidth"] == notdef_box["width"];
        let n = text.chars().count();
        let want: Vec<String> = match s["script"].as_str() {
            Some(script) if !github_boxes => {
                vec![format!(
                    "{script}, {n} character{}",
                    if n == 1 { "" } else { "s" }
                )]
            }
            _ => Vec::new(),
        };
        let found = warnings_without_packs(&format!("<p>{text}</p>"));
        assert_eq!(
            coded(&found, WarningCode::GlyphMissing),
            want,
            "{}: Chrome on macOS draws it with {faces:?}",
            s["id"]
        );
    }
}

#[test]
fn symbols_are_no_loss_in_prose_and_code_when_a_core_face_has_them() {
    let missing = |html| coded(&warnings_without_packs(html), WarningCode::GlyphMissing);
    let drawn = "<p>⬡ open ⬢ done ⌖ ~5 AIC ⊞ 18.6K ◷</p><p><code>❯ ➜ ⨯ ✗ ⋮</code></p>";
    assert_eq!(missing(drawn), Vec::<String>::new());
    assert_eq!(missing("<p>⌖ ⌃ ⊞</p>"), ["Common, 1 character"]);
}

#[test]
fn text_keycaps_draw_and_report_the_missing_mark_beside_an_emoji_keycap() {
    let fonts = all_fonts();
    let render = |text| {
        let html = format!("<p>{text} 1️⃣</p>");
        let out = render_markdown(&fonts, &html, &opts()).unwrap();
        let pixels = rasterize(&fonts, &out.list, 2.0, &Limits::default()).unwrap();
        (
            pixels.rgba,
            coded(&out.report.warnings, WarningCode::GlyphMissing),
        )
    };
    let (reference, _) = render("1\u{378}");
    for text in ["1\u{20e3}", "1\u{fe0e}\u{20e3}"] {
        let (pixels, missing) = render(text);
        assert!(pixels == reference, "{text:?}");
        assert_eq!(missing, ["Inherited, 1 character"]);
    }
    let (emoji, missing) = render("1️⃣");
    assert!(emoji != reference);
    assert!(missing.is_empty());
}

#[test]
fn equivalent_accents_draw_the_same_georgian_and_han_characters() {
    let fonts = all_fonts();
    let opts = opts();
    let draw = |text: &str| {
        let out = render_markdown(&fonts, &format!("<p>{text}</p>"), &opts).unwrap();
        let missing = coded(&out.report.warnings, WarningCode::GlyphMissing);
        assert!(missing.is_empty(), "{text:?}: {missing:?}");
        rasterize(&fonts, &out.list, opts.dpr, &opts.limits).unwrap()
    };
    for (input, control) in [
        ("ა\u{341}", "ა\u{301}"),
        ("ა\u{344}", "ა\u{308}\u{301}"),
        ("漢\u{340}", "漢\u{300}"),
        ("漢\u{341}", "漢\u{301}"),
    ] {
        assert!(draw(input) == draw(control), "{input:?}");
    }
}

#[test]
fn an_acute_cluster_reports_the_character_that_draws_as_a_box() {
    let losses = |html| coded(&warnings(html), WarningCode::GlyphMissing);
    assert_eq!(losses("<p>ក\u{301}</p>"), ["Khmer, 1 character"]);
    assert_eq!(losses("<p>a\u{1ace}</p>"), ["Inherited, 1 character"]);
    assert!(losses("<p>ა\u{301}</p>").is_empty());
}

#[test]
fn a_box_that_a_code_block_scrolls_out_of_view_is_no_loss() {
    let line = "a".repeat(120);
    let hidden = warnings_without_packs(&format!("<pre>{line}ก</pre>"));
    assert_eq!(
        coded(&hidden, WarningCode::GlyphMissing),
        Vec::<String>::new()
    );
    assert!(!coded(&hidden, WarningCode::OverflowClipped).is_empty());
    let shown = warnings_without_packs(&format!("<pre>ก{line}</pre>"));
    assert_eq!(
        coded(&shown, WarningCode::GlyphMissing),
        ["Thai, 1 character"]
    );
}

#[test]
fn a_missing_emoji_draws_the_primary_box_without_replacing_its_neighbors() {
    let fonts = all_fonts();
    let opts = opts();
    for tag in ["p", "pre"] {
        let draw = |text: &str| {
            let html = format!("<{tag}>{text}X</{tag}>");
            let out = render_markdown(&fonts, &html, &opts).unwrap();
            let pixels = rasterize(&fonts, &out.list, opts.dpr, &opts.limits).unwrap();
            (
                pixels,
                coded(&out.report.warnings, WarningCode::GlyphMissing),
            )
        };
        for (input, control) in [
            ("&#x1FAEA;", "&#x0378;"),
            ("🙂\u{200d}🫪", "🙂&#x0378;"),
            ("🫪\u{200d}🙂", "&#x0378;🙂"),
            ("👩‍💻\u{200d}🫪", "👩‍💻&#x0378;"),
        ] {
            let (pixels, missing) = draw(input);
            assert!(pixels == draw(control).0, "{tag}: {input}");
            assert_eq!(missing, ["Common, 1 character"], "{tag}: {input}");
        }
    }
}

fn emoji_row() -> impl Fn(&str) -> (Pixmap, Vec<Warning>) {
    let fonts = all_fonts();
    let opts = opts();
    move |body| {
        let html = format!(r#"<p dir="auto">Result {body} after</p>"#);
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        let pixels = rasterize(&fonts, &out.list, opts.dpr, &opts.limits).unwrap();
        (pixels, out.report.warnings)
    }
}

#[test]
fn an_emoji_joiner_keeps_inline_code_on_its_own_side_of_the_boundary() {
    let draw = emoji_row();
    for emoji in ["🫪", "🙂"] {
        for joined in [
            format!("🙂\u{200d}<code class=\"notranslate\">{emoji}</code>"),
            format!("<code>🙂\u{200d}</code>{emoji}"),
            format!("<code>{emoji}</code>\u{200d}🙂"),
        ] {
            let (pixels, warnings) = draw(&joined);
            let (separate, _) = draw(&joined.replace('\u{200d}', ""));
            assert!(pixels == separate, "{joined}");
            let expected = (emoji == "🫪").then_some("Common, 1 character");
            assert_eq!(
                coded(&warnings, WarningCode::GlyphMissing),
                expected.as_slice(),
                "{joined}"
            );
        }
    }
}

#[test]
fn a_link_inside_an_emoji_ligature_has_no_underline_of_its_own() {
    let draw = emoji_row();
    let link = r#"<a href="https://example.com" rel="nofollow">💻</a>"#;
    assert!(draw(&format!("👩\u{200d}{link}")) == draw("👩‍💻"));
    assert!(draw(&format!("👩{link}")).0 != draw("👩💻").0);
    assert!(draw("👩\u{200d}<strong>💻</strong>") == draw("👩<strong>💻</strong>"));
}

#[test]
fn a_code_span_around_only_the_joiner_keeps_its_background_and_padding() {
    let draw = emoji_row();
    let joined = draw("👩<code>\u{200d}</code>💻");
    assert!(joined == draw("👩<code>\u{200b}</code>💻"));
    assert!(joined.0 != draw("👩💻").0);
}

#[test]
fn a_missing_mark_counts_only_when_its_own_emoji_has_visible_ink() {
    let fonts = all_fonts();
    let prefix = "a".repeat(50);
    for (previous, edge) in [("", 387), ("🚲", 402)] {
        let mut seen = [false; 2];
        for width in (edge..edge + 10).map(|w| w as f32) {
            let opts = Options::new(width, Theme::Light);
            let draw = |end: &str| {
                let html = format!("<pre>{prefix}{previous}{end}</pre>");
                render_markdown(&fonts, &html, &opts).unwrap()
            };
            let marked = draw("🚲&#x20D0;");
            let pixels = |list| rasterize(&fonts, list, opts.dpr, &opts.limits).unwrap();
            let visible = pixels(&marked.list) != pixels(&draw("🚲").list);
            seen[usize::from(visible)] = true;
            let expected: &[&str] = if visible {
                &["Inherited, 1 character"]
            } else {
                &[]
            };
            assert_eq!(
                coded(&marked.report.warnings, WarningCode::GlyphMissing),
                expected,
                "{width}"
            );
        }
        assert_eq!(seen, [true; 2], "{previous:?}");
    }
}

#[test]
fn a_missing_cjk_pack_is_a_loss_only_where_the_box_has_ink() {
    let fonts = Fonts::new();
    let packed = all_fonts();
    let line = "a".repeat(50);
    let html = format!("<pre>{line}中{line}</pre>");
    let control = format!("<pre>{line} {line}</pre>");
    for dpr in [1.0, 2.0] {
        let opts = Options {
            dpr,
            ..Options::new(373.25, Theme::Light)
        };
        let draw = |fonts, html: &str| render_markdown(fonts, html, &opts).unwrap();
        let out = draw(&fonts, &html);
        let pixels = |list| rasterize(&fonts, list, dpr, &opts.limits).unwrap();
        let visible = pixels(&out.list) != pixels(&draw(&fonts, &control).list);
        assert_eq!(visible, dpr == 2.0);
        let expected: &[&str] = if visible { &["Han, 1 character"] } else { &[] };
        assert_eq!(
            coded(&out.report.warnings, WarningCode::GlyphMissing),
            expected
        );
        let loaded = draw(&packed, &html);
        assert!(coded(&loaded.report.warnings, WarningCode::GlyphMissing).is_empty());
    }
}

fn thread_boxes(row: &str, body: &str) -> Vec<String> {
    let at = Instant::parse("2026-12-02T12:00:00Z").unwrap();
    let author = Person {
        login: "octo",
        avatar: None,
        badges: &[],
    };
    let rows = [sosie_core::github::DiffRow {
        kind: RowKind::Context,
        left: Some(1),
        right: Some(1),
        html: row.to_string(),
    }];
    let thread = Thread {
        reactions: Default::default(),
        path: "src/example.rs",
        rows: &rows,
        range: None,
        label: None,
        collapsed: false,
        body_html: body,
        suggestions: &[],
        replies: &[],
        edited: false,
    };
    let out = render_thread(&Fonts::new(), &author, at, at, &thread, &opts()).unwrap();
    coded(&out.report.warnings, WarningCode::GlyphMissing)
}

#[test]
fn a_thread_counts_its_boxes_once_across_rows_and_body() {
    assert_eq!(
        thread_boxes("ภาษาไทย", "<p>ภาษาไทย ไทย</p>"),
        ["Thai, 17 characters"]
    );
    let row = format!("{}ก", "a".repeat(120));
    assert_eq!(thread_boxes(&row, "<p>Body</p>"), Vec::<String>::new());
    let body = format!("<pre>{}ก้</pre>", "a".repeat(42));
    assert_eq!(thread_boxes("ก", &body), ["Thai, 1 character"]);
}
