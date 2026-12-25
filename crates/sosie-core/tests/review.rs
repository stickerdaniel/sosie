mod common;

use common::{all_fonts, json};
use serde_json::Value;
use sosie_core::github::code::{posted_suggestions, RowKind};

use sosie_core::github::review::{
    render_review, render_thread, DiffRow, Event, Person, Reply, Review, Thread, ThreadLabel,
    VERIFIED_THREADS,
};
use sosie_core::github::{Instant, Options, Origin, Report, Role};
use sosie_core::{rasterize, Item, Limits, Radii, Theme};

const DEPTH: usize = 128;
const MARK_RADIUS: f32 = 0.2 * 12.0;

fn rows() -> Vec<DiffRow> {
    let long = format!("    let total = {};", "items.len() + ".repeat(30));
    vec![
        DiffRow {
            kind: RowKind::Context,
            left: Some(7),
            right: Some(7),
            html: "<span class=\"pl-k\">fn</span> main() {".to_string(),
        },
        DiffRow {
            kind: RowKind::Deletion,
            left: Some(8),
            right: None,
            html: "    let <span class=\"x\">a</span> = 1;".to_string(),
        },
        DiffRow {
            kind: RowKind::Addition,
            left: None,
            right: Some(8),
            html: long,
        },
    ]
}

fn person(badges: &[String]) -> Person<'_> {
    Person {
        login: "stickerdaniel",
        avatar: None,
        badges,
    }
}

fn at(s: &str) -> Instant {
    Instant::parse(s).unwrap()
}

fn review<'a>(threads: &'a [Thread<'a>], badges: &'a [String], event: Event) -> Review<'a> {
    Review {
        reactions: Default::default(),
        event,
        reviewer_is_author: true,
        author: person(badges),
        created_at: at("2026-12-01T12:00:00Z"),
        now: at("2026-12-02T12:00:00Z"),
        body_html: Some("<p>Review summary.</p>"),
        threads,
        edited: false,
    }
}

fn codes(warnings: &[sosie_core::github::Warning]) -> Vec<&str> {
    warnings.iter().map(|w| w.code.as_str()).collect()
}

#[test]
fn a_review_above_the_verified_size_draws_every_thread_and_says_so() {
    let fonts = all_fonts();
    let rows = rows();
    let badges = vec!["Owner".to_string(), "Author".to_string()];
    let thread = Thread {
        reactions: Default::default(),
        path: "src/main.rs",
        rows: &rows,
        range: None,
        label: None,
        collapsed: false,
        body_html: "<p>Short.</p>",
        suggestions: &[],
        replies: &[],
        edited: false,
    };
    for n in [VERIFIED_THREADS, VERIFIED_THREADS + 1] {
        let threads = vec![thread.clone(); n];
        let out = render_review(
            &fonts,
            &review(&threads, &badges, Event::Comment),
            &Options::new(800.0, Theme::Light),
        )
        .unwrap();
        assert_eq!(out.geometry.threads.len(), n);
        let flagged = codes(&out.report.warnings).contains(&"review-size-unverified");
        assert_eq!(flagged, n > VERIFIED_THREADS, "{n} threads");
        let bottoms: Vec<f32> = out
            .geometry
            .threads
            .iter()
            .map(|t| t.rect.y + t.rect.h)
            .collect();
        assert!(bottoms.windows(2).all(|w| w[0] < w[1]));
        assert!(out.report.height >= *bottoms.last().unwrap());
    }
}

#[test]
fn code_rows_keep_one_line_prose_rows_wrap_and_other_summaries_are_derived() {
    let fonts = all_fonts();
    let rows = rows();
    let badges = Vec::new();
    let threads = [
        Thread {
            reactions: Default::default(),
            path: "src/main.rs",
            rows: &rows,
            range: None,
            label: None,
            collapsed: false,
            body_html: "<p>Short.</p>",
            suggestions: &[],
            replies: &[],
            edited: false,
        },
        Thread {
            reactions: Default::default(),
            path: "docs/notes.md",
            rows: &rows,
            range: None,
            label: None,
            collapsed: false,
            body_html: "<p>Short.</p>",
            suggestions: &[],
            replies: &[],
            edited: false,
        },
    ];
    for (event, derived) in [
        (Event::Comment, false),
        (Event::Approve, true),
        (Event::RequestChanges, true),
    ] {
        for width in [390.0, 800.0] {
            let out = render_review(
                &fonts,
                &review(&threads, &badges, event),
                &Options::new(width, Theme::Dark),
            )
            .unwrap();
            let [code, prose] = &out.geometry.threads[..] else {
                panic!("two threads expected")
            };
            assert!(code.rows.iter().all(|r| r.h == 20.0), "{:?}", code.rows);
            assert_eq!(prose.rows[0].h, 20.0);
            assert!(prose.rows[2].h >= 40.0, "{:?}", prose.rows);
            assert!(code.rect.x + code.rect.w <= out.report.width);
            assert_eq!(
                codes(&out.report.warnings).contains(&"review-summary-derived"),
                derived
            );
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SoftWrapCapture {
    page: String,
    path: String,
    soft_wrap: bool,
}

#[derive(serde::Deserialize)]
struct SoftWrapCaptures {
    threads: Vec<SoftWrapCapture>,
}

#[test]
fn diff_rows_wrap_on_exactly_the_files_github_soft_wraps() {
    let fonts = all_fonts();
    let rows = rows();
    let badges = Vec::new();
    let captures: SoftWrapCaptures = json("tests/fixtures/github/soft-wrap.json");
    let wrong: Vec<String> = captures
        .threads
        .iter()
        .filter(|c| {
            let thread = Thread {
                reactions: Default::default(),
                path: &c.path,
                rows: &rows,
                range: None,
                label: None,
                collapsed: false,
                body_html: "<p>Short.</p>",
                suggestions: &[],
                replies: &[],
                edited: false,
            };
            let out = render_thread(
                &fonts,
                &person(&badges),
                at("2026-12-01T12:00:00Z"),
                at("2026-12-02T12:00:00Z"),
                &thread,
                &Options::new(800.0, Theme::Light),
            )
            .unwrap();
            (out.geometry.threads[0].rows[2].h > 20.0) != c.soft_wrap
        })
        .map(|c| format!("{} {} soft-wrap={}", c.page, c.path, c.soft_wrap))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_posted_body_and_an_endpoint_body_draw_one_suggestion_alike() {
    let fonts = all_fonts();
    let fixture: Value = json("tests/fixtures/github/review/r1-one-line.json");
    let posted = fixture["comment"]["body_html"].as_str().unwrap();
    let endpoint = fixture["markdownHtml"].as_str().unwrap();
    let suggestions = posted_suggestions(posted, DEPTH).unwrap();
    assert_eq!(suggestions.len(), 1);
    let badges = Vec::new();
    let mut heights = Vec::new();
    for (html, origin, given) in [
        (posted, Origin::Posted, &[][..]),
        (endpoint, Origin::MarkdownEndpoint, &suggestions[..]),
    ] {
        let thread = Thread {
            reactions: Default::default(),
            path: "src/parser.rs",
            rows: &[],
            range: None,
            label: None,
            collapsed: false,
            body_html: html,
            suggestions: given,
            replies: &[],
            edited: false,
        };
        let out = render_thread(
            &fonts,
            &person(&badges),
            at("2026-12-01T12:00:00Z"),
            at("2026-12-02T12:00:00Z"),
            &thread,
            &Options {
                origin,
                ..Options::new(390.0, Theme::Light)
            },
        )
        .unwrap();
        let boxes = out.geometry.threads[0]
            .markdown
            .blocks
            .iter()
            .filter(|b| b.tag == "suggestion")
            .count();
        assert_eq!(boxes, 1, "{origin:?}");
        assert!(!codes(&out.report.warnings).contains(&"suggestion-unresolved"));
        heights.push(out.report.height);
    }
    assert!((heights[0] - heights[1]).abs() <= 1.0, "{heights:?}");
}

#[test]
fn touching_word_marks_draw_one_box() {
    let fonts = all_fonts();
    let row = DiffRow {
        kind: RowKind::Addition,
        left: None,
        right: Some(18),
        html: "        total <span class=\"x\">= total</span><span class=\"pl-kos x\">.</span><span class=\"pl-en x\">saturating_add</span><span class=\"pl-kos x\">(</span>1);".to_string(),
    };
    let thread = Thread {
        reactions: Default::default(),
        path: "src/parser.rs",
        rows: std::slice::from_ref(&row),
        range: None,
        label: None,
        collapsed: false,
        body_html: "<p>One box.</p>",
        suggestions: &[],
        replies: &[],
        edited: false,
    };
    let badges = Vec::new();
    let out = render_thread(
        &fonts,
        &person(&badges),
        at("2026-12-01T12:00:00Z"),
        at("2026-12-02T12:00:00Z"),
        &thread,
        &Options::new(1200.0, Theme::Light),
    )
    .unwrap();
    let marks: Vec<(f32, f32)> = out
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Fill { shape, .. } if shape.radii == Radii::all(MARK_RADIUS) => {
                Some((shape.rect.x, shape.rect.w))
            }
            _ => None,
        })
        .collect();
    assert_eq!(marks.len(), 1, "{marks:?}");
}

#[test]
fn a_marked_trailing_space_ends_inside_the_suggestion() {
    let fonts = all_fonts();
    let fixture: Value = json("tests/fixtures/github/review/r3-no-newline.json");
    let posted = fixture["comment"]["body_html"].as_str().unwrap();
    let mark = "<span class=\"x x-first x-last\">signed</span>.";
    let draw = |spaces: usize| {
        let long = format!(
            "<span class=\"x x-first x-last\">signed{}</span>",
            " ".repeat(spaces)
        );
        assert!(posted.contains(mark));
        let html = posted.replace(mark, &long);
        let out = render_thread(
            &fonts,
            &person(&[]),
            at("2026-12-01T12:00:00Z"),
            at("2026-12-02T12:00:00Z"),
            &thread_of("docs/notes.md", &[], &html),
            &Options::new(390.0, Theme::Light),
        )
        .unwrap();
        let thread = &out.geometry.threads[0];
        let blocks = &thread.markdown.blocks;
        let table = blocks.iter().find(|b| b.tag == "suggestion").unwrap().rect;
        let pixels = rasterize(&fonts, &out.list, 1.0, &Limits::default()).unwrap();
        ((thread.body.x + table.x + table.w) as usize, pixels)
    };
    let (right, short) = draw(0);
    let (_, long) = draw(60);
    let differing: Vec<usize> = short
        .rgba
        .chunks(4)
        .zip(long.rgba.chunks(4))
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| i % short.width as usize)
        .collect();
    let last_inside_the_border = right - 2;
    assert_eq!(differing.iter().max(), Some(&last_inside_the_border));
}

fn thread_of<'a>(path: &'a str, rows: &'a [DiffRow], body_html: &'a str) -> Thread<'a> {
    Thread {
        reactions: Default::default(),
        path,
        rows,
        range: None,
        label: None,
        collapsed: false,
        body_html,
        suggestions: &[],
        replies: &[],
        edited: false,
    }
}

fn render_one(thread: &Thread<'_>, opts: &Options) -> Result<Report, String> {
    render_thread(
        &all_fonts(),
        &person(&[]),
        at("2026-12-01T12:00:00Z"),
        at("2026-12-02T12:00:00Z"),
        thread,
        opts,
    )
    .map(|r| r.report)
    .map_err(|e| e.code().to_string())
}

#[test]
fn code_rows_nested_past_the_limit_fail_by_name() {
    let deep = format!(
        "{}X{}",
        "<span>".repeat(DEPTH + 1),
        "</span>".repeat(DEPTH + 1)
    );
    for kind in [RowKind::Context, RowKind::Hunk] {
        let rows = vec![DiffRow {
            kind,
            left: Some(1),
            right: Some(1),
            html: deep.clone(),
        }];
        let thread = thread_of("src/main.rs", &rows, "<p>Short.</p>");
        let got = render_one(&thread, &Options::new(800.0, Theme::Light));
        assert_eq!(got.err().as_deref(), Some("nesting-too-deep"), "{kind:?}");
    }
}

#[test]
fn the_html_limit_holds_per_field() {
    let fonts = all_fonts();
    let rows = rows();
    let max = Options::new(800.0, Theme::Light).limits.max_html_bytes;
    let body = |n: usize| format!("<p>Short.</p><!--{}-->", "x".repeat(n));
    let under = body(max * 6 / 10);
    let threads = [
        thread_of("src/main.rs", &rows, &under),
        thread_of("src/lib.rs", &rows, &under),
    ];
    let both = render_review(
        &fonts,
        &review(&threads, &[], Event::Comment),
        &Options::new(800.0, Theme::Light),
    );
    assert!(both.is_ok(), "{:?}", both.err().map(|e| e.code()));
    let over = body(max);
    let thread = thread_of("src/main.rs", &rows, &over);
    let got = render_one(&thread, &Options::new(800.0, Theme::Light));
    assert_eq!(got.err().as_deref(), Some("html-too-large"));
}

#[test]
fn a_long_range_of_short_rows_renders_when_its_output_fits() {
    let rows: Vec<DiffRow> = (1..=600)
        .map(|n| DiffRow {
            kind: RowKind::Context,
            left: Some(n),
            right: Some(n),
            html: "x".to_string(),
        })
        .collect();
    let thread = thread_of("src/main.rs", &rows, "<p>Short.</p>");
    let mut opts = Options::new(800.0, Theme::Light);
    opts.dpr = 2.0;
    let out = render_one(&thread, &opts).unwrap();
    assert!(out.height > 600.0 * 20.0);
}

#[test]
fn clipped_code_rows_count_in_the_report() {
    let rows = rows();
    for (path, clipped) in [("src/main.rs", 1), ("docs/notes.md", 0)] {
        let thread = thread_of(path, &rows, "<p>Short.</p>");
        let out = render_one(&thread, &Options::new(390.0, Theme::Light)).unwrap();
        assert_eq!(out.clipped_lines, clipped, "{path}");
    }
}

#[test]
fn an_explicit_suggestion_row_has_its_own_html_limit() {
    use sosie_core::github::code::{CodeRow, Suggestion};
    use sosie_core::github::markdown::render_markdown_with;
    let mut opts = Options::new(800.0, Theme::Light);
    opts.origin = Origin::MarkdownEndpoint;
    let suggestion = |html: String| {
        vec![Suggestion {
            rows: vec![CodeRow {
                kind: RowKind::Addition,
                number: Some(1),
                other: None,
                html,
            }],
        }]
    };
    let render = |s: &[Suggestion]| {
        render_markdown_with(&all_fonts(), "<pre lang=\"suggestion\">x</pre>", &opts, s)
            .map(|_| ())
            .map_err(|e| e.code())
    };
    assert_eq!(render(&suggestion("x".to_string())), Ok(()));
    let over = format!("<!--{}-->x", "x".repeat(opts.limits.max_html_bytes));
    assert_eq!(render(&suggestion(over)), Err("html-too-large"));
}

#[test]
fn a_review_header_wraps_its_date_where_chromium_does() {
    let fonts = all_fonts();
    let page: Value = json("tests/fixtures/github/review-header/osv-offline.json");
    for (width, want) in page["widths"].as_object().unwrap() {
        let review = Review {
            reactions: Default::default(),
            event: Event::Comment,
            reviewer_is_author: false,
            author: Person {
                login: "jamietanna",
                avatar: None,
                badges: &[],
            },
            created_at: at("2026-11-11T10:43:34Z"),
            now: at(page["clock"].as_str().unwrap()),
            body_html: Some("<p>Review summary.</p>"),
            threads: &[],
            edited: false,
        };
        let out = render_review(
            &fonts,
            &review,
            &Options::new(width.parse().unwrap(), Theme::Light),
        )
        .unwrap();
        let part = |role| out.geometry.parts.iter().find(|p| p.role == role).unwrap();
        let (author, time) = (part(Role::Author), part(Role::Time));
        let at = |k: &str, f: &str| want[k][f].as_f64().unwrap() as f32;
        assert_eq!(time.text, want["time"]["text"].as_str().unwrap(), "{width}");
        assert_eq!(out.report.width, at("frame", "w"), "{width}");
        assert!(
            (time.rect.x - at("time", "x")).abs() < 1.0
                && time.rect.y - author.rect.y == at("time", "y") - at("author", "y"),
            "{width}: time at {:?}, author at {:?}, Chromium {want}",
            time.rect,
            author.rect
        );
    }
}

#[test]
fn a_review_body_header_wraps_its_items_like_githubs_flex_row() {
    let fonts = all_fonts();
    let page: Value = json("tests/fixtures/github/review-header/flex-wrap.json");
    let near = |a: f32, b: &Value, k: &str| (a - b[k].as_f64().unwrap() as f32).abs() <= 0.5;
    let mut failures = Vec::new();
    for case in page["cases"].as_array().unwrap() {
        let badges: Vec<String> = case["labels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap().to_string())
            .collect();
        let width = case["width"].as_f64().unwrap() as f32;
        let login = case["login"].as_str().unwrap();
        let edited = case["edited"].as_bool().unwrap();
        let review = Review {
            reactions: Default::default(),
            event: Event::Comment,
            reviewer_is_author: false,
            author: Person {
                login,
                avatar: None,
                badges: &badges,
            },
            created_at: at("2026-12-10T00:00:00Z"),
            now: at(page["clock"].as_str().unwrap()),
            body_html: Some("<p>Body.</p>"),
            threads: &[],
            edited,
        };
        let out = render_review(&fonts, &review, &Options::new(width, Theme::Light)).unwrap();
        let head = out.geometry.body.as_ref().unwrap().header;
        let (fx, fy) = (head.x + 16.0, head.y + 8.0);
        let name = format!("{width} {login} {badges:?} edited {edited}");
        let at = |role| {
            out.geometry
                .parts
                .iter()
                .filter(move |p| p.role == role && p.rect.y >= head.y)
                .map(move |p| (p.rect.x - fx, p.rect.y - fy, p.rect.w))
        };
        let fits = |got: Vec<(f32, f32, f32)>, want: &Value| {
            let want = want.as_array().map_or(&[][..], |w| w.as_slice());
            got.len() == want.len()
                && got
                    .iter()
                    .zip(want)
                    .all(|(g, w)| near(g.0, w, "x") && near(g.1, w, "y") && near(g.2, w, "w"))
        };
        for (role, key) in [
            (Role::Author, "author"),
            (Role::Action, "action"),
            (Role::Badge, "badges"),
        ] {
            let got: Vec<_> = at(role).collect();
            if !fits(got.clone(), &case[key]) {
                failures.push(format!("{name}: {key} at {got:?}, GitHub {}", case[key]));
            }
        }
        let marker: Vec<_> = at(Role::Edited).collect();
        let want = &case["marker"];
        let placed = match marker.first() {
            Some(m) => !want.is_null() && near(m.0, want, "x") && near(m.1, want, "y"),
            None => want.is_null(),
        };
        if !placed {
            failures.push(format!("{name}: marker at {marker:?}, GitHub {want}"));
        }
        let h3 = case["h3"]["h"].as_f64().unwrap() as f32;
        if head.h != h3 + 1.0 {
            failures.push(format!("{name}: header {} tall, GitHub h3 {h3}", head.h));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn labelled<'a>(
    path: &'a str,
    label: ThreadLabel,
    collapsed: bool,
    replies: &'a [Reply<'a>],
) -> Thread<'a> {
    Thread {
        label: Some(label),
        collapsed,
        replies,
        ..thread_of(path, &[], "<p>Root.</p>")
    }
}

#[test]
fn a_thread_label_sits_beside_a_short_path_and_below_a_long_one() {
    let fonts = all_fonts();
    let badges = Vec::new();
    let draw = |t: &Thread<'_>| {
        render_thread(
            &fonts,
            &person(&badges),
            at("2026-12-01T12:00:00Z"),
            at("2026-12-02T12:00:00Z"),
            t,
            &Options::new(800.0, Theme::Light),
        )
        .unwrap()
    };
    let short = draw(&labelled(
        "pkg/cmd/event/shared/hint.go",
        ThreadLabel::Resolved,
        true,
        &[],
    ));
    let g = &short.geometry.threads[0];
    let tag = g.tag.unwrap();
    assert_eq!((g.header.h, g.rect.h), (44.0, 46.0));
    assert_eq!((tag.y - g.header.y, tag.h), (12.0, 20.0));
    assert!(tag.x > g.rect.x + 45.0 + 8.0);
    assert!(g.rows.is_empty() && g.replies.is_empty());
    assert!(
        codes(&short.report.warnings).is_empty(),
        "{:?}",
        short.report.warnings
    );

    let long = draw(&labelled(
        "docs/01-app/02-guides/streaming.mdx",
        ThreadLabel::Outdated,
        false,
        &[],
    ));
    let g = &long.geometry.threads[0];
    let tag = g.tag.unwrap();
    assert_eq!(g.header.h, 54.0);
    assert_eq!((tag.x - g.rect.x, tag.y - g.header.y), (45.0, 26.0));
    assert!(g.body.h > 0.0);
}

#[test]
fn a_long_path_breaks_anywhere_and_pushes_the_label_below() {
    let fonts = all_fonts();
    let badges = Vec::new();
    let path = "packages/osv-offline-db/src/lib/db.int.spec.ts";
    for (width, first_line) in [(390.0, 35), (800.0, 42)] {
        for (label, header_h) in [(None, 52.0), (Some(ThreadLabel::Resolved), 72.0)] {
            let thread = Thread {
                label,
                collapsed: label.is_some(),
                ..thread_of(path, &[], "<p>Root.</p>")
            };
            let out = render_thread(
                &fonts,
                &person(&badges),
                at("2026-12-01T12:00:00Z"),
                at("2026-12-02T12:00:00Z"),
                &thread,
                &Options::new(width, Theme::Light),
            )
            .unwrap();
            let g = &out.geometry.threads[0];
            let what = format!("{width} px, {label:?}");
            assert_eq!(g.header.h, header_h, "{what}");
            let mut lines: Vec<(f32, usize)> = Vec::new();
            for item in &out.list.items {
                if let Item::Glyphs {
                    x,
                    baseline,
                    glyphs,
                    ..
                } = item
                {
                    if *x != g.rect.x + 45.0 || *baseline > g.header.y + g.header.h {
                        continue;
                    }
                    match lines.iter_mut().find(|(b, _)| b == baseline) {
                        Some((_, n)) => *n += glyphs.len(),
                        None => lines.push((*baseline, glyphs.len())),
                    }
                }
            }
            assert_eq!(
                lines.iter().map(|&(_, n)| n).collect::<Vec<_>>(),
                [first_line, path.len() - first_line],
                "{what}"
            );
            assert_eq!(lines[1].0 - lines[0].0, 18.0, "{what}");
            if let Some(tag) = g.tag {
                assert_eq!(
                    (tag.x - g.rect.x, tag.y - g.header.y, tag.h),
                    (45.0, 44.0, 20.0),
                    "{what}"
                );
            }
        }
    }
}

#[test]
fn a_reply_follows_its_thread_in_the_same_box() {
    let fonts = all_fonts();
    let badges = vec!["Member".to_string(), "Author".to_string()];
    let replies = [Reply {
        reactions: Default::default(),
        author: Person {
            login: "icyJoseph",
            avatar: None,
            badges: &badges,
        },
        created_at: at("2026-12-01T13:00:00Z"),
        body_html: "<p>A reply.</p>",
        edited: false,
    }];
    let root = Vec::new();
    let out = render_thread(
        &fonts,
        &person(&root),
        at("2026-12-01T12:00:00Z"),
        at("2026-12-02T12:00:00Z"),
        &labelled("docs/notes.md", ThreadLabel::Outdated, false, &replies),
        &Options::new(800.0, Theme::Light),
    )
    .unwrap();
    let g = &out.geometry.threads[0];
    let reply = &g.replies[0];
    assert_eq!(reply.header.y, g.body.y + g.body.h + 24.0);
    assert_eq!(g.rect.y + g.rect.h, reply.body.y + reply.body.h + 25.0);
    let parts: Vec<&str> = out
        .geometry
        .parts
        .iter()
        .filter(|p| p.role == Role::Author)
        .map(|p| p.text.as_str())
        .collect();
    assert_eq!(parts, ["stickerdaniel", "icyJoseph"]);
    assert_eq!(codes(&out.report.warnings), ["avatar-missing"]);
}
