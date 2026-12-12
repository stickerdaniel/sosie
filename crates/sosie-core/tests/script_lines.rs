mod common;

use common::{all_fonts, hex, json, SANS};
use serde::Deserialize;
use sosie_core::{
    layout, Advances, Direction, FamilyList, Inline, OverflowWrap, Paragraph, TextStyle,
    WhiteSpace, WordBreak,
};

const MONO: &str =
    r#"ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace"#;

const KHMER: &str = "ភាសាខ្មែរ";

#[derive(Deserialize)]
struct Capture {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    text: String,
    stack: String,
    width: f32,
    starts: Vec<usize>,
    rights: Vec<f32>,
}

#[test]
fn script_paragraphs_break_and_shape_to_chromiums_line_widths() {
    let capture: Capture = json("crates/sosie-core/tests/script-lines.json");
    let fonts = all_fonts();
    let mut khmer_breaks = 0;
    let mut wrong = Vec::new();
    for case in &capture.cases {
        let style = TextStyle {
            family: FamilyList::parse(if case.stack == "sans" { SANS } else { MONO }),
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
            width: case.width,
            strut: style.clone(),
            overflow_wrap: OverflowWrap::Normal,
            word_break: WordBreak::Normal,
            direction: Direction::Ltr,
            dpr: 1.0,
            advances: Advances::FreeType,
        };
        let t = layout(
            &fonts,
            &para,
            &[Inline::Text {
                text: case.text.clone(),
                style,
            }],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let starts: Vec<usize> = t.lines.iter().skip(1).map(|l| l.range.start).collect();
        let rights: Vec<f32> = t.lines.iter().map(|l| l.ink_width).collect();
        if starts != case.starts && case.text.starts_with(KHMER) {
            khmer_breaks += 1;
            continue;
        }
        let close = rights.len() == case.rights.len()
            && rights
                .iter()
                .zip(&case.rights)
                .all(|(a, b)| (a - b).abs() <= 1.0 / 64.0);
        if starts != case.starts || !close {
            wrong.push(format!(
                "{:?} {} at {} px: sosie {starts:?} {rights:?}, chromium {:?} {:?}",
                case.text, case.stack, case.width, case.starts, case.rights
            ));
        }
    }
    assert_eq!(
        khmer_breaks, 4,
        "Khmer cases whose lines start elsewhere: sosie breaks Khmer with ICU4X's LSTM model, Chromium with ICU's khmerdict (issue 250)"
    );
    assert!(
        wrong.is_empty(),
        "{} of {} cases differ:\n{}",
        wrong.len(),
        capture.cases.len(),
        wrong.join("\n")
    );
}
