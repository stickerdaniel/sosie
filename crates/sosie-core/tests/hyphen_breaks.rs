mod common;

use common::{all_fonts, hex, inlines, json, LayoutIn, SpanIn, SANS};
use serde::Deserialize;
use sosie_core::{
    layout, Advances, Direction, FamilyList, Inline, OverflowWrap, Paragraph, TextStyle,
    WhiteSpace, WordBreak,
};

#[derive(Deserialize)]
struct Capture {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    text: String,
    #[serde(default)]
    width: f32,
    starts: Vec<usize>,
}

#[test]
fn lines_start_where_chromium_starts_them_around_hyphens() {
    assert_lines_match("hyphen-breaks.json", WordBreak::Normal, SANS, 16.0);
}

#[test]
fn break_all_lines_start_where_chromium_starts_them_around_hyphens() {
    assert_lines_match(
        "hyphen-break-all.json",
        WordBreak::BreakAll,
        "\"Liberation Mono\"",
        10.0,
    );
}

#[test]
fn break_all_lines_start_where_chromium_starts_them_around_unicode_hyphens() {
    assert_lines_match(
        "unicode-hyphen-break-all.json",
        WordBreak::BreakAll,
        "\"Liberation Mono\"",
        10.0,
    );
}

#[test]
fn thai_and_lao_lines_start_where_chromium_starts_them() {
    assert_lines_match("thai-lao-breaks.json", WordBreak::Normal, SANS, 16.0);
}

#[test]
fn khmer_lines_start_where_chromium_starts_them() {
    assert_lines_match("khmer-breaks.json", WordBreak::Normal, SANS, 16.0);
}

#[test]
fn burmese_lines_start_where_chromium_starts_them() {
    assert_lines_match("burmese-breaks.json", WordBreak::Normal, SANS, 16.0);
}

#[test]
fn a_number_and_the_sign_after_its_slash_or_bracket_break_where_chromium_does() {
    assert_lines_match("number-signs.json", WordBreak::Normal, SANS, 14.0);
}

fn assert_lines_match(fixture: &str, word_break: WordBreak, family: &str, size: f32) {
    let capture: Capture = json(&format!("crates/sosie-core/tests/{fixture}"));
    let fonts = all_fonts();
    let style = TextStyle {
        family: FamilyList::parse(family),
        size,
        line_height: 24.0,
        weight: 400,
        italic: false,
        color: hex("#1f2328"),
        white_space: WhiteSpace::Normal,
        tab_size: 8,
        background: None,
        vertical_align: 0.0,
        inline_block: false,
    };
    let mismatches: Vec<String> = capture
        .cases
        .iter()
        .filter_map(|case| {
            let para = Paragraph {
                width: case.width,
                strut: style.clone(),
                overflow_wrap: OverflowWrap::Normal,
                word_break,
                direction: Direction::Ltr,
                dpr: 1.0,
                advances: Advances::Exact,
            };
            let t = layout(
                &fonts,
                &para,
                &[Inline::Text {
                    text: case.text.clone(),
                    style: style.clone(),
                }],
            )
            .unwrap_or_else(|e| panic!("{e}"));
            let sosie: Vec<&str> = t.lines.iter().map(|l| t.line_text(l).trim()).collect();
            let ends = case.starts.iter().copied().chain([case.text.len()]);
            let chromium: Vec<&str> = [0]
                .into_iter()
                .chain(case.starts.iter().copied())
                .zip(ends)
                .map(|(a, b)| case.text[a..b].trim())
                .collect();
            (sosie != chromium)
                .then(|| format!("{:?}: sosie {sosie:?}, chromium {chromium:?}", case.text))
        })
        .collect();
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[derive(Deserialize)]
struct ThaiCapture {
    width: f32,
    text: String,
    lines: Vec<String>,
}

#[test]
fn a_thai_line_after_an_overflow_break_keeps_chromium_s_word_boundaries() {
    let capture: ThaiCapture = json("crates/sosie-core/tests/thai-line-starts.json");
    let fonts = all_fonts();
    let style = TextStyle {
        family: FamilyList::parse(SANS),
        size: 14.0,
        line_height: 21.0,
        weight: 400,
        italic: false,
        color: hex("#1f2328"),
        white_space: WhiteSpace::Normal,
        tab_size: 8,
        background: None,
        vertical_align: 0.0,
        inline_block: false,
    };
    let para = Paragraph {
        width: capture.width,
        strut: style.clone(),
        overflow_wrap: OverflowWrap::Anywhere,
        word_break: WordBreak::Normal,
        direction: Direction::Ltr,
        dpr: 1.0,
        advances: Advances::Exact,
    };
    let t = layout(
        &fonts,
        &para,
        &[Inline::Text {
            text: capture.text.clone(),
            style,
        }],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let sosie: Vec<&str> = t.lines.iter().map(|l| t.line_text(l).trim()).collect();
    assert_eq!(sosie, capture.lines);
}

#[derive(Deserialize)]
struct DashCapture {
    cases: Vec<DashCase>,
}

#[derive(Deserialize)]
struct DashCase {
    text: String,
    width: f32,
    lines: Vec<String>,
}

#[test]
fn a_line_that_starts_with_a_dash_breaks_after_it_where_chromium_does() {
    let capture: DashCapture = json("crates/sosie-core/tests/line-start-dashes.json");
    let fonts = all_fonts();
    let mismatches: Vec<String> = capture
        .cases
        .iter()
        .filter_map(|case| {
            let input = LayoutIn {
                id: case.text.clone(),
                stratum: "sans-prose".into(),
                width: case.width,
                block: "p".into(),
                spans: vec![SpanIn {
                    t: case.text.clone(),
                    k: "text".into(),
                    w: 400,
                    i: false,
                }],
            };
            let (mut para, spans) = inlines(&input, hex("#000000"), hex("#eeeeee"));
            para.overflow_wrap = OverflowWrap::Anywhere;
            para.word_break = WordBreak::Normal;
            para.advances = Advances::FreeType;
            let t = layout(&fonts, &para, &spans).unwrap_or_else(|e| panic!("{e}"));
            let sosie: Vec<&str> = t
                .lines
                .iter()
                .map(|l| t.line_text(l).trim_end())
                .filter(|s| !s.is_empty())
                .collect();
            (sosie != case.lines).then(|| {
                format!(
                    "{:?} at {} px: sosie {sosie:?}, chromium {:?}",
                    case.text, case.width, case.lines
                )
            })
        })
        .collect();
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
