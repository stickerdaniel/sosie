mod common;

use base64::{prelude::BASE64_STANDARD as BASE64, Engine as _};
use common::{all_fonts, decode_png, json, read};
use cpu_time::ThreadTime;
use serde::Deserialize;
use sosie_core::github::markdown::Options;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{render_markdown, Dispatch, Rendered, WarningCode};
use sosie_core::paint::mip;
use sosie_core::{
    decode_media, rasterize, Bitmap, Fonts, ImageError, Item, Limits, Pack, Rect, Theme,
};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Deserialize)]
struct Fixture {
    #[serde(rename = "bodyHtml")]
    body_html: String,
    media: BTreeMap<String, String>,
}

fn fixture(key: &str) -> Fixture {
    json(&format!("tests/fixtures/github/markdown/{key}.json"))
}

fn pinned(file: &str) -> Vec<u8> {
    read(&format!("tests/fixtures/github/media/{file}"))
}

fn loaded(f: &Fixture) -> Media {
    Media::new(
        f.media
            .iter()
            .map(|(url, file)| (url.clone(), Fetched::Loaded(pinned(file).into()))),
    )
}

fn with(f: &Fixture, fetched: impl Fn(&str) -> Option<Fetched>) -> Media {
    Media::new(
        f.media
            .iter()
            .filter_map(|(url, file)| fetched(file).map(|b| (url.clone(), b))),
    )
}

fn render(fonts: &Fonts, f: &Fixture, theme: Theme, media: Media) -> Rendered {
    let opts = Options {
        media,
        ..Options::new(454.0, theme)
    };
    render_markdown(fonts, &f.body_html, &opts).unwrap()
}

fn drawn(out: &Rendered) -> Vec<Arc<sosie_core::Bitmap>> {
    out.list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Image { bitmap, .. } => Some(bitmap.clone()),
            _ => None,
        })
        .collect()
}

fn placed(out: &Rendered) -> impl Iterator<Item = (u32, u32)> + '_ {
    let device = |v: f32| (v * 2.0).round() as u32;
    out.list.items.iter().filter_map(move |i| match i {
        Item::Image { rect, .. } => Some((device(rect.w), device(rect.h))),
        _ => None,
    })
}

fn missing(out: &Rendered) -> bool {
    out.report
        .warnings
        .iter()
        .any(|w| w.code == WarningCode::MissingMedia)
}

fn texts(out: &Rendered) -> Vec<String> {
    out.geometry
        .texts
        .iter()
        .flat_map(|t| t.lines.iter().map(|l| l.text.clone()))
        .collect()
}

#[test]
fn an_image_draws_with_its_bytes_and_falls_back_to_its_alt_text_without() {
    let fonts = all_fonts();
    let f = fixture("f04-image");
    let present = render(&fonts, &f, Theme::Light, loaded(&f));
    assert!(
        present.report.warnings.is_empty(),
        "{:?}",
        present.report.warnings
    );
    assert_eq!(drawn(&present).len(), 1);
    assert!(present
        .outcomes
        .iter()
        .any(|o| o.element == "img" && o.dispatch == Dispatch::Drawn));
    assert_eq!(texts(&present), ["An image: "]);

    let absent = render(&fonts, &f, Theme::Light, Media::default());
    assert!(missing(&absent), "{:?}", absent.report.warnings);
    assert!(drawn(&absent).is_empty());
    assert_eq!(texts(&absent), ["An image: octocat"]);
}

#[test]
fn a_linked_image_directly_inside_a_panel_is_visible_only_when_open() {
    let fonts = all_fonts();
    let f = fixture("f04-image");
    let html = f.body_html.trim().strip_suffix("</p>").unwrap();
    let link = &html[html.find("<a ").unwrap()..];
    let opts = Options {
        media: loaded(&f),
        ..Options::new(390.0, Theme::Light)
    };
    for (open, images) in [("", 0), (" open", 1)] {
        let body = format!("<details{open}><summary>Panel</summary>{link}</details>");
        let out = render_markdown(&fonts, &body, &opts).unwrap();
        assert_eq!(drawn(&out).len(), images);
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    }
}

#[test]
fn a_broken_image_draws_the_icon_unless_it_has_a_size() {
    let fonts = all_fonts();
    let f = fixture("f04-image");
    let corrupt = with(&f, |_| {
        Some(Fetched::Loaded(Arc::from(
            &b"\x89PNG\r\n\x1a\nnot a png"[..],
        )))
    });
    let text = with(&f, |_| {
        Some(Fetched::Loaded(Arc::from(&b"not an image"[..])))
    });
    for media in [with(&f, |_| Some(Fetched::Broken)), corrupt, text] {
        let out = render(&fonts, &f, Theme::Light, media.clone());
        assert!(missing(&out), "{:?}", out.report.warnings);
        let icon = drawn(&out);
        assert_eq!(icon.len(), 1);
        assert_eq!((icon[0].width, icon[0].height), (32, 32));
        assert_eq!(texts(&out), ["An image: octocat"]);

        for (from, to) in [
            ("<img ", "<img width=\"40\" "),
            ("max-width: 100%;", "width: 40px; max-width: 100%;"),
        ] {
            let sized = Fixture {
                body_html: f.body_html.replace(from, to),
                media: f.media.clone(),
            };
            assert_ne!(sized.body_html, f.body_html);
            let out = render(&fonts, &sized, Theme::Light, media.clone());
            assert!(missing(&out), "{:?}", out.report.warnings);
            assert!(drawn(&out).is_empty());
            assert_eq!(texts(&out), ["An image: octocat"]);
        }
    }
}

#[test]
fn a_themed_picture_draws_the_source_of_the_theme_being_drawn() {
    let fonts = all_fonts();
    let f = fixture("i08-themed-picture");
    let light = pinned("0c6b8616615afade534f212217e88d35f47b29233cb5713904c211e67441df0f.png");
    let dark = pinned("2f3b2a07352d367f282dec854dace5d9ee7fc5c5aa8b87efe1148dbdb61df6ca.png");
    let limits = Limits::default();
    for (theme, bytes) in [(Theme::Light, &light), (Theme::Dark, &dark)] {
        let out = render(&fonts, &f, theme, loaded(&f));
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
        assert_eq!(*drawn(&out)[0], decode_media(bytes, &limits).unwrap());
    }
    let only_light = with(&f, |file| {
        (file == "0c6b8616615afade534f212217e88d35f47b29233cb5713904c211e67441df0f.png")
            .then(|| Fetched::Loaded(light.clone().into()))
    });
    let out = render(&fonts, &f, Theme::Dark, only_light);
    assert!(missing(&out), "{:?}", out.report.warnings);
    assert!(drawn(&out).is_empty());
}

#[test]
fn a_quoted_themed_picture_reports_only_actual_media_loss() {
    let fonts = all_fonts();
    let mut f = fixture("i08-themed-picture");
    f.body_html = format!("<blockquote>\n{}\n</blockquote>", f.body_html);
    let present = render(&fonts, &f, Theme::Light, loaded(&f));
    assert!(
        present.report.warnings.is_empty(),
        "{:?}",
        present.report.warnings
    );
    assert_eq!(drawn(&present).len(), 1);

    let absent = render(&fonts, &f, Theme::Light, Media::default());
    assert!(missing(&absent));
    assert!(absent
        .report
        .warnings
        .iter()
        .all(|w| w.code == WarningCode::MissingMedia));
    assert!(drawn(&absent).is_empty());
}

#[test]
fn a_themed_picture_fits_the_comment_body_without_growing_past_its_natural_size() {
    let fonts = all_fonts();
    let f = fixture("i08-themed-picture");
    for theme in [Theme::Light, Theme::Dark] {
        for (width, expected) in [(294.0, (293.953125, 88.1875)), (454.0, (320.0, 96.0))] {
            let opts = Options {
                media: loaded(&f),
                ..Options::new(width, theme)
            };
            let out = render_markdown(&fonts, &f.body_html, &opts).unwrap();
            assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
            let image = out.geometry.images[0];
            let size = (f64::from(image.w), f64::from(image.h));
            assert_eq!(size, expected, "{theme:?} at {width}");
        }
    }
}

#[test]
fn themed_pictures_fit_chromiums_table_cells() {
    let fonts = all_fonts();
    let f = fixture("i08-themed-picture");
    let picture = f.body_html.replace('\n', "");
    let body = |content: &str| format!("<tr><th>heading</th></tr><tr><td>{content}</td></tr>");
    let head =
        format!("<tr><th>{picture}</th><th>heading</th></tr><tr><td>left</td><td>right</td></tr>");
    let pipe = |other: &str| {
        format!(
            "<thead><tr><th>heading</th><th>other</th></tr></thead>\
                 <tbody><tr><td>{picture}</td><td>{other}</td></tr></tbody>"
        )
    };
    let fixed = picture.replace("<img ", "<img height=\"120\" ");
    let paragraph = body(&format!("<p dir=\"auto\">{picture}</p>"));
    for (rows, width, expected, overflow) in [
        (body(&picture), 294.0, (265.984375, 79.796875), false),
        (head, 294.0, (181.875, 54.5625), false),
        (pipe("more"), 294.0, (200.40625, 60.125), false),
        (body(&picture), 454.0, (320.0, 96.0), false),
        (body(&fixed), 294.0, (266.0, 120.0), false),
        (paragraph, 294.0, (265.984375, 79.796875), false),
        (
            pipe(&"unbreakable".repeat(7)),
            294.0,
            (57.078125, 17.125),
            true,
        ),
    ] {
        let html = format!("<markdown-accessiblity-table><table role=\"table\">{rows}</table></markdown-accessiblity-table>");
        for theme in [Theme::Light, Theme::Dark] {
            let opts = Options {
                media: loaded(&f),
                ..Options::new(width, theme)
            };
            let out = render_markdown(&fonts, &html, &opts).unwrap();
            let image = out.geometry.images[0];
            let size = (f64::from(image.w), f64::from(image.h));
            assert_eq!(size, expected, "{theme:?} at {width}");
            let warnings: Vec<_> = out
                .report
                .warnings
                .iter()
                .map(|w| (w.code, w.element.as_str()))
                .collect();
            let clipped = [(WarningCode::OverflowClipped, "table")];
            assert_eq!(warnings, if overflow { &clipped[..] } else { &[] });
        }
    }
}

#[test]
fn a_wide_picture_fits_the_table_within_one_decode_and_a_reduced_bitmap_budget() {
    let fonts = all_fonts();
    let f = fixture("i08-themed-picture");
    let wide = fixture("i05-wide");
    let bytes = pinned(wide.media.values().next().unwrap());
    let picture = f.body_html.replace('\n', "");
    let table = format!(
        "<table><tbody><tr><td>{picture}</td><td><p>{picture}</p></td></tr></tbody></table>"
    );
    let html = format!("{table}<blockquote>{table}</blockquote>");
    let opts = Options {
        media: with(&f, |_| Some(Fetched::Loaded(bytes.clone().into()))),
        limits: Limits {
            max_media_decoded: 1200 * 240 * 4,
            max_media_retained: 600 * 120 * 4,
            ..Limits::default()
        },
        ..Options::new(294.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    assert_eq!(out.geometry.images.len(), 4);
}

fn flat_png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![0x80; width as usize * height as usize])
        .unwrap();
    writer.finish().unwrap();
    out
}

fn picture(url: &str) -> String {
    format!(
        r#"<themed-picture data-catalyst-inline="true"><picture><img alt="card" src="{url}"></picture></themed-picture>"#
    )
}

fn row(cells: &[String]) -> String {
    let cells: String = cells.iter().map(|c| format!("<td>{c}</td>")).collect();
    format!("<table><tbody><tr>{cells}</tr></tbody></table>")
}

#[test]
fn three_large_pictures_in_one_row_all_draw_at_the_size_of_their_column() {
    let fonts = all_fonts();
    let bytes = Arc::<[u8]>::from(flat_png(4096, 3900));
    let urls = ["a", "b", "c"].map(|n| format!("https://camo.githubusercontent.com/{n}"));
    let opts = Options {
        media: Media::new(
            urls.iter()
                .map(|u| (u.clone(), Fetched::Loaded(bytes.clone()))),
        ),
        ..Options::new(1200.0, Theme::Light)
    };
    for wrap in ["", "p"] {
        let cells = urls.each_ref().map(|u| match wrap {
            "" => picture(u),
            tag => format!("<{tag}>{}</{tag}>", picture(u)),
        });
        let out = render_markdown(&fonts, &row(&cells), &opts).unwrap();
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
        let widths: Vec<_> = out.geometry.images.iter().map(|r| r.w.round()).collect();
        assert_eq!(widths, [373.0; 3], "{wrap}");
        let sizes: Vec<_> = drawn(&out).iter().map(|b| (b.width, b.height)).collect();
        let boxes: Vec<_> = placed(&out).collect();
        assert_eq!(sizes, boxes, "{wrap}");
    }
}

#[test]
fn an_image_at_three_widths_is_decoded_once() {
    let fonts = all_fonts();
    let url = "https://camo.githubusercontent.com/shot";
    let opts = Options {
        dpr: 1.0,
        media: Media::new([(url.to_string(), Fetched::Loaded(flat_png(2880, 180).into()))]),
        ..Options::new(1300.0, Theme::Light)
    };
    let image = |width: u32| {
        format!(r#"<img src="{url}" width="{width}" alt="" style="max-width: 100%;">"#)
    };
    let html = format!("<p>{}{}{}</p>", image(800), image(1000), image(1200));
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    let shown = drawn(&out);
    assert_eq!(shown.len(), 3);
    assert!(shown.iter().all(|b| Arc::ptr_eq(b, &shown[0])));
}

#[test]
fn an_image_of_16_million_pixels_is_drawn_also_when_one_side_is_long() {
    let fonts = all_fonts();
    let url = "https://camo.githubusercontent.com/long";
    for (width, height, shown) in [
        (4_160, 2_640, true),
        (16_384, 976, true),
        (976, 16_384, true),
        (977, 16_384, false),
        (16_385, 10, false),
        (10, 16_385, false),
    ] {
        let bytes = flat_png(width, height);
        let opts = Options {
            media: Media::new([(url.to_string(), Fetched::Loaded(bytes.into()))]),
            ..Options::new(800.0, Theme::Light)
        };
        let html = format!(
            r#"<p><a href="{url}"><img src="{url}" alt="long" style="max-width: 100%;"></a></p>"#
        );
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert_eq!(drawn(&out).len(), usize::from(shown), "{width} x {height}");
        assert_eq!(missing(&out), !shown, "{width} x {height}");
    }
}

fn noise_png(width: u32, height: u32, color: png::ColorType, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    let data: Vec<u8> = (0..width as usize * height as usize * color.samples())
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn an_image_scaled_while_it_decodes_draws_the_pixels_of_the_whole_image() {
    let fonts = all_fonts();
    let colors = [
        png::ColorType::Rgb,
        png::ColorType::Rgba,
        png::ColorType::Grayscale,
        png::ColorType::GrayscaleAlpha,
    ];
    let sizes = [
        (1201, 803),
        (2000, 1250),
        (1000, 77),
        (3, 2000),
        (911, 1),
        (1, 1),
    ];
    let area = |b: &sosie_core::Bitmap| b.width * b.height;
    let mut smaller = 0;
    for (n, (&(width, height), color)) in sizes
        .iter()
        .flat_map(|s| colors.map(|c| (s, c)))
        .enumerate()
    {
        let bytes = noise_png(width, height, color, n as u32 + 7);
        let bytes = with_exif(&bytes, &oriented((n as u32 + 4) % 8 + 1));
        let url = "https://camo.githubusercontent.com/noise.png";
        let media = [(url.to_string(), Fetched::Loaded(bytes.clone().into()))];
        for (css, dpr) in [(454.0, 2.0), (301.0, 1.0), (333.0, 3.0), (454.0, 1.5)] {
            let opts = Options {
                dpr,
                page_y: 0.5,
                media: Media::new(media.clone()),
                ..Options::new(css, Theme::Light)
            };
            let html = format!(
                r#"<p>a</p><p><a href="{url}"><img src="{url}" alt="" style="max-width: 100%;"></a></p>"#
            );
            let out = render_markdown(&fonts, &html, &opts).unwrap();
            let whole = decode_media(&bytes, &Limits::default()).unwrap();
            let mut list = out.list.clone();
            for item in &mut list.items {
                if let Item::Image { rect, bitmap, .. } = item {
                    let device = |v: f32| (v * dpr).round() as u32;
                    let level = mip(whole.clone(), device(rect.w), device(rect.h));
                    smaller += u32::from(area(bitmap) < area(&level));
                    *bitmap = Arc::new(level);
                }
            }
            let draw = |list| rasterize(&fonts, list, dpr, &Limits::default()).unwrap();
            let at = format!("{width} x {height} {color:?} at {css} px, dpr {dpr}");
            assert!(draw(&out.list) == draw(&list), "{at}");
        }
    }
    assert!(smaller >= 12, "{smaller}");
}

#[test]
fn a_picture_sharpens_when_a_corrupt_neighbour_leaves_it_more_room() {
    let fonts = all_fonts();
    let good = flat_png(1200, 240);
    let mut corrupt = good.clone();
    let crc = corrupt.len() - 13;
    corrupt[crc] ^= 0xff;
    let urls = ["good", "bad"].map(|n| format!("https://camo.githubusercontent.com/{n}"));
    let media = Media::new(
        urls.iter()
            .cloned()
            .zip([good, corrupt].map(|b| Fetched::Loaded(b.into()))),
    );
    let opts = Options {
        media,
        ..Options::new(600.0, Theme::Light)
    };
    for wrap in [["", ""], ["<p>", "</p>"]] {
        let cells = urls
            .each_ref()
            .map(|u| format!("{}{}{}", wrap[0], picture(u), wrap[1]));
        let out = render_markdown(&fonts, &row(&cells), &opts).unwrap();
        assert!(missing(&out));
        let shown = placed(&out).next().unwrap();
        assert!(shown.0 > 600, "{shown:?}");
        let bitmap = &drawn(&out)[0];
        assert_eq!((bitmap.width, bitmap.height), shown, "{wrap:?}");
    }
}

#[test]
fn a_later_corrupt_image_does_not_displace_a_picture() {
    let fonts = all_fonts();
    let f = fixture("i08-themed-picture");
    let wide = fixture("i05-wide");
    let bytes = Arc::<[u8]>::from(pinned(wide.media.values().next().unwrap()));
    let mut corrupt = pinned(f.media.values().next().unwrap());
    let crc = corrupt.len() - 13;
    corrupt[crc] ^= 0xff;
    let url = "https://camo.githubusercontent.com/broken.png";
    let media = Media::new(
        f.media
            .keys()
            .chain(wide.media.keys())
            .map(|u| (u.clone(), Fetched::Loaded(bytes.clone())))
            .chain([(url.to_string(), Fetched::Loaded(corrupt.into()))]),
    );
    let picture = f.body_html.replace('\n', "");
    let second = f.media.keys().fold(picture.clone(), |html, source| {
        html.replace(source, wide.media.keys().next().unwrap())
    });
    let source = wide.media.keys().next().unwrap();
    let plain = format!("<a href=\"{source}\"><img src=\"{source}\" width=\"250\"></a>");
    let full = 1200 * 240 * 4;
    let half = 600 * 120 * 4;
    let broken = 320 * 96 * 4;
    for (next, max_media_decoded, max_media_retained) in [
        (&second, 2 * full + broken, 2 * half),
        (&second, 2 * full, full),
        (&plain, 2 * full + broken, full),
    ] {
        let html = format!(
            "<table><tr><td>{picture}</td></tr><tr><td>{next}</td></tr>\
             <tr><td><a href=\"{url}\"><img src=\"{url}\" width=\"900\"></a></td></tr></table>"
        );
        let opts = Options {
            media: media.clone(),
            limits: Limits {
                max_media_decoded,
                max_media_retained,
                ..Limits::default()
            },
            ..Options::new(294.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert_eq!(out.geometry.images.len(), 2, "{max_media_decoded}");
        assert!((265.0..=266.0).contains(&out.geometry.images[0].w));
        assert_eq!(out.report.warnings.len(), 1);
        assert_eq!(out.report.warnings[0].element, "img");
        assert!(missing(&out));
    }
}

#[test]
fn a_clipped_table_keeps_the_resolution_of_the_visible_picture_area() {
    let fonts = all_fonts();
    let f = fixture("i08-themed-picture");
    let wide = fixture("i05-wide");
    let bytes = pinned(wide.media.values().next().unwrap());
    let picture = f.body_html.replace('\n', "");
    let opts = Options {
        media: with(&f, |_| Some(Fetched::Loaded(bytes.clone().into()))),
        ..Options::new(294.0, Theme::Light)
    };
    let heading = "W".repeat(96);
    let one = 1200 * 240 * 4;
    for body in [picture.clone(), format!("<p>{picture}</p>")] {
        let html = format!(
            "<table><tbody><tr><td>{body}</td></tr><tr><th>{heading}</th></tr></tbody></table>"
        );
        for (decoded, retained) in [(one, 2 * one), (2 * one, one)] {
            let opts = Options {
                limits: Limits {
                    max_media_decoded: decoded,
                    max_media_retained: retained,
                    ..Limits::default()
                },
                ..opts.clone()
            };
            let out = render_markdown(&fonts, &html, &opts).unwrap();
            assert!(!missing(&out), "{decoded} decoded, {retained} retained");
            assert!(out.geometry.images[0].w > 600.0);
            assert_eq!(*drawn(&out)[0], decode_media(&bytes, &opts.limits).unwrap());
        }
    }
}

#[test]
fn two_columns_share_one_decode_but_size_the_picture_independently() {
    let fonts = all_fonts();
    let f = fixture("i08-themed-picture");
    let picture = f.body_html.replace('\n', "");
    let html = format!(
        "<table><thead><tr><th>heading</th><th>other</th></tr></thead>\
         <tbody><tr><td>{picture}</td><td>{picture}</td></tr></tbody></table>"
    );
    let opts = Options {
        media: loaded(&f),
        limits: Limits {
            max_media_decoded: 320 * 96 * 4,
            ..Limits::default()
        },
        ..Options::new(294.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    let sizes: Vec<_> = out
        .geometry
        .images
        .iter()
        .map(|r| (f64::from(r.w), f64::from(r.h)))
        .collect();
    assert_eq!(sizes, [(126.296875, 37.890625), (112.65625, 33.796875)]);
}

fn image_rect(key: &str, width: f32) -> Rect {
    let fonts = all_fonts();
    let f = fixture(key);
    let opts = Options {
        media: loaded(&f),
        ..Options::new(width, Theme::Light)
    };
    let out = render_markdown(&fonts, &f.body_html, &opts).unwrap();
    assert!(
        out.report.warnings.is_empty(),
        "{key}: {:?}",
        out.report.warnings
    );
    out.geometry.images[0]
}

#[test]
fn an_image_takes_its_attribute_size_and_stays_inside_the_container() {
    let wide = image_rect("i05-wide", 358.0);
    let height = (358.0f32 / 5.0 * 64.0).floor() / 64.0;
    assert_eq!((wide.w, wide.h), (height * 5.0, height));
    let natural = image_rect("i02-image-alone", 358.0);
    assert_eq!((natural.w, natural.h), (240.0, 160.0));
    let width = image_rect("i06-raw-width", 358.0);
    assert_eq!(
        (width.w, width.h),
        (200.0, (200.0f32 * 160.0 / 240.0 * 64.0).floor() / 64.0)
    );
    let height = image_rect("i07-raw-height", 358.0);
    assert_eq!((height.w, height.h), (75.0, 50.0));
}

#[test]
fn an_image_in_em_follows_the_text_around_it() {
    let mut f = fixture("i02-image-alone");
    let url = f.media.keys().next().unwrap();
    let image = |style: &str| {
        format!(r#"<a href="{url}"><img src="{url}" style="{style}; max-width: 100%;"></a>"#)
    };
    let (tall, wide) = (image("height: 1em"), image("width: 3em"));
    f.body_html = format!(
        "<p>a {tall}</p><h1>b {tall}</h1><p>c {wide}</p><table><tbody><tr><td>d {tall}</td></tr></tbody></table>"
    );
    let out = render(&all_fonts(), &f, Theme::Light, loaded(&f));
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    let sizes: Vec<_> = out.geometry.images.iter().map(|r| (r.w, r.h)).collect();
    assert_eq!(
        sizes,
        [(21.0, 14.0), (42.0, 28.0), (42.0, 28.0), (21.0, 14.0)]
    );
}

#[test]
fn an_emoji_image_centers_on_the_middle_of_the_x_height() {
    let fonts = all_fonts();
    let f = fixture("i10-emoji-image");
    let out = render(&fonts, &f, Theme::Light, loaded(&f));
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    let [a, b] = out.geometry.images[..] else {
        panic!("two emoji images expected: {:?}", out.geometry.images)
    };
    assert_eq!((a.w, a.h, b.w, b.h), (14.0, 14.0, 14.0, 14.0));
    assert_eq!(a.y, b.y);
    assert!(
        a.y > 0.0 && a.y + a.h <= out.report.height,
        "{a:?} in {}",
        out.report.height
    );
}

#[test]
fn text_beside_an_image_keeps_its_words_and_no_replacement_character() {
    let fonts = all_fonts();
    let f = fixture("i01-image-in-text");
    let out = render(&fonts, &f, Theme::Light, loaded(&f));
    let joined = texts(&out)
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(!joined.contains('\u{fffc}'), "{joined:?}");
    assert!(joined.starts_with("Text before the image"), "{joined:?}");
    assert!(joined.contains("and text after it"), "{joined:?}");
    let literal = Fixture {
        body_html: f.body_html.replace("Text before", "Text \u{fffc} before"),
        media: f.media.clone(),
    };
    let kept = texts(&render(&fonts, &literal, Theme::Light, loaded(&f))).join(" ");
    assert!(kept.contains('\u{fffc}'), "{kept:?}");
}

#[test]
fn a_two_frame_gif_draws_its_first_frame() {
    let gif = read("tests/fixtures/images/two-frames.gif");
    let bitmap = decode_media(&gif, &Limits::default()).unwrap();
    assert_eq!((bitmap.width, bitmap.height), (120, 80));
    assert_eq!(&bitmap.premultiplied[..4], &[246, 248, 250, 255]);
}

#[test]
fn an_image_past_the_media_limits_is_absent() {
    let fonts = all_fonts();
    let f = fixture("i02-image-alone");
    let small = Limits {
        max_media_side: 200,
        ..Limits::default()
    };
    let opts = Options {
        media: loaded(&f),
        limits: small,
        ..Options::new(454.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &f.body_html, &opts).unwrap();
    assert!(missing(&out), "{:?}", out.report.warnings);
    assert!(drawn(&out).is_empty());
}

#[test]
fn images_past_the_retained_budget_are_absent_in_body_order() {
    let fonts = all_fonts();
    let first = fixture("i01-image-in-text");
    let second = fixture("i02-image-alone");
    let one = 240 * 160 * 4;
    let html = format!("{}{}", first.body_html, second.body_html);
    let media = Media::new(
        [&first, &second]
            .into_iter()
            .flat_map(|f| &f.media)
            .map(|(url, file)| (url.clone(), Fetched::Loaded(pinned(file).into()))),
    );
    let opts = Options {
        media,
        limits: Limits {
            max_media_retained: one,
            ..Limits::default()
        },
        ..Options::new(454.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    assert_eq!(drawn(&out).len(), 1);
    assert_eq!(out.media.retained, one);
    assert!(missing(&out), "{:?}", out.report.warnings);
    let lines = texts(&out).join(" ");
    assert!(lines.contains("card alone"), "{lines:?}");
    assert!(!lines.contains("card in text"), "{lines:?}");
}

#[test]
fn an_svg_image_draws_and_other_markup_shows_the_icon() {
    let fonts = all_fonts();
    let f = fixture("f04-image");
    let answer = |body: &'static [u8]| with(&f, move |_| Some(Fetched::Loaded(Arc::from(body))));
    let svg = answer(b"<!-- logo -->\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
    let out = render(&fonts, &f, Theme::Light, svg);
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    let empty = drawn(&out);
    assert_eq!(empty.len(), 1);
    assert_eq!((empty[0].width, empty[0].height), (600, 300));
    assert!(empty[0].premultiplied.iter().all(|&v| v == 0));
    assert_eq!(texts(&out), ["An image: "]);
    let error = answer(b"<?xml version=\"1.0\"?><Error><Code>AccessDenied</Code></Error>");
    let out = render(&fonts, &f, Theme::Light, error);
    assert_eq!(drawn(&out).len(), 1);
    let page = answer(b"<!DOCTYPE html><html><body><svg viewBox=\"0 0 1 1\"/></body></html>");
    let out = render(&fonts, &f, Theme::Light, page);
    assert_eq!(drawn(&out).len(), 1);
    for bytes in [
        &b"<?xml version=\"1.0\"?><svgError>Access denied</svgError>"[..],
        &b"<svg"[..],
    ] {
        let out = render(&fonts, &f, Theme::Light, answer(bytes));
        assert_eq!(drawn(&out).len(), 1);
    }
}

#[test]
fn a_refused_image_repeated_spends_no_further_decode() {
    let fonts = all_fonts();
    let card = fixture("i01-image-in-text");
    let octocat = fixture("f04-image");
    let html = format!("{}{}{}", card.body_html, card.body_html, octocat.body_html);
    let media = Media::new(
        [&card, &octocat]
            .into_iter()
            .flat_map(|f| &f.media)
            .map(|(url, file)| (url.clone(), Fetched::Loaded(pinned(file).into()))),
    );
    let (card_bytes, octocat_bytes) = (240 * 160 * 4, 64 * 64 * 4);
    let opts = Options {
        media,
        limits: Limits {
            max_media_retained: octocat_bytes,
            max_media_decoded: 2 * card_bytes + octocat_bytes - 4,
            ..Limits::default()
        },
        ..Options::new(454.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    let images = drawn(&out);
    assert_eq!(images.len(), 1);
    assert_eq!((images[0].width, images[0].height), (64, 64));
}

#[test]
fn a_closed_panel_in_a_cell_spends_no_media_budget() {
    let fonts = all_fonts();
    let f = fixture("f04-image");
    let opts = Options {
        media: loaded(&f),
        ..Options::new(324.0, Theme::Light)
    };
    for (open, bytes) in [("", 0), (" open", 64 * 64 * 4)] {
        let html = format!(
            "<table><tr><td><details{open}><summary>Image</summary>{}</details></td></tr></table>",
            f.body_html
        );
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
        assert_eq!(out.media.decoded, bytes);
        assert_eq!(out.media.retained, bytes);
        assert_eq!(drawn(&out).len(), usize::from(bytes > 0));
        let image = out.outcomes.iter().find(|o| o.element == "img").unwrap();
        assert_eq!(image.dispatch == Dispatch::Hidden, open.is_empty());
    }
}

#[test]
fn a_repeated_image_decodes_once_within_the_decode_budget() {
    let fonts = all_fonts();
    let f = fixture("i01-image-in-text");
    let html = format!("{}{}{}", f.body_html, f.body_html, f.body_html);
    let render_with = |decoded: u64| {
        let opts = Options {
            media: loaded(&f),
            limits: Limits {
                max_media_decoded: decoded,
                ..Limits::default()
            },
            ..Options::new(454.0, Theme::Light)
        };
        render_markdown(&fonts, &html, &opts).unwrap()
    };
    let one = 240 * 160 * 4;
    let out = render_with(one);
    assert_eq!(drawn(&out).len(), 3);
    assert_eq!(out.media.decoded, one);
    assert!(drawn(&render_with(one - 4)).is_empty());
    let none = render_with(0);
    assert!(drawn(&none).is_empty());
    assert!(missing(&none), "{:?}", none.report.warnings);
}

fn linked(urls: &[String]) -> String {
    urls.iter()
        .map(|u| {
            format!(
                "<p><a href=\"{u}\"><img src=\"{u}\" alt=\"g\" style=\"max-width: 100%;\"></a></p>"
            )
        })
        .collect()
}

fn gif(screen: (u16, u16), frame: (u16, u16)) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder =
            gif::Encoder::new(&mut out, screen.0, screen.1, &[0, 0, 0, 255, 255, 255]).unwrap();
        let pixels = vec![1u8; usize::from(frame.0) * usize::from(frame.1)];
        let frame = gif::Frame {
            width: frame.0,
            height: frame.1,
            buffer: pixels.into(),
            ..gif::Frame::default()
        };
        encoder.write_frame(&frame).unwrap();
    }
    out
}

#[test]
fn a_gif_frame_counts_its_own_size_against_the_limits() {
    let wide = gif((1, 1), (20000, 1));
    assert!(matches!(
        decode_media(&wide, &Limits::default()),
        Err(ImageError::Limit(_))
    ));
    let fonts = all_fonts();
    let big = Arc::<[u8]>::from(gif((1, 1), (1000, 1000)));
    let urls: Vec<String> = (0..5)
        .map(|i| format!("https://camo.githubusercontent.com/g{i}"))
        .collect();
    let opts = Options {
        media: Media::new(
            urls.iter()
                .map(|u| (u.clone(), Fetched::Loaded(big.clone()))),
        ),
        limits: Limits {
            max_media_decoded: 10_000_000,
            ..Limits::default()
        },
        ..Options::new(454.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &linked(&urls), &opts).unwrap();
    assert_eq!(out.media.decoded, 2 * 4_000_004);
    assert_eq!(drawn(&out).len(), 2);
    assert!(missing(&out), "{:?}", out.report.warnings);
}

#[test]
fn a_failed_decode_keeps_its_cost_charged() {
    let mut corrupt = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut corrupt, 1000, 1000);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![7u8; 1000 * 1000 * 4])
            .unwrap();
        writer.finish().unwrap();
    }
    let crc = corrupt.len() - 13;
    corrupt[crc] ^= 0xff;
    let fonts = all_fonts();
    let card = fixture("i01-image-in-text");
    let urls: Vec<String> = (0..2)
        .map(|i| format!("https://camo.githubusercontent.com/c{i}"))
        .collect();
    let corrupt = Arc::<[u8]>::from(corrupt);
    let media = Media::new(
        urls.iter()
            .map(|u| (u.clone(), Fetched::Loaded(corrupt.clone())))
            .chain(
                card.media
                    .iter()
                    .map(|(u, file)| (u.clone(), Fetched::Loaded(pinned(file).into()))),
            ),
    );
    let card_bytes = 240 * 160 * 4;
    let opts = Options {
        media,
        limits: Limits {
            max_media_decoded: 2 * 4_000_000 + card_bytes - 4,
            ..Limits::default()
        },
        ..Options::new(454.0, Theme::Light)
    };
    let html = format!("{}{}", linked(&urls), card.body_html);
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    assert_eq!(out.media.decoded, 2 * 4_000_000);
    let sizes: Vec<(u32, u32)> = drawn(&out).iter().map(|b| (b.width, b.height)).collect();
    assert_eq!(sizes, [(32, 32), (32, 32)]);
}

#[test]
fn a_wide_image_in_a_short_output_draws_the_same_on_native_and_web() {
    let fonts = all_fonts();
    let f = fixture("f04-image");
    let (url, file) = f.media.iter().next().unwrap();
    let html = format!(
        "<p><a href=\"{url}\"><img src=\"{url}\" width=\"9000\" height=\"1\" alt=\"a\"></a></p>"
    );
    for limits in [Limits::default(), Limits::web()] {
        let opts = Options {
            dpr: 2.0,
            limits,
            media: Media::new([(url.clone(), Fetched::Loaded(pinned(file).into()))]),
            ..Options::new(454.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert_eq!(drawn(&out).len(), 1, "{limits:?}");
        assert!(!missing(&out), "{:?}", out.report.warnings);
    }
}

#[test]
fn an_image_wider_than_any_output_shows_its_alt_text() {
    let fonts = all_fonts();
    let f = fixture("f04-image");
    let (url, file) = f.media.iter().next().unwrap();
    let html = format!(
        "<table><tbody><tr><td><a href=\"{url}\"><img src=\"{url}\" width=\"1000000000000000000\" alt=\"a\"></a></td></tr></tbody></table>"
    );
    let opts = Options {
        media: Media::new([(url.clone(), Fetched::Loaded(pinned(file).into()))]),
        ..Options::new(454.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    assert!(drawn(&out).is_empty());
    assert!(missing(&out), "{:?}", out.report.warnings);
}

#[test]
fn a_jpeg_has_the_pixels_of_chromium() {
    for name in ["420", "422", "440", "gray", "rgb", "cmyk", "ycck"] {
        let bytes = read(&format!("tests/fixtures/images/{name}.jpg"));
        let chromium = read(&format!("tests/fixtures/images/{name}-chromium.png"));
        let (width, height, expected) = decode_png(&chromium);
        let shown = decode_media(&bytes, &Limits::default()).unwrap();
        assert_eq!((shown.width, shown.height), (width, height));
        let pixels = shown.premultiplied.iter().zip(&expected);
        let off = pixels.map(|(a, b)| a.abs_diff(*b)).max();
        assert_eq!(off, Some(0), "{name}");
    }
}

fn with_exif(photo: &[u8], exif: &[u8]) -> Vec<u8> {
    let (at, block) = if photo.starts_with(b"\x89PNG") {
        let length = (exif.len() as u32).to_be_bytes();
        (33, [&length, &b"eXIf"[..], exif, &[0; 4]].concat())
    } else {
        let length = (exif.len() as u16 + 8).to_be_bytes();
        let start = [&[0xff, 0xe1][..], &length, b"Exif\0\0"].concat();
        (20, [&start, exif].concat())
    };
    let (head, rest) = photo.split_at(at);
    [head, &block, rest].concat()
}

fn directory(entries: &[(u16, u16, u32, u32)]) -> Vec<u8> {
    let mut out = (entries.len() as u16).to_be_bytes().to_vec();
    for &(tag, kind, count, value) in entries {
        out.extend(tag.to_be_bytes());
        out.extend(kind.to_be_bytes());
        out.extend(count.to_be_bytes());
        let value = if kind == 3 { value << 16 } else { value };
        out.extend(value.to_be_bytes());
    }
    out.extend([0; 4]);
    out
}

fn tiff(entries: &[(u16, u16, u32, u32)]) -> Vec<u8> {
    [b"MM\0\x2a\0\0\0\x08", &directory(entries)[..]].concat()
}

fn oriented(value: u32) -> Vec<u8> {
    tiff(&[(0x0112, 3, 1, value)])
}

fn shown(fonts: &Fonts, attributes: &str, bytes: Vec<u8>) -> (Rendered, Rect) {
    first_of(1, fonts, attributes, bytes)
}

fn first_of(count: usize, fonts: &Fonts, attributes: &str, bytes: Vec<u8>) -> (Rendered, Rect) {
    let url = "https://raw.githubusercontent.com/a/b/c/photo";
    let opts = Options {
        media: Media::new([(url.to_string(), Fetched::Loaded(bytes.into()))]),
        ..Options::new(454.0, Theme::Light)
    };
    let photo = format!(r#"<img src="{url}" {attributes} alt="" style="max-width: 100%;">"#);
    let html = format!("<p>{}</p>", photo.repeat(count));
    let out = render_markdown(fonts, &html, &opts).unwrap();
    let rect = out.list.items.iter().find_map(|i| match i {
        Item::Image { rect, .. } => Some(*rect),
        _ => None,
    });
    (out, rect.expect("the photo"))
}

fn levels_off(
    fonts: &Fonts,
    (out, rect): &(Rendered, Rect),
    (width, _, chromium): &(u32, u32, Vec<u8>),
    (left, top): (u32, u32),
) -> u8 {
    let ours = rasterize(fonts, &out.list, 2.0, &Limits::default()).unwrap();
    let [x, y, w, h] = [rect.x, rect.y, rect.w, rect.h].map(|v| (v * 2.0).round() as u32);
    let off = (0..h)
        .flat_map(|j| (0..w).map(move |i| (i, j)))
        .map(|(i, j)| {
            let own = &ours.rgba[((y + j) * ours.width + x + i) as usize * 4..][..3];
            let there = &chromium[((top + j) * width + left + i) as usize * 4..][..3];
            own.iter().zip(there).map(|(a, b)| a.abs_diff(*b)).max()
        });
    off.max().flatten().expect("the pixels of the photo")
}

#[test]
fn a_photo_is_turned_by_its_orientation_like_in_chromium() {
    let fonts = all_fonts();
    let photo = |kind: &str| read(&format!("tests/fixtures/images/photo.{kind}"));
    let (jpeg, png) = (photo("jpg"), photo("png"));
    let chromium = decode_png(&read("tests/fixtures/images/photo-chromium.png"));
    for origin in 1..=8 {
        let size = |w: u32, h: u32| {
            let (w, h) = if origin > 4 { (h, w) } else { (w, h) };
            format!(r#"width="{w}" height="{h}""#)
        };
        let rows = [
            (&jpeg, String::new()),
            (&png, size(54, 36)),
            (&jpeg, size(20, 13)),
        ];
        for (row, (photo, attributes)) in rows.into_iter().enumerate() {
            let turned = with_exif(photo, &oriented(origin));
            let at = ((origin - 1) * 120, row as u32 * 120);
            let most = levels_off(&fonts, &shown(&fonts, &attributes, turned), &chromium, at);
            let rounded = origin <= 4 && row == 2;
            let limit = if rounded { 255 / 16 } else { 1 };
            assert!(
                most <= limit,
                "orientation {origin}, row {row}: {most} levels"
            );
        }
    }
}

#[test]
fn a_smaller_jpeg_has_the_pixels_of_chromium() {
    let fonts = all_fonts();
    let whole = read("tests/fixtures/images/blocks.jpg");
    let chromium = decode_png(&read("tests/fixtures/images/blocks-chromium.png"));
    let at = whole.windows(2).position(|m| m == [0xff, 0xc0]).unwrap() + 5;
    let mut broken = whole.clone();
    broken[at..at + 4].copy_from_slice(&[0, 88, 0, 152]);
    let turned = with_exif(&whole, &oriented(6));
    for (name, photo, places) in [
        (
            "whole blocks",
            whole,
            &[(40, 24, 0), (20, 12, 26), (10, 6, 40)][..],
        ),
        ("half a block", broken, &[(38, 22, 48), (19, 11, 72)]),
        (
            "turned",
            turned,
            &[(24, 40, 85), (12, 20, 127), (6, 10, 149)],
        ),
    ] {
        for &(width, height, top) in places {
            let size = format!(r#"width="{width}" height="{height}""#);
            let image = shown(&fonts, &size, photo.clone());
            let most = levels_off(&fonts, &image, &chromium, (0, top * 2));
            assert!(most <= 1, "{name}, {size}: {most} levels");
        }
    }
}

#[test]
fn a_cut_jpeg_has_the_rows_of_chromium() {
    let fonts = all_fonts();
    let chromium = decode_png(&read("tests/fixtures/images/arrived-chromium.png"));
    let cuts = [
        ("blocks", 1982, 1),
        ("blocks", 2536, 1),
        ("blocks", 4225, 1),
        ("planes", 3229, 1),
        ("scans", 500, 1),
        ("scans", 1091, 10),
        ("scans", 4316, 10),
        ("scans", 2000, 10),
    ];
    let mut off = Vec::new();
    for (row, (name, end, levels)) in cuts.into_iter().enumerate() {
        let photo = read(&format!("tests/fixtures/images/{name}.jpg"));
        for (width, height, left) in [(80, 48, 0), (40, 24, 80), (20, 12, 120), (10, 6, 140)] {
            let size = format!(r#"width="{width}" height="{height}""#);
            let image = shown(&fonts, &size, photo[..end].to_vec());
            let most = levels_off(&fonts, &image, &chromium, (left * 2, row as u32 * 96));
            if most > levels {
                off.push((name, end, width, most));
            }
        }
    }
    assert_eq!(off, []);
}

#[test]
fn a_jpeg_cut_in_a_later_scan_has_the_pixels_of_chromium() {
    let fonts = all_fonts();
    let chromium = decode_png(&read("tests/fixtures/images/late-chromium.png"));
    let cuts = [
        ("late", 389),
        ("late", 1066),
        ("late-restarts", 1886),
        ("late", 450),
        ("late", 600),
        ("late", 792),
        ("late", 905),
        ("late", 1000),
        ("late", 1300),
        ("late-restarts", 600),
        ("late-restarts", 1250),
        ("late-restarts", 1400),
        ("late-restarts", 1900),
        ("late-planes", 1450),
        ("late-planes", 1600),
    ];
    let mut off = Vec::new();
    for (cell, (name, end)) in cuts.into_iter().enumerate() {
        let photo = read(&format!("tests/fixtures/images/{name}.jpg"));
        let (left, top) = (cell as u32 % 3 * 160, cell as u32 / 3 * 80);
        for (width, height, right) in [(48, 32, 0), (24, 16, 100)] {
            let size = format!(r#"width="{width}" height="{height}""#);
            let image = shown(&fonts, &size, photo[..end].to_vec());
            let most = levels_off(&fonts, &image, &chromium, (left + right, top));
            if most > 1 {
                off.push((name, end, width, most));
            }
        }
    }
    assert_eq!(off, []);
}

#[test]
fn a_comment_with_a_broken_later_scan_of_a_jpeg_is_drawn() {
    let fonts = all_fonts();
    for name in ["late", "late-planes"] {
        let photo = read(&format!("tests/fixtures/images/{name}.jpg"));
        let scan = |m: &[u8]| m == [0xff, 0xda];
        let at = photo.windows(2).rposition(scan).unwrap();
        for header in [&[0, 2][..], &[0, 3, 1], &[0, 4, 1, 1], &[0, 5, 9, 1, 0]] {
            let broken = [&photo[..at + 2], header, &[0x55; 40]].concat();
            let url = "https://raw.githubusercontent.com/a/b/c/photo";
            let opts = Options {
                media: Media::new([(url.to_string(), Fetched::Loaded(broken.into()))]),
                ..Options::new(454.0, Theme::Light)
            };
            let html = format!(r#"<p>before <img src="{url}" alt="photo"></p>"#);
            let out = render_markdown(&fonts, &html, &opts).unwrap();
            let drawn = rasterize(&fonts, &out.list, 1.0, &Limits::default()).unwrap();
            assert!(drawn.rgba.chunks(4).any(|pixel| pixel[0] < 128));
        }
    }
}

#[test]
fn a_jpeg_with_three_samples_has_the_pixels_of_chromium() {
    let fonts = all_fonts();
    let chromium = decode_png(&read("tests/fixtures/images/thirds-chromium.png"));
    let whole = read("tests/fixtures/images/thirds.jpg");
    let at = whole.windows(2).position(|m| m == [0xff, 0xc0]).unwrap() + 5;
    let mut broken = whole.clone();
    broken[at..at + 4].copy_from_slice(&[0, 70, 0, 90]);
    let cut = whole[..whole.len() * 3 / 5].to_vec();
    let mut off = Vec::new();
    for (name, photo, (width, height), place) in [
        ("whole", &whole, (48, 36), (0, 0)),
        ("half", &whole, (24, 18), (50, 0)),
        ("quarter", &whole, (12, 9), (80, 0)),
        ("half a block", &broken, (45, 35), (0, 40)),
        ("cut", &cut, (48, 36), (0, 80)),
        ("half of a cut", &cut, (24, 18), (50, 80)),
    ] {
        let size = format!(r#"width="{width}" height="{height}""#);
        let image = shown(&fonts, &size, photo.clone());
        let most = levels_off(&fonts, &image, &chromium, (place.0 * 2, place.1 * 2));
        if most > 0 {
            off.push((name, most));
        }
    }
    assert_eq!(off, []);
}

#[test]
fn a_cut_jpeg_with_a_second_frame_is_decoded() {
    let photo = read("tests/fixtures/images/blocks.jpg");
    let at = photo.windows(2).position(|m| m == [0xff, 0xc0]).unwrap();
    let mut taller = photo[at..at + 19].to_vec();
    taller[5] = 40;
    let cut = [&photo[..at + 19], &taller, &photo[at + 19..2536]].concat();
    let decoded = decode_media(&cut, &Limits::default());
    assert!(decoded.is_err() || decoded.is_ok_and(|image| image.height == 96));
}

#[test]
fn a_part_of_a_jpeg_has_the_pixels_of_the_whole_photo() {
    let fonts = all_fonts();
    let jpeg = read("tests/fixtures/images/blocks.jpg");
    let photo = decode_media(&jpeg, &Limits::default()).unwrap();
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, photo.width, photo.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&photo.premultiplied).unwrap();
    writer.finish().unwrap();
    let draw = |photo: &[u8], (width, height): (u32, u32), ratio: &str| {
        let photo = BASE64.encode(photo);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><image width="{width}" height="{height}" preserveAspectRatio="{ratio}" href="data:image/png;base64,{photo}"/></svg>"#
        );
        let (out, _) = shown(&fonts, "", svg.into_bytes());
        rasterize(&fonts, &out.list, 2.0, &Limits::default())
            .unwrap()
            .rgba
    };
    let same = |size, ratio| draw(&jpeg, size, ratio) == draw(&png, size, ratio);
    assert!(!same((20, 20), "none"));
    assert!(same((20, 20), "xMidYMid slice"));
    assert!(same((32, 19), "xMidYMin slice"));
}

#[test]
fn a_turned_photo_is_decoded_once_for_all_its_places() {
    let fonts = all_fonts();
    let url = "https://camo.githubusercontent.com/photo";
    let image = format!(r#"<p><img src="{url}" alt="" style="max-width: 100%;"></p>"#);
    for origin in 1..=8 {
        let photo = with_exif(&flat_png(60, 40), &oriented(origin));
        let opts = Options {
            media: Media::new([(url.to_string(), Fetched::Loaded(photo.into()))]),
            ..Options::new(454.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &image.repeat(3), &opts).unwrap();
        let shown = drawn(&out);
        assert_eq!(shown.len(), 3);
        let shared = shown.iter().all(|b| Arc::ptr_eq(b, &shown[0]));
        assert!(shared, "orientation {origin}");
    }
}

const LOGO: &str = "https://raw.githubusercontent.com/a/b/c/logo.svg";

fn svg_page(svgs: &[(&str, &str)]) -> (String, Media) {
    let image = |url: &str| format!(r#"<p><img src="{url}" alt="" style="max-width: 100%;"></p>"#);
    let html = svgs.iter().map(|(url, _)| image(url)).collect();
    let bytes = |svg: &str| Fetched::Loaded(svg.as_bytes().into());
    let media = svgs
        .iter()
        .map(|(url, svg)| (url.to_string(), bytes(svg)))
        .collect::<Vec<_>>();
    (html, Media::new(media))
}

fn in_both_themes(svg: &str) -> [Arc<Bitmap>; 4] {
    let fonts = all_fonts();
    let (html, media) = svg_page(&[(LOGO, svg)]);
    [Theme::Light, Theme::Dark, Theme::Light, Theme::Dark].map(|theme| {
        let opts = Options {
            media: media.clone(),
            ..Options::new(838.0, theme)
        };
        drawn(&render_markdown(&fonts, &html, &opts).unwrap()).remove(0)
    })
}

#[test]
fn both_themes_share_the_drawing_of_an_svg() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 87 15"><path d="M3 2h70v9z"/></svg>"#;
    let [light, dark, ..] = in_both_themes(svg);
    assert!(Arc::ptr_eq(&light, &dark));
}

#[test]
fn an_svg_with_a_rule_for_a_theme_has_one_drawing_for_each() {
    for (scheme, black) in [("dark", [true, false]), ("light", [false, true])] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><style>@media (prefers-color-scheme: {scheme}) {{ path {{ fill: #fff }} }}</style><path d="M0 0h8v8H0z"/></svg>"#
        );
        let all = in_both_themes(&svg);
        assert_eq!([&all[0], &all[1]].map(|b| b.premultiplied[0] == 0), black);
        assert!(Arc::ptr_eq(&all[0], &all[2]) && Arc::ptr_eq(&all[1], &all[3]));
    }
}

#[test]
fn an_svg_with_a_part_of_a_pixel_at_its_end_needs_the_work_of_one_drawing() {
    let fonts = all_fonts();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 87 15"><path d="M3 2h70v9z"/></svg>"#;
    let draw = |work: u64| {
        let (html, media) = svg_page(&[(LOGO, svg)]);
        let mut opts = Options {
            media,
            ..Options::new(838.0, Theme::Light)
        };
        opts.limits.max_media_work = work;
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        let boxes: Vec<_> = placed(&out).collect();
        (drawn(&out).pop(), boxes)
    };
    let (whole, boxes) = draw(1 << 28);
    let whole = whole.expect("the logo");
    assert_eq!(boxes, [(whole.width, whole.height)]);
    let least = (10..28).find_map(|k| draw(1 << k).0).expect("a budget");
    assert_eq!((least.width, least.height), (whole.width, whole.height));
}

#[test]
fn a_shared_drawing_counts_against_the_work_of_each_render() {
    let fonts = all_fonts();
    let shapes = r#"<path d="M0 0h40v30z"/>"#.repeat(12);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="150" viewBox="0 0 40 30">{shapes}</svg>"#
    );
    let urls: Vec<String> = (0..48)
        .map(|i| LOGO.replace("logo", &format!("logo-{i}")))
        .collect();
    let pages: Vec<(&str, &str)> = urls
        .iter()
        .map(|url| (url.as_str(), svg.as_str()))
        .collect();
    let html = |shown: &[(&str, &str)]| svg_page(shown).0;
    let fresh = || svg_page(&pages).1;
    let draw = |media: &Media, html: &str, work: u64| {
        let mut opts = Options {
            media: media.clone(),
            ..Options::new(454.0, Theme::Light)
        };
        opts.limits.max_media_work = work;
        drawn(&render_markdown(&fonts, html, &opts).unwrap())
    };
    let all = html(&pages);
    let mut works = (10..28).flat_map(|k| [4, 5, 6, 7].map(|part| part << k));
    let work = works.find(|&work| draw(&fresh(), &all, work).len() > 24);
    let work = work.expect("a budget");

    let media = fresh();
    let first = draw(&media, &all, work);
    assert!(first.len() < 48, "{} drawings", first.len());
    let again = draw(&media, &all, work);
    assert_eq!(again.len(), first.len());
    assert!(Arc::ptr_eq(&again[0], &first[0]));

    let media = fresh();
    let next = draw(&media, &html(&pages[first.len()..][..1]), work);
    assert_eq!(next.len(), 1);
    assert_eq!(draw(&media, &all, work).len(), first.len());
}

#[test]
fn a_font_loaded_later_changes_the_text_of_an_svg() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="90" height="40"><text x="9" y="30" font-size="24" font-style="italic">Star</text></svg>"#;
    let draw = |fonts: &Fonts, media: &Media, html: &str| {
        let opts = Options {
            media: media.clone(),
            ..Options::new(454.0, Theme::Light)
        };
        let out = render_markdown(fonts, html, &opts).unwrap();
        drawn(&out).remove(0)
    };
    let (html, media) = svg_page(&[(LOGO, svg)]);
    let mut fonts = Fonts::new();
    let upright = draw(&fonts, &media, &html);
    for pack in Pack::SANS_ITALIC {
        let asset = pack.asset().expect("a lazy pack");
        fonts.register(read(asset)).unwrap();
    }
    let italic = draw(&fonts, &media, &html);
    assert!(upright.premultiplied != italic.premultiplied);
    let alone = draw(&fonts, &svg_page(&[(LOGO, svg)]).1, &html);
    assert!(alone.premultiplied == italic.premultiplied);
}

#[test]
fn a_scaled_image_has_the_columns_of_chromium() {
    let fonts = all_fonts();
    let wide = read("tests/fixtures/images/wide.png");
    let chromium = decode_png(&read("tests/fixtures/images/wide-chromium.png"));
    for (size, top) in [
        (r#"width="308" height="12""#, 0),
        (r#"width="101" height="3""#, 24),
    ] {
        for count in [1, 2] {
            let image = first_of(count, &fonts, size, wide.clone());
            let most = levels_off(&fonts, &image, &chromium, (0, top));
            assert!(most <= 1, "{size}, {count} times: {most} levels");
        }
    }
}

#[test]
fn a_photo_has_the_orientation_that_chromium_reads() {
    const ORIENTATION: u16 = 0x0112;
    const DIRECTORY: u16 = 0x8769;
    let six = (ORIENTATION, 3, 1, 6);
    let three = (ORIENTATION, 3, 1, 3);
    let inner = |outer: &[(u16, u16, u32, u32)]| [tiff(outer), directory(&[six])].concat();
    let little = b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    let mut long = *little;
    long[12] = 4;
    let edit = |at: usize, bytes: &[u8]| {
        let mut exif = oriented(6);
        exif[at..at + bytes.len()].copy_from_slice(bytes);
        exif
    };
    let cases = [
        ("big-endian", oriented(6), true),
        ("little-endian", little.to_vec(), true),
        ("0", oriented(0), false),
        ("9", oriented(9), false),
        ("a long", long.to_vec(), false),
        ("two values", tiff(&[(ORIENTATION, 3, 2, 6)]), false),
        ("0, then 6", tiff(&[(ORIENTATION, 3, 1, 0), six]), true),
        ("3, then 6", tiff(&[three, six]), false),
        ("the inner directory", inner(&[(DIRECTORY, 4, 1, 26)]), true),
        (
            "an inner 6, then 3",
            inner(&[(DIRECTORY, 4, 1, 38), three]),
            true,
        ),
        ("more entries than bytes", edit(8, &[3, 132]), true),
        ("no entries", edit(8, &[0, 0]), false),
        ("another byte order", edit(0, b"MI"), false),
        ("a directory past the end", edit(4, &[0xff; 4]), false),
        ("cut after the entry", oriented(6)[..22].to_vec(), true),
        ("cut in the entry", oriented(6)[..20].to_vec(), false),
        ("empty", Vec::new(), false),
    ];
    let fonts = Fonts::new();
    for kind in ["jpg", "png"] {
        let photo = read(&format!("tests/fixtures/images/photo.{kind}"));
        let is_turned = |bytes| {
            let (_, rect) = shown(&fonts, "", bytes);
            assert!([(27.0, 18.0), (18.0, 27.0)].contains(&(rect.w, rect.h)));
            rect.w < rect.h
        };
        for (name, exif, turned) in &cases {
            let bytes = with_exif(&photo, exif);
            assert_eq!(is_turned(bytes), *turned, "{kind}, {name}");
        }
        let two = |first: &[u8], then: &[u8]| with_exif(&with_exif(&photo, then), first);
        assert!(is_turned(two(&oriented(6), &oriented(3))), "{kind}");
        assert!(!is_turned(two(&tiff(&[]), &oriented(6))), "{kind}");
    }
    let webp = read("tests/fixtures/images/photo.webp");
    let (_, rect) = shown(&fonts, "", webp);
    assert_eq!((rect.w, rect.h), (27.0, 18.0), "a WebP with 6");
}

type Ratio = (u32, u32);

fn at_dpi(
    x: Ratio,
    y: Ratio,
    (width, height): (u32, u32),
    more: &[(u16, u16, u32, u32)],
) -> Vec<u8> {
    let at = 8 + 2 + 12 * (3 + more.len() as u32) + 4;
    let outer = [
        &[(0x011a, 5, 1, at), (0x011b, 5, 1, at + 8)],
        more,
        &[(0x8769, 4, 1, at + 16)],
    ]
    .concat();
    let ratios = [x.0, x.1, y.0, y.1].map(u32::to_be_bytes).concat();
    let inner = directory(&[(0xa002, 4, 1, width), (0xa003, 4, 1, height)]);
    [tiff(&outer), ratios, inner].concat()
}

#[test]
fn a_photo_has_the_box_of_its_resolution_like_in_chromium() {
    let inch = (0x0128, 3, 1, 2);
    let same = |dpi: u32, size: (u32, u32)| at_dpi((dpi, 1), (dpi, 1), size, &[inch]);
    let small = (9, 6);
    let turned = at_dpi((216, 1), (216, 1), small, &[inch, (0x0112, 3, 1, 6)]);
    let fonts = Fonts::new();
    let jpeg = read("tests/fixtures/images/photo.jpg");
    let size = |bytes: Vec<u8>| {
        let (_, rect) = shown(&fonts, "", bytes);
        (rect.w, rect.h)
    };
    for (name, exif, shown) in [
        ("216 dpi", same(216, small), (9.0, 6.0)),
        ("24 dpi", same(24, (81, 54)), (81.0, 54.0)),
        ("the size in pixels", same(216, (27, 18)), (27.0, 18.0)),
        ("19.44 px is 19", same(100, (19, 13)), (19.0, 13.0)),
        ("19.44 px is 20", same(100, (20, 13)), (27.0, 18.0)),
        ("13.5 px is 14", same(144, (14, 9)), (14.0, 9.0)),
        ("13.5 px is 13", same(144, (13, 9)), (27.0, 18.0)),
        (
            "one side",
            at_dpi((108, 1), (72, 1), (18, 18), &[inch]),
            (18.0, 18.0),
        ),
        ("one wrong side", same(216, (9, 7)), (27.0, 18.0)),
        (
            "a fraction",
            at_dpi((2160, 10), (432, 2), small, &[inch]),
            (9.0, 6.0),
        ),
        (
            "below 0",
            at_dpi((216, 0), (216, 1), small, &[inch]),
            (27.0, 18.0),
        ),
        (
            "centimetres",
            at_dpi((216, 1), (216, 1), small, &[(0x0128, 3, 1, 3)]),
            (27.0, 18.0),
        ),
        (
            "no unit",
            at_dpi((216, 1), (216, 1), small, &[]),
            (27.0, 18.0),
        ),
        ("turned", turned, (6.0, 9.0)),
        ("0 px", same(5000, (0, 0)), (27.0, 18.0)),
        ("cut", same(216, small)[..60].to_vec(), (27.0, 18.0)),
    ] {
        assert_eq!(size(with_exif(&jpeg, &exif)), shown, "{name}");
    }
    let png = read("tests/fixtures/images/photo.png");
    assert_eq!(
        size(with_exif(&png, &same(216, small))),
        (27.0, 18.0),
        "a PNG"
    );
}

#[test]
fn a_photo_in_an_svg_has_the_sides_of_its_resolution() {
    let fonts = Fonts::new();
    let jpeg = read("tests/fixtures/images/photo.jpg");
    let square = at_dpi((108, 1), (72, 1), (18, 18), &[(0x0128, 3, 1, 2)]);
    let draw = |photo: &[u8], ratio: &str| {
        let photo = BASE64.encode(photo);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><image width="40" height="40" preserveAspectRatio="{ratio}" href="data:image/jpeg;base64,{photo}"/></svg>"#
        );
        let (out, _) = shown(&fonts, "", svg.into_bytes());
        rasterize(&fonts, &out.list, 2.0, &Limits::default())
            .unwrap()
            .rgba
    };
    assert!(draw(&jpeg, "xMidYMid") != draw(&jpeg, "none"));
    let square = with_exif(&jpeg, &square);
    for ratio in ["xMidYMid", "xMinYMax slice"] {
        assert!(draw(&square, ratio) == draw(&jpeg, "none"), "{ratio}");
    }
}

#[test]
fn a_photo_with_a_loop_in_its_exif_draws_soon() {
    let photo = read("tests/fixtures/images/photo.png");
    let looped = with_exif(&photo, &tiff(&[(0x8769, 4, 1, 8); 65_535]));
    let start = ThreadTime::now();
    let (_, rect) = shown(&Fonts::new(), "", looped);
    assert!(start.elapsed().as_secs() < 1, "{:?}", start.elapsed());
    assert_eq!((rect.w, rect.h), (27.0, 18.0));
}

#[test]
fn a_turned_photo_fits_the_comment_by_its_turned_size() {
    let fonts = Fonts::new();
    let wide = with_exif(&flat_png(300, 600), &oriented(6));
    let tall = with_exif(&flat_png(600, 300), &oriented(6));
    for (photo, attributes, size) in [
        (&wide, "", (454.0, 227.0)),
        (&tall, "", (300.0, 600.0)),
        (&tall, r#"width="100""#, (100.0, 200.0)),
        (&tall, r#"height="100""#, (50.0, 100.0)),
        (&wide, r#"height="300""#, (454.0, 300.0)),
        (&tall, r#"width="200" height="70""#, (200.0, 70.0)),
    ] {
        let (_, rect) = shown(&fonts, attributes, photo.clone());
        assert_eq!((rect.w, rect.h), size, "{attributes}");
    }
}
