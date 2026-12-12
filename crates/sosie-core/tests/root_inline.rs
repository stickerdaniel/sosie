mod common;

use common::{all_fonts, json};
use serde::Deserialize;
use sosie_core::github::markdown::Options;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{render_markdown, Rendered};
use sosie_core::{Fonts, Theme};
use std::collections::BTreeMap;

const FIXTURE: &str = "tests/fixtures/github/root-inline.json";
const EDGE: f32 = 1.0 / 128.0;

#[derive(Deserialize)]
struct Fixture {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    html: String,
    media: BTreeMap<String, (u32, u32)>,
    layouts: Vec<Layout>,
}

#[derive(Deserialize)]
struct Layout {
    width: f32,
    #[serde(rename = "pageY")]
    page_y: f32,
    height: f32,
    blocks: Vec<Block>,
    images: Vec<Rect>,
}

#[derive(Deserialize)]
struct Block {
    tag: String,
    y: f32,
    h: f32,
}

#[derive(Deserialize, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[255, 0, 0].repeat((w * h) as usize))
        .unwrap();
    out
}

fn render(fonts: &Fonts, case: &Case, layout: &Layout) -> Rendered {
    let media = Media::new(
        case.media
            .iter()
            .map(|(url, &(w, h))| (url.clone(), Fetched::Loaded(png(w, h).into()))),
    );
    let opts = Options {
        media,
        page_y: layout.page_y.rem_euclid(1.0),
        ..Options::new(layout.width, Theme::Light)
    };
    render_markdown(fonts, &case.html, &opts).unwrap()
}

fn each_layout(check: impl Fn(&Case, &Layout, &Rendered) -> Option<String>) {
    let fixture: Fixture = json(FIXTURE);
    let fonts = all_fonts();
    let failures: Vec<String> = fixture
        .cases
        .iter()
        .flat_map(|case| case.layouts.iter().map(move |layout| (case, layout)))
        .filter_map(|(case, layout)| check(case, layout, &render(&fonts, case, layout)))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn inline_elements_at_the_root_lay_out_like_github() {
    each_layout(|case, layout, out| {
        let near = |a: f32, b: f32| (a - b).abs() <= EDGE;
        let ours: Vec<(&str, f32, f32)> = out
            .geometry
            .blocks
            .iter()
            .map(|b| (b.tag, b.rect.y, b.rect.h))
            .collect();
        let blocks = ours.len() == layout.blocks.len()
            && ours
                .iter()
                .zip(&layout.blocks)
                .all(|(a, b)| a.0 == b.tag && near(a.1, b.y) && near(a.2, b.h));
        let images = out.geometry.images.len() == layout.images.len()
            && out
                .geometry
                .images
                .iter()
                .zip(&layout.images)
                .all(|(a, b)| near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h));
        (!(blocks && images && near(out.report.height, layout.height))).then(|| {
            format!(
                "{} at {} px: blocks {ours:?}, images {:?}, height {}; github {:?}, {:?}, {}",
                case.name,
                layout.width,
                out.geometry.images,
                out.report.height,
                layout
                    .blocks
                    .iter()
                    .map(|b| (b.tag.as_str(), b.y, b.h))
                    .collect::<Vec<_>>(),
                layout.images,
                layout.height
            )
        })
    });
}

#[test]
fn inline_elements_at_the_root_report_no_loss() {
    each_layout(|case, layout, out| {
        let root: Vec<&str> = out
            .report
            .warnings
            .iter()
            .map(|w| w.element.as_str())
            .filter(|e| e.ends_with(" in #root"))
            .collect();
        (!root.is_empty()).then(|| format!("{} at {} px: {root:?}", case.name, layout.width))
    });
}
