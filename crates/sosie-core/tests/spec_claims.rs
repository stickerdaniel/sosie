mod common;

use common::gates::{
    BLOCK_EDGE, CAPTURE_LIMIT, LINE_WIDTH, MASKED_SHARE, POOL_LIMITS, STRICT_TOLERANCE,
    SURFACE_HEIGHT, TOLERANCE,
};
use common::{all_fonts, json, read, root};
use serde::Deserialize;
use sosie_core::github::markdown::Options;
use sosie_core::github::markup::{self, Expect};
use sosie_core::github::review::VERIFIED_THREADS;
use sosie_core::github::{
    render_markdown, render_review, Event, Instant, Person, Review, WarningCode,
};
use sosie_core::Theme;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Fixture {
    key: String,
    suite: String,
    element: Option<String>,
    #[serde(rename = "bodyHtml")]
    body_html: String,
}

#[derive(Deserialize)]
struct ReviewFixture {
    key: String,
    class: String,
    #[serde(default = "parity")]
    suite: String,
    reason: Option<String>,
    review: ReviewRef,
}

#[derive(Deserialize)]
struct ReviewRef {
    id: u64,
}

fn parity() -> String {
    "parity".to_string()
}

#[derive(Deserialize)]
struct Upstream {
    captured: String,
    browser: String,
}

fn spec() -> String {
    let text = String::from_utf8(read("SPEC.md")).expect("SPEC.md is UTF-8");
    let mut shown = String::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find("<!--") {
        shown.push_str(&rest[..start]);
        rest = rest[start..]
            .find("-->")
            .map_or("", |end| &rest[start + end + 3..]);
    }
    shown + rest
}

fn fixtures() -> Vec<Fixture> {
    let dir = root().join("tests/fixtures/github/markdown");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| {
            e.expect("dir entry")
                .file_name()
                .into_string()
                .expect("utf-8")
        })
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    names
        .iter()
        .map(|n| json(&format!("tests/fixtures/github/markdown/{n}")))
        .collect()
}

const REVIEWS: &str = "tests/fixtures/github/review";
const REVIEW_CORPORA: [&str; 2] = ["review", "review-tasks"];

fn review_fixtures() -> Vec<ReviewFixture> {
    REVIEW_CORPORA
        .iter()
        .flat_map(|corpus| {
            let dir = root().join("tests/fixtures/github").join(corpus);
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
                .map(|e| {
                    e.expect("dir entry")
                        .file_name()
                        .into_string()
                        .expect("utf-8")
                })
                .filter(|n| n.ends_with(".json") && n != "pull.json")
                .collect();
            names.sort();
            names
                .into_iter()
                .map(move |n| json(&format!("tests/fixtures/github/{corpus}/{n}")))
        })
        .collect()
}

fn captured_review_events() -> BTreeSet<String> {
    json_files("tests/golden/page/review")
        .into_iter()
        .filter(|k| k.starts_with("review-"))
        .map(|k| {
            let resolved: serde_json::Value = json(&format!("{REVIEWS}/resolved/{k}.json"));
            resolved["event"].as_str().expect("event").to_string()
        })
        .collect()
}

fn event(name: &str) -> Option<Event> {
    match name {
        "COMMENT" => Some(Event::Comment),
        "APPROVE" => Some(Event::Approve),
        "REQUEST_CHANGES" => Some(Event::RequestChanges),
        _ => None,
    }
}

fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let level = heading.chars().take_while(|&c| c == '#').count();
    let start = text
        .lines()
        .position(|l| l.trim_end() == heading)
        .unwrap_or_else(|| panic!("SPEC.md has no heading {heading:?}"));
    let lines: Vec<&str> = text.lines().collect();
    let end = lines[start + 1..]
        .iter()
        .position(|l| {
            let hashes = l.chars().take_while(|&c| c == '#').count();
            hashes > 0 && hashes <= level && l[hashes..].starts_with(' ')
        })
        .map_or(lines.len(), |i| start + 1 + i);
    let from = lines[..=start].iter().map(|l| l.len() + 1).sum::<usize>();
    let to = lines[..end].iter().map(|l| l.len() + 1).sum::<usize>();
    &text[from.min(text.len())..to.min(text.len())]
}

fn items(section: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in section.lines().filter(|l| !l.trim().is_empty()) {
        if let Some(item) = line.strip_prefix("- ") {
            out.push(item.to_string());
        } else if let (Some(more), Some(item)) = (line.strip_prefix("  "), out.last_mut()) {
            item.push(' ');
            item.push_str(more);
        } else {
            panic!("SPEC.md list line {line:?} does not start with \"- \"");
        }
    }
    out
}

fn ticks(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

fn table(section: &str) -> Vec<Vec<String>> {
    section
        .lines()
        .skip_while(|l| !l.starts_with('|'))
        .take_while(|l| !l.trim().is_empty())
        .inspect(|l| {
            assert!(
                l.starts_with('|'),
                "SPEC.md table line {l:?} does not start with \"|\""
            )
        })
        .skip(2)
        .map(|l| {
            l.trim_matches('|')
                .split('|')
                .map(|c| c.trim().to_string())
                .collect()
        })
        .collect()
}

fn rows(section: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for cells in table(section) {
        assert_eq!(cells.len(), 2, "SPEC.md table row {cells:?}");
        let label = cells[0].clone();
        assert!(
            out.insert(label.clone(), cells[1].clone()).is_none(),
            "SPEC.md table repeats the row {label:?}"
        );
    }
    out
}

fn percent(share: f64) -> String {
    format!("{:.4}", 100.0 * share)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn has_element(html: &str, selector: &str) -> bool {
    let (tag, class) = selector.split_once('.').unwrap_or((selector, ""));
    let open = format!("<{tag}");
    html.match_indices(&open).any(|(i, _)| {
        let rest = &html[i + open.len()..];
        let Some(end) = rest.find('>') else {
            return false;
        };
        let attrs = &rest[..end];
        if !(attrs.is_empty() || attrs.starts_with([' ', '\n', '/'])) {
            return false;
        }
        class.is_empty()
            || attrs
                .split("class=\"")
                .nth(1)
                .and_then(|v| v.split('"').next())
                .is_some_and(|v| v.split_whitespace().any(|c| c == class))
    })
}

#[test]
fn each_line_of_the_spec_holds_one_sentence() {
    let text = spec();
    let prose = text.lines().filter(|l| !l.starts_with(['|', '#']));
    let long: Vec<&str> = prose
        .filter(|line| {
            let number = |c: char| c.is_ascii_digit();
            let line = line.trim_start().trim_start_matches(number);
            let mut plain = line
                .strip_prefix(". ")
                .unwrap_or(line)
                .split('`')
                .step_by(2);
            plain.any(|part| {
                [". ", ".) ", "? ", "! "]
                    .iter()
                    .any(|end| part.contains(end))
            })
        })
        .collect();
    assert!(
        long.is_empty(),
        "start a new line after each sentence of SPEC.md: {long:#?}"
    );
}

#[test]
fn every_element_drawn_within_the_gates_has_a_parity_fixture() {
    let text = spec();
    let drawn = items(section(&text, "### Drawn within the gates"));
    assert!(!drawn.is_empty(), "the list of drawn elements is empty");
    let parity: Vec<Fixture> = fixtures()
        .into_iter()
        .filter(|f| f.suite == "parity")
        .collect();
    let classes: BTreeSet<String> = review_fixtures()
        .into_iter()
        .filter(|f| f.suite == "parity")
        .map(|f| f.class)
        .collect();
    let events = captured_review_events();
    let mut missing = Vec::new();
    for item in &drawn {
        let selectors = ticks(item);
        assert!(!selectors.is_empty(), "item {item:?} names no element");
        for s in selectors {
            if !parity.iter().any(|f| has_element(&f.body_html, s))
                && !classes.contains(s)
                && !events.contains(s)
            {
                missing.push(s.to_string());
            }
        }
    }
    assert!(missing.is_empty(), "no parity fixture holds {missing:?}");
}

#[test]
fn every_fallback_element_reports_its_warning_code() {
    let text = spec();
    let listed = table(section(&text, "### Drawn as a fallback"));
    assert!(
        !listed.is_empty(),
        "the table of fallback elements is empty"
    );
    let all = fixtures();
    let fonts = all_fonts();
    for row in &listed {
        let (first, last) = (ticks(&row[0]), ticks(&row[row.len() - 1]));
        assert!(
            first.len() == 1 && last.len() == 1 && row.len() >= 2,
            "row {row:?} names no element and code"
        );
        let (element, code) = (first[0], last[0]);
        if let Some(event) = event(element) {
            let at = Instant::parse("2026-12-02T12:00:00Z").unwrap();
            let out = render_review(
                &fonts,
                &Review {
                    reactions: Default::default(),
                    event,
                    reviewer_is_author: false,
                    author: Person {
                        login: "octo",
                        avatar: None,
                        badges: &[],
                    },
                    created_at: at,
                    now: at,
                    body_html: None,
                    threads: &[],
                    edited: false,
                },
                &Options::new(800.0, Theme::Light),
            )
            .unwrap_or_else(|e| panic!("{element}: {e}"));
            assert!(
                out.report.warnings.iter().any(|w| w.code.as_str() == code),
                "{element}: warnings {:?} lack {code}",
                out.report.warnings
            );
            continue;
        }
        let fixture = all
            .iter()
            .find(|f| f.suite == "fallback" && f.element.as_deref() == Some(element))
            .unwrap_or_else(|| panic!("no fallback fixture for {element}"));
        let out = render_markdown(
            &fonts,
            &fixture.body_html,
            &Options::new(800.0, Theme::Light),
        )
        .unwrap_or_else(|e| panic!("{}: {e}", fixture.key));
        assert!(
            out.report
                .warnings
                .iter()
                .any(|w| w.code.as_str() == code && w.element == element),
            "{}: warnings {:?} lack {code} {element}",
            fixture.key,
            out.report.warnings
        );
    }
}

#[test]
fn nothing_listed_as_not_drawn_is_listed_as_drawn() {
    let text = spec();
    let drawn = items(section(&text, "### Drawn within the gates"));
    let fallback = table(section(&text, "### Drawn as a fallback"));
    let listed: Vec<&str> = drawn
        .iter()
        .flat_map(|item| ticks(item))
        .chain(fallback.iter().flat_map(|row| ticks(&row[0])))
        .collect();
    let not_drawn = items(section(&text, "### Not drawn"));
    assert!(
        !not_drawn.is_empty(),
        "the list of what is not drawn is empty"
    );
    for item in &not_drawn {
        for name in ticks(item) {
            assert!(
                !listed.contains(&name),
                "{name} is listed as drawn and as not drawn"
            );
        }
    }
}

#[test]
fn spec_limits_equal_the_gate_constants() {
    let text = spec();
    let limits = rows(section(&text, "### Gate limits"));
    let pools = POOL_LIMITS.into_iter().flat_map(|(kind, limit, strict)| {
        let row = |what: String, limit: f64| {
            (
                format!("{what}, `{kind}` pools"),
                format!("at most {} %", percent(limit)),
            )
        };
        [
            row("Differing pixels".to_string(), limit),
            row(
                format!("Pixels more than {STRICT_TOLERANCE} levels off"),
                strict,
            ),
        ]
    });
    let others = [
        ("Line breaks", "0 mismatches".to_string()),
        ("Line width", format!("within {}/64 px", LINE_WIDTH * 64.0)),
        ("Block edges", format!("within {BLOCK_EDGE} px")),
        ("Surface height", format!("within {SURFACE_HEIGHT} px")),
        (
            "Differing pixel",
            format!("more than {TOLERANCE} levels from Chromium's on any channel"),
        ),
        (
            "Differing pixels per capture",
            format!("at most {} %", percent(CAPTURE_LIMIT)),
        ),
        (
            "Masked area per capture",
            format!("at most {} %", percent(f64::from(MASKED_SHARE))),
        ),
    ];
    let expected: BTreeMap<String, String> = others
        .map(|(name, limit)| (name.to_string(), limit))
        .into_iter()
        .chain(pools)
        .collect();
    assert_eq!(
        limits.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>(),
        "rows of the limits table"
    );
    for (name, want) in expected {
        assert_eq!(
            limits[&name], want,
            "{name}: SPEC.md against the constants of the gate tests"
        );
    }
}

fn json_files(dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    for variant in std::fs::read_dir(root().join(dir)).expect(dir) {
        let variant = variant.expect("dir entry").path();
        for f in std::fs::read_dir(&variant).expect("variant dir") {
            let name = f
                .expect("dir entry")
                .file_name()
                .into_string()
                .expect("utf-8");
            if let Some(key) = name.strip_suffix(".json") {
                out.push(key.to_string());
            }
        }
    }
    out
}

#[test]
fn spec_counts_equal_the_golden_captures() {
    let text = spec();
    let suites = rows(section(&text, "### Suites"));
    let parity: Vec<String> = fixtures()
        .into_iter()
        .filter(|f| f.suite == "parity")
        .map(|f| f.key)
        .collect();
    let markdown = json_files("tests/golden/page/markdown")
        .iter()
        .filter(|k| parity.contains(k))
        .count();
    let threads = review_fixtures();
    let in_parity = |key: &str| match key.strip_prefix("review-") {
        Some(id) => threads
            .iter()
            .filter(|f| f.review.id.to_string() == id)
            .all(|f| f.suite == "parity"),
        None => threads.iter().any(|f| f.key == key && f.suite == "parity"),
    };
    let synthetic: usize = [1, 2]
        .iter()
        .map(|n| {
            json::<Vec<serde_json::Value>>(&format!("tests/golden/synthetic/paint/cases-{n}.json"))
                .len()
        })
        .sum();
    let expected = BTreeMap::from([
        (
            "Comments on issue and pull request pages",
            json_files("tests/golden/page/comment").len(),
        ),
        ("Markdown bodies", markdown),
        ("Synthetic text and fills", synthetic),
        (
            "Review threads and whole reviews on a pull request page",
            REVIEW_CORPORA
                .iter()
                .flat_map(|c| json_files(&format!("tests/golden/page/{c}")))
                .filter(|k| in_parity(k))
                .count(),
        ),
    ]);
    assert_eq!(
        suites.keys().map(String::as_str).collect::<Vec<_>>(),
        expected.keys().copied().collect::<Vec<_>>(),
        "rows of the suites table"
    );
    for (name, want) in expected {
        assert_eq!(
            suites[name],
            want.to_string(),
            "{name}: SPEC.md count against the goldens"
        );
    }
}

#[test]
fn spec_names_the_review_fallback_reasons_and_the_thread_limit() {
    let text = spec();
    let reasons: BTreeSet<String> = review_fixtures()
        .into_iter()
        .filter(|f| f.suite == "fallback")
        .map(|f| {
            f.reason
                .unwrap_or_else(|| panic!("{}: fallback without reason", f.key))
        })
        .collect();
    assert!(
        !reasons.is_empty(),
        "no review fixture in the fallback suite"
    );
    for reason in reasons {
        assert!(
            text.contains(&format!("`{reason}`")),
            "SPEC.md lacks the review fallback reason {reason}"
        );
    }
    let limit = format!("more than {VERIFIED_THREADS} threads");
    assert!(text.contains(&limit), "SPEC.md lacks {limit:?}");
}

#[test]
fn spec_names_the_reference_browser_and_capture_date() {
    let text = spec();
    let upstream: Upstream = json("assets/upstream.lock.json");
    let browser = format!("Chromium {}", upstream.browser);
    assert!(
        section(&text, "## Goldens").contains(&browser),
        "SPEC.md Goldens lacks {browser:?}"
    );
    let date = &upstream.captured[..10];
    assert!(text.contains(date), "SPEC.md lacks the capture date {date}");
}

#[test]
fn selectors_match_tags_and_classes() {
    let html =
        r#"<p dir="auto">a <a class="user-mention notranslate" href="/x">@x</a><br></p><pre>"#;
    assert!(has_element(html, "p"));
    assert!(has_element(html, "br"));
    assert!(has_element(html, "pre"));
    assert!(has_element(html, "a.user-mention"));
    assert!(!has_element(html, "a.issue-link"));
    assert!(!has_element(html, "b"));
    assert!(!has_element(html, "table"));
    assert_eq!(
        [percent(0.00015), percent(0.006), percent(0.05)],
        ["0.015", "0.6", "5"]
    );
}

fn outcome(expect: Expect) -> String {
    match expect {
        Expect::Drawn => "drawn".to_string(),
        Expect::Consumed => "consumed".to_string(),
        Expect::Fallback(code) => format!("`{code}`"),
        Expect::Conditional(code) if code == WarningCode::MissingMedia => {
            format!("drawn with its bytes, else `{code}`")
        }
        Expect::Conditional(code) => format!("drawn with the current time, else `{code}`"),
    }
}

#[test]
fn the_markup_table_equals_the_registry() {
    let text = spec();
    let listed = rows(section(&text, "### Markup"));
    let mut registry = BTreeMap::new();
    for (selector, expect) in markup::entries() {
        assert!(
            registry
                .insert(format!("`{selector}`"), outcome(expect))
                .is_none(),
            "the registry holds {selector} twice"
        );
    }
    assert_eq!(listed, registry);
}

#[test]
fn the_warning_table_equals_the_codes_and_their_impact() {
    let text = spec();
    let listed = rows(section(&text, "### Warnings"));
    let codes: BTreeMap<String, String> = WarningCode::ALL
        .iter()
        .map(|c| (format!("`{c}`"), c.impact().to_string()))
        .collect();
    assert_eq!(listed, codes);
}

fn sources(dir: &std::path::Path, out: &mut String) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("warning.rs") {
            out.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
}

#[test]
fn every_warning_code_has_a_constructor() {
    let mut text = String::new();
    for dir in ["crates/sosie-core/src", "crates/sosie-resolve/src"] {
        sources(&root().join(dir), &mut text);
    }
    for code in WarningCode::ALL {
        assert!(
            text.contains(&format!("WarningCode::{code:?}")),
            "nothing in core or resolve emits {code}"
        );
    }
}
