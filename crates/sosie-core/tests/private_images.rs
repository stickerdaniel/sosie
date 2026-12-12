mod common;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use common::{all_fonts, json};
use serde::Deserialize;
use sosie_core::github::markdown::Options;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{render_markdown, Rendered};
use sosie_core::{rasterize, Fonts, Limits, Theme};

const FIXTURE: &str = "tests/fixtures/github/private-images.json";
const DPR: f32 = 2.0;
const SIDE: usize = 40;
const SQUARE: usize = 24;
const MARGIN: usize = 8;
const EDGE: f32 = 1.0 / 128.0;
const CUT_TOLERANCE: f32 = 4.0;

#[derive(Deserialize)]
struct Fixture {
    html: String,
    layouts: Vec<Layout>,
    declared: Declared,
}

#[derive(Deserialize)]
struct Declared {
    html: String,
    natural: (u32, u32),
    layouts: Vec<Placed>,
}

#[derive(Deserialize)]
struct Placed {
    theme: String,
    width: f32,
    #[serde(rename = "pageY")]
    page_y: f32,
    images: Vec<Rect>,
}

#[derive(Deserialize)]
struct Layout {
    theme: String,
    fill: String,
    #[serde(rename = "pageY")]
    page_y: f32,
    width: f32,
    background: [u8; 3],
    images: Vec<Rect>,
    corners: Corners,
}

#[derive(Deserialize, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Deserialize)]
struct Corners {
    tl: String,
    br: String,
}

impl Layout {
    fn name(&self) -> String {
        format!("{} {}", self.theme, self.fill)
    }

    fn theme(&self) -> Theme {
        match self.theme.as_str() {
            "dark" => Theme::Dark,
            _ => Theme::Light,
        }
    }

    fn ink(&self) -> [u8; 3] {
        match (self.fill.as_str(), self.theme()) {
            ("red", _) => [255, 0, 0],
            (_, Theme::Light) => [246, 248, 250],
            (_, Theme::Dark) => [21, 27, 35],
        }
    }

    fn coverage(&self, rgb: &[u8]) -> Vec<f32> {
        let (bg, ink) = (self.background, self.ink());
        let span = (0..3).map(|c| bg[c].abs_diff(ink[c])).max().unwrap() as f32;
        rgb.chunks(3)
            .map(|p| {
                let off = (0..3).map(|c| p[c].abs_diff(bg[c])).max().unwrap() as f32;
                (off / span).min(1.0)
            })
            .collect()
    }

    fn cut(&self, rgb: &[u8], corner: Corner) -> Option<f32> {
        let cov = self.coverage(rgb);
        let at = |x: usize, y: usize| cov[y * SIDE + x];
        let rows: Vec<usize> = (0..SIDE)
            .filter(|&y| (0..SIDE).any(|x| at(x, y) >= 0.5))
            .collect();
        let cols: Vec<usize> = (0..SIDE)
            .filter(|&x| (0..SIDE).any(|y| at(x, y) >= 0.5))
            .collect();
        let (y0, x0) = match corner {
            Corner::TopLeft => (*rows.first()?, *cols.first()?),
            Corner::BottomRight => (
                (*rows.last()? + 1).checked_sub(SQUARE)?,
                (*cols.last()? + 1).checked_sub(SQUARE)?,
            ),
        };
        (y0 + SQUARE <= SIDE && x0 + SQUARE <= SIDE).then(|| {
            (y0..y0 + SQUARE)
                .flat_map(|y| (x0..x0 + SQUARE).map(move |x| (x, y)))
                .map(|(x, y)| 1.0 - at(x, y))
                .sum()
        })
    }
}

#[derive(Clone, Copy, Debug)]
enum Corner {
    TopLeft,
    BottomRight,
}

fn png(fill: &str, w: u32, h: u32) -> Vec<u8> {
    let pixel: [u8; 4] = match fill {
        "red" => [255, 0, 0, 255],
        _ => [0, 0, 0, 0],
    };
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixel.repeat((w * h) as usize))
        .unwrap();
    out
}

fn sources(html: &str) -> Vec<(String, u32, u32)> {
    html.split("<img ")
        .skip(1)
        .map(|tag| {
            let tag = format!(" {tag}");
            let attr = |name: &str| {
                let start = tag.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
                tag[start..start + tag[start..].find('"').unwrap()].to_string()
            };
            (
                attr("src"),
                attr("width").parse().unwrap(),
                attr("height").parse().unwrap(),
            )
        })
        .collect()
}

fn render(fonts: &Fonts, html: &str, layout: &Layout) -> Rendered {
    let media = Media::new(
        sources(html)
            .into_iter()
            .map(|(url, w, h)| (url, Fetched::Loaded(png(&layout.fill, w, h).into()))),
    );
    let opts = Options {
        media,
        page_y: layout.page_y.rem_euclid(1.0),
        ..Options::new(layout.width, layout.theme())
    };
    render_markdown(fonts, html, &opts).unwrap()
}

fn each_layout(check: impl Fn(&Layout, &Rendered, &Fonts) -> Option<String>) {
    let fixture: Fixture = json(FIXTURE);
    let fonts = all_fonts();
    let failures: Vec<String> = fixture
        .layouts
        .iter()
        .filter_map(|layout| check(layout, &render(&fonts, &fixture.html, layout), &fonts))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_private_upload_image_takes_github_s_rounded_corners_and_muted_background() {
    each_layout(|layout, out, fonts| {
        let pm = rasterize(fonts, &out.list, DPR, &Limits::default()).unwrap();
        let image = out.geometry.images[0];
        let crop = |x0: usize, y0: usize| -> Vec<u8> {
            (y0..y0 + SIDE)
                .flat_map(|y| (x0..x0 + SIDE).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let i = (y * pm.width as usize + x) * 4;
                    pm.rgba[i..i + 3].to_vec()
                })
                .collect()
        };
        let clamp = |v: f32, size: u32| (v.max(0.0) as usize).min(size as usize - SIDE);
        let tl = crop(
            clamp((image.x * DPR).floor() - MARGIN as f32, pm.width),
            clamp((image.y * DPR).floor() - MARGIN as f32, pm.height),
        );
        let br = crop(
            clamp(
                ((image.x + image.w) * DPR).ceil() + MARGIN as f32 - SIDE as f32,
                pm.width,
            ),
            clamp(
                ((image.y + image.h) * DPR).ceil() + MARGIN as f32 - SIDE as f32,
                pm.height,
            ),
        );
        let off: Vec<String> = [
            (Corner::TopLeft, &tl, &layout.corners.tl),
            (Corner::BottomRight, &br, &layout.corners.br),
        ]
        .into_iter()
        .filter_map(|(corner, ours, theirs)| {
            let ours = layout.cut(ours, corner);
            let theirs = layout.cut(&STANDARD.decode(theirs).unwrap(), corner);
            let near =
                matches!((ours, theirs), (Some(a), Some(b)) if (a - b).abs() <= CUT_TOLERANCE);
            (!near).then(|| format!("{corner:?} cuts {ours:?} device px, github {theirs:?}"))
        })
        .collect();
        (!off.is_empty()).then(|| format!("{}: {}", layout.name(), off.join(", ")))
    });
}

#[test]
fn a_private_upload_image_lays_out_like_github_and_reports_no_loss() {
    each_layout(|layout, out, _| {
        let near = |a: f32, b: f32| (a - b).abs() <= EDGE;
        let sized = out.geometry.images.len() == layout.images.len()
            && out
                .geometry
                .images
                .iter()
                .zip(&layout.images)
                .all(|(a, b)| near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h));
        (!sized || !out.report.warnings.is_empty()).then(|| {
            format!(
                "{}: images {:?} against {:?}, warnings {:?}",
                layout.name(),
                out.geometry.images,
                layout.images,
                out.report.warnings
            )
        })
    });
}

#[test]
fn an_image_takes_its_declared_aspect_ratio_over_its_natural_one_like_github() {
    let fixture: Fixture = json(FIXTURE);
    let fonts = all_fonts();
    let d = &fixture.declared;
    let (w, h) = d.natural;
    let failures: Vec<String> = d
        .layouts
        .iter()
        .filter_map(|layout| {
            let media = Media::new(
                sources(&d.html)
                    .into_iter()
                    .map(|(url, _, _)| (url, Fetched::Loaded(png("red", w, h).into()))),
            );
            let theme = match layout.theme.as_str() {
                "dark" => Theme::Dark,
                _ => Theme::Light,
            };
            let opts = Options {
                media,
                page_y: layout.page_y.rem_euclid(1.0),
                ..Options::new(layout.width, theme)
            };
            let out = render_markdown(&fonts, &d.html, &opts).unwrap();
            let near = |a: f32, b: f32| (a - b).abs() <= EDGE;
            let sized = out.geometry.images.len() == layout.images.len()
                && out
                    .geometry
                    .images
                    .iter()
                    .zip(&layout.images)
                    .all(|(a, b)| {
                        near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h)
                    });
            (!sized).then(|| {
                format!(
                    "{} at {} px: images {:?} against {:?}",
                    layout.theme, layout.width, out.geometry.images, layout.images
                )
            })
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
