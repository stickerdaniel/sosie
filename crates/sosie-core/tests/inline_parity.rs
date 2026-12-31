mod common;

use common::{all_fonts, hex, json, MONO};
use serde::Deserialize;
use sosie_core::{
    layout, rasterize, Advances, Direction, DisplayList, FaceId, FamilyList, Fonts, GlyphPos,
    Inline, InlineBackground, InlineBox, Item, Limits, OverflowWrap, Paragraph, TextLayout,
    TextStyle, WhiteSpace, WordBreak,
};

const CASES: &str = "tests/golden/synthetic/inline/cases.json";
const TOLERANCE: f32 = 1.0 / 64.0;

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Ws {
    Normal,
    Pre,
    PreWrap,
    BreakSpaces,
}

impl From<Ws> for WhiteSpace {
    fn from(ws: Ws) -> Self {
        match ws {
            Ws::Normal => WhiteSpace::Normal,
            Ws::Pre => WhiteSpace::Pre,
            Ws::PreWrap => WhiteSpace::PreWrap,
            Ws::BreakSpaces => WhiteSpace::BreakSpaces,
        }
    }
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Font {
    Mono,
    Sans,
}

#[derive(Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
enum Dir {
    #[default]
    Ltr,
    Rtl,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Wrap {
    Normal,
    Anywhere,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum InlineIn {
    Text { t: String, ws: Ws },
    Box { r#box: [f32; 2] },
}

#[derive(Deserialize)]
struct Case {
    id: String,
    section: u8,
    font: Font,
    strut: Ws,
    wrap: Wrap,
    width: f32,
    #[serde(default)]
    direction: Dir,
    #[serde(default)]
    background: bool,
    inlines: Vec<InlineIn>,
}

#[derive(Deserialize, Debug)]
struct ChromeGlyph {
    c: String,
    x: f32,
    baseline: f32,
}

#[derive(Deserialize, Debug)]
struct ChromeBox {
    inline: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Deserialize, Debug)]
struct ChromeBackground {
    x0: f32,
    x1: f32,
}

#[derive(Deserialize)]
struct Chrome {
    id: String,
    height: f32,
    glyphs: Vec<ChromeGlyph>,
    boxes: Vec<ChromeBox>,
    backgrounds: Vec<ChromeBackground>,
}

fn style(font: Font, white_space: Ws, background: bool) -> TextStyle {
    let (family, size) = match font {
        Font::Mono => (MONO, 10.0),
        Font::Sans => ("Noto Sans", 14.0),
    };
    TextStyle {
        family: FamilyList::parse(family),
        size,
        line_height: 80.0,
        weight: 400,
        italic: false,
        color: hex("#000000"),
        white_space: white_space.into(),
        tab_size: 1,
        background: background.then(|| InlineBackground {
            padding_x: 0.0,
            padding_y: 0.0,
            radius: 0.0,
            color: hex("#0000ff"),
        }),
        vertical_align: 0.0,
        inline_block: false,
    }
}

fn lay_out(fonts: &Fonts, c: &Case, dpr: f32) -> TextLayout {
    let p = Paragraph {
        width: c.width,
        strut: style(c.font, c.strut, false),
        overflow_wrap: match c.wrap {
            Wrap::Normal => OverflowWrap::Normal,
            Wrap::Anywhere => OverflowWrap::Anywhere,
        },
        word_break: WordBreak::Normal,
        direction: match c.direction {
            Dir::Ltr => Direction::Ltr,
            Dir::Rtl => Direction::Rtl,
        },
        dpr,
        advances: Advances::Exact,
    };
    let inlines: Vec<Inline> = c
        .inlines
        .iter()
        .map(|i| match i {
            InlineIn::Text { t, ws } => Inline::Text {
                text: t.clone(),
                style: style(c.font, *ws, c.background),
            },
            InlineIn::Box {
                r#box: [width, height],
            } => Inline::Box(InlineBox {
                width: *width,
                height: *height,
                ..InlineBox::default()
            }),
        })
        .collect();
    layout(fonts, &p, &inlines).unwrap_or_else(|e| panic!("{}: {e}", c.id))
}

fn display(t: &TextLayout) -> DisplayList {
    let mut list = DisplayList::new(200.0, 800.0, hex("#ffffff"));
    t.paint(&mut list, 0.0, 0.0);
    list
}

fn inks(fonts: &Fonts, face: FaceId, size: f32, id: u32) -> bool {
    let white = hex("#ffffff");
    let mut list = DisplayList::new(4.0 * size, 4.0 * size, white);
    list.items.push(Item::Glyphs {
        face,
        size,
        color: hex("#000000"),
        x: size,
        baseline: 2.0 * size,
        glyphs: vec![GlyphPos { id, x: 0.0, y: 0.0 }],
        notdef: Vec::new(),
    });
    let pm = rasterize(fonts, &list, 1.0, &Limits::default()).unwrap_or_else(|e| panic!("{e}"));
    pm.rgba
        .chunks(4)
        .any(|p| p[..3] != [white.r, white.g, white.b])
}

fn inked(fonts: &Fonts, list: &DisplayList) -> Vec<(f32, f32)> {
    list.items
        .iter()
        .flat_map(|i| match i {
            Item::Glyphs {
                face,
                size,
                x,
                baseline,
                glyphs,
                ..
            } => glyphs
                .iter()
                .filter(|g| inks(fonts, *face, *size, g.id))
                .map(|g| (x + g.x, baseline + g.y))
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= TOLERANCE
}

fn sorted<T>(mut v: Vec<T>, key: impl Fn(&T) -> (f32, f32)) -> Vec<T> {
    v.sort_by(|a, b| {
        key(a)
            .partial_cmp(&key(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    v
}

fn compare(fonts: &Fonts, c: &Case, chrome: &Chrome, dpr: f32) -> Vec<String> {
    let t = lay_out(fonts, c, dpr);
    let list = display(&t);
    let mut errors = Vec::new();
    if t.height != chrome.height {
        errors.push(format!("height {}, Chromium {}", t.height, chrome.height));
    }

    let mine = sorted(inked(fonts, &list), |p| (p.1, p.0));
    let want = sorted(
        chrome.glyphs.iter().map(|g| (g.x, g.baseline)).collect(),
        |p| (p.1, p.0),
    );
    let same = mine.len() == want.len()
        && mine
            .iter()
            .zip(&want)
            .all(|(a, b)| near(a.0, b.0) && near(a.1, b.1));
    if !same {
        let chars: String = chrome.glyphs.iter().map(|g| g.c.as_str()).collect();
        errors.push(format!(
            "glyphs at {mine:?}, Chromium {chars:?} at {want:?}"
        ));
    }

    let boxes: Vec<_> = t.lines.iter().flat_map(|l| l.boxes.iter()).collect();
    let same = boxes.len() == chrome.boxes.len()
        && chrome.boxes.iter().all(|w| {
            boxes.iter().any(|b| {
                b.inline == w.inline
                    && near(b.x, w.x)
                    && near(b.y, w.y)
                    && near(b.width, w.w)
                    && near(b.height, w.h)
            })
        });
    if !same {
        let mine: Vec<_> = boxes
            .iter()
            .map(|b| (b.inline, b.x, b.y, b.width, b.height))
            .collect();
        errors.push(format!("boxes at {mine:?}, Chromium {:?}", chrome.boxes));
    }

    let backgrounds: Vec<(f32, f32)> = list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::TextBackground { x0, x1, .. } if x1 > x0 => Some((*x0, *x1)),
            _ => None,
        })
        .collect();
    let want: Vec<(f32, f32)> = chrome
        .backgrounds
        .iter()
        .filter(|b| b.x1 > b.x0)
        .map(|b| (b.x0, b.x1))
        .collect();
    let same = backgrounds.len() == want.len()
        && sorted(backgrounds.clone(), |b| *b)
            .iter()
            .zip(sorted(want.clone(), |b| *b))
            .all(|(a, b)| near(a.0, b.0) && near(a.1, b.1));
    if !same {
        errors.push(format!("backgrounds {backgrounds:?}, Chromium {want:?}"));
    }
    errors
}

fn assert_parity(golden: &str, dpr: f32) {
    let fonts = all_fonts();
    let cases: Vec<Case> = json(CASES);
    let chrome: Vec<Chrome> = json(golden);
    assert_eq!(
        cases.iter().map(|c| &c.id).collect::<Vec<_>>(),
        chrome.iter().map(|c| &c.id).collect::<Vec<_>>(),
        "{golden} covers other cases than {CASES}"
    );
    let failures: Vec<String> = cases
        .iter()
        .zip(&chrome)
        .flat_map(|(c, w)| {
            compare(&fonts, c, w, dpr)
                .into_iter()
                .map(move |e| format!("section {} {}: {e}", c.section, c.id))
        })
        .collect();
    assert!(failures.is_empty(), "dpr {dpr}:\n{}", failures.join("\n"));
}

#[test]
fn inline_layout_matches_chromium_at_dpr_1() {
    assert_parity("tests/golden/synthetic/inline/chrome-d1.json", 1.0);
}

#[test]
fn inline_layout_matches_chromium_at_dpr_2() {
    assert_parity("tests/golden/synthetic/inline/chrome-d2.json", 2.0);
}
