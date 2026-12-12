mod common;

use common::{all_fonts, decode_png, read};
use sosie_core::github::markdown::Options;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{render_markdown, Rendered, WarningCode};
use sosie_core::{rasterize, Fonts, Item, Theme};
use std::sync::Arc;

const DPR: f32 = 2.0;
const MAX_MEAN: f64 = 1.3;
const MAX_FAR_SHARE: f64 = 0.005;

const FIXTURES: [&str; 12] = [
    "actions",
    "codecov-badge",
    "codecov-tree",
    "crisp",
    "rtd",
    "shapes",
    "shields-flat-square",
    "shields-ftb",
    "shields-link",
    "shields-logo",
    "shields-plastic",
    "shields-social",
];

fn render(fonts: &Fonts, svg: &[u8]) -> Rendered {
    let url = "https://camo.githubusercontent.com/badge";
    let html =
        format!("<p dir=\"auto\"><img src=\"{url}\" alt=\"badge\" style=\"max-width: 100%;\"></p>");
    let opts = Options {
        media: Media::new([(url.to_string(), Fetched::Loaded(Arc::from(svg)))]),
        ..Options::new(800.0, Theme::Light)
    };
    render_markdown(fonts, &html, &opts).unwrap_or_else(|e| panic!("{e}"))
}

fn image(fonts: &Fonts, svg: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let out = render(fonts, svg);
    let rect = out.list.items.iter().find_map(|i| match i {
        Item::Image { rect, .. } => Some(*rect),
        _ => None,
    })?;
    let pm = rasterize(fonts, &out.list, DPR, &Default::default()).expect("raster");
    let (x, y) = ((rect.x * DPR).round() as u32, (rect.y * DPR).round() as u32);
    let (w, h) = ((rect.w * DPR).round() as u32, (rect.h * DPR).round() as u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let at = ((row * pm.width + x) * 4) as usize;
        rgba.extend_from_slice(&pm.rgba[at..at + (w * 4) as usize]);
    }
    Some((w, h, rgba))
}

fn missing(out: &Rendered) -> bool {
    out.report
        .warnings
        .iter()
        .any(|w| w.code == WarningCode::MissingMedia)
}

#[test]
fn svg_images_draw_like_chromium() {
    let fonts = all_fonts();
    let mut failures = Vec::new();
    for name in FIXTURES {
        let svg = read(&format!("tests/fixtures/svg/{name}.svg"));
        let (cw, ch, chromium) =
            decode_png(&read(&format!("tests/fixtures/svg/chromium/{name}.png")));
        let Some((w, h, ours)) = image(&fonts, &svg) else {
            failures.push(format!("{name}: not drawn"));
            continue;
        };
        if (w, h) != (cw, ch) {
            failures.push(format!("{name}: {w}x{h} px, Chromium {cw}x{ch} px"));
            continue;
        }
        let (mut sum, mut far, mut n) = (0u64, 0u64, 0u64);
        for (a, b) in ours
            .as_chunks::<4>()
            .0
            .iter()
            .zip(chromium.as_chunks::<4>().0)
        {
            let d = (0..3)
                .map(|k| a[k].abs_diff(b[k]) as u64)
                .max()
                .unwrap_or(0);
            sum += (0..3).map(|k| a[k].abs_diff(b[k]) as u64).sum::<u64>();
            far += u64::from(d > 32);
            n += 1;
        }
        let mean = sum as f64 / (3 * n) as f64;
        let share = far as f64 / n as f64;
        println!("{name}: mean {mean:.3}, share over 32 {share:.4}");
        if mean > MAX_MEAN || share > MAX_FAR_SHARE {
            failures.push(format!("{name}: mean {mean:.3}, share over 32 {share:.4}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn an_svg_draws_nothing_from_outside_its_bytes() {
    let fonts = all_fonts();
    let plain = br##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="20"><rect width="60" height="20" fill="#4c1"/><text x="4" y="14" fill="#fff" font-size="11">ok</text></svg>"##;
    let reaching = br##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="60" height="20">
<style>@import url(https://example.com/a.css); rect { fill: url(https://example.com/p.svg#g) #4c1 }</style>
<script>document.body.innerHTML = "x"</script>
<rect width="60" height="20" fill="#4c1"/>
<image href="https://example.com/a.png" width="60" height="20"/>
<image xlink:href="file:///etc/passwd" width="60" height="20"/>
<use href="https://example.com/s.svg#shape"/>
<foreignObject width="60" height="20"><p>html</p></foreignObject>
<text x="4" y="14" fill="#fff" font-size="11">ok</text></svg>"##;
    let a = image(&fonts, plain).expect("plain draws");
    let b = image(&fonts, reaching).expect("the reaching SVG draws");
    assert!(a == b, "external references changed the image");
}

fn fanned(size: u32, leaf: &str, levels: usize) -> String {
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{size}\" height=\"{size}\"><defs>{leaf}"
    );
    for level in 1..=levels {
        svg.push_str(&format!("<g id=\"a{level}\">"));
        for _ in 0..10 {
            svg.push_str(&format!("<use href=\"#a{}\"/>", level - 1));
        }
        svg.push_str("</g>");
    }
    svg.push_str(&format!("</defs><use href=\"#a{levels}\"/></svg>"));
    svg
}

#[test]
fn an_svg_past_its_budget_draws_as_absent() {
    let fonts = all_fonts();
    let visits = fanned(20, "<g id=\"a0\"/>", 7);
    let zigzag = "L1 1L2 0".repeat(2_500);
    let heavy = fanned(20, &format!("<path id=\"a0\" d=\"M0 0{zigzag}\"/>"), 3);
    let viewports = fanned(800, "<svg id=\"a0\" width=\"1\" height=\"1\"/>", 4);
    let lines: String = (0..2_000)
        .map(|i| format!("M{} 0V800", i as f32 * 0.4))
        .collect();
    let tall = fanned(800, &format!("<path id=\"a0\" d=\"{lines}\"/>"), 1);
    let deep = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\">{}<rect width=\"20\" height=\"20\"/>{}</svg>",
        "<g>".repeat(200),
        "</g>".repeat(200)
    );
    let cascade = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"><style>{}</style>{}</svg>",
        ".a{fill:red}".repeat(2_000),
        "<rect class=\"a\" width=\"1\" height=\"1\"/>".repeat(1_000)
    );
    for (name, svg) in [
        ("visits", visits),
        ("heavy", heavy),
        ("viewports", viewports),
        ("tall", tall),
        ("deep", deep),
        ("cascade", cascade),
    ] {
        let out = render(&fonts, svg.as_bytes());
        assert!(missing(&out), "{name}: {:?}", out.report.warnings);
    }
}

#[test]
fn the_svgs_of_one_body_share_one_budget() {
    let fonts = all_fonts();
    let zigzag = "L1 1L2 0".repeat(5_000);
    let svg = fanned(20, &format!("<path id=\"a0\" d=\"M0 0{zigzag}\"/>"), 2);
    let url = "https://camo.githubusercontent.com/heavy";
    let html: String = [20, 21, 22]
        .map(|w| format!("<p><img src=\"{url}\" alt=\"heavy\" width=\"{w}\"></p>"))
        .concat();
    let opts = Options {
        media: Media::new([(url.to_string(), Fetched::Loaded(Arc::from(svg.as_bytes())))]),
        ..Options::new(800.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap_or_else(|e| panic!("{e}"));
    let drawn = out
        .list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Image { .. }))
        .count();
    assert_eq!(drawn, 2);
    assert!(missing(&out), "{:?}", out.report.warnings);
}

#[test]
fn a_hostile_svg_finishes() {
    let fonts = all_fonts();
    let bodies = [
        r##"<mask id="m"><rect width="20" height="20" fill="#fff" mask="url(#m)"/></mask><rect width="20" height="20" mask="url(#m)"/>"##,
        r##"<clipPath id="c"><rect width="20" height="20"/></clipPath><g id="g" clip-path="url(#c)"><use href="#g"/><rect width="20" height="20"/></g>"##,
        r##"<filter id="f"><feGaussianBlur stdDeviation="3e17"/></filter><rect width="20" height="20" filter="url(#f)"/>"##,
        r##"<rect width="20" height="20" fill="#éé"/><rect width="20" height="20" stroke="#éa"/>"##,
    ];
    for body in bodies {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\">{body}</svg>"
        );
        let out = render(&fonts, svg.as_bytes());
        assert!(
            out.list
                .items
                .iter()
                .any(|i| matches!(i, Item::Image { .. }))
                || missing(&out),
            "{body}"
        );
    }
}
