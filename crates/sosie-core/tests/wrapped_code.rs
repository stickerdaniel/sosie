mod common;

use common::{all_fonts, hex, json, theme};
use serde::Deserialize;
use sosie_core::github::{render_markdown, Options, Surface};
use sosie_core::{Item, Radii, Theme};

#[derive(Deserialize)]
struct Fixture {
    radius: f32,
    pull: Block,
    issue: Block,
}

#[derive(Deserialize)]
struct Block {
    html: String,
    layouts: Vec<Layout>,
}

#[derive(Deserialize)]
struct Layout {
    viewport: u32,
    width: f32,
    codes: Vec<Vec<[f32; 4]>>,
}

#[test]
fn inline_code_uses_the_box_direction_and_the_last_visible_line() {
    let fonts = all_fonts();
    let opts = Options::new(200.0, Theme::Light);
    let ink = theme("light").code;
    let corners = |prefix: &str, text: &str| {
        let html = format!("<p>{prefix}<code>{text}</code></p>");
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        out.list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Fill { shape, color } if *color == ink => Some(shape.radii),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let left = Radii::corners(6.0, 0.0, 0.0, 6.0);
    let right = Radii::corners(0.0, 6.0, 6.0, 0.0);
    for text in [
        "שלום שלום שלום שלום שלום שלום שלום שלום שלום",
        "שלום hello שלום hello שלום hello שלום hello",
        "abc&#10;def",
    ] {
        assert_eq!(corners("", text), [left, right], "{text}");
    }
    assert_eq!(corners("", "abc&#10;"), [Radii::all(6.0)]);
    let (thin_left, thin_right) = (
        Radii::corners(4.0, 0.0, 0.0, 4.0),
        Radii::corners(0.0, 4.0, 4.0, 0.0),
    );
    assert_eq!(corners("", "abc&#10;&#10;"), [left, thin_right]);
    assert_eq!(corners("", "&#10;abc"), [thin_left, right]);
    assert_eq!(corners("a", "\u{301}abc"), [Radii::all(6.0)]);
}

#[test]
fn inline_code_keeps_its_padding_beside_a_newline_like_on_github() {
    let fonts = all_fonts();
    let opts = Options::new(324.0, Theme::Light);
    let ink = theme("light").code;
    let cases: [(&str, &[[f32; 2]]); 10] = [
        ("<code>abc&#10;</code>", &[[0.0, 30.92]]),
        ("<code>&#10;abc</code>", &[[0.0, 4.75], [0.0, 26.17]]),
        ("<code>abc&#10;&#10;</code>", &[[0.0, 26.17], [0.0, 4.75]]),
        ("<code>&#10;&#10;abc</code>", &[[0.0, 4.75], [0.0, 26.17]]),
        (
            "x <code>a&#10;bb&#10;ccc</code> y",
            &[[11.05, 11.89], [0.0, 14.28], [0.0, 26.17]],
        ),
        ("x <code>&#10;</code> y", &[[7.41, 9.5]]),
        ("<code> &#10; </code>", &[[0.0, 11.89], [0.0, 11.89]]),
        ("x <code>abc&#10;</code>y", &[[11.05, 30.92]]),
        (
            "x <code>abc<strong>def&#10;</strong></code> y",
            &[[11.05, 52.34]],
        ),
        (
            "<code>a&#10;</code><code>&#10;b</code>",
            &[[0.0, 16.64], [0.0, 4.75], [0.0, 11.89]],
        ),
    ];
    for (html, github) in cases {
        let out = render_markdown(&fonts, &format!("<p>{html}</p>"), &opts).unwrap();
        let boxes: Vec<[f32; 2]> = (out.list.items.iter())
            .filter_map(|item| match item {
                Item::Fill { shape, color } if *color == ink && shape.rect.w > 0.0 => {
                    Some([shape.rect.x, shape.rect.w])
                }
                _ => None,
            })
            .collect();
        let close = |(a, b): (&[f32; 2], &[f32; 2])| (0..2).all(|k| (a[k] - b[k]).abs() <= 0.5);
        assert!(
            boxes.len() == github.len() && boxes.iter().zip(github).all(close),
            "{html}: {boxes:?}, on GitHub {github:?}"
        );
    }
}

#[test]
fn wrapped_inline_code_rounds_only_its_first_and_last_ends() {
    let fonts = all_fonts();
    let Fixture {
        radius,
        pull,
        issue,
    } = json("tests/fixtures/github/wrapped-code.json");
    for (block, surface) in [(pull, Surface::PullRequest), (issue, Surface::Issue)] {
        for layout in block.layouts {
            for (mode, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
                let mut opts = Options::new(layout.width, mode);
                opts.surface = surface;
                let out = render_markdown(&fonts, &block.html, &opts).unwrap();
                let ink = theme(name).code;
                let mut fills = out.list.items.iter().filter_map(|item| match item {
                    Item::Fill { shape, color } | Item::ClippedFill { shape, color, .. }
                        if *color == ink =>
                    {
                        Some(shape)
                    }
                    _ => None,
                });
                let case = format!("{surface:?} {} px {name}", layout.viewport);
                for (code, fragments) in layout.codes.iter().enumerate() {
                    for (i, edges) in fragments.iter().enumerate() {
                        let label = format!("{case} code {code} fragment {i}");
                        let shape = fills.next().unwrap_or_else(|| panic!("{label}: missing"));
                        let r = shape.rect;
                        let actual = [r.x, r.y, r.x + r.w, r.y + r.h];
                        for (a, b) in actual.iter().zip(edges) {
                            assert!((a - b).abs() <= 0.5, "{label}: {actual:?} vs {edges:?}");
                        }
                        let left = if i == 0 { radius } else { 0.0 };
                        let right = if i + 1 == fragments.len() {
                            radius
                        } else {
                            0.0
                        };
                        assert_eq!(
                            shape.radii,
                            Radii::corners(left, right, right, left),
                            "{label}"
                        );
                    }
                }
                assert!(fills.next().is_none(), "{case}: extra code background");
            }
        }
    }
}

#[derive(Deserialize)]
struct Edges {
    width: f32,
    cases: Vec<EdgeCase>,
}

#[derive(Deserialize)]
struct EdgeCase {
    html: String,
    edges: Vec<[f32; 2]>,
}

#[test]
fn a_background_of_inline_text_ends_in_the_column_of_github() {
    let fonts = all_fonts();
    let fixture: Edges = json("tests/fixtures/github/code-edges.json");
    let opts = Options::new(fixture.width, Theme::Light);
    let inks = [theme("light").code, hex("#dafbe1"), hex("#ffebe9")];
    for case in &fixture.cases {
        let out = render_markdown(&fonts, &case.html, &opts).unwrap();
        let mut edges: Vec<[f32; 2]> = Vec::new();
        for item in &out.list.items {
            let Item::Fill { shape, color } = item else {
                continue;
            };
            if !inks.contains(color) {
                continue;
            }
            let (left, right) = (shape.rect.x, shape.rect.x + shape.rect.w);
            match edges.last_mut().filter(|last| last[1] == left) {
                Some(last) => last[1] = right,
                None => edges.push([left, right]),
            }
        }
        assert_eq!(edges, case.edges, "{}", case.html);
    }
}
