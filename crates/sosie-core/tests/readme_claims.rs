mod common;

use common::gates::{
    BLOCK_EDGE, BUDGET_B, CAPTURE_LIMIT, LINE_WIDTH, MASKED_SHARE, SLACK, SURFACE_HEIGHT, TOLERANCE,
};
use common::{all_fonts, json, read, root};
use serde::Deserialize;
use sosie_core::github::markdown::Options;
use sosie_core::github::render_markdown;
use sosie_core::Theme;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Fixture {
    key: String,
    suite: String,
    element: Option<String>,
    #[serde(rename = "bodyHtml")]
    body_html: String,
}

#[derive(Deserialize)]
struct Upstream {
    captured: String,
    browser: String,
}

fn readme() -> String {
    String::from_utf8(read("README.md")).expect("README.md is UTF-8")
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

fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let level = heading.chars().take_while(|&c| c == '#').count();
    let start = text
        .lines()
        .position(|l| l.trim_end() == heading)
        .unwrap_or_else(|| panic!("README.md has no heading {heading:?}"));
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

fn items(section: &str) -> Vec<&str> {
    section
        .lines()
        .filter_map(|l| l.strip_prefix("- "))
        .collect()
}

fn ticks(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

fn table(section: &str) -> Vec<Vec<String>> {
    section
        .lines()
        .filter(|l| l.starts_with('|'))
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
    table(section)
        .into_iter()
        .map(|cells| {
            assert_eq!(cells.len(), 2, "README.md table row {cells:?}");
            (cells[0].clone(), cells[1].clone())
        })
        .collect()
}

fn numbers(text: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut token = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_ascii_digit() || ((c == '.' || c == '/') && !token.is_empty()) {
            token.push(c);
            continue;
        }
        let t = token.trim_end_matches(['.', '/']);
        if !t.is_empty() {
            out.push(match t.split_once('/') {
                Some((a, b)) => a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap(),
                None => t.parse().unwrap(),
            });
        }
        token.clear();
    }
    out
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
fn every_element_drawn_within_the_gates_has_a_parity_fixture() {
    let text = readme();
    let drawn = items(section(&text, "### Drawn within the gates"));
    assert!(!drawn.is_empty(), "the list of drawn elements is empty");
    let parity: Vec<Fixture> = fixtures()
        .into_iter()
        .filter(|f| f.suite == "parity")
        .collect();
    let mut missing = Vec::new();
    for item in drawn {
        let selectors = ticks(item);
        assert!(!selectors.is_empty(), "item {item:?} names no element");
        for s in selectors {
            if !parity.iter().any(|f| has_element(&f.body_html, s)) {
                missing.push(s.to_string());
            }
        }
    }
    assert!(missing.is_empty(), "no parity fixture holds {missing:?}");
}

#[test]
fn every_fallback_element_reports_its_warning_code() {
    let text = readme();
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
                .any(|w| w.code == code && w.element == element),
            "{}: warnings {:?} lack {code} {element}",
            fixture.key,
            out.report.warnings
        );
    }
}

#[test]
fn readme_limits_equal_the_gate_constants() {
    let text = readme();
    let limits = rows(section(&text, "### Limits"));
    let expected: BTreeMap<&str, Vec<f64>> = BTreeMap::from([
        ("Line breaks", vec![0.0]),
        ("Line width", vec![f64::from(LINE_WIDTH)]),
        ("Block edges", vec![f64::from(BLOCK_EDGE)]),
        ("Surface height", vec![f64::from(SURFACE_HEIGHT)]),
        (
            "Differing pixel",
            vec![f64::from(SLACK), f64::from(TOLERANCE)],
        ),
        ("Differing pixels per pool", vec![100.0 * BUDGET_B]),
        ("Differing pixels per capture", vec![100.0 * CAPTURE_LIMIT]),
        (
            "Masked area per capture",
            vec![100.0 * f64::from(MASKED_SHARE)],
        ),
    ]);
    assert_eq!(
        limits.keys().map(String::as_str).collect::<Vec<_>>(),
        expected.keys().copied().collect::<Vec<_>>(),
        "rows of the limits table"
    );
    for (name, want) in expected {
        let got = numbers(&limits[name]);
        assert!(
            got.len() == want.len() && got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-6),
            "{name}: README states {got:?}, the gate tests use {want:?}"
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
fn readme_counts_equal_the_golden_captures() {
    let text = readme();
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
    ]);
    assert_eq!(
        suites.keys().map(String::as_str).collect::<Vec<_>>(),
        expected.keys().copied().collect::<Vec<_>>(),
        "rows of the suites table"
    );
    for (name, want) in expected {
        assert_eq!(
            numbers(&suites[name]),
            vec![want as f64],
            "{name}: README count against the goldens"
        );
    }
}

#[test]
fn readme_names_the_reference_browser_and_capture_date() {
    let text = readme();
    let upstream: Upstream = json("assets/upstream.lock.json");
    let browser = format!("Chromium {}", upstream.browser);
    assert!(text.contains(&browser), "README.md lacks {browser:?}");
    let date = &upstream.captured[..10];
    assert!(
        text.contains(date),
        "README.md lacks the capture date {date}"
    );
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
        numbers("within 4/64 px, 0.815 % and 1.5 %."),
        vec![0.0625, 0.815, 1.5]
    );
}
