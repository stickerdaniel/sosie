mod common;

use common::{all_fonts, json};
use serde_json::Value;
use sosie_core::github::code::{posted_suggestions, RowKind};

use sosie_core::github::review::{
    render_review, render_thread, DiffRow, Event, Person, Review, Thread, VERIFIED_THREADS,
};
use sosie_core::github::{Instant, Options, Origin, Report, Role};
use sosie_core::{Item, Theme};

const DEPTH: usize = 128;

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
        event,
        reviewer_is_author: true,
        author: person(badges),
        created_at: at("2026-12-01T12:00:00Z"),
        now: at("2026-12-02T12:00:00Z"),
        body_html: Some("<p>Review summary.</p>"),
        threads,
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
        path: "src/main.rs",
        rows: &rows,
        range: None,
        body_html: "<p>Short.</p>",
        suggestions: &[],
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
            path: "src/main.rs",
            rows: &rows,
            range: None,
            body_html: "<p>Short.</p>",
            suggestions: &[],
        },
        Thread {
            path: "docs/notes.md",
            rows: &rows,
            range: None,
            body_html: "<p>Short.</p>",
            suggestions: &[],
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
            path: "src/parser.rs",
            rows: &[],
            range: None,
            body_html: html,
            suggestions: given,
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
        path: "src/parser.rs",
        rows: std::slice::from_ref(&row),
        range: None,
        body_html: "<p>One box.</p>",
        suggestions: &[],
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
            Item::TextBackground { x0, x1, radius, .. } if *radius > 0.0 => Some((*x0, *x1)),
            _ => None,
        })
        .collect();
    assert_eq!(marks.len(), 1, "{marks:?}");
}

fn thread_of<'a>(path: &'a str, rows: &'a [DiffRow], body_html: &'a str) -> Thread<'a> {
    Thread {
        path,
        rows,
        range: None,
        body_html,
        suggestions: &[],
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
