mod common;

use common::{all_fonts, json};
use serde_json::Value;
use sosie_core::github::code::{posted_suggestions, RowKind};
use sosie_core::github::review::{
    render_review, render_thread, DiffRow, Event, Person, Review, Thread, VERIFIED_THREADS,
};
use sosie_core::github::{Instant, Options, Origin};
use sosie_core::Theme;

const DEPTH: usize = 128;

fn rows() -> Vec<DiffRow> {
    let long = format!("    let total = {};", "items.len() + ".repeat(30));
    vec![
        DiffRow {
            kind: RowKind::Context,
            left: Some(7),
            right: Some(7),
            html: "<span class=\"pl-k\">fn</span> main() {".to_string(),
            no_newline: false,
        },
        DiffRow {
            kind: RowKind::Deletion,
            left: Some(8),
            right: None,
            html: "    let <span class=\"x\">a</span> = 1;".to_string(),
            no_newline: false,
        },
        DiffRow {
            kind: RowKind::Addition,
            left: None,
            right: Some(8),
            html: long,
            no_newline: false,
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
    warnings.iter().map(|w| w.code).collect()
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
fn diff_rows_never_wrap_and_summaries_other_than_comment_are_derived() {
    let fonts = all_fonts();
    let rows = rows();
    let badges = Vec::new();
    let threads = [Thread {
        path: "src/main.rs",
        rows: &rows,
        range: None,
        body_html: "<p>Short.</p>",
        suggestions: &[],
    }];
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
            let t = &out.geometry.threads[0];
            assert!(t.rows.iter().all(|r| r.h == 20.0), "{:?}", t.rows);
            assert!(t.rect.x + t.rect.w <= out.report.width);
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
