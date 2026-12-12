mod common;

use common::{all_fonts, json, theme};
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
