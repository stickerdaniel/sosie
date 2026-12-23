mod common;

use common::{hex, json, MONO, SANS};
use serde::Deserialize;
use sosie_core::{
    layout, rasterize, Advances, Direction, DisplayList, FamilyList, Fonts, Inline, Limits,
    OverflowWrap, Paragraph, TextStyle, WhiteSpace, WordBreak,
};

const WIDTH: f32 = 200.0;
const TOLERANCE: u8 = 8;
const MIN_CASES: usize = 180;

#[derive(Deserialize)]
struct Capture {
    line: f32,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    stack: String,
    weight: u16,
    glyph: String,
    size: f32,
    dpr: f32,
    x: usize,
    lines: Vec<(usize, Vec<u8>)>,
}

#[test]
fn a_rectangular_glyph_covers_its_pixels_like_chromium() {
    let fonts = Fonts::new();
    let capture: Capture = json("crates/sosie-core/tests/glyph-coverage.json");
    let mut wrong = Vec::new();
    for c in &capture.cases {
        let family = if c.stack == "mono" { MONO } else { SANS };
        let style = TextStyle {
            family: FamilyList::parse(family),
            size: c.size,
            line_height: capture.line,
            weight: c.weight,
            italic: false,
            color: hex("#1f2328"),
            white_space: WhiteSpace::Pre,
            tab_size: 8,
            background: None,
        };
        let para = Paragraph {
            width: WIDTH,
            strut: style.clone(),
            overflow_wrap: OverflowWrap::Normal,
            word_break: WordBreak::Normal,
            direction: Direction::Ltr,
            dpr: c.dpr,
            advances: Advances::FreeType,
        };
        let text = Inline::Text {
            text: format!("1 {} 2", c.glyph),
            style,
        };
        let laid = layout(&fonts, &para, &[text]).unwrap();
        let mut list = DisplayList::new(WIDTH, capture.line, hex("#ffffff"));
        laid.paint(&mut list, 0.0, 0.0);
        let pixels = rasterize(&fonts, &list, c.dpr, &Limits::default()).unwrap();
        let green = |x: usize, y: usize| pixels.rgba[(y * pixels.width as usize + x) * 4 + 1];
        let off = (0..pixels.height as usize)
            .flat_map(|y| {
                let theirs = c.lines.iter().find(|(at, _)| *at == y);
                (0..c.lines[0].1.len()).map(move |k| (k, y, theirs.map_or(255, |(_, row)| row[k])))
            })
            .map(|(k, y, theirs)| green(c.x + k, y).abs_diff(theirs))
            .max()
            .unwrap_or(0);
        if off > TOLERANCE {
            wrong.push(format!(
                "{:?} in {} {} at {} px, dpr {}: {off} levels off",
                c.glyph, c.stack, c.weight, c.size, c.dpr
            ));
        }
    }
    let total = capture.cases.len();
    assert!(total >= MIN_CASES, "{total} cases");
    assert!(
        wrong.is_empty(),
        "{} of {total}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
