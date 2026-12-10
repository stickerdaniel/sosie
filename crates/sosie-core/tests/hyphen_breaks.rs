mod common;

use common::{all_fonts, hex, json, SANS};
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
    starts: Vec<usize>,
}

#[test]
fn lines_start_where_chromium_starts_them_around_hyphens() {
    let capture: Capture = json("crates/sosie-core/tests/hyphen-breaks.json");
    let fonts = all_fonts();
    let style = TextStyle {
        family: FamilyList::parse(SANS),
        size: 16.0,
        line_height: 24.0,
        weight: 400,
        italic: false,
        color: hex("#1f2328"),
        white_space: WhiteSpace::Normal,
        tab_size: 8,
        background: None,
    };
    let para = Paragraph {
        width: 0.0,
        strut: style.clone(),
        overflow_wrap: OverflowWrap::Normal,
        word_break: WordBreak::Normal,
        direction: Direction::Ltr,
        dpr: 1.0,
        advances: Advances::Exact,
    };
    let mismatches: Vec<String> = capture
        .cases
        .iter()
        .filter_map(|case| {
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
